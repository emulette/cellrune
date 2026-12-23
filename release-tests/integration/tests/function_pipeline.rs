//! Families of functions carried through a whole session: a full calculation, an edit and its
//! incremental recalculation, a write, and a calculation of the reopened file.

use cellrune::{
    CalculationCellId, CalculationCellResult, CalculationExecutionMode, CalculationOptions,
    CalculationSnapshot, CancellationToken, CellAddress, CellContent, CellValue, EditBatch,
    ExcelError, FormulaText, RecalculationMode, SavedResult, SheetId, WorkbookCalculationSession,
    WorkbookChange, WorkbookDraft, calculate_workbook, open_xlsx_document_bytes,
    write_xlsx_draft_bytes,
};

const ENGINEERING_FORMULAS: [(&str, &str); 19] = [
    ("B1", "=BESSELI(A1,A2)"),
    ("B2", "=BESSELJ(A1,A2)"),
    ("B3", "=BESSELK(A1,A2)"),
    ("B4", "=BESSELY(A1,A2)"),
    ("B5", "=CONVERT(A3,\"km\",\"m\")"),
    ("B6", "=COMPLEX(A4,A5,\"i\")"),
    ("B7", "=IMABS(B6)"),
    ("B8", "=IMAGINARY(B6)"),
    ("B9", "=IMARGUMENT(B6)"),
    ("B10", "=IMCONJUGATE(B6)"),
    ("B11", "=IMDIV(B6,\"1-2i\")"),
    ("B12", "=IMEXP(B6)"),
    ("B13", "=IMLN(B6)"),
    ("B14", "=IMPOWER(B6,3)"),
    ("B15", "=IMPRODUCT(B6,\"1-2i\")"),
    ("B16", "=IMREAL(B6)"),
    ("B17", "=IMSQRT(B6)"),
    ("B18", "=IMSUB(B6,\"1-2i\")"),
    ("B19", "=IMSUM(B6,\"1-2i\")"),
];

const ENGINEERING_ERRORS: [(&str, &str, ExcelError); 4] = [
    ("D1", "=BESSELK(0,A2)", ExcelError::Number),
    ("D2", "=CONVERT(1,\"km\",\"s\")", ExcelError::NotAvailable),
    ("D3", "=IMABS(\"not a complex\")", ExcelError::Number),
    ("D4", "=COMPLEX(1,2,\"x\")", ExcelError::Value),
];

