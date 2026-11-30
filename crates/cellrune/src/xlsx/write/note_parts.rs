//! Writes worksheet notes: the comments part with the VML drawing Excel requires to show each
//! note, for generated worksheets, and the patches that match a preserved worksheet's comments
//! part and drawing to the draft's notes.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;

use quick_xml::Writer;
use quick_xml::events::{BytesEnd, BytesStart, BytesText, Event};
use quick_xml::reader::NsReader;

use super::package::PackageReader;
use super::package_additions::{NewRelationship, RelationshipIdAllocator, append_relationships};
use super::serialization::escape_text;
use super::{WriteLimits, XlsxWriteError, XlsxWriteErrorCode};
use crate::xlsx::package::relationship_type::{is_comments, is_vml_drawing};
use crate::xlsx::package::{PartPath, RelationshipTarget, parse_relationships};
use crate::xlsx::reader::comments;
use crate::xlsx::xml::{
    DOCUMENT_RELATIONSHIPS_STRICT, DOCUMENT_RELATIONSHIPS_TRANSITIONAL, namespace_reader,
    read_event,
};
use crate::{CellAddress, Comment, ReadLimits, Sheet};

pub(super) const COMMENTS_RELATIONSHIP: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments";
pub(super) const VML_RELATIONSHIP: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/vmlDrawing";
pub(super) const COMMENTS_CONTENT_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml";
pub(super) const VML_CONTENT_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.vmlDrawing";
pub(super) const VML_EXTENSION: &str = "vml";
/// The relationship IDs a generated worksheet gives its comments part and drawing.
pub(super) const GENERATED_COMMENTS_ID: &str = "rIdCellRuneComments";
pub(super) const GENERATED_DRAWING_ID: &str = "rIdCellRuneNotes";
const RELATIONSHIPS_NAMESPACE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const SPREADSHEET_NAMESPACE: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
/// The shape type Excel's notes take, a text box.
const NOTE_SHAPE_TYPE: &str = "_x0000_t202";
/// Shape IDs a drawing holds per `o:idmap` block.
const SHAPES_PER_BLOCK: u32 = 1024;
const DETAIL_XML_BYTES: &str = "max_rewritten_xml_bytes";
const DETAIL_DRAWING_NAMESPACES: &str =
    "the sheet's VML drawing does not bind the v, o, and x prefixes notes are written with";

/// Worksheet elements that follow `<legacyDrawing>` in CT_Worksheet order.
const AFTER_LEGACY_DRAWING: &[&str] = &[
    "legacyDrawingHF",
    "drawingHF",
    "picture",
    "oleObjects",
    "controls",
    "webPublishItems",
    "tableParts",
    "extLst",
];

/// Returns the notes of `sheet`, its comments that are not threads.
pub(super) fn notes(sheet: &Sheet) -> Vec<&Comment> {
    sheet
        .comments()
        .iter()
        .filter(|comment| !comment.is_thread())
        .collect()
}

/// The parts of the package being written: those replaced, those added, and the new parts'
/// content types.
pub(super) struct PackageParts<'a, 'package> {
    pub(super) reader: &'a mut PackageReader<'package>,
    pub(super) replacements: &'a mut BTreeMap<PartPath, Vec<u8>>,
    pub(super) additions: &'a mut BTreeMap<PartPath, Vec<u8>>,
    pub(super) content_types: &'a mut BTreeMap<PartPath, Cow<'static, str>>,
    /// The next `o:idmap` block a new drawing takes.
    pub(super) next_vml_block: u32,
    /// Whether a new drawing needs the `vml` default content type.
    pub(super) vml_written: bool,
}

impl PackageParts<'_, '_> {
    /// Returns a part as the write leaves it so far, or `None` when there is none.
    fn read(&mut self, part: &PartPath) -> Result<Option<Vec<u8>>, XlsxWriteError> {
        if let Some(bytes) = self
            .replacements
            .get(part)
            .or_else(|| self.additions.get(part))
        {
            return Ok(Some(bytes.clone()));
        }
        if self.reader.contains(part) {
            return Ok(Some(self.reader.read_part(part)?));
        }
        Ok(None)
    }

