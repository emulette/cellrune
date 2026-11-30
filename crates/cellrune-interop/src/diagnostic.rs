//! Compatibility diagnostics a workbook read or write reported.

use cellrune::{Diagnostic, DiagnosticSeverity, WorkbookSnapshot};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Most diagnostics a save report lists; the rest are counted in `diagnostic_count` only.
pub const MAX_WRITE_REPORT_DIAGNOSTICS: usize = 100;

/// Bounded request for one page of a workbook-wide list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbookPageRequestDto {
    /// Zero-based entry offset.
    #[serde(default)]
    pub offset: u64,
    /// Page size; zero selects the default, with a hard maximum of 10,000.
    #[serde(default)]
    #[schemars(range(max = 10_000))]
    pub limit: u32,
}

/// One compatibility or capability diagnostic, separate from cell values.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DiagnosticDto {
    /// Stable lowercase dotted code, such as `xlsx.external_links`.
    pub code: String,
    /// `info`, `warning`, or `error`.
    pub severity: String,
    /// Human-readable message.
    pub message: String,
    /// Where the diagnostic applies, when it names a place.
    pub location: Option<DiagnosticLocationDto>,
}

/// The package part, and the sheet and cell within it, a diagnostic names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DiagnosticLocationDto {
    /// Package part or other source unit, such as `/xl/workbook.xml`.
    pub source: String,
    /// Stable sheet ID, when the diagnostic names a sheet.
    pub sheet_id: Option<u32>,
    /// Current name of that sheet, or `None` when the workbook no longer has it.
    pub sheet_name: Option<String>,
    /// A1 cell address, when the diagnostic names a cell.
    pub cell: Option<String>,
    /// Zero-based byte offset within the source, when known.
    pub byte_offset: Option<u64>,
}

/// One page of the diagnostics reading the workbook reported, workbook diagnostics before
/// presentation diagnostics.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DiagnosticPageDto {
    /// Interop schema version.
    pub schema_version: u32,
    /// Number of read diagnostics.
    pub total: u64,
    /// Offset represented by the first returned diagnostic.
    pub offset: u64,
    /// Offset for the next page, or `None` at the end.
    pub next_offset: Option<u64>,
    /// Returned diagnostics.
    pub entries: Vec<DiagnosticDto>,
}

pub(crate) fn diagnostic_dto(
    workbook: &WorkbookSnapshot,
    diagnostic: &Diagnostic,
) -> DiagnosticDto {
    DiagnosticDto {
        code: diagnostic.code().as_str().to_owned(),
        severity: match diagnostic.severity() {
            DiagnosticSeverity::Info => "info",
            DiagnosticSeverity::Warning => "warning",
            DiagnosticSeverity::Error => "error",
        }
        .to_owned(),
        message: diagnostic.message().to_owned(),
        location: diagnostic.location().map(|location| DiagnosticLocationDto {
            source: location.source_id().as_str().to_owned(),
            sheet_id: location.sheet_id().map(|sheet_id| sheet_id.get()),
            sheet_name: location
                .sheet_id()
                .and_then(|sheet_id| workbook.sheet_by_id(sheet_id))
                .map(|sheet| sheet.name().as_str().to_owned()),
            cell: location.cell_address().map(|cell| cell.to_string()),
            byte_offset: location.byte_offset(),
        }),
    }
}
