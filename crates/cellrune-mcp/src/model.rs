use cellrune_interop::{
    ArithmeticSemanticsDto, CalculationDeltaSummaryDto, CellReferenceDto, ColorDto,
    DEFAULT_PAGE_SIZE, EditBatchDto, EditBatchV2Dto, EditReceiptDto, EditWriteReportDto,
    FinancialSolverSemanticsDto, FrozenPaneDto, InteropError, LocaleProfileDto, MAX_PAGE_SIZE,
    OutlineSpanDto, PreviewCursorDto, SheetSummaryDto, TableSummaryDto,
    TransactionDetailSectionDto, UnrestoredContentDto, WorkbookChangeV2Dto, WorkbookFingerprintDto,
    WorkbookSummaryDto, WorkbookTransactionReceiptDto, WriteLimitOptionsDto, WriteReportDto,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::McpError;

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

/// Input for one page of the details of an edit.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct EditDetailsArgs {
    /// Opaque resident workbook session identifier.
    pub(crate) session_id: String,
    /// `edit_id` an edit or a preview returned.
    pub(crate) edit_id: u64,
    /// List to read.
    pub(crate) section: EditDetailSection,
    /// Zero-based item offset; omitted or zero starts at the first item.
    #[serde(default)]
    pub(crate) offset: u64,
    /// Page size; omitted or zero selects the server default, with a hard maximum of 10,000.
    #[serde(default)]
    #[schemars(range(max = 10_000))]
    pub(crate) limit: u32,
}

/// One list of the details of an edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum EditDetailSection {
    /// Cells whose source content or format changed.
    ChangedCells,
    /// Cells whose source value or formula changed calculation semantics.
    CalculationChangedCells,
    /// Edit-schema-v2 changes that undo the edit when applied together, in order, as one batch.
    InverseChanges,
    /// Content the inverse changes cannot bring back.
    Unrestored,
}

/// Input for one page of a list a sheet's summary only counts.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SheetDetailsArgs {
    /// Opaque resident workbook session identifier.
    pub(crate) session_id: String,
    /// Case-insensitive sheet name.
    pub(crate) sheet: String,
    /// List to read.
    pub(crate) section: SheetDetailSection,
    /// Zero-based item offset; omitted or zero starts at the first item.
    #[serde(default)]
    pub(crate) offset: u64,
    /// Page size; omitted or zero selects the server default, with a hard maximum of 10,000.
    #[serde(default)]
    #[schemars(range(max = 10_000))]
    pub(crate) limit: u32,
}

/// One list a sheet's summary only counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SheetDetailSection {
    /// Merged ranges in A1 notation, sorted by top-left address.
    MergedRanges,
    /// Columns of the sheet's tables, table by table.
    TableColumns,
    /// Hidden rows as ascending A1 row ranges such as `2:4`, a filter's included.
    HiddenRows,
    /// Hidden columns as ascending A1 column ranges such as `D:F`.
    HiddenColumns,
    /// Rows in an outline group or summarizing a collapsed one, as ascending spans.
    RowOutlines,
    /// Columns in an outline group or summarizing a collapsed one, as ascending spans.
    ColumnOutlines,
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

/// Workbook metadata without the lists that grow with a sheet's content.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct WorkbookOverview {
    /// Interop schema version.
    pub(crate) schema_version: u32,
    /// Current monotonic semantic revision.
    pub(crate) semantic_revision: u64,
    /// Versioned history-independent semantic fingerprint.
    pub(crate) fingerprint: WorkbookFingerprintDto,
    /// Whether the session preserves an opened XLSX or XLSM package.
    pub(crate) document_backed: bool,
    /// `xlsx`, `xlsm`, or `new_xlsx`.
    pub(crate) document_kind: String,
    /// Workbook date system.
    pub(crate) date_system: String,
    /// Read-time compatibility diagnostic count.
    pub(crate) diagnostic_count: u64,
    /// The package's `fullCalcOnLoad` declaration, when present. When true, saved results may be
    /// placeholders and are not reliable without calculating.
    pub(crate) full_calculation_on_load: Option<bool>,
    /// Sheets in workbook order.
    pub(crate) sheets: Vec<SheetOverview>,
}

