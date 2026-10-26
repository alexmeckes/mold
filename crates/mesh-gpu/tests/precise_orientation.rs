//! Independently authored quadratic CC1 patch and actual Metal execution.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{
    precise::{
        self, PreciseMeshV1,
        reconstruction::{FrameMode, Params},
    },
    *,
};

fn unit(p: [f64; 3]) -> [f64; 3] {
    let length = p.iter().map(|x| x * x).sum::<f64>().sqrt();
    p.map(|x| x / length)
}
fn fixture() -> (PreciseMeshV1, Vec<FaceId>, Params) {
    let mut text = String::new();
    for y in -4..=4 {
        for x in -4..=4 {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..8 {
        for x in 0..8 {
            let a = y * 9 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 10, a + 9));
        }
    }
    let mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    let mut source = PreciseMeshV1::from(&mesh);
    for p in source.vertices.values_mut() {
        p[2] = 0.01 * (p[0] * p[0] + p[1] * p[1]);
    }
    for f in source.faces.values_mut() {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    let sample = subdivision_surface::Sample {
        face: faces[3 * 8 + 3],
        corner: 0,
        triangle: 0,
        barycentric: [0., 0., 1.],
    };
    // On an interior regular quadratic grid CC1 evaluates z=a*(x²+y²+1/2).
    // The target has a different curvature. Its triangle spans therefore differ
    // from the source, while its finite normal/tangent/center are literal secants.
    let curvature = 0.014;
    let center = [-0.5, -0.5, curvature];
    let normal = unit([1.5 * curvature, 1.5 * curvature, 1.]);
    let tangent = unit([1., 0., -1.5 * curvature]);
    let params = Params {
        constraints: subdivision_constraint::JointFitParams {
            positions: vec![subdivision_constraint::Position {
                sample: sample.clone(),
                target: center,
            }],
            frames: vec![subdivision_form::Frame {
                sample,
                normal,
                tangent: Some(tangent),
                center: Some(center),
            }],
            views: vec![],
            max_angle_radians: 0.002,
            solver: subdivision_surface::Params {
                regularization: 0.001,
                iterations: 256,
                tolerance: 1e-5,
                max_displacement: 0.1,
                max_error: 0.001,
            },
        },
        bending_weight: 0.,
        frame_mode: FrameMode::Orientation,
    };
    (source, faces, params)
}
#[test]
fn actual_metal_curved_orientation_changes_curvature_and_preserves_fixed_controls() {
    let context = GpuContext::new().unwrap();
    assert_eq!(context.adapter_info().backend, wgpu::Backend::Metal);
    eprintln!("orientation actual adapter: {:?}", context.adapter_info());
    let executor = GpuModelExecutor::new(&context).unwrap();
    let (source, faces, params) = fixture();
    let sample = params.constraints.frames[0].sample.clone();
    let before =
        precise::fairing::evaluate_samples(&source, std::slice::from_ref(&sample)).unwrap()[0];
    assert!((before[2] - 0.01).abs() < 1e-15);
    assert_ne!(
        before[2].to_bits(),
        params.constraints.positions[0].target[2].to_bits()
    );
    let (plan, report) =
        precise::reconstruction::build_with_report(&source, &faces, &[], &params).unwrap();
    assert!(report.fit.solver.max_displacement > 0.);
    assert!(report.fit.normal_max_angle_radians <= params.constraints.max_angle_radians);
    assert!(report.fit.tangent_max_angle_radians <= params.constraints.max_angle_radians);
    let expected = precise::execute_reference(&plan).unwrap();
    let (actual, _) = executor
        .execute_precise_with_stats(&context, &plan)
        .unwrap();
    assert_eq!(
        serde_json::to_vec(&actual).unwrap(),
        serde_json::to_vec(&expected).unwrap()
    );
    let measured = precise::fairing::evaluate_samples(&actual, &[sample]).unwrap()[0];
    let target = params.constraints.positions[0].target;
    assert!(
        measured
            .iter()
            .zip(target)
            .map(|(a, b)| (a - b).powi(2))
            .sum::<f64>()
            .sqrt()
            <= f64::from(params.constraints.solver.max_error)
    );
    for v in &plan.vertex_roles["boundary"] {
        assert_eq!(
            actual.vertices[v].map(f64::to_bits),
            source.vertices[v].map(f64::to_bits)
        );
    }
    assert_eq!(actual.faces, source.faces);
    assert_eq!(actual.edges, source.edges);
    assert_eq!(actual.game_attributes, source.game_attributes);
}

#[test]
fn curved_orientation_strict_motion_bound_rejects_without_changing_source() {
    let (source, faces, mut params) = fixture();
    let before = serde_json::to_vec(&source).unwrap();
    params.constraints.solver.max_displacement = 1e-9;
    params.constraints.solver.max_error = 1e-6;
    // The center must rise by .004, while every control and thus its affine
    // finite sample is bounded to 1e-9. No source span requirement is involved.
    assert!(precise::reconstruction::build_with_report(&source, &faces, &[], &params).is_err());
    assert_eq!(serde_json::to_vec(&source).unwrap(), before);
}
