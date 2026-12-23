use cellrune_interop::{
    CalculationDeltaSummaryDto, CalculationOptionsDto, CalculationResultDto, CalculationTargetDto,
    CellReferenceDto, CellValueDto, EditBatchDto, EditBatchV2Dto, InteropErrorKind,
    RecalculationModeDto, TargetCalculationRequestDto, TransactionDetailSectionDto,
    WorkbookChangeDto, WorkbookChangeV2Dto, WorkbookSession, WritableCellValueDto,
};

/// `Sheet1` reads `Data` directly and through a 3-D range; `Data` holds a formula of its own.
fn session() -> WorkbookSession {
    let mut session = WorkbookSession::create();
    session.add_sheet("Data").expect("Data");
    session.add_sheet("Last").expect("Last");
    for (sheet, address, value) in [
        ("Data", "A1", 2.0),
        ("Last", "A1", 5.0),
        ("Sheet1", "B1", 1.0),
    ] {
        session
            .set_value(sheet, address, WritableCellValueDto::Number { value })
            .expect("value");
    }
    for (sheet, address, formula) in [
        ("Data", "B1", "=A1*10"),
        ("Sheet1", "A1", "=Data!A1+1"),
        ("Sheet1", "A2", "=SUM(Data:Last!A1)"),
        ("Sheet1", "A3", "=B1*3"),
    ] {
        session
            .set_formula(sheet, address, formula, None)
            .expect("formula");
    }
    session
        .calculate(CalculationOptionsDto::default())
        .expect("calculate");
    session
}

fn cell(sheet_id: u32, sheet_name: &str, address: &str) -> CellReferenceDto {
    CellReferenceDto {
        sheet_id,
        sheet_name: sheet_name.to_owned(),
        address: address.to_owned(),
    }
}

#[test]
fn deleting_a_sheet_rebuilds_and_reports_its_removed_results_by_their_old_name() {
    let mut session = session();
    let revision = session.summary().semantic_revision;
    let receipt = session
        .apply_changes(
            revision,
            EditBatchDto {
                changes: vec![WorkbookChangeDto::DeleteSheet {
                    sheet: "data".to_owned(),
                }],
            },
        )
        .expect("delete Data");
    assert!(receipt.topology_changed);
    assert!(
        receipt
            .changed_cells
            .iter()
            .all(|changed| changed.sheet_name == "Sheet1")
    );
    let names = session
        .summary()
        .sheets
        .iter()
        .map(|sheet| sheet.name.clone())
        .collect::<Vec<_>>();
    assert_eq!(names, ["Sheet1", "Last"]);

    let delta = session
        .recalculate(RecalculationModeDto::Auto, CalculationOptionsDto::default())
        .expect("recalculate");
    // The deletion leaves every formula of the workbook to calculate again.
    assert_eq!(
        (delta.mode.as_str(), delta.reason.as_str()),
        ("full", "dirty_set_covers_workbook")
    );
    let changed = |address: &str| {
        delta
            .changed_cells
            .iter()
            .find(|change| change.cell.address == address)
            .map(|change| change.result.clone())
    };
    assert_eq!(
        changed("A1"),
        Some(CalculationResultDto::Value {
            value: CellValueDto::Error {
                value: "#REF!".to_owned()
            }
        })
    );
    assert_eq!(
        changed("A2"),
        Some(CalculationResultDto::Value {
            value: CellValueDto::Number { value: 5.0 }
        })
    );
    assert_eq!(delta.removed_materialized_cells, [cell(2, "Data", "B1")]);
    // The same delta read back later still names the deleted sheet.
    let page = session.changes_since(delta.cursor - 1, 10).expect("page");
    assert_eq!(
        page.deltas[0].removed_materialized_cells,
        [cell(2, "Data", "B1")]
    );

    // A deleted sheet's ID stays taken, and its name is free again.
    assert_eq!(session.add_sheet("Data").expect("re-added"), 4);
}

