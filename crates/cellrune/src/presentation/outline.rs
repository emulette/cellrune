//! Hidden columns and the outline groups of rows and columns, kept with presentation state.

use std::collections::BTreeMap;

use super::DocumentPresentation;
use super::sheet_format::SheetFormats;
use crate::grid::{GridAxis, GridEdit};
use crate::{Column, EXCEL_MAX_COLUMNS, Row, SheetId, ValidationError};

/// The deepest outline level Excel nests.
const MAX_OUTLINE_LEVEL: u8 = 7;

/// A line's place in the sheet's outline: its group level, from 0 (no group) through 7, and
/// whether the groups it summarizes are collapsed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Outline {
    level: u8,
    collapsed: bool,
}

impl Outline {
    /// Creates an outline state.
    ///
    /// # Errors
    ///
    /// Returns [`ValidationError::FormatValueOutOfRange`] for a level above 7.
    pub fn new(level: u8, collapsed: bool) -> Result<Self, ValidationError> {
        if level > MAX_OUTLINE_LEVEL {
            return Err(ValidationError::FormatValueOutOfRange {
                property: "outline_level",
                value: level.to_string(),
            });
        }
        Ok(Self { level, collapsed })
    }

    /// Returns the group level, 0 for a line in no group.
    pub const fn level(self) -> u8 {
        self.level
    }

    /// Returns whether the groups this line summarizes are collapsed.
    pub const fn collapsed(self) -> bool {
        self.collapsed
    }

    const fn is_default(self) -> bool {
        self.level == 0 && !self.collapsed
    }
}

/// One span of columns that are hidden or carry an outline state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ColumnOutline {
    first: Column,
    last: Column,
    hidden: bool,
    outline: Outline,
}

impl ColumnOutline {
    /// Returns the first column of the span.
    pub const fn first(&self) -> Column {
        self.first
    }

    /// Returns the last column of the span.
    pub const fn last(&self) -> Column {
        self.last
    }

    /// Returns whether the columns are hidden.
    pub const fn hidden(&self) -> bool {
        self.hidden
    }

    /// Returns the columns' outline state.
    pub const fn outline(&self) -> Outline {
        self.outline
    }
}

/// The hidden flag and outline state of every column, index 0 unused.
type ColumnStates = Vec<(bool, Outline)>;

fn column_states(spans: &[ColumnOutline]) -> ColumnStates {
    let mut states = vec![(false, Outline::default()); EXCEL_MAX_COLUMNS as usize + 1];
    for span in spans {
        for column in span.first.get()..=span.last.get() {
            states[column as usize] = (span.hidden, span.outline);
        }
    }
    states
}

fn column_spans(states: &ColumnStates) -> Vec<ColumnOutline> {
    let mut spans = Vec::<ColumnOutline>::new();
    for (column, (hidden, outline)) in states.iter().enumerate().skip(1) {
        if !hidden && outline.is_default() {
            continue;
        }
        let Ok(column) = Column::new(column as u32) else {
            continue;
        };
        match spans.last_mut() {
            Some(span)
                if span.hidden == *hidden
                    && span.outline == *outline
                    && span.last.get() + 1 == column.get() =>
            {
                span.last = column;
            }
            _ => spans.push(ColumnOutline {
                first: column,
                last: column,
                hidden: *hidden,
                outline: *outline,
            }),
        }
    }
    spans
}

impl SheetFormats {
    /// Moves column and row outlines through a structural edit. Columns an insertion adds take
    /// the outline level of the column before them, as Excel does, but not its hidden or collapsed
    /// flag; rows an insertion adds take nothing.
    pub(super) fn apply_grid_edit_to_outlines(&mut self, edit: GridEdit) {
        match edit.line_axis() {
            Some(GridAxis::Rows) => {
                self.row_outlines = self
                    .row_outlines
                    .iter()
                    .filter_map(|(row, outline)| {
                        Some((Row::new(edit.map_line(row.get())?).ok()?, *outline))
                    })
                    .collect();
            }
            Some(GridAxis::Columns) if !self.column_outlines.is_empty() => {
                let states = column_states(&self.column_outlines);
                let mut moved = vec![(false, Outline::default()); states.len()];
                for (column, state) in states.iter().enumerate().skip(1) {
                    if let Some(target) = edit.map_line(column as u32) {
                        moved[target as usize] = *state;
                    }
                }
                if let GridEdit::Insert { at, count, .. } = edit
                    && at > 1
                {
                    let level = states[at as usize - 1].1.level;
                    for line in at..at + count {
                        moved[line as usize] = (
                            false,
                            Outline {
                                level,
                                collapsed: false,
                            },
                        );
                    }
                }
                self.column_outlines = column_spans(&moved);
            }
            _ => {}
        }
    }
}

impl DocumentPresentation {
    /// Returns the sheet's columns that are hidden or carry an outline state, as sorted,
    /// non-overlapping spans.
    pub fn column_outlines(&self, sheet_id: SheetId) -> &[ColumnOutline] {
        self.formats
            .get(&sheet_id)
            .map_or(&[], |formats| formats.column_outlines.as_slice())
    }

