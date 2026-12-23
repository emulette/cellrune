use cellrune::{
    ArithmeticSemantics, CalculationCellId, CalculationCellResult, CalculationDecisionReason,
    CalculationDelta, CalculationDeltaCell, CalculationDeltaPage, CalculationExecutionMode,
    CalculationIssue, CalculationLimits, CalculationOptions, CalculationSnapshot, CellAddress,
    CellContent, CellValue, EditReceipt, ExcelError, FinancialSolverSemantics, FiniteNumber,
    InstallDeltaBasisReason, Locale, LocaleProfile, MaterializedResultOrigin, NumberFormat,
    NumberFormatKind, ReadLimits, RecalculationMode, RecalculationWriteOptions,
    RecalculationWritePolicy, SavedResult, SheetId, SheetVisibility, TransactionDetailItem,
    TransactionDetailSection, TransactionImpactCause, TransactionImpactCoverage,
    TransactionIssueChangeKind, WorkbookDraft, WorkbookFingerprint, WorkbookSnapshot,
    WorkbookTransactionReceipt, WorkbookTransactionReport, WriteLimits, WriteOptions,
    XlsxDocumentKind,
};

use crate::diagnostic::diagnostic_dto;
use crate::{
    ArithmeticSemanticsDto, CalculationDeltaCellDto, CalculationDeltaDto, CalculationDeltaPageDto,
    CalculationDeltaSummaryDto, CalculationIssueDto, CalculationLimitOptionsDto,
    CalculationLimitsDto, CalculationOptionsDto, CalculationOptionsReportDto, CalculationReportDto,
    CalculationResultDto, CellDto, CellReferenceDto, CellValueDto, EditReceiptDto,
    EditWriteReportDto, FinancialSolverSemanticsDto, INTEROP_SCHEMA_VERSION, InteropError,
    LocaleDto, LocaleProfileDto, MAX_WRITE_REPORT_DIAGNOSTICS, MaterializedResultOriginDto,
    NumberFormatDto, ProviderIdentityDto, ReadLimitOptionsDto, RecalculationModeDto,
    SavedValueStateDto, TransactionDetailCountsDto, TransactionDetailItemDto,
    TransactionDetailSectionDto, TransactionImpactCoverageDto, TransactionImpactPageDto,
    WorkbookFingerprintDto, WorkbookTransactionReceiptDto, WorkbookTransactionReportDto,
    WritableCellValueDto, WriteLimitOptionsDto, WriteOptionsDto, WriteReportDto,
};

pub(crate) fn workbook_fingerprint(value: WorkbookFingerprint) -> WorkbookFingerprintDto {
    WorkbookFingerprintDto {
        schema_version: value.schema_version(),
        digest_hex: value.to_hex(),
    }
}

pub(crate) fn calculation_options(
    options: CalculationOptionsDto,
) -> Result<CalculationOptions, InteropError> {
    let mut converted = CalculationOptions::default()
        .with_arithmetic_semantics(match options.arithmetic_semantics {
            ArithmeticSemanticsDto::ExcelNearZero => ArithmeticSemantics::ExcelNearZero,
            ArithmeticSemanticsDto::Ieee754 => ArithmeticSemantics::Ieee754,
        })
        .with_financial_solver_semantics(match options.financial_solver_semantics {
            FinancialSolverSemanticsDto::ExcelIterationBudget => {
                FinancialSolverSemantics::ExcelIterationBudget
            }
            FinancialSolverSemanticsDto::ExtendedSearch => FinancialSolverSemantics::ExtendedSearch,
        });
    if let Some(value) = options.today_serial {
        converted = converted.with_today_serial(FiniteNumber::new(value)?);
    }
    if let Some(value) = options.now_serial {
        converted = converted.with_now_serial(FiniteNumber::new(value)?);
    }
    if let Some(seed) = options.random_seed {
        converted = converted.with_random_seed(seed);
    }
    if let Some(profile) = options.locale_profile {
        converted = converted.with_locale_profile(locale_profile(profile));
    }
    Ok(converted.with_limits(calculation_limits(options.calculation_limits)?))
}

pub(crate) fn locale_profile(profile: LocaleProfileDto) -> LocaleProfile {
    let locale = locale(profile.locale);
    LocaleProfile::new(locale)
        .with_display_language(profile.display_language.map_or(locale, self::locale))
}

const fn locale(locale: LocaleDto) -> Locale {
    match locale {
        LocaleDto::EnUs => Locale::EnUs,
        LocaleDto::KoKr => Locale::KoKr,
    }
}

fn locale_dto(locale: Locale) -> LocaleDto {
    match locale {
        Locale::KoKr => LocaleDto::KoKr,
        _ => LocaleDto::EnUs,
    }
}

