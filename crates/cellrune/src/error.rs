use std::error::Error;
use std::fmt;

const MESSAGE_ROW_OUT_OF_RANGE: &str = "row is outside the supported Excel range";
const MESSAGE_COLUMN_OUT_OF_RANGE: &str = "column is outside the supported Excel range";
const MESSAGE_CELL_ADDRESS_INVALID: &str = "cell address is not valid A1 notation";
const MESSAGE_RANGE_REVERSED: &str = "range start must not be after range end";
const MESSAGE_SHEET_ID_ZERO: &str = "sheet ID must be greater than zero";
const MESSAGE_SHEET_NAME_EMPTY: &str = "sheet name must not be empty";
const MESSAGE_SHEET_NAME_TOO_LONG: &str = "sheet name exceeds 31 UTF-16 code units";
const MESSAGE_SHEET_NAME_INVALID_CHARACTER: &str = "sheet name contains an invalid character";
const MESSAGE_SHEET_NAME_APOSTROPHE_BOUNDARY: &str =
    "sheet name must not begin or end with an apostrophe";
const MESSAGE_DUPLICATE_SHEET_ID: &str = "workbook contains a duplicate sheet ID";
const MESSAGE_DUPLICATE_SHEET_NAME: &str =
    "workbook contains a duplicate case-insensitive sheet name";
const MESSAGE_DUPLICATE_CELL: &str = "sheet contains a duplicate cell address";
const MESSAGE_DEFINED_NAME_EMPTY: &str = "defined name must not be empty";
const MESSAGE_DEFINED_NAME_TOO_LONG: &str = "defined name exceeds 255 UTF-16 code units";
const MESSAGE_DEFINED_NAME_CONTROL: &str = "defined name contains a control character";
const MESSAGE_DEFINED_NAME_UNKNOWN_SHEET: &str = "defined name scope references an unknown sheet";
const MESSAGE_DUPLICATE_DEFINED_NAME: &str =
    "workbook contains a duplicate case-insensitive defined name in one scope";
const MESSAGE_NON_FINITE_NUMBER: &str = "cell number must be finite";
const MESSAGE_FORMULA_EMPTY: &str = "formula text must not be empty";
const MESSAGE_XLSX_FORMULA_EQUALS: &str =
    "XLSX formula text must not include a leading equals sign";
const MESSAGE_USER_FORMULA_EQUALS: &str = "user formula text must begin with an equals sign";
const MESSAGE_SOURCE_ID_EMPTY: &str = "source ID must not be empty";
const MESSAGE_DIAGNOSTIC_CODE_INVALID: &str =
    "diagnostic code must use lowercase dotted identifiers";
const MESSAGE_PROVIDER_NAME_EMPTY: &str = "provider name must not be empty";
const MESSAGE_PROVIDER_VERSION_EMPTY: &str = "provider version must not be empty";
const MESSAGE_DIAGNOSTIC_MESSAGE_EMPTY: &str = "diagnostic message must not be empty";
const MESSAGE_UNKNOWN_SHEET_ID: &str = "workbook does not contain the requested sheet ID";
const MESSAGE_CELL_NOT_FOUND: &str = "workbook does not contain the requested cell";
const MESSAGE_SHEET_ID_EXHAUSTED: &str = "workbook cannot allocate another sheet ID";
const MESSAGE_LAST_VISIBLE_SHEET: &str = "workbook must retain at least one visible sheet";
const MESSAGE_SEMANTIC_REVISION_EXHAUSTED: &str = "workbook semantic revision is exhausted";
const MESSAGE_PRESENTATION_REVISION_EXHAUSTED: &str = "workbook presentation revision is exhausted";
const MESSAGE_PHONETIC_RANGE_EMPTY: &str = "phonetic text range start must be less than its end";
const MESSAGE_PHONETIC_RANGE_OUT_OF_BOUNDS: &str = "phonetic text range exceeds the base text";
const MESSAGE_PHONETIC_RANGE_SPLITS_SURROGATE: &str =
    "phonetic text range must use UTF-16 character boundaries";
const MESSAGE_PHONETIC_RUNS_OUT_OF_ORDER: &str =
    "phonetic runs must be ordered and non-overlapping";
const MESSAGE_PHONETIC_TEXT_EMPTY: &str = "phonetic text must not be empty";
const MESSAGE_PHONETIC_TEXT_INVALID_CHARACTER: &str =
    "phonetic text contains a character forbidden by XML 1.0";
const MESSAGE_PHONETICS_REQUIRE_TEXT_CELL: &str =
    "phonetic annotations require a literal text cell";
const MESSAGE_PHONETIC_FONT_ID_UNSUPPORTED: &str =
    "phonetic authoring currently supports only the default font record";
const MESSAGE_ANNOTATED_TEXT_REPLACEMENT_REQUIRED: &str =
    "annotated text must be cleared or replaced atomically";
const MESSAGE_ARRAY_FORMULA_PART_EDIT: &str =
    "a cell inside a legacy array formula cannot be edited apart from its anchor";
const MESSAGE_FROZEN_ROWS_OUT_OF_RANGE: &str =
    "frozen row count cannot produce a valid top-left cell";
const MESSAGE_FONT_NAME_INVALID: &str =
    "font name must be 1 through 31 UTF-16 code units without control characters";
const MESSAGE_FORMAT_VALUE_OUT_OF_RANGE: &str = "cell format value is outside its allowed range";
const MESSAGE_FROZEN_COLUMNS_OUT_OF_RANGE: &str =
    "frozen column count cannot produce a valid top-left cell";
const MESSAGE_TABLE_ID_ZERO: &str = "table ID must be greater than zero";
const MESSAGE_TABLE_COLUMN_ID_ZERO: &str = "table column ID must be greater than zero";
const MESSAGE_TABLE_NAME_EMPTY: &str = "table name must not be empty";
const MESSAGE_TABLE_NAME_TOO_LONG: &str = "table name exceeds 255 UTF-16 code units";
const MESSAGE_TABLE_NAME_INVALID_CHARACTER: &str = "table name contains an invalid character";
const MESSAGE_TABLE_NAME_REFERENCE_CONFLICT: &str =
    "table name must not be an A1 or R1C1 reference";
const MESSAGE_DUPLICATE_TABLE_DISPLAY_NAME: &str =
    "workbook contains a duplicate case-insensitive table display name";
const MESSAGE_DUPLICATE_TABLE_ID: &str = "workbook contains a duplicate table ID";
const MESSAGE_DUPLICATE_TABLE_PROGRAMMATIC_NAME: &str =
    "worksheet contains a duplicate case-insensitive programmatic table name";
const MESSAGE_TABLE_DISPLAY_NAME_CONFLICTS_WITH_DEFINED_NAME: &str =
    "table display name conflicts with a workbook defined name";
const MESSAGE_TABLE_COLUMNS_EMPTY: &str = "table must declare at least one column";
const MESSAGE_TABLE_COLUMN_COUNT_MISMATCH: &str =
    "table column count does not match the table range width";
const MESSAGE_TABLE_COLUMN_NAME_EMPTY: &str = "table column name must not be empty";
const MESSAGE_TABLE_HEADER_REQUIRES_TEXT: &str =
    "a table header cell accepts only a text column name";
const MESSAGE_TABLE_COLUMN_NAME_TOO_LONG: &str = "table column name exceeds 255 UTF-16 code units";
const MESSAGE_TABLE_COLUMN_NAME_INVALID_CHARACTER: &str =
    "table column name contains a character forbidden by XML 1.0";
const MESSAGE_TABLE_COLUMN_NAME_SPACE_BOUNDARY: &str =
    "table column name must not begin or end with an ASCII space";
const MESSAGE_DUPLICATE_TABLE_COLUMN_NAME: &str =
    "table contains a duplicate case-insensitive column name";
const MESSAGE_DUPLICATE_TABLE_COLUMN_ID: &str = "table contains a duplicate column identifier";
const MESSAGE_OVERLAPPING_TABLES: &str = "worksheet contains overlapping table ranges";
const MESSAGE_TABLE_ROW_COUNTS_EXCEED_RANGE: &str =
    "table header and totals rows exceed the table range height";
const MESSAGE_INVALID_TABLE_TOTALS_METADATA: &str =
    "table totals label, function, and formula metadata are inconsistent";
const MESSAGE_UNKNOWN_TABLE_ID: &str = "workbook does not contain the requested table ID";
const MESSAGE_UNKNOWN_TABLE_COLUMN_ID: &str = "table does not contain the requested column ID";
const MESSAGE_TABLE_DATA_ROWS_REVERSED: &str = "table data row start must not be after its end";
const MESSAGE_TABLE_RESIZE_HEADER_UNDERFLOW: &str =
    "table data row start cannot accommodate the declared header rows";
const MESSAGE_TABLE_MATERIALIZATION_COLLISION: &str =
    "table materialization would overwrite non-equivalent worksheet content";
const MESSAGE_UNSUPPORTED_TABLE_AUTHORING_METADATA: &str =
    "table metadata cannot be preserved safely by this authoring operation";
const MESSAGE_TABLE_TOTALS_CELL_OCCUPIED: &str =
    "a new table column requires an empty totals-row cell";
const MESSAGE_DATA_VALIDATION_RANGES_INVALID: &str =
    "a data validation rule must apply to between 1 and 32767 ranges";
const MESSAGE_DATA_VALIDATION_FORMULA_MISSING: &str =
    "a data validation rule lacks a formula its type and operator need";
const MESSAGE_DATA_VALIDATION_FORMULA_INVALID: &str = "a data validation formula cannot be parsed";
const MESSAGE_DATA_VALIDATION_TEXT_TOO_LONG: &str =
    "a data validation title or message is longer than Excel keeps";
const MESSAGE_DATA_VALIDATION_TEXT_INVALID: &str =
    "a data validation formula, title, or message holds a character XML cannot carry";
const MESSAGE_DATA_VALIDATION_INDEX_OUT_OF_RANGE: &str =
    "the sheet has no data validation rule at the requested index";
const MESSAGE_DATA_VALIDATION_OVERLAPS_UNMODELED_RULE: &str =
    "a data validation edit would change cells of a rule the workbook model does not hold";
const MESSAGE_SHEET_AUTO_FILTER_NOT_FOUND: &str =
    "worksheet does not declare a sheet-level auto-filter";
const MESSAGE_SHEET_AUTO_FILTER_OVERLAPS_TABLE: &str =
    "a sheet-level auto-filter must not overlap a table";
const MESSAGE_COLUMN_WIDENING_RANGE_INVALID: &str =
    "a widened range must keep the current rows and contain the current range";
const MESSAGE_COLUMN_WIDENING_OVERLAP: &str = "widened columns must not overlap a merged range, legacy array formula, or declared spill range";
const MESSAGE_FORMULA_REWRITE_PARSE_FAILED: &str =
    "a formula the edit must rewrite could not be parsed for typed rewriting";
const MESSAGE_STRUCTURAL_EDIT_EMPTY: &str = "a row or column insertion must insert at least one";
const MESSAGE_CONTENT_SHIFTED_OFF_SHEET: &str =
    "an insertion cannot shift nonblank cells off the sheet";
const MESSAGE_MERGED_RANGE_SPLIT: &str =
    "a structural edit cannot move or overwrite part of a merged range";
const MESSAGE_TABLE_HEADER_SHIFT: &str =
    "a structural edit cannot delete, move, or overwrite a table's header row";
const MESSAGE_TABLE_DATA_ROWS_DELETED: &str =
    "deleting every data row of a table is refused because Excel keeps one";
const MESSAGE_TABLE_SPLIT: &str =
    "a structural edit cannot delete, move, or overwrite part of a table or its totals row";
const MESSAGE_COPY_DESTINATION_SHAPE: &str =
    "a copy destination must repeat the source range a whole number of times";
const MESSAGE_COPY_UNSUPPORTED_FORMULA: &str = "a formula with a spill reference, a legacy array formula, or a data-table formula cannot be copied";
const MESSAGE_SHEET_IMPORT_UNSUPPORTED: &str =
    "a sheet cannot be imported with content the target workbook cannot hold";
