use std::io::{Cursor, Read, Write};

use zip::write::{SimpleFileOptions, ZipWriter};
use zip::{CompressionMethod, ZipArchive};

use super::{read_xlsx, read_xlsx_bytes};
use crate::{
    CalculationMode, CellAddress, CellContent, CellValue, DateSystem, EditBatch, NumberFormat,
    NumberFormatKind, OpenOptions, PhoneticAlignment, PhoneticRun, PhoneticRunLimitKind,
    PhoneticTextRange, PhoneticType, PhoneticWriteOptions, ReadLimits, ReadOptions,
    RecalculationWriteOptions, SavedResult, SheetId, SheetVisibility, TableColumnId,
    TableColumnName, TableId, TableName, WorkbookChange, WorkbookDraft, WorkbookSourceKind,
    XlsxErrorCode, XlsxWriteErrorCode, calculate_workbook, open_xlsx_document_bytes,
    write_xlsx_draft_bytes,
};

const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
  <Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
  <Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
  <Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>
  <Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/>
</Types>"#;

const ROOT_RELATIONSHIPS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#;

const WORKBOOK: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"
          xmlns:rel="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <workbookPr date1904="1"/>
  <sheets>
    <sheet name="Second" sheetId="2" state="hidden" rel:id="rId2"/>
    <sheet name="First" sheetId="1" rel:id="rId1"/>
  </sheets>
  <calcPr calcId="7" calcMode="manual" fullCalcOnLoad="1" forceFullCalc="0" iterate="1"/>
</workbook>"#;

const WORKBOOK_RELATIONSHIPS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/>
  <Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
</Relationships>"#;

const STYLES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <numFmts count="1"><numFmt numFmtId="164" formatCode="yyyy-mm-dd"/></numFmts>
  <cellXfs count="3">
    <xf numFmtId="0"/>
    <xf numFmtId="164" applyNumberFormat="1"/>
    <xf numFmtId="46" applyNumberFormat="1"/>
  </cellXfs>
</styleSheet>"#;

const SHARED_STRINGS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="2" uniqueCount="1">
  <si><r><t>Hello</t></r><r><t xml:space="preserve">, </t></r><r><t>世界</t></r></si>
</sst>"#;

const SHEET_ONE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData><row r="1">
    <c r="A1" t="s"><v>0</v></c>
    <c r="B1" t="inlineStr"><is><r><t>inline</t></r><r><t xml:space="preserve"> value</t></r></is></c>
    <c r="C1" t="b"><v>1</v></c>
    <c r="D1" t="e"><v>#DIV/0!</v></c>
    <c r="E1" s="1"><v>45292</v></c>
    <c r="F1" s="2"><v>1.5</v></c>
    <c r="G1"><v>42.5</v></c>
    <c r="H1"><f>1+1</f><v>2</v></c>
    <c r="I1"/>
  </row></sheetData>
</worksheet>"#;

const SHEET_TWO: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData><row r="2"><c r="A2" t="s"><v>0</v></c></row></sheetData>
</worksheet>"#;

#[test]
fn reads_workbook_metadata_and_supported_literal_types() {
    let archive = build_archive(SHEET_ONE, SHARED_STRINGS);
    let snapshot =
        read_xlsx(Cursor::new(archive), ReadOptions::default()).expect("generated workbook");

    assert_eq!(snapshot.sheets()[0].name().as_str(), "Second");
    assert_eq!(snapshot.sheets()[1].name().as_str(), "First");
    assert_eq!(snapshot.sheets()[0].visibility(), SheetVisibility::Hidden);
    assert_eq!(snapshot.date_system(), DateSystem::Excel1904);
    assert_eq!(
        snapshot.calculation_hints().mode(),
        Some(CalculationMode::Manual)
    );
    assert_eq!(snapshot.calculation_hints().calculation_id(), Some(7));
    assert_eq!(
        snapshot.calculation_hints().full_calculation_on_load(),
        Some(true)
    );
    assert_eq!(
        snapshot.calculation_hints().force_full_calculation(),
        Some(false)
    );
    assert_eq!(
        snapshot.calculation_hints().iterative_calculation(),
        Some(true)
    );
    assert_eq!(snapshot.source().kind(), WorkbookSourceKind::Reader);
    assert!(snapshot.source().byte_length().is_some());

    let first = snapshot
        .sheet_by_name("first")
        .expect("case-insensitive sheet");
    assert_eq!(first.len(), 8);
    assert_eq!(literal(first, "A1"), &CellValue::Text("Hello, 世界".into()));
    assert_eq!(
        literal(first, "B1"),
        &CellValue::Text("inline value".into())
    );
    assert_eq!(literal(first, "C1"), &CellValue::Logical(true));
    assert_eq!(
        literal(first, "D1"),
        &CellValue::Error(crate::ExcelError::DivisionByZero)
    );
    let CellValue::Number(date) = literal(first, "E1") else {
        panic!("date serial must remain numeric");
    };
    assert_eq!(date.get(), 45_292.0);
    assert_eq!(cell(first, "E1").number_format().id(), 164);
    assert_eq!(
        cell(first, "E1").number_format().kind(),
        NumberFormatKind::Date
    );
    assert_eq!(
        cell(first, "F1").number_format().kind(),
        NumberFormatKind::Duration
    );
    assert_eq!(number(literal(first, "G1")), 42.5);
    let CellContent::Formula(formula) = cell(first, "H1").content() else {
        panic!("H1 formula");
    };
    assert_eq!(formula.text().expect("formula text").as_str(), "1+1");
    let SavedResult::Present(value) = formula.saved_result() else {
        panic!("H1 saved result");
    };
    assert_eq!(number(value), 2.0);
    assert!(
        first.cell(address("I1")).is_none(),
        "empty styled cell stays sparse"
    );
}

#[test]
fn bytes_adapter_records_the_input_kind() {
    let archive = build_archive(SHEET_ONE, SHARED_STRINGS);
    let snapshot = read_xlsx_bytes(&archive, ReadOptions::default()).expect("byte workbook");
    assert_eq!(snapshot.source().kind(), WorkbookSourceKind::Bytes);
}

const ISO_DATE_SHEET: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData><row r="1">
    <c r="A1" s="1" t="d"><v>2024-03-15T08:00:00</v></c>
    <c r="B1" s="1" t="d"><v>2024-03-15T09:00:00.000Z</v></c>
    <c r="C1" s="1" t="d"><v>2024-03-15</v></c>
    <c r="D1" s="2" t="d"><v>08:00:00</v></c>
    <c r="E1" s="1" t="d"><f>DATE(2024,3,15)</f><v>2024-03-15</v></c>
  </row></sheetData>
</worksheet>"#;

