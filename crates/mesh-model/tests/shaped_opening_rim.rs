use mesh_model::*;
use std::collections::BTreeMap;

fn prism(shapes: Vec<(&str, ProfileShape)>) -> PolyMesh {
    prism_with_outer(
        ProfileShape::Rectangle {
            center: [0.; 2],
            size: [12., 10.],
        },
        shapes,
    )
}
fn prism_with_outer(outer: ProfileShape, shapes: Vec<(&str, ProfileShape)>) -> PolyMesh {
    let flat = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile {
                profile: Profile {
                    outer,
                    holes: shapes
                        .into_iter()
                        .map(|(name, shape)| ProfileHole {
                            name: name.into(),
                            shape,
                        })
                        .collect(),
                },
            }),
        )
        .unwrap(),
    )
    .unwrap();
    evaluate_reference(
        &plan(
            &flat,
            &Operation::ExtrudeProfile {
                face: *flat.faces.keys().next().unwrap(),
                height: 3.,
            },
        )
        .unwrap(),
    )
    .unwrap()
}
fn cap(m: &PolyMesh) -> FaceId {
    *m.faces
        .iter()
        .find(|(_, f)| {
            !f.hole_names.is_empty() && f.vertices.iter().all(|v| m.vertices[v][2] == 3.)
        })
        .unwrap()
        .0
}
fn operation(
    face: FaceId,
    hole: &str,
    width: f32,
    segments: u32,
    profile: opening_rim::Profile,
) -> Operation {
    Operation::ShapedOpeningRim {
        face,
        hole: hole.into(),
        width,
        segments,
        profile,
        corners: opening_rim::Corners::Miter,
    }
}
fn volume(m: &PolyMesh) -> f64 {
    let tri = triangulate(m).unwrap();
    tri.mesh
        .triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| tri.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
fn closed(m: &PolyMesh) {
    validate(m).unwrap();
    let mut edges = BTreeMap::new();
    for f in m.faces.values() {
        for (a, b) in f.boundary_corner_pairs().unwrap() {
            let mut pair = [f.vertices[a], f.vertices[b]];
            pair.sort();
            *edges.entry(pair).or_insert(0) += 1;
        }
    }
    assert!(edges.values().all(|n| *n == 2));
}
fn concave() -> ProfileShape {
    ProfileShape::Polygon {
        points: vec![
            [-2., -2.],
            [2., -2.],
            [2., 0.],
            [0., 0.],
            [0., 2.],
            [-2., 2.],
        ],
    }
}
#[test]
fn sampled_circles_slots_and_concave_polygons_have_shared_closed_miters() {
    for shape in [
        ProfileShape::Circle {
            center: [0.; 2],
            radius: 2.,
            segments: 12,
        },
        ProfileShape::Slot {
            center: [0.; 2],
            length: 6.,
            width: 2.,
            segments: 4,
        },
        concave(),
    ] {
        let m = prism(vec![("port", shape)]);
        let face = cap(&m);
        let count = m.faces[&face].rings().unwrap()[1].len();
        for (profile, segments) in [
            (opening_rim::Profile::Chamfer, 1),
            (opening_rim::Profile::Round, 4),
            (opening_rim::Profile::Round, 16),
        ] {
            let p = plan(&m, &operation(face, "port", 0.2, segments, profile)).unwrap();
            let out = evaluate_reference(&p).unwrap();
            closed(&out);
            assert_eq!(p.output_roles["rim_faces"].len(), count * segments as usize);
            assert_eq!(p.output_roles["modified_faces"].len(), count + 1);
            assert_eq!(out.faces[&face].hole_names, ["port"]);
            assert!(volume(&out) < volume(&m));
            // Each new strip shares the exact endpoint IDs with its neighbors.
            for s in 0..segments as usize {
                for i in 0..count {
                    let a = &out.faces[&p.output_roles["rim_faces"][i * segments as usize + s]];
                    let b = &out.faces
                        [&p.output_roles["rim_faces"][((i + 1) % count) * segments as usize + s]];
                    assert_eq!(a.vertices[0], b.vertices[1]);
                    assert_eq!(a.vertices[3], b.vertices[2]);
                    assert_eq!(a.material, m.faces[&face].material);
                }
            }
        }
    }
}
#[test]
fn independent_polygon_offset_area_integral_matches_removed_volume() {
    for (shape, perimeter, miter_area) in [
        (concave(), 16., 4.),
        (
            ProfileShape::Circle {
                center: [0.; 2],
                radius: 2.,
                segments: 12,
            },
            48. * (std::f64::consts::PI / 12.).sin(),
            12. * (std::f64::consts::PI / 12.).tan(),
        ),
    ] {
        let m = prism(vec![("port", shape)]);
        let w = 0.25f64;
        for (profile, segments) in [
            (opening_rim::Profile::Chamfer, 1),
            (opening_rim::Profile::Round, 4),
        ] {
            let p = plan(&m, &operation(cap(&m), "port", w as f32, segments, profile)).unwrap();
            let out = evaluate_reference(&p).unwrap();
            let mut expected = 0.;
            let mut previous = (w, 0.);
            for s in 1..=segments {
                let t = s as f64 / segments as f64;
                let next = if profile == opening_rim::Profile::Round {
                    (
                        w * (1. - (t * std::f64::consts::FRAC_PI_2).sin()),
                        w * (1. - (t * std::f64::consts::FRAC_PI_2).cos()),
                    )
                } else {
                    (w * (1. - t), w * t)
                };
                let (a, z0) = previous;
                let (b, z1) = next;
                expected += (z1 - z0)
                    * (perimeter * (a + b) / 2. + miter_area * (a * a + a * b + b * b) / 3.);
                previous = next;
            }
            assert!(
                (volume(&m) - volume(&out) - expected).abs() < 2e-5,
                "{} vs {}",
                volume(&m) - volume(&out),
                expected
            );
        }
    }
}
#[test]
fn named_neighbor_ports_are_preserved_and_sequential_rims_reject_collisions() {
    let m = prism(vec![
        (
            "left",
            ProfileShape::Rectangle {
                center: [-1.25, 0.],
                size: [2., 2.],
            },
        ),
        (
            "right",
            ProfileShape::Rectangle {
                center: [1.25, 0.],
                size: [2., 2.],
            },
        ),
    ]);
    let face = cap(&m);
    let untouched = m.faces[&face].rings().unwrap()[2].to_vec();
    let first = evaluate_reference(
        &plan(
            &m,
            &operation(face, "left", 0.2, 4, opening_rim::Profile::Round),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(first.faces[&face].rings().unwrap()[2], untouched);
    let second = evaluate_reference(
        &plan(
            &first,
            &operation(face, "right", 0.2, 4, opening_rim::Profile::Round),
        )
        .unwrap(),
    )
    .unwrap();
    closed(&second);
    assert!(
        plan(
            &first,
            &operation(face, "right", 0.35, 4, opening_rim::Profile::Round)
        )
        .is_err()
    );
    assert!(
        plan(
            &m,
            &operation(face, "left", 0.51, 1, opening_rim::Profile::Chamfer)
        )
        .is_err()
    );
    assert!(
        plan(
            &m,
            &operation(face, "absent", 0.1, 1, opening_rim::Profile::Chamfer)
        )
        .is_err()
    );
    // Existing rectangular operation keeps its one-opening contract.
    assert!(
        plan(
            &m,
            &Operation::OpeningRim {
                face,
                hole: "left".into(),
                width: 0.1,
                segments: 1,
                profile: opening_rim::Profile::Chamfer
            }
        )
        .is_err()
    );
}
#[test]
fn attributes_interpolate_each_source_chart_and_second_hole_colors_use_its_own_corners() {
    let mut m = prism(vec![
        (
            "unused",
            ProfileShape::Circle {
                center: [-3., 0.],
                radius: 0.75,
                segments: 8,
            },
        ),
        (
            "port",
            ProfileShape::Slot {
                center: [1.5, 0.],
                length: 4.,
                width: 2.,
                segments: 3,
            },
        ),
    ]);
    for (&id, f) in &mut m.faces {
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| {
                let [x, y, z] = m.vertices[v];
                [x + z, y + 2. * z]
            })
            .collect();
        m.game_attributes.uv1.insert(
            id,
            f.corner_uvs
                .iter()
                .map(|uv| [2. * uv[0], 3. * uv[1]])
                .collect(),
        );
        m.game_attributes.colors.insert(
            id,
            (0..f.vertices.len())
                .map(|i| [i as f32 / f.vertices.len() as f32, 0.25, 0.75, 1.])
                .collect(),
        );
    }
    let face = cap(&m);
    let p = plan(
        &m,
        &operation(face, "port", 0.15, 4, opening_rim::Profile::Round),
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    closed(&out);
    for id in &p.output_roles["modified_faces"] {
        let f = &out.faces[id];
        for (i, v) in f.vertices.iter().enumerate() {
            let [x, y, z] = out.vertices[v];
            let expected = [x + z, y + 2. * z];
            for k in 0..2 {
                assert!((f.corner_uvs[i][k] - expected[k]).abs() < 2e-5);
                assert!(
                    (out.game_attributes.uv1[id][i][k] - expected[k] * [2., 3.][k]).abs() < 5e-5
                );
            }
        }
    }
    let start = m.faces[&face].hole_starts[1] as usize;
    let count = m.faces[&face].rings().unwrap()[2].len();
    for (index, id) in p.output_roles["rim_faces"].iter().enumerate() {
        let i = index / 4;
        let j = (i + 1) % count;
        let c = &m.game_attributes.colors[&face];
        assert_eq!(
            out.game_attributes.colors[id],
            [c[start + j], c[start + i], c[start + i], c[start + j]]
        );
        assert_eq!(out.game_attributes.uv1[id], out.faces[id].corner_uvs);
    }
    for (id, f) in &m.faces {
        if !p.output_roles["modified_faces"].contains(id) {
            assert_eq!(&out.faces[id], f);
            assert_eq!(out.game_attributes.uv1[id], m.game_attributes.uv1[id]);
            assert_eq!(out.game_attributes.colors[id], m.game_attributes.colors[id]);
        }
    }
    // Partial touched charts fail before publication.
    m.game_attributes.colors.remove(&face);
    assert!(
        plan(
            &m,
            &operation(face, "port", 0.15, 4, opening_rim::Profile::Round)
        )
        .is_err()
    );
}
#[test]
fn rotated_caps_work_and_unresolved_far_origin_widths_reject() {
    let mut m = prism(vec![("port", concave())]);
    let face = cap(&m);
    for q in m.vertices.values_mut() {
        let [x, y, z] = q.map(f64::from);
        let a = 0.6 * y - 0.8 * z;
        *q = [
            (0.6 * x - 0.8 * a + 7.) as f32,
            (0.8 * x + 0.6 * a - 4.) as f32,
            (0.8 * y + 0.6 * z + 11.) as f32,
        ];
    }
    let out = evaluate_reference(
        &plan(
            &m,
            &operation(face, "port", 0.25, 4, opening_rim::Profile::Round),
        )
        .unwrap(),
    )
    .unwrap();
    closed(&out);
    let mut far = prism(vec![("port", concave())]);
    let face = cap(&far);
    for q in far.vertices.values_mut() {
        q[0] += 1e6;
    }
    let err = plan(
        &far,
        &operation(face, "port", 0.2, 4, opening_rim::Profile::Round),
    )
    .unwrap_err();
    assert!(err.to_string().contains("f32 rounding"), "{err}");
}
#[test]
fn concave_offset_edge_collapse_and_outer_boundary_collision_reject() {
    let m = prism(vec![(
        "port",
        ProfileShape::Polygon {
            points: vec![
                [-2., -2.],
                [2., -2.],
                [2., 2.],
                [0.5, 2.],
                [0.5, 0.],
                [-0.5, 0.],
                [-0.5, 2.],
                [-2., 2.],
            ],
        },
    )]);
    let face = cap(&m);
    assert!(
        plan(
            &m,
            &operation(face, "port", 0.6, 1, opening_rim::Profile::Chamfer)
        )
        .is_err()
    );
    let m = prism(vec![(
        "port",
        ProfileShape::Circle {
            center: [4.5, 0.],
            radius: 1.,
            segments: 12,
        },
    )]);
    assert!(
        plan(
            &m,
            &operation(cap(&m), "port", 0.6, 1, opening_rim::Profile::Chamfer)
        )
        .is_err()
    );
}

#[test]
fn varying_color_charts_preserve_opaque_alpha_through_sequential_rotated_rims() {
    let mut m = prism(vec![
        (
            "circle",
            ProfileShape::Circle {
                center: [-2.5, 0.],
                radius: 1.,
                segments: 8,
            },
        ),
        (
            "slot",
            ProfileShape::Slot {
                center: [1.5, 0.],
                length: 3.,
                width: 1.,
                segments: 3,
            },
        ),
    ]);
    let face = cap(&m);
    for (&id, f) in &m.faces {
        m.game_attributes.colors.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    let [x, y, z] = m.vertices[v];
                    [(x + 6.) / 12., (y + 5.) / 10., z / 3., 1.]
                })
                .collect(),
        );
    }
    for q in m.vertices.values_mut() {
        let [x, y, z] = q.map(f64::from);
        let a = 0.6 * y - 0.8 * z;
        *q = [
            (0.6 * x - 0.8 * a + 7.) as f32,
            (0.8 * x + 0.6 * a - 4.) as f32,
            (0.8 * y + 0.6 * z + 11.) as f32,
        ];
    }
    for hole in ["circle", "slot"] {
        m = evaluate_reference(
            &plan(
                &m,
                &operation(face, hole, 0.15, 4, opening_rim::Profile::Round),
            )
            .unwrap(),
        )
        .unwrap();
        assert!(
            m.game_attributes
                .colors
                .values()
                .flatten()
                .all(|c| c[3] == 1.)
        );
    }
    closed(&m);
}

