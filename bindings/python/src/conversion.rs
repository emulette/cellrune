use cellrune_interop::{
    AlignmentDto, BorderDto, BorderEdgeDto, CalculationDeltaDto, CalculationDeltaPageDto,
    CalculationReportDto, CalculationResultDto, CapabilityPageDto, CellDto, CellFormatDto,
    CellFormatPageDto, CellReferenceDto, CellValueDto, ColorDto, DefinedNameInspectionDto,
    DefinedNameInspectionResultDto, DefinedNameReferenceAreaDto, DefinedNameSheetSpanDto,
    EditReceiptDto, EditReceiptV2Dto, EditWriteReportDto, FillDto, FontDto,
    FunctionCatalogReportDto, FunctionUsageReportDto, PreviewChangesDto, RangePageDto,
    RangeValueDto, TransactionImpactPageDto, UnavailableValueDto, WorkbookFingerprintDto,
    WorkbookSummaryDto, WorkbookTransactionReceiptDto, WritableCellValueDto, WriteReportDto,
};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyDict, PyFloat, PyInt, PyList, PyString, PyTuple};

pub(crate) fn preview_changes<'py>(
    py: Python<'py>,
    value: &PreviewChangesDto,
) -> PyResult<Bound<'py, PyDict>> {
    json_dict(py, value)
}

pub(crate) fn transaction_impact_page<'py>(
    py: Python<'py>,
    value: &TransactionImpactPageDto,
) -> PyResult<Bound<'py, PyDict>> {
    json_dict(py, value)
}

pub(crate) fn transaction_receipt<'py>(
    py: Python<'py>,
    value: &WorkbookTransactionReceiptDto,
) -> PyResult<Bound<'py, PyDict>> {
    json_dict(py, value)
}

pub(crate) fn json_dict<'py, T: serde::Serialize>(
    py: Python<'py>,
    value: &T,
) -> PyResult<Bound<'py, PyDict>> {
    let json = serde_json::to_string(value).map_err(|_| {
        crate::error::into_py_error(py, cellrune_interop::InteropError::serialization())
    })?;
    Ok(py
        .import("json")?
        .call_method1("loads", (json,))?
        .cast_into::<PyDict>()?)
}

/// The rows of a range write read directly when every cell is a dictionary holding exactly what
/// its kind needs, as `json.dumps` and the request's reading would take it: a `kind` and, except
/// for a blank, a `value` that is a number for a number, text for text or an error, and a logical
/// value for a logical one. `None` for anything else, which the caller reads through text so that
/// it fails as it always has.
pub(crate) fn writable_rows(rows: &Bound<'_, PyAny>) -> Option<Vec<Vec<WritableCellValueDto>>> {
    sequence(rows)?
        .into_iter()
        .map(|row| {
            sequence(&row)?
                .into_iter()
                .map(|cell| writable_cell(&cell))
                .collect()
        })
        .collect()
}

/// The items of a list or tuple, which `json.dumps` writes as arrays.
fn sequence<'py>(value: &Bound<'py, PyAny>) -> Option<Vec<Bound<'py, PyAny>>> {
    if let Ok(list) = value.cast::<PyList>() {
        Some(list.iter().collect())
    } else {
        value
            .cast::<PyTuple>()
            .ok()
            .map(|tuple| tuple.iter().collect())
    }
}