#[test]
fn a_batch_cannot_reach_a_sheet_it_deleted_and_the_last_visible_sheet_stays() {
    let mut session = session();
    let revision = session.summary().semantic_revision;
    let error = session
        .apply_changes(
            revision,
            EditBatchDto {
                changes: vec![
                    WorkbookChangeDto::DeleteSheet {
                        sheet: "Data".to_owned(),
                    },
                    WorkbookChangeDto::SetValue {
                        sheet: "Data".to_owned(),
                        address: "A1".to_owned(),
                        value: WritableCellValueDto::Blank,
                    },
                ],
            },
        )
        .expect_err("Data is gone for the rest of the batch");
    assert_eq!(error.kind(), InteropErrorKind::Input);
    assert_eq!(session.summary().semantic_revision, revision);

    session.delete_sheet("Data").expect("delete Data");
    session.delete_sheet("Last").expect("delete Last");
    let error = session
        .delete_sheet("Sheet1")
        .expect_err("the last visible sheet stays");
    assert_eq!(error.code(), "validation.last_visible_sheet");
}

#[test]
fn a_sheet_added_after_one_the_batch_added_and_deleted_takes_a_new_id() {
    let mut session = session();
    let revision = session.summary().semantic_revision;
    let receipt = session
        .apply_changes(
            revision,
            EditBatchDto {
                changes: vec![
                    WorkbookChangeDto::AddSheet {
                        name: "Scratch".to_owned(),
                    },
                    WorkbookChangeDto::DeleteSheet {
                        sheet: "Scratch".to_owned(),
                    },
                    WorkbookChangeDto::AddSheet {
                        name: "Kept".to_owned(),
                    },
                    WorkbookChangeDto::SetValue {
                        sheet: "Kept".to_owned(),
                        address: "A1".to_owned(),
                        value: WritableCellValueDto::Number { value: 7.0 },
                    },
                ],
            },
        )
        .expect("the batch reaches the sheet it added last");
    assert_eq!(receipt.created_sheet_ids, [4, 5]);
    let kept = session
        .summary()
        .sheets
        .iter()
        .find(|sheet| sheet.name == "Kept")
        .map(|sheet| sheet.id);
    assert_eq!(kept, Some(5));
    let added = session.add_sheet("Later").expect("Later");
    assert_eq!(added, 6);
}

