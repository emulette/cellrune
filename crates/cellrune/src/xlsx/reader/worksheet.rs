use quick_xml::events::Event;

use super::super::error::compatibility;
use super::super::package::PartPath;
use super::super::xml::{
    DOCUMENT_RELATIONSHIPS_STRICT, DOCUMENT_RELATIONSHIPS_TRANSITIONAL, XmlAttributes, XmlBudget,
    decode_cdata, decode_reference, decode_text, is_spreadsheet_element, read_attributes,
    read_event, reader, require_spreadsheet_element,
};
use super::super::{ReadLimits, XlsxErrorCode, XlsxReadError};
use super::PresentationCapture;
use super::auto_filter::SheetAutoFilterCollector;
use super::data_validation::{self, DataValidationCollector};
use super::formula_cell::{ArrayFormulaRanges, SharedFormulaTable};
use super::hyperlink::{HyperlinkCollector, PendingHyperlink};
use super::merge::MergedRangeCollector;
use super::metadata::CellMetadata;
use super::phonetic::{PhoneticReadBudget, parse_bool, parse_properties};
use super::shared_strings::SharedStrings;
use super::styles::Styles;
use super::worksheet_cell::{CellBuilder, CellFinishContext};
use crate::presentation::standard_column_width;
use crate::workbook::SheetBuilder;
use crate::{
    CellAddress, Column, ColumnPhoneticVisibility, DateSystem, Diagnostic, DiagnosticCode,
    DiagnosticSeverity, DocumentPresentation, EXCEL_MAX_COLUMNS, EXCEL_MAX_ROWS, FrozenPane,
    NumberFormat, Outline, Row, SheetId, SourceLocation,
};

const WORKSHEET: &[u8] = b"worksheet";
const COLUMNS: &[u8] = b"cols";
const COLUMN: &[u8] = b"col";
const SHEET_PROPERTIES: &[u8] = b"sheetPr";
const TAB_COLOR: &[u8] = b"tabColor";
const SHEET_VIEWS: &[u8] = b"sheetViews";
const SHEET_VIEW: &[u8] = b"sheetView";
const PANE: &[u8] = b"pane";
const SHEET_DATA: &[u8] = b"sheetData";
const ROW: &[u8] = b"row";
const CELL: &[u8] = b"c";
const PHONETIC_PROPERTIES: &[u8] = b"phoneticPr";
const SHEET_FORMAT_PROPERTIES: &[u8] = b"sheetFormatPr";
const MERGE_CELLS: &[u8] = b"mergeCells";
const MERGE_CELL: &[u8] = b"mergeCell";
const TABLE_PARTS: &[u8] = b"tableParts";
const TABLE_PART: &[u8] = b"tablePart";
const AUTO_FILTER: &[u8] = b"autoFilter";
const FILTER_COLUMN: &[u8] = b"filterColumn";
/// The elements that declare a `<filterColumn>` condition.
const FILTER_CONDITIONS: [&[u8]; 6] = [
    b"filters",
    b"customFilters",
    b"top10",
    b"dynamicFilter",
    b"colorFilter",
    b"iconFilter",
];
#[derive(Debug, Default)]
struct WorksheetParseState {
    saw_root: bool,
    saw_sheet_data: bool,
    sheet_properties_depth: Option<u64>,
    sheet_views_depth: Option<u64>,
    sheet_view_depth: Option<u64>,
    default_view_active: bool,
    saw_default_view: bool,
    saw_default_pane: bool,
    columns_depth: Option<u64>,
    saw_worksheet_phonetic_properties: bool,
    sheet_data_depth: Option<u64>,
    row_depth: Option<u64>,
    row_number: Option<u32>,
    current_cell: Option<CellBuilder>,
    sheet_cells: u64,
    shared_formulas: SharedFormulaTable,
    array_ranges: ArrayFormulaRanges,
    merge_cells_depth: Option<u64>,
    saw_merge_cells: bool,
    merged_ranges: MergedRangeCollector,
    table_parts_depth: Option<u64>,
    saw_table_parts: bool,
    auto_filter: SheetAutoFilterCollector,
    data_validations: DataValidationCollector,
    hyperlinks: HyperlinkCollector,
    /// The last row a `<row>` or cell named, from which a row without the optional `r` follows.
    last_row: u32,
    /// The row of the open `<row>`: its `r`, else the row after `last_row`.
    implied_row: u32,
    /// The column of the open row's previous cell, from which a cell without `r` follows.
    last_column: u32,
    /// The width of a column without its own, from `sheetFormatPr`.
    standard_column_width: Option<f64>,
}

impl WorksheetParseState {
    /// Starts a row whose `r`, when present, is `row_number`.
    fn begin_row(&mut self, row_number: Option<u32>) {
        self.implied_row = row_number.unwrap_or_else(|| self.last_row.saturating_add(1));
        self.last_row = self.last_row.max(self.implied_row);
        self.last_column = 0;
    }

    /// Returns the row number and the implied address of the next cell of the open row.
    fn cell_position(&self) -> (Option<u32>, Option<CellAddress>) {
        (
            self.row_number,
            CellAddress::from_indices(self.implied_row, self.last_column.saturating_add(1)).ok(),
        )
    }

    fn record_cell(&mut self, address: CellAddress) {
        self.last_column = address.column().get();
        self.last_row = self.last_row.max(address.row().get());
    }
}

#[derive(Clone, Copy)]
pub(super) struct WorksheetResources<'a> {
    pub(super) shared_strings: Option<&'a SharedStrings>,
    pub(super) date_system: DateSystem,
    pub(super) styles: &'a Styles,
    pub(super) cell_metadata: Option<&'a CellMetadata>,
}

pub(super) struct WorksheetOutput<'a> {
    pub(super) sheet: &'a mut SheetBuilder,
    pub(super) total_cells: &'a mut u64,
    pub(super) total_formula_bytes: &'a mut u64,
    pub(super) total_cell_text_bytes: &'a mut u64,
    pub(super) total_merged_ranges: &'a mut u64,
    pub(super) total_tables: &'a mut u64,
    pub(super) presentation: &'a mut DocumentPresentation,
    pub(super) phonetic_budget: &'a mut PhoneticReadBudget,
    pub(super) diagnostics: &'a mut Vec<Diagnostic>,
    pub(super) table_relationship_ids: &'a mut Vec<Box<str>>,
    pub(super) hyperlinks: &'a mut Vec<PendingHyperlink>,
}

