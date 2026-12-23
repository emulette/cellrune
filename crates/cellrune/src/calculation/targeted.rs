//! Bounded, immutable calculation of explicitly requested cells.

use super::{CalculationCellId, CalculationCellResult, CalculationOptions, CancellationToken};
use crate::{
    CellContent, CellRange, CellValue, FormulaMetadata, Provenance, ProviderIdentity, SavedResult,
    SheetId, WorkbookDraft, WorkbookFingerprint, WorkbookSnapshot,
};
use std::collections::{BTreeMap, BTreeSet};

mod errors;
#[cfg(test)]
mod formula_evaluation_tests;
pub use errors::{TargetCalculationError, TargetCalculationErrorCode};

/// Rows and columns of an array region the engine laid out on the grid.
pub(super) const VALIDATED_RANGE: &str = "an array region lies on the grid";

/// A rectangular set of requested cells on one sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalculationTarget {
    sheet_id: SheetId,
    range: CellRange,
}

impl CalculationTarget {
    /// Constructs a target from validated sheet and range values.
    pub const fn new(sheet_id: SheetId, range: CellRange) -> Self {
        Self { sheet_id, range }
    }
    /// Constructs a single-cell target.
    pub fn cell(cell: CalculationCellId) -> Self {
        Self::new(
            cell.sheet_id(),
            CellRange::from_ordered(cell.address(), cell.address()),
        )
    }
    /// Returns the target sheet.
    pub const fn sheet_id(self) -> SheetId {
        self.sheet_id
    }
    /// Returns the requested range.
    pub const fn range(self) -> CellRange {
        self.range
    }
}

/// What a targeted calculation does with a precedent formula of a requested cell that it cannot
/// calculate, such as one calling a function CellRune does not support.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum UncalculablePrecedents {
    /// The requested cells reading it are unavailable too.
    #[default]
    Unavailable,
    /// The precedent takes its saved result, the value the spreadsheet app that saved the file
    /// calculated, when that result is still current: the file does not ask its host to
    /// recalculate on open, or only because a marked minimal write set that, the file is not in
    /// manual calculation mode, and no edit of the session reaches the precedent. The precedent
    /// must be a single-cell formula on a sheet of the file, not one the session added, copied, or
    /// imported, that reads no volatile function, directly or through other formulas. A precedent
    /// CellRune calculates is calculated either way. A requested cell CellRune cannot calculate
    /// still reports so, while the requested cells reading it take its saved result.
    /// [`TargetCalculationResult::saved_precedents`] names the precedents a value went through.
    SavedResult,
}

/// The saved results a targeted calculation may give the precedents it cannot calculate.
#[derive(Debug, Clone)]
pub(crate) struct SavedResultTrust {
    /// The formulas the session's edits can have made out of date since the file was saved.
    edited: BTreeSet<CalculationCellId>,
    /// The sheets whose saved results come from the file and which the session did not create: a
    /// copy takes its source's saved results, which edits made before the copy can leave out of
    /// date, and an added or imported sheet's come from elsewhere.
    sheets: BTreeSet<SheetId>,
}

impl SavedResultTrust {
    /// Returns the trust in `draft`'s saved results: none for a workbook not read from a file, one
    /// whose file asks its host to recalculate every formula on open, which writers set when they
    /// save placeholder results, unless a minimal write that asked it left a mark the file still
    /// matches, or one in manual calculation mode, whose results may predate its inputs.
    pub(crate) fn of(draft: &WorkbookDraft) -> Option<Self> {
        let document = draft.source_document()?;
        let source = document.workbook();
        if !crate::xlsx::saved_results_current(document)
            || source.calculation_hints().mode() == Some(crate::CalculationMode::Manual)
        {
            return None;
        }
        let sheets = draft
            .workbook()
            .sheets()
            .iter()
            .map(|sheet| sheet.id())
            .filter(|id| source.sheet_by_id(*id).is_some())
            .collect();
        Some(Self {
            edited: crate::xlsx::formulas_edits_reach(draft, source),
            sheets,
        })
    }

