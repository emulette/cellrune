//! Exact-match indexes shared by repeated lookups over one range within a calculation pass.
//!
//! A linear exact search reads a range from one end until the first match. Once linear searches of
//! the same range have read several times its length, one full read builds an index that answers
//! each later search with the offset the linear search would stop at. Each indexed search is
//! charged exactly the cell reads and work units the linear search would have charged, so results
//! and limit failures do not change. An index is dropped when a result inside its range changes.
//!
//! `MATCH` with match type -1 reads until an equal value or the first smaller one, which the running
//! minimum of the range's values answers. The other approximate searches of `MATCH`, `LOOKUP`,
//! `VLOOKUP`, and `HLOOKUP`, and the binary searches of `XMATCH` and `XLOOKUP`, read few cells and
//! need no index.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use super::super::eval::{Engine, EvalContext};
use super::super::runtime::{CellId, Rect};
use super::super::value::{ErrorKind, Value};
use super::criteria_index::CriteriaIndexCache;
use super::lookup_search::MatchMode;
use crate::CalculationLimitKind;
use crate::calculation::criteria::{CompiledCriteria, CompiledWildcardPattern, ExactCriterion};
use rank::RankIndex;

#[path = "lookup_rank_index.rs"]
mod rank;

/// Ranges shorter than this are scanned linearly; an index would not pay for itself.
const MIN_INDEXED_LENGTH: u32 = 32;
/// A range is indexed once linear searches in one pass have read this many times its length, so the
/// uncharged build costs a fraction of the reads already spent. A range searched only a few times,
/// such as an expanding range searched twice per row, keeps scanning.
const SCANNED_LENGTHS_BEFORE_INDEXING: u64 = 8;
/// Most recently used indexes kept at once.
const MAX_INDEXES: usize = 16;
/// Cells covered by all kept indexes together.
const MAX_INDEXED_CELLS: u64 = 2_000_000;
const CANCELLATION_POLL_INTERVAL: u32 = 4_096;

/// The cells one lookup searches: `length` cells down a column or along a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(in crate::calculation) struct LookupArea {
    sheet: usize,
    row: u32,
    column: u32,
    length: u32,
    horizontal: bool,
}

impl LookupArea {
    /// The area starting at `rect`'s top-left cell.
    pub(super) const fn new(rect: Rect, length: u32, horizontal: bool) -> Self {
        Self {
            sheet: rect.sheet,
            row: rect.row_start,
            column: rect.col_start,
            length,
            horizontal,
        }
    }

    fn cell(self, offset: u32) -> CellId {
        if self.horizontal {
            (self.sheet, self.row, self.column + offset)
        } else {
            (self.sheet, self.row + offset, self.column)
        }
    }

    fn rect(self) -> Rect {
        Rect {
            sheet: self.sheet,
            row_start: self.row,
            col_start: self.column,
            row_end: self.last_row(),
            col_end: self.last_column(),
            whole_rows: false,
        }
    }

    fn last_row(self) -> u32 {
        if self.horizontal {
            self.row
        } else {
            self.row + self.length.saturating_sub(1)
        }
    }

    fn last_column(self) -> u32 {
        if self.horizontal {
            self.column + self.length.saturating_sub(1)
        } else {
            self.column
        }
    }

    fn contains(self, cell: CellId) -> bool {
        cell.0 == self.sheet
            && (self.row..=self.last_row()).contains(&cell.1)
            && (self.column..=self.last_column()).contains(&cell.2)
    }

    fn intersects(self, rect: &Rect) -> bool {
        rect.sheet == self.sheet
            && rect.row_start <= self.last_row()
            && self.row <= rect.row_end
            && rect.col_start <= self.last_column()
            && self.column <= rect.col_end
    }
}

/// Indexes built during one calculation, most recently used last, with the criteria indexes
/// conditional scans share.
#[derive(Debug, Default)]
pub(in crate::calculation) struct LookupIndexCache {
    /// Cells linear exact searches read in each range since it was last indexed or changed.
    scanned: HashMap<LookupArea, u64>,
    indexes: Vec<(LookupArea, Arc<ExactLookupIndex>)>,
    criteria: CriteriaIndexCache,
}

impl LookupIndexCache {
    pub(in crate::calculation) fn clear(&mut self) {
        self.scanned.clear();
        self.indexes.clear();
        self.criteria.clear();
    }

    pub(super) fn criteria_mut(&mut self) -> &mut CriteriaIndexCache {
        &mut self.criteria
    }

