//! Exact-match indexes shared by repeated lookups over one range within a calculation pass.
//!
//! A linear exact search reads a range from one end until the first match. Once linear searches of
//! the same range have read several times its length, one full read builds an index that answers
//! each later search with the offset the linear search would stop at. Each indexed search is
//! charged exactly the cell reads and work units the linear search would have charged, so results
//! and limit failures do not change. An index is dropped when a result inside its range changes.
//!
//! An approximate VLOOKUP or HLOOKUP search first looks for an equal cell and then reads on to the
//! first cell greater than the lookup value. The same index answers the first pass, and the
//! running maximum of the cells it records on first use answers the second. LOOKUP reads only the
//! cells of the lookup value's type, so it keeps a running maximum of each type's cells.
//!
//! XMATCH reads its range as an array: an indexed XMATCH charges the reads and work of building
//! the array and searching it without building it.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use super::super::eval::{Engine, EvalContext};
use super::super::runtime::{CellId, Rect};
use super::super::value::{ErrorKind, Value};
use super::criteria_index::CriteriaIndexCache;
use super::lookup_search::{MatchMode, SearchMode};
use crate::CalculationLimitKind;
use crate::calculation::criteria::CompiledWildcardPattern;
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
    /// The area starting at `rect`'s top-left cell, or `None` when it cannot be addressed.
    pub(super) fn new(rect: Rect, length: u64, horizontal: bool) -> Option<Self> {
        Some(Self {
            sheet: rect.sheet,
            row: rect.row_start,
            column: rect.col_start,
            length: u32::try_from(length).ok()?,
            horizontal,
        })
    }

    pub(super) const fn length(self) -> u32 {
        self.length
    }

    pub(super) const fn is_horizontal(self) -> bool {
        self.horizontal
    }

    pub(super) fn cell(self, offset: u32) -> CellId {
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
    contains_nan: bool,
    /// The first error cell that is a calculation-engine issue, which reading the range as an
    /// array reports.
    engine_issue: Option<ErrorKind>,
    texts_before: Vec<u32>,
    nonempty_texts_before: Vec<u32>,
    blanks_before: Vec<u32>,
    /// Built on the first approximate search of the range; `None` when it cannot answer one.
    approximate: OnceLock<Option<ApproximateIndex>>,
    /// Built on the first nearest-value XMATCH or XLOOKUP search of the range; `None` when its
    /// values are not of one type.
    ranks: OnceLock<Option<RankIndex>>,
}

/// A cell as `coerce::compare` orders it against a lookup value of the same type: numbers, then
/// text compared case-insensitively, then logical values.
#[derive(Debug, Clone, PartialEq, PartialOrd)]
enum OrderKey {
    Number(f64),
    Text(Box<str>),
    Logical(bool),
}

impl OrderKey {
    fn of(value: &Value) -> Option<Self> {
        match value {
            Value::Number(number) => Some(Self::Number(*number + 0.0)),
            Value::Text(text) => Some(Self::Text(lowercase(text))),
            Value::Logical(logical) => Some(Self::Logical(*logical)),
            Value::Blank | Value::Error(_) => None,
        }
    }

    /// What a blank cell compares as against a lookup value of this key's type.
    fn blank_substitute(&self) -> Self {
        match self {
            Self::Number(_) => Self::Number(0.0),
            Self::Text(_) => Self::Text(Box::from("")),
            Self::Logical(_) => Self::Logical(false),
        }
    }

    const fn class(&self) -> usize {
        match self {
            Self::Number(_) => 0,
            Self::Text(_) => 1,
            Self::Logical(_) => 2,
        }
    }
}

#[derive(Debug, Clone)]
enum OrderedCell {
    Error,
    Blank,
    Value(OrderKey),
}

