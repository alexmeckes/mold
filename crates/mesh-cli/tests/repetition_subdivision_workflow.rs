//! Repetition and subdivision acceptance through the public JSONL protocol only.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};
struct Client {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    revision: u64,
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
            revision: 0,
        }
    }
    fn send(&mut self, request: Value) -> Value {
        writeln!(self.input, "{request}").unwrap();
        self.input.flush().unwrap();
        let mut line = String::new();
        assert!(self.output.read_line(&mut line).unwrap() > 0);
        let r: Value = serde_json::from_str(&line).unwrap();
        if r["ok"] == true
            && let Some(v) = r["result"]["current_revision"]
                .as_u64()
                .or_else(|| r["result"]["revision"].as_u64())
        {
            self.revision = v;
        }
        r
    }
    fn ok(&mut self, request: Value) -> Value {
        let r = self.send(request);
        assert_eq!(r["ok"], true, "{r}");
        r["result"].clone()
    }
    fn apply(&mut self, id: &str, commands: Value) -> Value {
        self.ok(json!({"command":"apply","request_id":id,"expected_revision":self.revision,"commands":commands}))
    }
    fn inspect(&mut self) -> Value {
        self.ok(json!({"command":"inspect"}))
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
fn signature(state: &Value) -> std::collections::BTreeSet<String> {
    let m = &state["mesh"];
    let vertices = m["vertex_details"].as_object().unwrap();
    m["face_details"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|f| {
            f["vertices"]
                .as_array()
                .unwrap()
                .iter()
                .zip(f["corner_uvs"].as_array().unwrap())
                .map(|(v, uv)| {
                    serde_json::to_string(&json!([
                        f["material"],
                        vertices[&v.as_u64().unwrap().to_string()],
                        uv
                    ]))
                    .unwrap()
                })
        })
        .collect()
}

fn fixture(name: &str) -> Value {
    let text = match name {
        "repetition" => {
            include_str!("../../../artifacts/repetition-subdivision/repetition-program.json")
        }
        "radial" => include_str!("../../../artifacts/repetition-subdivision/radial-program.json"),
        _ => include_str!("../../../artifacts/repetition-subdivision/subdivision-program.json"),
    };
    serde_json::from_str(text).unwrap()
}
fn check(c: &mut Client, components: u64, faces: u64, volume: Option<f64>) -> Value {
    let state = c.inspect();
    let m = &state["mesh"];
    assert_eq!(m["components"], components);
    assert_eq!(m["faces"], faces);
    assert_eq!(m["boundary_edges"], 0);
    assert_eq!(m["euler_characteristic"], components * 2);
    if let Some(v) = volume {
        assert!((m["signed_volume"].as_f64().unwrap() - v).abs() < 1e-4);
    }
    assert!(
        c.ok(json!({"command":"intersections"}))["intersections"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    state
}
fn workflow(reference: bool) {
    let mut c = Client::new(reference);
    c.apply(
        "define",
        json!([{"command":"define_program","program":fixture("repetition")} ]),
    );
    check(&mut c, 6, 36, Some(48.));
    let old = c.ok(json!({"command":"resolve","name":"repeat.faces"}))["references"][0].clone();
    c.apply(
        "regenerate",
        json!([{"command":"set_parameters","values":{"distance":5,"spacing":5}}]),
    );
    let before = check(&mut c, 6, 36, Some(48.));
    assert_eq!(
        c.send(json!({"command":"check_ref","reference":old}))["ok"],
        false
    );
    assert_eq!(c.send(json!({"command":"apply","request_id":"contact","expected_revision":c.revision,"commands":[{"command":"set_parameters","values":{"spacing":2}}]}))["ok"],false);
    assert_eq!(c.inspect(), before);
    c.apply(
        "radial",
        json!([{"command":"replace_program","program":fixture("radial")} ]),
    );
    check(&mut c, 4, 24, Some(32.));
    c.apply(
        "subdivide",
        json!([{"command":"replace_program","program":fixture("subdivision")} ]),
    );
    let smooth = check(&mut c, 1, 40, None);
    assert!(
        smooth["mesh"]["face_details"]
            .as_array()
            .unwrap()
            .iter()
            .all(|f| f["vertices"].as_array().unwrap().len() == 4)
    );
    c.apply(
        "move-support",
        json!([{"command":"set_parameters","values":{"cut":0.4}}]),
    );
    let before = c.inspect();
    assert_eq!(c.send(json!({"command":"apply","request_id":"invalid-cut","expected_revision":c.revision,"commands":[{"command":"set_parameters","values":{"cut":1.1}}]}))["ok"],false);
    assert_eq!(c.inspect(), before);
    let base = std::env::temp_dir().join(format!(
        "repeat-subdivide-{}-{reference}",
        std::process::id()
    ));
    let native = base.with_extension("json");
    let obj = base.with_extension("obj");
    c.ok(json!({"command":"save","path":native}));
    c.ok(json!({"command":"load","path":native,"expected_revision":c.revision}));
    assert_eq!(c.inspect(), before);
    c.apply(
        "recover",
        json!([{"command":"set_parameters","values":{"cut":0.45}}]),
    );
    let final_state = check(&mut c, 1, 40, None);
    c.ok(json!({"command":"export_obj","path":obj}));
    let mut imported = Client::new(reference);
    imported.ok(json!({"command":"import_obj","path":obj,"expected_revision":0}));
    let roundtrip = imported.inspect();
    assert_eq!(roundtrip["mesh"]["boundary_edges"], 0);
    assert_eq!(roundtrip["mesh"]["euler_characteristic"], 2);
    assert_eq!(signature(&final_state), signature(&roundtrip));
    std::fs::remove_file(native).unwrap();
    std::fs::remove_file(obj).unwrap();
}
#[test]
fn reference_repetition_subdivision_programs() {
    workflow(true);
}
#[test]
fn gpu_repetition_subdivision_programs() {
    workflow(false);
}
