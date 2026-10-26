use mesh_model::{boolean::CutSide, mechanical::MechanicalFeature, *};
use std::collections::BTreeMap;
fn apply(m: &PolyMesh, op: Operation) -> (PolyMesh, BTreeMap<String, Vec<FaceId>>) {
    let p = plan(m, &op).unwrap_or_else(|e| panic!("{op:?}: {e}"));
    (evaluate_reference(&p).unwrap(), p.output_roles)
}
fn cube() -> PolyMesh {
    apply(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [4.; 3] }),
    )
    .0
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
fn closed(m: &PolyMesh) {
    validate(m).unwrap();
    let mut counts = BTreeMap::new();
    for f in m.faces.values() {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let mut e = [f.vertices[i], f.vertices[j]];
            e.sort();
            *counts.entry(e).or_insert(0) += 1;
        }
    }
    assert!(counts.values().all(|n| *n == 2));
}
fn l_prism() -> PolyMesh {
    let (m, _) = apply(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Profile {
            profile: Profile {
                outer: ProfileShape::Polygon {
                    points: vec![
                        [-1., -1.],
                        [1., -1.],
                        [1., 0.],
                        [0., 0.],
                        [0., 1.],
                        [-1., 1.],
                    ],
                },
                holes: vec![],
            },
        }),
    );
    let f = *m.faces.keys().next().unwrap();
    apply(
        &m,
        Operation::ExtrudeProfile {
            face: f,
            height: 1.,
        },
    )
    .0
}
#[test]
fn concave_operands_support_all_modes_and_shell_orientation() {
    let source = cube();
    let cutter = l_prism();
    for (kind, expected) in [
        (BooleanKind::Difference, 61.),
        (BooleanKind::Union, 64.),
        (BooleanKind::Intersection, 3.),
    ] {
        let (m, r) = apply(
            &source,
            Operation::BooleanSolid {
                kind,
                operand: Box::new(cutter.clone()),
                operand_roles: BTreeMap::from([(
                    "l_shape".into(),
                    cutter.faces.keys().copied().collect(),
                )]),
            },
        );
        closed(&m);
        assert!((volume(&m) - expected).abs() < 1e-5, "{}", volume(&m));
        if kind == BooleanKind::Difference {
            assert!(!r["operand.l_shape"].is_empty());
        }
    }
    assert!(
        plan(
            &source,
            &Operation::Boolean {
                kind: BooleanKind::Difference,
                operand: Box::new(cutter.clone())
            }
        )
        .is_err()
    );
    let mut inverted = cutter;
    for f in inverted.faces.values_mut() {
        f.vertices.reverse();
        f.corner_uvs.reverse();
    }
    assert!(
        plan(
            &source,
            &Operation::BooleanSolid {
                kind: BooleanKind::Union,
                operand: Box::new(inverted),
                operand_roles: BTreeMap::new()
            }
        )
        .is_err()
    );
}
#[test]
fn arbitrary_plane_bisects_with_independent_volume_and_hole_caps() {
    for normal in [[0., 0., 1.], [1., 1., 1.], [1., 2., 3.], [-3., 1., 2.]] {
        for keep in [CutSide::Positive, CutSide::Negative, CutSide::Both] {
            let (m, r) = apply(
                &cube(),
                Operation::PlaneCut {
                    origin: [0.; 3],
                    normal,
                    keep,
                    cap: true,
                    cap_material: 9,
                    separation: if keep == CutSide::Both { 1. } else { 0. },
                },
            );
            closed(&m);
            assert!((volume(&m) - if keep == CutSide::Both { 64. } else { 32. }).abs() < 1e-4);
            assert!(!r["caps"].is_empty());
            assert!(r["caps"].iter().all(|f| m.faces[f].material == 9));
        }
    }
    let (m, _) = apply(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Profile {
            profile: Profile {
                outer: ProfileShape::Rectangle {
                    center: [0.; 2],
                    size: [4.; 2],
                },
                holes: vec![ProfileHole {
                    name: "bore".into(),
                    shape: ProfileShape::Rectangle {
                        center: [0.; 2],
                        size: [2.; 2],
                    },
                }],
            },
        }),
    );
    let f = *m.faces.keys().next().unwrap();
    let (m, _) = apply(
        &m,
        Operation::ExtrudeProfile {
            face: f,
            height: 4.,
        },
    );
    let (m, r) = apply(
        &m,
        Operation::PlaneCut {
            origin: [0., 0., 2.],
            normal: [1., 0., 4.],
            keep: CutSide::Negative,
            cap: true,
            cap_material: 7,
            separation: 0.,
        },
    );
    closed(&m);
    assert!((volume(&m) - 24.).abs() < 1e-4);
    assert_eq!(r["caps"].len(), 1);
    assert_eq!(m.faces[&r["caps"][0]].hole_starts.len(), 1);
}
#[test]
fn plane_cut_open_tangent_empty_and_invalid_contracts() {
    let source = cube();
    for (origin, keep, expected) in [
        ([0., 0., 2.], CutSide::Negative, 64.),
        ([0., 0., 2.], CutSide::Positive, 0.),
        ([0., 0., 3.], CutSide::Positive, 0.),
    ] {
        let (m, _) = apply(
            &source,
            Operation::PlaneCut {
                origin,
                normal: [0., 0., 1.],
                keep,
                cap: true,
                cap_material: 0,
                separation: 0.,
            },
        );
        assert!((volume(&m) - expected).abs() < 1e-5);
    }
    let (m, r) = apply(
        &source,
        Operation::PlaneCut {
            origin: [0.; 3],
            normal: [0., 0., 1.],
            keep: CutSide::Negative,
            cap: false,
            cap_material: 0,
            separation: 0.,
        },
    );
    assert!(r["caps"].is_empty());
    assert_eq!(m.faces.len(), 5);
    assert!(
        plan(
            &source,
            &Operation::PlaneCut {
                origin: [0.; 3],
                normal: [0., 0., 1.],
                keep: CutSide::Both,
                cap: true,
                cap_material: 0,
                separation: 0.
            }
        )
        .is_err()
    );
    assert!(
        plan(
            &source,
            &Operation::PlaneCut {
                origin: [0.; 3],
                normal: [0.; 3],
                keep: CutSide::Positive,
                cap: true,
                cap_material: 0,
                separation: 0.
            }
        )
        .is_err()
    );
}
#[test]
fn partial_fillets_single_turn_chain_and_cycle_remain_closed() {
    let source = cube();
    let top = select_normal(&source, [0., 0., 1.], 0.999).unwrap()[0];
    let f = &source.faces[&top];
    let edges = f
        .boundary_corner_pairs()
        .unwrap()
        .into_iter()
        .map(|(i, j)| {
            let mut e = [f.vertices[i], f.vertices[j]];
            e.sort();
            *source
                .edges
                .iter()
                .find(|(_, v)| {
                    let mut x = v.vertices;
                    x.sort();
                    x == e
                })
                .unwrap()
                .0
        })
        .collect::<Vec<_>>();
    for count in 1..=4 {
        for segments in [1, 2, 4, 8] {
            let (m, r) = apply(
                &source,
                Operation::FilletEdges {
                    edges: edges[..count].to_vec(),
                    radius: 0.25,
                    segments,
                },
            );
            closed(&m);
            assert_eq!(r["fillet_faces"].len(), count * segments as usize);
            assert!(volume(&m) < 64. && volume(&m) > 63.);
            if count == 1 {
                let removed = 4.
                    * 0.25f64.powi(2)
                    * (1.
                        - 0.5
                            * f64::from(segments)
                            * (std::f64::consts::FRAC_PI_2 / f64::from(segments)).sin());
                assert!((volume(&m) - (64. - removed)).abs() < 1e-5);
            }
        }
    }
    assert!(
        plan(
            &source,
            &Operation::FilletEdges {
                edges: source.edges.keys().copied().collect(),
                radius: 0.25,
                segments: 4
            }
        )
        .is_err()
    );
}
#[test]
fn face_local_features_follow_an_oblique_face_and_reject_bad_frames() {
    let source = apply(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [20.; 3] }),
    )
    .0;
    let (source, r) = apply(
        &source,
        Operation::PlaneCut {
            origin: [0.; 3],
            normal: [0., 3., 4.],
            keep: CutSide::Negative,
            cap: true,
            cap_material: 0,
            separation: 0.,
        },
    );
    let face = r["caps"][0];
    let feature = MechanicalFeature::Countersink {
        bore_radius: 1.25,
        head_radius: 2.5,
        depth: 15.,
        sink_depth: 2.5,
        segments: 8,
    };
    let (m, r) = apply(
        &source,
        Operation::FaceFeature {
            face,
            feature: feature.clone(),
            anchor: [0.; 3],
            tangent: [1., 0., 0.],
            offset: [0., 0., 1.25],
            material: 5,
        },
    );
    closed(&m);
    assert!(volume(&m) < volume(&source));
    assert!(!r["head.wall"].is_empty());
    assert!(
        plan(
            &source,
            &Operation::FaceFeature {
                face,
                feature,
                anchor: [0.; 3],
                tangent: [0., 3., 4.],
                offset: [0.; 3],
                material: 0
            }
        )
        .is_err()
    );
}

