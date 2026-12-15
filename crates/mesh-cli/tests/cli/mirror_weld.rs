use super::{Client, Value, json};
fn ok(c: &mut Client, q: Value) -> Value {
    let r = c.send(q);
    assert_eq!(r["ok"], true, "{r}");
    r["result"].clone()
}
fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../../docs/examples/mirror-weld/program.json"
    ))
    .unwrap()
}
#[test]
fn reference_mirror_weld_full_compact_typed_seam_plane_and_recovery() {
    let mut c = Client::reference();
    for detail in ["compact", "full"] {
        let d = ok(
            &mut c,
            json!({"command":"describe_operation","operation":"mirror_weld","detail":detail}),
        );
        let text = d.to_string();
        assert!(text.contains("mirror_weld_v1") && text.contains("seam"));
        if detail == "full" {
            for name in ["operation", "selection_operation", "program_edit"] {
                assert!(d["schemas"][name].is_object());
            }
        }
    }
    assert!(
        ok(
            &mut c,
            json!({"command":"search_operations","query":"mirror half housing"})
        )
        .to_string()
        .contains("mirror_weld")
    );
    assert!(
        ok(&mut c, json!({"command":"schema"}))
            .to_string()
            .contains("mirror_weld")
    );
    ok(
        &mut c,
        json!({"command":"apply","expected_revision":0,"request_id":"housing","commands":[{"command":"define_program","program":fixture()}]}),
    );
    let stats = ok(&mut c, json!({"command":"inspect"}));
    assert_eq!(stats["mesh"]["vertices"], 16);
    assert_eq!(stats["mesh"]["faces"], 12);
    assert_eq!(stats["mesh"]["boundary_edges"], 0);
    let seam = ok(
        &mut c,
        json!({"command":"resolve","name":"housing.edges.seam"}),
    );
    assert_eq!(seam["references"].as_array().unwrap().len(), 4);
    let before = ok(&mut c, json!({"command":"get_mesh"}));
    let mismatch = f64::from_bits(0.125_f64.to_bits() + 1);
    assert_eq!(c.send(json!({"command":"apply","expected_revision":1,"request_id":"unrounded-plane","commands":[{"command":"set_parameters","values":{"plane_offset":mismatch}}]}))["ok"],false);
    assert_eq!(ok(&mut c, json!({"command":"get_mesh"})), before);
    let mut bad = fixture();
    bad["steps"][1]["action"]["operation"]["seam"]["entity_kind"] = json!("face");
    assert_eq!(c.send(json!({"command":"apply","expected_revision":1,"request_id":"bad-seam-target","commands":[{"command":"replace_program","program":bad}]}))["ok"],false);
    let prepared = ok(
        &mut c,
        json!({"command":"prepare","expected_revision":1,"request_id":"move-plane","commands":[{"command":"set_parameters","values":{"plane_offset":0.125,"reach":1.25}}],"detail":"compact"}),
    );
    assert_eq!(ok(&mut c, json!({"command":"get_mesh"})), before);
    ok(
        &mut c,
        json!({"command":"commit","token":prepared["token"],"detail":"compact"}),
    );
    assert_ne!(ok(&mut c, json!({"command":"get_mesh"})), before);
}
