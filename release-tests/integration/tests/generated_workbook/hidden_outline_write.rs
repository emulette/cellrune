use cellrune::{
    CalculationOptions, Column, EditBatch, OpenOptions, Outline, RecalculationWriteOptions, Row,
    SheetId, WorkbookChange, WorkbookDraft, WriteOptions, calculate_workbook,
    open_xlsx_document_bytes, write_xlsx_draft_bytes, write_xlsx_draft_edits_bytes,
};

use super::recalculation_write_support as support;
use crate::support::generated_xlsx::generated_format_workbook;

const SHEET_PART: &str = "xl/worksheets/sheet1.xml";

fn row(number: u32) -> Row {
    Row::new(number).expect("row")
}

fn column(number: u32) -> Column {
    Column::new(number).expect("column")
}

fn outline(level: u8, collapsed: bool) -> Outline {
    Outline::new(level, collapsed).expect("outline")
}

fn open(source: &[u8]) -> (WorkbookDraft, SheetId) {
    let document = open_xlsx_document_bytes(source, OpenOptions::default()).expect("open");
    let draft = WorkbookDraft::from_document(&document);
    let sheet = draft.workbook().sheets()[0].id();
    (draft, sheet)
}

/// The format workbook with the `sheetFormatPr` Excel writes.
fn source() -> Vec<u8> {
    support::replace_part_text(
        &generated_format_workbook(),
        SHEET_PART,
        "<cols>",
        r#"<sheetFormatPr defaultRowHeight="15"/><cols>"#,
    )
}

fn apply(draft: &mut WorkbookDraft, changes: Vec<WorkbookChange>) -> cellrune::EditReceipt {
    draft.apply_changes(EditBatch::new(changes)).expect("edit")
}

fn edits(sheet: SheetId) -> Vec<WorkbookChange> {
    vec![
        WorkbookChange::set_rows_hidden(sheet, row(2), row(3), true),
        WorkbookChange::set_columns_hidden(sheet, column(2), column(2), true),
        WorkbookChange::set_row_outline(sheet, row(2), row(3), outline(1, false)),
        WorkbookChange::set_row_outline(sheet, row(4), row(4), outline(0, true)),
        WorkbookChange::set_column_outline(sheet, column(3), column(4), outline(2, false)),
    ]
}

/// The hidden rows and columns, outlines, and widths of columns A–E and rows 1–5.
type Lines = (Vec<Row>, Vec<(bool, Outline, Option<f64>)>, Vec<Outline>);

fn lines(draft: &WorkbookDraft, sheet: SheetId) -> Lines {
    let presentation = draft.presentation();
    (
        draft
            .workbook()
            .sheet_by_id(sheet)
            .expect("sheet")
            .hidden_rows()
            .to_vec(),
        (1..=5)
            .map(|number| {
                (
                    presentation.is_column_hidden(sheet, column(number)),
                    presentation.column_outline(sheet, column(number)),
                    presentation.column_width(sheet, column(number)),
                )
            })
            .collect(),
        (1..=5)
            .map(|number| presentation.row_outline(sheet, row(number)))
            .collect(),
    )
}

fn written(draft: &WorkbookDraft) -> [Vec<u8>; 2] {
    let calculation = calculate_workbook(draft.workbook(), CalculationOptions::default());
    [
        write_xlsx_draft_edits_bytes(draft, WriteOptions::default())
            .expect("minimal write")
            .into_bytes(),
        write_xlsx_draft_bytes(draft, &calculation, RecalculationWriteOptions::default())
            .expect("full write")
            .into_bytes(),
    ]
}