/// Applies the supplied limits over the core defaults.
fn calculation_limits(
    options: CalculationLimitOptionsDto,
) -> Result<CalculationLimits, InteropError> {
    let mut limits = CalculationLimits::default();
    if let Some(value) = options.max_formula_tokens {
        limits = limits
            .with_max_formula_tokens(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_formula_source_bytes {
        limits = limits
            .with_max_formula_source_bytes(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_formula_ast_nodes {
        limits = limits
            .with_max_formula_ast_nodes(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_formula_nesting_depth {
        limits = limits
            .with_max_formula_nesting_depth(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_dependency_edges {
        limits = limits
            .with_max_dependency_edges(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_reference_areas {
        limits = limits
            .with_max_reference_areas(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_array_cells {
        limits = limits
            .with_max_array_cells(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_text_length {
        limits = limits
            .with_max_text_length(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_function_iterations {
        limits = limits
            .with_max_function_iterations(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_let_bindings {
        limits = limits
            .with_max_let_bindings(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_lambda_depth {
        limits = limits
            .with_max_lambda_depth(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_lambda_invocations {
        limits = limits
            .with_max_lambda_invocations(value)
            .map_err(InteropError::invalid_limit)?;
    }
    Ok(limits)
}

/// Applies the supplied read limits over the core defaults.
pub(crate) fn read_limits(options: ReadLimitOptionsDto) -> Result<ReadLimits, InteropError> {
    let mut limits = ReadLimits::default();
    if let Some(value) = options.max_archive_bytes {
        limits = limits
            .with_max_archive_bytes(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_entries {
        limits = limits
            .with_max_entries(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_entry_uncompressed_bytes {
        limits = limits
            .with_max_entry_uncompressed_bytes(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_total_uncompressed_bytes {
        limits = limits
            .with_max_total_uncompressed_bytes(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_compression_ratio {
        limits = limits
            .with_max_compression_ratio(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_xml_depth {
        limits = limits
            .with_max_xml_depth(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_xml_attributes {
        limits = limits
            .with_max_xml_attributes(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_sheets {
        limits = limits
            .with_max_sheets(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_cells_per_sheet {
        limits = limits
            .with_max_cells_per_sheet(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_total_cells {
        limits = limits
            .with_max_total_cells(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_shared_strings {
        limits = limits
            .with_max_shared_strings(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_shared_string_bytes {
        limits = limits
            .with_max_shared_string_bytes(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_total_shared_string_bytes {
        limits = limits
            .with_max_total_shared_string_bytes(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_total_cell_text_bytes {
        limits = limits
            .with_max_total_cell_text_bytes(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_defined_names {
        limits = limits
            .with_max_defined_names(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_formula_bytes {
        limits = limits
            .with_max_formula_bytes(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_total_formula_bytes {
        limits = limits
            .with_max_total_formula_bytes(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_merged_ranges {
        limits = limits
            .with_max_merged_ranges(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_tables {
        limits = limits
            .with_max_tables(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_table_columns {
        limits = limits
            .with_max_table_columns(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_table_name_bytes {
        limits = limits
            .with_max_table_name_bytes(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_table_filter_items {
        limits = limits
            .with_max_table_filter_items(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_table_filter_text_bytes {
        limits = limits
            .with_max_table_filter_text_bytes(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_phonetic_runs_per_item {
        limits = limits
            .with_max_phonetic_runs_per_item(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_total_phonetic_runs {
        limits = limits
            .with_max_total_phonetic_runs(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_annotated_cells {
        limits = limits
            .with_max_annotated_cells(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_phonetic_text_bytes {
        limits = limits
            .with_max_phonetic_text_bytes(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_total_phonetic_text_bytes {
        limits = limits
            .with_max_total_phonetic_text_bytes(value)
            .map_err(InteropError::invalid_limit)?;
    }
    Ok(limits)
}

pub(crate) const fn recalculation_mode(mode: RecalculationModeDto) -> RecalculationMode {
    match mode {
        RecalculationModeDto::Auto => RecalculationMode::Auto,
        RecalculationModeDto::Incremental => RecalculationMode::Incremental,
        RecalculationModeDto::Full => RecalculationMode::Full,
    }
}

impl WriteLimitOptionsDto {
    /// Returns every write limit at its core default.
    pub fn core_defaults() -> Self {
        let limits = WriteLimits::default();
        Self {
            max_output_archive_bytes: Some(limits.max_output_archive_bytes()),
            max_entries: Some(limits.max_entries()),
            max_entry_uncompressed_bytes: Some(limits.max_entry_uncompressed_bytes()),
            max_total_uncompressed_bytes: Some(limits.max_total_uncompressed_bytes()),
            max_rewritten_xml_bytes: Some(limits.max_rewritten_xml_bytes()),
            max_xml_depth: Some(limits.max_xml_depth()),
            max_edited_sheets: Some(limits.max_edited_sheets()),
            max_edited_cells: Some(limits.max_edited_cells()),
            max_materialized_formula_cells: Some(limits.max_materialized_formula_cells()),
            max_materialized_spill_cells: Some(limits.max_materialized_spill_cells()),
            max_shared_strings: Some(limits.max_shared_strings()),
            max_shared_string_bytes: Some(limits.max_shared_string_bytes()),
            max_relationships: Some(limits.max_relationships()),
            max_content_types: Some(limits.max_content_types()),
            max_temporary_storage_bytes: Some(limits.max_temporary_storage_bytes()),
            max_verification_read_bytes: Some(limits.max_verification_read_bytes()),
            max_phonetic_runs_per_cell: Some(limits.max_phonetic_runs_per_cell()),
            max_total_phonetic_runs: Some(limits.max_total_phonetic_runs()),
            max_annotated_cells: Some(limits.max_annotated_cells()),
            max_phonetic_text_bytes: Some(limits.max_phonetic_text_bytes()),
            max_total_phonetic_text_bytes: Some(limits.max_total_phonetic_text_bytes()),
        }
    }
}

pub(crate) fn write_limits(options: WriteLimitOptionsDto) -> Result<WriteLimits, InteropError> {
    let mut limits = WriteLimits::default();
    if let Some(value) = options.max_output_archive_bytes {
        limits = limits
            .with_max_output_archive_bytes(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_entries {
        limits = limits
            .with_max_entries(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_entry_uncompressed_bytes {
        limits = limits
            .with_max_entry_uncompressed_bytes(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_total_uncompressed_bytes {
        limits = limits
            .with_max_total_uncompressed_bytes(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_rewritten_xml_bytes {
        limits = limits
            .with_max_rewritten_xml_bytes(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_xml_depth {
        limits = limits
            .with_max_xml_depth(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_edited_sheets {
        limits = limits
            .with_max_edited_sheets(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_edited_cells {
        limits = limits
            .with_max_edited_cells(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_materialized_formula_cells {
        limits = limits
            .with_max_materialized_formula_cells(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_materialized_spill_cells {
        limits = limits
            .with_max_materialized_spill_cells(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_shared_strings {
        limits = limits
            .with_max_shared_strings(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_shared_string_bytes {
        limits = limits
            .with_max_shared_string_bytes(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_relationships {
        limits = limits
            .with_max_relationships(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_content_types {
        limits = limits
            .with_max_content_types(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_temporary_storage_bytes {
        limits = limits
            .with_max_temporary_storage_bytes(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_verification_read_bytes {
        limits = limits
            .with_max_verification_read_bytes(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_phonetic_runs_per_cell {
        limits = limits
            .with_max_phonetic_runs_per_cell(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_total_phonetic_runs {
        limits = limits
            .with_max_total_phonetic_runs(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_annotated_cells {
        limits = limits
            .with_max_annotated_cells(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_phonetic_text_bytes {
        limits = limits
            .with_max_phonetic_text_bytes(value)
            .map_err(InteropError::invalid_limit)?;
    }
    if let Some(value) = options.max_total_phonetic_text_bytes {
        limits = limits
            .with_max_total_phonetic_text_bytes(value)
            .map_err(InteropError::invalid_limit)?;
    }
    Ok(limits)
}

pub(crate) fn write_options(
    options: WriteOptionsDto,
) -> Result<RecalculationWriteOptions, InteropError> {
    let policy = if options.invalidate_unavailable {
        RecalculationWritePolicy::InvalidateUnavailable
    } else {
        RecalculationWritePolicy::RequireComplete
    };
    Ok(RecalculationWriteOptions::new(
        WriteOptions::new(write_limits(options.write_limits)?)
            .with_replace_existing(options.replace_existing),
    )
    .with_policy(policy))
}

pub(crate) fn value_from_dto(value: WritableCellValueDto) -> Result<CellValue, InteropError> {
    match value {
        WritableCellValueDto::Blank => Ok(CellValue::Blank),
        WritableCellValueDto::Number { value } => Ok(CellValue::Number(FiniteNumber::new(value)?)),
        WritableCellValueDto::Text { value } => Ok(CellValue::Text(value)),
        WritableCellValueDto::Logical { value } => Ok(CellValue::Logical(value)),
        WritableCellValueDto::Error { value } => Ok(CellValue::Error(parse_excel_error(&value)?)),
    }
}

pub(crate) fn cell_dto(
    workbook: &WorkbookSnapshot,
    calculation: Option<&CalculationSnapshot>,
    sheet_id: SheetId,
    address: CellAddress,
) -> CellDto {
    let cell = workbook
        .sheet_by_id(sheet_id)
        .and_then(|sheet| sheet.cell(address));
    let (formula, source_value, source_value_state) = match cell.map(|cell| cell.content()) {
        Some(CellContent::Literal(value)) => {
            (None, value_to_dto(value), SavedValueStateDto::Literal)
        }
        Some(CellContent::Formula(formula)) => {
            let formula_text = formula.text().map(|text| format!("={}", text.as_str()));
            match formula.saved_result() {
                SavedResult::Present(value) => {
                    (formula_text, value_to_dto(value), SavedValueStateDto::Saved)
                }
                SavedResult::Missing => (
                    formula_text,
                    CellValueDto::Blank,
                    SavedValueStateDto::Missing,
                ),
                SavedResult::Invalid(_) => (
                    formula_text,
                    CellValueDto::Blank,
                    SavedValueStateDto::Invalid,
                ),
            }
        }
        None => (None, CellValueDto::Blank, SavedValueStateDto::Literal),
    };
    let id = CalculationCellId::new(sheet_id, address);
    let calculated = calculation.and_then(|calculation| {
        calculation
            .materialized_cell(id)
            .map(|cell| result_to_dto(cell.result(), &|id| cell_reference(workbook, id)))
    });
    let number_format =
        cell.map_or_else(NumberFormat::default, |cell| cell.number_format().clone());
    CellDto {
        display_text: None,
        address: address.to_string(),
        formula,
        source_value,
        source_value_state,
        calculated,
        number_format: number_format_dto(&number_format),
    }
}

fn number_format_dto(format: &NumberFormat) -> NumberFormatDto {
    NumberFormatDto {
        id: format.id(),
        code: format.code().map(str::to_owned),
        kind: match format.kind() {
            NumberFormatKind::General => "general",
            NumberFormatKind::Number => "number",
            NumberFormatKind::Date => "date",
            NumberFormatKind::Time => "time",
            NumberFormatKind::DateTime => "date_time",
            NumberFormatKind::Duration => "duration",
            NumberFormatKind::Text => "text",
        }
        .to_owned(),
    }
}

pub(crate) fn calculation_report(
    workbook: &WorkbookSnapshot,
    calculation: &CalculationSnapshot,
) -> CalculationReportDto {
    let value_count = calculation
        .cells()
        .filter(|(_, result)| matches!(result, CalculationCellResult::Value(_)))
        .count();
    CalculationReportDto {
        schema_version: INTEROP_SCHEMA_VERSION,
        semantic_revision: workbook.semantic_revision(),
        formula_count: count_u64(calculation.len()),
        value_count: count_u64(value_count),
        unavailable_count: count_u64(calculation.len() - value_count),
        materialized_cell_count: count_u64(calculation.materialized_cells().len()),
    }
}

pub(crate) fn edit_receipt(workbook: &WorkbookSnapshot, receipt: &EditReceipt) -> EditReceiptDto {
    EditReceiptDto {
        schema_version: INTEROP_SCHEMA_VERSION,
        base_revision: receipt.base_revision(),
        result_revision: receipt.result_revision(),
        applied_change_count: count_u64(receipt.applied_change_count()),
        changed_cells: receipt
            .changed_cells()
            .iter()
            .map(|cell| cell_reference(workbook, *cell))
            .collect(),
        calculation_changed_cells: receipt
            .calculation_changed_cells()
            .iter()
            .map(|cell| cell_reference(workbook, *cell))
            .collect(),
        created_sheet_ids: receipt
            .created_sheet_ids()
            .iter()
            .map(|sheet_id| sheet_id.get())
            .collect(),
        topology_changed: receipt.topology_changed(),
        calculation_metadata_changed: receipt.calculation_metadata_changed(),
        inverse: receipt
            .inverse()
            .and_then(|inverse| crate::change_dto::inverse_dto(workbook, inverse)),
    }
}

pub(crate) fn edit_receipt_v2(
    workbook: &WorkbookSnapshot,
    receipt: &EditReceipt,
) -> crate::EditReceiptV2Dto {
    let mut projected = edit_receipt(workbook, receipt);
    projected.schema_version = crate::INTEROP_EDIT_SCHEMA_V2;
    crate::EditReceiptV2Dto {
        receipt: projected,
        changed_table_ids: receipt
            .changed_table_ids()
            .iter()
            .map(|table_id| table_id.get())
            .collect(),
    }
}

/// Converts one delta, naming each cell through `reference`: a delta can report cells of a sheet
/// deleted since, which the current workbook no longer names.
pub(crate) fn calculation_delta(
    delta: &CalculationDelta,
    reference: &impl Fn(CalculationCellId) -> CellReferenceDto,
) -> CalculationDeltaDto {
    CalculationDeltaDto {
        schema_version: INTEROP_SCHEMA_VERSION,
        cursor: delta.cursor(),
        base_revision: delta.base_revision(),
        result_revision: delta.result_revision(),
        mode: execution_mode_name(delta.mode()).to_owned(),
        reason: decision_reason_name(delta.reason()).to_owned(),
        dirty_count: count_u64(delta.dirty_count()),
        evaluated_count: count_u64(delta.evaluated_count()),
        parsed_formula_count: count_u64(delta.parsed_formula_count()),
        changed_cells: delta
            .changed_cells()
            .iter()
            .map(|change| calculation_delta_cell(change, reference))
            .collect(),
        removed_materialized_cells: delta
            .removed_materialized_cells()
            .iter()
            .map(|cell| reference(*cell))
            .collect(),
    }
}

pub(crate) fn calculation_delta_cell(
    change: &CalculationDeltaCell,
    reference: &impl Fn(CalculationCellId) -> CellReferenceDto,
) -> CalculationDeltaCellDto {
    let (origin, anchor, range) = match change.origin() {
        MaterializedResultOrigin::DirectFormula => ("direct_formula", None, None),
        MaterializedResultOrigin::LegacyArray { anchor, range } => (
            "legacy_array",
            Some(reference(anchor)),
            Some(range_text(range.start(), range.end())),
        ),
        MaterializedResultOrigin::DynamicSpill { anchor, range } => (
            "dynamic_spill",
            Some(reference(anchor)),
            Some(range_text(range.start(), range.end())),
        ),
        _ => ("unknown", None, None),
    };
    CalculationDeltaCellDto {
        cell: reference(change.cell()),
        origin: origin.to_owned(),
        anchor,
        range,
        result: result_to_dto(change.result(), reference),
    }
}

pub(crate) fn calculation_delta_summary(delta: &CalculationDelta) -> CalculationDeltaSummaryDto {
    CalculationDeltaSummaryDto {
        schema_version: INTEROP_SCHEMA_VERSION,
        cursor: delta.cursor(),
        base_revision: delta.base_revision(),
        result_revision: delta.result_revision(),
        mode: execution_mode_name(delta.mode()).to_owned(),
        reason: decision_reason_name(delta.reason()).to_owned(),
        dirty_count: count_u64(delta.dirty_count()),
        evaluated_count: count_u64(delta.evaluated_count()),
        parsed_formula_count: count_u64(delta.parsed_formula_count()),
        changed_cell_count: count_u64(delta.changed_cells().len()),
        removed_materialized_cell_count: count_u64(delta.removed_materialized_cells().len()),
    }
}

pub(crate) fn calculation_delta_page(
    page: &CalculationDeltaPage,
    reference: &impl Fn(CalculationCellId) -> CellReferenceDto,
) -> CalculationDeltaPageDto {
    CalculationDeltaPageDto {
        schema_version: INTEROP_SCHEMA_VERSION,
        requested_cursor: page.requested_cursor(),
        next_cursor: page.next_cursor(),
        deltas: page
            .deltas()
            .iter()
            .map(|delta| calculation_delta(delta, reference))
            .collect(),
    }
}

pub(crate) fn transaction_report(
    base: &WorkbookSnapshot,
    candidate: &WorkbookSnapshot,
    report: &WorkbookTransactionReport,
) -> WorkbookTransactionReportDto {
    let install_delta = report.install_delta();
    WorkbookTransactionReportDto {
        contract_version: report.contract_version(),
        base_revision: report.base_revision(),
        result_revision: report.result_revision(),
        base_fingerprint: workbook_fingerprint(report.base_fingerprint()),
        result_fingerprint: workbook_fingerprint(report.result_fingerprint()),
        input_sha256: report.input_hash().map(|value| hex_bytes(value.as_bytes())),
        calculator_provider: ProviderIdentityDto {
            name: report.calculator_provider().name().to_owned(),
            version: report.calculator_provider().version().to_owned(),
        },
        calculation_options: calculation_options_report(report.calculation_options()),
        base_calculation_reused: report.base_calculation_reused(),
        base_execution_mode: execution_mode_name(report.base_execution_mode()).to_owned(),
        base_decision_reason: decision_reason_name(report.base_decision_reason()).to_owned(),
        candidate_requested_mode: recalculation_mode_dto(report.candidate_requested_mode()),
        candidate_execution_mode: execution_mode_name(report.candidate_execution_mode()).to_owned(),
        candidate_decision_reason: decision_reason_name(report.candidate_decision_reason())
            .to_owned(),
        edit_receipt: transaction_edit_receipt(base, candidate, report.edit_receipt()),
        impact_coverage: match report.impact_coverage() {
            TransactionImpactCoverage::Exact => TransactionImpactCoverageDto::Exact,
            TransactionImpactCoverage::ConservativeFull => {
                TransactionImpactCoverageDto::ConservativeFull
            }
            _ => TransactionImpactCoverageDto::ConservativeFull,
        },
        direct_affected_count: count_u64(report.direct_affected_count()),
        transitive_affected_count: count_u64(report.transitive_affected_count()),
        conservative_affected_count: count_u64(report.conservative_affected_count()),
        base_evaluated_count: count_u64(report.base_evaluated_count()),
        candidate_evaluated_count: count_u64(report.candidate_evaluated_count()),
        parsed_formula_count: count_u64(report.parsed_formula_count()),
        function_iteration_count: report.function_iteration_count(),
        reference_cell_count: report.reference_cell_count(),
        preview_changed_count: count_u64(report.preview_changed_count()),
        preview_removed_count: count_u64(report.preview_removed_count()),
        introduced_issue_count: count_u64(report.introduced_issue_count()),
        resolved_issue_count: count_u64(report.resolved_issue_count()),
        changed_issue_count: count_u64(report.changed_issue_count()),
        install_delta_count: count_u64(
            install_delta
                .changed_cells()
                .len()
                .saturating_add(install_delta.removed_materialized_cells().len()),
        ),
        installed_calculation_revision: report.installed_calculation_revision(),
        installed_calculation_fingerprint: report
            .installed_calculation_fingerprint()
            .map(workbook_fingerprint),
        installed_calculation_options: report
            .installed_calculation_options()
            .map(calculation_options_report),
        install_delta_basis_differs_from_preview_base: report
            .install_delta_basis_differs_from_preview_base(),
        install_delta_basis_reasons: report
            .install_delta_basis_reasons()
            .iter()
            .map(|reason| install_delta_basis_reason_name(*reason).to_owned())
            .collect(),
        detail_counts: TransactionDetailCountsDto {
            affected: count_u64(report.detail_count(TransactionDetailSection::Affected)),
            evaluated: count_u64(report.detail_count(TransactionDetailSection::Evaluated)),
            preview_results: count_u64(
                report.detail_count(TransactionDetailSection::PreviewResults),
            ),
            preview_issues: count_u64(report.detail_count(TransactionDetailSection::PreviewIssues)),
            install_results: count_u64(
                report.detail_count(TransactionDetailSection::InstallResults),
            ),
        },
    }
}

pub(crate) fn transaction_page(
    preview_id: u64,
    section: TransactionDetailSectionDto,
    total_count: usize,
    items: impl IntoIterator<Item = TransactionDetailItem>,
    next_cursor_token: Option<String>,
    base: &WorkbookSnapshot,
    candidate: &WorkbookSnapshot,
) -> TransactionImpactPageDto {
    TransactionImpactPageDto {
        schema_version: INTEROP_SCHEMA_VERSION,
        preview_id,
        section,
        items: items
            .into_iter()
            .map(|item| transaction_detail_item(base, candidate, item))
            .collect(),
        next_cursor: next_cursor_token.map(|token| crate::PreviewCursorDto { preview_id, token }),
        total_count: count_u64(total_count),
    }
}

pub(crate) fn transaction_receipt(
    workbook: &WorkbookSnapshot,
    receipt: &WorkbookTransactionReceipt,
    reference: &impl Fn(CalculationCellId) -> CellReferenceDto,
) -> WorkbookTransactionReceiptDto {
    WorkbookTransactionReceiptDto {
        schema_version: INTEROP_SCHEMA_VERSION,
        edit: edit_receipt(workbook, receipt.edit()),
        calculation_delta: calculation_delta(receipt.calculation_delta(), reference),
        base_fingerprint: workbook_fingerprint(receipt.base_fingerprint()),
        result_fingerprint: workbook_fingerprint(receipt.result_fingerprint()),
    }
}

pub(crate) fn preview_transaction_receipt(
    base: &WorkbookSnapshot,
    candidate: &WorkbookSnapshot,
    report: &WorkbookTransactionReport,
) -> WorkbookTransactionReceiptDto {
    WorkbookTransactionReceiptDto {
        schema_version: INTEROP_SCHEMA_VERSION,
        edit: transaction_edit_receipt(base, candidate, report.edit_receipt()),
        calculation_delta: calculation_delta(report.install_delta(), &|id| {
            transaction_cell_reference(base, candidate, id)
        }),
        base_fingerprint: workbook_fingerprint(report.base_fingerprint()),
        result_fingerprint: workbook_fingerprint(report.result_fingerprint()),
    }
}

pub(crate) const fn transaction_detail_section(
    section: TransactionDetailSectionDto,
) -> TransactionDetailSection {
    match section {
        TransactionDetailSectionDto::Affected => TransactionDetailSection::Affected,
        TransactionDetailSectionDto::Evaluated => TransactionDetailSection::Evaluated,
        TransactionDetailSectionDto::PreviewResults => TransactionDetailSection::PreviewResults,
        TransactionDetailSectionDto::PreviewIssues => TransactionDetailSection::PreviewIssues,
        TransactionDetailSectionDto::InstallResults => TransactionDetailSection::InstallResults,
    }
}

fn transaction_edit_receipt(
    base: &WorkbookSnapshot,
    candidate: &WorkbookSnapshot,
    receipt: &EditReceipt,
) -> EditReceiptDto {
    EditReceiptDto {
        schema_version: INTEROP_SCHEMA_VERSION,
        base_revision: receipt.base_revision(),
        result_revision: receipt.result_revision(),
        applied_change_count: count_u64(receipt.applied_change_count()),
        changed_cells: receipt
            .changed_cells()
            .iter()
            .map(|cell| transaction_cell_reference(base, candidate, *cell))
            .collect(),
        calculation_changed_cells: receipt
            .calculation_changed_cells()
            .iter()
            .map(|cell| transaction_cell_reference(base, candidate, *cell))
            .collect(),
        created_sheet_ids: receipt
            .created_sheet_ids()
            .iter()
            .map(|sheet_id| sheet_id.get())
            .collect(),
        topology_changed: receipt.topology_changed(),
        calculation_metadata_changed: receipt.calculation_metadata_changed(),
        inverse: receipt
            .inverse()
            .and_then(|inverse| crate::change_dto::inverse_dto(candidate, inverse)),
    }
}

fn transaction_detail_item(
    base: &WorkbookSnapshot,
    candidate: &WorkbookSnapshot,
    item: TransactionDetailItem,
) -> TransactionDetailItemDto {
    let reference = |id| transaction_cell_reference(base, candidate, id);
    match item {
        TransactionDetailItem::Affected(affected) => TransactionDetailItemDto::Affected {
            cell: transaction_cell_reference(base, candidate, affected.cell()),
            cause: match affected.cause() {
                TransactionImpactCause::Direct => "direct",
                TransactionImpactCause::Transitive => "transitive",
                TransactionImpactCause::Conservative => "conservative",
                _ => "conservative",
            }
            .to_owned(),
        },
        TransactionDetailItem::Evaluated(cell) => TransactionDetailItemDto::Evaluated {
            cell: transaction_cell_reference(base, candidate, cell),
        },
        TransactionDetailItem::PreviewResult(change) => TransactionDetailItemDto::PreviewResult {
            cell: transaction_cell_reference(base, candidate, change.cell()),
            previous_origin: change
                .previous_origin()
                .map(|origin| transaction_origin(base, candidate, origin)),
            previous_result: change
                .previous_result()
                .map(|result| result_to_dto(result, &reference)),
            result_origin: change
                .result_origin()
                .map(|origin| transaction_origin(base, candidate, origin)),
            result: change
                .result()
                .map(|result| result_to_dto(result, &reference)),
        },
        TransactionDetailItem::PreviewIssue(change) => TransactionDetailItemDto::PreviewIssue {
            cell: transaction_cell_reference(base, candidate, change.cell()),
            change_kind: match change.kind() {
                TransactionIssueChangeKind::Introduced => "introduced",
                TransactionIssueChangeKind::Resolved => "resolved",
                TransactionIssueChangeKind::Changed => "changed",
                _ => "changed",
            }
            .to_owned(),
            previous: change
                .previous()
                .map(|issue| issue_to_dto(issue, &reference)),
            current: change
                .current()
                .map(|issue| issue_to_dto(issue, &reference)),
        },
        TransactionDetailItem::InstallResult(change) => TransactionDetailItemDto::InstallResult {
            cell: transaction_cell_reference(base, candidate, change.cell()),
            origin: change
                .origin()
                .map(|origin| transaction_origin(base, candidate, origin)),
            result: change
                .result()
                .map(|result| result_to_dto(result, &reference)),
        },
        _ => TransactionDetailItemDto::Unknown,
    }
}

fn transaction_cell_reference(
    base: &WorkbookSnapshot,
    candidate: &WorkbookSnapshot,
    id: CalculationCellId,
) -> CellReferenceDto {
    let workbook = if candidate.sheet_by_id(id.sheet_id()).is_some() {
        candidate
    } else {
        base
    };
    cell_reference(workbook, id)
}

fn transaction_origin(
    base: &WorkbookSnapshot,
    candidate: &WorkbookSnapshot,
    origin: MaterializedResultOrigin,
) -> MaterializedResultOriginDto {
    match origin {
        MaterializedResultOrigin::DirectFormula => MaterializedResultOriginDto {
            kind: "direct_formula".to_owned(),
            anchor: None,
            range: None,
        },
        MaterializedResultOrigin::LegacyArray { anchor, range } => MaterializedResultOriginDto {
            kind: "legacy_array".to_owned(),
            anchor: Some(transaction_cell_reference(base, candidate, anchor)),
            range: Some(range_text(range.start(), range.end())),
        },
        MaterializedResultOrigin::DynamicSpill { anchor, range } => MaterializedResultOriginDto {
            kind: "dynamic_spill".to_owned(),
            anchor: Some(transaction_cell_reference(base, candidate, anchor)),
            range: Some(range_text(range.start(), range.end())),
        },
        _ => MaterializedResultOriginDto {
            kind: "unknown".to_owned(),
            anchor: None,
            range: None,
        },
    }
}

fn issue_to_dto(
    issue: &CalculationIssue,
    reference: &impl Fn(CalculationCellId) -> CellReferenceDto,
) -> CalculationIssueDto {
    CalculationIssueDto {
        code: issue.code().as_str().to_owned(),
        message: issue.message().to_owned(),
        detail: issue.detail().map(str::to_owned),
        limit: issue.limit().map(|limit| limit.as_str().to_owned()),
        cause: issue.cause().map(reference),
        cycle_cells: issue.cycle_cells().iter().copied().map(reference).collect(),
    }
}

pub(crate) fn calculation_options_report(
    options: CalculationOptions,
) -> CalculationOptionsReportDto {
    let limits = options.limits();
    CalculationOptionsReportDto {
        today_serial: options.today_serial().map(FiniteNumber::get),
        now_serial: options.now_serial().map(FiniteNumber::get),
        random_seed: options.random_seed(),
        locale_profile: (options.locale_profile() != LocaleProfile::default()).then(|| {
            LocaleProfileDto {
                locale: locale_dto(options.locale_profile().locale()),
                display_language: Some(locale_dto(options.locale_profile().display_language())),
            }
        }),
        arithmetic_semantics: match options.arithmetic_semantics() {
            ArithmeticSemantics::ExcelNearZero => ArithmeticSemanticsDto::ExcelNearZero,
            ArithmeticSemantics::Ieee754 => ArithmeticSemanticsDto::Ieee754,
            _ => ArithmeticSemanticsDto::ExcelNearZero,
        },
        financial_solver_semantics: match options.financial_solver_semantics() {
            FinancialSolverSemantics::ExcelIterationBudget => {
                FinancialSolverSemanticsDto::ExcelIterationBudget
            }
            FinancialSolverSemantics::ExtendedSearch => FinancialSolverSemanticsDto::ExtendedSearch,
            _ => FinancialSolverSemanticsDto::ExcelIterationBudget,
        },
        limits: CalculationLimitsDto {
            max_formula_tokens: limits.max_formula_tokens(),
            max_formula_source_bytes: limits.max_formula_source_bytes(),
            max_formula_ast_nodes: limits.max_formula_ast_nodes(),
            max_formula_nesting_depth: limits.max_formula_nesting_depth(),
            max_dependency_edges: limits.max_dependency_edges(),
            max_reference_areas: limits.max_reference_areas(),
            max_array_cells: limits.max_array_cells(),
            max_text_length: limits.max_text_length(),
            max_function_iterations: limits.max_function_iterations(),
            max_let_bindings: limits.max_let_bindings(),
            max_lambda_depth: limits.max_lambda_depth(),
            max_lambda_invocations: limits.max_lambda_invocations(),
        },
    }
}

const fn recalculation_mode_dto(mode: RecalculationMode) -> RecalculationModeDto {
    match mode {
        RecalculationMode::Auto => RecalculationModeDto::Auto,
        RecalculationMode::Incremental => RecalculationModeDto::Incremental,
        RecalculationMode::Full => RecalculationModeDto::Full,
    }
}

const fn install_delta_basis_reason_name(reason: InstallDeltaBasisReason) -> &'static str {
    match reason {
        InstallDeltaBasisReason::NoInstalledCalculation => "no_installed_calculation",
        InstallDeltaBasisReason::PriorPendingEdits => "prior_pending_edits",
        InstallDeltaBasisReason::CalculationOptionsChanged => "calculation_options_changed",
        InstallDeltaBasisReason::InstalledCalculationIdentityMismatch => {
            "installed_calculation_identity_mismatch"
        }
        _ => "installed_calculation_identity_mismatch",
    }
}

pub(crate) fn hex_bytes(bytes: &[u8]) -> String {
    let mut value = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        use std::fmt::Write as _;
        write!(&mut value, "{byte:02x}").expect("writing to a String cannot fail");
    }
    value
}

pub(crate) fn cell_reference(
    workbook: &WorkbookSnapshot,
    id: CalculationCellId,
) -> CellReferenceDto {
    let sheet_name = workbook
        .sheet_by_id(id.sheet_id())
        .map_or_else(String::new, |sheet| sheet.name().as_str().to_owned());
    CellReferenceDto {
        sheet_id: id.sheet_id().get(),
        sheet_name,
        address: id.address().to_string(),
    }
}

pub(crate) fn edit_write_report(
    workbook: &WorkbookSnapshot,
    report: &cellrune::EditWriteReport,
) -> EditWriteReportDto {
    EditWriteReportDto {
        schema_version: INTEROP_SCHEMA_VERSION,
        affected_formulas: report
            .affected_formulas()
            .iter()
            .map(|cell| cell_reference(workbook, *cell))
            .collect(),
        requests_host_recalculation: report.requests_host_recalculation(),
        changed_parts: report
            .changed_parts()
            .iter()
            .map(|source| source.as_str().to_owned())
            .collect(),
        removed_parts: report
            .removed_parts()
            .iter()
            .map(|source| source.as_str().to_owned())
            .collect(),
        input_sha256: hex_bytes(report.input_hash().as_bytes()),
        output_sha256: hex_bytes(report.output_hash().as_bytes()),
    }
}

pub(crate) fn write_report(
    workbook: &WorkbookSnapshot,
    report: &cellrune::WriteReport,
) -> WriteReportDto {
    WriteReportDto {
        schema_version: INTEROP_SCHEMA_VERSION,
        complete: report.is_complete(),
        policy: match report.policy() {
            RecalculationWritePolicy::RequireComplete => "require_complete",
            RecalculationWritePolicy::InvalidateUnavailable => "invalidate_unavailable",
            _ => "unknown",
        }
        .to_owned(),
        materialized_count: count_u64(report.materialized_count()),
        invalidated_cells: report
            .invalidated_cells()
            .iter()
            .map(|cell| cell_reference(workbook, *cell))
            .collect(),
        changed_parts: report
            .changed_parts()
            .iter()
            .map(|source| source.as_str().to_owned())
            .collect(),
        removed_parts: report
            .removed_parts()
            .iter()
            .map(|source| source.as_str().to_owned())
            .collect(),
        diagnostic_count: count_u64(report.diagnostics().len()),
        diagnostics: report
            .diagnostics()
            .iter()
            .take(MAX_WRITE_REPORT_DIAGNOSTICS)
            .map(|diagnostic| diagnostic_dto(workbook, diagnostic))
            .collect(),
        diagnostics_truncated: report.diagnostics().len() > MAX_WRITE_REPORT_DIAGNOSTICS,
        output_sha256: hex_bytes(report.output_hash().as_bytes()),
    }
}

pub(crate) fn document_kind(draft: &WorkbookDraft) -> &'static str {
    match draft.document_kind() {
        Some(XlsxDocumentKind::Xlsx) => "xlsx",
        Some(XlsxDocumentKind::Xlsm) => "xlsm",
        None => "new_xlsx",
        Some(_) => "open_xml",
    }
}

pub(crate) const fn visibility_name(visibility: SheetVisibility) -> &'static str {
    match visibility {
        SheetVisibility::Visible => "visible",
        SheetVisibility::Hidden => "hidden",
        SheetVisibility::VeryHidden => "very_hidden",
    }
}

pub(crate) fn range_text(start: CellAddress, end: CellAddress) -> String {
    format!("{start}:{end}")
}

pub(crate) fn count_u64(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// Accepts every error the core reads, so a value read from a workbook can be written back.
fn parse_excel_error(value: &str) -> Result<ExcelError, InteropError> {
    ExcelError::from_spelling(value).ok_or_else(|| InteropError::excel_error(value.to_owned()))
}

pub(crate) fn value_to_dto(value: &CellValue) -> CellValueDto {
    match value {
        CellValue::Blank => CellValueDto::Blank,
        CellValue::Number(value) => CellValueDto::Number { value: value.get() },
        CellValue::Text(value) => CellValueDto::Text {
            value: value.clone(),
        },
        CellValue::Logical(value) => CellValueDto::Logical { value: *value },
        CellValue::Error(value) => CellValueDto::Error {
            value: value.as_str().to_owned(),
        },
        _ => CellValueDto::Unsupported,
    }
}

/// Converts one result, naming the cells an issue points to through `reference`.
pub(crate) fn result_to_dto(
    result: &CalculationCellResult,
    reference: &impl Fn(CalculationCellId) -> CellReferenceDto,
) -> CalculationResultDto {
    match result {
        CalculationCellResult::Value(value) => CalculationResultDto::Value {
            value: value_to_dto(value),
        },
        CalculationCellResult::Unavailable(issue) => {
            let issue = issue_to_dto(issue, reference);
            CalculationResultDto::Unavailable {
                code: issue.code,
                message: issue.message,
                detail: issue.detail,
                limit: issue.limit,
                cause: issue.cause,
                cycle_cells: issue.cycle_cells,
            }
        }
    }
}

const fn execution_mode_name(mode: CalculationExecutionMode) -> &'static str {
    match mode {
        CalculationExecutionMode::Incremental => "incremental",
        CalculationExecutionMode::Full => "full",
    }
}

const fn decision_reason_name(reason: CalculationDecisionReason) -> &'static str {
    match reason {
        CalculationDecisionReason::InitialCalculation => "initial_calculation",
        CalculationDecisionReason::FullRequested => "full_requested",
        CalculationDecisionReason::IncrementalRequested => "incremental_requested",
        CalculationDecisionReason::DirtySubset => "dirty_subset",
        CalculationDecisionReason::NoDirtyFormulas => "no_dirty_formulas",
        CalculationDecisionReason::TopologyChanged => "topology_changed",
        CalculationDecisionReason::OptionsChanged => "options_changed",
        CalculationDecisionReason::DynamicTopology => "dynamic_topology",
        CalculationDecisionReason::DirtySetCoversWorkbook => "dirty_set_covers_workbook",
        _ => "unknown",
    }
}