/// The cells of a range in `coerce::compare` order and, for each lookup type, the offsets where
/// the running maximum and the running minimum of the cells that are not errors change, with blank
/// cells taking that type's empty value.
#[derive(Debug)]
struct ApproximateIndex {
    cells: Vec<OrderedCell>,
    maxima: [Vec<u32>; 3],
    minima: [Vec<u32>; 3],
    /// For each offset, the last offset at or before it that is not an error, plus one.
    last_value_through: Vec<u32>,
    /// For each type, the offsets of its value cells.
    type_offsets: [Vec<u32>; 3],
    /// For each type, the offsets where the running maximum of its value cells changes.
    type_maxima: [Vec<u32>; 3],
}

impl ApproximateIndex {
    fn build(engine: &Engine<'_>, context: EvalContext<'_>, area: LookupArea) -> Option<Self> {
        let probes = [
            OrderKey::Number(0.0),
            OrderKey::Text(Box::from("")),
            OrderKey::Logical(false),
        ];
        let mut index = Self {
            cells: Vec::with_capacity(area.length as usize),
            maxima: [Vec::new(), Vec::new(), Vec::new()],
            minima: [Vec::new(), Vec::new(), Vec::new()],
            last_value_through: Vec::with_capacity(area.length as usize),
            type_offsets: [Vec::new(), Vec::new(), Vec::new()],
            type_maxima: [Vec::new(), Vec::new(), Vec::new()],
        };
        let mut last_value = 0;
        let mut stored = engine.rect_cells(&area.rect(), area.last_row());
        for offset in 0..area.length {
            if offset % CANCELLATION_POLL_INTERVAL == 0 && context.is_cancelled() {
                return None;
            }
            let cell = area.cell(offset);
            let value = engine.stored_cell_value(cell, stored.at(cell.1, cell.2));
            let cell = match &value {
                Value::Error(_) => OrderedCell::Error,
                Value::Blank => OrderedCell::Blank,
                Value::Number(number) if number.is_nan() => return None,
                _ => OrderedCell::Value(OrderKey::of(&value)?),
            };
            if !matches!(cell, OrderedCell::Error) {
                last_value = offset + 1;
            }
            if let OrderedCell::Value(key) = &cell {
                let class = key.class();
                index.type_offsets[class].push(offset);
                let new_maximum = index.type_maxima[class]
                    .last()
                    .is_none_or(|last| index.type_key(*last).is_some_and(|maximum| key > maximum));
                if new_maximum {
                    index.type_maxima[class].push(offset);
                }
            }
            index.last_value_through.push(last_value);
            index.cells.push(cell);
            for probe in &probes {
                let Some(key) = index.key(offset, probe) else {
                    continue;
                };
                let class = probe.class();
                let last_key =
                    |records: &[u32]| records.last().and_then(|last| index.key(*last, probe));
                let new_maximum =
                    last_key(&index.maxima[class]).is_none_or(|maximum| key > maximum);
                let new_minimum =
                    last_key(&index.minima[class]).is_none_or(|minimum| key < minimum);
                if new_maximum {
                    index.maxima[class].push(offset);
                }
                if new_minimum {
                    index.minima[class].push(offset);
                }
            }
        }
        Some(index)
    }

    /// The key of the value cell at `offset`, or `None` for a blank or error cell.
    fn type_key(&self, offset: u32) -> Option<&OrderKey> {
        match &self.cells[offset as usize] {
            OrderedCell::Value(key) => Some(key),
            OrderedCell::Blank | OrderedCell::Error => None,
        }
    }

    /// The last value cell of `lookup`'s type before the first one greater than `lookup`, where
    /// LOOKUP's approximate pass stops when no cell equals `lookup`.
    fn last_of_type_not_greater(&self, lookup: &OrderKey) -> Option<u32> {
        let class = lookup.class();
        let maxima = &self.type_maxima[class];
        let position = maxima
            .partition_point(|offset| self.type_key(*offset).is_some_and(|key| key <= lookup));
        let offsets = &self.type_offsets[class];
        let end = maxima.get(position).map_or(offsets.len(), |greater| {
            offsets.partition_point(|offset| offset < greater)
        });
        end.checked_sub(1).map(|last| offsets[last])
    }

