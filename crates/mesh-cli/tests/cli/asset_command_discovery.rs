use super::{Client, Value, json};
fn ok(c: &mut Client, q: Value) -> Value {
    let r = c.send(q);
    assert_eq!(r["ok"], true, "{r}");
    r["result"].clone()
}
#[test]
fn reference_asset_transaction_discovery_all_variants_and_actionable_followups() {
    let mut c = Client::reference();
    let schema =
        serde_json::to_value(schemars::schema_for!(mesh_document::local_parts::Command)).unwrap();
    let variants = schema["oneOf"].as_array().unwrap();
    assert_eq!(variants.len(), 11);
    for variant in variants {
        let name = variant["properties"]["command"]["const"].as_str().unwrap();
        let compact = ok(
            &mut c,
            json!({"command":"describe_command","command_name":name,"scope":"asset_transaction","detail":"compact"}),
        );
        assert_eq!(compact["scope"], "asset_transaction");
        assert_eq!(compact["requires_asset_session"], true);
        assert_eq!(
            compact["envelope"]["commands"],
            json!(["asset_apply", "asset_preview", "asset_prepare"])
        );
        assert_eq!(compact["envelope"]["payload_field"], "commands");
        assert!(compact.get("request_schema").is_none());
        assert!(serde_json::to_vec(&compact).unwrap().len() < 8000);
        let full = ok(&mut c, compact["full_description"].clone());
        assert_eq!(
            full["request_schema"]["properties"]["command"]["const"],
            name
        );
        assert_eq!(full["request_schema"]["required"], variant["required"]);
        assert_eq!(full["scope"], "asset_transaction");
        assert_eq!(
            ok(
                &mut c,
                json!({"command":"describe_command","name":name,"detail":"compact"})
            ),
            compact
        );
        for request in compact["next_requests"].as_array().into_iter().flatten() {
            ok(&mut c, request.clone());
        }
    }
    for detail in ["compact", "full"] {
        let outer = ok(
            &mut c,
            json!({"command":"describe_command","command_name":"asset_apply","detail":detail}),
        );
        assert_eq!(outer["next_requests"].as_array().unwrap().len(), 3);
        for request in outer["next_requests"].as_array().unwrap() {
            assert_eq!(ok(&mut c, request.clone())["scope"], "asset_transaction");
        }
        let patterns = ok(
            &mut c,
            json!({"command":"describe_command","command_name":"set_patterns","scope":"asset_transaction","detail":detail}),
        );
        assert_eq!(
            patterns["analytic_clothoid_patterns"],
            outer["analytic_clothoid_patterns"]
        );
        assert_eq!(
            patterns["next_requests"],
            json!([{"command":"describe_command","command_name":"asset_inspect_path_pattern","scope":"top_level","detail":"compact"}])
        );
        let edit = ok(
            &mut c,
            json!({"command":"describe_command","command_name":"edit_part","scope":"asset_transaction","detail":detail}),
        );
        assert_eq!(edit["nested_document_commands"]["scope"], "transaction");
    }
}
#[test]
fn reference_asset_transaction_discovery_scope_modes_and_no_execution_aliases() {
    for begin in [None, Some("asset_begin"), Some("precise_begin")] {
        let mut c = Client::reference();
        if let Some(begin) = begin {
            ok(&mut c, json!({"command":begin,"expected_revision":0}));
        }
        for detail in ["compact", "full"] {
            for (name, scope) in [
                ("select_normal", "top_level"),
                ("set_parameters", "transaction"),
                ("asset_apply", "top_level"),
                ("precise_apply", "top_level"),
                ("set_patterns", "asset_transaction"),
            ] {
                let auto = ok(
                    &mut c,
                    json!({"command":"describe_command","command_name":name,"detail":detail}),
                );
                let explicit = ok(
                    &mut c,
                    json!({"command":"describe_command","command_name":name,"scope":scope,"detail":detail}),
                );
                assert_eq!(auto, explicit);
                if detail == "compact" || scope != "top_level" {
                    assert_eq!(auto["scope"], scope);
                }
            }
            for (name, scope) in [
                ("set_patterns", "top_level"),
                ("set_patterns", "transaction"),
                ("set_parameters", "asset_transaction"),
                ("asset_apply", "asset_transaction"),
                ("precise_apply", "asset_transaction"),
                ("invented", "asset_transaction"),
            ] {
                let r=c.send(json!({"command":"describe_command","command_name":name,"scope":scope,"detail":detail}));
                assert_eq!(r["ok"], false, "{r}");
                assert_eq!(r["diagnostic"]["code"], "unknown_command");
            }
        }
        if begin == Some("asset_begin") {
            assert_eq!(
                ok(
                    &mut c,
                    json!({"command":"asset_inspect","detail":"compact"})
                )["revision"],
                0
            );
        } else if begin.is_none() {
            assert_eq!(
                ok(&mut c, json!({"command":"inspect","detail":"compact"}))["revision"],
                0
            );
            assert_eq!(
                c.send(json!({"command":"set_patterns","patterns":[]}))["ok"],
                false
            );
        }
    }
}
