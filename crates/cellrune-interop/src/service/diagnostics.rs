//! Bounded pages of workbook-wide lists.

use super::WorkbookSession;
use super::query::normalized_limit;
use crate::convert::count_u64;
use crate::diagnostic::diagnostic_dto;
use crate::{DiagnosticPageDto, INTEROP_SCHEMA_VERSION, InteropError, WorkbookPageRequestDto};

/// One bounded slice of a workbook-wide list.
pub(super) struct WorkbookPage<T> {
    pub(super) total: u64,
    pub(super) offset: u64,
    pub(super) next_offset: Option<u64>,
    pub(super) entries: Vec<T>,
}

/// Takes the page `request` selects from `total` entries.
///
/// # Errors
///
/// Returns a typed input error for an excessive page size or an out-of-range offset.
pub(super) fn workbook_page<T>(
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
}