    /// The key of the cell at `offset` against a lookup value of `lookup`'s type, or `None` for an
    /// error cell.
    fn key(&self, offset: u32, lookup: &OrderKey) -> Option<OrderKey> {
        match &self.cells[offset as usize] {
            OrderedCell::Error => None,
            OrderedCell::Blank => Some(lookup.blank_substitute()),
            OrderedCell::Value(key) => Some(key.clone()),
        }
    }

    /// The first offset greater than `lookup`, or less than it when `descending`.
    fn first_beyond(&self, lookup: &OrderKey, descending: bool) -> Option<u32> {
        let records = if descending {
            &self.minima[lookup.class()]
        } else {
            &self.maxima[lookup.class()]
        };
        let position = records.partition_point(|offset| {
            self.key(*offset, lookup).is_some_and(|key| {
                if descending {
                    key >= *lookup
                } else {
                    key <= *lookup
                }
            })
        });
        records.get(position).copied()
    }

    /// The last offset before `end` that is not an error.
    fn last_value_before(&self, end: u32) -> Option<u32> {
        end.checked_sub(1)
            .map(|last| self.last_value_through[last as usize])
            .filter(|through| *through > 0)
            .map(|through| through - 1)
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
            contains_nan: false,
            engine_issue: None,
            texts_before: Vec::with_capacity(length + 1),
            nonempty_texts_before: Vec::with_capacity(length + 1),
            blanks_before: Vec::with_capacity(length + 1),
            approximate: OnceLock::new(),
            ranks: OnceLock::new(),
        };
        let (mut texts, mut nonempty_texts, mut blanks) = (0_u32, 0_u32, 0_u32);
        let mut stored = engine.rect_cells(&area.rect(), area.last_row());
        for offset in 0..area.length {
            if offset % CANCELLATION_POLL_INTERVAL == 0 && context.is_cancelled() {
                return None;
            }
            index.texts_before.push(texts);
            index.nonempty_texts_before.push(nonempty_texts);
            index.blanks_before.push(blanks);
            let cell = area.cell(offset);
            let key = match engine.stored_cell_value(cell, stored.at(cell.1, cell.2)) {
                Value::Blank => {
                    blanks += 1;
                    Span::extend(&mut index.blanks, offset);
                    continue;
                }
                Value::Error(kind) => {
                    if kind.is_engine_issue() && index.engine_issue.is_none() {
                        index.engine_issue = Some(kind);
                    }
                    continue;
                }
                Value::Number(number) => match number_key(number) {
                    Some(key) => EqualityKey::Number(key),
                    None => {
                        index.contains_nan = true;
                        continue;
                    }
                },
                Value::Logical(logical) => EqualityKey::Logical(logical),
                Value::Text(text) => {
                    texts += 1;
                    if !text.is_empty() {
                        nonempty_texts += 1;
                    }
                    EqualityKey::Text(lowercase(&text))
                }
            };
            Span::record(&mut index.values, key, offset);
        }
        index.texts_before.push(texts);
        index.nonempty_texts_before.push(nonempty_texts);
        index.blanks_before.push(blanks);
        Some(index)
    }

    /// The span of cells `coerce::compare` finds equal to `lookup`, which compares a blank cell as
    /// the lookup type's empty value, or `None` when the index cannot answer.
    fn compare_equal(&self, lookup: &Value) -> Option<Option<Span>> {
        let (key, blank_matches) = match lookup {
            Value::Number(number) => {
                if self.contains_nan {
                    return None;
                }
                (EqualityKey::Number(number_key(*number)?), *number == 0.0)
            }
            Value::Text(text) => (EqualityKey::Text(lowercase(text)), text.is_empty()),
            Value::Logical(logical) => (EqualityKey::Logical(*logical), !logical),
            Value::Blank | Value::Error(_) => return None,
        };
        let blanks = if blank_matches { self.blanks } else { None };
        Some(union(self.values.get(&key).copied(), blanks))
    }

    /// The span of cells an exact-equality criterion built from `lookup` matches, or `None` when
    /// the index cannot answer.
    fn criteria_equal(&self, lookup: &Value) -> Option<Option<Span>> {
        match lookup {
            Value::Number(number) => Some(
                self.values
                    .get(&EqualityKey::Number(number_key(*number)?))
                    .copied(),
            ),
            Value::Text(text) if !text.is_empty() && !has_wildcard_syntax(text) => Some(
                self.values
                    .get(&EqualityKey::Text(lowercase(text)))
                    .copied(),
            ),
            Value::Logical(logical) => {
                Some(self.values.get(&EqualityKey::Logical(*logical)).copied())
            }
            Value::Text(_) | Value::Blank | Value::Error(_) => None,
        }
    }

    fn texts_in(&self, start: u32, end: u32) -> u64 {
        u64::from(self.texts_before[end as usize] - self.texts_before[start as usize])
    }

    fn nonempty_texts_in(&self, start: u32, end: u32) -> u64 {
        u64::from(
            self.nonempty_texts_before[end as usize] - self.nonempty_texts_before[start as usize],
        )
    }

    fn blanks_in(&self, start: u32, end: u32) -> u64 {
        u64::from(self.blanks_before[end as usize] - self.blanks_before[start as usize])
    }
}

