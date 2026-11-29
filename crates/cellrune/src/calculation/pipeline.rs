use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::ast::{Expr, SheetPrefix};
use super::convert::cell_from_value;
use super::error::parse_error_detail;
use super::eval::{CompiledWorkbook, Engine, internal_to_public, public_to_internal};
use super::functions::descriptor::{DependencyKind, ReferenceMetadataKind, Volatility};
use super::functions::{
    CallableShadow, DynamicFunction, Evaluator, builtin_invocation_arguments_are_reachable,
    callable_shadow_arguments_are_reachable, classify_callable_value, descriptor_sheet_span_policy,
    direct_builtin_callable, function_argument_is_callable, function_arguments_are_reachable,
    function_dependency_kind, function_evaluator, function_reads_number_formats,
    function_volatility, is_supported_function, normalize_name,
};
use super::lambda::definition;
use super::scope::DefinedLambdaId;
use super::scope::canonical_local_name;
use super::sheet_span::{ARRAY_EXPRESSION_POLICY, SheetSpanPolicy};
use super::value::{ErrorKind, Value};
use super::{
    CalculationCellId, CalculationCellResult, CalculationIssue, CalculationIssueCode,
    CalculationLimitKind, CalculationOptions, CalculationSnapshot, FormulaCapability,
    FormulaCapabilityEntry, FormulaCapabilityReport, MaterializedCalculationCell,
    MaterializedResultOrigin,
};
use crate::{CellAddress, CellContent, DefinedNameScope, FormulaMetadata, WorkbookSnapshot};

#[derive(Clone, Copy)]
struct NameScanContext {
    sheet: usize,
    defined_name_scope: Option<DefinedNameScope>,
}

fn dynamic_function(name: &str) -> Option<DynamicFunction> {
    match function_evaluator(name) {
        Some(Evaluator::Dynamic(function)) => Some(function),
        _ => None,
    }
}

impl NameScanContext {
    const fn root(sheet: usize) -> Self {
        Self {
            sheet,
            defined_name_scope: None,
        }
    }

    const fn for_definition(self, defined_name_scope: DefinedNameScope) -> Self {
        Self {
            defined_name_scope: Some(defined_name_scope),
            ..self
        }
    }
}

fn typed_invocation_arguments_are_reachable(
    engine: &Engine<'_>,
    sheet: NameScanContext,
    callee: &Expr,
    args: &[Expr],
    local_scope: &CapabilityScope,
) -> bool {
    builtin_invocation_arguments_are_reachable(callee, args, |name| {
        if let Some(shadow) = local_scope.callable_shadow(name) {
            return shadow;
        }
        engine.callable_shadow_for_name(sheet.sheet, sheet.defined_name_scope, name)
    })
}

fn typed_invocation_shadow(
    engine: &Engine<'_>,
    sheet: NameScanContext,
    callee: &Expr,
    local_scope: &CapabilityScope,
) -> Option<(super::functions::BuiltinCallable, CallableShadow)> {
    let callable = direct_builtin_callable(callee)?;
    let name = callable.canonical_name();
    let shadow = local_scope.callable_shadow(name).unwrap_or_else(|| {
        engine.callable_shadow_for_name(sheet.sheet, sheet.defined_name_scope, name)
    });
    Some((callable, shadow))
}

fn call_shadow_arguments_are_reachable(
    engine: &Engine<'_>,
    sheet: NameScanContext,
    name: &str,
    args: &[Expr],
    local_scope: &CapabilityScope,
) -> Option<bool> {
    call_shadow(engine, sheet, name, local_scope)
        .map(|shadow| callable_shadow_arguments_are_reachable(shadow, None, args.len()))
}

fn call_shadow(
    engine: &Engine<'_>,
    sheet: NameScanContext,
    name: &str,
    local_scope: &CapabilityScope,
) -> Option<CallableShadow> {
    local_scope.callable_shadow(name).or_else(|| {
        engine
            .resolve_name_expr_with_id_for_scope(sheet.sheet, sheet.defined_name_scope, name)
            .map(|_| engine.callable_shadow_for_name(sheet.sheet, sheet.defined_name_scope, name))
    })
}

pub(super) fn scan_formula_capabilities(
    workbook: &WorkbookSnapshot,
    options: CalculationOptions,
) -> FormulaCapabilityReport {
    let engine = Engine::analyze(workbook, options);
    scan_with_engine(workbook, &engine)
}

mod usage;
pub(super) use usage::scan_function_usage;

fn scan_with_engine(workbook: &WorkbookSnapshot, engine: &Engine<'_>) -> FormulaCapabilityReport {
    scan_with_engine_cancellable(workbook, engine, &|| false)
        .expect("non-cancellable capability scan cannot be cancelled")
}

fn scan_with_engine_cancellable(
    workbook: &WorkbookSnapshot,
    engine: &Engine<'_>,
    cancelled: &impl Fn() -> bool,
) -> Result<FormulaCapabilityReport, ()> {
    let mut entries = Vec::new();
    for (sheet_index, sheet) in workbook.sheets().iter().enumerate() {
        for cell in sheet.cells() {
            if cancelled() {
                return Err(());
            }
            let CellContent::Formula(_) = cell.content() else {
                continue;
            };
            let id = CalculationCellId::new(sheet.id(), cell.address());
            let issues = formula_issues(engine, sheet_index, cell);
            let capability = if issues.is_empty() {
                FormulaCapability::Supported
            } else {
                FormulaCapability::Unsupported(issues)
            };
            entries.push(FormulaCapabilityEntry::new(id, capability));
        }
    }
    Ok(FormulaCapabilityReport::new(entries))
}

