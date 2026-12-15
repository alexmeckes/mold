use super::{Client, Value, box_commands, json};
fn ok(c: &mut Client, request: Value) -> Value {
    let response = c.send(request);
    assert_eq!(response["ok"], true, "{response}");
    response["result"].clone()
}
#[test]
fn reference_lod_feasibility_optional_max_error_is_read_only_and_legacy_compatible() {
    let mut c = Client::reference();
    ok(
        &mut c,
        json!({"command":"apply","expected_revision":0,"request_id":"box","commands":box_commands()}),
    );
    let before = ok(&mut c, json!({"command":"inspect"}));
    let history = ok(&mut c, json!({"command":"history"}));
    let preview = ok(
        &mut c,
        json!({"command":"prepare","expected_revision":1,"request_id":"pending","commands":[{"command":"check_goals","goals":[]}]}),
    );
    for method in ["midpoint", "qem", "quad_aware"] {
        let legacy = ok(
            &mut c,
            json!({"command":"inspect_lod_feasibility","targets":[1],"method":method}),
        );
        let null = ok(
            &mut c,
            json!({"command":"inspect_lod_feasibility","targets":[1],"method":method,"max_error":null}),
        );
        assert_eq!(legacy, null);
        assert!(legacy["report"].get("displacement_packing").is_none());
        let bounded = ok(
            &mut c,
            json!({"command":"inspect_lod_feasibility","targets":[1],"method":method,"max_error":0}),
        );
        for field in ["document_id", "revision", "backend"] {
            assert_eq!(legacy[field], bounded[field]);
        }
        assert_eq!(bounded["report"]["displacement_packing"]["max_error"], 0.0);
        assert_eq!(
            bounded["report"]["displacement_packing"]["applicable"],
            method != "midpoint"
        );
        if method != "midpoint" {
            assert_eq!(
                bounded["report"]["displacement_packing"]["necessary_vertex_floor"],
                8
            );
            assert_eq!(
                bounded["report"]["displacement_packing"]["necessary_triangle_floor"],
                12
            );
        }
    }
    for value in [json!(-0.01), json!("NaN"), json!(1e100)] {
        let rejected=c.send(json!({"command":"inspect_lod_feasibility","targets":[1],"method":"qem","max_error":value}));
        assert_eq!(rejected["ok"], false, "{rejected}");
    }
    assert_eq!(ok(&mut c, json!({"command":"inspect"})), before);
    assert_eq!(ok(&mut c, json!({"command":"history"})), history);
    ok(
        &mut c,
        json!({"command":"discard","token":preview["token"]}),
    );
}
#[test]
fn reference_lod_feasibility_max_error_discovery_and_scope() {
    let mut c = Client::reference();
    for detail in ["full", "compact"] {
        let d = ok(
            &mut c,
            json!({"command":"describe_command","command_name":"inspect_lod_feasibility","detail":detail}),
        );
        assert_eq!(d["max_error"]["optional"], true);
        assert_eq!(d["example"]["max_error"], 0.01);
        if detail == "full" {
            assert!(d["request_schema"]["properties"]["max_error"].is_object());
        } else {
            let field = d["fields"]
                .as_array()
                .unwrap()
                .iter()
                .find(|f| f["name"] == "max_error")
                .unwrap();
            assert_eq!(field["required"], false);
        }
    }
    for mode in ["precise", "asset"] {
        let mut session = Client::reference();
        ok(
            &mut session,
            json!({"command":format!("{mode}_begin"),"expected_revision":0}),
        );
        let rejected =
            session.send(json!({"command":"inspect_lod_feasibility","targets":[1],"max_error":0}));
        assert_eq!(rejected["ok"], false, "{rejected}");
        let d = ok(
            &mut session,
            json!({"command":"describe_command","command_name":"inspect_lod_feasibility"}),
        );
        assert_eq!(d["execution"]["requires_ordinary_session"], true);
        if mode == "asset" {
            assert_eq!(d["asset_scope"]["permitted"], false);
        }
    }
}
