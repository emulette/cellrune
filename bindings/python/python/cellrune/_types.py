"""Runtime-visible result types for the public CellRune Python API."""

from typing import Literal, TypedDict


class CalculationTargetOptions(TypedDict, total=False):
    end: str


class CalculationTarget(CalculationTargetOptions):
    sheet: str
    start: str


class TargetCalculationLimitOptions(TypedDict, total=False):
    max_targets: int
    max_result_cells: int
    max_evaluated_cells: int


class TargetCalculationLimits(TypedDict):
    max_targets: int
    max_result_cells: int
    max_evaluated_cells: int


LocaleTag = Literal["en-US", "ko-KR"]


class LocaleProfileOptions(TypedDict, total=False):
    display_language: LocaleTag | None


class LocaleProfile(LocaleProfileOptions):
    locale: LocaleTag


class TransactionLocaleProfile(TypedDict):
    locale: LocaleTag
    display_language: LocaleTag


class CalculationLimitOptions(TypedDict, total=False):
    max_formula_tokens: int
    max_formula_source_bytes: int
    max_formula_ast_nodes: int
    max_formula_nesting_depth: int
    max_dependency_edges: int
    max_reference_areas: int
    max_array_cells: int
    max_text_length: int
    max_function_iterations: int
    max_let_bindings: int
    max_lambda_depth: int
    max_lambda_invocations: int


class ReadLimitOptions(TypedDict, total=False):
    max_archive_bytes: int
    max_entries: int
    max_entry_uncompressed_bytes: int
    max_total_uncompressed_bytes: int
    max_compression_ratio: int
    max_xml_depth: int
    max_xml_attributes: int
    max_sheets: int
    max_cells_per_sheet: int
    max_total_cells: int
    max_shared_strings: int
    max_shared_string_bytes: int
    max_total_shared_string_bytes: int
    max_total_cell_text_bytes: int
    max_defined_names: int
    max_formula_bytes: int
    max_total_formula_bytes: int
    max_merged_ranges: int
    max_tables: int
    max_table_columns: int
    max_table_name_bytes: int
    max_table_filter_items: int
    max_table_filter_text_bytes: int
    max_phonetic_runs_per_item: int
    max_total_phonetic_runs: int
    max_annotated_cells: int
    max_phonetic_text_bytes: int
    max_total_phonetic_text_bytes: int


class WriteLimitOptions(TypedDict, total=False):
    max_output_archive_bytes: int
    max_entries: int
    max_entry_uncompressed_bytes: int
    max_total_uncompressed_bytes: int
    max_rewritten_xml_bytes: int
    max_xml_depth: int
    max_edited_sheets: int
    max_edited_cells: int
    max_materialized_formula_cells: int
    max_materialized_spill_cells: int
    max_shared_strings: int
    max_shared_string_bytes: int
    max_relationships: int
    max_content_types: int
    max_temporary_storage_bytes: int
    max_verification_read_bytes: int
    max_phonetic_runs_per_cell: int
    max_total_phonetic_runs: int
    max_annotated_cells: int
    max_phonetic_text_bytes: int
    max_total_phonetic_text_bytes: int


class LimitDiagnostics(TypedDict, total=False):
    name: str
    observed: int
    requested_cell_count: int
    evaluated_count: int


class ErrorDetailsOptions(TypedDict, total=False):
    limit: LimitDiagnostics


class ErrorDetails(ErrorDetailsOptions):
    source_code: str | None
    source_id: str | None
    detail: str | None
    cells: list["CellReference"]


class BlankValue(TypedDict):
    kind: Literal["blank"]


class NumberValue(TypedDict):
    kind: Literal["number"]
    value: float


class TextValue(TypedDict):
    kind: Literal["text"]
    value: str


class LogicalValue(TypedDict):
    kind: Literal["logical"]
    value: bool


class ErrorValue(TypedDict):
    kind: Literal["error"]
    value: str


class UnsupportedValue(TypedDict):
    kind: Literal["unsupported"]


CellValue = (
    BlankValue
    | NumberValue
    | TextValue
    | LogicalValue
    | ErrorValue
    | UnsupportedValue
)


class CalculatedValue(TypedDict):
    kind: Literal["value"]
    value: CellValue


class UnavailableValueOptions(TypedDict, total=False):
    limit: str
    cause: "CellReference"
    cycle_cells: "list[CellReference]"


class UnavailableValue(UnavailableValueOptions):
    kind: Literal["unavailable"]
    code: str
    message: str
    detail: str | None


CalculationResult = CalculatedValue | UnavailableValue
RangeValue = CellValue | UnavailableValue


class NumberFormat(TypedDict):
    id: int
    code: str | None
    kind: Literal["general", "number", "date", "time", "date_time", "duration", "text"]


class DisplayTextOptions(TypedDict, total=False):
    display_text: str


class Cell(DisplayTextOptions):
    address: str
    formula: str | None
    source_value: CellValue
    source_value_state: Literal["literal", "saved", "missing", "invalid"]
    calculated: CalculationResult | None
    number_format: NumberFormat


class RangeCellValue(DisplayTextOptions):
    address: str
    value: "RangeValue"


