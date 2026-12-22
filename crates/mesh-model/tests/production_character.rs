#![forbid(unsafe_code)]

use mesh_model::{
    BooleanKind, Operation, PolyMesh, Primitive,
    assembly::Frame,
    character_skin::{
        AnimationPreset, AutoSkinOptions, Bone, CharacterSkin, Clip, Influence, InterpolationMode,
        JointLimit, MorphDelta, MorphTarget, PoseKey, RigPreset, VoxelHeatBindOptions,
        add_or_replace_morph_target, auto_bind, auto_bind_voxel_heat, bind, blend_poses_additive,
        deform, deform_mesh_dqs, evaluate_clip_pose, pose_from_bone_deltas, preset_bones,
        procedural_clip, retarget_clip, sample_pose_cubic, solve_fabrik_ik,
        validate as validate_skin, validate_clip_poses,
    },
    evaluate_reference,
    game::{
        GameOperation, Surface,
        character_base::{CharacterArchetype, CharacterBaseOptions, build_character_base},
        derived::simplify_skinned_mesh,
        quad_retopo::{QuadRetopoOptions, compute_mesh_cross_field, quad_retopo_mesh},
    },
    plan, plan_and_evaluate, validate,
};
use std::collections::BTreeMap;

fn make_box(size: [f32; 3]) -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size }),
        )
        .expect("box plan"),
    )
    .expect("box eval")
}

fn subdivide_all(mesh: &PolyMesh, segments: u32) -> PolyMesh {
    let faces = mesh.faces.keys().copied().collect();
    evaluate_reference(&plan(mesh, &Operation::SubdivideFaces { faces, segments }).unwrap())
        .unwrap()
}

fn boolean_union(a: &PolyMesh, b: &PolyMesh) -> PolyMesh {
    evaluate_reference(
        &plan(
            a,
            &Operation::BooleanSolid {
                kind: BooleanKind::Union,
                operand: Box::new(b.clone()),
                operand_roles: BTreeMap::new(),
            },
        )
        .expect("union plan"),
    )
    .expect("union eval")
}

fn bone_weight(infs: &[Influence], bone: u32) -> f32 {
    infs.iter()
        .find(|inf| inf.bone == bone)
        .map_or(0.0, |inf| inf.weight)
}

