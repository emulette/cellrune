//! Typed edit conversion, staging, and guarded installation.

use std::collections::BTreeMap;

use cellrune::{
    CalculationHints, CalculationMode, CancellationToken, CellAddress, CellRange, Column,
    DateSystem, DefinedName, DefinedNameScope, EditBatch, FormulaText, ImportedSheet, NumberFormat,
    NumberFormatKind, PreparedEditBatch, Row, SheetId, SheetName, SheetVisibility, TableColumnId,
    TableColumnName, TableId, TableName, WorkbookChange, WorkbookSnapshot,
};

use super::WorkbookSession;
use crate::authoring_dto::sheet_change;
use crate::convert::{edit_receipt, edit_receipt_v2, value_from_dto};
use crate::format_convert::format_change;
use crate::validation_dto::validation_change;
use crate::{
    EditBatchDto, EditBatchV2Dto, EditReceiptDto, EditReceiptV2Dto, InteropError, TableChangeV2Dto,
    WorkbookChangeDto, WorkbookChangeV2Dto, WritableCellValueDto,
};

impl WorkbookSession {
    /// Applies a typed edit batch atomically after checking the expected revision.
    ///
    /// # Errors
    ///
    /// Returns a stable revision, input, resource, or workbook-validation error. A failure leaves
    /// the workbook and installed calculation unchanged.
    pub fn apply_changes(
        &mut self,
        expected_revision: u64,
        batch: EditBatchDto,
    ) -> Result<EditReceiptDto, InteropError> {
        let prepared = self.prepare_changes(expected_revision, batch)?;
        self.install_changes(prepared)
    }

    /// Stages a typed edit batch without changing the live workbook session.
    ///
    /// # Errors
    ///
    /// Returns the same stable validation and revision errors as [`Self::apply_changes`].
    pub fn prepare_changes(
        &self,
        expected_revision: u64,
        batch: EditBatchDto,
    ) -> Result<PreparedChanges, InteropError> {
        let batch = convert_edit_batch(self.engine.workbook(), batch, &|| false)?;
        let prepared = self.engine.prepare_changes(expected_revision, batch)?;
        let receipt = edit_receipt(prepared.workbook(), prepared.receipt());
        Ok(PreparedChanges { prepared, receipt })
    }

    /// Stages a typed edit batch with cooperative cancellation.
    ///
    /// # Errors
    ///
    /// Returns the same errors as [`Self::prepare_changes`] plus `session.cancelled` when
    /// cancellation is requested before staging completes.
    pub fn prepare_changes_cancellable(
        &self,
        expected_revision: u64,
        batch: EditBatchDto,
        cancellation: &CancellationToken,
    ) -> Result<PreparedChanges, InteropError> {
        let cancelled = || cancellation.is_cancelled();
        let batch = convert_edit_batch(self.engine.workbook(), batch, &cancelled)?;
        let prepared =
            self.engine
                .prepare_changes_cancellable(expected_revision, batch, cancellation)?;
        let receipt = edit_receipt(prepared.workbook(), prepared.receipt());
        Ok(PreparedChanges { prepared, receipt })
    }

    /// Installs a previously staged edit batch if its source revision remains current.
    ///
    /// # Errors
    ///
    /// Returns a stable revision error without changing the session when the prepared batch is
    /// stale.
    pub fn install_changes(
        &mut self,
        prepared: PreparedChanges,
    ) -> Result<EditReceiptDto, InteropError> {
        let PreparedChanges { prepared, receipt } = prepared;
        let semantic_identity_changed = receipt.base_revision != receipt.result_revision;
        let previous = self.sheet_names();
        self.engine.install_changes(prepared)?;
        self.remember_deleted_sheets(previous);
        if semantic_identity_changed {
            self.invalidate_preview_for_mutation();
        }
        Ok(receipt)
    }

