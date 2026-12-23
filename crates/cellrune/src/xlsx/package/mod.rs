mod central_directory;
mod path;
pub(crate) mod relationship_type;
mod summary;
mod xml;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Seek, SeekFrom};

use zip::CompressionMethod;
use zip::read::ZipArchive;

pub(super) use self::path::PartPath;
pub use self::summary::PackageSummary;
pub(in crate::xlsx) use self::xml::{
    ContentTypes, Relationship, RelationshipTarget, parse_content_types, parse_relationships,
    scan_internal_relationships,
};
use super::error::detail;
use super::{ReadLimits, ReadOptions, XlsxErrorCode, XlsxReadError};

const CONTENT_TYPES_PART: &[u8] = b"[Content_Types].xml";
/// The message of the error the ZIP reader returns for the first byte past an entry's
/// declared uncompressed size.
const ZIP_DECLARED_SIZE_EXCEEDED: &str = "File is larger than its declared uncompressed size";
const ROOT_RELATIONSHIPS_PART: &[u8] = b"_rels/.rels";

const CONTENT_WORKBOOK: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml";
const CONTENT_WORKBOOK_MACRO_ENABLED: &str = "application/vnd.ms-excel.sheet.macroEnabled.main+xml";
const CONTENT_TEMPLATE: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.template.main+xml";
const CONTENT_TEMPLATE_MACRO_ENABLED: &str =
    "application/vnd.ms-excel.template.macroEnabled.main+xml";
const CONTENT_ADD_IN_MACRO_ENABLED: &str = "application/vnd.ms-excel.addin.macroEnabled.main+xml";
const CONTENT_WORKSHEET: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml";
const CONTENT_STYLES: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml";
const CONTENT_SHARED_STRINGS: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml";
const CONTENT_SHEET_METADATA: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheetMetadata+xml";
const CONTENT_TABLE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml";
const CONTENT_COMMENTS: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml";
const CONTENT_THREADED_COMMENTS: &str = "application/vnd.ms-excel.threadedcomments+xml";
const CONTENT_CHART: &str = "application/vnd.openxmlformats-officedocument.drawingml.chart+xml";
const CONTENT_CHART_EX: &str = "application/vnd.ms-office.chartex+xml";
const CONTENT_CONTROL_PROPERTIES: &str = "application/vnd.ms-excel.controlproperties+xml";
const CONTENT_DRAWING: &str = "application/vnd.openxmlformats-officedocument.drawing+xml";
const CONTENT_VML_DRAWING: &str = "application/vnd.openxmlformats-officedocument.vmlDrawing";
const CONTENT_PIVOT_CACHE_DEFINITION: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.pivotCacheDefinition+xml";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WorkbookPackageKind {
    Xlsx,
    Xlsm,
}

/// A worksheet's external hyperlink targets by relationship ID, its comments part, and its threaded
/// comments part.
#[derive(Debug, Default)]
pub(super) struct AnnotationRelationships {
    pub(super) targets: BTreeMap<Box<str>, Box<str>>,
    pub(super) comments: Option<PartPath>,
    pub(super) threaded_comments: Option<PartPath>,
}

/// The outcome of reading a part the workbook opens without.
pub(super) enum OptionalPart {
    Read(Vec<u8>),
    /// The part would exceed what remains of the total read budget and was not read.
    OverBudget,
    /// The part is missing or does not read.
    Unreadable,
}

pub(super) struct OpenedPackage<R: Read + Seek> {
    archive: ZipArchive<R>,
    entries: BTreeMap<PartPath, usize>,
    content_types: ContentTypes,
    limits: ReadLimits,
    archive_bytes: u64,
    /// Uncompressed bytes actually produced so far, charged against
    /// [`ReadLimits::max_total_uncompressed_bytes`].
    uncompressed_spent: u64,
    workbook_part: PartPath,
    worksheet_parts: BTreeMap<Box<str>, PartPath>,
    non_worksheet_sheet_relationships: BTreeSet<Box<str>>,
    styles_part: Option<PartPath>,
    shared_strings_part: Option<PartPath>,
    metadata_part: Option<PartPath>,
    external_relationship_count: usize,
    has_external_links: bool,
    external_link_parts: BTreeMap<Box<str>, PartPath>,
    has_macros: bool,
    workbook_kind: WorkbookPackageKind,
}