    /// Returns the saved result of the formula at `cell` when it can stand for the formula's
    /// value: a present result of a single-cell formula of a sheet from the file, which no edit
    /// reached and which the file does not recalculate whenever it calculates.
    pub(crate) fn value(
        &self,
        workbook: &WorkbookSnapshot,
        cell: CalculationCellId,
    ) -> Option<CellValue> {
        if self.edited.contains(&cell) || !self.sheets.contains(&cell.sheet_id()) {
            return None;
        }
        let source = workbook
            .sheet_by_id(cell.sheet_id())?
            .cell(cell.address())?;
        let CellContent::Formula(formula) = source.content() else {
            return None;
        };
        if formula.recalculate_always() {
            return None;
        }
        match (formula.metadata(), formula.saved_result()) {
            (
                FormulaMetadata::Normal | FormulaMetadata::Shared { .. },
                SavedResult::Present(value),
            ) => Some(value.clone()),
            _ => None,
        }
    }
}

/// Request-wide limits independent of per-formula calculation limits.
///
/// The defaults are 1,024 targets, 10,000 result cells, and 100,000 evaluated cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TargetCalculationLimits {
    max_targets: usize,
    max_result_cells: usize,
    max_evaluated_cells: usize,
}

impl Default for TargetCalculationLimits {
    fn default() -> Self {
        Self {
            max_targets: 1_024,
            max_result_cells: 10_000,
            max_evaluated_cells: 100_000,
        }
    }
}

impl TargetCalculationLimits {
    /// Constructs non-zero request limits.
    ///
    /// # Errors
    /// Returns an invalid-limits error for zero limits.
    pub fn new(
        max_targets: usize,
        max_result_cells: usize,
        max_evaluated_cells: usize,
    ) -> Result<Self, TargetCalculationError> {
        if [max_targets, max_result_cells, max_evaluated_cells].contains(&0) {
            return Err(TargetCalculationError::new(
                TargetCalculationErrorCode::InvalidLimits,
            ));
        }
        Ok(Self {
            max_targets,
            max_result_cells,
            max_evaluated_cells,
        })
    }
    /// Returns the maximum number of input rectangles.
    pub const fn max_targets(self) -> usize {
        self.max_targets
    }
    /// Returns the maximum number of distinct requested cells.
    pub const fn max_result_cells(self) -> usize {
        self.max_result_cells
    }
    /// Returns the maximum number of formula evaluations.
    pub const fn max_evaluated_cells(self) -> usize {
        self.max_evaluated_cells
    }
}

/// Immutable values for explicitly requested cells, never a complete workbook calculation.
///
/// It holds the requested cells only, so it cannot stand in for the [`crate::CalculationSnapshot`]
/// that saving a recalculated workbook needs.
#[derive(Debug, Clone)]
pub struct TargetCalculationResult {
    pub(super) cells: BTreeMap<CalculationCellId, CalculationCellResult>,
    pub(super) source_revision: u64,
    pub(super) source_fingerprint: WorkbookFingerprint,
    pub(super) provenance: Provenance,
    pub(super) options: CalculationOptions,
    pub(super) limits: TargetCalculationLimits,
    pub(super) evaluated_count: usize,
    pub(super) parsed_formula_count: usize,
    pub(super) reused_count: usize,
    pub(super) saved_precedents: BTreeMap<CalculationCellId, Vec<CalculationCellId>>,
    /// The array each requested anchor spills, when the request collects them.
    pub(super) spills: BTreeMap<CalculationCellId, (CellRange, Vec<CellValue>)>,
}

impl TargetCalculationResult {
    /// Returns the precedent formulas `cell`'s formula reads, directly or through other formulas,
    /// whose saved result stood for their value with [`UncalculablePrecedents::SavedResult`], so
    /// that the value may carry the spreadsheet app's calculation of them; empty for a value
    /// CellRune calculated throughout.
    pub fn saved_precedents(&self, cell: CalculationCellId) -> &[CalculationCellId] {
        self.saved_precedents.get(&cell).map_or(&[], Vec::as_slice)
    }

