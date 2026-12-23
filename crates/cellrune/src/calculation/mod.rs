//! Deterministic workbook formula capability scanning and calculation.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::{
    CellAddress, CellValue, FiniteNumber, Provenance, ProviderIdentity, SheetId,
    WorkbookFingerprint, WorkbookSnapshot,
};

mod analysis_cache;
mod ast;
mod coerce;
mod convert;
mod criteria;
mod defined_name_analysis;
mod display_format;
mod error;
mod eval;
mod excel_digits;
pub(crate) mod external_books;
pub(crate) mod formula_check;
mod formula_rebase;
pub(crate) mod formula_references;
pub(crate) mod formula_rewrite;
pub(crate) mod formula_storage;
mod functions;
mod graph;
pub(crate) mod grid_rewrite;
pub(crate) mod identity;
mod lambda;
mod lexer;
mod limits;
mod locale;
mod numeric_text;
mod operators;
mod parser;
pub(crate) mod persistent_store;
mod pipeline;
mod prepared_arguments;
mod r1c1_text;
mod random;
mod reference_resolution;
mod runtime;
mod scope;
mod session;
pub(crate) mod sheet_changes;
mod sheet_span;
mod stack;
mod structured_reference;
mod syntax;
pub(crate) mod table_conversion;
mod targeted;
mod textfmt;
mod value;
use crate::calculation::persistent_store::{PersistentRadixEntries, PersistentRadixMap};

pub(crate) use analysis_cache::WorkbookAnalysisCache;
pub(crate) use eval::static_impact::{DraftEdits, affected_formulas};
pub(crate) use functions::{calendar_date_exists, serial_from_calendar_date};

/// Whether `text`, a formula without its leading `=`, parses under the default limits.
pub(crate) fn formula_parses(text: &str) -> bool {
    parser::parse_formula_for_calculation(text, CalculationLimits::default()).is_ok()
}

use error::{
    MESSAGE_BLOCKED_BY_UPSTREAM, MESSAGE_CIRCULAR_REFERENCE, MESSAGE_MISSING_FORMULA_TEXT,
    MESSAGE_PARSE_ERROR, MESSAGE_RESOURCE_LIMIT_EXCEEDED, MESSAGE_UNSUPPORTED_EXPRESSION,
    MESSAGE_UNSUPPORTED_FUNCTION, MESSAGE_UNSUPPORTED_NAME, MESSAGE_UNSUPPORTED_SHEET_RANGE,
    MESSAGE_UNSUPPORTED_STRUCTURED_REFERENCE, MESSAGE_VOLATILE_INPUT_MISSING,
};

pub(super) use crate::{EXCEL_MAX_COLUMNS, EXCEL_MAX_ROWS};
pub use defined_name_analysis::{
    DefinedNameAnalysis, DefinedNameAnalysisError, DefinedNameAnalysisErrorKind,
    DefinedNameAnalysisLimitKind, DefinedNameAnalysisOptions, DefinedNameAnalysisOptionsError,
    DefinedNameDynamicKind, DefinedNameExternalReference, DefinedNameExternalTargetKind,
    DefinedNameInvalidReason, DefinedNameReferenceArea, DefinedNameSheetSpan,
    DefinedNameUnsupportedReason, analyze_defined_name, analyze_defined_name_cancellable,
    analyze_defined_name_with_options,
};
pub use display_format::{DisplayFormatError, format_display_text};
pub use formula_check::{
    FormulaCheck, FormulaCheckFunction, FormulaCheckReference, FormulaParseError,
    FormulaParseErrorCode, FormulaReferenceKind, check_formula,
};
pub use limits::{CalculationLimitKind, CalculationLimits, CalculationOptionsError};
pub use locale::{Locale, LocaleProfile};
pub use session::{
    AffectedFormulas, ApplyChangesError, CalculationDecisionReason, CalculationDelta,
    CalculationDeltaCell, CalculationDeltaPage, CalculationExecutionMode, CancellationToken,
    CellDependents, CellPrecedents, CompletedCalculation, CompletedTargetCalculation,
    CompletedWorkbookTransaction, Dependent, InstallDeltaBasisReason, Precedent, PrecedentKind,
    PreparedCalculation, PreparedEditBatch, PreparedTargetCalculation, PreparedWorkbookTransaction,
    RecalculationMode, SessionError, SessionErrorCode, SessionLimits, TransactionAffectedFormula,
    TransactionDetailItem, TransactionDetailSection, TransactionImpactCause,
    TransactionImpactCoverage, TransactionImpactPage, TransactionInstallResultChange,
    TransactionIssueChange, TransactionIssueChangeKind, TransactionPageCursor,
    TransactionResultChange, WorkbookCalculationSession, WorkbookTransactionReceipt,
    WorkbookTransactionReport,
};
pub use targeted::{
    CalculationTarget, FormulaEvaluation, FormulaEvaluationError, TargetCalculationError,
    TargetCalculationErrorCode, TargetCalculationLimits, TargetCalculationResult,
    UncalculablePrecedents, calculate_targets, evaluate_formula,
};

/// Stable identity of a formula cell within one workbook snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CalculationCellId {
    sheet_id: SheetId,
    address: CellAddress,
}

impl CalculationCellId {
    /// Constructs a formula cell identity from validated workbook coordinates.
    pub const fn new(sheet_id: SheetId, address: CellAddress) -> Self {
        Self { sheet_id, address }
    }

    /// Returns the workbook-local sheet ID.
    pub const fn sheet_id(self) -> SheetId {
        self.sheet_id
    }

    /// Returns the formula cell address.
    pub const fn address(self) -> CellAddress {
        self.address
    }
}

/// Stable machine-readable reason that a formula was not calculated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum CalculationIssueCode {
    /// The workbook contains formula metadata without formula text.
    MissingFormulaText,
    /// Formula text is outside the supported grammar.
    ParseError,
    /// The parsed formula calls a function without an implemented kernel.
    UnsupportedFunction,
    /// A referenced defined name cannot be resolved or evaluated.
    UnsupportedName,
    /// A reference spans a 3-D sheet range, for example `Sheet1:Sheet3!A1`, where the function
    /// reading it does not take one.
    UnsupportedSheetRange,
    /// A structured table reference reached a context without resolvable table geometry.
    ///
    /// This legacy classification remains stable for serialized reports. Supported structured
    /// references now calculate normally or produce the corresponding Excel error.
    UnsupportedStructuredReference,
    /// A parsed expression is not supported by the current engine, such as a reference to another
    /// workbook, which is never opened.
    UnsupportedExpression,
    /// Formula parsing, dependency scheduling, or array evaluation exceeded a configured limit.
    ResourceLimitExceeded,
    /// A supported volatile function lacks an explicit deterministic input: the serial of
    /// `TODAY()` or `NOW()`, or the seed of the random functions, in [`CalculationOptions`].
    VolatileInputMissing,
    /// The formula belongs to a dependency cycle.
    CircularReference,
    /// An upstream formula did not produce a value.
    BlockedByUpstream,
}

