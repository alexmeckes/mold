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
    fn new(reference: bool) -> Self {
        let mut c = Command::new(env!("CARGO_BIN_EXE_mesh-cli"));
        c.arg("run");
        if reference {
            c.arg("--reference");
        }
        let mut child = c
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        Self {
            input: child.stdin.take().unwrap(),
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
        }
    }
    fn call(&mut self, request: Value) -> Value {
        writeln!(self.input, "{request}").unwrap();
        self.input.flush().unwrap();
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }
    fn ok(&mut self, request: Value) -> Value {
        let r = self.call(request);
        assert_eq!(r["ok"], true, "{r}");
        r["result"].clone()
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
fn top() -> Value {
    json!({"source":{"kind":"query","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.999}},"entity_kind":"face","min_count":1,"max_count":1})
}
fn exercise(reference: bool) -> Value {
    let mut c = Client::new(reference);
    let caps = c.ok(json!({"command":"capabilities"}));
    assert_eq!(caps["agent_workflow"]["version"], 1);
    if reference {
        assert_eq!(caps["backend"], "explicit-reference");
    } else {
        assert!(!caps["adapter"].is_null());
    }
    let desc = c.ok(json!({"command":"describe_operation","operation":"subdivision_joint_fit"}));
    for name in [
        "program_edit",
        "inspection_request",
        "inspection_report",
        "commit_receipt",
    ] {
        assert!(!desc["schemas"][name].is_null(), "{name}");
    }
    let command = c.ok(json!({"command":"describe_command","command_name":"resolve_target"}));
    assert!(!command["result_payload_schema"].is_null());
    c.ok(json!({"command":"apply","request_id":"box","expected_revision":0,"commands":[{"command":"operation","operation":{"kind":"primitive","parameters":{"kind":"box","size":[2,2,2]}},"output_prefix":"box"}]}));
    let vertices = json!({"source":{"kind":"vertices","target":top()},"entity_kind":"vertex","min_count":4,"max_count":4});
    assert_eq!(
        c.ok(json!({"command":"resolve_target","expected_revision":1,"target":vertices}))["candidate_count"],
        4
    );
    let before = c.ok(json!({"command":"get_mesh"}));
    let region = c.ok(
        json!({"command":"inspect_region","expected_revision":1,"target":top(),"detail_limit":0}),
    );
    assert_eq!(region["entities"], json!([]));
    assert_eq!(region["details_truncated"], true);
    let op = json!({"kind":"set_material","material":2});
    let pre=c.ok(json!({"command":"preflight","expected_revision":1,"request":{"kind":"target","target":top(),"operation":op}}));
    assert_eq!(pre["report"]["status"], "ready");
    assert_eq!(pre["report"]["executor_verified"], false);
    assert_eq!(before, c.ok(json!({"command":"get_mesh"})));
    let edit = json!({"command":"apply_to_target","target":top(),"operation":op});
    let rejected=c.call(json!({"command":"apply","request_id":"rejected","expected_revision":1,"commands":[{"command":"check_goals","goals":[{"kind":"preserve_attributes","target":top()}]},edit]}));
    assert_eq!(rejected["diagnostic"]["code"], "goal_failed");
    assert_eq!(before, c.ok(json!({"command":"get_mesh"})));
    let commands = json!([edit,{"command":"check_goals","goals":[{"kind":"pinned_vertices","target":vertices,"max_displacement":0},{"kind":"topology","vertices":8,"edges":12,"faces":6,"components":1,"closed_components":1}]}]);
    let prepared=c.ok(json!({"command":"prepare","request_id":"candidate","expected_revision":1,"commands":commands}));
    assert_eq!(prepared["goals"]["passed"], true);
    assert!(
        prepared["difference"]["changed_attribute_entities"]
            .as_u64()
            .unwrap()
            > 0
    );
    let token = &prepared["token"];
    let report =
        c.ok(json!({"command":"inspect_preview","token":token,"target":top(),"detail_limit":8}));
    assert_eq!(report["entity_scope"], "unpublished_candidate");
    let path = std::env::temp_dir().join(format!(
        "agent-preview-{}-{reference}.html",
        std::process::id()
    ));
    c.ok(json!({"command":"view_preview","token":token,"path":path,"overlays":[{"label":"<pins>","target":vertices,"role":"pins"},{"label":"changed","target":top(),"role":"target"}]}));
    let html = std::fs::read_to_string(&path).unwrap();
    assert!(html.contains("unpublished_candidate"));
    assert!(!html.contains("\"label\":\"<pins>\""));
    std::fs::remove_file(path).unwrap();
    let committed = c.ok(json!({"command":"commit","token":token}));
    assert_eq!(committed["receipt"]["goals"]["passed"], true);
    let replay=c.ok(json!({"command":"apply","request_id":"candidate","expected_revision":1,"commands":commands}));
    assert_eq!(replay["receipt"]["replayed"], true);
    assert_eq!(replay["current_revision"], 2);
    let stale = c.ok(
        json!({"command":"prepare","request_id":"stale","expected_revision":2,"commands":commands}),
    );
    c.ok(json!({"command":"apply","request_id":"other","expected_revision":2,"commands":[edit]}));
    assert_eq!(
        c.call(json!({"command":"inspect_preview","token":stale["token"]}))["diagnostic"]["code"],
        "stale_revision"
    );
    assert_eq!(
        c.call(json!({"command":"commit","token":stale["token"]}))["diagnostic"]["code"],
        "stale_revision"
    );
    assert_eq!(
        c.call(json!({"command":"resolve_target","expected_revision":1,"target":top()}))["diagnostic"]
            ["code"],
        "stale_revision"
    );
    c.ok(json!({"command":"get_mesh"}))["mesh"].clone()
}
#[test]
fn agent_workflow_reference_and_actual_gpu_match() {
    assert_eq!(exercise(true), exercise(false));
}

#[test]
fn assembly_clearance_discovery_and_read_only_reference() {
    let mut c = Client::new(true);
    let desc =
        c.ok(json!({"command":"describe_command","command_name":"inspect_assembly_clearance"}));
    assert_eq!(desc["payload_field"], "report");
    assert!(!desc["result_payload_schema"].is_null());
    let schema = c.ok(json!({"command":"schema"}));
    assert!(schema.to_string().contains("assembly_clearance_report"));
    let caps = c.ok(json!({"command":"capabilities"}));
    assert!(caps.to_string().contains("inspect_assembly_clearance"));
    c.ok(json!({"command":"apply","request_id":"box","expected_revision":0,"commands":[{"command":"operation","operation":{"kind":"primitive","parameters":{"kind":"box","size":[2,2,2]}},"output_prefix":"box"},{"command":"select_target","name":"body","target":{"source":{"kind":"query","query":{"kind":"material","material":0}},"entity_kind":"face","min_count":6,"max_count":6}}]}));
    let rotation = json!([[1, 0, 0], [0, 1, 0], [0, 0, 1]]);
    let assembly = json!({"parts":[{"name":"part","selection":"body","pivot":[0,0,0]}],"instances":[{"name":"left","part":"part","placement":{"kind":"frame","frame":{"translation":[0,0,0],"rotation":rotation}}},{"name":"right","part":"part","placement":{"kind":"frame","frame":{"translation":[3,0,0],"rotation":rotation}}}]});
    let mesh = c.ok(json!({"command":"get_mesh"}));
    let state = c.ok(json!({"command":"inspect"}));
    let resolved = c.ok(json!({"command":"assemble","assembly":assembly}));
    let request = json!({"command":"inspect_assembly_clearance","assembly":assembly,"params":{"pairs":[{"first":"left","second":"right","minimum_clearance":0.5}]}});
    let result = c.ok(request.clone());
    assert_eq!(result["revision"], 1);
    assert_eq!(result["document_id"], resolved["document_id"]);
    assert_eq!(result["report"]["pairs"][0]["first"], "left");
    assert_eq!(result["report"]["pairs"][0]["second"], "right");
    assert_eq!(result["report"]["pairs"][0]["classification"], "separated");
    assert_eq!(result["report"]["pairs"][0]["clearance_pass"], true);
    assert_eq!(
        result["report"]["pairs"][0]["minimum_surface_distance"],
        1.0
    );
    assert_eq!(result["report"]["all_clear"], true);
    assert_eq!(result["report"]["executor"], "cpu_diagnostic");
    let mut insufficient = request.clone();
    insufficient["params"]["pairs"][0]["minimum_clearance"] = json!(1.5);
    let failed = c.ok(insufficient);
    assert_eq!(failed["report"]["pairs"][0]["clearance_pass"], false);
    assert_eq!(failed["report"]["all_clear"], false);
    let mut invalid = request;
    invalid["params"]["pairs"][0]["second"] = json!("missing");
    assert_eq!(c.call(invalid)["ok"], false);
    assert_eq!(mesh, c.ok(json!({"command":"get_mesh"})));
    assert_eq!(state, c.ok(json!({"command":"inspect"})));
    assert_eq!(
        resolved,
        c.ok(json!({"command":"assemble","assembly":assembly}))
    );
}

#[test]
fn surface_support_discovery_and_read_only_reference() {
    let mut c = Client::new(true);
    let desc = c.ok(json!({"command":"describe_command","command_name":"inspect_surface_support"}));
    assert_eq!(desc["payload_field"], "report");
    assert!(!desc["result_payload_schema"].is_null());
    assert!(
        c.ok(json!({"command":"schema"}))
            .to_string()
            .contains("surface_support_report")
    );
    let caps = c.ok(json!({"command":"capabilities"}));
    assert_eq!(
        caps["terrain_modeling"]["surface_support"]["executor"],
        "cpu_diagnostic"
    );
    assert_eq!(
        caps["terrain_modeling"]["surface_support"]["read_only"],
        true
    );
    c.ok(json!({"command":"apply","request_id":"terrain","expected_revision":0,"commands":[{"command":"define_program","program":{"version":1,"parameters":{},"steps":[{"name":"terrain","action":{"kind":"game_surface","surface":{"kind":"heightfield","size":[4,4],"divisions":[1,1],"heights":[-1,1,-1,1],"diagonal":"southwest_northeast","base":-2},"origin":[0,0,0],"material":2}}]}}]}));
    let before = c.ok(json!({"command":"get_mesh"}));
    let state = c.ok(json!({"command":"inspect"}));
    let request = json!({"command":"inspect_surface_support","target_selection":"terrain.top","params":{"points":[[-0.5,-0.5,0],[0.5,-0.5,0],[0.5,0.5,0],[-0.5,0.5,0]],"xy":[0,0],"yaw":0,"orientation":"align_surface","embedding":0,"max_gap":0.000001,"max_distance":2}});
    let aligned = c.ok(request.clone());
    assert_eq!(aligned["revision"], 1);
    assert_eq!(aligned["report"]["passed"], true);
    assert_eq!(aligned["report"]["sampled_scope"], true);
    assert_eq!(aligned["report"]["contacts"].as_array().unwrap().len(), 4);
    for contact in aligned["report"]["contacts"].as_array().unwrap() {
        assert!(contact["gap"].as_f64().unwrap().abs() < 0.000001);
    }
    let mut upright = request.clone();
    upright["params"]["orientation"] = json!("upright");
    assert_eq!(c.ok(upright)["report"]["passed"], false);
    let mut outside = request.clone();
    outside["params"]["xy"] = json!([20, 0]);
    assert_eq!(c.call(outside)["ok"], false);
    let mut missing = request;
    missing["target_selection"] = json!("missing");
    assert_eq!(c.call(missing)["ok"], false);
    assert_eq!(before, c.ok(json!({"command":"get_mesh"})));
    assert_eq!(state, c.ok(json!({"command":"inspect"})));
}

#[test]
fn current_checkpoint_preserves_live_history_and_retires_saved_request_ids() {
    let mut c = Client::new(true);
    let desc = c.ok(json!({"command":"describe_command","command_name":"save_current"}));
    assert_eq!(desc["payload_field"], "report");
    assert!(!desc["result_payload_schema"].is_null());
    let caps = c.ok(json!({"command":"capabilities"}));
    assert_eq!(caps["current_state_checkpoint"]["retired_ids_reject"], true);
    let create = json!({"command":"apply","request_id":"box","expected_revision":0,"commands":[{"command":"operation","operation":{"kind":"primitive","parameters":{"kind":"box","size":[2,2,2]}},"output_prefix":"box"}]});
    c.ok(create.clone());
    let paint = json!({"command":"apply","request_id":"paint","expected_revision":1,"commands":[{"command":"apply_to_target","target":top(),"operation":{"kind":"set_material","material":2}}]});
    c.ok(paint.clone());
    let before = c.ok(json!({"command":"get_mesh"}))["mesh"].clone();
    let state = c.ok(json!({"command":"inspect"}));
    let candidate = c.ok(json!({"command":"prepare","request_id":"pending","expected_revision":2,"commands":[{"command":"apply_to_target","target":top(),"operation":{"kind":"set_material","material":3}}]}));
    let path = std::env::temp_dir().join(format!("current-checkpoint-{}.json", std::process::id()));
    let saved = c.ok(json!({"command":"save_current","path":path}));
    assert_eq!(saved["report"]["history_policy"], "current_state");
    assert_eq!(saved["report"]["historical_replay_retained"], false);
    assert_eq!(saved["report"]["retired_requests"], 2);
    assert_eq!(saved["report"]["discarded_undo_entries"], 2);
    assert_eq!(saved["report"]["revision"], 2);
    assert_eq!(state, c.ok(json!({"command":"inspect"})));
    c.ok(json!({"command":"commit","token":candidate["token"]}));
    let pending_mesh = c.ok(json!({"command":"get_mesh"}))["mesh"].clone();
    c.ok(json!({"command":"undo","expected_revision":3}));
    assert_eq!(before, c.ok(json!({"command":"get_mesh"}))["mesh"]);
    c.ok(json!({"command":"redo","expected_revision":4}));
    assert_eq!(pending_mesh, c.ok(json!({"command":"get_mesh"}))["mesh"]);
    assert_eq!(c.ok(paint.clone())["receipt"]["replayed"], true);
    c.ok(json!({"command":"load","path":path,"expected_revision":5}));
    assert_eq!(before, c.ok(json!({"command":"get_mesh"}))["mesh"]);
    let restored = c.ok(json!({"command":"inspect"}));
    assert_eq!(restored["document_id"], state["document_id"]);
    assert_eq!(restored["revision"], 2);
    assert_eq!(restored["can_undo"], false);
    assert_eq!(restored["can_redo"], false);
    assert_eq!(restored["history_base_revision"], 2);
    assert_eq!(restored["retired_request_count"], 2);
    assert_eq!(c.call(create)["diagnostic"]["code"], "request_retired");
    assert_eq!(c.call(paint)["diagnostic"]["code"], "request_retired");
    assert_eq!(restored, c.ok(json!({"command":"inspect"})));
    c.ok(json!({"command":"apply","request_id":"new-paint","expected_revision":2,"commands":[{"command":"apply_to_target","target":top(),"operation":{"kind":"set_material","material":4}}]}));
    assert_eq!(c.ok(json!({"command":"inspect"}))["can_undo"], true);
    std::fs::remove_file(path).unwrap();
}
