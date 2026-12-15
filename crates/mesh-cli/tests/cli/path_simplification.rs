use super::{Client, Value, json};
fn ok(c: &mut Client, q: Value) -> Value {
    let r = c.send(q);
    assert_eq!(r["ok"], true, "{r}");
    r["result"].clone()
}
#[test]
fn reference_path_simplification_discovery_and_unused_publication_checks() {
    let mut c = Client::reference();
    for detail in ["compact", "full"] {
        let d = ok(
            &mut c,
            json!({"command":"describe_operation","operation":"derive_path","detail":detail}),
        );
        assert!(d.to_string().contains("path_simplification_v1"));
        assert!(d.to_string().contains("preserve_endpoint_chords"));
    }
    let program = json!({"version":1,"parameters":{},"steps":[
        {"name":"source","action":{"kind":"define_path","points":[[0,0,0],[0.5,0,0],[1,0,0],[1.5,0,0],[2,0,0]]}},
        {"name":"simple","action":{"kind":"derive_path","path":"source","edit":{"kind":"simplify","max_deviation":0,"max_stations":4,"preserve_endpoint_chords":true}}},
        {"name":"next","action":{"kind":"derive_path","path":"simple","edit":{"kind":"trim","start":0.25,"end":1.75}}}
    ]});
    let report = ok(
        &mut c,
        json!({"command":"inspect_program_path","program":program,"name":"simple"}),
    );
    assert_eq!(report["report"]["points"].as_array().unwrap().len(), 4);
    ok(
        &mut c,
        json!({"command":"apply","expected_revision":0,"request_id":"define","commands":[{"command":"define_program","program":program}]}),
    );
    let before = ok(&mut c, json!({"command":"inspect","detail":"compact"}));
    let active = ok(
        &mut c,
        json!({"command":"inspect_document_path","expected_document_id":before["document_id"],"expected_revision":1,"name":"simple"}),
    );
    assert_eq!(active["report"], report["report"]);
    let mut bad = program.clone();
    bad["steps"][0]["action"]["points"][0][0] = json!(0.1);
    bad["steps"].as_array_mut().unwrap().pop();
    let rejected=c.send(json!({"command":"apply","expected_revision":1,"request_id":"unrepresentable-unused","commands":[{"command":"replace_program","program":bad}]}));
    assert_eq!(rejected["ok"], false, "{rejected}");
    assert_eq!(
        ok(&mut c, json!({"command":"inspect","detail":"compact"})),
        before
    );
}
