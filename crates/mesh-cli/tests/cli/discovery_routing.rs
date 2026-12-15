use super::{Client, Value, json};

fn ok(client: &mut Client, request: Value) -> Value {
    let response = client.send(request);
    assert_eq!(response["ok"], true, "{response}");
    response["result"].clone()
}

#[test]
fn reference_nested_command_discovery_examples_prepare_and_publish() {
    for name in ["set_parameters", "check_goals"] {
        let mut client = Client::reference();
        let description = ok(
            &mut client,
            json!({"command":"describe_command","command_name":name}),
        );
        assert_eq!(description["command"], name);
        assert_eq!(description["scope"], "transaction");
        assert_eq!(
            description["envelope"]["commands"],
            json!(["apply", "prepare"])
        );
        assert_eq!(description["envelope"]["payload_field"], "commands");
        assert_eq!(description["requires_ordinary_session"], true);
        assert_eq!(
            description["request_schema"]["properties"]["command"]["const"],
            name
        );
        assert!(
            description["request_schema"]["properties"][if name == "set_parameters" {
                "values"
            } else {
                "goals"
            }]
            .is_object()
        );
        assert!(description["example_requirements"].is_string());

        // Execute the advertised fixture and envelope, not an independently authored substitute.
        ok(&mut client, description["example_setup"].clone());
        let before = ok(&mut client, json!({"command":"get_mesh"}));
        let example = description["example"].clone();
        assert_eq!(example["command"], "prepare");
        assert!(
            example["commands"]
                .as_array()
                .unwrap()
                .iter()
                .any(|command| command["command"] == name)
        );
        let prepared = ok(&mut client, example);
        assert_eq!(prepared["goals"]["passed"], true);
        assert_eq!(before, ok(&mut client, json!({"command":"get_mesh"})));
        let committed = ok(
            &mut client,
            json!({"command":"commit","token":prepared["token"]}),
        );
        assert_eq!(committed["current_revision"], 2);
        let inspected = ok(&mut client, json!({"command":"inspect"}));
        assert_eq!(inspected["mesh"]["vertices"], 8);
        assert_eq!(inspected["mesh"]["edges"], 12);
        assert_eq!(inspected["mesh"]["faces"], 6);
        assert_eq!(inspected["program"]["parameters"]["width"]["value"], 5.0);
        assert_eq!(inspected["mesh"]["signed_volume"], 30.0);
    }
}

#[test]
fn reference_command_discovery_preserves_top_level_and_disambiguates_collision() {
    let mut client = Client::reference();
    for name in ["prepare", "select_normal"] {
        let automatic = ok(
            &mut client,
            json!({"command":"describe_command","command_name":name}),
        );
        let explicit = ok(
            &mut client,
            json!({"command":"describe_command","command_name":name,"scope":"top_level"}),
        );
        assert_eq!(automatic, explicit);
        assert!(automatic["request_schema"]["properties"]["request_id"].is_object());
        assert!(
            automatic["request_schema"]["required"]
                .as_array()
                .unwrap()
                .contains(&json!("expected_revision"))
        );
    }
    let nested = ok(
        &mut client,
        json!({"command":"describe_command","command_name":"select_normal","scope":"transaction"}),
    );
    assert_eq!(nested["scope"], "transaction");
    assert!(
        nested["request_schema"]["properties"]
            .get("request_id")
            .is_none()
    );
    assert!(nested["request_schema"]["properties"]["normal"].is_object());
    let automatic = ok(
        &mut client,
        json!({"command":"describe_command","name":"set_parameters"}),
    );
    let explicit = ok(
        &mut client,
        json!({"command":"describe_command","command_name":"set_parameters","scope":"transaction"}),
    );
    assert_eq!(automatic, explicit);

    for request in [
        json!({"command":"describe_command","command_name":"not_a_command"}),
        json!({"command":"describe_command","command_name":"not_a_command","scope":"transaction"}),
        json!({"command":"describe_command","command_name":"set_parameters","scope":"top_level"}),
        json!({"command":"describe_command","command_name":"prepare","scope":"transaction"}),
    ] {
        let response = client.send(request);
        assert_eq!(response["ok"], false, "{response}");
        assert!(
            response.to_string().contains("unknown command"),
            "{response}"
        );
    }
}

