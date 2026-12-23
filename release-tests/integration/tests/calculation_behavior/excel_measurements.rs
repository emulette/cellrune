//! Formulas with the results Windows Excel 16.0 build 20326 (Korean regional settings) shows for
//! them. Each table holds the cases of one rule; none of them depends on the region.
//!
//! Cells and results are written as Excel shows them: `5`, `TRUE`, `#N/A`, a formula as `=A1+1`, and
//! text after an apostrophe, `'abc`. The values of an array follow each other separated by ` | `.

use cellrune::{
    CalculationCellId, CalculationCellResult, CalculationOptions, CancellationToken, CellAddress,
    CellValue, ExcelError, FormulaText, TargetCalculationLimits, WorkbookDraft, calculate_workbook,
    evaluate_formula,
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

/// Calculates each case's formula as a dynamic one beside `cells` and compares its result, which a
/// targeted calculation must give too. Numbers agree within a relative `tolerance`.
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
            .set_cell_dynamic_formula(sheet, anchor, text.clone(), None)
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
        let targeted = evaluate_formula(
            &draft,
            CalculationCellId::new(sheet, anchor),
            text,
            CalculationOptions::default(),
            TargetCalculationLimits::default(),
            CancellationToken::new(),
        )
        .expect("targeted calculation");
        let targeted = match targeted.spill() {
            Some((_, values)) => values
                .iter()
                .cloned()
                .map(CalculationCellResult::Value)
                .collect(),
            None => vec![targeted.result().clone()],
        };
        if targeted != actual {
            failures.push(format!(
                "{formula}: {actual:?}, but targeted calculation gives {targeted:?}"
            ));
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

/// A column of a number, a blank cell, a number, a text, and a number; its neighbors; and a column of
/// a blank cell, empty text, a text, and `FALSE`.
const LOOKUP_CELLS: [(&str, &str); 22] = [
    ("A1", "1"),
    ("A3", "2"),
    ("A4", "'a"),
    ("A5", "3"),
    ("B1", "0"),
    ("B2", "0"),
    ("B3", "5"),
    ("D1", "1"),
    ("D2", "#N/A"),
    ("D3", "3"),
    ("D4", "4"),
    ("D5", "5"),
    ("E1", "10"),
    ("E2", "20"),
    ("E3", "30"),
    ("E4", "40"),
    ("E5", "50"),
    ("F2", "=\"\""),
    ("F3", "'x"),
    ("F4", "FALSE"),
    ("G1", "3"),
    ("G2", "2"),
];

#[test]
fn exact_lookups_match_blank_cells_only_for_a_blank_lookup_value() {
    assert_results(
        &LOOKUP_CELLS,
        &[
            ("VLOOKUP(0,A1:E5,5,FALSE)", "#N/A"),
            ("VLOOKUP(\"\",A1:E5,5,FALSE)", "#N/A"),
            ("VLOOKUP(FALSE,A1:E5,5,FALSE)", "#N/A"),
            ("HLOOKUP(0,A2:E2,1,FALSE)", "0"),
            ("XLOOKUP(0,A1:A5,E1:E5,\"none\")", "'none"),
            ("XLOOKUP(\"\",F1:F5,E1:E5,\"none\")", "20"),
            ("XMATCH(FALSE,F1:F5)", "4"),
            ("MATCH(\"\",F1:F5,0)", "2"),
            ("MATCH(\"*\",F1:F5,0)", "2"),
            // A blank lookup value is 0, but a blank cell to XMATCH and XLOOKUP.
            ("MATCH(Z9,B1:B5,0)", "1"),
            ("VLOOKUP(Z9,A1:E5,5,FALSE)", "#N/A"),
            ("XMATCH(Z9,B1:B5)", "4"),
            ("XLOOKUP(Z9,D1:D5,E1:E5,\"none\")", "'none"),
            ("XMATCH(Z9,A:A)", "2"),
            ("XMATCH(Z9,D:D)", "6"),
            ("XMATCH(Z9,D:D,0,-1)", "1048576"),
        ],
    );
}

#[test]
fn approximate_match_searches_values_of_one_type_and_finds_the_last_equal_one() {
    let ascending = [
        ("C1", "1"),
        ("C2", "2"),
        ("C3", "2"),
        ("C4", "3"),
        ("C5", "5"),
    ];
    assert_results(
        &[&LOOKUP_CELLS[..], &ascending].concat(),
        &[
            ("MATCH(2,C1:C5,1)", "3"),
            ("MATCH(2.5,C1:C5)", "3"),
            ("VLOOKUP(2,C1:E5,3)", "30"),
            ("HLOOKUP(2,{1,2,2,3;10,20,30,40},2)", "30"),
            ("LOOKUP(2,C:C,E:E)", "30"),
            ("MATCH(3,{5;3;3;2;1},-1)", "2"),
            ("MATCH(4,{5;3;3;2;1},-1)", "1"),
            ("MATCH(Z9,{5;3;0},-1)", "3"),
            // Blank cells, errors, and values of another type take no part.
            ("MATCH(1.5,A1:A5,1)", "1"),
            ("MATCH(9,A1:A5,1)", "5"),
            ("MATCH(\"b\",A1:A5,1)", "4"),
            ("MATCH(TRUE,A1:A5,1)", "#N/A"),
            ("MATCH(2,D1:D5,1)", "1"),
            ("VLOOKUP(9,A1:E5,5)", "50"),
            ("VLOOKUP(0,A1:E5,5)", "#N/A"),
            ("VLOOKUP(Z9,B1:E5,4,TRUE)", "20"),
            // Unsorted values are searched in Excel's order.
            ("MATCH(1,{2;4;6;1;1;5},1)", "#N/A"),
            ("MATCH(5,{2;4;6;1;1;5},1)", "2"),
            ("MATCH(3,{1;3;1;6;1;3;1},1)", "2"),
            (
                "MATCH(3,{3;5;7;3;5;8;7;\"a\";7;\"a\";1;2;\"a\";\"a\";3},1)",
                "4",
            ),
            (
                "MATCH(6,{3;5;7;3;5;8;7;\"a\";7;\"a\";1;2;\"a\";\"a\";3},1)",
                "5",
            ),
            (
                "MATCH(1,{5;4;1;\"a\";\"a\";5;1;7;\"a\";\"a\";\"a\";5},1)",
                "3",
            ),
            ("LOOKUP(5,{5;6;2;5;5})", "5"),
            ("LOOKUP(1,{1;1;#DIV/0!;1},{10;20;30;40})", "20"),
            ("LOOKUP(2,1/(D1:D5>1),E1:E5)", "50"),
            // The whole column is searched, so its middle lies below every value.
            ("MATCH(2,G:G,1)", "2"),
        ],
    );
}

#[test]
fn lookup_returns_from_any_result_vector_long_enough() {
    let table = [
        ("A1", "1"),
        ("A2", "4"),
        ("A3", "6"),
        ("A4", "9"),
        ("B1", "10"),
        ("B2", "20"),
        ("B3", "30"),
        ("B4", "40"),
        ("C1", "2"),
    ];
    assert_results(
        &table,
        &[
            ("LOOKUP(4,A1:A4,{1;2;3})", "2"),
            ("LOOKUP(9,A1:A4,{1;2;3})", "#N/A"),
            ("LOOKUP(9,A1:A4,{1,2,3,4})", "4"),
            ("LOOKUP(6,A1:A4,B:B)", "30"),
            ("LOOKUP(6,A1:B4,B1:B4)", "30"),
            ("LOOKUP(1,A1:C2,B1:B4)", "10"),
            ("LOOKUP(4,A1:A4,B1:C2)", "#N/A"),
            ("LOOKUP(5,A:B)", "20"),
        ],
    );
}

#[test]
fn xmatch_orders_values_of_every_type() {
    assert_results(
        &LOOKUP_CELLS,
        &[
            ("XLOOKUP(0.5,{1;2;\"a\";3},{1;2;3;4},\"none\",-1)", "'none"),
            ("XMATCH(0.5,A1:A5,-1)", "#N/A"),
            ("XMATCH(9,A1:A5,-1)", "5"),
            // Text, logical values, errors, and blank cells are larger than any number.
            ("XMATCH(9,A1:A5,1)", "4"),
            ("XMATCH(9,B1:B5,1)", "4"),
            ("XMATCH(9,D1:D5,1)", "2"),
            ("XMATCH(9,D:D,1)", "2"),
            ("XMATCH(9,B:B,1)", "4"),
            ("XMATCH(9,B:B,1,-1)", "1048576"),
            ("XMATCH(\"b\",A1:A5,-1)", "4"),
            ("XMATCH(\"0\",A1:A5,-1)", "5"),
            ("XMATCH(TRUE,A1:A5,-1)", "4"),
        ],
    );
}

#[test]
fn xmatch_binary_searches_pass_errors_and_find_the_outer_equal_value() {
    assert_results(
        &LOOKUP_CELLS,
        &[
            ("XLOOKUP(1,{1;#N/A;3;4;5},E1:E5,\"none\",0,2)", "10"),
            ("XMATCH(1,D1:D5,0,2)", "1"),
            ("XMATCH(2,D1:D5,-1,2)", "1"),
            ("XMATCH(2,D1:D5,1,2)", "2"),
            ("XMATCH(2,{1;2;2;3;5},0,2)", "2"),
            ("XMATCH(3,{5;3;3;2;1},0,-2)", "3"),
            ("XMATCH(2.5,{1;2;2;3;5},-1,2)", "3"),
            ("XMATCH(2.5,{5;3;3;2;1},1,-2)", "3"),
            ("XMATCH(\"a\",A1:A5,0,2)", "4"),
            ("XMATCH(3,A1:A5,0,2)", "#N/A"),
            ("XMATCH(3,B:B,0,2)", "#N/A"),
        ],
    );
}

#[test]
fn xmatch_wildcard_mode_matches_a_lookup_value_that_is_not_text_exactly() {
    assert_results(
        &LOOKUP_CELLS,
        &[
            ("XMATCH(2,{1;2;2;3;5},2)", "2"),
            ("XMATCH(2,{1;2;2;3;5},2,-1)", "3"),
            ("XMATCH(2,{\"2\";2;3},2)", "2"),
            ("XMATCH(FALSE,F1:F5,2)", "4"),
            ("XMATCH(Z9,B1:B5,2)", "4"),
            ("XLOOKUP(9,{1;2;2;3;5},E1:E5,\"none\",2)", "'none"),
            ("XMATCH(2,{1;2;3},2,2)", "#VALUE!"),
        ],
    );
}

#[test]
fn criteria_tell_blank_cells_from_empty_text() {
    let database = [
        ("H1", "'k"),
        ("H3", "=\"\""),
        ("H4", "'x"),
        ("H5", "0"),
        ("I1", "'v"),
        ("I2", "1"),
        ("I3", "2"),
        ("I4", "4"),
        ("I5", "8"),
        ("J1", "'k"),
        ("J2", "'="),
        ("K1", "'k"),
        ("K2", "'<>"),
        ("L1", "'k"),
        ("L2", "=\"\""),
    ];
    assert_results(
        &[&LOOKUP_CELLS[..], &database].concat(),
        &[
            // F1:F6 holds three blank cells, empty text, a text, and FALSE.
            ("COUNTIF(F1:F6,\"=\")", "3"),
            ("COUNTIF(F1:F6,\"<>\")", "3"),
            ("COUNTIF(F1:F6,\"\")", "4"),
            ("COUNTIF(F1:F6,F2)", "4"),
            ("COUNTIF(F1:F6,\"*\")", "2"),
            ("COUNTIF(F1:F6,\"<>*\")", "4"),
            ("COUNTIF(F1:F6,\"?*\")", "1"),
            ("COUNTIF(F:F,\"=\")", "1048573"),
            ("SUMIF(F1:F6,\"=\",E1:E6)", "60"),
            ("SUMIFS(E1:E6,F1:F6,\"<>\")", "90"),
            ("AVERAGEIF(F1:F6,\"=\",E1:E6)", "30"),
            // A blank criterion is 0.
            ("COUNTIF(B1:B6,Z9)", "2"),
            ("COUNTIF(B1:B6,)", "2"),
            ("COUNTIF(F1:F6,Z9)", "0"),
            ("SUMIF(B1:B6,Z9,E1:E6)", "30"),
            ("DSUM(H1:I5,\"v\",J1:J2)", "1"),
            ("DSUM(H1:I5,\"v\",K1:K2)", "14"),
            ("DSUM(H1:I5,\"v\",L1:L2)", "6"),
        ],
    );
}
