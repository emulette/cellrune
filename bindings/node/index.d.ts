import type { Buffer } from "node:buffer";

export const SCHEMA_VERSION: number;

export interface FunctionCatalogEntry {
  readonly name: string;
  readonly canonicalName: string;
  readonly alias: boolean;
  readonly returnsArray: boolean;
  readonly official: boolean;
  /** Fewest arguments a call takes. */
  readonly minArguments: number | null;
  /** Most arguments a call takes, or `null` when unbounded. */
  readonly maxArguments: number | null;
  /** Size of the groups arguments past the minimum come in: 2 for the pairs of `IFS`. */
  readonly argumentStep: number | null;
}

export interface FunctionCatalogReport {
  readonly schemaVersion: number;
  readonly entries: readonly FunctionCatalogEntry[];
}

export function functionCatalog(): FunctionCatalogReport;

export interface DisplayFormatOptions {
  readonly dateSystem?: "excel_1900" | "excel_1904";
  readonly localeProfile?: LocaleProfile;
}

/**
 * Returns the text a cell holding `value` shows with the number-format code `formatCode`, using the
 * engine behind `TEXT`. Text goes through the code's text section, logical and error values show
 * as they are. Throws `display_format.unsupported` for a construct whose Excel display has not been
 * established, such as a `*` fill or a `General` number longer than 11 characters.
 */
export function formatDisplayText(
  value: Exclude<CellValue, { readonly kind: "unsupported" }>,
  formatCode: string,
  options?: DisplayFormatOptions,
): string;

export type CellRuneErrorKind =
  | "input"
  | "validation"
  | "read"
  | "write"
  | "state";

export interface ErrorDetails {
  readonly sourceCode: string | null;
  readonly sourceId: string | null;
  readonly detail: string | null;
  /** Formula cells the failure concerns, such as those an incomplete calculation could not save. */
  readonly cells: readonly CellReference[];
  /** Figures of a failure that exceeded a resource limit; absent when it reports none. */
  readonly limit?: LimitDiagnostics;
}

/** Figures a resource-limit failure reports; each is absent when the failure does not measure it. */
export interface LimitDiagnostics {
  /** Read limit an `xlsx.too_many_phonetic_runs` failure exceeded. */
  readonly name?: "max_phonetic_runs_per_item" | "max_total_phonetic_runs";
  /** Measured value that exceeded the read limit the error code names, in that limit's unit. */
  readonly observed?: number;
  /** Requested cells counted, a lower bound, when targeted calculation passed its result limit. */
  readonly requestedCellCount?: number;
  /** Evaluations performed before targeted calculation stopped at its work limit. */
  readonly evaluatedCount?: number;
}

export class CellRuneError extends Error {
  private constructor();
  readonly code: string;
  readonly kind: CellRuneErrorKind;
  readonly details: ErrorDetails;
}

export type CellValue =
  | { readonly kind: "blank" }
  | { readonly kind: "number"; readonly value: number }
  | { readonly kind: "text"; readonly value: string }
  | { readonly kind: "logical"; readonly value: boolean }
  | { readonly kind: "error"; readonly value: string }
  | { readonly kind: "unsupported" };

export type CalculationResult =
  | { readonly kind: "value"; readonly value: CellValue }
  | {
      readonly kind: "unavailable";
      readonly code: string;
      readonly message: string;
      readonly detail: string | null;
      /** Calculation limit a `calculation.resource_limit_exceeded` issue exceeded. */
      readonly limit?: string;
      /**
       * For `calculation.blocked_by_upstream`, the cell the formula depends on that could not be
       * calculated: the first such direct precedent in sheet-ID, row, and column order.
       */
      readonly cause?: CellReference;
      /** For `calculation.circular_reference`, the first 64 formulas of the cycle in cell order. */
      readonly cycleCells?: readonly CellReference[];
    };

export interface NumberFormat {
  readonly id: number;
  readonly code: string | null;
  readonly kind:
    | "general"
    | "number"
    | "date"
    | "time"
    | "date_time"
    | "duration"
    | "text";
}

export interface Cell {
  readonly address: string;
  readonly formula: string | null;
  readonly sourceValue: CellValue;
  readonly sourceValueState: "literal" | "saved" | "missing" | "invalid";
  readonly calculated: CalculationResult | null;
  readonly numberFormat: NumberFormat;
  /** With `displayText`: the text the cell shows; absent when its display is not established. */
  readonly displayText?: string;
}

export interface RangePage {
  readonly schemaVersion: number;
  readonly sheet: string;
  readonly start: string;
  readonly end: string;
  readonly totalCells: number;
  readonly offset: number;
  readonly nextOffset: number | null;
  /** Full cell objects; empty when the read asked for `valuesOnly` or `compact`. */
  readonly cells: readonly Cell[];
  /** With `valuesOnly`: each returned cell's address, value, and with `displayText` its text. */
  readonly values?: readonly {
    readonly address: string;
    readonly value: RangeValue;
    readonly displayText?: string;
  }[];
  /**
   * With `compact`: the page's values grouped by worksheet row; only the first row can start
   * after the range's first column.
   */
  readonly rows?: readonly (readonly RangeValue[])[];
  /** With `compact` and `displayText`: each value's display text, shaped as `rows`. */
  readonly displayRows?: readonly (readonly (string | null)[])[];
}

/** Optional forms of a range page; offset and limit always count positions of the range. */
export interface RangeReadOptions {
  readonly offset?: number;
  readonly limit?: number;
  /** Leaves out empty cells; in the compact form only each row's trailing empty cells. */
  readonly omitEmpty?: boolean;
  readonly valuesOnly?: boolean;
  readonly compact?: boolean;
  /** Largest serialized page in bytes; the page is then the longest prefix that fits. */
  readonly maxBytes?: number;
  /**
   * Adds each cell's display text: its value rendered with its number format, in the workbook's
   * date system and the current calculation's locale.
   */
  readonly displayText?: boolean;
}

export type Color =
  | { readonly kind: "argb"; readonly argb: string; readonly tint: number }
  | { readonly kind: "theme" | "indexed"; readonly index: number; readonly tint: number }
  | { readonly kind: "automatic"; readonly tint: number };

export type ColorInput =
  | { readonly kind: "argb"; readonly argb: string; readonly tint?: number }
  | { readonly kind: "theme" | "indexed"; readonly index: number; readonly tint?: number }
  | { readonly kind: "automatic"; readonly tint?: number };

export type FontUnderline =
  | "none"
  | "single"
  | "double"
  | "singleAccounting"
  | "doubleAccounting";

export type FillPattern =
  | "none"
  | "solid"
  | "mediumGray"
  | "darkGray"
  | "lightGray"
  | "darkHorizontal"
  | "darkVertical"
  | "darkDown"
  | "darkUp"
  | "darkGrid"
  | "darkTrellis"
  | "lightHorizontal"
  | "lightVertical"
  | "lightDown"
  | "lightUp"
  | "lightGrid"
  | "lightTrellis"
  | "gray125"
  | "gray0625";

export type BorderStyle =
  | "none"
  | "thin"
  | "medium"
  | "dashed"
  | "dotted"
  | "thick"
  | "double"
  | "hair"
  | "mediumDashed"
  | "dashDot"
  | "mediumDashDot"
  | "dashDotDot"
  | "mediumDashDotDot"
  | "slantDashDot";

export type HorizontalAlignment =
  | "general"
  | "left"
  | "center"
  | "right"
  | "fill"
  | "justify"
  | "centerContinuous"
  | "distributed";

export type VerticalAlignment = "top" | "center" | "bottom" | "justify" | "distributed";

