use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::DiagnosticDto;

/// Transport-safe arithmetic compatibility policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub enum ArithmeticSemanticsDto {
    /// Apply Excel's fifteen-digit rules: near-zero correction, comparison, and rounding.
    #[default]
    #[serde(rename = "excel_near_zero")]
    ExcelNearZero,
    /// Use the binary values unchanged for correction, comparison, and rounding.
    #[serde(rename = "ieee_754")]
    Ieee754,
}

/// Transport-safe iterative financial solver policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FinancialSolverSemanticsDto {
    /// Apply Microsoft's function-specific iteration budget and tolerance.
    #[default]
    ExcelIterationBudget,
    /// Search longer and converge tighter than Excel.
    ExtendedSearch,
}

/// A built-in locale, written as its BCP 47 tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub enum LocaleDto {
    /// English (United States).
    #[default]
    #[serde(rename = "en-US")]
    EnUs,
    /// Korean (Korea).
    #[serde(rename = "ko-KR")]
    KoKr,
}

impl LocaleDto {
    /// Reads a BCP 47 tag, `en-US` or `ko-KR`, as bindings receive it.
    ///
    /// # Errors
    /// Returns `interop.calculation.locale_profile_invalid` for any other text.
    pub fn from_tag(tag: &str) -> Result<Self, crate::InteropError> {
        match tag {
            "en-US" => Ok(Self::EnUs),
            "ko-KR" => Ok(Self::KoKr),
            _ => Err(crate::InteropError::invalid_locale_profile()),
        }
    }
}

/// Locale conventions: the regional format of `DOLLAR`, `TEXT` names, reading text as a number,
/// and the double-byte text functions, and the language of the `GROUPBY` and `PIVOTBY` total
/// labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LocaleProfileDto {
    /// Regional-format locale.
    pub locale: LocaleDto,
    /// Language of generated labels; omitted follows `locale`.
    #[serde(default)]
    pub display_language: Option<LocaleDto>,
}

/// A workbook date system, as `WorkbookSummaryDto::date_system` writes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub enum DateSystemDto {
    /// The 1900 date system, with serial 60 as 1900-02-29.
    #[default]
    #[serde(rename = "excel_1900")]
    Excel1900,
    /// The 1904 date system.
    #[serde(rename = "excel_1904")]
    Excel1904,
}

/// A value and number-format code to render as the text a cell shows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DisplayFormatRequestDto {
    /// The cell value.
    pub value: WritableCellValueDto,
    /// The number-format code, such as `#,##0.00` or `yyyy-mm-dd`.
    pub format_code: String,
    /// The workbook date system; omitted selects `excel_1900`.
    #[serde(default)]
    pub date_system: DateSystemDto,
    /// Locale conventions for names; omitted selects en-US.
    #[serde(default)]
    pub locale_profile: Option<LocaleProfileDto>,
}

/// The text a cell shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DisplayFormatResultDto {
    /// Display text.
    pub text: String,
}

/// Deterministic inputs supplied to one calculation.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CalculationOptionsDto {
    /// Excel serial returned by `TODAY()`.
    pub today_serial: Option<f64>,
    /// Excel serial returned by `NOW()`.
    pub now_serial: Option<f64>,
    /// Seed that `RAND()`, `RANDBETWEEN()`, and `RANDARRAY()` draw from; not cryptographic.
    pub random_seed: Option<u32>,
    /// Locale conventions; omitted selects English (United States).
    #[serde(default)]
    pub locale_profile: Option<LocaleProfileDto>,
    /// Whether Excel's fifteen-digit rules apply: near-zero correction, comparison, and rounding.
    #[serde(default)]
    pub arithmetic_semantics: ArithmeticSemanticsDto,
    /// Policy for `IRR`, `XIRR`, and `RATE` convergence.
    #[serde(default)]
    pub financial_solver_semantics: FinancialSolverSemanticsDto,
    /// Resource limits to change for this calculation; omitted limits keep their defaults.
    #[serde(default, deserialize_with = "crate::deserialize_object")]
    pub calculation_limits: CalculationLimitOptionsDto,
}

/// Calculation resource limits to change; each omitted limit keeps its core default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CalculationLimitOptionsDto {
    /// Maximum lexical tokens in one formula.
    #[serde(default)]
    pub max_formula_tokens: Option<u64>,
    /// Maximum UTF-8 source bytes in one formula.
    #[serde(default)]
    pub max_formula_source_bytes: Option<u64>,
    /// Maximum AST nodes in one formula.
    #[serde(default)]
    pub max_formula_ast_nodes: Option<u64>,
    /// Maximum parser nesting depth in one formula.
    #[serde(default)]
    pub max_formula_nesting_depth: Option<u64>,
    /// Maximum dependency edges in one workbook calculation.
    #[serde(default)]
    pub max_dependency_edges: Option<u64>,
    /// Maximum identity-preserving areas in one reference.
    #[serde(default)]
    pub max_reference_areas: Option<u64>,
    /// Maximum array cells or reference traversal cells in one evaluation.
    #[serde(default)]
    pub max_array_cells: Option<u64>,
    /// Maximum UTF-16 code units in one calculated text value.
    #[serde(default)]
    pub max_text_length: Option<u64>,
    /// Maximum function iterations in one formula-cell evaluation.
    #[serde(default)]
    pub max_function_iterations: Option<u64>,
    /// Maximum bindings in one `LET` expression.
    #[serde(default)]
    pub max_let_bindings: Option<u64>,
    /// Maximum simultaneous lambda-body depth.
    #[serde(default)]
    pub max_lambda_depth: Option<u64>,
    /// Maximum lambda-body invocations in one formula-cell evaluation.
    #[serde(default)]
    pub max_lambda_invocations: Option<u64>,
}

/// Package and semantic read limits to change when opening a workbook; each omitted limit keeps
/// its core default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReadLimitOptionsDto {
    /// Maximum input archive bytes.
    #[serde(default)]
    pub max_archive_bytes: Option<u64>,
    /// Maximum ZIP entries.
    #[serde(default)]
    pub max_entries: Option<u64>,
    /// Maximum uncompressed bytes of one ZIP entry.
    #[serde(default)]
    pub max_entry_uncompressed_bytes: Option<u64>,
    /// Maximum uncompressed bytes of all read entries.
    #[serde(default)]
    pub max_total_uncompressed_bytes: Option<u64>,
    /// Maximum compression ratio of one entry.
    #[serde(default)]
    pub max_compression_ratio: Option<u64>,
    /// Maximum XML element depth.
    #[serde(default)]
    pub max_xml_depth: Option<u64>,
    /// Maximum attributes on one XML element.
    #[serde(default)]
    pub max_xml_attributes: Option<u64>,
    /// Maximum worksheets.
    #[serde(default)]
    pub max_sheets: Option<u64>,
    /// Maximum cells in one worksheet.
    #[serde(default)]
    pub max_cells_per_sheet: Option<u64>,
    /// Maximum cells in all worksheets.
    #[serde(default)]
    pub max_total_cells: Option<u64>,
    /// Maximum shared strings.
    #[serde(default)]
    pub max_shared_strings: Option<u64>,
    /// Maximum UTF-8 bytes of one shared string.
    #[serde(default)]
    pub max_shared_string_bytes: Option<u64>,
    /// Maximum UTF-8 bytes of all shared strings.
    #[serde(default)]
    pub max_total_shared_string_bytes: Option<u64>,
    /// Maximum text bytes materialized into cells.
    #[serde(default)]
    pub max_total_cell_text_bytes: Option<u64>,
    /// Maximum defined names.
    #[serde(default)]
    pub max_defined_names: Option<u64>,
    /// Maximum UTF-8 bytes of one formula.
    #[serde(default)]
    pub max_formula_bytes: Option<u64>,
    /// Maximum UTF-8 bytes of all formulas.
    #[serde(default)]
    pub max_total_formula_bytes: Option<u64>,
    /// Maximum merged ranges.
    #[serde(default)]
    pub max_merged_ranges: Option<u64>,
    /// Maximum tables.
    #[serde(default)]
    pub max_tables: Option<u64>,
    /// Maximum columns in one table.
    #[serde(default)]
    pub max_table_columns: Option<u64>,
    /// Maximum UTF-8 bytes of one table or column name.
    #[serde(default)]
    pub max_table_name_bytes: Option<u64>,
    /// Maximum filter items in one table.
    #[serde(default)]
    pub max_table_filter_items: Option<u64>,
    /// Maximum filter text bytes in one table.
    #[serde(default)]
    pub max_table_filter_text_bytes: Option<u64>,
    /// Maximum phonetic runs in one string.
    #[serde(default)]
    pub max_phonetic_runs_per_item: Option<u64>,
    /// Maximum phonetic runs in the workbook.
    #[serde(default)]
    pub max_total_phonetic_runs: Option<u64>,
    /// Maximum cells with phonetic annotations.
    #[serde(default)]
    pub max_annotated_cells: Option<u64>,
    /// Maximum phonetic text bytes in one string.
    #[serde(default)]
    pub max_phonetic_text_bytes: Option<u64>,
    /// Maximum phonetic text bytes in the workbook.
    #[serde(default)]
    pub max_total_phonetic_text_bytes: Option<u64>,
}

