//! Patches column widths and row heights into a preserved worksheet.

use std::collections::BTreeMap;
use std::io::Cursor;

use quick_xml::events::{BytesEnd, BytesStart, Event};
use quick_xml::reader::NsReader;
use quick_xml::{Writer, XmlVersion};

use super::{WriteLimits, XlsxWriteError, XlsxWriteErrorCode};
use crate::presentation::standard_column_width;
use crate::xlsx::package::PartPath;
use crate::xlsx::xml::{namespace_reader, read_event};
use crate::{DocumentPresentation, Outline, Row, SheetId};

const DETAIL_MISSING_SHEET_DATA: &str = "worksheet does not contain sheetData";
const DETAIL_COLUMN_SPAN: &str = "worksheet column span has no valid min and max";
const DETAIL_ROW_NUMBER: &str = "worksheet row has no row number";
const DETAIL_XML_DEPTH: &str = "max_xml_depth";
const DETAIL_XML_BYTES: &str = "max_rewritten_xml_bytes";

/// What a draft changed on one column or row: each field is `None` when unchanged, and a new
/// width or height is `Some(None)` when cleared.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct LineChange {
    size: Option<Option<f64>>,
    hidden: Option<bool>,
    outline: Option<Outline>,
}

impl LineChange {
    fn is_empty(self) -> bool {
        self == Self::default()
    }
}

/// The source and draft state of one sheet's columns and rows.
pub(super) struct SheetLines<'a> {
    pub(super) presentation: &'a DocumentPresentation,
    pub(super) sheet_id: SheetId,
    pub(super) hidden_rows: &'a [Row],
}

/// The column widths, row heights, hidden lines, and outlines a draft changed on one sheet.
#[derive(Debug, Default, PartialEq)]
pub(super) struct LayoutChanges {
    /// Inclusive column spans and their changes.
    columns: Vec<(u32, u32, LineChange)>,
    /// Rows and their changes.
    rows: BTreeMap<u32, LineChange>,
    /// The deepest row and column outline levels, when they changed.
    outline_levels: Option<(u8, u8)>,
}

impl LayoutChanges {
    /// Returns the changes from the source lines of a sheet to the draft's. The source sheet
    /// differs from the draft sheet only for a copy, whose part duplicates its source sheet's.
    pub(super) fn between(source: &SheetLines<'_>, draft: &SheetLines<'_>) -> Self {
        let columns = |lines: &SheetLines<'_>| {
            let mut states = BTreeMap::<u32, (Option<f64>, bool, Outline)>::new();
            for span in lines.presentation.column_widths(lines.sheet_id) {
                for column in span.first().get()..=span.last().get() {
                    states.entry(column).or_default().0 = Some(span.width());
                }
            }
            for span in lines.presentation.column_outlines(lines.sheet_id) {
                for column in span.first().get()..=span.last().get() {
                    let state = states.entry(column).or_default();
                    state.1 = span.hidden();
                    state.2 = span.outline();
                }
            }
            states
        };
        let (source_columns, draft_columns) = (columns(source), columns(draft));
        let mut changed = Vec::<(u32, u32, LineChange)>::new();
        for column in source_columns
            .keys()
            .chain(draft_columns.keys())
            .copied()
            .collect::<std::collections::BTreeSet<_>>()
        {
            let before = source_columns.get(&column).copied().unwrap_or_default();
            let after = draft_columns.get(&column).copied().unwrap_or_default();
            let change = line_change(before, after);
            if change.is_empty() {
                continue;
            }
            match changed.last_mut() {
                Some(previous) if previous.1 + 1 == column && previous.2 == change => {
                    previous.1 = column;
                }
                _ => changed.push((column, column, change)),
            }
        }
        let rows = |lines: &SheetLines<'_>| {
            let mut states = BTreeMap::<u32, (Option<f64>, bool, Outline)>::new();
            for (row, height) in lines.presentation.row_heights(lines.sheet_id) {
                states.entry(row.get()).or_default().0 = Some(height);
            }
            for row in lines.hidden_rows {
                states.entry(row.get()).or_default().1 = true;
            }
            for (row, outline) in lines.presentation.row_outlines(lines.sheet_id) {
                states.entry(row.get()).or_default().2 = outline;
            }
            states
        };
        let (source_rows, draft_rows) = (rows(source), rows(draft));
        let rows = source_rows
            .keys()
            .chain(draft_rows.keys())
            .filter_map(|row| {
                let change = line_change(
                    source_rows.get(row).copied().unwrap_or_default(),
                    draft_rows.get(row).copied().unwrap_or_default(),
                );
                (!change.is_empty()).then_some((*row, change))
            })
            .collect();
        let levels = |lines: &SheetLines<'_>| {
            (
                lines
                    .presentation
                    .row_outlines(lines.sheet_id)
                    .map(|(_, outline)| outline.level())
                    .max()
                    .unwrap_or(0),
                lines
                    .presentation
                    .column_outlines(lines.sheet_id)
                    .iter()
                    .map(|span| span.outline().level())
                    .max()
                    .unwrap_or(0),
            )
        };
        let outline_levels = Some(levels(draft)).filter(|draft| *draft != levels(source));
        Self {
            columns: changed,
            rows,
            outline_levels,
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.columns.is_empty() && self.rows.is_empty() && self.outline_levels.is_none()
    }

    fn column_change(&self, column: u32) -> Option<LineChange> {
        self.columns
            .iter()
            .find(|(first, last, _)| *first <= column && column <= *last)
            .map(|(_, _, change)| *change)
    }
}