export interface Font {
  readonly name: string | null;
  readonly size: number | null;
  readonly bold: boolean;
  readonly italic: boolean;
  readonly underline: FontUnderline;
  readonly strike: boolean;
  readonly color: Color | null;
}

export type Fill =
  | {
      readonly kind: "pattern";
      readonly pattern: FillPattern;
      readonly foreground: Color | null;
      readonly background: Color | null;
    }
  | { readonly kind: "gradient" };

export interface BorderEdge {
  readonly style: BorderStyle;
  readonly color: Color | null;
}

export interface Border {
  readonly left: BorderEdge;
  readonly right: BorderEdge;
  readonly top: BorderEdge;
  readonly bottom: BorderEdge;
  readonly diagonal: BorderEdge;
  readonly diagonalUp: boolean;
  readonly diagonalDown: boolean;
}

export interface Alignment {
  readonly horizontal: HorizontalAlignment;
  readonly vertical: VerticalAlignment;
  readonly wrapText: boolean;
  readonly shrinkToFit: boolean;
  readonly indent: number;
  readonly textRotation: number;
}

export interface CellFormat {
  readonly font: Font;
  readonly fill: Fill;
  readonly border: Border;
  readonly alignment: Alignment;
}

export interface CellFormatPage {
  readonly schemaVersion: number;
  readonly sheet: string;
  readonly start: string;
  readonly end: string;
  readonly totalCells: number;
  readonly offset: number;
  readonly nextOffset: number | null;
  readonly cells: readonly { readonly address: string; readonly format: CellFormat }[];
  readonly columnWidths: readonly {
    readonly first: number;
    readonly last: number;
    readonly width: number;
  }[];
  readonly rowHeights: readonly { readonly row: number; readonly height: number }[];
}

export interface BorderEdgeInput {
  readonly style: BorderStyle;
  /** Omitted or `null` leaves the line color unset, as an edit inverse writes it. */
  readonly color?: ColorInput | null;
}

/**
 * Sets properties of one cell's format. `font`, `border`, and `alignment` set only the properties
 * they give and keep the cell's others; a font `name`, `size`, or `color` of `null` removes it, and
 * a border line replaces its style and color together. `fill` replaces the whole fill.
 */
export interface CellFormatChange {
  readonly kind: "setCellFormat";
  readonly sheet: string;
  readonly address: string;
  readonly font?: {
    readonly name?: string | null;
    readonly size?: number | null;
    readonly bold?: boolean;
    readonly italic?: boolean;
    readonly underline?: FontUnderline;
    readonly strike?: boolean;
    readonly color?: ColorInput | null;
  };
  readonly fill?: {
    readonly pattern: FillPattern;
    /** Omitted or `null` leaves the color unset, as an edit inverse writes it. */
    readonly foreground?: ColorInput | null;
    readonly background?: ColorInput | null;
  };
  readonly border?: {
    readonly left?: BorderEdgeInput;
    readonly right?: BorderEdgeInput;
    readonly top?: BorderEdgeInput;
    readonly bottom?: BorderEdgeInput;
    readonly diagonal?: BorderEdgeInput;
    readonly diagonalUp?: boolean;
    readonly diagonalDown?: boolean;
  };
  readonly alignment?: {
    readonly horizontal?: HorizontalAlignment;
    readonly vertical?: VerticalAlignment;
    readonly wrapText?: boolean;
    readonly shrinkToFit?: boolean;
    readonly indent?: number;
    readonly textRotation?: number;
  };
}

export interface SheetPageOptions {
  readonly offset?: number;
  readonly limit?: number;
}

export interface DataValidation {
  /** Ranges in `sqref` order; a one-cell range is a single address. */
  readonly ranges: readonly string[];
  readonly validationType:
    | "none"
    | "whole"
    | "decimal"
    | "list"
    | "date"
    | "time"
    | "textLength"
    | "custom";
  readonly operator:
    | "between"
    | "notBetween"
    | "equal"
    | "notEqual"
    | "lessThan"
    | "lessThanOrEqual"
    | "greaterThan"
    | "greaterThanOrEqual";
  /** Stored formula text without a leading `=`. */
  readonly formula1: string | null;
  readonly formula2: string | null;
  readonly allowBlank: boolean;
  /** Whether a list rule shows its in-cell dropdown (OOXML stores the inverse). */
  readonly inCellDropdown: boolean;
  readonly showInputMessage: boolean;
  readonly showErrorMessage: boolean;
  readonly errorStyle: "stop" | "warning" | "information";
  readonly errorTitle: string | null;
  readonly errorMessage: string | null;
  readonly promptTitle: string | null;
  readonly promptMessage: string | null;
}

/** Where and why a checked formula does not parse. */
export interface FormulaParseError {
  /** Stable code, such as `formula.parse.unexpected_end`. */
  readonly code: string;
  readonly message: string;
  /** UTF-16 offset in the formula, leading `=` included, where the failing text begins. */
  readonly startUtf16: number;
  /** UTF-16 offset where the failing text ends; equal to the start at the end of the formula. */
  readonly endUtf16: number;
  /** The exceeded calculation limit for `formula.parse.resource_limit_exceeded`. */
  readonly limit: string | null;
}

export interface FormulaCheckFunction {
  /** Canonical uppercase name without storage prefixes such as `_xlfn.`. */
  readonly name: string;
  readonly supported: boolean;
}

export interface FormulaCheckReference {
  readonly kind: "area" | "name" | "table" | "external";
  /** The reference as the formula stores it, sheet qualifier included. */
  readonly text: string;
  /** Its qualifier, or for an unqualified area the checked sheet. */
  readonly sheet: string | null;
  /** The last sheet of a 3-D reference. */
  readonly endSheet: string | null;
}

/** Whether a formula parses and, when it does, what it calls and refers to. */
export interface FormulaCheck {
  readonly schemaVersion: number;
  readonly parses: boolean;
  readonly parseError: FormulaParseError | null;
  readonly functions: readonly FormulaCheckFunction[];
  /** Distinct references in written order; `LET` and `LAMBDA` locals are not references. */
  readonly references: readonly FormulaCheckReference[];
}

/** One workbook or sheet-local defined name, in the shape `setDefinedName` takes. */
export interface DefinedName {
  readonly name: string;
  /** Sheet the name is local to, or `null` for a workbook-level name. */
  readonly scopeSheet: string | null;
  /** Formula with a leading `=` in its stored spelling, which `setDefinedName` reads back. */
  readonly formula: string;
  readonly hidden: boolean;
}

export interface DefinedNamePage {
  readonly schemaVersion: number;
  readonly total: number;
  readonly offset: number;
  readonly nextOffset: number | null;
  readonly entries: readonly DefinedName[];
}

export interface DiagnosticLocation {
  /** Package part or other source unit, such as `xl/workbook.xml`. */
  readonly source: string;
  readonly sheetId: number | null;
  /** Current name of the sheet, or `null` when the workbook no longer has it. */
  readonly sheetName: string | null;
  readonly cell: string | null;
  readonly byteOffset: number | null;
}

/** A compatibility or capability diagnostic, separate from cell values. */
export interface Diagnostic {
  /** Stable lowercase dotted code, such as `xlsx.external_links`. */
  readonly code: string;
  readonly severity: "info" | "warning" | "error";
  readonly message: string;
  readonly location: DiagnosticLocation | null;
}

export interface DiagnosticPage {
  readonly schemaVersion: number;
  readonly total: number;
  readonly offset: number;
  readonly nextOffset: number | null;
  readonly entries: readonly Diagnostic[];
}

