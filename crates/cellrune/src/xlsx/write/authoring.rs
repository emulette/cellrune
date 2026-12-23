use std::io::Write;
use std::path::Path;

use super::canonical::write_canonical_draft;
use super::document_authoring::write_document_draft;
use super::document_edits::write_document_edits;
use super::{
    EditWriteReport, EditedWorkbook, RecalculatedWorkbook, RecalculationWriteOptions, WriteOptions,
    WriteReport, XlsxWriteError, XlsxWriteErrorCode,
};
use crate::{CalculationSnapshot, WorkbookDraft};

/// Calculates materialization output for a draft and returns a verified XLSX or XLSM archive.
///
/// New drafts use the canonical XLSX producer, whose output for the same draft and calculation is
/// the same bytes. Drafts created from an [`crate::XlsxDocument`] preserve that package and its
/// kind.
///
/// # Deleted and hidden sheets
///
/// Deleting a sheet from a document's draft removes its parts and every part only deleted sheets
/// reached, including a pivot cache whose pivot tables all went. In the parts that stay, a
/// reference to the sheet becomes `#REF!`, a sparkline loses its data source, and an internal
/// hyperlink keeps its location. When the active tab is deleted or hidden, the nearest visible tab
/// after it becomes active, else the nearest before it. A new workbook opens on its first visible
/// sheet.
///
/// # Errors
///
/// Returns an [`XlsxWriteError`] when the calculation is stale, incomplete under the selected
/// policy, cannot be represented safely, or the completed package fails verification.
/// [`XlsxWriteErrorCode::UnsupportedPreservation`] reports content that cannot be written without
/// loss:
///
/// - In a new draft, a table with metadata the model does not carry, a query or XML table, a table
///   using differential formats or a custom table style, or a header that does not match its cells.
/// - In a document's draft, an added or replaced dynamic-array formula, a frozen-pane edit on a
///   right-to-left sheet, a phonetic edit of rich text, or a new style where the styles part uses
///   `mc:AlternateContent`.
/// - A deleted sheet that a remaining pivot cache, pivot chart, form control, linked shape, or data
///   consolidation reads, or one holding a table or pivot table in a workbook with slicers or
///   timelines.
pub fn write_xlsx_draft_bytes(
    draft: &WorkbookDraft,
    calculation: &CalculationSnapshot,
    options: RecalculationWriteOptions,
) -> Result<RecalculatedWorkbook, XlsxWriteError> {
    if draft.is_document_backed() {
        return write_document_draft(draft, calculation, options);
    }
    write_canonical_draft(draft, calculation, options)
}

/// Writes a fully prepared draft archive to an output sink.
///
/// The complete package is prepared and verified before the supplied writer is touched.
///
/// # Errors
///
/// Returns an [`XlsxWriteError`] for preparation failures or when the output cannot be written
/// and flushed.
pub fn write_xlsx_draft<W: Write>(
    draft: &WorkbookDraft,
    calculation: &CalculationSnapshot,
    writer: &mut W,
    options: RecalculationWriteOptions,
) -> Result<WriteReport, XlsxWriteError> {
    let output = write_xlsx_draft_bytes(draft, calculation, options)?;
    writer.write_all(output.bytes()).map_err(io_error)?;
    writer.flush().map_err(io_error)?;
    let (_, report) = output.into_parts();
    Ok(report)
}

/// Saves a verified draft package to a new path or explicitly replaces the destination.
///
/// # Errors
///
/// Returns an [`XlsxWriteError`] when package preparation fails, the destination kind is wrong,
/// the destination exists without replacement permission, or the atomic Save As operation fails.
pub fn write_xlsx_draft_path(
    draft: &WorkbookDraft,
    calculation: &CalculationSnapshot,
    path: impl AsRef<Path>,
    options: RecalculationWriteOptions,
) -> Result<WriteReport, XlsxWriteError> {
    let output = write_xlsx_draft_bytes(draft, calculation, options)?;
    output.save_path(path, options.write_options())?;
    let (_, report) = output.into_parts();
    Ok(report)
}

/// Writes the edits of a draft opened from a document into its preserved package without
/// calculating, and returns the verified archive.
///
/// Formulas the edits can affect have their saved results removed and the output asks the host to
/// recalculate on open; every other saved result and every untouched part keep their source bytes.
/// When no formula is affected, it adds no such request. The calculation chain stays while every
/// formula keeps its cell and array kind. Deleted and hidden sheets are saved as
/// [`write_xlsx_draft_bytes`] describes.
///
/// # Affected formulas
///
/// An edit affects the formulas it writes and those that:
///
/// - Refer to an edited or removed cell, a changed table, or an added, renamed, or deleted sheet.
/// - Name a changed defined name, directly or through other names.
/// - Use SHEET, SHEETS, CELL, or a 3-D reference, when the sheet list or tab order changed.
/// - Stand on or name a sheet whose rows or columns moved.
/// - Saved `#SPILL!`, when a cell was cleared.
/// - Depend on an affected formula.
///
/// Formulas whose references are only known after evaluation count as affected whenever anything
/// changed: INDIRECT, an OFFSET or range end that needs calculation, a formula without text or one
/// that cannot be parsed, and a call with arguments its function does not accept. Every formula is
/// affected when the date system or calculation hints changed, or when the dependency analysis
/// exceeds its limit.
///
/// # Errors
///
/// Returns an [`XlsxWriteError`] when the draft was not opened from a document
/// ([`XlsxWriteErrorCode::InvalidPackagePlan`]), an edit cannot be represented safely, as
/// [`write_xlsx_draft_bytes`] lists, a write limit is exceeded, or the completed package fails
/// verification.
pub fn write_xlsx_draft_edits_bytes(
    draft: &WorkbookDraft,
    options: WriteOptions,
) -> Result<EditedWorkbook, XlsxWriteError> {
    write_document_edits(draft, options)
}

/// Writes a draft's edits, prepared and verified as by [`write_xlsx_draft_edits_bytes`], to an
/// output sink.
///
/// # Errors
///
/// Returns an [`XlsxWriteError`] for preparation failures or when the output cannot be written
/// and flushed.
pub fn write_xlsx_draft_edits<W: Write>(
    draft: &WorkbookDraft,
    writer: &mut W,
    options: WriteOptions,
) -> Result<EditWriteReport, XlsxWriteError> {
    let output = write_xlsx_draft_edits_bytes(draft, options)?;
    writer.write_all(output.bytes()).map_err(io_error)?;
    writer.flush().map_err(io_error)?;
    let (_, report) = output.into_parts();
    Ok(report)
}

/// Saves a draft's edits, prepared and verified as by [`write_xlsx_draft_edits_bytes`], to a new
/// path or explicitly replaces the destination.
///
/// # Errors
///
/// Returns an [`XlsxWriteError`] when package preparation fails, the destination kind is wrong,
/// the destination exists without replacement permission, or the atomic Save As operation fails.
pub fn write_xlsx_draft_edits_path(
    draft: &WorkbookDraft,
    path: impl AsRef<Path>,
    options: WriteOptions,
) -> Result<EditWriteReport, XlsxWriteError> {
    let output = write_xlsx_draft_edits_bytes(draft, options)?;
    output.save_path(path, options)?;
    let (_, report) = output.into_parts();
    Ok(report)
}

fn io_error(error: std::io::Error) -> XlsxWriteError {
    XlsxWriteError::new(XlsxWriteErrorCode::Io).with_cause(error)
}
