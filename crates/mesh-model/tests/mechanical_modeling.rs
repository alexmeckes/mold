use mesh_model::{
    mechanical::{Axis, MechanicalFeature},
    *,
};
fn apply(m: &PolyMesh, o: Operation) -> PolyMesh {
    evaluate_reference(&plan(m, &o).unwrap()).unwrap()
}
fn volume(m: &PolyMesh) -> f64 {
    let t = triangulate(m).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|f| {
            let [a, b, c] = f.map(|i| t.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
fn cube() -> PolyMesh {
    apply(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [2.; 3] }),
    )
}
fn closed(m: &PolyMesh, euler: isize) {
    let mut edges = std::collections::BTreeMap::new();
    for f in m.faces.values() {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let mut pair = [f.vertices[i], f.vertices[j]];
            pair.sort();
            *edges.entry(pair).or_insert(0) += 1;
        }
    }
    assert!(edges.values().all(|n| *n == 2));
    assert_eq!(
        m.vertices.len() as isize - m.edges.len() as isize
            + m.faces
                .values()
                .map(|f| 1 - f.hole_starts.len() as isize)
                .sum::<isize>(),
        euler
    );
}
#[test]
fn holed_and_concave_regions_inset_and_raise_with_independent_volumes() {
    for (outer, holes, base_area, cap_area, euler) in [
        (
            ProfileShape::Rectangle {
                center: [0.; 2],
                size: [10., 6.],
            },
            vec![ProfileHole {
                name: "bore".into(),
                shape: ProfileShape::Rectangle {
                    center: [0.; 2],
                    size: [2.; 2],
                },
            }],
            56.,
            46.,
            0,
        ),
        (
            ProfileShape::Polygon {
                points: vec![[0., 0.], [4., 0.], [4., 2.], [2., 2.], [2., 4.], [0., 4.]],
            },
            vec![],
            12.,
            8.25,
            2,
        ),
    ] {
        let m = apply(
            &PolyMesh::default(),
            Operation::Primitive(Primitive::Profile {
                profile: Profile { outer, holes },
            }),
        );
        let face = *m.faces.keys().next().unwrap();
        let p = plan(&m, &Operation::ExtrudeProfile { face, height: 1. }).unwrap();
        let m = evaluate_reference(&p).unwrap();
        let top = p.output_roles["top"].clone();
        let p = plan(
            &m,
            &Operation::InsetRegion {
                attribute_policy: Default::default(),
                faces: top,
                distance: 0.25,
            },
        )
        .unwrap();
        let cap = p.output_roles["cap"].clone();
        let m = evaluate_reference(&p).unwrap();
        assert!((volume(&m) - base_area).abs() < 1e-5);
        let m = apply(
            &m,
            Operation::ExtrudeRegion {
                attribute_policy: Default::default(),
                faces: cap,
                distance: 0.5,
            },
        );
        closed(&m, euler);
        assert!(
            (volume(&m) - (base_area + cap_area * 0.5)).abs() < 1e-5,
            "{}",
            volume(&m)
        );
    }
}
#[test]
fn split_face_region_merges_internal_partition_and_rejects_unsafe_offsets() {
    let m = cube();
    let face = select_normal(&m, [0., 0., 1.], 0.999).unwrap()[0];
    let f = &m.faces[&face];
    let m = apply(
        &m,
        Operation::FaceSplit {
            face,
            a: f.vertices[0],
            b: f.vertices[2],
        },
    );
    let faces = select_normal(&m, [0., 0., 1.], 0.999).unwrap();
    assert_eq!(faces.len(), 2);
    let p = plan(
        &m,
        &Operation::InsetRegion {
            attribute_policy: Default::default(),
            faces: faces.clone(),
            distance: 0.25,
        },
    )
    .unwrap();
    let m2 = evaluate_reference(&p).unwrap();
    let cap = p.output_roles["cap"].clone();
    let raised = apply(
        &m2,
        Operation::ExtrudeRegion {
            attribute_policy: Default::default(),
            faces: cap,
            distance: 0.5,
        },
    );
    closed(&raised, 2);
    assert!((volume(&raised) - 9.125).abs() < 1e-5);
    assert!(
        plan(
            &m,
            &Operation::InsetRegion {
                attribute_policy: Default::default(),
                faces,
                distance: 1.1
            }
        )
        .is_err()
    );
}
#[test]
fn counterbores_countersinks_and_hollow_bosses_match_faceted_volumes() {
    let m = apply(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [4., 4., 2.] }),
    );
    let k = 2. * 2f64.sqrt();
    for (feature, origin, axis, expected) in [
        (
            MechanicalFeature::Counterbore {
                bore_radius: 0.25,
                head_radius: 0.5,
                depth: 2.25,
                head_depth: 0.5,
                segments: 8,
            },
            [0., 0., 1.],
            Axis::NegativeZ,
            32. - k * (0.25f64.powi(2) * 2. + (0.5f64.powi(2) - 0.25f64.powi(2)) * 0.5),
        ),
        (
            MechanicalFeature::Countersink {
                bore_radius: 0.25,
                head_radius: 0.5,
                depth: 2.25,
                sink_depth: 0.5,
                segments: 8,
            },
            [0., 0., 1.],
            Axis::NegativeZ,
            32. - k * (0.25f64.powi(2) * 1.5 + 0.5 / 3. * (0.25 + 0.125 + 0.0625)),
        ),
        (
            MechanicalFeature::HollowBoss {
                outer_radius: 0.5,
                bore_radius: 0.25,
                height: 1.25,
                floor: 0.5,
                segments: 8,
            },
            [0., 0., 0.75],
            Axis::PositiveZ,
            32. + k * (0.25 - 0.0625 * 0.75),
        ),
    ] {
        let p = plan(
            &m,
            &Operation::MechanicalFeature {
                feature,
                origin,
                axis,
                material: 3,
            },
        )
        .unwrap();
        let q = evaluate_reference(&p).unwrap();
        assert!(
            (volume(&q) - expected).abs() < 1e-5,
            "{} vs {expected}",
            volume(&q)
        );
        validate(&q).unwrap();
        assert!(p.output_roles.keys().any(|n| n.ends_with(".wall")));
    }
}
#[test]
fn connected_round_fillets_share_spherical_junctions_and_converge() {
    let m = cube();
    let edges = m.edges.keys().copied().collect::<Vec<_>>();
    let r = 0.25;
    let exact = 1.5f64.powi(3)
        + 0.5 * 3. * 1.5f64.powi(2)
        + std::f64::consts::PI * r * r * 4.5
        + 4. / 3. * std::f64::consts::PI * r * r * r;
    let mut previous = 0.;
    for segments in [1, 2, 4, 8] {
        let p = plan(
            &m,
            &Operation::FilletNetwork {
                edges: edges.clone(),
                radius: r as f32,
                segments,
            },
        )
        .unwrap();
        let q = evaluate_reference(&p).unwrap();
        closed(&q, 2);
        let v = volume(&q);
        assert!(v > previous && v < exact + 1e-6);
        previous = v;
        for p in q.vertices.values() {
            let radius = p
                .iter()
                .map(|&x| {
                    let c = f64::from(x).clamp(-0.75, 0.75);
                    (f64::from(x) - c).powi(2)
                })
                .sum::<f64>()
                .sqrt();
            assert!((radius - r).abs() < 1e-6);
        }
        assert_eq!(
            p.output_roles["corner_faces"].len(),
            8 * (segments * segments) as usize
        );
    }
    assert!(exact - previous < 0.02);
    assert!(
        plan(
            &m,
            &Operation::FilletNetwork {
                edges: edges[..2].to_vec(),
                radius: 0.25,
                segments: 4
            }
        )
        .is_err()
    );
}

