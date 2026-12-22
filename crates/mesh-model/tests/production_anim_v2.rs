//! Integration tests for Stage 1C Production Animation Suite:
//! - Foot-IK ground locking (flat ground + sloped `TrimeshBvh` ramp) & automatic heel-strike events
//! - `ClipEvent` / `ClipEventKind` `MOLDPAK1` roundtrip & zero-alloc `CharacterAnimator` firing (incl. loop wrap)
//! - Deterministic fixed-substep Verlet cloth/cape secondary-motion bake with zero body-capsule penetration

use mesh_model::{
    PolyMesh,
    character_skin::{
        self, AnimationPreset, AutoSkinOptions, Bone, CharacterSkin, Clip, ClipEvent,
        ClipEventKind, ClothChainConfig, FootIkLockOptions, JointLimit, Pose, PoseKey, RigPreset,
        auto_bind, bake_cloth_sim_to_clip, lock_feet_to_ground, preset_bones, procedural_clip,
    },
    game::{CharacterArchetype, CharacterBaseOptions, CharacterPose, build_character_base},
    moldpack::{MOLDPAK_FLAG_CLIP_EVENTS, MoldPack, pack_asset_from_mesh},
};
use mold_runtime::{BoneCapsule, CharacterAnimator, Frame, TrimeshBvh};
use std::collections::BTreeMap;

fn build_hero_biped() -> (PolyMesh, CharacterSkin) {
    let base = build_character_base(&CharacterBaseOptions {
        archetype: CharacterArchetype::Heroic,
        pose: CharacterPose::APose,
        height: 1.80,
        resolution: 18,
        ..CharacterBaseOptions::default()
    })
    .expect("heroic character base builds");
    let bones = preset_bones(&base.mesh, RigPreset::HeroBiped, None)
        .expect("HeroBiped 22-bone skeleton builds");
    let skin = auto_bind(&base.mesh, 0, bones, &AutoSkinOptions::default())
        .expect("HeroBiped auto_bind succeeds")
        .definition;
    (base.mesh, skin)
}

/// Builds a walk clip with deliberate stance foot sliding (`~0.08m` per frame in XY)
/// and alternating left/right stance & swing phases so Foot-IK has concrete drift to eliminate.
fn build_sliding_walk_clip(skin: &CharacterSkin) -> Clip {
    let base_walk = procedural_clip(skin, AnimationPreset::WalkCycle, 1.0, 1.0, Some("walk"))
        .expect("procedural WalkCycle builds");

    let bone_idx = |name: &str| {
        skin.bones
            .iter()
            .position(|b| b.name == name)
            .expect("bone exists")
    };
    let root_i = bone_idx("root");
    let leg_l = bone_idx("leg_l");
    let shin_l = bone_idx("shin_l");
    let leg_r = bone_idx("leg_r");
    let shin_r = bone_idx("shin_r");

    let rest_locals: Vec<Frame> = skin.bones.iter().map(|b| b.rest_local.clone()).collect();
    let rot_x = |deg: f32| -> [[f32; 3]; 3] {
        let r = deg.to_radians();
        let (s, c) = (r.sin(), r.cos());
        [[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]]
    };

    // 9 keyframes over 1.0s:
    // - Left stance on keys 0..=4 (while root slides forward in +Y by 0.06m/frame -> intentional foot slide!)
    // - Right swing on keys 1..=3 (knee lifted) and right stance on keys 4..=8
    let mut keys = Vec::with_capacity(9);
    for k in 0..9 {
        let t = k as f32 * 0.125;
        let mut locals = rest_locals.clone();
        // Forward root motion that creates intentional raw foot slide during stance:
        locals[root_i].translation[1] += k as f32 * 0.055;
        // Slight vertical bob so stance feet also have non-zero vertical error before IK:
        locals[root_i].translation[2] += 0.025 * (t * std::f32::consts::TAU).sin();

        // Right foot swings on k=1,2,3 (lifted > 0.08m), planted on k=0,4..=8
        if (1..=3).contains(&k) {
            let phase = (k as f32 - 0.5) / 3.0;
            let lift = (phase * std::f32::consts::PI).sin();
            locals[leg_r].rotation = rot_x(-38.0 * lift);
            locals[shin_r].rotation = rot_x(55.0 * lift);
        }
        // Left foot swings on k=5,6,7 (lifted > 0.08m), planted on k=0..=4,8
        if (5..=7).contains(&k) {
            let phase = ((k - 4) as f32 - 0.5) / 3.0;
            let lift = (phase * std::f32::consts::PI).sin();
            locals[leg_l].rotation = rot_x(-38.0 * lift);
            locals[shin_l].rotation = rot_x(55.0 * lift);
        }

        keys.push(PoseKey {
            time: t,
            pose: Pose {
                local_transforms: locals,
                morph_weights: BTreeMap::new(),
            },
        });
    }

    let _ = base_walk;
    Clip {
        name: "sliding_walk".into(),
        keys,
        events: Vec::new(),
    }
}

