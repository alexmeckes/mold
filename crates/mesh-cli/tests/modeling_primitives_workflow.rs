//! New modeling primitive acceptance through the public default-GPU JSONL protocol only.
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

fn fixture(name: &str) -> Value {
    serde_json::from_str(
        &std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
                "../../artifacts/modeling-primitives/{name}-program.json"
            )),
        )
        .unwrap(),
    )
    .unwrap()
}
fn expected(w: f64, h: f64, wall: f64, floor: f64) -> f64 {
    let pi = std::f64::consts::PI;
    let area = w * 6. - 2.;
    let perimeter = 2. * w + 4. + 4. * 2f64.sqrt();
    let inner = area - perimeter * wall + (8. * (pi / 8.).tan()) * wall * wall;
    area * h - inner * (h - floor) + 2. * (1.3 - floor) + 6. * floor
}
fn verify(c: &mut Client, w: f64, h: f64, wall: f64, floor: f64) -> Value {
    let s = c.inspect();
    let m = &s["mesh"];
    assert_eq!(m["components"], 1);
    assert_eq!(m["boundary_edges"], 0);
    assert_eq!(m["euler_characteristic"], -2);
    let got = m["signed_volume"].as_f64().unwrap();
    assert!(
        (got - expected(w, h, wall, floor)).abs() < 2e-4,
        "volume {got} vs {}",
        expected(w, h, wall, floor)
    );
    for x in [-(w / 2. + 1.), w / 2. + 1.] {
        assert!(
            c.ok(json!({"command":"ray_cast","origin":[x,0,10],"direction":[0,0,-1]}))["hit"]
                .is_null()
        );
    }
    let hit = c.ok(json!({"command":"ray_cast","origin":[0,0,10],"direction":[0,0,-1]}));
    assert!((hit["hit"]["point"][2].as_f64().unwrap() - floor).abs() < 1e-5);
    let hit = c.ok(json!({"command":"ray_cast","origin":[0,0,1.5],"direction":[0,1,0]}));
    assert!((hit["hit"]["point"][1].as_f64().unwrap() - (3. - wall)).abs() < 1e-5);
    for x in [-3, 3] {
        let hit = c.ok(json!({"command":"ray_cast","origin":[x,0,10],"direction":[0,0,-1]}));
        assert!((hit["hit"]["point"][2].as_f64().unwrap() - 1.3).abs() < 1e-5);
    }
    for name in [
        "cavity.operand.rise.bottom",
        "cavity.operand.rise.outer_walls",
        "walls.operand.rise.top",
        "base.hole_walls.left_slot",
        "base.hole_walls.right_slot",
    ] {
        assert!(
            !c.ok(json!({"command":"resolve","name":name}))["references"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }
    s
}
#[test]
fn gpu_rounded_enclosure_resizes_rejects_invalid_thickness_and_exports() {
    let mut c = Client::new(false);
    let caps = c.ok(json!({"command":"capabilities"}));
    assert!(caps["adapter"].is_object());
    assert!(caps["modeling_primitives"].is_object());
    c.apply(
        "define",
        json!([{"command":"define_program","program":fixture("enclosure")} ]),
    );
    let original = verify(&mut c, 10., 3., 0.5, 0.5);
    let stale =
        c.ok(json!({"command":"resolve","name":"cavity.operand.rise.bottom"}))["references"][0]
            .clone();
    c.apply("resize",json!([{"command":"set_parameters","values":{"width":11,"height":3.5,"wall":0.6,"floor":0.6}}]));
    let updated = verify(&mut c, 11., 3.5, 0.6, 0.6);
    assert_eq!(
        c.send(json!({"command":"check_ref","reference":stale}))["ok"],
        false
    );
    for (i, v) in [0., 3.].into_iter().enumerate() {
        assert_eq!(c.send(json!({"command":"apply","request_id":format!("bad{i}"),"expected_revision":c.revision,"commands":[{"command":"set_parameters","values":{"wall":v}}]}))["ok"],false);
        assert_eq!(c.inspect(), updated);
    }
    c.ok(json!({"command":"undo","expected_revision":c.revision}));
    assert_eq!(c.inspect()["mesh"], original["mesh"]);
    c.ok(json!({"command":"redo","expected_revision":c.revision}));
    assert_eq!(c.inspect()["mesh"], updated["mesh"]);
    let out = std::env::temp_dir().join(format!("geometry-new-primitives-{}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    let native = out.join("enclosure.json");
    c.ok(json!({"command":"save","path":native}));
    let before = c.inspect();
    c.ok(json!({"command":"load","path":native,"expected_revision":c.revision}));
    assert_eq!(c.inspect(), before);
    c.apply(
        "reopened",
        json!([{"command":"set_parameters","values":{"height":3.25}}]),
    );
    let final_state = verify(&mut c, 11., 3.25, 0.6, 0.6);
    let obj = out.join("enclosure.obj");
    c.ok(json!({"command":"export_obj","path":obj}));
    c.ok(json!({"command":"view","path":out.join("enclosure.html")}));
    c.ok(json!({"command":"import_obj","path":obj,"expected_revision":c.revision}));
    let imported = c.inspect();
    assert_eq!(imported["mesh"]["boundary_edges"], 0);
    assert_eq!(imported["mesh"]["euler_characteristic"], -2);
    assert!(
        (imported["mesh"]["signed_volume"].as_f64().unwrap()
            - final_state["mesh"]["signed_volume"].as_f64().unwrap())
        .abs()
            < 1e-5
    );
}
#[test]
fn gpu_gasket_chamfer_and_deformation_programs_publish() {
    for name in ["cup", "gasket", "chamfer", "deform"] {
        let mut c = Client::new(false);
        c.apply(
            "define",
            json!([{"command":"define_program","program":fixture(name)}]),
        );
        let s = c.inspect();
        assert_eq!(s["mesh"]["boundary_edges"], 0);
        assert_eq!(s["mesh"]["components"], 1);
        assert_eq!(
            s["mesh"]["euler_characteristic"],
            if name == "gasket" { 0 } else { 2 }
        );
        assert!(s["mesh"]["signed_volume"].as_f64().unwrap() > 0.);
    }
}