#[test]
fn reads_iso_8601_date_cells_as_serials_in_the_workbook_date_system() {
    let excel_1900 = WORKBOOK.replace(r#"<workbookPr date1904="1"/>"#, "");
    for (workbook, date_serial) in [(excel_1900.as_str(), 45_366.0), (WORKBOOK, 43_904.0)] {
        let archive = build_table_archive_with_workbook(workbook, ISO_DATE_SHEET, &[]);
        let snapshot =
            read_xlsx(Cursor::new(archive), ReadOptions::default()).expect("ISO date workbook");
        let sheet = snapshot.sheet_by_name("First").expect("first sheet");

        assert_eq!(number(literal(sheet, "A1")), date_serial + 8.0 / 24.0);
        assert_eq!(number(literal(sheet, "B1")), date_serial + 9.0 / 24.0);
        assert_eq!(number(literal(sheet, "C1")), date_serial);
        assert_eq!(number(literal(sheet, "D1")), 8.0 / 24.0);
        assert_eq!(
            cell(sheet, "C1").number_format().kind(),
            NumberFormatKind::Date
        );
        let CellContent::Formula(formula) = cell(sheet, "E1").content() else {
            panic!("E1 formula");
        };
        let SavedResult::Present(value) = formula.saved_result() else {
            panic!("E1 saved date result");
        };
        assert_eq!(number(value), date_serial);
    }
}

#[test]
fn iso_date_cells_read_the_end_of_day_and_dates_outside_the_date_system_as_excel_does() {
    let excel_1900 = WORKBOOK.replace(r#"<workbookPr date1904="1"/>"#, "");
    for (workbook, value, expected) in [
        (excel_1900.as_str(), "1900-02-29", CellValue::number(60.0)),
        (excel_1900.as_str(), "24:00:00", CellValue::number(1.0)),
        (
            excel_1900.as_str(),
            "2024-03-15T24:00",
            CellValue::number(45_367.0),
        ),
        (
            excel_1900.as_str(),
            "1899-12-31",
            Ok(CellValue::Error(crate::ExcelError::Value)),
        ),
        (
            excel_1900.as_str(),
            "1899-12-31T12:00:00",
            Ok(CellValue::Error(crate::ExcelError::Value)),
        ),
        (
            excel_1900.as_str(),
            "1899-12-31T24:00",
            Ok(CellValue::Error(crate::ExcelError::Value)),
        ),
        (
            excel_1900.as_str(),
            "9999-12-30T24:00",
            CellValue::number(2_958_465.0),
        ),
        (
            excel_1900.as_str(),
            "9999-12-31T24:00",
            CellValue::number(0.0),
        ),
        (
            excel_1900.as_str(),
            "9999-12-31T24:00:00",
            CellValue::number(0.0),
        ),
        // Rounds to the end of the day without being `24:00`, so it keeps the following serial.
        (
            excel_1900.as_str(),
            "9999-12-31T23:59:59.999999999999",
            CellValue::number(2_958_466.0),
        ),
        (
            excel_1900.as_str(),
            " 2024-03-15T12:00 ",
            CellValue::number(45_366.5),
        ),
        (WORKBOOK, "1904-01-01T00:00:00", CellValue::number(0.0)),
        (
            WORKBOOK,
            "1903-12-31T24:00",
            Ok(CellValue::Error(crate::ExcelError::Value)),
        ),
        (WORKBOOK, "9999-12-31T24:00", CellValue::number(0.0)),
        (
            WORKBOOK,
            "1903-12-31T23:00:00",
            Ok(CellValue::Error(crate::ExcelError::Value)),
        ),
        (
            WORKBOOK,
            "1900-02-29",
            Ok(CellValue::Error(crate::ExcelError::Value)),
        ),
        (
            WORKBOOK,
            "0001-01-01",
            Ok(CellValue::Error(crate::ExcelError::Value)),
        ),
    ] {
        let sheet = ISO_DATE_SHEET.replacen("2024-03-15T08:00:00", value, 1);
        let archive = build_table_archive_with_workbook(workbook, &sheet, &[]);
        let snapshot = read_xlsx(Cursor::new(archive), ReadOptions::default()).expect(value);
        let sheet = snapshot.sheet_by_name("First").expect("first sheet");
        assert_eq!(
            literal(sheet, "A1"),
            &expected.expect("expected value"),
            "{value}"
        );
    }
}

#[test]
fn iso_date_cells_keep_their_serials_when_the_date_system_changes() {
    // A date system change keeps every serial, so a `t="d"` literal, whose calendar date the new
    // system would read as another serial, is saved as its number.
    let excel_1900 = WORKBOOK.replace(r#"<workbookPr date1904="1"/>"#, "");
    let source = build_table_archive_with_workbook(&excel_1900, ISO_DATE_SHEET, &[]);
    let document = open_xlsx_document_bytes(&source, OpenOptions::default()).expect("document");
    let mut draft = WorkbookDraft::from_document(&document);
    draft
        .set_date_system(DateSystem::Excel1904)
        .expect("date system");
    let edits = crate::write_xlsx_draft_edits_bytes(&draft, crate::WriteOptions::default())
        .expect("edits-only write");
    let calculation = calculate_workbook(draft.workbook(), crate::CalculationOptions::default());
    let full = write_xlsx_draft_bytes(&draft, &calculation, RecalculationWriteOptions::default())
        .expect("full write");
    for output in [edits.bytes(), full.bytes()] {
        let reopened = read_xlsx_bytes(output, ReadOptions::default()).expect("reopen");
        assert_eq!(reopened.date_system(), DateSystem::Excel1904);
        let sheet = reopened.sheet_by_name("First").expect("first sheet");
        assert_eq!(number(literal(sheet, "C1")), 45_366.0);
        assert_eq!(number(literal(sheet, "A1")), 45_366.0 + 8.0 / 24.0);
        assert_eq!(number(literal(sheet, "D1")), 8.0 / 24.0);
        assert_eq!(
            cell(sheet, "C1").number_format().kind(),
            NumberFormatKind::Date
        );
    }
}

#[test]
fn iso_date_cells_keep_their_serials_when_the_date_system_changes_and_they_are_edited() {
    // A `t="d"` literal is saved as its number in the new date system also when an edit left its
    // value: a number format change, a value changed back, or a cleared cell entered again, which
    // takes a new cell's style. Entering the same value and formatting another cell leave it
    // unedited.
    let excel_1900 = WORKBOOK.replace(r#"<workbookPr date1904="1"/>"#, "");
    let format = NumberFormat::custom(165, "d/m/yyyy", NumberFormatKind::Date).expect("format");
    for (workbook, date_system, serial) in [
        (excel_1900.as_str(), DateSystem::Excel1904, 45_366.0),
        (WORKBOOK, DateSystem::Excel1900, 43_904.0),
    ] {
        let source = build_table_archive_with_workbook(workbook, ISO_DATE_SHEET, &[]);
        let document = open_xlsx_document_bytes(&source, OpenOptions::default()).expect("document");
        let first = document
            .workbook()
            .sheet_by_name("First")
            .expect("first sheet")
            .id();
        let value = CellValue::number(serial).expect("serial");
        for (scenario, changes) in [
            (
                "number format",
                vec![WorkbookChange::set_cell_number_format(
                    first,
                    address("C1"),
                    format.clone(),
                )],
            ),
            (
                "value changed back",
                vec![
                    WorkbookChange::set_cell_value(
                        first,
                        address("C1"),
                        CellValue::number(1.0).expect("number"),
                    ),
                    WorkbookChange::set_cell_value(first, address("C1"), value.clone()),
                ],
            ),
            (
                "cleared and entered again",
                vec![
                    WorkbookChange::clear_cell(first, address("C1")),
                    WorkbookChange::set_cell_value(first, address("C1"), value.clone()),
                ],
            ),
            (
                "same value",
                vec![WorkbookChange::set_cell_value(
                    first,
                    address("C1"),
                    value.clone(),
                )],
            ),
            (
                "another cell's number format",
                vec![WorkbookChange::set_cell_number_format(
                    first,
                    address("E1"),
                    format.clone(),
                )],
            ),
        ] {
            let mut draft = WorkbookDraft::from_document(&document);
            draft.set_date_system(date_system).expect("date system");
            draft
                .apply_changes(EditBatch::new(changes))
                .expect(scenario);
            let edits = crate::write_xlsx_draft_edits_bytes(&draft, crate::WriteOptions::default())
                .expect(scenario);
            let calculation =
                calculate_workbook(draft.workbook(), crate::CalculationOptions::default());
            let full =
                write_xlsx_draft_bytes(&draft, &calculation, RecalculationWriteOptions::default())
                    .expect(scenario);
            let edited = draft.workbook().sheet_by_id(first).expect("first sheet");
            for output in [edits.bytes(), full.bytes()] {
                let reopened = read_xlsx_bytes(output, ReadOptions::default()).expect(scenario);
                assert_eq!(reopened.date_system(), date_system, "{scenario}");
                let sheet = reopened.sheet_by_name("First").expect("first sheet");
                assert_eq!(number(literal(sheet, "C1")), serial, "{scenario}");
                assert_eq!(
                    number(literal(sheet, "A1")),
                    serial + 8.0 / 24.0,
                    "{scenario}"
                );
                let (format, edited_format) = (
                    cell(sheet, "C1").number_format(),
                    cell(edited, "C1").number_format(),
                );
                assert_eq!(
                    (format.id(), format.kind()),
                    (edited_format.id(), edited_format.kind()),
                    "{scenario}"
                );
            }
        }
    }
}

#[test]
fn iso_date_cells_that_are_not_iso_8601_dates_are_rejected() {
    for value in [
        "2024-02-30",
        "2024/03/15",
        "2024-3-15",
        "24:00:00.5",
        "24:00:01",
        "25:00",
        "08:60",
        "2024-03-15T08:00:00+09:00",
        "2024-03-15t08:00:00z",
        "08:00.5",
        "1899-12-32",
        "10000-01-01T00:00",
        "\u{a0}2024-03-15T08:00:00",
        "2024-03-15T08:00:00\u{a0}",
        "\u{3000}2024-03-15",
        "2024-03-15\u{3000}",
    ] {
        let sheet = ISO_DATE_SHEET.replacen("2024-03-15T08:00:00", value, 1);
        let error = read_xlsx(
            Cursor::new(build_archive(&sheet, SHARED_STRINGS)),
            ReadOptions::default(),
        )
        .expect_err(value);
        assert_eq!(error.code(), XlsxErrorCode::InvalidCellValue, "{value}");
    }

    let sheet = ISO_DATE_SHEET.replacen(
        "<v>2024-03-15</v></c>\n  </row>",
        "<v>soon</v></c>\n  </row>",
        1,
    );
    let snapshot = read_xlsx(
        Cursor::new(build_archive(&sheet, SHARED_STRINGS)),
        ReadOptions::default(),
    )
    .expect("an unreadable saved date leaves the formula readable");
    let CellContent::Formula(formula) =
        cell(snapshot.sheet_by_name("First").expect("first"), "E1").content()
    else {
        panic!("E1 formula");
    };
    assert!(matches!(formula.saved_result(), SavedResult::Invalid(_)));
}

#[test]
fn semantic_limits_and_invalid_shared_string_indexes_are_rejected() {
    let archive = build_archive(SHEET_ONE, SHARED_STRINGS);
    let limits = ReadLimits::default()
        .with_max_sheets(1)
        .expect("nonzero sheet limit");
    let error =
        read_xlsx(Cursor::new(&archive), ReadOptions::new(limits)).expect_err("sheet limit");
    assert_eq!(error.code(), XlsxErrorCode::TooManySheets);
    assert_eq!(error.observed(), Some(2));

    let limits = ReadLimits::default()
        .with_max_cells_per_sheet(1)
        .expect("nonzero cell limit");
    let error = read_xlsx(Cursor::new(&archive), ReadOptions::new(limits)).expect_err("cell limit");
    assert_eq!(error.code(), XlsxErrorCode::TooManyCellsInSheet);
    assert_eq!(error.observed(), Some(2));

    let limits = ReadLimits::default()
        .with_max_total_cells(1)
        .expect("nonzero total cell limit");
    let error =
        read_xlsx(Cursor::new(&archive), ReadOptions::new(limits)).expect_err("total cell limit");
    assert_eq!(error.code(), XlsxErrorCode::TooManyCells);
    assert_eq!(error.observed(), Some(2));

    let invalid_sheet = SHEET_ONE.replacen("<v>0</v>", "<v>99</v>", 1);
    let error = read_xlsx(
        Cursor::new(build_archive(&invalid_sheet, SHARED_STRINGS)),
        ReadOptions::default(),
    )
    .expect_err("shared string index");
    assert_eq!(error.code(), XlsxErrorCode::InvalidCellValue);
}

#[test]
fn defined_name_budget_reports_the_count_that_exceeded_it() {
    let workbook = WORKBOOK.replace(
        "  <calcPr",
        "  <definedNames><definedName name=\"One\">1</definedName><definedName name=\"Two\">2</definedName></definedNames>\n  <calcPr",
    );
    let archive = build_table_archive_with_workbook(&workbook, SHEET_ONE, &[]);
    let read_with = |limit: u64| {
        let limits = ReadLimits::default()
            .with_max_defined_names(limit)
            .expect("nonzero defined-name limit");
        read_xlsx_bytes(&archive, ReadOptions::new(limits))
    };
    read_with(2).expect("exact defined-name budget");
    let error = read_with(1).expect_err("defined-name budget");
    assert_eq!(error.code(), XlsxErrorCode::TooManyDefinedNames);
    assert_eq!(error.observed(), Some(2));
}

#[test]
fn shared_string_budgets_apply_to_decoded_rich_text() {
    let archive = build_archive(SHEET_ONE, SHARED_STRINGS);
    let limits = ReadLimits::default()
        .with_max_shared_string_bytes(5)
        .expect("nonzero string limit");
    let error =
        read_xlsx(Cursor::new(archive), ReadOptions::new(limits)).expect_err("rich string limit");
    assert_eq!(error.code(), XlsxErrorCode::SharedStringTooLarge);
    // "Hello" fits; appending the ", " run reaches seven bytes.
    assert_eq!(error.observed(), Some(7));

    let archive = build_archive(SHEET_ONE, SHARED_STRINGS);
    let limits = ReadLimits::default()
        .with_max_total_shared_string_bytes(5)
        .expect("nonzero total string limit");
    let error = read_xlsx(Cursor::new(archive), ReadOptions::new(limits))
        .expect_err("total rich string limit");
    assert_eq!(error.code(), XlsxErrorCode::TotalSharedStringsTooLarge);
    assert_eq!(error.observed(), Some("Hello, 世界".len() as u64));

    let archive = build_archive(
        SHEET_ONE,
        &SHARED_STRINGS.replace("uniqueCount=\"1\"", "uniqueCount=\"2\""),
    );
    let limits = ReadLimits::default()
        .with_max_shared_strings(1)
        .expect("nonzero shared string count limit");
    let error = read_xlsx(Cursor::new(archive), ReadOptions::new(limits))
        .expect_err("declared shared string count limit");
    assert_eq!(error.code(), XlsxErrorCode::TooManySharedStrings);
    assert_eq!(error.observed(), Some(2));

    let undeclared_items = r#"<?xml version="1.0" encoding="UTF-8"?>
<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <si><t>A</t></si><si><t>B</t></si>
</sst>"#;
    let read_with = |limit: u64| {
        let limits = ReadLimits::default()
            .with_max_shared_strings(limit)
            .expect("nonzero shared string count limit");
        read_xlsx_bytes(
            &build_archive(SHEET_ONE, undeclared_items),
            ReadOptions::new(limits),
        )
    };
    read_with(2).expect("exact shared string item count");
    let error = read_with(1).expect_err("counted shared string item limit");
    assert_eq!(error.code(), XlsxErrorCode::TooManySharedStrings);
    assert_eq!(error.observed(), Some(2));
}

#[test]
fn part_xml_budgets_report_the_depth_and_attribute_count_that_exceeded_them() {
    let archive = build_archive(SHEET_ONE, SHARED_STRINGS);
    let read_with = |limits: ReadLimits| read_xlsx_bytes(&archive, ReadOptions::new(limits));

    // Package parts nest two levels deep; the workbook's empty `<sheet/>` is the first at three.
    let limits = ReadLimits::default()
        .with_max_xml_depth(2)
        .expect("nonzero depth limit");
    let error = read_with(limits).expect_err("empty element depth");
    assert_eq!(error.code(), XlsxErrorCode::XmlDepthExceeded);
    assert_eq!(
        error.source_id().map(|source| source.as_str()),
        Some("xl/workbook.xml")
    );
    assert_eq!(error.observed(), Some(3));

    // Worksheet `<v>` elements are the first to open five levels deep.
    let limits = ReadLimits::default()
        .with_max_xml_depth(4)
        .expect("nonzero depth limit");
    let error = read_with(limits).expect_err("start element depth");
    assert_eq!(error.code(), XlsxErrorCode::XmlDepthExceeded);
    assert_eq!(error.observed(), Some(5));

    // Package relationships carry three attributes; the workbook's `<sheet>` carries four.
    let limits = ReadLimits::default()
        .with_max_xml_attributes(3)
        .expect("nonzero attribute limit");
    let error = read_with(limits).expect_err("attribute count");
    assert_eq!(error.code(), XlsxErrorCode::XmlAttributesExceeded);
    assert_eq!(
        error.source_id().map(|source| source.as_str()),
        Some("xl/workbook.xml")
    );
    assert_eq!(error.observed(), Some(4));
}

#[test]
fn cell_text_budget_charges_each_shared_reference_and_inline_string() {
    // "Hello, 世界" (13 bytes) is referenced from both sheets and "inline value" adds 12 bytes.
    let read_with = |limit: u64| {
        let limits = ReadLimits::default()
            .with_max_total_cell_text_bytes(limit)
            .expect("nonzero cell text limit");
        read_xlsx(
            Cursor::new(build_archive(SHEET_ONE, SHARED_STRINGS)),
            ReadOptions::new(limits),
        )
    };
    read_with(38).expect("exact cell text budget");
    let error = read_with(37).expect_err("cell text budget");
    assert_eq!(error.code(), XlsxErrorCode::TotalCellTextTooLarge);
    assert_eq!(error.observed(), Some(38));
}

#[test]
fn cell_text_budget_charges_text_saved_results_of_formulas() {
    let sheet = r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData><row r="1">
    <c r="A1" t="s"><f>"Hello, 世界"</f><v>0</v></c>
    <c r="B1" t="str"><f>"text"</f><v>text</v></c>
  </row></sheetData>
</worksheet>"#;
    let read_with = |limit: u64| {
        let limits = ReadLimits::default()
            .with_max_total_cell_text_bytes(limit)
            .expect("nonzero cell text limit");
        read_xlsx(
            Cursor::new(build_archive(sheet, SHARED_STRINGS)),
            ReadOptions::new(limits),
        )
    };
    read_with(30).expect("exact cell text budget");
    let error = read_with(29).expect_err("saved result text budget");
    assert_eq!(error.code(), XlsxErrorCode::TotalCellTextTooLarge);
}

#[test]
fn default_cell_text_budget_rejects_amplified_shared_string_references() {
    let long_text = "x".repeat(256 * 1024);
    let shared_strings = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="2000" uniqueCount="1"><si><t>{long_text}</t></si></sst>"#
    );
    let cells = (1..=2_000)
        .map(|row| format!(r#"<row r="{row}"><c r="A{row}" t="s"><v>0</v></c></row>"#))
        .collect::<String>();
    let sheet = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{cells}</sheetData></worksheet>"#
    );
    let archive = build_archive_with_sheets(&sheet, SHEET_ONE, &shared_strings);
    assert!(
        archive.len() < 512 * 1024,
        "the amplifying package stays small"
    );

    let error = read_xlsx_bytes(&archive, ReadOptions::default())
        .expect_err("amplified shared-string references");
    assert_eq!(error.code(), XlsxErrorCode::TotalCellTextTooLarge);
}

#[test]
fn xstring_escapes_decode_in_shared_inline_str_and_phonetic_text() {
    let shared_strings = r#"<?xml version="1.0" encoding="UTF-8"?>
<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="2" uniqueCount="2">
  <si><r><t>a_x0002_b</t></r><r><t>_x005F_x0041_</t></r></si>
  <si><t>ruby_x0009_</t><rPh sb="0" eb="1"><t>_x3042_r</t></rPh></si>
</sst>"#;
    let sheet = r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData><row r="1">
    <c r="A1" t="s"><v>0</v></c>
    <c r="B1" t="s"><v>1</v></c>
    <c r="C1" t="inlineStr"><is><t>in_x000B_line</t><rPh sb="0" eb="1"><t>_x005F_x0041_</t></rPh></is></c>
    <c r="D1" t="inlineStr"><is><t>_x00&#52;1_&amp;_x0041</t></is></c>
    <c r="E1" t="str"><v>s_x0007_</v></c>
    <c r="F1" t="str"><f>"x"</f><v>_x0008_</v></c>
  </row></sheetData>
</worksheet>"#;
    let archive = build_archive(sheet, shared_strings);
    let document = open_xlsx_document_bytes(&archive, OpenOptions::default()).expect("document");
    let first = document.workbook().sheet_by_name("First").expect("first");
    assert_eq!(
        literal(first, "A1"),
        &CellValue::Text("a\u{2}b_x0041_".into())
    );
    assert_eq!(literal(first, "B1"), &CellValue::Text("ruby\t".into()));
    assert_eq!(literal(first, "C1"), &CellValue::Text("in\u{B}line".into()));
    assert_eq!(literal(first, "D1"), &CellValue::Text("A&_x0041".into()));
    assert_eq!(literal(first, "E1"), &CellValue::Text("s\u{7}".into()));
    let CellContent::Formula(formula) = cell(first, "F1").content() else {
        panic!("fixture formula");
    };
    assert_eq!(
        formula.saved_result(),
        &SavedResult::Present(CellValue::Text("\u{8}".into()))
    );

    let sheet_id = SheetId::new(1).expect("sheet");
    let phonetic_text = |address_value: &str| {
        document
            .presentation()
            .cell_phonetics(sheet_id, address(address_value))
            .expect("phonetics")
            .runs()[0]
            .text()
            .to_owned()
    };
    assert_eq!(phonetic_text("B1"), "あr");
    assert_eq!(phonetic_text("C1"), "_x0041_");
}

#[test]
fn character_references_to_characters_forbidden_by_xml_1_0_are_rejected() {
    let sheet = |text: &str| {
        SHEET_ONE.replace(
            "<t>inline</t>",
            &format!("<t xml:space=\"preserve\">{text}</t>"),
        )
    };
    let tab = read_xlsx_bytes(
        &build_archive(&sheet("a&#9;b"), SHARED_STRINGS),
        ReadOptions::default(),
    )
    .expect("tab reference");
    let first = tab.sheet_by_name("First").expect("first");
    assert_eq!(literal(first, "B1"), &CellValue::Text("a\tb value".into()));

    for reference in ["&#1;", "&#x1F;", "&#xFFFE;"] {
        let error = read_xlsx_bytes(
            &build_archive(&sheet(reference), SHARED_STRINGS),
            ReadOptions::default(),
        )
        .expect_err("forbidden worksheet character reference");
        assert_eq!(error.code(), XlsxErrorCode::InvalidWorksheet);

        let shared = SHARED_STRINGS.replace("<t>Hello</t>", &format!("<t>{reference}</t>"));
        let error = read_xlsx_bytes(&build_archive(SHEET_ONE, &shared), ReadOptions::default())
            .expect_err("forbidden shared-string character reference");
        assert_eq!(error.code(), XlsxErrorCode::InvalidSharedStrings);
    }
}

#[test]
fn control_characters_and_literal_escapes_survive_write_and_reopen() {
    const TEXTS: [&str; 3] = ["a\u{2}b", "_x0041_", "\u{FFFF}_x005F_\u{1F}"];
    let sheet = SHEET_ONE.replace(r#"<c r="I1"/>"#, r#"<c r="I1"><f>CHAR(2)</f></c>"#);
    let source = build_archive(&sheet, SHARED_STRINGS);
    let document = open_xlsx_document_bytes(&source, OpenOptions::default()).expect("document");
    let sheet_id = SheetId::new(1).expect("sheet");
    let saved_char = |document: &crate::XlsxDocument| {
        let first = document.workbook().sheet_by_id(sheet_id).expect("first");
        let CellContent::Formula(formula) = cell(first, "I1").content() else {
            panic!("CHAR formula");
        };
        formula.saved_result().clone()
    };
    let expected_char = SavedResult::Present(CellValue::Text("\u{2}".into()));

    let calculation = calculate_workbook(document.workbook(), crate::CalculationOptions::default());
    let output = crate::write_recalculated_xlsx_bytes(
        &document,
        &calculation,
        RecalculationWriteOptions::default(),
    )
    .expect("recalculated cache with a control character");
    let reopened =
        open_xlsx_document_bytes(output.bytes(), OpenOptions::default()).expect("reopen");
    assert_eq!(saved_char(&reopened), expected_char);

    for mut draft in [
        WorkbookDraft::from_document(&document),
        WorkbookDraft::from_snapshot_for_test(document.workbook().clone()),
    ] {
        for (column, text) in ["J", "K", "L"].into_iter().zip(TEXTS) {
            draft
                .set_cell_value(
                    sheet_id,
                    address(&format!("{column}1")),
                    CellValue::Text(text.to_owned()),
                )
                .expect("text edit");
        }
        draft
            .set_phonetics(
                sheet_id,
                address("J1"),
                vec![
                    PhoneticRun::new(PhoneticTextRange::new(0, 1).expect("range"), "_x0041_あ")
                        .expect("run"),
                ],
                PhoneticWriteOptions::show(),
            )
            .expect("phonetic edit");
        let calculation =
            calculate_workbook(draft.workbook(), crate::CalculationOptions::default());
        let output =
            write_xlsx_draft_bytes(&draft, &calculation, RecalculationWriteOptions::default())
                .expect("draft with control characters");
        let reopened =
            open_xlsx_document_bytes(output.bytes(), OpenOptions::default()).expect("reopen");
        let first = reopened.workbook().sheet_by_id(sheet_id).expect("first");
        for (column, text) in ["J", "K", "L"].into_iter().zip(TEXTS) {
            assert_eq!(
                literal(first, &format!("{column}1")),
                &CellValue::Text(text.to_owned())
            );
        }
        assert_eq!(
            reopened
                .presentation()
                .cell_phonetics(sheet_id, address("J1"))
                .expect("phonetics")
                .runs()[0]
                .text(),
            "_x0041_あ"
        );
        assert_eq!(saved_char(&reopened), expected_char);
    }
}

/// Excel 16.0.20326 spells formulas, names, validations, and hyperlinks with the same escapes as
/// cell text: it saves `LEN("a_x000D_b")` as `LEN("a_x005F_x000D_b")`.
#[test]
fn formulas_and_names_spell_characters_with_xstring_escapes() {
    let workbook = WORKBOOK
        .replace("name=\"Second\"", "name=\"S_x005F_x0041_\"")
        .replace(
            "</sheets>",
            "</sheets><definedNames><definedName name=\"N_x005F_x0042_\">S_x005F_x0041_!$A$2</definedName></definedNames>",
        );
    let sheet = SHEET_WITH_TABLE.replace(
        r#"<c r="A1"><v>1</v></c><c r="B1"><v>2</v></c><c r="C1"><v>3</v></c>"#,
        r#"<c r="A1" t="inlineStr"><is><t>c_x005F_x0044_</t></is></c><c r="B1" t="inlineStr"><is><t>B</t></is></c><c r="C1" t="inlineStr"><is><t>C</t></is></c>"#,
    )
    .replace(
        "</sheetData>",
        r#"<row r="5">
    <c r="A5"><f>LEN("a_x005F_x000D_b")</f></c>
    <c r="B5"><f>LEN("a_x000D_b")</f></c>
    <c r="C5"><f>S_x005F_x0041_!A2&amp;N_x005F_x0042_</f></c>
    <c r="D5"><f>SUM(T_x005F_x0043_[c_x005F_x0044_])</f></c>
    <c r="E5"><f t="shared" si="0" ref="E5:E6">LEN("_x005F_x0041_")+LEN(S_x005F_x0041_!A2)</f></c>
  </row><row r="6"><c r="E6"><f t="shared" si="0"/></c></row></sheetData>
  <dataValidations count="1"><dataValidation type="custom" prompt="p_x005F_x0045_" sqref="A7"><formula1>LEN("_x005F_x0041_")=7</formula1></dataValidation></dataValidations>
  <hyperlinks><hyperlink ref="A8" location="S_x005F_x0041_!A1" tooltip="t_x005F_x0046_" display="d_x005F_x0047_"/></hyperlinks>"#,
    );
    let table = r#"<?xml version="1.0" encoding="UTF-8"?>
<table xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" id="1" name="T_x005F_x0043_" displayName="T_x005F_x0043_" ref="A1:C4" totalsRowCount="1">
  <autoFilter ref="A1:C3"><filterColumn colId="0"><filters><filter val="v_x005F_x0048_"/></filters></filterColumn></autoFilter>
  <tableColumns count="3">
    <tableColumn id="1" name="c_x005F_x0044_" totalsRowLabel="l_x005F_x0049_"/>
    <tableColumn id="2" name="B"><calculatedColumnFormula>LEN("_x005F_x0041_")</calculatedColumnFormula></tableColumn>
    <tableColumn id="3" name="C"/>
  </tableColumns>
</table>"#;
    let source = build_table_archive_with_workbook(
        &workbook,
        &sheet,
        &[
            ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
            ("xl/tables/table1.xml", table),
        ],
    );
    let document = open_xlsx_document_bytes(&source, OpenOptions::default()).expect("document");
    let sheet_id = SheetId::new(1).expect("sheet");
    let formula = |workbook: &crate::WorkbookSnapshot, at: &str| {
        let first = workbook.sheet_by_id(sheet_id).expect("first");
        let CellContent::Formula(formula) = cell(first, at).content() else {
            panic!("{at} holds a formula");
        };
        formula.text().expect("formula text").as_str().to_owned()
    };
    let assert_decoded = |workbook: &crate::WorkbookSnapshot| {
        assert!(workbook.sheet_by_name("S_x0041_").is_some());
        assert_eq!(workbook.defined_names()[0].name(), "N_x0042_");
        assert_eq!(
            workbook.defined_names()[0].formula().as_str(),
            "S_x0041_!$A$2"
        );
        for (at, text) in [
            ("A5", "LEN(\"a_x000D_b\")"),
            ("B5", "LEN(\"a\rb\")"),
            ("C5", "S_x0041_!A2&N_x0042_"),
            ("D5", "SUM(T_x0043_[c_x0044_])"),
            ("E5", "LEN(\"_x0041_\")+LEN(S_x0041_!A2)"),
            ("E6", "LEN(\"_x0041_\")+LEN(S_x0041_!A3)"),
        ] {
            assert_eq!(formula(workbook, at), text, "{at}");
        }
        let first = workbook.sheet_by_id(sheet_id).expect("first");
        let validation = &first.data_validations()[0];
        assert_eq!(validation.formula1(), Some("LEN(\"_x0041_\")=7"));
        assert_eq!(validation.prompt_message(), Some("p_x0045_"));
        let link = &first.hyperlinks()[0];
        assert_eq!(link.location(), Some("S_x0041_!A1"));
        assert_eq!(link.tooltip(), Some("t_x0046_"));
        assert_eq!(link.display(), Some("d_x0047_"));
        let table = workbook.table("T_x0043_").expect("table");
        assert_eq!(table.name().as_str(), "T_x0043_");
        assert_eq!(table.columns()[0].name(), "c_x0044_");
        assert_eq!(table.columns()[0].totals_row_label(), Some("l_x0049_"));
        assert_eq!(
            table.columns()[1]
                .calculated_column_formula()
                .expect("calculated formula")
                .text()
                .as_str(),
            "LEN(\"_x0041_\")"
        );
        let Some(crate::TableFilterCriteria::Values(filters)) =
            table.auto_filter().expect("filter").filter_columns()[0].criteria()
        else {
            panic!("value filter");
        };
        assert!(
            matches!(&filters.items()[0], crate::TableFilterItem::Value(Some(value)) if value.as_ref() == "v_x0048_")
        );
    };
    assert_decoded(document.workbook());

    for mut draft in [
        WorkbookDraft::from_document(&document),
        WorkbookDraft::from_snapshot_for_test(document.workbook().clone()),
    ] {
        draft
            .set_cell_value(sheet_id, address("A9"), CellValue::Logical(true))
            .expect("edit");
        let calculation =
            calculate_workbook(draft.workbook(), crate::CalculationOptions::default());
        let output =
            write_xlsx_draft_bytes(&draft, &calculation, RecalculationWriteOptions::default())
                .expect("write");
        let reopened =
            open_xlsx_document_bytes(output.bytes(), OpenOptions::default()).expect("reopen");
        assert_decoded(reopened.workbook());
        let first = reopened.workbook().sheet_by_id(sheet_id).expect("first");
        let CellContent::Formula(length) = cell(first, "A5").content() else {
            panic!("LEN formula");
        };
        assert_eq!(
            length.saved_result(),
            &SavedResult::Present(CellValue::Number(
                crate::FiniteNumber::new(9.0).expect("finite")
            ))
        );
    }
}

#[test]
fn duplicate_sheet_data_is_rejected() {
    let duplicate = SHEET_ONE.replace(
        "</sheetData>",
        "</sheetData><sheetData><row r=\"2\"><c r=\"A2\"><v>1</v></c></row></sheetData>",
    );
    let error = read_xlsx(
        Cursor::new(build_archive(&duplicate, SHARED_STRINGS)),
        ReadOptions::default(),
    )
    .expect_err("duplicate sheet data");
    assert_eq!(error.code(), XlsxErrorCode::InvalidWorksheet);
}

#[test]
fn empty_sheet_with_self_closing_sheet_data_is_read() {
    let empty = r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <dimension ref="A1"/>
  <sheetData/>
</worksheet>"#;
    let snapshot = read_xlsx(
        Cursor::new(build_archive(empty, SHARED_STRINGS)),
        ReadOptions::default(),
    )
    .expect("a workbook with an empty sheet must be readable");
    assert_eq!(
        snapshot.sheet_by_name("First").expect("empty sheet").len(),
        0
    );
    assert_eq!(
        snapshot.sheet_by_name("Second").expect("data sheet").len(),
        1
    );
}

#[test]
fn empty_literal_values_read_as_cells_without_a_value() {
    let sheet = r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData><row r="1">
    <c r="A1"><v/></c>
    <c r="B1" t="n"><v></v></c>
    <c r="C1" t="s"><v/></c>
    <c r="D1" t="b"><v/></c>
    <c r="E1" t="e"><v/></c>
    <c r="F1" t="d"><v/></c>
    <c r="G1" t="str"><v/></c>
    <c r="H1"><v>5</v></c>
  </row></sheetData>
</worksheet>"#;
    let archive = build_archive(sheet, SHARED_STRINGS);
    let snapshot =
        read_xlsx(Cursor::new(archive.clone()), ReadOptions::default()).expect("snapshot read");
    let document = crate::open_xlsx_document_bytes(&archive, crate::OpenOptions::default())
        .expect("document read, which also reads phonetics");
    for (mode, workbook) in [("snapshot", &snapshot), ("document", document.workbook())] {
        let first = workbook.sheet_by_name("First").expect("first");
        for address in ["A1", "B1", "C1", "D1", "E1", "F1"] {
            assert!(
                first
                    .cell(CellAddress::from_a1(address).expect("address"))
                    .is_none_or(|cell| !matches!(cell.content(), CellContent::Literal(_))),
                "{address} in {mode}",
            );
        }
        assert_eq!(
            literal(first, "G1"),
            &CellValue::Text(String::new()),
            "{mode}"
        );
        assert_eq!(number(literal(first, "H1")), 5.0, "{mode}");
    }

    let mut draft = WorkbookDraft::from_document(&document);
    draft
        .set_cell_value(
            SheetId::new(2).expect("second sheet"),
            address("C3"),
            CellValue::Number(crate::FiniteNumber::new(7.0).expect("finite")),
        )
        .expect("edit on the other sheet");
    let edits = crate::write_xlsx_draft_edits_bytes(&draft, crate::WriteOptions::default())
        .expect("minimal write");
    assert_eq!(
        archive_text(&archive, "xl/worksheets/sheet1.xml"),
        archive_text(edits.bytes(), "xl/worksheets/sheet1.xml"),
        "a minimal write keeps the unedited sheet with its empty values",
    );
}

/// The two-sheet workbook with `content_types` and `relationships` in place of its content types
/// and workbook relationships and the `extra` entries after its parts.
fn archive_with_extra_entries(
    content_types: &str,
    relationships: &str,
    extra: &[(&str, &[u8])],
) -> Vec<u8> {
    let mut output = Cursor::new(Vec::new());
    {
        let mut writer = ZipWriter::new(&mut output);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        let parts: [(&str, &[u8]); 8] = [
            ("[Content_Types].xml", content_types.as_bytes()),
            ("_rels/.rels", ROOT_RELATIONSHIPS.as_bytes()),
            ("xl/workbook.xml", WORKBOOK.as_bytes()),
            ("xl/_rels/workbook.xml.rels", relationships.as_bytes()),
            ("xl/styles.xml", STYLES.as_bytes()),
            ("xl/sharedStrings.xml", SHARED_STRINGS.as_bytes()),
            ("xl/worksheets/sheet1.xml", SHEET_ONE.as_bytes()),
            ("xl/worksheets/sheet2.xml", SHEET_TWO.as_bytes()),
        ];
        for (name, contents) in parts.iter().chain(extra) {
            writer.start_file(*name, options).expect("start entry");
            writer.write_all(contents).expect("write entry");
        }
        writer.finish().expect("finish archive");
    }
    output.into_inner()
}

/// Spells every element of `xml` with `prefix` bound to the namespace its default declared.
fn with_prefixed_elements(xml: &str, prefix: &str) -> String {
    xml.replace("</", "\u{0}")
        .replace("<?", "\u{1}")
        .replace('<', &format!("<{prefix}:"))
        .replace('\u{0}', &format!("</{prefix}:"))
        .replace('\u{1}', "<?")
        .replace(" xmlns=\"", &format!(" xmlns:{prefix}=\""))
}

#[test]
fn package_parts_spelling_their_namespaces_with_prefixes_open_and_write() {
    // Producers such as Python's ElementTree write `<ns0:Types xmlns:ns0="…">`; XML Namespaces
    // 1.0 identifies an element by its namespace and local name, whatever its prefix.
    let mut output = Cursor::new(Vec::new());
    {
        let mut writer = ZipWriter::new(&mut output);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        let content_types = with_prefixed_elements(CONTENT_TYPES, "ns0");
        let root_relationships = with_prefixed_elements(ROOT_RELATIONSHIPS, "ns1");
        let workbook = with_prefixed_elements(WORKBOOK, "s");
        let relationships = with_prefixed_elements(WORKBOOK_RELATIONSHIPS, "r");
        for (name, contents) in [
            ("[Content_Types].xml", content_types.as_str()),
            ("_rels/.rels", root_relationships.as_str()),
            ("xl/workbook.xml", workbook.as_str()),
            ("xl/_rels/workbook.xml.rels", relationships.as_str()),
            ("xl/styles.xml", STYLES),
            ("xl/sharedStrings.xml", SHARED_STRINGS),
            ("xl/worksheets/sheet1.xml", SHEET_ONE),
            ("xl/worksheets/sheet2.xml", SHEET_TWO),
        ] {
            writer.start_file(name, options).expect("start entry");
            writer.write_all(contents.as_bytes()).expect("write entry");
        }
        writer.finish().expect("finish archive");
    }
    let archive = output.into_inner();
    let document =
        open_xlsx_document_bytes(&archive, OpenOptions::default()).expect("prefixed package");
    let names = |document: &crate::XlsxDocument| {
        document
            .workbook()
            .sheets()
            .iter()
            .map(|sheet| sheet.name().as_str().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&document), ["Second", "First"]);

    let mut draft = WorkbookDraft::from_document(&document);
    draft
        .add_sheet(crate::SheetName::new("Added").expect("sheet name"))
        .expect("add sheet");
    let edits = crate::write_xlsx_draft_edits_bytes(&draft, crate::WriteOptions::default())
        .expect("minimal write");
    let content_types = archive_text(edits.bytes(), "[Content_Types].xml");
    assert!(
        content_types.contains("<ns0:Override PartName=\"/xl/worksheets/"),
        "{content_types}"
    );
    let relationships = archive_text(edits.bytes(), "xl/_rels/workbook.xml.rels");
    assert!(
        relationships.contains("<r:Relationship Id=\"rIdCellRuneSheet"),
        "{relationships}"
    );
    let reopened = open_xlsx_document_bytes(edits.bytes(), OpenOptions::default()).expect("reopen");
    assert_eq!(names(&reopened), ["Second", "First", "Added"]);
}

/// Styles whose cell formats sit in the branches of an `mc:AlternateContent`, as Hancom Office
/// writes them: `choice` requires the namespace prefix `requires`, and only the fallback gives the
/// second format percent (ID 10) in place of `yyyy-mm-dd` (ID 164).
fn styles_with_alternate_content(requires: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"
            xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"
            xmlns:m="http://schemas.openxmlformats.org/spreadsheetml/2006/main"
            xmlns:x99="urn:example:unknown">
  <numFmts count="1"><numFmt numFmtId="164" formatCode="yyyy-mm-dd"/></numFmts>
  <mc:AlternateContent>
    <mc:Choice Requires="{requires}">
      <cellXfs count="3"><xf numFmtId="0"/><xf numFmtId="164" applyNumberFormat="1"/><xf numFmtId="46" applyNumberFormat="1"/></cellXfs>
    </mc:Choice>
    <mc:Fallback>
      <cellXfs count="3"><xf numFmtId="0"/><xf numFmtId="10" applyNumberFormat="1"/><xf numFmtId="46" applyNumberFormat="1"/></cellXfs>
    </mc:Fallback>
  </mc:AlternateContent>
</styleSheet>"#
    )
}

fn archive_with_styles(styles: &str) -> Vec<u8> {
    archive_with_styles_and_sheet(styles, SHEET_ONE)
}

fn archive_with_workbook(workbook: &str) -> Vec<u8> {
    archive_with_parts(workbook, STYLES, SHEET_ONE)
}

fn archive_with_styles_and_sheet(styles: &str, sheet_one: &str) -> Vec<u8> {
    archive_with_parts(WORKBOOK, styles, sheet_one)
}

fn archive_with_parts(workbook: &str, styles: &str, sheet_one: &str) -> Vec<u8> {
    let mut output = Cursor::new(Vec::new());
    {
        let mut writer = ZipWriter::new(&mut output);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        for (name, contents) in [
            ("[Content_Types].xml", CONTENT_TYPES),
            ("_rels/.rels", ROOT_RELATIONSHIPS),
            ("xl/workbook.xml", workbook),
            ("xl/_rels/workbook.xml.rels", WORKBOOK_RELATIONSHIPS),
            ("xl/styles.xml", styles),
            ("xl/sharedStrings.xml", SHARED_STRINGS),
            ("xl/worksheets/sheet1.xml", sheet_one),
            ("xl/worksheets/sheet2.xml", SHEET_TWO),
        ] {
            writer.start_file(name, options).expect("start entry");
            writer.write_all(contents.as_bytes()).expect("write entry");
        }
        writer.finish().expect("finish archive");
    }
    output.into_inner()
}

#[test]
fn a_style_sheet_without_cell_formats_gives_cells_the_default_style() {
    // Every child of CT_Stylesheet is optional.
    for styles in [
        r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"/>"#,
        r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><numFmts count="0"/></styleSheet>"#,
    ] {
        let sheet = SHEET_ONE
            .replace(r#"<c r="E1" s="1">"#, r#"<c r="E1" s="0">"#)
            .replace(r#"<c r="F1" s="2">"#, r#"<c r="F1">"#);
        let archive = archive_with_styles_and_sheet(styles, &sheet);
        let document = open_xlsx_document_bytes(&archive, OpenOptions::default()).expect(styles);
        let first = document.workbook().sheet_by_name("First").expect("sheet");
        for address in ["E1", "F1", "G1"] {
            assert_eq!(
                cell(first, address).number_format(),
                &NumberFormat::default(),
                "{address}"
            );
        }
        let first = first.id();
        let mut draft = WorkbookDraft::from_document(&document);
        draft
            .set_cell_value(
                first,
                address("G1"),
                CellValue::number(7.0).expect("finite"),
            )
            .expect("value edit");
        let edits = crate::write_xlsx_draft_edits_bytes(&draft, crate::WriteOptions::default())
            .expect("minimal write");
        assert_eq!(archive_text(edits.bytes(), "xl/styles.xml"), styles);
        open_xlsx_document_bytes(edits.bytes(), OpenOptions::default()).expect("reopen");

        let error = read_xlsx_bytes(&archive_with_styles(styles), ReadOptions::default())
            .expect_err("a style index past the cell formats");
        assert_eq!(error.code(), XlsxErrorCode::InvalidStyleIndex);
    }
}

#[test]
fn a_repeated_built_in_name_reads_its_last_definition() {
    // LibreOffice writes a built-in name twice in one scope; Excel 16.115.2 reads the last
    // definition of `_xlnm.Print_Area` and `_xlnm._FilterDatabase` and saves only that one.
    let names = r#"<definedNames>
    <definedName name="_xlnm.Print_Area" localSheetId="0">Second!$A$1:$B$2</definedName>
    <definedName name="_xlnm._FilterDatabase" localSheetId="0" hidden="1">Second!$A$1:$A$2</definedName>
    <definedName name="Rate">0.5</definedName>
    <definedName name="_xlnm.Print_Area" localSheetId="1">First!$A$1:$A$3</definedName>
    <definedName name="_XLNM.Print_Area" localSheetId="0">Second!$C$3:$D$4</definedName>
    <definedName name="_xlnm._FilterDatabase" localSheetId="0" hidden="1">Second!$A$1:$A$9</definedName>
  </definedNames>
  <calcPr"#;
    let workbook = WORKBOOK.replace("<calcPr", names);
    let document =
        open_xlsx_document_bytes(&archive_with_workbook(&workbook), OpenOptions::default())
            .expect("repeated built-in names");
    let read = |workbook: &crate::WorkbookSnapshot| {
        workbook
            .defined_names()
            .iter()
            .map(|name| (name.name().to_owned(), name.formula().as_str().to_owned()))
            .collect::<Vec<_>>()
    };
    let expected = [
        ("Rate", "0.5"),
        ("_xlnm.Print_Area", "First!$A$1:$A$3"),
        ("_XLNM.Print_Area", "Second!$C$3:$D$4"),
        ("_xlnm._FilterDatabase", "Second!$A$1:$A$9"),
    ]
    .map(|(name, formula)| (name.to_owned(), formula.to_owned()));
    assert_eq!(read(document.workbook()), expected);
    let superseded = |workbook: &crate::WorkbookSnapshot| {
        workbook
            .diagnostics()
            .iter()
            .filter(|diagnostic| diagnostic.code().as_str() == "xlsx.defined_name.superseded")
            .count()
    };
    assert_eq!(superseded(document.workbook()), 2);

    let mut draft = WorkbookDraft::from_document(&document);
    draft
        .apply_changes(EditBatch::new([WorkbookChange::rename_defined_name(
            crate::DefinedNameScope::Workbook,
            "Rate",
            "Rate2",
        )]))
        .expect("rename");
    let edits = crate::write_xlsx_draft_edits_bytes(&draft, crate::WriteOptions::default())
        .expect("minimal write");
    let written = archive_text(edits.bytes(), "xl/workbook.xml");
    for (text, count) in [
        ("Second!$C$3:$D$4", 1),
        ("Second!$A$1:$A$9", 1),
        ("First!$A$1:$A$3", 1),
        ("Second!$A$1:$B$2", 0),
        ("Second!$A$1:$A$2", 0),
        (r#"name="Rate2""#, 1),
    ] {
        assert_eq!(written.matches(text).count(), count, "{text}: {written}");
    }
    let reopened = open_xlsx_document_bytes(edits.bytes(), OpenOptions::default()).expect("reopen");
    assert_eq!(superseded(reopened.workbook()), 0);

    let repeated_user_name = WORKBOOK.replace(
        "<calcPr",
        r#"<definedNames><definedName name="Rate">1</definedName><definedName name="RATE">2</definedName></definedNames><calcPr"#,
    );
    read_xlsx_bytes(
        &archive_with_workbook(&repeated_user_name),
        ReadOptions::default(),
    )
    .expect_err("a repeated user name");
}

#[test]
fn styles_read_the_branch_of_alternate_content_they_understand() {
    // ECMA-376 Part 3 and Excel 16.115.2: a choice requiring a namespace the consumer does not
    // understand is skipped for the fallback, and one requiring only understood namespaces wins.
    for (requires, format_id) in [("x99", 10), ("x99 m", 10), ("m", 164), ("mc", 164)] {
        let styles = styles_with_alternate_content(requires);
        let snapshot =
            read_xlsx_bytes(&archive_with_styles(&styles), ReadOptions::default()).expect(requires);
        let first = snapshot.sheet_by_name("First").expect("sheet");
        assert_eq!(
            cell(first, "E1").number_format().id(),
            format_id,
            "{requires}"
        );
        assert_eq!(cell(first, "F1").number_format().id(), 46, "{requires}");
    }
}

#[test]
fn minimal_writes_keep_alternate_content_styles_and_refuse_new_styles_there() {
    let styles = styles_with_alternate_content("x99");
    let archive = archive_with_styles(&styles);
    let document = open_xlsx_document_bytes(&archive, OpenOptions::default()).expect("document");
    let first = document
        .workbook()
        .sheet_by_name("First")
        .expect("sheet")
        .id();

    let mut draft = WorkbookDraft::from_document(&document);
    draft
        .set_cell_value(
            first,
            address("G1"),
            CellValue::number(7.0).expect("finite"),
        )
        .expect("value edit");
    let edits = crate::write_xlsx_draft_edits_bytes(&draft, crate::WriteOptions::default())
        .expect("minimal write");
    assert_eq!(archive_text(edits.bytes(), "xl/styles.xml"), styles);

    let mut draft = WorkbookDraft::from_document(&document);
    draft
        .set_cell_number_format(
            first,
            address("G1"),
            NumberFormat::built_in(9, NumberFormatKind::General).expect("format"),
        )
        .expect("format edit");
    let error = crate::write_xlsx_draft_edits_bytes(&draft, crate::WriteOptions::default())
        .expect_err("new style");
    assert_eq!(error.code(), XlsxWriteErrorCode::UnsupportedPreservation);
}

#[test]
fn entries_and_relationships_the_reader_does_not_follow_do_not_fail_the_read() {
    let relationships = WORKBOOK_RELATIONSHIPS.replace(
        "</Relationships>",
        r#"  <Relationship Id="rId9" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="theme/theme1.xml#part"/>
  <Relationship Id="rId10" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml" Target="../customXml/item:1.xml"/>
  <Relationship Id="rId11" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml" Target="../customXml/item%zz.xml"/>
  <Relationship Id="rId12" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/oleObject" Target="" TargetMode="External"/>
</Relationships>"#,
    );
    let extra: [(&str, &[u8]); 4] = [
        ("docProps/odd:name.xml", b"colon"),
        ("misc/query?.bin", b"question"),
        ("misc/fragment#.bin", b"hash"),
        ("misc/bad%zz.bin", b"escape"),
    ];
    let content_types = CONTENT_TYPES.replace(
        "</Types>",
        r#"  <Override PartName="/docProps/odd:name.xml" ContentType="application/xml"/>
</Types>"#,
    );
    let archive = archive_with_extra_entries(&content_types, &relationships, &extra);
    read_xlsx(Cursor::new(archive.clone()), ReadOptions::default()).expect("snapshot read");
    let document =
        open_xlsx_document_bytes(&archive, OpenOptions::default()).expect("document read");

    let mut draft = WorkbookDraft::from_document(&document);
    draft
        .set_cell_value(
            SheetId::new(2).expect("second sheet"),
            address("C3"),
            CellValue::Number(crate::FiniteNumber::new(7.0).expect("finite")),
        )
        .expect("cell edit");
    let edits = crate::write_xlsx_draft_edits_bytes(&draft, crate::WriteOptions::default())
        .expect("minimal write");
    let mut output = ZipArchive::new(Cursor::new(edits.bytes())).expect("output archive");
    for (name, contents) in extra {
        let mut entry = output.by_name(name).expect("kept entry");
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).expect("entry bytes");
        assert_eq!(bytes, contents, "{name}");
    }
    assert_eq!(
        archive_text(&archive, "xl/_rels/workbook.xml.rels"),
        archive_text(edits.bytes(), "xl/_rels/workbook.xml.rels"),
    );

    // A relationship the reader follows keeps its target rules.
    let broken = WORKBOOK_RELATIONSHIPS.replace(
        r#"Target="worksheets/sheet2.xml""#,
        r#"Target="worksheets/sheet2.xml#part""#,
    );
    let error = read_xlsx(
        Cursor::new(archive_with_extra_entries(CONTENT_TYPES, &broken, &[])),
        ReadOptions::default(),
    )
    .expect_err("a worksheet target with a fragment");
    assert_eq!(error.code(), XlsxErrorCode::InvalidRelationshipTarget);
}

#[test]
fn writes_keep_the_entries_and_overrides_the_reader_skips() {
    // A write that removes content type overrides passes over one naming no part, and entries
    // whose names are empty or only a slash are copied like any other skipped entry.
    let content_types = CONTENT_TYPES.replace(
        "</Types>",
        r#"  <Override PartName="/docProps/odd:name.xml" ContentType="application/xml"/>
</Types>"#,
    );
    let extra: [(&str, &[u8]); 3] = [
        ("docProps/odd:name.xml", b"colon"),
        ("/", b"slash"),
        ("", b"empty"),
    ];
    let archive = archive_with_extra_entries(&content_types, WORKBOOK_RELATIONSHIPS, &extra);
    let document =
        open_xlsx_document_bytes(&archive, OpenOptions::default()).expect("document read");

    let mut draft = WorkbookDraft::from_document(&document);
    draft
        .delete_sheet(SheetId::new(2).expect("second sheet"))
        .expect("sheet deletion");
    let edits = crate::write_xlsx_draft_edits_bytes(&draft, crate::WriteOptions::default())
        .expect("minimal write");
    let content_types = archive_text(edits.bytes(), "[Content_Types].xml");
    assert!(content_types.contains(r#"PartName="/docProps/odd:name.xml""#));
    assert!(!content_types.contains("sheet2.xml"));
    let mut output = ZipArchive::new(Cursor::new(edits.bytes())).expect("output archive");
    for (name, contents) in extra {
        let mut entry = output.by_name(name).expect("kept entry");
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).expect("entry bytes");
        assert_eq!(bytes, contents, "{name}");
    }
}

#[test]
fn template_and_add_in_workbooks_open_and_keep_their_content_type() {
    for (content_type, kind) in [
        (
            "application/vnd.openxmlformats-officedocument.spreadsheetml.template.main+xml",
            crate::XlsxDocumentKind::Xlsx,
        ),
        (
            "application/vnd.ms-excel.template.macroEnabled.main+xml",
            crate::XlsxDocumentKind::Xlsm,
        ),
        (
            "application/vnd.ms-excel.addin.macroEnabled.main+xml",
            crate::XlsxDocumentKind::Xlsm,
        ),
    ] {
        let content_types = CONTENT_TYPES.replace(
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml",
            content_type,
        );
        let archive = archive_with_extra_entries(&content_types, WORKBOOK_RELATIONSHIPS, &[]);
        let document = open_xlsx_document_bytes(&archive, OpenOptions::default())
            .unwrap_or_else(|error| panic!("{content_type}: {error:?}"));
        assert_eq!(document.kind(), kind, "{content_type}");

        let mut draft = WorkbookDraft::from_document(&document);
        draft
            .set_cell_value(
                SheetId::new(2).expect("second sheet"),
                address("C3"),
                CellValue::Number(crate::FiniteNumber::new(7.0).expect("finite")),
            )
            .expect("cell edit");
        let edits = crate::write_xlsx_draft_edits_bytes(&draft, crate::WriteOptions::default())
            .expect("minimal write");
        assert_eq!(
            archive_text(&archive, "[Content_Types].xml"),
            archive_text(edits.bytes(), "[Content_Types].xml"),
            "{content_type}",
        );
    }
}

#[test]
fn part_names_match_regardless_of_ascii_case() {
    // The content type override and the worksheet relationship spell their parts in another case
    // than the archive entries.
    let content_types = CONTENT_TYPES.replace("/xl/workbook.xml", "/XL/Workbook.xml");
    let relationships =
        WORKBOOK_RELATIONSHIPS.replace("worksheets/sheet2.xml", "Worksheets/Sheet2.XML");
    let archive = archive_with_extra_entries(&content_types, &relationships, &[]);
    let document = open_xlsx_document_bytes(&archive, OpenOptions::default())
        .expect("parts matched regardless of case");
    assert_eq!(document.workbook().sheets().len(), 2);
    let mut draft = WorkbookDraft::from_document(&document);
    draft
        .set_cell_value(
            SheetId::new(2).expect("second sheet"),
            address("C3"),
            CellValue::Number(crate::FiniteNumber::new(7.0).expect("finite")),
        )
        .expect("cell edit");
    let edits = crate::write_xlsx_draft_edits_bytes(&draft, crate::WriteOptions::default())
        .expect("minimal write");
    // The edited worksheet keeps the archive's spelling.
    assert!(archive_text(edits.bytes(), "xl/worksheets/sheet2.xml").contains("C3"));

    let error = read_xlsx(
        Cursor::new(archive_with_extra_entries(
            CONTENT_TYPES,
            WORKBOOK_RELATIONSHIPS,
            &[("XL/Styles.xml", STYLES.as_bytes())],
        )),
        ReadOptions::default(),
    )
    .expect_err("two entries naming one part");
    assert_eq!(error.code(), XlsxErrorCode::DuplicatePart);
}

#[test]
fn hiding_the_active_sheet_activates_the_next_visible_sheet() {
    // Both tabs visible and no `bookViews`, so the first tab, `Second`, is active.
    let workbook = WORKBOOK.replace(r#" state="hidden""#, "");
    let archive = build_table_archive_with_workbook(&workbook, SHEET_ONE, &[]);
    let document = open_xlsx_document_bytes(&archive, OpenOptions::default()).expect("document");
    let mut draft = WorkbookDraft::from_document(&document);
    draft
        .set_sheet_visibility(
            SheetId::new(2).expect("second sheet"),
            SheetVisibility::Hidden,
        )
        .expect("hide the active sheet");
    let edits = crate::write_xlsx_draft_edits_bytes(&draft, crate::WriteOptions::default())
        .expect("minimal write");
    let written = archive_text(edits.bytes(), "xl/workbook.xml");
    assert!(
        written.contains(r#"<workbookView activeTab="1"/>"#),
        "{written}"
    );
}

#[test]
fn hiding_the_active_sheet_moves_the_tab_selection_as_excel_saves_it() {
    // As Mac Excel 16.115.2 saves four tabs with B active, then hides B: `activeTab` names C, B's
    // view loses `tabSelected`, and C's gains it. A hidden tab left selected is grouped with C.
    let tab_names = ["A", "B", "C", "D"];
    let workbook = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <bookViews><workbookView xWindow="0" activeTab="1"/></bookViews>
  <sheets>{}</sheets>
</workbook>"#,
        (1..=4)
            .map(|index| format!(
                r#"<sheet name="{}" sheetId="{index}" r:id="rId{index}"/>"#,
                tab_names[index - 1]
            ))
            .collect::<String>()
    );
    let relationships = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{}<Relationship Id="rId9" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#,
        (1..=4)
            .map(|index| format!(
                r#"<Relationship Id="rId{index}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet{index}.xml"/>"#
            ))
            .collect::<String>()
    );
    let content_types = CONTENT_TYPES.replace(
        "</Types>",
        r#"<Override PartName="/xl/worksheets/sheet3.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/worksheets/sheet4.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#,
    );
    let viewed = |selected: bool| {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><dimension ref="A1"/><sheetViews><sheetView {}workbookViewId="0"/></sheetViews><sheetData/></worksheet>"#,
            if selected { r#"tabSelected="1" "# } else { "" }
        )
    };
    let unviewed = r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><dimension ref="A1"/><sheetData/></worksheet>"#;
    let (sheet1, sheet2, sheet4) = (viewed(false), viewed(true), viewed(false));
    let mut output = Cursor::new(Vec::new());
    {
        let mut writer = ZipWriter::new(&mut output);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        for (name, contents) in [
            ("[Content_Types].xml", content_types.as_str()),
            ("_rels/.rels", ROOT_RELATIONSHIPS),
            ("xl/workbook.xml", workbook.as_str()),
            ("xl/_rels/workbook.xml.rels", relationships.as_str()),
            ("xl/styles.xml", STYLES),
            ("xl/worksheets/sheet1.xml", sheet1.as_str()),
            ("xl/worksheets/sheet2.xml", sheet2.as_str()),
            ("xl/worksheets/sheet3.xml", unviewed),
            ("xl/worksheets/sheet4.xml", sheet4.as_str()),
        ] {
            writer.start_file(name, options).expect("start entry");
            writer.write_all(contents.as_bytes()).expect("write entry");
        }
        writer.finish().expect("finish archive");
    }
    let archive = output.into_inner();
    let document = open_xlsx_document_bytes(&archive, OpenOptions::default()).expect("document");
    let mut draft = WorkbookDraft::from_document(&document);
    draft
        .set_sheet_visibility(SheetId::new(2).expect("B"), SheetVisibility::Hidden)
        .expect("hide the active sheet");
    let edits = crate::write_xlsx_draft_edits_bytes(&draft, crate::WriteOptions::default())
        .expect("minimal write");
    assert!(archive_text(edits.bytes(), "xl/workbook.xml").contains(r#"activeTab="2""#));
    let selected = |part: &str| archive_text(edits.bytes(), part).contains(r#"tabSelected="1""#);
    assert!(
        !selected("xl/worksheets/sheet2.xml"),
        "the hidden tab is unselected"
    );
    assert!(
        selected("xl/worksheets/sheet3.xml"),
        "the activated tab is selected"
    );
    assert!(
        archive_text(edits.bytes(), "xl/worksheets/sheet3.xml").contains(
            r#"<dimension ref="A1"/><sheetViews><sheetView tabSelected="1" workbookViewId="0"/></sheetViews><sheetData/>"#
        )
    );
    assert_eq!(
        archive_text(&archive, "xl/worksheets/sheet4.xml"),
        archive_text(edits.bytes(), "xl/worksheets/sheet4.xml"),
    );
}

#[test]
fn duplicate_self_closing_sheet_data_is_rejected() {
    for worksheet in [
        r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData/>
  <sheetData/>
</worksheet>"#,
        r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData></sheetData>
  <sheetData/>
</worksheet>"#,
    ] {
        let error = read_xlsx(
            Cursor::new(build_archive(worksheet, SHARED_STRINGS)),
            ReadOptions::default(),
        )
        .expect_err("duplicate sheet data");
        assert_eq!(error.code(), XlsxErrorCode::InvalidWorksheet);
    }
}

#[test]
fn document_mode_accepts_explicit_zero_frozen_pane_splits() {
    let with_pane = |pane: &str| {
        SHEET_ONE.replace(
            "<sheetData>",
            &format!(r#"<sheetViews><sheetView workbookViewId="0">{pane}</sheetView></sheetViews><sheetData>"#),
        )
    };
    for (pane, rows, columns) in [
        (
            r#"<pane xSplit="0" ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/>"#,
            1,
            0,
        ),
        (
            r#"<pane xSplit="1" ySplit="0" topLeftCell="B1" activePane="topRight" state="frozen"/>"#,
            0,
            1,
        ),
    ] {
        let document = open_xlsx_document_bytes(
            &build_archive(&with_pane(pane), SHARED_STRINGS),
            OpenOptions::default(),
        )
        .expect("explicit zero split");
        let frozen = document
            .presentation()
            .frozen_pane(SheetId::new(1).expect("sheet"))
            .expect("frozen pane");
        assert_eq!(
            (frozen.frozen_rows(), frozen.frozen_columns()),
            (rows, columns)
        );
    }
    for malformed in [
        r#"<pane xSplit="0" ySplit="0" state="frozen"/>"#,
        r#"<pane xSplit="-1" ySplit="1" topLeftCell="A2" state="frozen"/>"#,
    ] {
        let document = open_xlsx_document_bytes(
            &build_archive(&with_pane(malformed), SHARED_STRINGS),
            OpenOptions::default(),
        )
        .expect("a malformed pane opens unmodeled");
        assert_unmodeled_pane(&document);
    }
}

fn assert_unmodeled_pane(document: &crate::XlsxDocument) {
    assert_eq!(
        document
            .presentation()
            .frozen_pane(SheetId::new(1).expect("sheet")),
        None
    );
    assert!(
        document
            .presentation()
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code().as_str() == "xlsx.pane.invalid")
    );
}

#[test]
fn document_mode_captures_frozen_panes_while_snapshot_mode_ignores_them() {
    let sheet = SHEET_ONE.replace(
        "<sheetData>",
        r#"<sheetViews><sheetView workbookViewId="0"><pane xSplit="3" ySplit="1" topLeftCell="D2" activePane="bottomRight" state="frozen"/></sheetView></sheetViews><sheetData>"#,
    );
    let archive = build_archive(&sheet, SHARED_STRINGS);
    let snapshot = read_xlsx_bytes(&archive, ReadOptions::default()).expect("snapshot");
    assert_eq!(snapshot.sheet_by_name("First").expect("sheet").len(), 8);

    let document =
        open_xlsx_document_bytes(&archive, OpenOptions::default()).expect("document mode");
    let pane = document
        .presentation()
        .frozen_pane(SheetId::new(1).expect("sheet"))
        .expect("frozen pane");
    assert_eq!(pane.frozen_rows(), 1);
    assert_eq!(pane.frozen_columns(), 3);

    let scrolled = sheet.replace("topLeftCell=\"D2\"", "topLeftCell=\"D23\"");
    let scrolled_archive = build_archive(&scrolled, SHARED_STRINGS);
    let scrolled_document =
        open_xlsx_document_bytes(&scrolled_archive, OpenOptions::default()).expect("scrolled pane");
    assert_eq!(
        scrolled_document
            .presentation()
            .frozen_pane(SheetId::new(1).expect("sheet")),
        Some(pane)
    );

    let omitted = sheet.replace(r#" topLeftCell="D2""#, "");
    open_xlsx_document_bytes(
        &build_archive(&omitted, SHARED_STRINGS),
        OpenOptions::default(),
    )
    .expect("optional top-left cell");

    let malformed = sheet.replace("topLeftCell=\"D2\"", "topLeftCell=\"C2\"");
    let malformed_archive = build_archive(&malformed, SHARED_STRINGS);
    read_xlsx_bytes(&malformed_archive, ReadOptions::default())
        .expect("snapshot ignores presentation-only inconsistency");
    let document = open_xlsx_document_bytes(&malformed_archive, OpenOptions::default())
        .expect("a document open leaves an inconsistent pane unmodeled");
    assert_unmodeled_pane(&document);
}

#[test]
fn document_writer_clears_frozen_pane_without_dropping_view_siblings() {
    let sheet = SHEET_ONE.replace(
        "<sheetData>",
        r#"<sheetViews><sheetView workbookViewId="0" showGridLines="0"><pane xSplit="3" ySplit="1" topLeftCell="D2" activePane="bottomRight" state="frozen"/><selection pane="bottomRight" activeCell="D2" sqref="D2"/></sheetView></sheetViews><sheetData>"#,
    );
    let source = build_archive(&sheet, SHARED_STRINGS);
    let document =
        open_xlsx_document_bytes(&source, OpenOptions::default()).expect("source document");
    let sheet_id = SheetId::new(1).expect("sheet");
    let mut draft = WorkbookDraft::from_document(&document);
    let semantic_revision = draft.semantic_revision();
    draft.clear_frozen_pane(sheet_id).expect("clear pane");
    assert_eq!(draft.semantic_revision(), semantic_revision);
    let calculation = calculate_workbook(draft.workbook(), crate::CalculationOptions::default());
    let output = write_xlsx_draft_bytes(&draft, &calculation, RecalculationWriteOptions::default())
        .expect("write");
    let reopened =
        open_xlsx_document_bytes(output.bytes(), OpenOptions::default()).expect("reopen");
    assert_eq!(reopened.presentation().frozen_pane(sheet_id), None);

    let worksheet = archive_text(output.bytes(), "xl/worksheets/sheet1.xml");
    assert!(worksheet.contains(r#"showGridLines="0""#), "{worksheet}");
    assert!(worksheet.contains(r#"activeCell="D2""#), "{worksheet}");
    assert!(!worksheet.contains("<pane"), "{worksheet}");
    assert!(!worksheet.contains(r#"selection pane="#), "{worksheet}");
}

#[test]
fn document_mode_reads_shared_and_inline_phonetics_without_changing_base_text() {
    let shared_strings = r#"<?xml version="1.0" encoding="UTF-8"?>
<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="1" uniqueCount="1">
  <si><t>明日😀</t><rPh sb="0" eb="2"><t>あした</t></rPh><phoneticPr fontId="4" type="Hiragana" alignment="center"/></si>
</sst>"#;
    let sheet = r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <cols><col min="1" max="2" phonetic="1"/></cols>
  <phoneticPr fontId="0" type="noConversion" alignment="left"/>
  <sheetData><row r="1" ph="0">
    <c r="A1" t="s" ph="1"><v>0</v></c>
    <c r="B1" t="inlineStr"><is><t>学校</t><rPh sb="0" eb="2"><t>がっこう</t></rPh><phoneticPr fontId="0"/></is></c>
  </row></sheetData>
</worksheet>"#;
    let archive = build_archive(sheet, shared_strings);
    let snapshot = read_xlsx_bytes(&archive, ReadOptions::default()).expect("snapshot");
    let first = snapshot.sheet_by_name("First").expect("first");
    assert_eq!(literal(first, "A1"), &CellValue::Text("明日😀".into()));
    assert_eq!(literal(first, "B1"), &CellValue::Text("学校".into()));

    let document =
        open_xlsx_document_bytes(&archive, OpenOptions::default()).expect("document mode");
    let sheet_id = SheetId::new(1).expect("sheet");
    let shared = document
        .presentation()
        .cell_phonetics(sheet_id, address("A1"))
        .expect("shared phonetics");
    assert_eq!(shared.runs().len(), 1);
    assert_eq!(shared.runs()[0].text(), "あした");
    assert_eq!(shared.runs()[0].base_range().start_utf16(), 0);
    assert_eq!(shared.runs()[0].base_range().end_utf16(), 2);
    let properties = shared.properties().expect("properties");
    assert_eq!(properties.font_id(), 4);
    assert_eq!(properties.effective_font_id(), 0);
    assert_eq!(properties.phonetic_type(), Some(PhoneticType::Hiragana));
    assert_eq!(properties.alignment(), Some(PhoneticAlignment::Center));
    assert_eq!(shared.explicit_cell_visibility(), Some(true));
    assert_eq!(shared.explicit_row_visibility(), Some(false));
    assert_eq!(shared.explicit_column_visibility(), Some(true));
    assert!(shared.effective_visibility());

    let inline = document
        .presentation()
        .cell_phonetics(sheet_id, address("B1"))
        .expect("inline phonetics");
    assert_eq!(inline.runs()[0].text(), "がっこう");
    assert!(!inline.effective_visibility());
    assert_eq!(
        document
            .presentation()
            .worksheet_phonetic_properties(sheet_id)
            .expect("worksheet properties")
            .phonetic_type(),
        Some(PhoneticType::NoConversion)
    );
}

#[test]
fn phonetic_validation_and_reference_limits_are_document_only() {
    let invalid = r#"<?xml version="1.0" encoding="UTF-8"?>
<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="1" uniqueCount="1">
  <si><t>A</t><rPh sb="0" eb="2"><t>えー</t></rPh></si>
</sst>"#;
    let archive = build_archive(SHEET_ONE, invalid);
    read_xlsx_bytes(&archive, ReadOptions::default()).expect("snapshot ignores invalid range");
    let error = open_xlsx_document_bytes(&archive, OpenOptions::default())
        .expect_err("document validates range");
    assert_eq!(error.code(), XlsxErrorCode::InvalidPhoneticMetadata);

    let annotated = r#"<?xml version="1.0" encoding="UTF-8"?>
<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="2" uniqueCount="1">
  <si><t>A</t><rPh sb="0" eb="1"><t>えー</t></rPh></si>
</sst>"#;
    let limits = ReadLimits::default()
        .with_max_annotated_cells(1)
        .expect("limit");
    let error = open_xlsx_document_bytes(
        &build_archive(SHEET_ONE, annotated),
        OpenOptions::new(ReadOptions::new(limits)),
    )
    .expect_err("two sheets reference the same annotated shared item");
    assert_eq!(error.code(), XlsxErrorCode::TooManyAnnotatedCells);
    assert_eq!(error.observed(), Some(2));

    let shared_once_limits = ReadLimits::default()
        .with_max_total_phonetic_runs(1)
        .expect("limit");
    open_xlsx_document_bytes(
        &build_archive(SHEET_ONE, annotated),
        OpenOptions::new(ReadOptions::new(shared_once_limits)),
    )
    .expect("shared annotation storage is charged once");
}

#[test]
fn phonetic_run_limits_report_which_limit_and_the_count_that_exceeded_it() {
    let shared_strings = r#"<?xml version="1.0" encoding="UTF-8"?>
<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="2" uniqueCount="2">
  <si><t>AB</t><rPh sb="0" eb="1"><t>a</t></rPh><rPh sb="1" eb="2"><t>b</t></rPh></si>
  <si><t>C</t><rPh sb="0" eb="1"><t>c</t></rPh></si>
</sst>"#;
    let archive = build_archive(SHEET_ONE, shared_strings);
    let open_with = |limits: ReadLimits| {
        open_xlsx_document_bytes(&archive, OpenOptions::new(ReadOptions::new(limits)))
    };

    let limits = ReadLimits::default()
        .with_max_phonetic_runs_per_item(1)
        .expect("per-item run limit");
    let error = open_with(limits).expect_err("second run of the first item");
    assert_eq!(error.code(), XlsxErrorCode::TooManyPhoneticRuns);
    assert_eq!(error.observed(), Some(2));
    assert_eq!(
        error.phonetic_run_limit(),
        Some(PhoneticRunLimitKind::PerItem)
    );

    let limits = ReadLimits::default()
        .with_max_total_phonetic_runs(2)
        .expect("total run limit");
    let error = open_with(limits).expect_err("run of the second item");
    assert_eq!(error.code(), XlsxErrorCode::TooManyPhoneticRuns);
    assert_eq!(error.observed(), Some(3));
    assert_eq!(
        error.phonetic_run_limit(),
        Some(PhoneticRunLimitKind::Total)
    );

    let nested = r#"<?xml version="1.0" encoding="UTF-8"?>
<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="2" uniqueCount="1">
  <si><t>AB</t><rPh sb="0" eb="1"><t>a</t><rPh sb="1" eb="2"/></rPh></si>
</sst>"#;
    let error = open_xlsx_document_bytes(&build_archive(SHEET_ONE, nested), OpenOptions::default())
        .expect_err("a run inside another run");
    assert_eq!(error.code(), XlsxErrorCode::TooManyPhoneticRuns);
    assert_eq!(error.observed(), None);
    assert_eq!(error.phonetic_run_limit(), None);
}

#[test]
fn overlapping_source_runs_are_preserved_with_a_diagnostic() {
    let shared = r#"<?xml version="1.0" encoding="UTF-8"?>
<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="2" uniqueCount="1">
  <si><t>ABC</t><rPh sb="0" eb="2"><t>first</t></rPh><rPh sb="1" eb="3"><t>second</t></rPh></si>
</sst>"#;
    let document =
        open_xlsx_document_bytes(&build_archive(SHEET_ONE, shared), OpenOptions::default())
            .expect("overlap is a compatibility diagnostic");
    let phonetics = document
        .presentation()
        .cell_phonetics(SheetId::new(1).expect("sheet"), address("A1"))
        .expect("phonetics");
    assert_eq!(phonetics.runs()[0].text(), "first");
    assert_eq!(phonetics.runs()[1].text(), "second");
    assert!(
        document
            .presentation()
            .diagnostics()
            .iter()
            .any(|diagnostic| { diagnostic.code().as_str() == "xlsx.phonetic.overlap" })
    );
}

#[test]
fn document_writer_de_shares_one_edited_phonetic_cell() {
    let shared = r#"<?xml version="1.0" encoding="UTF-8"?>
<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="2" uniqueCount="1">
  <si><t>明日</t><rPh sb="0" eb="2"><t>あした</t></rPh><phoneticPr fontId="0"/></si>
</sst>"#;
    let source = build_archive(SHEET_ONE, shared);
    let document =
        open_xlsx_document_bytes(&source, OpenOptions::default()).expect("source document");
    let first_sheet = SheetId::new(1).expect("sheet");
    let second_sheet = SheetId::new(2).expect("sheet");
    let mut draft = WorkbookDraft::from_document(&document);
    draft
        .set_phonetics(
            first_sheet,
            address("A1"),
            vec![
                PhoneticRun::new(PhoneticTextRange::new(0, 1).expect("range"), "あ").expect("run"),
                PhoneticRun::new(PhoneticTextRange::new(1, 2).expect("range"), "す").expect("run"),
            ],
            PhoneticWriteOptions::show(),
        )
        .expect("edit one cell");
    let calculation = calculate_workbook(draft.workbook(), crate::CalculationOptions::default());
    let output = write_xlsx_draft_bytes(&draft, &calculation, RecalculationWriteOptions::default())
        .expect("write");
    let reopened =
        open_xlsx_document_bytes(output.bytes(), OpenOptions::default()).expect("reopen");

    let edited = reopened
        .presentation()
        .cell_phonetics(first_sheet, address("A1"))
        .expect("edited");
    assert_eq!(
        edited
            .runs()
            .iter()
            .map(|run| run.text())
            .collect::<Vec<_>>(),
        vec!["あ", "す"]
    );
    let untouched = reopened
        .presentation()
        .cell_phonetics(second_sheet, address("A2"))
        .expect("untouched alias");
    assert_eq!(untouched.runs()[0].text(), "あした");
}

#[test]
fn document_writer_rejects_phonetic_edits_that_would_flatten_rich_text() {
    let source = build_archive(SHEET_ONE, SHARED_STRINGS);
    let document =
        open_xlsx_document_bytes(&source, OpenOptions::default()).expect("source document");
    let sheet_id = SheetId::new(1).expect("sheet");
    let mut draft = WorkbookDraft::from_document(&document);
    draft
        .set_phonetics(
            sheet_id,
            address("A1"),
            vec![
                PhoneticRun::new(PhoneticTextRange::new(0, 5).expect("range"), "hello")
                    .expect("run"),
            ],
            PhoneticWriteOptions::show(),
        )
        .expect("typed edit");
    let calculation = calculate_workbook(draft.workbook(), crate::CalculationOptions::default());
    let error = write_xlsx_draft_bytes(&draft, &calculation, RecalculationWriteOptions::default())
        .expect_err("rich text must not be flattened");
    assert_eq!(error.code(), XlsxWriteErrorCode::UnsupportedPreservation);
}

#[test]
fn reads_merged_ranges_sorted_by_top_left_address() {
    let sheet = SHEET_ONE.replace(
        "</worksheet>",
        r#"<mergeCells count="3"><mergeCell ref="D5:E6"/><mergeCell ref="A10:C12"/><mergeCell ref="A2:B3"/></mergeCells></worksheet>"#,
    );
    let archive = build_archive(&sheet, SHARED_STRINGS);
    let snapshot =
        read_xlsx(Cursor::new(archive), ReadOptions::default()).expect("merged workbook");
    let first = snapshot.sheet_by_name("First").expect("sheet");
    let ranges: Vec<String> = first
        .merged_ranges()
        .iter()
        .map(|range| format!("{}:{}", range.start(), range.end()))
        .collect();
    assert_eq!(ranges, vec!["A2:B3", "D5:E6", "A10:C12"]);
    assert!(
        snapshot
            .diagnostics()
            .iter()
            .all(|diagnostic| !diagnostic.code().as_str().starts_with("xlsx.merged_range")),
        "valid merges must not produce diagnostics"
    );
    let second = snapshot.sheet_by_name("Second").expect("sheet");
    assert!(second.merged_ranges().is_empty());
}

#[test]
fn merged_range_problems_become_diagnostics_and_are_dropped() {
    let sheet = SHEET_ONE.replace(
        "</worksheet>",
        r#"<mergeCells><mergeCell ref="B2:A1"/><mergeCell ref="NOPE"/><mergeCell ref="C3:C3"/><mergeCell ref="D4"/><mergeCell ref="A1:B2"/><mergeCell ref="B2:C3"/></mergeCells></worksheet>"#,
    );
    let archive = build_archive(&sheet, SHARED_STRINGS);
    let snapshot =
        read_xlsx(Cursor::new(archive), ReadOptions::default()).expect("read must succeed");
    let first = snapshot.sheet_by_name("First").expect("sheet");
    let ranges: Vec<String> = first
        .merged_ranges()
        .iter()
        .map(|range| format!("{}:{}", range.start(), range.end()))
        .collect();
    assert_eq!(ranges, vec!["A1:B2"]);
    let codes: Vec<&str> = snapshot
        .diagnostics()
        .iter()
        .filter(|diagnostic| diagnostic.code().as_str().starts_with("xlsx.merged_range"))
        .map(|diagnostic| diagnostic.code().as_str())
        .collect();
    assert_eq!(
        codes,
        vec![
            "xlsx.merged_range.invalid",
            "xlsx.merged_range.invalid",
            "xlsx.merged_range.single_cell",
            "xlsx.merged_range.single_cell",
            "xlsx.merged_range.overlap",
        ]
    );
}

#[test]
fn merged_range_sweep_keeps_row_disjoint_and_column_disjoint_ranges() {
    let sheet = SHEET_ONE.replace(
        "</worksheet>",
        r#"<mergeCells><mergeCell ref="A1:A5"/><mergeCell ref="B1:B5"/><mergeCell ref="A3:B3"/><mergeCell ref="A6:B6"/><mergeCell ref="C1:D2"/></mergeCells></worksheet>"#,
    );
    let archive = build_archive(&sheet, SHARED_STRINGS);
    let snapshot = read_xlsx(Cursor::new(archive), ReadOptions::default()).expect("read");
    let first = snapshot.sheet_by_name("First").expect("sheet");
    let ranges: Vec<String> = first
        .merged_ranges()
        .iter()
        .map(|range| format!("{}:{}", range.start(), range.end()))
        .collect();
    assert_eq!(ranges, vec!["A1:A5", "B1:B5", "C1:D2", "A6:B6"]);
    let overlap_count = snapshot
        .diagnostics()
        .iter()
        .filter(|diagnostic| diagnostic.code().as_str() == "xlsx.merged_range.overlap")
        .count();
    assert_eq!(overlap_count, 1, "only A3:B3 overlaps a kept range");
}

#[test]
fn merged_range_budget_fails_the_read_with_a_dedicated_code() {
    let sheet = SHEET_ONE.replace(
        "</worksheet>",
        r#"<mergeCells><mergeCell ref="A1:B2"/><mergeCell ref="NOPE"/><mergeCell ref="D1:E2"/></mergeCells></worksheet>"#,
    );
    let archive = build_archive(&sheet, SHARED_STRINGS);
    let limits = ReadLimits::default()
        .with_max_merged_ranges(2)
        .expect("limit");
    let error = read_xlsx(Cursor::new(archive), ReadOptions::new(limits))
        .expect_err("third declaration must exceed the budget");
    assert_eq!(error.code(), XlsxErrorCode::TooManyMergedRanges);
    assert_eq!(error.observed(), Some(3));
}

#[test]
fn merged_range_budget_accumulates_across_worksheets_and_admits_the_exact_limit() {
    let sheet_one = SHEET_ONE.replace(
        "</worksheet>",
        r#"<mergeCells><mergeCell ref="A1:B2"/><mergeCell ref="D1:E2"/></mergeCells></worksheet>"#,
    );
    let sheet_two = SHEET_TWO.replace(
        "</worksheet>",
        r#"<mergeCells><mergeCell ref="A5:B6"/></mergeCells></worksheet>"#,
    );
    let archive = build_archive_with_sheets(&sheet_one, &sheet_two, SHARED_STRINGS);
    let at_limit = ReadLimits::default()
        .with_max_merged_ranges(3)
        .expect("limit");
    let snapshot = read_xlsx(Cursor::new(archive.clone()), ReadOptions::new(at_limit))
        .expect("three declarations fit a limit of three");
    assert_eq!(
        snapshot
            .sheet_by_name("Second")
            .expect("sheet")
            .merged_ranges()
            .len(),
        1
    );
    let below = ReadLimits::default()
        .with_max_merged_ranges(2)
        .expect("limit");
    let error = read_xlsx(Cursor::new(archive), ReadOptions::new(below))
        .expect_err("the second sheet's declaration must exceed the workbook budget");
    assert_eq!(error.code(), XlsxErrorCode::TooManyMergedRanges);
}

#[test]
fn duplicate_merge_cells_elements_fail_the_read() {
    let sheet = SHEET_ONE.replace(
        "</worksheet>",
        r#"<mergeCells><mergeCell ref="A1:B2"/></mergeCells><mergeCells><mergeCell ref="D1:E2"/></mergeCells></worksheet>"#,
    );
    let archive = build_archive(&sheet, SHARED_STRINGS);
    let error = read_xlsx(Cursor::new(archive), ReadOptions::default())
        .expect_err("duplicate mergeCells elements are structurally invalid");
    assert_eq!(error.code(), XlsxErrorCode::InvalidWorksheet);
}

#[test]
fn reads_the_sheet_level_auto_filter_range_and_filter_columns() {
    let sheet = SHEET_ONE.replace(
        "</worksheet>",
        r#"<autoFilter ref="A1:I1"><filterColumn colId="3"><filters><filter val="x"/></filters></filterColumn><filterColumn colId="0" hiddenButton="1"/></autoFilter></worksheet>"#,
    );
    let archive = build_archive(&sheet, SHARED_STRINGS);
    let snapshot = read_xlsx(Cursor::new(archive), ReadOptions::default()).expect("read");
    let filter = snapshot
        .sheet_by_name("First")
        .and_then(|sheet| sheet.auto_filter())
        .expect("sheet auto-filter");
    assert_eq!(
        format!("{}:{}", filter.range().start(), filter.range().end()),
        "A1:I1"
    );
    assert_eq!(filter.filter_column_ids(), [3, 0]);
    let second = snapshot.sheet_by_name("Second").expect("sheet");
    assert!(second.auto_filter().is_none());

    for malformed in [
        r#"<autoFilter/>"#,
        r#"<autoFilter ref="NOPE"/>"#,
        r#"<autoFilter ref="A1:B1"><filterColumn colId="2"/></autoFilter>"#,
        r#"<autoFilter ref="A1:B1"><filterColumn colId="1"/><filterColumn colId="1"/></autoFilter>"#,
        r#"<autoFilter ref="A1:B1"><filterColumn/></autoFilter>"#,
        r#"<autoFilter ref="A1:B1"/><autoFilter ref="A1:C1"/>"#,
    ] {
        let sheet = SHEET_ONE.replace("</worksheet>", &format!("{malformed}</worksheet>"));
        let archive = build_archive(&sheet, SHARED_STRINGS);
        let snapshot = read_xlsx(Cursor::new(archive), ReadOptions::default())
            .expect("a malformed auto-filter does not fail the read");
        let first = snapshot.sheet_by_name("First").expect("sheet");
        assert!(first.auto_filter().is_none(), "{malformed}");
    }
}

#[test]
fn reads_which_auto_filter_columns_declare_a_filter_condition() {
    let sheet = SHEET_ONE.replace(
        "</worksheet>",
        r#"<autoFilter ref="A1:I1"><filterColumn colId="3"><filters><filter val="x"/></filters></filterColumn><filterColumn colId="0" hiddenButton="1"/><filterColumn colId="5"><top10 val="2"/></filterColumn><filterColumn colId="6"><customFilters><customFilter operator="greaterThan" val="1"/></customFilters></filterColumn></autoFilter></worksheet>"#,
    );
    let archive = build_archive(&sheet, SHARED_STRINGS);
    let snapshot = read_xlsx(Cursor::new(archive), ReadOptions::default()).expect("read");
    let filter = snapshot
        .sheet_by_name("First")
        .and_then(|sheet| sheet.auto_filter())
        .expect("sheet auto-filter");
    assert_eq!(filter.filter_column_ids(), [3, 0, 5, 6]);
    assert_eq!(filter.filtered_column_ids(), [3, 5, 6]);

    let buttons_only = SHEET_ONE.replace(
        "</worksheet>",
        r#"<autoFilter ref="A1:I1"><filterColumn colId="1" showButton="0"/></autoFilter></worksheet>"#,
    );
    let archive = build_archive(&buttons_only, SHARED_STRINGS);
    let snapshot = read_xlsx(Cursor::new(archive), ReadOptions::default()).expect("read");
    let filter = snapshot
        .sheet_by_name("First")
        .and_then(|sheet| sheet.auto_filter())
        .expect("sheet auto-filter");
    assert!(filter.filtered_column_ids().is_empty());
}

#[test]
fn reads_hidden_rows_with_and_without_cells() {
    use crate::Row;

    let sheet = r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>
    <row r="1"><c r="A1"><v>1</v></c></row>
    <row r="2" hidden="1"><c r="A2"><v>2</v></c></row>
    <row r="3" hidden="true"/>
    <row r="4" hidden="0"><c r="A4"><v>4</v></c></row>
    <row r="6" hidden="1" customHeight="1" ht="0"/>
    <row r="7" hidden="maybe"/>
  </sheetData>
</worksheet>"#;
    let archive = build_archive(sheet, SHARED_STRINGS);
    let snapshot = read_xlsx(Cursor::new(archive.clone()), ReadOptions::default()).expect("read");
    let first = snapshot.sheet_by_name("First").expect("sheet");
    let rows = |rows: &[u32]| {
        rows.iter()
            .map(|row| Row::new(*row).expect("valid row"))
            .collect::<Vec<_>>()
    };
    assert_eq!(first.hidden_rows(), rows(&[2, 3, 6]));
    assert!(first.is_row_hidden(Row::new(2).expect("valid row")));
    assert!(!first.is_row_hidden(Row::new(4).expect("valid row")));
    let second = snapshot.sheet_by_name("Second").expect("sheet");
    assert!(second.hidden_rows().is_empty());
    let shown = read_xlsx(
        Cursor::new(build_archive(
            &sheet
                .replace(" hidden=\"1\"", "")
                .replace(" hidden=\"true\"", ""),
            SHARED_STRINGS,
        )),
        ReadOptions::default(),
    )
    .expect("read");
    assert_ne!(
        snapshot.fingerprint(),
        shown.fingerprint(),
        "hidden rows are part of the workbook's semantic content"
    );

    // An edit inside a hidden row keeps the row hidden in the written document.
    let document =
        crate::open_xlsx_document_bytes(&archive, crate::OpenOptions::default()).expect("document");
    let sheet_id = first.id();
    let mut draft = crate::WorkbookDraft::from_document(&document);
    draft
        .apply_changes(crate::EditBatch::new([
            crate::WorkbookChange::set_cell_value(
                sheet_id,
                crate::CellAddress::from_a1("B2").expect("valid address"),
                crate::CellValue::number(7.0).expect("finite number"),
            ),
        ]))
        .expect("edit inside a hidden row");
    let calculation =
        crate::calculate_workbook(draft.workbook(), crate::CalculationOptions::default());
    let written = crate::write_xlsx_draft_bytes(
        &draft,
        &calculation,
        crate::RecalculationWriteOptions::default(),
    )
    .expect("document write");
    let reopened = read_xlsx_bytes(written.bytes(), ReadOptions::default()).expect("reopen");
    assert_eq!(
        reopened.sheet_by_id(sheet_id).expect("sheet").hidden_rows(),
        rows(&[2, 3, 6])
    );
}

#[test]
fn hidden_rows_without_r_follow_the_previous_row() {
    use crate::Row;

    let sheet = r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>
    <row r="2"><c><v>1</v></c></row>
    <row hidden="1"><c><v>2</v></c></row>
    <row hidden="1"/>
    <row><c><v>4</v></c></row>
    <row r="9" hidden="1"/>
    <row hidden="true"><c r="A10"><v>10</v></c></row>
  </sheetData>
</worksheet>"#;
    let snapshot = read_xlsx(
        Cursor::new(build_archive(sheet, SHARED_STRINGS)),
        ReadOptions::default(),
    )
    .expect("read");
    let first = snapshot.sheet_by_name("First").expect("sheet");
    let hidden = [3, 4, 9, 10].map(|row| Row::new(row).expect("valid row"));
    assert_eq!(first.hidden_rows(), hidden);
    for address in ["A3", "A5"] {
        assert!(
            first
                .cell(crate::CellAddress::from_a1(address).expect("valid address"))
                .is_some(),
            "{address}"
        );
    }
}

#[test]
fn heights_and_phonetics_of_rows_without_r_follow_the_previous_row() {
    use crate::Row;

    let sheet = r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>
    <row r="2"><c><v>1</v></c></row>
    <row ht="30" customHeight="1" ph="1"><c><v>2</v></c></row>
    <row ht="20" customHeight="1" ph="1"/>
  </sheetData>
</worksheet>"#;
    let document = open_xlsx_document_bytes(
        &build_archive(sheet, SHARED_STRINGS),
        OpenOptions::default(),
    )
    .expect("rows without r open");
    let sheet_id = document
        .workbook()
        .sheet_by_name("First")
        .expect("sheet")
        .id();
    let row = |row| Row::new(row).expect("valid row");
    let presentation = document.presentation();
    assert_eq!(presentation.row_height(sheet_id, row(3)), Some(30.0));
    assert_eq!(presentation.row_height(sheet_id, row(4)), Some(20.0));
    for line in [3, 4] {
        assert_eq!(
            presentation.row_phonetic_visibility(sheet_id, row(line)),
            Some(true),
            "{line}"
        );
    }
}

const SHEET_WITH_TABLE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"
           xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><v>2</v></c><c r="C1"><v>3</v></c></row></sheetData>
  <tableParts count="1"><tablePart r:id="rId7"/></tableParts>
</worksheet>"#;

const SHEET_ONE_TABLE_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId7" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/table" Target="../tables/table1.xml"/>
</Relationships>"#;

const TABLE_ONE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<table xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" id="1" name="Sales" displayName="SalesDisplay" ref="A1:C4" totalsRowCount="1">
  <tableColumns count="3">
    <tableColumn id="1" name="Region"/>
    <tableColumn id="5" name="Amount" totalsRowFunction="sum"/>
    <tableColumn id="3" name="Note" totalsRowFunction="none"/>
  </tableColumns>
</table>"#;

const TABLE_WITH_METADATA: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<table xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" id="1" name="Sales" displayName="SalesDisplay" ref="A1:C4" tableType="queryTable" headerRowCount="1" totalsRowCount="1" totalsRowShown="1">
  <autoFilter ref="A1:C3">
    <filterColumn colId="1"><filters><filter val="East"/></filters></filterColumn>
    <sortState ref="A2:C3" caseSensitive="1" sortMethod="stroke"><sortCondition ref="B2:B3" descending="1" sortBy="cellColor" dxfId="4"/></sortState>
  </autoFilter>
  <sortState ref="A2:C3" columnSort="1" sortMethod="pinYin"><sortCondition ref="A2:C2" sortBy="icon" iconSet="3Arrows" iconId="2"/></sortState>
  <tableColumns count="3">
    <tableColumn id="1" name="Region" totalsRowLabel="Total"/>
    <tableColumn id="5" name="Amount"><calculatedColumnFormula array="1">[@Amount]*2</calculatedColumnFormula></tableColumn>
    <tableColumn id="3" name="Note" totalsRowFunction="custom"><totalsRowFormula>SUBTOTAL(109,[Amount])</totalsRowFormula></tableColumn>
  </tableColumns>
  <tableStyleInfo name="TableStyleMedium2" showFirstColumn="1" showLastColumn="0" showRowStripes="1" showColumnStripes="0"/>
</table>"#;

fn table_content_types() -> String {
    CONTENT_TYPES.replace(
        "</Types>",
        r#"<Override PartName="/xl/tables/table1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml"/><Override PartName="/xl/tables/table2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml"/><Override PartName="/xl/tables/table3.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml"/></Types>"#,
    )
}

fn build_table_archive(sheet_one: &str, extra_parts: &[(&str, &str)]) -> Vec<u8> {
    build_table_archive_with_workbook(WORKBOOK, sheet_one, extra_parts)
}

fn build_table_archive_with_workbook(
    workbook: &str,
    sheet_one: &str,
    extra_parts: &[(&str, &str)],
) -> Vec<u8> {
    let content_types = table_content_types();
    let mut entries: Vec<(&str, &str)> = vec![
        ("[Content_Types].xml", content_types.as_str()),
        ("_rels/.rels", ROOT_RELATIONSHIPS),
        ("xl/workbook.xml", workbook),
        ("xl/_rels/workbook.xml.rels", WORKBOOK_RELATIONSHIPS),
        ("xl/styles.xml", STYLES),
        ("xl/sharedStrings.xml", SHARED_STRINGS),
        ("xl/worksheets/sheet1.xml", sheet_one),
        ("xl/worksheets/sheet2.xml", SHEET_TWO),
    ];
    entries.extend_from_slice(extra_parts);
    let mut output = Cursor::new(Vec::new());
    {
        let mut writer = ZipWriter::new(&mut output);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        for (name, contents) in entries {
            writer
                .start_file(name, options)
                .expect("start fixture part");
            writer
                .write_all(contents.as_bytes())
                .expect("write fixture part");
        }
        writer.finish().expect("finish fixture archive");
    }
    output.into_inner()
}

fn read_two_table_archive(second_table: &str) -> crate::WorkbookSnapshot {
    let sheet = SHEET_WITH_TABLE.replace(
        r#"<tableParts count="1"><tablePart r:id="rId7"/></tableParts>"#,
        r#"<tableParts count="2"><tablePart r:id="rId7"/><tablePart r:id="rId8"/></tableParts>"#,
    );
    let relationships = SHEET_ONE_TABLE_RELS.replace(
        "</Relationships>",
        r#"<Relationship Id="rId8" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/table" Target="../tables/table2.xml"/></Relationships>"#,
    );
    let archive = build_table_archive(
        &sheet,
        &[
            (
                "xl/worksheets/_rels/sheet1.xml.rels",
                relationships.as_str(),
            ),
            ("xl/tables/table1.xml", TABLE_ONE),
            ("xl/tables/table2.xml", second_table),
        ],
    );
    read_xlsx(Cursor::new(archive), ReadOptions::default()).expect("read table archive")
}

fn read_three_table_archive(second_table: &str, third_table: &str) -> crate::WorkbookSnapshot {
    let sheet = SHEET_WITH_TABLE.replace(
        r#"<tableParts count="1"><tablePart r:id="rId7"/></tableParts>"#,
        r#"<tableParts count="3"><tablePart r:id="rId7"/><tablePart r:id="rId8"/><tablePart r:id="rId9"/></tableParts>"#,
    );
    let relationships = SHEET_ONE_TABLE_RELS.replace(
        "</Relationships>",
        r#"<Relationship Id="rId8" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/table" Target="../tables/table2.xml"/><Relationship Id="rId9" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/table" Target="../tables/table3.xml"/></Relationships>"#,
    );
    let archive = build_table_archive(
        &sheet,
        &[
            (
                "xl/worksheets/_rels/sheet1.xml.rels",
                relationships.as_str(),
            ),
            ("xl/tables/table1.xml", TABLE_ONE),
            ("xl/tables/table2.xml", second_table),
            ("xl/tables/table3.xml", third_table),
        ],
    );
    read_xlsx(Cursor::new(archive), ReadOptions::default()).expect("read table archive")
}

#[test]
fn reads_table_metadata_through_worksheet_relationships() {
    let archive = build_table_archive(
        SHEET_WITH_TABLE,
        &[
            ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
            ("xl/tables/table1.xml", TABLE_ONE),
        ],
    );
    let snapshot = read_xlsx(Cursor::new(archive), ReadOptions::default()).expect("table workbook");
    let first = snapshot.sheet_by_name("First").expect("sheet");
    assert_eq!(first.tables().len(), 1);
    let table = &first.tables()[0];
    assert_eq!(table.id().get(), 1);
    assert_eq!(table.name().as_str(), "Sales");
    assert_eq!(table.display_name().as_str(), "SalesDisplay");
    assert_eq!(table.range().start().to_string(), "A1");
    assert_eq!(table.range().end().to_string(), "C4");
    assert_eq!(table.header_row_count(), 1);
    assert_eq!(table.totals_row_count(), 1);
    let columns: Vec<(u32, &str, Option<crate::TotalsRowFunction>)> = table
        .columns()
        .iter()
        .map(|column| (column.id(), column.name(), column.totals_row_function()))
        .collect();
    assert_eq!(
        columns,
        vec![
            (1, "Region", None),
            (5, "Amount", Some(crate::TotalsRowFunction::Sum)),
            (3, "Note", None),
        ]
    );
    assert_eq!(
        snapshot
            .table("salesdisplay")
            .expect("global lookup")
            .display_name()
            .as_str(),
        "SalesDisplay"
    );
    assert!(
        snapshot.table("Sales").is_none(),
        "programmatic name is not a workbook lookup key"
    );
    assert!(
        snapshot
            .diagnostics()
            .iter()
            .all(|diagnostic| !diagnostic.code().as_str().starts_with("xlsx.table")),
        "a valid table must not produce diagnostics"
    );
}

#[test]
fn reads_complete_table_metadata_and_records_the_source_part() {
    let archive = build_table_archive(
        SHEET_WITH_TABLE,
        &[
            ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
            ("xl/tables/table1.xml", TABLE_WITH_METADATA),
        ],
    );
    let document =
        open_xlsx_document_bytes(&archive, OpenOptions::default()).expect("table document");
    let table_id = crate::TableId::new(1).expect("table id");
    assert_eq!(
        document
            .table_part(table_id)
            .expect("accepted table source part")
            .as_str(),
        "xl/tables/table1.xml"
    );
    let table = document
        .workbook()
        .table("SalesDisplay")
        .expect("complete table");
    assert_eq!(table.table_type(), crate::TableType::QueryTable);
    assert!(table.totals_row_shown());
    assert!(!table.has_opaque_metadata());

    let filter = table.auto_filter().expect("auto filter");
    assert_eq!(filter.range().start().to_string(), "A1");
    assert_eq!(filter.range().end().to_string(), "C3");
    assert_eq!(filter.filter_columns().len(), 1);
    assert_eq!(filter.filter_columns()[0].column_id(), 1);
    match filter.filter_columns()[0]
        .criteria()
        .expect("filter criteria")
    {
        crate::TableFilterCriteria::Values(filters) => {
            assert_eq!(
                filters.items(),
                &[crate::TableFilterItem::Value(Some("East".into()))]
            );
        }
        other => panic!("unexpected filter criteria: {other:?}"),
    }
    let filter_sort = filter.sort_state().expect("nested sort");
    assert!(filter_sort.case_sensitive());
    assert!(!filter_sort.column_sort());
    assert_eq!(
        filter_sort.sort_method(),
        Some(crate::TableSortMethod::Stroke)
    );
    assert_eq!(
        filter_sort
            .conditions()
            .iter()
            .map(crate::TableSortCondition::range)
            .collect::<Vec<_>>(),
        &[crate::CellRange::new(address("B2"), address("B3")).expect("condition range")]
    );
    assert!(filter_sort.conditions()[0].descending());
    assert_eq!(
        filter_sort.conditions()[0].sort_by(),
        Some(crate::TableSortBy::CellColor)
    );
    assert_eq!(
        filter_sort.conditions()[0].differential_format_id(),
        Some(4)
    );

    let table_sort = table.sort_state().expect("table sort");
    assert!(!table_sort.case_sensitive());
    assert!(table_sort.column_sort());
    assert_eq!(
        table_sort.sort_method(),
        Some(crate::TableSortMethod::PinYin)
    );
    assert_eq!(
        table_sort
            .conditions()
            .iter()
            .map(crate::TableSortCondition::range)
            .collect::<Vec<_>>(),
        &[crate::CellRange::new(address("A2"), address("C2")).expect("condition range")]
    );
    assert_eq!(
        table_sort.conditions()[0].sort_by(),
        Some(crate::TableSortBy::Icon)
    );
    assert_eq!(
        table_sort.conditions()[0].icon_set(),
        Some(crate::TableIconSet::ThreeArrows)
    );
    assert_eq!(table_sort.conditions()[0].icon_id(), Some(2));

    let columns = table.columns();
    assert_eq!(columns[0].totals_row_label(), Some("Total"));
    let calculated = columns[1]
        .calculated_column_formula()
        .expect("calculated column formula");
    assert_eq!(calculated.text().as_str(), "[@Amount]*2");
    assert!(calculated.is_array());
    assert_eq!(
        columns[2]
            .totals_row_formula()
            .expect("totals formula")
            .text()
            .as_str(),
        "SUBTOTAL(109,[Amount])"
    );
    assert_eq!(
        columns[2].totals_row_function(),
        Some(crate::TotalsRowFunction::Custom)
    );

    let style = table.style_info().expect("table style");
    assert_eq!(style.name(), Some("TableStyleMedium2"));
    assert!(style.show_first_column());
    assert!(!style.show_last_column());
    assert!(style.show_row_stripes());
    assert!(!style.show_column_stripes());
}

#[test]
fn reads_each_typed_table_filter_criteria_variant() {
    let read_criteria = |replacement: &str| {
        let table =
            TABLE_WITH_METADATA.replace(r#"<filters><filter val="East"/></filters>"#, replacement);
        let archive = build_table_archive(
            SHEET_WITH_TABLE,
            &[
                ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
                ("xl/tables/table1.xml", &table),
            ],
        );
        let snapshot =
            read_xlsx(Cursor::new(archive), ReadOptions::default()).expect("table workbook");
        snapshot
            .table("SalesDisplay")
            .expect("table")
            .auto_filter()
            .expect("auto filter")
            .filter_columns()[0]
            .criteria()
            .expect("criteria")
            .clone()
    };

    match read_criteria(
        r#"<filters blank="1" calendarType="gregorian"><filter val="East"/><dateGroupItem year="2026" month="7" day="31" dateTimeGrouping="day"/></filters>"#,
    ) {
        crate::TableFilterCriteria::Values(filters) => {
            assert!(filters.blank());
            assert_eq!(
                filters.calendar_type(),
                Some(crate::TableCalendarType::Gregorian)
            );
            assert_eq!(filters.items().len(), 2);
            let crate::TableFilterItem::DateGroup(date) = &filters.items()[1] else {
                panic!("expected grouped date");
            };
            assert_eq!(date.year(), 2026);
            assert_eq!(date.month(), Some(7));
            assert_eq!(date.day(), Some(31));
            assert_eq!(date.grouping(), crate::TableDateTimeGrouping::Day);
        }
        other => panic!("unexpected criteria: {other:?}"),
    }
    match read_criteria(r#"<filters><filter/></filters>"#) {
        crate::TableFilterCriteria::Values(filters) => {
            assert_eq!(filters.items(), &[crate::TableFilterItem::Value(None)]);
        }
        other => panic!("unexpected criteria: {other:?}"),
    }
    match read_criteria(
        r#"<customFilters and="1"><customFilter operator="greaterThan" val="10"/></customFilters>"#,
    ) {
        crate::TableFilterCriteria::Custom(filters) => {
            assert!(filters.and());
            assert_eq!(
                filters.filters()[0].operator(),
                Some(crate::TableCustomFilterOperator::GreaterThan)
            );
            assert_eq!(filters.filters()[0].value(), Some("10"));
        }
        other => panic!("unexpected criteria: {other:?}"),
    }
    match read_criteria(r#"<customFilters><customFilter/></customFilters>"#) {
        crate::TableFilterCriteria::Custom(filters) => {
            assert_eq!(filters.filters()[0].operator(), None);
            assert_eq!(filters.filters()[0].value(), None);
        }
        other => panic!("unexpected criteria: {other:?}"),
    }
    match read_criteria(r#"<dynamicFilter type="thisMonth" val="1" maxVal="2"/>"#) {
        crate::TableFilterCriteria::Dynamic(filter) => {
            assert_eq!(filter.kind(), crate::TableDynamicFilterType::ThisMonth);
            assert_eq!(
                filter.value().map(crate::TableNumericValue::as_str),
                Some("1")
            );
            assert_eq!(
                filter.max_value().map(crate::TableNumericValue::as_str),
                Some("2")
            );
        }
        other => panic!("unexpected criteria: {other:?}"),
    }
    match read_criteria(r#"<dynamicFilter type="today"/>"#) {
        crate::TableFilterCriteria::Dynamic(filter) => {
            assert_eq!(filter.value(), None);
            assert_eq!(filter.max_value(), None);
        }
        other => panic!("unexpected criteria: {other:?}"),
    }
    match read_criteria(
        r#"<dynamicFilter type="today" valIso="2026-07-31T00:00:00Z" maxValIso="2026-08-01T00:00:00Z"/>"#,
    ) {
        crate::TableFilterCriteria::Dynamic(filter) => {
            assert_eq!(
                filter.iso_value().map(crate::TableDateTimeValue::as_str),
                Some("2026-07-31T00:00:00Z")
            );
            assert_eq!(
                filter
                    .max_iso_value()
                    .map(crate::TableDateTimeValue::as_str),
                Some("2026-08-01T00:00:00Z")
            );
        }
        other => panic!("unexpected criteria: {other:?}"),
    }
    match read_criteria(r#"<dynamicFilter type="null"/>"#) {
        crate::TableFilterCriteria::Dynamic(filter) => {
            assert_eq!(filter.kind(), crate::TableDynamicFilterType::Null);
        }
        other => panic!("unexpected criteria: {other:?}"),
    }
    match read_criteria(r#"<colorFilter dxfId="4" cellColor="0"/>"#) {
        crate::TableFilterCriteria::Color(filter) => {
            assert_eq!(filter.differential_format_id(), Some(4));
            assert!(!filter.cell_color());
        }
        other => panic!("unexpected criteria: {other:?}"),
    }
    match read_criteria(r#"<colorFilter/>"#) {
        crate::TableFilterCriteria::Color(filter) => {
            assert_eq!(filter.differential_format_id(), None);
            assert!(filter.cell_color());
        }
        other => panic!("unexpected criteria: {other:?}"),
    }
    match read_criteria(r#"<iconFilter iconSet="3Arrows" iconId="2"/>"#) {
        crate::TableFilterCriteria::Icon(filter) => {
            assert_eq!(filter.icon_set(), crate::TableIconSet::ThreeArrows);
            assert_eq!(filter.icon_id(), Some(2));
        }
        other => panic!("unexpected criteria: {other:?}"),
    }
    match read_criteria(r#"<iconFilter iconSet="3Arrows"/>"#) {
        crate::TableFilterCriteria::Icon(filter) => {
            assert_eq!(filter.icon_id(), None);
        }
        other => panic!("unexpected criteria: {other:?}"),
    }
    match read_criteria(r#"<top10 top="0" percent="1" val="10" filterVal="42"/>"#) {
        crate::TableFilterCriteria::Top(filter) => {
            assert!(!filter.top());
            assert!(filter.percent());
            assert_eq!(filter.value().as_str(), "10");
            assert_eq!(
                filter.filter_value().map(crate::TableNumericValue::as_str),
                Some("42")
            );
        }
        other => panic!("unexpected criteria: {other:?}"),
    }
}

#[test]
fn invalid_table_filter_and_sort_scalars_fail_closed() {
    let criteria = r#"<filters><filter val="East"/></filters>"#;
    let invalid_criteria = [
        r#"<filters calendarType="future"><filter val="East"/></filters>"#,
        r#"<filters><dateGroupItem year="65536" dateTimeGrouping="year"/></filters>"#,
        r#"<filters><dateGroupItem year="2026" month="13" dateTimeGrouping="month"/></filters>"#,
        r#"<filters><dateGroupItem year="2026" dateTimeGrouping="year"/><filter val="East"/></filters>"#,
        r#"<customFilters/>"#,
        r#"<customFilters><customFilter/><customFilter/><customFilter/></customFilters>"#,
        r#"<customFilters><customFilter operator="future"/></customFilters>"#,
        r#"<dynamicFilter type="future"/>"#,
        r#"<dynamicFilter type="today" val="inf"/>"#,
        r#"<dynamicFilter type="today" valIso="2026-02-30T00:00:00Z"/>"#,
        r#"<iconFilter iconSet="3Arrows" iconId="3"/>"#,
        r#"<top10 val="."/>"#,
    ];
    let mut invalid_tables: Vec<String> = invalid_criteria
        .into_iter()
        .map(|replacement| TABLE_WITH_METADATA.replace(criteria, replacement))
        .collect();
    invalid_tables.extend([
        TABLE_WITH_METADATA.replace(r#"sortMethod="stroke""#, r#"sortMethod="future""#),
        TABLE_WITH_METADATA.replace(r#"sortBy="cellColor""#, r#"sortBy="future""#),
        TABLE_WITH_METADATA.replace(
            r#"sortBy="cellColor" dxfId="4""#,
            r#"sortBy="cellColor" dxfId="4" iconSet="3Arrows""#,
        ),
        TABLE_WITH_METADATA.replace(r#"iconId="2""#, r#"iconId="3""#),
    ]);

    for invalid_table in invalid_tables {
        let archive = build_table_archive(
            SHEET_WITH_TABLE,
            &[
                ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
                ("xl/tables/table1.xml", &invalid_table),
            ],
        );
        let snapshot =
            read_xlsx(Cursor::new(archive), ReadOptions::default()).expect("bounded read");
        assert!(snapshot.table("SalesDisplay").is_none(), "{invalid_table}");
        assert_eq!(
            snapshot
                .diagnostics()
                .iter()
                .filter(|diagnostic| diagnostic.code().as_str() == "xlsx.table.invalid")
                .count(),
            1,
            "{invalid_table}"
        );
    }
}

#[test]
fn canonical_writer_reopens_each_self_contained_typed_filter_criteria_variant() {
    for criteria in [
        r#"<filters blank="1" calendarType="gregorian"><filter val="East"/><dateGroupItem year="2026" month="7" day="31" dateTimeGrouping="day"/></filters>"#,
        r#"<filters><filter/></filters>"#,
        r#"<customFilters and="1"><customFilter operator="greaterThan" val="10"/></customFilters>"#,
        r#"<customFilters><customFilter/></customFilters>"#,
        r#"<dynamicFilter type="thisMonth" val="1" maxVal="2"/>"#,
        r#"<dynamicFilter type="today"/>"#,
        r#"<dynamicFilter type="today" valIso="2026-07-31T00:00:00Z" maxValIso="2026-08-01T00:00:00Z"/>"#,
        r#"<dynamicFilter type="null"/>"#,
        r#"<colorFilter/>"#,
        r#"<iconFilter iconSet="3Arrows" iconId="2"/>"#,
        r#"<iconFilter iconSet="3Arrows"/>"#,
        r#"<top10 top="0" percent="1" val="10" filterVal="42"/>"#,
    ] {
        let table = TABLE_WITH_METADATA
            .replace(r#"tableType="queryTable""#, r#"tableType="worksheet""#)
            .replace(
                r#"<sortCondition ref="B2:B3" descending="1" sortBy="cellColor" dxfId="4"/>"#,
                r#"<sortCondition ref="B2:B3" descending="1" sortBy="value"/>"#,
            )
            .replace(r#"<filters><filter val="East"/></filters>"#, criteria);
        let archive = build_table_archive(
            SHEET_WITH_TABLE,
            &[
                ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
                ("xl/tables/table1.xml", &table),
            ],
        );
        let snapshot =
            read_xlsx(Cursor::new(archive), ReadOptions::default()).expect("table workbook");
        let expected = snapshot.table("SalesDisplay").expect("table").clone();
        let mut draft = WorkbookDraft::from_snapshot_for_test(snapshot);
        for (cell, header) in [("A1", "Region"), ("B1", "Amount"), ("C1", "Note")] {
            draft
                .set_cell_value(
                    SheetId::new(1).expect("sheet"),
                    address(cell),
                    CellValue::Text(header.to_owned()),
                )
                .expect("header");
        }
        let calculation =
            calculate_workbook(draft.workbook(), crate::CalculationOptions::default());
        let output =
            write_xlsx_draft_bytes(&draft, &calculation, RecalculationWriteOptions::default())
                .expect("canonical write");
        let reopened =
            open_xlsx_document_bytes(output.bytes(), OpenOptions::default()).expect("reopen");
        assert_eq!(
            reopened
                .workbook()
                .table("SalesDisplay")
                .expect("reopened table"),
            &expected
        );
    }
}

#[test]
fn strict_dynamic_filters_accept_iso_bounds_and_reject_transitional_max_val() {
    const TRANSITIONAL: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    const STRICT: &str = "http://purl.oclc.org/ooxml/spreadsheetml/main";
    let criteria = r#"<filters><filter val="East"/></filters>"#;
    let strict_table = TABLE_WITH_METADATA.replace(TRANSITIONAL, STRICT);
    let valid = strict_table.replace(
        criteria,
        r#"<dynamicFilter type="today" valIso="2026-07-31T00:00:00Z" maxValIso="2026-08-01T00:00:00Z"/>"#,
    );
    let archive = build_table_archive(
        SHEET_WITH_TABLE,
        &[
            ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
            ("xl/tables/table1.xml", &valid),
        ],
    );
    let snapshot = read_xlsx(Cursor::new(archive), ReadOptions::default()).expect("strict table");
    let table = snapshot.table("SalesDisplay").expect("strict table");
    assert!(!table.has_opaque_metadata());
    let crate::TableFilterCriteria::Dynamic(filter) =
        table.auto_filter().expect("auto filter").filter_columns()[0]
            .criteria()
            .expect("criteria")
    else {
        panic!("expected dynamic filter");
    };
    assert_eq!(
        filter.iso_value().map(crate::TableDateTimeValue::as_str),
        Some("2026-07-31T00:00:00Z")
    );
    assert_eq!(
        filter
            .max_iso_value()
            .map(crate::TableDateTimeValue::as_str),
        Some("2026-08-01T00:00:00Z")
    );

    let invalid = strict_table.replace(
        criteria,
        r#"<dynamicFilter type="today" valIso="2026-07-31T00:00:00Z" maxVal="46235"/>"#,
    );
    let archive = build_table_archive(
        SHEET_WITH_TABLE,
        &[
            ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
            ("xl/tables/table1.xml", &invalid),
        ],
    );
    let snapshot =
        read_xlsx(Cursor::new(archive), ReadOptions::default()).expect("bounded strict read");
    assert!(snapshot.table("SalesDisplay").is_none());
    assert!(
        snapshot
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code().as_str() == "xlsx.table.invalid")
    );
}

#[test]
fn ambiguous_dynamic_filter_values_require_source_linked_preservation() {
    for replacement in [
        r#"<dynamicFilter type="aboveAverage"/>"#,
        r#"<dynamicFilter type="aboveAverage" val="10" valIso="2026-07-31T00:00:00Z"/>"#,
        r#"<dynamicFilter type="Q1" val="1"/>"#,
    ] {
        let table =
            TABLE_WITH_METADATA.replace(r#"<filters><filter val="East"/></filters>"#, replacement);
        let archive = build_table_archive(
            SHEET_WITH_TABLE,
            &[
                ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
                ("xl/tables/table1.xml", &table),
            ],
        );
        let snapshot =
            read_xlsx(Cursor::new(archive), ReadOptions::default()).expect("tolerant read");
        assert!(
            snapshot
                .table("SalesDisplay")
                .expect("source-preserved table")
                .has_opaque_metadata(),
            "{replacement}"
        );
    }
}

#[test]
fn prefixed_transitional_and_strict_table_fragments_remain_canonical() {
    const TRANSITIONAL: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    const STRICT: &str = "http://purl.oclc.org/ooxml/spreadsheetml/main";

    let mut prefixed = TABLE_WITH_METADATA
        .replace(
            &format!(r#"<table xmlns="{TRANSITIONAL}""#),
            &format!(r#"<x:table xmlns:x="{TRANSITIONAL}" xmlns="{TRANSITIONAL}""#),
        )
        .replace("</table>", "</x:table>")
        .replace(r#"tableType="queryTable""#, r#"tableType="worksheet""#)
        .replace(
            r#"<sortCondition ref="B2:B3" descending="1" sortBy="cellColor" dxfId="4"/>"#,
            r#"<sortCondition ref="B2:B3" descending="1" sortBy="value"/>"#,
        );
    for element in [
        "autoFilter",
        "filterColumn",
        "filters",
        "filter",
        "sortState",
        "sortCondition",
    ] {
        prefixed = prefixed
            .replace(&format!("<{element}"), &format!("<x:{element}"))
            .replace(&format!("</{element}>"), &format!("</x:{element}>"));
    }

    for table_xml in [prefixed.clone(), prefixed.replace(TRANSITIONAL, STRICT)] {
        let archive = build_table_archive(
            SHEET_WITH_TABLE,
            &[
                ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
                ("xl/tables/table1.xml", &table_xml),
            ],
        );
        let snapshot =
            read_xlsx(Cursor::new(archive), ReadOptions::default()).expect("prefixed table");
        let expected = snapshot.table("SalesDisplay").expect("table").clone();
        assert!(
            !expected.has_opaque_metadata(),
            "recognized namespace prefixes are semantic, not opaque"
        );

        let mut draft = WorkbookDraft::from_snapshot_for_test(snapshot);
        for (cell, header) in [("A1", "Region"), ("B1", "Amount"), ("C1", "Note")] {
            draft
                .set_cell_value(
                    SheetId::new(1).expect("sheet"),
                    address(cell),
                    CellValue::Text(header.to_owned()),
                )
                .expect("header");
        }
        let calculation =
            calculate_workbook(draft.workbook(), crate::CalculationOptions::default());
        let output =
            write_xlsx_draft_bytes(&draft, &calculation, RecalculationWriteOptions::default())
                .expect("canonical write");
        let reopened =
            open_xlsx_document_bytes(output.bytes(), OpenOptions::default()).expect("reopen");
        assert_eq!(
            reopened
                .workbook()
                .table("SalesDisplay")
                .expect("reopened table"),
            &expected
        );
    }
}

#[test]
fn auto_filter_without_ref_inherits_the_table_range_without_totals_rows() {
    let table_xml = TABLE_WITH_METADATA
        .replace(r#"tableType="queryTable""#, r#"tableType="worksheet""#)
        .replace(r#"<autoFilter ref="A1:C3">"#, "<autoFilter>")
        .replace(r#"sortBy="cellColor" dxfId="4""#, r#"sortBy="value""#);
    let archive = build_table_archive(
        SHEET_WITH_TABLE,
        &[
            ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
            ("xl/tables/table1.xml", &table_xml),
        ],
    );
    let snapshot = read_xlsx(Cursor::new(archive), ReadOptions::default()).expect("table");
    let table = snapshot.table("SalesDisplay").expect("table");
    let filter = table.auto_filter().expect("auto filter");
    assert_eq!(filter.range().start().to_string(), "A1");
    assert_eq!(filter.range().end().to_string(), "C3");
    assert_eq!(filter.declared_range(), None);
    assert!(!table.has_opaque_metadata());

    let mut draft = WorkbookDraft::from_snapshot_for_test(snapshot);
    for (cell, header) in [("A1", "Region"), ("B1", "Amount"), ("C1", "Note")] {
        draft
            .set_cell_value(
                SheetId::new(1).expect("sheet"),
                address(cell),
                CellValue::Text(header.to_owned()),
            )
            .expect("header");
    }
    let calculation = calculate_workbook(draft.workbook(), crate::CalculationOptions::default());
    let output = write_xlsx_draft_bytes(&draft, &calculation, RecalculationWriteOptions::default())
        .expect("canonical write");
    let reopened =
        open_xlsx_document_bytes(output.bytes(), OpenOptions::default()).expect("reopen");
    assert_eq!(
        reopened
            .workbook()
            .table("SalesDisplay")
            .expect("reopened table")
            .auto_filter()
            .expect("auto filter")
            .declared_range(),
        None
    );
}

#[test]
fn unmodeled_table_metadata_is_marked_for_source_linked_preservation() {
    for table in [
        TABLE_WITH_METADATA.replace(r#"ref="A1:C4""#, r#"ref="A1:C4" published="1""#),
        TABLE_WITH_METADATA.replace(
            r#"<filter val="East"/>"#,
            r#"<filter val="East" future="1"/><futureFilter/>"#,
        ),
        TABLE_WITH_METADATA.replace("[@Amount]*2", "[@Amount]<future>IGNORED</future>*2"),
        TABLE_WITH_METADATA.replace(
            r#"<tableColumns count="3">"#,
            r#"<tableColumns count="3" future="1"><futureColumn/>"#,
        ),
        TABLE_WITH_METADATA.replace(
            r#"<autoFilter ref="A1:C3">"#,
            r#"<autoFilter ref="A1:C3">PAYLOAD<filter val="WrongLevel"/>"#,
        ),
        TABLE_WITH_METADATA.replace(
            r#"<tableColumns count="3">"#,
            "<![CDATA[PAYLOAD]]><tableColumns count=\"3\">",
        ),
    ] {
        let archive = build_table_archive(
            SHEET_WITH_TABLE,
            &[
                ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
                ("xl/tables/table1.xml", &table),
            ],
        );
        let snapshot =
            read_xlsx(Cursor::new(archive), ReadOptions::default()).expect("table workbook");
        let table = snapshot.table("SalesDisplay").expect("table");
        assert!(table.has_opaque_metadata());
        assert_eq!(
            table.columns()[1]
                .calculated_column_formula()
                .expect("formula")
                .text()
                .as_str(),
            "[@Amount]*2",
            "nested metadata text must not become formula text"
        );
    }
}

#[test]
fn table_fragments_reject_undeclared_entities_and_document_level_text() {
    for invalid_table in [
        TABLE_WITH_METADATA.replace(
            r#"<filter val="East"/>"#,
            r#"<filter val="East">&bogus;</filter>"#,
        ),
        TABLE_WITH_METADATA.replace(r#"<table xmlns="#, r#"PAYLOAD<table xmlns="#),
    ] {
        let archive = build_table_archive(
            SHEET_WITH_TABLE,
            &[
                ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
                ("xl/tables/table1.xml", &invalid_table),
            ],
        );
        let error = read_xlsx(Cursor::new(archive), ReadOptions::default())
            .expect_err("invalid table XML must fail the read");
        assert_eq!(error.code(), XlsxErrorCode::InvalidXml);
    }
}

#[test]
fn table_xml_declarations_comments_and_whitespace_fail_closed() {
    let declaration = r#"<?xml version="1.0" encoding="UTF-8"?>"#;
    let body = TABLE_ONE
        .strip_prefix(declaration)
        .expect("fixture declaration");
    let invalid_tables = [
        format!("{declaration}\n{TABLE_ONE}"),
        format!(" \n{TABLE_ONE}"),
        format!("<!--before-->{TABLE_ONE}"),
        format!("<?probe value?>{TABLE_ONE}"),
        format!("<?XML value?>{TABLE_ONE}"),
        format!("<?1probe value?>{TABLE_ONE}"),
        TABLE_ONE.replace(r#"version="1.0""#, r#"version="1.1""#),
        TABLE_ONE.replace(declaration, r#"<?xml encoding="UTF-8"?>"#),
        TABLE_ONE.replace(declaration, r#"<?xml version="1.0" version="1.0"?>"#),
        TABLE_ONE.replace(declaration, r#"<?xml version="1.0" standalone="maybe"?>"#),
        TABLE_ONE.replace(
            declaration,
            r#"<?xml version="1.0" standalone="yes" encoding="UTF-8"?>"#,
        ),
        TABLE_ONE.replace(declaration, r#"<?xml version="1.0" encoding="UTF 8"?>"#),
        TABLE_ONE.replace(
            declaration,
            r#"<?xml version="1.0" extension="unsupported"?>"#,
        ),
        TABLE_ONE.replace("  <tableColumns", r#"  <?xml version="1.0"?><tableColumns"#),
        TABLE_ONE.replace("  <tableColumns", "  <!--bad--comment--><tableColumns"),
        format!("\u{a0}{body}"),
        format!("{body}\u{a0}"),
    ];
    for invalid_table in invalid_tables {
        let archive = build_table_archive(
            SHEET_WITH_TABLE,
            &[
                ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
                ("xl/tables/table1.xml", &invalid_table),
            ],
        );
        let error = read_xlsx(Cursor::new(archive), ReadOptions::default())
            .expect_err("malformed table XML must fail the read");
        assert_eq!(error.code(), XlsxErrorCode::InvalidXml, "{invalid_table}");
    }

    for valid_table in [
        format!(" \t\r\n{body}"),
        TABLE_ONE.replace(
            declaration,
            &format!("{declaration}\n<!--prolog--><?probe value?>"),
        ),
        TABLE_ONE.replace(
            declaration,
            &format!(r#"{declaration}<?xml-stylesheet href="table.xsl"?>"#),
        ),
    ] {
        let archive = build_table_archive(
            SHEET_WITH_TABLE,
            &[
                ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
                ("xl/tables/table1.xml", &valid_table),
            ],
        );
        let snapshot =
            read_xlsx(Cursor::new(archive), ReadOptions::default()).expect("valid XML prolog");
        assert!(snapshot.table("SalesDisplay").is_some());
    }
}

#[test]
fn invalid_utf8_in_a_required_part_reports_the_part_code_without_detail() {
    let cases: [(&str, &str, &[u8], XlsxErrorCode); 12] = [
        (
            "xl/worksheets/sheet1.xml",
            "<v>1</v>",
            b"<v>1\xFF</v>",
            XlsxErrorCode::InvalidWorksheet,
        ),
        (
            "xl/worksheets/sheet1.xml",
            "<v>2</v>",
            b"<v>2\xC3</v>",
            XlsxErrorCode::InvalidWorksheet,
        ),
        (
            "xl/worksheets/sheet1.xml",
            r#"<c r="A1">"#,
            b"<c r=\"A1\xC0\xAF\">",
            XlsxErrorCode::InvalidWorksheet,
        ),
        (
            "xl/worksheets/sheet1.xml",
            r#"<c r="B1">"#,
            b"<c r=\"B1\" \xFF=\"1\">",
            XlsxErrorCode::InvalidWorksheet,
        ),
        (
            "xl/worksheets/sheet1.xml",
            "</sheetData>",
            b"</sheetData\xFF>",
            XlsxErrorCode::InvalidWorksheet,
        ),
        (
            "xl/sharedStrings.xml",
            "<t>Hello</t>",
            b"<t>Hello\xED\xA0\x80</t>",
            XlsxErrorCode::InvalidSharedStrings,
        ),
        (
            "xl/workbook.xml",
            r#"name="First""#,
            b"name=\"First\xFF\"",
            XlsxErrorCode::InvalidWorkbook,
        ),
        (
            "xl/styles.xml",
            r#"formatCode="yyyy-mm-dd""#,
            b"formatCode=\"yyyy-mm-dd\xFF\"",
            XlsxErrorCode::InvalidStyles,
        ),
        (
            "[Content_Types].xml",
            r#"PartName="/xl/workbook.xml""#,
            b"PartName=\"/xl/workbook.xml\xFF\"",
            XlsxErrorCode::InvalidXml,
        ),
        (
            "_rels/.rels",
            r#"Target="xl/workbook.xml""#,
            b"Target=\"xl/workbook.xml\xFF\"",
            XlsxErrorCode::InvalidXml,
        ),
        (
            "xl/_rels/workbook.xml.rels",
            r#"Target="styles.xml""#,
            b"Target=\"styles.xml\xFF\"",
            XlsxErrorCode::InvalidXml,
        ),
        (
            "xl/tables/table1.xml",
            r#"name="Sales""#,
            b"name=\"Sales\xFF\"",
            XlsxErrorCode::InvalidXml,
        ),
    ];
    for (part, needle, replacement, code) in cases {
        let archive = archive_with_replaced_part_bytes(part, needle, replacement);
        let error = read_xlsx(Cursor::new(archive), ReadOptions::default())
            .expect_err("invalid UTF-8 must fail the read");
        assert_eq!(
            (
                error.code(),
                error.detail(),
                error.source_id().map(|source| source.as_str())
            ),
            (code, None, Some(part)),
            "{part}: {}",
            String::from_utf8_lossy(replacement)
        );
    }
}

#[test]
fn invalid_utf8_in_markup_the_reader_skips_fails_the_read() {
    let cases: [(&str, &str, &[u8], XlsxErrorCode); 6] = [
        (
            "xl/worksheets/sheet1.xml",
            "<sheetData>",
            b"<!--\xFF--><sheetData>",
            XlsxErrorCode::InvalidWorksheet,
        ),
        (
            "xl/worksheets/sheet1.xml",
            "<sheetData>",
            b"<?probe \xFF?><sheetData>",
            XlsxErrorCode::InvalidWorksheet,
        ),
        (
            "xl/worksheets/sheet1.xml",
            "<sheetData>",
            b"<extra\xFF/><sheetData>",
            XlsxErrorCode::InvalidWorksheet,
        ),
        (
            "xl/worksheets/sheet1.xml",
            "<?xml",
            b"\xFF\xFE<?xml",
            XlsxErrorCode::InvalidWorksheet,
        ),
        (
            "[Content_Types].xml",
            "</Types>",
            b"<!--\xFF--></Types>",
            XlsxErrorCode::InvalidXml,
        ),
        (
            "xl/styles.xml",
            "<cellXfs ",
            b"\xE9<cellXfs ",
            XlsxErrorCode::InvalidStyles,
        ),
    ];
    for (part, needle, replacement, code) in cases {
        let archive = archive_with_replaced_part_bytes(part, needle, replacement);
        let error = read_xlsx(Cursor::new(archive), ReadOptions::default())
            .expect_err("invalid UTF-8 anywhere in a part must fail the read");
        assert_eq!(
            (
                error.code(),
                error.detail(),
                error.source_id().map(|source| source.as_str())
            ),
            (code, None, Some(part)),
            "{part}: {}",
            String::from_utf8_lossy(replacement)
        );
    }
}

#[test]
fn each_element_may_declare_up_to_256_namespaces_however_deeply_nested() {
    // The worksheet root already declares the default and `r` namespaces; `xmlns:xml` counts.
    let worksheet = |root: usize, sheet_data: &str| {
        let root = (0..root)
            .map(|index| format!(r#" xmlns:a{index}="urn:a{index}""#))
            .collect::<String>();
        SHEET_WITH_TABLE
            .replacen("<worksheet ", &format!("<worksheet{root} "), 1)
            .replacen("<sheetData>", &format!("<sheetData{sheet_data}>"), 1)
    };
    let declarations = |count: usize| {
        (0..count)
            .map(|index| format!(r#" xmlns:b{index}="urn:b{index}""#))
            .collect::<String>()
    };
    let xml_declaration = r#" xmlns:xml="http://www.w3.org/XML/1998/namespace""#;
    let read = |worksheet: String| {
        read_xlsx(
            Cursor::new(archive_with_replaced_part_bytes(
                "xl/worksheets/sheet1.xml",
                SHEET_WITH_TABLE,
                worksheet.as_bytes(),
            )),
            ReadOptions::default(),
        )
    };

    for (root, sheet_data) in [(0, 255), (200, 55), (100, 200), (254, 256)] {
        let snapshot = read(worksheet(root, &declarations(sheet_data)))
            .unwrap_or_else(|error| panic!("{root} and {sheet_data} declarations: {error}"));
        let first = snapshot.sheet_by_name("First").expect("sheet");
        assert_eq!(number(literal(first, "A1")), 1.0);
    }
    for worksheet in [
        worksheet(255, ""),
        worksheet(0, &declarations(257)),
        worksheet(0, &format!("{}{xml_declaration}", declarations(256))),
    ] {
        let error = read(worksheet).expect_err("257 declarations on one element");
        assert_eq!(
            (
                error.code(),
                error.detail(),
                error.source_id().map(|source| source.as_str())
            ),
            (
                XlsxErrorCode::InvalidWorksheet,
                None,
                Some("xl/worksheets/sheet1.xml")
            )
        );
    }
}

#[test]
fn utf8_byte_order_marks_and_declared_encodings_keep_every_part_readable() {
    for part in ARCHIVE_PART_NAMES {
        for (needle, replacement) in [
            (r#"<?xml version="1.0""#, "\u{feff}<?xml version=\"1.0\""),
            (r#"encoding="UTF-8""#, r#"encoding="UTF-16""#),
            (r#"encoding="UTF-8""#, r#"encoding="ISO-8859-1""#),
        ] {
            let archive = archive_with_replaced_part_bytes(part, needle, replacement.as_bytes());
            let snapshot = read_xlsx(Cursor::new(archive), ReadOptions::default())
                .unwrap_or_else(|error| panic!("{part} with {replacement}: {error}"));
            let first = snapshot.sheet_by_name("First").expect("sheet");
            assert_eq!(number(literal(first, "A1")), 1.0, "{part}");
            assert!(snapshot.table("SalesDisplay").is_some(), "{part}");
        }
    }
}

#[test]
fn utf16_parts_and_non_utf8_bytes_under_a_declared_encoding_are_rejected() {
    let codes = [
        ("[Content_Types].xml", XlsxErrorCode::InvalidXml),
        ("_rels/.rels", XlsxErrorCode::InvalidXml),
        ("xl/workbook.xml", XlsxErrorCode::InvalidWorkbook),
        ("xl/_rels/workbook.xml.rels", XlsxErrorCode::InvalidXml),
        ("xl/styles.xml", XlsxErrorCode::InvalidStyles),
        ("xl/sharedStrings.xml", XlsxErrorCode::InvalidSharedStrings),
        ("xl/worksheets/sheet1.xml", XlsxErrorCode::InvalidWorksheet),
        ("xl/worksheets/sheet2.xml", XlsxErrorCode::InvalidWorksheet),
        (
            "xl/worksheets/_rels/sheet1.xml.rels",
            XlsxErrorCode::InvalidXml,
        ),
        ("xl/tables/table1.xml", XlsxErrorCode::InvalidXml),
    ];
    for (part, code) in codes {
        for big_endian in [false, true] {
            let text = String::from_utf8(archive_part_bytes(part))
                .expect("fixture part")
                .replace(r#"encoding="UTF-8""#, r#"encoding="UTF-16""#);
            let mut utf16 = if big_endian {
                vec![0xFE, 0xFF]
            } else {
                vec![0xFF, 0xFE]
            };
            for unit in text.encode_utf16() {
                utf16.extend(if big_endian {
                    unit.to_be_bytes()
                } else {
                    unit.to_le_bytes()
                });
            }
            let archive = archive_with_part_bytes(part, &utf16);
            let error = read_xlsx(Cursor::new(archive), ReadOptions::default())
                .expect_err("UTF-16 part must fail the read");
            assert_eq!(
                (
                    error.code(),
                    error.detail(),
                    error.source_id().map(|source| source.as_str())
                ),
                (code, None, Some(part)),
                "{part}, big endian: {big_endian}"
            );
        }
    }

    for (part, needle, replacement, code) in [
        (
            "xl/worksheets/sheet1.xml",
            "<v>1</v>",
            b"<v>1\xE9</v>".as_slice(),
            XlsxErrorCode::InvalidWorksheet,
        ),
        (
            "xl/sharedStrings.xml",
            "<t>Hello</t>",
            b"<t>H\xE9llo</t>".as_slice(),
            XlsxErrorCode::InvalidSharedStrings,
        ),
    ] {
        let mut contents = archive_part_bytes(part);
        replace_first(
            &mut contents,
            br#"encoding="UTF-8""#,
            br#"encoding="ISO-8859-1""#,
        );
        replace_first(&mut contents, needle.as_bytes(), replacement);
        let archive = archive_with_part_bytes(part, &contents);
        let error = read_xlsx(Cursor::new(archive), ReadOptions::default())
            .expect_err("ISO-8859-1 bytes must fail the read");
        assert_eq!(
            (
                error.code(),
                error.detail(),
                error.source_id().map(|source| source.as_str())
            ),
            (code, None, Some(part))
        );
    }
}

#[test]
fn xml_syntax_errors_in_required_parts_keep_their_codes_and_details() {
    let cases = [
        (
            "xl/worksheets/sheet1.xml",
            r#"<tablePart r:id="rId7"/></tableParts>"#,
            r#"<tablePart r:id="rI"#,
            XlsxErrorCode::InvalidWorksheet,
            None,
        ),
        (
            "xl/worksheets/sheet1.xml",
            "</row>",
            "</rows>",
            XlsxErrorCode::InvalidWorksheet,
            None,
        ),
        (
            "xl/worksheets/sheet1.xml",
            "<sheetData>",
            "<!-- open<sheetData>",
            XlsxErrorCode::InvalidWorksheet,
            None,
        ),
        (
            "xl/worksheets/sheet1.xml",
            "<sheetData>",
            "<!-- a -- b --><sheetData>",
            XlsxErrorCode::InvalidWorksheet,
            None,
        ),
        (
            "xl/worksheets/sheet1.xml",
            "<v>1</v>",
            "<v>1 & 2</v>",
            XlsxErrorCode::InvalidWorksheet,
            None,
        ),
        (
            "xl/worksheets/sheet1.xml",
            "<v>1</v>",
            "<v>&bogus;</v>",
            XlsxErrorCode::InvalidWorksheet,
            Some("bogus"),
        ),
        (
            "xl/worksheets/sheet1.xml",
            "<sheetData>",
            "<p:extra/><sheetData>",
            XlsxErrorCode::InvalidWorksheet,
            Some("p"),
        ),
        (
            "xl/worksheets/sheet1.xml",
            r#"<c r="A1">"#,
            r#"<c r="A1" r="A1">"#,
            XlsxErrorCode::InvalidWorksheet,
            None,
        ),
        (
            "xl/worksheets/sheet1.xml",
            r#"<c r="A1">"#,
            "<c r=A1>",
            XlsxErrorCode::InvalidWorksheet,
            None,
        ),
        (
            "xl/worksheets/sheet1.xml",
            "<worksheet ",
            "<!DOCTYPE worksheet><worksheet ",
            XlsxErrorCode::ForbiddenXmlConstruct,
            None,
        ),
        (
            "[Content_Types].xml",
            "</Types>",
            "</Type>",
            XlsxErrorCode::InvalidXml,
            None,
        ),
        (
            "[Content_Types].xml",
            "<Types ",
            "<!-- open<Types ",
            XlsxErrorCode::InvalidXml,
            None,
        ),
        (
            "_rels/.rels",
            r#"Id="rId1""#,
            "Id=rId1",
            XlsxErrorCode::InvalidXml,
            None,
        ),
        (
            "xl/sharedStrings.xml",
            "</si>",
            "</s>",
            XlsxErrorCode::InvalidSharedStrings,
            None,
        ),
        (
            "xl/sharedStrings.xml",
            "<t>Hello</t>",
            "<t>&bogus;</t>",
            XlsxErrorCode::InvalidSharedStrings,
            Some("bogus"),
        ),
        (
            "xl/workbook.xml",
            r#"name="First""#,
            r#"name="A & B""#,
            XlsxErrorCode::InvalidWorkbook,
            None,
        ),
        (
            "xl/styles.xml",
            "<cellXfs ",
            "<p:extra/><cellXfs ",
            XlsxErrorCode::InvalidStyles,
            Some("p"),
        ),
        (
            "xl/tables/table1.xml",
            r#"name="Region""#,
            r#"name="&bogus;""#,
            XlsxErrorCode::InvalidXml,
            None,
        ),
        (
            "xl/tables/table1.xml",
            "</tableColumns>",
            "</tableColumn>",
            XlsxErrorCode::InvalidXml,
            None,
        ),
    ];
    for (part, needle, replacement, code, detail) in cases {
        let archive = archive_with_replaced_part_bytes(part, needle, replacement.as_bytes());
        let error = read_xlsx(Cursor::new(archive), ReadOptions::default())
            .expect_err("malformed XML must fail the read");
        assert_eq!(
            (
                error.code(),
                error.detail(),
                error.source_id().map(|source| source.as_str())
            ),
            (code, detail, Some(part)),
            "{part}: {replacement}"
        );
    }
}

#[test]
fn table_child_sequences_and_filter_column_choice_are_enforced() {
    let invalid_tables = [
        TABLE_ONE.replace(
            "</tableColumns>",
            r#"</tableColumns><autoFilter ref="A1:C3"/>"#,
        ),
        TABLE_ONE.replace(
            "  <tableColumns",
            r#"  <autoFilter ref="A1:C3"><sortState ref="A2:C3"/><filterColumn colId="0"/></autoFilter>
  <tableColumns"#,
        ),
        TABLE_ONE.replace(
            r#"<tableColumn id="1" name="Region"/>"#,
            r#"<tableColumn id="1" name="Region"><totalsRowFormula>1</totalsRowFormula><calculatedColumnFormula>2</calculatedColumnFormula></tableColumn>"#,
        ),
        TABLE_ONE.replace(
            "  <tableColumns",
            r#"  <autoFilter ref="A1:C3"><filterColumn colId="0"><filters/><extLst/></filterColumn></autoFilter>
  <tableColumns"#,
        ),
    ];
    for invalid_table in invalid_tables {
        let archive = build_table_archive(
            SHEET_WITH_TABLE,
            &[
                ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
                ("xl/tables/table1.xml", &invalid_table),
            ],
        );
        let snapshot =
            read_xlsx(Cursor::new(archive), ReadOptions::default()).expect("bounded read");
        assert!(snapshot.table("SalesDisplay").is_none(), "{invalid_table}");
        assert!(
            snapshot
                .diagnostics()
                .iter()
                .any(|diagnostic| diagnostic.code().as_str() == "xlsx.table.invalid")
        );
    }
}

#[test]
fn table_filter_columns_must_stay_inside_the_filter_range() {
    let filter_column_outside_filter_range = TABLE_ONE.replace(
        "  <tableColumns",
        r#"  <autoFilter ref="B1:C3"><filterColumn colId="2"/></autoFilter>
  <tableColumns"#,
    );
    let duplicate_filter_column = TABLE_ONE.replace(
        "  <tableColumns",
        r#"  <autoFilter ref="A1:C3"><filterColumn colId="1"/><filterColumn colId="1"/></autoFilter>
  <tableColumns"#,
    );
    for invalid_table in [filter_column_outside_filter_range, duplicate_filter_column] {
        let archive = build_table_archive(
            SHEET_WITH_TABLE,
            &[
                ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
                ("xl/tables/table1.xml", &invalid_table),
            ],
        );
        let snapshot =
            read_xlsx(Cursor::new(archive), ReadOptions::default()).expect("bounded read");
        assert!(snapshot.table("SalesDisplay").is_none());
        assert_eq!(
            snapshot
                .diagnostics()
                .iter()
                .filter(|diagnostic| diagnostic.code().as_str() == "xlsx.table.invalid")
                .count(),
            1
        );
    }
}

const SHEET_WITH_SORTED_TABLE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"
           xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheetData>
    <row r="1"><c r="A1" t="inlineStr"><is><t>k</t></is></c><c r="B1" t="inlineStr"><is><t>v</t></is></c><c r="C1" t="inlineStr"><is><t>w</t></is></c></row>
    <row r="2"><c r="A2"><v>8</v></c><c r="B2"><v>2</v></c><c r="C2"><v>4</v></c></row>
    <row r="3"><c r="A3"><v>7</v></c><c r="B3"><v>3</v></c><c r="C3"><v>6</v></c></row>
    <row r="4"><c r="A4"><v>6</v></c><c r="B4"><v>4</v></c><c r="C4"><v>8</v></c></row>
    <row r="5"><c r="A5"><v>5</v></c><c r="B5"><v>5</v></c><c r="C5"><v>10</v></c></row>
    <row r="9"><c r="E9"><f>SUM(T[v])</f></c></row>
  </sheetData>
  <tableParts count="1"><tablePart r:id="rId7"/></tableParts>
</worksheet>"#;

// Excel saves sort conditions starting at the header row and, after a table shrinks, sort
// conditions reaching the old last row. Excel 16.115.2 opens such tables, keeps a table sort state
// as written when the table is resized, and reads a filter range reaching outside the table as
// the table's filter range.
const TABLE_SORT_STATE_OUTSIDE: &str =
    r#"<sortState ref="A2:C5"><sortCondition ref="A1:A5"/></sortState>"#;
const FILTER_SORT_STATE_OUTSIDE: &str =
    r#"<sortState ref="A2:C5"><sortCondition ref="B2:B40"/></sortState>"#;

fn table_with_out_of_range_metadata() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<table xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" id="1" name="T" displayName="T" ref="A1:C5">
  <autoFilter ref="A1:C9">{FILTER_SORT_STATE_OUTSIDE}</autoFilter>
  {TABLE_SORT_STATE_OUTSIDE}
  <tableColumns count="3"><tableColumn id="1" name="k"/><tableColumn id="2" name="v"/><tableColumn id="3" name="w"/></tableColumns>
</table>"#
    )
}

fn cell_range(start: &str, end: &str) -> crate::CellRange {
    crate::CellRange::new(address(start), address(end)).expect("range")
}

fn out_of_range_diagnostic_details(diagnostics: &[crate::Diagnostic]) -> Vec<&str> {
    diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.code().as_str() == "xlsx.table.metadata_outside_range")
        .map(|diagnostic| {
            diagnostic
                .message()
                .rsplit_once(": ")
                .expect("diagnostic detail")
                .1
        })
        .collect()
}

#[test]
fn filter_and_sort_ranges_outside_their_owner_keep_the_table() {
    let table = table_with_out_of_range_metadata();
    let archive = build_table_archive(
        SHEET_WITH_SORTED_TABLE,
        &[
            ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
            ("xl/tables/table1.xml", &table),
        ],
    );
    let document =
        open_xlsx_document_bytes(&archive, OpenOptions::default()).expect("document read");
    assert_eq!(
        out_of_range_diagnostic_details(document.workbook().diagnostics()),
        [
            "autoFilter range was read as the table's filter range",
            "autoFilter sortState is preserved but not read",
            "sortState is preserved but not read",
        ]
    );
    let read = document.workbook().table("T").expect("table kept");
    let filter = read.auto_filter().expect("filter");
    assert_eq!(filter.range(), cell_range("A1", "C5"));
    assert!(filter.sort_state().is_none());
    assert!(read.sort_state().is_none());
    let calculation = calculate_workbook(document.workbook(), crate::CalculationOptions::default());
    assert_eq!(
        calculation
            .materialized_cell(crate::CalculationCellId::new(
                SheetId::new(1).expect("sheet"),
                address("E9"),
            ))
            .map(|cell| cell.result()),
        Some(&crate::CalculationCellResult::Value(
            CellValue::number(14.0).expect("finite")
        ))
    );

    let table_id = read.id();
    let mut draft = WorkbookDraft::from_document(&document);
    draft
        .apply_changes(EditBatch::new([
            WorkbookChange::resize_table_rows(
                table_id,
                crate::Row::new(2).expect("first"),
                crate::Row::new(7).expect("last"),
            )
            .expect("resize"),
            WorkbookChange::rename_table_column(
                table_id,
                TableColumnId::new(2).expect("column"),
                TableColumnName::new("value").expect("name"),
            ),
        ]))
        .expect("table edits");
    let edits = crate::write_xlsx_draft_edits_bytes(&draft, crate::WriteOptions::default())
        .expect("minimal write");
    let written = archive_text(edits.bytes(), "xl/tables/table1.xml");
    assert!(written.contains(r#"ref="A1:C7""#), "{written}");
    assert!(
        written.contains(&format!(
            r#"<autoFilter ref="A1:C7">{FILTER_SORT_STATE_OUTSIDE}</autoFilter>"#
        )),
        "{written}"
    );
    assert!(written.contains(TABLE_SORT_STATE_OUTSIDE), "{written}");
    assert!(written.contains(r#"name="value""#), "{written}");
    let reopened = open_xlsx_document_bytes(edits.bytes(), OpenOptions::default()).expect("reopen");
    assert_eq!(
        out_of_range_diagnostic_details(reopened.workbook().diagnostics()),
        [
            "autoFilter sortState is preserved but not read",
            "sortState is preserved but not read",
        ]
    );
    assert_eq!(
        reopened.workbook().table("T").expect("table").range(),
        cell_range("A1", "C7")
    );

    let canonical_draft = WorkbookDraft::from_snapshot_for_test(draft.workbook().clone());
    let calculation = calculate_workbook(
        canonical_draft.workbook(),
        crate::CalculationOptions::default(),
    );
    let canonical = write_xlsx_draft_bytes(
        &canonical_draft,
        &calculation,
        RecalculationWriteOptions::default(),
    )
    .expect("canonical write");
    let canonical_table = archive_text(canonical.bytes(), "xl/tables/table1.xml");
    assert!(!canonical_table.contains("sortState"), "{canonical_table}");
    let reopened =
        open_xlsx_document_bytes(canonical.bytes(), OpenOptions::default()).expect("reopen");
    assert!(out_of_range_diagnostic_details(reopened.workbook().diagnostics()).is_empty());
}

#[test]
fn table_sort_state_rejects_more_than_sixty_four_conditions() {
    let conditions = r#"<sortCondition ref="A2:A3"/>"#.repeat(65);
    let table = TABLE_ONE.replace(
        "  <tableColumns",
        &format!(
            r#"  <sortState ref="A2:C3">{conditions}</sortState>
  <tableColumns"#
        ),
    );
    let archive = build_table_archive(
        SHEET_WITH_TABLE,
        &[
            ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
            ("xl/tables/table1.xml", &table),
        ],
    );
    let snapshot = read_xlsx(Cursor::new(archive), ReadOptions::default()).expect("bounded read");
    assert!(snapshot.table("SalesDisplay").is_none());
    assert_eq!(
        snapshot
            .diagnostics()
            .iter()
            .filter(|diagnostic| diagnostic.code().as_str() == "xlsx.table.invalid")
            .count(),
        1
    );
}

#[test]
fn invalid_table_definitions_are_dropped_with_a_diagnostic() {
    let mismatched = TABLE_ONE.replace(
        r#"<tableColumn id="3" name="Note" totalsRowFunction="none"/>"#,
        "",
    );
    let archive = build_table_archive(
        SHEET_WITH_TABLE,
        &[
            ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
            ("xl/tables/table1.xml", &mismatched),
        ],
    );
    let snapshot =
        read_xlsx(Cursor::new(archive), ReadOptions::default()).expect("read must succeed");
    let first = snapshot.sheet_by_name("First").expect("sheet");
    assert!(first.tables().is_empty());
    assert!(snapshot.table("Sales").is_none());
    assert_eq!(
        snapshot
            .diagnostics()
            .iter()
            .filter(|diagnostic| diagnostic.code().as_str() == "xlsx.table.invalid")
            .count(),
        1
    );
}

#[test]
fn duplicate_table_display_names_drop_the_later_table() {
    let second_table = TABLE_ONE
        .replace(r#"id="1" name="Sales""#, r#"id="2" name="Other""#)
        .replace(
            r#"displayName="SalesDisplay""#,
            r#"displayName="SALESDISPLAY""#,
        );
    let snapshot = read_two_table_archive(&second_table);
    let first = snapshot.sheet_by_name("First").expect("sheet");
    assert_eq!(first.tables().len(), 1);
    assert_eq!(first.tables()[0].display_name().as_str(), "SalesDisplay");
    assert_eq!(
        snapshot
            .diagnostics()
            .iter()
            .filter(|diagnostic| {
                diagnostic.code().as_str() == "xlsx.table.duplicate_display_name"
            })
            .count(),
        1
    );
}

#[test]
fn duplicate_table_ids_and_programmatic_names_drop_the_later_table() {
    let duplicate_id = TABLE_ONE
        .replace(r#"name="Sales""#, r#"name="Other""#)
        .replace(
            r#"displayName="SalesDisplay""#,
            r#"displayName="OtherDisplay""#,
        );
    let snapshot = read_two_table_archive(&duplicate_id);
    let first = snapshot.sheet_by_name("First").expect("sheet");
    assert_eq!(first.tables().len(), 1);
    assert_eq!(
        snapshot
            .diagnostics()
            .iter()
            .filter(|diagnostic| diagnostic.code().as_str() == "xlsx.table.duplicate_id")
            .count(),
        1
    );

    let duplicate_programmatic_name = TABLE_ONE
        .replace(r#"id="1" name="Sales""#, r#"id="2" name="SALES""#)
        .replace(
            r#"displayName="SalesDisplay""#,
            r#"displayName="OtherDisplay""#,
        );
    let snapshot = read_two_table_archive(&duplicate_programmatic_name);
    let first = snapshot.sheet_by_name("First").expect("sheet");
    assert_eq!(first.tables().len(), 1);
    assert_eq!(
        snapshot
            .diagnostics()
            .iter()
            .filter(|diagnostic| {
                diagnostic.code().as_str() == "xlsx.table.duplicate_programmatic_name"
            })
            .count(),
        1
    );
}

#[test]
fn overlapping_table_ranges_drop_one_table_with_a_diagnostic() {
    let overlapping = TABLE_ONE
        .replace(r#"id="1" name="Sales""#, r#"id="2" name="Other""#)
        .replace(
            r#"displayName="SalesDisplay""#,
            r#"displayName="OtherDisplay""#,
        );
    let snapshot = read_two_table_archive(&overlapping);
    let first = snapshot.sheet_by_name("First").expect("sheet");
    assert_eq!(first.tables().len(), 1);
    assert_eq!(
        snapshot
            .diagnostics()
            .iter()
            .filter(|diagnostic| diagnostic.code().as_str() == "xlsx.table.overlap")
            .count(),
        1
    );
}

#[test]
fn overlapping_table_does_not_reserve_identity_from_a_later_valid_table() {
    let overlapping = TABLE_ONE
        .replace(r#"id="1" name="Sales""#, r#"id="2" name="Other""#)
        .replace(
            r#"displayName="SalesDisplay""#,
            r#"displayName="OtherDisplay""#,
        );
    let later_valid = overlapping.replace(r#"ref="A1:C4""#, r#"ref="E1:G4""#);
    let snapshot = read_three_table_archive(&overlapping, &later_valid);
    let first = snapshot.sheet_by_name("First").expect("sheet");
    assert_eq!(first.tables().len(), 2);
    assert_eq!(first.tables()[0].id().get(), 1);
    assert_eq!(first.tables()[1].id().get(), 2);
    assert_eq!(first.tables()[1].range().start().to_string(), "E1");
    assert_eq!(
        snapshot
            .diagnostics()
            .iter()
            .filter(|diagnostic| diagnostic.code().as_str() == "xlsx.table.overlap")
            .count(),
        1
    );
    assert!(
        snapshot.diagnostics().iter().all(|diagnostic| {
            !matches!(
                diagnostic.code().as_str(),
                "xlsx.table.duplicate_id"
                    | "xlsx.table.duplicate_display_name"
                    | "xlsx.table.duplicate_programmatic_name"
            )
        }),
        "the discarded table must not reserve its identities"
    );
}

#[test]
fn table_display_names_conflicting_with_defined_names_are_dropped() {
    let workbook = WORKBOOK.replace(
        "  <calcPr",
        "  <definedNames><definedName name=\"SALESDISPLAY\">1</definedName></definedNames>\n  <calcPr",
    );
    let archive = build_table_archive_with_workbook(
        &workbook,
        SHEET_WITH_TABLE,
        &[
            ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
            ("xl/tables/table1.xml", TABLE_ONE),
        ],
    );
    let snapshot = read_xlsx(Cursor::new(archive), ReadOptions::default()).expect("read");
    assert!(
        snapshot
            .sheet_by_name("First")
            .expect("sheet")
            .tables()
            .is_empty()
    );
    assert_eq!(
        snapshot
            .diagnostics()
            .iter()
            .filter(|diagnostic| {
                diagnostic.code().as_str() == "xlsx.table.display_name_conflict"
            })
            .count(),
        1
    );
}

#[test]
fn required_table_and_column_ids_are_validated() {
    let invalid_tables = [
        TABLE_ONE.replace(r#" id="1""#, ""),
        TABLE_ONE.replace(r#"id="1""#, r#"id="0""#),
        TABLE_ONE.replace(r#"<tableColumn id="1""#, r#"<tableColumn id="0""#),
        TABLE_ONE.replace(r#"tableColumns count="3""#, r#"tableColumns count="bad""#),
    ];
    for invalid_table in invalid_tables {
        let archive = build_table_archive(
            SHEET_WITH_TABLE,
            &[
                ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
                ("xl/tables/table1.xml", &invalid_table),
            ],
        );
        let snapshot =
            read_xlsx(Cursor::new(archive), ReadOptions::default()).expect("read must succeed");
        assert!(
            snapshot
                .sheet_by_name("First")
                .expect("sheet")
                .tables()
                .is_empty()
        );
        assert_eq!(
            snapshot
                .diagnostics()
                .iter()
                .filter(|diagnostic| diagnostic.code().as_str() == "xlsx.table.invalid")
                .count(),
            1
        );
    }
}

#[test]
fn optional_and_mismatched_table_column_counts_use_the_declared_children() {
    for (table_xml, expected_normalization_count) in [
        (
            TABLE_ONE.replace(r#"tableColumns count="3""#, "tableColumns"),
            0,
        ),
        (
            TABLE_ONE.replace(r#"tableColumns count="3""#, r#"tableColumns count="2""#),
            1,
        ),
    ] {
        let archive = build_table_archive(
            SHEET_WITH_TABLE,
            &[
                ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
                ("xl/tables/table1.xml", &table_xml),
            ],
        );
        let snapshot =
            read_xlsx(Cursor::new(archive), ReadOptions::default()).expect("read must succeed");
        let table = snapshot.table("SalesDisplay").expect("valid table");
        assert_eq!(table.columns().len(), 3);
        assert_eq!(
            snapshot
                .diagnostics()
                .iter()
                .filter(|diagnostic| diagnostic.code().as_str() == "xlsx.table.normalized")
                .count(),
            expected_normalization_count
        );
    }
}

#[test]
fn unresolved_table_relationship_is_dropped_with_a_diagnostic() {
    let archive = build_table_archive(SHEET_WITH_TABLE, &[]);
    let snapshot = read_xlsx(Cursor::new(archive), ReadOptions::default()).expect("read");
    let first = snapshot.sheet_by_name("First").expect("sheet");
    assert!(first.tables().is_empty());
    assert_eq!(
        snapshot
            .diagnostics()
            .iter()
            .filter(|diagnostic| diagnostic.code().as_str() == "xlsx.table.invalid")
            .count(),
        1
    );
}

#[test]
fn table_read_limits_fail_the_read_with_dedicated_codes() {
    let archive = build_table_archive(
        SHEET_WITH_TABLE,
        &[
            ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
            ("xl/tables/table1.xml", TABLE_ONE),
        ],
    );
    let columns_limit = ReadLimits::default()
        .with_max_table_columns(2)
        .expect("limit");
    let error = read_xlsx(
        Cursor::new(archive.clone()),
        ReadOptions::new(columns_limit),
    )
    .expect_err("three columns must exceed a limit of two");
    assert_eq!(error.code(), XlsxErrorCode::TooManyTableColumns);
    assert_eq!(error.observed(), Some(3));

    let name_limit = ReadLimits::default()
        .with_max_table_name_bytes(4)
        .expect("limit");
    let error = read_xlsx(Cursor::new(archive), ReadOptions::new(name_limit))
        .expect_err("'Sales' must exceed a four-byte name limit");
    assert_eq!(error.code(), XlsxErrorCode::TableNameTooLarge);
    assert_eq!(error.observed(), Some("Sales".len() as u64));

    let sheet = SHEET_WITH_TABLE.replace(
        r#"<tableParts count="1"><tablePart r:id="rId7"/></tableParts>"#,
        r#"<tableParts count="2"><tablePart r:id="rId7"/><tablePart r:id="rId7"/></tableParts>"#,
    );
    let archive = build_table_archive(
        &sheet,
        &[
            ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
            ("xl/tables/table1.xml", TABLE_ONE),
        ],
    );
    let tables_limit = ReadLimits::default().with_max_tables(1).expect("limit");
    let error = read_xlsx(Cursor::new(archive), ReadOptions::new(tables_limit))
        .expect_err("two referenced parts must exceed a limit of one");
    assert_eq!(error.code(), XlsxErrorCode::TooManyTables);
    assert_eq!(error.observed(), Some(2));

    let missing_relationship_ids = SHEET_WITH_TABLE.replace(
        r#"<tableParts count="1"><tablePart r:id="rId7"/></tableParts>"#,
        r#"<tableParts count="2"><tablePart/><tablePart/></tableParts>"#,
    );
    let archive = build_table_archive(&missing_relationship_ids, &[]);
    let error = read_xlsx(Cursor::new(archive), ReadOptions::new(tables_limit))
        .expect_err("invalid declarations must still consume the table budget");
    assert_eq!(error.code(), XlsxErrorCode::TooManyTables);

    let duplicate_columns = TABLE_ONE.replace(
        "</tableColumns>",
        r#"</tableColumns><tableColumns count="3"><tableColumn id="8" name="A"/><tableColumn id="9" name="B"/><tableColumn id="10" name="C"/></tableColumns>"#,
    );
    let archive = build_table_archive(
        SHEET_WITH_TABLE,
        &[
            ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
            ("xl/tables/table1.xml", &duplicate_columns),
        ],
    );
    let error = read_xlsx(Cursor::new(archive), ReadOptions::new(columns_limit))
        .expect_err("columns in duplicate containers must still consume the column budget");
    assert_eq!(error.code(), XlsxErrorCode::TooManyTableColumns);

    let archive = build_table_archive(
        SHEET_WITH_TABLE,
        &[
            ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
            ("xl/tables/table1.xml", TABLE_WITH_METADATA),
        ],
    );
    let formula_limit = ReadLimits::default()
        .with_max_formula_bytes(5)
        .expect("limit");
    let error = read_xlsx(
        Cursor::new(archive.clone()),
        ReadOptions::new(formula_limit),
    )
    .expect_err("table formulas must use the per-formula budget");
    assert_eq!(error.code(), XlsxErrorCode::FormulaTooLarge);
    assert_eq!(error.observed(), Some("[@Amount]*2".len() as u64));

    let total_formula_limit = ReadLimits::default()
        .with_max_total_formula_bytes(20)
        .expect("limit");
    let error = read_xlsx(Cursor::new(archive), ReadOptions::new(total_formula_limit))
        .expect_err("table formulas must use the workbook formula budget");
    assert_eq!(error.code(), XlsxErrorCode::TotalFormulaBytesTooLarge);
    assert_eq!(
        error.observed(),
        Some(("[@Amount]*2".len() + "SUBTOTAL(109,[Amount])".len()) as u64)
    );

    for invalid_table in [
        TABLE_WITH_METADATA.replacen(r#"id="1""#, r#"id="0""#, 1),
        TABLE_WITH_METADATA.replacen(r#"<tableColumn id="5""#, r#"<tableColumn id="0""#, 1),
    ] {
        let archive = build_table_archive(
            SHEET_WITH_TABLE,
            &[
                ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
                ("xl/tables/table1.xml", &invalid_table),
            ],
        );
        let error = read_xlsx(
            Cursor::new(archive.clone()),
            ReadOptions::new(formula_limit),
        )
        .expect_err("invalid tables must still consume the per-formula budget");
        assert_eq!(error.code(), XlsxErrorCode::FormulaTooLarge);

        let error = read_xlsx(Cursor::new(archive), ReadOptions::new(total_formula_limit))
            .expect_err("invalid tables must still consume the total formula budget");
        assert_eq!(error.code(), XlsxErrorCode::TotalFormulaBytesTooLarge);
    }
}

#[test]
fn table_filter_resource_limits_are_exact_and_apply_to_invalid_tables() {
    let one_filter = TABLE_ONE.replace(
        "  <tableColumns",
        r#"  <autoFilter ref="A1:C3"><filterColumn colId="0"><filters><filter val="é"/></filters></filterColumn></autoFilter>
  <tableColumns"#,
    );
    let two_filters = one_filter.replace(
        r#"<filter val="é"/>"#,
        r#"<filter val="é"/><filter val="B"/>"#,
    );
    let archive_for = |table: &str| {
        build_table_archive(
            SHEET_WITH_TABLE,
            &[
                ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
                ("xl/tables/table1.xml", table),
            ],
        )
    };

    let item_limit = ReadLimits::default()
        .with_max_table_filter_items(2)
        .expect("limit");
    let snapshot = read_xlsx(
        Cursor::new(archive_for(&two_filters)),
        ReadOptions::new(item_limit),
    )
    .expect("two filter items are exactly at the limit");
    assert!(snapshot.table("SalesDisplay").is_some());
    let item_limit = ReadLimits::default()
        .with_max_table_filter_items(1)
        .expect("limit");
    let error = read_xlsx(
        Cursor::new(archive_for(&two_filters)),
        ReadOptions::new(item_limit),
    )
    .expect_err("two filter items must exceed a limit of one");
    assert_eq!(error.code(), XlsxErrorCode::TooManyTableFilterItems);
    assert_eq!(error.observed(), Some(2));

    let text_limit = ReadLimits::default()
        .with_max_table_filter_text_bytes(8)
        .expect("limit");
    let snapshot = read_xlsx(
        Cursor::new(archive_for(&one_filter)),
        ReadOptions::new(text_limit),
    )
    .expect("five ref bytes, one colId byte, and two UTF-8 value bytes are at the limit");
    assert!(snapshot.table("SalesDisplay").is_some());
    let text_limit = ReadLimits::default()
        .with_max_table_filter_text_bytes(7)
        .expect("limit");
    let error = read_xlsx(
        Cursor::new(archive_for(&one_filter)),
        ReadOptions::new(text_limit),
    )
    .expect_err("filter text must use decoded UTF-8 byte length");
    assert_eq!(error.code(), XlsxErrorCode::TableFilterTextTooLarge);
    assert_eq!(error.observed(), Some(8));

    let invalid_table = two_filters.replacen(r#"id="1""#, r#"id="0""#, 1);
    let error = read_xlsx(
        Cursor::new(archive_for(&invalid_table)),
        ReadOptions::new(item_limit),
    )
    .expect_err("invalid tables must still consume the filter-item budget");
    assert_eq!(error.code(), XlsxErrorCode::TooManyTableFilterItems);
    let invalid_table = one_filter.replacen(r#"id="1""#, r#"id="0""#, 1);
    let error = read_xlsx(
        Cursor::new(archive_for(&invalid_table)),
        ReadOptions::new(text_limit),
    )
    .expect_err("invalid tables must still consume the filter-text budget");
    assert_eq!(error.code(), XlsxErrorCode::TableFilterTextTooLarge);

    let invalid_filter_range = two_filters.replace(r#"ref="A1:C3""#, r#"ref="invalid""#);
    let error = read_xlsx(
        Cursor::new(archive_for(&invalid_filter_range)),
        ReadOptions::new(item_limit),
    )
    .expect_err("invalid autoFilter ranges must not bypass descendant item accounting");
    assert_eq!(error.code(), XlsxErrorCode::TooManyTableFilterItems);

    let invalid_sort_range = TABLE_ONE.replace(
        "  <tableColumns",
        r#"  <autoFilter ref="A1:C3"><sortState ref="bad"><sortCondition ref="A2:A3" customList="01234567890123456789012345678901"/></sortState></autoFilter>
  <tableColumns"#,
    );
    let descendant_text_limit = ReadLimits::default()
        .with_max_table_filter_text_bytes(20)
        .expect("limit");
    let error = read_xlsx(
        Cursor::new(archive_for(&invalid_sort_range)),
        ReadOptions::new(descendant_text_limit),
    )
    .expect_err("invalid sort ranges must not bypass descendant text accounting");
    assert_eq!(error.code(), XlsxErrorCode::TableFilterTextTooLarge);
}

#[test]
fn nested_table_formula_text_consumes_formula_budgets() {
    let nested_formula = TABLE_WITH_METADATA.replace("[@Amount]*2", "A<future>123456</future>B");
    let archive = build_table_archive(
        SHEET_WITH_TABLE,
        &[
            ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
            ("xl/tables/table1.xml", &nested_formula),
        ],
    );
    let formula_limit = ReadLimits::default()
        .with_max_formula_bytes(5)
        .expect("limit");
    let error = read_xlsx(
        Cursor::new(archive.clone()),
        ReadOptions::new(formula_limit),
    )
    .expect_err("nested markup text must consume the per-formula budget");
    assert_eq!(error.code(), XlsxErrorCode::FormulaTooLarge);

    let total_limit = ReadLimits::default()
        .with_max_total_formula_bytes(5)
        .expect("limit");
    let error = read_xlsx(Cursor::new(archive), ReadOptions::new(total_limit))
        .expect_err("nested markup text must consume the total formula budget");
    assert_eq!(error.code(), XlsxErrorCode::TotalFormulaBytesTooLarge);
}

#[test]
fn tables_survive_edit_write_reopen() {
    let source = build_table_archive(
        SHEET_WITH_TABLE,
        &[
            ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
            ("xl/tables/table1.xml", TABLE_WITH_METADATA),
        ],
    );
    let document =
        open_xlsx_document_bytes(&source, OpenOptions::default()).expect("source document");
    let source_table = document
        .workbook()
        .table("SalesDisplay")
        .expect("source table")
        .clone();
    let sheet_id = SheetId::new(1).expect("sheet");
    let mut draft = WorkbookDraft::from_document(&document);
    let semantic_revision = draft.semantic_revision();
    draft
        .set_cell_value(
            sheet_id,
            address("A2"),
            CellValue::Number(crate::FiniteNumber::new(9.0).expect("finite")),
        )
        .expect("edit");
    assert_eq!(draft.semantic_revision(), semantic_revision + 1);
    let calculation = calculate_workbook(draft.workbook(), crate::CalculationOptions::default());
    let output = write_xlsx_draft_bytes(&draft, &calculation, RecalculationWriteOptions::default())
        .expect("write");
    let reopened =
        open_xlsx_document_bytes(output.bytes(), OpenOptions::default()).expect("reopen");
    let table = reopened
        .workbook()
        .table("SalesDisplay")
        .expect("table survives");
    assert_eq!(table, &source_table);
    assert_eq!(table.table_type(), crate::TableType::QueryTable);
    assert!(
        table.columns()[1]
            .calculated_column_formula()
            .expect("calculated formula")
            .is_array()
    );
    let first = reopened.workbook().sheet_by_name("First").expect("sheet");
    assert_eq!(first.tables().len(), 1);
    assert_eq!(
        literal(first, "A2"),
        &CellValue::Number(crate::FiniteNumber::new(9.0).expect("finite")),
        "the edit itself must survive the rewrite"
    );
    let worksheet = archive_text(output.bytes(), "xl/worksheets/sheet1.xml");
    assert!(worksheet.contains("<tableParts"), "{worksheet}");
    let table_part = archive_text(output.bytes(), "xl/tables/table1.xml");
    assert!(
        table_part.contains("displayName=\"SalesDisplay\""),
        "{table_part}"
    );
    let draft_table = draft
        .workbook()
        .table("SalesDisplay")
        .expect("draft keeps table");
    assert_eq!(draft_table.columns().len(), 3);
}

#[test]
fn source_linked_table_authoring_patches_stable_parts_and_preserves_unknown_metadata() {
    let sheet = SHEET_WITH_TABLE.replace(
        r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><v>2</v></c><c r="C1"><v>3</v></c></row></sheetData>"#,
        r#"<sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Region</t></is></c><c r="B1" t="inlineStr"><is><t>Amount</t></is></c><c r="C1" t="inlineStr"><is><t>Note</t></is></c></row></sheetData>"#,
    );
    let opaque_table = TABLE_WITH_METADATA
        .replace(
        r#"totalsRowShown="1""#,
        r#"totalsRowShown="1" published="1""#,
        )
        .replace(
            "</table>",
            r#"<extLst><ext uri="opaque"><x:autoFilter xmlns:x="urn:test" ref="KEEP-AUTO"><x:sortState ref="KEEP-NESTED"/></x:autoFilter><x:sortState xmlns:x="urn:test" ref="KEEP-SORT"><x:sortCondition ref="KEEP-CONDITION"/></x:sortState><x:tableColumn xmlns:x="urn:test" id="5" name="KEEP-COLUMN"><x:calculatedColumnFormula>KEEP-FORMULA</x:calculatedColumnFormula></x:tableColumn></ext></extLst></table>"#,
        );
    let source = build_table_archive(
        &sheet,
        &[
            ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
            ("xl/tables/table1.xml", &opaque_table),
        ],
    );
    let document =
        open_xlsx_document_bytes(&source, OpenOptions::default()).expect("source document");
    let table_id = TableId::new(1).expect("table ID");
    let mut draft = WorkbookDraft::from_document(&document);
    let receipt = draft
        .apply_changes(EditBatch::new([
            WorkbookChange::rename_table(table_id, TableName::new("Orders").expect("table name")),
            WorkbookChange::rename_table_column(
                table_id,
                TableColumnId::new(5).expect("column ID"),
                TableColumnName::new("Gross.Amount").expect("column name"),
            ),
        ]))
        .expect("table edits");
    assert_eq!(receipt.changed_table_ids(), [table_id]);
    let calculation = calculate_workbook(draft.workbook(), crate::CalculationOptions::default());
    let output = write_xlsx_draft_bytes(&draft, &calculation, RecalculationWriteOptions::default())
        .expect("source-linked write");
    let table_part = archive_text(output.bytes(), "xl/tables/table1.xml");
    assert!(table_part.contains(r#"name="Orders""#), "{table_part}");
    assert!(
        table_part.contains(r#"displayName="Orders""#),
        "{table_part}"
    );
    assert!(
        table_part.contains(r#"name="Gross.Amount""#),
        "{table_part}"
    );
    assert!(table_part.contains(r#"published="1""#), "{table_part}");
    assert!(
        table_part.contains(r#"<x:autoFilter xmlns:x="urn:test" ref="KEEP-AUTO"><x:sortState ref="KEEP-NESTED"/></x:autoFilter>"#),
        "{table_part}"
    );
    assert!(
        table_part.contains(r#"<x:sortState xmlns:x="urn:test" ref="KEEP-SORT"><x:sortCondition ref="KEEP-CONDITION"/></x:sortState>"#),
        "{table_part}"
    );
    assert!(
        table_part.contains(r#"<x:tableColumn xmlns:x="urn:test" id="5" name="KEEP-COLUMN"><x:calculatedColumnFormula>KEEP-FORMULA</x:calculatedColumnFormula></x:tableColumn>"#),
        "{table_part}"
    );
    assert!(
        table_part.contains(r#">[@[Gross.Amount]]*2</calculatedColumnFormula>"#),
        "{table_part}"
    );
    assert!(
        table_part.contains(r#">SUBTOTAL(109,[[Gross.Amount]])</totalsRowFormula>"#),
        "{table_part}"
    );
    let reopened =
        open_xlsx_document_bytes(output.bytes(), OpenOptions::default()).expect("reopen");
    let table = reopened.workbook().table_by_id(table_id).expect("table");
    assert_eq!(table.display_name().as_str(), "Orders");
    assert_eq!(table.columns()[1].name(), "Gross.Amount");
    assert!(table.has_opaque_metadata());
    let first = reopened.workbook().sheet_by_name("First").expect("sheet");
    assert!(matches!(
        first.cell(address("B1")).expect("header").content(),
        CellContent::Literal(CellValue::Text(value)) if value == "Gross.Amount"
    ));
}

#[test]
fn opaque_table_part_survives_a_source_linked_cell_edit_byte_identically() {
    let opaque_table =
        TABLE_WITH_METADATA.replace(r#"ref="A1:C4""#, r#"ref="A1:C4" published="1""#);
    let source = build_table_archive(
        SHEET_WITH_TABLE,
        &[
            ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
            ("xl/tables/table1.xml", &opaque_table),
        ],
    );
    let document =
        open_xlsx_document_bytes(&source, OpenOptions::default()).expect("source document");
    assert!(
        document
            .workbook()
            .table("SalesDisplay")
            .expect("opaque table")
            .has_opaque_metadata()
    );

    let mut draft = WorkbookDraft::from_document(&document);
    draft
        .set_cell_value(
            SheetId::new(1).expect("sheet"),
            address("A2"),
            CellValue::Number(crate::FiniteNumber::new(7.0).expect("finite")),
        )
        .expect("cell edit");
    let calculation = calculate_workbook(draft.workbook(), crate::CalculationOptions::default());
    let output = write_xlsx_draft_bytes(&draft, &calculation, RecalculationWriteOptions::default())
        .expect("source-linked write");

    assert_eq!(
        archive_text(&source, "xl/tables/table1.xml"),
        archive_text(output.bytes(), "xl/tables/table1.xml"),
        "an unrelated cell edit must not rewrite opaque table XML"
    );
    let reopened =
        open_xlsx_document_bytes(output.bytes(), OpenOptions::default()).expect("reopen");
    assert!(
        reopened
            .workbook()
            .table("SalesDisplay")
            .expect("reopened table")
            .has_opaque_metadata()
    );
}

#[test]
fn preserved_write_keeps_table_and_merge_parts_byte_identical() {
    let sheet = SHEET_WITH_TABLE.replace(
        "<tableParts",
        r#"<mergeCells count="1"><mergeCell ref="A2:B3"/></mergeCells><tableParts"#,
    );
    let source = build_table_archive(
        &sheet,
        &[
            ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
            ("xl/tables/table1.xml", TABLE_ONE),
        ],
    );
    let document =
        open_xlsx_document_bytes(&source, OpenOptions::default()).expect("source document");
    let output = crate::write_preserved_xlsx_bytes(&document, crate::WriteOptions::default())
        .expect("preserved write");
    for part in [
        "xl/tables/table1.xml",
        "xl/worksheets/sheet1.xml",
        "xl/worksheets/_rels/sheet1.xml.rels",
    ] {
        assert_eq!(
            archive_text(&source, part),
            archive_text(&output, part),
            "{part} must round-trip byte-identically"
        );
    }
    let reopened =
        open_xlsx_document_bytes(&output, OpenOptions::default()).expect("reopened output");
    let first = reopened.workbook().sheet_by_name("First").expect("sheet");
    assert_eq!(first.tables().len(), 1);
    assert_eq!(first.merged_ranges().len(), 1);
}

#[test]
fn table_name_defaults_to_display_name_and_unknown_totals_functions_drop_the_table() {
    let unnamed = TABLE_ONE.replace(r#" name="Sales""#, "");
    let archive = build_table_archive(
        SHEET_WITH_TABLE,
        &[
            ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
            ("xl/tables/table1.xml", &unnamed),
        ],
    );
    let snapshot = read_xlsx(Cursor::new(archive), ReadOptions::default()).expect("read");
    assert_eq!(
        snapshot
            .table("SalesDisplay")
            .expect("name defaults to displayName")
            .name()
            .as_str(),
        "SalesDisplay"
    );

    let unknown_totals =
        TABLE_ONE.replace(r#"totalsRowFunction="sum""#, r#"totalsRowFunction="bogus""#);
    let archive = build_table_archive(
        SHEET_WITH_TABLE,
        &[
            ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
            ("xl/tables/table1.xml", &unknown_totals),
        ],
    );
    let snapshot = read_xlsx(Cursor::new(archive), ReadOptions::default()).expect("read");
    assert!(snapshot.table("Sales").is_none());
    assert_eq!(
        snapshot
            .diagnostics()
            .iter()
            .filter(|diagnostic| diagnostic.code().as_str() == "xlsx.table.invalid")
            .count(),
        1
    );
}

#[test]
fn merged_ranges_survive_edit_write_reopen() {
    let sheet = SHEET_ONE.replace(
        "</worksheet>",
        r#"<mergeCells count="2"><mergeCell ref="A2:B3"/><mergeCell ref="D5:D7"/></mergeCells></worksheet>"#,
    );
    let source = build_archive(&sheet, SHARED_STRINGS);
    let document =
        open_xlsx_document_bytes(&source, OpenOptions::default()).expect("source document");
    let sheet_id = SheetId::new(1).expect("sheet");
    let mut draft = WorkbookDraft::from_document(&document);
    draft
        .set_cell_value(
            sheet_id,
            address("G1"),
            CellValue::Number(crate::FiniteNumber::new(7.0).expect("finite")),
        )
        .expect("edit");
    let calculation = calculate_workbook(draft.workbook(), crate::CalculationOptions::default());
    let output = write_xlsx_draft_bytes(&draft, &calculation, RecalculationWriteOptions::default())
        .expect("write");
    let reopened =
        open_xlsx_document_bytes(output.bytes(), OpenOptions::default()).expect("reopen");
    let first = reopened
        .workbook()
        .sheet_by_name("First")
        .expect("reopened sheet");
    let ranges: Vec<String> = first
        .merged_ranges()
        .iter()
        .map(|range| format!("{}:{}", range.start(), range.end()))
        .collect();
    assert_eq!(ranges, vec!["A2:B3", "D5:D7"]);
    let worksheet = archive_text(output.bytes(), "xl/worksheets/sheet1.xml");
    assert!(worksheet.contains("<mergeCells"), "{worksheet}");
}

#[test]
fn cells_created_by_table_and_dynamic_formula_edits_take_their_row_or_column_style() {
    let sheet = r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"
           xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <cols><col min="2" max="2" style="1"/></cols>
  <sheetData>
    <row r="1" s="2" customFormat="1"><c r="B1" t="inlineStr"><is><t>Amount</t></is></c></row>
    <row r="2"><c r="A2"><v>1</v></c><c r="B2"><f>[@Region]</f><v>1</v></c></row>
    <row r="3" s="2" customFormat="1"/>
  </sheetData>
  <tableParts count="1"><tablePart r:id="rId7"/></tableParts>
</worksheet>"#;
    let table = r#"<?xml version="1.0" encoding="UTF-8"?>
<table xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" id="1" name="Sales" displayName="Sales" ref="A1:B2">
  <tableColumns count="2">
    <tableColumn id="1" name="Region"/>
    <tableColumn id="2" name="Amount"><calculatedColumnFormula>[@Region]</calculatedColumnFormula></tableColumn>
  </tableColumns>
</table>"#;
    let source = build_table_archive(
        sheet,
        &[
            ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_ONE_TABLE_RELS),
            ("xl/tables/table1.xml", table),
        ],
    );
    let document =
        open_xlsx_document_bytes(&source, OpenOptions::default()).expect("source document");
    let sheet_id = SheetId::new(1).expect("sheet");
    let table_id = TableId::new(1).expect("table ID");

    // Renaming the first column writes its missing header A1 into row 1, and growing the table
    // writes its calculated column into B3 (row 3 is formatted) and B4 (only column B is).
    let mut draft = WorkbookDraft::from_document(&document);
    draft
        .apply_changes(EditBatch::new([
            WorkbookChange::rename_table_column(
                table_id,
                TableColumnId::new(1).expect("column ID"),
                TableColumnName::new("Area").expect("column name"),
            ),
            WorkbookChange::resize_table_rows(
                table_id,
                crate::Row::new(2).expect("first row"),
                crate::Row::new(4).expect("last row"),
            )
            .expect("resize"),
        ]))
        .expect("table edits");
    let calculation = calculate_workbook(draft.workbook(), crate::CalculationOptions::default());
    let output = write_xlsx_draft_bytes(&draft, &calculation, RecalculationWriteOptions::default())
        .expect("write");
    let worksheet = archive_text(output.bytes(), "xl/worksheets/sheet1.xml");
    for written in [
        r#"<c r="A1" s="2""#,
        r#"<c r="B2" t="n">"#,
        r#"<c r="B3" s="2""#,
        r#"<c r="B4" s="1""#,
    ] {
        assert!(worksheet.contains(written), "{written} in {worksheet}");
    }
    let reopened =
        open_xlsx_document_bytes(output.bytes(), OpenOptions::default()).expect("reopen");
    let first = reopened.workbook().sheet_by_name("First").expect("sheet");
    for (name, id) in [("A1", 46), ("B2", 0), ("B3", 46), ("B4", 164)] {
        assert_eq!(cell(first, name).number_format().id(), id, "{name}");
    }

    let mut draft = WorkbookDraft::from_document(&document);
    draft
        .set_cell_dynamic_formula(
            sheet_id,
            address("D3"),
            crate::FormulaText::from_xlsx("SEQUENCE(1)").expect("formula"),
            None,
        )
        .expect("dynamic formula");
    let first = draft.workbook().sheet_by_id(sheet_id).expect("sheet");
    assert_eq!(cell(first, "D3").number_format().id(), 46);
}

#[test]
fn unresolvable_row_column_and_blank_cell_styles_leave_new_cells_the_next_style() {
    // Row 1 and column B name no cellXfs entry, the second and third spans have an invalid `min`
    // and `style`, and row 2 has an invalid customFormat. None of them fails the open; a new
    // cell falls back to the next rule.
    let sheet = r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <cols>
    <col min="1" max="1" style="1"/>
    <col min="2" max="2" style="9"/>
    <col min="0" max="3" style="2"/>
    <col min="3" max="3" style="x"/>
  </cols>
  <sheetData>
    <row r="1" s="9" customFormat="1"/>
    <row r="2" s="2" customFormat="yes"/>
    <row r="3" s="2" customFormat="1"/>
  </sheetData>
</worksheet>"#;
    let document = open_xlsx_document_bytes(
        &build_archive(sheet, SHARED_STRINGS),
        OpenOptions::default(),
    )
    .expect("unresolvable styles are ignored");
    let sheet_id = SheetId::new(1).expect("sheet");
    let value = || CellValue::Number(crate::FiniteNumber::new(1.0).expect("finite"));
    let mut draft = WorkbookDraft::from_document(&document);
    for name in ["A1", "B1", "C1", "A2", "B3"] {
        draft
            .set_cell_value(sheet_id, address(name), value())
            .expect("new cell");
    }
    let calculation = calculate_workbook(draft.workbook(), crate::CalculationOptions::default());
    let output = write_xlsx_draft_bytes(&draft, &calculation, RecalculationWriteOptions::default())
        .expect("write");
    let worksheet = archive_text(output.bytes(), "xl/worksheets/sheet1.xml");
    for written in [
        r#"<c r="A1" s="1">"#,
        r#"<c r="B1">"#,
        r#"<c r="C1">"#,
        r#"<c r="A2" s="1">"#,
        r#"<c r="B3" s="2">"#,
    ] {
        assert!(worksheet.contains(written), "{written} in {worksheet}");
    }
    let reopened =
        open_xlsx_document_bytes(output.bytes(), OpenOptions::default()).expect("reopen");
    let first = reopened.workbook().sheet_by_name("First").expect("sheet");
    for (name, id) in [("A1", 164), ("B1", 0), ("C1", 0), ("A2", 164), ("B3", 46)] {
        assert_eq!(cell(first, name).number_format().id(), id, "{name}");
    }

    // A customFormat row without `r` and a blank cell naming no cellXfs entry record nothing
    // either.
    let sheet = sheet.replace(
        r#"<row r="3" s="2" customFormat="1"/>"#,
        r#"<row r="3"><c r="D3" s="9"/></row><row s="2" customFormat="1"/>"#,
    );
    let document = open_xlsx_document_bytes(
        &build_archive(&sheet, SHARED_STRINGS),
        OpenOptions::default(),
    )
    .expect("unresolvable styles are ignored");
    let mut draft = WorkbookDraft::from_document(&document);
    draft
        .set_cell_value(sheet_id, address("D3"), value())
        .expect("new cell");
    let first = draft.workbook().sheet_by_id(sheet_id).expect("sheet");
    assert_eq!(cell(first, "D3").number_format().id(), 0);
}

fn build_archive(sheet_one: &str, shared_strings: &str) -> Vec<u8> {
    build_archive_with_sheets(sheet_one, SHEET_TWO, shared_strings)
}

fn build_archive_with_sheets(sheet_one: &str, sheet_two: &str, shared_strings: &str) -> Vec<u8> {
    let entries = [
        ("[Content_Types].xml", CONTENT_TYPES),
        ("_rels/.rels", ROOT_RELATIONSHIPS),
        ("xl/workbook.xml", WORKBOOK),
        ("xl/_rels/workbook.xml.rels", WORKBOOK_RELATIONSHIPS),
        ("xl/styles.xml", STYLES),
        ("xl/sharedStrings.xml", shared_strings),
        ("xl/worksheets/sheet1.xml", sheet_one),
        ("xl/worksheets/sheet2.xml", sheet_two),
    ];
    let mut output = Cursor::new(Vec::new());
    {
        let mut writer = ZipWriter::new(&mut output);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        for (name, contents) in entries {
            writer
                .start_file(name, options)
                .expect("start fixture part");
            writer
                .write_all(contents.as_bytes())
                .expect("write fixture part");
        }
        writer.finish().expect("finish fixture archive");
    }
    output.into_inner()
}

const ARCHIVE_PART_NAMES: [&str; 10] = [
    "[Content_Types].xml",
    "_rels/.rels",
    "xl/workbook.xml",
    "xl/_rels/workbook.xml.rels",
    "xl/styles.xml",
    "xl/sharedStrings.xml",
    "xl/worksheets/sheet1.xml",
    "xl/worksheets/sheet2.xml",
    "xl/worksheets/_rels/sheet1.xml.rels",
    "xl/tables/table1.xml",
];

/// Returns the bytes of one part of the table workbook that byte-level tests start from.
fn archive_part_bytes(name: &str) -> Vec<u8> {
    match name {
        "[Content_Types].xml" => table_content_types().into_bytes(),
        "_rels/.rels" => ROOT_RELATIONSHIPS.into(),
        "xl/workbook.xml" => WORKBOOK.into(),
        "xl/_rels/workbook.xml.rels" => WORKBOOK_RELATIONSHIPS.into(),
        "xl/styles.xml" => STYLES.into(),
        "xl/sharedStrings.xml" => SHARED_STRINGS.into(),
        "xl/worksheets/sheet1.xml" => SHEET_WITH_TABLE.into(),
        "xl/worksheets/sheet2.xml" => SHEET_TWO.into(),
        "xl/worksheets/_rels/sheet1.xml.rels" => SHEET_ONE_TABLE_RELS.into(),
        "xl/tables/table1.xml" => TABLE_ONE.into(),
        _ => panic!("unknown fixture part {name}"),
    }
}

fn replace_first(contents: &mut Vec<u8>, needle: &[u8], replacement: &[u8]) {
    let start = contents
        .windows(needle.len())
        .position(|window| window == needle)
        .expect("fixture needle");
    contents.splice(start..start + needle.len(), replacement.iter().copied());
}

/// Builds the table workbook with the first `needle` of one part replaced by raw bytes.
fn archive_with_replaced_part_bytes(part: &str, needle: &str, replacement: &[u8]) -> Vec<u8> {
    let mut contents = archive_part_bytes(part);
    replace_first(&mut contents, needle.as_bytes(), replacement);
    archive_with_part_bytes(part, &contents)
}

/// Builds the table workbook with one part's bytes replaced.
fn archive_with_part_bytes(part: &str, contents: &[u8]) -> Vec<u8> {
    let mut output = Cursor::new(Vec::new());
    {
        let mut writer = ZipWriter::new(&mut output);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        for name in ARCHIVE_PART_NAMES {
            let fixture = archive_part_bytes(name);
            writer
                .start_file(name, options)
                .expect("start fixture part");
            writer
                .write_all(if name == part { contents } else { &fixture })
                .expect("write fixture part");
        }
        writer.finish().expect("finish fixture archive");
    }
    output.into_inner()
}

fn archive_text(bytes: &[u8], name: &str) -> String {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).expect("archive");
    let mut part = archive.by_name(name).expect("part");
    let mut text = String::new();
    part.read_to_string(&mut text).expect("UTF-8 part");
    text
}

fn address(value: &str) -> CellAddress {
    let split = value
        .bytes()
        .position(|byte| byte.is_ascii_digit())
        .expect("test address row");
    let (column, row) = value.split_at(split);
    let column = column
        .bytes()
        .fold(0_u32, |value, byte| value * 26 + u32::from(byte - b'A' + 1));
    CellAddress::from_indices(row.parse().expect("test row"), column).expect("test address")
}

fn cell<'a>(sheet: &'a crate::Sheet, address_value: &str) -> &'a crate::Cell {
    sheet.cell(address(address_value)).expect("fixture cell")
}

fn literal<'a>(sheet: &'a crate::Sheet, address_value: &str) -> &'a CellValue {
    let CellContent::Literal(value) = cell(sheet, address_value).content() else {
        panic!("fixture literal");
    };
    value
}

fn number(value: &CellValue) -> f64 {
    let CellValue::Number(value) = value else {
        panic!("fixture number");
    };
    value.get()
}
