use mesh_model::{
    game::{GameOperation, Surface},
    *,
};
use std::collections::{BTreeMap, BTreeSet};

fn operation(radii: [f32; 3], divisions: u32, origin: [f32; 3]) -> Operation {
    Operation::Game(GameOperation::Create {
        surface: Surface::QuadSphere { radii, divisions },
        origin,
        material: 7,
    })
}

#[test]
fn welded_cube_topology_ellipsoid_metric_and_outward_quads() {
    for n in 1..=16 {
        let origin = [0.5, -0.25, 0.125];
        let radii = [2., 3., 4.];
        let p = plan(&PolyMesh::default(), &operation(radii, n, origin)).unwrap();
        let m = evaluate_reference(&p).unwrap();
        validate(&m).unwrap();
        let cells = 6 * n as usize * n as usize;
        assert_eq!(m.faces.len(), cells);
        assert_eq!(m.vertices.len(), cells + 2);
        assert_eq!(p.output_roles["faces"].len(), cells);
        let mut positions = BTreeSet::new();
        for q in m.vertices.values() {
            assert!(positions.insert(q.map(f32::to_bits)), "unwelded vertex");
            let metric: f64 = (0..3)
                .map(|k| ((f64::from(q[k]) - f64::from(origin[k])) / f64::from(radii[k])).powi(2))
                .sum();
            assert!((metric - 1.).abs() < 2e-6, "metric {metric}");
        }
        // An odd grid reaches its closest samples on either side of the patch center.
        let reach = if n % 2 == 0 {
            1.0
        } else {
            1.0 / (1.0 + 2.0 / f64::from(n).powi(2)).sqrt()
        };
        for k in 0..3 {
            let extent = f64::from(radii[k]) * reach;
            let measured = m
                .vertices
                .values()
                .map(|p| f64::from(p[k]) - f64::from(origin[k]));
            assert!((measured.clone().fold(f64::NEG_INFINITY, f64::max) - extent).abs() < 5e-7);
            assert!((measured.fold(f64::INFINITY, f64::min) + extent).abs() < 5e-7);
        }
        let mut incidence: BTreeMap<[VertexId; 2], Vec<bool>> = BTreeMap::new();
        let mut neighbors: BTreeMap<VertexId, BTreeSet<VertexId>> = BTreeMap::new();
        for f in m.faces.values() {
            assert_eq!(f.vertices.len(), 4);
            assert_eq!(f.material, 7);
            assert!(f.quad_diagonal.is_some());
            assert_eq!(f.corner_uvs.len(), 4);
            assert!(f.corner_uvs.iter().flatten().all(|x| x.is_finite()));
            let mut normal = [0.; 3];
            let mut center = [0.; 3];
            for i in 0..4 {
                let a = m.vertices[&f.vertices[i]].map(f64::from);
                let b = m.vertices[&f.vertices[(i + 1) % 4]].map(f64::from);
                for k in 0..3 {
                    normal[k] +=
                        (a[(k + 1) % 3] - b[(k + 1) % 3]) * (a[(k + 2) % 3] + b[(k + 2) % 3]);
                    center[k] += (a[k] - f64::from(origin[k])) / 4.;
                }
                let mut e = [f.vertices[i], f.vertices[(i + 1) % 4]];
                let forward = e[0] < e[1];
                neighbors.entry(e[0]).or_default().insert(e[1]);
                neighbors.entry(e[1]).or_default().insert(e[0]);
                e.sort();
                incidence.entry(e).or_default().push(forward);
            }
            assert!((0..3).map(|k| normal[k] * center[k]).sum::<f64>() > 0.);
        }
        assert_eq!(incidence.len(), 2 * cells);
        assert!(incidence.values().all(|v| v.len() == 2 && v[0] != v[1]));
        assert_eq!(neighbors.values().filter(|v| v.len() == 3).count(), 8);
        assert!(neighbors.values().all(|v| matches!(v.len(), 3 | 4)));
        let mut classified = BTreeSet::new();
        for (role, axis, sign) in [
            ("front", 1, -1.),
            ("back", 1, 1.),
            ("left", 0, -1.),
            ("right", 0, 1.),
            ("top", 2, 1.),
            ("bottom", 2, -1.),
        ] {
            assert_eq!(p.output_roles[role].len(), n as usize * n as usize);
            for id in &p.output_roles[role] {
                assert!(classified.insert(*id));
                for v in &m.faces[id].vertices {
                    let q = m.vertices[v];
                    assert!((q[axis] - origin[axis]) * sign > 0.);
                }
            }
        }
        assert_eq!(classified.len(), cells);
    }
}

#[test]
fn translation_preserves_topology_and_corner_attributes() {
    let make = |o| {
        evaluate_reference(&plan(&PolyMesh::default(), &operation([2., 3., 4.], 3, o)).unwrap())
            .unwrap()
    };
    let a = make([0.; 3]);
    let origin = [1., -2., 0.5];
    let b = make(origin);
    assert_eq!(a.faces, b.faces);
    assert_eq!(a.edges, b.edges);
    assert_eq!(a.game_attributes, b.game_attributes);
    for (id, p) in a.vertices {
        for k in 0..3 {
            assert!((b.vertices[&id][k] - (p[k] + origin[k])).abs() < 1e-6);
        }
    }
}

