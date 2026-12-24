use std::borrow::Cow;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::num::NonZeroU32;
use std::ops::RangeInclusive;
use std::sync::{Arc, OnceLock};

mod annotations;
mod auto_filter;
mod data_validation;
mod grid_transform;
mod new_cell_styles;
mod sheet_tabs;
mod table_index;

pub use annotations::{Comment, CommentReply, Hyperlink};
pub use auto_filter::SheetAutoFilter;
pub use data_validation::{
    DataValidation, DataValidationErrorStyle, DataValidationOperator, DataValidationType,
};
pub(crate) use data_validation::{DataValidationRule, is_xml_char, parse_sqref};
pub(crate) use grid_transform::{grid_mapped_hidden_rows, grid_mapped_merges, grid_metadata};
pub(crate) use new_cell_styles::NewCellStyles;
pub(crate) use sheet_tabs::{NonWorksheetTab, NonWorksheetTabs};
pub(crate) use table_index::TableRangeIndex;
use table_index::{TableColumnLocation, TableIndex, TableIndexBuildError, TableLocation};

use crate::calculation::external_books::ExternalBooks;
use crate::calculation::persistent_store::{
    PersistentRadixCursor, PersistentRadixMap, PersistentRadixValues,
};
use crate::{
    Cell, CellAddress, CellContent, CellRange, Column, DefinedName, DefinedNameScope, Diagnostic,
    NumberFormat, Provenance, Row, Table, TableColumn, TableColumnId, TableId, ValidationError,
};

#[cfg(test)]
fn clone_map_cancellable<K, V>(
    source: &BTreeMap<K, V>,
    cancelled: &impl Fn() -> bool,
) -> Result<BTreeMap<K, V>, ()>
where
    K: Clone + Ord,
    V: Clone,
{
    let mut cloned = BTreeMap::new();
    for (key, value) in source {
        if cancelled() {
            return Err(());
        }
        cloned.insert(key.clone(), value.clone());
    }
    Ok(cloned)
}

/// A validated, non-zero workbook-local sheet identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SheetId(NonZeroU32);

impl SheetId {
    /// Validates and constructs a sheet ID.
    ///
    /// # Errors
    ///
    /// Returns [`ValidationError::SheetIdZero`] when `value` is zero.
    pub fn new(value: u32) -> Result<Self, ValidationError> {
        NonZeroU32::new(value)
            .map(Self)
            .ok_or(ValidationError::SheetIdZero)
    }

    /// Returns the workbook-local numeric ID.
    pub const fn get(self) -> u32 {
        self.0.get()
    }
}

impl TryFrom<u32> for SheetId {
    type Error = ValidationError;

    fn try_from(value: u32) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

/// A validated sheet name with its original spelling preserved.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SheetName {
    original: Box<str>,
    lookup_key: Box<str>,
}

impl SheetName {
    /// Applies Excel's length, apostrophe, and forbidden-character constraints.
    ///
    /// # Errors
    ///
    /// Returns a [`ValidationError`] when the name violates an Excel sheet-name constraint.
    pub fn new(value: impl Into<String>) -> Result<Self, ValidationError> {
        let value = value.into();
        if value.is_empty() {
            return Err(ValidationError::SheetNameEmpty);
        }
        let utf16_len = value.encode_utf16().count();
        if utf16_len > 31 {
            return Err(ValidationError::SheetNameTooLong { utf16_len });
        }
        if value.starts_with('\'') || value.ends_with('\'') {
            return Err(ValidationError::SheetNameApostropheBoundary);
        }
        if let Some(character) = value.chars().find(|character| {
            character.is_control() || matches!(character, ':' | '\\' | '/' | '?' | '*' | '[' | ']')
        }) {
            return Err(ValidationError::SheetNameInvalidCharacter { character });
        }
        let lookup_key = case_insensitive_key(&value).into_owned().into_boxed_str();
        Ok(Self {
            original: value.into_boxed_str(),
            lookup_key,
        })
    }

    /// Returns the original spelling.
    pub fn as_str(&self) -> &str {
        &self.original
    }

    pub(crate) fn lookup_key(&self) -> &str {
        &self.lookup_key
    }

    /// Returns the name Excel 16.114 gives a copy of this sheet. A name ending in a number in
    /// parentheses, such as `Data (2)`, `Data(2)`, or `Data ( 2)`, counts on from that number
    /// (`Data (3)`, `Data(3)`, `Data (3)`); any other name gets ` (2)`. The next number for which
    /// `is_taken` is false is used, with the part before the parentheses shortened to keep the copy
    /// within 31 UTF-16 code units.
    pub fn copy_name(&self, is_taken: impl Fn(&str) -> bool) -> Self {
        let name: &str = &self.original;
        let (stem, separator, mut number) = numbered_name(name).unwrap_or((name, " ", 2));
        loop {
            let suffix = format!("{separator}({number})");
            let mut stem = stem.to_owned();
            while stem.encode_utf16().count() + suffix.encode_utf16().count() > 31 {
                stem.pop();
            }
            if let Ok(candidate) = Self::new(format!("{stem}{suffix}"))
                && !is_taken(candidate.as_str())
            {
                return candidate;
            }
            number += 1;
        }
    }
}

/// Splits a sheet name ending in a number in parentheses into the part before the spaces ahead of
/// the parentheses, those spaces, and the number after the one written. Excel 16.114 reads spaces
/// after `(` and leading zeros, and only numbers within `i32`: it copies `Data (2147483648)` as
/// `Data (2147483648) (2)`.
fn numbered_name(name: &str) -> Option<(&str, &str, u64)> {
    let inner = name.strip_suffix(')')?;
    let open = inner.rfind('(')?;
    let digits = inner[open + 1..].trim_start_matches(' ');
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let written = digits.parse::<i32>().ok()?;
    let before = &inner[..open];
    let stem = before.trim_end_matches(' ');
    Some((
        stem,
        &before[stem.len()..],
        u64::from(written.unsigned_abs()) + 1,
    ))
}

/// Sheet visibility as represented by `SpreadsheetML`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SheetVisibility {
    /// Visible in the workbook UI.
    #[default]
    Visible,
    /// Hidden, but users can make the sheet visible through the normal UI.
    Hidden,
    /// Hidden and unavailable to the normal unhide UI.
    VeryHidden,
}

#[derive(Debug, Clone, Default)]
struct CellStore {
    cells: PersistentRadixMap<Cell>,
    len: usize,
}

struct CellStoreValues<'a> {
    inner: PersistentRadixValues<'a, Cell>,
    remaining: usize,
}

impl<'a> Iterator for CellStoreValues<'a> {
    type Item = &'a Cell;

    fn next(&mut self) -> Option<Self::Item> {
        let value = self.inner.next()?;
        self.remaining -= 1;
        Some(value)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.remaining, Some(self.remaining))
    }
}

impl DoubleEndedIterator for CellStoreValues<'_> {
    fn next_back(&mut self) -> Option<Self::Item> {
        let value = self.inner.next_back()?;
        self.remaining -= 1;
        Some(value)
    }
}

impl ExactSizeIterator for CellStoreValues<'_> {}

/// The stored cells of a rectangle in row-major order.
pub(crate) struct CellsIn<'a> {
    cursor: PersistentRadixCursor<'a, Cell>,
    row_end: u32,
    columns: RangeInclusive<u32>,
    skipped: u32,
}

/// How many stored cells outside the rectangle's columns the walk steps over before it jumps to
/// the rectangle's next row, which costs about as much as that many steps.
const CELLS_IN_SEEK_AFTER: u32 = 8;

impl<'a> Iterator for CellsIn<'a> {
    type Item = &'a Cell;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let (key, cell) = self.cursor.next()?;
            // The key holds the address, so a cell outside the rectangle is stepped over without
            // reading it.
            let (row, column) = CellStore::key_address(key);
            if row > self.row_end {
                self.row_end = 0;
                return None;
            }
            if self.columns.contains(&column) {
                self.skipped = 0;
                return Some(cell);
            }
            self.skipped += 1;
            if self.skipped == CELLS_IN_SEEK_AFTER {
                self.skipped = 0;
                let row = if column < *self.columns.start() {
                    row
                } else if row < self.row_end {
                    row + 1
                } else {
                    self.row_end = 0;
                    return None;
                };
                self.cursor
                    .seek(CellStore::row_key(row, *self.columns.start()));
            }
        }
    }
}

impl CellStore {
    fn from_sorted(cells: BTreeMap<u128, Cell>) -> Self {
        let len = cells.len();
        let cells = PersistentRadixMap::from_sorted_iter_cancellable(cells, &|| false)
            .expect("non-cancellable radix construction cannot be cancelled");
        Self { cells, len }
    }

    fn key(address: CellAddress) -> u128 {
        Self::row_key(address.row().get(), address.column().get())
    }

    fn contains_key(&self, address: &CellAddress) -> bool {
        self.get(address).is_some()
    }

    fn get(&self, address: &CellAddress) -> Option<&Cell> {
        self.cells.get(Self::key(*address))
    }

    fn insert(&mut self, address: CellAddress, cell: Cell) -> bool {
        let previous = self.cells.insert(Self::key(address), cell);
        if previous.is_none() {
            self.len += 1;
        }
        previous.is_some()
    }

