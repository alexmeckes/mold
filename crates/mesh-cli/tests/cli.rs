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
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            input,
            output,
        }
    }
    fn send(&mut self, request: Value) -> Value {
        writeln!(self.input, "{request}").unwrap();
        self.input.flush().unwrap();
        let mut line = String::new();
        assert!(self.output.read_line(&mut line).unwrap() > 0);
        serde_json::from_str(&line).unwrap()
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
fn box_commands() -> Value {
    json!([{"command":"operation","operation":{"kind":"primitive","parameters":{"kind":"box","size":[2,2,2]}}}])
}
#[test]
fn focused_discovery_preserves_catalog_and_private_preview_state() {
    let mut c = Client::reference();
    let capabilities = c.send(json!({"command":"capabilities"}));
    let bundle = c.send(json!({"command":"schema"}));
    assert_eq!(capabilities["result"]["schema_command"], "schema");
    assert_eq!(
        capabilities["result"]["describe_operation_command"],
        "describe_operation"
    );
    let advertised = capabilities["result"]["operations"].as_array().unwrap();
    assert_eq!(advertised[0], "append_profile");
    assert!(advertised.contains(&json!("rounded_bevel")));
    assert!(advertised.contains(&json!("profile_pocket")));
    assert!(advertised.contains(&json!("integrated_panel_seat")));
    for name in ["closed_path_feature", "edge_flange", "feature_pattern"] {
        assert!(advertised.contains(&json!(name)));
    }
    assert!(bundle["result"]["schemas"]["component_selection"].is_object());
    assert_eq!(
        capabilities["result"]["component_selections"]["program_source"],
        "component"
    );
    let variants = bundle["result"]["schemas"]["operation"]["oneOf"]
        .as_array()
        .unwrap();
    let typed: std::collections::BTreeSet<_> = variants
        .iter()
        .map(|variant| variant["properties"]["kind"]["const"].clone().to_string())
        .collect();
    let names: std::collections::BTreeSet<_> = advertised.iter().map(Value::to_string).collect();
    assert_eq!(typed, names);
    assert_eq!(advertised.len(), names.len());
    let preview = c.send(json!({"command":"prepare","request_id":"discovery-box","expected_revision":0,"commands":box_commands()}));
    assert_eq!(preview["ok"], true);
    let before = c.send(json!({"command":"inspect"}));
    let history = c.send(json!({"command":"history"}));
    for name in [
        "extrude",
        "primitive",
        "connected_bevel",
        "rounded_bevel",
        "profile_pocket",
        "integrated_panel_seat",
        "closed_path_feature",
        "edge_flange",
        "feature_pattern",
    ] {
        let focused = c.send(json!({"command":"describe_operation","operation":name}));
        assert_eq!(focused["ok"], true, "{focused}");
        assert_eq!(focused["result"]["schema_version"], 1);
        assert_eq!(focused["result"]["operation"], name);
        assert_eq!(
            focused["result"]["contract"],
            bundle["result"]["contracts"][name]
        );
        assert_eq!(
            focused["result"]["schemas"]["operation"]["properties"]["kind"]["const"],
            name
        );
        assert_eq!(
            focused["result"]["schemas"]["selection_operation"].is_null(),
            name == "primitive"
        );
    }
    let unknown = c.send(json!({"command":"describe_operation","operation":"typo"}));
    assert_eq!(unknown["ok"], false);
    assert_eq!(unknown["revision"], 0);
    assert_eq!(unknown["diagnostic"]["code"], "unknown_operation");
    assert_eq!(unknown["diagnostic"]["operation"], "typo");
    assert!(
        unknown["diagnostic"]["remedy"]
            .as_str()
            .unwrap()
            .contains("capabilities.operations")
    );
    assert_eq!(c.send(json!({"command":"unknown_request"}))["ok"], false);
    assert_eq!(
        c.send(json!({"command":"describe_operation","operation":"extrude","ignored":true}))["ok"],
        false
    );
    assert_eq!(c.send(json!({"command":"inspect"})), before);
    assert_eq!(c.send(json!({"command":"history"})), history);
    assert_eq!(
        c.send(json!({"command":"commit","token":preview["result"]["token"]}))["ok"],
        true
    );
}
#[test]
fn reference_protocol_revision_guards_replay_persistence_and_recovery() {
    let mut c = Client::reference();
    assert_eq!(
        c.send(json!({"command":"capabilities"}))["result"]["backend"],
        "explicit-reference"
    );
    let commands = box_commands();
    let apply =
        json!({"command":"apply","request_id":"box","expected_revision":0,"commands":commands});
    let first = c.send(apply.clone());
    assert_eq!(first["ok"], true);
    assert_eq!(first["result"]["current_revision"], 1);
    let replay = c.send(apply.clone());
    assert_eq!(replay["ok"], true);
    assert_eq!(replay["result"]["receipt"]["replayed"], true);
    assert_eq!(replay["result"]["current_revision"], 1);
    let stale = c.send(
        json!({"command":"apply","request_id":"new","expected_revision":0,"commands":commands}),
    );
    assert_eq!(stale["ok"], false);
    assert!(stale["error"].as_str().unwrap().contains("stale"));
    assert_eq!(
        c.send(json!({"command":"inspect","ignored":true}))["ok"],
        false
    );
    assert_eq!(c.send(json!({"command":"inspect"}))["ok"], true);
    let select = json!({"command":"select_normal","request_id":"select-top","expected_revision":1,"name":"top","normal":[0,0,1],"min_dot":0.99});
    assert_eq!(c.send(select.clone())["ok"], true);
    let extrude = json!({"command":"apply","request_id":"extrude","expected_revision":2,"commands":[{"command":"apply_to_selection","name":"$top","operation":{"kind":"extrude","offset":[0,0,1]}}]});
    assert_eq!(c.send(extrude)["ok"], true);
    let replay_select = c.send(select);
    assert_eq!(replay_select["ok"], true);
    assert_eq!(replay_select["result"]["receipt"]["replayed"], true);
    assert_eq!(replay_select["result"]["revision"], 3);
    assert_eq!(c.send(json!({"command":"apply","request_id":"typo","expected_revision":3,"commands":[{"command":"select_output","name":"cap","role":"cap","output_prefx":"silentlyignored"}]}))["ok"],false);
    let path = std::env::temp_dir().join(format!("mesh-cli-ledger-{}.json", std::process::id()));
    assert_eq!(c.send(json!({"command":"save","path":path}))["ok"], true);
    assert_eq!(
        c.send(json!({"command":"undo","expected_revision":3}))["ok"],
        true
    );
    assert_eq!(
        c.send(json!({"command":"load","path":path,"expected_revision":4}))["ok"],
        true
    );
    assert_eq!(c.send(apply)["result"]["receipt"]["replayed"], true);
    std::fs::remove_file(path).unwrap();
}
#[test]
fn actual_gpu_demo_creates_validated_artifacts() {
    let out = std::env::temp_dir().join(format!("mesh-cli-gpu-demo-{}", std::process::id()));
    let result = Command::new(env!("CARGO_BIN_EXE_mesh-cli"))
        .arg("demo")
        .arg("--out")
        .arg(&out)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let report: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["ok"], true);
    assert_eq!(report["reference_explicit"], false);
    assert_eq!(report["analytic_volume_expected"], 12.0);
    assert!((report["signed_volume"].as_f64().unwrap() - 12.).abs() < 1e-5);
    for name in ["document.json", "model.obj", "viewer.html", "report.json"] {
        assert!(out.join(name).metadata().unwrap().len() > 0)
    }
    std::fs::remove_dir_all(out).unwrap();
}
#[test]
fn malformed_usage_exits_two() {
    assert_eq!(
        Command::new(env!("CARGO_BIN_EXE_mesh-cli"))
            .arg("unknown")
            .output()
            .unwrap()
            .status
            .code(),
        Some(2)
    );
}

