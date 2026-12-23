use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use cellrune_interop::{
    CalculationDeltaCellDto, CalculationDeltaSummaryDto, CalculationOptionsDto, EditBatchDto,
    EditWriteOptionsDto, EditWriteReportDto, RecalculationModeDto, WorkbookChangeDto,
    WorkbookSession, WritableCellValueDto, WriteOptionsDto, WriteReportDto, function_catalog,
};
use serde_json::{Value, json};

#[test]
fn usage_counts_are_lossless_decimal_strings_over_stdio() {
    let corpus: Value = serde_json::from_str(include_str!(
        "../../../binding-contract/function-usage-v2.json"
    ))
    .unwrap();
    let root = TestDirectory::new("usage-counts");
    let mut mcp = McpProcess::start(&root.path, &[]);
    mcp.initialize();
    let listed = mcp.request("tools/list", json!({}));
    let tool = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "workbook_function_usage")
        .unwrap();
    let schema = &tool["outputSchema"];
    let item = &schema["properties"]["entries"]["items"];
    let item = match item["$ref"].as_str() {
        Some(reference) => schema
            .pointer(reference.strip_prefix('#').unwrap())
            .unwrap(),
        None => item,
    };
    assert_eq!(item["properties"]["call_count"]["type"], "string");
    let created = successful_tool(mcp.call_tool("workbook_create", json!({})));
    let session_id = created["session_id"].as_str().unwrap();
    let changes: Vec<Value> = (0..=corpus["max_depth"].as_u64().unwrap())
        .map(|depth| {
            json!({
                "kind": "set_defined_name", "name": format!("Usage_{depth}"),
                "formula": if depth == 0 { "=SUM(1)".to_owned() }
                    else { format!("=Usage_{}+Usage_{}", depth - 1, depth - 1) },
                "hidden": false
            })
        })
        .collect();
    successful_tool(mcp.call_tool(
        "workbook_apply_changes",
        json!({
            "session_id": session_id, "expected_revision": 0, "changes": changes
        }),
    ));
    for (index, case) in corpus["cases"].as_array().unwrap().iter().enumerate() {
        successful_tool(mcp.call_tool("workbook_apply_changes", json!({
            "session_id": session_id, "expected_revision": index + 1,
            "changes": [{"kind": "set_formula", "sheet": "Sheet1", "address": "A1", "formula": case["formula"]}]
        })));
        let summary =
            successful_tool(mcp.call_tool("workbook_summary", json!({"session_id": session_id})));
        let usage = successful_tool(
            mcp.call_tool("workbook_function_usage", json!({"session_id": session_id})),
        );
        assert_eq!(usage["schema_version"], corpus["schema_version"]);
        assert_eq!(usage["formula_count"], 1);
        assert_eq!(
            usage["entries"],
            json!([{
                "name": "SUM", "supported": true, "call_count": case["call_count"], "formula_count": 1,
                "sample_cells": [{"sheet_id": 1, "sheet_name": "Sheet1", "address": "A1"}]
            }])
        );
        assert_eq!(
            successful_tool(
                mcp.call_tool("workbook_function_usage", json!({"session_id": session_id}))
            ),
            usage
        );
        assert_eq!(
            successful_tool(mcp.call_tool("workbook_summary", json!({"session_id": session_id}))),
            summary
        );
    }
    let (status, _, _) = mcp.finish();
    assert!(status.success());
}

struct TestDirectory {
    path: PathBuf,
}

#[test]
fn compatibility_corpus_survives_stdio_calculation_preview_and_save() {
    let corpus: Value = serde_json::from_str(include_str!(
        "../../../binding-contract/compatibility-v021.json"
    ))
    .unwrap();
    let cases = corpus["cases"].as_array().unwrap();
    let root = TestDirectory::new("compatibility");
    let mut mcp = McpProcess::start(&root.path, &[]);
    mcp.initialize();
    let created = successful_tool(mcp.call_tool("workbook_create", json!({})));
    let session_id = created["session_id"].as_str().unwrap();
    let mut changes = vec![json!({"kind":"set_value", "sheet":"Sheet1", "address":"A1",
        "value":{"kind":"number", "value":corpus["initial_input"]}})];
    changes.extend(cases.iter().map(|case| {
        json!({"kind":"set_formula", "sheet":"Sheet1",
        "address":case["address"], "formula":case["formula"]})
    }));
    successful_tool(mcp.call_tool(
        "workbook_apply_changes",
        json!({
            "session_id":session_id, "expected_revision":0, "changes":changes
        }),
    ));
    let partial = successful_tool(mcp.call_tool(
        "workbook_calculate_targets",
        json!({
            "session_id":session_id, "targets":[{"sheet":"Sheet1", "start":"B1", "end":"B9"}]
        }),
    ));
    assert_eq!(partial["evaluated_count"], cases.len());
    for (cell, case) in partial["cells"].as_array().unwrap().iter().zip(cases) {
        assert_eq!(
            cell["result"],
            json!({"kind":"value", "value":case["initial"]})
        );
    }
    successful_tool(mcp.call_tool(
        "workbook_recalculate",
        json!({"session_id":session_id, "mode":"full"}),
    ));
    let read_args = json!({"session_id":session_id, "sheet":"Sheet1", "start":"B1", "end":"B9"});
    let initial = successful_tool(mcp.call_tool("workbook_read_range", read_args.clone()));
    for (cell, case) in initial["cells"].as_array().unwrap().iter().zip(cases) {
        assert_eq!(
            cell["calculated"],
            json!({"kind":"value", "value":case["initial"]})
        );
    }
    let edit = json!([{"kind":"set_value", "sheet":"Sheet1", "address":"A1",
        "value":{"kind":"number", "value":corpus["edited_input"]}}]);
    let preview = successful_tool(mcp.call_tool(
        "workbook_preview_changes",
        json!({
            "session_id":session_id, "expected_revision":1, "changes":edit, "mode":"auto"
        }),
    ));
    let page = successful_tool(mcp.call_tool("workbook_preview_changes_page", json!({
        "session_id":session_id, "preview_id":preview["preview_id"], "section":"preview_results", "limit":100
    })));
    for case in cases {
        if case["initial"] != case["edited"] {
            let item = page["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|item| item["cell"]["address"] == case["address"])
                .unwrap();
            assert_eq!(
                item["result"],
                json!({"kind":"value", "value":case["edited"]})
            );
        }
    }
    assert_eq!(
        successful_tool(mcp.call_tool("workbook_read_range", read_args.clone())),
        initial
    );
    successful_tool(mcp.call_tool(
        "workbook_discard_preview",
        json!({"session_id":session_id, "preview_id":preview["preview_id"]}),
    ));
    successful_tool(mcp.call_tool(
        "workbook_apply_changes",
        json!({
            "session_id":session_id, "expected_revision":1, "changes":edit
        }),
    ));
    successful_tool(mcp.call_tool(
        "workbook_recalculate",
        json!({"session_id":session_id, "mode":"auto"}),
    ));
    let edited = successful_tool(mcp.call_tool("workbook_read_range", read_args));
    for (cell, case) in edited["cells"].as_array().unwrap().iter().zip(cases) {
        assert_eq!(
            cell["calculated"],
            json!({"kind":"value", "value":case["edited"]})
        );
    }
    let path = root.path.join("compatibility.xlsx");
    successful_tool(mcp.call_tool(
        "workbook_save_as",
        json!({"session_id":session_id, "path":path}),
    ));
    let reopened = successful_tool(mcp.call_tool("workbook_open", json!({"path":path})));
    let saved = successful_tool(mcp.call_tool(
        "workbook_read_range",
        json!({
            "session_id":reopened["session_id"], "sheet":"Sheet1", "start":"B1", "end":"B9"
        }),
    ));
    for (cell, case) in saved["cells"].as_array().unwrap().iter().zip(cases) {
        assert_eq!(cell["source_value"], case["edited"]);
    }
    let (status, _, _) = mcp.finish();
    assert!(status.success());
}

impl TestDirectory {
    fn new(label: &str) -> Self {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock must follow the Unix epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "cellrune-mcp-stdio-{label}-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir(&path).expect("test directory must be created");
        Self { path }
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

struct McpProcess {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    stderr: ChildStderr,
    next_id: u64,
    response_lines: Vec<String>,
}

impl McpProcess {
    fn start(root: &Path, extra_args: &[&str]) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_cellrune-mcp"));
        command
            .arg("--root")
            .arg(root)
            .arg("--log-level")
            .arg("info")
            .args(extra_args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().expect("MCP process must start");
        let stdin = child.stdin.take().expect("MCP stdin must be piped");
        let stdout = child.stdout.take().expect("MCP stdout must be piped");
        let stderr = child.stderr.take().expect("MCP stderr must be piped");
        Self {
            child,
            stdin: Some(stdin),
            stdout: BufReader::new(stdout),
            stderr,
            next_id: 1,
            response_lines: Vec::new(),
        }
    }

    fn initialize(&mut self) -> Value {
        let response = self.request(
            "initialize",
            json!({
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {
                    "name": "cellrune-mcp-integration-test",
                    "version": "1"
                }
            }),
        );
        self.notify("notifications/initialized", None);
        response
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        }));
        let mut line = String::new();
        let bytes = self
            .stdout
            .read_line(&mut line)
            .expect("MCP response must be readable");
        assert_ne!(bytes, 0, "MCP process closed before responding");
        let response: Value =
            serde_json::from_str(&line).expect("each stdout line must be valid JSON");
        assert_eq!(response["jsonrpc"], "2.0");
        assert_eq!(response["id"], id);
        self.response_lines.push(line);
        response
    }

    fn notify(&mut self, method: &str, params: Option<Value>) {
        let mut message = json!({
            "jsonrpc": "2.0",
            "method": method
        });
        if let Some(params) = params {
            message["params"] = params;
        }
        self.send(&message);
    }

    fn call_tool(&mut self, name: &str, arguments: Value) -> Value {
        self.request(
            "tools/call",
            json!({
                "name": name,
                "arguments": arguments
            }),
        )["result"]
            .clone()
    }

    fn finish(mut self) -> (ExitStatus, String, Vec<String>) {
        drop(self.stdin.take());
        let mut remaining_stdout = String::new();
        self.stdout
            .read_to_string(&mut remaining_stdout)
            .expect("remaining MCP stdout must be readable");
        for line in remaining_stdout.lines() {
            serde_json::from_str::<Value>(line)
                .expect("every remaining stdout line must be valid JSON");
        }
        let status = self.child.wait().expect("MCP process must exit");
        let mut stderr = String::new();
        self.stderr
            .read_to_string(&mut stderr)
            .expect("MCP stderr must be readable");
        (status, stderr, self.response_lines)
    }

    fn send(&mut self, message: &Value) {
        let stdin = self.stdin.as_mut().expect("MCP stdin must remain open");
        serde_json::to_writer(&mut *stdin, message).expect("MCP request must serialize");
        stdin
            .write_all(b"\n")
            .expect("MCP request delimiter must be written");
        stdin.flush().expect("MCP request must be flushed");
    }
}

