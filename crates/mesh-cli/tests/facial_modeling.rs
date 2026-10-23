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
#[test]
fn facial_discovery_density_report_and_stale_revisions() {
    let mut c = Client::reference();
    for name in [
        "surface_offset_band",
        "irregular_quad_fill",
        "remesh_density",
        "volume_arap",
    ] {
        let d = c.success(json!({"command":"describe_operation","operation":name}));
        assert_eq!(
            d["contract"]["native_capability"],
            "facial_modeling_tools_v1"
        );
    }
    let schema = c.success(json!({"command":"schema"}));
    for name in ["density_remesh_report", "volume_arap_report"] {
        assert!(schema["schemas"][name].is_object());
    }
    for row in include_str!("../../../docs/examples/facial-modeling.jsonl").lines() {
        c.success(serde_json::from_str(row).unwrap());
    }
    let mesh = c.success(json!({"command":"get_mesh"}))["mesh"].clone();
    let faces = mesh["faces"]
        .as_object()
        .unwrap()
        .keys()
        .map(|s| s.parse::<u64>().unwrap())
        .collect::<Vec<_>>();
    let vertices = mesh["vertices"]
        .as_object()
        .unwrap()
        .keys()
        .map(|s| s.parse::<u64>().unwrap())
        .collect::<Vec<_>>();
    c.success(json!({"command":"apply","request_id":"selection","expected_revision":2,"commands":[{"command":"bake_program"},{"command":"set_selection","name":"faces","selection":{"entities":faces.iter().map(|id|json!({"kind":"face","id":id})).collect::<Vec<_>>()}},{"command":"set_selection","name":"field","selection":{"entities":vertices.iter().map(|id|json!({"kind":"vertex","id":id})).collect::<Vec<_>>()}}]}));
    let before = c.success(json!({"command":"get_mesh"}));
    let history = c.success(json!({"command":"history"}));
    let request = json!({"kind":"inspect_density_remesh","selection":"faces","reference":{"mesh":mesh,"faces":faces,"max_distance":0.1},"params":{"groups":[{"target":"field","target_length":0.65}],"iterations":1,"max_edits":1,"relaxation":0}});
    let result =
        c.success(json!({"command":"character_surface","expected_revision":3,"request":request}));
    assert_eq!(result["executor"], "cpu-derived-surface");
    assert!(result["result"]["report"]["violations"].is_array());
    assert!(
        result["result"]["report"]["target_lengths"]
            .as_array()
            .unwrap()
            .len()
            >= 4
    );
    assert_eq!(
        c.send(json!({"command":"character_surface","expected_revision":2,"request":request}))["ok"],
        false
    );
    let mut bad = request;
    bad["params"]["groups"][0]["target"] = json!("faces");
    assert_eq!(
        c.send(json!({"command":"character_surface","expected_revision":3,"request":bad}))["ok"],
        false
    );
    assert_eq!(c.success(json!({"command":"get_mesh"})), before);
    assert_eq!(c.success(json!({"command":"history"})), history);
}
#[test]
fn volume_report_is_read_only_and_requires_vertex_components() {
    let mut c = Client::reference();
    c.success(json!({"command":"apply","request_id":"box","expected_revision":0,"commands":[{"command":"operation","operation":{"kind":"primitive","parameters":{"kind":"box","size":[2,2,2]}},"output_prefix":"box"}]}));
    let mesh = c.success(json!({"command":"get_mesh"}))["mesh"].clone();
    let vertices = mesh["vertices"]
        .as_object()
        .unwrap()
        .keys()
        .map(|s| s.parse::<u64>().unwrap())
        .collect::<Vec<_>>();
    c.success(json!({"command":"apply","request_id":"select","expected_revision":1,"commands":[{"command":"apply_to_selection","name":"$box.faces","operation":{"kind":"triangulate_faces"},"output_prefix":"triangles"},{"command":"set_selection","name":"all","selection":{"entities":vertices.iter().map(|id|json!({"kind":"vertex","id":id})).collect::<Vec<_>>()}}]}));
    let before = c.success(json!({"command":"get_mesh"}));
    let history = c.success(json!({"command":"history"}));
    let request = json!({"kind":"inspect_volume_arap","selection":"all","handles":[{"selection":"all","center":[0,0,0],"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0.1,0,0]}],"params":{"iterations":16,"tolerance":0.0001,"volume_tolerance":0.00001,"components":["all"]}});
    let result =
        c.success(json!({"command":"character_surface","expected_revision":2,"request":request}));
    assert_eq!(result["executor"], "cpu-derived-surface");
    let r = &result["result"]["report"];
    assert_eq!(r["arap"]["converged"], true);
    assert!((r["components"][0]["initial_volume"].as_f64().unwrap() - 8.).abs() < 1e-8);
    assert!(
        r["components"][0]["represented_relative_error"]
            .as_f64()
            .unwrap()
            < 1e-5
    );
    assert_eq!(
        c.send(json!({"command":"character_surface","expected_revision":1,"request":request}))["ok"],
        false
    );
    let mut bad = request;
    bad["params"]["components"] = json!(["$triangles.faces"]);
    assert_eq!(
        c.send(json!({"command":"character_surface","expected_revision":2,"request":bad}))["ok"],
        false
    );
    assert_eq!(c.success(json!({"command":"get_mesh"})), before);
    assert_eq!(c.success(json!({"command":"history"})), history);
}
