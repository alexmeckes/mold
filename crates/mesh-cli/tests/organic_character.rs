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
fn organic_discovery_examples_and_derived_values_are_revision_guarded() {
    let mut c = Client::reference();
    for name in [
        "retopo_strip",
        "retopo_bridge",
        "retopo_patch",
        "remesh_triangles",
    ] {
        let description = c.success(json!({"command":"describe_operation","operation":name}));
        assert!(description["schemas"]["selection_operation"].is_object());
    }
    let schema = c.success(json!({"command":"schema"}));
    for name in [
        "paint_weights",
        "smooth_weights",
        "mirror_weights",
        "corrective_from_pose",
        "transport_detail",
        "reproject_detail",
        "inspect_remesh",
    ] {
        assert!(schema.to_string().contains(name), "{name}");
    }
    for row in include_str!("../../../docs/examples/organic-character.jsonl").lines() {
        c.success(serde_json::from_str(row).unwrap());
    }
    let before = c.success(json!({"command":"get_mesh"}));
    let history = c.success(json!({"command":"history"}));
    let count = before["mesh"]["vertices"].as_object().unwrap().len();
    let frame = json!({"translation":[0,0,0],"rotation":[[1,0,0],[0,1,0],[0,0,1]]});
    let bind=c.success(json!({"command":"character","expected_revision":2,"request":{"kind":"bind","bones":[{"name":"root","parent":null,"rest_local":frame},{"name":"joint","parent":0,"rest_local":frame}],"weights":vec![json!([{"bone":0,"weight":1}]);count]}}));
    let d = bind["result"]["definition"].clone();
    let painted=c.success(json!({"command":"character","expected_revision":2,"request":{"kind":"paint_weights","definition":d,"params":{"seeds":[0],"radius":0.01,"bone":1,"target_weight":0.75,"strength":1,"locked_bones":[],"normalization":"normalize_unlocked"}}}));
    assert_eq!(painted["executor"], "cpu-derived-character");
    let d = painted["result"]["definition"].clone();
    assert_eq!(
        d["weights"][0],
        json!([{"bone":0,"weight":0.25},{"bone":1,"weight":0.75}])
    );
    let mirrored=c.success(json!({"command":"character","expected_revision":2,"request":{"kind":"mirror_weights","definition":d,"params":{"pairs":[{"source":0,"target":1}],"bone_map":{"0":0,"1":1},"locked_bones":[],"normalization":"normalize_unlocked"}}}));
    let d = mirrored["result"]["definition"].clone();
    assert_eq!(d["weights"][0], d["weights"][1]);
    let smooth=c.success(json!({"command":"character","expected_revision":2,"request":{"kind":"smooth_weights","definition":d,"params":{"vertices":[1],"factor":0.5,"iterations":1,"locked_bones":[0],"normalization":"normalize_unlocked"}}}));
    let d = smooth["result"]["definition"].clone();
    assert_eq!(d["weights"][1][0]["weight"], 0.25);
    let posed=c.success(json!({"command":"character","expected_revision":2,"request":{"kind":"pose","definition":d,"pose":{}}}));
    let mut target = posed["result"]["deformed"]["positions"][0].clone();
    target[0] = json!(target[0].as_f64().unwrap() - 0.01);
    let corrected=c.success(json!({"command":"character","expected_revision":2,"request":{"kind":"corrective_from_pose","definition":d,"pose":{},"params":{"name":"test","targets":[{"vertex":0,"position":target}],"max_condition_number":2,"max_reconstruction_error":0.000001}}}));
    assert!(
        corrected["result"]["correction"]["max_reconstruction_error"]
            .as_f64()
            .unwrap()
            < 1e-6
    );
    assert!(corrected["result"]["correction"]["pose_report"].is_object());
    let h=c.success(json!({"command":"character_surface","expected_revision":2,"request":{"kind":"new_multires","levels":1}}))["result"]["hierarchy"].clone();
    let transport=c.success(json!({"command":"character_surface","expected_revision":2,"request":{"kind":"transport_detail","hierarchy":h}}));
    assert_eq!(transport["executor"], "cpu-derived-surface");
    assert_eq!(transport["result"]["hierarchy"], h);
    let error=c.send(json!({"command":"character_surface","expected_revision":1,"request":{"kind":"transport_detail","hierarchy":h}}));
    assert_eq!(error["ok"], false);
    assert_eq!(c.success(json!({"command":"get_mesh"})), before);
    assert_eq!(c.success(json!({"command":"history"})), history);
}
