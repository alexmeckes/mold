//! Actual configured GPU recipe execution, compared with reference construction.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{
    subdivision_constraint as constraint, subdivision_contour_spacing as spacing,
    subdivision_curve_brush as brush, subdivision_surface as surface, *,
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
            p[2] = 0.25;
        }
    }
    for f in mesh.faces.values_mut() {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        f.material = 7;
        f.corner_uvs = vec![[0.1, 0.2], [0.8, 0.2], [0.8, 0.9], [0.1, 0.9]];
    }
    let edge = mesh.edges.values_mut().next().unwrap();
    edge.seam = true;
    edge.crease = 0.2;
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
fn all_four_constrained_form_recipes_match_actual_gpu() {
    let mesh = source();
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let s = samples(&mesh);
    let points = surface::evaluate_samples(&mesh, &s).unwrap();
    let mut solver = params();
    solver.tolerance = 0.001;
    let joint = constraint::JointFitParams {
        positions: vec![constraint::Position {
            sample: s[0].clone(),
            target: [points[0][0], points[0][1], points[0][2] + 0.02],
        }],
        frames: vec![],
        views: vec![],
        max_angle_radians: 0.1,
        solver: solver.clone(),
    };
    let (joint_plan, joint_report) =
        constraint::build_joint_fit_with_report(&mesh, &faces, &[], &joint).unwrap();
    assert!(joint_report.position_max_error <= 0.02);
    let mut fair_constraints = joint.clone();
    fair_constraints.positions[0].target = points[0];
    fair_constraints.solver.max_error = 0.08;
    fair_constraints.solver.regularization = 0.0001;
    let (fair_plan, fair_report) = constraint::build_constrained_fair_with_report(
        &mesh,
        &faces,
        &[],
        &constraint::FairParams {
            constraints: fair_constraints,
            bending_weight: 1.,
            min_bending_reduction: 0.,
        },
    )
    .unwrap();
    assert!(fair_report.bending < fair_report.initial_bending);
    let (brush_plan, brush_report) = brush::build_with_report(
        &mesh,
        &faces,
        &[],
        &brush::Params {
            curve: vec![
                brush::CurvePoint {
                    sample: s[0].clone(),
                    width: 1.,
                    depth: 0.02,
                    mask: 1.,
                },
                brush::CurvePoint {
                    sample: s[1].clone(),
                    width: 0.6,
                    depth: 0.01,
                    mask: 0.5,
                },
            ],
            samples: s.clone(),
            mode: brush::Mode::Inflate,
            solver: solver.clone(),
        },
    )
    .unwrap();
    assert!(brush_report.affected_samples > 0);
    let distance = |a: usize, b: usize| {
        points[a]
            .iter()
            .zip(points[b])
            .map(|(x, y)| (x - y).powi(2))
            .sum::<f64>()
            .sqrt()
    };
    let (spacing_plan, spacing_report) = spacing::build_with_report(
        &mesh,
        &faces,
        &[],
        &spacing::Params {
            pairs: vec![
                spacing::ContourPair {
                    first: s[0].clone(),
                    second: s[2].clone(),
                    gap: distance(0, 2) + 0.005,
                },
                spacing::ContourPair {
                    first: s[1].clone(),
                    second: s[3].clone(),
                    gap: distance(1, 3) + 0.005,
                },
            ],
            solver,
        },
    )
    .unwrap();
    assert!(spacing_report.gap_max_error <= 0.02);
    let context = GpuContext::new().unwrap();
    eprintln!(
        "constrained form actual adapter: {:?}",
        context.adapter_info()
    );
    let executor = GpuModelExecutor::new(&context).unwrap();
    for plan in [joint_plan, fair_plan, brush_plan, spacing_plan] {
        let expected = evaluate_reference(&plan).unwrap();
        let actual = executor
            .evaluate(&context, &plan)
            .unwrap()
            .finish(&context)
            .unwrap();
        assert_eq!(actual.mesh(), &expected);
        validate(actual.mesh()).unwrap();
        assert_eq!(expected.faces, mesh.faces);
        assert_eq!(expected.edges, mesh.edges);
        assert_eq!(expected.game_attributes, mesh.game_attributes);
        assert_ne!(expected.vertices, mesh.vertices);
        for v in &plan.vertex_roles["boundary"] {
            assert_eq!(expected.vertices[v], mesh.vertices[v]);
        }
    }
}
