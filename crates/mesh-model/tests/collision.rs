use mesh_model::{collision::*, *};
fn part(name: &str, size: [f32; 3], origin: [f32; 3]) -> Part {
    Part {
        name: name.into(),
        shape: Shape::Box { size },
        frame: assembly::Frame {
            translation: origin,
            ..Default::default()
        },
    }
}
#[test]
fn compound_preserves_doorway_and_named_ray_hits() {
    let spec = Spec {
        parts: vec![
            part("left", [1., 4., 1.], [-1.5, 2., 0.]),
            part("right", [1., 4., 1.], [1.5, 2., 0.]),
            part("header", [2., 1., 1.], [0., 3.5, 0.]),
        ],
    };
    let out = build(&spec).unwrap();
    assert!(!contains(&out, [0., 1., 0.]).unwrap());
    assert!(contains(&out, [-1.5, 1., 0.]).unwrap());
    assert!(contains(&out, [0., 3.5, 0.]).unwrap());
    assert!(
        ray_cast(&out, [0., 1., -3.], [0., 0., 1.])
            .unwrap()
            .is_none()
    );
    assert_eq!(
        ray_cast(&out, [-1.5, 1., -3.], [0., 0., 1.])
            .unwrap()
            .unwrap()
            .part,
        "left"
    );
    assert_eq!(out.bounds.min, [-2., 0., -0.5]);
    assert_eq!(out.bounds.max, [2., 4., 0.5]);
}
#[test]
fn hull_is_true_tetrahedron_and_handles_coplanar_interior_points() {
    let points = vec![
        [0., 0., 0.],
        [2., 0., 0.],
        [0., 2., 0.],
        [0., 0., 2.],
        [0.5, 0.5, 0.],
        [0.2, 0.2, 0.2],
    ];
    let mesh = hull(&points).unwrap();
    assert_eq!(mesh.faces.len(), 4);
    assert_eq!(mesh.vertices.len(), 4);
    validate(&mesh).unwrap();
    let out = build(&Spec {
        parts: vec![Part {
            name: "hull".into(),
            shape: Shape::ConvexHull { points },
            frame: Default::default(),
        }],
    })
    .unwrap();
    assert!(contains(&out, [0.1; 3]).unwrap());
    assert!(!contains(&out, [1.5; 3]).unwrap());
    let cube = (0..8)
        .map(|i| [(i & 1) as f32, ((i >> 1) & 1) as f32, ((i >> 2) & 1) as f32])
        .collect::<Vec<_>>();
    let mesh = hull(&cube).unwrap();
    assert_eq!(mesh.faces.len(), 6);
    assert!(mesh.faces.values().all(|f| f.vertices.len() == 4));
}
#[test]
fn malformed_frames_dimensions_and_degenerate_hulls_reject() {
    let mut p = part("box", [1.; 3], [0.; 3]);
    p.frame.rotation[0][0] = 2.;
    assert!(
        build(&Spec {
            parts: vec![p.clone()]
        })
        .is_err()
    );
    p.frame.rotation[0][0] = -1.;
    assert!(build(&Spec { parts: vec![p] }).is_err());
    assert!(
        build(&Spec {
            parts: vec![part("bad", [0., 1., 1.], [0.; 3])]
        })
        .is_err()
    );
    assert!(hull(&[[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [1., 1., 0.]]).is_err());
    assert!(hull(&[[0., 0., 0.]; 65]).is_err());
}
#[test]
fn curved_proxies_and_rotated_frame_have_valid_closed_meshes() {
    for shape in [
        Shape::Sphere {
            radius: 1.,
            segments: 12,
            rings: 6,
        },
        Shape::Capsule {
            radius: 0.5,
            cylinder_height: 2.,
            segments: 12,
            rings: 4,
        },
    ] {
        let out = build(&Spec {
            parts: vec![Part {
                name: "curved".into(),
                shape,
                frame: assembly::Frame {
                    translation: [3., 1., 2.],
                    rotation: [[0., 1., 0.], [-1., 0., 0.], [0., 0., 1.]],
                },
            }],
        })
        .unwrap();
        assert!(contains(&out, [3., 1., 2.]).unwrap());
        assert!(!contains(&out, [9., 1., 2.]).unwrap());
        validate(&out.parts[0].mesh).unwrap();
    }
}

#[test]
fn deserialized_outputs_must_remain_closed_convex_solids() {
    let out = build(&Spec {
        parts: vec![part("box", [2.; 3], [0.; 3])],
    })
    .unwrap();
    let roundtrip: Output = serde_json::from_str(&serde_json::to_string(&out).unwrap()).unwrap();
    validate_output(&roundtrip).unwrap();
    assert!(contains(&roundtrip, [0.; 3]).unwrap());
    let mut bad = out.clone();
    bad.parts[0].mesh = PolyMesh::default();
    assert!(contains(&bad, [0.; 3]).is_err());
    assert!(ray_cast(&bad, [0.; 3], [1., 0., 0.]).is_err());
    let mut bad = out.clone();
    bad.parts[0].bounds.min[0] = -100.;
    assert!(validate_output(&bad).is_err());
    let mut bad = out.clone();
    bad.parts[0].mesh.faces.pop_first();
    assert!(validate_output(&bad).is_err());
    let mut bad = out.clone();
    for f in bad.parts[0].mesh.faces.values_mut() {
        f.vertices.reverse();
        f.corner_uvs.reverse();
    }
    assert!(validate_output(&bad).is_err());
    assert!(ray_cast(&out, [0.; 3], [0.; 3]).is_err());
    assert!(ray_cast(&out, [f64::NAN, 0., 0.], [1., 0., 0.]).is_err());
}
#[test]
fn hull_audits_extremes_duplicates_and_interior_points() {
    let mut points = (0..8)
        .map(|i| {
            [
                (i & 1) as f32 * 2. - 1.,
                ((i >> 1) & 1) as f32 * 2. - 1.,
                ((i >> 2) & 1) as f32 * 2. - 1.,
            ]
        })
        .collect::<Vec<_>>();
    points.extend([[0.; 3], [1.; 3], [1., 0., 0.], [1., 1., 0.]]);
    let m = hull(&points).unwrap();
    assert_eq!(m.faces.len(), 6);
    assert_eq!(m.vertices.len(), 8);
    let reversed = points.iter().copied().rev().collect::<Vec<_>>();
    let h = hull(&reversed).unwrap();
    assert_eq!(h.faces.len(), 6);
    let mut tiny = points.clone();
    for p in &mut tiny {
        for v in p {
            *v *= 1e-3;
        }
    }
    assert!(hull(&tiny).is_ok());
    let thin = vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1e-8]];
    assert!(hull(&thin).is_err());
}
