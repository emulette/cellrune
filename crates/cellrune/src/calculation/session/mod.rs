use std::borrow::Cow;
use std::collections::{BTreeSet, VecDeque};
use std::sync::Arc;

use super::eval::{CompiledWorkbook, RecompiledWorkbook, clone_set_cancellable};
use super::formula_rewrite::{FormulaRewriteBudget, FormulaRewriteError, FormulaRewriteLimits};
use super::functions::descriptor::Volatility;
use super::pipeline::{calculate_and_compile, calculate_from_compiled};
use crate::draft::{
    BatchExecutionError, TableMaterializationBudget, TableMaterializationError,
    rewrite_limit_detail,
};
use crate::{
    CalculationCellId, CalculationOptions, CalculationSnapshot, EditBatch, EditReceipt,
    ValidationError, WorkbookDraft, WorkbookSnapshot,
};

mod delta;
mod dependencies;
mod error;
mod impact;
mod limits;
mod targeted;
mod transaction;
pub use targeted::{CompletedTargetCalculation, PreparedTargetCalculation};

pub use delta::{CalculationDelta, CalculationDeltaCell, CalculationDeltaPage};
use delta::{DeltaMetadata, build_delta, build_empty_delta, build_incremental_delta};
pub use dependencies::{
    AffectedFormulas, CellDependents, CellPrecedents, Dependent, Precedent, PrecedentKind,
};
use error::stale_calculation_cursor_detail;
pub use error::{SessionError, SessionErrorCode};
use impact::{
    affected_formulas, defined_name_readers, formula_cells, formula_cells_from_workbook,
    hidden_row_formulas, moved_cells, number_format_formulas, public_to_internal,
    sheet_name_readers, sheet_order_change, table_readers, tables_covered_by,
    value_dependent_formulas, volatile_input_formulas,
};
pub use limits::{CancellationToken, SessionLimits};
pub use transaction::{
    CompletedWorkbookTransaction, InstallDeltaBasisReason, PreparedWorkbookTransaction,
    TransactionAffectedFormula, TransactionDetailItem, TransactionDetailSection,
    TransactionImpactCause, TransactionImpactCoverage, TransactionImpactPage,
    TransactionInstallResultChange, TransactionIssueChange, TransactionIssueChangeKind,
    TransactionPageCursor, TransactionResultChange, WorkbookTransactionReceipt,
    WorkbookTransactionReport,
};

/// Caller-selected recalculation policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RecalculationMode {
    /// Select incremental calculation when its complete impact boundary is known, otherwise full.
    ///
    /// Edits of values and formulas evaluate the edited formulas and their dependents. A formula
    /// whose references depend on values, such as one calling `INDIRECT`, is evaluated with every
    /// edit, with its dependents. Edits of rows, columns, ranges, sheets, tables, and defined names
    /// also evaluate the formulas they rewrote and those reading what changed. When only the
    /// `TODAY()` serial, the `NOW()` serial, or the random seed differs from the installed
    /// calculation's options, the formulas reading the changed input and their dependents are
    /// evaluated.
    ///
    /// The whole workbook is calculated instead, for the [`CalculationDecisionReason`] the delta
    /// reports:
    ///
    /// - [`OptionsChanged`](CalculationDecisionReason::OptionsChanged) when any other option or
    ///   limit differs;
    /// - [`TopologyChanged`](CalculationDecisionReason::TopologyChanged) when an edited cell is or
    ///   was part of an array formula; when an edit leaves a formula whose references depend on
    ///   values in or behind a cycle; when the dependency graph could reach the limit
    ///   `max_dependency_edges`; when an edit of rows, columns, ranges, or sheets also rewrites a
    ///   defined name or a table; when such an edit, or one of tables or defined names, reaches
    ///   more than half of the formulas; when a defined name reads a sheet or table name an edit
    ///   changes; or when defined names change in a workbook that calls `INDIRECT`;
    /// - [`DynamicTopology`](CalculationDecisionReason::DynamicTopology) when a formula's
    ///   references move to other cells, when one whose references depend on values is in or behind
    ///   a cycle, or when a dynamic-array formula has no declared spill range.
    #[default]
    Auto,
    /// Require a safe incremental pass and return an error instead of falling back.
    ///
    /// It fails with [`SessionErrorCode::IncrementalUnsafe`] after formula or topology edits, with
    /// changed options other than the `TODAY()` serial, the `NOW()` serial, and the random seed,
    /// and, when anything changed, in a workbook holding a formula whose references depend on
    /// values or a dynamic-array formula without a declared spill range.
    Incremental,
    /// Evaluate every formula cell.
    Full,
}

/// Actual schedule used by one installed calculation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CalculationExecutionMode {
    /// Only dirty formula cells were evaluated.
    Incremental,
    /// Every schedulable formula cell was evaluated.
    Full,
}

/// Deterministic explanation for the selected calculation schedule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CalculationDecisionReason {
    /// No complete calculation state existed.
    InitialCalculation,
    /// The caller explicitly requested a full pass.
    FullRequested,
    /// The caller explicitly requested an incremental pass.
    IncrementalRequested,
    /// Auto mode selected a safe dirty-only pass.
    DirtySubset,
    /// No formula was dirty, so no evaluator work was required.
    NoDirtyFormulas,
    /// Formula, name, or sheet topology changed.
    TopologyChanged,
    /// Calculation options or workbook interpretation changed.
    OptionsChanged,
    /// Dynamic reference or undeclared spill topology requires a conservative full pass.
    DynamicTopology,
    /// Dirty formulas cover the complete compiled formula set.
    DirtySetCoversWorkbook,
}

/// Stateful workbook editor and persistent calculation engine.
///
/// The session keeps the draft, its parsed formulas and dependency graph, the installed
/// calculation, and a bounded history of deltas. A failed operation leaves all of them unchanged.
#[derive(Debug)]
pub struct WorkbookCalculationSession {
    draft: WorkbookDraft,
    compiled: Option<Arc<CompiledWorkbook>>,
    calculation: Option<Arc<CalculationSnapshot>>,
    calculation_options: Option<CalculationOptions>,
    dirty: BTreeSet<CalculationCellId>,
    /// Cells that gained, lost, or replaced a formula since `compiled` was built, which the next
    /// automatic recalculation applies to it locally.
    formula_edits: BTreeSet<CalculationCellId>,
    calculation_changes_pending: bool,
    requires_full_rebuild: bool,
    limits: SessionLimits,
    next_cursor: u64,
    history: VecDeque<CalculationDelta>,
}

impl WorkbookCalculationSession {
    /// Creates a session around an existing mutable workbook draft.
    pub fn new(draft: WorkbookDraft) -> Self {
        Self::with_limits(draft, SessionLimits::default())
    }

    /// Creates a session with explicit state and response limits.
    pub fn with_limits(draft: WorkbookDraft, limits: SessionLimits) -> Self {
        Self {
            draft,
            compiled: None,
            calculation: None,
            calculation_options: None,
            dirty: BTreeSet::new(),
            formula_edits: BTreeSet::new(),
            calculation_changes_pending: false,
            requires_full_rebuild: true,
            limits,
            next_cursor: 1,
            history: VecDeque::new(),
        }
    }

    /// Creates a new workbook session containing `Sheet1`.
    pub fn create() -> Self {
        Self::new(WorkbookDraft::new())
    }

    /// Returns the current immutable workbook snapshot.
    pub fn workbook(&self) -> &WorkbookSnapshot {
        self.draft.workbook()
    }

    /// Returns the mutable draft used by verified writers.
    pub const fn draft(&self) -> &WorkbookDraft {
        &self.draft
    }

    /// Returns the installed complete calculation, when available.
    pub fn calculation(&self) -> Option<&CalculationSnapshot> {
        self.calculation.as_deref()
    }

    /// Returns the configured session limits.
    pub const fn limits(&self) -> SessionLimits {
        self.limits
    }

    /// Applies one atomic batch after checking the caller's expected revision.
    ///
    /// # Errors
    ///
    /// Returns a stable session error for an outdated revision, empty or excessive batch, or a
    /// workbook validation error if any operation or final invariant fails.
    pub fn apply_changes(
        &mut self,
        expected_revision: u64,
        batch: EditBatch,
    ) -> Result<EditReceipt, ApplyChangesError> {
        let prepared = self.prepare_changes(expected_revision, batch)?;
        self.install_changes(prepared)
    }

    /// Stages one atomic batch without changing the live session.
    ///
    /// The returned batch can be inspected by a communication layer before installation, for
    /// example to enforce a response budget without reporting failure after an edit committed.
    ///
    /// # Errors
    ///
    /// Returns a stable session error for an outdated revision, empty or excessive batch, or a
    /// workbook validation error if any operation or final invariant fails.
    pub fn prepare_changes(
        &self,
        expected_revision: u64,
        batch: EditBatch,
    ) -> Result<PreparedEditBatch, ApplyChangesError> {
        self.prepare_changes_with_cancellation(expected_revision, batch, &CancellationToken::new())
    }

    /// Stages one atomic edit batch with cooperative cancellation.
    ///
    /// Cancellation or resource exhaustion leaves the live session and semantic revision
    /// unchanged.
    ///
    /// # Errors
    ///
    /// Returns the same validation and revision errors as [`Self::prepare_changes`], plus
    /// [`SessionErrorCode::Cancelled`], [`SessionErrorCode::RewriteLimitExceeded`], or
    /// [`SessionErrorCode::TableMaterializationLimitExceeded`].
    pub fn prepare_changes_cancellable(
        &self,
        expected_revision: u64,
        batch: EditBatch,
        cancellation: &CancellationToken,
    ) -> Result<PreparedEditBatch, ApplyChangesError> {
        self.prepare_changes_with_cancellation(expected_revision, batch, cancellation)
    }