    /// Reads the worksheet `sheet` of this session for [`Self::import_sheet`] into another, as
    /// Excel copies a sheet into another workbook. The read sheet owns its content, so it can be
    /// imported after this session is released, into any session.
    ///
    /// # Errors
    ///
    /// Returns `interop.sheet.not_found` for a missing sheet and
    /// `validation.sheet_import_unsupported` naming content the import cannot carry.
    pub fn read_sheet_for_import(&self, sheet: &str) -> Result<ImportedSheet, InteropError> {
        let sheet_id = self
            .engine
            .workbook()
            .sheet_by_name(sheet)
            .ok_or_else(InteropError::sheet_not_found)?
            .id();
        Ok(ImportedSheet::from_draft(self.engine.draft(), sheet_id)?)
    }

    /// Imports a sheet read with [`Self::read_sheet_for_import`] at zero-based tab `position`
    /// after checking the expected revision. The receipt's `created_sheet_ids` holds the new
    /// sheet, and its inverse removes it again.
    ///
    /// # Errors
    ///
    /// Returns `validation.sheet_import_unsupported` for a different date system and the same
    /// revision and validation errors as [`Self::apply_changes`].
    pub fn import_sheet(
        &mut self,
        expected_revision: u64,
        imported: ImportedSheet,
        position: usize,
    ) -> Result<EditReceiptDto, InteropError> {
        let batch = EditBatch::new([WorkbookChange::import_sheet(imported, position)]);
        let prepared = self.engine.prepare_changes(expected_revision, batch)?;
        let receipt = edit_receipt(prepared.workbook(), prepared.receipt());
        self.install_changes(PreparedChanges { prepared, receipt })
    }

    /// Applies an edit-schema-v2 batch, including stable-ID table authoring.
    ///
    /// # Errors
    ///
    /// Returns the same stable revision, input, resource, and workbook-validation errors as
    /// [`Self::apply_changes`].
    pub fn apply_changes_v2(
        &mut self,
        expected_revision: u64,
        batch: EditBatchV2Dto,
    ) -> Result<EditReceiptV2Dto, InteropError> {
        let prepared = self.prepare_changes_v2(expected_revision, batch)?;
        self.install_changes_v2(prepared)
    }

    /// Stages an edit-schema-v2 batch without changing the live workbook session.
    ///
    /// # Errors
    ///
    /// Returns the same errors as [`Self::apply_changes_v2`].
    pub fn prepare_changes_v2(
        &self,
        expected_revision: u64,
        batch: EditBatchV2Dto,
    ) -> Result<PreparedChangesV2, InteropError> {
        let batch = convert_edit_batch_v2(self.engine.workbook(), batch, &|| false)?;
        let prepared = self.engine.prepare_changes(expected_revision, batch)?;
        let receipt = edit_receipt_v2(prepared.workbook(), prepared.receipt());
        Ok(PreparedChangesV2 { prepared, receipt })
    }

    /// Stages an edit-schema-v2 batch with cooperative cancellation.
    ///
    /// # Errors
    ///
    /// Returns the same errors as [`Self::prepare_changes_v2`] plus `session.cancelled` when
    /// cancellation is requested before staging completes.
    pub fn prepare_changes_v2_cancellable(
        &self,
        expected_revision: u64,
        batch: EditBatchV2Dto,
        cancellation: &CancellationToken,
    ) -> Result<PreparedChangesV2, InteropError> {
        let cancelled = || cancellation.is_cancelled();
        let batch = convert_edit_batch_v2(self.engine.workbook(), batch, &cancelled)?;
        let prepared =
            self.engine
                .prepare_changes_cancellable(expected_revision, batch, cancellation)?;
        let receipt = edit_receipt_v2(prepared.workbook(), prepared.receipt());
        Ok(PreparedChangesV2 { prepared, receipt })
    }

