//! Discovery and documented sessions for selective local polygon modeling.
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
fn seven_local_operations_discover_direct_selection_program_schemas_and_execute_contract_examples()
{
    let mut client = Client::reference();
    let cap = client.ok(json!({"command":"capabilities"}));
    let bundle = client.ok(json!({"command":"schema"}));
    for name in [
        "subdivide_faces",
        "inset_faces_individual",
        "extrude_faces_individual",
        "dissolve_vertices",
        "dissolve_edges_region",
        "dissolve_faces",
        "knife_path",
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
        let shape = if ["inset_faces_individual", "extrude_faces_individual"].contains(&name) {
            json!({"kind":"box","size":[2,2,2]})
        } else {
            json!({"kind":"plane","size":[2,2]})
        };
        example_client.ok(json!({"command":"apply","request_id":"base","expected_revision":0,"commands":[{"command":"operation","operation":{"kind":"primitive","parameters":shape}}]}));
        let setup = match name {
            "dissolve_vertices" => {
                Some(json!({"kind":"split_edges","parameters":{"edges":[6],"fractions":[0.5]}}))
            }
            "dissolve_edges_region" | "dissolve_faces" => {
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
            "face-subdivision",
            include_str!("../../../docs/examples/face-subdivision.jsonl"),
        ),
        (
            "individual-faces",
            include_str!("../../../docs/examples/individual-faces.jsonl"),
        ),
        (
            "dissolve",
            include_str!("../../../docs/examples/dissolve.jsonl"),
        ),
        (
            "knife-path",
            include_str!("../../../docs/examples/knife-path.jsonl"),
        ),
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
fn documented_local_modeling_sessions_pass_on_explicit_reference() {
    documented_sessions(true);
}
#[test]
fn documented_local_modeling_sessions_pass_on_actual_gpu() {
    documented_sessions(false);
}
