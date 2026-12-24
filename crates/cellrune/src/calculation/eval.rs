use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::ast::Expr;
use super::convert::{error_from_cell, value_from_cell};
use super::external_books::parse_workbook_formula;
use super::functions::descriptor::Volatility;
use super::functions::{LookupIndexCache, RegexCache};
use super::graph::{DependencyGraph, DependencyNode, Schedule};
use super::limits::CalculationLimitKind;
use super::parser::ParseError;
use super::pipeline::VolatileInputs;
use super::prepared_arguments::ArgumentOwner;
use super::random::{RandomDraws, RandomPath};
use super::runtime::{CellId, Rect};
use super::scope::{ScopeEntry, ScopeValue, scope_value};
use super::syntax::ParsedFormula;
use super::value::{ErrorKind, Value, ValueRef, text_length};
use super::{
    CalculationCellId, CalculationCellResult, CalculationIssueCode, CalculationLimits,
    CalculationOptions, CalculationSnapshot,
};
use crate::{CellContent, CellValue, DefinedNameScope, FiniteNumber, WorkbookSnapshot};

mod dependency;
mod dependency_areas;
mod expression;
mod formula_columns;
mod impact_update;
mod materialization;
mod name_graph;
mod orchestration;
mod pass_dependencies;
mod recompile;
mod reference;
mod sheet_remap;
pub(in crate::calculation) mod static_impact;
mod targeted;

pub(super) use dependency::DependencyTarget;
use dependency::{TableTopologyRevision, table_dependency_by_id_cancellable};
use dependency_areas::AreaNodes;
use formula_columns::FormulaColumns;
use materialization::{ArrayOwners, ArrayRegion};
pub(super) use recompile::RecompiledWorkbook;
use reference::StoredCell;
use reference::{ColumnExtents, cell_at};
pub(in crate::calculation) use reference::{RectCells, Selection};

pub(super) fn clone_set_cancellable<T>(
    source: &BTreeSet<T>,
    cancelled: &impl Fn() -> bool,
) -> Result<BTreeSet<T>, ()>
where
    T: Clone + Ord,
{
    let mut cloned = BTreeSet::new();
    for value in source {
        if cancelled() {
            return Err(());
        }
        cloned.insert(value.clone());
    }
    Ok(cloned)
}

fn collect_workbook_layout<'workbook>(
    workbook: &'workbook WorkbookSnapshot,
    cancelled: &impl Fn() -> bool,
) -> Result<(Vec<ArrayRegion>, Vec<ColumnExtents<'workbook>>), ()> {
    let mut array_regions = Vec::new();
    let mut column_extents = Vec::with_capacity(workbook.sheets().len());
    for (sheet_index, sheet) in workbook.sheets().iter().enumerate() {
        if cancelled() {
            return Err(());
        }
        for (address, range) in sheet.array_formula_ranges() {
            if cancelled() {
                return Err(());
            }
            array_regions.push(ArrayRegion {
                anchor: (sheet_index, address.row().get(), address.column().get()),
                rect: Rect {
                    sheet: sheet_index,
                    row_start: range.start().row().get(),
                    col_start: range.start().column().get(),
                    row_end: range.end().row().get(),
                    col_end: range.end().column().get(),
                    whole_rows: false,
                },
                provisional: false,
            });
        }
        column_extents.push(ColumnExtents::from_sheet(sheet));
    }
    Ok((array_regions, column_extents))
}

fn collect_column_extents<'workbook>(
    workbook: &'workbook WorkbookSnapshot,
    cancelled: &impl Fn() -> bool,
) -> Result<Vec<ColumnExtents<'workbook>>, ()> {
    let mut extents = Vec::with_capacity(workbook.sheets().len());
    for sheet in workbook.sheets() {
        if cancelled() {
            return Err(());
        }
        extents.push(ColumnExtents::from_sheet(sheet));
    }
    Ok(extents)
}

#[derive(Debug, Clone)]
pub(super) struct CompiledWorkbook {
    asts: Arc<BTreeMap<CellId, Arc<ParsedFormula>>>,
    defined_name_asts: Arc<Vec<Option<ParsedFormula>>>,
    dependencies: Arc<DependencyGraph>,
    /// The areas `dependencies` holds, by the ranges and blocks they cover.
    dependency_areas: Arc<AreaNodes>,
    /// Every formula's dependency targets, with the values of the calculation that compiled them.
    dependency_targets: Arc<BTreeMap<CellId, Vec<DependencyTarget>>>,
    static_array_regions: Arc<Vec<ArrayRegion>>,
    table_topologies: BTreeMap<crate::TableId, TableTopologyRevision>,
    parse_failures: Arc<BTreeMap<CellId, ParseError>>,
    name_cycle_cells: Arc<BTreeSet<CellId>>,
    name_limit_cells: Arc<BTreeSet<CellId>>,
    dependency_limit_cells: Arc<BTreeSet<CellId>>,
    cycle_cells: Arc<BTreeSet<CellId>>,
    blocked_cells: Arc<BTreeSet<CellId>>,
    impact_index: DependencyImpactIndex,
    schedule: Schedule,
    topological_rank: BTreeMap<CellId, usize>,
    limits: CalculationLimits,
    /// Whether a dynamic array formula declares no spill range.
    undeclared_dynamic_arrays: bool,
    /// Formulas whose references depend on values in a way incremental calculation cannot follow.
    unstable_formulas: Arc<BTreeSet<CellId>>,
    /// Whether the graph was collected with the values the dependency targets were, which a
    /// calculation that stops after a later pass than the last collection does not guarantee.
    graph_follows_values: bool,
    volatile_formulas: Arc<VolatileFormulas>,
}

/// Formula cells that call a function reading each volatile calculation input or number formats,
/// directly or through defined names and LAMBDA bodies.
#[derive(Debug, Clone, Default)]
pub(super) struct VolatileFormulas {
    today: Vec<CellId>,
    now: Vec<CellId>,
    random: Vec<CellId>,
    number_formats: Vec<CellId>,
    hidden_rows: Vec<CellId>,
}

impl VolatileFormulas {
    /// Drops `cells`, whose formulas changed or were removed.
    fn forget(&mut self, cells: &BTreeSet<CellId>) {
        for list in [
            &mut self.today,
            &mut self.now,
            &mut self.random,
            &mut self.number_formats,
            &mut self.hidden_rows,
        ] {
            list.retain(|cell| !cells.contains(cell));
        }
    }

    fn record(&mut self, cell: CellId, read: VolatileInputs) {
        for (volatility, cells) in [
            (Volatility::Today, &mut self.today),
            (Volatility::Now, &mut self.now),
            (Volatility::Random, &mut self.random),
        ] {
            if read.contains(volatility) {
                cells.push(cell);
            }
        }
        if read.reads_number_formats() {
            self.number_formats.push(cell);
        }
        if read.reads_hidden_rows() {
            self.hidden_rows.push(cell);
        }
    }

    fn reading(&self, volatility: Volatility) -> &[CellId] {
        match volatility {
            Volatility::Today => &self.today,
            Volatility::Now => &self.now,
            Volatility::Random => &self.random,
            Volatility::None => &[],
        }
    }
}

impl CompiledWorkbook {
    /// Returns this state with the defined names of `workbook`, whose formulas are otherwise
    /// those this state was compiled from.
    pub(in crate::calculation) fn with_defined_names(&self, workbook: &WorkbookSnapshot) -> Self {
        let defined_name_asts = workbook
            .defined_names()
            .iter()
            .map(|name| parse_workbook_formula(workbook, name.formula().as_str(), self.limits).ok())
            .collect();
        Self {
            defined_name_asts: Arc::new(defined_name_asts),
            ..self.clone()
        }
    }

    #[cfg(test)]
    pub(super) fn table_topology_matches(
        &self,
        workbook: &WorkbookSnapshot,
        cancelled: &impl Fn() -> bool,
    ) -> Result<bool, ()> {
        Ok(self
            .changed_table_topologies(workbook, cancelled)?
            .is_empty())
    }

    /// Returns the tables formulas read whose geometry in `workbook` differs from the compiled
    /// one.
    pub(super) fn changed_table_topologies(
        &self,
        workbook: &WorkbookSnapshot,
        cancelled: &impl Fn() -> bool,
    ) -> Result<BTreeSet<crate::TableId>, ()> {
        let mut changed = BTreeSet::new();
        for (table_id, topology) in &self.table_topologies {
            if cancelled() {
                return Err(());
            }
            if !table_dependency_by_id_cancellable(workbook, *table_id, cancelled)?
                .is_some_and(|current| current.topology() == *topology)
            {
                changed.insert(*table_id);
            }
        }
        Ok(changed)
    }

    /// Returns the formula cells whose formula reads one of `tables`, and with `names` those naming
    /// a table by one of its lookup keys or calling `INDIRECT`, whose text can name it.
    pub(super) fn table_readers(
        &self,
        tables: &BTreeSet<crate::TableId>,
        names: &BTreeSet<String>,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Vec<CellId>, ()> {
        let mut readers = Vec::new();
        for (cell, parsed) in self.asts.iter() {
            if cancelled() {
                return Err(());
            }
            let reads_table = self.dependency_targets.get(cell).is_some_and(|targets| {
                targets.iter().any(|target| {
                    matches!(target, dependency::DependencyTarget::TableIdentity(table)
                        if tables.contains(&table.table_id()))
                })
            });
            if reads_table
                || (!names.is_empty()
                    && super::formula_references::expression_references(parsed.root())
                        .reads_table_names(names))
            {
                readers.push(*cell);
            }
        }
        Ok(readers)
    }

    pub(super) const fn limits(&self) -> CalculationLimits {
        self.limits
    }

    pub(super) fn incremental_safe(&self) -> bool {
        !self.undeclared_dynamic_arrays && self.unstable_formulas.is_empty()
    }

    /// Whether an automatic recalculation can follow edits from this state without compiling the
    /// workbook again.
    ///
    /// Formulas whose references depend on values are evaluated again with every edit, and a
    /// pass in which one of them resolves to other targets than it was compiled with compiles
    /// the workbook instead. That needs a graph collected with the values of those targets. A
    /// formula in a cycle or behind one is not evaluated, so its targets are never checked, and
    /// the dependency limit may have left formulas out, so neither may be kept.
    pub(super) fn follows_edits(&self) -> bool {
        !self.undeclared_dynamic_arrays
            && (self.unstable_formulas.is_empty()
                || (self.graph_follows_values
                    && self.dependency_limit_cells.is_empty()
                    && self.unstable_formulas.iter().all(|cell| {
                        !self.cycle_cells.contains(cell) && !self.blocked_cells.contains(cell)
                    })))
    }

    pub(super) fn formula_count(&self) -> usize {
        self.asts.len() + self.parse_failures.len()
    }

    /// Returns the formula cells whose formula reads a sheet by one of the `sheets` lookup keys,
    /// or reads sheet names or the number of sheets, and with `three_d` every formula reading
    /// across sheets.
    pub(super) fn sheet_name_readers(
        &self,
        sheets: &BTreeSet<String>,
        three_d: bool,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Vec<CellId>, ()> {
        let mut readers = Vec::new();
        for (cell, parsed) in self.asts.iter() {
            if cancelled() {
                return Err(());
            }
            let references = super::formula_references::expression_references(parsed.root());
            if references.reads_sheet_names(sheets) || (three_d && references.three_d) {
                readers.push(*cell);
            }
        }
        Ok(readers)
    }

    pub(super) fn formula_cells(&self) -> impl Iterator<Item = CellId> + '_ {
        self.asts.keys().chain(self.parse_failures.keys()).copied()
    }

    pub(super) fn contains_formula(&self, cell: CellId) -> bool {
        self.asts.contains_key(&cell) || self.parse_failures.contains_key(&cell)
    }

    pub(super) fn direct_affected_formulas(
        &self,
        changed: CellId,
        charge: &mut impl FnMut() -> Result<(), ()>,
    ) -> Result<BTreeSet<CellId>, ()> {
        self.impact_index.formulas_for_cell(changed, charge)
    }

    /// Adds to `affected` every formula a change of the formulas in `changed` can reach.
    pub(super) fn close_over_dependents(
        &self,
        affected: &mut BTreeSet<CellId>,
        changed: impl IntoIterator<Item = CellId>,
        charge: &mut impl FnMut() -> Result<(), ()>,
    ) -> Result<(), ()> {
        self.impact_index
            .close_over_dependents(affected, changed, charge)
    }

    pub(super) fn schedule(&self) -> &Schedule {
        &self.schedule
    }

    pub(super) fn topological_rank(&self, cell: CellId) -> Option<usize> {
        self.topological_rank.get(&cell).copied()
    }

    /// Returns the formula cells whose own formula reads `volatility`.
    pub(super) fn volatile_formulas(&self, volatility: Volatility) -> &[CellId] {
        self.volatile_formulas.reading(volatility)
    }

    /// Returns the formula cells whose own formula reads number formats.
    pub(super) fn number_format_formulas(&self) -> &[CellId] {
        &self.volatile_formulas.number_formats
    }

    /// Returns the formula cells whose own formula skips hidden rows.
    pub(super) fn hidden_row_formulas(&self) -> &[CellId] {
        &self.volatile_formulas.hidden_rows
    }

    /// Returns what the formula at `cell` reads, with the values of the calculation that compiled
    /// it, or `None` when `cell` holds no parsed formula.
    pub(super) fn dependency_targets(&self, cell: CellId) -> Option<&[DependencyTarget]> {
        self.dependency_targets.get(&cell).map(Vec::as_slice)
    }

    /// Returns the formulas whose references depend on values, so their targets hold for the
    /// values of the calculation that compiled them.
    pub(super) fn value_dependent_formulas(&self) -> &BTreeSet<CellId> {
        &self.unstable_formulas
    }
}

#[derive(Debug, Clone)]
struct IndexedAreaDependency {
    rect: Rect,
    formula: CellId,
}

/// Branching factor of the retained-reference packed BVH.
const AREA_BRANCH_FACTOR: usize = 16;

/// Maximum number of unique rectangles retained in a single leaf. Every unique
/// rectangle is stored in exactly one leaf, so the index retains exactly A
/// payload references for A deduplicated rectangles.
const AREA_LEAF_CAPACITY: usize = 16;

/// Axis-aligned minimum bounding rectangle of a BVH subtree. A `whole_rows`
/// rectangle is fully encoded by its `row_start`/`row_end` bounds (the flag is
/// defined as `row_start == 1 && row_end == EXCEL_MAX_ROWS`), so no special
/// column handling is required for point containment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AreaMbr {
    row_min: u32,
    row_max: u32,
    col_min: u32,
    col_max: u32,
}