#[test]
fn hidden_lines_and_outlines_are_written_in_place() {
    let (mut draft, sheet) = open(&source());
    let (semantic, presentation) = (draft.semantic_revision(), draft.presentation_revision());
    apply(&mut draft, edits(sheet)[1..].to_vec());
    assert_eq!(draft.semantic_revision(), semantic, "presentation changes");
    assert!(draft.presentation_revision() > presentation);
    apply(&mut draft, edits(sheet)[..1].to_vec());
    assert!(
        draft.semantic_revision() > semantic,
        "SUBTOTAL reads hidden rows"
    );

    let expected = lines(&draft, sheet);
    assert_eq!(expected.0, [row(2), row(3)]);
    assert_eq!(
        expected.1[..4],
        [
            (false, Outline::default(), Some(20.0)),
            (true, Outline::default(), Some(20.0)),
            (false, outline(2, false), None),
            (false, outline(2, false), Some(9.5)),
        ]
    );
    let [minimal, full] = written(&draft);
    let worksheet = support::part_text(&minimal, SHEET_PART);
    for part in [
        r#"<sheetFormatPr defaultRowHeight="15" outlineLevelRow="1" outlineLevelCol="2"/>"#,
        r#"<row r="2" hidden="1" outlineLevel="1">"#,
        r#"<row r="3" hidden="1" outlineLevel="1"/>"#,
        r#"<row r="4" collapsed="1"/>"#,
        r#"<col min="2" max="2" width="20" customWidth="1" hidden="1"/>"#,
    ] {
        assert!(worksheet.contains(part), "{part}: {worksheet}");
    }
    for saved in [minimal, full] {
        let (reopened, sheet) = open(&saved);
        assert_eq!(lines(&reopened, sheet), expected);
    }
}

#[test]
fn undoing_hidden_lines_and_outlines_leaves_the_worksheet_as_it_was() {
    let source = source();
    let (mut draft, sheet) = open(&source);
    let receipt = apply(&mut draft, edits(sheet));
    let inverse = receipt.inverse().expect("inverse").clone();
    assert!(
        inverse.unrestored().is_empty(),
        "{:?}",
        inverse.unrestored()
    );
    apply(&mut draft, inverse.changes().to_vec());
    let [minimal, _] = written(&draft);
    assert_eq!(
        support::part_text(&minimal, SHEET_PART),
        support::part_text(&source, SHEET_PART)
    );
}

#[test]
fn hidden_lines_and_outlines_move_with_row_and_column_edits() {
    let (mut draft, sheet) = open(&source());
    let mut changes = edits(sheet);
    changes.extend([
        WorkbookChange::insert_rows(sheet, row(2), 2).expect("insertion"),
        WorkbookChange::insert_columns(sheet, column(4), 1).expect("insertion"),
        WorkbookChange::set_rows_hidden(sheet, row(5), row(5), false),
        WorkbookChange::delete_columns(sheet, column(1), column(1)).expect("deletion"),
    ]);
    apply(&mut draft, changes);
    let expected = lines(&draft, sheet);
    assert_eq!(expected.0, [row(4)]);
    // Column D, inserted after C, takes C's outline level.
    assert_eq!(expected.1[2].1, outline(2, false));
    for saved in written(&draft) {
        let (reopened, sheet) = open(&saved);
        assert_eq!(lines(&reopened, sheet), expected);
    }
}

#[test]
fn a_new_workbook_writes_hidden_lines_and_outlines_through_the_canonical_writer() {
    let mut draft = WorkbookDraft::new();
    let sheet = draft.workbook().sheets()[0].id();
    apply(&mut draft, edits(sheet));
    let expected = lines(&draft, sheet);
    let calculation = calculate_workbook(draft.workbook(), CalculationOptions::default());
    let saved = write_xlsx_draft_bytes(&draft, &calculation, RecalculationWriteOptions::default())
        .expect("canonical write")
        .into_bytes();
    let worksheet = support::part_text(&saved, SHEET_PART);
    assert!(
        worksheet.contains(
            r#"<sheetFormatPr defaultRowHeight="15" outlineLevelRow="1" outlineLevelCol="2"/>"#
        ),
        "{worksheet}"
    );
    let (reopened, sheet) = open(&saved);
    assert_eq!(lines(&reopened, sheet), expected);
}

#[test]
fn an_outline_level_past_seven_is_refused() {
    assert!(Outline::new(7, true).is_ok());
    assert!(Outline::new(8, false).is_err());
}