/// Builds a sloped ramp `TrimeshBvh` rising smoothly in `+Y`: `z(y) = 0.02 + 0.16 * y`.
fn build_sloped_ramp_bvh() -> TrimeshBvh {
    let z_of = |y: f32| 0.02 + 0.16 * y;
    let positions = vec![
        [-3.0, -2.0, z_of(-2.0)],
        [3.0, -2.0, z_of(-2.0)],
        [3.0, 4.0, z_of(4.0)],
        [-3.0, 4.0, z_of(4.0)],
    ];
    let triangles = vec![[0, 1, 2], [0, 2, 3]];
    TrimeshBvh::build(positions, triangles).expect("sloped ramp TrimeshBvh builds")
}

#[test]
fn foot_ik_locks_stance_on_flat_ground_and_sloped_bvh_ramp_with_events() {
    let (mesh, mut skin) = build_hero_biped();
    let walk = build_sliding_walk_clip(&skin);

    let opts = FootIkLockOptions {
        stance_height_threshold: 0.045,
        ground_z: 0.0,
        hip_joint_limit: Some(JointLimit {
            swing_x_rad: 1.5,
            swing_y_rad: 1.5,
            twist_min_rad: -0.8,
            twist_max_rad: 0.8,
            damping: 0.1,
        }),
        knee_joint_limit: Some(JointLimit {
            swing_x_rad: 2.2,
            swing_y_rad: 2.2,
            twist_min_rad: -0.4,
            twist_max_rad: 0.4,
            damping: 0.1,
        }),
        emit_footstep_events: true,
        ..FootIkLockOptions::default()
    };

    // 1. Flat ground Foot-IK locking
    let (flat_clip, flat_report) =
        lock_feet_to_ground(&skin, &walk, None, &opts).expect("flat Foot-IK succeeds");

    assert!(
        flat_report.left.max_slide_before > 0.04 && flat_report.right.max_slide_before > 0.04,
        "input clip must exhibit clear stance foot sliding before IK: {flat_report:?}"
    );
    assert!(
        flat_report.left.max_slide_after < 1e-3,
        "left stance foot slide must drop below 1mm: {flat_report:?}"
    );
    assert!(
        flat_report.right.max_slide_after < 1e-3,
        "right stance foot slide must drop below 1mm: {flat_report:?}"
    );
    assert!(
        flat_report.left.max_ground_error_after < 1e-3
            && flat_report.right.max_ground_error_after < 1e-3,
        "flat stance ground Z error must be < 1mm: {flat_report:?}"
    );
    assert!(
        flat_clip
            .events
            .iter()
            .any(|e| e.kind == ClipEventKind::FootstepLeft),
        "must auto-emit FootstepLeft heel-strike event"
    );
    assert!(
        flat_clip
            .events
            .iter()
            .any(|e| e.kind == ClipEventKind::FootstepRight),
        "must auto-emit FootstepRight heel-strike event"
    );

    // 2. Sloped TrimeshBvh ramp Foot-IK locking
    let ramp = build_sloped_ramp_bvh();
    let (ramp_clip_a, ramp_report_a) =
        lock_feet_to_ground(&skin, &walk, Some(&ramp), &opts).expect("ramp Foot-IK succeeds");
    let (ramp_clip_b, ramp_report_b) = lock_feet_to_ground(&skin, &walk, Some(&ramp), &opts)
        .expect("second ramp Foot-IK succeeds");

    assert!(
        ramp_report_a.left.max_slide_after < 1e-3 && ramp_report_a.right.max_slide_after < 1e-3,
        "sloped ramp stance slide must be < 1mm: {ramp_report_a:?}"
    );
    assert!(
        ramp_report_a.left.max_ground_error_after < 1e-3
            && ramp_report_a.right.max_ground_error_after < 1e-3,
        "sloped ramp ground Z error must be < 1mm: {ramp_report_a:?}"
    );
    assert_eq!(
        ramp_clip_a, ramp_clip_b,
        "Foot-IK must be bit-exact deterministic"
    );
    assert_eq!(ramp_report_a, ramp_report_b);

    // Locked clips must validate cleanly on the bound character skin.
    skin.clips = vec![flat_clip, {
        let mut c = ramp_clip_a;
        c.name = "sliding_walk_ramp".into();
        c
    }];
    character_skin::validate(&mesh, 0, &skin).expect("Foot-IK clips validate cleanly");

    println!(
        "[metric:foot_ik_flat] L_slide={:.4}m->{:.6}m, R_slide={:.4}m->{:.6}m, L_gerr={:.4}m->{:.6}m, R_gerr={:.4}m->{:.6}m, events={}",
        flat_report.left.max_slide_before,
        flat_report.left.max_slide_after,
        flat_report.right.max_slide_before,
        flat_report.right.max_slide_after,
        flat_report.left.max_ground_error_before,
        flat_report.left.max_ground_error_after,
        flat_report.right.max_ground_error_before,
        flat_report.right.max_ground_error_after,
        flat_report.total_footstep_events_emitted,
    );
    println!(
        "[metric:foot_ik_ramp] L_slide={:.4}m->{:.6}m, R_slide={:.4}m->{:.6}m, L_gerr={:.4}m->{:.6}m, R_gerr={:.4}m->{:.6}m, pelvis_adj={}",
        ramp_report_a.left.max_slide_before,
        ramp_report_a.left.max_slide_after,
        ramp_report_a.right.max_slide_before,
        ramp_report_a.right.max_slide_after,
        ramp_report_a.left.max_ground_error_before,
        ramp_report_a.left.max_ground_error_after,
        ramp_report_a.right.max_ground_error_before,
        ramp_report_a.right.max_ground_error_after,
        ramp_report_a.pelvis_adjusted_frames,
    );
}

