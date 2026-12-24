use std::sync::Arc;

use cellrune_binding_support::{SharedWorkbookSession, WorkbookSessionGuard};
use cellrune_interop::{
    ArithmeticSemanticsDto, CalculationLimitOptionsDto, CalculationOptionsDto, CapabilityPageDto,
    CellDependencyRequestDto, DefinedNameInspectionRequestDto, EditBatchDto, EditBatchV2Dto,
    EditReceiptDto, EditReceiptV2Dto, EditWriteOptionsDto, EditWriteReportDto,
    FinancialSolverSemanticsDto, FormulaCheckRequestDto, FunctionUsageReportDto, InteropError,
    LocaleDto, LocaleProfileDto, PreviewCursorDto, RangeReadOptionsDto, RangeRequestDto,
    RangeValuesRequestDto, RangeWriteRequestDto, RecalculationModeDto, SheetPageRequestDto,
    TransactionDetailSectionDto, WorkbookPageRequestDto, WorkbookSession,
    WorkbookTransactionReceiptDto, WritableCellValueDto, WriteOptionsDto, WriteReportDto,
};
use napi::bindgen_prelude::{AsyncTask, Buffer, ToNapiValue, TypeName};
use napi_derive::napi;

use crate::cancellation::NativeCancellation;
use serde::Deserialize;

use crate::conversion::{
    NativeCalculationDeltaPage, NativeCapabilityPage, NativeEditReceipt, NativeEditReceiptV2,
    NativeEditWriteReport, NativeFunctionUsageReport, NativeRangePage, NativeWorkbookSummary,
    NativeWriteReport,
};
use crate::defined_name::NativeDefinedNameInspection;
use crate::error::napi_error;
use crate::sheet_metadata::{NativeCommentPage, NativeDataValidationPage, NativeHyperlinkPage};
use crate::task::{CalculateTask, PreviewTask, RecalculateTask, SessionTask};

#[napi]
pub struct NativeWorkbook {
    session: Arc<SharedWorkbookSession>,
}

#[napi]
impl NativeWorkbook {
    #[napi(ts_return_type = "Promise<string>", catch_unwind)]
    pub fn calculate_targets(
        &self,
        request_json: String,
        cancellation: Option<&NativeCancellation>,
    ) -> napi::Result<AsyncTask<crate::targeted::TargetCalculationTask>> {
        let request =
            serde_json::from_str::<cellrune_interop::TargetCalculationRequestDto>(&request_json)
                .map_err(|error| {
                    napi_error(InteropError::invalid_target_payload(error.to_string()))
                })?;
        Ok(AsyncTask::new(crate::targeted::TargetCalculationTask {
            session: Arc::clone(&self.session),
            request,
            cancellation: crate::cancellation::token(cancellation),
        }))
    }

    #[napi(ts_return_type = "Promise<string>", catch_unwind)]
    pub fn evaluate_formula(
        &self,
        sheet: String,
        address: String,
        formula: String,
        cancellation: Option<&NativeCancellation>,
    ) -> AsyncTask<crate::targeted::FormulaEvaluationTask> {
        AsyncTask::new(crate::targeted::FormulaEvaluationTask {
            session: Arc::clone(&self.session),
            request: cellrune_interop::FormulaEvaluationRequestDto {
                sheet,
                address,
                formula,
            },
            cancellation: crate::cancellation::token(cancellation),
        })
    }

    #[napi(getter, catch_unwind)]
    pub fn closed(&self) -> bool {
        self.session.is_closed()
    }

    #[napi(catch_unwind)]
    pub fn close(&self) {
        self.session.close();
    }

    #[napi(catch_unwind)]
    pub fn summary(&self) -> napi::Result<NativeWorkbookSummary> {
        Ok(crate::conversion::workbook_summary(self.lock()?.summary()))
    }