    fn remove(&mut self, address: &CellAddress) -> bool {
        if self.cells.get(Self::key(*address)).is_none() {
            return false;
        }
        let removed = self.cells.remove(Self::key(*address));
        if removed.is_some() {
            self.len -= 1;
        }
        removed.is_some()
    }

    fn cells_in(&self, rows: RangeInclusive<u32>, columns: RangeInclusive<u32>) -> CellsIn<'_> {
        let start = (*rows.start()).max(1);
        let column_start = (*columns.start()).max(1);
        CellsIn {
            cursor: self.cells.entries_from(Self::row_key(start, column_start)),
            row_end: *rows.end(),
            columns: column_start..=*columns.end(),
            skipped: 0,
        }
    }

    fn row_key(row: u32, column: u32) -> u128 {
        u128::from(row - 1) * u128::from(crate::EXCEL_MAX_COLUMNS) + u128::from(column - 1)
    }

    /// The row and column [`Self::row_key`] encodes in `key`.
    fn key_address(key: u128) -> (u32, u32) {
        let columns = u128::from(crate::EXCEL_MAX_COLUMNS);
        ((key / columns) as u32 + 1, (key % columns) as u32 + 1)
    }

    fn values(&self) -> CellStoreValues<'_> {
        CellStoreValues {
            inner: self.cells.ordered_values(),
            remaining: self.len,
        }
    }

    const fn len(&self) -> usize {
        self.len
    }

    const fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn semantic_fingerprint_cancellable(
        &self,
        cancelled: &impl Fn() -> bool,
    ) -> Result<[u8; 32], ()> {
        self.cells.semantic_fingerprint_cancellable(
            &|entries| {
                crate::calculation::identity::cell_chunk_fingerprint_cancellable(
                    entries.entries().map(|(_, cell)| cell),
                    entries.len(),
                    cancelled,
                )
            },
            &crate::calculation::identity::cell_store_node_fingerprint,
            cancelled,
        )
    }
}

/// A sparse, format-neutral worksheet.
#[derive(Debug, Clone)]
pub struct Sheet {
    id: SheetId,
    name: SheetName,
    visibility: SheetVisibility,
    cells: CellStore,
    formula_addresses: Arc<BTreeSet<CellAddress>>,
    array_formula_ranges: Arc<BTreeMap<CellAddress, CellRange>>,
    column_max_rows: Arc<BTreeMap<u32, u32>>,
    bounds_dirty: bool,
    min_row: Option<Row>,
    min_column: Option<Column>,
    max_row: Option<Row>,
    max_column: Option<Column>,
    merged_ranges: Arc<Vec<CellRange>>,
    tables: Arc<Vec<Table>>,
    auto_filter: Option<SheetAutoFilter>,
    hidden_rows: Arc<Vec<Row>>,
    data_validations: Arc<Vec<DataValidation>>,
    /// The ranges of the data validation rules the reader could not model, which only the saved
    /// part holds: `None` for a rule whose range list could not be read.
    unmodeled_validations: Arc<Vec<Option<Vec<CellRange>>>>,
    hyperlinks: Arc<Vec<Hyperlink>>,
    comments: Arc<Vec<Comment>>,
    new_cell_styles: Arc<NewCellStyles>,
    semantic_fingerprint: OnceLock<[u8; 32]>,
}

impl Sheet {
    pub(crate) fn clone_cancellable(&self, cancelled: &impl Fn() -> bool) -> Result<Self, ()> {
        if cancelled() {
            return Err(());
        }
        Ok(Self {
            id: self.id,
            name: self.name.clone(),
            visibility: self.visibility,
            cells: self.cells.clone(),
            formula_addresses: Arc::clone(&self.formula_addresses),
            array_formula_ranges: Arc::clone(&self.array_formula_ranges),
            column_max_rows: Arc::clone(&self.column_max_rows),
            bounds_dirty: self.bounds_dirty,
            min_row: self.min_row,
            min_column: self.min_column,
            max_row: self.max_row,
            max_column: self.max_column,
            merged_ranges: Arc::clone(&self.merged_ranges),
            tables: Arc::clone(&self.tables),
            auto_filter: self.auto_filter.clone(),
            hidden_rows: Arc::clone(&self.hidden_rows),
            data_validations: Arc::clone(&self.data_validations),
            unmodeled_validations: Arc::clone(&self.unmodeled_validations),
            hyperlinks: Arc::clone(&self.hyperlinks),
            comments: Arc::clone(&self.comments),
            new_cell_styles: Arc::clone(&self.new_cell_styles),
            semantic_fingerprint: self.semantic_fingerprint.clone(),
        })
    }

    /// Constructs an empty sparse sheet.
    pub fn new(id: SheetId, name: SheetName, visibility: SheetVisibility) -> Self {
        Self {
            id,
            name,
            visibility,
            cells: CellStore::default(),
            formula_addresses: Arc::new(BTreeSet::new()),
            array_formula_ranges: Arc::new(BTreeMap::new()),
            column_max_rows: Arc::new(BTreeMap::new()),
            bounds_dirty: false,
            min_row: None,
            min_column: None,
            max_row: None,
            max_column: None,
            merged_ranges: Arc::new(Vec::new()),
            tables: Arc::new(Vec::new()),
            auto_filter: None,
            hidden_rows: Arc::new(Vec::new()),
            data_validations: Arc::new(Vec::new()),
            unmodeled_validations: Arc::new(Vec::new()),
            hyperlinks: Arc::new(Vec::new()),
            comments: Arc::new(Vec::new()),
            new_cell_styles: Arc::default(),
            semantic_fingerprint: OnceLock::new(),
        }
    }

    /// Returns the sheet ID.
    pub const fn id(&self) -> SheetId {
        self.id
    }

    /// Returns the original validated name.
    pub const fn name(&self) -> &SheetName {
        &self.name
    }

    /// Returns the sheet visibility.
    pub const fn visibility(&self) -> SheetVisibility {
        self.visibility
    }

    /// Inserts a sparse cell and rejects duplicate addresses.
    ///
    /// # Errors
    ///
    /// Returns [`ValidationError::DuplicateCell`] when the address is already occupied.
    pub fn insert_cell(
        &mut self,
        address: CellAddress,
        content: CellContent,
    ) -> Result<(), ValidationError> {
        self.insert_cell_with_number_format(address, content, NumberFormat::default())
    }

    pub(crate) fn insert_cell_with_number_format(
        &mut self,
        address: CellAddress,
        content: CellContent,
        number_format: NumberFormat,
    ) -> Result<(), ValidationError> {
        if self.cells.contains_key(&address) {
            return Err(ValidationError::DuplicateCell {
                row: address.row().get(),
                column: address.column().get(),
            });
        }
        self.track_formula_metadata(address, &content);
        self.semantic_fingerprint = OnceLock::new();
        self.update_bounds(address);
        self.update_column_extent(address);
        self.cells.insert(
            address,
            Cell::with_number_format(address, content, number_format),
        );
        Ok(())
    }

    /// Returns a cell by typed address.
    pub fn cell(&self, address: CellAddress) -> Option<&Cell> {
        self.cells.get(&address)
    }

    /// Parses an unqualified A1 address and returns the corresponding sparse cell.
    ///
    /// # Errors
    ///
    /// Returns a [`ValidationError`] when `address` is not a valid unqualified A1 address.
    pub fn cell_by_a1(&self, address: &str) -> Result<Option<&Cell>, ValidationError> {
        Ok(self.cell(CellAddress::from_a1(address)?))
    }

