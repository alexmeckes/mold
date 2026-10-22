//! Public discovery and executable examples for the five polygon edit primitives.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};
struct Client {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}
impl Client {
    fn reference() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_mesh-cli"))
            .args(["run", "--reference"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        Self {
            input: child.stdin.take().unwrap(),
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
        }
    }
    fn ok(&mut self, v: Value) -> Value {
        writeln!(self.input, "{v}").unwrap();
        self.input.flush().unwrap();
        let mut line = String::new();
        assert!(self.output.read_line(&mut line).unwrap() > 0);
        let response: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(response["ok"], true, "request {v}: {response}");
        response["result"].clone()
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
fn refs_resolve(value: &Value, root: &Value) {
    match value {
        Value::Object(m) => {
            if let Some(r) = m.get("$ref") {
                let r = r.as_str().unwrap();
                assert!(
                    root.pointer(r.strip_prefix('#').unwrap()).is_some(),
                    "unresolved {r}"
                );
            }
            for v in m.values() {
                refs_resolve(v, root);
            }
        }
        Value::Array(a) => {
            for v in a {
                refs_resolve(v, root);
            }
        }
        _ => {}
    }
}
fn contains_variant(value: &Value, name: &str) -> bool {
    if value["properties"]["kind"]["const"] == name {
        return true;
    }
    match value {
        Value::Object(m) => m.values().any(|v| contains_variant(v, name)),
        Value::Array(a) => a.iter().any(|v| contains_variant(v, name)),
        _ => false,
    }
}
#[test]
fn five_operations_are_discoverable_in_direct_selection_and_program_schemas_with_valid_examples() {
    let mut client = Client::reference();
    let cap = client.ok(json!({"command":"capabilities"}));
    assert!(
        cap["queries"]
            .as_array()
            .unwrap()
            .contains(&json!("vertex_bounds"))
    );
    let bundle = client.ok(json!({"command":"schema"}));
    for name in [
        "split_edges",
        "merge_vertices",
        "bevel_vertices",
        "extrude_edges",
        "extrude_region_transform",
    ] {
        assert!(cap["operations"].as_array().unwrap().contains(&json!(name)));
        let focused = client.ok(json!({"command":"describe_operation","operation":name}));
        assert_eq!(focused["contract"], bundle["contracts"][name]);
        assert!(focused["contract"]["limits"].is_object());
        assert!(focused["contract"]["attribute_policy"].is_string());
        for schema in ["operation", "selection_operation"] {
            let s = &focused["schemas"][schema];
            assert_eq!(s["properties"]["kind"]["const"], name);
            refs_resolve(s, s);
        }
        assert!(contains_variant(&bundle["schemas"]["program"], name));
        let direct = focused["contract"]["example"].clone();
        serde_json::from_value::<mesh_model::Operation>(direct.clone()).unwrap();
        let mut selection = direct["parameters"].clone();
        selection.as_object_mut().unwrap().remove("edges");
        selection.as_object_mut().unwrap().remove("vertices");
        selection.as_object_mut().unwrap().remove("faces");
        selection["kind"] = json!(name);
        if name == "merge_vertices" {
            selection["target"] = json!({"kind":"position","position":[1,-1,0]});
        }
        serde_json::from_value::<mesh_document::SelectionOperation>(selection.clone()).unwrap();
        serde_json::from_value::<mesh_document::program::Edit>(selection.clone()).unwrap();
        let mut bad = direct.clone();
        bad["parameters"]["unexpected_field"] = json!(true);
        assert!(serde_json::from_value::<mesh_model::Operation>(bad).is_err());
        selection["unexpected_field"] = json!(true);
        assert!(
            serde_json::from_value::<mesh_document::SelectionOperation>(selection.clone()).is_err()
        );
        assert!(serde_json::from_value::<mesh_document::program::Edit>(selection).is_err());
        let mut example_client = Client::reference();
        let shape = if ["bevel_vertices", "extrude_region_transform"].contains(&name) {
            json!({"kind":"box","size":[2,2,2]})
        } else {
            json!({"kind":"plane","size":[2,2]})
        };
        example_client.ok(json!({"command":"apply","request_id":"base","expected_revision":0,"commands":[{"command":"operation","operation":{"kind":"primitive","parameters":shape}}]}));
        example_client.ok(json!({"command":"apply","request_id":"example","expected_revision":1,"commands":[{"command":"operation","operation":direct,"output_prefix":"edited"}]}));
    }
}
#[test]
fn documented_semantic_program_sessions_execute_every_response_successfully() {
    for (name, session) in [
        (
            "edge-split-merge",
            include_str!("../../../docs/examples/edge-split-merge.jsonl"),
        ),
        (
            "vertex-bevel",
            include_str!("../../../docs/examples/vertex-bevel.jsonl"),
        ),
        (
            "extrude-edges",
            include_str!("../../../docs/examples/extrude-edges.jsonl"),
        ),
        (
            "extrude-region-transform",
            include_str!("../../../docs/examples/extrude-region-transform.jsonl"),
        ),
    ] {
        let mut client = Client::reference();
        for (i, line) in session.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let value: Value =
                serde_json::from_str(line).unwrap_or_else(|e| panic!("{name}:{} {e}", i + 1));
            client.ok(value);
        }
    }
}
