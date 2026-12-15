use super::{Client, Value, json};
use std::collections::{BTreeMap, BTreeSet};
#[track_caller]
fn ok(c: &mut Client, q: Value) -> Value {
    let r = c.send(q);
    assert_eq!(r["ok"], true, "{r}");
    r["result"].clone()
}
fn target(step: &str, count: usize) -> Value {
    json!({"source":{"kind":"output","step":step,"role":"faces"},"entity_kind":"face","min_count":count,"max_count":count})
}
fn gland_target() -> Value {
    let roles = [
        ("top", 1),
        ("bottom", 1),
        ("outer_walls", 5),
        ("hole_walls", 3),
    ];
    let targets = roles.map(|(role, count)| {
        json!({
            "source": {"kind":"output","step":"grommet_body","role":role},
            "entity_kind":"face","min_count":count,"max_count":count
        })
    });
    json!({"source":{"kind":"union","targets":targets},"entity_kind":"face","min_count":10,"max_count":10})
}
fn params() -> Value {
    json!({"plane":{"origin":[0,0,1.125],"normal":[-0.25,0.125,1]},"keep":"negative","cap":true,"material":79,"max_rounding_error":1e-6})
}
fn ids(c: &mut Client, t: Value) -> BTreeSet<u64> {
    ok(
        c,
        json!({"command":"resolve_target","expected_revision":1,"target":t}),
    )["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["entity"]["id"].as_u64().unwrap())
        .collect()
}
fn protected(m: &Value, faces: &BTreeSet<u64>) -> Vec<u8> {
    let f = faces
        .iter()
        .map(|id| (id.to_string(), m["faces"][id.to_string()].clone()))
        .collect::<BTreeMap<_, _>>();
    let vertices = f
        .values()
        .flat_map(|f| {
            f["vertices"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_u64().unwrap())
        })
        .collect::<BTreeSet<_>>();
    assert_eq!(f.len(), 10);
    assert_eq!(vertices.len(), 16);
    let v = vertices
        .iter()
        .map(|id| (id.to_string(), m["vertices"][id.to_string()].clone()))
        .collect::<BTreeMap<_, _>>();
    let e = m["edges"]
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, e)| {
            e["vertices"]
                .as_array()
                .unwrap()
                .iter()
                .all(|v| vertices.contains(&v.as_u64().unwrap()))
        })
        .collect::<BTreeMap<_, _>>();
    assert_eq!(e.len(), 24);
    let attributes = ["uv1", "colors"].map(|name| {
        faces
            .iter()
            .map(|id| {
                (
                    id.to_string(),
                    m["game_attributes"][name][id.to_string()].clone(),
                )
            })
            .collect::<BTreeMap<_, _>>()
    });
    serde_json::to_vec(&json!({"faces":f,"vertices":v,"edges":e,"attributes":attributes})).unwrap()
}
#[test]
fn reference_plane_trim_mixed_public_read_selection_direct_and_frozen_records() {
    for direct in [false, true] {
        let mut c = Client::reference();
        let source: Value = serde_json::from_str(include_str!(
            "../../../../docs/examples/plane-trim-mixed/frozen-source.program.json"
        ))
        .unwrap();
        ok(
            &mut c,
            json!({"command":"apply","expected_revision":0,"request_id":"source","commands":[{"command":"define_program","program":source}]}),
        );
        let m = ok(&mut c, json!({"command":"get_mesh"}))["mesh"].clone();
        let frozen: Value = serde_json::from_str(include_str!(
            "../../../mesh-model/tests/fixtures/plane-trim-mixed-components.mesh.json"
        ))
        .unwrap();
        assert_eq!(
            serde_json::to_vec(&m).unwrap(),
            serde_json::to_vec(&frozen).unwrap()
        );
        let main = ids(&mut c, target("housing", 32));
        let gland = ids(&mut c, gland_target());
        let original = protected(&m, &gland);
        let section = ok(
            &mut c,
            json!({"command":"inspect_section","expected_revision":1,"target":target("housing",32),"plane":params()["plane"]}),
        );
        assert_eq!(section["entity_scope"], "published");
        assert_eq!(section["read_only"], true);
        let region = &section["report"]["regions"][0];
        assert_eq!(region["outer"].as_array().unwrap().len(), 8);
        assert_eq!(region["holes"][0].as_array().unwrap().len(), 8);
        assert!(
            region["source_faces"]
                .as_array()
                .unwrap()
                .iter()
                .all(|v| main.contains(&v.as_u64().unwrap()))
        );
        assert_eq!(c.send(json!({"command":"inspect_section","expected_revision":1,"target":gland_target(),"plane":params()["plane"]}))["ok"],false);
        assert_eq!(ok(&mut c, json!({"command":"get_mesh"}))["mesh"], m);
        ok(
            &mut c,
            json!({"command":"apply","expected_revision":1,"request_id":"bake","commands":[{"command":"bake_program"}]}),
        );
        assert_eq!(c.send(json!({"command":"apply","expected_revision":2,"request_id":"selected-ngon","commands":[{"command":"apply_to_target","target":gland_target(),"operation":{"kind":"plane_trim","params":params()}}]}))["ok"],false);
        assert_eq!(ok(&mut c, json!({"command":"get_mesh"}))["mesh"], m);
        let command = if direct {
            json!({"command":"operation","operation":{"kind":"plane_trim","parameters":{"faces":main,"params":params()}},"output_prefix":"cut"})
        } else {
            json!({"command":"apply_to_target","target":target("housing",32),"operation":{"kind":"plane_trim","params":params()},"output_prefix":"cut"})
        };
        ok(
            &mut c,
            json!({"command":"apply","expected_revision":2,"request_id":"trim","commands":[command]}),
        );
        let after = ok(&mut c, json!({"command":"get_mesh"}))["mesh"].clone();
        assert_eq!(protected(&after, &gland), original);
        let stats = ok(&mut c, json!({"command":"inspect"}));
        assert_eq!(stats["mesh"]["components"], 2);
        assert_eq!(stats["mesh"]["boundary_edges"], 0);
        assert!((stats["mesh"]["signed_volume"].as_f64().unwrap() - 229163. / 16384.).abs() < 2e-6);
        let untouched =
            ok(&mut c, json!({"command":"resolve","name":"cut.untouched"}))["references"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r["entity"]["id"].as_u64().unwrap())
                .collect::<BTreeSet<_>>();
        assert_eq!(untouched, gland);
    }
}
#[test]
fn reference_plane_trim_mixed_discovery_keeps_selected_domain_and_actual_triangle_bound() {
    let mut c = Client::reference();
    for detail in ["compact", "full"] {
        let d = ok(
            &mut c,
            json!({"command":"describe_operation","operation":"plane_trim","detail":detail}),
        );
        let text = d.to_string();
        assert!(text.contains("Unrelated unselected components may contain ordinary ngons"));
        assert!(text.contains("8192"));
        assert!(text.contains("n+2h-2"));
    }
    let d = ok(
        &mut c,
        json!({"command":"describe_command","command_name":"inspect_section"}),
    );
    let text = d["limits"].to_string();
    assert!(text.contains("8192 actual physical triangles including holes"));
    assert!(text.contains("only selected components must be simple tri/quads"));
}