#[test]
fn reference_document_path_reads_published_program_with_identity_guards() {
    let mut client = Client::reference();
    let initial = ok(&mut client, json!({"command":"inspect"}));
    let program = json!({"version":1,"parameters":{"length":{"value":2.0,"min":1.0,"max":4.0}},"steps":[{"name":"path","action":{"kind":"define_path","points":[[0.0,0.0,0.0],[{"parameter":"length"},0.0,0.0]]}}]});
    let mut request = json!({"command":"inspect_document_path","expected_document_id":initial["document_id"],"expected_revision":0,"name":"path","distances":[0.0,1.0,2.0]});
    assert_eq!(client.send(request.clone())["ok"], false);
    ok(
        &mut client,
        json!({"command":"apply","request_id":"document-path-define","expected_revision":0,"commands":[{"command":"define_program","program":program}]}),
    );
    request["expected_revision"] = json!(1);
    let before = ok(&mut client, json!({"command":"inspect"}));
    let report = ok(&mut client, request.clone());
    let prospective = ok(
        &mut client,
        json!({"command":"inspect_program_path","program":program,"name":"path","distances":[0.0,1.0,2.0]}),
    );
    assert_eq!(report["report"], prospective["report"]);
    assert_eq!(report["document_id"], before["document_id"]);
    assert_eq!(report["revision"], 1);
    assert_eq!(report["published"], false);
    assert_eq!(report["executor"], "cpu_diagnostic");
    for (field, value) in [
        ("expected_document_id", json!("different-document")),
        ("expected_revision", json!(0)),
        ("name", json!("missing")),
        ("distances", json!([2.1])),
        ("distances", json!(vec![0.0; 514])),
    ] {
        let mut invalid = request.clone();
        invalid[field] = value;
        assert_eq!(client.send(invalid)["ok"], false);
    }
    let prepared = ok(
        &mut client,
        json!({"command":"prepare","request_id":"document-path-edit","expected_revision":1,"commands":[{"command":"set_parameters","values":{"length":3.0}}]}),
    );
    assert_eq!(ok(&mut client, request.clone()), report);
    assert_eq!(ok(&mut client, json!({"command":"inspect"})), before);
    ok(
        &mut client,
        json!({"command":"commit","token":prepared["token"]}),
    );
    assert_eq!(client.send(request.clone())["ok"], false);
    request["expected_revision"] = json!(2);
    let committed = ok(&mut client, request.clone());
    assert_eq!(committed["report"]["length"], 3.0);
    let scratch = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/local")
        .join(format!(
            "document-path-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
    std::fs::create_dir_all(&scratch).unwrap();
    let checkpoint = scratch.join("state.native.json");
    ok(
        &mut client,
        json!({"command":"save_compact","path":checkpoint}),
    );
    let mut reopened = Client::reference();
    // A real independent document at revision zero must not satisfy the saved identity.
    let mut other_request = request.clone();
    other_request["expected_revision"] = json!(0);
    assert_eq!(reopened.send(other_request)["ok"], false);
    let loaded = ok(
        &mut reopened,
        json!({"command":"load","path":checkpoint,"expected_revision":0,"detail":"compact"}),
    );
    assert_eq!(loaded["document_id"], committed["document_id"]);
    assert!(loaded["program"].get("steps").is_none());
    assert_eq!(ok(&mut reopened, request), committed);
    std::fs::remove_dir_all(scratch).unwrap();
}

#[test]
fn reference_document_path_discovery_distinguishes_active_and_prospective_sources() {
    let mut client = Client::reference();
    let description = ok(
        &mut client,
        json!({"command":"describe_command","command_name":"inspect_document_path"}),
    );
    assert_eq!(description["payload_field"], "report");
    assert!(description["result_payload_schema"]["properties"]["points"].is_object());
    assert_eq!(description["execution"]["read_only"], true);
    for name in ["define_arc", "define_helix"] {
        let compact = ok(
            &mut client,
            json!({"command":"describe_operation","operation":name,"detail":"compact"}),
        );
        assert_eq!(compact["inspection"]["command"], "inspect_program_path");
        assert!(
            compact["inspection"]["source"]
                .as_str()
                .unwrap()
                .contains("prospective")
        );
        assert_eq!(
            compact["active_inspection"]["command"],
            "inspect_document_path"
        );
    }
    for begin in ["asset_begin", "precise_begin"] {
        let mut other = Client::reference();
        ok(&mut other, json!({"command":begin,"expected_revision":0}));
        assert_eq!(other.send(json!({"command":"inspect_document_path","expected_document_id":"ignored","expected_revision":0,"name":"path"}))["ok"], false);
    }
}
