//! Parametric organic character base preset silhouettes (`Heroic`, `Stylized`, `Athletic`,
//! `Stout`, `Quadruped`) expressed as deterministic SDF node lists and anatomical landmarks.

use crate::sdf::{SdfBoolOp, SdfNode, SdfPrimitiveKind};
use serde::{Deserialize, Serialize};

/// Body silhouette archetype for parametric character base construction.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum CharacterArchetype {
    #[default]
    Heroic,
    Stylized,
    Athletic,
    Stout,
    Quadruped,
}

impl CharacterArchetype {
    /// Canonical `snake_case` identifier for this archetype.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Heroic => "heroic",
            Self::Stylized => "stylized",
            Self::Athletic => "athletic",
            Self::Stout => "stout",
            Self::Quadruped => "quadruped",
        }
    }
}

/// Bind rest pose for parametric character base construction.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum CharacterPose {
    /// Natural ~38° lowered arms for cleaner shoulder skinning deformation.
    #[default]
    APose,
    /// Horizontal outstretched arms.
    TPose,
}

/// Parameters controlling parametric character base preset synthesis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(default)]
pub struct CharacterBaseOptions {
    pub archetype: CharacterArchetype,
    pub pose: CharacterPose,
    /// Target standing height in meters (default `1.75` for bipeds, `1.15` via
    /// [`CharacterBaseOptions::for_archetype`] for `Quadruped`).
    pub height: f64,
    /// Head-to-height proportion (`0.08..=0.25`; default `0.125` heroic / `0.16` stylized).
    pub head_ratio: f64,
    /// Multiplier for shoulder breadth (`0.6..=1.6`, default `1.0`).
    pub shoulder_width: f64,
    /// Multiplier for hip/pelvis breadth (`0.6..=1.6`, default `1.0`).
    pub hip_width: f64,
    /// Multiplier for chest-to-waist taper (`0.6..=1.5`, default `1.0`).
    pub torso_taper: f64,
    /// Multiplier for arm/leg thickness (`0.6..=1.6`, default `1.0`).
    pub limb_thickness: f64,
    /// SDF grid resolution along the longest axis (`16..=48`, default `26`).
    pub resolution: usize,
}

impl Default for CharacterBaseOptions {
    fn default() -> Self {
        Self {
            archetype: CharacterArchetype::Heroic,
            pose: CharacterPose::APose,
            height: 1.75,
            head_ratio: 0.125,
            shoulder_width: 1.0,
            hip_width: 1.0,
            torso_taper: 1.0,
            limb_thickness: 1.0,
            resolution: 26,
        }
    }
}

impl CharacterBaseOptions {
    /// Returns tuned default options for the given [`CharacterArchetype`].
    pub fn for_archetype(archetype: CharacterArchetype) -> Self {
        match archetype {
            CharacterArchetype::Heroic => Self::default(),
            CharacterArchetype::Stylized => Self {
                archetype,
                height: 1.65,
                head_ratio: 0.16,
                ..Self::default()
            },
            CharacterArchetype::Athletic => Self {
                archetype,
                height: 1.75,
                head_ratio: 0.13,
                ..Self::default()
            },
            CharacterArchetype::Stout => Self {
                archetype,
                height: 1.45,
                head_ratio: 0.15,
                shoulder_width: 1.12,
                hip_width: 1.15,
                torso_taper: 0.85,
                limb_thickness: 1.18,
                ..Self::default()
            },
            CharacterArchetype::Quadruped => Self {
                archetype,
                height: 1.15,
                head_ratio: 0.20,
                ..Self::default()
            },
        }
    }
}

/// Tuned default [`CharacterBaseOptions`] for the `Heroic` biped preset.
pub fn heroic_options() -> CharacterBaseOptions {
    CharacterBaseOptions::for_archetype(CharacterArchetype::Heroic)
}

/// Tuned default [`CharacterBaseOptions`] for the `Stylized` biped preset.
pub fn stylized_options() -> CharacterBaseOptions {
    CharacterBaseOptions::for_archetype(CharacterArchetype::Stylized)
}

/// Tuned default [`CharacterBaseOptions`] for the `Athletic` biped preset.
pub fn athletic_options() -> CharacterBaseOptions {
    CharacterBaseOptions::for_archetype(CharacterArchetype::Athletic)
}

