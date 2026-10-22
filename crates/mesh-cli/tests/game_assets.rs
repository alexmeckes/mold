//! Game assets through the public GPU-default JSONL protocol.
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
fn game_kit_api_exports_and_preserves_attributes() {
    let mut c = Client::new(false);
    let caps = c.ok(json!({"command":"capabilities"}));
    assert!(caps["game_assets"]["contracts"]["stitch_mesh"].is_object());
    let schema = c.ok(json!({"command":"schema"}));
    assert!(schema["game_contracts"]["solidify"].is_object());
    let program: Value = serde_json::from_str(include_str!(
        "../../../artifacts/game-assets/kit-program.json"
    ))
    .unwrap();
    c.apply(
        "kit",
        json!([{"command":"define_program","program":program}]),
    );
    let before = c.inspect();
    assert_eq!(before["mesh"]["components"], 4);
    assert_eq!(before["mesh"]["boundary_edges"], 0);
    let mesh = c.ok(json!({"command":"get_mesh"}))["mesh"].clone();
    assert!(
        !mesh["game_attributes"]["uv1"]
            .as_object()
            .unwrap()
            .is_empty()
    );
    let frames = c.ok(json!({"command":"shading_frames"}));
    assert_eq!(
        frames["normals"].as_array().unwrap().len(),
        before["mesh"]["triangles"].as_u64().unwrap() as usize
    );
    let proxies = c.ok(json!({"command":"collision_proxies","min_thickness":0.1}));
    assert_eq!(proxies["meshes"].as_array().unwrap().len(), 4);
    let path = std::env::temp_dir().join(format!("geometry-game-{}.glb", std::process::id()));
    c.ok(json!({"command":"export_glb","path":path,"options":{"materials":{"0":{"base_color":[0.2,0.4,0.6,1],"metallic":0.1,"roughness":0.5,"double_sided":false}},"pivot":[0,0,0]}}));
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(&bytes[..4], b"glTF");
    std::fs::remove_file(&path).unwrap();
    let native = path.with_extension("json");
    c.ok(json!({"command":"save","path":native}));
    c.ok(json!({"command":"undo","expected_revision":c.revision}));
    c.ok(json!({"command":"load","path":native,"expected_revision":c.revision}));
    assert_eq!(c.ok(json!({"command":"get_mesh"}))["mesh"], mesh);
    std::fs::remove_file(native).unwrap();
    let bad=c.send(json!({"command":"apply","request_id":"bad","expected_revision":c.revision,"commands":[{"command":"set_parameters","values":{"wall_height":-1}}]}));
    assert_eq!(bad["ok"], false);
    assert_eq!(c.ok(json!({"command":"get_mesh"}))["mesh"], mesh);
}
#[test]
fn lod_api_reports_real_reduction_without_replacing_document() {
    let mut c = Client::new(true);
    let program: Value = serde_json::from_str(include_str!(
        "../../../artifacts/game-assets/rock-program.json"
    ))
    .unwrap();
    c.apply(
        "rock",
        json!([{"command":"define_program","program":program}]),
    );
    let before = c.ok(json!({"command":"get_mesh"}));
    let r = c.ok(json!({"command":"generate_lods","targets":[60,40],"max_error":0.5}));
    for lod in r["lods"].as_array().unwrap() {
        assert_eq!(lod["target_reached"], true);
        assert!(lod["collapsed_edges"].as_u64().unwrap() > 0);
    }
    assert_eq!(before, c.ok(json!({"command":"get_mesh"})));
}

