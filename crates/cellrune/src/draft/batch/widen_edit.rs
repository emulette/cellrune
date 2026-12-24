use super::table_edit::{ranges_overlap, table_header_edit_error};
use crate::grid::subtract;
use crate::{
    Cell, CellAddress, CellContent, CellRange, CellValue, Column, Sheet, Table, TableColumn,
    TableColumnName, ValidationError, case_insensitive_eq,
};

/// Widens one table by columns.
///
/// Each new column is named by the text constant in its header cell and has no calculated
/// column formula. Its totals-row cell, when the table has one, must be empty. `range` has the rows
/// of the table's range and contains it, and the table is a worksheet table with one header row.
pub(super) fn widen_table_columns(
    sheet: &mut Sheet,
    table_index: usize,
    range: CellRange,
) -> Result<(), ValidationError> {
    let table = &sheet.tables()[table_index];
    let table_id = table.id();
    if let Some(other) = sheet
        .tables()
        .iter()
        .find(|other| other.id() != table_id && ranges_overlap(range, other.range()))
    {
        return Err(ValidationError::OverlappingTables {
            sheet_id: sheet.id().get(),
            first_table_id: table_id.get().min(other.id().get()),
            second_table_id: table_id.get().max(other.id().get()),
        });
    }
    if sheet
        .auto_filter()
        .is_some_and(|filter| ranges_overlap(range, filter.range()))
    {
        return Err(ValidationError::SheetAutoFilterOverlapsTable {
            sheet_id: sheet.id().get(),
            table_id: table_id.get(),
        });
    }
    validate_added_columns(sheet, table.range(), range)?;
    let columns = widened_columns(sheet, table, range)?;
    sheet.tables_mut()[table_index].widen_columns(range, columns);
    Ok(())
}

/// Rejects new columns that overlap a merged range, a legacy array formula, or a declared spill
/// range. Content already inside the current range is the source's and stays accepted.
fn validate_added_columns(
    sheet: &Sheet,
    current: CellRange,
    range: CellRange,
) -> Result<(), ValidationError> {
    for added in subtract(range, current) {
        if let Some(blocking) = sheet
            .merged_ranges()
            .iter()
            .chain(sheet.array_formula_ranges().values())
            .find(|blocking| ranges_overlap(added, **blocking))
        {
            return Err(ValidationError::TableRangeOverlap {
                sheet_id: sheet.id().get(),
                row: blocking.start().row().get(),
                column: blocking.start().column().get(),
            });
        }
    }
    Ok(())
}

/// Returns every column of the widened table in column order, allocating new column IDs after
/// the largest existing one.
fn widened_columns(
    sheet: &Sheet,
    table: &Table,
    range: CellRange,
) -> Result<Vec<TableColumn>, ValidationError> {
    let current = table.range();
    let mut names = table
        .columns()
        .iter()
        .map(|column| column.name().to_owned())
        .collect::<Vec<_>>();
    let mut last_id = table
        .columns()
        .iter()
        .map(TableColumn::id)
        .max()
        .unwrap_or(0);
    let mut columns = Vec::with_capacity(names.len());
    for index in range.start().column().get()..=range.end().column().get() {
        let column = Column::new(index).expect("validated table range column");
        if column == current.start().column() {
            columns.extend(table.columns().iter().cloned());
        }
        if column >= current.start().column() && column <= current.end().column() {
            continue;
        }
        let header = CellAddress::new(range.start().row(), column);
        let content = sheet.cell(header).map(Cell::content);
        let name = match content {
            Some(CellContent::Literal(CellValue::Text(text))) => {
                TableColumnName::new(text.as_str())?
            }
            None | Some(CellContent::Literal(CellValue::Blank)) => {
                return Err(ValidationError::TableColumnNameEmpty);
            }
            Some(_) => return Err(table_header_edit_error(table.id(), header, false)),
        };
        if names
            .iter()
            .any(|existing| case_insensitive_eq(existing, name.as_str()))
        {
            return Err(ValidationError::DuplicateTableColumnName {
                name: name.as_str().to_owned(),
            });
        }
        if table.totals_row_count() == 1 {
            let totals = CellAddress::new(range.end().row(), column);
            if !matches!(
                sheet.cell(totals).map(Cell::content),
                None | Some(CellContent::Literal(CellValue::Blank))
            ) {
                return Err(ValidationError::TableTotalsCellOccupied {
                    table_id: table.id().get(),
                    row: totals.row().get(),
                    column: totals.column().get(),
                });
            }
        }
        last_id =
            last_id
                .checked_add(1)
                .ok_or(ValidationError::UnsupportedTableAuthoringMetadata {
                    table_id: table.id().get(),
                })?;
        columns.push(TableColumn::new(last_id, name.as_str(), None)?);
        names.push(name.as_str().to_owned());
    }
    Ok(columns)
}

#[cfg(test)]
#[path = "widen_edit_tests.rs"]
mod tests;
