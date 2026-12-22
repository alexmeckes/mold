//! Cross-proportion and cross-tier skeletal animation clip retargeting.
use super::{
    Bone, Clip, DFrame, Definition, MAX_BONES, MAX_KEYS, Pose, PoseKey, valid_name, validate_frame,
    validate_pose,
};
use crate::{ModelError, assembly::Frame, cross, dot, invalid};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Configuration for [`retarget_clip`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct RetargetOptions {
    /// Optional explicit `source_bone -> target_bone` name overrides.
    pub bone_map: BTreeMap<String, String>,
    /// Scale root-bone translation deltas by `target_root_z / source_root_z` (default `true`).
    pub scale_root_translation: bool,
    /// Copy morph weight tracks whose target names exist in `target_skin.morph_targets` (default `true`).
    pub preserve_morph_weights: bool,
    /// Optional override for the output clip's name (defaults to `source_clip.name`).
    pub output_clip_name: Option<String>,
}

impl Default for RetargetOptions {
    fn default() -> Self {
        Self {
            bone_map: BTreeMap::new(),
            scale_root_translation: true,
            preserve_morph_weights: true,
            output_clip_name: None,
        }
    }
}

/// Summary report returned by [`retarget_clip`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct RetargetReport {
    pub clip_name: String,
    pub matched_bones: usize,
    pub skipped_source_bones: Vec<String>,
    pub root_height_scale: f32,
    pub keyframes: usize,
    pub copied_morph_tracks: usize,
}

const BONE_ALIAS_GROUPS: &[&[&str]] = &[
    &["root", "hips", "pelvis", "cog"],
    &["spine", "spine_01", "spine1", "abdomen", "waist"],
    &[
        "chest",
        "spine_02",
        "spine2",
        "upper_chest",
        "torso",
        "ribcage",
    ],
    &["neck", "neck_01"],
    &["head", "cranium", "skull"],
    &["clavicle_l", "shoulder_l", "collar_l"],
    &["clavicle_r", "shoulder_r", "collar_r"],
    &["arm_l", "upper_arm_l", "upperarm_l", "bicep_l"],
    &["arm_r", "upper_arm_r", "upperarm_r", "bicep_r"],
    &["forearm_l", "lower_arm_l", "lowerarm_l", "elbow_l"],
    &["forearm_r", "lower_arm_r", "lowerarm_r", "elbow_r"],
    &["hand_l", "wrist_l", "palm_l"],
    &["hand_r", "wrist_r", "palm_r"],
    &["leg_l", "thigh_l", "upper_leg_l", "upperleg_l", "hip_l"],
    &["leg_r", "thigh_r", "upper_leg_r", "upperleg_r", "hip_r"],
    &["shin_l", "calf_l", "lower_leg_l", "lowerleg_l", "knee_l"],
    &["shin_r", "calf_r", "lower_leg_r", "lowerleg_r", "knee_r"],
    &["foot_l", "ankle_l", "toe_l"],
    &["foot_r", "ankle_r", "toe_r"],
];

fn validate_bone_hierarchy(bones: &[Bone], label: &str) -> Result<(), ModelError> {
    if bones.is_empty() || bones.len() > MAX_BONES {
        return Err(invalid(format!(
            "retarget_clip requires 1..={MAX_BONES} {label} bones"
        )));
    }
    let mut names = BTreeSet::new();
    for (i, b) in bones.iter().enumerate() {
        valid_name(&b.name)?;
        validate_frame(&b.rest_local)?;
        if !names.insert(&b.name) || b.parent.is_some_and(|p| p as usize >= i) {
            return Err(invalid(format!(
                "retarget_clip {label} bone names must be unique and parents must precede children"
            )));
        }
    }
    Ok(())
}

fn rest_world_frames_64(bones: &[Bone]) -> Vec<DFrame> {
    let mut out: Vec<DFrame> = Vec::with_capacity(bones.len());
    for b in bones {
        let local = DFrame::from(&b.rest_local);
        let world = b
            .parent
            .map_or_else(|| local.clone(), |p| out[p as usize].compose(&local));
        out.push(world);
    }
    out
}