struct IndexedArchive<R: Read + Seek> {
    archive: ZipArchive<R>,
    entries: BTreeMap<PartPath, usize>,
    archive_bytes: u64,
}

impl<R: Read + Seek> OpenedPackage<R> {
    pub(super) const fn limits(&self) -> ReadLimits {
        self.limits
    }

    pub(super) const fn archive_bytes(&self) -> u64 {
        self.archive_bytes
    }

    pub(super) const fn workbook_part(&self) -> &PartPath {
        &self.workbook_part
    }

    pub(super) fn worksheet_part(&self, relationship_id: &str) -> Option<&PartPath> {
        self.worksheet_parts.get(relationship_id)
    }

    pub(super) fn worksheet_count(&self) -> usize {
        self.worksheet_parts.len()
    }

    /// Returns whether a workbook relationship targets a chartsheet, dialogsheet, or macrosheet.
    pub(super) fn is_non_worksheet_sheet(&self, relationship_id: &str) -> bool {
        self.non_worksheet_sheet_relationships
            .contains(relationship_id)
    }

    pub(super) const fn styles_part(&self) -> Option<&PartPath> {
        self.styles_part.as_ref()
    }

    pub(super) const fn shared_strings_part(&self) -> Option<&PartPath> {
        self.shared_strings_part.as_ref()
    }

    pub(super) const fn metadata_part(&self) -> Option<&PartPath> {
        self.metadata_part.as_ref()
    }

    pub(super) const fn has_external_links(&self) -> bool {
        self.has_external_links
    }

    /// Returns the external link part of a workbook relationship.
    pub(super) fn external_link_part(&self, relationship_id: &str) -> Option<&PartPath> {
        self.external_link_parts.get(relationship_id)
    }

    pub(super) const fn has_macros(&self) -> bool {
        self.has_macros
    }

    pub(super) const fn workbook_kind(&self) -> WorkbookPackageKind {
        self.workbook_kind
    }

    pub(super) fn read_part(&mut self, part: &PartPath) -> Result<Vec<u8>, XlsxReadError> {
        read_required_part(
            &mut self.archive,
            &self.entries,
            part,
            self.limits,
            &mut self.uncompressed_spent,
        )
    }

    /// Reads a part the workbook opens without, unless its declared size exceeds what remains of
    /// [`ReadLimits::max_total_uncompressed_bytes`], so that reading it can never fail the open.
    pub(super) fn read_optional_part(&mut self, part: &PartPath) -> OptionalPart {
        let Some(index) = self.entries.get(part).copied() else {
            return OptionalPart::Unreadable;
        };
        let Ok(declared) = self.archive.by_index(index).map(|file| file.size()) else {
            return OptionalPart::Unreadable;
        };
        if self.uncompressed_spent.saturating_add(declared)
            > self.limits.max_total_uncompressed_bytes()
        {
            return OptionalPart::OverBudget;
        }
        self.read_part(part)
            .map_or(OptionalPart::Unreadable, OptionalPart::Read)
    }

