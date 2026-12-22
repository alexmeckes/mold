//! Deterministic fixed-substep Verlet cloth / cape secondary-motion simulation with
//! bone-length preservation and body-capsule collision push-out, baked directly into
//! validated animation [`Clip`] keyframes.

use crate::ModelError;
use crate::character_skin::{Definition, validate_pose};
use mold_runtime::{BoneCapsule, Clip, Frame, Pose, PoseKey};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

fn invalid(msg: impl Into<String>) -> ModelError {
    ModelError::Invalid(msg.into())
}

fn default_chain_name() -> String {
    "cape".into()
}

fn default_gravity() -> [f32; 3] {
    [0.0, 0.0, -9.81]
}

fn default_wind() -> [f32; 3] {
    [0.0, -2.0, 0.0]
}

fn default_stiffness() -> f32 {
    0.25
}

fn default_damping() -> f32 {
    0.06
}

fn default_substeps() -> usize {
    8
}

fn default_constraint_iterations() -> usize {
    8
}

fn default_warmup_cycles() -> usize {
    2
}

fn default_particle_radius() -> f32 {
    0.015
}

fn default_max_bend_angle_rad() -> f32 {
    1.35
}

/// Configuration for one Verlet-simulated cloth / cape / ribbon bone chain.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct ClothChainConfig {
    /// Human-readable chain identifier (e.g. `"cape"`, `"scarf"`, `"tabard"`).
    #[serde(default = "default_chain_name")]
    pub name: String,
    /// Ordered root-to-tip bone names forming the cloth chain (e.g. `["cape_0", "cape_1", ...]`).
    pub bone_names: Vec<String>,
    /// World-space gravity acceleration in m/s² (default `[0.0, 0.0, -9.81]`).
    #[serde(default = "default_gravity")]
    pub gravity: [f32; 3],
    /// World-space wind acceleration in m/s² (default `[0.0, -2.0, 0.0]`).
    #[serde(default = "default_wind")]
    pub wind: [f32; 3],
    /// Pose-restoring stiffness blend in `0.0..=1.0` (default `0.25`).
    #[serde(default = "default_stiffness")]
    pub stiffness: f32,
    /// Velocity air damping per substep in `0.0..=1.0` (default `0.06`).
    #[serde(default = "default_damping")]
    pub damping: f32,
    /// Fixed integration substeps per keyframe interval (`1..=64`, default `8`).
    #[serde(default = "default_substeps")]
    pub substeps: usize,
    /// Constraint & capsule-collision projection iterations per substep (`1..=32`, default `8`).
    #[serde(default = "default_constraint_iterations")]
    pub constraint_iterations: usize,
    /// Warmup clip loops before recording steady-state keyframes (`1..=8`, default `2`).
    #[serde(default = "default_warmup_cycles")]
    pub warmup_cycles: usize,
    /// Effective cloth particle thickness added to body capsule radii in meters (default `0.015`).
    #[serde(default = "default_particle_radius")]
    pub particle_radius: f32,
    /// Optional per-segment maximum bend angle in radians relative to the parent direction (`0.0..=PI`, default `1.35`).
    #[serde(default = "default_max_bend_angle_rad")]
    pub max_bend_angle_rad: f32,
    /// Body collision capsules in rest space (transformed dynamically by their owning bone at every substep).
    #[serde(default)]
    pub collision_capsules: Vec<BoneCapsule>,
}

impl Default for ClothChainConfig {
    fn default() -> Self {
        Self {
            name: default_chain_name(),
            bone_names: Vec::new(),
            gravity: default_gravity(),
            wind: default_wind(),
            stiffness: default_stiffness(),
            damping: default_damping(),
            substeps: default_substeps(),
            constraint_iterations: default_constraint_iterations(),
            warmup_cycles: default_warmup_cycles(),
            particle_radius: default_particle_radius(),
            max_bend_angle_rad: default_max_bend_angle_rad(),
            collision_capsules: Vec::new(),
        }
    }
}

