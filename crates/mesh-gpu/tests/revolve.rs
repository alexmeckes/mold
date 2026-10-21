//! Actual GPU affine recipe construction, independently checked by swept volume.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{
    profile::{Profile, ProfileShape},
    *,
};
fn profile(center: f32, width: f32) -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile {
                profile: Profile {
                    outer: ProfileShape::Rectangle {
                        center: [center, 0.],
                        size: [width, 2.],
                    },
                    holes: vec![],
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
        .map(|tri| {
            let p = tri.map(|i| t.mesh.positions[i as usize].map(f64::from));
            (p[0][0] * (p[1][1] * p[2][2] - p[1][2] * p[2][1])
                + p[0][1] * (p[1][2] * p[2][0] - p[1][0] * p[2][2])
                + p[0][2] * (p[1][0] * p[2][1] - p[1][1] * p[2][0]))
                / 6.
        })
        .sum()
}
#[test]
fn gpu_revolve_full_partial_poles_and_resident_chaining() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    for (center, width, inner, outer, angle, segments) in [
        (1.5, 1., 1f64, 2f64, 360f32, 16u32),
        (1.5, 1., 1., 2., 90., 8),
        (0.5, 1., 0., 1., 360., 16),
    ] {
        let mut source = profile(center, width);
        source.faces.values_mut().next().unwrap().material = 23;
        let face = *source.faces.keys().next().unwrap();
        let p = plan(
            &source,
            &Operation::Revolve {
                face,
                axis_origin: [0.; 3],
                axis_direction: [0., 1., 0.],
                angle_degrees: angle,
                segments,
            },
        )
        .unwrap();
        let expected = evaluate_reference(&p).unwrap();
        let snapshot = gpu.evaluate(&ctx, &p).unwrap().finish(&ctx).unwrap();
        let actual = snapshot.mesh();
        assert_eq!(actual.faces, expected.faces);
        assert_eq!(actual.edges, expected.edges);
        for (id, v) in &actual.vertices {
            for (k, value) in v.iter().enumerate() {
                assert!((*value - expected.vertices[id][k]).abs() < 2e-6);
            }
        }
        validate(actual).unwrap();
        assert!(actual.faces.values().all(|f| f.material == 23));
        let expected_vertices = if inner == 0. {
            2 + 2 * segments as usize
        } else if angle == 360. {
            4 * segments as usize
        } else {
            4 * (segments as usize + 1)
        };
        assert_eq!(
            actual.vertices.len(),
            expected_vertices,
            "seam/pole identity welding"
        );
        if angle == 360. {
            assert!(actual.edges.values().any(|e| e.seam));
            assert!(
                actual
                    .faces
                    .values()
                    .flat_map(|f| &f.corner_uvs)
                    .any(|uv| uv[0] == 0.)
            );
            assert!(
                actual
                    .faces
                    .values()
                    .flat_map(|f| &f.corner_uvs)
                    .any(|uv| uv[0] == 1.)
            );
        }
        let exact = segments as f64
            * (f64::from(angle).to_radians() / segments as f64).sin()
            * (outer * outer - inner * inner);
        assert!(
            (volume(actual) - exact).abs() < exact * 2e-6,
            "angle={angle} volume={} expected={exact}",
            volume(actual)
        );
        if angle == 360. {
            let index = spatial::SpatialIndex::new(actual).unwrap();
            let along_axis = index.ray_cast([0., 3., 0.], [0., -1., 0.]).unwrap();
            assert_eq!(
                along_axis.is_some(),
                inner == 0.,
                "through-bore versus welded pole"
            );
        }
        // A closed boundary has exactly two incident logical faces on each edge.
        for edge in actual.edges.values() {
            let count = actual
                .faces
                .values()
                .filter(|f| {
                    f.ring_ranges().unwrap().iter().any(|r| {
                        r.clone().any(|i| {
                            let j = if i + 1 == r.end { r.start } else { i + 1 };
                            let mut e = [f.vertices[i], f.vertices[j]];
                            e.sort();
                            e == edge.vertices
                        })
                    })
                })
                .count();
            assert_eq!(count, 2);
        }
        let transformed = plan(
            actual,
            &Operation::Transform {
                vertices: actual.vertices.keys().copied().collect(),
                matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                offset: [0., 3., 0.],
            },
        )
        .unwrap();
        let chained = gpu
            .evaluate_from_snapshot(&ctx, &snapshot, &transformed)
            .unwrap()
            .finish(&ctx)
            .unwrap();
        assert_eq!(
            chained.mesh().faces,
            evaluate_reference(&transformed).unwrap().faces
        );
    }
}