/// Requested stateful recalculation policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RecalculationModeDto {
    /// Select a safe incremental pass or fall back to full calculation.
    #[default]
    Auto,
    /// Require a safe incremental pass.
    Incremental,
    /// Evaluate every formula.
    Full,
}

/// One typed workbook mutation in an atomic interop batch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkbookChangeDto {
    /// Sets a typed literal value.
    SetValue {
        /// Case-insensitive sheet name.
        sheet: String,
        /// Unqualified A1 address.
        address: String,
        /// New typed value.
        #[serde(deserialize_with = "crate::deserialize_object")]
        value: WritableCellValueDto,
    },
    /// Sets a normal or dynamic formula.
    SetFormula {
        /// Case-insensitive sheet name.
        sheet: String,
        /// Unqualified A1 address.
        address: String,
        /// User formula with a leading equals sign.
        formula: String,
        /// Optional dynamic spill range.
        dynamic_range: Option<String>,
        /// Whether the formula is a dynamic-array formula without a known spill range, as an edit
        /// inverse restores one; a `dynamic_range` makes it dynamic anyway.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        dynamic_array: bool,
    },
    /// Removes one sparse cell.
    ClearCell {
        /// Case-insensitive sheet name.
        sheet: String,
        /// Unqualified A1 address.
        address: String,
    },
    /// Replaces an existing cell number format.
    SetNumberFormat {
        /// Case-insensitive sheet name.
        sheet: String,
        /// Unqualified A1 address.
        address: String,
        /// Built-in or custom format identifier.
        id: u32,
        /// Custom format code; omitted for built-ins.
        code: Option<String>,
        /// Semantic format kind.
        format_kind: String,
    },
    /// Adds a visible empty sheet.
    AddSheet {
        /// New unique sheet name.
        name: String,
    },
    /// Renames one sheet and rewrites stored references.
    RenameSheet {
        /// Current case-insensitive sheet name.
        sheet: String,
        /// New unique sheet name.
        new_name: String,
    },
    /// Deletes one sheet with its scoped names and tables; references to them become `#REF!`.
    DeleteSheet {
        /// Case-insensitive sheet name.
        sheet: String,
    },
    /// Moves one sheet to another position of the tab order, which counts chartsheets and other
    /// tabs that are not worksheets; the sheet keeps its ID and its scoped names follow it.
    MoveSheet {
        /// Case-insensitive sheet name.
        sheet: String,
        /// Zero-based tab position the sheet takes, counted after the move.
        position: u32,
    },
    /// Copies one sheet to a tab position as the next sheet ID, named `Name (2)` or the next free
    /// number; references to the source sheet in the copy name the copy.
    CopySheet {
        /// Case-insensitive source sheet name.
        sheet: String,
        /// Zero-based tab position the copy takes, counted after the copy.
        position: u32,
    },
    /// Changes one sheet's visibility.
    SetSheetVisibility {
        /// Case-insensitive sheet name.
        sheet: String,
        /// `visible`, `hidden`, or `very_hidden`.
        visibility: String,
    },
    /// Creates, changes, or removes one sheet's sheet-level autoFilter.
    SetSheetAutoFilter {
        /// Case-insensitive sheet name.
        sheet: String,
        /// Filtered A1 range, header row included; omitted or `null` removes the filter.
        range: Option<String>,
    },
    /// Adds or replaces a workbook or sheet-scoped defined name.
    SetDefinedName {
        /// Defined-name spelling.
        name: String,
        /// Optional case-insensitive sheet scope; omitted for workbook scope.
        scope_sheet: Option<String>,
        /// Formula with a leading equals sign.
        formula: String,
        /// Whether normal spreadsheet UI hides the name.
        hidden: bool,
    },
    /// Removes a workbook or sheet-scoped defined name.
    RemoveDefinedName {
        /// Defined-name spelling.
        name: String,
        /// Optional case-insensitive sheet scope; omitted for workbook scope.
        scope_sheet: Option<String>,
    },
    /// Renames a workbook or sheet-scoped defined name and rewrites the references that resolve
    /// to it.
    RenameDefinedName {
        /// Current defined-name spelling, matched case-insensitively.
        name: String,
        /// Optional case-insensitive sheet scope; omitted for workbook scope.
        scope_sheet: Option<String>,
        /// New defined-name spelling.
        new_name: String,
    },
    /// Changes the workbook date system.
    SetDateSystem {
        /// `excel_1900` or `excel_1904`.
        date_system: String,
    },
    /// Inserts empty rows before `row`, moving it and every later row down; references follow
    /// the moved cells.
    InsertRows {
        /// Case-insensitive sheet name.
        sheet: String,
        /// First inserted one-based row.
        row: u32,
        /// Number of inserted rows, at least one.
        count: u32,
    },
    /// Deletes rows `first` through `last`; references to their cells become `#REF!`.
    DeleteRows {
        /// Case-insensitive sheet name.
        sheet: String,
        /// First deleted one-based row.
        first: u32,
        /// Last deleted one-based row.
        last: u32,
    },
    /// Inserts empty columns before `column`, moving it and every later column right.
    InsertColumns {
        /// Case-insensitive sheet name.
        sheet: String,
        /// First inserted one-based column.
        column: u32,
        /// Number of inserted columns, at least one.
        count: u32,
    },
    /// Deletes columns `first` through `last`; references to their cells become `#REF!`.
    DeleteColumns {
        /// Case-insensitive sheet name.
        sheet: String,
        /// First deleted one-based column.
        first: u32,
        /// Last deleted one-based column.
        last: u32,
    },
    /// Moves rows `first` through `last` so they start at row `destination` afterwards.
    MoveRows {
        /// Case-insensitive sheet name.
        sheet: String,
        /// First moved one-based row.
        first: u32,
        /// Last moved one-based row.
        last: u32,
        /// One-based row the first moved row lands on.
        destination: u32,
    },
    /// Moves columns `first` through `last` so they start at column `destination` afterwards.
    MoveColumns {
        /// Case-insensitive sheet name.
        sheet: String,
        /// First moved one-based column.
        first: u32,
        /// Last moved one-based column.
        last: u32,
        /// One-based column the first moved column lands on.
        destination: u32,
    },
    /// Cuts the cells of `source` and pastes them so its top-left cell lands on `destination`.
    MoveRange {
        /// Case-insensitive sheet name.
        sheet: String,
        /// Unqualified A1 range of the cut cells.
        source: String,
        /// Unqualified A1 address the top-left cut cell lands on.
        destination: String,
    },
    /// Copies the cells of `source` onto `destination`, repeating them over a destination that
    /// is a whole multiple of their size; relative references move by the copy distance.
    CopyRange {
        /// Case-insensitive source sheet name.
        sheet: String,
        /// Unqualified A1 range of the copied cells.
        source: String,
        /// Case-insensitive destination sheet name; omitted for the source sheet.
        #[serde(default)]
        destination_sheet: Option<String>,
        /// Unqualified A1 range the copy fills.
        destination: String,
    },
    /// Changes workbook calculation metadata.
    SetCalculationHints {
        /// Optional calculation mode.
        mode: Option<String>,
        /// Optional producer calculation identifier.
        calculation_id: Option<u32>,
        /// Optional full-calculation-on-load flag.
        full_calculation_on_load: Option<bool>,
        /// Optional force-full-calculation flag.
        force_full_calculation: Option<bool>,
        /// Optional declared iterative-calculation flag.
        iterative_calculation: Option<bool>,
    },
}

/// Ordered, atomic workbook change set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditBatchDto {
    /// Operations in caller-declared order.
    #[serde(deserialize_with = "crate::deserialize_objects")]
    #[schemars(length(min = 1))]
    pub changes: Vec<WorkbookChangeDto>,
}

/// Result of one committed edit batch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditReceiptDto {
    /// Interop schema version.
    pub schema_version: u32,
    /// Revision checked before commit.
    pub base_revision: u64,
    /// Revision installed after commit.
    pub result_revision: u64,
    /// Number of ordered operations applied.
    pub applied_change_count: u64,
    /// Cells whose source content or format changed.
    pub changed_cells: Vec<CellReferenceDto>,
    /// Cells whose source value or formula changed calculation semantics.
    pub calculation_changed_cells: Vec<CellReferenceDto>,
    /// Sheet IDs allocated by add-sheet and copy-sheet operations.
    pub created_sheet_ids: Vec<u32>,
    /// Whether formula, name, or sheet topology changed.
    pub topology_changed: bool,
    /// Whether workbook-wide calculation interpretation changed.
    pub calculation_metadata_changed: bool,
    /// The changes that undo the batch; omitted when it holds only changes whose old values the
    /// caller can read beforehand, such as cell values and formats, or when changes cannot undo it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inverse: Option<EditInverseDto>,
}

