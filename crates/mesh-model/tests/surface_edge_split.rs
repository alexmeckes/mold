use mesh_model::*;
use std::collections::BTreeMap;

fn plane() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Plane { size: [2.; 2] }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn execute(
    source: &PolyMesh,
    edges: Vec<EdgeId>,
    fractions: Vec<f32>,
) -> (OperationPlan, PolyMesh) {
    let p = plan(source, &Operation::SplitSurfaceEdges { edges, fractions }).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(out, p.topology);
    assert_eq!(p.source, *source);
    (p, out)
}
fn edge(mesh: &PolyMesh, a: VertexId, b: VertexId) -> EdgeId {
    *mesh
        .edges
        .iter()
        .find(|(_, e)| e.vertices.contains(&a) && e.vertices.contains(&b))
        .unwrap()
        .0
}
fn author(mesh: &mut PolyMesh) {
    for (&id, face) in &mut mesh.faces {
        face.material = 7;
        face.shading = FaceShading::Smooth;
        face.corner_uvs = (0..face.vertices.len())
            .map(|i| [i as f32 * i as f32, (i % 2) as f32])
            .collect();
        mesh.game_attributes.uv1.insert(
            id,
            face.corner_uvs
                .iter()
                .map(|v| [v[1] + 10., v[0] - 3.])
                .collect(),
        );
        mesh.game_attributes.colors.insert(
            id,
            (0..face.vertices.len())
                .map(|i| [i as f32 / 4., (i % 2) as f32, 0.25, 1.])
                .collect(),
        );
    }
    for e in mesh.edges.values_mut() {
        e.seam = true;
        e.crease = 0.625;
    }
}
fn sub(a: [f32; 3], b: [f32; 3]) -> [f64; 3] {
    std::array::from_fn(|i| f64::from(a[i]) - f64::from(b[i]))
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.into_iter().zip(b).map(|(a, b)| a * b).sum()
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn area(p: [[f32; 3]; 3]) -> f64 {
    let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
    dot(n, n).sqrt() / 2.
}
fn barycentric(p: [f32; 3], triangle: [[f32; 3]; 3]) -> Option<[f64; 3]> {
    let [a, b, c] = triangle;
    let u = sub(b, a);
    let v = sub(c, a);
    let w = sub(p, a);
    let n = cross(u, v);
    if dot(w, n).abs() > 1e-10 {
        return None;
    }
    let det = dot(u, u) * dot(v, v) - dot(u, v).powi(2);
    let y = (dot(w, u) * dot(v, v) - dot(w, v) * dot(u, v)) / det;
    let z = (dot(w, v) * dot(u, u) - dot(w, u) * dot(u, v)) / det;
    let weights = [1. - y - z, y, z];
    weights
        .iter()
        .all(|w| *w >= -1e-10 && *w <= 1. + 1e-10)
        .then_some(weights)
}
fn expected<const N: usize>(
    values: &[[f32; N]],
    indices: [usize; 3],
    weights: [f64; 3],
) -> [f32; N] {
    std::array::from_fn(|k| {
        (0..3)
            .map(|i| f64::from(values[indices[i]][k]) * weights[i])
            .sum::<f64>() as f32
    })
}

#[test]
fn stored_diagonals_preserve_surface_and_nonaffine_triangle_fields() {
    for diagonal in [QuadDiagonal::ZeroTwo, QuadDiagonal::OneThree] {
        for warped in [false, true] {
            let mut source = plane();
            let parent = *source.faces.keys().next().unwrap();
            source.faces.get_mut(&parent).unwrap().quad_diagonal = Some(diagonal);
            let vertices = source.faces[&parent].vertices.clone();
            if warped {
                source.vertices.get_mut(&vertices[3]).unwrap()[2] = 0.5;
            }
            author(&mut source);
            validate(&source).unwrap();
            let selected = vec![
                edge(&source, vertices[0], vertices[1]),
                edge(&source, vertices[1], vertices[2]),
            ];
            let before = source.clone();
            let (p, out) = execute(&source, selected.clone(), vec![0.25, 0.5]);
            assert_eq!(source, before);
            assert_eq!(
                p.output_roles["faces"],
                p.output_roles["physical_triangles"]
            );
            assert_eq!(p.output_roles["physical_triangles"].len(), 6);
            assert_eq!(p.vertex_roles["inserted"].len(), 4);
            assert_eq!(p.edge_roles["descendants"].len(), 6);
            assert!(!out.faces.contains_key(&parent));
            for (&v, position) in &source.vertices {
                assert_eq!(out.vertices[&v], *position);
            }
            for (&id, value) in &source.edges {
                if !selected.contains(&id) {
                    assert_eq!(out.edges[&id], *value);
                }
            }
            for id in &p.edge_roles["descendants"] {
                assert!(out.edges[id].seam);
                assert_eq!(out.edges[id].crease, 0.625);
            }
            for id in &p.edge_roles["diagonals"] {
                assert!(!out.edges[id].seam);
                assert_eq!(out.edges[id].crease, 0.);
            }
            let source_face = &source.faces[&parent];
            let originals = face_triangles(&source, source_face).unwrap();
            let mut areas = [0.; 2];
            for child in &p.output_roles["physical_triangles"] {
                let f = &out.faces[child];
                assert_eq!(f.vertices.len(), 3);
                assert!(f.quad_diagonal.is_none());
                assert_eq!(f.material, 7);
                assert_eq!(f.shading, FaceShading::Smooth);
                assert_eq!(p.provenance[child], vec![parent]);
                let points = std::array::from_fn(|i| out.vertices[&f.vertices[i]]);
                let (index, indices, weights) = originals
                    .iter()
                    .enumerate()
                    .find_map(|(index, &indices)| {
                        let triangle = indices.map(|i| source.vertices[&source_face.vertices[i]]);
                        let weights = points.map(|p| barycentric(p, triangle));
                        if let [Some(a), Some(b), Some(c)] = weights {
                            let n = cross(sub(points[1], points[0]), sub(points[2], points[0]));
                            let original_n =
                                cross(sub(triangle[1], triangle[0]), sub(triangle[2], triangle[0]));
                            assert!(dot(n, original_n) > 0.);
                            Some((index, indices, [a, b, c]))
                        } else {
                            None
                        }
                    })
                    .expect("each child stays inside one original physical triangle");
                areas[index] += area(points);
                for (i, weights) in weights.into_iter().enumerate() {
                    assert_eq!(
                        f.corner_uvs[i],
                        expected(&source_face.corner_uvs, indices, weights)
                    );
                    assert_eq!(
                        out.game_attributes.uv1[child][i],
                        expected(&source.game_attributes.uv1[&parent], indices, weights)
                    );
                    assert_eq!(
                        out.game_attributes.colors[child][i],
                        expected(&source.game_attributes.colors[&parent], indices, weights)
                    );
                }
            }
            for (i, indices) in originals.into_iter().enumerate() {
                assert!(
                    (areas[i] - area(indices.map(|j| source.vertices[&source_face.vertices[j]])))
                        .abs()
                        < 1e-10
                );
            }
        }
    }
}

fn adjacent_fixture() -> PolyMesh {
    let points = [
        [0., 0., 0.],
        [1., 0., 0.],
        [1., 1., 0.25],
        [0., 1., 0.],
        [2., 0., 0.],
        [2., 1., 0.25],
        [3., 0., 0.],
        [3., 1., 0.25],
    ];
    let mut mesh = PolyMesh::default();
    for (i, p) in points.into_iter().enumerate() {
        mesh.vertices.insert(VertexId(i as u64 + 1), p);
    }
    mesh.next_id = 9;
    for (i, ring) in [[1, 2, 3, 4], [2, 5, 6, 3], [5, 7, 8, 6]]
        .into_iter()
        .enumerate()
    {
        let id = FaceId(mesh.next_id);
        mesh.next_id += 1;
        mesh.faces.insert(
            id,
            PolyFace {
                vertices: ring.map(VertexId).to_vec(),
                corner_uvs: vec![[0.; 2]; 4],
                material: 0,
                shading: FaceShading::Flat,
                quad_diagonal: (i != 1).then_some(QuadDiagonal::OneThree),
                hole_starts: vec![],
                hole_names: vec![],
            },
        );
    }
    let mut pairs = BTreeMap::new();
    for f in mesh.faces.values() {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let mut pair = [f.vertices[i], f.vertices[j]];
            pair.sort();
            pairs.insert(pair, ());
        }
    }
    for (vertices, ()) in pairs {
        mesh.edges.insert(
            EdgeId(mesh.next_id),
            PolyEdge {
                vertices,
                seam: false,
                crease: 0.,
            },
        );
        mesh.next_id += 1;
    }
    author(&mut mesh);
    validate(&mesh).unwrap();
    mesh
}