/// Each fixed-income function with the result Excel gives. Dates are `DATE(...)` expressions so the
/// workbook needs no other cells. Expected values are truncated to well within the comparison
/// tolerance.
const FIXED_INCOME_FORMULAS: [(&str, &str, f64); 26] = [
    (
        "B1",
        "=ACCRINT(DATE(2024,1,1),DATE(2024,7,1),DATE(2025,1,1),A1,1000,2)",
        50.0,
    ),
    (
        "B2",
        "=ACCRINTM(DATE(2024,1,1),DATE(2025,1,1),0.05,1000,0)",
        50.0,
    ),
    ("B3", "=COUPDAYBS(DATE(2025,3,15),DATE(2027,1,1),2,0)", 74.0),
    ("B4", "=COUPDAYS(DATE(2025,3,15),DATE(2027,1,1),2,0)", 180.0),
    (
        "B5",
        "=COUPDAYSNC(DATE(2025,3,15),DATE(2027,1,1),2,0)",
        106.0,
    ),
    (
        "B6",
        "=COUPNCD(DATE(2025,3,15),DATE(2027,1,1),2,0)",
        45_839.0,
    ),
    ("B7", "=COUPNUM(DATE(2025,3,15),DATE(2027,1,1),2,0)", 4.0),
    (
        "B8",
        "=COUPPCD(DATE(2025,3,15),DATE(2027,1,1),2,0)",
        45_658.0,
    ),
    ("B9", "=DISC(DATE(2025,1,1),DATE(2025,7,1),97,100,0)", 0.06),
    (
        "B10",
        "=DURATION(DATE(2025,1,1),DATE(2030,1,1),0.05,0.04,2,0)",
        4.498_903_644_526_2,
    ),
    (
        "B11",
        "=INTRATE(DATE(2025,1,1),DATE(2025,7,1),970,1000,0)",
        0.061_855_670_103_093,
    ),
    (
        "B12",
        "=MDURATION(DATE(2025,1,1),DATE(2030,1,1),0.05,0.04,2,0)",
        4.410_689_847_574_7,
    ),
    (
        "B13",
        "=ODDFPRICE(DATE(2025,2,1),DATE(2030,3,1),DATE(2024,11,15),DATE(2025,3,1),0.05,0.06,100,2,0)",
        95.673_855_249_015,
    ),
    (
        "B14",
        "=ODDFYIELD(DATE(2025,2,1),DATE(2030,3,1),DATE(2024,11,15),DATE(2025,3,1),0.05,95,100,2,0)",
        0.061_605_745_668_863,
    ),
    (
        "B15",
        "=ODDLPRICE(DATE(2025,2,1),DATE(2025,6,15),DATE(2024,10,15),0.05,0.06,100,2,0)",
        99.603_747_781_038,
    ),
    (
        "B16",
        "=ODDLYIELD(DATE(2025,2,1),DATE(2025,6,15),DATE(2024,10,15),0.05,99,100,2,0)",
        0.076_504_400_859_952,
    ),
    (
        "B17",
        "=PRICE(DATE(2025,1,1),DATE(2030,1,1),0.05,0.04,100,2,0)",
        104.491_292_503_12,
    ),
    (
        "B18",
        "=PRICEDISC(DATE(2025,1,1),DATE(2025,7,1),0.04,100,0)",
        98.0,
    ),
    (
        "B19",
        "=PRICEMAT(DATE(2025,1,1),DATE(2025,7,1),DATE(2024,7,1),0.05,0.04,0)",
        100.441_176_470_59,
    ),
    (
        "B20",
        "=RECEIVED(DATE(2025,1,1),DATE(2025,7,1),970,0.05,0)",
        994.871_794_871_79,
    ),
    (
        "B21",
        "=TBILLEQ(DATE(2025,1,1),DATE(2025,7,1),0.04)",
        0.041_387_912_461_7,
    ),
    (
        "B22",
        "=TBILLPRICE(DATE(2025,1,1),DATE(2025,7,1),0.04)",
        97.988_888_888_889,
    ),
    (
        "B23",
        "=TBILLYIELD(DATE(2025,1,1),DATE(2025,7,1),98)",
        0.040_590_821_964_144,
    ),
    (
        "B24",
        "=YIELD(DATE(2025,1,1),DATE(2030,1,1),0.05,95,100,2,0)",
        0.061_776_246_409_029,
    ),
    (
        "B25",
        "=YIELDDISC(DATE(2025,1,1),DATE(2025,7,1),97,100,0)",
        0.061_855_670_103_093,
    ),
    (
        "B26",
        "=YIELDMAT(DATE(2025,1,1),DATE(2025,7,1),DATE(2024,7,1),0.05,98,0)",
        0.089_552_238_805_970,
    ),
];

const FIXED_INCOME_ERRORS: [(&str, &str, ExcelError); 3] = [
    (
        "D1",
        "=COUPDAYBS(DATE(2025,3,15),DATE(2027,1,1),2,5)",
        ExcelError::Number,
    ),
    (
        "D2",
        "=ACCRINT(DATE(2024,1,1),DATE(2024,7,1),DATE(2025,1,1),0.05,1000,3)",
        ExcelError::Number,
    ),
    (
        "D3",
        "=ODDFPRICE(DATE(2025,2,1),DATE(2025,3,1),DATE(2024,11,15),DATE(2025,3,1),0.05,0.06,100,2,0)",
        ExcelError::Number,
    ),
];

