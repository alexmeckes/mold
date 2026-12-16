use super::{Client, Value, json};

fn ok(client: &mut Client, request: Value) -> Value {
    let response = client.send(request);
    assert_eq!(response["ok"], true, "{response}");
    response["result"].clone()
}
#[test]
fn reference_operation_search_routes_recorded_failures_to_canonical_typed_forms() {
    let mut client = Client::reference();
    let original = ok(&mut client, json!({"command":"inspect","detail":"compact"}));
    for rejected in ["define_catenary_path", "define_circle"] {
        let failed = client
            .send(json!({"command":"describe_operation","operation":rejected,"detail":"compact"}));
        assert_eq!(failed["ok"], false);
        assert_eq!(failed["diagnostic"]["code"], "unknown_operation");
        assert_eq!(failed["diagnostic"]["operation"], rejected);
        assert!(
            failed["diagnostic"]["suggestions"]
                .as_array()
                .unwrap()
                .len()
                <= 3
        );
        let found = ok(&mut client, failed["diagnostic"]["search_request"].clone());
        assert_eq!(found["read_only"], true);
        assert_eq!(found["scope"], "ordinary");
        assert_eq!(found["applicable"], true);
        if rejected == "define_catenary_path" {
            assert_eq!(found["results"][0]["operation"], "define_catenary");
            assert_eq!(found["results"][0]["scope"], "program_action_only");
        } else {
            assert!(
                found["results"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|row| row["operation"] == "define_profile"
                        && row["matched_field"] == "outer.kind"
                        && row["matched_value"] == "circle")
            );
        }
        for row in found["results"].as_array().unwrap() {
            assert_ne!(row["operation"], rejected);
            assert_eq!(row["next_request"]["detail"], "compact");
            ok(&mut client, row["next_request"].clone());
        }
    }
    // The protocol adds recovery guidance to the typed unknown-operation error.
    let failed = client.send(json!({"command":"describe_operation","operation":"box"}));
    let remedy = failed["diagnostic"]["remedy"].as_str().unwrap();
    assert!(remedy.contains("capabilities.operations") && remedy.contains("search_operations"));
    assert_eq!(
        failed["diagnostic"]["next_request"],
        json!({"command":"describe_task","task":"box"})
    );
    assert_eq!(
        ok(&mut client, json!({"command":"inspect","detail":"compact"})),
        original
    );
}
#[test]
fn reference_operation_search_direct_other_shapes_ties_bounds_and_no_hits() {
    let mut client = Client::reference();
    let extrude = ok(
        &mut client,
        json!({"command":"search_operations","query":"extrude"}),
    );
    assert_eq!(extrude["results"][0]["operation"], "extrude");
    assert_eq!(extrude["results"][0]["scope"], "direct_operation");
    for (shape, fields) in [
        ("circle", json!(["center", "radius", "segments"])),
        ("rectangle", json!(["center", "size"])),
    ] {
        let found = ok(
            &mut client,
            json!({"command":"search_operations","query":shape,"limit":8}),
        );
        let row = found["results"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| {
                row["operation"] == "define_profile"
                    && row["matched_field"] == "outer.kind"
                    && row["matched_value"] == shape
            })
            .unwrap();
        assert_eq!(row["variant_required_fields"], fields);
    }
    let helix = ok(
        &mut client,
        json!({"command":"search_operations","query":"helix"}),
    );
    assert_eq!(helix["results"][0]["operation"], "define_helix");
    let rounded = ok(
        &mut client,
        json!({"command":"search_operations","query":"rounded_rectangle","limit":8}),
    );
    assert!(
        rounded["results"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["matched_value"] == "rounded_rectangle"
                && row["matched_field"] == "outer.kind")
    );
    for query in ["quasarwombatzzz", "define_frobnicate"] {
        assert_eq!(
            ok(
                &mut client,
                json!({"command":"search_operations","query":query})
            )["returned_count"],
            0
        );
    }
    let query = json!({"command":"search_operations","query":"profile","limit":8});
    let found = ok(&mut client, query.clone());
    assert_eq!(found, ok(&mut client, query));
    let rows = found["results"].as_array().unwrap();
    assert!(
        rows.iter()
            .skip(1)
            .all(|row| row["matched_field"] == "name")
    );
    assert!(rows[1..].windows(2).all(|pair| {
        let tier_rank =
            |row: &Value| usize::from(row.get("tier").and_then(Value::as_str) != Some("core_v2"));
        (tier_rank(&pair[0]), pair[0]["operation"].as_str())
            <= (tier_rank(&pair[1]), pair[1]["operation"].as_str())
    }));
    let capped = ok(
        &mut client,
        json!({"command":"search_operations","query":"profile","limit":1}),
    );
    assert_eq!(capped["returned_count"], 1);
    assert_eq!(capped["truncated"], true);
    let wire = client.send(json!({"command":"search_operations","query":"profile","limit":8}));
    assert!(serde_json::to_vec(&wire).unwrap().len() + 1 <= 8192);
    for query in ["", "__", "é", "?", &"a".repeat(65)] {
        assert_eq!(
            client.send(json!({"command":"search_operations","query":query}))["ok"],
            false
        );
    }
    for limit in [0, 9] {
        assert_eq!(
            client.send(json!({"command":"search_operations","query":"circle","limit":limit}))["ok"],
            false
        );
    }
    ok(
        &mut client,
        json!({"command":"describe_command","command_name":"search_operations"}),
    );
}