fn writable_cell(cell: &Bound<'_, PyAny>) -> Option<WritableCellValueDto> {
    // `json.dumps` reads a dictionary subclass through its `items`, and refuses keys of types
    // JSON has no key for, which a lookup by `kind` or `value` could still match.
    let cell = cell.cast_exact::<PyDict>().ok()?;
    if !cell
        .keys()
        .iter()
        .all(|key| key.is_exact_instance_of::<PyString>())
    {
        return None;
    }
    let kind = cell.get_item("kind").ok()??;
    let kind = kind.cast::<PyString>().ok()?.to_cow().ok()?;
    if kind == "blank" {
        return (cell.len() == 1).then_some(WritableCellValueDto::Blank);
    }
    if cell.len() != 2 {
        return None;
    }
    let value = cell.get_item("value").ok()??;
    let text = || {
        value
            .cast::<PyString>()
            .ok()
            .and_then(|text| text.to_cow().ok().map(std::borrow::Cow::into_owned))
    };
    match kind.as_ref() {
        "number" => {
            // A logical value is an integer to Python but `true` or `false` to JSON.
            let number = if value.is_instance_of::<PyBool>() {
                return None;
            } else if let Ok(number) = value.cast::<PyFloat>() {
                number.value()
            } else if value.is_instance_of::<PyInt>() {
                // JSON reads an integer of 64 bits as the double nearest to it.
                match value.extract::<i64>() {
                    Ok(number) => number as f64,
                    Err(_) => value.extract::<u64>().ok()? as f64,
                }
            } else {
                return None;
            };
            number
                .is_finite()
                .then_some(WritableCellValueDto::Number { value: number })
        }
        "text" => text().map(|value| WritableCellValueDto::Text { value }),
        "error" => text().map(|value| WritableCellValueDto::Error { value }),
        "logical" => value
            .cast::<PyBool>()
            .ok()
            .map(|logical| WritableCellValueDto::Logical {
                value: logical.is_true(),
            }),
        _ => None,
    }
}

pub(crate) fn cell_format_page<'py>(
    py: Python<'py>,
    value: &CellFormatPageDto,
) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(py);
    result.set_item("schema_version", value.schema_version)?;
    result.set_item("sheet", &value.sheet)?;
    result.set_item("start", &value.start)?;
    result.set_item("end", &value.end)?;
    result.set_item("total_cells", value.total_cells)?;
    result.set_item("offset", value.offset)?;
    result.set_item("next_offset", value.next_offset)?;
    let cells = PyList::empty(py);
    for cell in &value.cells {
        let item = PyDict::new(py);
        item.set_item("address", &cell.address)?;
        item.set_item("format", cell_format(py, &cell.format)?)?;
        cells.append(item)?;
    }
    result.set_item("cells", cells)?;
    let widths = PyList::empty(py);
    for width in &value.column_widths {
        let item = PyDict::new(py);
        item.set_item("first", width.first)?;
        item.set_item("last", width.last)?;
        item.set_item("width", width.width)?;
        widths.append(item)?;
    }
    result.set_item("column_widths", widths)?;
    let heights = PyList::empty(py);
    for height in &value.row_heights {
        let item = PyDict::new(py);
        item.set_item("row", height.row)?;
        item.set_item("height", height.height)?;
        heights.append(item)?;
    }
    result.set_item("row_heights", heights)?;
    Ok(result)
}

fn cell_format<'py>(py: Python<'py>, value: &CellFormatDto) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(py);
    result.set_item("font", font(py, &value.font)?)?;
    result.set_item("fill", fill(py, &value.fill)?)?;
    result.set_item("border", border(py, &value.border)?)?;
    result.set_item("alignment", alignment(py, &value.alignment)?)?;
    Ok(result)
}

fn font<'py>(py: Python<'py>, value: &FontDto) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(py);
    result.set_item("name", &value.name)?;
    result.set_item("size", value.size)?;
    result.set_item("bold", value.bold)?;
    result.set_item("italic", value.italic)?;
    result.set_item("underline", &value.underline)?;
    result.set_item("strike", value.strike)?;
    result.set_item("color", optional_color(py, value.color.as_ref())?)?;
    Ok(result)
}

fn fill<'py>(py: Python<'py>, value: &FillDto) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(py);
    match value {
        FillDto::Pattern {
            pattern,
            foreground,
            background,
        } => {
            result.set_item("kind", "pattern")?;
            result.set_item("pattern", pattern)?;
            result.set_item("foreground", optional_color(py, foreground.as_ref())?)?;
            result.set_item("background", optional_color(py, background.as_ref())?)?;
        }
        FillDto::Gradient => result.set_item("kind", "gradient")?,
    }
    Ok(result)
}

fn border<'py>(py: Python<'py>, value: &BorderDto) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(py);
    result.set_item("left", border_edge(py, &value.left)?)?;
    result.set_item("right", border_edge(py, &value.right)?)?;
    result.set_item("top", border_edge(py, &value.top)?)?;
    result.set_item("bottom", border_edge(py, &value.bottom)?)?;
    result.set_item("diagonal", border_edge(py, &value.diagonal)?)?;
    result.set_item("diagonal_up", value.diagonal_up)?;
    result.set_item("diagonal_down", value.diagonal_down)?;
    Ok(result)
}

