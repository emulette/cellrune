use std::borrow::Cow;

use super::super::ast::Expr;
use super::super::eval::{Engine, EvalContext};
use super::super::runtime::Rect;
use super::super::value::{ErrorKind, Value};
use super::array_common::validate_array_input;
use super::lookup_common::VectorView;
use super::lookup_index::{IndexedArray, LookupArea, indexed_array, record_full_read};
use super::lookup_search::{MatchMode, SearchMode, find_match};
use super::util::required_number;

pub(super) fn xmatch(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if !(2..=4).contains(&args.len()) {
        return Value::Error(ErrorKind::Value);
    }
    let lookup = engine.eval_scalar(context, &args[0]);
    if let Value::Error(kind) = lookup {
        return Value::Error(kind);
    }
    // A reference of one row or column is read through its lookup index, once it has one, without
    // building the array; otherwise the array is built and the read recorded toward indexing it.
    let array = match engine.written_reference_rect(context, &args[1]) {
        Some(Ok(rect)) => {
            let area = vector_area(engine, rect);
            match area.and_then(|area| indexed_array(engine, context, area)) {
                Some(Ok(indexed)) => {
                    return xmatch_indexed(engine, context, args, &lookup, &indexed);
                }
                Some(Err(kind)) => return Value::Error(kind),
                None => {
                    if let Some(area) = area {
                        record_full_read(engine, area);
                    }
                    engine.reference_array(context, rect)
                }
            }
        }
        Some(Err(_)) | None => engine.eval_array(context, &args[1]),
    };
    let array = match array {
        Ok(array) => array,
        Err(kind) => return Value::Error(kind),
    };
    if let Err(kind) = validate_array_input(engine, context, &array) {
        return Value::Error(kind);
    }
    let Some(values) = VectorView::new(&array) else {
        return Value::Error(ErrorKind::Value);
    };
    let match_mode = match parse_match_mode(engine, context, args.get(2)) {
        Ok(mode) => mode,
        Err(kind) => return Value::Error(kind),
    };
    let search_mode = match parse_search_mode(engine, context, args.get(3)) {
        Ok(mode) => mode,
        Err(kind) => return Value::Error(kind),
    };
    let result = find_match(
        engine,
        context,
        &lookup,
        values.len(),
        match_mode,
        search_mode,
        |offset| Ok(Cow::Borrowed(values.at(offset))),
    );
    match result {
        Ok(offset) => Value::Number(f64::from(offset + 1)),
        Err(kind) => Value::Error(kind),
    }
}

/// The lookup area of a reference of one row or column, or `None` for a wider one.
fn vector_area(engine: &Engine<'_>, rect: Rect) -> Option<LookupArea> {
    if rect.width() == 1 {
        LookupArea::new(rect, engine.operation_row_count([&rect]), false)
    } else if rect.height() == 1 {
        LookupArea::new(rect, rect.width(), true)
    } else {
        None
    }
}

/// XMATCH over an indexed reference whose array reads have been charged.
fn xmatch_indexed(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
    lookup: &Value,
    indexed: &IndexedArray,
) -> Value {
    let match_mode = match parse_match_mode(engine, context, args.get(2)) {
        Ok(mode) => mode,
        Err(kind) => return Value::Error(kind),
    };
    let search_mode = match parse_search_mode(engine, context, args.get(3)) {
        Ok(mode) => mode,
        Err(kind) => return Value::Error(kind),
    };
    match indexed.search(engine, context, lookup, match_mode, search_mode) {
        Ok(offset) => Value::Number(f64::from(offset + 1)),
        Err(kind) => Value::Error(kind),
    }
}

pub(super) fn parse_match_mode(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    expr: Option<&Expr>,
) -> Result<MatchMode, ErrorKind> {
    let mode = match expr {
        Some(expr) if !matches!(expr, Expr::Missing) => {
            required_number(engine, context, expr)?.trunc()
        }
        _ => 0.0,
    };
    match mode {
        0.0 => Ok(MatchMode::Exact),
        -1.0 => Ok(MatchMode::NextSmaller),
        1.0 => Ok(MatchMode::NextLarger),
        2.0 => Ok(MatchMode::Wildcard),
        _ => Err(ErrorKind::Value),
    }
}

pub(super) fn parse_search_mode(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    expr: Option<&Expr>,
) -> Result<SearchMode, ErrorKind> {
    let mode = match expr {
        Some(expr) if !matches!(expr, Expr::Missing) => {
            required_number(engine, context, expr)?.trunc()
        }
        _ => 1.0,
    };
    match mode {
        1.0 => Ok(SearchMode::Forward),
        -1.0 => Ok(SearchMode::Reverse),
        2.0 => Ok(SearchMode::BinaryAscending),
        -2.0 => Ok(SearchMode::BinaryDescending),
        _ => Err(ErrorKind::Value),
    }
}
