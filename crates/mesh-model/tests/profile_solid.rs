use mesh_model::*;
fn source(holes: bool) -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile {
                profile: Profile {
                    outer: ProfileShape::Polygon {
                        points: vec![
                            [0., 0.],
                            [12., 0.],
                            [12., 8.],
                            [8., 8.],
                            [8., 10.],
                            [0., 10.],
                        ],
                    },
                    holes: if holes {
                        vec![ProfileHole {
                            name: "slot".into(),
                            shape: ProfileShape::Polygon {
                                points: vec![[3., 3.], [3., 5.], [6., 5.], [6., 3.]],
                            },
                        }]
                    } else {
                        vec![]
                    },
                },
            }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn volume(m: &PolyMesh) -> f64 {
    m.faces
        .values()
        .map(|f| {
            f.ring_ranges()
                .unwrap()
                .iter()
                .map(|r| {
                    let a = m.vertices[&f.vertices[r.start]].map(f64::from);
                    (r.start + 1..r.end - 1)
                        .map(|i| {
                            let b = m.vertices[&f.vertices[i]].map(f64::from);
                            let c = m.vertices[&f.vertices[i + 1]].map(f64::from);
                            (a[0] * (b[1] * c[2] - b[2] * c[1])
                                + a[1] * (b[2] * c[0] - b[0] * c[2])
                                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                                / 6.
                        })
                        .sum::<f64>()
                })
                .sum::<f64>()
        })
        .sum()
}
fn stations() -> Vec<ProfileStation> {
    vec![
        ProfileStation {
            height: 0.,
            offset: 0.,
        },
        ProfileStation {
            height: 3.,
            offset: 0.375,
        },
        ProfileStation {
            height: 3.,
            offset: 0.625,
        },
        ProfileStation {
            height: 3.5,
            offset: 0.625,
        },
    ]
}
fn check_closed(m: &PolyMesh) {
    for edge in m.edges.values() {
        let count = m
            .faces
            .values()
            .map(|f| {
                f.boundary_corner_pairs()
                    .unwrap()
                    .iter()
                    .filter(|(a, b)| {
                        let va = f.vertices[*a];
                        let vb = f.vertices[*b];
                        (va == edge.vertices[0] && vb == edge.vertices[1])
                            || (va == edge.vertices[1] && vb == edge.vertices[0])
                    })
                    .count()
            })
            .sum::<usize>();
        assert_eq!(count, 2);
    }
}
#[test]
fn concave_holed_draft_has_independent_volume_and_named_holes() {
    let m = source(true);
    let face = *m.faces.keys().next().unwrap();
    let p = plan(
        &m,
        &Operation::ProfileExtrudeDraft {
            face,
            params: ProfileExtrudeDraftParams {
                height: 3.,
                top_offset: 0.375,
            },
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert!((volume(&out) - (106. * 3. + 54. * 0.375 * 3. / 2.)).abs() < 1e-8);
    assert_eq!(
        out.faces[&p.output_roles["top"][0]].hole_names,
        vec!["slot"]
    );
    assert_eq!(p.output_roles["hole_walls.slot"].len(), 4);
    check_closed(&out);
    assert!(p.provenance.values().all(|v| v == &vec![face]));
}
#[test]
fn same_height_ledge_is_real_and_volume_is_piecewise() {
    let m = source(true);
    let face = *m.faces.keys().next().unwrap();
    let p = plan(
        &m,
        &Operation::ProfileExtrudeStepped {
            face,
            params: ProfileExtrudeSteppedParams {
                stations: stations(),
            },
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    let expected = 106. * 3. + 54. * 0.375 * 3. / 2. + (106. + 54. * 0.625) * 0.5;
    assert!((volume(&out) - expected).abs() < 1e-8);
    assert_eq!(p.output_roles["station_2"].len(), 10);
    assert!(p.output_roles["station_2"].iter().all(|f| {
        out.faces[f]
            .vertices
            .iter()
            .all(|v| out.vertices[v][2] == 3.)
    }));
    check_closed(&out);
}
#[test]
fn hollow_floor_and_through_sleeve_have_analytic_volume() {
    for floor in [0., 0.5] {
        let m = source(true);
        let face = *m.faces.keys().next().unwrap();
        let p = plan(
            &m,
            &Operation::ProfileHollow {
                face,
                params: ProfileHollowParams {
                    wall: 0.5,
                    floor,
                    stations: stations(),
                },
            },
        )
        .unwrap();
        let out = evaluate_reference(&p).unwrap();
        let expected = if floor == 0. { 27. * 3.5 } else { 134.84375 };
        assert!(
            (volume(&out) - expected).abs() < 1e-8,
            "{} != {expected}",
            volume(&out)
        );
        check_closed(&out);
        assert_eq!(p.output_roles["rim"].len(), 10);
        // A floor joins outer and hole walls; without one they are two sleeves.
        let mut remaining = out
            .vertices
            .keys()
            .copied()
            .collect::<std::collections::BTreeSet<_>>();
        let mut components = 0;
        while let Some(seed) = remaining.pop_first() {
            components += 1;
            let mut stack = vec![seed];
            while let Some(vertex) = stack.pop() {
                for face in out.faces.values().filter(|f| f.vertices.contains(&vertex)) {
                    for &neighbor in &face.vertices {
                        if remaining.remove(&neighbor) {
                            stack.push(neighbor);
                        }
                    }
                }
            }
        }
        assert_eq!(components, if floor == 0. { 2 } else { 1 });
    }
}
#[test]
fn collapse_duplicate_decreasing_and_precision_loss_reject() {
    let m = source(true);
    let before = m.clone();
    let face = *m.faces.keys().next().unwrap();
    for s in [
        vec![
            ProfileStation {
                height: 0.,
                offset: 0.,
            },
            ProfileStation {
                height: 1.,
                offset: 1.,
            },
        ],
        vec![
            ProfileStation {
                height: 0.,
                offset: 0.,
            },
            ProfileStation {
                height: 0.,
                offset: 0.,
            },
            ProfileStation {
                height: 1.,
                offset: 0.,
            },
        ],
        vec![
            ProfileStation {
                height: 0.,
                offset: 0.,
            },
            ProfileStation {
                height: 2.,
                offset: 0.,
            },
            ProfileStation {
                height: 1.,
                offset: 0.,
            },
        ],
        vec![
            ProfileStation {
                height: 0.,
                offset: 0.,
            },
            ProfileStation {
                height: 1.,
                offset: f64::from_bits(1f64.to_bits() - 1),
            },
        ],
    ] {
        assert!(
            plan(
                &m,
                &Operation::ProfileExtrudeStepped {
                    face,
                    params: ProfileExtrudeSteppedParams { stations: s }
                }
            )
            .is_err()
        );
    }
    assert_eq!(m, before);
}
#[test]
fn nonorthogonal_concave_miter_is_physical_and_side_charts_are_unit() {
    let mut m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile {
                profile: Profile {
                    outer: ProfileShape::Polygon {
                        points: vec![[0., 0.], [8., 0.], [8., 3.], [4., 6.], [4., 8.], [0., 8.]],
                    },
                    holes: vec![],
                },
            }),
        )
        .unwrap(),
    )
    .unwrap();
    let face = *m.faces.keys().next().unwrap();
    let colors = (0..6)
        .map(|i| [i as f32 / 8., 0.25, 0.75, 1.])
        .collect::<Vec<_>>();
    m.game_attributes.colors.insert(face, colors.clone());
    m.game_attributes.uv1.insert(face, vec![[0.; 2]; 6]);
    let p = plan(
        &m,
        &Operation::ProfileExtrudeDraft {
            face,
            params: ProfileExtrudeDraftParams {
                height: 2.,
                top_offset: 0.25,
            },
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    let top = &out.faces[&p.output_roles["top"][0]];
    let expected = vec![
        [-0.25, -0.25, 2.],
        [8.25, -0.25, 2.],
        [8.25, 3.125, 2.],
        [4.25, 6.125, 2.],
        [4.25, 8.25, 2.],
        [-0.25, 8.25, 2.],
    ];
    assert_eq!(
        top.vertices
            .iter()
            .map(|v| out.vertices[v])
            .collect::<Vec<_>>(),
        expected
    );
    for (i, id) in p.output_roles["outer_walls"].iter().enumerate() {
        let f = &out.faces[id];
        assert_eq!(f.corner_uvs, vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]]);
        assert_eq!(out.game_attributes.uv1[id], f.corner_uvs);
        assert_eq!(
            out.game_attributes.colors[id],
            vec![
                colors[i],
                colors[(i + 1) % 6],
                colors[(i + 1) % 6],
                colors[i]
            ]
        );
    }
    assert_eq!(
        out.game_attributes.colors[&p.output_roles["top"][0]],
        colors
    );
    let mut bottom_colors = colors.clone();
    bottom_colors.reverse();
    assert_eq!(
        out.game_attributes.colors[&p.output_roles["bottom"][0]],
        bottom_colors
    );
    check_closed(&out);
}
#[test]
fn disconnected_component_preserves_every_authored_field() {
    let mut original = source(true);
    let old_face = *original.faces.keys().next().unwrap();
    let n = original.faces[&old_face].vertices.len();
    original.faces.get_mut(&old_face).unwrap().material = 41;
    original.game_attributes.colors.insert(
        old_face,
        (0..n).map(|i| [i as f32 / 16., 0.25, 0.75, 1.]).collect(),
    );
    original
        .game_attributes
        .uv1
        .insert(old_face, (0..n).map(|i| [i as f32 / 16., 0.125]).collect());
    for (i, edge) in original.edges.values_mut().enumerate() {
        edge.seam = i % 2 == 0;
        edge.crease = 0.375;
    }
    let append = plan(
        &original,
        &Operation::AppendProfile {
            profile: Profile {
                outer: ProfileShape::Rectangle {
                    center: [24., 0.],
                    size: [6., 6.],
                },
                holes: vec![],
            },
        },
    )
    .unwrap();
    let face = append.output_roles["faces"][0];
    let with_target = evaluate_reference(&append).unwrap();
    let p = plan(
        &with_target,
        &Operation::ProfileExtrudeDraft {
            face,
            params: ProfileExtrudeDraftParams {
                height: 2.,
                top_offset: 0.25,
            },
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    for (id, vertex) in &original.vertices {
        assert_eq!(&out.vertices[id], vertex);
    }
    for (id, face) in &original.faces {
        assert_eq!(&out.faces[id], face);
    }
    for (id, edge) in &original.edges {
        assert_eq!(&out.edges[id], edge);
    }
    assert_eq!(
        out.game_attributes.colors[&old_face],
        original.game_attributes.colors[&old_face]
    );
    assert_eq!(
        out.game_attributes.uv1[&old_face],
        original.game_attributes.uv1[&old_face]
    );
}
#[test]
fn hollow_ledge_near_wall_overlap_uses_authored_f64_gap() {
    let m = source(true);
    let face = *m.faces.keys().next().unwrap();
    let before = m.clone();
    let near_wall = f64::from_bits(0.5f64.to_bits() - 1);
    for (delta, accepted) in [(near_wall, false), (0.375, true)] {
        let stations = vec![
            ProfileStation {
                height: 0.,
                offset: 0.,
            },
            ProfileStation {
                height: 2.,
                offset: 0.,
            },
            ProfileStation {
                height: 2.,
                offset: delta,
            },
            ProfileStation {
                height: 3.,
                offset: delta,
            },
        ];
        let result = plan(
            &m,
            &Operation::ProfileHollow {
                face,
                params: ProfileHollowParams {
                    wall: 0.5,
                    floor: 0.5,
                    stations,
                },
            },
        );
        assert_eq!(result.is_ok(), accepted);
        if let Ok(p) = result {
            check_closed(&evaluate_reference(&p).unwrap());
        }
    }
    assert_eq!(m, before);
}
