use mesh_model::*;
use std::collections::BTreeSet;

fn mesh(points: &[[f32; 3]], rings: &[Vec<usize>]) -> PolyMesh {
    let mut out = PolyMesh::default();
    let mut next = 1;
    for &p in points {
        out.vertices.insert(VertexId(next), p);
        next += 1;
    }
    for ring in rings {
        let id = FaceId(next);
        next += 1;
        let vertices = ring
            .iter()
            .map(|&i| VertexId(i as u64 + 1))
            .collect::<Vec<_>>();
        let uv = vertices
            .iter()
            .map(|v| {
                let p = out.vertices[v];
                [p[0] + 3., p[1] + 2.]
            })
            .collect::<Vec<_>>();
        out.game_attributes
            .uv1
            .insert(id, uv.iter().map(|p| [p[0] * 2., p[1] * 3.]).collect());
        out.game_attributes.colors.insert(
            id,
            vertices
                .iter()
                .map(|v| [v.0 as f32 / 100., 0.2, 0.7, 1.])
                .collect(),
        );
        out.faces.insert(
            id,
            PolyFace {
                vertices,
                corner_uvs: uv,
                material: 7,
                shading: FaceShading::Smooth,
                quad_diagonal: None,
                hole_starts: vec![],
                hole_names: vec![],
            },
        );
    }
    let mut pairs = BTreeSet::new();
    for face in out.faces.values() {
        for (a, b) in face.boundary_corner_pairs().unwrap() {
            let mut pair = [face.vertices[a], face.vertices[b]];
            pair.sort();
            pairs.insert(pair);
        }
    }
    for vertices in pairs {
        out.edges.insert(
            EdgeId(next),
            PolyEdge {
                vertices,
                seam: false,
                crease: 0.,
            },
        );
        next += 1;
    }
    out.next_id = next;
    validate(&out).unwrap();
    out
}

fn grid(n: usize, mixed: bool) -> PolyMesh {
    let points = (0..n)
        .flat_map(|y| (0..n).map(move |x| [x as f32, y as f32, 0.]))
        .collect::<Vec<_>>();
    let mut rings = vec![];
    for y in 0..n - 1 {
        for x in 0..n - 1 {
            let a = y * n + x;
            if mixed && x == n - 2 {
                rings.extend([vec![a, a + 1, a + n + 1], vec![a, a + n + 1, a + n]]);
            } else {
                rings.push(vec![a, a + 1, a + n + 1, a + n]);
            }
        }
    }
    mesh(&points, &rings)
}
fn edge(source: &PolyMesh, a: VertexId, b: VertexId) -> EdgeId {
    *source
        .edges
        .iter()
        .find(|(_, e)| e.vertices.contains(&a) && e.vertices.contains(&b))
        .unwrap()
        .0
}
fn collapse(
    source: &PolyMesh,
    a: VertexId,
    b: VertexId,
    target: merge_vertices::Target,
    bound: f32,
) -> Result<OperationPlan, ModelError> {
    plan(
        source,
        &Operation::CollapseEdgeTo {
            edge: edge(source, a, b),
            target,
            max_displacement: bound,
        },
    )
}

