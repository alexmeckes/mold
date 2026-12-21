//! Zero-allocation runtime skeletal animation, 2D locomotion blendspaces, masked
//! upper-body overlays, smooth crossfade blending, socket tracking, ragdoll
//! world-capsule synchronization, analytic two-bone IK, secondary spring-bone
//! chains, and head/eye look-at solver consuming [`PackSkin`] straight from `MOLDPAK1`.
use super::{
    Clip, Definition, MAX_BONES, Pose, PoseKey, TwoBoneIkResult, inverse_bind_matrices,
    solve_two_bone_ik, valid_name, validate_frame, validate_pose,
};
use crate::assembly::Frame;
use crate::moldpack::{PackBone, PackSkin};
use crate::{ModelError, cross, dot, invalid};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

/// World-space ragdoll / hitbox capsule synchronized to the current animated pose.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorldCapsule {
    pub bone_index: u32,
    pub bone_name: String,
    pub start: [f32; 3],
    pub end: [f32; 3],
    pub radius: f32,
    pub mass_kg: f32,
}

/// Active single-clip playback cursor and timing parameters.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlaybackState {
    pub clip_name: String,
    pub time_sec: f32,
    pub speed: f32,
    pub looping: bool,
}

/// Smooth C¹ cosine crossfade state between two animation clips.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CrossfadeState {
    pub from: PlaybackState,
    pub to: PlaybackState,
    pub elapsed_sec: f32,
    pub duration_sec: f32,
}

/// A single animation clip sample placed at 2D coordinates inside a locomotion blendspace.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct BlendSpace2DSample {
    pub clip_name: String,
    pub coords: [f32; 2],
}

/// Configuration for the zero-allocation runtime head & eye look-at solver.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct LookAtConfig {
    /// Overall look-at blend weight in `0.0..=1.0` (default `1.0`).
    pub weight: f32,
    /// Fraction of yaw/pitch distributed to `neck` in `0.0..=1.0` (default `0.30`).
    pub neck_share: f32,
    /// Fraction of yaw/pitch distributed to `head` in `0.0..=1.0` (default `0.70`).
    pub head_share: f32,
    /// Fraction of residual gaze angle distributed to `eye_l`/`eye_r` in `0.0..=1.0` (default `1.0`).
    pub eye_share: f32,
    /// Maximum horizontal yaw deflection in radians (`> 0.0`, default `1.15`).
    pub max_yaw_rad: f32,
    /// Maximum vertical pitch deflection in radians (`> 0.0`, default `0.65`).
    pub max_pitch_rad: f32,
    /// Maximum per-eye gaze deflection in radians (`> 0.0`, default `0.45`).
    pub max_eye_angle_rad: f32,
    /// Character local forward axis (default `[0.0, 1.0, 0.0]` — Mold `+Y` character front).
    pub forward_axis: [f32; 3],
}

impl Default for LookAtConfig {
    fn default() -> Self {
        Self {
            weight: 1.0,
            neck_share: 0.30,
            head_share: 0.70,
            eye_share: 1.0,
            max_yaw_rad: 1.15,
            max_pitch_rad: 0.65,
            max_eye_angle_rad: 0.45,
            forward_axis: [0.0, 1.0, 0.0],
        }
    }
}