impl AreaMbr {
    fn from_rect(rect: &Rect) -> Self {
        Self {
            row_min: rect.row_start,
            row_max: rect.row_end,
            col_min: rect.col_start,
            col_max: rect.col_end,
        }
    }

    fn union(self, other: Self) -> Self {
        Self {
            row_min: self.row_min.min(other.row_min),
            row_max: self.row_max.max(other.row_max),
            col_min: self.col_min.min(other.col_min),
            col_max: self.col_max.max(other.col_max),
        }
    }

    fn contains(self, row: u32, column: u32) -> bool {
        self.row_min <= row
            && row <= self.row_max
            && self.col_min <= column
            && column <= self.col_max
    }
}

#[derive(Debug, Clone)]
enum AreaBvhKind {
    Internal { children: Vec<AreaBvhNode> },
    Leaf { areas: Vec<IndexedAreaDependency> },
}

#[derive(Debug, Clone)]
struct AreaBvhNode {
    mbr: AreaMbr,
    kind: AreaBvhKind,
}

/// Point-containment for the retained-reference area index. Matches the
/// original `AreaSpatialIndex::formulas_for_cell` semantics exactly: a rectangle
/// matches iff `col_start <= column <= col_end` and `row_start <= row <=
/// row_end`. `whole_rows` (`row_start == 1 && row_end == EXCEL_MAX_ROWS`) is
/// already reflected in the row bounds and never widens the column range.
fn area_rect_contains(rect: &Rect, row: u32, column: u32) -> bool {
    rect.col_start <= column
        && column <= rect.col_end
        && rect.row_start <= row
        && row <= rect.row_end
}

fn area_mbr_of(areas: &[IndexedAreaDependency]) -> AreaMbr {
    let mut areas = areas.iter();
    let first = areas.next().expect("area slice is non-empty");
    let mut mbr = AreaMbr::from_rect(&first.rect);
    for area in areas {
        mbr = mbr.union(AreaMbr::from_rect(&area.rect));
    }
    mbr
}

fn canonical_area_key(area: &IndexedAreaDependency) -> [u8; 41] {
    let mut key = [0_u8; 41];
    key[0..8].copy_from_slice(&(area.rect.sheet as u64).to_be_bytes());
    key[8..12].copy_from_slice(&area.rect.row_start.to_be_bytes());
    key[12..16].copy_from_slice(&area.rect.row_end.to_be_bytes());
    key[16..20].copy_from_slice(&area.rect.col_start.to_be_bytes());
    key[20..24].copy_from_slice(&area.rect.col_end.to_be_bytes());
    key[24] = u8::from(area.rect.whole_rows);
    key[25..33].copy_from_slice(&(area.formula.0 as u64).to_be_bytes());
    key[33..37].copy_from_slice(&area.formula.1.to_be_bytes());
    key[37..41].copy_from_slice(&area.formula.2.to_be_bytes());
    key
}

fn spatial_area_key(area: &IndexedAreaDependency) -> u64 {
    let row = (u64::from(area.rect.row_start) + u64::from(area.rect.row_end)) / 2;
    let column = (u64::from(area.rect.col_start) + u64::from(area.rect.col_end)) / 2;
    interleave_u32(row as u32, column as u32)
}

fn interleave_u32(left: u32, right: u32) -> u64 {
    fn spread(value: u32) -> u64 {
        let mut value = u64::from(value);
        value = (value | value << 16) & 0x0000_FFFF_0000_FFFF;
        value = (value | value << 8) & 0x00FF_00FF_00FF_00FF;
        value = (value | value << 4) & 0x0F0F_0F0F_0F0F_0F0F;
        value = (value | value << 2) & 0x3333_3333_3333_3333;
        value = (value | value << 1) & 0x5555_5555_5555_5555;
        value
    }
    (spread(left) << 1) | spread(right)
}

/// Sorts `values` stably by `key`, a byte at a time from the last: each pass counts the values of
/// each byte and places them in one output buffer, and a byte all values share is passed over.
fn radix_sort_by_bytes<const N: usize>(
    values: &mut Vec<IndexedAreaDependency>,
    key: impl Fn(&IndexedAreaDependency) -> [u8; N],
    cancelled: &impl Fn() -> bool,
) -> Result<(), ()> {
    let Some(first) = values.first() else {
        return Ok(());
    };
    let mut sorted = vec![first.clone(); values.len()];
    for byte_index in (0..N).rev() {
        if cancelled() {
            return Err(());
        }
        let mut offsets = [0_usize; 256];
        for (index, value) in values.iter().enumerate() {
            if index % 256 == 0 && cancelled() {
                return Err(());
            }
            offsets[usize::from(key(value)[byte_index])] += 1;
        }
        if offsets.contains(&values.len()) {
            continue;
        }
        let mut start = 0;
        for offset in &mut offsets {
            let count = *offset;
            *offset = start;
            start += count;
        }
        for (index, value) in values.iter().enumerate() {
            if index % 256 == 0 && cancelled() {
                return Err(());
            }
            let slot = &mut offsets[usize::from(key(value)[byte_index])];
            sorted[*slot] = value.clone();
            *slot += 1;
        }
        std::mem::swap(values, &mut sorted);
    }
    Ok(())
}

fn radix_sort_areas(
    areas: &mut Vec<IndexedAreaDependency>,
    cancelled: &impl Fn() -> bool,
) -> Result<(), ()> {
    radix_sort_by_bytes(areas, canonical_area_key, cancelled)?;
    let mut deduplicated = Vec::with_capacity(areas.len());
    for (index, area) in areas.drain(..).enumerate() {
        if index % 256 == 0 && cancelled() {
            return Err(());
        }
        let duplicate = deduplicated
            .last()
            .is_some_and(|previous: &IndexedAreaDependency| {
                previous.rect == area.rect && previous.formula == area.formula
            });
        if !duplicate {
            deduplicated.push(area);
        }
    }
    *areas = deduplicated;
    radix_sort_by_bytes(
        areas,
        |area| spatial_area_key(area).to_be_bytes(),
        cancelled,
    )
}

#[derive(Debug, Clone, Default)]
struct AreaSpatialIndex {
    root: Option<AreaBvhNode>,
}

