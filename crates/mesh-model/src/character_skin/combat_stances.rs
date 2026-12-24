//! Expressive combat-ready procedural clip stances (`combat_idle` and `predator_crouch`)
//! for 22-bone `HeroBiped` and 13-bone `Biped` skeletons.

use super::{AnimationPreset, Definition};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const KEY_COUNT: usize = 9;
pub(crate) const ATTACK_PROFILE: [f64; KEY_COUNT] =
    [0.0, -0.45, -0.80, 0.25, 1.00, 0.75, 0.35, 0.10, 0.0];
pub(crate) const JUMP_Z_PROFILE: [f64; KEY_COUNT] =
    [0.0, -0.09, 0.14, 0.26, 0.30, 0.12, -0.10, -0.03, 0.0];
pub(crate) const JUMP_CROUCH_PROFILE: [f64; KEY_COUNT] =
    [0.0, 1.0, -0.25, 0.0, 0.0, 0.15, 1.05, 0.30, 0.0];
pub(crate) const JUMP_TUCK_PROFILE: [f64; KEY_COUNT] =
    [0.0, 0.0, 0.20, 0.90, 1.00, 0.35, 0.0, 0.0, 0.0];
pub(crate) const JUMP_ARM_PROFILE: [f64; KEY_COUNT] =
    [0.0, -0.65, 0.85, 1.00, 0.90, 0.45, -0.35, -0.10, 0.0];
pub(crate) const ROLL_PITCH_PROFILE: [f64; KEY_COUNT] = [
    0.0, -35.0, -105.0, -180.0, -255.0, -320.0, -352.0, -360.0, 0.0,
];
pub(crate) const ROLL_CANT_PROFILE: [f64; KEY_COUNT] =
    [0.0, 10.0, 18.0, 12.0, -6.0, -8.0, -3.0, 0.0, 0.0];
pub(crate) const ROLL_Z_PROFILE: [f64; KEY_COUNT] =
    [0.0, -0.11, -0.22, -0.25, -0.21, -0.14, -0.07, -0.02, 0.0];
pub(crate) const ROLL_TUCK_PROFILE: [f64; KEY_COUNT] =
    [0.0, 0.55, 1.00, 1.00, 0.90, 0.55, 0.30, 0.10, 0.0];
pub(crate) const SLASH_WIND_PROFILE: [f64; KEY_COUNT] =
    [0.0, 0.65, 1.00, -0.25, -1.00, -0.80, -0.35, -0.10, 0.0];
pub(crate) const SLASH_RAISE_PROFILE: [f64; KEY_COUNT] =
    [0.0, 0.70, 1.00, 0.25, -0.55, -0.45, -0.15, 0.0, 0.0];
pub(crate) const SLASH_LUNGE_PROFILE: [f64; KEY_COUNT] =
    [0.0, 0.15, 0.25, 0.75, 1.00, 0.65, 0.25, 0.08, 0.0];
pub(crate) const BOW_STANCE_PROFILE: [f64; KEY_COUNT] =
    [0.0, 0.70, 0.95, 1.00, 1.00, 0.95, 0.75, 0.30, 0.0];
pub(crate) const BOW_DRAW_PROFILE: [f64; KEY_COUNT] =
    [0.0, 0.35, 0.75, 1.00, 1.00, 0.35, 0.15, 0.05, 0.0];
pub(crate) const BOW_RECOIL_PROFILE: [f64; KEY_COUNT] =
    [0.0, 0.0, 0.0, 0.0, 0.0, 1.00, 0.35, 0.0, 0.0];
pub(crate) const HIT_RECOIL_PROFILE: [f64; KEY_COUNT] =
    [0.0, 0.90, 1.00, 0.65, 0.15, -0.15, -0.05, 0.0, 0.0];
pub(crate) const HIT_FLAIL_PROFILE: [f64; KEY_COUNT] =
    [0.0, 1.00, 0.85, 0.45, 0.15, 0.05, 0.0, 0.0, 0.0];
