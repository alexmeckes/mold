//! Discovery, strict inputs and executable guides for topology editing primitives.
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
        Self::new(true)
    }
    fn new(reference: bool) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_mesh-cli"))
            .args(if reference {
                vec!["run", "--reference"]
            } else {
                vec!["run"]
            })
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
fn five_topology_operations_discover_strict_schemas_and_execute_contract_examples() {
    let mut client = Client::reference();
    let cap = client.ok(json!({"command":"capabilities"}));
    let bundle = client.ok(json!({"command":"schema"}));
    for name in [
        "triangulate_faces",
        "triangles_to_quads",
        "vertex_slide",
        "rip_edges",
        "rip_vertices",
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
        for field in ["edges", "vertices", "faces", "rails"] {
            selection.as_object_mut().unwrap().remove(field);
        }
        selection["kind"] = json!(name);
        if name == "vertex_slide" {
            selection["direction"] = json!([1, 0, 0]);
            selection["min_dot"] = json!(0.999);
        }
        if name.starts_with("rip_") {
            selection["side_faces"] = json!("$side");
        }
        serde_json::from_value::<mesh_document::SelectionOperation>(selection.clone()).unwrap();
        let mut edit = selection.clone();
        if name.starts_with("rip_") {
            edit["side_faces"] = json!({"source":{"kind":"query","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.999}},"entity_kind":"face","min_count":1,"max_count":256});
        }
        serde_json::from_value::<mesh_document::program::Edit>(edit.clone()).unwrap();
        let mut bad = direct.clone();
        bad["parameters"]["unexpected_field"] = json!(true);
        assert!(serde_json::from_value::<mesh_model::Operation>(bad).is_err());
        selection["unexpected_field"] = json!(true);
        assert!(serde_json::from_value::<mesh_document::SelectionOperation>(selection).is_err());
        edit["unexpected_field"] = json!(true);
        assert!(serde_json::from_value::<mesh_document::program::Edit>(edit).is_err());
        let mut example_client = Client::reference();
        let shape = json!({"kind":"plane","size":[2,2]});
        example_client.ok(json!({"command":"apply","request_id":"base","expected_revision":0,"commands":[{"command":"operation","operation":{"kind":"primitive","parameters":shape}}]}));
        let setup = match name {
            "triangles_to_quads" => {
                Some(json!({"kind":"triangulate_faces","parameters":{"faces":[5]}}))
            }
            "rip_edges" | "rip_vertices" => {
                Some(json!({"kind":"subdivide_faces","parameters":{"faces":[5],"segments":2}}))
            }
            _ => None,
        };
        let revision = if let Some(operation) = setup {
            example_client.ok(json!({"command":"apply","request_id":"setup","expected_revision":1,"commands":[{"command":"operation","operation":operation}]}));
            2
        } else {
            1
        };
        example_client.ok(json!({"command":"apply","request_id":"example","expected_revision":revision,"commands":[{"command":"operation","operation":direct,"output_prefix":"edited"}]}));
    }
}
fn documented_sessions(reference: bool) {
    for (name, session) in [
        (
            "face-conversion",
            include_str!("../../../docs/examples/face-conversion.jsonl"),
        ),
        (
            "vertex-slide",
            include_str!("../../../docs/examples/vertex-slide.jsonl"),
        ),
        ("rip", include_str!("../../../docs/examples/rip.jsonl")),
    ] {
        let mut client = Client::new(reference);
        let capabilities = client.ok(json!({"command":"capabilities"}));
        eprintln!(
            "{name}: backend={} adapter={}",
            capabilities["backend"], capabilities["adapter"]
        );
        if !reference {
            assert_ne!(capabilities["backend"], "explicit-reference");
            assert!(capabilities["adapter"].is_object());
        }
        for (i, line) in session.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let request =
                serde_json::from_str(line).unwrap_or_else(|e| panic!("{name}:{} {e}", i + 1));
            client.ok(request);
        }
    }
}
#[test]
fn documented_topology_editing_sessions_pass_on_explicit_reference() {
    documented_sessions(true);
}
#[test]
fn documented_topology_editing_sessions_pass_on_actual_gpu() {
    documented_sessions(false);
}