    /// Drops indexes whose range holds `cell`, whose result is about to change.
    pub(in crate::calculation) fn invalidate_cell(&mut self, cell: CellId) {
        if !self.criteria.is_empty() {
            self.criteria.invalidate_cell(cell);
        }
        if self.indexes.is_empty() {
            return;
        }
        let scanned = &mut self.scanned;
        self.indexes.retain(|(area, _)| {
            let keep = !area.contains(cell);
            if !keep {
                scanned.insert(*area, 0);
            }
            keep
        });
    }

    /// Drops indexes whose range meets `rect`, whose cells are about to read a different owner.
    pub(in crate::calculation) fn invalidate_rect(&mut self, rect: &Rect) {
        self.criteria.invalidate_rect(rect);
        let scanned = &mut self.scanned;
        self.indexes.retain(|(area, _)| {
            let keep = !area.intersects(rect);
            if !keep {
                scanned.insert(*area, 0);
            }
            keep
        });
    }

    fn get(&mut self, area: LookupArea) -> Option<Arc<ExactLookupIndex>> {
        let position = self
            .indexes
            .iter()
            .position(|(candidate, _)| *candidate == area)?;
        let entry = self.indexes.remove(position);
        let index = Arc::clone(&entry.1);
        self.indexes.push(entry);
        Some(index)
    }

    fn record_linear_reads(&mut self, area: LookupArea, reads: u64) {
        let scanned = self.scanned.entry(area).or_insert(0);
        *scanned = scanned.saturating_add(reads);
    }

    /// Whether linear searches have read enough of `area` to pay for an index.
    fn is_due(&self, area: LookupArea) -> bool {
        self.scanned.get(&area).copied().unwrap_or(0)
            >= u64::from(area.length) * SCANNED_LENGTHS_BEFORE_INDEXING
    }

    fn insert(&mut self, area: LookupArea, index: Arc<ExactLookupIndex>) {
        let mut cells = u64::from(area.length);
        for (kept, _) in &self.indexes {
            cells += u64::from(kept.length);
        }
        while !self.indexes.is_empty()
            && (self.indexes.len() >= MAX_INDEXES || cells > MAX_INDEXED_CELLS)
        {
            let (evicted, _) = self.indexes.remove(0);
            cells -= u64::from(evicted.length);
            // An evicted range earns its index again, so ranges searched in turn do not rebuild
            // the index each one evicted.
            self.scanned.insert(evicted, 0);
        }
        self.indexes.push((area, index));
    }
}

/// The value classes an exact search can match, each with its first and last offset.
#[derive(Debug)]
pub(in crate::calculation) struct ExactLookupIndex {
    values: HashMap<EqualityKey, Span>,
    blanks: Option<Span>,
    /// Whether a cell holds a value the engine could not calculate.
    has_engine_issue: bool,
    texts_before: Vec<u32>,
    /// Built on the first search of the range by `MATCH` with match type -1; `None` when it cannot
    /// answer one.
    descending: OnceLock<Option<DescendingIndex>>,
    /// Built on the first nearest-value XMATCH or XLOOKUP search of the range; `None` when it
    /// cannot answer one.
    ranks: OnceLock<Option<RankIndex>>,
}

/// A cell as [`super::lookup_search`] orders it for `XMATCH`: numbers, then text compared
/// case-insensitively, then logical values, errors, and blank cells.
#[derive(Debug, Clone, PartialEq, PartialOrd)]
enum OrderKey {
    Number(f64),
    Text(Box<str>),
    Logical(bool),
    Error,
    Blank,
}

impl OrderKey {
    /// `None` for a number that is not a number, which no search orders.
    fn of(value: &Value) -> Option<Self> {
        Some(match value {
            Value::Number(number) if number.is_nan() => return None,
            Value::Number(number) => Self::Number(*number + 0.0),
            Value::Text(text) => Self::Text(lowercase(text)),
            Value::Logical(logical) => Self::Logical(*logical),
            Value::Error(_) => Self::Error,
            Value::Blank => Self::Blank,
        })
    }

    /// The key of every cell of `area`, or `None` when one has none or the calculation is
    /// cancelled.
    fn all(engine: &Engine<'_>, context: EvalContext<'_>, area: LookupArea) -> Option<Vec<Self>> {
        let mut stored = engine.rect_cells(&area.rect(), area.last_row());
        (0..area.length)
            .map(|offset| {
                if offset % CANCELLATION_POLL_INTERVAL == 0 && context.is_cancelled() {
                    return None;
                }
                let cell = area.cell(offset);
                Self::of(&engine.stored_cell_value(cell, stored.at(cell.1, cell.2)))
            })
            .collect()
    }

