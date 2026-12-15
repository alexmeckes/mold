use super::{Client, Value, json};
fn ok(c: &mut Client, q: Value) -> Value {
    let r = c.send(q);
    assert_eq!(r["ok"], true, "{r}");
    r["result"].clone()
}
#[test]
fn reference_asset_parameter_recovery_exact_ambiguous_rejection_and_read_only_routes() {
    for begin in [None, Some("asset_begin"), Some("precise_begin")] {
        let mut c = Client::reference();
        if let Some(begin) = begin {
            ok(&mut c, json!({"command":begin,"expected_revision":0}));
        }
        // Exact retained trace, including the supported discovery name alias.
        let rejected = c.send(json!({"command":"describe_command","name":"asset_set_parameters"}));
        assert_eq!(rejected["ok"], false);
        assert_eq!(rejected["diagnostic"]["code"], "unknown_command");
        let guidance = &rejected["diagnostic"]["parameter_routes"];
        assert_eq!(guidance["read_only"], true);
        assert_eq!(guidance["ambiguous"], true);
        assert!(serde_json::to_vec(guidance).unwrap().len() < 2400);
        let mut routes = vec![];
        for route in guidance["routes"].as_array().unwrap() {
            for request in route["next_requests"].as_array().unwrap() {
                assert_eq!(request["command"], "describe_command");
                assert_eq!(request["detail"], "compact");
                let d = ok(&mut c, request.clone());
                assert_eq!(d["scope"], request["scope"]);
                routes.push(d["command"].as_str().unwrap().to_owned());
            }
        }
        assert_eq!(
            routes,
            vec!["edit_part", "set_parameters", "set_asset_parameters"]
        );
        for detail in ["compact", "full"] {
            for scope in ["top_level", "transaction", "asset_transaction"] {
                let r=c.send(json!({"command":"describe_command","command_name":"asset_set_parameters","scope":scope,"detail":detail}));
                assert_eq!(r["ok"], false);
                assert_eq!(r["diagnostic"]["parameter_routes"], *guidance);
            }
        }
        // No catchall fuzzy asset guidance and no aliases accepted in another namespace.
        for name in [
            "asset_set_parameter",
            "asset_update_parameters",
            "asset_set_parameters_extra",
            "asset_parameters",
            "asset_nope",
        ] {
            let r = c.send(json!({"command":"describe_command","name":name}));
            assert_eq!(r["ok"], false);
            assert_eq!(r["diagnostic"]["code"], "unknown_command");
            assert!(r["diagnostic"].get("parameter_routes").is_none());
            assert!(r["diagnostic"].get("next_request").is_none());
        }
        for (name, scope) in [
            ("edit_part", "transaction"),
            ("set_asset_parameters", "top_level"),
            ("set_parameters", "asset_transaction"),
        ] {
            let r = c.send(
                json!({"command":"describe_command","name":name,"scope":scope,"detail":"compact"}),
            );
            assert_eq!(r["ok"], false);
            assert!(r["diagnostic"].get("parameter_routes").is_none());
        }
        assert_eq!(c.send(json!({"command":"asset_set_parameters","expected_revision":0,"request_id":"not-an-alias","values":{"width":3}}))["ok"],false);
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
        }
    }
}
#[test]
fn reference_asset_parameter_recovery_raw_and_wrong_scope_preserve_geometry_and_pending() {
    let mut c = Client::reference();
    ok(
        &mut c,
        json!({"command":"asset_begin","expected_revision":0}),
    );
    ok(
        &mut c,
        json!({"command":"asset_apply","request_id":"seed","expected_revision":0,"commands":[{"command":"define_part","name":"body","program":{"version":1,"parameters":{"width":{"value":2,"min":1,"max":4}},"steps":[{"name":"body","action":{"kind":"box","size":[{"parameter":"width"},2,2]}}]}}]}),
    );
    let before = ok(&mut c, json!({"command":"asset_inspect"}));
    let prepared = ok(
        &mut c,
        json!({"command":"asset_prepare","expected_revision":1,"commands":[{"command":"edit_part","part":"body","commands":[{"command":"set_parameters","values":{"width":3}}]}]}),
    );
    for q in [
        json!({"command":"describe_command","name":"asset_set_parameters"}),
        json!({"command":"describe_command","name":"set_asset_parameters","scope":"transaction"}),
        json!({"command":"asset_set_parameters","expected_revision":1,"request_id":"raw","values":{"width":4}}),
    ] {
        assert_eq!(c.send(q)["ok"], false);
    }
    assert_eq!(ok(&mut c, json!({"command":"asset_inspect"})), before);
    ok(
        &mut c,
        json!({"command":"asset_commit","token":prepared["token"],"request_id":"real-edit"}),
    );
    assert_eq!(
        ok(
            &mut c,
            json!({"command":"asset_inspect","detail":"compact"})
        )["revision"],
        2
    );
}
