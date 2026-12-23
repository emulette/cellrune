use crate::{
    CalculationHints, CellAddress, CellFormatEdit, CellRange, CellValue, Color, Column, Comment,
    DataValidation, DateSystem, DefinedName, DefinedNameScope, FormulaText, FrozenPane, Hyperlink,
    NumberFormat, Outline, PhoneticRun, PhoneticWriteOptions, Row, SheetId, SheetName,
    SheetVisibility, TableColumnId, TableColumnName, TableId, TableName, ValidationError,
};

/// What [`WorkbookChange::ClearRange`] takes out of the cells of its range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ClearedContent {
    /// Values and formulas; each cleared cell's formats stay.
    Contents,
    /// Number formats and cell formats.
    Formats,
    /// Contents and formats.
    All,
}

impl ClearedContent {
    /// Reports whether the clear removes the cells' values and formulas.
    pub const fn clears_contents(self) -> bool {
        matches!(self, Self::Contents | Self::All)
    }

    /// Reports whether the clear gives the cells the default style.
    pub const fn clears_formats(self) -> bool {
        matches!(self, Self::Formats | Self::All)
    }
}

/// One validated workbook mutation in an atomic [`EditBatch`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum WorkbookChange {
    /// Sets a literal value, or clears the sparse cell when the value is blank.
    ///
    /// Text written to a table's header cell renames its column; another value there fails with
    /// [`crate::ValidationError::TableHeaderRequiresText`], and a blank one with
    /// [`crate::ValidationError::TableColumnNameEmpty`]. A different value over text with phonetics
    /// fails with [`crate::ValidationError::AnnotatedTextReplacementRequired`] until
    /// [`Self::ClearPhonetics`] removes them; a blank value removes them itself. A cell of a legacy
    /// array formula other than its anchor fails with
    /// [`crate::ValidationError::ArrayFormulaPartEdit`].
    SetCellValue {
        /// Target sheet.
        sheet_id: SheetId,
        /// Target address.
        address: CellAddress,
        /// New typed value.
        value: CellValue,
    },
    /// Sets a normal formula with no trusted saved result.
    ///
    /// Fails on a table's header cell, on text with phonetics, and on part of a legacy array
    /// formula, with the errors of [`Self::SetCellValue`], and for a formula that does not parse
    /// with [`crate::ValidationError::FormulaSyntaxInvalid`].
    SetCellFormula {
        /// Target sheet.
        sheet_id: SheetId,
        /// Target address.
        address: CellAddress,
        /// Formula text without a leading equals sign.
        formula: FormulaText,
    },
    /// Sets a dynamic-array formula and its optional declared spill range. Fails where
    /// [`Self::SetCellFormula`] fails.
    ///
    /// A draft opened from a document cannot save a dynamic formula it added or replaced.
    SetCellDynamicFormula {
        /// Target sheet.
        sheet_id: SheetId,
        /// Anchor address.
        address: CellAddress,
        /// Formula text without a leading equals sign.
        formula: FormulaText,
        /// Optional producer-declared spill range.
        range: Option<CellRange>,
    },
    /// Removes one sparse cell with its phonetics.
    ///
    /// Fails on a table's header cell with [`crate::ValidationError::TableColumnNameEmpty`] and on
    /// part of a legacy array formula with [`crate::ValidationError::ArrayFormulaPartEdit`].
    ClearCell {
        /// Target sheet.
        sheet_id: SheetId,
        /// Target address.
        address: CellAddress,
    },
    /// Clears the contents, the formats, or both of every cell in a range.
    ///
    /// Clearing contents removes the values and formulas of the range as Excel's Clear Contents
    /// does: each sparse cell goes as [`Self::ClearCell`] removes it, failing where that fails, as
    /// on part of an array formula, and its position keeps the cell's style and number format,
    /// which a value written there later takes. Clearing formats gives each cell
    /// of the range that carries a format of its own the workbook's default style: its font,
    /// fill, border, and alignment, and, for a cell holding a value, its number format. Row and
    /// column styles stay.
    ClearRange {
        /// Target sheet.
        sheet_id: SheetId,
        /// Cleared cells.
        range: CellRange,
        /// What the clear takes out.
        content: ClearedContent,
    },
    /// Merges the cells of a range, as Excel's Merge Cells does: every cell but the top-left one
    /// is cleared as [`Self::ClearCell`] clears it. Fails where the range overlaps a merged range,
    /// a table, a legacy array or data-table formula, or a dynamic array's spill range. Merging a
    /// single cell changes nothing.
    MergeCells {
        /// Target sheet.
        sheet_id: SheetId,
        /// Merged cells.
        range: CellRange,
    },
    /// Unmerges every merged range that overlaps a range, leaving the cells as they are.
    UnmergeCells {
        /// Target sheet.
        sheet_id: SheetId,
        /// Cells whose merged ranges are unmerged.
        range: CellRange,
    },
    /// Replaces the number format of an existing sparse cell.
    SetCellNumberFormat {
        /// Target sheet.
        sheet_id: SheetId,
        /// Target address.
        address: CellAddress,
        /// New number format.
        number_format: NumberFormat,
    },
    /// Adds one visible empty sheet.
    AddSheet {
        /// New unique sheet name.
        name: SheetName,
    },
    /// Renames a sheet and rewrites matching references in formulas, defined names, data validation
    /// rules, and internal hyperlink locations. A rule formula or location that does not parse
    /// keeps its text.
    RenameSheet {
        /// Target sheet.
        sheet_id: SheetId,
        /// New unique sheet name.
        name: SheetName,
    },
    /// Deletes a sheet, the names scoped to it, and its tables, turning references to them in the
    /// remaining formulas and names into `#REF!`. The last visible sheet fails with
    /// [`crate::ValidationError::LastVisibleSheet`].
    ///
    /// A deleted end of a 3-D reference moves to the nearest remaining worksheet toward the other
    /// end. `INDIRECT` text and references to other workbooks keep their text.
    DeleteSheet {
        /// Target sheet.
        sheet_id: SheetId,
    },
    /// Moves a tab to another position of the tab order, which counts chartsheets and other tabs
    /// that are not worksheets.
    ///
    /// The tab keeps its ID, its scoped names follow it, and the active sheet stays the same sheet.
    /// A 3-D reference's tabs follow tab order, so it gains or loses the tabs moved across its
    /// ends and keeps its text, unless the move puts its ends out of order: the moved end then
    /// becomes its neighbour inside the old span, as Excel does.
    ///
    /// A position past the last tab fails with
    /// [`crate::ValidationError::SheetPositionOutOfRange`].
    MoveSheet {
        /// Target tab.
        sheet_id: SheetId,
        /// Zero-based tab position the tab takes, counted after the move.
        position: usize,
    },
    /// Copies a worksheet to a tab position, as Excel's Move or Copy does within a workbook.
    ///
    /// The copy takes the next sheet ID and the name `Name (2)`, or the next free number. In its
    /// formulas, a reference to the source sheet names the copy, while other sheets' and 3-D
    /// references keep their text. Its tables take new IDs and names, its source's scoped names
    /// are copied to it, and each workbook name that reads the source sheet becomes a name of the
    /// copy too.
    CopySheet {
        /// Source worksheet.
        sheet_id: SheetId,
        /// Zero-based tab position the copy takes, counted after the copy.
        position: usize,
    },
    /// Adds a worksheet read from another workbook at a tab position, with its tables and names,
    /// as Excel copies a sheet into another workbook. Reports a topology change.
    ///
    /// The sheet and its tables keep their names unless the workbook has them, and then take the
    /// names [`Self::CopySheet`] gives. Workbooks with different date systems fail with
    /// [`crate::ValidationError::SheetImportUnsupported`].
    ImportSheet {
        /// The sheet read with [`crate::ImportedSheet::from_draft`].
        sheet: crate::ImportedSheet,
        /// Zero-based tab position the sheet takes, counted after the import.
        position: usize,
    },
    /// Changes sheet visibility while retaining at least one visible sheet.
    SetSheetVisibility {
        /// Target sheet.
        sheet_id: SheetId,
        /// New visibility.
        visibility: SheetVisibility,
    },
    /// Adds or replaces a defined name.
    ///
    /// A new name fails with [`crate::ValidationError::DefinedNameSyntaxInvalid`] unless it starts
    /// with a letter, underscore, or backslash, holds no other ASCII characters than letters,
    /// digits, `.`, `_`, `\`, and `?`, and does not read as a cell reference, a logical value, or
    /// another expression. Built-in `_xlnm.` names are accepted. A formula that does not parse
    /// fails with [`crate::ValidationError::FormulaSyntaxInvalid`], unless the name already has it.
    SetDefinedName {
        /// Complete validated name definition.
        defined_name: DefinedName,
    },
    /// Removes a defined name using case-insensitive identity.
    RemoveDefinedName {
        /// Workbook or sheet scope.
        scope: DefinedNameScope,
        /// Name to remove.
        name: Box<str>,
    },
    /// Renames a defined name and rewrites the references that resolve to it in cell formulas,
    /// defined names, table formulas, and data validation formulas.
    ///
    /// A use resolves to a sheet's own name on that sheet or qualified with it, else to the
    /// workbook name, so only those uses are rewritten; `INDIRECT` text and other workbooks'
    /// names keep their text.
    ///
    /// The new name follows the rules of [`Self::SetDefinedName`]. A name taken in the same scope
    /// fails with [`crate::ValidationError::DuplicateDefinedName`], and one that a name of the other
    /// scope would take uses from fails with
    /// [`crate::ValidationError::DefinedNameRenameShadowed`].
    RenameDefinedName {
        /// Workbook or sheet scope of the renamed name.
        scope: DefinedNameScope,
        /// Current name, matched case-insensitively.
        name: Box<str>,
        /// New name.
        new_name: Box<str>,
    },
    /// Changes the workbook date system.
    SetDateSystem {
        /// New date system.
        date_system: DateSystem,
    },
    /// Changes calculation metadata without initiating calculation.
    SetCalculationHints {
        /// New calculation hints.
        calculation_hints: CalculationHints,
    },
    /// Renames a table while retaining its stable identifier, and rewrites every structured
    /// reference to it.
    RenameTable {
        /// Target table.
        table_id: TableId,
        /// New programmatic and display name.
        new_display_name: TableName,
    },
    /// Renames one table column while retaining its stable identifier, and rewrites its header cell
    /// and every structured reference to it.
    RenameTableColumn {
        /// Target table.
        table_id: TableId,
        /// Target column.
        column_id: TableColumnId,
        /// New column name.
        new_name: TableColumnName,
    },
    /// Changes only the inclusive data-body row range of one table.
    ResizeTableRows {
        /// Target table.
        table_id: TableId,
        /// First one-based data-body row.
        first_data_row: Row,
        /// Last one-based data-body row.
        last_data_row: Row,
    },
    /// Creates a table over a range whose first row is its header, as Excel's Format as Table
    /// does.
    ///
    /// Each text header cell names its column, and a blank one is named `Column` and its position,
    /// which the cell then holds. The table gets the next free table ID, a filter over its range,
    /// Excel's default style, and `name`, or by default `Table` and the number after the
    /// workbook's table count.
    ///
    /// Fails with [`crate::ValidationError::TableRangeInvalid`] without a row below the header, and
    /// where the range overlaps a table, a sheet auto-filter, a merged range, or a legacy array
    /// formula. A header cell holding anything but text fails with
    /// [`crate::ValidationError::TableHeaderRequiresText`].
    CreateTable {
        /// Target sheet.
        sheet_id: SheetId,
        /// Table range, header row included.
        range: CellRange,
        /// Display name, or `None` for the default.
        name: Option<TableName>,
    },
    /// Converts a table to a plain range, as Excel's Convert to Range does.
    ///
    /// The table leaves its sheet with its filter, its cells keep their values and formulas, and
    /// every structured reference to it becomes the sheet-qualified absolute reference to the
    /// cells it names (`Things[val]` becomes `'S2'!$D$2:$D$4`), a this-row reference keeping its
    /// row relative (`[@val]` becomes `'S2'!$D2`).
    ConvertTableToRange {
        /// Target table.
        table_id: TableId,
    },
    /// Changes a table's range: its header row stays, its columns grow or shrink at either side,
    /// and its data rows grow or shrink above its totals row.
    ///
    /// A new column is named by the text in its header cell. A removed column's cells keep their
    /// content, and a structured reference that names it, alone or as an end of a column range,
    /// becomes `#REF!`, as Excel does.
    ///
    /// When the number of data rows changes, a reference in a formula or a defined name, and a data
    /// validation of the table's sheet, that covers all of them, with or without the header row,
    /// covers the new ones (`$A$2:$A$3` becomes `$A$2:$A$5`), and a reference to the totals row
    /// follows it, as in Excel. A reference to only some of the rows or reaching outside the
    /// table's columns stays, and so do a validation that would grow over cells with another one,
    /// the formulas of other sheets' validations, and the ranges of charts and conditional formats.
    ///
    /// Fails with [`crate::ValidationError::TableRangeInvalid`] when the range moves the header row,
    /// keeps none of the columns, or leaves no data row, and with
    /// [`crate::ValidationError::UnsupportedTableAuthoringMetadata`] when the columns change on a
    /// query or XML table, on a table without a header row, or on one with filter criteria or a
    /// sort state.
    SetTableRange {
        /// Target table.
        table_id: TableId,
        /// New full table range, header and totals rows included.
        range: CellRange,
    },
    /// Widens one table by columns, naming each new column from the text in its header cell.
    WidenTableColumns {
        /// Target table.
        table_id: TableId,
        /// New full table range, which keeps the current rows and contains the current range.
        range: CellRange,
    },
    /// Widens a sheet-level auto-filter by columns and aligns its hidden `_xlnm._FilterDatabase`
    /// name.
    WidenSheetAutoFilter {
        /// Target sheet.
        sheet_id: SheetId,
        /// New filter range, which keeps the current rows and contains the current range.
        range: CellRange,
    },
    /// Creates, changes, or, with `None`, removes the sheet-level auto-filter, keeping the hidden
    /// `_xlnm._FilterDatabase` name Excel keeps equal to its range.
    ///
    /// A changed filter keeps the settings of the filter columns whose worksheet columns it still
    /// covers; rows a filter hid stay hidden. A range over a table fails with
    /// [`crate::ValidationError::SheetAutoFilterOverlapsTable`].
    SetSheetAutoFilter {
        /// Target sheet.
        sheet_id: SheetId,
        /// Filtered range, including its header row, or `None` to remove the filter.
        range: Option<CellRange>,
    },
    /// Inserts `count` empty rows before `row`, moving that row and every later one down.
    ///
    /// References to the moved cells follow them, and a range the rows are inserted strictly
    /// inside grows. The inserted rows take the height and formats of the row above them.
    InsertRows {
        /// Target sheet.
        sheet_id: SheetId,
        /// First inserted row.
        row: Row,
        /// Number of inserted rows, at least one.
        count: u32,
    },
    /// Deletes rows `first..=last`, moving every later row up.
    ///
    /// A reference to deleted cells becomes `#REF!`, and a range that loses only some of its
    /// rows shrinks.
    DeleteRows {
        /// Target sheet.
        sheet_id: SheetId,
        /// First deleted row.
        first: Row,
        /// Last deleted row.
        last: Row,
    },
    /// Inserts `count` empty columns before `column`, moving that column and every later one
    /// right, as [`Self::InsertRows`] moves rows.
    InsertColumns {
        /// Target sheet.
        sheet_id: SheetId,
        /// First inserted column.
        column: Column,
        /// Number of inserted columns, at least one.
        count: u32,
    },
    /// Deletes columns `first..=last`, moving every later column left, as [`Self::DeleteRows`]
    /// deletes rows.
    DeleteColumns {
        /// Target sheet.
        sheet_id: SheetId,
        /// First deleted column.
        first: Column,
        /// Last deleted column.
        last: Column,
    },
    /// Moves rows `first..=last` so that they start at row `destination` afterwards, as cutting
    /// them and inserting the cut rows does.
    ///
    /// References to the moved rows follow them, and each end of a range follows its row; a range
    /// whose ends would cross shrinks as if the moved rows were deleted.
    MoveRows {
        /// Target sheet.
        sheet_id: SheetId,
        /// First moved row.
        first: Row,
        /// Last moved row.
        last: Row,
        /// Row the first moved row lands on.
        destination: Row,
    },
    /// Moves columns `first..=last` so that they start at column `destination` afterwards, as
    /// [`Self::MoveRows`] moves rows.
    MoveColumns {
        /// Target sheet.
        sheet_id: SheetId,
        /// First moved column.
        first: Column,
        /// Last moved column.
        last: Column,
        /// Column the first moved column lands on.
        destination: Column,
    },
    /// Moves the cells of `source` so that its top-left cell lands on `destination`, as cutting
    /// and pasting them does, replacing the cells there.
    ///
    /// A reference that lies wholly inside the moved cells follows them, and one that lies only
    /// partly inside stays as it is; moved formulas keep their text. Conditional formats and data
    /// validations split into the cells that stay and the cells that move. Pasting over cells
    /// that a formula outside the moved cells reads is refused.
    MoveRange {
        /// Target sheet.
        sheet_id: SheetId,
        /// Cut cells.
        source: CellRange,
        /// Cell the top-left cut cell lands on.
        destination: CellAddress,
    },
    /// Copies the cells of `source` on `sheet_id` into `destination` on `destination_sheet_id`,
    /// repeating them over a destination that is a whole multiple of their size, as pasting and
    /// filling do.
    ///
    /// Each copied formula's relative references move by the distance it is copied; absolute
    /// parts, structured references, and names stay as written, and a formula whose reference
    /// would leave the sheet becomes `#REF!`. Values, number formats, and cell formats are
    /// copied, and an empty source cell clears its destination.
    CopyRange {
        /// Source sheet.
        sheet_id: SheetId,
        /// Copied cells.
        source: CellRange,
        /// Destination sheet, which may be the source sheet.
        destination_sheet_id: SheetId,
        /// Cells the copy fills, a whole multiple of the source's size.
        destination: CellRange,
    },
    /// Sets font, fill, border, or alignment properties of the format one cell displays with,
    /// merged into its current format as [`CellFormatEdit`] describes.
    ///
    /// This is a presentation change: it advances the presentation revision, not the semantic
    /// one, and never invalidates calculation. The cell need not hold a value.
    SetCellFormat {
        /// Target sheet.
        sheet_id: SheetId,
        /// Target address.
        address: CellAddress,
        /// Properties to set; the others keep their current value.
        edit: CellFormatEdit,
    },
    /// Sets or clears the width of an inclusive column span, a presentation change.
    SetColumnWidth {
        /// Target sheet.
        sheet_id: SheetId,
        /// First column.
        first: Column,
        /// Last column.
        last: Column,
        /// Width in characters from 0 through 255, or `None` for the sheet's default width.
        width: Option<f64>,
    },
    /// Sets or clears the height of one row, a presentation change.
    SetRowHeight {
        /// Target sheet.
        sheet_id: SheetId,
        /// Target row.
        row: Row,
        /// Height in points from 0 through 409, or `None` for the sheet's default height.
        height: Option<f64>,
    },
    /// Sets the frozen rows and columns of one worksheet, a presentation change;
    /// [`FrozenPane::is_clear`] clears the pane, as [`crate::WorkbookDraft::set_frozen_pane`]
    /// does.
    SetFrozenPane {
        /// Target sheet.
        sheet_id: SheetId,
        /// Frozen rows and columns.
        pane: FrozenPane,
    },
    /// Hides or shows rows. SUBTOTAL and AGGREGATE skip hidden rows, so this is a semantic
    /// change.
    SetRowsHidden {
        /// Target sheet.
        sheet_id: SheetId,
        /// First row.
        first: Row,
        /// Last row.
        last: Row,
        /// Whether the rows are hidden.
        hidden: bool,
    },
    /// Hides or shows columns, a presentation change.
    SetColumnsHidden {
        /// Target sheet.
        sheet_id: SheetId,
        /// First column.
        first: Column,
        /// Last column.
        last: Column,
        /// Whether the columns are hidden.
        hidden: bool,
    },
    /// Sets the outline group level and collapsed flag of rows, a presentation change. Hiding
    /// the rows of a collapsed group is a separate [`Self::SetRowsHidden`].
    SetRowOutline {
        /// Target sheet.
        sheet_id: SheetId,
        /// First row.
        first: Row,
        /// Last row.
        last: Row,
        /// The rows' outline state.
        outline: Outline,
    },
    /// Sets the outline group level and collapsed flag of columns, a presentation change.
    SetColumnOutline {
        /// Target sheet.
        sheet_id: SheetId,
        /// First column.
        first: Column,
        /// Last column.
        last: Column,
        /// The columns' outline state.
        outline: Outline,
    },
    /// Sets a hyperlink over its range, replacing every hyperlink that overlaps it, a
    /// presentation change. Fails where the sheet would hold more than Excel's 65,530
    /// hyperlinks.
    SetHyperlink {
        /// Target sheet.
        sheet_id: SheetId,
        /// The hyperlink.
        hyperlink: Hyperlink,
    },
    /// Removes every hyperlink that overlaps a range, leaving the cells' values and formats, a
    /// presentation change.
    ClearHyperlinks {
        /// Target sheet.
        sheet_id: SheetId,
        /// Cells whose hyperlinks are removed.
        range: CellRange,
    },
    /// Sets a note on its cell, replacing the note there, a presentation change. Fails on a cell
    /// holding a threaded comment.
    SetComment {
        /// Target sheet.
        sheet_id: SheetId,
        /// The note.
        comment: Comment,
    },
    /// Removes the note on a cell, a presentation change. Fails on a cell holding a threaded
    /// comment.
    ClearComment {
        /// Target sheet.
        sheet_id: SheetId,
        /// The cell.
        address: CellAddress,
    },
    /// Sets or clears the color of a worksheet's tab, a presentation change.
    SetTabColor {
        /// Target sheet.
        sheet_id: SheetId,
        /// The tab color, or `None` for no color.
        color: Option<Color>,
    },
    /// Replaces the phonetic runs of an existing literal text cell, a presentation change made
    /// as [`crate::WorkbookDraft::set_phonetics`] makes it.
    SetPhonetics {
        /// Target sheet.
        sheet_id: SheetId,
        /// Target text cell.
        address: CellAddress,
        /// Runs over the cell's text, in order and without overlap.
        runs: Vec<PhoneticRun>,
        /// Visibility and display properties.
        options: PhoneticWriteOptions,
    },
    /// Removes one cell's phonetic runs, properties, and explicit visibility, a presentation
    /// change. A batch replaces annotated text by clearing its phonetics before setting the value.
    ClearPhonetics {
        /// Target sheet.
        sheet_id: SheetId,
        /// Target cell.
        address: CellAddress,
    },
    /// Applies a data validation rule to its ranges, as Excel's Data Validation dialog does: the
    /// cells leave every other rule, a rule left without cells goes, and the rule becomes the
    /// sheet's last. Data validation is not a calculation input: an edit of it advances the
    /// presentation revision, not the semantic one.
    ///
    /// Fails with [`crate::ValidationError::DataValidationOverlapsUnmodeledRule`] when the ranges
    /// reach a rule the reader could not model, whose cells the workbook model cannot take out of
    /// it; a rule whose range list could not be read reaches every cell.
    ///
    /// The rule itself fails with [`crate::ValidationError::DataValidationRangesInvalid`] without a
    /// range or with more than 32,767, [`crate::ValidationError::DataValidationFormulaMissing`] or
    /// [`crate::ValidationError::DataValidationFormulaInvalid`] for its formulas, and
    /// [`crate::ValidationError::DataValidationTextTooLong`] or
    /// [`crate::ValidationError::DataValidationTextInvalid`] for its texts. Titles hold at most 32
    /// UTF-16 code units, the prompt and a quoted list 255, and the error message 224.
    ///
    /// A save keeps the markup of a source rule this leaves unchanged or only narrows, including
    /// attributes the model does not read, and writes a rule naming another sheet or workbook to
    /// the Excel 2010 `x14:dataValidations` extension.
    SetDataValidation {
        /// Target sheet.
        sheet_id: SheetId,
        /// The rule and the ranges it applies to.
        validation: DataValidation,
    },
    /// Takes the cells of `ranges` out of every data validation rule, as Excel's Clear All does,
    /// removing a rule left without cells.
    ///
    /// Fails when the ranges reach a rule the reader could not model, as
    /// [`Self::SetDataValidation`] does.
    ClearDataValidations {
        /// Target sheet.
        sheet_id: SheetId,
        /// Cleared ranges.
        ranges: Vec<CellRange>,
    },
    /// Removes the rule at `index` of [`crate::Sheet::data_validations`] with all its ranges.
    ///
    /// The index counts the session's order. A save writes the rules whose formulas stay on the
    /// sheet before those naming another sheet, and keeps a rule the part already held where it
    /// was, so a reopened workbook may list the rules in another order.
    RemoveDataValidation {
        /// Target sheet.
        sheet_id: SheetId,
        /// Zero-based rule index, counted after the earlier changes of the batch.
        index: usize,
    },
    /// Replaces the sheet's whole list of data validation rules, in order, as given: it does not
    /// take cells out of other rules. An edit inverse uses it to bring back the rules a data
    /// validation edit changed, so a rule the sheet holds or its file held, whatever its ranges,
    /// need only be writable, as such a rule may lack a formula or exceed a length a new rule may
    /// not; any other rule is checked as [`Self::SetDataValidation`] checks it.
    SetDataValidations {
        /// Target sheet.
        sheet_id: SheetId,
        /// The rules the sheet holds afterwards.
        validations: Vec<DataValidation>,
    },
}