    /// Installs a previously staged edit-schema-v2 batch.
    ///
    /// # Errors
    ///
    /// Returns a stable revision error without changing the session when the prepared batch is
    /// stale.
    pub fn install_changes_v2(
        &mut self,
        prepared: PreparedChangesV2,
    ) -> Result<EditReceiptV2Dto, InteropError> {
        let PreparedChangesV2 { prepared, receipt } = prepared;
        let semantic_identity_changed =
            receipt.receipt.base_revision != receipt.receipt.result_revision;
        let previous = self.sheet_names();
        self.engine.install_changes(prepared)?;
        self.remember_deleted_sheets(previous);
        if semantic_identity_changed {
            self.invalidate_preview_for_mutation();
        }
        Ok(receipt)
    }

    /// Sets a typed literal value or clears a cell when the value is blank.
    ///
    /// # Errors
    ///
    /// Returns a typed input or validation error for an unknown sheet, invalid address, non-finite
    /// number, or unrecognized Excel error value.
    pub fn set_value(
        &mut self,
        sheet: &str,
        address: &str,
        value: WritableCellValueDto,
    ) -> Result<(), InteropError> {
        let revision = self.engine.workbook().semantic_revision();
        self.apply_changes(
            revision,
            EditBatchDto {
                changes: vec![WorkbookChangeDto::SetValue {
                    sheet: sheet.to_owned(),
                    address: address.to_owned(),
                    value,
                }],
            },
        )?;
        Ok(())
    }

    /// Sets a user-entered formula and optionally marks it as a dynamic-array formula.
    ///
    /// `formula` must begin with `=`. `dynamic_range`, when supplied, uses `A1:B2` notation and
    /// must start at `address`.
    ///
    /// # Errors
    ///
    /// Returns a typed input or validation error for an unknown sheet, invalid address or range,
    /// or invalid formula text.
    pub fn set_formula(
        &mut self,
        sheet: &str,
        address: &str,
        formula: &str,
        dynamic_range: Option<&str>,
    ) -> Result<(), InteropError> {
        let revision = self.engine.workbook().semantic_revision();
        self.apply_changes(
            revision,
            EditBatchDto {
                changes: vec![WorkbookChangeDto::SetFormula {
                    sheet: sheet.to_owned(),
                    address: address.to_owned(),
                    formula: formula.to_owned(),
                    dynamic_range: dynamic_range.map(str::to_owned),
                    dynamic_array: false,
                }],
            },
        )?;
        Ok(())
    }

    /// Clears one sparse cell and returns whether it existed.
    ///
    /// # Errors
    ///
    /// Returns a typed input or validation error for an unknown sheet or invalid address.
    pub fn clear_cell(&mut self, sheet: &str, address: &str) -> Result<bool, InteropError> {
        let existed = self
            .engine
            .workbook()
            .sheet_by_name(sheet)
            .and_then(|sheet| {
                CellAddress::from_a1(address)
                    .ok()
                    .and_then(|address| sheet.cell(address))
            })
            .is_some();
        let revision = self.engine.workbook().semantic_revision();
        self.apply_changes(
            revision,
            EditBatchDto {
                changes: vec![WorkbookChangeDto::ClearCell {
                    sheet: sheet.to_owned(),
                    address: address.to_owned(),
                }],
            },
        )?;
        Ok(existed)
    }

    /// Adds a visible worksheet and returns its stable workbook-local ID.
    ///
    /// # Errors
    ///
    /// Returns a validation error for an invalid or duplicate sheet name.
    pub fn add_sheet(&mut self, name: &str) -> Result<u32, InteropError> {
        let revision = self.engine.workbook().semantic_revision();
        let receipt = self.apply_changes(
            revision,
            EditBatchDto {
                changes: vec![WorkbookChangeDto::AddSheet {
                    name: name.to_owned(),
                }],
            },
        )?;
        receipt
            .created_sheet_ids
            .first()
            .copied()
            .ok_or_else(InteropError::sheet_creation_failed)
    }