    /// Resolves one worksheet's table relationships to their package parts.
    ///
    /// A worksheet without a relationship part has no tables; that is the common case and
    /// returns an empty map. Relationship-level malformations (external targets, duplicate
    /// targets, missing parts, wrong content type) are package-integrity failures, matching
    /// how workbook-level support parts are treated.
    ///
    /// # Errors
    ///
    /// Returns an [`XlsxReadError`] when the relationship part cannot be read or a table
    /// relationship is structurally invalid.
    pub(super) fn worksheet_table_parts(
        &mut self,
        worksheet_part: &PartPath,
    ) -> Result<BTreeMap<Box<str>, PartPath>, XlsxReadError> {
        let relationship_part = worksheet_part.relationship_part()?;
        if !self.entries.contains_key(&relationship_part) {
            return Ok(BTreeMap::new());
        }
        let bytes = read_required_part(
            &mut self.archive,
            &self.entries,
            &relationship_part,
            self.limits,
            &mut self.uncompressed_spent,
        )?;
        let relationships = xml::parse_relationships(
            &bytes,
            &relationship_part,
            Some(worksheet_part),
            self.limits,
        )?;
        let mut parts = BTreeMap::new();
        let mut unique = BTreeSet::new();
        for relationship in relationships
            .iter()
            .filter(|relationship| relationship_type::is_table(&relationship.kind))
        {
            let RelationshipTarget::Internal(part) = &relationship.target else {
                return Err(XlsxReadError::new(XlsxErrorCode::InvalidRelationships)
                    .with_detail(detail::EXTERNAL_SUPPORT_PART)
                    .at_source(relationship_part.source_id()));
            };
            if !unique.insert(part.clone()) {
                return Err(XlsxReadError::new(XlsxErrorCode::InvalidRelationships)
                    .with_detail(detail::DUPLICATE_WORKSHEET_TARGET)
                    .at_source(relationship_part.source_id()));
            }
            ensure_part(&self.entries, part)?;
            ensure_content_type(&self.content_types, part, CONTENT_TABLE)?;
            parts.insert(relationship.id.clone(), part.clone());
        }
        Ok(parts)
    }

    /// Returns whether the package holds a comments part, so that worksheets without hyperlink
    /// relationships need their relationships read only then.
    pub(super) fn has_comment_parts(&self) -> bool {
        !self
            .parts_with_content_type(&[CONTENT_COMMENTS, CONTENT_THREADED_COMMENTS])
            .is_empty()
    }

    /// Returns the persons part that names the authors of threaded comments. It was not read
    /// before threaded comments were modeled, so a workbook relationship part that does not read
    /// yields none instead of failing the read.
    pub(super) fn persons_part(&mut self) -> Option<PartPath> {
        let relationship_part = self.workbook_part.relationship_part().ok()?;
        let OptionalPart::Read(bytes) = self.read_optional_part(&relationship_part) else {
            return None;
        };
        let relationships = xml::parse_relationships(
            &bytes,
            &relationship_part,
            Some(&self.workbook_part),
            self.limits,
        )
        .ok()?;
        relationships
            .into_iter()
            .find_map(|relationship| match relationship.target {
                RelationshipTarget::Internal(part)
                    if relationship_type::is_person(&relationship.kind)
                        && self.entries.contains_key(&part) =>
                {
                    Some(part)
                }
                _ => None,
            })
    }

    /// Returns a worksheet's external hyperlink targets by relationship ID and its comments and
    /// threaded comments parts, or `None` when its relationship part exceeds the remaining read
    /// budget.
    ///
    /// These relationships were not read before hyperlinks and comments were modeled, so a
    /// relationship part that does not read or parse yields none instead of failing the read.
    pub(super) fn worksheet_annotation_relationships(
        &mut self,
        worksheet_part: &PartPath,
    ) -> Option<AnnotationRelationships> {
        let mut found = AnnotationRelationships::default();
        let Ok(relationship_part) = worksheet_part.relationship_part() else {
            return Some(found);
        };
        if !self.entries.contains_key(&relationship_part) {
            return Some(found);
        }
        let bytes = match self.read_optional_part(&relationship_part) {
            OptionalPart::Read(bytes) => bytes,
            OptionalPart::OverBudget => return None,
            OptionalPart::Unreadable => return Some(found),
        };
        let Ok(relationships) = xml::parse_relationships(
            &bytes,
            &relationship_part,
            Some(worksheet_part),
            self.limits,
        ) else {
            return Some(found);
        };
        for relationship in relationships {
            match relationship.target {
                RelationshipTarget::External(target)
                    if relationship_type::is_hyperlink(&relationship.kind) =>
                {
                    found.targets.insert(relationship.id, target);
                }
                RelationshipTarget::Internal(part)
                    if relationship_type::is_comments(&relationship.kind)
                        && found.comments.is_none()
                        && self.content_types.content_type(&part) == Some(CONTENT_COMMENTS) =>
                {
                    found.comments = Some(part);
                }
                RelationshipTarget::Internal(part)
                    if relationship_type::is_threaded_comments(&relationship.kind)
                        && found.threaded_comments.is_none()
                        && self.content_types.content_type(&part)
                            == Some(CONTENT_THREADED_COMMENTS) =>
                {
                    found.threaded_comments = Some(part);
                }
                _ => {}
            }
        }
        Some(found)
    }

