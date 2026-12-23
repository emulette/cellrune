use crate::workbook::{NonWorksheetTabs, WorkbookSnapshotInput};
use crate::{
    CalculationHints, CellAddress, CellContent, CellRange, CellValue, DataValidation,
    DataValidationType, DateSystem, DefinedName, DefinedNameScope, EditBatch, FormulaCell,
    FormulaDialect, FormulaMetadata, FormulaText, NumberFormat, Provenance, Row, SavedResult,
    SharedFormulaRole, Sheet, SheetId, SheetName, SheetVisibility, Table, TableColumn,
    TableFormula, TableId, TableName, TableType, ValidationError, WorkbookChange, WorkbookDraft,
    WorkbookSnapshot, WorkbookSource,
};

fn address(value: &str) -> CellAddress {
    CellAddress::from_a1(value).expect("cell address")
}

fn range(value: &str) -> CellRange {
    let (start, end) = value.split_once(':').expect("range");
    CellRange::new(address(start), address(end)).expect("range")
}

const TABLE: fn() -> TableId = || TableId::new(1).expect("table ID");

/// The Excel probe: `T` at A1:C4 with columns `a`, `b`, and `c`, read from column H.
fn draft() -> WorkbookDraft {
    draft_with("A1:C4", None)
}

/// The same sheet with the table over `table_range`, whose column `c` is calculated by
/// `calculated`.
fn draft_with(table_range: &str, calculated: Option<&str>) -> WorkbookDraft {
    draft_of(table(table_range, 1, calculated))
}

fn table(table_range: &str, header_row_count: u32, calculated: Option<&str>) -> Table {
    Table::new(
        TABLE(),
        TableName::new("T").expect("name"),
        TableName::new("T").expect("display name"),
        range(table_range),
        header_row_count,
        0,
        [("a", None), ("b", None), ("c", calculated)]
            .into_iter()
            .zip(1..)
            .map(|((name, formula), id)| {
                let formula = formula.map(|text| {
                    TableFormula::new(FormulaText::from_xlsx(text).expect("formula"), false)
                });
                TableColumn::new(id, name, None)
                    .expect("column")
                    .with_metadata(None, formula, None)
            })
            .collect(),
    )
    .expect("table")
}

fn draft_of(table: Table) -> WorkbookDraft {
    let mut sheet = Sheet::new(
        SheetId::new(1).expect("sheet ID"),
        SheetName::new("S1").expect("sheet name"),
        SheetVisibility::Visible,
    );
    let mut put = |cell: &str, content: CellContent| {
        sheet.upsert_cell(address(cell), content, NumberFormat::default());
    };
    for (cell, text) in [("A1", "a"), ("B1", "b"), ("C1", "c"), ("D1", "d")] {
        put(cell, CellContent::Literal(CellValue::Text(text.to_owned())));
    }
    for row in 2..=4 {
        for column in ["A", "B", "C"] {
            put(
                &format!("{column}{row}"),
                CellContent::Literal(CellValue::number(f64::from(row)).expect("number")),
            );
        }
    }
    for (cell, formula) in [
        ("H1", "SUM(T[c])"),
        ("H2", "SUM(T[[a]:[c]])"),
        ("H3", "SUM(T[[a]:[b]])"),
        ("H4", "T[[#Headers],[c]]"),
        ("H5", "SUM(T[a])"),
    ] {
        put(
            cell,
            CellContent::Formula(FormulaCell::new(
                FormulaDialect::ExcelA1,
                FormulaText::from_xlsx(formula).expect("formula"),
                SavedResult::Missing,
                FormulaMetadata::Normal,
            )),
        );
    }
    sheet.set_tables(vec![table]);
    WorkbookDraft::from_snapshot_for_test(
        WorkbookSnapshot::new_with_input(WorkbookSnapshotInput {
            sheets: vec![sheet],
            non_worksheet_tabs: NonWorksheetTabs::default(),
            defined_names: Vec::new(),
            diagnostics: Vec::new(),
            date_system: DateSystem::Excel1900,
            calculation_hints: CalculationHints::default(),
            source: WorkbookSource::default(),
            provenance: Provenance::new(crate::ProviderIdentity::writer(), None),
        })
        .expect("workbook"),
    )
}

