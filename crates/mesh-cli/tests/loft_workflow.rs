//! Hollow loft acceptance through the public JSONL protocol only.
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
fn program() -> Value {
    serde_json::from_str(include_str!(
        "../../../artifacts/loft-duct/duct-program.json"
    ))
    .unwrap()
}
fn verify(c: &mut Client, straight: bool) -> Value {
    let state = c.inspect();
    let m = &state["mesh"];
    assert_eq!(m["components"], 1);
    assert_eq!(m["boundary_edges"], 0);
    assert_eq!(m["euler_characteristic"], 0);
    assert!(m["signed_volume"].as_f64().unwrap() > 0.);
    if straight {
        assert!((m["signed_volume"].as_f64().unwrap() - 14.2725).abs() < 2e-4);
    }
    let faces = m["face_details"].as_array().unwrap();
    for material in [1, 2] {
        assert_eq!(
            faces.iter().filter(|f| f["material"] == material).count(),
            8
        );
    }
    assert!(
        c.ok(json!({"command":"intersections"}))["intersections"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(
        c.ok(json!({"command":"ray_cast","origin":[0,0,0.1],"direction":[0,0,-1]}))["hit"]
            .is_null()
    );
    let near = c.ok(json!({"command":"nearest","point":[0,0,1]}));
    assert!(near["hit"]["distance"].as_f64().unwrap() > 0.4);
    let face = faces
        .iter()
        .find(|f| f["id"] == near["hit"]["face"])
        .unwrap();
    assert_eq!(face["material"], 2);
    state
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
fn workflow(reference: bool) {
    let mut c = Client::new(reference);
    c.apply(
        "define-loft",
        json!([{"command":"define_program","program":program()}]),
    );
    verify(&mut c, true);
    let old =
        c.ok(json!({"command":"resolve","name":"duct.hole_walls.bore"}))["references"][0].clone();
    let a = 20f64.to_radians();
    let b = 35f64.to_radians();
    let t = 15f64.to_radians();
    c.apply("bend-and-taper",json!([{"command":"set_parameters","values":{"bend":2,"outlet_scale":0.65,"mid_u_x":a.cos(),"mid_u_y":0,"mid_u_z":-a.sin(),"end_u_x":b.cos()*t.cos(),"end_u_y":t.sin(),"end_u_z":-b.sin()*t.cos(),"end_v_x":-b.cos()*t.sin(),"end_v_y":t.cos(),"end_v_z":b.sin()*t.sin()}}]));
    let bent = verify(&mut c, false);
    assert_eq!(
        c.send(json!({"command":"check_ref","reference":old}))["ok"],
        false
    );
    c.ok(json!({"command":"undo","expected_revision":c.revision}));
    verify(&mut c, true);
    c.ok(json!({"command":"redo","expected_revision":c.revision}));
    verify(&mut c, false);
    for (id, values) in [
        ("bad-frame", json!({"end_u_x":2})),
        ("bad-hole", json!({"entry_bore":2.2})),
        ("coincident-sections", json!({"bend":0,"end_z":3})),
    ] {
        let before = c.inspect();
        let r=c.send(json!({"command":"apply","request_id":id,"expected_revision":c.revision,"commands":[{"command":"set_parameters","values":values}]}));
        assert_eq!(r["ok"], false, "{r}");
        assert_eq!(r["diagnostic"]["code"], "program_failed");
        assert_eq!(c.inspect(), before);
    }
    let base = std::env::temp_dir().join(format!("loft-duct-{}-{reference}", std::process::id()));
    let native = base.with_extension("json");
    let obj = base.with_extension("obj");
    c.ok(json!({"command":"save","path":native}));
    let saved = c.inspect();
    c.ok(json!({"command":"load","path":native,"expected_revision":c.revision}));
    assert_eq!(c.inspect(), saved);
    c.apply(
        "loaded-regeneration",
        json!([{"command":"set_parameters","values":{"outlet_scale":0.7}}]),
    );
    let state = verify(&mut c, false);
    assert_ne!(
        state["mesh"]["signed_volume"],
        bent["mesh"]["signed_volume"]
    );
    c.ok(json!({"command":"export_obj","path":obj}));
    let mut imported = Client::new(reference);
    imported.ok(json!({"command":"import_obj","path":obj,"expected_revision":0}));
    let roundtrip = imported.inspect();
    assert_eq!(roundtrip["mesh"]["boundary_edges"], 0);
    assert_eq!(roundtrip["mesh"]["euler_characteristic"], 0);
    assert_eq!(signature(&state), signature(&roundtrip));
    std::fs::remove_file(native).unwrap();
    std::fs::remove_file(obj).unwrap();
}
#[test]
fn reference_hollow_loft_parameters_rejection_history_native_and_obj() {
    workflow(true);
}
#[test]
fn gpu_hollow_loft_parameters_rejection_history_native_and_obj() {
    workflow(false);
}