/// The change from one line's size, hidden flag, and outline to another's.
fn line_change(
    (size, hidden, outline): (Option<f64>, bool, Outline),
    (new_size, new_hidden, new_outline): (Option<f64>, bool, Outline),
) -> LineChange {
    LineChange {
        size: (size != new_size).then_some(new_size),
        hidden: (hidden != new_hidden).then_some(new_hidden),
        outline: (outline != new_outline).then_some(new_outline),
    }
}

/// One `<col>` span and its attributes other than `min` and `max`.
struct ColumnSpan {
    min: u32,
    max: u32,
    attributes: Vec<(String, String)>,
}

/// Rewrites `<cols>` and the `ht`/`customHeight` of changed rows, inserting rows that hold no
/// cell when they gain a height; every other byte of the worksheet keeps its source form.
pub(super) fn patch_sheet_layout(
    bytes: &[u8],
    source: &PartPath,
    changes: &LayoutChanges,
    limits: WriteLimits,
) -> Result<Vec<u8>, XlsxWriteError> {
    let mut xml = configured_reader(bytes, limits);
    let mut writer = Writer::new(Cursor::new(Vec::new()));
    let mut buffer = Vec::new();
    let mut depth = 0_u64;
    let mut source_columns = Vec::<ColumnSpan>::new();
    let mut cols_name = None::<String>;
    let mut in_cols = false;
    let mut wrote_cols = changes.columns.is_empty();
    let mut sheet_data = None::<String>;
    let mut standard_width = StandardWidth::default();
    let mut pending_rows = changes
        .rows
        .iter()
        .filter(|(_, change)| !row_attributes(**change).is_empty())
        .map(|(row, change)| (*row, *change))
        .collect::<BTreeMap<_, _>>();
    loop {
        let event =
            read_event(&mut xml, &mut buffer).map_err(|error| invalid_xml(source, error))?;
        match event {
            Event::Start(element) => {
                depth = depth.saturating_add(1);
                enforce_depth(depth, limits, source)?;
                let name = element.local_name().as_ref().to_owned();
                if depth == 2 && name == "sheetFormatPr" {
                    standard_width = StandardWidth::of(&element);
                    write_event(
                        &mut writer,
                        Event::Start(outline_levels(&element, changes, source)?),
                        source,
                    )?;
                } else if depth == 2 && name == "cols" && !changes.columns.is_empty() {
                    in_cols = true;
                    cols_name = Some(element.name().as_ref().to_owned());
                } else if in_cols {
                    if depth == 3 && name == "col" {
                        source_columns.push(column_span(&element, source)?);
                    }
                } else if depth == 2 && name == "sheetData" {
                    if !wrote_cols {
                        write_columns(
                            &mut writer,
                            &element,
                            cols_name.as_deref(),
                            &source_columns,
                            changes,
                            &standard_width,
                            source,
                        )?;
                        wrote_cols = true;
                    }
                    sheet_data = Some(element.name().as_ref().to_owned());
                    write_event(&mut writer, Event::Start(element.into_owned()), source)?;
                } else if depth == 3 && sheet_data.is_some() && name == "row" {
                    let row = row_number(&element, source)?;
                    write_pending_rows(&mut writer, &mut pending_rows, row, &element, source)?;
                    write_event(
                        &mut writer,
                        Event::Start(patch_row(&element, row, changes, source)?),
                        source,
                    )?;
                } else {
                    write_event(&mut writer, Event::Start(element.into_owned()), source)?;
                }
            }
            Event::Empty(element) => {
                enforce_depth(depth.saturating_add(1), limits, source)?;
                let name = element.local_name().as_ref().to_owned();
                if depth + 1 == 2 && name == "sheetFormatPr" {
                    standard_width = StandardWidth::of(&element);
                    write_event(
                        &mut writer,
                        Event::Empty(outline_levels(&element, changes, source)?),
                        source,
                    )?;
                } else if depth + 1 == 2 && name == "cols" && !changes.columns.is_empty() {
                    cols_name = Some(element.name().as_ref().to_owned());
                } else if in_cols {
                    if depth + 1 == 3 && name == "col" {
                        source_columns.push(column_span(&element, source)?);
                    }
                } else if depth + 1 == 2 && name == "sheetData" {
                    if !wrote_cols {
                        write_columns(
                            &mut writer,
                            &element,
                            cols_name.as_deref(),
                            &source_columns,
                            changes,
                            &standard_width,
                            source,
                        )?;
                        wrote_cols = true;
                    }
                    let qualified = element.name().as_ref().to_owned();
                    if pending_rows.is_empty() {
                        write_event(&mut writer, Event::Empty(element.into_owned()), source)?;
                    } else {
                        write_event(&mut writer, Event::Start(element.into_owned()), source)?;
                        write_pending_rows(
                            &mut writer,
                            &mut pending_rows,
                            u32::MAX,
                            &BytesStart::new(qualified_sibling(&qualified, "row")),
                            source,
                        )?;
                        write_event(
                            &mut writer,
                            Event::End(BytesEnd::new(qualified.as_str())),
                            source,
                        )?;
                    }
                    sheet_data = Some(qualified);
                } else if depth + 1 == 3 && sheet_data.is_some() && name == "row" {
                    let row = row_number(&element, source)?;
                    write_pending_rows(&mut writer, &mut pending_rows, row, &element, source)?;
                    write_event(
                        &mut writer,
                        Event::Empty(patch_row(&element, row, changes, source)?),
                        source,
                    )?;
                } else {
                    write_event(&mut writer, Event::Empty(element.into_owned()), source)?;
                }
            }
            Event::End(element) => {
                if in_cols {
                    if depth == 2 {
                        in_cols = false;
                    }
                } else if depth == 2 && element.local_name().as_ref() == "sheetData" {
                    let row_name = qualified_sibling(element.name().as_ref(), "row");
                    write_pending_rows(
                        &mut writer,
                        &mut pending_rows,
                        u32::MAX,
                        &BytesStart::new(row_name),
                        source,
                    )?;
                    write_event(&mut writer, Event::End(element.into_owned()), source)?;
                } else {
                    write_event(&mut writer, Event::End(element.into_owned()), source)?;
                }
                depth = depth.saturating_sub(1);
            }
            Event::Eof => break,
            other => {
                if !in_cols {
                    write_event(&mut writer, other.into_owned(), source)?;
                }
            }
        }
        buffer.clear();
    }
    if sheet_data.is_none() {
        return Err(XlsxWriteError::new(XlsxWriteErrorCode::InvalidGeneratedXml)
            .with_detail(DETAIL_MISSING_SHEET_DATA)
            .at_source(source.source_id()));
    }
    let output = writer.into_inner().into_inner();
    if output.len() as u64 > limits.max_rewritten_xml_bytes() {
        return Err(resource_error(
            source,
            DETAIL_XML_BYTES,
            output.len() as u64,
            limits.max_rewritten_xml_bytes(),
        ));
    }
    Ok(output)
}

