use mesh_model::character_skin::validate;
use mesh_model::{assembly::Frame, character_skin::*, *};
use std::collections::BTreeMap;
fn cage() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Plane { size: [2.; 2] }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn bone(name: &str, parent: Option<u32>, x: f32) -> Bone {
    Bone {
        name: name.into(),
        parent,
        rest_local: Frame {
            translation: [x, 0., 0.],
            ..Frame::default()
        },
    }
}
fn rig(m: &PolyMesh) -> Definition {
    bind(
        m,
        7,
        vec![bone("root", None, 0.)],
        vec![
            vec![Influence {
                bone: 0,
                weight: 2.
            }];
            m.vertices.len()
        ],
    )
    .unwrap()
}
fn near(a: [f32; 3], b: [f32; 3]) {
    for k in 0..3 {
        assert!((a[k] - b[k]).abs() < 1e-5, "{a:?} != {b:?}");
    }
}
#[test]
fn one_bone_translation_preserves_attributes_and_source() {
    let mut m = cage();
    let id = *m.faces.keys().next().unwrap();
    m.faces.get_mut(&id).unwrap().shading = FaceShading::Smooth;
    m.game_attributes
        .colors
        .insert(id, vec![[0.1, 0.2, 0.3, 1.]; 4]);
    m.game_attributes.uv1.insert(id, vec![[0.3, 0.7]; 4]);
    let source = m.clone();
    let d = rig(&m);
    let p = Pose {
        local_transforms: vec![Frame {
            translation: [3., -2., 1.],
            ..Frame::default()
        }],
        ..Pose::default()
    };
    let out = deform(&m, 7, &d, &p).unwrap();
    for (&a, b) in m.vertices.values().zip(&out.positions) {
        near(*b, [a[0] + 3., a[1] - 2., a[2] + 1.]);
    }
    assert!(out.report.geometry_valid);
    assert_eq!(out.report.max_edge_stretch, Some(1.));
    assert!(!out.report.closed_oriented_topology);
    for n in out.corner_normals.iter().flatten() {
        near(*n, [0., 0., 1.]);
    }
    assert!(
        out.corner_colors
            .iter()
            .flatten()
            .all(|v| *v == [0.1, 0.2, 0.3, 1.])
    );
    assert!(out.corner_uv1.iter().flatten().all(|v| *v == [0.3, 0.7]));
    assert_eq!(m, source);
    let roundtrip: Definition = serde_json::from_slice(&serde_json::to_vec(&d).unwrap()).unwrap();
    assert_eq!(roundtrip, d);
}
#[test]
fn two_bone_rest_inverse_bind_rotation_and_morph_order() {
    let m = cage();
    let d = bind(
        &m,
        7,
        vec![bone("root", None, 0.), bone("child", Some(0), 1.)],
        vec![
            vec![
                Influence {
                    bone: 1,
                    weight: 1.
                },
                Influence {
                    bone: 0,
                    weight: 1.
                }
            ];
            4
        ],
    )
    .unwrap();
    let rest = deform(&m, 7, &d, &Pose::default()).unwrap();
    assert_eq!(
        rest.positions,
        m.vertices.values().copied().collect::<Vec<_>>()
    );
    let rotate = Frame {
        translation: [1., 0., 0.],
        rotation: [[0., -1., 0.], [1., 0., 0.], [0., 0., 1.]],
    };
    let p = Pose {
        local_transforms: vec![Frame::default(), rotate.clone()],
        ..Pose::default()
    };
    let out = deform(&m, 7, &d, &p).unwrap();
    for (&a, b) in m.vertices.values().zip(&out.positions) {
        let rotated = [1. - a[1], a[0] - 1., a[2]];
        near(*b, std::array::from_fn(|k| (a[k] + rotated[k]) * 0.5));
    }
    assert!(out.report.geometry_valid);
    let d = set_morph(
        &m,
        7,
        &d,
        MorphTarget {
            name: "shift".into(),
            deltas: (0..4)
                .map(|vertex| MorphDelta {
                    vertex,
                    offset: [1., 0., 0.],
                })
                .collect(),
        },
    )
    .unwrap();
    let p = Pose {
        morph_weights: BTreeMap::from([("shift".into(), 1.)]),
        ..p
    };
    let morph = deform(&m, 7, &d, &p).unwrap();
    for (a, b) in out.positions.iter().zip(&morph.positions) {
        near(*b, [a[0] + 0.5, a[1] + 0.5, a[2]]);
    }
    // A rigid 180-degree turn is not called an inversion against world normals.
    let one = rig(&m);
    let p = Pose {
        local_transforms: vec![Frame {
            rotation: [[1., 0., 0.], [0., -1., 0.], [0., 0., -1.]],
            ..Frame::default()
        }],
        ..Pose::default()
    };
    assert!(deform(&m, 7, &one, &p).unwrap().report.geometry_valid);
}
#[test]
fn weights_edits_guards_and_explicit_rebind() {
    let m = cage();
    let d = rig(&m);
    assert!(validate(&m, 8, &d).is_err());
    for version in [0, 2] {
        let mut incompatible = d.clone();
        incompatible.version = version;
        assert!(validate(&m, 7, &incompatible).is_err());
    }
    let mut changed = m.clone();
    changed.vertices.values_mut().next().unwrap()[0] -= 0.1;
    assert!(validate(&changed, 7, &d).is_err());
    assert!(rebind(&changed, 8, &d).is_ok());
    let mut bad = d.clone();
    bad.weights[0][0].weight = 0.5;
    assert!(validate(&m, 7, &bad).is_err());
    for weight in [-1., f32::NAN, 0.] {
        assert!(
            edit_weights(
                &m,
                7,
                &d,
                &[WeightEdit {
                    vertex: 0,
                    influences: vec![Influence { bone: 0, weight }]
                }]
            )
            .is_err()
        );
    }
    assert!(
        edit_weights(
            &m,
            7,
            &d,
            &[WeightEdit {
                vertex: 0,
                influences: vec![Influence {
                    bone: 3,
                    weight: 1.
                }]
            }]
        )
        .is_err()
    );
    let edit = WeightEdit {
        vertex: 0,
        influences: vec![
            Influence {
                bone: 0,
                weight: 2.,
            },
            Influence {
                bone: 0,
                weight: 6.,
            },
        ],
    };
    let edited = edit_weights(&m, 7, &d, std::slice::from_ref(&edit)).unwrap();
    assert_eq!(
        edited.weights[0],
        vec![Influence {
            bone: 0,
            weight: 1.
        }]
    );
    assert!(edit_weights(&m, 7, &d, &[edit.clone(), edit]).is_err());
    let mut bad = d.clone();
    bad.bones[0].parent = Some(0);
    assert!(validate(&m, 7, &bad).is_err());
    let mut changed = m.clone();
    let f = changed.faces.values_mut().next().unwrap();
    f.vertices.rotate_left(1);
    f.corner_uvs.rotate_left(1);
    assert!(rebind(&changed, 8, &d).is_err());
    let bones = (0..5)
        .map(|i| bone(&format!("bone{i}"), None, 0.))
        .collect();
    assert!(
        bind(
            &m,
            7,
            bones,
            vec![(0..5).map(|bone| Influence { bone, weight: 1. }).collect(); 4]
        )
        .is_err()
    );
}
#[test]
fn surface_transfer_interpolates_actual_triangle_and_distance_bound() {
    let m = cage();
    let mut d = bind(
        &m,
        7,
        vec![bone("root", None, 0.), bone("tip", None, 0.)],
        vec![
            vec![Influence {
                bone: 0,
                weight: 1.
            }];
            4
        ],
    )
    .unwrap();
    for (i, p) in m.vertices.values().enumerate() {
        d.weights[i] = vec![Influence {
            bone: if p[0] > 0. { 1 } else { 0 },
            weight: 1.,
        }];
    }
    let mut target = cage();
    for p in target.vertices.values_mut() {
        p[0] *= 0.25;
        p[1] *= 0.25;
        p[2] = 0.1;
    }
    assert!(transfer_weights(&m, 7, &d, &target, 9, 0.09).is_err());
    let transferred = transfer_weights(&m, 7, &d, &target, 9, 0.11).unwrap();
    assert_eq!(transferred.binding.source_revision, 9);
    assert!(transferred.morph_targets.is_empty());
    for (p, w) in target.vertices.values().zip(transferred.weights) {
        assert_eq!(w.len(), 2);
        assert!((w[1].weight - (p[0] + 1.) * 0.5).abs() < 1e-6);
    }
    // Outside a source triangle, interpolate the nearest bounded edge, never
    // extrapolate on its infinite plane.
    let mut outside = cage();
    for p in outside.vertices.values_mut() {
        p[0] += 4.;
    }
    let transferred = transfer_weights(&m, 7, &d, &outside, 9, 5.).unwrap();
    assert!(
        transferred
            .weights
            .iter()
            .all(|w| w.len() == 1 && w[0].bone == 1)
    );
}
#[test]
fn invalid_poses_are_inspectable_closed_volume_and_step_keys() {
    let m = cage();
    let mut d = rig(&m);
    d = set_morph(
        &m,
        7,
        &d,
        MorphTarget {
            name: "reflect".into(),
            deltas: m
                .vertices
                .values()
                .enumerate()
                .map(|(i, p)| MorphDelta {
                    vertex: i as u32,
                    offset: [-2. * p[0], 0., 0.],
                })
                .collect(),
        },
    )
    .unwrap();
    let p = Pose {
        morph_weights: BTreeMap::from([("reflect".into(), 1.)]),
        ..Pose::default()
    };
    let out = deform(&m, 7, &d, &p).unwrap();
    assert!(!out.report.geometry_valid);
    assert_eq!(out.report.reversed_triangles.len(), 2);
    d.clips.push(Clip {
        name: "turn".into(),
        keys: vec![
            PoseKey {
                time: 0.,
                pose: Pose::default(),
            },
            PoseKey { time: 1., pose: p },
        ],
        events: Vec::new(),
    });
    assert!(
        sample_clip(&m, 7, &d, "turn", 0.9)
            .unwrap()
            .report
            .geometry_valid
    );
    assert!(
        !sample_clip(&m, 7, &d, "turn", 1.)
            .unwrap()
            .report
            .geometry_valid
    );
    assert!(glb(&m, 7, &d, &game::export::Options::default()).is_err());
    let collapsed = Pose {
        morph_weights: BTreeMap::from([("reflect".into(), 0.5)]),
        ..Pose::default()
    };
    let out = deform(&m, 7, &d, &collapsed).unwrap();
    assert_eq!(out.report.collapsed_triangles.len(), 2);
    assert_eq!(out.report.max_edge_stretch, None);
    assert!(out.report.intersection_check_error.is_some());
    let box_mesh = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    let d = rig(&box_mesh);
    let out = deform(&box_mesh, 7, &d, &Pose::default()).unwrap();
    assert!(out.report.closed_oriented_topology);
    assert!((out.report.rest_signed_volume - 8.).abs() < 1e-9);
    assert!(out.report.geometry_valid);
}
fn glb_parts(bytes: &[u8]) -> (serde_json::Value, &[u8]) {
    assert_eq!(&bytes[..4], b"glTF");
    assert_eq!(
        u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize,
        bytes.len()
    );
    let n = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    (
        serde_json::from_slice(&bytes[20..20 + n]).unwrap(),
        &bytes[28 + n..],
    )
}
fn floats(j: &serde_json::Value, bin: &[u8], a: usize) -> Vec<f32> {
    let a = &j["accessors"][a];
    let v = &j["bufferViews"][a["bufferView"].as_u64().unwrap() as usize];
    let start = v["byteOffset"].as_u64().unwrap() as usize;
    let len = v["byteLength"].as_u64().unwrap() as usize;
    bin[start..start + len]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect()
}
#[test]
fn glb_contains_real_skin_morph_inverse_bind_and_step_animation() {
    let m = cage();
    let mut d = bind(
        &m,
        7,
        vec![bone("root", None, 0.), bone("child", Some(0), 1.)],
        vec![
            vec![
                Influence {
                    bone: 0,
                    weight: 1.
                },
                Influence {
                    bone: 1,
                    weight: 3.
                }
            ];
            4
        ],
    )
    .unwrap();
    d = set_morph(
        &m,
        7,
        &d,
        MorphTarget {
            name: "raise".into(),
            deltas: vec![MorphDelta {
                vertex: 0,
                offset: [0., 0., 0.25],
            }],
        },
    )
    .unwrap();
    let p = Pose {
        local_transforms: vec![
            Frame::default(),
            Frame {
                translation: [1.5, 0., 0.],
                ..Frame::default()
            },
        ],
        morph_weights: BTreeMap::from([("raise".into(), 0.5)]),
    };
    d.clips.push(Clip {
        name: "wave".into(),
        keys: vec![
            PoseKey {
                time: 0.,
                pose: Pose::default(),
            },
            PoseKey { time: 1., pose: p },
        ],
        events: Vec::new(),
    });
    let bytes = glb(&m, 7, &d, &game::export::Options::default()).unwrap();
    if let Ok(path) = std::env::var("CHARACTER_SKIN_TEST_GLB_PATH") {
        std::fs::write(path, &bytes).unwrap();
    }
    let (j, bin) = glb_parts(&bytes);
    assert_eq!(j["skins"][0]["joints"], serde_json::json!([2, 3]));
    assert_eq!(j["nodes"][1]["skin"], 0);
    assert_eq!(j["nodes"][2]["children"], serde_json::json!([3]));
    let primitive = &j["meshes"][0]["primitives"][0];
    let ji = primitive["attributes"]["JOINTS_0"].as_u64().unwrap() as usize;
    assert_eq!(j["accessors"][ji]["componentType"], 5123);
    assert_eq!(j["accessors"][ji]["count"], 6);
    let wi = primitive["attributes"]["WEIGHTS_0"].as_u64().unwrap() as usize;
    for w in floats(&j, bin, wi).as_chunks::<4>().0 {
        assert_eq!(*w, [0.25, 0.75, 0., 0.]);
    }
    let ib = j["skins"][0]["inverseBindMatrices"].as_u64().unwrap() as usize;
    let values = floats(&j, bin, ib);
    assert_eq!(values.len(), 32);
    assert_eq!(values[16 + 12], -1.);
    assert_eq!(values[16 + 15], 1.);
    assert_eq!(primitive["targets"].as_array().unwrap().len(), 1);
    assert!(primitive["targets"][0]["NORMAL"].is_number());
    assert_eq!(
        j["meshes"][0]["extras"]["targetNames"],
        serde_json::json!(["raise"])
    );
    let animation = &j["animations"][0];
    assert_eq!(animation["channels"].as_array().unwrap().len(), 5);
    assert!(
        animation["samplers"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["interpolation"] == "STEP")
    );
    let morph_channel = animation["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["target"]["path"] == "weights")
        .unwrap();
    assert_eq!(morph_channel["target"]["node"], 1);
    let sampler = morph_channel["sampler"].as_u64().unwrap() as usize;
    let accessor = animation["samplers"][sampler]["output"].as_u64().unwrap() as usize;
    assert_eq!(floats(&j, bin, accessor), vec![0., 0.5]);
}
#[test]
fn posed_contact_is_reported_without_mutating_valid_rest_cage() {
    let mut m = cage();
    let other = cage();
    for (id, p) in other.vertices {
        m.vertices
            .insert(VertexId(id.0 + 100), [p[0], p[1], p[2] + 2.]);
    }
    for (id, mut f) in other.faces {
        for v in &mut f.vertices {
            v.0 += 100;
        }
        m.faces.insert(FaceId(id.0 + 100), f);
    }
    for (id, mut e) in other.edges {
        for v in &mut e.vertices {
            v.0 += 100;
        }
        m.edges.insert(EdgeId(id.0 + 100), e);
    }
    m.next_id += 100;
    mesh_model::validate(&m).unwrap();
    let weights = m
        .vertices
        .values()
        .map(|p| {
            vec![Influence {
                bone: if p[2] > 1. { 1 } else { 0 },
                weight: 1.,
            }]
        })
        .collect();
    let d = bind(
        &m,
        7,
        vec![bone("root", None, 0.), bone("upper", None, 0.)],
        weights,
    )
    .unwrap();
    let p = Pose {
        local_transforms: vec![
            Frame::default(),
            Frame {
                translation: [0., 0., -2.],
                ..Frame::default()
            },
        ],
        ..Pose::default()
    };
    let out = deform(&m, 7, &d, &p).unwrap();
    assert!(!out.report.geometry_valid);
    assert!(!out.report.intersections.is_empty());
    assert!(out.report.intersection_check_error.is_none());
    assert!(
        deform(&m, 7, &d, &Pose::default())
            .unwrap()
            .report
            .geometry_valid
    );
}
#[test]
fn glb_material_groups_preserve_vertex_weight_and_morph_correspondence() {
    let mut m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    for (i, f) in m.faces.values_mut().enumerate() {
        f.material = if i % 2 == 0 { 9 } else { 2 };
    }
    let d = bind(
        &m,
        7,
        vec![bone("even", None, 0.), bone("odd", None, 0.)],
        (0..m.vertices.len())
            .map(|i| {
                vec![Influence {
                    bone: (i % 2) as u32,
                    weight: 1.,
                }]
            })
            .collect(),
    )
    .unwrap();
    let d = set_morph(
        &m,
        7,
        &d,
        MorphTarget {
            name: "subtle".into(),
            deltas: (0..m.vertices.len())
                .map(|i| MorphDelta {
                    vertex: i as u32,
                    offset: [0., 0., (i + 1) as f32 * 0.001],
                })
                .collect(),
        },
    )
    .unwrap();
    let bytes = glb(&m, 7, &d, &game::export::Options::default()).unwrap();
    let (j, bin) = glb_parts(&bytes);
    let primitives = j["meshes"][0]["primitives"].as_array().unwrap();
    assert_eq!(primitives.len(), 2);
    for primitive in primitives {
        let positions = floats(
            &j,
            bin,
            primitive["attributes"]["POSITION"].as_u64().unwrap() as usize,
        );
        let morph = floats(
            &j,
            bin,
            primitive["targets"][0]["POSITION"].as_u64().unwrap() as usize,
        );
        let accessor =
            &j["accessors"][primitive["attributes"]["JOINTS_0"].as_u64().unwrap() as usize];
        let view = &j["bufferViews"][accessor["bufferView"].as_u64().unwrap() as usize];
        let start = view["byteOffset"].as_u64().unwrap() as usize;
        let length = view["byteLength"].as_u64().unwrap() as usize;
        let joints = bin[start..start + length]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| u16::from_le_bytes(*b))
            .collect::<Vec<_>>();
        for (i, p) in positions.as_chunks::<3>().0.iter().enumerate() {
            let source = m.vertices.values().position(|v| v == p).unwrap();
            assert_eq!(joints[i * 4], (source % 2) as u16);
            assert_eq!(morph[i * 3], 0.);
            assert_eq!(morph[i * 3 + 1], 0.);
            assert!((morph[i * 3 + 2] - (source + 1) as f32 * 0.001).abs() < 1e-8);
        }
    }
}
#[test]
fn rejects_unresolved_morph_precision_and_huge_finite_controls() {
    let m = cage();
    let d = rig(&m);
    let d = set_morph(
        &m,
        7,
        &d,
        MorphTarget {
            name: "unresolved".into(),
            deltas: vec![MorphDelta {
                vertex: 0,
                offset: [1e-10, 0., 0.],
            }],
        },
    )
    .unwrap();
    let p = Pose {
        morph_weights: BTreeMap::from([("unresolved".into(), 1.)]),
        ..Pose::default()
    };
    assert!(deform(&m, 7, &d, &p).is_err());
    assert!(
        set_morph(
            &m,
            7,
            &d,
            MorphTarget {
                name: "huge".into(),
                deltas: vec![MorphDelta {
                    vertex: 0,
                    offset: [1e20, 0., 0.]
                }]
            }
        )
        .is_err()
    );
    let p = Pose {
        local_transforms: vec![Frame {
            translation: [1e20, 0., 0.],
            ..Frame::default()
        }],
        ..Pose::default()
    };
    assert!(deform(&m, 7, &d, &p).is_err());
    let mut dangling = m.clone();
    dangling.faces.values_mut().next().unwrap().vertices[0] = VertexId(999);
    assert!(
        bind(
            &dangling,
            7,
            vec![bone("root", None, 0.)],
            vec![
                vec![Influence {
                    bone: 0,
                    weight: 1.
                }];
                4
            ]
        )
        .is_err()
    );
}
fn quaternion_rotation(q: [f64; 4]) -> [[f64; 3]; 3] {
    let [x, y, z, w] = q;
    [
        [
            1. - 2. * (y * y + z * z),
            2. * (x * y - z * w),
            2. * (x * z + y * w),
        ],
        [
            2. * (x * y + z * w),
            1. - 2. * (x * x + z * z),
            2. * (y * z - x * w),
        ],
        [
            2. * (x * z - y * w),
            2. * (y * z + x * w),
            1. - 2. * (x * x + y * y),
        ],
    ]
}
#[test]
fn accepted_near_rigid_frames_have_matching_cpu_and_decoded_glb_rest_and_pose() {
    let m = cage();
    for rotation in [
        [[1.000004, 0., 0.], [0., 1., 0.], [0., 0., 1.]],
        [[0.000004, -1., 0.], [1., 0., 0.], [0., 0., 1.]],
    ] {
        let rest = Frame {
            translation: [0.2, -0.3, 0.1],
            rotation,
        };
        rest.validate().unwrap();
        let mut d = bind(
            &m,
            7,
            vec![Bone {
                name: "root".into(),
                parent: None,
                rest_local: rest,
            }],
            vec![
                vec![Influence {
                    bone: 0,
                    weight: 1.
                }];
                4
            ],
        )
        .unwrap();
        let (s, c) = 0.3f32.sin_cos();
        let pose = Pose {
            local_transforms: vec![Frame {
                translation: [0.25, -0.1, 0.2],
                rotation: [[c, -s + 0.000002, 0.], [s, c, 0.], [0., 0., 1.]],
            }],
            ..Pose::default()
        };
        pose.local_transforms[0].validate().unwrap();
        let cpu_rest = deform(&m, 7, &d, &Pose::default()).unwrap();
        let cpu_pose = deform(&m, 7, &d, &pose).unwrap();
        assert!(cpu_pose.report.geometry_valid);
        d.clips.push(Clip {
            name: "canonical".into(),
            keys: vec![
                PoseKey {
                    time: 0.,
                    pose: Pose::default(),
                },
                PoseKey { time: 1., pose },
            ],
            events: Vec::new(),
        });
        let bytes = glb(&m, 7, &d, &game::export::Options::default()).unwrap();
        let (j, bin) = glb_parts(&bytes);
        let ibm = floats(
            &j,
            bin,
            j["skins"][0]["inverseBindMatrices"].as_u64().unwrap() as usize,
        );
        let q = std::array::from_fn(|k| j["nodes"][2]["rotation"][k].as_f64().unwrap());
        let rest_r = quaternion_rotation(q);
        let rest_t =
            std::array::from_fn::<_, 3, _>(|k| j["nodes"][2]["translation"][k].as_f64().unwrap());
        let animation = &j["animations"][0];
        let mut animated_q = [0.; 4];
        let mut animated_t = [0.; 3];
        for channel in animation["channels"].as_array().unwrap() {
            let sampler = &animation["samplers"][channel["sampler"].as_u64().unwrap() as usize];
            let data = floats(&j, bin, sampler["output"].as_u64().unwrap() as usize);
            match channel["target"]["path"].as_str().unwrap() {
                "rotation" => animated_q.copy_from_slice(
                    &data[data.len() - 4..]
                        .iter()
                        .map(|x| f64::from(*x))
                        .collect::<Vec<_>>(),
                ),
                "translation" => animated_t.copy_from_slice(
                    &data[data.len() - 3..]
                        .iter()
                        .map(|x| f64::from(*x))
                        .collect::<Vec<_>>(),
                ),
                _ => panic!("unexpected channel"),
            }
        }
        let posed_r = quaternion_rotation(animated_q);
        for (i, p) in m.vertices.values().enumerate() {
            let local = std::array::from_fn::<_, 3, _>(|r| {
                (0..3)
                    .map(|c| f64::from(ibm[c * 4 + r]) * f64::from(p[c]))
                    .sum::<f64>()
                    + f64::from(ibm[12 + r])
            });
            let decoded_rest = std::array::from_fn::<_, 3, _>(|r| {
                (rest_t[r] + (0..3).map(|c| rest_r[r][c] * local[c]).sum::<f64>()) as f32
            });
            let decoded_pose = std::array::from_fn::<_, 3, _>(|r| {
                (animated_t[r] + (0..3).map(|c| posed_r[r][c] * local[c]).sum::<f64>()) as f32
            });
            assert_eq!(cpu_rest.positions[i], *p);
            for k in 0..3 {
                assert!(
                    (decoded_rest[k] - cpu_rest.positions[i][k]).abs() < 3e-7,
                    "rest mismatch {decoded_rest:?} {:?}",
                    cpu_rest.positions[i]
                );
                assert!(
                    (decoded_pose[k] - cpu_pose.positions[i][k]).abs() < 3e-7,
                    "pose mismatch {decoded_pose:?} {:?}",
                    cpu_pose.positions[i]
                );
            }
        }
    }
}
#[test]
fn glb_rejects_encoded_inverse_bind_cancellation_beyond_mesh_feature_precision() {
    let m = cage();
    let (s, c) = std::f32::consts::FRAC_PI_4.sin_cos();
    let rest = Frame {
        translation: [1e6, 0., 0.],
        rotation: [[c, -s, 0.], [s, c, 0.], [0., 0., 1.]],
    };
    let d = bind(
        &m,
        7,
        vec![Bone {
            name: "far_pivot".into(),
            parent: None,
            rest_local: rest,
        }],
        vec![
            vec![Influence {
                bone: 0,
                weight: 1.
            }];
            4
        ],
    )
    .unwrap();
    let result = deform(&m, 7, &d, &Pose::default()).unwrap();
    assert!(result.report.geometry_valid);
    assert_eq!(
        result.positions,
        m.vertices.values().copied().collect::<Vec<_>>()
    );
    let error = glb(&m, 7, &d, &game::export::Options::default()).unwrap_err();
    assert!(
        error.to_string().contains("encoded f32 inverse bind"),
        "{error}"
    );
}