    #[napi(catch_unwind)]
    pub fn read_range(
        &self,
        sheet: String,
        start: String,
        end: String,
        offset: f64,
        limit: f64,
        options: Option<NativeRangeReadOptions>,
    ) -> napi::Result<NativeRangePage> {
        let offset = offset_from_number(offset)?;
        let limit = limit_from_number(limit)?;
        let options = options.map_or_else(RangeReadOptionsDto::default, |options| {
            RangeReadOptionsDto {
                omit_empty: options.omit_empty.unwrap_or(false),
                values_only: options.values_only.unwrap_or(false),
                compact: options.compact.unwrap_or(false),
                max_bytes: options.max_bytes.map(|bytes| bytes as u64),
                display_text: options.display_text.unwrap_or(false),
            }
        });
        self.lock()?
            .read_range_with_options(
                &RangeRequestDto {
                    sheet,
                    start,
                    end,
                    offset,
                    limit,
                },
                &options,
            )
            .map(crate::conversion::range_page)
            .map_err(napi_error)
    }

    #[napi(ts_return_type = "Promise<Buffer>", catch_unwind)]
    pub fn to_csv(
        &self,
        sheet: String,
        delimiter: Option<String>,
        max_cells: Option<f64>,
    ) -> napi::Result<AsyncTask<SessionTask<Vec<u8>, Buffer>>> {
        let request = cellrune_interop::CsvWriteRequestDto {
            sheet,
            delimiter,
            max_cells: max_cells.map(cell_limit).transpose()?,
        };
        Ok(self.run(
            move |session| session.lock()?.save_csv_bytes(&request),
            |bytes| Ok(bytes.into()),
        ))
    }

    #[napi(catch_unwind)]
    pub fn read_formats(
        &self,
        sheet: String,
        start: String,
        end: String,
        offset: f64,
        limit: f64,
    ) -> napi::Result<String> {
        let request = RangeRequestDto {
            sheet,
            start,
            end,
            offset: offset_from_number(offset)?,
            limit: limit_from_number(limit)?,
        };
        let page = self.lock()?.read_formats(&request).map_err(napi_error)?;
        serde_json::to_string(&page).map_err(|_| napi_error(InteropError::serialization()))
    }

    #[napi(catch_unwind)]
    pub fn read_values(&self, sheet: String, start: String, end: String) -> napi::Result<String> {
        let values = self
            .lock()?
            .read_values(&RangeValuesRequestDto { sheet, start, end })
            .map_err(napi_error)?;
        serde_json::to_string(&values.rows).map_err(|_| napi_error(InteropError::serialization()))
    }

    #[napi(ts_return_type = "Promise<NativeEditReceipt>", catch_unwind)]
    pub fn write_values(
        &self,
        request_json: String,
    ) -> napi::Result<AsyncTask<SessionTask<EditReceiptDto, NativeEditReceipt>>> {
        let request = serde_json::from_str::<RangeWriteRequestDto>(&request_json)
            .map_err(|error| napi_error(InteropError::invalid_change_payload(error.to_string())))?;
        Ok(self.run(
            move |session| session.lock()?.write_values(request),
            |receipt| Ok(crate::conversion::edit_receipt(receipt)),
        ))
    }

    #[napi(catch_unwind)]
    pub fn precedents(
        &self,
        sheet: String,
        address: String,
        offset: f64,
        limit: f64,
    ) -> napi::Result<String> {
        let request = dependency_request(sheet, address, offset, limit)?;
        let page = self.lock()?.precedents(&request).map_err(napi_error)?;
        serde_json::to_string(&page).map_err(|_| napi_error(InteropError::serialization()))
    }

    #[napi(catch_unwind)]
    pub fn dependents(
        &self,
        sheet: String,
        address: String,
        offset: f64,
        limit: f64,
    ) -> napi::Result<String> {
        let request = dependency_request(sheet, address, offset, limit)?;
        let page = self.lock()?.dependents(&request).map_err(napi_error)?;
        serde_json::to_string(&page).map_err(|_| napi_error(InteropError::serialization()))
    }

    #[napi(catch_unwind)]
    pub fn affected_formulas(
        &self,
        sheet: String,
        address: String,
        offset: f64,
        limit: f64,
    ) -> napi::Result<String> {
        let request = dependency_request(sheet, address, offset, limit)?;
        let page = self
            .lock()?
            .affected_formulas(&request)
            .map_err(napi_error)?;
        serde_json::to_string(&page).map_err(|_| napi_error(InteropError::serialization()))
    }

