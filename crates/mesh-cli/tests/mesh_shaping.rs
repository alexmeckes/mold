//! Public shaping discovery, rejection recovery and actual-device recipe parity.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

const OPERATIONS: [&str; 4] = [
    "shrink_fatten",
    "circularize_loop",
    "space_loop",
    "spin_extrude",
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
    fn plane(&mut self) {
        self.apply(
            0,
            "base",
            json!({"kind":"primitive","parameters":{"kind":"plane","size":[2,2]}}),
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
fn pin_target() -> Value {
    json!({"source":{"kind":"query","query":{"kind":"vertex_bounds",
        "min":[-1,-1,0],"max":[-1,-1,0]}},"entity_kind":"vertex","min_count":1,"max_count":1})
}

#[test]
fn four_shaping_operations_discover_complete_schemas_and_execute_contract_examples() {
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
        for field in ["vertices", "edges"] {
            selection.as_object_mut().unwrap().remove(field);
        }
        selection["kind"] = json!(name);
        if name == "space_loop" {
            selection["pins"] = json!("$pin");
        }
        serde_json::from_value::<mesh_document::SelectionOperation>(selection.clone()).unwrap();
        let mut program = selection.clone();
        if name == "space_loop" {
            program["pins"] = pin_target();
        }
        serde_json::from_value::<mesh_document::program::Edit>(program.clone()).unwrap();
        let mut bad = direct.clone();
        bad["parameters"]["unexpected"] = json!(true);
        assert!(serde_json::from_value::<mesh_model::Operation>(bad).is_err());
        selection["unexpected"] = json!(true);
        program["unexpected"] = json!(true);
        assert!(serde_json::from_value::<mesh_document::SelectionOperation>(selection).is_err());
        assert!(serde_json::from_value::<mesh_document::program::Edit>(program).is_err());

        let mut example = Client::new(true);
        example.plane();
        example.apply(1, "shape", direct.clone());
        let before = example.ok(json!({"command":"get_mesh"}));
        let mut invalid = direct;
        let field = match name {
            "shrink_fatten" => "distance",
            "circularize_loop" | "space_loop" => "strength",
            "spin_extrude" => "segments",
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
        let faces = if name == "spin_extrude" {
            "shape.sides"
        } else {
            "shape.faces"
        };
        let resolved = example.ok(json!({"command":"resolve","name":faces}));
        assert!(!resolved["references"].as_array().unwrap().is_empty());
    }
}

#[test]
fn actual_gpu_shaping_matches_reference_mesh_and_attributes_for_every_operation() {
    let mut discovery = Client::new(true);
    for name in OPERATIONS {
        let focused = discovery.ok(json!({"command":"describe_operation","operation":name}));
        let mut direct = focused["contract"]["example"].clone();
        let mut reference = Client::new(true);
        let mut gpu = Client::new(false);
        let capabilities = gpu.ok(json!({"command":"capabilities"}));
        assert_ne!(capabilities["backend"], "explicit-reference");
        assert!(capabilities["adapter"].is_object(), "{capabilities}");
        eprintln!(
            "{name}: backend={} adapter={}",
            capabilities["backend"], capabilities["adapter"]
        );
        for client in [&mut reference, &mut gpu] {
            client.plane();
            if name == "space_loop" {
                // Split the bottom edge asymmetrically, then redistribute the
                // resulting open chain. This exercises an actual vertex move.
                let get_mesh = client.ok(json!({"command":"get_mesh"}));
                let mesh: mesh_model::PolyMesh =
                    serde_json::from_value(get_mesh["mesh"].clone()).unwrap();
                let bottom = mesh
                    .edges
                    .iter()
                    .find(|(_, edge)| edge.vertices.iter().all(|v| mesh.vertices[v][1] == -1.))
                    .unwrap()
                    .0
                    .0;
                client.apply(1, "split", json!({"kind":"split_edges","parameters":{"edges":[bottom],"fractions":[0.25]}}));
                let get_mesh = client.ok(json!({"command":"get_mesh"}));
                let mesh: mesh_model::PolyMesh =
                    serde_json::from_value(get_mesh["mesh"].clone()).unwrap();
                let edges = mesh
                    .edges
                    .iter()
                    .filter(|(_, edge)| edge.vertices.iter().all(|v| mesh.vertices[v][1] == -1.))
                    .map(|(id, _)| id.0)
                    .collect::<Vec<_>>();
                assert_eq!(edges.len(), 2);
                direct["parameters"]["edges"] = json!(edges);
                direct["parameters"]["pins"] = json!([]);
                client.apply(2, "shape", direct.clone());
            } else {
                client.apply(1, "shape", direct.clone());
            }
        }
        let expected = reference.ok(json!({"command":"get_mesh"}));
        let actual = gpu.ok(json!({"command":"get_mesh"}));
        assert_eq!(
            actual, expected,
            "{name}: actual GPU/reference mesh mismatch"
        );
        let mesh: mesh_model::PolyMesh = serde_json::from_value(actual["mesh"].clone()).unwrap();
        mesh_model::validate(&mesh).unwrap();
        match name {
            "shrink_fatten" => {
                assert!(mesh.vertices.values().all(|p| p[2] == 0.25));
                assert_eq!(mesh.faces.len(), 1);
            }
            "circularize_loop" => {
                let radii = &direct["parameters"]["radii"];
                let [a, b] = [radii[0].as_f64().unwrap(), radii[1].as_f64().unwrap()];
                for p in mesh.vertices.values() {
                    assert!(
                        ((f64::from(p[0]) / a).powi(2) + (f64::from(p[1]) / b).powi(2) - 1.).abs()
                            < 2e-6
                    );
                }
            }
            "space_loop" => {
                assert_eq!(mesh.faces.len(), 1);
                assert_eq!(mesh.vertices.len(), 5);
                assert!(mesh.vertices.values().any(|p| *p == [0., -1., 0.]));
                assert!(!mesh.vertices.values().any(|p| *p == [-0.5, -1., 0.]));
            }
            "spin_extrude" => {
                assert_eq!(
                    mesh.faces.len(),
                    1 + direct["parameters"]["segments"].as_u64().unwrap() as usize
                );
                assert!(mesh.vertices.values().any(|p| p[2] > 0.));
            }
            _ => unreachable!(),
        }
    }
}

#[test]
fn documented_shaping_programs_regenerate_on_reference_and_actual_gpu() {
    for (name, session) in [
        (
            "shrink_fatten",
            include_str!("../../../docs/examples/shrink-fatten.jsonl"),
        ),
        (
            "circularize_loop",
            include_str!("../../../docs/examples/circularize-loop.jsonl"),
        ),
        (
            "space_loop",
            include_str!("../../../docs/examples/space-loop.jsonl"),
        ),
        (
            "spin_extrude",
            include_str!("../../../docs/examples/spin-extrude.jsonl"),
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