#[inline]
fn mat3_transpose(m: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    std::array::from_fn(|i| std::array::from_fn(|j| m[j][i]))
}

#[inline]
fn mat3_mul(a: [[f64; 3]; 3], b: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}

fn orthonormalize_rot3(m: [[f64; 3]; 3]) -> Result<[[f32; 3]; 3], ModelError> {
    let col0 = [m[0][0], m[1][0], m[2][0]];
    let len0 = dot(col0, col0).sqrt();
    if !len0.is_finite() || len0 <= 1e-12 {
        return Err(invalid(
            "retarget_clip encountered degenerate rotation matrix",
        ));
    }
    let c0 = col0.map(|v| v / len0);

    let col1 = [m[0][1], m[1][1], m[2][1]];
    let proj01 = dot(col1, c0);
    let orth1 = [
        col1[0] - proj01 * c0[0],
        col1[1] - proj01 * c0[1],
        col1[2] - proj01 * c0[2],
    ];
    let len1 = dot(orth1, orth1).sqrt();
    if !len1.is_finite() || len1 <= 1e-12 {
        return Err(invalid(
            "retarget_clip encountered collinear rotation columns",
        ));
    }
    let c1 = orth1.map(|v| v / len1);

    let c2_raw = cross(c0, c1);
    let len2 = dot(c2_raw, c2_raw).sqrt();
    if !len2.is_finite() || len2 <= 1e-12 {
        return Err(invalid(
            "retarget_clip failed right-handed orthonormalization",
        ));
    }
    let c2 = c2_raw.map(|v| v / len2);

    Ok([
        [c0[0] as f32, c1[0] as f32, c2[0] as f32],
        [c0[1] as f32, c1[1] as f32, c2[1] as f32],
        [c0[2] as f32, c1[2] as f32, c2[2] as f32],
    ])
}

fn alias_group_index(name_lower: &str) -> Option<usize> {
    BONE_ALIAS_GROUPS
        .iter()
        .position(|group| group.contains(&name_lower))
}

fn build_bone_mapping(
    source_bones: &[Bone],
    target_bones: &[Bone],
    overrides: &BTreeMap<String, String>,
) -> Result<BTreeMap<usize, usize>, ModelError> {
    let mut src_exact: BTreeMap<&str, usize> = BTreeMap::new();
    for (i, b) in source_bones.iter().enumerate() {
        src_exact.insert(b.name.as_str(), i);
    }

    let mut dst_exact: BTreeMap<&str, usize> = BTreeMap::new();
    let mut dst_lower: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, b) in target_bones.iter().enumerate() {
        dst_exact.insert(b.name.as_str(), i);
        dst_lower
            .entry(b.name.to_ascii_lowercase())
            .or_default()
            .push(i);
    }

    let mut src_to_dst: BTreeMap<usize, usize> = BTreeMap::new();
    let mut used_dst: BTreeSet<usize> = BTreeSet::new();

    // 1. Explicit `options.bone_map` overrides first.
    for (src_name, dst_name) in overrides {
        let Some(&dst_idx) = dst_exact.get(dst_name.as_str()) else {
            return Err(invalid(format!(
                "retarget_clip bone_map target bone '{dst_name}' not found in target skeleton"
            )));
        };
        if let Some(&src_idx) = src_exact.get(src_name.as_str()) {
            if !used_dst.insert(dst_idx) {
                return Err(invalid(format!(
                    "retarget_clip bone_map maps multiple source bones to target bone '{dst_name}'"
                )));
            }
            src_to_dst.insert(src_idx, dst_idx);
        }
    }

    // 2a. Exact bone-name match.
    for (src_idx, src_bone) in source_bones.iter().enumerate() {
        if src_to_dst.contains_key(&src_idx) {
            continue;
        }
        if let Some(&dst_idx) = dst_exact.get(src_bone.name.as_str())
            && used_dst.insert(dst_idx)
        {
            src_to_dst.insert(src_idx, dst_idx);
        }
    }

    // 2b. Unambiguous case-insensitive bone-name match.
    for (src_idx, src_bone) in source_bones.iter().enumerate() {
        if src_to_dst.contains_key(&src_idx) {
            continue;
        }
        let lower = src_bone.name.to_ascii_lowercase();
        if let Some(candidates) = dst_lower.get(&lower)
            && candidates.len() == 1
            && used_dst.insert(candidates[0])
        {
            src_to_dst.insert(src_idx, candidates[0]);
        }
    }

    // 3. Cross-tier / naming-convention fallback aliases (only to unbound target bones).
    for (src_idx, src_bone) in source_bones.iter().enumerate() {
        if src_to_dst.contains_key(&src_idx) {
            continue;
        }
        let src_lower = src_bone.name.to_ascii_lowercase();
        if let Some(group_idx) = alias_group_index(&src_lower) {
            for &alias in BONE_ALIAS_GROUPS[group_idx] {
                if let Some(candidates) = dst_lower.get(alias)
                    && candidates.len() == 1
                    && used_dst.insert(candidates[0])
                {
                    src_to_dst.insert(src_idx, candidates[0]);
                    break;
                }
            }
        }
    }

    Ok(src_to_dst)
}

