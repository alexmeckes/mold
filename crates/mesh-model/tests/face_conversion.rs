use mesh_model::*;
use std::collections::BTreeMap;

type TriangleFields = (
    Vec<[f32; 2]>,
    Option<Vec<[f32; 2]>>,
    Option<Vec<[f32; 4]>>,
    u32,
    FaceShading,
);
fn represented_triangles(mesh: &PolyMesh) -> BTreeMap<[VertexId; 3], TriangleFields> {
    let mut result = BTreeMap::new();
    for (&id, face) in &mesh.faces {
        for triangle in face_triangles(mesh, face).unwrap() {
            let start = (0..3).min_by_key(|&i| face.vertices[triangle[i]]).unwrap();
            let indices = std::array::from_fn::<_, 3, _>(|i| triangle[(start + i) % 3]);
            result.insert(
                indices.map(|i| face.vertices[i]),
                (
                    indices.map(|i| face.corner_uvs[i]).to_vec(),
                    mesh.game_attributes
                        .uv1
                        .get(&id)
                        .map(|v| indices.map(|i| v[i]).to_vec()),
                    mesh.game_attributes
                        .colors
                        .get(&id)
                        .map(|v| indices.map(|i| v[i]).to_vec()),
                    face.material,
                    face.shading,
                ),
            );
        }
    }
    result
}
fn primitive(p: Primitive) -> PolyMesh {
    evaluate_reference(&plan(&PolyMesh::default(), &Operation::Primitive(p)).unwrap()).unwrap()
}
fn execute(source: &PolyMesh, op: Operation) -> (OperationPlan, PolyMesh) {
    let p = plan(source, &op).unwrap();
    let m = evaluate_reference(&p).unwrap();
    (p, m)
}
fn author(mesh: &mut PolyMesh) {
    for (&id, face) in &mut mesh.faces {
        face.material = 7;
        face.shading = FaceShading::Smooth;
        // Deliberately non-affine quad fields. These must retain their original
        // triangle interpolation rather than be resampled on a new diagonal.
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
                .map(|i| [(i % 4) as f32 / 4., (i % 2) as f32, 0.25, 1.])
                .collect(),
        );
    }
    for edge in mesh.edges.values_mut() {
        edge.seam = true;
        edge.crease = 0.625;
    }
}
fn measures(mesh: &PolyMesh) -> (f64, f64) {
    let t = triangulate(mesh).unwrap();
    let mut area = 0.;
    let mut volume = 0.;
    for triangle in t.mesh.triangles {
        let [a, b, c] = triangle.map(|i| t.mesh.positions[i as usize].map(f64::from));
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
        volume += a
            .into_iter()
            .zip(cross(b, c))
            .map(|(a, b)| a * b)
            .sum::<f64>()
            / 6.;
    }
    (area, volume)
}
fn fixture(points: &[[f32; 3]], faces: &[Vec<usize>]) -> PolyMesh {
    let mut m = PolyMesh::default();
    for (i, &p) in points.iter().enumerate() {
        m.vertices.insert(VertexId(i as u64 + 1), p);
    }
    m.next_id = points.len() as u64 + 1;
    for vertices in faces {
        let id = FaceId(m.next_id);
        m.next_id += 1;
        m.faces.insert(
            id,
            PolyFace {
                vertices: vertices.iter().map(|&i| VertexId(i as u64 + 1)).collect(),
                corner_uvs: vec![[0.; 2]; vertices.len()],
                material: 0,
                shading: Default::default(),
                quad_diagonal: None,
                hole_starts: vec![],
                hole_names: vec![],
            },
        );
    }
    let mut pairs = BTreeMap::new();
    for f in m.faces.values() {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let mut pair = [f.vertices[i], f.vertices[j]];
            pair.sort();
            pairs.insert(pair, ());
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
#[test]
fn both_diagonals_planar_and_warped_roundtrip_exact_surface_and_nonaffine_fields() {
    for diagonal in [QuadDiagonal::ZeroTwo, QuadDiagonal::OneThree] {
        for warped in [false, true] {
            let mut source = primitive(Primitive::Plane { size: [2.; 2] });
            let id = *source.faces.keys().next().unwrap();
            source.faces.get_mut(&id).unwrap().quad_diagonal = Some(diagonal);
            if warped {
                let v = source.faces[&id].vertices[3];
                source.vertices.get_mut(&v).unwrap()[2] = 0.5;
            }
            author(&mut source);
            validate(&source).unwrap();
            let expected = represented_triangles(&source);
            let before = source.clone();
            let (p, triangles) = execute(&source, Operation::TriangulateFaces { faces: vec![id] });
            assert_eq!(source, before);
            assert_eq!(triangles.vertices, source.vertices);
            assert_eq!(triangles.faces.len(), 2);
            assert_eq!(p.output_roles["triangles"], p.output_roles["faces"]);
            assert_eq!(p.edge_roles["diagonals"].len(), 1);
            assert_eq!(represented_triangles(&triangles), expected);
            for (&edge, value) in &source.edges {
                assert_eq!(triangles.edges[&edge], *value);
            }
            let diagonal_id = p.edge_roles["diagonals"][0];
            assert!(!triangles.edges[&diagonal_id].seam);
            assert_eq!(triangles.edges[&diagonal_id].crease, 0.);
            for child in &p.output_roles["triangles"] {
                assert_eq!(p.provenance[child], vec![id]);
                assert!(triangles.faces[child].quad_diagonal.is_none());
            }
            let (joined, quad) = execute(
                &triangles,
                Operation::TrianglesToQuads {
                    edges: vec![diagonal_id],
                },
            );
            let child = joined.output_roles["quads"][0];
            assert_eq!(
                quad.faces[&child].quad_diagonal,
                Some(QuadDiagonal::ZeroTwo)
            );
            assert_eq!(quad.vertices, source.vertices);
            assert_eq!(represented_triangles(&quad), expected);
            assert_eq!(joined.provenance[&child].len(), 2);
            assert_eq!(quad.edges, source.edges);
            let (_, again) = execute(&quad, Operation::TriangulateFaces { faces: vec![child] });
            assert_eq!(represented_triangles(&again), expected);
            assert_eq!(measures(&again), measures(&source));
        }
    }
}
#[test]
fn concave_polygon_with_named_hole_preserves_void_boundaries_and_exact_corner_values() {
    let mut source = primitive(Primitive::Profile {
        profile: Profile {
            outer: ProfileShape::Polygon {
                points: vec![[0., 0.], [6., 0.], [6., 2.], [2., 2.], [2., 6.], [0., 6.]],
            },
            holes: vec![ProfileHole {
                name: "vent".into(),
                shape: ProfileShape::Rectangle {
                    center: [1., 1.],
                    size: [1.; 2],
                },
            }],
        },
    });
    author(&mut source);
    let id = *source.faces.keys().next().unwrap();
    let expected = represented_triangles(&source);
    let (p, out) = execute(&source, Operation::TriangulateFaces { faces: vec![id] });
    assert_eq!(out.faces.len(), 10);
    assert_eq!(p.edge_roles["diagonals"].len(), 10);
    assert_eq!(p.edge_roles["hole.vent"].len(), 4);
    assert_eq!(out.vertices, source.vertices);
    assert_eq!(represented_triangles(&out), expected);
    assert!((measures(&out).0 - 19.).abs() < 1e-10);
    for edge in &p.edge_roles["hole.vent"] {
        assert_eq!(out.edges[edge], source.edges[edge]);
    }
    for f in out.faces.values() {
        assert!(f.hole_names.is_empty());
        assert!(f.hole_starts.is_empty());
        let center: [f32; 3] = std::array::from_fn(|k| {
            f.vertices.iter().map(|v| out.vertices[v][k]).sum::<f32>() / 3.
        });
        assert!(!(center[0] > 0.5 && center[0] < 1.5 && center[1] > 0.5 && center[1] < 1.5));
    }
}
#[test]
fn selective_and_already_triangular_faces_keep_unaffected_identity_and_fields() {
    let mut source = primitive(Primitive::Box { size: [2.; 3] });
    author(&mut source);
    let id = *source.faces.keys().next().unwrap();
    let (p, out) = execute(&source, Operation::TriangulateFaces { faces: vec![id] });
    assert_eq!(out.faces.len(), 7);
    assert!((measures(&out).1 - 8.).abs() < 1e-10);
    for (&f, face) in &source.faces {
        if f != id {
            assert_eq!(out.faces[&f], *face);
            assert_eq!(out.game_attributes.uv1[&f], source.game_attributes.uv1[&f]);
        }
    }
    let triangle = p.output_roles["triangles"][0];
    let (p, again) = execute(
        &out,
        Operation::TriangulateFaces {
            faces: vec![triangle],
        },
    );
    assert_eq!(again, out);
    assert_eq!(p.output_roles["triangles"], vec![triangle]);
    assert!(p.edge_roles["diagonals"].is_empty());
}
#[test]
fn disjoint_cube_pairs_and_concave_pair_join_without_surface_changes() {
    let mut cube = primitive(Primitive::Box { size: [2.; 3] });
    author(&mut cube);
    let (p, triangles) = execute(
        &cube,
        Operation::TriangulateFaces {
            faces: cube.faces.keys().copied().collect(),
        },
    );
    let (p, out) = execute(
        &triangles,
        Operation::TrianglesToQuads {
            edges: p.edge_roles["diagonals"].clone(),
        },
    );
    assert_eq!(out.faces.len(), 6);
    assert_eq!(p.output_roles["quads"].len(), 6);
    assert_eq!(out.vertices, cube.vertices);
    assert_eq!(out.edges, cube.edges);
    assert_eq!(represented_triangles(&out), represented_triangles(&cube));
    assert_eq!(measures(&out), (24., 8.));
    let concave = fixture(
        &[[0., 0., 0.], [2., 0., 0.], [0.5, 0.5, 0.], [0., 2., 0.]],
        &[vec![0, 1, 2], vec![0, 2, 3]],
    );
    let edge = *concave
        .edges
        .iter()
        .find(|(_, e)| e.vertices == [VertexId(1), VertexId(3)])
        .unwrap()
        .0;
    let (_, out) = execute(&concave, Operation::TrianglesToQuads { edges: vec![edge] });
    assert_eq!(out.faces.len(), 1);
    assert_eq!(represented_triangles(&out), represented_triangles(&concave));
    assert_eq!(measures(&out).0, 1.);
}
#[test]
fn protected_fields_incompatible_channels_and_nontriangle_pairs_reject_atomically() {
    let plane = primitive(Primitive::Plane { size: [2.; 2] });
    let face = *plane.faces.keys().next().unwrap();
    let (p, triangles) = execute(&plane, Operation::TriangulateFaces { faces: vec![face] });
    let edge = p.edge_roles["diagonals"][0];
    let ids = triangles.faces.keys().copied().collect::<Vec<_>>();
    let mut cases = vec![];
    let mut m = triangles.clone();
    m.edges.get_mut(&edge).unwrap().seam = true;
    cases.push(m);
    let mut m = triangles.clone();
    m.edges.get_mut(&edge).unwrap().crease = 0.5;
    cases.push(m);
    let mut m = triangles.clone();
    m.faces.get_mut(&ids[0]).unwrap().material = 1;
    cases.push(m);
    let mut m = triangles.clone();
    m.faces.get_mut(&ids[0]).unwrap().shading = FaceShading::Smooth;
    cases.push(m);
    let mut m = triangles.clone();
    let shared = m.edges[&edge].vertices[0];
    let i = m.faces[&ids[0]]
        .vertices
        .iter()
        .position(|v| *v == shared)
        .unwrap();
    m.faces.get_mut(&ids[0]).unwrap().corner_uvs[i][0] += 1.;
    cases.push(m);
    let mut m = triangles.clone();
    m.game_attributes.uv1.insert(ids[0], vec![[0.; 2]; 3]);
    cases.push(m);
    let mut m = triangles.clone();
    m.game_attributes.colors.insert(ids[0], vec![[0.; 4]; 3]);
    m.game_attributes.colors.insert(ids[1], vec![[1.; 4]; 3]);
    cases.push(m);
    for m in cases {
        let before = m.clone();
        assert!(plan(&m, &Operation::TrianglesToQuads { edges: vec![edge] }).is_err());
        assert_eq!(m, before);
    }
    let boundary = *triangles.edges.keys().find(|&&e| e != edge).unwrap();
    assert!(
        plan(
            &triangles,
            &Operation::TrianglesToQuads {
                edges: vec![boundary]
            }
        )
        .is_err()
    );
    let cube = primitive(Primitive::Box { size: [2.; 3] });
    assert!(
        plan(
            &cube,
            &Operation::TrianglesToQuads {
                edges: vec![*cube.edges.keys().next().unwrap()]
            }
        )
        .is_err()
    );
}
#[test]
fn overlapping_pairs_right_angle_folds_selection_and_resource_limits_reject() {
    let fan = fixture(
        &[
            [-1., -1., 0.],
            [1., -1., 0.],
            [1., 1., 0.],
            [-1., 1., 0.],
            [0., 0., 0.],
        ],
        &[vec![0, 1, 4], vec![1, 2, 4], vec![2, 3, 4], vec![3, 0, 4]],
    );
    let edges = fan
        .edges
        .iter()
        .filter(|(_, e)| {
            e.vertices.contains(&VertexId(5))
                && (e.vertices.contains(&VertexId(2)) || e.vertices.contains(&VertexId(3)))
        })
        .map(|(&e, _)| e)
        .collect();
    assert!(plan(&fan, &Operation::TrianglesToQuads { edges }).is_err());
    let folded = fixture(
        &[[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
        &[vec![0, 1, 2], vec![1, 0, 3]],
    );
    let edge = *folded
        .edges
        .iter()
        .find(|(_, e)| e.vertices == [VertexId(1), VertexId(2)])
        .unwrap()
        .0;
    assert!(plan(&folded, &Operation::TrianglesToQuads { edges: vec![edge] }).is_err());
    let source = primitive(Primitive::Plane { size: [2.; 2] });
    let face = *source.faces.keys().next().unwrap();
    for faces in [
        vec![],
        vec![face, face],
        vec![FaceId(u64::MAX)],
        vec![face; 257],
    ] {
        assert!(plan(&source, &Operation::TriangulateFaces { faces }).is_err());
    }
    for edges in [
        vec![],
        vec![edge, edge],
        vec![EdgeId(u64::MAX)],
        vec![edge; 257],
    ] {
        assert!(plan(&source, &Operation::TrianglesToQuads { edges }).is_err());
    }
    let mut oversized = source.clone();
    oversized
        .vertices
        .extend((10000..26385).map(|i| (VertexId(i), [0.; 3])));
    assert!(
        plan(
            &oversized,
            &Operation::TriangulateFaces { faces: vec![face] }
        )
        .unwrap_err()
        .to_string()
        .contains("source exceeds")
    );
    let mut exhausted = source.clone();
    exhausted.next_id = u64::MAX - 1;
    let before = exhausted.clone();
    assert!(
        plan(
            &exhausted,
            &Operation::TriangulateFaces { faces: vec![face] }
        )
        .is_err()
    );
    assert_eq!(exhausted, before);
}
