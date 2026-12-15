use super::{Client, Value, json};
fn ok(c: &mut Client, q: Value) -> Value {
    let r = c.send(q);
    assert_eq!(r["ok"], true, "{r}");
    r["result"].clone()
}
fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../../docs/examples/extrude-section/program.json"
    ))
    .unwrap()
}
fn target() -> Value {
    json!({"source":{"kind":"output","step":"port","role":"faces"},"entity_kind":"face","min_count":16,"max_count":16})
}
fn measure(c: &mut Client, h: f64, source_height: f64) {
    let s = ok(c, json!({"command":"inspect"}));
    assert_eq!(s["mesh"]["vertices"], 32);
    assert_eq!(s["mesh"]["edges"], 72);
    assert_eq!(s["mesh"]["faces"], 40);
    assert_eq!(s["mesh"]["triangles"], 64);
    assert_eq!(s["mesh"]["components"], 2);
    assert_eq!(s["mesh"]["boundary_edges"], 0);
    assert_eq!(s["mesh"]["euler_characteristic"], 0);
    let t = h / source_height;
    let area = 5. * ((2. - t) * (1. - t / 4.) - (0.625 - t / 4.) * (0.375 - t / 8.));
    assert!(
        (s["mesh"]["signed_volume"].as_f64().unwrap() - 451. / 96. * source_height - area * 0.3125)
            .abs()
            < 1e-12
    );
    for (role, count) in [
        ("faces", 24),
        ("bottom", 8),
        ("top", 8),
        ("walls", 8),
        ("outer_walls", 4),
        ("hole_0", 4),
        ("section_sources", 8),
        ("untouched", 16),
    ] {
        assert_eq!(
            ok(
                c,
                json!({"command":"resolve","name":format!("spacer.{role}")})
            )["references"]
                .as_array()
                .unwrap()
                .len(),
            count
        );
    }
    let quality = ok(
        c,
        json!({"command":"assess_uv_quality","expected_revision":s["revision"],"selection":"spacer.faces","options":{"channel":0,"texture_size":[1024,1024],"limits":{"maximum_degenerate_triangles":0,"maximum_mirrored_triangles":0},"hotspot_limit":0}}),
    );
    assert_eq!(quality["read_only"], true);
    assert_eq!(quality["report"]["passed"], true);
}
#[test]
fn reference_extrude_section_discovery_scalar_preview_replay_and_source_edits() {
    let mut c = Client::reference();
    assert_eq!(
        ok(&mut c, json!({"command":"capabilities"}))["extrude_section"]["native_capability"],
        "extrude_section_v1"
    );
    for detail in ["compact", "full"] {
        let d = ok(
            &mut c,
            json!({"command":"describe_operation","operation":"extrude_section","detail":detail}),
        );
        assert!(d.to_string().contains("start_offset"));
        assert!(d.to_string().contains("strict"));
        if detail == "full" {
            for schema in ["operation", "selection_operation", "program_edit"] {
                assert!(d["schemas"][schema].is_object());
            }
        }
    }
    assert!(
        ok(
            &mut c,
            json!({"command":"search_operations","query":"associative section spacer"})
        )
        .to_string()
        .contains("extrude_section")
    );
    assert!(
        ok(&mut c, json!({"command":"schema"}))
            .to_string()
            .contains("extrude_section")
    );
    let commands = json!([{"command":"define_program","program":fixture()}]);
    ok(
        &mut c,
        json!({"command":"apply","expected_revision":0,"request_id":"spacer","commands":commands,"detail":"compact"}),
    );
    measure(&mut c, 0.5, 2.);
    let before = ok(&mut c, json!({"command":"get_mesh"}));
    let edit = json!([{"command":"set_parameters","values":{"plane_height":1.5}}]);
    let p = ok(
        &mut c,
        json!({"command":"prepare","expected_revision":1,"request_id":"new-section","commands":edit,"detail":"compact"}),
    );
    assert_eq!(p["preview"], json!({"vertices":32,"edges":72,"faces":40}));
    assert_eq!(p["base_revision"], 1);
    assert_eq!(ok(&mut c, json!({"command":"get_mesh"})), before);
    ok(
        &mut c,
        json!({"command":"commit","token":p["token"],"detail":"compact"}),
    );
    measure(&mut c, 1.5, 2.);
    assert_eq!(
        ok(
            &mut c,
            json!({"command":"apply","expected_revision":p["base_revision"],"request_id":"new-section","commands":edit,"detail":"compact"})
        )["receipt"]["replayed"],
        true
    );
    ok(
        &mut c,
        json!({"command":"apply","expected_revision":2,"request_id":"taller-source","commands":[{"command":"set_parameters","values":{"source_height":4}}]}),
    );
    measure(&mut c, 1.5, 4.);
    let before = ok(&mut c, json!({"command":"get_mesh"}));
    for (name, values) in [
        ("overlap", json!({"start_offset":0})),
        ("zero-thickness", json!({"thickness":0})),
        ("world-bound", json!({"coordinate_bound":1})),
    ] {
        assert_eq!(c.send(json!({"command":"apply","expected_revision":3,"request_id":name,"commands":[{"command":"set_parameters","values":values}]}))["ok"],false);
        assert_eq!(ok(&mut c, json!({"command":"get_mesh"})), before);
    }
}
#[test]
fn reference_extrude_section_direct_and_selected_routes_preserve_literal_source() {
    for direct in [false, true] {
        let mut c = Client::reference();
        let mut p = fixture();
        p["steps"].as_array_mut().unwrap().pop();
        ok(
            &mut c,
            json!({"command":"apply","expected_revision":0,"request_id":"source","commands":[{"command":"define_program","program":p},{"command":"bake_program"}]}),
        );
        let source = ok(&mut c, json!({"command":"get_mesh"}))["mesh"].clone();
        let ids = ok(
            &mut c,
            json!({"command":"resolve_target","expected_revision":1,"target":target()}),
        )["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["entity"]["id"].as_u64().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(ids.len(), 16);
        let controls = json!({"plane":{"origin":[0,0,0.5],"normal":[-0.75,0,1]},"start_offset":6.25,"thickness":0.3125,"material":71,"coordinate_bound":32,"max_rounding_error":0});
        let operation = if direct {
            json!({"command":"operation","operation":{"kind":"extrude_section","parameters":{"faces":ids,"params":controls}},"output_prefix":"spacer"})
        } else {
            json!({"command":"apply_to_target","target":target(),"operation":{"kind":"extrude_section","params":controls},"output_prefix":"spacer"})
        };
        ok(
            &mut c,
            json!({"command":"apply","expected_revision":1,"request_id":"plate","commands":[operation]}),
        );
        measure(&mut c, 0.5, 2.);
        let actual = ok(&mut c, json!({"command":"get_mesh"}))["mesh"].clone();
        for kind in ["vertices", "edges", "faces"] {
            for (id, record) in source[kind].as_object().unwrap() {
                assert_eq!(
                    serde_json::to_vec(&actual[kind][id]).unwrap(),
                    serde_json::to_vec(record).unwrap()
                );
            }
        }
        assert_eq!(source["game_attributes"], actual["game_attributes"]);
    }
}
