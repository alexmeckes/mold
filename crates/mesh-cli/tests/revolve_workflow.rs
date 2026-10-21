//! Revolved bushing acceptance through the public JSONL protocol only.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};
const N: usize = 16;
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
fn p(name: &str) -> Value {
    json!({"parameter":name})
}
fn edit(name: &str, step: &str, role: &str, count: usize, operation: Value) -> Value {
    json!({"name":name,"action":{"kind":"edit","target":{"source":{"kind":"output","step":step,"role":role},"entity_kind":"face","min_count":count,"max_count":count},"operation":operation}})
}
fn program() -> Value {
    json!({"version":1,"parameters":{"bore":{"value":0.5,"min":-0.2,"max":0.9},"flange_radius":{"value":2,"min":1.8,"max":2.5},"body_radius":{"value":1.25,"min":1,"max":1.7},"flange_height":{"value":0.4,"min":0.2,"max":0.8},"height":{"value":2,"min":1.5,"max":3},"angle":{"value":360,"min":90,"max":360}},"steps":[
 {"name":"section","action":{"kind":"profile","outer":{"kind":"polygon","points":[[p("bore"),0],[p("flange_radius"),0],[p("flange_radius"),p("flange_height")],[p("body_radius"),p("flange_height")],[p("body_radius"),p("height")],[p("bore"),p("height")]]},"holes":[]}},
 edit("turn","section","faces",1,json!({"kind":"revolve","axis_origin":[0,0,0],"axis_direction":[0,1,0],"angle_degrees":p("angle"),"segments":N})),
 edit("body_material","turn","surfaces.edge_3",N,json!({"kind":"set_material","material":2})),
 edit("bore_material","turn","surfaces.edge_5",N,json!({"kind":"set_material","material":3})),
 edit("flange_material","turn","surfaces.edge_1",N,json!({"kind":"set_material","material":1}))]})
}
fn volume(bore: f64, flange: f64, body: f64, flange_h: f64, height: f64, angle: f64) -> f64 {
    N as f64 / 2.
        * (angle.to_radians() / N as f64).sin()
        * (flange * flange * flange_h + body * body * (height - flange_h) - bore * bore * height)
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
fn verify(c: &mut Client, dimensions: [f64; 5], angle: f64) -> Value {
    let [bore, flange, body, flange_h, height] = dimensions;
    let state = c.inspect();
    let m = &state["mesh"];
    assert_eq!(m["boundary_edges"], 0);
    assert_eq!(m["components"], 1);
    assert_eq!(m["euler_characteristic"], if angle == 360. { 0 } else { 2 });
    let expected = volume(bore, flange, body, flange_h, height, angle);
    assert!(
        (m["signed_volume"].as_f64().unwrap() - expected).abs() < 2e-4,
        "{m}"
    );
    assert!((m["bounds"]["max"][1].as_f64().unwrap() - height).abs() < 1e-5);
    assert!(m["bounds"]["min"][1].as_f64().unwrap().abs() < 1e-5);
    assert!((m["bounds"]["max"][0].as_f64().unwrap() - flange).abs() < 1e-5);
    let faces = m["face_details"].as_array().unwrap();
    for material in [1, 2, 3] {
        assert_eq!(
            faces.iter().filter(|f| f["material"] == material).count(),
            N
        );
    }
    assert!(
        c.ok(json!({"command":"ray_cast","origin":[0,height+1.,0],"direction":[0,-1,0]}))["hit"]
            .is_null()
    );
    let theta = (angle.to_radians() / N as f64) / 2.;
    let sample =
        c.ok(json!({"command":"nearest","point":[(body+0.05)*theta.cos(),flange_h+(height-flange_h)/2.,-(body+0.05)*theta.sin()]}));
    let face = faces
        .iter()
        .find(|f| f["id"] == sample["hit"]["face"])
        .unwrap();
    assert_eq!(face["material"], 2);
    if angle == 360. {
        assert!(
            m["edge_details"]
                .as_object()
                .unwrap()
                .values()
                .filter(|e| e["seam"] == true)
                .count()
                >= 6
        );
        let mut angular: std::collections::BTreeMap<u64, (bool, bool)> =
            std::collections::BTreeMap::new();
        for f in faces {
            for (v, uv) in f["vertices"]
                .as_array()
                .unwrap()
                .iter()
                .zip(f["corner_uvs"].as_array().unwrap())
            {
                let flags = angular.entry(v.as_u64().unwrap()).or_default();
                let u = uv[0].as_f64().unwrap();
                flags.0 |= u == 0.;
                flags.1 |= u == 1.;
            }
        }
        assert!(angular.values().any(|&(a, b)| a && b));
    } else {
        for role in ["turn.start_cap", "turn.end_cap"] {
            assert_eq!(
                c.ok(json!({"command":"resolve","name":role}))["references"]
                    .as_array()
                    .unwrap()
                    .len(),
                1
            );
        }
    }
    state
}
#[test]
fn reference_bushing_parameter_recovery_persistence_partial_and_obj() {
    let mut c = Client::new(true);
    c.apply(
        "define",
        json!([{"command":"define_program","program":program()}]),
    );
    verify(&mut c, [0.5, 2., 1.25, 0.4, 2.], 360.);
    let old =
        c.ok(json!({"command":"resolve","name":"turn.surfaces.edge_3"}))["references"][0].clone();
    c.apply("dimensions",json!([{"command":"set_parameters","values":{"flange_radius":2.2,"body_radius":1.4,"height":2.4,"bore":0.6}}]));
    verify(&mut c, [0.6, 2.2, 1.4, 0.4, 2.4], 360.);
    assert_eq!(
        c.send(json!({"command":"check_ref","reference":old}))["ok"],
        false
    );
    let before = c.inspect();
    let rejection=c.send(json!({"command":"apply","request_id":"cross-axis","expected_revision":c.revision,"commands":[{"command":"set_parameters","values":{"bore":-0.1}}]}));
    assert_eq!(rejection["ok"], false);
    assert_eq!(rejection["diagnostic"]["code"], "program_failed");
    assert_eq!(rejection["diagnostic"]["step"], "turn");
    assert_eq!(c.inspect(), before);
    c.apply(
        "recover",
        json!([{"command":"set_parameters","values":{"bore":0.55}}]),
    );
    let path = std::env::temp_dir().join(format!("bushing-native-{}.json", std::process::id()));
    c.ok(json!({"command":"save","path":path}));
    let saved = c.inspect();
    c.ok(json!({"command":"load","path":path,"expected_revision":c.revision}));
    assert_eq!(c.inspect(), saved);
    std::fs::remove_file(path).unwrap();
    c.apply(
        "after-load",
        json!([{"command":"set_parameters","values":{"body_radius":1.45}}]),
    );
    let native = verify(&mut c, [0.55, 2.2, 1.45, 0.4, 2.4], 360.);
    let obj = std::env::temp_dir().join(format!("bushing-obj-{}.obj", std::process::id()));
    c.ok(json!({"command":"export_obj","path":obj}));
    let mut imported = Client::new(true);
    imported.ok(json!({"command":"import_obj","path":obj,"expected_revision":0}));
    std::fs::remove_file(obj).unwrap();
    let roundtrip = verify(&mut imported, [0.55, 2.2, 1.45, 0.4, 2.4], 360.);
    assert_eq!(signature(&native), signature(&roundtrip));
    c.apply(
        "partial",
        json!([{"command":"set_parameters","values":{"angle":180}}]),
    );
    verify(&mut c, [0.55, 2.2, 1.45, 0.4, 2.4], 180.);
}
#[test]
fn actual_gpu_full_and_capped_partial_revolve() {
    let mut c = Client::new(false);
    c.apply(
        "gpu-define",
        json!([{"command":"define_program","program":program()}]),
    );
    verify(&mut c, [0.5, 2., 1.25, 0.4, 2.], 360.);
    c.apply(
        "gpu-partial",
        json!([{"command":"set_parameters","values":{"angle":180}}]),
    );
    verify(&mut c, [0.5, 2., 1.25, 0.4, 2.], 180.);
}