impl AreaSpatialIndex {
    /// Builds the BVH for one sheet's deduplicated rectangle list.
    fn build(
        mut areas: Vec<IndexedAreaDependency>,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Self, ()> {
        if cancelled() {
            return Err(());
        }
        radix_sort_areas(&mut areas, cancelled)?;
        let mut level = Vec::with_capacity(areas.len().div_ceil(AREA_LEAF_CAPACITY));
        let mut area_iter = areas.into_iter();
        loop {
            if cancelled() {
                return Err(());
            }
            let leaf_areas = area_iter
                .by_ref()
                .take(AREA_LEAF_CAPACITY)
                .collect::<Vec<_>>();
            if leaf_areas.is_empty() {
                break;
            }
            level.push(AreaBvhNode {
                mbr: area_mbr_of(&leaf_areas),
                kind: AreaBvhKind::Leaf { areas: leaf_areas },
            });
        }
        while level.len() > 1 {
            let mut parents = Vec::with_capacity(level.len().div_ceil(AREA_BRANCH_FACTOR));
            let mut children = level.into_iter();
            loop {
                if cancelled() {
                    return Err(());
                }
                let child_group = children
                    .by_ref()
                    .take(AREA_BRANCH_FACTOR)
                    .collect::<Vec<_>>();
                if child_group.is_empty() {
                    break;
                }
                let mut mbr = child_group[0].mbr;
                for child in &child_group[1..] {
                    mbr = mbr.union(child.mbr);
                }
                parents.push(AreaBvhNode {
                    mbr,
                    kind: AreaBvhKind::Internal {
                        children: child_group,
                    },
                });
            }
            level = parents;
        }
        let root = level.pop();
        Ok(Self { root })
    }

    fn formulas_for_cell(
        &self,
        row: u32,
        column: u32,
        output: &mut BTreeSet<CellId>,
        charge: &mut impl FnMut() -> Result<(), ()>,
    ) -> Result<(), ()> {
        if let Some(root) = &self.root {
            root.formulas_for_cell(row, column, output, charge)?;
        }
        Ok(())
    }
}

impl AreaBvhNode {
    fn formulas_for_cell(
        &self,
        row: u32,
        column: u32,
        output: &mut BTreeSet<CellId>,
        charge: &mut impl FnMut() -> Result<(), ()>,
    ) -> Result<(), ()> {
        charge()?;
        if !self.mbr.contains(row, column) {
            return Ok(());
        }
        match &self.kind {
            AreaBvhKind::Leaf { areas } => {
                for area in areas {
                    charge()?;
                    if area_rect_contains(&area.rect, row, column) {
                        output.insert(area.formula);
                    }
                }
            }
            AreaBvhKind::Internal { children } => {
                for child in children {
                    child.formulas_for_cell(row, column, output, charge)?;
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default)]
struct DependencyImpactIndex {
    exact: BTreeMap<CellId, Vec<CellId>>,
    areas_by_sheet: BTreeMap<usize, AreaSpatialIndex>,
    /// The impact areas alone, which calculation order leaves out of `reverse_dependents`.
    impact_areas_by_sheet: BTreeMap<usize, AreaSpatialIndex>,
    /// The formulas and dependency areas waiting for each formula cell.
    reverse_dependents: BTreeMap<CellId, Vec<DependencyNode>>,
    /// The formulas and dependency areas waiting for each dependency area, by area.
    area_dependents: Vec<Vec<DependencyNode>>,
}

impl DependencyImpactIndex {
    fn build(
        targets: &BTreeMap<CellId, Vec<DependencyTarget>>,
        dependencies: &DependencyGraph,
        array_regions: &[ArrayRegion],
        cancelled: &impl Fn() -> bool,
    ) -> Result<Self, ()> {
        let mut index = Self::default();
        let mut area_lists = BTreeMap::<usize, Vec<IndexedAreaDependency>>::new();
        let mut impact_area_lists = BTreeMap::<usize, Vec<IndexedAreaDependency>>::new();
        for (formula, formula_targets) in targets {
            if cancelled() {
                return Err(());
            }
            for target in formula_targets {
                if cancelled() {
                    return Err(());
                }
                match target {
                    DependencyTarget::Cell(cell)
                    | DependencyTarget::SpillAnchor(cell)
                    | DependencyTarget::FormulaContent(cell) => {
                        index.exact.entry(*cell).or_default().push(*formula);
                    }
                    DependencyTarget::Area(span) => {
                        for rect in span.rects() {
                            area_lists
                                .entry(rect.sheet)
                                .or_default()
                                .push(IndexedAreaDependency {
                                    rect,
                                    formula: *formula,
                                });
                        }
                    }
                    DependencyTarget::ImpactArea(span) => {
                        for rect in span.rects() {
                            let dependency = IndexedAreaDependency {
                                rect,
                                formula: *formula,
                            };
                            area_lists
                                .entry(rect.sheet)
                                .or_default()
                                .push(dependency.clone());
                            impact_area_lists
                                .entry(rect.sheet)
                                .or_default()
                                .push(dependency);
                        }
                    }
                    DependencyTarget::TableIdentity(_) => {}
                }
            }
        }
        for region in array_regions {
            if cancelled() {
                return Err(());
            }
            area_lists
                .entry(region.rect.sheet)
                .or_default()
                .push(IndexedAreaDependency {
                    rect: region.rect,
                    formula: region.anchor,
                });
        }
        index.area_dependents = vec![Vec::new(); dependencies.area_count()];
        let waiting = dependencies
            .formulas()
            .map(|(formula, nodes)| (DependencyNode::Cell(formula), nodes))
            .chain(
                dependencies
                    .areas()
                    .map(|(area, members)| (DependencyNode::Area(area), members)),
            );
        for (dependent, nodes) in waiting {
            if cancelled() {
                return Err(());
            }
            for node in nodes {
                match node {
                    DependencyNode::Cell(cell) => index
                        .reverse_dependents
                        .entry(*cell)
                        .or_default()
                        .push(dependent),
                    DependencyNode::Area(area) => {
                        index.area_dependents[*area as usize].push(dependent);
                    }
                }
            }
        }
        for formulas in index.exact.values_mut() {
            dedup_sorted_cancellable(formulas, cancelled)?;
        }
        for (sheet, areas) in area_lists {
            index
                .areas_by_sheet
                .insert(sheet, AreaSpatialIndex::build(areas, cancelled)?);
        }
        for (sheet, areas) in impact_area_lists {
            index
                .impact_areas_by_sheet
                .insert(sheet, AreaSpatialIndex::build(areas, cancelled)?);
        }
        for formulas in index.reverse_dependents.values_mut() {
            dedup_sorted_cancellable(formulas, cancelled)?;
        }
        Ok(index)
    }

    fn formulas_for_cell(
        &self,
        cell: CellId,
        charge: &mut impl FnMut() -> Result<(), ()>,
    ) -> Result<BTreeSet<CellId>, ()> {
        let mut formulas = BTreeSet::new();
        if let Some(exact) = self.exact.get(&cell) {
            for formula in exact {
                charge()?;
                formulas.insert(*formula);
            }
        }
        if let Some(areas) = self.areas_by_sheet.get(&cell.0) {
            areas.formulas_for_cell(cell.1, cell.2, &mut formulas, charge)?;
        }
        Ok(formulas)
    }

    /// Adds to `affected` every formula whose result can change when a formula in `changed`
    /// changes, and repeats for each formula added: the formulas calculated after it, and those
    /// whose impact area reaches it.
    fn close_over_dependents(
        &self,
        affected: &mut BTreeSet<CellId>,
        changed: impl IntoIterator<Item = CellId>,
        charge: &mut impl FnMut() -> Result<(), ()>,
    ) -> Result<(), ()> {
        let mut visited_areas = vec![false; self.area_dependents.len()];
        let mut pending = changed
            .into_iter()
            .map(DependencyNode::Cell)
            .collect::<Vec<_>>();
        while let Some(node) = pending.pop() {
            let dependents = match node {
                DependencyNode::Cell(cell) => {
                    if let Some(areas) = self.impact_areas_by_sheet.get(&cell.0) {
                        let mut reached = BTreeSet::new();
                        areas.formulas_for_cell(cell.1, cell.2, &mut reached, charge)?;
                        for formula in reached {
                            if affected.insert(formula) {
                                pending.push(DependencyNode::Cell(formula));
                            }
                        }
                    }
                    self.reverse_dependents
                        .get(&cell)
                        .map_or(&[][..], Vec::as_slice)
                }
                DependencyNode::Area(area) => &self.area_dependents[area as usize],
            };
            for dependent in dependents {
                charge()?;
                let unvisited = match dependent {
                    DependencyNode::Cell(formula) => affected.insert(*formula),
                    DependencyNode::Area(area) => {
                        !std::mem::replace(&mut visited_areas[*area as usize], true)
                    }
                };
                if unvisited {
                    pending.push(*dependent);
                }
            }
        }
        Ok(())
    }
}

fn dedup_sorted_cancellable<T: PartialEq>(
    values: &mut Vec<T>,
    cancelled: &impl Fn() -> bool,
) -> Result<(), ()> {
    let mut deduplicated = Vec::with_capacity(values.len());
    for (index, value) in values.drain(..).enumerate() {
        if index % 256 == 0 && cancelled() {
            return Err(());
        }
        if deduplicated.last() != Some(&value) {
            deduplicated.push(value);
        }
    }
    *values = deduplicated;
    Ok(())
}

#[derive(Debug, Default)]
pub(super) struct EvaluationBudget {
    /// The defined names being expanded, each inside the one before it.
    name_depth: Cell<u64>,
    /// Whether an expansion went past the limit, which ends every later one.
    name_depth_exceeded: Cell<bool>,
    lambda_depth: Cell<u64>,
    lambda_invocations: Cell<u64>,
    function_iterations: Cell<u64>,
    reference_cells: Cell<u64>,
}

impl EvaluationBudget {
    const fn function_iterations(&self) -> u64 {
        self.function_iterations.get()
    }

    const fn reference_cells(&self) -> u64 {
        self.reference_cells.get()
    }

    /// Enters the expansion of a defined name. A name reaching itself through a function that
    /// reads names or references when it runs, such as `OFFSET`, `INDIRECT`, or `INDEX`, escapes
    /// the static name graph and would expand without end; the expansions bound it as a name
    /// chain is bounded. Once one goes past the limit, every later one ends too: a function that
    /// evaluates its argument more than once would otherwise expand the name again at every
    /// level on the way back, doubling the work per level.
    fn enter_defined_name(
        &self,
        limits: CalculationLimits,
    ) -> Result<ActiveDefinedName<'_>, ErrorKind> {
        let exceeded = ErrorKind::ResourceLimit(CalculationLimitKind::FormulaNestingDepth);
        if self.name_depth_exceeded.get() {
            return Err(exceeded);
        }
        let depth = self.name_depth.get() + 1;
        if depth > limits.max_formula_nesting_depth() {
            self.name_depth_exceeded.set(true);
            return Err(exceeded);
        }
        self.name_depth.set(depth);
        Ok(ActiveDefinedName { budget: self })
    }

    fn enter_lambda(&self, limits: CalculationLimits) -> Result<ActiveLambda<'_>, ErrorKind> {
        let depth = self
            .lambda_depth
            .get()
            .checked_add(1)
            .ok_or(ErrorKind::ResourceLimit(CalculationLimitKind::LambdaDepth))?;
        if depth > limits.max_lambda_depth() {
            return Err(ErrorKind::ResourceLimit(CalculationLimitKind::LambdaDepth));
        }
        let invocations =
            self.lambda_invocations
                .get()
                .checked_add(1)
                .ok_or(ErrorKind::ResourceLimit(
                    CalculationLimitKind::LambdaInvocations,
                ))?;
        if invocations > limits.max_lambda_invocations() {
            return Err(ErrorKind::ResourceLimit(
                CalculationLimitKind::LambdaInvocations,
            ));
        }
        self.lambda_depth.set(depth);
        self.lambda_invocations.set(invocations);
        Ok(ActiveLambda { budget: self })
    }

    fn charge_function_iterations(
        &self,
        limits: CalculationLimits,
        iterations: u64,
    ) -> Result<(), ErrorKind> {
        let total = self
            .function_iterations
            .get()
            .checked_add(iterations)
            .ok_or(ErrorKind::ResourceLimit(
                CalculationLimitKind::FunctionIterations,
            ))?;
        if total > limits.max_function_iterations() {
            return Err(ErrorKind::ResourceLimit(
                CalculationLimitKind::FunctionIterations,
            ));
        }
        self.function_iterations.set(total);
        Ok(())
    }

    fn charge_reference_cells(
        &self,
        limits: CalculationLimits,
        cells: u64,
    ) -> Result<(), ErrorKind> {
        let total = self
            .reference_cells
            .get()
            .checked_add(cells)
            .ok_or(ErrorKind::ResourceLimit(CalculationLimitKind::ArrayCells))?;
        if total > limits.max_array_cells() {
            return Err(ErrorKind::ResourceLimit(CalculationLimitKind::ArrayCells));
        }
        self.reference_cells.set(total);
        Ok(())
    }
}

#[derive(Debug)]
pub(super) struct ActiveDefinedName<'budget> {
    budget: &'budget EvaluationBudget,
}

impl Drop for ActiveDefinedName<'_> {
    fn drop(&mut self) {
        self.budget.name_depth.set(self.budget.name_depth.get() - 1);
    }
}

#[derive(Debug)]
pub(super) struct ActiveLambda<'budget> {
    budget: &'budget EvaluationBudget,
}

impl Drop for ActiveLambda<'_> {
    fn drop(&mut self) {
        self.budget
            .lambda_depth
            .set(self.budget.lambda_depth.get() - 1);
    }
}

#[derive(Clone, Copy)]
pub(super) struct EvalContext<'scope> {
    cell: CellId,
    bindings: &'scope [ScopeEntry],
    defined_name_scope: Option<DefinedNameScope>,
    budget: &'scope EvaluationBudget,
    cancelled: &'scope dyn Fn() -> bool,
    charge_reference_work: bool,
    random: RandomPath,
    /// The expression whose nodes are being evaluated, with the prepared arguments it keeps.
    arguments: Option<ArgumentOwner<'scope>>,
    /// Whether a logical value read as an argument is `#VALUE!`; see
    /// [`Self::reading_toolpak_arguments`].
    rejects_logicals: bool,
}

#[cfg(test)]
fn never_cancelled() -> bool {
    false
}

impl<'scope> EvalContext<'scope> {
    #[cfg(test)]
    pub(super) const fn for_evaluation(cell: CellId, budget: &'scope EvaluationBudget) -> Self {
        Self {
            cell,
            bindings: &[],
            defined_name_scope: None,
            budget,
            cancelled: &never_cancelled,
            charge_reference_work: true,
            random: RandomPath::ROOT,
            arguments: None,
            rejects_logicals: false,
        }
    }

    pub(super) const fn for_cancellable(
        cell: CellId,
        budget: &'scope EvaluationBudget,
        cancelled: &'scope dyn Fn() -> bool,
    ) -> Self {
        Self {
            cell,
            bindings: &[],
            defined_name_scope: None,
            budget,
            cancelled,
            charge_reference_work: true,
            random: RandomPath::ROOT,
            arguments: None,
            rejects_logicals: false,
        }
    }

    pub(super) const fn sheet(self) -> usize {
        self.cell.0
    }

    pub(super) const fn row(self) -> u32 {
        self.cell.1
    }

    pub(super) const fn column(self) -> u32 {
        self.cell.2
    }