#[test]
fn oblique_nondyadic_frame_regression() {
    let (source, r) = apply(
        &cube(),
        Operation::PlaneCut {
            origin: [0., 0., 1.],
            normal: [0., 1., 2.],
            keep: CutSide::Negative,
            cap: true,
            cap_material: 0,
            separation: 0.,
        },
    );
    let face = r["caps"][0];
    let feature = MechanicalFeature::Countersink {
        bore_radius: 0.25,
        head_radius: 0.5,
        depth: 4.,
        sink_depth: 0.5,
        segments: 8,
    };
    let (m, r) = apply(
        &source,
        Operation::FaceFeature {
            face,
            feature: feature.clone(),
            anchor: [0., 0., 1.],
            tangent: [1., 0., 0.],
            offset: [0., 0., 0.125],
            material: 5,
        },
    );
    closed(&m);
    assert!(volume(&m) < volume(&source));
    assert!(!r["head.wall"].is_empty());
    assert!(
        plan(
            &source,
            &Operation::FaceFeature {
                face,
                feature,
                anchor: [0.; 3],
                tangent: [0., 1., 2.],
                offset: [0.; 3],
                material: 0
            }
        )
        .is_err()
    );
}

#[test]
fn intersecting_concave_operands_obey_independent_volume_identities() {
    let m = apply(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [2.; 3] }),
    )
    .0;
    let a = apply(
        &m,
        Operation::Transform {
            vertices: m.vertices.keys().copied().collect(),
            matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            offset: [0.5, 0., 0.5],
        },
    )
    .0;
    for (kind, expected) in [
        (BooleanKind::Union, 9.),
        (BooleanKind::Difference, 6.),
        (BooleanKind::Intersection, 2.),
    ] {
        let (m, _) = apply(
            &a,
            Operation::BooleanSolid {
                kind,
                operand: Box::new(l_prism()),
                operand_roles: BTreeMap::new(),
            },
        );
        closed(&m);
        assert!(
            (volume(&m) - expected).abs() < 1e-5,
            "{kind:?}: {}",
            volume(&m)
        );
    }
}
#[test]
fn fillet_protected_edges_and_mixed_face_frames_reject_without_changes() {
    let mut m = cube();
    let before = m.clone();
    let edge = *m.edges.keys().next().unwrap();
    m.edges.get_mut(&edge).unwrap().crease = 0.5;
    let adjacent = *m
        .edges
        .iter()
        .find(|(id, e)| **id != edge && e.vertices.contains(&m.edges[&edge].vertices[0]))
        .unwrap()
        .0;
    assert!(
        plan(
            &m,
            &Operation::FilletEdges {
                edges: vec![edge, adjacent],
                radius: 0.25,
                segments: 4
            }
        )
        .is_err()
    );
    m = before;
    assert!(
        mechanical::coplanar_frame_face(&m, &m.faces.keys().copied().collect::<Vec<_>>()).is_err()
    );
    assert!(mechanical::coplanar_frame_face(&m, &[]).is_err());
    let large = apply(
        &m,
        Operation::Transform {
            vertices: m.vertices.keys().copied().collect(),
            matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            offset: [100000., 0., 0.],
        },
    )
    .0;
    let top = select_normal(&large, [0., 0., 1.], 0.999).unwrap()[0];
    let err = plan(
        &large,
        &Operation::FaceFeature {
            face: top,
            feature: MechanicalFeature::Countersink {
                bore_radius: 0.25,
                head_radius: 0.5,
                depth: 5.,
                sink_depth: 1.,
                segments: 4,
            },
            anchor: [100000., 0., 2.],
            tangent: [1., 0., 0.],
            offset: [0.001, 0., 0.25],
            material: 0,
        },
    )
    .unwrap_err();
    assert!(err.to_string().contains("anchor/offset"));
    let f = select_normal(&m, [0., 0., 1.], 0.999).unwrap()[0];
    let vs = &m.faces[&f].vertices;
    let (split, _) = apply(
        &m,
        Operation::FaceSplit {
            face: f,
            a: vs[0],
            b: vs[2],
        },
    );
    let faces = select_normal(&split, [0., 0., 1.], 0.999).unwrap();
    assert!(mechanical::coplanar_frame_face(&split, &faces).is_ok());
}