impl WorkbookChange {
    /// Constructs a literal-cell change.
    pub const fn set_cell_value(sheet_id: SheetId, address: CellAddress, value: CellValue) -> Self {
        Self::SetCellValue {
            sheet_id,
            address,
            value,
        }
    }

    /// Constructs a clear of the contents, the formats, or both of the cells of `range`.
    pub const fn clear_range(sheet_id: SheetId, range: CellRange, content: ClearedContent) -> Self {
        Self::ClearRange {
            sheet_id,
            range,
            content,
        }
    }

    /// Constructs a merge of the cells of `range`.
    pub const fn merge_cells(sheet_id: SheetId, range: CellRange) -> Self {
        Self::MergeCells { sheet_id, range }
    }

    /// Constructs an unmerge of every merged range overlapping `range`.
    pub const fn unmerge_cells(sheet_id: SheetId, range: CellRange) -> Self {
        Self::UnmergeCells { sheet_id, range }
    }

    /// Constructs a normal-formula change.
    pub const fn set_cell_formula(
        sheet_id: SheetId,
        address: CellAddress,
        formula: FormulaText,
    ) -> Self {
        Self::SetCellFormula {
            sheet_id,
            address,
            formula,
        }
    }

    /// Constructs a dynamic-array formula change.
    ///
    /// # Errors
    ///
    /// Returns [`ValidationError::RangeStartAfterEnd`] when a declared range does not start at
    /// `address`.
    pub fn set_cell_dynamic_formula(
        sheet_id: SheetId,
        address: CellAddress,
        formula: FormulaText,
        range: Option<CellRange>,
    ) -> Result<Self, ValidationError> {
        if range.is_some_and(|candidate| candidate.start() != address) {
            return Err(ValidationError::RangeStartAfterEnd);
        }
        Ok(Self::SetCellDynamicFormula {
            sheet_id,
            address,
            formula,
            range,
        })
    }