/// The offset of a VLOOKUP or HLOOKUP exact search, or `None` when the caller must scan.
pub(super) fn indexed_lookup_offset(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    area: LookupArea,
    lookup: &Value,
) -> Option<Result<u32, ErrorKind>> {
    // A text lookup containing wildcard syntax is a pattern, which the index does not hold.
    if matches!(lookup, Value::Text(text) if has_wildcard_syntax(text)) {
        return None;
    }
    let index = exact_lookup_index(engine, context, area)?;
    let span = index.compare_equal(lookup)?;
    let found = span.map(|span| span.first);
    let reads = found.map_or(area.length, |offset| offset + 1);
    charge_indexed_search(engine, context, area, reads, 0, 0)
        .map(|charged| charged.and_then(|()| found.ok_or(ErrorKind::NA)))
}

/// The offset of an exact MATCH, whose criterion compares numbers with number cells and text
/// case-insensitively, or `None` when the caller must scan.
pub(super) fn indexed_match_offset(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    area: LookupArea,
    lookup: &Value,
) -> Option<Result<u32, ErrorKind>> {
    let index = exact_lookup_index(engine, context, area)?;
    let span = index.criteria_equal(lookup)?;
    let found = span.map(|span| span.first);
    let reads = found.map_or(area.length, |offset| offset + 1);
    // A text criterion compares every nonempty text cell it meets, which costs one work unit.
    let (work, full_work) = match lookup {
        Value::Text(_) => (
            index.nonempty_texts_in(0, reads),
            index.nonempty_texts_in(0, area.length),
        ),
        _ => (0, 0),
    };
    charge_indexed_search(engine, context, area, reads, work, full_work)
        .map(|charged| charged.and_then(|()| found.ok_or(ErrorKind::NA)))
}

