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

fn program() -> Value {
    serde_json::from_str(include_str!(
        "../../../artifacts/composable-bracket/bracket-program.json"
    ))
    .unwrap()
}
fn verify(c: &mut Client, width: f64, spacing: f64, depth: f64) -> Value {
    let state = c.inspect();
    let m = &state["mesh"];
    let expected = width * 12.
        - 8. * depth
        - 4. * (4. * 0.375f64.powi(2) * (std::f64::consts::PI / 4.).sin()) * 2.
        + 3.;
    assert!((m["signed_volume"].as_f64().unwrap() - expected).abs() < 1e-4);
    assert_eq!(m["boundary_edges"], 0);
    assert_eq!(m["components"], 1);
    assert_eq!(m["euler_characteristic"], -6);
    assert!(
        c.ok(json!({"command":"intersections"}))["intersections"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    for x in [-spacing / 2., spacing / 2.] {
        for y in [-2., 2.] {
            assert!(
                c.ok(json!({"command":"ray_cast","origin":[x,y,4],"direction":[0,0,-1]}))["hit"]
                    .is_null()
            );
        }
    }
    let hit = c.ok(json!({"command":"ray_cast","origin":[0,0,4],"direction":[0,0,-1]}));
    assert!((hit["hit"]["point"][2].as_f64().unwrap() - (1. - depth)).abs() < 1e-5);
    let hit = c.ok(json!({"command":"ray_cast","origin":[width/2.-1.,0,4],"direction":[0,0,-1]}));
    assert!((hit["hit"]["point"][2].as_f64().unwrap() - 2.5).abs() < 1e-5);
    for role in [
        "pocket.operand.floor",
        "pocket.operand.wall_x",
        "pocket.edges.intersection",
        "hole_1.cut_surfaces",
        "hole_2.cut_surfaces",
        "hole_3.cut_surfaces",
        "hole_4.cut_surfaces",
    ] {
        assert!(
            !c.ok(json!({"command":"resolve","name":role}))["references"]
                .as_array()
                .unwrap()
                .is_empty(),
            "{role}"
        );
    }
    state
}
#[test]
fn gpu_composable_mounting_bracket_regenerates_preserves_names_and_exports() {
    let mut c = Client::new(false);
    let caps = c.ok(json!({"command":"capabilities"}));
    assert!(caps["adapter"].is_object());
    assert_ne!(caps["backend"], "explicit-reference");
    c.apply(
        "define",
        json!([{"command":"define_program","program":program()}]),
    );
    let original = verify(&mut c, 10., 6., 1.);
    let old =
        c.ok(json!({"command":"resolve","name":"pocket.operand.floor"}))["references"][0].clone();
    c.apply(
        "resize",
        json!([{"command":"set_parameters","values":{"width":12,"spacing":7.5,"depth":0.75}}]),
    );
    let changed = verify(&mut c, 12., 7.5, 0.75);
    assert_eq!(
        c.send(json!({"command":"check_ref","reference":old}))["ok"],
        false
    );
    for (i, values) in [json!({"radius":0}), json!({"radius":1}), json!({"depth":0})]
        .into_iter()
        .enumerate()
    {
        let rejected=c.send(json!({"command":"apply","request_id":format!("bad-{i}"),"expected_revision":c.revision,"commands":[{"command":"set_parameters","values":values}]}));
        assert_eq!(rejected["ok"], false);
        assert_eq!(c.inspect(), changed);
    }
    c.ok(json!({"command":"undo","expected_revision":c.revision}));
    assert_eq!(c.inspect()["mesh"], original["mesh"]);
    c.ok(json!({"command":"redo","expected_revision":c.revision}));
    assert_eq!(c.inspect()["mesh"], changed["mesh"]);
    let folder = std::env::temp_dir().join(format!("mesh-composable-{}", std::process::id()));
    std::fs::create_dir(&folder).unwrap();
    for (command, suffix) in [("save", "json"), ("export_obj", "obj"), ("view", "html")] {
        c.ok(json!({"command":command,"path":folder.join(format!("bracket.{suffix}"))}));
    }
    c.ok(
        json!({"command":"load","path":folder.join("bracket.json"),"expected_revision":c.revision}),
    );
    verify(&mut c, 12., 7.5, 0.75);
    c.apply(
        "reopen-edit",
        json!([{"command":"set_parameters","values":{"depth":1}}]),
    );
    verify(&mut c, 12., 7.5, 1.);
    let obj = std::fs::read_to_string(folder.join("bracket.obj")).unwrap();
    assert!(obj.lines().any(|l| l.starts_with("vn ")));
    let mut imported = Client::new(false);
    imported.ok(
        json!({"command":"import_obj","path":folder.join("bracket.obj"),"expected_revision":0}),
    );
    let mesh = imported.inspect()["mesh"].clone();
    assert_eq!(mesh["boundary_edges"], 0);
    assert_eq!(mesh["euler_characteristic"], -6);
    assert!(
        (mesh["signed_volume"].as_f64().unwrap()
            - changed["mesh"]["signed_volume"].as_f64().unwrap())
        .abs()
            < 1e-5
    );
    std::fs::remove_dir_all(folder).unwrap();
}