#[test]
fn stdio_workflow_matches_the_rust_interop_session() {
    let root = TestDirectory::new("workflow-root");
    let outside = TestDirectory::new("workflow-outside");
    let mcp_output = root.path.join("mcp-output.xlsx");
    let rust_output = root.path.join("rust-output.xlsx");
    let outside_input = outside.path.join("outside.xlsx");
    fs::write(&outside_input, b"outside root").expect("outside fixture must be written");

    let changes = vec![
        WorkbookChangeDto::SetValue {
            sheet: "Sheet1".to_owned(),
            address: "A1".to_owned(),
            value: WritableCellValueDto::Number { value: 2.0 },
        },
        WorkbookChangeDto::SetFormula {
            sheet: "Sheet1".to_owned(),
            address: "A2".to_owned(),
            formula: "=SUM(A1,4)".to_owned(),
            dynamic_range: None,
            dynamic_array: false,
        },
    ];
    let mut direct = WorkbookSession::create();
    direct
        .apply_changes(
            0,
            EditBatchDto {
                changes: changes.clone(),
            },
        )
        .expect("direct edit must succeed");
    let direct_delta = direct
        .recalculate(RecalculationModeDto::Auto, CalculationOptionsDto::default())
        .expect("direct recalculation must succeed");
    let direct_write_report = direct
        .save_path(&rust_output, WriteOptionsDto::default())
        .expect("direct save must succeed");

    let mut mcp = McpProcess::start(&root.path, &[]);
    let initialization = mcp.initialize();
    assert_eq!(initialization["result"]["protocolVersion"], "2025-11-25");
    assert_eq!(
        initialization["result"]["serverInfo"]["name"],
        "cellrune-mcp"
    );

    let listed = mcp.request("tools/list", json!({}));
    let tools = listed["result"]["tools"]
        .as_array()
        .expect("tool list must be an array");
    assert_eq!(tools.len(), 38);
    assert!(
        tools
            .iter()
            .all(|tool| tool["inputSchema"].is_object() && tool["outputSchema"].is_object())
    );
    assert!(
        tools
            .iter()
            .all(|tool| tool["name"].as_str().unwrap_or_default() != "SUM")
    );
    for name in [
        "workbook_preview_changes",
        "workbook_preview_changes_page",
        "workbook_commit_preview",
        "workbook_discard_preview",
    ] {
        assert!(
            tools.iter().any(|tool| tool["name"] == name),
            "{name} must be exposed through stdio"
        );
    }

    let created = successful_tool(mcp.call_tool("workbook_create", json!({})));
    let session_id = created["session_id"]
        .as_str()
        .expect("create must return a session ID")
        .to_owned();
    assert_eq!(created["summary"]["semantic_revision"], 0);
    let summary =
        successful_tool(mcp.call_tool("workbook_summary", json!({"session_id": session_id})));
    assert_eq!(summary["summary"], created["summary"]);

    let edit = successful_tool(mcp.call_tool(
        "workbook_apply_changes",
        json!({
            "session_id": session_id,
            "expected_revision": 0,
            "changes": changes
        }),
    ));
    assert_eq!(edit["result_revision"], 1);
    assert_eq!(edit["applied_change_count"], 2);

    let usage = successful_tool(
        mcp.call_tool("workbook_function_usage", json!({"session_id": session_id})),
    );
    assert_eq!(usage["entries"][0]["name"], "SUM");
    assert_eq!(usage["entries"][0]["supported"], true);

    let capabilities = successful_tool(mcp.call_tool(
        "workbook_scan_capabilities",
        json!({"session_id": session_id, "offset": 0, "limit": 100}),
    ));
    assert_eq!(capabilities["formula_count"], 1);
    assert_eq!(capabilities["supported_count"], 1);

    let partial = successful_tool(mcp.call_tool(
        "workbook_calculate_targets",
        json!({
            "session_id": session_id, "targets": [{"sheet":"Sheet1", "start":"A2"}]
        }),
    ));
    assert_eq!(partial["scope"], "targets");
    assert_eq!(partial["evaluated_count"], 1);
    assert_eq!(partial["cells"][0]["result"]["value"]["value"], 6.0);
    let saved = successful_tool(mcp.call_tool(
        "workbook_calculate_targets",
        json!({
            "session_id": session_id,
            "targets": [{"sheet":"Sheet1", "start":"A2"}],
            "uncalculable_precedents": "saved_result"
        }),
    ));
    assert_eq!(
        saved["cells"], partial["cells"],
        "a created workbook holds no saved result"
    );
    let raised_limits = mcp.call_tool(
        "workbook_calculate_targets",
        json!({
            "session_id": session_id,
            "targets": [{"sheet":"Sheet1", "start":"A2"}],
            "options": {"calculation_limits": {"max_array_cells": 2_000_000}}
        }),
    );
    assert_eq!(
        raised_limits["isError"], true,
        "clients must not raise calculation limits: {raised_limits}"
    );
    assert!(
        raised_limits["content"][0]["text"]
            .as_str()
            .is_some_and(|text| text.contains("unknown field `calculation_limits`")),
        "{raised_limits}"
    );
    for limits in [json!([1]), json!([]), json!("1"), json!(1)] {
        let rejected = mcp.call_tool(
            "workbook_calculate_targets",
            json!({
                "session_id": session_id,
                "targets": [{"sheet":"Sheet1", "start":"A2"}],
                "limits": limits
            }),
        );
        assert_eq!(
            rejected["isError"], true,
            "limits must be an object: {rejected}"
        );
        assert!(
            rejected["content"][0]["text"]
                .as_str()
                .is_some_and(|text| text.contains("invalid type")),
            "{rejected}"
        );
    }
    let empty_history =
        successful_tool(mcp.call_tool("workbook_changes_since", json!({"session_id": session_id})));
    assert_eq!(empty_history["delta"], Value::Null);

    let recalculated = successful_tool(mcp.call_tool(
        "workbook_recalculate",
        json!({"session_id": session_id, "mode": "auto"}),
    ));
    let mcp_delta: CalculationDeltaSummaryDto =
        serde_json::from_value(recalculated.clone()).expect("summary must match the shared DTO");
    assert_eq!(mcp_delta, CalculationDeltaSummaryDto::from(&direct_delta));

    let range = successful_tool(mcp.call_tool(
        "workbook_read_range",
        json!({
            "session_id": session_id,
            "sheet": "Sheet1",
            "start": "A1",
            "end": "A2",
            "offset": 0,
            "limit": 100
        }),
    ));
    assert_eq!(
        range["cells"][1]["calculated"]["value"]["value"],
        json!(6.0)
    );

    let deltas = successful_tool(mcp.call_tool(
        "workbook_changes_since",
        json!({"session_id": session_id, "cursor": 0, "limit": 100}),
    ));
    assert_eq!(deltas["delta"], recalculated);
    let changed: Vec<CalculationDeltaCellDto> =
        serde_json::from_value(deltas["changed_cells"].clone()).expect("shared cell DTOs");
    assert_eq!(changed, direct_delta.changed_cells);
    assert_eq!(deltas["next_cursor"], Value::Null);

    let saved = successful_tool(mcp.call_tool(
        "workbook_save_as",
        json!({
            "session_id": session_id,
            "path": mcp_output,
            "invalidate_unavailable": false,
            "replace_existing": false
        }),
    ));
    let mcp_write_report: WriteReportDto = serde_json::from_value(saved["report"].clone())
        .expect("write report must match the shared DTO");
    assert_eq!(mcp_write_report, direct_write_report);
    assert_eq!(
        saved["report"]["output_sha256"],
        direct_write_report.output_sha256
    );
    assert!(mcp_output.is_file());

    let overwrite_error = failed_tool(mcp.call_tool(
        "workbook_save_as",
        json!({
            "session_id": session_id,
            "path": mcp_output,
            "replace_existing": true
        }),
    ));
    assert_eq!(overwrite_error["code"], "mcp.output.overwrite_disallowed");

    let edit = vec![WorkbookChangeDto::SetValue {
        sheet: "Sheet1".to_owned(),
        address: "A1".to_owned(),
        value: WritableCellValueDto::Number { value: 5.0 },
    }];
    let mut direct_source = WorkbookSession::open_path(&mcp_output).expect("direct source");
    let source_revision = direct_source.summary().semantic_revision;
    direct_source
        .apply_changes(
            source_revision,
            EditBatchDto {
                changes: edit.clone(),
            },
        )
        .expect("direct source edit");
    let direct_edit_report = direct_source
        .save_edits_path(
            root.path.join("rust-edits.xlsx"),
            EditWriteOptionsDto::default(),
        )
        .expect("direct edits save");
    let opened = successful_tool(mcp.call_tool("workbook_open", json!({"path": mcp_output})));
    let source_id = opened["session_id"]
        .as_str()
        .expect("open must return a session ID")
        .to_owned();
    successful_tool(mcp.call_tool(
        "workbook_apply_changes",
        json!({
            "session_id": source_id,
            "expected_revision": opened["summary"]["semantic_revision"],
            "changes": edit
        }),
    ));
    let mcp_edits = root.path.join("mcp-edits.xlsx");
    let edits_saved = successful_tool(mcp.call_tool(
        "workbook_save_edits_as",
        json!({"session_id": source_id, "path": mcp_edits}),
    ));
    let mcp_edit_report: EditWriteReportDto = serde_json::from_value(edits_saved["report"].clone())
        .expect("edit report must match the shared DTO");
    assert_eq!(mcp_edit_report, direct_edit_report);
    assert_eq!(mcp_edit_report.affected_formulas[0].address, "A2");
    assert!(mcp_edits.is_file());
    let edits_overwrite = failed_tool(mcp.call_tool(
        "workbook_save_edits_as",
        json!({"session_id": source_id, "path": mcp_edits, "replace_existing": true}),
    ));
    assert_eq!(edits_overwrite["code"], "mcp.output.overwrite_disallowed");
    let created_edits = failed_tool(mcp.call_tool(
        "workbook_save_edits_as",
        json!({"session_id": session_id, "path": root.path.join("created-edits.xlsx")}),
    ));
    assert_eq!(created_edits["code"], "xlsx.write.invalid_package_plan");

    let outside_error = failed_tool(mcp.call_tool("workbook_open", json!({"path": outside_input})));
    assert_eq!(outside_error["code"], "mcp.path.outside_root");

    let resources = mcp.request("resources/list", json!({}));
    let resource_entries = resources["result"]["resources"]
        .as_array()
        .expect("resources must be an array");
    assert!(
        resource_entries
            .iter()
            .any(|resource| resource["uri"] == "cellrune://support/functions")
    );
    let summary_uri = format!("cellrune://sessions/{session_id}/summary");
    assert!(
        resource_entries
            .iter()
            .any(|resource| resource["uri"] == summary_uri)
    );
    let catalog = mcp.request(
        "resources/read",
        json!({"uri": "cellrune://support/functions"}),
    );
    let catalog_text = catalog["result"]["contents"][0]["text"]
        .as_str()
        .expect("catalog resource must contain JSON text");
    let catalog_json: Value =
        serde_json::from_str(catalog_text).expect("catalog resource must be valid JSON");
    assert_eq!(
        catalog_json,
        serde_json::to_value(function_catalog()).expect("interop catalog must serialize")
    );
    let session_resource = mcp.request("resources/read", json!({"uri": summary_uri}));
    let session_resource_text = session_resource["result"]["contents"][0]["text"]
        .as_str()
        .expect("session resource must contain JSON text");
    let session_resource_json: Value =
        serde_json::from_str(session_resource_text).expect("session resource must be valid JSON");
    assert_eq!(session_resource_json["semantic_revision"], 1);
    let templates = mcp.request("resources/templates/list", json!({}));
    assert_eq!(
        templates["result"]["resourceTemplates"][0]["uriTemplate"],
        "cellrune://sessions/{session_id}/summary"
    );

    successful_tool(mcp.call_tool("workbook_close", json!({"session_id": session_id})));
    let reopened = successful_tool(mcp.call_tool("workbook_open", json!({"path": mcp_output})));
    let reopened_id = reopened["session_id"]
        .as_str()
        .expect("reopen must return a session ID")
        .to_owned();
    let reopened_capabilities = successful_tool(mcp.call_tool(
        "workbook_scan_capabilities",
        json!({"session_id": reopened_id}),
    ));
    assert_eq!(reopened_capabilities["supported_count"], 1);
    successful_tool(mcp.call_tool(
        "workbook_recalculate",
        json!({"session_id": reopened_id, "mode": "auto"}),
    ));
    let reopened_range = successful_tool(mcp.call_tool(
        "workbook_read_range",
        json!({
            "session_id": reopened_id,
            "sheet": "Sheet1",
            "start": "A2",
            "end": "A2"
        }),
    ));
    assert_eq!(
        reopened_range["cells"][0]["calculated"]["value"]["value"],
        json!(6.0)
    );

    let (status, stderr, response_lines) = mcp.finish();
    assert!(status.success());
    assert!(stderr.contains("CellRune MCP stdio server starting"));
    assert!(!response_lines.is_empty());
    for line in response_lines {
        serde_json::from_str::<Value>(&line)
            .expect("logging must never contaminate stdout protocol lines");
    }
}

#[test]
fn table_authoring_v2_is_available_as_a_separate_stdio_contract() {
    let root = TestDirectory::new("table-authoring-v2");
    let contract_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../binding-contract/table-authoring-v2.json");
    let contract: Value = serde_json::from_slice(
        &fs::read(&contract_path).expect("shared table contract must be readable"),
    )
    .expect("shared table contract must be valid JSON");
    let fixture_name = contract["fixture"]
        .as_str()
        .expect("table contract fixture name");
    let input = root.path.join(fixture_name);
    fs::copy(
        contract_path
            .parent()
            .expect("contract directory")
            .join(fixture_name),
        &input,
    )
    .expect("shared table fixture must be copied beneath the approved root");

    let mut mcp = McpProcess::start(&root.path, &[]);
    mcp.initialize();
    let opened = successful_tool(mcp.call_tool("workbook_open", json!({"path": input})));
    let session_id = opened["session_id"]
        .as_str()
        .expect("open must return a session ID")
        .to_owned();
    let revision = opened["summary"]["semantic_revision"]
        .as_u64()
        .expect("summary revision");
    let unknown_column = failed_tool(mcp.call_tool(
        "workbook_apply_changes_v2",
        json!({
            "session_id": session_id,
            "expected_revision": revision,
            "changes": [{
                "kind": "rename_table_column",
                "table_id": contract["table_id"],
                "column_id": 99,
                "new_name": "Missing"
            }]
        }),
    ));
    assert_eq!(unknown_column["code"], "validation.unknown_table_column_id");
    let unchanged =
        successful_tool(mcp.call_tool("workbook_summary", json!({"session_id": session_id})));
    assert_eq!(unchanged["summary"]["semantic_revision"], revision);

    let receipt = successful_tool(mcp.call_tool(
        "workbook_apply_changes_v2",
        json!({
            "session_id": session_id,
            "expected_revision": revision,
            "changes": [
                {
                    "kind": "rename_table",
                    "table_id": contract["table_id"],
                    "new_display_name": contract["new_display_name"]
                },
                {
                    "kind": "rename_table_column",
                    "table_id": contract["table_id"],
                    "column_id": contract["column_id"],
                    "new_name": contract["new_column_name"]
                },
                {
                    "kind": "set_table_range",
                    "table_id": contract["table_id"],
                    "range": contract["expected_range"]
                }
            ]
        }),
    ));
    assert_eq!(receipt["schema_version"], contract["schema_version"]);
    assert_eq!(
        receipt["changed_table_ids"],
        json!([contract["table_id"].clone()])
    );
    let summary =
        successful_tool(mcp.call_tool("workbook_summary", json!({"session_id": session_id})));
    let tables = summary["summary"]["sheets"][0]["tables"]
        .as_array()
        .expect("tables");
    let table = tables
        .iter()
        .find(|table| table["id"] == contract["table_id"])
        .expect("edited table");
    assert_eq!(table["display_name"], contract["new_display_name"]);
    assert_eq!(table["range"], contract["expected_range"]);
    let columns = successful_tool(mcp.call_tool(
        "workbook_sheet_details",
        json!({"session_id": session_id, "sheet": "Data", "section": "table_columns"}),
    ));
    assert!(
        columns["table_columns"]
            .as_array()
            .expect("table columns")
            .iter()
            .any(|column| column["table_id"] == contract["table_id"]
                && column["id"] == contract["column_id"]
                && column["name"] == contract["new_column_name"])
    );
    let formula = successful_tool(mcp.call_tool(
        "workbook_read_range",
        json!({
            "session_id": session_id,
            "sheet": "Data",
            "start": "E1",
            "end": "E1"
        }),
    ));
    assert_eq!(formula["cells"][0]["formula"], "=SUM(Orders[Gross Amount])");
    let empty = tables
        .iter()
        .find(|table| table["id"] == contract["empty_table_id"])
        .expect("empty table");
    assert_eq!(empty["display_name"], contract["empty_table_name"]);
    assert_eq!(empty["range"], contract["empty_table_range"]);

    successful_tool(mcp.call_tool(
        "workbook_recalculate",
        json!({"session_id": session_id, "mode": "full"}),
    ));
    let output = root.path.join("table-authoring-v2-output.xlsx");
    successful_tool(mcp.call_tool(
        "workbook_save_as",
        json!({
            "session_id": session_id,
            "path": output,
            "invalidate_unavailable": true,
            "replace_existing": false
        }),
    ));
    let reopened = successful_tool(mcp.call_tool("workbook_open", json!({"path": output})));
    let reopened_tables = reopened["summary"]["sheets"][0]["tables"]
        .as_array()
        .expect("reopened tables");
    let reopened_table = reopened_tables
        .iter()
        .find(|table| table["id"] == contract["table_id"])
        .expect("reopened edited table");
    assert_eq!(reopened_table["display_name"], contract["new_display_name"]);
    assert_eq!(reopened_table["range"], contract["expected_range"]);

    let (status, _, _) = mcp.finish();
    assert!(status.success());
}

