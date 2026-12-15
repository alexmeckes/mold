use super::{Client, Value, json};

fn ok(client: &mut Client, request: Value) -> Value {
    let response = client.send(request);
    assert_eq!(response["ok"], true, "{response}");
    response["result"].clone()
}

fn program() -> Value {
    json!({"version":1,"parameters":{"width":{"value":2.0,"min":1.0,"max":4.0}},"steps":[
        {"name":"z_body","action":{"kind":"box","size":[{"parameter":"width"},2.0,2.0]}},
        {"name":"path_resource","action":{"kind":"define_path","points":[[0,0,0],[0,0,2]]}},
        {"name":"curve_resource","action":{"kind":"define_curve","spans":[{"control_points":[[0,0,0],[0,0,1],[0,0,2],[0,0,3]],"segments":3}]}},
        {"name":"profile_resource","action":{"kind":"define_profile","outer":{"kind":"rectangle","center":[0,0],"size":[1,1]},"holes":[]}},
        {"name":"open_resource","action":{"kind":"define_open_section","points":[[-1,0],[1,0]]}}
    ]})
}

fn request(identity: &Value, revision: u64, detail: Option<&str>) -> Value {
    let mut request = json!({"command":"inspect_program","expected_document_id":identity,"expected_revision":revision});
    if let Some(detail) = detail {
        request["detail"] = json!(detail);
    }
    request
}

fn build(client: &mut Client) -> Value {
    ok(
        client,
        json!({"command":"apply","request_id":"program","expected_revision":0,"commands":[{"command":"define_program","program":program()}]}),
    );
    ok(client, json!({"command":"inspect"}))
}

#[test]
fn reference_inspect_program_reports_ordered_resources_and_exact_definition() {
    let mut client = Client::reference();
    let state = build(&mut client);
    let identity = &state["document_id"];
    let expected: mesh_document::program::Program = serde_json::from_value(program()).unwrap();
    let expected = serde_json::to_value(expected).unwrap();
    let compact = ok(&mut client, request(identity, 1, None));
    assert_eq!(
        compact,
        ok(&mut client, request(identity, 1, Some("compact")))
    );
    assert_eq!(compact["document_id"], *identity);
    assert_eq!(compact["revision"], 1);
    assert_eq!(compact["detail"], "compact");
    assert!(compact.get("mesh").is_none());
    assert_eq!(compact["program"]["version"], 1);
    assert_eq!(compact["program"]["parameters"], expected["parameters"]);
    assert_eq!(compact["program"]["step_count"], 5);
    assert_eq!(
        compact["program"]["steps"],
        json!([
            {"name":"z_body","resource_kind":null},
            {"name":"path_resource","resource_kind":"path"},
            {"name":"curve_resource","resource_kind":"curve"},
            {"name":"profile_resource","resource_kind":"profile"},
            {"name":"open_resource","resource_kind":"open_section"}
        ])
    );
    let full = ok(&mut client, request(identity, 1, Some("full")));
    assert_eq!(full["detail"], "full");
    assert_eq!(full["program"], expected);
    assert_eq!(full["program"], state["program"]);
    assert!(full.get("mesh").is_none());

    ok(
        &mut client,
        json!({"command":"apply","request_id":"width","expected_revision":1,"commands":[{"command":"set_parameters","values":{"width":4.0}}]}),
    );
    let mut updated = expected;
    updated["parameters"]["width"]["value"] = json!(4.0);
    let full = ok(&mut client, request(identity, 2, Some("full")));
    assert_eq!(full["program"], updated);
    assert_eq!(
        full["program"],
        ok(&mut client, json!({"command":"inspect"}))["program"]
    );
    let compact = ok(&mut client, request(identity, 2, Some("compact")));
    assert_eq!(
        compact["program"]["parameters"]["width"],
        json!({"value":4.0,"min":1.0,"max":4.0})
    );
    assert_eq!(compact["program"]["steps"].as_array().unwrap().len(), 5);
}

#[test]
fn reference_inspect_program_guards_identity_revision_and_keeps_private_candidate() {
    let mut client = Client::reference();
    let initial = ok(&mut client, json!({"command":"inspect"}));
    let identity = initial["document_id"].clone();
    for detail in [None, Some("compact"), Some("full")] {
        let report = ok(&mut client, request(&identity, 0, detail));
        assert!(report["program"].is_null());
    }
    let state = build(&mut client);
    let prepared = ok(
        &mut client,
        json!({"command":"prepare","request_id":"private-width","expected_revision":1,"commands":[{"command":"set_parameters","values":{"width":3.0}}]}),
    );
    let published = ok(&mut client, request(&identity, 1, Some("full")));
    assert_eq!(published["program"], state["program"]);
    assert_eq!(published["program"]["parameters"]["width"]["value"], 2.0);

    let mut other = Client::reference();
    let foreign = ok(&mut other, json!({"command":"inspect"}))["document_id"].clone();
    let wrong_identity = client.send(request(&foreign, 0, None));
    assert_eq!(wrong_identity["ok"], false, "{wrong_identity}");
    assert!(
        wrong_identity["error"]
            .as_str()
            .unwrap()
            .contains("another document"),
        "{wrong_identity}"
    );
    let stale = client.send(request(&identity, 0, None));
    assert_eq!(stale["ok"], false, "{stale}");
    assert_eq!(stale["diagnostic"]["code"], "stale_revision");
    assert_eq!(ok(&mut client, json!({"command":"inspect"})), state);
    let committed = ok(
        &mut client,
        json!({"command":"commit","token":prepared["token"]}),
    );
    assert_eq!(committed["current_revision"], 2);
    let report = ok(&mut client, request(&identity, 2, Some("full")));
    assert_eq!(report["program"]["parameters"]["width"]["value"], 3.0);
}

#[test]
fn reference_inspect_program_rejects_asset_and_precise_sessions() {
    for (begin, message) in [
        ("asset_begin", "asset document active"),
        ("precise_begin", "precise document active"),
    ] {
        let mut client = Client::reference();
        let identity = ok(&mut client, json!({"command":"inspect"}))["document_id"].clone();
        ok(&mut client, json!({"command":begin,"expected_revision":0}));
        for detail in [None, Some("compact"), Some("full")] {
            let response = client.send(request(&identity, 0, detail));
            assert_eq!(response["ok"], false, "{response}");
            assert!(
                response["error"].as_str().unwrap().contains(message),
                "{response}"
            );
        }
    }
}
