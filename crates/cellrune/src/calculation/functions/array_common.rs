use super::super::eval::{Engine, EvalContext};
use super::super::limits::CalculationLimitKind;
use super::super::runtime::Array;
use super::super::value::{ErrorKind, Value};

pub(super) fn validate_array_input(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    array: &Array,
) -> Result<(), ErrorKind> {
    engine.charge_function_iterations(context, cell_count(array.rows, array.cols)?)?;
    for value in &array.data {
        poll_cancellation(context)?;
        if let Value::Error(kind) = value
            && kind.is_engine_issue()
        {
            return Err(*kind);
        }
    }
    Ok(())
}

pub(super) fn cell_count(rows: u32, cols: u32) -> Result<u64, ErrorKind> {
    u64::from(rows)
        .checked_mul(u64::from(cols))
        .ok_or(ErrorKind::Num)
}

/// How many values a scan reads between polls of cancellation.
const CANCELLATION_POLL_INTERVAL: u64 = 256;

/// Polls cancellation at every [`CANCELLATION_POLL_INTERVAL`]th `index` of a scan. A scan over
/// values in memory reads no cell, whose read would poll, so a long one would otherwise run to its
/// end after cancellation.
pub(super) fn poll_cancellation_at(context: EvalContext<'_>, index: u64) -> Result<(), ErrorKind> {
    if index.is_multiple_of(CANCELLATION_POLL_INTERVAL) {
        poll_cancellation(context)
    } else {
        Ok(())
    }
}

pub(super) fn poll_cancellation(context: EvalContext<'_>) -> Result<(), ErrorKind> {
    if context.is_cancelled() {
        Err(ErrorKind::ResourceLimit(
            CalculationLimitKind::FunctionIterations,
        ))
    } else {
        Ok(())
    }
}