export interface Hyperlink {
  /** Covered cells; a one-cell range is a single address. */
  readonly range: string;
  /** External target from the worksheet relationship. */
  readonly target: string | null;
  /** Place in this workbook, or with a target a place inside the target document. */
  readonly location: string | null;
  readonly display: string | null;
  readonly tooltip: string | null;
}

export interface HyperlinkPage {
  readonly schemaVersion: number;
  readonly sheet: string;
  readonly total: number;
  readonly offset: number;
  readonly nextOffset: number | null;
  readonly entries: readonly Hyperlink[];
}

export interface Comment {
  readonly address: string;
  readonly author: string | null;
  /** Plain text of every run. */
  readonly text: string;
  /** The other comments of an Excel 365 comment thread in order; absent for a note. */
  readonly replies?: readonly CommentReply[];
}

export interface CommentReply {
  readonly author: string | null;
  readonly text: string;
}

export interface CommentPage {
  readonly schemaVersion: number;
  readonly sheet: string;
  readonly total: number;
  readonly offset: number;
  readonly nextOffset: number | null;
  readonly entries: readonly Comment[];
}

export interface DataValidationPage {
  readonly schemaVersion: number;
  readonly sheet: string;
  readonly total: number;
  readonly offset: number;
  readonly nextOffset: number | null;
  readonly entries: readonly DataValidation[];
}

export interface DefinedNameSheetSpan {
  readonly startSheetId: number;
  readonly startSheetName: string;
  readonly endSheetId: number;
  readonly endSheetName: string;
}

export type DefinedNameReferenceArea =
  | {
      readonly kind: "rectangular";
      readonly sheetId: number;
      readonly sheetName: string;
      readonly range: string;
    }
  | {
      readonly kind: "threeDimensional";
      readonly sheetSpan: DefinedNameSheetSpan;
      readonly range: string;
    };

export type DefinedNameInspectionResult =
  | {
      readonly kind: "rectangular";
      readonly sheetId: number;
      readonly sheetName: string;
      readonly range: string;
    }
  | {
      readonly kind: "threeDimensional";
      readonly sheetSpan: DefinedNameSheetSpan;
      readonly range: string;
    }
  | {
      readonly kind: "nonRectangular";
      readonly areas: readonly DefinedNameReferenceArea[];
    }
  | { readonly kind: "emptyReference" }
  | {
      readonly kind: "dynamicFormula";
      readonly dynamicKind: "offset" | "indirect" | "spill" | "mixed";
      readonly formula: string;
    }
  | { readonly kind: "constant"; readonly formula: string }
  | {
      readonly kind: "externalReference";
      readonly locator: string | null;
      readonly workbook: string;
      readonly sheet: string | null;
      readonly sheetEnd: string | null;
      readonly targetKind:
        | "reference"
        | "defined_name"
        | "structured_reference";
      readonly targetText: string;
    }
  | {
      readonly kind: "invalid";
      readonly reason:
        | "parse_error"
        | "circular_reference"
        | "unresolved_name"
        | "invalid_reference";
      readonly detail: string | null;
    }
  | {
      readonly kind: "unsupported";
      readonly reason:
        | "non_reference_expression"
        | "context_dependent"
        | "unsupported_expression";
      readonly detail: string | null;
    }
  | { readonly kind: "notFound" };

export interface DefinedNameInspection {
  readonly schemaVersion: number;
  readonly result: DefinedNameInspectionResult;
}

export interface TableColumn {
  readonly id: number;
  readonly name: string;
  readonly totalsRowFunction: string | null;
}

export interface TableSummary {
  readonly id: number;
  readonly name: string;
  readonly displayName: string;
  readonly range: string;
  readonly headerRowCount: number;
  readonly totalsRowCount: number;
  readonly columns: readonly TableColumn[];
}

export interface SheetSummary {
  readonly id: number;
  readonly name: string;
  readonly visibility: "visible" | "hidden" | "very_hidden";
  readonly cellCount: number;
  readonly usedRange: string | null;
  readonly mergedRanges: readonly string[];
  readonly tables: readonly TableSummary[];
  readonly autoFilter: string | null;
  /**
   * Zero-based `filterColumn` ids of the sheet autoFilter that declare a filter condition; absent
   * when none does.
   */
  readonly autoFilterFilteredColumns?: readonly number[];
  /**
   * Hidden rows as ascending A1 row ranges such as `2:4`, including rows a filter hides; absent
   * when the sheet hides no row.
   */
  readonly hiddenRows?: readonly string[];
  /** Frozen rows and columns of the default view; absent when the sheet has none. */
  readonly frozenPane?: FrozenPane;
  /** The tab color; absent when the sheet has none. */
  readonly tabColor?: Color;
  /** Hidden columns as ascending A1 column ranges such as `D:F`; absent when none. */
  readonly hiddenColumns?: readonly string[];
  /** Rows in an outline group or summarizing a collapsed one; absent when none. */
  readonly rowOutlines?: readonly OutlineSpan[];
  /** Columns in an outline group or summarizing a collapsed one; absent when none. */
  readonly columnOutlines?: readonly OutlineSpan[];
}

/** An inclusive span of one-based rows or columns sharing an outline level and collapsed flag. */
export interface OutlineSpan {
  readonly first: number;
  readonly last: number;
  readonly level: number;
  readonly collapsed: boolean;
}

export interface Precedent {
  readonly sheetId: number;
  readonly sheetName: string;
  /** The rectangle in A1 notation; one cell is a single address. */
  readonly range: string;
  /**
   * `value` for the cells' values, `spill` for the spill range anchored at the cell (`A1#`),
   * `formula_text` for its formula, or `value_dependent` for the cells a reference end that moves
   * with values can reach.
   */
  readonly kind: "value" | "spill" | "formula_text" | "value_dependent";
}

export interface PrecedentPage {
  readonly schemaVersion: number;
  readonly cell: CellReference;
  /** Whether the formula's references depend on values, as `INDIRECT` and `OFFSET` do. */
  readonly dynamic: boolean;
  readonly total: number;
  readonly offset: number;
  readonly nextOffset: number | null;
  readonly entries: readonly Precedent[];
}

export interface Dependent {
  readonly cell: CellReference;
  /** Whether the formula's references depend on values, so it may stop reading the cell. */
  readonly dynamic: boolean;
}

export interface DependentPage {
  readonly schemaVersion: number;
  readonly cell: CellReference;
  /** Formulas with value-dependent references that could read the cell after a value changes. */
  readonly unlistedDynamicFormulas: number;
  readonly total: number;
  readonly offset: number;
  readonly nextOffset: number | null;
  readonly entries: readonly Dependent[];
}

export interface FrozenPane {
  readonly rows: number;
  readonly columns: number;
}

export type PhoneticType = "halfwidthKatakana" | "fullwidthKatakana" | "Hiragana" | "noConversion";
export type PhoneticAlignment = "noControl" | "left" | "center" | "distributed";

/** A phonetic run over a half-open range of the cell text, in UTF-16 code units. */
export interface PhoneticRun {
  readonly startUtf16: number;
  readonly endUtf16: number;
  readonly text: string;
}

export interface PhoneticProperties {
  readonly fontId: number;
  readonly phoneticType: PhoneticType | null;
  readonly alignment: PhoneticAlignment | null;
}

export interface PhoneticCell {
  readonly address: string;
  readonly runs: readonly PhoneticRun[];
  readonly properties: PhoneticProperties | null;
  /** Whether the phonetic text is shown, resolved from the cell, row, and column. */
  readonly visible: boolean;
}

