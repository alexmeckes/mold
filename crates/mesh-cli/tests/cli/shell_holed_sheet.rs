use super::{Client, Value, json};
fn ok(c: &mut Client, q: Value) -> Value {
    let r = c.send(q);
    assert_eq!(r["ok"], true, "{r}");
    r["result"].clone()
}
fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../../docs/examples/shell-holed-sheet/program.json"
    ))
    .unwrap()
}
fn target() -> Value {
    json!({"source":{"kind":"output","step":"panel","role":"faces"},"entity_kind":"face","min_count":1,"max_count":1})
}
fn refs(c: &mut Client, name: &str) -> Vec<u64> {
    ok(c, json!({"command":"resolve","name":name}))["references"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["entity"]["id"].as_u64().unwrap())
        .collect()
}
fn check(c: &mut Client, t: f64) {
    let s = ok(c, json!({"command":"inspect"}));
    assert_eq!(s["mesh"]["vertices"], 96);
    assert_eq!(s["mesh"]["edges"], 180);
    assert_eq!(s["mesh"]["faces"], 86);
    assert_eq!(s["mesh"]["triangles"], 196);
    assert_eq!(s["mesh"]["boundary_edges"], 0);
    assert_eq!(s["mesh"]["components"], 1);
    assert_eq!(s["mesh"]["euler_characteristic"], -2);
    assert!(
        (s["mesh"]["signed_volume"].as_f64().unwrap() - (9.179449202211078 + 37. * (t - 0.25)))
            .abs()
            < 2e-6
    );
    for (name, n) in [
        ("front", 1),
        ("back", 1),
        ("faces", 86),
        ("rim", 84),
        ("hole_rims", 56),
        ("hole_rims.switch", 28),
        ("hole_rims.lead", 28),
        ("other_rims", 28),
    ] {
        assert_eq!(refs(c, &format!("case.{name}")).len(), n);
    }
    assert_eq!(s["outputs"]["case.untouched"]["entities"], json!([]));
    let mesh = ok(c, json!({"command":"get_mesh"}))["mesh"].clone();
    assert_eq!(
        mesh["faces"]
            .as_object()
            .unwrap()
            .values()
            .filter(|f| f["hole_starts"].as_array().is_some_and(|v| !v.is_empty()))
            .count(),
        2
    );
    for name in ["case.front", "case.back"] {
        let id = refs(c, name)[0];
        let f = &mesh["faces"][id.to_string()];
        assert_eq!(f["hole_starts"], json!([4, 8]));
        assert_eq!(f["hole_names"], json!(["switch", "lead"]));
    }
    let first = ok(
        c,
        json!({"command":"ray_cast","origin":[0,0,1],"direction":[0,0,-1]}),
    );
    assert!(first["hit"].is_object());
    assert!((first["hit"]["distance"].as_f64().unwrap() - 1.).abs() < 1e-12);
    for x in [-2., 2.] {
        assert_eq!(
            ok(
                c,
                json!({"command":"ray_cast","origin":[x,0,1],"direction":[0,0,-1]})
            )["hit"],
            Value::Null
        );
    }
}
#[test]
fn reference_shell_holed_sheet_discovery_preview_replay_and_control_edits() {
    let mut c = Client::reference();
    let caps = ok(&mut c, json!({"command":"capabilities"}));
    assert_eq!(
        caps["shell_finishing"]["shell_holed_sheet"]["native_capability"],
        "shell_holed_sheet_v1"
    );
    for detail in ["compact", "full"] {
        let d = ok(
            &mut c,
            json!({"command":"describe_operation","operation":"shell_holed_sheet","detail":detail}),
        );
        assert!(d.to_string().contains("hole_rims.NAME"));
        if detail == "full" {
            for form in ["operation", "selection_operation", "program_edit"] {
                assert!(d["schemas"][form].is_object());
            }
        }
    }
    assert!(
        ok(&mut c, json!({"command":"schema"}))
            .to_string()
            .contains("shell_holed_sheet")
    );
    assert!(
        ok(
            &mut c,
            json!({"command":"search_operations","query":"shell holed service panel"})
        )
        .to_string()
        .contains("shell_holed_sheet")
    );
    let command = json!([{"command":"define_program","program":fixture()}]);
    ok(
        &mut c,
        json!({"command":"apply","expected_revision":0,"request_id":"case","commands":command}),
    );
    check(&mut c, 0.25);
    let before = ok(&mut c, json!({"command":"get_mesh"}));
    let edit = json!([{"command":"set_parameters","values":{"thickness":0.375}}]);
    let p = ok(
        &mut c,
        json!({"command":"prepare","expected_revision":1,"request_id":"thicker","commands":edit,"detail":"compact"}),
    );
    assert_eq!(p["preview"], json!({"vertices":96,"edges":180,"faces":86}));
    assert_eq!(ok(&mut c, json!({"command":"get_mesh"})), before);
    ok(
        &mut c,
        json!({"command":"commit","token":p["token"],"detail":"compact"}),
    );
    check(&mut c, 0.375);
    assert_eq!(
        ok(
            &mut c,
            json!({"command":"apply","expected_revision":p["base_revision"],"request_id":"thicker","commands":edit,"detail":"compact"})
        )["receipt"]["replayed"],
        true
    );
    let before = ok(&mut c, json!({"command":"get_mesh"}));
    assert_eq!(c.send(json!({"command":"apply","expected_revision":2,"request_id":"width","commands":[{"command":"set_parameters","values":{"thickness":0.125,"rim_width":0.125}}]}))["ok"],false);
    assert_eq!(ok(&mut c, json!({"command":"get_mesh"})), before);
}
#[test]
fn reference_shell_holed_sheet_direct_and_named_routes_keep_legacy_refusal() {
    for direct in [false, true] {
        let mut c = Client::reference();
        let mut p = fixture();
        p["steps"].as_array_mut().unwrap().pop();
        ok(
            &mut c,
            json!({"command":"apply","expected_revision":0,"request_id":"panel","commands":[{"command":"define_program","program":p},{"command":"bake_program"}]}),
        );
        let old = refs(&mut c, "panel.faces");
        assert_eq!(old.len(), 1);
        let before = ok(&mut c, json!({"command":"get_mesh"}));
        let params = json!({"thickness":0.25,"material":7,"rim":{"kind":"round","width":0.0625,"segments":3}});
        assert_eq!(c.send(json!({"command":"apply","expected_revision":1,"request_id":"legacy","commands":[{"command":"apply_to_target","target":target(),"operation":{"kind":"shell_finish","params":params}}]}))["ok"],false);
        assert_eq!(ok(&mut c, json!({"command":"get_mesh"})), before);
        let command = if direct {
            json!({"command":"operation","operation":{"kind":"shell_holed_sheet","parameters":{"faces":old,"params":params}},"output_prefix":"case"})
        } else {
            json!({"command":"apply_to_target","target":target(),"operation":{"kind":"shell_holed_sheet","params":params},"output_prefix":"case"})
        };
        ok(
            &mut c,
            json!({"command":"apply","expected_revision":1,"request_id":"new","commands":[command]}),
        );
        check(&mut c, 0.25);
        assert_eq!(refs(&mut c, "case.front"), old);
        assert_eq!(refs(&mut c, "panel.faces"), old);
    }
}
