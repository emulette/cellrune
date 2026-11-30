//! Rewrites a worksheet's `<mergeCells>` for the merges and unmerges made outside structural
//! edits.

use std::io::Cursor;

use quick_xml::Writer;
use quick_xml::events::{BytesEnd, BytesStart, Event};

use super::grid_worksheet::parse_range;
use super::table_patch::{patch_attributes, range_text};
use super::{WriteLimits, XlsxWriteError, XlsxWriteErrorCode};
use crate::CellRange;
use crate::xlsx::package::PartPath;
use crate::xlsx::xml::{namespace_reader, read_event};

const DETAIL_XML_DEPTH: &str = "max_xml_depth";
const DETAIL_XML_BYTES: &str = "max_rewritten_xml_bytes";

/// Worksheet elements that follow `<mergeCells>` in CT_Worksheet order, before one of which a
/// new list is inserted.
const AFTER_MERGE_CELLS: &[&str] = &[
    "phoneticPr",
    "conditionalFormatting",
    "dataValidations",
    "hyperlinks",
    "printOptions",
    "pageMargins",
    "pageSetup",
    "headerFooter",
    "rowBreaks",
    "colBreaks",
    "customProperties",
    "cellWatches",
    "ignoredErrors",
    "smartTags",
    "drawing",
    "legacyDrawing",
    "legacyDrawingHF",
    "drawingHF",
    "picture",
    "oleObjects",
    "controls",
    "webPublishItems",
    "tableParts",
    "extLst",
];

/// Rewrites the worksheet's merged ranges from `original`, the merges the part holds, to
/// `merged`: a `<mergeCell>` of a range `merged` lacks leaves, one the reader did not model
/// stays as it is, a new range is added at the end, and the count follows. An emptied list
/// leaves, and a new one is written where CT_Worksheet places it. Every other element passes
/// through.
pub(crate) fn rewrite_merge_cells(
    source_bytes: &[u8],
    source: &PartPath,
    original: &[CellRange],
    merged: &[CellRange],
    limits: WriteLimits,
) -> Result<Vec<u8>, XlsxWriteError> {
    enforce_bytes(source_bytes.len(), limits, source)?;
    let mut xml = namespace_reader(source_bytes, limits.max_xml_depth());
    xml.config_mut().check_end_names = true;
    xml.config_mut().allow_unmatched_ends = false;
    xml.config_mut().expand_empty_elements = false;
    xml.config_mut().trim_text(false);
    let mut writer = Writer::new(Cursor::new(Vec::new()));
    let mut buffer = Vec::new();
    let mut depth = 0_u64;
    let mut root_name = String::new();
    let mut written = false;
    // The open `<mergeCells>` and the `<mergeCell>` elements it keeps.
    let mut list = None::<(BytesStart<'static>, Vec<BytesStart<'static>>)>;
    let added = merged
        .iter()
        .filter(|range| !original.contains(range))
        .copied()
        .collect::<Vec<_>>();
    let keeps = |element: &BytesStart<'_>| -> Result<bool, XlsxWriteError> {
        let range = element
            .try_get_attribute("ref")
            .map_err(|error| invalid_xml(source, error))?
            .and_then(|attribute| parse_range(&attribute.value));
        Ok(range.is_none_or(|range| !original.contains(&range) || merged.contains(&range)))
    };
    loop {
        let event =
            read_event(&mut xml, &mut buffer).map_err(|error| invalid_xml(source, error))?;
        match event {
            Event::Start(element) => {
                depth = depth.saturating_add(1);
                enforce_depth(depth, limits, source)?;
                if depth == 1 {
                    root_name = element.name().as_ref().to_owned();
                }
                if let Some((_, kept)) = list.as_mut() {
                    if depth == 3 && keeps(&element)? {
                        kept.push(element.into_owned());
                    }
                } else if depth == 2 && element.local_name().as_ref() == "mergeCells" {
                    list = Some((element.into_owned(), Vec::new()));
                } else {
                    if !written
                        && depth == 2
                        && AFTER_MERGE_CELLS.contains(&element.local_name().as_ref())
                    {
                        write_list(&mut writer, &root_name, None, &added, source)?;
                        written = true;
                    }
                    write_event(&mut writer, Event::Start(element.into_owned()), source)?;
                }
            }
            Event::Empty(element) => {
                let element_depth = depth.saturating_add(1);
                enforce_depth(element_depth, limits, source)?;
                if let Some((_, kept)) = list.as_mut() {
                    if element_depth == 3 && keeps(&element)? {
                        kept.push(element.into_owned());
                    }
                } else if element_depth == 2 && element.local_name().as_ref() == "mergeCells" {
                    write_list(
                        &mut writer,
                        &root_name,
                        Some((element.into_owned(), Vec::new())),
                        &added,
                        source,
                    )?;
                    written = true;
                } else {
                    if !written
                        && element_depth == 2
                        && AFTER_MERGE_CELLS.contains(&element.local_name().as_ref())
                    {
                        write_list(&mut writer, &root_name, None, &added, source)?;
                        written = true;
                    }
                    write_event(&mut writer, Event::Empty(element.into_owned()), source)?;
                }
            }
            Event::End(element) => {
                if depth == 2 && list.is_some() {
                    write_list(&mut writer, &root_name, list.take(), &added, source)?;
                    written = true;
                } else if list.is_none() {
                    if depth == 1 && !written {
                        write_list(&mut writer, &root_name, None, &added, source)?;
                        written = true;
                    }
                    write_event(&mut writer, Event::End(element.into_owned()), source)?;
                }
                depth = depth.saturating_sub(1);
            }
            Event::Eof => break,
            // Text and comments between the merged ranges leave with the list's layout.
            _ if list.is_some() => {}
            other => write_event(&mut writer, other.into_owned(), source)?,
        }
        buffer.clear();
    }
    let output = writer.into_inner().into_inner();
    enforce_bytes(output.len(), limits, source)?;
    Ok(output)
}

