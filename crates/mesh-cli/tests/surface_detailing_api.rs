//! Curved detailing through public GPU/reference JSONL programs.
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
}
impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn target(step: &str, role: &str, count: u64) -> Value {
    json!({"source":{"kind":"output","step":step,"role":role},"entity_kind":"face","min_count":count,"max_count":count})
}
fn vertices(material: u32, count: u64) -> Value {
    json!({"source":{"kind":"face_vertices","query":{"kind":"material","material":material}},"entity_kind":"vertex","min_count":count,"max_count":count})
}
fn edit(name: &str, t: Value, op: Value) -> Value {
    json!({"name":name,"action":{"kind":"edit","target":t,"operation":op}})
}
fn program() -> Value {
    let controls: Vec<_> = (0..8)
        .map(|i| {
            let x = if i & 1 == 0 { -1. } else { 1. };
            let y = if i & 2 == 0 { -1. } else { 1. };
            let z = if i & 4 == 0 { -1. } else { 1. };
            [x, y, z + 0.1 * x * y]
        })
        .collect();
    json!({"version":1,"parameters":{"height":{"value":0.03,"min":0.01,"max":0.1},"width":{"value":1,"min":0.8,"max":1.2}},"steps":[
        {"name":"sheet","action":{"kind":"game_surface","surface":{"kind":"grid","size":[2,2],"divisions":[2,2]},"origin":[0,0,0],"material":2}},
        edit("paint",target("sheet","faces",4),json!({"kind":"game","edit":{"kind":"set_colors","rgba":[0.2,0.3,0.4,1]}})),
        edit("uv1",target("sheet","faces",4),json!({"kind":"game","edit":{"kind":"project_uv","channel":1,"projection":{"kind":"planar","origin":[0,0,0],"u":[1,0,0],"v":[0,1,0]}}})),
        edit("curve",vertices(2,9),json!({"kind":"deform","deformation":{"kind":"lattice","min":[-1,-1,-1],"max":[1,1,1],"resolution":[2,2,2],"control_points":controls,"outside":"reject"}})),
        edit("panel",target("sheet","faces",4),json!({"kind":"surface_region","inset":0.03,"depth":{"parameter":"height"}})),
        {"name":"gasket","action":{"kind":"multi_sweep","params":{"profile":[[-0.08,-0.05],[0.08,-0.05],[0.08,0.05],[-0.08,0.05]],"spans":[
            {"control_points":[[4,0,0],[4,0,1],[4.2,0,2],[5,0,3]],"segments":8,"scale":[[{"parameter":"width"},1],[1.1,1],[1,0.9],[1,1]],"twist":[0,0.1,0.2,0.3]},
            {"control_points":[[5,0,3],[5.8,0,4],[6,1,4.5],[6,2,5]],"segments":8,"scale":[[1,1],[1.1,1],[1,0.9],[1,1]],"twist":[0.3,0.4,0.5,0.6]}],"up":[1,0,0],"capped":true,"material":5}}}
    ]})
}
fn close_values(a: &Value, b: &Value) {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => assert!(
            (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() <= 2e-6,
            "{a} != {b}"
        ),
        (Value::Array(x), Value::Array(y)) => {
            assert_eq!(x.len(), y.len());
            for (x, y) in x.iter().zip(y) {
                close_values(x, y);
            }
        }
        (Value::Object(x), Value::Object(y)) => {
            assert_eq!(x.keys().collect::<Vec<_>>(), y.keys().collect::<Vec<_>>());
            for (k, v) in x {
                close_values(v, &y[k]);
            }
        }
        _ => assert_eq!(a, b),
    }
}
#[test]
fn curved_region_and_cubic_section_program_replay_attrs_and_atomicity() {
    let mut results = vec![];
    for reference in [true, false] {
        let mut c = Client::new(reference);
        let p = program();
        c.apply("define", json!([{"command":"define_program","program":p}]));
        let before = c.ok(json!({"command":"get_mesh"}))["mesh"].clone();
        let attrs = &before["game_attributes"];
        assert_eq!(attrs["uv1"].as_object().unwrap().len(), 12);
        assert_eq!(attrs["colors"].as_object().unwrap().len(), 12);
        assert_eq!(
            before["faces"]
                .as_object()
                .unwrap()
                .values()
                .filter(|f| f["material"] == 5)
                .count(),
            66
        );
        for colors in attrs["colors"].as_object().unwrap().values() {
            for color in colors.as_array().unwrap() {
                close_values(color, &json!([0.2, 0.3, 0.4, 1]));
            }
        }
        c.apply(
            "change",
            json!([{"command":"set_parameters","values":{"height":0.04,"width":1.1}}]),
        );
        let changed = c.ok(json!({"command":"get_mesh"}))["mesh"].clone();
        assert_ne!(before["vertices"], changed["vertices"]);
        c.ok(json!({"command":"undo","expected_revision":c.revision}));
        assert_eq!(c.ok(json!({"command":"get_mesh"}))["mesh"], before);
        c.ok(json!({"command":"redo","expected_revision":c.revision}));
        assert_eq!(c.ok(json!({"command":"get_mesh"}))["mesh"], changed);
        let revision = c.revision;
        let mut bad = p.clone();
        bad["steps"][5]["action"]["params"]["spans"][1]["control_points"][0][0] = json!(5.1);
        for commands in [
            json!([{"command":"define_program","program":bad}]),
            json!([{"command":"set_parameters","values":{"height":1}}]),
        ] {
            let r=c.send(json!({"command":"apply","request_id":format!("bad-{}",commands.to_string().len()),"expected_revision":revision,"commands":commands}));
            assert_eq!(r["ok"], false, "{r}");
            assert_eq!(c.revision, revision);
            assert_eq!(c.ok(json!({"command":"get_mesh"}))["mesh"], changed);
        }
        c.apply(
            "restore",
            json!([{"command":"set_parameters","values":{"height":0.03,"width":1}}]),
        );
        let restored = c.ok(json!({"command":"get_mesh"}))["mesh"].clone();
        // IDs deliberately change on immutable-base regeneration; the same
        // command sequence still has identical IDs and metadata across backends.
        assert_eq!(
            restored["faces"].as_object().unwrap().len(),
            before["faces"].as_object().unwrap().len()
        );
        results.push(restored);
    }
    close_values(&results[0], &results[1]);
}
#[test]
fn explicit_smooth_projection_diagnostics_and_surface_cut_preserve_channels() {
    let mut results = vec![];
    for reference in [true, false] {
        let mut c = Client::new(reference);
        let mut p = program();
        p["steps"].as_array_mut().unwrap().truncate(4);
        p["steps"].as_array_mut().unwrap().push(edit(
            "smooth",
            target("sheet", "faces", 4),
            json!({"kind":"set_face_shading","shading":"smooth"}),
        ));
        p["steps"].as_array_mut().unwrap().push(json!({"name":"decal","action":{"kind":"game_surface","surface":{"kind":"grid","size":[1.2,1.2],"divisions":[1,1]},"origin":[0,0,0.5],"material":9}}));
        p["steps"].as_array_mut().unwrap().push(edit("project",vertices(9,4),json!({"kind":"conform_surface","target_selection":"sheet.faces","projection":{"kind":"directional","direction":[0,0,-1]},"max_distance":2,"offset":0.08,"miss":"reject","normal_policy":"interpolated_smooth","ambiguity":"reject"})));
        p["steps"].as_array_mut().unwrap().push(edit("contour",target("sheet","faces",4),json!({"kind":"surface_cut","path":[[-0.63,-0.41,1],[0.57,-0.41,1],[0.57,0.49,1],[-0.63,0.49,1]],"direction":[0,0,-1],"max_distance":2})));
        c.apply("detail", json!([{"command":"define_program","program":p}]));
        let mesh = c.ok(json!({"command":"get_mesh"}))["mesh"].clone();
        let query_revision = c.revision;
        let projection=c.ok(json!({"command":"inspect_projection","selection":"contour.inside","points":[[0.13,0.17,1]],"projection":{"kind":"directional","direction":[0,0,-1]},"max_distance":2,"normal_policy":"interpolated_smooth","ambiguity":"reject"}));
        let sample = &projection["projection"]["samples"][0];
        assert!(!sample.is_null());
        assert!(!sample["ambiguous"].as_bool().unwrap());
        let sum: f64 = sample["barycentric"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap())
            .sum();
        assert!((sum - 1.).abs() < 1e-6);
        let path_report=c.ok(json!({"command":"project_surface_path","selection":"contour.inside","path":[[-0.2,-0.2,1],[0.2,0.2,1]],"closed":false,"direction":[0,0,-1],"max_distance":2}));
        assert_eq!(path_report["path"]["closed"], false);
        let pieces = path_report["path"]["pieces"].as_array().unwrap();
        assert!(!pieces.is_empty());
        let mut end = 0.;
        for piece in pieces {
            let start = piece["start_t"].as_f64().unwrap();
            assert!((start - end).abs() < 1e-7);
            end = piece["end_t"].as_f64().unwrap();
            assert!(
                mesh["faces"]
                    .get(piece["face"].as_u64().unwrap().to_string())
                    .is_some()
            );
        }
        assert!((end - 1.).abs() < 1e-7);
        assert_eq!(c.revision, query_revision);
        let attrs = &mesh["game_attributes"];
        for (id, face) in mesh["faces"].as_object().unwrap() {
            if face["material"] == 2 {
                assert!(!attrs["uv1"][id].is_null());
                assert!(!attrs["colors"][id].is_null());
                for color in attrs["colors"][id].as_array().unwrap() {
                    close_values(color, &json!([0.2, 0.3, 0.4, 1]));
                }
            } else {
                assert_eq!(face["material"], 9);
                assert!(attrs["uv1"][id].is_null());
            }
        }
        assert!(
            mesh["edges"]
                .as_object()
                .unwrap()
                .values()
                .any(|e| e["seam"] == true)
        );
        let revision = c.revision;
        let bad=c.send(json!({"command":"inspect_projection","selection":"contour.inside","points":[[9,9,1]],"projection":{"kind":"directional","direction":[0,0,-1]},"max_distance":2,"normal_policy":"interpolated_smooth","ambiguity":"reject"}));
        assert_eq!(bad["ok"], true);
        assert!(bad["result"]["projection"]["samples"][0].is_null());
        assert_eq!(c.revision, revision);
        let mut bad = p.clone();
        bad["steps"][7]["action"]["operation"]["path"][1] = json!([-0.63, -0.41, 1]);
        let result=c.send(json!({"command":"apply","request_id":"bad-contour","expected_revision":revision,"commands":[{"command":"define_program","program":bad}]}));
        assert_eq!(result["ok"], false, "{result}");
        assert_eq!(c.ok(json!({"command":"get_mesh"}))["mesh"], mesh);
        let path = std::env::temp_dir().join(format!(
            "mesh-surface-detail-{}-{reference}.json",
            std::process::id()
        ));
        c.ok(json!({"command":"save","path":path}));
        let mut reopened = Client::new(reference);
        reopened.ok(json!({"command":"load","path":path,"expected_revision":0}));
        assert_eq!(reopened.ok(json!({"command":"get_mesh"}))["mesh"], mesh);
        std::fs::remove_file(path).unwrap();
        results.push(mesh);
    }
    close_values(&results[0], &results[1]);
}