/// Metadata of one worksheet. `workbook_sheet_details` reads the lists that are only counted here;
/// a count other than `merged_range_count` is omitted when it is zero.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SheetOverview {
    /// Stable workbook-local sheet identifier.
    pub(crate) id: u32,
    /// Sheet name.
    pub(crate) name: String,
    /// `visible`, `hidden`, or `very_hidden`.
    pub(crate) visibility: String,
    /// Number of stored sparse cells.
    pub(crate) cell_count: u64,
    /// Smallest used rectangle, when the sheet is non-empty.
    pub(crate) used_range: Option<String>,
    /// Number of merged ranges.
    pub(crate) merged_range_count: u64,
    /// Tables owned by this sheet in XLSX declaration order.
    pub(crate) tables: Vec<TableOverview>,
    /// Worksheet-level autoFilter range in A1 notation, when the sheet declares one.
    pub(crate) auto_filter: Option<String>,
    /// Zero-based columns of the worksheet-level autoFilter that declare a filter condition.
    /// Omitted when none does.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) auto_filter_filtered_columns: Vec<u32>,
    /// Frozen rows and columns of the sheet's default view. Omitted when the sheet has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) frozen_pane: Option<FrozenPaneDto>,
    /// The sheet's tab color. Omitted when it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) tab_color: Option<ColorDto>,
    /// Number of ranges in section `hidden_rows`.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub(crate) hidden_row_range_count: u64,
    /// Number of ranges in section `hidden_columns`.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub(crate) hidden_column_range_count: u64,
    /// Number of spans in section `row_outlines`.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub(crate) row_outline_count: u64,
    /// Number of spans in section `column_outlines`.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub(crate) column_outline_count: u64,
}

const fn is_zero(count: &u64) -> bool {
    *count == 0
}

/// Metadata of one Excel table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct TableOverview {
    /// Stable table identifier, unique within the workbook.
    pub(crate) id: u32,
    /// Worksheet-local programmatic object-model name.
    pub(crate) name: String,
    /// Workbook-global formula and UI name; it may differ from `name`.
    pub(crate) display_name: String,
    /// Full table range in A1 notation, including header and totals rows.
    pub(crate) range: String,
    /// Declared header row count.
    pub(crate) header_row_count: u32,
    /// Declared totals row count.
    pub(crate) totals_row_count: u32,
    /// Number of columns; `workbook_sheet_details` reads their IDs and names.
    pub(crate) column_count: u64,
}

impl From<WorkbookSummaryDto> for WorkbookOverview {
    fn from(summary: WorkbookSummaryDto) -> Self {
        Self {
            schema_version: summary.schema_version,
            semantic_revision: summary.semantic_revision,
            fingerprint: summary.fingerprint,
            document_backed: summary.document_backed,
            document_kind: summary.document_kind,
            date_system: summary.date_system,
            diagnostic_count: summary.diagnostic_count,
            full_calculation_on_load: summary.full_calculation_on_load,
            sheets: summary
                .sheets
                .into_iter()
                .map(SheetOverview::from)
                .collect(),
        }
    }
}

impl From<SheetSummaryDto> for SheetOverview {
    fn from(sheet: SheetSummaryDto) -> Self {
        Self {
            id: sheet.id,
            name: sheet.name,
            visibility: sheet.visibility,
            cell_count: sheet.cell_count,
            used_range: sheet.used_range,
            merged_range_count: sheet.merged_ranges.len() as u64,
            tables: sheet.tables.into_iter().map(TableOverview::from).collect(),
            auto_filter: sheet.auto_filter,
            auto_filter_filtered_columns: sheet.auto_filter_filtered_columns,
            frozen_pane: sheet.frozen_pane,
            tab_color: sheet.tab_color,
            hidden_row_range_count: sheet.hidden_rows.len() as u64,
            hidden_column_range_count: sheet.hidden_columns.len() as u64,
            row_outline_count: sheet.row_outlines.len() as u64,
            column_outline_count: sheet.column_outlines.len() as u64,
        }
    }
}