    #[napi(catch_unwind)]
    pub fn phonetics(&self, sheet: String, offset: f64, limit: f64) -> napi::Result<String> {
        let request = SheetPageRequestDto {
            sheet,
            offset: offset_from_number(offset)?,
            limit: limit_from_number(limit)?,
        };
        let page = self.lock()?.phonetics(&request).map_err(napi_error)?;
        serde_json::to_string(&page).map_err(|_| napi_error(InteropError::serialization()))
    }

    #[napi(catch_unwind)]
    pub fn hyperlinks(
        &self,
        sheet: String,
        offset: f64,
        limit: f64,
    ) -> napi::Result<NativeHyperlinkPage> {
        let request = SheetPageRequestDto {
            sheet,
            offset: offset_from_number(offset)?,
            limit: limit_from_number(limit)?,
        };
        self.lock()?
            .hyperlinks(&request)
            .map(crate::sheet_metadata::hyperlink_page)
            .map_err(napi_error)
    }

    #[napi(catch_unwind)]
    pub fn comments(
        &self,
        sheet: String,
        offset: f64,
        limit: f64,
    ) -> napi::Result<NativeCommentPage> {
        let request = SheetPageRequestDto {
            sheet,
            offset: offset_from_number(offset)?,
            limit: limit_from_number(limit)?,
        };
        self.lock()?
            .comments(&request)
            .map(crate::sheet_metadata::comment_page)
            .map_err(napi_error)
    }

    #[napi(catch_unwind)]
    pub fn defined_names(
        &self,
        offset: f64,
        limit: f64,
    ) -> napi::Result<crate::defined_name::NativeDefinedNamePage> {
        let request = WorkbookPageRequestDto {
            offset: offset_from_number(offset)?,
            limit: limit_from_number(limit)?,
        };
        self.lock()?
            .defined_names(request)
            .map(crate::defined_name::defined_name_page)
            .map_err(napi_error)
    }

    #[napi(catch_unwind)]
    pub fn diagnostics(
        &self,
        offset: f64,
        limit: f64,
    ) -> napi::Result<crate::diagnostic::NativeDiagnosticPage> {
        let request = WorkbookPageRequestDto {
            offset: offset_from_number(offset)?,
            limit: limit_from_number(limit)?,
        };
        self.lock()?
            .diagnostics(request)
            .map(crate::diagnostic::diagnostic_page)
            .map_err(napi_error)
    }

    #[napi(catch_unwind)]
    pub fn data_validations(
        &self,
        sheet: String,
        offset: f64,
        limit: f64,
    ) -> napi::Result<NativeDataValidationPage> {
        let request = SheetPageRequestDto {
            sheet,
            offset: offset_from_number(offset)?,
            limit: limit_from_number(limit)?,
        };
        self.lock()?
            .data_validations(&request)
            .map(crate::sheet_metadata::data_validation_page)
            .map_err(napi_error)
    }

    #[napi(ts_return_type = "Promise<NativeCapabilityPage>", catch_unwind)]
    pub fn scan_capabilities(
        &self,
        offset: f64,
        limit: f64,
        today_serial: Option<f64>,
        now_serial: Option<f64>,
    ) -> napi::Result<AsyncTask<SessionTask<CapabilityPageDto, NativeCapabilityPage>>> {
        let options = CalculationOptionsDto {
            today_serial,
            now_serial,
            ..CalculationOptionsDto::default()
        };
        let offset = offset_from_number(offset)?;
        let limit = limit_from_number(limit)?;
        Ok(self.run(
            move |session| session.lock()?.capabilities(options, offset, limit),
            |page| Ok(crate::conversion::capability_page(page)),
        ))
    }

    #[napi(catch_unwind)]
    pub fn inspect_defined_name(
        &self,
        name: String,
        current_sheet: Option<String>,
    ) -> napi::Result<NativeDefinedNameInspection> {
        self.lock()?
            .inspect_defined_name(&DefinedNameInspectionRequestDto {
                name,
                current_sheet,
            })
            .map(crate::defined_name::defined_name_inspection)
            .map_err(napi_error)
    }

    #[napi(catch_unwind)]
    pub fn check_formula(&self, sheet: String, formula: String) -> napi::Result<String> {
        let check = self
            .lock()?
            .check_formula(&FormulaCheckRequestDto { sheet, formula })
            .map_err(napi_error)?;
        serde_json::to_string(&check).map_err(|_| napi_error(InteropError::serialization()))
    }