    /// Constructs a sparse-cell removal.
    pub const fn clear_cell(sheet_id: SheetId, address: CellAddress) -> Self {
        Self::ClearCell { sheet_id, address }
    }

    /// Constructs a number-format change.
    pub const fn set_cell_number_format(
        sheet_id: SheetId,
        address: CellAddress,
        number_format: NumberFormat,
    ) -> Self {
        Self::SetCellNumberFormat {
            sheet_id,
            address,
            number_format,
        }
    }

    /// Constructs a visible-sheet addition.
    pub const fn add_sheet(name: SheetName) -> Self {
        Self::AddSheet { name }
    }

    /// Constructs a sheet rename.
    pub const fn rename_sheet(sheet_id: SheetId, name: SheetName) -> Self {
        Self::RenameSheet { sheet_id, name }
    }

    /// Constructs a sheet deletion.
    pub const fn delete_sheet(sheet_id: SheetId) -> Self {
        Self::DeleteSheet { sheet_id }
    }

    /// Constructs a tab move to zero-based `position` of the tab order.
    pub const fn move_sheet(sheet_id: SheetId, position: usize) -> Self {
        Self::MoveSheet { sheet_id, position }
    }

    /// Constructs a worksheet copy to zero-based `position` of the tab order.
    pub const fn copy_sheet(sheet_id: SheetId, position: usize) -> Self {
        Self::CopySheet { sheet_id, position }
    }

