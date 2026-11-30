use std::io::Write;

use cellrune_interop::{
    CalculationOptionsDto, InteropErrorKind, MAX_WRITE_REPORT_DIAGNOSTICS, WorkbookPageRequestDto,
    WorkbookSession, WriteOptionsDto,
};

const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
  <Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
  <Override PartName="/xl/chartsheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.chartsheet+xml"/>
  <Override PartName="/xl/chartsheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.chartsheet+xml"/>
</Types>"#;

const ROOT_RELATIONSHIPS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#;

const WORKBOOK: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"
          xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheets>
    <sheet name="Data" sheetId="1" r:id="rId1"/>
    <sheet name="Chart A" sheetId="2" r:id="rId2"/>
    <sheet name="Chart B" sheetId="3" r:id="rId3"/>
  </sheets>
</workbook>"#;

const WORKBOOK_RELATIONSHIPS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chartsheet" Target="chartsheets/sheet1.xml"/>
  <Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chartsheet" Target="chartsheets/sheet2.xml"/>
</Relationships>"#;

const WORKSHEET: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData>
</worksheet>"#;

const CHARTSHEET: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<chartsheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetViews><sheetView workbookViewId="0"/></sheetViews></chartsheet>"#;

fn chartsheet_session() -> WorkbookSession {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for (name, contents) in [
            ("[Content_Types].xml", CONTENT_TYPES),
            ("_rels/.rels", ROOT_RELATIONSHIPS),
            ("xl/workbook.xml", WORKBOOK),
            ("xl/_rels/workbook.xml.rels", WORKBOOK_RELATIONSHIPS),
            ("xl/worksheets/sheet1.xml", WORKSHEET),
            ("xl/chartsheets/sheet1.xml", CHARTSHEET),
            ("xl/chartsheets/sheet2.xml", CHARTSHEET),
        ] {
            writer.start_file(name, options).expect("fixture part");
            writer
                .write_all(contents.as_bytes())
                .expect("fixture bytes");
        }
        writer.finish().expect("fixture archive");
    }
    WorkbookSession::open_bytes(buffer.get_ref()).expect("chartsheet fixture must open")
}

#[test]
fn read_diagnostics_page_with_code_severity_message_and_location() {
    let session = chartsheet_session();
    let all = session
        .diagnostics(WorkbookPageRequestDto::default())
        .expect("diagnostics must read");
    assert_eq!(all.total, 2);
    assert_eq!(all.next_offset, None);
    assert_eq!(all.entries.len(), 2);
    for (entry, sheet) in all.entries.iter().zip(["Chart A", "Chart B"]) {
        assert_eq!(entry.code, "xlsx.sheet.non_worksheet");
        assert_eq!(entry.severity, "warning");
        assert!(entry.message.ends_with(sheet), "{}", entry.message);
        let location = entry
            .location
            .as_ref()
            .expect("located at the workbook part");
        assert_eq!(location.source, "xl/workbook.xml");
        assert_eq!(location.sheet_id, None);
        assert_eq!(location.cell, None);
    }

    let first = session
        .diagnostics(WorkbookPageRequestDto {
            offset: 0,
            limit: 1,
        })
        .expect("first page must read");
    assert_eq!(first.entries, all.entries[..1]);
    assert_eq!(first.next_offset, Some(1));
    let second = session
        .diagnostics(WorkbookPageRequestDto {
            offset: 1,
            limit: 1,
        })
        .expect("second page must read");
    assert_eq!(second.entries, all.entries[1..]);
    assert_eq!(second.next_offset, None);

    let error = session
        .diagnostics(WorkbookPageRequestDto {
            offset: 3,
            limit: 0,
        })
        .expect_err("an offset past the end must fail");
    assert_eq!(error.kind(), InteropErrorKind::Input);
    assert_eq!(
        WorkbookSession::create()
            .diagnostics(WorkbookPageRequestDto::default())
            .expect("a new workbook reads no diagnostics")
            .total,
        0
    );
}

fn invalidating_save(session: &mut WorkbookSession) -> cellrune_interop::WriteReportDto {
    session
        .calculate(CalculationOptionsDto::default())
        .expect("session must calculate");
    session
        .save_bytes(WriteOptionsDto {
            invalidate_unavailable: true,
            replace_existing: false,
            ..WriteOptionsDto::default()
        })
        .expect("an invalidating save must succeed")
        .1
}

/// Saves `formulas` uncalculable formulas and reopens them unedited, so the save of the reopened
/// session rewrites the source package.
fn reopened_unavailable_formulas(formulas: u32) -> WorkbookSession {
    let mut source = WorkbookSession::create();
    for row in 1..=formulas {
        source
            .set_formula("Sheet1", &format!("A{row}"), "=NOSUCHFUNCTION()", None)
            .expect("formula must be set");
    }
    let (bytes, _) = {
        let report = invalidating_save(&mut source);
        assert_eq!(
            report.diagnostic_count, 0,
            "the new-workbook writer reports no diagnostics"
        );
        source
            .save_bytes(WriteOptionsDto {
                invalidate_unavailable: true,
                replace_existing: false,
                ..WriteOptionsDto::default()
            })
            .expect("source must save")
    };
    WorkbookSession::open_bytes(&bytes).expect("saved source must open")
}

#[test]
fn save_report_lists_its_write_diagnostics_up_to_the_bound() {
    let report = invalidating_save(&mut reopened_unavailable_formulas(2));
    assert_eq!(report.diagnostic_count, 2);
    assert!(!report.diagnostics_truncated);
    let cells = report
        .diagnostics
        .iter()
        .map(|diagnostic| {
            let location = diagnostic.location.as_ref().expect("located at a cell");
            assert_eq!(location.source, "xl/worksheets/sheet1.xml");
            assert_eq!(location.sheet_name.as_deref(), Some("Sheet1"));
            assert_eq!(diagnostic.severity, "warning");
            location.cell.clone().expect("names the cell")
        })
        .collect::<Vec<_>>();
    assert_eq!(cells, ["A1", "A2"]);

    let bound = u32::try_from(MAX_WRITE_REPORT_DIAGNOSTICS).expect("small bound");
    let report = invalidating_save(&mut reopened_unavailable_formulas(bound + 1));
    assert_eq!(report.diagnostic_count, u64::from(bound + 1));
    assert_eq!(report.diagnostics.len(), MAX_WRITE_REPORT_DIAGNOSTICS);
    assert!(report.diagnostics_truncated);
}