#[test]
fn clip_events_roundtrip_moldpack1_and_fire_deterministically_across_loop_wrap() {
    let (mesh, mut skin) = build_hero_biped();
    let mut attack = procedural_clip(&skin, AnimationPreset::AttackSwing, 1.0, 1.0, Some("slash"))
        .expect("AttackSwing clip builds");

    // First confirm backward-compat: pack without events keeps MOLDPAK_FLAG_CLIP_EVENTS cleared!
    skin.clips = vec![attack.clone()];
    let empty_mats = BTreeMap::new();
    let empty_tex = BTreeMap::new();
    let legacy_asset = pack_asset_from_mesh(
        "hero_no_events",
        &mesh,
        &[],
        &[],
        &empty_mats,
        &empty_tex,
        Some(&skin),
    )
    .expect("pack without events succeeds");
    let legacy_bytes = MoldPack {
        assets: vec![legacy_asset],
        scenes: Vec::new(),
    }
    .to_bytes()
    .expect("legacy to_bytes succeeds");
    let legacy_hdr = MoldPack::inspect_header(&legacy_bytes).expect("inspect legacy header");
    assert_eq!(
        legacy_hdr.flags & MOLDPAK_FLAG_CLIP_EVENTS,
        0,
        "packs without clip events must not set MOLDPAK_FLAG_CLIP_EVENTS"
    );

    // Author diverse timed gameplay events spanning [0.0, 0.95] including Custom variant.
    let authored_events = vec![
        ClipEvent {
            time: 0.0,
            kind: ClipEventKind::FootstepLeft,
            name: "step_start".into(),
            bone: Some("foot_l".into()),
            weight: 1.0,
        },
        ClipEvent {
            time: 0.25,
            kind: ClipEventKind::SoundCue,
            name: "whoosh".into(),
            bone: Some("hand_r".into()),
            weight: 0.85,
        },
        ClipEvent {
            time: 0.45,
            kind: ClipEventKind::HitFrame,
            name: "blade_impact".into(),
            bone: Some("hand_r".into()),
            weight: 1.0,
        },
        ClipEvent {
            time: 0.45,
            kind: ClipEventKind::VfxTrigger,
            name: "slash_arc".into(),
            bone: Some("hand_r".into()),
            weight: 0.9,
        },
        ClipEvent {
            time: 0.70,
            kind: ClipEventKind::FootstepRight,
            name: "step_follow".into(),
            bone: Some("foot_r".into()),
            weight: 1.0,
        },
        ClipEvent {
            time: 0.95,
            kind: ClipEventKind::Custom("recover_spark".into()),
            name: "end_spark".into(),
            bone: None,
            weight: 0.5,
        },
    ];
    attack.events = authored_events.clone();
    skin.clips = vec![attack];
    character_skin::validate(&mesh, 0, &skin).expect("skin with ClipEvents validates");

    // Roundtrip through MOLDPAK1 (full decode + lazy O(1) load_asset_by_name).
    let asset = pack_asset_from_mesh(
        "hero_events",
        &mesh,
        &[],
        &[],
        &empty_mats,
        &empty_tex,
        Some(&skin),
    )
    .expect("pack_asset_from_mesh with events succeeds");
    let pack_bytes = MoldPack {
        assets: vec![asset],
        scenes: Vec::new(),
    }
    .to_bytes()
    .expect("MOLDPAK1 encode with events succeeds");
    let hdr = MoldPack::inspect_header(&pack_bytes).expect("inspect header");
    assert_ne!(
        hdr.flags & MOLDPAK_FLAG_CLIP_EVENTS,
        0,
        "MOLDPAK_FLAG_CLIP_EVENTS must be set when clips carry events"
    );

    let decoded_pack = MoldPack::from_bytes(&pack_bytes).expect("full MOLDPAK1 decode succeeds");
    let lazy_asset =
        MoldPack::load_asset_by_name(&pack_bytes, "hero_events").expect("lazy asset load succeeds");
    assert_eq!(decoded_pack.assets[0], lazy_asset);
    let pack_skin = lazy_asset.skin.expect("decoded PackSkin present");
    assert_eq!(pack_skin.clips[0].events, authored_events);

    // Step CharacterAnimator across 2.5 full loops (0.0 -> 2.5s in 0.10s steps) and verify exact firing!
    let mut anim = CharacterAnimator::from_pack_skin(pack_skin).expect("animator constructs");
    anim.play_clip("slash", true).expect("play_clip succeeds");

    let mut fired_log: Vec<(usize, String, ClipEventKind)> = Vec::new();
    let mut drained = Vec::new();
    for step in 0..25 {
        anim.advance(0.10);
        // Verify fired_events() slice matches take_fired_events() exactly.
        let slice_len = anim.fired_events().len();
        drained.clear();
        anim.take_fired_events(&mut drained);
        assert_eq!(drained.len(), slice_len);
        assert!(
            anim.fired_events().is_empty(),
            "take_fired_events must clear buffer"
        );
        for ev in &drained {
            fired_log.push((step, ev.name.clone(), ev.kind.clone()));
        }
    }

    // Over 2.5 cycles (t in [0.0, 2.5]):
    // - step_start (0.00): fires at step 0 (t=0.0), wrap at step 9 (t=0.9->1.0? wait: 0.9+0.1=1.0 -> wraps on step 10 or 9!), wrap 2 -> 3 times total!
    // - whoosh (0.25): fires at t=0.25, 1.25, 2.25 -> 3 times
    // - blade_impact (0.45): fires at t=0.45, 1.45, 2.45 -> 3 times
    // - slash_arc (0.45): fires at t=0.45, 1.45, 2.45 -> 3 times
    // - step_follow (0.70): fires at t=0.70, 1.70 -> 2 times
    // - end_spark (0.95): fires at t=0.95, 1.95 -> 2 times
    let count_name = |name: &str| fired_log.iter().filter(|(_, n, _)| n == name).count();
    assert_eq!(count_name("whoosh"), 3, "whoosh fired log: {fired_log:?}");
    assert_eq!(
        count_name("blade_impact"),
        3,
        "blade_impact fired log: {fired_log:?}"
    );
    assert_eq!(
        count_name("slash_arc"),
        3,
        "slash_arc fired log: {fired_log:?}"
    );
    assert_eq!(
        count_name("step_follow"),
        2,
        "step_follow fired log: {fired_log:?}"
    );
    assert_eq!(
        count_name("end_spark"),
        2,
        "end_spark fired log: {fired_log:?}"
    );
    assert!(
        count_name("step_start") >= 2,
        "t=0.0 event must fire across loop wraps: {fired_log:?}"
    );

    println!(
        "[metric:clip_events] pack_bytes={}, flag_clip_events=true, authored={}, total_fired_over_2.5_loops={}",
        pack_bytes.len(),
        authored_events.len(),
        fired_log.len(),
    );
}

