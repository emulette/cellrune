//! The cell edits a range clear makes.

use std::collections::BTreeSet;

use super::super::format::{effective_cell_format, source_style_index};
use super::super::{DraftCellMutationStore, SourceCells};
use super::WorkbookChange;
use crate::{
    CellAddress, CellFormatEdit, CellRange, ClearedContent, DocumentPresentation, Fill,
    NumberFormat, Sheet,
};

/// What clearing a range makes: the cell edits, applied in order as the batch's own, the empty
/// positions that take the default style over their row's and column's, and those that keep the
/// style and number format of the cell cleared there.
#[derive(Debug, Default)]
pub(super) struct RangeClear {
    pub(super) changes: Vec<WorkbookChange>,
    pub(super) default_styled: Vec<CellAddress>,
    pub(super) kept_styles: Vec<KeptStyle>,
}

/// The style a cleared cell leaves at its position: its source style index with that style's
/// number format, and the cell's own number format.
#[derive(Debug)]
pub(super) struct KeptStyle {
    pub(super) address: CellAddress,
    pub(super) index: usize,
    pub(super) index_number_format: NumberFormat,
    pub(super) number_format: NumberFormat,
}

/// Returns the edits that clear `content` from the cells of `range` on `sheet`, as Excel's Clear
/// commands do: a [`WorkbookChange::ClearCell`] for each sparse cell, which clearing only the
/// contents follows by keeping the cell's style and number format at its position, and for each
/// position carrying a format of its own, the default style's cell format and, for a cell
/// keeping its value, the default style's number format.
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
    if !content.clears_formats() {
        clear.kept_styles = cells
            .iter()
            .filter_map(|address| kept_style(sheet, (source, mutations), *address))
            .collect();
    }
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

/// Returns the style the cell at `address` leaves when its contents are cleared, or `None` when
/// the position already gives a cell written there the same style and number format.
fn kept_style(
    sheet: &Sheet,
    (source, mutations): (SourceCells<'_>, &DraftCellMutationStore),
    address: CellAddress,
) -> Option<KeptStyle> {
    let number_format = sheet.cell(address)?.number_format().clone();
    let index = source_style_index(sheet, source, mutations, address);
    let position = sheet.new_cell_styles().style(address);
    let (position_index, position_number_format) = position.map_or_else(
        || (0, sheet.new_cell_styles().default_number_format()),
        |(index, number_format)| (index, number_format.clone()),
    );
    if index == position_index && number_format == position_number_format {
        return None;
    }
    // A cell keeping its source style shows that style's number format in the source.
    let index_number_format = match source.cell(sheet.id(), address) {
        Some(source_cell) if index != position_index => source_cell.number_format().clone(),
        _ => position_number_format,
    };
    Some(KeptStyle {
        address,
        index,
        index_number_format,
        number_format,
    })
}