/// Tuned default [`CharacterBaseOptions`] for the `Stout` biped preset.
pub fn stout_options() -> CharacterBaseOptions {
    CharacterBaseOptions::for_archetype(CharacterArchetype::Stout)
}

/// Tuned default [`CharacterBaseOptions`] for the `Quadruped` creature preset.
pub fn quadruped_options() -> CharacterBaseOptions {
    CharacterBaseOptions::for_archetype(CharacterArchetype::Quadruped)
}

/// Archetype proportion multipliers for biped silhouette generation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BipedProfile {
    pub base_head_ratio: f64,
    pub shoulder_scale: f64,
    pub chest_depth_scale: f64,
    pub waist_scale: f64,
    pub hip_scale: f64,
    pub limb_scale: f64,
    pub arm_len_scale: f64,
    pub hand_scale: f64,
    pub foot_scale: f64,
}

/// Returns the proportion profile for a biped [`CharacterArchetype`].
///
/// Panics if called with [`CharacterArchetype::Quadruped`]; use [`build_quadruped_nodes`] for
/// quadrupeds.
pub fn biped_profile(archetype: CharacterArchetype) -> BipedProfile {
    match archetype {
        CharacterArchetype::Heroic => BipedProfile {
            base_head_ratio: 0.125,
            shoulder_scale: 1.10,
            chest_depth_scale: 1.05,
            waist_scale: 0.90,
            hip_scale: 0.98,
            limb_scale: 1.04,
            arm_len_scale: 1.02,
            hand_scale: 1.02,
            foot_scale: 1.02,
        },
        CharacterArchetype::Stylized => BipedProfile {
            base_head_ratio: 0.158,
            shoulder_scale: 0.94,
            chest_depth_scale: 0.92,
            waist_scale: 0.84,
            hip_scale: 0.96,
            limb_scale: 0.90,
            arm_len_scale: 0.98,
            hand_scale: 1.05,
            foot_scale: 1.05,
        },
        CharacterArchetype::Athletic => BipedProfile {
            base_head_ratio: 0.132,
            shoulder_scale: 1.02,
            chest_depth_scale: 0.98,
            waist_scale: 0.92,
            hip_scale: 0.98,
            limb_scale: 0.98,
            arm_len_scale: 1.00,
            hand_scale: 0.98,
            foot_scale: 1.00,
        },
        CharacterArchetype::Stout => BipedProfile {
            base_head_ratio: 0.148,
            shoulder_scale: 1.18,
            chest_depth_scale: 1.24,
            waist_scale: 1.26,
            hip_scale: 1.18,
            limb_scale: 1.20,
            arm_len_scale: 0.90,
            hand_scale: 1.16,
            foot_scale: 1.14,
        },
        CharacterArchetype::Quadruped => unreachable!("quadruped uses dedicated builder"),
    }
}

/// Anatomical socket anchor landmarks emitted by [`build_biped_nodes`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BipedLandmarks {
    pub head_center: [f64; 3],
    pub z_chest: f64,
    pub chest_front_y: f64,
    pub chest_back_y: f64,
    pub z_waist: f64,
    pub hand_grip_r: [f64; 3],
}

/// Anatomical socket anchor landmarks emitted by [`build_quadruped_nodes`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QuadrupedLandmarks {
    pub head_center: [f64; 3],
    pub head_top_z: f64,
    pub neck_mid: [f64; 3],
    pub back_mount: [f64; 3],
    pub chest_front: [f64; 3],
    pub tail_tip: [f64; 3],
}

#[inline]
fn add3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
fn scale3(v: [f64; 3], s: f64) -> [f64; 3] {
    [v[0] * s, v[1] * s, v[2] * s]
}