    #[napi(ts_return_type = "Promise<NativeFunctionUsageReport>", catch_unwind)]
    pub fn function_usage(
        &self,
    ) -> AsyncTask<SessionTask<FunctionUsageReportDto, NativeFunctionUsageReport>> {
        self.run(
            |session| Ok(session.lock()?.function_usage()),
            |usage| Ok(crate::conversion::function_usage(usage)),
        )
    }

    #[napi(ts_return_type = "Promise<NativeCalculationReport>", catch_unwind)]
    pub fn calculate(
        &self,
        options: Option<NativeCalculationOptions>,
        limits_json: Option<String>,
        cancellation: Option<&NativeCancellation>,
    ) -> napi::Result<AsyncTask<CalculateTask>> {
        Ok(AsyncTask::new(CalculateTask {
            session: Arc::clone(&self.session),
            options: calculation_options(options, limits_json.as_deref())?,
            cancellation: crate::cancellation::token(cancellation),
        }))
    }

    #[napi(ts_return_type = "Promise<NativeCalculationDelta>", catch_unwind)]
    pub fn recalculate(
        &self,
        mode: String,
        options: Option<NativeCalculationOptions>,
        limits_json: Option<String>,
        cancellation: Option<&NativeCancellation>,
    ) -> napi::Result<AsyncTask<RecalculateTask>> {
        Ok(AsyncTask::new(RecalculateTask {
            session: Arc::clone(&self.session),
            mode: recalculation_mode(&mode)?,
            options: calculation_options(options, limits_json.as_deref())?,
            cancellation: crate::cancellation::token(cancellation),
        }))
    }

    #[napi(ts_return_type = "Promise<string>", catch_unwind)]
    pub fn preview_changes(
        &self,
        expected_revision: String,
        batch_json: String,
        options_json: String,
        limits_json: Option<String>,
        cancellation: Option<&NativeCancellation>,
    ) -> napi::Result<AsyncTask<PreviewTask>> {
        let expected_revision = parse_u64(&expected_revision)?;
        let batch = serde_json::from_str::<EditBatchV2Dto>(&batch_json)
            .map_err(|error| napi_error(InteropError::invalid_change_payload(error.to_string())))?;
        let options = serde_json::from_str::<PreviewOptionsInput>(&options_json)
            .map_err(|error| napi_error(InteropError::invalid_change_payload(error.to_string())))?;
        let calculation_limits =
            limit_options::<CalculationLimitOptionsDto>(limits_json.as_deref())?;
        Ok(AsyncTask::new(PreviewTask {
            session: Arc::clone(&self.session),
            expected_revision,
            batch,
            mode: options.mode,
            options: options.calculation_options(calculation_limits),
            cancellation: crate::cancellation::token(cancellation),
        }))
    }

    #[napi(ts_return_type = "string", catch_unwind)]
    pub fn preview_changes_page(
        &self,
        preview_id: String,
        section: String,
        cursor_json: Option<String>,
        limit: f64,
    ) -> napi::Result<String> {
        let preview_id = parse_u64(&preview_id)?;
        let cursor = cursor_json
            .map(|value| preview_cursor(&value))
            .transpose()?;
        let page = self
            .lock()?
            .preview_changes_page(
                preview_id,
                preview_section(&section)?,
                cursor,
                limit_from_number(limit)?,
            )
            .map_err(napi_error)?;
        crate::preview_json::serialize(&page)
    }

    #[napi(ts_return_type = "Promise<string>", catch_unwind)]
    pub fn commit_preview(
        &self,
        preview_id: String,
    ) -> napi::Result<AsyncTask<SessionTask<WorkbookTransactionReceiptDto, String>>> {
        let preview_id = parse_u64(&preview_id)?;
        Ok(self.run(
            move |session| session.lock()?.commit_preview(preview_id),
            |receipt| crate::preview_json::serialize(&receipt),
        ))
    }

    #[napi(catch_unwind)]
    pub fn discard_preview(&self, preview_id: String) -> napi::Result<()> {
        self.lock()?
            .discard_preview(parse_u64(&preview_id)?)
            .map_err(napi_error)
    }