class RangePageOptions(TypedDict, total=False):
    values: list[RangeCellValue]
    rows: list[list["RangeValue"]]
    display_rows: list[list[str | None]]


class RangePage(RangePageOptions):
    schema_version: int
    sheet: str
    start: str
    end: str
    total_cells: int
    offset: int
    next_offset: int | None
    cells: list[Cell]


class DefinedNameSheetSpan(TypedDict):
    start_sheet_id: int
    start_sheet_name: str
    end_sheet_id: int
    end_sheet_name: str


class DefinedNameRectangularArea(TypedDict):
    kind: Literal["rectangular"]
    sheet_id: int
    sheet_name: str
    range: str


class DefinedNameThreeDimensionalArea(TypedDict):
    kind: Literal["three_dimensional"]
    sheet_span: DefinedNameSheetSpan
    range: str


DefinedNameReferenceArea = (
    DefinedNameRectangularArea | DefinedNameThreeDimensionalArea
)


class DefinedNameRectangularResult(TypedDict):
    kind: Literal["rectangular"]
    sheet_id: int
    sheet_name: str
    range: str


class DefinedNameThreeDimensionalResult(TypedDict):
    kind: Literal["three_dimensional"]
    sheet_span: DefinedNameSheetSpan
    range: str


class DefinedNameNonRectangularResult(TypedDict):
    kind: Literal["non_rectangular"]
    areas: list[DefinedNameReferenceArea]


class DefinedNameEmptyReferenceResult(TypedDict):
    kind: Literal["empty_reference"]


class DefinedNameDynamicFormulaResult(TypedDict):
    kind: Literal["dynamic_formula"]
    dynamic_kind: Literal["offset", "indirect", "spill", "mixed"]
    formula: str


class DefinedNameConstantResult(TypedDict):
    kind: Literal["constant"]
    formula: str


class DefinedNameExternalReferenceResult(TypedDict):
    kind: Literal["external_reference"]
    locator: str | None
    workbook: str
    sheet: str | None
    sheet_end: str | None
    target_kind: Literal["reference", "defined_name", "structured_reference"]
    target_text: str


class DefinedNameInvalidResult(TypedDict):
    kind: Literal["invalid"]
    reason: Literal[
        "parse_error", "circular_reference", "unresolved_name", "invalid_reference"
    ]
    detail: str | None


class DefinedNameUnsupportedResult(TypedDict):
    kind: Literal["unsupported"]
    reason: Literal[
        "non_reference_expression", "context_dependent", "unsupported_expression"
    ]
    detail: str | None


class DefinedNameNotFoundResult(TypedDict):
    kind: Literal["not_found"]


DefinedNameInspectionResult = (
    DefinedNameRectangularResult
    | DefinedNameThreeDimensionalResult
    | DefinedNameNonRectangularResult
    | DefinedNameEmptyReferenceResult
    | DefinedNameDynamicFormulaResult
    | DefinedNameConstantResult
    | DefinedNameExternalReferenceResult
    | DefinedNameInvalidResult
    | DefinedNameUnsupportedResult
    | DefinedNameNotFoundResult
)


class DefinedNameInspection(TypedDict):
    schema_version: int
    result: DefinedNameInspectionResult


class TableColumn(TypedDict):
    id: int
    name: str
    totals_row_function: str | None


class TableSummary(TypedDict):
    id: int
    name: str
    display_name: str
    range: str
    header_row_count: int
    totals_row_count: int
    columns: list[TableColumn]


class FrozenPane(TypedDict):
    rows: int
    columns: int


class OutlineSpan(TypedDict):
    """An inclusive span of one-based rows or columns sharing an outline level and collapsed
    flag."""

    first: int
    last: int
    level: int
    collapsed: bool


class SheetSummaryOptions(TypedDict, total=False):
    auto_filter_filtered_columns: list[int]
    hidden_rows: list[str]
    frozen_pane: FrozenPane
    tab_color: "Color"
    hidden_columns: list[str]
    row_outlines: list[OutlineSpan]
    column_outlines: list[OutlineSpan]


class SheetSummary(SheetSummaryOptions):
    id: int
    name: str
    visibility: Literal["visible", "hidden", "very_hidden"]
    cell_count: int
    used_range: str | None
    merged_ranges: list[str]
    tables: list[TableSummary]
    auto_filter: str | None


class DataValidation(TypedDict):
    ranges: list[str]
    validation_type: Literal[
        "none", "whole", "decimal", "list", "date", "time", "textLength", "custom"
    ]
    operator: Literal[
        "between",
        "notBetween",
        "equal",
        "notEqual",
        "lessThan",
        "lessThanOrEqual",
        "greaterThan",
        "greaterThanOrEqual",
    ]
    formula1: str | None
    formula2: str | None
    allow_blank: bool
    in_cell_dropdown: bool
    show_input_message: bool
    show_error_message: bool
    error_style: Literal["stop", "warning", "information"]
    error_title: str | None
    error_message: str | None
    prompt_title: str | None
    prompt_message: str | None


class DataValidationPage(TypedDict):
    schema_version: int
    sheet: str
    total: int
    offset: int
    next_offset: int | None
    entries: list[DataValidation]