pub(crate) const DEATH_Z_PROFILE: [f64; KEY_COUNT] =
    [0.0, -0.04, -0.15, -0.27, -0.37, -0.43, -0.41, -0.43, -0.43];
pub(crate) const DEATH_Y_PROFILE: [f64; KEY_COUNT] =
    [0.0, -0.04, -0.10, -0.18, -0.24, -0.28, -0.28, -0.29, -0.29];
pub(crate) const DEATH_RX_PROFILE: [f64; KEY_COUNT] =
    [0.0, 10.0, 22.0, 46.0, 70.0, 84.0, 82.0, 87.0, 88.0];
pub(crate) const DEATH_RY_PROFILE: [f64; KEY_COUNT] =
    [0.0, 3.0, 7.0, 13.0, 17.0, 18.0, 16.0, 16.0, 16.0];
pub(crate) const DEATH_STAGGER_PROFILE: [f64; KEY_COUNT] =
    [0.0, 1.00, 0.65, 0.25, 0.05, 0.0, 0.0, 0.0, 0.0];
pub(crate) const DEATH_BUCKLE_PROFILE: [f64; KEY_COUNT] =
    [0.0, 0.20, 0.90, 0.65, 0.35, 0.20, 0.22, 0.18, 0.18];
pub(crate) const DEATH_SLACK_PROFILE: [f64; KEY_COUNT] =
    [0.0, 0.10, 0.35, 0.65, 0.85, 1.00, 0.95, 1.00, 1.00];

impl AnimationPreset {
    /// Canonical `snake_case` clip name used when no custom name is provided.
    pub(crate) fn default_clip_name(self) -> &'static str {
        match self {
            Self::IdleBreathe => "idle_breathe",
            Self::WalkCycle => "walk_cycle",
            Self::WindSway => "wind_sway",
            Self::HingeSwing => "hinge_swing",
            Self::AttackSwing => "attack_swing",
            Self::RunCycle => "run_cycle",
            Self::JumpLand => "jump_land",
            Self::CrouchIdle => "crouch_idle",
            Self::DodgeRoll => "dodge_roll",
            Self::SwordSlash => "sword_slash",
            Self::BowDraw => "bow_draw",
            Self::HitReact => "hit_react",
            Self::DeathCollapse => "death_collapse",
            Self::CombatIdle => "combat_idle",
            Self::PredatorCrouch => "predator_crouch",
        }
    }
}

#[inline]
fn clamp_deg(deg: f64, max_abs: f64) -> f64 {
    deg.clamp(-max_abs, max_abs)
}