    #[napi(ts_return_type = "Promise<NativeEditReceipt>", catch_unwind)]
    pub fn apply_changes(
        &self,
        expected_revision: String,
        batch_json: String,
    ) -> napi::Result<AsyncTask<SessionTask<EditReceiptDto, NativeEditReceipt>>> {
        let expected_revision = parse_u64(&expected_revision)?;
        let batch = serde_json::from_str::<EditBatchDto>(&batch_json)
            .map_err(|error| napi_error(InteropError::invalid_change_payload(error.to_string())))?;
        Ok(self.run(
            move |session| session.lock()?.apply_changes(expected_revision, batch),
            |receipt| Ok(crate::conversion::edit_receipt(receipt)),
        ))
    }

    #[napi(ts_return_type = "Promise<NativeEditReceiptV2>", catch_unwind)]
    pub fn apply_changes_v2(
        &self,
        expected_revision: String,
        batch_json: String,
    ) -> napi::Result<AsyncTask<SessionTask<EditReceiptV2Dto, NativeEditReceiptV2>>> {
        let expected_revision = parse_u64(&expected_revision)?;
        let batch = serde_json::from_str::<EditBatchV2Dto>(&batch_json)
            .map_err(|error| napi_error(InteropError::invalid_change_payload(error.to_string())))?;
        Ok(self.run(
            move |session| session.lock()?.apply_changes_v2(expected_revision, batch),
            |receipt| Ok(crate::conversion::edit_receipt_v2(receipt)),
        ))
    }

    #[napi(catch_unwind)]
    pub fn changes_since(
        &self,
        cursor: String,
        limit: f64,
    ) -> napi::Result<NativeCalculationDeltaPage> {
        let cursor = parse_u64(&cursor)?;
        let limit = limit_from_number(limit)?;
        self.lock()?
            .changes_since(cursor, limit)
            .map(crate::conversion::calculation_delta_page)
            .map_err(napi_error)
    }

    #[napi(catch_unwind)]
    pub fn cancel_calculation(&self) -> napi::Result<bool> {
        Ok(self.lock()?.cancel_calculation())
    }

    #[napi(catch_unwind)]
    pub fn calculation_active(&self) -> napi::Result<bool> {
        Ok(self.lock()?.calculation_active())
    }

    #[napi(catch_unwind)]
    pub fn set_blank(&self, sheet: String, address: String) -> napi::Result<()> {
        self.set_value(&sheet, &address, WritableCellValueDto::Blank)
    }

    #[napi(catch_unwind)]
    pub fn set_number(&self, sheet: String, address: String, value: f64) -> napi::Result<()> {
        self.set_value(&sheet, &address, WritableCellValueDto::Number { value })
    }

    #[napi(catch_unwind)]
    pub fn set_text(&self, sheet: String, address: String, value: String) -> napi::Result<()> {
        self.set_value(&sheet, &address, WritableCellValueDto::Text { value })
    }

    #[napi(catch_unwind)]
    pub fn set_logical(&self, sheet: String, address: String, value: bool) -> napi::Result<()> {
        self.set_value(&sheet, &address, WritableCellValueDto::Logical { value })
    }

    #[napi(catch_unwind)]
    pub fn set_error(&self, sheet: String, address: String, value: String) -> napi::Result<()> {
        self.set_value(&sheet, &address, WritableCellValueDto::Error { value })
    }

    #[napi(catch_unwind)]
    pub fn set_formula(
        &self,
        sheet: String,
        address: String,
        formula: String,
        dynamic_range: Option<String>,
    ) -> napi::Result<()> {
        self.lock()?
            .set_formula(&sheet, &address, &formula, dynamic_range.as_deref())
            .map_err(napi_error)
    }

    #[napi(catch_unwind)]
    pub fn clear_cell(&self, sheet: String, address: String) -> napi::Result<bool> {
        self.lock()?
            .clear_cell(&sheet, &address)
            .map_err(napi_error)
    }

    #[napi(catch_unwind)]
    pub fn add_sheet(&self, name: String) -> napi::Result<u32> {
        self.lock()?.add_sheet(&name).map_err(napi_error)
    }

    #[napi(catch_unwind)]
    pub fn rename_sheet(&self, current_name: String, new_name: String) -> napi::Result<()> {
        self.lock()?
            .rename_sheet(&current_name, &new_name)
            .map_err(napi_error)
    }

