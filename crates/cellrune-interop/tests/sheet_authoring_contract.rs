use cellrune_interop::{EditBatchV2Dto, SheetPageRequestDto, WorkbookSession};
use serde_json::{Value, json};

fn batch(changes: Value) -> EditBatchV2Dto {
    serde_json::from_value(json!({ "changes": changes })).expect("v2 batch")
}

fn page(sheet: &str) -> SheetPageRequestDto {
    SheetPageRequestDto {
        sheet: sheet.to_owned(),
        offset: 0,
        limit: 0,
    }
}

/// The sheet summary, hyperlinks, and notes the session reads for `Sheet1`.
fn state(session: &WorkbookSession) -> Value {
    json!({
        "summary": serde_json::to_value(&session.summary().sheets[0]).expect("summary"),
        "hyperlinks": serde_json::to_value(session.hyperlinks(&page("Sheet1")).expect("hyperlinks").entries)
            .expect("hyperlinks"),
        "comments": serde_json::to_value(session.comments(&page("Sheet1")).expect("comments").entries)
            .expect("comments"),
    })
}

fn authoring() -> Value {
    json!([
        {"kind": "set_value", "sheet": "Sheet1", "address": "A1", "value": {"kind": "number", "value": 1.0}},
        {"kind": "set_value", "sheet": "Sheet1", "address": "B2", "value": {"kind": "number", "value": 2.0}},
        {"kind": "merge_cells", "sheet": "sheet1", "range": "A1:B2"},
        {"kind": "set_rows_hidden", "sheet": "Sheet1", "first": 4, "last": 5, "hidden": true},
        {"kind": "set_columns_hidden", "sheet": "Sheet1", "first": 4, "last": 4, "hidden": true},
        {"kind": "set_row_outline", "sheet": "Sheet1", "first": 7, "last": 8, "level": 1},
        {"kind": "set_column_outline", "sheet": "Sheet1", "first": 6, "last": 6, "level": 2, "collapsed": true},
        {"kind": "set_hyperlink", "sheet": "Sheet1", "range": "C1", "target": "https://example.com", "display": "Site"},
        {"kind": "set_hyperlink", "sheet": "Sheet1", "range": "C2:C3", "location": "Sheet1!A1", "tooltip": "Top"},
        {"kind": "set_comment", "sheet": "Sheet1", "address": "C5", "text": "Check", "author": "Ana"},
        {"kind": "set_tab_color", "sheet": "Sheet1", "color": {"kind": "argb", "argb": "FFFF0000"}},
        {"kind": "clear_range", "sheet": "Sheet1", "range": "Z1:Z9", "content": "all"}
    ])
}

#[test]
fn sheet_authoring_operations_read_back_and_survive_both_saves() {
    let mut session = WorkbookSession::create();
    let revision = session.summary().semantic_revision;
    session
        .apply_changes_v2(revision, batch(authoring()))
        .expect("authoring");
    let edited = state(&session);
    let summary = &edited["summary"];
    assert_eq!(summary["merged_ranges"], json!(["A1:B2"]));
    assert_eq!(summary["hidden_rows"], json!(["4:5"]));
    assert_eq!(summary["hidden_columns"], json!(["D:D"]));
    assert_eq!(
        summary["row_outlines"],
        json!([{"first": 7, "last": 8, "level": 1, "collapsed": false}])
    );
    assert_eq!(
        summary["column_outlines"],
        json!([{"first": 6, "last": 6, "level": 2, "collapsed": true}])
    );
    assert_eq!(summary["tab_color"]["argb"], "FFFF0000");
    assert_eq!(edited["hyperlinks"].as_array().expect("links").len(), 2);
    assert_eq!(edited["comments"][0]["author"], "Ana");

    session.calculate(Default::default()).expect("calculate");
    let (saved, _) = session.save_bytes(Default::default()).expect("save");
    let reopened = WorkbookSession::open_bytes(&saved).expect("reopen");
    let mut reread = state(&reopened);
    let mut expected = edited.clone();
    for value in [&mut reread, &mut expected] {
        for field in ["cell_count", "used_range", "id"] {
            value["summary"]
                .as_object_mut()
                .expect("summary")
                .remove(field);
        }
    }
    assert_eq!(reread, expected);
}

#[test]
fn the_receipt_inverse_undoes_sheet_authoring_operations() {
    let mut session = WorkbookSession::create();
    let original = state(&session);
    let revision = session.summary().semantic_revision;
    let receipt = session
        .apply_changes_v2(revision, batch(authoring()))
        .expect("authoring");
    let inverse = receipt.receipt.inverse.expect("an inverse");
    assert!(inverse.unrestored.is_empty(), "{:?}", inverse.unrestored);
    session
        .apply_changes_v2(
            session.summary().semantic_revision,
            EditBatchV2Dto {
                changes: inverse.changes,
            },
        )
        .expect("undo");
    let mut undone = state(&session);
    let mut expected = original;
    for value in [&mut undone, &mut expected] {
        value["summary"]
            .as_object_mut()
            .expect("summary")
            .remove("cell_count");
    }
    assert_eq!(undone, expected);
}

#[test]
fn invalid_sheet_authoring_operations_fail_with_stable_codes() {
    let mut session = WorkbookSession::create();
    for (change, code) in [
        (
            json!({"kind": "set_row_outline", "sheet": "Sheet1", "first": 1, "last": 1, "level": 8}),
            "validation.format_value_out_of_range",
        ),
        (
            json!({"kind": "set_hyperlink", "sheet": "Sheet1", "range": "A1"}),
            "validation.hyperlink_text_invalid",
        ),
        (
            json!({"kind": "set_comment", "sheet": "Sheet1", "address": "A1", "text": "x", "author": ""}),
            "validation.comment_text_invalid",
        ),
    ] {
        let revision = session.summary().semantic_revision;
        let error = session
            .apply_changes_v2(revision, batch(json!([change])))
            .expect_err("invalid authoring edit");
        assert_eq!(error.code(), code);
    }
    let revision = session.summary().semantic_revision;
    session
        .apply_changes_v2(
            revision,
            batch(json!([{"kind": "merge_cells", "sheet": "Sheet1", "range": "A1:B2"}])),
        )
        .expect("merge");
    let error = session
        .apply_changes_v2(
            session.summary().semantic_revision,
            batch(json!([{"kind": "merge_cells", "sheet": "Sheet1", "range": "B2:C3"}])),
        )
        .expect_err("overlapping merge");
    assert_eq!(error.code(), "validation.merged_range_overlap");
}