pub(super) fn formula_issues(
    engine: &Engine<'_>,
    sheet_index: usize,
    cell: &crate::Cell,
) -> Vec<CalculationIssue> {
    let CellContent::Formula(formula) = cell.content() else {
        return Vec::new();
    };
    let internal_id = (
        sheet_index,
        cell.address().row().get(),
        cell.address().column().get(),
    );
    let mut issues = Vec::new();
    if engine.has_dependency_limit(internal_id) {
        issues.push(CalculationIssue::resource_limit(
            CalculationLimitKind::DependencyEdges,
        ));
    }
    let has_name_cycle = engine.has_name_cycle(internal_id);
    let has_name_limit = engine.has_name_limit(internal_id);
    if has_name_cycle {
        issues.push(CalculationIssue::new(
            CalculationIssueCode::UnsupportedName,
            None,
        ));
    }
    if has_name_limit {
        issues.push(CalculationIssue::resource_limit(
            CalculationLimitKind::FormulaNestingDepth,
        ));
    }
    let supported_metadata = match formula.metadata() {
        FormulaMetadata::Normal | FormulaMetadata::Shared { .. } => true,
        FormulaMetadata::Array { .. } => formula
            .metadata()
            .legacy_array_range_at(cell.address())
            .is_some(),
        FormulaMetadata::DynamicArray { .. } => formula
            .metadata()
            .dynamic_array_range_at(cell.address())
            .is_some(),
        FormulaMetadata::DataTable { .. } => false,
    };
    if !supported_metadata {
        issues.push(CalculationIssue::new(
            CalculationIssueCode::UnsupportedExpression,
            None,
        ));
    }
    match formula.text() {
        None => issues.push(CalculationIssue::new(
            CalculationIssueCode::MissingFormulaText,
            None,
        )),
        Some(_) => match engine.parse_failure(internal_id) {
            Some(error) => match error.limit {
                Some(limit) => issues.push(CalculationIssue::resource_limit(limit)),
                None => issues.push(CalculationIssue::new(
                    CalculationIssueCode::ParseError,
                    Some(parse_error_detail(error)),
                )),
            },
            None if has_name_cycle || has_name_limit => {}
            None => match engine.parsed_expr(internal_id) {
                Some(expr) => inspect_expr(
                    engine,
                    NameScanContext::root(sheet_index),
                    expr,
                    CapabilityInspectionPolicy::new(ARRAY_EXPRESSION_POLICY, false),
                    &mut HashSet::new(),
                    &mut CapabilityScope::default(),
                    &mut issues,
                ),
                None => issues.push(CalculationIssue::new(
                    CalculationIssueCode::ParseError,
                    None,
                )),
            },
        },
    }
    issues.sort_by(|left, right| (left.code(), left.detail()).cmp(&(right.code(), right.detail())));
    issues.dedup();
    issues
}

pub(super) fn calculate_workbook(
    workbook: &WorkbookSnapshot,
    options: CalculationOptions,
) -> CalculationSnapshot {
    let engine = Engine::evaluate(workbook, options);
    snapshot_from_engine(workbook, options, &engine)
}

pub(super) fn calculate_and_compile(
    workbook: &WorkbookSnapshot,
    options: CalculationOptions,
    cancelled: impl Fn() -> bool,
) -> Result<(CalculationSnapshot, CompiledWorkbook, CalculationWork), ()> {
    let engine = Engine::evaluate_cancellable(workbook, options, &cancelled)?;
    let work = calculation_work(workbook, &engine);
    let snapshot = snapshot_from_engine_cancellable(workbook, options, &engine, &cancelled)?;
    let compiled = engine.compiled(&cancelled)?;
    Ok((snapshot, compiled, work))
}

#[derive(Debug)]
pub(super) struct CalculationWork {
    pub(super) evaluated_cells: BTreeSet<CalculationCellId>,
    pub(super) function_iterations: u64,
    pub(super) reference_cells: u64,
}

fn calculation_work(workbook: &WorkbookSnapshot, engine: &Engine<'_>) -> CalculationWork {
    CalculationWork {
        evaluated_cells: engine
            .evaluated_cells()
            .filter_map(|cell| internal_to_public(workbook, cell))
            .collect(),
        function_iterations: engine.function_iterations(),
        reference_cells: engine.reference_cells(),
    }
}

/// Calculates `workbook` with the formulas and order of `compiled`, and returns the work it
/// did with the calculation, which is `None` when `compiled` no longer holds for the values, so
/// that only compiling the workbook again gives its result.
pub(super) fn calculate_from_compiled(
    workbook: &WorkbookSnapshot,
    options: CalculationOptions,
    compiled: &CompiledWorkbook,
    previous: Option<&CalculationSnapshot>,
    dirty: Option<&BTreeSet<CalculationCellId>>,
    cancelled: impl Fn() -> bool,
) -> Result<(Option<CalculationSnapshot>, CalculationWork), ()> {
    let (engine, stale) =
        Engine::evaluate_compiled(workbook, options, compiled, previous, dirty, &cancelled)?;
    let work = calculation_work(workbook, &engine);
    if stale {
        return Ok((None, work));
    }
    let snapshot = match (previous, dirty) {
        (Some(previous), Some(dirty)) => {
            // The pass also evaluates formulas outside `dirty` whose kept results it read, and
            // their results are classified again with the dirty ones.
            let classified = if work.evaluated_cells.is_subset(dirty) {
                Cow::Borrowed(dirty)
            } else {
                Cow::Owned(dirty.union(&work.evaluated_cells).copied().collect())
            };
            snapshot_from_incremental_engine_cancellable(
                workbook,
                options,
                &engine,
                previous,
                &classified,
                &cancelled,
            )?
        }
        _ => snapshot_from_engine_cancellable(workbook, options, &engine, &cancelled)?,
    };
    Ok((Some(snapshot), work))
}

fn snapshot_from_incremental_engine_cancellable(
    workbook: &WorkbookSnapshot,
    options: CalculationOptions,
    engine: &Engine<'_>,
    previous: &CalculationSnapshot,
    dirty: &BTreeSet<CalculationCellId>,
    cancelled: &impl Fn() -> bool,
) -> Result<CalculationSnapshot, ()> {
    // A dirty formula reports its capability issue, and a formula reading one is blocked, exactly
    // as the full snapshot classifies them.
    let mut unsupported = BTreeMap::new();
    for public_id in dirty {
        if cancelled() {
            return Err(());
        }
        let Some(internal_id) = public_to_internal(workbook, *public_id) else {
            continue;
        };
        let Some(cell) = workbook.sheets()[internal_id.0].cell(public_id.address()) else {
            continue;
        };
        if let Some(issue) = formula_issues(engine, internal_id.0, cell)
            .into_iter()
            .next()
        {
            unsupported.insert(internal_id, issue);
        }
    }
    let direct_unavailable = unsupported.keys().copied().collect::<BTreeSet<_>>();
    let mut cells = BTreeMap::new();
    let mut removed_formulas = BTreeSet::new();
    for public_id in dirty {
        if cancelled() {
            return Err(());
        }
        // A dirty cell of a deleted sheet held a formula that is gone with it.
        let Some(internal_id) = public_to_internal(workbook, *public_id) else {
            removed_formulas.insert(*public_id);
            continue;
        };
        if !engine.cell_has_formula(internal_id) {
            removed_formulas.insert(*public_id);
            continue;
        }
        let result = if let Some(issue) = unsupported.get(&internal_id) {
            CalculationCellResult::Unavailable(issue.clone())
        } else if engine.cycle_cells.contains(&internal_id) {
            CalculationCellResult::Unavailable(CalculationIssue::new(
                CalculationIssueCode::CircularReference,
                None,
            ))
        } else if engine.blocked_cells.contains(&internal_id) {
            CalculationCellResult::Unavailable(CalculationIssue::new(
                CalculationIssueCode::BlockedByUpstream,
                None,
            ))
        } else {
            match engine.cell_value(internal_id) {
                Value::Error(ErrorKind::ResourceLimit(limit)) => {
                    CalculationCellResult::Unavailable(CalculationIssue::resource_limit(limit))
                }
                Value::Error(ErrorKind::Unsupported) => {
                    let missing_volatile_input = engine
                        .parsed_expr(internal_id)
                        .is_some_and(|expr| misses_volatile_input(engine, internal_id.0, expr));
                    let code = if missing_volatile_input {
                        CalculationIssueCode::VolatileInputMissing
                    } else if engine.has_unavailable_dependency(internal_id, &direct_unavailable) {
                        CalculationIssueCode::BlockedByUpstream
                    } else {
                        CalculationIssueCode::UnsupportedExpression
                    };
                    CalculationCellResult::Unavailable(CalculationIssue::new(code, None))
                }
                value => CalculationCellResult::Value(cell_from_value(value)),
            }
        };
        cells.insert(*public_id, result);
    }
    let materialized =
        build_incremental_materialization_cancellable(workbook, engine, &cells, cancelled)?;
    previous.apply_incremental_patch_cancellable(
        super::IncrementalCalculationPatch::new(
            dirty,
            removed_formulas,
            cells,
            materialized,
            workbook,
            options,
        ),
        cancelled,
    )
}

