use cellrune_interop::{
    ArithmeticSemanticsDto, EditBatchDto, EditBatchV2Dto, EditWriteReportDto,
    FinancialSolverSemanticsDto, LocaleProfileDto, PreviewCursorDto, TransactionDetailSectionDto,
    WorkbookSummaryDto, WriteLimitOptionsDto, WriteReportDto,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Empty input for creating a canonical workbook session.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateWorkbookArgs {}

/// Input for opening an existing workbook beneath an approved root.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct OpenWorkbookArgs {
    /// Absolute path to an existing XLSX or XLSM file beneath an approved root.
    pub(crate) path: String,
}

/// Input for opening an RFC 4180 CSV file beneath an approved root as a one-sheet workbook.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct OpenCsvArgs {
    /// Absolute path to an existing UTF-8 CSV file beneath an approved root.
    pub(crate) path: String,
    /// Name of the sheet the input is read into; omitted selects `Sheet1`.
    #[serde(default)]
    pub(crate) sheet_name: Option<String>,
    /// Field delimiter: `,`, `;`, a tab, `|`, or a space; omitted selects `,`.
    #[serde(default)]
    pub(crate) delimiter: Option<String>,
    /// Most cells holding a value the input may give, at most the read limit on the cells of one
    /// worksheet, which a larger value or an omitted one selects.
    #[serde(default)]
    pub(crate) max_cells: Option<u64>,
}

/// Input for exporting one calculated sheet as CSV text.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ExportCsvArgs {
    /// Opaque resident workbook session identifier.
    pub(crate) session_id: String,
    /// Case-insensitive sheet name.
    pub(crate) sheet: String,
    /// Field delimiter: `,`, `;`, a tab, `|`, or a space; omitted selects `,`.
    #[serde(default)]
    pub(crate) delimiter: Option<String>,
    /// Most cells the output may hold, counted over the rectangle from A1 through the last used
    /// row and column; omitted leaves the output unlimited.
    #[serde(default)]
    pub(crate) max_cells: Option<u64>,
}

/// One sheet exported as RFC 4180 CSV text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CsvExported {
    /// Session the sheet belongs to.
    pub(crate) session_id: String,
    /// Requested sheet name.
    pub(crate) sheet: String,
    /// CSV text with CRLF after every record.
    pub(crate) csv: String,
}

/// Input identifying one resident workbook session.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SessionArgs {
    /// Opaque session identifier returned by `workbook_create` or `workbook_open`.
    pub(crate) session_id: String,
}

/// Input for one bounded page of a sheet's read-only metadata entries.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SheetPageArgs {
    /// Opaque resident workbook session identifier.
    pub(crate) session_id: String,
    /// Case-insensitive sheet name.
    pub(crate) sheet: String,
    /// Zero-based entry offset; omitted or zero starts at the first entry.
    #[serde(default)]
    pub(crate) offset: u64,
    /// Page size; omitted or zero selects the server default, with a hard maximum of 10,000.
    #[serde(default)]
    #[schemars(range(max = 10_000))]
    pub(crate) limit: u32,
}

/// Input for one bounded page of a workbook-wide list.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct WorkbookPageArgs {
    /// Opaque resident workbook session identifier.
    pub(crate) session_id: String,
    /// Zero-based entry offset; omitted or zero starts at the first entry.
    #[serde(default)]
    pub(crate) offset: u64,
    /// Page size; omitted or zero selects the server default, with a hard maximum of 10,000.
    #[serde(default)]
    #[schemars(range(max = 10_000))]
    pub(crate) limit: u32,
}

/// Input for parsing one formula against a sheet without writing it.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CheckFormulaArgs {
    /// Opaque resident workbook session identifier.
    pub(crate) session_id: String,
    /// Case-insensitive name of the sheet unqualified references are read on.
    pub(crate) sheet: String,
    /// User formula text with a leading `=`.
    pub(crate) formula: String,
}

