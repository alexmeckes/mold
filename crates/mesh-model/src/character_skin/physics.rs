//! Per-bone ragdoll/hitbox capsule fitting, continuous clip evaluation & pose blending,
//! root-motion extraction, and exact analytic two-bone inverse kinematics.
use super::{
    Bone, Clip, Definition, MAX_BONES, MAX_KEYS, Pose, PoseKey, skin_frames, sub, valid_name,
    validate_frame, world64,
};
use crate::{ModelError, PolyMesh, assembly::Frame, cross, dot, invalid};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

pub use mold_runtime::{BoneCapsule, JointLimit, TwoBoneIkResult};

/// Configuration for [`fit_ragdoll_capsules`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct RagdollOptions {
    /// Material density in kg/m^3 (default `985.0`, must be finite and `> 0.0`).
    pub density_kg_per_m3: f32,
    /// Minimum vertex bone weight required to contribute to a bone's tight capsule.
    pub min_weight_threshold: f32,
    /// Extra radial padding added to fitted capsules (must be finite and `>= 0.0`).
    pub radius_padding: f32,
    /// Minimum allowed capsule radius (must be finite and `> 0.0`).
    pub min_radius: f32,
}

impl Default for RagdollOptions {
    fn default() -> Self {
        Self {
            density_kg_per_m3: 985.0,
            min_weight_threshold: 0.2,
            radius_padding: 0.005,
            min_radius: 0.02,
        }
    }
}

/// Complete ragdoll / hitbox specification for a skinned skeleton.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct RagdollSpec {
    /// Per-bone capsules ordered deterministically by `bone_index`.
    pub capsules: Vec<BoneCapsule>,
    /// Total estimated mass across all bone capsules in kilograms.
    pub total_mass_kg: f32,
}

/// Extracted root-bone displacement summary across an animation clip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct RootMotionDelta {
    /// Net `[dx, dy, dz]` displacement from the first keyframe to the last.
    pub total_translation: [f32; 3],
    /// Net horizontal XY displacement magnitude in Mold Z-up coordinates.
    pub horizontal_distance: f32,
    /// Net vertical Z displacement delta.
    pub vertical_delta: f32,
    /// Total clip duration in seconds (`last_time - first_time`).
    pub duration_sec: f32,
    /// Per-keyframe `(time_sec, translation_delta_from_start)` samples.
    pub key_deltas: Vec<(f32, [f32; 3])>,
}

/// Result of separating root horizontal motion from a clip into an in-place clip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct RootMotionResult {
    /// Clip with root bone horizontal XY translation locked to key 0.
    pub in_place_clip: Clip,
    /// Extracted root-motion displacement summary.
    pub motion: RootMotionDelta,
}

#[inline]
fn norm_f64(v: [f64; 3]) -> f64 {
    dot(v, v).sqrt()
}

#[inline]
fn scale_f64(v: [f64; 3], s: f64) -> [f64; 3] {
    [v[0] * s, v[1] * s, v[2] * s]
}

#[inline]
fn add_f64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn quat_normalize_f64(q: [f64; 4]) -> [f64; 4] {
    let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if len > 1e-15 && len.is_finite() {
        [q[0] / len, q[1] / len, q[2] / len, q[3] / len]
    } else {
        [0.0, 0.0, 0.0, 1.0]
    }
}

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

fn mat3_from_quat_f64(q: [f64; 4]) -> [[f64; 3]; 3] {
    let [x, y, z, w] = quat_normalize_f64(q);
    [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y - z * w),
            2.0 * (x * z + y * w),
        ],
        [
            2.0 * (x * y + z * w),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z - x * w),
        ],
        [
            2.0 * (x * z - y * w),
            2.0 * (y * z + x * w),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ]
}

fn quat_slerp_f64(q0: [f64; 4], q1: [f64; 4], t: f64) -> [f64; 4] {
    let a = quat_normalize_f64(q0);
    let mut b = quat_normalize_f64(q1);
    let mut d = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
    if d < 0.0 {
        b = [-b[0], -b[1], -b[2], -b[3]];
        d = -d;
    }
    let d = d.min(1.0);
    if d > 0.999_999_5 {
        return quat_normalize_f64([
            a[0] + t * (b[0] - a[0]),
            a[1] + t * (b[1] - a[1]),
            a[2] + t * (b[2] - a[2]),
            a[3] + t * (b[3] - a[3]),
        ]);
    }
    let theta_0 = d.acos();
    let sin_theta_0 = theta_0.sin();
    let theta = theta_0 * t;
    let s0 = (theta_0 - theta).sin() / sin_theta_0;
    let s1 = theta.sin() / sin_theta_0;
    quat_normalize_f64([
        s0 * a[0] + s1 * b[0],
        s0 * a[1] + s1 * b[1],
        s0 * a[2] + s1 * b[2],
        s0 * a[3] + s1 * b[3],
    ])
}

fn blend_frame(fa: &Frame, fb: &Frame, alpha: f64) -> Result<Frame, ModelError> {
    validate_frame(fa)?;
    validate_frame(fb)?;
    if alpha == 0.0 {
        return Ok(fa.clone());
    }
    if alpha == 1.0 {
        return Ok(fb.clone());
    }
    let translation = std::array::from_fn(|i| {
        ((1.0 - alpha) * f64::from(fa.translation[i]) + alpha * f64::from(fb.translation[i])) as f32
    });
    let qa = quat_from_mat3_f64(fa.rotation.map(|row| row.map(f64::from)));
    let qb = quat_from_mat3_f64(fb.rotation.map(|row| row.map(f64::from)));
    let q = quat_slerp_f64(qa, qb, alpha);
    let rotation = mat3_from_quat_f64(q).map(|row| row.map(|v| v as f32));
    let out = Frame {
        translation,
        rotation,
    };
    validate_frame(&out)?;
    Ok(out)
}

fn blend_morph_weights(
    morph_a: &BTreeMap<String, f32>,
    morph_b: &BTreeMap<String, f32>,
    alpha: f64,
) -> Result<BTreeMap<String, f32>, ModelError> {
    let mut keys: BTreeSet<&str> = BTreeSet::new();
    for k in morph_a.keys() {
        keys.insert(k.as_str());
    }
    for k in morph_b.keys() {
        keys.insert(k.as_str());
    }
    let mut out = BTreeMap::new();
    for k in keys {
        let wa = morph_a.get(k).copied().unwrap_or(0.0);
        let wb = morph_b.get(k).copied().unwrap_or(0.0);
        if !wa.is_finite() || !wb.is_finite() {
            return Err(invalid("pose morph weights must be finite"));
        }
        let w = ((1.0 - alpha) * f64::from(wa) + alpha * f64::from(wb)) as f32;
        if !w.is_finite() {
            return Err(invalid("blended morph weight must be finite"));
        }
        out.insert(k.to_owned(), w);
    }
    Ok(out)
}

fn dominant_eigenvector_sym3(mut a: [[f64; 3]; 3]) -> Option<[f64; 3]> {
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    const PAIRS: [(usize, usize); 3] = [(0, 1), (0, 2), (1, 2)];
    for _ in 0..24 {
        let mut max_off = 0.0f64;
        for &(p, q) in &PAIRS {
            let apq = a[p][q];
            max_off = max_off.max(apq.abs());
            if apq.abs() <= 1e-15 {
                continue;
            }
            let tau = (a[q][q] - a[p][p]) / (2.0 * apq);
            let t = if tau >= 0.0 {
                1.0 / (tau + (1.0 + tau * tau).sqrt())
            } else {
                -1.0 / (-tau + (1.0 + tau * tau).sqrt())
            };
            let c = 1.0 / (1.0 + t * t).sqrt();
            let s = t * c;
            let r = 3 - p - q;
            let app = a[p][p] - t * apq;
            let aqq = a[q][q] + t * apq;
            let apr = a[p][r];
            let aqr = a[q][r];
            a[p][p] = app;
            a[q][q] = aqq;
            a[p][q] = 0.0;
            a[q][p] = 0.0;
            let new_pr = c * apr - s * aqr;
            let new_qr = s * apr + c * aqr;
            a[p][r] = new_pr;
            a[r][p] = new_pr;
            a[q][r] = new_qr;
            a[r][q] = new_qr;
            for row in &mut v {
                let vip = row[p];
                let viq = row[q];
                row[p] = c * vip - s * viq;
                row[q] = s * vip + c * viq;
            }
        }
        if max_off <= 1e-15 {
            break;
        }
    }
    let mut best = 0usize;
    if a[1][1] > a[best][best] {
        best = 1;
    }
    if a[2][2] > a[best][best] {
        best = 2;
    }
    if !a[best][best].is_finite() || a[best][best] <= 1e-12 {
        return None;
    }
    let axis = [v[0][best], v[1][best], v[2][best]];
    let len = norm_f64(axis);
    (len > 1e-12).then(|| scale_f64(axis, 1.0 / len))
}

fn principal_axis_of_weighted_points(points: &[([f64; 3], f64)]) -> Option<([f64; 3], [f64; 3])> {
    if points.is_empty() {
        return None;
    }
    let mut total_w = 0.0f64;
    let mut mean = [0.0f64; 3];
    for &(p, w) in points {
        total_w += w;
        mean[0] += w * p[0];
        mean[1] += w * p[1];
        mean[2] += w * p[2];
    }
    if total_w <= 1e-15 || !total_w.is_finite() {
        return None;
    }
    mean = scale_f64(mean, 1.0 / total_w);

    let mut cov = [[0.0f64; 3]; 3];
    for &(p, w) in points {
        let d = sub(p, mean);
        let nw = w / total_w;
        for (row, &di) in cov.iter_mut().zip(&d) {
            for (cell, &dj) in row.iter_mut().zip(&d) {
                *cell += nw * di * dj;
            }
        }
    }
    dominant_eigenvector_sym3(cov).map(|axis| (axis, mean))
}

fn anatomical_joint_limit(bone_name: &str) -> JointLimit {
    let lower = bone_name.to_ascii_lowercase();
    if lower.contains("knee") || lower.contains("shin") || lower.contains("calf") {
        JointLimit {
            swing_x_rad: 2.10,
            swing_y_rad: 0.10,
            twist_min_rad: -0.15,
            twist_max_rad: 0.15,
            damping: 0.30,
        }
    } else if lower.contains("elbow") || lower.contains("forearm") {
        JointLimit {
            swing_x_rad: 2.30,
            swing_y_rad: 0.12,
            twist_min_rad: -0.35,
            twist_max_rad: 0.35,
            damping: 0.25,
        }
    } else if lower.contains("hinge") || lower.contains("lid") {
        JointLimit {
            swing_x_rad: 2.00,
            swing_y_rad: 0.05,
            twist_min_rad: -0.05,
            twist_max_rad: 0.05,
            damping: 0.20,
        }
    } else if lower.contains("spine")
        || lower.contains("chest")
        || lower.contains("torso")
        || lower.contains("pelvis")
        || lower.contains("waist")
    {
        JointLimit {
            swing_x_rad: 0.55,
            swing_y_rad: 0.45,
            twist_min_rad: -0.45,
            twist_max_rad: 0.45,
            damping: 0.45,
        }
    } else if lower.contains("neck") || lower.contains("head") {
        JointLimit {
            swing_x_rad: 0.70,
            swing_y_rad: 0.65,
            twist_min_rad: -0.95,
            twist_max_rad: 0.95,
            damping: 0.35,
        }
    } else if lower.contains("jaw") {
        JointLimit {
            swing_x_rad: 0.55,
            swing_y_rad: 0.12,
            twist_min_rad: -0.05,
            twist_max_rad: 0.05,
            damping: 0.25,
        }
    } else if lower.contains("eye") {
        JointLimit {
            swing_x_rad: 0.45,
            swing_y_rad: 0.55,
            twist_min_rad: -0.10,
            twist_max_rad: 0.10,
            damping: 0.15,
        }
    } else if lower.contains("clavicle") {
        JointLimit {
            swing_x_rad: 0.45,
            swing_y_rad: 0.45,
            twist_min_rad: -0.25,
            twist_max_rad: 0.25,
            damping: 0.40,
        }
    } else if lower.contains("shoulder")
        || lower.contains("upper_arm")
        || lower.contains("upperarm")
        || lower.contains("arm")
    {
        JointLimit {
            swing_x_rad: 1.55,
            swing_y_rad: 1.35,
            twist_min_rad: -1.10,
            twist_max_rad: 1.10,
            damping: 0.30,
        }
    } else if lower.contains("hip")
        || lower.contains("thigh")
        || lower.contains("upper_leg")
        || lower.contains("upperleg")
        || lower.contains("leg")
    {
        JointLimit {
            swing_x_rad: 1.35,
            swing_y_rad: 0.95,
            twist_min_rad: -0.70,
            twist_max_rad: 0.70,
            damping: 0.35,
        }
    } else if lower.contains("wrist") || lower.contains("hand") {
        JointLimit {
            swing_x_rad: 1.05,
            swing_y_rad: 0.55,
            twist_min_rad: -0.60,
            twist_max_rad: 0.60,
            damping: 0.20,
        }
    } else if lower.contains("ankle") || lower.contains("foot") {
        JointLimit {
            swing_x_rad: 0.75,
            swing_y_rad: 0.35,
            twist_min_rad: -0.35,
            twist_max_rad: 0.35,
            damping: 0.25,
        }
    } else {
        JointLimit {
            swing_x_rad: 0.85,
            swing_y_rad: 0.85,
            twist_min_rad: -0.60,
            twist_max_rad: 0.60,
            damping: 0.30,
        }
    }
}

