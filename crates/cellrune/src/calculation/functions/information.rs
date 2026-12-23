use super::super::ast::Expr;
use super::super::coerce::to_number;
use super::super::eval::{Engine, EvalContext};
use super::super::numeric_text::NumericText;
use super::super::runtime::Array;
use super::super::value::{ErrorKind, Value};
use super::kernel::InformationFunction;

pub(super) fn call(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    function: InformationFunction,
    args: &[Expr],
) -> Value {
    if function == InformationFunction::Cell {
        return super::reference_introspection::cell(engine, context, args);
    }
    if function == InformationFunction::FormulaText {
        return super::reference_introspection::formula_text(engine, context, args);
    }
    if function == InformationFunction::IsFormula {
        return super::reference_introspection::is_formula(engine, context, args);
    }
    if function == InformationFunction::Na {
        return if args.is_empty() {
            Value::Error(ErrorKind::NA)
        } else {
            Value::Error(ErrorKind::Value)
        };
    }
    if function == InformationFunction::IsRef {
        return if args.len() == 1 {
            match engine.resolve_reference_value_expr(context, &args[0]) {
                Ok(reference) => Value::Logical(
                    !matches!(&reference, super::super::runtime::ReferenceValue::Empty)
                        && !reference.has_sheet_span(),
                ),
                Err(kind) if kind.is_engine_issue() => Value::Error(kind),
                Err(_) => Value::Logical(false),
            }
        } else {
            Value::Error(ErrorKind::Value)
        };
    }
    if args.len() != 1 {
        return Value::Error(ErrorKind::Value);
    }
    // An array value is an array even where its first element stands for it elsewhere (Mac
    // Excel 16.114 `TYPE({1,2})` and `TYPE({1,2}*1)` in a formula that is not an array formula
    // are 64).
    if function == InformationFunction::Type
        && super::elementwise::holds_array_value(context, &args[0])
    {
        return argument_type(engine, context, &args[0]).unwrap_or_else(Value::Error);
    }
    let value = if function == InformationFunction::T {
        match engine.resolve_rect_expr(context, &args[0]) {
            Ok(rect) => engine
                .read_reference_cell(context, (rect.sheet, rect.row_start, rect.col_start))
                .unwrap_or_else(Value::Error),
            Err(_) => engine.eval_scalar(context, &args[0]),
        }
    } else {
        engine.eval_scalar(context, &args[0])
    };
    if matches!(value, Value::Error(kind) if kind.is_engine_issue()) {
        return value;
    }
    apply(function, value, engine.numeric_text())
}

/// `TYPE` where its argument may be an array: an array value of any size, or a range of several
/// cells, is 64, as Mac Excel 16.114 returns for `=TYPE(A1:A3)`, `=TYPE({1})` and `=TYPE({1,2}*1)`.
pub(super) fn type_array(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
) -> Result<Array, ErrorKind> {
    let [argument] = args else {
        return Err(ErrorKind::Value);
    };
    argument_type(engine, context, argument).map(Array::scalar)
}

fn argument_type(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    argument: &Expr,
) -> Result<Value, ErrorKind> {
    // A reference's shape decides, whatever part of a whole column is populated.
    if engine
        .resolve_reference_value_expr(context, argument)
        .is_ok_and(|reference| reference.cell_count() > 1)
    {
        return Ok(Value::Number(ARRAY_TYPE));
    }
    let array = match engine.eval_array(context, argument) {
        Ok(array) => array,
        Err(kind) if kind.is_engine_issue() => return Err(kind),
        Err(kind) => Array::scalar(Value::Error(kind)),
    };
    if let Some(kind) = array.data.iter().find_map(|value| match value {
        Value::Error(kind) if kind.is_engine_issue() => Some(*kind),
        _ => None,
    }) {
        return Err(kind);
    }
    Ok(
        if array.is_scalar() && !super::elementwise::holds_array_value(context, argument) {
            value_type(array.data.into_iter().next().unwrap_or(Value::Blank))
        } else {
            Value::Number(ARRAY_TYPE)
        },
    )
}