struct WorksheetStartContext<'budget, 'state> {
    budget: &'budget XmlBudget,
    state: &'state mut WorksheetParseState,
    total_cells: &'state mut u64,
    total_merged_ranges: &'state mut u64,
    total_tables: &'state mut u64,
    capture: PresentationCapture,
    sheet_id: SheetId,
    presentation: &'state mut DocumentPresentation,
    diagnostics: &'state mut Vec<Diagnostic>,
    table_relationship_ids: &'state mut Vec<Box<str>>,
    font_count: u32,
    styles: &'budget Styles,
    sheet: &'state mut SheetBuilder,
}

pub(super) fn parse(
    bytes: &[u8],
    source: &PartPath,
    limits: ReadLimits,
    resources: WorksheetResources<'_>,
    capture: PresentationCapture,
    output: WorksheetOutput<'_>,
) -> Result<(), XlsxReadError> {
    let WorksheetOutput {
        sheet,
        total_cells,
        total_formula_bytes,
        total_cell_text_bytes,
        total_merged_ranges,
        total_tables,
        presentation,
        phonetic_budget,
        diagnostics,
        table_relationship_ids,
        hyperlinks,
    } = output;
    let sheet_id = sheet.id();
    if capture != PresentationCapture::None
        && let Some((_, number_format)) = source_style(None, resources.styles)
    {
        sheet
            .new_cell_styles_mut()
            .set_default_number_format(number_format);
    }
    let mut xml = reader(bytes, limits);
    let mut buffer = Vec::new();
    let mut budget = XmlBudget::new(limits, source.source_id(), XlsxErrorCode::InvalidWorksheet);
    let mut state = WorksheetParseState::default();

    loop {
        let event = read_event(&mut xml, &mut buffer).map_err(|error| {
            budget
                .error(XlsxErrorCode::InvalidWorksheet)
                .with_cause(error)
        })?;
        match event {
            Event::Start(element) => {
                let depth = budget.start()?;
                let local_name = element.local_name().as_ref().as_bytes().to_vec();
                let attributes = read_attributes(&element, &xml, &budget)?;
                let is_spreadsheet = is_spreadsheet_element(&xml, element.name(), &budget)?;
                if state.data_validations.wants(&local_name) {
                    let namespace =
                        data_validation::namespace(&xml, element.name(), is_spreadsheet, &budget)?;
                    state
                        .data_validations
                        .start(&local_name, namespace, depth, &attributes);
                }
                if is_spreadsheet {
                    state
                        .hyperlinks
                        .start(&local_name, depth, false, &attributes);
                }
                process_start(
                    is_spreadsheet,
                    &local_name,
                    depth,
                    attributes,
                    WorksheetStartContext {
                        budget: &budget,
                        state: &mut state,
                        total_cells: &mut *total_cells,
                        total_merged_ranges: &mut *total_merged_ranges,
                        total_tables: &mut *total_tables,
                        capture,
                        sheet_id,
                        presentation: &mut *presentation,
                        diagnostics: &mut *diagnostics,
                        table_relationship_ids: &mut *table_relationship_ids,
                        font_count: resources.styles.font_count(),
                        styles: resources.styles,
                        sheet: &mut *sheet,
                    },
                )?;
            }
            Event::Empty(element) => {
                let depth = budget.empty()?;
                let local_name = element.local_name().as_ref().as_bytes().to_vec();
                let attributes = read_attributes(&element, &xml, &budget)?;
                let is_spreadsheet = is_spreadsheet_element(&xml, element.name(), &budget)?;
                if state.data_validations.wants(&local_name) {
                    let namespace =
                        data_validation::namespace(&xml, element.name(), is_spreadsheet, &budget)?;
                    state
                        .data_validations
                        .start(&local_name, namespace, depth, &attributes);
                    state.data_validations.end(depth);
                }
                if is_spreadsheet {
                    state
                        .hyperlinks
                        .start(&local_name, depth, true, &attributes);
                }
                if depth == 1 {
                    require_spreadsheet_element(is_spreadsheet, &local_name, WORKSHEET, &budget)?;
                    if state.saw_root {
                        return Err(budget.error(XlsxErrorCode::InvalidWorksheet));
                    }
                    state.saw_root = true;
                } else if is_spreadsheet {
                    if state
                        .sheet_views_depth
                        .is_some_and(|parent| depth == parent + 1)
                        && local_name == SHEET_VIEW
                    {
                        process_sheet_view(
                            &attributes,
                            capture,
                            sheet_id,
                            presentation,
                            &budget,
                            &mut state,
                        )?;
                        state.sheet_view_depth = None;
                        state.default_view_active = false;
                    } else if state.default_view_active
                        && state
                            .sheet_view_depth
                            .is_some_and(|parent| depth == parent + 1)
                        && local_name == PANE
                    {
                        process_pane(
                            &attributes,
                            capture,
                            sheet_id,
                            presentation,
                            &budget,
                            &mut state,
                        )?;
                    } else if state
                        .sheet_properties_depth
                        .is_some_and(|parent| depth == parent + 1)
                        && local_name == TAB_COLOR
                    {
                        process_tab_color(&attributes, capture, sheet_id, presentation);
                    } else if depth == 2 && local_name == PHONETIC_PROPERTIES {
                        process_worksheet_phonetic_properties(
                            &attributes,
                            capture,
                            sheet_id,
                            presentation,
                            resources.styles.font_count(),
                            &budget,
                            &mut state,
                        )?;
                    } else if depth == 2 && local_name == SHEET_FORMAT_PROPERTIES {
                        state.standard_column_width = Some(sheet_standard_width(&attributes));
                    } else if state
                        .columns_depth
                        .is_some_and(|parent| depth == parent + 1)
                        && local_name == COLUMN
                    {
                        process_column_visibility(
                            &attributes,
                            capture,
                            sheet_id,
                            presentation,
                            &budget,
                        )?;
                        process_column_style(&attributes, capture, resources.styles, sheet);
                        process_column_outline(&attributes, capture, sheet_id, presentation);
                        process_column_width(
                            &attributes,
                            state.standard_column_width,
                            capture,
                            sheet_id,
                            presentation,
                        );
                    } else if depth == 2 && local_name == SHEET_DATA {
                        // An empty sheet is serialized by Excel and every mainstream producer
                        // as a self-closing <sheetData/>, which arrives as an Empty event, not
                        // Start; it satisfies the required-sheetData rule all the same.
                        if state.saw_sheet_data {
                            return Err(budget.error(XlsxErrorCode::InvalidWorksheet));
                        }
                        state.saw_sheet_data = true;
                    } else if depth == 2 && local_name == MERGE_CELLS {
                        if state.saw_merge_cells {
                            return Err(budget.error(XlsxErrorCode::InvalidWorksheet));
                        }
                        state.saw_merge_cells = true;
                    } else if state
                        .merge_cells_depth
                        .is_some_and(|parent| depth == parent + 1)
                        && local_name == MERGE_CELL
                    {
                        state.merged_ranges.record(
                            attributes.unqualified("ref"),
                            total_merged_ranges,
                            sheet_id,
                            diagnostics,
                            &budget,
                        )?;
                    } else if depth == 2 && local_name == TABLE_PARTS {
                        if state.saw_table_parts {
                            return Err(budget.error(XlsxErrorCode::InvalidWorksheet));
                        }
                        state.saw_table_parts = true;
                    } else if state
                        .table_parts_depth
                        .is_some_and(|parent| depth == parent + 1)
                        && local_name == TABLE_PART
                    {
                        record_table_part(
                            &attributes,
                            table_relationship_ids,
                            total_tables,
                            sheet_id,
                            diagnostics,
                            &budget,
                        )?;
                    } else if depth == 2 && local_name == AUTO_FILTER {
                        state.auto_filter.start(attributes.unqualified("ref"), None);
                    } else if state.auto_filter.is_child_depth(depth) && local_name == FILTER_COLUMN
                    {
                        state
                            .auto_filter
                            .filter_column(attributes.unqualified("colId"));
                    } else if state.auto_filter.is_condition_depth(depth)
                        && FILTER_CONDITIONS.contains(&local_name.as_slice())
                    {
                        state.auto_filter.filter_condition();
                    } else if state
                        .sheet_data_depth
                        .is_some_and(|parent| depth == parent + 1)
                        && local_name == ROW
                    {
                        state.begin_row(
                            attributes
                                .unqualified("r")
                                .and_then(|value| value.parse::<u32>().ok()),
                        );
                        process_empty_row_visibility(
                            &attributes,
                            capture,
                            state.implied_row,
                            sheet.id(),
                            presentation,
                            &budget,
                        )?;
                        process_row_style(
                            &attributes,
                            state.implied_row,
                            capture,
                            resources.styles,
                            sheet,
                        );
                        process_row_height(
                            &attributes,
                            state.implied_row,
                            capture,
                            sheet_id,
                            presentation,
                        );
                        process_row_hidden(&attributes, state.implied_row, sheet);
                        process_row_outline(
                            &attributes,
                            state.implied_row,
                            capture,
                            sheet_id,
                            presentation,
                        );
                    } else if local_name == CELL
                        && state.row_depth.is_some_and(|row| depth == row + 1)
                    {
                        increment_cell_counts(
                            &mut state.sheet_cells,
                            total_cells,
                            limits,
                            &budget,
                        )?;
                        let builder = CellBuilder::begin(
                            attributes,
                            depth,
                            state.cell_position(),
                            capture,
                            resources.styles.font_count(),
                            &budget,
                        )?;
                        state.record_cell(builder.address());
                        builder.finish(CellFinishContext {
                            resources,
                            shared_formulas: &mut state.shared_formulas,
                            array_ranges: &mut state.array_ranges,
                            total_formula_bytes: &mut *total_formula_bytes,
                            total_cell_text_bytes: &mut *total_cell_text_bytes,
                            sheet: &mut *sheet,
                            presentation: &mut *presentation,
                            phonetic_budget: &mut *phonetic_budget,
                            budget: &budget,
                        })?;
                    } else if let Some(cell) = &mut state.current_cell {
                        cell.process_empty(&local_name, depth, attributes, &budget)?;
                    }
                }
            }
            Event::Text(text) => {
                if let Some(cell) = &mut state.current_cell {
                    cell.append(decode_text(&text), &budget)?;
                } else if state.data_validations.is_capturing() {
                    state.data_validations.append(Some(&decode_text(&text)));
                }
            }
            Event::CData(text) => {
                if let Some(cell) = &mut state.current_cell {
                    cell.append(decode_cdata(&text), &budget)?;
                } else if state.data_validations.is_capturing() {
                    state.data_validations.append(Some(&decode_cdata(&text)));
                }
            }
            Event::GeneralRef(reference) => {
                if let Some(cell) = &mut state.current_cell {
                    cell.append(decode_reference(&reference, &budget)?, &budget)?;
                } else if state.data_validations.is_capturing() {
                    // Validation text was not decoded before it was modeled, so a reference that
                    // does not decode leaves the rule unmodeled instead of failing the read.
                    let text = decode_reference(&reference, &budget).ok();
                    state.data_validations.append(text.as_deref());
                }
            }
            Event::End(element) => {
                let depth = budget.end()?;
                let local_name = element.local_name().as_ref().as_bytes().to_vec();
                state.data_validations.end(depth);
                state.hyperlinks.end(depth);
                if let Some(cell) = &mut state.current_cell {
                    cell.process_end(&local_name, depth, &budget)?;
                }
                if state
                    .current_cell
                    .as_ref()
                    .is_some_and(|cell| cell.depth() == depth && local_name == CELL)
                {
                    let builder = state
                        .current_cell
                        .take()
                        .ok_or_else(|| budget.error(XlsxErrorCode::InvalidWorksheet))?;
                    builder.finish(CellFinishContext {
                        resources,
                        shared_formulas: &mut state.shared_formulas,
                        array_ranges: &mut state.array_ranges,
                        total_formula_bytes: &mut *total_formula_bytes,
                        total_cell_text_bytes: &mut *total_cell_text_bytes,
                        sheet: &mut *sheet,
                        presentation: &mut *presentation,
                        phonetic_budget: &mut *phonetic_budget,
                        budget: &budget,
                    })?;
                } else if state.row_depth == Some(depth) && local_name == ROW {
                    state.row_depth = None;
                    state.row_number = None;
                } else if state.sheet_data_depth == Some(depth) && local_name == SHEET_DATA {
                    state.sheet_data_depth = None;
                } else if state.merge_cells_depth == Some(depth) && local_name == MERGE_CELLS {
                    state.merge_cells_depth = None;
                } else if state.table_parts_depth == Some(depth) && local_name == TABLE_PARTS {
                    state.table_parts_depth = None;
                } else if local_name == AUTO_FILTER {
                    state.auto_filter.end(depth);
                } else if state.sheet_view_depth == Some(depth) && local_name == SHEET_VIEW {
                    state.sheet_view_depth = None;
                    state.default_view_active = false;
                } else if state.sheet_views_depth == Some(depth) && local_name == SHEET_VIEWS {
                    state.sheet_views_depth = None;
                } else if state.sheet_properties_depth == Some(depth)
                    && local_name == SHEET_PROPERTIES
                {
                    state.sheet_properties_depth = None;
                } else if state.columns_depth == Some(depth) && local_name == COLUMNS {
                    state.columns_depth = None;
                }
            }
            Event::DocType(_) => {
                return Err(budget.error(XlsxErrorCode::ForbiddenXmlConstruct));
            }
            Event::Eof => break,
            _ => {}
        }
        buffer.clear();
    }

    budget.finish(state.saw_root)?;
    if !state.saw_sheet_data
        || state.current_cell.is_some()
        || state.row_depth.is_some()
        || state.sheet_data_depth.is_some()
        || state.merge_cells_depth.is_some()
        || state.table_parts_depth.is_some()
        || state.sheet_view_depth.is_some()
        || state.sheet_views_depth.is_some()
        || state.columns_depth.is_some()
    {
        return Err(budget.error(XlsxErrorCode::InvalidWorksheet));
    }
    sheet.set_merged_ranges(state.merged_ranges.finish(sheet_id, diagnostics, &budget)?);
    sheet.set_auto_filter(state.auto_filter.finish());
    let (validations, unmodeled_validations) = state.data_validations.finish();
    sheet.set_data_validations(validations);
    sheet.set_unmodeled_validations(unmodeled_validations);
    *hyperlinks = state.hyperlinks.finish();
    Ok(())
}

