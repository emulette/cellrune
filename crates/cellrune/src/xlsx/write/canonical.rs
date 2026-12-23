use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Write};

use zip::CompressionMethod;
use zip::write::{SimpleFileOptions, ZipWriter};

use super::format_xml;
use super::materialization::{MaterializationAction, MaterializationPlan};
use super::serialization::{
    escape_attribute, escape_xstring, escape_xstring_attribute, serialize_cell,
    serialize_materialized_follower, validate_phonetic_limits,
};
use super::workbook_patch::HostRecalculation;
use super::{
    RecalculatedWorkbook, RecalculationWriteOptions, WriteLimits, WriteProvenance, WriteReport,
    XlsxWriteError, XlsxWriteErrorCode,
};
use crate::presentation::canonical_default_format;
use crate::{
    Border, CalculationSnapshot, CellAddress, CellContent, CellFormat, DateSystem,
    DefinedNameScope, Fill, Font, FormulaMetadata, MaterializedResultOrigin, NumberFormat,
    PatternFill, Row, Sheet, SheetId, SheetVisibility, WorkbookDraft, WorkbookSnapshot,
    XlsxDocumentKind,
};

const CONTENT_TYPES_PART: &str = "[Content_Types].xml";
const ROOT_RELS_PART: &str = "_rels/.rels";
const WORKBOOK_PART: &str = "xl/workbook.xml";
const WORKBOOK_RELS_PART: &str = "xl/_rels/workbook.xml.rels";
const STYLES_PART: &str = "xl/styles.xml";
const METADATA_PART: &str = "xl/metadata.xml";
const DETAIL_CALCULATION_REVISION: &str = "calculation does not belong to the current draft";
const DETAIL_FILTER_COLUMNS: &str =
    "canonical sheet auto-filter serialization cannot write filter column criteria";
const DETAIL_STYLE_CONFLICT: &str =
    "one custom number-format ID is associated with multiple format codes";
const DETAIL_OUTPUT_BYTES: &str = "max_output_archive_bytes";
const DETAIL_ENTRY_BYTES: &str = "max_entry_uncompressed_bytes";
const DETAIL_TOTAL_BYTES: &str = "max_total_uncompressed_bytes";
const DETAIL_ENTRY_COUNT: &str = "max_entries";
const DETAIL_VERIFICATION_BYTES: &str = "max_verification_read_bytes";
const DETAIL_OUTPUT_VERIFICATION: &str =
    "reopened canonical workbook does not match the draft semantic model";

