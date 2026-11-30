use cellrune::{
    CalculationOptions, CellAddress, CellContent, CellRange, CellValue, EditBatch, FormulaText,
    OpenOptions, RecalculationWriteOptions, Row, SheetId, UnrestoredContentKind, ValidationError,
    WorkbookChange, WorkbookDraft, WriteOptions, calculate_workbook, open_xlsx_document_bytes,
    write_xlsx_draft_bytes, write_xlsx_draft_edits_bytes,
};

use super::recalculation_write_support as support;
use crate::support::generated_xlsx::generated_format_workbook;
use crate::support::grid_edit_xlsx::generated_grid_edit_fixture;

const SHEET_PART: &str = "xl/worksheets/sheet1.xml";

fn address(a1: &str) -> CellAddress {
    CellAddress::from_a1(a1).expect("address")
}

fn range(a1: &str) -> CellRange {
    let (start, end) = a1.split_once(':').expect("range");
    CellRange::new(address(start), address(end)).expect("range")
}

fn open(source: &[u8]) -> (WorkbookDraft, SheetId) {
    let document = open_xlsx_document_bytes(source, OpenOptions::default()).expect("open");
    let draft = WorkbookDraft::from_document(&document);
    let sheet = draft.workbook().sheets()[0].id();
    (draft, sheet)
}

fn merges(draft: &WorkbookDraft, sheet: SheetId) -> Vec<CellRange> {
    draft
        .workbook()
        .sheet_by_id(sheet)
        .expect("sheet")
        .merged_ranges()
        .to_vec()
}

fn content(draft: &WorkbookDraft, sheet: SheetId, a1: &str) -> Option<CellContent> {
    draft
        .workbook()
        .sheet_by_id(sheet)
        .and_then(|sheet| sheet.cell(address(a1)))
        .map(|cell| cell.content().clone())
}

fn apply(draft: &mut WorkbookDraft, changes: Vec<WorkbookChange>) -> cellrune::EditReceipt {
    draft.apply_changes(EditBatch::new(changes)).expect("edit")
}

fn minimal(draft: &WorkbookDraft) -> Vec<u8> {
    write_xlsx_draft_edits_bytes(draft, WriteOptions::default())
        .expect("minimal write")
        .into_bytes()
}

fn full(draft: &WorkbookDraft) -> Vec<u8> {
    let calculation = calculate_workbook(draft.workbook(), CalculationOptions::default());
    write_xlsx_draft_bytes(draft, &calculation, RecalculationWriteOptions::default())
        .expect("full write")
        .into_bytes()
}