    /// Returns the chart parts, whose series formulas name worksheets outside the workbook model.
    pub(super) fn chart_parts(&self) -> Vec<PartPath> {
        self.parts_with_content_type(&[CONTENT_CHART, CONTENT_CHART_EX])
    }

    /// Returns the form control, drawing, and VML drawing parts, whose cell links, list ranges,
    /// and linked shape text can name worksheets.
    pub(super) fn link_parts(&self) -> Vec<PartPath> {
        self.parts_with_content_type(&[
            CONTENT_CONTROL_PROPERTIES,
            CONTENT_DRAWING,
            CONTENT_VML_DRAWING,
        ])
    }

    /// Returns the pivot cache definition parts, whose worksheet sources name worksheets.
    pub(super) fn pivot_cache_definition_parts(&self) -> Vec<PartPath> {
        self.parts_with_content_type(&[CONTENT_PIVOT_CACHE_DEFINITION])
    }

    fn parts_with_content_type(&self, content_types: &[&str]) -> Vec<PartPath> {
        self.entries
            .keys()
            .filter(|part| {
                self.content_types
                    .content_type(part)
                    .is_some_and(|content_type| content_types.contains(&content_type))
            })
            .cloned()
            .collect()
    }

    pub(super) fn summary(&self) -> PackageSummary {
        PackageSummary::from_opened(self)
    }
}

/// Validates package budgets and discovers workbook-related parts without reading cells.
///
/// # Errors
///
/// Returns an [`XlsxReadError`] when the ZIP package is malformed, unsafe, incomplete, or exceeds
/// a configured resource limit.
pub fn inspect_package<R: Read + Seek>(
    reader: R,
    options: ReadOptions,
) -> Result<PackageSummary, XlsxReadError> {
    open_package(reader, options).map(|package| package.summary())
}

