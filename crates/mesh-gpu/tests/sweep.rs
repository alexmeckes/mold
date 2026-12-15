use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{
    profile::{Profile, ProfileHole, ProfileShape},
    *,
};
fn source() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile {
                profile: Profile {
                    outer: ProfileShape::Rectangle {
                        center: [0., 0.],
                        size: [2., 2.],
                    },
                    holes: vec![ProfileHole {
                        name: "bore".into(),
                        shape: ProfileShape::Rectangle {
                            center: [0., 0.],
                            size: [1., 1.],
                        },
                    }],
                },
            }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn volume(m: &PolyMesh) -> f64 {
    let t = triangulate(m).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|f| {
            let p = f.map(|i| t.mesh.positions[i as usize].map(f64::from));
            (p[0][0] * (p[1][1] * p[2][2] - p[1][2] * p[2][1])
                + p[0][1] * (p[1][2] * p[2][0] - p[1][0] * p[2][2])
                + p[0][2] * (p[1][0] * p[2][1] - p[1][1] * p[2][0]))
                / 6.
        })
        .sum()
}
#[test]
fn actual_gpu_sweep_holed_straight_bent_twisted_and_resident_chain() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let mut source = source();
    source.faces.values_mut().next().unwrap().material = 19;
    let face = *source.faces.keys().next().unwrap();
    for (path, twist) in [
        (vec![[0., 0., 0.], [0., 0., 4.]], 0.),
        (vec![[0., 0., 0.], [0., 0., 4.], [3., 0., 8.]], 35.),
    ] {
        let p = plan(
            &source,
            &Operation::Sweep {
                station_tangents: None,
                start_tangent: None,
                end_tangent: None,
                face,
                path: path.clone(),
                initial_up: [0., 1., 0.],
                twist_degrees: twist,
            },
        )
        .unwrap();
        let expected = evaluate_reference(&p).unwrap();
        let snapshot = gpu.evaluate(&ctx, &p).unwrap().finish(&ctx).unwrap();
        let actual = snapshot.mesh();
        assert_eq!(actual.faces, expected.faces);
        assert_eq!(actual.edges, expected.edges);
        for (id, p) in &actual.vertices {
            assert!(
                p.iter()
                    .zip(expected.vertices[id])
                    .all(|(a, b)| (*a - b).abs() < 2e-6)
            );
        }
        validate(actual).unwrap();
        assert!(actual.faces.values().all(|f| f.material == 19));
        for role in ["start_cap", "end_cap"] {
            assert_eq!(actual.faces[&p.output_roles[role][0]].hole_names, ["bore"]);
        }
        if twist == 0. {
            assert!((volume(actual) - 12.).abs() < 1e-8);
            let index = spatial::SpatialIndex::new(actual).unwrap();
            assert!(
                index
                    .ray_cast([0., 0., 6.], [0., 0., -1.])
                    .unwrap()
                    .is_none()
            );
            assert!(
                index
                    .ray_cast([0.75, 0., 6.], [0., 0., -1.])
                    .unwrap()
                    .is_some()
            );
        }
        // Independently verify ring frames retain radial distance about each path point.
        let corners = source.vertices.len();
        let ids = actual.vertices.keys().copied().collect::<Vec<_>>();
        for (ring, center) in path.iter().enumerate() {
            for (k, input) in source.vertices.values().enumerate() {
                let out = actual.vertices[&ids[ring * corners + k]];
                let distance = out
                    .iter()
                    .zip(center)
                    .map(|(a, b)| f64::from(*a - *b).powi(2))
                    .sum::<f64>();
                let input = f64::from(input[0]).powi(2) + f64::from(input[1]).powi(2);
                assert!((distance - input).abs() < 1e-5);
            }
        }
        let transform = plan(
            actual,
            &Operation::Transform {
                vertices: actual.vertices.keys().copied().collect(),
                matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                offset: [1., 0., 0.],
            },
        )
        .unwrap();
        let moved = gpu
            .evaluate_from_snapshot(&ctx, &snapshot, &transform)
            .unwrap()
            .finish(&ctx)
            .unwrap();
        assert_eq!(
            moved.mesh().faces,
            evaluate_reference(&transform).unwrap().faces
        );
    }
}

#[test]
fn distant_long_sweep_does_not_silently_distort_small_cross_section() {
    let source = source();
    let face = *source.faces.keys().next().unwrap();
    let operation = Operation::Sweep {
        station_tangents: None,
        start_tangent: None,
        end_tangent: None,
        face,
        path: vec![[1e6, 0., 0.], [1e6, 0., 1e6]],
        initial_up: [1., 1., 0.],
        twist_degrees: 0.,
    };
    let p = match plan(&source, &operation) {
        Ok(p) => p,
        Err(_) => return,
    };
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let actual = gpu.execute(&ctx, &p).unwrap();
    let axis = std::f64::consts::FRAC_1_SQRT_2;
    for recipe in &p.positions {
        let input = source.vertices[&recipe.terms[0].source];
        let out = actual.vertices[&recipe.vertex];
        let expected = 1e6 + axis * f64::from(input[0] + input[1]);
        assert!(
            (f64::from(out[0]) - expected).abs() < 1e-4,
            "small cross-section distorted: expected{expected} actual{}",
            out[0]
        );
    }
}

#[test]
fn sparse_twist_alias_rejects_and_large_caps_survive_gpu_construction() {
    let m = source();
    let face = *m.faces.keys().next().unwrap();
    for twist_degrees in [91., 180., 360., -360.] {
        assert!(
            plan(
                &m,
                &Operation::Sweep {
                    station_tangents: None,
                    start_tangent: None,
                    end_tangent: None,
                    face,
                    path: vec![[0., 0., 0.], [0., 0., 4.]],
                    initial_up: [0., 1., 0.],
                    twist_degrees
                }
            )
            .is_err()
        );
    }
    let profile = Profile {
        outer: ProfileShape::Circle {
            center: [0., 0.],
            radius: 2.,
            segments: 40,
        },
        holes: vec![ProfileHole {
            name: "round".into(),
            shape: ProfileShape::Circle {
                center: [0., 0.],
                radius: 1.,
                segments: 32,
            },
        }],
    };
    let source = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile { profile }),
        )
        .unwrap(),
    )
    .unwrap();
    let face = *source.faces.keys().next().unwrap();
    let p = plan(
        &source,
        &Operation::Sweep {
            station_tangents: None,
            start_tangent: None,
            end_tangent: None,
            face,
            path: vec![[0., 0., 0.], [0., 0., 4.]],
            initial_up: [0., 1., 0.],
            twist_degrees: 0.,
        },
    )
    .unwrap();
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let actual = gpu.execute(&ctx, &p).unwrap();
    assert_eq!(actual, evaluate_reference(&p).unwrap());
    for role in ["start_cap", "end_cap"] {
        let f = &actual.faces[&p.output_roles[role][0]];
        assert_eq!(f.vertices.len(), 72);
        assert_eq!(f.hole_names, ["round"]);
    }
    let index = spatial::SpatialIndex::new(&actual).unwrap();
    assert!(
        index
            .ray_cast([0., 0., 6.], [0., 0., -1.])
            .unwrap()
            .is_none()
    );
}
