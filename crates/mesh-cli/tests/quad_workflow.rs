//! Quad enclosure acceptance through the public JSONL protocol only.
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
        "../../../artifacts/quad-enclosure/enclosure-program.json"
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

fn verify(c: &mut Client, inset: f64, depth: f64, bevel: f64) -> Value {
    let state = c.inspect();
    let m = &state["mesh"];
    assert_eq!(m["boundary_edges"], 0);
    assert_eq!(m["components"], 1);
    assert_eq!(m["euler_characteristic"], 2);
    let expected = 72. - (6. - 2. * inset) * (4. - 2. * inset) * depth - bevel * bevel * 10.
        + 4. * bevel.powi(3) / 3.;
    assert!(
        (m["signed_volume"].as_f64().unwrap() - expected).abs() < 2e-4,
        "{m}"
    );
    let faces = m["face_details"].as_array().unwrap();
    assert_eq!(faces.iter().filter(|f| f["material"] == 2).count(), 1);
    assert_eq!(faces.iter().filter(|f| f["material"] == 1).count(), 4);
    assert!(
        faces
            .iter()
            .filter(|f| f["vertices"].as_array().unwrap().len() == 4)
            .count()
            >= 16
    );
    let cut = c.ok(json!({"command":"resolve","name":"support.edges.cut_edges"}));
    assert_eq!(cut["references"].as_array().unwrap().len(), 4);
    let queried=c.ok(json!({"command":"query","query":{"kind":"edge_loop","edge":cut["references"][0]["entity"]["id"]}}));
    assert_eq!(queried["selection"]["edges"].as_array().unwrap().len(), 4);
    assert_eq!(faces.iter().filter(|f| f["shading"] == "smooth").count(), 1);
    let ray = c.ok(json!({"command":"ray_cast","origin":[0,0,3],"direction":[0,0,-1]}));
    assert!(!ray["hit"].is_null(), "ray result {ray}, mesh {m}");
    assert!((ray["hit"]["point"][2].as_f64().unwrap() - (1.5 - depth)).abs() < 1e-5);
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
        json!([{"command":"define_program","program":program()}]),
    );
    verify(&mut c, 0.3, 0.6, 0.1);
    let old = c.ok(json!({"command":"resolve","name":"cavity.top"}))["references"][0].clone();
    c.apply("resize",json!([{"command":"set_parameters","values":{"cut":0.45,"slide":0.15,"inset":0.35,"depth":0.7,"bevel":0.12}}]));
    let final_state = verify(&mut c, 0.35, 0.7, 0.12);
    assert_eq!(
        c.send(json!({"command":"check_ref","reference":old}))["ok"],
        false
    );
    for (id, values) in [
        ("bad-factor", json!({"slide":1.1})),
        ("bad-width", json!({"bevel":3})),
    ] {
        let before = c.inspect();
        assert_eq!(c.send(json!({"command":"apply","request_id":id,"expected_revision":c.revision,"commands":[{"command":"set_parameters","values":values}]}))["ok"],false);
        assert_eq!(c.inspect(), before);
    }
    c.ok(json!({"command":"undo","expected_revision":c.revision}));
    verify(&mut c, 0.3, 0.6, 0.1);
    c.ok(json!({"command":"redo","expected_revision":c.revision}));
    let redone = verify(&mut c, 0.35, 0.7, 0.12);
    assert_eq!(redone["mesh"], final_state["mesh"]);
    let base =
        std::env::temp_dir().join(format!("quad-enclosure-{}-{reference}", std::process::id()));
    let native = base.with_extension("json");
    let obj = base.with_extension("obj");
    c.ok(json!({"command":"save","path":native}));
    let saved = c.inspect();
    c.ok(json!({"command":"load","path":native,"expected_revision":c.revision}));
    assert_eq!(c.inspect(), saved);
    c.apply(
        "recover",
        json!([{"command":"set_parameters","values":{"slide":0.2}}]),
    );
    let state = verify(&mut c, 0.35, 0.7, 0.12);
    c.ok(json!({"command":"export_obj","path":obj}));
    let text = std::fs::read_to_string(&obj).unwrap();
    assert!(text.lines().any(|line| line.starts_with("vn ")));
    let mut imported = Client::new(reference);
    imported.ok(json!({"command":"import_obj","path":obj,"expected_revision":0}));
    let round = imported.inspect();
    assert_eq!(signature(&state), signature(&round));
    assert_eq!(round["mesh"]["boundary_edges"], 0);
    assert_eq!(round["mesh"]["euler_characteristic"], 2);
    std::fs::remove_file(native).unwrap();
    std::fs::remove_file(obj).unwrap();
}
#[test]
fn reference_quad_enclosure_loop_slide_inset_chamfer_recovery() {
    workflow(true);
}
#[test]
fn gpu_quad_enclosure_loop_slide_inset_chamfer_recovery() {
    workflow(false);
}
#[test]
fn explicit_nonplanar_quad_requires_diagonal_and_exports_two_triangles() {
    for reference in [true, false] {
        let mut c = Client::new(reference);
        c.apply("plane",json!([{"command":"operation","operation":{"kind":"primitive","parameters":{"kind":"plane","size":[2,2]}}}]));
        let state = c.inspect();
        let face = state["mesh"]["face_details"][0]["id"].clone();
        let vertex = state["mesh"]["face_details"][0]["vertices"][0].clone();
        let transform = json!({"command":"operation","operation":{"kind":"transform","parameters":{"vertices":[vertex],"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0.4]}}});
        let bad=c.send(json!({"command":"apply","request_id":"undeclared-warp","expected_revision":c.revision,"commands":[transform.clone()]}));
        assert_eq!(bad["ok"], false);
        assert_eq!(c.inspect(), state);
        c.apply("declared-warp",json!([{"command":"operation","operation":{"kind":"set_quad_diagonal","parameters":{"faces":[face],"diagonal":"zero_two"}}},transform]));
        let warped = c.inspect();
        assert_eq!(
            warped["mesh"]["face_details"][0]["quad_diagonal"],
            "zero_two"
        );
        assert_eq!(warped["mesh"]["triangles"], 2);
        let obj = std::env::temp_dir().join(format!(
            "explicit-quad-{}-{reference}.obj",
            std::process::id()
        ));
        c.ok(json!({"command":"export_obj","path":obj}));
        let text = std::fs::read_to_string(&obj).unwrap();
        assert_eq!(
            text.lines().filter(|line| line.starts_with("f ")).count(),
            2
        );
        assert!(text.lines().any(|line| line.starts_with("vn ")));
        std::fs::remove_file(obj).unwrap();
    }
}