/// Input for calculating one formula at a cell without writing it.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct EvaluateFormulaArgs {
    /// Opaque resident workbook session identifier.
    pub(crate) session_id: String,
    /// Case-insensitive sheet name.
    pub(crate) sheet: String,
    /// Unqualified A1 address of the cell the formula is calculated in.
    pub(crate) address: String,
    /// User formula text with a leading `=`.
    pub(crate) formula: String,
    /// Milliseconds after which the calculation stops and the tool fails as cancelled; omitted
    /// leaves it unbounded.
    #[serde(default)]
    #[schemars(range(min = 1))]
    pub(crate) timeout_ms: Option<u64>,
}

/// Input for inspecting one defined name.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct InspectDefinedNameArgs {
    /// Opaque resident workbook session identifier.
    pub(crate) session_id: String,
    /// Case-insensitive defined-name spelling.
    pub(crate) name: String,
    /// Case-insensitive sheet whose local names are found first and against which an unqualified
    /// reference is read; omitted finds only workbook-level names.
    #[serde(default)]
    pub(crate) current_sheet: Option<String>,
}

/// Input for one bounded page of a cell's precedents or dependents.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CellDependencyArgs {
    /// Opaque resident workbook session identifier.
    pub(crate) session_id: String,
    /// Case-insensitive sheet name.
    pub(crate) sheet: String,
    /// Unqualified A1 address of the cell.
    pub(crate) address: String,
    /// Zero-based entry offset; omitted or zero starts at the first entry.
    #[serde(default)]
    pub(crate) offset: u64,
    /// Page size; omitted or zero selects the server default, with a hard maximum of 10,000.
    #[serde(default)]
    #[schemars(range(max = 10_000))]
    pub(crate) limit: u32,
}

impl CellDependencyArgs {
    pub(crate) fn request(self) -> cellrune_interop::CellDependencyRequestDto {
        cellrune_interop::CellDependencyRequestDto {
            sheet: self.sheet,
            address: self.address,
            offset: self.offset,
            limit: self.limit,
        }
    }
}

/// Input for one bounded row-major page of cell formats.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReadFormatsArgs {
    /// Opaque resident workbook session identifier.
    pub(crate) session_id: String,
    /// Case-insensitive sheet name.
    pub(crate) sheet: String,
    /// Inclusive unqualified A1 start address.
    pub(crate) start: String,
    /// Inclusive unqualified A1 end address.
    pub(crate) end: String,
    /// Zero-based row-major cell offset; omitted or zero starts at the first cell.
    #[serde(default)]
    pub(crate) offset: u64,
    /// Page size; omitted or zero selects the server default, with a hard maximum of 10,000.
    #[serde(default)]
    #[schemars(range(max = 10_000))]
    pub(crate) limit: u32,
}

/// Input for one bounded row-major range page.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReadRangeArgs {
    /// Opaque resident workbook session identifier.
    pub(crate) session_id: String,
    /// Case-insensitive sheet name.
    pub(crate) sheet: String,
    /// Inclusive unqualified A1 start address.
    pub(crate) start: String,
    /// Inclusive unqualified A1 end address.
    pub(crate) end: String,
    /// Zero-based row-major cell offset; omitted or zero starts at the first cell.
    #[serde(default)]
    pub(crate) offset: u64,
    /// Page size; omitted or zero selects the server default, with a hard maximum of 10,000.
    #[serde(default)]
    #[schemars(range(max = 10_000))]
    pub(crate) limit: u32,
    /// Leave out empty cells; offset and limit still count every position, and in the compact
    /// form only each row's trailing empty cells are left out.
    #[serde(default)]
    pub(crate) omit_empty: bool,
    /// Return each cell's address and value in `values` instead of full cell objects.
    #[serde(default)]
    pub(crate) values_only: bool,
    /// Return the page's values in `rows`, grouped by worksheet row and without addresses.
    #[serde(default)]
    pub(crate) compact: bool,
    /// Largest serialized page in bytes; the page is then the longest prefix that fits and
    /// `next_offset` continues after it. The page counts once here, without the text copy a tool
    /// result carries beside it.
    #[serde(default)]
    #[schemars(range(min = 1))]
    pub(crate) max_bytes: Option<u64>,
    /// Add each cell's display text: its value rendered with its number format, in the
    /// workbook's date system and the current calculation's locale. A cell without an established
    /// display has none.
    #[serde(default)]
    pub(crate) display_text: bool,
}

