use cellrune_interop::{
    CalculationOptionsDto, CancellationToken, FormulaEvaluationRequestDto, WorkbookSession,
    WritableCellValueDto,
};
use serde_json::json;

fn request(sheet: &str, address: &str, formula: &str) -> FormulaEvaluationRequestDto {
    FormulaEvaluationRequestDto {
        sheet: sheet.to_owned(),
        address: address.to_owned(),
        formula: formula.to_owned(),
    }
}

fn session() -> WorkbookSession {
    let mut session = WorkbookSession::create();
    session
        .set_value("Sheet1", "A1", WritableCellValueDto::Number { value: 2.0 })
        .expect("value set");
    session
        .set_formula("Sheet1", "B1", "=A1*2", None)
        .expect("formula set");
    session
}

#[test]
fn a_formula_is_evaluated_without_changing_the_session() {
    let session = session();
    let revision = session.summary().semantic_revision;
    let evaluation = session
        .evaluate_formula(&request("sheet1", "C1", "=B1+1"), CancellationToken::new())
        .expect("evaluated");
    assert_eq!(
        serde_json::to_value(&evaluation).expect("serializes"),
        json!({
            "schema_version": 2,
            "semantic_revision": revision,
            "result": {"kind": "value", "value": {"kind": "number", "value": 5.0}},
            "spill": null
        })
    );
    assert_eq!(session.summary().semantic_revision, revision);
    assert!(!session.calculation_active());
    assert_eq!(
        session.changes_since(0, 0).expect("history").deltas.len(),
        0
    );

    let spilled = session
        .evaluate_formula(
            &request("Sheet1", "D1", "=SEQUENCE(2,2)*A1"),
            CancellationToken::new(),
        )
        .expect("evaluated");
    assert_eq!(
        serde_json::to_value(&spilled.spill).expect("serializes"),
        json!({"range": "D1:E2", "rows": [
            [{"kind": "number", "value": 2.0}, {"kind": "number", "value": 4.0}],
            [{"kind": "number", "value": 6.0}, {"kind": "number", "value": 8.0}]
        ]})
    );
}

#[test]
fn evaluation_takes_the_options_of_the_last_calculation() {
    let mut session = session();
    let missing = session
        .evaluate_formula(
            &request("Sheet1", "C1", "=TODAY()"),
            CancellationToken::new(),
        )
        .expect("evaluated");
    assert_eq!(
        serde_json::to_value(&missing.result).expect("serializes")["code"],
        "calculation.volatile_input_missing"
    );
    session
        .calculate(CalculationOptionsDto {
            today_serial: Some(45_000.0),
            ..CalculationOptionsDto::default()
        })
        .expect("calculates");
    let today = session
        .evaluate_formula(
            &request("Sheet1", "C1", "=TODAY()"),
            CancellationToken::new(),
        )
        .expect("evaluated");
    assert_eq!(
        serde_json::to_value(&today.result).expect("serializes"),
        json!({"kind": "value", "value": {"kind": "number", "value": 45_000.0}})
    );
}

#[test]
fn evaluation_validates_its_request_and_honors_cancellation() {
    let session = session();
    for (request, code) in [
        (request("Missing", "A1", "=1"), "interop.sheet.not_found"),
        (request("Sheet1", "A0", "=1"), "validation.row_out_of_range"),
        (
            request("Sheet1", "A1", "1"),
            "validation.user_formula_missing_leading_equals",
        ),
    ] {
        let error = session
            .evaluate_formula(&request, CancellationToken::new())
            .expect_err("an invalid request must fail");
        assert_eq!(error.code(), code);
    }
    let cancelled = CancellationToken::new();
    cancelled.cancel();
    let error = session
        .evaluate_formula(&request("Sheet1", "C1", "=B1"), cancelled)
        .expect_err("a cancelled evaluation must fail");
    assert_eq!(error.code(), "calculation.target.cancelled");
}
