use cellrune_interop::{DiagnosticDto, DiagnosticPageDto};
use napi_derive::napi;

#[napi(object)]
pub struct NativeDiagnosticPage {
    pub schema_version: u32,
    pub total: f64,
    pub offset: f64,
    pub next_offset: Option<f64>,
    pub entries: Vec<NativeDiagnostic>,
}

#[napi(object)]
pub struct NativeDiagnostic {
    pub code: String,
    pub severity: String,
    pub message: String,
    pub location: Option<NativeDiagnosticLocation>,
}

#[napi(object)]
pub struct NativeDiagnosticLocation {
    pub source: String,
    pub sheet_id: Option<u32>,
    pub sheet_name: Option<String>,
    pub cell: Option<String>,
    pub byte_offset: Option<f64>,
}

pub(crate) fn diagnostic_page(value: DiagnosticPageDto) -> NativeDiagnosticPage {
    NativeDiagnosticPage {
        schema_version: value.schema_version,
        total: value.total as f64,
        offset: value.offset as f64,
        next_offset: value.next_offset.map(|offset| offset as f64),
        entries: value.entries.into_iter().map(diagnostic).collect(),
    }
}

pub(crate) fn diagnostic(value: DiagnosticDto) -> NativeDiagnostic {
    NativeDiagnostic {
        code: value.code,
        severity: value.severity,
        message: value.message,
        location: value.location.map(|location| NativeDiagnosticLocation {
            source: location.source,
            sheet_id: location.sheet_id,
            sheet_name: location.sheet_name,
            cell: location.cell,
            byte_offset: location.byte_offset.map(|offset| offset as f64),
        }),
    }
}
