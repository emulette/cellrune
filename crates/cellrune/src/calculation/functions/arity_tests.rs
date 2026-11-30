//! Kernels that check their own argument count accept every count the call contract does, which
//! the function catalog publishes.

use super::contract::ArgumentMode;
use super::{Evaluator, descriptor};
use crate::{
    CalculationCellId, CalculationCellResult, CalculationOptions, CancellationToken, CellAddress,
    CellValue, ExcelError, FormulaText, TargetCalculationLimits, WorkbookDraft, evaluate_formula,
};

fn address(text: &str) -> CellAddress {
    text.parse().expect("address")
}

/// Calls every cataloged function with each of its first accepted argument counts and its
/// largest, every argument a cell holding `#NULL!` (a database function takes a database whose
/// one record holds it). A function evaluates its arguments and passes the error on, where a
/// kernel refusing the count returns `#VALUE!` without reading them.
#[test]
fn kernels_accept_every_argument_count_their_contract_accepts() {
    let mut draft = WorkbookDraft::new();
    let sheet = draft.workbook().sheets()[0].id();
    draft
        .set_cell_value(sheet, address("B1"), CellValue::Error(ExcelError::Null))
        .expect("error value set");
    draft
        .set_cell_value(sheet, address("C1"), CellValue::Text("x".to_owned()))
        .expect("header set");
    draft
        .set_cell_value(sheet, address("C2"), CellValue::Error(ExcelError::Null))
        .expect("record set");
    let cell = CalculationCellId::new(sheet, address("A1"));
    let mut refused = Vec::new();
    for descriptor in descriptor::descriptors() {
        if !descriptor.is_in_public_catalog() {
            continue;
        }
        let contract = descriptor.call_contract();
        let arity = contract.arity();
        let mut counts = Vec::new();
        let mut count = arity.minimum();
        while counts.len() < 4 && arity.accepts(usize::from(count)) {
            counts.push(count);
            count += arity.step();
        }
        counts.extend(arity.maximum());
        'count: for count in counts {
            assert!(arity.accepts(usize::from(count)));
            let mut args = Vec::new();
            for index in 0..usize::from(count) {
                match contract.layout().mode_at(index, usize::from(count)) {
                    Some(
                        ArgumentMode::Scalar
                        | ArgumentMode::Array
                        | ArgumentMode::Reference
                        | ArgumentMode::Deferred,
                    ) => args.push("B1"),
                    _ => continue 'count,
                }
            }
            if matches!(descriptor.evaluator(), Evaluator::Database(_)) {
                args = vec!["C1:C2", "C1", "C1:C2"];
            }
            let formula = format!("={}({})", descriptor.canonical_name(), args.join(","));
            let evaluation = evaluate_formula(
                &draft,
                cell,
                FormulaText::from_user_input(formula).expect("formula"),
                CalculationOptions::default(),
                TargetCalculationLimits::default(),
                CancellationToken::new(),
            )
            .expect("evaluated");
            if evaluation.result()
                == &CalculationCellResult::Value(CellValue::Error(ExcelError::Value))
            {
                refused.push(format!("{}({count})", descriptor.canonical_name()));
            }
        }
    }
    assert!(
        refused.is_empty(),
        "kernels refusing accepted counts: {refused:?}"
    );
}

#[test]
fn a_bounded_contract_ends_on_a_whole_group_of_arguments() {
    for descriptor in descriptor::descriptors() {
        let arity = descriptor.call_contract().arity();
        if let Some(maximum) = arity.maximum() {
            assert!(
                arity.accepts(usize::from(maximum)),
                "{}",
                descriptor.canonical_name()
            );
        }
    }
}
