use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::reference::cell_at;
use super::{DependencyTarget, Engine, public_to_internal};
use crate::calculation::external_books::parse_workbook_formula;
use crate::calculation::functions::descriptor::Volatility;
use crate::calculation::graph::{DependencyGraph, DependencyNode};
use crate::calculation::runtime::CellId;
use crate::calculation::targeted::{SavedResultTrust, source_provenance};
use crate::calculation::value::{ErrorKind, Value};
use crate::{
    CalculationCellId, CalculationCellResult, CalculationIssue, CalculationOptions,
    CancellationToken, CellAddress, CellContent, TargetCalculationError,
    TargetCalculationErrorCode, TargetCalculationLimits, TargetCalculationResult,
    WorkbookFingerprint, WorkbookSnapshot,
};

struct Frame {
    cell: CellId,
    dependencies: Vec<CellId>,
    next: usize,
}

struct Planner<'trust> {
    loaded: BTreeSet<CellId>,
    names: BTreeSet<usize>,
    done: BTreeSet<CellId>,
    edges: usize,
    attempts: usize,
    limits: TargetCalculationLimits,
    /// The saved results precedents may take.
    saved: Option<&'trust SavedResultTrust>,
    /// The precedents whose saved result stands for their value, with the result the calculation
    /// gave them, which a requested cell among them still reports.
    substituted: BTreeMap<CellId, CalculationCellResult>,
}

fn cancelled_error() -> TargetCalculationError {
    TargetCalculationError::new(TargetCalculationErrorCode::Cancelled)
}

impl<'workbook> Engine<'workbook> {
    pub(in crate::calculation) fn calculate_targets(
        workbook: &'workbook WorkbookSnapshot,
        targets: &BTreeSet<CalculationCellId>,
        options: CalculationOptions,
        limits: TargetCalculationLimits,
        saved: Option<&SavedResultTrust>,
        collect_spills: bool,
        cancellation: &CancellationToken,
    ) -> Result<TargetCalculationResult, TargetCalculationError> {
        let cancelled = || cancellation.is_cancelled();
        let mut engine = Self::unparsed_cancellable(workbook, options, &cancelled)
            .map_err(|()| cancelled_error())?;
        engine.target_pending = Some(std::cell::RefCell::new(BTreeSet::new()));
        Arc::make_mut(&mut engine.defined_name_asts)
            .resize_with(workbook.defined_names().len(), || None);
        let mut planner = Planner {
            loaded: BTreeSet::new(),
            names: BTreeSet::new(),
            done: BTreeSet::new(),
            edges: 0,
            attempts: 0,
            limits,
            saved,
            substituted: BTreeMap::new(),
        };
        for pass in 0..2 {
            for target in targets {
                if cancelled() {
                    return Err(cancelled_error());
                }
                if let Some(cell) = public_to_internal(workbook, *target)
                    && let Some(owner) = planner.owner(&engine, cell)
                {
                    planner.evaluate(&mut engine, owner, &cancelled)?;
                }
            }
            if pass == 1 || !engine.array_regions.iter().any(|region| region.provisional) {
                break;
            }
            // Resolve references to newly discovered spill followers on the captured scope,
            // matching the full evaluator's second scheduling pass without parsing unrelated formulas.
            planner.done.clear();
            planner.edges = 0;
            planner.substituted.clear();
            engine.dependencies = Arc::new(DependencyGraph::default());
            engine.results.clear();
            engine.retained_results.clear();
            engine.dynamic_spills.clear();
            engine.cycle_cells = Arc::new(BTreeSet::new());
            engine.blocked_cells = Arc::new(BTreeSet::new());
        }
        // Final SCC classification includes cross-edges into already visited branches.
        let schedule =
            crate::calculation::graph::schedule_cancellable(&engine.dependencies, &cancelled)
                .map_err(|()| cancelled_error())?;
        engine.cycle_cells = Arc::new(schedule.cycle_cells);
        engine.blocked_cells = Arc::new(schedule.blocked_cells);
        let mut cells = BTreeMap::new();
        let mut saved_precedents = BTreeMap::new();
        let mut spills = BTreeMap::new();
        let mut memo = crate::calculation::eval::IssueMemo::default();
        for target in targets {
            if cancelled() {
                return Err(cancelled_error());
            }
            if let Some(cell) = public_to_internal(workbook, *target) {
                let owner = planner.owner(&engine, cell);
                let result = if let Some(owner) = owner {
                    let owner_result =
                        planner.substituted.get(&owner).cloned().unwrap_or_else(|| {
                            crate::calculation::pipeline::target_result(
                                workbook, &engine, owner, &mut memo,
                            )
                        });
                    match owner_result {
                        CalculationCellResult::Unavailable(_) => owner_result,
                        _ if owner == cell => owner_result,
                        _ => CalculationCellResult::Value(
                            crate::calculation::convert::cell_from_value(engine.cell_value(cell)),
                        ),
                    }
                } else {
                    CalculationCellResult::Value(crate::calculation::convert::cell_from_value(
                        engine.cell_value(cell),
                    ))
                };
                if matches!(result, CalculationCellResult::Value(_))
                    && let Some(owner) = owner
                {
                    let reached = planner.substituted_precedents(&engine, owner);
                    if !reached.is_empty() {
                        saved_precedents.insert(*target, reached);
                    }
                }
                if collect_spills
                    && owner == Some(cell)
                    && let Some(spill) = spill_values(&engine, cell, limits, &cancelled)?
                {
                    spills.insert(*target, spill);
                }
                cells.insert(*target, result);
            }
        }
        let fingerprint = workbook
            .semantic_fingerprint_cancellable(&cancelled)
            .map_err(|()| cancelled_error())?;
        Ok(TargetCalculationResult {
            cells,
            source_revision: workbook.semantic_revision(),
            source_fingerprint: WorkbookFingerprint::current(fingerprint),
            provenance: source_provenance(workbook),
            options,
            limits,
            evaluated_count: planner.attempts,
            parsed_formula_count: planner.loaded.len(),
            reused_count: 0,
            saved_precedents,
            spills,
        })
    }
}

