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
    fn send(&mut self, request: Value) -> Value {
        writeln!(self.input, "{request}").unwrap();
        self.input.flush().unwrap();
        let mut line = String::new();
        assert!(self.output.read_line(&mut line).unwrap() > 0);
        serde_json::from_str(&line).unwrap()
    }
    fn success(&mut self, request: Value) -> Value {
        let response = self.send(request);
        assert_eq!(response["ok"], true, "{response}");
        response["result"].clone()
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
fn fixture() -> Vec<Value> {
    include_str!("../../../docs/examples/character-shaping.jsonl")
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}
fn define() -> Value {
    fixture()
        .into_iter()
        .find(|r| r["command"] == "apply")
        .unwrap()
}
#[test]
fn character_discovery_is_complete_and_fixture_runs_with_explicit_reference_execution() {
    let mut client = Client::reference();
    let bundle = client.success(json!({"command":"schema"}));
    let capabilities = client.success(json!({"command":"capabilities"}));
    let advertised = capabilities["operations"].as_array().unwrap();
    for name in [
        "character_shape",
        "quad_rotate_edge",
        "retopo_draw_quad",
        "retopo_extrude_quad",
        "retopo_relax",
    ] {
        assert!(advertised.contains(&json!(name)), "{name}");
        let result = client.success(json!({"command":"describe_operation","operation":name}));
        assert_eq!(result["operation"], name);
        assert_eq!(
            result["schemas"]["operation"]["properties"]["kind"]["const"],
            name
        );
        assert_eq!(result["contract"], bundle["contracts"][name]);
        assert_eq!(
            result["schemas"]["selection_operation"].is_null(),
            name == "retopo_draw_quad"
        );
    }
    let encoded = bundle.to_string();
    for text in [
        "character_surface",
        "transfer_weights",
        "sample_clip",
        "set_detail",
        "seed_index",
        "masked_transform",
    ] {
        assert!(encoded.contains(text), "{text}");
    }
    for request in fixture() {
        client.success(request);
    }
    let mesh = client.success(json!({"command":"get_mesh"}));
    for p in mesh["mesh"]["vertices"].as_object().unwrap().values() {
        let x = p[0].as_f64().unwrap();
        assert!(x == -1. || (x - 1.2).abs() < 1e-6);
    }
}
#[test]
fn character_and_surface_requests_are_read_only_revision_guarded_and_reject_stale_bindings() {
    let mut client = Client::reference();
    client.success(define());
    let mesh = client.success(json!({"command":"get_mesh"}));
    let before = client.success(json!({"command":"inspect"}));
    let history = client.success(json!({"command":"history"}));
    let bind=client.success(json!({"command":"character","expected_revision":1,"request":{"kind":"bind","bones":[{"name":"root","parent":null,"rest_local":{"translation":[0,0,0],"rotation":[[1,0,0],[0,1,0],[0,0,1]]}}],"weights":vec![json!([{"bone":0,"weight":1}]);8]}}));
    assert_eq!(bind["executor"], "cpu-derived-character");
    let definition = bind["result"]["definition"].clone();
    assert!(definition.is_object());
    let valid=client.success(json!({"command":"character","expected_revision":1,"request":{"kind":"validate","definition":definition}}));
    assert_eq!(valid["result"]["valid"], true);
    let posed=client.success(json!({"command":"character","expected_revision":1,"request":{"kind":"pose","definition":definition,"pose":{}}}));
    assert_eq!(
        posed["result"]["deformed"]["report"]["geometry_valid"],
        true
    );
    let positions = posed["result"]["deformed"]["positions"].as_array().unwrap();
    let vertices = mesh["mesh"]["vertices"].as_object().unwrap();
    let mut ordered: Vec<_> = vertices.iter().collect();
    ordered.sort_by_key(|(id, _)| id.parse::<u64>().unwrap());
    assert_eq!(
        positions,
        &ordered
            .into_iter()
            .map(|(_, p)| p.clone())
            .collect::<Vec<_>>()
    );
    let surface=client.success(json!({"command":"character_surface","expected_revision":1,"request":{"kind":"subdivision","levels":1}}));
    assert_eq!(surface["executor"], "cpu-derived-surface");
    assert_eq!(surface["result"]["evaluation"]["cage"], mesh["mesh"]);
    assert_eq!(
        surface["result"]["evaluation"]["mesh"]["faces"]
            .as_object()
            .unwrap()
            .len(),
        24
    );
    let multires=client.success(json!({"command":"character_surface","expected_revision":1,"request":{"kind":"new_multires","levels":1}}));
    let hierarchy = multires["result"]["hierarchy"].clone();
    client.success(json!({"command":"character_surface","expected_revision":1,"request":{"kind":"evaluate_multires","hierarchy":hierarchy}}));
    assert_eq!(client.success(json!({"command":"inspect"})), before);
    assert_eq!(client.success(json!({"command":"history"})), history);
    assert_eq!(client.success(json!({"command":"get_mesh"})), mesh);
    for command in ["character", "character_surface"] {
        let request = if command == "character" {
            json!({"kind":"validate","definition":definition})
        } else {
            json!({"kind":"evaluate_multires","hierarchy":hierarchy})
        };
        let error = client.send(json!({"command":command,"expected_revision":0,"request":request}));
        assert_eq!(error["ok"], false);
        assert_eq!(error["revision"], 1);
    }
    client.success(json!({"command":"apply","request_id":"regenerate","expected_revision":1,"commands":[{"command":"set_parameters","values":{"amount":0.4}}]}));
    let after = client.success(json!({"command":"inspect"}));
    let error=client.send(json!({"command":"character","expected_revision":2,"request":{"kind":"validate","definition":definition}}));
    assert_eq!(error["ok"], false);
    assert_eq!(error["revision"], 2);
    let error=client.send(json!({"command":"character_surface","expected_revision":2,"request":{"kind":"evaluate_multires","hierarchy":hierarchy}}));
    assert_eq!(error["ok"], false);
    assert_eq!(error["revision"], 2);
    let error=client.send(json!({"command":"character_surface","expected_revision":2,"request":{"kind":"rebuild_multires","hierarchy":hierarchy}}));
    // Regeneration allocates fresh IDs; rebuilding old displacement correspondence
    // would silently apply detail to a different cage.
    assert_eq!(error["ok"], false);
    client.success(json!({"command":"character_surface","expected_revision":2,"request":{"kind":"new_multires","levels":1}}));
    assert_eq!(client.success(json!({"command":"inspect"})), after);
}
#[test]
fn shape_protocol_preview_replay_failure_and_continuation_preserve_revision_rules() {
    let mut client = Client::reference();
    let mut request = define();
    request["command"] = json!("prepare");
    let prepared = client.success(request);
    let unchanged = client.success(json!({"command":"inspect"}));
    assert_eq!(unchanged["revision"], 0);
    client.success(json!({"command":"commit","token":prepared["token"]}));
    let replay = client.success(define());
    assert_eq!(replay["receipt"]["replayed"], true);
    let before = client.success(json!({"command":"get_mesh"}));
    let error=client.send(json!({"command":"apply","request_id":"bad-weight","expected_revision":1,"commands":[{"command":"set_parameters","values":{"mask_weight":-1}}]}));
    assert_eq!(error["ok"], false);
    assert_eq!(error["revision"], 1);
    assert_eq!(client.success(json!({"command":"get_mesh"})), before);
    client.success(json!({"command":"apply","request_id":"valid-weight","expected_revision":1,"commands":[{"command":"set_parameters","values":{"mask_weight":0.75}}]}));
    client.success(json!({"command":"undo","expected_revision":2}));
    client.success(json!({"command":"redo","expected_revision":3}));
}