pub(crate) fn write_canonical_draft(
    draft: &WorkbookDraft,
    calculation: &CalculationSnapshot,
    options: RecalculationWriteOptions,
) -> Result<RecalculatedWorkbook, XlsxWriteError> {
    if !calculation.matches_workbook(draft.workbook()) {
        return Err(
            XlsxWriteError::new(XlsxWriteErrorCode::StaleSemanticRevision)
                .with_detail(DETAIL_CALCULATION_REVISION),
        );
    }
    let limits = options.write_options().limits();
    validate_phonetic_limits(draft.presentation(), limits)?;
    let materialization = MaterializationPlan::new(calculation, options.policy(), limits)?;
    let styles = StyleRegistry::for_draft(draft)?;
    let request_host_recalculation =
        !materialization.is_complete() || !draft.workbook().diagnostics().is_empty();

    let mut parts = BTreeMap::<String, Vec<u8>>::new();
    parts.insert(
        CONTENT_TYPES_PART.to_owned(),
        content_types_xml(draft.workbook())?.into_bytes(),
    );
    parts.insert(
        ROOT_RELS_PART.to_owned(),
        root_relationships_xml().into_bytes(),
    );
    parts.insert(
        WORKBOOK_PART.to_owned(),
        workbook_xml(
            draft.workbook(),
            draft.presentation(),
            request_host_recalculation,
        )?
        .into_bytes(),
    );
    parts.insert(
        WORKBOOK_RELS_PART.to_owned(),
        workbook_relationships_xml(draft.workbook()).into_bytes(),
    );
    parts.insert(STYLES_PART.to_owned(), styles.to_xml()?.into_bytes());
    if workbook_has_dynamic_arrays(draft.workbook()) {
        parts.insert(
            METADATA_PART.to_owned(),
            dynamic_metadata_xml().into_bytes(),
        );
    }
    for (index, sheet) in draft.workbook().sheets().iter().enumerate() {
        let sheet_materialization = materialization
            .cells()
            .iter()
            .filter(|(id, _)| id.sheet_id() == sheet.id())
            .map(|(id, planned)| (id.address(), planned))
            .collect::<BTreeMap<_, _>>();
        let presentation = draft.presentation();
        let mut style_indexes = sheet
            .cells()
            .map(|cell| {
                let format = presentation.edited_cell_format(sheet.id(), cell.address());
                (cell.address(), styles.index(cell.number_format(), format))
            })
            .collect::<BTreeMap<_, _>>();
        for address in blank_styled_positions(sheet, presentation) {
            style_indexes.entry(address).or_insert_with(|| {
                styles.index(
                    &sheet.new_cell_number_format(address),
                    presentation.edited_cell_format(sheet.id(), address),
                )
            });
        }
        parts.insert(
            worksheet_part_name(index),
            generated_worksheet_xml(
                sheet,
                &style_indexes,
                &sheet_materialization,
                draft.presentation(),
            )?
            .into_bytes(),
        );
        if let Some(relationships) = super::table::worksheet_relationships_xml(sheet, index)? {
            parts.insert(
                super::table::worksheet_relationships_part_name(index),
                relationships.into_bytes(),
            );
        }
        let notes = super::note_parts::notes(sheet);
        if !notes.is_empty() {
            parts.insert(
                format!("xl/comments{}.xml", index + 1),
                super::note_parts::comments_xml(&notes)?.into_bytes(),
            );
            parts.insert(
                format!("xl/drawings/vmlDrawing{}.vml", index + 1),
                super::note_parts::vml_xml(&notes, index as u32 + 1).into_bytes(),
            );
        }
        for table in sheet.tables() {
            parts.insert(
                super::table::table_part_name(table),
                super::table::table_xml(table)?.into_bytes(),
            );
        }
    }
    validate_generated_parts(&parts, limits)?;
    let bytes = write_archive(&parts, limits)?;
    verify_draft_output(
        &ExpectedDraftOutput {
            workbook: draft.workbook(),
            source: None,
            presentation: draft.presentation(),
            materialization: &materialization,
            kind: crate::XlsxDocumentKind::Xlsx,
            host_recalculation: HostRecalculation::requested(request_host_recalculation),
            unchanged_sheets: &BTreeMap::new(),
        },
        &bytes,
        new_workbook_verification_limits(limits)?,
        limits,
    )?;

    let changed_parts = parts
        .keys()
        .map(|name| crate::SourceId::new(name.clone()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| {
            XlsxWriteError::new(XlsxWriteErrorCode::InvalidPackagePlan).with_cause(error)
        })?;
    let report = WriteReport::new(
        options.policy(),
        materialization.materialized_count(),
        materialization.invalidated_cells().to_vec(),
        super::report::VerifiedOutputReceipt::new(changed_parts, Vec::new(), Vec::new(), &bytes),
        WriteProvenance::new(
            None,
            draft.semantic_revision(),
            draft.presentation_revision(),
            calculation.provenance().provider().clone(),
            calculation.options(),
        ),
    );
    Ok(RecalculatedWorkbook::new(
        bytes,
        report,
        XlsxDocumentKind::Xlsx,
    ))
}

/// One generated `cellXfs` entry: a number format and the format the cell displays with.
#[derive(Debug, Clone, PartialEq)]
struct StyleKey {
    number_format: NumberFormat,
    format: CellFormat,
}

pub(super) struct StyleRegistry {
    xfs: Vec<StyleKey>,
    custom_formats: BTreeMap<u32, Box<str>>,
    fonts: Vec<Font>,
    fills: Vec<PatternFill>,
    borders: Vec<Border>,
}

impl StyleRegistry {
    /// Registers every cell's number format with the format the draft displays it with, and the
    /// formats of empty positions that carry an edited format or a number format of their own.
    fn for_draft(draft: &WorkbookDraft) -> Result<Self, XlsxWriteError> {
        let mut keys = Vec::new();
        let presentation = draft.presentation();
        for sheet in draft.workbook().sheets() {
            for cell in sheet.cells() {
                keys.push((
                    cell.number_format().clone(),
                    presentation
                        .edited_cell_format(sheet.id(), cell.address())
                        .cloned(),
                ));
            }
            for address in blank_styled_positions(sheet, presentation) {
                keys.push((
                    sheet.new_cell_number_format(address),
                    presentation
                        .edited_cell_format(sheet.id(), address)
                        .cloned(),
                ));
            }
        }
        Self::for_formats(
            keys.iter()
                .map(|(number_format, format)| (number_format, format.as_ref())),
        )
    }

    /// Registers number formats, each with the format it displays with or the default format.
    pub(super) fn for_formats<'a>(
        formats_to_register: impl IntoIterator<Item = (&'a NumberFormat, Option<&'a CellFormat>)>,
    ) -> Result<Self, XlsxWriteError> {
        let default_format = canonical_default_format();
        let mut registry = Self {
            xfs: vec![StyleKey {
                number_format: NumberFormat::default(),
                format: default_format.clone(),
            }],
            custom_formats: BTreeMap::new(),
            fonts: vec![default_format.font().clone()],
            fills: vec![
                PatternFill::default(),
                PatternFill::new(crate::FillPattern::Gray125),
            ],
            borders: vec![Border::default()],
        };
        for (number_format, format) in formats_to_register {
            if let Some(code) = number_format.code()
                && number_format.id() >= 164
            {
                if registry
                    .custom_formats
                    .get(&number_format.id())
                    .is_some_and(|existing| existing.as_ref() != code)
                {
                    return Err(
                        XlsxWriteError::new(XlsxWriteErrorCode::ConflictingPartOperation)
                            .with_detail(DETAIL_STYLE_CONFLICT),
                    );
                }
                registry
                    .custom_formats
                    .insert(number_format.id(), Box::from(code));
            }
            let key = StyleKey {
                number_format: number_format.clone(),
                format: format.cloned().unwrap_or_else(|| default_format.clone()),
            };
            if !registry.xfs.contains(&key) {
                registry.register_records(&key.format);
                registry.xfs.push(key);
            }
        }
        Ok(registry)
    }

    fn register_records(&mut self, format: &CellFormat) {
        if !self.fonts.contains(format.font()) {
            self.fonts.push(format.font().clone());
        }
        if let Fill::Pattern(fill) = format.fill()
            && !self.fills.contains(&fill)
        {
            self.fills.push(fill);
        }
        if !self.borders.contains(&format.border()) {
            self.borders.push(format.border());
        }
    }

    pub(super) fn index(&self, number_format: &NumberFormat, format: Option<&CellFormat>) -> usize {
        let default_format = canonical_default_format();
        let format = format.unwrap_or(&default_format);
        self.xfs
            .iter()
            .position(|key| key.number_format == *number_format && key.format == *format)
            .unwrap_or(0)
    }

    pub(super) fn to_xml(&self) -> Result<String, XlsxWriteError> {
        let mut xml = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">"#,
        );
        if !self.custom_formats.is_empty() {
            xml.push_str("<numFmts count=\"");
            xml.push_str(&self.custom_formats.len().to_string());
            xml.push_str("\">");
            for (id, code) in &self.custom_formats {
                xml.push_str("<numFmt numFmtId=\"");
                xml.push_str(&id.to_string());
                xml.push_str("\" formatCode=\"");
                xml.push_str(&escape_attribute(code)?);
                xml.push_str("\"/>");
            }
            xml.push_str("</numFmts>");
        }
        xml.push_str(&format!("<fonts count=\"{}\">", self.fonts.len()));
        xml.push_str(DEFAULT_FONT_XML);
        for font in &self.fonts[1..] {
            xml.push_str(&format_xml::font_xml(font, "")?);
        }
        xml.push_str(&format!("</fonts><fills count=\"{}\">", self.fills.len()));
        for fill in &self.fills {
            xml.push_str(&format_xml::fill_xml(fill, ""));
        }
        xml.push_str(&format!(
            "</fills><borders count=\"{}\">",
            self.borders.len()
        ));
        xml.push_str(DEFAULT_BORDER_XML);
        for border in &self.borders[1..] {
            xml.push_str(&format_xml::border_xml(border, ""));
        }
        xml.push_str(
            r#"</borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>"#,
        );
        xml.push_str("<cellXfs count=\"");
        xml.push_str(&self.xfs.len().to_string());
        xml.push_str("\">");
        for key in &self.xfs {
            self.push_xf(&mut xml, key);
        }
        xml.push_str(
            r#"</cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles><dxfs count="0"/><tableStyles count="0" defaultTableStyle="TableStyleMedium2" defaultPivotStyle="PivotStyleLight16"/></styleSheet>"#,
        );
        Ok(xml)
    }

    fn push_xf(&self, xml: &mut String, key: &StyleKey) {
        let font_id = self
            .fonts
            .iter()
            .position(|font| font == key.format.font())
            .unwrap_or(0);
        let fill_id = match key.format.fill() {
            Fill::Pattern(fill) => self
                .fills
                .iter()
                .position(|candidate| *candidate == fill)
                .unwrap_or(0),
            _ => 0,
        };
        let border_id = self
            .borders
            .iter()
            .position(|border| *border == key.format.border())
            .unwrap_or(0);
        xml.push_str(&format!(
            "<xf numFmtId=\"{}\" fontId=\"{font_id}\" fillId=\"{fill_id}\" borderId=\"{border_id}\" xfId=\"0\"",
            key.number_format.id()
        ));
        for (applies, attribute) in [
            (key.number_format.id() != 0, " applyNumberFormat=\"1\""),
            (font_id != 0, " applyFont=\"1\""),
            (fill_id != 0, " applyFill=\"1\""),
            (border_id != 0, " applyBorder=\"1\""),
        ] {
            if applies {
                xml.push_str(attribute);
            }
        }
        match format_xml::alignment_xml(&key.format.alignment(), "") {
            Some(alignment) => {
                xml.push_str(" applyAlignment=\"1\">");
                xml.push_str(&alignment);
                xml.push_str("</xf>");
            }
            None => xml.push_str("/>"),
        }
    }
}

