//! Foot-IK ground locking, stance XY anti-slide anchoring, terrain/stair height querying,
//! joint-limited two-bone leg solving, and automatic heel-strike `ClipEvent` emission.

use crate::ModelError;
use crate::character_skin::{Definition, validate_pose};
use mold_runtime::{
    Clip, ClipEvent, ClipEventKind, Frame, JointLimit, Pose, PoseKey, TrimeshBvh, solve_two_bone_ik,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

fn invalid(msg: impl Into<String>) -> ModelError {
    ModelError::Invalid(msg.into())
}

fn default_left_chain() -> [String; 3] {
    ["leg_l".into(), "shin_l".into(), "foot_l".into()]
}

fn default_right_chain() -> [String; 3] {
    ["leg_r".into(), "shin_r".into(), "foot_r".into()]
}

fn default_stance_threshold() -> f32 {
    0.06
}

fn default_pole_forward() -> [f32; 3] {
    [0.0, 1.0, 0.0]
}

fn default_emit_footsteps() -> bool {
    true
}

fn default_max_raycast_height() -> f32 {
    2.5
}

/// Configuration for [`lock_feet_to_ground`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct FootIkLockOptions {
    /// Ordered `[hip/thigh, knee/shin, ankle/foot]` bone names for the left leg.
    #[serde(default = "default_left_chain")]
    pub left_chain: [String; 3],
    /// Ordered `[hip/thigh, knee/shin, ankle/foot]` bone names for the right leg.
    #[serde(default = "default_right_chain")]
    pub right_chain: [String; 3],
    /// Maximum vertical height above ground (meters) to classify a foot frame as stance (default `0.06`).
    #[serde(default = "default_stance_threshold")]
    pub stance_height_threshold: f32,
    /// Fallback flat ground plane Z coordinate in meters (default `0.0`).
    #[serde(default)]
    pub ground_z: f32,
    /// Character-local forward knee-bend pole direction (default `[0.0, 1.0, 0.0]`, Mold `+Y` front).
    #[serde(default = "default_pole_forward")]
    pub pole_forward_dir: [f32; 3],
    /// Optional angular swing/twist limit applied to the hip/thigh bone.
    #[serde(default)]
    pub hip_joint_limit: Option<JointLimit>,
    /// Optional angular swing/twist limit applied to the knee/shin bone.
    #[serde(default)]
    pub knee_joint_limit: Option<JointLimit>,
    /// Vertical distance from ankle bone origin to shoe sole. When `None`, inferred from rest pose
    /// (`(rest_foot_z - ground_z).max(0.0)`).
    #[serde(default)]
    pub foot_sole_offset: Option<f32>,
    /// Emit `FootstepLeft` / `FootstepRight` [`ClipEvent`]s at every detected heel-strike transition.
    #[serde(default = "default_emit_footsteps")]
    pub emit_footstep_events: bool,
    /// Height above the ankle bone from which downward `TrimeshBvh::raycast` probes start (default `2.5`).
    #[serde(default = "default_max_raycast_height")]
    pub max_raycast_height: f32,
}

impl Default for FootIkLockOptions {
    fn default() -> Self {
        Self {
            left_chain: default_left_chain(),
            right_chain: default_right_chain(),
            stance_height_threshold: default_stance_threshold(),
            ground_z: 0.0,
            pole_forward_dir: default_pole_forward(),
            hip_joint_limit: None,
            knee_joint_limit: None,
            foot_sole_offset: None,
            emit_footstep_events: default_emit_footsteps(),
            max_raycast_height: default_max_raycast_height(),
        }
    }
}

/// Per-leg diagnostic metrics returned by [`lock_feet_to_ground`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct FootIkLegStats {
    pub stance_frames: usize,
    pub swing_frames: usize,
    /// Maximum frame-to-frame world XY drift during contiguous stance windows before IK (meters).
    pub max_slide_before: f32,
    /// Maximum frame-to-frame world XY drift during contiguous stance windows after IK (meters).
    pub max_slide_after: f32,
    /// Maximum `|foot_sole_z - surface_z|` during stance windows before IK (meters).
    pub max_ground_error_before: f32,
    /// Maximum `|foot_sole_z - surface_z|` during stance windows after IK (meters).
    pub max_ground_error_after: f32,
    pub clamped_frames: usize,
    pub footstep_events_emitted: usize,
}