#[test]
fn articulated_read_api_is_discoverable_strict_and_revision_preserving() {
    let mut c = Client::new(true);
    c.apply("box",json!([
        {"command":"operation","operation":{"kind":"primitive","parameters":{"kind":"box","size":[2,2,2]}}},
        {"command":"select_query","name":"whole","query":{"kind":"material","material":0}},
        {"command":"select_normal","name":"top","normal":[0,0,1],"min_dot":0.99}
    ]));
    let baseline = c.ok(json!({"command":"get_mesh"}));
    let revision = c.revision;
    let schema = c.ok(json!({"command":"schema"}));
    for key in ["rig", "posed_assembly", "uv_diagnostics"] {
        assert!(schema["schemas"][key].is_object());
    }
    let caps = c.ok(json!({"command":"capabilities"}));
    for command in [
        "extract_region",
        "uv_diagnostics",
        "pose_assembly",
        "sample_assembly_clip",
    ] {
        assert!(
            caps["game_assets"]["read_commands"]
                .as_array()
                .unwrap()
                .contains(&json!(command))
        );
    }
    let extracted = c.ok(json!({"command":"extract_region","selection":"top","cap":"open"}));
    assert_eq!(extracted["mesh"]["faces"].as_object().unwrap().len(), 1);
    let uv = c.ok(
        json!({"command":"uv_diagnostics","selection":"top","channel":0,"texture_size":[512,256]}),
    );
    assert_eq!(uv["diagnostics"]["triangles"].as_array().unwrap().len(), 2);
    let frame = json!({"translation":[0,0,0],"rotation":[[1,0,0],[0,1,0],[0,0,1]]});
    let assembly = json!({"parts":[{"name":"part","selection":"whole","pivot":[0,0,0],"sockets":{}}],"instances":[{"name":"lid","part":"part","placement":{"kind":"frame","frame":frame}}]});
    let rig = json!({"links":[{"instance":"lid","joint":{"name":"slide","kind":{"kind":"slider","axis":[1,0,0]},"min":0,"max":2,"default":0}}],"clips":[{"name":"open","tracks":[{"joint":"slide","keys":[{"time":0,"value":0},{"time":2,"value":2}]}]}],"colliders":[{"name":"lid_collision","instance":"lid","shape":{"kind":"box","size":[2,2,2]},"frame":frame}]});
    let pose =
        c.ok(json!({"command":"pose_assembly","assembly":assembly,"rig":rig,"values":{"slide":1}}));
    assert_eq!(
        pose["pose"]["assembly"]["instances"][0]["frame"]["translation"],
        json!([1., 0., 0.])
    );
    assert_eq!(
        pose["pose"]["collision"]["bounds"]["min"],
        json!([0., -1., -1.])
    );
    let sampled=c.ok(json!({"command":"sample_assembly_clip","assembly":assembly,"rig":rig,"clip":"open","time":1}));
    assert_eq!(sampled["pose"], pose["pose"]);
    let path = std::env::temp_dir().join(format!("articulated-api-{}.glb", std::process::id()));
    c.ok(json!({"command":"export_articulated_glb","assembly":assembly,"rig":rig,"path":path}));
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(&bytes[..4], b"glTF");
    assert_eq!(c.send(json!({"command":"export_articulated_glb","assembly":assembly,"rig":rig,"values":{"slide":3},"path":path}))["ok"],false);
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    std::fs::remove_file(path).unwrap();
    for bad in [
        json!({"command":"extract_region","selection":"top","cap":"automatic"}),
        json!({"command":"uv_diagnostics","selection":"top","channel":2,"texture_size":[512,512]}),
        json!({"command":"pose_assembly","assembly":assembly,"rig":rig,"values":{"unknown":1}}),
        json!({"command":"sample_assembly_clip","assembly":assembly,"rig":rig,"clip":"missing","time":1}),
        json!({"command":"pose_assembly","assembly":assembly,"rig":rig,"extra":true}),
    ] {
        assert_eq!(c.send(bad)["ok"], false);
    }
    assert_eq!(c.revision, revision);
    assert_eq!(c.ok(json!({"command":"get_mesh"})), baseline);
}