/// The changes that undo one batch, as far as changes can express them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditInverseDto {
    /// Edit-schema-v2 changes that undo the batch when applied as one batch to its result.
    pub changes: Vec<WorkbookChangeV2Dto>,
    /// Content those changes cannot bring back.
    pub unrestored: Vec<UnrestoredContentDto>,
}

// Inverse changes hold only validated values, whose numbers are finite, so equality is reflexive.
impl Eq for EditInverseDto {}

/// One kind of content an inverse cannot bring back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UnrestoredContentDto {
    /// `merged_ranges`, `data_validations`, `hyperlinks`, `comments`, `hidden_rows`,
    /// `auto_filter`, `frozen_pane`, `phonetics`, `cell_formats`, `formula_containers`, `table`,
    /// `preserved_content`, or `sheet`.
    pub kind: String,
    /// Sheet the content was on, when it belongs to one.
    pub sheet: Option<String>,
    /// Table the content belongs to, when it does.
    pub table_id: Option<u32>,
}

/// Table and sheet autoFilter operations added by edit schema v2.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TableChangeV2Dto {
    /// Renames a table by stable ID.
    RenameTable {
        /// Stable workbook-local table ID.
        table_id: u32,
        /// New programmatic and display name.
        new_display_name: String,
    },
    /// Renames one table column by stable IDs.
    RenameTableColumn {
        /// Stable workbook-local table ID.
        table_id: u32,
        /// Stable table-local column ID.
        column_id: u32,
        /// New column name.
        new_name: String,
    },
    /// Creates a table over a range whose first row is its header; the receipt reports its new
    /// stable ID.
    CreateTable {
        /// Case-insensitive sheet name.
        sheet: String,
        /// Table A1 range, header row included.
        range: String,
        /// Display name; omitted for `Table` and the number after the workbook's table count.
        name: Option<String>,
    },
    /// Changes a table's range: its header row stays, and its columns and data rows grow or
    /// shrink.
    SetTableRange {
        /// Stable workbook-local table ID.
        table_id: u32,
        /// New full A1 range, header and totals rows included.
        range: String,
    },
    /// Converts a table to a plain range; structured references to it become cell references.
    ConvertTableToRange {
        /// Stable workbook-local table ID.
        table_id: u32,
    },
}

/// One v2 workbook mutation.
///
/// Existing v1 operations retain their exact tagged JSON shape; the second arm adds the
/// table-authoring and autoFilter operations, the third the presentation operations: cell
/// format, column width, row height, frozen pane, and phonetics, the fourth the data
/// validation operations, and the fifth the sheet authoring operations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum WorkbookChangeV2Dto {
    /// An unchanged edit-schema-v1 operation.
    #[serde(deserialize_with = "crate::deserialize_object")]
    V1(WorkbookChangeDto),
    /// A table-authoring operation introduced by edit schema v2.
    #[serde(deserialize_with = "crate::deserialize_object")]
    Table(TableChangeV2Dto),
    /// A presentation-only format or layout operation.
    #[serde(deserialize_with = "crate::deserialize_object")]
    Format(crate::FormatChangeV2Dto),
    /// A data validation operation, which keeps the semantic revision.
    #[serde(deserialize_with = "crate::deserialize_object")]
    Validation(crate::DataValidationChangeV2Dto),
    /// A sheet authoring operation: a range clear, merge, hidden line, outline, hyperlink, note,
    /// or tab color.
    #[serde(deserialize_with = "crate::deserialize_object")]
    Sheet(crate::SheetChangeV2Dto),
}

/// Ordered, atomic edit-schema-v2 change set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditBatchV2Dto {
    /// Operations in caller-declared order.
    #[schemars(length(min = 1))]
    pub changes: Vec<WorkbookChangeV2Dto>,
}

/// Result of one committed edit-schema-v2 batch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditReceiptV2Dto {
    /// The unchanged v1 receipt fields, flattened into the v2 JSON object.
    #[serde(flatten)]
    pub receipt: EditReceiptDto,
    /// Stable IDs of tables changed by the batch.
    pub changed_table_ids: Vec<u32>,
}

/// Package write limits to change when saving; each omitted limit keeps its core default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WriteLimitOptionsDto {
    /// Maximum completed ZIP archive size.
    #[serde(default)]
    pub max_output_archive_bytes: Option<u64>,
    /// Maximum output ZIP entry count.
    #[serde(default)]
    pub max_entries: Option<u64>,
    /// Maximum uncompressed size of one output entry.
    #[serde(default)]
    pub max_entry_uncompressed_bytes: Option<u64>,
    /// Maximum combined uncompressed output size.
    #[serde(default)]
    pub max_total_uncompressed_bytes: Option<u64>,
    /// Maximum combined rewritten XML size.
    #[serde(default)]
    pub max_rewritten_xml_bytes: Option<u64>,
    /// Maximum generated XML nesting depth.
    #[serde(default)]
    pub max_xml_depth: Option<u64>,
    /// Maximum edited sheet count.
    #[serde(default)]
    pub max_edited_sheets: Option<u64>,
    /// Maximum edited cell count.
    #[serde(default)]
    pub max_edited_cells: Option<u64>,
    /// Maximum direct formula result count.
    #[serde(default)]
    pub max_materialized_formula_cells: Option<u64>,
    /// Maximum spill-follower result count.
    #[serde(default)]
    pub max_materialized_spill_cells: Option<u64>,
    /// Maximum generated shared-string count.
    #[serde(default)]
    pub max_shared_strings: Option<u64>,
    /// Maximum generated shared-string UTF-8 byte count.
    #[serde(default)]
    pub max_shared_string_bytes: Option<u64>,
    /// Maximum generated relationship count.
    #[serde(default)]
    pub max_relationships: Option<u64>,
    /// Maximum generated content-type declaration count.
    #[serde(default)]
    pub max_content_types: Option<u64>,
    /// Maximum temporary-storage byte count.
    #[serde(default)]
    pub max_temporary_storage_bytes: Option<u64>,
    /// Maximum bytes consumed while reopening output.
    #[serde(default)]
    pub max_verification_read_bytes: Option<u64>,
    /// Maximum phonetic run count in one authored cell.
    #[serde(default)]
    pub max_phonetic_runs_per_cell: Option<u64>,
    /// Maximum combined authored phonetic run count.
    #[serde(default)]
    pub max_total_phonetic_runs: Option<u64>,
    /// Maximum number of annotated cells in generated output.
    #[serde(default)]
    pub max_annotated_cells: Option<u64>,
    /// Maximum UTF-8 byte length of one authored phonetic run.
    #[serde(default)]
    pub max_phonetic_text_bytes: Option<u64>,
    /// Maximum combined UTF-8 bytes of authored phonetic text.
    #[serde(default)]
    pub max_total_phonetic_text_bytes: Option<u64>,
}

/// Options for saving a session's edits into its source package without calculating.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditWriteOptionsDto {
    /// Whether a path save may replace an existing destination.
    #[serde(default)]
    pub replace_existing: bool,
    /// Whether to mark the file whose saved results are as current as those of the file the
    /// session was opened from, so that `uncalculable_precedents: saved_result` takes them after
    /// the file is opened again, while it still matches the mark. Off by default.
    #[serde(default)]
    pub saved_result_mark: bool,
    /// Package write limits; each omitted limit keeps its core default.
    #[serde(default)]
    pub write_limits: WriteLimitOptionsDto,
}

/// Save behavior exposed across language boundaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WriteOptionsDto {
    /// Whether unavailable formulas have their stale caches invalidated instead of failing save.
    pub invalidate_unavailable: bool,
    /// Whether a path save may replace an existing destination.
    pub replace_existing: bool,
    /// Package write limits; each omitted limit keeps its core default.
    #[serde(default)]
    pub write_limits: WriteLimitOptionsDto,
}

/// A transport-safe spreadsheet value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CellValueDto {
    /// Empty cell value.
    Blank,
    /// Finite numeric value.
    Number {
        /// Numeric payload.
        value: f64,
    },
    /// Unicode text value.
    Text {
        /// Text payload.
        value: String,
    },
    /// Boolean value.
    Logical {
        /// Boolean payload.
        value: bool,
    },
    /// Canonical Excel error value.
    Error {
        /// Error display such as `#DIV/0!`.
        value: String,
    },
    /// A value introduced by a newer core cannot be represented by this schema version.
    Unsupported,
}