/// Summary report returned by [`lock_feet_to_ground`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct FootIkReport {
    pub clip_name: String,
    pub keyframe_count: usize,
    pub left: FootIkLegStats,
    pub right: FootIkLegStats,
    pub total_footstep_events_emitted: usize,
    pub pelvis_adjusted_frames: usize,
}

#[derive(Clone, Copy)]
struct LegChain {
    hip: usize,
    knee: usize,
    foot: usize,
    l1: f64,
    l2: f64,
    sole_offset: f64,
}

#[inline]
fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[inline]
fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn len3(v: [f64; 3]) -> f64 {
    dot3(v, v).sqrt()
}

#[inline]
fn normalize3_or(v: [f64; 3], fallback: [f64; 3]) -> [f64; 3] {
    let l = len3(v);
    if l > 1e-12 && l.is_finite() {
        [v[0] / l, v[1] / l, v[2] / l]
    } else {
        fallback
    }
}

#[inline]
fn mat3_f64(m: [[f32; 3]; 3]) -> [[f64; 3]; 3] {
    m.map(|row| row.map(f64::from))
}

#[inline]
fn mat3_mul(a: [[f64; 3]; 3], b: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    std::array::from_fn(|r| {
        std::array::from_fn(|c| a[r][0] * b[0][c] + a[r][1] * b[1][c] + a[r][2] * b[2][c])
    })
}

#[inline]
fn mat3_transpose(m: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    std::array::from_fn(|r| std::array::from_fn(|c| m[c][r]))
}