pub(super) fn open_package<R: Read + Seek>(
    reader: R,
    options: ReadOptions,
) -> Result<OpenedPackage<R>, XlsxReadError> {
    let limits = options.limits();
    let IndexedArchive {
        mut archive,
        entries,
        archive_bytes,
    } = index_archive(reader, limits)?;

    let mut uncompressed_spent = 0_u64;
    let content_types_part = PartPath::from_archive_name(CONTENT_TYPES_PART)?;
    let content_types_bytes = read_required_part(
        &mut archive,
        &entries,
        &content_types_part,
        limits,
        &mut uncompressed_spent,
    )?;
    let content_types =
        xml::parse_content_types(&content_types_bytes, &content_types_part, limits)?;

    let root_relationships_part = PartPath::from_archive_name(ROOT_RELATIONSHIPS_PART)?;
    let root_relationships_bytes = read_required_part(
        &mut archive,
        &entries,
        &root_relationships_part,
        limits,
        &mut uncompressed_spent,
    )?;
    let root_relationships = xml::parse_relationships(
        &root_relationships_bytes,
        &root_relationships_part,
        None,
        limits,
    )?;

    let workbook_part = select_workbook_part(&root_relationships)?;
    ensure_part(&entries, &workbook_part)?;
    ensure_content_type_one_of(
        &content_types,
        &workbook_part,
        &[
            CONTENT_WORKBOOK,
            CONTENT_WORKBOOK_MACRO_ENABLED,
            CONTENT_TEMPLATE,
            CONTENT_TEMPLATE_MACRO_ENABLED,
            CONTENT_ADD_IN_MACRO_ENABLED,
        ],
    )?;
    // A template or an add-in holds the same workbook part as the workbook of its macro kind.
    let workbook_kind = match content_types.content_type(&workbook_part) {
        Some(
            CONTENT_WORKBOOK_MACRO_ENABLED
            | CONTENT_TEMPLATE_MACRO_ENABLED
            | CONTENT_ADD_IN_MACRO_ENABLED,
        ) => WorkbookPackageKind::Xlsm,
        Some(CONTENT_WORKBOOK | CONTENT_TEMPLATE) => WorkbookPackageKind::Xlsx,
        _ => {
            return Err(XlsxReadError::new(XlsxErrorCode::UnsupportedContentType)
                .at_source(workbook_part.source_id()));
        }
    };

    let workbook_relationships_part = workbook_part.relationship_part()?;
    let workbook_relationships_bytes = read_required_part(
        &mut archive,
        &entries,
        &workbook_relationships_part,
        limits,
        &mut uncompressed_spent,
    )?;
    let workbook_relationships = xml::parse_relationships(
        &workbook_relationships_bytes,
        &workbook_relationships_part,
        Some(&workbook_part),
        limits,
    )?;

    let worksheet_parts = select_worksheet_parts(
        &workbook_relationships,
        &entries,
        &content_types,
        &workbook_relationships_part,
    )?;
    let non_worksheet_sheet_relationships = workbook_relationships
        .iter()
        .filter(|relationship| relationship_type::is_non_worksheet_sheet(&relationship.kind))
        .map(|relationship| relationship.id.clone())
        .collect();
    let styles_part = select_optional_part(
        &workbook_relationships,
        &entries,
        &workbook_relationships_part,
        relationship_type::is_styles,
    )?;
    if let Some(part) = &styles_part {
        ensure_content_type(&content_types, part, CONTENT_STYLES)?;
    }
    let shared_strings_part = select_optional_part(
        &workbook_relationships,
        &entries,
        &workbook_relationships_part,
        relationship_type::is_shared_strings,
    )?;
    if let Some(part) = &shared_strings_part {
        ensure_content_type(&content_types, part, CONTENT_SHARED_STRINGS)?;
    }
    let metadata_part = select_optional_part(
        &workbook_relationships,
        &entries,
        &workbook_relationships_part,
        relationship_type::is_sheet_metadata,
    )?;
    if let Some(part) = &metadata_part {
        ensure_content_type(&content_types, part, CONTENT_SHEET_METADATA)?;
    }
    let external_relationship_count = root_relationships
        .iter()
        .chain(&workbook_relationships)
        .filter(|relationship| {
            matches!(
                &relationship.target,
                RelationshipTarget::External(target) if !target.is_empty()
            )
        })
        .count();
    let has_external_links = workbook_relationships
        .iter()
        .any(|relationship| relationship_type::is_external_link(&relationship.kind));
    let external_link_parts = workbook_relationships
        .iter()
        .filter(|relationship| relationship_type::is_external_link(&relationship.kind))
        .filter_map(|relationship| match &relationship.target {
            RelationshipTarget::Internal(part) => Some((relationship.id.clone(), part.clone())),
            RelationshipTarget::External(_) => None,
        })
        .collect();
    let has_macros = workbook_relationships
        .iter()
        .any(|relationship| relationship_type::is_vba_project(&relationship.kind));

    Ok(OpenedPackage {
        archive,
        entries,
        content_types,
        limits,
        archive_bytes,
        uncompressed_spent,
        workbook_part,
        worksheet_parts,
        non_worksheet_sheet_relationships,
        styles_part,
        shared_strings_part,
        metadata_part,
        external_relationship_count,
        has_external_links,
        external_link_parts,
        has_macros,
        workbook_kind,
    })
}

