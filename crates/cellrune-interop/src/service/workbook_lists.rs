//! Bounded pages of workbook-wide lists.

use cellrune::{DefinedName, DefinedNameScope, WorkbookSnapshot};

use super::WorkbookSession;
use super::query::normalized_limit;
use crate::convert::count_u64;
use crate::diagnostic::diagnostic_dto;
use crate::{
    DefinedNameDto, DefinedNamePageDto, DiagnosticPageDto, INTEROP_SCHEMA_VERSION, InteropError,
    WorkbookPageRequestDto,
};

/// One bounded page of a list.
pub struct WorkbookPage<T> {
    /// Number of entries in the list.
    pub total: u64,
    /// Offset of the first returned entry.
    pub offset: u64,
    /// Offset for the next page, or `None` at the end.
    pub next_offset: Option<u64>,
    /// Entries of this page.
    pub entries: Vec<T>,
}

/// Takes the page `request` selects from `total` entries.
///
/// # Errors
///
/// Returns a typed input error for an excessive page size or an out-of-range offset.
pub fn workbook_page<T>(
    request: WorkbookPageRequestDto,
    total: usize,
    entries: impl Iterator<Item = T>,
) -> Result<WorkbookPage<T>, InteropError> {
    let total = count_u64(total);
    if request.offset > total {
        return Err(InteropError::page_offset());
    }
    let limit = normalized_limit(request.limit)?;
    let entries = entries
        .skip(usize::try_from(request.offset).unwrap_or(usize::MAX))
        .take(limit as usize)
        .collect::<Vec<_>>();
    let consumed = request.offset + count_u64(entries.len());
    Ok(WorkbookPage {
        total,
        offset: request.offset,
        next_offset: (consumed < total).then_some(consumed),
        entries,
    })
}

impl WorkbookSession {
    /// Reads one page of the diagnostics reading the workbook reported: the workbook's, then
    /// its presentation state's.
    ///
    /// # Errors
    ///
    /// Returns a typed input error for an excessive page size or an out-of-range offset.
    pub fn diagnostics(
        &self,
        request: WorkbookPageRequestDto,
    ) -> Result<DiagnosticPageDto, InteropError> {
        let workbook = self.engine.workbook();
        let read = workbook.diagnostics();
        let presentation = self.engine.draft().presentation().diagnostics();
        let page = workbook_page(
            request,
            read.len() + presentation.len(),
            read.iter()
                .chain(presentation)
                .map(|diagnostic| diagnostic_dto(workbook, diagnostic)),
        )?;
        Ok(DiagnosticPageDto {
            schema_version: INTEROP_SCHEMA_VERSION,
            total: page.total,
            offset: page.offset,
            next_offset: page.next_offset,
            entries: page.entries,
        })
    }

    /// Reads one page of the workbook's defined names, workbook-level and sheet-local, in
    /// workbook order.
    ///
    /// # Errors
    ///
    /// Returns a typed input error for an excessive page size or an out-of-range offset.
    pub fn defined_names(
        &self,
        request: WorkbookPageRequestDto,
    ) -> Result<DefinedNamePageDto, InteropError> {
        let workbook = self.engine.workbook();
        let names = workbook.defined_names();
        let page = workbook_page(
            request,
            names.len(),
            names.iter().map(|name| defined_name_dto(workbook, name)),
        )?;
        Ok(DefinedNamePageDto {
            schema_version: INTEROP_SCHEMA_VERSION,
            total: page.total,
            offset: page.offset,
            next_offset: page.next_offset,
            entries: page.entries,
        })
    }
}

fn defined_name_dto(workbook: &WorkbookSnapshot, name: &DefinedName) -> DefinedNameDto {
    DefinedNameDto {
        name: name.name().to_owned(),
        scope_sheet: match name.scope() {
            DefinedNameScope::Workbook => None,
            DefinedNameScope::Sheet(sheet_id) => workbook
                .sheet_by_id(sheet_id)
                .map(|sheet| sheet.name().as_str().to_owned()),
        },
        formula: format!("={}", name.formula().as_str()),
        hidden: name.hidden(),
    }
}