/// The `TYPE` of an array.
const ARRAY_TYPE: f64 = 64.0;

fn apply(function: InformationFunction, value: Value, numeric_text: NumericText) -> Value {
    if matches!(value, Value::Error(kind) if kind.is_engine_issue()) {
        return value;
    }
    match function {
        InformationFunction::IsBlank => Value::Logical(matches!(value, Value::Blank)),
        InformationFunction::IsErr => Value::Logical(matches!(
            value,
            Value::Error(kind) if kind != ErrorKind::NA
        )),
        InformationFunction::IsError => Value::Logical(matches!(value, Value::Error(_))),
        InformationFunction::IsNa => Value::Logical(matches!(value, Value::Error(ErrorKind::NA))),
        InformationFunction::IsLogical => Value::Logical(matches!(value, Value::Logical(_))),
        InformationFunction::IsNonText => Value::Logical(!matches!(value, Value::Text(_))),
        InformationFunction::IsNumber => Value::Logical(matches!(value, Value::Number(_))),
        InformationFunction::IsText => Value::Logical(matches!(value, Value::Text(_))),
        InformationFunction::IsEven => parity(value, false, numeric_text),
        InformationFunction::IsOdd => parity(value, true, numeric_text),
        InformationFunction::N => n(value),
        InformationFunction::T => t(value),
        InformationFunction::Type => value_type(value),
        InformationFunction::ErrorType => error_type(value),
        InformationFunction::Cell
        | InformationFunction::FormulaText
        | InformationFunction::IsFormula
        | InformationFunction::Na
        | InformationFunction::IsRef => {
            unreachable!("reference metadata and NA return before value classification")
        }
    }
}

fn parity(value: Value, odd: bool, numeric_text: NumericText) -> Value {
    if matches!(value, Value::Blank | Value::Logical(_)) {
        return Value::Error(ErrorKind::Value);
    }
    match to_number(&value, numeric_text) {
        // Keeping the remainder in f64 avoids saturating an out-of-range integer cast.
        Ok(number) => Value::Logical((number.abs().trunc() % 2.0 == 1.0) == odd),
        Err(kind) => Value::Error(kind),
    }
}

fn n(value: Value) -> Value {
    match value {
        Value::Number(_) | Value::Error(_) => value,
        Value::Logical(logical) => Value::Number(if logical { 1.0 } else { 0.0 }),
        Value::Blank | Value::Text(_) => Value::Number(0.0),
    }
}

fn t(value: Value) -> Value {
    match value {
        Value::Text(_) | Value::Error(_) => value,
        Value::Blank | Value::Number(_) | Value::Logical(_) => Value::Text(String::new()),
    }
}

fn value_type(value: Value) -> Value {
    Value::Number(match value {
        Value::Number(_) | Value::Blank => 1.0,
        Value::Text(_) => 2.0,
        Value::Logical(_) => 4.0,
        Value::Error(_) => 16.0,
    })
}

fn error_type(value: Value) -> Value {
    match value {
        Value::Error(ErrorKind::Null) => Value::Number(1.0),
        Value::Error(ErrorKind::Div0) => Value::Number(2.0),
        Value::Error(ErrorKind::Value) => Value::Number(3.0),
        Value::Error(ErrorKind::Ref) => Value::Number(4.0),
        Value::Error(ErrorKind::Name) => Value::Number(5.0),
        Value::Error(ErrorKind::Num) => Value::Number(6.0),
        Value::Error(ErrorKind::NA) => Value::Number(7.0),
        Value::Error(ErrorKind::Spill) => Value::Number(9.0),
        Value::Error(ErrorKind::Calc) => Value::Number(14.0),
        Value::Error(kind) => Value::Error(kind),
        Value::Blank | Value::Number(_) | Value::Text(_) | Value::Logical(_) => {
            Value::Error(ErrorKind::NA)
        }
    }
}
