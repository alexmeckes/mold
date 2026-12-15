use mesh_document::{program::Program, *};
use mesh_model::{OperationPlan, PolyMesh};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "perforated-region-public-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../docs/examples/extrude-perforated-region/program.json"
    ))
    .unwrap()
}
fn definition(v: Value) -> Program {
    serde_json::from_value(v).unwrap()
}
fn commands(v: Value) -> Vec<Command> {
    serde_json::from_value(v).unwrap()
}
fn ids(c: &Content, n: &str) -> BTreeSet<mesh_model::FaceId> {
    c.outputs[n]
        .entities
        .iter()
        .map(|e| match e {
            EntityRef::Face(f) => *f,
            _ => panic!("face"),
        })
        .collect()
}
fn volume(m: &PolyMesh) -> f64 {
    let t = mesh_model::triangulate(m).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|q| {
            let [a, b, c] = q.map(|i| t.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
fn check(c: &Content, lift: f64, segments: usize) {
    let m = &c.mesh;
    let n = 16 + 8 * segments;
    assert_eq!(
        (m.vertices.len(), m.edges.len(), m.faces.len()),
        (n, 2 * n, n)
    );
    assert_eq!(
        mesh_model::triangulate(m).unwrap().mesh.triangles.len(),
        2 * n
    );
    assert!((volume(m) - (24. + 12. * lift)).abs() < 1e-12);
    for (role, count) in [
        ("faces", 4 + 8 * segments),
        ("cap", 4),
        ("top", 4),
        ("sides", 8 * segments),
        ("side_faces", 8 * segments),
        ("outer_walls", 4 * segments),
        ("hole_walls.vent", 4 * segments),
        ("untouched", 12),
    ] {
        assert_eq!(c.outputs[&format!("bezel.{role}")].entities.len(), count);
    }
    assert_eq!(ids(c, "patch.faces"), ids(c, "bezel.cap"));
    assert_eq!(ids(c, "bezel.cap"), ids(c, "bezel.top"));
    let outer = ids(c, "bezel.outer_walls");
    let inner = ids(c, "bezel.hole_walls.vent");
    assert!(outer.is_disjoint(&inner));
    assert_eq!(
        ids(c, "bezel.sides"),
        outer.union(&inner).copied().collect()
    );
    for (role, count) in [
        ("edges.root", 8),
        ("edges.top", 8),
        ("edges.root.vent", 4),
        ("edges.top.vent", 4),
        ("vertices.top", 8),
        ("vertices.ring_1", 8),
    ] {
        assert_eq!(c.outputs[&format!("bezel.{role}")].entities.len(), count);
    }
    for id in ids(c, "bezel.cap") {
        let f = &m.faces[&id];
        assert!(f.quad_diagonal.is_some());
        for (v, uv) in f.vertices.iter().zip(&f.corner_uvs) {
            let p = m.vertices[v];
            assert_eq!([p[0], p[1]], *uv);
        }
    }
    for id in ids(c, "bezel.sides") {
        let f = &m.faces[&id];
        assert_eq!(f.material, 5);
        assert_eq!(f.corner_uvs, vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]]);
        assert_eq!(m.game_attributes.uv1[&id], f.corner_uvs);
    }
}
#[test]
fn extrude_perforated_region_program_source_controls_preview_replay_and_roundtrip() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let p = definition(fixture());
    d.apply_commands(
        "bezel",
        vec![Command::DefineProgram { program: p }],
        &mut Reference,
    )
    .unwrap();
    check(d.content(), 0.5, 1);
    let before = d.content().clone();
    let edit = vec![Command::SetParameters {
        values: BTreeMap::from([("lift".into(), 0.75), ("warp".into(), 0.5)]),
    }];
    let pending = d
        .prepare_commands("higher", edit.clone(), &mut Reference)
        .unwrap();
    check(pending.preview(), 0.75, 1);
    assert_eq!(d.content(), &before);
    d.commit(pending).unwrap();
    assert!(
        d.apply_commands("higher", edit, &mut Reference)
            .unwrap()
            .replayed
    );
    check(d.content(), 0.75, 1);
    let text = d.to_json().unwrap();
    assert_eq!(Document::from_json(&text).unwrap().to_json().unwrap(), text);
}
#[test]
fn extrude_perforated_region_direct_named_holes_exact_count_and_retained_fields() {
    for direct in [false, true] {
        let mut p = fixture();
        let action = p["steps"].as_array_mut().unwrap().pop().unwrap()["action"].clone();
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands(
            "source",
            vec![
                Command::DefineProgram {
                    program: definition(p),
                },
                Command::BakeProgram {},
            ],
            &mut Reference,
        )
        .unwrap();
        let target = action["operation"]["holes"][0]["target"].clone();
        d.apply_commands(
            "name",
            commands(json!([{"command":"select_target","name":"vent_edges","target":target}])),
            &mut Reference,
        )
        .unwrap();
        let before = d.content().clone();
        let cap = ids(&before, "patch.faces");
        let params = json!({"direction":[0,0,1],"offset":[0,0,0.5],"scale":[1,1],"twist_degrees":0,"segments":1,"pivot":[0,0,0],"tangent":[1,0,0]});
        let bad = json!({"command":"apply_to_target","target":action["target"],"operation":{"kind":"extrude_perforated_region","holes":[{"name":"vent","selection":"vent_edges","expected_count":3}],"params":params},"output_prefix":"bezel"});
        assert!(
            d.apply_commands("bad-count", commands(json!([bad])), &mut Reference)
                .is_err()
        );
        assert_eq!(d.content(), &before);
        let operation = if direct {
            let holes = before.selections["vent_edges"]
                .entities
                .iter()
                .map(|e| match e {
                    EntityRef::Edge(id) => *id,
                    _ => panic!("edge"),
                })
                .collect::<Vec<_>>();
            json!({"command":"operation","operation":{"kind":"extrude_perforated_region","parameters":{"faces":cap,"holes":[{"name":"vent","edges":holes}],"params":params}},"output_prefix":"bezel"})
        } else {
            json!({"command":"apply_to_target","target":action["target"],"operation":{"kind":"extrude_perforated_region","holes":[{"name":"vent","selection":"vent_edges","expected_count":4}],"params":params},"output_prefix":"bezel"})
        };
        d.apply_commands("bezel", commands(json!([operation])), &mut Reference)
            .unwrap();
        check(d.content(), 0.5, 1);
        for (id, p) in &before.mesh.vertices {
            assert_eq!(p.map(f32::to_bits), d.mesh().vertices[id].map(f32::to_bits));
        }
        for (id, f) in &before.mesh.faces {
            let out = &d.mesh().faces[id];
            if !cap.contains(id) {
                assert_eq!(
                    serde_json::to_vec(f).unwrap(),
                    serde_json::to_vec(out).unwrap()
                );
            }
            assert_eq!(f.corner_uvs, out.corner_uvs);
            assert_eq!(f.material, out.material);
            assert_eq!(f.shading, out.shading);
            assert_eq!(f.hole_starts, out.hole_starts);
            assert_eq!(f.hole_names, out.hole_names);
            for (a, b) in [(
                &before.mesh.game_attributes.uv1,
                &d.mesh().game_attributes.uv1,
            )] {
                assert_eq!(a[id], b[id]);
            }
            assert_eq!(
                before.mesh.game_attributes.colors[id],
                d.mesh().game_attributes.colors[id]
            );
        }
    }
}
#[test]
fn extrude_perforated_region_rejects_missing_wrong_range_and_non_rim_targets_atomically() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "source",
        vec![Command::DefineProgram {
            program: definition(fixture()),
        }],
        &mut Reference,
    )
    .unwrap();
    let before = d.content().clone();
    let rev = d.revision();
    for label in ["missing", "range", "duplicate", "wrong-kind", "partial"] {
        let mut p = fixture();
        let a = p["steps"].as_array_mut().unwrap().last_mut().unwrap();
        match label {
            "missing" => a["action"]["operation"]["holes"] = json!([]),
            "range" => a["action"]["operation"]["holes"][0]["target"]["min_count"] = json!(3),
            "duplicate" => {
                let h = a["action"]["operation"]["holes"][0].clone();
                a["action"]["operation"]["holes"]
                    .as_array_mut()
                    .unwrap()
                    .push(h);
            }
            "wrong-kind" => {
                a["action"]["operation"]["holes"][0]["target"]["entity_kind"] = json!("face")
            }
            _ => {
                a["action"]["operation"]["holes"][0]["target"]["source"] = json!({"kind":"edges","target":{"source":{"kind":"output","step":"source","role":"group_bottom"},"entity_kind":"face","min_count":4,"max_count":4}});
                a["action"]["operation"]["holes"][0]["target"]["min_count"] = json!(12);
                a["action"]["operation"]["holes"][0]["target"]["max_count"] = json!(12);
            }
        }
        assert!(
            d.apply_commands(
                label,
                vec![Command::ReplaceProgram {
                    program: definition(p)
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), rev);
    }
}
