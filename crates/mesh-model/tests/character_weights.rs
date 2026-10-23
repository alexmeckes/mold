use mesh_model::{assembly::Frame, character_skin::*, character_weights::*, *};
use std::collections::BTreeMap;
fn plane() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Plane { size: [2.; 2] }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn rig(m: &PolyMesh, count: usize, weights: Vec<Vec<Influence>>) -> Definition {
    bind(
        m,
        7,
        (0..count)
            .map(|i| Bone {
                name: format!("b{i}"),
                parent: None,
                rest_local: Frame::default(),
            })
            .collect(),
        weights,
    )
    .unwrap()
}
fn weights(values: &[(u32, f32)]) -> Vec<Influence> {
    values
        .iter()
        .map(|&(bone, weight)| Influence { bone, weight })
        .collect()
}
fn weight(d: &Definition, vertex: usize, bone: u32) -> f32 {
    d.weights[vertex]
        .iter()
        .find(|v| v.bone == bone)
        .map_or(0., |v| v.weight)
}
fn paint() -> WeightPaint {
    WeightPaint {
        seeds: vec![0],
        radius: 4.,
        bone: 1,
        target_weight: 1.,
        strength: 1.,
        locked_bones: vec![],
        normalization: WeightNormalization::NormalizeUnlocked,
    }
}
#[test]
fn paint_achieves_target_connected_falloff_and_preserves_locks() {
    let m = plane();
    let d = rig(&m, 3, vec![weights(&[(0, 1.)]); 4]);
    let out = paint_weights(&m, 7, &d, &paint()).unwrap();
    assert_eq!(weight(&out, 0, 1), 1.);
    let ids: Vec<_> = m.vertices.keys().copied().collect();
    for e in m.edges.values().filter(|e| e.vertices.contains(&ids[0])) {
        let other = e.vertices.iter().find(|&&v| v != ids[0]).unwrap();
        let i = ids.iter().position(|v| v == other).unwrap();
        assert_eq!(weight(&out, i, 1), 0.5);
    }
    assert_eq!(
        out.weights
            .iter()
            .filter(|w| w.len() == 1 && w[0].bone == 0)
            .count(),
        1
    );
    assert_eq!(d.weights, vec![weights(&[(0, 1.)]); 4]);
    let locked = rig(&m, 3, vec![weights(&[(0, 0.25), (1, 0.75)]); 4]);
    let mut p = paint();
    p.bone = 2;
    p.target_weight = 0.5;
    p.radius = 0.5;
    p.locked_bones = vec![0];
    let out = paint_weights(&m, 7, &locked, &p).unwrap();
    assert_eq!(out.weights[0], weights(&[(0, 0.25), (1, 0.25), (2, 0.5)]));
    assert_eq!(out.weights[1..], locked.weights[1..]);
    p.target_weight = 1.;
    assert!(paint_weights(&m, 7, &locked, &p).is_err());
    p.target_weight = 0.5;
    p.normalization = WeightNormalization::RequireUnit;
    assert!(paint_weights(&m, 7, &locked, &p).is_err());
    assert!(paint_weights(&m, 8, &locked, &p).is_err());
}
#[test]
fn paint_does_not_cross_nearby_disconnected_layer() {
    let m = obj::import_obj(
        "v 0 0 0\nv 1 0 0\nv 0 1 0\nv 0 0 0.01\nv 1 0 0.01\nv 0 1 0.01\nf 1 2 3\nf 4 5 6\n",
        &obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh;
    let d = rig(&m, 2, vec![weights(&[(0, 1.)]); 6]);
    let out = paint_weights(&m, 7, &d, &paint()).unwrap();
    assert_eq!(out.weights[3..], d.weights[3..]);
}
#[test]
fn smoothing_is_synchronous_and_rejects_five_influences() {
    let m = plane();
    let ids: Vec<_> = m.vertices.keys().copied().collect();
    let neighbors: Vec<_> = m
        .edges
        .values()
        .filter(|e| e.vertices.contains(&ids[0]))
        .map(|e| {
            ids.iter()
                .position(|v| {
                    *v == e.vertices[0] && *v != ids[0] || *v == e.vertices[1] && *v != ids[0]
                })
                .unwrap()
        })
        .collect();
    let mut input = vec![weights(&[(0, 1.)]); 4];
    input[neighbors[0]] = weights(&[(1, 1.)]);
    let d = rig(&m, 2, input);
    let p = WeightSmooth {
        vertices: vec![0],
        factor: 1.,
        iterations: 1,
        locked_bones: vec![],
        normalization: WeightNormalization::NormalizeUnlocked,
    };
    let out = smooth_weights(&m, 7, &d, &p).unwrap();
    assert_eq!(out.weights[0], weights(&[(0, 0.5), (1, 0.5)]));
    assert_eq!(out.weights[1..], d.weights[1..]);
    let mut input = vec![weights(&[(0, 0.25), (1, 0.25), (2, 0.25), (3, 0.25)]); 4];
    input[neighbors[0]] = weights(&[(4, 1.)]);
    let d = rig(&m, 5, input);
    assert!(smooth_weights(&m, 7, &d, &p).is_err());
}
#[test]
fn mirror_uses_explicit_bone_map_snapshot_and_exact_destination_locks() {
    let m = plane();
    let mut input = vec![weights(&[(0, 1.)]); 4];
    input[0] = weights(&[(0, 0.5), (1, 0.5)]);
    input[1] = weights(&[(0, 0.25), (1, 0.75)]);
    let d = rig(&m, 3, input);
    let mut p = WeightMirror {
        pairs: vec![WeightMirrorPair {
            source: 0,
            target: 1,
        }],
        bone_map: BTreeMap::from([(0, 1), (1, 2)]),
        locked_bones: vec![0],
        normalization: WeightNormalization::NormalizeUnlocked,
    };
    let out = mirror_weights(&m, 7, &d, &p).unwrap();
    assert_eq!(
        out.weights[1],
        weights(&[(0, 0.25), (1, 0.375), (2, 0.375)])
    );
    p.bone_map.remove(&1);
    assert!(mirror_weights(&m, 7, &d, &p).is_err());
    p.bone_map = BTreeMap::from([(0, 1), (1, 0)]);
    p.locked_bones.clear();
    p.pairs.push(WeightMirrorPair {
        source: 1,
        target: 0,
    });
    let out = mirror_weights(&m, 7, &d, &p).unwrap();
    assert_eq!(out.weights[0], weights(&[(0, 0.75), (1, 0.25)]));
    assert_eq!(out.weights[1], d.weights[0]);
}
#[test]
fn corrective_inverts_canonical_rotation_and_retains_existing_morphs() {
    let m = plane();
    let d = rig(&m, 1, vec![weights(&[(0, 1.)]); 4]);
    let d = set_morph(
        &m,
        7,
        &d,
        MorphTarget {
            name: "base".into(),
            deltas: vec![MorphDelta {
                vertex: 0,
                offset: [0., 0., 0.2],
            }],
        },
    )
    .unwrap();
    let pose = Pose {
        local_transforms: vec![Frame {
            translation: [1., 2., 3.],
            rotation: [[0., 0., 1.], [0., 1., 0.], [-1., 0., 0.]],
        }],
        morph_weights: BTreeMap::from([("base".into(), 0.5)]),
    };
    let rest = *m.vertices.values().next().unwrap();
    let position = [
        1. + rest[2] + 0.1 + 0.3,
        2. + rest[1] + 0.2,
        3. - rest[0] - 0.1,
    ];
    let p = CorrectiveRequest {
        name: "fix".into(),
        targets: vec![PosedTarget {
            vertex: 0,
            position,
        }],
        max_condition_number: 10.,
        max_reconstruction_error: 1e-5,
    };
    let out = corrective_from_pose(&m, 7, &d, &pose, &p).unwrap();
    let delta = out
        .definition
        .morph_targets
        .iter()
        .find(|m| m.name == "fix")
        .unwrap()
        .deltas[0]
        .offset;
    for (a, b) in delta.into_iter().zip([0.1, 0.2, 0.3]) {
        assert!((a - b).abs() < 1e-6, "{delta:?}");
    }
    assert!(out.max_reconstruction_error < 1e-6);
    assert_eq!(out.definition.morph_targets[0], d.morph_targets[0]);
    assert!(corrective_from_pose(&m, 7, &out.definition, &pose, &p).is_err());
}
#[test]
fn corrective_rejects_singular_and_ill_conditioned_lbs() {
    let m = plane();
    let d = rig(&m, 2, vec![weights(&[(0, 0.5), (1, 0.5)]); 4]);
    let p = CorrectiveRequest {
        name: "fix".into(),
        targets: vec![PosedTarget {
            vertex: 0,
            position: [0.; 3],
        }],
        max_condition_number: 10.,
        max_reconstruction_error: 1e-5,
    };
    for angle in [std::f32::consts::PI, std::f32::consts::PI - 0.01] {
        let (s, c) = angle.sin_cos();
        let pose = Pose {
            local_transforms: vec![
                Frame::default(),
                Frame {
                    rotation: [[c, -s, 0.], [s, c, 0.], [0., 0., 1.]],
                    ..Frame::default()
                },
            ],
            ..Pose::default()
        };
        assert!(corrective_from_pose(&m, 7, &d, &pose, &p).is_err());
    }
}

#[test]
fn weight_brushes_reject_malformed_inputs_and_never_prune_locked_overflow() {
    let m = plane();
    let d = rig(&m, 5, vec![weights(&[(0, 1.)]); 4]);
    let mut p = paint();
    p.seeds = vec![0, 0];
    assert!(paint_weights(&m, 7, &d, &p).is_err());
    p.seeds = vec![0];
    p.radius = f32::NAN;
    assert!(paint_weights(&m, 7, &d, &p).is_err());
    p.radius = 1.;
    p.locked_bones = vec![0, 0];
    assert!(paint_weights(&m, 7, &d, &p).is_err());
    p.locked_bones = vec![1];
    assert!(paint_weights(&m, 7, &d, &p).is_err());
    p.locked_bones.clear();
    p.bone = 0;
    p.target_weight = 0.5;
    assert!(paint_weights(&m, 7, &d, &p).is_err()); // No authored bone for the remaining mass.
    let mut input = d.weights.clone();
    input[0] = weights(&[(0, 0.25), (1, 0.25), (2, 0.25), (3, 0.25)]);
    input[1] = weights(&[(3, 0.8), (4, 0.2)]);
    let d = rig(&m, 5, input);
    let p = WeightMirror {
        pairs: vec![WeightMirrorPair {
            source: 0,
            target: 1,
        }],
        bone_map: BTreeMap::from([(0, 0), (1, 1), (2, 2), (3, 3)]),
        locked_bones: vec![4],
        normalization: WeightNormalization::NormalizeUnlocked,
    };
    assert!(mirror_weights(&m, 7, &d, &p).is_err());
    let mut p = p;
    p.locked_bones.clear();
    p.pairs.push(WeightMirrorPair {
        source: 0,
        target: 1,
    });
    assert!(mirror_weights(&m, 7, &d, &p).is_err());
}

#[test]
fn corrective_inverts_a_nonorthogonal_blend_and_reports_invalid_reconstruction_geometry() {
    let m = plane();
    let d = rig(&m, 2, vec![weights(&[(0, 0.5), (1, 0.5)]); 4]);
    let d = set_morph(
        &m,
        7,
        &d,
        MorphTarget {
            name: "base".into(),
            deltas: vec![MorphDelta {
                vertex: 0,
                offset: [0.1, 0., 0.],
            }],
        },
    )
    .unwrap();
    let pose = Pose {
        local_transforms: vec![
            Frame::default(),
            Frame {
                rotation: [[0., -1., 0.], [1., 0., 0.], [0., 0., 1.]],
                ..Frame::default()
            },
        ],
        morph_weights: BTreeMap::from([("base".into(), 0.5)]),
    };
    let rest = *m.vertices.values().next().unwrap();
    let desired = [rest[0] + 0.25, rest[1] + 0.1, rest[2] + 0.3];
    let target = [
        (desired[0] - desired[1]) * 0.5,
        (desired[0] + desired[1]) * 0.5,
        desired[2],
    ];
    let p = CorrectiveRequest {
        name: "fix".into(),
        targets: vec![PosedTarget {
            vertex: 0,
            position: target,
        }],
        max_condition_number: 10.,
        max_reconstruction_error: 1e-5,
    };
    let out = corrective_from_pose(&m, 7, &d, &pose, &p).unwrap();
    let offset = out.definition.morph_targets.last().unwrap().deltas[0].offset;
    for (a, b) in offset.into_iter().zip([0.2, 0.1, 0.3]) {
        assert!((a - b).abs() < 1e-6, "{offset:?}");
    }
    assert!(out.max_condition_number > 1.5);
    let d = rig(&m, 1, vec![weights(&[(0, 1.)]); 4]);
    let p = CorrectiveRequest {
        name: "collapse".into(),
        targets: vec![PosedTarget {
            vertex: 0,
            position: *m.vertices.values().nth(1).unwrap(),
        }],
        ..p
    };
    let out = corrective_from_pose(&m, 7, &d, &Pose::default(), &p).unwrap();
    assert!(!out.pose_report.geometry_valid);
    assert!(!out.pose_report.collapsed_triangles.is_empty());
}

#[test]
fn mirror_bone_map_roundtrips_inside_nested_tagged_requests_and_rejects_noncanonical_keys() {
    #[derive(serde::Serialize, serde::Deserialize)]
    #[serde(tag = "command", rename_all = "snake_case")]
    enum Request {
        Character { request: CharacterRequest },
    }
    #[derive(serde::Serialize, serde::Deserialize)]
    #[serde(tag = "kind", rename_all = "snake_case")]
    enum CharacterRequest {
        MirrorWeights { params: WeightMirror },
    }
    let params = WeightMirror {
        pairs: vec![WeightMirrorPair {
            source: 0,
            target: 1,
        }],
        bone_map: BTreeMap::from([(0, 1), (1, 0)]),
        locked_bones: vec![],
        normalization: WeightNormalization::NormalizeUnlocked,
    };
    let wire = serde_json::to_value(Request::Character {
        request: CharacterRequest::MirrorWeights { params },
    })
    .unwrap();
    let Request::Character {
        request: CharacterRequest::MirrorWeights { params },
    } = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(params.bone_map, BTreeMap::from([(0, 1), (1, 0)]));
    for key in ["01", "+1", "-1", "4294967296"] {
        let mut bad = wire.clone();
        bad["request"]["params"]["bone_map"] = serde_json::json!({key:0});
        assert!(serde_json::from_value::<Request>(bad).is_err(), "{key}");
    }
}
