use mesh_model::*;
fn plate() -> Profile {
    Profile {
        outer: ProfileShape::Rectangle {
            center: [0.; 2],
            size: [8., 5.],
        },
        holes: [[-2., -1.25], [2., -1.25], [2., 1.25], [-2., 1.25]]
            .into_iter()
            .enumerate()
            .map(|(i, center)| ProfileHole {
                name: format!("mount_{i}"),
                shape: ProfileShape::Circle {
                    center,
                    radius: 0.3,
                    segments: 16,
                },
            })
            .collect(),
    }
}
fn make(profile: Profile) -> Result<PolyMesh, ModelError> {
    let p = plan(
        &PolyMesh::default(),
        &Operation::Primitive(Primitive::Profile { profile }),
    )?;
    evaluate_reference(&p)
}
fn area(m: &PolyMesh) -> f64 {
    let t = triangulate(m).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|triangle| {
            let [a, b, c] = triangle.map(|i| t.mesh.positions[i as usize].map(f64::from));
            ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) / 2.
        })
        .sum()
}
#[test]
fn mounting_plate_four_holes_preserves_named_boundaries_and_exact_topology() {
    let m = make(plate()).unwrap();
    let face = m.faces.values().next().unwrap();
    assert_eq!(face.vertices.len(), 68);
    assert_eq!(
        face.hole_names,
        ["mount_0", "mount_1", "mount_2", "mount_3"]
    );
    assert_eq!(face.hole_starts, [4, 20, 36, 52]);
    assert_eq!(face.rings().unwrap().len(), 5);
    assert_eq!(m.edges.len(), 68);
    let t = triangulate(&m).unwrap();
    assert_eq!(t.mesh.triangles.len(), 74);
    let expected = 40. - 4. * 8. * 0.3f64.powi(2) * (std::f64::consts::TAU / 16.).sin();
    assert!((area(&m) - expected).abs() < 2e-6);
    validate(&m).unwrap();
    assert_eq!(triangulate(&m).unwrap().mesh, t.mesh);
    assert_eq!(select_normal(&m, [0., 0., 1.], 0.999).unwrap().len(), 1);
    let id = *m.faces.keys().next().unwrap();
    assert!(
        plan(
            &m,
            &Operation::Inset {
                face: id,
                distance: 0.1
            }
        )
        .is_err()
    );
    assert!(
        plan(
            &m,
            &Operation::FaceSplit {
                face: id,
                a: face.vertices[0],
                b: face.vertices[2]
            }
        )
        .is_err()
    );
    assert!(
        plan(
            &m,
            &Operation::Extrude {
                faces: vec![id],
                offset: [0., 0., 1.]
            }
        )
        .is_err()
    );
}
#[test]
fn concave_outer_and_reversed_input_loops_are_normalized() {
    let p = Profile {
        outer: ProfileShape::Polygon {
            points: vec![[0., 0.], [0., 6.], [2., 6.], [2., 3.], [6., 3.], [6., 0.]],
        },
        holes: vec![ProfileHole {
            name: "slot".into(),
            shape: ProfileShape::Rectangle {
                center: [1., 1.],
                size: [0.5, 0.5],
            },
        }],
    };
    let m = make(p).unwrap();
    assert!((area(&m) - (24. - 0.25)).abs() < 1e-6);
    validate(&m).unwrap();
    let mut translated = m.clone();
    for p in translated.vertices.values_mut() {
        p[0] += 10000.;
        p[1] -= 10000.;
    }
    validate(&translated).unwrap();
    assert!((area(&translated) - area(&m)).abs() < 1e-6);
}
#[test]
fn touching_crossing_outside_nested_duplicate_names_and_bad_offsets_reject() {
    let mut base = Profile {
        outer: ProfileShape::Rectangle {
            center: [0.; 2],
            size: [8., 5.],
        },
        holes: vec![ProfileHole {
            name: "a".into(),
            shape: ProfileShape::Rectangle {
                center: [0.; 2],
                size: [2., 2.],
            },
        }],
    };
    for center in [[4., 0.], [3., 0.], [10., 0.]] {
        let mut p = base.clone();
        p.holes[0].shape = ProfileShape::Rectangle {
            center,
            size: [2., 2.],
        };
        assert!(make(p).is_err());
    }
    base.holes.push(ProfileHole {
        name: "nested".into(),
        shape: ProfileShape::Circle {
            center: [0.; 2],
            radius: 0.2,
            segments: 8,
        },
    });
    assert!(make(base.clone()).is_err());
    let mut p = plate();
    p.holes[1].name = p.holes[0].name.clone();
    assert!(make(p).is_err());
    let mut p = plate();
    p.outer = ProfileShape::Polygon {
        points: vec![[0., 0.], [2., 2.], [0., 2.], [2., 0.]],
    };
    assert!(make(p).is_err());
    let m = make(plate()).unwrap();
    for starts in [
        vec![0, 20, 36, 52],
        vec![4, 3, 36, 52],
        vec![4, 20, 36, 1000],
    ] {
        let mut bad = m.clone();
        bad.faces.values_mut().next().unwrap().hole_starts = starts;
        assert!(validate(&bad).is_err());
    }
}