    /// Iterates the sparse cells in `rows` and `columns` in row-major order.
    pub(crate) fn cells_in(
        &self,
        rows: RangeInclusive<u32>,
        columns: RangeInclusive<u32>,
    ) -> CellsIn<'_> {
        self.cells.cells_in(rows, columns)
    }

    /// Iterates sparse cells in deterministic row-major order.
    pub fn cells(&self) -> impl ExactSizeIterator<Item = &Cell> + DoubleEndedIterator {
        self.cells.values()
    }

    pub(crate) fn formula_addresses(&self) -> &BTreeSet<CellAddress> {
        &self.formula_addresses
    }

    pub(crate) fn array_formula_ranges(&self) -> &BTreeMap<CellAddress, CellRange> {
        &self.array_formula_ranges
    }

    /// Returns the anchor of the legacy array formula whose range covers `address` at another
    /// cell.
    pub(crate) fn legacy_array_anchor_covering(&self, address: CellAddress) -> Option<CellAddress> {
        self.array_formula_ranges
            .iter()
            .find(|(anchor, range)| {
                **anchor != address
                    && range.contains(address)
                    && self.cell(**anchor).is_some_and(|cell| {
                        matches!(
                            cell.content(),
                            CellContent::Formula(formula)
                                if matches!(formula.metadata(), crate::FormulaMetadata::Array { .. })
                        )
                    })
            })
            .map(|(anchor, _)| *anchor)
    }

    /// Turns the followers of the shared formula anchored at `anchor` into ordinary formulas and
    /// returns their addresses.
    ///
    /// A follower holds no formula text in the file and needs its group's anchor. Each one keeps the
    /// text the reader expanded for it, so replacing or removing the anchor leaves them intact.
    pub(crate) fn detach_shared_formula_followers(
        &mut self,
        anchor: CellAddress,
    ) -> Vec<CellAddress> {
        let Some(CellContent::Formula(formula)) = self.cell(anchor).map(Cell::content) else {
            return Vec::new();
        };
        let crate::FormulaMetadata::Shared {
            group_index,
            role: crate::SharedFormulaRole::Anchor,
            range: Some(range),
        } = *formula.metadata()
        else {
            return Vec::new();
        };
        let followers = self
            .formula_addresses
            .range(range.start()..=range.end())
            .copied()
            .filter(|address| {
                range.contains(*address)
                    && self.cell(*address).is_some_and(|cell| {
                        matches!(
                            cell.content(),
                            CellContent::Formula(formula) if *formula.metadata()
                                == crate::FormulaMetadata::Shared {
                                    group_index,
                                    role: crate::SharedFormulaRole::Follower { anchor },
                                    range: None,
                                }
                        )
                    })
            })
            .collect::<Vec<_>>();
        for address in &followers {
            let Some(cell) = self.cell(*address) else {
                continue;
            };
            let CellContent::Formula(formula) = cell.content() else {
                continue;
            };
            let detached = crate::FormulaCell::from_xlsx_parts(
                formula.dialect(),
                formula.text().cloned(),
                formula.saved_result().clone(),
                crate::FormulaMetadata::Normal,
                formula.recalculate_always(),
            );
            let number_format = cell.number_format().clone();
            self.upsert_cell_deferred(*address, CellContent::Formula(detached), number_format);
        }
        followers
    }

    pub(crate) fn column_max_rows(&self) -> &BTreeMap<u32, u32> {
        &self.column_max_rows
    }

    pub(crate) fn semantic_cell_store_fingerprint_cancellable(
        &self,
        cancelled: &impl Fn() -> bool,
    ) -> Result<[u8; 32], ()> {
        self.cells.semantic_fingerprint_cancellable(cancelled)
    }

    pub(crate) fn semantic_fingerprint_cancellable(
        &self,
        cancelled: &impl Fn() -> bool,
    ) -> Result<[u8; 32], ()> {
        if let Some(fingerprint) = self.semantic_fingerprint.get() {
            return Ok(*fingerprint);
        }
        let fingerprint =
            crate::calculation::identity::sheet_fingerprint_cancellable(self, cancelled)?;
        let _ = self.semantic_fingerprint.set(fingerprint);
        Ok(*self
            .semantic_fingerprint
            .get()
            .expect("sheet fingerprint was initialized"))
    }

    pub(crate) fn next_formula_cell_after(&self, after: Option<CellAddress>) -> Option<Cell> {
        let address = match after {
            Some(address) => self
                .formula_addresses
                .range(address..)
                .find(|candidate| **candidate > address),
            None => self.formula_addresses.first(),
        }?;
        self.cells.get(address).cloned()
    }

    /// Returns the number of stored sparse cells.
    pub fn len(&self) -> usize {
        self.cells.len()
    }

    /// Returns whether the sheet stores no cells.
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    /// Returns merged ranges sorted by top-left address, then by bottom-right address.
    ///
    /// The reader stores only validated, pairwise non-overlapping, multi-cell ranges; entries
    /// that fail those checks are dropped with an `xlsx.merged_range.invalid`,
    /// `xlsx.merged_range.single_cell`, or `xlsx.merged_range.overlap` diagnostic.
    pub fn merged_ranges(&self) -> &[CellRange] {
        self.merged_ranges.as_slice()
    }

    /// Stores the validated merged ranges for this sheet.
    ///
    /// Callers must pass ranges already sorted by `(start, end)` and pairwise non-overlapping;
    /// the reader's merge parser is the only producer of that order.
    pub(crate) fn set_merged_ranges(&mut self, merged_ranges: Vec<CellRange>) {
        self.semantic_fingerprint = OnceLock::new();
        self.merged_ranges = Arc::new(merged_ranges);
    }

    /// Returns this sheet's tables in XLSX declaration order.
    ///
    /// The reader drops a table whose definition is invalid, whose ID or display name another table
    /// holds, whose display name is also a defined name, whose programmatic name another table of
    /// the sheet holds, or whose range overlaps an earlier table, with an `xlsx.table.*`
    /// diagnostic, and keeps the others.
    pub fn tables(&self) -> &[Table] {
        self.tables.as_slice()
    }

    /// Stores the validated tables for this sheet.
    ///
    /// Workbook-wide name uniqueness is enforced when the snapshot is constructed, not here.
    pub(crate) fn set_tables(&mut self, tables: Vec<Table>) {
        self.semantic_fingerprint = OnceLock::new();
        self.tables = Arc::new(tables);
    }

    pub(crate) fn tables_mut(&mut self) -> &mut [Table] {
        self.semantic_fingerprint = OnceLock::new();
        Arc::make_mut(&mut self.tables).as_mut_slice()
    }

    /// Returns the worksheet-level auto-filter, when the sheet declares one outside its tables.
    pub const fn auto_filter(&self) -> Option<&SheetAutoFilter> {
        self.auto_filter.as_ref()
    }

    pub(crate) fn set_auto_filter(&mut self, auto_filter: Option<SheetAutoFilter>) {
        self.semantic_fingerprint = OnceLock::new();
        self.auto_filter = auto_filter;
    }

    /// Returns the rows the worksheet hides, in ascending order. Rows a filter hides are stored the
    /// same way, so a hidden row inside an [`Self::auto_filter`] or table auto-filter that has a
    /// filter condition may have been hidden by that filter. Only a row that declares itself hidden
    /// counts: a sheet that hides rows by default (`zeroHeight`) adds none.
    pub fn hidden_rows(&self) -> &[Row] {
        &self.hidden_rows
    }

    /// Hides or shows `first..=last` and returns whether a row changed.
    pub(crate) fn set_rows_hidden(&mut self, first: Row, last: Row, hidden: bool) -> bool {
        let lines = first..=last;
        let mut rows = self
            .hidden_rows
            .iter()
            .copied()
            .filter(|row| !lines.contains(row))
            .collect::<Vec<_>>();
        if hidden {
            rows.extend((first.get()..=last.get()).filter_map(|line| Row::new(line).ok()));
            rows.sort_unstable();
        }
        if rows == *self.hidden_rows {
            return false;
        }
        self.semantic_fingerprint = OnceLock::new();
        self.hidden_rows = Arc::new(rows);
        true
    }

    /// Returns whether the worksheet hides `row`.
    pub fn is_row_hidden(&self, row: Row) -> bool {
        self.hidden_rows.binary_search(&row).is_ok()
    }

    /// Returns whether a filter hides `row`: it is hidden and lies in the range of the sheet's or
    /// a table's auto-filter that has a filter condition. Excel counts every hidden row in such a
    /// range as filtered, whether a filter or a person hid it.
    pub(crate) fn is_row_filtered(&self, row: Row) -> bool {
        let in_rows = |range: CellRange| (range.start().row()..=range.end().row()).contains(&row);
        self.is_row_hidden(row)
            && (self.auto_filter().is_some_and(|filter| {
                !filter.filtered_column_ids().is_empty() && in_rows(filter.range())
            }) || self.tables().iter().any(|table| {
                table.auto_filter().is_some_and(|filter| {
                    filter
                        .filter_columns()
                        .iter()
                        .any(|column| column.criteria().is_some())
                        && in_rows(filter.range())
                })
            }))
    }

    /// Returns the sheet's data validation rules in worksheet order: the `dataValidations`
    /// element first, then the Excel 2010 `x14:dataValidations` extension.
    ///
    /// A rule with a missing or malformed range list, a repeated formula, or an unknown type,
    /// operator, error style, or flag value is left unmodeled; its XML is preserved either way.
    /// Rules do not affect calculation and are not part of the semantic fingerprint.
    pub fn data_validations(&self) -> &[DataValidation] {
        self.data_validations.as_slice()
    }

    pub(crate) fn data_validations_mut(&mut self) -> &mut [DataValidation] {
        Arc::make_mut(&mut self.data_validations).as_mut_slice()
    }

    pub(crate) fn set_data_validations(&mut self, data_validations: Vec<DataValidation>) {
        self.data_validations = Arc::new(data_validations);
    }

    /// Returns the ranges of the data validation rules the reader could not model, `None` for a
    /// rule whose range list could not be read.
    pub(crate) fn unmodeled_validations(&self) -> &[Option<Vec<CellRange>>] {
        &self.unmodeled_validations
    }

    pub(crate) fn set_unmodeled_validations(&mut self, ranges: Vec<Option<Vec<CellRange>>>) {
        self.unmodeled_validations = Arc::new(ranges);
    }

    /// Returns the sheet's hyperlinks in worksheet order.
    ///
    /// A hyperlink whose `ref` does not parse is left unmodeled; its XML is preserved either way. A
    /// worksheet relationships part that does not read leaves external targets out instead of
    /// failing the read.
    /// Hyperlinks do not affect calculation and are not part of the semantic fingerprint.
    pub fn hyperlinks(&self) -> &[Hyperlink] {
        self.hyperlinks.as_slice()
    }

    /// Removes the hyperlinks overlapping `range` and returns whether one did.
    pub(crate) fn clear_hyperlinks(&mut self, range: CellRange) -> bool {
        let overlaps =
            |hyperlink: &Hyperlink| crate::grid::intersect(hyperlink.range(), range).is_some();
        if !self.hyperlinks.iter().any(overlaps) {
            return false;
        }
        Arc::make_mut(&mut self.hyperlinks).retain(|hyperlink| !overlaps(hyperlink));
        true
    }

    /// Replaces the hyperlinks overlapping the range of `hyperlink` with it, after the rest, and
    /// returns whether the hyperlinks changed.
    ///
    /// # Errors
    ///
    /// Returns [`ValidationError::HyperlinkCountExceeded`] when the sheet would hold more
    /// hyperlinks than Excel keeps.
    pub(crate) fn set_hyperlink(&mut self, hyperlink: Hyperlink) -> Result<bool, ValidationError> {
        let overlapping = self
            .hyperlinks
            .iter()
            .filter(|other| crate::grid::intersect(other.range(), hyperlink.range()).is_some())
            .count();
        if overlapping == 1 && self.hyperlinks.contains(&hyperlink) {
            return Ok(false);
        }
        if self.hyperlinks.len() - overlapping >= annotations::MAX_SHEET_HYPERLINKS {
            return Err(ValidationError::HyperlinkCountExceeded {
                sheet_id: self.id.get(),
                limit: annotations::MAX_SHEET_HYPERLINKS,
            });
        }
        if overlapping > 0 {
            self.clear_hyperlinks(hyperlink.range());
        }
        Arc::make_mut(&mut self.hyperlinks).push(hyperlink);
        Ok(true)
    }

    /// Sets `note` on its cell, replacing the note there, and returns whether the comments
    /// changed.
    ///
    /// # Errors
    ///
    /// Returns [`ValidationError::CommentThreaded`] when the cell holds a threaded comment.
    pub(crate) fn set_comment(&mut self, note: Comment) -> Result<bool, ValidationError> {
        if note.is_thread() {
            return Err(self.threaded(note.address()));
        }
        let position = self.comment_position(note.address())?;
        match position {
            Ok(index) if self.comments[index] == note => return Ok(false),
            Ok(index) => Arc::make_mut(&mut self.comments)[index] = note,
            Err(index) => Arc::make_mut(&mut self.comments).insert(index, note),
        }
        Ok(true)
    }

    /// Removes the note on `address` and returns whether there was one.
    ///
    /// # Errors
    ///
    /// Returns [`ValidationError::CommentThreaded`] when the cell holds a threaded comment.
    pub(crate) fn clear_comment(&mut self, address: CellAddress) -> Result<bool, ValidationError> {
        let Ok(index) = self.comment_position(address)? else {
            return Ok(false);
        };
        Arc::make_mut(&mut self.comments).remove(index);
        Ok(true)
    }

    fn threaded(&self, address: CellAddress) -> ValidationError {
        ValidationError::CommentThreaded {
            sheet_id: self.id.get(),
            row: address.row().get(),
            column: address.column().get(),
        }
    }

    /// Returns where the comment on `address` is, or would go, in the sheet's comments; a
    /// comment added after the sorted ones goes last.
    fn comment_position(
        &self,
        address: CellAddress,
    ) -> Result<Result<usize, usize>, ValidationError> {
        if let Some(index) = self
            .comments
            .iter()
            .position(|comment| comment.address() == address)
        {
            if self.comments[index].is_thread() {
                return Err(self.threaded(address));
            }
            return Ok(Ok(index));
        }
        Ok(Err(self
            .comments
            .iter()
            .position(|comment| comment.address() > address)
            .unwrap_or(self.comments.len())))
    }

    pub(crate) fn hyperlinks_mut(&mut self) -> &mut [Hyperlink] {
        Arc::make_mut(&mut self.hyperlinks).as_mut_slice()
    }

    /// Returns the sheet's cell comments: notes, and threads as their first comment with its
    /// [`Comment::replies`].
    ///
    /// Notes keep comments-part order; a sheet with a threaded comments part lists all its comments
    /// by cell address, and a thread replaces the placeholder note Excel writes for its cell.
    ///
    /// A part that does not read leaves its comments out instead of failing the read. So does one
    /// larger than what remains of [`crate::ReadLimits::max_total_uncompressed_bytes`] once every
    /// required part is read, with an `xlsx.annotations.skipped` presentation diagnostic. Comments
    /// are not part of the semantic fingerprint.
    pub fn comments(&self) -> &[Comment] {
        self.comments.as_slice()
    }

    pub(crate) fn set_annotations(&mut self, hyperlinks: Vec<Hyperlink>, comments: Vec<Comment>) {
        self.hyperlinks = Arc::new(hyperlinks);
        self.comments = Arc::new(comments);
    }

    /// Returns the source styles that cells written at empty positions receive.
    pub(crate) fn new_cell_styles(&self) -> &NewCellStyles {
        &self.new_cell_styles
    }

    /// Returns the number format that a cell written at the empty `address` receives.
    pub(crate) fn new_cell_number_format(&self, address: CellAddress) -> NumberFormat {
        self.new_cell_styles.style(address).map_or_else(
            || self.new_cell_styles.default_number_format(),
            |(_, number_format)| number_format.clone(),
        )
    }

    /// Returns the smallest bounding rectangle containing all sparse cells.
    pub fn used_range(&self) -> Option<CellRange> {
        let start = CellAddress::new(self.min_row?, self.min_column?);
        let end = CellAddress::new(self.max_row?, self.max_column?);
        Some(CellRange::from_ordered(start, end))
    }

    fn update_bounds(&mut self, address: CellAddress) {
        self.min_row = Some(
            self.min_row
                .map_or(address.row(), |row| row.min(address.row())),
        );
        self.min_column = Some(
            self.min_column
                .map_or(address.column(), |column| column.min(address.column())),
        );
        self.max_row = Some(
            self.max_row
                .map_or(address.row(), |row| row.max(address.row())),
        );
        self.max_column = Some(
            self.max_column
                .map_or(address.column(), |column| column.max(address.column())),
        );
    }

    fn update_column_extent(&mut self, address: CellAddress) {
        Arc::make_mut(&mut self.column_max_rows)
            .entry(address.column().get())
            .and_modify(|row| *row = (*row).max(address.row().get()))
            .or_insert(address.row().get());
    }

    #[cfg(test)]
    pub(crate) fn upsert_cell(
        &mut self,
        address: CellAddress,
        content: CellContent,
        number_format: NumberFormat,
    ) {
        self.upsert_cell_deferred(address, content, number_format);
        self.finish_deferred_cell_edits();
    }

    pub(crate) fn upsert_cell_deferred(
        &mut self,
        address: CellAddress,
        content: CellContent,
        number_format: NumberFormat,
    ) {
        self.semantic_fingerprint = OnceLock::new();
        self.track_formula_metadata(address, &content);
        let is_new = !self.cells.insert(
            address,
            Cell::with_content_and_number_format(address, content, number_format),
        );
        if is_new {
            self.update_bounds(address);
            self.update_column_extent(address);
        }
    }

    pub(crate) fn upsert_cell_instance_deferred(&mut self, cell: Cell) {
        let address = cell.address();
        self.semantic_fingerprint = OnceLock::new();
        self.track_formula_metadata(address, cell.content());
        let is_new = !self.cells.insert(address, cell);
        if is_new {
            self.update_bounds(address);
            self.update_column_extent(address);
        }
    }

    pub(crate) fn remove_cell_deferred(&mut self, address: CellAddress) -> bool {
        self.semantic_fingerprint = OnceLock::new();
        if self.formula_addresses.contains(&address) {
            Arc::make_mut(&mut self.formula_addresses).remove(&address);
        }
        if self.array_formula_ranges.contains_key(&address) {
            Arc::make_mut(&mut self.array_formula_ranges).remove(&address);
        }
        let removed = self.cells.remove(&address);
        if removed
            && (self.min_row == Some(address.row())
                || self.max_row == Some(address.row())
                || self.min_column == Some(address.column())
                || self.max_column == Some(address.column())
                || self
                    .column_max_rows
                    .get(&address.column().get())
                    .is_some_and(|row| *row == address.row().get()))
        {
            self.bounds_dirty = true;
        }
        removed
    }

    pub(crate) fn finish_deferred_cell_edits(&mut self) {
        if self.bounds_dirty {
            self.rebuild_bounds();
        }
    }

    pub(crate) fn rename(&mut self, name: SheetName) {
        self.semantic_fingerprint = OnceLock::new();
        self.name = name;
    }

    /// Gives the empty `address` the default style over its row's and column's.
    pub(crate) fn reset_blank_cell_style(&mut self, address: CellAddress) {
        Arc::make_mut(&mut self.new_cell_styles).reset_blank_cell(address);
    }

    /// Gives the empty `address` source style `index`, whose number format is
    /// `index_number_format`, with `number_format`, as clearing a cell's contents keeps its
    /// formats.
    pub(crate) fn keep_blank_cell_style(
        &mut self,
        address: CellAddress,
        index: usize,
        index_number_format: &NumberFormat,
        number_format: &NumberFormat,
    ) {
        Arc::make_mut(&mut self.new_cell_styles).keep_blank_cell(
            address,
            index,
            index_number_format,
            number_format,
        );
    }

    /// Drops the source styles of empty positions and line styles, as an imported sheet's
    /// formats are carried explicitly.
    pub(crate) fn clear_new_cell_styles(&mut self) {
        self.new_cell_styles = Arc::default();
    }

    /// Gives a copied sheet its own ID.
    pub(crate) fn set_id(&mut self, id: SheetId) {
        self.semantic_fingerprint = OnceLock::new();
        self.id = id;
    }

    pub(crate) fn set_visibility(&mut self, visibility: SheetVisibility) {
        self.semantic_fingerprint = OnceLock::new();
        self.visibility = visibility;
    }

    fn rebuild_bounds(&mut self) {
        self.min_row = None;
        self.min_column = None;
        self.max_row = None;
        self.max_column = None;
        self.column_max_rows = Arc::new(BTreeMap::new());
        let addresses = self.cells.values().map(Cell::address).collect::<Vec<_>>();
        for address in addresses {
            self.update_bounds(address);
            self.update_column_extent(address);
        }
        self.bounds_dirty = false;
    }

    fn track_formula_metadata(&mut self, address: CellAddress, content: &CellContent) {
        let range = match content {
            CellContent::Formula(formula) => formula
                .metadata()
                .legacy_array_range_at(address)
                .or_else(|| formula.metadata().dynamic_array_range_at(address).flatten())
                .filter(|range| range.height() > 1 || range.width() > 1),
            CellContent::Literal(_) => None,
        };
        if let Some(range) = range {
            if self.array_formula_ranges.get(&address) != Some(&range) {
                Arc::make_mut(&mut self.array_formula_ranges).insert(address, range);
            }
        } else if self.array_formula_ranges.contains_key(&address) {
            Arc::make_mut(&mut self.array_formula_ranges).remove(&address);
        }
        if matches!(content, CellContent::Formula(_)) {
            if !self.formula_addresses.contains(&address) {
                Arc::make_mut(&mut self.formula_addresses).insert(address);
            }
        } else if self.formula_addresses.contains(&address) {
            Arc::make_mut(&mut self.formula_addresses).remove(&address);
        }
    }
}