fn validate_bones_for_eval(bones: &[Bone]) -> Result<(), ModelError> {
    if bones.is_empty() || bones.len() > MAX_BONES {
        return Err(invalid("skeleton requires 1..=256 bones"));
    }
    for (i, b) in bones.iter().enumerate() {
        validate_frame(&b.rest_local)?;
        if b.parent.is_some_and(|p| p as usize >= i) {
            return Err(invalid("bone parents must strictly precede children"));
        }
    }
    Ok(())
}

fn validate_clip_keys(clip: &Clip, bone_count: Option<usize>) -> Result<(), ModelError> {
    if clip.keys.is_empty() {
        return Err(invalid("clip requires at least one keyframe"));
    }
    for key in &clip.keys {
        if !key.time.is_finite() || key.time < 0.0 {
            return Err(invalid("clip key times must be finite and nonnegative"));
        }
        if let Some(expected) = bone_count
            && !key.pose.local_transforms.is_empty()
            && key.pose.local_transforms.len() != expected
        {
            return Err(invalid(
                "clip key pose local_transforms must be empty or match bone count",
            ));
        }
    }
    if clip.keys.windows(2).any(|w| w[0].time >= w[1].time) {
        return Err(invalid("clip key times must be strictly increasing"));
    }
    Ok(())
}

fn pose_frame<'a>(bones: &'a [Bone], pose: &'a Pose, bone_index: usize) -> &'a Frame {
    pose.local_transforms
        .get(bone_index)
        .unwrap_or(&bones[bone_index].rest_local)
}

/// Auto-fits tight rest-space ragdoll/hitbox capsules and anatomical joint limits for every bone.
pub fn fit_ragdoll_capsules(
    mesh: &PolyMesh,
    skin: &Definition,
    options: &RagdollOptions,
) -> Result<RagdollSpec, ModelError> {
    if !options.density_kg_per_m3.is_finite() || options.density_kg_per_m3 <= 0.0 {
        return Err(invalid(
            "ragdoll density_kg_per_m3 must be finite and positive",
        ));
    }
    if !options.min_weight_threshold.is_finite()
        || !(0.0..=1.0).contains(&options.min_weight_threshold)
    {
        return Err(invalid(
            "ragdoll min_weight_threshold must be finite in 0.0..=1.0",
        ));
    }
    if !options.radius_padding.is_finite() || options.radius_padding < 0.0 {
        return Err(invalid(
            "ragdoll radius_padding must be finite and nonnegative",
        ));
    }
    if !options.min_radius.is_finite() || options.min_radius <= 0.0 {
        return Err(invalid("ragdoll min_radius must be finite and positive"));
    }
    if mesh.vertices.is_empty() {
        return Err(invalid("fit_ragdoll_capsules requires a non-empty mesh"));
    }
    validate_bones_for_eval(&skin.bones)?;
    if skin.weights.len() != mesh.vertices.len() {
        return Err(invalid(
            "fit_ragdoll_capsules requires skin weights matching mesh vertex count",
        ));
    }

    let bone_count = skin.bones.len();
    let rest_worlds = world64(skin, &Pose::default());
    let heads: Vec<[f64; 3]> = rest_worlds.iter().map(|f| f.translation).collect();

    let mut children: Vec<Vec<usize>> = vec![Vec::new(); bone_count];
    for (i, bone) in skin.bones.iter().enumerate() {
        if let Some(parent) = bone.parent {
            children[parent as usize].push(i);
        }
    }

    let mut bone_verts: Vec<Vec<([f64; 3], f64)>> = vec![Vec::new(); bone_count];
    for (pos, influences) in mesh.vertices.values().zip(&skin.weights) {
        if pos.iter().any(|c| !c.is_finite()) {
            return Err(invalid(
                "fit_ragdoll_capsules requires finite vertex positions",
            ));
        }
        let p = pos.map(f64::from);
        for inf in influences {
            let b = inf.bone as usize;
            if b >= bone_count || !inf.weight.is_finite() || inf.weight < 0.0 {
                return Err(invalid(
                    "fit_ragdoll_capsules encountered invalid skin influence",
                ));
            }
            if inf.weight >= options.min_weight_threshold {
                bone_verts[b].push((p, f64::from(inf.weight)));
            }
        }
    }

    let density = f64::from(options.density_kg_per_m3);
    let padding = f64::from(options.radius_padding);
    let min_radius = f64::from(options.min_radius);
    let mut capsules = Vec::with_capacity(bone_count);
    let mut total_mass_f64 = 0.0f64;

    for (b, bone) in skin.bones.iter().enumerate() {
        let head = heads[b];
        let parent_bone = bone.parent.map(|p| p as usize);

        // Determine bone axis direction and optional mean child span.
        let mut child_span = 0.0f64;
        let mut axis: Option<[f64; 3]> = None;

        if !children[b].is_empty() {
            let mut mean_child = [0.0f64; 3];
            let inv_count = 1.0 / (children[b].len() as f64);
            for &c in &children[b] {
                mean_child = add_f64(mean_child, heads[c]);
            }
            mean_child = scale_f64(mean_child, inv_count);
            let to_child = sub(mean_child, head);
            let len = norm_f64(to_child);
            if len > 1e-9 {
                axis = Some(scale_f64(to_child, 1.0 / len));
                child_span = len;
            }
        }

        if axis.is_none() {
            if let Some((mut principal, mean)) = principal_axis_of_weighted_points(&bone_verts[b]) {
                let to_mean = sub(mean, head);
                if norm_f64(to_mean) > 1e-9 {
                    if dot(principal, to_mean) < 0.0 {
                        principal = scale_f64(principal, -1.0);
                    }
                } else if let Some(p) = parent_bone {
                    let from_parent = sub(head, heads[p]);
                    if dot(principal, from_parent) < 0.0 {
                        principal = scale_f64(principal, -1.0);
                    }
                }
                axis = Some(principal);
            } else if !bone_verts[b].is_empty() {
                let mut total_w = 0.0f64;
                let mut mean = [0.0f64; 3];
                for &(pt, w) in &bone_verts[b] {
                    total_w += w;
                    mean = add_f64(mean, scale_f64(pt, w));
                }
                if total_w > 1e-15 {
                    let to_mean = sub(scale_f64(mean, 1.0 / total_w), head);
                    let len = norm_f64(to_mean);
                    if len > 1e-9 {
                        axis = Some(scale_f64(to_mean, 1.0 / len));
                    }
                }
            }
        }

        let dir = axis.unwrap_or_else(|| {
            if let Some(p) = parent_bone {
                let from_parent = sub(head, heads[p]);
                let len = norm_f64(from_parent);
                if len > 1e-9 {
                    return scale_f64(from_parent, 1.0 / len);
                }
            }
            [0.0, 0.0, 1.0]
        });

        let (start_f64, end_f64, radius_f64) = if !bone_verts[b].is_empty() {
            let mut t_min = f64::INFINITY;
            let mut t_max = f64::NEG_INFINITY;
            let mut r_max = 0.0f64;
            for &(pt, _) in &bone_verts[b] {
                let rel = sub(pt, head);
                let t = dot(rel, dir);
                let proj = scale_f64(dir, t);
                let perp = sub(rel, proj);
                let r = norm_f64(perp);
                t_min = t_min.min(t);
                t_max = t_max.max(t);
                r_max = r_max.max(r);
            }
            let start = add_f64(head, scale_f64(dir, t_min));
            let end = add_f64(head, scale_f64(dir, t_max));
            let radius = (r_max + padding).max(min_radius);
            (start, end, radius)
        } else if child_span > 1e-9 {
            let start = head;
            let end = add_f64(head, scale_f64(dir, child_span));
            let radius = (min_radius + padding).max(min_radius);
            (start, end, radius)
        } else {
            let radius = (min_radius + padding).max(min_radius);
            (head, head, radius)
        };

        let height = norm_f64(sub(end_f64, start_f64));
        let volume = PI * radius_f64 * radius_f64 * height + (4.0 / 3.0) * PI * radius_f64.powi(3);
        let mass_kg = (volume * density).max(0.05) as f32;
        total_mass_f64 += f64::from(mass_kg);

        let joint_limit = parent_bone.map(|_| anatomical_joint_limit(&bone.name));
        capsules.push(BoneCapsule {
            bone_index: b,
            bone_name: bone.name.clone(),
            parent_bone,
            start: start_f64.map(|v| v as f32),
            end: end_f64.map(|v| v as f32),
            radius: radius_f64 as f32,
            mass_kg,
            joint_limit,
        });
    }

    Ok(RagdollSpec {
        capsules,
        total_mass_kg: total_mass_f64 as f32,
    })
}

