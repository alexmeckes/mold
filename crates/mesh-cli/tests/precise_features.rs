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
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        Self {
            input: child.stdin.take().unwrap(),
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
        }
    }
    fn call(&mut self, request: Value) -> Value {
        writeln!(self.input, "{request}").unwrap();
        self.input.flush().unwrap();
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }
    fn ok(&mut self, request: Value) -> Value {
        let reply = self.call(request);
        assert_eq!(reply["ok"], true, "{reply}");
        reply["result"].clone()
    }
    fn mesh(&mut self) -> Value {
        self.ok(json!({"command":"precise_get_mesh"}))["mesh"].clone()
    }
    fn features(&mut self, revision: u64) -> Value {
        self.ok(json!({"command":"precise_inspect_features","expected_revision":revision}))["report"].clone()
    }
    fn apply(&mut self, id: &str, revision: u64, action: Value) -> Value {
        self.ok(json!({"command":"precise_apply","request_id":id,"expected_revision":revision,"commands":[{"command":"precise_feature_stack","action":action}]}))
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
fn target(step: &str, count: u64) -> Value {
    json!({"source":{"kind":"output","step":step,"role":"faces"},"entity_kind":"face","min_count":count,"max_count":count})
}
fn placement(offset: [f64; 3]) -> Value {
    json!({"matrix":[[0.8,-0.6,0.0],[0.6,0.8,0.0],[0.0,0.0,1.0]],"offset":offset})
}
fn define() -> Value {
    let vertices = json!({"source":{"kind":"query","query":{"kind":"vertex_bounds","min":[-1.0,-1.0,0.0],"max":[1.0,1.0,0.0]}},"entity_kind":"vertex","min_count":4,"max_count":4});
    json!({"action":"define","features":[
        {"name":"shell","target":target("sheet",1),"operation":{"operation":"quad_shell","thickness":0.125,"placement":"inward","weights":{"target":vertices,"values":[1.0,1.0,1.0,1.0]}}},
        {"name":"placed","target":target("shell",6),"operation":{"operation":"place","params":placement([16.123456789,2.0,3.0])}}
    ]})
}
fn positions(mesh: &Value) -> Vec<[f64; 3]> {
    let mut positions = mesh["vertices"]
        .as_object()
        .unwrap()
        .values()
        .map(|p| serde_json::from_value(p.clone()).unwrap())
        .collect::<Vec<[f64; 3]>>();
    positions.sort_by(|a, b| a.partial_cmp(b).unwrap());
    positions
}
fn bounds(mesh: &Value) -> [[f64; 3]; 2] {
    let positions = positions(mesh);
    positions.iter().fold([positions[0]; 2], |mut bounds, p| {
        for k in 0..3 {
            bounds[0][k] = bounds[0][k].min(p[k]);
            bounds[1][k] = bounds[1][k].max(p[k]);
        }
        bounds
    })
}
fn assert_close(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1e-12, "{actual} != {expected}");
}
fn assert_schema_refs(value: &Value, root: &Value) {
    match value {
        Value::Object(map) => {
            if let Some(reference) = map.get("$ref").and_then(Value::as_str) {
                assert!(
                    reference.starts_with('#'),
                    "external schema ref {reference}"
                );
                assert!(
                    root.pointer(&reference[1..]).is_some(),
                    "unresolved schema ref {reference}"
                );
            }
            for child in map.values() {
                assert_schema_refs(child, root);
            }
        }
        Value::Array(values) => {
            for child in values {
                assert_schema_refs(child, root);
            }
        }
        _ => (),
    }
}
fn variant<'a>(value: &'a Value, tag: &str, name: &str) -> Option<&'a Value> {
    if value["properties"][tag]["const"] == name {
        return Some(value);
    }
    match value {
        Value::Object(map) => map.values().find_map(|child| variant(child, tag, name)),
        Value::Array(values) => values.iter().find_map(|child| variant(child, tag, name)),
        _ => None,
    }
}