/// Writes the patched `<cols>` before `<sheetData>`, the position the schema gives it.
fn write_columns(
    writer: &mut Writer<Cursor<Vec<u8>>>,
    sheet_data: &BytesStart<'_>,
    cols_name: Option<&str>,
    source_columns: &[ColumnSpan],
    changes: &LayoutChanges,
    standard_width: &StandardWidth,
    source: &PartPath,
) -> Result<(), XlsxWriteError> {
    let columns = patched_columns(source_columns, changes, standard_width);
    if columns.is_empty() {
        return Ok(());
    }
    let cols = cols_name
        .map(str::to_owned)
        .unwrap_or_else(|| qualified_sibling(sheet_data.name().as_ref(), "cols"));
    let col = qualified_sibling(&cols, "col");
    write_event(writer, Event::Start(BytesStart::new(cols.as_str())), source)?;
    for span in columns {
        let mut element = BytesStart::new(col.as_str());
        let min = span.min.to_string();
        let max = span.max.to_string();
        element.push_attribute(("min", min.as_str()));
        element.push_attribute(("max", max.as_str()));
        for (key, value) in &span.attributes {
            element.push_attribute((key.as_str(), value.as_str()));
        }
        write_event(writer, Event::Empty(element), source)?;
    }
    write_event(writer, Event::End(BytesEnd::new(cols.as_str())), source)
}

