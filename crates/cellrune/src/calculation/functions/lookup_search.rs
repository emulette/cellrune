//! The searches of the lookup functions over one row or column of cells or array values.
//!
//! `MATCH`, `LOOKUP`, `VLOOKUP`, and `HLOOKUP` share three searches. A lookup value matches values of
//! its own type only, and a blank one is 0:
//!
//! - [`Line::exact`] finds the first equal value;
//! - [`Line::ascending`] is the binary search of an approximate match;
//! - [`Line::descending`] is the scan of `MATCH` with match type -1.
//!
//! [`Line::xmatch`] holds the searches of `XMATCH` and `XLOOKUP`, which order values of every type:
//! numbers, text, logical values, errors, and then blank cells. A blank lookup value matches a blank
//! cell.
//!
//! The order in which the binary searches read follows Windows Excel 16.0.20326, so that unsorted
//! cells give the results they give there.

use std::borrow::Cow;
use std::cmp::Ordering;

use super::super::coerce::compare;
use super::super::eval::{Engine, EvalContext};
use super::super::runtime::Rect;
use super::super::value::{ErrorKind, Value};
use super::criteria_runtime::CriteriaRuntime;
use super::lookup_common::VectorView;
use super::lookup_index::{
    LookupArea, SearchDirection, indexed_descending_offset, indexed_exact_offset,
    indexed_xmatch_offset, record_full_read, record_linear_search,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MatchMode {
    Exact,
    NextSmaller,
    NextLarger,
    Wildcard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SearchMode {
    Linear(SearchDirection),
    BinaryAscending,
    BinaryDescending,
}

/// One row or column of a reference.
#[derive(Debug, Clone, Copy)]
pub(super) struct CellLine {
    rect: Rect,
    horizontal: bool,
    length: u32,
    /// The cells through the last populated row of a whole-column reference; those after them are
    /// blank.
    populated: u32,
}

impl CellLine {
    /// The first row of `rect` when `horizontal`, else its first column.
    pub(super) fn new(
        engine: &Engine<'_>,
        rect: Rect,
        horizontal: bool,
    ) -> Result<Self, ErrorKind> {
        let rect = if horizontal {
            Rect {
                row_end: rect.row_start,
                whole_rows: false,
                ..rect
            }
        } else {
            Rect {
                col_end: rect.col_start,
                ..rect
            }
        };
        let (length, populated) = if horizontal {
            (rect.width(), rect.width())
        } else {
            (rect.height(), engine.operation_row_count([&rect]))
        };
        engine.ensure_array_cells(populated)?;
        Ok(Self {
            rect,
            horizontal,
            length: u32::try_from(length).map_err(|_| ErrorKind::Num)?,
            populated: u32::try_from(populated).map_err(|_| ErrorKind::Num)?,
        })
    }

    fn cell(self, offset: u32) -> (usize, u32, u32) {
        if self.horizontal {
            (
                self.rect.sheet,
                self.rect.row_start,
                self.rect.col_start + offset,
            )
        } else {
            (
                self.rect.sheet,
                self.rect.row_start + offset,
                self.rect.col_start,
            )
        }
    }

    fn area(self, length: u32) -> LookupArea {
        LookupArea::new(self.rect, length, self.horizontal)
    }

    fn read(
        self,
        engine: &Engine<'_>,
        context: EvalContext<'_>,
        offset: u32,
    ) -> Result<Value, ErrorKind> {
        engine.read_reference_cell(context, self.cell(offset))
    }
}

/// Where a lookup function searches.
#[derive(Debug, Clone, Copy)]
pub(super) enum Line<'array> {
    Cells(CellLine),
    Values(VectorView<'array>),
}

impl<'array> Line<'array> {
    fn length(self) -> u32 {
        match self {
            Self::Cells(line) => line.length,
            Self::Values(values) => values.len(),
        }
    }

    fn populated(self) -> u32 {
        match self {
            Self::Cells(line) => line.populated,
            Self::Values(values) => values.len(),
        }
    }

    /// Reads one value; reading in ascending order is cheaper through [`Self::scan`].
    fn at(
        self,
        engine: &Engine<'_>,
        context: EvalContext<'_>,
        offset: u32,
    ) -> Result<Cow<'array, Value>, ErrorKind> {
        match self {
            Self::Cells(line) if offset < line.populated => {
                line.read(engine, context, offset).map(Cow::Owned)
            }
            Self::Cells(_) => Ok(Cow::Owned(Value::Blank)),
            Self::Values(values) => Ok(Cow::Borrowed(values.at(offset))),
        }
    }

    /// Reads the values before the blank cells below the populated ones in order, until `visit`
    /// returns a result.
    fn scan<T>(
        self,
        engine: &Engine<'_>,
        context: EvalContext<'_>,
        mut visit: impl FnMut(u32, &Value) -> Result<Option<T>, ErrorKind>,
    ) -> Result<Option<T>, ErrorKind> {
        match self {
            Self::Cells(line) => {
                let mut stored = engine.rect_cells(&line.rect, line.rect.row_end);
                for offset in 0..line.populated {
                    let cell = line.cell(offset);
                    let value = engine.read_stored_reference_cell(
                        context,
                        cell,
                        stored.at(cell.1, cell.2),
                    )?;
                    if let Some(result) = visit(offset, &value)? {
                        return Ok(Some(result));
                    }
                }
            }
            Self::Values(values) => {
                for offset in 0..values.len() {
                    super::array_common::poll_cancellation_at(context, offset.into())?;
                    if let Some(result) = visit(offset, values.at(offset))? {
                        return Ok(Some(result));
                    }
                }
            }
        }
        Ok(None)
    }

    /// The first value equal to `lookup`, or the first text matching it when it holds wildcards.
    pub(super) fn exact(
        self,
        engine: &Engine<'_>,
        context: EvalContext<'_>,
        lookup: &Value,
    ) -> Result<u32, ErrorKind> {
        let mut runtime = CriteriaRuntime::new(engine, context);
        let criterion = runtime.compile_exact_equality(lookup)?;
        let area = match self {
            Self::Cells(line) => Some(line.area(line.populated)),
            Self::Values(_) => None,
        };
        if let Some(area) = area
            && let Some(found) = indexed_exact_offset(engine, context, area, &criterion)
        {
            return found;
        }
        let found = self
            .scan(engine, context, |offset, value| {
                Ok(runtime.matches(&criterion, value)?.then_some(offset))
            })
            .and_then(|found| found.ok_or(ErrorKind::NA));
        if let Some(area) = area
            && criterion.exact_value().is_some()
        {
            record_linear_search(engine, area, SearchDirection::Forward, found);
        }
        found
    }

    /// The last value not greater than `lookup` in ascending values.
    ///
    /// Each step reads the middle of the values left, or the next value of the lookup value's type
    /// after it, and an equal value ends the search at the last of those that follow it directly.
    pub(super) fn ascending(
        self,
        engine: &Engine<'_>,
        context: EvalContext<'_>,
        lookup: &Value,
    ) -> Result<u32, ErrorKind> {
        let mut runtime = CriteriaRuntime::new(engine, context);
        let lookup = blank_as_zero(lookup);
        let mut read = |offset: u32| {
            runtime.charge_work(1)?;
            let value = self.at(engine, context, offset)?;
            if type_rank(&value) == type_rank(&lookup) {
                runtime.compare(&value, &lookup).map(Some)
            } else {
                Ok(None)
            }
        };
        let mut low = 0;
        let mut high = self.length();
        let mut found = None;
        while low < high {
            let middle = low + (high - low - 1) / 2;
            let mut next = None;
            for offset in middle..high.min(self.populated()) {
                if let Some(ordering) = read(offset)? {
                    next = Some((offset, ordering));
                    break;
                }
            }
            match next {
                None => high = middle,
                Some((offset, Ordering::Greater)) => high = offset,
                Some((offset, Ordering::Less)) => {
                    found = Some(offset);
                    low = offset + 1;
                }
                Some((mut offset, Ordering::Equal)) => {
                    while offset + 1 < self.populated()
                        && read(offset + 1)? == Some(Ordering::Equal)
                    {
                        offset += 1;
                    }
                    return Ok(offset);
                }
            }
        }
        found.ok_or(ErrorKind::NA)
    }

    /// The first value equal to `lookup`, or the last one greater, before the first one less.
    pub(super) fn descending(
        self,
        engine: &Engine<'_>,
        context: EvalContext<'_>,
        lookup: &Value,
    ) -> Result<u32, ErrorKind> {
        let lookup = blank_as_zero(lookup);
        let area = match self {
            Self::Cells(line) => Some(line.area(line.populated)),
            Self::Values(_) => None,
        };
        if let Some(area) = area
            && let Some(found) = indexed_descending_offset(engine, context, area, &lookup)
        {
            return found;
        }
        let mut runtime = CriteriaRuntime::new(engine, context);
        let mut greater = None;
        // Where the scan stops, and what it has found there.
        let stop = self.scan(engine, context, |offset, value| {
            if type_rank(value) != type_rank(&lookup) {
                return Ok(None);
            }
            Ok(match runtime.compare(value, &lookup)? {
                Ordering::Equal => Some((offset, Some(offset))),
                Ordering::Less => Some((offset, greater)),
                Ordering::Greater => {
                    greater = Some(offset);
                    None
                }
            })
        })?;
        if let Some(area) = area {
            let last_read = stop.map(|(offset, _)| offset).ok_or(ErrorKind::NA);
            record_linear_search(engine, area, SearchDirection::Forward, last_read);
        }
        stop.map_or(greater, |(_, found)| found)
            .ok_or(ErrorKind::NA)
    }

    /// The value `XMATCH` and `XLOOKUP` find. With `needs_every_value`, as for `XMATCH`, an exact
    /// search reports a value the engine could not calculate rather than pass over it.
    pub(super) fn xmatch(
        self,
        engine: &Engine<'_>,
        context: EvalContext<'_>,
        lookup: &Value,
        match_mode: MatchMode,
        search_mode: SearchMode,
        needs_every_value: bool,
    ) -> Result<u32, ErrorKind> {
        let search = XMatch {
            line: self,
            engine,
            context,
            runtime: CriteriaRuntime::new(engine, context),
            lookup,
        };
        let direction = match search_mode {
            SearchMode::Linear(direction) => direction,
            SearchMode::BinaryAscending | SearchMode::BinaryDescending
                if match_mode == MatchMode::Wildcard =>
            {
                return Err(ErrorKind::Value);
            }
            SearchMode::BinaryAscending => return search.binary(match_mode, true),
            SearchMode::BinaryDescending => return search.binary(match_mode, false),
        };
        // Only text can hold a pattern: `XMATCH(2,{1;2},2)` is 2.
        let match_mode = match (match_mode, lookup) {
            (MatchMode::Wildcard, Value::Text(_)) => MatchMode::Wildcard,
            (MatchMode::Wildcard, _) => MatchMode::Exact,
            (match_mode, _) => match_mode,
        };
        // The first blank cell below the populated ones stands for all of them.
        let length = self.populated().saturating_add(1).min(self.length());
        let area = match self {
            Self::Cells(line) => Some(line.area(length)),
            Self::Values(_) => None,
        };
        let nearest = matches!(match_mode, MatchMode::NextSmaller | MatchMode::NextLarger);
        let needs_every_value = needs_every_value || nearest;
        let indexed = area.and_then(|area| {
            indexed_xmatch_offset(
                engine,
                context,
                area,
                lookup,
                match_mode,
                direction,
                needs_every_value,
            )
        });
        let found = indexed.unwrap_or_else(|| {
            let found = search.linear(length, match_mode, direction, needs_every_value);
            if let Some(area) = area {
                // A nearest-value search reads on past the value it finds unless that is equal.
                if nearest {
                    record_full_read(engine, area);
                } else {
                    record_linear_search(engine, area, direction, found);
                }
            }
            found
        })?;
        let last_of_blanks = direction == SearchDirection::Reverse && found >= self.populated();
        Ok(if last_of_blanks {
            self.length() - 1
        } else {
            found
        })
    }
}

/// One search of [`Line::xmatch`].
struct XMatch<'search, 'engine, 'workbook, 'scope, 'array> {
    line: Line<'array>,
    engine: &'engine Engine<'workbook>,
    context: EvalContext<'scope>,
    runtime: CriteriaRuntime<'engine, 'workbook, 'scope>,
    lookup: &'search Value,
}