fn index_archive<R: Read + Seek>(
    mut reader: R,
    limits: ReadLimits,
) -> Result<IndexedArchive<R>, XlsxReadError> {
    let archive_bytes = reader.seek(SeekFrom::End(0)).map_err(io_error)?;
    if archive_bytes > limits.max_archive_bytes() {
        return Err(XlsxReadError::new(XlsxErrorCode::ArchiveTooLarge)
            .with_detail(archive_bytes.to_string())
            .with_observed(archive_bytes));
    }
    // Opening the archive reads every central-directory header of each end record it tries, so
    // the counts those records declare are held to the limit before any is read.
    ensure_entry_count(
        central_directory::declared_entry_total(&mut reader, archive_bytes).map_err(io_error)?,
        limits,
    )?;
    reader.seek(SeekFrom::Start(0)).map_err(io_error)?;
    let mut archive = ZipArchive::new(reader).map_err(zip_error)?;
    ensure_entry_count(archive.len() as u64, limits)?;

    let mut entries = BTreeMap::new();
    let mut total_uncompressed = 0_u128;
    for index in 0..archive.len() {
        let file = archive.by_index(index).map_err(zip_error)?;
        let raw_name = file.name_raw();
        let normalized_name = raw_name.strip_suffix(b"/").unwrap_or(raw_name);
        let entry = match normalized_name {
            [] => None,
            name => Some(match PartPath::of_archive_entry(name) {
                Some(part) => (part.source_id(), Some(part)),
                None => (PartPath::entry_source_id(name), None),
            }),
        };
        // The ZIP reader does not check that compressed data lies inside the archive, and before
        // zip 9.1 its overlap check adds each compressed size to the entry's data offset unchecked.
        // Holding every entry, skipped ones included, to the archive length keeps that sum in range
        // and the ratio check, and so every declared size a part read reserves, tied to bytes the
        // input actually contains.
        let compressed = file.compressed_size();
        if compressed > archive_bytes {
            let error = XlsxReadError::new(XlsxErrorCode::InvalidZip)
                .with_detail(detail::COMPRESSED_SIZE_EXCEEDS_ARCHIVE);
            return Err(match &entry {
                Some((source, _)) => error.at_source(source.clone()),
                None => error,
            });
        }
        let Some((source, part)) = entry else {
            continue;
        };
        if file.is_dir() {
            continue;
        }
        if file.encrypted() {
            return Err(XlsxReadError::new(XlsxErrorCode::EncryptedEntry).at_source(source));
        }
        if !matches!(
            file.compression(),
            CompressionMethod::Stored | CompressionMethod::Deflated
        ) {
            return Err(XlsxReadError::new(XlsxErrorCode::UnsupportedCompression)
                .with_detail(format!("{:?}", file.compression()))
                .at_source(source));
        }

        let uncompressed = file.size();
        if uncompressed > limits.max_entry_uncompressed_bytes() {
            return Err(XlsxReadError::new(XlsxErrorCode::EntryTooLarge)
                .with_detail(uncompressed.to_string())
                .with_observed(uncompressed)
                .at_source(source));
        }
        total_uncompressed += u128::from(uncompressed);
        if total_uncompressed > u128::from(limits.max_total_uncompressed_bytes()) {
            return Err(XlsxReadError::new(XlsxErrorCode::TotalUncompressedTooLarge)
                .with_observed(u64::try_from(total_uncompressed).unwrap_or(u64::MAX)));
        }
        if compression_ratio_exceeded(uncompressed, compressed, limits.max_compression_ratio()) {
            let error =
                XlsxReadError::new(XlsxErrorCode::CompressionRatioExceeded).at_source(source);
            return Err(match compressed {
                0 => error,
                _ => error.with_observed(uncompressed.div_ceil(compressed)),
            });
        }
        drop(file);

        if let Some(part) = part
            && entries.insert(part.clone(), index).is_some()
        {
            return Err(
                XlsxReadError::new(XlsxErrorCode::DuplicatePart).at_source(part.source_id())
            );
        }
    }
    if archive.has_overlapping_files().map_err(zip_error)? {
        return Err(XlsxReadError::new(XlsxErrorCode::OverlappingEntries));
    }
    Ok(IndexedArchive {
        archive,
        entries,
        archive_bytes,
    })
}