#[test]
fn parameterized_nonorthogonal_fillets_match_gpu_and_reopen() {
    let program = json!({"version":1,"parameters":{"width":{"value":0.1,"min":0.02,"max":0.3}},"steps":[
        {"name":"prism","action":{"kind":"cylinder","radius":1,"height":2,"segments":5}},
        {"name":"round","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"edge_bounds","min":[-2,-2,-0.1],"max":[2,2,0.1],"mode":"intersects"}},"entity_kind":"edge","min_count":5,"max_count":5},"operation":{"kind":"prismatic_fillet","width":{"parameter":"width"},"segments":3}}}
    ]});
    let mut cpu = Client::new(true);
    let mut gpu = Client::new(false);
    for c in [&mut cpu, &mut gpu] {
        c.apply(
            "prism",
            json!([{"command":"define_program","program":program}]),
        );
    }
    let before = cpu.ok(json!({"command":"get_mesh"}));
    assert_eq!(before, gpu.ok(json!({"command":"get_mesh"})));
    for c in [&mut cpu, &mut gpu] {
        c.apply(
            "resize",
            json!([{"command":"set_parameters","values":{"width":0.15}}]),
        );
    }
    let after = cpu.ok(json!({"command":"get_mesh"}));
    assert_ne!(before, after);
    assert_eq!(after, gpu.ok(json!({"command":"get_mesh"})));
    let path = std::env::temp_dir().join(format!("articulated-prism-{}.json", std::process::id()));
    gpu.ok(json!({"command":"save","path":path}));
    let mut reopened = Client::new(true);
    reopened.ok(json!({"command":"load","path":path,"expected_revision":0}));
    assert_eq!(after, reopened.ok(json!({"command":"get_mesh"})));
    reopened.apply(
        "continue",
        json!([{"command":"set_parameters","values":{"width":0.1}}]),
    );
    // Regeneration uses fresh IDs, so compare geometry by polygon counts here.
    assert_eq!(
        before["mesh"]["faces"].as_object().unwrap().len(),
        reopened.ok(json!({"command":"get_mesh"}))["mesh"]["faces"]
            .as_object()
            .unwrap()
            .len()
    );
    std::fs::remove_file(path).unwrap();
}

fn assert_curved_mesh_equivalent(actual: &Value, expected: &Value) {
    let a = actual["vertices"].as_object().unwrap();
    let b = expected["vertices"].as_object().unwrap();
    assert_eq!(a.keys().collect::<Vec<_>>(), b.keys().collect::<Vec<_>>());
    for (id, p) in a {
        for k in 0..3 {
            let x = p[k].as_f64().unwrap();
            let y = b[id][k].as_f64().unwrap();
            assert!(
                (x - y).abs() <= 2e-6 * x.abs().max(y.abs()).max(1.),
                "vertex {id}, axis {k}: {x} vs {y}"
            );
        }
    }
    let mut a = actual.clone();
    let mut b = expected.clone();
    a.as_object_mut().unwrap().remove("vertices");
    b.as_object_mut().unwrap().remove("vertices");
    assert_eq!(a, b, "topology and all attributes must agree exactly");
}

#[test]
fn curved_program_named_conform_lattice_and_uv_are_gpu_cpu_equal_and_atomic() {
    let face_target = |material| json!({"source":{"kind":"query","query":{"kind":"material","material":material}},"entity_kind":"face","min_count":1,"max_count":256});
    let vertex_target = |material| json!({"source":{"kind":"face_vertices","query":{"kind":"material","material":material}},"entity_kind":"vertex","min_count":1,"max_count":256});
    let edit = |name, target, operation| json!({"name":name,"action":{"kind":"edit","target":target,"operation":operation}});
    let mut controls = Vec::new();
    for z in [0.5, 1.5] {
        for y in [-1., 1.] {
            for x in [-1., 1.] {
                controls.push(json!([x,y,{"parameter":"lift","offset":z}]));
            }
        }
    }
    let program = json!({"version":1,"parameters":{"lift":{"value":0.1,"min":0.,"max":0.3},"gap":{"value":0.2,"min":0.,"max":0.4}},"steps":[
        {"name":"target","action":{"kind":"game_surface","surface":{"kind":"grid","size":[4,4],"divisions":[2,2]},"origin":[0,0,0],"material":0}},
        {"name":"source","action":{"kind":"game_surface","surface":{"kind":"grid","size":[2,2],"divisions":[2,2]},"origin":[0,0,1],"material":1}},
        edit("paint",face_target(1),json!({"kind":"game","edit":{"kind":"set_colors","rgba":[0.2,0.4,0.6,1]}})),
        edit("lattice",vertex_target(1),json!({"kind":"deform","deformation":{"kind":"lattice","min":[-1,-1,0.5],"max":[1,1,1.5],"resolution":[2,2,2],"control_points":controls,"outside":"reject"}})),
        edit("conform",vertex_target(1),json!({"kind":"conform","target_selection":"target.faces","projection":{"kind":"directional","direction":[0,0,{"parameter":"lift","scale":-1,"offset":-1}]},"max_distance":2,"offset":{"parameter":"gap"},"miss":"reject"})),
        edit("refine",face_target(1),json!({"kind":"subdivide_semi_sharp","decay":0.25})),
        edit("disk",face_target(1),json!({"kind":"game","edit":{"kind":"unwrap_disk","channel":0,"padding":0.02}})),
        edit("conformal",face_target(1),json!({"kind":"game","edit":{"kind":"conformal_uv","channel":0,"pins":[]}})),
        edit("atlas",face_target(1),json!({"kind":"game","edit":{"kind":"pack_uv_density","channel":0,"pixels_per_unit":32,"texture_size":[256,128],"padding_pixels":4}}))
    ]});
    let mut cpu = Client::new(true);
    let mut gpu = Client::new(false);
    for c in [&mut cpu, &mut gpu] {
        let caps = c.ok(json!({"command":"capabilities"}));
        assert!(
            caps["document_capabilities"]
                .as_array()
                .unwrap()
                .contains(&json!("curved_hard_surface_v1"))
        );
        c.apply(
            "curved",
            json!([{"command":"define_program","program":program}]),
        );
    }
    let first = gpu.ok(json!({"command":"get_mesh"}))["mesh"].clone();
    let oracle = cpu.ok(json!({"command":"get_mesh"}))["mesh"].clone();
    assert_curved_mesh_equivalent(&first, &oracle);
    assert!(
        !first["game_attributes"]["colors"]
            .as_object()
            .unwrap()
            .is_empty()
    );
    for c in [&mut cpu, &mut gpu] {
        c.apply(
            "resize",
            json!([{"command":"set_parameters","values":{"gap":0.3,"lift":0.2}}]),
        );
    }
    let mesh = gpu.ok(json!({"command":"get_mesh"}))["mesh"].clone();
    assert_curved_mesh_equivalent(&mesh, &cpu.ok(json!({"command":"get_mesh"}))["mesh"]);
    let diagnostics=gpu.ok(json!({"command":"uv_diagnostics","selection":"atlas.faces","channel":0,"texture_size":[256,128]}));
    assert!(
        diagnostics["diagnostics"]["overlaps"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let before = gpu.revision;
    let bad=gpu.send(json!({"command":"apply","request_id":"contact","expected_revision":before,"commands":[{"command":"set_parameters","values":{"gap":0}}]}));
    assert_eq!(bad["ok"], false, "{bad}");
    assert_eq!(gpu.revision, before);
    assert_eq!(mesh, gpu.ok(json!({"command":"get_mesh"}))["mesh"]);
    let path = std::env::temp_dir().join(format!("geometry-curved-{}.json", std::process::id()));
    gpu.ok(json!({"command":"save","path":path}));
    gpu.ok(json!({"command":"undo","expected_revision":gpu.revision}));
    gpu.ok(json!({"command":"load","path":path,"expected_revision":gpu.revision}));
    assert_eq!(mesh, gpu.ok(json!({"command":"get_mesh"}))["mesh"]);
    gpu.apply(
        "continue",
        json!([{"command":"set_parameters","values":{"gap":0.35}}]),
    );
    std::fs::remove_file(path).unwrap();
}
