//! Typed, versioned services shared by CellRune language bindings and local MCP.
//!
//! The crate intentionally owns no spreadsheet semantics. It validates transport-facing inputs,
//! converts them into `cellrune` domain types, and converts domain results back into owned DTOs.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod authoring_dto;
mod change_dto;
mod convert;
mod csv;
mod dependencies;
mod detail_dto;
mod diagnostic;
mod dto;
mod error;
mod error_code;
mod format_convert;
mod format_dto;
mod formula_check;
mod formula_evaluation;
mod json_object;
mod phonetic;
mod service;
mod sheet_metadata;
mod targeted;
mod usage_count;
mod validation_dto;
mod values;
pub use service::{CompletedTargetRequest, PreparedFormulaEvaluation, PreparedTargetRequest};
pub use targeted::{
    CalculationTargetDto, TargetCalculationCellDto, TargetCalculationLimitsDto,
    TargetCalculationRequestDto, TargetCalculationResultDto, TargetCalculationScopeDto,
    UncalculablePrecedentsDto,
};

pub use authoring_dto::{ClearedContentDto, SheetChangeV2Dto};
pub use cellrune::{CancellationToken, ImportedSheet};
pub use csv::{CsvReadOptionsDto, CsvWriteRequestDto};
pub use dependencies::{
    AffectedFormulaPageDto, CellDependencyRequestDto, DependentDto, DependentPageDto, PrecedentDto,
    PrecedentPageDto,
};
pub use detail_dto::{CalculationDeltaCellPageDto, CalculationDeltaSummaryDto};
pub use diagnostic::{
    DiagnosticDto, DiagnosticLocationDto, DiagnosticPageDto, MAX_WRITE_REPORT_DIAGNOSTICS,
    WorkbookPageRequestDto,
};
pub use dto::{
    ArithmeticSemanticsDto, CalculationDeltaCellDto, CalculationDeltaDto, CalculationDeltaPageDto,
    CalculationIssueDto, CalculationLimitOptionsDto, CalculationLimitsDto, CalculationOptionsDto,
    CalculationOptionsReportDto, CalculationReportDto, CalculationResultDto, CapabilityEntryDto,
    CapabilityPageDto, CellDto, CellReferenceDto, CellValueDto, DateSystemDto, DefinedNameDto,
    DefinedNameDynamicKindDto, DefinedNameExternalTargetKindDto, DefinedNameInspectionDto,
    DefinedNameInspectionRequestDto, DefinedNameInspectionResultDto, DefinedNameInvalidReasonDto,
    DefinedNamePageDto, DefinedNameReferenceAreaDto, DefinedNameSheetSpanDto,
    DefinedNameUnsupportedReasonDto, DisplayFormatRequestDto, DisplayFormatResultDto, EditBatchDto,
    EditBatchV2Dto, EditInverseDto, EditReceiptDto, EditReceiptV2Dto, EditWriteOptionsDto,
    EditWriteReportDto, FinancialSolverSemanticsDto, FunctionCatalogEntryDto,
    FunctionCatalogPageDto, FunctionCatalogPageRequestDto, FunctionCatalogReportDto,
    FunctionUsageEntryDto, FunctionUsageReportDto, LocaleDto, LocaleProfileDto,
    MaterializedResultOriginDto, NumberFormatDto, OutlineSpanDto, PreviewChangesDto,
    PreviewCursorDto, ProviderIdentityDto, RangePageDto, RangeRequestDto, ReadLimitOptionsDto,
    RecalculationModeDto, SavedValueStateDto, SheetSummaryDto, TableChangeV2Dto, TableColumnDto,
    TableSummaryDto, TransactionDetailCountsDto, TransactionDetailItemDto,
    TransactionDetailSectionDto, TransactionImpactCoverageDto, TransactionImpactPageDto,
    UnrestoredContentDto, WorkbookChangeDto, WorkbookChangeV2Dto, WorkbookFingerprintDto,
    WorkbookSummaryDto, WorkbookTransactionReceiptDto, WorkbookTransactionReportDto,
    WritableCellValueDto, WriteLimitOptionsDto, WriteOptionsDto, WriteReportDto,
};
pub use error::{ErrorDetails, InteropError, InteropErrorKind, LimitDiagnosticsDto};
pub use format_dto::{
    AlignmentDto, AlignmentEditDto, BorderDto, BorderEdgeDto, BorderEditDto, CellFormatDto,
    CellFormatEntryDto, CellFormatPageDto, ColorDto, ColumnWidthDto, FillDto, FontDto, FontEditDto,
    FormatChangeV2Dto, PatternFillDto, RowHeightDto,
};
pub use formula_check::{
    FormulaCheckDto, FormulaCheckFunctionDto, FormulaCheckReferenceDto, FormulaCheckRequestDto,
    FormulaParseErrorDto,
};
pub use formula_evaluation::{FormulaEvaluationDto, FormulaEvaluationRequestDto, FormulaSpillDto};
pub use json_object::{deserialize_object, deserialize_objects, deserialize_optional_object};
pub use phonetic::{
    FrozenPaneDto, PhoneticCellDto, PhoneticPageDto, PhoneticPropertiesDto, PhoneticRunDto,
};
pub use service::{
    CompletedPreview, CompletedRecalculation, DEFAULT_PAGE_SIZE, DEFAULT_PREVIEW_PAGE_SIZE,
    MAX_PAGE_SIZE, MAX_PREVIEW_PAGE_SIZE, MAX_RANGE_VALUE_CELLS, PreparedChanges,
    PreparedChangesV2, PreparedEditsSave, PreparedPreview, PreparedRecalculation,
    PreparedWorkbookSave, WorkbookPage, WorkbookSession, format_display_text, function_catalog,
    function_catalog_page, workbook_page,
};
pub use sheet_metadata::{
    CommentDto, CommentPageDto, CommentReplyDto, DataValidationDto, DataValidationPageDto,
    HyperlinkDto, HyperlinkPageDto, SheetPageRequestDto,
};
pub use validation_dto::DataValidationChangeV2Dto;
pub use values::{
    RangeCellValueDto, RangeReadOptionsDto, RangeValueDto, RangeValuesDto, RangeValuesRequestDto,
    RangeWriteRequestDto, UnavailableValueDto,
};

/// Version of the serialized interop contract.
pub const INTEROP_SCHEMA_VERSION: u32 = 2;

/// Version of function usage reports with decimal-string JSON call counts.
pub const INTEROP_FUNCTION_USAGE_SCHEMA_VERSION: u32 = 2;

/// Version of the parallel table-authoring edit contract, which its receipts carry in place of
/// [`INTEROP_SCHEMA_VERSION`]. The two versions count separately and may be equal, so the
/// request a receipt answers, not its version, tells the contracts apart.
pub const INTEROP_EDIT_SCHEMA_V2: u32 = 2;