impl CalculationIssueCode {
    /// Returns the stable dotted identifier used in reports and logs.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MissingFormulaText => "calculation.missing_formula_text",
            Self::ParseError => "calculation.parse_error",
            Self::UnsupportedFunction => "calculation.unsupported_function",
            Self::UnsupportedName => "calculation.unsupported_name",
            Self::UnsupportedSheetRange => "calculation.unsupported_sheet_range",
            Self::UnsupportedStructuredReference => "calculation.unsupported_structured_reference",
            Self::UnsupportedExpression => "calculation.unsupported_expression",
            Self::ResourceLimitExceeded => "calculation.resource_limit_exceeded",
            Self::VolatileInputMissing => "calculation.volatile_input_missing",
            Self::CircularReference => "calculation.circular_reference",
            Self::BlockedByUpstream => "calculation.blocked_by_upstream",
        }
    }

    const fn message(self) -> &'static str {
        match self {
            Self::MissingFormulaText => MESSAGE_MISSING_FORMULA_TEXT,
            Self::ParseError => MESSAGE_PARSE_ERROR,
            Self::UnsupportedFunction => MESSAGE_UNSUPPORTED_FUNCTION,
            Self::UnsupportedName => MESSAGE_UNSUPPORTED_NAME,
            Self::UnsupportedSheetRange => MESSAGE_UNSUPPORTED_SHEET_RANGE,
            Self::UnsupportedStructuredReference => MESSAGE_UNSUPPORTED_STRUCTURED_REFERENCE,
            Self::UnsupportedExpression => MESSAGE_UNSUPPORTED_EXPRESSION,
            Self::ResourceLimitExceeded => MESSAGE_RESOURCE_LIMIT_EXCEEDED,
            Self::VolatileInputMissing => MESSAGE_VOLATILE_INPUT_MISSING,
            Self::CircularReference => MESSAGE_CIRCULAR_REFERENCE,
            Self::BlockedByUpstream => MESSAGE_BLOCKED_BY_UPSTREAM,
        }
    }
}

/// Most cells of a cycle a [`CalculationIssueCode::CircularReference`] issue lists.
pub const MAX_ISSUE_CYCLE_CELLS: usize = 64;

/// A structured formula calculation issue with optional source-specific detail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalculationIssue {
    code: CalculationIssueCode,
    detail: Option<Box<str>>,
    limit: Option<CalculationLimitKind>,
    cause: Option<CalculationCellId>,
    cycle: Box<[CalculationCellId]>,
}

impl CalculationIssue {
    pub(crate) fn new(code: CalculationIssueCode, detail: Option<String>) -> Self {
        Self {
            code,
            detail: detail.map(String::into_boxed_str),
            limit: None,
            cause: None,
            cycle: Box::default(),
        }
    }

    pub(crate) fn resource_limit(limit: CalculationLimitKind) -> Self {
        Self {
            limit: Some(limit),
            ..Self::new(
                CalculationIssueCode::ResourceLimitExceeded,
                Some(limit.as_str().into()),
            )
        }
    }

    /// A formula that depends on `cause`, a cell that could not be calculated.
    pub(crate) fn blocked_by(cause: Option<CalculationCellId>) -> Self {
        Self {
            cause,
            ..Self::new(CalculationIssueCode::BlockedByUpstream, None)
        }
    }

    /// A formula on a cycle with the cells `cycle` lists.
    pub(crate) fn circular(cycle: Arc<[CalculationCellId]>) -> Self {
        Self {
            cycle: cycle.iter().copied().collect(),
            ..Self::new(CalculationIssueCode::CircularReference, None)
        }
    }

    /// Returns the stable issue code.
    pub const fn code(&self) -> CalculationIssueCode {
        self.code
    }

    /// Returns the shared human-readable message.
    pub const fn message(&self) -> &'static str {
        self.code.message()
    }

    /// Returns source-specific context such as a function name or parser position.
    pub fn detail(&self) -> Option<&str> {
        self.detail.as_deref()
    }

    /// Returns the limit a [`CalculationIssueCode::ResourceLimitExceeded`] issue exceeded, or
    /// `None` for every other issue.
    pub const fn limit(&self) -> Option<CalculationLimitKind> {
        self.limit
    }

    /// Returns, for [`CalculationIssueCode::BlockedByUpstream`], the cell the formula depends on
    /// that could not be calculated: among the formula's direct precedents that could not be, the
    /// first in sheet-ID, row, and column order, whichever way the formula was calculated. That
    /// cell may itself be blocked, so following the causes reaches the cell that failed. `None` for
    /// every other issue.
    pub const fn cause(&self) -> Option<CalculationCellId> {
        self.cause
    }

    /// Returns, for [`CalculationIssueCode::CircularReference`], the formulas of the cycle the
    /// formula is on, itself included, in sheet-ID, row, and column order: the first
    /// [`MAX_ISSUE_CYCLE_CELLS`] of them. Empty for every other issue.
    pub fn cycle_cells(&self) -> &[CalculationCellId] {
        &self.cycle
    }
}

/// Static grammar and function-surface capability for one formula.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormulaCapability {
    /// The formula grammar and referenced function surface are supported.
    Supported,
    /// One or more capabilities required by the formula are unavailable.
    Unsupported(Vec<CalculationIssue>),
}

/// Capability status for one formula cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormulaCapabilityEntry {
    cell: CalculationCellId,
    capability: FormulaCapability,
}

impl FormulaCapabilityEntry {
    pub(crate) const fn new(cell: CalculationCellId, capability: FormulaCapability) -> Self {
        Self { cell, capability }
    }

    /// Returns the formula cell identity.
    pub const fn cell(&self) -> CalculationCellId {
        self.cell
    }