    fn prepare_changes_with_cancellation(
        &self,
        expected_revision: u64,
        batch: EditBatch,
        cancellation: &CancellationToken,
    ) -> Result<PreparedEditBatch, ApplyChangesError> {
        let current_revision = self.workbook().semantic_revision();
        if expected_revision != current_revision {
            return Err(SessionError::new(
                SessionErrorCode::RevisionMismatch,
                Some(format!(
                    "expected={expected_revision}, current={current_revision}"
                )),
            )
            .into());
        }
        if batch.is_empty() {
            return Err(SessionError::new(SessionErrorCode::EmptyBatch, None).into());
        }
        if batch.len() > self.limits.max_batch_operations {
            return Err(SessionError::new(
                SessionErrorCode::BatchLimitExceeded,
                Some(format!(
                    "operations={}, limit={}",
                    batch.len(),
                    self.limits.max_batch_operations
                )),
            )
            .into());
        }
        if cancellation.is_cancelled() {
            return Err(SessionError::new(SessionErrorCode::Cancelled, None).into());
        }
        let cancelled = || cancellation.is_cancelled();
        let mut draft = self
            .draft
            .clone_cancellable(&cancelled)
            .map_err(|()| SessionError::new(SessionErrorCode::Cancelled, None))?;
        let rewrite_limits = FormulaRewriteLimits {
            max_formulas: self.limits.max_rewrite_formulas,
            max_source_bytes: self.limits.max_rewrite_source_bytes,
            max_ast_nodes: self.limits.max_rewrite_ast_nodes,
            max_source_edits: self.limits.max_rewrite_source_edits,
        };
        let mut rewrite_budget = FormulaRewriteBudget::new(rewrite_limits, &cancelled);
        let mut materialization_budget =
            TableMaterializationBudget::new(self.limits.max_table_materialized_cells, &cancelled);
        let receipt = draft
            .apply_changes_controlled(batch, &mut rewrite_budget, &mut materialization_budget)
            .map_err(map_batch_execution_error)?;
        if cancellation.is_cancelled() {
            return Err(SessionError::new(SessionErrorCode::Cancelled, None).into());
        }
        let topology_or_metadata_changed =
            receipt.topology_changed() || receipt.calculation_metadata_changed();
        // Formula edits alone keep the compiled state, which the next automatic recalculation
        // updates for the edited cells.
        let mut local_formula_edits = receipt.cell_formulas_changed_topology_only()
            && !receipt.calculation_metadata_changed()
            && !self.requires_full_rebuild
            && self.compiled.is_some();
        // Cells a row, column, or range move shifted changed where they left and where they
        // landed, as formula and value edits there would change them.
        let mut calculation_changed_cells =
            if local_formula_edits && !receipt.moved_cell_sheets().is_empty() {
                let mut cells = receipt
                    .calculation_changed_cells()
                    .iter()
                    .copied()
                    .collect::<BTreeSet<_>>();
                cells.extend(
                    moved_cells(
                        self.workbook(),
                        draft.workbook(),
                        receipt.moved_cell_sheets(),
                        &cancelled,
                    )
                    .map_err(|()| SessionError::new(SessionErrorCode::Cancelled, None))?,
                );
                Cow::Owned(cells.into_iter().collect::<Vec<_>>())
            } else {
                Cow::Borrowed(receipt.calculation_changed_cells())
            };
        let mut edited_formulas = if local_formula_edits {
            formula_edit_cells(
                self.workbook(),
                draft.workbook(),
                &calculation_changed_cells,
            )
        } else {
            BTreeSet::new()
        };
        // A sheet added or renamed changes the formulas naming it or reading sheet names, which
        // recompile in place unless a defined name reads them.
        if local_formula_edits
            && !receipt.sheet_names_changed().is_empty()
            && let Some(compiled) = &self.compiled
        {
            match sheet_name_readers(
                draft.workbook(),
                compiled,
                receipt.sheet_names_changed(),
                &cancelled,
            )
            .map_err(|()| SessionError::new(SessionErrorCode::Cancelled, None))?
            {
                Some(readers) => {
                    add_readers(
                        &mut calculation_changed_cells,
                        &mut edited_formulas,
                        readers,
                    );
                }
                None => {
                    local_formula_edits = false;
                    edited_formulas.clear();
                }
            }
        }
        // Table edits change the formulas reading the tables, which recompile in place unless a
        // defined name names one of them.
        if local_formula_edits
            && receipt.local_table_edits()
            && let Some(compiled) = &self.compiled
        {
            match table_readers(
                self.workbook(),
                draft.workbook(),
                compiled,
                receipt.changed_table_ids(),
                &cancelled,
            )
            .map_err(|()| SessionError::new(SessionErrorCode::Cancelled, None))?
            {
                Some(readers) => {
                    add_readers(
                        &mut calculation_changed_cells,
                        &mut edited_formulas,
                        readers,
                    );
                }
                None => {
                    local_formula_edits = false;
                    edited_formulas.clear();
                }
            }
        }
        // Deleting, copying, importing, or moving sheets moves the compiled cells of every sheet
        // after them; the formulas on the sheets it adds and those reading what it moves
        // recompile in place, and those of the sheets it deletes leave the results.
        let mut sheet_order = None;
        if local_formula_edits
            && receipt.sheet_order_changed()
            && let Some(compiled) = &self.compiled
        {
            let change =
                sheet_order_change(self.workbook(), draft.workbook(), compiled, &cancelled)
                    .map_err(|()| SessionError::new(SessionErrorCode::Cancelled, None))?;
            match &change.readers {
                Some(readers) => {
                    let added =
                        moved_cells(self.workbook(), draft.workbook(), &change.added, &cancelled)
                            .map_err(|()| SessionError::new(SessionErrorCode::Cancelled, None))?;
                    edited_formulas.extend(formula_edit_cells(
                        self.workbook(),
                        draft.workbook(),
                        &added,
                    ));
                    let cells = calculation_changed_cells.to_mut();
                    cells.extend(added);
                    cells.sort_unstable();
                    cells.dedup();
                    add_readers(
                        &mut calculation_changed_cells,
                        &mut edited_formulas,
                        readers.clone(),
                    );
                    sheet_order = Some(change);
                }
                None => {
                    local_formula_edits = false;
                    edited_formulas.clear();
                }
            }
        }
        // Defined names set, removed, or renamed change the formulas reading them, which recompile
        // in place with the new names unless a formula or a name calls `INDIRECT`.
        let names_changed = local_formula_edits && receipt.defined_names_changed();
        if names_changed && let Some(compiled) = &self.compiled {
            match defined_name_readers(self.workbook(), draft.workbook(), compiled, &cancelled)
                .map_err(|()| SessionError::new(SessionErrorCode::Cancelled, None))?
            {
                Some(readers) => {
                    add_readers(
                        &mut calculation_changed_cells,
                        &mut edited_formulas,
                        readers,
                    );
                }
                None => {
                    local_formula_edits = false;
                    edited_formulas.clear();
                }
            }
        }
        // Compiling formulas one by one costs more than compiling the workbook once they are
        // most of it, so a move, a sheet change, or a name edit that reached that many compiles
        // it again.
        if (!receipt.moved_cell_sheets().is_empty()
            || !receipt.sheet_names_changed().is_empty()
            || receipt.local_table_edits()
            || receipt.sheet_order_changed()
            || receipt.defined_names_changed())
            && self.compiled.as_ref().is_some_and(|compiled| {
                edited_formulas.len().saturating_mul(2) > compiled.formula_count()
            })
        {
            local_formula_edits = false;
            edited_formulas.clear();
        }
        // The compiled state follows the sheets to their new indices, without the dependencies of
        // the formulas that recompile, unless a formula it keeps reads what the move changes.
        let mut next_compiled = None;
        if local_formula_edits
            && let (Some(change), Some(compiled)) = (&sheet_order, &self.compiled)
        {
            let recompiled = edited_formulas
                .iter()
                .filter_map(|cell| public_to_internal(self.workbook(), *cell))
                .collect::<BTreeSet<_>>();
            match compiled
                .with_sheets_moved(&change.indices, &recompiled, &cancelled)
                .map_err(|()| SessionError::new(SessionErrorCode::Cancelled, None))?
            {
                Some(moved) => next_compiled = Some(Arc::new(moved)),
                None => {
                    local_formula_edits = false;
                    edited_formulas.clear();
                }
            }
        }
        // The compiled state takes the new names, whose positions the formulas it keeps resolve
        // names by.
        if local_formula_edits
            && names_changed
            && let Some(compiled) = next_compiled.as_ref().or(self.compiled.as_ref())
        {
            next_compiled = Some(Arc::new(compiled.with_defined_names(draft.workbook())));
        }
        let formulas_edited = !edited_formulas.is_empty();
        let next_requires_full_rebuild =
            self.requires_full_rebuild || (topology_or_metadata_changed && !local_formula_edits);
        let replacement_dirty_state = if (!topology_or_metadata_changed || local_formula_edits)
            && let Some(compiled) = next_compiled.as_ref().or(self.compiled.as_ref())
        {
            let mut dirty = affected_formulas(
                draft.workbook(),
                compiled,
                self.calculation.as_deref(),
                &calculation_changed_cells,
                &self.dirty,
                &cancelled,
            )
            .map_err(|()| SessionError::new(SessionErrorCode::Cancelled, None))?;
            dirty.extend(edited_formulas.iter().copied());
            if local_formula_edits && let Some(change) = &sheet_order {
                dirty.extend(change.removed.iter().copied());
            }
            if receipt.number_formats_changed() {
                let readers = number_format_formulas(draft.workbook(), compiled, &cancelled)
                    .map_err(|()| SessionError::new(SessionErrorCode::Cancelled, None))?;
                dirty.extend(readers.direct);
                dirty.extend(readers.transitive);
            }
            if receipt.hidden_rows_changed() {
                let readers = hidden_row_formulas(draft.workbook(), compiled, &cancelled)
                    .map_err(|()| SessionError::new(SessionErrorCode::Cancelled, None))?;
                dirty.extend(readers.direct);
                dirty.extend(readers.transitive);
            }
            dirty
        } else {
            clone_set_cancellable(&self.dirty, &cancelled)
                .map_err(|()| SessionError::new(SessionErrorCode::Cancelled, None))?
        };
        let next_formula_edits = if next_requires_full_rebuild {
            BTreeSet::new()
        } else {
            let mut edits = clone_set_cancellable(&self.formula_edits, &cancelled)
                .map_err(|()| SessionError::new(SessionErrorCode::Cancelled, None))?;
            edits.extend(edited_formulas);
            edits
        };
        let reads_changed_formats = receipt.number_formats_changed()
            && self
                .compiled
                .as_ref()
                .is_some_and(|compiled| !compiled.number_format_formulas().is_empty());
        let reads_hidden_rows = receipt.hidden_rows_changed()
            && self
                .compiled
                .as_ref()
                .is_some_and(|compiled| !compiled.hidden_row_formulas().is_empty());
        let next_calculation_changes_pending = self.calculation_changes_pending
            || !calculation_changed_cells.is_empty()
            || formulas_edited
            || reads_changed_formats
            || reads_hidden_rows;
        Ok(PreparedEditBatch {
            base_revision: current_revision,
            base_presentation_revision: self.draft.presentation_revision(),
            base_cursor: self.next_cursor,
            draft,
            receipt,
            replacement_dirty_state,
            next_formula_edits,
            next_requires_full_rebuild,
            next_calculation_changes_pending,
            next_compiled,
        })
    }