/// Returns a dynamic-array anchor that declares no spill range with the range its calculation
/// resolved, which the written `ref` must carry: without it, a reopened read and Excel take the
/// spilled values for literals that block the spill.
fn with_resolved_spill_range(
    cell: &crate::Cell,
    planned: Option<&super::materialization::PlannedMaterialization>,
) -> Option<crate::Cell> {
    let range = resolved_spill_range(cell.content(), planned)?;
    let CellContent::Formula(formula) = cell.content() else {
        return None;
    };
    let FormulaMetadata::DynamicArray {
        always_calculate, ..
    } = formula.metadata()
    else {
        return None;
    };
    let metadata = FormulaMetadata::DynamicArray {
        range: Some(range),
        always_calculate: *always_calculate,
    };
    Some(crate::Cell::with_content_and_number_format(
        cell.address(),
        CellContent::Formula(formula.clone().with_metadata(metadata)),
        cell.number_format().clone(),
    ))
}

/// Returns the spill range a calculation resolved for a dynamic-array anchor without a declared
/// range.
fn resolved_spill_range(
    content: &CellContent,
    planned: Option<&super::materialization::PlannedMaterialization>,
) -> Option<crate::CellRange> {
    let CellContent::Formula(formula) = content else {
        return None;
    };
    match (formula.metadata(), planned.map(|planned| planned.origin)) {
        (
            FormulaMetadata::DynamicArray { range: None, .. },
            Some(MaterializedResultOrigin::DynamicSpill { range, .. }),
        ) => Some(range),
        _ => None,
    }
}

/// The default font record of a generated workbook, with the family and scheme Excel writes.
const DEFAULT_FONT_XML: &str =
    r#"<font><sz val="11"/><name val="Calibri"/><family val="2"/><scheme val="minor"/></font>"#;
const DEFAULT_BORDER_XML: &str = "<border><left/><right/><top/><bottom/><diagonal/></border>";

/// Returns the empty positions of `sheet` that carry an edited format or, as clearing the
/// contents of a cell with an edited number format leaves, a number format of their own.
fn blank_styled_positions(
    sheet: &Sheet,
    presentation: &crate::DocumentPresentation,
) -> BTreeSet<CellAddress> {
    presentation
        .edited_cell_formats(sheet.id())
        .map(|(address, _)| address)
        .chain(sheet.new_cell_styles().own_number_format_positions())
        .filter(|address| sheet.cell(*address).is_none())
        .collect()
}