    /// Returns the formula's capability status.
    pub const fn capability(&self) -> &FormulaCapability {
        &self.capability
    }
}

/// Deterministically ordered capability report for all formula cells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormulaCapabilityReport {
    entries: Arc<[FormulaCapabilityEntry]>,
    supported_count: usize,
}

impl FormulaCapabilityReport {
    pub(crate) fn new(entries: Vec<FormulaCapabilityEntry>) -> Self {
        let supported_count = entries
            .iter()
            .filter(|entry| matches!(entry.capability(), FormulaCapability::Supported))
            .count();
        Self {
            entries: entries.into(),
            supported_count,
        }
    }

    /// Returns entries in workbook sheet order and row-major cell order.
    pub fn entries(&self) -> &[FormulaCapabilityEntry] {
        &self.entries
    }

    /// Returns the total number of formula cells scanned.
    pub fn formula_count(&self) -> usize {
        self.entries.len()
    }

    /// Returns the number of formulas accepted by the static capability scan.
    pub const fn supported_count(&self) -> usize {
        self.supported_count
    }

    /// Returns the number of formulas requiring unsupported capabilities.
    pub fn unsupported_count(&self) -> usize {
        self.entries.len() - self.supported_count
    }

    /// Returns whether every formula passed the capability scan.
    pub fn is_supported(&self) -> bool {
        self.supported_count == self.entries.len()
    }
}

/// Whether a function name found in a workbook is implemented by the current engine, whatever a
/// particular call of it returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FunctionSupport {
    /// The normalized function name is connected to a validated calculation kernel.
    Supported,
    /// The function is syntactically valid but has no calculation kernel.
    Unsupported,
}

/// How many arguments a call of a function takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FunctionArity {
    minimum: u16,
    maximum: Option<u16>,
    step: u16,
}

impl FunctionArity {
    /// Returns the fewest arguments a call takes.
    pub const fn minimum(self) -> u16 {
        self.minimum
    }

    /// Returns the most arguments a call takes, or `None` when unbounded.
    pub const fn maximum(self) -> Option<u16> {
        self.maximum
    }

    /// Returns the size of the groups that arguments past the minimum come in: `1` for any count
    /// in range, `2` for pairs such as the condition and value of `IFS`.
    pub const fn step(self) -> u16 {
        self.step
    }
}

/// One deterministic entry in the supported function catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionCatalogEntry {
    name: Box<str>,
    canonical_name: Box<str>,
    alias: bool,
    array_result: bool,
    official: bool,
    arity: FunctionArity,
}

impl FunctionCatalogEntry {
    pub(crate) fn new(
        name: String,
        canonical_name: String,
        alias: bool,
        array_result: bool,
        official: bool,
        (minimum, maximum, step): (u16, Option<u16>, u16),
    ) -> Self {
        Self {
            name: name.into_boxed_str(),
            canonical_name: canonical_name.into_boxed_str(),
            alias,
            array_result,
            official,
            arity: FunctionArity {
                minimum,
                maximum,
                step,
            },
        }
    }

    /// Returns the accepted Excel-facing name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns the calculation kernel name after prefix and legacy-alias normalization.
    pub fn canonical_name(&self) -> &str {
        &self.canonical_name
    }

    /// Returns whether this entry is a legacy compatibility alias.
    pub const fn is_alias(&self) -> bool {
        self.alias
    }

    /// Returns whether the kernel can produce a multi-cell array result of its own, as `FILTER`,
    /// `IF`, and `INDEX` do. A function that only gives one result per element of an array
    /// argument, such as `SQRT`, is not marked.
    pub const fn returns_array(&self) -> bool {
        self.array_result
    }

    /// Returns whether the name belongs to the tracked Microsoft function-list snapshot.
    pub const fn is_official(&self) -> bool {
        self.official
    }

    /// Returns how many arguments a call takes; a call outside it does not calculate.
    pub const fn arity(&self) -> FunctionArity {
        self.arity
    }
}

/// Aggregated use of one normalized function name in a workbook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionUsageEntry {
    name: Box<str>,
    support: FunctionSupport,
    call_count: u64,
    formula_count: u64,
    sample_cells: Vec<CalculationCellId>,
}

impl FunctionUsageEntry {
    pub(crate) fn new(
        name: String,
        support: FunctionSupport,
        call_count: u64,
        formula_count: u64,
        sample_cells: Vec<CalculationCellId>,
    ) -> Self {
        Self {
            name: name.into_boxed_str(),
            support,
            call_count,
            formula_count,
            sample_cells,
        }
    }

    /// Returns the normalized uppercase function name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns whether the current engine implements the function.
    pub const fn support(&self) -> FunctionSupport {
        self.support
    }

    /// Returns the total number of calls, including repeated calls in one formula.
    /// A value of `u64::MAX` means at least that many calls; larger static counts saturate.
    pub const fn call_count(&self) -> u64 {
        self.call_count
    }

    /// Returns the number of distinct formula cells containing the function.
    pub const fn formula_count(&self) -> u64 {
        self.formula_count
    }

    /// Returns up to eight deterministic formula-cell samples.
    pub fn sample_cells(&self) -> &[CalculationCellId] {
        &self.sample_cells
    }
}

/// Workbook-level function demand report for prioritizing compatibility work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionUsageReport {
    entries: Arc<[FunctionUsageEntry]>,
    formula_count: usize,
    parsed_formula_count: usize,
}

impl FunctionUsageReport {
    pub(crate) fn new(
        entries: Vec<FunctionUsageEntry>,
        formula_count: usize,
        parsed_formula_count: usize,
    ) -> Self {
        Self {
            entries: entries.into(),
            formula_count,
            parsed_formula_count,
        }
    }

    /// Returns entries ordered by normalized function name.
    pub fn entries(&self) -> &[FunctionUsageEntry] {
        &self.entries
    }

    /// Returns the number of formula cells inspected.
    pub const fn formula_count(&self) -> usize {
        self.formula_count
    }

    /// Returns the number of formulas whose syntax could be analyzed.
    pub const fn parsed_formula_count(&self) -> usize {
        self.parsed_formula_count
    }

    /// Returns the number of formulas excluded from usage counts by a parse failure.
    pub const fn unparsed_formula_count(&self) -> usize {
        self.formula_count - self.parsed_formula_count
    }

    /// Returns whether every observed function name has an implemented kernel.
    pub fn is_fully_supported(&self) -> bool {
        self.entries
            .iter()
            .all(|entry| entry.support() == FunctionSupport::Supported)
    }
}