/// Input for a bounded static formula-capability page.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CapabilityArgs {
    /// Opaque resident workbook session identifier.
    pub(crate) session_id: String,
    /// Optional finite Excel serial returned by `TODAY()`.
    pub(crate) today_serial: Option<f64>,
    /// Optional finite Excel serial returned by `NOW()`.
    pub(crate) now_serial: Option<f64>,
    /// Fifteen-digit arithmetic policy: near-zero correction, comparison, and rounding; omitted
    /// selects Excel's rules.
    #[serde(default)]
    pub(crate) arithmetic_semantics: ArithmeticSemanticsDto,
    /// Financial convergence policy; omitted selects Microsoft's function-specific budgets.
    #[serde(default)]
    pub(crate) financial_solver_semantics: FinancialSolverSemanticsDto,
    /// Zero-based formula-entry offset; omitted or zero starts at the first formula.
    #[serde(default)]
    pub(crate) offset: u64,
    /// Page size; omitted or zero selects the server default, with a hard maximum of 10,000.
    #[serde(default)]
    #[schemars(range(max = 10_000))]
    pub(crate) limit: u32,
}

/// Input for one optimistic, atomic workbook edit batch.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ApplyChangesArgs {
    /// Opaque resident workbook session identifier.
    pub(crate) session_id: String,
    /// Current semantic revision that must still match when the batch commits.
    pub(crate) expected_revision: u64,
    /// Ordered typed changes committed together or not at all.
    #[serde(flatten)]
    pub(crate) batch: EditBatchDto,
}

/// Input for copying a worksheet from one resident workbook into another.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ImportSheetArgs {
    /// Opaque resident workbook session identifier of the workbook that receives the sheet.
    pub(crate) session_id: String,
    /// Current semantic revision of the receiving workbook that must still match.
    pub(crate) expected_revision: u64,
    /// Session identifier of the workbook the sheet is copied from; it may equal `session_id`.
    pub(crate) source_session_id: String,
    /// Case-insensitive name of the worksheet to copy.
    pub(crate) sheet: String,
    /// Zero-based tab position the sheet takes in the receiving workbook.
    pub(crate) position: u32,
}

/// Input for one optimistic, atomic edit-schema-v2 batch.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ApplyChangesV2Args {
    /// Opaque resident workbook session identifier.
    pub(crate) session_id: String,
    /// Current semantic revision that must still match when the batch commits.
    pub(crate) expected_revision: u64,
    /// Ordered v1 or stable-ID table changes committed together or not at all.
    #[serde(flatten)]
    pub(crate) batch: EditBatchV2Dto,
}

/// Input for one full or incremental workbook recalculation.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct RecalculateArgs {
    /// Opaque resident workbook session identifier.
    pub(crate) session_id: String,
    /// `auto`, `incremental`, or `full`; omitted selects `auto`.
    #[serde(default)]
    pub(crate) mode: cellrune_interop::RecalculationModeDto,
    /// Optional finite Excel serial returned by `TODAY()`.
    pub(crate) today_serial: Option<f64>,
    /// Optional finite Excel serial returned by `NOW()`.
    pub(crate) now_serial: Option<f64>,
    /// Optional seed, 0 through 4294967295, that `RAND()`, `RANDBETWEEN()`, and `RANDARRAY()`
    /// draw from; the same seed repeats every draw.
    pub(crate) random_seed: Option<u32>,
    /// Optional locale conventions: `{"locale": "ko-KR"}` writes `DOLLAR` in won, reads `₩5` but not
    /// `$5` or `1/15/2024` as a number, counts Hangul as two bytes, and labels `GROUPBY` totals
    /// `합계`; `display_language` sets the labels apart. Omitted selects en-US.
    pub(crate) locale_profile: Option<LocaleProfileDto>,
    /// Fifteen-digit arithmetic policy: near-zero correction, comparison, and rounding; omitted
    /// selects Excel's rules.
    #[serde(default)]
    pub(crate) arithmetic_semantics: ArithmeticSemanticsDto,
    /// Financial convergence policy; omitted selects Microsoft's function-specific budgets.
    #[serde(default)]
    pub(crate) financial_solver_semantics: FinancialSolverSemanticsDto,
    /// Milliseconds after which the calculation stops and the tool fails as cancelled; omitted
    /// leaves it unbounded.
    #[serde(default)]
    #[schemars(range(min = 1))]
    pub(crate) timeout_ms: Option<u64>,
}