/// Builds a new sheet whose cells arrive one at a time, as a reader produces them.
///
/// Cells are kept in address order and the persistent cell store is built once, instead of
/// path-copying the store for every inserted cell. Cells may arrive in any order; a duplicate
/// address is rejected when it arrives, as [`Sheet::insert_cell`] rejects it.
#[derive(Debug)]
pub(crate) struct SheetBuilder {
    sheet: Sheet,
    cells: BTreeMap<u128, Cell>,
}

impl SheetBuilder {
    pub(crate) fn new(id: SheetId, name: SheetName, visibility: SheetVisibility) -> Self {
        Self {
            sheet: Sheet::new(id, name, visibility),
            cells: BTreeMap::new(),
        }
    }

    pub(crate) const fn id(&self) -> SheetId {
        self.sheet.id
    }

    /// Adds a cell with the validation and metadata tracking of [`Sheet::insert_cell`].
    pub(crate) fn insert_shared_cell(
        &mut self,
        address: CellAddress,
        content: Arc<CellContent>,
        number_format: Arc<NumberFormat>,
    ) -> Result<(), ValidationError> {
        let Entry::Vacant(entry) = self.cells.entry(CellStore::key(address)) else {
            return Err(ValidationError::DuplicateCell {
                row: address.row().get(),
                column: address.column().get(),
            });
        };
        self.sheet.track_formula_metadata(address, &content);
        self.sheet.update_bounds(address);
        self.sheet.update_column_extent(address);
        entry.insert(Cell::from_shared(address, content, number_format));
        Ok(())
    }

