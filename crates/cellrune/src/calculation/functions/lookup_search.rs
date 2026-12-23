//! The searches of the lookup functions, over values read by offset: `XMATCH` and `XLOOKUP`,
//! `MATCH`, `LOOKUP`, and `VLOOKUP` and `HLOOKUP`.

use std::borrow::Cow;
use std::cmp::Ordering;

use super::super::coerce::compare;
use super::super::criteria::{CompiledCriteria, CompiledWildcardPattern};
use super::super::eval::{Engine, EvalContext};
use super::super::value::{ErrorKind, Value};
use super::array_common::poll_cancellation_at;
use super::criteria_runtime::CriteriaRuntime;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MatchMode {
    Exact,
    NextSmaller,
    NextLarger,
    Wildcard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SearchMode {
    Forward,
    Reverse,
    BinaryAscending,
    BinaryDescending,
}

pub(super) fn find_match<'value, F>(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    lookup: &Value,
    length: u32,
    match_mode: MatchMode,
    search_mode: SearchMode,
    values: F,
) -> Result<u32, ErrorKind>
where
    F: FnMut(u32) -> Result<Cow<'value, Value>, ErrorKind>,
{
    match search_mode {
        SearchMode::Forward | SearchMode::Reverse => linear_match(
            engine,
            context,
            lookup,
            length,
            match_mode,
            search_mode,
            values,
        ),
        SearchMode::BinaryAscending | SearchMode::BinaryDescending => binary_match(
            engine,
            context,
            lookup,
            length,
            match_mode,
            search_mode,
            values,
        ),
    }
}