fn build_incremental_materialization_cancellable(
    workbook: &WorkbookSnapshot,
    engine: &Engine<'_>,
    cells: &BTreeMap<CalculationCellId, CalculationCellResult>,
    cancelled: &impl Fn() -> bool,
) -> Result<BTreeMap<CalculationCellId, MaterializedCalculationCell>, ()> {
    let mut materialized = BTreeMap::new();
    for (anchor, anchor_result) in cells {
        if cancelled() {
            return Err(());
        }
        materialized.insert(
            *anchor,
            MaterializedCalculationCell::new(
                MaterializedResultOrigin::DirectFormula,
                anchor_result.clone(),
            ),
        );
        let Some(internal_anchor) = public_to_internal(workbook, *anchor) else {
            continue;
        };
        let Some(sheet) = workbook.sheets().get(internal_anchor.0) else {
            continue;
        };
        let Some(cell) = sheet.cell(anchor.address()) else {
            continue;
        };
        let CellContent::Formula(formula) = cell.content() else {
            continue;
        };
        let (range, origin) = match formula.metadata() {
            FormulaMetadata::Array { range, .. } if range.start() == anchor.address() => (
                *range,
                MaterializedResultOrigin::LegacyArray {
                    anchor: *anchor,
                    range: *range,
                },
            ),
            FormulaMetadata::DynamicArray { .. } => {
                let Some(resolved) = engine.dynamic_spill(internal_anchor) else {
                    continue;
                };
                let range = crate::CellRange::new(
                    CellAddress::from_indices(resolved.row_start, resolved.col_start)
                        .expect("resolved dynamic start is valid"),
                    CellAddress::from_indices(resolved.row_end, resolved.col_end)
                        .expect("resolved dynamic end is valid"),
                )
                .expect("resolved dynamic range is ordered");
                (
                    range,
                    MaterializedResultOrigin::DynamicSpill {
                        anchor: *anchor,
                        range,
                    },
                )
            }
            FormulaMetadata::Normal
            | FormulaMetadata::Shared { .. }
            | FormulaMetadata::Array { .. }
            | FormulaMetadata::DataTable { .. } => continue,
        };
        visit_materialized_range(engine, sheet, range, origin, cancelled, |address| {
            let id = CalculationCellId::new(sheet.id(), address);
            let result = if id == *anchor {
                anchor_result.clone()
            } else {
                match anchor_result {
                    CalculationCellResult::Unavailable(issue) => {
                        CalculationCellResult::Unavailable(issue.clone())
                    }
                    CalculationCellResult::Value(_) => {
                        CalculationCellResult::Value(cell_from_value(engine.cell_value((
                            internal_anchor.0,
                            address.row().get(),
                            address.column().get(),
                        ))))
                    }
                }
            };
            materialized.insert(id, MaterializedCalculationCell::new(origin, result));
        })?;
    }
    Ok(materialized)
}

/// Visits, in row-major order, the cells of `range` that the array of `origin` materializes:
/// every cell, except that a legacy array declared over more cells than `max_array_cells`, whose
/// anchor the engine left with that limit, materializes only the cells `sheet` stores. Its
/// declared range alone would otherwise make the view, and every write reading it, as large as
/// the range.
fn visit_materialized_range(
    engine: &Engine<'_>,
    sheet: &crate::Sheet,
    range: crate::CellRange,
    origin: MaterializedResultOrigin,
    cancelled: &impl Fn() -> bool,
    mut visit: impl FnMut(CellAddress),
) -> Result<(), ()> {
    let rows = range.start().row().get()..=range.end().row().get();
    let columns = range.start().column().get()..=range.end().column().get();
    let declared = u64::from(range.end().row().get() - range.start().row().get() + 1)
        * u64::from(range.end().column().get() - range.start().column().get() + 1);
    if matches!(origin, MaterializedResultOrigin::LegacyArray { .. })
        && engine.ensure_array_cells(declared).is_err()
    {
        for cell in sheet.cells_in(rows, columns) {
            if cancelled() {
                return Err(());
            }
            visit(cell.address());
        }
        return Ok(());
    }
    for row in rows {
        for column in columns.clone() {
            if cancelled() {
                return Err(());
            }
            visit(
                CellAddress::from_indices(row, column)
                    .expect("validated array range produces valid addresses"),
            );
        }
    }
    Ok(())
}

fn snapshot_from_engine(
    workbook: &WorkbookSnapshot,
    options: CalculationOptions,
    engine: &Engine<'_>,
) -> CalculationSnapshot {
    snapshot_from_engine_cancellable(workbook, options, engine, &|| false)
        .expect("non-cancellable snapshot construction cannot be cancelled")
}