/// A transport-safe spreadsheet value accepted by edit operations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WritableCellValueDto {
    /// Empty cell value.
    #[serde(deserialize_with = "crate::json_object::deserialize_no_fields")]
    Blank,
    /// Finite numeric value.
    Number {
        /// Numeric payload.
        value: f64,
    },
    /// Unicode text value.
    Text {
        /// Text payload.
        value: String,
    },
    /// Boolean value.
    Logical {
        /// Boolean payload.
        value: bool,
    },
    /// Canonical Excel error value.
    Error {
        /// Error display such as `#DIV/0!`.
        value: String,
    },
}

/// How the source value on a returned cell was obtained.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SavedValueStateDto {
    /// The cell stores a non-formula literal.
    Literal,
    /// A formula stores a valid saved result.
    Saved,
    /// A formula has no usable saved result.
    Missing,
    /// A formula has a saved result that could not be interpreted.
    Invalid,
}

/// One deterministic formula result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CalculationResultDto {
    /// A typed spreadsheet result was produced.
    Value {
        /// Calculated value.
        value: CellValueDto,
    },
    /// Calculation was deliberately withheld.
    Unavailable {
        /// Stable CellRune calculation issue code.
        code: String,
        /// Shared human-readable issue message.
        message: String,
        /// Optional source-specific context.
        detail: Option<String>,
        /// Calculation limit a `calculation.resource_limit_exceeded` issue exceeded, such as
        /// `max_formula_tokens`. Omitted for every other issue.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<String>,
        /// For `calculation.blocked_by_upstream`, the cell the formula depends on that could not
        /// be calculated: the first such direct precedent in sheet-ID, row, and column order.
        /// Omitted for every other issue.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cause: Option<CellReferenceDto>,
        /// For `calculation.circular_reference`, the first 64 formulas of the cycle, itself
        /// included, in sheet-ID, row, and column order. Omitted for every other issue.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        cycle_cells: Vec<CellReferenceDto>,
    },
}

/// One changed direct or materialized result in a stateful calculation delta.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CalculationDeltaCellDto {
    /// Changed cell.
    pub cell: CellReferenceDto,
    /// `direct_formula`, `legacy_array`, or `dynamic_spill`.
    pub origin: String,
    /// Array anchor for materialized array results.
    pub anchor: Option<CellReferenceDto>,
    /// Complete materialized range for array results.
    pub range: Option<String>,
    /// New typed result or stable issue.
    pub result: CalculationResultDto,
}

/// Bounded result changes from one installed stateful calculation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CalculationDeltaDto {
    /// Interop schema version.
    pub schema_version: u32,
    /// Monotonic installed-delta cursor.
    pub cursor: u64,
    /// Prior installed result revision.
    pub base_revision: u64,
    /// Workbook revision calculated by this delta.
    pub result_revision: u64,
    /// `incremental` or `full`.
    pub mode: String,
    /// Stable mode-selection reason.
    pub reason: String,
    /// Formula count invalidated before calculation.
    pub dirty_count: u64,
    /// Formula count whose evaluator ran.
    pub evaluated_count: u64,
    /// Formula count parsed while preparing this pass.
    pub parsed_formula_count: u64,
    /// Cells whose result or materialization origin changed.
    pub changed_cells: Vec<CalculationDeltaCellDto>,
    /// Cells removed from the materialization view.
    pub removed_materialized_cells: Vec<CellReferenceDto>,
}

/// Cursor page of complete calculation deltas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CalculationDeltaPageDto {
    /// Interop schema version.
    pub schema_version: u32,
    /// Exclusive cursor supplied by the caller.
    pub requested_cursor: u64,
    /// Cursor for the next page, or `None` when caught up.
    pub next_cursor: Option<u64>,
    /// Complete deltas in ascending cursor order.
    pub deltas: Vec<CalculationDeltaDto>,
}

/// Complete resource limits used by a reported calculation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CalculationLimitsDto {
    /// Maximum lexical tokens in one formula.
    pub max_formula_tokens: u64,
    /// Maximum UTF-8 source bytes in one formula.
    pub max_formula_source_bytes: u64,
    /// Maximum AST nodes in one formula.
    pub max_formula_ast_nodes: u64,
    /// Maximum parser nesting depth in one formula.
    pub max_formula_nesting_depth: u64,
    /// Maximum dependency edges in one workbook calculation.
    pub max_dependency_edges: u64,
    /// Maximum identity-preserving areas in one reference.
    pub max_reference_areas: u64,
    /// Maximum array cells or reference traversal cells in one evaluation.
    pub max_array_cells: u64,
    /// Maximum UTF-16 code units in one calculated text value.
    pub max_text_length: u64,
    /// Maximum function iterations in one formula-cell evaluation.
    pub max_function_iterations: u64,
    /// Maximum bindings in one `LET` expression.
    pub max_let_bindings: u64,
    /// Maximum simultaneous lambda-body depth.
    pub max_lambda_depth: u64,
    /// Maximum lambda-body invocations in one formula-cell evaluation.
    pub max_lambda_invocations: u64,
}

/// All deterministic calculation options recorded by a transaction report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CalculationOptionsReportDto {
    /// Excel serial returned by `TODAY()`, when supplied.
    pub today_serial: Option<f64>,
    /// Excel serial date-time returned by `NOW()`, when supplied.
    pub now_serial: Option<f64>,
    /// Seed for `RAND()`, `RANDBETWEEN()`, and `RANDARRAY()`, when supplied.
    pub random_seed: Option<u32>,
    /// Locale conventions in effect, with the display language resolved. Omitted under the
    /// default `en-US` profile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locale_profile: Option<LocaleProfileDto>,
    /// Whether Excel's fifteen-digit rules apply: near-zero correction, comparison, and rounding.
    pub arithmetic_semantics: ArithmeticSemanticsDto,
    /// Policy for iterative financial-solver convergence.
    pub financial_solver_semantics: FinancialSolverSemanticsDto,
    /// Complete formula-kernel resource limits.
    pub limits: CalculationLimitsDto,
}

/// Deterministic producer identity captured by a transaction report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProviderIdentityDto {
    /// Stable provider name.
    pub name: String,
    /// Provider version.
    pub version: String,
}

/// Completeness of the reported semantic formula impact.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TransactionImpactCoverageDto {
    /// The retained graph proves the direct and transitive impact set is complete.
    Exact,
    /// A topology or dynamic-dependency boundary required a conservative full formula set.
    ConservativeFull,
}

/// One transaction detail section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TransactionDetailSectionDto {
    /// Direct, transitive, or conservative affected formulas.
    Affected,
    /// Formula cells actually executed by the candidate evaluator.
    Evaluated,
    /// Exact base-to-candidate materialized result differences.
    PreviewResults,
    /// Exact base-to-candidate calculation issue differences.
    PreviewIssues,
    /// Exact result differences that installation would append to history.
    InstallResults,
}

/// One materialization origin retained in transaction result details.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MaterializedResultOriginDto {
    /// `direct_formula`, `legacy_array`, or `dynamic_spill`.
    pub kind: String,
    /// Array or spill anchor, when applicable.
    pub anchor: Option<CellReferenceDto>,
    /// Complete array or spill range, when applicable.
    pub range: Option<String>,
}

/// One stable calculation issue with optional source-specific detail.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CalculationIssueDto {
    /// Stable CellRune issue code.
    pub code: String,
    /// Shared issue message.
    pub message: String,
    /// Optional source-specific context.
    pub detail: Option<String>,
    /// Calculation limit a `calculation.resource_limit_exceeded` issue exceeded, such as
    /// `max_formula_tokens`. Omitted for every other issue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<String>,
    /// For `calculation.blocked_by_upstream`, the cell the formula depends on that could not
    /// be calculated: the first such direct precedent in sheet-ID, row, and column order.
    /// Omitted for every other issue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<CellReferenceDto>,
    /// For `calculation.circular_reference`, the first 64 formulas of the cycle, itself
    /// included, in sheet-ID, row, and column order. Omitted for every other issue.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cycle_cells: Vec<CellReferenceDto>,
}

