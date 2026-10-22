use mesh_model::*;
use std::collections::BTreeMap;
fn housing() -> PolyMesh {
    let profile = Profile {
        outer: ProfileShape::Rectangle {
            center: [0.; 2],
            size: [8., 6.],
        },
        holes: vec![ProfileHole {
            name: "opening".into(),
            shape: ProfileShape::Rectangle {
                center: [0.; 2],
                size: [4., 2.],
            },
        }],
    };
    let flat = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile { profile }),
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
fn run(m: &PolyMesh, width: f32, segments: u32, profile: opening_rim::Profile) -> OperationPlan {
    plan(
        m,
        &Operation::OpeningRim {
            face: cap(m),
            hole: "opening".into(),
            width,
            segments,
            profile,
        },
    )
    .unwrap()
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
fn closed(m: &PolyMesh) {
    let mut counts = BTreeMap::new();
    for f in m.faces.values() {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let mut p = [f.vertices[i], f.vertices[j]];
            p.sort();
            *counts.entry(p).or_insert(0) += 1;
        }
    }
    assert!(counts.values().all(|n| *n == 2));
    validate(m).unwrap();
}
#[test]
fn complete_rims_are_closed_mitered_and_remove_the_predicted_volume() {
    let m = housing();
    for (profile, segments) in [
        (opening_rim::Profile::Chamfer, 1),
        (opening_rim::Profile::Round, 2),
        (opening_rim::Profile::Round, 4),
        (opening_rim::Profile::Round, 16),
    ] {
        let w = 0.25;
        let p = run(&m, w, segments, profile);
        let out = evaluate_reference(&p).unwrap();
        closed(&out);
        assert_eq!(p.output_roles["rim_faces"].len(), 4 * segments as usize);
        let mut removed = 0.;
        for s in 0..segments {
            let sample = |s: u32| {
                let t = s as f64 / segments as f64;
                if profile == opening_rim::Profile::Round {
                    let a = t * std::f64::consts::FRAC_PI_2;
                    (w as f64 * (1. - a.sin()), w as f64 * (1. - a.cos()))
                } else {
                    (w as f64 * (1. - t), w as f64 * t)
                }
            };
            let (a, z0) = sample(s);
            let (b, z1) = sample(s + 1);
            removed += (z1 - z0) * (12. * (a + b) / 2. + 4. * (a * a + a * b + b * b) / 3.);
        }
        assert!(
            (volume(&m) - volume(&out) - removed).abs() < 3e-5,
            "{} {}",
            volume(&m) - volume(&out),
            removed
        );
        for f in &p.output_roles["rim_faces"] {
            for v in &out.faces[f].vertices {
                let q = out.vertices[v];
                let d = q[0].abs() - 2.;
                let e = q[1].abs() - 1.;
                assert!((d - e).abs() < 2e-6);
                assert!(d >= -1e-6 && q[2] >= 2.75 - 1e-6);
                if profile == opening_rim::Profile::Round {
                    let r = ((d - w).powi(2) + (q[2] - 2.75).powi(2)).sqrt();
                    assert!((r - w).abs() < 2e-6);
                }
            }
        }
        let bottom = m
            .faces
            .iter()
            .find(|(_, f)| {
                !f.hole_names.is_empty() && f.vertices.iter().all(|v| m.vertices[v][2] == 0.)
            })
            .unwrap();
        assert_eq!(&out.faces[bottom.0], bottom.1);
        assert_eq!(out.faces[&cap(&out)].hole_names, ["opening"]);
    }
}
#[test]
fn retained_varying_charts_and_generated_explicit_charts() {
    let mut m = housing();
    for (&id, f) in &mut m.faces {
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| {
                let p = m.vertices[v];
                [p[0] + p[2], p[1]]
            })
            .collect();
        m.game_attributes.uv1.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    let p = m.vertices[v];
                    [p[0], p[1] + p[2]]
                })
                .collect(),
        );
        m.game_attributes.colors.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    let p = m.vertices[v];
                    [(p[0] + 4.) / 8., (p[1] + 3.) / 6., p[2] / 3., 1.]
                })
                .collect(),
        );
    }
    let remote = *m.edges.keys().next().unwrap();
    m.edges.get_mut(&remote).unwrap().seam = true;
    m.edges.get_mut(&remote).unwrap().crease = 0.63;
    let top = m.faces[&cap(&m)].vertices[4];
    let (&bore_edge, edge) = m
        .edges
        .iter()
        .find(|(_, e)| {
            e.vertices.contains(&top) && e.vertices.iter().any(|v| m.vertices[v][2] == 0.)
        })
        .unwrap();
    let bottom = *edge.vertices.iter().find(|v| **v != top).unwrap();
    m.edges.get_mut(&bore_edge).unwrap().seam = true;
    let p = run(&m, 0.25, 4, opening_rim::Profile::Round);
    let out = evaluate_reference(&p).unwrap();
    for (&id, f) in &out.faces {
        if p.output_roles["rim_faces"].contains(&id) {
            assert_eq!(out.game_attributes.uv1[&id], f.corner_uvs);
            continue;
        }
        for (i, v) in f.vertices.iter().enumerate() {
            let q = out.vertices[v];
            for (x, y) in f.corner_uvs[i].into_iter().zip([q[0] + q[2], q[1]]) {
                assert!((x - y).abs() < 2e-6);
            }
            for (x, y) in out.game_attributes.uv1[&id][i]
                .into_iter()
                .zip([q[0], q[1] + q[2]])
            {
                assert!((x - y).abs() < 2e-6);
            }
            for (x, y) in out.game_attributes.colors[&id][i].into_iter().zip([
                (q[0] + 4.) / 8.,
                (q[1] + 3.) / 6.,
                q[2] / 3.,
                1.,
            ]) {
                assert!((x - y).abs() < 2e-6);
            }
        }
    }
    assert_eq!(out.edges[&remote], m.edges[&remote]);
    assert!(out.edges.values().any(|e| e.vertices.contains(&bottom)
        && e.vertices.iter().any(|v| out.vertices[v][2] == 2.75)
        && e.seam));
    assert!(out.edges.values().any(|e| e.seam));
}
#[test]
fn unsupported_or_overlapping_edits_are_atomic() {
    let m = housing();
    let original = m.clone();
    for (width, segments, profile) in [
        (2., 4, opening_rim::Profile::Round),
        (0.2, 0, opening_rim::Profile::Round),
        (0.2, 2, opening_rim::Profile::Chamfer),
        (f32::NAN, 4, opening_rim::Profile::Round),
    ] {
        assert!(
            plan(
                &m,
                &Operation::OpeningRim {
                    face: cap(&m),
                    hole: "opening".into(),
                    width,
                    segments,
                    profile
                }
            )
            .is_err()
        );
        assert_eq!(m, original);
    }
    let mut tilted = m.clone();
    for p in tilted.vertices.values_mut() {
        p[0] += 0.2 * p[2];
    }
    validate(&tilted).unwrap();
    assert!(
        plan(
            &tilted,
            &Operation::OpeningRim {
                face: cap(&tilted),
                hole: "opening".into(),
                width: 0.2,
                segments: 4,
                profile: opening_rim::Profile::Round
            }
        )
        .is_err()
    );
    let mut partial = m.clone();
    let id = cap(&m);
    partial.game_attributes.uv1.insert(id, vec![[0.; 2]; 8]);
    assert!(
        plan(
            &partial,
            &Operation::OpeningRim {
                face: id,
                hole: "opening".into(),
                width: 0.2,
                segments: 4,
                profile: opening_rim::Profile::Round
            }
        )
        .is_err()
    );
}