class Hyperlink(TypedDict):
    range: str
    target: str | None
    location: str | None
    display: str | None
    tooltip: str | None


class HyperlinkPage(TypedDict):
    schema_version: int
    sheet: str
    total: int
    offset: int
    next_offset: int | None
    entries: list[Hyperlink]


class FormulaSpill(TypedDict):
    range: str
    rows: list[list[CellValue]]


class FormulaEvaluation(TypedDict):
    schema_version: int
    semantic_revision: int
    result: CalculationResult
    spill: FormulaSpill | None


class FormulaParseError(TypedDict):
    code: str
    message: str
    start_utf16: int
    end_utf16: int
    limit: str | None


class FormulaCheckFunction(TypedDict):
    name: str
    supported: bool


class FormulaCheckReference(TypedDict):
    kind: Literal["area", "name", "table", "external"]
    text: str
    sheet: str | None
    end_sheet: str | None


class FormulaCheck(TypedDict):
    schema_version: int
    parses: bool
    parse_error: FormulaParseError | None
    functions: list[FormulaCheckFunction]
    references: list[FormulaCheckReference]


class DefinedName(TypedDict):
    name: str
    scope_sheet: str | None
    formula: str
    hidden: bool


class DefinedNamePage(TypedDict):
    schema_version: int
    total: int
    offset: int
    next_offset: int | None
    entries: list[DefinedName]


class DiagnosticLocation(TypedDict):
    source: str
    sheet_id: int | None
    sheet_name: str | None
    cell: str | None
    byte_offset: int | None


class Diagnostic(TypedDict):
    code: str
    severity: Literal["info", "warning", "error"]
    message: str
    location: DiagnosticLocation | None


class DiagnosticPage(TypedDict):
    schema_version: int
    total: int
    offset: int
    next_offset: int | None
    entries: list[Diagnostic]


class CommentReply(TypedDict):
    author: str | None
    text: str


class CommentOptions(TypedDict, total=False):
    """The other comments of an Excel 365 comment thread in order; absent for a note."""

    replies: list[CommentReply]


class Comment(CommentOptions):
    address: str
    author: str | None
    text: str


class CommentPage(TypedDict):
    schema_version: int
    sheet: str
    total: int
    offset: int
    next_offset: int | None
    entries: list[Comment]


PhoneticTypeName = Literal[
    "halfwidthKatakana", "fullwidthKatakana", "Hiragana", "noConversion"
]
PhoneticAlignmentName = Literal["noControl", "left", "center", "distributed"]


class PhoneticRun(TypedDict):
    start_utf16: int
    end_utf16: int
    text: str


class PhoneticProperties(TypedDict):
    font_id: int
    phonetic_type: PhoneticTypeName | None
    alignment: PhoneticAlignmentName | None


class PhoneticCell(TypedDict):
    address: str
    runs: list[PhoneticRun]
    properties: PhoneticProperties | None
    visible: bool


class PhoneticPage(TypedDict):
    schema_version: int
    sheet: str
    total: int
    offset: int
    next_offset: int | None
    entries: list[PhoneticCell]


class Precedent(TypedDict):
    sheet_id: int
    sheet_name: str
    range: str
    kind: Literal["value", "spill", "formula_text", "value_dependent"]


class PrecedentPage(TypedDict):
    schema_version: int
    cell: "CellReference"
    dynamic: bool
    total: int
    offset: int
    next_offset: int | None
    entries: list[Precedent]


class Dependent(TypedDict):
    cell: "CellReference"
    dynamic: bool


class DependentPage(TypedDict):
    schema_version: int
    cell: "CellReference"
    unlisted_dynamic_formulas: int
    total: int
    offset: int
    next_offset: int | None
    entries: list[Dependent]


class AffectedFormulaPage(TypedDict):
    schema_version: int
    cell: "CellReference"
    unlisted_dynamic_formulas: int
    total: int
    offset: int
    next_offset: int | None
    entries: list[Dependent]


class WorkbookFingerprint(TypedDict):
    schema_version: int
    digest_hex: str


class WorkbookSummary(TypedDict):
    schema_version: int
    semantic_revision: int
    fingerprint: WorkbookFingerprint
    document_backed: bool
    document_kind: Literal["xlsx", "xlsm", "new_xlsx", "open_xml"]
    date_system: Literal["excel_1900", "excel_1904"]
    diagnostic_count: int
    full_calculation_on_load: bool | None
    sheets: list[SheetSummary]


class CalculationReport(TypedDict):
    schema_version: int
    semantic_revision: int
    formula_count: int
    value_count: int
    unavailable_count: int
    materialized_cell_count: int


class CellReference(TypedDict):
    sheet_id: int
    sheet_name: str
    address: str


WritableCellValue = BlankValue | NumberValue | TextValue | LogicalValue | ErrorValue


class SetValueChange(TypedDict):
    kind: Literal["set_value"]
    sheet: str
    address: str
    value: WritableCellValue


class SetFormulaChangeOptions(TypedDict, total=False):
    dynamic_range: str | None
    dynamic_array: bool


class SetFormulaChange(SetFormulaChangeOptions):
    kind: Literal["set_formula"]
    sheet: str
    address: str
    formula: str