/// Whether calculation follows Excel's fifteen-significant-digit number rules or the IEEE-754
/// values as they are.
///
/// Excel corrects some addition and subtraction residues to exactly zero, compares numbers by
/// their fifteen-significant-digit roundings (`=0.1+0.2=0.3` is `TRUE`), and reads a number to
/// fifteen digits before it rounds (`ROUND(1.005,2)` and `TEXT(1.005,"0.00")` give `1.01`).
/// IEEE-754 keeps every residue, compares exactly, and rounds the binary value. Reading numbers
/// from text and literals and writing them as text follow Excel in both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum ArithmeticSemantics {
    /// Apply Excel's near-zero correction to the addition or subtraction a formula ends with and
    /// to the totals of `SUM`, `AVERAGE`, `AVERAGEA`, `SUBTOTAL`, and `AGGREGATE`, its
    /// fifteen-digit comparison in the comparison operators, `SWITCH`, and `COUNTIF`-style and
    /// database criteria, and its fifteen-digit rounding in `ROUND`, `ROUNDUP`, `ROUNDDOWN`,
    /// `TRUNC`, `INT`, `MROUND`, `CEILING`, `FLOOR`, their `.MATH` and `.PRECISE` forms,
    /// `ISO.CEILING`, `PERCENTRANK`, `TEXT`, `FIXED`, and `DOLLAR`.
    #[default]
    ExcelNearZero,
    /// Use the IEEE-754 values unchanged in those places: no correction, exact comparison, and
    /// rounding of the binary value. In either mode a place past the range of a double leaves the
    /// value unchanged, and a negative place past it rounds to `0`, or `#NUM!` for `ROUNDUP`.
    Ieee754,
}

/// How the iterative financial solvers decide they have failed.
///
/// `IRR`, `XIRR`, and `RATE` have no closed form, so their answers depend on the search that
/// produced them. Excel's search method is undocumented; what Microsoft does document is the
/// iteration budget and the convergence tolerance, and that budget is what decides whether a given
/// input yields a number or `#NUM!`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum FinancialSolverSemantics {
    /// Stop at the iteration budget and tolerance of each function in Excel, so inputs Excel
    /// abandons produce `#NUM!` here too.
    #[default]
    ExcelIterationBudget,
    /// Search longer and converge tighter than Excel. Returns a value for some inputs where Excel
    /// returns `#NUM!`.
    ExtendedSearch,
}

/// Deterministic inputs for volatile calculation behavior.
///
/// Calculation never reads the host clock, randomness, or locale. A formula calling a volatile
/// function whose input is not supplied is [`CalculationIssueCode::VolatileInputMissing`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CalculationOptions {
    today_serial: Option<FiniteNumber>,
    now_serial: Option<FiniteNumber>,
    random_seed: Option<u32>,
    locale_profile: LocaleProfile,
    limits: CalculationLimits,
    arithmetic: ArithmeticSemantics,
    financial_solver: FinancialSolverSemantics,
}

impl CalculationOptions {
    /// Supplies the Excel serial date returned by `TODAY()`.
    pub const fn with_today_serial(mut self, today_serial: FiniteNumber) -> Self {
        self.today_serial = Some(today_serial);
        self
    }

    /// Returns the configured deterministic `TODAY()` value, when present.
    pub const fn today_serial(self) -> Option<FiniteNumber> {
        self.today_serial
    }

    /// Supplies the Excel date-time serial returned by `NOW()`.
    pub const fn with_now_serial(mut self, now_serial: FiniteNumber) -> Self {
        self.now_serial = Some(now_serial);
        self
    }

    /// Returns the configured deterministic `NOW()` value, when present.
    pub const fn now_serial(self) -> Option<FiniteNumber> {
        self.now_serial
    }

    /// Supplies the seed that `RAND()`, `RANDBETWEEN()`, and `RANDARRAY()` draw from.
    ///
    /// Each draw is derived from the seed, the formula cell's stable sheet ID and address, the
    /// call's position in the formula (through defined names and LAMBDA calls), the LAMBDA
    /// iteration, aggregated group, or database record that reached it, and the array element,
    /// never from calculation order. `=RAND()-RAND()` therefore draws twice, while a `LET` name
    /// draws once however often it is read, and edits to unrelated cells leave a draw unchanged.
    /// Wherever full calculation produces a value, targeted, incremental, and
    /// preview calculation with the same seed produce the same one; supply a different seed for a
    /// new draw. The generator is a small counter-based mixer and is not cryptographically secure.
    pub const fn with_random_seed(mut self, random_seed: u32) -> Self {
        self.random_seed = Some(random_seed);
        self
    }

    /// Returns the configured seed for the random functions, when present.
    pub const fn random_seed(self) -> Option<u32> {
        self.random_seed
    }

    /// Selects the locale conventions of `DOLLAR`, the names `TEXT` shows, the currency symbol and
    /// date order text reads as a number with, the double-byte text functions, and the `GROUPBY`
    /// and `PIVOTBY` total labels. The default is English (United
    /// States); CellRune never reads the host locale.
    pub const fn with_locale_profile(mut self, locale_profile: LocaleProfile) -> Self {
        self.locale_profile = locale_profile;
        self
    }

    /// Returns the configured locale conventions.
    pub const fn locale_profile(self) -> LocaleProfile {
        self.locale_profile
    }

    /// Replaces the formula calculation resource limits.
    pub const fn with_limits(mut self, limits: CalculationLimits) -> Self {
        self.limits = limits;
        self
    }

    /// Returns the configured formula calculation resource limits.
    pub const fn limits(self) -> CalculationLimits {
        self.limits
    }

    /// Selects whether Excel's fifteen-digit rules apply: near-zero correction, comparison, and
    /// rounding.
    pub const fn with_arithmetic_semantics(mut self, arithmetic: ArithmeticSemantics) -> Self {
        self.arithmetic = arithmetic;
        self
    }

    /// Returns the configured fifteen-digit arithmetic policy.
    pub const fn arithmetic_semantics(self) -> ArithmeticSemantics {
        self.arithmetic
    }

    /// Selects how the iterative financial solvers decide they have failed.
    pub const fn with_financial_solver_semantics(
        mut self,
        financial_solver: FinancialSolverSemantics,
    ) -> Self {
        self.financial_solver = financial_solver;
        self
    }