/// Per-chain simulation metrics returned by [`bake_cloth_sim_to_clip`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ClothChainStats {
    pub name: String,
    pub bone_count: usize,
    /// Maximum world-space displacement of the cloth tip relative to its static rest/animated target (meters).
    pub max_tip_displacement: f32,
    /// Total capsule push-out events resolved during simulation and baking.
    pub capsule_collisions_resolved: usize,
    /// Maximum residual penetration depth into any body collision capsule across all baked keyframes (`0.0` when clean).
    pub max_penetration_after: f32,
}

/// Summary report returned by [`bake_cloth_sim_to_clip`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ClothSimReport {
    pub clip_name: String,
    pub keyframe_count: usize,
    pub total_substeps: usize,
    pub chains: Vec<ClothChainStats>,
}

#[derive(Clone, Copy)]
struct LocalCapsule {
    bone_index: usize,
    local_start: [f64; 3],
    local_end: [f64; 3],
    radius: f64,
}

#[derive(Clone, Copy)]
struct WorldCapsuleSeg {
    start: [f64; 3],
    end: [f64; 3],
    radius: f64,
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
fn add3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn scale3(v: [f64; 3], s: f64) -> [f64; 3] {
    [v[0] * s, v[1] * s, v[2] * s]
}

#[inline]
fn len3(v: [f64; 3]) -> f64 {
    dot3(v, v).sqrt()
}

#[inline]
fn normalize3_or(v: [f64; 3], fallback: [f64; 3]) -> [f64; 3] {
    let l = len3(v);
    if l > 1e-12 && l.is_finite() {
        scale3(v, 1.0 / l)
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

fn quat_slerp(a: [f64; 4], mut b: [f64; 4], t: f64) -> [f64; 4] {
    let mut d = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
    if d < 0.0 {
        d = -d;
        b = [-b[0], -b[1], -b[2], -b[3]];
    }
    if d > 0.9995 {
        return quat_normalize([
            a[0] + (b[0] - a[0]) * t,
            a[1] + (b[1] - a[1]) * t,
            a[2] + (b[2] - a[2]) * t,
            a[3] + (b[3] - a[3]) * t,
        ]);
    }
    let theta = d.clamp(-1.0, 1.0).acos();
    let sin_theta = theta.sin();
    let wa = ((1.0 - t) * theta).sin() / sin_theta;
    let wb = (t * theta).sin() / sin_theta;
    quat_normalize([
        a[0] * wa + b[0] * wb,
        a[1] * wa + b[1] * wb,
        a[2] * wa + b[2] * wb,
        a[3] * wa + b[3] * wb,
    ])
}

fn quat_from_two_unit_vectors(from: [f64; 3], to: [f64; 3]) -> [f64; 4] {
    let c = dot3(from, to).clamp(-1.0, 1.0);
    if c > 1.0 - 1e-12 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    if c < -1.0 + 1e-12 {
        let ref_axis = if from[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let axis = normalize3_or(cross3(from, ref_axis), [0.0, 0.0, 1.0]);
        return [axis[0], axis[1], axis[2], 0.0];
    }
    let v = cross3(from, to);
    quat_normalize([v[0], v[1], v[2], 1.0 + c])
}

fn orthonormal_mat3_f32(r: [[f64; 3]; 3]) -> [[f32; 3]; 3] {
    mat3_from_quat(quat_from_mat3(r)).map(|row| row.map(|v| v as f32))
}

fn frame_transform_point(f: &Frame, p: [f64; 3]) -> [f64; 3] {
    add3(
        f.translation.map(f64::from),
        mat3_vec(mat3_f64(f.rotation), p),
    )
}

fn frame_inv_transform_point(f: &Frame, p: [f64; 3]) -> [f64; 3] {
    let d = sub3(p, f.translation.map(f64::from));
    mat3_vec(mat3_transpose(mat3_f64(f.rotation)), d)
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

fn interpolate_locals(a: &[Frame], b: &[Frame], alpha: f64) -> Vec<Frame> {
    let mut out = Vec::with_capacity(a.len());
    let om = 1.0 - alpha;
    for (fa, fb) in a.iter().zip(b) {
        let ta = fa.translation.map(f64::from);
        let tb = fb.translation.map(f64::from);
        let qa = quat_from_mat3(mat3_f64(fa.rotation));
        let qb = quat_from_mat3(mat3_f64(fb.rotation));
        let q = quat_slerp(qa, qb, alpha);
        out.push(Frame {
            translation: [
                (om * ta[0] + alpha * tb[0]) as f32,
                (om * ta[1] + alpha * tb[1]) as f32,
                (om * ta[2] + alpha * tb[2]) as f32,
            ],
            rotation: mat3_from_quat(q).map(|row| row.map(|v| v as f32)),
        });
    }
    out
}

fn closest_point_on_segment(p: [f64; 3], a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    let ab = sub3(b, a);
    let denom = dot3(ab, ab);
    if denom <= 1e-14 {
        return a;
    }
    let t = (dot3(sub3(p, a), ab) / denom).clamp(0.0, 1.0);
    add3(a, scale3(ab, t))
}

fn push_point_out_of_capsule(
    p: &mut [f64; 3],
    cap: &WorldCapsuleSeg,
    particle_radius: f64,
    fallback_dir: [f64; 3],
) -> bool {
    let q = closest_point_on_segment(*p, cap.start, cap.end);
    let diff = sub3(*p, q);
    let dist = len3(diff);
    let min_dist = cap.radius + particle_radius;
    if dist < min_dist {
        let dir = if dist > 1e-9 {
            scale3(diff, 1.0 / dist)
        } else {
            normalize3_or(fallback_dir, [0.0, -1.0, 0.0])
        };
        *p = add3(q, scale3(dir, min_dist + 2e-4));
        true
    } else {
        false
    }
}

fn capsule_penetration_depth(p: [f64; 3], cap: &WorldCapsuleSeg, particle_radius: f64) -> f64 {
    let q = closest_point_on_segment(p, cap.start, cap.end);
    let dist = len3(sub3(p, q));
    (cap.radius + particle_radius - dist).max(0.0)
}

fn project_segment_outside_capsules(
    anchor: [f64; 3],
    mut child: [f64; 3],
    seg_len: f64,
    capsules: &[WorldCapsuleSeg],
    particle_radius: f64,
    fallback_dir: [f64; 3],
) -> ([f64; 3], usize) {
    let mut resolved = 0usize;
    for _ in 0..8 {
        let dir = normalize3_or(sub3(child, anchor), fallback_dir);
        child = add3(anchor, scale3(dir, seg_len));
        let mut hit_any = false;
        for cap in capsules {
            if push_point_out_of_capsule(&mut child, cap, particle_radius, fallback_dir) {
                resolved += 1;
                hit_any = true;
            }
            // Also check segment midpoint so long cloth segments never slice through a capsule!
            let mid = scale3(add3(anchor, child), 0.5);
            let mut mid_pushed = mid;
            if push_point_out_of_capsule(&mut mid_pushed, cap, particle_radius, fallback_dir) {
                let delta = sub3(mid_pushed, mid);
                child = add3(child, scale3(delta, 1.5));
                resolved += 1;
                hit_any = true;
            }
        }
        if !hit_any {
            break;
        }
    }
    // Final exact length snap after push-out; if snapping re-enters a capsule, slide tangentially outward.
    let dir = normalize3_or(sub3(child, anchor), fallback_dir);
    child = add3(anchor, scale3(dir, seg_len));
    for _ in 0..16 {
        let mut worst: Option<([f64; 3], f64)> = None;
        for cap in capsules {
            let pen = capsule_penetration_depth(child, cap, particle_radius);
            if pen > 0.0 {
                let q = closest_point_on_segment(child, cap.start, cap.end);
                let out_n = normalize3_or(sub3(child, q), fallback_dir);
                if worst.is_none_or(|(_, wp)| pen > wp) {
                    worst = Some((out_n, pen));
                }
            }
        }
        let Some((out_n, pen)) = worst else {
            break;
        };
        // Slide child along the sphere of radius `seg_len` centered at `anchor` in direction `out_n`.
        let rad = normalize3_or(sub3(child, anchor), fallback_dir);
        let tang = sub3(out_n, scale3(rad, dot3(out_n, rad)));
        let move_dir = if len3(tang) > 1e-6 {
            normalize3_or(tang, fallback_dir)
        } else {
            out_n
        };
        child = add3(child, scale3(move_dir, pen + 5e-4));
        let new_dir = normalize3_or(sub3(child, anchor), fallback_dir);
        child = add3(anchor, scale3(new_dir, seg_len));
        resolved += 1;
    }
    (child, resolved)
}

fn validate_cloth_config(
    config: &ClothChainConfig,
    bone_map: &BTreeMap<&str, usize>,
    bone_count: usize,
) -> Result<Vec<usize>, ModelError> {
    if config.name.is_empty() {
        return Err(invalid("ClothChainConfig name must be non-empty"));
    }
    if config.bone_names.is_empty() {
        return Err(invalid(format!(
            "ClothChainConfig '{}' requires at least one bone",
            config.name
        )));
    }
    if config.gravity.iter().any(|c| !c.is_finite()) || config.wind.iter().any(|c| !c.is_finite()) {
        return Err(invalid(format!(
            "ClothChainConfig '{}' gravity and wind must be finite",
            config.name
        )));
    }
    if !config.stiffness.is_finite() || !(0.0..=1.0).contains(&config.stiffness) {
        return Err(invalid(format!(
            "ClothChainConfig '{}' stiffness must be in 0.0..=1.0",
            config.name
        )));
    }
    if !config.damping.is_finite() || !(0.0..=1.0).contains(&config.damping) {
        return Err(invalid(format!(
            "ClothChainConfig '{}' damping must be in 0.0..=1.0",
            config.name
        )));
    }
    if !(1..=64).contains(&config.substeps) {
        return Err(invalid(format!(
            "ClothChainConfig '{}' substeps must be in 1..=64",
            config.name
        )));
    }
    if !(1..=32).contains(&config.constraint_iterations) {
        return Err(invalid(format!(
            "ClothChainConfig '{}' constraint_iterations must be in 1..=32",
            config.name
        )));
    }
    if !config.particle_radius.is_finite() || config.particle_radius < 0.0 {
        return Err(invalid(format!(
            "ClothChainConfig '{}' particle_radius must be finite and >= 0",
            config.name
        )));
    }
    if !config.max_bend_angle_rad.is_finite()
        || !(0.0..=std::f32::consts::PI).contains(&config.max_bend_angle_rad)
    {
        return Err(invalid(format!(
            "ClothChainConfig '{}' max_bend_angle_rad must be in 0.0..=PI",
            config.name
        )));
    }

    let mut seen = BTreeSet::new();
    let mut indices = Vec::with_capacity(config.bone_names.len());
    for bn in &config.bone_names {
        let &bi = bone_map.get(bn.as_str()).ok_or_else(|| {
            invalid(format!(
                "ClothChainConfig '{}' references unknown bone '{bn}'",
                config.name
            ))
        })?;
        if !seen.insert(bi) {
            return Err(invalid(format!(
                "ClothChainConfig '{}' contains duplicate bone '{bn}'",
                config.name
            )));
        }
        indices.push(bi);
    }
    for cap in &config.collision_capsules {
        if cap.bone_index >= bone_count {
            return Err(invalid(format!(
                "ClothChainConfig '{}' collision capsule '{}' bone_index {} out of bounds",
                config.name, cap.bone_name, cap.bone_index
            )));
        }
        if !cap.radius.is_finite()
            || cap.radius <= 0.0
            || cap.start.iter().any(|c| !c.is_finite())
            || cap.end.iter().any(|c| !c.is_finite())
        {
            return Err(invalid(format!(
                "ClothChainConfig '{}' collision capsule '{}' has invalid geometry",
                config.name, cap.bone_name
            )));
        }
    }
    Ok(indices)
}

/// Runs deterministic fixed-substep Verlet cloth simulation with bone-length constraints and
/// dynamic body-capsule push-out collision across `chains`, baking clean orthonormal local bone
/// rotations directly into the returned [`Clip`] (preserving morph targets and [`Clip::events`]).
pub fn bake_cloth_sim_to_clip(
    skin: &Definition,
    clip: &Clip,
    chains: &[ClothChainConfig],
) -> Result<(Clip, ClothSimReport), ModelError> {
    if clip.keys.is_empty() {
        return Err(invalid("bake_cloth_sim_to_clip requires a non-empty clip"));
    }
    if chains.is_empty() {
        return Err(invalid(
            "bake_cloth_sim_to_clip requires at least one ClothChainConfig",
        ));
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

    let key_count = clip.keys.len();
    let mut base_key_locals: Vec<Vec<Frame>> = Vec::with_capacity(key_count);
    for key in &clip.keys {
        validate_pose(skin, &key.pose)?;
        let locals = if key.pose.local_transforms.is_empty() {
            rest_locals.clone()
        } else {
            key.pose.local_transforms.clone()
        };
        base_key_locals.push(locals);
    }

    let mut out_key_locals = base_key_locals.clone();
    let mut total_substeps = 0usize;
    let mut chain_stats = Vec::with_capacity(chains.len());

    for cfg in chains {
        let bone_indices = validate_cloth_config(cfg, &bone_map, bone_count)?;
        let m = bone_indices.len();

        // Precompute bone-local capsule endpoints from rest pose.
        let local_capsules: Vec<LocalCapsule> = cfg
            .collision_capsules
            .iter()
            .map(|cap| {
                let wf = &rest_world[cap.bone_index];
                LocalCapsule {
                    bone_index: cap.bone_index,
                    local_start: frame_inv_transform_point(wf, cap.start.map(f64::from)),
                    local_end: frame_inv_transform_point(wf, cap.end.map(f64::from)),
                    radius: f64::from(cap.radius),
                }
            })
            .collect();

        // Precompute rest bone local tip vectors and segment lengths.
        let mut rest_tip_local = Vec::with_capacity(m);
        let mut seg_lengths = Vec::with_capacity(m);
        for i in 0..m {
            let bi = bone_indices[i];
            let local_vec = if i + 1 < m {
                let next_bi = bone_indices[i + 1];
                if skin.bones[next_bi].parent == Some(bi as u32) {
                    skin.bones[next_bi].rest_local.translation.map(f64::from)
                } else {
                    frame_inv_transform_point(
                        &rest_world[bi],
                        rest_world[next_bi].translation.map(f64::from),
                    )
                }
            } else if i > 0 {
                // Virtual tip extends along the preceding bone's rest axis.
                rest_tip_local[i - 1]
            } else {
                [0.0, -0.05, -0.20]
            };
            let seg_len = len3(local_vec).max(0.05);
            let dir = normalize3_or(local_vec, [0.0, -0.25, -0.97]);
            rest_tip_local.push(scale3(dir, seg_len));
            seg_lengths.push(seg_len);
        }

        let grav = cfg.gravity.map(f64::from);
        let wind = cfg.wind.map(f64::from);
        let fallback_dir = normalize3_or(add3(grav, wind), [0.0, -0.4, -0.9]);
        let particle_radius = f64::from(cfg.particle_radius);
        let damping = f64::from(cfg.damping);
        let stiffness = f64::from(cfg.stiffness);
        let max_bend = f64::from(cfg.max_bend_angle_rad);

        // Initialize particle chain p[0..=m] at keyframe 0 animated pose.
        let world0 = compute_world_frames(skin, &base_key_locals[0]);
        let mut p: Vec<[f64; 3]> = Vec::with_capacity(m + 1);
        for i in 0..m {
            p.push(world0[bone_indices[i]].translation.map(f64::from));
        }
        p.push(frame_transform_point(
            &world0[bone_indices[m - 1]],
            rest_tip_local[m - 1],
        ));
        let mut p_prev = p.clone();

        let eval_world_capsules = |world: &[Frame]| -> Vec<WorldCapsuleSeg> {
            local_capsules
                .iter()
                .map(|lc| WorldCapsuleSeg {
                    start: frame_transform_point(&world[lc.bone_index], lc.local_start),
                    end: frame_transform_point(&world[lc.bone_index], lc.local_end),
                    radius: lc.radius,
                })
                .collect()
        };

        let mut capsule_collisions_resolved = 0usize;
        let step_once = |world: &[Frame],
                         p: &mut Vec<[f64; 3]>,
                         p_prev: &mut Vec<[f64; 3]>,
                         h: f64,
                         collisions: &mut usize| {
            let world_caps = eval_world_capsules(world);

            // Compute target animated positions for pose-restore spring force.
            let mut p_anim: Vec<[f64; 3]> = Vec::with_capacity(m + 1);
            for &bi in &bone_indices {
                p_anim.push(world[bi].translation.map(f64::from));
            }
            p_anim.push(frame_transform_point(
                &world[bone_indices[m - 1]],
                rest_tip_local[m - 1],
            ));

            // Pin root particle to driving bone world origin.
            p[0] = p_anim[0];
            p_prev[0] = p_anim[0];

            // Verlet integration step for free particles 1..=m.
            let h2 = h * h;
            let restore_k = stiffness * 24.0;
            for i in 1..=m {
                let cur = p[i];
                let vel = scale3(sub3(cur, p_prev[i]), 1.0 - damping);
                let restore = scale3(sub3(p_anim[i], cur), restore_k);
                let acc = add3(add3(grav, wind), restore);
                p_prev[i] = cur;
                p[i] = add3(add3(cur, vel), scale3(acc, h2));
            }

            // Iterative constraint projection: bone segment lengths, bend cone, and capsule push-out.
            for _ in 0..cfg.constraint_iterations {
                p[0] = p_anim[0];
                for i in 0..m {
                    let parent_dir = if i == 0 {
                        normalize3_or(sub3(p_anim[1], p_anim[0]), fallback_dir)
                    } else {
                        normalize3_or(sub3(p[i], p[i - 1]), fallback_dir)
                    };
                    let mut seg_dir = normalize3_or(sub3(p[i + 1], p[i]), parent_dir);

                    // Clamp segment bend angle relative to parent segment direction.
                    let c = dot3(parent_dir, seg_dir).clamp(-1.0, 1.0);
                    if c < max_bend.cos() {
                        let axis = cross3(parent_dir, seg_dir);
                        if len3(axis) > 1e-9 {
                            let axis_u = normalize3_or(axis, [1.0, 0.0, 0.0]);
                            let side = normalize3_or(cross3(axis_u, parent_dir), seg_dir);
                            seg_dir = add3(
                                scale3(parent_dir, max_bend.cos()),
                                scale3(side, max_bend.sin()),
                            );
                        }
                    }

                    p[i + 1] = add3(p[i], scale3(seg_dir, seg_lengths[i]));
                    let (proj, res) = project_segment_outside_capsules(
                        p[i],
                        p[i + 1],
                        seg_lengths[i],
                        &world_caps,
                        particle_radius,
                        fallback_dir,
                    );
                    p[i + 1] = proj;
                    *collisions += res;
                }
            }
        };

        // Run warmup cycles so periodic clips reach steady-state trailing equilibrium.
        let cycles = cfg.warmup_cycles.max(1);
        for _ in 0..cycles {
            if key_count == 1 {
                let h = 1.0 / (60.0 * cfg.substeps.min(4) as f64);
                for _ in 0..(60 * cfg.substeps.min(4)) {
                    step_once(
                        &world0,
                        &mut p,
                        &mut p_prev,
                        h,
                        &mut capsule_collisions_resolved,
                    );
                    total_substeps += 1;
                }
            } else {
                for k in 1..key_count {
                    let dt = f64::from((clip.keys[k].time - clip.keys[k - 1].time).max(1e-4));
                    let h = dt / cfg.substeps as f64;
                    for s in 1..=cfg.substeps {
                        let alpha = s as f64 / cfg.substeps as f64;
                        let interp =
                            interpolate_locals(&base_key_locals[k - 1], &base_key_locals[k], alpha);
                        let world = compute_world_frames(skin, &interp);
                        step_once(
                            &world,
                            &mut p,
                            &mut p_prev,
                            h,
                            &mut capsule_collisions_resolved,
                        );
                        total_substeps += 1;
                    }
                }
            }
        }

        // Record final pass particle trajectories at each keyframe.
        let mut recorded_particles: Vec<Vec<[f64; 3]>> = Vec::with_capacity(key_count);
        if key_count == 1 {
            recorded_particles.push(p.clone());
        } else {
            recorded_particles.push(p.clone());
            for k in 1..key_count {
                let dt = f64::from((clip.keys[k].time - clip.keys[k - 1].time).max(1e-4));
                let h = dt / cfg.substeps as f64;
                for s in 1..=cfg.substeps {
                    let alpha = s as f64 / cfg.substeps as f64;
                    let interp =
                        interpolate_locals(&base_key_locals[k - 1], &base_key_locals[k], alpha);
                    let world = compute_world_frames(skin, &interp);
                    step_once(
                        &world,
                        &mut p,
                        &mut p_prev,
                        h,
                        &mut capsule_collisions_resolved,
                    );
                    total_substeps += 1;
                }
                recorded_particles.push(p.clone());
            }
        }

        // Bake solved particle trajectories into exact orthonormal local bone rotations!
        let mut max_tip_displacement = 0.0_f64;
        let mut max_penetration_after = 0.0_f64;

        for k in 0..key_count {
            let world_ref = compute_world_frames(skin, &base_key_locals[k]);
            let anim_tip =
                frame_transform_point(&world_ref[bone_indices[m - 1]], rest_tip_local[m - 1]);
            let world_caps = eval_world_capsules(&world_ref);
            let pts = &recorded_particles[k];

            for i in 0..m {
                let bi = bone_indices[i];
                let world_now = compute_world_frames(skin, &out_key_locals[k]);
                let parent_rot = match skin.bones[bi].parent {
                    Some(pi) => mat3_f64(world_now[pi as usize].rotation),
                    None => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                };
                let bone_origin = world_now[bi].translation.map(f64::from);

                // Project target child point relative to actual FK bone origin so there is zero
                // accumulated drift and zero capsule penetration after exact rigid rotation!
                let (safe_target, res) = project_segment_outside_capsules(
                    bone_origin,
                    pts[i + 1],
                    seg_lengths[i],
                    &world_caps,
                    particle_radius,
                    fallback_dir,
                );
                capsule_collisions_resolved += res;

                let base_world_rot =
                    mat3_mul(parent_rot, mat3_f64(skin.bones[bi].rest_local.rotation));
                let rest_dir_world =
                    normalize3_or(mat3_vec(base_world_rot, rest_tip_local[i]), fallback_dir);
                let target_dir_world =
                    normalize3_or(sub3(safe_target, bone_origin), rest_dir_world);

                let q_delta = quat_from_two_unit_vectors(rest_dir_world, target_dir_world);
                let new_world_rot = mat3_mul(mat3_from_quat(q_delta), base_world_rot);
                let new_local_rot = mat3_mul(mat3_transpose(parent_rot), new_world_rot);

                out_key_locals[k][bi] = Frame {
                    translation: skin.bones[bi].rest_local.translation,
                    rotation: orthonormal_mat3_f32(new_local_rot),
                };
            }

            // Verify final baked chain bone positions + virtual tip against every world capsule.
            let world_post = compute_world_frames(skin, &out_key_locals[k]);
            let baked_tip =
                frame_transform_point(&world_post[bone_indices[m - 1]], rest_tip_local[m - 1]);
            max_tip_displacement = max_tip_displacement.max(len3(sub3(baked_tip, anim_tip)));

            for i in 1..m {
                let bp = world_post[bone_indices[i]].translation.map(f64::from);
                for cap in &world_caps {
                    max_penetration_after = max_penetration_after.max(capsule_penetration_depth(
                        bp,
                        cap,
                        particle_radius,
                    ));
                }
            }
            for cap in &world_caps {
                max_penetration_after = max_penetration_after.max(capsule_penetration_depth(
                    baked_tip,
                    cap,
                    particle_radius,
                ));
            }
        }

        chain_stats.push(ClothChainStats {
            name: cfg.name.clone(),
            bone_count: m,
            max_tip_displacement: max_tip_displacement as f32,
            capsule_collisions_resolved,
            max_penetration_after: max_penetration_after as f32,
        });
    }

    let mut out_keys = Vec::with_capacity(key_count);
    for (k, src_key) in clip.keys.iter().enumerate() {
        let pose = Pose {
            local_transforms: out_key_locals[k].clone(),
            morph_weights: src_key.pose.morph_weights.clone(),
        };
        validate_pose(skin, &pose)?;
        out_keys.push(PoseKey {
            time: src_key.time,
            pose,
        });
    }

    let out_clip = Clip {
        name: clip.name.clone(),
        keys: out_keys,
        events: clip.events.clone(),
    };
    let report = ClothSimReport {
        clip_name: clip.name.clone(),
        keyframe_count: key_count,
        total_substeps,
        chains: chain_stats,
    };
    Ok((out_clip, report))
}