fn process_start(
    is_spreadsheet: bool,
    local_name: &[u8],
    depth: u64,
    attributes: XmlAttributes,
    context: WorksheetStartContext<'_, '_>,
) -> Result<(), XlsxReadError> {
    let WorksheetStartContext {
        budget,
        state,
        total_cells,
        total_merged_ranges,
        total_tables,
        capture,
        sheet_id,
        presentation,
        diagnostics,
        table_relationship_ids,
        font_count,
        styles,
        sheet,
    } = context;
    if depth == 1 {
        require_spreadsheet_element(is_spreadsheet, local_name, WORKSHEET, budget)?;
        if state.saw_root {
            return Err(budget.error(XlsxErrorCode::InvalidWorksheet));
        }
        state.saw_root = true;
        return Ok(());
    }
    if !is_spreadsheet {
        return Ok(());
    }
    if depth == 2 && local_name == COLUMNS {
        if state.columns_depth.replace(depth).is_some() {
            return Err(budget.error(XlsxErrorCode::InvalidWorksheet));
        }
    } else if state
        .columns_depth
        .is_some_and(|parent| depth == parent + 1)
        && local_name == COLUMN
    {
        process_column_visibility(&attributes, capture, sheet_id, presentation, budget)?;
        process_column_style(&attributes, capture, styles, sheet);
        process_column_outline(&attributes, capture, sheet_id, presentation);
        process_column_width(
            &attributes,
            state.standard_column_width,
            capture,
            sheet_id,
            presentation,
        );
    } else if depth == 2 && local_name == SHEET_FORMAT_PROPERTIES {
        state.standard_column_width = Some(sheet_standard_width(&attributes));
    } else if depth == 2 && local_name == PHONETIC_PROPERTIES {
        process_worksheet_phonetic_properties(
            &attributes,
            capture,
            sheet_id,
            presentation,
            font_count,
            budget,
            state,
        )?;
    } else if depth == 2 && local_name == SHEET_PROPERTIES {
        state.sheet_properties_depth = Some(depth);
    } else if state
        .sheet_properties_depth
        .is_some_and(|parent| depth == parent + 1)
        && local_name == TAB_COLOR
    {
        process_tab_color(&attributes, capture, sheet_id, presentation);
    } else if depth == 2 && local_name == SHEET_VIEWS {
        if state.sheet_views_depth.replace(depth).is_some() {
            return Err(budget.error(XlsxErrorCode::InvalidFrozenPane));
        }
    } else if state
        .sheet_views_depth
        .is_some_and(|parent| depth == parent + 1)
        && local_name == SHEET_VIEW
    {
        if state.sheet_view_depth.replace(depth).is_some() {
            return Err(budget.error(XlsxErrorCode::InvalidFrozenPane));
        }
        process_sheet_view(&attributes, capture, sheet_id, presentation, budget, state)?;
    } else if state.default_view_active
        && state
            .sheet_view_depth
            .is_some_and(|parent| depth == parent + 1)
        && local_name == PANE
    {
        process_pane(&attributes, capture, sheet_id, presentation, budget, state)?;
    } else if depth == 2 && local_name == SHEET_DATA {
        if state.saw_sheet_data || state.sheet_data_depth.replace(depth).is_some() {
            return Err(budget.error(XlsxErrorCode::InvalidWorksheet));
        }
        state.saw_sheet_data = true;
    } else if depth == 2 && local_name == MERGE_CELLS {
        if state.saw_merge_cells || state.merge_cells_depth.replace(depth).is_some() {
            return Err(budget.error(XlsxErrorCode::InvalidWorksheet));
        }
        state.saw_merge_cells = true;
    } else if state
        .merge_cells_depth
        .is_some_and(|parent| depth == parent + 1)
        && local_name == MERGE_CELL
    {
        state.merged_ranges.record(
            attributes.unqualified("ref"),
            total_merged_ranges,
            sheet_id,
            diagnostics,
            budget,
        )?;
    } else if depth == 2 && local_name == TABLE_PARTS {
        if state.saw_table_parts || state.table_parts_depth.replace(depth).is_some() {
            return Err(budget.error(XlsxErrorCode::InvalidWorksheet));
        }
        state.saw_table_parts = true;
    } else if state
        .table_parts_depth
        .is_some_and(|parent| depth == parent + 1)
        && local_name == TABLE_PART
    {
        record_table_part(
            &attributes,
            table_relationship_ids,
            total_tables,
            sheet_id,
            diagnostics,
            budget,
        )?;
    } else if depth == 2 && local_name == AUTO_FILTER {
        state
            .auto_filter
            .start(attributes.unqualified("ref"), Some(depth));
    } else if state.auto_filter.is_child_depth(depth) && local_name == FILTER_COLUMN {
        state
            .auto_filter
            .filter_column(attributes.unqualified("colId"));
    } else if state.auto_filter.is_condition_depth(depth) && FILTER_CONDITIONS.contains(&local_name)
    {
        state.auto_filter.filter_condition();
    } else if state
        .sheet_data_depth
        .is_some_and(|sheet_data| depth == sheet_data + 1)
        && local_name == ROW
    {
        if state.row_depth.replace(depth).is_some() {
            return Err(budget.error(XlsxErrorCode::InvalidWorksheet));
        }
        state.row_number = attributes
            .unqualified("r")
            .map(|value| {
                value.parse::<u32>().map_err(|error| {
                    budget
                        .error(XlsxErrorCode::InvalidWorksheet)
                        .with_cause(error)
                })
            })
            .transpose()?;
        if state
            .row_number
            .is_some_and(|row| !(1..=EXCEL_MAX_ROWS).contains(&row))
        {
            return Err(budget.error(XlsxErrorCode::InvalidWorksheet));
        }
        state.begin_row(state.row_number);
        if capture == PresentationCapture::Document
            && let Some(value) = attributes.unqualified("ph")
        {
            let row = state.row_number.unwrap_or(state.implied_row);
            presentation.source_row_phonetic_visibility(
                sheet_id,
                Row::new(row).map_err(|error| {
                    budget
                        .error(XlsxErrorCode::InvalidPhoneticMetadata)
                        .with_cause(error)
                })?,
                parse_bool(value, budget)?,
            );
        }
        process_row_style(&attributes, state.implied_row, capture, styles, sheet);
        process_row_hidden(&attributes, state.implied_row, sheet);
        process_row_outline(
            &attributes,
            state.implied_row,
            capture,
            sheet_id,
            presentation,
        );
        process_row_height(
            &attributes,
            state.implied_row,
            capture,
            sheet_id,
            presentation,
        );
    } else if state.row_depth.is_some_and(|row| depth == row + 1) && local_name == CELL {
        increment_cell_counts(&mut state.sheet_cells, total_cells, budget.limits(), budget)?;
        if state.current_cell.is_some() {
            return Err(budget.error(XlsxErrorCode::InvalidWorksheet));
        }
        let builder = CellBuilder::begin(
            attributes,
            depth,
            state.cell_position(),
            capture,
            font_count,
            budget,
        )?;
        state.record_cell(builder.address());
        state.current_cell = Some(builder);
    } else if let Some(cell) = &mut state.current_cell {
        cell.process_start(local_name, depth, attributes, budget)?;
    }
    Ok(())
}