/// Result summary returned by [`CharacterAnimator::apply_look_at`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct LookAtResult {
    pub applied_yaw_rad: f32,
    pub applied_pitch_rad: f32,
    pub clamped: bool,
    pub bones_affected: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct BlendSpace2DResolvedSample {
    clip_index: usize,
    coords: [f64; 2],
    first_time: f64,
    duration: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct BlendSpace2DRuntime {
    name: String,
    samples: Vec<BlendSpace2DResolvedSample>,
    weights: Vec<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct BlendSpace2DPlayback {
    space_index: usize,
    coords: [f32; 2],
    phase: f64,
    looping: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct OverlayState {
    clip_index: usize,
    time_sec: f32,
    speed: f32,
    weight: f32,
    looping: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum ActivePlayback {
    Rest,
    Playing {
        state: PlaybackState,
        clip_index: usize,
    },
    Crossfading {
        state: CrossfadeState,
        from_clip_index: Option<usize>,
        to_clip_index: Option<usize>,
    },
    BlendSpace2D(BlendSpace2DPlayback),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct PrebakedKeyFrame {
    time: f64,
    translations: Vec<[f64; 3]>,
    rotations: Vec<[f64; 4]>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct PrebakedClip {
    first_time: f64,
    last_time: f64,
    duration: f64,
    keys: Vec<PrebakedKeyFrame>,
}

/// Configuration for a zero-allocation secondary-motion spring bone chain.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct SpringChainConfig {
    /// Unique identifier for this spring chain (used by [`CharacterAnimator::set_spring_wind`]).
    pub name: String,
    /// Ordered root-to-tip bone names in the chain (e.g. `["tail_0", "tail_1", "tail_2"]`).
    pub bone_names: Vec<String>,
    /// Restoring spring stiffness pulling toward the animated pose (`> 0.0`, default `18.0`).
    pub stiffness: f32,
    /// Per-step velocity damping factor in `0.0..=1.0` (default `0.18`).
    pub damping: f32,
    /// World-space gravity acceleration in m/s² (default `[0.0, 0.0, -9.81]`).
    pub gravity: [f32; 3],
    /// World-space wind acceleration in m/s² (default `[0.0, 0.0, 0.0]`).
    pub wind: [f32; 3],
    /// Maximum swing cone half-angle around the animated target direction in radians (`0.0..=PI`).
    pub max_angle_rad: f32,
}

impl Default for SpringChainConfig {
    fn default() -> Self {
        Self {
            name: "spring_chain".to_owned(),
            bone_names: Vec::new(),
            stiffness: 18.0,
            damping: 0.18,
            gravity: [0.0, 0.0, -9.81],
            wind: [0.0, 0.0, 0.0],
            max_angle_rad: 0.65,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct SpringBoneState {
    bone_index: usize,
    rest_tip_local: [f64; 3],
    bone_length: f64,
    current_tip: [f64; 3],
    prev_tip: [f64; 3],
    prev_dt: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct SpringChainRuntime {
    config: SpringChainConfig,
    bones: Vec<SpringBoneState>,
}

/// Zero-allocation runtime character animation controller for Kiln & Primitive.
///
/// Pre-allocates all bone, blend, skinning-matrix, morph-weight, ragdoll-capsule,
/// and spring-bone buffers once in [`CharacterAnimator::from_pack_skin`] /
/// [`CharacterAnimator::add_spring_chain`]; per-frame calls to
/// [`CharacterAnimator::tick`], [`CharacterAnimator::evaluate`],
/// [`CharacterAnimator::apply_two_bone_ik`], [`CharacterAnimator::bone_world_matrix`],
/// and [`CharacterAnimator::socket_world_matrix`] perform zero heap allocations.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CharacterAnimator {
    skin: PackSkin,
    rest_local_frames: Vec<Frame>,
    #[serde(default)]
    rest_local_translations: Vec<[f64; 3]>,
    #[serde(default)]
    rest_local_quats: Vec<[f64; 4]>,
    local_frames: Vec<Frame>,
    world_frames: Vec<Frame>,
    #[serde(default)]
    blend_trans_a: Vec<[f64; 3]>,
    #[serde(default)]
    blend_quats_a: Vec<[f64; 4]>,
    #[serde(default)]
    blend_trans_b: Vec<[f64; 3]>,
    #[serde(default)]
    blend_quats_b: Vec<[f64; 4]>,
    #[serde(default)]
    spring_base_local_frames: Vec<Frame>,
    skin_matrices: Vec<[f32; 16]>,
    morph_weights: Vec<f32>,
    morph_weights_a: Vec<f32>,
    morph_weights_b: Vec<f32>,
    morph_overrides: Vec<Option<f32>>,
    /// Per-clip, per-keyframe pre-resolved `(morph_index, weight)` pairs for zero-alloc evaluation.
    clip_key_morphs: Vec<Vec<Vec<(usize, f32)>>>,
    /// Per-clip, per-keyframe pre-baked translations and unit quaternions for zero-alloc evaluation.
    #[serde(default)]
    prebaked_clips: Vec<PrebakedClip>,
    /// Pre-converted local socket frames aligned 1:1 with `skin.sockets`.
    socket_local_frames: Vec<Frame>,
    ragdoll_world: Vec<WorldCapsule>,
    /// Per-bone indices into `skin.ragdoll_capsules` / `ragdoll_world` for subtree-only refresh.
    #[serde(default)]
    bone_ragdoll_capsules: Vec<Vec<usize>>,
    /// Per-bone topological subtree indices `[bone, ...descendants]` in ascending order.
    #[serde(default)]
    bone_subtree: Vec<Vec<usize>>,
    /// Per-bone strict descendant indices in ascending order.
    #[serde(default)]
    bone_descendants: Vec<Vec<usize>>,
    /// Whether each bone's inverse bind matrix has affine bottom row `[0, 0, 0, 1]`.
    #[serde(default)]
    ibm_is_affine: Vec<bool>,
    /// Pre-resolved indices for `["neck", "head", "eye_l", "eye_r"]` in `apply_look_at`.
    #[serde(default)]
    look_at_bones: [Option<usize>; 4],
    #[serde(default)]
    spring_chains: Vec<SpringChainRuntime>,
    #[serde(default)]
    blend_spaces: Vec<BlendSpace2DRuntime>,
    #[serde(default)]
    blend_space_index_by_name: BTreeMap<String, usize>,
    #[serde(default)]
    overlay_mask: Vec<bool>,
    #[serde(default)]
    overlay_bone_indices: Vec<usize>,
    #[serde(default)]
    overlay: Option<OverlayState>,
    bone_index_by_name: BTreeMap<String, usize>,
    clip_index_by_name: BTreeMap<String, usize>,
    socket_index_by_name: BTreeMap<String, usize>,
    morph_index_by_name: BTreeMap<String, usize>,
    playback: ActivePlayback,
}

const IDENTITY_MAT4: [f32; 16] = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

#[inline]
fn quat_normalize_f64(q: [f64; 4]) -> [f64; 4] {
    let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if len > 1e-15 && len.is_finite() {
        [q[0] / len, q[1] / len, q[2] / len, q[3] / len]
    } else {
        [0.0, 0.0, 0.0, 1.0]
    }
}

#[inline]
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
    quat_normalize_f64(q)
}

#[inline]
fn mat3_from_unit_quat_f64(q: [f64; 4]) -> [[f64; 3]; 3] {
    let [x, y, z, w] = q;
    let xx = x * x;
    let yy = y * y;
    let zz = z * z;
    let xy = x * y;
    let xz = x * z;
    let yz = y * z;
    let wx = w * x;
    let wy = w * y;
    let wz = w * z;
    [
        [1.0 - 2.0 * (yy + zz), 2.0 * (xy - wz), 2.0 * (xz + wy)],
        [2.0 * (xy + wz), 1.0 - 2.0 * (xx + zz), 2.0 * (yz - wx)],
        [2.0 * (xz - wy), 2.0 * (yz + wx), 1.0 - 2.0 * (xx + yy)],
    ]
}

#[inline]
fn mat3_from_quat_f64(q: [f64; 4]) -> [[f64; 3]; 3] {
    mat3_from_unit_quat_f64(quat_normalize_f64(q))
}

#[inline]
fn quat_slerp_unit_f64(a: [f64; 4], mut b: [f64; 4], t: f64) -> [f64; 4] {
    let mut d = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
    if d < 0.0 {
        b = [-b[0], -b[1], -b[2], -b[3]];
        d = -d;
    }
    if d >= 1.0 - 1e-12 {
        return a;
    }
    if d > 0.999_999_5 {
        return quat_normalize_f64([
            a[0] + t * (b[0] - a[0]),
            a[1] + t * (b[1] - a[1]),
            a[2] + t * (b[2] - a[2]),
            a[3] + t * (b[3] - a[3]),
        ]);
    }
    let theta_0 = d.acos();
    let sin_theta_0 = (1.0 - d * d).sqrt();
    let inv_sin_0 = 1.0 / sin_theta_0;
    let (sin_t, cos_t) = (theta_0 * t).sin_cos();
    let s0 = cos_t - d * sin_t * inv_sin_0;
    let s1 = sin_t * inv_sin_0;
    [
        s0 * a[0] + s1 * b[0],
        s0 * a[1] + s1 * b[1],
        s0 * a[2] + s1 * b[2],
        s0 * a[3] + s1 * b[3],
    ]
}

#[inline]
fn quat_slerp_f64(q0: [f64; 4], q1: [f64; 4], t: f64) -> [f64; 4] {
    quat_slerp_unit_f64(quat_normalize_f64(q0), quat_normalize_f64(q1), t)
}

#[inline]
fn mul_mat3_f64(a: [[f64; 3]; 3], b: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    std::array::from_fn(|i| {
        std::array::from_fn(|j| a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j])
    })
}

#[inline]
fn transpose_mat3_f64(r: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    std::array::from_fn(|i| std::array::from_fn(|j| r[j][i]))
}

#[inline]
fn mat3_vec_f64(r: [[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    [
        r[0][0] * v[0] + r[0][1] * v[1] + r[0][2] * v[2],
        r[1][0] * v[0] + r[1][1] * v[1] + r[1][2] * v[2],
        r[2][0] * v[0] + r[2][1] * v[1] + r[2][2] * v[2],
    ]
}

#[inline]
fn vec3_norm_f64(v: [f64; 3]) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

#[inline]
fn vec3_normalize_f64(v: [f64; 3]) -> Option<[f64; 3]> {
    let len = vec3_norm_f64(v);
    if len > 1e-12 && len.is_finite() {
        Some([v[0] / len, v[1] / len, v[2] / len])
    } else {
        None
    }
}

#[inline]
fn orthogonal_unit_f64(v: [f64; 3]) -> [f64; 3] {
    let axis = if v[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    vec3_normalize_f64(cross(v, axis)).unwrap_or([0.0, 0.0, 1.0])
}

#[inline]
fn quat_from_unit_vectors_f64(from: [f64; 3], to: [f64; 3]) -> [f64; 4] {
    let d = dot(from, to).clamp(-1.0, 1.0);
    if d > 0.999_999_9 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    if d < -0.999_999_9 {
        let axis = orthogonal_unit_f64(from);
        return [axis[0], axis[1], axis[2], 0.0];
    }
    let c = cross(from, to);
    quat_normalize_f64([c[0], c[1], c[2], 1.0 + d])
}

#[inline]
fn quat_conj_f64(q: [f64; 4]) -> [f64; 4] {
    [-q[0], -q[1], -q[2], q[3]]
}

#[inline]
fn quat_mul_f64(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    quat_normalize_f64([
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ])
}

#[inline]
fn quat_from_axis_angle_f64(axis: [f64; 3], angle_rad: f64) -> [f64; 4] {
    let half = 0.5 * angle_rad;
    let (s, c) = half.sin_cos();
    quat_normalize_f64([axis[0] * s, axis[1] * s, axis[2] * s, c])
}

fn compute_blend_space_weights(
    samples: &[BlendSpace2DResolvedSample],
    coords: [f32; 2],
    weights_out: &mut [f64],
) {
    debug_assert_eq!(samples.len(), weights_out.len());
    const EXACT_DIST_EPS: f64 = 1e-6;
    const IDW_EPS: f64 = 1e-12;

    let cx = f64::from(coords[0]);
    let cy = f64::from(coords[1]);

    let mut exact_hit: Option<(usize, f64)> = None;
    for (i, sample) in samples.iter().enumerate() {
        let dx = cx - sample.coords[0];
        let dy = cy - sample.coords[1];
        let dist = (dx * dx + dy * dy).sqrt();
        if dist < EXACT_DIST_EPS && exact_hit.is_none_or(|(_, best_d)| dist < best_d) {
            exact_hit = Some((i, dist));
        }
    }

    if let Some((hit_idx, _)) = exact_hit {
        weights_out.fill(0.0);
        weights_out[hit_idx] = 1.0;
        return;
    }

    let mut sum = 0.0_f64;
    for (i, sample) in samples.iter().enumerate() {
        let dx = cx - sample.coords[0];
        let dy = cy - sample.coords[1];
        let dist_sq = dx * dx + dy * dy;
        let w = 1.0 / (dist_sq + IDW_EPS);
        weights_out[i] = w;
        sum += w;
    }

    if sum > 0.0 && sum.is_finite() {
        let inv_sum = 1.0 / sum;
        for w in weights_out.iter_mut() {
            *w *= inv_sum;
        }
    } else if !weights_out.is_empty() {
        weights_out.fill(0.0);
        weights_out[0] = 1.0;
    }
}

fn validate_look_at_config(config: &LookAtConfig) -> Result<[f64; 3], ModelError> {
    if !config.weight.is_finite() || !(0.0..=1.0).contains(&config.weight) {
        return Err(invalid(format!(
            "LookAtConfig weight must be finite in 0.0..=1.0 (got {})",
            config.weight
        )));
    }
    if !config.neck_share.is_finite() || !(0.0..=1.0).contains(&config.neck_share) {
        return Err(invalid(format!(
            "LookAtConfig neck_share must be finite in 0.0..=1.0 (got {})",
            config.neck_share
        )));
    }
    if !config.head_share.is_finite() || !(0.0..=1.0).contains(&config.head_share) {
        return Err(invalid(format!(
            "LookAtConfig head_share must be finite in 0.0..=1.0 (got {})",
            config.head_share
        )));
    }
    if !config.eye_share.is_finite() || !(0.0..=1.0).contains(&config.eye_share) {
        return Err(invalid(format!(
            "LookAtConfig eye_share must be finite in 0.0..=1.0 (got {})",
            config.eye_share
        )));
    }
    if !config.max_yaw_rad.is_finite() || config.max_yaw_rad <= 0.0 {
        return Err(invalid(format!(
            "LookAtConfig max_yaw_rad must be finite and > 0.0 (got {})",
            config.max_yaw_rad
        )));
    }
    if !config.max_pitch_rad.is_finite() || config.max_pitch_rad <= 0.0 {
        return Err(invalid(format!(
            "LookAtConfig max_pitch_rad must be finite and > 0.0 (got {})",
            config.max_pitch_rad
        )));
    }
    if !config.max_eye_angle_rad.is_finite() || config.max_eye_angle_rad <= 0.0 {
        return Err(invalid(format!(
            "LookAtConfig max_eye_angle_rad must be finite and > 0.0 (got {})",
            config.max_eye_angle_rad
        )));
    }
    if config.forward_axis.iter().any(|v| !v.is_finite()) {
        return Err(invalid("LookAtConfig forward_axis must be finite"));
    }
    vec3_normalize_f64(config.forward_axis.map(f64::from))
        .ok_or_else(|| invalid("LookAtConfig forward_axis must be non-zero"))
}

#[inline]
fn frame_point_f64(f: &Frame, p: [f64; 3]) -> [f64; 3] {
    let r = f.rotation.map(|row| row.map(f64::from));
    let v = mat3_vec_f64(r, p);
    [
        f64::from(f.translation[0]) + v[0],
        f64::from(f.translation[1]) + v[1],
        f64::from(f.translation[2]) + v[2],
    ]
}

fn validate_spring_chain_config(config: &SpringChainConfig) -> Result<(), ModelError> {
    valid_name(&config.name)?;
    if config.bone_names.is_empty() {
        return Err(invalid(format!(
            "SpringChainConfig '{}' requires at least one bone",
            config.name
        )));
    }
    if !config.stiffness.is_finite() || config.stiffness <= 0.0 {
        return Err(invalid(format!(
            "SpringChainConfig '{}' stiffness must be finite and > 0.0 (got {})",
            config.name, config.stiffness
        )));
    }
    if !config.damping.is_finite() || !(0.0..=1.0).contains(&config.damping) {
        return Err(invalid(format!(
            "SpringChainConfig '{}' damping must be in 0.0..=1.0 (got {})",
            config.name, config.damping
        )));
    }
    if config.gravity.iter().any(|v| !v.is_finite()) {
        return Err(invalid(format!(
            "SpringChainConfig '{}' gravity must be finite",
            config.name
        )));
    }
    if config.wind.iter().any(|v| !v.is_finite()) {
        return Err(invalid(format!(
            "SpringChainConfig '{}' wind must be finite",
            config.name
        )));
    }
    if !config.max_angle_rad.is_finite()
        || !(0.0..=std::f32::consts::PI).contains(&config.max_angle_rad)
    {
        return Err(invalid(format!(
            "SpringChainConfig '{}' max_angle_rad must be in 0.0..=PI (got {})",
            config.name, config.max_angle_rad
        )));
    }
    Ok(())
}

#[inline]
fn compose_frame_f64(parent: &Frame, local: &Frame) -> Frame {
    let pr = parent.rotation.map(|row| row.map(f64::from));
    let pt = parent.translation.map(f64::from);
    let lr = local.rotation.map(|row| row.map(f64::from));
    let lt = local.translation.map(f64::from);
    let translation = std::array::from_fn(|i| {
        (pt[i] + pr[i][0] * lt[0] + pr[i][1] * lt[1] + pr[i][2] * lt[2]) as f32
    });
    let rotation = mul_mat3_f64(pr, lr).map(|row| row.map(|v| v as f32));
    Frame {
        translation,
        rotation,
    }
}

#[inline]
fn frame_to_col_major_mat4(f: &Frame) -> [f32; 16] {
    let r = &f.rotation;
    let t = &f.translation;
    [
        r[0][0], r[1][0], r[2][0], 0.0, r[0][1], r[1][1], r[2][1], 0.0, r[0][2], r[1][2], r[2][2],
        0.0, t[0], t[1], t[2], 1.0,
    ]
}

#[inline]
fn mul_col_major_mat4_f64(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut out = [0.0_f32; 16];
    for col in 0..4 {
        for row in 0..4 {
            let mut sum = 0.0_f64;
            for k in 0..4 {
                sum += f64::from(a[k * 4 + row]) * f64::from(b[col * 4 + k]);
            }
            out[col * 4 + row] = sum as f32;
        }
    }
    out
}

#[inline]
fn mul_frame_ibm(world: &Frame, ibm: &[f32; 16], is_affine: bool) -> [f32; 16] {
    if !is_affine {
        let world_mat = frame_to_col_major_mat4(world);
        return mul_col_major_mat4_f64(&world_mat, ibm);
    }
    let r00 = f64::from(world.rotation[0][0]);
    let r01 = f64::from(world.rotation[0][1]);
    let r02 = f64::from(world.rotation[0][2]);
    let r10 = f64::from(world.rotation[1][0]);
    let r11 = f64::from(world.rotation[1][1]);
    let r12 = f64::from(world.rotation[1][2]);
    let r20 = f64::from(world.rotation[2][0]);
    let r21 = f64::from(world.rotation[2][1]);
    let r22 = f64::from(world.rotation[2][2]);
    let tx = f64::from(world.translation[0]);
    let ty = f64::from(world.translation[1]);
    let tz = f64::from(world.translation[2]);

    let b00 = f64::from(ibm[0]);
    let b10 = f64::from(ibm[1]);
    let b20 = f64::from(ibm[2]);
    let b01 = f64::from(ibm[4]);
    let b11 = f64::from(ibm[5]);
    let b21 = f64::from(ibm[6]);
    let b02 = f64::from(ibm[8]);
    let b12 = f64::from(ibm[9]);
    let b22 = f64::from(ibm[10]);
    let b03 = f64::from(ibm[12]);
    let b13 = f64::from(ibm[13]);
    let b23 = f64::from(ibm[14]);

    [
        (r00 * b00 + r01 * b10 + r02 * b20) as f32,
        (r10 * b00 + r11 * b10 + r12 * b20) as f32,
        (r20 * b00 + r21 * b10 + r22 * b20) as f32,
        0.0,
        (r00 * b01 + r01 * b11 + r02 * b21) as f32,
        (r10 * b01 + r11 * b11 + r12 * b21) as f32,
        (r20 * b01 + r21 * b11 + r22 * b21) as f32,
        0.0,
        (r00 * b02 + r01 * b12 + r02 * b22) as f32,
        (r10 * b02 + r11 * b12 + r12 * b22) as f32,
        (r20 * b02 + r21 * b12 + r22 * b22) as f32,
        0.0,
        (r00 * b03 + r01 * b13 + r02 * b23 + tx) as f32,
        (r10 * b03 + r11 * b13 + r12 * b23 + ty) as f32,
        (r20 * b03 + r21 * b13 + r22 * b23 + tz) as f32,
        1.0,
    ]
}

#[inline]
fn transform_point_mat4(m: &[f32; 16], p: [f32; 3]) -> [f32; 3] {
    let px = f64::from(p[0]);
    let py = f64::from(p[1]);
    let pz = f64::from(p[2]);
    let x = f64::from(m[0]) * px + f64::from(m[4]) * py + f64::from(m[8]) * pz + f64::from(m[12]);
    let y = f64::from(m[1]) * px + f64::from(m[5]) * py + f64::from(m[9]) * pz + f64::from(m[13]);
    let z = f64::from(m[2]) * px + f64::from(m[6]) * py + f64::from(m[10]) * pz + f64::from(m[14]);
    [x as f32, y as f32, z as f32]
}

#[inline]
fn advance_clip_time(
    time_sec: &mut f32,
    speed: f32,
    looping: bool,
    clip: &PrebakedClip,
    dt_sec: f32,
) {
    let next_t = f64::from(*time_sec) + f64::from(dt_sec) * f64::from(speed);
    if looping && clip.duration > 0.0 {
        *time_sec = (clip.first_time + (next_t - clip.first_time).rem_euclid(clip.duration)) as f32;
    } else {
        *time_sec = next_t.clamp(clip.first_time, clip.last_time) as f32;
    }
}

#[inline]
fn advance_playback(state: &mut PlaybackState, clip: &PrebakedClip, dt_sec: f32) {
    advance_clip_time(
        &mut state.time_sec,
        state.speed,
        state.looping,
        clip,
        dt_sec,
    );
}

#[inline]
fn clip_time_bracket(clip: &PrebakedClip, time_sec: f32, looping: bool) -> (usize, usize, f64) {
    if clip.keys.len() == 1 {
        return (0, 0, 0.0);
    }
    let last_idx = clip.keys.len() - 1;
    let eval_t = if looping && clip.duration > 0.0 {
        clip.first_time + (f64::from(time_sec) - clip.first_time).rem_euclid(clip.duration)
    } else {
        f64::from(time_sec).clamp(clip.first_time, clip.last_time)
    };
    if eval_t <= clip.first_time {
        (0, 0, 0.0)
    } else if eval_t >= clip.last_time {
        (last_idx, last_idx, 0.0)
    } else {
        let idx = clip
            .keys
            .partition_point(|k| k.time <= eval_t)
            .clamp(1, last_idx);
        let t0 = clip.keys[idx - 1].time;
        let t1 = clip.keys[idx].time;
        let span = t1 - t0;
        let t = if span > 0.0 {
            ((eval_t - t0) / span).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (idx - 1, idx, t)
    }
}

fn sample_clip_quat_into(
    clip: &PrebakedClip,
    clip_morphs: &[Vec<(usize, f32)>],
    time_sec: f32,
    looping: bool,
    dst_trans: &mut [[f64; 3]],
    dst_quats: &mut [[f64; 4]],
    dst_morphs: &mut [f32],
) {
    let bone_count = dst_trans.len();
    dst_morphs.fill(0.0);

    let (idx0, idx1, alpha) = clip_time_bracket(clip, time_sec, looping);
    let k0 = &clip.keys[idx0];
    if idx0 == idx1 || alpha == 0.0 {
        dst_trans.copy_from_slice(&k0.translations);
        dst_quats.copy_from_slice(&k0.rotations);
        for &(mi, w) in &clip_morphs[idx0] {
            dst_morphs[mi] = w;
        }
    } else {
        let k1 = &clip.keys[idx1];
        let one_minus = 1.0 - alpha;
        for i in 0..bone_count {
            let ta = k0.translations[i];
            let tb = k1.translations[i];
            dst_trans[i] = [
                one_minus * ta[0] + alpha * tb[0],
                one_minus * ta[1] + alpha * tb[1],
                one_minus * ta[2] + alpha * tb[2],
            ];
            dst_quats[i] = quat_slerp_unit_f64(k0.rotations[i], k1.rotations[i], alpha);
        }
        for &(mi, w) in &clip_morphs[idx0] {
            dst_morphs[mi] = (one_minus * f64::from(w)) as f32;
        }
        for &(mi, w) in &clip_morphs[idx1] {
            dst_morphs[mi] = (f64::from(dst_morphs[mi]) + alpha * f64::from(w)) as f32;
        }
    }
}

fn apply_overlay_clip_quat(
    clip: &PrebakedClip,
    time_sec: f32,
    looping: bool,
    weight: f64,
    bone_indices: &[usize],
    dst_trans: &mut [[f64; 3]],
    dst_quats: &mut [[f64; 4]],
) {
    let (idx0, idx1, alpha) = clip_time_bracket(clip, time_sec, looping);
    let k0 = &clip.keys[idx0];
    let exact_key = idx0 == idx1 || alpha == 0.0;
    let k1 = &clip.keys[idx1];
    let one_minus_a = 1.0 - alpha;
    let full_weight = weight >= 1.0;
    let one_minus_w = 1.0 - weight;

    for &i in bone_indices {
        let (ov_t, ov_q) = if exact_key {
            (k0.translations[i], k0.rotations[i])
        } else {
            let ta = k0.translations[i];
            let tb = k1.translations[i];
            (
                [
                    one_minus_a * ta[0] + alpha * tb[0],
                    one_minus_a * ta[1] + alpha * tb[1],
                    one_minus_a * ta[2] + alpha * tb[2],
                ],
                quat_slerp_unit_f64(k0.rotations[i], k1.rotations[i], alpha),
            )
        };
        if full_weight {
            dst_trans[i] = ov_t;
            dst_quats[i] = ov_q;
        } else {
            let bt = dst_trans[i];
            dst_trans[i] = [
                one_minus_w * bt[0] + weight * ov_t[0],
                one_minus_w * bt[1] + weight * ov_t[1],
                one_minus_w * bt[2] + weight * ov_t[2],
            ];
            dst_quats[i] = quat_slerp_unit_f64(dst_quats[i], ov_q, weight);
        }
    }
}

impl CharacterAnimator {
    /// Constructs a [`CharacterAnimator`] from a `MOLDPAK1` [`PackSkin`], validating the
    /// skeleton, clips, sockets, and ragdoll capsules and pre-allocating all runtime buffers.
    pub fn from_pack_skin(skin: PackSkin) -> Result<Self, ModelError> {
        let bone_count = skin.bones.len();
        if bone_count == 0 || bone_count > MAX_BONES {
            return Err(invalid(format!(
                "CharacterAnimator requires 1..={MAX_BONES} bones, got {bone_count}"
            )));
        }

        let mut bone_index_by_name = BTreeMap::new();
        let mut rest_local_frames = Vec::with_capacity(bone_count);
        let mut rest_local_translations = Vec::with_capacity(bone_count);
        let mut rest_local_quats = Vec::with_capacity(bone_count);
        let mut ibm_is_affine = Vec::with_capacity(bone_count);
        for (i, bone) in skin.bones.iter().enumerate() {
            if bone.name.is_empty() {
                return Err(invalid("PackBone name must be non-empty"));
            }
            if bone_index_by_name.insert(bone.name.clone(), i).is_some() {
                return Err(invalid(format!(
                    "duplicate bone name '{}' in PackSkin",
                    bone.name
                )));
            }
            if bone.parent.is_some_and(|p| p as usize >= i) {
                return Err(invalid(format!(
                    "PackBone '{}' parent {:?} must strictly precede child index {i}",
                    bone.name, bone.parent
                )));
            }
            if bone.inverse_bind_matrix.iter().any(|x| !x.is_finite()) {
                return Err(invalid(format!(
                    "PackBone '{}' inverse_bind_matrix contains non-finite values",
                    bone.name
                )));
            }
            let ibm = &bone.inverse_bind_matrix;
            ibm_is_affine.push(ibm[3] == 0.0 && ibm[7] == 0.0 && ibm[11] == 0.0 && ibm[15] == 1.0);
            let frame = Frame {
                translation: bone.rest_translation,
                rotation: bone.rest_rotation,
            };
            validate_frame(&frame)?;
            rest_local_translations.push(frame.translation.map(f64::from));
            rest_local_quats.push(quat_from_mat3_f64(
                frame.rotation.map(|row| row.map(f64::from)),
            ));
            rest_local_frames.push(frame);
        }

        // Precompute topological subtree and strict descendant lists for O(subtree) IK/look-at/spring refreshes.
        let mut bone_subtree = Vec::with_capacity(bone_count);
        let mut bone_descendants = Vec::with_capacity(bone_count);
        for root in 0..bone_count {
            let mut sub = Vec::new();
            let mut desc = Vec::new();
            let mut in_sub = vec![false; bone_count];
            in_sub[root] = true;
            sub.push(root);
            for j in (root + 1)..bone_count {
                if let Some(p) = skin.bones[j].parent
                    && in_sub[p as usize]
                {
                    in_sub[j] = true;
                    sub.push(j);
                    desc.push(j);
                }
            }
            bone_subtree.push(sub);
            bone_descendants.push(desc);
        }

        let look_at_bones = [
            bone_index_by_name.get("neck").copied(),
            bone_index_by_name.get("head").copied(),
            bone_index_by_name.get("eye_l").copied(),
            bone_index_by_name.get("eye_r").copied(),
        ];

        let morph_count = skin.morph_targets.len();
        let mut morph_index_by_name = BTreeMap::new();
        for (mi, target) in skin.morph_targets.iter().enumerate() {
            if target.name.is_empty() {
                return Err(invalid("PackMorphTarget name must be non-empty"));
            }
            if morph_index_by_name
                .insert(target.name.clone(), mi)
                .is_some()
            {
                return Err(invalid(format!(
                    "duplicate morph target name '{}' in PackSkin",
                    target.name
                )));
            }
        }

        let mut clip_index_by_name = BTreeMap::new();
        let mut clip_key_morphs = Vec::with_capacity(skin.clips.len());
        let mut prebaked_clips = Vec::with_capacity(skin.clips.len());
        for (ci, clip) in skin.clips.iter().enumerate() {
            if clip.name.is_empty() {
                return Err(invalid("PackSkin clip name must be non-empty"));
            }
            if clip_index_by_name.insert(clip.name.clone(), ci).is_some() {
                return Err(invalid(format!(
                    "duplicate clip name '{}' in PackSkin",
                    clip.name
                )));
            }
            if clip.keys.is_empty() {
                return Err(invalid(format!(
                    "PackSkin clip '{}' must have at least one keyframe",
                    clip.name
                )));
            }
            let mut per_key_morphs = Vec::with_capacity(clip.keys.len());
            let mut prebaked_keys = Vec::with_capacity(clip.keys.len());
            for key in &clip.keys {
                if !key.time.is_finite() || key.time < 0.0 {
                    return Err(invalid(format!(
                        "PackSkin clip '{}' has invalid keyframe time {}",
                        clip.name, key.time
                    )));
                }
                if !key.pose.local_transforms.is_empty()
                    && key.pose.local_transforms.len() != bone_count
                {
                    return Err(invalid(format!(
                        "PackSkin clip '{}' keyframe local_transforms count {} does not match bone count {bone_count}",
                        clip.name,
                        key.pose.local_transforms.len()
                    )));
                }
                for frame in &key.pose.local_transforms {
                    validate_frame(frame)?;
                }
                let (translations, rotations) = if key.pose.local_transforms.is_empty() {
                    (rest_local_translations.clone(), rest_local_quats.clone())
                } else {
                    let mut ts = Vec::with_capacity(bone_count);
                    let mut qs = Vec::with_capacity(bone_count);
                    for frame in &key.pose.local_transforms {
                        ts.push(frame.translation.map(f64::from));
                        qs.push(quat_from_mat3_f64(
                            frame.rotation.map(|row| row.map(f64::from)),
                        ));
                    }
                    (ts, qs)
                };
                prebaked_keys.push(PrebakedKeyFrame {
                    time: f64::from(key.time),
                    translations,
                    rotations,
                });
                let mut resolved = Vec::new();
                for (m_name, &w) in &key.pose.morph_weights {
                    if !w.is_finite() {
                        return Err(invalid(format!(
                            "PackSkin clip '{}' has non-finite morph weight for '{m_name}'",
                            clip.name
                        )));
                    }
                    if let Some(&mi) = morph_index_by_name.get(m_name) {
                        resolved.push((mi, w));
                    }
                }
                per_key_morphs.push(resolved);
            }
            if clip.keys.windows(2).any(|w| w[0].time >= w[1].time) {
                return Err(invalid(format!(
                    "PackSkin clip '{}' keyframe times must be strictly increasing",
                    clip.name
                )));
            }
            let first_time = prebaked_keys[0].time;
            let last_time = prebaked_keys[prebaked_keys.len() - 1].time;
            prebaked_clips.push(PrebakedClip {
                first_time,
                last_time,
                duration: (last_time - first_time).max(0.0),
                keys: prebaked_keys,
            });
            clip_key_morphs.push(per_key_morphs);
        }

        let mut socket_index_by_name = BTreeMap::new();
        let mut socket_local_frames = Vec::with_capacity(skin.sockets.len());
        for (si, sock) in skin.sockets.iter().enumerate() {
            if sock.name.is_empty() {
                return Err(invalid("PackSocket name must be non-empty"));
            }
            if socket_index_by_name.insert(sock.name.clone(), si).is_some() {
                return Err(invalid(format!(
                    "duplicate socket name '{}' in PackSkin",
                    sock.name
                )));
            }
            if sock.bone_index as usize >= bone_count {
                return Err(invalid(format!(
                    "PackSocket '{}' bone_index {} out of bounds (bone_count={bone_count})",
                    sock.name, sock.bone_index
                )));
            }
            if sock.local_translation.iter().any(|x| !x.is_finite())
                || sock.local_rotation_quat.iter().any(|x| !x.is_finite())
            {
                return Err(invalid(format!(
                    "PackSocket '{}' transform must be finite",
                    sock.name
                )));
            }
            let q_f64 = sock.local_rotation_quat.map(f64::from);
            let q_len_sq = q_f64[0] * q_f64[0]
                + q_f64[1] * q_f64[1]
                + q_f64[2] * q_f64[2]
                + q_f64[3] * q_f64[3];
            if q_len_sq <= 1e-12 {
                return Err(invalid(format!(
                    "PackSocket '{}' local_rotation_quat must be non-zero",
                    sock.name
                )));
            }
            let rotation = mat3_from_quat_f64(q_f64).map(|row| row.map(|v| v as f32));
            let frame = Frame {
                translation: sock.local_translation,
                rotation,
            };
            validate_frame(&frame)?;
            socket_local_frames.push(frame);
        }

        let mut ragdoll_world = Vec::with_capacity(skin.ragdoll_capsules.len());
        let mut bone_ragdoll_capsules = vec![Vec::new(); bone_count];
        for (ci, cap) in skin.ragdoll_capsules.iter().enumerate() {
            if cap.bone_index as usize >= bone_count {
                return Err(invalid(format!(
                    "PackRagdollCapsule '{}' bone_index {} out of bounds (bone_count={bone_count})",
                    cap.bone_name, cap.bone_index
                )));
            }
            if cap.start.iter().any(|x| !x.is_finite())
                || cap.end.iter().any(|x| !x.is_finite())
                || !cap.radius.is_finite()
                || cap.radius <= 0.0
                || !cap.mass_kg.is_finite()
                || cap.mass_kg <= 0.0
            {
                return Err(invalid(format!(
                    "PackRagdollCapsule '{}' requires finite start/end and positive radius/mass",
                    cap.bone_name
                )));
            }
            bone_ragdoll_capsules[cap.bone_index as usize].push(ci);
            ragdoll_world.push(WorldCapsule {
                bone_index: cap.bone_index,
                bone_name: cap.bone_name.clone(),
                start: cap.start,
                end: cap.end,
                radius: cap.radius,
                mass_kg: cap.mass_kg,
            });
        }

        let local_frames = rest_local_frames.clone();
        let world_frames = rest_local_frames.clone();
        let blend_trans_a = rest_local_translations.clone();
        let blend_quats_a = rest_local_quats.clone();
        let blend_trans_b = rest_local_translations.clone();
        let blend_quats_b = rest_local_quats.clone();
        let spring_base_local_frames = rest_local_frames.clone();

        let mut animator = Self {
            skin,
            rest_local_frames,
            rest_local_translations,
            rest_local_quats,
            local_frames,
            world_frames,
            blend_trans_a,
            blend_quats_a,
            blend_trans_b,
            blend_quats_b,
            spring_base_local_frames,
            skin_matrices: vec![IDENTITY_MAT4; bone_count],
            morph_weights: vec![0.0_f32; morph_count],
            morph_weights_a: vec![0.0_f32; morph_count],
            morph_weights_b: vec![0.0_f32; morph_count],
            morph_overrides: vec![None; morph_count],
            clip_key_morphs,
            prebaked_clips,
            socket_local_frames,
            ragdoll_world,
            bone_ragdoll_capsules,
            bone_subtree,
            bone_descendants,
            ibm_is_affine,
            look_at_bones,
            spring_chains: Vec::new(),
            blend_spaces: Vec::new(),
            blend_space_index_by_name: BTreeMap::new(),
            overlay_mask: vec![false; bone_count],
            overlay_bone_indices: Vec::new(),
            overlay: None,
            bone_index_by_name,
            clip_index_by_name,
            socket_index_by_name,
            morph_index_by_name,
            playback: ActivePlayback::Rest,
        };
        animator.evaluate();
        Ok(animator)
    }

    fn is_ancestor(&self, ancestor: usize, mut node: usize) -> bool {
        while let Some(p) = self.skin.bones[node].parent {
            let pi = p as usize;
            if pi == ancestor {
                return true;
            }
            node = pi;
        }
        false
    }

    /// Resolves bone indices and rest bone lengths once and pre-allocates spring bone state so
    /// [`CharacterAnimator::tick`] remains 100% zero-allocation.
    pub fn add_spring_chain(&mut self, config: SpringChainConfig) -> Result<(), ModelError> {
        validate_spring_chain_config(&config)?;
        if self
            .spring_chains
            .iter()
            .any(|c| c.config.name == config.name)
        {
            return Err(invalid(format!(
                "duplicate spring chain name '{}'",
                config.name
            )));
        }

        let mut seen = BTreeSet::new();
        let mut bone_indices = Vec::with_capacity(config.bone_names.len());
        for bone_name in &config.bone_names {
            let &idx = self.bone_index_by_name.get(bone_name).ok_or_else(|| {
                invalid(format!(
                    "SpringChainConfig '{}' references unknown bone '{bone_name}'",
                    config.name
                ))
            })?;
            if !seen.insert(idx) {
                return Err(invalid(format!(
                    "SpringChainConfig '{}' contains duplicate bone '{bone_name}'",
                    config.name
                )));
            }
            bone_indices.push(idx);
        }
        for pair in bone_indices.windows(2) {
            if !self.is_ancestor(pair[0], pair[1]) {
                return Err(invalid(format!(
                    "SpringChainConfig '{}' bone '{}' must be an ancestor of '{}'",
                    config.name, self.skin.bones[pair[0]].name, self.skin.bones[pair[1]].name
                )));
            }
        }

        // Compute rest-space world frames to derive leaf bone tip offsets cleanly.
        let bone_count = self.skin.bones.len();
        let mut rest_world = Vec::with_capacity(bone_count);
        for i in 0..bone_count {
            let wf = match self.skin.bones[i].parent {
                Some(p) => compose_frame_f64(&rest_world[p as usize], &self.rest_local_frames[i]),
                None => self.rest_local_frames[i].clone(),
            };
            rest_world.push(wf);
        }

        let mut states = Vec::with_capacity(bone_indices.len());
        for (pos, &bone_idx) in bone_indices.iter().enumerate() {
            let next_in_chain = bone_indices.get(pos + 1).copied();
            let mut rest_tip_local: Option<[f64; 3]> = None;

            // 1. Prefer the next bone in the chain if it is a direct child.
            if let Some(next_idx) = next_in_chain
                && self.skin.bones[next_idx].parent == Some(bone_idx as u32)
            {
                let v = self.rest_local_frames[next_idx].translation.map(f64::from);
                if vec3_norm_f64(v) > 1e-4 {
                    rest_tip_local = Some(v);
                }
            }
            // 2. Otherwise, if next_in_chain is a deeper descendant, express its rest position in bone_idx's local frame.
            if rest_tip_local.is_none()
                && let Some(next_idx) = next_in_chain
            {
                let delta_w = [
                    f64::from(rest_world[next_idx].translation[0])
                        - f64::from(rest_world[bone_idx].translation[0]),
                    f64::from(rest_world[next_idx].translation[1])
                        - f64::from(rest_world[bone_idx].translation[1]),
                    f64::from(rest_world[next_idx].translation[2])
                        - f64::from(rest_world[bone_idx].translation[2]),
                ];
                if vec3_norm_f64(delta_w) > 1e-4 {
                    let r_w = rest_world[bone_idx].rotation.map(|row| row.map(f64::from));
                    rest_tip_local = Some(mat3_vec_f64(transpose_mat3_f64(r_w), delta_w));
                }
            }
            // 3. Otherwise, look for any direct child bone in the skeleton.
            if rest_tip_local.is_none() {
                for (child_idx, child_bone) in self.skin.bones.iter().enumerate() {
                    if child_bone.parent == Some(bone_idx as u32) {
                        let v = self.rest_local_frames[child_idx].translation.map(f64::from);
                        if vec3_norm_f64(v) > 1e-4 {
                            rest_tip_local = Some(v);
                            break;
                        }
                    }
                }
            }
            // 4. Leaf bone fallback: extend along parent -> bone direction in bone_idx's local space.
            if rest_tip_local.is_none()
                && let Some(p) = self.skin.bones[bone_idx].parent
            {
                let pi = p as usize;
                let delta_w = [
                    f64::from(rest_world[bone_idx].translation[0])
                        - f64::from(rest_world[pi].translation[0]),
                    f64::from(rest_world[bone_idx].translation[1])
                        - f64::from(rest_world[pi].translation[1]),
                    f64::from(rest_world[bone_idx].translation[2])
                        - f64::from(rest_world[pi].translation[2]),
                ];
                let len = vec3_norm_f64(delta_w);
                if len > 1e-4 {
                    let r_w = rest_world[bone_idx].rotation.map(|row| row.map(f64::from));
                    let local_dir = mat3_vec_f64(
                        transpose_mat3_f64(r_w),
                        [delta_w[0] / len, delta_w[1] / len, delta_w[2] / len],
                    );
                    let tip_len = len.clamp(0.05, 0.5);
                    rest_tip_local = Some([
                        local_dir[0] * tip_len,
                        local_dir[1] * tip_len,
                        local_dir[2] * tip_len,
                    ]);
                }
            }
            // 5. Final fallback for an isolated root leaf bone.
            let rest_tip_local = rest_tip_local.unwrap_or([0.0, 0.0, 0.2]);
            let bone_length = vec3_norm_f64(rest_tip_local).max(1e-4);
            let current_tip = frame_point_f64(&self.world_frames[bone_idx], rest_tip_local);
            states.push(SpringBoneState {
                bone_index: bone_idx,
                rest_tip_local,
                bone_length,
                current_tip,
                prev_tip: current_tip,
                prev_dt: 0.0,
            });
        }

        self.spring_chains.push(SpringChainRuntime {
            config,
            bones: states,
        });
        Ok(())
    }

    /// Snaps all spring-bone tip states cleanly to the current animated pose with zero velocity.
    pub fn reset_spring_chains(&mut self) {
        self.evaluate();
        for chain in &mut self.spring_chains {
            for sb in &mut chain.bones {
                let tip = frame_point_f64(&self.world_frames[sb.bone_index], sb.rest_tip_local);
                sb.current_tip = tip;
                sb.prev_tip = tip;
                sb.prev_dt = 0.0;
            }
        }
    }

    /// Updates the world-space wind acceleration vector for a registered spring chain.
    pub fn set_spring_wind(&mut self, chain_name: &str, wind: [f32; 3]) -> Result<(), ModelError> {
        if wind.iter().any(|v| !v.is_finite()) {
            return Err(invalid(format!(
                "wind vector for spring chain '{chain_name}' must be finite"
            )));
        }
        let chain = self
            .spring_chains
            .iter_mut()
            .find(|c| c.config.name == chain_name)
            .ok_or_else(|| invalid(format!("unknown spring chain '{chain_name}'")))?;
        chain.config.wind = wind;
        Ok(())
    }

    /// Returns the number of registered secondary-motion spring chains.
    pub fn spring_chain_count(&self) -> usize {
        self.spring_chains.len()
    }

    /// Starts playing `clip_name` from `t = 0.0` at `speed = 1.0` and evaluates immediately.
    pub fn play_clip(&mut self, clip_name: &str, looping: bool) -> Result<(), ModelError> {
        let &clip_index = self
            .clip_index_by_name
            .get(clip_name)
            .ok_or_else(|| invalid(format!("unknown animation clip '{clip_name}'")))?;
        self.playback = ActivePlayback::Playing {
            state: PlaybackState {
                clip_name: clip_name.to_owned(),
                time_sec: 0.0,
                speed: 1.0,
                looping,
            },
            clip_index,
        };
        self.evaluate();
        Ok(())
    }

    /// Begins a smooth C¹ cosine crossfade (`alpha = 0.5 - 0.5 * cos(pi * t)`) into `clip_name`
    /// over `duration_sec` seconds. Automatically transitions into [`PlaybackState`] once complete.
    pub fn crossfade_to(
        &mut self,
        clip_name: &str,
        duration_sec: f32,
        looping: bool,
    ) -> Result<(), ModelError> {
        let &to_clip_index = self
            .clip_index_by_name
            .get(clip_name)
            .ok_or_else(|| invalid(format!("unknown animation clip '{clip_name}'")))?;
        if !duration_sec.is_finite() || duration_sec < 0.0 {
            return Err(invalid(
                "crossfade_to duration_sec must be finite and nonnegative",
            ));
        }
        if duration_sec == 0.0 {
            return self.play_clip(clip_name, looping);
        }

        let to = PlaybackState {
            clip_name: clip_name.to_owned(),
            time_sec: 0.0,
            speed: 1.0,
            looping,
        };
        let (from, from_clip_index) =
            match std::mem::replace(&mut self.playback, ActivePlayback::Rest) {
                ActivePlayback::Playing { state, clip_index } => (state, Some(clip_index)),
                ActivePlayback::Crossfading {
                    state,
                    to_clip_index: prev_to,
                    ..
                } => (state.to, prev_to),
                ActivePlayback::BlendSpace2D(bs) => {
                    let space = &mut self.blend_spaces[bs.space_index];
                    compute_blend_space_weights(&space.samples, bs.coords, &mut space.weights);
                    let best_idx = space
                        .weights
                        .iter()
                        .enumerate()
                        .max_by(|a, b| a.1.total_cmp(b.1))
                        .map(|(i, _)| i)
                        .unwrap_or(0);
                    let sample = &space.samples[best_idx];
                    (
                        PlaybackState {
                            clip_name: self.skin.clips[sample.clip_index].name.clone(),
                            time_sec: (sample.first_time + bs.phase * sample.duration) as f32,
                            speed: 1.0,
                            looping: bs.looping,
                        },
                        Some(sample.clip_index),
                    )
                }
                ActivePlayback::Rest => (
                    PlaybackState {
                        clip_name: String::new(),
                        time_sec: 0.0,
                        speed: 1.0,
                        looping: false,
                    },
                    None,
                ),
            };
        self.playback = ActivePlayback::Crossfading {
            state: CrossfadeState {
                from,
                to,
                elapsed_sec: 0.0,
                duration_sec,
            },
            from_clip_index,
            to_clip_index: Some(to_clip_index),
        };
        self.evaluate();
        Ok(())
    }

    /// Registers a validated 2D locomotion blendspace, pre-resolving clip indices and durations
    /// and pre-allocating weight buffers once so [`CharacterAnimator::tick`],
    /// [`CharacterAnimator::evaluate`], and [`CharacterAnimator::set_blend_space_coords`]
    /// perform zero heap allocations.
    pub fn add_blend_space_2d(
        &mut self,
        name: &str,
        samples: Vec<BlendSpace2DSample>,
    ) -> Result<(), ModelError> {
        valid_name(name)?;
        if self.blend_space_index_by_name.contains_key(name) {
            return Err(invalid(format!("duplicate blendspace name '{name}'")));
        }
        if samples.len() < 2 {
            return Err(invalid(format!(
                "BlendSpace2D '{name}' requires at least 2 samples, got {}",
                samples.len()
            )));
        }

        let mut resolved = Vec::with_capacity(samples.len());
        for sample in &samples {
            if !sample.coords[0].is_finite() || !sample.coords[1].is_finite() {
                return Err(invalid(format!(
                    "BlendSpace2D '{name}' sample '{}' coordinates must be finite",
                    sample.clip_name
                )));
            }
            let &clip_index = self
                .clip_index_by_name
                .get(&sample.clip_name)
                .ok_or_else(|| {
                    invalid(format!(
                        "BlendSpace2D '{name}' references unknown clip '{}'",
                        sample.clip_name
                    ))
                })?;
            let clip = &self.skin.clips[clip_index];
            let first_time = f64::from(clip.keys[0].time);
            let last_time = f64::from(clip.keys[clip.keys.len() - 1].time);
            let duration = (last_time - first_time).max(0.0);
            resolved.push(BlendSpace2DResolvedSample {
                clip_index,
                coords: [f64::from(sample.coords[0]), f64::from(sample.coords[1])],
                first_time,
                duration,
            });
        }

        let weights = vec![0.0_f64; resolved.len()];
        let idx = self.blend_spaces.len();
        self.blend_spaces.push(BlendSpace2DRuntime {
            name: name.to_owned(),
            samples: resolved,
            weights,
        });
        self.blend_space_index_by_name.insert(name.to_owned(), idx);
        Ok(())
    }

    /// Activates the named 2D blendspace at normalized phase `0.0` with `coords` and evaluates
    /// immediately with zero heap allocations.
    pub fn play_blend_space_2d(
        &mut self,
        name: &str,
        coords: [f32; 2],
        looping: bool,
    ) -> Result<(), ModelError> {
        if !coords[0].is_finite() || !coords[1].is_finite() {
            return Err(invalid(format!(
                "play_blend_space_2d '{name}' coordinates must be finite"
            )));
        }
        let &space_index = self
            .blend_space_index_by_name
            .get(name)
            .ok_or_else(|| invalid(format!("unknown blendspace '{name}'")))?;
        self.playback = ActivePlayback::BlendSpace2D(BlendSpace2DPlayback {
            space_index,
            coords,
            phase: 0.0,
            looping,
        });
        self.evaluate();
        Ok(())
    }

    /// Updates the active 2D blendspace coordinates in-place with zero heap allocations.
    /// Non-finite coordinate inputs are safely ignored.
    pub fn set_blend_space_coords(&mut self, coords: [f32; 2]) {
        if !coords[0].is_finite() || !coords[1].is_finite() {
            return;
        }
        if let ActivePlayback::BlendSpace2D(ref mut state) = self.playback {
            state.coords = coords;
            self.evaluate();
        }
    }

    /// Name of the currently active 2D blendspace, if any.
    pub fn active_blend_space(&self) -> Option<&str> {
        match &self.playback {
            ActivePlayback::BlendSpace2D(bs) => self
                .blend_spaces
                .get(bs.space_index)
                .map(|s| s.name.as_str()),
            _ => None,
        }
    }

    /// Starts a masked upper-body / partial-skeleton overlay clip blended over the active base
    /// locomotion pose. Resolves `bone_names` into the pre-allocated `overlay_mask` so per-frame
    /// [`CharacterAnimator::tick`] and [`CharacterAnimator::evaluate`] perform zero allocations.
    pub fn play_overlay_clip(
        &mut self,
        clip_name: &str,
        bone_names: &[&str],
        weight: f32,
        looping: bool,
    ) -> Result<(), ModelError> {
        let &clip_index = self
            .clip_index_by_name
            .get(clip_name)
            .ok_or_else(|| invalid(format!("unknown overlay animation clip '{clip_name}'")))?;
        if !weight.is_finite() || !(0.0..=1.0).contains(&weight) {
            return Err(invalid(format!(
                "play_overlay_clip weight must be finite in 0.0..=1.0 (got {weight})"
            )));
        }
        if bone_names.is_empty() {
            return Err(invalid(format!(
                "play_overlay_clip '{clip_name}' requires at least one masked bone"
            )));
        }
        for &bone_name in bone_names {
            if !self.bone_index_by_name.contains_key(bone_name) {
                return Err(invalid(format!(
                    "play_overlay_clip '{clip_name}' references unknown bone '{bone_name}'"
                )));
            }
        }

        let bone_count = self.rest_local_frames.len();
        if self.overlay_mask.len() != bone_count {
            self.overlay_mask.resize(bone_count, false);
        }

        self.overlay_mask.fill(false);
        for &bone_name in bone_names {
            if let Some(&bi) = self.bone_index_by_name.get(bone_name) {
                self.overlay_mask[bi] = true;
            }
        }
        self.overlay_bone_indices.clear();
        for (bi, &masked) in self.overlay_mask.iter().enumerate() {
            if masked {
                self.overlay_bone_indices.push(bi);
            }
        }
        self.overlay = Some(OverlayState {
            clip_index,
            time_sec: 0.0,
            speed: 1.0,
            weight,
            looping,
        });
        self.evaluate();
        Ok(())
    }

    /// Updates the active overlay clip blend weight (clamped to `0.0..=1.0`) with zero heap
    /// allocations. Non-finite inputs are safely ignored.
    pub fn set_overlay_weight(&mut self, weight: f32) {
        if !weight.is_finite() {
            return;
        }
        if let Some(ref mut ov) = self.overlay {
            ov.weight = weight.clamp(0.0, 1.0);
            self.evaluate();
        }
    }

    /// Clears the active masked overlay clip and restores the pure base pose with zero heap
    /// allocations.
    pub fn clear_overlay(&mut self) {
        self.overlay = None;
        self.overlay_mask.fill(false);
        self.overlay_bone_indices.clear();
        self.evaluate();
    }

    /// Name of the currently active masked overlay clip, if any.
    pub fn active_overlay_clip(&self) -> Option<&str> {
        self.overlay
            .as_ref()
            .and_then(|ov| self.skin.clips.get(ov.clip_index))
            .map(|c| c.name.as_str())
    }

    /// Sets an explicit runtime morph-target weight override (validated finite, unknown names rejected).
    pub fn set_morph_weight(&mut self, morph_name: &str, weight: f32) -> Result<(), ModelError> {
        if !weight.is_finite() {
            return Err(invalid(format!(
                "morph weight for '{morph_name}' must be finite"
            )));
        }
        let &mi = self
            .morph_index_by_name
            .get(morph_name)
            .ok_or_else(|| invalid(format!("unknown morph target '{morph_name}'")))?;
        self.morph_overrides[mi] = Some(weight);
        self.morph_weights[mi] = weight;
        Ok(())
    }

    /// Advances playback / crossfade time by `dt_sec`, runs deterministic zero-allocation
    /// secondary-motion spring-bone substeps (if any spring chains are registered), and
    /// re-evaluates all bone, skinning, morph, and ragdoll outputs in-place with zero heap
    /// allocations.
    pub fn tick(&mut self, dt_sec: f32) {
        if !dt_sec.is_finite() || dt_sec < 0.0 {
            return;
        }
        let mut completed_crossfade = false;
        match &mut self.playback {
            ActivePlayback::Rest => {}
            ActivePlayback::Playing { state, clip_index } => {
                if let Some(clip) = self.prebaked_clips.get(*clip_index) {
                    advance_playback(state, clip, dt_sec);
                }
            }
            ActivePlayback::Crossfading {
                state: cf,
                from_clip_index,
                to_clip_index,
            } => {
                if let Some(from_ci) = *from_clip_index
                    && let Some(clip) = self.prebaked_clips.get(from_ci)
                {
                    advance_playback(&mut cf.from, clip, dt_sec);
                }
                if let Some(to_ci) = *to_clip_index
                    && let Some(clip) = self.prebaked_clips.get(to_ci)
                {
                    advance_playback(&mut cf.to, clip, dt_sec);
                }
                cf.elapsed_sec += dt_sec;
                if cf.elapsed_sec >= cf.duration_sec {
                    completed_crossfade = true;
                }
            }
            ActivePlayback::BlendSpace2D(bs) => {
                if let Some(space) = self.blend_spaces.get_mut(bs.space_index) {
                    compute_blend_space_weights(&space.samples, bs.coords, &mut space.weights);
                    let mut eff_dur = 0.0_f64;
                    for (sample, &w) in space.samples.iter().zip(&space.weights) {
                        eff_dur += w * sample.duration;
                    }
                    if eff_dur > 1e-6 && dt_sec > 0.0 {
                        let next_phase = bs.phase + f64::from(dt_sec) / eff_dur;
                        if bs.looping {
                            bs.phase = next_phase.rem_euclid(1.0);
                        } else {
                            bs.phase = next_phase.clamp(0.0, 1.0);
                        }
                    }
                }
            }
        }
        if completed_crossfade
            && let ActivePlayback::Crossfading {
                state: cf,
                to_clip_index: Some(clip_index),
                ..
            } = std::mem::replace(&mut self.playback, ActivePlayback::Rest)
        {
            self.playback = ActivePlayback::Playing {
                state: cf.to,
                clip_index,
            };
        }
        if let Some(ref mut ov) = self.overlay
            && let Some(clip) = self.prebaked_clips.get(ov.clip_index)
        {
            advance_clip_time(&mut ov.time_sec, ov.speed, ov.looping, clip, dt_sec);
        }
        self.evaluate_animation_local();
        if !self.spring_chains.is_empty() && dt_sec > 0.0 {
            self.step_spring_chains(dt_sec);
            // `step_spring_chains` leaves `self.world_frames` up to date for all bones.
            self.recompute_outputs_from_world();
        } else {
            self.recompute_world_and_outputs();
        }
    }

    /// Evaluates the current animation/crossfade pose into pre-allocated `local_frames`,
    /// `world_frames`, GPU-ready column-major `skin_matrices`, `morph_weights`, and
    /// `ragdoll_world` capsules with zero heap allocations.
    pub fn evaluate(&mut self) {
        self.evaluate_animation_local();
        self.recompute_world_and_outputs();
    }

    fn write_local_frames_from_blend_a(&mut self) {
        let bone_count = self.local_frames.len();
        for i in 0..bone_count {
            let t = self.blend_trans_a[i];
            let r = mat3_from_unit_quat_f64(self.blend_quats_a[i]);
            self.local_frames[i] = Frame {
                translation: [t[0] as f32, t[1] as f32, t[2] as f32],
                rotation: [
                    [r[0][0] as f32, r[0][1] as f32, r[0][2] as f32],
                    [r[1][0] as f32, r[1][1] as f32, r[1][2] as f32],
                    [r[2][0] as f32, r[2][1] as f32, r[2][2] as f32],
                ],
            };
        }
    }

    fn evaluate_animation_local(&mut self) {
        let bone_count = self.rest_local_frames.len();
        let morph_count = self.morph_weights.len();
        let has_active_overlay = self.overlay.as_ref().is_some_and(|ov| {
            ov.weight > 0.0
                && !self.overlay_bone_indices.is_empty()
                && ov.clip_index < self.prebaked_clips.len()
        });

        match &self.playback {
            ActivePlayback::Rest => {
                for mi in 0..morph_count {
                    self.morph_weights[mi] = self.morph_overrides[mi].unwrap_or(0.0);
                }
                if !has_active_overlay {
                    self.local_frames.clone_from_slice(&self.rest_local_frames);
                    return;
                }
                self.blend_trans_a
                    .copy_from_slice(&self.rest_local_translations);
                self.blend_quats_a.copy_from_slice(&self.rest_local_quats);
            }
            ActivePlayback::Playing { state, clip_index } => {
                let ci = *clip_index;
                if let Some(clip) = self.prebaked_clips.get(ci) {
                    sample_clip_quat_into(
                        clip,
                        &self.clip_key_morphs[ci],
                        state.time_sec,
                        state.looping,
                        &mut self.blend_trans_a,
                        &mut self.blend_quats_a,
                        &mut self.morph_weights_a,
                    );
                    for mi in 0..morph_count {
                        self.morph_weights[mi] =
                            self.morph_overrides[mi].unwrap_or(self.morph_weights_a[mi]);
                    }
                } else {
                    self.blend_trans_a
                        .copy_from_slice(&self.rest_local_translations);
                    self.blend_quats_a.copy_from_slice(&self.rest_local_quats);
                    for mi in 0..morph_count {
                        self.morph_weights[mi] = self.morph_overrides[mi].unwrap_or(0.0);
                    }
                }
            }
            ActivePlayback::Crossfading {
                state: cf,
                from_clip_index,
                to_clip_index,
            } => {
                let u = if cf.duration_sec > 0.0 {
                    (f64::from(cf.elapsed_sec) / f64::from(cf.duration_sec)).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                // Smooth C¹ cosine blend curve.
                let alpha = 0.5 - 0.5 * (PI * u).cos();

                if let Some(from_ci) = *from_clip_index
                    && let Some(clip) = self.prebaked_clips.get(from_ci)
                {
                    sample_clip_quat_into(
                        clip,
                        &self.clip_key_morphs[from_ci],
                        cf.from.time_sec,
                        cf.from.looping,
                        &mut self.blend_trans_a,
                        &mut self.blend_quats_a,
                        &mut self.morph_weights_a,
                    );
                } else {
                    self.blend_trans_a
                        .copy_from_slice(&self.rest_local_translations);
                    self.blend_quats_a.copy_from_slice(&self.rest_local_quats);
                    self.morph_weights_a.fill(0.0);
                }

                if let Some(to_ci) = *to_clip_index
                    && let Some(clip) = self.prebaked_clips.get(to_ci)
                {
                    sample_clip_quat_into(
                        clip,
                        &self.clip_key_morphs[to_ci],
                        cf.to.time_sec,
                        cf.to.looping,
                        &mut self.blend_trans_b,
                        &mut self.blend_quats_b,
                        &mut self.morph_weights_b,
                    );
                } else {
                    self.blend_trans_b
                        .copy_from_slice(&self.rest_local_translations);
                    self.blend_quats_b.copy_from_slice(&self.rest_local_quats);
                    self.morph_weights_b.fill(0.0);
                }

                if alpha >= 1.0 {
                    self.blend_trans_a.copy_from_slice(&self.blend_trans_b);
                    self.blend_quats_a.copy_from_slice(&self.blend_quats_b);
                } else if alpha > 0.0 {
                    let one_minus = 1.0 - alpha;
                    for i in 0..bone_count {
                        let ta = self.blend_trans_a[i];
                        let tb = self.blend_trans_b[i];
                        self.blend_trans_a[i] = [
                            one_minus * ta[0] + alpha * tb[0],
                            one_minus * ta[1] + alpha * tb[1],
                            one_minus * ta[2] + alpha * tb[2],
                        ];
                        self.blend_quats_a[i] = quat_slerp_unit_f64(
                            self.blend_quats_a[i],
                            self.blend_quats_b[i],
                            alpha,
                        );
                    }
                }
                let one_minus = 1.0 - alpha;
                for mi in 0..morph_count {
                    let blended = (one_minus * f64::from(self.morph_weights_a[mi])
                        + alpha * f64::from(self.morph_weights_b[mi]))
                        as f32;
                    self.morph_weights[mi] = self.morph_overrides[mi].unwrap_or(blended);
                }
            }
            ActivePlayback::BlendSpace2D(bs) => {
                let space_index = bs.space_index;
                let coords = bs.coords;
                let phase = bs.phase;
                let looping = bs.looping;

                if let Some(space) = self.blend_spaces.get_mut(space_index) {
                    compute_blend_space_weights(&space.samples, coords, &mut space.weights);
                    let sample_count = space.samples.len();
                    let mut acc_weight = 0.0_f64;
                    self.morph_weights_b.fill(0.0);

                    for s_idx in 0..sample_count {
                        let (clip_index, first_time, duration, w) = {
                            let s = &self.blend_spaces[space_index].samples[s_idx];
                            let w = self.blend_spaces[space_index].weights[s_idx];
                            (s.clip_index, s.first_time, s.duration, w)
                        };
                        if w <= 1e-5 {
                            continue;
                        }
                        let sample_t = (first_time + phase * duration) as f32;

                        if acc_weight == 0.0 {
                            sample_clip_quat_into(
                                &self.prebaked_clips[clip_index],
                                &self.clip_key_morphs[clip_index],
                                sample_t,
                                looping,
                                &mut self.blend_trans_a,
                                &mut self.blend_quats_a,
                                &mut self.morph_weights_b,
                            );
                            acc_weight = w;
                        } else {
                            sample_clip_quat_into(
                                &self.prebaked_clips[clip_index],
                                &self.clip_key_morphs[clip_index],
                                sample_t,
                                looping,
                                &mut self.blend_trans_b,
                                &mut self.blend_quats_b,
                                &mut self.morph_weights_a,
                            );
                            let next_weight = acc_weight + w;
                            let alpha = (w / next_weight).clamp(0.0, 1.0);
                            if alpha >= 1.0 {
                                self.blend_trans_a.copy_from_slice(&self.blend_trans_b);
                                self.blend_quats_a.copy_from_slice(&self.blend_quats_b);
                            } else if alpha > 0.0 {
                                let one_minus = 1.0 - alpha;
                                for i in 0..bone_count {
                                    let ta = self.blend_trans_a[i];
                                    let tb = self.blend_trans_b[i];
                                    self.blend_trans_a[i] = [
                                        one_minus * ta[0] + alpha * tb[0],
                                        one_minus * ta[1] + alpha * tb[1],
                                        one_minus * ta[2] + alpha * tb[2],
                                    ];
                                    self.blend_quats_a[i] = quat_slerp_unit_f64(
                                        self.blend_quats_a[i],
                                        self.blend_quats_b[i],
                                        alpha,
                                    );
                                }
                            }
                            let one_minus = 1.0 - alpha;
                            for mi in 0..morph_count {
                                self.morph_weights_b[mi] = (one_minus
                                    * f64::from(self.morph_weights_b[mi])
                                    + alpha * f64::from(self.morph_weights_a[mi]))
                                    as f32;
                            }
                            acc_weight = next_weight;
                        }
                    }

                    if acc_weight == 0.0 {
                        self.blend_trans_a
                            .copy_from_slice(&self.rest_local_translations);
                        self.blend_quats_a.copy_from_slice(&self.rest_local_quats);
                        self.morph_weights_b.fill(0.0);
                    }
                    for mi in 0..morph_count {
                        self.morph_weights[mi] =
                            self.morph_overrides[mi].unwrap_or(self.morph_weights_b[mi]);
                    }
                } else {
                    self.blend_trans_a
                        .copy_from_slice(&self.rest_local_translations);
                    self.blend_quats_a.copy_from_slice(&self.rest_local_quats);
                    for mi in 0..morph_count {
                        self.morph_weights[mi] = self.morph_overrides[mi].unwrap_or(0.0);
                    }
                }
            }
        }

        // Apply optional masked upper-body / partial-skeleton overlay directly in quaternion space,
        // touching only the masked bone indices with zero heap allocations.
        if has_active_overlay && let Some(ov) = &self.overlay {
            let weight = f64::from(ov.weight.clamp(0.0, 1.0));
            apply_overlay_clip_quat(
                &self.prebaked_clips[ov.clip_index],
                ov.time_sec,
                ov.looping,
                weight,
                &self.overlay_bone_indices,
                &mut self.blend_trans_a,
                &mut self.blend_quats_a,
            );
        }

        self.write_local_frames_from_blend_a();
    }

    fn step_spring_chains(&mut self, dt_sec: f32) {
        let bone_count = self.skin.bones.len();
        let total_dt = f64::from(dt_sec);
        if total_dt <= 0.0 || !total_dt.is_finite() {
            return;
        }
        // Deterministically substep with dt <= 1/60s (strictly <= 0.05s) for unconditional stability.
        const MAX_SUBSTEP: f64 = 1.0 / 60.0;
        let steps = (total_dt / MAX_SUBSTEP).ceil().clamp(1.0, 240.0) as usize;
        let h = (total_dt / steps as f64).min(0.05);

        // Preserve un-sprung animated local transforms only when multiple substeps are needed.
        if steps > 1 {
            if self.spring_base_local_frames.len() != bone_count {
                self.spring_base_local_frames = self.local_frames.clone();
            } else {
                self.spring_base_local_frames
                    .clone_from_slice(&self.local_frames);
            }
        }

        for step in 0..steps {
            if step > 0 {
                self.local_frames
                    .clone_from_slice(&self.spring_base_local_frames);
            }
            for i in 0..bone_count {
                self.world_frames[i] = match self.skin.bones[i].parent {
                    Some(p) => {
                        compose_frame_f64(&self.world_frames[p as usize], &self.local_frames[i])
                    }
                    None => self.local_frames[i].clone(),
                };
            }

            let chain_count = self.spring_chains.len();
            for chain_idx in 0..chain_count {
                let stiffness = f64::from(self.spring_chains[chain_idx].config.stiffness);
                let damping = f64::from(self.spring_chains[chain_idx].config.damping);
                let gravity = self.spring_chains[chain_idx].config.gravity.map(f64::from);
                let wind = self.spring_chains[chain_idx].config.wind.map(f64::from);
                let max_angle_rad = f64::from(self.spring_chains[chain_idx].config.max_angle_rad);
                let damp_factor = (1.0 - damping).clamp(0.0, 1.0).powf(h * 60.0);
                let inv_denom = 1.0 / (1.0 + stiffness * h * h);

                let sb_count = self.spring_chains[chain_idx].bones.len();
                for sb_idx in 0..sb_count {
                    let (bone_idx, rest_tip_local, bone_length) = {
                        let sb = &self.spring_chains[chain_idx].bones[sb_idx];
                        (sb.bone_index, sb.rest_tip_local, sb.bone_length)
                    };

                    let target_rot = self.world_frames[bone_idx]
                        .rotation
                        .map(|row| row.map(f64::from));
                    let head = self.world_frames[bone_idx].translation.map(f64::from);
                    let target_offset = mat3_vec_f64(target_rot, rest_tip_local);
                    let target_tip = [
                        head[0] + target_offset[0],
                        head[1] + target_offset[1],
                        head[2] + target_offset[2],
                    ];
                    let target_dir = vec3_normalize_f64(target_offset).unwrap_or([0.0, 0.0, 1.0]);

                    let dir = {
                        let state = &mut self.spring_chains[chain_idx].bones[sb_idx];
                        let vel = if state.prev_dt > 1e-9 {
                            [
                                (state.current_tip[0] - state.prev_tip[0]) / state.prev_dt,
                                (state.current_tip[1] - state.prev_tip[1]) / state.prev_dt,
                                (state.current_tip[2] - state.prev_tip[2]) / state.prev_dt,
                            ]
                        } else {
                            [0.0; 3]
                        };
                        let next_vel = [
                            (vel[0] * damp_factor
                                + (stiffness * (target_tip[0] - state.current_tip[0])
                                    + gravity[0]
                                    + wind[0])
                                    * h)
                                * inv_denom,
                            (vel[1] * damp_factor
                                + (stiffness * (target_tip[1] - state.current_tip[1])
                                    + gravity[1]
                                    + wind[1])
                                    * h)
                                * inv_denom,
                            (vel[2] * damp_factor
                                + (stiffness * (target_tip[2] - state.current_tip[2])
                                    + gravity[2]
                                    + wind[2])
                                    * h)
                                * inv_denom,
                        ];
                        let proposed_tip = [
                            state.current_tip[0] + next_vel[0] * h,
                            state.current_tip[1] + next_vel[1] * h,
                            state.current_tip[2] + next_vel[2] * h,
                        ];
                        let raw_dir = [
                            proposed_tip[0] - head[0],
                            proposed_tip[1] - head[1],
                            proposed_tip[2] - head[2],
                        ];
                        let mut dir = vec3_normalize_f64(raw_dir).unwrap_or(target_dir);
                        let cos_ang = dot(target_dir, dir).clamp(-1.0, 1.0);
                        let ang = cos_ang.acos();
                        if ang > max_angle_rad {
                            let perp = [
                                dir[0] - target_dir[0] * cos_ang,
                                dir[1] - target_dir[1] * cos_ang,
                                dir[2] - target_dir[2] * cos_ang,
                            ];
                            let perp_unit = vec3_normalize_f64(perp)
                                .unwrap_or_else(|| orthogonal_unit_f64(target_dir));
                            let (s, c) = max_angle_rad.sin_cos();
                            dir = vec3_normalize_f64([
                                target_dir[0] * c + perp_unit[0] * s,
                                target_dir[1] * c + perp_unit[1] * s,
                                target_dir[2] * c + perp_unit[2] * s,
                            ])
                            .unwrap_or(target_dir);
                        }
                        let constrained_tip = [
                            head[0] + dir[0] * bone_length,
                            head[1] + dir[1] * bone_length,
                            head[2] + dir[2] * bone_length,
                        ];
                        state.prev_tip = state.current_tip;
                        state.current_tip = constrained_tip;
                        state.prev_dt = h;
                        dir
                    };

                    let q_swing = quat_from_unit_vectors_f64(target_dir, dir);
                    let r_swing = mat3_from_unit_quat_f64(q_swing);
                    let new_world_rot = mul_mat3_f64(r_swing, target_rot);
                    let new_local_rot = match self.skin.bones[bone_idx].parent {
                        Some(p) => {
                            let r_parent = self.world_frames[p as usize]
                                .rotation
                                .map(|row| row.map(f64::from));
                            mul_mat3_f64(transpose_mat3_f64(r_parent), new_world_rot)
                        }
                        None => new_world_rot,
                    };
                    self.local_frames[bone_idx].rotation =
                        new_local_rot.map(|row| row.map(|v| v as f32));
                    self.world_frames[bone_idx].rotation =
                        new_world_rot.map(|row| row.map(|v| v as f32));

                    // Propagate cleanly only to strict descendants of `bone_idx`.
                    self.propagate_descendants_world_frames(bone_idx);
                }
            }
        }
    }

    #[inline]
    fn propagate_subtree_world_frames(&mut self, root_idx: usize) {
        let len = self.bone_subtree[root_idx].len();
        for pos in 0..len {
            let j = self.bone_subtree[root_idx][pos];
            self.world_frames[j] = match self.skin.bones[j].parent {
                Some(p) => compose_frame_f64(&self.world_frames[p as usize], &self.local_frames[j]),
                None => self.local_frames[j].clone(),
            };
        }
    }

    #[inline]
    fn propagate_descendants_world_frames(&mut self, root_idx: usize) {
        let len = self.bone_descendants[root_idx].len();
        for pos in 0..len {
            let j = self.bone_descendants[root_idx][pos];
            if let Some(p) = self.skin.bones[j].parent {
                self.world_frames[j] =
                    compose_frame_f64(&self.world_frames[p as usize], &self.local_frames[j]);
            }
        }
    }

    #[inline]
    fn recompute_outputs_from_world(&mut self) {
        let bone_count = self.skin.bones.len();
        for i in 0..bone_count {
            self.skin_matrices[i] = mul_frame_ibm(
                &self.world_frames[i],
                &self.skin.bones[i].inverse_bind_matrix,
                self.ibm_is_affine[i],
            );
        }

        for (dst, cap) in self
            .ragdoll_world
            .iter_mut()
            .zip(&self.skin.ragdoll_capsules)
        {
            let m = &self.skin_matrices[cap.bone_index as usize];
            dst.start = transform_point_mat4(m, cap.start);
            dst.end = transform_point_mat4(m, cap.end);
        }
    }

    fn recompute_world_and_outputs(&mut self) {
        let bone_count = self.skin.bones.len();
        for i in 0..bone_count {
            let world = match self.skin.bones[i].parent {
                Some(p) => compose_frame_f64(&self.world_frames[p as usize], &self.local_frames[i]),
                None => self.local_frames[i].clone(),
            };
            self.skin_matrices[i] = mul_frame_ibm(
                &world,
                &self.skin.bones[i].inverse_bind_matrix,
                self.ibm_is_affine[i],
            );
            self.world_frames[i] = world;
        }

        for (dst, cap) in self
            .ragdoll_world
            .iter_mut()
            .zip(&self.skin.ragdoll_capsules)
        {
            let m = &self.skin_matrices[cap.bone_index as usize];
            dst.start = transform_point_mat4(m, cap.start);
            dst.end = transform_point_mat4(m, cap.end);
        }
    }

    fn refresh_subtree_and_outputs(&mut self, root_idx: usize) {
        let len = self.bone_subtree[root_idx].len();
        for pos in 0..len {
            let i = self.bone_subtree[root_idx][pos];
            let world = match self.skin.bones[i].parent {
                Some(p) => compose_frame_f64(&self.world_frames[p as usize], &self.local_frames[i]),
                None => self.local_frames[i].clone(),
            };
            self.skin_matrices[i] = mul_frame_ibm(
                &world,
                &self.skin.bones[i].inverse_bind_matrix,
                self.ibm_is_affine[i],
            );
            self.world_frames[i] = world;

            let cap_len = self.bone_ragdoll_capsules[i].len();
            for cap_pos in 0..cap_len {
                let ci = self.bone_ragdoll_capsules[i][cap_pos];
                let cap = &self.skin.ragdoll_capsules[ci];
                let m = &self.skin_matrices[i];
                self.ragdoll_world[ci].start = transform_point_mat4(m, cap.start);
                self.ragdoll_world[ci].end = transform_point_mat4(m, cap.end);
            }
        }
    }

    fn refresh_dirty_roots_and_outputs(&mut self, roots: &mut [usize]) {
        roots.sort_unstable();
        let mut done = [0u64; 4];
        for &r in roots.iter() {
            if (done[r >> 6] & (1u64 << (r & 63))) != 0 {
                continue;
            }
            let len = self.bone_subtree[r].len();
            for pos in 0..len {
                let i = self.bone_subtree[r][pos];
                done[i >> 6] |= 1u64 << (i & 63);
                let world = match self.skin.bones[i].parent {
                    Some(p) => {
                        compose_frame_f64(&self.world_frames[p as usize], &self.local_frames[i])
                    }
                    None => self.local_frames[i].clone(),
                };
                self.skin_matrices[i] = mul_frame_ibm(
                    &world,
                    &self.skin.bones[i].inverse_bind_matrix,
                    self.ibm_is_affine[i],
                );
                self.world_frames[i] = world;

                let cap_len = self.bone_ragdoll_capsules[i].len();
                for cap_pos in 0..cap_len {
                    let ci = self.bone_ragdoll_capsules[i][cap_pos];
                    let cap = &self.skin.ragdoll_capsules[ci];
                    let m = &self.skin_matrices[i];
                    self.ragdoll_world[ci].start = transform_point_mat4(m, cap.start);
                    self.ragdoll_world[ci].end = transform_point_mat4(m, cap.end);
                }
            }
        }
    }

    /// Runs exact analytic [`solve_two_bone_ik`] on the 3-bone chain
    /// `(root_bone -> mid_bone -> end_bone)`, updates `root_bone` and `mid_bone` rotations,
    /// propagates cleanly to `end_bone` and all descendants, and refreshes `skin_matrices`
    /// and `ragdoll_world` capsules in-place with zero heap allocations.
    pub fn apply_two_bone_ik(
        &mut self,
        root_bone: &str,
        mid_bone: &str,
        end_bone: &str,
        target_world: [f32; 3],
        pole_dir: [f32; 3],
    ) -> Result<TwoBoneIkResult, ModelError> {
        let &root_idx = self
            .bone_index_by_name
            .get(root_bone)
            .ok_or_else(|| invalid(format!("unknown IK root bone '{root_bone}'")))?;
        let &mid_idx = self
            .bone_index_by_name
            .get(mid_bone)
            .ok_or_else(|| invalid(format!("unknown IK mid bone '{mid_bone}'")))?;
        let &end_idx = self
            .bone_index_by_name
            .get(end_bone)
            .ok_or_else(|| invalid(format!("unknown IK end bone '{end_bone}'")))?;

        if self.skin.bones[mid_idx].parent != Some(root_idx as u32)
            || self.skin.bones[end_idx].parent != Some(mid_idx as u32)
        {
            return Err(invalid(format!(
                "apply_two_bone_ik requires direct parent-child chain '{root_bone}' -> '{mid_bone}' -> '{end_bone}'"
            )));
        }

        let root_pos = self.world_frames[root_idx].translation;
        let mid_pos = self.world_frames[mid_idx].translation;
        let end_pos = self.world_frames[end_idx].translation;

        let solved = solve_two_bone_ik(root_pos, mid_pos, end_pos, target_world, pole_dir)?;

        let r_root_old = self.world_frames[root_idx]
            .rotation
            .map(|row| row.map(f64::from));
        let r_mid_old = self.world_frames[mid_idx]
            .rotation
            .map(|row| row.map(f64::from));
        let r_du = mat3_from_quat_f64(solved.upper_rotation.map(f64::from));
        let r_dl = mat3_from_quat_f64(solved.lower_rotation.map(f64::from));

        let r_root_new = mul_mat3_f64(r_du, r_root_old);
        let r_mid_new = mul_mat3_f64(r_dl, r_mid_old);

        let l_root_rot = match self.skin.bones[root_idx].parent {
            Some(p) => {
                let r_parent = self.world_frames[p as usize]
                    .rotation
                    .map(|row| row.map(f64::from));
                mul_mat3_f64(transpose_mat3_f64(r_parent), r_root_new)
            }
            None => r_root_new,
        };
        let l_mid_rot = mul_mat3_f64(transpose_mat3_f64(r_root_new), r_mid_new);

        // Sanity-check right-handed orthonormality before committing.
        if dot(l_root_rot[0], cross(l_root_rot[1], l_root_rot[2])) < 0.999
            || dot(l_mid_rot[0], cross(l_mid_rot[1], l_mid_rot[2])) < 0.999
        {
            return Err(invalid("IK produced non-orthonormal bone rotation"));
        }

        self.local_frames[root_idx].rotation = l_root_rot.map(|row| row.map(|v| v as f32));
        self.local_frames[mid_idx].rotation = l_mid_rot.map(|row| row.map(|v| v as f32));

        // Propagate cleanly only to `root_idx`'s subtree (e.g. leg_l -> shin_l -> foot_l).
        self.refresh_subtree_and_outputs(root_idx);
        Ok(solved)
    }

    /// Aims the character's `neck`, `head`, and optional `eye_l`/`eye_r` bones toward
    /// `target_world` within anatomical yaw/pitch/eye limits, refreshing `world_frames`,
    /// `skin_matrices`, and `ragdoll_world` capsules in-place with zero heap allocations.
    pub fn apply_look_at(
        &mut self,
        target_world: [f32; 3],
        config: &LookAtConfig,
    ) -> Result<LookAtResult, ModelError> {
        if target_world.iter().any(|v| !v.is_finite()) {
            return Err(invalid("apply_look_at target_world must be finite"));
        }
        let fwd_local = validate_look_at_config(config)?;

        let [neck_idx, head_idx, eye_l_idx, eye_r_idx] = self.look_at_bones;

        let anchor_idx = head_idx.or(neck_idx).ok_or_else(|| {
            invalid("apply_look_at requires at least a 'head' or 'neck' bone in skeleton")
        })?;

        let weight = f64::from(config.weight);
        if weight <= 0.0 {
            return Ok(LookAtResult {
                applied_yaw_rad: 0.0,
                applied_pitch_rad: 0.0,
                clamped: false,
                bones_affected: 0,
            });
        }

        let target_w = target_world.map(f64::from);
        let anchor_pos = self.world_frames[anchor_idx].translation.map(f64::from);
        let to_target_w = [
            target_w[0] - anchor_pos[0],
            target_w[1] - anchor_pos[1],
            target_w[2] - anchor_pos[2],
        ];
        let Some(target_dir_w) = vec3_normalize_f64(to_target_w) else {
            return Ok(LookAtResult {
                applied_yaw_rad: 0.0,
                applied_pitch_rad: 0.0,
                clamped: false,
                bones_affected: 0,
            });
        };

        // Construct an exact right-handed local heading basis (right, fwd, up) with world Z-up.
        let up_hint = if fwd_local[2].abs() < 0.95 {
            [0.0, 0.0, 1.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let right_local = vec3_normalize_f64(cross(fwd_local, up_hint)).unwrap_or([1.0, 0.0, 0.0]);
        let up_local = vec3_normalize_f64(cross(right_local, fwd_local)).unwrap_or([0.0, 0.0, 1.0]);

        let r_ref = self.world_frames[anchor_idx]
            .rotation
            .map(|row| row.map(f64::from));
        let dir_ref = mat3_vec_f64(transpose_mat3_f64(r_ref), target_dir_w);

        let x = dot(dir_ref, right_local);
        let y = dot(dir_ref, fwd_local);
        let z = dot(dir_ref, up_local);
        let horiz = (x * x + y * y).sqrt();

        let raw_yaw = x.atan2(y);
        let raw_pitch = z.atan2(horiz);

        let max_yaw = f64::from(config.max_yaw_rad);
        let max_pitch = f64::from(config.max_pitch_rad);
        let clamped_yaw = raw_yaw.clamp(-max_yaw, max_yaw);
        let clamped_pitch = raw_pitch.clamp(-max_pitch, max_pitch);
        let mut clamped =
            (raw_yaw - clamped_yaw).abs() > 1e-9 || (raw_pitch - clamped_pitch).abs() > 1e-9;

        let (eff_neck_share, eff_head_share) = match (neck_idx, head_idx) {
            (Some(_), Some(_)) => {
                let sum = f64::from(config.neck_share) + f64::from(config.head_share);
                if sum > 1.0 {
                    (
                        f64::from(config.neck_share) / sum,
                        f64::from(config.head_share) / sum,
                    )
                } else {
                    (f64::from(config.neck_share), f64::from(config.head_share))
                }
            }
            (Some(_), None) => (
                (f64::from(config.neck_share) + f64::from(config.head_share)).clamp(0.0, 1.0),
                0.0,
            ),
            (None, Some(_)) => (
                0.0,
                (f64::from(config.neck_share) + f64::from(config.head_share)).clamp(0.0, 1.0),
            ),
            (None, None) => (0.0, 0.0),
        };

        let neck_yaw = clamped_yaw * weight * eff_neck_share;
        let neck_pitch = clamped_pitch * weight * eff_neck_share;
        let head_yaw = clamped_yaw * weight * eff_head_share;
        let head_pitch = clamped_pitch * weight * eff_head_share;
        let total_yaw = neck_yaw + head_yaw;
        let total_pitch = neck_pitch + head_pitch;

        let up_w = vec3_normalize_f64(mat3_vec_f64(r_ref, up_local)).unwrap_or([0.0, 0.0, 1.0]);
        let right_w =
            vec3_normalize_f64(mat3_vec_f64(r_ref, right_local)).unwrap_or([1.0, 0.0, 0.0]);

        // Snapshot head's original world rotation before rotating neck so neck+head compose
        // without gimbal drift.
        let r_head_orig_w =
            head_idx.map(|hi| self.world_frames[hi].rotation.map(|row| row.map(f64::from)));

        let mut bones_affected = 0usize;
        let mut dirty_roots = [0usize; 4];
        let mut dirty_count = 0usize;

        if let Some(ni) = neck_idx
            && eff_neck_share > 0.0
        {
            let q_delta_w = quat_mul_f64(
                quat_from_axis_angle_f64(up_w, -neck_yaw),
                quat_from_axis_angle_f64(right_w, neck_pitch),
            );
            let r_delta_w = mat3_from_unit_quat_f64(q_delta_w);
            let r_neck_old_w = self.world_frames[ni].rotation.map(|row| row.map(f64::from));
            let r_neck_new_w = mul_mat3_f64(r_delta_w, r_neck_old_w);
            let r_neck_local = match self.skin.bones[ni].parent {
                Some(p) => {
                    let r_parent = self.world_frames[p as usize]
                        .rotation
                        .map(|row| row.map(f64::from));
                    mul_mat3_f64(transpose_mat3_f64(r_parent), r_neck_new_w)
                }
                None => r_neck_new_w,
            };
            self.local_frames[ni].rotation = r_neck_local.map(|row| row.map(|v| v as f32));
            self.propagate_subtree_world_frames(ni);
            dirty_roots[dirty_count] = ni;
            dirty_count += 1;
            bones_affected += 1;
        }

        if let Some(hi) = head_idx
            && eff_head_share > 0.0
        {
            let q_total_w = quat_mul_f64(
                quat_from_axis_angle_f64(up_w, -total_yaw),
                quat_from_axis_angle_f64(right_w, total_pitch),
            );
            let r_total_w = mat3_from_unit_quat_f64(q_total_w);
            let r_head_old_w = r_head_orig_w
                .unwrap_or_else(|| self.world_frames[hi].rotation.map(|row| row.map(f64::from)));
            let r_head_new_w = mul_mat3_f64(r_total_w, r_head_old_w);
            let r_head_local = match self.skin.bones[hi].parent {
                Some(p) => {
                    let r_parent = self.world_frames[p as usize]
                        .rotation
                        .map(|row| row.map(f64::from));
                    mul_mat3_f64(transpose_mat3_f64(r_parent), r_head_new_w)
                }
                None => r_head_new_w,
            };
            self.local_frames[hi].rotation = r_head_local.map(|row| row.map(|v| v as f32));
            self.propagate_subtree_world_frames(hi);
            dirty_roots[dirty_count] = hi;
            dirty_count += 1;
            bones_affected += 1;
        }

        // Aim optional eye_l and eye_r bones toward the remaining angle to target_world.
        let eye_eff = weight * f64::from(config.eye_share);
        let max_eye = f64::from(config.max_eye_angle_rad);
        if eye_eff > 0.0 {
            for eye_opt in [eye_l_idx, eye_r_idx] {
                let Some(ei) = eye_opt else { continue };
                let eye_pos = self.world_frames[ei].translation.map(f64::from);
                let eye_to_target_raw = [
                    target_w[0] - eye_pos[0],
                    target_w[1] - eye_pos[1],
                    target_w[2] - eye_pos[2],
                ];
                let Some(eye_to_target) = vec3_normalize_f64(eye_to_target_raw) else {
                    continue;
                };
                let r_eye_w = self.world_frames[ei].rotation.map(|row| row.map(f64::from));
                let eye_fwd_w =
                    vec3_normalize_f64(mat3_vec_f64(r_eye_w, fwd_local)).unwrap_or(fwd_local);

                let cos_ang = dot(eye_fwd_w, eye_to_target).clamp(-1.0, 1.0);
                let ang = cos_ang.acos();
                let desired_eye_ang = ang * eye_eff;
                let applied_eye_ang = if desired_eye_ang > max_eye {
                    clamped = true;
                    max_eye
                } else {
                    desired_eye_ang
                };

                if applied_eye_ang > 1e-7 {
                    let axis = vec3_normalize_f64(cross(eye_fwd_w, eye_to_target))
                        .unwrap_or_else(|| orthogonal_unit_f64(eye_fwd_w));
                    let r_eye_delta_w =
                        mat3_from_unit_quat_f64(quat_from_axis_angle_f64(axis, applied_eye_ang));
                    let r_eye_new_w = mul_mat3_f64(r_eye_delta_w, r_eye_w);
                    let r_eye_local = match self.skin.bones[ei].parent {
                        Some(p) => {
                            let r_parent = self.world_frames[p as usize]
                                .rotation
                                .map(|row| row.map(f64::from));
                            mul_mat3_f64(transpose_mat3_f64(r_parent), r_eye_new_w)
                        }
                        None => r_eye_new_w,
                    };
                    self.local_frames[ei].rotation = r_eye_local.map(|row| row.map(|v| v as f32));
                    dirty_roots[dirty_count] = ei;
                    dirty_count += 1;
                }
                bones_affected += 1;
            }
        }

        if dirty_count > 0 {
            self.refresh_dirty_roots_and_outputs(&mut dirty_roots[..dirty_count]);
        }
        Ok(LookAtResult {
            applied_yaw_rad: total_yaw as f32,
            applied_pitch_rad: total_pitch as f32,
            clamped,
            bones_affected,
        })
    }

    /// GPU-ready column-major 4×4 skinning matrices (`W_i * IBM_i`) aligned 1:1 with `skin.bones`.
    pub fn skin_matrices(&self) -> &[[f32; 16]] {
        &self.skin_matrices
    }

    /// Current morph target weights aligned 1:1 with `skin.morph_targets`.
    pub fn morph_weights(&self) -> &[f32] {
        &self.morph_weights
    }

    /// Current world-space column-major 4×4 transform of `bone_name`.
    pub fn bone_world_matrix(&self, bone_name: &str) -> Option<[f32; 16]> {
        let &idx = self.bone_index_by_name.get(bone_name)?;
        Some(frame_to_col_major_mat4(&self.world_frames[idx]))
    }

    /// Current world-space column-major 4×4 transform of `socket_name`
    /// (`world_matrix(bone) * local_socket_transform`), zero allocations.
    pub fn socket_world_matrix(&self, socket_name: &str) -> Option<[f32; 16]> {
        let &si = self.socket_index_by_name.get(socket_name)?;
        let bone_idx = self.skin.sockets[si].bone_index as usize;
        let composed =
            compose_frame_f64(&self.world_frames[bone_idx], &self.socket_local_frames[si]);
        Some(frame_to_col_major_mat4(&composed))
    }

    /// World-space ragdoll/hitbox capsules aligned 1:1 with `skin.ragdoll_capsules`.
    pub fn ragdoll_world_capsules(&self) -> &[WorldCapsule] {
        &self.ragdoll_world
    }

    /// Underlying [`PackSkin`] asset owned by this animator.
    pub fn pack_skin(&self) -> &PackSkin {
        &self.skin
    }

    /// Name of the active clip (or the target clip while crossfading), or `None` at rest or
    /// when a 2D blendspace is active.
    pub fn active_clip(&self) -> Option<&str> {
        match &self.playback {
            ActivePlayback::Rest | ActivePlayback::BlendSpace2D(_) => None,
            ActivePlayback::Playing { state, .. } => Some(state.clip_name.as_str()),
            ActivePlayback::Crossfading { state, .. } => Some(state.to.clip_name.as_str()),
        }
    }

    /// Returns `true` while a smooth crossfade transition is in progress.
    pub fn is_crossfading(&self) -> bool {
        matches!(self.playback, ActivePlayback::Crossfading { .. })
    }

    /// Active playback state when playing a single clip (not rest or crossfading).
    pub fn playback_state(&self) -> Option<&PlaybackState> {
        match &self.playback {
            ActivePlayback::Playing { state, .. } => Some(state),
            _ => None,
        }
    }

    /// Active crossfade state while crossfading.
    pub fn crossfade_state(&self) -> Option<&CrossfadeState> {
        match &self.playback {
            ActivePlayback::Crossfading { state, .. } => Some(state),
            _ => None,
        }
    }
}

fn frames_nearly_equal(a: &Frame, b: &Frame) -> bool {
    let dt = [
        f64::from(a.translation[0] - b.translation[0]),
        f64::from(a.translation[1] - b.translation[1]),
        f64::from(a.translation[2] - b.translation[2]),
    ];
    if vec3_norm_f64(dt) > 1e-3 {
        return false;
    }
    let qa = quat_from_mat3_f64(a.rotation.map(|row| row.map(f64::from)));
    let qb = quat_from_mat3_f64(b.rotation.map(|row| row.map(f64::from)));
    let d = (qa[0] * qb[0] + qa[1] * qb[1] + qa[2] * qb[2] + qa[3] * qb[3]).abs();
    d >= 0.9999
}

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
    validate_spring_chain_config(config)?;

    let bone_count = skin.bones.len();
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

    let pack_skin = PackSkin {
        bones: pack_bones,
        joints: Vec::new(),
        weights: Vec::new(),
        morph_targets: Vec::new(),
        clips: vec![clip.clone()],
        ragdoll_capsules: Vec::new(),
        sockets: Vec::new(),
    };

    let mut anim = CharacterAnimator::from_pack_skin(pack_skin)?;
    anim.add_spring_chain(config.clone())?;
    let spring_bone_set: BTreeSet<usize> = anim.spring_chains[0]
        .bones
        .iter()
        .map(|sb| sb.bone_index)
        .collect();

    anim.play_clip(&clip.name, true)?;
    if let ActivePlayback::Playing { ref mut state, .. } = anim.playback {
        state.time_sec = clip.keys[0].time;
    }
    anim.reset_spring_chains();

    let cycles = warmup_cycles.max(1);
    let key_count = clip.keys.len();

    if key_count == 1 {
        // Settle static single-key pose under gravity/wind.
        for _ in 0..cycles {
            for _ in 0..60 {
                anim.tick(1.0 / 60.0);
            }
        }
        let mut local_transforms = Vec::with_capacity(bone_count);
        for bi in 0..bone_count {
            let f = if spring_bone_set.contains(&bi) {
                anim.local_frames[bi].clone()
            } else {
                clip.keys[0]
                    .pose
                    .local_transforms
                    .get(bi)
                    .unwrap_or(&skin.bones[bi].rest_local)
                    .clone()
            };
            validate_frame(&f)?;
            local_transforms.push(f);
        }
        return Ok(Clip {
            name: clip.name.clone(),
            keys: vec![PoseKey {
                time: clip.keys[0].time,
                pose: Pose {
                    local_transforms,
                    morph_weights: clip.keys[0].pose.morph_weights.clone(),
                },
            }],
        });
    }

    // Warm up over `cycles` full loops so periodic secondary motion reaches steady state.
    for _ in 0..cycles {
        for k in 1..key_count {
            let dt = clip.keys[k].time - clip.keys[k - 1].time;
            anim.tick(dt);
        }
    }

    // Record the final loop's bone frames at each keyframe time.
    let mut recorded: Vec<Vec<Frame>> = Vec::with_capacity(key_count);
    recorded.push(anim.local_frames.clone());
    for k in 1..key_count {
        let dt = clip.keys[k].time - clip.keys[k - 1].time;
        anim.tick(dt);
        recorded.push(anim.local_frames.clone());
    }

    // Check whether the source clip loops cleanly (key 0 matches key N-1).
    let clip_loops = (0..bone_count).all(|bi| {
        let f0 = clip.keys[0]
            .pose
            .local_transforms
            .get(bi)
            .unwrap_or(&skin.bones[bi].rest_local);
        let f1 = clip.keys[key_count - 1]
            .pose
            .local_transforms
            .get(bi)
            .unwrap_or(&skin.bones[bi].rest_local);
        frames_nearly_equal(f0, f1)
    });

    if clip_loops {
        let first_t = f64::from(clip.keys[0].time);
        let duration = f64::from(clip.keys[key_count - 1].time) - first_t;
        if duration > 0.0 {
            for &bi in &spring_bone_set {
                let q_start =
                    quat_from_mat3_f64(recorded[0][bi].rotation.map(|row| row.map(f64::from)));
                let q_end = quat_from_mat3_f64(
                    recorded[key_count - 1][bi]
                        .rotation
                        .map(|row| row.map(f64::from)),
                );
                let mut delta_q = quat_mul_f64(q_end, quat_conj_f64(q_start));
                if delta_q[3] < 0.0 {
                    delta_q = [-delta_q[0], -delta_q[1], -delta_q[2], -delta_q[3]];
                }
                let identity_q = [0.0, 0.0, 0.0, 1.0];
                for (key, rec_frames) in clip.keys.iter().zip(&mut recorded) {
                    let u = ((f64::from(key.time) - first_t) / duration).clamp(0.0, 1.0);
                    let corr = quat_slerp_f64(delta_q, identity_q, u);
                    let qk =
                        quat_from_mat3_f64(rec_frames[bi].rotation.map(|row| row.map(f64::from)));
                    let q_blended = quat_mul_f64(corr, qk);
                    rec_frames[bi].rotation =
                        mat3_from_quat_f64(q_blended).map(|row| row.map(|v| v as f32));
                }
                recorded[0][bi] = recorded[key_count - 1][bi].clone();
            }
        }
    }

    let mut out_keys = Vec::with_capacity(key_count);
    for (key, rec_frames) in clip.keys.iter().zip(&recorded) {
        let mut local_transforms = Vec::with_capacity(bone_count);
        for (bi, rec_frame) in rec_frames.iter().enumerate() {
            let f = if spring_bone_set.contains(&bi) {
                rec_frame.clone()
            } else {
                key.pose
                    .local_transforms
                    .get(bi)
                    .unwrap_or(&skin.bones[bi].rest_local)
                    .clone()
            };
            validate_frame(&f)?;
            local_transforms.push(f);
        }
        out_keys.push(PoseKey {
            time: key.time,
            pose: Pose {
                local_transforms,
                morph_weights: key.pose.morph_weights.clone(),
            },
        });
    }

    Ok(Clip {
        name: clip.name.clone(),
        keys: out_keys,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::character_skin::{
        AnimationPreset, AutoSkinOptions, MorphPreset, RagdollOptions, RigPreset,
        add_or_replace_morph_target, auto_bind, fit_ragdoll_capsules, preset_bones,
        procedural_clip, procedural_morph_target_for_skin,
    };
    use crate::game::export::EmbeddedTextures;
    use crate::moldpack::{MoldPack, PackRagdollCapsule, PackSocket, pack_asset_from_mesh};
    use crate::{Operation, PolyMesh, Primitive, evaluate_reference, plan};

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
            let idx = anim.bone_index_by_name[lower_bone];
            assert_eq!(
                anim.local_frames[idx], pure_walk.local_frames[idx],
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
            let idx = anim.bone_index_by_name[masked_bone];
            assert_eq!(
                anim.local_frames[idx], pure_attack.local_frames[idx],
                "at overlay weight 1.0, masked '{masked_bone}' local frame must match pure attack_swing"
            );
        }

        // Partial weight 0.5 blends smoothly between walk and attack; non-finite ignored.
        let arm_idx = anim.bone_index_by_name["arm_r"];
        anim.set_overlay_weight(f32::NAN);
        assert_eq!(
            anim.local_frames[arm_idx],
            pure_attack.local_frames[arm_idx]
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
        let align_before = dot(head_fwd_before, desired_dir_before);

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
        let align_after = dot(head_fwd_after, desired_dir_after);
        assert!(
            align_after > 0.99 && align_after > align_before + 0.15,
            "head forward must aim closely at target (before={align_before:.4}, after={align_after:.4})"
        );

        // Verify skin_matrices and ragdoll_world_capsules refreshed cleanly.
        let head_idx = anim.bone_index_by_name["head"];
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
