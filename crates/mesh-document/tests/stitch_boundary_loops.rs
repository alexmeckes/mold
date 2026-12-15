use mesh_document::{program::Program, *};
use mesh_model::{OperationPlan, PolyMesh};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "stitch-boundary-loops-test-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../docs/examples/stitch-boundary-loops/program.json"
    ))
    .unwrap()
}
fn program(v: Value) -> Program {
    serde_json::from_value(v).unwrap()
}
fn check(c: &Content, collar: f64, swell: f64) {
    let m = &c.mesh;
    assert_eq!(
        (m.vertices.len(), m.edges.len(), m.faces.len()),
        (30, 55, 27)
    );
    let mut incidence = BTreeMap::new();
    for face in m.faces.values() {
        for (i, j) in face.boundary_corner_pairs().unwrap() {
            let mut pair = [face.vertices[i], face.vertices[j]];
            pair.sort();
            *incidence.entry(pair).or_insert(0) += 1;
        }
    }
    assert!(incidence.values().all(|n| *n == 2));
    assert_eq!(
        m.vertices.len() as i64 - m.edges.len() as i64 + m.faces.len() as i64,
        2
    );
    for (role, n) in [
        ("primary", 5),
        ("moving", 5),
        ("faces", 10),
        ("vertices.seam", 5),
        ("edges.seam", 5),
    ] {
        assert_eq!(c.outputs[&format!("joined.{role}")].entities.len(), n);
    }
    let profile = [
        [-1., -0.5],
        [0.75, -0.5],
        [1., 0.125],
        [0.25, 0.75],
        [-0.75, 0.5],
    ];
    for (r, i) in c.outputs["joined.vertices.seam"]
        .entities
        .iter()
        .zip([0, 4, 3, 2, 1])
    {
        let EntityRef::Vertex(v) = r else {
            panic!("seam vertex")
        };
        assert_eq!(m.vertices[v], [profile[i][0], profile[i][1], 1.]);
    }
    assert_eq!(
        c.outputs["joined.vertices.seam"].entities[0],
        c.outputs["duct.vertices.group_start"].entities[0]
    );
    let triangles = mesh_model::triangulate(m).unwrap();
    assert_eq!(triangles.mesh.triangles.len(), 56);
    let mut volume = 0.;
    for t in &triangles.mesh.triangles {
        let [a, b, c] = t.map(|i| triangles.mesh.positions[i as usize].map(f64::from));
        volume += (a[0] * (b[1] * c[2] - b[2] * c[1])
            + a[1] * (b[2] * c[0] - b[0] * c[2])
            + a[2] * (b[0] * c[1] - b[1] * c[0]))
            / 6.;
    }
    let expected =
        1.875 * (1.125 + collar + (0.75 - collar) * (1. + swell + swell * swell) / 3. + 0.375);
    assert!((volume - expected).abs() < 1e-12, "{volume} != {expected}");
    mesh_model::validate(m).unwrap();
}
#[test]
fn stitch_boundary_loops_scalar_collar_preview_replay_native_and_parameter_edit() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let command = Command::DefineProgram {
        program: program(fixture()),
    };
    d.apply_commands("collar", vec![command.clone()], &mut Reference)
        .unwrap();
    check(d.content(), 0.0625, 1.125);
    assert!(
        d.apply_commands("collar", vec![command], &mut Reference)
            .unwrap()
            .replayed
    );
    let before = d.content().clone();
    let changes = vec![Command::SetParameters {
        values: BTreeMap::from([
            ("collar_length".into(), 0.03125),
            ("bellows_scale".into(), 1.1875),
        ]),
    }];
    let pending = d
        .prepare_commands("shape", changes.clone(), &mut Reference)
        .unwrap();
    assert_eq!(d.content(), &before);
    check(pending.preview(), 0.03125, 1.1875);
    d.commit(pending).unwrap();
    check(d.content(), 0.03125, 1.1875);
    assert!(
        d.apply_commands("shape", changes, &mut Reference)
            .unwrap()
            .replayed
    );
    d.undo().unwrap();
    check(d.content(), 0.0625, 1.125);
    d.redo().unwrap();
    check(d.content(), 0.03125, 1.1875);
    let text = d.to_json().unwrap();
    let restored = Document::from_json(&text).unwrap();
    assert_eq!(restored.to_json().unwrap(), text);
    assert_eq!(restored.content(), d.content());
}
fn target(v: &Value) -> program::Target {
    serde_json::from_value(v.clone()).unwrap()
}
#[test]
fn stitch_boundary_loops_published_selection_preserves_frozen_side_ids_and_all_fields() {
    let value = fixture();
    let mut source = value.clone();
    source["steps"].as_array_mut().unwrap().truncate(2);
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "source",
        vec![
            Command::DefineProgram {
                program: program(source),
            },
            Command::BakeProgram {},
        ],
        &mut Reference,
    )
    .unwrap();
    let edit = &value["steps"][2]["action"];
    let primary = targets::resolve(d.content(), &target(&edit["target"])).unwrap();
    let moving = targets::resolve(d.content(), &target(&edit["operation"]["moving"])).unwrap();
    let primary_start = targets::resolve(
        d.content(),
        &target(&edit["operation"]["params"]["primary_start"]),
    )
    .unwrap();
    let moving_start = targets::resolve(
        d.content(),
        &target(&edit["operation"]["params"]["moving_start"]),
    )
    .unwrap();
    let primary_vertices=targets::resolve(d.content(),&serde_json::from_value(json!({"source":{"kind":"output","step":"duct","role":"vertices.group_seam"},"entity_kind":"vertex","min_count":5,"max_count":5})).unwrap()).unwrap();
    let moving_vertices=targets::resolve(d.content(),&serde_json::from_value(json!({"source":{"kind":"output","step":"bellows","role":"vertices.group_seam"},"entity_kind":"vertex","min_count":5,"max_count":5})).unwrap()).unwrap();
    let mut source = d.mesh().clone();
    for (&id, f) in &mut source.faces {
        f.shading = mesh_model::FaceShading::Smooth;
        for (i, uv) in f.corner_uvs.iter_mut().enumerate() {
            *uv = [i as f32 / 8., 0.25];
        }
        source.game_attributes.uv1.insert(
            id,
            (0..f.vertices.len())
                .map(|i| [i as f32 / 8., 0.375])
                .collect(),
        );
        source.game_attributes.colors.insert(
            id,
            (0..f.vertices.len())
                .map(|i| [i as f32 / 8., 0.25, 0.5, 1.])
                .collect(),
        );
    }
    for e in source.edges.values_mut() {
        e.seam = true;
        e.crease = 0.375;
    }
    source.vertices.values_mut().find(|p| p[2] == 0.).unwrap()[2] = -0.;
    let original = source.clone();
    let mut mapping = BTreeMap::new();
    let removed_vertices = moving_vertices
        .entities
        .iter()
        .map(|r| {
            let EntityRef::Vertex(v) = r else {
                panic!("moving vertex")
            };
            *v
        })
        .collect::<BTreeSet<_>>();
    for v in &removed_vertices {
        let p = source.vertices[v];
        let keep = primary_vertices
            .entities
            .iter()
            .find_map(|r| {
                let EntityRef::Vertex(q) = r else { return None };
                (source.vertices[q][..2] == p[..2]).then_some(*q)
            })
            .unwrap();
        mapping.insert(*v, keep);
    }
    let removed_edges = moving
        .entities
        .iter()
        .map(|r| {
            let EntityRef::Edge(e) = r else {
                panic!("moving edge")
            };
            *e
        })
        .collect::<BTreeSet<_>>();
    let mut d = Document::new(source).unwrap();
    d.apply_commands(
        "stitch",
        vec![
            Command::SetSelection {
                name: "primary".into(),
                selection: primary,
            },
            Command::SetSelection {
                name: "moving".into(),
                selection: moving,
            },
            Command::SetSelection {
                name: "primary_start".into(),
                selection: primary_start,
            },
            Command::SetSelection {
                name: "moving_start".into(),
                selection: moving_start,
            },
            Command::ApplyToSelection {
                name: "primary".into(),
                operation: SelectionOperation::StitchBoundaryLoops {
                    moving: "moving".into(),
                    params: Box::new(program_stitch_boundary_loops::SelectionParams {
                        primary_start: "primary_start".into(),
                        moving_start: "moving_start".into(),
                        max_displacement: 0.125,
                    }),
                },
                output_prefix: Some("joined".into()),
            },
        ],
        &mut Reference,
    )
    .unwrap();
    assert_eq!(
        (
            d.mesh().vertices.len(),
            d.mesh().edges.len(),
            d.mesh().faces.len()
        ),
        (30, 55, 27)
    );
    assert_eq!(d.mesh().next_id, original.next_id);
    for (id, p) in &original.vertices {
        if removed_vertices.contains(id) {
            assert!(!d.mesh().vertices.contains_key(id));
        } else {
            assert_eq!(d.mesh().vertices[id].map(f32::to_bits), p.map(f32::to_bits));
        }
    }
    for (id, face) in &original.faces {
        let mut expected = face.clone();
        for v in &mut expected.vertices {
            let old = *v;
            *v = mapping.get(&old).copied().unwrap_or(old);
        }
        assert_eq!(d.mesh().faces[id], expected);
    }
    for (id, edge) in &original.edges {
        if removed_edges.contains(id) {
            assert!(!d.mesh().edges.contains_key(id));
        } else {
            let mut expected = edge.clone();
            expected.vertices = expected.vertices.map(|v| *mapping.get(&v).unwrap_or(&v));
            assert_eq!(d.mesh().edges[id], expected);
            assert_eq!(d.mesh().edges[id].crease.to_bits(), edge.crease.to_bits());
        }
    }
    assert_eq!(d.mesh().game_attributes, original.game_attributes);
}
#[test]
fn stitch_boundary_loops_authored_f64_bound_wrong_targets_and_anchor_membership_reject_atomically()
{
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "collar",
        vec![Command::DefineProgram {
            program: program(fixture()),
        }],
        &mut Reference,
    )
    .unwrap();
    let before = d.content().clone();
    let revision = d.revision();
    let below = f64::from_bits(0.125_f64.to_bits() - 1);
    assert_eq!(below as f32, 0.125_f32);
    let error = d
        .apply_commands(
            "unrounded-bound",
            vec![Command::SetParameters {
                values: BTreeMap::from([("max_displacement".into(), below)]),
            }],
            &mut Reference,
        )
        .unwrap_err();
    let DocumentError::Program {
        source: Some(cause),
        ..
    } = error
    else {
        panic!("program geometry failure")
    };
    let DocumentError::Operation { operation, .. } = *cause else {
        panic!("operation failure")
    };
    let mesh_model::Operation::StitchBoundaryLoops { params, .. } = *operation else {
        panic!("stitch operation")
    };
    assert_eq!(params.max_displacement.to_bits(), below.to_bits());
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
    for n in 0..6 {
        let mut bad = fixture();
        let e = &mut bad["steps"][2]["action"];
        match n {
            0 => e["target"]["entity_kind"] = json!("face"),
            1 => e["operation"]["moving"]["entity_kind"] = json!("vertex"),
            2 => {
                e["operation"]["params"]["primary_start"]["min_count"] = json!(2);
                e["operation"]["params"]["primary_start"]["max_count"] = json!(2);
            }
            3 => {
                e["operation"]["params"]["primary_start"] =
                    e["operation"]["params"]["moving_start"].clone()
            }
            4 => e["operation"]["moving"] = e["target"].clone(),
            _ => {
                e["operation"]["moving"]["min_count"] = json!(4);
                e["operation"]["moving"]["max_count"] = json!(4);
            }
        }
        assert!(
            d.apply_commands(
                format!("bad{n}"),
                vec![Command::ReplaceProgram {
                    program: program(bad)
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), revision);
    }
}