fn snapshot_from_engine_cancellable(
    workbook: &WorkbookSnapshot,
    options: CalculationOptions,
    engine: &Engine<'_>,
    cancelled: &impl Fn() -> bool,
) -> Result<CalculationSnapshot, ()> {
    let report = scan_with_engine_cancellable(workbook, engine, cancelled)?;
    let mut unsupported = BTreeMap::new();
    for entry in report.entries() {
        if cancelled() {
            return Err(());
        }
        if let FormulaCapability::Unsupported(issues) = entry.capability()
            && let Some(issue) = issues.first()
        {
            unsupported.insert(entry.cell(), issue.clone());
        }
    }
    let mut direct_unavailable = BTreeSet::new();
    for cell in unsupported.keys() {
        if cancelled() {
            return Err(());
        }
        if let Some(cell) = public_to_internal(workbook, *cell) {
            direct_unavailable.insert(cell);
        }
    }
    let mut cells = BTreeMap::new();
    for (sheet_index, sheet) in workbook.sheets().iter().enumerate() {
        for cell in sheet.cells() {
            if cancelled() {
                return Err(());
            }
            let CellContent::Formula(_) = cell.content() else {
                continue;
            };
            let public_id = CalculationCellId::new(sheet.id(), cell.address());
            let internal_id = (
                sheet_index,
                cell.address().row().get(),
                cell.address().column().get(),
            );
            let result = if let Some(retained) = engine.retained_result(internal_id) {
                retained.clone()
            } else if let Some(issue) = unsupported.get(&public_id) {
                CalculationCellResult::Unavailable(issue.clone())
            } else if engine.cycle_cells.contains(&internal_id) {
                CalculationCellResult::Unavailable(CalculationIssue::new(
                    CalculationIssueCode::CircularReference,
                    None,
                ))
            } else if engine.blocked_cells.contains(&internal_id) {
                CalculationCellResult::Unavailable(CalculationIssue::new(
                    CalculationIssueCode::BlockedByUpstream,
                    None,
                ))
            } else {
                match engine.cell_value(internal_id) {
                    Value::Error(ErrorKind::ResourceLimit(limit)) => {
                        CalculationCellResult::Unavailable(CalculationIssue::resource_limit(limit))
                    }
                    Value::Error(ErrorKind::Unsupported) => {
                        let missing_volatile_input = engine
                            .parsed_expr(internal_id)
                            .is_some_and(|expr| misses_volatile_input(engine, sheet_index, expr));
                        let code = if missing_volatile_input {
                            CalculationIssueCode::VolatileInputMissing
                        } else if engine
                            .has_unavailable_dependency(internal_id, &direct_unavailable)
                        {
                            CalculationIssueCode::BlockedByUpstream
                        } else {
                            CalculationIssueCode::UnsupportedExpression
                        };
                        CalculationCellResult::Unavailable(CalculationIssue::new(code, None))
                    }
                    value => CalculationCellResult::Value(cell_from_value(value)),
                }
            };
            cells.insert(public_id, result);
        }
    }
    let materialized_cells =
        build_materialization_view_cancellable(workbook, engine, &cells, cancelled)?;
    CalculationSnapshot::new_cancellable(cells, materialized_cells, workbook, options, cancelled)
}

fn build_materialization_view_cancellable(
    workbook: &WorkbookSnapshot,
    engine: &Engine<'_>,
    cells: &BTreeMap<CalculationCellId, CalculationCellResult>,
    cancelled: &impl Fn() -> bool,
) -> Result<BTreeMap<CalculationCellId, MaterializedCalculationCell>, ()> {
    let mut materialized = BTreeMap::new();
    for (cell, result) in cells {
        if cancelled() {
            return Err(());
        }
        materialized.insert(
            *cell,
            MaterializedCalculationCell::new(
                MaterializedResultOrigin::DirectFormula,
                result.clone(),
            ),
        );
    }
    for (sheet_index, sheet) in workbook.sheets().iter().enumerate() {
        for cell in sheet.cells() {
            if cancelled() {
                return Err(());
            }
            let CellContent::Formula(formula) = cell.content() else {
                continue;
            };
            let anchor = CalculationCellId::new(sheet.id(), cell.address());
            let Some(anchor_result) = cells.get(&anchor) else {
                continue;
            };
            let (range, origin) = match formula.metadata() {
                FormulaMetadata::Array { range, .. } if range.start() == cell.address() => (
                    *range,
                    MaterializedResultOrigin::LegacyArray {
                        anchor,
                        range: *range,
                    },
                ),
                FormulaMetadata::DynamicArray { .. } => {
                    let Some(resolved) = engine.dynamic_spill((
                        sheet_index,
                        cell.address().row().get(),
                        cell.address().column().get(),
                    )) else {
                        continue;
                    };
                    let range = crate::CellRange::new(
                        CellAddress::from_indices(resolved.row_start, resolved.col_start)
                            .expect("resolved dynamic start is valid"),
                        CellAddress::from_indices(resolved.row_end, resolved.col_end)
                            .expect("resolved dynamic end is valid"),
                    )
                    .expect("resolved dynamic range is ordered");
                    (
                        range,
                        MaterializedResultOrigin::DynamicSpill { anchor, range },
                    )
                }
                FormulaMetadata::Normal
                | FormulaMetadata::Shared { .. }
                | FormulaMetadata::Array { .. }
                | FormulaMetadata::DataTable { .. } => continue,
            };
            visit_materialized_range(engine, sheet, range, origin, cancelled, |address| {
                let id = CalculationCellId::new(sheet.id(), address);
                let result = if id == anchor {
                    anchor_result.clone()
                } else {
                    match anchor_result {
                        CalculationCellResult::Unavailable(issue) => {
                            CalculationCellResult::Unavailable(issue.clone())
                        }
                        CalculationCellResult::Value(_) => CalculationCellResult::Value(
                            super::convert::cell_from_value(engine.cell_value((
                                sheet_index,
                                address.row().get(),
                                address.column().get(),
                            ))),
                        ),
                    }
                };
                materialized.insert(id, MaterializedCalculationCell::new(origin, result));
            })?;
        }
    }
    Ok(materialized)
}

/// The volatile calculation inputs a formula reads, and whether it reads number formats, which
/// a format-only edit changes without changing any cell's value.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct VolatileInputs {
    today: bool,
    now: bool,
    random: bool,
    number_formats: bool,
}

impl VolatileInputs {
    const fn of(volatility: Volatility) -> Self {
        Self {
            today: matches!(volatility, Volatility::Today),
            now: matches!(volatility, Volatility::Now),
            random: matches!(volatility, Volatility::Random),
            number_formats: false,
        }
    }

    pub(super) const fn reads_number_formats(self) -> bool {
        self.number_formats
    }

    pub(super) const fn contains(self, volatility: Volatility) -> bool {
        match volatility {
            Volatility::Today => self.today,
            Volatility::Now => self.now,
            Volatility::Random => self.random,
            Volatility::None => false,
        }
    }
}

impl std::ops::BitOr for VolatileInputs {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self {
            today: self.today || other.today,
            now: self.now || other.now,
            random: self.random || other.random,
            number_formats: self.number_formats || other.number_formats,
        }
    }
}

impl std::ops::BitOrAssign for VolatileInputs {
    fn bitor_assign(&mut self, other: Self) {
        *self = *self | other;
    }
}

/// Reports whether `expr` calls a volatile function whose deterministic input the options omit.
fn misses_volatile_input(engine: &Engine<'_>, sheet: usize, expr: &Expr) -> bool {
    let options = engine.calculation_options();
    let missing = [
        (options.today_serial().is_none(), Volatility::Today),
        (options.now_serial().is_none(), Volatility::Now),
        (options.random_seed().is_none(), Volatility::Random),
    ];
    if missing.iter().all(|(missing, _)| !missing) {
        return false;
    }
    let read = formula_volatility(engine, sheet, expr);
    missing
        .into_iter()
        .any(|(missing, volatility)| missing && read.contains(volatility))
}

