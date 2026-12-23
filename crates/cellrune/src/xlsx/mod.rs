#![forbid(unsafe_code)]

mod document;
mod error;
mod options;
mod package;
mod reader;
mod write;
pub(crate) use write::{formulas_edits_reach, saved_results_current};
mod xml;
pub(crate) mod xstring;

pub use document::{
    OpenOptions, XlsxDocument, XlsxDocumentKind, open_xlsx_document, open_xlsx_document_bytes,
    open_xlsx_document_path, open_xlsx_document_vec,
};
pub use error::{PhoneticRunLimitKind, ReadOptionsError, XlsxErrorCode, XlsxReadError};
pub use options::{ReadLimits, ReadOptions};
pub use package::{PackageSummary, inspect_package};
pub(crate) use reader::shift_shared_formula;
pub use reader::{read_xlsx, read_xlsx_bytes, read_xlsx_path};
pub use write::{
    EditWriteReport, EditedWorkbook, RecalculatedWorkbook, RecalculationWriteOptions,
    RecalculationWritePolicy, WriteLimits, WriteOptions, WriteOptionsError, WriteProvenance,
    WriteReport, XlsxWriteError, XlsxWriteErrorCode, write_preserved_xlsx_bytes,
    write_recalculated_xlsx, write_recalculated_xlsx_bytes, write_recalculated_xlsx_path,
    write_xlsx_draft, write_xlsx_draft_bytes, write_xlsx_draft_edits, write_xlsx_draft_edits_bytes,
    write_xlsx_draft_edits_path, write_xlsx_draft_path,
};