fn linear_match<'value, F>(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    lookup: &Value,
    length: u32,
    match_mode: MatchMode,
    search_mode: SearchMode,
    mut value_at: F,
) -> Result<u32, ErrorKind>
where
    F: FnMut(u32) -> Result<Cow<'value, Value>, ErrorKind>,
{
    let mut criteria_runtime = CriteriaRuntime::new(engine, context);
    let wildcard_pattern = if match_mode == MatchMode::Wildcard {
        let Value::Text(pattern) = lookup else {
            return Err(ErrorKind::NA);
        };
        Some(criteria_runtime.compile_wildcard(pattern)?)
    } else {
        None
    };
    let mut best: Option<(u32, Cow<'value, Value>)> = None;
    for step in 0..length {
        criteria_runtime.charge_work(1)?;
        let offset = match search_mode {
            SearchMode::Forward => step,
            SearchMode::Reverse => length - step - 1,
            SearchMode::BinaryAscending | SearchMode::BinaryDescending => {
                unreachable!("binary modes use binary_match")
            }
        };
        let candidate = value_at(offset)?;
        if let Some(pattern) = &wildcard_pattern {
            if let Value::Text(text) = candidate.as_ref()
                && criteria_runtime.wildcard_matches(pattern, text)?
            {
                return Ok(offset);
            }
            continue;
        }
        // Error cells are never candidates, in exact and approximate searches alike.
        if matches!(candidate.as_ref(), Value::Error(_)) {
            continue;
        }
        let ordering = criteria_runtime.compare(candidate.as_ref(), lookup)?;
        if ordering == Ordering::Equal {
            return Ok(offset);
        }
        if is_better_approximate(
            &mut criteria_runtime,
            candidate.as_ref(),
            best.as_ref().map(|(_, value)| value.as_ref()),
            ordering,
            match_mode,
        )? {
            best = Some((offset, candidate));
        }
    }
    best.map(|(offset, _)| offset).ok_or(ErrorKind::NA)
}

fn is_better_approximate(
    criteria_runtime: &mut CriteriaRuntime<'_, '_, '_>,
    candidate: &Value,
    best: Option<&Value>,
    lookup_ordering: Ordering,
    mode: MatchMode,
) -> Result<bool, ErrorKind> {
    let qualifies = matches!(
        (mode, lookup_ordering),
        (MatchMode::NextSmaller, Ordering::Less) | (MatchMode::NextLarger, Ordering::Greater)
    );
    if !qualifies {
        return Ok(false);
    }
    let Some(best) = best else {
        return Ok(true);
    };
    criteria_runtime.charge_work(1)?;
    let ordering = criteria_runtime.compare(candidate, best)?;
    Ok(match mode {
        MatchMode::NextSmaller => ordering == Ordering::Greater,
        MatchMode::NextLarger => ordering == Ordering::Less,
        MatchMode::Exact | MatchMode::Wildcard => false,
    })
}

fn binary_match<'value, F>(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    lookup: &Value,
    length: u32,
    match_mode: MatchMode,
    search_mode: SearchMode,
    mut value_at: F,
) -> Result<u32, ErrorKind>
where
    F: FnMut(u32) -> Result<Cow<'value, Value>, ErrorKind>,
{
    if match_mode == MatchMode::Wildcard {
        return Err(ErrorKind::Value);
    }
    let ascending = match search_mode {
        SearchMode::BinaryAscending => true,
        SearchMode::BinaryDescending => false,
        SearchMode::Forward | SearchMode::Reverse => {
            unreachable!("linear modes use linear_match")
        }
    };
    let mut low = 0_u32;
    let mut high = length;
    let mut criteria_runtime = CriteriaRuntime::new(engine, context);
    while low < high {
        criteria_runtime.charge_work(1)?;
        let middle = low + (high - low) / 2;
        let candidate = value_at(middle)?;
        let ordering = criteria_runtime.compare(candidate.as_ref(), lookup)?;
        if ordering == Ordering::Equal {
            return Ok(middle);
        }
        let search_ordering = if ascending {
            ordering
        } else {
            ordering.reverse()
        };
        if search_ordering == Ordering::Less {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    let candidate = match (ascending, match_mode) {
        (_, MatchMode::Exact) => None,
        (true, MatchMode::NextSmaller) | (false, MatchMode::NextLarger) => low.checked_sub(1),
        (true, MatchMode::NextLarger) | (false, MatchMode::NextSmaller) => {
            (low < length).then_some(low)
        }
        (_, MatchMode::Wildcard) => unreachable!("wildcard returned before binary search"),
    };
    candidate.ok_or(ErrorKind::NA)
}

/// The offset a linear `MATCH` finds, and how far it read, which the lookup statistics record.
pub(super) struct MatchScan {
    pub(super) found: Result<u32, ErrorKind>,
    pub(super) reads: Result<u32, ErrorKind>,
}

/// Reads `length` values through `value_at` as `MATCH` does: the first equal value for match type
/// 0, otherwise the last value on the matching side before the order turns, passing over errors.
pub(super) fn scan_match(
    matcher: &mut CriteriaRuntime<'_, '_, '_>,
    criterion: Option<&CompiledCriteria>,
    lookup: &Value,
    match_type: f64,
    length: u64,
    mut value_at: impl FnMut(u64) -> Result<Value, ErrorKind>,
) -> MatchScan {
    if let Some(criterion) = criterion {
        let found = (|| {
            for offset in 0..length {
                matcher.poll_cancellation_at(offset)?;
                if matcher.matches(criterion, &value_at(offset)?)? {
                    return Ok(offset as u32);
                }
            }
            Err(ErrorKind::NA)
        })();
        return MatchScan {
            reads: found,
            found,
        };
    }
    let mut approximate = None;
    let mut equal = None;
    let mut stop = None;
    for offset in 0..length {
        let value = match matcher
            .poll_cancellation_at(offset)
            .and_then(|()| value_at(offset))
        {
            Ok(value) => value,
            Err(kind) => {
                return MatchScan {
                    found: Err(kind),
                    reads: Err(kind),
                };
            }
        };
        // Approximate matching passes over error cells, as Excel does.
        if matches!(value, Value::Error(_)) {
            continue;
        }
        let ordering = match matcher.compare(&value, lookup) {
            Ok(ordering) => ordering,
            Err(kind) => {
                return MatchScan {
                    found: Err(kind),
                    reads: Err(kind),
                };
            }
        };
        if ordering == std::cmp::Ordering::Equal {
            stop = Some(Ok(offset as u32));
            equal = Some(offset);
            break;
        }
        if (match_type == 1.0 && ordering == std::cmp::Ordering::Less)
            || (match_type == -1.0 && ordering == std::cmp::Ordering::Greater)
        {
            approximate = Some(offset);
        } else if (match_type == 1.0 && ordering == std::cmp::Ordering::Greater)
            || (match_type == -1.0 && ordering == std::cmp::Ordering::Less)
        {
            stop = Some(Ok(offset as u32));
            break;
        }
    }
    MatchScan {
        found: equal
            .or(approximate)
            .map(|offset| offset as u32)
            .ok_or(ErrorKind::NA),
        reads: stop.unwrap_or(Err(ErrorKind::NA)),
    }
}

pub(super) fn lookup_offset<'value>(
    context: EvalContext<'_>,
    lookup: &Value,
    length: u32,
    mut candidate: impl FnMut(u32) -> &'value Value,
) -> Result<Option<u32>, ErrorKind> {
    let mut exact = None;
    for offset in 0..length {
        poll_cancellation_at(context, u64::from(offset))?;
        if matches!(
            candidate(offset),
            value if lookup_candidate_matches_type(lookup, value)
                && compare(value, lookup) == Ok(Ordering::Equal)
        ) {
            exact = Some(offset);
        }
    }
    if exact.is_some() {
        return Ok(exact);
    }
    let mut matched = None;
    for offset in 0..length {
        poll_cancellation_at(context, u64::from(offset))?;
        match candidate(offset) {
            value if !lookup_candidate_matches_type(lookup, value) => continue,
            value => match compare(value, lookup) {
                Ok(Ordering::Less) => matched = Some(offset),
                Ok(Ordering::Equal) => {
                    unreachable!("exact matches returned in the first pass")
                }
                Ok(Ordering::Greater) => break,
                Err(_) => continue,
            },
        }
    }
    Ok(matched)
}

fn lookup_candidate_matches_type(lookup: &Value, candidate: &Value) -> bool {
    matches!(
        (lookup, candidate),
        (Value::Number(_) | Value::Blank, Value::Number(_))
            | (Value::Text(_), Value::Text(_))
            | (Value::Logical(_), Value::Logical(_))
    )
}

/// The first value equal to `lookup` among `length` values, passing over errors.
pub(super) fn scan_equal_lookup(
    context: EvalContext<'_>,
    lookup: &Value,
    length: u32,
    mut value_at: impl FnMut(u32) -> Result<Value, ErrorKind>,
) -> Result<u32, ErrorKind> {
    for offset in 0..length {
        poll_cancellation_at(context, u64::from(offset))?;
        let value = value_at(offset)?;
        if !matches!(value, Value::Error(_)) && compare(&value, lookup)? == Ordering::Equal {
            return Ok(offset);
        }
    }
    Err(ErrorKind::NA)
}

/// The last value below `lookup` before a value above it, passing over errors, as an approximate
/// `VLOOKUP` finds once no value equals it; also the offset where the scan stopped.
pub(super) fn scan_approximate_lookup(
    context: EvalContext<'_>,
    lookup: &Value,
    length: u32,
    mut value_at: impl FnMut(u32) -> Result<Value, ErrorKind>,
) -> (Result<u32, ErrorKind>, Option<u32>) {
    let mut candidate = None;
    for offset in 0..length {
        let value = match poll_cancellation_at(context, u64::from(offset))
            .and_then(|()| value_at(offset))
        {
            Ok(value) => value,
            Err(kind) => return (Err(kind), None),
        };
        if matches!(value, Value::Error(_)) {
            continue;
        }
        match compare(&value, lookup) {
            Ok(Ordering::Equal) => unreachable!("exact matches returned in the first pass"),
            Ok(Ordering::Less) => candidate = Some(offset),
            Ok(Ordering::Greater) => return (candidate.ok_or(ErrorKind::NA), Some(offset)),
            Err(kind) => return (Err(kind), None),
        }
    }
    (candidate.ok_or(ErrorKind::NA), None)
}

/// The wildcard pattern a text lookup value containing `?`, `*`, or `~` stands for in an exact
/// lookup, as in MATCH.
pub(super) fn exact_lookup_pattern(
    criteria_runtime: &mut CriteriaRuntime<'_, '_, '_>,
    lookup: &Value,
) -> Result<Option<CompiledWildcardPattern>, ErrorKind> {
    match lookup {
        Value::Text(text) if text.contains(['?', '*', '~']) => {
            criteria_runtime.compile_wildcard(text).map(Some)
        }
        _ => Ok(None),
    }
}

/// The first of `length` values an exact lookup matches: never an error, and text matching
/// `pattern` when the lookup value is a wildcard pattern.
pub(super) fn scan_exact_lookup(
    criteria_runtime: &mut CriteriaRuntime<'_, '_, '_>,
    pattern: Option<&CompiledWildcardPattern>,
    lookup: &Value,
    length: u32,
    mut value_at: impl FnMut(u32) -> Result<Value, ErrorKind>,
) -> Result<u32, ErrorKind> {
    for offset in 0..length {
        criteria_runtime.poll_cancellation_at(u64::from(offset))?;
        let value = value_at(offset)?;
        let matched = match (pattern, &value) {
            (_, Value::Error(_)) => false,
            (Some(pattern), Value::Text(text)) => {
                criteria_runtime.wildcard_matches(pattern, text)?
            }
            (Some(_), _) => false,
            (None, _) => compare(&value, lookup)? == Ordering::Equal,
        };
        if matched {
            return Ok(offset);
        }
    }
    Err(ErrorKind::NA)
}