export interface PhoneticPage {
  readonly schemaVersion: number;
  readonly sheet: string;
  readonly total: number;
  readonly offset: number;
  readonly nextOffset: number | null;
  readonly entries: readonly PhoneticCell[];
}

export interface WorkbookFingerprint {
  readonly schemaVersion: number;
  readonly digestHex: string;
}

export interface WorkbookSummary {
  readonly schemaVersion: number;
  readonly semanticRevision: bigint;
  readonly fingerprint: WorkbookFingerprint;
  readonly documentBacked: boolean;
  readonly documentKind: "xlsx" | "xlsm" | "new_xlsx" | "open_xml";
  readonly dateSystem: "excel_1900" | "excel_1904";
  readonly diagnosticCount: number;
  /** Whether the package asks the app to recalculate on open; saved results may be placeholders. */
  readonly fullCalculationOnLoad: boolean | null;
  readonly sheets: readonly SheetSummary[];
}

/** Calculation resource limits to change; each omitted limit keeps its default. */
export interface CalculationLimitOptions {
  readonly maxFormulaTokens?: number;
  readonly maxFormulaSourceBytes?: number;
  readonly maxFormulaAstNodes?: number;
  readonly maxFormulaNestingDepth?: number;
  readonly maxDependencyEdges?: number;
  readonly maxReferenceAreas?: number;
  readonly maxArrayCells?: number;
  readonly maxTextLength?: number;
  readonly maxFunctionIterations?: number;
  readonly maxLetBindings?: number;
  readonly maxLambdaDepth?: number;
  readonly maxLambdaInvocations?: number;
}

/** Package write limits to change when saving; each omitted limit keeps its core default. */
export interface WriteLimitOptions {
  readonly maxOutputArchiveBytes?: number;
  readonly maxEntries?: number;
  readonly maxEntryUncompressedBytes?: number;
  readonly maxTotalUncompressedBytes?: number;
  readonly maxRewrittenXmlBytes?: number;
  readonly maxXmlDepth?: number;
  readonly maxEditedSheets?: number;
  readonly maxEditedCells?: number;
  readonly maxMaterializedFormulaCells?: number;
  readonly maxMaterializedSpillCells?: number;
  readonly maxSharedStrings?: number;
  readonly maxSharedStringBytes?: number;
  readonly maxRelationships?: number;
  readonly maxContentTypes?: number;
  readonly maxTemporaryStorageBytes?: number;
  readonly maxVerificationReadBytes?: number;
  readonly maxPhoneticRunsPerCell?: number;
  readonly maxTotalPhoneticRuns?: number;
  readonly maxAnnotatedCells?: number;
  readonly maxPhoneticTextBytes?: number;
  readonly maxTotalPhoneticTextBytes?: number;
}

/** Package and semantic read limits to change; each omitted limit keeps its default. */
export interface ReadLimitOptions {
  readonly maxArchiveBytes?: number;
  readonly maxEntries?: number;
  readonly maxEntryUncompressedBytes?: number;
  readonly maxTotalUncompressedBytes?: number;
  readonly maxCompressionRatio?: number;
  readonly maxXmlDepth?: number;
  readonly maxXmlAttributes?: number;
  readonly maxSheets?: number;
  readonly maxCellsPerSheet?: number;
  readonly maxTotalCells?: number;
  readonly maxSharedStrings?: number;
  readonly maxSharedStringBytes?: number;
  readonly maxTotalSharedStringBytes?: number;
  readonly maxTotalCellTextBytes?: number;
  readonly maxDefinedNames?: number;
  readonly maxFormulaBytes?: number;
  readonly maxTotalFormulaBytes?: number;
  readonly maxMergedRanges?: number;
  readonly maxTables?: number;
  readonly maxTableColumns?: number;
  readonly maxTableNameBytes?: number;
  readonly maxTableFilterItems?: number;
  readonly maxTableFilterTextBytes?: number;
  readonly maxPhoneticRunsPerItem?: number;
  readonly maxTotalPhoneticRuns?: number;
  readonly maxAnnotatedCells?: number;
  readonly maxPhoneticTextBytes?: number;
  readonly maxTotalPhoneticTextBytes?: number;
}

export interface OpenOptions {
  readonly readLimits?: ReadLimitOptions;
}

export type LocaleTag = "en-US" | "ko-KR";

export interface LocaleProfile {
  readonly locale: LocaleTag;
  readonly displayLanguage?: LocaleTag;
}

export interface CalculationOptions {
  readonly todaySerial?: number;
  readonly nowSerial?: number;
  /**
   * Seed for `RAND()`, `RANDBETWEEN()`, and `RANDARRAY()`: an integer from 0 through 2^32 - 1.
   * The generator is deterministic and not cryptographically secure.
   */
  readonly randomSeed?: number;
  /**
   * Locale conventions: `{ locale: "ko-KR" }` writes `DOLLAR` in won, reads `₩5` but not `$5` or
   * `1/15/2024` as a number, counts Hangul as two bytes in `LENB` and the other byte functions,
   * and labels `GROUPBY` and `PIVOTBY` totals `합계`; `displayLanguage` sets the labels apart.
   * Omitted selects en-US.
   */
  readonly localeProfile?: LocaleProfile;
  readonly arithmeticSemantics?: "excel_near_zero" | "ieee_754";
  readonly financialSolverSemantics?:
    | "excel_iteration_budget"
    | "extended_search";
  readonly calculationLimits?: CalculationLimitOptions;
  /**
   * Cancels the calculation cooperatively when aborted: the Promise rejects with the
   * calculation's cancellation error, `session.cancelled` or, for `calculateTargets`,
   * `calculation.target.cancelled`. An already aborted signal cancels before calculating.
   */
  readonly signal?: AbortSignal;
  /**
   * Milliseconds after which the calculation stops and the Promise rejects with its cancellation
   * error, as an aborted `signal` does.
   */
  readonly timeoutMs?: number;
}

export interface CalculationReport {
  readonly schemaVersion: number;
  readonly semanticRevision: bigint;
  readonly formulaCount: number;
  readonly valueCount: number;
  readonly unavailableCount: number;
  readonly materializedCellCount: number;
}

export type RecalculationMode = "auto" | "incremental" | "full";
export type CalculationExecutionMode = "incremental" | "full";
export type CalculationDecisionReason =
  | "initial_calculation"
  | "full_requested"
  | "incremental_requested"
  | "dirty_subset"
  | "no_dirty_formulas"
  | "topology_changed"
  | "options_changed"
  | "dynamic_topology"
  | "dirty_set_covers_workbook"
  | "unknown";

export interface RecalculationOptions extends CalculationOptions {
  readonly mode?: RecalculationMode;
}

export interface CellReference {
  readonly sheetId: number;
  readonly sheetName: string;
  readonly address: string;
}

export type WritableCellValue = Exclude<CellValue, { readonly kind: "unsupported" }>;

/**
 * A cell's value in a rectangle read: its current calculated result when the workbook has
 * calculated the current revision, otherwise its literal or saved value.
 */
export type RangeValue = CellValue | Extract<CalculationResult, { readonly kind: "unavailable" }>;

export type NumberFormatKind =
  | "general"
  | "number"
  | "date"
  | "time"
  | "date_time"
  | "duration"
  | "text";

export type SheetVisibility = "visible" | "hidden" | "very_hidden";

