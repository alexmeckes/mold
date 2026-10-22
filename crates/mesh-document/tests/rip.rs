use mesh_document::*;
use mesh_model::*;
use std::collections::BTreeMap;
fn fixture(points: &[[f32; 3]], rings: &[Vec<Vec<usize>>]) -> PolyMesh {
    let mut m = PolyMesh::default();
    for (i, &p) in points.iter().enumerate() {
        m.vertices.insert(VertexId(i as u64 + 1), p);
    }
    m.next_id = points.len() as u64 + 1;
    for boundaries in rings {
        let id = FaceId(m.next_id);
        m.next_id += 1;
        let mut vertices = vec![];
        let mut starts = vec![];
        for (i, r) in boundaries.iter().enumerate() {
            if i > 0 {
                starts.push(vertices.len() as u32);
            }
            vertices.extend(r.iter().map(|&i| VertexId(i as u64 + 1)));
        }
        let uv = vertices
            .iter()
            .map(|v| {
                let p = m.vertices[v];
                [p[0], p[1]]
            })
            .collect::<Vec<_>>();
        m.game_attributes
            .uv1
            .insert(id, uv.iter().map(|p| [p[0] + 2., p[1] - 2.]).collect());
        m.game_attributes.colors.insert(
            id,
            uv.iter()
                .map(|p| [0.5 + p[0] * 0.05, 0.5 + p[1] * 0.05, 0.5, 1.])
                .collect(),
        );
        m.faces.insert(
            id,
            PolyFace {
                vertices,
                corner_uvs: uv,
                material: 2,
                quad_diagonal: None,
                shading: FaceShading::Smooth,
                hole_starts: starts,
                hole_names: (1..boundaries.len()).map(|i| format!("hole{i}")).collect(),
            },
        );
    }
    let mut pairs = BTreeMap::new();
    for f in m.faces.values() {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let mut p = [f.vertices[i], f.vertices[j]];
            p.sort();
            pairs.insert(p, ());
        }
    }
    for (vertices, ()) in pairs {
        m.edges.insert(
            EdgeId(m.next_id),
            PolyEdge {
                vertices,
                seam: false,
                crease: 0.,
            },
        );
        m.next_id += 1;
    }
    validate(&m).unwrap();
    m
}
fn area(m: &PolyMesh) -> f64 {
    let t = triangulate(m).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|tri| {
            let [a, b, c] = tri.map(|i| t.mesh.positions[i as usize].map(f64::from));
            let u = std::array::from_fn::<_, 3, _>(|k| b[k] - a[k]);
            let v = std::array::from_fn::<_, 3, _>(|k| c[k] - a[k]);
            let n = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            n.iter().map(|v| v * v).sum::<f64>().sqrt() * 0.5
        })
        .sum()
}
fn grid(columns: usize, rows: usize) -> PolyMesh {
    let points = (0..=rows)
        .flat_map(|y| (0..=columns).map(move |x| [x as f32, y as f32, 0.]))
        .collect::<Vec<_>>();
    let faces = (0..rows)
        .flat_map(|y| {
            (0..columns).map(move |x| {
                let a = y * (columns + 1) + x;
                vec![vec![a, a + 1, a + columns + 2, a + columns + 1]]
            })
        })
        .collect::<Vec<_>>();
    fixture(&points, &faces)
}
fn edge(m: &PolyMesh, a: [f32; 3], b: [f32; 3]) -> EdgeId {
    *m.edges
        .iter()
        .find(|(_, e)| {
            let p = e.vertices.map(|v| m.vertices[&v]);
            p == [a, b] || p == [b, a]
        })
        .unwrap()
        .0
}
fn upper(m: &PolyMesh, y: f32) -> Vec<FaceId> {
    m.faces
        .iter()
        .filter(|(_, f)| f.vertices.iter().all(|v| m.vertices[v][1] >= y))
        .map(|(&id, _)| id)
        .collect()
}
fn assert_charts(source: &PolyMesh, out: &PolyMesh) {
    for (&id, f) in &source.faces {
        let g = &out.faces[&id];
        assert_eq!(f.corner_uvs, g.corner_uvs);
        assert_eq!(f.material, g.material);
        assert_eq!(f.shading, g.shading);
        assert_eq!(f.hole_starts, g.hole_starts);
        assert_eq!(f.hole_names, g.hole_names);
        assert_eq!(f.quad_diagonal, g.quad_diagonal);
        assert_eq!(
            source.game_attributes.uv1[&id],
            out.game_attributes.uv1[&id]
        );
        assert_eq!(
            source.game_attributes.colors[&id],
            out.game_attributes.colors[&id]
        );
    }
}
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
#[test]
fn secondary_named_face_selections_preview_replay_native_history_and_failure_are_atomic() {
    for vertex in [false, true] {
        let source = grid(3, 3);
        let (primary, side, operation) = if vertex {
            let center = *source
                .vertices
                .iter()
                .find(|(_, p)| **p == [1., 1., 0.])
                .unwrap()
                .0;
            (
                Selection {
                    entities: vec![EntityRef::Vertex(center)],
                },
                vec![*source.faces.keys().nth(4).unwrap()],
                SelectionOperation::RipVertices {
                    side_faces: "$side".into(),
                    offset: [0.2, 0.2, 0.],
                },
            )
        } else {
            let edges = (0..3)
                .map(|x| edge(&source, [x as f32, 1., 0.], [(x + 1) as f32, 1., 0.]))
                .map(EntityRef::Edge)
                .collect();
            (
                Selection { entities: edges },
                upper(&source, 1.),
                SelectionOperation::RipEdges {
                    side_faces: "$side".into(),
                    offset: [0., 0.2, 0.],
                },
            )
        };
        let mut d = Document::new(source.clone()).unwrap();
        d.apply_commands(
            "select",
            vec![
                Command::SetSelection {
                    name: "primary".into(),
                    selection: primary,
                },
                Command::SetSelection {
                    name: "side".into(),
                    selection: Selection::faces(side),
                },
            ],
            &mut Reference,
        )
        .unwrap();
        let before = d.content().clone();
        let revision = d.revision();
        let commands = vec![Command::ApplyToSelection {
            name: "$primary".into(),
            operation: operation.clone(),
            output_prefix: Some("ripped".into()),
        }];
        let preview = d
            .prepare_commands("rip", commands.clone(), &mut Reference)
            .unwrap();
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), revision);
        let candidate = preview.preview().clone();
        assert_eq!(candidate.mesh.faces.len(), source.faces.len());
        assert!(!candidate.outputs["ripped.edges.ripped"].entities.is_empty());
        assert_eq!(
            candidate.outputs["ripped.vertices.duplicated"]
                .entities
                .len(),
            if vertex { 1 } else { 4 }
        );
        assert_charts(&source, &candidate.mesh);
        assert!(area(&candidate.mesh) < area(&source));
        d.commit(preview).unwrap();
        assert_eq!(d.content(), &candidate);
        assert!(
            d.apply_commands("rip", commands, &mut Reference)
                .unwrap()
                .replayed
        );
        assert_eq!(
            Document::from_json(&d.to_json().unwrap())
                .unwrap()
                .content(),
            &candidate
        );
        d.undo().unwrap();
        assert_eq!(d.content(), &before);
        d.redo().unwrap();
        assert_eq!(d.content(), &candidate);
        let before = d.content().clone();
        let revision = d.revision();
        let face = *d.mesh().faces.keys().next().unwrap();
        let invalid = Operation::RipVertices {
            vertices: vec![*d.mesh().vertices.keys().next().unwrap()],
            side_faces: vec![face],
            offset: [0.; 3],
        };
        assert!(
            d.apply(
                "late-failure",
                vec![
                    Operation::SetMaterial {
                        faces: vec![face],
                        material: 42
                    },
                    invalid
                ],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), revision);
        d.undo().unwrap();
        let before = d.content().clone();
        let revision = d.revision();
        assert!(
            d.apply_commands(
                "bad-secondary-kind",
                vec![
                    Command::SetSelection {
                        name: "side".into(),
                        selection: Selection {
                            entities: vec![EntityRef::Vertex(
                                *source.vertices.keys().next().unwrap()
                            )]
                        }
                    },
                    Command::ApplyToSelection {
                        name: "$primary".into(),
                        operation,
                        output_prefix: None
                    }
                ],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), revision);
    }
}
#[test]
fn semantic_secondary_targets_scalar_offsets_and_regeneration_enforce_counts_and_dependencies() {
    let line = include_str!("../../../docs/examples/rip.jsonl")
        .lines()
        .nth(2)
        .unwrap();
    let request: serde_json::Value = serde_json::from_str(line).unwrap();
    let definition = request["commands"][0]["program"].clone();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "define",
        vec![Command::DefineProgram {
            program: serde_json::from_value(definition.clone()).unwrap(),
        }],
        &mut Reference,
    )
    .unwrap();
    assert_eq!(d.mesh().faces.len(), 16);
    assert_eq!(
        d.content().outputs["corner.vertices.duplicated"]
            .entities
            .len(),
        1
    );
    assert_eq!(d.content().outputs["slit.edges.ripped"].entities.len(), 4);
    let ids = d.content().outputs["slit.vertices.duplicated"].clone();
    d.apply_commands(
        "widen",
        vec![Command::SetParameters {
            values: BTreeMap::from([("gap".into(), 0.25)]),
        }],
        &mut Reference,
    )
    .unwrap();
    assert_ne!(d.content().outputs["slit.vertices.duplicated"], ids);
    assert!((area(d.mesh()) - 14.75).abs() < 1e-6);
    assert_eq!(
        Document::from_json(&d.to_json().unwrap())
            .unwrap()
            .content(),
        d.content()
    );
    for mode in 0..3 {
        let mut bad = definition.clone();
        match mode {
            0 => {
                bad["steps"][2]["action"]["operation"]["side_faces"]["min_count"] =
                    serde_json::json!(11);
                bad["steps"][2]["action"]["operation"]["side_faces"]["max_count"] =
                    serde_json::json!(11);
            }
            1 => {
                bad["steps"][1]["action"]["operation"]["side_faces"]["source"] =
                    serde_json::json!({"kind":"output","step":"slit","role":"faces"})
            }
            _ => {
                bad["steps"][2]["action"]["operation"]["side_faces"]["entity_kind"] =
                    serde_json::json!("edge")
            }
        };
        let before = d.content().clone();
        let revision = d.revision();
        assert!(
            d.apply_commands(
                format!("bad-program-{mode}"),
                vec![Command::ReplaceProgram {
                    program: serde_json::from_value(bad).unwrap()
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), revision);
    }
}