fn formula_at(draft: &WorkbookDraft, cell: &str) -> String {
    let sheet = &draft.workbook().sheets()[0];
    match sheet.cell(address(cell)).expect("cell").content() {
        CellContent::Formula(formula) => formula.text().expect("text").as_str().to_owned(),
        CellContent::Literal(_) => panic!("{cell} holds a formula"),
    }
}

fn formulas(draft: &WorkbookDraft) -> Vec<String> {
    ["H1", "H2", "H3", "H4", "H5"]
        .into_iter()
        .map(|cell| formula_at(draft, cell))
        .collect()
}

fn columns(draft: &WorkbookDraft) -> (CellRange, Vec<String>) {
    let table = draft.workbook().table("T").expect("T");
    (
        table.range(),
        table
            .columns()
            .iter()
            .map(|column| column.name().to_owned())
            .collect(),
    )
}

fn set(draft: &mut WorkbookDraft, target: &str) -> Result<crate::EditReceipt, ValidationError> {
    draft.apply_changes(EditBatch::new([WorkbookChange::set_table_range(
        TABLE(),
        range(target),
    )]))
}

#[test]
fn removing_a_table_column_turns_references_that_name_it_into_ref_errors() {
    // Excel 16.114: shrinking `T` past `c` turns `T[c]` and `T[[a]:[c]]`, which end on it, into
    // `#REF!`.
    let mut draft = draft();
    let receipt = set(&mut draft, "A1:B4").expect("shrink");
    assert!(receipt.topology_changed());
    assert_eq!(receipt.changed_table_ids(), [TABLE()]);
    assert_eq!(
        formulas(&draft),
        [
            "SUM(#REF!)",
            "SUM(#REF!)",
            "SUM(T[[a]:[b]])",
            "#REF!",
            "SUM(T[a])"
        ]
    );
    assert_eq!(
        columns(&draft),
        (range("A1:B4"), vec!["a".to_owned(), "b".to_owned()])
    );
    // The removed column's cells keep their content.
    assert!(draft.workbook().sheets()[0].cell(address("C2")).is_some());

    let mut draft = self::draft();
    set(&mut draft, "B1:C4").expect("shrink from the left");
    assert_eq!(formulas(&draft)[4], "SUM(#REF!)");
    assert_eq!(
        columns(&draft),
        (range("B1:C4"), vec!["b".to_owned(), "c".to_owned()])
    );
}

#[test]
fn a_table_grows_by_rows_and_columns_at_once() {
    let mut draft = draft();
    set(&mut draft, "A1:D6").expect("grow");
    assert_eq!(
        columns(&draft),
        (
            range("A1:D6"),
            vec![
                "a".to_owned(),
                "b".to_owned(),
                "c".to_owned(),
                "d".to_owned()
            ]
        )
    );
    // Rows and a column change together: drop `a`, add `d`, and lose a data row.
    let mut draft = self::draft();
    set(&mut draft, "B1:D3").expect("shift");
    assert_eq!(
        columns(&draft),
        (
            range("B1:D3"),
            vec!["b".to_owned(), "c".to_owned(), "d".to_owned()]
        )
    );
}

#[test]
fn added_rows_hold_the_calculated_formula_as_filled_down_from_the_first_data_row() {
    // Excel 16.0.20326 stores the formula of a calculated column as its first data row reads it.
    let mut draft = draft_with("A1:C4", Some("A2*2+A$2+A1+SUM(T[a])"));
    set(&mut draft, "A1:C6").expect("grow");
    assert_eq!(formula_at(&draft, "C5"), "A5*2+A$2+A4+SUM(T[a])");
    assert_eq!(formula_at(&draft, "C6"), "A6*2+A$2+A5+SUM(T[a])");
}

#[test]
fn a_reference_to_the_header_of_a_table_without_data_rows_stays() {
    let mut draft = draft_with("A1:C1", None);
    let sheet = draft.workbook().sheets()[0].id();
    draft
        .set_cell_formula(
            sheet,
            address("H6"),
            FormulaText::from_xlsx("COUNTA(A1:C1)").expect("formula"),
        )
        .expect("formula");
    set(&mut draft, "A1:C4").expect("grow");
    assert_eq!(formula_at(&draft, "H6"), "COUNTA(A1:C1)");
}

