use super::{Client, Value, json};
fn ok(c: &mut Client, q: Value) -> Value {
    let r = c.send(q);
    assert_eq!(r["ok"], true, "{r}");
    r["result"].clone()
}
fn pattern() -> Value {
    json!({"name":"ties","part":"tie","base_frame":{"translation":[0,0,0],"rotation":[[1,0,0],[0,1,0],[0,0,1]]},"tolerance":1e-5,"pattern":{"kind":"path","resource":{"part":"guide","name":"source","kind":"clothoid"},"distribution":{"kind":"count","count":{"kind":"literal","value":9}},"start_margin":{"kind":"literal","value":0},"end_margin":{"kind":"literal","value":0},"anchor":[0,0,0],"source_forward":[1,0,0],"source_up":[0,0,1],"target_up":[0,0,1],"orientation":"fixed_up","roll":{"kind":"literal","value":0}}})
}
#[test]
fn reference_analytic_clothoid_pattern_discovery_endpoints_and_parameter_edit() {
    let mut c = Client::reference();
    for detail in ["full", "compact"] {
        let d = ok(
            &mut c,
            json!({"command":"describe_command","command_name":"asset_inspect_path_pattern","detail":detail}),
        );
        assert_eq!(d["analytic_clothoid_patterns"]["resource_kind"], "clothoid");
        assert_eq!(
            d["analytic_clothoid_patterns"]["distance_domain"],
            "ideal_clothoid_arclength"
        );
    }
    ok(
        &mut c,
        json!({"command":"asset_begin","expected_revision":0}),
    );
    ok(
        &mut c,
        json!({"command":"asset_apply","expected_revision":0,"request_id":"analytic-ties","commands":[{"command":"define_part","name":"guide","program":{"version":1,"parameters":{"length":{"value":2,"min":1,"max":3}},"steps":[{"name":"source","action":{"kind":"define_clothoid","start":[0,0,0],"start_direction":[1,0,0],"normal":[0,0,1],"length":{"parameter":"length"},"start_curvature":0.125,"end_curvature":0.125,"segments":8}},{"name":"body","action":{"kind":"box","size":[0.1,0.1,0.1]}}]}},{"command":"define_part","name":"tie","program":{"version":1,"parameters":{},"steps":[{"name":"body","action":{"kind":"box","size":[0.1,0.2,0.1]}}]}},{"command":"set_patterns","patterns":[pattern()]}]}),
    );
    let first = ok(
        &mut c,
        json!({"command":"asset_inspect_path_pattern","expected_revision":1,"pattern":"ties"}),
    );
    assert_eq!(first["parameterization"], "ideal_clothoid_arclength");
    assert_eq!(first["length"], 2.0);
    assert_eq!(first["stations"].as_array().unwrap().len(), 9);
    for (revision, length) in [(1, 2.), (2, 2.5)] {
        if revision == 2 {
            ok(
                &mut c,
                json!({"command":"asset_apply","expected_revision":1,"request_id":"longer","commands":[{"command":"edit_part","part":"guide","commands":[{"command":"set_parameters","values":{"length":2.5}}]}]}),
            );
        }
        let report = ok(
            &mut c,
            json!({"command":"asset_inspect_path_pattern","expected_revision":revision,"pattern":"ties"}),
        );
        let endpoint = &report["stations"][8];
        assert_eq!(endpoint["distance"], length);
        let r = &endpoint["frame"]["rotation"];
        let x = r[0][0].as_f64().unwrap();
        let y = r[1][0].as_f64().unwrap();
        assert!((y.atan2(x) - 0.125 * length).abs() < 1e-6);
        assert_eq!(report["source_document_id"], first["source_document_id"]);
    }
    let mut legacy = pattern();
    legacy["pattern"]["resource"]["kind"] = json!("path");
    ok(
        &mut c,
        json!({"command":"asset_apply","expected_revision":2,"request_id":"sampled","commands":[{"command":"set_patterns","patterns":[legacy]}]}),
    );
    let report = ok(
        &mut c,
        json!({"command":"asset_inspect_path_pattern","expected_revision":3,"pattern":"ties"}),
    );
    assert!(report.get("parameterization").is_none());
    assert!(report["length"].as_f64().unwrap() < 2.5);
}