#[test]
fn engineering_functions_survive_edit_write_and_reopen() {
    let formulas = ENGINEERING_FORMULAS
        .iter()
        .copied()
        .chain(ENGINEERING_ERRORS.iter().map(|(a, f, _)| (*a, *f)))
        .collect::<Vec<_>>();
    let inputs = [
        ("A1", 1.5),
        ("A2", 2.0),
        ("A3", 2.0),
        ("A4", 3.0),
        ("A5", 4.0),
    ];
    let (mut session, sheet) = calculated_session(&inputs, &formulas);
    let initial = session.calculation().expect("initial calculation");
    assert_engineering_results(initial, sheet);
    assert_error_results(initial, sheet, &ENGINEERING_ERRORS);

    let edits = [("A1", 2.0), ("A3", 12.0), ("A4", 5.0), ("A5", -2.0)];
    edit_and_recalculate(&mut session, sheet, &edits);
    let incremental = session.calculation().expect("incremental calculation");
    assert_eq!(
        cell_result(incremental, sheet, "B5"),
        Some(&CalculationCellResult::Value(
            CellValue::number(12_000.0).expect("finite")
        )),
    );
    assert_eq!(
        cell_result(incremental, sheet, "B6"),
        Some(&CalculationCellResult::Value(CellValue::Text(
            "5-2i".to_owned()
        ))),
    );
    assert_error_results(incremental, sheet, &ENGINEERING_ERRORS);
    assert_written_workbook_reopens(
        &session,
        sheet,
        &[
            ("A1", 2.0),
            ("A2", 2.0),
            ("A3", 12.0),
            ("A4", 5.0),
            ("A5", -2.0),
        ],
        &formulas,
    );
}

#[test]
fn fixed_income_functions_survive_edit_write_and_reopen() {
    let formulas = FIXED_INCOME_FORMULAS
        .iter()
        .map(|(a, f, _)| (*a, *f))
        .chain(FIXED_INCOME_ERRORS.iter().map(|(a, f, _)| (*a, *f)))
        .collect::<Vec<_>>();
    let (mut session, sheet) = calculated_session(&[("A1", 0.05)], &formulas);
    let initial = session.calculation().expect("initial calculation");
    assert_fixed_income_results(initial, sheet);
    assert_error_results(initial, sheet, &FIXED_INCOME_ERRORS);

    let delta = edit_and_recalculate(&mut session, sheet, &[("A1", 0.06)]);
    assert_eq!(delta.dirty_count(), 1);
    assert_eq!(delta.evaluated_count(), 1);
    assert_eq!(delta.changed_cells().len(), 1);
    assert_eq!(delta.changed_cells()[0].cell().address(), address_of("B1"));
    assert_eq!(
        cell_result(
            session.calculation().expect("incremental calculation"),
            sheet,
            "B1"
        ),
        Some(&CalculationCellResult::Value(
            CellValue::number(60.0).expect("finite changed accrual")
        )),
        "the referenced rate edit must re-evaluate ACCRINT",
    );
    assert_written_workbook_reopens(&session, sheet, &[("A1", 0.06)], &formulas);
}