    /// Returns the configured financial solver policy.
    pub const fn financial_solver_semantics(self) -> FinancialSolverSemantics {
        self.financial_solver
    }
}

/// Result of calculating one formula cell.
#[derive(Debug, Clone, PartialEq)]
pub enum CalculationCellResult {
    /// A typed Excel-compatible value was produced.
    Value(CellValue),
    /// Calculation was deliberately withheld with a structured reason. This is never an Excel
    /// error value: `IFERROR` and `IFNA` do not catch it, and the formulas reading the cell are
    /// [`CalculationIssueCode::BlockedByUpstream`].
    Unavailable(CalculationIssue),
}

/// Why a calculated cell is present in the complete materialization view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MaterializedResultOrigin {
    /// The cell directly stores a formula.
    DirectFormula,
    /// The cell belongs to a declared legacy array formula result region.
    LegacyArray {
        /// Formula cell that owns the array result region.
        anchor: CalculationCellId,
        /// Complete declared result region.
        range: crate::CellRange,
    },
    /// The cell belongs to a calculated dynamic spill result.
    DynamicSpill {
        /// Formula cell that owns the dynamic result region.
        anchor: CalculationCellId,
        /// Complete resolved spill region.
        range: crate::CellRange,
    },
}

/// One typed or unavailable result in the complete calculation materialization view.
#[derive(Debug, Clone, PartialEq)]
pub struct MaterializedCalculationCell {
    origin: MaterializedResultOrigin,
    result: CalculationCellResult,
}

impl MaterializedCalculationCell {
    pub(crate) const fn new(
        origin: MaterializedResultOrigin,
        result: CalculationCellResult,
    ) -> Self {
        Self { origin, result }
    }

    /// Returns why this cell is present in the materialization view.
    pub const fn origin(&self) -> MaterializedResultOrigin {
        self.origin
    }

    /// Returns the typed value or the calculation issue that prevented one.
    pub const fn result(&self) -> &CalculationCellResult {
        &self.result
    }
}

#[derive(Debug)]
struct CalculationStore<V> {
    cells: PersistentRadixMap<V>,
    len: usize,
}

struct CalculationStoreIter<'a, V> {
    inner: PersistentRadixEntries<'a, V>,
    remaining: usize,
}

impl<'a, V> Iterator for CalculationStoreIter<'a, V> {
    type Item = (CalculationCellId, &'a V);

    fn next(&mut self) -> Option<Self::Item> {
        let (key, value) = self.inner.next()?;
        self.remaining -= 1;
        Some((CalculationStore::<V>::cell_from_key(key), value))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.remaining, Some(self.remaining))
    }
}

impl<V> ExactSizeIterator for CalculationStoreIter<'_, V> {}

impl<V> CalculationStore<V> {
    fn key(cell: CalculationCellId) -> u128 {
        let row_major_index = u128::from(cell.address().row().get() - 1)
            * u128::from(EXCEL_MAX_COLUMNS)
            + u128::from(cell.address().column().get() - 1);
        (u128::from(cell.sheet_id().get()) << 34) | row_major_index
    }

    fn cell_from_key(key: u128) -> CalculationCellId {
        let sheet = SheetId::new((key >> 34) as u32).expect("stored sheet ID is non-zero");
        let address_key = (key & ((1_u128 << 34) - 1)) as u64;
        let row = address_key / u64::from(EXCEL_MAX_COLUMNS) + 1;
        let column = address_key % u64::from(EXCEL_MAX_COLUMNS) + 1;
        CalculationCellId::new(
            sheet,
            CellAddress::from_indices(row as u32, column as u32)
                .expect("stored calculation cell address is valid"),
        )
    }

    #[cfg(test)]
    fn from_map(values: BTreeMap<CalculationCellId, V>) -> Self {
        Self::from_map_cancellable(values, &|| false)
            .expect("non-cancellable calculation-store construction cannot be cancelled")
    }

    fn from_map_cancellable(
        values: BTreeMap<CalculationCellId, V>,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Self, ()> {
        let len = values.len();
        let cells = PersistentRadixMap::from_sorted_iter_cancellable(
            values
                .into_iter()
                .map(|(cell, value)| (Self::key(cell), value)),
            cancelled,
        )?;
        Ok(Self { cells, len })
    }

    fn get(&self, cell: &CalculationCellId) -> Option<&V> {
        self.cells.get(Self::key(*cell))
    }

    fn clone_cancellable(&self, cancelled: &impl Fn() -> bool) -> Result<Self, ()> {
        if cancelled() {
            return Err(());
        }
        Ok(Self {
            cells: self.cells.clone(),
            len: self.len,
        })
    }

    fn apply_patch_cancellable(
        &mut self,
        removed: &BTreeSet<CalculationCellId>,
        values: BTreeMap<CalculationCellId, V>,
        cancelled: &impl Fn() -> bool,
    ) -> Result<(), ()> {
        let mut removed = removed.iter().peekable();
        let mut values = values.into_iter().peekable();
        let changes = std::iter::from_fn(|| {
            if let Some(&&cell) = removed.peek()
                && values.peek().is_none_or(|(next, _)| cell < *next)
            {
                removed.next();
                return Some((Self::key(cell), None));
            }
            values.next().map(|(cell, value)| {
                if removed.peek().is_some_and(|&&removed| removed == cell) {
                    removed.next();
                }
                (Self::key(cell), Some(value))
            })
        });
        self.len = self
            .cells
            .apply_sorted_patch_cancellable(changes, cancelled)?;
        Ok(())
    }

    fn iter(&self) -> CalculationStoreIter<'_, V> {
        CalculationStoreIter {
            inner: self.cells.ordered_entries(),
            remaining: self.len,
        }
    }

    const fn len(&self) -> usize {
        self.len
    }

    const fn is_empty(&self) -> bool {
        self.len == 0
    }
}

fn calculation_store_mut_cancellable<'a, V>(
    store: &'a mut Arc<CalculationStore<V>>,
    cancelled: &impl Fn() -> bool,
) -> Result<&'a mut CalculationStore<V>, ()> {
    if Arc::get_mut(store).is_none() {
        *store = Arc::new(store.clone_cancellable(cancelled)?);
    }
    Ok(Arc::get_mut(store).expect("calculation store was made unique"))
}

#[cfg(test)]
mod calculation_store_tests {
    use super::*;