const MESSAGE_MERGED_RANGE_OVERLAP: &str = "a merged range cannot overlap another merged range, a table, an array formula, or a spill range";
const MESSAGE_HYPERLINK_TEXT_INVALID: &str = "a hyperlink target, location, display text, or tooltip must not be empty or hold a character XML 1.0 cannot carry";
const MESSAGE_HYPERLINK_TEXT_TOO_LONG: &str =
    "a hyperlink target, location, display text, or tooltip must not be longer than Excel keeps";
const MESSAGE_HYPERLINK_COUNT_EXCEEDED: &str =
    "a sheet must not hold more hyperlinks than Excel keeps";
const MESSAGE_COMMENT_TEXT_INVALID: &str = "a note's text or author must hold only characters XML 1.0 can carry, and an author must not be empty";
const MESSAGE_COMMENT_THREADED: &str =
    "a cell holding a threaded comment cannot have a note set or cleared";
const MESSAGE_NUMBER_FORMAT_BUILTIN_ID: &str = "built-in number format ID must be less than 164";
const MESSAGE_NUMBER_FORMAT_CUSTOM_ID: &str = "custom number format ID must be at least 164";
const MESSAGE_NUMBER_FORMAT_CODE_EMPTY: &str = "custom number format code must not be empty";
const MESSAGE_TABLE_RANGE_OVERLAP: &str =
    "a table range overlaps a merged range or legacy array formula";
const MESSAGE_TABLE_RANGE_INVALID: &str = "a table range must keep its header row, overlap the table's columns, and hold a row below the header";
const MESSAGE_DEFINED_NAME_RENAME_SHADOWED: &str =
    "a defined name in the other scope already uses the new name";
const MESSAGE_UNKNOWN_DEFINED_NAME: &str =
    "no defined name has the supplied name in the supplied scope";
const MESSAGE_DEFINED_NAME_SYNTAX_INVALID: &str = "a defined name must start with a letter, underscore, or backslash, hold no space, and not read as a cell reference, R, C, a logical value, or an expression";
const MESSAGE_SHEET_POSITION_OUT_OF_RANGE: &str = "sheet position is outside the tab order";

/// Stable machine-readable code for a format-neutral validation failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum ValidationErrorCode {
    /// A row index is outside the supported Excel range.
    RowOutOfRange,
    /// A column index is outside the supported Excel range.
    ColumnOutOfRange,
    /// A cell address is not valid A1 notation.
    CellAddressInvalid,
    /// A range start is after its end.
    RangeStartAfterEnd,
    /// A sheet identifier is zero.
    SheetIdZero,
    /// A sheet name is empty.
    SheetNameEmpty,
    /// A sheet name exceeds Excel's length limit.
    SheetNameTooLong,
    /// A sheet name contains a forbidden character.
    SheetNameInvalidCharacter,
    /// A sheet name begins or ends with an apostrophe.
    SheetNameApostropheBoundary,
    /// A workbook contains a duplicate sheet identifier.
    DuplicateSheetId,
    /// A workbook contains a duplicate case-insensitive sheet name.
    DuplicateSheetName,
    /// A sheet contains a duplicate cell address.
    DuplicateCell,
    /// A defined name is empty.
    DefinedNameEmpty,
    /// A defined name exceeds Excel's length limit.
    DefinedNameTooLong,
    /// A defined name contains a control character.
    DefinedNameControlCharacter,
    /// A sheet-scoped defined name references an unknown sheet.
    DefinedNameUnknownSheet,
    /// A workbook contains a duplicate defined name in one scope.
    DuplicateDefinedName,
    /// A numeric cell contains NaN or infinity.
    NonFiniteNumber,
    /// Formula text is empty.
    FormulaEmpty,
    /// Stored XLSX formula text includes a leading equals sign.
    XlsxFormulaHasLeadingEquals,
    /// User formula text omits a leading equals sign.
    UserFormulaMissingLeadingEquals,
    /// A source identifier is empty.
    SourceIdEmpty,
    /// A diagnostic code does not follow the stable code grammar.
    DiagnosticCodeInvalid,
    /// A provenance provider name is empty.
    ProviderNameEmpty,
    /// A provenance provider version is empty.
    ProviderVersionEmpty,
    /// A diagnostic message is empty.
    DiagnosticMessageEmpty,
    /// A draft operation references an unknown sheet.
    UnknownSheetId,
    /// A draft operation references a missing sparse cell.
    CellNotFound,
    /// No additional nonzero sheet identifier can be allocated.
    SheetIdExhausted,
    /// A workbook edit would hide its last visible sheet.
    LastVisibleSheet,
    /// The semantic revision counter is exhausted.
    SemanticRevisionExhausted,
    /// The presentation revision counter is exhausted.
    PresentationRevisionExhausted,
    /// A phonetic range is empty or reversed.
    PhoneticRangeEmpty,
    /// A phonetic range exceeds its base text.
    PhoneticRangeOutOfBounds,
    /// A phonetic range boundary splits a UTF-16 surrogate pair.
    PhoneticRangeSplitsSurrogate,
    /// Phonetic runs are unordered or overlapping.
    PhoneticRunsOutOfOrder,
    /// A phonetic run contains no text.
    PhoneticTextEmpty,
    /// Phonetic text contains a character forbidden by XML 1.0.
    PhoneticTextInvalidCharacter,
    /// Phonetic annotations target a non-text cell.
    PhoneticsRequireTextCell,
    /// A phonetic annotation references an unsupported font record.
    PhoneticFontIdUnsupported,
    /// A normal value edit would discard an existing annotation.
    AnnotatedTextReplacementRequired,
    /// A cell edit targets a legacy array formula range away from its anchor.
    ArrayFormulaPartEdit,
    /// A frozen row count cannot be represented within worksheet bounds.
    FrozenRowsOutOfRange,
    /// A frozen column count cannot be represented within worksheet bounds.
    FrozenColumnsOutOfRange,
    /// A font name is empty, too long, or contains a control character.
    FontNameInvalid,
    /// A font size, color tint, column width, row height, indent, or text rotation is out of range.
    FormatValueOutOfRange,
    /// A built-in number format uses a custom-format identifier.
    BuiltInNumberFormatId,
    /// A custom number format uses a reserved built-in identifier.
    CustomNumberFormatId,
    /// A custom number format code is empty.
    NumberFormatCodeEmpty,
    /// A table identifier is zero.
    TableIdZero,
    /// A table column identifier is zero.
    TableColumnIdZero,
    /// A table name is empty.
    TableNameEmpty,
    /// A table name exceeds Excel's length limit.
    TableNameTooLong,
    /// A table name contains a forbidden character.
    TableNameInvalidCharacter,
    /// A table name is an A1 or R1C1 reference.
    TableNameReferenceConflict,
    /// A workbook contains a duplicate case-insensitive table display name.
    DuplicateTableDisplayName,
    /// A workbook contains a duplicate table identifier.
    DuplicateTableId,
    /// One worksheet contains a duplicate programmatic table name.
    DuplicateTableProgrammaticName,
    /// A table display name conflicts with a defined name.
    TableDisplayNameConflictsWithDefinedName,
    /// A table declares no columns.
    TableColumnsEmpty,
    /// A table's column count disagrees with its range width.
    TableColumnCountMismatch,
    /// A table column name is empty.
    TableColumnNameEmpty,
    /// A table header cell edit is not a text column name.
    TableHeaderRequiresText,
    /// A table column name exceeds Excel's length limit.
    TableColumnNameTooLong,
    /// A table column name contains a character forbidden by XML 1.0.
    TableColumnNameInvalidCharacter,
    /// A table-column authoring name begins or ends with an ASCII space.
    TableColumnNameSpaceBoundary,
    /// A table contains a duplicate case-insensitive column name.
    DuplicateTableColumnName,
    /// A table contains a duplicate column identifier.
    DuplicateTableColumnId,
    /// Two tables on one worksheet have overlapping ranges.
    OverlappingTables,
    /// A table's header and totals rows exceed its range height.
    TableRowCountsExceedRange,
    /// A table column contains inconsistent totals metadata.
    InvalidTableTotalsMetadata,
    /// A draft operation references an unknown table ID.
    UnknownTableId,
    /// A draft operation references an unknown table column ID.
    UnknownTableColumnId,
    /// A table resize declares reversed data rows.
    TableDataRowsReversed,
    /// A table resize cannot place its header above the first data row.
    TableResizeHeaderUnderflow,
    /// Table materialization would overwrite non-equivalent worksheet content.
    TableMaterializationCollision,
    /// Table metadata cannot be safely authored.
    UnsupportedTableAuthoringMetadata,
    /// A table widening adds a column whose totals-row cell is not empty.
    TableTotalsCellOccupied,
    /// A draft operation targets a sheet without a sheet-level auto-filter.
    SheetAutoFilterNotFound,
    /// A sheet-level auto-filter and a table would overlap.
    SheetAutoFilterOverlapsTable,
    /// A column widening changes the row span or does not contain the current range.
    ColumnWideningRangeInvalid,
    /// Widened columns overlap a merged range, legacy array formula, or declared spill range.
    ColumnWideningOverlap,
    /// A target-related formula could not be parsed for typed rewriting.
    FormulaRewriteParseFailed,
    /// A table range overlaps a merged range or legacy array formula.
    TableRangeOverlap,
    /// A table range has no row below its header, or a new range moves the header row or keeps none of the table's columns.
    TableRangeInvalid,
    /// A data validation rule applies to no range, or to more ranges than Excel keeps.
    DataValidationRangesInvalid,
    /// A data validation rule lacks a formula its type and operator need.
    DataValidationFormulaMissing,
    /// A data validation formula cannot be parsed.
    DataValidationFormulaInvalid,
    /// A data validation title or message is longer than Excel keeps.
    DataValidationTextTooLong,
    /// A data validation formula, title, or message holds a character XML 1.0 cannot carry.
    DataValidationTextInvalid,
    /// A data validation edit names a rule index past the sheet's rules.
    DataValidationIndexOutOfRange,
    /// A data validation edit would change the cells of a rule the reader could not model.
    DataValidationOverlapsUnmodeledRule,
    /// A defined-name rename would let a name in the other scope take over references.
    DefinedNameRenameShadowed,
    /// A defined-name edit names no defined name in the supplied scope.
    UnknownDefinedName,
    /// A defined-name edit gives a name a formula would read as something else.
    DefinedNameSyntaxInvalid,
    /// A sheet move or copy names a tab position past the end of the tab order.
    SheetPositionOutOfRange,
    /// A row or column insertion inserts nothing.
    StructuralEditEmpty,
    /// An insertion would shift nonblank cells off the sheet.
    ContentShiftedOffSheet,
    /// A structural edit would move or overwrite part of a merged range.
    MergedRangeSplit,
    /// A structural edit would delete, move, or overwrite a table's header row.
    TableHeaderShift,
    /// A deletion would remove every data row of a table.
    TableDataRowsDeleted,
    /// A structural edit would delete, move, or overwrite part of a table or its totals row.
    TableSplit,
    /// A copy destination does not repeat the source range a whole number of times.
    CopyDestinationShape,
    /// A copy would copy a formula with a spill reference, a legacy array formula, or a data-table
    /// formula.
    CopyUnsupportedFormula,
    /// An imported sheet holds content the target workbook cannot hold as Excel would.
    SheetImportUnsupported,
    /// A merged range would overlap another merged range, a table, an array formula, or a spill
    /// range.
    MergedRangeOverlap,
    /// A hyperlink target, location, display text, or tooltip is empty or holds a character
    /// XML 1.0 cannot carry.
    HyperlinkTextInvalid,
    /// A hyperlink target, location, display text, or tooltip is longer than Excel keeps.
    HyperlinkTextTooLong,
    /// A hyperlink edit would leave a sheet with more hyperlinks than Excel keeps.
    HyperlinkCountExceeded,
    /// A note's text or author holds a character XML 1.0 cannot carry, or its author is empty.
    CommentTextInvalid,
    /// A note edit names a cell holding a threaded comment.
    CommentThreaded,
}