    /// Returns one requested cell; unrequested cells are absent.
    pub fn cell(&self, cell: CalculationCellId) -> Option<&CalculationCellResult> {
        self.cells.get(&cell)
    }
    /// Iterates distinct requested cells in sheet-ID and row-major order.
    pub fn cells(
        &self,
    ) -> impl ExactSizeIterator<Item = (CalculationCellId, &CalculationCellResult)> {
        self.cells.iter().map(|(cell, result)| (*cell, result))
    }
    /// Returns the number of requested results.
    pub fn len(&self) -> usize {
        self.cells.len()
    }
    /// Returns whether the result is empty.
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }
    /// Returns the immutable source revision.
    pub const fn source_revision(&self) -> u64 {
        self.source_revision
    }
    /// Returns the semantic identity of the source.
    pub const fn source_fingerprint(&self) -> WorkbookFingerprint {
        self.source_fingerprint
    }
    /// Returns source and calculation provider provenance.
    pub const fn provenance(&self) -> &Provenance {
        &self.provenance
    }
    /// Returns the deterministic calculation options.
    pub const fn options(&self) -> CalculationOptions {
        self.options
    }
    /// Returns the request-wide resource limits.
    pub const fn limits(&self) -> TargetCalculationLimits {
        self.limits
    }
    /// Returns evaluator invocations, including precedents, dynamic-reference retries, and the
    /// second pass that follows the discovery of a spill.
    pub const fn evaluated_count(&self) -> usize {
        self.evaluated_count
    }
    /// Returns the number of formula cells parsed by this request.
    pub const fn parsed_formula_count(&self) -> usize {
        self.parsed_formula_count
    }
    /// Returns the number of requested formula results reused from a current complete snapshot.
    pub const fn reused_count(&self) -> usize {
        self.reused_count
    }
}

/// Calculates requested cells and their required precedents without changing the source.
///
/// No earlier calculation is needed. Only the requested formulas and the precedents they need are
/// parsed and evaluated, so a cycle or an unsupported formula elsewhere has no effect. Overlapping
/// targets count once. A requested literal returns its value and an empty cell a blank. Saved
/// formula results are never read.
///
/// A requested cell of a legacy array or of a declared spill range calculates the whole array. A
/// spill without a declared range is found only when its anchor is a target or a precedent: request
/// the anchor too, or calculate the workbook, when cells it may fill are read.
///
/// # Errors
/// Returns a stable request error for invalid targets, resource limits or cancellation, never part
/// of the requested cells.
pub fn calculate_targets(
    workbook: &WorkbookSnapshot,
    targets: &[CalculationTarget],
    options: CalculationOptions,
    limits: TargetCalculationLimits,
    cancellation: CancellationToken,
) -> Result<TargetCalculationResult, TargetCalculationError> {
    let cells = normalize_targets(workbook, targets, limits, &cancellation)?;
    super::eval::Engine::calculate_targets(
        workbook,
        &cells,
        options,
        limits,
        None,
        false,
        &cancellation,
    )
}

/// One formula calculated as if entered in a cell, without writing it to the workbook.
#[derive(Debug, Clone, PartialEq)]
pub struct FormulaEvaluation {
    result: CalculationCellResult,
    spill: Option<(CellRange, Vec<CellValue>)>,
}

impl FormulaEvaluation {
    /// Returns the cell's result: its value, the top-left value of an array, or why it is
    /// unavailable.
    pub const fn result(&self) -> &CalculationCellResult {
        &self.result
    }

    /// Returns the range an array result spills over from the cell and its values in row-major
    /// order, when the result is an array of more than one cell that spills.
    pub fn spill(&self) -> Option<(CellRange, &[CellValue])> {
        self.spill
            .as_ref()
            .map(|(range, values)| (*range, values.as_slice()))
    }
}