    pub(crate) fn set_merged_ranges(&mut self, merged_ranges: Vec<CellRange>) {
        self.sheet.set_merged_ranges(merged_ranges);
    }

    pub(crate) fn set_auto_filter(&mut self, auto_filter: Option<SheetAutoFilter>) {
        self.sheet.set_auto_filter(auto_filter);
    }

    /// Records a hidden row; the reader visits rows in ascending order, so a row at or before the
    /// last recorded one is ignored.
    pub(crate) fn push_hidden_row(&mut self, row: Row) {
        if self.sheet.hidden_rows.last().is_none_or(|last| *last < row) {
            self.sheet.semantic_fingerprint = OnceLock::new();
            Arc::make_mut(&mut self.sheet.hidden_rows).push(row);
        }
    }

    pub(crate) fn set_data_validations(&mut self, data_validations: Vec<DataValidation>) {
        self.sheet.data_validations = Arc::new(data_validations);
    }

    pub(crate) fn set_unmodeled_validations(&mut self, ranges: Vec<Option<Vec<CellRange>>>) {
        self.sheet.unmodeled_validations = Arc::new(ranges);
    }

    pub(crate) fn new_cell_styles_mut(&mut self) -> &mut NewCellStyles {
        Arc::make_mut(&mut self.sheet.new_cell_styles)
    }

    /// Builds the collected cells into the sheet's store in one sorted pass.
    pub(crate) fn finish(self) -> Sheet {
        let Self { mut sheet, cells } = self;
        sheet.cells = CellStore::from_sorted(cells);
        Arc::make_mut(&mut sheet.new_cell_styles).finish_reading();
        sheet
    }
}

/// Excel's serial date epoch selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DateSystem {
    /// The default 1900 date system, including Excel's historical leap-year behavior.
    #[default]
    Excel1900,
    /// The alternative 1904 date system.
    Excel1904,
}

/// Workbook calculation mode metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CalculationMode {
    /// Recalculate automatically.
    Automatic,
    /// Recalculate automatically except for data tables.
    AutomaticExceptDataTables,
    /// Recalculate only when explicitly requested.
    Manual,
}

/// Calculation hints read from workbook metadata without triggering calculation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct CalculationHints {
    mode: Option<CalculationMode>,
    calculation_id: Option<u32>,
    full_calculation_on_load: Option<bool>,
    force_full_calculation: Option<bool>,
    iterative_calculation: Option<bool>,
}

impl CalculationHints {
    /// Constructs workbook calculation hints.
    pub const fn new(
        mode: Option<CalculationMode>,
        calculation_id: Option<u32>,
        full_calculation_on_load: Option<bool>,
        force_full_calculation: Option<bool>,
    ) -> Self {
        Self {
            mode,
            calculation_id,
            full_calculation_on_load,
            force_full_calculation,
            iterative_calculation: None,
        }
    }

    /// Returns a copy with the declared iterative-calculation flag.
    pub const fn with_iterative_calculation(mut self, iterative_calculation: Option<bool>) -> Self {
        self.iterative_calculation = iterative_calculation;
        self
    }

    /// Returns the declared calculation mode.
    pub const fn mode(self) -> Option<CalculationMode> {
        self.mode
    }

    /// Returns the producer's calculation engine ID.
    pub const fn calculation_id(self) -> Option<u32> {
        self.calculation_id
    }

    /// Returns the full-calculation-on-load flag.
    pub const fn full_calculation_on_load(self) -> Option<bool> {
        self.full_calculation_on_load
    }

    /// Returns the force-full-calculation flag.
    pub const fn force_full_calculation(self) -> Option<bool> {
        self.force_full_calculation
    }

    /// Returns the declared iterative-calculation flag.
    pub const fn iterative_calculation(self) -> Option<bool> {
        self.iterative_calculation
    }
}

/// The caller-facing input adapter that supplied workbook bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WorkbookSourceKind {
    /// Source details are not available.
    #[default]
    Unknown,
    /// A filesystem path adapter supplied the bytes.
    Path,
    /// An in-memory byte buffer supplied the bytes.
    Bytes,
    /// A generic `Read + Seek` adapter supplied the bytes.
    Reader,
}

/// Non-sensitive source metadata retained by the snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct WorkbookSource {
    kind: WorkbookSourceKind,
    byte_length: Option<u64>,
}

impl WorkbookSource {
    /// Constructs source metadata without retaining a host path.
    pub const fn new(kind: WorkbookSourceKind, byte_length: Option<u64>) -> Self {
        Self { kind, byte_length }
    }

    /// Returns the input adapter kind.
    pub const fn kind(self) -> WorkbookSourceKind {
        self.kind
    }

    /// Returns the input byte length, when known.
    pub const fn byte_length(self) -> Option<u64> {
        self.byte_length
    }
}

/// A versioned, history-independent digest of workbook semantics.
///
/// The digest is an equality and stale-state aid. It is not an input-file hash, electronic
/// signature, or authenticity proof.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WorkbookFingerprint {
    schema_version: u16,
    bytes: [u8; 32],
}

impl WorkbookFingerprint {
    /// The semantic hashing schema used by this CellRune release.
    pub const CURRENT_SCHEMA_VERSION: u16 =
        crate::calculation::identity::WORKBOOK_FINGERPRINT_SCHEMA_VERSION as u16;

    pub(crate) const fn current(bytes: [u8; 32]) -> Self {
        Self {
            schema_version: Self::CURRENT_SCHEMA_VERSION,
            bytes,
        }
    }

    /// Returns the semantic hashing schema version.
    pub const fn schema_version(self) -> u16 {
        self.schema_version
    }

    /// Returns the stable digest bytes.
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.bytes
    }

    /// Returns the digest as lower-case hexadecimal without a prefix.
    pub fn to_hex(self) -> String {
        self.to_string()
    }
}