    #[test]
    fn copy_on_write_shares_payloads_without_deep_clones() {
        let sheet = SheetId::new(1).expect("valid test sheet");
        let first = CalculationCellId::new(
            sheet,
            CellAddress::from_indices(1, 1).expect("valid first address"),
        );
        let second = CalculationCellId::new(
            sheet,
            CellAddress::from_indices(2, 1).expect("valid second address"),
        );
        let mut values = BTreeMap::new();
        values.insert(first, 1_u32);
        values.insert(second, 2_u32);
        let mut store = Arc::new(CalculationStore::from_map(values));
        let installed = Arc::clone(&store);
        let cancelled = || false;

        let mutable = calculation_store_mut_cancellable(&mut store, &cancelled)
            .expect("outer store clone completes");
        mutable
            .apply_patch_cancellable(&BTreeSet::new(), BTreeMap::from([(first, 3)]), &cancelled)
            .expect("result patch completes");
        assert_eq!(installed.get(&first), Some(&1));
        assert_eq!(installed.get(&second), Some(&2));
        assert_eq!(store.get(&first), Some(&3));
        assert_eq!(store.get(&second), Some(&2));
    }

    #[test]
    fn packed_key_preserves_sheet_and_row_major_boundaries_without_collision() {
        let low_sheet = SheetId::new(1).expect("low sheet");
        let high_sheet = SheetId::new(u32::MAX).expect("high sheet");
        let cells = [
            CalculationCellId::new(
                low_sheet,
                CellAddress::from_indices(1, EXCEL_MAX_COLUMNS).expect("wide first row"),
            ),
            CalculationCellId::new(
                low_sheet,
                CellAddress::from_indices(2, 1).expect("second row"),
            ),
            CalculationCellId::new(
                high_sheet,
                CellAddress::from_indices(EXCEL_MAX_ROWS, EXCEL_MAX_COLUMNS).expect("last cell"),
            ),
        ];
        let store = CalculationStore::from_map(
            cells
                .into_iter()
                .enumerate()
                .map(|(index, cell)| (cell, index))
                .collect(),
        );
        assert_eq!(
            store.iter().map(|(cell, _)| cell).collect::<Vec<_>>(),
            cells
        );
        for (index, cell) in cells.into_iter().enumerate() {
            assert_eq!(store.get(&cell), Some(&index));
        }
    }
}

/// Immutable formula results, separate from source literals and saved XLSX values.
#[derive(Debug, Clone)]
pub struct CalculationSnapshot {
    /// Each formula cell's result, with the origin the materialization view gives it.
    formulas: Arc<CalculationStore<MaterializedCalculationCell>>,
    /// The other cells of array and spill results. One at a formula cell's address takes that
    /// formula's place in the materialization view.
    array_cells: Arc<CalculationStore<MaterializedCalculationCell>>,
    array_cells_by_owner: Arc<CalculationStore<Vec<CalculationCellId>>>,
    /// The formula cells an array cell takes the place of.
    overridden_formulas: Arc<BTreeSet<CalculationCellId>>,
    options: CalculationOptions,
    provenance: Provenance,
    source_revision: u64,
    source_fingerprint: WorkbookFingerprint,
}

pub(crate) struct IncrementalCalculationPatch<'a> {
    dirty: &'a BTreeSet<CalculationCellId>,
    /// Dirty cells that no longer hold a formula, whose results the patch drops.
    removed_formulas: BTreeSet<CalculationCellId>,
    view: MaterializationView,
    source: &'a WorkbookSnapshot,
    options: CalculationOptions,
}

impl<'a> IncrementalCalculationPatch<'a> {
    pub(crate) const fn new(
        dirty: &'a BTreeSet<CalculationCellId>,
        removed_formulas: BTreeSet<CalculationCellId>,
        view: MaterializationView,
        source: &'a WorkbookSnapshot,
        options: CalculationOptions,
    ) -> Self {
        Self {
            dirty,
            removed_formulas,
            view,
            source,
            options,
        }
    }
}

/// The materialization view of some formula cells: each formula's own entry, and the cells of
/// array and spill results written after it, a later write to an address replacing an earlier one.
#[derive(Debug, Default)]
pub(crate) struct MaterializationView {
    formulas: BTreeMap<CalculationCellId, MaterializedCalculationCell>,
    arrays: BTreeMap<CalculationCellId, MaterializedCalculationCell>,
}

impl MaterializationView {
    /// The view of `results`, each formula cell's own entry before any array is written.
    pub(crate) fn of_formulas(results: BTreeMap<CalculationCellId, CalculationCellResult>) -> Self {
        Self {
            formulas: results
                .into_iter()
                .map(|(cell, result)| {
                    (
                        cell,
                        MaterializedCalculationCell::new(
                            MaterializedResultOrigin::DirectFormula,
                            result,
                        ),
                    )
                })
                .collect(),
            arrays: BTreeMap::new(),
        }
    }

    pub(crate) fn formula_result(&self, cell: CalculationCellId) -> Option<&CalculationCellResult> {
        self.formulas
            .get(&cell)
            .map(MaterializedCalculationCell::result)
    }

    /// Writes the anchor of an array or spill result, whose entry is its formula's result.
    pub(crate) fn write_anchor(
        &mut self,
        anchor: CalculationCellId,
        origin: MaterializedResultOrigin,
    ) {
        if let Some(formula) = self.formulas.get_mut(&anchor) {
            formula.origin = origin;
            self.arrays.remove(&anchor);
        }
    }

    /// Writes another cell of an array or spill result.
    pub(crate) fn write_array_cell(
        &mut self,
        cell: CalculationCellId,
        origin: MaterializedResultOrigin,
        result: CalculationCellResult,
    ) {
        self.arrays
            .insert(cell, MaterializedCalculationCell::new(origin, result));
    }
}

impl CalculationSnapshot {
    /// A snapshot of formula results `cells` and the complete materialization view
    /// `materialized_cells`.
    #[cfg(test)]
    pub(crate) fn new(
        cells: BTreeMap<CalculationCellId, CalculationCellResult>,
        materialized_cells: BTreeMap<CalculationCellId, MaterializedCalculationCell>,
        source: &WorkbookSnapshot,
        options: CalculationOptions,
    ) -> Self {
        let mut view = MaterializationView::of_formulas(cells);
        for (cell, materialized) in materialized_cells {
            match view.formulas.get_mut(&cell) {
                Some(formula) if formula.result == materialized.result => {
                    formula.origin = materialized.origin;
                }
                _ => {
                    view.arrays.insert(cell, materialized);
                }
            }
        }
        Self::new_cancellable(view, source, options, &|| false)
            .expect("non-cancellable snapshot construction cannot be cancelled")
    }

