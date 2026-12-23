//! Writes worksheet hyperlinks: the `<hyperlinks>` of a generated worksheet with the
//! relationships of its external targets, and the patch that matches a preserved worksheet's
//! `<hyperlinks>` to the draft's.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;

use quick_xml::events::{BytesEnd, BytesStart, Event};
use quick_xml::name::ResolveResult;
use quick_xml::reader::NsReader;
use quick_xml::{Writer, XmlVersion};

use super::grid_worksheet::parse_range;
use super::package_additions::{NewRelationship, RelationshipIdAllocator};
use super::serialization::escape_xstring_attribute;
use super::table_patch::range_text;
use super::{WriteLimits, XlsxWriteError, XlsxWriteErrorCode};
use crate::xlsx::package::relationship_type::is_hyperlink;
use crate::xlsx::package::{PartPath, RelationshipTarget, parse_relationships};
use crate::xlsx::xml::{
    DOCUMENT_RELATIONSHIPS_STRICT, DOCUMENT_RELATIONSHIPS_TRANSITIONAL, namespace_reader,
    read_event,
};
use crate::xlsx::xstring::{decode_xstring, encode_xstring};
use crate::{Hyperlink, ReadLimits, Sheet};

pub(super) const HYPERLINK_RELATIONSHIP: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink";
const RELATIONSHIPS_NAMESPACE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const DETAIL_XML_BYTES: &str = "max_rewritten_xml_bytes";

/// Worksheet elements that follow `<hyperlinks>` in CT_Worksheet order, before one of which a
/// new list is inserted.
const AFTER_HYPERLINKS: &[&str] = &[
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

/// The relationship ID a generated worksheet gives the hyperlink at `index` of its sheet.
fn generated_relationship_id(index: usize) -> String {
    format!("rIdCellRuneLink{}", index + 1)
}

/// Returns whether a generated worksheet of `sheet` references relationships for its hyperlinks.
pub(super) fn has_external_hyperlinks(sheet: &Sheet) -> bool {
    sheet
        .hyperlinks()
        .iter()
        .any(|hyperlink| hyperlink.target().is_some())
}

/// Returns the relationships a generated worksheet of `sheet` holds for its external hyperlinks.
pub(super) fn generated_relationships(sheet: &Sheet) -> Vec<NewRelationship> {
    sheet
        .hyperlinks()
        .iter()
        .enumerate()
        .filter_map(|(index, hyperlink)| {
            Some(NewRelationship {
                id: generated_relationship_id(index),
                kind: HYPERLINK_RELATIONSHIP,
                target: hyperlink.target()?.to_owned(),
                external: true,
            })
        })
        .collect()
}

/// Writes the `<hyperlinks>` of a generated worksheet of `sheet`, whose root binds the `r`
/// prefix when [`has_external_hyperlinks`].
pub(super) fn push_hyperlinks(output: &mut String, sheet: &Sheet) -> Result<(), XlsxWriteError> {
    if sheet.hyperlinks().is_empty() {
        return Ok(());
    }
    output.push_str("<hyperlinks>");
    for (index, hyperlink) in sheet.hyperlinks().iter().enumerate() {
        output.push_str("<hyperlink ref=\"");
        output.push_str(&range_text(hyperlink.range()));
        output.push('"');
        if hyperlink.target().is_some() {
            output.push_str(" r:id=\"");
            output.push_str(&generated_relationship_id(index));
            output.push('"');
        }
        for (name, text) in [
            ("location", hyperlink.location()),
            ("tooltip", hyperlink.tooltip()),
            ("display", hyperlink.display()),
        ] {
            if let Some(text) = text {
                output.push_str(&format!(" {name}=\"{}\"", escape_xstring_attribute(text)?));
            }
        }
        output.push_str("/>");
    }
    output.push_str("</hyperlinks>");
    Ok(())
}

/// What matching a preserved worksheet's hyperlinks to the draft's changes.
pub(super) struct HyperlinkPatch {
    pub(super) worksheet: Vec<u8>,
    /// The relationships of the hyperlinks that left, which no kept hyperlink references.
    pub(super) removed_relationships: BTreeSet<String>,
    /// The relationships of the external hyperlinks added.
    pub(super) added_relationships: Vec<NewRelationship>,
}

/// The worksheet's relationship part and its bytes, when it has one.
pub(super) struct WorksheetRelationships<'a> {
    pub(super) part: PartPath,
    pub(super) bytes: Option<&'a [u8]>,
}

