//! Independent section-plane checks for bounded full-station open sweep axes.
use mesh_model::*;
use serde_json::json;
fn section() -> Profile {
    Profile {
        outer: ProfileShape::Rectangle {
            center: [0.; 2],
            size: [0.4, 0.2],
        },
        holes: vec![ProfileHole {
            name: "bore".into(),
            shape: ProfileShape::Rectangle {
                center: [0.; 2],
                size: [0.2, 0.1],
            },
        }],
    }
}
fn operation(axes: Option<Vec<[f32; 3]>>) -> Operation {
    Operation::OpenPathSweep {
        profile: section(),
        path: vec![[0., 0., 0.], [0., 0., 1.], [0., 0., 2.]],
        initial_up: [0., 1., 0.],
        twist_degrees: 0.,
        start_tangent: None,
        end_tangent: None,
        station_tangents: axes,
        material: 7,
    }
}
fn selected_source() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile { profile: section() }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn selected(source: &PolyMesh, axes: Option<Vec<[f32; 3]>>) -> Operation {
    Operation::Sweep {
        face: *source.faces.keys().next().unwrap(),
        path: vec![[0., 0., 0.], [0., 0., 1.], [0., 0., 2.]],
        initial_up: [0., 1., 0.],
        twist_degrees: 0.,
        start_tangent: None,
        end_tangent: None,
        station_tangents: axes,
    }
}
fn middle_error(mesh: &PolyMesh, axis: [f64; 3]) -> f64 {
    let points: Vec<_> = mesh
        .vertices
        .values()
        .filter(|p| p[2] > 0.5 && p[2] < 1.5)
        .collect();
    assert_eq!(points.len(), 8);
    points
        .into_iter()
        .map(|p| {
            (f64::from(p[0]) * axis[0]
                + f64::from(p[1]) * axis[1]
                + (f64::from(p[2]) - 1.) * axis[2])
                .abs()
        })
        .fold(0., f64::max)
}
#[test]
fn station_tangents_orient_interior_sections_in_both_open_planners() {
    let axes = vec![[0., 0., 1.], [0.25, 0., 1.], [0., 0., 1.]];
    for selected_mode in [false, true] {
        let source = if selected_mode {
            selected_source()
        } else {
            PolyMesh::default()
        };
        let make = |a| {
            if selected_mode {
                selected(&source, a)
            } else {
                operation(a)
            }
        };
        let baseline = plan(&source, &make(None)).unwrap();
        let old = evaluate_reference(&baseline).unwrap();
        let oriented = plan(&source, &make(Some(axes.clone()))).unwrap();
        let mesh = evaluate_reference(&oriented).unwrap();
        validate(&mesh).unwrap();
        assert!(middle_error(&old, [0.25, 0., 1.]) > 0.04);
        assert!(middle_error(&mesh, [0.25, 0., 1.]) < 2e-7);
        assert!(mesh.vertices.values().any(|p| p[2] > 1.01 && p[2] < 1.5));
        assert_eq!(oriented.output_roles, baseline.output_roles);
        for role in ["start_cap", "end_cap"] {
            let f = &mesh.faces[&oriented.output_roles[role][0]];
            assert_eq!(f.hole_names, vec!["bore"]);
            assert_eq!(f.hole_starts, vec![4]);
        }
        // Exactly the same topology, UV/cap fields, channels, material and flags.
        let mut restored = mesh;
        restored.vertices = old.vertices.clone();
        assert_eq!(restored, old);
    }
}
#[test]
fn station_tangents_omitted_wire_and_scalable_axes_preserve_legacy_recipes() {
    for selected_mode in [false, true] {
        let source = if selected_mode {
            selected_source()
        } else {
            PolyMesh::default()
        };
        let make = |a| {
            if selected_mode {
                selected(&source, a)
            } else {
                operation(a)
            }
        };
        let omitted = make(None);
        let mut value = serde_json::to_value(&omitted).unwrap();
        assert!(value["parameters"].get("station_tangents").is_none());
        let baseline = plan(&source, &omitted).unwrap();
        value["parameters"]["station_tangents"] = serde_json::Value::Null;
        let explicit: Operation = serde_json::from_value(value).unwrap();
        assert_eq!(plan(&source, &explicit).unwrap(), baseline);
        for scale in [1., f32::MAX, f32::from_bits(1)] {
            assert_eq!(
                plan(&source, &make(Some(vec![[0., 0., scale]; 3]))).unwrap(),
                baseline
            );
        }
    }
    let closed = json!({"kind":"closed_sweep","parameters":{"face":1,"path":[[0,0,0],[0,0,1],[1,0,1]],"initial_up":[0,1,0],"twist_degrees":0,"station_tangents":vec![[0,0,1];3]}});
    assert!(serde_json::from_value::<Operation>(closed).is_err());
}
#[test]
fn station_tangents_reject_bad_arrays_both_chords_and_endpoint_conflicts_atomically() {
    let source = PolyMesh::default();
    let before = source.clone();
    for axes in [
        vec![],
        vec![[0., 0., 1.]; 2],
        vec![[0., 0., 1.]; 4],
        vec![[0., 0., 1.]; 65],
        vec![[0.; 3]; 3],
        vec![[f32::NAN, 0., 1.]; 3],
        vec![[f32::INFINITY, 0., 1.]; 3],
        vec![[0., 0., -1.]; 3],
        vec![[1., 0., 0.]; 3],
        vec![[-100., 0., 1.], [100., 0., 1.], [-100., 0., 1.]],
    ] {
        assert!(plan(&source, &operation(Some(axes))).is_err());
        assert_eq!(source, before);
    }
    for end in [false, true] {
        let mut op = operation(Some(vec![[0., 0., 1.]; 3]));
        if let Operation::OpenPathSweep {
            start_tangent,
            end_tangent,
            ..
        } = &mut op
        {
            if end {
                *end_tangent = Some([0., 0., 1.]);
            } else {
                *start_tangent = Some([0., 0., 1.]);
            }
        }
        assert!(plan(&source, &op).is_err());
    }
    for middle in [[-2., 0., 1.], [-1., 0., 1.]] {
        let mut op = operation(Some(vec![[0., 0., 1.], middle, [1., 0., 1.]]));
        if let Operation::OpenPathSweep { path, .. } = &mut op {
            path[2] = [1., 0., 2.];
        }
        assert!(plan(&source, &op).is_err());
    }
    let mut degenerate = operation(Some(vec![[0., 1., 1e-8], [0., 0., 1.], [0., 0., 1.]]));
    if let Operation::OpenPathSweep { initial_up, .. } = &mut degenerate {
        *initial_up = [0., 1., 0.];
    }
    assert!(plan(&source, &degenerate).is_err());
}