#[test]
fn only_the_rows_of_a_headerless_or_query_table_change() {
    let query = table("A1:C4", 1, None)
        .try_with_metadata(TableType::QueryTable, true, None, None, None, None)
        .expect("query table");
    for (table, columns_changed, rows_changed, from_the_first_row) in [
        (table("A2:C4", 0, None), "A2:D4", "A2:C6", "SUM(A1:A4)"),
        (query, "A1:D4", "A1:C6", "SUM(A1:A6)"),
    ] {
        let mut draft = draft_of(table);
        let sheet = draft.workbook().sheets()[0].id();
        for (cell, formula) in [("H6", "SUM(A2:A4)"), ("H7", "SUM(A1:A4)")] {
            let formula = FormulaText::from_xlsx(formula).expect("formula");
            draft
                .set_cell_formula(sheet, address(cell), formula)
                .expect("formula");
        }
        assert_eq!(
            set(&mut draft, columns_changed).expect_err("columns"),
            ValidationError::UnsupportedTableAuthoringMetadata { table_id: 1 }
        );
        set(&mut draft, rows_changed).expect("rows");
        assert_eq!(columns(&draft).0, range(rows_changed));
        assert_eq!(formula_at(&draft, "H6"), "SUM(A2:A6)");
        assert_eq!(formula_at(&draft, "H7"), from_the_first_row);
    }
}

#[test]
fn a_range_that_moves_the_header_or_leaves_the_table_fails() {
    let mut draft = draft();
    let revision = draft.semantic_revision();
    for target in ["A2:C4", "E1:F4", "A1:C1"] {
        assert_eq!(
            set(&mut draft, target).map(|_| ()),
            Err(ValidationError::TableRangeInvalid),
            "{target}"
        );
    }
    assert_eq!(draft.semantic_revision(), revision);
    let receipt = set(&mut draft, "A1:C4").expect("unchanged");
    assert_eq!(receipt.result_revision(), revision);
}

fn formula_cell(text: &str, metadata: FormulaMetadata) -> CellContent {
    CellContent::Formula(FormulaCell::new(
        FormulaDialect::ExcelA1,
        FormulaText::from_xlsx(text).expect("formula"),
        SavedResult::Missing,
        metadata,
    ))
}

/// Sheets `S1`, with the table `T` over `table` and `on_s1` down column J, and `S2`, with `on_s2`
/// down column A, and the workbook names `names`.
fn covered_draft(
    table: &str,
    totals_rows: u32,
    on_s1: Vec<CellContent>,
    on_s2: Vec<CellContent>,
    names: &[&str],
    validations: Vec<DataValidation>,
) -> WorkbookDraft {
    let sheet = |id: u32, name: &str, column: u32, contents: Vec<CellContent>| {
        let mut sheet = Sheet::new(
            SheetId::new(id).expect("sheet ID"),
            SheetName::new(name).expect("sheet name"),
            SheetVisibility::Visible,
        );
        for (row, content) in (1..).zip(contents) {
            let address = CellAddress::from_indices(row, column).expect("address");
            sheet.upsert_cell(address, content, NumberFormat::default());
        }
        sheet
    };
    let mut first = sheet(1, "S1", 10, on_s1);
    for (cell, text) in [("A1", "p"), ("B1", "q")] {
        first.upsert_cell(
            address(cell),
            CellContent::Literal(CellValue::Text(text.to_owned())),
            NumberFormat::default(),
        );
    }
    first.set_tables(vec![
        Table::new(
            TABLE(),
            TableName::new("T").expect("name"),
            TableName::new("T").expect("display name"),
            range(table),
            1,
            totals_rows,
            vec![
                TableColumn::new(1, "p", None).expect("column"),
                TableColumn::new(2, "q", None).expect("column"),
            ],
        )
        .expect("table"),
    ]);
    first.set_data_validations(validations);
    let defined_names = (1..)
        .zip(names)
        .map(|(index, text)| {
            DefinedName::new(
                format!("Name{index}_"),
                DefinedNameScope::Workbook,
                FormulaText::from_xlsx(*text).expect("formula"),
                false,
            )
            .expect("defined name")
        })
        .collect();
    WorkbookDraft::from_snapshot_for_test(
        WorkbookSnapshot::new_with_input(WorkbookSnapshotInput {
            sheets: vec![first, sheet(2, "S2", 1, on_s2)],
            non_worksheet_tabs: NonWorksheetTabs::default(),
            defined_names,
            diagnostics: Vec::new(),
            date_system: DateSystem::Excel1900,
            calculation_hints: CalculationHints::default(),
            source: WorkbookSource::default(),
            provenance: Provenance::new(crate::ProviderIdentity::writer(), None),
        })
        .expect("workbook"),
    )
}

