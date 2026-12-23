//! Formulas with the results Windows Excel 16.0 build 20326 (Korean regional settings) shows for
//! them. Each table holds the cases of one rule; none of them depends on the region.
//!
//! Cells and results are written as Excel shows them: `5`, `TRUE`, `#N/A`, a formula as `=A1+1`, and
//! text after an apostrophe, `'abc`. The values of an array follow each other separated by ` | `.

use cellrune::{
    CalculationCellId, CalculationCellResult, CalculationOptions, CellAddress, CellValue,
    ExcelError, FormulaText, WorkbookDraft, calculate_workbook,
};

fn literal(text: &str) -> CellValue {
    if let Some(text) = text.strip_prefix('\'') {
        return CellValue::Text(text.to_owned());
    }
    match text {
        "TRUE" => CellValue::Logical(true),
        "FALSE" => CellValue::Logical(false),
        _ => ExcelError::from_spelling(text).map_or_else(
            || CellValue::number(text.parse().expect("a number")).expect("finite"),
            CellValue::Error,
        ),
    }
}

/// Calculates each case's formula as a dynamic one beside `cells` and compares its result.
/// Numbers agree within a relative `tolerance`.
fn assert_results_within(tolerance: f64, cells: &[(&str, &str)], cases: &[(&str, &str)]) {
    let mut failures = Vec::new();
    for (formula, expected) in cases {
        let mut draft = WorkbookDraft::new();
        let sheet = draft.workbook().sheets()[0].id();
        for (address, content) in cells {
            let address = CellAddress::from_a1(address).expect("input address");
            if content.starts_with('=') {
                let formula = FormulaText::from_user_input(*content).expect("input formula");
                draft
                    .set_cell_dynamic_formula(sheet, address, formula, None)
                    .expect("input formula is set");
            } else {
                draft
                    .set_cell_value(sheet, address, literal(content))
                    .expect("input value is set");
            }
        }
        // Column AA is right of every input cell.
        let anchor = CellAddress::from_a1("AA1").expect("result address");
        let text = FormulaText::from_user_input(format!("={formula}")).expect("formula text");
        draft
            .set_cell_dynamic_formula(sheet, anchor, text, None)
            .expect("formula is set");
        let calculation = calculate_workbook(draft.workbook(), CalculationOptions::default());
        let at = |row: u32, column: u32| {
            let address = CellAddress::from_indices(row, column).expect("result address");
            let id = CalculationCellId::new(sheet, address);
            match calculation.materialized_cell(id) {
                Some(cell) => Some(cell.result().clone()),
                None => calculation.cell(id).cloned(),
            }
        };
        let mut actual = Vec::new();
        for row in 1.. {
            let before = actual.len();
            actual.extend((27..).map_while(|column| at(row, column)));
            if actual.len() == before {
                break;
            }
        }
        let expected = expected.split(" | ").map(literal).collect::<Vec<_>>();
        let same = actual.len() == expected.len()
            && actual
                .iter()
                .zip(&expected)
                .all(|(actual, expected)| match (actual, expected) {
                    (
                        CalculationCellResult::Value(CellValue::Number(actual)),
                        CellValue::Number(expected),
                    ) => (actual.get() - expected.get()).abs() <= expected.get().abs() * tolerance,
                    (CalculationCellResult::Value(actual), expected) => actual == expected,
                    (CalculationCellResult::Unavailable(_), _) => false,
                });
        if !same {
            failures.push(format!("{formula}: expected {expected:?}, got {actual:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn assert_results(cells: &[(&str, &str)], cases: &[(&str, &str)]) {
    assert_results_within(1e-14, cells, cases);
}

#[test]
fn toolpak_functions_reject_logical_values_typed_or_referenced() {
    assert_results(
        &[("A1", "TRUE"), ("A2", "'3"), ("D1", "10"), ("D2", "100")],
        &[
            ("EDATE(TRUE,1)", "#VALUE!"),
            ("EDATE(A1,1)", "#VALUE!"),
            ("EDATE({TRUE,45000},1)", "#VALUE! | 45031"),
            ("EDATE(A2,1)", "34"),
            ("EDATE(B9,1)", "31"),
            ("ERF(A1)", "#VALUE!"),
            ("HEX2DEC(TRUE)", "#VALUE!"),
            ("DEC2BIN(1,TRUE)", "#VALUE!"),
            ("IMPOWER(\"2\",TRUE)", "#VALUE!"),
            ("IMSUM(A1,\"1\")", "#VALUE!"),
            ("IMREAL(TRUE)", "#VALUE!"),
            ("CONVERT(TRUE,\"m\",\"ft\")", "#VALUE!"),
            ("NOMINAL(A1,4)", "#VALUE!"),
            ("CUMIPMT(0.01,12,100,1,1,FALSE)", "#VALUE!"),
            ("XIRR({-1,2},{1,100},TRUE)", "#VALUE!"),
            ("COUPNUM(40000,41000,A1)", "#VALUE!"),
            // The arguments' own expressions keep their rules.
            ("EDATE(IF(TRUE,45000),1)", "45031"),
            ("EDATE(TRUE+1,1)", "33"),
            // These two arguments take a logical value.
            ("NETWORKDAYS.INTL(1,10,TRUE)", "7"),
            (
                "ACCRINT(40000,40100,40050,0.1,1000,2,0,A1)",
                "13.61111111111111",
            ),
            // Functions outside the ToolPak read TRUE as 1.
            ("BITAND(TRUE,3)", "1"),
            ("PDURATION(TRUE,1,2)", "1"),
            // Every ToolPak function refuses a range where it takes one value.
            ("IMSQRT(D1:D2)", "#VALUE!"),
            ("NOMINAL(D1:D2,2)", "#VALUE!"),
            ("SERIESSUM(D1:D2,0,1,{1,2})", "#VALUE!"),
            ("IMSQRT({\"4\",\"9\"})", "'2 | '3"),
        ],
    );
}

#[test]
fn gcd_lcm_and_multinomial_read_text_and_count_blanks_in_ranges() {
    assert_results(
        &[
            ("A2", "'8"),
            ("A3", "'abc"),
            ("C2", "1"),
            ("D2", "3"),
            ("H1", "4"),
            ("H2", "6"),
        ],
        &[
            ("LCM({4,\"8\",12})", "24"),
            ("GCD(A2,12)", "4"),
            ("GCD(TRUE,12)", "#VALUE!"),
            ("GCD(A3,12)", "#VALUE!"),
            ("GCD(\"\",12)", "#VALUE!"),
            ("GCD(TRUE,#N/A)", "#VALUE!"),
            ("GCD(#N/A,TRUE)", "#N/A"),
            // One blank cell is passed over; a blank within a range is 0.
            ("LCM(B9,H1)", "4"),
            ("LCM(B9:C9,H1)", "0"),
            ("LCM(H1:H2)", "12"),
            ("LCM(H1:H9)", "0"),
            ("LCM(H:H)", "0"),
            ("GCD(H:H)", "2"),
            ("GCD(B2:D2)", "1"),
            ("GCD(B9:C9)", "0"),
            ("GCD(B9,C9)", "#VALUE!"),
            ("GCD(,12)", "#N/A"),
            ("MULTINOMIAL(H:H)", "210"),
            ("MULTINOMIAL({TRUE,2})", "#VALUE!"),
        ],
    );
}

#[test]
fn series_leave_out_blanks_and_refuse_text_and_logical_values() {
    assert_results(
        &[
            ("A4", "5"),
            ("C4", "7"),
            ("B3", "1"),
            ("C3", "3"),
            ("E1", "'3"),
            ("E2", "4"),
        ],
        &[
            // A blank coefficient does not use up a power.
            ("SERIESSUM(2,0,1,A3:C3)", "7"),
            ("SERIESSUM(2,1,2,A4:C4)", "66"),
            ("SERIESSUM(2,0,1,A3:C4)", "83"),
            ("SERIESSUM(2,0,1,A6:C6)", "0"),
            ("SERIESSUM(2,0,1,{1,\"a\",3})", "#VALUE!"),
            ("SERIESSUM(2,0,1,{1,\"2\",3})", "#VALUE!"),
            ("SERIESSUM(2,0,1,{1,TRUE,3})", "#VALUE!"),
            ("SERIESSUM(2,0,1,E1:E2)", "#VALUE!"),
            ("SERIESSUM(2,0,1,E1)", "3"),
            ("SERIESSUM(2,0,1,\"3\")", "3"),
            ("SERIESSUM(0,0,1,{1,2})", "#NUM!"),
            ("SERIESSUM(0,1,1,{1,2})", "0"),
            ("FVSCHEDULE(100,\"0.1\")", "110"),
            ("FVSCHEDULE(100,{\"0.1\"})", "#VALUE!"),
        ],
    );
}

#[test]
fn text_beginning_with_a_space_is_no_date_or_time() {
    assert_results(
        &[
            ("A1", "45301"),
            ("A2", "' 2024-01-10"),
            ("A3", "'2024-01-10"),
            ("B1", "=\"\""),
        ],
        &[
            ("\" 2024-01-10\"+0", "#VALUE!"),
            ("\" 12:30\"+0", "#VALUE!"),
            ("\"2024-01-10 \"+0", "45301"),
            ("\" 5\"+0", "5"),
            ("\" 50%\"+0", "0.5"),
            ("\" 1 1/2\"+0", "1.5"),
            ("DAY(A2)", "#VALUE!"),
            ("SUM(\" 2024-01-10\",1)", "#VALUE!"),
            ("COUNT(\" 2024-01-10\")", "0"),
            ("COUNTIF(A1:A3,45301)", "2"),
            ("COUNTIF(A1:A3,\" 2024-01-10\")", "1"),
            ("TEXT(\" 2024-01-10\",\"yyyy\")", "' 2024-01-10"),
            ("TEXT(\" 2:30 p\",\"yyyy\")", "' 2:30 p"),
            ("VALUE(\" 2024-01-10\")", "45301"),
            ("VALUE(\" 12:30\")", "0.5208333333333334"),
            ("DATEVALUE(\" 2024-01-10\")", "45301"),
            // A blank cell is 0 to VALUE, and an empty suffix is an omitted one to COMPLEX.
            ("VALUE(B9)", "0"),
            ("VALUE(B1)", "#VALUE!"),
            ("COMPLEX(1,2,\"\")", "'1+2i"),
            ("COMPLEX(1,2,B9)", "'1+2i"),
            ("COMPLEX(1,2,\" \")", "#VALUE!"),
        ],
    );
}