/// Evaluates a [`Clip`] continuously at `time_sec` by SLERPing bone rotations and LERPing
/// translations and morph weights.
pub fn evaluate_clip_pose(
    bones: &[Bone],
    clip: &Clip,
    time_sec: f32,
    looping: bool,
) -> Result<Pose, ModelError> {
    if !time_sec.is_finite() {
        return Err(invalid("evaluate_clip_pose time_sec must be finite"));
    }
    validate_bones_for_eval(bones)?;
    validate_clip_keys(clip, Some(bones.len()))?;

    let first = &clip.keys[0];
    let last = clip.keys.last().unwrap();
    if clip.keys.len() == 1 {
        let local_transforms = (0..bones.len())
            .map(|i| {
                let f = pose_frame(bones, &first.pose, i);
                validate_frame(f)?;
                Ok(f.clone())
            })
            .collect::<Result<Vec<_>, ModelError>>()?;
        let morph_weights =
            blend_morph_weights(&first.pose.morph_weights, &first.pose.morph_weights, 0.0)?;
        return Ok(Pose {
            local_transforms,
            morph_weights,
        });
    }

    let first_t = f64::from(first.time);
    let last_t = f64::from(last.time);
    let duration = last_t - first_t;
    let eval_t = if looping && duration > 0.0 {
        first_t + (f64::from(time_sec) - first_t).rem_euclid(duration)
    } else {
        f64::from(time_sec).clamp(first_t, last_t)
    };

    let (k0, k1, alpha) = if eval_t <= first_t {
        (first, first, 0.0)
    } else if eval_t >= last_t {
        (last, last, 0.0)
    } else {
        let idx = clip
            .keys
            .partition_point(|k| f64::from(k.time) <= eval_t)
            .clamp(1, clip.keys.len() - 1);
        let k0 = &clip.keys[idx - 1];
        let k1 = &clip.keys[idx];
        let span = f64::from(k1.time) - f64::from(k0.time);
        let t = if span > 0.0 {
            ((eval_t - f64::from(k0.time)) / span).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (k0, k1, t)
    };

    let mut local_transforms = Vec::with_capacity(bones.len());
    for i in 0..bones.len() {
        let fa = pose_frame(bones, &k0.pose, i);
        let fb = pose_frame(bones, &k1.pose, i);
        local_transforms.push(blend_frame(fa, fb, alpha)?);
    }
    let morph_weights = blend_morph_weights(&k0.pose.morph_weights, &k1.pose.morph_weights, alpha)?;

    Ok(Pose {
        local_transforms,
        morph_weights,
    })
}

/// Blends two resolved poses uniformly with factor `alpha` in `0.0..=1.0`.
pub fn blend_poses(pose_a: &Pose, pose_b: &Pose, alpha: f32) -> Result<Pose, ModelError> {
    blend_poses_masked(pose_a, pose_b, &BTreeMap::new(), alpha)
}

/// Blends two resolved poses with per-bone blend overrides in `bone_alphas` and `default_alpha`
/// for unspecified bones and morph targets.
pub fn blend_poses_masked(
    pose_a: &Pose,
    pose_b: &Pose,
    bone_alphas: &BTreeMap<usize, f32>,
    default_alpha: f32,
) -> Result<Pose, ModelError> {
    if !default_alpha.is_finite() || !(0.0..=1.0).contains(&default_alpha) {
        return Err(invalid(
            "blend_poses default_alpha must be finite in 0.0..=1.0",
        ));
    }
    if pose_a.local_transforms.len() != pose_b.local_transforms.len() {
        return Err(invalid(
            "blend_poses requires matching local_transforms bone counts",
        ));
    }
    let bone_count = pose_a.local_transforms.len();
    for (&bone_idx, &w) in bone_alphas {
        if bone_idx >= bone_count {
            return Err(invalid(format!(
                "blend_poses_masked bone index {bone_idx} out of bounds for {bone_count} bones"
            )));
        }
        if !w.is_finite() || !(0.0..=1.0).contains(&w) {
            return Err(invalid(
                "blend_poses_masked bone alpha must be finite in 0.0..=1.0",
            ));
        }
    }

    let mut local_transforms = Vec::with_capacity(bone_count);
    for (i, (fa, fb)) in pose_a
        .local_transforms
        .iter()
        .zip(&pose_b.local_transforms)
        .enumerate()
    {
        let w = f64::from(bone_alphas.get(&i).copied().unwrap_or(default_alpha));
        local_transforms.push(blend_frame(fa, fb, w)?);
    }
    let morph_weights = blend_morph_weights(
        &pose_a.morph_weights,
        &pose_b.morph_weights,
        f64::from(default_alpha),
    )?;

    Ok(Pose {
        local_transforms,
        morph_weights,
    })
}

/// Resamples and blends two clips over normalized phase `u in [0, 1]` into a new deterministic
/// [`Clip`] with `sample_count >= 2` keyframes.
pub fn blend_clips_to_clip(
    bones: &[Bone],
    clip_a: &Clip,
    clip_b: &Clip,
    alpha: f32,
    name: impl Into<String>,
    sample_count: usize,
) -> Result<Clip, ModelError> {
    let name = name.into();
    valid_name(&name)?;
    if !alpha.is_finite() || !(0.0..=1.0).contains(&alpha) {
        return Err(invalid(
            "blend_clips_to_clip alpha must be finite in 0.0..=1.0",
        ));
    }
    if !(2..=MAX_KEYS).contains(&sample_count) {
        return Err(invalid(format!(
            "blend_clips_to_clip sample_count must be in 2..={MAX_KEYS}"
        )));
    }
    validate_bones_for_eval(bones)?;
    validate_clip_keys(clip_a, Some(bones.len()))?;
    validate_clip_keys(clip_b, Some(bones.len()))?;

    let start_a = f64::from(clip_a.keys[0].time);
    let dur_a = f64::from(clip_a.keys.last().unwrap().time) - start_a;
    let start_b = f64::from(clip_b.keys[0].time);
    let dur_b = f64::from(clip_b.keys.last().unwrap().time) - start_b;

    let a = f64::from(alpha);
    let duration = (1.0 - a) * dur_a + a * dur_b;
    if !duration.is_finite() || duration <= 0.0 {
        return Err(invalid(
            "blend_clips_to_clip requires a positive blended clip duration",
        ));
    }

    let denom = (sample_count - 1) as f64;
    let mut keys: Vec<PoseKey> = Vec::with_capacity(sample_count);
    for i in 0..sample_count {
        let u = i as f64 / denom;
        let time = if i == 0 {
            0.0
        } else if i == sample_count - 1 {
            duration as f32
        } else {
            (duration * u) as f32
        };
        if let Some(prev) = keys.last()
            && time <= prev.time
        {
            return Err(invalid(
                "blend_clips_to_clip duration is too small for strictly increasing f32 timestamps",
            ));
        }

        let ta = (start_a + u * dur_a) as f32;
        let tb = (start_b + u * dur_b) as f32;
        let pose_a = evaluate_clip_pose(bones, clip_a, ta, false)?;
        let pose_b = evaluate_clip_pose(bones, clip_b, tb, false)?;
        let pose = blend_poses(&pose_a, &pose_b, alpha)?;
        keys.push(PoseKey { time, pose });
    }

    Ok(Clip { name, keys })
}

/// Extracts root-bone displacement across `clip` and returns an in-place clip with the root
/// bone's horizontal XY translation removed relative to key 0 (Mold Z-up).
pub fn extract_root_motion(
    clip: &Clip,
    root_bone_index: usize,
) -> Result<RootMotionResult, ModelError> {
    validate_clip_keys(clip, None)?;

    let duration_sec =
        (f64::from(clip.keys.last().unwrap().time) - f64::from(clip.keys[0].time)) as f32;

    if clip.keys.iter().all(|k| k.pose.local_transforms.is_empty()) {
        let key_deltas = clip.keys.iter().map(|k| (k.time, [0.0; 3])).collect();
        return Ok(RootMotionResult {
            in_place_clip: clip.clone(),
            motion: RootMotionDelta {
                total_translation: [0.0; 3],
                horizontal_distance: 0.0,
                vertical_delta: 0.0,
                duration_sec,
                key_deltas,
            },
        });
    }

    for key in &clip.keys {
        if root_bone_index >= key.pose.local_transforms.len() {
            return Err(invalid(format!(
                "extract_root_motion root_bone_index {root_bone_index} out of bounds for key with {} transforms",
                key.pose.local_transforms.len()
            )));
        }
        validate_frame(&key.pose.local_transforms[root_bone_index])?;
    }

    let start_pos = clip.keys[0].pose.local_transforms[root_bone_index]
        .translation
        .map(f64::from);
    let mut in_place_keys = Vec::with_capacity(clip.keys.len());
    let mut key_deltas = Vec::with_capacity(clip.keys.len());
    let mut last_delta_f64 = [0.0f64; 3];

    for key in &clip.keys {
        let cur = key.pose.local_transforms[root_bone_index]
            .translation
            .map(f64::from);
        let delta = sub(cur, start_pos);
        last_delta_f64 = delta;
        key_deltas.push((key.time, delta.map(|v| v as f32)));

        let mut in_place_key = key.clone();
        let dst = &mut in_place_key.pose.local_transforms[root_bone_index].translation;
        dst[0] = start_pos[0] as f32;
        dst[1] = start_pos[1] as f32;
        in_place_keys.push(in_place_key);
    }

    let total_translation = last_delta_f64.map(|v| v as f32);
    let horizontal_distance = last_delta_f64[0].hypot(last_delta_f64[1]) as f32;
    let vertical_delta = last_delta_f64[2] as f32;

    Ok(RootMotionResult {
        in_place_clip: Clip {
            name: clip.name.clone(),
            keys: in_place_keys,
        },
        motion: RootMotionDelta {
            total_translation,
            horizontal_distance,
            vertical_delta,
            duration_sec,
            key_deltas,
        },
    })
}

/// Solves an exact analytic two-bone IK chain `(root -> mid -> end)` toward `target` bending in
/// the half-plane defined by `pole_dir`.
pub fn solve_two_bone_ik(
    root: [f32; 3],
    mid: [f32; 3],
    end: [f32; 3],
    target: [f32; 3],
    pole_dir: [f32; 3],
) -> Result<TwoBoneIkResult, ModelError> {
    Ok(mold_runtime::solve_two_bone_ik(
        root, mid, end, target, pole_dir,
    )?)
}

fn validate_joint_limit(lim: &JointLimit) -> Result<(), ModelError> {
    if !lim.swing_x_rad.is_finite()
        || lim.swing_x_rad < 0.0
        || !lim.swing_y_rad.is_finite()
        || lim.swing_y_rad < 0.0
        || !lim.twist_min_rad.is_finite()
        || !lim.twist_max_rad.is_finite()
        || lim.twist_min_rad > lim.twist_max_rad
        || !lim.damping.is_finite()
        || lim.damping < 0.0
    {
        return Err(invalid(
            "JointLimit requires finite nonnegative swing/damping and twist_min_rad <= twist_max_rad",
        ));
    }
    Ok(())
}

fn orthogonal_unit_vec_f64(v: [f64; 3]) -> [f64; 3] {
    let ref_axis = if v[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let c = cross(v, ref_axis);
    let len = norm_f64(c);
    if len > 1e-15 {
        scale_f64(c, 1.0 / len)
    } else {
        [0.0, 0.0, 1.0]
    }
}

fn quat_mul_f64(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    quat_normalize_f64([
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ])
}

fn quat_conj_f64(q: [f64; 4]) -> [f64; 4] {
    [-q[0], -q[1], -q[2], q[3]]
}

fn quat_from_axis_angle_f64(axis: [f64; 3], angle: f64) -> [f64; 4] {
    let half = 0.5 * angle;
    let (s, c) = half.sin_cos();
    quat_normalize_f64([axis[0] * s, axis[1] * s, axis[2] * s, c])
}

fn quat_rotate_vec_f64(q: [f64; 4], v: [f64; 3]) -> [f64; 3] {
    let m = mat3_from_quat_f64(q);
    std::array::from_fn(|i| m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2])
}

fn quat_from_two_unit_vectors_f64(from: [f64; 3], to: [f64; 3]) -> [f64; 4] {
    let c = dot(from, to).clamp(-1.0, 1.0);
    if c > 1.0 - 1e-12 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    if c < -1.0 + 1e-12 {
        let axis = orthogonal_unit_vec_f64(from);
        return [axis[0], axis[1], axis[2], 0.0];
    }
    let v = cross(from, to);
    quat_normalize_f64([v[0], v[1], v[2], 1.0 + c])
}

/// Clamps rotation `q` against elliptical swing cone `(swing_x_rad, swing_y_rad)` in local
/// orthonormal frame `(hinge_x, bend_y, bone_axis)` and twist interval `[twist_min, twist_max]`
/// around `bone_axis`. Returns `(clamped_quat, was_clamped)`.
fn clamp_quat_to_joint_limit(
    q: [f64; 4],
    bone_axis: [f64; 3],
    hinge_x: [f64; 3],
    bend_y: [f64; 3],
    limit: &JointLimit,
) -> ([f64; 4], bool) {
    let mut qn = quat_normalize_f64(q);
    if qn[3] < 0.0 {
        qn = [-qn[0], -qn[1], -qn[2], -qn[3]];
    }

    // Swing-twist decomposition: q = q_swing * q_twist where q_twist rotates about `bone_axis`.
    let qv = [qn[0], qn[1], qn[2]];
    let proj = dot(qv, bone_axis);
    let twist_raw = [
        bone_axis[0] * proj,
        bone_axis[1] * proj,
        bone_axis[2] * proj,
        qn[3],
    ];
    let twist_len = (twist_raw[0] * twist_raw[0]
        + twist_raw[1] * twist_raw[1]
        + twist_raw[2] * twist_raw[2]
        + twist_raw[3] * twist_raw[3])
        .sqrt();
    let q_twist = if twist_len > 1e-12 {
        [
            twist_raw[0] / twist_len,
            twist_raw[1] / twist_len,
            twist_raw[2] / twist_len,
            twist_raw[3] / twist_len,
        ]
    } else {
        [0.0, 0.0, 0.0, 1.0]
    };
    let mut q_swing = quat_mul_f64(qn, quat_conj_f64(q_twist));
    if q_swing[3] < 0.0 {
        q_swing = [-q_swing[0], -q_swing[1], -q_swing[2], -q_swing[3]];
    }

    // Clamp twist angle around bone_axis.
    let twist_sin = dot([q_twist[0], q_twist[1], q_twist[2]], bone_axis);
    let twist_angle = 2.0 * twist_sin.atan2(q_twist[3]);
    let t_min = f64::from(limit.twist_min_rad);
    let t_max = f64::from(limit.twist_max_rad);
    let clamped_twist = twist_angle.clamp(t_min, t_max);
    let twist_clamped = (clamped_twist - twist_angle).abs() > 1e-9;

    // Extract swing rotation vector in (hinge_x, bend_y) plane.
    let sv = [q_swing[0], q_swing[1], q_swing[2]];
    let sv_len = norm_f64(sv);
    let (mut sx, mut sy) = if sv_len > 1e-12 {
        let angle = 2.0 * sv_len.atan2(q_swing[3]);
        let axis = scale_f64(sv, 1.0 / sv_len);
        (angle * dot(axis, hinge_x), angle * dot(axis, bend_y))
    } else {
        (0.0, 0.0)
    };

    let lim_x = f64::from(limit.swing_x_rad);
    let lim_y = f64::from(limit.swing_y_rad);
    let mut swing_clamped = false;

    if lim_x <= 1e-12 && lim_y <= 1e-12 {
        if sx.abs() > 1e-9 || sy.abs() > 1e-9 {
            sx = 0.0;
            sy = 0.0;
            swing_clamped = true;
        }
    } else if lim_x <= 1e-12 {
        if sx.abs() > 1e-9 {
            sx = 0.0;
            swing_clamped = true;
        }
        let cy = sy.clamp(-lim_y, lim_y);
        if (cy - sy).abs() > 1e-9 {
            sy = cy;
            swing_clamped = true;
        }
    } else if lim_y <= 1e-12 {
        if sy.abs() > 1e-9 {
            sy = 0.0;
            swing_clamped = true;
        }
        let cx = sx.clamp(-lim_x, lim_x);
        if (cx - sx).abs() > 1e-9 {
            sx = cx;
            swing_clamped = true;
        }
    } else {
        let ellipse = (sx / lim_x).hypot(sy / lim_y);
        if ellipse > 1.0 + 1e-9 {
            sx /= ellipse;
            sy /= ellipse;
            swing_clamped = true;
        }
    }

    if !swing_clamped && !twist_clamped {
        return (qn, false);
    }

    let swing_vec = add_f64(scale_f64(hinge_x, sx), scale_f64(bend_y, sy));
    let swing_angle = norm_f64(swing_vec);
    let q_swing_clamped = if swing_angle > 1e-12 {
        quat_from_axis_angle_f64(scale_f64(swing_vec, 1.0 / swing_angle), swing_angle)
    } else {
        [0.0, 0.0, 0.0, 1.0]
    };
    let q_twist_clamped = quat_from_axis_angle_f64(bone_axis, clamped_twist);
    (quat_mul_f64(q_swing_clamped, q_twist_clamped), true)
}

/// Solves an exact analytic two-bone IK chain `(root -> mid -> end)` toward `target` with bend
/// direction guided by `pole_dir`, optionally clamping upper-joint (`joint_limits[0]`) and
/// mid-joint (`joint_limits[1]`) rotations within their [`JointLimit`] swing/twist bounds.
///
/// Passing `None` or an empty slice produces results identical to [`solve_two_bone_ik`].
pub fn solve_two_bone_ik_constrained(
    root: [f32; 3],
    mid: [f32; 3],
    end: [f32; 3],
    target: [f32; 3],
    pole_dir: [f32; 3],
    joint_limits: Option<&[JointLimit]>,
) -> Result<TwoBoneIkResult, ModelError> {
    let limits = match joint_limits {
        None => return solve_two_bone_ik(root, mid, end, target, pole_dir),
        Some(slice) => {
            if slice.len() > 2 {
                return Err(invalid(
                    "solve_two_bone_ik_constrained accepts at most 2 joint limits (upper, mid)",
                ));
            }
            for lim in slice {
                validate_joint_limit(lim)?;
            }
            slice
        }
    };

    let base = solve_two_bone_ik(root, mid, end, target, pole_dir)?;
    if limits.is_empty() {
        return Ok(base);
    }

    let r = root.map(f64::from);
    let m = mid.map(f64::from);
    let e = end.map(f64::from);
    let t = target.map(f64::from);
    let pole = pole_dir.map(f64::from);

    let u_rest = sub(m, r);
    let l_rest = sub(e, m);
    let l1 = norm_f64(u_rest);
    let l2 = norm_f64(l_rest);
    let u_rest_dir = scale_f64(u_rest, 1.0 / l1);
    let l_rest_dir = scale_f64(l_rest, 1.0 / l2);

    // Deterministic bend plane basis (hinge_x = cross(bone_axis, bend_y), bend_y in pole plane).
    let bend_y = {
        let proj = sub(pole, scale_f64(u_rest_dir, dot(pole, u_rest_dir)));
        let plen = norm_f64(proj);
        if plen > 1e-9 {
            scale_f64(proj, 1.0 / plen)
        } else {
            let l_proj = sub(
                l_rest_dir,
                scale_f64(u_rest_dir, dot(l_rest_dir, u_rest_dir)),
            );
            let llen = norm_f64(l_proj);
            if llen > 1e-9 {
                scale_f64(l_proj, 1.0 / llen)
            } else {
                orthogonal_unit_vec_f64(u_rest_dir)
            }
        }
    };
    let hinge_x = {
        let c = cross(u_rest_dir, bend_y);
        let len = norm_f64(c);
        if len > 1e-12 {
            scale_f64(c, 1.0 / len)
        } else {
            orthogonal_unit_vec_f64(u_rest_dir)
        }
    };

    // 1. Clamp upper joint rotation against joint_limits[0].
    let upper_raw = base.upper_rotation.map(f64::from);
    let (upper_q, upper_clamped) =
        clamp_quat_to_joint_limit(upper_raw, u_rest_dir, hinge_x, bend_y, &limits[0]);
    let u_solved_dir = quat_rotate_vec_f64(upper_q, u_rest_dir);
    let solved_mid_f64 = add_f64(r, scale_f64(u_solved_dir, l1));

    // 2. Determine desired lower bone direction from solved_mid.
    let l_rest_after_upper = quat_rotate_vec_f64(upper_q, l_rest_dir);
    let l_desired_dir = if upper_clamped {
        let to_t = sub(t, solved_mid_f64);
        let len = norm_f64(to_t);
        if len > 1e-9 {
            scale_f64(to_t, 1.0 / len)
        } else {
            l_rest_after_upper
        }
    } else {
        let l_base = sub(
            base.solved_end.map(f64::from),
            base.solved_mid.map(f64::from),
        );
        let len = norm_f64(l_base);
        if len > 1e-12 {
            scale_f64(l_base, 1.0 / len)
        } else {
            l_rest_after_upper
        }
    };

    // 3. Optionally clamp mid joint relative rotation against joint_limits[1].
    let mid_rel_raw = quat_from_two_unit_vectors_f64(l_rest_after_upper, l_desired_dir);
    let (mid_rel_q, mid_clamped) = if let Some(mid_limit) = limits.get(1) {
        let carried_bend = quat_rotate_vec_f64(upper_q, bend_y);
        let mid_bend_proj = sub(
            carried_bend,
            scale_f64(l_rest_after_upper, dot(carried_bend, l_rest_after_upper)),
        );
        let mid_bend_y = {
            let len = norm_f64(mid_bend_proj);
            if len > 1e-9 {
                scale_f64(mid_bend_proj, 1.0 / len)
            } else {
                orthogonal_unit_vec_f64(l_rest_after_upper)
            }
        };
        let mid_hinge_x = {
            let c = cross(l_rest_after_upper, mid_bend_y);
            let len = norm_f64(c);
            if len > 1e-12 {
                scale_f64(c, 1.0 / len)
            } else {
                orthogonal_unit_vec_f64(l_rest_after_upper)
            }
        };
        clamp_quat_to_joint_limit(
            mid_rel_raw,
            l_rest_after_upper,
            mid_hinge_x,
            mid_bend_y,
            mid_limit,
        )
    } else {
        (mid_rel_raw, false)
    };

    if !upper_clamped && !mid_clamped {
        return Ok(base);
    }

    let l_solved_dir = quat_rotate_vec_f64(mid_rel_q, l_rest_after_upper);
    let solved_end_f64 = add_f64(solved_mid_f64, scale_f64(l_solved_dir, l2));
    let lower_q = quat_mul_f64(mid_rel_q, upper_q);

    let solved_mid = solved_mid_f64.map(|v| v as f32);
    let solved_end = solved_end_f64.map(|v| v as f32);
    let reach_error = norm_f64(sub(solved_end.map(f64::from), t)) as f32;

    Ok(TwoBoneIkResult {
        upper_rotation: upper_q.map(|v| v as f32),
        lower_rotation: lower_q.map(|v| v as f32),
        solved_mid,
        solved_end,
        reach_error,
        clamped: true,
    })
}

/// Evaluates bind-space morph targets and 4-bone linear-blend skinning on `mesh` using the exact
/// same bone matrix and inverse-bind math as [`super::deform`], returning a deformed [`PolyMesh`]
/// suitable for posed/morphed visual preview rendering.
pub fn evaluate_skinned_mesh_for_preview(
    mesh: &PolyMesh,
    skin: &Definition,
    clip_name: Option<&str>,
    clip_time: Option<f32>,
    morph_weights: &BTreeMap<String, f32>,
) -> Result<PolyMesh, ModelError> {
    if mesh.vertices.is_empty() {
        return Err(invalid(
            "evaluate_skinned_mesh_for_preview requires a non-empty mesh",
        ));
    }
    validate_bones_for_eval(&skin.bones)?;
    let v_count = mesh.vertices.len();
    if skin.weights.len() != v_count {
        return Err(invalid(format!(
            "evaluate_skinned_mesh_for_preview requires skin weights ({}) matching mesh vertex count ({v_count})",
            skin.weights.len()
        )));
    }

    for (name, &weight) in morph_weights {
        if !weight.is_finite() {
            return Err(invalid(format!(
                "evaluate_skinned_mesh_for_preview morph weight for '{name}' must be finite"
            )));
        }
        if !skin.morph_targets.iter().any(|m| m.name == *name) {
            return Err(invalid(format!(
                "unknown morph target '{name}' on active character skin"
            )));
        }
    }

    let pose = match (clip_name, clip_time) {
        (Some(name), t_opt) => {
            let clip = skin
                .clips
                .iter()
                .find(|c| c.name == name)
                .ok_or_else(|| invalid(format!("unknown animation clip '{name}'")))?;
            evaluate_clip_pose(&skin.bones, clip, t_opt.unwrap_or(0.0), false)?
        }
        (None, Some(t)) => {
            let clip = skin.clips.first().ok_or_else(|| {
                invalid(
                    "evaluate_skinned_mesh_for_preview clip_time provided but skin has no clips",
                )
            })?;
            evaluate_clip_pose(&skin.bones, clip, t, false)?
        }
        (None, None) => Pose::default(),
    };

    let mut effective_morphs = BTreeMap::<String, f32>::new();
    for (name, &weight) in &pose.morph_weights {
        if !weight.is_finite() {
            return Err(invalid(format!(
                "clip pose morph weight for '{name}' must be finite"
            )));
        }
        if weight != 0.0 && !skin.morph_targets.iter().any(|m| m.name == *name) {
            return Err(invalid(format!(
                "clip pose references unknown morph target '{name}'"
            )));
        }
        effective_morphs.insert(name.clone(), weight);
    }
    for (name, &weight) in morph_weights {
        effective_morphs.insert(name.clone(), weight);
    }

    let mut morph_displacements = vec![[0.0_f64; 3]; v_count];
    for target in &skin.morph_targets {
        let w = f64::from(effective_morphs.get(&target.name).copied().unwrap_or(0.0));
        if w == 0.0 {
            continue;
        }
        for delta in &target.deltas {
            let vi = delta.vertex as usize;
            if vi >= v_count || delta.offset.iter().any(|c| !c.is_finite()) {
                return Err(invalid(format!(
                    "morph target '{}' contains out-of-bounds or non-finite delta",
                    target.name
                )));
            }
            let dst = &mut morph_displacements[vi];
            dst[0] += f64::from(delta.offset[0]) * w;
            dst[1] += f64::from(delta.offset[1]) * w;
            dst[2] += f64::from(delta.offset[2]) * w;
        }
    }

    let bone_count = skin.bones.len();
    let frames = skin_frames(skin, &pose);
    let all_frames_identity = pose.local_transforms.is_empty()
        || frames.iter().all(|f| {
            f.translation == [0.0, 0.0, 0.0]
                && f.rotation == [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
        });

    let mut out = if mesh.faces.values().any(|f| f.vertices.len() > 3) {
        let t = crate::triangulate(mesh)?;
        super::triangle_mesh_from_triangulation(mesh, &t)?
    } else {
        mesh.clone()
    };
    for (i, ((_, pos), influences)) in out.vertices.iter_mut().zip(&skin.weights).enumerate() {
        if pos.iter().any(|c| !c.is_finite()) {
            return Err(invalid(
                "evaluate_skinned_mesh_for_preview requires finite rest vertex positions",
            ));
        }
        for inf in influences {
            let b = inf.bone as usize;
            if b >= bone_count || !inf.weight.is_finite() || inf.weight < 0.0 {
                return Err(invalid(
                    "evaluate_skinned_mesh_for_preview encountered invalid skin influence",
                ));
            }
        }

        let disp = morph_displacements[i];
        let morphed = [
            f64::from(pos[0]) + disp[0],
            f64::from(pos[1]) + disp[1],
            f64::from(pos[2]) + disp[2],
        ];

        let deformed = if all_frames_identity {
            if disp == [0.0, 0.0, 0.0] {
                continue;
            }
            morphed
        } else {
            let mut accum = [0.0_f64; 3];
            let mut weight_sum = 0.0_f64;
            for inf in influences {
                let w = f64::from(inf.weight);
                if w == 0.0 {
                    continue;
                }
                weight_sum += w;
                let transformed = frames[inf.bone as usize].point(morphed);
                accum[0] += w * transformed[0];
                accum[1] += w * transformed[1];
                accum[2] += w * transformed[2];
            }
            if weight_sum <= 0.0 {
                morphed
            } else if (weight_sum - 1.0).abs() > 1e-6 {
                [
                    accum[0] / weight_sum,
                    accum[1] / weight_sum,
                    accum[2] / weight_sum,
                ]
            } else {
                accum
            }
        };

        let deformed_f32 = deformed.map(|c| c as f32);
        if deformed_f32.iter().any(|c| !c.is_finite()) {
            return Err(invalid(
                "evaluate_skinned_mesh_for_preview produced non-finite vertex coordinate",
            ));
        }
        *pos = deformed_f32;
    }

    Ok(out)
}

/// Output of multi-bone FABRIK inverse kinematics ([`solve_fabrik_ik`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct FabrikResult {
    /// Solved joint world positions from fixed root (`[0]`) to end-effector (`[n - 1]`).
    pub positions: Vec<[f32; 3]>,
    /// Number of forward/backward reaching iterations performed.
    pub iterations: usize,
    /// Euclidean distance from `positions[n - 1]` to `target`.
    pub reach_error: f32,
    /// Whether `reach_error <= tol`.
    pub reached: bool,
    /// Whether any joint rotation was clamped against a [`JointLimit`].
    pub clamped: bool,
}

/// Solves an arbitrary N-bone chain (`positions.len() >= 2`) via **FABRIK**
/// (Forward And Backward Reaching Inverse Kinematics, Aristidou & Lasenby 2011)
/// with optional per-joint elliptical swing/twist [`JointLimit`] enforcement.
pub fn solve_fabrik_ik(
    positions: &[[f32; 3]],
    target: [f32; 3],
    joint_limits: Option<&[JointLimit]>,
    max_iters: usize,
    tol: f32,
) -> Result<FabrikResult, ModelError> {
    let n = positions.len();
    if n < 2 {
        return Err(invalid(
            "solve_fabrik_ik requires at least 2 joint positions",
        ));
    }
    if positions.iter().flatten().any(|v| !v.is_finite()) || target.iter().any(|v| !v.is_finite()) {
        return Err(invalid(
            "solve_fabrik_ik requires finite joint positions and target",
        ));
    }
    if max_iters == 0 {
        return Err(invalid("solve_fabrik_ik requires max_iters >= 1"));
    }
    if !tol.is_finite() || tol < 0.0 {
        return Err(invalid("solve_fabrik_ik requires finite nonnegative tol"));
    }
    let limits: Option<&[JointLimit]> = match joint_limits {
        None => None,
        Some(slice) => {
            if slice.len() > n - 1 {
                return Err(invalid(format!(
                    "solve_fabrik_ik accepts at most {} joint limits for a {n}-joint chain",
                    n - 1
                )));
            }
            for lim in slice {
                validate_joint_limit(lim)?;
            }
            (!slice.is_empty()).then_some(slice)
        }
    };

    let rest_pts: Vec<[f64; 3]> = positions.iter().map(|p| p.map(f64::from)).collect();
    let target_f64 = target.map(f64::from);
    let root = rest_pts[0];
    let tol_f64 = f64::from(tol);

    let mut lens = Vec::with_capacity(n - 1);
    let mut rest_dirs = Vec::with_capacity(n - 1);
    let mut total_len = 0.0f64;
    for i in 0..(n - 1) {
        let d = sub(rest_pts[i + 1], rest_pts[i]);
        let len = norm_f64(d);
        if !len.is_finite() || len <= 1e-9 {
            return Err(invalid(format!(
                "solve_fabrik_ik requires positive non-degenerate bone length at segment {i}"
            )));
        }
        lens.push(len);
        rest_dirs.push(scale_f64(d, 1.0 / len));
        total_len += len;
    }

    let mut rest_bend_y = Vec::with_capacity(n - 1);
    let mut rest_hinge_x = Vec::with_capacity(n - 1);
    for &axis in &rest_dirs {
        let by = orthogonal_unit_vec_f64(axis);
        let hx_raw = cross(axis, by);
        let hx_len = norm_f64(hx_raw);
        let hx = if hx_len > 1e-12 {
            scale_f64(hx_raw, 1.0 / hx_len)
        } else {
            orthogonal_unit_vec_f64(by)
        };
        rest_bend_y.push(by);
        rest_hinge_x.push(hx);
    }

    let mut pts = rest_pts.clone();
    let dist_to_target = norm_f64(sub(target_f64, root));

    if limits.is_none() && dist_to_target >= total_len {
        let dir = if dist_to_target > 1e-12 {
            scale_f64(sub(target_f64, root), 1.0 / dist_to_target)
        } else {
            rest_dirs[0]
        };
        pts[0] = root;
        for i in 0..(n - 1) {
            pts[i + 1] = add_f64(pts[i], scale_f64(dir, lens[i]));
        }
        let reach_error = norm_f64(sub(pts[n - 1], target_f64)) as f32;
        return Ok(FabrikResult {
            positions: pts.into_iter().map(|p| p.map(|c| c as f32)).collect(),
            iterations: 1,
            reach_error,
            reached: f64::from(reach_error) <= tol_f64,
            clamped: false,
        });
    }

    if dist_to_target < total_len - 1e-9 && n >= 3 {
        let to_t = sub(target_f64, root);
        let all_collinear = (0..(n - 1)).all(|i| {
            let c = cross(rest_dirs[i], to_t);
            norm_f64(c) <= 1e-9 * dist_to_target.max(1.0)
        });
        if all_collinear {
            let nudge_dir = rest_bend_y[0];
            let eps = (total_len * 1e-3).max(1e-4);
            for (i, pt) in pts.iter_mut().enumerate().take(n - 1).skip(1) {
                let s = if i % 2 == 1 { eps } else { -eps };
                *pt = add_f64(*pt, scale_f64(nudge_dir, s));
            }
        }
    }

    let mut iterations = 0usize;
    let mut any_clamped = false;
    let mut prev_err = norm_f64(sub(pts[n - 1], target_f64));

    for iter in 0..max_iters {
        iterations = iter + 1;
        if prev_err <= tol_f64 {
            break;
        }

        pts[n - 1] = target_f64;
        for i in (0..(n - 1)).rev() {
            let diff = sub(pts[i], pts[i + 1]);
            let len = norm_f64(diff);
            let dir = if len > 1e-12 {
                scale_f64(diff, 1.0 / len)
            } else {
                scale_f64(rest_dirs[i], -1.0)
            };
            pts[i] = add_f64(pts[i + 1], scale_f64(dir, lens[i]));
        }

        pts[0] = root;
        let mut carried_q = [0.0, 0.0, 0.0, 1.0];
        let mut iter_clamped = false;
        for i in 0..(n - 1) {
            let diff = sub(pts[i + 1], pts[i]);
            let len = norm_f64(diff);
            let mut dir = if len > 1e-12 {
                scale_f64(diff, 1.0 / len)
            } else {
                quat_rotate_vec_f64(carried_q, rest_dirs[i])
            };

            let ref_dir = quat_rotate_vec_f64(carried_q, rest_dirs[i]);
            let rel_q_raw = quat_from_two_unit_vectors_f64(ref_dir, dir);
            let rel_q = if let Some(lim) = limits.and_then(|s| s.get(i)) {
                let hx = quat_rotate_vec_f64(carried_q, rest_hinge_x[i]);
                let by = quat_rotate_vec_f64(carried_q, rest_bend_y[i]);
                let (clamped_q, was_clamped) =
                    clamp_quat_to_joint_limit(rel_q_raw, ref_dir, hx, by, lim);
                if was_clamped {
                    iter_clamped = true;
                    dir = quat_rotate_vec_f64(clamped_q, ref_dir);
                }
                clamped_q
            } else {
                rel_q_raw
            };
            carried_q = quat_mul_f64(rel_q, carried_q);
            pts[i + 1] = add_f64(pts[i], scale_f64(dir, lens[i]));
        }
        any_clamped |= iter_clamped;

        let err = norm_f64(sub(pts[n - 1], target_f64));
        if err <= tol_f64 {
            break;
        }
        if iter >= 6 && iter_clamped && (prev_err - err).abs() < 1e-7 {
            break;
        }
        prev_err = err;
    }

    let final_positions: Vec<[f32; 3]> = pts.into_iter().map(|p| p.map(|c| c as f32)).collect();
    let reach_error = norm_f64(sub(final_positions[n - 1].map(f64::from), target_f64)) as f32;
    Ok(FabrikResult {
        positions: final_positions,
        iterations,
        reach_error,
        reached: f64::from(reach_error) <= tol_f64,
        clamped: any_clamped,
    })
}

/// Transfers an animation [`Clip`] from `src_skel` onto `dst_skel` using `bone_map`
/// (`src_bone_name -> dst_bone_name`; if `bone_map` is empty, bones are matched by identical name).
///
/// Preserves destination bone lengths/proportions by transferring rest-relative local rotation
/// deltas aligned through rest-world frames, and height-scales root bone translations cleanly.
pub fn retarget_clip(
    src_skel: &Definition,
    dst_skel: &Definition,
    src_clip: &Clip,
    bone_map: &BTreeMap<String, String>,
) -> Result<Clip, ModelError> {
    validate_bones_for_eval(&src_skel.bones)?;
    validate_bones_for_eval(&dst_skel.bones)?;
    validate_clip_keys(src_clip, Some(src_skel.bones.len()))?;

    let src_idx_by_name: BTreeMap<&str, usize> = src_skel
        .bones
        .iter()
        .enumerate()
        .map(|(i, b)| (b.name.as_str(), i))
        .collect();
    let dst_idx_by_name: BTreeMap<&str, usize> = dst_skel
        .bones
        .iter()
        .enumerate()
        .map(|(i, b)| (b.name.as_str(), i))
        .collect();

    let mut dst_to_src: BTreeMap<usize, usize> = BTreeMap::new();
    if bone_map.is_empty() {
        for (dst_idx, dst_bone) in dst_skel.bones.iter().enumerate() {
            if let Some(&src_idx) = src_idx_by_name.get(dst_bone.name.as_str()) {
                dst_to_src.insert(dst_idx, src_idx);
            }
        }
    } else {
        for (src_name, dst_name) in bone_map {
            let Some(&src_idx) = src_idx_by_name.get(src_name.as_str()) else {
                return Err(invalid(format!(
                    "retarget_clip unknown source bone '{src_name}'"
                )));
            };
            let Some(&dst_idx) = dst_idx_by_name.get(dst_name.as_str()) else {
                return Err(invalid(format!(
                    "retarget_clip unknown destination bone '{dst_name}'"
                )));
            };
            if dst_to_src.insert(dst_idx, src_idx).is_some() {
                return Err(invalid(format!(
                    "retarget_clip maps multiple source bones onto destination bone '{dst_name}'"
                )));
            }
        }
    }
    if dst_to_src.is_empty() {
        return Err(invalid(
            "retarget_clip found zero matching bones between source and destination skeletons",
        ));
    }

    let src_rest_world = world64(src_skel, &Pose::default());
    let dst_rest_world = world64(dst_skel, &Pose::default());
    // Compute vertical span strictly across mapped bones so extra unmapped extremities
    // (e.g. feet/eyes on HeroBiped vs Biped) do not skew root-motion height scaling.
    let mut src_lo = f64::INFINITY;
    let mut src_hi = f64::NEG_INFINITY;
    let mut dst_lo = f64::INFINITY;
    let mut dst_hi = f64::NEG_INFINITY;
    for (&d_idx, &s_idx) in &dst_to_src {
        let sz = src_rest_world[s_idx].translation[2];
        let dz = dst_rest_world[d_idx].translation[2];
        src_lo = src_lo.min(sz);
        src_hi = src_hi.max(sz);
        dst_lo = dst_lo.min(dz);
        dst_hi = dst_hi.max(dz);
    }
    let src_span = src_hi - src_lo;
    let dst_span = dst_hi - dst_lo;
    let height_scale =
        if src_span.is_finite() && dst_span.is_finite() && src_span > 1e-6 && dst_span > 1e-6 {
            dst_span / src_span
        } else {
            1.0
        };

    let src_rest_local_q: Vec<[f64; 4]> = src_skel
        .bones
        .iter()
        .map(|b| quat_from_mat3_f64(b.rest_local.rotation.map(|row| row.map(f64::from))))
        .collect();
    let dst_rest_local_q: Vec<[f64; 4]> = dst_skel
        .bones
        .iter()
        .map(|b| quat_from_mat3_f64(b.rest_local.rotation.map(|row| row.map(f64::from))))
        .collect();
    let src_rest_world_q: Vec<[f64; 4]> = src_rest_world
        .iter()
        .map(|f| quat_from_mat3_f64(f.rotation))
        .collect();
    let dst_rest_world_q: Vec<[f64; 4]> = dst_rest_world
        .iter()
        .map(|f| quat_from_mat3_f64(f.rotation))
        .collect();

    let dst_morph_names: BTreeSet<&str> = dst_skel
        .morph_targets
        .iter()
        .map(|m| m.name.as_str())
        .collect();

    let mut out_keys = Vec::with_capacity(src_clip.keys.len());
    for key in &src_clip.keys {
        let mut dst_transforms = Vec::with_capacity(dst_skel.bones.len());
        for (d_idx, dst_bone) in dst_skel.bones.iter().enumerate() {
            if let Some(&s_idx) = dst_to_src.get(&d_idx) {
                let src_frame = pose_frame(&src_skel.bones, &key.pose, s_idx);
                validate_frame(src_frame)?;
                let q_src_posed =
                    quat_from_mat3_f64(src_frame.rotation.map(|row| row.map(f64::from)));
                let q_delta_src = quat_mul_f64(quat_conj_f64(src_rest_local_q[s_idx]), q_src_posed);
                let q_align = quat_mul_f64(
                    quat_conj_f64(dst_rest_world_q[d_idx]),
                    src_rest_world_q[s_idx],
                );
                let q_delta_dst =
                    quat_mul_f64(quat_mul_f64(q_align, q_delta_src), quat_conj_f64(q_align));
                let q_dst_posed = quat_mul_f64(dst_rest_local_q[d_idx], q_delta_dst);
                let rotation = mat3_from_quat_f64(q_dst_posed).map(|row| row.map(|v| v as f32));

                let translation = if dst_bone.parent.is_none() {
                    let src_rest_t = src_skel.bones[s_idx].rest_local.translation;
                    std::array::from_fn(|k| {
                        let dt = f64::from(src_frame.translation[k]) - f64::from(src_rest_t[k]);
                        (f64::from(dst_bone.rest_local.translation[k]) + dt * height_scale) as f32
                    })
                } else {
                    dst_bone.rest_local.translation
                };
                let frame = Frame {
                    translation,
                    rotation,
                };
                validate_frame(&frame)?;
                dst_transforms.push(frame);
            } else {
                validate_frame(&dst_bone.rest_local)?;
                dst_transforms.push(dst_bone.rest_local.clone());
            }
        }

        let morph_weights: BTreeMap<String, f32> = key
            .pose
            .morph_weights
            .iter()
            .filter(|(name, _)| dst_morph_names.contains(name.as_str()))
            .map(|(k, &v)| (k.clone(), v))
            .collect();
        let pose = Pose {
            local_transforms: dst_transforms,
            morph_weights,
        };
        super::validate_pose(dst_skel, &pose)?;
        out_keys.push(PoseKey {
            time: key.time,
            pose,
        });
    }

    Ok(Clip {
        name: src_clip.name.clone(),
        keys: out_keys,
    })
}

/// Keyframe interpolation mode for [`sample_pose_cubic`].
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum InterpolationMode {
    #[default]
    Linear,
    Step,
    CubicSpline,
}

fn quat_log_f64(q: [f64; 4]) -> [f64; 4] {
    let mut qn = quat_normalize_f64(q);
    if qn[3] < 0.0 {
        qn = [-qn[0], -qn[1], -qn[2], -qn[3]];
    }
    let v_norm = (qn[0] * qn[0] + qn[1] * qn[1] + qn[2] * qn[2]).sqrt();
    if v_norm < 1e-12 {
        return [0.0, 0.0, 0.0, 0.0];
    }
    let theta = v_norm.atan2(qn[3]);
    let s = theta / v_norm;
    [qn[0] * s, qn[1] * s, qn[2] * s, 0.0]
}

fn quat_exp_f64(q: [f64; 4]) -> [f64; 4] {
    let v_norm = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2]).sqrt();
    if v_norm < 1e-12 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let (s, c) = v_norm.sin_cos();
    let k = s / v_norm;
    quat_normalize_f64([q[0] * k, q[1] * k, q[2] * k, c])
}