#[test]
fn merges_and_unmerges_are_written_in_place() {
    let source = generated_grid_edit_fixture();
    let (mut draft, sheet) = open(&source);
    assert_eq!(merges(&draft, sheet), [range("G2:H3")]);
    let revision = draft.semantic_revision();
    apply(
        &mut draft,
        vec![
            WorkbookChange::merge_cells(sheet, range("J2:K3")),
            WorkbookChange::unmerge_cells(sheet, range("H3:H3")),
        ],
    );
    assert!(draft.semantic_revision() > revision);
    assert_eq!(merges(&draft, sheet), [range("J2:K3")]);
    let saved = minimal(&draft);
    let worksheet = support::part_text(&saved, SHEET_PART);
    assert!(
        worksheet.contains(r#"<mergeCells count="1"><mergeCell ref="J2:K3"/></mergeCells>"#),
        "{worksheet}"
    );
    assert_eq!(
        worksheet.replace(r#"<mergeCell ref="J2:K3"/>"#, r#"<mergeCell ref="G2:H3"/>"#),
        support::part_text(&source, SHEET_PART)
    );
    for saved in [saved, full(&draft)] {
        let (reopened, sheet) = open(&saved);
        assert_eq!(merges(&reopened, sheet), [range("J2:K3")]);
    }
}

#[test]
fn a_merge_keeps_only_the_top_left_value() {
    let (mut draft, sheet) = open(&generated_format_workbook());
    let top_left = content(&draft, sheet, "A1");
    assert!(top_left.is_some());
    assert!(content(&draft, sheet, "C2").is_some());
    let receipt = apply(
        &mut draft,
        vec![WorkbookChange::merge_cells(sheet, range("A1:C2"))],
    );
    assert_eq!(content(&draft, sheet, "C2"), None);
    assert_eq!(content(&draft, sheet, "A1"), top_left);
    for saved in [minimal(&draft), full(&draft)] {
        let (reopened, sheet) = open(&saved);
        assert_eq!(merges(&reopened, sheet), [range("A1:C2")]);
        assert_eq!(content(&reopened, sheet, "C2"), None);
        assert_eq!(content(&reopened, sheet, "A1"), top_left);
    }

    let inverse = receipt.inverse().expect("inverse").clone();
    // The value of C2 comes back; its gradient fill no change expresses.
    assert_eq!(
        inverse
            .unrestored()
            .iter()
            .map(|content| content.kind())
            .collect::<Vec<_>>(),
        [UnrestoredContentKind::CellFormats]
    );
    apply(&mut draft, inverse.changes().to_vec());
    let (original, _) = open(&generated_format_workbook());
    assert!(merges(&draft, sheet).is_empty());
    assert_eq!(
        content(&draft, sheet, "C2"),
        content(&original, sheet, "C2")
    );
}

#[test]
fn undoing_merges_and_unmerges_leaves_the_worksheet_as_it_was() {
    let source = generated_grid_edit_fixture();
    let (mut draft, sheet) = open(&source);
    let receipt = apply(
        &mut draft,
        vec![
            WorkbookChange::unmerge_cells(sheet, range("A1:Z9")),
            WorkbookChange::merge_cells(sheet, range("G3:I4")),
        ],
    );
    let inverse = receipt.inverse().expect("inverse").clone();
    assert!(inverse.unrestored().is_empty());
    apply(&mut draft, inverse.changes().to_vec());
    assert_eq!(
        support::part_text(&minimal(&draft), SHEET_PART),
        support::part_text(&source, SHEET_PART)
    );
}

#[test]
fn undoing_a_deletion_merges_the_deleted_range_again() {
    let (mut draft, sheet) = open(&generated_grid_edit_fixture());
    let receipt = apply(
        &mut draft,
        vec![
            WorkbookChange::delete_rows(
                sheet,
                Row::new(2).expect("row"),
                Row::new(3).expect("row"),
            )
            .expect("deletion"),
        ],
    );
    assert!(merges(&draft, sheet).is_empty());
    let inverse = receipt.inverse().expect("inverse").clone();
    assert!(
        inverse
            .unrestored()
            .iter()
            .all(|content| content.kind() != UnrestoredContentKind::MergedRanges),
        "{:?}",
        inverse.unrestored()
    );
    apply(&mut draft, inverse.changes().to_vec());
    assert_eq!(merges(&draft, sheet), [range("G2:H3")]);
}

#[test]
fn merges_made_between_row_edits_save_where_the_model_has_them() {
    let (mut draft, sheet) = open(&generated_grid_edit_fixture());
    let row = |number| Row::new(number).expect("row");
    apply(
        &mut draft,
        vec![
            WorkbookChange::merge_cells(sheet, range("J2:K3")),
            WorkbookChange::insert_rows(sheet, row(1), 2).expect("insertion"),
            WorkbookChange::merge_cells(sheet, range("G9:H9")),
            WorkbookChange::unmerge_cells(sheet, range("J4:J4")),
            WorkbookChange::delete_rows(sheet, row(1), row(1)).expect("deletion"),
        ],
    );
    let expected = [range("G3:H4"), range("G8:H8")];
    assert_eq!(merges(&draft, sheet), expected);
    for saved in [minimal(&draft), full(&draft)] {
        let (reopened, sheet) = open(&saved);
        assert_eq!(merges(&reopened, sheet), expected);
    }
}

#[test]
fn a_new_workbook_writes_its_merges_through_the_canonical_writer() {
    let mut draft = WorkbookDraft::new();
    let sheet = draft.workbook().sheets()[0].id();
    apply(
        &mut draft,
        vec![
            WorkbookChange::set_cell_value(sheet, address("A1"), CellValue::Text("t".into())),
            WorkbookChange::set_cell_value(sheet, address("B1"), CellValue::Text("u".into())),
            WorkbookChange::merge_cells(sheet, range("A1:B2")),
            WorkbookChange::merge_cells(sheet, range("D4:D4")),
        ],
    );
    assert_eq!(merges(&draft, sheet), [range("A1:B2")]);
    let (reopened, sheet) = open(&full(&draft));
    assert_eq!(merges(&reopened, sheet), [range("A1:B2")]);
    assert_eq!(content(&reopened, sheet, "B1"), None);
}

#[test]
fn merges_over_merges_tables_and_array_formulas_are_refused() {
    let (draft, sheet) = open(&generated_grid_edit_fixture());
    for blocked in ["H3:I4", "B5:C6"] {
        let error = draft
            .clone()
            .apply_changes(EditBatch::new([WorkbookChange::merge_cells(
                sheet,
                range(blocked),
            )]))
            .expect_err(blocked);
        assert!(
            matches!(error, ValidationError::MergedRangeOverlap { .. }),
            "{blocked}: {error:?}"
        );
    }

    let mut draft = WorkbookDraft::new();
    let sheet = draft.workbook().sheets()[0].id();
    apply(
        &mut draft,
        vec![
            WorkbookChange::set_cell_dynamic_formula(
                sheet,
                address("A1"),
                FormulaText::from_user_input("=SEQUENCE(3)").expect("formula"),
                Some(range("A1:A3")),
            )
            .expect("dynamic formula change"),
        ],
    );
    let error = draft
        .apply_changes(EditBatch::new([WorkbookChange::merge_cells(
            sheet,
            range("A3:B4"),
        )]))
        .expect_err("spill range");
    assert!(matches!(error, ValidationError::MergedRangeOverlap { .. }));
}