#[test]
fn shared_edge_conforms_ordinary_neighbor_and_keeps_untouched_explicit_face() {
    let source = adjacent_fixture();
    let parents = source.faces.keys().copied().collect::<Vec<_>>();
    let selected = edge(&source, VertexId(2), VertexId(3));
    assert!(
        plan(
            &source,
            &Operation::SplitEdges {
                edges: vec![selected],
                fractions: vec![0.5]
            }
        )
        .is_err()
    );
    let (p, out) = execute(&source, vec![selected], vec![0.5]);
    let inserted = p.vertex_roles["inserted"][0];
    assert_eq!(out.faces[&parents[1]].vertices.len(), 5);
    assert!(out.faces[&parents[1]].vertices.contains(&inserted));
    assert_eq!(p.provenance[&parents[1]], vec![parents[1]]);
    assert_eq!(out.faces[&parents[2]], source.faces[&parents[2]]);
    assert_eq!(
        out.game_attributes.uv1[&parents[2]],
        source.game_attributes.uv1[&parents[2]]
    );
    assert_eq!(
        out.game_attributes.colors[&parents[2]],
        source.game_attributes.colors[&parents[2]]
    );
    assert!(!p.output_roles["faces"].contains(&parents[2]));
    for descendant in &p.edge_roles["descendants"] {
        let vertices = out.edges[descendant].vertices;
        let incidence = out
            .faces
            .values()
            .filter(|f| {
                f.boundary_corner_pairs().unwrap().iter().any(|&(i, j)| {
                    let mut endpoints = [f.vertices[i], f.vertices[j]];
                    endpoints.sort();
                    endpoints == vertices
                })
            })
            .count();
        assert_eq!(incidence, 2);
    }
}