fn exercise(reference: bool) -> (Vec<[f64; 3]>, Value) {
    let mut c = Client::new(reference);
    let capabilities = c.ok(json!({"command":"capabilities"}));
    if reference {
        assert_eq!(capabilities["backend"], "explicit-reference");
    } else {
        assert!(!capabilities["adapter"].is_null());
        eprintln!(
            "precise feature executor: {} {}",
            capabilities["backend"], capabilities["adapter"]
        );
    }
    let metadata = &capabilities["precise_geometry"]["feature_stack"];
    assert_eq!(metadata["native_capability"], "precise_feature_stack_v1");
    assert_eq!(metadata["maximum_features"], 32);
    let schema = c.ok(json!({"command":"schema"}));
    for name in [
        "precise_feature_stack",
        "edit_shell",
        "edit_place",
        "frozen_weight_domains",
        "precise_inspect_features",
    ] {
        assert!(schema.to_string().contains(name), "{name}");
    }
    let request_schema = &schema["schemas"]["request"];
    assert_schema_refs(request_schema, request_schema);
    let stack_command = variant(request_schema, "command", "precise_feature_stack").unwrap();
    assert_eq!(stack_command["additionalProperties"], false);
    let edit_schema = variant(request_schema, "action", "edit_shell").unwrap();
    assert_eq!(edit_schema["additionalProperties"], false);
    assert!(
        edit_schema["properties"]["weights"]
            .to_string()
            .contains("array")
    );
    assert!(
        edit_schema["properties"]["weights"]
            .to_string()
            .contains("number")
    );
    assert!(variant(request_schema, "action", "edit_place").is_some());
    for command in [
        "precise_apply",
        "precise_prepare",
        "precise_inspect_features",
    ] {
        let description = c.ok(json!({"command":"describe_command","command_name":command}));
        assert_eq!(description["feature_stack"], *metadata);
        assert_schema_refs(
            &description["request_schema"],
            &description["request_schema"],
        );
        if command == "precise_inspect_features" {
            assert!(description["result_payload_schema"].is_object());
            assert_eq!(description["payload_field"], "report");
            assert_schema_refs(
                &description["result_payload_schema"],
                &description["result_payload_schema"],
            );
        }
    }
    for operation in ["precise_quad_shell", "precise_place"] {
        assert_eq!(
            c.ok(json!({"command":"describe_operation","operation":operation}))["contract"]["feature_stack"],
            *metadata
        );
    }
    c.ok(json!({"command":"apply","request_id":"sheet","expected_revision":0,"commands":[{"command":"operation","operation":{"kind":"primitive","parameters":{"kind":"plane","size":[2,2]}},"output_prefix":"sheet"}]}));
    c.ok(json!({"command":"precise_begin","expected_revision":1}));
    assert_eq!(c.features(0)["active"], false);
    let source_mesh = c.mesh();
    let commands = json!([{"command":"precise_feature_stack","action":define()}]);
    let preview = c.ok(json!({"command":"precise_prepare","request_id":"define","expected_revision":0,"commands":commands}));
    assert_eq!(c.mesh(), source_mesh);
    assert_eq!(c.features(0)["active"], false);
    assert!(preview["preview"]["feature_stack"].is_object());
    c.ok(json!({"command":"precise_discard","token":preview["token"]}));
    assert_eq!(c.mesh(), source_mesh);
    let preview = c.ok(json!({"command":"precise_prepare","request_id":"define","expected_revision":0,"commands":commands}));
    let stale = c.ok(json!({"command":"precise_prepare","request_id":"stale","expected_revision":0,"commands":commands}));
    let committed = c.ok(json!({"command":"precise_commit","token":preview["token"]}));
    let steps = committed["receipt"]["provenance"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["program_step"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(steps, ["$base", "shell", "placed"]);
    assert_eq!(
        c.call(json!({"command":"precise_commit","token":stale["token"]}))["diagnostic"]["code"],
        "stale_revision"
    );
    assert_eq!(c.ok(json!({"command":"precise_apply","request_id":"define","expected_revision":0,"commands":commands}))["receipt"]["replayed"], true);
    let initial = c.mesh();
    let initial_report = c.features(1);
    assert_eq!(initial_report["source"]["vertices"], 4);
    assert_eq!(initial_report["source"]["faces"], 1);
    assert_eq!(
        initial_report["source"]["bounds"],
        json!([[-1.0, -1.0, 0.0], [1.0, 1.0, 0.0]])
    );
    assert_eq!(initial_report["mesh_downloaded"], false);
    assert!(initial_report["source"].get("mesh").is_none());
    assert_eq!(initial_report["features"], define()["features"]);
    assert_eq!(
        initial_report["frozen_weight_domains"]["shell"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    let action = json!({"action":"edit_shell","name":"shell","thickness":0.25,"weights":[1.25,1.25,1.25,1.25]});
    let edit_commands = json!([{"command":"precise_feature_stack","action":action}]);
    let edit_preview = c.ok(json!({"command":"precise_prepare","request_id":"thickness","expected_revision":1,"commands":edit_commands}));
    assert_eq!(c.mesh(), initial);
    assert_eq!(c.features(1), initial_report);
    c.ok(json!({"command":"precise_discard","token":edit_preview["token"]}));
    c.apply("thickness", 1, action);
    let thicker = c.mesh();
    let b = bounds(&thicker);
    assert_close(b[0][2], 3.0 - 0.25 * 1.25);
    assert_close(b[1][2], 3.0);
    assert_close(b[0][0], 16.123456789 - 1.4);
    assert_close(b[1][0], 16.123456789 + 1.4);
    assert!(thicker["next_id"].as_u64().unwrap() > initial["next_id"].as_u64().unwrap());
    let edited = c.features(2);
    assert_eq!(edited["source"], initial_report["source"]);
    assert_eq!(
        edited["frozen_weight_domains"],
        initial_report["frozen_weight_domains"]
    );
    for action in [
        json!({"action":"edit_shell","name":"shell","thickness":-1.0}),
        json!({"action":"edit_shell","name":"shell","weights":[1.0]}),
        json!({"action":"edit_place","name":"placed","params":{"matrix":[[2,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0]}}),
    ] {
        assert_eq!(c.call(json!({"command":"precise_apply","request_id":"invalid","expected_revision":2,"commands":[{"command":"precise_feature_stack","action":action}]}))["ok"], false);
        assert_eq!(c.mesh(), thicker);
        assert_eq!(c.features(2), edited);
    }
    assert_eq!(c.call(json!({"command":"precise_apply","request_id":"invalid-batch","expected_revision":2,"commands":[
        {"command":"precise_feature_stack","action":{"action":"edit_shell","name":"shell","thickness":0.375}},
        {"command":"precise_feature_stack","action":{"action":"edit_place","name":"placed","params":{"matrix":[[2,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0]}}}
    ]}))["ok"], false);
    assert_eq!(c.mesh(), thicker);
    assert_eq!(c.features(2), edited);
    assert_eq!(c.call(json!({"command":"precise_apply","request_id":"selection-mutation","expected_revision":2,"commands":[{"command":"select_target","name":"late","target":target("placed",6)}]}))["ok"], false);
    assert_eq!(c.mesh(), thicker);
    assert_eq!(c.features(2), edited);
    assert_eq!(c.call(json!({"command":"precise_apply","request_id":"stale-edit","expected_revision":1,"commands":edit_commands}))["diagnostic"]["code"], "stale_revision");
    assert_eq!(
        c.call(json!({"command":"precise_inspect_features","expected_revision":1}))["diagnostic"]["code"],
        "stale_revision"
    );
    assert_eq!(c.call(json!({"command":"precise_apply","request_id":"direct","expected_revision":2,"commands":[{"command":"apply_to_target","target":target("placed",6),"operation":{"kind":"precise_place","params":placement([0.0,0.0,0.0])}}]}))["ok"], false);
    c.apply(
        "placement",
        2,
        json!({"action":"edit_place","name":"placed","params":placement([32.987654321,-4.0,5.0])}),
    );
    let moved = c.mesh();
    let b = bounds(&moved);
    assert_close(b[0][0], 32.987654321 - 1.4);
    assert_close(b[0][1], -5.4);
    assert_close(b[0][2], 5.0 - 0.3125);
    assert_close(b[1][2], 5.0);
    let moved_report = c.features(3);
    assert_eq!(moved_report["source"], initial_report["source"]);
    c.ok(json!({"command":"precise_undo","expected_revision":3}));
    assert_eq!(positions(&c.mesh()), positions(&thicker));
    c.ok(json!({"command":"precise_redo","expected_revision":4}));
    assert_eq!(positions(&c.mesh()), positions(&moved));
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../artifacts/local");
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join(format!(
        "precise-feature-api-{}-{reference}-{}.json",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    c.ok(json!({"command":"precise_save","path":path}));
    let saved = std::fs::read(&path).unwrap();
    assert_eq!(c.features(5), moved_report);
    c.ok(json!({"command":"precise_save","path":path}));
    assert_eq!(std::fs::read(&path).unwrap(), saved);
    let mut reopened = Client::new(reference);
    reopened.ok(json!({"command":"precise_load","path":path,"expected_revision":0}));
    assert_eq!(reopened.features(5), moved_report);
    assert_eq!(reopened.mesh(), c.mesh());
    reopened.apply(
        "reopened-shell",
        5,
        json!({"action":"edit_shell","name":"shell","thickness":0.125}),
    );
    assert_close(bounds(&reopened.mesh())[0][2], 5.0 - 0.15625);
    assert_eq!(reopened.features(6)["source"], initial_report["source"]);
    std::fs::remove_file(path).unwrap();
    (positions(&moved), moved_report)
}
#[test]
fn reference_precise_feature_stack_api_recovery_and_discovery() {
    exercise(true);
}
#[test]
fn actual_gpu_precise_feature_stack_matches_reference() {
    let expected = exercise(true);
    let actual = exercise(false);
    assert_eq!(actual, expected);
}
