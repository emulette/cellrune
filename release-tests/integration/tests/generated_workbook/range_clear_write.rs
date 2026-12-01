use cellrune::{
    CalculationOptions, CellAddress, CellContent, CellFormat, CellFormatEdit, CellRange, CellValue,
    ClearedContent, Color, EditBatch, FormulaText, NumberFormat, OpenOptions, PatternFill,
    RecalculationWriteOptions, SheetId, ValidationError, WorkbookChange, WorkbookDraft,
    WriteOptions, calculate_workbook, open_xlsx_document_bytes, write_xlsx_draft_bytes,
    write_xlsx_draft_edits_bytes,
};

use super::recalculation_write_support as support;
use crate::support::generated_xlsx::generated_format_workbook;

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

fn content(draft: &WorkbookDraft, sheet: SheetId, a1: &str) -> Option<CellContent> {
    draft
        .workbook()
        .sheet_by_id(sheet)
        .and_then(|sheet| sheet.cell(address(a1)))
        .map(|cell| cell.content().clone())
}

/// The ID of the number format of the cell at `a1`, 0 for General.
fn number_format(draft: &WorkbookDraft, sheet: SheetId, a1: &str) -> Option<u32> {
    draft
        .workbook()
        .sheet_by_id(sheet)
        .and_then(|sheet| sheet.cell(address(a1)))
        .map(|cell| cell.number_format().id())
}

fn format(draft: &WorkbookDraft, sheet: SheetId, a1: &str) -> CellFormat {
    draft.cell_format(sheet, address(a1)).expect(a1)
}

fn clear(draft: &mut WorkbookDraft, sheet: SheetId, cleared: &str, what: ClearedContent) {
    draft
        .apply_changes(EditBatch::new([WorkbookChange::clear_range(
            sheet,
            range(cleared),
            what,
        )]))
        .expect("clear");
}

/// Reopens the minimal write and the full write of `draft` and returns both.
fn written(draft: &WorkbookDraft) -> [WorkbookDraft; 2] {
    let calculation = calculate_workbook(draft.workbook(), CalculationOptions::default());
    [
        write_xlsx_draft_edits_bytes(draft, WriteOptions::default())
            .expect("minimal write")
            .into_bytes(),
        write_xlsx_draft_bytes(draft, &calculation, RecalculationWriteOptions::default())
            .expect("full write")
            .into_bytes(),
    ]
    .map(|bytes| open(&bytes).0)
}

fn percent() -> NumberFormat {
    NumberFormat::built_in(9, cellrune::NumberFormatKind::Number).expect("percent")
}

/// The ID of the number format a value written at `a1` takes.
fn written_number_format(draft: &WorkbookDraft, sheet: SheetId, a1: &str) -> Option<u32> {
    let mut draft = draft.clone();
    draft
        .set_cell_value(sheet, address(a1), CellValue::number(1.0).expect("number"))
        .expect("write");
    number_format(&draft, sheet, a1)
}

#[test]
fn clearing_contents_keeps_each_cleared_cell_format_as_excel_does() {
    let (mut draft, sheet) = open(&generated_format_workbook());
    // A1's number format is edited, and E1 is a cell the draft adds with its own.
    draft
        .apply_changes(EditBatch::new([
            WorkbookChange::set_cell_number_format(sheet, address("A1"), percent()),
            WorkbookChange::set_cell_value(
                sheet,
                address("E1"),
                CellValue::number(4.0).expect("number"),
            ),
            WorkbookChange::set_cell_number_format(sheet, address("E1"), percent()),
        ]))
        .expect("edits");
    let positions = ["A1", "B1", "C2", "E1"];
    let formats = positions.map(|position| format(&draft, sheet, position));
    clear(&mut draft, sheet, "A1:E2", ClearedContent::Contents);
    let check = |draft: &WorkbookDraft| {
        for (position, kept) in positions.iter().zip(&formats) {
            assert_eq!(content(draft, sheet, position), None, "{position}");
            assert_eq!(&format(draft, sheet, position), kept, "{position}");
        }
        assert_eq!(written_number_format(draft, sheet, "A1"), Some(9));
        assert_eq!(written_number_format(draft, sheet, "C2"), Some(164));
        assert_eq!(written_number_format(draft, sheet, "E1"), Some(9));
    };
    check(&draft);
    for reopened in written(&draft) {
        check(&reopened);
    }
}