/// One typed transaction detail item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TransactionDetailItemDto {
    /// One affected formula and its impact cause.
    Affected {
        /// Formula cell.
        cell: CellReferenceDto,
        /// `direct`, `transitive`, or `conservative`.
        cause: String,
    },
    /// One formula cell actually executed by the candidate evaluator.
    Evaluated {
        /// Formula cell.
        cell: CellReferenceDto,
    },
    /// One exact base-to-candidate result difference.
    PreviewResult {
        /// Changed materialized cell.
        cell: CellReferenceDto,
        /// Base materialization origin, absent when the cell was introduced.
        previous_origin: Option<MaterializedResultOriginDto>,
        /// Base result, absent when the cell was introduced.
        previous_result: Option<CalculationResultDto>,
        /// Candidate materialization origin, absent when the cell was removed.
        result_origin: Option<MaterializedResultOriginDto>,
        /// Candidate result, absent when the cell was removed.
        result: Option<CalculationResultDto>,
    },
    /// One exact base-to-candidate calculation issue difference.
    PreviewIssue {
        /// Formula cell.
        cell: CellReferenceDto,
        /// `introduced`, `resolved`, or `changed`.
        change_kind: String,
        /// Base issue, when present.
        previous: Option<CalculationIssueDto>,
        /// Candidate issue, when present.
        current: Option<CalculationIssueDto>,
    },
    /// One exact installation-delta result difference.
    InstallResult {
        /// Changed or removed materialized cell.
        cell: CellReferenceDto,
        /// Installed materialization origin, absent for a removal.
        origin: Option<MaterializedResultOriginDto>,
        /// Installed result, absent for a removal.
        result: Option<CalculationResultDto>,
    },
    /// A newer core detail variant not yet represented by this interop schema.
    Unknown,
}

/// Total retained items in each transaction detail section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TransactionDetailCountsDto {
    /// Affected-formula item count.
    pub affected: u64,
    /// Evaluated-formula item count.
    pub evaluated: u64,
    /// Preview-result item count.
    pub preview_results: u64,
    /// Preview-issue item count.
    pub preview_issues: u64,
    /// Install-result item count.
    pub install_results: u64,
}

/// Complete bounded transaction summary; detail items are read separately by section.
///
/// `R` is the edit receipt: a transport whose responses are bounded puts a summary of it there.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbookTransactionReportDto<R = EditReceiptDto> {
    /// Core transaction report contract version.
    pub contract_version: u16,
    /// Transaction base semantic revision.
    pub base_revision: u64,
    /// Candidate semantic revision.
    pub result_revision: u64,
    /// Transaction base semantic fingerprint.
    pub base_fingerprint: WorkbookFingerprintDto,
    /// Candidate semantic fingerprint.
    pub result_fingerprint: WorkbookFingerprintDto,
    /// Exact package input SHA-256 in lower-case hexadecimal, when package-backed.
    pub input_sha256: Option<String>,
    /// Calculator producer identity.
    pub calculator_provider: ProviderIdentityDto,
    /// Complete deterministic calculation options.
    pub calculation_options: CalculationOptionsReportDto,
    /// Whether a current installed base calculation was reused.
    pub base_calculation_reused: bool,
    /// Selected base execution mode.
    pub base_execution_mode: String,
    /// Selected base execution reason.
    pub base_decision_reason: String,
    /// Candidate mode requested by the caller.
    pub candidate_requested_mode: RecalculationModeDto,
    /// Selected candidate execution mode.
    pub candidate_execution_mode: String,
    /// Selected candidate execution reason.
    pub candidate_decision_reason: String,
    /// Exact candidate edit receipt.
    pub edit_receipt: R,
    /// Whether the affected-formula detail is exact or conservative.
    pub impact_coverage: TransactionImpactCoverageDto,
    /// Directly affected formula count.
    pub direct_affected_count: u64,
    /// Transitively affected formula count.
    pub transitive_affected_count: u64,
    /// Conservatively retained formula count.
    pub conservative_affected_count: u64,
    /// Evaluations used to calculate an uncached base.
    pub base_evaluated_count: u64,
    /// Evaluations used to calculate the candidate.
    pub candidate_evaluated_count: u64,
    /// Formulas parsed across base and candidate work.
    pub parsed_formula_count: u64,
    /// Function iterations charged across base and candidate work.
    pub function_iteration_count: u64,
    /// Reference cells charged across base and candidate work.
    pub reference_cell_count: u64,
    /// Introduced or changed preview materialized-result count.
    pub preview_changed_count: u64,
    /// Removed preview materialized-result count.
    pub preview_removed_count: u64,
    /// Introduced calculation issue count.
    pub introduced_issue_count: u64,
    /// Resolved calculation issue count.
    pub resolved_issue_count: u64,
    /// Replaced calculation issue count.
    pub changed_issue_count: u64,
    /// Changed plus removed install-delta result count.
    pub install_delta_count: u64,
    /// Prior installed calculation revision used for the install delta, when present.
    pub installed_calculation_revision: Option<u64>,
    /// Prior installed calculation fingerprint used for the install delta, when present.
    pub installed_calculation_fingerprint: Option<WorkbookFingerprintDto>,
    /// Prior installed calculation options used for the install delta, when present.
    pub installed_calculation_options: Option<CalculationOptionsReportDto>,
    /// Whether installation compares against a basis different from preview base.
    pub install_delta_basis_differs_from_preview_base: bool,
    /// Ordered reasons for the install-delta basis difference.
    pub install_delta_basis_reasons: Vec<String>,
    /// Total retained details by section.
    pub detail_counts: TransactionDetailCountsDto,
}

impl<R> WorkbookTransactionReportDto<R> {
    /// Returns this report with `edit_receipt` in place of its own.
    pub fn with_edit_receipt<S>(&self, edit_receipt: S) -> WorkbookTransactionReportDto<S> {
        WorkbookTransactionReportDto {
            contract_version: self.contract_version,
            base_revision: self.base_revision,
            result_revision: self.result_revision,
            base_fingerprint: self.base_fingerprint.clone(),
            result_fingerprint: self.result_fingerprint.clone(),
            input_sha256: self.input_sha256.clone(),
            calculator_provider: self.calculator_provider.clone(),
            calculation_options: self.calculation_options.clone(),
            base_calculation_reused: self.base_calculation_reused,
            base_execution_mode: self.base_execution_mode.clone(),
            base_decision_reason: self.base_decision_reason.clone(),
            candidate_requested_mode: self.candidate_requested_mode,
            candidate_execution_mode: self.candidate_execution_mode.clone(),
            candidate_decision_reason: self.candidate_decision_reason.clone(),
            edit_receipt,
            impact_coverage: self.impact_coverage,
            direct_affected_count: self.direct_affected_count,
            transitive_affected_count: self.transitive_affected_count,
            conservative_affected_count: self.conservative_affected_count,
            base_evaluated_count: self.base_evaluated_count,
            candidate_evaluated_count: self.candidate_evaluated_count,
            parsed_formula_count: self.parsed_formula_count,
            function_iteration_count: self.function_iteration_count,
            reference_cell_count: self.reference_cell_count,
            preview_changed_count: self.preview_changed_count,
            preview_removed_count: self.preview_removed_count,
            introduced_issue_count: self.introduced_issue_count,
            resolved_issue_count: self.resolved_issue_count,
            changed_issue_count: self.changed_issue_count,
            install_delta_count: self.install_delta_count,
            installed_calculation_revision: self.installed_calculation_revision,
            installed_calculation_fingerprint: self.installed_calculation_fingerprint.clone(),
            installed_calculation_options: self.installed_calculation_options.clone(),
            install_delta_basis_differs_from_preview_base: self
                .install_delta_basis_differs_from_preview_base,
            install_delta_basis_reasons: self.install_delta_basis_reasons.clone(),
            detail_counts: self.detail_counts.clone(),
        }
    }
}

/// Opaque cursor bound to one published preview and one core report section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PreviewCursorDto {
    /// Session-local preview identifier that issued this cursor.
    pub preview_id: u64,
    /// Opaque core cursor token. Clients must not interpret or modify it.
    pub token: String,
}

/// One page of transaction details for a published preview.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TransactionImpactPageDto {
    /// Interop schema version.
    pub schema_version: u32,
    /// Published preview identifier.
    pub preview_id: u64,
    /// Detail section represented by this page.
    pub section: TransactionDetailSectionDto,
    /// Complete detail items in deterministic core order.
    pub items: Vec<TransactionDetailItemDto>,
    /// Cursor for the next page, or `None` only when the section is complete.
    pub next_cursor: Option<PreviewCursorDto>,
    /// Complete retained item count for this section.
    pub total_count: u64,
}

/// Published retained-preview summary. `R` is the edit receipt of its report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PreviewChangesDto<R = EditReceiptDto> {
    /// Interop schema version.
    pub schema_version: u32,
    /// Opaque session-local preview identifier.
    pub preview_id: u64,
    /// Complete bounded transaction summary.
    pub report: WorkbookTransactionReportDto<R>,
}

/// Exact receipt returned after installing one published preview.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbookTransactionReceiptDto {
    /// Interop schema version.
    pub schema_version: u32,
    /// Exact committed edit receipt.
    pub edit: EditReceiptDto,
    /// Exact installed and history-appended calculation delta.
    pub calculation_delta: CalculationDeltaDto,
    /// Base semantic fingerprint checked before installation.
    pub base_fingerprint: WorkbookFingerprintDto,
    /// Candidate semantic fingerprint installed by the transaction.
    pub result_fingerprint: WorkbookFingerprintDto,
}