/// Input for bounded calculation of explicitly requested cells.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CalculateTargetsArgs {
    /// Opaque resident workbook session identifier.
    pub(crate) session_id: String,
    /// Cells and inclusive rectangles to return, deduplicated in sheet-ID and row-major order.
    #[serde(deserialize_with = "cellrune_interop::deserialize_objects")]
    #[schemars(length(min = 1, max = 1024))]
    pub(crate) targets: Vec<cellrune_interop::CalculationTargetDto>,
    /// Deterministic calculation inputs; omission uses the core defaults.
    #[serde(default, deserialize_with = "cellrune_interop::deserialize_object")]
    pub(crate) options: TargetCalculationOptionsArgs,
    /// Request limits, capped by the server at 1024 targets, 10000 results, and 100000 evaluator invocations.
    #[serde(default, deserialize_with = "cellrune_interop::deserialize_object")]
    pub(crate) limits: cellrune_interop::TargetCalculationLimitsDto,
    /// What a precedent formula CellRune cannot calculate gives the requested cells reading it:
    /// `unavailable` by default, or `saved_result` for the result saved in the file while it is
    /// current.
    #[serde(default)]
    pub(crate) uncalculable_precedents: cellrune_interop::UncalculablePrecedentsDto,
    /// Milliseconds after which the calculation stops and the tool fails as cancelled; omitted
    /// leaves it unbounded.
    #[serde(default)]
    #[schemars(range(min = 1))]
    pub(crate) timeout_ms: Option<u64>,
}

/// Deterministic inputs for a target calculation. Calculation limits are absent because raising
/// them is the operator's decision, not the client's.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct TargetCalculationOptionsArgs {
    /// Excel serial returned by `TODAY()`.
    pub(crate) today_serial: Option<f64>,
    /// Excel serial returned by `NOW()`.
    pub(crate) now_serial: Option<f64>,
    /// Seed that `RAND()`, `RANDBETWEEN()`, and `RANDARRAY()` draw from.
    pub(crate) random_seed: Option<u32>,
    /// Locale conventions; omitted selects en-US.
    pub(crate) locale_profile: Option<LocaleProfileDto>,
    /// Whether Excel's fifteen-digit rules apply: near-zero correction, comparison, and rounding.
    #[serde(default)]
    pub(crate) arithmetic_semantics: ArithmeticSemanticsDto,
    /// Policy for `IRR`, `XIRR`, and `RATE` convergence.
    #[serde(default)]
    pub(crate) financial_solver_semantics: FinancialSolverSemanticsDto,
}

/// Input for one page of the cells an installed recalculation changed.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ChangesSinceArgs {
    /// Opaque resident workbook session identifier.
    pub(crate) session_id: String,
    /// Exclusive installed-delta cursor; omitted or zero starts at the earliest retained delta.
    #[serde(default)]
    pub(crate) cursor: u64,
    /// Zero-based offset among the cells of the first delta after the cursor; pass `next_offset`
    /// back with `next_cursor`.
    #[serde(default)]
    pub(crate) offset: u64,
    /// Cell count; omitted or zero selects the server default, with a hard maximum of 10,000.
    #[serde(default)]
    #[schemars(range(max = 10_000))]
    pub(crate) limit: u32,
}

