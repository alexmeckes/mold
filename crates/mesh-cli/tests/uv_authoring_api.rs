//! Pinned UV authoring through public GPU and reference JSONL sessions.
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

fn program() -> Value {
    let face = json!({"source":{"kind":"query","query":{"kind":"material","material":0}},"entity_kind":"face","min_count":2,"max_count":2});
    let edge = json!({"source":{"kind":"query","query":{"kind":"edge_bounds","min":[0,-1,0],"max":[0,1,0],"mode":"contained"}},"entity_kind":"edge","min_count":1,"max_count":1});
    let edit = |name: &str, target: Value, operation: Value| json!({"name":name,"action":{"kind":"edit","target":target,"operation":operation}});
    json!({"version":1,"parameters":{"pin_x":{"value":0.1,"min":0.05,"max":0.15}},"steps":[
        {"name":"sheet","action":{"kind":"game_surface","surface":{"kind":"grid","size":[2,2],"divisions":[2,1]},"origin":[0,0,0],"material":0}},
        edit("paint",face.clone(),json!({"kind":"game","edit":{"kind":"set_colors","rgba":[0.2,0.3,0.4,1]}})),
        edit("secondary",face.clone(),json!({"kind":"game","edit":{"kind":"project_uv","channel":1,"projection":{"kind":"planar","origin":[0,0,0],"u":[1,0,0],"v":[0,1,0]}}})),
        edit("seam",edge,json!({"kind":"set_edge_attributes","seam":true,"crease":0})),
        edit("disks",face.clone(),json!({"kind":"game","edit":{"kind":"unwrap_disk","channel":0,"padding":0.02}})),
        edit("stitched",face.clone(),json!({"kind":"game","edit":{"kind":"stitch_uv","channel":0,"face_index":0,"corner":1}})),
        edit("pinned",face,json!({"kind":"game","edit":{"kind":"conformal_uv","channel":0,"pins":[{"face_index":0,"corner":0,"uv":[{"parameter":"pin_x"},0.1]},{"face_index":1,"corner":2,"uv":[{"parameter":"pin_x","offset":0.8},0.9]}]}}))
    ]})
}
fn pin_uvs(mesh: &Value) -> [[f64; 2]; 2] {
    let mut faces = mesh["faces"]
        .as_object()
        .unwrap()
        .iter()
        .collect::<Vec<_>>();
    faces.sort_by_key(|(id, _)| id.parse::<u64>().unwrap());
    [
        [
            faces[0].1["corner_uvs"][0][0].as_f64().unwrap(),
            faces[0].1["corner_uvs"][0][1].as_f64().unwrap(),
        ],
        [
            faces[1].1["corner_uvs"][2][0].as_f64().unwrap(),
            faces[1].1["corner_uvs"][2][1].as_f64().unwrap(),
        ],
    ]
}
fn authored_channels(mesh: &Value) -> Vec<Value> {
    let mut faces = mesh["faces"]
        .as_object()
        .unwrap()
        .keys()
        .collect::<Vec<_>>();
    faces.sort_by_key(|id| id.parse::<u64>().unwrap());
    faces.iter().map(|id|json!({"uv1":mesh["game_attributes"]["uv1"][*id],"colors":mesh["game_attributes"]["colors"][*id]})).collect()
}

#[test]
fn scalar_pins_and_chart_stitching_are_gpu_reference_equivalent_and_atomic() {
    let mut cpu = Client::new(true);
    let mut gpu = Client::new(false);
    let p = program();
    for c in [&mut cpu, &mut gpu] {
        let schema = c.ok(json!({"command":"schema"}));
        for name in ["conformal_uv", "stitch_uv", "pack_uv_density"] {
            assert!(schema["game_contracts"][name]["constraints"].is_string());
        }
        c.apply("define", json!([{"command":"define_program","program":p}]));
        let before = c.ok(json!({"command":"get_mesh"}))["mesh"].clone();
        let pins = pin_uvs(&before);
        for (actual, expected) in pins.into_iter().zip([[0.1, 0.1], [0.9, 0.9]]) {
            for (a, b) in actual.into_iter().zip(expected) {
                assert!((a - b).abs() < 1e-6);
            }
        }
        let report=c.ok(json!({"command":"uv_diagnostics","selection":"pinned.faces","channel":0,"texture_size":[512,512]}));
        assert_eq!(report["diagnostics"]["charts"].as_array().unwrap().len(), 1);
        assert!(
            report["diagnostics"]["overlaps"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        c.apply(
            "move-pins",
            json!([{"command":"set_parameters","values":{"pin_x":0.12}}]),
        );
        let mesh = c.ok(json!({"command":"get_mesh"}))["mesh"].clone();
        let pins = pin_uvs(&mesh);
        assert!((pins[0][0] - 0.12).abs() < 1e-6);
        assert!((pins[1][0] - 0.92).abs() < 1e-6);
        assert_eq!(authored_channels(&mesh), authored_channels(&before));
        let revision = c.revision;
        let mut bad_pin = p.clone();
        bad_pin["steps"][6]["action"]["operation"]["edit"]["pins"][0]["face_index"] = json!(99);
        let mut bad_uv1 = p.clone();
        bad_uv1["steps"].as_array_mut().unwrap().insert(4,json!({"name":"break-uv1","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"face_bounds","min":[0,-1,0],"max":[1,1,0],"mode":"contained"}},"entity_kind":"face","min_count":1,"max_count":1},"operation":{"kind":"game","edit":{"kind":"trim_uv","channel":1,"rect":[2,2,3,3]}}}}));
        let mut no_fit = p.clone();
        no_fit["steps"].as_array_mut().unwrap().push(json!({"name":"no-fit","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"material","material":0}},"entity_kind":"face","min_count":2,"max_count":2},"operation":{"kind":"game","edit":{"kind":"pack_uv_density","channel":0,"pixels_per_unit":4096,"texture_size":[64,64],"padding_pixels":4}}}}));
        for (i, bad) in [bad_pin, bad_uv1, no_fit].into_iter().enumerate() {
            let result=c.send(json!({"command":"apply","request_id":format!("invalid-{i}"),"expected_revision":revision,"commands":[{"command":"define_program","program":bad}]}));
            assert_eq!(result["ok"], false, "{result}");
            assert_eq!(c.revision, revision);
            assert_eq!(c.ok(json!({"command":"get_mesh"}))["mesh"], mesh);
        }
    }
    assert_eq!(
        cpu.ok(json!({"command":"get_mesh"}))["mesh"],
        gpu.ok(json!({"command":"get_mesh"}))["mesh"]
    );
}