/// Reads a `<sheetView>`. A view a document open cannot model is preserved with a diagnostic
/// instead of failing the open, as a snapshot read already ignores it.
fn process_sheet_view(
    attributes: &XmlAttributes,
    capture: PresentationCapture,
    sheet_id: SheetId,
    presentation: &mut DocumentPresentation,
    budget: &XmlBudget,
    state: &mut WorksheetParseState,
) -> Result<(), XlsxReadError> {
    match model_sheet_view(attributes, capture, sheet_id, presentation, budget, state) {
        Err(error) if error.code() == XlsxErrorCode::InvalidFrozenPane => {
            state.default_view_active = false;
            push_invalid_pane_diagnostic(presentation, sheet_id, budget)
        }
        result => result,
    }
}

/// Reads the default view's `<pane>`. A pane a document open cannot model is preserved with a
/// diagnostic instead of failing the open, as a snapshot read already ignores it.
fn process_pane(
    attributes: &XmlAttributes,
    capture: PresentationCapture,
    sheet_id: SheetId,
    presentation: &mut DocumentPresentation,
    budget: &XmlBudget,
    state: &mut WorksheetParseState,
) -> Result<(), XlsxReadError> {
    match model_pane(attributes, capture, sheet_id, presentation, budget, state) {
        Err(error) if error.code() == XlsxErrorCode::InvalidFrozenPane => {
            push_invalid_pane_diagnostic(presentation, sheet_id, budget)
        }
        result => result,
    }
}

