//! End-to-end program protocol tests. Numeric entity IDs are resolved from CLI output.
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
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_mesh-cli"));
        cmd.arg("run");
        if reference {
            cmd.arg("--reference");
        }
        let mut child = cmd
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
            && let Some(rev) = r["result"]["current_revision"]
                .as_u64()
                .or_else(|| r["result"]["revision"].as_u64())
        {
            self.revision = rev;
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
fn parameter(name: &str) -> Value {
    json!({"parameter":name})
}
fn target(source: Value, kind: &str, count: usize) -> Value {
    json!({"source":source,"entity_kind":kind,"min_count":count,"max_count":count})
}
fn edit(name: &str, source: Value, kind: &str, count: usize, operation: Value) -> Value {
    json!({"name":name,"action":{"kind":"edit","target":target(source,kind,count),"operation":operation}})
}
fn output(step: &str, role: &str) -> Value {
    json!({"kind":"output","step":step,"role":role})
}
fn enclosure() -> Value {
    json!({"version":1,"parameters":{"width":{"value":4,"min":3,"max":6},"wall":{"value":0.25,"min":0.1,"max":3.5},"depth":{"value":1.25,"min":0.2,"max":1.7},"bevel":{"value":0.1,"min":0.05,"max":0.2}},"steps":[
 {"name":"body","action":{"kind":"box","size":[parameter("width"),3,2]}},
 edit("opening",json!({"kind":"query","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.999}}),"face",1,json!({"kind":"inset","distance":parameter("wall")})),
 edit("cavity",output("opening","cap"),"face",1,json!({"kind":"extrude","offset":[0,0,{"parameter":"depth","scale":-1}]})),
 edit("bottom_ring",json!({"kind":"face_edges","query":{"kind":"normal","direction":[0,0,-1],"min_dot":0.999}}),"edge",4,json!({"kind":"bevel_edges","width":parameter("bevel")})),
 edit("floor_material",output("cavity","cap"),"face",1,json!({"kind":"set_material","material":2})),
 edit("bevel_material",output("bottom_ring","bevel_faces"),"face",4,json!({"kind":"set_material","material":1}))]})
}
fn volume(width: f64, wall: f64, depth: f64) -> f64 {
    width * 3. * 2. - (width - 2. * wall) * (3. - 2. * wall) * depth - 0.1f64.powi(2) * (width + 3.)
        + 4. * 0.1f64.powi(3) / 3.
}
fn assert_enclosure(c: &mut Client, width: f64, wall: f64, depth: f64) -> Value {
    let state = c.inspect();
    let mesh = &state["mesh"];
    assert!((mesh["bounds"]["max"][0].as_f64().unwrap() - width / 2.).abs() < 1e-5);
    assert!(
        (mesh["signed_volume"].as_f64().unwrap() - volume(width, wall, depth)).abs() < 1e-4,
        "{mesh}"
    );
    assert_eq!(mesh["boundary_edges"], 0);
    let floor = c.ok(json!({"command":"resolve","name":"cavity.cap"}))["references"][0].clone();
    let floor_id = floor["entity"]["id"].clone();
    assert_eq!(
        mesh["face_details"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["id"] == floor_id)
            .unwrap()["material"],
        2
    );
    assert_eq!(
        mesh["face_details"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["material"] == 1)
            .count(),
        4
    );
    let ray = c.ok(json!({"command":"ray_cast","origin":[0,0,3],"direction":[0,0,-1]}));
    assert!((ray["hit"]["point"][2].as_f64().unwrap() - (1. - depth)).abs() < 1e-5);
    floor
}
#[test]
fn reference_program_edits_atomic_failure_preview_save_and_second_shape() {
    let mut c = Client::new(true);
    c.apply(
        "define",
        json!([{"command":"define_program","program":enclosure()}]),
    );
    let old = assert_enclosure(&mut c, 4., 0.25, 1.25);
    c.apply(
        "dimensions",
        json!([{"command":"set_parameters","values":{"width":5,"depth":1.4,"wall":0.35}}]),
    );
    let new = assert_enclosure(&mut c, 5., 0.35, 1.4);
    assert_ne!(old["entity"]["id"], new["entity"]["id"]);
    assert_eq!(
        c.send(json!({"command":"check_ref","reference":old}))["ok"],
        false
    );
    let before = c.inspect();
    let bad=c.send(json!({"command":"apply","request_id":"bad-wall","expected_revision":c.revision,"commands":[{"command":"set_parameters","values":{"wall":3}}]}));
    assert_eq!(bad["ok"], false);
    assert_eq!(c.inspect(), before);
    c.apply(
        "recover",
        json!([{"command":"set_parameters","values":{"wall":0.3}}]),
    );
    assert_enclosure(&mut c, 5., 0.3, 1.4);
    let path = std::env::temp_dir().join(format!("program-cli-{}.json", std::process::id()));
    c.ok(json!({"command":"save","path":path}));
    c.ok(json!({"command":"load","path":path,"expected_revision":c.revision}));
    std::fs::remove_file(path).unwrap();
    c.apply(
        "after-reopen",
        json!([{"command":"set_parameters","values":{"width":4.5}}]),
    );
    assert_enclosure(&mut c, 4.5, 0.3, 1.4);
    let before = c.inspect();
    let prepared=c.ok(json!({"command":"prepare","request_id":"preview-depth","expected_revision":c.revision,"commands":[{"command":"set_parameters","values":{"depth":1.3}}]}));
    assert_eq!(c.inspect(), before);
    c.ok(json!({"command":"commit","token":prepared["token"]}));
    assert_enclosure(&mut c, 4.5, 0.3, 1.3);
    let plane = json!({"version":1,"parameters":{"span":{"value":3,"min":1,"max":5}},"steps":[{"name":"surface","action":{"kind":"plane","size":[parameter("span"),2]}},edit("coat",output("surface","faces"),"face",1,json!({"kind":"set_material","material":3}))]});
    c.apply(
        "replace-plane",
        json!([{"command":"replace_program","program":plane}]),
    );
    c.apply(
        "plane-span",
        json!([{"command":"set_parameters","values":{"span":4}}]),
    );
    let mesh = c.inspect();
    assert_eq!(mesh["mesh"]["faces"], 1);
    assert_eq!(mesh["mesh"]["face_details"][0]["material"], 3);
    assert_eq!(mesh["mesh"]["bounds"]["max"][0], 2.0);
}
#[test]
fn actual_gpu_program_regeneration_preserves_named_intent() {
    let mut c = Client::new(false);
    c.apply(
        "gpu-define",
        json!([{"command":"define_program","program":enclosure()}]),
    );
    assert_enclosure(&mut c, 4., 0.25, 1.25);
    c.apply(
        "gpu-regenerate",
        json!([{"command":"set_parameters","values":{"width":5,"depth":1.4,"wall":0.35}}]),
    );
    assert_enclosure(&mut c, 5., 0.35, 1.4);
}
