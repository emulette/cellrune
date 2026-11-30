use cellrune::{
    CalculationOptions, CellAddress, Comment, EditBatch, OpenOptions, RecalculationWriteOptions,
    Row, SheetId, ValidationError, WorkbookChange, WorkbookDraft, WriteOptions, calculate_workbook,
    open_xlsx_document_bytes, write_xlsx_draft_bytes, write_xlsx_draft_edits_bytes,
};

use super::recalculation_write_support as support;
use crate::support::generated_xlsx::{
    generated_format_workbook, generated_threaded_comment_workbook,
};
use crate::support::grid_edit_xlsx::generated_grid_edit_fixture;

const SHEET_PART: &str = "xl/worksheets/sheet1.xml";

fn address(a1: &str) -> CellAddress {
    CellAddress::from_a1(a1).expect("address")
}

fn note(a1: &str, author: Option<&str>, text: &str) -> Comment {
    let note = Comment::note(address(a1), text).expect("note");
    match author {
        Some(author) => note.with_author(author).expect("author"),
        None => note,
    }
}

fn open(source: &[u8]) -> (WorkbookDraft, SheetId) {
    let document = open_xlsx_document_bytes(source, OpenOptions::default()).expect("open");
    let draft = WorkbookDraft::from_document(&document);
    let sheet = draft.workbook().sheets()[0].id();
    (draft, sheet)
}

fn comments(draft: &WorkbookDraft, sheet: SheetId) -> Vec<Comment> {
    draft
        .workbook()
        .sheet_by_id(sheet)
        .expect("sheet")
        .comments()
        .to_vec()
}