#[test]
fn undoing_a_contents_clear_restores_the_worksheet_part() {
    let source = generated_format_workbook();
    let (mut draft, sheet) = open(&source);
    let receipt = draft
        .apply_changes(EditBatch::new([WorkbookChange::clear_range(
            sheet,
            range("A1:C2"),
            ClearedContent::Contents,
        )]))
        .expect("clear contents");
    let inverse = receipt.inverse().expect("inverse").clone();
    assert!(
        inverse.unrestored().is_empty(),
        "{:?}",
        inverse.unrestored()
    );
    draft
        .apply_changes(EditBatch::new(inverse.changes().to_vec()))
        .expect("undo");
    let minimal = write_xlsx_draft_edits_bytes(&draft, WriteOptions::default())
        .expect("minimal write")
        .into_bytes();
    assert_eq!(
        support::part_text(&minimal, SHEET_PART),
        support::part_text(&source, SHEET_PART)
    );
}

#[test]
fn clearing_formats_gives_each_formatted_cell_the_default_style() {
    let (mut draft, sheet) = open(&generated_format_workbook());
    let default = format(&draft, sheet, "Z99");
    let revision = draft.semantic_revision();
    clear(&mut draft, sheet, "A1:C2", ClearedContent::Formats);
    // C2's number format `0.000` is a calculation input, so the clear is semantic.
    assert!(draft.semantic_revision() > revision);
    for position in ["A1", "B1", "C2"] {
        assert_eq!(format(&draft, sheet, position), default, "{position}");
    }
    assert_eq!(number_format(&draft, sheet, "C2"), Some(0));
    assert_eq!(
        content(&draft, sheet, "C2"),
        Some(CellContent::Literal(
            CellValue::number(2.5).expect("number")
        ))
    );
    // A value written later where the blank styled cell was takes the default style.
    draft
        .set_cell_value(
            sheet,
            address("B1"),
            CellValue::number(3.0).expect("number"),
        )
        .expect("write B1");
    assert_eq!(number_format(&draft, sheet, "B1"), Some(0));
    // The row style of row 5 and the column style of D stay.
    assert_ne!(format(&draft, sheet, "D7"), default);
    for reopened in written(&draft) {
        for position in ["A1", "B1", "C2", "D7"] {
            assert_eq!(
                format(&reopened, sheet, position),
                format(&draft, sheet, position),
                "{position}"
            );
        }
        assert_eq!(number_format(&reopened, sheet, "C2"), Some(0));
    }
}

#[test]
fn clearing_all_removes_contents_and_formats_and_undoes() {
    let source = generated_format_workbook();
    let (mut draft, sheet) = open(&source);
    let (original, _) = open(&source);
    let default = format(&draft, sheet, "Z99");
    let receipt = draft
        .apply_changes(EditBatch::new([WorkbookChange::clear_range(
            sheet,
            range("A1:C2"),
            ClearedContent::All,
        )]))
        .expect("clear all");
    for position in ["A1", "B1", "C2"] {
        assert_eq!(content(&draft, sheet, position), None, "{position}");
        assert_eq!(format(&draft, sheet, position), default, "{position}");
    }
    let inverse = receipt.inverse().expect("inverse").clone();
    draft
        .apply_changes(EditBatch::new(inverse.changes().to_vec()))
        .expect("undo");
    for position in ["A1", "C2"] {
        assert_eq!(
            content(&draft, sheet, position),
            content(&original, sheet, position),
            "{position}"
        );
        assert_eq!(
            number_format(&draft, sheet, position),
            number_format(&original, sheet, position),
            "{position}"
        );
    }
    // A1 and B1 come back; C2's gradient fill no change expresses.
    for position in ["A1", "B1"] {
        assert_eq!(
            format(&draft, sheet, position),
            format(&original, sheet, position),
            "{position}"
        );
    }
}