/// One cell in a paged range response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CellDto {
    /// Unqualified A1 address.
    pub address: String,
    /// Formula with a leading `=`, when this is a formula cell.
    pub formula: Option<String>,
    /// Literal or saved source value.
    pub source_value: CellValueDto,
    /// Source-value interpretation state.
    pub source_value_state: SavedValueStateDto,
    /// Current calculation result, including dynamic spill followers, when calculated.
    pub calculated: Option<CalculationResultDto>,
    /// Number format the cell displays its value with; a date or time kind marks a serial.
    pub number_format: NumberFormatDto,
    /// The text the cell shows with its number format, as `format_display_text` renders it, when
    /// the request asked for display text; omitted when the format's display is not established,
    /// for an unavailable result, and for an empty cell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_text: Option<String>,
}

/// Number format of one cell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NumberFormatDto {
    /// Built-in or custom `numFmtId`.
    pub id: u32,
    /// Format code, when known: custom formats carry theirs, and built-in formats read from a
    /// package carry the code the reader resolved.
    pub code: Option<String>,
    /// `general`, `number`, `date`, `time`, `date_time`, or `duration`.
    pub kind: String,
}

/// Bounded range-read request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RangeRequestDto {
    /// Case-insensitive sheet name.
    pub sheet: String,
    /// Inclusive range start in unqualified A1 notation.
    pub start: String,
    /// Inclusive range end in unqualified A1 notation.
    pub end: String,
    /// Zero-based row-major cell offset.
    #[serde(default)]
    pub offset: u64,
    /// Requested page size. Zero selects the documented default.
    #[serde(default)]
    pub limit: u32,
}

/// One bounded row-major page of cells.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RangePageDto {
    /// Interop schema version.
    pub schema_version: u32,
    /// Resolved sheet name.
    pub sheet: String,
    /// Inclusive range start.
    pub start: String,
    /// Inclusive range end.
    pub end: String,
    /// Total cell count in the requested rectangle.
    pub total_cells: u64,
    /// Offset represented by the first returned cell.
    pub offset: u64,
    /// Offset for the next page, or `None` at the end.
    pub next_offset: Option<u64>,
    /// Returned cells in row-major order, including blanks unless empty cells are omitted. Empty
    /// when the request asked for values only or the compact form.
    pub cells: Vec<CellDto>,
    /// With values only: each returned cell's address and value, in row-major order. Omitted
    /// otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub values: Option<Vec<crate::RangeCellValueDto>>,
    /// With the compact form: the page's values grouped by worksheet row, each row starting at the
    /// page position it continues, so only the first row can start after the range's first column.
    /// Omitted otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<Vec<Vec<crate::RangeValueDto>>>,
    /// With the compact form and display text: each value's display text, shaped as `rows`, null
    /// where a cell has none. Omitted otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_rows: Option<Vec<Vec<Option<String>>>>,
}

/// Request for one workbook or sheet-local defined-name inspection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DefinedNameInspectionRequestDto {
    /// Case-insensitive defined-name spelling.
    pub name: String,
    /// Optional case-insensitive current sheet used for local-name lookup and unqualified geometry.
    pub current_sheet: Option<String>,
}

/// One workbook or sheet-local defined name, in the shape `set_defined_name` takes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DefinedNameDto {
    /// Defined-name spelling.
    pub name: String,
    /// Name of the sheet the name is local to, or `None` for a workbook-level name.
    pub scope_sheet: Option<String>,
    /// Formula with a leading equals sign in its stored spelling, which keeps file prefixes such
    /// as `_xlfn.` and which `set_defined_name` reads back unchanged.
    pub formula: String,
    /// Whether normal spreadsheet UI hides the name.
    pub hidden: bool,
}

/// One page of the workbook's defined names, in workbook order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DefinedNamePageDto {
    /// Interop schema version.
    pub schema_version: u32,
    /// Number of defined names.
    pub total: u64,
    /// Offset represented by the first returned name.
    pub offset: u64,
    /// Offset for the next page, or `None` at the end.
    pub next_offset: Option<u64>,
    /// Returned names.
    pub entries: Vec<DefinedNameDto>,
}

/// Stable workbook-order identity of a continuous 3-D sheet span.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DefinedNameSheetSpanDto {
    /// Stable identifier of the first sheet in workbook order.
    pub start_sheet_id: u32,
    /// Resolved name of the first sheet.
    pub start_sheet_name: String,
    /// Stable identifier of the final sheet in workbook order.
    pub end_sheet_id: u32,
    /// Resolved name of the final sheet.
    pub end_sheet_name: String,
}

/// One ordered area in a non-rectangular defined-name result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DefinedNameReferenceAreaDto {
    /// One rectangle on one worksheet.
    Rectangular {
        /// Stable workbook-local sheet identifier.
        sheet_id: u32,
        /// Resolved sheet name.
        sheet_name: String,
        /// Resolved unqualified A1 rectangle.
        range: String,
    },
    /// One rectangle repeated across a continuous worksheet span.
    ThreeDimensional {
        /// Stable workbook-order sheet span.
        sheet_span: DefinedNameSheetSpanDto,
        /// Resolved unqualified A1 rectangle shared by each sheet.
        range: String,
    },
}

/// Dynamic reference construct represented by interop schema version 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DefinedNameDynamicKindDto {
    /// The terminal reference expression is `OFFSET`.
    Offset,
    /// The terminal reference expression is `INDIRECT`.
    Indirect,
    /// The terminal reference expression is a spill reference.
    Spill,
    /// Multiple dynamic reference constructs contribute to the result.
    Mixed,
}

impl DefinedNameDynamicKindDto {
    /// Returns the stable transport spelling.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Offset => "offset",
            Self::Indirect => "indirect",
            Self::Spill => "spill",
            Self::Mixed => "mixed",
        }
    }
}

/// External target category represented by interop schema version 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DefinedNameExternalTargetKindDto {
    /// A cell, area, whole-row, or whole-column reference.
    Reference,
    /// An external defined name.
    DefinedName,
    /// An external structured table reference.
    StructuredReference,
}

impl DefinedNameExternalTargetKindDto {
    /// Returns the stable transport spelling.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Reference => "reference",
            Self::DefinedName => "defined_name",
            Self::StructuredReference => "structured_reference",
        }
    }
}

/// Defined-name invalidity represented by interop schema version 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DefinedNameInvalidReasonDto {
    /// The selected or reachable formula does not parse.
    ParseError,
    /// A non-callable value-name chain contains a cycle.
    CircularReference,
    /// A reachable name is absent from its applicable scope chain.
    UnresolvedName,
    /// A static reference names an absent sheet, table, column, or invalid range.
    InvalidReference,
}

impl DefinedNameInvalidReasonDto {
    /// Returns the stable transport spelling.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ParseError => "parse_error",
            Self::CircularReference => "circular_reference",
            Self::UnresolvedName => "unresolved_name",
            Self::InvalidReference => "invalid_reference",
        }
    }
}

/// Unsupported defined-name category represented by interop schema version 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DefinedNameUnsupportedReasonDto {
    /// The formula is a callable or general non-reference expression.
    NonReferenceExpression,
    /// The result needs a current cell, calculated value, or other runtime state.
    ContextDependent,
    /// The typed AST is valid but outside the current inspection resolver.
    UnsupportedExpression,
}

impl DefinedNameUnsupportedReasonDto {
    /// Returns the stable transport spelling.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NonReferenceExpression => "non_reference_expression",
            Self::ContextDependent => "context_dependent",
            Self::UnsupportedExpression => "unsupported_expression",
        }
    }
}