/// The range and row-major values of the array `anchor` spills, when it spills more than itself.
///
/// # Errors
///
/// Returns the result-cell limit error, before reading any value, for a spill of more cells than
/// `limits` allows results, or the cancellation error.
fn spill_values(
    engine: &Engine<'_>,
    anchor: CellId,
    limits: TargetCalculationLimits,
    cancelled: &impl Fn() -> bool,
) -> Result<Option<(crate::CellRange, Vec<crate::CellValue>)>, TargetCalculationError> {
    let Some(rect) = engine.dynamic_spill(anchor) else {
        return Ok(None);
    };
    if rect.row_start == rect.row_end && rect.col_start == rect.col_end {
        return Ok(None);
    }
    let count =
        u64::from(rect.row_end - rect.row_start + 1) * u64::from(rect.col_end - rect.col_start + 1);
    if count > limits.max_result_cells() as u64 {
        return Err(TargetCalculationError::result_limit(count));
    }
    let corner = |row, column| {
        CellAddress::from_indices(row, column).expect(super::super::targeted::VALIDATED_RANGE)
    };
    let range = crate::CellRange::from_ordered(
        corner(rect.row_start, rect.col_start),
        corner(rect.row_end, rect.col_end),
    );
    let mut values = Vec::new();
    for row in rect.row_start..=rect.row_end {
        if cancelled() {
            return Err(cancelled_error());
        }
        for column in rect.col_start..=rect.col_end {
            values.push(crate::calculation::convert::cell_from_value(
                engine.cell_value((rect.sheet, row, column)),
            ));
        }
    }
    Ok(Some((range, values)))
}

