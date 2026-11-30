use cellrune_interop::{
    CalculationOptionsDto, EditWriteOptionsDto, InteropErrorKind, WorkbookSession,
    WriteLimitOptionsDto, WriteOptionsDto,
};

fn calculated() -> WorkbookSession {
    let mut session = WorkbookSession::create();
    session
        .set_formula("Sheet1", "A1", "=1+1", None)
        .expect("formula must be set");
    session
        .calculate(CalculationOptionsDto::default())
        .expect("workbook must calculate");
    session
}

#[test]
fn a_save_applies_the_write_limits_it_is_given() {
    let session = calculated();
    let (bytes, _) = session
        .save_bytes(WriteOptionsDto {
            write_limits: WriteLimitOptionsDto {
                max_entries: Some(64),
                ..WriteLimitOptionsDto::default()
            },
            ..WriteOptionsDto::default()
        })
        .expect("a save within its limits must succeed");

    let error = session
        .save_bytes(WriteOptionsDto {
            write_limits: WriteLimitOptionsDto {
                max_entries: Some(1),
                ..WriteLimitOptionsDto::default()
            },
            ..WriteOptionsDto::default()
        })
        .expect_err("a save past its entry limit must fail");
    assert_eq!(error.kind(), InteropErrorKind::Write);
    assert_eq!(error.code(), "xlsx.write.resource_limit_exceeded");

    let error = session
        .save_bytes(WriteOptionsDto {
            write_limits: WriteLimitOptionsDto {
                max_output_archive_bytes: Some(0),
                ..WriteLimitOptionsDto::default()
            },
            ..WriteOptionsDto::default()
        })
        .expect_err("a zero limit must fail");
    assert_eq!(error.kind(), InteropErrorKind::Input);
    assert_eq!(error.code(), "interop.limit.invalid");

    let mut reopened = WorkbookSession::open_bytes(&bytes).expect("saved workbook must open");
    reopened
        .set_formula("Sheet1", "A2", "=A1*2", None)
        .expect("formula must be set");
    reopened
        .save_edits_bytes_with(EditWriteOptionsDto {
            write_limits: WriteLimitOptionsDto {
                max_edited_cells: Some(1),
                ..WriteLimitOptionsDto::default()
            },
            ..EditWriteOptionsDto::default()
        })
        .expect("an edits save within its limits must succeed");
    let error = reopened
        .save_edits_bytes_with(EditWriteOptionsDto {
            write_limits: WriteLimitOptionsDto {
                max_entries: Some(1),
                ..WriteLimitOptionsDto::default()
            },
            ..EditWriteOptionsDto::default()
        })
        .expect_err("an edits save past its entry limit must fail");
    assert_eq!(error.code(), "xlsx.write.resource_limit_exceeded");
}

#[test]
fn core_defaults_name_every_write_limit() {
    let defaults =
        serde_json::to_value(WriteLimitOptionsDto::core_defaults()).expect("defaults serialize");
    let defaults = defaults.as_object().expect("an object");
    assert_eq!(defaults.len(), 21);
    assert!(
        defaults
            .values()
            .all(|value| value.as_u64().is_some_and(|value| value > 0))
    );
    assert_eq!(defaults["max_output_archive_bytes"], 512 * 1024 * 1024);
}