    /// Writes a part over the one it replaces, or as a new part.
    fn write(&mut self, part: PartPath, bytes: Vec<u8>) {
        if self.additions.contains_key(&part) || !self.reader.contains(&part) {
            self.additions.insert(part, bytes);
        } else {
            self.replacements.insert(part, bytes);
        }
    }

    /// Returns a part beside `worksheet`, at `target` with a number when that is taken.
    fn new_part(
        &self,
        worksheet: &PartPath,
        stem: &str,
        extension: &str,
    ) -> Result<(PartPath, String), XlsxWriteError> {
        for attempt in 1_u32.. {
            let target = format!("{stem}{attempt}.{extension}");
            let part = PartPath::resolve_relationship(Some(worksheet), &target)
                .map_err(|error| invalid_xml(worksheet, error))?;
            if !self.reader.contains(&part) && !self.additions.contains_key(&part) {
                return Ok((part, target));
            }
        }
        unreachable!("an unused part name exists")
    }
}

/// Writes the notes of an added sheet, whose generated worksheet `worksheet` names its comments
/// part and drawing by the generated relationship IDs: the two parts and their relationships.
pub(super) fn write_added_sheet_notes(
    parts: &mut PackageParts<'_, '_>,
    worksheet: &PartPath,
    sheet: &Sheet,
    limits: WriteLimits,
) -> Result<(), XlsxWriteError> {
    let notes = notes(sheet);
    if notes.is_empty() {
        return Ok(());
    }
    let (comments_part, comments_target) =
        parts.new_part(worksheet, "../cellrune-comments", "xml")?;
    let (drawing_part, drawing_target) =
        parts.new_part(worksheet, "../drawings/cellrune-notes", VML_EXTENSION)?;
    parts
        .additions
        .insert(comments_part.clone(), comments_xml(&notes)?.into_bytes());
    parts
        .content_types
        .insert(comments_part, COMMENTS_CONTENT_TYPE.into());
    parts.additions.insert(
        drawing_part,
        vml_xml(&notes, parts.next_vml_block).into_bytes(),
    );
    parts.next_vml_block += 1;
    parts.vml_written = true;
    let relationship_part = worksheet
        .relationship_part()
        .map_err(|error| invalid_xml(worksheet, error))?;
    let relationships = parts
        .read(&relationship_part)?
        .unwrap_or_else(|| EMPTY_RELATIONSHIPS.as_bytes().to_vec());
    let relationships = append_relationships(
        &relationships,
        &relationship_part,
        &[
            NewRelationship {
                id: GENERATED_COMMENTS_ID.to_owned(),
                kind: COMMENTS_RELATIONSHIP,
                target: comments_target,
                external: false,
            },
            NewRelationship {
                id: GENERATED_DRAWING_ID.to_owned(),
                kind: VML_RELATIONSHIP,
                target: drawing_target,
                external: false,
            },
        ],
        limits,
    )?;
    parts.write(relationship_part, relationships);
    Ok(())
}