/// Builds the smooth-blend SDF primitive tree and anatomical socket landmarks for a biped
/// archetype (`Heroic`, `Stylized`, `Athletic`, or `Stout`).
pub fn build_biped_nodes(
    options: &CharacterBaseOptions,
    resolution: usize,
) -> (Vec<SdfNode>, BipedLandmarks) {
    let profile = biped_profile(options.archetype);
    let h = options.height;
    let sw = options.shoulder_width * profile.shoulder_scale;
    let hw = options.hip_width * profile.hip_scale;
    let tt = options.torso_taper;
    let lt = options.limb_thickness * profile.limb_scale;

    // Blend archetype head ratio with caller's head_ratio (preserving default Heroic 0.125).
    let hr = if (options.head_ratio - 0.125).abs() <= 1e-6 {
        profile.base_head_ratio
    } else {
        options.head_ratio
    }
    .clamp(0.08, 0.25);

    // Minimum radius (>= 0.78 * cell_size) so diagonal limbs never pinch off into disconnected voxels.
    let approx_cell = (h * 1.12) / resolution as f64;
    let min_r = (0.78 * approx_cell).max(0.024 * h);

    // Vertical landmarks (Z = 0 at ground, Z = h at crown).
    let head_h = hr * h;
    let z_head = h - 0.50 * head_h;
    let z_neck_top = h - 0.94 * head_h;
    let z_neck_bot = h - 1.32 * head_h;
    let z_shoulder = z_neck_bot - 0.030 * h;
    let z_chest = z_neck_bot - 0.095 * h;
    let z_waist = z_neck_bot - 0.225 * h;
    let z_pelvis = z_neck_bot - 0.315 * h;
    let z_hip = z_pelvis - 0.025 * h;
    let z_knee = 0.255 * h;
    let foot_r = (0.028 * h * profile.foot_scale * lt.sqrt()).max(min_r);
    let z_ankle = foot_r + 0.026 * h;

    let blend_tight = 0.018 * h;
    let blend_med = 0.032 * h;
    let blend_soft = 0.044 * h;

    let mut nodes = Vec::with_capacity(28);

    // 1. Torso core: ribcage / upper chest + pectorals + waist + pelvis.
    let chest_rx = (0.096 * h * sw).max(min_r * 1.6);
    let chest_ry = (0.068 * h * profile.chest_depth_scale).max(min_r * 1.3);
    let chest_rz = (0.088 * h).max(min_r * 1.5);
    nodes.push(SdfNode {
        kind: SdfPrimitiveKind::Ellipsoid {
            center: [0.0, -0.004 * h, z_chest],
            radii: [chest_rx, chest_ry, chest_rz],
            rotation_deg: [-4.0, 0.0, 0.0],
        },
        op: SdfBoolOp::SmoothUnion,
        blend_radius: blend_med,
        mirror_x: false,
        label: Some("chest".into()),
    });

    // Subtle chest/clavicle fullness (mirrored).
    nodes.push(SdfNode {
        kind: SdfPrimitiveKind::Ellipsoid {
            center: [
                0.048 * h * sw,
                0.032 * h * profile.chest_depth_scale,
                z_chest + 0.014 * h,
            ],
            radii: [
                (0.056 * h * sw).max(min_r),
                (0.046 * h * profile.chest_depth_scale).max(min_r),
                (0.052 * h).max(min_r),
            ],
            rotation_deg: [0.0, 0.0, -10.0],
        },
        op: SdfBoolOp::SmoothUnion,
        blend_radius: blend_med,
        mirror_x: true,
        label: Some("chest".into()),
    });

    // Upper-to-lower torso tapered spine capsule (chest -> waist).
    let waist_r = (0.068 * h * profile.waist_scale / tt.sqrt()).max(min_r * 1.35);
    let chest_cap_r = (0.080 * h * sw.sqrt()).max(min_r * 1.45);
    nodes.push(SdfNode {
        kind: SdfPrimitiveKind::Capsule {
            start: [0.0, -0.006 * h, z_chest],
            end: [0.0, 0.002 * h, z_waist],
            radius_start: chest_cap_r,
            radius_end: waist_r,
        },
        op: SdfBoolOp::SmoothUnion,
        blend_radius: blend_soft,
        mirror_x: false,
        label: Some("waist".into()),
    });

    // Pelvis / hips block.
    let pelvis_rx = (0.090 * h * hw).max(min_r * 1.6);
    let pelvis_ry = (0.066 * h * profile.chest_depth_scale).max(min_r * 1.3);
    let pelvis_rz = (0.064 * h).max(min_r * 1.2);
    nodes.push(SdfNode {
        kind: SdfPrimitiveKind::Ellipsoid {
            center: [0.0, -0.004 * h, z_pelvis],
            radii: [pelvis_rx, pelvis_ry, pelvis_rz],
            rotation_deg: [0.0, 0.0, 0.0],
        },
        op: SdfBoolOp::SmoothUnion,
        blend_radius: blend_soft,
        mirror_x: false,
        label: Some("pelvis".into()),
    });

    // Glutes fullness (mirrored, rear -Y).
    let hip_x = (0.058 * h * hw).max(min_r * 1.35);
    nodes.push(SdfNode {
        kind: SdfPrimitiveKind::Ellipsoid {
            center: [hip_x * 0.72, -0.032 * h, z_pelvis - 0.012 * h],
            radii: [
                (0.056 * h * hw.sqrt()).max(min_r),
                (0.052 * h).max(min_r),
                (0.058 * h).max(min_r),
            ],
            rotation_deg: [0.0, 0.0, 0.0],
        },
        op: SdfBoolOp::SmoothUnion,
        blend_radius: blend_med,
        mirror_x: true,
        label: Some("pelvis".into()),
    });

    // 2. Neck & Head (facing +Y).
    let neck_r_bot = (0.036 * h * lt.sqrt()).max(min_r);
    let neck_r_top = (0.031 * h * lt.sqrt()).max(min_r);
    nodes.push(SdfNode {
        kind: SdfPrimitiveKind::Capsule {
            start: [0.0, -0.006 * h, z_neck_bot - 0.015 * h],
            end: [0.0, 0.0, z_neck_top + 0.012 * h],
            radius_start: neck_r_bot,
            radius_end: neck_r_top,
        },
        op: SdfBoolOp::SmoothUnion,
        blend_radius: blend_med,
        mirror_x: false,
        label: Some("neck".into()),
    });

    // Cranium ellipsoid.
    let head_rx = (0.38 * head_h).max(min_r * 1.4);
    let head_ry = (0.44 * head_h).max(min_r * 1.5);
    let head_rz = (0.46 * head_h).max(min_r * 1.5);
    nodes.push(SdfNode {
        kind: SdfPrimitiveKind::Ellipsoid {
            center: [0.0, -0.04 * head_h, z_head + 0.04 * head_h],
            radii: [head_rx, head_ry, head_rz],
            rotation_deg: [0.0, 0.0, 0.0],
        },
        op: SdfBoolOp::SmoothUnion,
        blend_radius: blend_tight,
        mirror_x: false,
        label: Some("head".into()),
    });

    // Jaw / chin tapered capsule (gives distinct forward-facing +Y silhouette).
    nodes.push(SdfNode {
        kind: SdfPrimitiveKind::Capsule {
            start: [0.0, 0.06 * head_h, z_head - 0.08 * head_h],
            end: [0.0, 0.19 * head_h, z_head - 0.36 * head_h],
            radius_start: (0.28 * head_h).max(min_r),
            radius_end: (0.16 * head_h).max(min_r * 0.85),
        },
        op: SdfBoolOp::SmoothUnion,
        blend_radius: 0.015 * h,
        mirror_x: false,
        label: Some("head".into()),
    });

    // Subtle brow / nose ridge facing +Y.
    nodes.push(SdfNode {
        kind: SdfPrimitiveKind::Capsule {
            start: [0.0, 0.30 * head_h, z_head + 0.12 * head_h],
            end: [0.0, 0.42 * head_h, z_head - 0.10 * head_h],
            radius_start: (0.12 * head_h).max(min_r * 0.7),
            radius_end: (0.09 * head_h).max(min_r * 0.65),
        },
        op: SdfBoolOp::SmoothUnion,
        blend_radius: 0.012 * h,
        mirror_x: false,
        label: Some("head".into()),
    });

    // Subtle ears (mirrored, integrated smoothly into cranium).
    nodes.push(SdfNode {
        kind: SdfPrimitiveKind::Ellipsoid {
            center: [head_rx * 0.76, -0.05 * head_h, z_head - 0.04 * head_h],
            radii: [
                (0.14 * head_h).max(min_r * 0.85),
                (0.16 * head_h).max(min_r * 0.85),
                (0.20 * head_h).max(min_r * 0.90),
            ],
            rotation_deg: [0.0, 0.0, 0.0],
        },
        op: SdfBoolOp::SmoothUnion,
        blend_radius: 0.018 * h,
        mirror_x: true,
        label: Some("head".into()),
    });

    // 3. Shoulders, Arms & Hands (mirrored across X = 0).
    let shoulder_x = (0.112 * h * sw).max(chest_rx * 0.95);
    let shoulder_pos = [shoulder_x, -0.008 * h, z_shoulder];
    let deltoid_r = (0.044 * h * lt.sqrt()).max(min_r * 1.1);

    nodes.push(SdfNode {
        kind: SdfPrimitiveKind::Sphere {
            center: shoulder_pos,
            radius: deltoid_r,
        },
        op: SdfBoolOp::SmoothUnion,
        blend_radius: blend_med,
        mirror_x: true,
        label: Some("arm".into()),
    });

    let upper_len = 0.158 * h * profile.arm_len_scale;
    let fore_len = 0.148 * h * profile.arm_len_scale;
    let hand_len = 0.070 * h * profile.hand_scale;

    let (elbow_pos, wrist_pos, hand_tip) = match options.pose {
        CharacterPose::APose => {
            let a1 = 38.0_f64.to_radians();
            let a2 = 42.0_f64.to_radians();
            let elbow = [
                shoulder_pos[0] + upper_len * a1.cos(),
                shoulder_pos[1] - 0.010 * h,
                shoulder_pos[2] - upper_len * a1.sin(),
            ];
            let wrist = [
                elbow[0] + fore_len * a2.cos(),
                elbow[1] + 0.024 * h,
                elbow[2] - fore_len * a2.sin(),
            ];
            let tip = [
                wrist[0] + hand_len * a2.cos(),
                wrist[1] + 0.014 * h,
                wrist[2] - hand_len * a2.sin(),
            ];
            (elbow, wrist, tip)
        }
        CharacterPose::TPose => {
            let elbow = [
                shoulder_pos[0] + upper_len,
                shoulder_pos[1] - 0.006 * h,
                shoulder_pos[2],
            ];
            let wrist = [elbow[0] + fore_len, elbow[1] + 0.012 * h, elbow[2]];
            let tip = [wrist[0] + hand_len, wrist[1] + 0.006 * h, wrist[2]];
            (elbow, wrist, tip)
        }
    };

    let upper_r = (0.037 * h * lt).max(min_r * 1.02);
    let elbow_r = (0.032 * h * lt).max(min_r);
    let wrist_r = (0.026 * h * lt).max(min_r);
    let hand_r = (0.030 * h * profile.hand_scale * lt.sqrt()).max(min_r);

    nodes.push(SdfNode {
        kind: SdfPrimitiveKind::Capsule {
            start: shoulder_pos,
            end: elbow_pos,
            radius_start: upper_r,
            radius_end: elbow_r,
        },
        op: SdfBoolOp::SmoothUnion,
        blend_radius: blend_tight,
        mirror_x: true,
        label: Some("arm".into()),
    });

    nodes.push(SdfNode {
        kind: SdfPrimitiveKind::Capsule {
            start: elbow_pos,
            end: wrist_pos,
            radius_start: elbow_r,
            radius_end: wrist_r,
        },
        op: SdfBoolOp::SmoothUnion,
        blend_radius: blend_tight,
        mirror_x: true,
        label: Some("arm".into()),
    });

    nodes.push(SdfNode {
        kind: SdfPrimitiveKind::Capsule {
            start: wrist_pos,
            end: hand_tip,
            radius_start: hand_r,
            radius_end: (hand_r * 0.85).max(min_r),
        },
        op: SdfBoolOp::SmoothUnion,
        blend_radius: 0.012 * h,
        mirror_x: true,
        label: Some("hand".into()),
    });

    // 4. Legs & Forward-Facing Feet (mirrored across X = 0).
    let thigh_r = (0.052 * h * lt.sqrt()).max(min_r * 1.15);
    let knee_r = (0.039 * h * lt.sqrt()).max(min_r * 1.02);
    let ankle_r = (0.030 * h * lt.sqrt()).max(min_r);

    // Ensure clear thigh & knee gap so L/R legs never fuse below the pelvis.
    let leg_hip_x = hip_x.max(thigh_r + 0.018 * h);
    let leg_knee_x = leg_hip_x + 0.008 * h;
    let leg_ankle_x = leg_hip_x + 0.014 * h;

    let hip_pt = [leg_hip_x, -0.004 * h, z_hip];
    let knee_pt = [leg_knee_x, 0.008 * h, z_knee];
    let ankle_pt = [leg_ankle_x, -0.006 * h, z_ankle];

    nodes.push(SdfNode {
        kind: SdfPrimitiveKind::Capsule {
            start: hip_pt,
            end: knee_pt,
            radius_start: thigh_r,
            radius_end: knee_r,
        },
        op: SdfBoolOp::SmoothUnion,
        blend_radius: blend_med,
        mirror_x: true,
        label: Some("leg".into()),
    });

    nodes.push(SdfNode {
        kind: SdfPrimitiveKind::Capsule {
            start: knee_pt,
            end: ankle_pt,
            radius_start: knee_r,
            radius_end: ankle_r,
        },
        op: SdfBoolOp::SmoothUnion,
        blend_radius: blend_tight,
        mirror_x: true,
        label: Some("leg".into()),
    });

    // Forward-facing foot (+Y) resting cleanly at Z = 0.
    let heel_pt = [leg_ankle_x, -0.026 * h, foot_r];
    let toe_pt = [leg_ankle_x, 0.072 * h * profile.foot_scale, foot_r * 0.94];
    nodes.push(SdfNode {
        kind: SdfPrimitiveKind::Capsule {
            start: heel_pt,
            end: toe_pt,
            radius_start: foot_r,
            radius_end: (foot_r * 0.92).max(min_r),
        },
        op: SdfBoolOp::SmoothUnion,
        blend_radius: 0.014 * h,
        mirror_x: true,
        label: Some("foot".into()),
    });

    let hand_grip_r = scale3(add3(wrist_pos, hand_tip), 0.5);
    let landmarks = BipedLandmarks {
        head_center: [0.0, 0.0, z_head],
        z_chest,
        chest_front_y: chest_ry + 0.012 * h,
        chest_back_y: -(chest_ry + 0.010 * h),
        z_waist,
        hand_grip_r,
    };

    (nodes, landmarks)
}