impl ValidationErrorCode {
    /// Returns the stable dotted identifier used across bindings.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RowOutOfRange => "validation.row_out_of_range",
            Self::ColumnOutOfRange => "validation.column_out_of_range",
            Self::CellAddressInvalid => "validation.cell_address_invalid",
            Self::RangeStartAfterEnd => "validation.range_start_after_end",
            Self::SheetIdZero => "validation.sheet_id_zero",
            Self::SheetNameEmpty => "validation.sheet_name_empty",
            Self::SheetNameTooLong => "validation.sheet_name_too_long",
            Self::SheetNameInvalidCharacter => "validation.sheet_name_invalid_character",
            Self::SheetNameApostropheBoundary => "validation.sheet_name_apostrophe_boundary",
            Self::DuplicateSheetId => "validation.duplicate_sheet_id",
            Self::DuplicateSheetName => "validation.duplicate_sheet_name",
            Self::DuplicateCell => "validation.duplicate_cell",
            Self::DefinedNameEmpty => "validation.defined_name_empty",
            Self::DefinedNameTooLong => "validation.defined_name_too_long",
            Self::DefinedNameControlCharacter => "validation.defined_name_control_character",
            Self::DefinedNameUnknownSheet => "validation.defined_name_unknown_sheet",
            Self::DuplicateDefinedName => "validation.duplicate_defined_name",
            Self::NonFiniteNumber => "validation.non_finite_number",
            Self::FormulaEmpty => "validation.formula_empty",
            Self::XlsxFormulaHasLeadingEquals => "validation.xlsx_formula_has_leading_equals",
            Self::UserFormulaMissingLeadingEquals => {
                "validation.user_formula_missing_leading_equals"
            }
            Self::SourceIdEmpty => "validation.source_id_empty",
            Self::DiagnosticCodeInvalid => "validation.diagnostic_code_invalid",
            Self::ProviderNameEmpty => "validation.provider_name_empty",
            Self::ProviderVersionEmpty => "validation.provider_version_empty",
            Self::DiagnosticMessageEmpty => "validation.diagnostic_message_empty",
            Self::UnknownSheetId => "validation.unknown_sheet_id",
            Self::CellNotFound => "validation.cell_not_found",
            Self::SheetIdExhausted => "validation.sheet_id_exhausted",
            Self::LastVisibleSheet => "validation.last_visible_sheet",
            Self::SemanticRevisionExhausted => "validation.semantic_revision_exhausted",
            Self::PresentationRevisionExhausted => "validation.presentation_revision_exhausted",
            Self::PhoneticRangeEmpty => "validation.phonetic_range_empty",
            Self::PhoneticRangeOutOfBounds => "validation.phonetic_range_out_of_bounds",
            Self::PhoneticRangeSplitsSurrogate => "validation.phonetic_range_splits_surrogate",
            Self::PhoneticRunsOutOfOrder => "validation.phonetic_runs_out_of_order",
            Self::PhoneticTextEmpty => "validation.phonetic_text_empty",
            Self::PhoneticTextInvalidCharacter => "validation.phonetic_text_invalid_character",
            Self::PhoneticsRequireTextCell => "validation.phonetics_require_text_cell",
            Self::PhoneticFontIdUnsupported => "validation.phonetic_font_id_unsupported",
            Self::AnnotatedTextReplacementRequired => {
                "validation.annotated_text_replacement_required"
            }
            Self::ArrayFormulaPartEdit => "validation.array_formula_part_edit",
            Self::FrozenRowsOutOfRange => "validation.frozen_rows_out_of_range",
            Self::FrozenColumnsOutOfRange => "validation.frozen_columns_out_of_range",
            Self::FontNameInvalid => "validation.font_name_invalid",
            Self::FormatValueOutOfRange => "validation.format_value_out_of_range",
            Self::BuiltInNumberFormatId => "validation.built_in_number_format_id",
            Self::CustomNumberFormatId => "validation.custom_number_format_id",
            Self::NumberFormatCodeEmpty => "validation.number_format_code_empty",
            Self::TableIdZero => "validation.table_id_zero",
            Self::TableColumnIdZero => "validation.table_column_id_zero",
            Self::TableNameEmpty => "validation.table_name_empty",
            Self::TableNameTooLong => "validation.table_name_too_long",
            Self::TableNameInvalidCharacter => "validation.table_name_invalid_character",
            Self::TableNameReferenceConflict => "validation.table_name_reference_conflict",
            Self::DuplicateTableDisplayName => "validation.duplicate_table_display_name",
            Self::DuplicateTableId => "validation.duplicate_table_id",
            Self::DuplicateTableProgrammaticName => "validation.duplicate_table_programmatic_name",
            Self::TableDisplayNameConflictsWithDefinedName => {
                "validation.table_display_name_conflicts_with_defined_name"
            }
            Self::TableColumnsEmpty => "validation.table_columns_empty",
            Self::TableColumnCountMismatch => "validation.table_column_count_mismatch",
            Self::TableColumnNameEmpty => "validation.table_column_name_empty",
            Self::TableHeaderRequiresText => "validation.table_header_requires_text",
            Self::TableColumnNameTooLong => "validation.table_column_name_too_long",
            Self::TableColumnNameInvalidCharacter => {
                "validation.table_column_name_invalid_character"
            }
            Self::TableColumnNameSpaceBoundary => "validation.table_column_name_space_boundary",
            Self::DuplicateTableColumnName => "validation.duplicate_table_column_name",
            Self::DuplicateTableColumnId => "validation.duplicate_table_column_id",
            Self::OverlappingTables => "validation.overlapping_tables",
            Self::TableRowCountsExceedRange => "validation.table_row_counts_exceed_range",
            Self::InvalidTableTotalsMetadata => "validation.invalid_table_totals_metadata",
            Self::UnknownTableId => "validation.unknown_table_id",
            Self::UnknownTableColumnId => "validation.unknown_table_column_id",
            Self::TableDataRowsReversed => "validation.table_data_rows_reversed",
            Self::TableResizeHeaderUnderflow => "validation.table_resize_header_underflow",
            Self::TableMaterializationCollision => "validation.table_materialization_collision",
            Self::UnsupportedTableAuthoringMetadata => {
                "validation.unsupported_table_authoring_metadata"
            }
            Self::TableTotalsCellOccupied => "validation.table_totals_cell_occupied",
            Self::SheetAutoFilterNotFound => "validation.sheet_auto_filter_not_found",
            Self::SheetAutoFilterOverlapsTable => "validation.sheet_auto_filter_overlaps_table",
            Self::ColumnWideningRangeInvalid => "validation.column_widening_range_invalid",
            Self::ColumnWideningOverlap => "validation.column_widening_overlap",
            Self::FormulaRewriteParseFailed => "validation.formula_rewrite_parse_failed",
            Self::TableRangeOverlap => "validation.table_range_overlap",
            Self::TableRangeInvalid => "validation.table_range_invalid",
            Self::DataValidationRangesInvalid => "validation.data_validation_ranges_invalid",
            Self::DataValidationFormulaMissing => "validation.data_validation_formula_missing",
            Self::DataValidationFormulaInvalid => "validation.data_validation_formula_invalid",
            Self::DataValidationTextTooLong => "validation.data_validation_text_too_long",
            Self::DataValidationTextInvalid => "validation.data_validation_text_invalid",
            Self::DataValidationIndexOutOfRange => "validation.data_validation_index_out_of_range",
            Self::DataValidationOverlapsUnmodeledRule => {
                "validation.data_validation_overlaps_unmodeled_rule"
            }
            Self::DefinedNameRenameShadowed => "validation.defined_name_rename_shadowed",
            Self::UnknownDefinedName => "validation.unknown_defined_name",
            Self::DefinedNameSyntaxInvalid => "validation.defined_name_syntax_invalid",
            Self::SheetPositionOutOfRange => "validation.sheet_position_out_of_range",
            Self::StructuralEditEmpty => "validation.structural_edit_empty",
            Self::ContentShiftedOffSheet => "validation.content_shifted_off_sheet",
            Self::MergedRangeSplit => "validation.merged_range_split",
            Self::TableHeaderShift => "validation.table_header_shift",
            Self::TableDataRowsDeleted => "validation.table_data_rows_deleted",
            Self::TableSplit => "validation.table_split",
            Self::CopyDestinationShape => "validation.copy_destination_shape",
            Self::CopyUnsupportedFormula => "validation.copy_unsupported_formula",
            Self::SheetImportUnsupported => "validation.sheet_import_unsupported",
            Self::MergedRangeOverlap => "validation.merged_range_overlap",
            Self::HyperlinkTextInvalid => "validation.hyperlink_text_invalid",
            Self::HyperlinkTextTooLong => "validation.hyperlink_text_too_long",
            Self::HyperlinkCountExceeded => "validation.hyperlink_count_exceeded",
            Self::CommentTextInvalid => "validation.comment_text_invalid",
            Self::CommentThreaded => "validation.comment_threaded",
        }
    }
}

