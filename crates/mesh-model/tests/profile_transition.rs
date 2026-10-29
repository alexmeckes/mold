use mesh_model::*;
fn boundary() -> TransitionLoop {
    TransitionLoop {
        points: vec![[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]],
        edge_intervals: vec![2; 4],
        seam_offset: 0,
    }
}
fn profile() -> TransitionProfile {
    TransitionProfile {
        outer: boundary(),
        holes: vec![],
    }
}
fn section(z: f64) -> TransitionSection {
    TransitionSection {
        profile: profile(),
        origin: [0., 0., z],
        axis_u: [1., 0., 0.],
        axis_v: [0., 1., 0.],
    }
}
fn volume(m: &PolyMesh) -> f64 {
    let mesh = triangulate(m).unwrap().mesh;
    mesh.triangles
        .iter()
        .map(|tri| {
            let [a, b, c] = tri.map(|i| mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
#[test]
fn explicit_counts_retain_authored_corners_and_match_different_corner_counts() {
    let a = profile();
    let mut b = a.clone();
    b.outer.points = profile_transition::sampled_loops(&a).unwrap()[0].1.clone();
    b.outer.edge_intervals = vec![1; 8];
    let mut end = section(3.);
    end.profile = b;
    let p = plan(
        &PolyMesh::default(),
        &Operation::ProfileTransition {
            sections: vec![section(0.), end],
            material: 7,
        },
    )
    .unwrap();
    let m = evaluate_reference(&p).unwrap();
    assert!((volume(&m) - 12.).abs() < 1e-9);
    assert_eq!(m.vertices.len(), 16);
    let samples = &profile_transition::sampled_loops(&a).unwrap()[0].1;
    for point in &a.outer.points {
        assert!(samples.contains(point));
    }
    assert_eq!(a, profile());
}
#[test]
fn holes_match_by_name_even_when_authored_order_differs() {
    let hole = |name: &str, x: f64| TransitionHole {
        name: name.into(),
        boundary: TransitionLoop {
            points: vec![
                [x - 0.2, -0.2],
                [x + 0.2, -0.2],
                [x + 0.2, 0.2],
                [x - 0.2, 0.2],
            ],
            edge_intervals: vec![1; 4],
            seam_offset: 0,
        },
    };
    let mut a = section(0.);
    a.profile.holes = vec![hole("left", -0.5), hole("right", 0.5)];
    let mut b = a.clone();
    b.origin[2] = 2.;
    b.profile.holes.reverse();
    let p = plan(
        &PolyMesh::default(),
        &Operation::ProfileTransition {
            sections: vec![a, b],
            material: 7,
        },
    )
    .unwrap();
    let m = evaluate_reference(&p).unwrap();
    assert!((volume(&m) - 7.36).abs() < 1e-6);
}
#[test]
fn physical_distance_and_rotation_have_independent_expected_positions() {
    let mut p = PathLoftParams {
        path: vec![[0., 0., 0.], [0., 0., 10.]],
        initial_up: [0., 1., 0.],
        stations: vec![
            PathLoftStation {
                distance: 2.,
                rotation_degrees: 0.,
                profile: profile(),
            },
            PathLoftStation {
                distance: 7.,
                rotation_degrees: 90.,
                profile: profile(),
            },
        ],
    };
    let sections = profile_transition::path_sections(&p).unwrap();
    assert_eq!(sections[0].origin, [0., 0., 2.]);
    assert_eq!(sections[1].origin, [0., 0., 7.]);
    assert!((sections[1].axis_u[1] - 1.).abs() < 1e-14);
    p.stations[1].rotation_degrees = 30.;
    let plan = plan(
        &PolyMesh::default(),
        &Operation::PathLoft {
            params: p,
            material: 2,
        },
    )
    .unwrap();
    let m = evaluate_reference(&plan).unwrap();
    assert_eq!(m.vertices.values().filter(|p| p[2] == 2.).count(), 8);
    assert_eq!(m.vertices.values().filter(|p| p[2] == 7.).count(), 8);
}
#[test]
fn invalid_domains_frames_correspondence_and_precision_reject() {
    let mut a = section(0.);
    let b = section(2.);
    a.profile.outer.seam_offset = 8;
    assert!(
        plan(
            &PolyMesh::default(),
            &Operation::ProfileTransition {
                sections: vec![a, b.clone()],
                material: 0
            }
        )
        .is_err()
    );
    let mut a = section(0.);
    a.axis_u = [2., 0., 0.];
    assert!(
        plan(
            &PolyMesh::default(),
            &Operation::ProfileTransition {
                sections: vec![a, b.clone()],
                material: 0
            }
        )
        .is_err()
    );
    let mut a = section(0.);
    a.profile.outer.edge_intervals = vec![1; 4];
    assert!(
        plan(
            &PolyMesh::default(),
            &Operation::ProfileTransition {
                sections: vec![a, b.clone()],
                material: 0
            }
        )
        .is_err()
    );
    let mut a = section(0.);
    a.origin[0] = 1e12;
    assert!(
        plan(
            &PolyMesh::default(),
            &Operation::ProfileTransition {
                sections: vec![a, b],
                material: 0
            }
        )
        .is_err()
    );
    let mut p = PathLoftParams {
        path: vec![[0., 0., 0.], [0., 0., 2.]],
        initial_up: [0., 0., 1.],
        stations: vec![
            PathLoftStation {
                distance: 0.,
                rotation_degrees: 0.,
                profile: profile(),
            },
            PathLoftStation {
                distance: 2.,
                rotation_degrees: 0.,
                profile: profile(),
            },
        ],
    };
    assert!(profile_transition::path_sections(&p).is_err());
    p.initial_up = [0., 1., 0.];
    p.stations[1].distance = 3.;
    assert!(profile_transition::path_sections(&p).is_err());
}
#[test]
fn append_preserves_unrelated_faces_positions_and_edge_attributes() {
    let operation = |x: f64| {
        let mut a = section(0.);
        let mut b = section(2.);
        a.origin[0] = x;
        b.origin[0] = x;
        Operation::ProfileTransition {
            sections: vec![a, b],
            material: 9,
        }
    };
    let p = plan(&PolyMesh::default(), &operation(0.)).unwrap();
    let source = evaluate_reference(&p).unwrap();
    let before = source.clone();
    let out = evaluate_reference(&plan(&source, &operation(5.)).unwrap()).unwrap();
    for (id, p) in &source.vertices {
        assert_eq!(out.vertices[id], *p);
    }
    for (id, f) in &source.faces {
        assert_eq!(out.faces[id], *f);
    }
    for (id, e) in &source.edges {
        assert_eq!(out.edges[id], *e);
    }
    assert_eq!(source, before);
}
#[test]
fn sampled_f64_corners_and_path_vertices_remain_exact() {
    let mut p = profile();
    p.outer.points[0][0] = -1.000000000123;
    let sampled = profile_transition::sampled_loops(&p).unwrap();
    assert_eq!(sampled[0].1[0], p.outer.points[0]);
    assert_eq!(p.outer.points[0][0], -1.000000000123);
    let path = vec![
        [0.1234567890123, 0., 0.],
        [0.1234567890123, 0., 2.],
        [1.1234567890123, 0., 3.],
    ];
    let params = PathLoftParams {
        path: path.clone(),
        initial_up: [0., 1., 0.],
        stations: vec![
            PathLoftStation {
                distance: 2.,
                rotation_degrees: 0.,
                profile: profile(),
            },
            PathLoftStation {
                distance: 2. + 2_f64.sqrt(),
                rotation_degrees: 0.,
                profile: profile(),
            },
        ],
    };
    let sections = profile_transition::path_sections(&params).unwrap();
    assert_eq!(sections[0].origin, path[1]);
    assert_eq!(sections[1].origin, path[2]);
    for section in sections {
        let u = section.axis_u;
        let v = section.axis_v;
        assert!((u.iter().map(|x| x * x).sum::<f64>() - 1.).abs() < 1e-12);
        assert!(u.iter().zip(v).map(|(x, y)| x * y).sum::<f64>().abs() < 1e-12);
    }
}
#[test]
fn winding_seams_and_invalid_authored_geometry_are_audited_before_lowering() {
    let a = profile();
    let mut b = a.clone();
    b.outer.points.reverse();
    b.outer.edge_intervals.reverse();
    // Reversing the authored traversal moves the normalized sampled anchor by one interval.
    b.outer.seam_offset = 1;
    assert_eq!(
        profile_transition::sampled_loops(&a).unwrap(),
        profile_transition::sampled_loops(&b).unwrap()
    );
    b.outer.seam_offset = 4;
    let mut expected = profile_transition::sampled_loops(&a).unwrap();
    expected[0].1.rotate_left(3);
    assert_eq!(profile_transition::sampled_loops(&b).unwrap(), expected);
    let mut tiny = profile();
    tiny.outer.points[0][0] = f64::from_bits(1);
    assert!(profile_transition::resample(&tiny).is_err());
    let mut crossed = profile();
    crossed.outer.points = vec![[0., 0.], [2., 2.], [0., 2.], [2., 0.]];
    assert!(profile_transition::sampled_loops(&crossed).is_err());
    let mut hidden = profile();
    hidden.holes = vec![TransitionHole {
        name: "outside".into(),
        boundary: TransitionLoop {
            points: vec![[0.8, 0.], [1.000000000000001, 0.2], [0.8, 0.4]],
            edge_intervals: vec![1; 3],
            seam_offset: 0,
        },
    }];
    assert!(profile_transition::resample(&hidden).is_err());
}
#[test]
fn oversized_resources_reject_before_copying_or_geometric_planning() {
    let mut oversized = profile();
    oversized.outer.points = vec![[f64::NAN; 2]; 65];
    oversized.outer.edge_intervals = vec![1; 65];
    let error = profile_transition::sampled_loops(&oversized)
        .unwrap_err()
        .to_string();
    assert!(error.contains("3..64 corners"), "{error}");
    let mut oversized_hole = profile();
    oversized_hole.holes.push(TransitionHole {
        name: "hole".into(),
        boundary: oversized.outer.clone(),
    });
    assert!(
        profile_transition::sampled_loops(&oversized_hole)
            .unwrap_err()
            .to_string()
            .contains("3..64 corners")
    );
    let station = |distance, profile| PathLoftStation {
        distance,
        rotation_degrees: 0.,
        profile,
    };
    let mut params = PathLoftParams {
        path: vec![[f64::NAN; 3]; 514],
        initial_up: [0., 1., 0.],
        stations: vec![station(0., profile()), station(1., profile())],
    };
    let error = profile_transition::path_sections(&params)
        .unwrap_err()
        .to_string();
    assert!(error.contains("2..513 path points"), "{error}");
    params.path = vec![[f64::NAN; 3]; 2];
    params.stations[1].profile = oversized;
    // The later oversized station is rejected before even validating/copying the path.
    let error = profile_transition::path_sections(&params)
        .unwrap_err()
        .to_string();
    assert!(error.contains("3..64 corners"), "{error}");
    params.path = vec![[0.; 3], [0., 0., 2.]];
    params.stations[1].profile = profile();
    params.stations[1].profile.outer.points = vec![[0., 0.], [2., 2.], [0., 2.], [2., 0.]];
    assert!(profile_transition::path_sections(&params).is_err());
}