    /// Renames a worksheet and rewrites matching formula and defined-name references.
    ///
    /// # Errors
    ///
    /// Returns a typed input or validation error for an unknown sheet or invalid new name.
    pub fn rename_sheet(&mut self, current_name: &str, new_name: &str) -> Result<(), InteropError> {
        let revision = self.engine.workbook().semantic_revision();
        self.apply_changes(
            revision,
            EditBatchDto {
                changes: vec![WorkbookChangeDto::RenameSheet {
                    sheet: current_name.to_owned(),
                    new_name: new_name.to_owned(),
                }],
            },
        )?;
        Ok(())
    }

    /// Deletes a worksheet with its scoped names and tables, turning references to them in the
    /// remaining formulas and names into `#REF!`.
    ///
    /// # Errors
    ///
    /// Returns a typed input or validation error for an unknown sheet or the last visible sheet.
    pub fn delete_sheet(&mut self, name: &str) -> Result<(), InteropError> {
        let revision = self.engine.workbook().semantic_revision();
        self.apply_changes(
            revision,
            EditBatchDto {
                changes: vec![WorkbookChangeDto::DeleteSheet {
                    sheet: name.to_owned(),
                }],
            },
        )?;
        Ok(())
    }
}

/// A typed workbook edit batch staged for guarded installation.
#[derive(Debug)]
pub struct PreparedChanges {
    prepared: PreparedEditBatch,
    receipt: EditReceiptDto,
}

/// A typed edit-schema-v2 batch staged for guarded installation.
#[derive(Debug)]
pub struct PreparedChangesV2 {
    prepared: PreparedEditBatch,
    receipt: EditReceiptV2Dto,
}

impl PreparedChangesV2 {
    /// Returns the exact v2 receipt that installation would commit.
    pub const fn receipt(&self) -> &EditReceiptV2Dto {
        &self.receipt
    }
}

impl PreparedChanges {
    /// Returns the exact receipt that installation would commit.
    pub const fn receipt(&self) -> &EditReceiptDto {
        &self.receipt
    }
}

pub(crate) fn parse_range(value: &str) -> Result<CellRange, InteropError> {
    let (start, end) = value.split_once(':').unwrap_or((value, value));
    Ok(CellRange::new(
        CellAddress::from_a1(start)?,
        CellAddress::from_a1(end)?,
    )?)
}

fn convert_edit_batch(
    workbook: &WorkbookSnapshot,
    batch: EditBatchDto,
    cancelled: &impl Fn() -> bool,
) -> Result<EditBatch, InteropError> {
    let mut converter = ChangeConverter::new(workbook);
    let mut changes = Vec::with_capacity(batch.changes.len());
    for change in batch.changes {
        if cancelled() {
            return Err(InteropError::edit_cancelled());
        }
        changes.push(converter.convert(change)?);
    }
    Ok(EditBatch::new(changes))
}

/// Sheets by case-insensitive name, each with its ID and current spelling.
type SheetMap = BTreeMap<String, (SheetId, SheetName)>;

/// Converts operations in batch order, resolving each sheet name against the sheets earlier
/// operations added, renamed, copied, or deleted.
struct ChangeConverter {
    sheets: SheetMap,
    /// The tabs that are not worksheets, such as chartsheets, by case-insensitive name: a move
    /// reaches them, and a copy cannot take their names.
    non_worksheet_tabs: BTreeMap<String, SheetId>,
    maximum_sheet_id: u32,
}

impl ChangeConverter {
    fn new(workbook: &WorkbookSnapshot) -> Self {
        Self {
            sheets: workbook
                .sheets()
                .iter()
                .map(|sheet| {
                    (
                        case_insensitive_key(sheet.name().as_str()),
                        (sheet.id(), sheet.name().clone()),
                    )
                })
                .collect(),
            non_worksheet_tabs: workbook
                .non_worksheet_tab_names()
                .map(|name| case_insensitive_key(name.as_str()))
                .zip(workbook.non_worksheet_tab_ids())
                .collect(),
            // A draft never reuses a deleted sheet's ID, so an added sheet's ID follows the
            // highest one the workbook has used.
            maximum_sheet_id: workbook.highest_sheet_id().map_or(0, SheetId::get),
        }
    }

