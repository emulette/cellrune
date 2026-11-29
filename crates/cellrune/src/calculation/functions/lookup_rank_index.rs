//! Ranks of the cells of a range whose values share one type, answering the linear `XMATCH` and
//! `XLOOKUP` searches for the nearest smaller or larger value.
//!
//! Such a search reads the whole range, keeping the first cell of the greatest value below the
//! lookup value (or the least above it), unless it meets an equal cell first. With one value type
//! `coerce::compare` orders the cells totally, a blank cell comparing as the type's empty value, so
//! the found cell and the work the search charges follow from counts of cells below or above a rank
//! in the part of the range the search reads.

use super::{OrderKey, OrderedCell, Span};

/// Cells per block of sorted ranks: a count reads every block's sorted ranks and scans the cells of
/// one block.
const BLOCK: usize = 256;
const ERROR_RANK: u32 = u32::MAX;

#[derive(Debug)]
pub(super) struct RankIndex {
    /// The type of every value cell, as [`OrderKey::class`] numbers it.
    class: usize,
    /// Whether the range holds a blank cell.
    has_blanks: bool,
    /// The distinct values the cells hold, ascending, a blank cell's empty value included.
    keys: Vec<OrderKey>,
    /// Each cell's rank in `keys`, or [`ERROR_RANK`] for an error cell.
    ranks: Vec<u32>,
    /// The first and last cell holding each rank.
    spans: Vec<Span>,
    /// The ranks of each block of [`BLOCK`] cells, ascending, error cells left out.
    blocks: Vec<Vec<u32>>,
    /// Cells that are not errors before each offset.
    values_before: Vec<u32>,
}

/// What a linear search for the nearest value reads and finds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct NearestSearch {
    pub(super) found: Option<u32>,
    /// Cells the search steps over, error cells included.
    pub(super) steps: u32,
    /// Cells it compares with the lookup value: the cells it steps over that are not errors.
    pub(super) compared: u64,
    /// Cells on the searched side of the lookup value, each but the first compared with the best
    /// cell so far.
    pub(super) candidates: u64,
}

impl RankIndex {
    /// Ranks `cells`, or `None` when they hold values of more than one type or no value.
    pub(super) fn build(cells: &[OrderedCell]) -> Option<Self> {
        let mut class = None;
        let mut has_blanks = false;
        for cell in cells {
            match cell {
                OrderedCell::Value(key) => match class {
                    None => class = Some(key.class()),
                    Some(class) if class != key.class() => return None,
                    Some(_) => {}
                },
                OrderedCell::Blank => has_blanks = true,
                OrderedCell::Error => {}
            }
        }
        let class = class?;
        let empty = [
            OrderKey::Number(0.0),
            OrderKey::Text(Box::from("")),
            OrderKey::Logical(false),
        ]
        .into_iter()
        .nth(class)
        .expect("three value types");
        let key_of = |cell: &OrderedCell| match cell {
            OrderedCell::Value(key) => Some(key.clone()),
            OrderedCell::Blank => Some(empty.clone()),
            OrderedCell::Error => None,
        };
        let mut keys: Vec<OrderKey> = cells.iter().filter_map(key_of).collect();
        keys.sort_by(|left, right| left.partial_cmp(right).expect("values are not NaN"));
        keys.dedup();
        let mut ranks = Vec::with_capacity(cells.len());
        let mut spans: Vec<Option<Span>> = vec![None; keys.len()];
        let mut values_before = Vec::with_capacity(cells.len() + 1);
        let mut values = 0_u32;
        for (offset, cell) in (0_u32..).zip(cells) {
            values_before.push(values);
            let rank = match key_of(cell) {
                Some(key) => {
                    values += 1;
                    let rank = keys.partition_point(|candidate| *candidate < key);
                    Span::extend(&mut spans[rank], offset);
                    u32::try_from(rank).expect("a range holds fewer than u32::MAX cells")
                }
                None => ERROR_RANK,
            };
            ranks.push(rank);
        }
        values_before.push(values);
        let blocks = ranks
            .chunks(BLOCK)
            .map(|block| {
                let mut sorted: Vec<u32> = block
                    .iter()
                    .copied()
                    .filter(|rank| *rank != ERROR_RANK)
                    .collect();
                sorted.sort_unstable();
                sorted
            })
            .collect();
        Some(Self {
            class,
            has_blanks,
            keys,
            ranks,
            spans: spans
                .into_iter()
                .map(|span| span.expect("every rank is a cell's"))
                .collect(),
            blocks,
            values_before,
        })
    }

    pub(super) const fn has_blanks(&self) -> bool {
        self.has_blanks
    }

    /// What a linear search for the value nearest `lookup`, the greatest below it unless `larger`,
    /// finds reading forward or, when `reverse`, from the end. `None` when `lookup` is of another
    /// type than the cells.
    pub(super) fn nearest(
        &self,
        lookup: &OrderKey,
        larger: bool,
        reverse: bool,
    ) -> Option<NearestSearch> {
        if lookup.class() != self.class {
            return None;
        }
        let length =
            u32::try_from(self.ranks.len()).expect("a range holds fewer than u32::MAX cells");
        let below = self.keys.partition_point(|key| key < lookup);
        let equal = (self.keys.get(below) == Some(lookup)).then_some(below);
        let (start, end, found) = match equal {
            Some(rank) => {
                let span = self.spans[rank];
                if reverse {
                    (span.last, length, Some(span.last))
                } else {
                    (0, span.first + 1, Some(span.first))
                }
            }
            None => (0, length, None),
        };
        let values =
            u64::from(self.values_before[end as usize] - self.values_before[start as usize]);
        let smaller = self.count_below(end, below) - self.count_below(start, below);
        // The equal cell, when there is one, is on neither side.
        let candidates = if larger {
            values - smaller - u64::from(equal.is_some())
        } else {
            smaller
        };
        let found = found.or_else(|| {
            let rank = if larger {
                (candidates > 0).then_some(below)?
            } else {
                below.checked_sub(1).filter(|_| candidates > 0)?
            };
            let span = self.spans[rank];
            Some(if reverse { span.last } else { span.first })
        });
        Some(NearestSearch {
            found,
            steps: end - start,
            compared: values,
            candidates,
        })
    }

    /// Cells before `end` that are not errors and rank below `rank`.
    fn count_below(&self, end: u32, rank: usize) -> u64 {
        let end = end as usize;
        let rank = u32::try_from(rank).expect("a range holds fewer than u32::MAX cells");
        let full = end / BLOCK;
        let whole: usize = self.blocks[..full]
            .iter()
            .map(|block| block.partition_point(|candidate| *candidate < rank))
            .sum();
        let partial = self.ranks[full * BLOCK..end]
            .iter()
            .filter(|candidate| **candidate < rank)
            .count();
        (whole + partial) as u64
    }
}
