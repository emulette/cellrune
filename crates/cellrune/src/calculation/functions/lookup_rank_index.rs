//! Ranks of the cells of a range in the order of `XMATCH`, answering its linear searches, and those
//! of `XLOOKUP`, for the nearest smaller or larger value.
//!
//! Such a search reads the whole range, keeping the first cell of the greatest value below the
//! lookup value (or the least above it), unless it meets an equal cell first. The found cell and
//! the work the search charges follow from counts of cells below a rank in the part of the range
//! the search reads.

use super::{OrderKey, Span};

/// Cells per block of sorted ranks: a count reads every block's sorted ranks and scans the cells of
/// one block.
const BLOCK: usize = 256;

#[derive(Debug)]
pub(super) struct RankIndex {
    /// The distinct values the cells hold, ascending.
    keys: Vec<OrderKey>,
    /// Each cell's rank in `keys`.
    ranks: Vec<u32>,
    /// The first and last cell holding each rank.
    spans: Vec<Span>,
    /// The ranks of each block of [`BLOCK`] cells, ascending.
    blocks: Vec<Vec<u32>>,
}

/// What a linear search for the nearest value reads and finds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct NearestSearch {
    pub(super) found: Option<u32>,
    /// The cells the search reads.
    pub(super) start: u32,
    pub(super) end: u32,
    /// Cells it reads on the searched side of the lookup value.
    pub(super) candidates: u64,
}

impl RankIndex {
    pub(super) fn build(cells: Vec<OrderKey>) -> Self {
        let mut keys = cells.clone();
        keys.sort_by(|left, right| left.partial_cmp(right).expect("values are not NaN"));
        keys.dedup();
        let mut spans: Vec<Option<Span>> = vec![None; keys.len()];
        let ranks = (0_u32..)
            .zip(cells)
            .map(|(offset, key)| {
                let rank = keys.partition_point(|candidate| *candidate < key);
                Span::extend(&mut spans[rank], offset);
                u32::try_from(rank).expect("a range holds fewer than u32::MAX cells")
            })
            .collect::<Vec<_>>();
        let blocks = ranks
            .chunks(BLOCK)
            .map(|block| {
                let mut sorted = block.to_vec();
                sorted.sort_unstable();
                sorted
            })
            .collect();
        Self {
            keys,
            ranks,
            spans: spans
                .into_iter()
                .map(|span| span.expect("every rank is a cell's"))
                .collect(),
            blocks,
        }
    }

    /// What a linear search for the value nearest `lookup`, the greatest below it unless `larger`,
    /// finds reading forward or, when `reverse`, from the end.
    pub(super) fn nearest(&self, lookup: &OrderKey, larger: bool, reverse: bool) -> NearestSearch {
        let length =
            u32::try_from(self.ranks.len()).expect("a range holds fewer than u32::MAX cells");
        let below = self.keys.partition_point(|key| key < lookup);
        let equal = (self.keys.get(below) == Some(lookup)).then(|| self.spans[below]);
        let (start, end) = match equal {
            Some(span) if reverse => (span.last, length),
            Some(span) => (0, span.first + 1),
            None => (0, length),
        };
        let smaller = self.count_below(end, below) - self.count_below(start, below);
        // The equal cell, when there is one, is on neither side.
        let candidates = if larger {
            u64::from(end - start) - smaller - u64::from(equal.is_some())
        } else {
            smaller
        };
        let nearest = || {
            let rank = if larger { below } else { below.checked_sub(1)? };
            self.spans.get(rank).copied()
        };
        NearestSearch {
            found: equal
                .or_else(nearest)
                .map(|span| if reverse { span.last } else { span.first }),
            start,
            end,
            candidates,
        }
    }

    /// Cells before `end` that rank below `rank`.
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
