//! Public shoulder-modeling discovery and actual-device program parity.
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
fn fixtures() -> [(&'static str, &'static str); 5] {
    [
        (
            "variable_profile_bevel",
            include_str!("../../../docs/examples/variable-profile-bevel.jsonl"),
        ),
        (
            "surface_matched_bridge",
            include_str!("../../../docs/examples/surface-matched-bridge.jsonl"),
        ),
        (
            "surface_matched_fill",
            include_str!("../../../docs/examples/surface-matched-fill.jsonl"),
        ),
        (
            "quad_shell",
            include_str!("../../../docs/examples/quad-shell.jsonl"),
        ),
        (
            "branch_surface",
            include_str!("../../../docs/examples/branch-surface.jsonl"),
        ),
    ]
}

#[test]
fn shoulder_modeling_discovery_is_complete_and_strict() {
    let mut client = Client::new(true);
    let caps = client.ok(json!({"command":"capabilities"}));
    let bundle = client.ok(json!({"command":"schema"}));
    for (name, _) in fixtures() {
        assert!(
            caps["operations"]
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
        let mut example = focused["contract"]["example"].clone();
        serde_json::from_value::<mesh_model::Operation>(example.clone()).unwrap();
        example["parameters"]["unexpected"] = json!(true);
        assert!(serde_json::from_value::<mesh_model::Operation>(example).is_err());
    }
}
#[test]
fn documented_shoulder_modeling_programs_regenerate_on_reference_and_actual_metal() {
    for (name, session) in fixtures() {
        let mut cpu = Client::new(true);
        let mut gpu = Client::new(false);
        let caps = gpu.ok(json!({"command":"capabilities"}));
        assert_ne!(caps["backend"], "explicit-reference");
        assert!(caps["adapter"].is_object());
        eprintln!(
            "{name}: backend={} adapter={}",
            caps["backend"], caps["adapter"]
        );
        let mut initial = None;
        for line in session.lines().filter(|l| !l.trim().is_empty()) {
            let request: Value = serde_json::from_str(line).unwrap();
            cpu.ok(request.clone());
            gpu.ok(request.clone());
            if request["commands"][0]["command"] == "define_program" {
                let expected = cpu.ok(json!({"command":"get_mesh"}));
                assert_eq!(
                    expected,
                    gpu.ok(json!({"command":"get_mesh"})),
                    "{name} initial"
                );
                initial = Some(expected);
            }
        }
        let expected = cpu.ok(json!({"command":"get_mesh"}));
        assert_eq!(
            expected,
            gpu.ok(json!({"command":"get_mesh"})),
            "{name} regenerated"
        );
        assert_ne!(
            initial.unwrap(),
            expected,
            "{name} must change on regeneration"
        );
    }
}
