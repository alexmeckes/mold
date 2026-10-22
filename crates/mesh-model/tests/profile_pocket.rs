use mesh_model::*;
use std::collections::BTreeMap;

fn box_mesh() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [8., 6., 4.] }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn face_at(m: &PolyMesh, z: f32) -> FaceId {
    *m.faces
        .iter()
        .find(|(_, f)| f.vertices.iter().all(|v| m.vertices[v][2] == z))
        .unwrap()
        .0
}
fn params(
    profile: ProfileShape,
    termination: profile_pocket::Termination,
) -> profile_pocket::Params {
    profile_pocket::Params {
        anchor: [0., 0., 2.],
        tangent: [1., 0., 0.],
        profile,
        termination,
        name: "opening".into(),
    }
}
fn rectangle() -> ProfileShape {
    ProfileShape::Rectangle {
        center: [0.; 2],
        size: [2., 2.],
    }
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
    validate(m).unwrap();
    let mut incidence = BTreeMap::new();
    for f in m.faces.values() {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let a = f.vertices[i];
            let b = f.vertices[j];
            let mut key = [a, b];
            key.sort();
            incidence.entry(key).or_insert(Vec::new()).push(a < b);
        }
    }
    assert!(incidence.values().all(|v| v.len() == 2 && v[0] != v[1]));
}
fn run(m: &PolyMesh, p: profile_pocket::Params) -> OperationPlan {
    plan(
        m,
        &Operation::ProfilePocket {
            face: face_at(m, 2.),
            params: p,
        },
    )
    .unwrap()
}

#[test]
fn blind_concave_polygon_edits_the_original_solid_with_predicted_volume() {
    let m = box_mesh();
    let before = m.clone();
    let polygon = ProfileShape::Polygon {
        points: vec![
            [-2., -1.],
            [2., -1.],
            [2., 1.],
            [0., 1.],
            [0., 0.],
            [-2., 0.],
        ],
    };
    let p = run(
        &m,
        params(polygon, profile_pocket::Termination::Blind { depth: 1.25 }),
    );
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(m, before);
    closed(&out);
    assert!((volume(&out) - (192. - 6. * 1.25)).abs() < 1e-6);
    assert_eq!(p.output_roles["rim"], vec![face_at(&m, 2.)]);
    assert_eq!(p.output_roles["floor"].len(), 1);
    assert_eq!(p.output_roles["walls"].len(), 6);
    assert_eq!(p.edge_roles["rim"].len(), 6);
    for f in &p.output_roles["walls"] {
        assert_eq!(p.provenance[f], vec![face_at(&m, 2.)]);
    }
}

#[test]
fn through_slot_has_paired_rims_no_floor_and_exact_sampled_volume() {
    let m = box_mesh();
    let slot = ProfileShape::Slot {
        center: [0.; 2],
        length: 4.,
        width: 2.,
        segments: 8,
    };
    let flat = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile {
                profile: Profile {
                    outer: slot.clone(),
                    holes: vec![],
                },
            }),
        )
        .unwrap(),
    )
    .unwrap();
    let f = flat.faces.values().next().unwrap();
    let area: f64 = (0..f.vertices.len())
        .map(|i| {
            let a = flat.vertices[&f.vertices[i]];
            let b = flat.vertices[&f.vertices[(i + 1) % f.vertices.len()]];
            (f64::from(a[0]) * f64::from(b[1]) - f64::from(a[1]) * f64::from(b[0])) / 2.
        })
        .sum();
    let p = run(
        &m,
        params(
            slot,
            profile_pocket::Termination::Through {
                exit_face: face_at(&m, -2.),
            },
        ),
    );
    let out = evaluate_reference(&p).unwrap();
    closed(&out);
    assert!((volume(&out) - (192. - area * 4.)).abs() < 1e-5);
    assert!(p.output_roles["floor"].is_empty());
    assert_eq!(p.output_roles["exit_rim"], vec![face_at(&m, -2.)]);
    assert_eq!(out.faces[&face_at(&m, -2.)].hole_names, ["opening"]);
}

