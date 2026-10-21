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
                "../../artifacts/mechanical-modeling/{name}-program.json"
            )),
        )
        .unwrap(),
    )
    .unwrap()
}
#[test]
fn schemas_cover_advertised_operations_and_parameterized_input() {
    let mut c = Client::new(true);
    let caps = c.ok(json!({"command":"capabilities"}));
    let s = c.ok(json!({"command":"schema"}));
    assert!(s["schemas"]["request"]["oneOf"].is_array());
    for op in caps["operations"].as_array().unwrap() {
        assert!(s["contracts"][op.as_str().unwrap()].is_object(), "{op}");
    }
    assert_eq!(c.send(json!({"command":"schema","unknown":1}))["ok"], false);
}
#[test]
fn gpu_mechanical_parts_preserve_named_features_and_export_native_obj() {
    for name in ["enclosure", "lid"] {
        let mut c = Client::new(false);
        assert!(c.ok(json!({"command":"capabilities"}))["adapter"].is_object());
        c.apply(
            "define",
            json!([{"command":"define_program","program":fixture(name)}]),
        );
        let state = c.inspect();
        let m = &state["mesh"];
        assert_eq!(m["boundary_edges"], 0);
        assert_eq!(m["components"], 1);
        assert_eq!(
            m["euler_characteristic"],
            if name == "enclosure" { 2 } else { -2 }
        );
        let r: f64 = if name == "enclosure" { 0.25 } else { 0.125 };
        let (x, y, z) = (
            10. - 2. * r,
            6. - 2. * r,
            (if name == "enclosure" { 3. } else { 0.5 }) - 2. * r,
        );
        let rounded = x * y * z
            + 2. * r * (x * y + x * z + y * z)
            + 2. * 2f64.sqrt() * r * r * (x + y + z)
            + 8. * r.powi(3) * (0.25 + 2f64.sqrt() / 12.);
        let expected = if name == "enclosure" {
            rounded - 9. * 5. * 2.5 + 4. * 2f64.sqrt() * (0.25 * 2.375 - 0.0625 * 2.125)
        } else {
            rounded + (8.75 * 4.75 - 8. * 4.) * 0.25
                - 4. * 2f64.sqrt() * (0.0625 * 0.5 + 0.1875 * 0.125)
        };
        assert!((m["signed_volume"].as_f64().unwrap() - expected).abs() < 3e-4);
        let role = if name == "enclosure" {
            "left_boss.bore.wall"
        } else {
            "left_counterbore.head.wall"
        };
        assert!(
            !c.ok(json!({"command":"resolve","name":role}))["references"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert_eq!(c.send(json!({"command":"apply","expected_revision":c.revision,"request_id":"bad","commands":[{"command":"set_parameters","values":{"bore_radius":0.5}}]}))["ok"],false);
        assert_eq!(c.inspect(), state);
        let out =
            std::env::temp_dir().join(format!("geometry-mechanical-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&out).unwrap();
        c.ok(json!({"command":"save","path":out.join("document.json")}));
        c.ok(json!({"command":"load","path":out.join("document.json"),"expected_revision":c.revision}));
        assert_eq!(c.inspect(), state);
        c.ok(json!({"command":"export_obj","path":out.join("document.obj")}));
        c.ok(json!({"command":"import_obj","path":out.join("document.obj"),"expected_revision":c.revision}));
        let imported = c.inspect();
        assert_eq!(imported["mesh"]["boundary_edges"], 0);
        assert_eq!(
            imported["mesh"]["euler_characteristic"],
            m["euler_characteristic"]
        );
        assert!((imported["mesh"]["signed_volume"].as_f64().unwrap() - expected).abs() < 3e-4);
    }
}