/// The formulas in column J of `S1` and column A of `S2`, and the defined names.
fn covered_formulas(draft: &WorkbookDraft) -> [Vec<String>; 3] {
    let workbook = draft.workbook();
    let sheet = |index: usize, column: u32| {
        workbook
            .sheets()
            .get(index)
            .into_iter()
            .flat_map(Sheet::cells)
            .filter(|cell| cell.address().column().get() == column)
            .filter_map(|cell| match cell.content() {
                CellContent::Formula(formula) => {
                    formula.text().map(|text| text.as_str().to_owned())
                }
                CellContent::Literal(_) => None,
            })
            .collect()
    };
    [
        sheet(0, 10),
        sheet(1, 1),
        workbook
            .defined_names()
            .iter()
            .map(|name| name.formula().as_str().to_owned())
            .collect(),
    ]
}

#[test]
fn references_that_cover_the_data_rows_change_with_them() {
    // Excel 16.0.20326: a table resized from the first range to the second.
    let grown: &[(&str, &str)] = &[
        ("SUM(A2:A3)", "SUM(A2:A5)"),
        ("SUM($A$2:$A$3)", "SUM($A$2:$A$5)"),
        ("SUM(A$2:A$3)", "SUM(A$2:A$5)"),
        ("SUM(A2:B3)", "SUM(A2:B5)"),
        ("SUM(A1:B3)", "SUM(A1:B5)"),
        ("SUM(A2:A3 A2:B2)", "SUM(A2:A5 A2:B2)"),
        ("SUMIF(A2:A3,1,B2:B3)", "SUMIF(A2:A5,1,B2:B5)"),
        ("SUM(A2:INDEX(A2:A3,2))", "SUM(A2:INDEX(A2:A5,2))"),
        ("SUM(A2:A2)", "SUM(A2:A2)"),
        ("SUM(A3:A3)", "SUM(A3:A3)"),
        ("SUM(A3:A4)", "SUM(A3:A4)"),
        ("SUM(A2:A4)", "SUM(A2:A4)"),
        ("SUM(A2:C3)", "SUM(A2:C3)"),
        ("SUM(C2:C3)", "SUM(C2:C3)"),
        ("SUM(A1:B1)", "SUM(A1:B1)"),
        ("SUM(A:A)", "SUM(A:A)"),
        ("SUM(2:3)", "SUM(2:3)"),
        ("SUM(T[p])", "SUM(T[p])"),
        ("SUM(S2!A2:A3)", "SUM(S2!A2:A3)"),
        ("SUM(S1:S2!A2:A3)", "SUM(S1:S2!A2:A3)"),
    ];
    let with_totals: &[(&str, &str)] = &[
        ("A4", "A6"),
        ("A4:B4", "A6:B6"),
        ("SUM(A4:A4)", "SUM(A6:A6)"),
        ("SUM(A1:B4)", "SUM(A1:B6)"),
        ("SUM(A2:A4)", "SUM(A2:A6)"),
        ("SUM(B3:B4)", "SUM(B3:B6)"),
        ("SUM(A2:A3)", "SUM(A2:A5)"),
        ("SUM(A4:C4)", "SUM(A4:C4)"),
        ("C4", "C4"),
    ];
    let shrunk: &[(&str, &str)] = &[
        ("SUM(A2:A5)", "SUM(A2:A3)"),
        ("SUM(A1:B5)", "SUM(A1:B3)"),
        ("SUM(A4:A5)", "SUM(A4:A5)"),
        ("SUM(A2:A4)", "SUM(A2:A4)"),
    ];
    let one_row: &[(&str, &str)] = &[("SUM(A2:A2)", "SUM(A2:A4)"), ("SUM(A2)", "SUM(A2)")];
    for (from, totals_rows, to, cases) in [
        ("A1:B3", 0, "A1:B5", grown),
        ("A1:B4", 1, "A1:B6", with_totals),
        ("A1:B5", 0, "A1:B3", shrunk),
        ("A1:B2", 0, "A1:B4", one_row),
    ] {
        let cells = cases
            .iter()
            .map(|(before, _)| formula_cell(before, FormulaMetadata::Normal))
            .collect();
        let mut draft = covered_draft(from, totals_rows, cells, Vec::new(), &[], Vec::new());
        set(&mut draft, to).expect("resize");
        let expected = cases.iter().map(|(_, after)| *after).collect::<Vec<_>>();
        assert_eq!(covered_formulas(&draft)[0], expected, "{from} to {to}");
    }

    let on_s2 = ["SUM(S1!A2:A3)", "SUM(A2:A3)"]
        .map(|text| formula_cell(text, FormulaMetadata::Normal))
        .to_vec();
    let names = ["S1!$A$2:$A$3,S1!$D$2:$D$3", "S1!$A$2:$A$2"];
    let mut draft = covered_draft("A1:B3", 0, Vec::new(), on_s2, &names, Vec::new());
    set(&mut draft, "A1:B5").expect("resize");
    let [_, on_s2, names] = covered_formulas(&draft);
    assert_eq!(on_s2, ["SUM(S1!A2:A5)", "SUM(A2:A3)"]);
    assert_eq!(names, ["S1!$A$2:$A$5,S1!$D$2:$D$3", "S1!$A$2:$A$2"]);
}