#[test]
fn charts_colors_shading_and_old_edge_policies_are_preserved() {
    let mut m = box_mesh();
    let face = face_at(&m, 2.);
    m.faces.get_mut(&face).unwrap().material = 7;
    m.faces.get_mut(&face).unwrap().shading = FaceShading::Smooth;
    m.game_attributes
        .uv1
        .insert(face, vec![[0., 0.], [2., 0.], [2., 2.], [0., 2.]]);
    m.game_attributes.colors.insert(
        face,
        vec![
            [0., 0., 0., 1.],
            [1., 0., 0., 1.],
            [1., 1., 0., 1.],
            [0., 1., 0., 1.],
        ],
    );
    let edge = *m.edges.keys().next().unwrap();
    m.edges.get_mut(&edge).unwrap().seam = true;
    m.edges.get_mut(&edge).unwrap().crease = 0.375;
    let p = run(
        &m,
        params(
            rectangle(),
            profile_pocket::Termination::Blind { depth: 1. },
        ),
    );
    let out = evaluate_reference(&p).unwrap();
    closed(&out);
    let f = &out.faces[&face];
    assert_eq!(&f.corner_uvs[..4], &m.faces[&face].corner_uvs);
    assert_eq!(
        &out.game_attributes.uv1[&face][..4],
        &m.game_attributes.uv1[&face]
    );
    assert_eq!(
        &out.game_attributes.colors[&face][..4],
        &m.game_attributes.colors[&face]
    );
    assert_eq!(out.edges[&edge], m.edges[&edge]);
    let floor = p.output_roles["floor"][0];
    assert_eq!(out.faces[&floor].material, 7);
    assert_eq!(out.faces[&floor].shading, m.faces[&face].shading);
    for (i, v) in out.faces[&floor].vertices.iter().enumerate() {
        let pos = out.vertices[v];
        let uv = out.faces[&floor].corner_uvs[i];
        assert!((uv[0] - (pos[0] + 4.) / 8.).abs() < 1e-6);
        assert!((uv[1] - (pos[1] + 3.) / 6.).abs() < 1e-6);
        assert!((out.game_attributes.colors[&floor][i][0] - uv[0]).abs() < 1e-6);
        assert!((out.game_attributes.uv1[&floor][i][0] - 2. * uv[0]).abs() < 1e-6);
    }
    for id in &p.output_roles["walls"] {
        assert_eq!(out.faces[id].shading, FaceShading::Flat);
        assert_eq!(out.faces[id].material, 7);
        assert_eq!(out.game_attributes.uv1[id], out.faces[id].corner_uvs);
        assert_eq!(out.game_attributes.colors[id].len(), 4);
    }
}

#[test]
fn existing_holes_and_a_sequential_stepped_opening_are_supported() {
    let m = box_mesh();
    let first = run(
        &m,
        params(
            ProfileShape::Rectangle {
                center: [-2., 0.],
                size: [1., 1.],
            },
            profile_pocket::Termination::Through {
                exit_face: face_at(&m, -2.),
            },
        ),
    );
    let first = evaluate_reference(&first).unwrap();
    let mut second = params(
        ProfileShape::Rectangle {
            center: [1., 0.],
            size: [2., 2.],
        },
        profile_pocket::Termination::Blind { depth: 1. },
    );
    second.name = "seat".into();
    let second = run(&first, second);
    let floor = second.output_roles["floor"][0];
    let second = evaluate_reference(&second).unwrap();
    let mut third = params(
        ProfileShape::Rectangle {
            center: [1., 0.],
            size: [1., 1.],
        },
        profile_pocket::Termination::Through {
            exit_face: face_at(&second, -2.),
        },
    );
    third.name = "inner".into();
    let third = plan(
        &second,
        &Operation::ProfilePocket {
            face: floor,
            params: third,
        },
    )
    .unwrap();
    let out = evaluate_reference(&third).unwrap();
    closed(&out);
    assert!((volume(&out) - (192. - 4. - 4. - 3.)).abs() < 1e-6);
    assert_eq!(out.faces[&face_at(&m, 2.)].hole_names, ["opening", "seat"]);
}