    /// Constructs the import of a sheet read from another workbook to zero-based `position` of
    /// the tab order.
    pub const fn import_sheet(sheet: crate::ImportedSheet, position: usize) -> Self {
        Self::ImportSheet { sheet, position }
    }

    /// Constructs a sheet-visibility change.
    pub const fn set_sheet_visibility(sheet_id: SheetId, visibility: SheetVisibility) -> Self {
        Self::SetSheetVisibility {
            sheet_id,
            visibility,
        }
    }

    /// Constructs a defined-name addition or replacement.
    pub const fn set_defined_name(defined_name: DefinedName) -> Self {
        Self::SetDefinedName { defined_name }
    }

    /// Constructs a defined-name removal.
    pub fn remove_defined_name(scope: DefinedNameScope, name: impl Into<Box<str>>) -> Self {
        Self::RemoveDefinedName {
            scope,
            name: name.into(),
        }
    }

    /// Constructs a defined-name rename in `scope`.
    pub fn rename_defined_name(
        scope: DefinedNameScope,
        name: impl Into<Box<str>>,
        new_name: impl Into<Box<str>>,
    ) -> Self {
        Self::RenameDefinedName {
            scope,
            name: name.into(),
            new_name: new_name.into(),
        }
    }

    /// Constructs a date-system change.
    pub const fn set_date_system(date_system: DateSystem) -> Self {
        Self::SetDateSystem { date_system }
    }

