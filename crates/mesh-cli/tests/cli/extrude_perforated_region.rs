use super::{Client, Value, json};
fn ok(c: &mut Client, q: Value) -> Value {
    let r = c.send(q);
    assert_eq!(r["ok"], true, "{r}");
    r["result"].clone()
}
fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../../docs/examples/extrude-perforated-region/program.json"
    ))
    .unwrap()
}
fn count(c: &mut Client, name: &str, n: usize) {
    let i = ok(c, json!({"command":"inspect"}));
    assert_eq!(i["outputs"][name]["entities"].as_array().unwrap().len(), n);
    if n > 0 {
        assert_eq!(
            ok(c, json!({"command":"resolve","name":name}))["references"]
                .as_array()
                .unwrap()
                .len(),
            n
        );
    }
}
fn check(c: &mut Client, lift: f64) {
    let q = ok(c, json!({"command":"inspect"}));
    let m = &q["mesh"];
    assert_eq!(m["vertices"], 24);
    assert_eq!(m["edges"], 48);
    assert_eq!(m["faces"], 24);
    assert_eq!(m["triangles"], 48);
    assert_eq!(m["components"], 1);
    assert_eq!(m["boundary_edges"], 0);
    assert_eq!(m["euler_characteristic"], 0);
    assert!((m["signed_volume"].as_f64().unwrap() - (24. + 12. * lift)).abs() < 1e-12);
    for (name, n) in [
        ("cap", 4),
        ("top", 4),
        ("sides", 8),
        ("faces", 12),
        ("outer_walls", 4),
        ("hole_walls.vent", 4),
        ("untouched", 12),
        ("edges.root.vent", 4),
        ("edges.top.vent", 4),
        ("vertices.top", 8),
    ] {
        count(c, &format!("bezel.{name}"), n);
    }
    assert_eq!(
        ok(
            c,
            json!({"command":"ray_cast","origin":[0,0,3],"direction":[0,0,-1]})
        )["hit"],
        Value::Null
    );
    let r = ok(
        c,
        json!({"command":"ray_cast","origin":[1.5,0,3],"direction":[0,0,-1]}),
    );
    assert!(r["hit"].is_object());
    let cap = ok(c, json!({"command":"resolve","name":"bezel.cap"}));
    assert!(
        cap["references"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["entity"]["id"] == r["hit"]["face"])
    );
}
#[test]
fn reference_extrude_perforated_region_schema_editable_source_preview_replay() {
    let mut c = Client::reference();
    let caps = ok(&mut c, json!({"command":"capabilities"}));
    assert_eq!(
        caps["extrude_perforated_region"]["native_capability"],
        "extrude_perforated_region_v1"
    );
    for detail in ["compact", "full"] {
        let d = ok(
            &mut c,
            json!({"command":"describe_operation","operation":"extrude_perforated_region","detail":detail}),
        );
        assert!(d.to_string().contains("expected_count"));
        if detail == "full" {
            for form in ["operation", "selection_operation", "program_edit"] {
                assert!(d["schemas"][form].is_object());
            }
            assert!(
                d["schemas"]["selection_operation"]
                    .to_string()
                    .contains("expected_count")
            );
        }
    }
    assert!(
        ok(&mut c, json!({"command":"schema"}))
            .to_string()
            .contains("extrude_perforated_region")
    );
    ok(
        &mut c,
        json!({"command":"apply","expected_revision":0,"request_id":"armor","commands":[{"command":"define_program","program":fixture()}]}),
    );
    check(&mut c, 0.5);
    let before = ok(&mut c, json!({"command":"get_mesh"}));
    let commands = json!([{"command":"set_parameters","values":{"lift":0.75,"warp":0.5}}]);
    let pending = ok(
        &mut c,
        json!({"command":"prepare","expected_revision":1,"request_id":"raise","commands":commands,"detail":"compact"}),
    );
    assert_eq!(
        pending["preview"],
        json!({"vertices":24,"edges":48,"faces":24})
    );
    assert_eq!(ok(&mut c, json!({"command":"get_mesh"})), before);
    ok(
        &mut c,
        json!({"command":"commit","token":pending["token"],"detail":"compact"}),
    );
    check(&mut c, 0.75);
    assert_eq!(
        ok(
            &mut c,
            json!({"command":"apply","expected_revision":pending["base_revision"],"request_id":"raise","commands":commands,"detail":"compact"})
        )["receipt"]["replayed"],
        true
    );
    let before = ok(&mut c, json!({"command":"get_mesh"}));
    let mut bad = fixture();
    let op = bad["steps"].as_array_mut().unwrap().last_mut().unwrap();
    op["action"]["operation"]["holes"][0]["target"]["min_count"] = json!(3);
    assert_eq!(c.send(json!({"command":"apply","expected_revision":2,"request_id":"range","commands":[{"command":"replace_program","program":bad}]}))["ok"],false);
    assert_eq!(ok(&mut c, json!({"command":"get_mesh"})), before);
}
#[test]
fn reference_extrude_perforated_region_named_secondary_requires_exact_count() {
    let mut c = Client::reference();
    let mut p = fixture();
    let action = p["steps"].as_array_mut().unwrap().pop().unwrap()["action"].clone();
    ok(
        &mut c,
        json!({"command":"apply","expected_revision":0,"request_id":"source","commands":[{"command":"define_program","program":p},{"command":"bake_program"},{"command":"select_target","name":"vent","target":action["operation"]["holes"][0]["target"]}]}),
    );
    let before = ok(&mut c, json!({"command":"get_mesh"}));
    let params = json!({"direction":[0,0,1],"offset":[0,0,0.5],"scale":[1,1],"twist_degrees":0,"segments":1,"pivot":[0,0,0],"tangent":[1,0,0]});
    for count in [3, 5] {
        assert_eq!(c.send(json!({"command":"apply","expected_revision":1,"request_id":format!("bad-{count}"),"commands":[{"command":"apply_to_target","target":action["target"],"operation":{"kind":"extrude_perforated_region","holes":[{"name":"vent","selection":"vent","expected_count":count}],"params":params},"output_prefix":"bezel"}]}))["ok"],false);
        assert_eq!(ok(&mut c, json!({"command":"get_mesh"})), before);
    }
    ok(
        &mut c,
        json!({"command":"apply","expected_revision":1,"request_id":"bezel","commands":[{"command":"apply_to_target","target":action["target"],"operation":{"kind":"extrude_perforated_region","holes":[{"name":"vent","selection":"vent","expected_count":4}],"params":params},"output_prefix":"bezel"}]}),
    );
    check(&mut c, 0.5);
}