/// Matches the `<hyperlink>` elements of `bytes`, a preserved worksheet of `sheet`, to the
/// draft's hyperlinks: each element whose hyperlink the draft still holds stays as it is, as does
/// one whose reference the reader did not model; the others leave, and the draft's remaining
/// hyperlinks are added after the kept ones, an external one with a new relationship. Returns
/// `None` when the worksheet already holds the draft's hyperlinks.
pub(super) fn patch_hyperlinks(
    bytes: &[u8],
    part: &PartPath,
    relationships: &WorksheetRelationships<'_>,
    sheet: &Sheet,
    (read_limits, limits): (ReadLimits, WriteLimits),
) -> Result<Option<HyperlinkPatch>, XlsxWriteError> {
    let targets = match relationships.bytes {
        Some(bytes) => parse_relationships(bytes, &relationships.part, Some(part), read_limits)
            .map_err(|error| invalid_xml(&relationships.part, error))?
            .into_iter()
            .filter(|relationship| is_hyperlink(&relationship.kind))
            .filter_map(|relationship| match relationship.target {
                RelationshipTarget::External(target) => Some((relationship.id, target)),
                RelationshipTarget::Internal(_) => None,
            })
            .collect::<BTreeMap<_, _>>(),
        None => BTreeMap::new(),
    };

    // Decide which elements stay.
    let mut remaining = sheet.hyperlinks().to_vec();
    let mut keeps = Vec::new();
    let (mut kept_ids, mut dropped_ids) = (BTreeSet::new(), BTreeSet::new());
    visit_hyperlinks(bytes, part, limits, |xml, element| {
        let (id, modeled) = modeled_hyperlink(xml, element, &targets);
        let keep = match modeled {
            Some(hyperlink) => match remaining.iter().position(|wanted| *wanted == hyperlink) {
                Some(index) => {
                    remaining.remove(index);
                    true
                }
                None => false,
            },
            None => true,
        };
        if keep {
            kept_ids.extend(id);
        } else {
            dropped_ids.extend(id);
        }
        keeps.push(keep);
    })?;
    if keeps.iter().all(|keep| *keep) && remaining.is_empty() {
        return Ok(None);
    }

    let mut allocator = RelationshipIdAllocator::from_xml(
        relationships
            .bytes
            .unwrap_or(EMPTY_RELATIONSHIPS.as_bytes()),
        &relationships.part,
        limits,
    )?;
    let mut added_relationships = Vec::new();
    let added = remaining
        .iter()
        .map(|hyperlink| {
            let id = hyperlink.target().map(|target| {
                let id = allocator.allocate("rIdCellRuneLink");
                added_relationships.push(NewRelationship {
                    id: id.clone(),
                    kind: HYPERLINK_RELATIONSHIP,
                    target: target.to_owned(),
                    external: true,
                });
                id
            });
            (hyperlink, id)
        })
        .collect::<Vec<_>>();
    let worksheet = write_hyperlinks(bytes, part, limits, &keeps, &added)?;
    Ok(Some(HyperlinkPatch {
        worksheet,
        removed_relationships: dropped_ids.difference(&kept_ids).cloned().collect(),
        added_relationships,
    }))
}

const EMPTY_RELATIONSHIPS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"></Relationships>"#;

fn configured_reader(bytes: &[u8], limits: WriteLimits) -> NsReader<&[u8]> {
    let mut xml = namespace_reader(bytes, limits.max_xml_depth());
    xml.config_mut().check_end_names = true;
    xml.config_mut().allow_unmatched_ends = false;
    xml.config_mut().expand_empty_elements = false;
    xml.config_mut().trim_text(false);
    xml
}