/// Input for an immutable, retained edit-and-calculation preview.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct PreviewChangesArgs {
    /// Opaque resident workbook session identifier.
    pub(crate) session_id: String,
    /// Current semantic revision that must still match when the candidate is captured.
    pub(crate) expected_revision: u64,
    /// Ordered v1 or stable-ID table changes evaluated without changing the live workbook.
    #[serde(flatten)]
    pub(crate) batch: EditBatchV2Dto,
    /// `auto`, `incremental`, or `full`; omitted selects `auto`.
    #[serde(default)]
    pub(crate) mode: cellrune_interop::RecalculationModeDto,
    /// Optional finite Excel serial returned by `TODAY()`.
    pub(crate) today_serial: Option<f64>,
    /// Optional finite Excel serial returned by `NOW()`.
    pub(crate) now_serial: Option<f64>,
    /// Optional seed, 0 through 4294967295, that `RAND()`, `RANDBETWEEN()`, and `RANDARRAY()`
    /// draw from; the same seed repeats every draw.
    pub(crate) random_seed: Option<u32>,
    /// Optional locale conventions: `{"locale": "ko-KR"}` writes `DOLLAR` in won, reads `₩5` but not
    /// `$5` or `1/15/2024` as a number, counts Hangul as two bytes, and labels `GROUPBY` totals
    /// `합계`; `display_language` sets the labels apart. Omitted selects en-US.
    pub(crate) locale_profile: Option<LocaleProfileDto>,
    /// Fifteen-digit arithmetic policy: near-zero correction, comparison, and rounding; omitted
    /// selects Excel's rules.
    #[serde(default)]
    pub(crate) arithmetic_semantics: ArithmeticSemanticsDto,
    /// Financial convergence policy; omitted selects Microsoft's function-specific budgets.
    #[serde(default)]
    pub(crate) financial_solver_semantics: FinancialSolverSemanticsDto,
    /// Milliseconds after which the calculation stops and the tool fails as cancelled; omitted
    /// leaves it unbounded.
    #[serde(default)]
    #[schemars(range(min = 1))]
    pub(crate) timeout_ms: Option<u64>,
}

/// Input for one opaque-cursor page of a retained preview report section.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct PreviewChangesPageArgs {
    /// Opaque resident workbook session identifier.
    pub(crate) session_id: String,
    /// Session-local preview identifier returned by `workbook_preview_changes`.
    pub(crate) preview_id: u64,
    /// Report detail section to page.
    pub(crate) section: TransactionDetailSectionDto,
    /// Opaque cursor returned by the preceding page for this same preview.
    // `default` only restores the omitted-cursor reading that `deserialize_with` removes, so the
    // schema keeps no default.
    #[serde(
        default,
        deserialize_with = "cellrune_interop::deserialize_optional_object"
    )]
    #[schemars(!default)]
    pub(crate) cursor: Option<PreviewCursorDto>,
    /// Item count; omitted or zero selects the interop default, with a hard maximum of 1,000.
    #[serde(default)]
    #[schemars(range(max = 1_000))]
    pub(crate) limit: u32,
}

/// Input identifying one retained preview for commitment or disposal.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct PreviewIdArgs {
    /// Opaque resident workbook session identifier.
    pub(crate) session_id: String,
    /// Session-local preview identifier returned by `workbook_preview_changes`.
    pub(crate) preview_id: u64,
}

/// Input for saving a session's edits into its source package without calculating.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SaveEditsArgs {
    /// Opaque resident workbook session identifier of a workbook opened from a file.
    pub(crate) session_id: String,
    /// Absolute destination path with an existing parent beneath an approved root.
    pub(crate) path: String,
    /// Replace an existing file; also requires the server's `--allow-overwrite` opt-in.
    #[serde(default)]
    pub(crate) replace_existing: bool,
    /// Mark the file whose saved results are as current as those of the opened file, so that
    /// `uncalculable_precedents: saved_result` takes them after the file is opened again.
    #[serde(default)]
    pub(crate) saved_result_mark: bool,
    /// Package write limits; each omitted limit keeps its core default, and each may be at most
    /// the server's `--write-limit-multiplier` times that default.
    #[serde(default)]
    pub(crate) write_limits: WriteLimitOptionsDto,
}

/// Input for a verified, atomic workbook Save As operation.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SaveWorkbookArgs {
    /// Opaque resident workbook session identifier.
    pub(crate) session_id: String,
    /// Absolute destination path with an existing parent beneath an approved root.
    pub(crate) path: String,
    /// Invalidate stale caches for unavailable formulas instead of rejecting an incomplete save.
    #[serde(default)]
    pub(crate) invalidate_unavailable: bool,
    /// Replace an existing file; also requires the server's `--allow-overwrite` opt-in.
    #[serde(default)]
    pub(crate) replace_existing: bool,
    /// Package write limits; each omitted limit keeps its core default, and each may be at most
    /// the server's `--write-limit-multiplier` times that default.
    #[serde(default)]
    pub(crate) write_limits: WriteLimitOptionsDto,
}

