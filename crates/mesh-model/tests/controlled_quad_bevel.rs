use mesh_model::{controlled_quad_bevel::*, *};
use std::collections::BTreeSet;

fn strip(curved: bool) -> (PolyMesh, Vec<EdgeId>) {
    let mut text = String::new();
    for y in 0..5 {
        for x in [-2., 0., 2.] {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..4 {
        for x in 0..2 {
            let a = y * 3 + x + 1;
            text.push_str(&format!("f {} {} {} {}\n", a, a + 1, a + 4, a + 3));
        }
    }
    let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for p in mesh.vertices.values_mut() {
        // A 90-degree wedge; the additional xy term explicitly warps each quad.
        p[2] = -p[0].abs()
            + if curved {
                0.04 * p[1] * p[1] + 0.03 * p[0] * p[1]
            } else {
                0.
            };
    }
    for face in mesh.faces.values_mut() {
        face.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        face.material = 3;
        face.shading = FaceShading::Smooth;
        face.corner_uvs = face
            .vertices
            .iter()
            .map(|v| {
                let p = mesh.vertices[v];
                [p[0], p[1]]
            })
            .collect();
    }
    for (&id, face) in &mesh.faces {
        mesh.game_attributes.uv1.insert(
            id,
            face.corner_uvs
                .iter()
                .map(|uv| uv.map(|x| x * 0.25))
                .collect(),
        );
        mesh.game_attributes.colors.insert(
            id,
            face.vertices
                .iter()
                .map(|v| {
                    let p = mesh.vertices[v];
                    [(p[0] + 2.) * 0.25, p[1] * 0.25, 0.5, 1.]
                })
                .collect(),
        );
    }
    let edges = mesh
        .edges
        .iter()
        .filter_map(|(&id, e)| {
            e.vertices
                .iter()
                .all(|v| mesh.vertices[v][0] == 0.)
                .then_some(id)
        })
        .collect();
    validate(&mesh).unwrap();
    (mesh, edges)
}
fn parameters(ends: EndControl) -> Params {
    Params {
        profile: vec![[1., 0.], [0.25, 0.25], [0., 1.]],
        width: WidthControl::Constant { width: 0.25 },
        ends,
    }
}
fn row(source: &PolyMesh, edges: &[EdgeId]) -> Vec<VertexId> {
    let mut vertices = edges
        .iter()
        .flat_map(|e| source.edges[e].vertices)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    vertices.sort_by(|a, b| source.vertices[a][1].total_cmp(&source.vertices[b][1]));
    vertices
}
fn distance(a: [f32; 3], b: [f32; 3]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(a, b)| (f64::from(*a) - f64::from(b)).powi(2))
        .sum::<f64>()
        .sqrt()
}
#[test]
fn authored_tapers_and_arclength_width_stations_have_independent_positions() {
    let (source, edges) = strip(true);
    let vertices = row(&source, &edges);
    let distances = vertices
        .windows(2)
        .map(|w| distance(source.vertices[&w[0]], source.vertices[&w[1]]))
        .scan(0., |sum, d| {
            *sum += d;
            Some(*sum)
        })
        .collect::<Vec<_>>();
    let total = distances[3];
    let p = Params {
        width: WidthControl::Stations {
            stations: vec![
                WidthStation {
                    anchor: StationAnchor::Vertex {
                        vertex: vertices[0],
                    },
                    width: 0.12,
                },
                WidthStation {
                    anchor: StationAnchor::Vertex {
                        vertex: vertices[4],
                    },
                    width: 0.36,
                },
            ],
            interpolation: Interpolation::Linear,
        },
        ..parameters(EndControl::Taper {
            start_length: 2.5,
            end_length: 1.,
        })
    };
    let plan = build(&source, &edges, &p).unwrap();
    let mesh = evaluate_reference(&plan).unwrap();
    for i in 1..4 {
        let d = distances[i - 1];
        let expected_width = (0.12 + 0.24 * d / total) * (d / 2.5).min((total - d) / 1.).min(1.);
        let v = plan.vertex_roles["rail_left"][i];
        assert!(
            (distance(mesh.vertices[&v], source.vertices[&vertices[i]]) - expected_width).abs()
                < 1e-7
        );
    }
    assert_eq!(plan.vertex_roles["width_stations"].len(), 2);
    assert_eq!(mesh.vertices[&vertices[0]], source.vertices[&vertices[0]]);
    assert_eq!(mesh.vertices[&vertices[4]], source.vertices[&vertices[4]]);
    // At physical station 1, a 2.5-unit taper is measurably narrower than
    // the legacy full-width first section.
    assert!(
        distance(
            mesh.vertices[&plan.vertex_roles["rail_left"][1]],
            source.vertices[&vertices[1]]
        ) < 0.1
    );
}
#[test]
fn smooth_interpolation_pins_are_exact_and_differ_from_linear() {
    let (source, edges) = strip(false);
    let vertices = row(&source, &edges);
    let stations = vec![
        WidthStation {
            anchor: StationAnchor::Distance { distance: 0. },
            width: 0.1,
        },
        WidthStation {
            anchor: StationAnchor::Vertex {
                vertex: vertices[4],
            },
            width: 0.5,
        },
    ];
    let mut p = parameters(EndControl::Taper {
        start_length: 0.5,
        end_length: 0.5,
    });
    p.width = WidthControl::Stations {
        stations: stations.clone(),
        interpolation: Interpolation::SmoothStep,
    };
    let plan = build(&source, &edges, &p).unwrap();
    let mesh = evaluate_reference(&plan).unwrap();
    for (i, width) in [(1, 0.1625), (2, 0.3), (3, 0.4375)] {
        assert!(
            (distance(
                mesh.vertices[&plan.vertex_roles["rail_left"][i]],
                source.vertices[&vertices[i]]
            ) - width)
                .abs()
                < 1e-7
        );
    }
    p.width = WidthControl::Stations {
        stations,
        interpolation: Interpolation::Linear,
    };
    let linear = build(&source, &edges, &p).unwrap();
    assert_ne!(linear.positions, plan.positions);
}
#[test]
fn full_width_boundary_caps_are_real_quads_and_keep_fields() {
    let (source, edges) = strip(false);
    let p = parameters(EndControl::Capped);
    let plan = build(&source, &edges, &p).unwrap();
    let mesh = evaluate_reference(&plan).unwrap();
    validate(&mesh).unwrap();
    assert_eq!(plan.output_roles["end_caps"].len(), 2);
    assert!(plan.output_roles["tips"].is_empty());
    assert!(mesh.faces.values().all(|f| f.vertices.len() == 4));
    let vertices = row(&source, &edges);
    for i in [0, 4] {
        assert!(
            (distance(
                mesh.vertices[&plan.vertex_roles["rail_left"][i]],
                source.vertices[&vertices[i]]
            ) - 0.25)
                .abs()
                < 1e-7
        );
    }
    for id in &plan.output_roles["end_caps"] {
        assert_eq!(mesh.faces[id].material, 3);
        assert_eq!(mesh.faces[id].shading, FaceShading::Smooth);
        assert!(mesh.game_attributes.uv1.contains_key(id));
        assert!(mesh.game_attributes.colors.contains_key(id));
        assert_eq!(plan.provenance[id].len(), 2);
    }
    // The transverse wedge rays are perpendicular. Each concave cap has
    // area width²/4 for the authored [1,0],[1/4,1/4],[0,1] section.
    let area = plan.output_roles["end_caps"]
        .iter()
        .map(|id| {
            let face = &mesh.faces[id];
            face_triangles(&mesh, face)
                .unwrap()
                .into_iter()
                .map(|t| {
                    let [a, b, c] = t.map(|i| mesh.vertices[&face.vertices[i]].map(f64::from));
                    let u: [f64; 3] = std::array::from_fn(|k| b[k] - a[k]);
                    let v: [f64; 3] = std::array::from_fn(|k| c[k] - a[k]);
                    let n = [
                        u[1] * v[2] - u[2] * v[1],
                        u[2] * v[0] - u[0] * v[2],
                        u[0] * v[1] - u[1] * v[0],
                    ];
                    n.iter().map(|x| x * x).sum::<f64>().sqrt() * 0.5
                })
                .sum::<f64>()
        })
        .sum::<f64>();
    assert!((area - 2. * 0.25f64.powi(2) / 4.).abs() < 1e-8);
    let euler =
        mesh.vertices.len() as isize - mesh.edges.len() as isize + mesh.faces.len() as isize;
    assert_eq!(euler, 1);
}
#[test]
fn bounded_quad_transitions_preserve_outside_faces_and_endpoint_ids() {
    let (source, all) = strip(true);
    let edges = all
        .into_iter()
        .filter(|e| {
            source.edges[e]
                .vertices
                .iter()
                .all(|v| source.vertices[v][1] >= 1.)
        })
        .collect::<Vec<_>>();
    let plan = build(
        &source,
        &edges,
        &parameters(EndControl::QuadTransition {
            start_length: 1.8,
            end_length: 0.6,
        }),
    )
    .unwrap();
    let mesh = evaluate_reference(&plan).unwrap();
    validate(&mesh).unwrap();
    assert_eq!(plan.output_roles["transitions"].len(), 2);
    assert_eq!(plan.output_roles["tips"].len(), 2);
    assert!(mesh.faces.values().all(|f| f.vertices.len() == 4));
    for (&id, face) in &source.faces {
        if mesh.faces.contains_key(&id) {
            assert_eq!(&mesh.faces[&id], face);
            assert_eq!(
                mesh.game_attributes.uv1[&id],
                source.game_attributes.uv1[&id]
            );
            assert_eq!(
                mesh.game_attributes.colors[&id],
                source.game_attributes.colors[&id]
            );
        }
    }
    for v in &plan.vertex_roles["tips"] {
        assert_eq!(mesh.vertices[v], source.vertices[v]);
    }
    for (&id, edge) in &source.edges {
        if let Some(retained) = mesh.edges.get(&id) {
            assert_eq!(retained, edge);
        }
    }
}
#[test]
fn rejects_invalid_controls_unsupported_stations_end_attachments_and_precision() {
    let (source, edges) = strip(false);
    let saved = source.clone();
    for ends in [
        EndControl::Taper {
            start_length: 0.,
            end_length: 1.,
        },
        EndControl::QuadTransition {
            start_length: 3.,
            end_length: 2.,
        },
        EndControl::Taper {
            start_length: f64::NAN,
            end_length: 1.,
        },
    ] {
        assert!(build(&source, &edges, &parameters(ends)).is_err());
    }
    for distance in [0.5, 5., f64::INFINITY] {
        let mut p = parameters(EndControl::Capped);
        p.width = WidthControl::Stations {
            stations: vec![
                WidthStation {
                    anchor: StationAnchor::Distance { distance: 0. },
                    width: 0.1,
                },
                WidthStation {
                    anchor: StationAnchor::Distance { distance },
                    width: 0.2,
                },
            ],
            interpolation: Interpolation::Linear,
        };
        assert!(build(&source, &edges, &p).is_err());
    }
    let sub = edges
        .iter()
        .copied()
        .filter(|e| {
            source.edges[e]
                .vertices
                .iter()
                .all(|v| source.vertices[v][1] >= 1.)
        })
        .collect::<Vec<_>>();
    assert!(build(&source, &sub, &parameters(EndControl::Capped)).is_err());
    let mut tiny = parameters(EndControl::QuadTransition {
        start_length: 1.,
        end_length: 1.,
    });
    tiny.width = WidthControl::Constant { width: 1e-14 };
    assert!(build(&source, &edges, &tiny).is_err());
    let mut translated = source.clone();
    for p in translated.vertices.values_mut() {
        p[0] += 1e7;
    }
    assert!(build(&translated, &edges, &parameters(EndControl::Capped)).is_err());
    assert_eq!(source, saved);
}
#[test]
fn quad_templates_continue_through_subdivision() {
    let (source, edges) = strip(false);
    for ends in [
        EndControl::Capped,
        EndControl::QuadTransition {
            start_length: 1.8,
            end_length: 0.8,
        },
    ] {
        let beveled =
            evaluate_reference(&build(&source, &edges, &parameters(ends)).unwrap()).unwrap();
        let divided = evaluate_reference(
            &plan(
                &beveled,
                &Operation::Subdivide {
                    faces: beveled.faces.keys().copied().collect(),
                },
            )
            .unwrap(),
        )
        .unwrap();
        validate(&divided).unwrap();
        assert!(divided.faces.values().all(|f| f.vertices.len() == 4));
    }
}

fn closed_strip() -> (PolyMesh, Vec<EdgeId>) {
    let mut text = String::new();
    for (radius, z) in [(2., -1.), (2.5, 0.), (2., 1.)] {
        for i in 0..8 {
            let t = i as f64 * std::f64::consts::TAU / 8.;
            text.push_str(&format!(
                "v {} {} {z}\n",
                radius * t.cos(),
                radius * t.sin()
            ));
        }
    }
    for ring in 0..2 {
        for i in 0..8 {
            let a = ring * 8 + i + 1;
            let b = ring * 8 + (i + 1) % 8 + 1;
            text.push_str(&format!("f {a} {b} {} {}\n", b + 8, a + 8));
        }
    }
    let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for f in mesh.faces.values_mut() {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    let edges = mesh
        .edges
        .iter()
        .filter_map(|(&id, e)| {
            e.vertices
                .iter()
                .all(|v| mesh.vertices[v][2] == 0.)
                .then_some(id)
        })
        .collect();
    (mesh, edges)
}

#[test]
fn periodic_smooth_widths_and_authored_pins_are_deterministic() {
    let (source, edges) = closed_strip();
    let mut row = edges
        .iter()
        .flat_map(|e| source.edges[e].vertices)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    // Fixture IDs follow ring order, matching deterministic loop traversal.
    row.sort();
    let params = Params {
        width: WidthControl::Stations {
            stations: vec![
                WidthStation {
                    anchor: StationAnchor::Vertex { vertex: row[0] },
                    width: 0.1,
                },
                WidthStation {
                    anchor: StationAnchor::Vertex { vertex: row[4] },
                    width: 0.3,
                },
            ],
            interpolation: Interpolation::SmoothStep,
        },
        ..parameters(EndControl::Taper {
            start_length: 0.,
            end_length: 0.,
        })
    };
    let first = build(&source, &edges, &params).unwrap();
    let mesh = evaluate_reference(&first).unwrap();
    let mut reverse = edges.clone();
    reverse.reverse();
    assert_eq!(first, build(&source, &reverse, &params).unwrap());
    assert_eq!(first.vertex_roles["width_stations"].len(), 6);
    for (i, width) in [(0, 0.1), (2, 0.2), (4, 0.3), (6, 0.2)] {
        assert!(
            (distance(
                mesh.vertices[&first.vertex_roles["rail_left"][i]],
                source.vertices[&row[i]]
            ) - width)
                .abs()
                < 2e-7
        );
    }
    assert!(first.vertex_roles["start"].is_empty());
    assert!(first.vertex_roles["end"].is_empty());
    let exact = Params {
        width: WidthControl::Constant {
            width: 0.25000000000000006,
        },
        ..parameters(EndControl::Capped)
    };
    let encoded = serde_json::to_string(&exact).unwrap();
    assert_eq!(serde_json::from_str::<Params>(&encoded).unwrap(), exact);
}