/// Reads one required part and charges its real cost against the package budget.
///
/// The central-directory sizes consulted while indexing are attacker-controlled. Every
/// entry is therefore measured as it is inflated: the observed length must match
/// the declared length, and `spent` accumulates the bytes actually produced across
/// the whole package. Together those two checks make the declared metadata that
/// [`index_archive`] budgets against trustworthy for every part that is read.
///
/// [`index_archive`] has already held the declared size to the entry, total, and ratio
/// limits, so the part buffer is reserved once at that size and never grows. Inflation
/// stops one byte past it, which is enough to prove an under-declared entry without
/// allocating what it really expands to.
fn read_required_part<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    entries: &BTreeMap<PartPath, usize>,
    part: &PartPath,
    limits: ReadLimits,
    spent: &mut u64,
) -> Result<Vec<u8>, XlsxReadError> {
    let index = entries.get(part).ok_or_else(|| {
        XlsxReadError::new(XlsxErrorCode::MissingPart).at_source(part.source_id())
    })?;
    let mut file = archive.by_index(*index).map_err(zip_error)?;
    let declared = file.size();
    let mut bytes = Vec::new();
    usize::try_from(declared)
        .map_err(|error| XlsxReadError::new(XlsxErrorCode::EntryTooLarge).with_cause(error))
        .and_then(|capacity| {
            bytes
                .try_reserve_exact(capacity)
                .map_err(|error| XlsxReadError::new(XlsxErrorCode::EntryTooLarge).with_cause(error))
        })
        .map_err(|error| error.at_source(part.source_id()))?;
    let invalid_zip = |error: std::io::Error| {
        XlsxReadError::new(XlsxErrorCode::InvalidZip)
            .at_source(part.source_id())
            .with_cause(error)
    };
    file.by_ref()
        .take(declared)
        .read_to_end(&mut bytes)
        .map_err(invalid_zip)?;
    // Reading past the declared size also reaches the end of the entry, where the ZIP
    // reader validates its CRC. The ZIP reader itself refuses the byte past the declared
    // size, so that refusal is the one-byte overflow this probe looks for.
    let overflow = match file.read(&mut [0_u8; 1]) {
        Ok(read) => read,
        Err(error)
            if error.kind() == std::io::ErrorKind::InvalidData
                && error.to_string() == ZIP_DECLARED_SIZE_EXCEEDED =>
        {
            1
        }
        Err(error) => return Err(invalid_zip(error)),
    };
    let produced = bytes.len() as u64 + overflow as u64;
    if produced != declared {
        return Err(XlsxReadError::new(XlsxErrorCode::DeclaredSizeMismatch)
            .with_detail(format!("declared {declared} bytes, read {produced} bytes"))
            .at_source(part.source_id()));
    }
    *spent = spent.saturating_add(produced);
    if *spent > limits.max_total_uncompressed_bytes() {
        return Err(XlsxReadError::new(XlsxErrorCode::TotalUncompressedTooLarge)
            .with_detail(spent.to_string())
            .with_observed(*spent));
    }
    Ok(bytes)
}

fn select_workbook_part(relationships: &[Relationship]) -> Result<PartPath, XlsxReadError> {
    let mut internal = Vec::new();
    for relationship in relationships
        .iter()
        .filter(|relationship| relationship_type::is_office_document(&relationship.kind))
    {
        match &relationship.target {
            RelationshipTarget::Internal(part) => internal.push(part.clone()),
            RelationshipTarget::External(_) => {
                return Err(XlsxReadError::new(
                    XlsxErrorCode::ExternalWorkbookRelationship,
                ));
            }
        }
    }
    match internal.as_slice() {
        [] => Err(XlsxReadError::new(
            XlsxErrorCode::MissingWorkbookRelationship,
        )),
        [part] => Ok(part.clone()),
        _ => Err(XlsxReadError::new(
            XlsxErrorCode::DuplicateWorkbookRelationship,
        )),
    }
}

fn select_worksheet_parts(
    relationships: &[Relationship],
    entries: &BTreeMap<PartPath, usize>,
    content_types: &ContentTypes,
    relationship_part: &PartPath,
) -> Result<BTreeMap<Box<str>, PartPath>, XlsxReadError> {
    let mut parts = BTreeMap::new();
    let mut unique = BTreeSet::new();
    for relationship in relationships
        .iter()
        .filter(|relationship| relationship_type::is_worksheet(&relationship.kind))
    {
        let RelationshipTarget::Internal(part) = &relationship.target else {
            return Err(XlsxReadError::new(XlsxErrorCode::InvalidRelationships)
                .with_detail(detail::EXTERNAL_WORKSHEET)
                .at_source(relationship_part.source_id()));
        };
        if !unique.insert(part.clone()) {
            return Err(XlsxReadError::new(XlsxErrorCode::InvalidRelationships)
                .with_detail(detail::DUPLICATE_WORKSHEET_TARGET)
                .at_source(relationship_part.source_id()));
        }
        ensure_part(entries, part)?;
        ensure_content_type(content_types, part, CONTENT_WORKSHEET)?;
        parts.insert(relationship.id.clone(), part.clone());
    }
    if parts.is_empty() {
        return Err(
            XlsxReadError::new(XlsxErrorCode::MissingWorksheetRelationship)
                .at_source(relationship_part.source_id()),
        );
    }
    Ok(parts)
}

