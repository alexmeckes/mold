use mesh_model::{articulated::*, assembly::*, *};
use std::collections::BTreeMap;
fn base() -> assembly::Output {
    let m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [1.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    assembly::resolve(
        &m,
        &assembly::Spec {
            parts: vec![Part {
                name: "piece".into(),
                faces: m.faces.keys().copied().collect(),
                pivot: [0.; 3],
                sockets: BTreeMap::new(),
            }],
            instances: [("root", 0.), ("child", 2.), ("tip", 3.)]
                .into_iter()
                .map(|(name, x)| Instance {
                    name: name.into(),
                    part: "piece".into(),
                    placement: Placement::Frame {
                        frame: Frame {
                            translation: [x, 0., 0.],
                            ..Frame::default()
                        },
                    },
                })
                .collect(),
        },
    )
    .unwrap()
}
fn rig() -> Rig {
    Rig {
        links: vec![
            Link {
                instance: "tip".into(),
                parent: Some("child".into()),
                joint: None,
            },
            Link {
                instance: "child".into(),
                parent: Some("root".into()),
                joint: Some(Joint {
                    name: "slide".into(),
                    kind: JointKind::Slider { axis: [1., 0., 0.] },
                    min: 0.,
                    max: 2.,
                    default: 0.,
                }),
            },
            Link {
                instance: "root".into(),
                parent: None,
                joint: Some(Joint {
                    name: "hinge".into(),
                    kind: JointKind::Hinge {
                        axis: [0., 0., 1.],
                        pivot: [0.5, 0., 0.],
                    },
                    min: 0.,
                    max: std::f32::consts::PI,
                    default: 0.,
                }),
            },
        ],
        clips: vec![Clip {
            name: "open".into(),
            tracks: vec![Track {
                joint: "hinge".into(),
                keys: vec![
                    Keyframe {
                        time: 0.,
                        value: 0.,
                    },
                    Keyframe {
                        time: 2.,
                        value: std::f32::consts::FRAC_PI_2,
                    },
                ],
                interpolation: Interpolation::Linear,
            }],
        }],
        colliders: vec![Attachment {
            name: "tip_collider".into(),
            instance: "tip".into(),
            shape: collision::Shape::Box { size: [1.; 3] },
            frame: Frame {
                translation: [0.2, 0., 0.],
                ..Frame::default()
            },
        }],
    }
}
fn near(a: [f32; 3], b: [f32; 3]) {
    for k in 0..3 {
        assert!((a[k] - b[k]).abs() < 1e-5, "{a:?} != {b:?}");
    }
}
#[test]
fn pivot_chain_slider_and_collider_follow_pose() {
    let base = base();
    let r = rig();
    let p = pose(
        &base,
        &r,
        &BTreeMap::from([
            ("hinge".into(), std::f32::consts::FRAC_PI_2),
            ("slide".into(), 1.),
        ]),
    )
    .unwrap();
    near(
        p.assembly.instances[0].frame.transform_point([0.5, 0., 0.]),
        [0.5, 0., 0.],
    );
    near(p.assembly.instances[1].frame.translation, [0.5, 2.5, 0.]);
    near(p.assembly.instances[2].frame.translation, [0.5, 3.5, 0.]);
    let c = p.collision.unwrap();
    near(c.parts[0].bounds.min, [0., 3.2, -0.5]);
    near(c.parts[0].bounds.max, [1., 4.2, 0.5]);
    assert_eq!(p.joints["slide"].value, 1.);
    near(p.joints["hinge"].world_frame.translation, [0.5, 0., 0.]);
    let bind = pose(&base, &r, &BTreeMap::new()).unwrap();
    assert_eq!(bind.assembly, base);
}
#[test]
fn clip_sampling_and_invalid_rigs_are_atomic() {
    let base = base();
    let r = rig();
    let mid = sample_clip(&base, &r, "open", 1.).unwrap();
    assert!((mid.joints["hinge"].value - std::f32::consts::FRAC_PI_4).abs() < 1e-6);
    let end = sample_clip(&base, &r, "open", 99.).unwrap();
    assert_eq!(end.joints["hinge"].value, std::f32::consts::FRAC_PI_2);
    let before = base.clone();
    assert!(pose(&base, &r, &BTreeMap::from([("hinge".into(), 4.)])).is_err());
    assert_eq!(before, base);
    assert!(pose(&base, &r, &BTreeMap::from([("unknown".into(), 0.)])).is_err());
    let mut bad = r.clone();
    bad.links[2].parent = Some("tip".into());
    assert!(pose(&base, &bad, &BTreeMap::new()).is_err());
    bad = r.clone();
    bad.links[1].parent = Some("absent".into());
    assert!(pose(&base, &bad, &BTreeMap::new()).is_err());
    bad = r.clone();
    bad.links[2].joint.as_mut().unwrap().kind = JointKind::Hinge {
        axis: [0., 0., 2.],
        pivot: [0.; 3],
    };
    assert!(pose(&base, &bad, &BTreeMap::new()).is_err());
    bad = r.clone();
    bad.clips[0].tracks[0].keys[1].value = std::f32::consts::PI;
    assert!(pose(&base, &bad, &BTreeMap::new()).is_err());
    bad = r.clone();
    bad.clips[0].tracks[0].keys[1].time = 0.;
    assert!(pose(&base, &bad, &BTreeMap::new()).is_err());
    bad = r.clone();
    bad.colliders[0].instance = "absent".into();
    assert!(pose(&base, &bad, &BTreeMap::new()).is_err());
}
fn decode(bytes: &[u8]) -> (serde_json::Value, &[u8]) {
    let n = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    (
        serde_json::from_slice(&bytes[20..20 + n]).unwrap(),
        &bytes[28 + n..],
    )
}
fn values(root: &serde_json::Value, data: &[u8], i: usize, n: usize) -> Vec<Vec<f32>> {
    let a = &root["accessors"][i];
    let view = &root["bufferViews"][a["bufferView"].as_u64().unwrap() as usize];
    let off = view["byteOffset"].as_u64().unwrap() as usize;
    let count = a["count"].as_u64().unwrap() as usize;
    (0..count)
        .map(|j| {
            (0..n)
                .map(|k| {
                    f32::from_le_bytes(
                        data[off + (j * n + k) * 4..off + (j * n + k + 1) * 4]
                            .try_into()
                            .unwrap(),
                    )
                })
                .collect()
        })
        .collect()
}
#[test]
fn glb_preserves_hierarchy_hinge_pivot_and_animation_channels() {
    let base = base();
    let r = rig();
    let bytes = game::assembly_export::glb_articulated(
        &base,
        &r,
        &BTreeMap::new(),
        &game::export::Options::default(),
    )
    .unwrap();
    let (g, data) = decode(&bytes);
    assert_eq!(g["meshes"].as_array().unwrap().len(), 1);
    let nodes = g["nodes"].as_array().unwrap();
    assert!(nodes.iter().all(|n| n.get("matrix").is_none()));
    let idx = |name: &str| nodes.iter().position(|n| n["name"] == name).unwrap();
    let root = idx("root");
    let child_anchor = idx("child:anchor");
    assert!(
        nodes[root]["children"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!(child_anchor))
    );
    assert_eq!(
        nodes[idx("root:anchor")]["translation"],
        serde_json::json!([0.5, 0., 0.])
    );
    assert_eq!(
        nodes[root]["translation"],
        serde_json::json!([-0.5, 0., 0.])
    );
    let a = &g["animations"][0];
    let channels = a["channels"].as_array().unwrap();
    assert_eq!(channels.len(), 2);
    let c = channels
        .iter()
        .find(|c| c["target"]["node"] == idx("joint:hinge"))
        .unwrap();
    assert_eq!(c["target"]["path"], "rotation");
    let s = &a["samplers"][c["sampler"].as_u64().unwrap() as usize];
    let q = values(&g, data, s["output"].as_u64().unwrap() as usize, 4);
    near(
        [q[1][0], q[1][1], q[1][2]],
        [0., 0., std::f32::consts::FRAC_1_SQRT_2],
    );
    assert!((q[1][3] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
    let blend = (q[0]
        .iter()
        .zip(&q[1])
        .map(|(x, y)| (x + y).powi(2))
        .sum::<f32>())
    .sqrt();
    let mid = [0., 0., (q[0][2] + q[1][2]) / blend];
    assert!((mid[2] - (std::f32::consts::FRAC_PI_8).sin()).abs() < 1e-6);
}

#[test]
fn step_clips_roundtrip_and_rotated_bind_frames() {
    let mut base = base();
    let parent_rotation = Frame {
        translation: [0.; 3],
        rotation: [[1., 0., 0.], [0., 0., -1.], [0., 1., 0.]],
    };
    for instance in &mut base.instances {
        instance.frame = parent_rotation.compose(&instance.frame);
    }
    let mut r = rig();
    r.clips[0].tracks[0].interpolation = Interpolation::Step;
    let encoded = serde_json::to_string(&r).unwrap();
    assert_eq!(r, serde_json::from_str::<Rig>(&encoded).unwrap());
    let left = sample_clip(&base, &r, "open", 1.999).unwrap();
    assert_eq!(left.joints["hinge"].value, 0.);
    let right = sample_clip(&base, &r, "open", 2.).unwrap();
    assert_eq!(right.joints["hinge"].value, std::f32::consts::FRAC_PI_2);
    near(
        right.assembly.instances[1].frame.translation,
        [0.5, 0., 1.5],
    );
    let bytes = game::assembly_export::glb_articulated(
        &base,
        &r,
        &BTreeMap::new(),
        &game::export::Options::default(),
    )
    .unwrap();
    let (g, _) = decode(&bytes);
    let a = &g["animations"][0];
    assert!(
        a["samplers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["interpolation"] == "STEP")
    );
}
