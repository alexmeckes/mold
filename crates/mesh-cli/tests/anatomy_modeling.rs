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
fn anatomy_discovery_example_and_solver_report_are_revision_guarded() {
    let mut c = Client::reference();
    for name in [
        "surface_trace",
        "curve_sculpt",
        "arap_deform",
        "quad_junction",
    ] {
        let d = c.success(json!({"command":"describe_operation","operation":name}));
        assert!(d["schemas"]["selection_operation"].is_object());
        assert_eq!(
            d["contract"]["native_capability"],
            "anatomy_modeling_tools_v1"
        );
    }
    let schema = c.success(json!({"command":"schema"}));
    for name in ["surface_trace_report", "arap_report"] {
        assert!(schema["schemas"][name].is_object());
    }
    for row in include_str!("../../../docs/examples/anatomy-modeling.jsonl").lines() {
        c.success(serde_json::from_str(row).unwrap());
    }
    let mesh = c.success(json!({"command":"get_mesh"}));
    let history = c.success(json!({"command":"history"}));
    let request = json!({"kind":"inspect_arap","selection":"$bend.vertices.selected","pins":"$bend.vertices.pinned","handles":[{"selection":"$bend.vertices.handles","center":[0,0,0],"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0.01]}],"params":{"iterations":256,"tolerance":0.0001}});
    let result =
        c.success(json!({"command":"character_surface","expected_revision":2,"request":request}));
    assert_eq!(result["executor"], "cpu-derived-surface");
    assert_eq!(result["result"]["report"]["converged"], true);
    assert!(
        result["result"]["report"]["represented_energy"]
            .as_f64()
            .unwrap()
            .is_finite()
    );
    assert_eq!(
        c.send(json!({"command":"character_surface","expected_revision":1,"request":request}))["ok"],
        false
    );
    let mut bad = request;
    bad["handles"][0]["selection"] = json!("$bend.faces");
    assert_eq!(
        c.send(json!({"command":"character_surface","expected_revision":2,"request":bad}))["ok"],
        false
    );
    assert_eq!(c.success(json!({"command":"get_mesh"})), mesh);
    assert_eq!(c.success(json!({"command":"history"})), history);
}
