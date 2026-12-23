use super::value::ErrorKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum SheetSpanPolicy {
    CollectAcrossSheets,
    ReturnExcelError(ErrorKind),
    Unsupported,
}

/// What a 3-D reference is where a value is read, as Excel 16.0 gives it for an operand, for an
/// argument that takes one value, and for a formula that is the reference alone.
pub(super) const SHEET_SPAN_AS_VALUE: ErrorKind = ErrorKind::Ref;

pub(super) const ARRAY_EXPRESSION_POLICY: SheetSpanPolicy =
    SheetSpanPolicy::ReturnExcelError(SHEET_SPAN_AS_VALUE);
