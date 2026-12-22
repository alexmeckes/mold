//! Zero-allocation runtime character animation controller for **Kiln** and **Primitive**.
//!
//! Core runtime types live in [`mold_runtime`]; this module re-exports them at their historic
//! `mesh_model::character_skin::runtime` path and provides [`bake_spring_chain_to_clip`] for
//! authoring [`Definition`] skeletons.

use super::{Clip, Definition, MAX_BONES, inverse_bind_matrices, valid_name, validate_pose};
use crate::moldpack::PackBone;
use crate::{ModelError, invalid};

pub use mold_runtime::{
    BlendSpace2DSample, CharacterAnimator, CrossfadeState, LookAtConfig, LookAtResult,
    PlaybackState, SpringChainConfig, WorldCapsule,
};

/// Bakes secondary spring-bone motion from `config` directly into a validated [`Clip`].
///
/// Runs the exact runtime spring solver over `warmup_cycles.max(1)` full loops of `clip` so
/// periodic secondary motion reaches steady-state equilibrium, then records the final loop's
/// keyframes back into a validated [`Clip`] (seamlessly closing the loop boundary if `clip`
/// loops).
pub fn bake_spring_chain_to_clip(
    skin: &Definition,
    clip: &Clip,
    config: &SpringChainConfig,
    warmup_cycles: usize,
) -> Result<Clip, ModelError> {
    if skin.bones.is_empty() || skin.bones.len() > MAX_BONES {
        return Err(invalid(format!(
            "bake_spring_chain_to_clip requires 1..={MAX_BONES} bones, got {}",
            skin.bones.len()
        )));
    }
    valid_name(&clip.name)?;
    if clip.keys.is_empty() {
        return Err(invalid(format!(
            "clip '{}' must have at least one keyframe",
            clip.name
        )));
    }
    for key in &clip.keys {
        if !key.time.is_finite() || key.time < 0.0 {
            return Err(invalid(format!(
                "clip '{}' has invalid keyframe time {}",
                clip.name, key.time
            )));
        }
        validate_pose(skin, &key.pose)?;
    }
    if clip.keys.windows(2).any(|w| w[0].time >= w[1].time) {
        return Err(invalid(format!(
            "clip '{}' keyframe times must increase strictly",
            clip.name
        )));
    }

    let inv_binds = inverse_bind_matrices(skin);
    let pack_bones: Vec<PackBone> = skin
        .bones
        .iter()
        .zip(inv_binds)
        .enumerate()
        .map(|(i, (b, ibm))| PackBone {
            index: i as u32,
            name: b.name.clone(),
            parent: b.parent,
            rest_translation: b.rest_local.translation,
            rest_rotation: b.rest_local.rotation,
            inverse_bind_matrix: ibm,
        })
        .collect();

    Ok(mold_runtime::bake_spring_chain_to_clip_for_bones(
        &pack_bones,
        clip,
        config,
        warmup_cycles,
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assembly::Frame;
    use crate::character_skin::{
        AnimationPreset, AutoSkinOptions, MorphPreset, RagdollOptions, RigPreset,
        add_or_replace_morph_target, auto_bind, fit_ragdoll_capsules, preset_bones,
        procedural_clip, procedural_morph_target_for_skin,
    };
    use crate::game::export::EmbeddedTextures;
    use crate::moldpack::{
        MoldPack, PackRagdollCapsule, PackSkin, PackSocket, pack_asset_from_mesh,
    };
    use crate::{Operation, PolyMesh, Primitive, evaluate_reference, plan};
    use std::collections::BTreeMap;

    const IDENTITY_MAT4: [f32; 16] = [
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ];

    fn quat_from_mat3_f64(r: [[f64; 3]; 3]) -> [f64; 4] {
        let trace = r[0][0] + r[1][1] + r[2][2];
        let q = if trace > 0.0 {
            let s = (trace + 1.0).sqrt() * 2.0;
            [
                (r[2][1] - r[1][2]) / s,
                (r[0][2] - r[2][0]) / s,
                (r[1][0] - r[0][1]) / s,
                0.25 * s,
            ]
        } else if r[0][0] > r[1][1] && r[0][0] > r[2][2] {
            let s = (1.0 + r[0][0] - r[1][1] - r[2][2]).max(0.0).sqrt() * 2.0;
            [
                0.25 * s,
                (r[0][1] + r[1][0]) / s,
                (r[0][2] + r[2][0]) / s,
                (r[2][1] - r[1][2]) / s,
            ]
        } else if r[1][1] > r[2][2] {
            let s = (1.0 + r[1][1] - r[0][0] - r[2][2]).max(0.0).sqrt() * 2.0;
            [
                (r[0][1] + r[1][0]) / s,
                0.25 * s,
                (r[1][2] + r[2][1]) / s,
                (r[0][2] - r[2][0]) / s,
            ]
        } else {
            let s = (1.0 + r[2][2] - r[0][0] - r[1][1]).max(0.0).sqrt() * 2.0;
            [
                (r[0][2] + r[2][0]) / s,
                (r[1][2] + r[2][1]) / s,
                0.25 * s,
                (r[1][0] - r[0][1]) / s,
            ]
        };
        let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
        if len > 1e-15 {
            [q[0] / len, q[1] / len, q[2] / len, q[3] / len]
        } else {
            [0.0, 0.0, 0.0, 1.0]
        }
    }

    fn frames_nearly_equal(a: &Frame, b: &Frame) -> bool {
        let dt = [
            f64::from(a.translation[0] - b.translation[0]),
            f64::from(a.translation[1] - b.translation[1]),
            f64::from(a.translation[2] - b.translation[2]),
        ];
        if (dt[0] * dt[0] + dt[1] * dt[1] + dt[2] * dt[2]).sqrt() > 1e-3 {
            return false;
        }
        let qa = quat_from_mat3_f64(a.rotation.map(|row| row.map(f64::from)));
        let qb = quat_from_mat3_f64(b.rotation.map(|row| row.map(f64::from)));
        (qa[0] * qb[0] + qa[1] * qb[1] + qa[2] * qb[2] + qa[3] * qb[3]).abs() >= 0.9999
    }

    fn subdivided_box(size: [f32; 3], segments: u32) -> PolyMesh {
        let base = evaluate_reference(
            &plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Box { size }),
            )
            .unwrap(),
        )
        .unwrap();
        let faces = base.faces.keys().copied().collect();
        evaluate_reference(&plan(&base, &Operation::SubdivideFaces { faces, segments }).unwrap())
            .unwrap()
    }

    fn build_hero_pack_skin() -> PackSkin {
        let mesh = subdivided_box([1.8, 0.8, 1.8], 4);
        let bones = preset_bones(&mesh, RigPreset::HeroBiped, None).unwrap();
        assert_eq!(bones.len(), 22);
        let mut def = auto_bind(&mesh, 1, bones, &AutoSkinOptions::default())
            .unwrap()
            .definition;

        let idle = procedural_clip(&def, AnimationPreset::IdleBreathe, 1.6, 1.0, None).unwrap();
        let walk = procedural_clip(&def, AnimationPreset::WalkCycle, 1.2, 1.0, None).unwrap();
        def.clips.push(idle);
        def.clips.push(walk);

        for (preset, name) in [
            (MorphPreset::Smile, "smile"),
            (MorphPreset::Shock, "shock"),
            (MorphPreset::Inflate, "inflate"),
        ] {
            let target =
                procedural_morph_target_for_skin(&mesh, Some(&def), preset, name, 0.8).unwrap();
            add_or_replace_morph_target(&mesh, 1, &mut def, target).unwrap();
        }

        let ragdoll = fit_ragdoll_capsules(&mesh, &def, &RagdollOptions::default()).unwrap();
        assert_eq!(ragdoll.capsules.len(), 22);
        let pack_capsules: Vec<PackRagdollCapsule> = ragdoll
            .capsules
            .iter()
            .map(PackRagdollCapsule::from_bone_capsule)
            .collect();

        let bone_idx = |name: &str| -> u32 {
            def.bones
                .iter()
                .position(|b| b.name == name)
                .expect("bone exists") as u32
        };
        let pack_sockets = vec![
            PackSocket {
                name: "hand_r_grip".into(),
                bone_index: bone_idx("hand_r"),
                bone_name: "hand_r".into(),
                local_translation: [0.0, 0.05, -0.04],
                local_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            },
            PackSocket {
                name: "hand_l_shield".into(),
                bone_index: bone_idx("hand_l"),
                bone_name: "hand_l".into(),
                local_translation: [0.0, 0.03, -0.03],
                local_rotation_quat: [0.0, 0.707_106_77, 0.0, 0.707_106_77],
            },
            PackSocket {
                name: "head_crown".into(),
                bone_index: bone_idx("head"),
                bone_name: "head".into(),
                local_translation: [0.0, 0.0, 0.12],
                local_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            },
            PackSocket {
                name: "chest_cape".into(),
                bone_index: bone_idx("chest"),
                bone_name: "chest".into(),
                local_translation: [0.0, -0.14, 0.08],
                local_rotation_quat: [0.0, 0.0, 1.0, 0.0],
            },
        ];

        let mut asset = pack_asset_from_mesh(
            "hero_biped_22",
            &mesh,
            &[],
            &[],
            &BTreeMap::new(),
            &EmbeddedTextures::new(),
            Some(&def),
        )
        .unwrap();
        {
            let skin = asset.skin.as_mut().unwrap();
            skin.ragdoll_capsules = pack_capsules;
            skin.sockets = pack_sockets;
        }

        // Roundtrip through MOLDPAK1 binary format to verify real engine consumption.
        let pack = MoldPack {
            assets: vec![asset],
            scenes: vec![],
        };
        let bytes = pack.to_bytes().unwrap();
        let decoded = MoldPack::from_bytes(&bytes).unwrap();
        decoded.assets[0].skin.clone().unwrap()
    }

    fn mat4_translation(m: &[f32; 16]) -> [f32; 3] {
        [m[12], m[13], m[14]]
    }

    fn dist3(a: [f32; 3], b: [f32; 3]) -> f32 {
        let dx = f64::from(a[0] - b[0]);
        let dy = f64::from(a[1] - b[1]);
        let dz = f64::from(a[2] - b[2]);
        (dx * dx + dy * dy + dz * dz).sqrt() as f32
    }

    #[test]
    fn character_animator_playback_crossfade_sockets_ik_and_ragdoll_sync() {
        let skin = build_hero_pack_skin();
        assert_eq!(skin.bones.len(), 22);
        assert_eq!(skin.clips.len(), 2);
        assert_eq!(skin.morph_targets.len(), 3);
        assert_eq!(skin.ragdoll_capsules.len(), 22);
        assert_eq!(skin.sockets.len(), 4);

        let mut anim = CharacterAnimator::from_pack_skin(skin).unwrap();
        assert_eq!(anim.active_clip(), None);
        assert!(!anim.is_crossfading());
        assert_eq!(anim.skin_matrices().len(), 22);
        assert_eq!(anim.morph_weights().len(), 3);
        assert_eq!(anim.ragdoll_world_capsules().len(), 22);

        // At rest, every skin matrix equals identity.
        for mat in anim.skin_matrices() {
            for (actual, expected) in mat.iter().zip(IDENTITY_MAT4) {
                assert!(
                    (*actual - expected).abs() < 1e-5,
                    "expected identity at rest, got {mat:?}"
                );
            }
        }

        let rest_socket = anim.socket_world_matrix("hand_r_grip").unwrap();
        let rest_capsules = anim.ragdoll_world_capsules().to_vec();

        // 1. Play idle_breathe + tick(0.25) produces finite non-identity skin matrices.
        anim.play_clip("idle_breathe", true).unwrap();
        assert_eq!(anim.active_clip(), Some("idle_breathe"));
        assert!(!anim.is_crossfading());
        anim.tick(0.25);

        let mats = anim.skin_matrices();
        assert_eq!(mats.len(), 22);
        assert!(mats.iter().all(|m| m.iter().all(|v| v.is_finite())));
        let any_non_identity = mats.iter().any(|m| {
            m.iter()
                .zip(IDENTITY_MAT4)
                .any(|(a, b)| (*a - b).abs() > 1e-4)
        });
        assert!(
            any_non_identity,
            "idle_breathe at t=0.25 must produce non-identity skin matrices"
        );

        // Morph weight override persists across ticks and rejects unknown names.
        anim.set_morph_weight("smile", 0.75).unwrap();
        assert!((anim.morph_weights()[0] - 0.75).abs() < 1e-6);
        assert!(anim.set_morph_weight("nonexistent", 0.5).is_err());

        // 2. Crossfade smoothly to walk_cycle over 0.4s.
        anim.crossfade_to("walk_cycle", 0.4, true).unwrap();
        assert!(anim.is_crossfading());
        assert_eq!(anim.active_clip(), Some("walk_cycle"));

        anim.tick(0.2);
        assert!(anim.is_crossfading());
        assert_eq!(anim.active_clip(), Some("walk_cycle"));
        assert!((anim.morph_weights()[0] - 0.75).abs() < 1e-6);
        let mid_walk_mats = anim.skin_matrices().to_vec();

        anim.tick(0.25);
        assert!(
            !anim.is_crossfading(),
            "crossfade must complete once elapsed >= duration"
        );
        assert_eq!(anim.active_clip(), Some("walk_cycle"));
        assert_ne!(anim.skin_matrices(), mid_walk_mats.as_slice());

        // 3. Socket hand_r_grip moves cleanly with hand_r animation.
        let posed_socket = anim.socket_world_matrix("hand_r_grip").unwrap();
        assert!(posed_socket.iter().all(|v| v.is_finite()));
        let socket_disp = dist3(
            mat4_translation(&rest_socket),
            mat4_translation(&posed_socket),
        );
        assert!(
            socket_disp > 1e-3,
            "hand_r_grip socket must move with animated hand_r, got disp={socket_disp}"
        );
        assert!(anim.socket_world_matrix("unknown_socket").is_none());

        // 4. Ragdoll world capsules track animated pose (length == 22, finite, moved from rest).
        let posed_capsules = anim.ragdoll_world_capsules();
        assert_eq!(posed_capsules.len(), 22);
        assert!(posed_capsules.iter().all(|c| {
            c.start.iter().all(|v| v.is_finite())
                && c.end.iter().all(|v| v.is_finite())
                && c.radius > 0.0
                && c.mass_kg > 0.0
        }));
        let max_cap_disp = posed_capsules
            .iter()
            .zip(&rest_capsules)
            .map(|(a, b)| dist3(a.start, b.start).max(dist3(a.end, b.end)))
            .fold(0.0_f32, f32::max);
        assert!(
            max_cap_disp > 1e-3,
            "ragdoll world capsules must move with animated pose, got max_disp={max_cap_disp}"
        );

        // 5. Analytic two-bone IK on left leg ("leg_l", "shin_l", "foot_l").
        let leg_world = mat4_translation(&anim.bone_world_matrix("leg_l").unwrap());
        let foot_before = mat4_translation(&anim.bone_world_matrix("foot_l").unwrap());
        let mats_before_ik = anim.skin_matrices().to_vec();
        let caps_before_ik = anim.ragdoll_world_capsules().to_vec();

        // Pick a reachable target forward (+Y) and slightly raised (+Z) relative to current foot.
        let target = [leg_world[0], foot_before[1] + 0.18, foot_before[2] + 0.12];
        let ik = anim
            .apply_two_bone_ik("leg_l", "shin_l", "foot_l", target, [0.0, 1.0, 0.0])
            .unwrap();
        assert!(!ik.clamped, "target should be reachable");
        assert!(
            ik.reach_error < 1e-3,
            "IK reach_error should be < 1e-3, got {}",
            ik.reach_error
        );

        let foot_after = mat4_translation(&anim.bone_world_matrix("foot_l").unwrap());
        let foot_err = dist3(foot_after, target);
        assert!(
            foot_err < 1e-3,
            "foot_l world position must reach IK target within 1e-3, got {foot_err}"
        );

        // Confirm skin_matrices and ragdoll_world_capsules refreshed after IK.
        let foot_idx = anim
            .pack_skin()
            .bones
            .iter()
            .position(|b| b.name == "foot_l")
            .unwrap();
        assert_ne!(anim.skin_matrices()[foot_idx], mats_before_ik[foot_idx]);
        assert!(
            dist3(
                anim.ragdoll_world_capsules()[foot_idx].start,
                caps_before_ik[foot_idx].start
            ) > 1e-3
                || dist3(
                    anim.ragdoll_world_capsules()[foot_idx].end,
                    caps_before_ik[foot_idx].end
                ) > 1e-3,
            "ragdoll_world_capsules must refresh after apply_two_bone_ik"
        );

        // Error handling checks.
        assert!(anim.play_clip("missing_clip", true).is_err());
        assert!(anim.crossfade_to("missing_clip", 0.3, true).is_err());
        assert!(anim.crossfade_to("walk_cycle", -0.1, true).is_err());
        assert!(
            anim.apply_two_bone_ik("root", "shin_l", "foot_l", target, [0.0, 1.0, 0.0])
                .is_err()
        );
    }

    fn rotation_angle_between_mat4(a: &[f32; 16], b: &[f32; 16]) -> f64 {
        let ra = [
            [f64::from(a[0]), f64::from(a[4]), f64::from(a[8])],
            [f64::from(a[1]), f64::from(a[5]), f64::from(a[9])],
            [f64::from(a[2]), f64::from(a[6]), f64::from(a[10])],
        ];
        let rb = [
            [f64::from(b[0]), f64::from(b[4]), f64::from(b[8])],
            [f64::from(b[1]), f64::from(b[5]), f64::from(b[9])],
            [f64::from(b[2]), f64::from(b[6]), f64::from(b[10])],
        ];
        let qa = quat_from_mat3_f64(ra);
        let mut qb = quat_from_mat3_f64(rb);
        if qa[0] * qb[0] + qa[1] * qb[1] + qa[2] * qb[2] + qa[3] * qb[3] < 0.0 {
            qb = [-qb[0], -qb[1], -qb[2], -qb[3]];
        }
        let d = [qa[0] - qb[0], qa[1] - qb[1], qa[2] - qb[2], qa[3] - qb[3]];
        let chord = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2] + d[3] * d[3]).sqrt();
        2.0 * (0.5 * chord).clamp(0.0, 1.0).asin()
    }

    #[test]
    fn spring_chain_secondary_motion_wind_clamp_and_reset() {
        let skin = build_hero_pack_skin();
        let mut anim = CharacterAnimator::from_pack_skin(skin.clone()).unwrap();
        let mut baseline = CharacterAnimator::from_pack_skin(skin).unwrap();

        assert_eq!(anim.spring_chain_count(), 0);

        let max_angle = 0.55_f32;
        let cfg = SpringChainConfig {
            name: "neck_head_spring".to_owned(),
            bone_names: vec!["neck".to_owned(), "head".to_owned()],
            stiffness: 18.0,
            damping: 0.18,
            gravity: [0.0, 0.0, -9.81],
            wind: [14.0, 0.0, 0.0],
            max_angle_rad: max_angle,
        };
        anim.add_spring_chain(cfg).unwrap();
        assert_eq!(anim.spring_chain_count(), 1);

        // Validation errors on bad configs.
        assert!(
            anim.add_spring_chain(SpringChainConfig {
                name: "neck_head_spring".to_owned(),
                bone_names: vec!["head".to_owned()],
                ..SpringChainConfig::default()
            })
            .is_err(),
            "duplicate chain name must error"
        );
        assert!(
            anim.add_spring_chain(SpringChainConfig {
                name: "reversed".to_owned(),
                bone_names: vec!["head".to_owned(), "neck".to_owned()],
                ..SpringChainConfig::default()
            })
            .is_err(),
            "child-before-parent chain must error"
        );
        assert!(
            anim.add_spring_chain(SpringChainConfig {
                name: "bad_stiffness".to_owned(),
                bone_names: vec!["head".to_owned()],
                stiffness: 0.0,
                ..SpringChainConfig::default()
            })
            .is_err()
        );
        assert!(
            anim.set_spring_wind("missing_chain", [1.0, 0.0, 0.0])
                .is_err()
        );

        // Play walk_cycle on both animators and step forward (including large dt substepping).
        anim.play_clip("walk_cycle", true).unwrap();
        baseline.play_clip("walk_cycle", true).unwrap();
        anim.reset_spring_chains();

        let mut max_observed_neck_angle = 0.0_f64;
        for step in 0..30 {
            let dt = if step == 15 { 0.25 } else { 1.0 / 60.0 };
            anim.tick(dt);
            baseline.tick(dt);

            assert!(
                anim.skin_matrices()
                    .iter()
                    .all(|m| m.iter().all(|v| v.is_finite())),
                "all skin matrices must stay finite during spring simulation"
            );

            let neck_sprung = anim.bone_world_matrix("neck").unwrap();
            let neck_base = baseline.bone_world_matrix("neck").unwrap();
            let ang = rotation_angle_between_mat4(&neck_base, &neck_sprung);
            assert!(
                ang <= f64::from(max_angle) + 1e-3,
                "spring deflection angle {ang:.4} exceeded max_angle_rad {max_angle}"
            );
            max_observed_neck_angle = max_observed_neck_angle.max(ang);
        }
        assert!(
            max_observed_neck_angle > 0.05,
            "spring chain must visibly deflect under wind+gravity, got max angle {max_observed_neck_angle}"
        );

        // Changing wind direction reverses lateral deflection.
        let head_pos_pos_wind = mat4_translation(&anim.bone_world_matrix("head").unwrap());
        let head_base_1 = mat4_translation(&baseline.bone_world_matrix("head").unwrap());
        let dx_pos_wind = head_pos_pos_wind[0] - head_base_1[0];
        assert!(
            dx_pos_wind > 1e-3,
            "positive +X wind should deflect head toward +X, got dx={dx_pos_wind}"
        );

        anim.set_spring_wind("neck_head_spring", [-18.0, 0.0, 0.0])
            .unwrap();
        for _ in 0..45 {
            anim.tick(1.0 / 60.0);
            baseline.tick(1.0 / 60.0);
        }
        let head_pos_neg_wind = mat4_translation(&anim.bone_world_matrix("head").unwrap());
        let head_base_2 = mat4_translation(&baseline.bone_world_matrix("head").unwrap());
        let dx_neg_wind = head_pos_neg_wind[0] - head_base_2[0];
        assert!(
            dx_neg_wind < -1e-3,
            "negative -X wind should deflect head toward -X, got dx={dx_neg_wind}"
        );

        // reset_spring_chains snaps cleanly back to the current animated pose.
        anim.reset_spring_chains();
        let neck_after_reset = anim.bone_world_matrix("neck").unwrap();
        let neck_base_now = baseline.bone_world_matrix("neck").unwrap();
        let reset_ang = rotation_angle_between_mat4(&neck_base_now, &neck_after_reset);
        assert!(
            reset_ang < 1e-4,
            "reset_spring_chains must snap back to animated pose, got angle={reset_ang}"
        );
    }

    #[test]
    fn bake_spring_chain_to_clip_produces_valid_looping_secondary_motion() {
        let mesh = subdivided_box([1.8, 0.8, 1.8], 4);
        let bones = preset_bones(&mesh, RigPreset::HeroBiped, None).unwrap();
        let mut def = auto_bind(&mesh, 1, bones, &AutoSkinOptions::default())
            .unwrap()
            .definition;
        let walk = procedural_clip(&def, AnimationPreset::WalkCycle, 1.2, 1.0, None).unwrap();

        let cfg = SpringChainConfig {
            name: "arm_l_spring".to_owned(),
            bone_names: vec![
                "arm_l".to_owned(),
                "forearm_l".to_owned(),
                "hand_l".to_owned(),
            ],
            stiffness: 16.0,
            damping: 0.2,
            gravity: [0.0, 0.0, -9.81],
            wind: [8.0, 3.0, 0.0],
            max_angle_rad: 0.65,
        };

        let baked = bake_spring_chain_to_clip(&def, &walk, &cfg, 2).unwrap();
        assert_eq!(baked.name, walk.name);
        assert_eq!(baked.keys.len(), walk.keys.len());

        // Baked clip validates cleanly against the Definition & source mesh.
        def.clips.push(baked.clone());
        crate::character_skin::validate(&mesh, 1, &def).unwrap();

        // Loop closure: first and last keyframe local_transforms match on the spring chain.
        let arm_idx = def.bones.iter().position(|b| b.name == "arm_l").unwrap();
        let forearm_idx = def
            .bones
            .iter()
            .position(|b| b.name == "forearm_l")
            .unwrap();
        let hand_idx = def.bones.iter().position(|b| b.name == "hand_l").unwrap();
        let first_pose = &baked.keys.first().unwrap().pose;
        let last_pose = &baked.keys.last().unwrap().pose;
        for idx in [arm_idx, forearm_idx, hand_idx] {
            assert!(
                frames_nearly_equal(
                    &first_pose.local_transforms[idx],
                    &last_pose.local_transforms[idx]
                ),
                "baked looping clip must close seamlessly at loop boundary for bone {idx}"
            );
        }

        // Visibly animated secondary motion differs from the original clip and varies over time.
        let mut max_diff_from_orig = 0.0_f32;
        let mut max_variation_across_keys = 0.0_f32;
        let key0_arm = &baked.keys[0].pose.local_transforms[arm_idx];
        for (bk, orig_k) in baked.keys.iter().zip(&walk.keys) {
            for idx in [arm_idx, forearm_idx, hand_idx] {
                let bf = &bk.pose.local_transforms[idx];
                let of = orig_k
                    .pose
                    .local_transforms
                    .get(idx)
                    .unwrap_or(&def.bones[idx].rest_local);
                for r in 0..3 {
                    for c in 0..3 {
                        max_diff_from_orig =
                            max_diff_from_orig.max((bf.rotation[r][c] - of.rotation[r][c]).abs());
                    }
                }
            }
            let cur_arm = &bk.pose.local_transforms[arm_idx];
            for r in 0..3 {
                for c in 0..3 {
                    max_variation_across_keys = max_variation_across_keys
                        .max((cur_arm.rotation[r][c] - key0_arm.rotation[r][c]).abs());
                }
            }
        }
        assert!(
            max_diff_from_orig > 0.02,
            "baked clip must exhibit visible secondary motion vs original, got diff={max_diff_from_orig}"
        );
        assert!(
            max_variation_across_keys > 0.01,
            "baked clip should retain animated motion across keyframes, got var={max_variation_across_keys}"
        );
    }

    fn build_hero_pack_skin_with_combat() -> PackSkin {
        let mesh = subdivided_box([1.8, 0.8, 1.8], 4);
        let bones = preset_bones(&mesh, RigPreset::HeroBiped, None).unwrap();
        let mut def = auto_bind(&mesh, 1, bones, &AutoSkinOptions::default())
            .unwrap()
            .definition;

        let idle = procedural_clip(&def, AnimationPreset::IdleBreathe, 1.6, 1.0, None).unwrap();
        let walk = procedural_clip(&def, AnimationPreset::WalkCycle, 1.2, 1.0, None).unwrap();
        let attack = procedural_clip(&def, AnimationPreset::AttackSwing, 0.8, 1.0, None).unwrap();
        def.clips.push(idle);
        def.clips.push(walk);
        def.clips.push(attack);

        for (preset, name) in [(MorphPreset::Smile, "smile"), (MorphPreset::Shock, "shock")] {
            let target =
                procedural_morph_target_for_skin(&mesh, Some(&def), preset, name, 0.8).unwrap();
            add_or_replace_morph_target(&mesh, 1, &mut def, target).unwrap();
        }

        let ragdoll = fit_ragdoll_capsules(&mesh, &def, &RagdollOptions::default()).unwrap();
        let pack_capsules: Vec<PackRagdollCapsule> = ragdoll
            .capsules
            .iter()
            .map(PackRagdollCapsule::from_bone_capsule)
            .collect();

        let mut asset = pack_asset_from_mesh(
            "hero_combat_22",
            &mesh,
            &[],
            &[],
            &BTreeMap::new(),
            &EmbeddedTextures::new(),
            Some(&def),
        )
        .unwrap();
        asset.skin.as_mut().unwrap().ragdoll_capsules = pack_capsules;
        asset.skin.unwrap()
    }

    fn max_mat4_diff(a: &[f32; 16], b: &[f32; 16]) -> f32 {
        a.iter()
            .zip(b.iter())
            .map(|(x, y)| (x - y).abs())
            .fold(0.0_f32, f32::max)
    }

    fn vec3_normalize_f64(v: [f64; 3]) -> Option<[f64; 3]> {
        let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        (len.is_finite() && len > 1e-12).then_some([v[0] / len, v[1] / len, v[2] / len])
    }

    fn mat4_forward_y(m: &[f32; 16]) -> [f64; 3] {
        // Column 1 of column-major 4x4 matrix is R * [0, 1, 0].
        vec3_normalize_f64([f64::from(m[4]), f64::from(m[5]), f64::from(m[6])])
            .unwrap_or([0.0, 1.0, 0.0])
    }

    #[test]
    fn blend_space_2d_exact_corners_mid_blend_phase_and_zero_panic_coords() {
        let skin = build_hero_pack_skin_with_combat();
        let mut anim = CharacterAnimator::from_pack_skin(skin.clone()).unwrap();
        let mut ref_idle = CharacterAnimator::from_pack_skin(skin.clone()).unwrap();
        let mut ref_walk = CharacterAnimator::from_pack_skin(skin).unwrap();

        let samples = vec![
            BlendSpace2DSample {
                clip_name: "idle_breathe".into(),
                coords: [0.0, 0.0],
            },
            BlendSpace2DSample {
                clip_name: "walk_cycle".into(),
                coords: [0.5, 0.0],
            },
            BlendSpace2DSample {
                clip_name: "attack_swing".into(),
                coords: [1.0, 0.0],
            },
        ];

        // Validation errors.
        assert!(anim.add_blend_space_2d("", samples.clone()).is_err());
        assert!(
            anim.add_blend_space_2d("too_few", vec![samples[0].clone()])
                .is_err()
        );
        assert!(
            anim.add_blend_space_2d(
                "bad_clip",
                vec![
                    samples[0].clone(),
                    BlendSpace2DSample {
                        clip_name: "missing_clip".into(),
                        coords: [1.0, 0.0],
                    },
                ]
            )
            .is_err()
        );
        assert!(
            anim.add_blend_space_2d(
                "nan_coords",
                vec![
                    samples[0].clone(),
                    BlendSpace2DSample {
                        clip_name: "walk_cycle".into(),
                        coords: [f32::NAN, 0.0],
                    },
                ]
            )
            .is_err()
        );

        anim.add_blend_space_2d("locomotion", samples.clone())
            .unwrap();
        assert!(
            anim.add_blend_space_2d("locomotion", samples).is_err(),
            "duplicate blendspace name must error"
        );
        assert_eq!(anim.active_blend_space(), None);
        assert!(
            anim.play_blend_space_2d("unknown", [0.0, 0.0], true)
                .is_err()
        );
        assert!(
            anim.play_blend_space_2d("locomotion", [f32::INFINITY, 0.0], true)
                .is_err()
        );

        // 1. Exact corner match at [0, 0] -> matches idle_breathe cleanly across ticks.
        anim.play_blend_space_2d("locomotion", [0.0, 0.0], true)
            .unwrap();
        assert_eq!(anim.active_blend_space(), Some("locomotion"));
        assert_eq!(anim.active_clip(), None);
        ref_idle.play_clip("idle_breathe", true).unwrap();
        ref_walk.play_clip("walk_cycle", true).unwrap();

        anim.tick(0.4);
        ref_idle.tick(0.4);
        for (a, b) in anim.skin_matrices().iter().zip(ref_idle.skin_matrices()) {
            assert!(
                max_mat4_diff(a, b) < 1e-4,
                "blendspace at exact corner [0, 0] must match idle_breathe"
            );
        }

        // 2. Smooth mid-blend at [0.25, 0.0] differs from both pure idle_breathe and pure walk_cycle.
        anim.play_blend_space_2d("locomotion", [0.25, 0.0], true)
            .unwrap();
        anim.tick(0.35);
        // At phase = 0.35 / eff_dur, compare against both corners at the same phase.
        ref_idle.play_clip("idle_breathe", true).unwrap();
        ref_idle.tick(0.40);
        ref_walk.play_clip("walk_cycle", true).unwrap();
        ref_walk.tick(0.30);

        let mid_leg = anim.bone_world_matrix("leg_l").unwrap();
        let idle_leg = ref_idle.bone_world_matrix("leg_l").unwrap();
        let walk_leg = ref_walk.bone_world_matrix("leg_l").unwrap();
        let full_diff = rotation_angle_between_mat4(&idle_leg, &walk_leg);
        let diff_from_idle = rotation_angle_between_mat4(&mid_leg, &idle_leg);
        let diff_from_walk = rotation_angle_between_mat4(&mid_leg, &walk_leg);
        assert!(
            diff_from_idle > 0.02
                && diff_from_walk > 0.02
                && diff_from_idle < full_diff
                && diff_from_walk < full_diff,
            "mid-blend [0.25, 0] must smoothly blend between idle and walk (full={full_diff:.4}, diff_idle={diff_from_idle:.4}, diff_walk={diff_from_walk:.4})"
        );

        // 3. Phase progresses via tick(dt) and set_blend_space_coords ignores non-finite inputs safely.
        let mats_before_tick = anim.skin_matrices().to_vec();
        anim.tick(0.2);
        assert_ne!(
            anim.skin_matrices(),
            mats_before_tick.as_slice(),
            "tick(dt) must advance blendspace phase"
        );

        let mats_valid = anim.skin_matrices().to_vec();
        anim.set_blend_space_coords([f32::NAN, 0.0]);
        anim.set_blend_space_coords([0.5, f32::NEG_INFINITY]);
        assert_eq!(
            anim.skin_matrices(),
            mats_valid.as_slice(),
            "non-finite coords in set_blend_space_coords must be safely ignored"
        );

        anim.set_blend_space_coords([0.5, 0.0]);
        assert!(
            anim.skin_matrices()
                .iter()
                .all(|m| m.iter().all(|v| v.is_finite())),
            "skin matrices must stay finite after set_blend_space_coords"
        );
    }

    #[test]
    fn masked_upper_body_overlay_preserves_lower_body_and_clears_cleanly() {
        let skin = build_hero_pack_skin_with_combat();
        let mut anim = CharacterAnimator::from_pack_skin(skin.clone()).unwrap();
        let mut pure_walk = CharacterAnimator::from_pack_skin(skin.clone()).unwrap();
        let mut pure_attack = CharacterAnimator::from_pack_skin(skin).unwrap();

        assert_eq!(anim.active_overlay_clip(), None);

        // Validation errors.
        assert!(
            anim.play_overlay_clip("missing", &["arm_r"], 1.0, false)
                .is_err()
        );
        assert!(
            anim.play_overlay_clip("attack_swing", &["arm_r"], 1.5, false)
                .is_err()
        );
        assert!(
            anim.play_overlay_clip("attack_swing", &[], 1.0, false)
                .is_err()
        );
        assert!(
            anim.play_overlay_clip("attack_swing", &["unknown_bone"], 1.0, false)
                .is_err()
        );

        anim.play_clip("walk_cycle", true).unwrap();
        pure_walk.play_clip("walk_cycle", true).unwrap();
        pure_attack.play_clip("attack_swing", false).unwrap();

        anim.play_overlay_clip(
            "attack_swing",
            &["chest", "arm_r", "forearm_r", "hand_r"],
            1.0,
            false,
        )
        .unwrap();
        assert_eq!(anim.active_overlay_clip(), Some("attack_swing"));

        // Advance into the peak of the attack swing (t = 0.4s of 0.8s clip).
        anim.tick(0.4);
        pure_walk.tick(0.4);
        pure_attack.tick(0.4);

        // Lower-body bones must match pure walk_cycle bit-exact!
        for lower_bone in [
            "root", "leg_l", "shin_l", "foot_l", "leg_r", "shin_r", "foot_r",
        ] {
            assert_eq!(
                anim.bone_local_frame(lower_bone),
                pure_walk.bone_local_frame(lower_bone),
                "lower-body bone '{lower_bone}' local frame must match pure walk_cycle bit-exact"
            );
            assert_eq!(
                anim.bone_world_matrix(lower_bone).unwrap(),
                pure_walk.bone_world_matrix(lower_bone).unwrap(),
                "lower-body bone '{lower_bone}' world matrix must match pure walk_cycle bit-exact"
            );
        }

        // Upper-body masked bones must diverge cleanly from pure walk_cycle toward attack_swing.
        let arm_overlay = anim.bone_world_matrix("arm_r").unwrap();
        let arm_walk = pure_walk.bone_world_matrix("arm_r").unwrap();
        let forearm_overlay = anim.bone_world_matrix("forearm_r").unwrap();
        let forearm_walk = pure_walk.bone_world_matrix("forearm_r").unwrap();
        let arm_div = rotation_angle_between_mat4(&arm_overlay, &arm_walk);
        let forearm_div = rotation_angle_between_mat4(&forearm_overlay, &forearm_walk);
        assert!(
            arm_div > 0.08,
            "masked arm_r must diverge cleanly toward attack_swing, got {arm_div:.4} rad"
        );
        assert!(
            forearm_div > 0.08,
            "masked forearm_r must diverge cleanly toward attack_swing, got {forearm_div:.4} rad"
        );

        for masked_bone in ["chest", "arm_r", "forearm_r", "hand_r"] {
            assert_eq!(
                anim.bone_local_frame(masked_bone),
                pure_attack.bone_local_frame(masked_bone),
                "at overlay weight 1.0, masked '{masked_bone}' local frame must match pure attack_swing"
            );
        }

        // Partial weight 0.5 blends smoothly between walk and attack; non-finite ignored.
        anim.set_overlay_weight(f32::NAN);
        assert_eq!(
            anim.bone_local_frame("arm_r"),
            pure_attack.bone_local_frame("arm_r")
        );

        anim.set_overlay_weight(0.5);
        let arm_half = anim.bone_world_matrix("arm_r").unwrap();
        let half_from_walk = rotation_angle_between_mat4(&arm_half, &arm_walk);
        let half_from_full = rotation_angle_between_mat4(&arm_half, &arm_overlay);
        assert!(
            half_from_walk > 0.03
                && half_from_full > 0.03
                && half_from_walk < arm_div
                && half_from_full < arm_div,
            "weight=0.5 must blend halfway between walk and attack (arm_div={arm_div:.4}, from_walk={half_from_walk:.4}, from_full={half_from_full:.4})"
        );

        // Non-looping overlay clamps cleanly past clip end without panicking.
        anim.tick(2.0);
        pure_walk.tick(2.0);
        assert!(
            anim.skin_matrices()
                .iter()
                .all(|m| m.iter().all(|v| v.is_finite()))
        );

        // clear_overlay restores pure walk_cycle bit-exact across all 22 bones!
        anim.clear_overlay();
        assert_eq!(anim.active_overlay_clip(), None);
        assert_eq!(anim.skin_matrices(), pure_walk.skin_matrices());
    }

    #[test]
    fn look_at_solver_head_neck_eyes_clamping_and_output_refresh() {
        let skin = build_hero_pack_skin();
        let mut anim = CharacterAnimator::from_pack_skin(skin).unwrap();

        let cfg = LookAtConfig::default();

        // Validation errors.
        assert!(anim.apply_look_at([f32::NAN, 1.0, 1.0], &cfg).is_err());
        assert!(
            anim.apply_look_at(
                [0.8, 2.0, 1.9],
                &LookAtConfig {
                    weight: 1.5,
                    ..LookAtConfig::default()
                }
            )
            .is_err()
        );
        assert!(
            anim.apply_look_at(
                [0.8, 2.0, 1.9],
                &LookAtConfig {
                    max_yaw_rad: 0.0,
                    ..LookAtConfig::default()
                }
            )
            .is_err()
        );

        let target = [0.8_f32, 2.0, 1.9];
        let head_before_m = anim.bone_world_matrix("head").unwrap();
        let head_pos_before = mat4_translation(&head_before_m);
        let head_fwd_before = mat4_forward_y(&head_before_m);
        let desired_dir_before = vec3_normalize_f64([
            f64::from(target[0] - head_pos_before[0]),
            f64::from(target[1] - head_pos_before[1]),
            f64::from(target[2] - head_pos_before[2]),
        ])
        .unwrap();
        let align_before = crate::dot(head_fwd_before, desired_dir_before);

        let mats_before = anim.skin_matrices().to_vec();
        let caps_before = anim.ragdoll_world_capsules().to_vec();

        let res = anim.apply_look_at(target, &cfg).unwrap();
        assert_eq!(
            res.bones_affected, 4,
            "22-bone HeroBiped must affect neck, head, eye_l, eye_r"
        );
        assert!(
            !res.clamped,
            "reachable target (+0.8, +2.0, +1.9) should not clamp"
        );
        assert!(res.applied_yaw_rad.abs() > 0.2);
        assert!(res.applied_pitch_rad.abs() > 0.2);

        let head_after_m = anim.bone_world_matrix("head").unwrap();
        let head_pos_after = mat4_translation(&head_after_m);
        let head_fwd_after = mat4_forward_y(&head_after_m);
        let desired_dir_after = vec3_normalize_f64([
            f64::from(target[0] - head_pos_after[0]),
            f64::from(target[1] - head_pos_after[1]),
            f64::from(target[2] - head_pos_after[2]),
        ])
        .unwrap();
        let align_after = crate::dot(head_fwd_after, desired_dir_after);
        assert!(
            align_after > 0.99 && align_after > align_before + 0.15,
            "head forward must aim closely at target (before={align_before:.4}, after={align_after:.4})"
        );

        // Verify skin_matrices and ragdoll_world_capsules refreshed cleanly.
        let head_idx = anim.bone_index("head").unwrap();
        assert_ne!(anim.skin_matrices()[head_idx], mats_before[head_idx]);
        assert!(
            anim.skin_matrices()
                .iter()
                .all(|m| m.iter().all(|v| v.is_finite()))
        );
        let cap_disp = dist3(
            anim.ragdoll_world_capsules()[head_idx].start,
            caps_before[head_idx].start,
        )
        .max(dist3(
            anim.ragdoll_world_capsules()[head_idx].end,
            caps_before[head_idx].end,
        ));
        assert!(
            cap_disp > 1e-4,
            "head ragdoll world capsule must update after apply_look_at, got disp={cap_disp}"
        );

        // Extreme rear target must clamp cleanly within max_yaw_rad.
        anim.evaluate();
        let rear_res = anim.apply_look_at([0.1, -3.0, 0.75], &cfg).unwrap();
        assert!(
            rear_res.clamped,
            "extreme rear target must report clamped == true"
        );
        assert_eq!(rear_res.bones_affected, 4);
        assert!(
            rear_res.applied_yaw_rad.abs() <= cfg.max_yaw_rad + 1e-5,
            "applied_yaw_rad {} must not exceed max_yaw_rad {}",
            rear_res.applied_yaw_rad,
            cfg.max_yaw_rad
        );
        assert!(
            anim.skin_matrices()
                .iter()
                .all(|m| m.iter().all(|v| v.is_finite()))
        );
    }
}