/// A violation of a format-neutral workbook invariant.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ValidationError {
    /// A row index is not in `1..=1_048_576`.
    RowOutOfRange {
        /// Rejected one-based row index.
        value: u32,
    },
    /// A column index is not in `1..=16_384`.
    ColumnOutOfRange {
        /// Rejected one-based column index.
        value: u32,
    },
    /// A cell address does not use an ASCII column label followed by a one-based row number.
    CellAddressInvalid,
    /// A range start is below or to the right of its end.
    RangeStartAfterEnd,
    /// A sheet ID is zero.
    SheetIdZero,
    /// A sheet name is empty.
    SheetNameEmpty,
    /// A sheet name is longer than Excel's 31 UTF-16 code-unit limit.
    SheetNameTooLong {
        /// Length of the rejected name in UTF-16 code units.
        utf16_len: usize,
    },
    /// A sheet name contains a forbidden character.
    SheetNameInvalidCharacter {
        /// Forbidden character found in the sheet name.
        character: char,
    },
    /// A sheet name begins or ends with an apostrophe.
    SheetNameApostropheBoundary,
    /// Two sheets use the same ID.
    DuplicateSheetId {
        /// Repeated nonzero sheet identifier.
        value: u32,
    },
    /// Two sheets use names that compare equal without case.
    DuplicateSheetName {
        /// Repeated sheet name as supplied by the caller.
        name: String,
    },
    /// A sparse sheet contains the same address more than once.
    DuplicateCell {
        /// One-based row of the repeated address.
        row: u32,
        /// One-based column of the repeated address.
        column: u32,
    },
    /// A defined name is empty.
    DefinedNameEmpty,
    /// A defined name exceeds Excel's 255 UTF-16 code-unit limit.
    DefinedNameTooLong {
        /// Length of the rejected name in UTF-16 code units.
        utf16_len: usize,
    },
    /// A defined name contains a control character.
    DefinedNameControlCharacter {
        /// Control character found in the defined name.
        character: char,
    },
    /// A sheet-scoped defined name references no workbook sheet.
    DefinedNameUnknownSheet {
        /// Missing sheet identifier referenced by the scope.
        sheet_id: u32,
    },
    /// Two defined names compare equal in the same scope.
    DuplicateDefinedName {
        /// Repeated defined name as supplied by the caller.
        name: String,
    },
    /// A numeric cell contains NaN or infinity.
    NonFiniteNumber,
    /// Formula text is empty or only whitespace.
    FormulaEmpty,
    /// Stored XLSX formula text incorrectly includes `=`.
    XlsxFormulaHasLeadingEquals,
    /// User-entered formula text is missing `=`.
    UserFormulaMissingLeadingEquals,
    /// A source identifier is empty.
    SourceIdEmpty,
    /// A diagnostic code does not follow the stable code grammar.
    DiagnosticCodeInvalid,
    /// A provenance provider name is empty.
    ProviderNameEmpty,
    /// A provenance provider version is empty.
    ProviderVersionEmpty,
    /// A diagnostic message is empty.
    DiagnosticMessageEmpty,
    /// A draft operation references no workbook sheet.
    UnknownSheetId {
        /// Missing sheet identifier.
        value: u32,
    },
    /// A draft operation requires an existing sparse cell.
    CellNotFound {
        /// Sheet containing the missing address.
        sheet_id: u32,
        /// One-based row of the missing cell.
        row: u32,
        /// One-based column of the missing cell.
        column: u32,
    },
    /// No larger nonzero sheet identifier can be allocated.
    SheetIdExhausted,
    /// A visibility edit would leave the workbook without a visible sheet.
    LastVisibleSheet,
    /// A draft cannot increment its monotonic semantic revision.
    SemanticRevisionExhausted,
    /// A draft cannot increment its monotonic presentation revision.
    PresentationRevisionExhausted,
    /// A phonetic range is empty or reversed.
    PhoneticRangeEmpty {
        /// Rejected zero-based UTF-16 start offset.
        start: u32,
        /// Rejected exclusive zero-based UTF-16 end offset.
        end: u32,
    },
    /// A phonetic range exceeds its base text.
    PhoneticRangeOutOfBounds {
        /// Rejected exclusive zero-based UTF-16 end offset.
        end: u32,
        /// UTF-16 code-unit length of the base text.
        base_utf16_len: u32,
    },
    /// A phonetic range boundary falls between a UTF-16 surrogate pair.
    PhoneticRangeSplitsSurrogate {
        /// Rejected zero-based UTF-16 offset.
        offset: u32,
    },
    /// Authoring runs are not strictly ordered and non-overlapping.
    PhoneticRunsOutOfOrder,
    /// A phonetic run contains no text.
    PhoneticTextEmpty,
    /// Phonetic text contains a character forbidden by XML 1.0.
    PhoneticTextInvalidCharacter {
        /// Rejected character.
        character: char,
    },
    /// A caller attempted to attach phonetics to a non-text cell.
    PhoneticsRequireTextCell {
        /// Sheet containing the rejected cell.
        sheet_id: u32,
        /// One-based row of the rejected cell.
        row: u32,
        /// One-based column of the rejected cell.
        column: u32,
    },
    /// Phonetic authoring referenced a font record outside the initial writer contract.
    PhoneticFontIdUnsupported {
        /// Rejected zero-based font record identifier.
        value: u32,
    },
    /// A normal value edit would silently discard an existing annotation.
    AnnotatedTextReplacementRequired {
        /// Sheet containing the annotated cell.
        sheet_id: u32,
        /// One-based row of the annotated cell.
        row: u32,
        /// One-based column of the annotated cell.
        column: u32,
    },
    /// A cell edit targets a legacy array formula range away from its anchor.
    ArrayFormulaPartEdit {
        /// Sheet containing the array formula.
        sheet_id: u32,
        /// One-based row of the edited cell.
        row: u32,
        /// One-based column of the edited cell.
        column: u32,
    },
    /// A frozen row count cannot be represented within Excel worksheet bounds.
    FrozenRowsOutOfRange {
        /// Rejected frozen row count.
        value: u32,
    },
    /// A frozen column count cannot be represented within Excel worksheet bounds.
    FrozenColumnsOutOfRange {
        /// Rejected frozen column count.
        value: u32,
    },
    /// A font name was empty, longer than 31 UTF-16 code units, or held a control character.
    FontNameInvalid,
    /// A cell format, column width, or row height value was outside its allowed range.
    FormatValueOutOfRange {
        /// Property that rejected the value, such as `font_size` or `column_width`.
        property: &'static str,
        /// Rejected value as text.
        value: String,
    },
    /// A built-in number format used a custom-format identifier.
    BuiltInNumberFormatId {
        /// Rejected number-format identifier.
        value: u32,
    },
    /// A custom number format used a reserved built-in identifier.
    CustomNumberFormatId {
        /// Rejected number-format identifier.
        value: u32,
    },
    /// A custom number format code is empty.
    NumberFormatCodeEmpty,
    /// An OOXML table identifier is zero.
    TableIdZero,
    /// An OOXML table column identifier is zero.
    TableColumnIdZero,
    /// A table name is empty.
    TableNameEmpty,
    /// A table name is longer than Excel's 255 UTF-16 code-unit limit.
    TableNameTooLong {
        /// Length of the rejected name in UTF-16 code units.
        utf16_len: usize,
    },
    /// A table name contains whitespace or a control character.
    TableNameInvalidCharacter {
        /// Forbidden character found in the table name.
        character: char,
    },
    /// A table name is parsed by Excel as an A1 or R1C1 reference.
    TableNameReferenceConflict,
    /// Two tables anywhere in the workbook use display names that compare equal without case.
    DuplicateTableDisplayName {
        /// Repeated table display name as supplied by the caller.
        name: String,
    },
    /// Two tables in the workbook use the same non-zero identifier.
    DuplicateTableId {
        /// Repeated table identifier.
        id: u32,
    },
    /// Two tables on one worksheet use programmatic names that compare equal without case.
    DuplicateTableProgrammaticName {
        /// Repeated programmatic name as supplied by the caller.
        name: String,
    },
    /// A table display name compares equal to a workbook defined name.
    TableDisplayNameConflictsWithDefinedName {
        /// Conflicting table display name as supplied by the caller.
        name: String,
    },
    /// A table declares no columns.
    TableColumnsEmpty,
    /// A table's declared column count disagrees with its range width.
    TableColumnCountMismatch {
        /// Number of declared columns.
        columns: usize,
        /// Width of the table range in columns.
        width: u32,
    },
    /// A table column name is empty.
    TableColumnNameEmpty,
    /// A table header cell edit is not a text column name.
    TableHeaderRequiresText {
        /// Table whose header the edit targets.
        table_id: u32,
        /// One-based row of the header cell.
        row: u32,
        /// One-based column of the header cell.
        column: u32,
    },
    /// A table column name is longer than Excel's 255 UTF-16 code-unit limit.
    TableColumnNameTooLong {
        /// Length of the rejected name in UTF-16 code units.
        utf16_len: usize,
    },
    /// A table column name contains a character forbidden by XML 1.0.
    TableColumnNameInvalidCharacter {
        /// Forbidden character found in the table column name.
        character: char,
    },
    /// A table-column authoring name begins or ends with an ASCII space.
    TableColumnNameSpaceBoundary,
    /// Two columns in one table use names that compare equal without case.
    DuplicateTableColumnName {
        /// Repeated column name as supplied by the caller.
        name: String,
    },
    /// Two columns in one table use the same identifier.
    DuplicateTableColumnId {
        /// Repeated column identifier.
        id: u32,
    },
    /// Two tables on one worksheet have overlapping ranges.
    OverlappingTables {
        /// Worksheet containing both tables.
        sheet_id: u32,
        /// First table in deterministic range order.
        first_table_id: u32,
        /// Overlapping table in deterministic range order.
        second_table_id: u32,
    },
    /// A table's header and totals rows do not fit inside its range.
    TableRowCountsExceedRange {
        /// Declared header row count.
        header_row_count: u32,
        /// Declared totals row count.
        totals_row_count: u32,
        /// Height of the table range in rows.
        height: u32,
    },
    /// A table column's totals label, function, and formula metadata are inconsistent.
    InvalidTableTotalsMetadata,
    /// A draft operation references no table with the supplied stable ID.
    UnknownTableId {
        /// Missing table identifier.
        value: u32,
    },
    /// A draft operation references no column with the supplied stable ID.
    UnknownTableColumnId {
        /// Table containing the missing column.
        table_id: u32,
        /// Missing column identifier.
        column_id: u32,
    },
    /// A table resize declares a first data row below its last data row.
    TableDataRowsReversed {
        /// Rejected first data row.
        first_data_row: u32,
        /// Rejected last data row.
        last_data_row: u32,
    },
    /// A table resize cannot place declared header rows above its first data row.
    TableResizeHeaderUnderflow {
        /// Target table.
        table_id: u32,
        /// Rejected first data row.
        first_data_row: u32,
        /// Declared header row count.
        header_row_count: u32,
    },
    /// Table materialization would overwrite non-equivalent worksheet content.
    TableMaterializationCollision {
        /// Target table.
        table_id: u32,
        /// Worksheet containing the collision.
        sheet_id: u32,
        /// One-based row of the collision.
        row: u32,
        /// One-based column of the collision.
        column: u32,
    },
    /// Table metadata cannot be preserved safely by the requested authoring operation.
    UnsupportedTableAuthoringMetadata {
        /// Target table.
        table_id: u32,
    },
    /// A table widening adds a column whose totals-row cell is not empty.
    TableTotalsCellOccupied {
        /// Target table.
        table_id: u32,
        /// One-based row of the totals cell.
        row: u32,
        /// One-based column of the totals cell.
        column: u32,
    },
    /// A draft operation targets a sheet that declares no sheet-level auto-filter.
    SheetAutoFilterNotFound {
        /// Target sheet.
        sheet_id: u32,
    },
    /// A sheet-level auto-filter and a table on one worksheet would overlap.
    SheetAutoFilterOverlapsTable {
        /// Worksheet containing both ranges.
        sheet_id: u32,
        /// Overlapping table.
        table_id: u32,
    },
    /// A column widening changes the row span or does not contain the current range.
    ColumnWideningRangeInvalid,
    /// Widened columns overlap a merged range, legacy array formula, or declared spill range.
    ColumnWideningOverlap {
        /// Worksheet containing the overlap.
        sheet_id: u32,
        /// One-based top row of the overlapped range.
        row: u32,
        /// One-based left column of the overlapped range.
        column: u32,
    },
    /// A formula related to a rename could not be parsed for typed rewriting.
    FormulaRewriteParseFailed {
        /// Stable parser error code.
        parse_code: String,
        /// Start byte of the parser error.
        start: usize,
        /// End byte of the parser error.
        end: usize,
        /// Stable workbook owner context for the rejected formula, when available.
        owner: Option<String>,
    },
    /// A table range overlaps a merged range or legacy array formula.
    TableRangeOverlap {
        /// Sheet holding the overlapped range.
        sheet_id: u32,
        /// One-based top row of the overlapped range.
        row: u32,
        /// One-based left column of the overlapped range.
        column: u32,
    },
    /// A table range has no row below its header, or a new range moves the header row or keeps none of the table's columns.
    TableRangeInvalid,
    /// A data validation rule applies to no range, or to more ranges than Excel keeps.
    DataValidationRangesInvalid {
        /// Target sheet.
        sheet_id: u32,
        /// Number of ranges supplied.
        count: usize,
    },
    /// A data validation rule lacks a formula its type and operator need.
    DataValidationFormulaMissing {
        /// Target sheet.
        sheet_id: u32,
        /// The missing formula, 1 or 2.
        slot: u8,
    },
    /// A data validation formula cannot be parsed.
    DataValidationFormulaInvalid {
        /// Target sheet.
        sheet_id: u32,
        /// The rejected formula, 1 or 2.
        slot: u8,
    },
    /// A data validation title or message is longer than Excel keeps.
    DataValidationTextTooLong {
        /// Target sheet.
        sheet_id: u32,
        /// OOXML attribute holding the text.
        attribute: &'static str,
        /// Excel's limit in UTF-16 code units.
        limit: usize,
    },
    /// A data validation formula, title, or message holds a character XML 1.0 cannot carry.
    DataValidationTextInvalid {
        /// Target sheet.
        sheet_id: u32,
        /// OOXML attribute or element holding the text.
        attribute: &'static str,
    },
    /// A data validation edit names a rule index past the sheet's rules.
    DataValidationIndexOutOfRange {
        /// Target sheet.
        sheet_id: u32,
        /// Rejected rule index.
        index: usize,
    },
    /// A data validation edit would change the cells of a rule the reader could not model.
    DataValidationOverlapsUnmodeledRule {
        /// Target sheet.
        sheet_id: u32,
    },
    /// A defined-name rename would let a name in the other scope take over references.
    DefinedNameRenameShadowed {
        /// Rejected new name.
        name: String,
    },
    /// A defined-name edit names no defined name in the supplied scope.
    UnknownDefinedName {
        /// Missing defined name.
        name: String,
    },
    /// A defined-name edit gives a name a formula would read as something else.
    DefinedNameSyntaxInvalid {
        /// Rejected name.
        name: String,
    },
    /// A sheet move or copy names a tab position past the end of the tab order.
    SheetPositionOutOfRange {
        /// Rejected zero-based tab position.
        position: usize,
        /// Number of positions the tab order offers.
        tab_count: usize,
    },
    /// A row or column insertion inserts nothing.
    StructuralEditEmpty,
    /// An insertion would shift nonblank cells off the sheet.
    ContentShiftedOffSheet {
        /// Edited sheet.
        sheet_id: u32,
    },
    /// A structural edit would move or overwrite part of a merged range.
    MergedRangeSplit {
        /// Sheet containing the merged range.
        sheet_id: u32,
        /// One-based top row of the merged range.
        row: u32,
        /// One-based left column of the merged range.
        column: u32,
    },
    /// A structural edit would delete, move, or overwrite a table's header row.
    TableHeaderShift {
        /// Affected table.
        table_id: u32,
    },
    /// A deletion would remove every data row of a table, of which Excel keeps one.
    TableDataRowsDeleted {
        /// Affected table.
        table_id: u32,
    },
    /// A structural edit would delete, move, or overwrite part of a table or its totals row.
    TableSplit {
        /// Affected table.
        table_id: u32,
    },
    /// A copy destination does not repeat the source range a whole number of times.
    CopyDestinationShape,
    /// A copy would copy a formula with a spill reference, a legacy array formula, or a data-table
    /// formula.
    CopyUnsupportedFormula {
        /// Source sheet.
        sheet_id: u32,
        /// One-based row of the source cell.
        row: u32,
        /// One-based column of the source cell.
        column: u32,
    },
    /// An imported sheet holds content the target workbook cannot hold as Excel would: a
    /// reference to another sheet or workbook, a name that conflicts or reads another sheet, a
    /// different date system, or content the model does not write, such as data validations,
    /// comments, conditional formats, or drawings.
    SheetImportUnsupported {
        /// The content, as `comments` or `a reference to sheet 'Other'`.
        content: String,
    },
    /// A merged range would overlap another merged range, a table, an array formula, or a spill
    /// range.
    MergedRangeOverlap {
        /// Sheet of the merge.
        sheet_id: u32,
        /// One-based top row of the range the merge would overlap.
        row: u32,
        /// One-based left column of the range the merge would overlap.
        column: u32,
    },
    /// A hyperlink target, location, display text, or tooltip is empty or holds a character
    /// XML 1.0 cannot carry.
    HyperlinkTextInvalid {
        /// The OOXML attribute holding the text: `target`, `location`, `display`, or `tooltip`.
        attribute: &'static str,
    },
    /// A hyperlink target, location, display text, or tooltip is longer than Excel keeps.
    HyperlinkTextTooLong {
        /// The OOXML attribute holding the text: `target`, `location`, `display`, or `tooltip`.
        attribute: &'static str,
        /// Excel's limit in UTF-16 code units.
        limit: usize,
    },
    /// A hyperlink edit would leave a sheet with more hyperlinks than Excel keeps.
    HyperlinkCountExceeded {
        /// Target sheet.
        sheet_id: u32,
        /// Excel's limit of hyperlinks on one worksheet.
        limit: usize,
    },
    /// A note's text or author holds a character XML 1.0 cannot carry, or its author is empty.
    CommentTextInvalid {
        /// The invalid part: `text` or `author`.
        attribute: &'static str,
    },
    /// A note edit names a cell holding a threaded comment.
    CommentThreaded {
        /// Sheet of the cell.
        sheet_id: u32,
        /// One-based row of the cell.
        row: u32,
        /// One-based column of the cell.
        column: u32,
    },
}