fn align_quat_hemisphere(reference: [f64; 4], q: [f64; 4]) -> [f64; 4] {
    let d = reference[0] * q[0] + reference[1] * q[1] + reference[2] * q[2] + reference[3] * q[3];
    if d < 0.0 {
        [-q[0], -q[1], -q[2], -q[3]]
    } else {
        q
    }
}

fn squad_tangent(q_prev: [f64; 4], q_curr: [f64; 4], q_next: [f64; 4]) -> [f64; 4] {
    let q_prev = align_quat_hemisphere(q_curr, q_prev);
    let q_next = align_quat_hemisphere(q_curr, q_next);
    let inv_curr = quat_conj_f64(q_curr);
    let log_prev = quat_log_f64(quat_mul_f64(inv_curr, q_prev));
    let log_next = quat_log_f64(quat_mul_f64(inv_curr, q_next));
    let avg = [
        -0.25 * (log_prev[0] + log_next[0]),
        -0.25 * (log_prev[1] + log_next[1]),
        -0.25 * (log_prev[2] + log_next[2]),
        0.0,
    ];
    quat_mul_f64(q_curr, quat_exp_f64(avg))
}

fn quat_squad_f64(q0: [f64; 4], q1: [f64; 4], a0: [f64; 4], a1: [f64; 4], s: f64) -> [f64; 4] {
    let slerp_q = quat_slerp_f64(q0, q1, s);
    let slerp_a = quat_slerp_f64(a0, a1, s);
    quat_slerp_f64(slerp_q, slerp_a, 2.0 * s * (1.0 - s))
}

