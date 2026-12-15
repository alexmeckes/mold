use super::{Client, Value, json};
fn ok(c: &mut Client, q: Value) -> Value {
    let r = c.send(q);
    assert_eq!(r["ok"], true, "{r}");
    r["result"].clone()
}
fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../../docs/examples/cap-boundary-region/program.json"
    ))
    .unwrap()
}
#[test]
fn reference_cap_boundary_region_full_compact_named_holes_and_recovery() {
    let mut c = Client::reference();
    for detail in ["compact", "full"] {
        let d = ok(
            &mut c,
            json!({"command":"describe_operation","operation":"cap_boundary_region","detail":detail}),
        );
        let s = d.to_string();
        assert!(s.contains("cap_boundary_region_v1") && s.contains("holes"));
        if detail == "full" {
            for name in ["operation", "selection_operation", "program_edit"] {
                assert!(d["schemas"][name].is_object());
            }
        }
    }
    assert!(
        ok(
            &mut c,
            json!({"command":"search_operations","query":"multiport cap holes"})
        )
        .to_string()
        .contains("cap_boundary_region")
    );
    assert!(
        ok(&mut c, json!({"command":"schema"}))
            .to_string()
            .contains("cap_boundary_region")
    );
    ok(
        &mut c,
        json!({"command":"apply","expected_revision":0,"request_id":"housing","commands":[{"command":"define_program","program":fixture()}]}),
    );
    let stats = ok(&mut c, json!({"command":"inspect"}));
    assert_eq!(stats["mesh"]["vertices"], 48);
    assert_eq!(stats["mesh"]["faces"], 38);
    assert_eq!(stats["mesh"]["boundary_edges"], 0);
    assert_eq!(
        ok(
            &mut c,
            json!({"command":"resolve","name":"lid.edges.holes.left_port"})
        )["references"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    let before = ok(&mut c, json!({"command":"get_mesh"}));
    let mut bad = fixture();
    bad["steps"][1]["action"]["operation"]["holes"][1]["name"] = json!("left_port");
    assert_eq!(c.send(json!({"command":"apply","expected_revision":1,"request_id":"duplicate-hole","commands":[{"command":"replace_program","program":bad}]}))["ok"],false);
    assert_eq!(ok(&mut c, json!({"command":"get_mesh"})), before);
    let pending = ok(
        &mut c,
        json!({"command":"prepare","expected_revision":1,"request_id":"resize","commands":[{"command":"set_parameters","values":{"height":1.25,"half_width":2.25}}],"detail":"compact"}),
    );
    assert_eq!(
        pending["preview"],
        json!({"vertices":48,"edges":86,"faces":38})
    );
    assert_eq!(ok(&mut c, json!({"command":"get_mesh"})), before);
    ok(
        &mut c,
        json!({"command":"commit","token":pending["token"],"detail":"compact"}),
    );
    assert_ne!(ok(&mut c, json!({"command":"get_mesh"})), before);
}