    pub(super) fn binding(self, name: &str) -> Option<&'scope ScopeValue> {
        scope_value(self.bindings, name)
    }

    pub(super) const fn bindings(self) -> &'scope [ScopeEntry] {
        self.bindings
    }

    pub(super) const fn defined_name_scope(self) -> Option<DefinedNameScope> {
        self.defined_name_scope
    }

    pub(super) const fn with_bindings<'next>(
        self,
        bindings: &'next [ScopeEntry],
    ) -> EvalContext<'next>
    where
        'scope: 'next,
    {
        EvalContext {
            cell: self.cell,
            bindings,
            defined_name_scope: self.defined_name_scope,
            budget: self.budget,
            cancelled: self.cancelled,
            charge_reference_work: self.charge_reference_work,
            random: self.random,
            arguments: self.arguments,
            rejects_logicals: self.rejects_logicals,
        }
    }

    /// Evaluates the nodes of `owner`, which keeps prepared arguments for them.
    pub(super) const fn with_argument_owner(self, owner: ArgumentOwner<'scope>) -> Self {
        Self {
            arguments: Some(owner),
            ..self
        }
    }

    pub(super) const fn argument_owner(self) -> Option<ArgumentOwner<'scope>> {
        self.arguments
    }

    pub(super) const fn without_bindings(self) -> Self {
        Self {
            bindings: &[],
            ..self
        }
    }

    pub(super) const fn with_cell(self, cell: CellId) -> Self {
        Self { cell, ..self }
    }

    pub(super) const fn with_defined_name_scope(
        self,
        defined_name_scope: Option<DefinedNameScope>,
    ) -> Self {
        Self {
            defined_name_scope,
            ..self
        }
    }

    pub(super) const fn without_reference_work_charge(self) -> Self {
        Self {
            charge_reference_work: false,
            ..self
        }
    }

    pub(super) const fn charges_reference_work(self) -> bool {
        self.charge_reference_work
    }

    /// Records evaluation stepping into `expr` on the path random draws are keyed by.
    ///
    /// Every function that dispatches on an expression's shape enters it first, so an operand
    /// reached through any of them sits at the same path.
    pub(super) fn enter(self, expr: &Expr) -> Self {
        Self {
            random: self.random.enter(expr),
            rejects_logicals: false,
            ..self
        }
    }

    /// Sets whether the function about to read its arguments refuses logical values, as an Analysis
    /// ToolPak function does: typed or referenced, one is `#VALUE!` rather than a number or text
    /// (Windows Excel 16.0.20326 `EDATE(TRUE,1)`, `ERF(A1)`). It holds for the values the function
    /// itself reads with `Engine::eval_scalar`, not within the arguments' own expressions.
    pub(super) const fn reading_toolpak_arguments(self, rejects_logicals: bool) -> Self {
        Self {
            rejects_logicals,
            ..self
        }
    }

    pub(super) const fn rejects_logicals(self) -> bool {
        self.rejects_logicals
    }

    /// Points operand positions at the prepared copy of a call's arguments.
    pub(super) fn with_arguments(self, args: &[Expr]) -> Self {
        Self {
            random: self.random.with_arguments(args),
            ..self
        }
    }

    /// Records the index at which a LAMBDA helper calls its function.
    pub(super) fn at_iteration(self, index: u64) -> Self {
        Self {
            random: self.random.iteration(index),
            ..self
        }
    }

    /// Records the group a grouped aggregation call summarizes.
    pub(super) fn at_group(self, column: u32, members: &[u32]) -> Self {
        Self {
            random: self.random.group(column, members),
            ..self
        }
    }

    /// Records entry into the body of an invoked LAMBDA.
    pub(super) fn in_lambda_body(self) -> Self {
        Self {
            random: self.random.lambda_body(),
            ..self
        }
    }

    pub(super) fn enter_defined_name(
        self,
        limits: CalculationLimits,
    ) -> Result<ActiveDefinedName<'scope>, ErrorKind> {
        self.budget.enter_defined_name(limits)
    }

    pub(super) fn enter_lambda(
        self,
        limits: CalculationLimits,
    ) -> Result<ActiveLambda<'scope>, ErrorKind> {
        self.budget.enter_lambda(limits)
    }

    pub(super) fn charge_function_iterations(
        self,
        limits: CalculationLimits,
        iterations: u64,
    ) -> Result<(), ErrorKind> {
        self.budget.charge_function_iterations(limits, iterations)
    }

    pub(super) fn charge_reference_cells(
        self,
        limits: CalculationLimits,
        cells: u64,
    ) -> Result<(), ErrorKind> {
        self.budget.charge_reference_cells(limits, cells)
    }

    pub(super) fn is_cancelled(self) -> bool {
        (self.cancelled)()
    }

    pub(super) const fn function_iterations_used(self) -> u64 {
        self.budget.function_iterations()
    }

    pub(super) const fn reference_cells_used(self) -> u64 {
        self.budget.reference_cells()
    }
}