fn push_invalid_pane_diagnostic(
    presentation: &mut DocumentPresentation,
    sheet_id: SheetId,
    budget: &XmlBudget,
) -> Result<(), XlsxReadError> {
    push_presentation_diagnostic(
        presentation,
        sheet_id,
        budget,
        super::super::error::compatibility::INVALID_PANE_CODE,
        super::super::error::compatibility::INVALID_PANE_MESSAGE,
    )
}

fn model_sheet_view(
    attributes: &XmlAttributes,
    capture: PresentationCapture,
    sheet_id: SheetId,
    presentation: &mut DocumentPresentation,
    budget: &XmlBudget,
    state: &mut WorksheetParseState,
) -> Result<(), XlsxReadError> {
    if capture == PresentationCapture::None {
        state.default_view_active = false;
        return Ok(());
    }
    let view_id = attributes
        .unqualified("workbookViewId")
        .ok_or_else(|| budget.error(XlsxErrorCode::InvalidFrozenPane))?
        .parse::<u32>()
        .map_err(|error| {
            budget
                .error(XlsxErrorCode::InvalidFrozenPane)
                .with_cause(error)
        })?;
    state.default_view_active = view_id == 0;
    if !state.default_view_active {
        return Ok(());
    }
    if std::mem::replace(&mut state.saw_default_view, true) {
        return Err(budget.error(XlsxErrorCode::InvalidFrozenPane));
    }
    let right_to_left = optional_bool(attributes.unqualified("rightToLeft"), budget)?;
    presentation.source_right_to_left(sheet_id, right_to_left.unwrap_or(false));
    Ok(())
}