/// Typed result of inspecting one defined name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DefinedNameInspectionResultDto {
    /// The name resolves to one rectangle on one worksheet.
    Rectangular {
        /// Stable workbook-local sheet identifier.
        sheet_id: u32,
        /// Resolved sheet name.
        sheet_name: String,
        /// Resolved unqualified A1 rectangle.
        range: String,
    },
    /// The name resolves to one rectangle across a continuous worksheet span.
    ThreeDimensional {
        /// Stable workbook-order sheet span.
        sheet_span: DefinedNameSheetSpanDto,
        /// Resolved unqualified A1 rectangle shared by each sheet.
        range: String,
    },
    /// The name resolves to multiple ordered areas.
    NonRectangular {
        /// Areas in source order with duplicates and 3-D identity preserved.
        areas: Vec<DefinedNameReferenceAreaDto>,
    },
    /// The name resolves to a valid reference containing no cells.
    EmptyReference,
    /// The terminal reference shape depends on calculation state.
    DynamicFormula {
        /// `offset`, `indirect`, `spill`, or `mixed`.
        dynamic_kind: DefinedNameDynamicKindDto,
        /// Terminal definition formula with a leading equals sign.
        formula: String,
    },
    /// The terminal definition is dependency-free constant syntax.
    Constant {
        /// Terminal definition formula with a leading equals sign.
        formula: String,
    },
    /// The typed syntax addresses another workbook.
    ExternalReference {
        /// Optional path or URI prefix before the bracketed workbook token.
        locator: Option<String>,
        /// External workbook token without surrounding brackets or locator.
        workbook: String,
        /// Optional first external sheet token.
        sheet: Option<String>,
        /// Optional final external sheet token of a 3-D prefix.
        sheet_end: Option<String>,
        /// `reference`, `defined_name`, or `structured_reference`.
        target_kind: DefinedNameExternalTargetKindDto,
        /// Canonical external target without its workbook or sheet prefix.
        target_text: String,
    },
    /// The root or one reachable value-name definition is invalid.
    Invalid {
        /// Stable semantic invalidity code.
        reason: DefinedNameInvalidReasonDto,
        /// Optional source-specific detail.
        detail: Option<String>,
    },
    /// The valid formula cannot be represented as static reference geometry.
    Unsupported {
        /// Stable unsupported reason.
        reason: DefinedNameUnsupportedReasonDto,
        /// Optional source-specific detail.
        detail: Option<String>,
    },
    /// No root name exists in the selected lookup chain.
    NotFound,
}

/// Versioned response for one defined-name inspection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DefinedNameInspectionDto {
    /// Interop schema version.
    pub schema_version: u32,
    /// Typed semantic inspection result.
    pub result: DefinedNameInspectionResultDto,
}

/// Stable workbook-local cell reference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CellReferenceDto {
    /// Stable workbook-local sheet identifier.
    pub sheet_id: u32,
    /// Resolved sheet name.
    pub sheet_name: String,
    /// Unqualified A1 address.
    pub address: String,
}

/// One column of an Excel table, keyed by the stable XLSX column identifier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TableColumnDto {
    /// Stable XLSX column identifier; survives column renames.
    pub id: u32,
    /// Column name.
    pub name: String,
    /// OOXML totals-row token (`sum`, `average`, ...), absent when the column declares none.
    pub totals_row_function: Option<String>,
}

/// Summary of one Excel table owned by its worksheet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TableSummaryDto {
    /// Stable non-zero OOXML table identifier, unique within the workbook.
    pub id: u32,
    /// Worksheet-local programmatic object-model name.
    pub name: String,
    /// Workbook-global formula and UI name; it may differ from `name`.
    pub display_name: String,
    /// Full table range in A1 notation, including header and totals rows.
    pub range: String,
    /// Declared header row count.
    pub header_row_count: u32,
    /// Declared totals row count.
    pub totals_row_count: u32,
    /// Columns in XLSX declaration order.
    pub columns: Vec<TableColumnDto>,
}

/// Summary of one worksheet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SheetSummaryDto {
    /// Stable workbook-local sheet identifier.
    pub id: u32,
    /// Sheet name.
    pub name: String,
    /// `visible`, `hidden`, or `very_hidden`.
    pub visibility: String,
    /// Number of stored sparse cells.
    pub cell_count: u64,
    /// Smallest used rectangle, when the sheet is non-empty.
    pub used_range: Option<String>,
    /// Merged ranges in A1 notation, sorted by top-left address.
    ///
    /// `#[serde(default)]` is deliberate: an absent list means "no merges", which is
    /// semantically honest, so payloads from older producers keep deserializing.
    #[serde(default)]
    pub merged_ranges: Vec<String>,
    /// Tables owned by this sheet in XLSX declaration order.
    ///
    /// `#[serde(default)]` is deliberate for the same reason as `merged_ranges`.
    #[serde(default)]
    pub tables: Vec<TableSummaryDto>,
    /// Worksheet-level autoFilter range in A1 notation, when the sheet declares one.
    #[serde(default)]
    pub auto_filter: Option<String>,
    /// Zero-based `filterColumn` identifiers of the worksheet-level autoFilter that declare a filter
    /// condition. Omitted when none does.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub auto_filter_filtered_columns: Vec<u32>,
    /// Hidden rows as ascending A1 row ranges such as `2:4`; a filter's hidden rows are included.
    /// Omitted when the sheet hides no row.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_rows: Vec<String>,
    /// Frozen rows and columns of the sheet's default view. Omitted when the sheet has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frozen_pane: Option<crate::FrozenPaneDto>,
    /// The sheet's tab color. Omitted when it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_color: Option<crate::ColorDto>,
    /// Hidden columns as ascending A1 column ranges such as `D:F`. Omitted when the sheet hides
    /// no column.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_columns: Vec<String>,
    /// Rows in an outline group or summarizing a collapsed one, as ascending spans sharing a
    /// level and collapsed flag. Omitted when there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub row_outlines: Vec<OutlineSpanDto>,
    /// Columns in an outline group or summarizing a collapsed one, as for `row_outlines`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub column_outlines: Vec<OutlineSpanDto>,
}

/// An inclusive span of one-based rows or columns sharing an outline level and collapsed flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OutlineSpanDto {
    /// First one-based row or column.
    pub first: u32,
    /// Last one-based row or column.
    pub last: u32,
    /// Group level from 0 through 7.
    pub level: u8,
    /// Whether the groups the span summarizes are collapsed.
    pub collapsed: bool,
}

/// Transport-safe versioned workbook semantic fingerprint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbookFingerprintDto {
    /// Semantic fingerprint schema version.
    pub schema_version: u16,
    /// Lower-case 64-character digest hexadecimal.
    pub digest_hex: String,
}

/// Bounded workbook metadata returned without cell contents.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbookSummaryDto {
    /// Interop schema version.
    pub schema_version: u32,
    /// Current monotonic semantic revision.
    pub semantic_revision: u64,
    /// Versioned history-independent semantic fingerprint.
    pub fingerprint: WorkbookFingerprintDto,
    /// Whether the session preserves an opened XLSX or XLSM package.
    pub document_backed: bool,
    /// `xlsx`, `xlsm`, or `new_xlsx`.
    pub document_kind: String,
    /// Workbook date system.
    pub date_system: String,
    /// Read-time compatibility diagnostic count.
    pub diagnostic_count: u64,
    /// The package's `fullCalcOnLoad` declaration, when present. A producer that sets it, such
    /// as xlsxwriter, may store placeholder formula results for the spreadsheet app to replace,
    /// so saved results are not reliable without calculating.
    #[serde(default)]
    pub full_calculation_on_load: Option<bool>,
    /// Sheets in workbook order.
    pub sheets: Vec<SheetSummaryDto>,
}

/// Result counts for one completed calculation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CalculationReportDto {
    /// Interop schema version.
    pub schema_version: u32,
    /// Workbook revision used for the result.
    pub semantic_revision: u64,
    /// Direct formula result count.
    pub formula_count: u64,
    /// Direct formula values produced.
    pub value_count: u64,
    /// Direct formulas whose result was withheld.
    pub unavailable_count: u64,
    /// Formula and array materialization cell count.
    pub materialized_cell_count: u64,
}

/// One statically scanned formula capability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CapabilityEntryDto {
    /// Formula cell.
    pub cell: CellReferenceDto,
    /// Whether the formula is supported under current deterministic inputs.
    pub supported: bool,
    /// Stable issue codes when unsupported.
    pub issue_codes: Vec<String>,
}

/// Paged static capability scan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CapabilityPageDto {
    /// Interop schema version.
    pub schema_version: u32,
    /// Total formula count.
    pub formula_count: u64,
    /// Supported formula count.
    pub supported_count: u64,
    /// Zero-based entry offset.
    pub offset: u64,
    /// Offset for the next page, or `None`.
    pub next_offset: Option<u64>,
    /// Returned entries.
    pub entries: Vec<CapabilityEntryDto>,
}

/// Aggregated use of one normalized function.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FunctionUsageEntryDto {
    /// Uppercase normalized function name.
    pub name: String,
    /// Whether the function has an implemented kernel.
    pub supported: bool,
    /// Static call count, serialized as a decimal string. `u64::MAX` means at least that many.
    #[serde(with = "crate::usage_count")]
    #[schemars(with = "String")]
    pub call_count: u64,
    /// Distinct formula-cell count.
    pub formula_count: u64,
    /// Deterministic bounded cell samples.
    pub sample_cells: Vec<CellReferenceDto>,
}

/// Workbook-level function demand report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FunctionUsageReportDto {
    /// Interop schema version.
    pub schema_version: u32,
    /// Formula cells inspected.
    pub formula_count: u64,
    /// Formula cells whose syntax could be analyzed.
    pub parsed_formula_count: u64,
    /// Formula cells excluded due to parse failures.
    pub unparsed_formula_count: u64,
    /// Entries ordered by normalized name.
    pub entries: Vec<FunctionUsageEntryDto>,
}