#[allow(clippy::too_many_arguments)]
fn hermite_scalar(
    p_prev: f64,
    p0: f64,
    p1: f64,
    p_next: f64,
    dt_prev: f64,
    dt: f64,
    dt_next: f64,
    s: f64,
) -> f64 {
    let m0 = if dt_prev > 1e-12 {
        0.5 * ((p1 - p0) / dt + (p0 - p_prev) / dt_prev)
    } else {
        (p1 - p0) / dt
    };
    let m1 = if dt_next > 1e-12 {
        0.5 * ((p_next - p1) / dt_next + (p1 - p0) / dt)
    } else {
        (p1 - p0) / dt
    };
    let s2 = s * s;
    let s3 = s2 * s;
    let h00 = 2.0 * s3 - 3.0 * s2 + 1.0;
    let h10 = s3 - 2.0 * s2 + s;
    let h01 = -2.0 * s3 + 3.0 * s2;
    let h11 = s3 - s2;
    h00 * p0 + h10 * dt * m0 + h01 * p1 + h11 * dt * m1
}

/// Evaluates a [`Clip`] at `time_sec` using [`InterpolationMode::Step`],
/// [`InterpolationMode::Linear`], or $C^1$-smooth [`InterpolationMode::CubicSpline`]
/// (Hermite splines for translations & morph targets + Shoemake SQUAD for bone rotations).
pub fn sample_pose_cubic(
    bones: &[Bone],
    clip: &Clip,
    time_sec: f32,
    looping: bool,
    mode: InterpolationMode,
) -> Result<Pose, ModelError> {
    if !time_sec.is_finite() {
        return Err(invalid("sample_pose_cubic time_sec must be finite"));
    }
    if mode == InterpolationMode::Linear {
        return evaluate_clip_pose(bones, clip, time_sec, looping);
    }
    validate_bones_for_eval(bones)?;
    validate_clip_keys(clip, Some(bones.len()))?;

    let n_keys = clip.keys.len();
    let first = &clip.keys[0];
    let last = &clip.keys[n_keys - 1];
    if n_keys == 1 {
        return evaluate_clip_pose(bones, clip, time_sec, looping);
    }

    let first_t = f64::from(first.time);
    let last_t = f64::from(last.time);
    let duration = last_t - first_t;
    let eval_t = if looping && duration > 0.0 {
        first_t + (f64::from(time_sec) - first_t).rem_euclid(duration)
    } else {
        f64::from(time_sec).clamp(first_t, last_t)
    };

    if mode == InterpolationMode::Step {
        let idx = if eval_t <= first_t {
            0
        } else if eval_t >= last_t {
            n_keys - 1
        } else {
            clip.keys
                .partition_point(|k| f64::from(k.time) <= eval_t)
                .saturating_sub(1)
        };
        let key = &clip.keys[idx];
        let local_transforms = (0..bones.len())
            .map(|i| {
                let f = pose_frame(bones, &key.pose, i);
                validate_frame(f)?;
                Ok(f.clone())
            })
            .collect::<Result<Vec<_>, ModelError>>()?;
        let morph_weights =
            blend_morph_weights(&key.pose.morph_weights, &key.pose.morph_weights, 0.0)?;
        return Ok(Pose {
            local_transforms,
            morph_weights,
        });
    }

    if eval_t <= first_t {
        return evaluate_clip_pose(bones, clip, first.time, false);
    }
    if eval_t >= last_t {
        return evaluate_clip_pose(bones, clip, last.time, false);
    }

    let i1 = clip
        .keys
        .partition_point(|k| f64::from(k.time) <= eval_t)
        .clamp(1, n_keys - 1);
    let i0 = i1 - 1;
    let t0 = f64::from(clip.keys[i0].time);
    let t1 = f64::from(clip.keys[i1].time);
    let dt = (t1 - t0).max(1e-12);
    let s = ((eval_t - t0) / dt).clamp(0.0, 1.0);

    let (i_prev, dt_prev) = if i0 > 0 {
        (i0 - 1, t0 - f64::from(clip.keys[i0 - 1].time))
    } else if looping && n_keys >= 3 {
        (n_keys - 2, last_t - f64::from(clip.keys[n_keys - 2].time))
    } else {
        (i0, 0.0)
    };
    let (i_next, dt_next) = if i1 + 1 < n_keys {
        (i1 + 1, f64::from(clip.keys[i1 + 1].time) - t1)
    } else if looping && n_keys >= 3 {
        (1, f64::from(clip.keys[1].time) - first_t)
    } else {
        (i1, 0.0)
    };

    let mut local_transforms = Vec::with_capacity(bones.len());
    for b in 0..bones.len() {
        let f_prev = pose_frame(bones, &clip.keys[i_prev].pose, b);
        let f0 = pose_frame(bones, &clip.keys[i0].pose, b);
        let f1 = pose_frame(bones, &clip.keys[i1].pose, b);
        let f_next = pose_frame(bones, &clip.keys[i_next].pose, b);
        validate_frame(f0)?;
        validate_frame(f1)?;

        let translation: [f32; 3] = std::array::from_fn(|k| {
            hermite_scalar(
                f64::from(f_prev.translation[k]),
                f64::from(f0.translation[k]),
                f64::from(f1.translation[k]),
                f64::from(f_next.translation[k]),
                dt_prev,
                dt,
                dt_next,
                s,
            ) as f32
        });

        let q0 = quat_from_mat3_f64(f0.rotation.map(|row| row.map(f64::from)));
        let q1 = align_quat_hemisphere(
            q0,
            quat_from_mat3_f64(f1.rotation.map(|row| row.map(f64::from))),
        );
        let q_prev = align_quat_hemisphere(
            q0,
            quat_from_mat3_f64(f_prev.rotation.map(|row| row.map(f64::from))),
        );
        let q_next = align_quat_hemisphere(
            q1,
            quat_from_mat3_f64(f_next.rotation.map(|row| row.map(f64::from))),
        );
        let a0 = squad_tangent(q_prev, q0, q1);
        let a1 = squad_tangent(q0, q1, q_next);
        let q = quat_squad_f64(q0, q1, a0, a1, s);
        let rotation = mat3_from_quat_f64(q).map(|row| row.map(|v| v as f32));
        let frame = Frame {
            translation,
            rotation,
        };
        validate_frame(&frame)?;
        local_transforms.push(frame);
    }

    let mut morph_keys: BTreeSet<&str> = BTreeSet::new();
    for idx in [i_prev, i0, i1, i_next] {
        for name in clip.keys[idx].pose.morph_weights.keys() {
            morph_keys.insert(name.as_str());
        }
    }
    let mut morph_weights = BTreeMap::new();
    for name in morph_keys {
        let wp = f64::from(
            clip.keys[i_prev]
                .pose
                .morph_weights
                .get(name)
                .copied()
                .unwrap_or(0.0),
        );
        let w0 = f64::from(
            clip.keys[i0]
                .pose
                .morph_weights
                .get(name)
                .copied()
                .unwrap_or(0.0),
        );
        let w1 = f64::from(
            clip.keys[i1]
                .pose
                .morph_weights
                .get(name)
                .copied()
                .unwrap_or(0.0),
        );
        let wn = f64::from(
            clip.keys[i_next]
                .pose
                .morph_weights
                .get(name)
                .copied()
                .unwrap_or(0.0),
        );
        let w = hermite_scalar(wp, w0, w1, wn, dt_prev, dt, dt_next, s) as f32;
        if !w.is_finite() {
            return Err(invalid("cubic spline morph weight is not finite"));
        }
        morph_weights.insert(name.to_owned(), w);
    }

    Ok(Pose {
        local_transforms,
        morph_weights,
    })
}