fn process_worksheet_phonetic_properties(
    attributes: &XmlAttributes,
    capture: PresentationCapture,
    sheet_id: SheetId,
    presentation: &mut DocumentPresentation,
    font_count: u32,
    budget: &XmlBudget,
    state: &mut WorksheetParseState,
) -> Result<(), XlsxReadError> {
    if capture == PresentationCapture::None {
        return Ok(());
    }
    if std::mem::replace(&mut state.saw_worksheet_phonetic_properties, true) {
        return Err(budget.error(XlsxErrorCode::InvalidPhoneticMetadata));
    }
    presentation.source_worksheet_phonetic_properties(
        sheet_id,
        parse_properties(attributes, font_count, budget)?,
    );
    Ok(())
}

fn process_column_visibility(
    attributes: &XmlAttributes,
    capture: PresentationCapture,
    sheet_id: SheetId,
    presentation: &mut DocumentPresentation,
    budget: &XmlBudget,
) -> Result<(), XlsxReadError> {
    if capture == PresentationCapture::None {
        return Ok(());
    }
    let Some(value) = attributes.unqualified("phonetic") else {
        return Ok(());
    };
    let first = required_column(attributes.unqualified("min"), budget)?;
    let last = required_column(attributes.unqualified("max"), budget)?;
    let visibility = ColumnPhoneticVisibility::new(first, last, parse_bool(value, budget)?)
        .map_err(|error| {
            budget
                .error(XlsxErrorCode::InvalidPhoneticMetadata)
                .with_cause(error)
        })?;
    presentation.source_column_phonetic_visibility(sheet_id, visibility);
    Ok(())
}

/// Records the `ph` of a row without cells; a row without the optional `r` is `implied_row`.
fn process_empty_row_visibility(
    attributes: &XmlAttributes,
    capture: PresentationCapture,
    implied_row: u32,
    sheet_id: SheetId,
    presentation: &mut DocumentPresentation,
    budget: &XmlBudget,
) -> Result<(), XlsxReadError> {
    if capture == PresentationCapture::None {
        return Ok(());
    }
    let Some(value) = attributes.unqualified("ph") else {
        return Ok(());
    };
    let row = match attributes.unqualified("r") {
        Some(row) => row.parse::<u32>().map_err(|error| {
            budget
                .error(XlsxErrorCode::InvalidPhoneticMetadata)
                .with_cause(error)
        })?,
        None => implied_row,
    };
    presentation.source_row_phonetic_visibility(
        sheet_id,
        Row::new(row).map_err(|error| {
            budget
                .error(XlsxErrorCode::InvalidPhoneticMetadata)
                .with_cause(error)
        })?,
        parse_bool(value, budget)?,
    );
    Ok(())
}

/// Records a row that declares `hidden`; a row without the optional `r` is `implied_row`, the row
/// after the previous one. A row whose `r` or `hidden` does not resolve records nothing instead of
/// failing the read, as row styles do.
fn process_row_hidden(attributes: &XmlAttributes, implied_row: u32, sheet: &mut SheetBuilder) {
    if !matches!(attributes.unqualified("hidden"), Some("1" | "true")) {
        return;
    }
    if let Some(row) = declared_row(attributes, implied_row) {
        sheet.push_hidden_row(row);
    }
}

/// Returns a row's `r`, or `implied_row` when the optional `r` is absent; `None` when `r` does not
/// resolve.
fn declared_row(attributes: &XmlAttributes, implied_row: u32) -> Option<Row> {
    match attributes.unqualified("r") {
        Some(value) => value.parse::<u32>().ok(),
        None => Some(implied_row),
    }
    .and_then(|row| Row::new(row).ok())
}

/// Records the style of a row that declares `customFormat`, which a cell written into the row
/// receives ahead of its column's style; a row without the optional `r` is `implied_row`.
///
/// Row styles were ignored before new cells inherited them, so a row whose `r`, `customFormat`,
/// or `s` does not resolve records nothing instead of failing the read.
fn process_row_style(
    attributes: &XmlAttributes,
    implied_row: u32,
    capture: PresentationCapture,
    styles: &Styles,
    sheet: &mut SheetBuilder,
) {
    if capture == PresentationCapture::None
        || !matches!(attributes.unqualified("customFormat"), Some("1" | "true"))
    {
        return;
    }
    let row = declared_row(attributes, implied_row);
    if let (Some(row), Some((index, number_format))) =
        (row, source_style(attributes.unqualified("s"), styles))
    {
        sheet
            .new_cell_styles_mut()
            .insert_row(row, index, number_format);
    }
}

/// Records the style of a column span, which a cell written into the span receives when its row
/// declares no `customFormat`.
///
/// Column styles were ignored before new cells inherited them, so a span whose `min`, `max`, or
/// `style` does not resolve records nothing instead of failing the read.
fn process_column_style(
    attributes: &XmlAttributes,
    capture: PresentationCapture,
    styles: &Styles,
    sheet: &mut SheetBuilder,
) {
    if capture == PresentationCapture::None {
        return;
    }
    let Some(value) = attributes.unqualified("style") else {
        return;
    };
    let column = |name| {
        attributes
            .unqualified(name)
            .and_then(|value| value.parse::<u32>().ok())
            .and_then(|column| Column::new(column).ok())
    };
    if let (Some(first), Some(last), Some((index, number_format))) = (
        column("min"),
        column("max"),
        source_style(Some(value), styles),
    ) {
        sheet
            .new_cell_styles_mut()
            .push_columns(first, last, index, number_format);
    }
}