export type WorkbookChange =
  | {
      readonly kind: "setValue";
      readonly sheet: string;
      readonly address: string;
      readonly value: WritableCellValue;
    }
  | {
      readonly kind: "setFormula";
      readonly sheet: string;
      readonly address: string;
      readonly formula: string;
      readonly dynamicRange?: string | null;
      /** A dynamic-array formula without a known spill range, as an edit inverse restores one. */
      readonly dynamicArray?: boolean;
    }
  | {
      readonly kind: "clearCell";
      readonly sheet: string;
      readonly address: string;
    }
  | {
      readonly kind: "setNumberFormat";
      readonly sheet: string;
      readonly address: string;
      readonly id: number;
      readonly code?: string | null;
      readonly formatKind: NumberFormatKind;
    }
  | { readonly kind: "addSheet"; readonly name: string }
  | {
      readonly kind: "renameSheet";
      readonly sheet: string;
      readonly newName: string;
    }
  | { readonly kind: "deleteSheet"; readonly sheet: string }
  | {
      /** Moves a sheet to a zero-based tab position, counted after the move. */
      readonly kind: "moveSheet";
      readonly sheet: string;
      readonly position: number;
    }
  | {
      /**
       * Copies a sheet to a zero-based tab position as `Name (2)` or the next free number,
       * which later changes in the batch can name.
       */
      readonly kind: "copySheet";
      readonly sheet: string;
      readonly position: number;
    }
  | {
      readonly kind: "setSheetVisibility";
      readonly sheet: string;
      readonly visibility: SheetVisibility;
    }
  | {
      /** Creates or changes the sheet-level autoFilter; an omitted or `null` range removes it. */
      readonly kind: "setSheetAutoFilter";
      readonly sheet: string;
      readonly range?: string | null;
    }
  | {
      readonly kind: "setDefinedName";
      readonly name: string;
      readonly scopeSheet?: string | null;
      readonly formula: string;
      readonly hidden: boolean;
    }
  | {
      readonly kind: "removeDefinedName";
      readonly name: string;
      readonly scopeSheet?: string | null;
    }
  | {
      readonly kind: "renameDefinedName";
      readonly name: string;
      readonly scopeSheet?: string | null;
      readonly newName: string;
    }
  | {
      /** Inserts `count` empty rows before one-based `row`; references follow the moved cells. */
      readonly kind: "insertRows";
      readonly sheet: string;
      readonly row: number;
      readonly count: number;
    }
  | {
      /** Deletes rows `first` through `last`; references to their cells become `#REF!`. */
      readonly kind: "deleteRows";
      readonly sheet: string;
      readonly first: number;
      readonly last: number;
    }
  | {
      readonly kind: "insertColumns";
      readonly sheet: string;
      readonly column: number;
      readonly count: number;
    }
  | {
      readonly kind: "deleteColumns";
      readonly sheet: string;
      readonly first: number;
      readonly last: number;
    }
  | {
      /** Moves rows `first` through `last` so the first lands on `destination`. */
      readonly kind: "moveRows";
      readonly sheet: string;
      readonly first: number;
      readonly last: number;
      readonly destination: number;
    }
  | {
      readonly kind: "moveColumns";
      readonly sheet: string;
      readonly first: number;
      readonly last: number;
      readonly destination: number;
    }
  | {
      /** Cuts the A1 `source` range and pastes it with its top-left cell at `destination`. */
      readonly kind: "moveRange";
      readonly sheet: string;
      readonly source: string;
      readonly destination: string;
    }
  | {
      /**
       * Copies the A1 `source` range onto `destination`, on `destinationSheet` or the same sheet,
       * which repeats it a whole number of times; relative references shift.
       */
      readonly kind: "copyRange";
      readonly sheet: string;
      readonly source: string;
      readonly destinationSheet?: string | null;
      readonly destination: string;
    }
  | {
      readonly kind: "setDateSystem";
      readonly dateSystem: "excel_1900" | "excel_1904";
    }
  | {
      readonly kind: "setCalculationHints";
      readonly mode?:
        | "automatic"
        | "automatic_except_data_tables"
        | "manual"
        | null;
      readonly calculationId?: number | null;
      readonly fullCalculationOnLoad?: boolean | null;
      readonly forceFullCalculation?: boolean | null;
      readonly iterativeCalculation?: boolean | null;
    };

export type WorkbookChangeV2 =
  | WorkbookChange
  | {
      readonly kind: "renameTable";
      readonly tableId: number;
      readonly newDisplayName: string;
    }
  | {
      readonly kind: "renameTableColumn";
      readonly tableId: number;
      readonly columnId: number;
      readonly newName: string;
    }
  | {
      readonly kind: "resizeTableRows";
      readonly tableId: number;
      readonly firstDataRow: number;
      readonly lastDataRow: number;
    }
  | {
      /**
       * Creates a table whose header is the range's first row, named `name` or `Table` and the
       * next number; the receipt's `changedTableIds` holds its ID.
       */
      readonly kind: "createTable";
      readonly sheet: string;
      readonly range: string;
      readonly name?: string | null;
    }
  | {
      /** Grows or shrinks a table by rows and columns; its header row stays. */
      readonly kind: "setTableRange";
      readonly tableId: number;
      readonly range: string;
    }
  | { readonly kind: "convertTableToRange"; readonly tableId: number }
  | {
      readonly kind: "widenTableColumns";
      readonly tableId: number;
      /** New full table range, which keeps the current rows and contains the current range. */
      readonly range: string;
    }
  | {
      readonly kind: "widenSheetAutoFilter";
      readonly sheet: string;
      /** New filter range, which keeps the current rows and contains the current range. */
      readonly range: string;
    }
  | {
      readonly kind: "setFrozenPane";
      readonly sheet: string;
      /** Zero rows and columns clear the pane. */
      readonly rows: number;
      readonly columns: number;
    }
  | {
      readonly kind: "setPhonetics";
      readonly sheet: string;
      readonly address: string;
      readonly runs: readonly PhoneticRun[];
      /** Whether the phonetic text is shown; omitted shows it. */
      readonly visible?: boolean;
      readonly properties?: {
        /** Only `0` is accepted. */
        readonly fontId?: number;
        readonly phoneticType?: PhoneticType;
        readonly alignment?: PhoneticAlignment;
      };
    }
  | { readonly kind: "clearPhonetics"; readonly sheet: string; readonly address: string }
  | CellFormatChange
  | {
      readonly kind: "setColumnWidth";
      readonly sheet: string;
      readonly first: number;
      readonly last: number;
      readonly width: number | null;
    }
  | {
      readonly kind: "setRowHeight";
      readonly sheet: string;
      readonly row: number;
      readonly height: number | null;
    }
  | {
      /** Applies a rule to its ranges; the cells leave every other rule. */
      readonly kind: "setDataValidation";
      readonly sheet: string;
      readonly rule: DataValidation;
    }
  | {
      /** Takes the cells of the ranges out of every rule, as Excel's Clear All does. */
      readonly kind: "clearDataValidations";
      readonly sheet: string;
      readonly ranges: readonly string[];
    }
  | {
      /** Removes the rule at a zero-based index, counted after the batch's earlier changes. */
      readonly kind: "removeDataValidation";
      readonly sheet: string;
      readonly index: number;
    }
  | {
      /** Replaces the sheet's whole list of rules, in order. */
      readonly kind: "setDataValidations";
      readonly sheet: string;
      readonly rules: readonly DataValidation[];
    }
  | {
      /** Clears the contents, the formats, or both of every cell in a range. */
      readonly kind: "clearRange";
      readonly sheet: string;
      readonly range: string;
      readonly content: "contents" | "formats" | "all";
    }
  | {
      /**
       * Merges a range, keeping only its top-left value; refused over another merged range, a
       * table, an array formula, or a spill range.
       */
      readonly kind: "mergeCells";
      readonly sheet: string;
      readonly range: string;
    }
  | {
      /** Unmerges every merged range overlapping a range. */
      readonly kind: "unmergeCells";
      readonly sheet: string;
      readonly range: string;
    }
  | {
      /** Hides or shows rows or columns; SUBTOTAL and AGGREGATE skip hidden rows. */
      readonly kind: "setRowsHidden" | "setColumnsHidden";
      readonly sheet: string;
      readonly first: number;
      readonly last: number;
      readonly hidden: boolean;
    }
  | {
      /** Sets the outline group level, 0 through 7, and collapsed flag of rows or columns. */
      readonly kind: "setRowOutline" | "setColumnOutline";
      readonly sheet: string;
      readonly first: number;
      readonly last: number;
      readonly level: number;
      readonly collapsed?: boolean;
    }
  | {
      /**
       * Sets a hyperlink over a range, replacing those it overlaps: `target` makes an external
       * link, and without one `location` names a place in the workbook.
       */
      readonly kind: "setHyperlink";
      readonly sheet: string;
      readonly range: string;
      readonly target?: string | null;
      readonly location?: string | null;
      readonly display?: string | null;
      readonly tooltip?: string | null;
    }
  | { readonly kind: "clearHyperlinks"; readonly sheet: string; readonly range: string }
  | {
      /** Sets a note on a cell; a cell holding a threaded comment is refused. */
      readonly kind: "setComment";
      readonly sheet: string;
      readonly address: string;
      readonly text: string;
      readonly author?: string | null;
    }
  | { readonly kind: "clearComment"; readonly sheet: string; readonly address: string }
  | {
      readonly kind: "setTabColor";
      readonly sheet: string;
      readonly color: ColorInput | null;
    };

