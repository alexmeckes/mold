//! Independent annular socket-plane checks for opt-in sampled-path sweep frames.
use mesh_model::*;

fn profile() -> Profile {
    let circle = |radius| ProfileShape::Circle {
        center: [0.; 2],
        radius,
        segments: 16,
    };
    Profile {
        outer: circle(0.1),
        holes: vec![ProfileHole {
            name: "bore".into(),
            shape: circle(0.07),
        }],
    }
}
fn path() -> Vec<[f32; 3]> {
    (0..=12)
        .map(|index| {
            let angle = index as f64 * std::f64::consts::FRAC_PI_2 / 12.;
            if index == 0 {
                [0.5, 0., 0.]
            } else if index == 12 {
                [0., 0.5, 0.]
            } else {
                [(0.5 * angle.cos()) as f32, (0.5 * angle.sin()) as f32, 0.]
            }
        })
        .collect()
}
fn operation(start_tangent: Option<[f32; 3]>, end_tangent: Option<[f32; 3]>) -> Operation {
    Operation::OpenPathSweep {
        profile: profile(),
        path: path(),
        initial_up: [0., 0., 1.],
        twist_degrees: 0.,
        station_tangents: None,
        start_tangent,
        end_tangent,
        material: 7,
    }
}
fn cap_points(plan: &OperationPlan, mesh: &PolyMesh, role: &str) -> Vec<[f32; 3]> {
    let face = &mesh.faces[&plan.output_roles[role][0]];
    assert_eq!(face.hole_names, vec!["bore"]);
    assert_eq!(face.hole_starts, vec![16]);
    face.vertices
        .iter()
        .map(|vertex| mesh.vertices[vertex])
        .collect()
}
fn plane_error(points: &[[f32; 3]], endpoint: usize) -> f64 {
    points
        .iter()
        .map(|point| f64::from(point[if endpoint == 0 { 1 } else { 0 }]).abs())
        .fold(0., f64::max)
}
#[test]
fn arc_socket_caps_follow_each_independent_authored_endpoint_axis() {
    let source = PolyMesh::default();
    let baseline = plan(&source, &operation(None, None)).unwrap();
    let mesh = evaluate_reference(&baseline).unwrap();
    let original = [
        cap_points(&baseline, &mesh, "start_cap"),
        cap_points(&baseline, &mesh, "end_cap"),
    ];
    assert!(
        original
            .iter()
            .enumerate()
            .all(|(index, points)| plane_error(points, index) > 0.0065)
    );
    for (start, end) in [(true, false), (false, true), (true, true)] {
        let planned = plan(
            &source,
            &operation(start.then_some([0., 1., 0.]), end.then_some([-1., 0., 0.])),
        )
        .unwrap();
        let mesh = evaluate_reference(&planned).unwrap();
        validate(&mesh).unwrap();
        assert_eq!(planned.output_roles, baseline.output_roles);
        for (index, (role, specified)) in [("start_cap", start), ("end_cap", end)]
            .into_iter()
            .enumerate()
        {
            let points = cap_points(&planned, &mesh, role);
            if specified {
                assert!(plane_error(&points, index) < 2e-7);
                let center = if index == 0 {
                    [0.5, 0., 0.]
                } else {
                    [0., 0.5, 0.]
                };
                for (corner, point) in points.iter().enumerate() {
                    let radius = point
                        .iter()
                        .zip(center)
                        .map(|(value, origin)| (f64::from(*value) - origin).powi(2))
                        .sum::<f64>()
                        .sqrt();
                    let expected = if corner < 16 { 0.1 } else { 0.07 };
                    assert!((radius - expected).abs() < 2e-7);
                }
            } else {
                assert_eq!(points, original[index]);
            }
        }
    }
}
#[test]
fn omitted_endpoint_axes_preserve_wire_shape_and_both_shared_planning_paths() {
    let source = PolyMesh::default();
    let operation = operation(None, None);
    let serialized = serde_json::to_value(&operation).unwrap();
    assert!(serialized["parameters"].get("start_tangent").is_none());
    assert!(serialized["parameters"].get("end_tangent").is_none());
    let legacy: Operation = serde_json::from_value(serialized.clone()).unwrap();
    assert_eq!(
        plan(&source, &operation).unwrap(),
        plan(&source, &legacy).unwrap()
    );
    let section = evaluate_reference(
        &plan(
            &source,
            &Operation::Primitive(Primitive::Profile { profile: profile() }),
        )
        .unwrap(),
    )
    .unwrap();
    let mut request = serde_json::json!({
        "kind": "sweep",
        "parameters": {
            "face": section.faces.keys().next().unwrap(),
            "path": path(),
            "initial_up": [0, 0, 1],
            "twist_degrees": 0
        }
    });
    let legacy: Operation = serde_json::from_value(request.clone()).unwrap();
    request["parameters"]["start_tangent"] = serde_json::Value::Null;
    request["parameters"]["end_tangent"] = serde_json::Value::Null;
    let explicit: Operation = serde_json::from_value(request.clone()).unwrap();
    assert_eq!(
        plan(&section, &legacy).unwrap(),
        plan(&section, &explicit).unwrap()
    );
    request["parameters"]["start_tangent"] = serde_json::json!([0, 1, 0]);
    request["parameters"]["end_tangent"] = serde_json::json!([-1, 0, 0]);
    let oriented: Operation = serde_json::from_value(request).unwrap();
    let planned = plan(&section, &oriented).unwrap();
    let mesh = evaluate_reference(&planned).unwrap();
    assert!(plane_error(&cap_points(&planned, &mesh, "start_cap"), 0) < 2e-7);
    assert!(plane_error(&cap_points(&planned, &mesh, "end_cap"), 1) < 2e-7);
}
#[test]
fn invalid_endpoint_axes_and_degenerate_projected_up_reject() {
    let source = PolyMesh::default();
    for axis in [
        [0.; 3],
        [0., -1., 0.],
        [1., 0., 0.],
        [f32::NAN, 1., 0.],
        [0., f32::INFINITY, 0.],
    ] {
        assert!(
            plan(&source, &operation(Some(axis), None)).is_err(),
            "{axis:?}"
        );
    }
    for axis in [[0.; 3], [1., 0., 0.], [0., 0., 1.], [f32::INFINITY, 0., 0.]] {
        assert!(
            plan(&source, &operation(None, Some(axis))).is_err(),
            "{axis:?}"
        );
    }
    // A valid forward axis still cannot choose the same initial up direction.
    let mut degenerate = operation(Some([0., 1., 0.]), None);
    if let Operation::OpenPathSweep { initial_up, .. } = &mut degenerate {
        *initial_up = [0., 1., 0.];
    }
    assert!(plan(&source, &degenerate).is_err());
    // Axis magnitude is immaterial, including finite subnormal and maximum scales.
    for magnitude in [f32::from_bits(1), f32::MAX] {
        assert!(
            plan(
                &source,
                &operation(Some([0., magnitude, 0.]), Some([-magnitude, 0., 0.]))
            )
            .is_ok()
        );
    }
}