#[inline]
fn mat3_vec(m: [[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

fn quat_normalize(q: [f64; 4]) -> [f64; 4] {
    let l = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if l > 1e-15 && l.is_finite() {
        [q[0] / l, q[1] / l, q[2] / l, q[3] / l]
    } else {
        [0.0, 0.0, 0.0, 1.0]
    }
}

fn quat_mul(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    quat_normalize([
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ])
}

fn quat_from_axis_angle(axis: [f64; 3], angle: f64) -> [f64; 4] {
    let half = 0.5 * angle;
    let s = half.sin();
    let u = normalize3_or(axis, [0.0, 0.0, 1.0]);
    quat_normalize([u[0] * s, u[1] * s, u[2] * s, half.cos()])
}

fn quat_from_mat3(r: [[f64; 3]; 3]) -> [f64; 4] {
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
    quat_normalize(q)
}

fn mat3_from_quat(q_raw: [f64; 4]) -> [[f64; 3]; 3] {
    let [x, y, z, w] = quat_normalize(q_raw);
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

fn orthonormal_mat3_f32(r: [[f64; 3]; 3]) -> [[f32; 3]; 3] {
    mat3_from_quat(quat_from_mat3(r)).map(|row| row.map(|v| v as f32))
}

fn compose_frame(parent: &Frame, local: &Frame) -> Frame {
    let pr = mat3_f64(parent.rotation);
    let pt = parent.translation.map(f64::from);
    let lr = mat3_f64(local.rotation);
    let lt = local.translation.map(f64::from);
    let v = mat3_vec(pr, lt);
    Frame {
        translation: [
            (pt[0] + v[0]) as f32,
            (pt[1] + v[1]) as f32,
            (pt[2] + v[2]) as f32,
        ],
        rotation: orthonormal_mat3_f32(mat3_mul(pr, lr)),
    }
}

fn compute_world_frames(skin: &Definition, locals: &[Frame]) -> Vec<Frame> {
    let mut world = Vec::with_capacity(skin.bones.len());
    for (i, bone) in skin.bones.iter().enumerate() {
        let local = &locals[i];
        let wf = match bone.parent {
            Some(p) => compose_frame(&world[p as usize], local),
            None => local.clone(),
        };
        world.push(wf);
    }
    world
}

fn clamp_rotation_with_joint_limit(
    rest_local_rot: [[f64; 3]; 3],
    target_local_rot: [[f64; 3]; 3],
    twist_axis_local: [f64; 3],
    limit: &JointLimit,
) -> [[f64; 3]; 3] {
    let delta_mat = mat3_mul(mat3_transpose(rest_local_rot), target_local_rot);
    let mut q = quat_from_mat3(delta_mat);
    if q[3] < 0.0 {
        q = [-q[0], -q[1], -q[2], -q[3]];
    }
    let axis = normalize3_or(twist_axis_local, [0.0, 0.0, -1.0]);
    let v = [q[0], q[1], q[2]];
    let proj_s = dot3(v, axis);
    let twist_q = quat_normalize([axis[0] * proj_s, axis[1] * proj_s, axis[2] * proj_s, q[3]]);
    let twist_conj = [-twist_q[0], -twist_q[1], -twist_q[2], twist_q[3]];
    let mut swing_q = quat_mul(q, twist_conj);
    if swing_q[3] < 0.0 {
        swing_q = [-swing_q[0], -swing_q[1], -swing_q[2], -swing_q[3]];
    }

    // Clamp twist angle.
    let twist_sin = len3([twist_q[0], twist_q[1], twist_q[2]]);
    let twist_sign = if dot3([twist_q[0], twist_q[1], twist_q[2]], axis) >= 0.0 {
        1.0
    } else {
        -1.0
    };
    let raw_twist = 2.0 * twist_sin.atan2(twist_q[3]) * twist_sign;
    let clamped_twist = raw_twist.clamp(
        f64::from(limit.twist_min_rad),
        f64::from(limit.twist_max_rad),
    );
    let twist_clamped_q = quat_from_axis_angle(axis, clamped_twist);

    // Clamp swing angle against elliptical cone (swing_x_rad, swing_y_rad).
    let swing_vec = [swing_q[0], swing_q[1], swing_q[2]];
    let swing_sin = len3(swing_vec);
    let swing_angle = 2.0 * swing_sin.atan2(swing_q[3]);
    let max_swing = f64::from(limit.swing_x_rad.max(limit.swing_y_rad).max(0.0));
    let swing_clamped_q = if swing_angle > max_swing && swing_sin > 1e-12 {
        let swing_axis = [
            swing_vec[0] / swing_sin,
            swing_vec[1] / swing_sin,
            swing_vec[2] / swing_sin,
        ];
        quat_from_axis_angle(swing_axis, max_swing)
    } else {
        swing_q
    };

    let clamped_delta = quat_mul(swing_clamped_q, twist_clamped_q);
    mat3_mul(rest_local_rot, mat3_from_quat(clamped_delta))
}

fn query_surface_z(
    xy: [f64; 2],
    ref_z: f64,
    terrain: Option<&TrimeshBvh>,
    options: &FootIkLockOptions,
) -> (f64, [f64; 3]) {
    if let Some(bvh) = terrain {
        let start_z = (ref_z + f64::from(options.max_raycast_height)) as f32;
        let max_dist = (options.max_raycast_height * 2.0 + 4.0).max(6.0);
        if let Some(hit) = bvh.raycast(
            [xy[0] as f32, xy[1] as f32, start_z],
            [0.0, 0.0, -1.0],
            max_dist,
        ) {
            let mut n = hit.normal.map(f64::from);
            if n[2] < 0.0 {
                n = [-n[0], -n[1], -n[2]];
            }
            return (
                f64::from(hit.position[2]),
                normalize3_or(n, [0.0, 0.0, 1.0]),
            );
        }
    }
    (f64::from(options.ground_z), [0.0, 0.0, 1.0])
}

fn resolve_leg_chain(
    skin: &Definition,
    rest_world: &[Frame],
    bone_map: &BTreeMap<&str, usize>,
    names: &[String; 3],
    label: &str,
    options: &FootIkLockOptions,
) -> Result<LegChain, ModelError> {
    let hip = *bone_map
        .get(names[0].as_str())
        .ok_or_else(|| invalid(format!("foot_ik {label} hip bone '{}' not found", names[0])))?;
    let knee = *bone_map.get(names[1].as_str()).ok_or_else(|| {
        invalid(format!(
            "foot_ik {label} knee bone '{}' not found",
            names[1]
        ))
    })?;
    let foot = *bone_map.get(names[2].as_str()).ok_or_else(|| {
        invalid(format!(
            "foot_ik {label} foot bone '{}' not found",
            names[2]
        ))
    })?;

    if skin.bones[knee].parent != Some(hip as u32) {
        return Err(invalid(format!(
            "foot_ik {label} chain requires '{}' to be direct child of '{}'",
            names[1], names[0]
        )));
    }
    if skin.bones[foot].parent != Some(knee as u32) {
        return Err(invalid(format!(
            "foot_ik {label} chain requires '{}' to be direct child of '{}'",
            names[2], names[1]
        )));
    }

    let hip_p = rest_world[hip].translation.map(f64::from);
    let knee_p = rest_world[knee].translation.map(f64::from);
    let foot_p = rest_world[foot].translation.map(f64::from);
    let l1 = len3(sub3(knee_p, hip_p));
    let l2 = len3(sub3(foot_p, knee_p));
    if l1 <= 1e-5 || l2 <= 1e-5 {
        return Err(invalid(format!(
            "foot_ik {label} chain has degenerate rest bone lengths (L1={l1}, L2={l2})"
        )));
    }
    let sole_offset = match options.foot_sole_offset {
        Some(v) => f64::from(v),
        None => (foot_p[2] - f64::from(options.ground_z)).max(0.0),
    };
    Ok(LegChain {
        hip,
        knee,
        foot,
        l1,
        l2,
        sole_offset,
    })
}

fn detect_stance_frames(
    raw_foot_pos: &[[f64; 3]],
    raw_surf_z: &[f64],
    sole_offset: f64,
    terrain_present: bool,
    options: &FootIkLockOptions,
) -> Vec<bool> {
    let thresh = f64::from(options.stance_height_threshold);
    let mut stance: Vec<bool> = raw_foot_pos
        .iter()
        .zip(raw_surf_z)
        .map(|(fp, &sz)| (fp[2] - sole_offset) - sz <= thresh)
        .collect();

    // When a flat-authored clip walks onto a raised terrain ramp, every raw foot Z may sit below
    // the ramp surface. Fall back to the clip's own vertical floor so swing phases stay free!
    if terrain_present && stance.iter().all(|&s| s) && raw_foot_pos.len() >= 2 {
        let min_z = raw_foot_pos
            .iter()
            .map(|p| p[2])
            .fold(f64::INFINITY, f64::min);
        let max_z = raw_foot_pos
            .iter()
            .map(|p| p[2])
            .fold(f64::NEG_INFINITY, f64::max);
        if (max_z - min_z) > thresh * 0.5 {
            stance = raw_foot_pos
                .iter()
                .map(|fp| (fp[2] - min_z) <= thresh)
                .collect();
        }
    }
    stance
}

fn solve_leg_ik_frame(
    skin: &Definition,
    locals: &mut [Frame],
    chain: LegChain,
    target: [f64; 3],
    surface_normal: [f64; 3],
    options: &FootIkLockOptions,
) -> Result<bool, ModelError> {
    let world = compute_world_frames(skin, locals);
    let hip_w = &world[chain.hip];
    let knee_w = &world[chain.knee];
    let foot_w = &world[chain.foot];

    // Orient pole vector into world space using the hip parent's world rotation.
    let parent_rot = match skin.bones[chain.hip].parent {
        Some(p) => mat3_f64(world[p as usize].rotation),
        None => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    };
    let pole_world = mat3_vec(parent_rot, options.pole_forward_dir.map(f64::from));

    let ik = solve_two_bone_ik(
        hip_w.translation,
        knee_w.translation,
        foot_w.translation,
        [target[0] as f32, target[1] as f32, target[2] as f32],
        [
            pole_world[0] as f32,
            pole_world[1] as f32,
            pole_world[2] as f32,
        ],
    )
    .map_err(|e| invalid(format!("foot_ik two-bone solve failed: {e}")))?;

    // Update hip local rotation.
    let upper_delta = mat3_from_quat(ik.upper_rotation.map(f64::from));
    let new_hip_world_rot = mat3_mul(upper_delta, mat3_f64(hip_w.rotation));
    let mut new_hip_local_rot = mat3_mul(mat3_transpose(parent_rot), new_hip_world_rot);
    if let Some(ref lim) = options.hip_joint_limit {
        let twist_axis = skin.bones[chain.knee].rest_local.translation.map(f64::from);
        new_hip_local_rot = clamp_rotation_with_joint_limit(
            mat3_f64(skin.bones[chain.hip].rest_local.rotation),
            new_hip_local_rot,
            twist_axis,
            lim,
        );
    }
    locals[chain.hip].rotation = orthonormal_mat3_f32(new_hip_local_rot);

    // Recompute knee world frame from updated hip, then apply lower bone rotation.
    let world_mid = compute_world_frames(skin, locals);
    let hip_w2_rot = mat3_f64(world_mid[chain.hip].rotation);
    let lower_delta = mat3_from_quat(ik.lower_rotation.map(f64::from));
    let new_knee_world_rot = mat3_mul(lower_delta, mat3_f64(knee_w.rotation));
    let mut new_knee_local_rot = mat3_mul(mat3_transpose(hip_w2_rot), new_knee_world_rot);
    if let Some(ref lim) = options.knee_joint_limit {
        let twist_axis = skin.bones[chain.foot].rest_local.translation.map(f64::from);
        new_knee_local_rot = clamp_rotation_with_joint_limit(
            mat3_f64(skin.bones[chain.knee].rest_local.rotation),
            new_knee_local_rot,
            twist_axis,
            lim,
        );
    }
    locals[chain.knee].rotation = orthonormal_mat3_f32(new_knee_local_rot);

    // Align foot bone pitch/roll smoothly with the terrain surface normal while preserving foot yaw.
    let world_post = compute_world_frames(skin, locals);
    let knee_w2_rot = mat3_f64(world_post[chain.knee].rotation);
    let foot_w_rot = mat3_f64(world_post[chain.foot].rotation);
    let foot_up = [foot_w_rot[0][2], foot_w_rot[1][2], foot_w_rot[2][2]];
    let align_dot = dot3(foot_up, surface_normal).clamp(-1.0, 1.0);
    if align_dot < 1.0 - 1e-6 && align_dot > -0.95 {
        let align_axis = cross3(foot_up, surface_normal);
        if len3(align_axis) > 1e-9 {
            let angle = align_dot.acos();
            let q_align = quat_from_axis_angle(align_axis, angle);
            let new_foot_world_rot = mat3_mul(mat3_from_quat(q_align), foot_w_rot);
            let new_foot_local_rot = mat3_mul(mat3_transpose(knee_w2_rot), new_foot_world_rot);
            locals[chain.foot].rotation = orthonormal_mat3_f32(new_foot_local_rot);
        }
    }

    Ok(ik.clamped)
}

/// Locks left and right character feet to a flat ground plane or arbitrary [`TrimeshBvh`]
/// terrain/stair surface across all keyframes of `clip`, eliminating stance foot sliding via
/// deterministic two-bone IK (with optional joint limits and pelvis height adjustment) and
/// optionally emitting `FootstepLeft` / `FootstepRight` [`ClipEvent`]s on heel-strike.
pub fn lock_feet_to_ground(
    skin: &Definition,
    clip: &Clip,
    terrain: Option<&TrimeshBvh>,
    options: &FootIkLockOptions,
) -> Result<(Clip, FootIkReport), ModelError> {
    if !options.stance_height_threshold.is_finite() || options.stance_height_threshold < 0.0 {
        return Err(invalid(
            "foot_ik stance_height_threshold must be finite and >= 0",
        ));
    }
    if !options.ground_z.is_finite() {
        return Err(invalid("foot_ik ground_z must be finite"));
    }
    if !options.max_raycast_height.is_finite() || options.max_raycast_height <= 0.0 {
        return Err(invalid("foot_ik max_raycast_height must be finite and > 0"));
    }
    if options.pole_forward_dir.iter().any(|c| !c.is_finite())
        || len3(options.pole_forward_dir.map(f64::from)) <= 1e-6
    {
        return Err(invalid(
            "foot_ik pole_forward_dir must be finite and non-zero",
        ));
    }
    if let Some(v) = options.foot_sole_offset
        && (!v.is_finite() || v < 0.0)
    {
        return Err(invalid("foot_ik foot_sole_offset must be finite and >= 0"));
    }
    if clip.keys.is_empty() {
        return Err(invalid("foot_ik clip must contain at least one keyframe"));
    }

    let bone_count = skin.bones.len();
    let rest_locals: Vec<Frame> = skin.bones.iter().map(|b| b.rest_local.clone()).collect();
    let rest_world = compute_world_frames(skin, &rest_locals);
    let bone_map: BTreeMap<&str, usize> = skin
        .bones
        .iter()
        .enumerate()
        .map(|(i, b)| (b.name.as_str(), i))
        .collect();

    let left_chain = resolve_leg_chain(
        skin,
        &rest_world,
        &bone_map,
        &options.left_chain,
        "left",
        options,
    )?;
    let right_chain = resolve_leg_chain(
        skin,
        &rest_world,
        &bone_map,
        &options.right_chain,
        "right",
        options,
    )?;

    // Determine common pelvis/root ancestor bone for reach adjustment on steep ramps/stairs.
    let pelvis_idx = skin.bones[left_chain.hip]
        .parent
        .map(|p| p as usize)
        .unwrap_or(0);

    // Expand all keyframes to explicit full bone transforms.
    let key_count = clip.keys.len();
    let mut key_locals: Vec<Vec<Frame>> = Vec::with_capacity(key_count);
    let mut raw_left_pos = Vec::with_capacity(key_count);
    let mut raw_right_pos = Vec::with_capacity(key_count);
    let mut raw_left_surf_z = Vec::with_capacity(key_count);
    let mut raw_right_surf_z = Vec::with_capacity(key_count);

    for key in &clip.keys {
        validate_pose(skin, &key.pose)?;
        let locals = if key.pose.local_transforms.is_empty() {
            rest_locals.clone()
        } else {
            key.pose.local_transforms.clone()
        };
        let world = compute_world_frames(skin, &locals);
        let lp = world[left_chain.foot].translation.map(f64::from);
        let rp = world[right_chain.foot].translation.map(f64::from);
        let (lsz, _) = query_surface_z([lp[0], lp[1]], lp[2], terrain, options);
        let (rsz, _) = query_surface_z([rp[0], rp[1]], rp[2], terrain, options);
        raw_left_pos.push(lp);
        raw_right_pos.push(rp);
        raw_left_surf_z.push(lsz);
        raw_right_surf_z.push(rsz);
        key_locals.push(locals);
    }

    let left_stance = detect_stance_frames(
        &raw_left_pos,
        &raw_left_surf_z,
        left_chain.sole_offset,
        terrain.is_some(),
        options,
    );
    let right_stance = detect_stance_frames(
        &raw_right_pos,
        &raw_right_surf_z,
        right_chain.sole_offset,
        terrain.is_some(),
        options,
    );

    // Compute stance anchors, before-IK metrics, and heel-strike event timestamps for each leg.
    type StanceTarget = ([f64; 3], [f64; 3]);
    type LegPlan = (Vec<Option<StanceTarget>>, FootIkLegStats, Vec<usize>);
    let build_leg_plan =
        |raw_pos: &[[f64; 3]], raw_sz: &[f64], stance: &[bool], chain: LegChain| -> LegPlan {
            let mut targets: Vec<Option<StanceTarget>> = vec![None; key_count];
            let mut stats = FootIkLegStats::default();
            let mut heel_strikes = Vec::new();
            let mut active_anchor: Option<([f64; 2], f64, [f64; 3])> = None;

            for k in 0..key_count {
                if stance[k] {
                    stats.stance_frames += 1;
                    let g_err_before =
                        ((raw_pos[k][2] - chain.sole_offset) - raw_sz[k]).abs() as f32;
                    stats.max_ground_error_before = stats.max_ground_error_before.max(g_err_before);

                    if active_anchor.is_none() {
                        let xy = [raw_pos[k][0], raw_pos[k][1]];
                        let (sz, sn) = query_surface_z(xy, raw_pos[k][2], terrain, options);
                        active_anchor = Some((xy, sz, sn));
                        heel_strikes.push(k);
                    } else if k > 0 && stance[k - 1] {
                        let dx = raw_pos[k][0] - raw_pos[k - 1][0];
                        let dy = raw_pos[k][1] - raw_pos[k - 1][1];
                        stats.max_slide_before = stats.max_slide_before.max(dx.hypot(dy) as f32);
                    }
                    let (xy, sz, sn) = active_anchor.expect("anchor present in stance");
                    targets[k] = Some(([xy[0], xy[1], sz + chain.sole_offset], sn));
                } else {
                    stats.swing_frames += 1;
                    active_anchor = None;
                }
            }
            (targets, stats, heel_strikes)
        };

    let (left_targets, mut left_stats, left_strikes) =
        build_leg_plan(&raw_left_pos, &raw_left_surf_z, &left_stance, left_chain);
    let (right_targets, mut right_stats, right_strikes) = build_leg_plan(
        &raw_right_pos,
        &raw_right_surf_z,
        &right_stance,
        right_chain,
    );

    let mut pelvis_adjusted_frames = 0usize;

    // Solve pelvis reach adjustment + per-leg 2-bone IK at each keyframe.
    for k in 0..key_count {
        let locals = &mut key_locals[k];

        // Compute pelvis vertical delta if any stance foot is unreachable (or ramp elevates floor).
        let world_pre = compute_world_frames(skin, locals);
        let mut min_pelvis_dz = 0.0_f64; // negative = drop pelvis down to reach lower ground
        let mut max_pelvis_dz = 0.0_f64; // positive = lift pelvis up when ramp rises above rest floor

        for (chain, target_opt) in [
            (left_chain, left_targets[k]),
            (right_chain, right_targets[k]),
        ] {
            if let Some((target, _)) = target_opt {
                let hip_p = world_pre[chain.hip].translation.map(f64::from);
                let max_reach = (chain.l1 + chain.l2) * 0.992;
                let min_reach = (chain.l1 - chain.l2).abs() + 0.08 * (chain.l1 + chain.l2);
                let horiz = (target[0] - hip_p[0]).hypot(target[1] - hip_p[1]);
                let dist = len3(sub3(target, hip_p));
                if dist > max_reach && horiz < max_reach {
                    let allowed_dz = (max_reach * max_reach - horiz * horiz).max(0.0).sqrt();
                    let needed_hip_z = target[2] + allowed_dz;
                    let dz = needed_hip_z - hip_p[2];
                    if dz < min_pelvis_dz {
                        min_pelvis_dz = dz;
                    }
                }
                if dist < min_reach || (hip_p[2] - target[2]) < min_reach {
                    let needed_hip_z = target[2] + (chain.l1 + chain.l2) * 0.88;
                    let dz = (needed_hip_z - hip_p[2]).max(0.0);
                    if dz > max_pelvis_dz {
                        max_pelvis_dz = dz;
                    }
                }
            }
        }

        let pelvis_dz = if max_pelvis_dz > 1e-5 {
            max_pelvis_dz
        } else if min_pelvis_dz < -1e-5 {
            min_pelvis_dz
        } else {
            0.0
        };
        if pelvis_dz.abs() > 1e-5 {
            let parent_rot = match skin.bones[pelvis_idx].parent {
                Some(p) => mat3_f64(world_pre[p as usize].rotation),
                None => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            };
            let local_delta = mat3_vec(mat3_transpose(parent_rot), [0.0, 0.0, pelvis_dz]);
            locals[pelvis_idx].translation[0] += local_delta[0] as f32;
            locals[pelvis_idx].translation[1] += local_delta[1] as f32;
            locals[pelvis_idx].translation[2] += local_delta[2] as f32;
            pelvis_adjusted_frames += 1;
        }

        // Solve left & right stance IK (and ensure swing feet stay above terrain on raised ramps).
        if let Some((target, surf_n)) = left_targets[k] {
            if solve_leg_ik_frame(skin, locals, left_chain, target, surf_n, options)? {
                left_stats.clamped_frames += 1;
            }
        } else if terrain.is_some() {
            let w_now = compute_world_frames(skin, locals);
            let fp = w_now[left_chain.foot].translation.map(f64::from);
            let (sz, sn) = query_surface_z([fp[0], fp[1]], fp[2], terrain, options);
            let min_swing_z = sz + left_chain.sole_offset + 0.02;
            if fp[2] < min_swing_z {
                let _ = solve_leg_ik_frame(
                    skin,
                    locals,
                    left_chain,
                    [fp[0], fp[1], min_swing_z],
                    sn,
                    options,
                )?;
            }
        }

        if let Some((target, surf_n)) = right_targets[k] {
            if solve_leg_ik_frame(skin, locals, right_chain, target, surf_n, options)? {
                right_stats.clamped_frames += 1;
            }
        } else if terrain.is_some() {
            let w_now = compute_world_frames(skin, locals);
            let fp = w_now[right_chain.foot].translation.map(f64::from);
            let (sz, sn) = query_surface_z([fp[0], fp[1]], fp[2], terrain, options);
            let min_swing_z = sz + right_chain.sole_offset + 0.02;
            if fp[2] < min_swing_z {
                let _ = solve_leg_ik_frame(
                    skin,
                    locals,
                    right_chain,
                    [fp[0], fp[1], min_swing_z],
                    sn,
                    options,
                )?;
            }
        }
    }

    // Measure post-IK stance slide and ground height accuracy via full FK.
    let mut prev_l_world: Option<[f64; 3]> = None;
    let mut prev_r_world: Option<[f64; 3]> = None;
    for k in 0..key_count {
        let world_post = compute_world_frames(skin, &key_locals[k]);
        let lp = world_post[left_chain.foot].translation.map(f64::from);
        let rp = world_post[right_chain.foot].translation.map(f64::from);

        if let Some((target, _)) = left_targets[k] {
            let g_err = (lp[2] - target[2]).abs() as f32;
            left_stats.max_ground_error_after = left_stats.max_ground_error_after.max(g_err);
            if let Some(prev) = prev_l_world {
                let slide = (lp[0] - prev[0]).hypot(lp[1] - prev[1]) as f32;
                left_stats.max_slide_after = left_stats.max_slide_after.max(slide);
            }
            prev_l_world = Some(lp);
        } else {
            prev_l_world = None;
        }

        if let Some((target, _)) = right_targets[k] {
            let g_err = (rp[2] - target[2]).abs() as f32;
            right_stats.max_ground_error_after = right_stats.max_ground_error_after.max(g_err);
            if let Some(prev) = prev_r_world {
                let slide = (rp[0] - prev[0]).hypot(rp[1] - prev[1]) as f32;
                right_stats.max_slide_after = right_stats.max_slide_after.max(slide);
            }
            prev_r_world = Some(rp);
        } else {
            prev_r_world = None;
        }
    }

    // Build output clip preserving morph weights & pre-existing events + emitting heel-strike events.
    let mut out_events = clip.events.clone();
    if options.emit_footstep_events {
        for &k in &left_strikes {
            let t = clip.keys[k].time;
            let already = out_events
                .iter()
                .any(|e| e.kind == ClipEventKind::FootstepLeft && (e.time - t).abs() <= 1e-4);
            if !already {
                out_events.push(ClipEvent {
                    time: t,
                    kind: ClipEventKind::FootstepLeft,
                    name: "footstep_left".into(),
                    bone: Some(options.left_chain[2].clone()),
                    weight: 1.0,
                });
                left_stats.footstep_events_emitted += 1;
            }
        }
        for &k in &right_strikes {
            let t = clip.keys[k].time;
            let already = out_events
                .iter()
                .any(|e| e.kind == ClipEventKind::FootstepRight && (e.time - t).abs() <= 1e-4);
            if !already {
                out_events.push(ClipEvent {
                    time: t,
                    kind: ClipEventKind::FootstepRight,
                    name: "footstep_right".into(),
                    bone: Some(options.right_chain[2].clone()),
                    weight: 1.0,
                });
                right_stats.footstep_events_emitted += 1;
            }
        }
        out_events.sort_by(|a, b| {
            a.time
                .total_cmp(&b.time)
                .then_with(|| a.kind.cmp(&b.kind))
                .then_with(|| a.name.cmp(&b.name))
        });
    }

    let mut out_keys = Vec::with_capacity(key_count);
    for (k, src_key) in clip.keys.iter().enumerate() {
        debug_assert_eq!(key_locals[k].len(), bone_count);
        let pose = Pose {
            local_transforms: key_locals[k].clone(),
            morph_weights: src_key.pose.morph_weights.clone(),
        };
        validate_pose(skin, &pose)?;
        out_keys.push(PoseKey {
            time: src_key.time,
            pose,
        });
    }

    let total_footstep_events_emitted =
        left_stats.footstep_events_emitted + right_stats.footstep_events_emitted;
    let out_clip = Clip {
        name: clip.name.clone(),
        keys: out_keys,
        events: out_events,
    };
    let report = FootIkReport {
        clip_name: clip.name.clone(),
        keyframe_count: key_count,
        left: left_stats,
        right: right_stats,
        total_footstep_events_emitted,
        pelvis_adjusted_frames,
    };
    Ok((out_clip, report))
}
