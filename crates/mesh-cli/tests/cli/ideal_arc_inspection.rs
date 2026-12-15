use super::{Client, Value, json};
fn ok(c: &mut Client, q: Value) -> Value {
    let r = c.send(q);
    assert_eq!(r["ok"], true, "{r}");
    r["result"].clone()
}
fn program() -> Value {
    json!({"version":1,"parameters":{},"steps":[
        {"name":"bend","action":{"kind":"define_arc","center":[0.125,-0.25,0.5],"normal":[0,-2,0],"start_direction":[3,0,0],"radius":2,"sweep_degrees":-90,"segments_per_quarter":8}},
        {"name":"derived","action":{"kind":"derive_path","path":"bend","edit":{"kind":"trim","start":0.25,"end":1.5}}}
    ]})
}
#[test]
fn reference_ideal_arc_all_inspection_routes_schema_discovery_and_guards() {
    let mut c = Client::reference();
    let d = std::f64::consts::PI;
    let distances = json!([d, 0., 0.123456789123, d]);
    let legacy = ok(
        &mut c,
        json!({"command":"inspect_program_path","program":program(),"name":"bend","distances":[0.]}),
    );
    assert!(legacy["report"].get("parameterization").is_none());
    let ideal = ok(
        &mut c,
        json!({"command":"inspect_program_path","program":program(),"name":"bend","distances":distances,"parameterization":"ideal_arc_arclength"}),
    );
    assert_eq!(ideal["report"]["points"], legacy["report"]["points"]);
    assert_eq!(ideal["report"]["length"], d);
    assert_eq!(
        ideal["report"]["samples"][0]["position"],
        json!([0.125, -0.25, -1.5])
    );
    assert_eq!(ideal["report"]["samples"][0], ideal["report"]["samples"][3]);
    assert_eq!(ideal["report"]["samples"][2]["distance"], 0.123456789123);
    for command in [
        "inspect_program_path",
        "inspect_document_path",
        "asset_inspect_part_path",
    ] {
        for detail in ["compact", "full"] {
            let contract = ok(
                &mut c,
                json!({"command":"describe_command","command_name":command,"detail":detail}),
            );
            assert_eq!(
                contract["parameterization"]["opt_in"],
                json!(["ideal_clothoid_arclength", "ideal_arc_arclength"])
            );
            if detail == "full" {
                assert!(contract.to_string().contains("ideal_arc_arclength"));
            }
        }
    }
    let schema = ok(&mut c, json!({"command":"schema"}));
    assert!(schema.to_string().contains("ideal_arc_arclength"));
    for name in ["derived", "missing"] {
        assert_eq!(c.send(json!({"command":"inspect_program_path","program":program(),"name":name,"parameterization":"ideal_arc_arclength"}))["ok"],false);
    }
    for invalid in [
        json!([-0.01]),
        json!([f64::from_bits(d.to_bits() + 1)]),
        json!(vec![0.; 514]),
    ] {
        assert_eq!(c.send(json!({"command":"inspect_program_path","program":program(),"name":"bend","distances":invalid,"parameterization":"ideal_arc_arclength"}))["ok"],false);
    }
    ok(
        &mut c,
        json!({"command":"apply","request_id":"arc","expected_revision":0,"commands":[{"command":"define_program","program":program()}]}),
    );
    let ordinary = ok(&mut c, json!({"command":"inspect","detail":"compact"}));
    let guarded = json!({"command":"inspect_document_path","expected_document_id":ordinary["document_id"],"expected_revision":1,"name":"bend","distances":distances,"parameterization":"ideal_arc_arclength"});
    assert_eq!(ok(&mut c, guarded.clone())["report"], ideal["report"]);
    for (field, value) in [
        ("expected_document_id", json!("wrong")),
        ("expected_revision", json!(0)),
    ] {
        let mut q = guarded.clone();
        q[field] = value;
        assert_eq!(c.send(q)["ok"], false);
    }
    assert_eq!(
        ok(&mut c, json!({"command":"inspect","detail":"compact"})),
        ordinary
    );
    let mut a = Client::reference();
    let asset = ok(
        &mut a,
        json!({"command":"asset_begin","expected_revision":0}),
    );
    let mut part_program = program();
    part_program["steps"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"mount","action":{"kind":"box","size":[1,1,1]}}));
    ok(
        &mut a,
        json!({"command":"asset_apply","expected_revision":0,"request_id":"arc-part","commands":[{"command":"define_part","name":"guide","program":part_program}]}),
    );
    let before = ok(&mut a, json!({"command":"asset_inspect"}));
    let query = json!({"command":"asset_inspect_part_path","expected_asset_id":asset["asset_id"],"expected_revision":1,"part":"guide","name":"bend","distances":distances,"parameterization":"ideal_arc_arclength"});
    let part = ok(&mut a, query.clone());
    assert_eq!(part["report"], ideal["report"]);
    assert_eq!(part["coordinate_space"], "part_local");
    for (field, value) in [
        ("expected_asset_id", json!("wrong")),
        ("expected_revision", json!(0)),
        ("name", json!("derived")),
    ] {
        let mut q = query.clone();
        q[field] = value;
        assert_eq!(a.send(q)["ok"], false);
    }
    assert_eq!(ok(&mut a, json!({"command":"asset_inspect"})), before);
}

#[test]
fn reference_analytic_arc_station_frames_discovery_signed_edit_and_atomic_conflicts() {
    let mut c = Client::reference();
    for detail in ["compact", "full"] {
        let description = ok(
            &mut c,
            json!({"command":"describe_operation","operation":"sweep_path_resources","detail":detail}),
        );
        let text = description.to_string();
        assert!(
            text.contains("station_frames") && text.contains("analytic_arc_station_frames_v1"),
            "{text}"
        );
    }
    let mut p = program();
    p["parameters"] = json!({"sweep":{"value":137.5,"min":-200,"max":200}});
    p["steps"][0]["action"]["sweep_degrees"] = json!({"parameter":"sweep"});
    p["steps"].as_array_mut().unwrap().push(json!({"name":"section","action":{"kind":"define_profile","outer":{"kind":"rectangle","center":[0,0],"size":[0.14,0.1]},"holes":[]}}));
    p["steps"].as_array_mut().unwrap().push(json!({"name":"elbow","action":{"kind":"sweep_path_resources","path":"bend","profile":"section","up":[0,-1,0],"capped":true,"station_frames":"analytic_arc","material":2}}));
    ok(
        &mut c,
        json!({"command":"apply","expected_revision":0,"request_id":"source","commands":[{"command":"define_program","program":p}]}),
    );
    let before = ok(&mut c, json!({"command":"get_mesh"}));
    for (field, value) in [
        ("start_tangent", json!([1, 0, 0])),
        ("end_tangent", json!([1, 0, 0])),
        ("endpoint_frames", json!("analytic_arc")),
        ("path", json!("derived")),
    ] {
        let mut bad = p.clone();
        bad["steps"][3]["action"][field] = value;
        assert_eq!(c.send(json!({"command":"apply","expected_revision":1,"request_id":format!("bad{field}"),"commands":[{"command":"replace_program","program":bad}]}))["ok"],false);
        assert_eq!(ok(&mut c, json!({"command":"get_mesh"})), before);
    }
    ok(
        &mut c,
        json!({"command":"apply","expected_revision":1,"request_id":"negative-sweep","commands":[{"command":"set_parameters","values":{"sweep":-137.5}}]}),
    );
    assert_ne!(ok(&mut c, json!({"command":"get_mesh"})), before);
}