class ClearCellChange(TypedDict):
    kind: Literal["clear_cell"]
    sheet: str
    address: str


class SetNumberFormatChangeOptions(TypedDict, total=False):
    code: str | None


class SetNumberFormatChange(SetNumberFormatChangeOptions):
    kind: Literal["set_number_format"]
    sheet: str
    address: str
    id: int
    format_kind: Literal[
        "general", "number", "date", "time", "date_time", "duration", "text"
    ]


class AddSheetChange(TypedDict):
    kind: Literal["add_sheet"]
    name: str


class RenameSheetChange(TypedDict):
    kind: Literal["rename_sheet"]
    sheet: str
    new_name: str


class DeleteSheetChange(TypedDict):
    kind: Literal["delete_sheet"]
    sheet: str


class MoveSheetChange(TypedDict):
    kind: Literal["move_sheet"]
    sheet: str
    position: int


class CopySheetChange(TypedDict):
    kind: Literal["copy_sheet"]
    sheet: str
    position: int


class SetSheetVisibilityChange(TypedDict):
    kind: Literal["set_sheet_visibility"]
    sheet: str
    visibility: Literal["visible", "hidden", "very_hidden"]


class SetSheetAutoFilterChangeOptions(TypedDict, total=False):
    range: str | None


class SetSheetAutoFilterChange(SetSheetAutoFilterChangeOptions):
    kind: Literal["set_sheet_auto_filter"]
    sheet: str


class SetDefinedNameChangeOptions(TypedDict, total=False):
    scope_sheet: str | None


class SetDefinedNameChange(SetDefinedNameChangeOptions):
    kind: Literal["set_defined_name"]
    name: str
    formula: str
    hidden: bool


class RemoveDefinedNameChangeOptions(TypedDict, total=False):
    scope_sheet: str | None


class RemoveDefinedNameChange(RemoveDefinedNameChangeOptions):
    kind: Literal["remove_defined_name"]
    name: str


class RenameDefinedNameChangeOptions(TypedDict, total=False):
    scope_sheet: str | None


class RenameDefinedNameChange(RenameDefinedNameChangeOptions):
    kind: Literal["rename_defined_name"]
    name: str
    new_name: str


class SetDateSystemChange(TypedDict):
    kind: Literal["set_date_system"]
    date_system: Literal["excel_1900", "excel_1904"]


class SetCalculationHintsChangeOptions(TypedDict, total=False):
    mode: Literal["automatic", "automatic_except_data_tables", "manual"] | None
    calculation_id: int | None
    full_calculation_on_load: bool | None
    force_full_calculation: bool | None
    iterative_calculation: bool | None


class SetCalculationHintsChange(SetCalculationHintsChangeOptions):
    kind: Literal["set_calculation_hints"]


class InsertRowsChange(TypedDict):
    kind: Literal["insert_rows"]
    sheet: str
    row: int
    count: int


class DeleteRowsChange(TypedDict):
    kind: Literal["delete_rows"]
    sheet: str
    first: int
    last: int


class InsertColumnsChange(TypedDict):
    kind: Literal["insert_columns"]
    sheet: str
    column: int
    count: int


class DeleteColumnsChange(TypedDict):
    kind: Literal["delete_columns"]
    sheet: str
    first: int
    last: int


class MoveRowsChange(TypedDict):
    kind: Literal["move_rows"]
    sheet: str
    first: int
    last: int
    destination: int


class MoveColumnsChange(TypedDict):
    kind: Literal["move_columns"]
    sheet: str
    first: int
    last: int
    destination: int


class MoveRangeChange(TypedDict):
    kind: Literal["move_range"]
    sheet: str
    source: str
    destination: str


class CopyRangeChangeOptions(TypedDict, total=False):
    destination_sheet: str | None


class CopyRangeChange(CopyRangeChangeOptions):
    kind: Literal["copy_range"]
    sheet: str
    source: str
    destination: str


WorkbookChange = (
    SetValueChange
    | SetFormulaChange
    | ClearCellChange
    | SetNumberFormatChange
    | AddSheetChange
    | RenameSheetChange
    | DeleteSheetChange
    | MoveSheetChange
    | CopySheetChange
    | SetSheetVisibilityChange
    | SetSheetAutoFilterChange
    | SetDefinedNameChange
    | RemoveDefinedNameChange
    | RenameDefinedNameChange
    | SetDateSystemChange
    | SetCalculationHintsChange
    | InsertRowsChange
    | DeleteRowsChange
    | InsertColumnsChange
    | DeleteColumnsChange
    | MoveRowsChange
    | MoveColumnsChange
    | MoveRangeChange
    | CopyRangeChange
)

class RenameTableChange(TypedDict):
    kind: Literal["rename_table"]
    table_id: int
    new_display_name: str


class RenameTableColumnChange(TypedDict):
    kind: Literal["rename_table_column"]
    table_id: int
    column_id: int
    new_name: str


class ResizeTableRowsChange(TypedDict):
    kind: Literal["resize_table_rows"]
    table_id: int
    first_data_row: int
    last_data_row: int


class CreateTableChangeOptions(TypedDict, total=False):
    name: str | None