    /// Constructs a calculation-hints change.
    pub const fn set_calculation_hints(calculation_hints: CalculationHints) -> Self {
        Self::SetCalculationHints { calculation_hints }
    }

    /// Constructs a stable-ID table rename.
    pub const fn rename_table(table_id: TableId, new_display_name: TableName) -> Self {
        Self::RenameTable {
            table_id,
            new_display_name,
        }
    }

    /// Constructs a stable-ID table-column rename.
    pub const fn rename_table_column(
        table_id: TableId,
        column_id: TableColumnId,
        new_name: TableColumnName,
    ) -> Self {
        Self::RenameTableColumn {
            table_id,
            column_id,
            new_name,
        }
    }

    /// Constructs a stable-ID table data-row resize.
    ///
    /// # Errors
    ///
    /// Returns [`ValidationError::TableDataRowsReversed`] when the first data row is after the
    /// last data row.
    pub fn resize_table_rows(
        table_id: TableId,
        first_data_row: Row,
        last_data_row: Row,
    ) -> Result<Self, ValidationError> {
        if first_data_row > last_data_row {
            return Err(ValidationError::TableDataRowsReversed {
                first_data_row: first_data_row.get(),
                last_data_row: last_data_row.get(),
            });
        }
        Ok(Self::ResizeTableRows {
            table_id,
            first_data_row,
            last_data_row,
        })
    }