#[test]
fn revolve_rejects_invalid_axis_angle_segments_and_crossing_before_gpu_publication() {
    let source = profile(1.5, 1.);
    let face = *source.faces.keys().next().unwrap();
    for (axis_direction, angle_degrees, segments) in [
        ([0.; 3], 360., 12),
        ([0., 1., 0.], 0., 12),
        ([0., 1., 0.], 361., 12),
        ([0., 1., 0.], f32::NAN, 12),
        ([0., 1., 0.], 360., 0),
    ] {
        assert!(
            plan(
                &source,
                &Operation::Revolve {
                    face,
                    axis_origin: [0.; 3],
                    axis_direction,
                    angle_degrees,
                    segments
                }
            )
            .is_err()
        );
    }
    let crossed = profile(0., 2.);
    let face = *crossed.faces.keys().next().unwrap();
    assert!(
        plan(
            &crossed,
            &Operation::Revolve {
                face,
                axis_origin: [0.; 3],
                axis_direction: [0., 1., 0.],
                angle_degrees: 360.,
                segments: 12
            }
        )
        .is_err()
    );
}

#[test]
fn equivalent_distant_axis_origins_preserve_actual_gpu_shape_or_reject_explicitly() {
    use std::collections::BTreeMap;
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    for (touches_axis, angle) in [(false, 360f32), (true, 90.)] {
        let source0 = profile(1.5, 1.);
        let mut source = source0.clone();
        // p = r*(4,-3,0) + h*(3,4,0), r in [1,2] (or [0,1]), h in [0,1].
        for p in source.vertices.values_mut() {
            let r = if touches_axis { p[0] - 1. } else { p[0] };
            let h = (p[1] + 1.) * 0.5;
            *p = [4. * r + 3. * h, -3. * r + 4. * h, 0.];
        }
        let face = *source.faces.keys().next().unwrap();
        let mut canonical = None;
        for scale in [0f32, 1e5, 1e6] {
            let operation = Operation::Revolve {
                face,
                axis_origin: [3. * scale, 4. * scale, 0.],
                axis_direction: [3., 4., 0.],
                angle_degrees: angle,
                segments: 8,
            };
            let p = match plan(&source, &operation) {
                Ok(p) => p,
                Err(_) if scale != 0. => continue,
                Err(e) => panic!("canonical fixture rejected: {e}"),
            };
            let actual = gpu.execute(&ctx, &p).unwrap();
            // Derive expected positions from source terms and Rodrigues about
            // the origin, independently of the planner's affine coefficients.
            for recipe in &p.positions {
                let Some(term) = recipe.terms.first() else {
                    panic!("rotation recipe lost source");
                };
                assert_eq!(recipe.terms.len(), 1);
                let input = source.vertices[&term.source].map(f64::from);
                let output = actual.vertices[&recipe.vertex].map(f64::from);
                let axial = (3. * input[0] + 4. * input[1]) / 5.;
                let actual_axial = (3. * output[0] + 4. * output[1]) / 5.;
                let radial = (4. * input[0] - 3. * input[1]) / 5.;
                let actual_radial = (4. * output[0] - 3. * output[1]) / 5.;
                assert!(
                    (actual_axial - axial).abs() < 1e-4,
                    "axis scale={scale} axial drift"
                );
                assert!(
                    (actual_radial * actual_radial + output[2] * output[2] - radial * radial).abs()
                        < 1e-3,
                    "axis scale={scale} radius drift"
                );
                // Every ring must lie at one of the eight intended sweep angles.
                let expected = (0..=8)
                    .map(|k| {
                        let a = f64::from(angle).to_radians() * k as f64 / 8.;
                        [
                            (3. * axial + 4. * radial * a.cos()) / 5.,
                            (4. * axial - 3. * radial * a.cos()) / 5.,
                            -radial * a.sin(),
                        ]
                    })
                    .any(|e| e.iter().zip(output).all(|(a, b)| (a - b).abs() < 1e-4));
                assert!(
                    expected,
                    "axis scale={scale}: {output:?} not on intended ring"
                );
            }
            let outer = if touches_axis { 5f64 } else { 10. };
            let inner = if touches_axis { 0. } else { 5. };
            let expected_volume = 8.
                * (f64::from(angle).to_radians() / 8.).sin()
                * (outer * outer - inner * inner)
                * 5.
                / 2.;
            assert!((volume(&actual) - expected_volume).abs() < expected_volume * 1e-5);
            let positions: BTreeMap<_, _> =
                actual.vertices.iter().map(|(id, p)| (*id, *p)).collect();
            if let Some(previous) = &canonical {
                let previous: &BTreeMap<VertexId, [f32; 3]> = previous;
                assert_eq!(
                    positions.keys().collect::<Vec<_>>(),
                    previous.keys().collect::<Vec<_>>()
                );
                for (id, p) in positions {
                    assert!(
                        p.iter()
                            .zip(previous[&id])
                            .all(|(a, b)| (*a - b).abs() < 1e-4),
                        "equivalent origin changed {id:?}"
                    );
                }
            } else {
                canonical = Some(positions);
            }
        }
    }
}
