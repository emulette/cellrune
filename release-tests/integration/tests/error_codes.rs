//! Checks that `docs/ERROR_CODES.md` lists each stable code once, and that its Interop and MCP
//! server sections list exactly the codes those layers report. The core crate and the Node.js
//! package check their own sections.

use std::collections::BTreeSet;

// The interop and MCP code enums are private to their crates, so their definitions are compiled
// here from the same source.
#[path = "../../../crates/cellrune-interop/src/error_code.rs"]
mod interop_error_code;
#[path = "../../../crates/cellrune-mcp/src/error_code.rs"]
mod mcp_error_code;

use interop_error_code::InteropCode;
use mcp_error_code::McpCode;

const REFERENCE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/ERROR_CODES.md");

/// Lists the codes of every variant of an enum. Naming each variant in an exhaustive match makes
/// this fail to compile when the enum gains one, so a new code cannot skip the reference.
macro_rules! codes {
    ($enum:ident :: $method:ident; $($variant:ident),+ $(,)?) => {{
        fn exhaustive(code: $enum) {
            match code {
                $($enum::$variant)|+ => {}
            }
        }
        let _: fn($enum) = exhaustive;
        vec![$($enum::$variant.$method()),+]
    }};
}

fn interop_codes() -> Vec<&'static str> {
    codes!(InteropCode::as_str;
        CalculationTargetInvalidPayload,
        SessionClosed,
        SessionUnavailable,
        SessionPoisoned,
        SheetNotFound,
        PageLimitExceeded,
        PageByteLimitExceeded,
        PageOffsetOutOfRange,
        PageOffsetInvalid,
        PageLimitInvalid,
        PageByteLimitInvalid,
        CalculationRequired,
        ValueExcelErrorInvalid,
        ChangeInvalid,
        SheetIdExhausted,
        CalculationRequestIdExhausted,
        ChangePayloadInvalid,
        SessionRevisionOrCursorInvalid,
        CalculationModeInvalid,
        CalculationArithmeticSemanticsInvalid,
        CalculationFinancialSolverSemanticsInvalid,
        DisplayFormatRequestInvalid,
        CalculationLocaleProfileInvalid,
        ValueNumberInvalid,
        LimitInvalid,
        LimitPayloadInvalid,
        WorkbookArchiveLimitInvalid,
        DefinedNameSheetIdentityInvalid,
        PreviewNotFound,
        PreviewCursorInvalid,
        PreviewResponseLimitExceeded,
        PreviewIdExhausted,
        PreviewSectionInvalid,
        DtoSerialization,
    )
}

fn mcp_codes() -> Vec<&'static str> {
    codes!(McpCode::as_str;
        ConfigRootRequired,
        ConfigRootInvalid,
        ConfigLimitInvalid,
        PathAbsoluteRequired,
        PathOutsideRoot,
        PathInvalid,
        PathInputNotFile,
        InputByteLimitExceeded,
        OutputOverwriteDisallowed,
        OutputWriteLimitAboveMaximum,
        SessionNotFound,
        SessionExpired,
        SessionBusy,
        SessionCacheFull,
        SessionIdExhausted,
        SessionUnavailable,
        ResponseByteLimitExceeded,
        RecalculationResponseByteLimitExceeded,
        ResponseSerializationFailed,
        WorkerFailed,
        ResourceNotFound,
        ResourceCursorInvalid,
        OperationCancelled,
    )
}

/// Returns the codes in the first column of the tables under the `## {section}` heading.
fn documented(section: &str) -> BTreeSet<String> {
    let document = std::fs::read_to_string(REFERENCE).expect("docs/ERROR_CODES.md is readable");
    let heading = format!("## {section}");
    let codes = document
        .lines()
        .skip_while(|line| *line != heading)
        .skip(1)
        .take_while(|line| !line.starts_with("## "))
        .filter_map(table_code)
        .collect::<BTreeSet<_>>();
    assert!(
        !codes.is_empty(),
        "docs/ERROR_CODES.md has no {section} codes"
    );
    codes
}

fn table_code(line: &str) -> Option<String> {
    line.strip_prefix("| `")
        .and_then(|line| line.split_once('`'))
        .map(|(code, _)| code.to_owned())
}

/// Requires a section to list exactly the given codes.
fn assert_section_lists(section: &str, codes: &BTreeSet<String>) {
    let documented = documented(section);
    let undocumented = codes.difference(&documented).collect::<Vec<_>>();
    let stale = documented.difference(codes).collect::<Vec<_>>();
    assert!(
        undocumented.is_empty() && stale.is_empty(),
        "the {section} section of docs/ERROR_CODES.md must list exactly its codes; \
         undocumented: {undocumented:?}, not defined: {stale:?}"
    );
}

/// Each section lists exactly one layer's codes, so a code listed twice anywhere is a code two
/// layers define or one layer defines twice.
#[test]
fn the_error_code_reference_lists_each_code_once() {
    let document = std::fs::read_to_string(REFERENCE).expect("docs/ERROR_CODES.md is readable");
    let mut seen = BTreeSet::new();
    for code in document.lines().filter_map(table_code) {
        assert!(seen.insert(code.clone()), "{code} is listed twice");
    }
}

#[test]
fn the_error_code_reference_lists_every_interop_and_mcp_code() {
    let owned = |codes: Vec<&'static str>| {
        codes
            .into_iter()
            .map(str::to_owned)
            .collect::<BTreeSet<_>>()
    };
    assert_section_lists("Interop", &owned(interop_codes()));
    assert_section_lists("MCP server", &owned(mcp_codes()));
}