pub(super) fn generated_worksheet_xml(
    sheet: &Sheet,
    style_indexes: &BTreeMap<CellAddress, usize>,
    materialization: &BTreeMap<CellAddress, &super::materialization::PlannedMaterialization>,
    presentation: &crate::DocumentPresentation,
) -> Result<String, XlsxWriteError> {
    super::table::validate_table_headers(sheet)?;
    let mut cells = BTreeMap::<CellAddress, String>::new();
    for cell in sheet.cells() {
        let planned = materialization.get(&cell.address()).copied();
        let declared = with_resolved_spill_range(cell, planned);
        cells.insert(
            cell.address(),
            serialize_cell(
                declared.as_ref().unwrap_or(cell),
                style_indexes.get(&cell.address()).copied().unwrap_or(0),
                planned.map(|planned| &planned.action),
                presentation.cell_presentation(sheet.id(), cell.address()),
            )?,
        );
    }
    for (address, planned) in materialization {
        if cells.contains_key(address) {
            continue;
        }
        if matches!(
            planned.origin,
            MaterializedResultOrigin::LegacyArray { .. }
                | MaterializedResultOrigin::DynamicSpill { .. }
        ) && let Some(cell) = serialize_materialized_follower(*address, &planned.action)?
        {
            cells.insert(*address, cell);
        }
    }
    // A formatted position that holds no value is written as an empty styled cell.
    for (address, style_index) in style_indexes {
        if *style_index != 0 && !cells.contains_key(address) {
            cells.insert(
                *address,
                format!("<c r=\"{address}\" s=\"{style_index}\"/>"),
            );
        }
    }
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main""#,
    );
    let notes = super::note_parts::notes(sheet);
    if !sheet.tables().is_empty()
        || super::hyperlink_xml::has_external_hyperlinks(sheet)
        || !notes.is_empty()
    {
        xml.push_str(
            r#" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#,
        );
    }
    xml.push('>');
    if let Some(color) = presentation.tab_color(sheet.id()) {
        xml.push_str("<sheetPr>");
        xml.push_str(&super::format_xml::color_xml("", "tabColor", color));
        xml.push_str("</sheetPr>");
    }
    if !cells.is_empty() {
        let row_start = cells
            .keys()
            .map(|address| address.row().get())
            .min()
            .expect("non-empty cells have a minimum row");
        let row_end = cells
            .keys()
            .map(|address| address.row().get())
            .max()
            .expect("non-empty cells have a maximum row");
        let column_start = cells
            .keys()
            .map(|address| address.column().get())
            .min()
            .expect("non-empty cells have a minimum column");
        let column_end = cells
            .keys()
            .map(|address| address.column().get())
            .max()
            .expect("non-empty cells have a maximum column");
        let first = CellAddress::from_indices(row_start, column_start)
            .expect("cell bounds produce a valid first address");
        let last = CellAddress::from_indices(row_end, column_end)
            .expect("cell bounds produce a valid last address");
        xml.push_str("<dimension ref=\"");
        if first == last {
            xml.push_str(&first.to_string());
        } else {
            xml.push_str(&first.to_string());
            xml.push(':');
            xml.push_str(&last.to_string());
        }
        xml.push_str("\"/>");
    }
    push_sheet_views(&mut xml, presentation.frozen_pane(sheet.id()));
    push_outline_levels(&mut xml, presentation, sheet.id());
    push_columns(&mut xml, presentation, sheet.id());
    xml.push_str("<sheetData>");
    let mut rows = BTreeMap::<u32, (Option<f64>, Vec<&String>)>::new();
    for (address, cell) in &cells {
        rows.entry(address.row().get()).or_default().1.push(cell);
    }
    for (row, height) in presentation.row_heights(sheet.id()) {
        rows.entry(row.get()).or_default().0 = Some(height);
    }
    for row in sheet.hidden_rows() {
        rows.entry(row.get()).or_default();
    }
    for (row, _) in presentation.row_outlines(sheet.id()) {
        rows.entry(row.get()).or_default();
    }
    for (row, (height, row_cells)) in rows {
        xml.push_str("<row r=\"");
        xml.push_str(&row.to_string());
        xml.push('"');
        if let Some(height) = height {
            xml.push_str(&format!(" ht=\"{height}\" customHeight=\"1\""));
        }
        if Row::new(row).is_ok_and(|row| sheet.is_row_hidden(row)) {
            xml.push_str(" hidden=\"1\"");
        }
        if let Ok(row) = Row::new(row) {
            push_outline(&mut xml, presentation.row_outline(sheet.id(), row));
        }
        if row_cells.is_empty() {
            xml.push_str("/>");
            continue;
        }
        xml.push('>');
        for cell in row_cells {
            xml.push_str(cell);
        }
        xml.push_str("</row>");
    }
    xml.push_str("</sheetData>");
    if let Some(filter) = sheet.auto_filter() {
        // A canonical filter carries no criteria to write for its filter columns.
        if !filter.filter_column_ids().is_empty() {
            return Err(
                XlsxWriteError::new(XlsxWriteErrorCode::UnsupportedPreservation)
                    .with_detail(DETAIL_FILTER_COLUMNS),
            );
        }
        xml.push_str("<autoFilter ref=\"");
        xml.push_str(&filter.range().start().to_string());
        xml.push(':');
        xml.push_str(&filter.range().end().to_string());
        xml.push_str("\"/>");
    }
    if !sheet.merged_ranges().is_empty() {
        xml.push_str(&format!(
            "<mergeCells count=\"{}\">",
            sheet.merged_ranges().len()
        ));
        for range in sheet.merged_ranges() {
            xml.push_str(&format!(
                "<mergeCell ref=\"{}:{}\"/>",
                range.start(),
                range.end()
            ));
        }
        xml.push_str("</mergeCells>");
    }
    super::data_validation_xml::push_data_validations(&mut xml, sheet)?;
    super::hyperlink_xml::push_hyperlinks(&mut xml, sheet)?;
    if !notes.is_empty() {
        xml.push_str(&format!(
            "<legacyDrawing r:id=\"{}\"/>",
            super::note_parts::GENERATED_DRAWING_ID
        ));
    }
    super::table::push_table_parts(&mut xml, sheet);
    super::data_validation_xml::push_extension_validations(&mut xml, sheet)?;
    xml.push_str("</worksheet>");
    Ok(xml)
}

/// Writes `<sheetFormatPr>` with the deepest row and column outline levels, which Excel sizes
/// the outline bar by, when the sheet has an outline; the default row height is Calibri 11's.
fn push_outline_levels(
    output: &mut String,
    presentation: &crate::DocumentPresentation,
    sheet_id: crate::SheetId,
) {
    let rows = presentation
        .row_outlines(sheet_id)
        .map(|(_, outline)| outline.level())
        .max()
        .unwrap_or(0);
    let columns = presentation
        .column_outlines(sheet_id)
        .iter()
        .map(|span| span.outline().level())
        .max()
        .unwrap_or(0);
    if rows == 0 && columns == 0 {
        return;
    }
    output.push_str("<sheetFormatPr defaultRowHeight=\"15\"");
    if rows > 0 {
        output.push_str(&format!(" outlineLevelRow=\"{rows}\""));
    }
    if columns > 0 {
        output.push_str(&format!(" outlineLevelCol=\"{columns}\""));
    }
    output.push_str("/>");
}

/// Writes the `outlineLevel` and `collapsed` attributes of a row or column.
fn push_outline(output: &mut String, outline: crate::Outline) {
    if outline.level() > 0 {
        output.push_str(&format!(" outlineLevel=\"{}\"", outline.level()));
    }
    if outline.collapsed() {
        output.push_str(" collapsed=\"1\"");
    }
}

/// Writes `<cols>` for the sheet's explicit column widths, hidden columns, and column outlines. A
/// span without a width of its own takes the standard width, as Excel reads a `<col>` without one
/// as zero wide.
fn push_columns(
    output: &mut String,
    presentation: &crate::DocumentPresentation,
    sheet_id: crate::SheetId,
) {
    let mut states = BTreeMap::<u32, (Option<f64>, bool, crate::Outline)>::new();
    for span in presentation.column_widths(sheet_id) {
        for column in span.first().get()..=span.last().get() {
            states.entry(column).or_default().0 = Some(span.width());
        }
    }
    for span in presentation.column_outlines(sheet_id) {
        for column in span.first().get()..=span.last().get() {
            let state = states.entry(column).or_default();
            state.1 = span.hidden();
            state.2 = span.outline();
        }
    }
    if states.is_empty() {
        return;
    }
    let mut spans = Vec::<(u32, u32, (Option<f64>, bool, crate::Outline))>::new();
    for (column, state) in states {
        match spans.last_mut() {
            Some((_, last, previous)) if *last + 1 == column && *previous == state => {
                *last = column;
            }
            _ => spans.push((column, column, state)),
        }
    }
    output.push_str("<cols>");
    for (first, last, (width, hidden, outline)) in spans {
        output.push_str(&format!("<col min=\"{first}\" max=\"{last}\""));
        match width {
            Some(width) => output.push_str(&format!(" width=\"{width}\" customWidth=\"1\"")),
            None => output.push_str(&format!(
                " width=\"{}\"",
                crate::presentation::standard_column_width(None, None)
            )),
        }
        if hidden {
            output.push_str(" hidden=\"1\"");
        }
        push_outline(output, outline);
        output.push_str("/>");
    }
    output.push_str("</cols>");
}