/// A session over a workbook that was written and read back, after its first full calculation.
fn calculated_session(
    inputs: &[(&str, f64)],
    formulas: &[(&str, &str)],
) -> (WorkbookCalculationSession, SheetId) {
    let mut draft = WorkbookDraft::new();
    let sheet = draft.workbook().sheets()[0].id();
    for (address, value) in inputs {
        draft
            .set_cell_value(
                sheet,
                address_of(address),
                CellValue::number(*value).expect("finite generated input"),
            )
            .expect("generated input cell");
    }
    for (address, formula) in formulas {
        draft
            .set_cell_formula(
                sheet,
                address_of(address),
                FormulaText::from_user_input(*formula).expect("generated formula"),
            )
            .expect("generated formula cell");
    }
    let calculation = calculate_workbook(draft.workbook(), CalculationOptions::default());
    let written = write_xlsx_draft_bytes(
        &draft,
        &calculation,
        cellrune::RecalculationWriteOptions::default(),
    )
    .expect("write generated workbook");
    let document = open_xlsx_document_bytes(written.bytes(), cellrune::OpenOptions::default())
        .expect("read generated workbook");
    let mut session = WorkbookCalculationSession::new(WorkbookDraft::from_document(&document));
    let initial = session
        .recalculate(
            RecalculationMode::Auto,
            CalculationOptions::default(),
            CancellationToken::new(),
        )
        .expect("initial full calculation");
    assert_eq!(initial.mode(), CalculationExecutionMode::Full);
    (session, sheet)
}

/// Edits the inputs and requires the incremental result to equal a fresh full calculation's.
fn edit_and_recalculate(
    session: &mut WorkbookCalculationSession,
    sheet: SheetId,
    edits: &[(&str, f64)],
) -> cellrune::CalculationDelta {
    session
        .apply_changes(
            session.workbook().semantic_revision(),
            EditBatch::new(
                edits
                    .iter()
                    .map(|(address, value)| set_number(sheet, address, *value))
                    .collect::<Vec<_>>(),
            ),
        )
        .expect("input edit");
    let delta = session
        .recalculate(
            RecalculationMode::Incremental,
            CalculationOptions::default(),
            CancellationToken::new(),
        )
        .expect("incremental calculation after input edit");
    assert_eq!(delta.mode(), CalculationExecutionMode::Incremental);
    let incremental = session.calculation().expect("incremental calculation");
    let fresh = calculate_workbook(session.workbook(), CalculationOptions::default());
    assert_eq!(
        incremental.cells().collect::<Vec<_>>(),
        fresh.cells().collect::<Vec<_>>(),
        "incremental calculation must match a fresh full calculation",
    );
    assert_eq!(incremental.provenance(), fresh.provenance());
    delta
}

/// Writes the session's results and requires the reopened file to hold the same inputs, formulas
/// and saved results, and to calculate to the same values.
fn assert_written_workbook_reopens(
    session: &WorkbookCalculationSession,
    sheet: SheetId,
    inputs: &[(&str, f64)],
    formulas: &[(&str, &str)],
) {
    let calculation = session.calculation().expect("current calculation");
    let output = write_xlsx_draft_bytes(
        session.draft(),
        calculation,
        cellrune::RecalculationWriteOptions::default(),
    )
    .expect("write incrementally recalculated workbook");
    let reopened = open_xlsx_document_bytes(output.bytes(), cellrune::OpenOptions::default())
        .expect("reopen written workbook");
    let reopened_sheet = reopened
        .workbook()
        .sheet_by_id(sheet)
        .expect("reopened Sheet1");

    for (address, expected) in inputs {
        assert_eq!(
            reopened_sheet
                .cell_by_a1(address)
                .expect("valid input address")
                .expect("reopened input cell")
                .content(),
            &CellContent::Literal(CellValue::number(*expected).expect("finite input")),
            "input preservation at {address}",
        );
    }
    for (address, formula) in formulas {
        let cell = reopened_sheet
            .cell_by_a1(address)
            .expect("valid formula address")
            .expect("reopened formula cell");
        let CellContent::Formula(reopened_formula) = cell.content() else {
            panic!("formula was not preserved at {address}");
        };
        assert_eq!(
            reopened_formula.text().expect("formula text").as_str(),
            formula
                .strip_prefix('=')
                .expect("generated formula has leading equals"),
            "formula preservation at {address}",
        );
        assert_eq!(
            reopened_formula.saved_result(),
            &SavedResult::Present(saved_value(calculation, sheet, address)),
            "saved-result preservation at {address}",
        );
    }

    let reopened_calculation =
        calculate_workbook(reopened.workbook(), CalculationOptions::default());
    assert_eq!(
        reopened_calculation.cells().collect::<Vec<_>>(),
        calculation.cells().collect::<Vec<_>>(),
        "reopened calculation must match the incremental result",
    );
}