/// Matches the notes of the preserved worksheet `worksheet` of `sheet` to the draft's: the
/// comments part and drawing lose the notes on cells whose note changed or went and gain the
/// draft's notes there, keeping every other note, shape, and threaded comment's placeholder as
/// they are. A sheet without notes gains a comments part, a drawing, or a `<legacyDrawing>` as it
/// needs them.
pub(super) fn write_sheet_notes(
    parts: &mut PackageParts<'_, '_>,
    worksheet: &PartPath,
    sheet: &Sheet,
    (read_limits, limits): (ReadLimits, WriteLimits),
) -> Result<(), XlsxWriteError> {
    let mut bytes = parts
        .read(worksheet)?
        .ok_or_else(|| invalid_part(worksheet))?;
    let relationship_part = worksheet
        .relationship_part()
        .map_err(|error| invalid_xml(worksheet, error))?;
    let relationship_bytes = parts.read(&relationship_part)?;
    let relationships = match &relationship_bytes {
        Some(bytes) => parse_relationships(bytes, &relationship_part, Some(worksheet), read_limits)
            .map_err(|error| invalid_xml(&relationship_part, error))?,
        None => Vec::new(),
    };
    let internal = |relationship: &crate::xlsx::package::Relationship| match &relationship.target {
        RelationshipTarget::Internal(part) => Some(part.clone()),
        RelationshipTarget::External(_) => None,
    };
    let drawing_id = legacy_drawing_id(&bytes, worksheet, limits)?;
    let comments_part = relationships
        .iter()
        .filter(|relationship| is_comments(&relationship.kind))
        .find_map(internal);
    let drawing_part = relationships
        .iter()
        .filter(|relationship| is_vml_drawing(&relationship.kind))
        .filter(|relationship| {
            drawing_id
                .as_deref()
                .is_none_or(|id| *relationship.id == *id)
        })
        .find_map(internal);
    let comments_bytes = match &comments_part {
        Some(part) => parts.read(part)?,
        None => None,
    };
    let threads = sheet
        .comments()
        .iter()
        .filter(|comment| comment.is_thread())
        .map(Comment::address)
        .collect::<BTreeSet<_>>();
    let saved = match (&comments_part, &comments_bytes) {
        (Some(part), Some(bytes)) => {
            comments::parse(bytes, part, read_limits).map_err(|error| invalid_xml(part, error))?
        }
        _ => Vec::new(),
    }
    .into_iter()
    .filter(|comment| !threads.contains(&comment.address()))
    .map(|comment| (comment.address(), comment))
    .collect::<BTreeMap<_, _>>();
    let wanted = notes(sheet)
        .into_iter()
        .map(|note| (note.address(), note))
        .collect::<BTreeMap<_, _>>();
    let changed = saved
        .keys()
        .chain(wanted.keys())
        .copied()
        .filter(|address| saved.get(address) != wanted.get(address).copied())
        .collect::<BTreeSet<_>>();
    if changed.is_empty() {
        return Ok(());
    }
    let removed = changed
        .iter()
        .copied()
        .filter(|address| saved.contains_key(address))
        .collect::<BTreeSet<_>>();
    let added = changed
        .iter()
        .filter_map(|address| wanted.get(address).copied())
        .collect::<Vec<_>>();

    let mut allocator = RelationshipIdAllocator::from_xml(
        relationship_bytes
            .as_deref()
            .unwrap_or(EMPTY_RELATIONSHIPS.as_bytes()),
        &relationship_part,
        limits,
    )?;
    let mut new_relationships = Vec::new();
    match (comments_part, comments_bytes) {
        (Some(part), Some(comments)) => {
            let patched = patch_comments(&comments, &part, &removed, &added, limits)?;
            parts.write(part, patched);
        }
        _ => {
            let (part, target) = parts.new_part(worksheet, "../cellrune-comments", "xml")?;
            parts
                .additions
                .insert(part.clone(), comments_xml(&added)?.into_bytes());
            parts
                .content_types
                .insert(part, COMMENTS_CONTENT_TYPE.into());
            new_relationships.push(NewRelationship {
                id: allocator.allocate(GENERATED_COMMENTS_ID),
                kind: COMMENTS_RELATIONSHIP,
                target,
                external: false,
            });
        }
    }
    match drawing_part {
        Some(part) => {
            let drawing = parts.read(&part)?.ok_or_else(|| invalid_part(&part))?;
            let patched = patch_vml(&drawing, &part, &removed, &added, limits)?;
            parts.write(part, patched);
        }
        None => {
            let (part, target) =
                parts.new_part(worksheet, "../drawings/cellrune-notes", VML_EXTENSION)?;
            let all = wanted.values().copied().collect::<Vec<_>>();
            parts
                .additions
                .insert(part, vml_xml(&all, parts.next_vml_block).into_bytes());
            parts.next_vml_block += 1;
            parts.vml_written = true;
            let id = allocator.allocate(GENERATED_DRAWING_ID);
            if drawing_id.is_none() {
                bytes = add_legacy_drawing(&bytes, worksheet, &id, limits)?;
                parts.write(worksheet.clone(), bytes);
            }
            new_relationships.push(NewRelationship {
                id,
                kind: VML_RELATIONSHIP,
                target,
                external: false,
            });
        }
    }
    if !new_relationships.is_empty() {
        let relationships = append_relationships(
            relationship_bytes
                .as_deref()
                .unwrap_or(EMPTY_RELATIONSHIPS.as_bytes()),
            &relationship_part,
            &new_relationships,
            limits,
        )?;
        parts.write(relationship_part, relationships);
    }
    Ok(())
}