fn border_edge<'py>(py: Python<'py>, value: &BorderEdgeDto) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(py);
    result.set_item("style", &value.style)?;
    result.set_item("color", optional_color(py, value.color.as_ref())?)?;
    Ok(result)
}

fn alignment<'py>(py: Python<'py>, value: &AlignmentDto) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(py);
    result.set_item("horizontal", &value.horizontal)?;
    result.set_item("vertical", &value.vertical)?;
    result.set_item("wrap_text", value.wrap_text)?;
    result.set_item("shrink_to_fit", value.shrink_to_fit)?;
    result.set_item("indent", value.indent)?;
    result.set_item("text_rotation", value.text_rotation)?;
    Ok(result)
}

fn optional_color<'py>(
    py: Python<'py>,
    value: Option<&ColorDto>,
) -> PyResult<Option<Bound<'py, PyDict>>> {
    value.map(|color| self::color(py, color)).transpose()
}

fn color<'py>(py: Python<'py>, value: &ColorDto) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(py);
    let tint = match value {
        ColorDto::Argb { argb, tint } => {
            result.set_item("kind", "argb")?;
            result.set_item("argb", argb)?;
            tint
        }
        ColorDto::Theme { index, tint } => {
            result.set_item("kind", "theme")?;
            result.set_item("index", index)?;
            tint
        }
        ColorDto::Indexed { index, tint } => {
            result.set_item("kind", "indexed")?;
            result.set_item("index", index)?;
            tint
        }
        ColorDto::Automatic { tint } => {
            result.set_item("kind", "automatic")?;
            tint
        }
    };
    result.set_item("tint", *tint)?;
    Ok(result)
}

pub(crate) fn workbook_summary<'py>(
    py: Python<'py>,
    value: &WorkbookSummaryDto,
) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(py);
    result.set_item("schema_version", value.schema_version)?;
    result.set_item("semantic_revision", value.semantic_revision)?;
    result.set_item("fingerprint", workbook_fingerprint(py, &value.fingerprint)?)?;
    result.set_item("document_backed", value.document_backed)?;
    result.set_item("document_kind", &value.document_kind)?;
    result.set_item("date_system", &value.date_system)?;
    result.set_item("diagnostic_count", value.diagnostic_count)?;
    result.set_item("full_calculation_on_load", value.full_calculation_on_load)?;
    let sheets = PyList::empty(py);
    for sheet in &value.sheets {
        let item = PyDict::new(py);
        item.set_item("id", sheet.id)?;
        item.set_item("name", &sheet.name)?;
        item.set_item("visibility", &sheet.visibility)?;
        item.set_item("cell_count", sheet.cell_count)?;
        item.set_item("used_range", sheet.used_range.as_deref())?;
        item.set_item("merged_ranges", &sheet.merged_ranges)?;
        let tables = PyList::empty(py);
        for table in &sheet.tables {
            let table_item = PyDict::new(py);
            table_item.set_item("id", table.id)?;
            table_item.set_item("name", &table.name)?;
            table_item.set_item("display_name", &table.display_name)?;
            table_item.set_item("range", &table.range)?;
            table_item.set_item("header_row_count", table.header_row_count)?;
            table_item.set_item("totals_row_count", table.totals_row_count)?;
            let columns = PyList::empty(py);
            for column in &table.columns {
                let column_item = PyDict::new(py);
                column_item.set_item("id", column.id)?;
                column_item.set_item("name", &column.name)?;
                column_item
                    .set_item("totals_row_function", column.totals_row_function.as_deref())?;
                columns.append(column_item)?;
            }
            table_item.set_item("columns", columns)?;
            tables.append(table_item)?;
        }
        item.set_item("tables", tables)?;
        item.set_item("auto_filter", sheet.auto_filter.as_deref())?;
        if !sheet.auto_filter_filtered_columns.is_empty() {
            item.set_item(
                "auto_filter_filtered_columns",
                &sheet.auto_filter_filtered_columns,
            )?;
        }
        if !sheet.hidden_rows.is_empty() {
            item.set_item("hidden_rows", &sheet.hidden_rows)?;
        }
        if let Some(pane) = &sheet.frozen_pane {
            let frozen_pane = PyDict::new(py);
            frozen_pane.set_item("rows", pane.rows)?;
            frozen_pane.set_item("columns", pane.columns)?;
            item.set_item("frozen_pane", frozen_pane)?;
        }
        if let Some(tab_color) = &sheet.tab_color {
            item.set_item("tab_color", color(py, tab_color)?)?;
        }
        if !sheet.hidden_columns.is_empty() {
            item.set_item("hidden_columns", &sheet.hidden_columns)?;
        }
        for (key, spans) in [
            ("row_outlines", &sheet.row_outlines),
            ("column_outlines", &sheet.column_outlines),
        ] {
            if spans.is_empty() {
                continue;
            }
            let outlines = PyList::empty(py);
            for span in spans {
                let outline = PyDict::new(py);
                outline.set_item("first", span.first)?;
                outline.set_item("last", span.last)?;
                outline.set_item("level", span.level)?;
                outline.set_item("collapsed", span.collapsed)?;
                outlines.append(outline)?;
            }
            item.set_item(key, outlines)?;
        }
        sheets.append(item)?;
    }
    result.set_item("sheets", sheets)?;
    Ok(result)
}

