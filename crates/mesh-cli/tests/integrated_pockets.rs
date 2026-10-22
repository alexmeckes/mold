static NEXT_FILE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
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
fn target(direction: [i32; 3]) -> Value {
    json!({"source":{"kind":"query","query":{"kind":"normal","direction":direction,"min_dot":0.999}},"entity_kind":"face","min_count":1,"max_count":1})
}
fn program(panel: bool) -> Value {
    let params = if panel {
        json!({"anchor":[0,0,1],"tangent":[1,0,0],"profile":{"kind":"rectangle","center":[0,0],"size":[{"parameter":"width"},2]},"exit":target([0,0,-1]),"recess_depth":0.5,"lip_width":0.3,"gap":0.05,"cover_thickness":0.15,"part_spacing":4,"material":2,"gasket":{"width":0.1,"thickness":0.05,"material":3}})
    } else {
        json!({"anchor":[0,0,1],"tangent":[1,0,0],"profile":{"kind":"rectangle","center":[0,0],"size":[{"parameter":"width"},2]},"termination":{"kind":"through","exit":target([0,0,-1])},"name":"service"})
    };
    json!({"version":1,"parameters":{"width":{"value":3,"min":1,"max":9}},"steps":[{"name":"body","action":{"kind":"box","size":[8,6,2]}},{"name":"feature","action":{"kind":"edit","target":target([0,0,1]),"operation":{"kind":if panel {"integrated_panel_seat"} else {"profile_pocket"},"params":params}}}]})
}
#[test]
fn direct_selection_and_program_discovery_publish_the_policy_and_semantic_exit() {
    let mut c = Client::new(true);
    let caps = c.ok(json!({"command":"capabilities"}));
    assert_eq!(caps["backend"], "explicit-reference");
    let schema = c.ok(json!({"command":"schema"}));
    for name in [
        "profile_pocket",
        "integrated_panel_seat",
        "inset_region",
        "extrude_region",
    ] {
        assert!(
            caps["operations"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v == name)
        );
        let focused = c.ok(json!({"command":"describe_operation","operation":name}));
        assert_eq!(focused["contract"], schema["contracts"][name]);
        for key in ["operation", "selection_operation"] {
            assert_eq!(focused["schemas"][key]["properties"]["kind"]["const"], name);
        }
        assert!(schema["schemas"]["program"].to_string().contains(name));
        if name.ends_with("region") {
            assert!(focused["schemas"]["operation"]["properties"]["parameters"]["properties"]["attribute_policy"].is_object());
        }
    }
    let serialized = schema["schemas"]["program"].to_string();
    assert!(serialized.contains("exit"));
    assert!(serialized.contains("min_count"));
    assert!(serialized.contains("generated_charts"));
    assert_eq!(c.inspect()["revision"], 0);
}
fn program_session(reference: bool, panel: bool) -> Value {
    let mut c = Client::new(reference);
    let commands = json!([{"command":"define_program","program":program(panel)}]);
    let preview=c.ok(json!({"command":"prepare","request_id":"define","expected_revision":0,"commands":commands}));
    assert_eq!(c.inspect()["mesh"]["faces"], 0);
    c.ok(json!({"command":"commit","token":preview["token"]}));
    let first = c.inspect();
    assert_eq!(first["mesh"]["boundary_edges"], 0);
    let replay = c.apply("define", commands);
    assert_eq!(replay["receipt"]["replayed"], true);
    c.apply(
        "resize",
        json!([{"command":"set_parameters","values":{"width":4}}]),
    );
    let resized = c.inspect();
    assert_ne!(first, resized);
    let revision = c.revision;
    let failed=c.send(json!({"command":"apply","request_id":"oversized","expected_revision":revision,"commands":[{"command":"set_parameters","values":{"width":9}}]}));
    assert_eq!(failed["ok"], false, "{failed}");
    assert_eq!(c.inspect(), resized);
    let role = if panel { "cover" } else { "walls" };
    let selection = c.ok(json!({"command":"resolve","name":format!("feature.{role}")}));
    assert!(!selection["references"].as_array().unwrap().is_empty());
    let full_mesh = c.ok(json!({"command":"get_mesh"}));
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/local")
        .join(format!(
            "integrated-cli-test-{}-{}-{}-{}",
            std::process::id(),
            panel,
            reference,
            NEXT_FILE.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
    std::fs::create_dir_all(directory.parent().unwrap()).unwrap();
    std::fs::create_dir(&directory).unwrap();
    let path = directory.join("state.mesh.json");
    c.ok(json!({"command":"save","path":path}));
    c.ok(json!({"command":"undo","expected_revision":c.revision}));
    c.ok(json!({"command":"redo","expected_revision":c.revision}));
    c.ok(json!({"command":"load","path":path,"expected_revision":c.revision}));
    let loaded = c.inspect();
    assert_eq!(loaded["mesh"], resized["mesh"]);
    assert_eq!(c.ok(json!({"command":"get_mesh"})), full_mesh);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(directory).unwrap();
    full_mesh
}
#[test]
fn reference_program_preview_replay_resize_failure_history_and_persistence_continue() {
    for panel in [false, true] {
        program_session(true, panel);
    }
}
#[test]
fn actual_gpu_pockets_and_panel_programs_match_reference_meshes() {
    for panel in [false, true] {
        assert_eq!(program_session(false, panel), program_session(true, panel));
    }
}
#[test]
fn generated_region_selection_and_failed_request_leave_reference_session_usable() {
    let mut c = Client::new(true);
    c.apply("body",json!([{"command":"operation","operation":{"kind":"primitive","parameters":{"kind":"box","size":[2,2,2]}}}]));
    c.ok(json!({"command":"select_normal","request_id":"top","expected_revision":c.revision,"name":"top","normal":[0,0,1],"min_dot":0.999}));
    c.apply("inset",json!([{"command":"apply_to_selection","name":"top","operation":{"kind":"inset_region","distance":0.25,"attribute_policy":"generated_charts"},"output_prefix":"inset"}]));
    let before = c.inspect();
    assert_eq!(c.send(json!({"command":"apply","request_id":"invalid","expected_revision":c.revision,"commands":[{"command":"apply_to_selection","name":"inset.cap","operation":{"kind":"extrude_region","distance":0,"attribute_policy":"generated_charts"}}]}))["ok"],false);
    assert_eq!(c.inspect(), before);
    c.apply("pocket",json!([{"command":"apply_to_selection","name":"inset.cap","operation":{"kind":"extrude_region","distance":-0.5,"attribute_policy":"generated_charts"},"output_prefix":"pocket"}]));
    let after = c.inspect();
    assert_eq!(after["mesh"]["boundary_edges"], 0);
    assert!((after["mesh"]["signed_volume"].as_f64().unwrap() - 6.875).abs() < 1e-10);
}