const EMPTY_RELATIONSHIPS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"></Relationships>"#;
const DETAIL_MISSING_PART: &str = "a part the worksheet's notes need was not found";

fn invalid_part(part: &PartPath) -> XlsxWriteError {
    XlsxWriteError::new(XlsxWriteErrorCode::InvalidPackagePlan)
        .with_detail(DETAIL_MISSING_PART)
        .at_source(part.source_id())
}

/// Returns a comments part holding `notes`.
pub(super) fn comments_xml(notes: &[&Comment]) -> Result<String, XlsxWriteError> {
    let mut authors = Vec::<&str>::new();
    let mut comments = String::new();
    for note in notes {
        let index = author_index(&mut authors, note.author().unwrap_or(""));
        comments.push_str(&comment_xml("", note, index)?);
    }
    let mut xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><comments xmlns="{SPREADSHEET_NAMESPACE}"><authors>"#
    );
    for author in authors {
        xml.push_str(&format!("<author>{}</author>", escape_text(author)?));
    }
    xml.push_str("</authors><commentList>");
    xml.push_str(&comments);
    xml.push_str("</commentList></comments>");
    Ok(xml)
}

fn author_index<'a>(authors: &mut Vec<&'a str>, author: &'a str) -> usize {
    authors
        .iter()
        .position(|known| *known == author)
        .unwrap_or_else(|| {
            authors.push(author);
            authors.len() - 1
        })
}

fn comment_xml(prefix: &str, note: &Comment, author: usize) -> Result<String, XlsxWriteError> {
    Ok(format!(
        r#"<{prefix}comment ref="{}" authorId="{author}"><{prefix}text><{prefix}t xml:space="preserve">{}</{prefix}t></{prefix}text></{prefix}comment>"#,
        note.address(),
        escape_text(note.text())?
    ))
}

/// Returns a VML drawing showing `notes`, whose shapes take IDs from `o:idmap` block `block`.
pub(super) fn vml_xml(notes: &[&Comment], block: u32) -> String {
    let mut xml = format!(
        r#"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:x="urn:schemas-microsoft-com:office:excel"><o:shapelayout v:ext="edit"><o:idmap v:ext="edit" data="{block}"/></o:shapelayout>"#
    );
    xml.push_str(&note_shape_type());
    for (index, note) in notes.iter().enumerate() {
        xml.push_str(&note_shape(
            note.address(),
            block * SHAPES_PER_BLOCK + 1 + index as u32,
        ));
    }
    xml.push_str("</xml>");
    xml
}

fn note_shape_type() -> String {
    format!(
        r#"<v:shapetype id="{NOTE_SHAPE_TYPE}" coordsize="21600,21600" o:spt="202" path="m,l,21600r21600,l21600,xe"><v:stroke joinstyle="miter"/><v:path gradientshapeok="t" o:connecttype="rect"/></v:shapetype>"#
    )
}

/// The hidden text box Excel shows for a note on `address`, anchored beside its cell.
fn note_shape(address: CellAddress, id: u32) -> String {
    let row = address.row().get() - 1;
    let column = address.column().get() - 1;
    format!(
        r##"<v:shape id="_x0000_s{id}" type="#{NOTE_SHAPE_TYPE}" style="position:absolute;margin-left:59.25pt;margin-top:1.5pt;width:108pt;height:59.25pt;z-index:1;visibility:hidden" fillcolor="#ffffe1" o:insetmode="auto"><v:fill color2="#ffffe1"/><v:shadow on="t" color="black" obscured="t"/><v:path o:connecttype="none"/><v:textbox style="mso-direction-alt:auto"><div style="text-align:left"></div></v:textbox><x:ClientData ObjectType="Note"><x:MoveWithCells/><x:SizeWithCells/><x:Anchor>{}, 15, {}, 2, {}, 15, {}, 16</x:Anchor><x:AutoFill>False</x:AutoFill><x:Row>{row}</x:Row><x:Column>{column}</x:Column></x:ClientData></v:shape>"##,
        column + 1,
        row.saturating_sub(1),
        column + 3,
        row + 3,
    )
}