    fn resolve(&self, name: &str) -> Result<SheetId, InteropError> {
        resolve_sheet_map(&self.sheets, name)
    }

    fn convert(&mut self, change: WorkbookChangeDto) -> Result<WorkbookChange, InteropError> {
        let sheets = &mut self.sheets;
        let maximum_sheet_id = &mut self.maximum_sheet_id;
        let non_worksheet_tabs = &self.non_worksheet_tabs;
        Ok(match change {
            WorkbookChangeDto::SetValue {
                sheet,
                address,
                value,
            } => WorkbookChange::set_cell_value(
                resolve_sheet_map(sheets, &sheet)?,
                CellAddress::from_a1(&address)?,
                value_from_dto(value)?,
            ),
            WorkbookChangeDto::SetFormula {
                sheet,
                address,
                formula,
                dynamic_range,
                dynamic_array,
            } => {
                let sheet_id = resolve_sheet_map(sheets, &sheet)?;
                let address = CellAddress::from_a1(&address)?;
                let formula = FormulaText::from_user_input(&formula)?;
                match dynamic_range {
                    Some(range) => WorkbookChange::set_cell_dynamic_formula(
                        sheet_id,
                        address,
                        formula,
                        Some(parse_range(&range)?),
                    )?,
                    None if dynamic_array => {
                        WorkbookChange::set_cell_dynamic_formula(sheet_id, address, formula, None)?
                    }
                    None => WorkbookChange::set_cell_formula(sheet_id, address, formula),
                }
            }
            WorkbookChangeDto::ClearCell { sheet, address } => WorkbookChange::clear_cell(
                resolve_sheet_map(sheets, &sheet)?,
                CellAddress::from_a1(&address)?,
            ),
            WorkbookChangeDto::SetNumberFormat {
                sheet,
                address,
                id,
                code,
                format_kind,
            } => {
                let kind = parse_number_format_kind(&format_kind)?;
                let number_format = match code {
                    Some(code) => NumberFormat::custom(id, code, kind)?,
                    None => NumberFormat::built_in(id, kind)?,
                };
                WorkbookChange::set_cell_number_format(
                    resolve_sheet_map(sheets, &sheet)?,
                    CellAddress::from_a1(&address)?,
                    number_format,
                )
            }
            WorkbookChangeDto::AddSheet { name } => {
                let name = SheetName::new(name)?;
                let key = case_insensitive_key(name.as_str());
                if sheets.contains_key(&key) {
                    return Err(InteropError::invalid_change(
                        "added sheet name is already present".to_owned(),
                    ));
                }
                sheets.insert(key, (next_sheet_id(maximum_sheet_id)?, name.clone()));
                WorkbookChange::add_sheet(name)
            }
            WorkbookChangeDto::RenameSheet { sheet, new_name } => {
                let sheet_id = resolve_sheet_map(sheets, &sheet)?;
                let new_name = SheetName::new(new_name)?;
                let old_key = case_insensitive_key(&sheet);
                let new_key = case_insensitive_key(new_name.as_str());
                if sheets
                    .get(&new_key)
                    .is_some_and(|(existing, _)| *existing != sheet_id)
                {
                    return Err(InteropError::invalid_change(
                        "renamed sheet name is already present".to_owned(),
                    ));
                }
                sheets.remove(&old_key);
                sheets.insert(new_key, (sheet_id, new_name.clone()));
                WorkbookChange::rename_sheet(sheet_id, new_name)
            }
            WorkbookChangeDto::DeleteSheet { sheet } => {
                let sheet_id = resolve_sheet_map(sheets, &sheet)?;
                sheets.remove(&case_insensitive_key(&sheet));
                WorkbookChange::delete_sheet(sheet_id)
            }
            WorkbookChangeDto::MoveSheet { sheet, position } => {
                let sheet_id = match non_worksheet_tabs.get(&case_insensitive_key(&sheet)) {
                    Some(sheet_id) => *sheet_id,
                    None => resolve_sheet_map(sheets, &sheet)?,
                };
                WorkbookChange::move_sheet(sheet_id, position as usize)
            }
            WorkbookChangeDto::CopySheet { sheet, position } => {
                let (sheet_id, name) = sheets
                    .get(&case_insensitive_key(&sheet))
                    .cloned()
                    .ok_or_else(InteropError::sheet_not_found)?;
                // The core names the copy against every tab name, as Excel does.
                let copy_name = name.copy_name(|candidate| {
                    let key = case_insensitive_key(candidate);
                    sheets.contains_key(&key) || non_worksheet_tabs.contains_key(&key)
                });
                sheets.insert(
                    case_insensitive_key(copy_name.as_str()),
                    (next_sheet_id(maximum_sheet_id)?, copy_name),
                );
                WorkbookChange::copy_sheet(sheet_id, position as usize)
            }
            WorkbookChangeDto::SetSheetVisibility { sheet, visibility } => {
                WorkbookChange::set_sheet_visibility(
                    resolve_sheet_map(sheets, &sheet)?,
                    parse_visibility(&visibility)?,
                )
            }
            WorkbookChangeDto::SetSheetAutoFilter { sheet, range } => {
                WorkbookChange::set_sheet_auto_filter(
                    resolve_sheet_map(sheets, &sheet)?,
                    range.as_deref().map(parse_range).transpose()?,
                )
            }
            WorkbookChangeDto::SetDefinedName {
                name,
                scope_sheet,
                formula,
                hidden,
            } => {
                let scope = parse_defined_name_scope(sheets, scope_sheet.as_deref())?;
                WorkbookChange::set_defined_name(DefinedName::new(
                    name,
                    scope,
                    FormulaText::from_user_input(&formula)?,
                    hidden,
                )?)
            }
            WorkbookChangeDto::RemoveDefinedName { name, scope_sheet } => {
                WorkbookChange::remove_defined_name(
                    parse_defined_name_scope(sheets, scope_sheet.as_deref())?,
                    name,
                )
            }
            WorkbookChangeDto::RenameDefinedName {
                name,
                scope_sheet,
                new_name,
            } => WorkbookChange::rename_defined_name(
                parse_defined_name_scope(sheets, scope_sheet.as_deref())?,
                name,
                new_name,
            ),
            WorkbookChangeDto::SetDateSystem { date_system } => {
                WorkbookChange::set_date_system(match date_system.as_str() {
                    "excel_1900" => DateSystem::Excel1900,
                    "excel_1904" => DateSystem::Excel1904,
                    _ => {
                        return Err(InteropError::invalid_change(
                            "date_system must be excel_1900 or excel_1904".to_owned(),
                        ));
                    }
                })
            }
            WorkbookChangeDto::InsertRows { sheet, row, count } => WorkbookChange::insert_rows(
                resolve_sheet_map(sheets, &sheet)?,
                Row::new(row)?,
                count,
            )?,
            WorkbookChangeDto::DeleteRows { sheet, first, last } => WorkbookChange::delete_rows(
                resolve_sheet_map(sheets, &sheet)?,
                Row::new(first)?,
                Row::new(last)?,
            )?,
            WorkbookChangeDto::InsertColumns {
                sheet,
                column,
                count,
            } => WorkbookChange::insert_columns(
                resolve_sheet_map(sheets, &sheet)?,
                Column::new(column)?,
                count,
            )?,
            WorkbookChangeDto::DeleteColumns { sheet, first, last } => {
                WorkbookChange::delete_columns(
                    resolve_sheet_map(sheets, &sheet)?,
                    Column::new(first)?,
                    Column::new(last)?,
                )?
            }
            WorkbookChangeDto::MoveRows {
                sheet,
                first,
                last,
                destination,
            } => WorkbookChange::move_rows(
                resolve_sheet_map(sheets, &sheet)?,
                Row::new(first)?,
                Row::new(last)?,
                Row::new(destination)?,
            )?,
            WorkbookChangeDto::MoveColumns {
                sheet,
                first,
                last,
                destination,
            } => WorkbookChange::move_columns(
                resolve_sheet_map(sheets, &sheet)?,
                Column::new(first)?,
                Column::new(last)?,
                Column::new(destination)?,
            )?,
            WorkbookChangeDto::MoveRange {
                sheet,
                source,
                destination,
            } => WorkbookChange::move_range(
                resolve_sheet_map(sheets, &sheet)?,
                parse_range(&source)?,
                CellAddress::from_a1(&destination)?,
            )?,
            WorkbookChangeDto::CopyRange {
                sheet,
                source,
                destination_sheet,
                destination,
            } => {
                let sheet_id = resolve_sheet_map(sheets, &sheet)?;
                let destination_sheet_id = match destination_sheet {
                    Some(name) => resolve_sheet_map(sheets, &name)?,
                    None => sheet_id,
                };
                WorkbookChange::copy_range(
                    sheet_id,
                    parse_range(&source)?,
                    destination_sheet_id,
                    parse_range(&destination)?,
                )?
            }
            WorkbookChangeDto::SetCalculationHints {
                mode,
                calculation_id,
                full_calculation_on_load,
                force_full_calculation,
                iterative_calculation,
            } => WorkbookChange::set_calculation_hints(
                CalculationHints::new(
                    mode.as_deref().map(parse_calculation_mode).transpose()?,
                    calculation_id,
                    full_calculation_on_load,
                    force_full_calculation,
                )
                .with_iterative_calculation(iterative_calculation),
            ),
        })
    }
}

