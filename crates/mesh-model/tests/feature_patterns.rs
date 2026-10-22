use feature_pattern::{Feature, Params, Placement};
use mesh_model::*;
fn body() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box {
                size: [12., 10., 4.],
            }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn top(m: &PolyMesh) -> FaceId {
    select_normal(m, [0., 0., 1.], 0.999).unwrap()[0]
}
fn volume(m: &PolyMesh) -> f64 {
    let t = triangulate(m).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|tri| {
            let [a, b, c] = tri.map(|i| t.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
fn pad() -> Feature {
    Feature::RaisedProfile {
        params: raised_profile::Params {
            anchor: [-3., 0., 2.],
            tangent: [1., 0., 0.],
            profile: ProfileShape::Rectangle {
                center: [0.; 2],
                size: [1., 2.],
            },
            height: 0.75,
            name: "pads".into(),
        },
    }
}
fn run(m: &PolyMesh, p: Params) -> Result<OperationPlan, ModelError> {
    plan(
        m,
        &Operation::FeaturePattern {
            face: top(m),
            params: p,
        },
    )
}
#[test]
fn linear_pads_keep_each_instances_attributes_roles_and_original_ancestry() {
    let mut m = body();
    let f = top(&m);
    m.faces.get_mut(&f).unwrap().material = 7;
    let n = m.faces[&f].vertices.len();
    m.game_attributes.uv1.insert(f, vec![[0.2, 0.3]; n]);
    m.game_attributes
        .colors
        .insert(f, vec![[0.1, 0.4, 0.6, 1.]; n]);
    let p = run(
        &m,
        Params {
            feature: pad(),
            placement: Placement::Linear {
                step: [3., 0.],
                count: 3,
            },
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    validate(&out).unwrap();
    assert!((volume(&out) - 484.5).abs() < 1e-6);
    assert_eq!(out.faces.len(), 21);
    assert_eq!(p.output_roles["cap"].len(), 3);
    for (i, x) in [-3., 0., 3.].into_iter().enumerate() {
        let cap = p.output_roles[&format!("instance_{i}.cap")][0];
        let face = &out.faces[&cap];
        let center = face
            .vertices
            .iter()
            .map(|v| out.vertices[v][0])
            .sum::<f32>()
            / 4.;
        assert_eq!(center, x);
        assert_eq!(p.provenance[&cap], vec![f]);
        assert_eq!(face.material, 7);
        assert_eq!(out.game_attributes.uv1[&cap].len(), 4);
        assert_eq!(
            out.game_attributes.colors[&cap],
            vec![[0.1, 0.4, 0.6, 1.]; 4]
        );
        assert_eq!(p.edge_roles[&format!("instance_{i}.cap")].len(), 4);
    }
}
#[test]
fn blind_and_paired_through_patterns_remove_predicted_volume() {
    let m = body();
    let bottom = select_normal(&m, [0., 0., -1.], 0.999).unwrap()[0];
    for (termination, expected, role, count) in [
        (
            profile_pocket::Termination::Blind { depth: 1.25 },
            472.5,
            "floor",
            3,
        ),
        (
            profile_pocket::Termination::Through { exit_face: bottom },
            456.,
            "exit_rim",
            1,
        ),
    ] {
        let feature = Feature::Pocket {
            params: profile_pocket::Params {
                anchor: [-3., 0., 2.],
                tangent: [1., 0., 0.],
                profile: ProfileShape::Rectangle {
                    center: [0.; 2],
                    size: [1., 2.],
                },
                termination,
                name: "cuts".into(),
            },
        };
        let p = run(
            &m,
            Params {
                feature,
                placement: Placement::Linear {
                    step: [3., 0.],
                    count: 3,
                },
            },
        )
        .unwrap();
        let out = evaluate_reference(&p).unwrap();
        assert!((volume(&out) - expected).abs() < 1e-6);
        assert_eq!(p.output_roles[role].len(), count);
        assert_eq!(out.faces[&top(&m)].hole_starts.len(), 3);
    }
}
#[test]
fn radial_placements_rotate_the_footprint_and_path_patterns_edit_one_body() {
    let m = body();
    let p = run(
        &m,
        Params {
            feature: pad(),
            placement: Placement::Radial {
                center: [3., 0.],
                step_degrees: 90.,
                count: 4,
            },
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert!((volume(&out) - 486.).abs() < 1e-6);
    for (i, [x, y]) in [[-3., 0.], [0., -3.], [3., 0.], [0., 3.]]
        .into_iter()
        .enumerate()
    {
        let cap = &out.faces[&p.output_roles[&format!("instance_{i}.cap")][0]];
        let center = std::array::from_fn::<_, 2, _>(|k| {
            cap.vertices.iter().map(|v| out.vertices[v][k]).sum::<f32>() / 4.
        });
        assert!((center[0] - x).abs() < 1e-5);
        assert!((center[1] - y).abs() < 1e-5);
        let xspan = cap
            .vertices
            .iter()
            .map(|v| out.vertices[v][0])
            .fold(f32::NEG_INFINITY, f32::max)
            - cap
                .vertices
                .iter()
                .map(|v| out.vertices[v][0])
                .fold(f32::INFINITY, f32::min);
        assert!((xspan - if i % 2 == 0 { 1. } else { 2. }).abs() < 1e-5);
    }
    let p = run(
        &m,
        Params {
            feature: Feature::PathFeature {
                params: path_feature::Params {
                    anchor: [0., 0., 2.],
                    tangent: [1., 0., 0.],
                    path: vec![[-1., 0.], [1., 0.]],
                    width: 0.5,
                    feature: path_feature::Feature::Groove { depth: 0.5 },
                    name: "paths".into(),
                },
            },
            placement: Placement::Explicit {
                offsets: vec![[0., -2.], [0., 2.]],
            },
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert!((volume(&out) - 479.).abs() < 1e-6);
}
#[test]
fn invalid_middle_placement_and_bounds_leave_the_input_unchanged() {
    let m = body();
    let before = m.clone();
    for placement in [
        Placement::Explicit {
            offsets: vec![[0., 0.], [100., 0.], [3., 0.]],
        },
        Placement::Linear {
            step: [0., 0.],
            count: 2,
        },
        Placement::Linear {
            step: [1., 0.],
            count: 0,
        },
        Placement::Linear {
            step: [1., 0.],
            count: 33,
        },
    ] {
        assert!(
            run(
                &m,
                Params {
                    feature: pad(),
                    placement
                }
            )
            .is_err()
        );
        assert_eq!(m, before);
    }
}

#[test]
fn tiny_exact_features_reject_anchor_rounding_larger_than_their_dimension_bound() {
    let m = body();
    let size = 2f32.powi(-18);
    let feature = Feature::RaisedProfile {
        params: raised_profile::Params {
            anchor: [0.1, 0., 2.],
            tangent: [1., 0., 0.],
            profile: ProfileShape::Rectangle {
                center: [0.; 2],
                size: [size; 2],
            },
            height: 0.5,
            name: "tiny".into(),
        },
    };
    let before = m.clone();
    // Both input values are exact represented f32s, but their sum rounds by
    // 7.45e-9: much larger than this feature's 2e-6 * 2^-18 tolerance.
    assert!(
        run(
            &m,
            Params {
                feature: feature.clone(),
                placement: Placement::Explicit {
                    offsets: vec![[0.2, 0.]]
                }
            }
        )
        .is_err()
    );
    assert_eq!(m, before);
    // Exactly representable placement remains supported at the same feature size.
    let Feature::RaisedProfile { mut params } = feature else {
        unreachable!()
    };
    params.anchor = [0.125, 0., 2.];
    let p = run(
        &m,
        Params {
            feature: Feature::RaisedProfile { params },
            placement: Placement::Explicit {
                offsets: vec![[0.25, 0.]],
            },
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    let cap = &out.faces[&p.output_roles["cap"][0]];
    let actual = cap
        .vertices
        .iter()
        .map(|v| f64::from(out.vertices[v][0]))
        .sum::<f64>()
        / 4.;
    assert_eq!(actual, 0.375);
}

#[test]
fn radial_huge_finite_degrees_have_the_same_geometry_as_their_exact_modulo() {
    let m = body();
    let huge = 999_999_995_904f32;
    // Exact integer division of the represented f32, independently of radians.
    let remainder = ((huge as u64) % 360) as f32;
    assert_eq!(remainder, 144.);
    let build = |step_degrees| {
        run(
            &m,
            Params {
                feature: pad(),
                placement: Placement::Radial {
                    center: [3., 0.],
                    step_degrees,
                    count: 2,
                },
            },
        )
        .unwrap()
    };
    let large = build(huge);
    let reduced = build(remainder);
    assert_eq!(large, reduced);
    // f32::MAX is an exact integer multiple of 360. Both placements coincide.
    assert!(
        run(
            &m,
            Params {
                feature: pad(),
                placement: Placement::Radial {
                    center: [3., 0.],
                    step_degrees: f32::MAX,
                    count: 2
                }
            }
        )
        .is_err()
    );
}
