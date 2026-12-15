use mesh_model::*;
fn profile(holes: bool) -> PolyMesh {
    let profile = Profile {
        outer: ProfileShape::Rectangle {
            center: [0.; 2],
            size: [2., 2.],
        },
        holes: if holes {
            vec![ProfileHole {
                name: "bore".into(),
                shape: ProfileShape::Rectangle {
                    center: [0.; 2],
                    size: [1., 1.],
                },
            }]
        } else {
            vec![]
        },
    };
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile { profile }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn op(m: &PolyMesh, path: Vec<[f32; 3]>, twist: f32) -> Operation {
    Operation::Sweep {
        station_tangents: None,
        start_tangent: None,
        end_tangent: None,
        face: *m.faces.keys().next().unwrap(),
        path,
        initial_up: [0., 1., 0.],
        twist_degrees: twist,
    }
}
fn volume(m: &PolyMesh) -> f64 {
    let t = triangulate(m).unwrap().mesh;
    t.triangles
        .iter()
        .map(|tri| {
            let [a, b, c] = tri.map(|i| t.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
#[test]
fn straight_hollow_sweep_has_analytic_volume_and_named_boundaries() {
    let mut m = profile(true);
    for f in m.faces.values_mut() {
        f.material = 8;
    }
    for e in m.edges.values_mut() {
        e.crease = 0.5;
    }
    let before = m.clone();
    let p = plan(&m, &op(&m, vec![[0., 0., 0.], [0., 0., 3.]], 0.)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert!((volume(&out) - 9.).abs() < 1e-7);
    assert_eq!(
        out.faces
            .values()
            .filter(|f| f.hole_starts.len() == 1)
            .count(),
        2
    );
    assert_eq!(p.output_roles["hole_walls.bore"].len(), 8);
    assert_eq!(p.output_roles["outer_walls"].len(), 8);
    assert!(out.faces.values().all(|f| f.material == 8));
    assert_eq!(out.edges.values().filter(|e| e.crease == 0.5).count(), 16);
    assert_eq!(m, before);
    assert!(!out.faces.contains_key(m.faces.keys().next().unwrap()));
}
#[test]
fn bent_hollow_path_remains_closed_and_keeps_void() {
    let m = profile(true);
    let p = plan(
        &m,
        &op(&m, vec![[0., 0., 0.], [0., 0., 4.], [4., 0., 8.]], 0.),
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    // Surface integral is independent of the centered section's odd moments:
    // each interval contributes section area times its endpoint-frame projected
    // separation, averaged at both ends. The bend changes projected area.
    let theta = std::f64::consts::FRAC_PI_4 / 2.;
    let expected = 3. * (4. + 32f64.sqrt()) * (1. + theta.cos()) / 2.;
    assert!(
        (volume(&out) - expected).abs() < 1e-5,
        "{} vs {expected}",
        volume(&out)
    );
    assert_eq!(out.vertices.len(), 24);
    let spatial = spatial::SpatialIndex::new(&out).unwrap();
    // The axial ray enters the open bore, then reaches its bent wall;
    // there must be no artificial start-cap fill at z=0.
    let hit = spatial
        .ray_cast([0., 0., -1.], [0., 0., 1.])
        .unwrap()
        .unwrap();
    assert!(hit.distance > 3.);
}
#[test]
fn oblique_frames_twist_and_uv_seams_are_explicit() {
    let m = profile(false);
    let mut operation = op(&m, vec![[2., 3., 4.], [4., 5., 8.], [5., 6., 12.]], 30.);
    if let Operation::Sweep { initial_up, .. } = &mut operation {
        *initial_up = [0., 1., 0.];
    }
    let out = evaluate_reference(&plan(&m, &operation).unwrap()).unwrap();
    assert!(volume(&out) > 0.);
    for edge in out.edges.values() {
        let charts = out
            .faces
            .values()
            .filter_map(|f| {
                let a = f.vertices.iter().position(|v| *v == edge.vertices[0])?;
                let b = f.vertices.iter().position(|v| *v == edge.vertices[1])?;
                ((a + 1) % f.vertices.len() == b || (b + 1) % f.vertices.len() == a)
                    .then_some([f.corner_uvs[a], f.corner_uvs[b]])
            })
            .collect::<Vec<_>>();
        assert_eq!(charts.len(), 2);
        if charts[0] != charts[1] {
            assert!(edge.seam);
        }
    }
}
#[test]
fn invalid_paths_up_and_unrepresentable_positions_reject_without_mutation() {
    let m = profile(true);
    let before = m.clone();
    for path in [
        vec![[0.; 3]],
        vec![[0.; 3], [0.; 3]],
        vec![[0.; 3], [0., 0., 2.], [0.; 3]],
        vec![[0.; 3], [f32::NAN, 0., 2.]],
        vec![[1e20, 0., 0.], [1e20, 0., 4.]],
    ] {
        assert!(plan(&m, &op(&m, path, 0.)).is_err());
    }
    let mut operation = op(&m, vec![[0.; 3], [0., 0., 2.]], 0.);
    if let Operation::Sweep { initial_up, .. } = &mut operation {
        *initial_up = [0., 0., 1.];
    }
    assert!(plan(&m, &operation).is_err());
    assert_eq!(m, before);
}

#[test]
fn unsupported_profile_plane_and_self_contact_fail_atomically() {
    let m = profile(false);
    let crossing = op(
        &m,
        vec![[0., 0., 0.], [0., 0., 4.], [2., 0., 4.], [2., 0., 0.]],
        0.,
    );
    assert!(plan(&m, &crossing).is_err());
    let mut shifted = m.clone();
    for point in shifted.vertices.values_mut() {
        point[2] = 1.;
    }
    assert!(plan(&shifted, &op(&shifted, vec![[0.; 3], [0., 0., 4.]], 0.)).is_err());
}

#[test]
fn sparse_twist_aliasing_and_long_path_coordinate_distortion_reject() {
    let m = profile(false);
    for twist in [91., 360., 720., -360.] {
        assert!(plan(&m, &op(&m, vec![[0.; 3], [0., 0., 4.]], twist)).is_err());
    }
    let distorted = op(&m, vec![[1e7, 0., 1e7], [2e7, 0., 2e7]], 0.);
    assert!(
        matches!(plan(&m,&distorted),Err(ModelError::Unsupported(message)) if message.contains("affine position"))
    );
}