/// Result of creating or opening one resident workbook session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SessionStarted {
    /// Interop schema version.
    pub(crate) schema_version: u32,
    /// New opaque resident workbook session identifier.
    pub(crate) session_id: String,
    /// Initial workbook and sheet metadata.
    pub(crate) summary: WorkbookSummaryDto,
}

impl SessionStarted {
    pub(crate) fn new(session_id: String, summary: WorkbookSummaryDto) -> Self {
        Self {
            schema_version: cellrune_interop::INTEROP_SCHEMA_VERSION,
            session_id,
            summary,
        }
    }
}

/// Result of reading metadata for one resident workbook session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SessionSummary {
    /// Interop schema version.
    pub(crate) schema_version: u32,
    /// Opaque resident workbook session identifier.
    pub(crate) session_id: String,
    /// Current workbook and sheet metadata.
    pub(crate) summary: WorkbookSummaryDto,
}

impl SessionSummary {
    pub(crate) fn new(session_id: String, summary: WorkbookSummaryDto) -> Self {
        Self {
            schema_version: cellrune_interop::INTEROP_SCHEMA_VERSION,
            session_id,
            summary,
        }
    }
}

/// Result of closing one resident workbook session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SessionClosed {
    /// Interop schema version.
    pub(crate) schema_version: u32,
    /// Opaque identifier of the removed workbook session.
    pub(crate) session_id: String,
    /// Always true for a successful close.
    pub(crate) closed: bool,
}

impl SessionClosed {
    pub(crate) fn new(session_id: String) -> Self {
        Self {
            schema_version: cellrune_interop::INTEROP_SCHEMA_VERSION,
            session_id,
            closed: true,
        }
    }
}

/// Result of discarding a retained preview without changing the live workbook.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct PreviewDiscarded {
    /// Interop schema version.
    pub(crate) schema_version: u32,
    /// Opaque resident workbook session identifier.
    pub(crate) session_id: String,
    /// Session-local preview identifier that was discarded.
    pub(crate) preview_id: u64,
    /// Always true for a successful discard.
    pub(crate) discarded: bool,
}

impl PreviewDiscarded {
    pub(crate) fn new(session_id: String, preview_id: u64) -> Self {
        Self {
            schema_version: cellrune_interop::INTEROP_SCHEMA_VERSION,
            session_id,
            preview_id,
            discarded: true,
        }
    }
}

/// Result of saving a session's edits into its source package without calculating.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct WorkbookEditsSaved {
    /// Interop schema version.
    pub(crate) schema_version: u32,
    /// Opaque resident workbook session identifier.
    pub(crate) session_id: String,
    /// Normalized destination path beneath the approved root.
    pub(crate) destination: String,
    /// Affected formulas, rewritten and removed parts, and package identities.
    pub(crate) report: EditWriteReportDto,
}

impl WorkbookEditsSaved {
    pub(crate) fn new(session_id: String, destination: String, report: EditWriteReportDto) -> Self {
        Self {
            schema_version: cellrune_interop::INTEROP_SCHEMA_VERSION,
            session_id,
            destination,
            report,
        }
    }
}

/// Result of a verified, atomic workbook Save As operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct WorkbookSaved {
    /// Interop schema version.
    pub(crate) schema_version: u32,
    /// Opaque resident workbook session identifier.
    pub(crate) session_id: String,
    /// Normalized destination path beneath the approved root.
    pub(crate) destination: String,
    /// Exact package materialization report.
    pub(crate) report: WriteReportDto,
}

impl WorkbookSaved {
    pub(crate) fn new(session_id: String, destination: String, report: WriteReportDto) -> Self {
        Self {
            schema_version: cellrune_interop::INTEROP_SCHEMA_VERSION,
            session_id,
            destination,
            report,
        }
    }
}