/// Applies an additive pose layer (`additive - reference`) scaled by `weight` on top of `base`:
/// - `translation = base.t + weight * (additive.t - reference.t)`
/// - `rotation = base.q * slerp(I, inv(reference.q) * additive.q, weight)`
/// - `morph_weight = base.w + weight * (additive.w - reference.w)`
pub fn blend_poses_additive(
    base: &Pose,
    reference: &Pose,
    additive: &Pose,
    weight: f32,
) -> Result<Pose, ModelError> {
    if !weight.is_finite() || !(0.0..=2.0).contains(&weight) {
        return Err(invalid(
            "blend_poses_additive weight must be finite in 0.0..=2.0",
        ));
    }
    let n = base.local_transforms.len();
    if reference.local_transforms.len() != n || additive.local_transforms.len() != n {
        return Err(invalid(
            "blend_poses_additive requires matching local_transforms bone counts across base, reference, and additive poses",
        ));
    }
    let w = f64::from(weight);
    let mut local_transforms = Vec::with_capacity(n);
    for i in 0..n {
        let fb = &base.local_transforms[i];
        let fr = &reference.local_transforms[i];
        let fa = &additive.local_transforms[i];
        validate_frame(fb)?;
        validate_frame(fr)?;
        validate_frame(fa)?;

        if w == 0.0 {
            local_transforms.push(fb.clone());
            continue;
        }

        let translation: [f32; 3] = std::array::from_fn(|k| {
            (f64::from(fb.translation[k])
                + w * (f64::from(fa.translation[k]) - f64::from(fr.translation[k])))
                as f32
        });

        let qb = quat_from_mat3_f64(fb.rotation.map(|row| row.map(f64::from)));
        let qr = quat_from_mat3_f64(fr.rotation.map(|row| row.map(f64::from)));
        let qa = quat_from_mat3_f64(fa.rotation.map(|row| row.map(f64::from)));

        let mut q_delta = quat_mul_f64(quat_conj_f64(qr), qa);
        if q_delta[3] < 0.0 {
            q_delta = [-q_delta[0], -q_delta[1], -q_delta[2], -q_delta[3]];
        }
        let v_norm =
            (q_delta[0] * q_delta[0] + q_delta[1] * q_delta[1] + q_delta[2] * q_delta[2]).sqrt();
        let q_scaled = if v_norm > 1e-12 {
            let angle = 2.0 * v_norm.atan2(q_delta[3]) * w;
            let axis = [
                q_delta[0] / v_norm,
                q_delta[1] / v_norm,
                q_delta[2] / v_norm,
            ];
            quat_from_axis_angle_f64(axis, angle)
        } else {
            [0.0, 0.0, 0.0, 1.0]
        };
        let q_out = quat_mul_f64(qb, q_scaled);
        let rotation = mat3_from_quat_f64(q_out).map(|row| row.map(|v| v as f32));
        let frame = Frame {
            translation,
            rotation,
        };
        validate_frame(&frame)?;
        local_transforms.push(frame);
    }

    let mut morph_keys: BTreeSet<&str> = BTreeSet::new();
    for map in [
        &base.morph_weights,
        &reference.morph_weights,
        &additive.morph_weights,
    ] {
        for k in map.keys() {
            morph_keys.insert(k.as_str());
        }
    }
    let mut morph_weights = BTreeMap::new();
    for k in morph_keys {
        let wb = f64::from(base.morph_weights.get(k).copied().unwrap_or(0.0));
        let wr = f64::from(reference.morph_weights.get(k).copied().unwrap_or(0.0));
        let wa = f64::from(additive.morph_weights.get(k).copied().unwrap_or(0.0));
        let out_w = (wb + w * (wa - wr)) as f32;
        if !out_w.is_finite() {
            return Err(invalid("additive blended morph weight is not finite"));
        }
        morph_weights.insert(k.to_owned(), out_w);
    }

    Ok(Pose {
        local_transforms,
        morph_weights,
    })
}