#[test]
fn calculation_compatibility_modes_are_stdio_visible() {
    let root = TestDirectory::new("calculation-modes");
    let mut mcp = McpProcess::start(&root.path, &[]);
    mcp.initialize();
    let session_id = successful_tool(mcp.call_tool("workbook_create", json!({})))["session_id"]
        .as_str()
        .expect("create must return a session ID")
        .to_owned();
    successful_tool(mcp.call_tool(
        "workbook_apply_changes",
        json!({
            "session_id": session_id,
            "expected_revision": 0,
            "changes": [
                {
                    "kind": "set_formula",
                    "sheet": "Sheet1",
                    "address": "A1",
                    "formula": "=0.1+0.2-0.3",
                    "dynamic_range": null
                },
                {
                    "kind": "set_formula",
                    "sheet": "Sheet1",
                    "address": "A2",
                    "formula": "=RATE(360,-6,1000,0,0,0.5)",
                    "dynamic_range": null
                }
            ]
        }),
    ));

    successful_tool(mcp.call_tool(
        "workbook_recalculate",
        json!({"session_id": session_id, "mode": "full"}),
    ));
    let defaults = successful_tool(mcp.call_tool(
        "workbook_read_range",
        json!({
            "session_id": session_id,
            "sheet": "Sheet1",
            "start": "A1",
            "end": "A2"
        }),
    ));
    assert_eq!(
        defaults["cells"][0]["calculated"]["value"]["value"],
        json!(0.0)
    );
    assert_eq!(
        defaults["cells"][1]["calculated"]["value"]["value"],
        json!("#NUM!")
    );

    successful_tool(mcp.call_tool(
        "workbook_recalculate",
        json!({
            "session_id": session_id,
            "mode": "full",
            "arithmetic_semantics": "ieee_754",
            "financial_solver_semantics": "extended_search"
        }),
    ));
    let legacy = successful_tool(mcp.call_tool(
        "workbook_read_range",
        json!({
            "session_id": session_id,
            "sheet": "Sheet1",
            "start": "A1",
            "end": "A2"
        }),
    ));
    assert_ne!(
        legacy["cells"][0]["calculated"]["value"]["value"],
        json!(0.0)
    );
    let rate = legacy["cells"][1]["calculated"]["value"]["value"]
        .as_f64()
        .expect("extended search produces a number");
    assert!((rate - 0.005_005_825).abs() < 1e-9);

    let (status, _, _) = mcp.finish();
    assert!(status.success());
}

#[test]
fn random_seed_is_a_stdio_calculation_argument() {
    let root = TestDirectory::new("random-seed");
    let mut mcp = McpProcess::start(&root.path, &[]);
    mcp.initialize();
    let session_id = successful_tool(mcp.call_tool("workbook_create", json!({})))["session_id"]
        .as_str()
        .expect("create must return a session ID")
        .to_owned();
    successful_tool(mcp.call_tool(
        "workbook_apply_changes",
        json!({
            "session_id": session_id,
            "expected_revision": 0,
            "changes": [
                {
                    "kind": "set_formula",
                    "sheet": "Sheet1",
                    "address": "A1",
                    "formula": "=RAND()",
                    "dynamic_range": null
                },
                {
                    "kind": "set_formula",
                    "sheet": "Sheet1",
                    "address": "A2",
                    "formula": "=RANDBETWEEN(1,1000000)",
                    "dynamic_range": null
                },
                {
                    "kind": "set_formula",
                    "sheet": "Sheet1",
                    "address": "B1",
                    "formula": "=1+1",
                    "dynamic_range": null
                }
            ]
        }),
    ));
    let read = |mcp: &mut McpProcess| {
        successful_tool(mcp.call_tool(
            "workbook_read_range",
            json!({"session_id": session_id, "sheet": "Sheet1", "start": "A1", "end": "A2"}),
        ))["cells"]
            .as_array()
            .expect("range cells")
            .iter()
            .map(|cell| cell["calculated"].clone())
            .collect::<Vec<_>>()
    };

    successful_tool(mcp.call_tool(
        "workbook_recalculate",
        json!({"session_id": session_id, "mode": "full"}),
    ));
    assert!(
        read(&mut mcp)
            .iter()
            .all(|result| result["code"] == "calculation.volatile_input_missing")
    );
    successful_tool(mcp.call_tool(
        "workbook_recalculate",
        json!({"session_id": session_id, "mode": "full", "random_seed": 7}),
    ));
    let first = read(&mut mcp);
    assert!(first.iter().all(|result| result["kind"] == "value"));
    let targeted = successful_tool(mcp.call_tool(
        "workbook_calculate_targets",
        json!({
            "session_id": session_id,
            "targets": [{"sheet": "Sheet1", "start": "A1", "end": "A2"}],
            "options": {"random_seed": 7}
        }),
    ));
    assert_eq!(
        targeted["cells"]
            .as_array()
            .expect("targeted cells")
            .iter()
            .map(|cell| cell["result"].clone())
            .collect::<Vec<_>>(),
        first
    );
    successful_tool(mcp.call_tool(
        "workbook_recalculate",
        json!({"session_id": session_id, "mode": "full", "random_seed": 8}),
    ));
    assert_ne!(read(&mut mcp), first);

    let preview = successful_tool(mcp.call_tool(
        "workbook_preview_changes",
        json!({
            "session_id": session_id,
            "expected_revision": 1,
            "changes": [{
                "kind": "set_value",
                "sheet": "Sheet1",
                "address": "C1",
                "value": {"kind": "number", "value": 1.0}
            }],
            "random_seed": 7
        }),
    ));
    assert_eq!(preview["report"]["calculation_options"]["random_seed"], 7);
    successful_tool(mcp.call_tool(
        "workbook_discard_preview",
        json!({"session_id": session_id, "preview_id": preview["preview_id"]}),
    ));
    let incremental = successful_tool(mcp.call_tool(
        "workbook_recalculate",
        json!({"session_id": session_id, "random_seed": 9}),
    ));
    assert_eq!(incremental["mode"], "incremental");
    assert_eq!(incremental["reason"], "dirty_subset");
    assert_eq!(incremental["evaluated_count"], 2);
    let invalid = mcp.call_tool(
        "workbook_recalculate",
        json!({"session_id": session_id, "random_seed": -1}),
    );
    assert_eq!(
        invalid["isError"], true,
        "a negative seed must be rejected: {invalid}"
    );

    let (status, _, _) = mcp.finish();
    assert!(status.success());
}

#[test]
fn sheet_deletion_is_a_stdio_change_that_names_its_removed_results() {
    let root = TestDirectory::new("sheet-deletion");
    let mut mcp = McpProcess::start(&root.path, &[]);
    mcp.initialize();
    let listed = mcp.request("tools/list", json!({}));
    let apply = listed["result"]["tools"]
        .as_array()
        .expect("tool list must be an array")
        .iter()
        .find(|tool| tool["name"] == "workbook_apply_changes")
        .expect("apply changes tool")
        .clone();
    assert!(apply["inputSchema"].to_string().contains("delete_sheet"));
    let session_id = successful_tool(mcp.call_tool("workbook_create", json!({})))["session_id"]
        .as_str()
        .expect("create must return a session ID")
        .to_owned();
    successful_tool(mcp.call_tool(
        "workbook_apply_changes",
        json!({
            "session_id": session_id,
            "expected_revision": 0,
            "changes": [
                {"kind": "add_sheet", "name": "Data"},
                {"kind": "set_value", "sheet": "Data", "address": "A1", "value": {"kind": "number", "value": 2}},
                {"kind": "set_formula", "sheet": "Data", "address": "B1", "formula": "=A1*10", "dynamic_range": null},
                {"kind": "set_formula", "sheet": "Sheet1", "address": "A1", "formula": "=Data!A1+1", "dynamic_range": null}
            ]
        }),
    ));
    successful_tool(mcp.call_tool(
        "workbook_recalculate",
        json!({"session_id": session_id, "mode": "full"}),
    ));
    let receipt = successful_tool(mcp.call_tool(
        "workbook_apply_changes",
        json!({
            "session_id": session_id,
            "expected_revision": 1,
            "changes": [{"kind": "delete_sheet", "sheet": "Data"}]
        }),
    ));
    assert_eq!(receipt["topology_changed"], true);
    let delta = successful_tool(mcp.call_tool(
        "workbook_recalculate",
        json!({"session_id": session_id, "mode": "auto"}),
    ));
    // The deletion leaves every formula of the workbook to calculate again.
    assert_eq!(delta["reason"], "dirty_set_covers_workbook");
    let changes = successful_tool(mcp.call_tool(
        "workbook_changes_since",
        json!({"session_id": session_id, "cursor": 1}),
    ));
    assert_eq!(
        changes["removed_materialized_cells"],
        json!([{"sheet_id": 2, "sheet_name": "Data", "address": "B1"}])
    );
    let range = successful_tool(mcp.call_tool(
        "workbook_read_range",
        json!({"session_id": session_id, "sheet": "Sheet1", "start": "A1", "end": "A1"}),
    ));
    assert_eq!(range["cells"][0]["formula"], "=#REF!+1");
    let error = failed_tool(mcp.call_tool(
        "workbook_apply_changes",
        json!({
            "session_id": session_id,
            "expected_revision": 2,
            "changes": [{"kind": "delete_sheet", "sheet": "Sheet1"}]
        }),
    ));
    assert_eq!(error["code"], "validation.last_visible_sheet");

    let (status, _, _) = mcp.finish();
    assert!(status.success());
}

#[test]
fn sheet_copies_moves_and_table_creation_are_stdio_changes() {
    let root = TestDirectory::new("sheet-structure");
    let mut mcp = McpProcess::start(&root.path, &[]);
    mcp.initialize();
    let listed = mcp.request("tools/list", json!({}));
    let input_schema = |name: &str| {
        listed["result"]["tools"]
            .as_array()
            .expect("tool list must be an array")
            .iter()
            .find(|tool| tool["name"] == name)
            .expect("apply changes tool")["inputSchema"]
            .to_string()
    };
    assert!(input_schema("workbook_apply_changes").contains("copy_sheet"));
    assert!(input_schema("workbook_apply_changes_v2").contains("create_table"));
    let session_id = successful_tool(mcp.call_tool("workbook_create", json!({})))["session_id"]
        .as_str()
        .expect("create must return a session ID")
        .to_owned();
    let receipt = successful_tool(mcp.call_tool(
        "workbook_apply_changes",
        json!({
            "session_id": session_id,
            "expected_revision": 0,
            "changes": [
                {"kind": "set_value", "sheet": "Sheet1", "address": "A1", "value": {"kind": "text", "value": "Item"}},
                {"kind": "set_value", "sheet": "Sheet1", "address": "B1", "value": {"kind": "text", "value": "Amount"}},
                {"kind": "set_value", "sheet": "Sheet1", "address": "B2", "value": {"kind": "number", "value": 2}},
                {"kind": "copy_sheet", "sheet": "Sheet1", "position": 1},
                {"kind": "set_value", "sheet": "Sheet1 (2)", "address": "B2", "value": {"kind": "number", "value": 5}},
                {"kind": "move_sheet", "sheet": "sheet1 (2)", "position": 0}
            ]
        }),
    ));
    assert_eq!(receipt["created_sheet_ids"], json!([2]));
    let error = failed_tool(mcp.call_tool(
        "workbook_apply_changes",
        json!({
            "session_id": session_id,
            "expected_revision": 1,
            "changes": [{"kind": "move_sheet", "sheet": "Sheet1", "position": 2}]
        }),
    ));
    assert_eq!(error["code"], "validation.sheet_position_out_of_range");

    let error = failed_tool(mcp.call_tool(
        "workbook_apply_changes_v2",
        json!({
            "session_id": session_id,
            "expected_revision": 1,
            "changes": [{"kind": "create_table", "sheet": "Sheet1 (2)", "range": "A1:B1"}]
        }),
    ));
    assert_eq!(error["code"], "validation.table_range_invalid");
    let receipt = successful_tool(mcp.call_tool(
        "workbook_apply_changes_v2",
        json!({
            "session_id": session_id,
            "expected_revision": 1,
            "changes": [{"kind": "create_table", "sheet": "Sheet1 (2)", "range": "A1:B2", "name": "Prices"}]
        }),
    ));
    assert_eq!(receipt["changed_table_ids"], json!([1]));
    let summary =
        successful_tool(mcp.call_tool("workbook_summary", json!({"session_id": session_id})));
    let sheets = &summary["summary"]["sheets"];
    assert_eq!(sheets[0]["name"], "Sheet1 (2)");
    assert_eq!(sheets[1]["name"], "Sheet1");
    assert_eq!(sheets[0]["tables"][0]["display_name"], "Prices");
    assert_eq!(sheets[0]["tables"][0]["range"], "A1:B2");

    let (status, _, _) = mcp.finish();
    assert!(status.success());
}