export interface EditReceipt {
  readonly schemaVersion: number;
  readonly baseRevision: bigint;
  readonly resultRevision: bigint;
  readonly appliedChangeCount: number;
  readonly changedCells: readonly CellReference[];
  readonly calculationChangedCells: readonly CellReference[];
  readonly createdSheetIds: readonly number[];
  readonly topologyChanged: boolean;
  readonly calculationMetadataChanged: boolean;
  /**
   * The `applyChangesV2` changes that undo the batch when applied as one batch, and what they
   * cannot bring back. Absent when the batch holds only changes whose old values can be read
   * beforehand, such as cell values and formats, and when no changes can undo it.
   */
  readonly inverse?: EditInverse;
}

export interface EditInverse {
  readonly changes: readonly WorkbookChangeV2[];
  readonly unrestored: readonly UnrestoredContent[];
}

export interface UnrestoredContent {
  readonly kind:
    | "merged_ranges"
    | "data_validations"
    | "hyperlinks"
    | "comments"
    | "hidden_rows"
    | "auto_filter"
    | "frozen_pane"
    | "phonetics"
    | "cell_formats"
    | "formula_containers"
    | "table"
    | "preserved_content"
    | "sheet";
  readonly sheet: string | null;
  readonly tableId: number | null;
}

export interface EditReceiptV2 extends EditReceipt {
  readonly changedTableIds: readonly number[];
}

export interface CalculationDeltaCell {
  readonly cell: CellReference;
  readonly origin:
    | "direct_formula"
    | "legacy_array"
    | "dynamic_spill"
    | "unknown";
  readonly anchor: CellReference | null;
  readonly range: string | null;
  readonly result: CalculationResult;
}

export interface CalculationDelta {
  readonly schemaVersion: number;
  readonly cursor: bigint;
  readonly baseRevision: bigint;
  readonly resultRevision: bigint;
  readonly mode: CalculationExecutionMode;
  readonly reason: CalculationDecisionReason;
  readonly dirtyCount: number;
  readonly evaluatedCount: number;
  readonly parsedFormulaCount: number;
  readonly changedCells: readonly CalculationDeltaCell[];
  readonly removedMaterializedCells: readonly CellReference[];
}

export interface CalculationDeltaPage {
  readonly schemaVersion: number;
  readonly requestedCursor: bigint;
  readonly nextCursor: bigint | null;
  readonly deltas: readonly CalculationDelta[];
}

export interface FunctionUsageEntry {
  readonly name: string;
  readonly supported: boolean;
  /** Static call count; 18446744073709551615n means at least that many. */
  readonly callCount: bigint;
  readonly formulaCount: number;
  readonly sampleCells: readonly CellReference[];
}

export interface CapabilityEntry {
  readonly cell: CellReference;
  readonly supported: boolean;
  readonly issueCodes: readonly string[];
}

export interface CapabilityPage {
  readonly schemaVersion: number;
  readonly formulaCount: number;
  readonly supportedCount: number;
  readonly offset: number;
  readonly nextOffset: number | null;
  readonly entries: readonly CapabilityEntry[];
}

export interface CapabilityScanOptions {
  readonly offset?: number;
  readonly limit?: number;
  readonly todaySerial?: number;
  readonly nowSerial?: number;
}

export interface FunctionUsageReport {
  readonly schemaVersion: number;
  readonly formulaCount: number;
  readonly parsedFormulaCount: number;
  readonly unparsedFormulaCount: number;
  readonly entries: readonly FunctionUsageEntry[];
}

export interface WriteOptions {
  readonly invalidateUnavailable?: boolean;
  /** Package write limits; each omitted limit keeps its core default. */
  readonly writeLimits?: WriteLimitOptions;
}

export interface SaveOptions extends WriteOptions {
  readonly replaceExisting?: boolean;
}

export interface EditSaveOptions extends EditBytesOptions {
  readonly replaceExisting?: boolean;
}

export interface EditBytesOptions {
  /** Package write limits; each omitted limit keeps its core default. */
  readonly writeLimits?: WriteLimitOptions;
  /**
   * Marks the file whose saved results are as current as those of the file the workbook was
   * opened from, so that `uncalculablePrecedents: "saved_result"` takes them after the file is
   * opened again, while it still matches the mark.
   */
  readonly savedResultMark?: boolean;
}

export interface EditWriteReport {
  readonly schemaVersion: number;
  /** Formulas the edits can affect; their saved results were removed for the app to recalculate. */
  readonly affectedFormulas: readonly CellReference[];
  readonly requestsHostRecalculation: boolean;
  readonly changedParts: readonly string[];
  readonly removedParts: readonly string[];
  readonly inputSha256: string;
  readonly outputSha256: string;
}

export interface WriteReport {
  readonly schemaVersion: number;
  readonly complete: boolean;
  readonly policy: "require_complete" | "invalidate_unavailable" | "unknown";
  readonly materializedCount: number;
  readonly invalidatedCells: readonly CellReference[];
  readonly changedParts: readonly string[];
  readonly removedParts: readonly string[];
  readonly diagnosticCount: number;
  /** The first write diagnostics, at most 100, in the order the write reported them. */
  readonly diagnostics: readonly Diagnostic[];
  /** Whether `diagnostics` leaves out some of the `diagnosticCount` diagnostics. */
  readonly diagnosticsTruncated: boolean;
  readonly outputSha256: string;
}

export type TransactionDetailSection =
  | "affected"
  | "evaluated"
  | "preview_results"
  | "preview_issues"
  | "install_results";

export interface PreviewCursor {
  readonly previewId: bigint;
  readonly token: string;
}

export interface CalculationLimits {
  readonly maxFormulaTokens: number;
  readonly maxFormulaSourceBytes: number;
  readonly maxFormulaAstNodes: number;
  readonly maxFormulaNestingDepth: number;
  readonly maxDependencyEdges: number;
  readonly maxReferenceAreas: number;
  readonly maxArrayCells: number;
  readonly maxTextLength: number;
  readonly maxFunctionIterations: number;
  readonly maxLetBindings: number;
  readonly maxLambdaDepth: number;
  readonly maxLambdaInvocations: number;
}