#[test]
fn targeted_calculation_and_previews_follow_a_deleted_sheet() {
    let mut session = session();
    session.delete_sheet("Data").expect("delete Data");
    let request = |sheet: &str| TargetCalculationRequestDto {
        targets: vec![CalculationTargetDto {
            sheet: sheet.to_owned(),
            start: "A1".to_owned(),
            end: Some("A2".to_owned()),
        }],
        options: CalculationOptionsDto::default(),
        limits: Default::default(),
        uncalculable_precedents: Default::default(),
    };
    let targeted = session
        .calculate_targets(&request("Sheet1"))
        .expect("targets on a remaining sheet");
    let results = targeted
        .cells
        .iter()
        .map(|result| (result.cell.address.as_str(), result.result.clone()))
        .collect::<Vec<_>>();
    assert_eq!(
        results,
        [
            (
                "A1",
                CalculationResultDto::Value {
                    value: CellValueDto::Error {
                        value: "#REF!".to_owned()
                    }
                }
            ),
            (
                "A2",
                CalculationResultDto::Value {
                    value: CellValueDto::Number { value: 5.0 }
                }
            ),
        ]
    );
    let error = session
        .calculate_targets(&request("Data"))
        .expect_err("a deleted sheet has no cells");
    assert_eq!(error.kind(), InteropErrorKind::Input);

    let mut session = self::session();
    let revision = session.summary().semantic_revision;
    let preview = session
        .preview_changes(
            revision,
            EditBatchV2Dto {
                changes: vec![WorkbookChangeV2Dto::V1(WorkbookChangeDto::DeleteSheet {
                    sheet: "Data".to_owned(),
                })],
            },
            RecalculationModeDto::Auto,
            CalculationOptionsDto::default(),
        )
        .expect("preview a deletion");
    let page = session
        .preview_changes_page(
            preview.preview_id,
            TransactionDetailSectionDto::PreviewResults,
            None,
            100,
        )
        .expect("preview results");
    let serialized = serde_json::to_string(&page).expect("page JSON");
    assert!(
        serialized.contains(r#""sheet_name":"Data","address":"B1""#),
        "{serialized}"
    );
    let expected = session
        .preview_commit_receipt(preview.preview_id)
        .expect("receipt before commit");
    assert_eq!(
        expected.calculation_delta.removed_materialized_cells,
        [cell(2, "Data", "B1")]
    );
    let receipt = session
        .commit_preview(preview.preview_id)
        .expect("commit the previewed deletion");
    assert!(receipt.edit.topology_changed);
    assert_eq!(
        receipt.calculation_delta.removed_materialized_cells,
        [cell(2, "Data", "B1")]
    );
    assert!(
        session
            .summary()
            .sheets
            .iter()
            .all(|sheet| sheet.name != "Data")
    );
}

#[test]
fn cell_pages_continue_through_every_retained_delta() {
    let mut session = session();
    let revision = session.summary().semantic_revision;
    session
        .apply_changes(
            revision,
            EditBatchDto {
                changes: vec![WorkbookChangeDto::DeleteSheet {
                    sheet: "Data".to_owned(),
                }],
            },
        )
        .expect("delete Data");
    session
        .recalculate(RecalculationModeDto::Auto, CalculationOptionsDto::default())
        .expect("recalculate");
    let deltas = session.changes_since(0, 0).expect("whole deltas").deltas;
    assert_eq!(deltas.len(), 2);
    assert!(!deltas[1].changed_cells.is_empty());
    assert!(!deltas[1].removed_materialized_cells.is_empty());

    for limit in 1..=5 {
        let mut paged = Vec::<(u64, Vec<_>, Vec<_>)>::new();
        let mut position = Some((0, 0));
        while let Some((cursor, offset)) = position {
            let page = session
                .changed_cells_since(cursor, offset, limit)
                .expect("cell page");
            let summary = page.delta.expect("a delta follows the cursor");
            assert!(
                page.changed_cells.len() + page.removed_materialized_cells.len() <= limit as usize
            );
            if paged
                .last()
                .is_none_or(|(cursor, ..)| *cursor != summary.cursor)
            {
                let whole = deltas
                    .iter()
                    .find(|delta| delta.cursor == summary.cursor)
                    .expect("the same delta");
                assert_eq!(summary, CalculationDeltaSummaryDto::from(whole));
                paged.push((summary.cursor, Vec::new(), Vec::new()));
            }
            let (_, changed, removed) = paged.last_mut().expect("current delta");
            changed.extend(page.changed_cells);
            removed.extend(page.removed_materialized_cells);
            position = page.next_cursor.zip(page.next_offset);
            assert_eq!(page.next_cursor.is_some(), page.next_offset.is_some());
        }
        assert_eq!(
            paged,
            deltas
                .iter()
                .map(|delta| (
                    delta.cursor,
                    delta.changed_cells.clone(),
                    delta.removed_materialized_cells.clone()
                ))
                .collect::<Vec<_>>()
        );
    }

    let last = deltas[1].cursor;
    let caught_up = session.changed_cells_since(last, 0, 0).expect("caught up");
    assert_eq!((caught_up.delta, caught_up.next_cursor), (None, None));
    for (cursor, offset, limit, code) in [
        (last, 1, 0, "interop.page.offset_out_of_range"),
        (0, 100, 0, "interop.page.offset_out_of_range"),
        (0, 0, 10_001, "interop.page.limit_exceeded"),
    ] {
        let error = session
            .changed_cells_since(cursor, offset, limit)
            .expect_err("out of bounds");
        assert_eq!(error.code(), code);
    }
}
