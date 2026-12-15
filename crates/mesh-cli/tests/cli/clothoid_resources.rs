use super::{Client, Value, json};
fn ok(c: &mut Client, q: Value) -> Value {
    let r = c.send(q);
    assert_eq!(r["ok"], true, "{r}");
    r["result"].clone()
}
#[test]
fn reference_clothoid_resource_discovery_inspection_and_unused_precision() {
    let mut c = Client::reference();
    for detail in ["compact", "full"] {
        let contract = ok(
            &mut c,
            json!({"command":"describe_operation","operation":"define_clothoid","detail":detail}),
        );
        assert!(contract.to_string().contains("clothoid_paths_v1"));
        assert!(contract.to_string().contains("inspect_program_path"));
        assert!(contract.to_string().contains("end_curvature"));
    }
    let program = json!({"version":1,"parameters":{},"steps":[{"name":"easement","action":{"kind":"define_clothoid","start":[0,0,0],"start_direction":[1,0,0],"normal":[0,0,1],"length":2,"start_curvature":0,"end_curvature":0,"segments":4}}]});
    let prospective = ok(
        &mut c,
        json!({"command":"inspect_program_path","program":program,"name":"easement"}),
    );
    assert_eq!(prospective["report"]["points"].as_array().unwrap().len(), 5);
    ok(
        &mut c,
        json!({"command":"apply","request_id":"clothoid","expected_revision":0,"commands":[{"command":"define_program","program":program}]}),
    );
    let before = ok(&mut c, json!({"command":"inspect","detail":"compact"}));
    let active = ok(
        &mut c,
        json!({"command":"inspect_document_path","expected_document_id":before["document_id"],"expected_revision":1,"name":"easement"}),
    );
    assert_eq!(active["report"], prospective["report"]);
    let mut bad = program;
    bad["steps"][0]["action"]["start"] = json!([100000000, 0, 0]);
    let rejected=c.send(json!({"command":"apply","request_id":"unresolved","expected_revision":1,"commands":[{"command":"replace_program","program":bad}]}));
    assert_eq!(rejected["ok"], false, "{rejected}");
    assert_eq!(
        ok(&mut c, json!({"command":"inspect","detail":"compact"})),
        before
    );
    let direct = c.send(json!({"command":"describe_command","command_name":"define_clothoid"}));
    assert_eq!(direct["ok"], false);
    assert_eq!(direct["diagnostic"]["code"], "unknown_command");
}

#[test]
fn reference_ideal_clothoid_inspection_wire_discovery_and_legacy_parity() {
    let mut c = Client::reference();
    let program = json!({"version":1,"parameters":{},"steps":[
        {"name":"source","action":{"kind":"define_clothoid","start":[0,0,0],"start_direction":[1,0,0],"normal":[0,0,1],"length":2,"start_curvature":-0.2,"end_curvature":0.5,"segments":32}},
        {"name":"derived","action":{"kind":"derive_path","path":"source","edit":{"kind":"trim","start":0.25,"end":1.5}}}
    ]});
    let before = ok(&mut c, json!({"command":"inspect","detail":"compact"}));
    let legacy = ok(
        &mut c,
        json!({"command":"inspect_program_path","program":program,"name":"source","distances":[0]}),
    );
    assert!(legacy["report"].get("parameterization").is_none());
    assert!(legacy["report"]["length"].as_f64().unwrap() < 2.);
    assert_eq!(c.send(json!({"command":"inspect_program_path","program":program,"name":"source","distances":[2]}))["ok"],false);
    let ideal = ok(
        &mut c,
        json!({"command":"inspect_program_path","program":program,"name":"source","distances":[2,0,0.5,2],"parameterization":"ideal_clothoid_arclength"}),
    );
    assert_eq!(ideal["published"], false);
    assert_eq!(
        ideal["report"]["parameterization"],
        "ideal_clothoid_arclength"
    );
    assert_eq!(ideal["report"]["length"], 2.);
    assert_eq!(ideal["report"]["points"], legacy["report"]["points"]);
    assert_eq!(ideal["report"]["samples"][0], ideal["report"]["samples"][3]);
    assert_eq!(
        ok(&mut c, json!({"command":"inspect","detail":"compact"})),
        before
    );
    for mode in ["wrong", "sampled"] {
        assert_eq!(c.send(json!({"command":"inspect_program_path","program":program,"name":"source","parameterization":mode}))["ok"],false);
    }
    assert_eq!(c.send(json!({"command":"inspect_program_path","program":program,"name":"derived","parameterization":"ideal_clothoid_arclength"}))["ok"],false);
    ok(
        &mut c,
        json!({"command":"apply","request_id":"define","expected_revision":0,"commands":[{"command":"define_program","program":program}]}),
    );
    let active = ok(&mut c, json!({"command":"inspect","detail":"compact"}));
    let published = ok(
        &mut c,
        json!({"command":"inspect_document_path","expected_document_id":active["document_id"],"expected_revision":1,"name":"source","distances":[2,0,0.5,2],"parameterization":"ideal_clothoid_arclength"}),
    );
    assert_eq!(published["report"], ideal["report"]);
    for (id, rev) in [(json!("wrong"), 1), (active["document_id"].clone(), 0)] {
        assert_eq!(c.send(json!({"command":"inspect_document_path","expected_document_id":id,"expected_revision":rev,"name":"source","parameterization":"ideal_clothoid_arclength"}))["ok"],false);
    }
    assert_eq!(
        ok(&mut c, json!({"command":"inspect","detail":"compact"})),
        active
    );
    for name in ["inspect_document_path", "inspect_program_path"] {
        for detail in ["compact", "full"] {
            let contract = ok(
                &mut c,
                json!({"command":"describe_command","command_name":name,"detail":detail}),
            );
            assert_eq!(
                contract["parameterization"]["opt_in"],
                json!(["ideal_clothoid_arclength", "ideal_arc_arclength"])
            );
            assert!(contract.to_string().contains("parameterization"));
        }
    }
}
