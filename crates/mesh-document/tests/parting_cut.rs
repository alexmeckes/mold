use mesh_document::{program::Program, *};
use mesh_model::{OperationPlan, PolyMesh};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "parting-public-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../docs/examples/parting-cut/program.json"
    ))
    .unwrap()
}
fn definition(p: Value) -> Program {
    serde_json::from_value(p).unwrap()
}
fn commands(v: Value) -> Vec<Command> {
    serde_json::from_value(v).unwrap()
}
fn ids(c: &Content, name: &str) -> BTreeSet<mesh_model::FaceId> {
    c.outputs[name]
        .entities
        .iter()
        .map(|e| match e {
            EntityRef::Face(f) => *f,
            _ => panic!("face role"),
        })
        .collect()
}
fn volume(m: &PolyMesh, faces: &BTreeSet<mesh_model::FaceId>) -> f64 {
    let mut q = m.clone();
    q.faces.retain(|i, _| faces.contains(i));
    q.game_attributes.uv1.retain(|i, _| faces.contains(i));
    q.game_attributes.colors.retain(|i, _| faces.contains(i));
    let t = mesh_model::triangulate(&q).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|p| {
            let [a, b, c] = p.map(|i| t.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
fn footprint(t: f64) -> f64 {
    4. * ((2. - t) * (1. - t / 4.) - (0.625 - t / 4.) * (0.375 - t / 8.))
}
fn interval(a: f64, b: f64, h: f64) -> f64 {
    (b - a) * (footprint(a / h) + 4. * footprint((a + b) / (2. * h)) + footprint(b / h)) / 6.
}
fn check(c: &Content, center: f64, width: f64, h: f64, reverse: bool) {
    assert_eq!(
        (
            c.mesh.vertices.len(),
            c.mesh.edges.len(),
            c.mesh.faces.len()
        ),
        (48, 136, 88)
    );
    assert_eq!(
        mesh_model::triangulate(&c.mesh)
            .unwrap()
            .mesh
            .triangles
            .len(),
        96
    );
    let lo = center - 5. * width / 8.;
    let hi = center + 5. * width / 8.;
    let neg = ids(c, "part.negative");
    let pos = ids(c, "part.positive");
    let caps = ids(c, "part.caps");
    assert_eq!((neg.len(), pos.len(), caps.len()), (44, 44, 32));
    assert!(neg.is_disjoint(&pos));
    assert_eq!(ids(c, "part.faces"), neg.union(&pos).copied().collect());
    for (side, faces, a, b, material, plane) in [
        (
            "negative",
            &neg,
            if reverse { hi } else { 0. },
            if reverse { h } else { lo },
            81,
            if reverse { hi } else { lo },
        ),
        (
            "positive",
            &pos,
            if reverse { 0. } else { hi },
            if reverse { lo } else { h },
            82,
            if reverse { lo } else { hi },
        ),
    ] {
        assert!((volume(&c.mesh, faces) - interval(a, b, h)).abs() < 1e-12);
        let cap = ids(c, &format!("part.{side}_caps"));
        assert_eq!(cap.len(), 16);
        assert!(cap.is_subset(faces));
        for id in cap {
            let f = &c.mesh.faces[&id];
            assert_eq!(f.material, material);
            assert_eq!(f.shading, mesh_model::FaceShading::Flat);
            assert_eq!(f.vertices.len(), 3);
            for v in &f.vertices {
                let p = c.mesh.vertices[v];
                assert_eq!(f64::from(p[2]) - 0.75 * f64::from(p[0]), plane);
            }
        }
    }
    assert_eq!(ids(c, "port.faces").len(), 56);
    assert!(ids(c, "port.faces").is_disjoint(&caps));
    assert_eq!(ids(c, "port.group_wall_a").len(), 6);
    assert!(c.outputs["part.untouched"].entities.is_empty());
    for id in ids(c, "port.faces") {
        assert_eq!(c.mesh.faces[&id].material, 13);
        assert!(c.mesh.game_attributes.uv1.contains_key(&id));
        assert!(c.mesh.game_attributes.colors.contains_key(&id));
    }
}
#[test]
fn parting_cut_program_poses_source_edit_reversal_and_replay() {
    for reverse in [false, true] {
        let mut p = fixture();
        if reverse {
            p["steps"][3]["action"]["operation"]["params"]["plane"]["normal"] =
                json!([0.75, 0, -1]);
        }
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands(
            "part",
            vec![Command::DefineProgram {
                program: definition(p),
            }],
            &mut Reference,
        )
        .unwrap();
        check(d.content(), 1., 0.625, 2., reverse);
        let before = d.content().clone();
        let change = vec![Command::SetParameters {
            values: BTreeMap::from([("center".into(), 1.25), ("kerf_width".into(), 0.3125)]),
        }];
        let pending = d
            .prepare_commands("pose", change.clone(), &mut Reference)
            .unwrap();
        check(pending.preview(), 1.25, 0.3125, 2., reverse);
        assert_eq!(d.content(), &before);
        d.commit(pending).unwrap();
        assert!(
            d.apply_commands("pose", change, &mut Reference)
                .unwrap()
                .replayed
        );
        check(d.content(), 1.25, 0.3125, 2., reverse);
        d.apply_commands(
            "source-edit",
            vec![Command::SetParameters {
                values: BTreeMap::from([("source_height".into(), 4.)]),
            }],
            &mut Reference,
        )
        .unwrap();
        check(d.content(), 1.25, 0.3125, 4., reverse);
        let text = d.to_json().unwrap();
        assert_eq!(Document::from_json(&text).unwrap().to_json().unwrap(), text);
    }
}
#[test]
fn parting_cut_direct_and_selected_two_piece_edge_ancestry_never_names_caps() {
    for direct in [false, true] {
        let mut p = fixture();
        p["steps"].as_array_mut().unwrap().truncate(3);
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
        let edge = json!({"source":{"kind":"intersection","targets":[{"source":{"kind":"edges","target":{"source":{"kind":"output","step":"port","role":"group_wall_a"},"entity_kind":"face","min_count":1,"max_count":1}},"entity_kind":"edge","min_count":4,"max_count":4},{"source":{"kind":"edges","target":{"source":{"kind":"output","step":"port","role":"group_wall_b"},"entity_kind":"face","min_count":1,"max_count":1}},"entity_kind":"edge","min_count":4,"max_count":4}]},"entity_kind":"edge","min_count":1,"max_count":1});
        d.apply_commands("annotate",commands(json!([{"command":"select_target","name":"old_edge","target":edge},{"command":"apply_to_selection","name":"old_edge","operation":{"kind":"set_edge_attributes","seam":true,"crease":0.375}},{"command":"select_target","name":"old_wall","target":{"source":{"kind":"output","step":"port","role":"group_wall_a"},"entity_kind":"face","min_count":1,"max_count":1}}])),&mut Reference).unwrap();
        let selected = d.mesh().faces.keys().copied().collect::<Vec<_>>();
        let mut params = fixture()["steps"][3]["action"]["operation"]["params"].clone();
        params["plane"]["origin"][2] = json!(1.);
        params["kerf_width"] = json!(0.625);
        let op = if direct {
            json!({"command":"operation","operation":{"kind":"parting_cut","parameters":{"faces":selected,"params":params}},"output_prefix":"part"})
        } else {
            json!({"command":"apply_to_target","target":{"source":{"kind":"output","step":"port","role":"faces"},"entity_kind":"face","min_count":16,"max_count":16},"operation":{"kind":"parting_cut","params":params},"output_prefix":"part"})
        };
        d.apply_commands("cut", commands(json!([op])), &mut Reference)
            .unwrap();
        check(d.content(), 1., 0.625, 2., false);
        let old_wall = &d.content().selections["old_wall"];
        assert_eq!(old_wall.entities.len(), 6);
        let caps = ids(d.content(), "part.caps");
        assert!(
            old_wall
                .entities
                .iter()
                .all(|e| matches!(e,EntityRef::Face(f) if !caps.contains(f)))
        );
        let pieces = &d.content().selections["old_edge"].entities;
        assert_eq!(pieces.len(), 2);
        let mut sides = BTreeSet::new();
        for e in pieces {
            let EntityRef::Edge(id) = e else {
                panic!("edge")
            };
            let edge = &d.mesh().edges[id];
            assert!(edge.seam);
            assert_eq!(edge.crease.to_bits(), 0.375f32.to_bits());
            let h = edge.vertices.map(|v| {
                let p = d.mesh().vertices[&v];
                f64::from(p[2]) - 0.75 * f64::from(p[0])
            });
            if h.iter().all(|v| *v <= 39. / 64.) {
                sides.insert("negative");
            } else {
                assert!(h.iter().all(|v| *v >= 89. / 64.));
                sides.insert("positive");
            }
        }
        assert_eq!(sides, BTreeSet::from(["negative", "positive"]));
        d.apply_commands("two-pieces",commands(json!([{"command":"apply_to_target","target":{"source":{"kind":"named","name":"old_edge"},"entity_kind":"edge","min_count":2,"max_count":2},"operation":{"kind":"set_edge_attributes","seam":true,"crease":0.5}}])),&mut Reference).unwrap();
    }
}
#[test]
fn parting_cut_partial_missed_joint_precision_and_invalid_controls_reject_atomically() {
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
    let mut cases = Vec::new();
    for width in [0., -1., 8.] {
        let mut p = fixture();
        p["steps"][3]["action"]["operation"]["params"]["kerf_width"] = json!(width);
        cases.push(p);
    }
    let mut p = fixture();
    p["steps"][3]["action"]["target"]["source"]["role"] = json!("group_partial");
    p["steps"][3]["action"]["target"]["min_count"] = json!(15);
    p["steps"][3]["action"]["target"]["max_count"] = json!(15);
    cases.push(p);
    let low = 1. + 5. / 2f64.powi(28);
    let high = 2. - 1. / 2f64.powi(12);
    let mut p = fixture();
    p["steps"][3]["action"]["operation"]["params"]["plane"]["origin"][2] = json!((low + high) / 2.);
    p["steps"][3]["action"]["operation"]["params"]["kerf_width"] = json!((high - low) * 0.8);
    p["steps"][3]["action"]["operation"]["params"]["max_rounding_error"] = json!(1e-5);
    cases.push(p);
    for (i, p) in cases.into_iter().enumerate() {
        assert!(
            d.apply_commands(
                &format!("bad-{i}"),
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