    /// Installs a previously staged edit batch if its source revision and calculation
    /// generation are still current.
    ///
    /// # Errors
    ///
    /// Returns [`SessionErrorCode::RevisionMismatch`] without changing the session when another
    /// edit, a presentation-only one included, was installed after the batch was prepared, or
    /// [`SessionErrorCode::StaleResult`] when a calculation was installed after the batch was
    /// prepared.
    pub fn install_changes(
        &mut self,
        prepared: PreparedEditBatch,
    ) -> Result<EditReceipt, ApplyChangesError> {
        let current_revision = self.workbook().semantic_revision();
        if current_revision != prepared.base_revision {
            return Err(SessionError::new(
                SessionErrorCode::RevisionMismatch,
                Some(format!(
                    "expected={}, current={current_revision}",
                    prepared.base_revision
                )),
            )
            .into());
        }
        if prepared.base_cursor != self.next_cursor {
            return Err(SessionError::new(
                SessionErrorCode::StaleResult,
                Some(stale_calculation_cursor_detail(
                    prepared.base_cursor,
                    self.next_cursor,
                )),
            )
            .into());
        }
        // A presentation-only batch keeps the semantic revision, so a batch prepared before one
        // was installed must not replace the draft that holds its edits.
        let current_presentation = self.draft.presentation_revision();
        if current_presentation != prepared.base_presentation_revision {
            return Err(SessionError::new(
                SessionErrorCode::RevisionMismatch,
                Some(format!(
                    "expected presentation={}, current presentation={current_presentation}",
                    prepared.base_presentation_revision
                )),
            )
            .into());
        }
        self.requires_full_rebuild = prepared.next_requires_full_rebuild;
        if let Some(compiled) = prepared.next_compiled {
            self.compiled = Some(compiled);
        }
        self.dirty = prepared.replacement_dirty_state;
        self.formula_edits = prepared.next_formula_edits;
        self.calculation_changes_pending = prepared.next_calculation_changes_pending;
        self.draft = prepared.draft;
        Ok(prepared.receipt)
    }

    /// Captures an immutable calculation job that can run without holding the session lock.
    ///
    /// # Errors
    ///
    /// Returns [`SessionErrorCode::CalculationUninitialized`] or
    /// [`SessionErrorCode::IncrementalUnsafe`] when forced incremental calculation lacks a complete
    /// safe state, and [`SessionErrorCode::Cancelled`] when cancelled.
    pub fn prepare_recalculation(
        &self,
        mode: RecalculationMode,
        options: CalculationOptions,
        cancellation: CancellationToken,
    ) -> Result<PreparedCalculation, SessionError> {
        let cancelled = || cancellation.is_cancelled();
        if cancelled() {
            return Err(SessionError::new(SessionErrorCode::Cancelled, None));
        }
        let current_revision = self.workbook().semantic_revision();
        let previous_revision = self
            .calculation
            .as_ref()
            .map_or(current_revision, |calculation| {
                calculation.source_revision()
            });
        if let Some(previous) = &self.calculation
            && previous.source_revision() > current_revision
        {
            return Err(SessionError::new(
                SessionErrorCode::StateRevisionMismatch,
                Some(format!(
                    "calculation={}, workbook={current_revision}",
                    previous.source_revision()
                )),
            ));
        }

        let changed_volatile_inputs = match self.calculation_options {
            Some(previous) if previous != options => volatile_input_changes(previous, options),
            _ => Some(Vec::new()),
        };
        let options_changed = changed_volatile_inputs.is_none();
        let no_state = self.calculation.is_none() || self.compiled.is_none();
        let compiled_limit_changed = self
            .compiled
            .as_ref()
            .is_some_and(|compiled| compiled.limits() != options.limits());
        // A table whose readers all recompile in place with the pending formula edits needs no
        // compiling.
        let table_topology_changed = match &self.compiled {
            Some(compiled) => {
                let changed = compiled
                    .changed_table_topologies(self.workbook(), &cancelled)
                    .map_err(|()| SessionError::new(SessionErrorCode::Cancelled, None))?;
                !changed.is_empty()
                    && !tables_covered_by(
                        self.workbook(),
                        compiled,
                        &changed,
                        &self.formula_edits,
                        &cancelled,
                    )
                    .map_err(|()| SessionError::new(SessionErrorCode::Cancelled, None))?
            }
            None => false,
        };
        let structural_rebuild = no_state
            || self.requires_full_rebuild
            || compiled_limit_changed
            || table_topology_changed;
        // A changed volatile input dirties the formulas that read it, as an edit dirties the
        // formulas that read the edited cell.
        let volatile_dirty = match (&self.compiled, changed_volatile_inputs) {
            (Some(compiled), Some(changed)) if !structural_rebuild && !changed.is_empty() => {
                volatile_input_formulas(self.workbook(), compiled, &changed, &cancelled)
                    .map_err(|()| SessionError::new(SessionErrorCode::Cancelled, None))?
            }
            _ => BTreeSet::new(),
        };
        let changes_pending = self.calculation_changes_pending || !volatile_dirty.is_empty();
        // A requested incremental pass needs targets that hold for any values. Another pass
        // evaluates the formulas whose references depend on values with every edit instead.
        let unsafe_dynamic = changes_pending
            && self.compiled.as_ref().is_some_and(|compiled| {
                if mode == RecalculationMode::Incremental {
                    !compiled.incremental_safe()
                } else {
                    !compiled.follows_edits()
                }
            });
        let value_dependent_dirty = match &self.compiled {
            Some(compiled) if changes_pending && !structural_rebuild && !unsafe_dynamic => {
                value_dependent_formulas(self.workbook(), compiled, &cancelled)
                    .map_err(|()| SessionError::new(SessionErrorCode::Cancelled, None))?
            }
            _ => BTreeSet::new(),
        };
        // Only an automatic recalculation updates the compiled state for formula edits; a
        // requested mode compiles the workbook again.
        let formula_edits_pending = !self.formula_edits.is_empty();
        let compile_required = structural_rebuild
            || unsafe_dynamic
            || (formula_edits_pending && mode != RecalculationMode::Auto);
        let pending_dirty = if volatile_dirty.is_empty() && value_dependent_dirty.is_empty() {
            Cow::Borrowed(&self.dirty)
        } else {
            let mut dirty = clone_set_cancellable(&self.dirty, &cancelled)
                .map_err(|()| SessionError::new(SessionErrorCode::Cancelled, None))?;
            dirty.extend(volatile_dirty);
            dirty.extend(value_dependent_dirty);
            Cow::Owned(dirty)
        };

        let (execution_mode, reason) = match mode {
            RecalculationMode::Full => (
                CalculationExecutionMode::Full,
                CalculationDecisionReason::FullRequested,
            ),
            RecalculationMode::Incremental if no_state => {
                return Err(SessionError::new(
                    SessionErrorCode::CalculationUninitialized,
                    None,
                ));
            }
            RecalculationMode::Incremental
                if compile_required || options_changed || unsafe_dynamic =>
            {
                return Err(SessionError::new(
                    SessionErrorCode::IncrementalUnsafe,
                    Some(incremental_unsafe_detail(
                        self.requires_full_rebuild
                            || table_topology_changed
                            || formula_edits_pending,
                        options_changed || compiled_limit_changed,
                        unsafe_dynamic,
                    )),
                ));
            }
            RecalculationMode::Incremental => (
                CalculationExecutionMode::Incremental,
                if pending_dirty.is_empty() {
                    CalculationDecisionReason::NoDirtyFormulas
                } else {
                    CalculationDecisionReason::IncrementalRequested
                },
            ),
            RecalculationMode::Auto if no_state => (
                CalculationExecutionMode::Full,
                CalculationDecisionReason::InitialCalculation,
            ),
            RecalculationMode::Auto if self.requires_full_rebuild || table_topology_changed => (
                CalculationExecutionMode::Full,
                CalculationDecisionReason::TopologyChanged,
            ),
            RecalculationMode::Auto if options_changed || compiled_limit_changed => (
                CalculationExecutionMode::Full,
                CalculationDecisionReason::OptionsChanged,
            ),
            RecalculationMode::Auto if unsafe_dynamic => (
                CalculationExecutionMode::Full,
                CalculationDecisionReason::DynamicTopology,
            ),
            RecalculationMode::Auto
                if self.compiled.as_ref().is_some_and(|compiled| {
                    !pending_dirty.is_empty() && pending_dirty.len() >= compiled.formula_count()
                }) =>
            {
                (
                    CalculationExecutionMode::Full,
                    CalculationDecisionReason::DirtySetCoversWorkbook,
                )
            }
            RecalculationMode::Auto if pending_dirty.is_empty() => (
                CalculationExecutionMode::Incremental,
                CalculationDecisionReason::NoDirtyFormulas,
            ),
            RecalculationMode::Auto => (
                CalculationExecutionMode::Incremental,
                CalculationDecisionReason::DirtySubset,
            ),
        };

        // A full pass over formula edits compiles the workbook again rather than its stale state.
        let compile_required = compile_required
            || (formula_edits_pending && execution_mode == CalculationExecutionMode::Full);
        let formula_edits = if compile_required {
            BTreeSet::new()
        } else {
            clone_set_cancellable(&self.formula_edits, &cancelled)
                .map_err(|()| SessionError::new(SessionErrorCode::Cancelled, None))?
        };
        let dirty = if execution_mode == CalculationExecutionMode::Full {
            match self.compiled.as_deref() {
                Some(compiled) if !compile_required => {
                    formula_cells(self.workbook(), compiled, &cancelled)
                }
                _ => formula_cells_from_workbook(self.workbook(), &cancelled),
            }
        } else {
            match pending_dirty {
                Cow::Borrowed(dirty) => clone_set_cancellable(dirty, &cancelled),
                Cow::Owned(dirty) => Ok(dirty),
            }
        }
        .map_err(|()| SessionError::new(SessionErrorCode::Cancelled, None))?;
        let workbook = self.draft.shared_workbook();
        let compiled = self.compiled.as_ref().map(Arc::clone);
        let previous = self.calculation.as_ref().map(Arc::clone);
        if cancelled() {
            return Err(SessionError::new(SessionErrorCode::Cancelled, None));
        }
        Ok(PreparedCalculation {
            workbook,
            expected_revision: current_revision,
            base_cursor: self.next_cursor,
            base_revision: previous_revision,
            options,
            execution_mode,
            reason,
            compile_required,
            compiled,
            previous,
            dirty,
            formula_edits,
            cancellation,
            limits: self.limits,
        })
    }