impl ValidationError {
    /// Returns the stable machine-readable code for this validation failure.
    pub const fn code(&self) -> ValidationErrorCode {
        match self {
            Self::RowOutOfRange { .. } => ValidationErrorCode::RowOutOfRange,
            Self::ColumnOutOfRange { .. } => ValidationErrorCode::ColumnOutOfRange,
            Self::CellAddressInvalid => ValidationErrorCode::CellAddressInvalid,
            Self::RangeStartAfterEnd => ValidationErrorCode::RangeStartAfterEnd,
            Self::SheetIdZero => ValidationErrorCode::SheetIdZero,
            Self::SheetNameEmpty => ValidationErrorCode::SheetNameEmpty,
            Self::SheetNameTooLong { .. } => ValidationErrorCode::SheetNameTooLong,
            Self::SheetNameInvalidCharacter { .. } => {
                ValidationErrorCode::SheetNameInvalidCharacter
            }
            Self::SheetNameApostropheBoundary => ValidationErrorCode::SheetNameApostropheBoundary,
            Self::DuplicateSheetId { .. } => ValidationErrorCode::DuplicateSheetId,
            Self::DuplicateSheetName { .. } => ValidationErrorCode::DuplicateSheetName,
            Self::DuplicateCell { .. } => ValidationErrorCode::DuplicateCell,
            Self::DefinedNameEmpty => ValidationErrorCode::DefinedNameEmpty,
            Self::DefinedNameTooLong { .. } => ValidationErrorCode::DefinedNameTooLong,
            Self::DefinedNameControlCharacter { .. } => {
                ValidationErrorCode::DefinedNameControlCharacter
            }
            Self::DefinedNameUnknownSheet { .. } => ValidationErrorCode::DefinedNameUnknownSheet,
            Self::DuplicateDefinedName { .. } => ValidationErrorCode::DuplicateDefinedName,
            Self::NonFiniteNumber => ValidationErrorCode::NonFiniteNumber,
            Self::FormulaEmpty => ValidationErrorCode::FormulaEmpty,
            Self::XlsxFormulaHasLeadingEquals => ValidationErrorCode::XlsxFormulaHasLeadingEquals,
            Self::UserFormulaMissingLeadingEquals => {
                ValidationErrorCode::UserFormulaMissingLeadingEquals
            }
            Self::SourceIdEmpty => ValidationErrorCode::SourceIdEmpty,
            Self::DiagnosticCodeInvalid => ValidationErrorCode::DiagnosticCodeInvalid,
            Self::ProviderNameEmpty => ValidationErrorCode::ProviderNameEmpty,
            Self::ProviderVersionEmpty => ValidationErrorCode::ProviderVersionEmpty,
            Self::DiagnosticMessageEmpty => ValidationErrorCode::DiagnosticMessageEmpty,
            Self::UnknownSheetId { .. } => ValidationErrorCode::UnknownSheetId,
            Self::CellNotFound { .. } => ValidationErrorCode::CellNotFound,
            Self::SheetIdExhausted => ValidationErrorCode::SheetIdExhausted,
            Self::LastVisibleSheet => ValidationErrorCode::LastVisibleSheet,
            Self::SemanticRevisionExhausted => ValidationErrorCode::SemanticRevisionExhausted,
            Self::PresentationRevisionExhausted => {
                ValidationErrorCode::PresentationRevisionExhausted
            }
            Self::PhoneticRangeEmpty { .. } => ValidationErrorCode::PhoneticRangeEmpty,
            Self::PhoneticRangeOutOfBounds { .. } => ValidationErrorCode::PhoneticRangeOutOfBounds,
            Self::PhoneticRangeSplitsSurrogate { .. } => {
                ValidationErrorCode::PhoneticRangeSplitsSurrogate
            }
            Self::PhoneticRunsOutOfOrder => ValidationErrorCode::PhoneticRunsOutOfOrder,
            Self::PhoneticTextEmpty => ValidationErrorCode::PhoneticTextEmpty,
            Self::PhoneticTextInvalidCharacter { .. } => {
                ValidationErrorCode::PhoneticTextInvalidCharacter
            }
            Self::PhoneticsRequireTextCell { .. } => ValidationErrorCode::PhoneticsRequireTextCell,
            Self::PhoneticFontIdUnsupported { .. } => {
                ValidationErrorCode::PhoneticFontIdUnsupported
            }
            Self::AnnotatedTextReplacementRequired { .. } => {
                ValidationErrorCode::AnnotatedTextReplacementRequired
            }
            Self::ArrayFormulaPartEdit { .. } => ValidationErrorCode::ArrayFormulaPartEdit,
            Self::FrozenRowsOutOfRange { .. } => ValidationErrorCode::FrozenRowsOutOfRange,
            Self::FrozenColumnsOutOfRange { .. } => ValidationErrorCode::FrozenColumnsOutOfRange,
            Self::FontNameInvalid => ValidationErrorCode::FontNameInvalid,
            Self::FormatValueOutOfRange { .. } => ValidationErrorCode::FormatValueOutOfRange,
            Self::BuiltInNumberFormatId { .. } => ValidationErrorCode::BuiltInNumberFormatId,
            Self::CustomNumberFormatId { .. } => ValidationErrorCode::CustomNumberFormatId,
            Self::NumberFormatCodeEmpty => ValidationErrorCode::NumberFormatCodeEmpty,
            Self::TableIdZero => ValidationErrorCode::TableIdZero,
            Self::TableColumnIdZero => ValidationErrorCode::TableColumnIdZero,
            Self::TableNameEmpty => ValidationErrorCode::TableNameEmpty,
            Self::TableNameTooLong { .. } => ValidationErrorCode::TableNameTooLong,
            Self::TableNameInvalidCharacter { .. } => {
                ValidationErrorCode::TableNameInvalidCharacter
            }
            Self::TableNameReferenceConflict => ValidationErrorCode::TableNameReferenceConflict,
            Self::DuplicateTableDisplayName { .. } => {
                ValidationErrorCode::DuplicateTableDisplayName
            }
            Self::DuplicateTableId { .. } => ValidationErrorCode::DuplicateTableId,
            Self::DuplicateTableProgrammaticName { .. } => {
                ValidationErrorCode::DuplicateTableProgrammaticName
            }
            Self::TableDisplayNameConflictsWithDefinedName { .. } => {
                ValidationErrorCode::TableDisplayNameConflictsWithDefinedName
            }
            Self::TableColumnsEmpty => ValidationErrorCode::TableColumnsEmpty,
            Self::TableColumnCountMismatch { .. } => ValidationErrorCode::TableColumnCountMismatch,
            Self::TableColumnNameEmpty => ValidationErrorCode::TableColumnNameEmpty,
            Self::TableHeaderRequiresText { .. } => ValidationErrorCode::TableHeaderRequiresText,
            Self::TableColumnNameTooLong { .. } => ValidationErrorCode::TableColumnNameTooLong,
            Self::TableColumnNameInvalidCharacter { .. } => {
                ValidationErrorCode::TableColumnNameInvalidCharacter
            }
            Self::TableColumnNameSpaceBoundary => ValidationErrorCode::TableColumnNameSpaceBoundary,
            Self::DuplicateTableColumnName { .. } => ValidationErrorCode::DuplicateTableColumnName,
            Self::DuplicateTableColumnId { .. } => ValidationErrorCode::DuplicateTableColumnId,
            Self::OverlappingTables { .. } => ValidationErrorCode::OverlappingTables,
            Self::TableRowCountsExceedRange { .. } => {
                ValidationErrorCode::TableRowCountsExceedRange
            }
            Self::InvalidTableTotalsMetadata => ValidationErrorCode::InvalidTableTotalsMetadata,
            Self::UnknownTableId { .. } => ValidationErrorCode::UnknownTableId,
            Self::UnknownTableColumnId { .. } => ValidationErrorCode::UnknownTableColumnId,
            Self::TableDataRowsReversed { .. } => ValidationErrorCode::TableDataRowsReversed,
            Self::TableResizeHeaderUnderflow { .. } => {
                ValidationErrorCode::TableResizeHeaderUnderflow
            }
            Self::TableMaterializationCollision { .. } => {
                ValidationErrorCode::TableMaterializationCollision
            }
            Self::UnsupportedTableAuthoringMetadata { .. } => {
                ValidationErrorCode::UnsupportedTableAuthoringMetadata
            }
            Self::TableTotalsCellOccupied { .. } => ValidationErrorCode::TableTotalsCellOccupied,
            Self::SheetAutoFilterNotFound { .. } => ValidationErrorCode::SheetAutoFilterNotFound,
            Self::SheetAutoFilterOverlapsTable { .. } => {
                ValidationErrorCode::SheetAutoFilterOverlapsTable
            }
            Self::ColumnWideningRangeInvalid => ValidationErrorCode::ColumnWideningRangeInvalid,
            Self::ColumnWideningOverlap { .. } => ValidationErrorCode::ColumnWideningOverlap,
            Self::FormulaRewriteParseFailed { .. } => {
                ValidationErrorCode::FormulaRewriteParseFailed
            }
            Self::TableRangeOverlap { .. } => ValidationErrorCode::TableRangeOverlap,
            Self::TableRangeInvalid => ValidationErrorCode::TableRangeInvalid,
            Self::DataValidationRangesInvalid { .. } => {
                ValidationErrorCode::DataValidationRangesInvalid
            }
            Self::DataValidationFormulaMissing { .. } => {
                ValidationErrorCode::DataValidationFormulaMissing
            }
            Self::DataValidationFormulaInvalid { .. } => {
                ValidationErrorCode::DataValidationFormulaInvalid
            }
            Self::DataValidationTextTooLong { .. } => {
                ValidationErrorCode::DataValidationTextTooLong
            }
            Self::DataValidationTextInvalid { .. } => {
                ValidationErrorCode::DataValidationTextInvalid
            }
            Self::DataValidationIndexOutOfRange { .. } => {
                ValidationErrorCode::DataValidationIndexOutOfRange
            }
            Self::DataValidationOverlapsUnmodeledRule { .. } => {
                ValidationErrorCode::DataValidationOverlapsUnmodeledRule
            }
            Self::DefinedNameRenameShadowed { .. } => {
                ValidationErrorCode::DefinedNameRenameShadowed
            }
            Self::UnknownDefinedName { .. } => ValidationErrorCode::UnknownDefinedName,
            Self::DefinedNameSyntaxInvalid { .. } => ValidationErrorCode::DefinedNameSyntaxInvalid,
            Self::SheetPositionOutOfRange { .. } => ValidationErrorCode::SheetPositionOutOfRange,
            Self::StructuralEditEmpty => ValidationErrorCode::StructuralEditEmpty,
            Self::ContentShiftedOffSheet { .. } => ValidationErrorCode::ContentShiftedOffSheet,
            Self::MergedRangeSplit { .. } => ValidationErrorCode::MergedRangeSplit,
            Self::TableHeaderShift { .. } => ValidationErrorCode::TableHeaderShift,
            Self::TableDataRowsDeleted { .. } => ValidationErrorCode::TableDataRowsDeleted,
            Self::TableSplit { .. } => ValidationErrorCode::TableSplit,
            Self::CopyDestinationShape => ValidationErrorCode::CopyDestinationShape,
            Self::CopyUnsupportedFormula { .. } => ValidationErrorCode::CopyUnsupportedFormula,
            Self::SheetImportUnsupported { .. } => ValidationErrorCode::SheetImportUnsupported,
            Self::MergedRangeOverlap { .. } => ValidationErrorCode::MergedRangeOverlap,
            Self::HyperlinkTextInvalid { .. } => ValidationErrorCode::HyperlinkTextInvalid,
            Self::HyperlinkTextTooLong { .. } => ValidationErrorCode::HyperlinkTextTooLong,
            Self::HyperlinkCountExceeded { .. } => ValidationErrorCode::HyperlinkCountExceeded,
            Self::CommentTextInvalid { .. } => ValidationErrorCode::CommentTextInvalid,
            Self::CommentThreaded { .. } => ValidationErrorCode::CommentThreaded,
        }
    }
}