class CreateTableChange(CreateTableChangeOptions):
    kind: Literal["create_table"]
    sheet: str
    range: str


class SetTableRangeChange(TypedDict):
    kind: Literal["set_table_range"]
    table_id: int
    range: str


class ConvertTableToRangeChange(TypedDict):
    kind: Literal["convert_table_to_range"]
    table_id: int


class WidenTableColumnsChange(TypedDict):
    kind: Literal["widen_table_columns"]
    table_id: int
    range: str


class WidenSheetAutoFilterChange(TypedDict):
    kind: Literal["widen_sheet_auto_filter"]
    sheet: str
    range: str


FontUnderlineName = Literal[
    "none", "single", "double", "singleAccounting", "doubleAccounting"
]
FillPatternName = Literal[
    "none",
    "solid",
    "mediumGray",
    "darkGray",
    "lightGray",
    "darkHorizontal",
    "darkVertical",
    "darkDown",
    "darkUp",
    "darkGrid",
    "darkTrellis",
    "lightHorizontal",
    "lightVertical",
    "lightDown",
    "lightUp",
    "lightGrid",
    "lightTrellis",
    "gray125",
    "gray0625",
]
BorderStyleName = Literal[
    "none",
    "thin",
    "medium",
    "dashed",
    "dotted",
    "thick",
    "double",
    "hair",
    "mediumDashed",
    "dashDot",
    "mediumDashDot",
    "dashDotDot",
    "mediumDashDotDot",
    "slantDashDot",
]
HorizontalAlignmentName = Literal[
    "general",
    "left",
    "center",
    "right",
    "fill",
    "justify",
    "centerContinuous",
    "distributed",
]
VerticalAlignmentName = Literal["top", "center", "bottom", "justify", "distributed"]


class ArgbColor(TypedDict):
    kind: Literal["argb"]
    argb: str
    tint: float


class ThemeColor(TypedDict):
    kind: Literal["theme"]
    index: int
    tint: float


class IndexedColor(TypedDict):
    kind: Literal["indexed"]
    index: int
    tint: float


class AutomaticColor(TypedDict):
    kind: Literal["automatic"]
    tint: float


Color = ArgbColor | ThemeColor | IndexedColor | AutomaticColor


class Font(TypedDict):
    name: str | None
    size: float | None
    bold: bool
    italic: bool
    underline: FontUnderlineName
    strike: bool
    color: Color | None


class PatternFill(TypedDict):
    kind: Literal["pattern"]
    pattern: FillPatternName
    foreground: Color | None
    background: Color | None


class GradientFill(TypedDict):
    kind: Literal["gradient"]


Fill = PatternFill | GradientFill


class BorderEdge(TypedDict):
    style: BorderStyleName
    color: Color | None


class Border(TypedDict):
    left: BorderEdge
    right: BorderEdge
    top: BorderEdge
    bottom: BorderEdge
    diagonal: BorderEdge
    diagonal_up: bool
    diagonal_down: bool


class Alignment(TypedDict):
    horizontal: HorizontalAlignmentName
    vertical: VerticalAlignmentName
    wrap_text: bool
    shrink_to_fit: bool
    indent: int
    text_rotation: int


class CellFormat(TypedDict):
    font: Font
    fill: Fill
    border: Border
    alignment: Alignment


class CellFormatEntry(TypedDict):
    address: str
    format: CellFormat


class ColumnWidth(TypedDict):
    first: int
    last: int
    width: float


class RowHeight(TypedDict):
    row: int
    height: float


class CellFormatPage(TypedDict):
    schema_version: int
    sheet: str
    start: str
    end: str
    total_cells: int
    offset: int
    next_offset: int | None
    cells: list[CellFormatEntry]
    column_widths: list[ColumnWidth]
    row_heights: list[RowHeight]


class ColorTintOption(TypedDict, total=False):
    tint: float


class ArgbColorInput(ColorTintOption):
    kind: Literal["argb"]
    argb: str


class ThemeColorInput(ColorTintOption):
    kind: Literal["theme"]
    index: int


class IndexedColorInput(ColorTintOption):
    kind: Literal["indexed"]
    index: int


class AutomaticColorInput(ColorTintOption):
    kind: Literal["automatic"]


ColorInput = ArgbColorInput | ThemeColorInput | IndexedColorInput | AutomaticColorInput


class FontInput(TypedDict, total=False):
    """Font properties to set; omitted ones keep the cell's, and ``None`` removes a name, size,
    or color."""

    name: str | None
    size: float | None
    bold: bool
    italic: bool
    underline: FontUnderlineName
    strike: bool
    color: ColorInput | None


class PatternFillInputOptions(TypedDict, total=False):
    """Fill colors; omitted or ``None`` leaves the color unset, as an edit inverse writes it."""

    foreground: ColorInput | None
    background: ColorInput | None


class PatternFillInput(PatternFillInputOptions):
    pattern: FillPatternName


class BorderEdgeInputOptions(TypedDict, total=False):
    """Line color; omitted or ``None`` leaves it unset, as an edit inverse writes it."""

    color: ColorInput | None


class BorderEdgeInput(BorderEdgeInputOptions):
    style: BorderStyleName