/// Calls `visit` with each `<hyperlink>` of the worksheet's `<hyperlinks>`, in order.
fn visit_hyperlinks(
    bytes: &[u8],
    part: &PartPath,
    limits: WriteLimits,
    mut visit: impl FnMut(&NsReader<&[u8]>, &BytesStart<'_>),
) -> Result<(), XlsxWriteError> {
    let mut xml = configured_reader(bytes, limits);
    let mut buffer = Vec::new();
    let mut depth = 0_u64;
    let mut inside = false;
    loop {
        let event = read_event(&mut xml, &mut buffer).map_err(|error| invalid_xml(part, error))?;
        match &event {
            Event::Start(element) | Event::Empty(element) => {
                let element_depth = depth + 1;
                if inside && element_depth == 3 && element.local_name().as_ref() == "hyperlink" {
                    visit(&xml, element);
                }
                if matches!(event, Event::Start(_)) {
                    depth = element_depth;
                    if depth == 2 && element.local_name().as_ref() == "hyperlinks" {
                        inside = true;
                    }
                }
            }
            Event::End(_) => {
                if depth == 2 {
                    inside = false;
                }
                depth = depth.saturating_sub(1);
            }
            Event::Eof => break,
            _ => {}
        }
        buffer.clear();
    }
    Ok(())
}

/// Writes the worksheet with the `<hyperlink>` elements `keeps` marks kept, in order, followed by
/// `added`, each new external one naming its new relationship. An emptied `<hyperlinks>` leaves,
/// and a new one is written where CT_Worksheet places it.
fn write_hyperlinks(
    bytes: &[u8],
    part: &PartPath,
    limits: WriteLimits,
    keeps: &[bool],
    added: &[(&Hyperlink, Option<String>)],
) -> Result<Vec<u8>, XlsxWriteError> {
    let mut xml = configured_reader(bytes, limits);
    let mut writer = Writer::new(Cursor::new(Vec::new()));
    let mut buffer = Vec::new();
    let mut depth = 0_u64;
    let mut root_name = String::new();
    let mut written = false;
    let mut visited = 0_usize;
    // The open `<hyperlinks>` with the elements it keeps, and the depth of an element whose
    // content is skipped.
    let mut list = None::<(BytesStart<'static>, Vec<BytesStart<'static>>)>;
    let mut skipped = None::<u64>;
    let keep_next = |visited: &mut usize| {
        let keep = keeps.get(*visited).copied().unwrap_or(true);
        *visited += 1;
        keep
    };
    loop {
        let event = read_event(&mut xml, &mut buffer).map_err(|error| invalid_xml(part, error))?;
        match event {
            Event::Start(element) => {
                depth += 1;
                if skipped.is_some() {
                } else if let Some((_, kept)) = list.as_mut() {
                    if depth == 3
                        && element.local_name().as_ref() == "hyperlink"
                        && keep_next(&mut visited)
                    {
                        kept.push(element.into_owned());
                    }
                    skipped = Some(depth);
                } else if depth == 2 && element.local_name().as_ref() == "hyperlinks" {
                    list = Some((element.into_owned(), Vec::new()));
                } else {
                    if depth == 1 {
                        root_name = element.name().as_ref().to_owned();
                    }
                    if !written
                        && depth == 2
                        && AFTER_HYPERLINKS.contains(&element.local_name().as_ref())
                    {
                        write_list(&mut writer, &root_name, None, added, part)?;
                        written = true;
                    }
                    write_event(&mut writer, Event::Start(element.into_owned()), part)?;
                }
            }
            Event::Empty(element) => {
                let element_depth = depth + 1;
                if skipped.is_some() {
                } else if let Some((_, kept)) = list.as_mut() {
                    if element_depth == 3
                        && element.local_name().as_ref() == "hyperlink"
                        && keep_next(&mut visited)
                    {
                        kept.push(element.into_owned());
                    }
                } else if element_depth == 2 && element.local_name().as_ref() == "hyperlinks" {
                    write_list(
                        &mut writer,
                        &root_name,
                        Some((element.into_owned(), Vec::new())),
                        added,
                        part,
                    )?;
                    written = true;
                } else {
                    if !written
                        && element_depth == 2
                        && AFTER_HYPERLINKS.contains(&element.local_name().as_ref())
                    {
                        write_list(&mut writer, &root_name, None, added, part)?;
                        written = true;
                    }
                    write_event(&mut writer, Event::Empty(element.into_owned()), part)?;
                }
            }
            Event::End(element) => {
                if let Some(skip) = skipped {
                    if depth == skip {
                        skipped = None;
                    }
                } else if depth == 2 && list.is_some() {
                    write_list(&mut writer, &root_name, list.take(), added, part)?;
                    written = true;
                } else {
                    if depth == 1 && !written {
                        write_list(&mut writer, &root_name, None, added, part)?;
                        written = true;
                    }
                    write_event(&mut writer, Event::End(element.into_owned()), part)?;
                }
                depth = depth.saturating_sub(1);
            }
            Event::Eof => break,
            // Text and comments inside the list leave with its layout.
            _ if list.is_some() || skipped.is_some() => {}
            other => write_event(&mut writer, other.into_owned(), part)?,
        }
        buffer.clear();
    }
    let output = writer.into_inner().into_inner();
    if output.len() as u64 > limits.max_rewritten_xml_bytes() {
        return Err(
            XlsxWriteError::new(XlsxWriteErrorCode::ResourceLimitExceeded)
                .with_detail(format!(
                    "{DETAIL_XML_BYTES}: {} > {}",
                    output.len(),
                    limits.max_rewritten_xml_bytes()
                ))
                .at_source(part.source_id()),
        );
    }
    Ok(output)
}

/// Writes `<hyperlinks>` with its kept elements and `added`, or a new list named like the
/// worksheet root's children; a list left empty is not written.
fn write_list(
    writer: &mut Writer<Cursor<Vec<u8>>>,
    root_name: &str,
    list: Option<(BytesStart<'static>, Vec<BytesStart<'static>>)>,
    added: &[(&Hyperlink, Option<String>)],
    part: &PartPath,
) -> Result<(), XlsxWriteError> {
    let root_prefix = root_name
        .rfind(':')
        .map_or("", |index| &root_name[..=index]);
    let (start, kept) = list.unwrap_or_else(|| {
        (
            BytesStart::new(format!("{root_prefix}hyperlinks")),
            Vec::new(),
        )
    });
    if kept.is_empty() && added.is_empty() {
        return Ok(());
    }
    let name = start.name().as_ref().to_owned();
    let prefix = name.rfind(':').map_or("", |index| &name[..=index]);
    let child = format!("{prefix}hyperlink");
    write_event(writer, Event::Start(start.clone()), part)?;
    for element in kept {
        write_event(writer, Event::Empty(element), part)?;
    }
    for (hyperlink, id) in added {
        let mut element = BytesStart::new(child.as_str());
        let reference = range_text(hyperlink.range());
        element.push_attribute(("ref", reference.as_str()));
        if let Some(id) = id {
            element.push_attribute(("xmlns:r", RELATIONSHIPS_NAMESPACE));
            element.push_attribute(("r:id", id.as_str()));
        }
        for (key, text) in [
            ("location", hyperlink.location()),
            ("tooltip", hyperlink.tooltip()),
            ("display", hyperlink.display()),
        ] {
            if let Some(text) = text {
                element.push_attribute((key, encode_xstring(text).as_ref()));
            }
        }
        write_event(writer, Event::Empty(element), part)?;
    }
    write_event(writer, Event::End(BytesEnd::new(name.as_str())), part)
}

/// Returns the relationship ID a `<hyperlink>` names and the hyperlink the reader models from it,
/// or `None` for one whose reference does not parse.
fn modeled_hyperlink(
    xml: &NsReader<&[u8]>,
    element: &BytesStart<'_>,
    targets: &BTreeMap<Box<str>, Box<str>>,
) -> (Option<String>, Option<Hyperlink>) {
    let mut reference = None;
    let mut id = None::<String>;
    let mut texts = BTreeMap::<&str, Box<str>>::new();
    for attribute in element.attributes().flatten() {
        let Ok(value) = attribute.normalized_value(XmlVersion::Implicit1_0) else {
            continue;
        };
        let (namespace, local_name) = xml.resolver().resolve_attribute(attribute.key);
        match namespace {
            ResolveResult::Bound(namespace)
                if matches!(
                    namespace.as_ref(),
                    DOCUMENT_RELATIONSHIPS_TRANSITIONAL | DOCUMENT_RELATIONSHIPS_STRICT
                ) && local_name.as_ref() == "id" =>
            {
                id = Some(value.into_owned());
            }
            ResolveResult::Unbound => match local_name.as_ref() {
                "ref" => reference = parse_range(&value),
                "location" => {
                    texts.insert("location", decode_xstring(&value).into());
                }
                "display" => {
                    texts.insert("display", decode_xstring(&value).into());
                }
                "tooltip" => {
                    texts.insert("tooltip", decode_xstring(&value).into());
                }
                _ => {}
            },
            _ => {}
        }
    }
    let modeled = reference.map(|range| {
        Hyperlink::from_xlsx(
            range,
            id.is_some(),
            id.as_deref().and_then(|id| targets.get(id).cloned()),
            texts.remove("location"),
            [texts.remove("display"), texts.remove("tooltip")],
        )
    });
    (id, modeled)
}

fn write_event(
    writer: &mut Writer<Cursor<Vec<u8>>>,
    event: Event<'_>,
    part: &PartPath,
) -> Result<(), XlsxWriteError> {
    writer
        .write_event(event)
        .map_err(|error| invalid_xml(part, error))
}

fn invalid_xml(
    part: &PartPath,
    cause: impl std::error::Error + Send + Sync + 'static,
) -> XlsxWriteError {
    XlsxWriteError::new(XlsxWriteErrorCode::InvalidGeneratedXml)
        .at_source(part.source_id())
        .with_cause(cause)
}
