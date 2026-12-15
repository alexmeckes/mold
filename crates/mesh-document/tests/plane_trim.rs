use mesh_document::{program::Program, *};
use mesh_model::{OperationPlan, PolyMesh};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "plane-trim-test-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../docs/examples/plane-trim/program.json"
    ))
    .unwrap()
}
fn program(v: Value) -> Program {
    serde_json::from_value(v).unwrap()
}
fn volume(m: &PolyMesh) -> f64 {
    let tri = mesh_model::triangulate(m).unwrap();
    tri.mesh
        .triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| tri.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
fn check(c: &Content, height: f64, source_height: f64, positive: bool) {
    let m = &c.mesh;
    assert_eq!(
        (m.vertices.len(), m.edges.len(), m.faces.len()),
        (51, 146, 95)
    );
    assert_eq!(
        mesh_model::triangulate(m).unwrap().mesh.triangles.len(),
        102
    );
    assert_eq!(
        m.faces
            .values()
            .filter(|f| f.quad_diagonal.is_some())
            .count(),
        7
    );
    let mut incidence = BTreeMap::new();
    for f in m.faces.values() {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let mut pair = [f.vertices[i], f.vertices[j]];
            pair.sort();
            *incidence.entry(pair).or_insert(0) += 1;
        }
    }
    assert!(incidence.values().all(|n| *n == 2));
    assert_eq!(
        m.vertices.len() as i64 - m.edges.len() as i64 + m.faces.len() as i64,
        0
    );
    for (role, n) in [
        ("faces", 95),
        ("positive", if positive { 95 } else { 0 }),
        ("negative", if positive { 0 } else { 95 }),
        ("caps", 34),
        ("walls", 0),
        ("untouched", 0),
        ("vertices.created", 34),
    ] {
        assert_eq!(c.outputs[&format!("trim.{role}")].entities.len(), n);
    }
    let negative = 59. / 8. * height - 17. / 768.;
    let expected = if positive {
        59. / 8. * source_height - negative
    } else {
        negative
    };
    assert!(
        (volume(m) - expected).abs() < 2e-6,
        "{} vs {expected}",
        volume(m)
    );
    let caps = c.outputs["trim.caps"]
        .entities
        .iter()
        .map(|r| {
            let EntityRef::Face(id) = r else {
                panic!("cap face")
            };
            *id
        })
        .collect::<BTreeSet<_>>();
    assert_eq!(m.game_attributes.uv1.len(), 95);
    assert_eq!(m.game_attributes.colors.len(), 95);
    for (id, f) in &m.faces {
        if caps.contains(id) {
            assert_eq!(f.vertices.len(), 3);
            assert_eq!(f.material, 9);
            assert_eq!(f.shading, mesh_model::FaceShading::Flat);
            for uv in [[0., 0.], [1., 0.], [0., 1.]] {
                assert!(f.corner_uvs.contains(&uv));
            }
            assert_eq!(m.game_attributes.uv1[id], f.corner_uvs);
            for v in &f.vertices {
                let p = m.vertices[v].map(f64::from);
                assert!((p[2] - height - 0.125 * p[0] - 0.0625 * p[1]).abs() <= 1.1875e-7 + 1e-14);
            }
        } else {
            assert_eq!(f.material, 3);
            for (v, uv) in f.vertices.iter().zip(&m.game_attributes.uv1[id]) {
                assert_eq!(
                    uv.map(f32::to_bits),
                    [m.vertices[v][0], m.vertices[v][1]].map(f32::to_bits)
                );
            }
        }
    }
    mesh_model::validate(m).unwrap();
}
#[test]
fn plane_trim_attributed_scalar_housing_preview_replay_native_and_both_keep_sides() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let command = Command::DefineProgram {
        program: program(fixture()),
    };
    d.apply_commands("housing", vec![command.clone()], &mut Reference)
        .unwrap();
    check(d.content(), 1., 2., false);
    assert!(
        d.apply_commands("housing", vec![command], &mut Reference)
            .unwrap()
            .replayed
    );
    let before = d.content().clone();
    let changes = vec![Command::SetParameters {
        values: BTreeMap::from([("height".into(), 2.5), ("plane_height".into(), 1.25)]),
    }];
    let pending = d
        .prepare_commands("raise", changes.clone(), &mut Reference)
        .unwrap();
    assert_eq!(d.content(), &before);
    check(pending.preview(), 1.25, 2.5, false);
    d.commit(pending).unwrap();
    check(d.content(), 1.25, 2.5, false);
    assert!(
        d.apply_commands("raise", changes, &mut Reference)
            .unwrap()
            .replayed
    );
    d.undo().unwrap();
    check(d.content(), 1., 2., false);
    d.redo().unwrap();
    check(d.content(), 1.25, 2.5, false);
    let saved = d.to_json().unwrap();
    let restored = Document::from_json(&saved).unwrap();
    assert_eq!(restored.to_json().unwrap(), saved);
    assert_eq!(restored.content(), d.content());
    let mut positive = fixture();
    positive["steps"][4]["action"]["operation"]["params"]["keep"] = json!("positive");
    d.apply_commands(
        "positive",
        vec![Command::ReplaceProgram {
            program: program(positive),
        }],
        &mut Reference,
    )
    .unwrap();
    check(d.content(), 1., 2., true);
}
#[test]
fn plane_trim_selection_retains_uncut_records_and_interpolates_varying_fields() {
    let mut source = fixture();
    source["steps"].as_array_mut().unwrap().truncate(4);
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
    let mut original = d.mesh().clone();
    original.vertices.values_mut().find(|p| p[2] == 0.).unwrap()[2] = -0.;
    for (&id, f) in &mut original.faces {
        f.shading = mesh_model::FaceShading::Smooth;
        original.game_attributes.colors.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    let p = original.vertices[v];
                    [(p[0] + 2.) / 4., (p[1] + 1.) / 2., 0.75, 1.]
                })
                .collect(),
        );
    }
    let reversed = *original
        .edges
        .iter()
        .find(|(_, e)| e.vertices.iter().all(|v| original.vertices[v][2] == 0.))
        .unwrap()
        .0;
    original
        .edges
        .get_mut(&reversed)
        .unwrap()
        .vertices
        .reverse();
    let mut d = Document::new(original.clone()).unwrap();
    let selection = Selection::faces(original.faces.keys().copied());
    d.apply_commands(
        "selected-trim",
        vec![
            Command::SetSelection {
                name: "housing".into(),
                selection,
            },
            Command::ApplyToSelection {
                name: "housing".into(),
                operation: SelectionOperation::PlaneTrim {
                    params: Box::new(mesh_model::plane_trim::Params {
                        plane: mesh_model::plane_trim::Plane {
                            origin: [0., 0., 1.],
                            normal: [-0.125, -0.0625, 1.],
                        },
                        keep: mesh_model::plane_trim::KeepSide::Negative,
                        cap: true,
                        material: 9,
                        max_rounding_error: 1e-7,
                    }),
                },
                output_prefix: Some("trim".into()),
            },
        ],
        &mut Reference,
    )
    .unwrap();
    check(d.content(), 1., 2., false);
    for (id, p) in &original.vertices {
        if p[2] == 0. {
            assert_eq!(d.mesh().vertices[id].map(f32::to_bits), p.map(f32::to_bits));
        }
    }
    for (id, f) in &original.faces {
        if f.vertices.iter().all(|v| original.vertices[v][2] == 0.) {
            assert_eq!(&d.mesh().faces[id], f);
            assert_eq!(
                d.mesh().game_attributes.uv1[id],
                original.game_attributes.uv1[id]
            );
            assert_eq!(
                d.mesh().game_attributes.colors[id],
                original.game_attributes.colors[id]
            );
        }
    }
    for (id, e) in &original.edges {
        if e.vertices.iter().all(|v| original.vertices[v][2] == 0.) {
            assert_eq!(&d.mesh().edges[id], e);
            assert_eq!(d.mesh().edges[id].crease.to_bits(), e.crease.to_bits());
        }
    }
    for (id, f) in &d.mesh().faces {
        for (v, color) in f.vertices.iter().zip(&d.mesh().game_attributes.colors[id]) {
            let p = d.mesh().vertices[v];
            let expected = [(p[0] + 2.) / 4., (p[1] + 1.) / 2., 0.75, 1.];
            assert!(
                color
                    .iter()
                    .zip(expected)
                    .all(|(a, b)| (*a - b).abs() < 2e-7)
            );
        }
    }
}
#[test]
fn plane_trim_unrounded_plane_zero_error_and_bad_domain_targets_reject_atomically() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "housing",
        vec![Command::DefineProgram {
            program: program(fixture()),
        }],
        &mut Reference,
    )
    .unwrap();
    let before = d.content().clone();
    let revision = d.revision();
    let h = f64::from_bits(4_f64.to_bits() - 1);
    assert_eq!(h as f32, 4_f32);
    let error = d
        .apply_commands(
            "near-tangent",
            vec![Command::SetParameters {
                values: BTreeMap::from([
                    ("plane_height".into(), h),
                    ("slope_x".into(), -1.),
                    ("slope_y".into(), 0.),
                ]),
            }],
            &mut Reference,
        )
        .unwrap_err();
    let DocumentError::Program {
        source: Some(cause),
        ..
    } = error
    else {
        panic!("program failure")
    };
    let DocumentError::Operation { operation, .. } = *cause else {
        panic!("geometry failure")
    };
    let mesh_model::Operation::PlaneTrim { params, .. } = *operation else {
        panic!("plane trim")
    };
    assert_eq!(params.plane.origin[2].to_bits(), h.to_bits());
    assert_eq!(params.plane.normal[0], 1.);
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
    assert!(
        d.apply_commands(
            "zero-rounding",
            vec![Command::SetParameters {
                values: BTreeMap::from([("rounding_error".into(), 0.)])
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
    for n in 0..4 {
        let mut bad = fixture();
        let edit = &mut bad["steps"][4]["action"];
        match n {
            0 => edit["target"]["entity_kind"] = json!("edge"),
            1 => edit["target"]["max_count"] = json!(2049),
            2 => edit["operation"]["params"]["plane"]["normal"] = json!([0, 0, 0]),
            _ => {
                edit["target"]["source"]["role"] = json!("group_port_walls");
                edit["target"]["min_count"] = json!(4);
                edit["target"]["max_count"] = json!(4);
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
#[test]
fn plane_trim_named_faces_and_edges_follow_only_physical_descendants() {
    let mut base = fixture();
    base["steps"].as_array_mut().unwrap().truncate(4);
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "source",
        vec![
            Command::DefineProgram {
                program: program(base),
            },
            Command::BakeProgram {},
        ],
        &mut Reference,
    )
    .unwrap();
    let mesh = d.mesh();
    let wall = *mesh
        .faces
        .iter()
        .find(|(_, f)| {
            let points = f
                .vertices
                .iter()
                .map(|v| mesh.vertices[v])
                .collect::<Vec<_>>();
            points.len() == 4
                && points.iter().all(|p| p[0] == -2.)
                && points
                    .iter()
                    .map(|p| p[1].to_bits())
                    .collect::<BTreeSet<_>>()
                    == BTreeSet::from([(-1_f32).to_bits(), (-0.25_f32).to_bits()])
        })
        .unwrap()
        .0;
    let bottom = *mesh
        .faces
        .iter()
        .find(|(_, f)| {
            f.vertices.len() == 4 && f.vertices.iter().all(|v| mesh.vertices[v][2] == 0.)
        })
        .unwrap()
        .0;
    let gone = *mesh
        .faces
        .iter()
        .find(|(_, f)| f.vertices.iter().all(|v| mesh.vertices[v][2] == 2.))
        .unwrap()
        .0;
    let edge = *mesh
        .edges
        .iter()
        .find(|(_, e)| {
            e.vertices
                .iter()
                .all(|v| mesh.vertices[v][..2] == [-2., -1.])
                && e.vertices
                    .iter()
                    .map(|v| mesh.vertices[v][2].to_bits())
                    .collect::<BTreeSet<_>>()
                    == BTreeSet::from([0_f32.to_bits(), 2_f32.to_bits()])
        })
        .unwrap()
        .0;
    let kept = mesh.edges[&edge]
        .vertices
        .into_iter()
        .find(|v| mesh.vertices[v][2] == 0.)
        .unwrap();
    d.apply_commands(
        "annotations",
        vec![
            Command::SetSelection {
                name: "wall".into(),
                selection: Selection::faces(vec![wall]),
            },
            Command::SetSelection {
                name: "bottom".into(),
                selection: Selection::faces(vec![bottom]),
            },
            Command::SetSelection {
                name: "gone".into(),
                selection: Selection::faces(vec![gone]),
            },
            Command::SetSelection {
                name: "edge".into(),
                selection: Selection {
                    entities: vec![EntityRef::Edge(edge)],
                },
            },
            Command::Operation {
                operation: mesh_model::Operation::SetEdgeAttributes {
                    edges: vec![edge],
                    seam: true,
                    crease: 0.375,
                },
                output_prefix: None,
            },
        ],
        &mut Reference,
    )
    .unwrap();
    let p = mesh_model::plane_trim::Params {
        plane: mesh_model::plane_trim::Plane {
            origin: [0., 0., 1.],
            normal: [-0.125, -0.0625, 1.],
        },
        keep: mesh_model::plane_trim::KeepSide::Negative,
        cap: true,
        material: 9,
        max_rounding_error: 1e-7,
    };
    d.apply_commands("trim",vec![Command::ApplyToTarget{target:serde_json::from_value(json!({"source":{"kind":"output","step":"housing","role":"faces"},"entity_kind":"face","min_count":37,"max_count":37})).unwrap(),operation:SelectionOperation::PlaneTrim{params:Box::new(p)},output_prefix:Some("trim".into())}],&mut Reference).unwrap();
    assert_eq!(
        d.content().selections["bottom"].entities,
        vec![EntityRef::Face(bottom)]
    );
    assert!(d.content().selections["gone"].entities.is_empty());
    assert_eq!(d.content().selections["wall"].entities.len(), 3);
    let caps = &d.content().outputs["trim.caps"].entities;
    for r in &d.content().selections["wall"].entities {
        assert!(!caps.contains(r));
        let EntityRef::Face(f) = r else {
            panic!("face")
        };
        assert!(
            d.mesh().faces[f]
                .vertices
                .iter()
                .all(|v| d.mesh().vertices[v][0] == -2.)
        );
    }
    assert_eq!(d.content().outputs["housing.faces"].entities.len(), 61);
    assert!(
        d.content().outputs["housing.faces"]
            .entities
            .iter()
            .all(|r| !caps.contains(r))
    );
    let [EntityRef::Edge(child)] = d.content().selections["edge"].entities.as_slice() else {
        panic!("one retained edge portion")
    };
    let result = &d.mesh().edges[child];
    assert!(result.vertices.contains(&kept));
    assert!(result.seam);
    assert_eq!(result.crease.to_bits(), 0.375_f32.to_bits());
    let tip = result.vertices.into_iter().find(|v| *v != kept).unwrap();
    assert_eq!(d.mesh().vertices[&tip], [-2., -1., 0.6875]);
}
