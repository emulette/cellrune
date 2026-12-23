//! Formulas that read the cells a file stores of the workbooks it links to. The results are the
//! ones Excel gives for such a file while it cannot open the linked workbook.

use cellrune::{
    CalculationCellId, CalculationCellResult, CalculationOptions, CalculationSnapshot,
    CalculationTarget, CancellationToken, CellAddress, CellValue, EditBatch, FormulaText,
    OpenOptions, RecalculationMode, SheetId, SheetName, TargetCalculationLimits,
    WorkbookCalculationSession, WorkbookChange, WorkbookDraft, XlsxDocument, calculate_targets,
    calculate_workbook, open_xlsx_document_bytes,
};

use crate::support::generated_xlsx::generated_package;

const CONTENT_TYPES: &str = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/externalLinks/externalLink1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.externalLink+xml"/></Types>"#;
const ROOT_RELATIONSHIPS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#;
const WORKBOOK: &str = r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Main" sheetId="1" r:id="rId1"/></sheets><externalReferences><externalReference r:id="rId2"/></externalReferences><definedNames><definedName name="Linked">[1]Data!$B$1:$B$4</definedName></definedNames></workbook>"#;
const WORKBOOK_RELATIONSHIPS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/externalLink" Target="externalLinks/externalLink1.xml"/></Relationships>"#;
const LINK_RELATIONSHIPS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/externalLinkPath" Target="source.xlsx" TargetMode="External"/></Relationships>"#;
const LINK: &str = r##"<externalLink xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><externalBook xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="rId1"><sheetNames><sheetName val="Data"/><sheetName val="Mid"/><sheetName val="More"/><sheetName val="Unread"/></sheetNames><definedNames><definedName name="Cst" refersTo="#REF!"/><definedName name="Loc" refersTo="='Data'!$C$1" sheetId="0"/><definedName name="Nm" refersTo="='Data'!$B$2"/><definedName name="Rg" refersTo="='Data'!$B$1:$B$4"/></definedNames><sheetDataSet><sheetData sheetId="0"><row r="1"><cell r="A1"><v>1.5</v></cell><cell r="B1"><v>1</v></cell><cell r="C1"><v>40</v></cell><cell r="E1" t="str"><v>a</v></cell><cell r="F1" t="str"><v>b</v></cell><cell r="G1" t="e"><v>#DIV/0!</v></cell><cell r="H1" t="str"><v>a</v></cell></row><row r="2"><cell r="A2" t="str"><v>7</v></cell><cell r="B2"><v>2</v></cell><cell r="C2"><v>30</v></cell><cell r="E2"><v>1</v></cell><cell r="F2"><v>5</v></cell><cell r="H2"><v>2</v></cell></row><row r="3"><cell r="A3" t="str"><v>txt _x005F_x0041_</v></cell><cell r="B3"><v>3</v></cell><cell r="C3"><v>20</v></cell><cell r="E3"><v>2</v></cell><cell r="F3"><v>6</v></cell></row><row r="4"><cell r="A4" t="b"><v>1</v></cell><cell r="B4"><v>4</v></cell><cell r="C4"><v>10</v></cell></row><row r="5"><cell r="A5"><v>3</v></cell></row></sheetData><sheetData sheetId="1"><row r="1"><cell r="B1"><v>100</v></cell></row></sheetData><sheetData sheetId="2"><row r="1"><cell r="B1"><v>1000</v></cell></row></sheetData></sheetDataSet></externalBook></externalLink>"##;