class BorderInput(TypedDict, total=False):
    left: BorderEdgeInput
    right: BorderEdgeInput
    top: BorderEdgeInput
    bottom: BorderEdgeInput
    diagonal: BorderEdgeInput
    diagonal_up: bool
    diagonal_down: bool


class AlignmentInput(TypedDict, total=False):
    horizontal: HorizontalAlignmentName
    vertical: VerticalAlignmentName
    wrap_text: bool
    shrink_to_fit: bool
    indent: int
    text_rotation: int


class SetCellFormatChangeOptions(TypedDict, total=False):
    font: FontInput
    fill: PatternFillInput
    border: BorderInput
    alignment: AlignmentInput


class SetCellFormatChange(SetCellFormatChangeOptions):
    """Sets properties of one cell's format: ``font``, ``border``, and ``alignment`` merge into
    the cell's, setting only the properties they give, and ``fill`` replaces the whole fill."""

    kind: Literal["set_cell_format"]
    sheet: str
    address: str


class SetColumnWidthChange(TypedDict):
    kind: Literal["set_column_width"]
    sheet: str
    first: int
    last: int
    width: float | None


class SetRowHeightChange(TypedDict):
    kind: Literal["set_row_height"]
    sheet: str
    row: int
    height: float | None


class SetFrozenPaneChange(TypedDict):
    kind: Literal["set_frozen_pane"]
    sheet: str
    rows: int
    columns: int


class PhoneticPropertiesInput(TypedDict, total=False):
    font_id: int
    phonetic_type: PhoneticTypeName
    alignment: PhoneticAlignmentName


class SetPhoneticsChangeOptions(TypedDict, total=False):
    visible: bool
    properties: PhoneticPropertiesInput


class SetPhoneticsChange(SetPhoneticsChangeOptions):
    kind: Literal["set_phonetics"]
    sheet: str
    address: str
    runs: list[PhoneticRun]


class ClearPhoneticsChange(TypedDict):
    kind: Literal["clear_phonetics"]
    sheet: str
    address: str


class SetDataValidationChange(TypedDict):
    kind: Literal["set_data_validation"]
    sheet: str
    rule: DataValidation


class ClearDataValidationsChange(TypedDict):
    kind: Literal["clear_data_validations"]
    sheet: str
    ranges: list[str]


class RemoveDataValidationChange(TypedDict):
    kind: Literal["remove_data_validation"]
    sheet: str
    index: int


class SetDataValidationsChange(TypedDict):
    kind: Literal["set_data_validations"]
    sheet: str
    rules: list[DataValidation]


class ClearRangeChange(TypedDict):
    """Clears the contents, the formats, or both of every cell in a range, as Excel's Clear
    commands do."""

    kind: Literal["clear_range"]
    sheet: str
    range: str
    content: Literal["contents", "formats", "all"]


class MergeCellsChange(TypedDict):
    """Merges a range, keeping only its top-left value."""

    kind: Literal["merge_cells"]
    sheet: str
    range: str


class UnmergeCellsChange(TypedDict):
    """Unmerges every merged range overlapping a range."""

    kind: Literal["unmerge_cells"]
    sheet: str
    range: str


class SetRowsHiddenChange(TypedDict):
    """Hides or shows rows; SUBTOTAL and AGGREGATE skip hidden rows."""

    kind: Literal["set_rows_hidden"]
    sheet: str
    first: int
    last: int
    hidden: bool


class SetColumnsHiddenChange(TypedDict):
    kind: Literal["set_columns_hidden"]
    sheet: str
    first: int
    last: int
    hidden: bool


class OutlineChangeOptions(TypedDict, total=False):
    collapsed: bool


class SetRowOutlineChange(OutlineChangeOptions):
    """Sets the outline group level, 0 through 7, and collapsed flag of rows."""

    kind: Literal["set_row_outline"]
    sheet: str
    first: int
    last: int
    level: int


class SetColumnOutlineChange(OutlineChangeOptions):
    """Sets the outline group level, 0 through 7, and collapsed flag of columns."""

    kind: Literal["set_column_outline"]
    sheet: str
    first: int
    last: int
    level: int


class SetHyperlinkChangeOptions(TypedDict, total=False):
    target: str
    location: str
    display: str
    tooltip: str


class SetHyperlinkChange(SetHyperlinkChangeOptions):
    """Sets a hyperlink over a range, replacing those it overlaps: ``target`` makes an external
    link, and without one ``location`` names a place in the workbook."""

    kind: Literal["set_hyperlink"]
    sheet: str
    range: str


class ClearHyperlinksChange(TypedDict):
    kind: Literal["clear_hyperlinks"]
    sheet: str
    range: str


class SetCommentChangeOptions(TypedDict, total=False):
    author: str


class SetCommentChange(SetCommentChangeOptions):
    """Sets a note on a cell, replacing the note there; a cell holding a threaded comment is
    refused."""

    kind: Literal["set_comment"]
    sheet: str
    address: str
    text: str


class ClearCommentChange(TypedDict):
    kind: Literal["clear_comment"]
    sheet: str
    address: str


class SetTabColorChange(TypedDict):
    kind: Literal["set_tab_color"]
    sheet: str
    color: ColorInput | None