fn workbook_xml(
    workbook: &WorkbookSnapshot,
    presentation: &crate::DocumentPresentation,
    request_host_recalculation: bool,
) -> Result<String, XlsxWriteError> {
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">"#,
    );
    if workbook.date_system() == DateSystem::Excel1904 {
        xml.push_str("<workbookPr date1904=\"1\"/>");
    }
    // An omitted `activeTab` activates the first sheet, which does not show when it is hidden.
    let active = workbook
        .sheets()
        .iter()
        .position(|sheet| sheet.visibility() == SheetVisibility::Visible)
        .filter(|position| *position > 0);
    if let Some(active) = active {
        xml.push_str("<bookViews><workbookView activeTab=\"");
        xml.push_str(&active.to_string());
        xml.push_str("\"/></bookViews>");
    } else if workbook
        .sheets()
        .iter()
        .any(|sheet| presentation.frozen_pane(sheet.id()).is_some())
    {
        xml.push_str("<bookViews><workbookView/></bookViews>");
    }
    xml.push_str("<sheets>");
    for (index, sheet) in workbook.sheets().iter().enumerate() {
        xml.push_str("<sheet name=\"");
        xml.push_str(&escape_xstring_attribute(sheet.name().as_str())?);
        xml.push_str("\" sheetId=\"");
        xml.push_str(&sheet.id().get().to_string());
        xml.push('"');
        match sheet.visibility() {
            SheetVisibility::Visible => {}
            SheetVisibility::Hidden => xml.push_str(" state=\"hidden\""),
            SheetVisibility::VeryHidden => xml.push_str(" state=\"veryHidden\""),
        }
        xml.push_str(" r:id=\"rId");
        xml.push_str(&(index + 1).to_string());
        xml.push_str("\"/>");
    }
    xml.push_str("</sheets>");
    if !workbook.defined_names().is_empty() {
        xml.push_str("<definedNames>");
        for name in workbook.defined_names() {
            xml.push_str("<definedName name=\"");
            xml.push_str(&escape_xstring_attribute(name.name())?);
            xml.push('"');
            if let DefinedNameScope::Sheet(sheet_id) = name.scope() {
                let local_index = workbook
                    .sheets()
                    .iter()
                    .position(|sheet| sheet.id() == sheet_id)
                    .ok_or_else(|| {
                        XlsxWriteError::new(XlsxWriteErrorCode::InvalidGeneratedXml)
                            .with_detail(DETAIL_OUTPUT_VERIFICATION)
                    })?;
                xml.push_str(" localSheetId=\"");
                xml.push_str(&local_index.to_string());
                xml.push('"');
            }
            if name.hidden() {
                xml.push_str(" hidden=\"1\"");
            }
            xml.push('>');
            xml.push_str(&escape_xstring(name.formula().as_str())?);
            xml.push_str("</definedName>");
        }
        xml.push_str("</definedNames>");
    }
    let hints = workbook.calculation_hints();
    if hints.mode().is_some()
        || hints.calculation_id().is_some()
        || hints.full_calculation_on_load().is_some()
        || hints.force_full_calculation().is_some()
        || hints.iterative_calculation().is_some()
        || request_host_recalculation
    {
        xml.push_str("<calcPr");
        if let Some(mode) = hints.mode() {
            xml.push_str(" calcMode=\"");
            xml.push_str(match mode {
                crate::CalculationMode::Automatic => "auto",
                crate::CalculationMode::AutomaticExceptDataTables => "autoNoTable",
                crate::CalculationMode::Manual => "manual",
            });
            xml.push('"');
        }
        if let Some(id) = hints.calculation_id() {
            xml.push_str(" calcId=\"");
            xml.push_str(&id.to_string());
            xml.push('"');
        }
        if let Some(iterative) = hints.iterative_calculation() {
            xml.push_str(if iterative {
                " iterate=\"1\""
            } else {
                " iterate=\"0\""
            });
        }
        let full = request_host_recalculation || hints.full_calculation_on_load().unwrap_or(false);
        let force = request_host_recalculation || hints.force_full_calculation().unwrap_or(false);
        xml.push_str(if full {
            " fullCalcOnLoad=\"1\""
        } else {
            " fullCalcOnLoad=\"0\""
        });
        xml.push_str(if force {
            " forceFullCalc=\"1\""
        } else {
            " forceFullCalc=\"0\""
        });
        xml.push_str("/>");
    }
    xml.push_str("</workbook>");
    Ok(xml)
}

fn push_sheet_views(output: &mut String, pane: Option<crate::FrozenPane>) {
    let Some(pane) = pane else {
        return;
    };
    output.push_str("<sheetViews><sheetView workbookViewId=\"0\"><pane");
    if pane.frozen_columns() > 0 {
        output.push_str(" xSplit=\"");
        output.push_str(&pane.frozen_columns().to_string());
        output.push('"');
    }
    if pane.frozen_rows() > 0 {
        output.push_str(" ySplit=\"");
        output.push_str(&pane.frozen_rows().to_string());
        output.push('"');
    }
    output.push_str(" topLeftCell=\"");
    let top_left = CellAddress::from_indices(pane.frozen_rows() + 1, pane.frozen_columns() + 1)
        .expect("validated frozen pane has a valid top-left cell");
    output.push_str(&top_left.to_string());
    output.push_str("\" activePane=\"");
    output.push_str(match (pane.frozen_rows() > 0, pane.frozen_columns() > 0) {
        (true, true) => "bottomRight",
        (true, false) => "bottomLeft",
        (false, true) => "topRight",
        (false, false) => unreachable!("clear panes are not retained"),
    });
    output.push_str("\" state=\"frozen\"/></sheetView></sheetViews>");
}