impl fmt::Display for WorkbookFingerprint {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for byte in self.bytes {
            write!(formatter, "{byte:02x}")?;
        }
        Ok(())
    }
}

/// An immutable workbook snapshot with deterministic sheet lookup and order.
#[derive(Debug, Clone)]
pub struct WorkbookSnapshot {
    sheets: Vec<Sheet>,
    sheet_identity: PersistentRadixMap<Sheet>,
    sheet_id_index: BTreeMap<SheetId, usize>,
    sheet_name_index: BTreeMap<Box<str>, usize>,
    non_worksheet_tabs: NonWorksheetTabs,
    /// The highest sheet ID this workbook has used, deleted sheets included.
    highest_sheet_id: u32,
    table_index: TableIndex,
    defined_names: Vec<DefinedName>,
    defined_name_index: BTreeMap<DefinedNameScope, BTreeMap<Box<str>, usize>>,
    diagnostics: Vec<Diagnostic>,
    date_system: DateSystem,
    calculation_hints: CalculationHints,
    source: WorkbookSource,
    provenance: Provenance,
    external_books: Arc<ExternalBooks>,
    semantic_revision: u64,
    semantic_fingerprint: OnceLock<[u8; 32]>,
    analysis_cache: Arc<crate::calculation::WorkbookAnalysisCache>,
}

pub(crate) enum WorkbookBuildError {
    Validation(ValidationError),
    Cancelled,
}

pub(crate) struct WorkbookSnapshotInput {
    pub(crate) sheets: Vec<Sheet>,
    pub(crate) non_worksheet_tabs: NonWorksheetTabs,
    pub(crate) defined_names: Vec<DefinedName>,
    pub(crate) diagnostics: Vec<Diagnostic>,
    pub(crate) date_system: DateSystem,
    pub(crate) calculation_hints: CalculationHints,
    pub(crate) source: WorkbookSource,
    pub(crate) provenance: Provenance,
}

impl From<ValidationError> for WorkbookBuildError {
    fn from(error: ValidationError) -> Self {
        Self::Validation(error)
    }
}

impl WorkbookSnapshot {
    #[cfg(test)]
    pub(crate) fn clone_cancellable(&self, cancelled: &impl Fn() -> bool) -> Result<Self, ()> {
        let mut sheets = Vec::with_capacity(self.sheets.len());
        for sheet in &self.sheets {
            if cancelled() {
                return Err(());
            }
            sheets.push(sheet.clone_cancellable(cancelled)?);
        }
        let mut defined_names = Vec::with_capacity(self.defined_names.len());
        for name in &self.defined_names {
            if cancelled() {
                return Err(());
            }
            defined_names.push(name.clone());
        }
        let mut defined_name_index = BTreeMap::new();
        for (scope, names) in &self.defined_name_index {
            if cancelled() {
                return Err(());
            }
            defined_name_index.insert(*scope, clone_map_cancellable(names, cancelled)?);
        }
        let mut diagnostics = Vec::with_capacity(self.diagnostics.len());
        for diagnostic in &self.diagnostics {
            if cancelled() {
                return Err(());
            }
            diagnostics.push(diagnostic.clone());
        }
        if cancelled() {
            return Err(());
        }
        Ok(Self {
            sheet_identity: self.sheet_identity.clone(),
            sheets,
            sheet_id_index: clone_map_cancellable(&self.sheet_id_index, cancelled)?,
            sheet_name_index: clone_map_cancellable(&self.sheet_name_index, cancelled)?,
            non_worksheet_tabs: self.non_worksheet_tabs.clone(),
            highest_sheet_id: self.highest_sheet_id,
            table_index: self.table_index.clone_cancellable(cancelled)?,
            defined_names,
            defined_name_index,
            diagnostics,
            date_system: self.date_system,
            calculation_hints: self.calculation_hints,
            source: self.source,
            provenance: self.provenance.clone(),
            external_books: Arc::clone(&self.external_books),
            semantic_revision: self.semantic_revision,
            semantic_fingerprint: self.semantic_fingerprint.clone(),
            analysis_cache: Arc::clone(&self.analysis_cache),
        })
    }

    pub(crate) fn new_draft() -> Self {
        let sheet_id = SheetId(NonZeroU32::MIN);
        let sheet_name = SheetName {
            original: Box::from("Sheet1"),
            lookup_key: Box::from("sheet1"),
        };
        let sheet = Sheet::new(sheet_id, sheet_name, SheetVisibility::Visible);
        let mut sheet_id_index = BTreeMap::new();
        sheet_id_index.insert(sheet_id, 0);
        let mut sheet_name_index = BTreeMap::new();
        sheet_name_index.insert(Box::from("sheet1"), 0);
        Self {
            sheet_identity: sheet_identity_store_cancellable(std::slice::from_ref(&sheet), &|| {
                false
            })
            .expect("the draft identity store cannot be cancelled"),
            sheets: vec![sheet],
            sheet_id_index,
            sheet_name_index,
            non_worksheet_tabs: NonWorksheetTabs::default(),
            highest_sheet_id: sheet_id.get(),
            table_index: TableIndex::default(),
            defined_names: Vec::new(),
            defined_name_index: BTreeMap::new(),
            diagnostics: Vec::new(),
            date_system: DateSystem::Excel1900,
            calculation_hints: CalculationHints::default(),
            source: WorkbookSource::default(),
            provenance: Provenance::new(crate::ProviderIdentity::writer(), None),
            external_books: Arc::default(),
            semantic_revision: 0,
            semantic_fingerprint: OnceLock::new(),
            analysis_cache: Arc::default(),
        }
    }

    /// Validates workbook-level uniqueness and constructs an immutable snapshot.
    ///
    /// # Errors
    ///
    /// Returns a [`ValidationError`] when sheet IDs or names are not unique.
    pub fn new(
        sheets: Vec<Sheet>,
        date_system: DateSystem,
        calculation_hints: CalculationHints,
        source: WorkbookSource,
        provenance: Provenance,
    ) -> Result<Self, ValidationError> {
        Self::new_with_metadata(
            sheets,
            Vec::new(),
            Vec::new(),
            date_system,
            calculation_hints,
            source,
            provenance,
        )
    }

    /// Validates and constructs a snapshot with names and compatibility diagnostics.
    ///
    /// # Errors
    ///
    /// Returns a [`ValidationError`] when sheet IDs, sheet names, defined names, or table
    /// identities violate workbook-level uniqueness and scope constraints.
    pub fn new_with_metadata(
        sheets: Vec<Sheet>,
        defined_names: Vec<DefinedName>,
        diagnostics: Vec<Diagnostic>,
        date_system: DateSystem,
        calculation_hints: CalculationHints,
        source: WorkbookSource,
        provenance: Provenance,
    ) -> Result<Self, ValidationError> {
        Self::new_with_input(WorkbookSnapshotInput {
            sheets,
            non_worksheet_tabs: NonWorksheetTabs::default(),
            defined_names,
            diagnostics,
            date_system,
            calculation_hints,
            source,
            provenance,
        })
    }

    /// Validates and constructs a snapshot from complete crate-internal input.
    pub(crate) fn new_with_input(input: WorkbookSnapshotInput) -> Result<Self, ValidationError> {
        match Self::new_with_metadata_cancellable(input, &|| false) {
            Ok(workbook) => Ok(workbook),
            Err(WorkbookBuildError::Validation(error)) => Err(error),
            Err(WorkbookBuildError::Cancelled) => {
                unreachable!("the non-cancellable snapshot builder cannot be cancelled")
            }
        }
    }