#[test]
fn mixed_boundary_contraction_keeps_exact_survivor_charts_and_remote_identity() {
    for survivor in [VertexId(1), VertexId(2)] {
        let source = grid(3, true);
        let before = source.clone();
        let p = collapse(
            &source,
            VertexId(1),
            VertexId(2),
            merge_vertices::Target::Vertex { vertex: survivor },
            1.,
        )
        .unwrap();
        let out = evaluate_reference(&p).unwrap();
        assert_eq!(source, before);
        assert_eq!(p.source, source);
        assert_eq!(out, p.topology);
        assert_eq!(out.vertices.len(), source.vertices.len() - 1);
        assert_eq!(out.faces.len(), source.faces.len());
        assert_eq!(p.vertex_roles["survivor"], vec![survivor]);
        let removed = if survivor == VertexId(1) {
            VertexId(2)
        } else {
            VertexId(1)
        };
        assert!(!out.vertices.contains_key(&removed));
        assert_eq!(out.vertices[&survivor], source.vertices[&survivor]);
        let (&sample_id, sample_face) = source
            .faces
            .iter()
            .find(|(_, f)| f.vertices.contains(&survivor))
            .unwrap();
        let sample_i = sample_face
            .vertices
            .iter()
            .position(|&v| v == survivor)
            .unwrap();
        for (&id, f) in &out.faces {
            let old = &source.faces[&id];
            assert_eq!(f.material, old.material);
            assert_eq!(f.shading, old.shading);
            assert_eq!(p.provenance[&id], vec![id]);
            for (i, &v) in f.vertices.iter().enumerate() {
                if v == survivor {
                    assert_eq!(f.corner_uvs[i], sample_face.corner_uvs[sample_i]);
                    assert_eq!(
                        out.game_attributes.uv1[&id][i],
                        source.game_attributes.uv1[&sample_id][sample_i]
                    );
                    assert_eq!(
                        out.game_attributes.colors[&id][i],
                        source.game_attributes.colors[&sample_id][sample_i]
                    );
                } else {
                    let j = old.vertices.iter().position(|&w| w == v).unwrap();
                    assert_eq!(f.corner_uvs[i], old.corner_uvs[j]);
                    assert_eq!(
                        out.game_attributes.uv1[&id][i],
                        source.game_attributes.uv1[&id][j]
                    );
                    assert_eq!(
                        out.game_attributes.colors[&id][i],
                        source.game_attributes.colors[&id][j]
                    );
                }
            }
            if !old
                .vertices
                .iter()
                .any(|v| [VertexId(1), VertexId(2)].contains(v))
            {
                assert_eq!(f, old);
            }
        }
        for (&id, e) in &source.edges {
            if !e
                .vertices
                .iter()
                .any(|v| [VertexId(1), VertexId(2)].contains(v))
            {
                assert_eq!(out.edges[&id], *e);
            }
        }
        assert_eq!(
            p.edge_roles["descendants"]
                .iter()
                .copied()
                .collect::<BTreeSet<_>>(),
            out.edges
                .iter()
                .filter(|(_, e)| e.vertices.contains(&survivor))
                .map(|(&id, _)| id)
                .collect()
        );
        assert!(
            p.output_roles
                .values()
                .flatten()
                .all(|id| out.faces.contains_key(id))
        );
        assert!(
            p.vertex_roles
                .values()
                .flatten()
                .all(|id| out.vertices.contains_key(id))
        );
        assert!(
            p.edge_roles
                .values()
                .flatten()
                .all(|id| out.edges.contains_key(id))
        );
    }
}

#[test]
fn authored_position_stays_exact_and_bounds_both_endpoint_motions() {
    let source = grid(3, true);
    let position = [0.3125, 0., 0.];
    let p = collapse(
        &source,
        VertexId(1),
        VertexId(2),
        merge_vertices::Target::Position { position },
        0.6875,
    )
    .unwrap();
    assert_eq!(
        evaluate_reference(&p).unwrap().vertices[&VertexId(1)],
        position
    );
    assert!(
        collapse(
            &source,
            VertexId(1),
            VertexId(2),
            merge_vertices::Target::Position { position },
            0.6875f32.next_down()
        )
        .is_err()
    );
    assert!(
        collapse(
            &source,
            VertexId(1),
            VertexId(2),
            merge_vertices::Target::Position { position },
            0.5
        )
        .is_err()
    );
    assert!(
        collapse(
            &source,
            VertexId(1),
            VertexId(2),
            merge_vertices::Target::Vertex {
                vertex: VertexId(3)
            },
            2.
        )
        .is_err()
    );
    for bound in [f32::NAN, f32::INFINITY, -1.] {
        assert!(
            collapse(
                &source,
                VertexId(1),
                VertexId(2),
                merge_vertices::Target::Position { position },
                bound
            )
            .is_err()
        );
    }
    assert!(
        collapse(
            &source,
            VertexId(1),
            VertexId(2),
            merge_vertices::Target::Position {
                position: [f32::NAN, 0., 0.]
            },
            1.
        )
        .is_err()
    );
}

