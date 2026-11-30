//! Writes a worksheet's tab color into its `<sheetPr>`, the worksheet's first child, where
//! `tabColor` is the first child in turn (`tabColor`, `outlinePr`, `pageSetUpPr`).

use std::io::{Cursor, Write as _};

use quick_xml::Writer;
use quick_xml::events::{BytesEnd, BytesStart, Event};
use quick_xml::reader::NsReader;

use super::format_xml::color_xml;
use super::{WriteLimits, XlsxWriteError, XlsxWriteErrorCode};
use crate::Color;
use crate::xlsx::package::PartPath;
use crate::xlsx::xml::{namespace_reader, read_event};

const DETAIL_XML_DEPTH: &str = "max_xml_depth";
const DETAIL_XML_BYTES: &str = "max_rewritten_xml_bytes";
const DETAIL_WORKSHEET_ROOT: &str = "worksheet root was not found while patching the tab color";

/// Returns the worksheet `bytes` with the tab color `color`, or none, keeping every other byte.
pub(crate) fn patch_tab_color(
    bytes: &[u8],
    source: &PartPath,
    color: Option<Color>,
    limits: WriteLimits,
) -> Result<Vec<u8>, XlsxWriteError> {
    enforce_bytes(bytes.len(), limits, source)?;
    let mut xml = configured_reader(bytes, limits);
    let mut writer = Writer::new(Cursor::new(Vec::new()));
    let mut buffer = Vec::new();
    let mut depth = 0_u64;
    let mut root_name = None::<String>;
    // Whether the worksheet's first child has been reached, and the depth of a `<sheetPr>` open.
    let mut past_first_child = false;
    let mut properties_depth = None::<u64>;
    let mut skipped_depth = None::<u64>;
    loop {
        let event =
            read_event(&mut xml, &mut buffer).map_err(|error| invalid_xml(source, error))?;
        match event {
            Event::Start(element) => {
                depth = depth.saturating_add(1);
                enforce_depth(depth, limits, source)?;
                if skipped_depth.is_some() {
                    buffer.clear();
                    continue;
                }
                let local = element.local_name();
                let local = local.as_ref();
                if depth == 1 && local == "worksheet" {
                    root_name = Some(element.name().as_ref().to_owned());
                    write_event(&mut writer, Event::Start(element.into_owned()), source)?;
                } else if depth == 2 && !past_first_child {
                    past_first_child = true;
                    if local == "sheetPr" {
                        properties_depth = Some(depth);
                        let name = element.name().as_ref().to_owned();
                        write_event(&mut writer, Event::Start(element.into_owned()), source)?;
                        write_tab_color(&mut writer, &name, color, source)?;
                    } else {
                        write_properties(&mut writer, root_name.as_deref(), color, source)?;
                        write_event(&mut writer, Event::Start(element.into_owned()), source)?;
                    }
                } else if properties_depth.is_some_and(|parent| depth == parent + 1)
                    && local == "tabColor"
                {
                    skipped_depth = Some(depth);
                } else {
                    write_event(&mut writer, Event::Start(element.into_owned()), source)?;
                }
            }
            Event::Empty(element) => {
                enforce_depth(depth.saturating_add(1), limits, source)?;
                if skipped_depth.is_some() {
                    buffer.clear();
                    continue;
                }
                let local = element.local_name();
                let local = local.as_ref();
                if depth == 1 && !past_first_child {
                    past_first_child = true;
                    if local == "sheetPr" && color.is_some() {
                        let name = element.name().as_ref().to_owned();
                        write_event(&mut writer, Event::Start(element.into_owned()), source)?;
                        write_tab_color(&mut writer, &name, color, source)?;
                        write_event(&mut writer, Event::End(BytesEnd::new(name)), source)?;
                    } else {
                        if local != "sheetPr" {
                            write_properties(&mut writer, root_name.as_deref(), color, source)?;
                        }
                        write_event(&mut writer, Event::Empty(element.into_owned()), source)?;
                    }
                } else if properties_depth.is_some_and(|parent| depth == parent)
                    && local == "tabColor"
                {
                } else {
                    write_event(&mut writer, Event::Empty(element.into_owned()), source)?;
                }
            }
            Event::End(element) => {
                if skipped_depth == Some(depth) {
                    skipped_depth = None;
                } else if skipped_depth.is_none() {
                    if depth == 1 && !past_first_child {
                        past_first_child = true;
                        write_properties(&mut writer, root_name.as_deref(), color, source)?;
                    }
                    if properties_depth == Some(depth) {
                        properties_depth = None;
                    }
                    write_event(&mut writer, Event::End(element.into_owned()), source)?;
                }
                depth = depth.saturating_sub(1);
            }
            Event::Eof => break,
            other if skipped_depth.is_none() => {
                write_event(&mut writer, other.into_owned(), source)?;
            }
            _ => {}
        }
        buffer.clear();
    }
    if root_name.is_none() {
        return Err(XlsxWriteError::new(XlsxWriteErrorCode::InvalidGeneratedXml)
            .with_detail(DETAIL_WORKSHEET_ROOT)
            .at_source(source.source_id()));
    }
    let output = writer.into_inner().into_inner();
    enforce_bytes(output.len(), limits, source)?;
    Ok(output)
}