pub(super) fn convert_edit_batch_v2(
    workbook: &WorkbookSnapshot,
    batch: EditBatchV2Dto,
    cancelled: &impl Fn() -> bool,
) -> Result<EditBatch, InteropError> {
    let mut converter = ChangeConverter::new(workbook);
    let mut changes = Vec::with_capacity(batch.changes.len());
    for change in batch.changes {
        if cancelled() {
            return Err(InteropError::edit_cancelled());
        }
        changes.push(match change {
            WorkbookChangeV2Dto::V1(change) => converter.convert(change)?,
            WorkbookChangeV2Dto::Table(change) => table_change(&converter, change)?,
            WorkbookChangeV2Dto::Format(change) => {
                format_change(converter.resolve(change.sheet())?, change)?
            }
            WorkbookChangeV2Dto::Validation(change) => {
                validation_change(converter.resolve(change.sheet())?, change)?
            }
            WorkbookChangeV2Dto::Sheet(change) => {
                sheet_change(converter.resolve(change.sheet())?, change)?
            }
        });
    }
    Ok(EditBatch::new(changes))
}

fn table_change(
    converter: &ChangeConverter,
    change: TableChangeV2Dto,
) -> Result<WorkbookChange, InteropError> {
    Ok(match change {
        TableChangeV2Dto::RenameTable {
            table_id,
            new_display_name,
        } => {
            WorkbookChange::rename_table(TableId::new(table_id)?, TableName::new(new_display_name)?)
        }
        TableChangeV2Dto::RenameTableColumn {
            table_id,
            column_id,
            new_name,
        } => WorkbookChange::rename_table_column(
            TableId::new(table_id)?,
            TableColumnId::new(column_id)?,
            TableColumnName::new(new_name)?,
        ),
        TableChangeV2Dto::ResizeTableRows {
            table_id,
            first_data_row,
            last_data_row,
        } => WorkbookChange::resize_table_rows(
            TableId::new(table_id)?,
            Row::new(first_data_row)?,
            Row::new(last_data_row)?,
        )?,
        TableChangeV2Dto::CreateTable { sheet, range, name } => WorkbookChange::create_table(
            converter.resolve(&sheet)?,
            parse_range(&range)?,
            name.map(TableName::new).transpose()?,
        ),
        TableChangeV2Dto::SetTableRange { table_id, range } => {
            WorkbookChange::set_table_range(TableId::new(table_id)?, parse_range(&range)?)
        }
        TableChangeV2Dto::ConvertTableToRange { table_id } => {
            WorkbookChange::convert_table_to_range(TableId::new(table_id)?)
        }
        TableChangeV2Dto::WidenTableColumns { table_id, range } => {
            WorkbookChange::widen_table_columns(TableId::new(table_id)?, parse_range(&range)?)
        }
        TableChangeV2Dto::WidenSheetAutoFilter { sheet, range } => {
            WorkbookChange::widen_sheet_auto_filter(
                converter.resolve(&sheet)?,
                parse_range(&range)?,
            )
        }
    })
}

