use super::{Client, Value, json};
fn commands() -> Value {
    json!([
     {"command":"operation","operation":{"kind":"primitive","parameters":{"kind":"box","size":[2,2,2]}},"output_prefix":"box"},
     {"command":"check_goals","goals":[{"kind":"topology","vertices":8,"edges":12,"faces":6,"components":1,"closed_components":1}]}
    ])
}
fn ok(c: &mut Client, request: Value) -> Value {
    let response = c.send(request);
    assert_eq!(response["ok"], true, "{response}");
    response["result"].clone()
}
#[test]
fn reference_apply_compact_defaults_parity_and_historical_replay() {
    let mut full = Client::reference();
    let mut compact = Client::reference();
    let request =
        json!({"command":"apply","request_id":"seed","expected_revision":0,"commands":commands()});
    let receipt = ok(&mut full, request.clone());
    let mut explicit_full = Client::reference();
    let mut full_request = request.clone();
    full_request["detail"] = json!("full");
    assert_eq!(ok(&mut explicit_full, full_request), receipt);
    let mut small = request.clone();
    small["detail"] = json!("compact");
    let summary = ok(&mut compact, small.clone());
    assert_eq!(summary["detail"], "compact");
    assert!(summary["difference"].is_null());
    for field in ["request_id", "revision", "backend", "replayed"] {
        assert_eq!(summary["receipt"][field], receipt["receipt"][field]);
    }
    assert_eq!(
        summary["receipt"]["provenance_count"],
        receipt["receipt"]["provenance"].as_array().unwrap().len()
    );
    assert_eq!(summary["receipt"]["goals"]["passed"], true);
    assert_eq!(
        ok(&mut full, json!({"command":"get_mesh"})),
        ok(&mut compact, json!({"command":"get_mesh"}))
    );
    let mut replay = request.clone();
    replay["detail"] = json!("full");
    let replay = ok(&mut compact, replay);
    assert_eq!(replay["receipt"]["replayed"], true);
    assert_eq!(replay["receipt"]["goals"], receipt["receipt"]["goals"]);
    ok(
        &mut compact,
        json!({"command":"apply","request_id":"later","expected_revision":1,"commands":[{"command":"check_goals","goals":[]}]}),
    );
    let before = ok(&mut compact, json!({"command":"inspect"}));
    let historical = ok(&mut compact, small);
    assert_eq!(historical["receipt"]["revision"], 1);
    assert_eq!(historical["current_revision"], 2);
    assert_eq!(historical["receipt"]["replayed"], true);
    assert_eq!(historical["receipt"]["goals"], summary["receipt"]["goals"]);
    for bad in [
        json!({"command":"apply","detail":"invalid","request_id":"bad","expected_revision":2,"commands":[]}),
        json!({"command":"apply","detail":"compact","request_id":"stale","expected_revision":0,"commands":[]}),
        json!({"command":"apply","detail":"compact","request_id":"seed","expected_revision":0,"commands":[]}),
        json!({"command":"apply","detail":"compact","request_id":"goal-fail","expected_revision":2,"commands":[{"command":"check_goals","goals":[{"kind":"topology","vertices":0,"edges":0,"faces":0,"components":0,"closed_components":0}]}]}),
    ] {
        let response = compact.send(bad);
        assert_eq!(response["ok"], false, "{response}");
        assert_eq!(ok(&mut compact, json!({"command":"inspect"})), before);
    }
    let description = ok(
        &mut compact,
        json!({"command":"describe_command","command_name":"apply"}),
    );
    assert_eq!(description["response_detail"]["default"], "full");
}