#[test]
fn invalid_controls_and_unrepresentable_translations_reject_atomically() {
    let source = PolyMesh::default();
    let before = source.clone();
    for n in [0, 17, u32::MAX] {
        assert!(plan(&source, &operation([1.; 3], n, [0.; 3])).is_err());
    }
    for radii in [
        [0., 1., 1.],
        [-1., 1., 1.],
        [f32::NAN, 1., 1.],
        [f32::INFINITY, 1., 1.],
    ] {
        assert!(plan(&source, &operation(radii, 3, [0.; 3])).is_err());
    }
    for origin in [[f32::NAN, 0., 0.], [f32::INFINITY, 0., 0.], [1e20, 0., 0.]] {
        assert!(plan(&source, &operation([1.; 3], 3, origin)).is_err());
    }
    assert_eq!(source, before);
}

#[test]
fn each_patch_has_continuous_unit_square_uvs_including_last_row_and_column() {
    let n = 5;
    let p = plan(&PolyMesh::default(), &operation([2., 3., 4.], n, [0.; 3])).unwrap();
    let m = evaluate_reference(&p).unwrap();
    assert_eq!(
        m.edges.values().filter(|edge| edge.seam).count(),
        12 * n as usize
    );
    for role in ["front", "back", "left", "right", "top", "bottom"] {
        let mut corner_uvs = BTreeMap::new();
        let mut uv_cells = BTreeSet::new();
        let mut edges: BTreeMap<[VertexId; 2], usize> = BTreeMap::new();
        for id in &p.output_roles[role] {
            let f = &m.faces[id];
            for [i, j, k] in [[0, 1, 2], [0, 2, 3]] {
                let [a, b, c] = [i, j, k].map(|n| f.corner_uvs[n]);
                assert!((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]) > 0.);
            }
            let mut min = [1f32; 2];
            let mut max = [0f32; 2];
            for (&v, &uv) in f.vertices.iter().zip(&f.corner_uvs) {
                assert!(uv.iter().all(|x| (0.0..=1.0).contains(x)));
                if let Some(old) = corner_uvs.insert(v, uv) {
                    assert_eq!(old, uv);
                }
                for k in 0..2 {
                    min[k] = min[k].min(uv[k]);
                    max[k] = max[k].max(uv[k]);
                }
            }
            for k in 0..2 {
                assert!((max[k] - min[k] - 1. / n as f32).abs() < 1e-6);
            }
            assert!(uv_cells.insert(min.map(f32::to_bits)));
            for i in 0..4 {
                let mut e = [f.vertices[i], f.vertices[(i + 1) % 4]];
                e.sort();
                *edges.entry(e).or_default() += 1;
            }
        }
        assert_eq!(corner_uvs.len(), (n as usize + 1).pow(2));
        assert_eq!(uv_cells.len(), (n as usize).pow(2));
        for (edge, uses) in edges {
            if uses == 1 {
                assert!(
                    m.edges.values().any(|e| {
                        let mut vertices = e.vertices;
                        vertices.sort();
                        vertices == edge && e.seam
                    }),
                    "patch border lacks seam metadata"
                );
            }
        }
        for uv in [[0., 0.], [1., 0.], [1., 1.], [0., 1.]] {
            assert!(corner_uvs.values().any(|v| *v == uv));
        }
    }
}

#[test]
fn sphere_matches_independent_segmented_box_then_spherize_positions() {
    for n in [1, 2, 3, 8] {
        let mut cube = evaluate_reference(
            &plan(
                &PolyMesh::default(),
                &Operation::Game(GameOperation::Create {
                    surface: Surface::SegmentedBox {
                        size: [2.; 3],
                        divisions: [n; 3],
                    },
                    origin: [0.; 3],
                    material: 7,
                }),
            )
            .unwrap(),
        )
        .unwrap();
        // Declare the triangulation before the radial operation warps planar cells.
        for f in cube.faces.values_mut() {
            f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        }
        let sphere = evaluate_reference(
            &plan(
                &cube,
                &Operation::Spherize {
                    vertices: cube.vertices.keys().copied().collect(),
                    center: [0.; 3],
                    radii: [2.; 3],
                    strength: 1.,
                },
            )
            .unwrap(),
        )
        .unwrap();
        let direct = evaluate_reference(
            &plan(&PolyMesh::default(), &operation([2.; 3], n, [0.; 3])).unwrap(),
        )
        .unwrap();
        assert_eq!(sphere.vertices.len(), direct.vertices.len());
        for q in sphere.vertices.values() {
            assert!(
                direct
                    .vertices
                    .values()
                    .any(|p| (0..3).all(|k| (p[k] - q[k]).abs() < 5e-7)),
                "missing baseline point {q:?}"
            );
        }
    }
}
