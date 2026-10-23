use mesh_model::{
    subdivision_constraint::*,
    subdivision_form as form,
    subdivision_surface::{self as surface, Sample},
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
fn solver() -> surface::Params {
    surface::Params {
        regularization: 0.01,
        iterations: 256,
        tolerance: 1e-4,
        max_displacement: 0.4,
        max_error: 0.03,
    }
}
fn sample(mesh: &PolyMesh) -> Sample {
    let (&face, f) = mesh
        .faces
        .iter()
        .find(|(_, f)| {
            f.vertices.iter().all(|v| {
                let p = mesh.vertices[v];
                p[0] >= 1. && p[0] <= 2. && p[1] >= 1. && p[1] <= 2.
            })
        })
        .unwrap();
    let corner = f
        .vertices
        .iter()
        .position(|v| mesh.vertices[v][0] == 2. && mesh.vertices[v][1] == 2.)
        .unwrap();
    Sample {
        face,
        corner: corner as u32,
        triangle: 0,
        barycentric: [0.2, 0.3, 0.5],
    }
}

fn params(mesh: &PolyMesh) -> JointFitParams {
    let s = sample(mesh);
    let p = surface::evaluate_samples(mesh, std::slice::from_ref(&s)).unwrap()[0];
    JointFitParams {
        positions: vec![Position {
            sample: s,
            target: [p[0], p[1], p[2] + 0.03],
        }],
        frames: vec![],
        views: vec![],
        max_angle_radians: 0.1,
        solver: solver(),
    }
}
#[test]
fn coupled_cross_view_targets_and_f64_landmark() {
    let mesh = source();
    let mut p = params(&mesh);
    let s = p.positions[0].sample.clone();
    let t = p.positions[0].target;
    let frame = surface::evaluate_sample_frames(&mesh, std::slice::from_ref(&s))
        .unwrap()
        .remove(0);
    p.frames.push(form::Frame {
        sample: s.clone(),
        normal: frame.normal,
        tangent: Some(frame.tangent),
        center: Some(t),
    });
    for (right, up, xy) in [
        ([1., 0., 0.], [0., 0., 1.], [t[0], t[2]]),
        ([0., 1., 0.], [0., 0., 1.], [t[1], t[2]]),
    ] {
        p.views.push(ViewConstraint {
            view: form::OrthographicView {
                origin: [0.; 3],
                right,
                up,
            },
            points: vec![xy, [xy[0] + 1., xy[1]]],
            closed: false,
            samples: vec![form::ViewCorrespondence {
                sample: s.clone(),
                at: 0.,
            }],
            max_depth_displacement: 0.4,
        });
    }
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let (plan, r) = build_joint_fit_with_report(&mesh, &faces, &[], &p).unwrap();
    assert!(r.position_max_error < 0.03);
    assert_eq!(r.views.len(), 2);
    let candidate = evaluate_reference(&plan).unwrap();
    let actual = surface::evaluate_sample_frames(&candidate, std::slice::from_ref(&s))
        .unwrap()
        .remove(0);
    let norm = |v: [f64; 3]| v.into_iter().map(|v| v * v).sum::<f64>().sqrt();
    assert!(norm(std::array::from_fn(|k| actual.point[k] - t[k])) <= f64::from(p.solver.max_error));
    let angle = |a: [f64; 3], b: [f64; 3]| {
        a.into_iter()
            .zip(b)
            .map(|(a, b)| a * b)
            .sum::<f64>()
            .clamp(-1., 1.)
            .acos()
    };
    assert!(angle(actual.normal, frame.normal) <= p.max_angle_radians);
    assert!(angle(actual.tangent, frame.tangent) <= p.max_angle_radians);
    assert_eq!(candidate.faces, mesh.faces);
}
#[test]
fn contradictory_authored_targets_are_rejected() {
    let mesh = source();
    let mut p = params(&mesh);
    p.solver.max_error = 0.001;
    p.positions.push(Position {
        sample: p.positions[0].sample.clone(),
        target: [2., 2., 0.3],
    });
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    assert!(build_joint_fit(&mesh, &faces, &[], &p).is_err());
}
#[test]
fn fair_reduces_finite_subdivision_bending_with_landmark() {
    let mut mesh = source();
    for p in mesh.vertices.values_mut() {
        if p[0] == 2. && p[1] == 2. {
            p[2] = 0.25;
        }
    }
    let mut c = params(&mesh);
    c.positions[0].target[2] -= 0.03;
    c.solver.max_error = 0.08;
    c.solver.regularization = 0.0001;
    c.solver.tolerance = 0.001;
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let (_, r) = build_constrained_fair_with_report(
        &mesh,
        &faces,
        &[],
        &FairParams {
            constraints: c,
            bending_weight: 1.,
            min_bending_reduction: 0.,
        },
    )
    .unwrap();
    let (_, baseline) = subdivision_patch_fair::build_with_report(
        &mesh,
        &faces,
        &[],
        &subdivision_patch_fair::Params {
            strength: 0.5,
            iterations: 256,
            tolerance: 0.001,
            max_displacement: 0.4,
        },
    )
    .unwrap();
    assert!((r.initial_bending - baseline.initial_bending).abs() < 1e-12);
    assert!(r.bending < r.initial_bending);
    assert!(r.fit.position_max_error <= 0.08);
}
#[test]
fn fair_rejects_unattainable_reduction() {
    let mesh = source();
    let c = params(&mesh);
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    assert!(
        build_constrained_fair(
            &mesh,
            &faces,
            &[],
            &FairParams {
                constraints: c,
                bending_weight: 1.,
                min_bending_reduction: 1.
            }
        )
        .is_err()
    );
}
#[test]
fn legacy_projected_duplicate_rejection_remains() {
    let mesh = source();
    let s = sample(&mesh);
    let target =
        surface::evaluate_samples(&mesh, std::slice::from_ref(&s)).unwrap()[0].map(|v| v as f32);
    let h = surface::ProjectedHandle {
        sample: s,
        target,
        axes: vec![[1., 0., 0.]],
    };
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    assert!(
        surface::build_projected_handles(&mesh, &faces, &[], &[h.clone(), h], &solver()).is_err()
    );
}
#[test]
fn conflicting_position_and_frame_reject_without_mutating_source() {
    let mesh = source();
    let before = mesh.clone();
    let mut p = params(&mesh);
    p.solver.max_error = 0.0001;
    let f = surface::evaluate_sample_frames(&mesh, &[p.positions[0].sample.clone()])
        .unwrap()
        .remove(0);
    p.frames.push(form::Frame {
        sample: p.positions[0].sample.clone(),
        normal: f.normal,
        tangent: Some(f.tangent),
        center: Some(f.point),
    });
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    assert!(build_joint_fit(&mesh, &faces, &[], &p).is_err());
    assert_eq!(mesh, before);
}
#[test]
fn f64_target_rounding_never_consumes_authored_error_budget() {
    let mesh = source();
    let mut p = params(&mesh);
    let mut s = p.positions[0].sample.clone();
    s.barycentric = [1., 0., 0.];
    let mut t = surface::evaluate_samples(&mesh, std::slice::from_ref(&s)).unwrap()[0];
    t[0] += 1e-9;
    p.positions = vec![Position {
        sample: s,
        target: t,
    }];
    p.solver.max_error = 1e-12;
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    assert!(build_joint_fit(&mesh, &faces, &[], &p).is_err());
}
#[test]
fn orthographic_depth_limit_is_a_final_acceptance_constraint() {
    let mesh = source();
    let mut p = params(&mesh);
    let s = p.positions[0].sample.clone();
    let t = p.positions[0].target;
    p.views.push(ViewConstraint {
        view: form::OrthographicView {
            origin: [0.; 3],
            right: [1., 0., 0.],
            up: [0., 1., 0.],
        },
        points: vec![[t[0], t[1]], [t[0] + 1., t[1]]],
        closed: false,
        samples: vec![form::ViewCorrespondence { sample: s, at: 0. }],
        max_depth_displacement: 0.,
    });
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let error = build_joint_fit(&mesh, &faces, &[], &p).unwrap_err();
    assert!(error.to_string().contains("view/depth"), "{error}");
}