    /// Constructs a table creation over `range`, named `name` or by default.
    pub const fn create_table(
        sheet_id: SheetId,
        range: CellRange,
        name: Option<TableName>,
    ) -> Self {
        Self::CreateTable {
            sheet_id,
            range,
            name,
        }
    }

    /// Constructs a conversion of a table to a plain range.
    pub const fn convert_table_to_range(table_id: TableId) -> Self {
        Self::ConvertTableToRange { table_id }
    }

    /// Constructs a table range change.
    pub const fn set_table_range(table_id: TableId, range: CellRange) -> Self {
        Self::SetTableRange { table_id, range }
    }

    /// Constructs a stable-ID table column widening.
    pub const fn widen_table_columns(table_id: TableId, range: CellRange) -> Self {
        Self::WidenTableColumns { table_id, range }
    }

    /// Constructs a sheet-level auto-filter column widening.
    pub const fn widen_sheet_auto_filter(sheet_id: SheetId, range: CellRange) -> Self {
        Self::WidenSheetAutoFilter { sheet_id, range }
    }

    /// Constructs a sheet-level auto-filter creation, change, or, with `None`, removal.
    pub const fn set_sheet_auto_filter(sheet_id: SheetId, range: Option<CellRange>) -> Self {
        Self::SetSheetAutoFilter { sheet_id, range }
    }

    /// Constructs a data validation rule application.
    pub const fn set_data_validation(sheet_id: SheetId, validation: DataValidation) -> Self {
        Self::SetDataValidation {
            sheet_id,
            validation,
        }
    }

    /// Constructs a data validation clearing of `ranges`.
    pub const fn clear_data_validations(sheet_id: SheetId, ranges: Vec<CellRange>) -> Self {
        Self::ClearDataValidations { sheet_id, ranges }
    }

    /// Constructs the removal of the data validation rule at `index`.
    pub const fn remove_data_validation(sheet_id: SheetId, index: usize) -> Self {
        Self::RemoveDataValidation { sheet_id, index }
    }

    /// Constructs the replacement of a sheet's data validation rules.
    pub const fn set_data_validations(sheet_id: SheetId, validations: Vec<DataValidation>) -> Self {
        Self::SetDataValidations {
            sheet_id,
            validations,
        }
    }