fn workbook_fingerprint<'py>(
    py: Python<'py>,
    value: &WorkbookFingerprintDto,
) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(py);
    result.set_item("schema_version", value.schema_version)?;
    result.set_item("digest_hex", &value.digest_hex)?;
    Ok(result)
}

pub(crate) fn calculation_report<'py>(
    py: Python<'py>,
    value: &CalculationReportDto,
) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(py);
    result.set_item("schema_version", value.schema_version)?;
    result.set_item("semantic_revision", value.semantic_revision)?;
    result.set_item("formula_count", value.formula_count)?;
    result.set_item("value_count", value.value_count)?;
    result.set_item("unavailable_count", value.unavailable_count)?;
    result.set_item("materialized_cell_count", value.materialized_cell_count)?;
    Ok(result)
}

pub(crate) fn edit_receipt<'py>(
    py: Python<'py>,
    value: &EditReceiptDto,
) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(py);
    result.set_item("schema_version", value.schema_version)?;
    result.set_item("base_revision", value.base_revision)?;
    result.set_item("result_revision", value.result_revision)?;
    result.set_item("applied_change_count", value.applied_change_count)?;
    let changed_cells = PyList::empty(py);
    for cell in &value.changed_cells {
        changed_cells.append(cell_reference(py, cell)?)?;
    }
    result.set_item("changed_cells", changed_cells)?;
    let calculation_changed_cells = PyList::empty(py);
    for cell in &value.calculation_changed_cells {
        calculation_changed_cells.append(cell_reference(py, cell)?)?;
    }
    result.set_item("calculation_changed_cells", calculation_changed_cells)?;
    result.set_item("created_sheet_ids", &value.created_sheet_ids)?;
    result.set_item("topology_changed", value.topology_changed)?;
    result.set_item(
        "calculation_metadata_changed",
        value.calculation_metadata_changed,
    )?;
    if let Some(inverse) = &value.inverse {
        result.set_item("inverse", json_dict(py, inverse)?)?;
    }
    Ok(result)
}

pub(crate) fn edit_receipt_v2<'py>(
    py: Python<'py>,
    value: &EditReceiptV2Dto,
) -> PyResult<Bound<'py, PyDict>> {
    let result = edit_receipt(py, &value.receipt)?;
    result.set_item("changed_table_ids", &value.changed_table_ids)?;
    Ok(result)
}