#[cfg(test)]
mod tests {
    use super::super::{
        AnimationPreset, AutoSkinOptions, Influence, RigPreset, auto_bind, bind, deform,
        preset_bones, procedural_clip,
    };
    use super::*;
    use crate::{Operation, Primitive, evaluate_reference, plan};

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

    fn rotate_vec_by_quat(q: [f32; 4], v: [f64; 3]) -> [f64; 3] {
        let m = mat3_from_quat_f64(q.map(f64::from));
        std::array::from_fn(|i| (0..3).map(|j| m[i][j] * v[j]).sum())
    }

    #[test]
    fn fit_ragdoll_capsules_biped_produces_valid_capsules_and_limits() {
        let mesh = subdivided_box([1.8, 0.8, 1.8], 4);
        let bones = preset_bones(&mesh, RigPreset::Biped, None).unwrap();
        let rig = auto_bind(&mesh, 1, bones, &AutoSkinOptions::default()).unwrap();
        let opts = RagdollOptions::default();

        let spec_a = fit_ragdoll_capsules(&mesh, &rig.definition, &opts).unwrap();
        let spec_b = fit_ragdoll_capsules(&mesh, &rig.definition, &opts).unwrap();
        assert_eq!(spec_a, spec_b);
        assert_eq!(spec_a.capsules.len(), rig.definition.bones.len());
        assert!(spec_a.total_mass_kg.is_finite() && spec_a.total_mass_kg > 0.0);

        let mut mass_sum = 0.0f64;
        for (i, cap) in spec_a.capsules.iter().enumerate() {
            assert_eq!(cap.bone_index, i);
            assert_eq!(cap.bone_name, rig.definition.bones[i].name);
            assert!(cap.start.iter().all(|c| c.is_finite()));
            assert!(cap.end.iter().all(|c| c.is_finite()));
            assert!(cap.radius.is_finite() && cap.radius >= opts.min_radius);
            assert!(cap.mass_kg.is_finite() && cap.mass_kg >= 0.05);
            mass_sum += f64::from(cap.mass_kg);

            if cap.parent_bone.is_none() {
                assert!(cap.joint_limit.is_none());
            } else {
                let lim = cap.joint_limit.as_ref().unwrap();
                assert!(lim.swing_x_rad > 0.0 && lim.swing_y_rad > 0.0);
                assert!(lim.twist_min_rad <= lim.twist_max_rad);
                assert!(lim.damping >= 0.0);
            }
        }
        assert!((f64::from(spec_a.total_mass_kg) - mass_sum).abs() <= 1e-5 * mass_sum.max(1.0));

        let shin = spec_a
            .capsules
            .iter()
            .find(|c| c.bone_name == "shin_l")
            .unwrap()
            .joint_limit
            .as_ref()
            .unwrap();
        let arm = spec_a
            .capsules
            .iter()
            .find(|c| c.bone_name == "arm_l")
            .unwrap()
            .joint_limit
            .as_ref()
            .unwrap();
        assert!(shin.swing_y_rad < arm.swing_y_rad);

        // Zero-weighted leaf bone still gets a valid minimum spherical capsule.
        let simple_bones = vec![
            Bone {
                name: "root".into(),
                parent: None,
                rest_local: Frame::default(),
            },
            Bone {
                name: "orphan_tip".into(),
                parent: Some(0),
                rest_local: Frame {
                    translation: [0.0, 0.0, 0.5],
                    ..Frame::default()
                },
            },
        ];
        let all_root_weights = vec![
            vec![Influence {
                bone: 0,
                weight: 1.0,
            }];
            mesh.vertices.len()
        ];
        let orphan_def = bind(&mesh, 1, simple_bones, all_root_weights).unwrap();
        let orphan_spec = fit_ragdoll_capsules(&mesh, &orphan_def, &opts).unwrap();
        assert_eq!(orphan_spec.capsules.len(), 2);
        assert!(orphan_spec.capsules[1].radius >= opts.min_radius);
        assert!(orphan_spec.capsules[1].mass_kg >= 0.05);

        // Invalid options rejected.
        let bad = RagdollOptions {
            density_kg_per_m3: 0.0,
            ..opts
        };
        assert!(fit_ragdoll_capsules(&mesh, &rig.definition, &bad).is_err());
    }

    #[test]
    fn evaluate_blend_and_masked_pose_layering_are_exact() {
        let mesh = subdivided_box([1.8, 0.9, 1.8], 4);
        let bones = preset_bones(&mesh, RigPreset::Biped, None).unwrap();
        let def = auto_bind(&mesh, 1, bones, &AutoSkinOptions::default())
            .unwrap()
            .definition;

        let walk = procedural_clip(&def, AnimationPreset::WalkCycle, 1.2, 1.0, None).unwrap();
        let attack = procedural_clip(&def, AnimationPreset::AttackSwing, 0.8, 1.0, None).unwrap();

        // Continuous clip evaluation wrapping & clamping.
        let p_zero = evaluate_clip_pose(&def.bones, &walk, 0.0, true).unwrap();
        let p_wrap = evaluate_clip_pose(&def.bones, &walk, 1.2, true).unwrap();
        assert_eq!(p_zero.local_transforms, walk.keys[0].pose.local_transforms);
        assert_eq!(p_wrap.local_transforms, walk.keys[0].pose.local_transforms);

        let p_neg_wrap = evaluate_clip_pose(&def.bones, &walk, -0.3, true).unwrap();
        let p_pos_equiv = evaluate_clip_pose(&def.bones, &walk, 0.9, true).unwrap();
        for (a, b) in p_neg_wrap
            .local_transforms
            .iter()
            .zip(&p_pos_equiv.local_transforms)
        {
            for (&ta, &tb) in a.translation.iter().zip(&b.translation) {
                assert!((ta - tb).abs() < 1e-5);
            }
            for (ra, rb) in a.rotation.iter().zip(&b.rotation) {
                for (&va, &vb) in ra.iter().zip(rb) {
                    assert!((va - vb).abs() < 1e-5);
                }
            }
        }

        let p_clamped_lo = evaluate_clip_pose(&def.bones, &walk, -5.0, false).unwrap();
        assert_eq!(
            p_clamped_lo.local_transforms,
            walk.keys[0].pose.local_transforms
        );
        let p_clamped_hi = evaluate_clip_pose(&def.bones, &walk, 99.0, false).unwrap();
        assert_eq!(
            p_clamped_hi.local_transforms,
            walk.keys.last().unwrap().pose.local_transforms
        );

        // Morph weight union linear interpolation + SLERP midpoint check.
        let mut pose_m0 = walk.keys[0].pose.clone();
        pose_m0.morph_weights.insert("smile".into(), 0.2);
        let mut pose_m1 = walk.keys[2].pose.clone();
        pose_m1.morph_weights.insert("smile".into(), 0.8);
        pose_m1.morph_weights.insert("blink".into(), 1.0);
        let morph_clip = Clip {
            name: "morph_test".into(),
            keys: vec![
                PoseKey {
                    time: 0.0,
                    pose: pose_m0.clone(),
                },
                PoseKey {
                    time: 1.0,
                    pose: pose_m1.clone(),
                },
            ],
        };
        let mid_pose = evaluate_clip_pose(&def.bones, &morph_clip, 0.5, false).unwrap();
        assert!((mid_pose.morph_weights["smile"] - 0.5).abs() < 1e-6);
        assert!((mid_pose.morph_weights["blink"] - 0.5).abs() < 1e-6);

        let direct_mid = blend_poses(&pose_m0, &pose_m1, 0.5).unwrap();
        assert_eq!(mid_pose, direct_mid);

        // Upper-body / lower-body masked layering: WalkCycle on legs + AttackSwing on torso/arms.
        let walk_pose = evaluate_clip_pose(&def.bones, &walk, 0.3, true).unwrap();
        let attack_pose = evaluate_clip_pose(&def.bones, &attack, 0.4, true).unwrap();
        let mut mask = BTreeMap::new();
        for (idx, b) in def.bones.iter().enumerate() {
            if matches!(
                b.name.as_str(),
                "spine" | "chest" | "neck" | "head" | "arm_r" | "forearm_r"
            ) {
                mask.insert(idx, 1.0);
            } else if b.name == "arm_l" {
                mask.insert(idx, 0.5);
            }
        }
        let layered = blend_poses_masked(&walk_pose, &attack_pose, &mask, 0.0).unwrap();
        for (idx, b) in def.bones.iter().enumerate() {
            match b.name.as_str() {
                "leg_l" | "shin_l" | "leg_r" | "shin_r" | "root" => {
                    assert_eq!(
                        layered.local_transforms[idx],
                        walk_pose.local_transforms[idx]
                    );
                }
                "spine" | "chest" | "neck" | "head" | "arm_r" | "forearm_r" => {
                    assert_eq!(
                        layered.local_transforms[idx],
                        attack_pose.local_transforms[idx]
                    );
                }
                "arm_l" => {
                    let expected = blend_frame(
                        &walk_pose.local_transforms[idx],
                        &attack_pose.local_transforms[idx],
                        0.5,
                    )
                    .unwrap();
                    assert_eq!(layered.local_transforms[idx], expected);
                }
                _ => {}
            }
        }

        // Resampled clip blending.
        let blended =
            blend_clips_to_clip(&def.bones, &walk, &attack, 0.5, "walk_attack", 9).unwrap();
        assert_eq!(blended.name, "walk_attack");
        assert_eq!(blended.keys.len(), 9);
        assert_eq!(blended.keys[0].time, 0.0);
        assert!((blended.keys.last().unwrap().time - 1.0).abs() < 1e-6);
        assert!(blended.keys.windows(2).all(|w| w[0].time < w[1].time));
        for key in &blended.keys {
            let deformed = deform(&mesh, 1, &def, &key.pose).unwrap();
            assert!(deformed.report.geometry_valid);
        }
    }