/// Returns the volatile inputs read by the functions `expr` calls, directly or through defined
/// names and LAMBDA bodies.
pub(super) fn formula_volatility(engine: &Engine<'_>, sheet: usize, expr: &Expr) -> VolatileInputs {
    expr_volatility(
        engine,
        NameScanContext::root(sheet),
        expr,
        &mut BTreeSet::new(),
        &mut CapabilityScope::default(),
    )
}

fn exprs_volatility<'a>(
    engine: &Engine<'_>,
    sheet: NameScanContext,
    exprs: impl IntoIterator<Item = &'a Expr>,
    names: &mut BTreeSet<DefinedLambdaId>,
    local_scope: &mut CapabilityScope,
) -> VolatileInputs {
    exprs
        .into_iter()
        .fold(VolatileInputs::default(), |read, expr| {
            read | expr_volatility(engine, sheet, expr, names, local_scope)
        })
}

fn expr_volatility(
    engine: &Engine<'_>,
    sheet: NameScanContext,
    expr: &Expr,
    names: &mut BTreeSet<DefinedLambdaId>,
    local_scope: &mut CapabilityScope,
) -> VolatileInputs {
    crate::calculation::stack::grow(|| match expr {
        Expr::Call { name, args } => {
            if let Some(arguments_are_reachable) =
                call_shadow_arguments_are_reachable(engine, sheet, name, args, local_scope)
            {
                let mut read = VolatileInputs::default();
                let shadow = call_shadow(engine, sheet, name, local_scope)
                    .expect("shadow reachability implies a shadow state");
                if shadow != CallableShadow::CyclicNonCallable
                    && let Some((id, named)) = engine.resolve_name_expr_with_id_for_scope(
                        sheet.sheet,
                        sheet.defined_name_scope,
                        name,
                    )
                    && names.insert(id.clone())
                {
                    read |= expr_volatility(
                        engine,
                        sheet.for_definition(id.scope()),
                        named,
                        names,
                        &mut CapabilityScope::default(),
                    );
                }
                if arguments_are_reachable {
                    read |= exprs_volatility(engine, sheet, args, names, local_scope);
                }
                return read;
            }
            if is_supported_function(name)
                && !function_arguments_are_reachable(
                    name,
                    args,
                    engine.calculation_limits().max_let_bindings(),
                )
            {
                return VolatileInputs::default();
            }
            let mut called =
                function_volatility(name).map_or_else(VolatileInputs::default, VolatileInputs::of);
            called.number_formats = function_reads_number_formats(name);
            match dynamic_function(name) {
                Some(DynamicFunction::Let) => {
                    let previous_len = local_scope.len();
                    let mut read = called;
                    if let Some((final_expr, pairs)) = args.split_last() {
                        for pair in pairs.chunks_exact(2) {
                            read |= expr_volatility(engine, sheet, &pair[1], names, local_scope);
                            if let Expr::Name(binding_name) = &pair[0] {
                                local_scope.push_expression(engine, sheet, binding_name, &pair[1]);
                            }
                        }
                        read |= expr_volatility(engine, sheet, final_expr, names, local_scope);
                    }
                    local_scope.truncate(previous_len);
                    read
                }
                Some(DynamicFunction::Lambda) => {
                    let Some(lambda) = definition(expr) else {
                        return called;
                    };
                    let previous_len = local_scope.len();
                    for parameter in lambda.parameters() {
                        local_scope.push_parameter(parameter.clone());
                    }
                    let read =
                        called | expr_volatility(engine, sheet, lambda.body(), names, local_scope);
                    local_scope.truncate(previous_len);
                    read
                }
                Some(DynamicFunction::Map) => {
                    let Some((lambda_expr, array_exprs)) = args.split_last() else {
                        return called;
                    };
                    let Some(lambda) = definition(lambda_expr) else {
                        return called;
                    };
                    let mut read =
                        called | exprs_volatility(engine, sheet, array_exprs, names, local_scope);
                    let previous_len = local_scope.len();
                    for parameter in lambda.parameters() {
                        local_scope.push_parameter(parameter.clone());
                    }
                    read |= expr_volatility(engine, sheet, lambda.body(), names, local_scope);
                    local_scope.truncate(previous_len);
                    read
                }
                _ => called | exprs_volatility(engine, sheet, args, names, local_scope),
            }
        }
        Expr::Invoke { callee, args } => {
            let cyclic_callee = typed_invocation_shadow(engine, sheet, callee, local_scope)
                .is_some_and(|(_, shadow)| shadow == CallableShadow::CyclicNonCallable);
            let mut read = VolatileInputs::default();
            if !cyclic_callee {
                read |= expr_volatility(engine, sheet, callee, names, local_scope);
            }
            if typed_invocation_arguments_are_reachable(engine, sheet, callee, args, local_scope) {
                read |= exprs_volatility(engine, sheet, args, names, local_scope);
            }
            read
        }
        Expr::ImplicitIntersection(inner)
        | Expr::SpillRef(inner)
        | Expr::Paren(inner)
        | Expr::Unary { operand: inner, .. } => {
            expr_volatility(engine, sheet, inner, names, local_scope)
        }
        Expr::Binary { left, right, .. }
        | Expr::ReferenceUnion { left, right }
        | Expr::ReferenceIntersection { left, right }
        | Expr::Range {
            start: left,
            end: right,
        } => exprs_volatility(engine, sheet, [&**left, &**right], names, local_scope),
        Expr::Array(rows) => {
            exprs_volatility(engine, sheet, rows.iter().flatten(), names, local_scope)
        }
        Expr::Name(name) => {
            if local_scope.position(name).is_some() {
                return VolatileInputs::default();
            }
            name_volatility(engine, sheet, name, names)
        }
        Expr::BuiltinCallable(callable) => {
            let name = callable.canonical_name();
            if local_scope.position(name).is_some() {
                return VolatileInputs::default();
            }
            name_volatility(engine, sheet, name, names)
        }
        Expr::Number(_)
        | Expr::Text(_)
        | Expr::Logical(_)
        | Expr::ErrorLit(_)
        | Expr::Ref(_)
        | Expr::StructuredRef(_)
        | Expr::ExternalReference(_)
        | Expr::Missing => VolatileInputs::default(),
        Expr::QualifiedName {
            sheet: prefix,
            name,
        } => engine
            .resolve_qualified_name_expr(prefix, name)
            .filter(|(id, _)| names.insert(id.clone()))
            .map_or_else(VolatileInputs::default, |(id, named)| {
                expr_volatility(
                    engine,
                    sheet.for_definition(id.scope()),
                    named,
                    names,
                    &mut CapabilityScope::default(),
                )
            }),
    })
}

