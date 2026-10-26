use mesh_model::{
    profile::{Profile, ProfileShape},
    *,
};
fn source(points: Vec<[f32; 2]>) -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile {
                profile: Profile {
                    outer: ProfileShape::Polygon { points },
                    holes: vec![],
                },
            }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn square() -> PolyMesh {
    source(vec![[0., 0.], [4., 0.], [4., 4.], [0., 4.]])
}
fn offset(m: &PolyMesh, d: f64, j: ProfileOffsetJoin) -> Result<PolyMesh, ModelError> {
    evaluate_reference(&plan(
        m,
        &Operation::ProfileOffsetJoined {
            face: *m.faces.keys().next().unwrap(),
            params: ProfileOffsetJoinedParams {
                distance: d,
                join: j,
            },
        },
    )?)
}
fn miter() -> ProfileOffsetJoin {
    ProfileOffsetJoin::Miter { limit: 2. }
}
fn area(m: &PolyMesh) -> f64 {
    m.faces
        .values()
        .map(|f| {
            f.ring_ranges()
                .unwrap()
                .iter()
                .map(|r| {
                    r.clone()
                        .map(|i| {
                            let j = if i + 1 == r.end { r.start } else { i + 1 };
                            let a = m.vertices[&f.vertices[i]];
                            let b = m.vertices[&f.vertices[j]];
                            f64::from(a[0]) * f64::from(b[1]) - f64::from(a[1]) * f64::from(b[0])
                        })
                        .sum::<f64>()
                        * 0.5
                })
                .sum::<f64>()
        })
        .sum()
}
#[test]
fn square_join_areas_are_independent() {
    let s = square();
    for (j, expected) in [
        (miter(), 36.),
        (ProfileOffsetJoin::Bevel, 34.),
        (
            ProfileOffsetJoin::Round { segments: 4 },
            32. + 8. * (std::f64::consts::PI / 8.).sin(),
        ),
    ] {
        let m = offset(&s, 1., j).unwrap();
        assert!((area(&m) - expected).abs() < 1e-5);
    }
}
#[test]
fn orthogonal_erosion_splits_and_disappears() {
    let m = source(vec![
        [0., 0.],
        [3., 0.],
        [3., 1.],
        [5., 1.],
        [5., 0.],
        [8., 0.],
        [8., 4.],
        [5., 4.],
        [5., 3.],
        [3., 3.],
        [3., 4.],
        [0., 4.],
    ]);
    let split = offset(&m, -1.125, miter()).unwrap();
    assert_eq!(split.faces.len(), 2);
    assert!((area(&split) - 2.625).abs() < 1e-9);
    let gone = offset(&square(), -3., miter()).unwrap();
    assert!(gone.faces.is_empty());
    assert!(gone.vertices.is_empty());
}
#[test]
fn band_area_and_uniform_charts() {
    let mut m = square();
    let face = *m.faces.keys().next().unwrap();
    m.faces.get_mut(&face).unwrap().material = 8;
    m.game_attributes.uv1.insert(face, vec![[0., 0.]; 4]);
    m.game_attributes
        .colors
        .insert(face, vec![[0.2, 0.4, 0.6, 1.]; 4]);
    let p = plan(
        &m,
        &Operation::ProfileOffsetBand {
            face,
            params: ProfileOffsetBandParams {
                inner_distance: -0.5,
                outer_distance: 0.5,
                join: miter(),
            },
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(out.faces.len(), 1);
    assert_eq!(area(&out), 16.);
    for (&id, f) in &out.faces {
        assert_eq!(f.material, 8);
        assert_eq!(f.hole_starts.len(), 1);
        assert_eq!(out.game_attributes.uv1[&id], f.corner_uvs);
        assert!(
            out.game_attributes.colors[&id]
                .iter()
                .all(|c| *c == [0.2, 0.4, 0.6, 1.])
        );
    }
}
#[test]
fn rejects_invalid_parameters_without_mutation() {
    let m = square();
    let before = m.clone();
    assert!(offset(&m, 1., ProfileOffsetJoin::Miter { limit: 1. }).is_err());
    assert!(offset(&m, f64::NAN, miter()).is_err());
    assert!(offset(&m, 1., ProfileOffsetJoin::Round { segments: 0 }).is_err());
    assert_eq!(m, before);
}
#[test]
fn exact_disappearance_distinguishes_unrepresentable_survivor() {
    let m = square();
    let before = f64::from_bits(2f64.to_bits() - 1);
    let after = f64::from_bits(2f64.to_bits() + 1);
    assert!(offset(&m, -before, miter()).is_err());
    assert!(offset(&m, -2., miter()).unwrap().faces.is_empty());
    assert!(offset(&m, -after, miter()).unwrap().faces.is_empty());
}
#[test]
fn holed_band_has_two_disjoint_annular_components() {
    let m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile {
                profile: Profile {
                    outer: ProfileShape::Rectangle {
                        center: [0., 0.],
                        size: [10., 10.],
                    },
                    holes: vec![profile::ProfileHole {
                        name: "slot".into(),
                        shape: ProfileShape::Rectangle {
                            center: [0., 0.],
                            size: [2., 2.],
                        },
                    }],
                },
            }),
        )
        .unwrap(),
    )
    .unwrap();
    let face = *m.faces.keys().next().unwrap();
    let result = evaluate_reference(
        &plan(
            &m,
            &Operation::ProfileOffsetBand {
                face,
                params: ProfileOffsetBandParams {
                    inner_distance: -0.25,
                    outer_distance: 0.25,
                    join: miter(),
                },
            },
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(result.faces.len(), 2);
    assert_eq!(area(&result), 24.);
    assert!(result.faces.values().all(|f| f.hole_starts.len() == 1));
}
#[test]
fn huge_finite_distances_never_publish_false_disappearance() {
    let m = source(vec![[0., 0.], [2., 0.], [1., 1.]]);
    for join in [
        ProfileOffsetJoin::Miter { limit: 4. },
        ProfileOffsetJoin::Bevel,
        ProfileOffsetJoin::Round { segments: 4 },
    ] {
        assert!(offset(&m, 1e308, join).is_err());
    }
}
#[test]
fn unrelated_attributed_component_is_exactly_retained() {
    let mut original = square();
    let old_face = *original.faces.keys().next().unwrap();
    original
        .game_attributes
        .uv1
        .insert(old_face, vec![[0.1, 0.7]; 4]);
    original
        .game_attributes
        .colors
        .insert(old_face, vec![[0.3, 0.5, 0.7, 1.]; 4]);
    for e in original.edges.values_mut() {
        e.seam = true;
        e.crease = 0.5;
    }
    let append = plan(
        &original,
        &Operation::AppendProfile {
            profile: Profile {
                outer: ProfileShape::Rectangle {
                    center: [12., 0.],
                    size: [4., 4.],
                },
                holes: vec![],
            },
        },
    )
    .unwrap();
    let face = append.output_roles["faces"][0];
    let m = evaluate_reference(&append).unwrap();
    let result = evaluate_reference(
        &plan(
            &m,
            &Operation::ProfileOffsetJoined {
                face,
                params: ProfileOffsetJoinedParams {
                    distance: 0.5,
                    join: miter(),
                },
            },
        )
        .unwrap(),
    )
    .unwrap();
    for (id, p) in &original.vertices {
        assert_eq!(&result.vertices[id], p);
    }
    for (id, f) in &original.faces {
        assert_eq!(&result.faces[id], f);
    }
    for (id, e) in &original.edges {
        assert_eq!(&result.edges[id], e);
    }
    assert_eq!(
        result.game_attributes.uv1[&old_face],
        original.game_attributes.uv1[&old_face]
    );
    assert_eq!(
        result.game_attributes.colors[&old_face],
        original.game_attributes.colors[&old_face]
    );
}
#[test]
fn clockwise_source_rejects_explicitly() {
    let mut m = square();
    let face = *m.faces.keys().next().unwrap();
    m.faces.get_mut(&face).unwrap().vertices.reverse();
    m.faces.get_mut(&face).unwrap().corner_uvs.reverse();
    assert!(offset(&m, 0.25, miter()).is_err());
}
#[test]
fn concave_bevel_and_round_retain_reflex_corner_and_have_independent_area() {
    let m = source(vec![
        [0., 0.],
        [6., 0.],
        [6., 2.],
        [2., 2.],
        [2., 6.],
        [0., 6.],
    ]);
    // L has area20, perimeter24, five convex corners and one reflex corner.
    for (join, corner_area) in [
        (ProfileOffsetJoin::Bevel, 0.5),
        (
            ProfileOffsetJoin::Round { segments: 4 },
            2. * (std::f64::consts::PI / 8.).sin(),
        ),
    ] {
        let result = offset(&m, 0.25, join).unwrap();
        let expected = 20. + 24. * 0.25 + (5. * corner_area - 1.) * 0.25 * 0.25;
        assert!((area(&result) - expected).abs() < 1e-5);
        assert!(result.vertices.values().any(|p| *p == [2.25, 2.25, 0.]));
    }
}

#[test]
fn bevel_and_round_holed_bands_form_two_annuli_with_analytic_area() {
    let m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile {
                profile: Profile {
                    outer: ProfileShape::Rectangle {
                        center: [0., 0.],
                        size: [10., 10.],
                    },
                    holes: vec![ProfileHole {
                        name: "slot".into(),
                        shape: ProfileShape::Rectangle {
                            center: [0., 0.],
                            size: [2., 2.],
                        },
                    }],
                },
            }),
        )
        .unwrap(),
    )
    .unwrap();
    let face = *m.faces.keys().next().unwrap();
    for (join, kernel_area) in [
        (ProfileOffsetJoin::Bevel, 2.),
        (
            ProfileOffsetJoin::Round { segments: 4 },
            8. * (std::f64::consts::PI / 8.).sin(),
        ),
    ] {
        let result = evaluate_reference(
            &plan(
                &m,
                &Operation::ProfileOffsetBand {
                    face,
                    params: ProfileOffsetBandParams {
                        inner_distance: -0.25,
                        outer_distance: 0.25,
                        join,
                    },
                },
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(result.faces.len(), 2);
        assert!(result.faces.values().all(|f| f.hole_starts.len() == 1));
        let expected = 24. + 2. * (kernel_area - 4.) * 0.25 * 0.25;
        assert!((area(&result) - expected).abs() < 1e-5);
    }
}