/// Evaluates bone pose deltas for one keyframe of [`AnimationPreset::CombatIdle`]:
/// grounded heroic warrior guard stance with flexed knees (`~12°`), angled torso (`~14°`),
/// lowered right upper arm + bent elbow (`~45°`) holding a `weapon_hand_r` polearm upright
/// and forward in guard, braced off-hand, and subtle breathing motion.
#[allow(clippy::too_many_arguments)]
pub(crate) fn eval_combat_idle(
    def: &Definition,
    bone_names: &BTreeSet<&str>,
    amp: f64,
    pulse: f64,
    wave: f64,
    rig_scale: f64,
    l_side: f64,
    r_side: f64,
    rot_deltas: &mut BTreeMap<String, [f64; 3]>,
    xform_deltas: &mut BTreeMap<String, ([f32; 3], [f64; 3])>,
) {
    let has = |n: &str| bone_names.contains(n);
    let mut set_xform = |bone: &str, trans: [f32; 3], rot_deg: [f64; 3]| {
        if has(bone) {
            xform_deltas.insert(bone.to_owned(), (trans, rot_deg));
        }
    };
    let mut set_rot = |bone: &str, rot_deg: [f64; 3]| {
        if has(bone) {
            rot_deltas.insert(bone.to_owned(), rot_deg);
        }
    };

    let c = amp.min(1.5);
    if has("arm_r") || has("forearm_r") || has("leg_l") || has("spine") {
        let root_z = ((-0.024 * c + 0.007 * amp * pulse) * rig_scale) as f32;
        set_xform(
            "root",
            [0.0, 0.0, root_z],
            [
                clamp_deg(-2.0 * c, 8.0),
                0.0,
                l_side * clamp_deg(14.0 * c, 24.0),
            ],
        );
        set_rot(
            "spine",
            [
                clamp_deg(-4.0 * c + 1.8 * amp * pulse, 12.0),
                0.0,
                -l_side * clamp_deg(4.0 * c, 12.0),
            ],
        );
        set_rot(
            "chest",
            [
                clamp_deg(-3.0 * c + 2.6 * amp * pulse, 12.0),
                0.0,
                -l_side * clamp_deg(4.5 * c, 12.0),
            ],
        );
        set_rot(
            "neck",
            [
                clamp_deg(3.5 * c - 1.2 * amp * pulse, 10.0),
                0.0,
                -l_side * clamp_deg(3.0 * c, 10.0),
            ],
        );
        set_rot(
            "head",
            [
                clamp_deg(3.5 * c - 1.5 * amp * pulse, 12.0),
                0.0,
                -l_side * clamp_deg(3.5 * c + 1.2 * amp * wave, 14.0),
            ],
        );
        set_rot("jaw", [clamp_deg(1.2 * amp * pulse, 6.0), 0.0, 0.0]);

        // Right weapon arm: lowered cleanly out of A-pose & elbow bent forward ~45° in guard,
        // with wrist counter-roll keeping `weapon_hand_r` +Z upright and forward.
        set_rot(
            "clavicle_r",
            [
                0.0,
                r_side * clamp_deg(5.0 * c - 1.2 * amp * pulse, 12.0),
                r_side * clamp_deg(4.0 * c, 10.0),
            ],
        );
        set_rot(
            "arm_r",
            [
                clamp_deg(6.0 * c + 1.8 * amp * pulse, 16.0),
                r_side * clamp_deg(24.0 * c - 2.0 * amp * pulse, 36.0),
                r_side * clamp_deg(16.0 * c + 1.5 * amp * wave, 28.0),
            ],
        );
        set_rot(
            "forearm_r",
            [
                clamp_deg(12.0 * c + 1.5 * amp * pulse, 22.0),
                -r_side * clamp_deg(10.0 * c, 18.0),
                r_side * clamp_deg(45.0 * c + 2.0 * amp * pulse, 60.0),
            ],
        );
        set_rot(
            "hand_r",
            [
                clamp_deg(-10.0 * c + 1.5 * amp * wave, 20.0),
                -r_side * clamp_deg(14.0 * c, 24.0),
                -r_side * clamp_deg(16.0 * c, 28.0),
            ],
        );

        // Left off-hand: lowered & braced forward-down for balance/shield guard.
        set_rot(
            "clavicle_l",
            [
                0.0,
                l_side * clamp_deg(5.0 * c - 1.2 * amp * pulse, 12.0),
                l_side * clamp_deg(4.0 * c, 10.0),
            ],
        );
        set_rot(
            "arm_l",
            [
                clamp_deg(5.0 * c + 1.5 * amp * pulse, 14.0),
                l_side * clamp_deg(26.0 * c - 2.0 * amp * pulse, 38.0),
                l_side * clamp_deg(22.0 * c - 1.5 * amp * wave, 34.0),
            ],
        );
        set_rot(
            "forearm_l",
            [
                clamp_deg(8.0 * c + 1.5 * amp * pulse, 18.0),
                0.0,
                l_side * clamp_deg(34.0 * c + 2.0 * amp * pulse, 50.0),
            ],
        );
        set_rot(
            "hand_l",
            [clamp_deg(-4.0 * c + 2.0 * amp * wave, 14.0), 0.0, 0.0],
        );

        // Grounded athletic stance (~12° knee flex, Foot-IK friendly).
        set_rot(
            "leg_l",
            [clamp_deg(13.0 * c - 1.0 * amp * pulse, 22.0), 0.0, 0.0],
        );
        set_rot(
            "shin_l",
            [clamp_deg(-14.0 * c + 1.2 * amp * pulse, 24.0), 0.0, 0.0],
        );
        set_rot("foot_l", [clamp_deg(4.0 * c, 12.0), 0.0, 0.0]);
        set_rot(
            "leg_r",
            [clamp_deg(10.0 * c - 1.0 * amp * pulse, 20.0), 0.0, 0.0],
        );
        set_rot(
            "shin_r",
            [clamp_deg(-11.0 * c + 1.2 * amp * pulse, 22.0), 0.0, 0.0],
        );
        set_rot("foot_r", [clamp_deg(3.0 * c, 10.0), 0.0, 0.0]);
    } else {
        let root_z = ((-0.02 * c + 0.008 * amp * pulse) * rig_scale) as f32;
        set_xform(
            &def.bones[0].name,
            [0.0, 0.0, root_z],
            [clamp_deg(-3.0 * c + 2.0 * amp * pulse, 12.0), 0.0, 0.0],
        );
    }
}