export interface TransactionCalculationOptions {
  readonly todaySerial: number | null;
  readonly nowSerial: number | null;
  readonly randomSeed: number | null;
  /** Absent under the default `en-US` profile. */
  readonly localeProfile?: { readonly locale: LocaleTag; readonly displayLanguage: LocaleTag };
  readonly arithmeticSemantics: "excel_near_zero" | "ieee_754";
  readonly financialSolverSemantics:
    | "excel_iteration_budget"
    | "extended_search";
  readonly limits: CalculationLimits;
}

export interface ProviderIdentity {
  readonly name: string;
  readonly version: string;
}

export interface TransactionDetailCounts {
  readonly affected: number;
  readonly evaluated: number;
  readonly previewResults: number;
  readonly previewIssues: number;
  readonly installResults: number;
}

export interface MaterializedResultOrigin {
  readonly kind:
    | "direct_formula"
    | "legacy_array"
    | "dynamic_spill"
    | "unknown";
  readonly anchor: CellReference | null;
  readonly range: string | null;
}

export interface CalculationIssue {
  readonly code: string;
  readonly message: string;
  readonly detail: string | null;
  /** Calculation limit a `calculation.resource_limit_exceeded` issue exceeded. */
  readonly limit?: string;
  /** For `calculation.blocked_by_upstream`, the first direct precedent that could not calculate. */
  readonly cause?: CellReference;
  /** For `calculation.circular_reference`, the first 64 formulas of the cycle in cell order. */
  readonly cycleCells?: readonly CellReference[];
}

export type TransactionDetailItem =
  | { readonly kind: "affected"; readonly cell: CellReference; readonly cause: string }
  | { readonly kind: "evaluated"; readonly cell: CellReference }
  | {
      readonly kind: "preview_result";
      readonly cell: CellReference;
      readonly previousOrigin: MaterializedResultOrigin | null;
      readonly previousResult: CalculationResult | null;
      readonly resultOrigin: MaterializedResultOrigin | null;
      readonly result: CalculationResult | null;
    }
  | {
      readonly kind: "preview_issue";
      readonly cell: CellReference;
      readonly changeKind: "introduced" | "resolved" | "changed";
      readonly previous: CalculationIssue | null;
      readonly current: CalculationIssue | null;
    }
  | {
      readonly kind: "install_result";
      readonly cell: CellReference;
      readonly origin: MaterializedResultOrigin | null;
      readonly result: CalculationResult | null;
    }
  | { readonly kind: "unknown" };

export interface TransactionReport {
  readonly contractVersion: number;
  readonly baseRevision: bigint;
  readonly resultRevision: bigint;
  readonly baseFingerprint: WorkbookFingerprint;
  readonly resultFingerprint: WorkbookFingerprint;
  readonly inputSha256: string | null;
  readonly calculatorProvider: ProviderIdentity;
  readonly calculationOptions: TransactionCalculationOptions;
  readonly baseCalculationReused: boolean;
  readonly baseExecutionMode: string;
  readonly baseDecisionReason: string;
  readonly candidateRequestedMode: RecalculationMode;
  readonly candidateExecutionMode: string;
  readonly candidateDecisionReason: string;
  readonly editReceipt: EditReceipt;
  readonly impactCoverage: "exact" | "conservative_full";
  readonly directAffectedCount: number;
  readonly transitiveAffectedCount: number;
  readonly conservativeAffectedCount: number;
  readonly baseEvaluatedCount: number;
  readonly candidateEvaluatedCount: number;
  readonly parsedFormulaCount: number;
  readonly functionIterationCount: number;
  readonly referenceCellCount: number;
  readonly previewChangedCount: number;
  readonly previewRemovedCount: number;
  readonly introducedIssueCount: number;
  readonly resolvedIssueCount: number;
  readonly changedIssueCount: number;
  readonly installDeltaCount: number;
  readonly installedCalculationRevision: bigint | null;
  readonly installedCalculationFingerprint: WorkbookFingerprint | null;
  readonly installedCalculationOptions: TransactionCalculationOptions | null;
  readonly installDeltaBasisDiffersFromPreviewBase: boolean;
  readonly installDeltaBasisReasons: readonly string[];
  readonly detailCounts: TransactionDetailCounts;
}

export interface PreviewChanges {
  readonly schemaVersion: number;
  readonly previewId: bigint;
  readonly report: TransactionReport;
}

export interface TransactionImpactPage {
  readonly schemaVersion: number;
  readonly previewId: bigint;
  readonly section: TransactionDetailSection;
  readonly items: readonly TransactionDetailItem[];
  readonly nextCursor: PreviewCursor | null;
  readonly totalCount: number;
}

export interface WorkbookTransactionReceipt {
  readonly schemaVersion: number;
  readonly edit: EditReceipt;
  readonly calculationDelta: CalculationDelta;
  readonly baseFingerprint: WorkbookFingerprint;
  readonly resultFingerprint: WorkbookFingerprint;
}

export interface CalculationTarget {
  readonly sheet: string;
  readonly start: string;
  readonly end?: string;
}

export interface TargetCalculationLimits {
  readonly maxTargets: number;
  readonly maxResultCells: number;
  readonly maxEvaluatedCells: number;
}

/** Targeted calculation keeps the default calculation limits. */
export interface TargetCalculationOptions extends Omit<CalculationOptions, "calculationLimits"> {
  readonly limits?: Partial<TargetCalculationLimits>;
  /**
   * What a precedent formula CellRune cannot calculate gives the requested cells reading it:
   * `unavailable` by default, or `saved_result` for the result saved in the file while it is
   * current. A cell's `savedPrecedents` names the precedents its value went through.
   */
  readonly uncalculablePrecedents?: "unavailable" | "saved_result";
}

export interface TargetCalculationResult {
  readonly schemaVersion: number;
  readonly scope: "targets";
  readonly semanticRevision: bigint;
  readonly sourceFingerprint: WorkbookFingerprint;
  readonly inputSha256: string | null;
  readonly calculatorProvider: ProviderIdentity;
  readonly calculationOptions: TransactionCalculationOptions;
  readonly limits: TargetCalculationLimits;
  readonly cells: readonly {
    readonly cell: CellReference;
    readonly result: CalculationResult;
    /** Precedents whose saved result stood for their value; present only when there are some. */
    readonly savedPrecedents?: readonly CellReference[];
  }[];
  readonly evaluatedCount: number;
  readonly parsedFormulaCount: number;
  readonly reusedCount: number;
}

/** One formula's result at a cell, calculated without writing it. */
export interface FormulaEvaluation {
  readonly schemaVersion: number;
  /** Revision the formula was calculated against, which the evaluation leaves as is. */
  readonly semanticRevision: bigint;
  /** The cell's result: a value, the top-left value of an array, or why it is unavailable. */
  readonly result: CalculationResult;
  /** The array a result of more than one cell spills from the cell, when it spills. */
  readonly spill: {
    /** The A1 range spilled over, the evaluated cell at its top left. */
    readonly range: string;
    readonly rows: readonly (readonly CellValue[])[];
  } | null;
}

