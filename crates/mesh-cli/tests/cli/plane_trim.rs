use super::{Client, Value, json};
fn ok(c: &mut Client, q: Value) -> Value {
    let r = c.send(q);
    assert_eq!(r["ok"], true, "{r}");
    r["result"].clone()
}
fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../../docs/examples/plane-trim/program.json"
    ))
    .unwrap()
}
#[test]
fn reference_plane_trim_full_compact_scalar_controls_and_recovery() {
    let mut c = Client::reference();
    assert_eq!(
        ok(&mut c, json!({"command":"capabilities"}))["plane_trim"]["native_capability"],
        "plane_trim_v1"
    );
    for detail in ["compact", "full"] {
        let d = ok(
            &mut c,
            json!({"command":"describe_operation","operation":"plane_trim","detail":detail}),
        );
        assert!(d.to_string().contains("max_rounding_error"));
        if detail == "full" {
            for name in ["operation", "selection_operation", "program_edit"] {
                assert!(d["schemas"][name].is_object());
            }
        }
    }
    assert!(
        ok(
            &mut c,
            json!({"command":"search_operations","query":"trim attributed housing"})
        )
        .to_string()
        .contains("plane_trim")
    );
    assert!(
        ok(&mut c, json!({"command":"schema"}))
            .to_string()
            .contains("plane_trim")
    );
    ok(
        &mut c,
        json!({"command":"apply","expected_revision":0,"request_id":"trim","commands":[{"command":"define_program","program":fixture()}]}),
    );
    let s = ok(&mut c, json!({"command":"inspect"}));
    assert_eq!(s["mesh"]["vertices"], 51);
    assert_eq!(s["mesh"]["faces"], 95);
    assert_eq!(s["mesh"]["triangles"], 102);
    assert_eq!(s["mesh"]["boundary_edges"], 0);
    assert_eq!(
        ok(&mut c, json!({"command":"resolve","name":"trim.caps"}))["references"]
            .as_array()
            .unwrap()
            .len(),
        34
    );
    let before = ok(&mut c, json!({"command":"get_mesh"}));
    let h = f64::from_bits(4_f64.to_bits() - 1);
    assert_eq!(h as f32, 4_f32);
    for (name, values) in [
        ("zero-error", json!({"rounding_error":0})),
        (
            "near-tangent",
            json!({"plane_height":h,"slope_x":-1,"slope_y":0}),
        ),
    ] {
        assert_eq!(c.send(json!({"command":"apply","expected_revision":1,"request_id":name,"commands":[{"command":"set_parameters","values":values}]}))["ok"],false);
        assert_eq!(ok(&mut c, json!({"command":"get_mesh"})), before);
    }
    let commands =
        json!([{"command":"set_parameters","values":{"height":2.5,"plane_height":1.25}}]);
    let p = ok(
        &mut c,
        json!({"command":"prepare","expected_revision":1,"request_id":"raise","commands":commands,"detail":"compact"}),
    );
    assert_eq!(p["preview"], json!({"vertices":51,"edges":146,"faces":95}));
    assert_eq!(p["base_revision"], 1);
    assert_eq!(ok(&mut c, json!({"command":"get_mesh"})), before);
    ok(
        &mut c,
        json!({"command":"commit","token":p["token"],"detail":"compact"}),
    );
    assert_ne!(ok(&mut c, json!({"command":"get_mesh"})), before);
    assert_eq!(
        ok(
            &mut c,
            json!({"command":"apply","expected_revision":p["base_revision"],"request_id":"raise","commands":commands,"detail":"compact"})
        )["receipt"]["replayed"],
        true
    );
}
#[test]
fn reference_plane_trim_direct_resolved_faces_preserves_u64_routing() {
    let mut c = Client::reference();
    let mut source = fixture();
    source["steps"].as_array_mut().unwrap().truncate(4);
    ok(
        &mut c,
        json!({"command":"apply","expected_revision":0,"request_id":"source","commands":[{"command":"define_program","program":source},{"command":"bake_program"}]}),
    );
    let faces = ok(&mut c, json!({"command":"resolve","name":"housing.faces"}))["references"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["entity"]["id"].as_u64().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(faces.len(), 37);
    ok(
        &mut c,
        json!({"command":"apply","expected_revision":1,"request_id":"direct-trim","commands":[{"command":"operation","operation":{"kind":"plane_trim","parameters":{"faces":faces,"params":{"plane":{"origin":[0,0,1],"normal":[-0.125,-0.0625,1]},"keep":"negative","cap":true,"material":9,"max_rounding_error":1e-7}}},"output_prefix":"trim"}]}),
    );
    let s = ok(&mut c, json!({"command":"inspect"}));
    assert_eq!(s["mesh"]["vertices"], 51);
    assert_eq!(s["mesh"]["faces"], 95);
    assert_eq!(s["mesh"]["boundary_edges"], 0);
}