    /// Installs a completed calculation only if its workbook and calculation state are current.
    ///
    /// # Errors
    ///
    /// Returns [`SessionErrorCode::StaleResult`] or [`SessionErrorCode::Cancelled`] without
    /// changing the installed state.
    pub fn install(
        &mut self,
        completed: CompletedCalculation,
    ) -> Result<CalculationDelta, SessionError> {
        self.check_install(&completed)?;
        let CompletedCalculation {
            options,
            compiled,
            calculation,
            mut delta,
            cancellation,
            ..
        } = completed;
        delta.cursor = self.next_cursor;
        // The history keeps the delta the calculation made, and the caller receives a copy.
        let returned = delta
            .clone_cancellable(&|| cancellation.is_cancelled())
            .map_err(|()| SessionError::new(SessionErrorCode::Cancelled, None))?;
        if cancellation.is_cancelled() {
            return Err(SessionError::new(SessionErrorCode::Cancelled, None));
        }
        self.next_cursor = delta.cursor().checked_add(1).ok_or_else(|| {
            SessionError::new(
                SessionErrorCode::DeltaLimitExceeded,
                Some("delta cursor exhausted".to_owned()),
            )
        })?;
        self.compiled = Some(compiled);
        self.calculation = Some(calculation);
        self.calculation_options = Some(options);
        self.dirty.clear();
        self.formula_edits.clear();
        self.calculation_changes_pending = false;
        self.requires_full_rebuild = false;
        self.history.push_back(delta);
        while self.history.len() > self.limits.max_retained_deltas {
            self.history.pop_front();
        }
        Ok(returned)
    }

    /// Returns the exact delta that installing a completed calculation would commit.
    ///
    /// This validates cancellation, revision, and cursor state without changing the session.
    ///
    /// # Errors
    ///
    /// Returns [`SessionErrorCode::Cancelled`], [`SessionErrorCode::StaleResult`], or
    /// [`SessionErrorCode::DeltaLimitExceeded`] without changing installed state.
    pub fn preview_install(
        &self,
        completed: &CompletedCalculation,
    ) -> Result<CalculationDelta, SessionError> {
        self.check_install(completed)?;
        let mut delta = completed
            .delta
            .clone_cancellable(&|| completed.cancellation.is_cancelled())
            .map_err(|()| SessionError::new(SessionErrorCode::Cancelled, None))?;
        if completed.cancellation.is_cancelled() {
            return Err(SessionError::new(SessionErrorCode::Cancelled, None));
        }
        delta.cursor = self.next_cursor;
        Ok(delta)
    }

    /// Checks that a completed calculation is not cancelled and was made from the current
    /// workbook revision and delta cursor, which has a successor.
    fn check_install(&self, completed: &CompletedCalculation) -> Result<(), SessionError> {
        if completed.cancellation.is_cancelled() {
            return Err(SessionError::new(SessionErrorCode::Cancelled, None));
        }
        let current_revision = self.workbook().semantic_revision();
        if completed.expected_revision != current_revision {
            return Err(SessionError::new(
                SessionErrorCode::StaleResult,
                Some(format!(
                    "calculated={}, current={current_revision}",
                    completed.expected_revision
                )),
            ));
        }
        if completed.base_cursor != self.next_cursor {
            return Err(SessionError::new(
                SessionErrorCode::StaleResult,
                Some(stale_calculation_cursor_detail(
                    completed.base_cursor,
                    self.next_cursor,
                )),
            ));
        }
        self.next_cursor.checked_add(1).ok_or_else(|| {
            SessionError::new(
                SessionErrorCode::DeltaLimitExceeded,
                Some("delta cursor exhausted".to_owned()),
            )
        })?;
        Ok(())
    }

    /// Prepares, runs, and installs one calculation synchronously.
    ///
    /// # Errors
    ///
    /// Returns a stable session error for unsafe incremental mode, cancellation, resource limits,
    /// or a stale installation.
    pub fn recalculate(
        &mut self,
        mode: RecalculationMode,
        options: CalculationOptions,
        cancellation: CancellationToken,
    ) -> Result<CalculationDelta, SessionError> {
        let prepared = self.prepare_recalculation(mode, options, cancellation)?;
        let completed = prepared.run()?;
        self.install(completed)
    }

    /// Returns complete installed deltas after an exclusive cursor.
    ///
    /// A zero cursor starts at the oldest retained delta. A zero limit selects the configured page
    /// maximum.
    ///
    /// # Errors
    ///
    /// Returns a stable error for an expired cursor or excessive page size.
    pub fn changes_since(
        &self,
        cursor: u64,
        limit: usize,
    ) -> Result<CalculationDeltaPage, SessionError> {
        let limit = if limit == 0 {
            self.limits.max_delta_page
        } else {
            limit
        };
        if limit > self.limits.max_delta_page {
            return Err(SessionError::new(
                SessionErrorCode::PageLimitExceeded,
                Some(format!(
                    "requested={limit}, limit={}",
                    self.limits.max_delta_page
                )),
            ));
        }
        if let Some(oldest) = self.history.front()
            && cursor != 0
            && cursor < oldest.cursor().saturating_sub(1)
        {
            return Err(SessionError::new(
                SessionErrorCode::CursorExpired,
                Some(format!("cursor={cursor}, oldest={}", oldest.cursor())),
            ));
        }
        let available = self
            .history
            .iter()
            .filter(|delta| delta.cursor() > cursor)
            .collect::<Vec<_>>();
        let deltas = available
            .iter()
            .take(limit)
            .map(|delta| (*delta).clone())
            .collect::<Vec<_>>();
        let next_cursor = (available.len() > deltas.len())
            .then(|| deltas.last().map_or(cursor, CalculationDelta::cursor));
        Ok(CalculationDeltaPage::new(cursor, next_cursor, deltas))
    }
}

impl Default for WorkbookCalculationSession {
    fn default() -> Self {
        Self::create()
    }
}

/// An atomic workbook edit batch staged for guarded installation.
#[derive(Debug)]
pub struct PreparedEditBatch {
    base_revision: u64,
    base_presentation_revision: u64,
    base_cursor: u64,
    draft: WorkbookDraft,
    receipt: EditReceipt,
    replacement_dirty_state: BTreeSet<CalculationCellId>,
    next_formula_edits: BTreeSet<CalculationCellId>,
    next_requires_full_rebuild: bool,
    next_calculation_changes_pending: bool,
    /// The compiled state moved to the sheet order the batch leaves, when it moved sheets.
    next_compiled: Option<Arc<CompiledWorkbook>>,
}

impl PreparedEditBatch {
    /// Returns the workbook state that would be installed.
    pub fn workbook(&self) -> &WorkbookSnapshot {
        self.draft.workbook()
    }

    /// Returns the exact receipt that installation would commit.
    pub const fn receipt(&self) -> &EditReceipt {
        &self.receipt
    }
}

/// An immutable calculation job safe to execute outside a session lock.
#[derive(Debug)]
pub struct PreparedCalculation {
    workbook: Arc<WorkbookSnapshot>,
    expected_revision: u64,
    base_cursor: u64,
    base_revision: u64,
    options: CalculationOptions,
    execution_mode: CalculationExecutionMode,
    reason: CalculationDecisionReason,
    compile_required: bool,
    compiled: Option<Arc<CompiledWorkbook>>,
    previous: Option<Arc<CalculationSnapshot>>,
    dirty: BTreeSet<CalculationCellId>,
    /// Formula edits an incremental pass applies to `compiled` first.
    formula_edits: BTreeSet<CalculationCellId>,
    cancellation: CancellationToken,
    limits: SessionLimits,
}

impl PreparedCalculation {
    /// Returns the workbook revision captured by this job.
    pub const fn expected_revision(&self) -> u64 {
        self.expected_revision
    }

    /// Returns the execution mode selected for the job.
    ///
    /// An `Auto` job selected to apply formula edits incrementally runs in full when the compiled
    /// state cannot take them, and its delta then reports `Full` with `TopologyChanged` and every
    /// formula of the workbook as dirty. An `Auto` or `Full` job over the compiled state in which
    /// a formula's references move to other targets, such as an `INDIRECT` whose text changed,
    /// compiles the workbook again and runs in full, and its delta reports `Full` with
    /// `DynamicTopology`.
    pub const fn execution_mode(&self) -> CalculationExecutionMode {
        self.execution_mode
    }

    pub(super) fn dirty_cells(&self) -> &BTreeSet<CalculationCellId> {
        &self.dirty
    }