/// The offset where the second pass of an approximate VLOOKUP or HLOOKUP search stops, after a
/// first pass found no cell equal to `lookup`: the last cell before the first greater one that is
/// not an error, or `#N/A`. `None` when the caller must scan.
pub(super) fn indexed_approximate_lookup_offset(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    area: LookupArea,
    lookup: &Value,
) -> Option<Result<u32, ErrorKind>> {
    let target = OrderKey::of(lookup)?;
    let index = exact_lookup_index(engine, context, area)?;
    let approximate = index
        .approximate
        .get_or_init(|| ApproximateIndex::build(engine, context, area))
        .as_ref()?;
    let greater = approximate.first_beyond(&target, false);
    // The linear pass reads through the first greater cell, and every cell before it that is not
    // an error is less than `lookup`.
    let reads = greater.map_or(area.length, |offset| offset + 1);
    let found = approximate.last_value_before(greater.unwrap_or(area.length));
    charge_indexed_search(engine, context, area, reads, 0, 0)
        .map(|charged| charged.and_then(|()| found.ok_or(ErrorKind::NA)))
}

/// The offset of an approximate MATCH, which reads until an equal cell or the first cell past
/// `lookup` (greater for match type 1, less when `descending` for -1) and returns the last cell
/// before it that is not an error, or `None` when the caller must scan.
pub(super) fn indexed_approximate_match_offset(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    area: LookupArea,
    lookup: &Value,
    descending: bool,
) -> Option<Result<u32, ErrorKind>> {
    let target = OrderKey::of(lookup)?;
    let index = exact_lookup_index(engine, context, area)?;
    let equal = index.compare_equal(lookup)?.map(|span| span.first);
    let approximate = index
        .approximate
        .get_or_init(|| ApproximateIndex::build(engine, context, area))
        .as_ref()?;
    let beyond = approximate.first_beyond(&target, descending);
    let (found, reads) = match (equal, beyond) {
        (Some(equal), beyond) if beyond.is_none_or(|beyond| equal < beyond) => {
            (Some(equal), equal + 1)
        }
        (_, Some(beyond)) => (approximate.last_value_before(beyond), beyond + 1),
        (_, None) => (approximate.last_value_before(area.length), area.length),
    };
    // Comparing a text lookup with a text or blank cell costs one work unit.
    let comparisons = |end| match lookup {
        Value::Text(_) => index.texts_in(0, end) + index.blanks_in(0, end),
        _ => 0,
    };
    charge_indexed_search(
        engine,
        context,
        area,
        reads,
        comparisons(reads),
        comparisons(area.length),
    )
    .map(|charged| charged.and_then(|()| found.ok_or(ErrorKind::NA)))
}

/// Where a linear XMATCH or XLOOKUP search of an indexed range stops, and what it charges.
struct IndexedSearch {
    found: Option<u32>,
    /// Cells the search reads.
    reads: u32,
    work: u64,
    /// The most work a search of the whole range charges, which must fit before the index answers.
    full_work: u64,
}