/// Returns `bytes`, a comments part, without its comments on `removed` and with `added` after the
/// rest, adding the authors they name to its author list.
pub(super) fn patch_comments(
    bytes: &[u8],
    part: &PartPath,
    removed: &BTreeSet<CellAddress>,
    added: &[&Comment],
    limits: WriteLimits,
) -> Result<Vec<u8>, XlsxWriteError> {
    let mut authors = read_authors(bytes, part, limits)?;
    let known = authors.len();
    let indexes = added
        .iter()
        .map(|note| {
            let author = note.author().unwrap_or("");
            authors
                .iter()
                .position(|known| known == author)
                .unwrap_or_else(|| {
                    authors.push(author.to_owned());
                    authors.len() - 1
                })
        })
        .collect::<Vec<_>>();
    let new_authors = authors[known..].to_vec();
    let mut xml = configured_reader(bytes, limits);
    let mut writer = Writer::new(Cursor::new(Vec::new()));
    let mut buffer = Vec::new();
    let mut depth = 0_u64;
    let mut skipped = None::<u64>;
    let mut prefix = String::new();
    let write_authors = |writer: &mut Writer<Cursor<Vec<u8>>>, prefix: &str| {
        for author in &new_authors {
            raw(
                writer,
                &format!("<{prefix}author>{}</{prefix}author>", escape_text(author)?),
                part,
            )?;
        }
        Ok::<_, XlsxWriteError>(())
    };
    let write_comments = |writer: &mut Writer<Cursor<Vec<u8>>>, prefix: &str| {
        for (note, author) in added.iter().zip(&indexes) {
            raw(writer, &comment_xml(prefix, note, *author)?, part)?;
        }
        Ok::<_, XlsxWriteError>(())
    };
    loop {
        let event = read_event(&mut xml, &mut buffer).map_err(|error| invalid_xml(part, error))?;
        match event {
            Event::Start(element) => {
                depth += 1;
                if skipped.is_some() {
                } else if depth == 3
                    && element.local_name().as_ref() == "comment"
                    && reference(&element).is_some_and(|address| removed.contains(&address))
                {
                    skipped = Some(depth);
                } else {
                    if depth == 1 {
                        let name = element.name().as_ref().to_owned();
                        prefix = name
                            .rfind(':')
                            .map_or(String::new(), |index| name[..=index].to_owned());
                    }
                    write_event(&mut writer, Event::Start(element.into_owned()), part)?;
                }
            }
            Event::Empty(element) => {
                let removed_comment = depth + 1 == 3
                    && element.local_name().as_ref() == "comment"
                    && reference(&element).is_some_and(|address| removed.contains(&address));
                if skipped.is_some() || removed_comment {
                } else if depth + 1 == 2
                    && matches!(element.local_name().as_ref(), "authors" | "commentList")
                {
                    let name = element.name().as_ref().to_owned();
                    let authors = element.local_name().as_ref() == "authors";
                    write_event(&mut writer, Event::Start(element.into_owned()), part)?;
                    if authors {
                        write_authors(&mut writer, &prefix)?;
                    } else {
                        write_comments(&mut writer, &prefix)?;
                    }
                    write_event(&mut writer, Event::End(BytesEnd::new(name)), part)?;
                } else {
                    write_event(&mut writer, Event::Empty(element.into_owned()), part)?;
                }
            }
            Event::End(element) => {
                if let Some(skip) = skipped {
                    if depth == skip {
                        skipped = None;
                    }
                } else {
                    if depth == 2 && element.local_name().as_ref() == "authors" {
                        write_authors(&mut writer, &prefix)?;
                    } else if depth == 2 && element.local_name().as_ref() == "commentList" {
                        write_comments(&mut writer, &prefix)?;
                    }
                    write_event(&mut writer, Event::End(element.into_owned()), part)?;
                }
                depth = depth.saturating_sub(1);
            }
            Event::Eof => break,
            _ if skipped.is_some() => {}
            other => write_event(&mut writer, other.into_owned(), part)?,
        }
        buffer.clear();
    }
    finish(writer, part, limits)
}