#[test]
fn overlap_touching_escaping_depth_bad_exit_and_ambiguous_attributes_reject_atomically() {
    let m = box_mesh();
    let source = m.clone();
    for mut p in [
        params(
            rectangle(),
            profile_pocket::Termination::Blind { depth: 5. },
        ),
        params(
            rectangle(),
            profile_pocket::Termination::Blind { depth: 4. },
        ),
        params(
            ProfileShape::Rectangle {
                center: [3., 0.],
                size: [2., 2.],
            },
            profile_pocket::Termination::Blind { depth: 1. },
        ),
        params(
            ProfileShape::Rectangle {
                center: [4., 0.],
                size: [2., 2.],
            },
            profile_pocket::Termination::Blind { depth: 1. },
        ),
        params(
            ProfileShape::Polygon {
                points: vec![[0., 0.], [1., 1.], [0., 1.], [1., 0.]],
            },
            profile_pocket::Termination::Blind { depth: 1. },
        ),
        params(
            rectangle(),
            profile_pocket::Termination::Through {
                exit_face: face_at(&m, 2.),
            },
        ),
    ] {
        p.name = "failure".into();
        assert!(
            plan(
                &m,
                &Operation::ProfilePocket {
                    face: face_at(&m, 2.),
                    params: p
                }
            )
            .is_err()
        );
        assert_eq!(m, source);
    }
    let first = run(
        &m,
        params(
            rectangle(),
            profile_pocket::Termination::Blind { depth: 1. },
        ),
    );
    let first = evaluate_reference(&first).unwrap();
    for center in [[0., 0.], [1.5, 0.], [2., 0.]] {
        let mut p = params(
            ProfileShape::Rectangle {
                center,
                size: [2., 2.],
            },
            profile_pocket::Termination::Blind { depth: 0.5 },
        );
        p.name = "second".into();
        assert!(
            plan(
                &first,
                &Operation::ProfilePocket {
                    face: face_at(&m, 2.),
                    params: p
                }
            )
            .is_err()
        );
    }
    let mut bad = m.clone();
    bad.faces.get_mut(&face_at(&m, 2.)).unwrap().corner_uvs[2] = [0.7, 0.8];
    assert!(
        plan(
            &bad,
            &Operation::ProfilePocket {
                face: face_at(&m, 2.),
                params: params(
                    rectangle(),
                    profile_pocket::Termination::Blind { depth: 1. }
                )
            }
        )
        .is_err()
    );
}

#[test]
fn rotated_and_tilted_frames_preserve_inward_depth_and_volume() {
    for (sin, cos) in [(1., 0.), (0.6, 0.8)] {
        let mut m = box_mesh();
        let top = face_at(&m, 2.);
        let bottom = face_at(&m, -2.);
        for p in m.vertices.values_mut() {
            let [x, y, z] = *p;
            *p = [x, cos * y - sin * z, sin * y + cos * z];
        }
        let before = volume(&m);
        let mut p = params(
            rectangle(),
            profile_pocket::Termination::Blind { depth: 1. },
        );
        p.anchor = [0., -2. * sin, 2. * cos];
        let plan = plan(
            &m,
            &Operation::ProfilePocket {
                face: top,
                params: p.clone(),
            },
        )
        .unwrap();
        let out = evaluate_reference(&plan).unwrap();
        closed(&out);
        assert!((volume(&out) - (before - 4.)).abs() < 3e-6);
        p.termination = profile_pocket::Termination::Through { exit_face: bottom };
        let out = evaluate_reference(
            &mesh_model::plan(
                &m,
                &Operation::ProfilePocket {
                    face: top,
                    params: p,
                },
            )
            .unwrap(),
        )
        .unwrap();
        closed(&out);
        assert!((volume(&out) - (before - 16.)).abs() < 6e-6);
    }
}