/// Evaluates bone pose deltas for one keyframe of [`AnimationPreset::PredatorCrouch`]:
/// hunched predatory mob stance with forward spine hunch, lowered head, crouched knees,
/// and dropped arms with forward-bent elbows ready to lunge.
#[allow(clippy::too_many_arguments)]
pub(crate) fn eval_predator_crouch(
    def: &Definition,
    bone_names: &BTreeSet<&str>,
    amp: f64,
    pulse: f64,
    wave: f64,
    rig_scale: f64,
    l_side: f64,
    r_side: f64,
    rot_deltas: &mut BTreeMap<String, [f64; 3]>,
    xform_deltas: &mut BTreeMap<String, ([f32; 3], [f64; 3])>,
) {
    let has = |n: &str| bone_names.contains(n);
    let mut set_xform = |bone: &str, trans: [f32; 3], rot_deg: [f64; 3]| {
        if has(bone) {
            xform_deltas.insert(bone.to_owned(), (trans, rot_deg));
        }
    };
    let mut set_rot = |bone: &str, rot_deg: [f64; 3]| {
        if has(bone) {
            rot_deltas.insert(bone.to_owned(), rot_deg);
        }
    };

    let c = amp.min(1.5);
    if has("root") || has("leg_l") || has("leg_r") || has("spine") {
        let root_z = ((-0.105 * c + 0.012 * amp * pulse) * rig_scale) as f32;
        set_xform(
            "root",
            [0.0, 0.0, root_z],
            [
                clamp_deg(-6.0 * c, 14.0),
                0.0,
                l_side * clamp_deg(3.0 * amp * wave, 10.0),
            ],
        );
        set_rot(
            "spine",
            [
                clamp_deg(-15.0 * c + 2.5 * amp * pulse, 26.0),
                0.0,
                l_side * clamp_deg(2.5 * amp * wave, 10.0),
            ],
        );
        set_rot(
            "chest",
            [
                clamp_deg(-13.0 * c + 3.0 * amp * pulse, 24.0),
                0.0,
                l_side * clamp_deg(3.0 * amp * wave, 10.0),
            ],
        );
        set_rot(
            "neck",
            [
                clamp_deg(10.0 * c - 2.0 * amp * pulse, 20.0),
                0.0,
                -l_side * clamp_deg(2.0 * amp * wave, 8.0),
            ],
        );
        set_rot(
            "head",
            [
                clamp_deg(12.0 * c - 2.2 * amp * pulse, 22.0),
                0.0,
                -l_side * clamp_deg(3.0 * amp * wave, 10.0),
            ],
        );
        set_rot(
            "jaw",
            [clamp_deg(3.0 * c + 2.5 * amp * pulse, 10.0), 0.0, 0.0],
        );

        set_rot(
            "clavicle_l",
            [
                0.0,
                l_side * clamp_deg(6.0 * c - 1.5 * amp * pulse, 14.0),
                l_side * clamp_deg(8.0 * c, 16.0),
            ],
        );
        set_rot(
            "clavicle_r",
            [
                0.0,
                r_side * clamp_deg(6.0 * c - 1.5 * amp * pulse, 14.0),
                r_side * clamp_deg(8.0 * c, 16.0),
            ],
        );
        set_rot(
            "arm_l",
            [
                clamp_deg(10.0 * c + 2.5 * amp * wave, 22.0),
                l_side * clamp_deg(26.0 * c - 2.0 * amp * pulse, 38.0),
                l_side * clamp_deg(24.0 * c + 2.5 * amp * pulse, 38.0),
            ],
        );
        set_rot(
            "forearm_l",
            [
                clamp_deg(12.0 * c + 2.0 * amp * pulse, 24.0),
                0.0,
                l_side * clamp_deg(38.0 * c + 3.0 * amp * pulse, 52.0),
            ],
        );
        set_rot(
            "hand_l",
            [clamp_deg(-10.0 * c + 3.0 * amp * wave, 20.0), 0.0, 0.0],
        );
        set_rot(
            "arm_r",
            [
                clamp_deg(10.0 * c - 2.5 * amp * wave, 22.0),
                r_side * clamp_deg(26.0 * c - 2.0 * amp * pulse, 38.0),
                r_side * clamp_deg(24.0 * c + 2.5 * amp * pulse, 38.0),
            ],
        );
        set_rot(
            "forearm_r",
            [
                clamp_deg(12.0 * c + 2.0 * amp * pulse, 24.0),
                0.0,
                r_side * clamp_deg(38.0 * c + 3.0 * amp * pulse, 52.0),
            ],
        );
        set_rot(
            "hand_r",
            [clamp_deg(-10.0 * c - 3.0 * amp * wave, 20.0), 0.0, 0.0],
        );

        let hip_flex = clamp_deg(24.0 * c - 2.0 * amp * pulse, 38.0);
        let knee_bend = clamp_deg(-29.0 * c + 2.5 * amp * pulse, 44.0);
        let ankle_flex = clamp_deg(10.0 * c - 1.0 * amp * pulse, 20.0);
        set_rot("leg_l", [hip_flex, 0.0, 0.0]);
        set_rot("shin_l", [knee_bend, 0.0, 0.0]);
        set_rot("foot_l", [ankle_flex, 0.0, 0.0]);
        set_rot("leg_r", [hip_flex, 0.0, 0.0]);
        set_rot("shin_r", [knee_bend, 0.0, 0.0]);
        set_rot("foot_r", [ankle_flex, 0.0, 0.0]);
    } else {
        let root_z = ((-0.08 * c + 0.01 * amp * pulse) * rig_scale) as f32;
        set_xform(
            &def.bones[0].name,
            [0.0, 0.0, root_z],
            [clamp_deg(-10.0 * c + 2.0 * amp * pulse, 22.0), 0.0, 0.0],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::character_skin::{
        AutoSkinOptions, FootIkLockOptions, RigPreset, auto_bind, lock_feet_to_ground,
        preset_bones, procedural_clip,
    };
    use crate::game::{CharacterBaseOptions, CharacterPose, build_character_base};

    fn bone_world_pos(
        def: &Definition,
        pose: &crate::character_skin::Pose,
        name: &str,
    ) -> [f64; 3] {
        let mut world: Vec<crate::assembly::Frame> = Vec::with_capacity(def.bones.len());
        for (i, bone) in def.bones.iter().enumerate() {
            let local = pose.local_transforms.get(i).unwrap_or(&bone.rest_local);
            let wf = match bone.parent.and_then(|p| world.get(p as usize)) {
                Some(parent_f) => parent_f.compose(local),
                None => local.clone(),
            };
            world.push(wf);
        }
        let idx = def
            .bones
            .iter()
            .position(|b| b.name == name)
            .expect("bone exists");
        world[idx].translation.map(f64::from)
    }

    #[test]
    fn combat_idle_and_predator_crouch_drop_arms_flex_knees_lock_feet_and_are_deterministic() {
        let base = build_character_base(&CharacterBaseOptions {
            pose: CharacterPose::APose,
            resolution: 22,
            height: 1.80,
            ..CharacterBaseOptions::default()
        })
        .expect("character base");

        let bones = preset_bones(&base.mesh, RigPreset::HeroBiped, None).expect("hero bones");
        let def = auto_bind(&base.mesh, 1, bones, &AutoSkinOptions::default())
            .expect("auto_bind")
            .definition;

        let rest_pose = crate::character_skin::Pose::default();
        let rest_hand_r = bone_world_pos(&def, &rest_pose, "hand_r");
        let rest_hand_l = bone_world_pos(&def, &rest_pose, "hand_l");
        let rest_shin_l = bone_world_pos(&def, &rest_pose, "shin_l");
        let rest_root = bone_world_pos(&def, &rest_pose, "root");

        for (preset, expected_name) in [
            (AnimationPreset::CombatIdle, "combat_idle"),
            (AnimationPreset::PredatorCrouch, "predator_crouch"),
        ] {
            let encoded = serde_json::to_string(&preset).expect("serialize");
            assert_eq!(encoded, format!("\"{expected_name}\""));
            let decoded: AnimationPreset = serde_json::from_str(&encoded).expect("deserialize");
            assert_eq!(decoded, preset);

            let clip_a = procedural_clip(&def, preset, 1.6, 1.0, None).expect("clip_a");
            let clip_b = procedural_clip(&def, preset, 1.6, 1.0, None).expect("clip_b");
            assert_eq!(
                clip_a, clip_b,
                "{expected_name} must be bit-exact deterministic"
            );
            assert_eq!(clip_a.name, expected_name);
            assert_eq!(
                clip_a.keys.first().unwrap().pose,
                clip_a.keys.last().unwrap().pose,
                "{expected_name} must loop seamlessly"
            );

            // Inspect mid-stance frame: arms dropped/pulled forward out of A-pose, knees flexed.
            let mid_pose = &clip_a.keys[4].pose;
            let hand_r = bone_world_pos(&def, mid_pose, "hand_r");
            let hand_l = bone_world_pos(&def, mid_pose, "hand_l");
            let shin_l = bone_world_pos(&def, mid_pose, "shin_l");
            let root = bone_world_pos(&def, mid_pose, "root");

            let hand_r_fwd = hand_r[1] - rest_hand_r[1];
            let hand_l_fwd = hand_l[1] - rest_hand_l[1];
            let hand_r_inward = hand_r[0] - rest_hand_r[0]; // right arm (-X) moves toward 0 (+X)
            let knee_fwd = shin_l[1] - rest_shin_l[1];
            let root_drop = rest_root[2] - root[2];

            assert!(
                hand_r_fwd > 0.08 && hand_l_fwd > 0.08,
                "{expected_name} arms must swing forward out of A-pose (hand_r_fwd={hand_r_fwd:.3}, hand_l_fwd={hand_l_fwd:.3})"
            );
            assert!(
                hand_r_inward > 0.05,
                "{expected_name} right arm must drop inward from A-pose (hand_r_inward={hand_r_inward:.3})"
            );
            assert!(
                knee_fwd > 0.025 && root_drop > 0.015,
                "{expected_name} knees must flex and hips lower (knee_fwd={knee_fwd:.3}, root_drop={root_drop:.3})"
            );

            // Verify Foot-IK compatibility (`lock_feet_to_ground`).
            let (locked_clip, _ik_report) =
                lock_feet_to_ground(&def, &clip_a, None, &FootIkLockOptions::default())
                    .expect("Foot-IK lock must succeed on combat stances");
            assert_eq!(
                locked_clip.keys.len(),
                clip_a.keys.len(),
                "{expected_name} Foot-IK must preserve all keyframes"
            );
        }
    }
}