/// The width a column without its own shows, from the worksheet's `sheetFormatPr`.
#[derive(Debug, Default)]
struct StandardWidth {
    declared: Option<f64>,
    base: Option<u32>,
}

impl StandardWidth {
    fn of(element: &BytesStart<'_>) -> Self {
        let attribute = |name: &str| {
            element
                .try_get_attribute(name)
                .ok()
                .flatten()
                .map(|value| value.value.into_owned())
        };
        Self {
            declared: attribute("defaultColWidth").and_then(|value| value.parse().ok()),
            base: attribute("baseColWidth").and_then(|value| value.parse().ok()),
        }
    }

    /// Returns the `width` of a `<col>` that keeps the standard width. Excel reads a `<col>`
    /// without `width` as zero wide, hiding the column (Excel 16.114, excel-measure I), so a span
    /// kept for its style or other attributes needs one; the reader reads it back as no width.
    fn text(&self) -> String {
        standard_column_width(self.declared, self.base).to_string()
    }
}

/// Splits the source spans at the changed columns, sets or clears their width, and adds spans for
/// changed columns no source span covers. A span whose width is cleared but that keeps other
/// attributes, such as a style, takes the standard width.
fn patched_columns(
    source_columns: &[ColumnSpan],
    changes: &LayoutChanges,
    standard_width: &StandardWidth,
) -> Vec<ColumnSpan> {
    let mut boundaries = source_columns
        .iter()
        .flat_map(|span| [span.min, span.max.saturating_add(1)])
        .chain(
            changes
                .columns
                .iter()
                .flat_map(|(first, last, _)| [*first, last.saturating_add(1)]),
        )
        .collect::<Vec<_>>();
    boundaries.sort_unstable();
    boundaries.dedup();
    let mut spans = Vec::<ColumnSpan>::new();
    for pair in boundaries.windows(2) {
        let (min, max) = (pair[0], pair[1] - 1);
        let source_span = source_columns
            .iter()
            .rev()
            .find(|span| span.min <= min && max <= span.max);
        let mut attributes = source_span.map_or_else(Vec::new, |span| span.attributes.clone());
        let change = changes.column_change(min);
        if change.is_none() && source_span.is_none() {
            continue;
        }
        if let Some(change) = change {
            match change.size {
                Some(Some(width)) => {
                    attributes.retain(|(key, _)| key != "width" && key != "customWidth");
                    attributes.push(("width".to_owned(), width.to_string()));
                    attributes.push(("customWidth".to_owned(), "1".to_owned()));
                }
                Some(None) => {
                    attributes.retain(|(key, _)| key != "width" && key != "customWidth");
                }
                None => {}
            }
            apply_line_flags(&mut attributes, change);
            if !attributes.is_empty() && !attributes.iter().any(|(key, _)| key == "width") {
                attributes.push(("width".to_owned(), standard_width.text()));
            }
        }
        if attributes.is_empty() {
            continue;
        }
        match spans.last_mut() {
            Some(previous) if previous.max + 1 == min && previous.attributes == attributes => {
                previous.max = max;
            }
            _ => spans.push(ColumnSpan {
                min,
                max,
                attributes,
            }),
        }
    }
    spans
}