impl fmt::Display for ValidationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RowOutOfRange { value } => {
                write!(formatter, "{MESSAGE_ROW_OUT_OF_RANGE}: {value}")
            }
            Self::ColumnOutOfRange { value } => {
                write!(formatter, "{MESSAGE_COLUMN_OUT_OF_RANGE}: {value}")
            }
            Self::CellAddressInvalid => formatter.write_str(MESSAGE_CELL_ADDRESS_INVALID),
            Self::RangeStartAfterEnd => formatter.write_str(MESSAGE_RANGE_REVERSED),
            Self::SheetIdZero => formatter.write_str(MESSAGE_SHEET_ID_ZERO),
            Self::SheetNameEmpty => formatter.write_str(MESSAGE_SHEET_NAME_EMPTY),
            Self::SheetNameTooLong { utf16_len } => {
                write!(formatter, "{MESSAGE_SHEET_NAME_TOO_LONG}: {utf16_len}")
            }
            Self::SheetNameInvalidCharacter { character } => write!(
                formatter,
                "{MESSAGE_SHEET_NAME_INVALID_CHARACTER}: {character:?}"
            ),
            Self::SheetNameApostropheBoundary => {
                formatter.write_str(MESSAGE_SHEET_NAME_APOSTROPHE_BOUNDARY)
            }
            Self::DuplicateSheetId { value } => {
                write!(formatter, "{MESSAGE_DUPLICATE_SHEET_ID}: {value}")
            }
            Self::DuplicateSheetName { name } => {
                write!(formatter, "{MESSAGE_DUPLICATE_SHEET_NAME}: {name}")
            }
            Self::DuplicateCell { row, column } => {
                write!(
                    formatter,
                    "{MESSAGE_DUPLICATE_CELL}: row {row}, column {column}"
                )
            }
            Self::DefinedNameEmpty => formatter.write_str(MESSAGE_DEFINED_NAME_EMPTY),
            Self::DefinedNameTooLong { utf16_len } => {
                write!(formatter, "{MESSAGE_DEFINED_NAME_TOO_LONG}: {utf16_len}")
            }
            Self::DefinedNameControlCharacter { character } => {
                write!(formatter, "{MESSAGE_DEFINED_NAME_CONTROL}: {character:?}")
            }
            Self::DefinedNameUnknownSheet { sheet_id } => {
                write!(
                    formatter,
                    "{MESSAGE_DEFINED_NAME_UNKNOWN_SHEET}: {sheet_id}"
                )
            }
            Self::DuplicateDefinedName { name } => {
                write!(formatter, "{MESSAGE_DUPLICATE_DEFINED_NAME}: {name}")
            }
            Self::NonFiniteNumber => formatter.write_str(MESSAGE_NON_FINITE_NUMBER),
            Self::FormulaEmpty => formatter.write_str(MESSAGE_FORMULA_EMPTY),
            Self::XlsxFormulaHasLeadingEquals => formatter.write_str(MESSAGE_XLSX_FORMULA_EQUALS),
            Self::UserFormulaMissingLeadingEquals => {
                formatter.write_str(MESSAGE_USER_FORMULA_EQUALS)
            }
            Self::SourceIdEmpty => formatter.write_str(MESSAGE_SOURCE_ID_EMPTY),
            Self::DiagnosticCodeInvalid => formatter.write_str(MESSAGE_DIAGNOSTIC_CODE_INVALID),
            Self::ProviderNameEmpty => formatter.write_str(MESSAGE_PROVIDER_NAME_EMPTY),
            Self::ProviderVersionEmpty => formatter.write_str(MESSAGE_PROVIDER_VERSION_EMPTY),
            Self::DiagnosticMessageEmpty => formatter.write_str(MESSAGE_DIAGNOSTIC_MESSAGE_EMPTY),
            Self::UnknownSheetId { value } => {
                write!(formatter, "{MESSAGE_UNKNOWN_SHEET_ID}: {value}")
            }
            Self::CellNotFound {
                sheet_id,
                row,
                column,
            } => write!(
                formatter,
                "{MESSAGE_CELL_NOT_FOUND}: sheet {sheet_id}, row {row}, column {column}"
            ),
            Self::SheetIdExhausted => formatter.write_str(MESSAGE_SHEET_ID_EXHAUSTED),
            Self::LastVisibleSheet => formatter.write_str(MESSAGE_LAST_VISIBLE_SHEET),
            Self::SemanticRevisionExhausted => {
                formatter.write_str(MESSAGE_SEMANTIC_REVISION_EXHAUSTED)
            }
            Self::PresentationRevisionExhausted => {
                formatter.write_str(MESSAGE_PRESENTATION_REVISION_EXHAUSTED)
            }
            Self::PhoneticRangeEmpty { start, end } => {
                write!(formatter, "{MESSAGE_PHONETIC_RANGE_EMPTY}: {start}..{end}")
            }
            Self::PhoneticRangeOutOfBounds {
                end,
                base_utf16_len,
            } => write!(
                formatter,
                "{MESSAGE_PHONETIC_RANGE_OUT_OF_BOUNDS}: {end} > {base_utf16_len}"
            ),
            Self::PhoneticRangeSplitsSurrogate { offset } => {
                write!(
                    formatter,
                    "{MESSAGE_PHONETIC_RANGE_SPLITS_SURROGATE}: {offset}"
                )
            }
            Self::PhoneticRunsOutOfOrder => formatter.write_str(MESSAGE_PHONETIC_RUNS_OUT_OF_ORDER),
            Self::PhoneticTextEmpty => formatter.write_str(MESSAGE_PHONETIC_TEXT_EMPTY),
            Self::PhoneticTextInvalidCharacter { character } => write!(
                formatter,
                "{MESSAGE_PHONETIC_TEXT_INVALID_CHARACTER}: {character:?}"
            ),
            Self::PhoneticsRequireTextCell {
                sheet_id,
                row,
                column,
            } => write!(
                formatter,
                "{MESSAGE_PHONETICS_REQUIRE_TEXT_CELL}: sheet {sheet_id}, row {row}, column {column}"
            ),
            Self::PhoneticFontIdUnsupported { value } => {
                write!(formatter, "{MESSAGE_PHONETIC_FONT_ID_UNSUPPORTED}: {value}")
            }
            Self::AnnotatedTextReplacementRequired {
                sheet_id,
                row,
                column,
            } => write!(
                formatter,
                "{MESSAGE_ANNOTATED_TEXT_REPLACEMENT_REQUIRED}: sheet {sheet_id}, row {row}, column {column}"
            ),
            Self::ArrayFormulaPartEdit {
                sheet_id,
                row,
                column,
            } => write!(
                formatter,
                "{MESSAGE_ARRAY_FORMULA_PART_EDIT}: sheet {sheet_id}, row {row}, column {column}"
            ),
            Self::FrozenRowsOutOfRange { value } => {
                write!(formatter, "{MESSAGE_FROZEN_ROWS_OUT_OF_RANGE}: {value}")
            }
            Self::FrozenColumnsOutOfRange { value } => {
                write!(formatter, "{MESSAGE_FROZEN_COLUMNS_OUT_OF_RANGE}: {value}")
            }
            Self::FontNameInvalid => formatter.write_str(MESSAGE_FONT_NAME_INVALID),
            Self::FormatValueOutOfRange { property, value } => write!(
                formatter,
                "{MESSAGE_FORMAT_VALUE_OUT_OF_RANGE}: {property} {value}"
            ),
            Self::BuiltInNumberFormatId { value } => {
                write!(formatter, "{MESSAGE_NUMBER_FORMAT_BUILTIN_ID}: {value}")
            }
            Self::CustomNumberFormatId { value } => {
                write!(formatter, "{MESSAGE_NUMBER_FORMAT_CUSTOM_ID}: {value}")
            }
            Self::NumberFormatCodeEmpty => formatter.write_str(MESSAGE_NUMBER_FORMAT_CODE_EMPTY),
            Self::TableIdZero => formatter.write_str(MESSAGE_TABLE_ID_ZERO),
            Self::TableColumnIdZero => formatter.write_str(MESSAGE_TABLE_COLUMN_ID_ZERO),
            Self::TableNameEmpty => formatter.write_str(MESSAGE_TABLE_NAME_EMPTY),
            Self::TableNameTooLong { utf16_len } => {
                write!(formatter, "{MESSAGE_TABLE_NAME_TOO_LONG}: {utf16_len}")
            }
            Self::TableNameInvalidCharacter { character } => write!(
                formatter,
                "{MESSAGE_TABLE_NAME_INVALID_CHARACTER}: {character:?}"
            ),
            Self::TableNameReferenceConflict => {
                formatter.write_str(MESSAGE_TABLE_NAME_REFERENCE_CONFLICT)
            }
            Self::DuplicateTableDisplayName { name } => {
                write!(formatter, "{MESSAGE_DUPLICATE_TABLE_DISPLAY_NAME}: {name}")
            }
            Self::DuplicateTableId { id } => {
                write!(formatter, "{MESSAGE_DUPLICATE_TABLE_ID}: {id}")
            }
            Self::DuplicateTableProgrammaticName { name } => {
                write!(
                    formatter,
                    "{MESSAGE_DUPLICATE_TABLE_PROGRAMMATIC_NAME}: {name}"
                )
            }
            Self::TableDisplayNameConflictsWithDefinedName { name } => {
                write!(
                    formatter,
                    "{MESSAGE_TABLE_DISPLAY_NAME_CONFLICTS_WITH_DEFINED_NAME}: {name}"
                )
            }
            Self::TableColumnsEmpty => formatter.write_str(MESSAGE_TABLE_COLUMNS_EMPTY),
            Self::TableColumnCountMismatch { columns, width } => write!(
                formatter,
                "{MESSAGE_TABLE_COLUMN_COUNT_MISMATCH}: {columns} columns, width {width}"
            ),
            Self::TableColumnNameEmpty => formatter.write_str(MESSAGE_TABLE_COLUMN_NAME_EMPTY),
            Self::TableHeaderRequiresText {
                table_id,
                row,
                column,
            } => write!(
                formatter,
                "{MESSAGE_TABLE_HEADER_REQUIRES_TEXT}: table {table_id}, row {row}, column {column}"
            ),
            Self::TableColumnNameTooLong { utf16_len } => {
                write!(
                    formatter,
                    "{MESSAGE_TABLE_COLUMN_NAME_TOO_LONG}: {utf16_len}"
                )
            }
            Self::TableColumnNameInvalidCharacter { character } => write!(
                formatter,
                "{MESSAGE_TABLE_COLUMN_NAME_INVALID_CHARACTER}: {character:?}"
            ),
            Self::TableColumnNameSpaceBoundary => {
                formatter.write_str(MESSAGE_TABLE_COLUMN_NAME_SPACE_BOUNDARY)
            }
            Self::DuplicateTableColumnName { name } => {
                write!(formatter, "{MESSAGE_DUPLICATE_TABLE_COLUMN_NAME}: {name}")
            }
            Self::DuplicateTableColumnId { id } => {
                write!(formatter, "{MESSAGE_DUPLICATE_TABLE_COLUMN_ID}: {id}")
            }
            Self::OverlappingTables {
                sheet_id,
                first_table_id,
                second_table_id,
            } => write!(
                formatter,
                "{MESSAGE_OVERLAPPING_TABLES}: sheet {sheet_id}, tables {first_table_id} and {second_table_id}"
            ),
            Self::TableRowCountsExceedRange {
                header_row_count,
                totals_row_count,
                height,
            } => write!(
                formatter,
                "{MESSAGE_TABLE_ROW_COUNTS_EXCEED_RANGE}: header {header_row_count}, totals {totals_row_count}, height {height}"
            ),
            Self::InvalidTableTotalsMetadata => {
                formatter.write_str(MESSAGE_INVALID_TABLE_TOTALS_METADATA)
            }
            Self::UnknownTableId { value } => {
                write!(formatter, "{MESSAGE_UNKNOWN_TABLE_ID}: {value}")
            }
            Self::UnknownTableColumnId {
                table_id,
                column_id,
            } => write!(
                formatter,
                "{MESSAGE_UNKNOWN_TABLE_COLUMN_ID}: table {table_id}, column {column_id}"
            ),
            Self::TableDataRowsReversed {
                first_data_row,
                last_data_row,
            } => write!(
                formatter,
                "{MESSAGE_TABLE_DATA_ROWS_REVERSED}: {first_data_row}..{last_data_row}"
            ),
            Self::TableResizeHeaderUnderflow {
                table_id,
                first_data_row,
                header_row_count,
            } => write!(
                formatter,
                "{MESSAGE_TABLE_RESIZE_HEADER_UNDERFLOW}: table {table_id}, first data row {first_data_row}, header rows {header_row_count}"
            ),
            Self::TableMaterializationCollision {
                table_id,
                sheet_id,
                row,
                column,
            } => write!(
                formatter,
                "{MESSAGE_TABLE_MATERIALIZATION_COLLISION}: table {table_id}, sheet {sheet_id}, row {row}, column {column}"
            ),
            Self::UnsupportedTableAuthoringMetadata { table_id } => write!(
                formatter,
                "{MESSAGE_UNSUPPORTED_TABLE_AUTHORING_METADATA}: table {table_id}"
            ),
            Self::TableTotalsCellOccupied {
                table_id,
                row,
                column,
            } => write!(
                formatter,
                "{MESSAGE_TABLE_TOTALS_CELL_OCCUPIED}: table {table_id}, row {row}, column {column}"
            ),
            Self::SheetAutoFilterNotFound { sheet_id } => {
                write!(
                    formatter,
                    "{MESSAGE_SHEET_AUTO_FILTER_NOT_FOUND}: {sheet_id}"
                )
            }
            Self::SheetAutoFilterOverlapsTable { sheet_id, table_id } => write!(
                formatter,
                "{MESSAGE_SHEET_AUTO_FILTER_OVERLAPS_TABLE}: sheet {sheet_id}, table {table_id}"
            ),
            Self::ColumnWideningRangeInvalid => {
                formatter.write_str(MESSAGE_COLUMN_WIDENING_RANGE_INVALID)
            }
            Self::ColumnWideningOverlap {
                sheet_id,
                row,
                column,
            } => write!(
                formatter,
                "{MESSAGE_COLUMN_WIDENING_OVERLAP}: sheet {sheet_id}, row {row}, column {column}"
            ),
            Self::FormulaRewriteParseFailed {
                parse_code,
                start,
                end,
                owner,
            } => {
                write!(
                    formatter,
                    "{MESSAGE_FORMULA_REWRITE_PARSE_FAILED}: {parse_code} at {start}..{end}"
                )?;
                if let Some(owner) = owner {
                    write!(formatter, ", owner {owner}")?;
                }
                Ok(())
            }
            Self::TableRangeOverlap {
                sheet_id,
                row,
                column,
            } => write!(
                formatter,
                "{MESSAGE_TABLE_RANGE_OVERLAP}: sheet {sheet_id}, row {row}, column {column}"
            ),
            Self::TableRangeInvalid => formatter.write_str(MESSAGE_TABLE_RANGE_INVALID),
            Self::DataValidationRangesInvalid { sheet_id, count } => write!(
                formatter,
                "{MESSAGE_DATA_VALIDATION_RANGES_INVALID}: sheet {sheet_id}, {count} ranges"
            ),
            Self::DataValidationFormulaMissing { sheet_id, slot } => write!(
                formatter,
                "{MESSAGE_DATA_VALIDATION_FORMULA_MISSING}: sheet {sheet_id}, formula{slot}"
            ),
            Self::DataValidationFormulaInvalid { sheet_id, slot } => write!(
                formatter,
                "{MESSAGE_DATA_VALIDATION_FORMULA_INVALID}: sheet {sheet_id}, formula{slot}"
            ),
            Self::DataValidationTextTooLong {
                sheet_id,
                attribute,
                limit,
            } => write!(
                formatter,
                "{MESSAGE_DATA_VALIDATION_TEXT_TOO_LONG}: sheet {sheet_id}, {attribute} over {limit}"
            ),
            Self::DataValidationTextInvalid {
                sheet_id,
                attribute,
            } => write!(
                formatter,
                "{MESSAGE_DATA_VALIDATION_TEXT_INVALID}: sheet {sheet_id}, {attribute}"
            ),
            Self::DataValidationIndexOutOfRange { sheet_id, index } => write!(
                formatter,
                "{MESSAGE_DATA_VALIDATION_INDEX_OUT_OF_RANGE}: sheet {sheet_id}, index {index}"
            ),
            Self::DataValidationOverlapsUnmodeledRule { sheet_id } => write!(
                formatter,
                "{MESSAGE_DATA_VALIDATION_OVERLAPS_UNMODELED_RULE}: sheet {sheet_id}"
            ),
            Self::DefinedNameRenameShadowed { name } => {
                write!(formatter, "{MESSAGE_DEFINED_NAME_RENAME_SHADOWED}: {name}")
            }
            Self::UnknownDefinedName { name } => {
                write!(formatter, "{MESSAGE_UNKNOWN_DEFINED_NAME}: {name}")
            }
            Self::DefinedNameSyntaxInvalid { name } => {
                write!(formatter, "{MESSAGE_DEFINED_NAME_SYNTAX_INVALID}: {name}")
            }
            Self::SheetPositionOutOfRange {
                position,
                tab_count,
            } => write!(
                formatter,
                "{MESSAGE_SHEET_POSITION_OUT_OF_RANGE}: position {position} of {tab_count}"
            ),
            Self::StructuralEditEmpty => formatter.write_str(MESSAGE_STRUCTURAL_EDIT_EMPTY),
            Self::ContentShiftedOffSheet { sheet_id } => {
                write!(
                    formatter,
                    "{MESSAGE_CONTENT_SHIFTED_OFF_SHEET}: sheet {sheet_id}"
                )
            }
            Self::MergedRangeSplit {
                sheet_id,
                row,
                column,
            } => write!(
                formatter,
                "{MESSAGE_MERGED_RANGE_SPLIT}: sheet {sheet_id}, row {row}, column {column}"
            ),
            Self::TableHeaderShift { table_id } => {
                write!(formatter, "{MESSAGE_TABLE_HEADER_SHIFT}: table {table_id}")
            }
            Self::TableDataRowsDeleted { table_id } => {
                write!(
                    formatter,
                    "{MESSAGE_TABLE_DATA_ROWS_DELETED}: table {table_id}"
                )
            }
            Self::TableSplit { table_id } => {
                write!(formatter, "{MESSAGE_TABLE_SPLIT}: table {table_id}")
            }
            Self::CopyDestinationShape => formatter.write_str(MESSAGE_COPY_DESTINATION_SHAPE),
            Self::CopyUnsupportedFormula {
                sheet_id,
                row,
                column,
            } => write!(
                formatter,
                "{MESSAGE_COPY_UNSUPPORTED_FORMULA}: sheet {sheet_id}, row {row}, column {column}"
            ),
            Self::SheetImportUnsupported { content } => {
                write!(formatter, "{MESSAGE_SHEET_IMPORT_UNSUPPORTED}: {content}")
            }
            Self::MergedRangeOverlap {
                sheet_id,
                row,
                column,
            } => write!(
                formatter,
                "{MESSAGE_MERGED_RANGE_OVERLAP}: sheet {sheet_id}, row {row}, column {column}"
            ),
            Self::HyperlinkTextInvalid { attribute } => {
                write!(formatter, "{MESSAGE_HYPERLINK_TEXT_INVALID}: {attribute}")
            }
            Self::HyperlinkTextTooLong { attribute, limit } => write!(
                formatter,
                "{MESSAGE_HYPERLINK_TEXT_TOO_LONG}: {attribute} over {limit}"
            ),
            Self::HyperlinkCountExceeded { sheet_id, limit } => write!(
                formatter,
                "{MESSAGE_HYPERLINK_COUNT_EXCEEDED}: sheet {sheet_id} over {limit}"
            ),
            Self::CommentTextInvalid { attribute } => {
                write!(formatter, "{MESSAGE_COMMENT_TEXT_INVALID}: {attribute}")
            }
            Self::CommentThreaded {
                sheet_id,
                row,
                column,
            } => write!(
                formatter,
                "{MESSAGE_COMMENT_THREADED}: sheet {sheet_id}, row {row}, column {column}"
            ),
        }
    }
}