export class Workbook {
  private constructor();
  static create(): Workbook;
  static openPath(path: string, options?: OpenOptions): Promise<Workbook>;
  static fromBytes(bytes: Buffer | Uint8Array, options?: OpenOptions): Promise<Workbook>;
  /** Opens RFC 4180 UTF-8 CSV as a one-sheet workbook; fields never become formulas. */
  static fromCsv(
    bytes: Buffer | Uint8Array,
    options?: {
      readonly sheetName?: string;
      readonly delimiter?: string;
      /** Most cells holding a value the input may give; omitted selects the per-sheet read limit. */
      readonly maxCells?: number;
    },
  ): Workbook;
  /**
   * Exports one sheet as CSV, formulas as their values in the current calculated revision; a sheet
   * without formulas needs no calculation.
   */
  toCsv(
    sheet: string,
    options?: {
      readonly delimiter?: string;
      /** Most cells the output may hold, from A1 through the last used cell; omitted is unlimited. */
      readonly maxCells?: number;
    },
  ): Buffer;
  get closed(): boolean;
  close(): void;
  summary(): WorkbookSummary;
  readRange(sheet: string, start: string, end: string, options?: RangeReadOptions): RangePage;
  /** Reads one bounded page of the workbook's defined names in workbook order. */
  definedNames(options?: SheetPageOptions): DefinedNamePage;
  inspectDefinedName(
    name: string,
    options?: { readonly currentSheet?: string },
  ): DefinedNameInspection;
  /**
   * Parses one formula as a cell of `sheet` would store it, without writing it, and reports where
   * and why it does not parse or what it calls and refers to.
   */
  checkFormula(sheet: string, formula: string): FormulaCheck;
  functionUsage(): FunctionUsageReport;
  /** Reads one bounded page of cell formats with column widths and row heights. */
  readFormats(
    sheet: string,
    start: string,
    end: string,
    options?: SheetPageOptions,
  ): CellFormatPage;
  /**
   * Reads one bounded page of the diagnostics reading the workbook reported, workbook
   * diagnostics before presentation diagnostics.
   */
  diagnostics(options?: SheetPageOptions): DiagnosticPage;
  /** Reads one bounded page of a sheet's read-only hyperlinks. */
  hyperlinks(sheet: string, options?: SheetPageOptions): HyperlinkPage;
  /** Reads one bounded page of a sheet's read-only cell comments (notes). */
  comments(sheet: string, options?: SheetPageOptions): CommentPage;
  /** Reads one bounded page of a sheet's read-only data validation rules. */
  dataValidations(sheet: string, options?: SheetPageOptions): DataValidationPage;
  /** Reads one bounded page of a sheet's phonetic annotations in row-major address order. */
  phonetics(sheet: string, options?: SheetPageOptions): PhoneticPage;
  /**
   * Reads one page of the rectangles a cell's formula reads, from the graph of the calculation
   * installed for the current revision; fails with `interop.calculation.required` before it.
   */
  precedents(sheet: string, address: string, options?: SheetPageOptions): PrecedentPage;
  /** Reads one page of the formulas that read a cell directly, from the same graph. */
  dependents(sheet: string, address: string, options?: SheetPageOptions): DependentPage;
  /**
   * Reads one bounded page of the formulas a change of the cell makes recalculate, directly or
   * through other formulas, from the installed calculation's graph.
   */
  affectedFormulas(sheet: string, address: string, options?: SheetPageOptions): DependentPage;
  /** Reads every value of an inclusive rectangle, at most 1,048,576 cells, as rows. */
  readValues(sheet: string, start: string, end: string): RangeValue[][];
  /** Writes equal-length rows of values from `start` as one atomic edit; blank clears a cell. */
  writeValues(sheet: string, start: string, rows: readonly (readonly WritableCellValue[])[]): EditReceipt;
  /** Statically reports whether each formula can be calculated, one bounded page at a time. */
  scanCapabilities(options?: CapabilityScanOptions): Promise<CapabilityPage>;
  calculate(options?: CalculationOptions): Promise<CalculationReport>;
  calculateTargets(targets: readonly CalculationTarget[], options?: TargetCalculationOptions): Promise<TargetCalculationResult>;
  /**
   * Calculates one formula as if entered in a cell, with the precedents it needs, using the options
   * of the last calculation, and changes nothing. A formula reading its own cell is circular, and
   * an array result spills as it would in the cell.
   */
  evaluateFormula(
    sheet: string,
    address: string,
    formula: string,
    options?: { readonly signal?: AbortSignal; readonly timeoutMs?: number },
  ): Promise<FormulaEvaluation>;
  recalculate(options?: RecalculationOptions): Promise<CalculationDelta>;
  previewChanges(
    expectedRevision: bigint,
    changes: readonly WorkbookChangeV2[],
    options?: RecalculationOptions,
  ): Promise<PreviewChanges>;
  previewChangesPage(
    previewId: bigint,
    options: {
      readonly section: TransactionDetailSection;
      readonly cursor?: PreviewCursor | null;
      readonly limit?: number;
    },
  ): TransactionImpactPage;
  commitPreview(previewId: bigint): WorkbookTransactionReceipt;
  discardPreview(previewId: bigint): void;
  applyChanges(
    expectedRevision: bigint,
    changes: readonly WorkbookChange[],
  ): EditReceipt;
  applyChangesV2(
    expectedRevision: bigint,
    changes: readonly WorkbookChangeV2[],
  ): EditReceiptV2;
  changesSince(
    cursor?: bigint,
    options?: { readonly limit?: number },
  ): CalculationDeltaPage;
  cancelCalculation(): boolean;
  calculationActive(): boolean;
  setBlank(sheet: string, address: string): void;
  setNumber(sheet: string, address: string, value: number): void;
  setText(sheet: string, address: string, value: string): void;
  setLogical(sheet: string, address: string, value: boolean): void;
  setError(sheet: string, address: string, value: string): void;
  setFormula(
    sheet: string,
    address: string,
    formula: string,
    options?: { readonly dynamicRange?: string },
  ): void;
  clearCell(sheet: string, address: string): boolean;
  addSheet(name: string): number;
  renameSheet(currentName: string, newName: string): void;
  /**
   * Imports the worksheet `sheet` of `source` at zero-based tab `position`, as Excel copies a
   * sheet into another workbook; `source` may be this workbook.
   */
  importSheet(
    expectedRevision: bigint,
    source: Workbook,
    sheet: string,
    position: number,
  ): EditReceipt;
  /**
   * Deletes a sheet with its scoped names and tables; references to them in the remaining
   * formulas and names become `#REF!`.
   */
  deleteSheet(name: string): void;
  /**
   * Reads the workbook when the save runs on a worker, so do not edit it until the Promise
   * settles: an edit made meanwhile may or may not be saved, or may fail with
   * `interop.session.unavailable`.
   */
  toBytes(options?: WriteOptions): Promise<Buffer>;
  /** Do not edit the workbook until the Promise settles, as with {@link Workbook.toBytes}. */
  save(path: string, options?: SaveOptions): Promise<WriteReport>;
  /**
   * The source package with this session's edits written in, without calculating. Do not edit
   * the workbook until the Promise settles, as with {@link Workbook.toBytes}.
   */
  editsToBytes(options?: EditBytesOptions): Promise<Buffer>;
  /** Do not edit the workbook until the Promise settles, as with {@link Workbook.toBytes}. */
  saveEdits(path: string, options?: EditSaveOptions): Promise<EditWriteReport>;
}

declare const packageExports: {
  readonly SCHEMA_VERSION: typeof SCHEMA_VERSION;
  readonly CellRuneError: typeof CellRuneError;
  readonly Workbook: typeof Workbook;
  readonly formatDisplayText: typeof formatDisplayText;
  readonly functionCatalog: typeof functionCatalog;
};

export default packageExports;
