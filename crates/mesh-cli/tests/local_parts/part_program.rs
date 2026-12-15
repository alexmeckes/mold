use super::*;

#[test]
fn asset_part_program_reads_the_published_named_source_and_checks_the_asset_stamp() {
    let mut client = Client::reference();
    create(&mut client);
    let status = client.ok(json!({"command":"asset_inspect","detail":"compact"}));
    let lookup = json!({
        "command":"asset_inspect_part_program", "part":"shell",
        "expected_asset_id":status["asset_id"], "expected_revision":status["revision"]
    });
    let response = client.ok(lookup.clone());
    assert_eq!(response["asset_id"], status["asset_id"]);
    assert_eq!(response["revision"], status["revision"]);
    assert_eq!(response["part"], "shell");
    let source = &response["source"];
    assert_eq!(
        source["document_id"],
        status["parts"]["shell"]["document_id"]
    );
    assert_eq!(source["revision"], status["parts"]["shell"]["revision"]);
    assert_eq!(source["detail"], "compact");
    assert_eq!(source["program"]["parameters"], program()["parameters"]);
    assert_eq!(source["program"]["steps"][0]["name"], "body");
    assert!(source["program"]["steps"][0].get("action").is_none());
    let mut full = lookup.clone();
    full["detail"] = json!("full");
    let published = client.ok(json!({"command":"asset_inspect"}));
    assert_eq!(
        client.ok(full)["source"]["program"],
        published["parts"]["shell"]["program"]
    );

    let commands =
        json!([{"command":"edit_part","part":"shell","commands":[{"command":"bake_program"}]}]);
    let prepared =
        client.ok(json!({"command":"asset_prepare","expected_revision":1,"commands":commands}));
    for (key, invalid) in [
        ("expected_asset_id", json!("another-asset")),
        ("expected_revision", json!(0)),
        ("part", json!("absent")),
    ] {
        let mut bad = lookup.clone();
        bad[key] = invalid;
        assert_eq!(client.send(bad)["ok"], false);
    }
    assert_eq!(client.ok(lookup.clone()), response);
    client
        .ok(json!({"command":"asset_commit","request_id":"bake-shell","token":prepared["token"]}));
    assert_eq!(client.send(lookup.clone())["ok"], false);
    let mut revised = lookup;
    revised["expected_revision"] = json!(2);
    assert!(client.ok(revised)["source"]["program"].is_null());
}
