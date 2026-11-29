use crate::workbook::WorkbookSnapshotInput;
use crate::{
    CalculationCellId, CalculationCellResult, CalculationHints, CalculationOptions, CellAddress,
    CellContent, CellRange, CellValue, DateSystem, DefinedName, DefinedNameScope, EditBatch,
    FormulaCell, FormulaDialect, FormulaMetadata, FormulaText, NumberFormat, Provenance,
    SavedResult, Sheet, SheetId, SheetName, SheetVisibility, Table, TableColumn, TableFormula,
    TableId, TableName, ValidationError, WorkbookChange, WorkbookDraft, WorkbookSnapshot,
    WorkbookSource, calculate_workbook,
};

fn id(value: u32) -> SheetId {
    SheetId::new(value).expect("sheet ID")
}

fn address(value: &str) -> CellAddress {
    CellAddress::from_a1(value).expect("cell address")
}

fn sheet(sheet_id: u32, cells: &[(&str, &str)]) -> Sheet {
    let mut sheet = Sheet::new(
        id(sheet_id),
        SheetName::new(format!("S{sheet_id}")).expect("sheet name"),
        SheetVisibility::Visible,
    );
    for (cell, input) in cells {
        let content = match input.strip_prefix('=') {
            Some(formula) => CellContent::Formula(FormulaCell::new(
                FormulaDialect::ExcelA1,
                FormulaText::from_xlsx(formula).expect("formula"),
                SavedResult::Missing,
                FormulaMetadata::Normal,
            )),
            None => match input.parse::<f64>() {
                Ok(number) => CellContent::Literal(CellValue::number(number).expect("number")),
                Err(_) => CellContent::Literal(CellValue::Text((*input).to_owned())),
            },
        };
        sheet.upsert_cell(address(cell), content, NumberFormat::default());
    }
    sheet
}

fn name(name: &str, scope: Option<u32>, formula: &str) -> DefinedName {
    DefinedName::new(
        name,
        scope.map_or(DefinedNameScope::Workbook, |sheet_id| {
            DefinedNameScope::Sheet(id(sheet_id))
        }),
        FormulaText::from_xlsx(formula).expect("name formula"),
        false,
    )
    .expect("defined name")
}

/// A workbook `Rate` on `S1!A1`, an `S2` scoped `Rate` on `S2!A1`, a workbook `Twice` that reads
/// `Rate`, and the `Calc` table on `S3` whose calculated column reads `Rate`.
fn workbook() -> WorkbookDraft {
    let s1 = sheet(
        1,
        &[
            ("A1", "10"),
            ("B1", "=Rate*2"),
            ("B2", "='S2'!Rate"),
            ("B3", "=S3!Rate"),
            ("B4", "=INDIRECT(\"Rate\")"),
            ("B5", "=Twice"),
        ],
    );
    let s2 = sheet(2, &[("A1", "20"), ("B1", "=Rate"), ("B2", "=S1!Rate")]);
    let mut s3 = sheet(3, &[("D1", "x"), ("D2", "=Rate+1")]);
    s3.set_tables(vec![
        Table::new(
            TableId::new(1).expect("table ID"),
            TableName::new("Calc").expect("table name"),
            TableName::new("Calc").expect("display name"),
            CellRange::new(address("D1"), address("D2")).expect("range"),
            1,
            0,
            vec![TableColumn::new(1, "x", None).expect("x").with_metadata(
                None,
                Some(TableFormula::new(
                    FormulaText::from_xlsx("Rate+1").expect("calculated"),
                    false,
                )),
                None,
            )],
        )
        .expect("table"),
    ]);
    let workbook = WorkbookSnapshot::new_with_input(WorkbookSnapshotInput {
        sheets: vec![s1, s2, s3],
        non_worksheet_tabs: crate::workbook::NonWorksheetTabs::default(),
        defined_names: vec![
            name("Rate", None, "'S1'!$A$1"),
            name("Rate", Some(2), "'S2'!$A$1"),
            name("Twice", None, "Rate*2"),
            name("Other", Some(3), "'S3'!$A$1"),
        ],
        diagnostics: Vec::new(),
        date_system: DateSystem::Excel1900,
        calculation_hints: CalculationHints::default(),
        source: WorkbookSource::default(),
        provenance: Provenance::new(crate::ProviderIdentity::writer(), None),
    })
    .expect("workbook");
    WorkbookDraft::from_snapshot_for_test(workbook)
}