/// Follows a defined name once per formula into its definition.
fn name_volatility(
    engine: &Engine<'_>,
    sheet: NameScanContext,
    name: &str,
    names: &mut BTreeSet<DefinedLambdaId>,
) -> VolatileInputs {
    engine
        .resolve_name_expr_with_id_for_scope(sheet.sheet, sheet.defined_name_scope, name)
        .filter(|(id, _)| names.insert(id.clone()))
        .map_or_else(VolatileInputs::default, |(id, named)| {
            expr_volatility(
                engine,
                sheet.for_definition(id.scope()),
                named,
                names,
                &mut CapabilityScope::default(),
            )
        })
}

#[derive(Clone)]
struct CapabilityBinding {
    /// Distinguishes this binding from every other one the scope pushed, so that the inspections
    /// of its value outlive the binding's place in `entries`.
    id: u64,
    name: String,
    expression: Option<Expr>,
    callable_shadow: CallableShadow,
}

#[derive(Default)]
struct CapabilityScope {
    entries: Vec<CapabilityBinding>,
    next_id: u64,
    /// The bindings whose value was inspected where a name used it, with the policy of that use.
    inspected: HashSet<(u64, CapabilityInspectionPolicy)>,
}

impl CapabilityScope {
    fn len(&self) -> usize {
        self.entries.len()
    }

    fn truncate(&mut self, len: usize) {
        self.entries.truncate(len);
    }

    fn push_parameter(&mut self, name: String) {
        let id = self.take_id();
        self.entries.push(CapabilityBinding {
            id,
            name,
            expression: None,
            callable_shadow: CallableShadow::Unknown,
        });
    }

    fn push_expression(
        &mut self,
        engine: &Engine<'_>,
        sheet: NameScanContext,
        name: &str,
        value: &Expr,
    ) {
        let locals = self
            .entries
            .iter()
            .map(|entry| (entry.name.clone(), entry.callable_shadow))
            .collect::<Vec<_>>();
        let mut resolve = |name: &str| -> Result<CallableShadow, std::convert::Infallible> {
            Ok(engine.callable_shadow_for_name(sheet.sheet, sheet.defined_name_scope, name))
        };
        let callable_shadow = classify_callable_value(
            value,
            &locals,
            engine.calculation_limits().max_let_bindings(),
            &mut resolve,
        )
        .expect("static callable classification is infallible");
        let id = self.take_id();
        self.entries.push(CapabilityBinding {
            id,
            name: canonical_local_name(name),
            expression: Some(value.clone()),
            callable_shadow,
        });
    }

    fn take_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Returns the place in `entries` of the innermost binding of `name`.
    fn position(&self, name: &str) -> Option<usize> {
        let key = canonical_local_name(name);
        self.entries.iter().rposition(|entry| entry.name == key)
    }

