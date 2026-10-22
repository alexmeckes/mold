use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Stdio},
};
#[test]
fn default_gpu_jsonl_routes_edited_rims_and_reports_schema_and_capability() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../docs/examples/edited-opening-rim.jsonl"
    ))
    .unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_mesh-cli"))
        .arg("run")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    for request in [
        json!({"command":"capabilities"}),
        json!({"command":"schema"}),
        fixture,
        json!({"command":"inspect"}),
    ] {
        writeln!(input, "{request}").unwrap();
    }
    drop(input);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let lines: Vec<Value> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
    assert_eq!(lines.len(), 4);
    for line in &lines {
        assert_eq!(line["ok"], true, "{line}");
    }
    assert!(
        lines[0]["result"]["operations"]
            .as_array()
            .unwrap()
            .contains(&json!("edited_opening_rim"))
    );
    assert!(
        lines[0]["result"]["document_capabilities"]
            .as_array()
            .unwrap()
            .contains(&json!("edited_opening_rims_v1"))
    );
    assert!(lines[1].to_string().contains("edited_opening_rim"));
    assert!(lines[3].to_string().contains("top_rim.rim_faces"));
}
