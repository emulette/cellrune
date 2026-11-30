const OFFICE_DOCUMENT: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument";
const OFFICE_DOCUMENT_STRICT: &str =
    "http://purl.oclc.org/ooxml/officeDocument/relationships/officeDocument";
const WORKSHEET: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet";
const WORKSHEET_STRICT: &str = "http://purl.oclc.org/ooxml/officeDocument/relationships/worksheet";
const CHARTSHEET: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/chartsheet";
const CHARTSHEET_STRICT: &str =
    "http://purl.oclc.org/ooxml/officeDocument/relationships/chartsheet";
const DIALOGSHEET: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/dialogsheet";
const DIALOGSHEET_STRICT: &str =
    "http://purl.oclc.org/ooxml/officeDocument/relationships/dialogsheet";
const MACROSHEET: &str = "http://schemas.microsoft.com/office/2006/relationships/xlMacrosheet";
const INTERNATIONAL_MACROSHEET: &str =
    "http://schemas.microsoft.com/office/2006/relationships/xlIntlMacrosheet";
const STYLES: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles";
const STYLES_STRICT: &str = "http://purl.oclc.org/ooxml/officeDocument/relationships/styles";
const SHARED_STRINGS: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings";
const SHARED_STRINGS_STRICT: &str =
    "http://purl.oclc.org/ooxml/officeDocument/relationships/sharedStrings";
const SHEET_METADATA: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/sheetMetadata";
const SHEET_METADATA_STRICT: &str =
    "http://purl.oclc.org/ooxml/officeDocument/relationships/sheetMetadata";
const EXTERNAL_LINK: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/externalLink";
const EXTERNAL_LINK_STRICT: &str =
    "http://purl.oclc.org/ooxml/officeDocument/relationships/externalLink";
const TABLE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/table";
const TABLE_STRICT: &str = "http://purl.oclc.org/ooxml/officeDocument/relationships/table";
const HYPERLINK: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink";
const HYPERLINK_STRICT: &str = "http://purl.oclc.org/ooxml/officeDocument/relationships/hyperlink";
const COMMENTS: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments";
const COMMENTS_STRICT: &str = "http://purl.oclc.org/ooxml/officeDocument/relationships/comments";
const THREADED_COMMENTS: &str =
    "http://schemas.microsoft.com/office/2017/10/relationships/threadedComment";
const PERSON: &str = "http://schemas.microsoft.com/office/2017/10/relationships/person";
const VBA_PROJECT: &str = "http://schemas.microsoft.com/office/2006/relationships/vbaProject";
const PIVOT_TABLE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/pivotTable";
const PIVOT_TABLE_STRICT: &str =
    "http://purl.oclc.org/ooxml/officeDocument/relationships/pivotTable";
const PIVOT_CACHE_DEFINITION: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/pivotCacheDefinition";
const PIVOT_CACHE_DEFINITION_STRICT: &str =
    "http://purl.oclc.org/ooxml/officeDocument/relationships/pivotCacheDefinition";
const SLICER_CACHE: &str = "http://schemas.microsoft.com/office/2007/relationships/slicerCache";
const TIMELINE_CACHE: &str = "http://schemas.microsoft.com/office/2011/relationships/timelineCache";
const CALC_CHAIN: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/calcChain";
const CALC_CHAIN_STRICT: &str = "http://purl.oclc.org/ooxml/officeDocument/relationships/calcChain";

/// Returns whether the package reader reads relationships of this type, whose targets it
/// therefore resolves.
pub(super) fn is_read(value: &str) -> bool {
    is_office_document(value)
        || is_worksheet(value)
        || is_non_worksheet_sheet(value)
        || is_styles(value)
        || is_shared_strings(value)
        || is_sheet_metadata(value)
        || is_external_link(value)
        || is_table(value)
        || is_pivot_table(value)
        || is_pivot_cache_definition(value)
        || is_slicer_or_timeline_cache(value)
        || is_hyperlink(value)
        || is_comments(value)
        || is_threaded_comments(value)
        || is_person(value)
        || is_vba_project(value)
        || is_calc_chain(value)
}

pub(super) fn is_office_document(value: &str) -> bool {
    matches!(value, OFFICE_DOCUMENT | OFFICE_DOCUMENT_STRICT)
}

pub(super) fn is_worksheet(value: &str) -> bool {
    matches!(value, WORKSHEET | WORKSHEET_STRICT)
}

/// Returns whether a `<sheet>` relationship targets a chartsheet, dialogsheet, or macrosheet.
pub(super) fn is_non_worksheet_sheet(value: &str) -> bool {
    matches!(
        value,
        CHARTSHEET
            | CHARTSHEET_STRICT
            | DIALOGSHEET
            | DIALOGSHEET_STRICT
            | MACROSHEET
            | INTERNATIONAL_MACROSHEET
    )
}

pub(super) fn is_styles(value: &str) -> bool {
    matches!(value, STYLES | STYLES_STRICT)
}

pub(super) fn is_shared_strings(value: &str) -> bool {
    matches!(value, SHARED_STRINGS | SHARED_STRINGS_STRICT)
}

pub(super) fn is_sheet_metadata(value: &str) -> bool {
    matches!(value, SHEET_METADATA | SHEET_METADATA_STRICT)
}

pub(super) fn is_external_link(value: &str) -> bool {
    matches!(value, EXTERNAL_LINK | EXTERNAL_LINK_STRICT)
}

pub(crate) fn is_table(value: &str) -> bool {
    matches!(value, TABLE | TABLE_STRICT)
}

pub(crate) fn is_pivot_table(value: &str) -> bool {
    matches!(value, PIVOT_TABLE | PIVOT_TABLE_STRICT)
}

pub(crate) fn is_pivot_cache_definition(value: &str) -> bool {
    matches!(
        value,
        PIVOT_CACHE_DEFINITION | PIVOT_CACHE_DEFINITION_STRICT
    )
}

/// Returns whether a workbook relationship targets a slicer or timeline cache, which selects
/// pivot tables and tables by name.
pub(crate) fn is_slicer_or_timeline_cache(value: &str) -> bool {
    matches!(value, SLICER_CACHE | TIMELINE_CACHE)
}

pub(crate) fn is_hyperlink(value: &str) -> bool {
    matches!(value, HYPERLINK | HYPERLINK_STRICT)
}

/// Returns whether `value` is the relationship type of a VML drawing.
pub(crate) fn is_vml_drawing(value: &str) -> bool {
    matches!(
        value,
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/vmlDrawing"
            | "http://purl.oclc.org/ooxml/officeDocument/relationships/vmlDrawing"
    )
}

pub(crate) fn is_comments(value: &str) -> bool {
    matches!(value, COMMENTS | COMMENTS_STRICT)
}

pub(super) fn is_threaded_comments(value: &str) -> bool {
    value == THREADED_COMMENTS
}

pub(super) fn is_person(value: &str) -> bool {
    value == PERSON
}

pub(super) fn is_vba_project(value: &str) -> bool {
    value == VBA_PROJECT
}

pub(crate) fn is_calc_chain(value: &str) -> bool {
    matches!(value, CALC_CHAIN | CALC_CHAIN_STRICT)
}
