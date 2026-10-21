//! Boolean acceptance through the public default-GPU JSONL protocol only.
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

fn boolean_program(mode: &str, size: [f32; 3], offset: [f32; 3]) -> Value {
    json!({"version":1,"parameters":{},"steps":[{"name":"body","action":{"kind":"box","size":[2,2,2]}},{"name":"cut","action":{"kind":"boolean","mode":mode,"operand":{"kind":"box","size":size},"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":offset,"material":9}}]})
}
#[test]
fn gpu_boolean_pocket_cavity_union_intersection_native_obj_and_viewer() {
    for (name, mode, size, offset, volume) in [
        ("pocket", "difference", [1., 1., 2.], [0., 0., 1.], 7.),
        ("cavity", "difference", [1.; 3], [0.; 3], 7.),
        ("union", "union", [2.; 3], [1., 0., 0.], 12.),
        ("intersection", "intersection", [2.; 3], [1., 0., 0.], 4.),
    ] {
        let mut c = Client::new(false);
        let caps = c.ok(json!({"command":"capabilities"}));
        assert_ne!(caps["backend"], "explicit-reference");
        assert!(caps["adapter"].is_object());
        c.apply(
            "define",
            json!([{"command":"define_program","program":boolean_program(mode,size,offset)}]),
        );
        let before = c.inspect();
        let m = &before["mesh"];
        assert_eq!(m["boundary_edges"], 0);
        assert!((m["signed_volume"].as_f64().unwrap() - volume).abs() < 1e-6);
        assert!(
            c.ok(json!({"command":"intersections"}))["intersections"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        if mode == "difference" {
            let cut = c.ok(json!({"command":"resolve","name":"cut.cut_surfaces"}));
            assert!(!cut["references"].as_array().unwrap().is_empty());
            assert!(
                m["face_details"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|f| f["material"] == 9)
            );
        }
        let folder =
            std::env::temp_dir().join(format!("mesh-boolean-{}-{name}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        for (command, suffix) in [("save", "json"), ("export_obj", "obj"), ("view", "html")] {
            c.ok(json!({"command":command,"path":folder.join(format!("result.{suffix}"))}));
        }
        c.ok(json!({"command":"load","path":folder.join("result.json"),"expected_revision":c.revision}));
        assert_eq!(c.inspect(), before);
        let obj = std::fs::read_to_string(folder.join("result.obj")).unwrap();
        assert!(obj.lines().any(|l| l.starts_with("vn ")));
        assert!(obj.lines().any(|l| l.starts_with("f ")));
        let html = std::fs::read_to_string(folder.join("result.html")).unwrap();
        assert!(html.contains("corner_normals"));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
