use mesh_model::{
    subdivision_form::*,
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
        .position(|v| mesh.vertices[v] == [2., 2., 0.])
        .unwrap();
    Sample {
        face,
        corner: corner as u32,
        triangle: 0,
        barycentric: [0.2, 0.3, 0.5],
    }
}
fn frame_params(mesh: &PolyMesh) -> FrameFitParams {
    FrameFitParams {
        frames: vec![Frame {
            sample: sample(mesh),
            normal: [0.05, 0., 1.],
            tangent: Some([-1., 0., 0.05]),
            center: None,
        }],
        max_angle_radians: 0.1,
        solver: solver(),
    }
}
fn norm(p: [f64; 3]) -> f64 {
    p.iter().map(|x| x * x).sum::<f64>().sqrt()
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}
#[test]
fn frame_rotates_triangle_and_audits_geometric_frame_independently() {
    let mesh = source();
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let p = frame_params(&mesh);
    let (plan, report) = build_frame_fit_with_report(&mesh, &faces, &[], &p).unwrap();
    let mut addresses = vec![];
    for k in 0..3 {
        let mut s = p.frames[0].sample.clone();
        s.barycentric = [0.; 3];
        s.barycentric[k] = 1.;
        addresses.push(s);
    }
    let tri = surface::evaluate_samples(&plan.topology, &addresses).unwrap();
    let n = cross(sub(tri[1], tri[0]), sub(tri[2], tri[0]));
    let n = n.map(|x| x / norm(n));
    let target = p.frames[0].normal;
    let target = target.map(|x| x / norm(target));
    let angle = norm(cross(n, target)).atan2(n.iter().zip(target).map(|(a, b)| a * b).sum());
    assert!((angle - report.normal_max_angle_radians).abs() < 1e-15);
    assert!(angle < 0.05);
    assert!(report.corner_target_max_error < 0.03);
    assert_eq!(plan.topology.faces, mesh.faces);
    assert_eq!(plan.topology.edges, mesh.edges);
    assert_eq!(plan.topology.game_attributes, mesh.game_attributes);
    for v in &plan.vertex_roles["boundary"] {
        assert_eq!(plan.topology.vertices[v], mesh.vertices[v]);
    }
    assert_eq!(evaluate_reference(&plan).unwrap(), plan.topology);
}
fn view_params(mesh: &PolyMesh) -> ViewContourFitParams {
    let q = std::f64::consts::FRAC_1_SQRT_2;
    let s = sample(mesh);
    let position = surface::evaluate_samples(mesh, std::slice::from_ref(&s)).unwrap()[0];
    let x = (position[0] + position[2]) * q;
    let y = position[1];
    ViewContourFitParams {
        view: OrthographicView {
            origin: [0.; 3],
            right: [q, 0., q],
            up: [0., 1., 0.],
        },
        points: vec![[x + 0.04, y], [x + 1., y]],
        closed: false,
        samples: vec![ViewCorrespondence { sample: s, at: 0. }],
        max_depth_displacement: 1e-6,
        solver: solver(),
    }
}
#[test]
fn oblique_view_solves_only_projection_and_reports_actual_depth() {
    let mesh = source();
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let p = view_params(&mesh);
    let (plan, r) = build_view_contour_fit_with_report(&mesh, &faces, &[], &p).unwrap();
    let s = &p.samples[0].sample;
    let actual = surface::evaluate_samples(&plan.topology, std::slice::from_ref(s)).unwrap()[0];
    let projected_x = actual[0] * p.view.right[0] + actual[2] * p.view.right[2];
    let error = (projected_x - p.points[0][0]).hypot(actual[1] - p.points[0][1]);
    assert_eq!(error, r.projected_target_max_error);
    assert_eq!(error, r.projected_target_rms_error);
    assert!(error < 0.01);
    assert!(r.max_depth_displacement <= p.max_depth_displacement);
    let depth = [-p.view.right[2], 0., p.view.right[0]];
    let cage_max = mesh
        .vertices
        .iter()
        .map(|(id, before)| {
            let after = plan.topology.vertices[id];
            (0..3)
                .map(|k| (f64::from(after[k]) - f64::from(before[k])) * depth[k])
                .sum::<f64>()
                .abs()
        })
        .fold(0., f64::max);
    assert!(r.max_depth_displacement >= cage_max);
    assert_eq!(plan.topology.faces, mesh.faces);
    assert_eq!(plan.topology.edges, mesh.edges);
    assert!(r.max_depth_displacement > 0.);
    let mut tighter = p.clone();
    tighter.max_depth_displacement = r.max_depth_displacement * 0.5;
    let error = build_view_contour_fit(&mesh, &faces, &[], &tighter)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("view depth displacement exceeds max_depth_displacement"),
        "{error}"
    );
}
#[test]
fn frame_and_view_reject_malformed_and_independent_bounds() {
    let mesh = source();
    let saved = mesh.clone();
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let mut p = frame_params(&mesh);
    p.max_angle_radians = 1e-12;
    assert!(build_frame_fit(&mesh, &faces, &[], &p).is_err());
    p = frame_params(&mesh);
    p.frames[0].normal = [0.; 3];
    assert!(build_frame_fit(&mesh, &faces, &[], &p).is_err());
    p = frame_params(&mesh);
    p.frames[0].tangent = Some(p.frames[0].normal);
    assert!(build_frame_fit(&mesh, &faces, &[], &p).is_err());
    p = frame_params(&mesh);
    p.frames[0].normal = [0., 0., 1.];
    p.frames[0].tangent = Some([1., 0., 1.]);
    assert!(build_frame_fit(&mesh, &faces, &[], &p).is_err());
    p = frame_params(&mesh);
    p.frames[0].normal = [0., 0., -1.];
    p.frames[0].tangent = None;
    assert!(build_frame_fit(&mesh, &faces, &[], &p).is_err());
    p = frame_params(&mesh);
    p.frames[0].sample.barycentric = [0.; 3];
    assert!(build_frame_fit(&mesh, &faces, &[], &p).is_err());
    p = frame_params(&mesh);
    let mut conflict = p.frames[0].clone();
    conflict.center = Some([4., 4., 0.]);
    p.frames.push(conflict);
    assert!(build_frame_fit(&mesh, &faces, &[], &p).is_err());
    let mut v = view_params(&mesh);
    v.view.right = [1., 1., 0.];
    assert!(build_view_contour_fit(&mesh, &faces, &[], &v).is_err());
    v = view_params(&mesh);
    v.samples[0].at = f64::NAN;
    assert!(build_view_contour_fit(&mesh, &faces, &[], &v).is_err());
    v = view_params(&mesh);
    v.points[1] = v.points[0];
    assert!(build_view_contour_fit(&mesh, &faces, &[], &v).is_err());
    v = view_params(&mesh);
    v.solver.max_error = 1e-8;
    assert!(build_view_contour_fit(&mesh, &faces, &[], &v).is_err());
    assert_eq!(mesh, saved);
}
#[test]
fn equivalent_shared_frames_deduplicate_and_source_precision_is_checked() {
    let mesh = source();
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let mut p = frame_params(&mesh);
    p.frames.push(p.frames[0].clone());
    let (_, r) = build_frame_fit_with_report(&mesh, &faces, &[], &p).unwrap();
    assert_eq!(r.solver.handles, 3);
    let mut broken = mesh.clone();
    broken
        .vertices
        .remove(&broken.faces[&p.frames[0].sample.face].vertices[0]);
    assert!(build_frame_fit(&broken, &faces, &[], &p).is_err());
    let mut shifted = mesh.clone();
    for v in shifted.vertices.values_mut() {
        v[0] += 1e7;
    }
    assert!(build_frame_fit(&shifted, &faces, &[], &p).is_err());
}