fn formula(draft: &WorkbookDraft, sheet_id: u32, cell: &str) -> String {
    match draft
        .workbook()
        .sheet_by_id(id(sheet_id))
        .expect("sheet")
        .cell(address(cell))
        .expect("cell")
        .content()
    {
        CellContent::Formula(formula) => formula.text().expect("text").as_str().to_owned(),
        CellContent::Literal(_) => panic!("{cell} holds a formula"),
    }
}

fn names(draft: &WorkbookDraft) -> Vec<(String, DefinedNameScope, String)> {
    draft
        .workbook()
        .defined_names()
        .iter()
        .map(|name| {
            (
                name.name().to_owned(),
                name.scope(),
                name.formula().as_str().to_owned(),
            )
        })
        .collect()
}

fn values(draft: &WorkbookDraft) -> Vec<Option<CalculationCellResult>> {
    let calculation = calculate_workbook(draft.workbook(), CalculationOptions::default());
    [
        (1, "B1"),
        (1, "B2"),
        (1, "B3"),
        (1, "B5"),
        (2, "B1"),
        (2, "B2"),
    ]
    .into_iter()
    .map(|(sheet_id, cell)| {
        calculation
            .cell(CalculationCellId::new(id(sheet_id), address(cell)))
            .cloned()
    })
    .collect()
}

#[test]
fn renaming_a_workbook_name_rewrites_the_references_that_resolve_to_it() {
    let mut draft = workbook();
    let before = values(&draft);
    let receipt = draft
        .apply_changes(EditBatch::new([WorkbookChange::rename_defined_name(
            DefinedNameScope::Workbook,
            "rate",
            "Tax",
        )]))
        .expect("rename Rate");
    assert!(receipt.topology_changed());
    // `S2` has its own `Rate`, which `'S2'!Rate` and `Rate` on `S2` keep reading.
    for (sheet_id, cell, expected) in [
        (1, "B1", "Tax*2"),
        (1, "B2", "'S2'!Rate"),
        (1, "B3", "S3!Tax"),
        (1, "B4", "INDIRECT(\"Rate\")"),
        (2, "B1", "Rate"),
        (2, "B2", "S1!Tax"),
        (3, "D2", "Tax+1"),
    ] {
        assert_eq!(
            formula(&draft, sheet_id, cell),
            expected,
            "S{sheet_id}!{cell}"
        );
    }
    assert_eq!(
        names(&draft),
        [
            (
                "Tax".to_owned(),
                DefinedNameScope::Workbook,
                "'S1'!$A$1".to_owned()
            ),
            (
                "Rate".to_owned(),
                DefinedNameScope::Sheet(id(2)),
                "'S2'!$A$1".to_owned()
            ),
            (
                "Twice".to_owned(),
                DefinedNameScope::Workbook,
                "Tax*2".to_owned()
            ),
            (
                "Other".to_owned(),
                DefinedNameScope::Sheet(id(3)),
                "'S3'!$A$1".to_owned()
            ),
        ]
    );
    let calc = draft.workbook().table("Calc").expect("Calc");
    assert_eq!(
        calc.columns()[0]
            .calculated_column_formula()
            .expect("calculated")
            .text()
            .as_str(),
        "Tax+1"
    );
    assert_eq!(values(&draft), before);
}