#[test]
fn private_previews_publish_once_and_reject_stale_candidates() {
    let mut c = Client::reference();
    let commands = box_commands();
    let preview = c.send(json!({"command":"prepare","request_id":"preview-box","expected_revision":0,"commands":commands}));
    assert_eq!(preview["ok"], true);
    assert_eq!(preview["result"]["preview"]["faces"], 6);
    assert_eq!(
        c.send(json!({"command":"inspect"}))["result"]["mesh"]["faces"],
        0
    );
    let token = preview["result"]["token"].clone();
    assert_eq!(
        c.send(json!({"command":"discard","token":token}))["ok"],
        true
    );
    assert_eq!(
        c.send(json!({"command":"commit","token":token}))["ok"],
        false
    );
    let preview = c.send(
        json!({"command":"prepare","request_id":"box","expected_revision":0,"commands":commands}),
    );
    assert_eq!(
        c.send(json!({"command":"commit","token":preview["result"]["token"]}))["ok"],
        true
    );
    let transform = json!([{"command":"apply_to_selection","name":"$vertices.created","operation":{"kind":"transform","matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[1,0,0]}}]);
    let first = c.send(json!({"command":"prepare","request_id":"first","expected_revision":1,"commands":transform}));
    let stale = c.send(json!({"command":"prepare","request_id":"stale","expected_revision":1,"commands":transform}));
    assert_eq!(first["ok"], true);
    assert_eq!(stale["ok"], true);
    assert_eq!(
        c.send(json!({"command":"commit","token":first["result"]["token"]}))["ok"],
        true
    );
    let before = c.send(json!({"command":"inspect"}));
    assert_eq!(before["result"]["mesh"]["bounds"]["max"][0], 2.);
    assert_eq!(
        c.send(json!({"command":"commit","token":stale["result"]["token"]}))["ok"],
        false
    );
    assert_eq!(c.send(json!({"command":"inspect"})), before);
}

#[test]
fn spatial_queries_report_intersection_targets_and_recover_atomically() {
    let mut c = Client::reference();
    assert_eq!(c.send(json!({"command":"apply","request_id":"box","expected_revision":0,"commands":[{"command":"operation","operation":{"kind":"primitive","parameters":{"kind":"box","size":[4,3,2]}}}]}))["ok"],true);
    let query = json!({"command":"select_query","name":"top","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.99}});
    assert_eq!(c.send(json!({"command":"apply","request_id":"lip","expected_revision":1,"commands":[query,{"command":"apply_to_selection","name":"top","operation":{"kind":"inset","distance":0.25},"output_prefix":"lip"}]}))["ok"],true);
    let before = c.send(json!({"command":"inspect"}));
    let bad=c.send(json!({"command":"apply","request_id":"too-deep","expected_revision":2,"commands":[{"command":"apply_to_selection","name":"$lip.cap","operation":{"kind":"extrude","offset":[0,0,-3]}}]}));
    assert_eq!(bad["ok"], false);
    assert_eq!(bad["diagnostic"]["code"], "geometric_intersection");
    assert_eq!(bad["diagnostic"]["operation_index"], 0);
    assert!(
        !bad["diagnostic"]["intersections"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(c.send(json!({"command":"inspect"})), before);
    assert_eq!(c.send(json!({"command":"apply","request_id":"cavity","expected_revision":2,"commands":[{"command":"apply_to_selection","name":"$lip.cap","operation":{"kind":"extrude","offset":[0,0,-1.25]},"output_prefix":"cavity"},{"command":"apply_to_selection","name":"$cavity.cap","operation":{"kind":"set_material","material":2}},{"command":"apply_to_selection","name":"$cavity.cap","operation":{"kind":"set_corner_uvs","uvs":[[0,0],[2,0],[2,3],[0,3]]}}]}))["ok"],true);
    let ray = c.send(json!({"command":"ray_cast","origin":[0,0,4],"direction":[0,0,-1]}));
    assert_eq!(ray["ok"], true);
    assert_eq!(ray["result"]["hit"]["point"][2], -0.25);
    assert_eq!(ray["result"]["hit"]["distance"], 4.25);
    let nearest = c.send(json!({"command":"nearest","point":[0,0,0]}));
    assert_eq!(
        nearest["result"]["hit"]["face"],
        ray["result"]["hit"]["face"]
    );
    assert_eq!(nearest["result"]["hit"]["distance"], 0.25);
    let material = c.send(json!({"command":"query","query":{"kind":"material","material":2}}));
    assert_eq!(
        material["result"]["selection"]["faces"],
        json!([ray["result"]["hit"]["face"]])
    );
    assert_eq!(
        c.send(json!({"command":"intersections"}))["result"]["intersections"],
        json!([])
    );
    assert_eq!(
        c.send(json!({"command":"ray_cast","origin":[0,0,0],"direction":[0,0,0]}))["ok"],
        false
    );
}

#[test]
fn obj_import_is_atomic_and_preserves_polygon_uvs_and_material_groups() {
    let mut c = Client::reference();
    let directory =
        std::env::temp_dir().join(format!("mesh-import-protocol-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let source = directory.join("handwritten.obj");
    std::fs::write(&source,"v 0 0 0\nv 2 0 0\nv 2 3 0\nv 0 3 0\nvt 0 0\nvt 2 0\nvt 2 3\nvt 0 3\nusemtl material_7\nf -4/1 -3/2 -2/3 -1/4\n").unwrap();
    let imported = c.send(json!({"command":"import_obj","expected_revision":0,"path":source}));
    assert_eq!(imported["ok"], true);
    let before = c.send(json!({"command":"inspect"}));
    assert_eq!(before["result"]["mesh"]["faces"], 1);
    assert_eq!(before["result"]["mesh"]["face_details"][0]["material"], 7);
    let vertices = before["result"]["mesh"]["vertex_details"]
        .as_object()
        .unwrap()
        .keys()
        .map(|v| v.parse::<u64>().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(c.send(json!({"command":"apply","request_id":"edit-imported-panel","expected_revision":0,"commands":[{"command":"operation","operation":{"kind":"transform","parameters":{"vertices":vertices,"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0.5]}}}]}))["ok"],true);
    let before = c.send(json!({"command":"inspect"}));
    assert_eq!(before["result"]["mesh"]["bounds"]["min"][2], 0.5);
    let export = directory.join("export.obj");
    assert_eq!(
        c.send(json!({"command":"export_obj","path":export}))["ok"],
        true
    );
    std::fs::write(&source, "v 0 0 0\nf 1 2 3\n").unwrap();
    let bad = c.send(json!({"command":"import_obj","expected_revision":1,"path":source}));
    assert_eq!(bad["ok"], false);
    assert_eq!(bad["diagnostic"]["code"], "obj_import");
    assert_eq!(bad["diagnostic"]["detail"]["line"], 2);
    assert_eq!(c.send(json!({"command":"inspect"})), before);
    let again = c.send(json!({"command":"import_obj","expected_revision":1,"path":export}));
    assert_eq!(again["ok"], true);
    let after = c.send(json!({"command":"inspect"}));
    assert_ne!(
        before["result"]["document_id"],
        after["result"]["document_id"]
    );
    assert_eq!(
        before["result"]["mesh"]["face_details"][0]["corner_uvs"],
        after["result"]["mesh"]["face_details"][0]["corner_uvs"]
    );
    assert_eq!(after["result"]["mesh"]["face_details"][0]["material"], 7);
    assert_eq!(after["result"]["mesh"]["bounds"]["min"][2], 0.5);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn panel_seat_program_jsonl_schema_and_invalid_fit_are_atomic() {
    let mut c = Client::reference();
    let caps = c.send(json!({"command":"capabilities"}));
    assert!(
        caps["result"]["operations"]
            .as_array()
            .unwrap()
            .contains(&json!("panel_seat"))
    );
    let schema = c.send(json!({"command":"schema"}));
    assert!(schema.to_string().contains("panel_seat"));
    let program: Value = serde_json::from_str(include_str!(
        "../../../artifacts/panel-seats/panel-program.json"
    ))
    .unwrap();
    let created=c.send(json!({"command":"apply","request_id":"panel","expected_revision":0,"commands":[{"command":"define_program","program":program}]}));
    assert_eq!(created["ok"], true, "{created}");
    let changed=c.send(json!({"command":"apply","request_id":"resize","expected_revision":1,"commands":[{"command":"set_parameters","values":{"gap":0.06}}]}));
    assert_eq!(changed["ok"], true, "{changed}");
    let bad=c.send(json!({"command":"apply","request_id":"bad-fit","expected_revision":2,"commands":[{"command":"set_parameters","values":{"gap":0.8}}]}));
    assert_eq!(bad["ok"], false);
    let inspected = c.send(json!({"command":"inspect"}));
    assert_eq!(inspected["result"]["revision"], 2, "{inspected}");
}

#[test]
fn reference_rounded_bevel_prepare_parameter_replay_and_recovery() {
    let mut client = Client::reference();
    let program = json!({
        "version":1,"parameters":{"width":{"value":0.1,"min":0.01,"max":1}},
        "steps":[
            {"name":"body","action":{"kind":"box","size":[2,2,2]}},
            {"name":"rounded","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"edge_bounds","min":[-1,-1,-1],"max":[1,1,-1],"mode":"contained"}},"entity_kind":"edge","min_count":4,"max_count":4},"operation":{"kind":"rounded_bevel","width":{"parameter":"width"},"segments":4}}}
        ]
    });
    let preview = client.send(json!({"command":"prepare","request_id":"rounded","expected_revision":0,"commands":[{"command":"define_program","program":program}]}));
    assert_eq!(preview["ok"], true, "{preview}");
    assert_eq!(
        client.send(json!({"command":"inspect"}))["result"]["revision"],
        0
    );
    let committed = client.send(json!({"command":"commit","token":preview["result"]["token"]}));
    assert_eq!(committed["ok"], true, "{committed}");
    let bevels = client.send(json!({"command":"resolve","name":"$rounded.bevel_faces"}));
    assert_eq!(bevels["ok"], true, "{bevels}");
    assert!(
        !bevels["result"]["references"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let change = json!({"command":"apply","request_id":"width","expected_revision":1,"commands":[{"command":"set_parameters","values":{"width":0.15}}]});
    let changed = client.send(change.clone());
    assert_eq!(changed["ok"], true, "{changed}");
    let replay = client.send(change);
    assert_eq!(replay["ok"], true, "{replay}");
    assert_eq!(replay["result"]["receipt"]["replayed"], true);
    let before = client.send(json!({"command":"inspect"}));
    let invalid = client.send(json!({"command":"apply","request_id":"bad-width","expected_revision":2,"commands":[{"command":"set_parameters","values":{"width":0.9}}]}));
    assert_eq!(invalid["ok"], false, "{invalid}");
    assert_eq!(invalid["revision"], 2);
    assert_eq!(client.send(json!({"command":"inspect"})), before);
    assert_eq!(
        client.send(json!({"command":"describe_operation","operation":"rounded_bevel"}))["ok"],
        true
    );
}

#[test]
fn reference_closed_feature_examples_and_live_component_commands_continue_after_errors() {
    for example in [
        include_str!("../../../docs/examples/closed-path-features.jsonl"),
        include_str!("../../../docs/examples/edge-flanges.jsonl"),
        include_str!("../../../docs/examples/feature-patterns.jsonl"),
    ] {
        let mut client = Client::reference();
        for line in example.lines().filter(|line| !line.trim().is_empty()) {
            let response = client.send(serde_json::from_str(line).unwrap());
            assert_eq!(response["ok"], true, "{line}: {response}");
        }
    }
    let mut client = Client::reference();
    let body = client.send(json!({"command":"apply","request_id":"body","expected_revision":0,"commands":[{"command":"operation","operation":{"kind":"primitive","parameters":{"kind":"box","size":[12,10,4]}}}]}));
    assert_eq!(body["ok"], true, "{body}");
    let component = json!({"seed":{"source":{"kind":"query","query":{"kind":"normal","direction":[0,0,-1],"min_dot":0.999}},"entity_kind":"face","min_count":1,"max_count":1},"min_count":1,"max_count":100});
    let definition = client.send(json!({"command":"apply","request_id":"component","expected_revision":1,"commands":[{"command":"define_component","name":"housing","selection":component}]}));
    assert_eq!(definition["ok"], true, "{definition}");
    let initial = client.send(json!({"command":"resolve","name":"housing"}));
    assert_eq!(initial["ok"], true, "{initial}");
    let selected = client.send(json!({"command":"select_normal","request_id":"support","expected_revision":2,"name":"support","normal":[0,0,1],"min_dot":0.999}));
    assert_eq!(selected["ok"], true, "{selected}");
    let mut edit: Value = serde_json::from_str(
        include_str!("../../../docs/examples/feature-patterns.jsonl")
            .lines()
            .nth(2)
            .unwrap(),
    )
    .unwrap();
    edit["expected_revision"] = json!(3);
    let edited = client.send(edit);
    assert_eq!(edited["ok"], true, "{edited}");
    let grown = client.send(json!({"command":"resolve","name":"housing"}));
    assert_eq!(grown["ok"], true, "{grown}");
    assert_eq!(initial["result"]["references"].as_array().unwrap().len(), 6);
    assert_eq!(grown["result"]["references"].as_array().unwrap().len(), 21);
    let mut impossible = component;
    impossible["min_count"] = json!(22);
    impossible["max_count"] = json!(22);
    let rejected = client.send(json!({"command":"apply","request_id":"bad-component-count","expected_revision":4,"commands":[{"command":"define_component","name":"impossible","selection":impossible}]}));
    assert_eq!(rejected["ok"], false, "{rejected}");
    assert_eq!(rejected["revision"], 4);
    assert_eq!(
        client.send(json!({"command":"resolve","name":"housing"})),
        grown
    );
    let removed = client.send(json!({"command":"apply","request_id":"remove-component","expected_revision":4,"commands":[{"command":"remove_component","name":"housing"}]}));
    assert_eq!(removed["ok"], true, "{removed}");
    assert_eq!(
        client.send(json!({"command":"resolve","name":"housing"}))["ok"],
        false
    );
    assert_eq!(client.send(json!({"command":"inspect"}))["ok"], true);
}

#[test]
fn width_curved_region_inset_reference_discovery_example_and_rejection_continue() {
    let mut client = Client::reference();
    let described =
        client.send(json!({"command":"describe_operation","operation":"inset_curved_region"}));
    assert_eq!(described["ok"], true, "{described}");
    assert_eq!(
        described["result"]["contract"]["native_capability"],
        "inset_curved_region_v1"
    );
    assert!(described["result"]["schemas"]["selection_operation"].is_object());
    for line in include_str!("../../../docs/examples/inset-curved-region.jsonl").lines() {
        let response = client.send(serde_json::from_str(line).unwrap());
        assert_eq!(response["ok"], true, "{response}");
    }
    let bad=client.send(json!({"command":"apply","request_id":"bad-inset","expected_revision":2,"commands":[{"command":"bake_program"},{"command":"apply_to_selection","name":"$region.cap","operation":{"kind":"inset_curved_region","params":{"projection_normal":[0,0,1],"rings":[{"chart_width":100,"depth":0}]}},"output_prefix":"bad"}]}));
    assert_eq!(bad["ok"], false, "{bad}");
    let resolve = client.send(json!({"command":"resolve","name":"$region.cap"}));
    assert_eq!(resolve["ok"], true, "{resolve}");
    let good=client.send(json!({"command":"apply","request_id":"good-inset","expected_revision":2,"commands":[{"command":"bake_program"},{"command":"apply_to_selection","name":"$region.cap","operation":{"kind":"inset_curved_region","params":{"projection_normal":[0,0,1],"rings":[{"chart_width":0.1,"depth":0}]}},"output_prefix":"again"}]}));
    assert_eq!(good["ok"], true, "{good}");
    let cap = client.send(json!({"command":"resolve","name":"$again.cap"}));
    assert_eq!(cap["ok"], true, "{cap}");
}

#[test]
fn reference_quad_pole_relocation_named_program_and_atomic_rejection() {
    let mut c = Client::reference();
    let discovery =
        c.send(json!({"command":"describe_operation","operation":"quad_pole_relocate"}));
    assert_eq!(discovery["ok"], true);
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/examples/pole-relocate-source.obj");
    assert_eq!(
        c.send(json!({"command":"import_obj","expected_revision":0,"path":source}))["ok"],
        true
    );
    let commands = json!([{"command":"define_program","program":{"version":1,"parameters":{"bound":{"value":0.01,"min":0.005,"max":0.1}},"steps":[{"name":"moved","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"edge_bounds","min":[-0.151,0.999,-0.001],"max":[1.142,1.351,0.001],"mode":"contained"}},"entity_kind":"edge","min_count":1,"max_count":1},"operation":{"kind":"quad_pole_relocate","rotation":1,"max_distance":{"parameter":"bound"}}}}]}}]);
    let response=c.send(json!({"command":"apply","request_id":"relocate","expected_revision":0,"commands":commands}));
    assert_eq!(response["ok"], true, "{response}");
    let role = c.send(json!({"command":"resolve","name":"moved.vertices.pole_3"}));
    assert_eq!(role["ok"], true, "{role}");
    let changed=c.send(json!({"command":"apply","request_id":"bound","expected_revision":1,"commands":[{"command":"set_parameters","values":{"bound":0.02}}]}));
    assert_eq!(changed["ok"], true, "{changed}");
    let bad=c.send(json!({"command":"apply","request_id":"bad","expected_revision":2,"commands":[{"command":"set_parameters","values":{"bound":-1}}]}));
    assert_eq!(bad["ok"], false);
    assert_eq!(bad["revision"], 2);
}

#[test]
fn reference_quad_pole_route_example_and_scalar_rejection() {
    let mut c = Client::reference();
    for line in include_str!("../../../docs/examples/pole-route.jsonl").lines() {
        let mut request: Value = serde_json::from_str(line).unwrap();
        if request["command"] == "import_obj" {
            request["path"] = json!(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../docs/examples/pole-route-source.obj")
            );
        }
        let response = c.send(request);
        assert_eq!(response["ok"], true, "{response}");
    }
    let before = c.send(json!({"command":"inspect"}));
    let bad=c.send(json!({"command":"apply","request_id":"invalid-route-bound","expected_revision":2,"commands":[{"command":"set_parameters","values":{"bound":-1}}]}));
    assert_eq!(bad["ok"], false);
    assert_eq!(bad["revision"], 2);
    assert_eq!(c.send(json!({"command":"inspect"})), before);
}

#[test]
fn reference_flexible_quad_connections_example_is_closed_editable_and_atomic() {
    let mut client = Client::reference();
    for line in include_str!("../../../docs/examples/flexible-quad-connections.jsonl").lines() {
        let response = client.send(serde_json::from_str(line).unwrap());
        assert_eq!(response["ok"], true, "{response}");
    }
    let mesh = client.send(json!({"command":"get_mesh"}))["result"]["mesh"].clone();
    let faces = mesh["faces"].as_object().unwrap();
    let vertices = mesh["vertices"].as_object().unwrap();
    let edges = mesh["edges"].as_object().unwrap();
    assert_eq!(faces.len(), 78);
    assert_eq!(vertices.len() + faces.len(), edges.len() + 2);
    let mut incidence = std::collections::BTreeMap::<[u64; 2], Vec<[u64; 2]>>::new();
    for face in faces.values() {
        let points = face["vertices"].as_array().unwrap();
        assert_eq!(points.len(), 4);
        for i in 0..4 {
            let directed = [
                points[i].as_u64().unwrap(),
                points[(i + 1) % 4].as_u64().unwrap(),
            ];
            let mut key = directed;
            key.sort();
            incidence.entry(key).or_default().push(directed);
        }
    }
    for uses in incidence.values() {
        assert_eq!(uses.len(), 2);
        assert_eq!(uses[0], [uses[1][1], uses[1][0]]);
    }
    let before = client.send(json!({"command":"inspect"}));
    let failure = client.send(json!({"command":"apply","request_id":"invalid-flexible-radius","expected_revision":2,"commands":[{"command":"set_parameters","values":{"distal_radius":2}}]}));
    assert_eq!(failure["ok"], false);
    assert_eq!(failure["revision"], 2);
    assert_eq!(client.send(json!({"command":"inspect"})), before);
    assert_eq!(
        client.send(json!({"command":"get_mesh"}))["result"]["mesh"],
        mesh
    );
    let continued = client.send(json!({"command":"apply","request_id":"continue-flexible-radius","expected_revision":2,"commands":[{"command":"set_parameters","values":{"distal_radius":0.85}}]}));
    assert_eq!(continued["ok"], true, "{continued}");
}

#[test]
fn curved_shoulder_armor_example_regenerates_and_rejects_late_bevel_failure() {
    let mut c = Client::reference();
    let requests: Vec<Value> = include_str!("../../../docs/examples/curved-shoulder-armor.jsonl")
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let mut baseline = Value::Null;
    for (index, request) in requests.iter().enumerate() {
        let response = c.send(request.clone());
        assert_eq!(response["ok"], true, "{response}");
        if index == 2 {
            baseline = c.send(json!({"command":"get_mesh"}))["result"]["mesh"].clone();
        }
    }
    let changed = c.send(json!({"command":"get_mesh"}))["result"]["mesh"].clone();
    assert_eq!(changed["faces"].as_object().unwrap().len(), 124);
    assert_eq!(changed["vertices"].as_object().unwrap().len(), 139);
    assert_ne!(changed["vertices"], baseline["vertices"]);
    let inspection = c.send(json!({"command":"inspect"}));
    assert_eq!(inspection["result"]["revision"], 2);
    assert_eq!(inspection["result"]["mesh"]["boundary_edges"], 28);
    assert_eq!(inspection["result"]["mesh"]["euler_characteristic"], 1);
    let mut invalid = requests[2]["commands"][0]["program"].clone();
    invalid["steps"][4]["action"]["operation"]["params"]["width"] = json!(1.0);
    let rejected = c.send(json!({"command":"apply","request_id":"bad-shoulder-width","expected_revision":2,"commands":[{"command":"replace_program","program":invalid}]}));
    assert_eq!(rejected["ok"], false);
    assert_eq!(rejected["revision"], 2);
    assert_eq!(rejected["diagnostic"]["step"], "rim");
    assert_eq!(
        c.send(json!({"command":"get_mesh"}))["result"]["mesh"],
        changed
    );
    assert_eq!(
        c.send(json!({"command":"undo","expected_revision":2}))["ok"],
        true
    );
    assert_eq!(
        c.send(json!({"command":"get_mesh"}))["result"]["mesh"],
        baseline
    );
    assert_eq!(
        c.send(json!({"command":"redo","expected_revision":3}))["ok"],
        true
    );
    assert_eq!(
        c.send(json!({"command":"get_mesh"}))["result"]["mesh"],
        changed
    );
}

#[test]
fn controlled_bevel_examples_close_armor_and_regenerate_corner_templates() {
    let mut armor = Client::reference();
    let requests: Vec<Value> = include_str!("../../../docs/examples/closed-shoulder-armor.jsonl")
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let mut baseline = Value::Null;
    for (index, request) in requests.iter().enumerate() {
        let response = armor.send(request.clone());
        assert_eq!(response["ok"], true, "{response}");
        if index == 2 {
            baseline = armor.send(json!({"command":"get_mesh"}))["result"]["mesh"].clone();
        }
    }
    let changed = armor.send(json!({"command":"get_mesh"}))["result"]["mesh"].clone();
    assert_eq!(changed["faces"].as_object().unwrap().len(), 152);
    assert_eq!(changed["vertices"].as_object().unwrap().len(), 154);
    assert!(
        changed["faces"]
            .as_object()
            .unwrap()
            .values()
            .all(|f| f["vertices"].as_array().unwrap().len() == 4)
    );
    assert_ne!(changed["vertices"], baseline["vertices"]);
    let inspection = armor.send(json!({"command":"inspect"}));
    assert_eq!(inspection["result"]["mesh"]["boundary_edges"], 0);
    assert_eq!(inspection["result"]["mesh"]["euler_characteristic"], 2);
    let mut bad = requests[2]["commands"][0]["program"].clone();
    bad["steps"][4]["action"]["operation"]["params"]["width"] =
        json!({"kind":"constant","width":1.});
    let rejected = armor.send(json!({"command":"apply","request_id":"bad-controlled-width","expected_revision":2,"commands":[{"command":"replace_program","program":bad}]}));
    assert_eq!(rejected["ok"], false);
    assert_eq!(rejected["revision"], 2);
    assert_eq!(rejected["diagnostic"]["step"], "rim");
    assert_eq!(
        armor.send(json!({"command":"get_mesh"}))["result"]["mesh"],
        changed
    );

    let mut corner = Client::reference();
    for (index, line) in include_str!("../../../docs/examples/curved-bevel-corner.jsonl")
        .lines()
        .enumerate()
    {
        let response = corner.send(serde_json::from_str(line).unwrap());
        assert_eq!(response["ok"], true, "{response}");
        if index == 1 || index == 6 {
            let mesh = corner.send(json!({"command":"get_mesh"}))["result"]["mesh"].clone();
            assert_eq!(
                mesh["faces"].as_object().unwrap().len(),
                if index == 1 { 16 } else { 12 }
            );
            let junction = corner.send(json!({"command":"resolve","name":"corner.junction"}));
            if index == 1 {
                assert_eq!(
                    junction["result"]["references"].as_array().unwrap().len(),
                    4
                );
            } else {
                assert_eq!(junction["ok"], false);
                assert!(
                    junction["error"]
                        .as_str()
                        .unwrap()
                        .contains("selection is empty")
                );
            }
        }
    }
}

#[test]
fn connected_curved_bevel_examples_discover_regenerate_and_publish_semantic_outputs() {
    for example in [
        include_str!("../../../docs/examples/insert-quad-chain-stations.jsonl"),
        include_str!("../../../docs/examples/bevel-quad-chains-connected.jsonl"),
        include_str!("../../../docs/examples/bevel-quad-chain-terminated.jsonl"),
        include_str!("../../../docs/examples/progressive-bevel-stations.jsonl"),
    ] {
        let mut client = Client::reference();
        for line in example.lines().filter(|line| !line.is_empty()) {
            let request: Value = serde_json::from_str(line).unwrap();
            let response = client.send(request.clone());
            assert_eq!(response["ok"], true, "{request}: {response}");
            if request["command"] == "describe_operation" {
                assert_eq!(
                    response["result"]["contract"]["native_capability"],
                    "connected_curved_bevels_v1"
                );
                for api in ["operation", "selection_operation", "program_edit"] {
                    assert!(response["result"]["schemas"][api].is_object());
                }
            }
        }
    }
}

#[test]
fn quad_bevel_route_example_discovers_regenerates_and_publishes_semantic_outputs() {
    let mut client = Client::reference();
    for line in include_str!("../../../docs/examples/bevel-quad-route.jsonl").lines() {
        let request: Value = serde_json::from_str(line).unwrap();
        let response = client.send(request.clone());
        assert_eq!(response["ok"], true, "{request}: {response}");
        if request["command"] == "describe_operation" {
            assert_eq!(
                response["result"]["contract"]["native_capability"],
                "quad_bevel_routes_v1"
            );
        }
    }
}

#[test]
fn quad_detail_graph_example_discovers_regenerates_and_recovers_after_rejection() {
    let mut client = Client::reference();
    for line in include_str!("../../../docs/examples/quad-detail-graph.jsonl").lines() {
        let request: Value = serde_json::from_str(line).unwrap();
        let response = client.send(request.clone());
        assert_eq!(response["ok"], true, "{request}: {response}");
        if request["command"] == "describe_operation" {
            assert_eq!(
                response["result"]["contract"]["native_capability"],
                "quad_detail_junctions_v1"
            );
            assert!(response["result"]["schemas"]["program_edit"]["$defs"]["Scalar"].is_object());
        }
    }
    let bad = client.send(json!({"command":"apply","request_id":"bad-width","expected_revision":2,"commands":[{"command":"set_parameters","values":{"width":10}}]}));
    assert_eq!(bad["ok"], false, "{bad}");
    let next = client.send(json!({"command":"apply","request_id":"recover","expected_revision":2,"commands":[{"command":"set_parameters","values":{"width":0.5}}]}));
    assert_eq!(next["ok"], true, "{next}");
    let inspect = client.send(json!({"command":"inspect"}));
    assert_eq!(inspect["ok"], true);
}

#[test]
fn quad_profile_graph_example_discovers_regenerates_and_recovers_after_rejection() {
    let mut client = Client::reference();
    for line in include_str!("../../../docs/examples/profiled-forearm.jsonl")
        .lines()
        .filter(|line| !line.trim().is_empty())
    {
        let request: Value = serde_json::from_str(line).unwrap();
        let response = client.send(request.clone());
        assert_eq!(response["ok"], true, "{request}: {response}");
        if request["command"] == "describe_operation" {
            assert_eq!(
                response["result"]["contract"]["native_capability"],
                "quad_profile_graphs_v1"
            );
            for api in ["operation", "selection_operation", "program_edit"] {
                assert!(response["result"]["schemas"][api].is_object());
            }
            assert!(response["result"]["schemas"]["program_edit"]["$defs"]["Scalar"].is_object());
        }
    }
    let inspection = client.send(json!({"command":"inspect"}));
    let revision = inspection["result"]["revision"].as_u64().unwrap();
    let before = client.send(json!({"command":"get_mesh"}));
    let bad = client.send(json!({"command":"apply","request_id":"profile-bad-width","expected_revision":revision,"commands":[{"command":"set_parameters","values":{"width":1e30}}]}));
    assert_eq!(bad["ok"], false, "{bad}");
    assert_eq!(client.send(json!({"command":"get_mesh"})), before);
    let next = client.send(json!({"command":"apply","request_id":"profile-recover","expected_revision":revision,"commands":[{"command":"set_parameters","values":{"width":0.3125}}]}));
    assert_eq!(next["ok"], true, "{next}");
}

#[test]
fn quad_profile_network_discovery_rejection_and_recovery() {
    let mut client = Client::reference();
    let discovery =
        client.send(json!({"command":"describe_operation","operation":"quad_profile_network"}));
    assert_eq!(discovery["ok"], true, "{discovery}");
    assert_eq!(
        discovery["result"]["contract"]["native_capability"],
        "quad_profile_networks_v1"
    );
    for api in ["operation", "selection_operation", "program_edit"] {
        assert!(discovery["result"]["schemas"][api].is_object());
    }
    assert!(discovery["result"]["schemas"]["program_edit"]["$defs"]["Scalar"].is_object());
    let before = client.send(json!({"command":"get_mesh"}));
    let bad = client.send(json!({"command":"apply","request_id":"bad-network","expected_revision":0,"commands":[{"command":"operation","operation":{"kind":"quad_profile_network","parameters":{"faces":[],"edges":[],"params":{"width":0.25,"floor_width":0.125,"depth":-0.125,"support":[],"max_displacement":0.3,"stations":[],"cap":{"kind":"square"}}}}}]}));
    assert_eq!(bad["ok"], false, "{bad}");
    assert_eq!(client.send(json!({"command":"get_mesh"})), before);
    let recovery = client.send(json!({"command":"apply","request_id":"recover-network","expected_revision":0,"commands":[{"command":"operation","operation":{"kind":"primitive","parameters":{"kind":"box","size":[1,1,1]}},"output_prefix":"body"}]}));
    assert_eq!(recovery["ok"], true, "{recovery}");
}

#[test]
fn reference_extended_profile_discovery_and_rejected_edit_recovery() {
    let mut c = Client::reference();
    let description =
        c.send(json!({"command":"describe_operation","operation":"quad_profile_network_extended"}));
    assert_eq!(description["ok"], true, "{description}");
    assert_eq!(
        description["result"]["contract"]["native_capability"],
        "flexible_profile_networks_v1"
    );
    let operation = description["result"]["contract"]["example"].clone();
    let failed = c.send(json!({"command":"apply","request_id":"invalid-profile","expected_revision":0,"commands":[{"command":"operation","operation":operation}]}));
    assert_eq!(failed["ok"], false, "{failed}");
    let recovered = c.send(json!({"command":"apply","request_id":"recovered-box","expected_revision":0,"commands":box_commands()}));
    assert_eq!(recovered["ok"], true, "{recovered}");
}

#[test]
fn reference_surface_profile_discovery_and_rejected_edit_recovery() {
    let mut c = Client::reference();
    let description =
        c.send(json!({"command":"describe_operation","operation":"surface_profile_network"}));
    assert_eq!(description["ok"], true, "{description}");
    assert_eq!(
        description["result"]["contract"]["native_capability"],
        "surface_profile_networks_v1"
    );
    let operation = description["result"]["contract"]["example"].clone();
    let failed = c.send(json!({"command":"apply","request_id":"invalid-profile","expected_revision":0,"commands":[{"command":"operation","operation":operation}]}));
    assert_eq!(failed["ok"], false, "{failed}");
    let recovered = c.send(json!({"command":"apply","request_id":"recovered-box","expected_revision":0,"commands":box_commands()}));
    assert_eq!(recovered["ok"], true, "{recovered}");
}

#[test]
fn reference_authored_surface_profile_discovery_and_rejected_edit_recovery() {
    let mut c = Client::reference();
    let description =
        c.send(json!({"command":"describe_operation","operation":"surface_profile_paths"}));
    assert_eq!(description["ok"], true, "{description}");
    assert_eq!(
        description["result"]["contract"]["native_capability"],
        "surface_profile_paths_v1"
    );
    for api in ["operation", "selection_operation", "program_edit"] {
        assert!(description["result"]["schemas"][api].is_object());
    }
    let operation = description["result"]["contract"]["example"].clone();
    let mut unknown = operation.clone();
    unknown["parameters"]["params"]["nodes"][0]["unknown"] = json!(true);
    let rejected = c.send(json!({"command":"apply","request_id":"unknown-path-field","expected_revision":0,"commands":[{"command":"operation","operation":unknown}]}));
    assert_eq!(rejected["ok"], false, "{rejected}");
    let failed = c.send(json!({"command":"apply","request_id":"invalid-profile","expected_revision":0,"commands":[{"command":"operation","operation":operation}]}));
    assert_eq!(failed["ok"], false, "{failed}");
    let recovered = c.send(json!({"command":"apply","request_id":"recovered-box","expected_revision":0,"commands":box_commands()}));
    assert_eq!(recovered["ok"], true, "{recovered}");
}

#[test]
fn reference_authored_path_finishing_discovery_replay_and_recovery() {
    let mut c = Client::reference();
    let description = c
        .send(json!({"command":"describe_operation","operation":"surface_profile_paths_finished"}));
    assert_eq!(description["ok"], true, "{description}");
    assert_eq!(
        description["result"]["contract"]["native_capability"],
        "authored_path_finishing_v1"
    );
    for api in ["operation", "selection_operation", "program_edit"] {
        assert!(description["result"]["schemas"][api].is_object());
    }
    let operation = description["result"]["contract"]["example"].clone();
    let mut unknown = operation.clone();
    unknown["parameters"]["params"]["base"]["nodes"][0]["unknown"] = json!(true);
    let rejected = c.send(json!({"command":"apply","request_id":"unknown-finishing-field","expected_revision":0,"commands":[{"command":"operation","operation":unknown}]}));
    assert_eq!(rejected["ok"], false, "{rejected}");
    let failed = c.send(json!({"command":"apply","request_id":"invalid-finishing","expected_revision":0,"commands":[{"command":"operation","operation":operation}]}));
    assert_eq!(failed["ok"], false, "{failed}");
    let mut params = description["result"]["contract"]["example"]["parameters"]["params"].clone();
    params["base"]["nodes"][0]["position"] = json!([-2.25, 0.375, 0.]);
    params["base"]["nodes"][1]["position"] = json!([2.25, 0.375, 0.]);
    params["base"]["section"] = json!({"width":0.625,"floor_width":0.375,"depth":0.25,"wall_profile":[{"offset":0.125,"depth":0.125}],"floor_collar":0.1875,"shoulder_collar":0.25,"max_displacement":0.5});
    params["endings"] = json!([{"node":0,"style":"rounded","length":1.5,"tip_width":0.625,"depth_fraction":0.5,"segments":2}]);
    let program = json!({"version":1,"parameters":{},"steps":[
        {"name":"source","action":{"kind":"game_surface","surface":{"kind":"grid","size":[16,16],"divisions":[8,8]},"origin":[0,0,0],"material":3}},
        {"name":"profile","action":{"kind":"edit","target":{"source":{"kind":"output","step":"source","role":"faces"},"entity_kind":"face","min_count":64,"max_count":64},"operation":{"kind":"surface_profile_paths_finished","params":params}}}
    ]});
    let request = json!({"command":"apply","request_id":"finished-program","expected_revision":0,"commands":[{"command":"define_program","program":program}]});
    let created = c.send(request.clone());
    assert_eq!(created["ok"], true, "{created}");
    let replayed = c.send(request);
    assert_eq!(replayed["ok"], true, "{replayed}");
    assert_eq!(
        replayed["result"]["receipt"]["replayed"], true,
        "{replayed}"
    );
    for role in ["floor", "walls", "shoulders", "vertices.centerline"] {
        let resolved = c.send(json!({"command":"resolve","name":format!("profile.{role}")}));
        assert_eq!(resolved["ok"], true, "{resolved}");
    }
}
