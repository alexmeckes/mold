use super::{Client, Value, json};
fn ok(c: &mut Client, q: Value) -> Value {
    let r = c.send(q);
    assert_eq!(r["ok"], true, "{r}");
    r["result"].clone()
}
fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../../docs/examples/edge-path-sweep/program.json"
    ))
    .unwrap()
}
#[test]
fn reference_source_edge_sweep_discovery_program_outputs_and_atomic_anchor_guards() {
    let mut c = Client::reference();
    for detail in ["compact", "full"] {
        let d = ok(
            &mut c,
            json!({"command":"describe_operation","operation":"edge_path_sweep","detail":detail}),
        );
        let text = d.to_string();
        assert!(text.contains("edge_path_sweep_v1") && text.contains("boundary"));
        if detail == "full" {
            for name in ["operation", "selection_operation", "program_edit"] {
                assert!(d["schemas"][name].is_object());
            }
        }
    }
    assert!(
        ok(
            &mut c,
            json!({"command":"search_operations","query":"hatch bead"})
        )
        .to_string()
        .contains("edge_path_sweep")
    );
    assert!(
        ok(&mut c, json!({"command":"schema"}))
            .to_string()
            .contains("edge_path_sweep")
    );
    ok(
        &mut c,
        json!({"command":"apply","expected_revision":0,"request_id":"hatch","commands":[{"command":"define_program","program":fixture()}]}),
    );
    for (name, count) in [
        ("bead.vertices.guide", 32),
        ("bead.vertices.created", 256),
        ("bead.edges.guide", 32),
    ] {
        let result = ok(&mut c, json!({"command":"resolve","name":name}));
        assert_eq!(result["references"].as_array().unwrap().len(), count);
    }
    let before = ok(&mut c, json!({"command":"get_mesh"}));
    let mut bad = fixture();
    bad["steps"][1]["action"]["operation"]["params"]["ordering"]["seam"]["max_count"] = json!(2);
    let rejected=c.send(json!({"command":"apply","expected_revision":1,"request_id":"bad-count","commands":[{"command":"replace_program","program":bad}]}));
    assert_eq!(rejected["ok"], false);
    assert!(rejected.to_string().contains("exactly-one-vertex"));
    assert_eq!(ok(&mut c, json!({"command":"get_mesh"})), before);
    let stale=c.send(json!({"command":"apply","expected_revision":0,"request_id":"stale-width","commands":[{"command":"set_parameters","values":{"width":2.7}}]}));
    assert_eq!(stale["ok"], false);
    let prepared = ok(
        &mut c,
        json!({"command":"prepare","expected_revision":1,"request_id":"width","commands":[{"command":"set_parameters","values":{"width":2.7}}],"detail":"compact"}),
    );
    assert_eq!(ok(&mut c, json!({"command":"get_mesh"})), before);
    ok(
        &mut c,
        json!({"command":"commit","token":prepared["token"],"detail":"compact"}),
    );
    assert_ne!(ok(&mut c, json!({"command":"get_mesh"})), before);
}