fn apply(draft: &mut WorkbookDraft, changes: Vec<WorkbookChange>) -> cellrune::EditReceipt {
    draft.apply_changes(EditBatch::new(changes)).expect("edit")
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
fn a_sheet_without_notes_gains_a_comments_part_a_drawing_and_a_legacy_drawing() {
    let (mut draft, sheet) = open(&generated_format_workbook());
    let (semantic, presentation) = (draft.semantic_revision(), draft.presentation_revision());
    apply(
        &mut draft,
        vec![
            WorkbookChange::set_comment(sheet, note("A1", Some("Ana Kim"), "Check\nthis & that")),
            WorkbookChange::set_comment(sheet, note("C2", None, " spaced ")),
        ],
    );
    assert_eq!(draft.semantic_revision(), semantic);
    assert!(draft.presentation_revision() > presentation);
    let expected = comments(&draft, sheet);
    let [minimal, full] = written(&draft);
    let worksheet = support::part_text(&minimal, SHEET_PART);
    assert!(worksheet.contains("<legacyDrawing "), "{worksheet}");
    let content_types = support::part_text(&minimal, "[Content_Types].xml");
    assert!(
        content_types.contains(r#"<Default Extension="vml" ContentType="application/vnd.openxmlformats-officedocument.vmlDrawing"/>"#),
        "{content_types}"
    );
    for saved in [minimal, full] {
        let (reopened, sheet) = open(&saved);
        assert_eq!(comments(&reopened, sheet), expected);
    }
}

#[test]
fn notes_join_the_drawing_and_comments_part_beside_a_threaded_comment() {
    let source = generated_grid_edit_fixture();
    let (mut draft, sheet) = open(&source);
    let thread = comments(&draft, sheet);
    apply(
        &mut draft,
        vec![WorkbookChange::set_comment(
            sheet,
            note("A2", Some("Bo"), "new"),
        )],
    );
    let expected = comments(&draft, sheet);
    assert_eq!(expected.len(), thread.len() + 1);
    let [minimal, full] = written(&draft);
    let drawing = support::part_text(&minimal, "xl/drawings/vmlDrawing1.vml");
    assert!(
        drawing.contains("<x:Row>3</x:Row><x:Column>1</x:Column>"),
        "{drawing}"
    );
    assert!(
        drawing.contains("<x:Row>1</x:Row><x:Column>0</x:Column>"),
        "{drawing}"
    );
    assert!(drawing.contains(r#"id="_x0000_s1026""#), "{drawing}");
    assert_eq!(
        support::part_text(&minimal, "xl/threadedComments/threadedComment1.xml"),
        support::part_text(&source, "xl/threadedComments/threadedComment1.xml")
    );
    for saved in [minimal, full] {
        let (reopened, sheet) = open(&saved);
        assert_eq!(comments(&reopened, sheet), expected);
    }

    for change in [
        WorkbookChange::set_comment(sheet, note("B4", None, "over the thread")),
        WorkbookChange::clear_comment(sheet, address("B4")),
    ] {
        let error = draft
            .clone()
            .apply_changes(EditBatch::new([change]))
            .expect_err("threaded cell");
        assert!(
            matches!(error, ValidationError::CommentThreaded { .. }),
            "{error:?}"
        );
    }
}

#[test]
fn notes_are_changed_and_cleared_and_their_undo_leaves_the_parts_as_they_were() {
    let source = generated_threaded_comment_workbook();
    let (mut draft, sheet) = open(&source);
    let receipt = apply(
        &mut draft,
        vec![
            WorkbookChange::set_comment(sheet, note("C3", Some("Bo Lee"), "Changed")),
            WorkbookChange::set_comment(sheet, note("D4", None, "Added")),
        ],
    );
    let expected = comments(&draft, sheet);
    for saved in written(&draft) {
        let (reopened, sheet) = open(&saved);
        assert_eq!(comments(&reopened, sheet), expected);
    }

    let inverse = receipt.inverse().expect("inverse").clone();
    assert!(
        inverse.unrestored().is_empty(),
        "{:?}",
        inverse.unrestored()
    );
    apply(&mut draft, inverse.changes().to_vec());
    let [minimal, _] = written(&draft);
    for part in [
        SHEET_PART,
        "xl/comments1.xml",
        "xl/worksheets/_rels/sheet1.xml.rels",
    ] {
        assert_eq!(
            support::part_text(&minimal, part),
            support::part_text(&source, part),
            "{part}"
        );
    }

    let (mut draft, sheet) = open(&source);
    apply(
        &mut draft,
        vec![WorkbookChange::clear_comment(sheet, address("C3"))],
    );
    let expected = comments(&draft, sheet);
    assert!(
        expected
            .iter()
            .all(|comment| comment.address() != address("C3"))
    );
    for saved in written(&draft) {
        let (reopened, sheet) = open(&saved);
        assert_eq!(comments(&reopened, sheet), expected);
    }
}

#[test]
fn notes_move_with_row_edits_and_new_workbooks_write_them() {
    let (mut draft, sheet) = open(&generated_format_workbook());
    apply(
        &mut draft,
        vec![
            WorkbookChange::set_comment(sheet, note("B2", Some("Ana"), "moved")),
            WorkbookChange::insert_rows(sheet, Row::new(1).expect("row"), 2).expect("insertion"),
        ],
    );
    let expected = comments(&draft, sheet);
    assert_eq!(expected[0].address(), address("B4"));
    for saved in written(&draft) {
        let (reopened, sheet) = open(&saved);
        assert_eq!(comments(&reopened, sheet), expected);
    }

    let mut draft = WorkbookDraft::new();
    let sheet = draft.workbook().sheets()[0].id();
    apply(
        &mut draft,
        vec![
            WorkbookChange::set_comment(sheet, note("A1", Some("Ana"), "first")),
            WorkbookChange::set_comment(sheet, note("C5", None, "second")),
        ],
    );
    let expected = comments(&draft, sheet);
    let calculation = calculate_workbook(draft.workbook(), CalculationOptions::default());
    let saved = write_xlsx_draft_bytes(&draft, &calculation, RecalculationWriteOptions::default())
        .expect("canonical write")
        .into_bytes();
    let (reopened, sheet) = open(&saved);
    assert_eq!(comments(&reopened, sheet), expected);
}

#[test]
fn note_text_and_authors_must_be_writable() {
    assert!(matches!(
        Comment::note(address("A1"), "bell \u{7}"),
        Err(ValidationError::CommentTextInvalid { attribute: "text" })
    ));
    assert!(matches!(
        Comment::note(address("A1"), "ok").and_then(|note| note.with_author("")),
        Err(ValidationError::CommentTextInvalid {
            attribute: "author"
        })
    ));
}