#[test]
fn oblique_counterbores_and_bosses_use_the_outward_face_frame() {
    let source = apply(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [20.; 3] }),
    )
    .0;
    let (source, r) = apply(
        &source,
        Operation::PlaneCut {
            origin: [0.; 3],
            normal: [0., 3., 4.],
            keep: CutSide::Negative,
            cap: true,
            cap_material: 0,
            separation: 0.,
        },
    );
    for (feature, offset, grows, role) in [
        (
            MechanicalFeature::Counterbore {
                bore_radius: 1.25,
                head_radius: 2.5,
                depth: 15.,
                head_depth: 5.,
                segments: 4,
            },
            [0., 0., 1.25],
            false,
            "head.wall",
        ),
        (
            MechanicalFeature::HollowBoss {
                outer_radius: 2.5,
                bore_radius: 1.25,
                height: 5.,
                floor: 1.25,
                segments: 4,
            },
            [0., 0., -1.25],
            true,
            "boss.wall",
        ),
    ] {
        let (m, roles) = apply(
            &source,
            Operation::FaceFeature {
                face: r["caps"][0],
                feature,
                anchor: [0.; 3],
                tangent: [1., 0., 0.],
                offset,
                material: 7,
            },
        );
        closed(&m);
        assert_eq!(volume(&m) > volume(&source), grows);
        assert!(!roles[role].is_empty());
    }
}