impl From<TableSummaryDto> for TableOverview {
    fn from(table: TableSummaryDto) -> Self {
        Self {
            id: table.id,
            name: table.name,
            display_name: table.display_name,
            range: table.range,
            header_row_count: table.header_row_count,
            totals_row_count: table.totals_row_count,
            column_count: table.columns.len() as u64,
        }
    }
}

/// One page of one list of a sheet. Only the list of its section is present.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SheetDetailsPage {
    /// Interop schema version.
    pub(crate) schema_version: u32,
    /// Resolved sheet name.
    pub(crate) sheet: String,
    /// List this page belongs to.
    pub(crate) section: SheetDetailSection,
    /// Number of items in the list.
    pub(crate) total: u64,
    /// Offset of the first returned item.
    pub(crate) offset: u64,
    /// Offset for the next page, or `None` at the end.
    pub(crate) next_offset: Option<u64>,
    /// Items of sections `merged_ranges`, `hidden_rows`, and `hidden_columns`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) ranges: Option<Vec<String>>,
    /// Items of section `table_columns`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) table_columns: Option<Vec<TableColumnEntry>>,
    /// Items of sections `row_outlines` and `column_outlines`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) outlines: Option<Vec<OutlineSpanDto>>,
}

/// One table column with the table it belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct TableColumnEntry {
    /// Stable identifier of the table.
    pub(crate) table_id: u32,
    /// Stable identifier of the column within its table; survives column renames.
    pub(crate) id: u32,
    /// Column name.
    pub(crate) name: String,
    /// OOXML totals-row token (`sum`, `average`, ...), or null when the column declares none.
    pub(crate) totals_row_function: Option<String>,
}

impl SheetDetailsPage {
    /// Reads one page of `sheet`, the sheet `args` names.
    pub(crate) fn read(
        args: &SheetDetailsArgs,
        sheet: &SheetSummaryDto,
        limit: u32,
    ) -> Result<Self, McpError> {
        let mut page = Self {
            schema_version: cellrune_interop::INTEROP_SCHEMA_VERSION,
            sheet: sheet.name.clone(),
            section: args.section,
            total: 0,
            offset: args.offset,
            next_offset: None,
            ranges: None,
            table_columns: None,
            outlines: None,
        };
        match args.section {
            SheetDetailSection::MergedRanges => {
                page.ranges = Some(page.take(&sheet.merged_ranges, limit)?);
            }
            SheetDetailSection::HiddenRows => {
                page.ranges = Some(page.take(&sheet.hidden_rows, limit)?);
            }
            SheetDetailSection::HiddenColumns => {
                page.ranges = Some(page.take(&sheet.hidden_columns, limit)?);
            }
            SheetDetailSection::RowOutlines => {
                page.outlines = Some(page.take(&sheet.row_outlines, limit)?);
            }
            SheetDetailSection::ColumnOutlines => {
                page.outlines = Some(page.take(&sheet.column_outlines, limit)?);
            }
            SheetDetailSection::TableColumns => {
                let columns = sheet
                    .tables
                    .iter()
                    .flat_map(|table| table.columns.iter().map(|column| (table.id, column)))
                    .collect::<Vec<_>>();
                let columns = page.take(&columns, limit)?;
                page.table_columns = Some(
                    columns
                        .into_iter()
                        .map(|(table_id, column)| TableColumnEntry {
                            table_id,
                            id: column.id,
                            name: column.name.clone(),
                            totals_row_function: column.totals_row_function.clone(),
                        })
                        .collect(),
                );
            }
        }
        Ok(page)
    }

    /// Copies the page's items out of `items` and records where the next page starts.
    fn take<T: Clone>(&mut self, items: &[T], limit: u32) -> Result<Vec<T>, McpError> {
        let (page, next_offset) = page_slice(items, self.offset, limit)?;
        self.total = items.len() as u64;
        self.next_offset = next_offset;
        Ok(page.to_vec())
    }