#[test]
fn nondyadic_shared_samples_keep_exact_agreeing_fields_in_both_edge_orientations() {
    for explicit in [false, true] {
        for reverse in [false, true] {
            let mut source = adjacent_fixture();
            let first = *source.faces.keys().next().unwrap();
            if !explicit {
                source.faces.get_mut(&first).unwrap().quad_diagonal = None;
                for point in source.vertices.values_mut() {
                    point[2] = 0.;
                }
            }
            let selected = edge(&source, VertexId(2), VertexId(3));
            let source_edge = source.edges.get_mut(&selected).unwrap();
            if reverse {
                source_edge.vertices.reverse();
            }
            source_edge.seam = false;
            source_edge.crease = 0.;
            let [a, b] = source_edge.vertices;
            // The charts agree at both endpoints. Nonconstant basis fields
            // expose the old reverse traversal's t -> 1-t -> 1-(1-t) rounding.
            for (&id, face) in &mut source.faces {
                face.corner_uvs = face
                    .vertices
                    .iter()
                    .map(|&v| {
                        if v == a {
                            [0., 1.]
                        } else if v == b {
                            [1., 0.]
                        } else {
                            [0.5, 0.75]
                        }
                    })
                    .collect();
                source.game_attributes.uv1.insert(
                    id,
                    face.corner_uvs.iter().map(|uv| [uv[1], uv[0]]).collect(),
                );
                source.game_attributes.colors.insert(
                    id,
                    face.corner_uvs
                        .iter()
                        .map(|uv| [uv[0], uv[1], uv[0], uv[1]])
                        .collect(),
                );
            }
            validate(&source).unwrap();
            let before = source.clone();
            let t = 0.1f32;
            assert_ne!(t, 1. - (1. - t));
            let (p, out) = execute(&source, vec![selected], vec![t]);
            assert_eq!(source, before);
            let inserted = p.vertex_roles["inserted"][0];
            let mut incident = 0;
            for (&id, face) in &out.faces {
                if let Some(i) = face.vertices.iter().position(|&v| v == inserted) {
                    incident += 1;
                    assert_eq!(face.corner_uvs[i], [t, 1. - t]);
                    assert_eq!(out.game_attributes.uv1[&id][i], [1. - t, t]);
                    assert_eq!(out.game_attributes.colors[&id][i], [t, 1. - t, t, 1. - t]);
                }
            }
            assert!(incident >= 2);
            for edge in &p.edge_roles["descendants"] {
                assert!(!out.edges[edge].seam);
                assert_eq!(out.edges[edge].crease, 0.);
            }
        }
    }
}