/// Returns the ID the core assigns the next added or copied sheet.
fn next_sheet_id(maximum_sheet_id: &mut u32) -> Result<SheetId, InteropError> {
    *maximum_sheet_id = maximum_sheet_id
        .checked_add(1)
        .ok_or_else(InteropError::sheet_creation_failed)?;
    Ok(SheetId::new(*maximum_sheet_id)?)
}

fn resolve_sheet_map(sheets: &SheetMap, name: &str) -> Result<SheetId, InteropError> {
    sheets
        .get(&case_insensitive_key(name))
        .map(|(sheet_id, _)| *sheet_id)
        .ok_or_else(InteropError::sheet_not_found)
}

fn parse_number_format_kind(value: &str) -> Result<NumberFormatKind, InteropError> {
    match value {
        "general" => Ok(NumberFormatKind::General),
        "number" => Ok(NumberFormatKind::Number),
        "date" => Ok(NumberFormatKind::Date),
        "time" => Ok(NumberFormatKind::Time),
        "date_time" => Ok(NumberFormatKind::DateTime),
        "duration" => Ok(NumberFormatKind::Duration),
        "text" => Ok(NumberFormatKind::Text),
        _ => Err(InteropError::invalid_change(
            "format_kind is not recognized".to_owned(),
        )),
    }
}