pub(crate) fn calculation_delta<'py>(
    py: Python<'py>,
    value: &CalculationDeltaDto,
) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(py);
    result.set_item("schema_version", value.schema_version)?;
    result.set_item("cursor", value.cursor)?;
    result.set_item("base_revision", value.base_revision)?;
    result.set_item("result_revision", value.result_revision)?;
    result.set_item("mode", &value.mode)?;
    result.set_item("reason", &value.reason)?;
    result.set_item("dirty_count", value.dirty_count)?;
    result.set_item("evaluated_count", value.evaluated_count)?;
    result.set_item("parsed_formula_count", value.parsed_formula_count)?;
    let changed_cells = PyList::empty(py);
    for change in &value.changed_cells {
        let item = PyDict::new(py);
        item.set_item("cell", cell_reference(py, &change.cell)?)?;
        item.set_item("origin", &change.origin)?;
        item.set_item(
            "anchor",
            change
                .anchor
                .as_ref()
                .map(|anchor| cell_reference(py, anchor))
                .transpose()?,
        )?;
        item.set_item("range", change.range.as_deref())?;
        item.set_item("result", calculation_result(py, &change.result)?)?;
        changed_cells.append(item)?;
    }
    result.set_item("changed_cells", changed_cells)?;
    let removed = PyList::empty(py);
    for cell in &value.removed_materialized_cells {
        removed.append(cell_reference(py, cell)?)?;
    }
    result.set_item("removed_materialized_cells", removed)?;
    Ok(result)
}

pub(crate) fn calculation_delta_page<'py>(
    py: Python<'py>,
    value: &CalculationDeltaPageDto,
) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(py);
    result.set_item("schema_version", value.schema_version)?;
    result.set_item("requested_cursor", value.requested_cursor)?;
    result.set_item("next_cursor", value.next_cursor)?;
    let deltas = PyList::empty(py);
    for delta in &value.deltas {
        deltas.append(calculation_delta(py, delta)?)?;
    }
    result.set_item("deltas", deltas)?;
    Ok(result)
}

pub(crate) fn range_page<'py>(
    py: Python<'py>,
    value: &RangePageDto,
) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(py);
    result.set_item("schema_version", value.schema_version)?;
    result.set_item("sheet", &value.sheet)?;
    result.set_item("start", &value.start)?;
    result.set_item("end", &value.end)?;
    result.set_item("total_cells", value.total_cells)?;
    result.set_item("offset", value.offset)?;
    result.set_item("next_offset", value.next_offset)?;
    let cells = PyList::empty(py);
    for cell in &value.cells {
        cells.append(cell_dict(py, cell)?)?;
    }
    result.set_item("cells", cells)?;
    if let Some(values) = &value.values {
        let entries = PyList::empty(py);
        for entry in values {
            let item = PyDict::new(py);
            item.set_item("address", &entry.address)?;
            item.set_item("value", range_value(py, &entry.value)?)?;
            if let Some(display_text) = &entry.display_text {
                item.set_item("display_text", display_text)?;
            }
            entries.append(item)?;
        }
        result.set_item("values", entries)?;
    }
    if let Some(rows) = &value.rows {
        result.set_item("rows", range_value_rows(py, rows)?)?;
    }
    if let Some(display_rows) = &value.display_rows {
        result.set_item("display_rows", display_rows)?;
    }
    Ok(result)
}

pub(crate) fn defined_name_inspection<'py>(
    py: Python<'py>,
    value: &DefinedNameInspectionDto,
) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(py);
    result.set_item("schema_version", value.schema_version)?;
    result.set_item("result", defined_name_result(py, &value.result)?)?;
    Ok(result)
}