    pub(super) fn execute(&self) -> Result<CalculationRunResult, SessionError> {
        if self.cancellation.is_cancelled() {
            return Err(SessionError::new(SessionErrorCode::Cancelled, None));
        }
        let planned_evaluations = self.dirty.len();
        if planned_evaluations > self.limits.max_evaluated_cells {
            return Err(SessionError::new(
                SessionErrorCode::EvaluationLimitExceeded,
                Some(format!(
                    "planned={planned_evaluations}, limit={}",
                    self.limits.max_evaluated_cells
                )),
            ));
        }
        let dirty =
            (self.execution_mode == CalculationExecutionMode::Incremental).then_some(&self.dirty);
        if !self.compile_required && self.reason == CalculationDecisionReason::NoDirtyFormulas {
            let previous = self.previous.as_ref().ok_or_else(|| {
                SessionError::new(SessionErrorCode::CalculationUninitialized, None)
            })?;
            let compiled = self.compiled.as_ref().map(Arc::clone).ok_or_else(|| {
                SessionError::new(SessionErrorCode::CalculationUninitialized, None)
            })?;
            let calculation = Arc::new(
                previous
                    .rebase_source_cancellable(&self.workbook, self.options, &|| {
                        self.cancellation.is_cancelled()
                    })
                    .map_err(|()| SessionError::new(SessionErrorCode::Cancelled, None))?,
            );
            return Ok(CalculationRunResult {
                compiled,
                calculation,
                execution_mode: self.execution_mode,
                reason: self.reason,
                dirty_count: self.dirty.len(),
                evaluated_count: 0,
                evaluated_cells: BTreeSet::new(),
                parsed_formula_count: 0,
                function_iterations: 0,
                reference_cells: 0,
            });
        }
        let recompiled = self.recompile_formula_edits()?;
        let mut execution_mode = self.execution_mode;
        let mut reason = self.reason;
        let mut dirty_count = self.dirty.len();
        let formula_count = || {
            formula_cells_from_workbook(&self.workbook, &|| self.cancellation.is_cancelled())
                .map(|formulas| formulas.len())
                .map_err(|()| SessionError::new(SessionErrorCode::Cancelled, None))
        };
        // The work of a pass from the compiled state that the workbook outgrew.
        let mut discarded = None;
        let from_compiled =
            if self.compile_required || (!self.formula_edits.is_empty() && recompiled.is_none()) {
                if !self.compile_required {
                    // The compiled state could not take the formula edits, so the pass compiles the
                    // workbook again as any other topology change does, with every formula dirty.
                    execution_mode = CalculationExecutionMode::Full;
                    reason = CalculationDecisionReason::TopologyChanged;
                    dirty_count = formula_count()?;
                }
                None
            } else {
                let (compiled, parsed) = match recompiled {
                    Some(recompiled) => (
                        Arc::new(recompiled.compiled),
                        recompiled.parsed_formula_count,
                    ),
                    None => (
                        self.compiled.as_ref().map(Arc::clone).ok_or_else(|| {
                            SessionError::new(SessionErrorCode::CalculationUninitialized, None)
                        })?,
                        0,
                    ),
                };
                let previous = (self.execution_mode == CalculationExecutionMode::Incremental)
                    .then_some(self.previous.as_deref())
                    .flatten();
                let (calculation, work) = calculate_from_compiled(
                    &self.workbook,
                    self.options,
                    &compiled,
                    previous,
                    dirty,
                    || self.cancellation.is_cancelled(),
                )
                .map_err(|()| SessionError::new(SessionErrorCode::Cancelled, None))?;
                match calculation {
                    Some(calculation) => Some((Arc::new(calculation), compiled, work, parsed)),
                    // A formula's references moved off the targets the state was compiled with, so
                    // the pass compiles the workbook again, with every formula dirty, unless the
                    // caller required an incremental pass.
                    None if self.reason == CalculationDecisionReason::IncrementalRequested => {
                        return Err(SessionError::new(
                            SessionErrorCode::IncrementalUnsafe,
                            Some(incremental_unsafe_detail(false, false, true)),
                        ));
                    }
                    None => {
                        if execution_mode == CalculationExecutionMode::Incremental {
                            execution_mode = CalculationExecutionMode::Full;
                            dirty_count = formula_count()?;
                        }
                        reason = CalculationDecisionReason::DynamicTopology;
                        discarded = Some(work);
                        None
                    }
                }
            };
        let (calculation, compiled, mut work, parsed_formula_count) = match from_compiled {
            Some(calculated) => calculated,
            None => {
                let (calculation, compiled, work) =
                    calculate_and_compile(&self.workbook, self.options, || {
                        self.cancellation.is_cancelled()
                    })
                    .map_err(|()| SessionError::new(SessionErrorCode::Cancelled, None))?;
                let parsed = compiled.formula_count();
                (Arc::new(calculation), Arc::new(compiled), work, parsed)
            }
        };
        if let Some(discarded) = discarded {
            work.function_iterations += discarded.function_iterations;
            work.reference_cells += discarded.reference_cells;
        }
        if self.cancellation.is_cancelled() {
            return Err(SessionError::new(SessionErrorCode::Cancelled, None));
        }
        if work.evaluated_cells.len() > self.limits.max_evaluated_cells {
            return Err(SessionError::new(
                SessionErrorCode::EvaluationLimitExceeded,
                Some(format!(
                    "evaluated={}, limit={}",
                    work.evaluated_cells.len(),
                    self.limits.max_evaluated_cells
                )),
            ));
        }
        Ok(CalculationRunResult {
            compiled,
            calculation,
            execution_mode,
            reason,
            dirty_count,
            evaluated_count: work.evaluated_cells.len(),
            evaluated_cells: work.evaluated_cells,
            parsed_formula_count,
            function_iterations: work.function_iterations,
            reference_cells: work.reference_cells,
        })
    }

    /// Applies pending formula edits to the compiled state, or returns `None` when there are none
    /// or the workbook must be compiled in full instead.
    fn recompile_formula_edits(&self) -> Result<Option<RecompiledWorkbook>, SessionError> {
        if self.compile_required || self.formula_edits.is_empty() {
            return Ok(None);
        }
        let (Some(compiled), Some(previous)) = (&self.compiled, &self.previous) else {
            return Ok(None);
        };
        let recompiled = compiled
            .with_formula_edits(
                &self.workbook,
                self.options,
                previous,
                &self.formula_edits,
                &|| self.cancellation.is_cancelled(),
            )
            .map_err(|()| SessionError::new(SessionErrorCode::Cancelled, None))?;
        Ok(recompiled.filter(|recompiled| recompiled.compiled.follows_edits()))
    }

    /// Executes the job without mutating the source session.
    ///
    /// # Errors
    ///
    /// Returns a stable cancellation or session resource-limit error.
    pub fn run(self) -> Result<CompletedCalculation, SessionError> {
        let execution = self.execute()?;
        let delta = if execution.execution_mode == CalculationExecutionMode::Incremental {
            if execution.reason == CalculationDecisionReason::NoDirtyFormulas {
                build_empty_delta(DeltaMetadata {
                    base_revision: self.base_revision,
                    result_revision: self.expected_revision,
                    mode: execution.execution_mode,
                    reason: execution.reason,
                    dirty_count: 0,
                    evaluated_count: 0,
                    parsed_formula_count: 0,
                })
            } else {
                let previous = self.previous.as_deref().ok_or_else(|| {
                    SessionError::new(SessionErrorCode::CalculationUninitialized, None)
                })?;
                build_incremental_delta(
                    previous,
                    &execution.calculation,
                    &self.dirty,
                    DeltaMetadata {
                        base_revision: self.base_revision,
                        result_revision: self.expected_revision,
                        mode: execution.execution_mode,
                        reason: execution.reason,
                        dirty_count: execution.dirty_count,
                        evaluated_count: execution.evaluated_count,
                        parsed_formula_count: execution.parsed_formula_count,
                    },
                    self.limits.max_delta_cells,
                    &|| self.cancellation.is_cancelled(),
                )?
            }
        } else {
            build_delta(
                self.previous.as_deref(),
                &execution.calculation,
                DeltaMetadata {
                    base_revision: self.base_revision,
                    result_revision: self.expected_revision,
                    mode: execution.execution_mode,
                    reason: execution.reason,
                    dirty_count: execution.dirty_count,
                    evaluated_count: execution.evaluated_count,
                    parsed_formula_count: execution.parsed_formula_count,
                },
                self.limits.max_delta_cells,
                &|| self.cancellation.is_cancelled(),
            )?
        };
        if self.cancellation.is_cancelled() {
            return Err(SessionError::new(SessionErrorCode::Cancelled, None));
        }
        Ok(CompletedCalculation {
            expected_revision: self.expected_revision,
            base_cursor: self.base_cursor,
            options: self.options,
            compiled: execution.compiled,
            calculation: execution.calculation,
            delta,
            cancellation: self.cancellation,
        })
    }
}

#[derive(Debug)]
pub(super) struct CalculationRunResult {
    pub(super) compiled: Arc<CompiledWorkbook>,
    pub(super) calculation: Arc<CalculationSnapshot>,
    /// The schedule actually used, which differs from the prepared one when the compiled state
    /// could not take pending formula edits.
    pub(super) execution_mode: CalculationExecutionMode,
    pub(super) reason: CalculationDecisionReason,
    /// The formulas the executed schedule treated as dirty.
    pub(super) dirty_count: usize,
    pub(super) evaluated_count: usize,
    pub(super) evaluated_cells: BTreeSet<CalculationCellId>,
    pub(super) parsed_formula_count: usize,
    pub(super) function_iterations: u64,
    pub(super) reference_cells: u64,
}

/// A calculated but not yet installed session result.
#[derive(Debug)]
pub struct CompletedCalculation {
    expected_revision: u64,
    base_cursor: u64,
    options: CalculationOptions,
    compiled: Arc<CompiledWorkbook>,
    calculation: Arc<CalculationSnapshot>,
    delta: CalculationDelta,
    cancellation: CancellationToken,
}

/// Error boundary for atomic edit validation and state conflicts.
#[derive(Debug)]
pub enum ApplyChangesError {
    /// The session state rejected the request before workbook mutation.
    Session(SessionError),
    /// A workbook invariant rejected the staged batch.
    Validation(ValidationError),
}

impl From<SessionError> for ApplyChangesError {
    fn from(error: SessionError) -> Self {
        Self::Session(error)
    }
}

impl From<ValidationError> for ApplyChangesError {
    fn from(error: ValidationError) -> Self {
        Self::Validation(error)
    }
}

fn map_batch_execution_error(error: BatchExecutionError) -> ApplyChangesError {
    match error {
        BatchExecutionError::Rewrite(FormulaRewriteError::Cancelled) => {
            SessionError::new(SessionErrorCode::Cancelled, None).into()
        }
        BatchExecutionError::Rewrite(FormulaRewriteError::LimitExceeded {
            kind,
            limit,
            actual,
        }) => SessionError::new(
            SessionErrorCode::RewriteLimitExceeded,
            Some(rewrite_limit_detail(kind, limit, actual)),
        )
        .into(),
        BatchExecutionError::Materialization(TableMaterializationError::Cancelled) => {
            SessionError::new(SessionErrorCode::Cancelled, None).into()
        }
        BatchExecutionError::Materialization(TableMaterializationError::LimitExceeded {
            limit,
            actual,
        }) => SessionError::new(
            SessionErrorCode::TableMaterializationLimitExceeded,
            Some(format!("cells={actual}, limit={limit}")),
        )
        .into(),
        other => other.into_validation().into(),
    }
}