/// Builds the smooth-blend SDF primitive tree and anatomical socket landmarks for the
/// `Quadruped` creature archetype.
pub fn build_quadruped_nodes(
    options: &CharacterBaseOptions,
    resolution: usize,
) -> (Vec<SdfNode>, QuadrupedLandmarks) {
    let h = options.height;
    let sw = options.shoulder_width;
    let hw = options.hip_width;
    let tt = options.torso_taper;
    let lt = options.limb_thickness;

    let approx_cell = (h * 1.72) / resolution as f64;
    let min_r = (0.78 * approx_cell).max(0.032 * h);

    let splay = match options.pose {
        CharacterPose::APose => 1.0,
        CharacterPose::TPose => 1.14,
    };

    let blend_tight = 0.025 * h;
    let blend_med = 0.045 * h;
    let blend_soft = 0.060 * h;

    let mut nodes = Vec::with_capacity(20);

    // 1. Torso: chest/ribcage, barrel waist, and rump/pelvis.
    let chest_rx = (0.165 * h * sw).max(min_r * 1.6);
    let chest_ry = (0.235 * h).max(min_r * 2.0);
    let chest_rz = (0.175 * h).max(min_r * 1.6);
    nodes.push(SdfNode {
        kind: SdfPrimitiveKind::Ellipsoid {
            center: [0.0, 0.16 * h, 0.56 * h],
            radii: [chest_rx, chest_ry, chest_rz],
            rotation_deg: [0.0, 0.0, 0.0],
        },
        op: SdfBoolOp::SmoothUnion,
        blend_radius: blend_soft,
        mirror_x: false,
        label: Some("torso".into()),
    });

    nodes.push(SdfNode {
        kind: SdfPrimitiveKind::Capsule {
            start: [0.0, 0.14 * h, 0.56 * h],
            end: [0.0, -0.28 * h, 0.55 * h],
            radius_start: (0.158 * h * sw.sqrt()).max(min_r * 1.5),
            radius_end: (0.132 * h / tt.sqrt()).max(min_r * 1.4),
        },
        op: SdfBoolOp::SmoothUnion,
        blend_radius: blend_soft,
        mirror_x: false,
        label: Some("torso".into()),
    });

    let rump_rx = (0.155 * h * hw).max(min_r * 1.5);
    nodes.push(SdfNode {
        kind: SdfPrimitiveKind::Ellipsoid {
            center: [0.0, -0.34 * h, 0.55 * h],
            radii: [rump_rx, 0.185 * h, 0.165 * h],
            rotation_deg: [0.0, 0.0, 0.0],
        },
        op: SdfBoolOp::SmoothUnion,
        blend_radius: blend_soft,
        mirror_x: false,
        label: Some("torso".into()),
    });

    // 2. Angled Neck, Cranium, Snout, Ears (facing +Y).
    let neck_start = [0.0, 0.28 * h, 0.62 * h];
    let neck_end = [0.0, 0.45 * h, 0.82 * h];
    nodes.push(SdfNode {
        kind: SdfPrimitiveKind::Capsule {
            start: neck_start,
            end: neck_end,
            radius_start: (0.115 * h * lt.sqrt()).max(min_r * 1.3),
            radius_end: (0.088 * h * lt.sqrt()).max(min_r * 1.15),
        },
        op: SdfBoolOp::SmoothUnion,
        blend_radius: blend_med,
        mirror_x: false,
        label: Some("neck".into()),
    });

    let head_scale = (options.head_ratio / 0.16).clamp(0.75, 1.35);
    let head_center = [0.0, 0.52 * h, 0.86 * h];
    let head_rz = (0.115 * h * head_scale).max(min_r * 1.3);
    nodes.push(SdfNode {
        kind: SdfPrimitiveKind::Ellipsoid {
            center: head_center,
            radii: [
                (0.105 * h * head_scale).max(min_r * 1.25),
                (0.135 * h * head_scale).max(min_r * 1.35),
                head_rz,
            ],
            rotation_deg: [0.0, 0.0, 0.0],
        },
        op: SdfBoolOp::SmoothUnion,
        blend_radius: blend_tight,
        mirror_x: false,
        label: Some("head".into()),
    });

    // Forward snout (+Y).
    nodes.push(SdfNode {
        kind: SdfPrimitiveKind::Capsule {
            start: [0.0, 0.58 * h, 0.83 * h],
            end: [0.0, 0.76 * h, 0.79 * h],
            radius_start: (0.076 * h * head_scale).max(min_r),
            radius_end: (0.052 * h * head_scale).max(min_r),
        },
        op: SdfBoolOp::SmoothUnion,
        blend_radius: blend_tight,
        mirror_x: false,
        label: Some("head".into()),
    });

    // Ears (mirrored, embedded cleanly into cranium).
    nodes.push(SdfNode {
        kind: SdfPrimitiveKind::Capsule {
            start: [0.058 * h * head_scale, 0.48 * h, 0.90 * h],
            end: [0.095 * h * head_scale, 0.45 * h, 0.99 * h],
            radius_start: (0.042 * h).max(min_r * 0.90),
            radius_end: (0.032 * h).max(min_r * 0.85),
        },
        op: SdfBoolOp::SmoothUnion,
        blend_radius: 0.024 * h,
        mirror_x: true,
        label: Some("head".into()),
    });

    // 3. Front Legs + Paws (mirrored).
    let leg_r_hi = (0.068 * h * lt).max(min_r * 1.1);
    let leg_r_mid = (0.052 * h * lt).max(min_r);
    let paw_r = (0.050 * h * lt.sqrt()).max(min_r);
    let fx = (0.125 * h * sw * splay).max(leg_r_hi + 0.025 * h);

    let f_top = [fx, 0.20 * h, 0.48 * h];
    let f_mid = [fx * 1.04, 0.17 * h, 0.26 * h];
    let f_bot = [fx * 1.06, 0.20 * h, paw_r + 0.01 * h];
    let f_toe = [fx * 1.06, 0.28 * h, paw_r * 0.94];

    nodes.push(SdfNode {
        kind: SdfPrimitiveKind::Capsule {
            start: f_top,
            end: f_mid,
            radius_start: leg_r_hi,
            radius_end: leg_r_mid,
        },
        op: SdfBoolOp::SmoothUnion,
        blend_radius: blend_med,
        mirror_x: true,
        label: Some("leg_f".into()),
    });
    nodes.push(SdfNode {
        kind: SdfPrimitiveKind::Capsule {
            start: f_mid,
            end: f_bot,
            radius_start: leg_r_mid,
            radius_end: paw_r,
        },
        op: SdfBoolOp::SmoothUnion,
        blend_radius: blend_tight,
        mirror_x: true,
        label: Some("leg_f".into()),
    });
    nodes.push(SdfNode {
        kind: SdfPrimitiveKind::Capsule {
            start: f_bot,
            end: f_toe,
            radius_start: paw_r,
            radius_end: (paw_r * 0.92).max(min_r),
        },
        op: SdfBoolOp::SmoothUnion,
        blend_radius: 0.018 * h,
        mirror_x: true,
        label: Some("leg_f".into()),
    });

    // 4. Rear Legs + Paws (mirrored).
    let bx = (0.130 * h * hw * splay).max(leg_r_hi + 0.025 * h);
    let b_top = [bx, -0.32 * h, 0.50 * h];
    let b_knee = [bx * 1.03, -0.27 * h, 0.30 * h];
    let b_hock = [bx * 1.05, -0.36 * h, 0.16 * h];
    let b_bot = [bx * 1.06, -0.33 * h, paw_r + 0.01 * h];
    let b_toe = [bx * 1.06, -0.25 * h, paw_r * 0.94];

    nodes.push(SdfNode {
        kind: SdfPrimitiveKind::Capsule {
            start: b_top,
            end: b_knee,
            radius_start: (leg_r_hi * 1.10).max(min_r * 1.15),
            radius_end: leg_r_mid,
        },
        op: SdfBoolOp::SmoothUnion,
        blend_radius: blend_med,
        mirror_x: true,
        label: Some("leg_b".into()),
    });
    nodes.push(SdfNode {
        kind: SdfPrimitiveKind::Capsule {
            start: b_knee,
            end: b_hock,
            radius_start: leg_r_mid,
            radius_end: paw_r,
        },
        op: SdfBoolOp::SmoothUnion,
        blend_radius: blend_tight,
        mirror_x: true,
        label: Some("leg_b".into()),
    });
    nodes.push(SdfNode {
        kind: SdfPrimitiveKind::Capsule {
            start: b_hock,
            end: b_bot,
            radius_start: paw_r,
            radius_end: paw_r,
        },
        op: SdfBoolOp::SmoothUnion,
        blend_radius: blend_tight,
        mirror_x: true,
        label: Some("leg_b".into()),
    });
    nodes.push(SdfNode {
        kind: SdfPrimitiveKind::Capsule {
            start: b_bot,
            end: b_toe,
            radius_start: paw_r,
            radius_end: (paw_r * 0.92).max(min_r),
        },
        op: SdfBoolOp::SmoothUnion,
        blend_radius: 0.018 * h,
        mirror_x: true,
        label: Some("leg_b".into()),
    });

    // 5. Curved Tapered Tail.
    let tail_root = [0.0, -0.47 * h, 0.58 * h];
    let tail_mid = [0.0, -0.65 * h, 0.53 * h];
    let tail_tip = [0.0, -0.80 * h, 0.62 * h];
    nodes.push(SdfNode {
        kind: SdfPrimitiveKind::Capsule {
            start: tail_root,
            end: tail_mid,
            radius_start: (0.056 * h).max(min_r),
            radius_end: (0.044 * h).max(min_r),
        },
        op: SdfBoolOp::SmoothUnion,
        blend_radius: blend_med,
        mirror_x: false,
        label: Some("tail".into()),
    });
    nodes.push(SdfNode {
        kind: SdfPrimitiveKind::Capsule {
            start: tail_mid,
            end: tail_tip,
            radius_start: (0.044 * h).max(min_r),
            radius_end: (0.036 * h).max(min_r),
        },
        op: SdfBoolOp::SmoothUnion,
        blend_radius: blend_tight,
        mirror_x: false,
        label: Some("tail".into()),
    });

    let landmarks = QuadrupedLandmarks {
        head_center,
        head_top_z: head_center[2] + head_rz,
        neck_mid: scale3(add3(neck_start, neck_end), 0.5),
        back_mount: [0.0, -0.04 * h, 0.56 * h + chest_rz],
        chest_front: [0.0, 0.16 * h + chest_ry, 0.56 * h],
        tail_tip,
    };

    (nodes, landmarks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_five_character_archetypes_produce_non_empty_sdf_trees() {
        for archetype in [
            CharacterArchetype::Heroic,
            CharacterArchetype::Stylized,
            CharacterArchetype::Athletic,
            CharacterArchetype::Stout,
        ] {
            let opts = CharacterBaseOptions::for_archetype(archetype);
            let (nodes, landmarks) = build_biped_nodes(&opts, 26);
            assert!(nodes.len() >= 15, "{archetype:?} should build full biped");
            assert!(landmarks.head_center[2] > landmarks.z_chest);
            assert!(landmarks.z_chest > landmarks.z_waist);
            assert!(!archetype.as_str().is_empty());
        }

        let quad = quadruped_options();
        let (nodes, landmarks) = build_quadruped_nodes(&quad, 26);
        assert!(nodes.len() >= 14);
        assert!(landmarks.head_top_z > landmarks.head_center[2]);
        assert_eq!(CharacterArchetype::Quadruped.as_str(), "quadruped");
    }
}