/// Writes the `<mergeCells>` list `list` with `added` after its kept elements, or a new list
/// named like the worksheet root's children when there was none; a list left empty is not
/// written.
fn write_list(
    writer: &mut Writer<Cursor<Vec<u8>>>,
    root_name: &str,
    list: Option<(BytesStart<'static>, Vec<BytesStart<'static>>)>,
    added: &[CellRange],
    source: &PartPath,
) -> Result<(), XlsxWriteError> {
    let prefix = root_name
        .rfind(':')
        .map_or("", |index| &root_name[..=index]);
    let (start, kept) =
        list.unwrap_or_else(|| (BytesStart::new(format!("{prefix}mergeCells")), Vec::new()));
    let count = kept.len() + added.len();
    if count == 0 {
        return Ok(());
    }
    let start = patch_attributes(&start, source, &[("count", Some(count.to_string()))])?;
    let name = start.name().as_ref().to_owned();
    let child_prefix = name.rfind(':').map_or("", |index| &name[..=index]);
    let end = BytesEnd::new(name.clone());
    write_event(writer, Event::Start(start), source)?;
    for element in kept {
        write_event(writer, Event::Empty(element), source)?;
    }
    for range in added {
        let name = format!("{child_prefix}mergeCell");
        let mut element = BytesStart::new(name.as_str());
        let reference = range_text(*range);
        element.push_attribute(("ref", reference.as_str()));
        write_event(writer, Event::Empty(element), source)?;
    }
    write_event(writer, Event::End(end), source)
}

fn write_event(
    writer: &mut Writer<Cursor<Vec<u8>>>,
    event: Event<'_>,
    source: &PartPath,
) -> Result<(), XlsxWriteError> {
    writer
        .write_event(event)
        .map_err(|error| invalid_xml(source, error))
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

fn enforce_bytes(
    actual: usize,
    limits: WriteLimits,
    source: &PartPath,
) -> Result<(), XlsxWriteError> {
    if actual as u64 > limits.max_rewritten_xml_bytes() {
        return Err(resource_error(
            source,
            DETAIL_XML_BYTES,
            actual as u64,
            limits.max_rewritten_xml_bytes(),
        ));
    }
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::rewrite_merge_cells;
    use crate::xlsx::package::PartPath;
    use crate::{CellAddress, CellRange, WriteLimits};

    fn range(a1: &str) -> CellRange {
        let (start, end) = a1.split_once(':').expect("range");
        CellRange::new(
            CellAddress::from_a1(start).expect("start"),
            CellAddress::from_a1(end).expect("end"),
        )
        .expect("range")
    }

    fn rewritten(xml: &str, original: &[&str], merged: &[&str]) -> String {
        let source = PartPath::from_archive_name(b"xl/worksheets/sheet1.xml").expect("part");
        let original = original.iter().map(|a1| range(a1)).collect::<Vec<_>>();
        let merged = merged.iter().map(|a1| range(a1)).collect::<Vec<_>>();
        String::from_utf8(
            rewrite_merge_cells(
                xml.as_bytes(),
                &source,
                &original,
                &merged,
                WriteLimits::default(),
            )
            .expect("rewrite"),
        )
        .expect("UTF-8")
    }

    #[test]
    fn adds_removes_and_keeps_merged_ranges_in_schema_order() {
        for (source, original, merged, expected) in [
            (
                r#"<worksheet><sheetData/><pageMargins left="1"/></worksheet>"#,
                &[][..],
                &["A1:B2"][..],
                r#"<worksheet><sheetData/><mergeCells count="1"><mergeCell ref="A1:B2"/></mergeCells><pageMargins left="1"/></worksheet>"#,
            ),
            (
                r#"<worksheet><sheetData/></worksheet>"#,
                &[],
                &["C3:D3"],
                r#"<worksheet><sheetData/><mergeCells count="1"><mergeCell ref="C3:D3"/></mergeCells></worksheet>"#,
            ),
            (
                r#"<x:worksheet xmlns:x="m"><x:sheetData/><x:mergeCells count="2" y="1"><x:mergeCell ref="A1:B1"/><x:mergeCell ref="A2:A3"/></x:mergeCells></x:worksheet>"#,
                &["A1:B1", "A2:A3"],
                &["A2:A3", "D1:E1"],
                r#"<x:worksheet xmlns:x="m"><x:sheetData/><x:mergeCells y="1" count="2"><x:mergeCell ref="A2:A3"/><x:mergeCell ref="D1:E1"/></x:mergeCells></x:worksheet>"#,
            ),
            (
                r#"<worksheet><sheetData/><mergeCells count="1"><mergeCell ref="A1:B1"/></mergeCells><hyperlinks/></worksheet>"#,
                &["A1:B1"],
                &[],
                r#"<worksheet><sheetData/><hyperlinks/></worksheet>"#,
            ),
        ] {
            assert_eq!(rewritten(source, original, merged), expected, "{source}");
        }
    }
}