impl std::fmt::Display for ApplyChangesError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Session(error) => error.fmt(formatter),
            Self::Validation(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for ApplyChangesError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Session(error) => Some(error),
            Self::Validation(error) => Some(error),
        }
    }
}

/// Returns the changed cells that held or now hold a formula.
/// Adds `readers`, formulas whose results an edit changes without rewriting them, to the edited
/// formulas and to the changed cells, so that their own readers recalculate too.
fn add_readers(
    changed: &mut Cow<'_, [CalculationCellId]>,
    edited: &mut BTreeSet<CalculationCellId>,
    readers: BTreeSet<CalculationCellId>,
) {
    let cells = changed.to_mut();
    cells.extend(readers.iter().copied());
    cells.sort_unstable();
    cells.dedup();
    edited.extend(readers);
}

fn formula_edit_cells(
    before: &WorkbookSnapshot,
    after: &WorkbookSnapshot,
    changed: &[CalculationCellId],
) -> BTreeSet<CalculationCellId> {
    let holds_formula = |workbook: &WorkbookSnapshot, cell: &CalculationCellId| {
        workbook
            .sheet_by_id(cell.sheet_id())
            .and_then(|sheet| sheet.cell(cell.address()))
            .is_some_and(|cell| matches!(cell.content(), crate::CellContent::Formula(_)))
    };
    changed
        .iter()
        .filter(|cell| holds_formula(before, cell) || holds_formula(after, cell))
        .copied()
        .collect()
}

/// Lists the volatile inputs that differ between two option sets, or returns `None` when any
/// other option differs as well.
fn volatile_input_changes(
    previous: CalculationOptions,
    options: CalculationOptions,
) -> Option<Vec<Volatility>> {
    let only_volatile_inputs_differ = CalculationOptions {
        today_serial: options.today_serial,
        now_serial: options.now_serial,
        random_seed: options.random_seed,
        ..previous
    } == options;
    only_volatile_inputs_differ.then(|| {
        [
            (
                previous.today_serial != options.today_serial,
                Volatility::Today,
            ),
            (previous.now_serial != options.now_serial, Volatility::Now),
            (
                previous.random_seed != options.random_seed,
                Volatility::Random,
            ),
        ]
        .into_iter()
        .filter_map(|(changed, volatility)| changed.then_some(volatility))
        .collect()
    })
}