WorkbookChangeV2 = (
    WorkbookChange
    | RenameTableChange
    | RenameTableColumnChange
    | ResizeTableRowsChange
    | CreateTableChange
    | SetTableRangeChange
    | ConvertTableToRangeChange
    | WidenTableColumnsChange
    | WidenSheetAutoFilterChange
    | SetCellFormatChange
    | SetColumnWidthChange
    | SetRowHeightChange
    | SetFrozenPaneChange
    | SetPhoneticsChange
    | ClearPhoneticsChange
    | SetDataValidationChange
    | ClearDataValidationsChange
    | RemoveDataValidationChange
    | SetDataValidationsChange
    | ClearRangeChange
    | MergeCellsChange
    | UnmergeCellsChange
    | SetRowsHiddenChange
    | SetColumnsHiddenChange
    | SetRowOutlineChange
    | SetColumnOutlineChange
    | SetHyperlinkChange
    | ClearHyperlinksChange
    | SetCommentChange
    | ClearCommentChange
    | SetTabColorChange
)


class UnrestoredContent(TypedDict):
    kind: Literal[
        "merged_ranges",
        "data_validations",
        "hyperlinks",
        "comments",
        "hidden_rows",
        "auto_filter",
        "frozen_pane",
        "phonetics",
        "cell_formats",
        "formula_containers",
        "table",
        "preserved_content",
        "sheet",
    ]
    sheet: str | None
    table_id: int | None


class EditInverse(TypedDict):
    changes: list[WorkbookChangeV2]
    unrestored: list[UnrestoredContent]


class EditReceiptOptions(TypedDict, total=False):
    inverse: EditInverse


class EditReceipt(EditReceiptOptions):
    schema_version: int
    base_revision: int
    result_revision: int
    applied_change_count: int
    changed_cells: list[CellReference]
    calculation_changed_cells: list[CellReference]
    created_sheet_ids: list[int]
    topology_changed: bool
    calculation_metadata_changed: bool


class EditReceiptV2(EditReceipt):
    changed_table_ids: list[int]


class CalculationDeltaCell(TypedDict):
    cell: CellReference
    origin: Literal[
        "direct_formula", "legacy_array", "dynamic_spill", "unknown"
    ]
    anchor: CellReference | None
    range: str | None
    result: CalculationResult


class CalculationDelta(TypedDict):
    schema_version: int
    cursor: int
    base_revision: int
    result_revision: int
    mode: Literal["incremental", "full"]
    reason: Literal[
        "initial_calculation",
        "full_requested",
        "incremental_requested",
        "dirty_subset",
        "no_dirty_formulas",
        "topology_changed",
        "options_changed",
        "dynamic_topology",
        "dirty_set_covers_workbook",
        "unknown",
    ]
    dirty_count: int
    evaluated_count: int
    parsed_formula_count: int
    changed_cells: list[CalculationDeltaCell]
    removed_materialized_cells: list[CellReference]


class CalculationDeltaPage(TypedDict):
    schema_version: int
    requested_cursor: int
    next_cursor: int | None
    deltas: list[CalculationDelta]


class FunctionUsageEntry(TypedDict):
    """Static demand; call_count == 18446744073709551615 means at least that many."""

    name: str
    supported: bool
    call_count: int
    formula_count: int
    sample_cells: list[CellReference]


class CapabilityEntry(TypedDict):
    cell: CellReference
    supported: bool
    issue_codes: list[str]


class CapabilityPage(TypedDict):
    schema_version: int
    formula_count: int
    supported_count: int
    offset: int
    next_offset: int | None
    entries: list[CapabilityEntry]


class FunctionUsageReport(TypedDict):
    schema_version: int
    formula_count: int
    parsed_formula_count: int
    unparsed_formula_count: int
    entries: list[FunctionUsageEntry]


class FunctionCatalogEntry(TypedDict):
    name: str
    canonical_name: str
    alias: bool
    returns_array: bool
    official: bool
    min_arguments: int | None
    max_arguments: int | None
    argument_step: int | None


class FunctionCatalogReport(TypedDict):
    schema_version: int
    entries: list[FunctionCatalogEntry]


class EditWriteReport(TypedDict):
    schema_version: int
    affected_formulas: list[CellReference]
    requests_host_recalculation: bool
    changed_parts: list[str]
    removed_parts: list[str]
    input_sha256: str
    output_sha256: str


class WriteReport(TypedDict):
    schema_version: int
    complete: bool
    policy: Literal["require_complete", "invalidate_unavailable", "unknown"]
    materialized_count: int
    invalidated_cells: list[CellReference]
    changed_parts: list[str]
    removed_parts: list[str]
    diagnostic_count: int
    output_sha256: str
    diagnostics: list[Diagnostic]
    diagnostics_truncated: bool


class CalculationLimits(TypedDict):
    max_formula_tokens: int
    max_formula_source_bytes: int
    max_formula_ast_nodes: int
    max_formula_nesting_depth: int
    max_dependency_edges: int
    max_reference_areas: int
    max_array_cells: int
    max_text_length: int
    max_function_iterations: int
    max_let_bindings: int
    max_lambda_depth: int
    max_lambda_invocations: int