/// Reads the author names of a comments part in order.
fn read_authors(
    bytes: &[u8],
    part: &PartPath,
    limits: WriteLimits,
) -> Result<Vec<String>, XlsxWriteError> {
    let mut xml = configured_reader(bytes, limits);
    let mut buffer = Vec::new();
    let mut depth = 0_u64;
    let mut authors = Vec::new();
    let mut current = None::<String>;
    loop {
        let event = read_event(&mut xml, &mut buffer).map_err(|error| invalid_xml(part, error))?;
        match event {
            Event::Start(element) => {
                depth += 1;
                if depth == 3 && element.local_name().as_ref() == "author" {
                    current = Some(String::new());
                }
            }
            Event::Empty(element) => {
                if depth + 1 == 3 && element.local_name().as_ref() == "author" {
                    authors.push(String::new());
                }
            }
            Event::Text(text) => {
                if let Some(current) = current.as_mut() {
                    current.push_str(&text.xml_content(quick_xml::XmlVersion::Implicit1_0));
                }
            }
            Event::GeneralRef(reference) => {
                if let Some(current) = current.as_mut() {
                    match reference
                        .resolve_char_ref()
                        .map_err(|error| invalid_xml(part, error))?
                    {
                        Some(character) => current.push(character),
                        None => current.push_str(match reference.as_ref() {
                            "amp" => "&",
                            "lt" => "<",
                            "gt" => ">",
                            "quot" => "\"",
                            "apos" => "'",
                            _ => "",
                        }),
                    }
                }
            }
            Event::End(_) => {
                if depth == 3 {
                    authors.extend(current.take());
                }
                depth = depth.saturating_sub(1);
            }
            Event::Eof => break,
            _ => {}
        }
        buffer.clear();
    }
    Ok(authors)
}

/// Returns `bytes`, a VML drawing, without the note shapes on `removed` and with a shape for
/// each of `added`, defining the note shape type when it lacks it. New shapes take the IDs after
/// the drawing's highest.
pub(super) fn patch_vml(
    bytes: &[u8],
    part: &PartPath,
    removed: &BTreeSet<CellAddress>,
    added: &[&Comment],
    limits: WriteLimits,
) -> Result<Vec<u8>, XlsxWriteError> {
    let text = String::from_utf8_lossy(bytes);
    if !["xmlns:v=", "xmlns:o=", "xmlns:x="]
        .iter()
        .all(|binding| text.contains(binding))
    {
        return Err(
            XlsxWriteError::new(XlsxWriteErrorCode::UnsupportedPreservation)
                .with_detail(DETAIL_DRAWING_NAMESPACES)
                .at_source(part.source_id()),
        );
    }
    let has_type = text.contains(&format!("id=\"{NOTE_SHAPE_TYPE}\""))
        || text.contains(&format!("id='{NOTE_SHAPE_TYPE}'"));
    let next_id = text
        .match_indices("_x0000_s")
        .filter_map(|(index, marker)| {
            let digits = &text[index + marker.len()..];
            let end = digits.find(|character: char| !character.is_ascii_digit())?;
            digits[..end].parse::<u32>().ok()
        })
        .max()
        .map_or(SHAPES_PER_BLOCK + 1, |highest| highest + 1);
    let mut xml = configured_reader(bytes, limits);
    let mut writer = Writer::new(Cursor::new(Vec::new()));
    let mut buffer = Vec::new();
    let mut depth = 0_u64;
    // The events of the top-level shape being read, which leave with it when it is a removed
    // note.
    let mut shape = None::<Vec<Event<'static>>>;
    loop {
        let event = read_event(&mut xml, &mut buffer).map_err(|error| invalid_xml(part, error))?;
        match event {
            Event::Start(element) => {
                depth += 1;
                if depth == 2 && element.local_name().as_ref() == "shape" {
                    shape = Some(vec![Event::Start(element.into_owned())]);
                } else if let Some(events) = shape.as_mut() {
                    events.push(Event::Start(element.into_owned()));
                } else {
                    write_event(&mut writer, Event::Start(element.into_owned()), part)?;
                }
            }
            Event::End(element) => {
                if depth == 2
                    && let Some(mut events) = shape.take()
                {
                    events.push(Event::End(element.into_owned()));
                    if !note_shape_on(&events).is_some_and(|address| removed.contains(&address)) {
                        for event in events {
                            write_event(&mut writer, event, part)?;
                        }
                    }
                } else if let Some(events) = shape.as_mut() {
                    events.push(Event::End(element.into_owned()));
                } else {
                    if depth == 1 {
                        if !has_type {
                            raw(&mut writer, &note_shape_type(), part)?;
                        }
                        for (index, note) in added.iter().enumerate() {
                            raw(
                                &mut writer,
                                &note_shape(note.address(), next_id + index as u32),
                                part,
                            )?;
                        }
                    }
                    write_event(&mut writer, Event::End(element.into_owned()), part)?;
                }
                depth = depth.saturating_sub(1);
            }
            Event::Eof => break,
            other => match shape.as_mut() {
                Some(events) => events.push(other.into_owned()),
                None => write_event(&mut writer, other.into_owned(), part)?,
            },
        }
        buffer.clear();
    }
    finish(writer, part, limits)
}