fn dist3(a: [f32; 3], b: [f32; 3]) -> f64 {
    let dx = f64::from(a[0] - b[0]);
    let dy = f64::from(a[1] - b[1]);
    let dz = f64::from(a[2] - b[2]);
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// Builds a closed cylinder along +Z (`z in [0, height]`, radius `r`) subdivided vertically into
/// `rings` segments and `radial_segs` around the circumference, cleanly validated.
fn make_subdivided_cylinder(r: f32, height: f32, radial_segs: u32, rings: u32) -> PolyMesh {
    let (_, raw_cyl) = plan_and_evaluate(
        &PolyMesh::default(),
        &Operation::Game(GameOperation::Create {
            surface: Surface::BezierSweep {
                control_points: [
                    [0.0, 0.0, 0.0],
                    [0.0, 0.0, height / 3.0],
                    [0.0, 0.0, 2.0 * height / 3.0],
                    [0.0, 0.0, height],
                ],
                segments: rings,
                sides: radial_segs,
                radius: [r, r],
                width: [1.0, 1.0],
                roll: [0.0, 0.0],
                up: [1.0, 0.0, 0.0],
                capped: true,
            },
            origin: [0.0, 0.0, 0.0],
            material: 0,
        }),
    )
    .expect("segmented cylinder");
    validate(&raw_cyl).expect("valid cylinder");
    raw_cyl
}

#[test]
fn voxel_heat_eliminates_cross_limb_weight_bleed_on_parallel_legs() {
    // Inverted-U biped trousers: two closely-spaced parallel vertical legs separated by a narrow
    // 0.08 air gap along X, joined ONLY at a high pelvis bridge (z in [1.15, 1.45]).
    // Left leg:  x in [-0.24, -0.04], y in [-0.10, 0.10], z in [0.0, 1.25]
    // Right leg: x in [+0.04, +0.24], y in [-0.10, 0.10], z in [0.0, 1.25]
    // Pelvis:    x in [-0.24, +0.24], y in [-0.10, 0.10], z in [1.15, 1.45]
    let make_seg_box = |size: [f32; 3], divisions: [u32; 3], origin: [f32; 3]| -> PolyMesh {
        plan_and_evaluate(
            &PolyMesh::default(),
            &Operation::Game(GameOperation::Create {
                surface: Surface::SegmentedBox { size, divisions },
                origin,
                material: 0,
            }),
        )
        .expect("segmented box")
        .1
    };
    let leg_l = make_seg_box([0.20, 0.20, 1.25], [2, 2, 8], [-0.14, 0.0, 0.625]);
    let leg_r = make_seg_box([0.20, 0.20, 1.25], [2, 2, 8], [0.14, 0.0, 0.625]);
    let pelvis = make_seg_box([0.48, 0.20, 0.30], [4, 2, 2], [0.0, 0.0, 1.30]);
    let u_mesh = boolean_union(&boolean_union(&leg_l, &leg_r), &pelvis);
    validate(&u_mesh).expect("inverted-U legs valid");

    // 5-bone anatomical leg rig: pelvis (0), thigh_l (1) -> ankle_l (2), thigh_r (3) -> ankle_r (4).
    let bones = vec![
        Bone {
            name: "pelvis".into(),
            parent: None,
            rest_local: Frame {
                translation: [0.0, 0.0, 1.32],
                ..Frame::default()
            },
        },
        Bone {
            name: "thigh_l".into(),
            parent: Some(0),
            rest_local: Frame {
                translation: [-0.14, 0.0, -0.22], // world (-0.14, 0, 1.10)
                ..Frame::default()
            },
        },
        Bone {
            name: "ankle_l".into(),
            parent: Some(1),
            rest_local: Frame {
                translation: [0.0, 0.0, -0.95], // world (-0.14, 0, 0.15)
                ..Frame::default()
            },
        },
        Bone {
            name: "thigh_r".into(),
            parent: Some(0),
            rest_local: Frame {
                translation: [0.14, 0.0, -0.22], // world (+0.14, 0, 1.10)
                ..Frame::default()
            },
        },
        Bone {
            name: "ankle_r".into(),
            parent: Some(3),
            rest_local: Frame {
                translation: [0.0, 0.0, -0.95], // world (+0.14, 0, 0.15)
                ..Frame::default()
            },
        },
    ];

    // 1. Baseline Euclidean auto_bind (bleeds across the 0.08 inner-thigh air gap!).
    let euclid_skin = auto_bind(&u_mesh, 1, bones, &AutoSkinOptions::default())
        .expect("euclidean auto_bind")
        .definition;

    // 2. Volumetric geodesic heat-diffusion skinning (air gap acts as zero-flux exterior barrier!).
    let heat_opts = VoxelHeatBindOptions {
        resolution: 56,
        diffusion_iterations: 96,
        max_influences: 4,
    };
    let heat_skin =
        auto_bind_voxel_heat(&u_mesh, &euclid_skin, &heat_opts).expect("voxel heat bind");
    validate_skin(&u_mesh, 1, &heat_skin).expect("valid voxel heat skin");

    // Inspect inner-thigh vertices on both lower legs (z in [0.10, 0.85]) right beside the air gap.
    let mut euclid_ipsi_sum = 0.0f64;
    let mut euclid_contra_max = 0.0f32;
    let mut heat_ipsi_sum = 0.0f64;
    let mut heat_contra_max = 0.0f32;
    let mut sample_count = 0usize;

    for (vi, &pos) in u_mesh.vertices.values().enumerate() {
        if pos[2] >= 0.10 && pos[2] <= 0.85 && pos[0].abs() >= 0.03 {
            let (ipsi_pair, contra_pair) = if pos[0] < 0.0 {
                ([1u32, 2u32], [3u32, 4u32])
            } else {
                ([3u32, 4u32], [1u32, 2u32])
            };
            let e_ip = bone_weight(&euclid_skin.weights[vi], ipsi_pair[0])
                + bone_weight(&euclid_skin.weights[vi], ipsi_pair[1]);
            let e_co = bone_weight(&euclid_skin.weights[vi], contra_pair[0])
                + bone_weight(&euclid_skin.weights[vi], contra_pair[1]);
            let h_ip = bone_weight(&heat_skin.weights[vi], ipsi_pair[0])
                + bone_weight(&heat_skin.weights[vi], ipsi_pair[1]);
            let h_co = bone_weight(&heat_skin.weights[vi], contra_pair[0])
                + bone_weight(&heat_skin.weights[vi], contra_pair[1]);
            euclid_ipsi_sum += f64::from(e_ip);
            euclid_contra_max = euclid_contra_max.max(e_co);
            heat_ipsi_sum += f64::from(h_ip);
            heat_contra_max = heat_contra_max.max(h_co);
            sample_count += 1;
        }
    }
    assert!(sample_count >= 20, "expected >= 20 lower-leg vertices");
    let euclid_ipsi_mean = euclid_ipsi_sum / sample_count as f64;
    let heat_ipsi_mean = heat_ipsi_sum / sample_count as f64;

    eprintln!(
        "[voxel_heat] samples={sample_count} euclid_ipsi={euclid_ipsi_mean:.4} (max_bleed={euclid_contra_max:.4}) vs heat_ipsi={heat_ipsi_mean:.4} (max_bleed={heat_contra_max:.4})"
    );
    assert!(
        heat_ipsi_mean > 0.98,
        "voxel heat must give > 0.98 ipsilateral weight across air gap, got {heat_ipsi_mean:.4}"
    );
    assert!(
        heat_contra_max < 0.02,
        "voxel heat must eliminate cross-limb bleed (< 0.02), got {heat_contra_max:.4}"
    );
    assert!(
        heat_contra_max < euclid_contra_max,
        "voxel heat bleed ({heat_contra_max:.4}) should be strictly below Euclidean bleed ({euclid_contra_max:.4})"
    );

    // Determinism check: identical output across repeated invocations.
    let heat_skin_2 = auto_bind_voxel_heat(&u_mesh, &euclid_skin, &heat_opts).unwrap();
    assert_eq!(heat_skin, heat_skin_2);
}

#[test]
fn dqs_preserves_volume_under_150_degree_wrist_twist_unlike_lbs() {
    // Subdivided arm/wrist cylinder along +Z: radius 0.25, height 1.6, 16 radial x 12 height rings.
    let arm = make_subdivided_cylinder(0.25, 1.6, 16, 12);

    let bones = vec![
        Bone {
            name: "forearm".into(),
            parent: None,
            rest_local: Frame {
                translation: [0.0, 0.0, 0.0],
                ..Frame::default()
            },
        },
        Bone {
            name: "wrist".into(),
            parent: Some(0),
            rest_local: Frame {
                translation: [0.0, 0.0, 0.8],
                ..Frame::default()
            },
        },
    ];

    // Smooth linear twist blend ramp over z in [0.40, 1.20].
    let weights: Vec<Vec<Influence>> = arm
        .vertices
        .values()
        .map(|p| {
            let w_wrist = ((p[2] - 0.40) / 0.80).clamp(0.0, 1.0);
            let w_forearm = 1.0 - w_wrist;
            if w_wrist <= 1e-5 {
                vec![Influence {
                    bone: 0,
                    weight: 1.0,
                }]
            } else if w_forearm <= 1e-5 {
                vec![Influence {
                    bone: 1,
                    weight: 1.0,
                }]
            } else {
                vec![
                    Influence {
                        bone: 0,
                        weight: w_forearm,
                    },
                    Influence {
                        bone: 1,
                        weight: w_wrist,
                    },
                ]
            }
        })
        .collect();

    let skin: CharacterSkin = bind(&arm, 1, bones, weights).expect("arm bind");
    let twist_pose = pose_from_bone_deltas(
        &skin,
        &BTreeMap::from([("wrist".to_owned(), ([0.0; 3], [0.0, 0.0, 150.0]))]),
        BTreeMap::new(),
    )
    .expect("150-deg twist pose");

    let lbs = deform(&arm, 1, &skin, &twist_pose).expect("LBS deform");
    let dqs = deform_mesh_dqs(&arm, &skin, &twist_pose).expect("DQS deform");

    let rest_vol = lbs.report.rest_signed_volume;
    let lbs_vol_ratio = lbs.report.posed_signed_volume / rest_vol;
    let dqs_vol_ratio = dqs.report.posed_signed_volume / rest_vol;

    // Measure mid-twist cross-sectional radius at z ≈ 0.80 (50/50 weight ring where candy-wrapper peaks).
    let mut rest_mid_r = 0.0f64;
    let mut lbs_mid_r = 0.0f64;
    let mut dqs_mid_r = 0.0f64;
    let mut mid_cnt = 0usize;
    for (vi, &rest_p) in arm.vertices.values().enumerate() {
        let rr = f64::from(rest_p[0]).hypot(f64::from(rest_p[1]));
        if (rest_p[2] - 0.80).abs() < 0.08 && rr > 0.15 {
            let lp = lbs.positions[vi];
            let dp = dqs.positions[vi];
            rest_mid_r += rr;
            lbs_mid_r += f64::from(lp[0]).hypot(f64::from(lp[1]));
            dqs_mid_r += f64::from(dp[0]).hypot(f64::from(dp[1]));
            mid_cnt += 1;
        }
    }
    assert!(mid_cnt >= 8);
    rest_mid_r /= mid_cnt as f64;
    lbs_mid_r /= mid_cnt as f64;
    dqs_mid_r /= mid_cnt as f64;
    let lbs_r_ratio = lbs_mid_r / rest_mid_r;
    let dqs_r_ratio = dqs_mid_r / rest_mid_r;

    eprintln!(
        "[dqs_twist 150deg] rest_vol={rest_vol:.5} lbs_ratio={lbs_vol_ratio:.4} (r_ratio={lbs_r_ratio:.4}) vs dqs_ratio={dqs_vol_ratio:.4} (r_ratio={dqs_r_ratio:.4})"
    );
    assert!(
        lbs_r_ratio < 0.35,
        "LBS should exhibit candy-wrapper pinch at 150° twist (r_ratio={lbs_r_ratio:.4})"
    );
    assert!(
        dqs_r_ratio > 0.98,
        "DQS must preserve wrist radius under 150° twist (r_ratio={dqs_r_ratio:.4})"
    );
    assert!(
        dqs_vol_ratio > 0.95,
        "DQS must preserve > 95% volume under 150° twist (got {dqs_vol_ratio:.4})"
    );
    assert!(
        dqs_vol_ratio > lbs_vol_ratio + 0.15,
        "DQS volume ratio ({dqs_vol_ratio:.4}) must substantially beat LBS ({lbs_vol_ratio:.4})"
    );
    assert!(
        dqs.report.geometry_valid,
        "DQS mesh must remain valid & intersection-free"
    );
}

#[test]
fn fabrik_ik_solves_five_bone_chain_and_enforces_joint_limits() {
    // 5-bone chain (6 joints), each bone length 1.0 along +Z.
    let chain = [
        [0.0, 0.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, 2.0],
        [0.0, 0.0, 3.0],
        [0.0, 0.0, 4.0],
        [0.0, 0.0, 5.0],
    ];

    // 1. Unconstrained interior target in 3D space.
    let target = [1.8, 1.2, 2.6];
    let res = solve_fabrik_ik(&chain, target, None, 64, 1e-3).expect("FABRIK interior");
    assert!(
        res.reached,
        "FABRIK should reach interior target, err={}",
        res.reach_error
    );
    assert!(res.reach_error <= 1e-3);
    assert!(!res.clamped);
    assert!(
        dist3(res.positions[0], chain[0]) < 1e-6,
        "root must stay pinned"
    );
    for i in 0..5 {
        let len = dist3(res.positions[i], res.positions[i + 1]);
        assert!((len - 1.0).abs() < 1e-4, "bone {i} length drift: {len}");
    }

    // 2. Collinear retracted target along +Z (tests deterministic symmetry breaking).
    let retracted =
        solve_fabrik_ik(&chain, [0.0, 0.0, 2.5], None, 64, 1e-3).expect("FABRIK retracted");
    assert!(
        retracted.reached,
        "retracted collinear err={}",
        retracted.reach_error
    );
    for i in 0..5 {
        assert!((dist3(retracted.positions[i], retracted.positions[i + 1]) - 1.0).abs() < 1e-4);
    }

    // 3. Constrained 5-bone chain with tight 0.25 rad (~14.3°) swing cone per joint targeting
    //    an aggressive lateral target at (3.5, 0.0, 1.0).
    let tight_limit = JointLimit {
        swing_x_rad: 0.25,
        swing_y_rad: 0.25,
        twist_min_rad: -0.1,
        twist_max_rad: 0.1,
        damping: 0.1,
    };
    let limits = vec![tight_limit; 5];
    let constrained = solve_fabrik_ik(&chain, [3.5, 0.0, 1.0], Some(&limits), 48, 1e-3)
        .expect("FABRIK constrained");
    assert!(
        constrained.clamped,
        "tight joint limits must activate clamping"
    );
    assert!(dist3(constrained.positions[0], chain[0]) < 1e-6);

    // Verify every bone length AND every consecutive joint bend angle <= 0.25 rad + epsilon.
    let mut prev_dir = [0.0f64, 0.0, 1.0];
    for i in 0..5 {
        let len = dist3(constrained.positions[i], constrained.positions[i + 1]);
        assert!(
            (len - 1.0).abs() < 1e-4,
            "constrained bone {i} length={len}"
        );
        let d = [
            f64::from(constrained.positions[i + 1][0] - constrained.positions[i][0]) / len,
            f64::from(constrained.positions[i + 1][1] - constrained.positions[i][1]) / len,
            f64::from(constrained.positions[i + 1][2] - constrained.positions[i][2]) / len,
        ];
        let cos_a = (prev_dir[0] * d[0] + prev_dir[1] * d[1] + prev_dir[2] * d[2]).clamp(-1.0, 1.0);
        let angle = cos_a.acos();
        assert!(
            angle <= 0.25 + 1e-3,
            "joint {i} exceeded swing limit 0.25 rad: got {angle:.4} rad"
        );
        prev_dir = d;
    }
    eprintln!(
        "[fabrik 5-bone] unconstrained_err={:.6} (iters={}) constrained_err={:.4} clamped={}",
        res.reach_error, res.iterations, constrained.reach_error, constrained.clamped
    );
}

#[test]
fn retarget_clip_transfers_walk_and_attack_from_biped_to_hero_biped() {
    // 13-bone Biped (height 1.6) -> 22-bone HeroBiped (height 2.4, 1.5x taller).
    let src_mesh = subdivide_all(&make_box([1.2, 0.6, 1.6]), 3);
    let dst_mesh = subdivide_all(&make_box([1.8, 0.9, 2.4]), 3);

    let src_bones = preset_bones(&src_mesh, RigPreset::Biped, None).unwrap();
    let dst_bones = preset_bones(&dst_mesh, RigPreset::HeroBiped, None).unwrap();
    assert_eq!(src_bones.len(), 13);
    assert_eq!(dst_bones.len(), 22);

    let src_skin = auto_bind(&src_mesh, 1, src_bones, &AutoSkinOptions::default())
        .unwrap()
        .definition;
    let dst_skin = auto_bind(&dst_mesh, 1, dst_bones, &AutoSkinOptions::default())
        .unwrap()
        .definition;

    // Generate WalkCycle and add forward root locomotion delta (+0.40 on +Y at peak) to verify height scaling.
    let mut walk = procedural_clip(&src_skin, AnimationPreset::WalkCycle, 1.2, 0.8, None).unwrap();
    let key_count = walk.keys.len();
    for (idx, key) in walk.keys.iter_mut().enumerate() {
        let u = idx as f32 / (key_count - 1) as f32;
        key.pose.local_transforms[0].translation[1] += 0.40 * u;
    }
    let attack = procedural_clip(&src_skin, AnimationPreset::AttackSwing, 1.0, 0.8, None).unwrap();

    // Explicit bone map (all 13 Biped bones exist by name inside 22-bone HeroBiped).
    let bone_map: BTreeMap<String, String> = src_skin
        .bones
        .iter()
        .map(|b| (b.name.clone(), b.name.clone()))
        .collect();

    let (retargeted_walk, _walk_report) = retarget_clip(
        &src_skin.bones,
        &dst_skin,
        &walk,
        &mesh_model::character_skin::RetargetOptions {
            bone_map,
            ..Default::default()
        },
    )
    .expect("retarget walk 13->22");
    assert_eq!(retargeted_walk.keys.len(), walk.keys.len());
    for k in &retargeted_walk.keys {
        assert_eq!(k.pose.local_transforms.len(), 22);
    }

    // Verify root translation scaled by ~1.5x (2.4 / 1.6).
    let src_root_dy = walk.keys.last().unwrap().pose.local_transforms[0].translation[1]
        - walk.keys[0].pose.local_transforms[0].translation[1];
    let dst_root_dy = retargeted_walk.keys.last().unwrap().pose.local_transforms[0].translation[1]
        - retargeted_walk.keys[0].pose.local_transforms[0].translation[1];
    let scale_ratio = dst_root_dy / src_root_dy;
    assert!(
        (scale_ratio - 1.5).abs() < 0.15,
        "expected ~1.5x height-scaled root translation, got {scale_ratio:.3} (src={src_root_dy:.3}, dst={dst_root_dy:.3})"
    );

    // Verify mapped bone rotations match source deltas AND unmapped HeroBiped bones stay at rest.
    let src_leg_idx = src_skin
        .bones
        .iter()
        .position(|b| b.name == "leg_l")
        .unwrap();
    let dst_leg_idx = dst_skin
        .bones
        .iter()
        .position(|b| b.name == "leg_l")
        .unwrap();
    let dst_jaw_idx = dst_skin.bones.iter().position(|b| b.name == "jaw").unwrap();
    let mid_key = 2usize;
    let src_r = walk.keys[mid_key].pose.local_transforms[src_leg_idx].rotation;
    let dst_r = retargeted_walk.keys[mid_key].pose.local_transforms[dst_leg_idx].rotation;
    for i in 0..3 {
        for j in 0..3 {
            assert!(
                (src_r[i][j] - dst_r[i][j]).abs() < 1e-4,
                "retargeted leg_l rotation mismatch at [{i}][{j}]"
            );
        }
    }
    assert_eq!(
        retargeted_walk.keys[mid_key].pose.local_transforms[dst_jaw_idx],
        dst_skin.bones[dst_jaw_idx].rest_local,
        "unmapped jaw bone should stay at rest_local"
    );

    // Also test empty bone_map (auto-matching by bone name) on AttackSwing + full pose validation!
    let (retargeted_attack, _attack_report) = retarget_clip(
        &src_skin.bones,
        &dst_skin,
        &attack,
        &mesh_model::character_skin::RetargetOptions::default(),
    )
    .expect("retarget attack auto-name");
    let reports = validate_clip_poses(&dst_mesh, 1, &dst_skin, &retargeted_attack)
        .expect("validate retargeted clip poses");
    assert_eq!(reports.len(), attack.keys.len());
    assert!(reports.iter().all(|r| r.geometry_valid));
    eprintln!(
        "[retarget 13->22] walk root scale={scale_ratio:.3}, attack keys={} all geometry_valid",
        reports.len()
    );
}

#[test]
fn cubicspline_hermite_velocity_and_additive_pose_layering() {
    let mesh = subdivide_all(&make_box([1.2, 0.6, 1.8]), 2);
    let bones = preset_bones(&mesh, RigPreset::Biped, None).unwrap();
    let mut skin = auto_bind(&mesh, 1, bones, &AutoSkinOptions::default())
        .unwrap()
        .definition;
    let smile = MorphTarget {
        name: "smile".into(),
        deltas: vec![MorphDelta {
            vertex: 0,
            offset: [0.0, 0.02, 0.0],
        }],
    };
    add_or_replace_morph_target(&mesh, 1, &mut skin, smile).unwrap();

    // Build a 4-keyframe clip with a sharp direction change at t = 1.0 to verify C¹ velocity continuity.
    let key_specs: [(f32, [f32; 3], [f64; 3], f32); 4] = [
        (0.0, [0.0, 0.0, 0.0], [0.0, 0.0, 0.0], 0.0),
        (1.0, [0.0, 0.2, 0.0], [20.0, 0.0, 0.0], 0.8),
        (2.0, [0.0, 0.1, 0.0], [-15.0, 10.0, 0.0], 0.2),
        (3.0, [0.0, 0.0, 0.0], [0.0, 0.0, 0.0], 0.0),
    ];
    let keys: Vec<PoseKey> = key_specs
        .iter()
        .map(|&(t, dt, rot, mw)| {
            let pose = pose_from_bone_deltas(
                &skin,
                &BTreeMap::from([
                    ("root".to_owned(), (dt, [0.0; 3])),
                    ("chest".to_owned(), ([0.0; 3], rot)),
                ]),
                BTreeMap::from([("smile".to_owned(), mw)]),
            )
            .unwrap();
            PoseKey { time: t, pose }
        })
        .collect();
    let clip = Clip {
        name: "spline_test".into(),
        keys,
        events: Vec::new(),
    };

    // Compare finite-difference left vs right velocity across interior keyframe t = 1.0.
    let eps = 0.01f32;
    let lin_m = sample_pose_cubic(
        &skin.bones,
        &clip,
        1.0 - eps,
        false,
        InterpolationMode::Linear,
    )
    .unwrap();
    let lin_0 =
        sample_pose_cubic(&skin.bones, &clip, 1.0, false, InterpolationMode::Linear).unwrap();
    let lin_p = sample_pose_cubic(
        &skin.bones,
        &clip,
        1.0 + eps,
        false,
        InterpolationMode::Linear,
    )
    .unwrap();
    let lin_vel_l =
        (lin_0.local_transforms[0].translation[1] - lin_m.local_transforms[0].translation[1]) / eps;
    let lin_vel_r =
        (lin_p.local_transforms[0].translation[1] - lin_0.local_transforms[0].translation[1]) / eps;
    let lin_kink = (lin_vel_r - lin_vel_l).abs();

    let cub_m = sample_pose_cubic(
        &skin.bones,
        &clip,
        1.0 - eps,
        false,
        InterpolationMode::CubicSpline,
    )
    .unwrap();
    let cub_0 = sample_pose_cubic(
        &skin.bones,
        &clip,
        1.0,
        false,
        InterpolationMode::CubicSpline,
    )
    .unwrap();
    let cub_p = sample_pose_cubic(
        &skin.bones,
        &clip,
        1.0 + eps,
        false,
        InterpolationMode::CubicSpline,
    )
    .unwrap();
    let cub_vel_l =
        (cub_0.local_transforms[0].translation[1] - cub_m.local_transforms[0].translation[1]) / eps;
    let cub_vel_r =
        (cub_p.local_transforms[0].translation[1] - cub_0.local_transforms[0].translation[1]) / eps;
    let cub_kink = (cub_vel_r - cub_vel_l).abs();

    assert!(
        lin_kink > 0.25,
        "Linear interpolation should have a velocity kink at t=1.0 (got {lin_kink:.4})"
    );
    assert!(
        cub_kink < 0.02,
        "CubicSpline must have C¹ continuous velocity across t=1.0 (got kink {cub_kink:.4})"
    );

    // Step mode holds keyframe 1 at t = 1.5.
    let step_mid =
        sample_pose_cubic(&skin.bones, &clip, 1.5, false, InterpolationMode::Step).unwrap();
    assert_eq!(
        step_mid.local_transforms[0],
        clip.keys[1].pose.local_transforms[0]
    );

    // Additive animation layering: walk base + upper-body aim overlay relative to rest reference.
    let walk = procedural_clip(&skin, AnimationPreset::WalkCycle, 1.2, 0.8, None).unwrap();
    let base_pose = evaluate_clip_pose(&skin.bones, &walk, 0.3, true).unwrap();
    let ref_pose = pose_from_bone_deltas(&skin, &BTreeMap::new(), BTreeMap::new()).unwrap();
    let aim_pose = pose_from_bone_deltas(
        &skin,
        &BTreeMap::from([
            ("chest".to_owned(), ([0.0; 3], [0.0, 0.0, 25.0])),
            ("arm_r".to_owned(), ([0.0; 3], [35.0, 0.0, 0.0])),
        ]),
        BTreeMap::from([("smile".to_owned(), 0.6)]),
    )
    .unwrap();

    let zero_layer = blend_poses_additive(&base_pose, &ref_pose, &aim_pose, 0.0).unwrap();
    assert_eq!(zero_layer.local_transforms, base_pose.local_transforms);

    let full_layer = blend_poses_additive(&base_pose, &ref_pose, &aim_pose, 1.0).unwrap();
    let leg_l_idx = skin.bones.iter().position(|b| b.name == "leg_l").unwrap();
    let arm_r_idx = skin.bones.iter().position(|b| b.name == "arm_r").unwrap();
    // Lower body walk pose must remain completely preserved!
    for i in 0..3 {
        for j in 0..3 {
            assert!(
                (full_layer.local_transforms[leg_l_idx].rotation[i][j]
                    - base_pose.local_transforms[leg_l_idx].rotation[i][j])
                    .abs()
                    < 1e-5
            );
        }
    }
    // Upper body arm_r must differ significantly from base walk pose due to +35° aim overlay!
    let arm_diff: f32 = (0..3)
        .flat_map(|i| (0..3).map(move |j| (i, j)))
        .map(|(i, j)| {
            (full_layer.local_transforms[arm_r_idx].rotation[i][j]
                - base_pose.local_transforms[arm_r_idx].rotation[i][j])
                .abs()
        })
        .sum();
    assert!(
        arm_diff > 0.3,
        "additive aim layer should rotate arm_r (diff={arm_diff:.4})"
    );
    assert!((full_layer.morph_weights["smile"] - 0.6).abs() < 1e-5);

    let half_layer = blend_poses_additive(&base_pose, &ref_pose, &aim_pose, 0.5).unwrap();
    assert!((half_layer.morph_weights["smile"] - 0.3).abs() < 1e-5);
    eprintln!(
        "[cubic+additive] lin_kink={lin_kink:.4} vs cub_kink={cub_kink:.5}, arm_diff={arm_diff:.3}"
    );
}

#[test]
fn skinned_qem_lod_reduces_half_triangles_preserving_normalized_weights() {
    // Subdivided organic icosphere capsule/character (~320-1280 tris) with 13-bone Biped rig.
    let (_, mesh) = plan_and_evaluate(
        &PolyMesh::default(),
        &Operation::Game(GameOperation::Create {
            surface: Surface::Icosphere {
                radius: 0.9,
                subdivisions: 3,
            },
            origin: [0.0, 0.0, 0.9],
            material: 0,
        }),
    )
    .expect("icosphere");
    let orig_tris = mesh.faces.len();
    assert!(orig_tris >= 300, "expected >= 300 tris, got {orig_tris}");

    let bones = preset_bones(&mesh, RigPreset::Biped, None).unwrap();
    let mut skin = auto_bind(&mesh, 1, bones, &AutoSkinOptions::default())
        .unwrap()
        .definition;
    let walk = procedural_clip(&skin, AnimationPreset::WalkCycle, 1.2, 0.6, None).unwrap();
    skin.clips.push(walk);

    let target_tris = orig_tris / 2;
    let (lod_mesh, lod_skin) =
        simplify_skinned_mesh(&mesh, &skin, target_tris, true).expect("simplify_skinned_mesh");

    validate(&lod_mesh).expect("LOD mesh valid");
    validate_skin(&lod_mesh, 1, &lod_skin).expect("LOD skin valid");

    let lod_tris = lod_mesh.faces.len();
    assert!(
        lod_tris <= target_tris + 4,
        "expected <= {target_tris} tris (50% reduction from {orig_tris}), got {lod_tris}"
    );
    assert_eq!(lod_skin.weights.len(), lod_mesh.vertices.len());
    assert_eq!(lod_skin.bones.len(), skin.bones.len());
    assert_eq!(lod_skin.clips.len(), 1);

    // Every single LOD vertex must have 1..=4 positive weights summing to 1.0!
    for (vi, infs) in lod_skin.weights.iter().enumerate() {
        assert!(
            (1..=4).contains(&infs.len()),
            "LOD vertex {vi} has {} influences",
            infs.len()
        );
        let sum: f32 = infs.iter().map(|i| i.weight).sum();
        assert!(
            (sum - 1.0).abs() < 1e-4,
            "LOD vertex {vi} weight sum = {sum}"
        );
        assert!(
            infs.iter()
                .all(|i| i.weight > 0.0 && (i.bone as usize) < lod_skin.bones.len())
        );
    }

    // Verify the simplified skinned LOD deforms cleanly with BOTH LBS and DQS!
    let posed = evaluate_clip_pose(&lod_skin.bones, &lod_skin.clips[0], 0.3, true).unwrap();
    let lbs_def = deform(&lod_mesh, 1, &lod_skin, &posed).expect("LOD LBS deform");
    let dqs_def = deform_mesh_dqs(&lod_mesh, &lod_skin, &posed).expect("LOD DQS deform");
    assert!(lbs_def.report.geometry_valid);
    assert!(dqs_def.report.geometry_valid);
    eprintln!(
        "[skinned_qem_lod] tris {orig_tris} -> {lod_tris} ({:.1}%), verts {} -> {}, both LBS & DQS valid",
        100.0 * lod_tris as f64 / orig_tris as f64,
        mesh.vertices.len(),
        lod_mesh.vertices.len()
    );
}

#[test]
fn cross_field_quad_retopo_improves_alignment_on_curved_meshes() {
    // 1. Curved cylinder: principal curvatures align strictly with axial (+Z) and circumferential rings.
    let cyl = make_subdivided_cylinder(0.5, 2.0, 20, 8);
    let cyl_field = compute_mesh_cross_field(&cyl, 24).expect("cylinder cross field");
    assert_eq!(cyl_field.tangents_u.len(), cyl.vertices.len());
    for i in 0..cyl.vertices.len() {
        let u = cyl_field.tangents_u[i];
        let v = cyl_field.tangents_v[i];
        let n = cyl_field.normals[i];
        let lu = (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt();
        let lv = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        assert!((lu - 1.0).abs() < 1e-6);
        assert!((lv - 1.0).abs() < 1e-6);
        assert!((u[0] * n[0] + u[1] * n[1] + u[2] * n[2]).abs() < 1e-6);
        assert!((v[0] * n[0] + v[1] * n[1] + v[2] * n[2]).abs() < 1e-6);
        assert!((u[0] * v[0] + u[1] * v[1] + u[2] * v[2]).abs() < 1e-6);
    }

    // Triangulate the cylinder first so quad_retopo has to rediscover curvature-aligned quads.
    let cyl_tri = evaluate_reference(
        &plan(
            &cyl,
            &Operation::TriangulateFaces {
                faces: cyl.faces.keys().copied().collect(),
            },
        )
        .unwrap(),
    )
    .unwrap();
    let cyl_retopo = quad_retopo_mesh(
        &cyl_tri,
        &QuadRetopoOptions {
            cross_field_weight: 0.45,
            cross_field_iterations: 24,
            ..QuadRetopoOptions::default()
        },
    )
    .expect("cylinder cross-field retopo");
    validate(&cyl_retopo.mesh).expect("retopo cyl valid");
    assert!(
        cyl_retopo.field_alignment_score > 0.85,
        "cylinder quads should align tightly with principal curvature cross-field, got {:.3}",
        cyl_retopo.field_alignment_score
    );
    assert!(cyl_retopo.quad_ratio > 0.65);

    // 2. Organic Heroic character base: compare cross-field enabled vs disabled.
    let char_base = build_character_base(&CharacterBaseOptions {
        archetype: CharacterArchetype::Heroic,
        resolution: 22,
        ..CharacterBaseOptions::default()
    })
    .expect("heroic character base");

    let no_field = quad_retopo_mesh(
        &char_base.mesh,
        &QuadRetopoOptions {
            cross_field_weight: 0.0,
            cross_field_iterations: 24,
            ..QuadRetopoOptions::default()
        },
    )
    .expect("baseline retopo");
    let with_field = quad_retopo_mesh(
        &char_base.mesh,
        &QuadRetopoOptions {
            cross_field_weight: 0.45,
            cross_field_iterations: 24,
            ..QuadRetopoOptions::default()
        },
    )
    .expect("cross-field retopo");
    validate(&with_field.mesh).expect("cross-field character valid");

    eprintln!(
        "[cross_field_retopo] cyl_align={:.4} (ratio={:.3}) | heroic baseline_align={:.4} -> field_align={:.4} (ratio={:.3}, quality={:.3})",
        cyl_retopo.field_alignment_score,
        cyl_retopo.quad_ratio,
        no_field.field_alignment_score,
        with_field.field_alignment_score,
        with_field.quad_ratio,
        with_field.mean_quad_quality
    );
    assert!(
        with_field.field_alignment_score >= no_field.field_alignment_score,
        "cross-field retopo ({:.4}) should match or improve field_alignment_score vs baseline ({:.4})",
        with_field.field_alignment_score,
        no_field.field_alignment_score
    );
    assert!(with_field.quad_ratio > 0.35);

    // Determinism check.
    let with_field_2 = quad_retopo_mesh(
        &char_base.mesh,
        &QuadRetopoOptions {
            cross_field_weight: 0.45,
            cross_field_iterations: 24,
            ..QuadRetopoOptions::default()
        },
    )
    .unwrap();
    assert_eq!(with_field, with_field_2);
}