#[test]
fn a_new_workbook_clears_ranges_through_the_canonical_writer() {
    let mut draft = WorkbookDraft::new();
    let sheet = draft.workbook().sheets()[0].id();
    let percent = NumberFormat::built_in(9, cellrune::NumberFormatKind::Number).expect("format");
    draft
        .apply_changes(EditBatch::new([
            WorkbookChange::set_cell_value(
                sheet,
                address("A1"),
                CellValue::number(0.5).expect("n"),
            ),
            WorkbookChange::set_cell_number_format(sheet, address("A1"), percent.clone()),
            WorkbookChange::set_cell_formula(
                sheet,
                address("B1"),
                FormulaText::from_user_input("=A1*2").expect("formula"),
            ),
            WorkbookChange::set_cell_value(
                sheet,
                address("C1"),
                CellValue::number(7.0).expect("n"),
            ),
            WorkbookChange::set_cell_value(
                sheet,
                address("D1"),
                CellValue::number(0.25).expect("n"),
            ),
            WorkbookChange::set_cell_number_format(sheet, address("D1"), percent.clone()),
            WorkbookChange::set_cell_format(
                sheet,
                address("D1"),
                CellFormatEdit::new().with_fill(PatternFill::solid(Color::argb(0xFFFF_FF00))),
            ),
            WorkbookChange::clear_range(sheet, range("A1:A1"), ClearedContent::Formats),
            WorkbookChange::clear_range(sheet, range("B1:B1"), ClearedContent::Contents),
            WorkbookChange::clear_range(sheet, range("D1:D1"), ClearedContent::Contents),
        ]))
        .expect("edits");
    let filled = format(&draft, sheet, "D1");
    assert_eq!(number_format(&draft, sheet, "A1"), Some(0));
    assert_eq!(content(&draft, sheet, "B1"), None);
    let calculation = calculate_workbook(draft.workbook(), CalculationOptions::default());
    let bytes = write_xlsx_draft_bytes(&draft, &calculation, RecalculationWriteOptions::default())
        .expect("canonical write")
        .into_bytes();
    let (reopened, sheet) = open(&bytes);
    assert_eq!(number_format(&reopened, sheet, "A1"), Some(0));
    assert_eq!(content(&reopened, sheet, "B1"), None);
    assert_eq!(
        content(&reopened, sheet, "C1"),
        Some(CellContent::Literal(CellValue::number(7.0).expect("n")))
    );
    // D1's contents went and its fill and percent format stayed.
    assert_eq!(content(&reopened, sheet, "D1"), None);
    assert_eq!(format(&reopened, sheet, "D1"), filled);
    assert_eq!(written_number_format(&reopened, sheet, "D1"), Some(9));
}

#[test]
fn clearing_contents_refuses_part_of_an_array_formula_as_clearing_the_cell_does() {
    let mut draft = WorkbookDraft::new();
    let sheet = draft.workbook().sheets()[0].id();
    draft
        .apply_changes(EditBatch::new([WorkbookChange::set_cell_dynamic_formula(
            sheet,
            address("A1"),
            FormulaText::from_user_input("=SEQUENCE(3)").expect("formula"),
            Some(range("A1:A3")),
        )
        .expect("dynamic formula change")]))
        .expect("array");
    let one_cell = draft
        .clone()
        .apply_changes(EditBatch::new([WorkbookChange::clear_cell(
            sheet,
            address("A1"),
        )]))
        .map(|_| ());
    let ranged = draft
        .apply_changes(EditBatch::new([WorkbookChange::clear_range(
            sheet,
            range("A1:B2"),
            ClearedContent::Contents,
        )]))
        .map(|_| ());
    assert_eq!(ranged.is_ok(), one_cell.is_ok());
    if let (Err(ranged), Err(one_cell)) = (ranged, one_cell) {
        assert_eq!(
            std::mem::discriminant::<ValidationError>(&ranged),
            std::mem::discriminant(&one_cell)
        );
    }
}