impl<'array> XMatch<'_, '_, '_, '_, 'array> {
    fn at(&self, offset: u32) -> Result<Cow<'array, Value>, ErrorKind> {
        self.line.at(self.engine, self.context, offset)
    }

    /// Orders `value` against the lookup value, reporting one that could not be calculated.
    fn order(&mut self, value: &Value) -> Result<Ordering, ErrorKind> {
        if let Value::Error(kind) = value
            && kind.is_engine_issue()
        {
            return Err(*kind);
        }
        if let (Value::Text(_), Value::Text(_)) = (value, self.lookup) {
            self.runtime.charge_work(1)?;
        }
        Ok(order(value, self.lookup))
    }

    fn linear(
        mut self,
        length: u32,
        match_mode: MatchMode,
        direction: SearchDirection,
        needs_every_value: bool,
    ) -> Result<u32, ErrorKind> {
        let pattern = match (match_mode, self.lookup) {
            (MatchMode::Wildcard, Value::Text(pattern)) => {
                Some(self.runtime.compile_wildcard(pattern)?)
            }
            _ => None,
        };
        let nearer = match match_mode {
            MatchMode::NextSmaller => Some(Ordering::Less),
            MatchMode::NextLarger => Some(Ordering::Greater),
            MatchMode::Exact | MatchMode::Wildcard => None,
        };
        let mut best: Option<(u32, Cow<'array, Value>)> = None;
        for step in 0..length {
            self.runtime.charge_work(1)?;
            let offset = match direction {
                SearchDirection::Forward => step,
                SearchDirection::Reverse => length - step - 1,
            };
            let value = self.at(offset)?;
            if !needs_every_value && matches!(value.as_ref(), Value::Error(_)) {
                continue;
            }
            if let Some(pattern) = &pattern
                && !matches!(value.as_ref(), Value::Error(_))
            {
                if let Value::Text(text) = value.as_ref()
                    && self.runtime.wildcard_matches(pattern, text)?
                {
                    return Ok(offset);
                }
                continue;
            }
            let ordering = self.order(&value)?;
            if ordering == Ordering::Equal {
                return Ok(offset);
            }
            if nearer != Some(ordering) {
                continue;
            }
            if let Some((_, best)) = &best {
                self.runtime.charge_work(1)?;
                if order(&value, best) != ordering.reverse() {
                    continue;
                }
            }
            best = Some((offset, value));
        }
        best.map(|(offset, _)| offset).ok_or(ErrorKind::NA)
    }

    /// A binary search, which goes on past an equal value toward the first one of ascending values
    /// or the last one of descending values.
    fn binary(mut self, match_mode: MatchMode, ascending: bool) -> Result<u32, ErrorKind> {
        let length = self.line.length();
        let mut low = 0;
        let mut high = length;
        let mut equal = None;
        while low < high {
            self.runtime.charge_work(1)?;
            let middle = low + (high - low - 1) / 2;
            let value = self.at(middle)?;
            // Values before the one sought lie on one side; an equal one goes with the other.
            let before = match self.order(&value)? {
                Ordering::Less => ascending,
                Ordering::Greater => !ascending,
                Ordering::Equal => {
                    equal = Some(middle);
                    !ascending
                }
            };
            if before {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        let nearest = match (ascending, match_mode) {
            (_, MatchMode::Exact | MatchMode::Wildcard) => None,
            (true, MatchMode::NextSmaller) | (false, MatchMode::NextLarger) => low.checked_sub(1),
            (true, MatchMode::NextLarger) | (false, MatchMode::NextSmaller) => {
                (low < length).then_some(low)
            }
        };
        equal.or(nearest).ok_or(ErrorKind::NA)
    }
}

/// A blank lookup value is 0 to every search but [`Line::xmatch`].
fn blank_as_zero(lookup: &Value) -> Cow<'_, Value> {
    match lookup {
        Value::Blank => Cow::Owned(Value::Number(0.0)),
        lookup => Cow::Borrowed(lookup),
    }
}

/// The place of a value's type in the order of `XMATCH`.
const fn type_rank(value: &Value) -> u8 {
    match value {
        Value::Number(_) => 0,
        Value::Text(_) => 1,
        Value::Logical(_) => 2,
        Value::Error(_) => 3,
        Value::Blank => 4,
    }
}

/// Orders values of every type as `XMATCH` does. Errors are equal to each other, and so are blanks.
fn order(left: &Value, right: &Value) -> Ordering {
    type_rank(left)
        .cmp(&type_rank(right))
        .then_with(|| compare(left, right).unwrap_or(Ordering::Equal))
}
