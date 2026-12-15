//! Public ordinary routing uses the real frozen tilted, tapered port.
use mesh_document::{program::Program, *};
use mesh_model::{FaceId, OperationPlan, PolyMesh};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "section-extrude-public-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../docs/examples/extrude-section/program.json"
    ))
    .unwrap()
}
fn program(v: Value) -> Program {
    serde_json::from_value(v).unwrap()
}
fn faces(c: &Content, name: &str) -> Vec<FaceId> {
    c.outputs[name]
        .entities
        .iter()
        .map(|e| match e {
            EntityRef::Face(id) => *id,
            _ => panic!("faces"),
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
fn check(c: &Content, h: f64, source_height: f64) -> BTreeSet<FaceId> {
    let m = &c.mesh;
    assert_eq!(
        (m.vertices.len(), m.edges.len(), m.faces.len()),
        (32, 72, 40)
    );
    assert_eq!(mesh_model::triangulate(m).unwrap().mesh.triangles.len(), 64);
    for (role, n) in [
        ("faces", 24),
        ("bottom", 8),
        ("top", 8),
        ("walls", 8),
        ("outer_walls", 4),
        ("hole_0", 4),
        ("section_sources", 8),
        ("untouched", 16),
    ] {
        assert_eq!(faces(c, &format!("spacer.{role}")).len(), n);
    }
    let t = h / source_height;
    let area = 5. * ((2. - t) * (1. - t / 4.) - (0.625 - t / 4.) * (0.375 - t / 8.));
    let added = area * 0.3125;
    assert!((volume(m) - (451. / 96. * source_height + added)).abs() < 1e-12);
    let source = faces(c, "port.faces").into_iter().collect::<BTreeSet<_>>();
    let added = faces(c, "spacer.faces")
        .into_iter()
        .collect::<BTreeSet<_>>();
    assert!(source.is_disjoint(&added));
    assert_eq!(
        faces(c, "spacer.untouched")
            .into_iter()
            .collect::<BTreeSet<_>>(),
        source
    );
    let observed = mesh_model::plane_trim::inspect_section(
        m,
        &source.iter().copied().collect::<Vec<_>>(),
        &mesh_model::plane_trim::Plane {
            origin: [0., 0., h],
            normal: [-0.75, 0., 1.],
        },
    )
    .unwrap();
    assert_eq!(
        faces(c, "spacer.section_sources")
            .into_iter()
            .collect::<BTreeSet<_>>(),
        observed.regions[0].source_faces.iter().copied().collect()
    );
    let walls = faces(c, "spacer.walls")
        .into_iter()
        .collect::<BTreeSet<_>>();
    let mut expected = BTreeSet::new();
    let normal = [-0.6, 0., 0.8];
    for (x0, y0, x1, y1) in [(2., 1., 1., 0.75), (0.625, 0.375, 0.375, 0.25)] {
        let x = x0 + (x1 - x0) * t;
        let y = y0 + (y1 - y0) * t;
        for off in [6.25, 6.5625] {
            for (x, y) in [(-x, -y), (x, -y), (x, y), (-x, y)] {
                expected.insert(
                    [x + off * normal[0], y, h + 0.75 * x + off * normal[2]].map(f64::to_bits),
                );
            }
        }
    }
    let created = added
        .iter()
        .flat_map(|id| m.faces[id].vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    assert_eq!(created.len(), 16);
    let actual = created
        .iter()
        .map(|id| m.vertices[id].map(|x| f64::from(x).to_bits()))
        .collect::<BTreeSet<_>>();
    assert_eq!(actual, expected);
    for id in &added {
        let f = &m.faces[id];
        assert_eq!(f.material, 71);
        assert_eq!(f.shading, mesh_model::FaceShading::Flat);
        for triangle in mesh_model::face_triangles(m, f).unwrap() {
            let [a, b, c] = triangle.map(|i| f.corner_uvs[i].map(f64::from));
            assert!((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]) > 0.);
        }
        assert!(!m.game_attributes.uv1.contains_key(id));
        assert!(!m.game_attributes.colors.contains_key(id));
        if walls.contains(id) {
            assert_eq!(f.vertices.len(), 4);
            assert_eq!(f.quad_diagonal, Some(mesh_model::QuadDiagonal::ZeroTwo));
        } else {
            assert_eq!(f.vertices.len(), 3);
        }
    }
    let new_edges = m
        .edges
        .values()
        .filter(|e| e.vertices.iter().all(|v| created.contains(v)))
        .collect::<Vec<_>>();
    assert_eq!(new_edges.len(), 40);
    assert_eq!(new_edges.iter().filter(|e| e.seam).count(), 18);
    assert!(new_edges.iter().all(|e| e.crease.to_bits() == 0));
    source
}
#[test]
fn extrude_section_program_regenerates_world_spacer_and_retains_native_replay() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let command = Command::DefineProgram {
        program: program(fixture()),
    };
    d.apply_commands("plate", vec![command.clone()], &mut Reference)
        .unwrap();
    check(d.content(), 0.5, 2.);
    let original = d.content().clone();
    let edit = vec![Command::SetParameters {
        values: BTreeMap::from([("plane_height".into(), 1.5)]),
    }];
    let pending = d
        .prepare_commands("new-section", edit.clone(), &mut Reference)
        .unwrap();
    check(pending.preview(), 1.5, 2.);
    assert_eq!(d.content(), &original);
    d.commit(pending).unwrap();
    assert!(
        d.apply_commands("new-section", edit, &mut Reference)
            .unwrap()
            .replayed
    );
    check(d.content(), 1.5, 2.);
    d.apply_commands(
        "source-edit",
        vec![Command::SetParameters {
            values: BTreeMap::from([("source_height".into(), 4.)]),
        }],
        &mut Reference,
    )
    .unwrap();
    check(d.content(), 1.5, 4.);
    let saved = d.to_json().unwrap();
    let mut reopened = Document::from_json(&saved).unwrap();
    assert_eq!(reopened.to_json().unwrap(), saved);
    assert_eq!(reopened.content(), d.content());
    assert!(
        reopened
            .apply_commands("plate", vec![command], &mut Reference)
            .unwrap()
            .replayed
    );
}
#[test]
fn extrude_section_selection_append_preserves_every_source_id_and_record() {
    let mut src = fixture();
    src["steps"].as_array_mut().unwrap().pop();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "source",
        vec![
            Command::DefineProgram {
                program: program(src),
            },
            Command::BakeProgram {},
        ],
        &mut Reference,
    )
    .unwrap();
    let before = d.mesh().clone();
    let target=serde_json::from_value(json!({"source":{"kind":"output","step":"port","role":"faces"},"entity_kind":"face","min_count":16,"max_count":16})).unwrap();
    let params=serde_json::from_value(json!({"plane":{"origin":[0,0,0.5],"normal":[-0.75,0,1]},"start_offset":6.25,"thickness":0.3125,"material":71,"coordinate_bound":32,"max_rounding_error":0})).unwrap();
    d.apply_commands(
        "plate",
        vec![Command::ApplyToTarget {
            target,
            operation: SelectionOperation::ExtrudeSection {
                params: Box::new(params),
            },
            output_prefix: Some("spacer".into()),
        }],
        &mut Reference,
    )
    .unwrap();
    check(d.content(), 0.5, 2.);
    for (id, p) in &before.vertices {
        assert_eq!(p.map(f32::to_bits), d.mesh().vertices[id].map(f32::to_bits));
    }
    for (id, f) in &before.faces {
        assert_eq!(
            serde_json::to_vec(f).unwrap(),
            serde_json::to_vec(&d.mesh().faces[id]).unwrap()
        );
    }
    for (id, e) in &before.edges {
        assert_eq!(
            serde_json::to_vec(e).unwrap(),
            serde_json::to_vec(&d.mesh().edges[id]).unwrap()
        );
    }
    assert_eq!(before.game_attributes, d.mesh().game_attributes);
}
#[test]
fn extrude_section_rejects_partial_multi_region_overlap_and_bad_controls_atomically() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "plate",
        vec![Command::DefineProgram {
            program: program(fixture()),
        }],
        &mut Reference,
    )
    .unwrap();
    let before = d.content().clone();
    let revision = d.revision();
    for (name, field, value) in [
        ("overlap", "start_offset", json!(0)),
        ("flat", "thickness", json!(0)),
        ("outside", "coordinate_bound", json!(1)),
    ] {
        assert!(
            d.apply_commands(
                name,
                vec![Command::SetParameters {
                    values: BTreeMap::from([(field.into(), value.as_f64().unwrap())])
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), revision);
    }
    let mut partial = fixture();
    partial["steps"][1]["action"]["target"] = json!({"source":{"kind":"output","step":"port","role":"group_partial"},"entity_kind":"face","min_count":15,"max_count":15});
    assert!(
        d.apply_commands(
            "partial",
            vec![Command::ReplaceProgram {
                program: program(partial)
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
    let mut multi = fixture();
    let mut other = multi["steps"][0].clone();
    other["name"] = json!("other_port");
    for p in other["action"]["params"]["positions"]
        .as_array_mut()
        .unwrap()
    {
        p[1] = json!(p[1].as_f64().unwrap() + 8.);
    }
    multi["steps"].as_array_mut().unwrap().insert(1, other);
    let one = |name: &str| json!({"source":{"kind":"output","step":name,"role":"faces"},"entity_kind":"face","min_count":16,"max_count":16});
    multi["steps"][2]["action"]["target"] = json!({"source":{"kind":"union","targets":[one("port"),one("other_port")]},"entity_kind":"face","min_count":32,"max_count":32});
    assert!(
        d.apply_commands(
            "multi",
            vec![Command::ReplaceProgram {
                program: program(multi)
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
}
