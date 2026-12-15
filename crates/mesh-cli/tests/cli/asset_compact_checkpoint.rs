use super::{Client, Value, json};
fn ok(c: &mut Client, q: Value) -> Value {
    let r = c.send(q);
    assert_eq!(r["ok"], true, "{r}");
    r["result"].clone()
}
#[test]
fn reference_asset_compact_checkpoint_full_history_and_bad_input_atomicity() {
    let dir = std::env::temp_dir().join(format!(
        "mesh-asset-compact-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let pretty = dir.join("pretty.json");
    let compact = dir.join("compact.json");
    let bad = dir.join("bad.json");
    let mut c = Client::reference();
    for name in ["asset_save", "asset_save_compact"] {
        for detail in ["compact", "full"] {
            let d = ok(
                &mut c,
                json!({"command":"describe_command","command_name":name,"detail":detail}),
            );
            assert_eq!(d["checkpoint"]["history_policy"], "full");
            assert_eq!(d["checkpoint"]["historical_replay_retained"], true);
            assert_eq!(
                d["checkpoint"]["encoding"],
                if name == "asset_save" {
                    "pretty_json"
                } else {
                    "compact_json"
                }
            );
            ok(&mut c, d["next_requests"][0].clone());
        }
    }
    assert_eq!(
        c.send(json!({"command":"asset_save_compact","path":compact}))["ok"],
        false
    );
    ok(
        &mut c,
        json!({"command":"asset_begin","expected_revision":0}),
    );
    let program = json!({"version":1,"parameters":{"width":{"value":2,"min":1,"max":4}},"steps":[{"name":"body","action":{"kind":"box","size":[{"parameter":"width"},2,2]}}]});
    ok(
        &mut c,
        json!({"command":"asset_apply","request_id":"seed","expected_revision":0,"commands":[{"command":"define_part","name":"body","program":program}]}),
    );
    let commands = json!([{"command":"edit_part","part":"body","commands":[{"command":"set_parameters","values":{"width":3}}]}]);
    ok(
        &mut c,
        json!({"command":"asset_apply","request_id":"resize","expected_revision":1,"commands":commands}),
    );
    ok(
        &mut c,
        json!({"command":"asset_undo","expected_revision":2}),
    );
    let before = ok(&mut c, json!({"command":"asset_inspect"}));
    let a = ok(&mut c, json!({"command":"asset_save","path":pretty}));
    let b = ok(
        &mut c,
        json!({"command":"asset_save_compact","path":compact}),
    );
    assert_eq!(a["asset_id"], b["asset_id"]);
    assert_eq!(a["revision"], b["revision"]);
    assert_eq!(a["format"], b["format"]);
    let pretty_text = std::fs::read_to_string(&pretty).unwrap();
    let compact_text = std::fs::read_to_string(&compact).unwrap();
    assert!(compact_text.len() < pretty_text.len());
    assert!(!compact_text.contains('\n'));
    let value: Value = serde_json::from_str(&pretty_text).unwrap();
    assert_eq!(value, serde_json::from_str::<Value>(&compact_text).unwrap());
    // The pretty checkpoint remains byte-identical on another save.
    ok(&mut c, json!({"command":"asset_save","path":pretty}));
    assert_eq!(std::fs::read_to_string(&pretty).unwrap(), pretty_text);
    assert_eq!(ok(&mut c, json!({"command":"asset_inspect"})), before);
    assert_eq!(c.send(json!({"command":"asset_save_compact","path":dir.join("missing-parent/checkpoint.json")}))["ok"],false);
    std::fs::write(&bad, "{not-json").unwrap();
    assert_eq!(
        c.send(json!({"command":"asset_load","path":bad,"expected_revision":3}))["ok"],
        false
    );
    assert_eq!(
        c.send(json!({"command":"asset_save_compact","path":compact,"encoding":"compact"}))["ok"],
        false
    );
    assert_eq!(std::fs::read_to_string(&compact).unwrap(), compact_text);
    assert_eq!(ok(&mut c, json!({"command":"asset_inspect"})), before);
    ok(
        &mut c,
        json!({"command":"asset_load","path":compact,"expected_revision":3}),
    );
    assert_eq!(ok(&mut c, json!({"command":"asset_inspect"})), before);
    ok(
        &mut c,
        json!({"command":"asset_redo","expected_revision":3}),
    );
    let replay = ok(
        &mut c,
        json!({"command":"asset_apply","request_id":"resize","expected_revision":1,"commands":commands}),
    );
    assert_eq!(replay["receipt"]["replayed"], true);
    assert_eq!(
        ok(
            &mut c,
            json!({"command":"asset_inspect","detail":"compact"})
        )["revision"],
        4
    );
    std::fs::remove_dir_all(dir).unwrap();
}
