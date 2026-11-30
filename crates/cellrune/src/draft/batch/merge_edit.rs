//! Merging and unmerging a sheet's cells.

use super::WorkbookChange;
use super::table_edit::ranges_overlap;
use crate::{Cell, CellRange, Sheet, Table, ValidationError};

/// Merges `range` on `sheet` and returns the clears of every cell but its top-left one, which the
/// batch applies next. A single cell merges into nothing.
///
/// # Errors
///
/// Returns [`ValidationError::MergedRangeOverlap`] when `range` overlaps a merged range, a
/// table, a legacy array or data-table formula, or a dynamic array's spill range.
pub(super) fn merge_cells(
    sheet: &mut Sheet,
    range: CellRange,
) -> Result<Vec<WorkbookChange>, ValidationError> {
    if range.height() == 1 && range.width() == 1 {
        return Ok(Vec::new());
    }
    if let Some(blocking) = sheet
        .merged_ranges()
        .iter()
        .copied()
        .chain(sheet.tables().iter().map(Table::range))
        .chain(sheet.array_formula_ranges().values().copied())
        .find(|blocking| ranges_overlap(range, *blocking))
    {
        return Err(ValidationError::MergedRangeOverlap {
            sheet_id: sheet.id().get(),
            row: blocking.start().row().get(),
            column: blocking.start().column().get(),
        });
    }
    let (start, end) = (range.start(), range.end());
    let clears = sheet
        .cells_in(
            start.row().get()..=end.row().get(),
            start.column().get()..=end.column().get(),
        )
        .map(Cell::address)
        .filter(|address| *address != start)
        .map(|address| WorkbookChange::clear_cell(sheet.id(), address))
        .collect();
    let mut merged = sheet.merged_ranges().to_vec();
    merged.push(range);
    merged.sort_by_key(|range| (range.start(), range.end()));
    sheet.set_merged_ranges(merged);
    Ok(clears)
}

/// Unmerges every merged range on `sheet` that overlaps `range`. Returns whether one did.
pub(super) fn unmerge_cells(sheet: &mut Sheet, range: CellRange) -> bool {
    let kept = sheet
        .merged_ranges()
        .iter()
        .copied()
        .filter(|merged| !ranges_overlap(range, *merged))
        .collect::<Vec<_>>();
    if kept.len() == sheet.merged_ranges().len() {
        return false;
    }
    sheet.set_merged_ranges(kept);
    true
}
