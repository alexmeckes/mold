use super::{Client, Value, json};

fn ok(client: &mut Client, request: Value) -> Value {
    let mut response = client.send(request);
    assert_eq!(response["ok"], true, "{response}");
    response["result"].take()
}

#[test]
fn compact_capabilities_match_only_the_active_session() {
    for mode in ["ordinary", "asset", "precise"] {
        let mut client = Client::reference();
        if mode != "ordinary" {
            ok(
                &mut client,
                json!({"command":format!("{mode}_begin"),"expected_revision":0}),
            );
        }
        let compact = ok(
            &mut client,
            json!({"command":"capabilities","detail":"compact"}),
        );
        assert!(serde_json::to_vec(&compact).unwrap().len() < 1024);
        let full = ok(&mut client, json!({"command":"capabilities"}));
        assert_eq!(
            full,
            ok(
                &mut client,
                json!({"command":"capabilities","detail":"full"})
            )
        );
        assert!(full["operations"].is_array());
        assert_eq!(full["backend"], "explicit-reference");
        assert_eq!(full.get("adapter"), Some(&Value::Null));
        let mut expected = json!({
            "session_mode":mode, "backend":full["backend"], "adapter":full["adapter"]
        });
        if mode == "ordinary" {
            assert_eq!(
                full["full_history_checkpoint"]["compact_command"],
                "save_compact"
            );
            expected["full_history_checkpoint"] = full["full_history_checkpoint"].clone();
        } else {
            assert!(full.get("full_history_checkpoint").is_none());
            assert_eq!(client.send(json!({"command":"inspect"}))["ok"], false);
        }
        assert_eq!(compact, expected);
    }
}

#[test]
fn compact_capabilities_detail_is_strict_and_discoverable() {
    let mut client = Client::reference();
    for request in [
        json!({"command":"capabilities","detail":"short"}),
        json!({"command":"capabilities","detail":null}),
        json!({"command":"capabilities","detail":true}),
        json!({"command":"capabilities","detail":{"compact":null}}),
        json!({"command":"capabilities","detail":"compact","unknown":1}),
    ] {
        assert_eq!(client.send(request)["ok"], false);
    }
    let compact = ok(
        &mut client,
        json!({
            "command":"describe_command","command_name":"capabilities","detail":"compact"
        }),
    );
    assert!(
        compact["fields"]
            .as_array()
            .unwrap()
            .iter()
            .any(|field| field["name"] == "detail" && field["required"] == false)
    );
    let full = ok(&mut client, compact["full_description"].clone());
    assert_eq!(full["response_detail"], compact["response_detail"]);
    assert_eq!(full["response_detail"]["default"], "full");
    assert!(
        full["response_detail"]["compact"]
            .as_str()
            .unwrap()
            .contains("full_history_checkpoint")
    );
    let schema = &full["request_schema"];
    assert_eq!(schema["properties"]["detail"]["default"], "full");
    assert_eq!(
        schema["$defs"]["CapabilitiesDetail"]["enum"],
        json!(["full", "compact", "core_v2"])
    );
    assert_eq!(schema["additionalProperties"], false);
    let core_v2 = ok(
        &mut client,
        json!({"command":"capabilities","detail":"core_v2"}),
    );
    assert_eq!(core_v2["detail"], "core_v2");
    assert_eq!(core_v2["session_mode"], "ordinary");
    assert!(core_v2["core_v2_operations"].is_array());
    assert!(core_v2["domain_packs"].is_object());
}
