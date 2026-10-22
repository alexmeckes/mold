//! Public edge_frame discovery, rejection recovery and actual-device recipe parity.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

const OPERATIONS: [&str; 4] = [
    "offset_edge_loop",
    "wireframe",
    "rounded_bevel_vertices",
    "spherize",
];

struct Client {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}
impl Client {
    fn new(reference: bool) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_mesh-cli"));
        command.arg("run");
        if reference {
            command.arg("--reference");
        }
        let mut child = command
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
    fn send(&mut self, request: Value) -> Value {
        writeln!(self.input, "{request}").unwrap();
        self.input.flush().unwrap();
        let mut line = String::new();
        assert!(self.output.read_line(&mut line).unwrap() > 0);
        serde_json::from_str(&line).unwrap()
    }
    fn ok(&mut self, request: Value) -> Value {
        let response = self.send(request.clone());
        assert_eq!(response["ok"], true, "{request}: {response}");
        response["result"].clone()
    }
    fn apply(&mut self, revision: u64, id: &str, operation: Value) -> Value {
        self.ok(
            json!({"command":"apply","expected_revision":revision,"request_id":id,
            "commands":[{"command":"operation","operation":operation,"output_prefix":id}]}),
        )
    }
    fn base(&mut self, operation: &str) {
        self.apply(
            0,
            "base",
            if operation == "rounded_bevel_vertices" {
                json!({"kind":"primitive","parameters":{"kind":"box","size":[2,2,2]}})
            } else {
                json!({"kind":"primitive","parameters":{"kind":"plane","size":[2,2]}})
            },
        );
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
            for value in m.values() {
                refs_resolve(value, root);
            }
        }
        Value::Array(a) => {
            for value in a {
                refs_resolve(value, root);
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
fn four_edge_frame_operations_discover_complete_schemas_and_execute_contract_examples() {
    let mut client = Client::new(true);
    let capabilities = client.ok(json!({"command":"capabilities"}));
    let bundle = client.ok(json!({"command":"schema"}));
    for name in OPERATIONS {
        assert!(
            capabilities["operations"]
                .as_array()
                .unwrap()
                .contains(&json!(name))
        );
        let focused = client.ok(json!({"command":"describe_operation","operation":name}));
        assert_eq!(focused["contract"], bundle["contracts"][name]);
        assert!(focused["contract"]["limits"].is_object());
        assert!(focused["contract"]["attribute_policy"].is_string());
        for schema in ["operation", "selection_operation"] {
            let value = &focused["schemas"][schema];
            assert_eq!(value["properties"]["kind"]["const"], name);
            refs_resolve(value, value);
        }
        assert!(contains_variant(&bundle["schemas"]["program"], name));
        let direct = focused["contract"]["example"].clone();
        serde_json::from_value::<mesh_model::Operation>(direct.clone()).unwrap();
        let mut selection = direct["parameters"].clone();
        for field in ["vertices", "edges", "faces"] {
            selection.as_object_mut().unwrap().remove(field);
        }
        selection["kind"] = json!(name);
        serde_json::from_value::<mesh_document::SelectionOperation>(selection.clone()).unwrap();
        let mut program = selection.clone();
        serde_json::from_value::<mesh_document::program::Edit>(program.clone()).unwrap();
        let mut bad = direct.clone();
        bad["parameters"]["unexpected"] = json!(true);
        assert!(serde_json::from_value::<mesh_model::Operation>(bad).is_err());
        selection["unexpected"] = json!(true);
        program["unexpected"] = json!(true);
        assert!(serde_json::from_value::<mesh_document::SelectionOperation>(selection).is_err());
        assert!(serde_json::from_value::<mesh_document::program::Edit>(program).is_err());

        let mut example = Client::new(true);
        example.base(name);
        example.apply(1, "shape", direct.clone());
        let before = example.ok(json!({"command":"get_mesh"}));
        let mut invalid = direct;
        let field = match name {
            "offset_edge_loop" => "distance",
            "wireframe" | "rounded_bevel_vertices" => "width",
            "spherize" => "strength",
            _ => unreachable!(),
        };
        invalid["parameters"][field] = json!(0);
        let rejection = example.send(
            json!({"command":"apply","expected_revision":2,"request_id":"invalid",
            "commands":[{"command":"operation","operation":invalid}]}),
        );
        assert_eq!(rejection["ok"], false, "{name}: {rejection}");
        assert_eq!(rejection["revision"], 2);
        assert_eq!(example.ok(json!({"command":"get_mesh"})), before);
        let faces = match name {
            "offset_edge_loop" => "shape.sides",
            "wireframe" => "shape.wireframe",
            _ => "shape.faces",
        };
        let resolved = example.ok(json!({"command":"resolve","name":faces}));
        assert!(!resolved["references"].as_array().unwrap().is_empty());
    }
}

#[test]
fn actual_gpu_edge_frame_matches_reference_for_every_operation() {
    let mut discovery = Client::new(true);
    for name in OPERATIONS {
        let focused = discovery.ok(json!({"command":"describe_operation","operation":name}));
        let direct = focused["contract"]["example"].clone();
        let mut reference = Client::new(true);
        let mut gpu = Client::new(false);
        let caps = gpu.ok(json!({"command":"capabilities"}));
        assert_ne!(caps["backend"], "explicit-reference");
        assert!(caps["adapter"].is_object());
        eprintln!(
            "{name}: backend={} adapter={}",
            caps["backend"], caps["adapter"]
        );
        for c in [&mut reference, &mut gpu] {
            c.base(name);
            c.apply(1, "shape", direct.clone());
        }
        let expected = reference.ok(json!({"command":"get_mesh"}));
        let actual = gpu.ok(json!({"command":"get_mesh"}));
        assert_eq!(actual, expected, "{name}: GPU/reference mesh mismatch");
        let mesh: mesh_model::PolyMesh = serde_json::from_value(actual["mesh"].clone()).unwrap();
        mesh_model::validate(&mesh).unwrap();
        if name == "spherize" {
            for p in mesh.vertices.values() {
                assert!(
                    (p.iter().map(|x| f64::from(*x).powi(2) / 4.).sum::<f64>() - 1.).abs() < 2e-6
                );
            }
        }
    }
}

#[test]
fn documented_edge_frame_programs_regenerate_on_reference_and_actual_gpu() {
    for (name, session) in [
        (
            "offset_edge_loop",
            include_str!("../../../docs/examples/offset-edge-loop.jsonl"),
        ),
        (
            "wireframe",
            include_str!("../../../docs/examples/wireframe.jsonl"),
        ),
        (
            "rounded_bevel_vertices",
            include_str!("../../../docs/examples/rounded-vertex-bevel.jsonl"),
        ),
        (
            "spherize",
            include_str!("../../../docs/examples/spherize.jsonl"),
        ),
    ] {
        let mut reference = Client::new(true);
        let mut gpu = Client::new(false);
        let capabilities = gpu.ok(json!({"command":"capabilities"}));
        assert_ne!(capabilities["backend"], "explicit-reference");
        assert!(capabilities["adapter"].is_object());
        eprintln!(
            "{name} program: backend={} adapter={}",
            capabilities["backend"], capabilities["adapter"]
        );
        for (i, line) in session.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let request: Value =
                serde_json::from_str(line).unwrap_or_else(|e| panic!("{name}:{} {e}", i + 1));
            reference.ok(request.clone());
            gpu.ok(request);
        }
        let expected = reference.ok(json!({"command":"get_mesh"}));
        let actual = gpu.ok(json!({"command":"get_mesh"}));
        assert_eq!(
            actual, expected,
            "{name}: regenerated GPU/reference mesh mismatch"
        );
    }
}
