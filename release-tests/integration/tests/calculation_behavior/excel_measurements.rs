//! Formulas with the results Windows Excel 16.0 build 20326 (Korean regional settings) shows for
//! them. Each table holds the cases of one rule; none of them depends on the region.
//!
//! Cells and results are written as Excel shows them: `5`, `TRUE`, `#N/A`, a formula as `=A1+1`,
//! and text after an apostrophe, `'abc`. The values of an array follow each other separated by
//! ` | `. A cell of another sheet than the first is written with its name, `Sheet2!A1`.

use cellrune::{
    CalculationCellId, CalculationCellResult, CalculationOptions, CancellationToken, CellAddress,
    CellValue, ExcelError, FormulaText, SheetName, TargetCalculationLimits, WorkbookDraft,
    calculate_workbook, evaluate_formula,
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
            let (sheet, address) = match address.split_once('!') {
                None => (sheet, *address),
                Some((name, address)) => {
                    let name = SheetName::new(name).expect("input sheet name");
                    let known = draft.workbook().sheet_by_name(name.as_str());
                    let id = match known.map(cellrune::Sheet::id) {
                        Some(id) => id,
                        None => draft.add_sheet(name).expect("input sheet is added"),
                    };
                    (id, address)
                }
            };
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

/// A column of a number, a blank cell, a number, a text, and a number; its neighbors; and a column
/// of a blank cell, empty text, a text, and `FALSE`.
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

#[test]
fn time_value_functions_take_any_payment_type_but_zero_as_one() {
    let mut cases = Vec::new();
    for payment_type in ["1", "2", "0.5", "-1"] {
        for (formula, expected) in [
            ("PMT(0.1,5,1000,0,", "-239.81589163158674"),
            ("PV(0.1,5,-100,50,", "385.94047848197187"),
            ("FV(0.1,5,-100,50,", "591.0355000000006"),
            ("NPER(0.1,-300,1000,0,", "3.787773208260684"),
            ("RATE(5,-300,1000,0,", "0.2567933694012542"),
            ("IPMT(0.1,2,5,1000,0,", "-76.01841083684134"),
            ("PPMT(0.1,2,5,1000,0,", "-163.7974807947454"),
        ] {
            cases.push((format!("{formula}{payment_type})"), expected));
        }
    }
    let cases = cases
        .iter()
        .map(|(formula, expected)| (formula.as_str(), *expected))
        .collect::<Vec<_>>();
    assert_results(&[], &cases);
}

#[test]
fn time_value_functions_at_the_edges_of_rate_and_period() {
    assert_results(
        &[],
        &[
            ("PMT(-1,5,1000)", "#NUM!"),
            ("PMT(-2,5,1000)", "#NUM!"),
            ("IPMT(-1.5,2,5,1000)", "#NUM!"),
            ("PPMT(-1.5,2,5,1000)", "#NUM!"),
            ("PV(-1,5,1000)", "#DIV/0!"),
            ("PV(-1,0,1000)", "#NUM!"),
            ("FV(-1,5,1000)", "-1000"),
            ("FV(-1,0,1000)", "#NUM!"),
            ("FV(-1,-3,1000)", "#DIV/0!"),
            ("NPER(-1,-111,1000,50)", "#NUM!"),
            ("NPER(0,0,1000)", "#DIV/0!"),
            // A fraction of a period past the last one counts.
            ("IPMT(0.1,5.6,5,1000,50)", "-5.361126752891201"),
            ("PPMT(0.1,5.6,5,1000,50)", "-266.6262280815915"),
            ("IPMT(0.1,6,5,1000,50)", "#NUM!"),
            ("PPMT(0.1,0.99,5,1000,50)", "#NUM!"),
        ],
    );
}

#[test]
fn regressions_on_large_predictors_keep_their_digits() {
    assert_results_within(
        1e-9,
        &[
            ("A1", "1000000000"),
            ("A2", "1000000001"),
            ("A3", "1000000002"),
            ("A4", "1000000003"),
        ],
        &[
            ("TREND({1;2;3;4},A1:A4,1000000003)", "4"),
            ("LINEST({1;2;3;4},A1:A4)", "1 | -999999999"),
            (
                "LINEST({1;3;2;5},A1:A4,TRUE,TRUE)",
                "1.1 | -1099999999 | 0.5196152422706632 | 519615243.5697013 | 0.6914285714285714 \
                 | 1.161895003862225 | 4.481481481481481 | 2 | 6.05 | 2.7",
            ),
            (
                "LINEST({7;7;7;7},{1E9;1000000001;1000000002;1000000003},TRUE,TRUE)",
                "0 | 7 | 0 | 0 | 1 | 0 | #NUM! | 2 | 0 | 0",
            ),
            (
                "LINEST({5,7,9,12},{1E9,1E9,1E9,1.0000001E9})",
                "0.049999999999999996 | -49999992.99999999",
            ),
            (
                "LINEST({1;2;4;3;8},{101,10201;102,10404;103,10609;104,10816;105,11025})",
                "0.35714285714285293 | -72.07142857142769 | 3637.31428571424",
            ),
            ("LINEST({5;6},{0;0})", "0 | 5.5"),
            ("TREND({5;6},{3;3},{7;8})", "5.5 | 5.5"),
            ("TREND({5},{3},7)", "5"),
            (
                "LINEST({1;2;3;5},{1E9,2;1E9,3;1E9,5;1E9,9})",
                "0.5478260869565219 | 0 | 0.14782608695652089",
            ),
        ],
    );
}

#[test]
fn regressions_drop_a_predictor_that_depends_on_the_others() {
    assert_results_within(
        1e-8,
        &[],
        &[
            ("LINEST({1;2;4;3},{2,1;4,2;6,3;8,4})", "0 | 0.4 | 0.5"),
            (
                "LINEST({1;2;4;3;7},{2,1,1.9;4,3,4.3;6,2,5.2;8,7,9.1;10,1,7.5})",
                "0 | -0.42241379310344834 | 0.7344827586206897 | 0.17586206896551704",
            ),
            (
                "LINEST({1;2;4;3;7},{1,2,3;2,1,3;3,5,8;4,3,7;5,4,9})",
                "1.09375 | -0.7500000000000003 | 0 | -0.9124999999999996",
            ),
            (
                "LINEST({1;2;4;3;7},{1,2;2,4;3,6;4,8;5,10.000005})",
                "0.6499997999998752 | 0 | -0.49999944999905166",
            ),
            (
                "LINEST({1;2;4;3;7},{1,2;2,4;3,6;4,8;5,10.000007})",
                "357142.857142296 | -714284.9142845919 | 0.4999999995343387",
            ),
            (
                "LINEST({1;2;4;3;7},{1,2;2,4;3,6;4,8;5,10.00001},FALSE)",
                "0.5818179710743072 | 0 | 0",
            ),
            (
                "LINEST({1;2;4;3;7},{1,2;2,4;3,6;4,8;5,10.00002},FALSE)",
                "108333.33333660943 | -216665.70000655213 | 0",
            ),
            ("TREND({1;2;4;3},{1,2;2,4;3,6;4,8},{5,1;1,5})", "0.9 | 2.5"),
        ],
    );
}

#[test]
fn counts_of_selections_end_where_excel_ends_them() {
    assert_results_within(
        1e-13,
        &[],
        &[
            ("COMBIN(1029,514)", "1.4298206864989032E+308"),
            ("COMBIN(1030,515)", "#NUM!"),
            ("COMBIN(1E9,5E8)", "#NUM!"),
            ("COMBIN(2147483646.9,2)", "2.3058430038449848E+18"),
            ("COMBIN(2147483647,0)", "#NUM!"),
            ("COMBIN(5,2147483647)", "#NUM!"),
            ("COMBINA(2147483647,0)", "1"),
            ("COMBINA(2147483646,1)", "2147483646"),
            ("COMBINA(2147483646,2)", "#NUM!"),
            ("PERMUT(2147483646,2)", "4.6116860076899697E+18"),
            ("PERMUT(2147483647,0)", "#NUM!"),
            ("PERMUTATIONA(0,5)", "0"),
            ("PERMUTATIONA(1,2147483647)", "#NUM!"),
            ("MULTINOMIAL(170)", "1"),
            ("MULTINOMIAL(100,71)", "#NUM!"),
            ("MULTINOMIAL(171)", "#NUM!"),
            ("MULTINOMIAL(1E9,1E9)", "#NUM!"),
        ],
    );
}

#[test]
fn generated_arrays_tell_an_empty_size_from_an_invalid_one() {
    assert_results(
        &[],
        &[
            ("SEQUENCE(0,2)", "#CALC!"),
            ("SEQUENCE(0,-1)", "#VALUE!"),
            ("SEQUENCE(-1,1,1,NA())", "#N/A"),
            ("SEQUENCE(0,1,\"a\")", "#VALUE!"),
            ("COLUMNS(SEQUENCE(0.5))", "#CALC!"),
            ("COLUMNS(SEQUENCE(-0.5))", "#VALUE!"),
            ("COLUMNS(SEQUENCE(1,16385))", "16385"),
            ("COLUMNS(SEQUENCE(1,1048577))", "#VALUE!"),
            ("COLUMNS(SEQUENCE(1048576,0))", "#CALC!"),
            ("INDEX(SEQUENCE(1048577,0),1)", "#VALUE!"),
            ("ROWS(RANDARRAY(1048577))", "#VALUE!"),
            ("RANDARRAY(0,1,2,1)", "#CALC!"),
        ],
    );
}

#[test]
fn percent_ranks_fail_past_the_digits_of_a_number() {
    assert_results(
        &[],
        &[
            ("PERCENTRANK.INC({1,2,3,4},2,307)", "0.333333333333333"),
            ("PERCENTRANK.INC({1,2,3,4},2,309)", "#DIV/0!"),
            ("PERCENTRANK.EXC({1,2,3,4},2,400)", "#DIV/0!"),
            ("PERCENTRANK.INC({1,2,3,4},9,400)", "#N/A"),
        ],
    );
}

#[test]
fn ceiling_by_zero_is_zero() {
    assert_results(
        &[],
        &[
            ("CEILING(5,0)", "0"),
            ("CEILING(-5,0)", "0"),
            ("CEILING(5,FALSE)", "0"),
            ("FLOOR(5,0)", "#DIV/0!"),
            ("FLOOR(0,0)", "0"),
        ],
    );
}

#[test]
fn letter_case_changes_one_character_into_one() {
    assert_results(
        &[],
        &[
            ("UPPER(\"straße µm ǆ\")", "'STRAßE µM Ǆ"),
            ("UPPER(\"Αθήνα\")", "'ΑΘΗΝΑ"),
            ("PROPER(\"ήλιος\")", "'Ήλιος"),
            ("LOWER(\"ΟΔΟΣ ΣΑΣ1 İ\")", "'οδος σασ1 i"),
            ("PROPER(\"ΟΔΟΣ-ΣΟΦΙΑΣ\")", "'Οδος-Σοφιας"),
            ("UPPER(\"აბგ\")", "'აბგ"),
            ("LEN(UPPER(\"ﬁ\"))", "1"),
        ],
    );
}

#[test]
fn a_replacement_past_the_end_goes_after_the_text() {
    assert_results(
        &[],
        &[
            ("REPLACE(\"abc\",5,1,\"x\")", "'abcx"),
            ("REPLACE(\"\",5,1,\"x\")", "'x"),
            ("REPLACE(\"abc\",32767,32767,\"x\")", "'abcx"),
            ("REPLACE(\"abc\",32768,0,\"x\")", "#VALUE!"),
            ("REPLACE(\"abc\",2,32768,\"x\")", "#VALUE!"),
            ("REPLACEB(\"abc\",5,1,\"x\")", "'abcx"),
            ("REPLACEB(\"abc\",32768,0,\"x\")", "#VALUE!"),
        ],
    );
}

#[test]
fn unichar_has_no_surrogates_or_noncharacters() {
    assert_results(
        &[],
        &[
            ("UNICHAR(55296)", "#N/A"),
            ("UNICHAR(57343)", "#N/A"),
            ("UNICHAR(64976)", "#N/A"),
            ("UNICHAR(65007)", "#N/A"),
            ("UNICHAR(65534)", "#N/A"),
            ("UNICHAR(65535)", "#N/A"),
            ("UNICHAR(131070)", "#N/A"),
            ("UNICHAR(1114111)", "#N/A"),
            ("LEN(UNICHAR(1114109))", "2"),
            ("UNICHAR(1114112)", "#VALUE!"),
            ("UNICHAR(0)", "#VALUE!"),
        ],
    );
}

#[test]
fn error_type_numbers_an_empty_array() {
    assert_results(&[], &[("ERROR.TYPE(FILTER({1,2},{0,0}))", "14")]);
}

#[test]
fn the_first_of_equal_frequency_bins_has_the_count() {
    assert_results(
        &[],
        &[
            ("FREQUENCY({1,2,3,4},{3,1,3})", "2 | 1 | 0 | 1"),
            (
                "FREQUENCY({1,2,3,4,5},{4,2,4,2,4})",
                "2 | 2 | 0 | 0 | 0 | 1",
            ),
            ("FREQUENCY({0,-0,1},{0,-0,0})", "2 | 0 | 0 | 1"),
        ],
    );
}

#[test]
fn payments_keep_their_digits_at_a_small_rate() {
    assert_results_within(
        1e-14,
        &[],
        &[
            ("PMT(1E-12,10,1000)", "-100.00000000055002"),
            ("PMT(-1E-12,10,1000)", "-99.99999999945"),
            ("PMT(1E-20,360,1000,50,1)", "-2.9166666666666665"),
            ("PMT(1E-300,10,1000)", "-100.00000000000001"),
            ("IPMT(1E-12,3,10,1000,50,1)", "-7.900000000000501E-10"),
            ("IPMT(1E-20,3,10,1000)", "-7.999999999999999E-18"),
            ("PPMT(1E-12,3,10,1000)", "-99.99999999975002"),
            ("PPMT(1E-20,3,10,1000,50,1)", "-105"),
            ("NPER(1E-20,-100,1000)", "#DIV/0!"),
            ("NPER(1E-17,0,0)", "#DIV/0!"),
            ("PDURATION(1E-16,100,200)", "#DIV/0!"),
        ],
    );
}

#[test]
fn rate_and_irr_find_the_rate_of_a_long_loan() {
    assert_results_within(
        1e-8,
        &[],
        &[
            ("RATE(360,-1500,250000)", "0.005005825006762355"),
            ("RATE(240,-1000,100000,0,1)", "0.00887999201854093"),
            ("RATE(360,-3,1000)", "0.0004320512222496552"),
            ("RATE(1000,-2,1000)", "0.0015927552892097184"),
            ("RATE(480,-100,0,1000000)", "0.009569609022482575"),
            ("RATE(360,-6,1000,0,0,0.5)", "#NUM!"),
            ("RATE(360,-100,1000,0,1)", "#NUM!"),
            (
                "IRR(IF(SEQUENCE(61)=1,-5172.556075,100))",
                "0.005000000000758176",
            ),
            (
                "IRR(IF(SEQUENCE(361)=1,-16679.161439,100))",
                "0.005000000000108917",
            ),
            (
                "IRR(IF(SEQUENCE(361)=1,-16679.161439,100),-0.1)",
                "0.005000000000108473",
            ),
            (
                "IRR(IF(SEQUENCE(13)=1,-681.369182,100),0.5)",
                "0.10000000008677867",
            ),
            ("IRR({-100,230,-132})", "0.1"),
            ("IRR({-100,230,-132},5)", "0.2"),
            ("IRR({-100,300,-250})", "#NUM!"),
        ],
    );
}

#[test]
fn gamma_probabilities_of_large_shapes_keep_their_digits() {
    assert_results_within(
        1e-10,
        &[],
        &[
            ("GAMMA.DIST(1E8*1,1E8,1,TRUE)", "0.5000132980760141"),
            ("GAMMA.DIST(5E8*1.0001,5E8,1,TRUE)", "0.9873243880050644"),
            ("GAMMA.DIST(1E12,1E12,1,TRUE)", "0.5000001329807602"),
            (
                "GAMMA.DIST(2*1E8*1.0001,1E8,2,FALSE)",
                "1.2097729703914488E-05",
            ),
            ("CHISQ.DIST(1E9,1E9,TRUE)", "0.5000059470803873"),
            ("CHISQ.DIST.RT(2*5E9*1.0001,2*5E9)", "7.700106542859544E-13"),
            ("GAMMA.INV(0.5,5E8,2)", "999999999.3333334"),
            ("GAMMA.INV(0.001,1E8,2)", "199938201.05352333"),
            ("POISSON.DIST(5E8,5E8*1,TRUE)", "0.5000118941607713"),
            ("POISSON.DIST(1E9,1E9,FALSE)", "1.2615662609049496E-05"),
            ("GAMMA.DIST(1E300,1E5,2,TRUE)", "1"),
            ("GAMMA.DIST(1E300,1E5,2,FALSE)", "0"),
        ],
    );
}

#[test]
fn chi_squared_and_gamma_quantiles_of_large_shapes_round_trip() {
    for probability in ["0.001", "0.5", "0.975"] {
        for shape in ["15000", "1E6", "5E8"] {
            let formulas = [
                format!("CHISQ.DIST(CHISQ.INV({probability},{shape}),{shape},TRUE)"),
                format!("CHISQ.DIST.RT(CHISQ.INV.RT({probability},{shape}),{shape})"),
                format!("GAMMA.DIST(GAMMA.INV({probability},{shape},2),{shape},2,TRUE)"),
            ];
            let cases = formulas
                .each_ref()
                .map(|formula| (formula.as_str(), probability));
            assert_results_within(1e-9, &[], &cases);
        }
    }
}

#[test]
fn quantiles_of_the_smallest_probabilities_are_found() {
    assert_results_within(
        1e-10,
        &[],
        &[
            ("BETA.INV(1E-200,2,3)", "4.082482904638641E-101"),
            ("BETA.INV(1E-300,1,1)", "1.0000000000000237E-300"),
            ("BETA.INV(1E-300,3,1)", "1.0000000000000174E-100"),
            ("BETA.INV(1E-300,0.1,3)", "#NUM!"),
            ("BETA.INV(0.5,1E-8,1)", "#NUM!"),
            ("BETA.INV(1-1E-16,2,3)", "0.999996972270482"),
            ("F.INV(1E-300,5,10)", "5.660982999334263E-121"),
            ("F.INV.RT(1E-300,5,10)", "3.2726010774973434E+60"),
            ("F.INV(1E-300,2,1E9)", "1.0000000000000539E-300"),
            ("T.INV.2T(1E-300,1)", "6.366197723675814E+299"),
            ("T.INV(1E-300,1)", "-3.183098861837907E+299"),
            ("T.INV.2T(1E-300,5)", "1.801609952626983E+60"),
            ("T.INV(1E-300,5)", "-1.568392559099332E+60"),
            ("GAMMA.INV(1E-300,1,1)", "1E-300"),
            ("GAMMA.INV(0.5,1E-8,1)", "0"),
            ("CHISQ.INV(1E-300,2*2)", "2.828427124746146E-150"),
        ],
    );
}

#[test]
fn gamma_density_at_the_origin_is_an_error_up_to_shape_one() {
    assert_results(
        &[],
        &[
            ("GAMMA.DIST(0,0.5,2,FALSE)", "#NUM!"),
            ("GAMMA.DIST(0,1,2,FALSE)", "#NUM!"),
            ("GAMMA.DIST(0,2,2,FALSE)", "0"),
            ("GAMMA.DIST(0,1,2,TRUE)", "0"),
            ("CHISQ.DIST(0,2,FALSE)", "0.5"),
        ],
    );
}

#[test]
fn depreciation_ends_with_the_life() {
    assert_results(
        &[],
        &[
            ("DB(1000,100,5,0.5)", "369"),
            ("DB(1000,100,5,5)", "58.498375128849"),
            ("DB(1000,100,5,6)", "#NUM!"),
            // A first year of fewer than 12 months leaves a part for a sixth.
            ("DB(1000,100,5,6.9,7)", "19.12774995098511"),
            ("DB(1000,100,5,7,7)", "#NUM!"),
            ("DB(1000,100,5.5,6,12)", "#NUM!"),
            ("DB(1000,100,0.5,1,7)", "174.28125"),
            ("DB(1000,100,5,1,13)", "#NUM!"),
            ("DB(1000,100,5,1,0.5)", "#NUM!"),
            ("DB(0,100,5,1)", "0"),
            ("SYD(1000,100,5,0)", "#NUM!"),
            ("SYD(1000,100,5,0.5)", "330"),
            ("SYD(1000,100,5,5)", "60"),
            ("SYD(1000,100,5,5.4)", "#NUM!"),
        ],
    );
}

#[test]
fn mirr_without_positive_cash_flows_loses_everything() {
    assert_results(
        &[],
        &[
            ("MIRR({-100,0},0.1,0.1)", "-1"),
            ("MIRR({-100,-50,-20},0.1,0.1)", "-1"),
            ("MIRR({-100},0.1,0.1)", "#DIV/0!"),
            ("MIRR({100,0},0.1,0.1)", "#DIV/0!"),
            ("MIRR({0,0},0.1,0.1)", "#DIV/0!"),
        ],
    );
}

#[test]
fn holidays_are_dates_or_text_that_reads_as_one() {
    assert_results(
        &[("A1", "'43833"), ("A2", "'Jan 3, 2020"), ("A3", "=\"\"")],
        &[
            ("WORKDAY.INTL(43831,3,1,A1)", "43837"),
            ("WORKDAY(43831,3,A1:A2)", "43837"),
            ("NETWORKDAYS.INTL(43831,43840,1,A2)", "7"),
            ("NETWORKDAYS.INTL(43831,43840,1,{\"2020-01-03\"})", "7"),
            ("NETWORKDAYS(43831,43840,A3)", "#VALUE!"),
            ("NETWORKDAYS(43831,43840,A4:A5)", "8"),
        ],
    );
}

#[test]
fn accrued_interest_runs_from_the_coupon_date_before_the_first_interest_date() {
    // Issue, first interest date, settlement, rate, par, frequency, basis, calc_method.
    assert_results(
        &[],
        &[
            ("ACCRINT(45292,45474,45658,0.1,1000,2,0,FALSE)", "100"),
            (
                "ACCRINT(45291,45474,45658,0.1,1000,2,0,FALSE)",
                "100.27777777777777",
            ),
            ("ACCRINT(45017,45292,45200,0.1,1000,2,0,FALSE)", "50"),
            // A settlement before that coupon date takes away interest.
            ("ACCRINT(43150,44286,43202,0.1,1000,4,2,FALSE)", "-265"),
            (
                "ACCRINT(43055,43638,43171,0.1,1000,4,1,FALSE)",
                "-92.01206402293359",
            ),
            // A whole coupon period after the issue date adds nothing.
            ("ACCRINT(43013,43743,44839,0.1,1000,1,0,FALSE)", "400"),
            ("ACCRINT(43013,43743,44839,0.1,1000,1,0,TRUE)", "500"),
            (
                "ACCRINT(43169,44047,43382,0.1,1000,4,1,TRUE)",
                "59.74291646311675",
            ),
            (
                "ACCRINT(43843,43999,44547,0.1,1000,2,2,TRUE)",
                "194.16666666666666",
            ),
            (
                "ACCRINT(45402,45387,45752,0.1,1000,4,2,TRUE)",
                "96.11111111111111",
            ),
        ],
    );
}

#[test]
fn time_adds_negative_parts_and_rounds_down() {
    assert_results(
        &[],
        &[
            ("TIME(1,-30,0)", "0.020833333333333332"),
            ("TIME(1,0,-0.5)", "0.041655092592592591"),
            ("TIME(0,-1,59)", "#NUM!"),
            ("TIME(0,-1,60)", "0"),
            ("TIME(32767,0,0)", "0.29166666666674246"),
            ("TIME(0,32768,0)", "#NUM!"),
            ("TIME(-40000,30,0)", "0.020833333333257542"),
        ],
    );
}

#[test]
fn mod_is_exact_up_to_its_largest_quotient() {
    assert_results(
        &[],
        &[
            ("MOD(1E17,3)", "#NUM!"),
            ("MOD(1125899999999,1)", "0"),
            ("MOD(1125900000000,1)", "#NUM!"),
            ("MOD(-1125900000000,-1)", "#NUM!"),
            ("MOD(3377699999997,3)", "0"),
            ("MOD(5,1E-300)", "#NUM!"),
            ("MOD(1,0.1)", "0.09999999999999995"),
            ("MOD(-0.3,0.1)", "2.7755575615628914E-17"),
            ("MOD(1E300,1E290)", "9.999999077692673E+289"),
            ("MOD(-1E-17,1)", "0"),
            ("MOD(-3,2)", "1"),
            ("MOD(3,-2)", "-1"),
        ],
    );
}

#[test]
fn text_dates_may_name_their_month() {
    assert_results(
        &[
            ("A1", "'22-May-2011"),
            ("A2", "40685"),
            ("A3", "'May 22, 2011"),
        ],
        &[
            ("DATEVALUE(\"22-MAY-2011\")", "40685"),
            ("DATEVALUE(\"May 2011\")", "40664"),
            ("MONTH(\"May 5, 2020\")", "5"),
            ("\"22 May 2011 12:30\"+0", "40685.520833333336"),
            ("TEXT(\"22-May-2011\",\"yyyy-mm-dd\")", "'2011-05-22"),
            ("COUNTIF(A1:A3,40685)", "3"),
            ("COUNTIF(A1:A3,\"22 May 2011\")", "3"),
            ("COUNTIF(A1:A3,\">=22-May-2011\")", "1"),
        ],
    );
}

// Excel reads a name typed in LET as the local even where it is shaped like a cell. It also turns
// the other plain cells of such an entry into undefined names, but reads them as cells from the
// file, where the local is `_xlpm.A1`; the cases that use both hold what it calculates from that.
#[test]
fn let_names_may_be_shaped_like_cells() {
    assert_results(
        &[
            ("A1", "10"),
            ("A2", "20"),
            ("B1", "30"),
            ("B2", "40"),
            ("C3", "7"),
        ],
        &[
            ("LET(A1,1,A1+1)", "2"),
            ("LET(a1,1,A1+1)", "2"),
            ("LET(XFD1048576,1,XFD1048576+1)", "2"),
            ("LET(C16385,1,C16385+1)", "2"),
            ("LET(A1,1,A1%)", "0.01"),
            ("LET(A1,1,@A1)", "1"),
            ("LET(A1,1,A1#)", "#VALUE!"),
            ("LET(A1,1,SUM(A1:B2))", "#VALUE!"),
            ("LET(A1,1,(A1,B1))", "#VALUE!"),
            ("LET(A1,2,LET(B1,A1,B1+A1))", "4"),
            ("LET(A1,2,LET(A1,3,A1)+A1)", "5"),
            ("LET(A1,1,INDIRECT(\"A1\"))", "10"),
            ("LET(A,C3,SUM(A:A))", "7"),
            ("LET(A1,B1,A1+1)", "31"),
            ("LET(A1,A1+1,A1*2)", "22"),
            ("LET(A1,B1,SUM(A1:B2))", "70"),
            ("LET(A1,1,A1+Sheet1!A1)", "11"),
        ],
    );
}

#[test]
fn functions_over_a_list_of_values_take_3d_references() {
    assert_results(
        &[
            ("A1", "3"),
            ("A2", "4"),
            ("Sheet2!A1", "1"),
            ("Sheet2!A2", "'x"),
            ("Sheet3!A1", "5"),
            ("Sheet3!A2", "4"),
            ("Sheet3!A3", "TRUE"),
        ],
        &[
            ("MEDIAN(Sheet1:Sheet3!A1:A3)", "4"),
            ("MEDIAN(Sheet1:Sheet3!A1:A3,100)", "4"),
            ("LARGE(Sheet1:Sheet3!A1:A3,2)", "4"),
            ("SMALL(Sheet1:Sheet3!A1:A3,2)", "3"),
            ("SMALL(Sheet1:Sheet3!A1:A3,9)", "#NUM!"),
            ("SUMSQ(Sheet1:Sheet3!A1:A3,2)", "71"),
            ("GEOMEAN(Sheet1:Sheet3!A1:A3)", "2.9925557394776896"),
            ("HARMEAN(Sheet1:Sheet3!A1:A3)", "2.459016393442623"),
            ("AVEDEV(Sheet1:Sheet3!A1:A3)", "1.1199999999999999"),
            ("DEVSQ(Sheet1:Sheet3!A1:A3)", "9.2"),
            ("SKEW(Sheet1:Sheet3!A1:A3)", "-1.1180799331493783"),
            ("SKEW.P(Sheet1:Sheet3!A1:A3)", "-0.7500308204401289"),
            ("KURT(Sheet1:Sheet3!A1:A3)", "1.4555765595463193"),
            ("PERCENTILE.INC(Sheet1:Sheet3!A1:A3,0.3)", "3.2"),
            (
                "PERCENTILE.EXC(Sheet1:Sheet3!A1:A3,0.3)",
                "2.5999999999999996",
            ),
            ("QUARTILE.INC(Sheet1:Sheet3!A1:A3,1)", "3"),
            ("QUARTILE.EXC(Sheet1:Sheet3!A1:A3,1)", "2"),
            ("PERCENTRANK.INC(Sheet1:Sheet3!A1:A3,3)", "0.25"),
            ("PERCENTRANK.EXC(Sheet1:Sheet3!A1:A3,3)", "0.333"),
            ("TRIMMEAN(Sheet1:Sheet3!A1:A3,0.4)", "3.6666666666666665"),
            ("RANK.EQ(3,Sheet1:Sheet3!A1:A3)", "4"),
            ("RANK.AVG(4,Sheet1:Sheet3!A1:A3)", "2.5"),
            ("AND(Sheet1:Sheet3!A1:A3)", "TRUE"),
            ("OR(Sheet1:Sheet3!A1:A3)", "TRUE"),
            ("XOR(Sheet1:Sheet3!A1:A3)", "FALSE"),
            ("CONCAT(Sheet1:Sheet3!A1:A3)", "'341x54TRUE"),
            (
                "TEXTJOIN(\",\",TRUE,Sheet1:Sheet3!A1:A3)",
                "'3,4,1,x,5,4,TRUE",
            ),
            ("TEXTJOIN(Sheet1:Sheet3!A1,TRUE,A1:A3)", "'334"),
            ("NPV(0.1,Sheet1:Sheet3!A1:A3)", "12.683125221203218"),
            ("AND(Sheet1:Sheet3!C1)", "#VALUE!"),
            ("MEDIAN(Sheet3:Sheet1!A1:A3)", "4"),
            (
                "SMALL(Sheet1:Sheet3!A1:A3,{1,2,3})",
                "#VALUE! | #VALUE! | #VALUE!",
            ),
            ("PERCENTILE(Sheet1:Sheet3!A1:A3,{0,1})", "#VALUE! | #VALUE!"),
            ("RANK({3,4},Sheet1:Sheet3!A1:A3)", "#VALUE! | #VALUE!"),
            ("LARGE(A1:A3,Sheet1:Sheet3!A1)", "#REF!"),
            ("RANK(Sheet1:Sheet3!A1,A1:A3)", "#REF!"),
            ("SUM(Sheet1:Sheet3!A1+1)", "#REF!"),
            ("Sheet1:Sheet3!A1", "#REF!"),
        ],
    );
}