/// Writes the rows that gain a height, a hidden flag, or an outline and precede `before`, which
/// hold no cell.
fn write_pending_rows(
    writer: &mut Writer<Cursor<Vec<u8>>>,
    pending: &mut BTreeMap<u32, LineChange>,
    before: u32,
    row_template: &BytesStart<'_>,
    source: &PartPath,
) -> Result<(), XlsxWriteError> {
    let name = row_template.name().as_ref().to_owned();
    while let Some((&row, &change)) = pending.first_key_value() {
        if row >= before {
            if row == before {
                pending.remove(&row);
            }
            break;
        }
        pending.remove(&row);
        let mut element = BytesStart::new(name.as_str());
        let number = row.to_string();
        element.push_attribute(("r", number.as_str()));
        for (key, value) in &row_attributes(change) {
            element.push_attribute((key.as_str(), value.as_str()));
        }
        write_event(writer, Event::Empty(element), source)?;
    }
    Ok(())
}

/// The attributes a row element holds for what a change sets on it.
fn row_attributes(change: LineChange) -> Vec<(String, String)> {
    let mut attributes = Vec::new();
    if let Some(Some(height)) = change.size {
        attributes.push(("ht".to_owned(), height.to_string()));
        attributes.push(("customHeight".to_owned(), "1".to_owned()));
    }
    apply_line_flags(&mut attributes, change);
    attributes
}

/// Replaces the `hidden`, `outlineLevel`, and `collapsed` attributes a change sets.
fn apply_line_flags(attributes: &mut Vec<(String, String)>, change: LineChange) {
    if let Some(hidden) = change.hidden {
        attributes.retain(|(key, _)| key != "hidden");
        if hidden {
            attributes.push(("hidden".to_owned(), "1".to_owned()));
        }
    }
    if let Some(outline) = change.outline {
        attributes.retain(|(key, _)| key != "outlineLevel" && key != "collapsed");
        if outline.level() > 0 {
            attributes.push(("outlineLevel".to_owned(), outline.level().to_string()));
        }
        if outline.collapsed() {
            attributes.push(("collapsed".to_owned(), "1".to_owned()));
        }
    }
}

fn patch_row(
    element: &BytesStart<'_>,
    row: u32,
    changes: &LayoutChanges,
    source: &PartPath,
) -> Result<BytesStart<'static>, XlsxWriteError> {
    let Some(change) = changes.rows.get(&row) else {
        return Ok(element.clone().into_owned());
    };
    let mut kept = Vec::new();
    for attribute in element.attributes().with_checks(true) {
        let attribute = attribute.map_err(|error| invalid_xml(source, error))?;
        let key = attribute.key.as_ref();
        let replaced = match key {
            "ht" | "customHeight" => change.size.is_some(),
            "hidden" => change.hidden.is_some(),
            "outlineLevel" | "collapsed" => change.outline.is_some(),
            _ => false,
        };
        if !replaced {
            let value = attribute
                .normalized_value(XmlVersion::Implicit1_0)
                .map_err(|error| invalid_xml(source, error))?
                .into_owned();
            kept.push((key.to_owned(), value));
        }
    }
    kept.extend(row_attributes(LineChange {
        hidden: None,
        outline: None,
        ..*change
    }));
    apply_line_flags(&mut kept, *change);
    let mut patched = BytesStart::new(element.name().as_ref().to_owned());
    for (key, value) in &kept {
        patched.push_attribute((key.as_str(), value.as_str()));
    }
    Ok(patched.into_owned())
}

/// Returns `sheetFormatPr` with the deepest outline levels the sheet now has, when they changed.
fn outline_levels(
    element: &BytesStart<'_>,
    changes: &LayoutChanges,
    source: &PartPath,
) -> Result<BytesStart<'static>, XlsxWriteError> {
    let Some((rows, columns)) = changes.outline_levels else {
        return Ok(element.clone().into_owned());
    };
    let mut patched = BytesStart::new(element.name().as_ref().to_owned());
    for attribute in element.attributes().with_checks(true) {
        let attribute = attribute.map_err(|error| invalid_xml(source, error))?;
        if !matches!(
            attribute.key.as_ref(),
            "outlineLevelRow" | "outlineLevelCol"
        ) {
            patched.push_attribute(attribute);
        }
    }
    for (key, level) in [("outlineLevelRow", rows), ("outlineLevelCol", columns)] {
        if level > 0 {
            patched.push_attribute((key, level.to_string().as_str()));
        }
    }
    Ok(patched.into_owned())
}