fn assert_engineering_results(calculation: &CalculationSnapshot, sheet: SheetId) {
    for (address, expected) in [
        ("B1", 0.337_834_618_335_680_74_f64),
        ("B2", 0.232_087_672_144_214_72),
        ("B3", 0.583_655_963_256_650_8),
        ("B4", -0.932_193_759_762_973_9),
        ("B5", 2_000.0),
        ("B7", 5.0),
        ("B8", 4.0),
        ("B9", 0.927_295_218_001_612_2),
        ("B16", 3.0),
    ] {
        let Some(CalculationCellResult::Value(CellValue::Number(actual))) =
            cell_result(calculation, sheet, address)
        else {
            panic!("expected numeric result at {address}");
        };
        let tolerance = 5e-13 + 5e-13 * expected.abs();
        assert!(
            (actual.get() - expected).abs() <= tolerance,
            "unexpected result at {address}: expected {expected}, got {}",
            actual.get(),
        );
    }
    for (address, expected) in [
        ("B6", "3+4i"),
        ("B10", "3-4i"),
        ("B11", "-1+2i"),
        ("B12", "-13.1287830814622-15.200784463068i"),
        ("B13", "1.6094379124341+0.927295218001612i"),
        ("B14", "-117+44i"),
        ("B15", "11-2i"),
        ("B17", "2+i"),
        ("B18", "2+6i"),
        ("B19", "4+2i"),
    ] {
        assert_eq!(
            cell_result(calculation, sheet, address),
            Some(&CalculationCellResult::Value(CellValue::Text(
                expected.to_owned(),
            ))),
            "unexpected result at {address}",
        );
    }
}

fn assert_fixed_income_results(calculation: &CalculationSnapshot, sheet: SheetId) {
    for (address, _, expected) in FIXED_INCOME_FORMULAS {
        let Some(CalculationCellResult::Value(CellValue::Number(actual))) =
            cell_result(calculation, sheet, address)
        else {
            panic!("expected numeric result at {address}");
        };
        let tolerance = 5e-9 + 5e-9 * expected.abs();
        assert!(
            (actual.get() - expected).abs() <= tolerance,
            "unexpected result at {address}: expected {expected}, got {}",
            actual.get(),
        );
    }
}

fn assert_error_results(
    calculation: &CalculationSnapshot,
    sheet: SheetId,
    formulas: &[(&str, &str, ExcelError)],
) {
    for (address, _, expected) in formulas {
        assert_eq!(
            cell_result(calculation, sheet, address),
            Some(&CalculationCellResult::Value(CellValue::Error(*expected))),
            "unexpected error at {address}",
        );
    }
}

fn cell_result<'a>(
    calculation: &'a CalculationSnapshot,
    sheet: SheetId,
    address: &str,
) -> Option<&'a CalculationCellResult> {
    calculation.cell(CalculationCellId::new(sheet, address_of(address)))
}

fn saved_value(calculation: &CalculationSnapshot, sheet: SheetId, address: &str) -> CellValue {
    match cell_result(calculation, sheet, address) {
        Some(CalculationCellResult::Value(value)) => value.clone(),
        Some(CalculationCellResult::Unavailable(issue)) => {
            panic!("expected a saved value at {address}, got unavailable {issue:?}")
        }
        None => panic!("expected a saved value at {address}, got no result"),
    }
}

fn set_number(sheet: SheetId, address: &str, value: f64) -> WorkbookChange {
    WorkbookChange::set_cell_value(
        sheet,
        address_of(address),
        CellValue::number(value).expect("finite input edit"),
    )
}

fn address_of(address: &str) -> CellAddress {
    CellAddress::from_a1(address).expect("valid generated workbook address")
}