/// Returns the cell a shape's events show a note on, from its `x:ClientData` of type `Note`.
fn note_shape_on(events: &[Event<'static>]) -> Option<CellAddress> {
    let mut note = false;
    let mut field = None::<&str>;
    let (mut row, mut column) = (None::<u32>, None::<u32>);
    for event in events {
        match event {
            Event::Start(element) | Event::Empty(element) => {
                let local = element.local_name();
                match local.as_ref() {
                    "ClientData" => {
                        note = element
                            .try_get_attribute("ObjectType")
                            .ok()
                            .flatten()
                            .is_some_and(|value| value.value.as_ref() == "Note");
                    }
                    "Row" => field = Some("Row"),
                    "Column" => field = Some("Column"),
                    _ => field = None,
                }
            }
            Event::Text(text) => {
                let value = text
                    .xml_content(quick_xml::XmlVersion::Implicit1_0)
                    .trim()
                    .parse::<u32>()
                    .ok();
                match field {
                    Some("Row") => row = value,
                    Some("Column") => column = value,
                    _ => {}
                }
            }
            Event::End(_) => field = None,
            _ => {}
        }
    }
    if !note {
        return None;
    }
    CellAddress::from_indices(row? + 1, column? + 1).ok()
}

/// Returns the worksheet `bytes` with a `<legacyDrawing>` naming relationship `id`, written where
/// CT_Worksheet places it, declaring the relationship namespace itself.
pub(super) fn add_legacy_drawing(
    bytes: &[u8],
    part: &PartPath,
    id: &str,
    limits: WriteLimits,
) -> Result<Vec<u8>, XlsxWriteError> {
    let mut xml = configured_reader(bytes, limits);
    let mut writer = Writer::new(Cursor::new(Vec::new()));
    let mut buffer = Vec::new();
    let mut depth = 0_u64;
    let mut root_name = String::new();
    let mut written = false;
    let write = |writer: &mut Writer<Cursor<Vec<u8>>>, root: &str| {
        let prefix = root.rfind(':').map_or("", |index| &root[..=index]);
        let name = format!("{prefix}legacyDrawing");
        let mut element = BytesStart::new(name.as_str());
        element.push_attribute(("xmlns:r", RELATIONSHIPS_NAMESPACE));
        element.push_attribute(("r:id", id));
        write_event(writer, Event::Empty(element), part)
    };
    loop {
        let event = read_event(&mut xml, &mut buffer).map_err(|error| invalid_xml(part, error))?;
        match event {
            Event::Start(element) => {
                depth += 1;
                if depth == 1 {
                    root_name = element.name().as_ref().to_owned();
                } else if depth == 2
                    && !written
                    && AFTER_LEGACY_DRAWING.contains(&element.local_name().as_ref())
                {
                    write(&mut writer, &root_name)?;
                    written = true;
                }
                write_event(&mut writer, Event::Start(element.into_owned()), part)?;
            }
            Event::Empty(element) => {
                if depth + 1 == 2
                    && !written
                    && AFTER_LEGACY_DRAWING.contains(&element.local_name().as_ref())
                {
                    write(&mut writer, &root_name)?;
                    written = true;
                }
                write_event(&mut writer, Event::Empty(element.into_owned()), part)?;
            }
            Event::End(element) => {
                if depth == 1 && !written {
                    write(&mut writer, &root_name)?;
                    written = true;
                }
                write_event(&mut writer, Event::End(element.into_owned()), part)?;
                depth = depth.saturating_sub(1);
            }
            Event::Eof => break,
            other => write_event(&mut writer, other.into_owned(), part)?,
        }
        buffer.clear();
    }
    finish(writer, part, limits)
}

/// Returns the relationship ID the worksheet's `<legacyDrawing>` names, when it has one.
pub(super) fn legacy_drawing_id(
    bytes: &[u8],
    part: &PartPath,
    limits: WriteLimits,
) -> Result<Option<String>, XlsxWriteError> {
    let mut xml = configured_reader(bytes, limits);
    let mut buffer = Vec::new();
    let mut depth = 0_u64;
    loop {
        let event = read_event(&mut xml, &mut buffer).map_err(|error| invalid_xml(part, error))?;
        match &event {
            Event::Start(element) | Event::Empty(element) => {
                if depth + 1 == 2 && element.local_name().as_ref() == "legacyDrawing" {
                    return Ok(relationship_id(&xml, element));
                }
                if matches!(event, Event::Start(_)) {
                    depth += 1;
                }
            }
            Event::End(_) => depth = depth.saturating_sub(1),
            Event::Eof => return Ok(None),
            _ => {}
        }
        buffer.clear();
    }
}

/// Returns the value of an element's relationship `id` attribute, whatever its prefix.
fn relationship_id(xml: &NsReader<&[u8]>, element: &BytesStart<'_>) -> Option<String> {
    element.attributes().flatten().find_map(|attribute| {
        let (namespace, local_name) = xml.resolver().resolve_attribute(attribute.key);
        let bound = matches!(
            namespace,
            quick_xml::name::ResolveResult::Bound(namespace)
                if matches!(
                    namespace.as_ref(),
                    DOCUMENT_RELATIONSHIPS_TRANSITIONAL | DOCUMENT_RELATIONSHIPS_STRICT
                )
        );
        (bound && local_name.as_ref() == "id")
            .then(|| {
                attribute
                    .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                    .ok()
            })
            .flatten()
            .map(std::borrow::Cow::into_owned)
    })
}

/// Returns the cell a `<comment>` names.
fn reference(element: &BytesStart<'_>) -> Option<CellAddress> {
    element
        .try_get_attribute("ref")
        .ok()
        .flatten()
        .and_then(|attribute| CellAddress::from_a1(&attribute.value).ok())
}

fn configured_reader(bytes: &[u8], limits: WriteLimits) -> NsReader<&[u8]> {
    let mut xml = namespace_reader(bytes, limits.max_xml_depth());
    xml.config_mut().check_end_names = true;
    xml.config_mut().allow_unmatched_ends = false;
    xml.config_mut().expand_empty_elements = false;
    xml.config_mut().trim_text(false);
    xml
}

/// Writes generated markup as it is.
fn raw(
    writer: &mut Writer<Cursor<Vec<u8>>>,
    markup: &str,
    part: &PartPath,
) -> Result<(), XlsxWriteError> {
    write_event(writer, Event::Text(BytesText::from_escaped(markup)), part)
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

fn finish(
    writer: Writer<Cursor<Vec<u8>>>,
    part: &PartPath,
    limits: WriteLimits,
) -> Result<Vec<u8>, XlsxWriteError> {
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

fn invalid_xml(
    part: &PartPath,
    cause: impl std::error::Error + Send + Sync + 'static,
) -> XlsxWriteError {
    XlsxWriteError::new(XlsxWriteErrorCode::InvalidGeneratedXml)
        .at_source(part.source_id())
        .with_cause(cause)
}