fn workbook_relationships_xml(workbook: &WorkbookSnapshot) -> String {
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
    );
    for index in 0..workbook.sheets().len() {
        xml.push_str("<Relationship Id=\"rId");
        xml.push_str(&(index + 1).to_string());
        xml.push_str("\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet");
        xml.push_str(&(index + 1).to_string());
        xml.push_str(".xml\"/>");
    }
    xml.push_str("<Relationship Id=\"rId");
    xml.push_str(&(workbook.sheets().len() + 1).to_string());
    xml.push_str("\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>");
    if workbook_has_dynamic_arrays(workbook) {
        xml.push_str("<Relationship Id=\"rId");
        xml.push_str(&(workbook.sheets().len() + 2).to_string());
        xml.push_str("\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/sheetMetadata\" Target=\"metadata.xml\"/>");
    }
    xml.push_str("</Relationships>");
    xml
}

fn root_relationships_xml() -> String {
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#.to_owned()
}

fn content_types_xml(workbook: &WorkbookSnapshot) -> Result<String, XlsxWriteError> {
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>"#,
    );
    for index in 0..workbook.sheets().len() {
        xml.push_str("<Override PartName=\"/xl/worksheets/sheet");
        xml.push_str(&(index + 1).to_string());
        xml.push_str(".xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>");
    }
    let mut notes = false;
    for (index, sheet) in workbook.sheets().iter().enumerate() {
        if !super::note_parts::notes(sheet).is_empty() {
            notes = true;
            xml.push_str(&format!(
                "<Override PartName=\"/xl/comments{}.xml\" ContentType=\"{}\"/>",
                index + 1,
                super::note_parts::COMMENTS_CONTENT_TYPE
            ));
        }
    }
    if notes {
        xml.push_str(&format!(
            "<Default Extension=\"{}\" ContentType=\"{}\"/>",
            super::note_parts::VML_EXTENSION,
            super::note_parts::VML_CONTENT_TYPE
        ));
    }
    for sheet in workbook.sheets() {
        for table in sheet.tables() {
            xml.push_str("<Override PartName=\"/xl/tables/table");
            xml.push_str(&table.id().get().to_string());
            xml.push_str(".xml\" ContentType=\"");
            xml.push_str(super::table::TABLE_CONTENT_TYPE);
            xml.push_str("\"/>");
        }
    }
    if workbook_has_dynamic_arrays(workbook) {
        xml.push_str("<Override PartName=\"/xl/metadata.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheetMetadata+xml\"/>");
    }
    xml.push_str("</Types>");
    Ok(xml)
}

fn workbook_has_dynamic_arrays(workbook: &WorkbookSnapshot) -> bool {
    workbook.sheets().iter().any(|sheet| {
        sheet.cells().any(|cell| {
            matches!(
                cell.content(),
                CellContent::Formula(formula)
                    if matches!(formula.metadata(), crate::FormulaMetadata::DynamicArray { .. })
            )
        })
    })
}

fn dynamic_metadata_xml() -> String {
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><metadata xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:xda="http://schemas.microsoft.com/office/spreadsheetml/2017/dynamicarray"><metadataTypes count="1"><metadataType name="XLDAPR"/></metadataTypes><futureMetadata name="XLDAPR" count="1"><bk><extLst><ext uri="{bdbb8cdc-fa1e-496e-a857-3c3f30c029c3}"><xda:dynamicArrayProperties fDynamic="1" fCollapsed="0"/></ext></extLst></bk></futureMetadata><cellMetadata count="1"><bk><rc t="1" v="0"/></bk></cellMetadata></metadata>"#.to_owned()
}

fn worksheet_part_name(index: usize) -> String {
    format!("xl/worksheets/sheet{}.xml", index + 1)
}

/// The read limits verification of a new workbook applies. A workbook opened from a document
/// reads its output back within the limits it was read with; a new one has none, so the defaults
/// apply, except that the package limits the write enforced on the output take the write limits
/// where those are larger, so that output within raised write limits reads back.
fn new_workbook_verification_limits(
    limits: WriteLimits,
) -> Result<crate::ReadLimits, XlsxWriteError> {
    let defaults = crate::ReadLimits::default();
    defaults
        .with_max_entries(defaults.max_entries().max(limits.max_entries()))
        .and_then(|read| {
            read.with_max_entry_uncompressed_bytes(
                defaults
                    .max_entry_uncompressed_bytes()
                    .max(limits.max_entry_uncompressed_bytes()),
            )
        })
        .and_then(|read| {
            read.with_max_total_uncompressed_bytes(
                defaults
                    .max_total_uncompressed_bytes()
                    .max(limits.max_total_uncompressed_bytes()),
            )
        })
        .map_err(|error| {
            XlsxWriteError::new(XlsxWriteErrorCode::OutputVerificationFailed).with_cause(error)
        })
}

fn validate_generated_parts(
    parts: &BTreeMap<String, Vec<u8>>,
    limits: WriteLimits,
) -> Result<(), XlsxWriteError> {
    enforce_limit(DETAIL_ENTRY_COUNT, parts.len() as u64, limits.max_entries())?;
    let mut total = 0_u128;
    for bytes in parts.values() {
        enforce_limit(
            DETAIL_ENTRY_BYTES,
            bytes.len() as u64,
            limits.max_entry_uncompressed_bytes(),
        )?;
        total = total.saturating_add(bytes.len() as u128);
    }
    if total > u128::from(limits.max_total_uncompressed_bytes()) {
        return Err(resource_error(
            DETAIL_TOTAL_BYTES,
            total,
            u128::from(limits.max_total_uncompressed_bytes()),
        ));
    }
    Ok(())
}

fn write_archive(
    parts: &BTreeMap<String, Vec<u8>>,
    limits: WriteLimits,
) -> Result<Vec<u8>, XlsxWriteError> {
    let output = Cursor::new(Vec::new());
    let mut writer = ZipWriter::new(output);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, bytes) in parts {
        writer.start_file(name, options).map_err(zip_error)?;
        writer.write_all(bytes).map_err(io_error)?;
    }
    let bytes = writer.finish().map_err(zip_error)?.into_inner();
    enforce_limit(
        DETAIL_OUTPUT_BYTES,
        bytes.len() as u64,
        limits.max_output_archive_bytes(),
    )?;
    enforce_limit(
        "max_temporary_storage_bytes",
        bytes.len() as u64,
        limits.max_temporary_storage_bytes(),
    )?;
    Ok(bytes)
}