    pub(crate) fn new_cancellable(
        view: MaterializationView,
        source: &WorkbookSnapshot,
        options: CalculationOptions,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Self, ()> {
        let provenance = Provenance::new(
            ProviderIdentity::calculator(),
            source.provenance().input_hash(),
        );
        let MaterializationView { formulas, arrays } = view;
        let array_cells_by_owner = build_materialized_owner_index(&arrays, cancelled)?;
        let overridden_formulas = arrays
            .keys()
            .filter(|cell| formulas.contains_key(cell))
            .copied()
            .collect();
        Ok(Self {
            formulas: Arc::new(CalculationStore::from_map_cancellable(formulas, cancelled)?),
            array_cells: Arc::new(CalculationStore::from_map_cancellable(arrays, cancelled)?),
            array_cells_by_owner: Arc::new(CalculationStore::from_map_cancellable(
                array_cells_by_owner,
                cancelled,
            )?),
            overridden_formulas: Arc::new(overridden_formulas),
            options,
            provenance,
            source_revision: source.semantic_revision(),
            source_fingerprint: WorkbookFingerprint::current(
                source.semantic_fingerprint_cancellable(cancelled)?,
            ),
        })
    }

    pub(crate) fn rebase_source_cancellable(
        &self,
        source: &WorkbookSnapshot,
        options: CalculationOptions,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Self, ()> {
        if cancelled() {
            return Err(());
        }
        Ok(Self {
            formulas: Arc::clone(&self.formulas),
            array_cells: Arc::clone(&self.array_cells),
            array_cells_by_owner: Arc::clone(&self.array_cells_by_owner),
            overridden_formulas: Arc::clone(&self.overridden_formulas),
            options,
            provenance: Provenance::new(
                ProviderIdentity::calculator(),
                source.provenance().input_hash(),
            ),
            source_revision: source.semantic_revision(),
            source_fingerprint: WorkbookFingerprint::current(
                source.semantic_fingerprint_cancellable(cancelled)?,
            ),
        })
    }

    pub(crate) fn apply_incremental_patch_cancellable(
        &self,
        patch: IncrementalCalculationPatch<'_>,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Self, ()> {
        let IncrementalCalculationPatch {
            dirty,
            removed_formulas,
            view:
                MaterializationView {
                    formulas: formula_results,
                    arrays: array_results,
                },
            source,
            options,
        } = patch;
        if cancelled() {
            return Err(());
        }
        let mut formulas = Arc::clone(&self.formulas);
        let mut array_cells = Arc::clone(&self.array_cells);
        let mut array_cells_by_owner = Arc::clone(&self.array_cells_by_owner);

        // The array cells of every dirty owner are replaced, and a dirty formula's own entry, now
        // written, replaces an array cell kept at its address.
        let mut removed = formula_results.keys().copied().collect::<BTreeSet<_>>();
        for owner in dirty {
            if cancelled() {
                return Err(());
            }
            if let Some(cells) = self.array_cells_by_owner.get(owner) {
                for cell in cells {
                    if cancelled() {
                        return Err(());
                    }
                    removed.insert(*cell);
                }
            }
        }
        let mut added_by_owner = BTreeMap::<CalculationCellId, Vec<CalculationCellId>>::new();
        for (cell, result) in &array_results {
            if cancelled() {
                return Err(());
            }
            let owner = materialized_owner(*cell, result);
            // The view already visits each owner's cells in address order.
            added_by_owner.entry(owner).or_default().push(*cell);
        }
        let mut touched = removed.clone();
        touched.extend(removed_formulas.iter().copied());
        touched.extend(array_results.keys().copied());
        calculation_store_mut_cancellable(&mut formulas, cancelled)?.apply_patch_cancellable(
            &removed_formulas,
            formula_results,
            cancelled,
        )?;
        calculation_store_mut_cancellable(&mut array_cells_by_owner, cancelled)?
            .apply_patch_cancellable(dirty, added_by_owner, cancelled)?;
        calculation_store_mut_cancellable(&mut array_cells, cancelled)?.apply_patch_cancellable(
            &removed,
            array_results,
            cancelled,
        )?;
        let mut overridden_formulas = Arc::clone(&self.overridden_formulas);
        let overridden = Arc::make_mut(&mut overridden_formulas);
        for cell in touched {
            if cancelled() {
                return Err(());
            }
            if formulas.get(&cell).is_some() && array_cells.get(&cell).is_some() {
                overridden.insert(cell);
            } else {
                overridden.remove(&cell);
            }
        }

        Ok(Self {
            formulas,
            array_cells,
            array_cells_by_owner,
            overridden_formulas,
            options,
            provenance: Provenance::new(
                ProviderIdentity::calculator(),
                source.provenance().input_hash(),
            ),
            source_revision: source.semantic_revision(),
            source_fingerprint: WorkbookFingerprint::current(
                source.semantic_fingerprint_cancellable(cancelled)?,
            ),
        })
    }

    /// Returns one calculated formula result.
    pub fn cell(&self, cell: CalculationCellId) -> Option<&CalculationCellResult> {
        self.formulas
            .get(&cell)
            .map(MaterializedCalculationCell::result)
    }

    /// Iterates formula results in sheet-ID and row-major address order.
    pub fn cells(
        &self,
    ) -> impl ExactSizeIterator<Item = (CalculationCellId, &CalculationCellResult)> {
        self.formulas
            .iter()
            .map(|(cell, formula)| (cell, formula.result()))
    }

    /// Returns one result from the complete formula and array materialization view.
    pub fn materialized_cell(
        &self,
        cell: CalculationCellId,
    ) -> Option<&MaterializedCalculationCell> {
        self.array_cells
            .get(&cell)
            .or_else(|| self.formulas.get(&cell))
    }

    /// The cells of the materialization view `owner` may have written: its own and those of its
    /// array or spill result.
    pub(in crate::calculation) fn materialized_cells_owned_by(
        &self,
        owner: CalculationCellId,
    ) -> impl Iterator<Item = CalculationCellId> + '_ {
        std::iter::once(owner).chain(
            self.array_cells_by_owner
                .get(&owner)
                .into_iter()
                .flatten()
                .copied(),
        )
    }

    /// Iterates the complete materialization view in sheet-ID and row-major address order.
    pub fn materialized_cells(
        &self,
    ) -> impl ExactSizeIterator<Item = (CalculationCellId, &MaterializedCalculationCell)> {
        MaterializedCells {
            formulas: self.formulas.iter().peekable(),
            arrays: self.array_cells.iter().peekable(),
            remaining: self.formulas.len() + self.array_cells.len()
                - self.overridden_formulas.len(),
        }
    }

    /// Returns the number of formula results.
    pub fn len(&self) -> usize {
        self.formulas.len()
    }

    /// Returns whether no formula results are present.
    pub fn is_empty(&self) -> bool {
        self.formulas.is_empty()
    }

    /// Returns the deterministic policy inputs used for this calculation.
    pub const fn options(&self) -> CalculationOptions {
        self.options
    }

    /// Returns deterministic calculation provenance.
    pub const fn provenance(&self) -> &Provenance {
        &self.provenance
    }

    /// Returns the workbook semantic revision used to produce this result.
    pub const fn source_revision(&self) -> u64 {
        self.source_revision
    }

    /// Returns the versioned semantic fingerprint of the source workbook.
    pub const fn source_fingerprint(&self) -> WorkbookFingerprint {
        self.source_fingerprint
    }

    pub(crate) fn matches_workbook(&self, workbook: &WorkbookSnapshot) -> bool {
        self.source_revision == workbook.semantic_revision()
            && self.source_fingerprint == workbook.fingerprint()
            && self.provenance.input_hash() == workbook.provenance().input_hash()
    }
}

/// The formula cells and array cells of a snapshot merged in address order, an array cell taking the
/// place of a formula cell at its address.
struct MaterializedCells<'a> {
    formulas: std::iter::Peekable<CalculationStoreIter<'a, MaterializedCalculationCell>>,
    arrays: std::iter::Peekable<CalculationStoreIter<'a, MaterializedCalculationCell>>,
    remaining: usize,
}