#[test]
fn unresolved_tiny_width_far_origin_and_degenerate_axes_reject_atomically() {
    let m = housing();
    let face = cap(&m);
    let operation = |width| Operation::OpeningRim {
        face,
        hole: "opening".into(),
        width,
        segments: 4,
        profile: opening_rim::Profile::Round,
    };
    let error = plan(&m, &operation(1e-9)).unwrap_err().to_string();
    assert!(error.contains("f32 rounding"), "{error}");
    let mut far = m.clone();
    for p in far.vertices.values_mut() {
        p[0] += 100000.;
        p[1] += 100000.;
        p[2] += 100000.;
    }
    validate(&far).unwrap();
    let before = far.clone();
    let error = plan(&far, &operation(0.025)).unwrap_err().to_string();
    assert!(error.contains("f32 rounding"), "{error}");
    assert_eq!(before, far);
    let mut thin = m.clone();
    for p in thin.vertices.values_mut() {
        p[0] *= 1e-10;
    }
    assert!(plan(&thin, &operation(1e-12)).is_err());
}
fn rotate(q: [f32; 3]) -> [f32; 3] {
    let [x, y, z] = q.map(f64::from);
    let a = 0.6 * y - 0.8 * z;
    [
        (0.6 * x - 0.8 * a + 7.) as f32,
        (0.8 * x + 0.6 * a - 4.) as f32,
        (0.8 * y + 0.6 * z + 11.) as f32,
    ]
}
#[test]
fn rigid_orientation_and_translation_preserve_the_complete_geometry() {
    let m = housing();
    let face = cap(&m);
    let baseline = evaluate_reference(&run(&m, 0.25, 4, opening_rim::Profile::Round)).unwrap();
    let mut moved = m.clone();
    for p in moved.vertices.values_mut() {
        *p = rotate(*p);
    }
    validate(&moved).unwrap();
    let op = Operation::OpeningRim {
        face,
        hole: "opening".into(),
        width: 0.25,
        segments: 4,
        profile: opening_rim::Profile::Round,
    };
    let out = evaluate_reference(&plan(&moved, &op).unwrap()).unwrap();
    closed(&out);
    for (id, p) in &baseline.vertices {
        for (a, b) in rotate(*p).into_iter().zip(out.vertices[id]) {
            assert!((a - b).abs() < 2e-6);
        }
    }
    assert!(((volume(&m) - volume(&baseline)) - (volume(&moved) - volume(&out))).abs() < 8e-5);
}