/// What a verified draft output must reopen as.
pub(super) struct ExpectedDraftOutput<'a> {
    pub(super) workbook: &'a WorkbookSnapshot,
    /// The cells of the workbook a document draft was opened from, where its structural edits
    /// moved them, whose saved array and spill followers the materialization replaces; `None`
    /// for a canonical draft.
    pub(super) source: Option<crate::draft::SourceCells<'a>>,
    pub(super) presentation: &'a crate::DocumentPresentation,
    pub(super) materialization: &'a MaterializationPlan,
    pub(super) kind: crate::XlsxDocumentKind,
    pub(super) host_recalculation: HostRecalculation,
    /// Sheets the draft left as its source holds them and whose parts the save copied unchanged,
    /// with those worksheet parts: verification reads them only for their names and visibility.
    pub(super) unchanged_sheets: &'a BTreeMap<SheetId, crate::xlsx::package::PartPath>,
}

pub(super) fn verify_draft_output(
    expected: &ExpectedDraftOutput<'_>,
    bytes: &[u8],
    read_limits: crate::ReadLimits,
    limits: WriteLimits,
) -> Result<(), XlsxWriteError> {
    let ExpectedDraftOutput {
        workbook: expected_workbook,
        source,
        presentation: expected_presentation,
        materialization,
        kind: expected_kind,
        host_recalculation,
        unchanged_sheets,
    } = *expected;
    enforce_limit(
        DETAIL_VERIFICATION_BYTES,
        bytes.len() as u64,
        limits.max_verification_read_bytes(),
    )?;
    let read_limits = read_limits
        .with_max_archive_bytes(limits.max_verification_read_bytes())
        .map_err(|error| {
            XlsxWriteError::new(XlsxWriteErrorCode::OutputVerificationFailed).with_cause(error)
        })?;
    let unread = unchanged_sheets.values().cloned().collect();
    let skipped = unchanged_sheets.keys().copied().collect();
    let reopened = crate::xlsx::document::open_xlsx_document_for_verification(
        bytes,
        crate::OpenOptions::new(crate::ReadOptions::new(read_limits)),
        &unread,
    )
    .map_err(|error| {
        XlsxWriteError::new(XlsxWriteErrorCode::OutputVerificationFailed).with_cause(error)
    })?;
    if reopened.kind() != expected_kind
        || !draft_semantics_match(
            expected_workbook,
            reopened.workbook(),
            source,
            materialization,
            host_recalculation,
            &skipped,
        )
        || !expected_presentation.semantics_match_except(reopened.presentation(), &skipped)
        || !edited_formats_match(expected_workbook, expected_presentation, &reopened)
    {
        return Err(
            XlsxWriteError::new(XlsxWriteErrorCode::OutputVerificationFailed)
                .with_detail(DETAIL_OUTPUT_VERIFICATION),
        );
    }
    for (id, planned) in materialization.cells() {
        let cell = reopened
            .workbook()
            .sheet_by_id(id.sheet_id())
            .and_then(|sheet| sheet.cell(id.address()));
        match (&planned.origin, &planned.action) {
            (_, MaterializationAction::Set(value)) => {
                let valid = cell.is_some_and(|cell| match cell.content() {
                    crate::CellContent::Formula(formula) => {
                        formula.saved_result() == &crate::SavedResult::Present(value.clone())
                    }
                    crate::CellContent::Literal(actual) => actual == value,
                });
                if !valid {
                    return Err(
                        XlsxWriteError::new(XlsxWriteErrorCode::OutputVerificationFailed)
                            .with_detail(DETAIL_OUTPUT_VERIFICATION),
                    );
                }
            }
            (MaterializedResultOrigin::DirectFormula, MaterializationAction::Invalidate) => {
                if !cell.is_some_and(|cell| {
                    matches!(
                        cell.content(),
                        crate::CellContent::Formula(formula)
                            if formula.saved_result() == &crate::SavedResult::Missing
                    )
                }) {
                    return Err(
                        XlsxWriteError::new(XlsxWriteErrorCode::OutputVerificationFailed)
                            .with_detail(DETAIL_OUTPUT_VERIFICATION),
                    );
                }
            }
            (
                MaterializedResultOrigin::LegacyArray { anchor, .. }
                | MaterializedResultOrigin::DynamicSpill { anchor, .. },
                MaterializationAction::Invalidate,
            ) if *id != *anchor && cell.is_some() => {
                return Err(
                    XlsxWriteError::new(XlsxWriteErrorCode::OutputVerificationFailed)
                        .with_detail(DETAIL_OUTPUT_VERIFICATION),
                );
            }
            _ => {}
        }
    }
    Ok(())
}

/// Returns whether every edited cell displays its edited format in the reopened output.
fn edited_formats_match(
    expected: &WorkbookSnapshot,
    presentation: &crate::DocumentPresentation,
    reopened: &crate::XlsxDocument,
) -> bool {
    let unchanged = crate::draft::DraftCellMutationStore::default();
    let unmoved = std::collections::BTreeMap::new();
    expected.sheets().iter().all(|sheet| {
        let Some(actual_sheet) = reopened.workbook().sheet_by_id(sheet.id()) else {
            return false;
        };
        presentation
            .edited_cell_formats(sheet.id())
            .all(|(address, format)| {
                crate::draft::effective_cell_format(
                    reopened.presentation(),
                    actual_sheet,
                    crate::draft::SourceCells::new(Some(reopened.workbook()), &unmoved),
                    &unchanged,
                    address,
                ) == *format
            })
    })
}