#[test]
fn pocket_cannot_swallow_an_enclosed_void_without_crossing_its_boundary() {
    let mut outer = box_mesh();
    let mut inner = box_mesh();
    for p in inner.vertices.values_mut() {
        p[0] *= 0.125;
        p[1] /= 6.;
        p[2] = p[2] * 0.125 + 0.5;
    }
    for f in inner.faces.values_mut() {
        f.vertices.reverse();
        f.corner_uvs.reverse();
    }
    let offset = outer.next_id;
    for (v, p) in inner.vertices {
        outer.vertices.insert(VertexId(v.0 + offset), p);
    }
    for (f, mut p) in inner.faces {
        for v in &mut p.vertices {
            v.0 += offset;
        }
        outer.faces.insert(FaceId(f.0 + offset), p);
    }
    for (e, mut p) in inner.edges {
        for v in &mut p.vertices {
            v.0 += offset;
        }
        outer.edges.insert(EdgeId(e.0 + offset), p);
    }
    outer.next_id += inner.next_id;
    closed(&outer);
    let saved = outer.clone();
    assert!(
        plan(
            &outer,
            &Operation::ProfilePocket {
                face: face_at(&outer, 2.),
                params: params(
                    rectangle(),
                    profile_pocket::Termination::Blind { depth: 2. }
                )
            }
        )
        .is_err()
    );
    assert_eq!(saved, outer);
}

#[test]
fn invalid_names_and_unrepresentable_small_features_are_rejected() {
    let m = box_mesh();
    for name in ["".to_string(), "bad/name".to_string(), "a".repeat(65)] {
        let mut p = params(
            rectangle(),
            profile_pocket::Termination::Blind { depth: 1. },
        );
        p.name = name;
        assert!(
            plan(
                &m,
                &Operation::ProfilePocket {
                    face: face_at(&m, 2.),
                    params: p
                }
            )
            .is_err()
        );
    }
    let mut p = params(
        rectangle(),
        profile_pocket::Termination::Blind { depth: 1e-8 },
    );
    assert!(
        plan(
            &m,
            &Operation::ProfilePocket {
                face: face_at(&m, 2.),
                params: p.clone()
            }
        )
        .is_err()
    );
    p.termination = profile_pocket::Termination::Through {
        exit_face: FaceId(u64::MAX),
    };
    assert!(
        plan(
            &m,
            &Operation::ProfilePocket {
                face: face_at(&m, 2.),
                params: p
            }
        )
        .is_err()
    );
}

#[test]
fn thin_source_ear_cancellation_rejects_an_inaccurate_generated_chart_atomically() {
    // This is the same 8x6 rectangle as the ordinary fixture, with an extra
    // boundary point only 0.0001 from its bottom-left corner. Its affine UV0
    // field is exactly (x,y), independently of the triangulation or transfer.
    let flat = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile {
                profile: Profile {
                    outer: ProfileShape::Polygon {
                        points: vec![[-4., -3.], [-3.9999, -3.], [4., -3.], [4., 3.], [-4., 3.]],
                    },
                    holes: vec![],
                },
            }),
        )
        .unwrap(),
    )
    .unwrap();
    let source = evaluate_reference(
        &plan(
            &flat,
            &Operation::ExtrudeProfile {
                face: *flat.faces.keys().next().unwrap(),
                height: 4.,
            },
        )
        .unwrap(),
    )
    .unwrap();
    closed(&source);
    assert!((volume(&source) - 192.).abs() < 1e-6);
    let face = face_at(&source, 4.);
    for (i, vertex) in source.faces[&face].vertices.iter().enumerate() {
        let p = source.vertices[vertex];
        assert_eq!(source.faces[&face].corner_uvs[i], [p[0], p[1]]);
    }
    let saved = source.clone();
    let error = plan(
        &source,
        &Operation::ProfilePocket {
            face,
            params: params(
                rectangle(),
                profile_pocket::Termination::Blind { depth: 1. },
            ),
        },
    )
    .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("generated UV0 transfer residual"),
        "{error}"
    );
    assert_eq!(saved, source);
}