fn defined_name_result<'py>(
    py: Python<'py>,
    value: &DefinedNameInspectionResultDto,
) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(py);
    match value {
        DefinedNameInspectionResultDto::Rectangular {
            sheet_id,
            sheet_name,
            range,
        } => {
            result.set_item("kind", "rectangular")?;
            result.set_item("sheet_id", sheet_id)?;
            result.set_item("sheet_name", sheet_name)?;
            result.set_item("range", range)?;
        }
        DefinedNameInspectionResultDto::ThreeDimensional { sheet_span, range } => {
            result.set_item("kind", "three_dimensional")?;
            result.set_item("sheet_span", defined_name_sheet_span(py, sheet_span)?)?;
            result.set_item("range", range)?;
        }
        DefinedNameInspectionResultDto::NonRectangular { areas } => {
            result.set_item("kind", "non_rectangular")?;
            let converted = PyList::empty(py);
            for area in areas {
                converted.append(defined_name_area(py, area)?)?;
            }
            result.set_item("areas", converted)?;
        }
        DefinedNameInspectionResultDto::EmptyReference => {
            result.set_item("kind", "empty_reference")?;
        }
        DefinedNameInspectionResultDto::DynamicFormula {
            dynamic_kind,
            formula,
        } => {
            result.set_item("kind", "dynamic_formula")?;
            result.set_item("dynamic_kind", dynamic_kind.as_str())?;
            result.set_item("formula", formula)?;
        }
        DefinedNameInspectionResultDto::Constant { formula } => {
            result.set_item("kind", "constant")?;
            result.set_item("formula", formula)?;
        }
        DefinedNameInspectionResultDto::ExternalReference {
            locator,
            workbook,
            sheet,
            sheet_end,
            target_kind,
            target_text,
        } => {
            result.set_item("kind", "external_reference")?;
            result.set_item("locator", locator.as_deref())?;
            result.set_item("workbook", workbook)?;
            result.set_item("sheet", sheet.as_deref())?;
            result.set_item("sheet_end", sheet_end.as_deref())?;
            result.set_item("target_kind", target_kind.as_str())?;
            result.set_item("target_text", target_text)?;
        }
        DefinedNameInspectionResultDto::Invalid { reason, detail } => {
            result.set_item("kind", "invalid")?;
            result.set_item("reason", reason.as_str())?;
            result.set_item("detail", detail.as_deref())?;
        }
        DefinedNameInspectionResultDto::Unsupported { reason, detail } => {
            result.set_item("kind", "unsupported")?;
            result.set_item("reason", reason.as_str())?;
            result.set_item("detail", detail.as_deref())?;
        }
        DefinedNameInspectionResultDto::NotFound => {
            result.set_item("kind", "not_found")?;
        }
    }
    Ok(result)
}

fn defined_name_area<'py>(
    py: Python<'py>,
    value: &DefinedNameReferenceAreaDto,
) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(py);
    match value {
        DefinedNameReferenceAreaDto::Rectangular {
            sheet_id,
            sheet_name,
            range,
        } => {
            result.set_item("kind", "rectangular")?;
            result.set_item("sheet_id", sheet_id)?;
            result.set_item("sheet_name", sheet_name)?;
            result.set_item("range", range)?;
        }
        DefinedNameReferenceAreaDto::ThreeDimensional { sheet_span, range } => {
            result.set_item("kind", "three_dimensional")?;
            result.set_item("sheet_span", defined_name_sheet_span(py, sheet_span)?)?;
            result.set_item("range", range)?;
        }
    }
    Ok(result)
}

fn defined_name_sheet_span<'py>(
    py: Python<'py>,
    value: &DefinedNameSheetSpanDto,
) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(py);
    result.set_item("start_sheet_id", value.start_sheet_id)?;
    result.set_item("start_sheet_name", &value.start_sheet_name)?;
    result.set_item("end_sheet_id", value.end_sheet_id)?;
    result.set_item("end_sheet_name", &value.end_sheet_name)?;
    Ok(result)
}

pub(crate) fn function_usage<'py>(
    py: Python<'py>,
    value: &FunctionUsageReportDto,
) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(py);
    result.set_item("schema_version", value.schema_version)?;
    result.set_item("formula_count", value.formula_count)?;
    result.set_item("parsed_formula_count", value.parsed_formula_count)?;
    result.set_item("unparsed_formula_count", value.unparsed_formula_count)?;
    let entries = PyList::empty(py);
    for entry in &value.entries {
        let item = PyDict::new(py);
        item.set_item("name", &entry.name)?;
        item.set_item("supported", entry.supported)?;
        item.set_item("call_count", entry.call_count)?;
        item.set_item("formula_count", entry.formula_count)?;
        let samples = PyList::empty(py);
        for sample in &entry.sample_cells {
            let cell = PyDict::new(py);
            cell.set_item("sheet_id", sample.sheet_id)?;
            cell.set_item("sheet_name", &sample.sheet_name)?;
            cell.set_item("address", &sample.address)?;
            samples.append(cell)?;
        }
        item.set_item("sample_cells", samples)?;
        entries.append(item)?;
    }
    result.set_item("entries", entries)?;
    Ok(result)
}