#[test]
fn region_rejects_disconnected_material_uv_and_protected_boundaries() {
    let m = cube();
    let top = select_normal(&m, [0., 0., 1.], 0.999).unwrap()[0];
    let f = &m.faces[&top];
    let m = apply(
        &m,
        Operation::FaceSplit {
            face: top,
            a: f.vertices[0],
            b: f.vertices[2],
        },
    );
    let faces = select_normal(&m, [0., 0., 1.], 0.999).unwrap();
    for variant in 0..3 {
        let mut bad = m.clone();
        match variant {
            0 => bad.faces.get_mut(&faces[1]).unwrap().material = 3,
            1 => {
                for uv in &mut bad.faces.get_mut(&faces[1]).unwrap().corner_uvs {
                    uv[0] += 1.;
                }
            }
            _ => {
                let vs = bad.faces[&faces[0]]
                    .vertices
                    .iter()
                    .filter(|v| bad.faces[&faces[1]].vertices.contains(v))
                    .copied()
                    .collect::<Vec<_>>();
                let e = bad
                    .edges
                    .values_mut()
                    .find(|e| e.vertices.iter().all(|v| vs.contains(v)))
                    .unwrap();
                e.crease = 1.;
            }
        }
        for inset in [true, false] {
            let op = if inset {
                Operation::InsetRegion {
                    attribute_policy: Default::default(),
                    faces: faces.clone(),
                    distance: 0.1,
                }
            } else {
                Operation::ExtrudeRegion {
                    attribute_policy: Default::default(),
                    faces: faces.clone(),
                    distance: 0.1,
                }
            };
            assert!(plan(&bad, &op).is_err());
        }
    }
    assert!(
        plan(
            &m,
            &Operation::InsetRegion {
                attribute_policy: Default::default(),
                faces: vec![],
                distance: 0.1
            }
        )
        .is_err()
    );
    let all = m.faces.keys().copied().collect();
    assert!(
        plan(
            &m,
            &Operation::ExtrudeRegion {
                attribute_policy: Default::default(),
                faces: all,
                distance: 0.1
            }
        )
        .is_err()
    );
}
#[test]
fn feature_and_fillet_rejections_do_not_modify_source() {
    let m = cube();
    let original = m.clone();
    for feature in [
        MechanicalFeature::Counterbore {
            bore_radius: 0.5,
            head_radius: 0.5,
            depth: 2.,
            head_depth: 0.5,
            segments: 8,
        },
        MechanicalFeature::HollowBoss {
            outer_radius: 0.5,
            bore_radius: 0.25,
            height: 1.,
            floor: 1.,
            segments: 8,
        },
    ] {
        assert!(
            plan(
                &m,
                &Operation::MechanicalFeature {
                    feature,
                    origin: [0.; 3],
                    axis: Axis::PositiveZ,
                    material: 0
                }
            )
            .is_err()
        );
    }
    for radius in [0., 1., f32::NAN] {
        assert!(
            plan(
                &m,
                &Operation::FilletNetwork {
                    edges: m.edges.keys().copied().collect(),
                    radius,
                    segments: 4
                }
            )
            .is_err()
        );
    }
    assert_eq!(m, original);
}

#[test]
fn inset_region_cap_can_extrude_inward_without_changing_rim() {
    let m = cube();
    let top = select_normal(&m, [0., 0., 1.], 0.999).unwrap();
    let p = plan(
        &m,
        &Operation::InsetRegion {
            attribute_policy: Default::default(),
            faces: top,
            distance: 0.25,
        },
    )
    .unwrap();
    let m = evaluate_reference(&p).unwrap();
    let q = apply(
        &m,
        Operation::ExtrudeRegion {
            attribute_policy: Default::default(),
            faces: p.output_roles["cap"].clone(),
            distance: -0.5,
        },
    );
    closed(&q, 2);
    assert!((volume(&q) - 6.875).abs() < 1e-6);
}
