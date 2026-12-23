use super::super::ast::Expr;
use super::super::eval::{Engine, EvalContext};
use super::super::value::{ErrorKind, Value};
use super::array_common::validate_array_input;
use super::lookup_common::VectorView;
use super::lookup_index::SearchDirection;
use super::lookup_search::{CellLine, Line, MatchMode, SearchMode};
use super::util::required_number;

pub(super) fn xmatch(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    xmatch_offset(engine, context, args).map_or_else(Value::Error, |offset| {
        Value::Number(f64::from(offset) + 1.0)
    })
}

fn xmatch_offset(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
) -> Result<u32, ErrorKind> {
    if !(2..=4).contains(&args.len()) {
        return Err(ErrorKind::Value);
    }
    let lookup = engine.eval_scalar(context, &args[0]);
    if let Value::Error(kind) = lookup {
        return Err(kind);
    }
    let array;
    let line = match engine.written_reference_rect(context, &args[1]) {
        Some(Ok(rect)) => {
            if rect.width() > 1 && rect.height() > 1 {
                return Err(ErrorKind::Value);
            }
            Line::Cells(CellLine::new(engine, rect, rect.width() > 1)?)
        }
        Some(Err(_)) | None => {
            array = engine.eval_array(context, &args[1])?;
            validate_array_input(engine, context, &array)?;
            Line::Values(VectorView::new(&array).ok_or(ErrorKind::Value)?)
        }
    };
    let match_mode = parse_match_mode(engine, context, args.get(2))?;
    let search_mode = parse_search_mode(engine, context, args.get(3))?;
    line.xmatch(engine, context, &lookup, match_mode, search_mode, true)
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
        1.0 => Ok(SearchMode::Linear(SearchDirection::Forward)),
        -1.0 => Ok(SearchMode::Linear(SearchDirection::Reverse)),
        2.0 => Ok(SearchMode::BinaryAscending),
        -2.0 => Ok(SearchMode::BinaryDescending),
        _ => Err(ErrorKind::Value),
    }
}