#[test]
fn renaming_a_sheet_name_rewrites_its_sheet_and_qualified_uses() {
    let mut draft = workbook();
    let before = values(&draft);
    draft
        .apply_changes(EditBatch::new([WorkbookChange::rename_defined_name(
            DefinedNameScope::Sheet(id(2)),
            "Rate",
            "Local",
        )]))
        .expect("rename S2's Rate");
    for (sheet_id, cell, expected) in [
        (1, "B1", "Rate*2"),
        (1, "B2", "'S2'!Local"),
        (1, "B3", "S3!Rate"),
        (2, "B1", "Local"),
        (2, "B2", "S1!Rate"),
    ] {
        assert_eq!(
            formula(&draft, sheet_id, cell),
            expected,
            "S{sheet_id}!{cell}"
        );
    }
    assert_eq!(values(&draft), before);
}

#[test]
fn a_rename_that_collides_or_lets_another_scope_take_over_fails_atomically() {
    let mut draft = workbook();
    let revision = draft.semantic_revision();
    let rename = |scope, from: &str, to: &str| {
        EditBatch::new([WorkbookChange::rename_defined_name(scope, from, to)])
    };
    assert_eq!(
        draft.apply_changes(rename(DefinedNameScope::Workbook, "Missing", "X")),
        Err(ValidationError::UnknownDefinedName {
            name: "Missing".to_owned()
        })
    );
    assert_eq!(
        draft.apply_changes(rename(DefinedNameScope::Workbook, "Twice", "RATE")),
        Err(ValidationError::DuplicateDefinedName {
            name: "RATE".to_owned()
        })
    );
    // `S3` has its own `Other`, which uses of a workbook `Other` on `S3` would mean.
    assert_eq!(
        draft.apply_changes(rename(DefinedNameScope::Workbook, "Twice", "Other")),
        Err(ValidationError::DefinedNameRenameShadowed {
            name: "Other".to_owned()
        })
    );
    // A workbook `Twice` exists, which `Twice` on `S2` reads today.
    assert_eq!(
        draft.apply_changes(rename(DefinedNameScope::Sheet(id(2)), "Rate", "Twice")),
        Err(ValidationError::DefinedNameRenameShadowed {
            name: "Twice".to_owned()
        })
    );
    assert_eq!(draft.semantic_revision(), revision);

    // A rename to the same spelling is a no-op; one that only changes case is a rename.
    let receipt = draft
        .apply_changes(rename(DefinedNameScope::Workbook, "Twice", "Twice"))
        .expect("no-op");
    assert_eq!(receipt.result_revision(), revision);
    draft
        .apply_changes(rename(DefinedNameScope::Workbook, "Twice", "TWICE"))
        .expect("case-only rename");
    assert_eq!(formula(&draft, 1, "B5"), "TWICE");
}