    #[napi(ts_return_type = "Promise<NativeEditReceipt>", catch_unwind)]
    pub fn import_sheet(
        &self,
        expected_revision: String,
        source: &NativeWorkbook,
        sheet: String,
        position: u32,
    ) -> napi::Result<AsyncTask<SessionTask<EditReceiptDto, NativeEditReceipt>>> {
        let expected_revision = parse_u64(&expected_revision)?;
        let source = Arc::clone(&source.session);
        Ok(self.run(
            move |session| {
                // The source is released before the target is taken, so a workbook can import from
                // itself.
                let imported = source.lock()?.read_sheet_for_import(&sheet)?;
                session
                    .lock()?
                    .import_sheet(expected_revision, imported, position as usize)
            },
            |receipt| Ok(crate::conversion::edit_receipt(receipt)),
        ))
    }

    #[napi(catch_unwind)]
    pub fn delete_sheet(&self, name: String) -> napi::Result<()> {
        self.lock()?.delete_sheet(&name).map_err(napi_error)
    }

    #[napi(ts_return_type = "Promise<Buffer>", catch_unwind)]
    pub fn to_bytes(
        &self,
        invalidate_unavailable: bool,
        limits_json: Option<String>,
    ) -> napi::Result<AsyncTask<SessionTask<Vec<u8>, Buffer>>> {
        let options = WriteOptionsDto {
            invalidate_unavailable,
            replace_existing: false,
            write_limits: limit_options(limits_json.as_deref())?,
        };
        Ok(self.run(
            move |session| session.lock()?.save_bytes(options).map(|(bytes, _)| bytes),
            |bytes| Ok(bytes.into()),
        ))
    }

    #[napi(ts_return_type = "Promise<NativeWriteReport>", catch_unwind)]
    pub fn save_path(
        &self,
        path: String,
        invalidate_unavailable: bool,
        replace_existing: bool,
        limits_json: Option<String>,
    ) -> napi::Result<AsyncTask<SessionTask<WriteReportDto, NativeWriteReport>>> {
        let options = WriteOptionsDto {
            invalidate_unavailable,
            replace_existing,
            write_limits: limit_options(limits_json.as_deref())?,
        };
        Ok(self.run(
            move |session| session.lock()?.save_path(&path, options),
            |report| Ok(crate::conversion::write_report(report)),
        ))
    }

    #[napi(ts_return_type = "Promise<Buffer>", catch_unwind)]
    pub fn edits_to_bytes(
        &self,
        saved_result_mark: bool,
        limits_json: Option<String>,
    ) -> napi::Result<AsyncTask<SessionTask<Vec<u8>, Buffer>>> {
        let options = EditWriteOptionsDto {
            replace_existing: false,
            saved_result_mark,
            write_limits: limit_options(limits_json.as_deref())?,
        };
        Ok(self.run(
            move |session| {
                session
                    .lock()?
                    .save_edits_bytes_with(options)
                    .map(|(bytes, _)| bytes)
            },
            |bytes| Ok(bytes.into()),
        ))
    }

    #[napi(ts_return_type = "Promise<NativeEditWriteReport>", catch_unwind)]
    pub fn save_edits_path(
        &self,
        path: String,
        replace_existing: bool,
        saved_result_mark: bool,
        limits_json: Option<String>,
    ) -> napi::Result<AsyncTask<SessionTask<EditWriteReportDto, NativeEditWriteReport>>> {
        let options = EditWriteOptionsDto {
            replace_existing,
            saved_result_mark,
            write_limits: limit_options(limits_json.as_deref())?,
        };
        Ok(self.run(
            move |session| session.lock()?.save_edits_path(&path, options),
            |report| Ok(crate::conversion::edit_write_report(report)),
        ))
    }
}

/// Preview cursor as the JavaScript wrapper sends it. The preview id travels as a decimal string,
/// as Node preview JSON emits it, because a JavaScript number cannot hold every `u64`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PreviewCursorInput {
    preview_id: String,
    token: String,
}

