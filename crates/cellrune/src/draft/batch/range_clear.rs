//! The cell edits a range clear makes.

use std::collections::BTreeSet;

use super::super::format::effective_cell_format;
use super::super::{DraftCellMutationStore, SourceCells};
use super::WorkbookChange;
use crate::{
    CellAddress, CellFormatEdit, CellRange, ClearedContent, DocumentPresentation, Fill, Sheet,
};

/// What clearing a range makes: the cell edits, applied in order as the batch's own, and the
/// empty positions that take the default style over their row's and column's.
#[derive(Debug, Default)]
pub(super) struct RangeClear {
    pub(super) changes: Vec<WorkbookChange>,
    pub(super) default_styled: Vec<CellAddress>,
}

/// Returns the edits that clear `content` from the cells of `range` on `sheet`, as Excel's Clear
/// commands do: a [`WorkbookChange::ClearCell`] for each sparse cell, and for each position
/// carrying a format of its own, the default style's cell format and, for a cell keeping its
/// value, the default style's number format.
pub(super) fn clear_range(
    sheet: &Sheet,
    presentation: &DocumentPresentation,
    (source, mutations): (SourceCells<'_>, &DraftCellMutationStore),
    range: CellRange,
    content: ClearedContent,
) -> RangeClear {
    let (start, end) = (range.start(), range.end());
    let rows = start.row().get()..=end.row().get();
    let columns = start.column().get()..=end.column().get();
    let cells = sheet
        .cells_in(rows, columns)
        .map(crate::Cell::address)
        .collect::<Vec<_>>();
    let mut clear = RangeClear::default();
    if content.clears_contents() {
        clear.changes.extend(
            cells
                .iter()
                .map(|address| WorkbookChange::clear_cell(sheet.id(), *address)),
        );
    }
    if !content.clears_formats() {
        return clear;
    }
    let default = presentation.style_format(0);
    let default_number_format = sheet.new_cell_styles().default_number_format();
    let positions = cells
        .iter()
        .copied()
        .chain(sheet.new_cell_styles().styled_positions())
        .chain(
            presentation
                .edited_cell_formats(sheet.id())
                .map(|(address, _)| address),
        )
        .filter(|address| range.contains(*address))
        .collect::<BTreeSet<_>>();
    for address in positions {
        let keeps_value = !content.clears_contents() && sheet.cell(address).is_some();
        if keeps_value
            && sheet
                .cell(address)
                .is_some_and(|cell| *cell.number_format() != default_number_format)
        {
            clear.changes.push(WorkbookChange::set_cell_number_format(
                sheet.id(),
                address,
                default_number_format.clone(),
            ));
        }
        if !keeps_value {
            clear.default_styled.push(address);
        }
        let Fill::Pattern(fill) = default.fill() else {
            continue;
        };
        if effective_cell_format(presentation, sheet, source, mutations, address) != default {
            clear.changes.push(WorkbookChange::set_cell_format(
                sheet.id(),
                address,
                CellFormatEdit::new()
                    .with_font(default.font().clone())
                    .with_fill(fill)
                    .with_border(default.border())
                    .with_alignment(default.alignment()),
            ));
        }
    }
    clear
}
