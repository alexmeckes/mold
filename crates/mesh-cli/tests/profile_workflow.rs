//! Profile-with-holes workflow exercised only through the public JSONL executable.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};
const SEGMENTS: u32 = 16;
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
fn scalar(name: &str, scale: f64) -> Value {
    json!({"parameter":name,"scale":scale})
}
fn output(step: &str, role: &str) -> Value {
    json!({"kind":"output","step":step,"role":role})
}
fn edit(name: &str, source: Value, kind: &str, count: usize, operation: Value) -> Value {
    json!({"name":name,"action":{"kind":"edit","target":{"source":source,"entity_kind":kind,"min_count":count,"max_count":count},"operation":operation}})
}
fn plate_program() -> Value {
    let holes=[("south_west",-0.5,-0.5),("south_east",0.5,-0.5),("north_east",0.5,0.5),("north_west",-0.5,0.5)].into_iter().map(|(name,x,y)|json!({"name":name,"shape":{"kind":"circle","center":[scalar("pitch_x",x),scalar("pitch_y",y)],"radius":scalar("hole_radius",1.),"segments":SEGMENTS}})).collect::<Vec<_>>();
    json!({"version":1,"parameters":{"width":{"value":8,"min":6,"max":12},"thickness":{"value":1,"min":0.4,"max":2},"hole_radius":{"value":0.4,"min":0.1,"max":2.5},"pitch_x":{"value":4,"min":2,"max":12},"pitch_y":{"value":3,"min":2,"max":10},"bevel":{"value":0.1,"min":0.05,"max":0.2}},"steps":[
 {"name":"sketch","action":{"kind":"profile","outer":{"kind":"rectangle","center":[0,0],"size":[scalar("width",1.),6]},"holes":holes}},
 edit("solid",output("sketch","faces"),"face",1,json!({"kind":"extrude_profile","height":scalar("thickness",1.)})),
 edit("edge_finish",output("solid","edges.bottom_outer"),"edge",4,json!({"kind":"bevel_edges","width":scalar("bevel",1.)})),
 edit("top_finish",output("solid","top"),"face",1,json!({"kind":"set_material","material":2})),
 edit("hole_finish",output("solid","hole_walls"),"face",4*SEGMENTS as usize,json!({"kind":"set_material","material":3})),
 edit("bevel_finish",output("edge_finish","bevel_faces"),"face",4,json!({"kind":"set_material","material":1}))]})
}
fn expected_volume(width: f64, thickness: f64, radius: f64) -> f64 {
    let area = 0.5
        * f64::from(SEGMENTS)
        * radius
        * radius
        * (2. * std::f64::consts::PI / f64::from(SEGMENTS)).sin();
    (width * 6. - 4. * area) * thickness - 0.1f64.powi(2) * (width + 6.) + 4. * 0.1f64.powi(3) / 3.
}
fn verify(c: &mut Client, width: f64, thickness: f64, radius: f64, pitch: [f64; 2]) -> Value {
    let state = c.inspect();
    let m = &state["mesh"];
    assert_eq!(m["components"], 1);
    assert_eq!(m["boundary_edges"], 0);
    assert_eq!(m["euler_characteristic"], -6);
    assert!(
        (m["signed_volume"].as_f64().unwrap() - expected_volume(width, thickness, radius)).abs()
            < 2e-4,
        "{m}"
    );
    assert!((m["bounds"]["max"][0].as_f64().unwrap() - width / 2.).abs() < 1e-5);
    assert!((m["bounds"]["max"][2].as_f64().unwrap() - thickness).abs() < 1e-5);
    assert!(m["bounds"]["min"][2].as_f64().unwrap().abs() < 1e-5);
    let faces = m["face_details"].as_array().unwrap();
    let holed_caps = faces
        .iter()
        .filter(|f| f["hole_starts"].as_array().unwrap().len() == 4)
        .collect::<Vec<_>>();
    assert_eq!(holed_caps.len(), 2);
    for cap in holed_caps {
        let names = cap["hole_names"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(
            names,
            std::collections::BTreeSet::from([
                "south_west",
                "south_east",
                "north_east",
                "north_west"
            ])
        );
    }
    assert_eq!(faces.iter().filter(|f| f["material"] == 2).count(), 1);
    assert_eq!(
        faces.iter().filter(|f| f["material"] == 3).count(),
        4 * SEGMENTS as usize
    );
    assert_eq!(faces.iter().filter(|f| f["material"] == 1).count(), 4);
    for x in [-pitch[0] / 2., pitch[0] / 2.] {
        for y in [-pitch[1] / 2., pitch[1] / 2.] {
            let r = c
                .ok(json!({"command":"ray_cast","origin":[x,y,thickness+1.],"direction":[0,0,-1]}));
            assert!(
                r["hit"].is_null(),
                "ray incorrectly filled through-hole: {r}"
            );
        }
    }
    let r = c.ok(json!({"command":"ray_cast","origin":[0,0,thickness+1.],"direction":[0,0,-1]}));
    assert!((r["hit"]["point"][2].as_f64().unwrap() - thickness).abs() < 1e-5);
    state
}
fn uv_signature(state: &Value) -> std::collections::BTreeSet<String> {
    let m = &state["mesh"];
    let vertices = m["vertex_details"].as_object().unwrap();
    let mut result = std::collections::BTreeSet::new();
    for f in m["face_details"].as_array().unwrap() {
        for (v, uv) in f["vertices"]
            .as_array()
            .unwrap()
            .iter()
            .zip(f["corner_uvs"].as_array().unwrap())
        {
            result.insert(
                serde_json::to_string(&json!([
                    f["material"],
                    vertices[&v.as_u64().unwrap().to_string()],
                    uv
                ]))
                .unwrap(),
            );
        }
    }
    result
}
#[test]
fn reference_mounting_plate_regenerates_rejects_unsafe_holes_and_reopens() {
    let mut c = Client::new(true);
    c.apply(
        "plate",
        json!([{"command":"define_program","program":plate_program()}]),
    );
    verify(&mut c, 8., 1., 0.4, [4., 3.]);
    let old = c.ok(json!({"command":"resolve","name":"solid.top"}))["references"][0].clone();
    c.apply("resize",json!([{"command":"set_parameters","values":{"width":9,"thickness":1.2,"hole_radius":0.5,"pitch_x":4.5,"pitch_y":3.5}}]));
    verify(&mut c, 9., 1.2, 0.5, [4.5, 3.5]);
    assert_eq!(
        c.send(json!({"command":"check_ref","reference":old}))["ok"],
        false
    );
    let before = c.inspect();
    for (id, values) in [
        ("overlap", json!({"hole_radius":1.1,"pitch_y":2})),
        ("outside", json!({"pitch_x":12})),
    ] {
        let r=c.send(json!({"command":"apply","request_id":id,"expected_revision":c.revision,"commands":[{"command":"set_parameters","values":values}]}));
        assert_eq!(r["ok"], false);
        assert_eq!(r["diagnostic"]["code"], "program_failed");
        assert_eq!(r["diagnostic"]["step"], "sketch");
        assert_eq!(c.inspect(), before);
    }
    c.apply(
        "recover",
        json!([{"command":"set_parameters","values":{"hole_radius":0.45,"pitch_x":4.25}}]),
    );
    verify(&mut c, 9., 1.2, 0.45, [4.25, 3.5]);
    let path = std::env::temp_dir().join(format!("profile-workflow-{}.json", std::process::id()));
    let saved = c.inspect();
    c.ok(json!({"command":"save","path":path}));
    c.ok(json!({"command":"load","path":path,"expected_revision":c.revision}));
    assert_eq!(c.inspect(), saved);
    std::fs::remove_file(path).unwrap();
    c.apply(
        "after-load",
        json!([{"command":"set_parameters","values":{"thickness":1.1}}]),
    );
    let native = verify(&mut c, 9., 1.1, 0.45, [4.25, 3.5]);
    let obj =
        std::env::temp_dir().join(format!("profile-obj-roundtrip-{}.obj", std::process::id()));
    c.ok(json!({"command":"export_obj","path":obj}));
    let mut imported = Client::new(true);
    imported.ok(json!({"command":"import_obj","path":obj,"expected_revision":0}));
    std::fs::remove_file(obj).unwrap();
    let roundtrip = imported.inspect();
    assert_eq!(roundtrip["mesh"]["euler_characteristic"], -6);
    assert_eq!(roundtrip["mesh"]["boundary_edges"], 0);
    assert!(
        (roundtrip["mesh"]["signed_volume"].as_f64().unwrap() - expected_volume(9., 1.1, 0.45))
            .abs()
            < 2e-4
    );
    for x in [-4.25 / 2., 4.25 / 2.] {
        for y in [-3.5 / 2., 3.5 / 2.] {
            assert!(
                imported.ok(json!({"command":"ray_cast","origin":[x,y,2.1],"direction":[0,0,-1]}))
                    ["hit"]
                    .is_null()
            );
        }
    }
    assert_eq!(uv_signature(&native), uv_signature(&roundtrip));
    assert!(
        roundtrip["mesh"]["face_details"]
            .as_array()
            .unwrap()
            .iter()
            .all(|f| f["hole_starts"].as_array().unwrap().is_empty())
    );
}
#[test]
fn actual_gpu_mounting_plate_keeps_holes_after_resize() {
    let mut c = Client::new(false);
    c.apply(
        "gpu-plate",
        json!([{"command":"define_program","program":plate_program()}]),
    );
    verify(&mut c, 8., 1., 0.4, [4., 3.]);
    c.apply("gpu-resize",json!([{"command":"set_parameters","values":{"width":9,"thickness":1.2,"hole_radius":0.5,"pitch_x":4.5,"pitch_y":3.5}}]));
    verify(&mut c, 9., 1.2, 0.5, [4.5, 3.5]);
}