impl<'a> Iterator for MaterializedCells<'a> {
    type Item = (CalculationCellId, &'a MaterializedCalculationCell);

    fn next(&mut self) -> Option<Self::Item> {
        let key =
            |cell: &CalculationCellId| CalculationStore::<MaterializedCalculationCell>::key(*cell);
        let next = match (self.formulas.peek(), self.arrays.peek()) {
            (Some((formula, _)), Some((array, _))) if key(formula) < key(array) => {
                self.formulas.next()
            }
            (Some((formula, _)), Some((array, _))) if key(formula) == key(array) => {
                self.formulas.next();
                self.arrays.next()
            }
            (_, Some(_)) => self.arrays.next(),
            (Some(_), None) => self.formulas.next(),
            (None, None) => None,
        }?;
        self.remaining -= 1;
        Some(next)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.remaining, Some(self.remaining))
    }
}

impl ExactSizeIterator for MaterializedCells<'_> {}

fn materialized_owner(
    cell: CalculationCellId,
    materialized: &MaterializedCalculationCell,
) -> CalculationCellId {
    match materialized.origin() {
        MaterializedResultOrigin::DirectFormula => cell,
        MaterializedResultOrigin::LegacyArray { anchor, .. }
        | MaterializedResultOrigin::DynamicSpill { anchor, .. } => anchor,
    }
}

fn build_materialized_owner_index(
    materialized_cells: &BTreeMap<CalculationCellId, MaterializedCalculationCell>,
    cancelled: &impl Fn() -> bool,
) -> Result<BTreeMap<CalculationCellId, Vec<CalculationCellId>>, ()> {
    let mut owners = BTreeMap::<CalculationCellId, Vec<CalculationCellId>>::new();
    for (cell, materialized) in materialized_cells {
        if cancelled() {
            return Err(());
        }
        owners
            .entry(materialized_owner(*cell, materialized))
            .or_default()
            .push(*cell);
    }
    Ok(owners)
}

/// Scans formula grammar and function-surface support without returning calculated values.
///
/// The scan is static: it neither calculates nor reads saved results, and calculation does not
/// need it.
pub fn scan_formula_capabilities(workbook: &WorkbookSnapshot) -> FormulaCapabilityReport {
    scan_formula_capabilities_with_options(workbook, CalculationOptions::default())
}

/// Scans formula support under caller-provided deterministic parse, name, and dependency limits.
///
/// Pass the limits the calculation will use, so that both apply the same budgets. Evaluation-only
/// limits, such as array cells, text length, and function iterations, can still produce issues
/// during calculation.
pub fn scan_formula_capabilities_with_options(
    workbook: &WorkbookSnapshot,
    options: CalculationOptions,
) -> FormulaCapabilityReport {
    workbook.analysis_cache().capabilities(workbook, options)
}

/// Returns the deterministic catalog of function names implemented by this build.
///
/// The catalog includes official legacy aliases and the internal Google-export compatibility
/// function, which is marked as non-official.
pub fn supported_function_catalog() -> Vec<FunctionCatalogEntry> {
    functions::function_catalog()
}

/// Counts normalized function demand using default calculation limits.
///
/// Counts are static: the workbook is not calculated, and calls inside a defined name count at each
/// reference to it.
pub fn scan_function_usage(workbook: &WorkbookSnapshot) -> FunctionUsageReport {
    scan_function_usage_with_options(workbook, CalculationOptions::default())
}

/// Counts normalized function demand using caller-provided calculation limits.
pub fn scan_function_usage_with_options(
    workbook: &WorkbookSnapshot,
    options: CalculationOptions,
) -> FunctionUsageReport {
    workbook.analysis_cache().usage(workbook, options)
}

/// Calculates formulas without mutating the source snapshot and records runtime issues per cell.
///
/// Every formula is calculated anew; saved results are neither read nor changed. A formula that
/// cannot be calculated is [`CalculationCellResult::Unavailable`], and formulas that do not depend
/// on it still get their values.
///
/// [`docs/FUNCTIONS.md`](https://github.com/emulette/cellrune/blob/main/docs/FUNCTIONS.md) describes
/// how formulas are evaluated: arrays, references, text read as numbers, and individual functions.
pub fn calculate_workbook(
    workbook: &WorkbookSnapshot,
    options: CalculationOptions,
) -> CalculationSnapshot {
    pipeline::calculate_workbook(workbook, options)
}