/// Whether the formula at `cell`, or one it reads directly or through other formulas, calls a
/// volatile function, whose saved result belongs to the time the file was saved.
fn reads_volatile(engine: &Engine<'_>, cell: CellId) -> bool {
    let mut visited = BTreeSet::from([cell]);
    let mut pending = vec![cell];
    while let Some(current) = pending.pop() {
        if let Some(expr) = engine.parsed_expr(current) {
            let inputs = crate::calculation::pipeline::formula_volatility(engine, current.0, expr);
            if [Volatility::Today, Volatility::Now, Volatility::Random]
                .into_iter()
                .any(|volatility| inputs.contains(volatility))
            {
                return true;
            }
        }
        for node in engine
            .dependencies
            .dependencies(current)
            .into_iter()
            .flatten()
        {
            if let DependencyNode::Cell(dependency) = node
                && visited.insert(*dependency)
            {
                pending.push(*dependency);
            }
        }
    }
    false
}

impl Planner<'_> {
    /// Gives an evaluated formula that the calculation cannot calculate its saved result, for the
    /// formulas reading it, when the request takes saved results and trusts this one.
    fn substitute_saved_result(&mut self, engine: &mut Engine<'_>, cell: CellId) {
        let Some(trust) = self.saved else {
            return;
        };
        // Planning has not classified cycles yet, so nothing an issue finds carries over between
        // calls.
        let result = crate::calculation::pipeline::target_result(
            engine.workbook,
            engine,
            cell,
            &mut crate::calculation::eval::IssueMemo::default(),
        );
        if !matches!(result, CalculationCellResult::Unavailable(_)) || reads_volatile(engine, cell)
        {
            return;
        }
        let Some(public) = crate::calculation::eval::internal_to_public(engine.workbook, cell)
        else {
            return;
        };
        if let Some(value) = trust.value(engine.workbook, public) {
            engine.retained_results.remove(&cell);
            engine
                .results
                .insert(cell, crate::calculation::convert::value_from_cell(&value));
            self.substituted.insert(cell, result);
        }
    }

    /// Returns the substituted precedents `owner`'s value reads, directly or through other
    /// formulas, without looking past a substituted one.
    fn substituted_precedents(&self, engine: &Engine<'_>, owner: CellId) -> Vec<CalculationCellId> {
        let mut reached = BTreeSet::new();
        let mut visited = BTreeSet::from([owner]);
        let mut pending = vec![owner];
        while let Some(cell) = pending.pop() {
            for node in engine.dependencies.dependencies(cell).into_iter().flatten() {
                let DependencyNode::Cell(dependency) = node else {
                    continue;
                };
                if !visited.insert(*dependency) {
                    continue;
                }
                if self.substituted.contains_key(dependency) {
                    reached.insert(*dependency);
                } else {
                    pending.push(*dependency);
                }
            }
        }
        reached
            .into_iter()
            .filter_map(|cell| crate::calculation::eval::internal_to_public(engine.workbook, cell))
            .collect()
    }

    fn owner(&self, engine: &Engine<'_>, cell: CellId) -> Option<CellId> {
        engine.array_owner(cell).or_else(|| {
            let sheet = engine.workbook.sheets().get(cell.0)?;
            let address = CellAddress::from_indices(cell.1, cell.2).ok()?;
            sheet.formula_addresses().contains(&address).then_some(cell)
        })
    }

    fn prepare(
        &mut self,
        engine: &mut Engine<'_>,
        cell: CellId,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Frame, TargetCalculationError> {
        if self.loaded.insert(cell) {
            if self.loaded.len() > self.limits.max_evaluated_cells() {
                return Err(TargetCalculationError::evaluation_limit(self.attempts));
            }
            if let Some(source) = cell_at(&engine.workbook.sheets()[cell.0], cell.1, cell.2)
                && let CellContent::Formula(formula) = source.content()
                && let Some(text) = formula.text()
            {
                match parse_workbook_formula(
                    engine.workbook,
                    text.as_str(),
                    engine.options.limits(),
                ) {
                    Ok(parsed) => {
                        Arc::make_mut(&mut engine.asts).insert(cell, Arc::new(parsed));
                    }
                    Err(error) => {
                        Arc::make_mut(&mut engine.parse_failures).insert(cell, error);
                    }
                }
            }
            engine
                .prepare_target_names(cell, &mut self.names, cancelled)
                .map_err(|()| cancelled_error())?;
        }
        let dependencies = self.dependencies(engine, cell, cancelled)?;
        Ok(Frame {
            cell,
            dependencies,
            next: 0,
        })
    }

    fn dependencies(
        &mut self,
        engine: &mut Engine<'_>,
        cell: CellId,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Vec<CellId>, TargetCalculationError> {
        let targets = engine
            .target_dependencies(cell, cancelled)
            .map_err(|()| cancelled_error())?;
        // A targeted calculation records only cells, never areas.
        let mut cells = engine
            .dependencies
            .dependencies(cell)
            .into_iter()
            .flatten()
            .filter_map(|node| match node {
                DependencyNode::Cell(cell) => Some(*cell),
                DependencyNode::Area(_) => None,
            })
            .collect::<BTreeSet<_>>();
        for target in targets {
            if cancelled() {
                return Err(cancelled_error());
            }
            match target {
                DependencyTarget::Cell(cell) | DependencyTarget::SpillAnchor(cell) => {
                    if let Some(owner) = self.owner(engine, cell) {
                        cells.insert(owner);
                    }
                }
                DependencyTarget::TableIdentity(_)
                | DependencyTarget::FormulaContent(_)
                | DependencyTarget::ImpactArea(_) => {}
                DependencyTarget::Area(span) => {
                    for rect in span.rects() {
                        for (row, column) in engine.formula_cells_within(&rect) {
                            if cancelled() {
                                return Err(cancelled_error());
                            }
                            cells.insert(
                                self.owner(engine, (rect.sheet, row, column))
                                    .unwrap_or((rect.sheet, row, column)),
                            );
                            if cells.len() as u64 > engine.options.limits().max_dependency_edges() {
                                break;
                            }
                        }
                        for region in &engine.array_regions {
                            if cancelled() {
                                return Err(cancelled_error());
                            }
                            if rect.sheet == region.rect.sheet
                                && rect.row_start <= region.rect.row_end
                                && rect.row_end >= region.rect.row_start
                                && rect.col_start <= region.rect.col_end
                                && rect.col_end >= region.rect.col_start
                            {
                                cells.insert(region.anchor);
                            }
                        }
                    }
                }
            }
            if cells.len() as u64 > engine.options.limits().max_dependency_edges() {
                break;
            }
        }
        let previous = engine.dependencies.dependencies(cell).map_or(0, <[_]>::len);
        let total = self
            .edges
            .saturating_sub(previous)
            .saturating_add(cells.len());
        if total as u64 > engine.options.limits().max_dependency_edges() {
            engine.retained_results.insert(
                cell,
                CalculationCellResult::Unavailable(CalculationIssue::resource_limit(
                    crate::calculation::CalculationLimitKind::DependencyEdges,
                )),
            );
            engine.results.insert(
                cell,
                Value::Error(ErrorKind::ResourceLimit(
                    crate::calculation::CalculationLimitKind::DependencyEdges,
                )),
            );
            cells.clear();
        } else {
            self.edges = total;
        }
        let dependencies = cells.into_iter().collect::<Vec<_>>();
        Arc::make_mut(&mut engine.dependencies).insert_cells(cell, dependencies.clone());
        Ok(dependencies)
    }

    fn evaluate(
        &mut self,
        engine: &mut Engine<'_>,
        root: CellId,
        cancelled: &impl Fn() -> bool,
    ) -> Result<(), TargetCalculationError> {
        if self.done.contains(&root) {
            return Ok(());
        }
        let mut stack = vec![self.prepare(engine, root, cancelled)?];
        let mut active = BTreeMap::from([(root, 0_usize)]);
        while let Some(frame) = stack.last_mut() {
            if cancelled() {
                return Err(cancelled_error());
            }
            let cell = frame.cell;
            if let Some(&dependency) = frame.dependencies.get(frame.next) {
                frame.next += 1;
                if let Some(&start) = active.get(&dependency) {
                    for entry in &stack[start..] {
                        Arc::make_mut(&mut engine.cycle_cells).insert(entry.cell);
                    }
                } else if !self.done.contains(&dependency) {
                    let frame = self.prepare(engine, dependency, cancelled)?;
                    active.insert(dependency, stack.len());
                    stack.push(frame);
                }
                continue;
            }
            if !engine.cycle_cells.contains(&cell) && !engine.retained_results.contains_key(&cell) {
                // Dynamic reference selectors may only resolve after their input formulas finish.
                let refreshed = self.dependencies(engine, cell, cancelled)?;
                let known = frame.dependencies.iter().copied().collect::<BTreeSet<_>>();
                let added = refreshed
                    .into_iter()
                    .filter(|dependency| !known.contains(dependency))
                    .collect::<Vec<_>>();
                if !added.is_empty() {
                    frame.dependencies.extend(added);
                    continue;
                }
                if engine.retained_results.contains_key(&cell) {
                    // A refreshed dynamic scope may exhaust the dependency budget.
                } else if frame.dependencies.iter().any(|dependency| {
                    engine.cycle_cells.contains(dependency)
                        || engine.blocked_cells.contains(dependency)
                }) {
                    Arc::make_mut(&mut engine.blocked_cells).insert(cell);
                } else {
                    if self.attempts >= self.limits.max_evaluated_cells() {
                        return Err(TargetCalculationError::evaluation_limit(self.attempts));
                    }
                    self.attempts += 1;
                    if let Some(pending) = &engine.target_pending {
                        pending.borrow_mut().clear();
                    }
                    engine
                        .evaluate_one(cell, cancelled)
                        .map_err(|()| cancelled_error())?;
                    let pending = engine
                        .target_pending
                        .as_ref()
                        .map(|pending| std::mem::take(&mut *pending.borrow_mut()))
                        .unwrap_or_default();
                    let added = pending
                        .into_iter()
                        .filter(|dependency| !known.contains(dependency))
                        .collect::<Vec<_>>();
                    if !added.is_empty() {
                        self.edges = self.edges.saturating_add(added.len());
                        if self.edges as u64 > engine.options.limits().max_dependency_edges() {
                            engine.retained_results.insert(
                                cell,
                                CalculationCellResult::Unavailable(
                                    CalculationIssue::resource_limit(
                                        crate::calculation::CalculationLimitKind::DependencyEdges,
                                    ),
                                ),
                            );
                            engine.results.insert(
                                cell,
                                Value::Error(ErrorKind::ResourceLimit(
                                    crate::calculation::CalculationLimitKind::DependencyEdges,
                                )),
                            );
                        } else {
                            frame.dependencies.extend(added);
                            Arc::make_mut(&mut engine.dependencies)
                                .insert_cells(cell, frame.dependencies.clone());
                            continue;
                        }
                    }
                    engine.evaluated_cells.insert(cell);
                    self.substitute_saved_result(engine, cell);
                }
            }
            // A formula left with a dependency-budget result before evaluating takes its saved
            // result as one that evaluated to an issue does.
            if engine.retained_results.contains_key(&cell) {
                self.substitute_saved_result(engine, cell);
            }
            self.done.insert(cell);
            active.remove(&cell);
            stack.pop();
        }
        Ok(())
    }
}