    #[test]
    fn extract_root_motion_separates_xy_displacement_into_in_place_clip() {
        let base_t = [0.25f32, -0.5, 1.0];
        let offsets: [(f32, [f32; 3]); 4] = [
            (0.0, [0.0, 0.0, 0.0]),
            (0.5, [0.5, 1.0, 0.15]),
            (1.0, [1.0, 2.0, 0.05]),
            (1.5, [1.5, 3.0, 0.10]),
        ];
        let keys: Vec<PoseKey> = offsets
            .iter()
            .map(|&(time, off)| PoseKey {
                time,
                pose: Pose {
                    local_transforms: vec![
                        Frame {
                            translation: [
                                base_t[0] + off[0],
                                base_t[1] + off[1],
                                base_t[2] + off[2],
                            ],
                            ..Frame::default()
                        },
                        Frame {
                            translation: [0.0, 0.0, 0.4],
                            ..Frame::default()
                        },
                    ],
                    morph_weights: BTreeMap::new(),
                },
            })
            .collect();
        let clip = Clip {
            name: "walk_forward".into(),
            keys,
        };

        let result = extract_root_motion(&clip, 0).unwrap();
        assert!((result.motion.total_translation[0] - 1.5).abs() < 1e-6);
        assert!((result.motion.total_translation[1] - 3.0).abs() < 1e-6);
        assert!((result.motion.total_translation[2] - 0.10).abs() < 1e-6);
        let expected_xy = 1.5_f64.hypot(3.0) as f32;
        assert!((result.motion.horizontal_distance - expected_xy).abs() < 1e-5);
        assert!((result.motion.vertical_delta - 0.10).abs() < 1e-6);
        assert!((result.motion.duration_sec - 1.5).abs() < 1e-6);
        assert_eq!(result.motion.key_deltas.len(), 4);

        for (i, key) in result.in_place_clip.keys.iter().enumerate() {
            let root_t = key.pose.local_transforms[0].translation;
            assert!((root_t[0] - base_t[0]).abs() < 1e-6);
            assert!((root_t[1] - base_t[1]).abs() < 1e-6);
            assert!((root_t[2] - (base_t[2] + offsets[i].1[2])).abs() < 1e-6);
            assert_eq!(
                key.pose.local_transforms[1],
                clip.keys[i].pose.local_transforms[1]
            );
        }
    }

    #[test]
    fn solve_two_bone_ik_hits_reachable_target_and_clamps_unreachable_cleanly() {
        let root = [0.0f32, 0.0, 1.0];
        let mid = [0.0f32, 0.0, 0.5];
        let end = [0.0f32, 0.0, 0.0];
        let target = [0.0f32, 0.35, 0.35];
        let pole = [0.0f32, 1.0, 0.0];

        let solved = solve_two_bone_ik(root, mid, end, target, pole).unwrap();
        assert!(!solved.clamped);
        assert!(solved.reach_error < 1e-4);
        assert!(solved.solved_mid[1] > 0.0);

        let u_rest = sub(mid.map(f64::from), root.map(f64::from));
        let l_rest = sub(end.map(f64::from), mid.map(f64::from));
        let u_solved = sub(solved.solved_mid.map(f64::from), root.map(f64::from));
        let l_solved = sub(
            solved.solved_end.map(f64::from),
            solved.solved_mid.map(f64::from),
        );
        assert!((norm_f64(u_solved) - 0.5).abs() < 1e-5);
        assert!((norm_f64(l_solved) - 0.5).abs() < 1e-5);

        let u_rot = rotate_vec_by_quat(solved.upper_rotation, u_rest);
        let l_rot = rotate_vec_by_quat(solved.lower_rotation, l_rest);
        assert!(norm_f64(sub(u_rot, u_solved)) < 1e-5);
        assert!(norm_f64(sub(l_rot, l_solved)) < 1e-5);

        let u_qlen = solved
            .upper_rotation
            .iter()
            .map(|c| f64::from(*c) * f64::from(*c))
            .sum::<f64>()
            .sqrt();
        let l_qlen = solved
            .lower_rotation
            .iter()
            .map(|c| f64::from(*c) * f64::from(*c))
            .sum::<f64>()
            .sqrt();
        assert!((u_qlen - 1.0).abs() < 1e-5);
        assert!((l_qlen - 1.0).abs() < 1e-5);

        // Unreachable far target clamps smoothly to L1 + L2 - 1e-5.
        let far = solve_two_bone_ik(root, mid, end, [0.0, 0.0, -2.0], pole).unwrap();
        assert!(far.clamped);
        let far_dist = norm_f64(sub(far.solved_end.map(f64::from), root.map(f64::from)));
        assert!((far_dist - (1.0 - 1e-5)).abs() < 1e-4);
        assert!((far.reach_error - 2.0).abs() < 1e-3);

        // Unreachable near target clamps smoothly to |L1 - L2| + 1e-5.
        let near = solve_two_bone_ik(
            [0.0, 0.0, 1.0],
            [0.0, 0.0, 0.4],
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.95],
            pole,
        )
        .unwrap();
        assert!(near.clamped);
        let near_dist = norm_f64(sub(near.solved_end.map(f64::from), [0.0, 0.0, 1.0]));
        assert!((near_dist - (0.2 + 1e-5)).abs() < 1e-4);

        // Collinear / zero pole direction falls back deterministically.
        let col = solve_two_bone_ik(root, mid, end, target, [0.0, 0.0, 0.0]).unwrap();
        assert!(!col.clamped);
        assert!(col.reach_error < 1e-4);

        // Degenerate zero-length bone rejected.
        assert!(solve_two_bone_ik(root, root, end, target, pole).is_err());
    }

    #[test]
    fn evaluate_skinned_mesh_for_preview_applies_morphs_and_clip_poses_deterministically() {
        use super::super::{MorphDelta, MorphTarget};

        let mesh = subdivided_box([1.4, 0.8, 1.8], 4);
        let bones = preset_bones(&mesh, RigPreset::Biped, None).unwrap();
        let mut def = auto_bind(&mesh, 1, bones, &AutoSkinOptions::default())
            .unwrap()
            .definition;

        // Add a sparse "smile" morph targeting only upper facial vertices (z > 0.6).
        let mut smile_deltas = Vec::new();
        let mut targeted_ordinals = BTreeSet::new();
        for (ord, pos) in mesh.vertices.values().enumerate() {
            if pos[2] > 0.6 && pos[1] < 0.0 {
                smile_deltas.push(MorphDelta {
                    vertex: ord as u32,
                    offset: [0.0, -0.04, 0.03],
                });
                targeted_ordinals.insert(ord);
            }
        }
        assert!(!smile_deltas.is_empty());
        def.morph_targets.push(MorphTarget {
            name: "smile".into(),
            deltas: smile_deltas,
        });

        // Add an identity rest clip and a walk_cycle clip.
        let rest_clip = Clip {
            name: "rest".into(),
            keys: vec![
                PoseKey {
                    time: 0.0,
                    pose: Pose {
                        local_transforms: def.bones.iter().map(|b| b.rest_local.clone()).collect(),
                        morph_weights: BTreeMap::new(),
                    },
                },
                PoseKey {
                    time: 1.0,
                    pose: Pose {
                        local_transforms: def.bones.iter().map(|b| b.rest_local.clone()).collect(),
                        morph_weights: BTreeMap::new(),
                    },
                },
            ],
        };
        let walk_clip = procedural_clip(
            &def,
            AnimationPreset::WalkCycle,
            1.0,
            1.0,
            Some("walk_cycle"),
        )
        .unwrap();
        def.clips.push(rest_clip);
        def.clips.push(walk_clip);

        // 1. Morph-only evaluation moves facial vertices deterministically while leaving untouched vertices bit-identical.
        let smile_weights = BTreeMap::from([("smile".to_owned(), 1.0_f32)]);
        let morphed_a =
            evaluate_skinned_mesh_for_preview(&mesh, &def, None, None, &smile_weights).unwrap();
        let morphed_b =
            evaluate_skinned_mesh_for_preview(&mesh, &def, None, None, &smile_weights).unwrap();
        assert_eq!(morphed_a.vertices, morphed_b.vertices);

        let mut moved_count = 0usize;
        let mut untouched_count = 0usize;
        for (ord, ((_, rest_p), (_, def_p))) in mesh
            .vertices
            .iter()
            .zip(morphed_a.vertices.iter())
            .enumerate()
        {
            if targeted_ordinals.contains(&ord) {
                assert!((def_p[0] - rest_p[0]).abs() < 1e-6);
                assert!((def_p[1] - (rest_p[1] - 0.04)).abs() < 1e-6);
                assert!((def_p[2] - (rest_p[2] + 0.03)).abs() < 1e-6);
                moved_count += 1;
            } else {
                assert_eq!(def_p, rest_p);
                untouched_count += 1;
            }
        }
        assert_eq!(moved_count, targeted_ordinals.len());
        assert!(untouched_count > 0);

        // 2. Identity rest clip at t = 0.0 matches rest mesh exactly.
        let empty = BTreeMap::new();
        let rest_eval =
            evaluate_skinned_mesh_for_preview(&mesh, &def, Some("rest"), Some(0.0), &empty)
                .unwrap();
        assert_eq!(rest_eval.vertices, mesh.vertices);

        // 3. Walk cycle at t = 0.35 deforms limb vertices smoothly and matches deform() positions.
        let walked =
            evaluate_skinned_mesh_for_preview(&mesh, &def, Some("walk_cycle"), Some(0.35), &empty)
                .unwrap();
        let max_disp = mesh
            .vertices
            .values()
            .zip(walked.vertices.values())
            .map(|(a, b)| {
                let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
            })
            .fold(0.0_f32, f32::max);
        assert!(
            max_disp > 0.02,
            "walk_cycle at t=0.35 must visibly deform limb vertices, got max_disp={max_disp}"
        );
        // Deformed quad cage must remain renderable (triangulated from rest pose so quads never fail planarity).
        crate::shading::triangulate_with_corner_normals(&walked).unwrap();
        assert!(
            walked
                .vertices
                .values()
                .all(|p| p.iter().all(|c| c.is_finite()))
        );

        // Verify exact consistency with character_skin::deform on the evaluated clip pose.
        let pose_at_035 = evaluate_clip_pose(&def.bones, &def.clips[1], 0.35, false).unwrap();
        let deformed_ref = deform(&mesh, 1, &def, &pose_at_035).unwrap();
        for (p_preview, p_ref) in walked.vertices.values().zip(&deformed_ref.positions) {
            for k in 0..3 {
                assert!(
                    (p_preview[k] - p_ref[k]).abs() < 1e-5,
                    "preview position mismatch vs deform(): {p_preview:?} vs {p_ref:?}"
                );
            }
        }

        // 4. Unknown morph or clip name returns a clean ModelError.
        let bad_morph = BTreeMap::from([("nonexistent_morph".to_owned(), 1.0_f32)]);
        assert!(evaluate_skinned_mesh_for_preview(&mesh, &def, None, None, &bad_morph).is_err());
        assert!(
            evaluate_skinned_mesh_for_preview(&mesh, &def, Some("no_such_clip"), Some(0.1), &empty)
                .is_err()
        );
        let nan_morph = BTreeMap::from([("smile".to_owned(), f32::NAN)]);
        assert!(evaluate_skinned_mesh_for_preview(&mesh, &def, None, None, &nan_morph).is_err());
    }
}