pub(crate) fn function_catalog<'py>(
    py: Python<'py>,
    value: &FunctionCatalogReportDto,
) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(py);
    result.set_item("schema_version", value.schema_version)?;
    let entries = PyList::empty(py);
    for entry in &value.entries {
        let item = PyDict::new(py);
        item.set_item("name", &entry.name)?;
        item.set_item("canonical_name", &entry.canonical_name)?;
        item.set_item("alias", entry.alias)?;
        item.set_item("returns_array", entry.returns_array)?;
        item.set_item("official", entry.official)?;
        item.set_item("min_arguments", entry.min_arguments)?;
        item.set_item("max_arguments", entry.max_arguments)?;
        item.set_item("argument_step", entry.argument_step)?;
        entries.append(item)?;
    }
    result.set_item("entries", entries)?;
    Ok(result)
}

pub(crate) fn capability_page<'py>(
    py: Python<'py>,
    value: &CapabilityPageDto,
) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(py);
    result.set_item("schema_version", value.schema_version)?;
    result.set_item("formula_count", value.formula_count)?;
    result.set_item("supported_count", value.supported_count)?;
    result.set_item("offset", value.offset)?;
    result.set_item("next_offset", value.next_offset)?;
    let entries = PyList::empty(py);
    for entry in &value.entries {
        let item = PyDict::new(py);
        item.set_item("cell", cell_reference(py, &entry.cell)?)?;
        item.set_item("supported", entry.supported)?;
        item.set_item("issue_codes", &entry.issue_codes)?;
        entries.append(item)?;
    }
    result.set_item("entries", entries)?;
    Ok(result)
}

pub(crate) fn edit_write_report<'py>(
    py: Python<'py>,
    value: &EditWriteReportDto,
) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(py);
    result.set_item("schema_version", value.schema_version)?;
    let affected = PyList::empty(py);
    for cell in &value.affected_formulas {
        affected.append(cell_reference(py, cell)?)?;
    }
    result.set_item("affected_formulas", affected)?;
    result.set_item(
        "requests_host_recalculation",
        value.requests_host_recalculation,
    )?;
    result.set_item("changed_parts", &value.changed_parts)?;
    result.set_item("removed_parts", &value.removed_parts)?;
    result.set_item("input_sha256", &value.input_sha256)?;
    result.set_item("output_sha256", &value.output_sha256)?;
    Ok(result)
}

pub(crate) fn write_report<'py>(
    py: Python<'py>,
    value: &WriteReportDto,
) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(py);
    result.set_item("schema_version", value.schema_version)?;
    result.set_item("complete", value.complete)?;
    result.set_item("policy", &value.policy)?;
    result.set_item("materialized_count", value.materialized_count)?;
    let invalidated = PyList::empty(py);
    for cell in &value.invalidated_cells {
        let item = PyDict::new(py);
        item.set_item("sheet_id", cell.sheet_id)?;
        item.set_item("sheet_name", &cell.sheet_name)?;
        item.set_item("address", &cell.address)?;
        invalidated.append(item)?;
    }
    result.set_item("invalidated_cells", invalidated)?;
    result.set_item("changed_parts", &value.changed_parts)?;
    result.set_item("removed_parts", &value.removed_parts)?;
    result.set_item("diagnostic_count", value.diagnostic_count)?;
    let diagnostics = PyList::empty(py);
    for diagnostic in &value.diagnostics {
        diagnostics.append(json_dict(py, diagnostic)?)?;
    }
    result.set_item("output_sha256", &value.output_sha256)?;
    result.set_item("diagnostics", diagnostics)?;
    result.set_item("diagnostics_truncated", value.diagnostics_truncated)?;
    Ok(result)
}

fn cell_dict<'py>(py: Python<'py>, cell: &CellDto) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(py);
    result.set_item("address", &cell.address)?;
    result.set_item("formula", cell.formula.as_deref())?;
    result.set_item("source_value", cell_value(py, &cell.source_value)?)?;
    result.set_item(
        "source_value_state",
        match cell.source_value_state {
            cellrune_interop::SavedValueStateDto::Literal => "literal",
            cellrune_interop::SavedValueStateDto::Saved => "saved",
            cellrune_interop::SavedValueStateDto::Missing => "missing",
            cellrune_interop::SavedValueStateDto::Invalid => "invalid",
        },
    )?;
    result.set_item(
        "calculated",
        cell.calculated
            .as_ref()
            .map(|calculated| calculation_result(py, calculated))
            .transpose()?,
    )?;
    let number_format = PyDict::new(py);
    number_format.set_item("id", cell.number_format.id)?;
    number_format.set_item("code", cell.number_format.code.as_deref())?;
    number_format.set_item("kind", &cell.number_format.kind)?;
    result.set_item("number_format", number_format)?;
    if let Some(display_text) = &cell.display_text {
        result.set_item("display_text", display_text)?;
    }
    Ok(result)
}