#[test]
fn interior_quad_edge_collapses_and_incident_triangles_retire() {
    let source = grid(4, false);
    let p = collapse(
        &source,
        VertexId(6),
        VertexId(7),
        merge_vertices::Target::Position {
            position: [1.5, 1., 0.],
        },
        0.5,
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(
        out.faces.values().filter(|f| f.vertices.len() == 3).count(),
        2
    );
    assert_eq!(out.faces.len(), source.faces.len());

    let source = mesh(
        &[[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.]],
        &[vec![0, 1, 2], vec![0, 2, 3]],
    );
    let removed_face = *source.faces.keys().next().unwrap();
    let p = collapse(
        &source,
        VertexId(1),
        VertexId(2),
        merge_vertices::Target::Vertex {
            vertex: VertexId(1),
        },
        1.,
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(out.faces.len(), 1);
    assert!(!out.faces.contains_key(&removed_face));
    assert!(!out.game_attributes.uv1.contains_key(&removed_face));
    assert!(!out.game_attributes.colors.contains_key(&removed_face));
    assert!(!p.provenance.contains_key(&removed_face));
    assert!(
        !p.output_roles
            .values()
            .flatten()
            .any(|&id| id == removed_face)
    );
}

#[test]
fn stored_quad_folds_shrink_safely_for_both_diagonals_and_targets() {
    for diagonal in [QuadDiagonal::ZeroTwo, QuadDiagonal::OneThree] {
        for survivor in [VertexId(1), VertexId(2)] {
            let mut source = mesh(
                &[[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.]],
                &[vec![0, 1, 2, 3]],
            );
            let id = *source.faces.keys().next().unwrap();
            source.faces.get_mut(&id).unwrap().quad_diagonal = Some(diagonal);
            source.vertices.get_mut(&VertexId(4)).unwrap()[2] = 0.25;
            validate(&source).unwrap();
            let p = collapse(
                &source,
                VertexId(1),
                VertexId(2),
                merge_vertices::Target::Vertex { vertex: survivor },
                1.,
            )
            .unwrap();
            let out = evaluate_reference(&p).unwrap();
            assert_eq!(out.faces[&id].vertices.len(), 3);
            assert_eq!(out.faces[&id].quad_diagonal, None);
            assert_eq!(p.provenance[&id], vec![id]);
        }
    }
}

#[test]
fn explicit_neighbor_keeps_its_diagonal_and_planar_ngon_shrinks() {
    for diagonal in [QuadDiagonal::ZeroTwo, QuadDiagonal::OneThree] {
        let mut source = mesh(
            &[
                [0., 0., 0.],
                [1., 0., 0.],
                [1., 1., 0.],
                [0., 1., 0.],
                [2., 0., 0.],
                [2., 1., 0.],
            ],
            &[vec![0, 1, 2, 3], vec![1, 4, 5], vec![1, 5, 2]],
        );
        let id = *source.faces.keys().next().unwrap();
        source.faces.get_mut(&id).unwrap().quad_diagonal = Some(diagonal);
        source.vertices.get_mut(&VertexId(4)).unwrap()[2] = 0.25;
        validate(&source).unwrap();
        let p = collapse(
            &source,
            VertexId(2),
            VertexId(5),
            merge_vertices::Target::Position {
                position: [1.5, 0., 0.],
            },
            0.5,
        )
        .unwrap();
        let out = evaluate_reference(&p).unwrap();
        assert_eq!(out.faces[&id].quad_diagonal, Some(diagonal));
        assert_eq!(out.faces[&id].vertices, source.faces[&id].vertices);
        assert_eq!(out.vertices[&VertexId(2)], [1.5, 0., 0.]);
        assert_eq!(p.provenance[&id], vec![id]);
    }
    let source = mesh(
        &[
            [0., 0., 0.],
            [1., 0., 0.],
            [2., 1., 0.],
            [1., 2., 0.],
            [0., 1., 0.],
        ],
        &[vec![0, 1, 2, 3, 4]],
    );
    let p = collapse(
        &source,
        VertexId(1),
        VertexId(2),
        merge_vertices::Target::Vertex {
            vertex: VertexId(1),
        },
        1.,
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(out.faces.values().next().unwrap().vertices.len(), 4);
}

#[test]
fn protects_metadata_and_corner_chart_boundaries_atomically() {
    let source = grid(3, true);
    let affected = source
        .faces
        .iter()
        .filter(|(_, f)| f.vertices.contains(&VertexId(2)))
        .map(|(&id, _)| id)
        .collect::<Vec<_>>();
    for kind in 0..7 {
        let mut source = source.clone();
        let id = affected[0];
        let i = source.faces[&id]
            .vertices
            .iter()
            .position(|&v| v == VertexId(2))
            .unwrap();
        match kind {
            0 => {
                let e = edge(&source, VertexId(2), VertexId(3));
                source.edges.get_mut(&e).unwrap().seam = true;
            }
            1 => {
                let e = edge(&source, VertexId(2), VertexId(3));
                source.edges.get_mut(&e).unwrap().crease = 0.25;
            }
            2 => source.faces.get_mut(&id).unwrap().material += 1,
            3 => source.faces.get_mut(&id).unwrap().shading = FaceShading::Flat,
            4 => source.faces.get_mut(&id).unwrap().corner_uvs[i][0] += 0.125,
            5 => source.game_attributes.uv1.get_mut(&id).unwrap()[i][0] += 0.125,
            _ => source
                .game_attributes
                .colors
                .remove(&id)
                .map(|_| ())
                .unwrap(),
        }
        validate(&source).unwrap();
        let before = source.clone();
        assert!(
            collapse(
                &source,
                VertexId(1),
                VertexId(2),
                merge_vertices::Target::Vertex {
                    vertex: VertexId(1)
                },
                1.
            )
            .is_err(),
            "kind {kind}"
        );
        assert_eq!(source, before);
    }
}

#[test]
fn rejects_boundary_shortcut_inversion_contacts_and_bad_source() {
    let source = mesh(
        &[[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.]],
        &[vec![0, 1, 2], vec![0, 2, 3]],
    );
    assert!(
        collapse(
            &source,
            VertexId(1),
            VertexId(3),
            merge_vertices::Target::Vertex {
                vertex: VertexId(1)
            },
            2.
        )
        .is_err()
    );
    let source = grid(3, true);
    assert!(
        collapse(
            &source,
            VertexId(1),
            VertexId(2),
            merge_vertices::Target::Position {
                position: [2., 2., 0.]
            },
            4.
        )
        .is_err()
    );
    let mut bad = source.clone();
    bad.vertices.get_mut(&VertexId(9)).unwrap()[0] = f32::NAN;
    assert!(
        collapse(
            &bad,
            VertexId(1),
            VertexId(2),
            merge_vertices::Target::Vertex {
                vertex: VertexId(1)
            },
            1.
        )
        .is_err()
    );
    // A disjoint triangle lies beyond the original lower boundary. Moving the
    // endpoint to it keeps local orientation but must fail full contact checks.
    let source = mesh(
        &[
            [0., 0., 0.],
            [1., 0., 0.],
            [1., 1., 0.],
            [0., 1., 0.],
            [0.4, -0.6, 0.],
            [0.6, -0.6, 0.],
            [0.5, -0.4, 0.],
        ],
        &[vec![0, 1, 2, 3], vec![4, 5, 6]],
    );
    assert!(
        collapse(
            &source,
            VertexId(1),
            VertexId(2),
            merge_vertices::Target::Position {
                position: [0.5, -1., 0.]
            },
            2.
        )
        .is_err()
    );
}

#[test]
fn rejects_tetrahedral_link_and_preserves_remote_policy_fields() {
    let source = mesh(
        &[[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
        &[vec![0, 2, 1], vec![0, 1, 3], vec![1, 2, 3], vec![2, 0, 3]],
    );
    assert!(
        collapse(
            &source,
            VertexId(1),
            VertexId(2),
            merge_vertices::Target::Vertex {
                vertex: VertexId(1)
            },
            1.
        )
        .is_err()
    );
    let mut source = grid(3, true);
    let id = edge(&source, VertexId(8), VertexId(9));
    source.edges.get_mut(&id).unwrap().seam = true;
    source.edges.get_mut(&id).unwrap().crease = 0.75;
    let p = collapse(
        &source,
        VertexId(1),
        VertexId(2),
        merge_vertices::Target::Vertex {
            vertex: VertexId(1),
        },
        1.,
    )
    .unwrap();
    assert_eq!(p.topology.edges[&id], source.edges[&id]);
}

#[test]
fn scale_relative_success_and_resolution_rejection() {
    for scale in [0.001, 1000.] {
        let mut source = grid(3, true);
        for p in source.vertices.values_mut() {
            for x in p {
                *x *= scale;
            }
        }
        let p = collapse(
            &source,
            VertexId(1),
            VertexId(2),
            merge_vertices::Target::Position {
                position: [scale * 0.5, 0., 0.],
            },
            scale * 0.5,
        )
        .unwrap();
        validate(&evaluate_reference(&p).unwrap()).unwrap();
    }
    let mut source = grid(3, true);
    for p in source.vertices.values_mut() {
        p[0] += 1_000_000.;
    }
    assert!(
        collapse(
            &source,
            VertexId(1),
            VertexId(2),
            merge_vertices::Target::Vertex {
                vertex: VertexId(1)
            },
            1.
        )
        .is_err()
    );
}