fn column_span(element: &BytesStart<'_>, source: &PartPath) -> Result<ColumnSpan, XlsxWriteError> {
    let mut min = None;
    let mut max = None;
    let mut attributes = Vec::new();
    for attribute in element.attributes().with_checks(true) {
        let attribute = attribute.map_err(|error| invalid_xml(source, error))?;
        let value = attribute
            .normalized_value(XmlVersion::Implicit1_0)
            .map_err(|error| invalid_xml(source, error))?
            .into_owned();
        match attribute.key.as_ref() {
            "min" => min = value.parse::<u32>().ok(),
            "max" => max = value.parse::<u32>().ok(),
            key => attributes.push((key.to_owned(), value)),
        }
    }
    match (min, max) {
        (Some(min), Some(max)) if min <= max => Ok(ColumnSpan {
            min,
            max,
            attributes,
        }),
        _ => Err(XlsxWriteError::new(XlsxWriteErrorCode::InvalidGeneratedXml)
            .with_detail(DETAIL_COLUMN_SPAN)
            .at_source(source.source_id())),
    }
}

fn row_number(element: &BytesStart<'_>, source: &PartPath) -> Result<u32, XlsxWriteError> {
    for attribute in element.attributes().with_checks(true) {
        let attribute = attribute.map_err(|error| invalid_xml(source, error))?;
        if attribute.key.as_ref() == "r" {
            return attribute
                .normalized_value(XmlVersion::Implicit1_0)
                .map_err(|error| invalid_xml(source, error))?
                .parse::<u32>()
                .map_err(|error| invalid_xml(source, error));
        }
    }
    Err(XlsxWriteError::new(XlsxWriteErrorCode::InvalidGeneratedXml)
        .with_detail(DETAIL_ROW_NUMBER)
        .at_source(source.source_id()))
}

/// Returns `local_name` qualified with the prefix of `template`.
fn qualified_sibling(template: &str, local_name: &str) -> String {
    let prefix = template.rfind(':').map_or("", |index| &template[..=index]);
    format!("{prefix}{local_name}")
}

fn configured_reader(bytes: &[u8], limits: WriteLimits) -> NsReader<&[u8]> {
    let mut reader = namespace_reader(bytes, limits.max_xml_depth());
    reader.config_mut().check_end_names = true;
    reader.config_mut().allow_unmatched_ends = false;
    reader.config_mut().expand_empty_elements = false;
    reader.config_mut().trim_text(false);
    reader
}

fn enforce_depth(depth: u64, limits: WriteLimits, source: &PartPath) -> Result<(), XlsxWriteError> {
    if depth > limits.max_xml_depth() {
        return Err(resource_error(
            source,
            DETAIL_XML_DEPTH,
            depth,
            limits.max_xml_depth(),
        ));
    }
    Ok(())
}

fn write_event<'a>(
    writer: &mut Writer<Cursor<Vec<u8>>>,
    event: Event<'a>,
    source: &PartPath,
) -> Result<(), XlsxWriteError> {
    writer
        .write_event(event)
        .map_err(|error| invalid_xml(source, error))
}

fn invalid_xml(
    source: &PartPath,
    cause: impl std::error::Error + Send + Sync + 'static,
) -> XlsxWriteError {
    XlsxWriteError::new(XlsxWriteErrorCode::InvalidGeneratedXml)
        .at_source(source.source_id())
        .with_cause(cause)
}

fn resource_error(
    source: &PartPath,
    name: &'static str,
    actual: u64,
    maximum: u64,
) -> XlsxWriteError {
    XlsxWriteError::new(XlsxWriteErrorCode::ResourceLimitExceeded)
        .with_detail(format!("{name}: {actual} > {maximum}"))
        .at_source(source.source_id())
}