    pub(crate) fn item_count(&self) -> usize {
        self.ranges.as_ref().map_or(0, Vec::len)
            + self.table_columns.as_ref().map_or(0, Vec::len)
            + self.outlines.as_ref().map_or(0, Vec::len)
    }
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
    pub(crate) summary: WorkbookOverview,
}

impl SessionStarted {
    pub(crate) fn new(session_id: String, summary: WorkbookSummaryDto) -> Self {
        Self {
            schema_version: cellrune_interop::INTEROP_SCHEMA_VERSION,
            session_id,
            summary: summary.into(),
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
    pub(crate) summary: WorkbookOverview,
}

impl SessionSummary {
    pub(crate) fn new(session_id: String, summary: WorkbookSummaryDto) -> Self {
        Self {
            schema_version: cellrune_interop::INTEROP_SCHEMA_VERSION,
            session_id,
            summary: summary.into(),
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

/// One installed or previewed edit without its lists, which `workbook_edit_details` pages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct EditSummary {
    /// Interop schema version.
    pub(crate) schema_version: u32,
    /// Session-local identifier `workbook_edit_details` takes. The session keeps the details of
    /// its last edit and of its last preview; a committed preview keeps its identifier.
    pub(crate) edit_id: u64,
    /// Revision checked before commit.
    pub(crate) base_revision: u64,
    /// Revision after the edit.
    pub(crate) result_revision: u64,
    /// Number of ordered operations applied.
    pub(crate) applied_change_count: u64,
    /// Number of cells whose source content or format changed.
    pub(crate) changed_cell_count: u64,
    /// Number of cells whose source value or formula changed calculation semantics.
    pub(crate) calculation_changed_cell_count: u64,
    /// Sheet IDs allocated by added, copied, and imported sheets.
    pub(crate) created_sheet_ids: Vec<u32>,
    /// Stable IDs of tables changed by the batch; given by `workbook_apply_changes_v2` only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) changed_table_ids: Option<Vec<u32>>,
    /// Whether formula, name, or sheet topology changed.
    pub(crate) topology_changed: bool,
    /// Whether workbook-wide calculation interpretation changed.
    pub(crate) calculation_metadata_changed: bool,
    /// Size of the inverse that undoes the edit; omitted when the edit has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) inverse: Option<EditInverseSummary>,
}

/// Size of the inverse of an edit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct EditInverseSummary {
    /// Number of changes in section `inverse_changes`.
    pub(crate) change_count: u64,
    /// Number of entries in section `unrestored`.
    pub(crate) unrestored_count: u64,
}

impl EditSummary {
    pub(crate) fn new(
        edit_id: u64,
        receipt: &EditReceiptDto,
        changed_table_ids: Option<Vec<u32>>,
    ) -> Self {
        Self {
            schema_version: receipt.schema_version,
            edit_id,
            base_revision: receipt.base_revision,
            result_revision: receipt.result_revision,
            applied_change_count: receipt.applied_change_count,
            changed_cell_count: receipt.changed_cells.len() as u64,
            calculation_changed_cell_count: receipt.calculation_changed_cells.len() as u64,
            created_sheet_ids: receipt.created_sheet_ids.clone(),
            changed_table_ids,
            topology_changed: receipt.topology_changed,
            calculation_metadata_changed: receipt.calculation_metadata_changed,
            inverse: receipt.inverse.as_ref().map(|inverse| EditInverseSummary {
                change_count: inverse.changes.len() as u64,
                unrestored_count: inverse.unrestored.len() as u64,
            }),
        }
    }
}

/// One page of one list of the details of an edit. Only the list of its section is present.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct EditDetailsPage {
    /// Interop schema version.
    pub(crate) schema_version: u32,
    /// Identifier of the edit.
    pub(crate) edit_id: u64,
    /// List this page belongs to.
    pub(crate) section: EditDetailSection,
    /// Number of items in the list.
    pub(crate) total: u64,
    /// Offset of the first returned item.
    pub(crate) offset: u64,
    /// Offset for the next page, or `None` at the end.
    pub(crate) next_offset: Option<u64>,
    /// Items of sections `changed_cells` and `calculation_changed_cells`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) cells: Option<Vec<CellReferenceDto>>,
    /// Items of section `inverse_changes`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) changes: Option<Vec<WorkbookChangeV2Dto>>,
    /// Items of section `unrestored`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) unrestored: Option<Vec<UnrestoredContentDto>>,
}

impl EditDetailsPage {
    /// Reads one page of `receipt`, the receipt `args` names.
    pub(crate) fn read(
        args: &EditDetailsArgs,
        receipt: &EditReceiptDto,
        limit: u32,
    ) -> Result<Self, McpError> {
        let inverse = receipt.inverse.as_ref();
        let mut page = Self {
            schema_version: receipt.schema_version,
            edit_id: args.edit_id,
            section: args.section,
            total: 0,
            offset: args.offset,
            next_offset: None,
            cells: None,
            changes: None,
            unrestored: None,
        };
        match args.section {
            EditDetailSection::ChangedCells => {
                page.cells = Some(page.take(&receipt.changed_cells, limit)?);
            }
            EditDetailSection::CalculationChangedCells => {
                page.cells = Some(page.take(&receipt.calculation_changed_cells, limit)?);
            }
            EditDetailSection::InverseChanges => {
                let changes = inverse.map_or(&[][..], |inverse| &inverse.changes);
                page.changes = Some(page.take(changes, limit)?);
            }
            EditDetailSection::Unrestored => {
                let unrestored = inverse.map_or(&[][..], |inverse| &inverse.unrestored);
                page.unrestored = Some(page.take(unrestored, limit)?);
            }
        }
        Ok(page)
    }

    /// Copies the page's items out of `items` and records where the next page starts.
    fn take<T: Clone>(&mut self, items: &[T], limit: u32) -> Result<Vec<T>, McpError> {
        let (page, next_offset) = page_slice(items, self.offset, limit)?;
        self.total = items.len() as u64;
        self.next_offset = next_offset;
        Ok(page.to_vec())
    }

    pub(crate) fn item_count(&self) -> usize {
        self.cells.as_ref().map_or(0, Vec::len)
            + self.changes.as_ref().map_or(0, Vec::len)
            + self.unrestored.as_ref().map_or(0, Vec::len)
    }
}

/// Returns the items of one page and the offset of the next, under the rules of the interop
/// session's pages.
fn page_slice<T>(items: &[T], offset: u64, limit: u32) -> Result<(&[T], Option<u64>), McpError> {
    let limit = match limit {
        0 => DEFAULT_PAGE_SIZE,
        1..=MAX_PAGE_SIZE => limit,
        _ => return Err(InteropError::page_limit().into()),
    };
    let start = usize::try_from(offset)
        .ok()
        .filter(|start| *start <= items.len())
        .ok_or_else(InteropError::page_offset)?;
    let end = start.saturating_add(limit as usize).min(items.len());
    Ok((
        items.get(start..end).unwrap_or_default(),
        (end < items.len()).then_some(end as u64),
    ))
}

/// Result of committing a retained preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct PreviewCommitted {
    /// Interop schema version.
    pub(crate) schema_version: u32,
    /// The committed edit.
    pub(crate) edit: EditSummary,
    /// The installed calculation; `workbook_changes_since` reads its cells.
    pub(crate) calculation_delta: CalculationDeltaSummaryDto,
    /// Base semantic fingerprint checked before installation.
    pub(crate) base_fingerprint: WorkbookFingerprintDto,
    /// Semantic fingerprint after the commit.
    pub(crate) result_fingerprint: WorkbookFingerprintDto,
}

impl PreviewCommitted {
    pub(crate) fn new(edit_id: u64, receipt: &WorkbookTransactionReceiptDto) -> Self {
        Self {
            schema_version: receipt.schema_version,
            edit: EditSummary::new(edit_id, &receipt.edit, None),
            calculation_delta: CalculationDeltaSummaryDto::from(&receipt.calculation_delta),
            base_fingerprint: receipt.base_fingerprint.clone(),
            result_fingerprint: receipt.result_fingerprint.clone(),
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