/// What a linear XMATCH or XLOOKUP search of `area` reading in `direction` finds and charges, or
/// `None` when the index cannot answer: a blank lookup value, a pattern with wildcards, or a
/// nearest-value search of a range holding values of several types.
fn linear_search(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    index: &ExactLookupIndex,
    area: LookupArea,
    lookup: &Value,
    match_mode: MatchMode,
    direction: SearchDirection,
) -> Option<IndexedSearch> {
    let reverse = direction == SearchDirection::Reverse;
    let visited = |span: Option<Span>| match (reverse, span) {
        (false, Some(span)) => (Some(span.first), 0, span.first + 1),
        (true, Some(span)) => (Some(span.last), span.last, area.length),
        (_, None) => (None, 0, area.length),
    };
    match match_mode {
        MatchMode::Exact => {
            let (found, start, end) = visited(index.compare_equal(lookup)?);
            // Each step costs one work unit, and comparing a text lookup with a text or blank
            // cell one more.
            let comparisons = |start, end| match lookup {
                Value::Text(_) => index.texts_in(start, end) + index.blanks_in(start, end),
                _ => 0,
            };
            Some(IndexedSearch {
                found,
                reads: end - start,
                work: u64::from(end - start) + comparisons(start, end),
                full_work: u64::from(area.length) + comparisons(0, area.length),
            })
        }
        MatchMode::Wildcard => {
            // A lookup value that is not text finds nothing before the search reads a cell.
            let Value::Text(pattern) = lookup else {
                return Some(IndexedSearch {
                    found: None,
                    reads: 0,
                    work: 0,
                    full_work: 0,
                });
            };
            // A pattern without wildcards matches the text cells equal to it. Compiling it costs one
            // work unit, and so does each text cell the search reads.
            let literal = CompiledWildcardPattern::compile_precharged(pattern).literal()?;
            let span = index
                .values
                .get(&EqualityKey::Text(literal.into_boxed_str()))
                .copied();
            let (found, start, end) = visited(span);
            Some(IndexedSearch {
                found,
                reads: end - start,
                work: 1 + u64::from(end - start) + index.texts_in(start, end),
                full_work: 1 + u64::from(area.length) + index.texts_in(0, area.length),
            })
        }
        MatchMode::NextSmaller | MatchMode::NextLarger => {
            let larger = match_mode == MatchMode::NextLarger;
            let target = OrderKey::of(lookup)?;
            let approximate = index
                .approximate
                .get_or_init(|| ApproximateIndex::build(engine, context, area))
                .as_ref()?;
            let ranks = index
                .ranks
                .get_or_init(|| RankIndex::build(&approximate.cells))
                .as_ref()?;
            // Comparing text with text or a blank cell costs one work unit, except two blank cells,
            // which a search for smaller text compares when the best cell so far is blank.
            let text = u64::from(matches!(target, OrderKey::Text(_)));
            if text == 1 && !larger && ranks.has_blanks() {
                return None;
            }
            let search = ranks.nearest(&target, larger, reverse)?;
            // Each step costs one work unit; each candidate after the first is compared with the
            // best one so far.
            let length = u64::from(area.length);
            Some(IndexedSearch {
                found: search.found,
                reads: search.steps,
                work: u64::from(search.steps)
                    + text * search.compared
                    + search.candidates.saturating_sub(1) * (1 + text),
                full_work: length * (2 + 2 * text),
            })
        }
    }
}

/// The offset a linear XLOOKUP search of `area` finds, or `None` when the caller must scan.
pub(super) fn indexed_xlookup_offset(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    area: LookupArea,
    lookup: &Value,
    match_mode: MatchMode,
    direction: SearchDirection,
) -> Option<Result<u32, ErrorKind>> {
    let index = exact_lookup_index(engine, context, area)?;
    let search = linear_search(engine, context, &index, area, lookup, match_mode, direction)?;
    charge_indexed_search(
        engine,
        context,
        area,
        search.reads,
        search.work,
        search.full_work,
    )
    .map(|charged| charged.and_then(|()| search.found.ok_or(ErrorKind::NA)))
}

/// An indexed range that XMATCH searches without building its array, which has been charged.
pub(super) struct IndexedArray {
    index: Arc<ExactLookupIndex>,
    area: LookupArea,
}

/// Charges what reading `area` as an array charges, a read and a work unit per cell, and returns
/// its index, or the first engine issue the array holds. `None` when the caller must build the
/// array, which reports the limit the build reaches.
pub(super) fn indexed_array(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    area: LookupArea,
) -> Option<Result<IndexedArray, ErrorKind>> {
    let index = exact_lookup_index(engine, context, area)?;
    let length = u64::from(area.length);
    if engine.ensure_array_cells(length).is_err()
        || engine.remaining_reference_cells(context) < length
        || engine.remaining_function_iterations(context) < length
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
            .charge_reference_cells(context, length)
            .and_then(|()| engine.charge_function_iterations(context, length))
            .and_then(|()| index.engine_issue.map_or(Ok(()), Err))
            .map(|()| IndexedArray { index, area }),
    )
}

