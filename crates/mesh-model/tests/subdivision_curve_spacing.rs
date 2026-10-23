use mesh_model::{
    subdivision_contour_spacing as spacing, subdivision_curve_brush as brush,
    subdivision_surface as surface, *,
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
fn params() -> surface::Params {
    surface::Params {
        regularization: 0.01,
        iterations: 256,
        tolerance: 1e-5,
        max_displacement: 0.5,
        max_error: 0.02,
    }
}

fn samples(mesh: &PolyMesh) -> Vec<surface::Sample> {
    let face = *mesh
        .faces
        .iter()
        .find(|(_, f)| {
            f.vertices.iter().all(|v| {
                let p = mesh.vertices[v];
                p[0] >= 1. && p[0] <= 2. && p[1] >= 1. && p[1] <= 2.
            })
        })
        .unwrap()
        .0;
    [
        [0.8, 0.1, 0.1],
        [0.2, 0.7, 0.1],
        [0.1, 0.1, 0.8],
        [0.1, 0.7, 0.2],
    ]
    .map(|b| surface::Sample {
        face,
        corner: 0,
        triangle: 0,
        barycentric: b,
    })
    .to_vec()
}
#[test]
fn brush_profiles_masks_and_nonplanar_cage() {
    let mesh = source();
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let s = samples(&mesh);
    for mode in [
        brush::Mode::Inflate,
        brush::Mode::Flatten,
        brush::Mode::Pinch,
    ] {
        let p = brush::Params {
            curve: vec![
                brush::CurvePoint {
                    sample: s[0].clone(),
                    width: 1.,
                    depth: 0.02,
                    mask: 1.,
                },
                brush::CurvePoint {
                    sample: s[1].clone(),
                    width: 0.5,
                    depth: 0.01,
                    mask: 0.4,
                },
            ],
            samples: s.clone(),
            mode,
            solver: params(),
        };
        let pin = *mesh
            .vertices
            .iter()
            .find(|(_, v)| v[0] == 1. && v[1] == 1.)
            .unwrap()
            .0;
        let (plan, r) = brush::build_with_report(&mesh, &faces, &[pin], &p).unwrap();
        assert_eq!(plan.topology.vertices[&pin], mesh.vertices[&pin]);
        if p.mode == brush::Mode::Inflate {
            let original = surface::evaluate_sample_frames(&mesh, &s).unwrap();
            let actual = surface::evaluate_samples(&plan.topology, &s).unwrap();
            let movement: f64 = (0..3)
                .map(|k| (actual[0][k] - original[0].point[k]) * original[0].normal[k])
                .sum();
            assert!((0.001..0.04).contains(&movement));
        }
        assert!(r.affected_samples > 0);
        assert!(r.authored_target_max_error <= 0.02);
        assert_eq!(evaluate_reference(&plan).unwrap(), plan.topology);
        for v in &plan.vertex_roles["boundary"] {
            assert_eq!(mesh.vertices[v], plan.topology.vertices[v]);
        }
    }
    let p = brush::Params {
        curve: vec![
            brush::CurvePoint {
                sample: s[0].clone(),
                width: 1.,
                depth: 0.2,
                mask: 0.,
            },
            brush::CurvePoint {
                sample: s[1].clone(),
                width: 2.,
                depth: 0.1,
                mask: 0.,
            },
        ],
        samples: s,
        mode: brush::Mode::Inflate,
        solver: params(),
    };
    assert!(brush::build_with_report(&mesh, &faces, &[], &p).is_err());
}
#[test]
fn explicit_spacing_audits_and_invalid_gaps_are_atomic() {
    let mesh = source();
    let before = mesh.clone();
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let s = samples(&mesh);
    let points = surface::evaluate_samples(&mesh, &s).unwrap();
    let distance = |a: usize, b: usize| {
        points[a]
            .iter()
            .zip(points[b])
            .map(|(x, y)| (x - y).powi(2))
            .sum::<f64>()
            .sqrt()
    };
    let mut p = spacing::Params {
        pairs: vec![
            spacing::ContourPair {
                first: s[0].clone(),
                second: s[2].clone(),
                gap: distance(0, 2),
            },
            spacing::ContourPair {
                first: s[1].clone(),
                second: s[3].clone(),
                gap: distance(1, 3),
            },
        ],
        solver: params(),
    };
    let (plan, r) = spacing::build_with_report(&mesh, &faces, &[], &p).unwrap();
    assert_eq!(r.final_separations.len(), 2);
    let operation = Operation::SubdivisionContourSpacing {
        faces: faces.clone(),
        pins: vec![],
        params: Box::new(p.clone()),
    };
    assert_eq!(
        diagnostics::preflight(&mesh, &operation).status,
        diagnostics::PreflightStatus::Ready
    );
    assert!(r.midpoint_max_error < 0.02);
    assert_eq!(mesh.faces, plan.topology.faces);
    assert_eq!(mesh.edges, plan.topology.edges);
    p.pairs[1].gap = 0.;
    assert!(spacing::build(&mesh, &faces, &[], &p).is_err());
    assert_eq!(mesh, before);
    p.pairs[1].gap = 100.;
    assert!(spacing::build(&mesh, &faces, &[], &p).is_err());
    p.pairs[0].second = p.pairs[0].first.clone();
    assert!(spacing::build(&mesh, &faces, &[], &p).is_err());
}
#[test]
fn disconnected_and_repeated_curves_reject_without_mutation() {
    let mesh = source();
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let s = samples(&mesh);
    let point = |sample| brush::CurvePoint {
        sample,
        width: 1.,
        depth: 0.01,
        mask: 1.,
    };
    let mut p = brush::Params {
        curve: vec![point(s[0].clone()), point(s[0].clone())],
        samples: vec![s[0].clone()],
        mode: brush::Mode::Inflate,
        solver: params(),
    };
    assert!(brush::build(&mesh, &faces, &[], &p).is_err());
    p.curve[1].sample.face = *faces.last().unwrap();
    assert!(brush::build(&mesh, &faces, &[], &p).is_err());
    p.curve[1] = point(s[1].clone());
    p.curve[0].width = f64::MAX;
    assert!(brush::build(&mesh, &faces, &[], &p).is_err());
}
#[test]
fn brush_audits_authored_f64_before_f32_target_rounding() {
    let mesh = source();
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let mut s = samples(&mesh);
    s[0].barycentric = [1., 0., 0.];
    let mut solver = params();
    solver.max_error = 1e-14;
    let p = brush::Params {
        curve: vec![
            brush::CurvePoint {
                sample: s[0].clone(),
                width: 1.,
                depth: 1e-12,
                mask: 1.,
            },
            brush::CurvePoint {
                sample: s[1].clone(),
                width: 1.,
                depth: 1e-12,
                mask: 1.,
            },
        ],
        samples: vec![s[0].clone()],
        mode: brush::Mode::Inflate,
        solver,
    };
    let error = brush::build(&mesh, &faces, &[], &p).unwrap_err();
    assert!(error.to_string().contains("authored f64"), "{error}");
    let d = error.diagnostic();
    assert_eq!(d.code, diagnostics::DiagnosticCode::BoundExceeded);
    assert!(d.observed.unwrap() > f64::from(p.solver.max_error));
    let operation = Operation::SubdivisionCurveBrush {
        faces,
        pins: vec![],
        params: Box::new(p),
    };
    let before = mesh.clone();
    let report = diagnostics::preflight(&mesh, &operation);
    assert_eq!(report.status, diagnostics::PreflightStatus::Rejected);
    assert_eq!(report.diagnostics, vec![d]);
    assert_eq!(mesh, before);
}