fn draft_semantics_match(
    expected: &WorkbookSnapshot,
    actual: &WorkbookSnapshot,
    source: Option<crate::draft::SourceCells<'_>>,
    materialization: &MaterializationPlan,
    host_recalculation: HostRecalculation,
    skipped: &std::collections::BTreeSet<SheetId>,
) -> bool {
    if expected.date_system() != actual.date_system()
        || !calculation_hints_match(
            expected.calculation_hints(),
            actual.calculation_hints(),
            host_recalculation,
        )
        || expected.defined_names() != actual.defined_names()
        || expected.sheets().len() != actual.sheets().len()
    {
        return false;
    }
    for expected_sheet in expected.sheets() {
        let Some(actual_sheet) = actual.sheet_by_id(expected_sheet.id()) else {
            return false;
        };
        if expected_sheet.name() != actual_sheet.name()
            || expected_sheet.visibility() != actual_sheet.visibility()
        {
            return false;
        }
        if skipped.contains(&expected_sheet.id()) {
            continue;
        }
        if !tables_semantically_match(expected_sheet.tables(), actual_sheet.tables())
            || expected_sheet.auto_filter() != actual_sheet.auto_filter()
            || expected_sheet.hidden_rows() != actual_sheet.hidden_rows()
        {
            return false;
        }
        for expected_cell in expected_sheet.cells() {
            // A follower the source saved and the draft kept still holds the source's result,
            // which the materialization overwrites or removes; the materialization check in
            // `verify_draft_output` verifies that cell instead.
            let saved_follower = || {
                let id =
                    crate::CalculationCellId::new(expected_sheet.id(), expected_cell.address());
                planned_follower(materialization, id).is_some()
                    && source
                        .and_then(|source| {
                            source.cell(expected_sheet.id(), expected_cell.address())
                        })
                        .is_some_and(|saved| saved.content() == expected_cell.content())
            };
            let Some(actual_cell) = actual_sheet.cell(expected_cell.address()) else {
                if saved_follower() {
                    continue;
                }
                return false;
            };
            let id = crate::CalculationCellId::new(expected_sheet.id(), expected_cell.address());
            let resolved =
                resolved_spill_range(expected_cell.content(), materialization.cells().get(&id));
            if !number_formats_match(expected_cell.number_format(), actual_cell.number_format())
                || (!cell_content_matches(expected_cell.content(), actual_cell.content(), resolved)
                    && !saved_follower())
            {
                return false;
            }
        }
        for actual_cell in actual_sheet.cells() {
            if expected_sheet.cell(actual_cell.address()).is_none() {
                let id = crate::CalculationCellId::new(expected_sheet.id(), actual_cell.address());
                if !matches!(
                    planned_follower(materialization, id),
                    Some(MaterializationAction::Set(_))
                ) {
                    return false;
                }
            }
        }
    }
    true
}

/// Returns the planned result of a legacy-array or dynamic-spill cell other than its anchor.
fn planned_follower(
    materialization: &MaterializationPlan,
    id: crate::CalculationCellId,
) -> Option<&MaterializationAction> {
    materialization
        .cells()
        .get(&id)
        .filter(|planned| {
            matches!(
                planned.origin,
                MaterializedResultOrigin::LegacyArray { anchor, .. }
                    | MaterializedResultOrigin::DynamicSpill { anchor, .. }
                    if anchor != id
            )
        })
        .map(|planned| &planned.action)
}

fn tables_semantically_match(expected: &[crate::Table], actual: &[crate::Table]) -> bool {
    expected.len() == actual.len()
        && expected
            .iter()
            .zip(actual)
            .all(|(expected, actual)| expected.semantic_eq(actual))
}

fn calculation_hints_match(
    expected: crate::CalculationHints,
    actual: crate::CalculationHints,
    host_recalculation: HostRecalculation,
) -> bool {
    let full_on_load = match host_recalculation {
        HostRecalculation::Clear => optional_false_matches(
            expected.full_calculation_on_load(),
            actual.full_calculation_on_load(),
        ),
        HostRecalculation::OnLoad | HostRecalculation::Full => {
            actual.full_calculation_on_load() == Some(true)
        }
    };
    let force_full = match host_recalculation {
        HostRecalculation::Clear | HostRecalculation::OnLoad => optional_false_matches(
            expected.force_full_calculation(),
            actual.force_full_calculation(),
        ),
        HostRecalculation::Full => actual.force_full_calculation() == Some(true),
    };
    expected.mode() == actual.mode()
        && expected.calculation_id() == actual.calculation_id()
        && optional_false_matches(
            expected.iterative_calculation(),
            actual.iterative_calculation(),
        )
        && full_on_load
        && force_full
}

fn optional_false_matches(expected: Option<bool>, actual: Option<bool>) -> bool {
    expected.map_or_else(
        || !actual.unwrap_or(false),
        |expected| actual == Some(expected),
    )
}

fn number_formats_match(expected: &NumberFormat, actual: &NumberFormat) -> bool {
    expected.id() == actual.id()
        && expected.kind() == actual.kind()
        && (expected.id() < 164 || expected.code() == actual.code())
}

/// Compares a cell's content with its reopened content; a dynamic-array anchor that declares no
/// range is written with the range `resolved_spill` its calculation resolved.
fn cell_content_matches(
    expected: &CellContent,
    actual: &CellContent,
    resolved_spill: Option<crate::CellRange>,
) -> bool {
    match (expected, actual) {
        (CellContent::Literal(expected), CellContent::Literal(actual)) => expected == actual,
        (CellContent::Formula(expected), CellContent::Formula(actual)) => {
            let metadata_matches = match (expected.metadata(), resolved_spill) {
                (
                    FormulaMetadata::DynamicArray {
                        always_calculate, ..
                    },
                    Some(range),
                ) => {
                    *actual.metadata()
                        == FormulaMetadata::DynamicArray {
                            range: Some(range),
                            always_calculate: *always_calculate,
                        }
                }
                (metadata, _) => metadata == actual.metadata(),
            };
            expected.text() == actual.text()
                && metadata_matches
                && expected.recalculate_always() == actual.recalculate_always()
        }
        _ => false,
    }
}

fn enforce_limit(name: &'static str, actual: u64, maximum: u64) -> Result<(), XlsxWriteError> {
    if actual > maximum {
        Err(resource_error(
            name,
            u128::from(actual),
            u128::from(maximum),
        ))
    } else {
        Ok(())
    }
}

#[cfg(test)]
#[path = "canonical_tests.rs"]
mod tests;

fn resource_error(name: &'static str, actual: u128, maximum: u128) -> XlsxWriteError {
    XlsxWriteError::new(XlsxWriteErrorCode::ResourceLimitExceeded)
        .with_detail(format!("{name}: {actual} > {maximum}"))
}

fn zip_error(error: zip::result::ZipError) -> XlsxWriteError {
    XlsxWriteError::new(XlsxWriteErrorCode::Io).with_cause(error)
}

fn io_error(error: std::io::Error) -> XlsxWriteError {
    XlsxWriteError::new(XlsxWriteErrorCode::Io).with_cause(error)
}