#[test]
fn a_reference_across_a_column_that_leaves_the_table_stays() {
    // Excel 16.0.20326: `C` leaves the table while it grows by rows.
    let mut draft = draft();
    for (cell, formula) in [("J1", "SUM(A2:B4)"), ("J2", "SUM(A2:C4)")] {
        draft
            .set_cell_formula(
                SheetId::new(1).expect("sheet ID"),
                address(cell),
                FormulaText::from_xlsx(formula).expect("formula"),
            )
            .expect("formula");
    }
    set(&mut draft, "A1:B6").expect("resize");
    assert_eq!(covered_formulas(&draft)[0], ["SUM(A2:B6)", "SUM(A2:C4)"]);
}

#[test]
fn a_shared_formula_group_that_only_partly_covers_the_data_rows_is_taken_apart() {
    let shared = |role| FormulaMetadata::Shared {
        group_index: 0,
        range: matches!(role, SharedFormulaRole::Anchor).then(|| range("J1:J2")),
        role,
    };
    let cells = vec![
        formula_cell("SUM(A2:A3)", shared(SharedFormulaRole::Anchor)),
        formula_cell(
            "SUM(A3:A4)",
            shared(SharedFormulaRole::Follower {
                anchor: address("J1"),
            }),
        ),
    ];
    let mut draft = covered_draft("A1:B3", 0, cells, Vec::new(), &[], Vec::new());
    set(&mut draft, "A1:B5").expect("resize");
    assert_eq!(covered_formulas(&draft)[0], ["SUM(A2:A5)", "SUM(A3:A4)"]);
    for cell in ["J1", "J2"] {
        let sheet = &draft.workbook().sheets()[0];
        let CellContent::Formula(formula) = sheet.cell(address(cell)).expect("cell").content()
        else {
            panic!("{cell} holds a formula");
        };
        assert_eq!(formula.metadata(), &FormulaMetadata::Normal, "{cell}");
    }
}