/// Writes a `<sheetPr>` holding only the tab color, before the worksheet's first child.
fn write_properties(
    writer: &mut Writer<Cursor<Vec<u8>>>,
    root_name: Option<&str>,
    color: Option<Color>,
    source: &PartPath,
) -> Result<(), XlsxWriteError> {
    if color.is_none() {
        return Ok(());
    }
    let name = qualified_sibling_name(root_name.unwrap_or("worksheet"), "sheetPr");
    write_event(writer, Event::Start(BytesStart::new(name.as_str())), source)?;
    write_tab_color(writer, &name, color, source)?;
    write_event(writer, Event::End(BytesEnd::new(name)), source)
}

fn write_tab_color(
    writer: &mut Writer<Cursor<Vec<u8>>>,
    sibling: &str,
    color: Option<Color>,
    source: &PartPath,
) -> Result<(), XlsxWriteError> {
    let Some(color) = color else {
        return Ok(());
    };
    let prefix = sibling.rfind(':').map_or("", |index| &sibling[..=index]);
    writer
        .get_mut()
        .write_all(color_xml(prefix, "tabColor", color).as_bytes())
        .map_err(|error| invalid_xml(source, error))
}

fn configured_reader(bytes: &[u8], limits: WriteLimits) -> NsReader<&[u8]> {
    let mut reader = namespace_reader(bytes, limits.max_xml_depth());
    reader.config_mut().check_end_names = true;
    reader.config_mut().allow_unmatched_ends = false;
    reader.config_mut().expand_empty_elements = false;
    reader.config_mut().trim_text(false);
    reader
}

fn qualified_sibling_name(template: &str, local_name: &str) -> String {
    let prefix = template.rfind(':').map_or("", |index| &template[..=index]);
    format!("{prefix}{local_name}")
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
    use super::patch_tab_color;
    use crate::xlsx::package::PartPath;
    use crate::{Color, WriteLimits};

    fn patched(xml: &str, color: Option<Color>) -> String {
        let source = PartPath::from_archive_name(b"xl/worksheets/sheet1.xml").expect("part");
        String::from_utf8(
            patch_tab_color(xml.as_bytes(), &source, color, WriteLimits::default()).expect("patch"),
        )
        .expect("UTF-8")
    }

    #[test]
    fn sets_replaces_and_removes_the_tab_color_as_the_first_property() {
        let red = Some(Color::argb(0xFFFF_0000));
        for (source, color, expected) in [
            (
                r#"<worksheet a="1"><dimension ref="A1"/><sheetData/></worksheet>"#,
                red,
                r#"<worksheet a="1"><sheetPr><tabColor rgb="FFFF0000"/></sheetPr><dimension ref="A1"/><sheetData/></worksheet>"#,
            ),
            (
                r#"<x:worksheet xmlns:x="m"><x:sheetPr codeName="S"><x:tabColor theme="3"/><x:outlinePr summaryBelow="0"/></x:sheetPr><x:sheetData/></x:worksheet>"#,
                red,
                r#"<x:worksheet xmlns:x="m"><x:sheetPr codeName="S"><x:tabColor rgb="FFFF0000"/><x:outlinePr summaryBelow="0"/></x:sheetPr><x:sheetData/></x:worksheet>"#,
            ),
            (
                r#"<worksheet><sheetPr codeName="S"/><sheetData/></worksheet>"#,
                red,
                r#"<worksheet><sheetPr codeName="S"><tabColor rgb="FFFF0000"/></sheetPr><sheetData/></worksheet>"#,
            ),
            (
                r#"<worksheet><sheetPr><tabColor rgb="FF00FF00"/><pageSetUpPr fitToPage="1"/></sheetPr><sheetData/></worksheet>"#,
                None,
                r#"<worksheet><sheetPr><pageSetUpPr fitToPage="1"/></sheetPr><sheetData/></worksheet>"#,
            ),
            (
                r#"<worksheet><sheetData/></worksheet>"#,
                None,
                r#"<worksheet><sheetData/></worksheet>"#,
            ),
        ] {
            assert_eq!(patched(source, color), expected, "{source}");
        }
    }
}