fn parse_visibility(value: &str) -> Result<SheetVisibility, InteropError> {
    match value {
        "visible" => Ok(SheetVisibility::Visible),
        "hidden" => Ok(SheetVisibility::Hidden),
        "very_hidden" => Ok(SheetVisibility::VeryHidden),
        _ => Err(InteropError::invalid_change(
            "visibility is not recognized".to_owned(),
        )),
    }
}

fn parse_defined_name_scope(
    sheets: &SheetMap,
    scope_sheet: Option<&str>,
) -> Result<DefinedNameScope, InteropError> {
    scope_sheet.map_or(Ok(DefinedNameScope::Workbook), |sheet| {
        resolve_sheet_map(sheets, sheet).map(DefinedNameScope::Sheet)
    })
}

fn parse_calculation_mode(value: &str) -> Result<CalculationMode, InteropError> {
    match value {
        "automatic" => Ok(CalculationMode::Automatic),
        "automatic_except_data_tables" => Ok(CalculationMode::AutomaticExceptDataTables),
        "manual" => Ok(CalculationMode::Manual),
        _ => Err(InteropError::invalid_change(
            "calculation mode is not recognized".to_owned(),
        )),
    }
}

fn case_insensitive_key(value: &str) -> String {
    value.chars().flat_map(char::to_lowercase).collect()
}
