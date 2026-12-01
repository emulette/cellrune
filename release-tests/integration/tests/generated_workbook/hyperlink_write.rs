use cellrune::{
    CalculationOptions, CellAddress, CellRange, EditBatch, Hyperlink, OpenOptions,
    RecalculationWriteOptions, SheetId, ValidationError, WorkbookChange, WorkbookDraft,
    WriteOptions, calculate_workbook, open_xlsx_document_bytes, write_xlsx_draft_bytes,
    write_xlsx_draft_edits_bytes,
};

use super::recalculation_write_support as support;
use crate::support::generated_xlsx::generated_format_workbook;
use crate::support::grid_edit_xlsx::generated_grid_edit_fixture;

const SHEET_PART: &str = "xl/worksheets/sheet1.xml";
const SHEET_RELATIONSHIPS: &str = "xl/worksheets/_rels/sheet1.xml.rels";

fn range(a1: &str) -> CellRange {
    let (start, end) = a1.split_once(':').unwrap_or((a1, a1));
    CellRange::new(
        CellAddress::from_a1(start).expect("start"),
        CellAddress::from_a1(end).expect("end"),
    )
    .expect("range")
}

fn open(source: &[u8]) -> (WorkbookDraft, SheetId) {
    let document = open_xlsx_document_bytes(source, OpenOptions::default()).expect("open");
    let draft = WorkbookDraft::from_document(&document);
    let sheet = draft.workbook().sheets()[0].id();
    (draft, sheet)
}

fn site() -> Hyperlink {
    Hyperlink::external(range("J1"), "https://example.com/?a=1&b=2")
        .and_then(|link| link.with_display("Site"))
        .and_then(|link| link.with_tooltip("Open the site"))
        .expect("external hyperlink")
}

fn report() -> Hyperlink {
    Hyperlink::internal(range("J2:K3"), "Report!A1").expect("internal hyperlink")
}