/// Retargets a skeletal animation [`Clip`] from `source_bones` onto `target_skin`,
/// preserving target anatomical segment lengths, scaling root-bone translation deltas
/// proportionally to root height, and conjugating local rotation deltas across differing
/// rest poses.
pub fn retarget_clip(
    source_bones: &[Bone],
    target_skin: &Definition,
    source_clip: &Clip,
    options: &RetargetOptions,
) -> Result<(Clip, RetargetReport), ModelError> {
    validate_bone_hierarchy(source_bones, "source")?;
    validate_bone_hierarchy(&target_skin.bones, "target")?;

    if source_clip.keys.is_empty() || source_clip.keys.len() > MAX_KEYS {
        return Err(invalid(format!(
            "retarget_clip requires 1..={MAX_KEYS} source keyframes"
        )));
    }
    for key in &source_clip.keys {
        if !key.time.is_finite() || key.time < 0.0 {
            return Err(invalid(
                "retarget_clip source key times must be finite and nonnegative",
            ));
        }
        if !key.pose.local_transforms.is_empty()
            && key.pose.local_transforms.len() != source_bones.len()
        {
            return Err(invalid(
                "retarget_clip source pose transforms must be empty or cover every source bone",
            ));
        }
        for frame in &key.pose.local_transforms {
            validate_frame(frame)?;
        }
    }
    if source_clip.keys.windows(2).any(|w| w[0].time >= w[1].time) {
        return Err(invalid(
            "retarget_clip source key times must increase strictly",
        ));
    }

    let output_name = options
        .output_clip_name
        .as_deref()
        .unwrap_or(source_clip.name.as_str());
    valid_name(output_name)?;

    let src_to_dst = build_bone_mapping(source_bones, &target_skin.bones, &options.bone_map)?;
    let skipped_source_bones: Vec<String> = source_bones
        .iter()
        .enumerate()
        .filter(|(i, _)| !src_to_dst.contains_key(i))
        .map(|(_, b)| b.name.clone())
        .collect();

    let src_rest_worlds = rest_world_frames_64(source_bones);
    let dst_rest_worlds = rest_world_frames_64(&target_skin.bones);

    let src_root_z = source_bones
        .iter()
        .position(|b| b.parent.is_none())
        .map_or(0.0_f64, |i| src_rest_worlds[i].translation[2]);
    let dst_root_z = target_skin
        .bones
        .iter()
        .position(|b| b.parent.is_none())
        .map_or(0.0_f64, |i| dst_rest_worlds[i].translation[2]);

    let root_height_scale = if !options.scale_root_translation {
        1.0
    } else if src_root_z.abs() > 1e-4 && dst_root_z.abs() > 1e-4 {
        (dst_root_z / src_root_z).clamp(0.1, 10.0)
    } else {
        let matched_z_span = |worlds: &[DFrame], indices: &mut dyn Iterator<Item = usize>| -> f64 {
            let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
            for i in indices {
                let z = worlds[i].translation[2];
                lo = lo.min(z);
                hi = hi.max(z);
            }
            if lo.is_finite() && hi.is_finite() {
                hi - lo
            } else {
                0.0
            }
        };
        let src_span = matched_z_span(&src_rest_worlds, &mut src_to_dst.keys().copied());
        let dst_span = matched_z_span(&dst_rest_worlds, &mut src_to_dst.values().copied());
        if src_span > 1e-4 && dst_span > 1e-4 {
            (dst_span / src_span).clamp(0.1, 10.0)
        } else {
            1.0
        }
    };

    // Precompute rest rotation matrices and conjugation transforms per matched bone pair.
    struct PairMatrices {
        src_idx: usize,
        dst_idx: usize,
        dst_is_root: bool,
        r_src_rest_t: [[f64; 3]; 3],
        r_dst_rest: [[f64; 3]; 3],
        r_rest_rel: [[f64; 3]; 3],
        r_rest_rel_t: [[f64; 3]; 3],
    }

    let pairs: Vec<PairMatrices> = src_to_dst
        .iter()
        .map(|(&src_idx, &dst_idx)| {
            let r_src_rest = source_bones[src_idx]
                .rest_local
                .rotation
                .map(|row| row.map(f64::from));
            let r_dst_rest = target_skin.bones[dst_idx]
                .rest_local
                .rotation
                .map(|row| row.map(f64::from));
            let w_src_rest = src_rest_worlds[src_idx].rotation;
            let w_dst_rest = dst_rest_worlds[dst_idx].rotation;
            let r_rest_rel = mat3_mul(mat3_transpose(w_src_rest), w_dst_rest);
            let r_rest_rel_t = mat3_transpose(r_rest_rel);
            PairMatrices {
                src_idx,
                dst_idx,
                dst_is_root: target_skin.bones[dst_idx].parent.is_none(),
                r_src_rest_t: mat3_transpose(r_src_rest),
                r_dst_rest,
                r_rest_rel,
                r_rest_rel_t,
            }
        })
        .collect();

    let target_morph_names: BTreeSet<&str> = target_skin
        .morph_targets
        .iter()
        .map(|m| m.name.as_str())
        .collect();
    let mut copied_morph_names: BTreeSet<String> = BTreeSet::new();

    let rest_target_locals: Vec<Frame> = target_skin
        .bones
        .iter()
        .map(|b| b.rest_local.clone())
        .collect();

    let mut out_keys: Vec<PoseKey> = Vec::with_capacity(source_clip.keys.len());
    for key in &source_clip.keys {
        let mut local_transforms = rest_target_locals.clone();

        for pair in &pairs {
            let src_rest = &source_bones[pair.src_idx].rest_local;
            let src_anim = key
                .pose
                .local_transforms
                .get(pair.src_idx)
                .unwrap_or(src_rest);
            if src_anim == src_rest {
                continue;
            }

            let r_src_anim = src_anim.rotation.map(|row| row.map(f64::from));
            let r_delta = mat3_mul(pair.r_src_rest_t, r_src_anim);
            let r_dst_delta = mat3_mul(pair.r_rest_rel_t, mat3_mul(r_delta, pair.r_rest_rel));
            let r_dst_anim = mat3_mul(pair.r_dst_rest, r_dst_delta);
            let rotation = orthonormalize_rot3(r_dst_anim)?;

            let dst_rest_t = target_skin.bones[pair.dst_idx].rest_local.translation;
            let translation = if pair.dst_is_root {
                std::array::from_fn(|k| {
                    let dt =
                        f64::from(src_anim.translation[k]) - f64::from(src_rest.translation[k]);
                    (f64::from(dst_rest_t[k]) + dt * root_height_scale) as f32
                })
            } else {
                dst_rest_t
            };

            let frame = Frame {
                translation,
                rotation,
            };
            validate_frame(&frame)?;
            local_transforms[pair.dst_idx] = frame;
        }

        let mut morph_weights = BTreeMap::new();
        if options.preserve_morph_weights {
            for (name, &weight) in &key.pose.morph_weights {
                if target_morph_names.contains(name.as_str()) {
                    morph_weights.insert(name.clone(), weight);
                    copied_morph_names.insert(name.clone());
                }
            }
        }

        let pose = Pose {
            local_transforms,
            morph_weights,
        };
        validate_pose(target_skin, &pose)?;
        out_keys.push(PoseKey {
            time: key.time,
            pose,
        });
    }

    let clip = Clip {
        name: output_name.to_owned(),
        keys: out_keys,
        events: source_clip.events.clone(),
    };
    let report = RetargetReport {
        clip_name: clip.name.clone(),
        matched_bones: pairs.len(),
        skipped_source_bones,
        root_height_scale: root_height_scale as f32,
        keyframes: clip.keys.len(),
        copied_morph_tracks: copied_morph_names.len(),
    };

    Ok((clip, report))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::character_skin::{
        AnimationPreset, AutoSkinOptions, MorphPreset, RigPreset, add_or_replace_morph_target,
        auto_bind, deform, frame_from_translation_euler_deg, glb, pose_from_bone_deltas,
        preset_bones, procedural_clip, procedural_morph_target_for_skin, validate,
        verify_skinned_glb,
    };
    use crate::game::{
        CharacterArchetype, CharacterBaseOptions, CharacterPose, build_character_base, export,
    };

    #[test]
    fn retarget_heroic_to_stout_scales_root_preserves_child_lengths_and_exports_glb() {
        let heroic = build_character_base(&CharacterBaseOptions {
            archetype: CharacterArchetype::Heroic,
            pose: CharacterPose::APose,
            height: 1.80,
            resolution: 22,
            ..CharacterBaseOptions::default()
        })
        .unwrap();
        let stout = build_character_base(&CharacterBaseOptions {
            archetype: CharacterArchetype::Stout,
            pose: CharacterPose::APose,
            height: 1.40,
            resolution: 22,
            ..CharacterBaseOptions::for_archetype(CharacterArchetype::Stout)
        })
        .unwrap();

        let opts = AutoSkinOptions::default();
        let heroic_bones = preset_bones(&heroic.mesh, RigPreset::HeroBiped, None).unwrap();
        let stout_bones = preset_bones(&stout.mesh, RigPreset::HeroBiped, None).unwrap();
        let heroic_def = auto_bind(&heroic.mesh, 1, heroic_bones, &opts)
            .unwrap()
            .definition;
        let mut stout_def = auto_bind(&stout.mesh, 1, stout_bones, &opts)
            .unwrap()
            .definition;

        let expected_scale = stout_def.bones[0].rest_local.translation[2]
            / heroic_def.bones[0].rest_local.translation[2];
        assert!(
            (expected_scale - (1.40_f32 / 1.80_f32)).abs() < 0.05,
            "unexpected root Z ratio: {expected_scale}"
        );

        let run = procedural_clip(&heroic_def, AnimationPreset::RunCycle, 0.8, 0.85, None).unwrap();
        let slash =
            procedural_clip(&heroic_def, AnimationPreset::SwordSlash, 0.9, 0.85, None).unwrap();
        let bow = procedural_clip(&heroic_def, AnimationPreset::BowDraw, 1.1, 0.85, None).unwrap();
        let jump =
            procedural_clip(&heroic_def, AnimationPreset::JumpLand, 1.0, 0.85, None).unwrap();

        let retarget_opts = RetargetOptions::default();
        for src_clip in [&run, &slash, &bow, &jump] {
            let (dst_clip, report) =
                retarget_clip(&heroic_def.bones, &stout_def, src_clip, &retarget_opts).unwrap();
            assert_eq!(report.clip_name, src_clip.name);
            assert_eq!(report.matched_bones, 22);
            assert!(report.skipped_source_bones.is_empty());
            assert_eq!(report.keyframes, src_clip.keys.len());
            assert!(
                (report.root_height_scale - expected_scale).abs() < 1e-4,
                "expected scale ~{expected_scale}, got {}",
                report.root_height_scale
            );

            // Child bone local translations must match Stout's rest anatomy identically;
            // root translation deltas must scale proportionally.
            let mut saw_root_motion = false;
            for (src_k, dst_k) in src_clip.keys.iter().zip(&dst_clip.keys) {
                let src_dz = src_k.pose.local_transforms[0].translation[2]
                    - heroic_def.bones[0].rest_local.translation[2];
                let dst_dz = dst_k.pose.local_transforms[0].translation[2]
                    - stout_def.bones[0].rest_local.translation[2];
                if src_dz.abs() > 1e-5 {
                    saw_root_motion = true;
                    assert!(
                        (dst_dz - src_dz * report.root_height_scale).abs() < 1e-5,
                        "clip '{}' root dz mismatch: dst={dst_dz} vs scaled={}",
                        src_clip.name,
                        src_dz * report.root_height_scale
                    );
                }
                for b in 1..stout_def.bones.len() {
                    assert_eq!(
                        dst_k.pose.local_transforms[b].translation,
                        stout_def.bones[b].rest_local.translation,
                        "child bone {} must preserve target anatomical length",
                        stout_def.bones[b].name
                    );
                }
            }
            if src_clip.name != "bow_draw" {
                assert!(
                    saw_root_motion,
                    "expected non-zero root Z delta in '{}'",
                    src_clip.name
                );
            }

            stout_def.clips.push(dst_clip);
        }

        validate(&stout.mesh, 1, &stout_def).unwrap();
        let bytes = glb(&stout.mesh, 1, &stout_def, &export::Options::default()).unwrap();
        let summary = verify_skinned_glb(&bytes).unwrap();
        assert_eq!(summary.joint_count, 22);
        assert_eq!(summary.animation_count, 4);
    }

    #[test]
    fn retarget_cross_tier_22_bone_and_13_bone_bipeds_both_directions() {
        let character = build_character_base(&CharacterBaseOptions {
            archetype: CharacterArchetype::Heroic,
            pose: CharacterPose::APose,
            height: 1.75,
            resolution: 18,
            ..CharacterBaseOptions::default()
        })
        .unwrap();

        let opts = AutoSkinOptions::default();
        let hero_def = auto_bind(
            &character.mesh,
            1,
            preset_bones(&character.mesh, RigPreset::HeroBiped, None).unwrap(),
            &opts,
        )
        .unwrap()
        .definition;
        let biped_def = auto_bind(
            &character.mesh,
            1,
            preset_bones(&character.mesh, RigPreset::Biped, None).unwrap(),
            &opts,
        )
        .unwrap()
        .definition;
        assert_eq!(hero_def.bones.len(), 22);
        assert_eq!(biped_def.bones.len(), 13);

        // 22-bone HeroBiped -> 13-bone Biped.
        let hero_walk =
            procedural_clip(&hero_def, AnimationPreset::WalkCycle, 1.2, 1.0, None).unwrap();
        let (down_clip, down_report) = retarget_clip(
            &hero_def.bones,
            &biped_def,
            &hero_walk,
            &RetargetOptions::default(),
        )
        .unwrap();
        assert_eq!(down_report.matched_bones, 13);
        let expected_skipped: Vec<String> = vec![
            "jaw",
            "eye_l",
            "eye_r",
            "clavicle_l",
            "hand_l",
            "clavicle_r",
            "hand_r",
            "foot_l",
            "foot_r",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        assert_eq!(down_report.skipped_source_bones, expected_skipped);
        let mut biped_with_clip = biped_def.clone();
        biped_with_clip.clips.push(down_clip.clone());
        validate(&character.mesh, 1, &biped_with_clip).unwrap();
        let down_glb = glb(
            &character.mesh,
            1,
            &biped_with_clip,
            &export::Options::default(),
        )
        .unwrap();
        assert_eq!(verify_skinned_glb(&down_glb).unwrap().joint_count, 13);

        // 13-bone Biped -> 22-bone HeroBiped.
        let biped_walk =
            procedural_clip(&biped_def, AnimationPreset::WalkCycle, 1.2, 1.0, None).unwrap();
        let (up_clip, up_report) = retarget_clip(
            &biped_def.bones,
            &hero_def,
            &biped_walk,
            &RetargetOptions {
                output_clip_name: Some("walk_upgraded".into()),
                ..RetargetOptions::default()
            },
        )
        .unwrap();
        assert_eq!(up_report.clip_name, "walk_upgraded");
        assert_eq!(up_report.matched_bones, 13);
        assert!(up_report.skipped_source_bones.is_empty());

        // Extra target bones (jaw, eyes, clavicles, hands, feet) remain smoothly at rest.
        for &extra_idx in &[5usize, 6, 7, 8, 11, 12, 15, 18, 21] {
            for key in &up_clip.keys {
                assert_eq!(
                    key.pose.local_transforms[extra_idx], hero_def.bones[extra_idx].rest_local,
                    "unmatched target bone {} should stay at rest",
                    hero_def.bones[extra_idx].name
                );
            }
        }
        let mut hero_with_clip = hero_def.clone();
        hero_with_clip.clips.push(up_clip);
        validate(&character.mesh, 1, &hero_with_clip).unwrap();
        let up_glb = glb(
            &character.mesh,
            1,
            &hero_with_clip,
            &export::Options::default(),
        )
        .unwrap();
        assert_eq!(verify_skinned_glb(&up_glb).unwrap().joint_count, 22);
    }

    #[test]
    fn retarget_conjugates_differing_rest_orientations_preserves_morphs_and_validates_overrides() {
        let character = build_character_base(&CharacterBaseOptions {
            archetype: CharacterArchetype::Heroic,
            pose: CharacterPose::APose,
            height: 1.75,
            resolution: 18,
            ..CharacterBaseOptions::default()
        })
        .unwrap();

        let opts = AutoSkinOptions::default();
        let mut src_bones = preset_bones(&character.mesh, RigPreset::Biped, None).unwrap();
        // Give source `arm_l` a non-identity rest orientation (simulating differing bind frames).
        src_bones[5].rest_local =
            frame_from_translation_euler_deg(src_bones[5].rest_local.translation, [0.0, 25.0, 0.0])
                .unwrap();
        let src_def = auto_bind(&character.mesh, 1, src_bones, &opts)
            .unwrap()
            .definition;

        let mut dst_def = auto_bind(
            &character.mesh,
            1,
            preset_bones(&character.mesh, RigPreset::HeroBiped, None).unwrap(),
            &opts,
        )
        .unwrap()
        .definition;
        let smile = procedural_morph_target_for_skin(
            &character.mesh,
            Some(&dst_def),
            MorphPreset::Smile,
            "smile",
            0.8,
        )
        .unwrap();
        add_or_replace_morph_target(&character.mesh, 1, &mut dst_def, smile).unwrap();

        let mut deltas = BTreeMap::new();
        deltas.insert("arm_l".into(), ([0.0; 3], [15.0, 0.0, 10.0]));
        let mut morph_weights = BTreeMap::new();
        morph_weights.insert("smile".into(), 0.75);
        morph_weights.insert("nonexistent_morph".into(), 0.5);
        let posed = pose_from_bone_deltas(&src_def, &deltas, BTreeMap::new()).unwrap();
        let clip = Clip {
            name: "test_pose".into(),
            keys: vec![
                PoseKey {
                    time: 0.0,
                    pose: Pose::default(),
                },
                PoseKey {
                    time: 0.5,
                    pose: Pose {
                        local_transforms: posed.local_transforms,
                        morph_weights,
                    },
                },
            ],
            events: Vec::new(),
        };

        let (retargeted, report) =
            retarget_clip(&src_def.bones, &dst_def, &clip, &RetargetOptions::default()).unwrap();
        assert_eq!(report.matched_bones, 13);
        assert_eq!(report.copied_morph_tracks, 1);
        assert_eq!(
            retargeted.keys[1].pose.morph_weights.get("smile").copied(),
            Some(0.75)
        );
        assert!(
            !retargeted.keys[1]
                .pose
                .morph_weights
                .contains_key("nonexistent_morph")
        );

        // Verify target deformation executes cleanly with conjugated rest rotation.
        let deformed = deform(&character.mesh, 1, &dst_def, &retargeted.keys[1].pose).unwrap();
        assert!(deformed.report.collapsed_triangles.is_empty());

        // Explicit bone_map override pointing to an unknown target bone must fail cleanly.
        let mut bad_opts = RetargetOptions::default();
        bad_opts
            .bone_map
            .insert("arm_l".into(), "no_such_target_bone".into());
        assert!(retarget_clip(&src_def.bones, &dst_def, &clip, &bad_opts).is_err());

        // Empty clip or empty source bones must fail cleanly.
        assert!(retarget_clip(&[], &dst_def, &clip, &RetargetOptions::default()).is_err());
        let empty_clip = Clip {
            name: "empty".into(),
            keys: vec![],
            events: Vec::new(),
        };
        assert!(
            retarget_clip(
                &src_def.bones,
                &dst_def,
                &empty_clip,
                &RetargetOptions::default()
            )
            .is_err()
        );
    }

    #[test]
    fn retarget_supports_explicit_bone_map_fallback_aliases_and_unscaled_root() {
        let character = build_character_base(&CharacterBaseOptions {
            archetype: CharacterArchetype::Stout,
            pose: CharacterPose::APose,
            height: 1.40,
            resolution: 18,
            ..CharacterBaseOptions::for_archetype(CharacterArchetype::Stout)
        })
        .unwrap();

        let opts = AutoSkinOptions::default();
        let target_def = auto_bind(
            &character.mesh,
            1,
            preset_bones(&character.mesh, RigPreset::Biped, None).unwrap(),
            &opts,
        )
        .unwrap()
        .definition;

        // Build a differently named source skeleton (Mixamo-style aliases + custom spine name).
        let mut src_bones = preset_bones(&character.mesh, RigPreset::Biped, None).unwrap();
        src_bones[0].name = "hips".into();
        src_bones[1].name = "custom_lumbar".into();
        src_bones[9].name = "thigh_l".into();
        src_bones[10].name = "calf_l".into();
        src_bones[0].rest_local.translation[2] *= 1.5;

        let mut src_pose_transforms: Vec<Frame> =
            src_bones.iter().map(|b| b.rest_local.clone()).collect();
        src_pose_transforms[0].translation[2] += 0.12;
        src_pose_transforms[1] = frame_from_translation_euler_deg(
            src_bones[1].rest_local.translation,
            [-10.0, 0.0, 0.0],
        )
        .unwrap();
        src_pose_transforms[9] =
            frame_from_translation_euler_deg(src_bones[9].rest_local.translation, [18.0, 0.0, 0.0])
                .unwrap();

        let src_clip = Clip {
            name: "alias_clip".into(),
            keys: vec![
                PoseKey {
                    time: 0.0,
                    pose: Pose::default(),
                },
                PoseKey {
                    time: 0.5,
                    pose: Pose {
                        local_transforms: src_pose_transforms,
                        morph_weights: BTreeMap::new(),
                    },
                },
            ],
            events: Vec::new(),
        };

        let mut bone_map = BTreeMap::new();
        bone_map.insert("custom_lumbar".into(), "spine".into());
        let (retargeted, report) = retarget_clip(
            &src_bones,
            &target_def,
            &src_clip,
            &RetargetOptions {
                bone_map,
                scale_root_translation: false,
                preserve_morph_weights: true,
                output_clip_name: None,
            },
        )
        .unwrap();

        assert_eq!(report.matched_bones, 13);
        assert!(report.skipped_source_bones.is_empty());
        assert_eq!(report.root_height_scale, 1.0);

        // Root translation delta is unscaled (0.12) when `scale_root_translation == false`.
        let dz = retargeted.keys[1].pose.local_transforms[0].translation[2]
            - target_def.bones[0].rest_local.translation[2];
        assert!(
            (dz - 0.12).abs() < 1e-5,
            "expected unscaled dz=0.12, got {dz}"
        );
        // Explicit override `custom_lumbar -> spine` and alias `thigh_l -> leg_l` transferred rotations.
        assert_ne!(
            retargeted.keys[1].pose.local_transforms[1].rotation,
            target_def.bones[1].rest_local.rotation
        );
        assert_ne!(
            retargeted.keys[1].pose.local_transforms[9].rotation,
            target_def.bones[9].rest_local.rotation
        );
    }
}
