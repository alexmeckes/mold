use super::{Client, Value, json};
fn ok(c: &mut Client, q: Value) -> Value {
    let r = c.send(q);
    assert_eq!(r["ok"], true, "{r}");
    r["result"].clone()
}
fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../../docs/examples/inset-perforated-surface-region/program.json"
    ))
    .unwrap()
}
fn check(c: &mut Client) {
    let i = ok(c, json!({"command":"inspect"}));
    for (k, n) in [
        ("vertices", 72),
        ("edges", 161),
        ("faces", 87),
        ("triangles", 148),
        ("components", 1),
        ("boundary_edges", 0),
    ] {
        assert_eq!(i["mesh"][k], n);
    }
    assert_eq!(i["mesh"]["euler_characteristic"], -2);
    for (role, n) in [
        ("cap", 26),
        ("band", 24),
        ("outer_bands", 16),
        ("hole_bands.sensor", 4),
        ("hole_bands.coolant", 4),
        ("untouched", 37),
    ] {
        assert_eq!(
            ok(c, json!({"command":"resolve","name":format!("rim.{role}")}))["references"]
                .as_array()
                .unwrap()
                .len(),
            n
        );
    }
    for x in [-1., 1.] {
        assert_eq!(
            ok(
                c,
                json!({"command":"ray_cast","origin":[x,0,4],"direction":[0,0,-1]})
            )["hit"],
            Value::Null
        );
    }
}
#[test]
fn inset_perforated_surface_region_discovery_scalar_preview_and_rollback() {
    let mut c = Client::reference();
    for detail in ["compact", "full"] {
        let d = ok(
            &mut c,
            json!({"command":"describe_operation","operation":"inset_perforated_surface_region","detail":detail}),
        );
        assert!(d.to_string().contains("hole_bands.NAME"));
        if detail == "full" {
            for form in ["operation", "selection_operation", "program_edit"] {
                assert!(d["schemas"][form].is_object());
            }
        }
    }
    assert!(
        ok(&mut c, json!({"command":"schema"}))
            .to_string()
            .contains("inset_perforated_surface_region")
    );
    assert!(
        ok(
            &mut c,
            json!({"command":"search_operations","query":"curved perforated inset"})
        )
        .to_string()
        .contains("inset_perforated_surface_region")
    );
    ok(
        &mut c,
        json!({"command":"apply","expected_revision":0,"request_id":"rim","commands":[{"command":"define_program","program":fixture()}]}),
    );
    check(&mut c);
    let before = ok(&mut c, json!({"command":"get_mesh"}));
    let edit = json!([{"command":"set_parameters","values":{"width":0.125,"warp":0.5}}]);
    let p = ok(
        &mut c,
        json!({"command":"prepare","expected_revision":1,"request_id":"wider","commands":edit,"detail":"compact"}),
    );
    assert_eq!(p["preview"], json!({"vertices":72,"edges":161,"faces":87}));
    assert_eq!(ok(&mut c, json!({"command":"get_mesh"})), before);
    ok(
        &mut c,
        json!({"command":"commit","token":p["token"],"detail":"compact"}),
    );
    check(&mut c);
    assert_eq!(
        ok(
            &mut c,
            json!({"command":"apply","expected_revision":p["base_revision"],"request_id":"wider","commands":edit})
        )["receipt"]["replayed"],
        true
    );
    let before = ok(&mut c, json!({"command":"get_mesh"}));
    let mut bad = fixture();
    bad["steps"].as_array_mut().unwrap().last_mut().unwrap()["action"]["operation"]["holes"][0]["target"]
        ["min_count"] = json!(3);
    assert_eq!(c.send(json!({"command":"apply","expected_revision":2,"request_id":"bad","commands":[{"command":"replace_program","program":bad}]}))["ok"],false);
    assert_eq!(ok(&mut c, json!({"command":"get_mesh"})), before);
}