    /// The position of a lookup value's type, or `None` for an error or a blank.
    const fn class(&self) -> Option<usize> {
        match self {
            Self::Number(_) => Some(0),
            Self::Text(_) => Some(1),
            Self::Logical(_) => Some(2),
            Self::Error | Self::Blank => None,
        }
    }
}

/// For each type of value, the cells holding it and those where its running minimum changes.
#[derive(Debug, Default)]
struct DescendingIndex {
    offsets: [Vec<u32>; 3],
    minima: [Vec<(u32, OrderKey)>; 3],
}

impl DescendingIndex {
    fn build(keys: Vec<OrderKey>) -> Self {
        let mut index = Self::default();
        for (offset, key) in (0_u32..).zip(keys) {
            let Some(class) = key.class() else {
                continue;
            };
            index.offsets[class].push(offset);
            let minima = &mut index.minima[class];
            if minima.last().is_none_or(|(_, minimum)| key < *minimum) {
                minima.push((offset, key));
            }
        }
        index
    }

    /// The first cell less than `lookup`, and the last one of its type before that.
    fn first_less(&self, lookup: &OrderKey) -> (Option<u32>, Option<u32>) {
        let Some(class) = lookup.class() else {
            return (None, None);
        };
        let minima = &self.minima[class];
        let less = minima
            .get(minima.partition_point(|(_, minimum)| minimum >= lookup))
            .map(|(offset, _)| *offset);
        let offsets = &self.offsets[class];
        let end = less.map_or(offsets.len(), |less| {
            offsets.partition_point(|offset| *offset < less)
        });
        (less, end.checked_sub(1).map(|last| offsets[last]))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum EqualityKey {
    Number(u64),
    Text(Box<str>),
    Logical(bool),
}

#[derive(Debug, Clone, Copy)]
struct Span {
    first: u32,
    last: u32,
}

impl Span {
    /// Extends `span` to `offset`, which is past every offset recorded before it.
    fn extend(span: &mut Option<Self>, offset: u32) {
        match span {
            Some(span) => span.last = offset,
            None => {
                *span = Some(Self {
                    first: offset,
                    last: offset,
                });
            }
        }
    }

    fn record<K: std::hash::Hash + Eq>(spans: &mut HashMap<K, Self>, key: K, offset: u32) {
        spans
            .entry(key)
            .and_modify(|span| span.last = offset)
            .or_insert(Self {
                first: offset,
                last: offset,
            });
    }
}

/// Which end a search starts from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SearchDirection {
    Forward,
    Reverse,
}

impl ExactLookupIndex {
    fn build(engine: &Engine<'_>, context: EvalContext<'_>, area: LookupArea) -> Option<Self> {
        let length = area.length as usize;
        let mut index = Self {
            values: HashMap::new(),
            blanks: None,
            has_engine_issue: false,
            texts_before: Vec::with_capacity(length + 1),
            descending: OnceLock::new(),
            ranks: OnceLock::new(),
        };
        let mut texts = 0_u32;
        let mut stored = engine.rect_cells(&area.rect(), area.last_row());
        for offset in 0..area.length {
            if offset % CANCELLATION_POLL_INTERVAL == 0 && context.is_cancelled() {
                return None;
            }
            index.texts_before.push(texts);
            let cell = area.cell(offset);
            let key = match engine.stored_cell_value(cell, stored.at(cell.1, cell.2)) {
                Value::Blank => {
                    Span::extend(&mut index.blanks, offset);
                    continue;
                }
                Value::Error(kind) => {
                    index.has_engine_issue |= kind.is_engine_issue();
                    continue;
                }
                Value::Number(number) => match number_key(number) {
                    Some(key) => EqualityKey::Number(key),
                    None => continue,
                },
                Value::Logical(logical) => EqualityKey::Logical(logical),
                Value::Text(text) => {
                    texts += 1;
                    EqualityKey::Text(lowercase(&text))
                }
            };
            Span::record(&mut index.values, key, offset);
        }
        index.texts_before.push(texts);
        Some(index)
    }