fn incremental_unsafe_detail(
    topology_changed: bool,
    options_changed: bool,
    dynamic_topology: bool,
) -> String {
    if topology_changed {
        "formula, name, sheet, or calculation topology changed".to_owned()
    } else if options_changed {
        "calculation options changed".to_owned()
    } else if dynamic_topology {
        "dynamic dependency or spill topology requires full recalculation".to_owned()
    } else {
        "incremental state is unavailable".to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        CalculationCellResult, CellAddress, CellValue, ExcelError, FiniteNumber, FormulaText,
        SheetId, SheetName, WorkbookChange,
    };

    fn address(value: &str) -> CellAddress {
        CellAddress::from_a1(value).expect("valid test address")
    }

    fn number(value: f64) -> CellValue {
        CellValue::Number(FiniteNumber::new(value).expect("finite test number"))
    }

    #[test]
    fn stable_incremental_work_reuses_compiled_indexes_and_snapshot_chunks() {
        let sheet = SheetId::new(1).expect("valid default sheet ID");
        let mut session = WorkbookCalculationSession::create();
        session
            .apply_changes(
                0,
                EditBatch::new([
                    WorkbookChange::set_cell_value(sheet, address("A1"), number(1.0)),
                    WorkbookChange::set_cell_formula(
                        sheet,
                        address("B1"),
                        FormulaText::from_xlsx("A1+1").expect("valid test formula"),
                    ),
                    WorkbookChange::set_cell_value(sheet, address("A2"), number(1.0)),
                    WorkbookChange::set_cell_formula(
                        sheet,
                        address("B2"),
                        FormulaText::from_xlsx("A2+1").expect("valid test formula"),
                    ),
                ]),
            )
            .expect("initial test workbook");
        session
            .recalculate(
                RecalculationMode::Auto,
                CalculationOptions::default(),
                CancellationToken::new(),
            )
            .expect("initial calculation");

        let no_dirty = session
            .recalculate(
                RecalculationMode::Auto,
                CalculationOptions::default(),
                CancellationToken::new(),
            )
            .expect("no-dirty calculation");
        assert_eq!(no_dirty.evaluated_count(), 0);

        session
            .apply_changes(
                session.workbook().semantic_revision(),
                EditBatch::new([WorkbookChange::set_cell_value(
                    sheet,
                    address("A1"),
                    number(2.0),
                )]),
            )
            .expect("one-cell test edit");
        let one_dirty = session
            .recalculate(
                RecalculationMode::Auto,
                CalculationOptions::default(),
                CancellationToken::new(),
            )
            .expect("one-dirty calculation");
        assert_eq!(one_dirty.evaluated_count(), 1);
    }

    #[test]
    fn indirect_text_follows_sheets_added_renamed_and_deleted() {
        let sheet = SheetId::new(1).expect("valid default sheet ID");
        let data = SheetId::new(2).expect("added sheet ID");
        let formula = |text: &str| FormulaText::from_xlsx(text).expect("valid test formula");
        let mut changes = vec![
            WorkbookChange::set_cell_value(
                sheet,
                address("B1"),
                CellValue::Text("Data!A1".to_owned()),
            ),
            WorkbookChange::set_cell_formula(sheet, address("C1"), formula("INDIRECT(B1)")),
            WorkbookChange::set_cell_formula(sheet, address("D1"), formula("C1+1")),
        ];
        // Unrelated formulas keep the sheet edits below the share of formulas that compiles the
        // workbook in full, so the readers are evaluated incrementally.
        for row in 1..=6 {
            changes.push(WorkbookChange::set_cell_formula(
                sheet,
                CellAddress::from_indices(row, 5).expect("filler cell"),
                formula(&format!("A{row}+1")),
            ));
        }
        let mut session = WorkbookCalculationSession::create();
        session
            .apply_changes(0, EditBatch::new(changes))
            .expect("initial test workbook");
        session
            .recalculate(
                RecalculationMode::Auto,
                CalculationOptions::default(),
                CancellationToken::new(),
            )
            .expect("initial calculation");
        let results = |session: &WorkbookCalculationSession| {
            ["C1", "D1"].map(|cell| {
                session
                    .calculation()
                    .and_then(|snapshot| {
                        snapshot.cell(CalculationCellId::new(sheet, address(cell)))
                    })
                    .cloned()
            })
        };
        let recalculate = |session: &mut WorkbookCalculationSession, change| {
            session
                .apply_changes(
                    session.workbook().semantic_revision(),
                    EditBatch::new([change]),
                )
                .expect("workbook edit");
            let mode = session
                .recalculate(
                    RecalculationMode::Auto,
                    CalculationOptions::default(),
                    CancellationToken::new(),
                )
                .expect("incremental calculation")
                .mode();
            let incremental = results(session);
            session
                .recalculate(
                    RecalculationMode::Full,
                    CalculationOptions::default(),
                    CancellationToken::new(),
                )
                .expect("full calculation");
            assert_eq!(incremental, results(session));
            (mode, incremental)
        };
        let value = |result: CellValue| Some(CalculationCellResult::Value(result));
        let missing = [
            value(CellValue::Error(ExcelError::Reference)),
            value(CellValue::Error(ExcelError::Reference)),
        ];
        let found = |number_value: f64| {
            [
                value(number(number_value)),
                value(number(number_value + 1.0)),
            ]
        };
        let incremental = CalculationExecutionMode::Incremental;

        let added = recalculate(
            &mut session,
            WorkbookChange::add_sheet(SheetName::new("Data").expect("sheet name")),
        );
        assert_eq!(
            added,
            (incremental, found(0.0)),
            "adding the sheet resolves the text"
        );
        let edited = recalculate(
            &mut session,
            WorkbookChange::set_cell_value(data, address("A1"), number(5.0)),
        );
        assert_eq!(
            edited,
            (incremental, found(5.0)),
            "the added sheet's cell is read"
        );
        let renamed = recalculate(
            &mut session,
            WorkbookChange::rename_sheet(data, SheetName::new("Other").expect("sheet name")),
        );
        assert_eq!(
            renamed,
            (incremental, missing.clone()),
            "renaming the sheet away"
        );
        let restored = recalculate(
            &mut session,
            WorkbookChange::rename_sheet(data, SheetName::new("Data").expect("sheet name")),
        );
        assert_eq!(
            restored,
            (incremental, found(5.0)),
            "renaming the sheet back"
        );
        let (_, deleted) = recalculate(&mut session, WorkbookChange::delete_sheet(data));
        assert_eq!(deleted, missing, "deleting the sheet loses the text");
    }

    /// A session over table `T` at H1:I5 (`c` = 20, 30, 40, 50) and I6 = 1000 below it, with
    /// `C1` = `SUM(INDIRECT("T[c]"))`, and with `name_reader` also `X` = `INDIRECT("T[c]")` read by
    /// `D1` = `SUM(X)`, calculated once.
    fn indirect_table_session(name_reader: bool) -> WorkbookCalculationSession {
        let sheet = SheetId::new(1).expect("valid default sheet ID");
        let formula = |text: &str| FormulaText::from_xlsx(text).expect("valid test formula");
        let range = |start: &str, end: &str| {
            crate::CellRange::new(address(start), address(end)).expect("table range")
        };
        let mut changes = vec![
            WorkbookChange::set_cell_value(sheet, address("H1"), CellValue::Text("k".to_owned())),
            WorkbookChange::set_cell_value(sheet, address("I1"), CellValue::Text("c".to_owned())),
        ];
        for (row, value) in [(2, 20.0), (3, 30.0), (4, 40.0), (5, 50.0), (6, 1000.0)] {
            changes.push(WorkbookChange::set_cell_value(
                sheet,
                CellAddress::from_indices(row, 9).expect("table cell"),
                number(value),
            ));
        }
        changes.push(WorkbookChange::create_table(
            sheet,
            range("H1", "I5"),
            Some(crate::TableName::new("T").expect("table name")),
        ));
        changes.push(WorkbookChange::set_cell_formula(
            sheet,
            address("C1"),
            formula("SUM(INDIRECT(\"T[c]\"))"),
        ));
        if name_reader {
            changes.push(WorkbookChange::set_defined_name(
                crate::DefinedName::new(
                    "X",
                    crate::DefinedNameScope::Workbook,
                    formula("INDIRECT(\"T[c]\")"),
                    false,
                )
                .expect("defined name"),
            ));
            changes.push(WorkbookChange::set_cell_formula(
                sheet,
                address("D1"),
                formula("SUM(X)"),
            ));
        }
        // Unrelated formulas keep the table edits below the share of formulas that compiles the
        // workbook in full, so the readers are evaluated incrementally.
        for row in 1..=8 {
            changes.push(WorkbookChange::set_cell_formula(
                sheet,
                CellAddress::from_indices(row, 5).expect("filler cell"),
                formula(&format!("A{row}+1")),
            ));
        }
        let mut session = WorkbookCalculationSession::create();
        session
            .apply_changes(0, EditBatch::new(changes))
            .expect("initial test workbook");
        session
            .recalculate(
                RecalculationMode::Auto,
                CalculationOptions::default(),
                CancellationToken::new(),
            )
            .expect("initial calculation");
        session
    }

    /// Applies `change`, recalculates in `Auto`, and returns the mode and the results of `cells`
    /// after checking that a full calculation gives the same results.
    fn recalculate_against_full(
        session: &mut WorkbookCalculationSession,
        change: WorkbookChange,
        cells: &[&str],
    ) -> (CalculationExecutionMode, Vec<Option<CalculationCellResult>>) {
        let sheet = SheetId::new(1).expect("valid default sheet ID");
        let results = |session: &WorkbookCalculationSession| {
            cells
                .iter()
                .map(|cell| {
                    session
                        .calculation()
                        .and_then(|snapshot| {
                            snapshot.cell(CalculationCellId::new(sheet, address(cell)))
                        })
                        .cloned()
                })
                .collect::<Vec<_>>()
        };
        let label = format!("{change:?}");
        session
            .apply_changes(
                session.workbook().semantic_revision(),
                EditBatch::new([change]),
            )
            .expect("workbook edit");
        let mode = session
            .recalculate(
                RecalculationMode::Auto,
                CalculationOptions::default(),
                CancellationToken::new(),
            )
            .expect("automatic calculation")
            .mode();
        let automatic = results(session);
        session
            .recalculate(
                RecalculationMode::Full,
                CalculationOptions::default(),
                CancellationToken::new(),
            )
            .expect("full calculation");
        assert_eq!(automatic, results(session), "{label}");
        (mode, automatic)
    }

    #[test]
    fn indirect_text_follows_tables_created_renamed_resized_and_converted() {
        let sheet = SheetId::new(1).expect("valid default sheet ID");
        let table = crate::TableId::new(1).expect("table ID");
        let name = |text: &str| crate::TableName::new(text).expect("table name");
        let range = |start: &str, end: &str| {
            crate::CellRange::new(address(start), address(end)).expect("table range")
        };
        let row = |index: u32| crate::Row::new(index).expect("row");
        let value = |result: CellValue| Some(CalculationCellResult::Value(result));
        let missing = vec![value(CellValue::Error(ExcelError::Reference))];
        let total = |sum: f64| vec![value(number(sum))];
        let incremental = CalculationExecutionMode::Incremental;
        let mut session = indirect_table_session(false);

        for (change, expected) in [
            (
                WorkbookChange::rename_table(table, name("New")),
                missing.clone(),
            ),
            (WorkbookChange::rename_table(table, name("T")), total(140.0)),
            (
                WorkbookChange::set_table_range(table, range("H1", "I6")),
                total(1140.0),
            ),
            (
                WorkbookChange::resize_table_rows(table, row(2), row(5)).expect("resize"),
                total(140.0),
            ),
            (
                WorkbookChange::resize_table_rows(table, row(2), row(6)).expect("resize"),
                total(1140.0),
            ),
            (
                WorkbookChange::convert_table_to_range(table),
                missing.clone(),
            ),
            (
                WorkbookChange::create_table(sheet, range("H1", "I2"), Some(name("T"))),
                total(20.0),
            ),
        ] {
            let label = format!("{change:?}");
            assert_eq!(
                recalculate_against_full(&mut session, change, &["C1"]),
                (incremental, expected),
                "{label}"
            );
        }
    }

    #[test]
    fn a_reference_to_a_tables_data_rows_follows_their_number() {
        let sheet = SheetId::new(1).expect("valid default sheet ID");
        let mut session = indirect_table_session(false);
        let sum = FormulaText::from_xlsx("SUM(I2:I5)").expect("valid test formula");
        session
            .apply_changes(
                session.workbook().semantic_revision(),
                EditBatch::new([WorkbookChange::set_cell_formula(sheet, address("D1"), sum)]),
            )
            .expect("formula");
        let resized = recalculate_against_full(
            &mut session,
            WorkbookChange::set_table_range(
                crate::TableId::new(1).expect("table ID"),
                crate::CellRange::new(address("H1"), address("I6")).expect("table range"),
            ),
            &["D1"],
        );
        assert_eq!(
            resized.1,
            [Some(CalculationCellResult::Value(number(1140.0)))]
        );
    }

    #[test]
    fn a_defined_name_reading_table_text_follows_table_edits() {
        let table = crate::TableId::new(1).expect("table ID");
        let mut session = indirect_table_session(true);
        let renamed = recalculate_against_full(
            &mut session,
            WorkbookChange::rename_table(table, crate::TableName::new("New").expect("table name")),
            &["C1", "D1"],
        );
        let missing = Some(CalculationCellResult::Value(CellValue::Error(
            ExcelError::Reference,
        )));
        assert_eq!(renamed.1, [missing.clone(), missing]);
    }

    #[test]
    fn formula_edits_update_the_impact_index_as_a_rebuild_would() {
        let sheet = SheetId::new(1).expect("valid default sheet ID");
        let other = SheetId::new(2).expect("added sheet ID");
        let formula = |text: &str| FormulaText::from_xlsx(text).expect("valid test formula");
        let mut changes = vec![WorkbookChange::add_sheet(
            SheetName::new("Other").expect("sheet name"),
        )];
        // Twenty formulas in column B make the ranges over them nest areas.
        for row in 1..=20 {
            changes.push(WorkbookChange::set_cell_value(
                sheet,
                CellAddress::from_indices(row, 1).expect("input cell"),
                number(f64::from(row)),
            ));
            changes.push(WorkbookChange::set_cell_formula(
                sheet,
                CellAddress::from_indices(row, 2).expect("formula cell"),
                formula(&format!("A{row}*2")),
            ));
        }
        changes.extend([
            WorkbookChange::set_cell_formula(sheet, address("C1"), formula("SUM(B1:B5)")),
            WorkbookChange::set_cell_formula(sheet, address("C3"), formula("SUM(B1:B5)")),
            WorkbookChange::set_cell_formula(sheet, address("C2"), formula("SUM(B4:B9)")),
            WorkbookChange::set_cell_formula(sheet, address("D1"), formula("SUM(A1:A10)")),
            WorkbookChange::set_cell_formula(sheet, address("D2"), formula("SUM(B1:B20)")),
            WorkbookChange::set_cell_formula(
                sheet,
                address("F1"),
                formula("SUM(Sheet1:Other!B1:B3)"),
            ),
            WorkbookChange::set_cell_formula(
                sheet,
                address("G1"),
                formula("SUM(B1:INDEX(B1:B20,A3))"),
            ),
            WorkbookChange::set_cell_formula(sheet, address("H1"), formula("B7+1")),
            WorkbookChange::set_cell_formula(other, address("A1"), formula("Sheet1!B2+1")),
        ]);
        let mut session = WorkbookCalculationSession::create();
        session
            .apply_changes(0, EditBatch::new(changes))
            .expect("initial test workbook");
        session
            .recalculate(
                RecalculationMode::Auto,
                CalculationOptions::default(),
                CancellationToken::new(),
            )
            .expect("initial calculation");

        let edits = [
            (
                "a cell reference",
                WorkbookChange::set_cell_formula(sheet, address("B2"), formula("A3*3")),
            ),
            (
                "a range replaced",
                WorkbookChange::set_cell_formula(sheet, address("C1"), formula("SUM(B1:B8)")),
            ),
            (
                "a formula inside ranges removed",
                WorkbookChange::set_cell_value(sheet, address("B5"), number(4.0)),
            ),
            (
                "a formula inside a range added",
                WorkbookChange::set_cell_formula(sheet, address("A5"), formula("1+1")),
            ),
            (
                "a formula outside every range added",
                WorkbookChange::set_cell_formula(sheet, address("E9"), formula("Other!A1*2")),
            ),
            (
                "a 3-D range replaced by a value",
                WorkbookChange::set_cell_value(sheet, address("F1"), number(1.0)),
            ),
            (
                "an INDEX range end changed",
                WorkbookChange::set_cell_formula(
                    sheet,
                    address("G1"),
                    formula("SUM(B2:INDEX(B1:B20,A4))"),
                ),
            ),
            (
                "a formula nested too deeply to parse",
                WorkbookChange::set_cell_formula(
                    sheet,
                    address("C3"),
                    formula(&format!("{}B1{}", "(".repeat(300), ")".repeat(300))),
                ),
            ),
            (
                "a formula that parses again",
                WorkbookChange::set_cell_formula(sheet, address("C3"), formula("SUM(B1:B5)")),
            ),
            (
                "a formula another reads as a cell removed",
                WorkbookChange::set_cell_value(sheet, address("B7"), number(1.0)),
            ),
            (
                "a formula inside nested areas removed",
                WorkbookChange::set_cell_value(sheet, address("B15"), number(1.0)),
            ),
            (
                "a formula inside nested areas added back",
                WorkbookChange::set_cell_formula(sheet, address("B15"), formula("A15*2")),
            ),
            (
                "a range moved to another sheet",
                WorkbookChange::set_cell_formula(sheet, address("C2"), formula("SUM(Other!A1:A3)")),
            ),
        ];
        for (label, edit) in edits {
            session
                .apply_changes(
                    session.workbook().semantic_revision(),
                    EditBatch::new([edit]),
                )
                .expect("formula edit");
            let delta = session
                .recalculate(
                    RecalculationMode::Auto,
                    CalculationOptions::default(),
                    CancellationToken::new(),
                )
                .expect("incremental calculation");
            assert_eq!(
                delta.mode(),
                CalculationExecutionMode::Incremental,
                "{label}"
            );
            let compiled = session.compiled.clone().expect("compiled workbook");
            assert!(compiled.impact_index_matches_build(), "{label}");
            let incremental = session
                .calculation()
                .expect("calculation")
                .cells()
                .collect::<Vec<_>>();
            let full = crate::calculate_workbook(session.workbook(), CalculationOptions::default());
            assert_eq!(incremental, full.cells().collect::<Vec<_>>(), "{label}");
        }
    }

    #[test]
    fn range_impact_index_visits_only_the_matching_sheet_local_intervals() {
        let sheet = SheetId::new(1).expect("valid default sheet ID");
        let mut changes = Vec::with_capacity(10_400);
        for column in 1..=10 {
            for row in 1..=1_000 {
                changes.push(WorkbookChange::set_cell_value(
                    sheet,
                    CellAddress::from_indices(row, column).expect("valid range input"),
                    number(1.0),
                ));
            }
            let column_name =
                char::from_u32(u32::from(b'A') + column - 1).expect("generated A:J column");
            for row in 1_002..=1_041 {
                changes.push(WorkbookChange::set_cell_formula(
                    sheet,
                    CellAddress::from_indices(row, column).expect("valid range formula"),
                    FormulaText::from_xlsx(format!("SUM({column_name}1:{column_name}1000)"))
                        .expect("valid generated range formula"),
                ));
            }
        }
        let mut session = WorkbookCalculationSession::create();
        session
            .apply_changes(0, EditBatch::new(changes))
            .expect("range-index test workbook");
        session
            .recalculate(
                RecalculationMode::Auto,
                CalculationOptions::default(),
                CancellationToken::new(),
            )
            .expect("initial range calculation");

        session
            .apply_changes(
                session.workbook().semantic_revision(),
                EditBatch::new([WorkbookChange::set_cell_value(
                    sheet,
                    address("A500"),
                    number(2.0),
                )]),
            )
            .expect("one range input edit");
        let delta = session
            .recalculate(
                RecalculationMode::Auto,
                CalculationOptions::default(),
                CancellationToken::new(),
            )
            .expect("range-index incremental calculation");
        assert_eq!(delta.evaluated_count(), 40);
    }

    #[test]
    fn cancelled_impact_preparation_leaves_session_unchanged() {
        let sheet = SheetId::new(1).expect("valid default sheet ID");
        let mut session = WorkbookCalculationSession::create();
        session
            .apply_changes(
                0,
                EditBatch::new([
                    WorkbookChange::set_cell_value(sheet, address("A1"), number(1.0)),
                    WorkbookChange::set_cell_formula(
                        sheet,
                        address("B1"),
                        FormulaText::from_xlsx("A1+1").expect("valid test formula"),
                    ),
                ]),
            )
            .expect("initial workbook");
        session
            .recalculate(
                RecalculationMode::Auto,
                CalculationOptions::default(),
                CancellationToken::new(),
            )
            .expect("initial calculation");

        let before_dirty = session.dirty.clone();
        let before_requires_full_rebuild = session.requires_full_rebuild;
        let before_pending = session.calculation_changes_pending;
        let before_revision = session.workbook().semantic_revision();
        let before_calculation = session.calculation.clone();

        let cancellation = CancellationToken::new();
        cancellation.cancel();

        let error = session
            .prepare_changes_cancellable(
                before_revision,
                EditBatch::new([WorkbookChange::set_cell_value(
                    sheet,
                    address("A1"),
                    number(2.0),
                )]),
                &cancellation,
            )
            .expect_err("pre-cancelled preparation must fail");

        let code = match error {
            ApplyChangesError::Session(error) => error.code(),
            ApplyChangesError::Validation(_) => panic!("expected a session cancellation error"),
        };
        assert_eq!(code, SessionErrorCode::Cancelled);

        assert_eq!(session.dirty, before_dirty);
        assert_eq!(session.requires_full_rebuild, before_requires_full_rebuild);
        assert_eq!(session.calculation_changes_pending, before_pending);
        assert_eq!(session.workbook().semantic_revision(), before_revision);
        match (&before_calculation, &session.calculation) {
            (Some(before), Some(after)) => assert!(Arc::ptr_eq(before, after)),
            (None, None) => {}
            _ => panic!("calculation state must be unchanged"),
        }
    }

    #[test]
    fn impact_preparation_observes_mid_flight_cancellation() {
        use std::cell::Cell;
        use std::rc::Rc;

        let sheet = SheetId::new(1).expect("valid default sheet ID");
        const CHAIN_LEN: u32 = 1_025;
        let mut changes = Vec::with_capacity(CHAIN_LEN as usize);
        changes.push(WorkbookChange::set_cell_value(
            sheet,
            CellAddress::from_indices(1, 1).expect("chain input cell"),
            number(1.0),
        ));
        for row in 2..=CHAIN_LEN {
            changes.push(WorkbookChange::set_cell_formula(
                sheet,
                CellAddress::from_indices(row, 1).expect("chain formula cell"),
                FormulaText::from_xlsx(format!("A{}+1", row - 1))
                    .expect("valid generated chain formula"),
            ));
        }
        let limits = SessionLimits::new(2_000, 2_000, 2_000, 256, 100).expect("test fanout limits");
        let mut session = WorkbookCalculationSession::with_limits(WorkbookDraft::new(), limits);
        session
            .apply_changes(0, EditBatch::new(changes))
            .expect("chain workbook");
        session
            .recalculate(
                RecalculationMode::Auto,
                CalculationOptions::default(),
                CancellationToken::new(),
            )
            .expect("initial chain calculation");

        let compiled = session.compiled.clone().expect("compiled workbook");
        let workbook = session.workbook();
        let previous = session.calculation.as_deref();
        let changed = [CalculationCellId::new(sheet, address("A1"))];

        let polls = Rc::new(Cell::new(0_u32));
        let cancelled = {
            let polls = Rc::clone(&polls);
            move || {
                let count = polls.get() + 1;
                polls.set(count);
                count >= 2
            }
        };

        let result = affected_formulas(
            workbook,
            compiled.as_ref(),
            previous,
            &changed,
            &BTreeSet::new(),
            &cancelled,
        );

        assert!(
            result.is_err(),
            "cancellation on the second poll must abort impact preparation"
        );
        assert_eq!(polls.get(), 2);
    }

    #[test]
    fn direct_fanout_observes_mid_flight_cancellation() {
        use std::cell::Cell;
        use std::rc::Rc;

        let sheet = SheetId::new(1).expect("valid default sheet ID");
        const FORMULAS: u32 = 1_024;
        let mut changes = Vec::with_capacity(FORMULAS as usize + 1);
        changes.push(WorkbookChange::set_cell_value(
            sheet,
            address("A1"),
            number(1.0),
        ));
        for row in 2..=FORMULAS + 1 {
            changes.push(WorkbookChange::set_cell_formula(
                sheet,
                CellAddress::from_indices(row, 2).expect("fanout formula cell"),
                FormulaText::from_xlsx("$A$1+1").expect("valid fanout formula"),
            ));
        }
        let limits = SessionLimits::new(2_000, 2_000, 2_000, 256, 100).expect("test fanout limits");
        let mut session = WorkbookCalculationSession::with_limits(WorkbookDraft::new(), limits);
        session
            .apply_changes(0, EditBatch::new(changes))
            .expect("direct fanout workbook");
        session
            .recalculate(
                RecalculationMode::Full,
                CalculationOptions::default(),
                CancellationToken::new(),
            )
            .expect("initial direct fanout calculation");

        let compiled = session.compiled.clone().expect("compiled workbook");
        let changed = [CalculationCellId::new(sheet, address("A1"))];
        let polls = Rc::new(Cell::new(0_u32));
        let cancelled = {
            let polls = Rc::clone(&polls);
            move || {
                let next = polls.get() + 1;
                polls.set(next);
                next >= 3
            }
        };
        let result = affected_formulas(
            session.workbook(),
            compiled.as_ref(),
            session.calculation.as_deref(),
            &changed,
            &BTreeSet::new(),
            &cancelled,
        );
        assert!(result.is_err());
        assert_eq!(polls.get(), 3);
    }

    #[test]
    fn staged_edit_rejects_an_intervening_calculation_generation() {
        let sheet = SheetId::new(1).expect("valid default sheet ID");
        let mut session = WorkbookCalculationSession::create();
        session
            .apply_changes(
                0,
                EditBatch::new([
                    WorkbookChange::set_cell_value(sheet, address("A1"), number(1.0)),
                    WorkbookChange::set_cell_formula(
                        sheet,
                        address("B1"),
                        FormulaText::from_xlsx("A1+1").expect("valid test formula"),
                    ),
                ]),
            )
            .expect("initial workbook");
        session
            .recalculate(
                RecalculationMode::Auto,
                CalculationOptions::default(),
                CancellationToken::new(),
            )
            .expect("initial calculation");

        let revision = session.workbook().semantic_revision();
        let prepared = session
            .prepare_changes(
                revision,
                EditBatch::new([WorkbookChange::set_cell_value(
                    sheet,
                    address("A1"),
                    number(2.0),
                )]),
            )
            .expect("staged edit");

        session
            .recalculate(
                RecalculationMode::Auto,
                CalculationOptions::default(),
                CancellationToken::new(),
            )
            .expect("intervening calculation");

        let error = session
            .install_changes(prepared)
            .expect_err("install must reject a stale calculation generation");
        let ApplyChangesError::Session(error) = error else {
            panic!("expected a session error");
        };
        assert_eq!(error.code(), SessionErrorCode::StaleResult);
    }
}