/// A workbook whose `Main` sheet holds 2 in Z1 and `formulas` down column A.
fn linking_workbook(link: &str, formulas: &[&str]) -> XlsxDocument {
    let rows = formulas
        .iter()
        .enumerate()
        .map(|(index, formula)| {
            let row = index + 1;
            let formula = formula.replace('&', "&amp;").replace('<', "&lt;");
            let input = if row == 1 {
                r#"<c r="Z1"><v>2</v></c>"#
            } else {
                ""
            };
            format!(r#"<row r="{row}"><c r="A{row}"><f>{formula}</f></c>{input}</row>"#)
        })
        .collect::<String>();
    let sheet = format!(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{rows}</sheetData></worksheet>"#
    );
    let package = generated_package(&[
        ("[Content_Types].xml", CONTENT_TYPES),
        ("_rels/.rels", ROOT_RELATIONSHIPS),
        ("xl/workbook.xml", WORKBOOK),
        ("xl/_rels/workbook.xml.rels", WORKBOOK_RELATIONSHIPS),
        ("xl/worksheets/sheet1.xml", &sheet),
        ("xl/externalLinks/externalLink1.xml", link),
        (
            "xl/externalLinks/_rels/externalLink1.xml.rels",
            LINK_RELATIONSHIPS,
        ),
    ]);
    open_xlsx_document_bytes(&package, OpenOptions::default()).expect("linking workbook")
}

fn cell(row: usize) -> CalculationCellId {
    CalculationCellId::new(
        SheetId::new(1).expect("sheet ID"),
        CellAddress::from_indices(u32::try_from(row).expect("row"), 1).expect("address"),
    )
}

/// The result as Excel shows it, or `unavailable`.
fn shown(result: Option<&CalculationCellResult>) -> String {
    match result.expect("formula result") {
        CalculationCellResult::Value(CellValue::Number(number)) => number.get().to_string(),
        CalculationCellResult::Value(CellValue::Text(text)) => text.clone(),
        CalculationCellResult::Value(CellValue::Logical(true)) => "TRUE".to_owned(),
        CalculationCellResult::Value(CellValue::Logical(false)) => "FALSE".to_owned(),
        CalculationCellResult::Value(CellValue::Error(error)) => error.as_str().to_owned(),
        CalculationCellResult::Unavailable(_) => "unavailable".to_owned(),
        other => panic!("unexpected result {other:?}"),
    }
}

/// Checks each formula's result in a full and in a targeted calculation.
fn assert_results(link: &str, cases: &[(&str, &str)]) {
    let formulas = cases
        .iter()
        .map(|(formula, _)| *formula)
        .collect::<Vec<_>>();
    let document = linking_workbook(link, &formulas);
    let workbook = document.workbook();
    let calculation = calculate_workbook(workbook, CalculationOptions::default());
    for (index, (formula, expected)) in cases.iter().enumerate() {
        let target = cell(index + 1);
        let full = calculation.cell(target);
        assert_eq!(shown(full), *expected, "{formula}");
        let targeted = calculate_targets(
            workbook,
            &[CalculationTarget::cell(target)],
            CalculationOptions::default(),
            TargetCalculationLimits::default(),
            CancellationToken::new(),
        )
        .expect("targeted calculation");
        assert_eq!(targeted.cell(target), full, "{formula}");
    }
}

#[test]
fn formulas_read_the_stored_cells_of_a_linked_workbook() {
    assert_results(
        LINK,
        &[
            ("[1]Data!A1", "1.5"),
            ("[1]Data!A3", "txt _x0041_"),
            ("[1]Data!A4", "TRUE"),
            ("[1]Data!G1", "#DIV/0!"),
            ("SUM([1]Data!A1:A9)", "4.5"),
            ("COUNTA([1]Data!A1:A9)", "5"),
            ("SUM([1]Data!A2)", "0"),
            ("SUM([1]Data!B:B)", "10"),
            ("SUM([1]Data!1:1)", "#DIV/0!"),
            ("VLOOKUP(2,[1]Data!B1:C4,2,0)", "30"),
            ("INDEX([1]Data!B1:C4,Z1,2)", "30"),
            ("MATCH(3,'[1]Data'!B1:B4,0)", "3"),
            ("SUMPRODUCT([1]data!B1:B4,[1]DATA!C1:C4)", "200"),
            ("ROW([1]Data!B5)", "5"),
            ("ISREF([1]Data!A1)", "TRUE"),
            ("SUM([1]Data!B1:B4 [1]Data!B2:C2)", "2"),
            ("SUM(([1]Data!B1,[1]Data!B3))", "4"),
            ("SUM('[1]Data:More'!B1)", "1101"),
            ("[1]!Nm*2", "4"),
            ("SUM([1]!rg)", "10"),
            ("[1]Data!Loc", "40"),
            ("[1]!Cst", "#REF!"),
            ("SUM(Linked)", "10"),
        ],
    );
}

#[test]
fn functions_that_need_an_open_workbook_refuse_a_linked_one() {
    assert_results(
        LINK,
        &[
            ("COUNTBLANK([1]Data!A1:A9)", "#VALUE!"),
            ("SUMIF([1]Data!B1:B4,\">1\")", "#VALUE!"),
            ("SUMIF(Z1:Z4,\">1\",[1]Data!B1:B4)", "#VALUE!"),
            ("COUNTIF([1]Data!B1:B4,\">1\")", "#VALUE!"),
            ("SUMIFS([1]Data!B1:B4,[1]Data!B1:B4,\">1\")", "#VALUE!"),
            ("_xlfn.MAXIFS(Z1:Z4,[1]Data!B1:B4,1)", "#VALUE!"),
            ("DSUM([1]Data!E1:F3,\"b\",[1]Data!H1:H2)", "#VALUE!"),
            ("OFFSET([1]Data!B1,1,0)", "#VALUE!"),
            ("SUM([1]Data!B1:[1]Data!B3)", "#REF!"),
            ("INDIRECT(\"[1]Data!B2\")", "#REF!"),
            ("SUM(_xlfn.ANCHORARRAY([1]Data!B1))", "#REF!"),
            ("CELL(\"contents\",[1]Data!A1)", "#N/A"),
            ("_xlfn.SHEET([1]Data!B1)", "#N/A"),
            ("_xlfn.SHEETS([1]Data!B1)", "#N/A"),
            ("_xlfn.ISFORMULA([1]Data!B1)", "#N/A"),
            ("_xlfn.FORMULATEXT([1]Data!B1)", "#N/A"),
        ],
    );
}

#[test]
fn a_cell_that_is_not_stored_is_blank_only_when_the_link_stores_every_filled_cell() {
    assert_results(
        LINK,
        &[
            ("ISBLANK([1]Data!A7)", "TRUE"),
            ("[1]Data!Z99", "0"),
            ("[1]Unread!A1", "unavailable"),
            ("[2]Data!A1", "unavailable"),
            ("[1]Absent!A1", "unavailable"),
            ("[1]!Absent", "unavailable"),
            ("SUM('[1]Data:Unread'!B1)", "unavailable"),
        ],
    );
    let failed_refresh = LINK.replace(
        r#"<sheetData sheetId="0">"#,
        r#"<sheetData sheetId="0" refreshError="1">"#,
    );
    let unread_cell = LINK.replace(
        r#"<row r="5">"#,
        r#"<row r="5"><cell r="B5" t="e" vm="1"><v>#VALUE!</v></cell>"#,
    );
    for link in [failed_refresh, unread_cell] {
        assert_results(
            &link,
            &[
                ("SUM([1]Data!B1:B4)", "10"),
                ("SUM([1]Data!B1:B5)", "unavailable"),
                ("[1]Data!Z99", "unavailable"),
            ],
        );
    }
}

fn recalculated(session: &mut WorkbookCalculationSession, change: WorkbookChange) -> String {
    let revision = session.workbook().semantic_revision();
    session
        .apply_changes(revision, EditBatch::new([change]))
        .expect("edit");
    session
        .recalculate(
            RecalculationMode::Auto,
            CalculationOptions::default(),
            CancellationToken::new(),
        )
        .expect("calculation of the edit");
    let calculation: &CalculationSnapshot = session.calculation().expect("installed calculation");
    let full = calculate_workbook(session.workbook(), CalculationOptions::default());
    assert_eq!(calculation.cell(cell(1)), full.cell(cell(1)));
    shown(calculation.cell(cell(1)))
}

#[test]
fn edits_keep_the_stored_cells_and_do_not_guess_at_others() {
    let document = linking_workbook(LINK, &["INDEX([1]Data!B1:C5,Z1,2)", "[1]!Rg"]);
    let main = SheetId::new(1).expect("sheet ID");
    let mut session = WorkbookCalculationSession::new(WorkbookDraft::from_document(&document));
    session
        .recalculate(
            RecalculationMode::Full,
            CalculationOptions::default(),
            CancellationToken::new(),
        )
        .expect("full calculation");
    let input = CellAddress::from_a1("Z1").expect("address");
    let output = CellAddress::from_a1("A1").expect("address");
    let formula = |text: &str| WorkbookChange::SetCellFormula {
        sheet_id: main,
        address: output,
        formula: FormulaText::from_user_input(text).expect(text),
    };
    let mut result = |change| recalculated(&mut session, change);

    assert_eq!(
        result(WorkbookChange::SetCellValue {
            sheet_id: main,
            address: input,
            value: CellValue::number(3.0).expect("number"),
        }),
        "20"
    );
    assert_eq!(
        result(WorkbookChange::AddSheet {
            name: SheetName::new("Added").expect("sheet name")
        }),
        "20"
    );
    // B5 lies in the area the file's formula reads, so it is known to be blank.
    assert_eq!(result(formula("=ISBLANK([1]Data!B5)")), "TRUE");
    assert_eq!(result(formula("=[1]Data!A5")), "3");
    assert_eq!(result(formula("=[1]Data!A6")), "unavailable");
}