/// Why a formula could not be evaluated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormulaEvaluationError {
    /// The formula cannot be entered in the cell.
    Validation(crate::ValidationError),
    /// The calculation exceeded a request limit or was cancelled.
    Calculation(TargetCalculationError),
}

impl std::fmt::Display for FormulaEvaluationError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Validation(error) => error.fmt(formatter),
            Self::Calculation(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for FormulaEvaluationError {}

/// Calculates `formula` as if entered as a dynamic-array formula in `cell` of `draft`, with the
/// precedents it needs, and changes nothing. The formula replaces what the cell holds for this
/// calculation only, so a formula that reads its own cell is circular, and an array result spills
/// as it would there: blocked by cells holding content, it is `#SPILL!`. Precedents are
/// calculated as a targeted calculation calculates them.
///
/// # Errors
///
/// Returns a validation error when the formula cannot be entered in the cell, or a targeted
/// calculation error when the work, the spilled cells, or the request exceeds `limits` or the
/// calculation is cancelled. A spill of more than [`TargetCalculationLimits::max_result_cells`]
/// cells is [`TargetCalculationErrorCode::TargetLimitExceeded`].
pub fn evaluate_formula(
    draft: &WorkbookDraft,
    cell: CalculationCellId,
    formula: crate::FormulaText,
    options: CalculationOptions,
    limits: TargetCalculationLimits,
    cancellation: CancellationToken,
) -> Result<FormulaEvaluation, FormulaEvaluationError> {
    let mut scratch = draft.clone();
    scratch
        .set_cell_dynamic_formula(cell.sheet_id(), cell.address(), formula, None)
        .map_err(FormulaEvaluationError::Validation)?;
    let mut result = super::eval::Engine::calculate_targets(
        scratch.workbook(),
        &BTreeSet::from([cell]),
        options,
        limits,
        None,
        true,
        &cancellation,
    )
    .map_err(FormulaEvaluationError::Calculation)?;
    let spill = result.spills.remove(&cell);
    let result = result
        .cells
        .remove(&cell)
        .expect("the evaluated cell is requested");
    Ok(FormulaEvaluation { result, spill })
}

pub(super) fn normalize_targets(
    workbook: &WorkbookSnapshot,
    targets: &[CalculationTarget],
    limits: TargetCalculationLimits,
    cancellation: &CancellationToken,
) -> Result<BTreeSet<CalculationCellId>, TargetCalculationError> {
    use TargetCalculationErrorCode as Code;
    if cancellation.is_cancelled() {
        return Err(TargetCalculationError::new(Code::Cancelled));
    }
    if targets.is_empty() {
        return Err(TargetCalculationError::new(Code::EmptyTargets));
    }
    if targets.len() > limits.max_targets {
        return Err(TargetCalculationError::new(Code::TargetLimitExceeded));
    }
    let mut cells = BTreeSet::new();
    for target in targets {
        if workbook.sheet_by_id(target.sheet_id).is_none() {
            return Err(TargetCalculationError::new(Code::SheetNotFound));
        }
        let count = u64::from(target.range.height()) * u64::from(target.range.width());
        if count > limits.max_result_cells as u64 {
            return Err(TargetCalculationError::result_limit(count));
        }
        for row in target.range.start().row().get()..=target.range.end().row().get() {
            for column in target.range.start().column().get()..=target.range.end().column().get() {
                if cancellation.is_cancelled() {
                    return Err(TargetCalculationError::new(Code::Cancelled));
                }
                let address = crate::CellAddress::from_indices(row, column)
                    .expect(errors::VALIDATED_COORDINATES);
                cells.insert(CalculationCellId::new(target.sheet_id, address));
                if cells.len() > limits.max_result_cells {
                    return Err(TargetCalculationError::result_limit(cells.len() as u64));
                }
            }
        }
    }
    Ok(cells)
}

pub(super) fn source_provenance(workbook: &WorkbookSnapshot) -> Provenance {
    Provenance::new(
        ProviderIdentity::calculator(),
        workbook.provenance().input_hash(),
    )
}