/// Which of a cell's competing sources `Engine::value_source` selected.
enum ValueSource<'engine> {
    Calculated(&'engine Value),
    Previous(&'engine CalculationCellResult),
    Literal(&'engine CellValue),
    Blank,
    Error(ErrorKind),
}

#[derive(Debug)]
pub struct Engine<'workbook> {
    workbook: &'workbook WorkbookSnapshot,
    previous: Option<&'workbook CalculationSnapshot>,
    dirty: Option<BTreeSet<CellId>>,
    options: CalculationOptions,
    table_topologies: BTreeMap<crate::TableId, TableTopologyRevision>,
    asts: Arc<BTreeMap<CellId, Arc<ParsedFormula>>>,
    defined_name_asts: Arc<Vec<Option<ParsedFormula>>>,
    dependencies: Arc<DependencyGraph>,
    dependency_areas: Arc<AreaNodes>,
    results: std::collections::HashMap<CellId, Value>,
    retained_results: BTreeMap<CellId, CalculationCellResult>,
    array_regions: Vec<ArrayRegion>,
    /// An index of the regions `array_regions` starts with.
    static_array_owners: Arc<ArrayOwners>,
    column_extents: Vec<ColumnExtents<'workbook>>,
    dynamic_spills: BTreeMap<CellId, Rect>,
    parse_failures: Arc<BTreeMap<CellId, ParseError>>,
    name_cycle_cells: Arc<BTreeSet<CellId>>,
    name_limit_cells: Arc<BTreeSet<CellId>>,
    dependency_limit_cells: Arc<BTreeSet<CellId>>,
    pub(super) cycle_cells: Arc<BTreeSet<CellId>>,
    pub(super) blocked_cells: Arc<BTreeSet<CellId>>,
    evaluated_cells: BTreeSet<CellId>,
    target_pending: Option<std::cell::RefCell<BTreeSet<CellId>>>,
    lookup_indexes: RefCell<LookupIndexCache>,
    regex_cache: RefCell<RegexCache>,
    formula_columns: std::cell::OnceCell<Vec<FormulaColumns>>,
    /// Whether a cell read during this pass found a formula that the pass calculates later, which
    /// means the dependency graph missed an edge the values now resolve.
    read_formula_before_calculation: Cell<bool>,
    /// Whether `dependencies` was collected with the current results, which a compiled state
    /// following edits needs.
    graph_follows_values: bool,
    /// Formulas outside `dirty` whose kept unavailable result a read found.
    unavailable_previous_reads: RefCell<BTreeSet<CellId>>,
    function_iterations: u64,
    reference_cells: u64,
}

/// What the issues of one result pass share: each area's first cell that could not be calculated
/// and each cycle formula's cycle, found once for every formula the pass reports.
#[derive(Default)]
pub(super) struct IssueMemo {
    areas: std::collections::HashMap<super::graph::AreaId, Option<CalculationCellId>>,
    cycle_groups: Option<BTreeMap<CellId, Arc<[CalculationCellId]>>>,
}

impl<'workbook> Engine<'workbook> {
    pub(super) const fn calculation_options(&self) -> CalculationOptions {
        self.options
    }
    /// Resolves which of a cell's competing sources actually supplies its value.
    ///
    /// A cell can hold a literal and still read as something else — an array formula or a dynamic
    /// spill materializes over it, a cycle or a blocked upstream replaces it with an error. Every
    /// read of the cell's value derives from this one answer, so a literal that something else
    /// overrode never takes part in a calculation.
    fn value_source(&self, cell: CellId) -> ValueSource<'_> {
        self.stored_value_source(cell, self.stored_cell(cell))
    }

    /// The cell's sheet's stored cell at its position.
    fn stored_cell(&self, cell: CellId) -> StoredCell<'workbook> {
        self.workbook
            .calculation_sheet(cell.0)
            .map(|sheet| cell_at(sheet, cell.1, cell.2))
    }

    /// [`Self::value_source`] given the cell's `stored` cell.
    fn stored_value_source(&self, cell: CellId, stored: StoredCell<'workbook>) -> ValueSource<'_> {
        // A literal outside every array area reads as stored: only formula cells and array areas
        // have results, kept results, or the issues checked below, and an edit that turns a
        // formula into a literal leaves the cell dirty, so no kept result applies to it.
        if let Some(Some(source)) = stored
            && let CellContent::Literal(value) = source.content()
            && self.array_owner(cell).is_none()
        {
            return ValueSource::Literal(value);
        }
        if let Some(value) = self.results.get(&cell) {
            return ValueSource::Calculated(value);
        }
        if let Some(materialized) = self.previous_materialized(cell) {
            return ValueSource::Previous(materialized.result());
        }
        if self.cycle_cells.contains(&cell) {
            return ValueSource::Error(ErrorKind::Ref);
        }
        if self.dependency_limit_cells.contains(&cell) {
            return ValueSource::Error(ErrorKind::ResourceLimit(
                CalculationLimitKind::DependencyEdges,
            ));
        }
        if self.blocked_cells.contains(&cell) || self.parse_failures.contains_key(&cell) {
            return ValueSource::Error(ErrorKind::Unsupported);
        }
        if let Some(owner) = self.array_owner(cell) {
            if !self.results.contains_key(&owner)
                && !self.cycle_cells.contains(&owner)
                && !self.blocked_cells.contains(&owner)
                && !self.parse_failures.contains_key(&owner)
            {
                self.record_target_dependency(owner);
                // A pass over dirty formulas reads the kept result of an owner outside them.
                if self
                    .dirty
                    .as_ref()
                    .is_none_or(|dirty| dirty.contains(&owner))
                {
                    self.record_formula_read_before_calculation(owner);
                }
            }
            if let Some(value) = self.results.get(&owner) {
                return ValueSource::Calculated(value);
            }
            // An area cell left unmaterialized reads its owner's result. A pass that does not
            // evaluate the owner reads the result it kept from the previous snapshot instead.
            if owner != cell
                && let Some(materialized) = self.previous_materialized(owner)
            {
                return ValueSource::Previous(materialized.result());
            }
            return ValueSource::Error(ErrorKind::Unsupported);
        }
        let Some(stored) = stored else {
            return ValueSource::Error(ErrorKind::Ref);
        };
        let Some(source) = stored else {
            return ValueSource::Blank;
        };
        match source.content() {
            CellContent::Literal(value) => ValueSource::Literal(value),
            CellContent::Formula(_) => {
                self.record_target_dependency(cell);
                self.record_formula_read_before_calculation(cell);
                ValueSource::Error(ErrorKind::Unsupported)
            }
        }
    }

    fn record_formula_read_before_calculation(&self, cell: CellId) {
        if self.asts.contains_key(&cell) {
            self.read_formula_before_calculation.set(true);
        }
    }

    fn record_target_dependency(&self, cell: CellId) {
        if let Some(pending) = &self.target_pending {
            let mut pending = pending.borrow_mut();
            if pending.len() as u64 <= self.options.limits().max_dependency_edges() {
                pending.insert(cell);
            }
        }
    }

    fn target_dependencies_pending(&self) -> bool {
        self.target_pending
            .as_ref()
            .is_some_and(|pending| !pending.borrow().is_empty())
    }

    pub fn cell_value(&self, cell: CellId) -> Value {
        Self::source_value(self.value_source(cell))
    }

    /// [`Self::cell_value`] given the cell's `stored` cell.
    pub(super) fn stored_cell_value(&self, cell: CellId, stored: StoredCell<'workbook>) -> Value {
        Self::source_value(self.stored_value_source(cell, stored))
    }

    /// The value of `cell`, given its `stored` cell, borrowed where the engine keeps it.
    pub(super) fn stored_cell_ref(
        &self,
        cell: CellId,
        stored: StoredCell<'workbook>,
    ) -> ValueRef<'_> {
        fn literal(value: &CellValue) -> ValueRef<'_> {
            match value {
                CellValue::Blank => ValueRef::Blank,
                CellValue::Number(number) => ValueRef::Number(number.get()),
                CellValue::Text(text) => ValueRef::Text(text),
                CellValue::Logical(logical) => ValueRef::Logical(*logical),
                CellValue::Error(error) => ValueRef::Error(error_from_cell(*error)),
            }
        }
        match self.stored_value_source(cell, stored) {
            ValueSource::Calculated(value) => ValueRef::from(value),
            ValueSource::Previous(CalculationCellResult::Value(value))
            | ValueSource::Literal(value) => literal(value),
            ValueSource::Previous(result) => match value_from_calculation_result(result) {
                Value::Error(kind) => ValueRef::Error(kind),
                _ => unreachable!("an unavailable result reads as an error"),
            },
            ValueSource::Blank => ValueRef::Blank,
            ValueSource::Error(kind) => ValueRef::Error(kind),
        }
    }

    fn source_value(source: ValueSource<'_>) -> Value {
        match source {
            ValueSource::Calculated(value) => value.clone(),
            ValueSource::Previous(result) => value_from_calculation_result(result),
            ValueSource::Literal(value) => value_from_cell(value),
            ValueSource::Blank => Value::Blank,
            ValueSource::Error(kind) => Value::Error(kind),
        }
    }

    fn previous_materialized(&self, cell: CellId) -> Option<&crate::MaterializedCalculationCell> {
        let previous = self.previous?;
        let public = internal_to_public(self.workbook, cell)?;
        let materialized = previous.materialized_cell(public)?;
        let owner = match materialized.origin() {
            crate::MaterializedResultOrigin::DirectFormula => cell,
            crate::MaterializedResultOrigin::LegacyArray { anchor, .. }
            | crate::MaterializedResultOrigin::DynamicSpill { anchor, .. } => {
                public_to_internal(self.workbook, anchor)?
            }
        };
        if self
            .dirty
            .as_ref()
            .is_some_and(|dirty| dirty.contains(&owner))
        {
            None
        } else {
            if matches!(materialized.result(), CalculationCellResult::Unavailable(_)) {
                self.unavailable_previous_reads.borrow_mut().insert(owner);
            }
            Some(materialized)
        }
    }

    /// Returns the formulas outside `dirty` whose kept result reports a capability issue and that
    /// a read of this pass found.
    ///
    /// A full calculation reports such a formula unavailable but lets its readers read the value
    /// it evaluates to, while its kept result reads as an engine issue, so a pass that read one
    /// must evaluate it too to answer as a full calculation does.
    pub(super) fn capability_issue_reads(
        &self,
        dirty: &BTreeSet<CellId>,
        cancelled: &impl Fn() -> bool,
    ) -> Result<BTreeSet<CellId>, ()> {
        let mut cells = BTreeSet::new();
        for cell in self.unavailable_previous_reads.borrow().iter() {
            if cancelled() {
                return Err(());
            }
            if dirty.contains(cell) {
                continue;
            }
            let Some(source) = self
                .workbook
                .sheets()
                .get(cell.0)
                .and_then(|sheet| cell_at(sheet, cell.1, cell.2))
            else {
                continue;
            };
            if !super::pipeline::formula_issues(self, cell.0, source).is_empty() {
                cells.insert(*cell);
            }
        }
        Ok(cells)
    }

    /// Returns the cell a blocked formula reports as its cause: of the dependencies of `cell`
    /// that could not be calculated (directly unavailable, on or downstream of a cycle, or holding
    /// an engine issue), the first in public cell order, so that every evaluation mode reports the
    /// same one. `None` when every dependency calculated. `memo` keeps each area's first such cell
    /// for the other formulas of the pass reading it, so a shared range is searched once.
    pub(super) fn blocking_cause(
        &self,
        cell: CellId,
        direct_unavailable: &BTreeSet<CellId>,
        memo: &mut IssueMemo,
    ) -> Option<CalculationCellId> {
        let nodes = self.dependencies.dependencies(cell)?;
        self.first_unavailable(nodes, direct_unavailable, memo)
    }

    /// Returns the first unavailable cell, in public cell order, that `nodes` reach.
    fn first_unavailable(
        &self,
        nodes: &[DependencyNode],
        direct_unavailable: &BTreeSet<CellId>,
        memo: &mut IssueMemo,
    ) -> Option<CalculationCellId> {
        nodes
            .iter()
            .filter_map(|node| match node {
                DependencyNode::Cell(dependency) => {
                    let unavailable = direct_unavailable.contains(dependency)
                        || self.cycle_cells.contains(dependency)
                        || self.blocked_cells.contains(dependency)
                        || matches!(
                            self.cell_value(*dependency),
                            Value::Error(kind) if kind.is_engine_issue()
                        );
                    unavailable
                        .then(|| internal_to_public(self.workbook, *dependency))
                        .flatten()
                }
                DependencyNode::Area(area) => {
                    if let Some(first) = memo.areas.get(area) {
                        return *first;
                    }
                    let first = super::stack::grow(|| {
                        self.first_unavailable(
                            self.dependencies.area(*area),
                            direct_unavailable,
                            memo,
                        )
                    });
                    memo.areas.insert(*area, first);
                    first
                }
            })
            .min()
    }

    /// Returns the cycle of the cycle formula `cell`, from the groups `memo` keeps once found.
    pub(super) fn cycle_group(
        &self,
        cell: CellId,
        memo: &mut IssueMemo,
    ) -> Arc<[CalculationCellId]> {
        let groups = memo.cycle_groups.get_or_insert_with(|| self.cycle_groups());
        Arc::clone(&groups[&cell])
    }

    /// Returns each cycle formula's cycle: the strongly connected component of the dependencies
    /// among the cycle formulas that holds it, as the first [`crate::MAX_ISSUE_CYCLE_CELLS`] of
    /// its cells in public cell order.
    pub(super) fn cycle_groups(&self) -> BTreeMap<CellId, Arc<[CalculationCellId]>> {
        let members = self.cycle_cells.iter().copied().collect::<Vec<_>>();
        let index = members
            .iter()
            .enumerate()
            .map(|(position, cell)| (*cell, position))
            .collect::<BTreeMap<_, _>>();
        let mut forward = vec![Vec::new(); members.len()];
        let mut backward = vec![Vec::new(); members.len()];
        for (position, cell) in members.iter().enumerate() {
            let mut seen = BTreeSet::new();
            self.dependencies.any_dependency(*cell, |dependency| {
                if let Some(target) = index.get(&dependency)
                    && seen.insert(*target)
                {
                    forward[position].push(*target);
                    backward[*target].push(position);
                }
                false
            });
        }
        // Kosaraju: finish order over the dependencies, then components over the dependents.
        let mut visited = vec![false; members.len()];
        let mut finished = Vec::with_capacity(members.len());
        for start in 0..members.len() {
            if visited[start] {
                continue;
            }
            let mut pending = vec![(start, false)];
            while let Some((node, expanded)) = pending.pop() {
                if expanded {
                    finished.push(node);
                    continue;
                }
                if std::mem::replace(&mut visited[node], true) {
                    continue;
                }
                pending.push((node, true));
                pending.extend(
                    forward[node]
                        .iter()
                        .filter(|next| !visited[**next])
                        .map(|next| (*next, false)),
                );
            }
        }
        let mut assigned = vec![false; members.len()];
        let mut groups = BTreeMap::new();
        for start in finished.into_iter().rev() {
            if std::mem::replace(&mut assigned[start], true) {
                continue;
            }
            let mut component = vec![start];
            let mut pending = vec![start];
            while let Some(node) = pending.pop() {
                for previous in &backward[node] {
                    if !std::mem::replace(&mut assigned[*previous], true) {
                        component.push(*previous);
                        pending.push(*previous);
                    }
                }
            }
            let mut cells = component
                .iter()
                .filter_map(|node| internal_to_public(self.workbook, members[*node]))
                .collect::<Vec<_>>();
            cells.sort_unstable();
            cells.truncate(crate::MAX_ISSUE_CYCLE_CELLS);
            let cells = Arc::<[CalculationCellId]>::from(cells);
            for node in component {
                groups.insert(members[node], Arc::clone(&cells));
            }
        }
        groups
    }

    pub fn today_serial(&self) -> Option<f64> {
        self.options.today_serial().map(FiniteNumber::get)
    }

    pub fn now_serial(&self) -> Option<f64> {
        self.options.now_serial().map(FiniteNumber::get)
    }

    /// Returns the draws of the random call at `context`, or `None` without a seed.
    pub(super) fn random_draws(&self, context: EvalContext<'_>) -> Option<RandomDraws> {
        let seed = self.options.random_seed()?;
        let sheet = self.workbook.sheets().get(context.sheet())?.id().get();
        Some(
            context
                .random
                .draws(seed, sheet, context.row(), context.column()),
        )
    }

    pub(super) fn parsed_expr(&self, cell: CellId) -> Option<&Expr> {
        self.asts.get(&cell).map(|parsed| parsed.root())
    }

    /// Whether the worksheet hides the row of `cell`, by hand or with a filter; Excel stores the
    /// rows a filter hides as hidden rows.
    pub(super) fn is_row_hidden(&self, cell: CellId) -> bool {
        self.workbook
            .sheets()
            .get(cell.0)
            .zip(crate::Row::new(cell.1).ok())
            .is_some_and(|(sheet, row)| sheet.is_row_hidden(row))
    }

    /// Whether a filter hides the row of `cell`; see [`crate::Sheet::is_row_filtered`].
    pub(super) fn is_row_filtered(&self, cell: CellId) -> bool {
        self.workbook
            .sheets()
            .get(cell.0)
            .zip(crate::Row::new(cell.1).ok())
            .is_some_and(|(sheet, row)| sheet.is_row_filtered(row))
    }

    pub(super) fn cell_has_formula(&self, cell: CellId) -> bool {
        self.workbook
            .sheets()
            .get(cell.0)
            .and_then(|sheet| cell_at(sheet, cell.1, cell.2))
            .is_some_and(|cell| matches!(cell.content(), CellContent::Formula(_)))
    }

    /// Returns the number format of the stored cell at `cell`, or `None` for an empty position.
    pub(super) fn cell_number_format(&self, cell: CellId) -> Option<&crate::NumberFormat> {
        self.workbook
            .sheets()
            .get(cell.0)
            .and_then(|sheet| cell_at(sheet, cell.1, cell.2))
            .map(crate::Cell::number_format)
    }

    pub(super) fn cell_formula_text(&self, cell: CellId) -> Option<&str> {
        let CellContent::Formula(formula) = self
            .workbook
            .sheets()
            .get(cell.0)
            .and_then(|sheet| cell_at(sheet, cell.1, cell.2))?
            .content()
        else {
            return None;
        };
        formula.text().map(crate::FormulaText::as_str)
    }

    /// Returns the workbook tab count, including tabs that are not worksheets.
    pub(super) fn workbook_tab_count(&self) -> usize {
        self.workbook.tab_count()
    }

    /// Returns the zero-based tab position of the worksheet at calculation index `sheet`.
    pub(super) fn workbook_tab_position(&self, sheet: usize) -> usize {
        self.workbook.worksheet_tab_position(sheet)
    }

    pub(super) fn workbook_tab_position_by_name(&self, name: &str) -> Option<usize> {
        self.workbook.tab_position_by_name(name)
    }

    pub(super) fn parse_failure(&self, cell: CellId) -> Option<&ParseError> {
        self.parse_failures.get(&cell)
    }

    pub(super) fn has_dependency_limit(&self, cell: CellId) -> bool {
        self.dependency_limit_cells.contains(&cell)
    }

    pub(super) const fn arithmetic_semantics(&self) -> crate::ArithmeticSemantics {
        self.options.arithmetic_semantics()
    }

    pub(super) const fn calculation_limits(&self) -> CalculationLimits {
        self.options.limits()
    }

    pub(super) const fn financial_solver_semantics(&self) -> crate::FinancialSolverSemantics {
        self.options.financial_solver_semantics()
    }

    pub(super) const fn locale_profile(&self) -> crate::LocaleProfile {
        self.options.locale_profile()
    }

    /// How text reads as a number: by the regional format and the workbook's date system.
    pub(super) fn numeric_text(&self) -> super::numeric_text::NumericText {
        super::numeric_text::NumericText::new(
            self.options.locale_profile().locale(),
            self.date_system(),
        )
    }

    /// How `TEXT`, `DOLLAR`, and `FIXED` read a number-format code: in the workbook's date system
    /// and regional format, rounding by the arithmetic semantics.
    pub(super) fn format_context(&self) -> super::textfmt::FormatContext {
        super::textfmt::FormatContext {
            date_system: self.date_system(),
            locale: self.options.locale_profile().locale(),
            formula: true,
            decimal: matches!(
                self.arithmetic_semantics(),
                crate::ArithmeticSemantics::ExcelNearZero
            ),
        }
    }

    pub(super) fn max_array_cells(&self) -> u64 {
        self.options.limits().max_array_cells()
    }

    pub(super) fn ensure_array_cells(&self, cells: u64) -> Result<(), ErrorKind> {
        if cells > self.max_array_cells() {
            Err(ErrorKind::ResourceLimit(CalculationLimitKind::ArrayCells))
        } else {
            Ok(())
        }
    }

    /// Checks a text length, in UTF-16 code units, against the calculated text limit.
    pub(super) fn ensure_text_length(&self, units: usize) -> Result<(), ErrorKind> {
        if units as u64 > self.options.limits().max_text_length() {
            Err(ErrorKind::ResourceLimit(CalculationLimitKind::TextLength))
        } else {
            Ok(())
        }
    }

    pub(super) fn bounded_text(&self, text: String) -> Value {
        match self.ensure_text_length(text_length(&text)) {
            Ok(()) => Value::Text(text),
            Err(kind) => Value::Error(kind),
        }
    }

    pub(super) fn ensure_function_iterations(&self, iterations: u64) -> Result<(), ErrorKind> {
        if iterations > self.options.limits().max_function_iterations() {
            Err(ErrorKind::ResourceLimit(
                CalculationLimitKind::FunctionIterations,
            ))
        } else {
            Ok(())
        }
    }

    pub(super) fn charge_function_iterations(
        &self,
        context: EvalContext<'_>,
        iterations: u64,
    ) -> Result<(), ErrorKind> {
        context.charge_function_iterations(self.options.limits(), iterations)
    }

    /// Charges `cells` reference reads to the formula, unless the context reads references it has
    /// already charged, as each element after the first of an element-wise call does.
    pub(super) fn charge_reference_cells(
        &self,
        context: EvalContext<'_>,
        cells: u64,
    ) -> Result<(), ErrorKind> {
        if !context.charges_reference_work() {
            return Ok(());
        }
        context.charge_reference_cells(self.options.limits(), cells)
    }

    /// Function iterations this evaluation may still charge before its limit.
    pub(super) fn remaining_function_iterations(&self, context: EvalContext<'_>) -> u64 {
        self.options
            .limits()
            .max_function_iterations()
            .saturating_sub(context.function_iterations_used())
    }

    /// Reference cells this evaluation may still read before its limit.
    pub(super) fn remaining_reference_cells(&self, context: EvalContext<'_>) -> u64 {
        self.max_array_cells()
            .saturating_sub(context.reference_cells_used())
    }

    /// Whether this engine runs a targeted calculation, whose cell reads record the formulas they
    /// still need.
    pub(super) const fn is_targeted(&self) -> bool {
        self.target_pending.is_some()
    }

    pub(super) const fn regex_cache(&self) -> &RefCell<RegexCache> {
        &self.regex_cache
    }

    pub(super) const fn lookup_index_cache(&self) -> &RefCell<LookupIndexCache> {
        &self.lookup_indexes
    }

    /// Records `cell`'s result, dropping the lookup indexes that read the cell's earlier value.
    pub(super) fn store_result(&mut self, cell: CellId, value: Value) {
        self.lookup_indexes.get_mut().invalidate_cell(cell);
        self.results.insert(cell, value);
    }

    pub(super) fn read_reference_cell(
        &self,
        context: EvalContext<'_>,
        cell: CellId,
    ) -> Result<Value, ErrorKind> {
        if context.is_cancelled() {
            return Err(ErrorKind::ResourceLimit(
                CalculationLimitKind::FunctionIterations,
            ));
        }
        self.charge_reference_cells(context, 1)?;
        Ok(self.cell_value(cell))
    }

    /// Reads a referenced cell known to be blank, charged as [`Self::read_reference_cell`] is.
    pub(super) fn read_blank_reference_cell(
        &self,
        context: EvalContext<'_>,
    ) -> Result<Value, ErrorKind> {
        if context.is_cancelled() {
            return Err(ErrorKind::ResourceLimit(
                CalculationLimitKind::FunctionIterations,
            ));
        }
        self.charge_reference_cells(context, 1)?;
        Ok(Value::Blank)
    }

    /// Reads a referenced cell as [`Self::read_reference_cell`] does, given its `stored` cell.
    pub(super) fn read_stored_reference_cell(
        &self,
        context: EvalContext<'_>,
        cell: CellId,
        stored: StoredCell<'workbook>,
    ) -> Result<Value, ErrorKind> {
        if context.is_cancelled() {
            return Err(ErrorKind::ResourceLimit(
                CalculationLimitKind::FunctionIterations,
            ));
        }
        self.charge_reference_cells(context, 1)?;
        Ok(Self::source_value(self.stored_value_source(cell, stored)))
    }

    pub(super) fn max_function_iterations(&self) -> u64 {
        self.options.limits().max_function_iterations()
    }

    pub fn date_system(&self) -> crate::DateSystem {
        self.workbook.date_system()
    }
}