fn preview_cursor(value: &str) -> napi::Result<PreviewCursorDto> {
    let invalid = || napi_error(InteropError::preview_cursor_invalid());
    let input = serde_json::from_str::<PreviewCursorInput>(value).map_err(|_| invalid())?;
    let preview_id = input.preview_id.parse::<u64>().map_err(|_| invalid())?;
    Ok(PreviewCursorDto {
        preview_id,
        token: input.token,
    })
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PreviewOptionsInput {
    #[serde(default)]
    mode: RecalculationModeDto,
    today_serial: Option<f64>,
    now_serial: Option<f64>,
    random_seed: Option<u32>,
    locale_profile: Option<LocaleProfileDto>,
    #[serde(default)]
    arithmetic_semantics: ArithmeticSemanticsDto,
    #[serde(default)]
    financial_solver_semantics: FinancialSolverSemanticsDto,
}

impl PreviewOptionsInput {
    const fn calculation_options(
        &self,
        calculation_limits: CalculationLimitOptionsDto,
    ) -> CalculationOptionsDto {
        CalculationOptionsDto {
            today_serial: self.today_serial,
            now_serial: self.now_serial,
            random_seed: self.random_seed,
            locale_profile: self.locale_profile,
            arithmetic_semantics: self.arithmetic_semantics,
            financial_solver_semantics: self.financial_solver_semantics,
            calculation_limits,
        }
    }
}

impl NativeWorkbook {
    pub(crate) fn create() -> Self {
        Self::new(WorkbookSession::create())
    }

    pub(crate) fn new(session: WorkbookSession) -> Self {
        Self {
            session: Arc::new(SharedWorkbookSession::new(session)),
        }
    }

    fn set_value(
        &self,
        sheet: &str,
        address: &str,
        value: WritableCellValueDto,
    ) -> napi::Result<()> {
        self.lock()?
            .set_value(sheet, address, value)
            .map_err(napi_error)
    }

    /// Runs `operation` on a worker thread, where it may wait for the session, and converts its
    /// result on the JavaScript thread.
    fn run<O: Send + 'static, J: ToNapiValue + TypeName>(
        &self,
        operation: impl FnOnce(&SharedWorkbookSession) -> Result<O, InteropError> + Send + 'static,
        convert: fn(O) -> napi::Result<J>,
    ) -> AsyncTask<SessionTask<O, J>> {
        AsyncTask::new(SessionTask::new(
            Arc::clone(&self.session),
            operation,
            convert,
        ))
    }

    fn lock(&self) -> napi::Result<WorkbookSessionGuard<'_>> {
        self.session.try_lock().map_err(napi_error)
    }
}

fn dependency_request(
    sheet: String,
    address: String,
    offset: f64,
    limit: f64,
) -> napi::Result<CellDependencyRequestDto> {
    Ok(CellDependencyRequestDto {
        sheet,
        address,
        offset: offset_from_number(offset)?,
        limit: limit_from_number(limit)?,
    })
}

fn offset_from_number(value: f64) -> napi::Result<u64> {
    if !value.is_finite() || value < 0.0 || value.fract() != 0.0 || value > u64::MAX as f64 {
        return Err(napi_error(InteropError::invalid_page_offset()));
    }
    Ok(value as u64)
}

fn limit_from_number(value: f64) -> napi::Result<u32> {
    if !value.is_finite() || value < 0.0 || value.fract() != 0.0 || value > f64::from(u32::MAX) {
        return Err(napi_error(InteropError::invalid_page_limit()));
    }
    Ok(value as u32)
}

/// Reads a cell limit the JavaScript wrapper validated as a non-negative safe integer.
pub(crate) fn cell_limit(value: f64) -> napi::Result<u64> {
    if !value.is_finite() || value < 0.0 || value.fract() != 0.0 || value > u64::MAX as f64 {
        return Err(napi_error(InteropError::invalid_limit_payload(
            value.to_string(),
        )));
    }
    Ok(value as u64)
}

fn parse_u64(value: &str) -> napi::Result<u64> {
    value
        .parse::<u64>()
        .map_err(|_| napi_error(InteropError::invalid_revision_or_cursor()))
}

fn recalculation_mode(value: &str) -> napi::Result<RecalculationModeDto> {
    match value {
        "auto" => Ok(RecalculationModeDto::Auto),
        "incremental" => Ok(RecalculationModeDto::Incremental),
        "full" => Ok(RecalculationModeDto::Full),
        _ => Err(napi_error(InteropError::invalid_recalculation_mode())),
    }
}