    fn callable_shadow(&self, name: &str) -> Option<CallableShadow> {
        let key = canonical_local_name(name);
        self.entries
            .iter()
            .rev()
            .find(|entry| entry.name == key)
            .map(|entry| entry.callable_shadow)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct CapabilityInspectionPolicy {
    sheet_span: SheetSpanPolicy,
    suppress_missing_names: bool,
}

impl CapabilityInspectionPolicy {
    const fn new(sheet_span: SheetSpanPolicy, suppress_missing_names: bool) -> Self {
        Self {
            sheet_span,
            suppress_missing_names,
        }
    }

    const fn with_sheet_span(self, sheet_span: SheetSpanPolicy) -> Self {
        Self { sheet_span, ..self }
    }
}

fn inspect_expr(
    engine: &Engine<'_>,
    sheet: NameScanContext,
    expr: &Expr,
    policy: CapabilityInspectionPolicy,
    // Keyed by policy as well as by stable defined-name identity: the sheet-range diagnosis
    // depends on the context a name
    // is reached from, so `SUM(N)+COUNTBLANK(N)` must expand `N` under both policies. Keying by
    // name alone let whichever operand came first decide the whole formula's classification.
    // Re-expansion cannot duplicate issues because the caller sorts and dedups them per cell.
    names: &mut HashSet<(DefinedLambdaId, CapabilityInspectionPolicy)>,
    local_scope: &mut CapabilityScope,
    issues: &mut Vec<CalculationIssue>,
) {
    crate::calculation::stack::grow(|| {
        match expr {
            Expr::Call { name, args } => {
                let normalized = normalize_name(name);
                if let Some(arguments_are_reachable) =
                    call_shadow_arguments_are_reachable(engine, sheet, name, args, local_scope)
                {
                    if let Some((id, named)) = engine.resolve_name_expr_with_id_for_scope(
                        sheet.sheet,
                        sheet.defined_name_scope,
                        name,
                    ) && names.insert((id.clone(), policy))
                    {
                        inspect_expr(
                            engine,
                            sheet.for_definition(id.scope()),
                            named,
                            policy,
                            names,
                            &mut CapabilityScope::default(),
                            issues,
                        );
                    }
                    if arguments_are_reachable {
                        let shadow = call_shadow(engine, sheet, name, local_scope)
                            .expect("shadow reachability implies a shadow state");
                        let sheet_span = match shadow {
                            CallableShadow::Callable(super::functions::CallableArity::Builtin(
                                callable,
                            )) => descriptor_sheet_span_policy(callable.canonical_name())
                                .unwrap_or(ARRAY_EXPRESSION_POLICY),
                            CallableShadow::Unshadowed
                            | CallableShadow::Callable(_)
                            | CallableShadow::Unknown
                            | CallableShadow::DefinitelyNonCallable
                            | CallableShadow::CyclicNonCallable => ARRAY_EXPRESSION_POLICY,
                        };
                        let argument_policy = policy.with_sheet_span(sheet_span);
                        for arg in args {
                            inspect_expr(
                                engine,
                                sheet,
                                arg,
                                argument_policy,
                                names,
                                local_scope,
                                issues,
                            );
                        }
                    }
                    return;
                }
                if !is_supported_function(name) {
                    issues.push(CalculationIssue::new(
                        CalculationIssueCode::UnsupportedFunction,
                        Some(name.to_ascii_uppercase()),
                    ));
                }
                if is_supported_function(name)
                    && !function_arguments_are_reachable(
                        name,
                        args,
                        engine.calculation_limits().max_let_bindings(),
                    )
                {
                    return;
                }
                if dynamic_function(name) == Some(DynamicFunction::Let) {
                    inspect_let(engine, sheet, args, policy, names, local_scope, issues);
                    return;
                }
                if dynamic_function(name) == Some(DynamicFunction::Lambda)
                    && let Some(lambda) = definition(expr)
                {
                    let previous_len = local_scope.len();
                    for parameter in lambda.parameters() {
                        local_scope.push_parameter(parameter.clone());
                    }
                    inspect_expr(
                        engine,
                        sheet,
                        lambda.body(),
                        policy,
                        names,
                        local_scope,
                        issues,
                    );
                    local_scope.truncate(previous_len);
                    return;
                }
                if dynamic_function(name) == Some(DynamicFunction::Lambda) {
                    return;
                }
                let argument_policy = descriptor_sheet_span_policy(&normalized)
                    .unwrap_or(SheetSpanPolicy::Unsupported);
                let suppresses_missing_names = matches!(
                    function_dependency_kind(&normalized),
                    Some(DependencyKind::ReferenceMetadataOnly(
                        ReferenceMetadataKind::Predicate
                    ))
                );
                let argument_policy = CapabilityInspectionPolicy::new(
                    argument_policy,
                    policy.suppress_missing_names || suppresses_missing_names,
                );
                if dynamic_function(name) == Some(DynamicFunction::Map)
                    && let Some((lambda_expr, array_exprs)) = args.split_last()
                    && let Some(lambda) = definition(lambda_expr)
                {
                    for arg in array_exprs {
                        inspect_expr(
                            engine,
                            sheet,
                            arg,
                            argument_policy,
                            names,
                            local_scope,
                            issues,
                        );
                    }
                    let previous_len = local_scope.len();
                    for parameter in lambda.parameters() {
                        local_scope.push_parameter(parameter.clone());
                    }
                    inspect_expr(
                        engine,
                        sheet,
                        lambda.body(),
                        argument_policy,
                        names,
                        local_scope,
                        issues,
                    );
                    local_scope.truncate(previous_len);
                    return;
                }
                for (index, arg) in args.iter().enumerate() {
                    let argument_policy =
                        if function_argument_is_callable(&normalized, index, args.len())
                            && callable_argument_names_known_function(arg)
                        {
                            CapabilityInspectionPolicy::new(argument_policy.sheet_span, true)
                        } else {
                            argument_policy
                        };
                    inspect_expr(
                        engine,
                        sheet,
                        arg,
                        argument_policy,
                        names,
                        local_scope,
                        issues,
                    );
                }
            }
            Expr::Invoke { callee, args } => {
                let cyclic_callee = typed_invocation_shadow(engine, sheet, callee, local_scope)
                    .is_some_and(|(_, shadow)| shadow == CallableShadow::CyclicNonCallable);
                if !cyclic_callee {
                    inspect_expr(engine, sheet, callee, policy, names, local_scope, issues);
                }
                if !typed_invocation_arguments_are_reachable(
                    engine,
                    sheet,
                    callee,
                    args,
                    local_scope,
                ) {
                    return;
                }
                let argument_policy = typed_invocation_shadow(engine, sheet, callee, local_scope)
                    .and_then(|(callable, shadow)| match shadow {
                        CallableShadow::Unshadowed => Some(callable),
                        CallableShadow::Callable(super::functions::CallableArity::Builtin(
                            callable,
                        )) => Some(callable),
                        CallableShadow::Callable(_)
                        | CallableShadow::Unknown
                        | CallableShadow::DefinitelyNonCallable
                        | CallableShadow::CyclicNonCallable => None,
                    })
                    .and_then(|callable| descriptor_sheet_span_policy(callable.canonical_name()))
                    .unwrap_or(ARRAY_EXPRESSION_POLICY);
                let argument_policy = policy.with_sheet_span(argument_policy);
                for arg in args {
                    inspect_expr(
                        engine,
                        sheet,
                        arg,
                        argument_policy,
                        names,
                        local_scope,
                        issues,
                    );
                }
            }
            Expr::Name(name) => {
                if let Some(binding) = local_scope.position(name) {
                    inspect_binding(engine, sheet, binding, policy, names, local_scope, issues);
                    return;
                }
                match engine.resolve_name_expr_with_id_for_scope(
                    sheet.sheet,
                    sheet.defined_name_scope,
                    name,
                ) {
                    Some((id, named)) => {
                        if names.insert((id.clone(), policy)) {
                            let mut defined_scope = CapabilityScope::default();
                            inspect_expr(
                                engine,
                                sheet.for_definition(id.scope()),
                                named,
                                policy,
                                names,
                                &mut defined_scope,
                                issues,
                            );
                        }
                    }
                    None if policy.suppress_missing_names => {}
                    None => issues.push(CalculationIssue::new(
                        CalculationIssueCode::UnsupportedName,
                        Some(name.clone()),
                    )),
                }
            }
            Expr::BuiltinCallable(callable) => {
                let name = callable.canonical_name();
                if let Some(binding) = local_scope.position(name) {
                    inspect_binding(engine, sheet, binding, policy, names, local_scope, issues);
                    return;
                }
                if let Some((id, named)) = engine.resolve_name_expr_with_id_for_scope(
                    sheet.sheet,
                    sheet.defined_name_scope,
                    name,
                ) && names.insert((id.clone(), policy))
                {
                    let mut defined_scope = CapabilityScope::default();
                    inspect_expr(
                        engine,
                        sheet.for_definition(id.scope()),
                        named,
                        policy,
                        names,
                        &mut defined_scope,
                        issues,
                    );
                }
            }
            Expr::Array(rows) => {
                for row in rows {
                    for element in row {
                        inspect_expr(
                            engine,
                            sheet,
                            element,
                            policy.with_sheet_span(ARRAY_EXPRESSION_POLICY),
                            names,
                            local_scope,
                            issues,
                        );
                    }
                }
            }
            Expr::SpillRef(inner) => {
                inspect_expr(
                    engine,
                    sheet,
                    inner,
                    policy.with_sheet_span(ARRAY_EXPRESSION_POLICY),
                    names,
                    local_scope,
                    issues,
                );
            }
            Expr::ImplicitIntersection(inner) | Expr::Unary { operand: inner, .. } => {
                inspect_expr(
                    engine,
                    sheet,
                    inner,
                    policy.with_sheet_span(ARRAY_EXPRESSION_POLICY),
                    names,
                    local_scope,
                    issues,
                );
            }
            Expr::Paren(inner) => {
                inspect_expr(engine, sheet, inner, policy, names, local_scope, issues);
            }
            Expr::ReferenceUnion { left, right } | Expr::ReferenceIntersection { left, right } => {
                inspect_expr(engine, sheet, left, policy, names, local_scope, issues);
                inspect_expr(engine, sheet, right, policy, names, local_scope, issues);
            }
            Expr::Binary { left, right, .. } => {
                inspect_expr(
                    engine,
                    sheet,
                    left,
                    policy.with_sheet_span(ARRAY_EXPRESSION_POLICY),
                    names,
                    local_scope,
                    issues,
                );
                inspect_expr(
                    engine,
                    sheet,
                    right,
                    policy.with_sheet_span(ARRAY_EXPRESSION_POLICY),
                    names,
                    local_scope,
                    issues,
                );
            }
            Expr::Range { start, end } => {
                inspect_expr(
                    engine,
                    sheet,
                    start,
                    policy.with_sheet_span(ARRAY_EXPRESSION_POLICY),
                    names,
                    local_scope,
                    issues,
                );
                inspect_expr(
                    engine,
                    sheet,
                    end,
                    policy.with_sheet_span(ARRAY_EXPRESSION_POLICY),
                    names,
                    local_scope,
                    issues,
                );
            }
            Expr::Ref(reference) => {
                // One reference carries one diagnosis, and the workbook prefix is the outer one: a
                // reader told to remove a 3-D range from a formula that has none is routed to the
                // wrong remedy. Evaluation resolves the prefix in the same order.
                if let Some(detail) = reference
                    .sheet
                    .as_ref()
                    .and_then(SheetPrefix::external_workbook_detail)
                {
                    issues.push(CalculationIssue::new(
                        CalculationIssueCode::UnsupportedExpression,
                        Some(detail),
                    ));
                } else if let Some(detail) = reference
                    .sheet
                    .as_ref()
                    .and_then(SheetPrefix::sheet_range_detail)
                    .filter(|_| matches!(policy.sheet_span, SheetSpanPolicy::Unsupported))
                {
                    issues.push(CalculationIssue::new(
                        CalculationIssueCode::UnsupportedSheetRange,
                        Some(detail),
                    ));
                }
            }
            Expr::StructuredRef(_) => {}
            Expr::ExternalReference(reference) => {
                let mut detail = reference.workbook.to_string();
                if let Some(sheet) = &reference.sheet {
                    detail.push_str(sheet);
                    if let Some(sheet_end) = &reference.sheet_end {
                        detail.push(':');
                        detail.push_str(sheet_end);
                    }
                }
                issues.push(CalculationIssue::new(
                    CalculationIssueCode::UnsupportedExpression,
                    Some(detail),
                ));
            }
            Expr::QualifiedName {
                sheet: prefix,
                name,
            } => match engine.resolve_qualified_name_expr(prefix, name) {
                Some((id, named)) => {
                    if names.insert((id.clone(), policy)) {
                        inspect_expr(
                            engine,
                            sheet.for_definition(id.scope()),
                            named,
                            policy,
                            names,
                            &mut CapabilityScope::default(),
                            issues,
                        );
                    }
                }
                None if policy.suppress_missing_names => {}
                None => issues.push(CalculationIssue::new(
                    CalculationIssueCode::UnsupportedName,
                    Some(name.to_string()),
                )),
            },
            Expr::Number(_)
            | Expr::Text(_)
            | Expr::Logical(_)
            | Expr::ErrorLit(_)
            | Expr::Missing => {}
        }
    })
}

/// Inspects the value of the binding at `index` in `local_scope` under the `policy` of a name
/// using it, whose context decides the sheet-range diagnosis. The value is inspected in the scope
/// before the binding, where LET's lexical scope resolves the names in it, and once per binding
/// and policy, since another use under the same policy finds the same issues.
fn inspect_binding(
    engine: &Engine<'_>,
    sheet: NameScanContext,
    index: usize,
    policy: CapabilityInspectionPolicy,
    names: &mut HashSet<(DefinedLambdaId, CapabilityInspectionPolicy)>,
    local_scope: &mut CapabilityScope,
    issues: &mut Vec<CalculationIssue>,
) {
    let binding = &local_scope.entries[index];
    if binding.expression.is_none() || !local_scope.inspected.insert((binding.id, policy)) {
        return;
    }
    let after = local_scope.entries.split_off(index);
    if let Some(value) = &after[0].expression {
        inspect_expr(engine, sheet, value, policy, names, local_scope, issues);
    }
    local_scope.entries.extend(after);
}

fn callable_argument_names_known_function(expr: &Expr) -> bool {
    match expr {
        Expr::Name(name) => is_supported_function(name),
        Expr::Paren(inner) => callable_argument_names_known_function(inner),
        _ => false,
    }
}

fn inspect_let(
    engine: &Engine<'_>,
    sheet: NameScanContext,
    args: &[Expr],
    result_policy: CapabilityInspectionPolicy,
    names: &mut HashSet<(DefinedLambdaId, CapabilityInspectionPolicy)>,
    local_scope: &mut CapabilityScope,
    issues: &mut Vec<CalculationIssue>,
) {
    let previous_len = local_scope.len();
    let Some((final_expr, pairs)) = args.split_last() else {
        return;
    };
    for pair in pairs.chunks_exact(2) {
        inspect_expr(
            engine,
            sheet,
            &pair[1],
            result_policy.with_sheet_span(SheetSpanPolicy::CollectAcrossSheets),
            names,
            local_scope,
            issues,
        );
        if let Expr::Name(name) = &pair[0] {
            local_scope.push_expression(engine, sheet, name, &pair[1]);
        }
    }
    inspect_expr(
        engine,
        sheet,
        final_expr,
        result_policy,
        names,
        local_scope,
        issues,
    );
    local_scope.truncate(previous_len);
}

pub(super) fn target_result(
    workbook: &WorkbookSnapshot,
    engine: &Engine<'_>,
    internal_id: super::runtime::CellId,
) -> CalculationCellResult {
    if let Some(result) = engine.retained_result(internal_id) {
        return result.clone();
    }
    let sheet_index = internal_id.0;
    if let Some(cell) = crate::CellAddress::from_indices(internal_id.1, internal_id.2)
        .ok()
        .and_then(|address| workbook.sheets()[sheet_index].cell(address))
        && let Some(issue) = formula_issues(engine, sheet_index, cell).into_iter().next()
    {
        return CalculationCellResult::Unavailable(issue);
    }
    if engine.cycle_cells.contains(&internal_id) {
        return CalculationCellResult::Unavailable(CalculationIssue::new(
            CalculationIssueCode::CircularReference,
            None,
        ));
    }
    if engine.blocked_cells.contains(&internal_id) {
        return CalculationCellResult::Unavailable(CalculationIssue::new(
            CalculationIssueCode::BlockedByUpstream,
            None,
        ));
    }
    let direct_unavailable = BTreeSet::new();
    match engine.cell_value(internal_id) {
        Value::Error(ErrorKind::ResourceLimit(limit)) => {
            CalculationCellResult::Unavailable(CalculationIssue::resource_limit(limit))
        }
        Value::Error(ErrorKind::Unsupported) => {
            let missing_volatile_input = engine
                .parsed_expr(internal_id)
                .is_some_and(|expr| misses_volatile_input(engine, sheet_index, expr));
            let code = if missing_volatile_input {
                CalculationIssueCode::VolatileInputMissing
            } else if engine.has_unavailable_dependency(internal_id, &direct_unavailable) {
                CalculationIssueCode::BlockedByUpstream
            } else {
                CalculationIssueCode::UnsupportedExpression
            };
            CalculationCellResult::Unavailable(CalculationIssue::new(code, None))
        }
        value => CalculationCellResult::Value(cell_from_value(value)),
    }
}