#[test]
fn deduplication_never_hides_secondary_exact_corner_error() {
    let mesh = source();
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let mut p = frame_params(&mesh);
    p.frames[0].normal = [0., 0., 1.];
    p.frames[0].tangent = None;
    let mut secondary = p.frames[0].clone();
    secondary.normal = [1e-10, 0., 1.];
    p.frames.push(secondary);
    p.solver.max_error = 1e-12;
    let error = build_frame_fit(&mesh, &faces, &[], &p)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("position error exceeds max_error"),
        "{error}"
    );
}
#[test]
fn distant_view_operands_reject_before_cancelling_lift() {
    let mesh = source();
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let mut p = view_params(&mesh);
    p.view.origin = [1e20, 0., 0.];
    p.points = vec![[-1e20, 1.], [-1e20 + 1e10, 1.]];
    let error = build_view_contour_fit(&mesh, &faces, &[], &p)
        .unwrap_err()
        .to_string();
    assert!(error.contains("source feature conditioning"), "{error}");
}

#[test]
fn frame_direction_normalization_and_triangle_orientation_are_scale_independent() {
    let mut mesh = source();
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let mut p = frame_params(&mesh);
    for point in mesh.vertices.values_mut() {
        for coordinate in point {
            *coordinate *= 1e-6;
        }
    }
    p.solver.max_displacement *= 1e-6;
    p.solver.max_error *= 1e-6;
    p.frames[0].normal = p.frames[0].normal.map(|v| v * 1e-200);
    p.frames[0].tangent = p.frames[0].tangent.map(|t| t.map(|v| v * 1e200));
    let (_, report) = build_frame_fit_with_report(&mesh, &faces, &[], &p).unwrap();
    assert!(report.normal_max_angle_radians < p.max_angle_radians);
    assert!(report.corner_target_max_error <= f64::from(p.solver.max_error));
}

#[test]
fn tangent_audit_retains_original_authored_tolerance_residue() {
    let mesh = source();
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let mut p = frame_params(&mesh);
    p.frames[0].normal = [0., 0., 1.];
    p.frames[0].tangent = Some([-1., 0., 5e-11]);
    p.max_angle_radians = 1e-12;
    let error = build_frame_fit(&mesh, &faces, &[], &p)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("angular error exceeds max_angle_radians"),
        "{error}"
    );
}