/// Records the `width` of a column span for the format read model. A span without
/// `customWidth` at the standard width, as Excel writes a column kept only for its style, has no
/// width of its own.
///
/// Column widths were not read before they were modeled, so a span whose `min`, `max`, or `width`
/// does not resolve records nothing instead of failing the read.
fn process_column_width(
    attributes: &XmlAttributes,
    sheet_standard: Option<f64>,
    capture: PresentationCapture,
    sheet_id: SheetId,
    presentation: &mut DocumentPresentation,
) {
    if capture == PresentationCapture::None {
        return;
    }
    let column = |name| {
        attributes
            .unqualified(name)
            .and_then(|value| value.parse::<u32>().ok())
            .and_then(|column| Column::new(column).ok())
    };
    let width = attributes
        .unqualified("width")
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|width| (0.0..=255.0).contains(width));
    let custom = matches!(attributes.unqualified("customWidth"), Some("1" | "true"));
    let standard = sheet_standard.unwrap_or_else(|| standard_column_width(None, None));
    if !custom && width == Some(standard) {
        return;
    }
    if let (Some(first), Some(last), Some(width)) = (column("min"), column("max"), width)
        && first <= last
    {
        presentation.source_column_width(sheet_id, first, last, width);
    }
}

/// Reads the `outlineLevel` and `collapsed` of a row or column, as a level out of range or a value
/// that does not parse reads as none, as Excel reads it.
fn outline(attributes: &XmlAttributes) -> Outline {
    let level = attributes
        .unqualified("outlineLevel")
        .and_then(|value| value.parse::<u8>().ok())
        .unwrap_or(0);
    let collapsed = matches!(attributes.unqualified("collapsed"), Some("1" | "true"));
    Outline::new(level, collapsed).unwrap_or_default()
}

/// Records whether a column span is hidden and its outline state.
///
/// Hidden columns and outlines were not read before they were modeled, so a span whose `min` or
/// `max` does not resolve records nothing instead of failing the read.
fn process_column_outline(
    attributes: &XmlAttributes,
    capture: PresentationCapture,
    sheet_id: SheetId,
    presentation: &mut DocumentPresentation,
) {
    if capture == PresentationCapture::None {
        return;
    }
    let hidden = matches!(attributes.unqualified("hidden"), Some("1" | "true"));
    let outline = outline(attributes);
    if !hidden && outline == Outline::default() {
        return;
    }
    let column = |name| {
        attributes
            .unqualified(name)
            .and_then(|value| value.parse::<u32>().ok())
            .and_then(|column| Column::new(column).ok())
    };
    if let (Some(first), Some(last)) = (column("min"), column("max"))
        && first <= last
    {
        presentation.source_column_outline(sheet_id, (first, last), hidden, outline);
    }
}

/// Records the outline state of a row; a row without the optional `r` is `implied_row`, and one
/// whose `r` does not resolve records nothing.
fn process_row_outline(
    attributes: &XmlAttributes,
    implied_row: u32,
    capture: PresentationCapture,
    sheet_id: SheetId,
    presentation: &mut DocumentPresentation,
) {
    if capture == PresentationCapture::None {
        return;
    }
    if let Some(row) = declared_row(attributes, implied_row) {
        presentation.source_row_outline(sheet_id, row, outline(attributes));
    }
}

/// Returns the standard column width a `sheetFormatPr` declares.
fn sheet_standard_width(attributes: &XmlAttributes) -> f64 {
    standard_column_width(
        attributes
            .unqualified("defaultColWidth")
            .and_then(|value| value.parse().ok()),
        attributes
            .unqualified("baseColWidth")
            .and_then(|value| value.parse().ok()),
    )
}

/// Records the `ht` of a row for the format read model; a row without the optional `r` is
/// `implied_row`.
///
/// Row heights were not read before they were modeled, so a row whose `r` or `ht` does not resolve
/// records nothing instead of failing the read.
fn process_row_height(
    attributes: &XmlAttributes,
    implied_row: u32,
    capture: PresentationCapture,
    sheet_id: SheetId,
    presentation: &mut DocumentPresentation,
) {
    if capture == PresentationCapture::None {
        return;
    }
    let row = declared_row(attributes, implied_row);
    let height = attributes
        .unqualified("ht")
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|height| (0.0..=409.0).contains(height));
    if let (Some(row), Some(height)) = (row, height) {
        presentation.source_row_height(sheet_id, row, height);
    }
}

/// Resolves a row `s` or column `style` index, 0 when absent, to its `cellXfs` number format, or
/// to nothing when the index does not parse or names no entry.
fn source_style<'styles>(
    value: Option<&str>,
    styles: &'styles Styles,
) -> Option<(usize, &'styles NumberFormat)> {
    let index = match value {
        Some(value) => value.parse::<usize>().ok()?,
        None => 0,
    };
    styles
        .format(index)
        .map(|number_format| (index, number_format.as_ref()))
}

