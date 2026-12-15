use mesh_model::{surface_asset_attachment::*, *};
fn target() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn controls() -> Controls {
    Controls {
        projection: conform::Projection::Directional {
            direction: [0., 0., -1.],
        },
        max_distance: 4.,
        normal_policy: conform::NormalPolicy::HitTriangle,
        ambiguity: conform::AmbiguityPolicy::Reject,
        anchor: [0.; 3],
        source_forward: [1., 0., 0.],
        source_up: [0., 0., 1.],
        target_forward: [1., 0., 0.],
        normal_offset: 0.25,
        roll: 0.,
    }
}
fn near(a: [f64; 3], b: [f64; 3]) {
    for i in 0..3 {
        assert!((a[i] - b[i]).abs() < 1e-12, "{a:?}!={b:?}");
    }
}
#[test]
fn selected_triangle_provenance_keeps_f64_origins_and_barycentric_order() {
    let m = target();
    let faces = m.faces.keys().copied().collect::<Vec<_>>();
    let origin = [0.2000000000009, 0.3, 3.];
    let c = controls();
    let h = inspect(&m, &faces, &[origin], &c).unwrap().remove(0);
    assert_eq!(h.origin, origin);
    near(h.contact.point, [origin[0], origin[1], 1.]);
    near(h.contact.normal, [0., 0., 1.]);
    let reconstructed = std::array::from_fn(|k| {
        h.contact_vertices
            .iter()
            .zip(h.contact.barycentric)
            .map(|(v, w)| f64::from(m.vertices[v][k]) * w)
            .sum()
    });
    near(reconstructed, h.contact.point);
    assert!(
        h.contact_vertices
            .iter()
            .all(|v| m.faces[&h.contact.face].vertices.contains(v))
    );
    assert!(
        h.normal_vertices
            .iter()
            .all(|v| m.faces[&h.contact.normal_face].vertices.contains(v))
    );
    near(h.translation, [origin[0], origin[1], 1.25]);
}
#[test]
fn anchor_base_target_frame_roll_and_nonorthogonal_source_up_compose_once() {
    let m = target();
    let faces = m.faces.keys().copied().collect::<Vec<_>>();
    let mut c = controls();
    c.anchor = [0.25, 0., 0.];
    c.source_forward = [1., 0., 1.];
    c.roll = std::f64::consts::FRAC_PI_2;
    let h = inspect(&m, &faces, &[[0.2, 0.3, 3.]], &c)
        .unwrap()
        .remove(0);
    near(h.rotation.map(|r| r[2]), [0., 0., 1.]);
    near(h.rotation.map(|r| r[0]), [0., 1., 0.]);
    let target = assembly::Frame {
        translation: [10., 2., 0.],
        rotation: [[0., -1., 0.], [1., 0., 0.], [0., 0., 1.]],
    };
    let base = ([0.25, 0., 0.], [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]);
    let f = frame(&h, base, &target, 1e-6).unwrap();
    for (a, b) in f.translation.into_iter().zip([9.7, 2.2, 1.25]) {
        assert!((f64::from(a) - b).abs() < 1e-6);
    }
    for (a, b) in f.rotation.map(|r| r[0]).into_iter().zip([-1., 0., 0.]) {
        assert!((f64::from(a) - b).abs() < 1e-6);
    }
    assert_eq!(f, frame(&h, base, &target, 1e-6).unwrap());
    assert!(frame(&h, base, &target, 0.).is_err());
}
#[test]
fn actual_misses_ambiguous_edges_and_frame_collapse_reject() {
    let m = target();
    let faces = m.faces.keys().copied().collect::<Vec<_>>();
    let c = controls();
    let miss = inspect(&m, &faces, &[[3., 0., 3.]], &c)
        .unwrap_err()
        .to_string();
    assert!(miss.contains("sample 0 missed"), "{miss}");
    let edge = inspect(&m, &faces, &[[1., 0.2, 3.]], &c)
        .unwrap_err()
        .to_string();
    assert!(edge.contains("ambig"), "{edge}");
    let canonical = Controls {
        ambiguity: conform::AmbiguityPolicy::Canonical,
        target_forward: [0., 1., 0.],
        ..c.clone()
    };
    assert!(
        inspect(&m, &faces, &[[1., 0.2, 3.]], &canonical).unwrap()[0]
            .contact
            .ambiguous
    );
    assert!(
        inspect(
            &m,
            &faces,
            &[[0.2, 0.3, 3.]],
            &Controls {
                target_forward: [0., 0., 1.],
                ..c.clone()
            }
        )
        .is_err()
    );
    assert!(
        inspect(
            &m,
            &faces,
            &[[0.2, 0.3, 3.]],
            &Controls {
                max_distance: 0.5,
                ..c.clone()
            }
        )
        .unwrap_err()
        .to_string()
        .contains("missed")
    );
}
#[test]
fn sample_and_triangle_budgets_preserve_input_and_guards() {
    let m = target();
    let before = m.clone();
    let faces = m.faces.keys().copied().collect::<Vec<_>>();
    let c = controls();
    assert!(inspect(&m, &faces, &[], &c).is_err());
    assert!(inspect(&m, &faces, &[[0.2, 0.3, 3.]; 17], &c).is_err());
    assert!(inspect(&m, &[], &[[0.2, 0.3, 3.]], &c).is_err());
    let big = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Game(game::GameOperation::Create {
                surface: game::Surface::Grid {
                    size: [4.; 2],
                    divisions: [33; 2],
                },
                origin: [0.; 3],
                material: 0,
            }),
        )
        .unwrap(),
    )
    .unwrap();
    let faces = big.faces.keys().copied().collect::<Vec<_>>();
    assert!(
        inspect(&big, &faces, &[[0.2, 0.3, 3.]], &c)
            .unwrap_err()
            .to_string()
            .contains("2048")
    );
    assert_eq!(m, before);
}