#[test]
fn concave_outer_caps_and_either_prismatic_mouth_are_supported() {
    let m = prism_with_outer(
        ProfileShape::Polygon {
            points: vec![
                [-6., -5.],
                [6., -5.],
                [6., 2.],
                [3., 2.],
                [3., 5.],
                [-6., 5.],
            ],
        },
        vec![("port", concave())],
    );
    for (&face, f) in &m.faces {
        if f.hole_names == ["port"] {
            let p = plan(
                &m,
                &operation(face, "port", 0.15, 1, opening_rim::Profile::Chamfer),
            )
            .unwrap();
            let out = evaluate_reference(&p).unwrap();
            closed(&out);
            assert_eq!(p.output_roles["rim_faces"].len(), 6);
        }
    }
}

#[test]
fn enormous_outer_cap_cannot_hide_a_skewed_small_bore() {
    let mut m = prism_with_outer(
        ProfileShape::Rectangle {
            center: [0.; 2],
            size: [1_000.; 2],
        },
        vec![(
            "port",
            ProfileShape::Rectangle {
                center: [0.; 2],
                size: [4.; 2],
            },
        )],
    );
    let face = cap(&m);
    plan(
        &m,
        &operation(face, "port", 0.15, 1, opening_rim::Profile::Chamfer),
    )
    .unwrap();
    let bottom = m
        .faces
        .iter()
        .find(|(_, f)| {
            f.hole_names == ["port"] && f.vertices.iter().all(|v| m.vertices[v][2] == 0.)
        })
        .unwrap()
        .1
        .rings()
        .unwrap()[1]
        .to_vec();
    for v in bottom {
        m.vertices.get_mut(&v).unwrap()[0] += 0.00002;
    }
    validate(&m).unwrap();
    let error = plan(
        &m,
        &operation(face, "port", 0.15, 1, opening_rim::Profile::Chamfer),
    )
    .unwrap_err();
    assert!(error.to_string().contains("perpendicular bore"), "{error}");
}
