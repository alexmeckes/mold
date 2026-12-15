use super::{Client, Value, json};
fn ok(c: &mut Client, q: Value) -> Value {
    let r = c.send(q);
    assert_eq!(r["ok"], true, "{r}");
    r["result"].clone()
}
fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../../docs/examples/stitch-boundary-loops/program.json"
    ))
    .unwrap()
}
#[test]
fn reference_stitch_boundary_loops_full_compact_semantic_anchors_and_exact_bound() {
    let mut c = Client::reference();
    assert_eq!(
        ok(&mut c, json!({"command":"capabilities"}))["stitch_boundary_loops"]["native_capability"],
        "stitch_boundary_loops_v1"
    );
    for detail in ["compact", "full"] {
        let d = ok(
            &mut c,
            json!({"command":"describe_operation","operation":"stitch_boundary_loops","detail":detail}),
        );
        let s = d.to_string();
        assert!(s.contains("stitch_boundary_loops_v1") && s.contains("max_displacement"));
        if detail == "full" {
            for name in ["operation", "selection_operation", "program_edit"] {
                assert!(d["schemas"][name].is_object());
            }
        }
    }
    assert!(
        ok(
            &mut c,
            json!({"command":"search_operations","query":"weld bellows collar"})
        )
        .to_string()
        .contains("stitch_boundary_loops")
    );
    assert!(
        ok(&mut c, json!({"command":"schema"}))
            .to_string()
            .contains("stitch_boundary_loops")
    );
    ok(
        &mut c,
        json!({"command":"apply","expected_revision":0,"request_id":"collar","commands":[{"command":"define_program","program":fixture()}]}),
    );
    let s = ok(&mut c, json!({"command":"inspect"}));
    assert_eq!(s["mesh"]["vertices"], 30);
    assert_eq!(s["mesh"]["faces"], 27);
    assert_eq!(s["mesh"]["boundary_edges"], 0);
    let seam = ok(
        &mut c,
        json!({"command":"resolve","name":"joined.edges.seam"}),
    );
    assert_eq!(seam["references"].as_array().unwrap().len(), 5);
    let before = ok(&mut c, json!({"command":"get_mesh"}));
    let below = f64::from_bits(0.125_f64.to_bits() - 1);
    assert_eq!(below as f32, 0.125_f32);
    let rejected=c.send(json!({"command":"apply","expected_revision":1,"request_id":"unrounded-bound","commands":[{"command":"set_parameters","values":{"max_displacement":below}}]}));
    assert_eq!(rejected["ok"], false);
    assert!(rejected.to_string().contains("displacement"));
    assert_eq!(ok(&mut c, json!({"command":"get_mesh"})), before);
    let mut bad = fixture();
    bad["steps"][2]["action"]["operation"]["params"]["primary_start"]["entity_kind"] =
        json!("edge");
    assert_eq!(c.send(json!({"command":"apply","expected_revision":1,"request_id":"wrong-anchor-kind","commands":[{"command":"replace_program","program":bad}]}))["ok"],false);
    assert_eq!(ok(&mut c, json!({"command":"get_mesh"})), before);
    let commands = json!([{"command":"set_parameters","values":{"collar_length":0.03125,"bellows_scale":1.1875}}]);
    let pending = ok(
        &mut c,
        json!({"command":"prepare","expected_revision":1,"request_id":"shape","commands":commands,"detail":"compact"}),
    );
    assert_eq!(pending["base_revision"], 1);
    assert_eq!(
        pending["preview"],
        json!({"vertices":30,"edges":55,"faces":27})
    );
    assert_eq!(ok(&mut c, json!({"command":"get_mesh"})), before);
    ok(
        &mut c,
        json!({"command":"commit","token":pending["token"],"detail":"compact"}),
    );
    assert_ne!(ok(&mut c, json!({"command":"get_mesh"})), before);
    assert_eq!(
        ok(
            &mut c,
            json!({"command":"apply","expected_revision":pending["base_revision"],"request_id":"shape","commands":commands,"detail":"compact"})
        )["receipt"]["replayed"],
        true
    );
}
#[test]
fn reference_stitch_boundary_loops_direct_uses_current_resolved_u64_ids() {
    let mut c = Client::reference();
    let full = fixture();
    let mut source = full.clone();
    source["steps"].as_array_mut().unwrap().truncate(2);
    ok(
        &mut c,
        json!({"command":"apply","expected_revision":0,"request_id":"source","commands":[{"command":"define_program","program":source},{"command":"bake_program"}]}),
    );
    let edit = &full["steps"][2]["action"];
    let primary = ok(
        &mut c,
        json!({"command":"resolve_target","expected_revision":1,"target":edit["target"]}),
    )["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["entity"]["id"].as_u64().unwrap())
        .collect::<Vec<_>>();
    let moving=ok(&mut c,json!({"command":"resolve_target","expected_revision":1,"target":edit["operation"]["moving"]}))["candidates"].as_array().unwrap().iter().map(|r|r["entity"]["id"].as_u64().unwrap()).collect::<Vec<_>>();
    let primary_start = ok(
        &mut c,
        json!({"command":"resolve","name":"duct.vertices.group_start"}),
    )["references"][0]["entity"]["id"]
        .as_u64()
        .unwrap();
    let moving_start = ok(
        &mut c,
        json!({"command":"resolve","name":"bellows.vertices.group_start"}),
    )["references"][0]["entity"]["id"]
        .as_u64()
        .unwrap();
    assert_eq!((primary.len(), moving.len()), (5, 5));
    ok(
        &mut c,
        json!({"command":"apply","expected_revision":1,"request_id":"direct-stitch","commands":[{"command":"operation","operation":{"kind":"stitch_boundary_loops","parameters":{"primary":primary,"moving":moving,"params":{"primary_start":primary_start,"moving_start":moving_start,"max_displacement":0.125}}},"output_prefix":"joined"}]}),
    );
    let s = ok(&mut c, json!({"command":"inspect"}));
    assert_eq!(s["mesh"]["vertices"], 30);
    assert_eq!(s["mesh"]["edges"], 55);
    assert_eq!(s["mesh"]["faces"], 27);
    assert_eq!(s["mesh"]["boundary_edges"], 0);
    let seam = ok(
        &mut c,
        json!({"command":"resolve","name":"joined.vertices.seam"}),
    );
    assert_eq!(
        seam["references"][0]["entity"]["id"].as_u64().unwrap(),
        primary_start
    );
}