fn preview_section(value: &str) -> napi::Result<TransactionDetailSectionDto> {
    match value {
        "affected" => Ok(TransactionDetailSectionDto::Affected),
        "evaluated" => Ok(TransactionDetailSectionDto::Evaluated),
        "preview_results" => Ok(TransactionDetailSectionDto::PreviewResults),
        "preview_issues" => Ok(TransactionDetailSectionDto::PreviewIssues),
        "install_results" => Ok(TransactionDetailSectionDto::InstallResults),
        _ => Err(napi_error(InteropError::invalid_preview_section())),
    }
}

/// Optional forms of a range page, validated by the JavaScript wrapper.
#[napi(object)]
pub struct NativeRangeReadOptions {
    pub omit_empty: Option<bool>,
    pub values_only: Option<bool>,
    pub compact: Option<bool>,
    pub max_bytes: Option<f64>,
    pub display_text: Option<bool>,
}

/// Deterministic inputs and compatibility policies for `calculate` and `recalculate`, passed as
/// JavaScript values so serials keep every bit; `None` keeps every default. Limits travel as their
/// own object so their errors keep the limit codes, and the policies stay strings so an unknown
/// one keeps its own code.
#[napi(object)]
#[derive(Default)]
pub struct NativeCalculationOptions {
    pub today_serial: Option<f64>,
    pub now_serial: Option<f64>,
    pub random_seed: Option<u32>,
    pub locale_profile: Option<NativeLocaleProfile>,
    pub arithmetic_semantics: Option<String>,
    pub financial_solver_semantics: Option<String>,
}

/// A locale profile as JavaScript passes it: BCP 47 tags that native code validates.
#[napi(object)]
pub struct NativeLocaleProfile {
    pub locale: String,
    pub display_language: Option<String>,
}

fn locale_profile(profile: NativeLocaleProfile) -> napi::Result<LocaleProfileDto> {
    Ok(LocaleProfileDto {
        locale: LocaleDto::from_tag(&profile.locale).map_err(napi_error)?,
        display_language: profile
            .display_language
            .as_deref()
            .map(LocaleDto::from_tag)
            .transpose()
            .map_err(napi_error)?,
    })
}

fn calculation_options(
    options: Option<NativeCalculationOptions>,
    limits_json: Option<&str>,
) -> napi::Result<CalculationOptionsDto> {
    let calculation_limits = limit_options::<CalculationLimitOptionsDto>(limits_json)?;
    let NativeCalculationOptions {
        today_serial,
        now_serial,
        random_seed,
        locale_profile,
        arithmetic_semantics,
        financial_solver_semantics,
    } = options.unwrap_or_default();
    let locale_profile = locale_profile.map(self::locale_profile).transpose()?;
    let arithmetic_semantics = match arithmetic_semantics.as_deref().unwrap_or("excel_near_zero") {
        "excel_near_zero" => ArithmeticSemanticsDto::ExcelNearZero,
        "ieee_754" => ArithmeticSemanticsDto::Ieee754,
        _ => return Err(napi_error(InteropError::invalid_arithmetic_semantics())),
    };
    let financial_solver_semantics = match financial_solver_semantics
        .as_deref()
        .unwrap_or("excel_iteration_budget")
    {
        "excel_iteration_budget" => FinancialSolverSemanticsDto::ExcelIterationBudget,
        "extended_search" => FinancialSolverSemanticsDto::ExtendedSearch,
        _ => {
            return Err(napi_error(
                InteropError::invalid_financial_solver_semantics(),
            ));
        }
    };
    Ok(CalculationOptionsDto {
        today_serial,
        now_serial,
        random_seed,
        locale_profile,
        arithmetic_semantics,
        financial_solver_semantics,
        calculation_limits,
    })
}

/// Reads a limit object serialized by the JavaScript wrapper; `None` keeps every default.
pub(crate) fn limit_options<T: serde::de::DeserializeOwned + Default>(
    json: Option<&str>,
) -> napi::Result<T> {
    json.map_or_else(
        || Ok(T::default()),
        |json| {
            serde_json::from_str(json)
                .map_err(|error| napi_error(InteropError::invalid_limit_payload(error.to_string())))
        },
    )
}
