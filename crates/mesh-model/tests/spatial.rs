use mesh_model::{EdgeId, FaceId, ModelError, PolyEdge, PolyFace, PolyMesh, VertexId, spatial::*};
use std::collections::BTreeSet;
fn mesh(points: Vec<[f32; 3]>, triangles: Vec<[usize; 3]>) -> PolyMesh {
    let mut m = PolyMesh::default();
    for (i, p) in points.into_iter().enumerate() {
        m.vertices.insert(VertexId(i as u64 + 1), p);
    }
    let mut id = m.vertices.len() as u64 + 1;
    for t in triangles {
        m.faces.insert(
            FaceId(id),
            PolyFace {
                quad_diagonal: None,
                shading: Default::default(),
                hole_starts: vec![],
                hole_names: vec![],
                vertices: t.map(|v| VertexId(v as u64 + 1)).to_vec(),
                corner_uvs: vec![[0.; 2]; 3],
                material: 0,
            },
        );
        id += 1;
    }
    let mut edges = BTreeSet::new();
    for f in m.faces.values() {
        for k in 0..3 {
            let mut edge = [f.vertices[k], f.vertices[(k + 1) % 3]];
            edge.sort();
            edges.insert(edge);
        }
    }
    for vertices in edges {
        m.edges.insert(
            EdgeId(id),
            PolyEdge {
                vertices,
                seam: false,
                crease: 0.,
            },
        );
        id += 1;
    }
    m.next_id = id;
    m
}
fn separate(a: [[f32; 3]; 3], b: [[f32; 3]; 3]) -> PolyMesh {
    mesh(a.into_iter().chain(b).collect(), vec![[0, 1, 2], [3, 4, 5]])
}
#[test]
fn exact_crossings_coplanar_contacts_and_legal_shared_simplices() {
    let a = [[-1., -1., 0.], [1., -1., 0.], [0., 1., 0.]];
    let b = [[0., -0.5, -1.], [0., -0.5, 1.], [0., 0.5, 1.]];
    let crossing = separate(a, b);
    assert!(matches!(
        reject_intersections(&crossing),
        Err(ModelError::Intersection { .. })
    ));
    match reject_intersections(&crossing).unwrap_err() {
        ModelError::Intersection {
            candidate_next_id,
            diagnostics,
        } => {
            assert_eq!(candidate_next_id, crossing.next_id);
            assert!(!diagnostics.is_empty());
            assert!(
                diagnostics
                    .iter()
                    .flat_map(|d| d.faces)
                    .all(|f| f.0 < candidate_next_id)
            );
        }
        other => panic!("expected structured intersection, got {other}"),
    }
    assert_eq!(
        check_intersections(&crossing).unwrap()[0].kind,
        IntersectionKind::NonCoplanarContact
    );
    for second in [
        a,
        [[0., 0., 0.], [0.25, 0., 0.], [0., 0.25, 0.]],
        [[1., -1., 0.], [2., -1., 0.], [2., 0., 0.]],
    ] {
        assert!(
            !check_intersections(&separate(a, second))
                .unwrap()
                .is_empty()
        );
    }
    let star = separate(
        [[-2., -1., 0.], [2., -1., 0.], [0., 2., 0.]],
        [[-2., 1., 0.], [2., 1., 0.], [0., -2., 0.]],
    );
    assert!(!check_intersections(&star).unwrap().is_empty());
    let disjoint = separate(
        [[0., 0., 0.], [2., 0., 0.], [0., 2., 0.]],
        [[2., 2., 0.], [3., 2., 0.], [2., 3., 0.]],
    );
    assert_eq!(
        SpatialIndex::new(&disjoint)
            .unwrap()
            .overlap_candidates()
            .unwrap(),
        vec![[0, 1]]
    );
    assert!(check_intersections(&disjoint).unwrap().is_empty());
    let edge = mesh(
        vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., -1., 0.]],
        vec![[0, 1, 2], [1, 0, 3]],
    );
    assert!(check_intersections(&edge).unwrap().is_empty());
    // A complete fan is topologically valid; non-neighbor pairs meet only at its vertex.
    let fan = mesh(
        vec![
            [0., 0., 0.],
            [1., 0., 0.],
            [0., 1., 0.],
            [-1., 0., 0.],
            [0., -1., 0.],
        ],
        vec![[0, 1, 2], [0, 2, 3], [0, 3, 4], [0, 4, 1]],
    );
    assert!(check_intersections(&fan).unwrap().is_empty());
    let mut cone = fan.clone();
    cone.vertices.get_mut(&VertexId(1)).unwrap()[2] = 1.;
    assert!(check_intersections(&cone).unwrap().is_empty());
    let overlap = mesh(
        vec![[0., 0., 0.], [2., 0., 0.], [0., 2., 0.], [1., 0.5, 0.]],
        vec![[0, 1, 2], [1, 0, 3]],
    );
    assert_eq!(
        check_intersections(&overlap).unwrap()[0].kind,
        IntersectionKind::AdjacentOverlap
    );
}
#[test]
fn exact_contacts_survive_translation_and_extreme_dyadic_scales() {
    let points = [
        [-1., -1., 0.],
        [1., -1., 0.],
        [0., 1., 0.],
        [0., -0.5, -1.],
        [0., -0.5, 1.],
        [0., 0.5, 0.],
    ];
    for exponent in [-120, -30, 0, 30, 100] {
        let scale = 2f32.powi(exponent);
        let transformed = points
            .iter()
            .map(|p| std::array::from_fn(|k| (p[k] + [3., -5., 7.][k]) * scale))
            .collect();
        let m = mesh(transformed, vec![[0, 1, 2], [3, 4, 5]]);
        assert!(
            !check_intersections(&m).unwrap().is_empty(),
            "scale {exponent}"
        );
    }
    // Disconnected triangles touching at an exactly represented subnormal point reject.
    let tiny = f32::from_bits(1);
    let m = separate(
        [[0., 0., 0.], [tiny, 0., 0.], [0., tiny, 0.]],
        [[tiny, 0., 0.], [tiny * 2., 0., 0.], [tiny * 2., tiny, 0.]],
    );
    assert!(!check_intersections(&m).unwrap().is_empty());
}
#[test]
fn deterministic_bvh_candidates_match_brute_force_boxes() {
    let mut points = vec![];
    let mut triangles = vec![];
    let mut seed = 0x1234u32;
    for _ in 0..45 {
        let base = points.len();
        for _ in 0..3 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let x = (seed % 100) as f32 / 8.;
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let y = (seed % 100) as f32 / 8.;
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            points.push([x, y, (seed % 32) as f32 * 0.125]);
        }
        triangles.push([base, base + 1, base + 2]);
    }
    let m = mesh(points.clone(), triangles.clone());
    let index = SpatialIndex::new(&m).unwrap();
    let mut brute = vec![];
    for a in 0..triangles.len() {
        for b in a + 1..triangles.len() {
            if (0..3).all(|k| {
                let range = |t: [usize; 3]| {
                    let p = t.map(|v| points[v][k]);
                    [
                        p.into_iter().fold(f32::INFINITY, f32::min),
                        p.into_iter().fold(f32::NEG_INFINITY, f32::max),
                    ]
                };
                let x = range(triangles[a]);
                let y = range(triangles[b]);
                x[0] <= y[1] && y[0] <= x[1]
            }) {
                brute.push([a, b]);
            }
        }
    }
    assert!(brute.len() > 30);
    assert_eq!(index.overlap_candidates().unwrap(), brute);
    assert_eq!(
        SpatialIndex::new(&m).unwrap().overlap_candidates().unwrap(),
        brute
    );
}
#[test]
fn ray_and_nearest_report_persistent_faces_and_validate_inputs() {
    let m = separate(
        [[0., 0., 0.], [2., 0., 0.], [0., 2., 0.]],
        [[0., 0., 2.], [2., 0., 2.], [0., 2., 2.]],
    );
    let index = SpatialIndex::new(&m).unwrap();
    let faces = m.faces.keys().copied().collect::<Vec<_>>();
    let hit = index
        .ray_cast([0.25, 0.25, 3.], [0., 0., -100.])
        .unwrap()
        .unwrap();
    assert_eq!(hit.face, faces[1]);
    assert_eq!(hit.triangle, 1);
    assert_eq!(hit.point, [0.25, 0.25, 2.]);
    assert_eq!(hit.distance, 1.);
    let near = index.nearest([0.25, 0.25, 1.75]).unwrap().unwrap();
    assert_eq!(near.face, faces[1]);
    assert_eq!(near.point, [0.25, 0.25, 2.]);
    assert_eq!(near.distance, 0.25);
    let edge = index.nearest([3., 0., 0.]).unwrap().unwrap();
    assert_eq!(edge.point, [2., 0., 0.]);
    assert_eq!(edge.distance, 1.);
    assert!(
        index
            .ray_cast([3., 3., 3.], [0., 0., -1.])
            .unwrap()
            .is_none()
    );
    assert!(index.ray_cast([0.; 3], [0.; 3]).is_err());
    assert!(index.nearest([f64::NAN, 0., 0.]).is_err());
    assert!(index.ray_cast([0.; 3], [f64::INFINITY, 0., 1.]).is_err());
    assert!(
        SpatialIndex::new(&PolyMesh::default())
            .unwrap()
            .nearest([0.; 3])
            .unwrap()
            .is_none()
    );
    // Every BVH result agrees with exhaustive one-triangle queries, independently of traversal.
    for query in [[-1., -1., 0.5], [0.5, 0.25, 4.], [3., 1., 1.]] {
        let actual = index.nearest(query).unwrap().unwrap();
        let mut hits = vec![];
        for tri in [
            [[0., 0., 0.], [2., 0., 0.], [0., 2., 0.]],
            [[0., 0., 2.], [2., 0., 2.], [0., 2., 2.]],
        ] {
            hits.push(
                SpatialIndex::new(&separate(tri, tri.map(|p| [p[0] + 10., p[1], p[2]])))
                    .unwrap()
                    .nearest(query)
                    .unwrap()
                    .unwrap()
                    .distance,
            );
        }
        assert_eq!(
            actual.distance,
            hits.into_iter().fold(f64::INFINITY, f64::min)
        );
    }
}
#[test]
fn diagnostic_and_capacity_limits_are_explicit() {
    let tri = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]];
    let mut points = vec![];
    let mut triangles = vec![];
    for _ in 0..13 {
        let base = points.len();
        points.extend(tri);
        triangles.push([base, base + 1, base + 2]);
    }
    let m = mesh(points, triangles);
    assert_eq!(check_intersections(&m).unwrap().len(), 64);
    let mut malformed = PolyMesh::default();
    for i in 0..20_000 {
        malformed.faces.insert(
            FaceId(i + 1),
            PolyFace {
                quad_diagonal: None,
                shading: Default::default(),
                hole_starts: vec![],
                hole_names: vec![],
                vertices: vec![VertexId(1); 64],
                corner_uvs: vec![[0.; 2]; 64],
                material: 0,
            },
        );
    }
    assert!(matches!(
        SpatialIndex::new(&malformed),
        Err(ModelError::Unsupported(_))
    ));
}

#[test]
fn broadphase_pair_budget_rejects_explicitly_instead_of_unbounded_enumeration() {
    let triangle = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]];
    let mut points = vec![];
    let mut triangles = vec![];
    for _ in 0..2100 {
        let start = points.len();
        points.extend(triangle);
        triangles.push([start, start + 1, start + 2]);
    }
    let index = SpatialIndex::new(&mesh(points, triangles)).unwrap();
    assert!(matches!(
        index.overlap_candidates(),
        Err(ModelError::Unsupported(_))
    ));
}