    /// Returns whether the sheet hides `column`.
    pub fn is_column_hidden(&self, sheet_id: SheetId, column: Column) -> bool {
        self.column_outline_span(sheet_id, column)
            .is_some_and(|span| span.hidden)
    }

    /// Returns the outline state of one column.
    pub fn column_outline(&self, sheet_id: SheetId, column: Column) -> Outline {
        self.column_outline_span(sheet_id, column)
            .map_or_else(Outline::default, |span| span.outline)
    }

    /// Returns the outline state of one row.
    pub fn row_outline(&self, sheet_id: SheetId, row: Row) -> Outline {
        self.formats
            .get(&sheet_id)
            .and_then(|formats| formats.row_outlines.get(&row))
            .copied()
            .unwrap_or_default()
    }

    /// Returns the rows that carry an outline state, in row order.
    pub fn row_outlines(&self, sheet_id: SheetId) -> impl Iterator<Item = (Row, Outline)> + '_ {
        self.formats
            .get(&sheet_id)
            .into_iter()
            .flat_map(|formats| formats.row_outlines.iter())
            .map(|(row, outline)| (*row, *outline))
    }

    fn column_outline_span(&self, sheet_id: SheetId, column: Column) -> Option<&ColumnOutline> {
        self.column_outlines(sheet_id)
            .iter()
            .find(|span| span.first <= column && column <= span.last)
    }

    pub(crate) fn source_column_outline(
        &mut self,
        sheet_id: SheetId,
        (first, last): (Column, Column),
        hidden: bool,
        outline: Outline,
    ) {
        let formats = std::sync::Arc::make_mut(self.formats.entry(sheet_id).or_default());
        let mut states = column_states(&formats.column_outlines);
        for column in first.get()..=last.get() {
            states[column as usize] = (hidden, outline);
        }
        formats.column_outlines = column_spans(&states);
    }

    pub(crate) fn source_row_outline(&mut self, sheet_id: SheetId, row: Row, outline: Outline) {
        if !outline.is_default() {
            std::sync::Arc::make_mut(self.formats.entry(sheet_id).or_default())
                .row_outlines
                .insert(row, outline);
        }
    }

    /// Hides or shows `first..=last`, and reports whether anything changed.
    pub(crate) fn set_columns_hidden(
        &mut self,
        sheet_id: SheetId,
        (first, last): (Column, Column),
        hidden: bool,
    ) -> Result<bool, ValidationError> {
        self.edit_column_states(sheet_id, (first, last), |state| state.0 = hidden)
    }

    /// Gives `first..=last` the outline state `outline`, and reports whether anything changed.
    pub(crate) fn set_column_outline(
        &mut self,
        sheet_id: SheetId,
        (first, last): (Column, Column),
        outline: Outline,
    ) -> Result<bool, ValidationError> {
        self.edit_column_states(sheet_id, (first, last), |state| state.1 = outline)
    }

    /// Gives `first..=last` the outline state `outline`, and reports whether anything changed.
    pub(crate) fn set_row_outline(
        &mut self,
        sheet_id: SheetId,
        (first, last): (Row, Row),
        outline: Outline,
    ) -> Result<bool, ValidationError> {
        if first > last {
            return Err(ValidationError::RangeStartAfterEnd);
        }
        let mut outlines = self
            .formats
            .get(&sheet_id)
            .map(|formats| formats.row_outlines.clone())
            .unwrap_or_default();
        let lines = first.get()..=last.get();
        outlines.retain(|row, _| !lines.contains(&row.get()));
        if !outline.is_default() {
            for line in lines {
                outlines.insert(Row::new(line)?, outline);
            }
        }
        if outlines.iter().eq(self.row_outline_map(sheet_id).iter()) {
            return Ok(false);
        }
        self.advance_revision()?;
        self.edit_sheet_formats(sheet_id, |formats| formats.row_outlines = outlines);
        Ok(true)
    }

    fn row_outline_map(&self, sheet_id: SheetId) -> BTreeMap<Row, Outline> {
        self.formats
            .get(&sheet_id)
            .map(|formats| formats.row_outlines.clone())
            .unwrap_or_default()
    }

    fn edit_column_states(
        &mut self,
        sheet_id: SheetId,
        (first, last): (Column, Column),
        edit: impl Fn(&mut (bool, Outline)),
    ) -> Result<bool, ValidationError> {
        if first > last {
            return Err(ValidationError::RangeStartAfterEnd);
        }
        let mut states = column_states(self.column_outlines(sheet_id));
        for column in first.get()..=last.get() {
            edit(&mut states[column as usize]);
        }
        let spans = column_spans(&states);
        if spans == self.column_outlines(sheet_id) {
            return Ok(false);
        }
        self.advance_revision()?;
        self.edit_sheet_formats(sheet_id, |formats| formats.column_outlines = spans);
        Ok(true)
    }
}