#[test]
fn ordinary_request_matches_legacy_geometry_and_roles() {
    let source = plane();
    let edges = vec![*source.edges.keys().next().unwrap()];
    let legacy = plan(
        &source,
        &Operation::SplitEdges {
            edges: edges.clone(),
            fractions: vec![0.25, 0.5],
        },
    )
    .unwrap();
    let (p, out) = execute(&source, edges, vec![0.25, 0.5]);
    assert_eq!(out, evaluate_reference(&legacy).unwrap());
    assert_eq!(p.output_roles["faces"], legacy.output_roles["faces"]);
    assert_eq!(p.vertex_roles["inserted"], legacy.vertex_roles["inserted"]);
    assert_eq!(
        p.edge_roles["descendants"],
        legacy.edge_roles["descendants"]
    );
    assert!(p.output_roles["physical_triangles"].is_empty());
}

#[test]
fn failures_preserve_source_and_existing_precision_and_ring_guards() {
    let mut source = plane();
    let parent = *source.faces.keys().next().unwrap();
    source.faces.get_mut(&parent).unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    let e = *source.edges.keys().next().unwrap();
    let before = source.clone();
    for (edges, fractions) in [
        (vec![], vec![0.5]),
        (vec![e, e], vec![0.5]),
        (vec![EdgeId(u64::MAX)], vec![0.5]),
        (vec![e], vec![]),
        (vec![e], vec![0.]),
        (vec![e], vec![1.]),
        (vec![e], vec![f32::NAN]),
        (vec![e], vec![0.5, 0.5]),
        (vec![e], vec![0.75, 0.25]),
        (vec![e; 257], vec![0.5]),
        (vec![e], vec![0.5; 33]),
    ] {
        assert!(plan(&source, &Operation::SplitSurfaceEdges { edges, fractions }).is_err());
        assert_eq!(source, before);
    }
    let vertices = source.faces[&parent].vertices.clone();
    let adjacent = vec![
        edge(&source, vertices[0], vertices[1]),
        edge(&source, vertices[1], vertices[2]),
    ];
    let error = plan(
        &source,
        &Operation::SplitSurfaceEdges {
            edges: adjacent,
            fractions: (1..=32).map(|i| i as f32 / 33.).collect(),
        },
    )
    .unwrap_err();
    assert!(error.to_string().contains("64 corners"));
    let mut translated = source.clone();
    for point in translated.vertices.values_mut() {
        point[0] += 1_000_000.;
    }
    let snapshot = translated.clone();
    let error = plan(
        &translated,
        &Operation::SplitSurfaceEdges {
            edges: vec![e],
            fractions: vec![0.3],
        },
    )
    .unwrap_err();
    assert!(error.to_string().contains("f32 placement audit"));
    assert_eq!(translated, snapshot);
    let mut exhausted = source.clone();
    exhausted.next_id = u64::MAX - 1;
    let before = exhausted.clone();
    assert!(
        plan(
            &exhausted,
            &Operation::SplitSurfaceEdges {
                edges: vec![e],
                fractions: vec![0.5]
            }
        )
        .is_err()
    );
    assert_eq!(exhausted, before);

    let mut oversized = source.clone();
    oversized
        .vertices
        .extend((10000..26385).map(|id| (VertexId(id), [0.; 3])));
    let before = oversized.clone();
    let error = plan(
        &oversized,
        &Operation::SplitSurfaceEdges {
            edges: vec![e],
            fractions: vec![0.5],
        },
    )
    .unwrap_err();
    assert!(error.to_string().contains("source exceeds"));
    assert_eq!(oversized, before);
}