#[test]
fn a_sheet_imports_from_one_stdio_session_into_another() {
    let root = TestDirectory::new("sheet-import");
    let mut mcp = McpProcess::start(&root.path, &[]);
    mcp.initialize();
    let session = |mcp: &mut McpProcess| {
        successful_tool(mcp.call_tool("workbook_create", json!({})))["session_id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let source = session(&mut mcp);
    let target = session(&mut mcp);
    successful_tool(mcp.call_tool(
        "workbook_apply_changes",
        json!({"session_id": source, "expected_revision": 0, "changes": [
            {"kind": "set_value", "sheet": "Sheet1", "address": "A1",
             "value": {"kind": "number", "value": 3}},
            {"kind": "set_formula", "sheet": "Sheet1", "address": "B1", "formula": "=Sheet1!A1*2"}
        ]}),
    ));
    let receipt = successful_tool(mcp.call_tool(
        "workbook_import_sheet",
        json!({"session_id": target, "expected_revision": 0, "source_session_id": source,
               "sheet": "sheet1", "position": 1}),
    ));
    assert_eq!(receipt["created_sheet_ids"], json!([2]));
    assert_eq!(receipt["inverse"]["change_count"], 1);
    let summary = successful_tool(mcp.call_tool("workbook_summary", json!({"session_id": target})));
    assert_eq!(summary["summary"]["sheets"][1]["name"], "Sheet1 (2)");
    let page = successful_tool(mcp.call_tool(
        "workbook_read_range",
        json!({"session_id": target, "sheet": "Sheet1 (2)", "start": "B1", "end": "B1"}),
    ));
    assert_eq!(page["cells"][0]["formula"], "='Sheet1 (2)'!A1*2");

    successful_tool(mcp.call_tool(
        "workbook_apply_changes",
        json!({"session_id": source, "expected_revision": 1, "changes": [
            {"kind": "set_formula", "sheet": "Sheet1", "address": "C1", "formula": "=Sheet9!A1"}
        ]}),
    ));
    let error = failed_tool(mcp.call_tool(
        "workbook_import_sheet",
        json!({"session_id": target, "expected_revision": 1, "source_session_id": source,
               "sheet": "Sheet1", "position": 0}),
    ));
    assert_eq!(error["code"], "validation.sheet_import_unsupported");

    let (status, _, _) = mcp.finish();
    assert!(status.success());
}

#[test]
fn row_insertion_is_a_stdio_change_whose_receipt_undoes_it() {
    let root = TestDirectory::new("grid-edit");
    let mut mcp = McpProcess::start(&root.path, &[]);
    mcp.initialize();
    let listed = mcp.request("tools/list", json!({}));
    let apply = listed["result"]["tools"]
        .as_array()
        .expect("tool list must be an array")
        .iter()
        .find(|tool| tool["name"] == "workbook_apply_changes")
        .expect("apply changes tool")
        .clone();
    for kind in ["insert_rows", "delete_columns", "move_range", "copy_range"] {
        assert!(apply["inputSchema"].to_string().contains(kind), "{kind}");
    }
    let session_id = successful_tool(mcp.call_tool("workbook_create", json!({})))["session_id"]
        .as_str()
        .expect("create must return a session ID")
        .to_owned();
    successful_tool(mcp.call_tool(
        "workbook_apply_changes",
        json!({
            "session_id": session_id,
            "expected_revision": 0,
            "changes": [
                {"kind": "set_value", "sheet": "Sheet1", "address": "A2", "value": {"kind": "number", "value": 2}},
                {"kind": "set_formula", "sheet": "Sheet1", "address": "B1", "formula": "=A2*10", "dynamic_range": null}
            ]
        }),
    ));
    let receipt = successful_tool(mcp.call_tool(
        "workbook_apply_changes",
        json!({
            "session_id": session_id,
            "expected_revision": 1,
            "changes": [{"kind": "insert_rows", "sheet": "Sheet1", "row": 1, "count": 2}]
        }),
    ));
    assert_eq!(receipt["topology_changed"], true);
    assert_eq!(
        receipt["inverse"],
        json!({"change_count": 1, "unrestored_count": 0})
    );
    let inverse = inverse_changes(&mut mcp, &session_id, &receipt);
    assert_eq!(
        inverse,
        json!([{"kind": "delete_rows", "sheet": "Sheet1", "first": 1, "last": 2}])
    );
    let range = successful_tool(mcp.call_tool(
        "workbook_read_range",
        json!({"session_id": session_id, "sheet": "Sheet1", "start": "B3", "end": "B3"}),
    ));
    assert_eq!(range["cells"][0]["formula"], "=A4*10");
    successful_tool(mcp.call_tool(
        "workbook_apply_changes_v2",
        json!({
            "session_id": session_id,
            "expected_revision": 2,
            "changes": inverse
        }),
    ));
    let range = successful_tool(mcp.call_tool(
        "workbook_read_range",
        json!({"session_id": session_id, "sheet": "Sheet1", "start": "B1", "end": "B1"}),
    ));
    assert_eq!(range["cells"][0]["formula"], "=A2*10");
    let error = failed_tool(mcp.call_tool(
        "workbook_apply_changes",
        json!({
            "session_id": session_id,
            "expected_revision": 3,
            "changes": [{"kind": "copy_range", "sheet": "Sheet1", "source": "A1:A2", "destination": "C1:C3"}]
        }),
    ));
    assert_eq!(error["code"], "validation.copy_destination_shape");
}

#[test]
fn stdio_numbers_reach_the_workbook_exactly() {
    // Both have 17 significant digits; a JSON parser without correct rounding reads them one
    // ULP away.
    let serial = 45_158.311_281_307_004;
    let number = 1_234.567_890_123_456_7;
    let root = TestDirectory::new("exact-numbers");
    let mut mcp = McpProcess::start(&root.path, &[]);
    mcp.initialize();
    let session_id = successful_tool(mcp.call_tool("workbook_create", json!({})))["session_id"]
        .as_str()
        .expect("create must return a session ID")
        .to_owned();
    successful_tool(mcp.call_tool(
        "workbook_apply_changes",
        json!({
            "session_id": session_id,
            "expected_revision": 0,
            "changes": [
                {
                    "kind": "set_formula",
                    "sheet": "Sheet1",
                    "address": "A1",
                    "formula": "=NOW()",
                    "dynamic_range": null
                },
                {
                    "kind": "set_formula",
                    "sheet": "Sheet1",
                    "address": "A2",
                    "formula": "=TODAY()",
                    "dynamic_range": null
                },
                {
                    "kind": "set_value",
                    "sheet": "Sheet1",
                    "address": "B1",
                    "value": {"kind": "number", "value": number}
                }
            ]
        }),
    ));

    let targeted = successful_tool(mcp.call_tool(
        "workbook_calculate_targets",
        json!({
            "session_id": session_id,
            "targets": [{"sheet": "Sheet1", "start": "A1", "end": "A2"}],
            "options": {"now_serial": serial, "today_serial": serial}
        }),
    ));
    assert_eq!(
        targeted["cells"]
            .as_array()
            .expect("targeted cells")
            .iter()
            .map(|cell| cell["result"]["value"]["value"].as_f64())
            .collect::<Vec<_>>(),
        [Some(serial), Some(serial)]
    );
    let range = successful_tool(mcp.call_tool(
        "workbook_read_range",
        json!({"session_id": session_id, "sheet": "Sheet1", "start": "B1", "end": "B1"}),
    ));
    assert_eq!(
        range["cells"][0]["source_value"]["value"].as_f64(),
        Some(number)
    );

    let (status, _, _) = mcp.finish();
    assert!(status.success());
}

#[test]
fn response_limit_failures_do_not_commit_session_edit_or_file_state() {
    let root = TestDirectory::new("response-limit");
    let mut mcp = McpProcess::start(&root.path, &["--max-response-bytes", "8192"]);
    mcp.initialize();
    let created = successful_tool(mcp.call_tool("workbook_create", json!({})));
    let session_id = created["session_id"]
        .as_str()
        .expect("create must return a session ID")
        .to_owned();
    // The answer names the sheets a batch creates.
    let changes = (0..1_000)
        .map(|index| json!({"kind": "add_sheet", "name": format!("Added{index}")}))
        .collect::<Vec<_>>();
    let edit_result = mcp.call_tool(
        "workbook_apply_changes",
        json!({
            "session_id": session_id,
            "expected_revision": 0,
            "changes": changes
        }),
    );
    assert_eq!(
        failed_tool(edit_result)["code"],
        "mcp.response.byte_limit_exceeded"
    );
    let summary =
        successful_tool(mcp.call_tool("workbook_summary", json!({"session_id": session_id})));
    assert_eq!(summary["summary"]["semantic_revision"], 0);
    assert_eq!(
        summary["summary"]["sheets"].as_array().map(Vec::len),
        Some(1)
    );

    let save_session = successful_tool(mcp.call_tool("workbook_create", json!({})))["session_id"]
        .as_str()
        .expect("create must return a session ID")
        .to_owned();
    let sheets = (2..=200)
        .map(|index| json!({"kind": "add_sheet", "name": format!("Sheet{index}")}))
        .collect::<Vec<_>>();
    successful_tool(mcp.call_tool(
        "workbook_apply_changes",
        json!({"session_id": save_session, "expected_revision": 0, "changes": sheets}),
    ));
    successful_tool(mcp.call_tool(
        "workbook_recalculate",
        json!({"session_id": save_session, "mode": "full"}),
    ));
    let output = root.path.join("must-not-exist.xlsx");
    let save_error = failed_tool(mcp.call_tool(
        "workbook_save_as",
        json!({
            "session_id": save_session,
            "path": output,
            "replace_existing": false
        }),
    ));
    assert_eq!(save_error["code"], "mcp.response.byte_limit_exceeded");
    assert!(
        !output.exists(),
        "a rejected response must not create a file"
    );

    let input = root.path.join("large-summary.xlsx");
    let mut direct = WorkbookSession::create();
    for index in 0..100 {
        direct
            .add_sheet(&format!("DirectSheet{}", index + 2))
            .expect("direct sheet add must succeed");
    }
    direct
        .calculate(CalculationOptionsDto::default())
        .expect("direct calculation must succeed");
    direct
        .save_path(&input, WriteOptionsDto::default())
        .expect("direct fixture save must succeed");
    let resources_before = mcp.request("resources/list", json!({}))["result"]["resources"]
        .as_array()
        .map(Vec::len)
        .expect("resources must be an array");
    let open_error = failed_tool(mcp.call_tool("workbook_open", json!({"path": input})));
    assert_eq!(open_error["code"], "mcp.response.byte_limit_exceeded");
    let resources_after = mcp.request("resources/list", json!({}))["result"]["resources"]
        .as_array()
        .map(Vec::len)
        .expect("resources must be an array");
    assert_eq!(
        resources_after, resources_before,
        "a rejected open must not retain a workbook session"
    );

    let (status, _, _) = mcp.finish();
    assert!(status.success());
}

#[test]
fn edit_details_page_the_last_edit_and_the_last_preview() {
    let root = TestDirectory::new("edit-details");
    let mut mcp = McpProcess::start(&root.path, &["--max-response-bytes", "8192"]);
    mcp.initialize();
    let session_id = successful_tool(mcp.call_tool("workbook_create", json!({})))["session_id"]
        .as_str()
        .expect("create must return a session ID")
        .to_owned();
    let changes = (1..=100)
        .map(|row| {
            json!({"kind": "set_value", "sheet": "Sheet1", "address": format!("A{row}"),
                   "value": {"kind": "number", "value": row}})
        })
        .collect::<Vec<_>>();
    let edit = successful_tool(mcp.call_tool(
        "workbook_apply_changes",
        json!({"session_id": session_id, "expected_revision": 0, "changes": changes}),
    ));
    assert_eq!(edit["changed_cell_count"], 100);
    assert!(edit.get("inverse").is_none());
    let details = |edit: &Value, section: &str| json!({"session_id": session_id, "edit_id": edit["edit_id"], "section": section});
    let mut position = details(&edit, "changed_cells");
    let mut addresses = Vec::new();
    let mut pages = 0;
    loop {
        let page = successful_tool(mcp.call_tool("workbook_edit_details", position.clone()));
        assert_eq!(page["total"], 100);
        assert!(page.get("changes").is_none());
        addresses.extend(
            page["cells"]
                .as_array()
                .expect("cells")
                .iter()
                .map(|cell| cell["address"].as_str().expect("address").to_owned()),
        );
        pages += 1;
        if page["next_offset"].is_null() {
            break;
        }
        position["offset"] = page["next_offset"].clone();
    }
    assert!(pages > 1, "100 cells exceed one 8192-byte response");
    assert_eq!(
        addresses,
        (1..=100).map(|row| format!("A{row}")).collect::<Vec<_>>()
    );

    let preview = successful_tool(mcp.call_tool(
        "workbook_preview_changes",
        json!({"session_id": session_id, "expected_revision": 1,
               "changes": [{"kind": "insert_rows", "sheet": "Sheet1", "row": 1, "count": 1}]}),
    ));
    let previewed = preview["report"]["edit_receipt"].clone();
    let undo = inverse_changes(&mut mcp, &session_id, &previewed);
    assert_eq!(undo[0]["kind"], "delete_rows");
    successful_tool(mcp.call_tool("workbook_edit_details", details(&edit, "changed_cells")));

    let committed = successful_tool(mcp.call_tool(
        "workbook_commit_preview",
        json!({"session_id": session_id, "preview_id": preview["preview_id"]}),
    ));
    assert_eq!(committed["edit"], previewed);
    assert_eq!(inverse_changes(&mut mcp, &session_id, &previewed), undo);
    for (request, code) in [
        (details(&edit, "changed_cells"), "mcp.edit.not_retained"),
        (
            {
                let mut request = details(&previewed, "unrestored");
                request["offset"] = json!(1);
                request
            },
            "interop.page.offset_out_of_range",
        ),
        (
            {
                let mut request = details(&previewed, "unrestored");
                request["limit"] = json!(10_001);
                request
            },
            "interop.page.limit_exceeded",
        ),
    ] {
        let error = failed_tool(mcp.call_tool("workbook_edit_details", request));
        assert_eq!(error["code"], code);
    }

    let (status, _, _) = mcp.finish();
    assert!(status.success());
}

#[test]
fn a_recalculation_larger_than_a_response_pages_its_changed_cells() {
    let root = TestDirectory::new("recalculation-response-limit");
    let mut mcp = McpProcess::start(&root.path, &["--max-response-bytes", "8192"]);
    mcp.initialize();
    let session_id = successful_tool(mcp.call_tool("workbook_create", json!({})))["session_id"]
        .as_str()
        .expect("create must return a session ID")
        .to_owned();
    successful_tool(mcp.call_tool(
        "workbook_apply_changes",
        json!({
            "session_id": session_id,
            "expected_revision": 0,
            "changes": [{
                "kind": "set_formula",
                "sheet": "Sheet1",
                "address": "A1",
                "formula": "=SEQUENCE(40)",
                "dynamic_range": "A1:A40"
            }]
        }),
    ));

    let installed = successful_tool(mcp.call_tool(
        "workbook_recalculate",
        json!({"session_id": session_id, "mode": "full"}),
    ));
    assert_eq!(installed["result_revision"], 1);
    assert_eq!(installed["changed_cell_count"], 40);

    let mut position = json!({"session_id": session_id});
    let mut addresses = Vec::new();
    let mut pages = 0;
    loop {
        let page = successful_tool(mcp.call_tool("workbook_changes_since", position.clone()));
        assert_eq!(page["delta"], installed);
        addresses.extend(
            page["changed_cells"]
                .as_array()
                .expect("changed cells")
                .iter()
                .map(|change| {
                    change["cell"]["address"]
                        .as_str()
                        .expect("address")
                        .to_owned()
                }),
        );
        pages += 1;
        if page["next_cursor"].is_null() {
            break;
        }
        position["cursor"] = page["next_cursor"].clone();
        position["offset"] = page["next_offset"].clone();
    }
    assert!(pages > 1, "40 cells exceed one 8192-byte response");
    assert_eq!(
        addresses,
        (1..=40).map(|row| format!("A{row}")).collect::<Vec<_>>()
    );

    let (status, _, _) = mcp.finish();
    assert!(status.success());
}

#[test]
fn resource_protocol_errors_and_byte_bounded_pagination_are_stdio_visible() {
    let root = TestDirectory::new("resource-pagination");
    let mut mcp = McpProcess::start(
        &root.path,
        &["--max-sessions", "64", "--max-response-bytes", "8192"],
    );
    mcp.initialize();
    let mut session_ids = Vec::new();
    for _ in 0..60 {
        let created = successful_tool(mcp.call_tool("workbook_create", json!({})));
        session_ids.push(
            created["session_id"]
                .as_str()
                .expect("create must return a session ID")
                .to_owned(),
        );
    }

    let mut cursor = None;
    let mut resource_uris = std::collections::BTreeSet::new();
    let mut page_count = 0;
    loop {
        let params = cursor
            .as_ref()
            .map_or_else(|| json!({}), |cursor| json!({"cursor": cursor}));
        let response = mcp.request("resources/list", params);
        let result = &response["result"];
        assert!(
            serde_json::to_vec(result)
                .expect("resource result must serialize")
                .len()
                <= 8_192,
            "each result must honor the configured serialized-byte limit"
        );
        let resources = result["resources"]
            .as_array()
            .expect("resources must be an array");
        assert!(!resources.is_empty(), "issued pages must make progress");
        for resource in resources {
            let uri = resource["uri"]
                .as_str()
                .expect("resource URI must be a string")
                .to_owned();
            assert!(
                resource_uris.insert(uri),
                "a resource must not repeat across cursor pages"
            );
        }
        page_count += 1;
        cursor = result["nextCursor"].as_str().map(str::to_owned);
        if cursor.is_none() {
            break;
        }
    }

    assert!(page_count > 1);
    assert_eq!(resource_uris.len(), session_ids.len() + 1);
    assert!(resource_uris.contains("cellrune://support/functions"));
    for session_id in &session_ids {
        assert!(resource_uris.contains(&format!("cellrune://sessions/{session_id}/summary")));
    }

    let malformed = mcp.request("resources/list", json!({"cursor": "not-a-cellrune-cursor"}));
    assert_eq!(malformed["error"]["code"], -32_602);
    assert_eq!(
        malformed["error"]["data"]["code"],
        "mcp.resource.cursor_invalid"
    );

    let missing = mcp.request(
        "resources/read",
        json!({"uri": "cellrune://sessions/workbook-ffffffffffffffff/summary"}),
    );
    assert_eq!(missing["error"]["code"], -32_002);
    assert_eq!(missing["error"]["data"]["code"], "mcp.session.not_found");

    let (status, _, _) = mcp.finish();
    assert!(status.success());
}

#[test]
fn retained_preview_tools_are_thin_stdio_lifecycle_adapters() {
    let root = TestDirectory::new("preview-workflow-root");
    let mut mcp = McpProcess::start(&root.path, &[]);
    mcp.initialize();

    let created = successful_tool(mcp.call_tool("workbook_create", json!({})));
    let session_id = created["session_id"]
        .as_str()
        .expect("create must return a session ID")
        .to_owned();
    successful_tool(mcp.call_tool(
        "workbook_apply_changes_v2",
        json!({
            "session_id": session_id,
            "expected_revision": 0,
            "changes": [
                {"kind": "set_value", "sheet": "Sheet1", "address": "A1", "value": {"kind": "number", "value": 1.0}},
                {"kind": "set_formula", "sheet": "Sheet1", "address": "A2", "formula": "=A1+1"}
            ]
        }),
    ));
    successful_tool(mcp.call_tool(
        "workbook_recalculate",
        json!({"session_id": session_id, "mode": "auto"}),
    ));

    let preview = successful_tool(mcp.call_tool(
        "workbook_preview_changes",
        json!({
            "session_id": session_id,
            "expected_revision": 1,
            "mode": "auto",
            "changes": [{"kind": "set_value", "sheet": "Sheet1", "address": "A1", "value": {"kind": "number", "value": 4.0}}]
        }),
    ));
    let preview_id = preview["preview_id"]
        .as_u64()
        .expect("preview must expose its opaque numeric ID");
    assert_eq!(preview["report"]["base_revision"], 1);
    assert_eq!(preview["report"]["result_revision"], 2);
    assert!(preview["report"]["calculation_options"]["limits"].is_object());

    let no_op = successful_tool(mcp.call_tool(
        "workbook_apply_changes_v2",
        json!({
            "session_id": session_id,
            "expected_revision": 1,
            "changes": [
                {"kind": "set_value", "sheet": "Sheet1", "address": "A1", "value": {"kind": "number", "value": 1.0}}
            ]
        }),
    ));
    assert_eq!(no_op["base_revision"], 1);
    assert_eq!(no_op["result_revision"], 1);

    successful_tool(mcp.call_tool("workbook_summary", json!({"session_id": session_id})));
    successful_tool(mcp.call_tool(
        "workbook_read_range",
        json!({
            "session_id": session_id,
            "sheet": "Sheet1",
            "start": "A1",
            "end": "A2",
            "offset": 0,
            "limit": 10
        }),
    ));
    successful_tool(mcp.call_tool("workbook_function_usage", json!({"session_id": session_id})));
    successful_tool(mcp.call_tool(
        "workbook_changes_since",
        json!({"session_id": session_id, "cursor": 0, "limit": 10}),
    ));
    let read_only_output = root.path.join("preview-read-only-save.xlsx");
    successful_tool(mcp.call_tool(
        "workbook_save_as",
        json!({
            "session_id": session_id,
            "path": read_only_output,
            "invalidate_unavailable": false,
            "replace_existing": false
        }),
    ));

    let first_page = successful_tool(mcp.call_tool(
        "workbook_preview_changes_page",
        json!({
            "session_id": session_id,
            "preview_id": preview_id,
            "section": "preview_results",
            "limit": 1
        }),
    ));
    assert_eq!(first_page["preview_id"], preview_id);
    assert_eq!(first_page["section"], "preview_results");
    assert!(
        first_page["items"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
    );
    if let Some(cursor) = first_page["next_cursor"].as_object() {
        let wrong_section = failed_tool(mcp.call_tool(
            "workbook_preview_changes_page",
            json!({
                "session_id": session_id,
                "preview_id": preview_id,
                "section": "affected",
                "cursor": cursor,
                "limit": 1
            }),
        ));
        assert_eq!(wrong_section["code"], "session.transaction_cursor_invalid");

        let second_page = successful_tool(mcp.call_tool(
            "workbook_preview_changes_page",
            json!({
                "session_id": session_id,
                "preview_id": preview_id,
                "section": "preview_results",
                "cursor": cursor,
                "limit": 1
            }),
        ));
        assert_ne!(second_page["items"], first_page["items"]);
    }

    let receipt = successful_tool(mcp.call_tool(
        "workbook_commit_preview",
        json!({"session_id": session_id, "preview_id": preview_id}),
    ));
    assert_eq!(receipt["edit"]["result_revision"], 2);
    let consumed = failed_tool(mcp.call_tool(
        "workbook_commit_preview",
        json!({"session_id": session_id, "preview_id": preview_id}),
    ));
    assert_eq!(consumed["code"], "interop.preview.not_found");

    let disposable = successful_tool(mcp.call_tool(
        "workbook_preview_changes",
        json!({
            "session_id": session_id,
            "expected_revision": 2,
            "changes": [{"kind": "set_value", "sheet": "Sheet1", "address": "A1", "value": {"kind": "number", "value": 5.0}}]
        }),
    ));
    let disposable_id = disposable["preview_id"]
        .as_u64()
        .expect("replacement preview must expose an ID");
    let discarded = successful_tool(mcp.call_tool(
        "workbook_discard_preview",
        json!({"session_id": session_id, "preview_id": disposable_id}),
    ));
    assert_eq!(discarded["discarded"], true);
    let absent = failed_tool(mcp.call_tool(
        "workbook_preview_changes_page",
        json!({
            "session_id": session_id,
            "preview_id": disposable_id,
            "section": "affected"
        }),
    ));
    assert_eq!(absent["code"], "interop.preview.not_found");

    let (status, _, _) = mcp.finish();
    assert!(status.success());
}

#[test]
fn payload_objects_are_not_read_from_arrays() {
    let root = TestDirectory::new("object-payload-root");
    let mut mcp = McpProcess::start(&root.path, &[]);
    mcp.initialize();
    let created = successful_tool(mcp.call_tool("workbook_create", json!({})));
    let session_id = created["session_id"]
        .as_str()
        .expect("create must return a session ID")
        .to_owned();
    successful_tool(mcp.call_tool(
        "workbook_apply_changes",
        json!({
            "session_id": session_id,
            "expected_revision": 0,
            "changes": [
                {"kind": "set_value", "sheet": "Sheet1", "address": "A1", "value": {"kind": "number", "value": 1.0}},
                {"kind": "set_formula", "sheet": "Sheet1", "address": "B1", "formula": "=A1+1"},
                {"kind": "set_formula", "sheet": "Sheet1", "address": "B2", "formula": "=A1+2"}
            ]
        }),
    ));

    let target = json!({"sheet": "Sheet1", "start": "B1"});
    rejected_arguments(
        mcp.call_tool(
            "workbook_calculate_targets",
            json!({"session_id": session_id, "targets": [target], "options": [null, null, 7]}),
        ),
        "invalid type: sequence, expected struct TargetCalculationOptionsArgs",
    );
    rejected_arguments(
        mcp.call_tool(
            "workbook_calculate_targets",
            json!({"session_id": session_id, "targets": [["Sheet1", "B1"]]}),
        ),
        "invalid type: sequence, expected struct CalculationTargetDto",
    );
    let value = json!({"kind": "number", "value": 1.0});
    for changes in [
        json!([["set_value", "Sheet1", "C1", value]]),
        json!([{"kind": "set_value", "sheet": "Sheet1", "address": "C1", "value": ["number", 1.0]}]),
        json!([["rename_table", 1, "Renamed"]]),
    ] {
        let arguments =
            json!({"session_id": session_id, "expected_revision": 1, "changes": changes});
        rejected_arguments(
            mcp.call_tool("workbook_apply_changes", arguments.clone()),
            "invalid type: sequence, expected internally tagged enum",
        );
        for tool in ["workbook_apply_changes_v2", "workbook_preview_changes"] {
            rejected_arguments(
                mcp.call_tool(tool, arguments.clone()),
                "data did not match any variant of untagged enum WorkbookChangeV2Dto",
            );
        }
    }
    let unchanged =
        successful_tool(mcp.call_tool("workbook_summary", json!({"session_id": session_id})));
    assert_eq!(unchanged["summary"]["semantic_revision"], 1);

    let preview = successful_tool(mcp.call_tool(
        "workbook_preview_changes",
        json!({
            "session_id": session_id,
            "expected_revision": 1,
            "changes": [{"kind": "set_value", "sheet": "Sheet1", "address": "A1", "value": {"kind": "number", "value": 2.0}}]
        }),
    ));
    let page = |cursor: Value| {
        json!({
            "session_id": session_id,
            "preview_id": preview["preview_id"],
            "section": "affected",
            "cursor": cursor,
            "limit": 1
        })
    };
    let first = successful_tool(mcp.call_tool("workbook_preview_changes_page", page(Value::Null)));
    let cursor = first["next_cursor"].clone();
    assert!(cursor.is_object(), "{first}");
    rejected_arguments(
        mcp.call_tool(
            "workbook_preview_changes_page",
            page(json!([cursor["preview_id"], cursor["token"]])),
        ),
        "invalid type: sequence, expected struct PreviewCursorDto",
    );
    let second = successful_tool(mcp.call_tool("workbook_preview_changes_page", page(cursor)));
    assert_ne!(second["items"], first["items"]);

    let (status, _, _) = mcp.finish();
    assert!(status.success());
}

#[test]
fn input_paths_outside_every_root_are_rejected_regardless_of_existence() {
    let root = TestDirectory::new("input-boundary-root");
    let outside = TestDirectory::new("input-boundary-outside");
    let existing_outside = outside.path.join("existing.xlsx");
    fs::write(&existing_outside, b"outside root").expect("outside fixture must be written");
    let mut requests = vec![existing_outside, outside.path.join("missing.xlsx")];
    if cfg!(windows) {
        let inside = root.path.join("inside.xlsx");
        fs::write(&inside, b"inside root").expect("inside fixture must be written");
        let inside = inside.to_str().expect("path must be UTF-8");
        requests.extend([
            PathBuf::from(r"\\127.0.0.1\cellrune-unreachable\book.xlsx"),
            PathBuf::from(r"\\?\UNC\127.0.0.1\cellrune-unreachable\book.xlsx"),
            PathBuf::from(format!(r"\\.\{inside}")),
            PathBuf::from(r"\\?\GLOBALROOT\Device\Null"),
        ]);
    }

    let mut mcp = McpProcess::start(&root.path, &[]);
    mcp.initialize();
    for path in requests {
        let error = failed_tool(mcp.call_tool("workbook_open", json!({"path": path})));
        assert_eq!(
            error["code"],
            "mcp.path.outside_root",
            "{} must be rejected as outside every root",
            path.display()
        );
    }
    let parent = root.path.join("..").join("missing.xlsx");
    let error = failed_tool(mcp.call_tool("workbook_open", json!({"path": parent})));
    assert_eq!(error["code"], "mcp.path.invalid");

    let (status, _, _) = mcp.finish();
    assert!(status.success());
}

#[test]
fn display_text_is_a_stateless_stdio_tool() {
    let root = TestDirectory::new("display-text");
    let mut mcp = McpProcess::start(&root.path, &[]);
    mcp.initialize();
    let shown = successful_tool(mcp.call_tool(
        "format_display_text",
        json!({
            "value": {"kind": "number", "value": 46230.5},
            "format_code": "dddd, mmmm d, yyyy h:mm AM/PM",
        }),
    ));
    assert_eq!(shown["text"], "Monday, July 27, 2026 12:00 PM");
    let epoch = successful_tool(mcp.call_tool(
        "format_display_text",
        json!({
            "value": {"kind": "number", "value": 0.0},
            "format_code": "yyyy-mm-dd",
            "date_system": "excel_1904",
        }),
    ));
    assert_eq!(epoch["text"], "1904-01-01");
    let korean = successful_tool(mcp.call_tool(
        "format_display_text",
        json!({
            "value": {"kind": "number", "value": 46230.0},
            "format_code": "aaaa",
            "locale_profile": {"locale": "ko-KR"},
        }),
    ));
    assert_eq!(korean["text"], "월요일");
    let unsupported = failed_tool(mcp.call_tool(
        "format_display_text",
        json!({"value": {"kind": "number", "value": 5.0}, "format_code": "*-0"}),
    ));
    assert_eq!(unsupported["code"], "display_format.unsupported");

    let (status, _, _) = mcp.finish();
    assert!(status.success());
}

/// Copies the shared sheet metadata fixture beneath `root` and opens it.
fn open_sheet_metadata_fixture(mcp: &mut McpProcess, root: &Path) -> String {
    let input = root.join("sheet-metadata.xlsx");
    fs::copy(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../binding-contract/sheet-metadata.xlsx"),
        &input,
    )
    .expect("shared sheet metadata fixture must be copied beneath the approved root");
    let opened = successful_tool(mcp.call_tool("workbook_open", json!({"path": input})));
    opened["session_id"]
        .as_str()
        .expect("open must return a session ID")
        .to_owned()
}

#[test]
fn csv_files_open_and_calculated_sheets_export_over_stdio() {
    let root = TestDirectory::new("csv");
    let input = root.path.join("input.csv");
    fs::write(&input, "item,amount\r\nWidget,2.5\r\n").expect("csv fixture");
    let mut mcp = McpProcess::start(&root.path, &[]);
    mcp.initialize();
    let opened = successful_tool(mcp.call_tool(
        "workbook_open_csv",
        json!({"path": input, "sheet_name": "Import"}),
    ));
    let session_id = opened["session_id"].as_str().expect("session").to_owned();
    assert_eq!(opened["summary"]["sheets"][0]["name"], "Import");
    let uncalculated = successful_tool(mcp.call_tool(
        "workbook_export_csv",
        json!({"session_id": session_id, "sheet": "Import"}),
    ));
    assert_eq!(uncalculated["csv"], "item,amount\r\nWidget,2.5\r\n");
    successful_tool(mcp.call_tool("workbook_recalculate", json!({"session_id": session_id})));
    let exported = successful_tool(mcp.call_tool(
        "workbook_export_csv",
        json!({"session_id": session_id, "sheet": "Import", "delimiter": ";"}),
    ));
    assert_eq!(exported["csv"], "item;amount\r\nWidget;2.5\r\n");
    let too_large = failed_tool(mcp.call_tool(
        "workbook_export_csv",
        json!({"session_id": session_id, "sheet": "Import", "max_cells": 3}),
    ));
    assert_eq!(too_large["code"], "csv.write.too_many_cells");
    let too_many =
        failed_tool(mcp.call_tool("workbook_open_csv", json!({"path": input, "max_cells": 3})));
    assert_eq!(too_many["code"], "csv.read.too_many_cells");
    let (status, _, _) = mcp.finish();
    assert!(status.success());
}

#[test]
fn cell_formats_are_read_and_edited_over_stdio() {
    let root = TestDirectory::new("cell-formats");
    let mut mcp = McpProcess::start(&root.path, &[]);
    mcp.initialize();
    let session_id = open_sheet_metadata_fixture(&mut mcp, &root.path);
    let read = |mcp: &mut McpProcess| {
        successful_tool(mcp.call_tool(
            "workbook_read_formats",
            json!({"session_id": session_id, "sheet": "Data", "start": "A1", "end": "B1"}),
        ))
    };
    let page = read(&mut mcp);
    assert_eq!(page["cells"][0]["format"]["font"]["name"], "Arial");
    assert_eq!(page["cells"][0]["format"]["fill"]["pattern"], "solid");
    assert_eq!(
        page["column_widths"],
        json!([{"first": 1, "last": 2, "width": 18.5}])
    );
    assert_eq!(page["row_heights"], json!([{"row": 1, "height": 24.0}]));

    let summary =
        successful_tool(mcp.call_tool("workbook_summary", json!({"session_id": session_id})));
    let revision = summary["summary"]["semantic_revision"].clone();
    let receipt = successful_tool(mcp.call_tool(
        "workbook_apply_changes_v2",
        json!({
            "session_id": session_id,
            "expected_revision": revision,
            "changes": [
                {"kind": "set_cell_format", "sheet": "Data", "address": "B1",
                 "font": {"name": "Georgia", "bold": true}},
                {"kind": "set_row_height", "sheet": "Data", "row": 1, "height": 40.0}
            ]
        }),
    ));
    assert_eq!(receipt["result_revision"], revision);
    let edited = read(&mut mcp);
    assert_eq!(edited["cells"][1]["format"]["font"]["name"], "Georgia");
    assert_eq!(edited["cells"][1]["format"]["font"]["bold"], true);
    assert_eq!(edited["row_heights"], json!([{"row": 1, "height": 40.0}]));

    let (status, _, _) = mcp.finish();
    assert!(status.success());
}

#[test]
fn data_validations_are_a_bounded_stdio_page() {
    let root = TestDirectory::new("data-validations");
    let mut mcp = McpProcess::start(&root.path, &[]);
    mcp.initialize();
    let session_id = open_sheet_metadata_fixture(&mut mcp, &root.path);

    let page = successful_tool(mcp.call_tool(
        "workbook_data_validations",
        json!({"session_id": session_id, "sheet": "Data", "limit": 2}),
    ));
    assert_eq!(page["total"], 3);
    assert_eq!(page["next_offset"], 2);
    assert_eq!(page["entries"][0]["ranges"], json!(["A1:A5", "C1"]));
    assert_eq!(page["entries"][0]["formula1"], "\"Yes,No\"");
    assert_eq!(page["entries"][1]["operator"], "notBetween");
    assert_eq!(page["entries"][1]["in_cell_dropdown"], false);
    let rest = successful_tool(mcp.call_tool(
        "workbook_data_validations",
        json!({"session_id": session_id, "sheet": "Data", "offset": 2}),
    ));
    assert_eq!(rest["entries"][0]["formula1"], "Lists!$A$1:$A$2");
    assert_eq!(rest["next_offset"], Value::Null);

    let error = failed_tool(mcp.call_tool(
        "workbook_data_validations",
        json!({"session_id": session_id, "sheet": "Missing"}),
    ));
    assert_eq!(error["code"], "interop.sheet.not_found");

    // A rule read is a rule to write, and the receipt sets the rules back.
    let mut rule = page["entries"][0].clone();
    rule["ranges"] = json!(["F2:F10"]);
    let summary =
        successful_tool(mcp.call_tool("workbook_summary", json!({"session_id": session_id})));
    let revision = summary["summary"]["semantic_revision"].clone();
    let receipt = successful_tool(mcp.call_tool(
        "workbook_apply_changes_v2",
        json!({
            "session_id": session_id,
            "expected_revision": revision,
            "changes": [{"kind": "set_data_validation", "sheet": "Data", "rule": rule}]
        }),
    ));
    assert_eq!(receipt["result_revision"], revision);
    let edited = successful_tool(mcp.call_tool(
        "workbook_data_validations",
        json!({"session_id": session_id, "sheet": "Data"}),
    ));
    assert_eq!(edited["total"], 4);
    assert_eq!(edited["entries"][3], rule);
    let inverse = inverse_changes(&mut mcp, &session_id, &receipt);
    successful_tool(mcp.call_tool(
        "workbook_apply_changes_v2",
        json!({
            "session_id": session_id,
            "expected_revision": revision,
            "changes": inverse
        }),
    ));
    let restored = successful_tool(mcp.call_tool(
        "workbook_data_validations",
        json!({"session_id": session_id, "sheet": "Data"}),
    ));
    assert_eq!(restored["total"], 3);

    let hyperlinks = successful_tool(mcp.call_tool(
        "workbook_hyperlinks",
        json!({"session_id": session_id, "sheet": "Data"}),
    ));
    assert_eq!(hyperlinks["total"], 2);
    assert_eq!(
        hyperlinks["entries"][0]["target"],
        "https://example.com/docs?a=1&b=2"
    );
    assert_eq!(hyperlinks["entries"][1]["location"], "Lists!A1");
    let comments = successful_tool(mcp.call_tool(
        "workbook_comments",
        json!({"session_id": session_id, "sheet": "Data", "limit": 1}),
    ));
    assert_eq!(
        comments["entries"],
        json!([{"address": "A1", "author": "Ana", "text": "Ana: check & confirm"}])
    );
    assert_eq!(comments["next_offset"], 1);

    let diagnostics =
        successful_tool(mcp.call_tool("workbook_diagnostics", json!({"session_id": session_id})));
    assert_eq!(
        diagnostics,
        json!({"schema_version": 2, "total": 0, "offset": 0, "next_offset": null, "entries": []})
    );
    let past_end = failed_tool(mcp.call_tool(
        "workbook_diagnostics",
        json!({"session_id": session_id, "offset": 1}),
    ));
    assert_eq!(past_end["code"], "interop.page.offset_out_of_range");

    let (status, _, _) = mcp.finish();
    assert!(status.success());
}

#[test]
fn surface_authoring_edits_and_limit_figures_are_stdio_visible() {
    let root = TestDirectory::new("surface-authoring");
    let input = root.path.join("surface-authoring.xlsx");
    fs::copy(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../binding-contract/surface-authoring.xlsx"),
        &input,
    )
    .expect("shared surface authoring fixture must be copied beneath the approved root");
    let mut mcp = McpProcess::start(&root.path, &[]);
    mcp.initialize();
    let opened = successful_tool(mcp.call_tool("workbook_open", json!({"path": input})));
    let session_id = opened["session_id"].as_str().expect("session").to_owned();
    assert_eq!(
        opened["summary"]["sheets"][0]["frozen_pane"],
        json!({"rows": 1, "columns": 0})
    );
    assert!(opened["summary"]["sheets"][1].get("frozen_pane").is_none());

    let phonetics = successful_tool(mcp.call_tool(
        "workbook_phonetics",
        json!({"session_id": session_id, "sheet": "Data"}),
    ));
    assert_eq!(phonetics["total"], 1);
    assert_eq!(phonetics["entries"][0]["address"], "D2");
    assert_eq!(phonetics["entries"][0]["runs"][0]["text"], "トウキョウ");

    let revision = opened["summary"]["semantic_revision"].clone();
    let receipt = successful_tool(mcp.call_tool(
        "workbook_apply_changes_v2",
        json!({
            "session_id": session_id,
            "expected_revision": revision,
            "changes": [
                {"kind": "set_table_range", "table_id": 1, "range": "A1:C3"},
                {"kind": "set_sheet_auto_filter", "sheet": "Filter", "range": "A1:C3"},
                {"kind": "set_frozen_pane", "sheet": "Filter", "rows": 1, "columns": 1},
                {"kind": "clear_phonetics", "sheet": "Data", "address": "D2"}
            ]
        }),
    ));
    assert_eq!(receipt["changed_table_ids"], json!([1]));
    let summary =
        successful_tool(mcp.call_tool("workbook_summary", json!({"session_id": session_id})));
    let authored = successful_tool(mcp.call_tool(
        "workbook_apply_changes_v2",
        json!({
            "session_id": session_id,
            "expected_revision": summary["summary"]["semantic_revision"],
            "changes": [
                {"kind": "merge_cells", "sheet": "Data", "range": "F1:G2"},
                {"kind": "set_columns_hidden", "sheet": "Data", "first": 8, "last": 8, "hidden": true},
                {"kind": "set_rows_hidden", "sheet": "Data", "first": 20, "last": 21, "hidden": true},
                {"kind": "set_row_outline", "sheet": "Data", "first": 30, "last": 32, "level": 1,
                 "collapsed": false},
                {"kind": "set_column_outline", "sheet": "Data", "first": 10, "last": 11, "level": 2,
                 "collapsed": false},
                {"kind": "set_comment", "sheet": "Data", "address": "F4", "text": "Check"},
                {"kind": "set_tab_color", "sheet": "Data", "color": {"kind": "theme", "index": 4}}
            ]
        }),
    ));
    assert_eq!(authored["inverse"]["unrestored_count"], 0);
    let summary =
        successful_tool(mcp.call_tool("workbook_summary", json!({"session_id": session_id})));
    let sheets = &summary["summary"]["sheets"];
    let span = |first: u32, last: u32, level: u8| json!([{"first": first, "last": last, "level": level, "collapsed": false}]);
    for (section, count, list, items) in [
        (
            "merged_ranges",
            "merged_range_count",
            "ranges",
            json!(["F1:G2"]),
        ),
        (
            "hidden_rows",
            "hidden_row_range_count",
            "ranges",
            json!(["20:21"]),
        ),
        (
            "hidden_columns",
            "hidden_column_range_count",
            "ranges",
            json!(["H:H"]),
        ),
        (
            "row_outlines",
            "row_outline_count",
            "outlines",
            span(30, 32, 1),
        ),
        (
            "column_outlines",
            "column_outline_count",
            "outlines",
            span(10, 11, 2),
        ),
    ] {
        assert_eq!(sheets[0][count], 1, "{section}");
        assert!(sheets[1].get(count).is_none_or(|count| count == 0));
        let page = successful_tool(mcp.call_tool(
            "workbook_sheet_details",
            json!({"session_id": session_id, "sheet": "data", "section": section}),
        ));
        assert_eq!(page["sheet"], "Data");
        assert_eq!(
            (&page["total"], &page["next_offset"]),
            (&json!(1), &Value::Null)
        );
        assert_eq!(page[list], items, "{section}");
    }
    assert_eq!(sheets[0]["tab_color"]["index"], 4);
    let columns = successful_tool(mcp.call_tool(
        "workbook_sheet_details",
        json!({"session_id": session_id, "sheet": "Data", "section": "table_columns",
               "offset": 2, "limit": 1}),
    ));
    assert_eq!(columns["table_columns"][0]["name"], "Region");
    assert_eq!(columns["total"], sheets[0]["tables"][0]["column_count"]);
    assert_eq!(sheets[1]["auto_filter"], "A1:C3");
    assert_eq!(sheets[1]["frozen_pane"], json!({"rows": 1, "columns": 1}));
    let phonetics = successful_tool(mcp.call_tool(
        "workbook_phonetics",
        json!({"session_id": session_id, "sheet": "Data"}),
    ));
    assert_eq!(phonetics["entries"], json!([]));

    let error = failed_tool(mcp.call_tool(
        "workbook_calculate_targets",
        json!({
            "session_id": session_id,
            "targets": [{"sheet": "Data", "start": "A1", "end": "B3"}],
            "limits": {"max_result_cells": 2}
        }),
    ));
    assert_eq!(error["code"], "calculation.target.target_limit_exceeded");
    assert_eq!(
        error["details"]["limit"],
        json!({"requested_cell_count": 6})
    );
    let error = failed_tool(mcp.call_tool(
        "workbook_phonetics",
        json!({"session_id": session_id, "sheet": "Missing"}),
    ));
    assert!(error["details"].get("limit").is_none());

    let (status, _, _) = mcp.finish();
    assert!(status.success());
}

#[test]
fn range_reads_take_compact_and_byte_limited_forms_over_stdio() {
    let root = TestDirectory::new("range-forms");
    let mut mcp = McpProcess::start(&root.path, &[]);
    mcp.initialize();
    let session_id = successful_tool(mcp.call_tool("workbook_create", json!({})))["session_id"]
        .as_str()
        .expect("session")
        .to_owned();
    successful_tool(mcp.call_tool(
        "workbook_apply_changes",
        json!({
            "session_id": session_id,
            "expected_revision": 0,
            "changes": [
                {"kind": "set_value", "sheet": "Sheet1", "address": "A1",
                 "value": {"kind": "number", "value": 1.0}},
                {"kind": "set_formula", "sheet": "Sheet1", "address": "C2", "formula": "=A1*3"}
            ]
        }),
    ));
    successful_tool(mcp.call_tool("workbook_recalculate", json!({"session_id": session_id})));
    let read = |mcp: &mut McpProcess, options: Value| {
        let mut arguments =
            json!({"session_id": session_id, "sheet": "Sheet1", "start": "A1", "end": "C2"});
        for (key, value) in options.as_object().expect("options") {
            arguments[key] = value.clone();
        }
        mcp.call_tool("workbook_read_range", arguments)
    };
    let plain = successful_tool(read(&mut mcp, json!({})));
    assert_eq!(plain["cells"].as_array().map(Vec::len), Some(6));
    assert!(plain.get("values").is_none() && plain.get("rows").is_none());

    let sparse = successful_tool(read(
        &mut mcp,
        json!({"omit_empty": true, "values_only": true}),
    ));
    assert_eq!(
        sparse["values"],
        json!([
            {"address": "A1", "value": {"kind": "number", "value": 1.0}},
            {"address": "C2", "value": {"kind": "number", "value": 3.0}}
        ])
    );
    let compact = successful_tool(read(&mut mcp, json!({"compact": true, "omit_empty": true})));
    assert_eq!(
        compact["rows"],
        json!([
            [{"kind": "number", "value": 1.0}],
            [{"kind": "blank"}, {"kind": "blank"}, {"kind": "number", "value": 3.0}]
        ])
    );
    let prefix = successful_tool(read(&mut mcp, json!({"max_bytes": 700})));
    let returned = prefix["cells"].as_array().map(Vec::len).expect("cells");
    assert!((1..6).contains(&returned));
    assert_eq!(prefix["next_offset"], returned);
    let error = failed_tool(read(&mut mcp, json!({"max_bytes": 50})));
    assert_eq!(error["code"], "interop.page.byte_limit_exceeded");

    let (status, _, _) = mcp.finish();
    assert!(status.success());
}

#[test]
fn precedents_and_dependents_are_bounded_stdio_pages() {
    let root = TestDirectory::new("dependencies");
    let mut mcp = McpProcess::start(&root.path, &[]);
    mcp.initialize();
    let session_id = successful_tool(mcp.call_tool("workbook_create", json!({})))["session_id"]
        .as_str()
        .expect("session")
        .to_owned();
    successful_tool(mcp.call_tool(
        "workbook_apply_changes",
        json!({
            "session_id": session_id,
            "expected_revision": 0,
            "changes": [
                {"kind": "set_formula", "sheet": "Sheet1", "address": "B1", "formula": "=SUM(A1:A3)"},
                {"kind": "set_formula", "sheet": "Sheet1", "address": "C1", "formula": "=B1+A2"}
            ]
        }),
    ));
    let arguments =
        |address: &str| json!({"session_id": session_id, "sheet": "Sheet1", "address": address});
    let error = failed_tool(mcp.call_tool("workbook_precedents", arguments("C1")));
    assert_eq!(error["code"], "interop.calculation.required");
    successful_tool(mcp.call_tool("workbook_recalculate", json!({"session_id": session_id})));
    let precedents = successful_tool(mcp.call_tool("workbook_precedents", arguments("C1")));
    assert_eq!(
        precedents["entries"],
        json!([
            {"sheet_id": 1, "sheet_name": "Sheet1", "range": "B1", "kind": "value"},
            {"sheet_id": 1, "sheet_name": "Sheet1", "range": "A2", "kind": "value"}
        ])
    );
    let dependents = successful_tool(mcp.call_tool("workbook_dependents", arguments("A2")));
    assert_eq!(dependents["total"], 2);
    assert_eq!(dependents["entries"][0]["cell"]["address"], "B1");
    assert_eq!(dependents["entries"][1]["cell"]["address"], "C1");
    assert_eq!(dependents["unlisted_dynamic_formulas"], 0);
    let (status, _, _) = mcp.finish();
    assert!(status.success());
}

#[test]
fn the_function_catalog_is_a_paged_sessionless_tool() {
    let root = TestDirectory::new("function-catalog");
    let mut mcp = McpProcess::start(&root.path, &[]);
    mcp.initialize();
    let catalog = function_catalog();
    let first = successful_tool(mcp.call_tool("function_catalog", json!({"limit": 2})));
    assert_eq!(first["total"], catalog.entries.len());
    assert_eq!(first["next_offset"], 2);
    assert_eq!(
        first["entries"],
        serde_json::to_value(&catalog.entries[..2]).expect("serialize")
    );
    let mut offset = 0;
    let mut names = Vec::new();
    loop {
        let page = successful_tool(
            mcp.call_tool("function_catalog", json!({"offset": offset, "limit": 200})),
        );
        names.extend(
            page["entries"]
                .as_array()
                .expect("entries")
                .iter()
                .map(|entry| entry["name"].as_str().expect("name").to_owned()),
        );
        match page["next_offset"].as_u64() {
            Some(next) => offset = next,
            None => break,
        }
    }
    let expected = catalog
        .entries
        .iter()
        .map(|entry| entry.name.clone())
        .collect::<Vec<_>>();
    assert_eq!(names, expected);
    let sum = catalog
        .entries
        .iter()
        .position(|entry| entry.name == "SUM")
        .expect("SUM is calculated");
    let page =
        successful_tool(mcp.call_tool("function_catalog", json!({"offset": sum, "limit": 1})));
    assert_eq!(page["entries"][0]["official"], true);
    assert_eq!(page["entries"][0]["returns_array"], false);
    let error = failed_tool(mcp.call_tool(
        "function_catalog",
        json!({"offset": catalog.entries.len() + 1}),
    ));
    assert_eq!(error["code"], "interop.page.offset_out_of_range");
    let (status, _, _) = mcp.finish();
    assert!(status.success());
}

/// Reads the changes that undo `edit`, which fit one page.
fn inverse_changes(mcp: &mut McpProcess, session_id: &str, edit: &Value) -> Value {
    let page = successful_tool(mcp.call_tool(
        "workbook_edit_details",
        json!({"session_id": session_id, "edit_id": edit["edit_id"],
               "section": "inverse_changes"}),
    ));
    assert_eq!(page["next_offset"], Value::Null);
    page["changes"].clone()
}

fn successful_tool(result: Value) -> Value {
    assert_eq!(
        result["isError"], false,
        "tool unexpectedly failed: {result}"
    );
    result["structuredContent"].clone()
}

fn rejected_arguments(result: Value, expected: &str) {
    assert_eq!(
        result["isError"], true,
        "arguments were unexpectedly accepted: {result}"
    );
    assert!(
        result["content"][0]["text"]
            .as_str()
            .is_some_and(|text| text.contains(expected)),
        "{result}"
    );
}

fn failed_tool(result: Value) -> Value {
    assert_eq!(
        result["isError"], true,
        "tool unexpectedly succeeded: {result}"
    );
    result["structuredContent"].clone()
}

#[test]
fn locale_profile_is_a_stdio_calculation_argument() {
    let root = TestDirectory::new("locale-profile");
    let mut mcp = McpProcess::start(&root.path, &[]);
    mcp.initialize();
    let session_id = successful_tool(mcp.call_tool("workbook_create", json!({})))["session_id"]
        .as_str()
        .expect("create must return a session ID")
        .to_owned();
    successful_tool(mcp.call_tool(
        "workbook_apply_changes",
        json!({
            "session_id": session_id,
            "expected_revision": 0,
            "changes": [
                {
                    "kind": "set_formula",
                    "sheet": "Sheet1",
                    "address": "A1",
                    "formula": "=DOLLAR(1234.567,2)",
                    "dynamic_range": null
                },
                {
                    "kind": "set_formula",
                    "sheet": "Sheet1",
                    "address": "A2",
                    "formula": "=LENB(\"가나\")",
                    "dynamic_range": null
                }
            ]
        }),
    ));
    let read = |mcp: &mut McpProcess| {
        successful_tool(mcp.call_tool(
            "workbook_read_range",
            json!({"session_id": session_id, "sheet": "Sheet1", "start": "A1", "end": "A2"}),
        ))["cells"]
            .as_array()
            .expect("range cells")
            .iter()
            .map(|cell| cell["calculated"]["value"]["value"].clone())
            .collect::<Vec<_>>()
    };

    successful_tool(mcp.call_tool(
        "workbook_recalculate",
        json!({"session_id": session_id, "mode": "full"}),
    ));
    assert_eq!(read(&mut mcp), [json!("$1,234.57"), json!(2.0)]);
    successful_tool(mcp.call_tool(
        "workbook_recalculate",
        json!({
            "session_id": session_id,
            "mode": "full",
            "locale_profile": {"locale": "ko-KR"}
        }),
    ));
    assert_eq!(read(&mut mcp), [json!("₩1,234.57"), json!(4.0)]);
    let targeted = successful_tool(mcp.call_tool(
        "workbook_calculate_targets",
        json!({
            "session_id": session_id,
            "targets": [{"sheet": "Sheet1", "start": "A1", "end": "A1"}],
            "options": {"locale_profile": {"locale": "ko-KR"}}
        }),
    ));
    assert_eq!(
        targeted["cells"][0]["result"]["value"]["value"],
        "₩1,234.57"
    );

    let preview = successful_tool(mcp.call_tool(
        "workbook_preview_changes",
        json!({
            "session_id": session_id,
            "expected_revision": 1,
            "changes": [{
                "kind": "set_value",
                "sheet": "Sheet1",
                "address": "B1",
                "value": {"kind": "number", "value": 1.0}
            }],
            "locale_profile": {"locale": "ko-KR", "display_language": "en-US"}
        }),
    ));
    assert_eq!(
        preview["report"]["calculation_options"]["locale_profile"],
        json!({"locale": "ko-KR", "display_language": "en-US"})
    );
    let invalid = mcp.call_tool(
        "workbook_recalculate",
        json!({"session_id": session_id, "locale_profile": {"locale": "ja-JP"}}),
    );
    assert_eq!(
        invalid["isError"], true,
        "an unknown locale must be rejected: {invalid}"
    );

    let (status, _, _) = mcp.finish();
    assert!(status.success());
}

#[test]
fn save_write_limits_are_capped_by_the_server_multiplier() {
    const DEFAULT_MAX_OUTPUT_ARCHIVE_BYTES: u64 = 512 * 1024 * 1024;
    let root = TestDirectory::new("write-limits");
    for (multiplier, raised_is_accepted) in [(None, false), (Some("2"), true)] {
        let extra = multiplier.map_or_else(Vec::new, |multiplier| {
            vec!["--write-limit-multiplier", multiplier]
        });
        let mut mcp = McpProcess::start(&root.path, &extra);
        mcp.initialize();
        let session_id = successful_tool(mcp.call_tool("workbook_create", json!({})))["session_id"]
            .as_str()
            .expect("create must return a session ID")
            .to_owned();
        successful_tool(mcp.call_tool(
            "workbook_recalculate",
            json!({"session_id": session_id, "mode": "full"}),
        ));
        let output = root.path.join(format!("limited-{raised_is_accepted}.xlsx"));
        let lowered = failed_tool(mcp.call_tool(
            "workbook_save_as",
            json!({"session_id": session_id, "path": output, "write_limits": {"max_entries": 1}}),
        ));
        assert_eq!(lowered["code"], "xlsx.write.resource_limit_exceeded");
        let raised = mcp.call_tool(
            "workbook_save_as",
            json!({
                "session_id": session_id,
                "path": output,
                "write_limits": {"max_output_archive_bytes": 2 * DEFAULT_MAX_OUTPUT_ARCHIVE_BYTES}
            }),
        );
        if raised_is_accepted {
            successful_tool(raised);
        } else {
            let raised = failed_tool(raised);
            assert_eq!(raised["code"], "mcp.output.write_limit_above_maximum");
            assert_eq!(
                raised["details"]["detail"],
                format!(
                    "max_output_archive_bytes: {} > {DEFAULT_MAX_OUTPUT_ARCHIVE_BYTES}",
                    2 * DEFAULT_MAX_OUTPUT_ARCHIVE_BYTES
                )
            );
            assert!(!output.exists());
        }
        let (status, _, _) = mcp.finish();
        assert!(status.success());
    }
}

#[test]
fn defined_names_are_listed_and_inspected_over_stdio() {
    let root = TestDirectory::new("defined-names");
    let mut mcp = McpProcess::start(&root.path, &[]);
    mcp.initialize();
    let session_id = successful_tool(mcp.call_tool("workbook_create", json!({})))["session_id"]
        .as_str()
        .expect("create must return a session ID")
        .to_owned();
    successful_tool(mcp.call_tool(
        "workbook_apply_changes",
        json!({
            "session_id": session_id,
            "expected_revision": 0,
            "changes": [
                {"kind": "set_defined_name", "name": "Rate", "scope_sheet": null,
                 "formula": "=Sheet1!$B$1", "hidden": false},
                {"kind": "set_defined_name", "name": "Local", "scope_sheet": "Sheet1",
                 "formula": "=Sheet1!$C$1:$C$3", "hidden": true}
            ]
        }),
    ));
    let listed =
        successful_tool(mcp.call_tool("workbook_defined_names", json!({"session_id": session_id})));
    let direct = {
        let mut direct = WorkbookSession::create();
        direct
            .apply_changes(
                0,
                serde_json::from_value(json!({"changes": [
                    {"kind": "set_defined_name", "name": "Rate", "scope_sheet": null,
                     "formula": "=Sheet1!$B$1", "hidden": false},
                    {"kind": "set_defined_name", "name": "Local", "scope_sheet": "Sheet1",
                     "formula": "=Sheet1!$C$1:$C$3", "hidden": true}
                ]}))
                .expect("batch"),
            )
            .expect("direct names must install");
        direct
            .defined_names(cellrune_interop::WorkbookPageRequestDto::default())
            .expect("direct names must list")
    };
    assert_eq!(
        listed,
        serde_json::to_value(direct).expect("page serializes")
    );
    assert_eq!(listed["total"], 2);
    let inspected = successful_tool(mcp.call_tool(
        "workbook_inspect_defined_name",
        json!({"session_id": session_id, "name": "local", "current_sheet": "Sheet1"}),
    ));
    assert_eq!(
        inspected["result"],
        json!({"kind": "rectangular", "sheet_id": 1, "sheet_name": "Sheet1", "range": "C1:C3"})
    );
    let missing = successful_tool(mcp.call_tool(
        "workbook_inspect_defined_name",
        json!({"session_id": session_id, "name": "Local"}),
    ));
    assert_eq!(missing["result"]["kind"], "not_found");
    let (status, _, _) = mcp.finish();
    assert!(status.success());
}

#[test]
fn formulas_are_checked_over_stdio_without_writing() {
    let root = TestDirectory::new("check-formula");
    let mut mcp = McpProcess::start(&root.path, &[]);
    mcp.initialize();
    let session_id = successful_tool(mcp.call_tool("workbook_create", json!({})))["session_id"]
        .as_str()
        .expect("create must return a session ID")
        .to_owned();
    let request = cellrune_interop::FormulaCheckRequestDto {
        sheet: "Sheet1".to_owned(),
        formula: "=SUM(A1:B2)+[Book.xlsx]Data!A1".to_owned(),
    };
    let checked = successful_tool(mcp.call_tool(
        "workbook_check_formula",
        json!({"session_id": session_id, "sheet": request.sheet, "formula": request.formula}),
    ));
    let direct = WorkbookSession::create()
        .check_formula(&request)
        .expect("direct check");
    assert_eq!(
        checked,
        serde_json::to_value(direct).expect("check serializes")
    );
    assert_eq!(checked["references"][1]["kind"], "external");
    let failed = successful_tool(mcp.call_tool(
        "workbook_check_formula",
        json!({"session_id": session_id, "sheet": "Sheet1", "formula": "=SUM("}),
    ));
    assert_eq!(
        failed["parse_error"]["code"],
        "formula.parse.unexpected_end"
    );
    let summary =
        successful_tool(mcp.call_tool("workbook_summary", json!({"session_id": session_id})));
    assert_eq!(summary["summary"]["semantic_revision"], 0);
    let (status, _, _) = mcp.finish();
    assert!(status.success());
}

#[test]
fn formulas_are_evaluated_over_stdio_without_writing() {
    let root = TestDirectory::new("evaluate-formula");
    let mut mcp = McpProcess::start(&root.path, &[]);
    mcp.initialize();
    let session_id = successful_tool(mcp.call_tool("workbook_create", json!({})))["session_id"]
        .as_str()
        .expect("create must return a session ID")
        .to_owned();
    successful_tool(mcp.call_tool(
        "workbook_apply_changes",
        json!({
            "session_id": session_id,
            "expected_revision": 0,
            "changes": [{"kind": "set_value", "sheet": "Sheet1", "address": "A1",
                         "value": {"kind": "number", "value": 4.0}}]
        }),
    ));
    let evaluated = successful_tool(mcp.call_tool(
        "workbook_evaluate_formula",
        json!({"session_id": session_id, "sheet": "Sheet1", "address": "B1",
               "formula": "=SEQUENCE(2)*A1"}),
    ));
    assert_eq!(evaluated["semantic_revision"], 1);
    assert_eq!(
        evaluated["result"],
        json!({"kind": "value", "value": {"kind": "number", "value": 4.0}})
    );
    assert_eq!(
        evaluated["spill"],
        json!({"range": "B1:B2", "rows": [[{"kind": "number", "value": 4.0}],
                                           [{"kind": "number", "value": 8.0}]]})
    );
    let deltas = successful_tool(mcp.call_tool(
        "workbook_changes_since",
        json!({"session_id": session_id, "cursor": 0}),
    ));
    assert_eq!(deltas["delta"], Value::Null);
    let invalid = failed_tool(mcp.call_tool(
        "workbook_evaluate_formula",
        json!({"session_id": session_id, "sheet": "Sheet1", "address": "B1", "formula": "A1"}),
    ));
    assert_eq!(
        invalid["code"],
        "validation.user_formula_missing_leading_equals"
    );
    let displayed = successful_tool(mcp.call_tool(
        "workbook_read_range",
        json!({"session_id": session_id, "sheet": "Sheet1", "start": "A1", "end": "A1",
               "values_only": true, "display_text": true}),
    ));
    assert_eq!(displayed["values"][0]["display_text"], "4");
    successful_tool(mcp.call_tool(
        "workbook_apply_changes",
        json!({
            "session_id": session_id,
            "expected_revision": 1,
            "changes": [{"kind": "set_formula", "sheet": "Sheet1", "address": "C1",
                         "formula": "=A1*2", "dynamic_range": null}]
        }),
    ));
    successful_tool(mcp.call_tool(
        "workbook_recalculate",
        json!({"session_id": session_id, "mode": "full"}),
    ));
    let affected = successful_tool(mcp.call_tool(
        "workbook_affected_formulas",
        json!({"session_id": session_id, "sheet": "Sheet1", "address": "A1"}),
    ));
    assert_eq!(affected["total"], 1);
    assert_eq!(affected["entries"][0]["cell"]["address"], "C1");
    let (status, _, _) = mcp.finish();
    assert!(status.success());
}

#[test]
fn a_timeout_cancels_a_calculation_over_stdio() {
    let root = TestDirectory::new("timeout");
    let mut mcp = McpProcess::start(&root.path, &[]);
    mcp.initialize();
    let session_id = successful_tool(mcp.call_tool("workbook_create", json!({})))["session_id"]
        .as_str()
        .expect("create must return a session ID")
        .to_owned();
    successful_tool(mcp.call_tool(
        "workbook_apply_changes",
        json!({
            "session_id": session_id,
            "expected_revision": 0,
            "changes": [{"kind": "set_formula", "sheet": "Sheet1", "address": "A1",
                         "formula": "=SUM(IFERROR(MATCH(SEQUENCE(30000),SEQUENCE(30000),0),0))",
                         "dynamic_range": null}]
        }),
    ));
    let started = std::time::Instant::now();
    let cancelled = failed_tool(mcp.call_tool(
        "workbook_recalculate",
        json!({"session_id": session_id, "mode": "full", "timeout_ms": 50}),
    ));
    assert_eq!(cancelled["code"], "session.cancelled");
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
    let evaluated = failed_tool(mcp.call_tool(
        "workbook_evaluate_formula",
        json!({"session_id": session_id, "sheet": "Sheet1", "address": "B1",
               "formula": "=A1", "timeout_ms": 50}),
    ));
    assert_eq!(evaluated["code"], "calculation.target.cancelled");
    let (status, _, _) = mcp.finish();
    assert!(status.success());
}