    /// Constructs a row insertion.
    ///
    /// # Errors
    ///
    /// Returns [`ValidationError::StructuralEditEmpty`] when `count` is zero and
    /// [`ValidationError::RowOutOfRange`] when the inserted rows would end past the last row.
    pub fn insert_rows(sheet_id: SheetId, row: Row, count: u32) -> Result<Self, ValidationError> {
        validate_insertion(row.get(), count, crate::EXCEL_MAX_ROWS, |value| {
            ValidationError::RowOutOfRange { value }
        })?;
        Ok(Self::InsertRows {
            sheet_id,
            row,
            count,
        })
    }

    /// Constructs a row deletion.
    ///
    /// # Errors
    ///
    /// Returns [`ValidationError::RangeStartAfterEnd`] when `first` is after `last`.
    pub fn delete_rows(sheet_id: SheetId, first: Row, last: Row) -> Result<Self, ValidationError> {
        if first > last {
            return Err(ValidationError::RangeStartAfterEnd);
        }
        Ok(Self::DeleteRows {
            sheet_id,
            first,
            last,
        })
    }

    /// Constructs a column insertion.
    ///
    /// # Errors
    ///
    /// Returns [`ValidationError::StructuralEditEmpty`] when `count` is zero and
    /// [`ValidationError::ColumnOutOfRange`] when the inserted columns would end past the last
    /// column.
    pub fn insert_columns(
        sheet_id: SheetId,
        column: Column,
        count: u32,
    ) -> Result<Self, ValidationError> {
        validate_insertion(column.get(), count, crate::EXCEL_MAX_COLUMNS, |value| {
            ValidationError::ColumnOutOfRange { value }
        })?;
        Ok(Self::InsertColumns {
            sheet_id,
            column,
            count,
        })
    }

    /// Constructs a column deletion.
    ///
    /// # Errors
    ///
    /// Returns [`ValidationError::RangeStartAfterEnd`] when `first` is after `last`.
    pub fn delete_columns(
        sheet_id: SheetId,
        first: Column,
        last: Column,
    ) -> Result<Self, ValidationError> {
        if first > last {
            return Err(ValidationError::RangeStartAfterEnd);
        }
        Ok(Self::DeleteColumns {
            sheet_id,
            first,
            last,
        })
    }

    /// Constructs a row move.
    ///
    /// # Errors
    ///
    /// Returns [`ValidationError::RangeStartAfterEnd`] when `first` is after `last` and
    /// [`ValidationError::RowOutOfRange`] when the moved rows would end past the last row.
    pub fn move_rows(
        sheet_id: SheetId,
        first: Row,
        last: Row,
        destination: Row,
    ) -> Result<Self, ValidationError> {
        validate_move(
            first.get(),
            last.get(),
            destination.get(),
            crate::EXCEL_MAX_ROWS,
            |value| ValidationError::RowOutOfRange { value },
        )?;
        Ok(Self::MoveRows {
            sheet_id,
            first,
            last,
            destination,
        })
    }

    /// Constructs a column move.
    ///
    /// # Errors
    ///
    /// Returns [`ValidationError::RangeStartAfterEnd`] when `first` is after `last` and
    /// [`ValidationError::ColumnOutOfRange`] when the moved columns would end past the last
    /// column.
    pub fn move_columns(
        sheet_id: SheetId,
        first: Column,
        last: Column,
        destination: Column,
    ) -> Result<Self, ValidationError> {
        validate_move(
            first.get(),
            last.get(),
            destination.get(),
            crate::EXCEL_MAX_COLUMNS,
            |value| ValidationError::ColumnOutOfRange { value },
        )?;
        Ok(Self::MoveColumns {
            sheet_id,
            first,
            last,
            destination,
        })
    }

    /// Constructs a range move.
    ///
    /// # Errors
    ///
    /// Returns [`ValidationError::RowOutOfRange`] or [`ValidationError::ColumnOutOfRange`] when
    /// the moved cells would end past the last row or column.
    pub fn move_range(
        sheet_id: SheetId,
        source: CellRange,
        destination: CellAddress,
    ) -> Result<Self, ValidationError> {
        validate_range_move(source, destination)?;
        Ok(Self::MoveRange {
            sheet_id,
            source,
            destination,
        })
    }

    /// Constructs a copy.
    ///
    /// # Errors
    ///
    /// Returns [`ValidationError::CopyDestinationShape`] when `destination` does not repeat
    /// `source` a whole number of times.
    pub fn copy_range(
        sheet_id: SheetId,
        source: CellRange,
        destination_sheet_id: SheetId,
        destination: CellRange,
    ) -> Result<Self, ValidationError> {
        validate_copy_shape(source, destination)?;
        Ok(Self::CopyRange {
            sheet_id,
            source,
            destination_sheet_id,
            destination,
        })
    }

    /// Constructs a cell format change.
    pub const fn set_cell_format(
        sheet_id: SheetId,
        address: CellAddress,
        edit: CellFormatEdit,
    ) -> Self {
        Self::SetCellFormat {
            sheet_id,
            address,
            edit,
        }
    }

    /// Constructs a column width change; `None` restores the default width.
    pub const fn set_column_width(
        sheet_id: SheetId,
        first: Column,
        last: Column,
        width: Option<f64>,
    ) -> Self {
        Self::SetColumnWidth {
            sheet_id,
            first,
            last,
            width,
        }
    }

    /// Constructs a row height change; `None` restores the default height.
    pub const fn set_row_height(sheet_id: SheetId, row: Row, height: Option<f64>) -> Self {
        Self::SetRowHeight {
            sheet_id,
            row,
            height,
        }
    }

    /// Constructs a change hiding or showing rows `first..=last`.
    pub const fn set_rows_hidden(sheet_id: SheetId, first: Row, last: Row, hidden: bool) -> Self {
        Self::SetRowsHidden {
            sheet_id,
            first,
            last,
            hidden,
        }
    }

