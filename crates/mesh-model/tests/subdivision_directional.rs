use mesh_model::{
    subdivision_directional as directional,
    subdivision_surface::{self as surface, *},
    *,
};

fn source() -> PolyMesh {
    let mut text = String::new();
    for y in 0..5 {
        for x in 0..5 {
            let z = 0.;
            text.push_str(&format!("v {x} {y} {z}\n"));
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
    for p in mesh.vertices.values_mut() {
        if p[0] == 2. && p[1] == 2. {
            p[2] = 0.4;
        }
    }
    for f in mesh.faces.values_mut() {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    mesh
}
fn params() -> Params {
    Params {
        regularization: 0.01,
        iterations: 256,
        tolerance: 1e-5,
        max_displacement: 0.5,
        max_error: 0.02,
    }
}
fn sample(mesh: &PolyMesh) -> Sample {
    let (&face, f) = mesh
        .faces
        .iter()
        .find(|(_, f)| {
            f.vertices.iter().all(|v| {
                let p = mesh.vertices[v];
                p[0] >= 1. && p[0] <= 3. && p[1] >= 1. && p[1] <= 3.
            })
        })
        .unwrap();
    let corner = f
        .vertices
        .iter()
        .position(|v| mesh.vertices[v][2] > 0.)
        .unwrap();
    Sample {
        face,
        corner: corner as u32,
        triangle: 0,
        barycentric: [1., 0., 0.],
    }
}

#[test]
fn directional_oblique_axis_normal_and_plane_audit() {
    let mesh = source();
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let s = sample(&mesh);
    let frames = surface::evaluate_sample_frames(&mesh, std::slice::from_ref(&s)).unwrap();
    assert!((frames[0].normal.iter().map(|v| v * v).sum::<f64>() - 1.).abs() < 1e-12);
    for motion in [
        directional::Motion::Axis {
            direction: [1., 2., 3.],
            distance: 0.05,
        },
        directional::Motion::Normal { distance: 0.05 },
        directional::Motion::Plane {
            normal: [0., 0., 1.],
            offset: [0.03, 0.02, 0.],
        },
    ] {
        let params = directional::Params {
            handles: vec![directional::DirectionalHandle {
                sample: s.clone(),
                motion,
            }],
            solver: params(),
        };
        let (plan, r) = directional::build_with_report(&mesh, &faces, &[], &params).unwrap();
        assert!(r.authored_target_max_error <= f64::from(params.solver.max_error));
        assert!(r.forbidden_motion_max_error <= f64::from(params.solver.max_error));
        assert_eq!(evaluate_reference(&plan).unwrap(), plan.topology);
        for v in &plan.vertex_roles["boundary"] {
            assert_eq!(mesh.vertices[v], plan.topology.vertices[v]);
        }
    }
    let bad = directional::Params {
        handles: vec![directional::DirectionalHandle {
            sample: s,
            motion: directional::Motion::Plane {
                normal: [0., 0., 1.],
                offset: [0.1, 0., 0.00001],
            },
        }],
        solver: params(),
    };
    assert!(directional::build(&mesh, &faces, &[], &bad).is_err());
}
#[test]
fn projected_oblique_depth_freedom_and_original_regularization() {
    let mesh = source();
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let s = sample(&mesh);
    let before = evaluate_samples(&mesh, std::slice::from_ref(&s)).unwrap()[0];
    let inv = 1. / 2f64.sqrt();
    let axis = [inv, 0., inv];
    let depth = [-inv, 0., inv];
    let target = std::array::from_fn(|k| (before[k] + axis[k] * 0.05 + depth[k] * 10.) as f32);
    let h = ProjectedHandle {
        sample: s.clone(),
        target,
        axes: vec![axis, [0., 1., 0.]],
    };
    let (plan, r) =
        build_projected_handles_with_report(&mesh, &faces, &[], &[h], &params()).unwrap();
    let after = evaluate_samples(&plan.topology, &[s]).unwrap()[0];
    let motion: [f64; 3] = std::array::from_fn(|k| after[k] - before[k]);
    assert!((0..3).map(|k| motion[k] * depth[k]).sum::<f64>().abs() < 1e-6);
    assert!(r.target_max_error < 0.02);
    assert!(r.objective < r.initial_objective);
}
#[test]
fn projected_bad_axes_and_directional_bad_source_reject() {
    let mut mesh = source();
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let s = sample(&mesh);
    let h = ProjectedHandle {
        sample: s.clone(),
        target: [0.; 3],
        axes: vec![[1., 0., 0.], [1., 0., 0.]],
    };
    assert!(build_projected_handles_with_report(&mesh, &faces, &[], &[h], &params()).is_err());
    mesh.vertices
        .remove(mesh.vertices.keys().next().copied().as_ref().unwrap());
    assert!(evaluate_sample_frames(&mesh, &[s]).is_err());
}

#[test]
fn frozen_normal_uses_addressed_refined_triangle_and_pins_survive() {
    let mesh = source();
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let s = sample(&mesh);
    let f = evaluate_sample_frames(&mesh, std::slice::from_ref(&s))
        .unwrap()
        .remove(0);
    let a: [f64; 3] = std::array::from_fn(|k| f.triangle[1][k] - f.triangle[0][k]);
    let b: [f64; 3] = std::array::from_fn(|k| f.triangle[2][k] - f.triangle[0][k]);
    let cross = [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    let length = cross.iter().map(|x| x * x).sum::<f64>().sqrt();
    assert_eq!(f.normal, cross.map(|x| x / length));
    assert!(f.normal[0].abs() + f.normal[1].abs() > 0.01);
    let pin = mesh
        .vertices
        .iter()
        .find(|(_, p)| p[0] == 1. && p[1] == 1.)
        .map(|(&v, _)| v)
        .unwrap();
    let settings = directional::Params {
        handles: vec![directional::DirectionalHandle {
            sample: s.clone(),
            motion: directional::Motion::Normal { distance: 0.025 },
        }],
        solver: params(),
    };
    let (plan, r) = directional::build_with_report(&mesh, &faces, &[pin], &settings).unwrap();
    assert_eq!(plan.topology.vertices[&pin], mesh.vertices[&pin]);
    let after = evaluate_samples(&plan.topology, &[s]).unwrap()[0];
    let target: [f64; 3] = std::array::from_fn(|k| f.point[k] + f.normal[k] * f64::from(0.025f32));
    let error = (0..3)
        .map(|k| (after[k] - target[k]).powi(2))
        .sum::<f64>()
        .sqrt();
    assert_eq!(error, r.authored_target_max_error);
}

#[test]
fn projected_single_free_vertex_matches_analytic_active_ball() {
    let mut text = String::new();
    for y in 0..3 {
        for x in 0..3 {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..2 {
        for x in 0..2 {
            let a = y * 3 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 4, a + 3));
        }
    }
    let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for f in mesh.faces.values_mut() {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    let center = mesh
        .vertices
        .iter()
        .find(|(_, p)| **p == [1., 1., 0.])
        .map(|(&v, _)| v)
        .unwrap();
    let (&face, f) = mesh
        .faces
        .iter()
        .find(|(_, f)| f.vertices.contains(&center))
        .unwrap();
    let sample = Sample {
        face,
        corner: f.vertices.iter().position(|v| *v == center).unwrap() as u32,
        triangle: 0,
        barycentric: [1., 0., 0.],
    };
    let before = evaluate_samples(&mesh, std::slice::from_ref(&sample)).unwrap()[0];
    let axis = [0.6, 0., 0.8];
    let target = std::array::from_fn(|k| (before[k] + 0.1 * axis[k]) as f32);
    let settings = Params {
        max_displacement: 0.04,
        max_error: 0.1,
        ..params()
    };
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let (plan, _) = build_projected_handles_with_report(
        &mesh,
        &faces,
        &[],
        &[ProjectedHandle {
            sample,
            target,
            axes: vec![axis, [0., 1., 0.]],
        }],
        &settings,
    )
    .unwrap();
    let movement: [f64; 3] = std::array::from_fn(|k| {
        f64::from(plan.topology.vertices[&center][k]) - f64::from(mesh.vertices[&center][k])
    });
    // The sole free coordinate has a spherical bound; the exact active solution
    // is radius times the measured axis, regardless of the stencil weight.
    for k in 0..3 {
        assert!((movement[k] - f64::from(settings.max_displacement) * axis[k]).abs() < 2e-7);
    }
}

#[test]
fn projected_unresolvable_scalar_conditioning_rejects() {
    let mesh = source();
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let s = sample(&mesh);
    let before = evaluate_samples(&mesh, std::slice::from_ref(&s)).unwrap()[0];
    let mut settings = params();
    settings.regularization = f32::MIN_POSITIVE;
    let h = ProjectedHandle {
        sample: s,
        target: [before[0] as f32 + 0.1, before[1] as f32, before[2] as f32],
        axes: vec![[0.6, 0., 0.8]],
    };
    assert!(build_projected_handles_with_report(&mesh, &faces, &[], &[h], &settings).is_err());
}

#[test]
fn directional_audits_f64_target_lost_by_f32_rounding() {
    let mesh = source();
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let s = sample(&mesh);
    let mut solver = params();
    solver.max_error = 1e-10;
    let settings = directional::Params {
        handles: vec![directional::DirectionalHandle {
            sample: s,
            motion: directional::Motion::Axis {
                direction: [1., 0., 0.],
                distance: 1e-8,
            },
        }],
        solver,
    };
    assert!(directional::build(&mesh, &faces, &[], &settings).is_err());
}