fn select_optional_part(
    relationships: &[Relationship],
    entries: &BTreeMap<PartPath, usize>,
    relationship_part: &PartPath,
    predicate: fn(&str) -> bool,
) -> Result<Option<PartPath>, XlsxReadError> {
    let mut selected = None;
    for relationship in relationships
        .iter()
        .filter(|relationship| predicate(&relationship.kind))
    {
        let RelationshipTarget::Internal(part) = &relationship.target else {
            return Err(XlsxReadError::new(XlsxErrorCode::InvalidRelationships)
                .with_detail(detail::EXTERNAL_SUPPORT_PART)
                .at_source(relationship_part.source_id()));
        };
        if selected.replace(part.clone()).is_some() {
            return Err(XlsxReadError::new(XlsxErrorCode::InvalidRelationships)
                .with_detail(detail::DUPLICATE_SINGLETON_RELATIONSHIP)
                .at_source(relationship_part.source_id()));
        }
        ensure_part(entries, part)?;
    }
    Ok(selected)
}

fn ensure_entry_count(entries: u64, limits: ReadLimits) -> Result<(), XlsxReadError> {
    if entries > limits.max_entries() {
        return Err(XlsxReadError::new(XlsxErrorCode::TooManyEntries)
            .with_detail(entries.to_string())
            .with_observed(entries));
    }
    Ok(())
}

fn ensure_part(entries: &BTreeMap<PartPath, usize>, part: &PartPath) -> Result<(), XlsxReadError> {
    if !entries.contains_key(part) {
        return Err(XlsxReadError::new(XlsxErrorCode::MissingPart).at_source(part.source_id()));
    }
    Ok(())
}

fn ensure_content_type(
    content_types: &ContentTypes,
    part: &PartPath,
    expected: &str,
) -> Result<(), XlsxReadError> {
    match content_types.content_type(part) {
        Some(actual) if actual == expected => Ok(()),
        Some(actual) => Err(XlsxReadError::new(XlsxErrorCode::UnsupportedContentType)
            .with_detail(actual.to_owned())
            .at_source(part.source_id())),
        None => Err(XlsxReadError::new(XlsxErrorCode::InvalidContentTypes)
            .with_detail(detail::MISSING_CONTENT_TYPE)
            .at_source(part.source_id())),
    }
}

fn ensure_content_type_one_of(
    content_types: &ContentTypes,
    part: &PartPath,
    expected: &[&str],
) -> Result<(), XlsxReadError> {
    match content_types.content_type(part) {
        Some(actual) if expected.contains(&actual) => Ok(()),
        Some(actual) => Err(XlsxReadError::new(XlsxErrorCode::UnsupportedContentType)
            .with_detail(actual.to_owned())
            .at_source(part.source_id())),
        None => Err(XlsxReadError::new(XlsxErrorCode::InvalidContentTypes)
            .with_detail(detail::MISSING_CONTENT_TYPE)
            .at_source(part.source_id())),
    }
}

fn compression_ratio_exceeded(uncompressed: u64, compressed: u64, maximum: u64) -> bool {
    uncompressed > 0
        && (compressed == 0
            || u128::from(uncompressed) > u128::from(compressed) * u128::from(maximum))
}

fn io_error(error: std::io::Error) -> XlsxReadError {
    XlsxReadError::new(XlsxErrorCode::Io).with_cause(error)
}

fn zip_error(error: zip::result::ZipError) -> XlsxReadError {
    XlsxReadError::new(XlsxErrorCode::InvalidZip).with_cause(error)
}
