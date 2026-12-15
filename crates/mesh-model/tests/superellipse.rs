use mesh_model::*;

fn shape(center: [f64; 2], width: f64, height: f64, exponent: f64, segments: u32) -> ProfileShape {
    ProfileShape::Superellipse {
        center,
        width,
        height,
        exponent,
        segments,
    }
}

fn make(outer: ProfileShape, holes: Vec<ProfileHole>) -> Result<PolyMesh, ModelError> {
    evaluate_reference(&plan(
        &PolyMesh::default(),
        &Operation::Primitive(Primitive::Profile {
            profile: Profile { outer, holes },
        }),
    )?)
}

fn positions(mesh: &PolyMesh) -> Vec<[f32; 3]> {
    mesh.faces
        .values()
        .next()
        .unwrap()
        .vertices
        .iter()
        .map(|id| mesh.vertices[id])
        .collect()
}

#[test]
fn ellipse_and_squircle_match_analytical_diagonals_and_equations() {
    for exponent in [2., 4., 8.] {
        let mesh = make(shape([0., 0.], 8., 4., exponent, 16), vec![]).unwrap();
        let p = positions(&mesh);
        assert_eq!(p.len(), 16);
        for q in &p {
            let equation = (f64::from(q[0]) / 4.).abs().powf(exponent)
                + (f64::from(q[1]) / 2.).abs().powf(exponent);
            assert!(
                (equation - 1.).abs() < 1e-6,
                "exponent {exponent}, point {q:?}"
            );
            assert_eq!(q[2], 0.);
        }
        let diagonal = 2_f64.powf(-1. / exponent);
        assert!(
            p.iter()
                .any(|q| (f64::from(q[0]) - 4. * diagonal).abs() < 1e-6
                    && (f64::from(q[1]) - 2. * diagonal).abs() < 1e-6)
        );
        validate(&mesh).unwrap();
        assert_eq!(triangulate(&mesh).unwrap().mesh.triangles.len(), 14);
    }
}

#[test]
fn translated_profile_has_exact_cardinal_extents_and_reflection_symmetry() {
    let center = [3.25, -1.5];
    for segments in [4, 8, 32, 64] {
        let mesh = make(shape(center, 8., 4., 4., segments), vec![]).unwrap();
        let p = positions(&mesh);
        assert_eq!(p.len(), segments as usize);
        for cardinal in [
            [7.25, -1.5, 0.],
            [3.25, 0.5, 0.],
            [-0.75, -1.5, 0.],
            [3.25, -3.5, 0.],
        ] {
            assert!(p.contains(&cardinal), "missing exact cardinal {cardinal:?}");
        }
        for q in &p {
            assert!((-0.75..=7.25).contains(&q[0]));
            assert!((-3.5..=0.5).contains(&q[1]));
            for reflected in [[6.5 - q[0], q[1], 0.], [q[0], -3. - q[1], 0.]] {
                assert!(
                    p.iter().any(|r| (r[0] - reflected[0]).abs() < 1e-6
                        && (r[1] - reflected[1]).abs() < 1e-6)
                );
            }
        }
        validate(&mesh).unwrap();
    }
}

#[test]
fn named_circular_hole_survives_profile_extrusion() {
    let mesh = make(
        shape([1., -2.], 8., 6., 4., 32),
        vec![ProfileHole {
            name: "bore".into(),
            shape: ProfileShape::Circle {
                center: [1., -2.],
                radius: 0.5,
                segments: 16,
            },
        }],
    )
    .unwrap();
    let (&face, source) = mesh.faces.iter().next().unwrap();
    assert_eq!(source.hole_names, ["bore"]);
    assert_eq!(source.hole_starts, [32]);
    assert_eq!(source.rings().unwrap().len(), 2);
    let plan = plan(&mesh, &Operation::ExtrudeProfile { face, height: 2. }).unwrap();
    let result = evaluate_reference(&plan).unwrap();
    let top = plan.output_roles["top"][0];
    assert_eq!(result.faces[&top].hole_names, ["bore"]);
    assert_eq!(result.faces[&face].hole_names, ["bore"]);
    assert_eq!(result.vertices.len(), 96);
    for id in &source.vertices[32..] {
        let q = mesh.vertices[id];
        assert!(((q[0] - 1.).powi(2) + (q[1] + 2.).powi(2) - 0.25).abs() < 2e-6);
        assert!(result.vertices.values().any(|r| *r == [q[0], q[1], 2.]));
    }
    validate(&result).unwrap();
    triangulate(&result).unwrap();
}

#[test]
fn invalid_controls_and_sampling_budgets_reject() {
    for (center, width, height, exponent, segments) in [
        ([f64::NAN, 0.], 8., 4., 4., 16),
        ([0., f64::INFINITY], 8., 4., 4., 16),
        ([0., 0.], 0., 4., 4., 16),
        ([0., 0.], -1., 4., 4., 16),
        ([0., 0.], 8., 0., 4., 16),
        ([0., 0.], 8., -1., 4., 16),
        ([0., 0.], f64::INFINITY, 4., 4., 16),
        ([0., 0.], 8., f64::NAN, 4., 16),
        ([0., 0.], 8., 4., 1.999, 16),
        ([0., 0.], 8., 4., 8.001, 16),
        ([0., 0.], 8., 4., f64::NAN, 16),
        ([0., 0.], 8., 4., f64::INFINITY, 16),
    ] {
        assert!(make(shape(center, width, height, exponent, segments), vec![]).is_err());
    }
    for segments in [0, 1, 3, 5, 6, 63, 65, 68, u32::MAX] {
        assert!(
            make(shape([0., 0.], 8., 4., 4., segments), vec![]).is_err(),
            "segments {segments}"
        );
    }
    assert!(mesh_model::profile::sample_superellipse([1e16, 0.], 34., 34., 4., 8).is_err());
    // Finite authoring values must still respect the ordinary mesh precision boundary.
    assert!(make(shape([1e20, 0.], 8., 4., 4., 16), vec![]).is_err());
}
