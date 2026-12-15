use super::{Client, Value, json};

fn ok(client: &mut Client, request: Value) -> Value {
    let response = client.send(request);
    assert_eq!(response["ok"], true, "{response}");
    response["result"].clone()
}

fn field<'a>(description: &'a Value, name: &str) -> &'a Value {
    description["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|field| field["name"] == name)
        .unwrap_or_else(|| panic!("missing field {name}: {description}"))
}

#[test]
fn reference_compact_command_discovery_accepts_rejected_pilot_requests_and_links_full_types() {
    let mut client = Client::reference();
    // These exact raw envelopes failed on unknown `detail` in the paired spring pilot.
    for request in [
        json!({"command":"describe_command","command_name":"prepare","detail":"compact"}),
        json!({"command":"describe_command","command_name":"set_parameters","detail":"compact"}),
        json!({"command":"describe_command","command_name":"inspect_program","detail":"compact"}),
    ] {
        let name = request["command_name"].as_str().unwrap();
        let response = client.send(request.clone());
        assert_eq!(response["ok"], true, "{response}");
        if name == "prepare" {
            assert!(serde_json::to_vec(&response).unwrap().len() + 1 < 10_000);
        }
        let compact = &response["result"];
        assert_eq!(compact["command"], name);
        assert_eq!(compact["detail"], "compact");
        assert_eq!(compact["fields_truncated"], false);
        assert_eq!(
            compact["field_count"],
            compact["fields"].as_array().unwrap().len()
        );
        assert!(compact["field_scope"].is_string());
        for field in compact["fields"].as_array().unwrap() {
            assert!(field["name"].is_string());
            assert!(field["required"].is_boolean());
            assert!(field["type"].is_string());
        }
        assert!(compact.get("request_schema").is_none());
        assert!(compact.get("result_payload_schema").is_none());
        assert!(!compact.to_string().contains("\"$defs\""));
        assert!(!compact.to_string().contains("\"$ref\""));
        let required = match name {
            "prepare" => vec!["expected_revision", "commands"],
            "set_parameters" => vec!["values"],
            "inspect_program" => vec!["expected_document_id", "expected_revision"],
            _ => unreachable!(),
        };
        for name in required {
            assert_eq!(field(compact, name)["required"], true);
        }
        let scope = if name == "set_parameters" {
            "transaction"
        } else {
            "top_level"
        };
        assert_eq!(compact["scope"], scope);
        assert_eq!(
            compact["full_description"],
            json!({"command":"describe_command","command_name":name,"scope":scope,"detail":"full"})
        );
        let full = ok(&mut client, compact["full_description"].clone());
        assert_eq!(
            full["request_schema"]["properties"]["command"]["const"],
            name
        );
        assert_eq!(
            full,
            ok(
                &mut client,
                json!({"command":"describe_command","command_name":name})
            )
        );
        if name == "set_parameters" {
            assert_eq!(
                compact["envelope"],
                json!({"commands":["apply","prepare"],"payload_field":"commands"})
            );
            assert!(full["request_schema"]["properties"]["values"].is_object());
        } else if name == "inspect_program" {
            assert!(full["result_payload_schema"].is_object());
        }
        assert!(compact["next_requests"].is_array());
    }
}

#[test]
fn reference_compact_command_discovery_disambiguates_names_without_disturbing_preview() {
    let mut client = Client::reference();
    ok(
        &mut client,
        json!({"command":"apply","request_id":"box","expected_revision":0,"commands":[{"command":"define_program","program":{"version":1,"parameters":{"width":{"value":2.0,"min":1.0,"max":4.0}},"steps":[{"name":"body","action":{"kind":"box","size":[{"parameter":"width"},2.0,2.0]}}]}}]}),
    );
    let before = ok(&mut client, json!({"command":"inspect"}));
    let preview = ok(
        &mut client,
        json!({"command":"prepare","request_id":"candidate","expected_revision":1,"commands":[{"command":"set_parameters","values":{"width":3.0}}]}),
    );
    let automatic = ok(
        &mut client,
        json!({"command":"describe_command","command_name":"select_normal","detail":"compact"}),
    );
    let top = ok(
        &mut client,
        json!({"command":"describe_command","command_name":"select_normal","scope":"top_level","detail":"compact"}),
    );
    assert_eq!(automatic, top);
    assert_eq!(field(&top, "expected_revision")["required"], true);
    let nested = ok(
        &mut client,
        json!({"command":"describe_command","command_name":"select_normal","scope":"transaction","detail":"compact"}),
    );
    assert_eq!(nested["scope"], "transaction");
    assert!(
        nested["fields"]
            .as_array()
            .unwrap()
            .iter()
            .all(|field| field["name"] != "expected_revision" && field["name"] != "request_id")
    );
    assert_eq!(field(&nested, "normal")["required"], true);
    let full = ok(&mut client, nested["full_description"].clone());
    assert!(
        full["request_schema"]["properties"]
            .get("request_id")
            .is_none()
    );
    for request in [
        json!({"command":"describe_command","command_name":"not_a_command","detail":"compact"}),
        json!({"command":"describe_command","command_name":"not_a_command","scope":"transaction","detail":"compact"}),
        json!({"command":"describe_command","command_name":"set_parameters","scope":"top_level","detail":"compact"}),
    ] {
        let rejected = client.send(request);
        assert_eq!(rejected["ok"], false, "{rejected}");
        assert!(
            rejected["error"]
                .as_str()
                .unwrap()
                .contains("unknown command"),
            "{rejected}"
        );
    }
    assert_eq!(ok(&mut client, json!({"command":"inspect"})), before);
    let committed = ok(
        &mut client,
        json!({"command":"commit","token":preview["token"]}),
    );
    assert_eq!(committed["current_revision"], 2);
    let after = ok(&mut client, json!({"command":"inspect"}));
    assert_eq!(after["program"]["parameters"]["width"]["value"], 3.0);
}