fn model_pane(
    attributes: &XmlAttributes,
    capture: PresentationCapture,
    sheet_id: SheetId,
    presentation: &mut DocumentPresentation,
    budget: &XmlBudget,
    state: &mut WorksheetParseState,
) -> Result<(), XlsxReadError> {
    if capture == PresentationCapture::None {
        return Ok(());
    }
    if std::mem::replace(&mut state.saw_default_pane, true) {
        return Err(budget.error(XlsxErrorCode::InvalidFrozenPane));
    }
    if attributes.unqualified("state").unwrap_or("split") != "frozen" {
        push_presentation_diagnostic(
            presentation,
            sheet_id,
            budget,
            super::super::error::compatibility::PRESERVED_PANE_CODE,
            super::super::error::compatibility::PRESERVED_PANE_MESSAGE,
        )?;
        return Ok(());
    }
    let columns = frozen_count(attributes.unqualified("xSplit"), budget)?;
    let rows = frozen_count(attributes.unqualified("ySplit"), budget)?;
    if rows == 0 && columns == 0 {
        return Err(budget.error(XlsxErrorCode::InvalidFrozenPane));
    }
    let pane = FrozenPane::new(rows, columns).map_err(|error| {
        budget
            .error(XlsxErrorCode::InvalidFrozenPane)
            .with_cause(error)
    })?;
    if let Some(top_left) = attributes.unqualified("topLeftCell") {
        let top_left = CellAddress::from_a1(top_left).map_err(|error| {
            budget
                .error(XlsxErrorCode::InvalidFrozenPane)
                .with_cause(error)
        })?;
        if top_left.row().get() <= rows || top_left.column().get() <= columns {
            return Err(budget
                .error(XlsxErrorCode::InvalidFrozenPane)
                .with_detail(top_left.to_string()));
        }
    }
    let expected_active = match (rows > 0, columns > 0) {
        (true, true) => "bottomRight",
        (true, false) => "bottomLeft",
        (false, true) => "topRight",
        (false, false) => unreachable!("zero pane rejected"),
    };
    if attributes
        .unqualified("activePane")
        .is_some_and(|value| value != expected_active)
    {
        return Err(budget.error(XlsxErrorCode::InvalidFrozenPane));
    }
    presentation.source_frozen_pane(sheet_id, pane);
    Ok(())
}

fn record_table_part(
    attributes: &XmlAttributes,
    table_relationship_ids: &mut Vec<Box<str>>,
    total_tables: &mut u64,
    sheet_id: SheetId,
    diagnostics: &mut Vec<Diagnostic>,
    budget: &XmlBudget,
) -> Result<(), XlsxReadError> {
    *total_tables = total_tables.saturating_add(1);
    if *total_tables > budget.limits().max_tables() {
        return Err(budget
            .error(XlsxErrorCode::TooManyTables)
            .with_observed(*total_tables));
    }
    let relationship_id = attributes
        .namespaced(DOCUMENT_RELATIONSHIPS_TRANSITIONAL, "id")
        .or_else(|| attributes.namespaced(DOCUMENT_RELATIONSHIPS_STRICT, "id"));
    let Some(relationship_id) = relationship_id else {
        return super::table::push_invalid_diagnostic(
            diagnostics,
            compatibility::TABLE_MISSING_RELATIONSHIP_ID,
            sheet_id,
            budget,
        );
    };
    table_relationship_ids.push(Box::from(relationship_id));
    Ok(())
}

fn required_column(value: Option<&str>, budget: &XmlBudget) -> Result<Column, XlsxReadError> {
    let value = value
        .ok_or_else(|| budget.error(XlsxErrorCode::InvalidPhoneticMetadata))?
        .parse::<u32>()
        .map_err(|error| {
            budget
                .error(XlsxErrorCode::InvalidPhoneticMetadata)
                .with_cause(error)
        })?;
    if value == 0 || value > EXCEL_MAX_COLUMNS {
        return Err(budget
            .error(XlsxErrorCode::InvalidPhoneticMetadata)
            .with_detail(value.to_string()));
    }
    Column::new(value).map_err(|error| {
        budget
            .error(XlsxErrorCode::InvalidPhoneticMetadata)
            .with_cause(error)
    })
}

fn push_presentation_diagnostic(
    presentation: &mut DocumentPresentation,
    sheet_id: SheetId,
    budget: &XmlBudget,
    code: &'static str,
    message: &'static str,
) -> Result<(), XlsxReadError> {
    let code = DiagnosticCode::new(code).map_err(|error| {
        budget
            .error(XlsxErrorCode::InvalidWorksheet)
            .with_cause(error)
    })?;
    let diagnostic = Diagnostic::new(
        code,
        DiagnosticSeverity::Warning,
        message,
        Some(SourceLocation::sheet(budget.source_id().clone(), sheet_id)),
    )
    .map_err(|error| {
        budget
            .error(XlsxErrorCode::InvalidWorksheet)
            .with_cause(error)
    })?;
    presentation.push_diagnostic(diagnostic);
    Ok(())
}

fn frozen_count(value: Option<&str>, budget: &XmlBudget) -> Result<u32, XlsxReadError> {
    let Some(value) = value else {
        return Ok(0);
    };
    let number = value.parse::<f64>().map_err(|error| {
        budget
            .error(XlsxErrorCode::InvalidFrozenPane)
            .with_cause(error)
    })?;
    // An explicit 0 is the schema default: LibreOffice writes xSplit="0" for a row-only freeze.
    if !number.is_finite() || number < 0.0 || number.fract() != 0.0 || number > u32::MAX as f64 {
        return Err(budget
            .error(XlsxErrorCode::InvalidFrozenPane)
            .with_detail(value.to_owned()));
    }
    Ok(number as u32)
}

fn optional_bool(value: Option<&str>, budget: &XmlBudget) -> Result<Option<bool>, XlsxReadError> {
    value
        .map(|value| match value {
            "0" | "false" => Ok(false),
            "1" | "true" => Ok(true),
            _ => Err(budget
                .error(XlsxErrorCode::InvalidFrozenPane)
                .with_detail(value.to_owned())),
        })
        .transpose()
}

fn increment_cell_counts(
    sheet_cells: &mut u64,
    total_cells: &mut u64,
    limits: ReadLimits,
    budget: &XmlBudget,
) -> Result<(), XlsxReadError> {
    *sheet_cells = sheet_cells.saturating_add(1);
    if *sheet_cells > limits.max_cells_per_sheet() {
        return Err(budget
            .error(XlsxErrorCode::TooManyCellsInSheet)
            .with_observed(*sheet_cells));
    }
    *total_cells = total_cells.saturating_add(1);
    if *total_cells > limits.max_total_cells() {
        return Err(budget
            .error(XlsxErrorCode::TooManyCells)
            .with_observed(*total_cells));
    }
    Ok(())
}

/// Reads a worksheet's tab color into a document's presentation state.
fn process_tab_color(
    attributes: &XmlAttributes,
    capture: PresentationCapture,
    sheet_id: SheetId,
    presentation: &mut DocumentPresentation,
) {
    if capture == PresentationCapture::Document
        && let Some(color) = super::style_formats::color(attributes)
    {
        presentation.source_tab_color(sheet_id, color);
    }
}
