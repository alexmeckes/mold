use mesh_model::{
    subdivision_fit::*,
    subdivision_surface::{self, Sample},
    *,
};
fn source() -> PolyMesh {
    let mut text = String::new();
    for y in 0..5 {
        for x in 0..5 {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..4 {
        for x in 0..4 {
            let a = y * 5 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 6, a + 5));
        }
    }
    let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for f in mesh.faces.values_mut() {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    mesh
}
fn solver() -> subdivision_surface::Params {
    subdivision_surface::Params {
        regularization: 0.01,
        iterations: 256,
        tolerance: 0.001,
        max_displacement: 0.5,
        max_error: 0.01,
    }
}
fn sample(mesh: &PolyMesh) -> Sample {
    Sample {
        face: *mesh.faces.keys().nth(5).unwrap(),
        corner: 2,
        triangle: 0,
        barycentric: [0., 0., 1.],
    }
}
#[test]
fn contour_authored_correspondence_and_actual_subdivide() {
    let mesh = source();
    let s = sample(&mesh);
    let p = subdivision_surface::evaluate_samples(&mesh, std::slice::from_ref(&s)).unwrap()[0];
    let target = [p[0] as f32, p[1] as f32, 0.1];
    let params = ContourParams {
        points: vec![target, [target[0] + 1., target[1], target[2]]],
        closed: false,
        samples: vec![ContourSample {
            sample: s.clone(),
            at: 0.,
        }],
        solver: solver(),
    };
    let plan = build_contour(
        &mesh,
        &mesh.faces.keys().copied().collect::<Vec<_>>(),
        &[],
        &params,
    )
    .unwrap();
    let out = evaluate_reference(&plan).unwrap();
    let fine = evaluate_reference(
        &mesh_model::plan(
            &out,
            &Operation::Subdivide {
                faces: out.faces.keys().copied().collect(),
            },
        )
        .unwrap(),
    )
    .unwrap();
    // A corner's face point is shared by every child of that original face.
    let nearest = fine
        .vertices
        .values()
        .map(|q| {
            (0..3)
                .map(|k| (f64::from(q[k]) - f64::from(target[k])).powi(2))
                .sum::<f64>()
                .sqrt()
        })
        .fold(f64::INFINITY, f64::min);
    assert!(nearest < 0.01, "{nearest}");
    let mut bad = params.clone();
    bad.samples.push(bad.samples[0].clone());
    assert!(
        build_contour(
            &mesh,
            &mesh.faces.keys().copied().collect::<Vec<_>>(),
            &[],
            &bad
        )
        .is_err()
    );
}
#[test]
fn patch_respects_explicit_reference_faces_and_distance_misses() {
    let mesh = source();
    let s = sample(&mesh);
    let reference=obj::import_obj("v 0 0 0.1\nv 4 0 0.1\nv 4 4 0.1\nv 0 4 0.1\nv 0 0 0\nv 4 0 0\nv 4 4 0\nv 0 4 0\nf 1 2 3 4\nf 5 6 7 8\n",&obj::ImportOptions::default(),1).unwrap().mesh;
    let selected = vec![*reference.faces.keys().next().unwrap()];
    let params = PatchParams {
        reference: character_topology::ReferenceSurface {
            faces: selected,
            mesh: reference,
            max_distance: 0.2,
        },
        samples: vec![s],
        solver: solver(),
    };
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let (plan, report) = build_patch_with_report(&mesh, &faces, &[], &params).unwrap();
    assert!((report.initial_reference_max_error - 0.1).abs() < 1e-6);
    assert!(report.reference_max_error < 0.01);
    assert!(report.solver.max_quantization_error.is_finite());
    assert!(report.solver.normalized_quantization_error >= 0.);
    assert_eq!(
        report.solver.normalized_quantization_error,
        report.solver.max_quantization_error / report.solver.normalization_edge_length
    );
    assert!(report.solver.normalized_quantization_error <= f64::from(params.solver.tolerance) / 2.);
    assert!(report.solver.projected_residual <= f64::from(params.solver.tolerance));
    let out = evaluate_reference(&plan).unwrap();
    assert!(out.vertices.values().any(|p| p[2] > 0.01));
    // Independent face-point oracle: this sample is the rounded average of its
    // original four cage corners. Its nearest point on the authorized flat sheet
    // has the same x/y; the unselected z=0 sheet must not enter this distance.
    let face = &out.faces[&params.samples[0].face];
    let point: [f64; 3] = std::array::from_fn(|k| {
        f64::from(
            (face
                .vertices
                .iter()
                .map(|v| f64::from(out.vertices[v][k]))
                .sum::<f64>()
                / 4.) as f32,
        )
    });
    let selected_distance = (point[2] - f64::from(0.1f32)).abs();
    assert!((selected_distance - report.reference_max_error).abs() < 1e-12);
    assert!((selected_distance - report.reference_rms_error).abs() < 1e-12);
    let initial = subdivision_surface::evaluate_samples(&mesh, &params.samples).unwrap()[0];
    let frozen_distance = ((point[0] - initial[0]).powi(2)
        + (point[1] - initial[1]).powi(2)
        + selected_distance.powi(2))
    .sqrt();
    assert!((frozen_distance - report.frozen_target_max_error).abs() < 1e-12);
    let fine = evaluate_reference(
        &mesh_model::plan(
            &out,
            &Operation::Subdivide {
                faces: faces.clone(),
            },
        )
        .unwrap(),
    )
    .unwrap();
    assert!(fine.vertices.values().any(|p| p.map(f64::from) == point));
    let mut miss = params.clone();
    miss.reference.max_distance = 0.01;
    assert!(build_patch(&mesh, &faces, &[], &miss).is_err());
    let mut impossible = params;
    impossible.solver.max_displacement = 0.001;
    impossible.solver.max_error = 0.001;
    assert!(build_patch(&mesh, &faces, &[], &impossible).is_err());
}
#[test]
fn rejects_degenerate_and_unordered_authored_inputs() {
    let mesh = source();
    let s = sample(&mesh);
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let mut contour = ContourParams {
        points: vec![[0.; 3], [1., 0., 0.]],
        closed: false,
        samples: vec![
            ContourSample {
                sample: s.clone(),
                at: 0.5,
            },
            ContourSample {
                sample: Sample {
                    corner: 1,
                    ..s.clone()
                },
                at: 0.2,
            },
        ],
        solver: solver(),
    };
    assert!(build_contour(&mesh, &faces, &[], &contour).is_err());
    contour.samples.truncate(1);
    contour.points[1] = contour.points[0];
    assert!(build_contour(&mesh, &faces, &[], &contour).is_err());
    let mut reference = source();
    for p in reference.vertices.values_mut() {
        p[1] = 0.;
    }
    let patch = PatchParams {
        reference: character_topology::ReferenceSurface {
            faces: reference.faces.keys().copied().collect(),
            mesh: reference,
            max_distance: 1.,
        },
        samples: vec![s],
        solver: solver(),
    };
    assert!(build_patch(&mesh, &faces, &[], &patch).is_err());
}
#[test]
fn contour_audits_authored_interpolation_before_f32_target_rounding() {
    let mesh = source();
    let mut settings = solver();
    settings.max_error = 1e-9;
    let params = ContourParams {
        points: vec![[1., 1.5, 0.], [2., 1.5, 0.]],
        closed: false,
        samples: vec![ContourSample {
            sample: sample(&mesh),
            at: 0.50000006,
        }],
        solver: settings,
    };
    // The interpolated x=1.5000000596046448 rounds to 1.5, so a rounded
    // solver target alone would accept a no-op despite the authored mismatch.
    let error = build_contour(
        &mesh,
        &mesh.faces.keys().copied().collect::<Vec<_>>(),
        &[],
        &params,
    )
    .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("authored contour correspondence"),
        "{error}"
    );
}