#[test]
fn either_mouth_is_supported_and_nonrectangular_or_protected_neighborhoods_reject() {
    let m = housing();
    let bottom = *m
        .faces
        .iter()
        .find(|(_, f)| {
            !f.hole_names.is_empty() && f.vertices.iter().all(|v| m.vertices[v][2] == 0.)
        })
        .unwrap()
        .0;
    let op = |face| Operation::OpeningRim {
        face,
        hole: "opening".into(),
        width: 0.25,
        segments: 4,
        profile: opening_rim::Profile::Round,
    };
    let top = evaluate_reference(&plan(&m, &op(cap(&m))).unwrap()).unwrap();
    let out = evaluate_reference(&plan(&m, &op(bottom)).unwrap()).unwrap();
    closed(&out);
    assert!((volume(&top) - volume(&out)).abs() < 2e-5);
    let mut skewed = m.clone();
    for p in skewed.vertices.values_mut() {
        p[0] += 0.2 * p[1];
    }
    validate(&skewed).unwrap();
    assert!(plan(&skewed, &op(cap(&m))).is_err());
    let mut protected = m.clone();
    let v = m.faces[&cap(&m)].vertices[4];
    protected
        .edges
        .values_mut()
        .find(|e| e.vertices.contains(&v))
        .unwrap()
        .crease = 0.5;
    assert!(plan(&protected, &op(cap(&m))).is_err());
}

#[test]
fn legacy_rotated_rectangle_keeps_its_original_bitwise_frame_and_construction() {
    let mut m = housing();
    for q in m.vertices.values_mut() {
        let [x, y, z] = q.map(f64::from);
        let a = 0.6 * y - 0.8 * z;
        *q = [
            (0.6 * x - 0.8 * a + 7.) as f32,
            (0.8 * x + 0.6 * a - 4.) as f32,
            (0.8 * y + 0.6 * z + 11.) as f32,
        ];
    }
    let face = *m
        .faces
        .iter()
        .find(|(_, f)| {
            f.hole_names == ["opening"] && f.vertices.iter().any(|v| m.vertices[v][2] > 12.)
        })
        .unwrap()
        .0;
    let p: Vec<_> = m.faces[&face].vertices[4..]
        .iter()
        .map(|v| m.vertices[v])
        .collect();
    let sub =
        |a: [f32; 3], b: [f32; 3]| std::array::from_fn::<_, 3, _>(|k| a[k] as f64 - b[k] as f64);
    let unit = |a: [f64; 3]| {
        let length = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
        a.map(|x| x / length)
    };
    let u = unit(sub(p[1], p[0]));
    let v = unit(sub(p[3], p[0]));
    let n = [
        v[1] * u[2] - v[2] * u[1],
        v[2] * u[0] - v[0] * u[2],
        v[0] * u[1] - v[1] * u[0],
    ];
    for (profile, segments) in [
        (opening_rim::Profile::Chamfer, 1),
        (opening_rim::Profile::Round, 4),
    ] {
        let width = 0.25f32;
        let op = Operation::OpeningRim {
            face,
            hole: "opening".into(),
            width,
            segments,
            profile,
        };
        let out = evaluate_reference(&plan(&m, &op).unwrap()).unwrap();
        let actual: Vec<_> = out
            .vertices
            .iter()
            .filter(|(id, _)| !m.vertices.contains_key(id))
            .map(|(_, p)| *p)
            .collect();
        let mut expected = Vec::new();
        for s in 0..=segments {
            let t = s as f64 / segments as f64;
            let theta = t * std::f64::consts::FRAC_PI_2;
            let (offset, z) = if profile == opening_rim::Profile::Round {
                (
                    width as f64 * (1. - theta.sin()),
                    width as f64 * (1. - theta.cos()),
                )
            } else {
                (width as f64 * (1. - t), width as f64 * t)
            };
            for (point, signs) in p.iter().zip([(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)]) {
                expected.push(std::array::from_fn::<_, 3, _>(|k| {
                    (point[k] as f64 + offset * (signs.0 * u[k] + signs.1 * v[k]) - z * n[k]) as f32
                }));
            }
        }
        assert_eq!(actual, expected);
    }
}