    pub(crate) fn new_with_metadata_cancellable(
        input: WorkbookSnapshotInput,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Self, WorkbookBuildError> {
        Self::new_with_metadata_cancellable_reusing_identity(input, None, cancelled)
    }

    pub(crate) fn new_with_metadata_cancellable_from_previous(
        input: WorkbookSnapshotInput,
        previous: &Self,
        touched_sheets: &BTreeSet<SheetId>,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Self, WorkbookBuildError> {
        Self::new_with_metadata_cancellable_reusing_identity(
            input,
            Some((previous, touched_sheets)),
            cancelled,
        )
    }

    fn new_with_metadata_cancellable_reusing_identity(
        input: WorkbookSnapshotInput,
        identity_base: Option<(&Self, &BTreeSet<SheetId>)>,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Self, WorkbookBuildError> {
        let WorkbookSnapshotInput {
            sheets,
            non_worksheet_tabs,
            defined_names,
            diagnostics,
            date_system,
            calculation_hints,
            source,
            provenance,
        } = input;
        let mut sheet_id_index = BTreeMap::new();
        let mut sheet_name_index = BTreeMap::new();
        let mut identity_order_unchanged =
            identity_base.is_some_and(|(previous, _)| previous.sheets.len() == sheets.len());
        for (index, sheet) in sheets.iter().enumerate() {
            if cancelled() {
                return Err(WorkbookBuildError::Cancelled);
            }
            if identity_order_unchanged
                && identity_base
                    .and_then(|(previous, _)| previous.sheets.get(index))
                    .is_none_or(|previous| previous.id() != sheet.id())
            {
                identity_order_unchanged = false;
            }
            if sheet_id_index.insert(sheet.id(), index).is_some() {
                return Err(ValidationError::DuplicateSheetId {
                    value: sheet.id().get(),
                }
                .into());
            }
            let name_key = Box::<str>::from(sheet.name().lookup_key());
            if sheet_name_index.insert(name_key, index).is_some() {
                return Err(ValidationError::DuplicateSheetName {
                    name: sheet.name().as_str().to_owned(),
                }
                .into());
            }
        }
        let mut tab_ids = BTreeSet::new();
        let mut tab_names = BTreeSet::new();
        for tab in non_worksheet_tabs.iter() {
            if sheet_id_index.contains_key(&tab.id()) || !tab_ids.insert(tab.id()) {
                return Err(ValidationError::DuplicateSheetId {
                    value: tab.id().get(),
                }
                .into());
            }
            let name_key = tab.name().lookup_key();
            if sheet_name_index.contains_key(name_key) || !tab_names.insert(name_key) {
                return Err(ValidationError::DuplicateSheetName {
                    name: tab.name().as_str().to_owned(),
                }
                .into());
            }
        }
        let highest_sheet_id = sheet_id_index
            .keys()
            .chain(tab_ids.iter())
            .map(|id| id.get())
            .max()
            .unwrap_or(0);
        let mut defined_name_index = BTreeMap::<DefinedNameScope, BTreeMap<Box<str>, usize>>::new();
        let mut defined_name_keys = std::collections::BTreeSet::<Box<str>>::new();
        for (index, defined_name) in defined_names.iter().enumerate() {
            if cancelled() {
                return Err(WorkbookBuildError::Cancelled);
            }
            if let DefinedNameScope::Sheet(sheet_id) = defined_name.scope()
                && !sheet_id_index.contains_key(&sheet_id)
                && !tab_ids.contains(&sheet_id)
            {
                return Err(ValidationError::DefinedNameUnknownSheet {
                    sheet_id: sheet_id.get(),
                }
                .into());
            }
            let previous = defined_name_index
                .entry(defined_name.scope())
                .or_default()
                .insert(Box::from(defined_name.lookup_key()), index);
            if previous.is_some() {
                return Err(ValidationError::DuplicateDefinedName {
                    name: defined_name.name().to_owned(),
                }
                .into());
            }
            defined_name_keys.insert(Box::from(defined_name.lookup_key()));
        }
        let table_index = TableIndex::new_cancellable(&sheets, &defined_name_keys, cancelled)
            .map_err(|error| match error {
                TableIndexBuildError::Validation(error) => WorkbookBuildError::Validation(error),
                TableIndexBuildError::Cancelled => WorkbookBuildError::Cancelled,
            })?;
        if cancelled() {
            return Err(WorkbookBuildError::Cancelled);
        }
        let sheet_identity = if identity_order_unchanged {
            let (previous, touched_sheets) =
                identity_base.expect("unchanged identity order requires a previous workbook");
            let mut identity = previous.sheet_identity.clone();
            for sheet_id in touched_sheets {
                if cancelled() {
                    return Err(WorkbookBuildError::Cancelled);
                }
                let Some(index) = sheet_id_index.get(sheet_id).copied() else {
                    return Err(ValidationError::UnknownSheetId {
                        value: sheet_id.get(),
                    }
                    .into());
                };
                identity.insert(index as u128, sheets[index].clone());
            }
            identity
        } else {
            sheet_identity_store_cancellable(&sheets, cancelled)
                .map_err(|()| WorkbookBuildError::Cancelled)?
        };
        Ok(Self {
            sheet_identity,
            sheets,
            sheet_id_index,
            sheet_name_index,
            non_worksheet_tabs,
            highest_sheet_id,
            table_index,
            defined_names,
            defined_name_index,
            diagnostics,
            date_system,
            calculation_hints,
            source,
            provenance,
            external_books: identity_base.map_or_else(Arc::default, |(previous, _)| {
                Arc::clone(&previous.external_books)
            }),
            semantic_revision: 0,
            semantic_fingerprint: OnceLock::new(),
            analysis_cache: Arc::default(),
        })
    }

    /// Returns the stored cells of the workbooks this one links to.
    pub(crate) fn external_books(&self) -> &ExternalBooks {
        &self.external_books
    }

    /// Returns the worksheet, or the stored sheet of a linked workbook, at calculation index
    /// `index`.
    pub(crate) fn calculation_sheet(&self, index: usize) -> Option<&Sheet> {
        self.sheets
            .get(index)
            .or_else(|| self.external_books.sheet(index))
    }

    /// Returns sheets in workbook order.
    pub fn sheets(&self) -> &[Sheet] {
        &self.sheets
    }

    /// Returns defined names in workbook XML order.
    ///
    /// A built-in name (`_xlnm.`) the source repeats in one scope reads as its last definition,
    /// with an `xlsx.defined_name.superseded` diagnostic; repeating any other name fails the read.
    pub fn defined_names(&self) -> &[DefinedName] {
        &self.defined_names
    }

    pub(crate) fn defined_name(
        &self,
        scope: DefinedNameScope,
        name: &str,
    ) -> Option<(usize, &DefinedName)> {
        let names = self.defined_name_index.get(&scope)?;
        let key = case_insensitive_key(name);
        let index = *names.get(key.as_ref())?;
        Some((index, &self.defined_names[index]))
    }

    /// Returns deterministic read-time compatibility diagnostics.
    ///
    /// They report workbook content the snapshot does not model or read differently:
    ///
    /// - `xlsx.external_link` and `xlsx.macro`: links to other workbooks and VBA content, never
    ///   followed or executed.
    /// - `xlsx.sheet.non_worksheet`: a tab that is not a worksheet, as
    ///   [`Self::non_worksheet_tab_ids`] lists.
    /// - `xlsx.defined_name.superseded`: a repeated built-in name, as [`Self::defined_names`]
    ///   describes.
    /// - `xlsx.merged_range.*` and `xlsx.table.*`: entries [`Sheet::merged_ranges`] and
    ///   [`Sheet::tables`] leave out, and table metadata read differently.
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// Returns a sheet by stable ID.
    pub fn sheet_by_id(&self, id: SheetId) -> Option<&Sheet> {
        self.sheet_id_index
            .get(&id)
            .map(|index| &self.sheets[*index])
    }

    pub(crate) fn sheet_position(&self, id: SheetId) -> Option<usize> {
        self.sheet_id_index.get(&id).copied()
    }

    /// Returns a table by its workbook-global formula/UI display name.
    ///
    /// OOXML `displayName` values are workbook-global and case-insensitive even though each table
    /// is owned by its worksheet. The worksheet-local programmatic `name` is not a lookup key.
    pub fn table(&self, name: &str) -> Option<&Table> {
        let location = self.table_location(name)?;
        Some(&self.sheets[location.sheet_index].tables()[location.table_index])
    }

    /// Returns a table by its stable workbook-local identifier.
    pub fn table_by_id(&self, id: TableId) -> Option<&Table> {
        let location = self.table_location_by_id(id)?;
        Some(&self.sheets[location.sheet_index].tables()[location.table_index])
    }

    /// Returns a table column by the stable identities of its table and column.
    pub fn table_column_by_id(
        &self,
        table_id: TableId,
        column_id: TableColumnId,
    ) -> Option<&TableColumn> {
        let location = self.table_column_location_by_id(table_id, column_id)?;
        Some(
            &self.sheets[location.table.sheet_index].tables()[location.table.table_index].columns()
                [location.column_index],
        )
    }

    /// Returns a table column by stable table ID and case-insensitive column name.
    pub fn table_column(&self, table_id: TableId, name: &str) -> Option<&TableColumn> {
        let location = self.table_column_location(table_id, name)?;
        Some(
            &self.sheets[location.table.sheet_index].tables()[location.table.table_index].columns()
                [location.column_index],
        )
    }

    /// Returns the table whose full range contains one worksheet address.
    pub fn containing_table(&self, sheet_id: SheetId, address: CellAddress) -> Option<&Table> {
        let location = self.containing_table_location(sheet_id, address)?;
        Some(&self.sheets[location.sheet_index].tables()[location.table_index])
    }

    pub(crate) fn table_location(&self, name: &str) -> Option<TableLocation> {
        self.table_index.by_display_name(name)
    }

    pub(crate) fn table_location_by_id(&self, table_id: TableId) -> Option<TableLocation> {
        self.table_index.by_id(table_id)
    }

    pub(crate) fn table_column_location_by_id(
        &self,
        table_id: TableId,
        column_id: TableColumnId,
    ) -> Option<TableColumnLocation> {
        self.table_index.column_by_id(table_id, column_id)
    }

    pub(crate) fn table_column_location(
        &self,
        table_id: TableId,
        name: &str,
    ) -> Option<TableColumnLocation> {
        self.table_index.column_by_name(table_id, name)
    }

    pub(crate) fn containing_table_location(
        &self,
        sheet_id: SheetId,
        address: CellAddress,
    ) -> Option<TableLocation> {
        self.table_index.containing(sheet_id, address)
    }

    /// Returns a sheet using deterministic case-insensitive lookup.
    pub fn sheet_by_name(&self, name: &str) -> Option<&Sheet> {
        self.sheet_index_by_name(name)
            .map(|index| &self.sheets[index])
    }

    pub(crate) fn sheet_index_by_name(&self, name: &str) -> Option<usize> {
        let key = case_insensitive_key(name);
        self.sheet_name_index.get(key.as_ref()).copied()
    }

    /// Returns the tabs that are not worksheets, such as chartsheets, in tab order.
    pub(crate) const fn non_worksheet_tabs(&self) -> &NonWorksheetTabs {
        &self.non_worksheet_tabs
    }

    /// Returns the ID of each tab that is not a worksheet, such as a chartsheet, in tab order.
    ///
    /// Chartsheets, dialog sheets, macro sheets, and Excel 5 module sheets are such tabs. They hold
    /// no cells and are not calculated, but keep their position on save and count in SHEET, SHEETS,
    /// and the tab order. Their IDs stay taken: an added sheet receives an ID above every worksheet
    /// and tab ID.
    pub fn non_worksheet_tab_ids(&self) -> impl ExactSizeIterator<Item = SheetId> {
        self.non_worksheet_tabs.iter().map(NonWorksheetTab::id)
    }

    /// Returns the name of each tab that is not a worksheet, such as a chartsheet, in tab order.
    ///
    /// Such names stay taken: an added, renamed, or copied sheet cannot use one.
    pub fn non_worksheet_tab_names(&self) -> impl ExactSizeIterator<Item = &SheetName> {
        self.non_worksheet_tabs.iter().map(NonWorksheetTab::name)
    }

    /// Returns the highest sheet ID the workbook has used, counting tabs that are not worksheets
    /// and the sheets deleted in this draft or session, or `None` for a workbook without tabs.
    ///
    /// Within a draft or session a deleted sheet's ID is never reused: an added sheet receives an
    /// ID above this one. A saved file does not record deleted IDs, so opening it computes this
    /// from the tabs it declares, and a sheet added after reopening can take a deleted sheet's ID.
    pub fn highest_sheet_id(&self) -> Option<SheetId> {
        NonZeroU32::new(self.highest_sheet_id).map(SheetId)
    }

    /// Returns the number of workbook tabs, counting tabs that are not worksheets.
    pub(crate) fn tab_count(&self) -> usize {
        self.sheets.len() + self.non_worksheet_tabs.len()
    }

    /// Returns each tab's ID and visibility in tab order, tabs that are not worksheets included.
    pub(crate) fn tab_order(&self) -> Vec<(SheetId, SheetVisibility)> {
        self.non_worksheet_tabs.in_tab_order(
            self.sheets
                .iter()
                .map(|sheet| (sheet.id(), sheet.visibility())),
            |tab| (tab.id(), tab.visibility()),
        )
    }

    /// Returns the zero-based tab position of the worksheet at `worksheet_index`.
    pub(crate) fn worksheet_tab_position(&self, worksheet_index: usize) -> usize {
        self.non_worksheet_tabs.worksheet_position(worksheet_index)
    }

    /// Returns the zero-based tab position of any worksheet or non-worksheet tab.
    pub(crate) fn sheet_tab_position(&self, id: SheetId) -> Option<usize> {
        self.sheet_position(id)
            .map(|index| self.worksheet_tab_position(index))
            .or_else(|| {
                self.non_worksheet_tabs
                    .by_id(id)
                    .map(NonWorksheetTab::position)
            })
    }

    /// Returns the zero-based tab position of the case-insensitively named tab.
    pub(crate) fn tab_position_by_name(&self, name: &str) -> Option<usize> {
        let key = case_insensitive_key(name);
        self.sheet_name_index
            .get(key.as_ref())
            .map(|index| self.worksheet_tab_position(*index))
            .or_else(|| {
                self.non_worksheet_tabs
                    .by_lookup_key(key.as_ref())
                    .map(NonWorksheetTab::position)
            })
    }

    /// Returns the workbook date system.
    pub const fn date_system(&self) -> DateSystem {
        self.date_system
    }

    /// Returns calculation metadata without initiating recalculation.
    pub const fn calculation_hints(&self) -> CalculationHints {
        self.calculation_hints
    }

    /// Returns non-sensitive source metadata.
    pub const fn source(&self) -> WorkbookSource {
        self.source
    }

    /// Returns snapshot provenance.
    pub const fn provenance(&self) -> &Provenance {
        &self.provenance
    }

    /// Returns the monotonic semantic revision associated with this snapshot.
    pub const fn semantic_revision(&self) -> u64 {
        self.semantic_revision
    }

    /// Returns the versioned, history-independent semantic fingerprint.
    pub fn fingerprint(&self) -> WorkbookFingerprint {
        WorkbookFingerprint::current(
            self.semantic_fingerprint_cancellable(&|| false)
                .expect("non-cancellable fingerprinting cannot be cancelled"),
        )
    }

    pub(crate) fn semantic_fingerprint_cancellable(
        &self,
        cancelled: &impl Fn() -> bool,
    ) -> Result<[u8; 32], ()> {
        if let Some(fingerprint) = self.semantic_fingerprint.get() {
            return Ok(*fingerprint);
        }
        let fingerprint =
            crate::calculation::identity::workbook_fingerprint_cancellable(self, cancelled)?;
        let _ = self.semantic_fingerprint.set(fingerprint);
        Ok(*self
            .semantic_fingerprint
            .get()
            .expect("semantic fingerprint was initialized"))
    }

    pub(crate) fn semantic_sheet_tree_fingerprint_cancellable(
        &self,
        cancelled: &impl Fn() -> bool,
    ) -> Result<[u8; 32], ()> {
        self.sheet_identity.semantic_fingerprint_cancellable(
            &|entries| {
                crate::calculation::identity::sheet_tree_leaf_fingerprint_cancellable(
                    entries.entries(),
                    entries.len(),
                    cancelled,
                )
            },
            &crate::calculation::identity::sheet_tree_node_fingerprint,
            cancelled,
        )
    }

    pub(crate) fn analysis_cache(&self) -> &crate::calculation::WorkbookAnalysisCache {
        &self.analysis_cache
    }

    /// Records that IDs through `highest_sheet_id` are taken, by sheets an edit deleted as well as
    /// by the current ones, so a later added sheet is never given a deleted sheet's ID.
    pub(crate) fn with_highest_sheet_id(mut self, highest_sheet_id: u32) -> Self {
        self.highest_sheet_id = self.highest_sheet_id.max(highest_sheet_id);
        self
    }

    /// Sets the stored cells of the workbooks this one links to. Only for a snapshot just built,
    /// which has cached no fingerprint or analysis.
    pub(crate) fn with_external_books(mut self, external_books: ExternalBooks) -> Self {
        self.external_books = Arc::new(external_books);
        self
    }

    pub(crate) fn with_semantic_revision(mut self, semantic_revision: u64) -> Self {
        if self.semantic_revision != semantic_revision {
            self.analysis_cache = Arc::default();
        }
        self.semantic_revision = semantic_revision;
        self
    }
}

fn sheet_identity_store_cancellable(
    sheets: &[Sheet],
    cancelled: &impl Fn() -> bool,
) -> Result<PersistentRadixMap<Sheet>, ()> {
    PersistentRadixMap::from_sorted_iter_cancellable(
        sheets
            .iter()
            .enumerate()
            .map(|(index, sheet)| (index as u128, sheet.clone())),
        cancelled,
    )
}

fn case_insensitive_key(value: &str) -> Cow<'_, str> {
    if value.is_ascii() {
        if value.bytes().any(|byte| byte.is_ascii_uppercase()) {
            Cow::Owned(value.to_ascii_lowercase())
        } else {
            Cow::Borrowed(value)
        }
    } else {
        Cow::Owned(value.chars().flat_map(char::to_lowercase).collect())
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        CellAddress, CellContent, CellValue, NumberFormat, Sheet, SheetId, SheetName,
        SheetVisibility,
    };

    #[test]
    fn cells_in_walks_the_stored_cells_of_a_rectangle_in_row_major_order() {
        let mut sheet = Sheet::new(
            SheetId::new(1).expect("sheet ID"),
            SheetName::new("S").expect("sheet name"),
            SheetVisibility::Visible,
        );
        for row in 1..=60 {
            for column in (1..=30).filter(|column| (row * 7 + column) % 3 != 0) {
                sheet.upsert_cell(
                    CellAddress::from_indices(row, column).expect("address"),
                    CellContent::Literal(CellValue::number(1.0).expect("number")),
                    NumberFormat::default(),
                );
            }
        }
        // Narrow windows over the 30 columns step past more cells than the walk takes before it
        // jumps to the next row.
        for (rows, columns) in [
            (1..=60, 1..=30),
            (5..=40, 12..=12),
            (5..=40, 2..=3),
            (1..=1, 30..=30),
            (59..=80, 29..=40),
            (61..=70, 1..=30),
            (20..=25, 31..=40),
        ] {
            let expected = sheet
                .cells()
                .map(crate::Cell::address)
                .filter(|address| {
                    rows.contains(&address.row().get()) && columns.contains(&address.column().get())
                })
                .collect::<Vec<_>>();
            let walked = sheet
                .cells_in(rows.clone(), columns.clone())
                .map(crate::Cell::address)
                .collect::<Vec<_>>();
            assert_eq!(walked, expected, "{rows:?} {columns:?}");
        }
    }
}
