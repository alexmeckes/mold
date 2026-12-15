use super::{Client, Value, json};

impl Client {
    fn load_ok(&mut self, request: Value) -> Value {
        let response = self.send(request);
        assert_eq!(response["ok"], true, "{response}");
        response["result"].clone()
    }
}

struct Scratch(std::path::PathBuf);
impl Scratch {
    fn new(name: &str) -> Self {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../artifacts/local")
            .join(format!(
                "load-detail-{name}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn program() -> Value {
    json!({"version":1,"parameters":{"width":{"value":2.,"min":0.5,"max":4.}},"steps":[
        {"name":"body","action":{"kind":"box","size":[{"parameter":"width"},2.,2.]}}
    ]})
}
fn box_commands() -> Value {
    json!([{"command":"operation","operation":{"kind":"primitive","parameters":{"kind":"box","size":[2,2,2]}},"output_prefix":"box"}])
}
fn assert_compact(compact: &Value, full: &Value) {
    assert_eq!(compact["detail"], "compact");
    assert_eq!(
        compact["component_count"],
        full["components"].as_object().unwrap().len()
    );
    for key in [
        "document_id",
        "revision",
        "can_undo",
        "can_redo",
        "history_base_revision",
        "retired_request_count",
    ] {
        assert_eq!(compact[key], full[key], "{key}");
    }
    assert_eq!(compact["mesh"], json!({"vertices":8,"edges":12,"faces":6}));
    assert_eq!(
        compact["selection_count"],
        full["selections"].as_object().unwrap().len()
    );
    let roles = full["outputs"].as_object().unwrap().len();
    assert_eq!(compact["output_role_count"], roles);
    for key in ["components", "selections", "outputs"] {
        assert!(compact.get(key).is_none(), "{key}: {compact}");
    }
}
#[test]
fn reference_load_detail_defaults_full_and_compact_works_with_or_without_program() {
    for with_program in [false, true] {
        let scratch = Scratch::new(if with_program { "program" } else { "direct" });
        let path = scratch.0.join("checkpoint.json");
        let mut source = Client::reference();
        let commands = if with_program {
            json!([{"command":"define_program","program":program()}])
        } else {
            box_commands()
        };
        source.load_ok(json!({"command":"apply","request_id":"seed","expected_revision":0,"commands":commands}));
        source.load_ok(json!({"command":"save","path":path}));
        let full = source.load_ok(json!({"command":"inspect"}));
        let mesh = source.load_ok(json!({"command":"get_mesh"}));
        for detail in [None, Some("full"), Some("compact")] {
            let mut reopened = Client::reference();
            let mut request = json!({"command":"load","path":path,"expected_revision":0});
            if let Some(detail) = detail {
                request["detail"] = json!(detail);
            }
            let loaded = reopened.load_ok(request);
            if detail == Some("compact") {
                assert_compact(&loaded, &full);
                if with_program {
                    assert_eq!(
                        loaded["program"],
                        json!({"version":1,"parameters":program()["parameters"],"step_count":1})
                    );
                    assert!(loaded["program"].get("steps").is_none());
                } else {
                    assert!(loaded["program"].is_null());
                }
            } else {
                assert_eq!(loaded, full);
            }
            assert_eq!(reopened.load_ok(json!({"command":"get_mesh"})), mesh);
            assert_eq!(reopened.load_ok(json!({"command":"inspect"})), full);
        }
    }
}
#[test]
fn reference_load_failures_preserve_session_and_preview_success_clears_preview() {
    let scratch = Scratch::new("atomic");
    let path = scratch.0.join("checkpoint.json");
    let invalid = scratch.0.join("invalid.json");
    std::fs::write(&invalid, "not a checkpoint").unwrap();
    let mut source = Client::reference();
    source.load_ok(json!({"command":"apply","request_id":"define","expected_revision":0,"commands":[{"command":"define_program","program":program()}]}));
    source.load_ok(json!({"command":"apply","request_id":"widen","expected_revision":1,"commands":[{"command":"set_parameters","values":{"width":3}}]}));
    source.load_ok(json!({"command":"save","path":path}));
    let saved = source.load_ok(json!({"command":"inspect"}));
    let mut live = Client::reference();
    live.load_ok(json!({"command":"apply","request_id":"live","expected_revision":0,"commands":box_commands()}));
    let before = live.load_ok(json!({"command":"inspect"}));
    let before_mesh = live.load_ok(json!({"command":"get_mesh"}));
    let pending = live.load_ok(json!({"command":"prepare","request_id":"pending","expected_revision":1,"commands":[{"command":"select_normal","name":"top","normal":[0,0,1],"min_dot":0.99}]}));
    let preview = live.load_ok(json!({"command":"inspect_preview","token":pending["token"]}));
    for detail in ["full", "compact"] {
        let stale =
            live.send(json!({"command":"load","path":path,"expected_revision":0,"detail":detail}));
        assert_eq!(stale["ok"], false, "{stale}");
        assert_eq!(stale["diagnostic"]["code"], "stale_revision");
        for bad_path in [&invalid, &scratch.0.join("missing.json")] {
            let failed = live.send(
                json!({"command":"load","path":bad_path,"expected_revision":1,"detail":detail}),
            );
            assert_eq!(failed["ok"], false, "{failed}");
        }
        assert_eq!(live.load_ok(json!({"command":"inspect"})), before);
        assert_eq!(live.load_ok(json!({"command":"get_mesh"})), before_mesh);
        assert_eq!(
            live.load_ok(json!({"command":"inspect_preview","token":pending["token"]})),
            preview
        );
    }
    let loaded = live
        .load_ok(json!({"command":"load","path":path,"expected_revision":1,"detail":"compact"}));
    assert_compact(&loaded, &saved);
    assert_eq!(loaded["revision"], 2);
    let cleared = live.send(json!({"command":"commit","token":pending["token"]}));
    assert_eq!(cleared["ok"], false);
    assert!(
        cleared.to_string().contains("unknown preview token"),
        "{cleared}"
    );
    let stale = live.send(json!({"command":"apply","request_id":"wrong-revision","expected_revision":1,"commands":[{"command":"set_parameters","values":{"width":2.5}}]}));
    assert_eq!(stale["diagnostic"]["code"], "stale_revision");
    let changed = live.load_ok(json!({"command":"apply","request_id":"after-load","expected_revision":2,"commands":[{"command":"set_parameters","values":{"width":2.5}}]}));
    assert_eq!(changed["current_revision"], 3);
    assert_eq!(
        live.load_ok(json!({"command":"inspect"}))["program"]["parameters"]["width"]["value"],
        2.5
    );
}

#[test]
fn reference_compact_inspect_shares_load_shape_and_preserves_legacy_and_pending_state() {
    let scratch = Scratch::new("compact-inspect");
    let checkpoint = scratch.0.join("state.json");
    let after = scratch.0.join("after.json");
    let mut client = Client::reference();
    let commands = json!([{"command":"define_program","program":program()}]);
    client.load_ok(json!({"command":"apply","request_id":"status-seed","expected_revision":0,"commands":commands}));
    let full = client.load_ok(json!({"command":"inspect"}));
    assert_eq!(
        full,
        client.load_ok(json!({"command":"inspect","detail":"full"}))
    );
    let compact = client.load_ok(json!({"command":"inspect","detail":"compact"}));
    assert_compact(&compact, &full);
    client.load_ok(json!({"command":"save_compact","path":checkpoint}));
    let loaded = client.load_ok(
        json!({"command":"load","path":checkpoint,"expected_revision":1,"detail":"compact"}),
    );
    assert_eq!(compact, loaded);
    let pending = client.load_ok(json!({"command":"prepare","request_id":"status-preview","expected_revision":1,"detail":"compact","commands":[{"command":"check_goals","goals":[{"kind":"topology","vertices":8,"edges":12,"faces":6,"components":1,"closed_components":1}]}]}));
    assert_eq!(
        compact,
        client.load_ok(json!({"command":"inspect","detail":"compact"}))
    );
    assert_eq!(client.send(json!({"command":"inspect_program","expected_document_id":"wrong-document","expected_revision":1}))["ok"],false);
    assert_eq!(
        client.send(
            json!({"command":"load","path":checkpoint,"expected_revision":0,"detail":"compact"})
        )["ok"],
        false
    );
    assert_eq!(
        client.send(json!({"command":"inspect","detail":"invalid"}))["ok"],
        false
    );
    assert_eq!(
        compact,
        client.load_ok(json!({"command":"inspect","detail":"compact"}))
    );
    client.load_ok(json!({"command":"save_compact","path":after}));
    assert_eq!(
        std::fs::read(&checkpoint).unwrap(),
        std::fs::read(&after).unwrap()
    );
    client.load_ok(json!({"command":"commit","token":pending["token"],"detail":"compact"}));
    let replay = client.load_ok(json!({"command":"apply","request_id":"status-seed","expected_revision":0,"commands":commands}));
    assert_eq!(replay["receipt"]["revision"], 1);
    assert_eq!(replay["current_revision"], 2);
    let current = client.load_ok(json!({"command":"inspect","detail":"compact"}));
    assert_eq!(current["revision"], 2);
    assert_eq!(current["document_id"], compact["document_id"]);
    let description =
        client.load_ok(json!({"command":"describe_command","command_name":"inspect"}));
    assert_eq!(description["response_detail"]["default"], "full");
}

#[test]
fn reference_compact_inspect_handles_fresh_empty_state_and_explicit_session_routing() {
    for mode in ["asset_begin", "precise_begin"] {
        let mut client = Client::reference();
        let full = client.load_ok(json!({"command":"inspect"}));
        let compact = client.load_ok(json!({"command":"inspect","detail":"compact"}));
        assert_eq!(compact["document_id"], full["document_id"]);
        assert_eq!(compact["revision"], 0);
        assert_eq!(compact["program"], Value::Null);
        assert_eq!(compact["mesh"], json!({"vertices":0,"edges":0,"faces":0}));
        client.load_ok(json!({"command":mode,"expected_revision":0}));
        assert_eq!(
            client.send(json!({"command":"inspect","detail":"compact"}))["ok"],
            false
        );
        assert_eq!(client.send(json!({"command":"inspect"}))["ok"], false);
    }
}