pub(super) fn public_to_internal(
    workbook: &WorkbookSnapshot,
    cell: CalculationCellId,
) -> Option<CellId> {
    let sheet = workbook
        .sheets()
        .iter()
        .position(|candidate| candidate.id() == cell.sheet_id())?;
    Some((
        sheet,
        cell.address().row().get(),
        cell.address().column().get(),
    ))
}

pub(super) fn internal_to_public(
    workbook: &WorkbookSnapshot,
    cell: CellId,
) -> Option<CalculationCellId> {
    let sheet = workbook.sheets().get(cell.0)?;
    let address = crate::CellAddress::from_indices(cell.1, cell.2).ok()?;
    Some(CalculationCellId::new(sheet.id(), address))
}

fn value_from_calculation_result(result: &CalculationCellResult) -> Value {
    match result {
        CalculationCellResult::Value(value) => value_from_cell(value),
        CalculationCellResult::Unavailable(issue) => {
            let kind = if let Some(limit) = issue.limit() {
                ErrorKind::ResourceLimit(limit)
            } else if issue.code() == CalculationIssueCode::CircularReference {
                ErrorKind::Ref
            } else {
                ErrorKind::Unsupported
            };
            Value::Error(kind)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        CalculationCellId, CalculationCellResult, CalculationHints, CalculationIssueCode,
        CellAddress, CellRange, CellValue, DateSystem, ExcelError, FormulaCell, FormulaDialect,
        FormulaMetadata, FormulaText, Provenance, ProviderIdentity, SavedResult, Sheet, SheetId,
        SheetName, SheetVisibility, Table, TableColumn, TableId, TableName, WorkbookSource,
    };

    #[test]
    fn capability_analysis_does_not_retain_or_schedule_the_dependency_graph() {
        let workbook = generated_analysis_workbook();

        let engine = Engine::analyze(&workbook, CalculationOptions::default());

        assert!(!engine.asts.is_empty());
        assert!(engine.dependency_limit_cells.is_empty());
        assert!(engine.dependencies.is_empty());
        assert!(engine.cycle_cells.is_empty());
        assert!(engine.blocked_cells.is_empty());
    }

    #[test]
    fn workbook_layout_collection_polls_cancellation_between_array_regions() {
        let mut draft = crate::WorkbookDraft::new();
        for column in [1, 2] {
            let start = CellAddress::from_indices(1, column).expect("array anchor");
            let end = CellAddress::from_indices(2, column).expect("array follower");
            draft
                .set_cell_dynamic_formula(
                    draft.workbook().sheets()[0].id(),
                    start,
                    FormulaText::from_xlsx("SEQUENCE(2)").expect("array formula"),
                    Some(CellRange::new(start, end).expect("array range")),
                )
                .expect("set array formula");
        }
        let polls = Cell::new(0_u32);
        let cancelled = || {
            let next = polls.get() + 1;
            polls.set(next);
            next >= 3
        };

        assert!(collect_workbook_layout(draft.workbook(), &cancelled).is_err());
        assert_eq!(polls.get(), 3);
    }

    #[test]
    fn structured_references_and_areas_share_the_multi_area_reference_model() {
        let sheet_id = SheetId::new(1).expect("valid sheet ID");
        let mut sheet = Sheet::new(
            sheet_id,
            SheetName::new("Calculations").expect("valid sheet name"),
            SheetVisibility::Visible,
        );
        for (address, value) in [
            ("A1", CellValue::Text("Region".to_owned())),
            ("B1", CellValue::Text("Amount".to_owned())),
            ("C1", CellValue::Text("Echo".to_owned())),
            ("A2", CellValue::Text("North".to_owned())),
            ("B2", CellValue::number(10.0).expect("finite number")),
            ("A3", CellValue::Text("South".to_owned())),
            ("B3", CellValue::number(20.0).expect("finite number")),
            ("A4", CellValue::Text("West".to_owned())),
            ("B4", CellValue::number(30.0).expect("finite number")),
            ("A5", CellValue::Text("Total".to_owned())),
            ("B5", CellValue::number(60.0).expect("finite number")),
            ("E1", CellValue::Text("Key".to_owned())),
            ("F1", CellValue::Text("#OfItems".to_owned())),
            ("E2", CellValue::Text("A".to_owned())),
            ("F2", CellValue::number(1.0).expect("finite number")),
            ("E3", CellValue::Text("B".to_owned())),
            ("F3", CellValue::number(2.0).expect("finite number")),
            ("J1", CellValue::number(7.0).expect("finite number")),
            ("K1", CellValue::number(8.0).expect("finite number")),
            ("J2", CellValue::number(9.0).expect("finite number")),
            ("K2", CellValue::number(10.0).expect("finite number")),
            ("P1", CellValue::Text("Label".to_owned())),
            ("Q1", CellValue::Text("Amount".to_owned())),
            ("P2", CellValue::Text("Total".to_owned())),
            ("Q2", CellValue::number(5.0).expect("finite number")),
            ("S1", CellValue::Text("Label".to_owned())),
            ("T1", CellValue::Text("Amount".to_owned())),
            ("S2", CellValue::Text("Only".to_owned())),
            ("T2", CellValue::number(11.0).expect("finite number")),
        ] {
            sheet
                .insert_cell(
                    CellAddress::from_a1(address).expect("valid literal address"),
                    CellContent::Literal(value),
                )
                .expect("unique literal cell");
        }
        for (address, formula) in [
            ("C2", "Sales[@Amount]"),
            ("C3", "[@Amount]"),
            ("C4", "[@Amount]"),
            ("C5", "[@Amount]"),
            ("H1", "SUM(Sales[Amount])"),
            ("H2", "SUM(Sales[[#Headers],[#Data],[Amount]])"),
            ("H3", "SUM(Sales[[#Data],[#Totals],[Amount]])"),
            ("H4", "AREAS((A1:A2,C1:C2,A1:A2))"),
            ("H5", "AREAS(A1:C3 A2:B4)"),
            ("H6", "AREAS(NoTotals[#Totals])"),
            ("H7", "AREAS(Sales[#Totals])"),
            ("H8", "AREAS((NoTotals[#Totals],A1))"),
            ("H9", "AREAS((A1:A2,A2:A3) A2)"),
            ("H10", "AREAS(Sales[])"),
            ("H11", "SUM((A2:A3,B2:B3))"),
            ("H12", "SUM(Missing[Amount])"),
            ("H13", "SUM(Sales[Missing])"),
            ("H14", "[@Amount]"),
            ("H15", "AREAS(A1 B1)"),
            ("H16", "AREAS()"),
            ("H17", "AREAS(A1,B1)"),
            ("H18", "AREAS(NoTotals[[#Totals],[Missing]])"),
            ("H19", "ISREF((A1,B1))"),
            ("H20", "ISREF(NoTotals[#Totals])"),
            ("H21", "SUM(NoTotals['#OfItems])"),
            ("H22", "SUM(Sales[aMoUnT])"),
            ("H23", "SUM(Sales[[Region]:[Amount]])"),
            ("H24", "SUM(Sales[[Amount]:[Region]])"),
            ("H25", "SUM(Sales[[#All],[Amount]])"),
            ("H26", "AREAS(EmptyData[#Data])"),
            ("H27", "SUM(EmptyData[[#All],[Amount]])"),
            ("H28", "AREAS((A1,B1) (A1,C1))"),
            ("H29", "AREAS(1:100)"),
            ("H30", "ISREF(1:100)"),
            ("H31", "SUM(A2:A3)+SUM(B2:B3)"),
            ("H32", "SUM(SingleRow[Amount])"),
            ("H33", "SUM(Remote[Amount])"),
            ("H34", "COUNTBLANK(A6:A7)+COUNTBLANK(B6:B7)"),
            ("H35", "AREAS((A1,RemoteData!A1))"),
            ("H36", "ISREF((A1,RemoteData!A1))"),
            ("H37", "AREAS(A1 RemoteData!A1)"),
            ("H38", "AREAS(Calculations:RemoteData!A1)"),
            ("H39", "ISREF(Calculations:RemoteData!A1)"),
            ("H40", "SUM((A1,B1):C3)"),
            ("H41", "AREAS(#REF!)"),
            ("H42", "AREAS(A1:#REF!)"),
            ("H43", "AREAS((A1,#REF!))"),
            ("H44", "SUM(NoTotals[#Totals])"),
            ("H45", "ISREF(LET(x,NoTotals[#Totals],x))"),
            ("H46", "AREAS(LET(x,NoTotals[#Totals],x))"),
            ("H47", "AREAS(NoTotals[#Totals]:C3)"),
            ("H48", "AREAS(NoTotals[#Totals] A1)"),
            ("H49", "ISREF(NoSuchName)"),
            ("H50", "NoTotals[#Totals]"),
            ("H51", "LET(x,NoTotals[#Totals],x)"),
            ("H52", "COUNTBLANK((A6,B6) A6)"),
            ("H53", "SUM(((A6,B6) A6)+0)"),
            ("H54", "INDEX((J1,K1),1)"),
            ("H55", "INDEX((J1,K1),1,1,2)"),
            ("H56", "INDEX((J1,K1),1,1,3)"),
            ("H57", "OFFSET((J1,K1),0,0)"),
            ("H58", "ISREF(LET(x,NoSuchName,x))"),
            ("H59", "COUNTA(Sales[#Headers])"),
            ("M1", "AREAS(Headerless[#Headers])"),
            ("M2", "SUM(Headerless[#Data])"),
        ] {
            sheet
                .insert_cell(
                    CellAddress::from_a1(address).expect("valid formula address"),
                    CellContent::Formula(FormulaCell::new(
                        FormulaDialect::ExcelA1,
                        FormulaText::from_xlsx(formula).expect("valid formula"),
                        SavedResult::Missing,
                        FormulaMetadata::Normal,
                    )),
                )
                .expect("unique formula cell");
        }
        let sales = Table::new(
            TableId::new(1).expect("table ID"),
            TableName::new("Sales").expect("table name"),
            TableName::new("Sales").expect("display name"),
            CellRange::new(
                CellAddress::from_a1("A1").expect("table start"),
                CellAddress::from_a1("C5").expect("table end"),
            )
            .expect("table range"),
            1,
            1,
            vec![
                TableColumn::new(1, "Region", None).expect("column"),
                TableColumn::new(2, "Amount", None).expect("column"),
                TableColumn::new(3, "Echo", None).expect("column"),
            ],
        )
        .expect("valid table");
        let no_totals = Table::new(
            TableId::new(2).expect("table ID"),
            TableName::new("NoTotals").expect("table name"),
            TableName::new("NoTotals").expect("display name"),
            CellRange::new(
                CellAddress::from_a1("E1").expect("table start"),
                CellAddress::from_a1("F3").expect("table end"),
            )
            .expect("table range"),
            1,
            0,
            vec![
                TableColumn::new(1, "Key", None).expect("column"),
                TableColumn::new(2, "#OfItems", None).expect("column"),
            ],
        )
        .expect("valid table");
        let headerless = Table::new(
            TableId::new(3).expect("table ID"),
            TableName::new("Headerless").expect("table name"),
            TableName::new("Headerless").expect("display name"),
            CellRange::new(
                CellAddress::from_a1("J1").expect("table start"),
                CellAddress::from_a1("K2").expect("table end"),
            )
            .expect("table range"),
            0,
            0,
            vec![
                TableColumn::new(1, "Left", None).expect("column"),
                TableColumn::new(2, "Right", None).expect("column"),
            ],
        )
        .expect("valid table");
        let empty_data = Table::new(
            TableId::new(4).expect("table ID"),
            TableName::new("EmptyData").expect("table name"),
            TableName::new("EmptyData").expect("display name"),
            CellRange::new(
                CellAddress::from_a1("P1").expect("table start"),
                CellAddress::from_a1("Q2").expect("table end"),
            )
            .expect("table range"),
            1,
            1,
            vec![
                TableColumn::new(1, "Label", None).expect("column"),
                TableColumn::new(2, "Amount", None).expect("column"),
            ],
        )
        .expect("valid table");
        let single_row = Table::new(
            TableId::new(5).expect("table ID"),
            TableName::new("SingleRow").expect("table name"),
            TableName::new("SingleRow").expect("display name"),
            CellRange::new(
                CellAddress::from_a1("S1").expect("table start"),
                CellAddress::from_a1("T2").expect("table end"),
            )
            .expect("table range"),
            1,
            0,
            vec![
                TableColumn::new(1, "Label", None).expect("column"),
                TableColumn::new(2, "Amount", None).expect("column"),
            ],
        )
        .expect("valid table");
        sheet.set_tables(vec![sales, no_totals, headerless, empty_data, single_row]);
        let remote_sheet_id = SheetId::new(2).expect("valid remote sheet ID");
        let mut remote_sheet = Sheet::new(
            remote_sheet_id,
            SheetName::new("RemoteData").expect("valid remote sheet name"),
            SheetVisibility::Visible,
        );
        for (address, value) in [
            ("A1", CellValue::Text("Label".to_owned())),
            ("B1", CellValue::Text("Amount".to_owned())),
            ("A2", CellValue::Text("First".to_owned())),
            ("B2", CellValue::number(4.0).expect("finite number")),
            ("A3", CellValue::Text("Second".to_owned())),
            ("B3", CellValue::number(5.0).expect("finite number")),
        ] {
            remote_sheet
                .insert_cell(
                    CellAddress::from_a1(address).expect("valid remote address"),
                    CellContent::Literal(value),
                )
                .expect("unique remote literal cell");
        }
        remote_sheet.set_tables(vec![
            Table::new(
                TableId::new(6).expect("table ID"),
                TableName::new("Remote").expect("table name"),
                TableName::new("Remote").expect("display name"),
                CellRange::new(
                    CellAddress::from_a1("A1").expect("table start"),
                    CellAddress::from_a1("B3").expect("table end"),
                )
                .expect("table range"),
                1,
                0,
                vec![
                    TableColumn::new(1, "Label", None).expect("column"),
                    TableColumn::new(2, "Amount", None).expect("column"),
                ],
            )
            .expect("valid table"),
        ]);
        let workbook = WorkbookSnapshot::new(
            vec![sheet, remote_sheet],
            DateSystem::Excel1900,
            CalculationHints::default(),
            WorkbookSource::default(),
            Provenance::new(
                ProviderIdentity::new("reference-value-test", "1")
                    .expect("valid provider identity"),
                None,
            ),
        )
        .expect("valid workbook");

        assert!(crate::calculation::scan_formula_capabilities(&workbook).is_supported());
        let calculation =
            crate::calculation::calculate_workbook(&workbook, crate::CalculationOptions::default());
        let number = |address: &str| {
            let id = CalculationCellId::new(
                sheet_id,
                CellAddress::from_a1(address).expect("result address"),
            );
            let Some(CalculationCellResult::Value(CellValue::Number(value))) = calculation.cell(id)
            else {
                panic!(
                    "numeric result expected at {address}, got {:?}",
                    calculation.cell(id)
                );
            };
            value.get()
        };
        for (address, expected) in [
            ("C2", 10.0),
            ("C3", 20.0),
            ("C4", 30.0),
            ("H1", 60.0),
            ("H2", 60.0),
            ("H3", 120.0),
            ("H4", 3.0),
            ("H5", 1.0),
            ("H7", 1.0),
            ("H9", 2.0),
            ("H10", 1.0),
            ("H11", 30.0),
            ("M2", 34.0),
            ("H21", 3.0),
            ("H22", 60.0),
            ("H23", 60.0),
            ("H25", 120.0),
            ("H27", 5.0),
            ("H28", 1.0),
            ("H29", 1.0),
            ("H31", 30.0),
            ("H32", 11.0),
            ("H33", 9.0),
            ("H34", 4.0),
            ("H40", 60.0),
            ("H24", 60.0),
            ("H52", 1.0),
            ("H53", 0.0),
            ("H54", 7.0),
            ("H55", 8.0),
            ("H59", 3.0),
        ] {
            assert_eq!(number(address), expected, "{address}");
        }
        for (address, expected) in [
            ("H12", ExcelError::Name),
            ("H13", ExcelError::Reference),
            ("H14", ExcelError::Value),
            ("M1", ExcelError::Reference),
            ("H15", ExcelError::Null),
            ("H16", ExcelError::Value),
            ("H17", ExcelError::Value),
            ("H18", ExcelError::Reference),
            ("C5", ExcelError::Value),
            ("H6", ExcelError::Reference),
            ("H8", ExcelError::Reference),
            ("H26", ExcelError::Reference),
            ("H35", ExcelError::Value),
            ("H37", ExcelError::Value),
            ("H38", ExcelError::Value),
            ("H41", ExcelError::Reference),
            ("H42", ExcelError::Reference),
            ("H43", ExcelError::Reference),
            ("H44", ExcelError::Reference),
            ("H46", ExcelError::Reference),
            ("H47", ExcelError::Reference),
            ("H48", ExcelError::Reference),
            ("H50", ExcelError::Reference),
            ("H51", ExcelError::Reference),
            ("H56", ExcelError::Reference),
            ("H57", ExcelError::Value),
        ] {
            let id = CalculationCellId::new(
                sheet_id,
                CellAddress::from_a1(address).expect("error result address"),
            );
            assert_eq!(
                calculation.cell(id),
                Some(&CalculationCellResult::Value(CellValue::Error(expected))),
                "{address}"
            );
        }
        for address in ["H19", "H30"] {
            let id = CalculationCellId::new(
                sheet_id,
                CellAddress::from_a1(address).expect("logical result address"),
            );
            assert_eq!(
                calculation.cell(id),
                Some(&CalculationCellResult::Value(CellValue::Logical(true))),
                "{address}"
            );
        }
        for address in ["H20", "H36", "H39", "H45", "H49", "H58"] {
            let id = CalculationCellId::new(
                sheet_id,
                CellAddress::from_a1(address).expect("false logical result address"),
            );
            assert_eq!(
                calculation.cell(id),
                Some(&CalculationCellResult::Value(CellValue::Logical(false))),
                "{address}"
            );
        }

        let limits = crate::CalculationLimits::default()
            .with_max_reference_areas(2)
            .expect("non-zero reference-area limit");
        let limited = crate::calculation::calculate_workbook(
            &workbook,
            crate::CalculationOptions::default().with_limits(limits),
        );
        let id = CalculationCellId::new(
            sheet_id,
            CellAddress::from_a1("H4").expect("limited result address"),
        );
        let Some(CalculationCellResult::Unavailable(issue)) = limited.cell(id) else {
            panic!("three-area reference must exceed a two-area limit");
        };
        assert_eq!(issue.code(), CalculationIssueCode::ResourceLimitExceeded);
        assert_eq!(issue.detail(), Some("max_reference_areas"));
        assert_eq!(issue.limit(), Some(CalculationLimitKind::ReferenceAreas));

        let limits = crate::CalculationLimits::default()
            .with_max_function_iterations(2)
            .expect("non-zero function-iteration limit");
        let limited = crate::calculation::calculate_workbook(
            &workbook,
            crate::CalculationOptions::default().with_limits(limits),
        );
        for (address, expected) in [("H52", 1.0), ("H53", 0.0)] {
            let id = CalculationCellId::new(
                sheet_id,
                CellAddress::from_a1(address).expect("lookahead budget result address"),
            );
            assert_eq!(
                limited.cell(id),
                Some(&CalculationCellResult::Value(
                    CellValue::number(expected).expect("finite lookahead result")
                )),
                "{address}"
            );
        }
        let intersection_id = CalculationCellId::new(
            sheet_id,
            CellAddress::from_a1("H28").expect("intersection result address"),
        );
        let Some(CalculationCellResult::Unavailable(issue)) = limited.cell(intersection_id) else {
            panic!("four pairwise intersection checks must exceed a two-iteration limit");
        };
        assert_eq!(issue.code(), CalculationIssueCode::ResourceLimitExceeded);
        assert_eq!(issue.detail(), Some("max_function_iterations"));
        assert_eq!(
            issue.limit(),
            Some(CalculationLimitKind::FunctionIterations)
        );

        let limits = crate::CalculationLimits::default()
            .with_max_array_cells(3)
            .expect("non-zero array-cell limit");
        let limited = crate::calculation::calculate_workbook(
            &workbook,
            crate::CalculationOptions::default().with_limits(limits),
        );
        for address in ["H31", "H34"] {
            let id = CalculationCellId::new(
                sheet_id,
                CellAddress::from_a1(address).expect("limited result address"),
            );
            let Some(CalculationCellResult::Unavailable(issue)) = limited.cell(id) else {
                panic!(
                    "two individually bounded references must share one cumulative cell budget at {address}"
                );
            };
            assert_eq!(issue.code(), CalculationIssueCode::ResourceLimitExceeded);
            assert_eq!(issue.detail(), Some("max_array_cells"));
            assert_eq!(issue.limit(), Some(CalculationLimitKind::ArrayCells));
        }
        for address in ["H29", "H30"] {
            let id = CalculationCellId::new(
                sheet_id,
                CellAddress::from_a1(address).expect("metadata-only result address"),
            );
            let expected = if address == "H29" {
                CalculationCellResult::Value(
                    CellValue::number(1.0).expect("finite metadata result"),
                )
            } else {
                CalculationCellResult::Value(CellValue::Logical(true))
            };
            assert_eq!(limited.cell(id), Some(&expected), "{address}");
        }

        let limits = crate::CalculationLimits::default()
            .with_max_reference_areas(1)
            .expect("non-zero reference-area limit");
        let limited = crate::calculation::calculate_workbook(
            &workbook,
            crate::CalculationOptions::default().with_limits(limits),
        );
        let id = CalculationCellId::new(
            sheet_id,
            CellAddress::from_a1("H19").expect("ISREF engine-issue address"),
        );
        let Some(CalculationCellResult::Unavailable(issue)) = limited.cell(id) else {
            panic!("ISREF must propagate reference resource limits");
        };
        assert_eq!(issue.code(), CalculationIssueCode::ResourceLimitExceeded);
        assert_eq!(issue.detail(), Some("max_reference_areas"));
        assert_eq!(issue.limit(), Some(CalculationLimitKind::ReferenceAreas));
    }

    fn generated_analysis_workbook() -> WorkbookSnapshot {
        let mut sheet = Sheet::new(
            SheetId::new(1).expect("valid sheet ID"),
            SheetName::new("Calculations").expect("valid sheet name"),
            SheetVisibility::Visible,
        );
        let formula = FormulaCell::new(
            FormulaDialect::ExcelA1,
            FormulaText::from_xlsx("SUM(1,2)").expect("valid formula"),
            SavedResult::Missing,
            FormulaMetadata::Normal,
        );
        sheet
            .insert_cell(
                CellAddress::from_a1("A1").expect("valid cell address"),
                CellContent::Formula(formula),
            )
            .expect("unique formula cell");
        sheet
            .insert_cell(
                CellAddress::from_a1("A2").expect("valid cell address"),
                CellContent::Literal(CellValue::number(1.0).expect("finite number")),
            )
            .expect("unique literal cell");

        WorkbookSnapshot::new(
            vec![sheet],
            DateSystem::Excel1900,
            CalculationHints::default(),
            WorkbookSource::default(),
            Provenance::new(
                ProviderIdentity::new("calculation-unit-test", "1")
                    .expect("valid provider identity"),
                None,
            ),
        )
        .expect("valid generated workbook")
    }
}

#[cfg(test)]
mod area_bvh_tests {
    use super::super::runtime::{CellId, Rect};
    use super::{
        AreaSpatialIndex, IndexedAreaDependency, area_rect_contains, canonical_area_key,
        radix_sort_by_bytes, spatial_area_key,
    };
    use std::collections::BTreeSet;

    const QUERY_SHEET: usize = 0;

    fn rect(row_start: u32, col_start: u32, row_end: u32, col_end: u32, whole_rows: bool) -> Rect {
        Rect {
            sheet: QUERY_SHEET,
            row_start,
            col_start,
            row_end,
            col_end,
            whole_rows,
        }
    }

    fn dependency(rect: Rect, formula: CellId) -> IndexedAreaDependency {
        IndexedAreaDependency { rect, formula }
    }

    fn formula(id: usize) -> CellId {
        (QUERY_SHEET, id as u32, 1)
    }

    fn brute_force(areas: &[IndexedAreaDependency], row: u32, column: u32) -> Vec<CellId> {
        let mut matches: Vec<CellId> = areas
            .iter()
            .filter(|area| area_rect_contains(&area.rect, row, column))
            .map(|area| area.formula)
            .collect();
        matches.sort_unstable();
        matches.dedup();
        matches
    }

    fn build_index(areas: Vec<IndexedAreaDependency>) -> AreaSpatialIndex {
        AreaSpatialIndex::build(areas, &|| false).expect("area index builds")
    }

    fn assert_exact(
        name: &str,
        areas: &[IndexedAreaDependency],
        query_row: u32,
        query_column: u32,
    ) {
        let index = build_index(areas.to_vec());

        let mut got = BTreeSet::new();
        index
            .formulas_for_cell(query_row, query_column, &mut got, &mut || Ok(()))
            .expect("query completes");
        let got = got.into_iter().collect::<Vec<_>>();
        let expected = brute_force(areas, query_row, query_column);
        assert_eq!(got, expected, "{name}: exactness mismatch");
    }

    #[test]
    fn exactness_same_rows_disjoint_columns() {
        let count = 512;
        let mut areas = Vec::with_capacity(count);
        for i in 0..count {
            let column = i as u32 + 1;
            areas.push(dependency(rect(1, column, 100, column, false), formula(i)));
        }
        assert_exact("same-rows-disjoint-columns", &areas, 50, 256);
    }

    #[test]
    fn exactness_same_columns_disjoint_rows() {
        let count = 512;
        let mut areas = Vec::with_capacity(count);
        for i in 0..count {
            let row = i as u32 + 1;
            areas.push(dependency(rect(row, 1, row, 100, false), formula(i)));
        }
        assert_exact("same-columns-disjoint-rows", &areas, 256, 50);
    }

    #[test]
    fn exactness_all_contain_query_point_nested() {
        let count = 512;
        let outer = 600;
        let mut areas = Vec::with_capacity(count);
        for i in 0..count {
            let start = i as u32 + 1;
            areas.push(dependency(
                rect(start, start, outer, outer, false),
                formula(i),
            ));
        }
        assert_exact("all-contain-query-point-nested", &areas, outer, outer);
    }

    #[test]
    fn exactness_full_width_rows_disjoint() {
        let count = 512;
        let max_column = crate::EXCEL_MAX_COLUMNS;
        let mut areas = Vec::with_capacity(count);
        for i in 0..count {
            let row = i as u32 + 1;
            areas.push(dependency(rect(row, 1, row, max_column, false), formula(i)));
        }
        assert_exact("full-width-row-disjoint", &areas, 256, 5000);
    }

    fn xorshift64(state: &mut u64) -> u64 {
        let mut x = *state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        *state = x;
        x
    }

    #[test]
    fn exactness_random_sparse_seed_1515() {
        let count = 1_000;
        let mut state = 1515_u64;
        let mut areas = Vec::with_capacity(count);
        for i in 0..count {
            let row_start = (xorshift64(&mut state) % 1_000_000) as u32 + 1;
            let row_height = (xorshift64(&mut state) % 8) as u32 + 1;
            let col_start = (xorshift64(&mut state) % 16_000) as u32 + 1;
            let col_width = (xorshift64(&mut state) % 8) as u32 + 1;
            areas.push(dependency(
                rect(
                    row_start,
                    col_start,
                    row_start + row_height - 1,
                    col_start + col_width - 1,
                    false,
                ),
                formula(i),
            ));
        }
        let query_row = areas[0].rect.row_start;
        let query_column = areas[0].rect.col_start;
        assert_exact("random-sparse-1515", &areas, query_row, query_column);
    }

    #[test]
    fn whole_rows_rect_matches_all_rows_within_its_declared_columns() {
        let areas = vec![
            dependency(rect(1, 2, crate::EXCEL_MAX_ROWS, 2, true), formula(0)),
            dependency(rect(10, 5, 20, 7, false), formula(1)),
        ];
        let index = build_index(areas.clone());

        let mut got = BTreeSet::new();
        index
            .formulas_for_cell(500_000, 2, &mut got, &mut || Ok(()))
            .expect("whole-row query completes");
        assert_eq!(got.into_iter().collect::<Vec<_>>(), vec![formula(0)]);

        let mut got = BTreeSet::new();
        index
            .formulas_for_cell(500_000, 3, &mut got, &mut || Ok(()))
            .expect("disjoint whole-row query completes");
        assert!(got.is_empty());
    }

    #[test]
    fn radix_sort_matches_a_stable_sort_by_its_key() {
        // A fixed pseudo-random spread of rectangles with repeated keys, so equal keys must keep
        // their order and some key bytes are shared by every value.
        let mut state = 0x2545_f491_u32;
        let mut next = |bound: u32| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state % bound + 1
        };
        let areas = (0..3_000)
            .map(|id| {
                let (row, column) = (next(2_000), next(300));
                dependency(rect(row, column, row + next(5), column, false), formula(id))
            })
            .collect::<Vec<_>>();
        let ids = |areas: &[IndexedAreaDependency]| {
            areas.iter().map(|area| area.formula).collect::<Vec<_>>()
        };

        let mut expected = areas.clone();
        expected.sort_by_key(canonical_area_key);
        let mut sorted = areas.clone();
        radix_sort_by_bytes(&mut sorted, canonical_area_key, &|| false).expect("not cancelled");
        assert_eq!(ids(&sorted), ids(&expected));

        let mut expected = areas.clone();
        expected.sort_by_key(spatial_area_key);
        let mut sorted = areas;
        radix_sort_by_bytes(
            &mut sorted,
            |area| spatial_area_key(area).to_be_bytes(),
            &|| false,
        )
        .expect("not cancelled");
        assert_eq!(ids(&sorted), ids(&expected));
    }

    #[test]
    fn duplicate_rectangles_are_deduplicated() {
        let first = dependency(rect(1, 1, 10, 10, false), formula(0));
        let second = dependency(rect(20, 20, 30, 30, false), formula(1));
        let index = build_index(vec![
            first.clone(),
            second.clone(),
            first.clone(),
            second,
            first,
        ]);
        let mut formulas = BTreeSet::new();
        index
            .formulas_for_cell(5, 5, &mut formulas, &mut || Ok(()))
            .expect("deduplicated query completes");
        assert_eq!(formulas.into_iter().collect::<Vec<_>>(), vec![formula(0)]);
    }

    #[test]
    fn mid_sort_cancellation_is_observed() {
        use std::cell::Cell;

        let areas = (0..1_024)
            .map(|index| {
                dependency(
                    rect(1, index + 1, 10, index + 1, false),
                    formula(index as usize),
                )
            })
            .collect();
        let polls = Cell::new(0_u32);
        let result = AreaSpatialIndex::build(areas, &|| {
            let next = polls.get() + 1;
            polls.set(next);
            next >= 4
        });
        assert!(result.is_err());
        assert_eq!(
            polls.get(),
            4,
            "cancellation occurred after 256 drain items"
        );
    }
}

/// Text built from parts under the calculated text limit, which counts its UTF-16 length as it
/// grows so that each part is counted once.
#[derive(Debug, Default)]
pub(super) struct BoundedText {
    text: String,
    length: usize,
}

impl BoundedText {
    /// Appends `part`, or fails when the text would pass the calculated text limit.
    pub(super) fn push(&mut self, engine: &Engine<'_>, part: &str) -> Result<(), ErrorKind> {
        let length = self
            .length
            .checked_add(text_length(part))
            .ok_or(ErrorKind::ResourceLimit(CalculationLimitKind::TextLength))?;
        engine.ensure_text_length(length)?;
        self.text.push_str(part);
        self.length = length;
        Ok(())
    }

    pub(super) fn into_string(self) -> String {
        self.text
    }
}
