use super::{FormulaEvaluationError, TargetCalculationLimits, evaluate_formula};
use crate::{
    CalculationCellId, CalculationCellResult, CalculationIssueCode, CalculationOptions,
    CancellationToken, CellAddress, CellValue, FiniteNumber, FormulaText, SheetId,
    TargetCalculationErrorCode, ValidationError, WorkbookDraft,
};

fn number(value: f64) -> CellValue {
    CellValue::Number(FiniteNumber::new(value).expect("finite"))
}

fn draft() -> (WorkbookDraft, SheetId) {
    let mut draft = WorkbookDraft::new();
    let sheet = draft.workbook().sheets()[0].id();
    draft
        .set_cell_value(sheet, address("A1"), number(2.0))
        .expect("value set");
    draft
        .set_cell_formula(
            sheet,
            address("B1"),
            FormulaText::from_user_input("=A1").expect("formula"),
        )
        .expect("formula set");
    (draft, sheet)
}

fn address(text: &str) -> CellAddress {
    text.parse().expect("address")
}

fn evaluate(
    draft: &WorkbookDraft,
    sheet: SheetId,
    cell: &str,
    formula: &str,
) -> Result<super::FormulaEvaluation, FormulaEvaluationError> {
    evaluate_with(draft, sheet, cell, formula, CalculationOptions::default())
}

fn evaluate_with(
    draft: &WorkbookDraft,
    sheet: SheetId,
    cell: &str,
    formula: &str,
    options: CalculationOptions,
) -> Result<super::FormulaEvaluation, FormulaEvaluationError> {
    evaluate_formula(
        draft,
        CalculationCellId::new(sheet, address(cell)),
        FormulaText::from_user_input(formula).expect("formula"),
        options,
        TargetCalculationLimits::default(),
        CancellationToken::new(),
    )
}

fn issue(evaluation: &super::FormulaEvaluation) -> CalculationIssueCode {
    match evaluation.result() {
        CalculationCellResult::Unavailable(issue) => issue.code(),
        CalculationCellResult::Value(value) => panic!("expected an issue, got {value:?}"),
    }
}

#[test]
fn a_formula_is_calculated_with_its_precedents_and_nothing_changes() {
    let (draft, sheet) = draft();
    let revision = draft.workbook().semantic_revision();
    let evaluation = evaluate(&draft, sheet, "C1", "=B1*3").expect("evaluated");
    assert_eq!(
        evaluation.result(),
        &CalculationCellResult::Value(number(6.0))
    );
    assert_eq!(evaluation.spill(), None);
    // The formula stands in for the cell's own formula.
    let replaced = evaluate(&draft, sheet, "B1", "=A1+1").expect("evaluated");
    assert_eq!(
        replaced.result(),
        &CalculationCellResult::Value(number(3.0))
    );
    assert_eq!(draft.workbook().semantic_revision(), revision);
    assert!(draft.workbook().sheets()[0].cell(address("C1")).is_none());
}

#[test]
fn an_array_result_spills_as_it_would_in_the_cell() {
    let (draft, sheet) = draft();
    let evaluation = evaluate(&draft, sheet, "C1", "=SEQUENCE(2,3)").expect("evaluated");
    assert_eq!(
        evaluation.result(),
        &CalculationCellResult::Value(number(1.0))
    );
    let (range, values) = evaluation.spill().expect("spills");
    assert_eq!((range.start(), range.end()), (address("C1"), address("E2")));
    assert_eq!(
        values,
        [1.0, 2.0, 3.0, 4.0, 5.0, 6.0].map(number).as_slice()
    );
    // B1 holds a formula, so the array A1 would spill over A1:B1 is blocked.
    let blocked = evaluate(&draft, sheet, "A1", "=SEQUENCE(1,2)").expect("evaluated");
    assert_eq!(
        blocked.result(),
        &CalculationCellResult::Value(CellValue::Error(crate::ExcelError::Spill))
    );
    assert_eq!(blocked.spill(), None);
}

#[test]
fn reading_its_own_cell_is_circular_and_volatile_inputs_follow_the_options() {
    let (draft, sheet) = draft();
    let circular = evaluate(&draft, sheet, "C1", "=C1+1").expect("evaluated");
    assert_eq!(issue(&circular), CalculationIssueCode::CircularReference);
    let missing = evaluate(&draft, sheet, "C1", "=TODAY()").expect("evaluated");
    assert_eq!(issue(&missing), CalculationIssueCode::VolatileInputMissing);
    let today = evaluate_with(
        &draft,
        sheet,
        "C1",
        "=TODAY()",
        CalculationOptions::default()
            .with_today_serial(FiniteNumber::new(45_000.0).expect("finite")),
    )
    .expect("evaluated");
    assert_eq!(
        today.result(),
        &CalculationCellResult::Value(number(45_000.0))
    );
}

#[test]
fn a_spill_past_the_result_limit_or_an_unknown_sheet_fails() {
    let (draft, sheet) = draft();
    let error = evaluate_formula(
        &draft,
        CalculationCellId::new(sheet, address("C1")),
        FormulaText::from_user_input("=SEQUENCE(5)").expect("formula"),
        CalculationOptions::default(),
        TargetCalculationLimits::new(1, 4, 100).expect("limits"),
        CancellationToken::new(),
    )
    .expect_err("five spilled cells exceed four");
    let FormulaEvaluationError::Calculation(error) = error else {
        panic!("expected a calculation error");
    };
    assert_eq!(
        error.code(),
        TargetCalculationErrorCode::TargetLimitExceeded
    );
    let error = evaluate(&draft, SheetId::new(9).expect("id"), "A1", "=1")
        .expect_err("an unknown sheet fails");
    assert_eq!(
        error,
        FormulaEvaluationError::Validation(ValidationError::UnknownSheetId { value: 9 })
    );
}