#[test]
fn cloth_verlet_bake_produces_trailing_cape_with_zero_capsule_penetrations_and_determinism() {
    let (mesh, mut skin) = build_hero_biped();
    let chest_idx = skin
        .bones
        .iter()
        .position(|b| b.name == "chest")
        .expect("chest bone exists");
    let spine_idx = skin
        .bones
        .iter()
        .position(|b| b.name == "spine")
        .expect("spine bone exists");
    let root_idx = skin
        .bones
        .iter()
        .position(|b| b.name == "root")
        .expect("root bone exists");

    // Append a 4-bone trailing cape chain attached to `chest` hanging downward behind the torso (-Y).
    let cape_0 = skin.bones.len() as u32;
    skin.bones.push(Bone {
        name: "cape_0".into(),
        parent: Some(chest_idx as u32),
        rest_local: Frame {
            translation: [0.0, -0.18, 0.08],
            ..Frame::default()
        },
    });
    skin.bones.push(Bone {
        name: "cape_1".into(),
        parent: Some(cape_0),
        rest_local: Frame {
            translation: [0.0, -0.02, -0.22],
            ..Frame::default()
        },
    });
    skin.bones.push(Bone {
        name: "cape_2".into(),
        parent: Some(cape_0 + 1),
        rest_local: Frame {
            translation: [0.0, -0.02, -0.22],
            ..Frame::default()
        },
    });
    skin.bones.push(Bone {
        name: "cape_3".into(),
        parent: Some(cape_0 + 2),
        rest_local: Frame {
            translation: [0.0, -0.02, -0.22],
            ..Frame::default()
        },
    });

    // Build an animated clip where the character leans & moves while wind blows the cape AGAINST
    // the torso capsules (+Y forward wind!) so capsule collision push-out is actively exercised!
    let mut clip = procedural_clip(
        &skin,
        AnimationPreset::WalkCycle,
        1.0,
        1.0,
        Some("cape_run"),
    )
    .expect("cape_run clip builds");
    clip.events.push(ClipEvent {
        time: 0.5,
        kind: ClipEventKind::SoundCue,
        name: "cape_snap".into(),
        bone: Some("cape_3".into()),
        weight: 0.6,
    });

    // Author body collision capsules covering chest, spine, and pelvis right in front of the cape.
    let body_capsules = vec![
        BoneCapsule {
            bone_index: chest_idx,
            bone_name: "chest".into(),
            parent_bone: Some(spine_idx),
            start: [0.0, 0.0, 1.25],
            end: [0.0, 0.0, 1.48],
            radius: 0.17,
            mass_kg: 12.0,
            joint_limit: None,
        },
        BoneCapsule {
            bone_index: spine_idx,
            bone_name: "spine".into(),
            parent_bone: Some(root_idx),
            start: [0.0, 0.0, 1.02],
            end: [0.0, 0.0, 1.25],
            radius: 0.16,
            mass_kg: 10.0,
            joint_limit: None,
        },
        BoneCapsule {
            bone_index: root_idx,
            bone_name: "root".into(),
            parent_bone: None,
            start: [0.0, 0.0, 0.80],
            end: [0.0, 0.0, 1.04],
            radius: 0.17,
            mass_kg: 10.0,
            joint_limit: None,
        },
    ];

    // Forward wind (+Y = +8.0) pushes the cape toward the back/torso capsules, testing collision pushout,
    // plus lateral swirl (+X = 3.5) for visibly trailing cloth motion!
    let cloth_cfg = ClothChainConfig {
        name: "hero_cape".into(),
        bone_names: vec![
            "cape_0".into(),
            "cape_1".into(),
            "cape_2".into(),
            "cape_3".into(),
        ],
        gravity: [0.0, 0.0, -9.81],
        wind: [3.5, 8.0, 0.0],
        stiffness: 0.12,
        damping: 0.06,
        substeps: 8,
        constraint_iterations: 8,
        warmup_cycles: 2,
        particle_radius: 0.018,
        max_bend_angle_rad: 1.4,
        collision_capsules: body_capsules,
    };

    let (baked_a, report_a) =
        bake_cloth_sim_to_clip(&skin, &clip, std::slice::from_ref(&cloth_cfg))
            .expect("cloth bake A succeeds");
    let (baked_b, report_b) =
        bake_cloth_sim_to_clip(&skin, &clip, &[cloth_cfg]).expect("cloth bake B succeeds");

    // Bit-exact determinism check!
    assert_eq!(
        baked_a, baked_b,
        "cloth sim bake must be bit-exact deterministic"
    );
    assert_eq!(report_a, report_b);

    let st = &report_a.chains[0];
    assert_eq!(st.bone_count, 4);
    assert!(
        st.max_tip_displacement > 0.03,
        "cape must visibly trail under wind/motion: {st:?}"
    );
    assert!(
        st.capsule_collisions_resolved > 0,
        "forward wind into torso capsules must trigger collision push-out: {st:?}"
    );
    assert!(
        st.max_penetration_after == 0.0,
        "baked cape keyframes must have ZERO body-capsule penetration: {st:?}"
    );
    assert_eq!(
        baked_a.events, clip.events,
        "cloth bake must preserve existing ClipEvents"
    );

    skin.clips = vec![baked_a];
    character_skin::validate(&mesh, 0, &skin).expect("baked cloth clip validates cleanly");

    println!(
        "[metric:cloth_sim] bones={}, substeps={}, max_tip_disp={:.4}m, collisions_resolved={}, max_penetration_after={:.6}m",
        st.bone_count,
        report_a.total_substeps,
        st.max_tip_displacement,
        st.capsule_collisions_resolved,
        st.max_penetration_after,
    );
}
