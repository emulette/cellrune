mod alternate_content;
mod auto_filter;
mod cell_value;
pub(in crate::xlsx) mod comments;
mod data_validation;
mod defined_name;
mod external_link;
mod formula_cell;
mod formula_reference;
mod hyperlink;
mod merge;
mod metadata;
mod phonetic;
mod shared_strings;
mod style_formats;
mod styles;
mod table;
mod threaded_comments;
mod workbook_xml;
mod worksheet;
mod worksheet_cell;

pub(crate) use formula_reference::shift_formula as shift_shared_formula;

#[cfg(test)]
mod formula_tests;
#[cfg(test)]
mod sheet_tab_tests;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{Cursor, Read, Seek};
use std::path::Path;
use std::sync::Arc;

use self::phonetic::PhoneticReadBudget;
use self::shared_strings::SharedStrings;
use self::styles::Styles;
use super::error::{compatibility, detail};
use super::package::{
    AnnotationRelationships, OpenedPackage, OptionalPart, PackageSummary, PartPath,
    WorkbookPackageKind, open_package,
};
use super::{ReadOptions, XlsxErrorCode, XlsxReadError};
use crate::calculation::external_books::ExternalBooks;
use crate::workbook::{
    NonWorksheetTab, NonWorksheetTabs, SheetBuilder, TableRangeIndex, WorkbookSnapshotInput,
};
use crate::{
    CellContent, Comment, DefinedName, Diagnostic, DiagnosticCode, DiagnosticSeverity,
    DocumentPresentation, FormulaText, InputHash, Provenance, ProviderIdentity, Sheet, SheetId,
    SourceLocation, TableId, WorkbookSnapshot, WorkbookSource, WorkbookSourceKind,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PresentationCapture {
    None,
    Document,
}

pub(super) struct ReadWorkbook {
    pub(super) workbook: WorkbookSnapshot,
    pub(super) presentation: DocumentPresentation,
    pub(super) package_summary: PackageSummary,
    pub(super) workbook_part: PartPath,
    pub(super) worksheet_parts: BTreeMap<SheetId, PartPath>,
    pub(super) table_parts: BTreeMap<TableId, PartPath>,
    pub(super) chart_parts: Vec<PartPath>,
    pub(super) link_parts: Vec<PartPath>,
    pub(super) pivot_cache_parts: Vec<PartPath>,
    pub(super) package_kind: WorkbookPackageKind,
}

/// Reads workbook metadata, sparse literal cells, formulas, and saved results from a bounded XLSX
/// stream.
///
/// The snapshot carries no cell formats, column widths, row heights, phonetics, or frozen panes;
/// [`crate::open_xlsx_document`] reads those as well.
///
/// # Package
///
/// Workbooks, templates, and add-ins are read, macro-enabled or not. Part names match regardless of
/// ASCII case, and namespaces may use any prefix. An archive entry whose name is no part name, a
/// content-type override naming one, and a relationship of a type the reader does not follow whose
/// target does not resolve are skipped.
///
/// In the styles part, `mc:AlternateContent` reads as its first choice whose required namespaces
/// are SpreadsheetML or Markup Compatibility, else as its fallback.
///
/// # Cells
///
/// A row or cell without a reference follows the previous one. An empty `<v/>` leaves a literal
/// cell without a value, except that a `str` cell reads as empty text. `_xHHHH_` escapes in text
/// are decoded, and the writers encode a character XML cannot carry the same way.
///
/// An ISO 8601 date cell (`t="d"`) reads as a serial in the workbook's date system. It holds
/// `YYYY-MM-DD`, `YYYY-MM-DDThh:mm[:ss[.fff]]`, or `hh:mm[:ss[.fff]]`, optionally followed by `Z`
/// and surrounded by ASCII whitespace. As in Excel, `24:00` ends the day, the end of 9999-12-31
/// reads as 0, 1900-02-29 exists, and a date before the first day of the date system reads as
/// `#VALUE!`.
///
/// A literal that does not fit its cell type fails with [`XlsxErrorCode::InvalidCellValue`], while
/// such a saved formula result reads as [`crate::SavedResult::Invalid`].
///
/// A cell of a shared formula holds the group's formula moved to its position, where a relative
/// reference that passes the edge of the grid wraps to the opposite edge. A formula element without
/// text inside the range of an array formula read before it is a cell of that array, not a formula.
///
/// # Errors
///
/// Returns an [`XlsxReadError`] when the package cannot be read into a valid bounded workbook
/// snapshot.
pub fn read_xlsx<R: Read + Seek>(
    reader: R,
    options: ReadOptions,
) -> Result<WorkbookSnapshot, XlsxReadError> {
    read_xlsx_with_identity(
        reader,
        options,
        WorkbookSourceKind::Reader,
        None,
        PresentationCapture::None,
        &BTreeSet::new(),
    )
    .map(|result| result.workbook)
}

/// Opens and reads an XLSX workbook from a filesystem path, as [`read_xlsx`] does, without
/// retaining the host path.
///
/// # Errors
///
/// Returns an [`XlsxReadError`] when the file cannot be opened or its contents cannot be read into
/// a valid bounded workbook snapshot.
pub fn read_xlsx_path(
    path: impl AsRef<Path>,
    options: ReadOptions,
) -> Result<WorkbookSnapshot, XlsxReadError> {
    let reader = File::open(path)
        .map_err(|error| XlsxReadError::new(XlsxErrorCode::Io).with_cause(error))?;
    read_xlsx_with_identity(
        reader,
        options,
        WorkbookSourceKind::Path,
        None,
        PresentationCapture::None,
        &BTreeSet::new(),
    )
    .map(|result| result.workbook)
}

/// Reads workbook metadata, sparse cells, formulas, and saved results from in-memory XLSX bytes, as
/// [`read_xlsx`] does.
///
/// # Errors
///
/// Returns an [`XlsxReadError`] when `bytes` do not contain a valid bounded workbook.
pub fn read_xlsx_bytes(
    bytes: &[u8],
    options: ReadOptions,
) -> Result<WorkbookSnapshot, XlsxReadError> {
    read_xlsx_with_identity(
        Cursor::new(bytes),
        options,
        WorkbookSourceKind::Bytes,
        None,
        PresentationCapture::None,
        &BTreeSet::new(),
    )
    .map(|result| result.workbook)
}

/// The worksheet an unread worksheet part reads as.
const UNREAD_WORKSHEET: &str = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData/></worksheet>"#;

/// Reads a workbook; each worksheet part in `unread_worksheets` reads as an empty worksheet, as
/// output verification does for the parts a save copied unchanged.
pub(super) fn read_xlsx_with_identity<R: Read + Seek>(
    reader: R,
    options: ReadOptions,
    source_kind: WorkbookSourceKind,
    input_hash: Option<InputHash>,
    capture: PresentationCapture,
    unread_worksheets: &BTreeSet<PartPath>,
) -> Result<ReadWorkbook, XlsxReadError> {
    let mut package = open_package(reader, options)?;
    let limits = package.limits();

    let workbook_part = package.workbook_part().clone();
    let workbook_bytes = package.read_part(&workbook_part)?;
    let workbook = workbook_xml::parse(&workbook_bytes, &workbook_part, limits)?;

    let styles = read_styles(&mut package)?;
    let mut phonetic_budget = PhoneticReadBudget::default();
    let shared_strings = read_shared_strings(
        &mut package,
        capture,
        styles.font_count(),
        &mut phonetic_budget,
    )?;
    let cell_metadata = read_cell_metadata(&mut package)?;
    let mut diagnostics = compatibility_diagnostics(&package, &workbook_part)?;
    for name in &workbook.superseded_defined_names {
        diagnostics.push(compatibility_diagnostic(
            compatibility::SUPERSEDED_DEFINED_NAME_CODE,
            format!(
                "{}: {}",
                compatibility::SUPERSEDED_DEFINED_NAME_MESSAGE,
                name.name()
            ),
            &workbook_part,
        )?);
    }
    let mut presentation = DocumentPresentation::default();
    let mut sheets = Vec::with_capacity(workbook.sheets.len());
    let mut worksheet_parts = BTreeMap::new();
    let mut table_parts = BTreeMap::new();
    let mut used_relationships = BTreeSet::new();
    let mut total_cells = 0_u64;
    let mut total_cell_text_bytes = 0_u64;
    let mut total_merged_ranges = 0_u64;
    let mut total_tables = 0_u64;
    let defined_name_keys = workbook
        .defined_names
        .iter()
        .map(|name| Box::<str>::from(name.lookup_key()))
        .collect::<BTreeSet<_>>();
    let mut seen_table_ids = BTreeSet::<TableId>::new();
    let mut seen_table_display_names = BTreeSet::<Box<str>>::new();
    let mut total_formula_bytes = workbook
        .defined_names
        .iter()
        .map(|name| name.formula().as_str().len() as u64)
        .fold(0_u64, u64::saturating_add);
    if total_formula_bytes > limits.max_total_formula_bytes() {
        return Err(XlsxReadError::new(XlsxErrorCode::TotalFormulaBytesTooLarge)
            .with_observed(total_formula_bytes)
            .at_source(workbook_part.source_id()));
    }
    let mut non_worksheet_tabs = Vec::new();
    let has_comment_parts = package.has_comment_parts();
    let mut pending_annotations = Vec::new();
    for (position, metadata) in workbook.sheets.into_iter().enumerate() {
        let Some(worksheet_part) = package.worksheet_part(&metadata.relationship_id).cloned()
        else {
            // A sheet with an empty relationship ID is an Excel 5 module sheet.
            if !metadata.relationship_id.is_empty()
                && !package.is_non_worksheet_sheet(&metadata.relationship_id)
            {
                return Err(XlsxReadError::new(XlsxErrorCode::MissingSheetRelationship)
                    .with_detail(detail::UNKNOWN_SHEET_RELATIONSHIP)
                    .at_source(workbook_part.source_id()));
            }
            diagnostics.push(compatibility_diagnostic(
                compatibility::NON_WORKSHEET_SHEET_CODE,
                format!(
                    "{}: {}",
                    compatibility::NON_WORKSHEET_SHEET_MESSAGE,
                    metadata.name.as_str()
                ),
                &workbook_part,
            )?);
            non_worksheet_tabs.push(NonWorksheetTab::new(
                position,
                metadata.id,
                metadata.name,
                metadata.visibility,
            ));
            continue;
        };
        worksheet_parts.insert(metadata.id, worksheet_part.clone());
        used_relationships.insert(metadata.relationship_id);
        let worksheet_bytes = if unread_worksheets.contains(&worksheet_part) {
            UNREAD_WORKSHEET.as_bytes().to_vec()
        } else {
            package.read_part(&worksheet_part)?
        };
        let mut sheet_builder = SheetBuilder::new(metadata.id, metadata.name, metadata.visibility);
        let mut table_relationship_ids = Vec::new();
        let mut hyperlinks = Vec::new();
        worksheet::parse(
            &worksheet_bytes,
            &worksheet_part,
            limits,
            worksheet::WorksheetResources {
                shared_strings: shared_strings.as_ref(),
                date_system: workbook.date_system,
                styles: &styles,
                cell_metadata: cell_metadata.as_ref(),
            },
            capture,
            worksheet::WorksheetOutput {
                sheet: &mut sheet_builder,
                total_cells: &mut total_cells,
                total_formula_bytes: &mut total_formula_bytes,
                total_cell_text_bytes: &mut total_cell_text_bytes,
                total_merged_ranges: &mut total_merged_ranges,
                total_tables: &mut total_tables,
                presentation: &mut presentation,
                phonetic_budget: &mut phonetic_budget,
                diagnostics: &mut diagnostics,
                table_relationship_ids: &mut table_relationship_ids,
                hyperlinks: &mut hyperlinks,
            },
        )?;
        let mut sheet = sheet_builder.finish();
        read_sheet_tables(SheetTableContext {
            package: &mut package,
            worksheet_part: &worksheet_part,
            table_relationship_ids: &table_relationship_ids,
            sheet: &mut sheet,
            defined_name_keys: &defined_name_keys,
            seen_table_ids: &mut seen_table_ids,
            seen_table_display_names: &mut seen_table_display_names,
            accepted_table_parts: &mut table_parts,
            total_formula_bytes: &mut total_formula_bytes,
            diagnostics: &mut diagnostics,
        })?;
        pending_annotations.push((sheets.len(), worksheet_part.clone(), hyperlinks));
        sheets.push(sheet);
    }
    // Annotation parts are optional, so they are read only after every required part and never
    // spend budget a required part needs.
    let mut persons = None;
    for (index, worksheet_part, hyperlinks) in pending_annotations {
        read_sheet_annotations(
            &mut package,
            &worksheet_part,
            hyperlinks,
            has_comment_parts,
            &mut persons,
            &mut sheets[index],
            &mut presentation,
        )?;
    }
    presentation.set_style_formats(styles.into_cell_formats());
    if used_relationships.len() != package.worksheet_count() {
        return Err(
            XlsxReadError::new(XlsxErrorCode::InvalidWorkbook).at_source(workbook_part.source_id())
        );
    }

    let external_books = read_external_books(
        &mut package,
        &workbook.external_references,
        &workbook.defined_names,
        &sheets,
        external_link::ExternalLinkBudget {
            sheets: limits.max_sheets(),
            cells: limits.max_total_cells().saturating_sub(total_cells),
            text_bytes: limits
                .max_total_cell_text_bytes()
                .saturating_sub(total_cell_text_bytes),
        },
    );
    let provider = ProviderIdentity::new(env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"))
        .map_err(|error| XlsxReadError::new(XlsxErrorCode::InvalidWorkbook).with_cause(error))?;
    let package_summary = package.summary();
    let package_kind = package.workbook_kind();
    let workbook = WorkbookSnapshot::new_with_input(WorkbookSnapshotInput {
        sheets,
        non_worksheet_tabs: NonWorksheetTabs::new(non_worksheet_tabs),
        defined_names: workbook.defined_names,
        diagnostics,
        date_system: workbook.date_system,
        calculation_hints: workbook.calculation_hints,
        source: WorkbookSource::new(source_kind, Some(package.archive_bytes())),
        provenance: Provenance::new(provider, input_hash),
    })
    .map_err(|error| {
        XlsxReadError::new(XlsxErrorCode::InvalidWorkbook)
            .at_source(workbook_part.source_id())
            .with_cause(error)
    })?
    .with_external_books(Arc::new(external_books));
    Ok(ReadWorkbook {
        workbook,
        presentation,
        package_summary,
        workbook_part,
        worksheet_parts,
        table_parts,
        chart_parts: package.chart_parts(),
        link_parts: package.link_parts(),
        pivot_cache_parts: package.pivot_cache_definition_parts(),
        package_kind,
    })
}

/// Reads the stored cells of the workbooks this one links to. Calculation can do without them, so a
/// part that does not read or exceeds what is left of the limits leaves its workbook without
/// cells instead of failing the read.
fn read_external_books<R: Read + Seek>(
    package: &mut OpenedPackage<R>,
    references: &[Option<Box<str>>],
    defined_names: &[DefinedName],
    sheets: &[Sheet],
    mut remaining: external_link::ExternalLinkBudget,
) -> ExternalBooks {
    let limits = package.limits();
    let books = references
        .iter()
        .map(|relationship_id| {
            let part = package
                .external_link_part(relationship_id.as_deref()?)?
                .clone();
            let OptionalPart::Read(bytes) = package.read_optional_part(&part) else {
                return None;
            };
            external_link::parse(&bytes, &part, limits, &mut remaining).ok()
        })
        .map(Option::unwrap_or_default)
        .collect();
    let cell_formulas =
        sheets
            .iter()
            .flat_map(Sheet::cells)
            .filter_map(|cell| match cell.content() {
                CellContent::Formula(formula) => formula.text(),
                CellContent::Literal(_) => None,
            });
    let name_formulas = defined_names.iter().map(DefinedName::formula);
    ExternalBooks::new(
        books,
        cell_formulas.chain(name_formulas).map(FormulaText::as_str),
    )
}

struct SheetTableContext<'a, R: Read + Seek> {
    package: &'a mut OpenedPackage<R>,
    worksheet_part: &'a PartPath,
    table_relationship_ids: &'a [Box<str>],
    sheet: &'a mut Sheet,
    defined_name_keys: &'a BTreeSet<Box<str>>,
    seen_table_ids: &'a mut BTreeSet<TableId>,
    seen_table_display_names: &'a mut BTreeSet<Box<str>>,
    accepted_table_parts: &'a mut BTreeMap<TableId, PartPath>,
    total_formula_bytes: &'a mut u64,
    diagnostics: &'a mut Vec<Diagnostic>,
}

/// Resolves and parses the table parts one worksheet references through `<tableParts>`.
///
/// A relationship id that resolves to no table relationship, an invalid table definition,
/// and a table that violates workbook identity constraints each drop only that table with a
/// warning diagnostic; the read itself keeps going. The worksheet parser has already charged
/// every `<tablePart>` declaration against the workbook-wide table budget.
fn read_sheet_tables<R: Read + Seek>(
    context: SheetTableContext<'_, R>,
) -> Result<(), XlsxReadError> {
    let SheetTableContext {
        package,
        worksheet_part,
        table_relationship_ids,
        sheet,
        defined_name_keys,
        seen_table_ids,
        seen_table_display_names,
        accepted_table_parts,
        total_formula_bytes,
        diagnostics,
    } = context;
    if table_relationship_ids.is_empty() {
        return Ok(());
    }
    let limits = package.limits();
    let table_parts = package.worksheet_table_parts(worksheet_part)?;
    let budget = crate::xlsx::xml::XmlBudget::new(
        limits,
        worksheet_part.source_id(),
        XlsxErrorCode::InvalidWorksheet,
    );
    let mut parsed_tables = Vec::new();
    for relationship_id in table_relationship_ids {
        let Some(part) = table_parts.get(relationship_id) else {
            table::push_invalid_diagnostic(
                diagnostics,
                compatibility::TABLE_UNRESOLVED_RELATIONSHIP,
                sheet.id(),
                &budget,
            )?;
            continue;
        };
        let bytes = package.read_part(part)?;
        let Some(parsed) = table::parse(
            &bytes,
            part,
            limits,
            sheet.id(),
            total_formula_bytes,
            diagnostics,
        )?
        else {
            continue;
        };
        parsed_tables.push((parsed, part.clone()));
    }
    let mut tables = Vec::new();
    let mut accepted_ranges = TableRangeIndex::default();
    let mut programmatic_names = BTreeSet::<Box<str>>::new();
    for (parsed, part) in parsed_tables {
        if seen_table_ids.contains(&parsed.id()) {
            table::push_table_diagnostic(
                diagnostics,
                compatibility::TABLE_DUPLICATE_ID_CODE,
                compatibility::TABLE_DUPLICATE_ID_MESSAGE,
                &parsed.id().get().to_string(),
                sheet.id(),
                &budget,
            )?;
            continue;
        }
        let display_key = parsed.display_name().lookup_key();
        if defined_name_keys.contains(display_key) {
            table::push_table_diagnostic(
                diagnostics,
                compatibility::TABLE_DEFINED_NAME_CONFLICT_CODE,
                compatibility::TABLE_DEFINED_NAME_CONFLICT_MESSAGE,
                parsed.display_name().as_str(),
                sheet.id(),
                &budget,
            )?;
            continue;
        }
        if seen_table_display_names.contains(display_key) {
            table::push_table_diagnostic(
                diagnostics,
                compatibility::TABLE_DUPLICATE_DISPLAY_NAME_CODE,
                compatibility::TABLE_DUPLICATE_DISPLAY_NAME_MESSAGE,
                parsed.display_name().as_str(),
                sheet.id(),
                &budget,
            )?;
            continue;
        }
        let programmatic_key = parsed.name().lookup_key();
        if programmatic_names.contains(programmatic_key) {
            table::push_table_diagnostic(
                diagnostics,
                compatibility::TABLE_DUPLICATE_PROGRAMMATIC_NAME_CODE,
                compatibility::TABLE_DUPLICATE_PROGRAMMATIC_NAME_MESSAGE,
                parsed.name().as_str(),
                sheet.id(),
                &budget,
            )?;
            continue;
        }
        if accepted_ranges.intersects(parsed.range()) {
            table::push_table_diagnostic(
                diagnostics,
                compatibility::TABLE_OVERLAP_CODE,
                compatibility::TABLE_OVERLAP_MESSAGE,
                parsed.display_name().as_str(),
                sheet.id(),
                &budget,
            )?;
            continue;
        }
        accepted_ranges.insert(parsed.range(), ());
        seen_table_ids.insert(parsed.id());
        seen_table_display_names.insert(Box::from(display_key));
        programmatic_names.insert(Box::from(programmatic_key));
        accepted_table_parts.insert(parsed.id(), part);
        tables.push(parsed);
    }
    sheet.set_tables(tables);
    Ok(())
}

/// Resolves the external targets of a worksheet's hyperlinks and reads its comments and threaded
/// comments parts. A threaded comment replaces the placeholder note Excel writes for its cell in
/// the comments part; `persons`, the authors' display names, is read once for the workbook.
///
/// None was read before hyperlinks and comments were modeled, so a relationship or comments
/// part that does not read leaves the sheet without them instead of failing the read, and one
/// that would exceed what remains of `max_total_uncompressed_bytes` is not read and leaves an
/// `xlsx.annotations.skipped` presentation diagnostic.
fn read_sheet_annotations<R: Read + Seek>(
    package: &mut OpenedPackage<R>,
    worksheet_part: &PartPath,
    hyperlinks: Vec<hyperlink::PendingHyperlink>,
    has_comment_parts: bool,
    persons: &mut Option<BTreeMap<Box<str>, Box<str>>>,
    sheet: &mut Sheet,
    presentation: &mut DocumentPresentation,
) -> Result<(), XlsxReadError> {
    let mut skipped = false;
    let relationships = if has_comment_parts
        || hyperlinks
            .iter()
            .any(hyperlink::PendingHyperlink::has_relationship)
    {
        package
            .worksheet_annotation_relationships(worksheet_part)
            .unwrap_or_else(|| {
                skipped = true;
                AnnotationRelationships::default()
            })
    } else {
        AnnotationRelationships::default()
    };
    let limits = package.limits();
    let mut read = |package: &mut OpenedPackage<R>, part: Option<PartPath>| match part
        .map(|part| (package.read_optional_part(&part), part))
    {
        Some((OptionalPart::Read(bytes), part)) => Some((bytes, part)),
        Some((OptionalPart::OverBudget, _)) => {
            skipped = true;
            None
        }
        Some((OptionalPart::Unreadable, _)) | None => None,
    };
    let mut comments = read(package, relationships.comments)
        .map(|(bytes, part)| comments::parse(&bytes, &part, limits).unwrap_or_default())
        .unwrap_or_default();
    if let Some((bytes, part)) = read(package, relationships.threaded_comments) {
        if persons.is_none() {
            let persons_part = package.persons_part();
            let names = read(package, persons_part)
                .and_then(|(bytes, part)| {
                    threaded_comments::parse_persons(&bytes, &part, limits).ok()
                })
                .unwrap_or_default();
            *persons = Some(names);
        }
        let names = persons.as_ref().map_or_else(BTreeMap::new, Clone::clone);
        let threads = threaded_comments::parse(&bytes, &part, limits, &names).unwrap_or_default();
        comments.retain(|note| {
            threads
                .iter()
                .all(|thread| thread.address() != note.address())
        });
        comments.extend(threads);
        comments.sort_by_key(Comment::address);
    }
    sheet.set_annotations(
        hyperlinks
            .into_iter()
            .map(|hyperlink| hyperlink.resolve(&relationships.targets))
            .collect(),
        comments,
    );
    if skipped {
        let code =
            DiagnosticCode::new(compatibility::ANNOTATIONS_SKIPPED_CODE).map_err(|error| {
                XlsxReadError::new(XlsxErrorCode::InvalidWorkbook).with_cause(error)
            })?;
        presentation.push_diagnostic(
            Diagnostic::new(
                code,
                DiagnosticSeverity::Warning,
                compatibility::ANNOTATIONS_SKIPPED_MESSAGE,
                Some(SourceLocation::sheet(
                    worksheet_part.source_id().clone(),
                    sheet.id(),
                )),
            )
            .map_err(|error| {
                XlsxReadError::new(XlsxErrorCode::InvalidWorkbook).with_cause(error)
            })?,
        );
    }
    Ok(())
}

fn read_cell_metadata<R: Read + Seek>(
    package: &mut OpenedPackage<R>,
) -> Result<Option<metadata::CellMetadata>, XlsxReadError> {
    let Some(part) = package.metadata_part().cloned() else {
        return Ok(None);
    };
    let bytes = package.read_part(&part)?;
    metadata::parse(&bytes, &part, package.limits()).map(Some)
}

fn compatibility_diagnostics<R: Read + Seek>(
    package: &OpenedPackage<R>,
    workbook_part: &super::package::PartPath,
) -> Result<Vec<Diagnostic>, XlsxReadError> {
    let mut diagnostics = Vec::new();
    if package.has_external_links() {
        diagnostics.push(compatibility_diagnostic(
            compatibility::EXTERNAL_LINK_CODE,
            compatibility::EXTERNAL_LINK_MESSAGE,
            workbook_part,
        )?);
    }
    if package.has_macros() {
        diagnostics.push(compatibility_diagnostic(
            compatibility::MACRO_CODE,
            compatibility::MACRO_MESSAGE,
            workbook_part,
        )?);
    }
    Ok(diagnostics)
}

fn compatibility_diagnostic(
    code: &'static str,
    message: impl Into<String>,
    workbook_part: &super::package::PartPath,
) -> Result<Diagnostic, XlsxReadError> {
    let code = DiagnosticCode::new(code)
        .map_err(|error| XlsxReadError::new(XlsxErrorCode::InvalidWorkbook).with_cause(error))?;
    Diagnostic::new(
        code,
        DiagnosticSeverity::Warning,
        message,
        Some(SourceLocation::source(workbook_part.source_id())),
    )
    .map_err(|error| XlsxReadError::new(XlsxErrorCode::InvalidWorkbook).with_cause(error))
}

fn read_styles<R: Read + Seek>(package: &mut OpenedPackage<R>) -> Result<Styles, XlsxReadError> {
    let Some(part) = package.styles_part().cloned() else {
        return Ok(Styles::default());
    };
    let bytes = package.read_part(&part)?;
    styles::parse(&bytes, &part, package.limits())
}

fn read_shared_strings<R: Read + Seek>(
    package: &mut OpenedPackage<R>,
    capture: PresentationCapture,
    font_count: u32,
    phonetic_budget: &mut PhoneticReadBudget,
) -> Result<Option<SharedStrings>, XlsxReadError> {
    let Some(part) = package.shared_strings_part().cloned() else {
        return Ok(None);
    };
    let bytes = package.read_part(&part)?;
    shared_strings::parse(
        &bytes,
        &part,
        package.limits(),
        capture,
        font_count,
        phonetic_budget,
    )
    .map(Some)
}