/// One accepted name in the calculation function catalog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FunctionCatalogEntryDto {
    /// Accepted Excel-facing name.
    pub name: String,
    /// Canonical calculation-kernel name.
    pub canonical_name: String,
    /// Whether the name is a compatibility alias.
    pub alias: bool,
    /// Whether the function may return a multi-cell array.
    pub returns_array: bool,
    /// Whether the name is in the tracked official function list.
    pub official: bool,
    /// Fewest arguments a call takes.
    #[serde(default)]
    pub min_arguments: Option<u32>,
    /// Most arguments a call takes, or `None` when unbounded.
    #[serde(default)]
    pub max_arguments: Option<u32>,
    /// Size of the groups arguments past the minimum come in: 1 for any count in range, 2 for
    /// pairs such as the condition and value of `IFS`.
    #[serde(default)]
    pub argument_step: Option<u32>,
}

/// Versioned function catalog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FunctionCatalogReportDto {
    /// Interop schema version.
    pub schema_version: u32,
    /// Deterministically ordered accepted names.
    pub entries: Vec<FunctionCatalogEntryDto>,
}

/// Bounded request for one page of the function catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FunctionCatalogPageRequestDto {
    /// Zero-based entry offset.
    #[serde(default)]
    pub offset: u64,
    /// Page size; zero selects the default, with a hard maximum of 10,000.
    #[serde(default)]
    #[schemars(range(max = 10_000))]
    pub limit: u32,
}

/// One page of the versioned function catalog, in catalog order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FunctionCatalogPageDto {
    /// Interop schema version.
    pub schema_version: u32,
    /// Number of accepted names in the catalog.
    pub total: u64,
    /// Offset represented by the first returned entry.
    pub offset: u64,
    /// Offset for the next page, or `None` at the end.
    pub next_offset: Option<u64>,
    /// Returned entries.
    pub entries: Vec<FunctionCatalogEntryDto>,
}

/// Result of saving a session's edits into its source package without calculating.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditWriteReportDto {
    /// Interop schema version.
    pub schema_version: u32,
    /// Formulas the edits can affect, in cell order. Their saved results were removed so the
    /// spreadsheet app recalculates them; every other formula keeps its saved result.
    pub affected_formulas: Vec<CellReferenceDto>,
    /// Whether the output asks the spreadsheet app to recalculate when it opens the file, which
    /// happens exactly when a formula is affected.
    pub requests_host_recalculation: bool,
    /// Package parts rewritten.
    pub changed_parts: Vec<String>,
    /// Stale package parts intentionally removed.
    pub removed_parts: Vec<String>,
    /// Lowercase hexadecimal SHA-256 identity of the source package the session was opened from.
    pub input_sha256: String,
    /// Lowercase hexadecimal SHA-256 identity of the exact verified output bytes.
    pub output_sha256: String,
}

/// Result of saving a verified workbook package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WriteReportDto {
    /// Interop schema version.
    pub schema_version: u32,
    /// Whether every required result was materialized.
    pub complete: bool,
    /// Unavailable-result policy used.
    pub policy: String,
    /// Typed direct-formula, legacy-array-region, and dynamic-spill-region cells written.
    pub materialized_count: u64,
    /// Cells whose stale saved result was invalidated.
    pub invalidated_cells: Vec<CellReferenceDto>,
    /// Package parts rewritten.
    pub changed_parts: Vec<String>,
    /// Package parts intentionally removed.
    pub removed_parts: Vec<String>,
    /// Write diagnostic count.
    pub diagnostic_count: u64,
    /// Lowercase hexadecimal SHA-256 identity of the exact verified output bytes.
    pub output_sha256: String,
    /// The first write diagnostics, at most 100, in the order the write reported them.
    #[serde(default)]
    pub diagnostics: Vec<DiagnosticDto>,
    /// Whether `diagnostics` leaves out some of the `diagnostic_count` diagnostics.
    #[serde(default)]
    pub diagnostics_truncated: bool,
}

#[cfg(test)]
mod tests {
    use super::{
        DefinedNameInspectionResultDto, EditBatchDto, EditBatchV2Dto, TableChangeV2Dto,
        WorkbookChangeDto, WorkbookChangeV2Dto,
    };
    use serde_json::json;

    /// The DTOs carry `deny_unknown_fields`, so adding a field to a variant would be a breaking
    /// change to the JSON boundary if a missing one were also rejected. It is not: serde reads an
    /// absent `Option` as `None`. Interop is `publish = false` and reaches Python, Node.js, and
    /// MCP as JSON, so this is what makes a field addition non-breaking for those consumers.
    #[test]
    fn an_absent_optional_field_is_read_as_none() {
        let without_flag = r#"{
            "kind": "set_calculation_hints",
            "mode": "manual",
            "calculation_id": null,
            "full_calculation_on_load": null,
            "force_full_calculation": null
        }"#;
        let parsed: WorkbookChangeDto = serde_json::from_str(without_flag)
            .expect("a client that predates the field still parses");
        assert_eq!(
            parsed,
            WorkbookChangeDto::SetCalculationHints {
                mode: Some("manual".to_owned()),
                calculation_id: None,
                full_calculation_on_load: None,
                force_full_calculation: None,
                iterative_calculation: None,
            }
        );
    }

    #[test]
    fn an_unknown_field_is_still_rejected() {
        let misspelled = r#"{"kind": "set_calculation_hints", "iterativeCalculation": true}"#;
        serde_json::from_str::<WorkbookChangeDto>(misspelled)
            .expect_err("deny_unknown_fields must still catch a misspelled field");
    }

    #[test]
    fn empty_defined_name_reference_has_a_stable_tagged_shape() {
        assert_eq!(
            serde_json::to_value(DefinedNameInspectionResultDto::EmptyReference)
                .expect("empty reference serializes"),
            serde_json::json!({"kind": "empty_reference"})
        );
    }

    #[test]
    fn edit_v2_adds_table_operations_without_changing_v1_json_shapes() {
        let v1: WorkbookChangeV2Dto = serde_json::from_value(serde_json::json!({
            "kind": "rename_sheet",
            "sheet": "Old",
            "new_name": "New"
        }))
        .expect("v1 operation in v2");
        assert!(matches!(
            v1,
            WorkbookChangeV2Dto::V1(WorkbookChangeDto::RenameSheet { .. })
        ));
        let table: WorkbookChangeV2Dto = serde_json::from_value(serde_json::json!({
            "kind": "rename_table_column",
            "table_id": 7,
            "column_id": 3,
            "new_name": "Gross Amount"
        }))
        .expect("table operation");
        assert_eq!(
            table,
            WorkbookChangeV2Dto::Table(TableChangeV2Dto::RenameTableColumn {
                table_id: 7,
                column_id: 3,
                new_name: "Gross Amount".to_owned(),
            })
        );
        serde_json::from_value::<WorkbookChangeV2Dto>(serde_json::json!({
            "kind": "rename_table",
            "table_id": 7,
            "new_display_name": "Orders",
            "unexpected": true
        }))
        .expect_err("v2 table variants remain closed");
    }

    #[test]
    fn changes_and_their_values_are_read_only_from_objects() {
        let value = json!({"kind": "number", "value": 1.0});
        let change =
            json!({"kind": "set_value", "sheet": "Sheet1", "address": "A1", "value": value});
        serde_json::from_value::<EditBatchDto>(json!({"changes": [change]})).expect("v1 objects");
        serde_json::from_value::<EditBatchV2Dto>(json!({"changes": [change]})).expect("v2 objects");
        for (changes, v1_error) in [
            (
                json!([["set_value", "Sheet1", "A1", value]]),
                "invalid type: sequence, expected internally tagged enum WorkbookChangeDto",
            ),
            (
                json!([{"kind": "set_value", "sheet": "Sheet1", "address": "A1", "value": ["number", 1.0]}]),
                "invalid type: sequence, expected internally tagged enum WritableCellValueDto",
            ),
        ] {
            assert_eq!(
                serde_json::from_value::<EditBatchDto>(json!({"changes": changes}))
                    .expect_err("v1 reads only objects")
                    .to_string(),
                v1_error
            );
            assert_eq!(
                serde_json::from_value::<EditBatchV2Dto>(json!({"changes": changes}))
                    .expect_err("v2 reads only objects")
                    .to_string(),
                "data did not match any variant of untagged enum WorkbookChangeV2Dto"
            );
        }
        assert_eq!(
            serde_json::from_value::<EditBatchV2Dto>(
                json!({"changes": [["rename_table", 7, "T"]]})
            )
            .expect_err("v2 table operations read only objects")
            .to_string(),
            "data did not match any variant of untagged enum WorkbookChangeV2Dto"
        );
    }
}