#[test]
fn set_and_rename_refuse_names_a_formula_would_read_as_something_else() {
    let invalid = |text: &str| ValidationError::DefinedNameSyntaxInvalid {
        name: text.to_owned(),
    };
    let rename = |name: &str, new_name: &str| {
        EditBatch::new([WorkbookChange::rename_defined_name(
            DefinedNameScope::Workbook,
            name,
            new_name,
        )])
    };
    let set =
        |text: &str| EditBatch::new([WorkbookChange::set_defined_name(name(text, None, "1"))]);
    let mut draft = workbook();
    let revision = draft.semantic_revision();
    // Names Mac Excel 16.115.2 refuses.
    for text in [
        "B2",
        "b2",
        "abc1",
        "XFD1048576",
        "R1C1",
        "r2c3",
        "RC",
        "R1",
        "RC1",
        "R1C",
        "R",
        "c",
        "TRUE",
        "false",
        "my name",
        "a\u{a0}b",
        "a-b",
        "a+b",
        "a!b",
        "a@b",
        "a$b",
        "a#b",
        "a%b",
        "a&b",
        "a,b",
        "a;b",
        "a:b",
        "a~b",
        "a'b",
        "a(b",
        "a[b",
        "a{b",
        "a^b",
        "a=b",
        "a<b",
        "a/b",
        "a*b",
        "a|b",
        "a\"b",
        "1abc",
        ".x",
        "?x",
    ] {
        assert_eq!(
            draft.apply_changes(set(text)),
            Err(invalid(text)),
            "set {text}"
        );
        assert_eq!(
            draft.apply_changes(rename("Twice", text)),
            Err(invalid(text)),
            "rename to {text}"
        );
    }
    assert_eq!(draft.semantic_revision(), revision);
    assert_eq!(formula(&draft, 1, "B5"), "Twice");

    // Names Mac Excel 16.115.2 accepts, and a built-in name.
    for text in [
        "Rate2",
        "_x",
        "\\back",
        "\\",
        "_",
        "a.b",
        "x.",
        "a?b",
        "x?",
        "a\\b",
        "Ab_1.2?\\c",
        "Été",
        "가나",
        "a€b",
        "a·b",
        "a½b",
        "a²b",
        "a٣b",
        "ⅷ",
        "ºx",
        "XFE1",
        "x1y",
        "A1B",
        "R99999999",
        "C99999999",
        "R1048577C1",
        "SUM",
        "LOG",
        "_xlnm.Print_Area",
    ] {
        draft
            .apply_changes(set(text))
            .unwrap_or_else(|error| panic!("set {text}: {error:?}"));
    }
    // Excel accepts an ideographic space, which the formula parser reads as a space.
    assert_eq!(
        draft.apply_changes(set("a\u{3000}b")),
        Err(invalid("a\u{3000}b"))
    );
    draft
        .apply_changes(rename("Twice", "Doubled"))
        .expect("a valid rename");
    assert_eq!(formula(&draft, 1, "B5"), "Doubled");
}

#[test]
fn formulas_read_names_holding_every_character_the_edit_check_accepts() {
    // Mac Excel 16.115.2 takes `?`, `\`, and non-ASCII symbols after a name's first character.
    for text in [
        "a?b",
        "x?",
        "a\\b",
        "Ab_1.2?\\c",
        "a€b",
        "a·b",
        "a½b",
        "a²b",
        "ºx",
    ] {
        let mut draft = workbook();
        let before = values(&draft);
        draft
            .apply_changes(EditBatch::new([WorkbookChange::rename_defined_name(
                DefinedNameScope::Workbook,
                "Twice",
                text,
            )]))
            .unwrap_or_else(|error| panic!("rename to {text}: {error:?}"));
        assert_eq!(formula(&draft, 1, "B5"), text);
        assert_eq!(values(&draft), before, "{text}");
    }
}

#[test]
fn a_name_read_from_a_file_can_be_set_again_under_its_spelling() {
    let mut draft = workbook();
    let snapshot = draft.workbook().clone();
    let mut defined_names = snapshot.defined_names().to_vec();
    defined_names.push(name("my name", None, "1"));
    let workbook = WorkbookSnapshot::new_with_input(WorkbookSnapshotInput {
        sheets: snapshot.sheets().to_vec(),
        non_worksheet_tabs: crate::workbook::NonWorksheetTabs::default(),
        defined_names,
        diagnostics: Vec::new(),
        date_system: DateSystem::Excel1900,
        calculation_hints: CalculationHints::default(),
        source: WorkbookSource::default(),
        provenance: Provenance::new(crate::ProviderIdentity::writer(), None),
    })
    .expect("workbook");
    draft = WorkbookDraft::from_snapshot_for_test(workbook);
    draft
        .apply_changes(EditBatch::new([WorkbookChange::set_defined_name(name(
            "MY NAME", None, "2",
        ))]))
        .expect("the name exists already");
    assert!(names(&draft).contains(&(
        "MY NAME".to_owned(),
        DefinedNameScope::Workbook,
        "2".to_owned()
    )));
}
