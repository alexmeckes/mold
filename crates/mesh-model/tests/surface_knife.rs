use mesh_model::*;
use std::collections::{BTreeMap, BTreeSet};

fn fixture(points: &[[f32; 3]], rings: &[Vec<usize>]) -> PolyMesh {
    let mut mesh = PolyMesh::default();
    for (i, &point) in points.iter().enumerate() {
        mesh.vertices.insert(VertexId(i as u64 + 1), point);
    }
    mesh.next_id = points.len() as u64 + 1;
    for ring in rings {
        let id = FaceId(mesh.next_id);
        mesh.next_id += 1;
        mesh.faces.insert(
            id,
            PolyFace {
                vertices: ring.iter().map(|&i| VertexId(i as u64 + 1)).collect(),
                corner_uvs: ring.iter().map(|&i| [points[i][0], points[i][1]]).collect(),
                material: 7,
                shading: FaceShading::Smooth,
                quad_diagonal: None,
                hole_starts: vec![],
                hole_names: vec![],
            },
        );
    }
    let pairs = mesh
        .faces
        .values()
        .flat_map(|face| {
            (0..face.vertices.len()).map(|i| {
                let mut pair = [
                    face.vertices[i],
                    face.vertices[(i + 1) % face.vertices.len()],
                ];
                pair.sort();
                pair
            })
        })
        .collect::<BTreeSet<_>>();
    for vertices in pairs {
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
    mesh
}

fn quad(diagonal: QuadDiagonal) -> PolyMesh {
    let mut mesh = fixture(
        &[[0., 0., 0.], [2., 0., 0.], [2., 2., 0.5], [0., 2., 0.]],
        &[vec![0, 1, 2, 3]],
    );
    let (&id, face) = mesh.faces.iter_mut().next().unwrap();
    face.quad_diagonal = Some(diagonal);
    face.corner_uvs = vec![[0., 0.], [1., 0.], [2., 4.], [0., 1.]];
    mesh.game_attributes
        .uv1
        .insert(id, vec![[0.2, 0.3], [1.3, 0.4], [0.7, 1.9], [1.5, 0.2]]);
    mesh.game_attributes.colors.insert(
        id,
        vec![
            [0., 0.1, 0.2, 1.],
            [0.3, 0.4, 0.5, 0.9],
            [0.6, 0.7, 0.8, 0.8],
            [0.9, 0.2, 0.1, 0.7],
        ],
    );
    validate(&mesh).unwrap();
    mesh
}

fn evaluate(mesh: &PolyMesh, operation: Operation) -> (OperationPlan, PolyMesh) {
    let plan = plan(mesh, &operation).unwrap();
    assert_eq!(&plan.source, mesh);
    let result = evaluate_reference(&plan).unwrap();
    validate(&result).unwrap();
    (plan, result)
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.into_iter().zip(b).map(|(x, y)| x * y).sum()
}
fn sub(a: [f32; 3], b: [f32; 3]) -> [f64; 3] {
    std::array::from_fn(|k| f64::from(a[k]) - f64::from(b[k]))
}
fn weights(triangle: [[f32; 3]; 3], point: [f32; 3]) -> Option<[f64; 3]> {
    let a = sub(triangle[1], triangle[0]);
    let b = sub(triangle[2], triangle[0]);
    let p = sub(point, triangle[0]);
    let (aa, ab, bb) = (dot(a, a), dot(a, b), dot(b, b));
    let det = aa * bb - ab * ab;
    let v = (bb * dot(p, a) - ab * dot(p, b)) / det;
    let w = (aa * dot(p, b) - ab * dot(p, a)) / det;
    let residual = std::array::from_fn(|k| p[k] - a[k] * v - b[k] * w);
    let weights = [1. - v - w, v, w];
    (dot(residual, residual) < 1e-12 && weights.iter().all(|&w| w >= -1e-7)).then_some(weights)
}

fn assert_field<const N: usize>(
    actual: [f32; N],
    values: &[[f32; N]],
    corners: [usize; 3],
    weights: [f64; 3],
) {
    for (k, actual) in actual.into_iter().enumerate() {
        let expected = (0..3)
            .map(|i| f64::from(values[corners[i]][k]) * weights[i])
            .sum::<f64>();
        assert!(
            (f64::from(actual) - expected).abs() < 2e-6,
            "channel {k}: {actual} != {expected}"
        );
    }
}

fn assert_physical_fields(source: &PolyMesh, plan: &OperationPlan, result: &PolyMesh) {
    let parent_id = *source.faces.keys().next().unwrap();
    let parent = &source.faces[&parent_id];
    let triangles = match parent.quad_diagonal.unwrap() {
        QuadDiagonal::ZeroTwo => [[0, 1, 2], [0, 2, 3]],
        QuadDiagonal::OneThree => [[0, 1, 3], [1, 2, 3]],
    };
    for (&id, face) in &result.faces {
        assert_eq!(plan.provenance[&id], vec![parent_id]);
        assert_eq!(face.material, parent.material);
        assert_eq!(face.shading, parent.shading);
        assert!(face.quad_diagonal.is_none());
        let corners = triangles
            .into_iter()
            .find(|corners| {
                let triangle = corners.map(|i| source.vertices[&parent.vertices[i]]);
                face.vertices
                    .iter()
                    .all(|v| weights(triangle, result.vertices[v]).is_some())
            })
            .expect("every output face stays within one original physical triangle");
        let triangle = corners.map(|i| source.vertices[&parent.vertices[i]]);
        for (i, v) in face.vertices.iter().enumerate() {
            let w = weights(triangle, result.vertices[v]).unwrap();
            assert_field(face.corner_uvs[i], &parent.corner_uvs, corners, w);
            assert_field(
                result.game_attributes.uv1[&id][i],
                &source.game_attributes.uv1[&parent_id],
                corners,
                w,
            );
            assert_field(
                result.game_attributes.colors[&id][i],
                &source.game_attributes.colors[&parent_id],
                corners,
                w,
            );
            if let Some(j) = parent.vertices.iter().position(|old| old == v) {
                assert_eq!(face.corner_uvs[i], parent.corner_uvs[j]);
                assert_eq!(
                    result.game_attributes.uv1[&id][i],
                    source.game_attributes.uv1[&parent_id][j]
                );
                assert_eq!(
                    result.game_attributes.colors[&id][i],
                    source.game_attributes.colors[&parent_id][j]
                );
            }
        }
    }
    for (v, position) in &source.vertices {
        assert_eq!(result.vertices[v], *position);
    }
}

fn assert_continuous_shared_fields(mesh: &PolyMesh, faces: &[FaceId]) {
    let mut samples = BTreeMap::new();
    for id in faces {
        let face = &mesh.faces[id];
        for (i, &vertex) in face.vertices.iter().enumerate() {
            let fields = (
                face.corner_uvs[i],
                mesh.game_attributes.uv1[id][i],
                mesh.game_attributes.colors[id][i],
            );
            if let Some(previous) = samples.insert(vertex, fields) {
                assert_eq!(previous, fields, "introduced a seam at {vertex:?}");
            }
        }
    }
}

#[test]
fn both_stored_diagonals_keep_their_physical_surface_and_nonaffine_fields() {
    for diagonal in [QuadDiagonal::ZeroTwo, QuadDiagonal::OneThree] {
        let mut source = quad(diagonal);
        for edge in source.edges.values_mut() {
            edge.seam = true;
            edge.crease = 0.625;
        }
        let middle = match diagonal {
            QuadDiagonal::ZeroTwo => [1., 1., 0.25],
            QuadDiagonal::OneThree => [1., 1., 0.],
        };
        let points = vec![[0., 1., 0.], middle, [2., 1., 0.25]];
        let faces = source.faces.keys().copied().collect::<Vec<_>>();
        let before = source.clone();
        let (cut, result) = evaluate(
            &source,
            Operation::KnifeSurfacePath {
                faces: faces.clone(),
                points: points.clone(),
            },
        );
        assert_eq!(source, before);
        assert_eq!(result.faces.len(), 4);
        assert_eq!(cut.edge_roles["cut"].len(), 2);
        assert_physical_fields(&source, &cut, &result);
        assert_continuous_shared_fields(&result, &cut.output_roles["faces"]);
        for old in source.edges.values() {
            let a = source.vertices[&old.vertices[0]];
            let b = source.vertices[&old.vertices[1]];
            let d = sub(b, a);
            for edge in result.edges.values().filter(|edge| {
                edge.vertices.iter().all(|v| {
                    let p = sub(result.vertices[v], a);
                    let t = dot(p, d) / dot(d, d);
                    let delta = std::array::from_fn(|k| p[k] - t * d[k]);
                    (-1e-7..=1. + 1e-7).contains(&t) && dot(delta, delta) < 1e-12
                })
            }) {
                assert_eq!(edge.seam, old.seam);
                assert_eq!(edge.crease, old.crease);
            }
        }
        assert!(
            plan(
                &source,
                &Operation::KnifeVertexPath {
                    faces: faces.clone(),
                    points: points.clone()
                }
            )
            .is_err()
        );
        assert!(
            plan(
                &source,
                &Operation::KnifePath {
                    faces: faces.clone(),
                    points
                }
            )
            .is_err()
        );
        assert!(
            plan(
                &source,
                &Operation::KnifeSurfacePath {
                    faces,
                    points: vec![[0., 1., 0.], [2., 1., 0.25]]
                }
            )
            .is_err()
        );
    }
}

#[test]
fn reversed_face_rings_share_the_same_nondyadic_source_edge_stencil() {
    let source = quad(QuadDiagonal::ZeroTwo);
    let (cut, result) = evaluate(
        &source,
        Operation::KnifeSurfacePath {
            faces: source.faces.keys().copied().collect(),
            points: vec![[0., 0.6, 0.], [0.6, 0.6, 0.15], [2., 0.6, 0.15]],
        },
    );
    assert_physical_fields(&source, &cut, &result);
    assert_continuous_shared_fields(&result, &cut.output_roles["faces"]);
}

#[test]
fn exact_source_vertex_contact_is_reused_without_a_duplicate() {
    let source = quad(QuadDiagonal::ZeroTwo);
    let (cut, result) = evaluate(
        &source,
        Operation::KnifeSurfacePath {
            faces: source.faces.keys().copied().collect(),
            points: vec![[0., 0., 0.], [2., 1., 0.25]],
        },
    );
    assert_eq!(cut.vertex_roles["reused"], vec![VertexId(1)]);
    assert_eq!(
        result
            .vertices
            .values()
            .filter(|&&p| p == [0., 0., 0.])
            .count(),
        1
    );
    assert_physical_fields(&source, &cut, &result);
    // The uncut sibling triangle belongs to the changed explicit parent, so
    // its two outer edges must be included in the recomputed generic border.
    assert_eq!(cut.output_roles["faces"].len(), 3);
    let boundary = result
        .edges
        .iter()
        .filter_map(|(&id, edge)| {
            (result
                .faces
                .values()
                .filter(|face| {
                    face.boundary_corner_pairs().unwrap().iter().any(|&(i, j)| {
                        let mut pair = [face.vertices[i], face.vertices[j]];
                        pair.sort();
                        let mut actual = edge.vertices;
                        actual.sort();
                        pair == actual
                    })
                })
                .count()
                == 1)
                .then_some(id)
        })
        .collect::<Vec<_>>();
    assert_eq!(boundary.len(), 5);
    assert_eq!(cut.edge_roles["boundary"], boundary);
    let border = boundary
        .iter()
        .flat_map(|id| result.edges[id].vertices)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    assert_eq!(cut.vertex_roles["border"], border);
}

#[test]
fn perimeter_cut_conforms_an_unselected_explicit_neighbor_in_its_own_chart() {
    let mut source = fixture(
        &[
            [0., 0., 0.],
            [1., 0., 0.],
            [2., 0., 0.],
            [0., 1., 0.],
            [1., 1., 0.],
            [2., 1., 0.25],
        ],
        &[vec![0, 1, 4, 3], vec![1, 2, 5, 4]],
    );
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    let neighbor = faces[1];
    let face = source.faces.get_mut(&neighbor).unwrap();
    face.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    face.corner_uvs = vec![[10., 11.], [12., 13.], [18., 19.], [14., 15.]];
    source
        .game_attributes
        .uv1
        .insert(neighbor, face.corner_uvs.clone());
    source
        .game_attributes
        .colors
        .insert(neighbor, vec![[0.2, 0.3, 0.4, 0.5]; 4]);
    validate(&source).unwrap();
    let (cut, result) = evaluate(
        &source,
        Operation::KnifeSurfacePath {
            faces: vec![faces[0]],
            points: vec![[0., 0.5, 0.], [1., 0.5, 0.]],
        },
    );
    assert_eq!(result.faces.len(), 4);
    assert!(!result.faces.contains_key(&neighbor));
    let vertex = result
        .vertices
        .iter()
        .find(|(_, p)| **p == [1., 0.5, 0.])
        .map(|(&v, _)| v)
        .unwrap();
    for (&id, face) in &result.faces {
        if cut.provenance[&id] == vec![neighbor]
            && let Some(i) = face.vertices.iter().position(|&v| v == vertex)
        {
            assert_eq!(face.corner_uvs[i], [12., 13.]);
            assert_eq!(result.game_attributes.uv1[&id][i], [12., 13.]);
            assert_eq!(result.game_attributes.colors[&id][i], [0.2, 0.3, 0.4, 0.5]);
        }
    }
}

#[test]
fn unused_selected_and_unrelated_explicit_faces_retain_exact_identity_and_fields() {
    let mut source = fixture(
        &[
            [0., 0., 0.],
            [2., 0., 0.],
            [2., 2., 0.5],
            [0., 2., 0.],
            [4., 0., 0.],
            [6., 0., 0.],
            [6., 2., 0.5],
            [4., 2., 0.],
            [8., 0., 0.],
            [10., 0., 0.],
            [10., 2., 0.5],
            [8., 2., 0.],
        ],
        &[vec![0, 1, 2, 3], vec![4, 5, 6, 7], vec![8, 9, 10, 11]],
    );
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    for (&id, face) in &mut source.faces {
        face.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        source
            .game_attributes
            .uv1
            .insert(id, face.corner_uvs.clone());
        source
            .game_attributes
            .colors
            .insert(id, vec![[0.3, 0.5, 0.7, 1.]; 4]);
    }
    let (_, result) = evaluate(
        &source,
        Operation::KnifeSurfacePath {
            faces: faces[..2].to_vec(),
            points: vec![[0., 1., 0.], [1., 1., 0.25], [2., 1., 0.25]],
        },
    );
    for id in &faces[1..] {
        assert_eq!(result.faces[id], source.faces[id]);
        assert_eq!(
            result.game_attributes.uv1[id],
            source.game_attributes.uv1[id]
        );
        assert_eq!(
            result.game_attributes.colors[id],
            source.game_attributes.colors[id]
        );
        let vertices = &source.faces[id].vertices;
        for (&edge_id, edge) in source
            .edges
            .iter()
            .filter(|(_, edge)| edge.vertices.iter().all(|v| vertices.contains(v)))
        {
            assert_eq!(result.edges[&edge_id], *edge);
        }
    }
}

fn loop_points() -> Vec<[f32; 3]> {
    vec![
        [0.5, 0.5, 0.125],
        [1.5, 0.5, 0.125],
        [1.5, 1.5, 0.375],
        [0.5, 1.5, 0.125],
        [0.5, 0.5, 0.125],
    ]
}

#[test]
fn closed_folded_loop_classifies_by_adjacency_and_composes_with_inset_and_extrusion() {
    let source = quad(QuadDiagonal::ZeroTwo);
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    for reverse in [false, true] {
        let mut points = loop_points();
        if reverse {
            points.reverse();
        }
        let (cut, result) = evaluate(
            &source,
            Operation::CutSurfaceLoop {
                faces: faces.clone(),
                points,
            },
        );
        assert_eq!(cut.output_roles["inside"].len(), 2);
        assert_eq!(cut.output_roles["outside"].len(), 2);
        assert_eq!(cut.edge_roles["boundary"], cut.edge_roles["cut"]);
        assert_eq!(cut.edge_roles["cut"].len(), 4);
        assert_physical_fields(&source, &cut, &result);
        assert_continuous_shared_fields(&result, &cut.output_roles["faces"]);
        let inside = &cut.output_roles["inside"];
        for id in inside {
            assert_eq!(result.faces[id].vertices.len(), 3);
            assert!(result.faces[id].vertices.iter().all(|v| {
                let p = result.vertices[v];
                (0.5..=1.5).contains(&p[0]) && (0.5..=1.5).contains(&p[1])
            }));
        }
        let inset = plan(
            &result,
            &Operation::InsetSurfaceRegion {
                faces: inside.clone(),
                params: inset_surface_region::Params {
                    rings: vec![inset_surface_region::Ring {
                        width: 0.125,
                        depth: 0.,
                    }],
                },
            },
        )
        .unwrap();
        let inset_mesh = evaluate_reference(&inset).unwrap();
        validate(&inset_mesh).unwrap();
        let extrusion = plan(
            &result,
            &Operation::ExtrudeCurvedRegion {
                faces: inside.clone(),
                params: curved_region_extrude::Params {
                    direction: [0., 0., 1.],
                    offset: [0., 0., 0.25],
                    scale: [1., 1.],
                    twist_degrees: 0.,
                    segments: 1,
                    pivot: [1., 1., 0.25],
                    tangent: [1., 0., 0.],
                },
            },
        )
        .unwrap();
        validate(&evaluate_reference(&extrusion).unwrap()).unwrap();
    }
}

#[test]
fn closed_surface_loop_rejects_unclosed_disconnected_and_perimeter_touching_domains() {
    let source = quad(QuadDiagonal::ZeroTwo);
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    let mut unclosed = loop_points();
    unclosed.pop();
    assert!(
        plan(
            &source,
            &Operation::CutSurfaceLoop {
                faces,
                points: unclosed
            }
        )
        .is_err()
    );
    let source = fixture(
        &[
            [0., 0., 0.],
            [2., 0., 0.],
            [2., 2., 0.],
            [0., 2., 0.],
            [4., 0., 0.],
            [6., 0., 0.],
            [6., 2., 0.],
            [4., 2., 0.],
        ],
        &[vec![0, 1, 2, 3], vec![4, 5, 6, 7]],
    );
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    for (selected, points) in [
        (
            faces.clone(),
            vec![
                [0.5, 0.5, 0.],
                [1.5, 0.5, 0.],
                [1., 1.5, 0.],
                [0.5, 0.5, 0.],
            ],
        ),
        (
            vec![faces[0]],
            vec![[0., 0., 0.], [1.5, 0.5, 0.], [0.5, 1.5, 0.], [0., 0., 0.]],
        ),
    ] {
        let before = source.clone();
        assert!(
            plan(
                &source,
                &Operation::CutSurfaceLoop {
                    faces: selected,
                    points
                }
            )
            .is_err()
        );
        assert_eq!(source, before);
    }
}

#[test]
fn cylinder_belt_is_ambiguous_when_both_regions_reach_selected_perimeters() {
    let source = fixture(
        &[
            [-1., -1., 0.],
            [1., -1., 0.],
            [1., 1., 0.],
            [-1., 1., 0.],
            [-1., -1., 1.],
            [1., -1., 1.],
            [1., 1., 1.],
            [-1., 1., 1.],
        ],
        &[
            vec![0, 1, 5, 4],
            vec![1, 2, 6, 5],
            vec![2, 3, 7, 6],
            vec![3, 0, 4, 7],
        ],
    );
    validate(&source).unwrap();
    let points = vec![
        [1., 0., 0.5],
        [1., 1., 0.5],
        [-1., 1., 0.5],
        [-1., -1., 0.5],
        [1., -1., 0.5],
        [1., 0., 0.5],
    ];
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    // The knife cut itself is valid. Only an unambiguous inside/outside is absent.
    evaluate(
        &source,
        Operation::KnifeSurfacePath {
            faces: faces.clone(),
            points: points.clone(),
        },
    );
    let error = plan(&source, &Operation::CutSurfaceLoop { faces, points }).unwrap_err();
    assert!(error.to_string().contains("unique outside"), "{error}");
}

#[test]
fn entirely_closed_selected_domain_has_no_outside_seed() {
    let source = fixture(
        &[
            [-1., -1., 0.],
            [1., -1., 0.],
            [1., 1., 0.],
            [-1., 1., 0.],
            [-1., -1., 1.],
            [1., -1., 1.],
            [1., 1., 1.],
            [-1., 1., 1.],
        ],
        &[
            vec![0, 1, 5, 4],
            vec![1, 2, 6, 5],
            vec![2, 3, 7, 6],
            vec![3, 0, 4, 7],
            vec![3, 2, 1, 0],
            vec![4, 5, 6, 7],
        ],
    );
    validate(&source).unwrap();
    let before = source.clone();
    assert!(
        plan(
            &source,
            &Operation::CutSurfaceLoop {
                faces: source.faces.keys().copied().collect(),
                points: vec![
                    [-0.5, -0.5, 1.],
                    [0.5, -0.5, 1.],
                    [0.5, 0.5, 1.],
                    [-0.5, -0.5, 1.]
                ],
            }
        )
        .is_err()
    );
    assert_eq!(source, before);
}
