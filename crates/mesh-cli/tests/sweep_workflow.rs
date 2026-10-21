//! Swept hollow tube acceptance through the public JSONL protocol only.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};
const N: usize = 12;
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
fn program() -> Value {
    serde_json::from_str(include_str!(
        "../../../artifacts/bent-hollow-tube/tube-program.json"
    ))
    .unwrap()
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

fn verify(c: &mut Client, outer: f64, bore: f64, straight: bool) -> Value {
    let state = c.inspect();
    let m = &state["mesh"];
    assert_eq!(m["boundary_edges"], 0);
    assert_eq!(m["components"], 1);
    assert_eq!(m["euler_characteristic"], 0);
    assert!(m["signed_volume"].as_f64().unwrap() > 0.);
    if straight {
        let expected = N as f64 / 2.
            * (2. * std::f64::consts::PI / N as f64).sin()
            * (outer * outer - bore * bore)
            * 7.;
        assert!((m["signed_volume"].as_f64().unwrap() - expected).abs() < 2e-4);
    }
    let faces = m["face_details"].as_array().unwrap();
    for material in [1, 2] {
        assert_eq!(
            faces.iter().filter(|f| f["material"] == material).count(),
            4 * N
        );
    }
    assert!(
        c.ok(json!({"command":"intersections"}))["intersections"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    // Along the initial straight segment the bisector-frame blend stays outside this interior sample.
    let near = c.ok(json!({"command":"nearest","point":[0,0,1]}));
    let distance = near["hit"]["distance"].as_f64().unwrap();
    if straight {
        assert!((distance - bore * (std::f64::consts::PI / N as f64).cos()).abs() < 1e-5);
    } else {
        assert!(distance > 0.85 * bore && distance < 1.01 * bore, "{near}");
    }
    let face = faces
        .iter()
        .find(|f| f["id"] == near["hit"]["face"])
        .unwrap();
    assert_eq!(face["material"], 2);
    // A ray from inside the entry bore pointing out through the annular start cap must miss.
    assert!(
        c.ok(json!({"command":"ray_cast","origin":[0,0,0.1],"direction":[0,0,-1]}))["hit"]
            .is_null()
    );
    assert!(
        m["edge_details"]
            .as_object()
            .unwrap()
            .values()
            .any(|e| e["seam"] == true)
    );
    state
}
fn workflow(reference: bool) {
    let mut c = Client::new(reference);
    c.apply(
        "define",
        json!([{"command":"define_program","program":program()}]),
    );
    verify(&mut c, 1., 0.65, true);
    let old =
        c.ok(json!({"command":"resolve","name":"tube.hole_walls.bore"}))["references"][0].clone();
    c.apply("bend",json!([{"command":"set_parameters","values":{"bend":3,"outer_radius":1.1,"bore_radius":0.7}}]));
    verify(&mut c, 1.1, 0.7, false);
    assert_eq!(
        c.send(json!({"command":"check_ref","reference":old}))["ok"],
        false
    );
    for (id, values) in [
        ("bad-wall", json!({"bore_radius":1.2})),
        ("zero-segment", json!({"length":0})),
        ("reverse", json!({"bend":0,"endpoint_z":-1})),
    ] {
        let before = c.inspect();
        let r=c.send(json!({"command":"apply","request_id":id,"expected_revision":c.revision,"commands":[{"command":"set_parameters","values":values}]}));
        assert_eq!(r["ok"], false, "{r}");
        assert_eq!(r["diagnostic"]["code"], "program_failed");
        assert_eq!(c.inspect(), before);
    }
    c.apply(
        "recover-twist",
        json!([{"command":"set_parameters","values":{"bore_radius":0.72,"twist":20}}]),
    );
    verify(&mut c, 1.1, 0.72, false);
    let base = std::env::temp_dir().join(format!("sweep-{}-{reference}", std::process::id()));
    let native = base.with_extension("json");
    let obj = base.with_extension("obj");
    c.ok(json!({"command":"save","path":native}));
    let saved = c.inspect();
    c.ok(json!({"command":"load","path":native,"expected_revision":c.revision}));
    assert_eq!(c.inspect(), saved);
    c.apply(
        "after-load",
        json!([{"command":"set_parameters","values":{"twist":10}}]),
    );
    let state = verify(&mut c, 1.1, 0.72, false);
    c.ok(json!({"command":"export_obj","path":obj}));
    let mut imported = Client::new(reference);
    imported.ok(json!({"command":"import_obj","path":obj,"expected_revision":0}));
    let roundtrip = verify(&mut imported, 1.1, 0.72, false);
    assert_eq!(signature(&state), signature(&roundtrip));
    std::fs::remove_file(native).unwrap();
    std::fs::remove_file(obj).unwrap();
}
#[test]
fn reference_straight_bent_twisted_recovery_persistence_and_obj() {
    workflow(true);
}
#[test]
fn gpu_straight_bent_twisted_recovery_persistence_and_obj() {
    workflow(false);
}
