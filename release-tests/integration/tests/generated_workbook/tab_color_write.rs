use cellrune::{
    CalculationOptions, Color, EditBatch, OpenOptions, RecalculationWriteOptions, SheetId,
    WorkbookChange, WorkbookDraft, WriteOptions, calculate_workbook, open_xlsx_document_bytes,
    write_xlsx_draft_bytes, write_xlsx_draft_edits_bytes,
};

use super::recalculation_write_support as support;
use crate::support::generated_xlsx::generated_format_workbook;

const SHEET_PART: &str = "xl/worksheets/sheet1.xml";

fn open(source: &[u8]) -> (WorkbookDraft, SheetId) {
    let document = open_xlsx_document_bytes(source, OpenOptions::default()).expect("open");
    let draft = WorkbookDraft::from_document(&document);
    let sheet = draft.workbook().sheets()[0].id();
    (draft, sheet)
}

/// The format workbook with a theme tab color, as Excel 16.115.2 saves one.
fn tinted_source() -> Vec<u8> {
    support::replace_part_text(
        &generated_format_workbook(),
        SHEET_PART,
        "<dimension ref=\"A1:C2\"/>",
        "<sheetPr><tabColor theme=\"8\" tint=\"0.39997558519241921\"/></sheetPr><dimension ref=\"A1:C2\"/>",
    )
}

fn tinted() -> Color {
    Color::theme(8)
        .with_tint(0.399_975_585_192_419_2)
        .expect("tint")
}

fn set(draft: &mut WorkbookDraft, sheet: SheetId, color: Option<Color>) -> cellrune::EditReceipt {
    draft
        .apply_changes(EditBatch::new([WorkbookChange::set_tab_color(
            sheet, color,
        )]))
        .expect("tab color")
}

#[test]
fn reads_a_tab_color_and_writes_set_and_cleared_colors_in_place() {
    let source = tinted_source();
    let (draft, sheet) = open(&source);
    assert_eq!(draft.presentation().tab_color(sheet), Some(tinted()));

    let red = Color::argb(0xFFFF_0000);
    for (color, expected) in [
        (
            Some(red),
            Some(r#"<sheetPr><tabColor rgb="FFFF0000"/></sheetPr>"#),
        ),
        (None, None),
    ] {
        let (mut draft, sheet) = open(&source);
        let semantic = draft.semantic_revision();
        set(&mut draft, sheet, color);
        assert_eq!(draft.semantic_revision(), semantic, "a presentation change");
        let saved = write_xlsx_draft_edits_bytes(&draft, WriteOptions::default())
            .expect("minimal write")
            .into_bytes();
        let worksheet = support::part_text(&saved, SHEET_PART);
        match expected {
            Some(expected) => assert!(worksheet.contains(expected), "{worksheet}"),
            None => assert!(!worksheet.contains("tabColor"), "{worksheet}"),
        }
        assert_eq!(
            support::part_text(&saved, "xl/styles.xml"),
            support::part_text(&source, "xl/styles.xml")
        );
        let (reopened, sheet) = open(&saved);
        assert_eq!(reopened.presentation().tab_color(sheet), color);
    }
}

#[test]
fn undoing_a_tab_color_leaves_the_worksheet_as_it_was() {
    let source = tinted_source();
    for color in [Some(Color::argb(0xFF00_00FF)), None] {
        let (mut draft, sheet) = open(&source);
        let receipt = set(&mut draft, sheet, color);
        let inverse = receipt.inverse().expect("inverse").clone();
        assert!(inverse.unrestored().is_empty());
        draft
            .apply_changes(EditBatch::new(inverse.changes().to_vec()))
            .expect("undo");
        let saved = write_xlsx_draft_edits_bytes(&draft, WriteOptions::default())
            .expect("minimal write")
            .into_bytes();
        assert_eq!(
            support::part_text(&saved, SHEET_PART),
            support::part_text(&source, SHEET_PART)
        );
    }
}

#[test]
fn full_and_canonical_writes_keep_the_tab_color() {
    let (mut draft, sheet) = open(&generated_format_workbook());
    set(&mut draft, sheet, Some(tinted()));
    let calculation = calculate_workbook(draft.workbook(), CalculationOptions::default());
    let saved = write_xlsx_draft_bytes(&draft, &calculation, RecalculationWriteOptions::default())
        .expect("full write")
        .into_bytes();
    assert_eq!(
        open(&saved).0.presentation().tab_color(sheet),
        Some(tinted())
    );

    let mut draft = WorkbookDraft::new();
    let sheet = draft.workbook().sheets()[0].id();
    set(&mut draft, sheet, Some(Color::indexed(10)));
    let calculation = calculate_workbook(draft.workbook(), CalculationOptions::default());
    let saved = write_xlsx_draft_bytes(&draft, &calculation, RecalculationWriteOptions::default())
        .expect("canonical write")
        .into_bytes();
    let worksheet = support::part_text(&saved, SHEET_PART);
    assert!(
        worksheet.contains(r#"<sheetPr><tabColor indexed="10"/></sheetPr><dimension"#)
            || worksheet.contains(r#"<sheetPr><tabColor indexed="10"/></sheetPr><sheetData"#),
        "{worksheet}"
    );
    let (reopened, sheet) = open(&saved);
    assert_eq!(
        reopened.presentation().tab_color(sheet),
        Some(Color::indexed(10))
    );
}

#[test]
fn a_copied_sheet_keeps_and_changes_its_own_tab_color() {
    let (mut draft, sheet) = open(&tinted_source());
    let receipt = draft
        .apply_changes(EditBatch::new([WorkbookChange::copy_sheet(sheet, 1)]))
        .expect("copy");
    let copy = receipt.created_sheet_ids()[0];
    assert_eq!(draft.presentation().tab_color(copy), Some(tinted()));
    set(&mut draft, copy, Some(Color::argb(0xFF00_FF00)));
    let saved = write_xlsx_draft_edits_bytes(&draft, WriteOptions::default())
        .expect("minimal write")
        .into_bytes();
    let (reopened, _) = open(&saved);
    let colors = reopened
        .workbook()
        .sheets()
        .iter()
        .map(|sheet| reopened.presentation().tab_color(sheet.id()))
        .collect::<Vec<_>>();
    assert_eq!(colors, [Some(tinted()), Some(Color::argb(0xFF00_FF00))]);
}