impl Error for ValidationError {}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::ValidationErrorCode;

    #[test]
    fn validation_error_code_strings_are_complete_stable_and_unique() {
        let cases = [
            (
                ValidationErrorCode::RowOutOfRange,
                "validation.row_out_of_range",
            ),
            (
                ValidationErrorCode::ColumnOutOfRange,
                "validation.column_out_of_range",
            ),
            (
                ValidationErrorCode::CellAddressInvalid,
                "validation.cell_address_invalid",
            ),
            (
                ValidationErrorCode::RangeStartAfterEnd,
                "validation.range_start_after_end",
            ),
            (ValidationErrorCode::SheetIdZero, "validation.sheet_id_zero"),
            (
                ValidationErrorCode::SheetNameEmpty,
                "validation.sheet_name_empty",
            ),
            (
                ValidationErrorCode::SheetNameTooLong,
                "validation.sheet_name_too_long",
            ),
            (
                ValidationErrorCode::SheetNameInvalidCharacter,
                "validation.sheet_name_invalid_character",
            ),
            (
                ValidationErrorCode::SheetNameApostropheBoundary,
                "validation.sheet_name_apostrophe_boundary",
            ),
            (
                ValidationErrorCode::DuplicateSheetId,
                "validation.duplicate_sheet_id",
            ),
            (
                ValidationErrorCode::DuplicateSheetName,
                "validation.duplicate_sheet_name",
            ),
            (
                ValidationErrorCode::DuplicateCell,
                "validation.duplicate_cell",
            ),
            (
                ValidationErrorCode::DefinedNameEmpty,
                "validation.defined_name_empty",
            ),
            (
                ValidationErrorCode::DefinedNameTooLong,
                "validation.defined_name_too_long",
            ),
            (
                ValidationErrorCode::DefinedNameControlCharacter,
                "validation.defined_name_control_character",
            ),
            (
                ValidationErrorCode::DefinedNameUnknownSheet,
                "validation.defined_name_unknown_sheet",
            ),
            (
                ValidationErrorCode::DuplicateDefinedName,
                "validation.duplicate_defined_name",
            ),
            (
                ValidationErrorCode::NonFiniteNumber,
                "validation.non_finite_number",
            ),
            (
                ValidationErrorCode::FormulaEmpty,
                "validation.formula_empty",
            ),
            (
                ValidationErrorCode::XlsxFormulaHasLeadingEquals,
                "validation.xlsx_formula_has_leading_equals",
            ),
            (
                ValidationErrorCode::UserFormulaMissingLeadingEquals,
                "validation.user_formula_missing_leading_equals",
            ),
            (
                ValidationErrorCode::SourceIdEmpty,
                "validation.source_id_empty",
            ),
            (
                ValidationErrorCode::DiagnosticCodeInvalid,
                "validation.diagnostic_code_invalid",
            ),
            (
                ValidationErrorCode::ProviderNameEmpty,
                "validation.provider_name_empty",
            ),
            (
                ValidationErrorCode::ProviderVersionEmpty,
                "validation.provider_version_empty",
            ),
            (
                ValidationErrorCode::DiagnosticMessageEmpty,
                "validation.diagnostic_message_empty",
            ),
            (
                ValidationErrorCode::UnknownSheetId,
                "validation.unknown_sheet_id",
            ),
            (
                ValidationErrorCode::CellNotFound,
                "validation.cell_not_found",
            ),
            (
                ValidationErrorCode::SheetIdExhausted,
                "validation.sheet_id_exhausted",
            ),
            (
                ValidationErrorCode::LastVisibleSheet,
                "validation.last_visible_sheet",
            ),
            (
                ValidationErrorCode::SemanticRevisionExhausted,
                "validation.semantic_revision_exhausted",
            ),
            (
                ValidationErrorCode::PresentationRevisionExhausted,
                "validation.presentation_revision_exhausted",
            ),
            (
                ValidationErrorCode::PhoneticRangeEmpty,
                "validation.phonetic_range_empty",
            ),
            (
                ValidationErrorCode::PhoneticRangeOutOfBounds,
                "validation.phonetic_range_out_of_bounds",
            ),
            (
                ValidationErrorCode::PhoneticRangeSplitsSurrogate,
                "validation.phonetic_range_splits_surrogate",
            ),
            (
                ValidationErrorCode::PhoneticRunsOutOfOrder,
                "validation.phonetic_runs_out_of_order",
            ),
            (
                ValidationErrorCode::PhoneticTextEmpty,
                "validation.phonetic_text_empty",
            ),
            (
                ValidationErrorCode::PhoneticTextInvalidCharacter,
                "validation.phonetic_text_invalid_character",
            ),
            (
                ValidationErrorCode::PhoneticsRequireTextCell,
                "validation.phonetics_require_text_cell",
            ),
            (
                ValidationErrorCode::PhoneticFontIdUnsupported,
                "validation.phonetic_font_id_unsupported",
            ),
            (
                ValidationErrorCode::AnnotatedTextReplacementRequired,
                "validation.annotated_text_replacement_required",
            ),
            (
                ValidationErrorCode::ArrayFormulaPartEdit,
                "validation.array_formula_part_edit",
            ),
            (
                ValidationErrorCode::FrozenRowsOutOfRange,
                "validation.frozen_rows_out_of_range",
            ),
            (
                ValidationErrorCode::FrozenColumnsOutOfRange,
                "validation.frozen_columns_out_of_range",
            ),
            (
                ValidationErrorCode::FontNameInvalid,
                "validation.font_name_invalid",
            ),
            (
                ValidationErrorCode::FormatValueOutOfRange,
                "validation.format_value_out_of_range",
            ),
            (
                ValidationErrorCode::BuiltInNumberFormatId,
                "validation.built_in_number_format_id",
            ),
            (
                ValidationErrorCode::CustomNumberFormatId,
                "validation.custom_number_format_id",
            ),
            (
                ValidationErrorCode::NumberFormatCodeEmpty,
                "validation.number_format_code_empty",
            ),
            (ValidationErrorCode::TableIdZero, "validation.table_id_zero"),
            (
                ValidationErrorCode::TableColumnIdZero,
                "validation.table_column_id_zero",
            ),
            (
                ValidationErrorCode::TableNameEmpty,
                "validation.table_name_empty",
            ),
            (
                ValidationErrorCode::TableNameTooLong,
                "validation.table_name_too_long",
            ),
            (
                ValidationErrorCode::TableNameInvalidCharacter,
                "validation.table_name_invalid_character",
            ),
            (
                ValidationErrorCode::TableNameReferenceConflict,
                "validation.table_name_reference_conflict",
            ),
            (
                ValidationErrorCode::DuplicateTableDisplayName,
                "validation.duplicate_table_display_name",
            ),
            (
                ValidationErrorCode::DuplicateTableId,
                "validation.duplicate_table_id",
            ),
            (
                ValidationErrorCode::DuplicateTableProgrammaticName,
                "validation.duplicate_table_programmatic_name",
            ),
            (
                ValidationErrorCode::TableDisplayNameConflictsWithDefinedName,
                "validation.table_display_name_conflicts_with_defined_name",
            ),
            (
                ValidationErrorCode::TableColumnsEmpty,
                "validation.table_columns_empty",
            ),
            (
                ValidationErrorCode::TableColumnCountMismatch,
                "validation.table_column_count_mismatch",
            ),
            (
                ValidationErrorCode::TableColumnNameEmpty,
                "validation.table_column_name_empty",
            ),
            (
                ValidationErrorCode::TableHeaderRequiresText,
                "validation.table_header_requires_text",
            ),
            (
                ValidationErrorCode::TableColumnNameTooLong,
                "validation.table_column_name_too_long",
            ),
            (
                ValidationErrorCode::TableColumnNameInvalidCharacter,
                "validation.table_column_name_invalid_character",
            ),
            (
                ValidationErrorCode::TableColumnNameSpaceBoundary,
                "validation.table_column_name_space_boundary",
            ),
            (
                ValidationErrorCode::DuplicateTableColumnName,
                "validation.duplicate_table_column_name",
            ),
            (
                ValidationErrorCode::DuplicateTableColumnId,
                "validation.duplicate_table_column_id",
            ),
            (
                ValidationErrorCode::OverlappingTables,
                "validation.overlapping_tables",
            ),
            (
                ValidationErrorCode::TableRowCountsExceedRange,
                "validation.table_row_counts_exceed_range",
            ),
            (
                ValidationErrorCode::InvalidTableTotalsMetadata,
                "validation.invalid_table_totals_metadata",
            ),
            (
                ValidationErrorCode::UnknownTableId,
                "validation.unknown_table_id",
            ),
            (
                ValidationErrorCode::UnknownTableColumnId,
                "validation.unknown_table_column_id",
            ),
            (
                ValidationErrorCode::TableDataRowsReversed,
                "validation.table_data_rows_reversed",
            ),
            (
                ValidationErrorCode::TableResizeHeaderUnderflow,
                "validation.table_resize_header_underflow",
            ),
            (
                ValidationErrorCode::TableMaterializationCollision,
                "validation.table_materialization_collision",
            ),
            (
                ValidationErrorCode::UnsupportedTableAuthoringMetadata,
                "validation.unsupported_table_authoring_metadata",
            ),
            (
                ValidationErrorCode::TableTotalsCellOccupied,
                "validation.table_totals_cell_occupied",
            ),
            (
                ValidationErrorCode::SheetAutoFilterNotFound,
                "validation.sheet_auto_filter_not_found",
            ),
            (
                ValidationErrorCode::SheetAutoFilterOverlapsTable,
                "validation.sheet_auto_filter_overlaps_table",
            ),
            (
                ValidationErrorCode::ColumnWideningRangeInvalid,
                "validation.column_widening_range_invalid",
            ),
            (
                ValidationErrorCode::ColumnWideningOverlap,
                "validation.column_widening_overlap",
            ),
            (
                ValidationErrorCode::FormulaRewriteParseFailed,
                "validation.formula_rewrite_parse_failed",
            ),
            (
                ValidationErrorCode::TableRangeOverlap,
                "validation.table_range_overlap",
            ),
            (
                ValidationErrorCode::TableRangeInvalid,
                "validation.table_range_invalid",
            ),
            (
                ValidationErrorCode::DataValidationRangesInvalid,
                "validation.data_validation_ranges_invalid",
            ),
            (
                ValidationErrorCode::DataValidationFormulaMissing,
                "validation.data_validation_formula_missing",
            ),
            (
                ValidationErrorCode::DataValidationFormulaInvalid,
                "validation.data_validation_formula_invalid",
            ),
            (
                ValidationErrorCode::DataValidationTextTooLong,
                "validation.data_validation_text_too_long",
            ),
            (
                ValidationErrorCode::DataValidationTextInvalid,
                "validation.data_validation_text_invalid",
            ),
            (
                ValidationErrorCode::DataValidationIndexOutOfRange,
                "validation.data_validation_index_out_of_range",
            ),
            (
                ValidationErrorCode::DataValidationOverlapsUnmodeledRule,
                "validation.data_validation_overlaps_unmodeled_rule",
            ),
            (
                ValidationErrorCode::DefinedNameRenameShadowed,
                "validation.defined_name_rename_shadowed",
            ),
            (
                ValidationErrorCode::UnknownDefinedName,
                "validation.unknown_defined_name",
            ),
            (
                ValidationErrorCode::DefinedNameSyntaxInvalid,
                "validation.defined_name_syntax_invalid",
            ),
            (
                ValidationErrorCode::SheetPositionOutOfRange,
                "validation.sheet_position_out_of_range",
            ),
            (
                ValidationErrorCode::StructuralEditEmpty,
                "validation.structural_edit_empty",
            ),
            (
                ValidationErrorCode::ContentShiftedOffSheet,
                "validation.content_shifted_off_sheet",
            ),
            (
                ValidationErrorCode::MergedRangeSplit,
                "validation.merged_range_split",
            ),
            (
                ValidationErrorCode::TableHeaderShift,
                "validation.table_header_shift",
            ),
            (
                ValidationErrorCode::TableDataRowsDeleted,
                "validation.table_data_rows_deleted",
            ),
            (ValidationErrorCode::TableSplit, "validation.table_split"),
            (
                ValidationErrorCode::CopyDestinationShape,
                "validation.copy_destination_shape",
            ),
            (
                ValidationErrorCode::CopyUnsupportedFormula,
                "validation.copy_unsupported_formula",
            ),
            (
                ValidationErrorCode::SheetImportUnsupported,
                "validation.sheet_import_unsupported",
            ),
            (
                ValidationErrorCode::MergedRangeOverlap,
                "validation.merged_range_overlap",
            ),
            (
                ValidationErrorCode::HyperlinkTextInvalid,
                "validation.hyperlink_text_invalid",
            ),
            (
                ValidationErrorCode::HyperlinkTextTooLong,
                "validation.hyperlink_text_too_long",
            ),
            (
                ValidationErrorCode::HyperlinkCountExceeded,
                "validation.hyperlink_count_exceeded",
            ),
            (
                ValidationErrorCode::CommentTextInvalid,
                "validation.comment_text_invalid",
            ),
            (
                ValidationErrorCode::CommentThreaded,
                "validation.comment_threaded",
            ),
        ];
        let mut seen_codes = BTreeSet::new();

        for (code, expected_text) in &cases {
            assert_eq!(code.as_str(), *expected_text);
            assert!(seen_codes.insert(*expected_text));
        }

        assert_eq!(seen_codes.len(), cases.len());
    }
}