    /// Constructs a change hiding or showing columns `first..=last`.
    pub const fn set_columns_hidden(
        sheet_id: SheetId,
        first: Column,
        last: Column,
        hidden: bool,
    ) -> Self {
        Self::SetColumnsHidden {
            sheet_id,
            first,
            last,
            hidden,
        }
    }

    /// Constructs a change of the outline state of rows `first..=last`.
    pub const fn set_row_outline(
        sheet_id: SheetId,
        first: Row,
        last: Row,
        outline: Outline,
    ) -> Self {
        Self::SetRowOutline {
            sheet_id,
            first,
            last,
            outline,
        }
    }

    /// Constructs a change of the outline state of columns `first..=last`.
    pub const fn set_column_outline(
        sheet_id: SheetId,
        first: Column,
        last: Column,
        outline: Outline,
    ) -> Self {
        Self::SetColumnOutline {
            sheet_id,
            first,
            last,
            outline,
        }
    }

    /// Constructs a change setting `hyperlink` over its range.
    pub const fn set_hyperlink(sheet_id: SheetId, hyperlink: Hyperlink) -> Self {
        Self::SetHyperlink {
            sheet_id,
            hyperlink,
        }
    }

    /// Constructs a change removing the hyperlinks overlapping `range`.
    pub const fn clear_hyperlinks(sheet_id: SheetId, range: CellRange) -> Self {
        Self::ClearHyperlinks { sheet_id, range }
    }

    /// Constructs a change setting the note `comment` on its cell.
    pub const fn set_comment(sheet_id: SheetId, comment: Comment) -> Self {
        Self::SetComment { sheet_id, comment }
    }

    /// Constructs a change removing the note on `address`.
    pub const fn clear_comment(sheet_id: SheetId, address: CellAddress) -> Self {
        Self::ClearComment { sheet_id, address }
    }

    /// Constructs a tab color change; `None` removes the color.
    pub const fn set_tab_color(sheet_id: SheetId, color: Option<Color>) -> Self {
        Self::SetTabColor { sheet_id, color }
    }

    /// Constructs a frozen-pane change; a clear pane removes the sheet's frozen pane.
    pub const fn set_frozen_pane(sheet_id: SheetId, pane: FrozenPane) -> Self {
        Self::SetFrozenPane { sheet_id, pane }
    }

    /// Constructs a phonetic-run replacement for an existing text cell.
    pub const fn set_phonetics(
        sheet_id: SheetId,
        address: CellAddress,
        runs: Vec<PhoneticRun>,
        options: PhoneticWriteOptions,
    ) -> Self {
        Self::SetPhonetics {
            sheet_id,
            address,
            runs,
            options,
        }
    }

    /// Constructs a phonetic removal for one cell.
    pub const fn clear_phonetics(sheet_id: SheetId, address: CellAddress) -> Self {
        Self::ClearPhonetics { sheet_id, address }
    }
}

/// Rejects an insertion of no lines or of lines that would end past the last one.
pub(super) fn validate_insertion(
    at: u32,
    count: u32,
    maximum: u32,
    out_of_range: impl Fn(u32) -> ValidationError,
) -> Result<(), ValidationError> {
    if count == 0 {
        return Err(ValidationError::StructuralEditEmpty);
    }
    let end = at
        .checked_add(count - 1)
        .ok_or_else(|| out_of_range(u32::MAX))?;
    if end > maximum {
        return Err(out_of_range(end));
    }
    Ok(())
}

/// Rejects a move of reversed lines or of lines that would land past the last one.
pub(super) fn validate_move(
    first: u32,
    last: u32,
    destination: u32,
    maximum: u32,
    out_of_range: impl Fn(u32) -> ValidationError,
) -> Result<(), ValidationError> {
    if first > last {
        return Err(ValidationError::RangeStartAfterEnd);
    }
    let end = destination
        .checked_add(last - first)
        .ok_or_else(|| out_of_range(u32::MAX))?;
    if end > maximum {
        return Err(out_of_range(end));
    }
    Ok(())
}

/// Rejects a copy destination that does not repeat the source a whole number of times.
pub(super) fn validate_copy_shape(
    source: CellRange,
    destination: CellRange,
) -> Result<(), ValidationError> {
    if destination.height().is_multiple_of(source.height())
        && destination.width().is_multiple_of(source.width())
    {
        Ok(())
    } else {
        Err(ValidationError::CopyDestinationShape)
    }
}

/// Rejects a range move whose cells would land past the last row or column.
pub(super) fn validate_range_move(
    source: CellRange,
    destination: CellAddress,
) -> Result<(), ValidationError> {
    let last_row = destination.row().get() + (source.height() - 1);
    if last_row > crate::EXCEL_MAX_ROWS {
        return Err(ValidationError::RowOutOfRange { value: last_row });
    }
    let last_column = destination.column().get() + (source.width() - 1);
    if last_column > crate::EXCEL_MAX_COLUMNS {
        return Err(ValidationError::ColumnOutOfRange { value: last_column });
    }
    Ok(())
}

/// An ordered collection of workbook changes committed atomically.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EditBatch {
    changes: Vec<WorkbookChange>,
}

impl EditBatch {
    /// Constructs a batch while preserving caller order.
    pub fn new(changes: impl IntoIterator<Item = WorkbookChange>) -> Self {
        Self {
            changes: changes.into_iter().collect(),
        }
    }

    /// Returns changes in their declared order.
    pub fn changes(&self) -> &[WorkbookChange] {
        &self.changes
    }

    /// Returns the number of operations in the batch.
    pub const fn len(&self) -> usize {
        self.changes.len()
    }

    /// Returns whether the batch contains no operations.
    pub const fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }
}