/// The sheet's hyperlinks, sorted by their cells.
fn hyperlinks(draft: &WorkbookDraft, sheet: SheetId) -> Vec<Hyperlink> {
    let mut hyperlinks = draft
        .workbook()
        .sheet_by_id(sheet)
        .expect("sheet")
        .hyperlinks()
        .to_vec();
    hyperlinks.sort_by_key(|hyperlink| (hyperlink.range().start(), hyperlink.range().end()));
    hyperlinks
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

fn edits(sheet: SheetId) -> Vec<WorkbookChange> {
    vec![
        WorkbookChange::set_hyperlink(sheet, site()),
        WorkbookChange::set_hyperlink(sheet, report()),
        WorkbookChange::clear_hyperlinks(sheet, range("F4:G6")),
    ]
}

#[test]
fn hyperlinks_are_set_and_cleared_in_place() {
    let source = generated_grid_edit_fixture();
    let (mut draft, sheet) = open(&source);
    let (semantic, presentation) = (draft.semantic_revision(), draft.presentation_revision());
    apply(&mut draft, edits(sheet));
    assert_eq!(draft.semantic_revision(), semantic);
    assert!(draft.presentation_revision() > presentation);
    let expected = hyperlinks(&draft, sheet);
    assert_eq!(expected, [site(), report()]);

    let [minimal, full] = written(&draft);
    let worksheet = support::part_text(&minimal, SHEET_PART);
    assert!(!worksheet.contains(r#"ref="G5""#), "{worksheet}");
    assert!(
        worksheet.contains(r#"<hyperlink ref="J2:K3" location="Report!A1"/>"#),
        "{worksheet}"
    );
    let relationships = support::part_text(&minimal, SHEET_RELATIONSHIPS);
    assert!(
        relationships
            .contains(r#"Target="https://example.com/?a=1&amp;b=2" TargetMode="External""#),
        "{relationships}"
    );
    for saved in [minimal, full] {
        let (reopened, sheet) = open(&saved);
        assert_eq!(hyperlinks(&reopened, sheet), expected);
    }
}

#[test]
fn undoing_hyperlink_edits_leaves_the_worksheet_and_its_relationships_as_they_were() {
    let source = generated_grid_edit_fixture();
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
    for part in [SHEET_PART, SHEET_RELATIONSHIPS] {
        assert_eq!(
            support::part_text(&minimal, part),
            support::part_text(&source, part),
            "{part}"
        );
    }
}

#[test]
fn a_sheet_without_relationships_gains_a_relationship_part_for_its_first_link() {
    let (mut draft, sheet) = open(&generated_format_workbook());
    apply(
        &mut draft,
        vec![WorkbookChange::set_hyperlink(sheet, site())],
    );
    for saved in written(&draft) {
        let (reopened, sheet) = open(&saved);
        assert_eq!(hyperlinks(&reopened, sheet), [site()]);
    }
}

#[test]
fn hyperlinks_move_with_row_edits_and_new_workbooks_write_them() {
    let (mut draft, sheet) = open(&generated_grid_edit_fixture());
    let mut changes = edits(sheet);
    changes.push(
        WorkbookChange::insert_rows(sheet, cellrune::Row::new(1).expect("row"), 2)
            .expect("insertion"),
    );
    apply(&mut draft, changes);
    let expected = hyperlinks(&draft, sheet);
    assert_eq!(expected[0].range(), range("J3"));
    for saved in written(&draft) {
        let (reopened, sheet) = open(&saved);
        assert_eq!(hyperlinks(&reopened, sheet), expected);
    }

    let mut draft = WorkbookDraft::new();
    let sheet = draft.workbook().sheets()[0].id();
    apply(
        &mut draft,
        vec![
            WorkbookChange::set_hyperlink(sheet, site()),
            WorkbookChange::set_hyperlink(sheet, report()),
        ],
    );
    let calculation = calculate_workbook(draft.workbook(), CalculationOptions::default());
    let canonical =
        write_xlsx_draft_bytes(&draft, &calculation, RecalculationWriteOptions::default())
            .expect("canonical write")
            .into_bytes();
    let (reopened, sheet) = open(&canonical);
    assert_eq!(hyperlinks(&reopened, sheet), [site(), report()]);
}

#[test]
fn a_hyperlink_replaces_those_it_overlaps_and_refuses_empty_text() {
    let (mut draft, sheet) = open(&generated_grid_edit_fixture());
    let wide = Hyperlink::internal(range("F5:H5"), "Report!B1").expect("hyperlink");
    apply(
        &mut draft,
        vec![WorkbookChange::set_hyperlink(sheet, wide.clone())],
    );
    assert_eq!(hyperlinks(&draft, sheet), [wide]);
    for invalid in [
        Hyperlink::external(range("A1"), ""),
        Hyperlink::internal(range("A1"), "Sheet1!A1\u{1}"),
        Hyperlink::internal(range("A1"), "A2").and_then(|link| link.with_tooltip("")),
    ] {
        assert!(matches!(
            invalid,
            Err(ValidationError::HyperlinkTextInvalid { .. })
        ));
    }
}

#[test]
fn hyperlink_texts_longer_than_excel_keeps_are_refused() {
    // Excel counts UTF-16 code units: each emoji is two.
    let url = |units: usize| {
        format!(
            "https://example.com/{}",
            "\u{1F600}".repeat((units - 20) / 2)
        )
    };
    let text = |units: usize| "x".repeat(units);
    let link = |target: &str| Hyperlink::external(range("A1"), target);
    let internal = |location: String| Hyperlink::internal(range("A1"), location);
    for (attribute, limit, at_limit, over) in [
        ("target", 8_192, link(&url(8_192)), link(&url(8_194))),
        (
            "location",
            2_084,
            internal(text(2_084)),
            internal(text(2_085)),
        ),
        (
            "location",
            2_084,
            link("https://example.com/").and_then(|link| link.with_location(text(2_084))),
            link("https://example.com/").and_then(|link| link.with_location(text(2_085))),
        ),
        (
            "display",
            2_084,
            link("https://example.com/").and_then(|link| link.with_display(text(2_084))),
            link("https://example.com/").and_then(|link| link.with_display(text(2_085))),
        ),
        (
            "tooltip",
            255,
            link("https://example.com/").and_then(|link| link.with_tooltip(text(255))),
            link("https://example.com/").and_then(|link| link.with_tooltip(text(256))),
        ),
    ] {
        assert!(at_limit.is_ok(), "{attribute}");
        assert_eq!(
            over,
            Err(ValidationError::HyperlinkTextTooLong { attribute, limit }),
            "{attribute}"
        );
    }
}

#[test]
fn a_sheet_holding_as_many_hyperlinks_as_excel_keeps_refuses_another() {
    let limit = 65_530;
    let links = (1..=limit)
        .map(|row| format!(r#"<hyperlink ref="B{row}" location="Styled!A{row}"/>"#))
        .collect::<String>();
    let source = support::replace_part_text(
        &generated_format_workbook(),
        SHEET_PART,
        "</sheetData>",
        &format!("</sheetData><hyperlinks>{links}</hyperlinks>"),
    );
    let (mut draft, sheet) = open(&source);
    let another = Hyperlink::internal(range("C1"), "Styled!A1").expect("hyperlink");
    let error = draft
        .apply_changes(EditBatch::new([WorkbookChange::set_hyperlink(
            sheet, another,
        )]))
        .expect_err("one hyperlink past the limit");
    assert_eq!(
        error,
        ValidationError::HyperlinkCountExceeded {
            sheet_id: sheet.get(),
            limit,
        }
    );
    // Replacing a hyperlink keeps the count.
    let replacement = Hyperlink::internal(range("B1"), "Styled!C3").expect("hyperlink");
    apply(
        &mut draft,
        vec![WorkbookChange::set_hyperlink(sheet, replacement)],
    );
}