impl IndexedArray {
    /// Searches the array as XMATCH does: through the index when it can answer and the whole search
    /// fits the remaining work, otherwise reading the cells it would have built the array from.
    pub(super) fn search(
        &self,
        engine: &Engine<'_>,
        context: EvalContext<'_>,
        lookup: &Value,
        match_mode: MatchMode,
        search_mode: SearchMode,
    ) -> Result<u32, ErrorKind> {
        let direction = match search_mode {
            SearchMode::Forward => Some(SearchDirection::Forward),
            SearchMode::Reverse => Some(SearchDirection::Reverse),
            SearchMode::BinaryAscending | SearchMode::BinaryDescending => None,
        };
        if let Some(direction) = direction
            && let Some(search) = linear_search(
                engine,
                context,
                &self.index,
                self.area,
                lookup,
                match_mode,
                direction,
            )
            && engine.remaining_function_iterations(context) >= search.full_work
        {
            if context.is_cancelled() {
                return Err(ErrorKind::ResourceLimit(
                    CalculationLimitKind::FunctionIterations,
                ));
            }
            return engine
                .charge_function_iterations(context, search.work)
                .and_then(|()| search.found.ok_or(ErrorKind::NA));
        }
        super::lookup_search::find_match(
            engine,
            context,
            lookup,
            self.area.length,
            match_mode,
            search_mode,
            |offset| {
                Ok(std::borrow::Cow::Owned(
                    engine.cell_value(self.area.cell(offset)),
                ))
            },
        )
    }
}

/// The offset LOOKUP finds among the cells of `area` of the lookup value's type: the last equal
/// one, else the last before the first greater one. `Ok(None)` when it finds none, and `None` when
/// the caller must scan. LOOKUP charges no work for its search, so this charges nothing.
pub(super) fn indexed_typed_lookup_offset(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    area: LookupArea,
    lookup: &Value,
) -> Option<Result<Option<u32>, ErrorKind>> {
    // A blank lookup value compares as zero with the number cells it reads.
    let lookup = match lookup {
        Value::Blank => &Value::Number(0.0),
        lookup => lookup,
    };
    let target = OrderKey::of(lookup)?;
    let index = exact_lookup_index(engine, context, area)?;
    let approximate = index
        .approximate
        .get_or_init(|| ApproximateIndex::build(engine, context, area))
        .as_ref()?;
    if context.is_cancelled() {
        return Some(Err(ErrorKind::ResourceLimit(
            CalculationLimitKind::FunctionIterations,
        )));
    }
    let key = match lookup {
        Value::Number(number) => EqualityKey::Number(number_key(*number)?),
        Value::Text(text) => EqualityKey::Text(lowercase(text)),
        Value::Logical(logical) => EqualityKey::Logical(*logical),
        Value::Blank | Value::Error(_) => return None,
    };
    let equal = index.values.get(&key).map(|span| span.last);
    Some(Ok(
        equal.or_else(|| approximate.last_of_type_not_greater(&target))
    ))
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
    outcome: &Result<u32, ErrorKind>,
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

fn union(left: Option<Span>, right: Option<Span>) -> Option<Span> {
    match (left, right) {
        (Some(left), Some(right)) => Some(Span {
            first: left.first.min(right.first),
            last: left.last.max(right.last),
        }),
        (span, None) | (None, span) => span,
    }
}

/// The key under which `coerce::compare` finds two numbers equal: zero and negative zero share one.
pub(super) fn number_key(number: f64) -> Option<u64> {
    (!number.is_nan()).then(|| (number + 0.0).to_bits())
}

/// The character sequence `coerce::compare_text_case_insensitive` compares.
pub(super) fn lowercase(text: &str) -> Box<str> {
    text.chars().flat_map(char::to_lowercase).collect()
}

/// Whether a criterion built from `text` would treat any character as wildcard syntax.
fn has_wildcard_syntax(text: &str) -> bool {
    text.contains(['?', '*', '~'])
}

#[cfg(test)]
#[path = "lookup_index_tests.rs"]
mod tests;