/// The ranges of every data validation on `S1`, each with its first formula.
fn validations(draft: &WorkbookDraft) -> Vec<(Vec<CellRange>, Option<String>)> {
    draft.workbook().sheets()[0]
        .data_validations()
        .iter()
        .map(|rule| {
            (
                rule.ranges().to_vec(),
                rule.formula1().map(ToOwned::to_owned),
            )
        })
        .collect()
}

#[test]
fn data_validations_that_cover_the_data_rows_change_with_them() {
    let rule = |ranges: &[&str], formula: &str| {
        DataValidation::new(
            ranges.iter().map(|text| range(text)).collect(),
            DataValidationType::Custom,
        )
        .with_formula1(formula)
    };
    // Excel 16.0.20326 resizes `T` from A1:B3 to A1:B5.
    for (before, after) in [
        (vec![vec!["A2:A3"]], vec![vec!["A2:A5"]]),
        (vec![vec!["A1:B3"]], vec![vec!["A1:B5"]]),
        (vec![vec!["A2:A3", "D2:D3"]], vec![vec!["A2:A5", "D2:D3"]]),
        (vec![vec!["A2:A2"]], vec![vec!["A2:A2"]]),
        (vec![vec!["A2:A4"]], vec![vec!["A2:A4"]]),
        (vec![vec!["A2:C3"]], vec![vec!["A2:C3"]]),
        // A row the range would grow into already has a rule.
        (
            vec![vec!["B2:B3"], vec!["B5:B5"]],
            vec![vec!["B2:B3"], vec!["B5:B5"]],
        ),
    ] {
        let rules = before.iter().map(|ranges| rule(ranges, "TRUE")).collect();
        let mut draft = covered_draft("A1:B3", 0, Vec::new(), Vec::new(), &[], rules);
        set(&mut draft, "A1:B5").expect("resize");
        let expected = after
            .iter()
            .map(|ranges| {
                (
                    ranges.iter().map(|text| range(text)).collect::<Vec<_>>(),
                    Some("TRUE".to_owned()),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(validations(&draft), expected, "{before:?}");
    }

    let rules = vec![rule(&["H1:H1"], "SUM($A$2:$A$3)>1")];
    let mut draft = covered_draft("A1:B3", 0, Vec::new(), Vec::new(), &[], rules);
    set(&mut draft, "A1:B5").expect("resize");
    assert_eq!(
        validations(&draft)[0].1.as_deref(),
        Some("SUM($A$2:$A$5)>1")
    );
}

#[test]
fn undoing_a_row_change_brings_back_what_it_changed_and_nothing_else() {
    // `A2:A5` covers the data rows only once the table has grown, so shrinking it back changes a
    // reference the change never touched, and so does growing it back over `B2`, all that is left
    // of its rows after the last one is deleted.
    let cells = ["SUM(A2:A3)", "SUM(A2:A5)"]
        .map(|text| formula_cell(text, FormulaMetadata::Normal))
        .to_vec();
    let rules = ["A2:A3", "B2:B2", "D2:D5"]
        .map(|text| {
            DataValidation::new(vec![range(text)], DataValidationType::Custom).with_formula1("TRUE")
        })
        .to_vec();
    let names = ["S1!$A$2:$A$3", "S1!$A$2:$A$5"];
    let original = covered_draft("A1:B3", 0, cells, Vec::new(), &names, rules);
    let last = Row::new(3).expect("row");
    let sheet = original.workbook().sheets()[0].id();
    for change in [
        WorkbookChange::set_table_range(TABLE(), range("A1:B5")),
        WorkbookChange::delete_rows(sheet, last, last).expect("deletion"),
    ] {
        let mut draft = original.clone();
        let receipt = draft
            .apply_changes(EditBatch::new([change]))
            .expect("change");
        assert_ne!(covered_formulas(&draft), covered_formulas(&original));
        let inverse = receipt.inverse().expect("inverse");
        assert_eq!(inverse.unrestored(), []);
        draft
            .apply_changes(EditBatch::new(inverse.changes().to_vec()))
            .expect("inverse applies");
        assert_eq!(covered_formulas(&draft), covered_formulas(&original));
        assert_eq!(validations(&draft), validations(&original));
        assert_eq!(columns(&draft), columns(&original));
    }
}
