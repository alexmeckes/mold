use mesh_model::*;

fn primitive(p: Primitive) -> PolyMesh {
    evaluate_reference(&plan(&PolyMesh::default(), &Operation::Primitive(p)).unwrap()).unwrap()
}
fn area_volume(m: &PolyMesh) -> (f64, f64) {
    let t = triangulate(m).unwrap();
    let mut area = 0.;
    let mut volume = 0.;
    for tri in t.mesh.triangles {
        let [a, b, c] = tri.map(|i| t.mesh.positions[i as usize].map(f64::from));
        let cross = |a: [f64; 3], b: [f64; 3]| {
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]
        };
        let n = cross(
            std::array::from_fn(|k| b[k] - a[k]),
            std::array::from_fn(|k| c[k] - a[k]),
        );
        area += n.iter().map(|v| v * v).sum::<f64>().sqrt() / 2.;
        volume += a.iter().zip(cross(b, c)).map(|(a, b)| a * b).sum::<f64>() / 6.;
    }
    (area, volume)
}
#[test]
fn split_is_conforming_preserves_ids_volume_and_independent_corner_charts() {
    let mut m = primitive(Primitive::Box { size: [2.; 3] });
    let edge = *m.edges.keys().next().unwrap();
    let [a, b] = m.edges[&edge].vertices;
    m.edges.get_mut(&edge).unwrap().seam = true;
    m.edges.get_mut(&edge).unwrap().crease = 0.75;
    for (&id, f) in &mut m.faces {
        for (i, uv) in f.corner_uvs.iter_mut().enumerate() {
            *uv = [id.0 as f32 + i as f32, 2. * i as f32];
        }
        m.game_attributes.uv1.insert(
            id,
            f.corner_uvs
                .iter()
                .map(|uv| [uv[0] + 100., uv[1] + 200.])
                .collect(),
        );
        m.game_attributes.colors.insert(
            id,
            (0..f.vertices.len())
                .map(|i| [i as f32 / 4., 0.2, 0.4, 1.])
                .collect(),
        );
    }
    let before = m.clone();
    let p = plan(
        &m,
        &Operation::SplitEdges {
            edges: vec![edge],
            fractions: vec![0.25, 0.5],
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(m, before);
    assert_eq!(out.vertices.len(), 10);
    assert_eq!(out.faces.len(), 6);
    assert_eq!(area_volume(&out), (24., 8.));
    assert_eq!(p.output_roles["faces"].len(), 2);
    assert_eq!(p.edge_roles["descendants"].len(), 3);
    for id in &p.edge_roles["descendants"] {
        assert!(out.edges[id].seam);
        assert_eq!(out.edges[id].crease, 0.75);
    }
    for (&id, e) in &m.edges {
        if id != edge {
            assert_eq!(out.edges[&id], *e);
        }
    }
    for (cut, &t) in p.vertex_roles["inserted"].iter().zip(&[0.25, 0.5]) {
        let expected =
            std::array::from_fn(|k| m.vertices[&a][k] * (1. - t) + m.vertices[&b][k] * t);
        assert_eq!(out.vertices[cut], expected);
        for &id in &p.output_roles["faces"] {
            let f = &m.faces[&id];
            let g = &out.faces[&id];
            let ia = f.vertices.iter().position(|v| *v == a).unwrap();
            let ib = f.vertices.iter().position(|v| *v == b).unwrap();
            let i = g.vertices.iter().position(|v| v == cut).unwrap();
            let expected: [f32; 2] =
                std::array::from_fn(|k| f.corner_uvs[ia][k] * (1. - t) + f.corner_uvs[ib][k] * t);
            assert_eq!(g.corner_uvs[i], expected);
            assert_eq!(
                out.game_attributes.uv1[&id][i],
                [expected[0] + 100., expected[1] + 200.]
            );
            assert_eq!(
                out.game_attributes.colors[&id][i][0],
                (ia as f32 * (1. - t) + ib as f32 * t) / 4.
            );
        }
    }
}
#[test]
fn hole_boundaries_split_and_merge_without_losing_names_or_area() {
    let m = primitive(Primitive::Profile {
        profile: Profile {
            outer: ProfileShape::Rectangle {
                center: [0.; 2],
                size: [8.; 2],
            },
            holes: vec![ProfileHole {
                name: "opening".into(),
                shape: ProfileShape::Rectangle {
                    center: [0.; 2],
                    size: [2.; 2],
                },
            }],
        },
    });
    let face = *m.faces.keys().next().unwrap();
    let hole = m.faces[&face].rings().unwrap()[1].to_vec();
    let edge = m
        .edges
        .iter()
        .find(|(_, e)| e.vertices.iter().all(|v| hole.contains(v)))
        .map(|(&id, _)| id)
        .unwrap();
    let p = plan(
        &m,
        &Operation::SplitEdges {
            edges: vec![edge],
            fractions: vec![0.5],
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(out.faces[&face].hole_names, vec!["opening"]);
    assert_eq!(out.faces[&face].rings().unwrap()[1].len(), 5);
    assert_eq!(area_volume(&out).0, 60.);
    let cut = p.vertex_roles["inserted"][0];
    let target = m.edges[&edge].vertices[0];
    let p = plan(
        &out,
        &Operation::MergeVertices {
            vertices: vec![cut],
            target: merge_vertices::Target::Vertex { vertex: target },
        },
    )
    .unwrap();
    let restored = evaluate_reference(&p).unwrap();
    assert_eq!(restored.faces[&face], m.faces[&face]);
    assert_eq!(area_volume(&restored).0, 60.);
}
#[test]
fn boundary_merge_retains_target_corner_and_position_target_uses_minimum_id() {
    let m = primitive(Primitive::Plane { size: [2.; 2] });
    let f = *m.faces.keys().next().unwrap();
    let [a, b] = m.edges.values().next().unwrap().vertices;
    let p = plan(
        &m,
        &Operation::MergeVertices {
            vertices: vec![a],
            target: merge_vertices::Target::Vertex { vertex: b },
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(out.vertices.len(), 3);
    assert_eq!(out.faces[&f].vertices.len(), 3);
    assert_eq!(area_volume(&out).0, 2.);
    assert_eq!(p.vertex_roles["merged"], vec![b]);
    let old_i = m.faces[&f].vertices.iter().position(|v| *v == b).unwrap();
    let new_i = out.faces[&f].vertices.iter().position(|v| *v == b).unwrap();
    assert_eq!(
        out.faces[&f].corner_uvs[new_i],
        m.faces[&f].corner_uvs[old_i]
    );
    let p = plan(
        &m,
        &Operation::MergeVertices {
            vertices: vec![b, a],
            target: merge_vertices::Target::Position {
                position: [0., -1., 0.],
            },
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(p.vertex_roles["merged"], vec![a.min(b)]);
    assert_eq!(out.vertices[&a.min(b)], [0., -1., 0.]);
    assert_eq!(area_volume(&out).0, 2.);
}
#[test]
fn interior_polygon_merge_welds_the_complete_shared_edge_neighborhood() {
    let m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Game(game::GameOperation::Create {
                surface: game::Surface::Grid {
                    size: [4.; 2],
                    divisions: [2, 2],
                },
                origin: [0.; 3],
                material: 0,
            }),
        )
        .unwrap(),
    )
    .unwrap();
    let vertex = |p| *m.vertices.iter().find(|(_, q)| **q == p).unwrap().0;
    let center = vertex([0., 0., 0.]);
    let bottom = vertex([0., -2., 0.]);
    let p = plan(
        &m,
        &Operation::MergeVertices {
            vertices: vec![center],
            target: merge_vertices::Target::Vertex { vertex: bottom },
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(out.faces.len(), 4);
    assert_eq!(out.vertices.len(), m.vertices.len() - 1);
    assert_eq!(
        out.faces.values().filter(|f| f.vertices.len() == 3).count(),
        2
    );
    validate(&out).unwrap();
    assert_eq!(area_volume(&out).0, 16.);
}
#[test]
fn invalid_parameters_and_topology_leave_source_unchanged() {
    let m = primitive(Primitive::Plane { size: [2.; 2] });
    let before = m.clone();
    let edge = *m.edges.keys().next().unwrap();
    for fractions in [
        vec![],
        vec![0.],
        vec![1.],
        vec![0.5, 0.5],
        vec![0.75, 0.25],
        vec![f32::NAN],
    ] {
        assert!(
            plan(
                &m,
                &Operation::SplitEdges {
                    edges: vec![edge],
                    fractions
                }
            )
            .is_err()
        );
    }
    let f = m.faces.values().next().unwrap();
    assert!(
        plan(
            &m,
            &Operation::MergeVertices {
                vertices: vec![f.vertices[0], f.vertices[2]],
                target: merge_vertices::Target::Vertex {
                    vertex: f.vertices[0]
                }
            }
        )
        .is_err()
    );
    assert!(
        plan(
            &m,
            &Operation::MergeVertices {
                vertices: f.vertices[..3].to_vec(),
                target: merge_vertices::Target::Vertex {
                    vertex: f.vertices[0]
                }
            }
        )
        .is_err()
    );
    assert_eq!(m, before);
    let mut far = m.clone();
    for p in far.vertices.values_mut() {
        p[0] += 1_000_000.;
    }
    assert!(
        plan(
            &far,
            &Operation::SplitEdges {
                edges: vec![edge],
                fractions: vec![0.13]
            }
        )
        .is_err()
    );
    assert!(
        plan(
            &far,
            &Operation::MergeVertices {
                vertices: m.edges[&edge].vertices.to_vec(),
                target: merge_vertices::Target::Position {
                    position: [1_000_000., -1., 0.]
                }
            }
        )
        .is_err()
    );
}

#[test]
fn warped_faces_bad_channels_protected_edges_and_inversion_reject_atomically() {
    let source = primitive(Primitive::Plane { size: [2.; 2] });
    let edge = *source.edges.keys().next().unwrap();
    let pair = source.edges[&edge].vertices;
    let f = *source.faces.keys().next().unwrap();
    let mut warped = source.clone();
    let corner = warped.faces[&f].vertices[2];
    warped.vertices.get_mut(&corner).unwrap()[2] = 0.2;
    warped.faces.get_mut(&f).unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    validate(&warped).unwrap();
    let mut bad_channel = source.clone();
    bad_channel.game_attributes.uv1.insert(f, vec![[0., 0.]; 3]);
    for m in [warped, bad_channel] {
        let before = m.clone();
        assert!(
            plan(
                &m,
                &Operation::SplitEdges {
                    edges: vec![edge],
                    fractions: vec![0.5]
                }
            )
            .is_err()
        );
        assert!(
            plan(
                &m,
                &Operation::MergeVertices {
                    vertices: pair.to_vec(),
                    target: merge_vertices::Target::Vertex { vertex: pair[0] }
                }
            )
            .is_err()
        );
        assert_eq!(m, before);
    }
    let mut protected = source.clone();
    protected.edges.get_mut(&edge).unwrap().seam = true;
    assert!(
        plan(
            &protected,
            &Operation::MergeVertices {
                vertices: pair.to_vec(),
                target: merge_vertices::Target::Vertex { vertex: pair[0] }
            }
        )
        .is_err()
    );
    assert!(
        plan(
            &source,
            &Operation::MergeVertices {
                vertices: pair.to_vec(),
                target: merge_vertices::Target::Position {
                    position: [0., 3., 0.]
                }
            }
        )
        .is_err()
    );
}

#[test]
fn interior_edge_between_boundary_vertices_cannot_pinch_the_boundary() {
    let source = primitive(Primitive::Plane { size: [4.; 2] });
    let f = *source.faces.keys().next().unwrap();
    let corners = source.faces[&f].vertices.clone();
    let cut = plan(
        &source,
        &Operation::SplitEdges {
            edges: source.edges.keys().copied().collect(),
            fractions: vec![0.5],
        },
    )
    .unwrap();
    let source = evaluate_reference(&cut).unwrap();
    let divided = plan(
        &source,
        &Operation::FaceSplit {
            face: f,
            a: corners[0],
            b: corners[2],
        },
    )
    .unwrap();
    let source = evaluate_reference(&divided).unwrap();
    let before = source.clone();
    let error = plan(
        &source,
        &Operation::MergeVertices {
            vertices: vec![corners[0]],
            target: merge_vertices::Target::Vertex { vertex: corners[2] },
        },
    )
    .unwrap_err();
    assert!(error.to_string().contains("nonmanifold"), "{error}");
    assert_eq!(source, before);
}
