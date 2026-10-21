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

#[test]
fn gpu_angled_duct_api_preserves_features_geometry_and_persistence() {
    let mut c = Client::new(false);
    let caps = c.ok(json!({"command":"capabilities"}));
    assert!(caps["adapter"].is_object());
    let schema = c.ok(json!({"command":"schema"}));
    for op in ["plane_cut", "face_feature", "fillet_edges"] {
        assert!(schema["contracts"][op].is_object());
    }
    let program: Value = serde_json::from_str(include_str!(
        "../../../artifacts/angled-modeling/duct-program.json"
    ))
    .unwrap();
    c.apply(
        "define",
        json!([{"command":"define_program","program":program}]),
    );
    let state = c.inspect();
    let m = &state["mesh"];
    assert_eq!(m["boundary_edges"], 0);
    assert_eq!(m["components"], 1);
    assert_eq!(m["euler_characteristic"], -4);
    // Independent integration of the sampled top roundover, minus faceted hole
    // frusta and L-notch, plus hollow duct less the flange overlap.
    let r = 0.25;
    let mut flange = 30. * 20. * (5. - r);
    for k in 0..2 {
        let t0 = f64::from(k) * std::f64::consts::FRAC_PI_4;
        let t1 = f64::from(k + 1) * std::f64::consts::FRAC_PI_4;
        let a0 = r * (1. - t0.sin());
        let a1 = r * (1. - t1.sin());
        let area = |a: f64| (30. - 2. * a) * (20. - 2. * a);
        flange +=
            r * (t0.cos() - t1.cos()) * (area(a0) + 4. * area((a0 + a1) * 0.5) + area(a1)) / 6.;
    }
    let hole = 2. * 1.25 / 3. * (1.875f64.powi(2) + 1.875 * 1.25 + 1.25f64.powi(2))
        + 2. * 1.25f64.powi(2) * 2.75;
    let notch = 15. - 2. * r * r * (1. - 2f64.sqrt() / 2.);
    let expected = flange - 2. * hole - 180. + 490. - 140. - notch;
    let volume = m["signed_volume"].as_f64().unwrap();
    assert!((volume - expected).abs() < 1e-3, "{volume} vs {expected}");
    for role in [
        "left.head.wall",
        "right.head.wall",
        "notch.operand.solid.outer_walls",
        "round.fillet_faces",
    ] {
        assert!(
            !c.ok(json!({"command":"resolve","name":role}))["references"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }
    let bad=c.send(json!({"command":"apply","request_id":"invalid_radius","expected_revision":c.revision,"commands":[{"command":"set_parameters","values":{"bore_radius":2.5}}]}));
    assert_eq!(bad["ok"], false);
    assert_eq!(c.inspect(), state);
    let out = std::env::temp_dir().join(format!("geometry-angled-{}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    c.ok(json!({"command":"save","path":out.join("document.json")}));
    c.ok(json!({"command":"load","path":out.join("document.json"),"expected_revision":c.revision}));
    assert_eq!(c.inspect(), state);
    c.apply(
        "lengthen",
        json!([{"command":"set_parameters","values":{"length":16}}]),
    );
    let after = c.inspect();
    assert!((after["mesh"]["signed_volume"].as_f64().unwrap() - volume - 28.).abs() < 1e-3);
    c.ok(json!({"command":"export_obj","path":out.join("duct.obj")}));
    c.ok(
        json!({"command":"import_obj","path":out.join("duct.obj"),"expected_revision":c.revision}),
    );
    let imported = c.inspect();
    assert_eq!(imported["mesh"]["boundary_edges"], 0);
    assert!((imported["mesh"]["signed_volume"].as_f64().unwrap() - volume - 28.).abs() < 1e-3);
}
