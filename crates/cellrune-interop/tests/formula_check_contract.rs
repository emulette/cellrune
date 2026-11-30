use cellrune_interop::{
    EditBatchDto, FormulaCheckRequestDto, InteropErrorKind, WorkbookChangeDto, WorkbookSession,
};
use serde_json::json;

fn session() -> WorkbookSession {
    let mut session = WorkbookSession::create();
    session.add_sheet("Data").expect("sheet");
    session
        .apply_changes(
            session.summary().semantic_revision,
            EditBatchDto {
                changes: vec![WorkbookChangeDto::SetDefinedName {
                    name: "Rate".to_owned(),
                    scope_sheet: None,
                    formula: "=Data!$A$1".to_owned(),
                    hidden: false,
                }],
            },
        )
        .expect("name set");
    session
}

fn check(session: &WorkbookSession, sheet: &str, formula: &str) -> serde_json::Value {
    serde_json::to_value(
        session
            .check_formula(&FormulaCheckRequestDto {
                sheet: sheet.to_owned(),
                formula: formula.to_owned(),
            })
            .expect("checkable"),
    )
    .expect("serializes")
}

#[test]
fn a_parsed_formula_reports_its_functions_and_references_without_writing() {
    let session = session();
    let revision = session.summary().semantic_revision;
    assert_eq!(
        check(&session, "data", "=XLOOKUP(B1,Sheet1!A:A,Rate)+LET(x,1,x)"),
        json!({
            "schema_version": 2,
            "parses": true,
            "parse_error": null,
            "functions": [
                {"name": "XLOOKUP", "supported": true},
                {"name": "LET", "supported": true}
            ],
            "references": [
                {"kind": "area", "text": "B1", "sheet": "Data", "end_sheet": null},
                {"kind": "area", "text": "Sheet1!A:A", "sheet": "Sheet1", "end_sheet": null},
                {"kind": "name", "text": "Rate", "sheet": null, "end_sheet": null}
            ]
        })
    );
    assert_eq!(session.summary().semantic_revision, revision);
    assert_eq!(session.summary().sheets[1].cell_count, 0);
}

#[test]
fn a_parse_failure_reports_utf16_offsets_and_its_code() {
    let session = session();
    assert_eq!(
        check(&session, "Sheet1", "=\"가나😀\"+#BAD!"),
        json!({
            "schema_version": 2,
            "parses": false,
            "parse_error": {
                "code": "formula.lex.unknown_error_literal",
                "message": "unknown error literal",
                "start_utf16": 8,
                "end_utf16": 9,
                "limit": null
            },
            "functions": [],
            "references": []
        })
    );
    let deep = format!("={}1{}", "(".repeat(300), ")".repeat(300));
    let report = check(&session, "Sheet1", &deep);
    assert_eq!(
        report["parse_error"]["code"],
        "formula.parse.resource_limit_exceeded"
    );
    assert_eq!(report["parse_error"]["limit"], "max_formula_nesting_depth");
}

#[test]
fn a_check_needs_a_known_sheet_and_a_leading_equals_sign() {
    let session = session();
    let missing = session
        .check_formula(&FormulaCheckRequestDto {
            sheet: "Missing".to_owned(),
            formula: "=1".to_owned(),
        })
        .expect_err("an unknown sheet must fail");
    assert_eq!(missing.code(), "interop.sheet.not_found");
    let bare = session
        .check_formula(&FormulaCheckRequestDto {
            sheet: "Sheet1".to_owned(),
            formula: "1+1".to_owned(),
        })
        .expect_err("a formula without = must fail");
    assert_eq!(bare.kind(), InteropErrorKind::Validation);
    assert_eq!(
        bare.code(),
        "validation.user_formula_missing_leading_equals"
    );
}