fn calculation_result<'py>(
    py: Python<'py>,
    value: &CalculationResultDto,
) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(py);
    match value {
        CalculationResultDto::Value { value } => {
            result.set_item("kind", "value")?;
            result.set_item("value", cell_value(py, value)?)?;
        }
        CalculationResultDto::Unavailable {
            code,
            message,
            detail,
            limit,
            cause,
            cycle_cells,
        } => {
            result.set_item("kind", "unavailable")?;
            result.set_item("code", code)?;
            result.set_item("message", message)?;
            result.set_item("detail", detail.as_deref())?;
            if let Some(limit) = limit {
                result.set_item("limit", limit)?;
            }
            if let Some(cause) = cause {
                result.set_item("cause", cell_reference(py, cause)?)?;
            }
            if !cycle_cells.is_empty() {
                let cells = PyList::empty(py);
                for cell in cycle_cells {
                    cells.append(cell_reference(py, cell)?)?;
                }
                result.set_item("cycle_cells", cells)?;
            }
        }
    }
    Ok(result)
}

pub(crate) fn range_value_rows<'py>(
    py: Python<'py>,
    rows: &[Vec<RangeValueDto>],
) -> PyResult<Bound<'py, PyList>> {
    let result = PyList::empty(py);
    for row in rows {
        let values = PyList::empty(py);
        for value in row {
            values.append(range_value(py, value)?)?;
        }
        result.append(values)?;
    }
    Ok(result)
}

fn range_value<'py>(py: Python<'py>, value: &RangeValueDto) -> PyResult<Bound<'py, PyDict>> {
    match value {
        RangeValueDto::Value(value) => cell_value(py, value),
        RangeValueDto::Unavailable(UnavailableValueDto::Unavailable {
            code,
            message,
            detail,
            limit,
            cause,
            cycle_cells,
        }) => {
            let unavailable = PyDict::new(py);
            unavailable.set_item("kind", "unavailable")?;
            unavailable.set_item("code", code)?;
            unavailable.set_item("message", message)?;
            unavailable.set_item("detail", detail.as_deref())?;
            if let Some(limit) = limit {
                unavailable.set_item("limit", limit)?;
            }
            if let Some(cause) = cause {
                unavailable.set_item("cause", cell_reference(py, cause)?)?;
            }
            if !cycle_cells.is_empty() {
                let cells = PyList::empty(py);
                for cell in cycle_cells {
                    cells.append(cell_reference(py, cell)?)?;
                }
                unavailable.set_item("cycle_cells", cells)?;
            }
            Ok(unavailable)
        }
    }
}

pub(crate) fn cell_reference<'py>(
    py: Python<'py>,
    value: &CellReferenceDto,
) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(py);
    result.set_item("sheet_id", value.sheet_id)?;
    result.set_item("sheet_name", &value.sheet_name)?;
    result.set_item("address", &value.address)?;
    Ok(result)
}

fn cell_value<'py>(py: Python<'py>, value: &CellValueDto) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(py);
    match value {
        CellValueDto::Blank => result.set_item("kind", "blank")?,
        CellValueDto::Number { value } => {
            result.set_item("kind", "number")?;
            result.set_item("value", value)?;
        }
        CellValueDto::Text { value } => {
            result.set_item("kind", "text")?;
            result.set_item("value", value)?;
        }
        CellValueDto::Logical { value } => {
            result.set_item("kind", "logical")?;
            result.set_item("value", value)?;
        }
        CellValueDto::Error { value } => {
            result.set_item("kind", "error")?;
            result.set_item("value", value)?;
        }
        CellValueDto::Unsupported => result.set_item("kind", "unsupported")?,
    }
    Ok(result)
}