class TransactionCalculationOptionsLocale(TypedDict, total=False):
    locale_profile: TransactionLocaleProfile


class TransactionCalculationOptions(TransactionCalculationOptionsLocale):
    today_serial: float | None
    now_serial: float | None
    random_seed: int | None
    arithmetic_semantics: Literal["excel_near_zero", "ieee_754"]
    financial_solver_semantics: Literal[
        "excel_iteration_budget", "extended_search"
    ]
    limits: CalculationLimits


class ProviderIdentity(TypedDict):
    name: str
    version: str


class PreviewCursor(TypedDict):
    preview_id: int
    token: str


class TransactionDetailCounts(TypedDict):
    affected: int
    evaluated: int
    preview_results: int
    preview_issues: int
    install_results: int


class MaterializedResultOrigin(TypedDict):
    kind: Literal["direct_formula", "legacy_array", "dynamic_spill", "unknown"]
    anchor: CellReference | None
    range: str | None


class CalculationIssueOptions(TypedDict, total=False):
    limit: str
    cause: "CellReference"
    cycle_cells: "list[CellReference]"


class CalculationIssue(CalculationIssueOptions):
    code: str
    message: str
    detail: str | None


class AffectedTransactionDetail(TypedDict):
    kind: Literal["affected"]
    cell: CellReference
    cause: str


class EvaluatedTransactionDetail(TypedDict):
    kind: Literal["evaluated"]
    cell: CellReference


class PreviewResultTransactionDetail(TypedDict):
    kind: Literal["preview_result"]
    cell: CellReference
    previous_origin: MaterializedResultOrigin | None
    previous_result: CalculationResult | None
    result_origin: MaterializedResultOrigin | None
    result: CalculationResult | None


class PreviewIssueTransactionDetail(TypedDict):
    kind: Literal["preview_issue"]
    cell: CellReference
    change_kind: Literal["introduced", "resolved", "changed"]
    previous: CalculationIssue | None
    current: CalculationIssue | None


class InstallResultTransactionDetail(TypedDict):
    kind: Literal["install_result"]
    cell: CellReference
    origin: MaterializedResultOrigin | None
    result: CalculationResult | None


class UnknownTransactionDetail(TypedDict):
    kind: Literal["unknown"]


TransactionDetailItem = (
    AffectedTransactionDetail
    | EvaluatedTransactionDetail
    | PreviewResultTransactionDetail
    | PreviewIssueTransactionDetail
    | InstallResultTransactionDetail
    | UnknownTransactionDetail
)


class TransactionReport(TypedDict):
    contract_version: int
    base_revision: int
    result_revision: int
    base_fingerprint: WorkbookFingerprint
    result_fingerprint: WorkbookFingerprint
    input_sha256: str | None
    calculator_provider: ProviderIdentity
    calculation_options: TransactionCalculationOptions
    base_calculation_reused: bool
    base_execution_mode: str
    base_decision_reason: str
    candidate_requested_mode: Literal["auto", "incremental", "full"]
    candidate_execution_mode: str
    candidate_decision_reason: str
    edit_receipt: EditReceipt
    impact_coverage: Literal["exact", "conservative_full"]
    direct_affected_count: int
    transitive_affected_count: int
    conservative_affected_count: int
    base_evaluated_count: int
    candidate_evaluated_count: int
    parsed_formula_count: int
    function_iteration_count: int
    reference_cell_count: int
    preview_changed_count: int
    preview_removed_count: int
    introduced_issue_count: int
    resolved_issue_count: int
    changed_issue_count: int
    install_delta_count: int
    installed_calculation_revision: int | None
    installed_calculation_fingerprint: WorkbookFingerprint | None
    installed_calculation_options: TransactionCalculationOptions | None
    install_delta_basis_differs_from_preview_base: bool
    install_delta_basis_reasons: list[str]
    detail_counts: TransactionDetailCounts


class PreviewChanges(TypedDict):
    schema_version: int
    preview_id: int
    report: TransactionReport


class TransactionImpactPage(TypedDict):
    schema_version: int
    preview_id: int
    section: Literal[
        "affected", "evaluated", "preview_results", "preview_issues", "install_results"
    ]
    items: list[TransactionDetailItem]
    next_cursor: PreviewCursor | None
    total_count: int


class WorkbookTransactionReceipt(TypedDict):
    schema_version: int
    edit: EditReceipt
    calculation_delta: CalculationDelta
    base_fingerprint: WorkbookFingerprint
    result_fingerprint: WorkbookFingerprint


class TargetCalculationCellProvenance(TypedDict, total=False):
    saved_precedents: list[CellReference]


class TargetCalculationCell(TargetCalculationCellProvenance):
    cell: CellReference
    result: CalculationResult


class TargetCalculationResult(TypedDict):
    schema_version: int
    scope: Literal["targets"]
    semantic_revision: int
    source_fingerprint: WorkbookFingerprint
    input_sha256: str | None
    calculator_provider: ProviderIdentity
    calculation_options: TransactionCalculationOptions
    limits: TargetCalculationLimits
    cells: list[TargetCalculationCell]
    evaluated_count: int
    parsed_formula_count: int
    reused_count: int
