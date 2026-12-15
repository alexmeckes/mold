use super::{Client, Value, json};
fn ok(c: &mut Client, q: Value) -> Value {
    let r = c.send(q);
    assert_eq!(r["ok"], true, "{r}");
    r["result"].clone()
}
fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../../docs/examples/copy-face-region/program.json"
    ))
    .unwrap()
}
fn check(c: &mut Client) {
    let i = ok(c, json!({"command":"inspect"}));
    for (k, n) in [
        ("vertices", 96),
        ("edges", 263),
        ("faces", 163),
        ("triangles", 200),
        ("components", 2),
        ("boundary_edges", 0),
    ] {
        assert_eq!(i["mesh"][k], n, "{k}");
    }
    assert_eq!(i["mesh"]["euler_characteristic"], -4);
    for x in [-1, 1] {
        assert!(
            ok(
                c,
                json!({"command":"ray_cast","origin":[x,0,5],"direction":[0,0,-1]})
            )["hit"]
                .is_null()
        );
    }
}
#[test]
fn copy_face_region_discovery_derived_cover_scalar_replay_and_failure() {
    let mut c = Client::reference();
    for detail in ["compact", "full"] {
        let d = ok(
            &mut c,
            json!({"command":"describe_operation","operation":"copy_face_region","detail":detail}),
        );
        assert!(d.to_string().contains("copy_face_region_v1"));
        if detail == "full" {
            for form in ["operation", "selection_operation", "program_edit"] {
                assert!(d["schemas"][form].is_object());
            }
        }
    }
    assert!(
        ok(&mut c, json!({"command":"schema"}))
            .to_string()
            .contains("copy_face_region")
    );
    assert!(
        ok(
            &mut c,
            json!({"command":"search_operations","query":"detached service cover"})
        )
        .to_string()
        .contains("copy_face_region")
    );
    ok(
        &mut c,
        json!({"command":"apply","expected_revision":0,"request_id":"cover","commands":[{"command":"define_program","program":fixture()}]}),
    );
    check(&mut c);
    let before = ok(&mut c, json!({"command":"get_mesh"}));
    let edits = json!([{"command":"set_parameters","values":{"lift":0.75}}]);
    let p = ok(
        &mut c,
        json!({"command":"prepare","expected_revision":1,"request_id":"lift","commands":edits,"detail":"compact"}),
    );
    assert_eq!(p["preview"], json!({"vertices":96,"edges":263,"faces":163}));
    assert_eq!(ok(&mut c, json!({"command":"get_mesh"})), before);
    ok(
        &mut c,
        json!({"command":"commit","token":p["token"],"detail":"compact"}),
    );
    check(&mut c);
    assert_eq!(
        ok(
            &mut c,
            json!({"command":"apply","expected_revision":p["base_revision"],"request_id":"lift","commands":edits})
        )["receipt"]["replayed"],
        true
    );
    let before = ok(&mut c, json!({"command":"get_mesh"}));
    let mut bad = fixture();
    let n = bad["steps"].as_array().unwrap().len();
    bad["steps"][n - 2]["action"]["operation"]["offset"] = json!([0, 0, 0]);
    assert_eq!(c.send(json!({"command":"apply","expected_revision":2,"request_id":"bad","commands":[{"command":"replace_program","program":bad}]}))["ok"],false);
    assert_eq!(ok(&mut c, json!({"command":"get_mesh"})), before);
}