    /// The cells equal to `lookup`, which `XMATCH` matches a blank lookup value to as well.
    fn equal(&self, lookup: &Value) -> Option<Span> {
        let key = match lookup {
            Value::Number(number) => EqualityKey::Number(number_key(*number)?),
            Value::Text(text) => EqualityKey::Text(lowercase(text)),
            Value::Logical(logical) => EqualityKey::Logical(*logical),
            Value::Blank => return self.blanks,
            Value::Error(_) => return None,
        };
        self.values.get(&key).copied()
    }

    fn texts_in(&self, start: u32, end: u32) -> u64 {
        u64::from(self.texts_before[end as usize] - self.texts_before[start as usize])
    }

    /// The work of comparing the cells from `start` to `end` with `lookup`: one unit for each text
    /// cell compared with text.
    fn comparisons(&self, lookup: &Value, start: u32, end: u32) -> u64 {
        match lookup {
            Value::Text(_) => self.texts_in(start, end),
            _ => 0,
        }
    }
}

/// The first cell an exact lookup matches, or `None` when the caller must scan, as for a pattern
/// with wildcards.
pub(super) fn indexed_exact_offset(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    area: LookupArea,
    criterion: &CompiledCriteria,
) -> Option<Result<u32, ErrorKind>> {
    let lookup = match criterion.exact_value()? {
        ExactCriterion::Number { number, .. } => Value::Number(number),
        ExactCriterion::Text(text) => Value::Text(text),
        ExactCriterion::Logical(logical) => Value::Logical(logical),
    };
    let index = exact_lookup_index(engine, context, area)?;
    let found = index.equal(&lookup).map(|span| span.first);
    let reads = found.map_or(area.length, |offset| offset + 1);
    charge_indexed_search(
        engine,
        context,
        area,
        reads,
        index.comparisons(&lookup, 0, reads),
        index.comparisons(&lookup, 0, area.length),
    )
    .map(|charged| charged.and_then(|()| found.ok_or(ErrorKind::NA)))
}

/// The cell `MATCH` with match type -1 finds: the first equal one, or the last greater one, before
/// the first one less. `None` when the caller must scan.
pub(super) fn indexed_descending_offset(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    area: LookupArea,
    lookup: &Value,
) -> Option<Result<u32, ErrorKind>> {
    let target = OrderKey::of(lookup)?;
    let index = exact_lookup_index(engine, context, area)?;
    let descending = index
        .descending
        .get_or_init(|| OrderKey::all(engine, context, area).map(DescendingIndex::build))
        .as_ref()?;
    let (less, greater) = descending.first_less(&target);
    let equal = index
        .equal(lookup)
        .map(|span| span.first)
        .filter(|equal| less.is_none_or(|less| *equal < less));
    let found = equal.or(greater);
    let reads = equal.or(less).map_or(area.length, |last| last + 1);
    charge_indexed_search(
        engine,
        context,
        area,
        reads,
        index.comparisons(lookup, 0, reads),
        index.comparisons(lookup, 0, area.length),
    )
    .map(|charged| charged.and_then(|()| found.ok_or(ErrorKind::NA)))
}

/// The cell a linear XMATCH or XLOOKUP search of `area` finds, or `None` when the caller must scan:
/// for a pattern with wildcards, or when the search `needs_every_value` and one could not be
/// calculated.
pub(super) fn indexed_xmatch_offset(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    area: LookupArea,
    lookup: &Value,
    match_mode: MatchMode,
    direction: SearchDirection,
    needs_every_value: bool,
) -> Option<Result<u32, ErrorKind>> {
    let index = exact_lookup_index(engine, context, area)?;
    if needs_every_value && index.has_engine_issue {
        return None;
    }
    let length = u64::from(area.length);
    // Each cell the search reads costs one work unit, besides its comparison.
    let (span, compile_work) = match match_mode {
        MatchMode::Exact => (index.equal(lookup), 0),
        MatchMode::Wildcard => {
            let Value::Text(pattern) = lookup else {
                return None;
            };
            let literal = CompiledWildcardPattern::compile_precharged(pattern).literal()?;
            let key = EqualityKey::Text(literal.into_boxed_str());
            (index.values.get(&key).copied(), 1)
        }
        MatchMode::NextSmaller | MatchMode::NextLarger => {
            let ranks = index
                .ranks
                .get_or_init(|| OrderKey::all(engine, context, area).map(RankIndex::build))
                .as_ref()?;
            let search = ranks.nearest(
                &OrderKey::of(lookup)?,
                match_mode == MatchMode::NextLarger,
                direction == SearchDirection::Reverse,
            );
            // Each candidate after the first is compared with the best one so far.
            return charge_indexed_search(
                engine,
                context,
                area,
                search.end - search.start,
                u64::from(search.end - search.start)
                    + index.comparisons(lookup, search.start, search.end)
                    + search.candidates.saturating_sub(1),
                length * 2 + index.comparisons(lookup, 0, area.length),
            )
            .map(|charged| charged.and_then(|()| search.found.ok_or(ErrorKind::NA)));
        }
    };
    let (found, start, end) = match (direction, span) {
        (SearchDirection::Forward, Some(span)) => (Some(span.first), 0, span.first + 1),
        (SearchDirection::Reverse, Some(span)) => (Some(span.last), span.last, area.length),
        (_, None) => (None, 0, area.length),
    };
    charge_indexed_search(
        engine,
        context,
        area,
        end - start,
        compile_work + u64::from(end - start) + index.comparisons(lookup, start, end),
        compile_work + length + index.comparisons(lookup, 0, area.length),
    )
    .map(|charged| charged.and_then(|()| found.ok_or(ErrorKind::NA)))
}

/// Records that a search read every cell of `area`, toward indexing it.
pub(super) fn record_full_read(engine: &Engine<'_>, area: LookupArea) {
    if engine.is_targeted() || area.length < MIN_INDEXED_LENGTH {
        return;
    }
    engine
        .lookup_index_cache()
        .borrow_mut()
        .record_linear_reads(area, u64::from(area.length));
}

/// Returns the index for `area`, building it once the area is due, or `None` when the search must
/// scan: during targeted calculation, whose cell reads record pending dependencies, for short
/// ranges, and for ranges linear searches have not yet read enough of.
fn exact_lookup_index(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    area: LookupArea,
) -> Option<Arc<ExactLookupIndex>> {
    if engine.is_targeted() || area.length < MIN_INDEXED_LENGTH {
        return None;
    }
    let mut cache = engine.lookup_index_cache().borrow_mut();
    if let Some(index) = cache.get(area) {
        return Some(index);
    }
    if !cache.is_due(area) {
        return None;
    }
    drop(cache);
    let index = Arc::new(ExactLookupIndex::build(engine, context, area)?);
    engine
        .lookup_index_cache()
        .borrow_mut()
        .insert(area, Arc::clone(&index));
    Some(index)
}

/// Records the cells a linear exact search of `area` read before it returned `outcome`, toward
/// indexing the area. Callers report only searches an index could have answered.
pub(super) fn record_linear_search(
    engine: &Engine<'_>,
    area: LookupArea,
    direction: SearchDirection,
    outcome: Result<u32, ErrorKind>,
) {
    if engine.is_targeted() || area.length < MIN_INDEXED_LENGTH {
        return;
    }
    let reads = match (outcome, direction) {
        (Ok(offset), SearchDirection::Forward) => offset + 1,
        (Ok(offset), SearchDirection::Reverse) => area.length - offset,
        (Err(ErrorKind::NA), _) => area.length,
        (Err(_), _) => return,
    };
    engine
        .lookup_index_cache()
        .borrow_mut()
        .record_linear_reads(area, u64::from(reads));
}

/// Charges an indexed search what the linear search would have charged, or returns `None` when a
/// full linear search could exceed the remaining budget, so that the scan reports which limit it
/// reaches first.
fn charge_indexed_search(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    area: LookupArea,
    reads: u32,
    work: u64,
    full_work: u64,
) -> Option<Result<(), ErrorKind>> {
    if engine.remaining_reference_cells(context) < u64::from(area.length)
        || engine.remaining_function_iterations(context) < full_work
    {
        return None;
    }
    if context.is_cancelled() {
        return Some(Err(ErrorKind::ResourceLimit(
            CalculationLimitKind::FunctionIterations,
        )));
    }
    Some(
        engine
            .charge_reference_cells(context, u64::from(reads))
            .and_then(|()| engine.charge_function_iterations(context, work)),
    )
}

/// The key under which `coerce::compare` finds two numbers equal: zero and negative zero share one.
pub(super) fn number_key(number: f64) -> Option<u64> {
    (!number.is_nan()).then(|| (number + 0.0).to_bits())
}

/// The character sequence `coerce::compare_text_case_insensitive` compares.
pub(super) fn lowercase(text: &str) -> Box<str> {
    text.chars().flat_map(char::to_lowercase).collect()
}

#[cfg(test)]
#[path = "lookup_index_tests.rs"]
mod tests;
