//! Zero-allocation runtime skeletal animation, smooth crossfade blending,
//! socket tracking, ragdoll world-capsule synchronization, and analytic two-bone IK
//! controller consuming [`PackSkin`] straight from `MOLDPAK1`.
use super::{Clip, MAX_BONES, TwoBoneIkResult, solve_two_bone_ik, validate_frame};
use crate::assembly::Frame;
use crate::moldpack::PackSkin;
use crate::{ModelError, cross, dot, invalid};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum ActivePlayback {
    Rest,
    Playing(PlaybackState),
    Crossfading(CrossfadeState),
}

/// Zero-allocation runtime character animation controller for Kiln & Primitive.
///
/// Pre-allocates all bone, blend, skinning-matrix, morph-weight, and ragdoll-capsule
/// buffers once in [`CharacterAnimator::from_pack_skin`]; per-frame calls to
/// [`CharacterAnimator::tick`], [`CharacterAnimator::evaluate`],
/// [`CharacterAnimator::apply_two_bone_ik`], [`CharacterAnimator::bone_world_matrix`],
/// and [`CharacterAnimator::socket_world_matrix`] perform zero heap allocations.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CharacterAnimator {
    skin: PackSkin,
    rest_local_frames: Vec<Frame>,
    local_frames: Vec<Frame>,
    world_frames: Vec<Frame>,
    blend_frames_a: Vec<Frame>,
    blend_frames_b: Vec<Frame>,
    skin_matrices: Vec<[f32; 16]>,
    morph_weights: Vec<f32>,
    morph_weights_a: Vec<f32>,
    morph_weights_b: Vec<f32>,
    morph_overrides: Vec<Option<f32>>,
    /// Per-clip, per-keyframe pre-resolved `(morph_index, weight)` pairs for zero-alloc evaluation.
    clip_key_morphs: Vec<Vec<Vec<(usize, f32)>>>,
    /// Pre-converted local socket frames aligned 1:1 with `skin.sockets`.
    socket_local_frames: Vec<Frame>,
    ragdoll_world: Vec<WorldCapsule>,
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

#[inline]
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

#[inline]
fn blend_frame_fast(fa: &Frame, fb: &Frame, alpha: f64) -> Frame {
    if alpha <= 0.0 {
        return fa.clone();
    }
    if alpha >= 1.0 {
        return fb.clone();
    }
    let translation = std::array::from_fn(|i| {
        ((1.0 - alpha) * f64::from(fa.translation[i]) + alpha * f64::from(fb.translation[i])) as f32
    });
    let qa = quat_from_mat3_f64(fa.rotation.map(|row| row.map(f64::from)));
    let qb = quat_from_mat3_f64(fb.rotation.map(|row| row.map(f64::from)));
    let q = quat_slerp_f64(qa, qb, alpha);
    let rotation = mat3_from_quat_f64(q).map(|row| row.map(|v| v as f32));
    Frame {
        translation,
        rotation,
    }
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
fn transform_point_mat4(m: &[f32; 16], p: [f32; 3]) -> [f32; 3] {
    let px = f64::from(p[0]);
    let py = f64::from(p[1]);
    let pz = f64::from(p[2]);
    let x = f64::from(m[0]) * px + f64::from(m[4]) * py + f64::from(m[8]) * pz + f64::from(m[12]);
    let y = f64::from(m[1]) * px + f64::from(m[5]) * py + f64::from(m[9]) * pz + f64::from(m[13]);
    let z = f64::from(m[2]) * px + f64::from(m[6]) * py + f64::from(m[10]) * pz + f64::from(m[14]);
    [x as f32, y as f32, z as f32]
}

fn advance_playback(state: &mut PlaybackState, clip: &Clip, dt_sec: f32) {
    let first_t = f64::from(clip.keys[0].time);
    let last_t = f64::from(clip.keys[clip.keys.len() - 1].time);
    let duration = last_t - first_t;
    let next_t = f64::from(state.time_sec) + f64::from(dt_sec) * f64::from(state.speed);
    if state.looping && duration > 0.0 {
        state.time_sec = (first_t + (next_t - first_t).rem_euclid(duration)) as f32;
    } else {
        state.time_sec = next_t.clamp(first_t, last_t) as f32;
    }
}

fn sample_clip_into(
    rest_local_frames: &[Frame],
    clip: &Clip,
    clip_morphs: &[Vec<(usize, f32)>],
    time_sec: f32,
    looping: bool,
    dst_frames: &mut [Frame],
    dst_morphs: &mut [f32],
) {
    let bone_count = rest_local_frames.len();
    dst_morphs.fill(0.0);

    if clip.keys.len() == 1 {
        let key_pose = &clip.keys[0].pose;
        for i in 0..bone_count {
            dst_frames[i] = key_pose
                .local_transforms
                .get(i)
                .unwrap_or(&rest_local_frames[i])
                .clone();
        }
        for &(mi, w) in &clip_morphs[0] {
            dst_morphs[mi] = w;
        }
        return;
    }

    let first_t = f64::from(clip.keys[0].time);
    let last_idx = clip.keys.len() - 1;
    let last_t = f64::from(clip.keys[last_idx].time);
    let duration = last_t - first_t;
    let eval_t = if looping && duration > 0.0 {
        first_t + (f64::from(time_sec) - first_t).rem_euclid(duration)
    } else {
        f64::from(time_sec).clamp(first_t, last_t)
    };

    let (idx0, idx1, alpha) = if eval_t <= first_t {
        (0, 0, 0.0)
    } else if eval_t >= last_t {
        (last_idx, last_idx, 0.0)
    } else {
        let idx = clip
            .keys
            .partition_point(|k| f64::from(k.time) <= eval_t)
            .clamp(1, last_idx);
        let t0 = f64::from(clip.keys[idx - 1].time);
        let t1 = f64::from(clip.keys[idx].time);
        let span = t1 - t0;
        let t = if span > 0.0 {
            ((eval_t - t0) / span).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (idx - 1, idx, t)
    };

    let p0 = &clip.keys[idx0].pose;
    let p1 = &clip.keys[idx1].pose;
    if idx0 == idx1 || alpha == 0.0 {
        for i in 0..bone_count {
            dst_frames[i] = p0
                .local_transforms
                .get(i)
                .unwrap_or(&rest_local_frames[i])
                .clone();
        }
        for &(mi, w) in &clip_morphs[idx0] {
            dst_morphs[mi] = w;
        }
    } else {
        for i in 0..bone_count {
            let fa = p0.local_transforms.get(i).unwrap_or(&rest_local_frames[i]);
            let fb = p1.local_transforms.get(i).unwrap_or(&rest_local_frames[i]);
            dst_frames[i] = blend_frame_fast(fa, fb, alpha);
        }
        let one_minus = 1.0 - alpha;
        for &(mi, w) in &clip_morphs[idx0] {
            dst_morphs[mi] = (one_minus * f64::from(w)) as f32;
        }
        for &(mi, w) in &clip_morphs[idx1] {
            dst_morphs[mi] = (f64::from(dst_morphs[mi]) + alpha * f64::from(w)) as f32;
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
            let frame = Frame {
                translation: bone.rest_translation,
                rotation: bone.rest_rotation,
            };
            validate_frame(&frame)?;
            rest_local_frames.push(frame);
        }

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
        for cap in &skin.ragdoll_capsules {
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
        let blend_frames_a = rest_local_frames.clone();
        let blend_frames_b = rest_local_frames.clone();

        let mut animator = Self {
            skin,
            rest_local_frames,
            local_frames,
            world_frames,
            blend_frames_a,
            blend_frames_b,
            skin_matrices: vec![IDENTITY_MAT4; bone_count],
            morph_weights: vec![0.0_f32; morph_count],
            morph_weights_a: vec![0.0_f32; morph_count],
            morph_weights_b: vec![0.0_f32; morph_count],
            morph_overrides: vec![None; morph_count],
            clip_key_morphs,
            socket_local_frames,
            ragdoll_world,
            bone_index_by_name,
            clip_index_by_name,
            socket_index_by_name,
            morph_index_by_name,
            playback: ActivePlayback::Rest,
        };
        animator.evaluate();
        Ok(animator)
    }

    /// Starts playing `clip_name` from `t = 0.0` at `speed = 1.0` and evaluates immediately.
    pub fn play_clip(&mut self, clip_name: &str, looping: bool) -> Result<(), ModelError> {
        if !self.clip_index_by_name.contains_key(clip_name) {
            return Err(invalid(format!("unknown animation clip '{clip_name}'")));
        }
        self.playback = ActivePlayback::Playing(PlaybackState {
            clip_name: clip_name.to_owned(),
            time_sec: 0.0,
            speed: 1.0,
            looping,
        });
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
        if !self.clip_index_by_name.contains_key(clip_name) {
            return Err(invalid(format!("unknown animation clip '{clip_name}'")));
        }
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
        let from = match std::mem::replace(&mut self.playback, ActivePlayback::Rest) {
            ActivePlayback::Playing(p) => p,
            ActivePlayback::Crossfading(cf) => cf.to,
            ActivePlayback::Rest => PlaybackState {
                clip_name: String::new(),
                time_sec: 0.0,
                speed: 1.0,
                looping: false,
            },
        };
        self.playback = ActivePlayback::Crossfading(CrossfadeState {
            from,
            to,
            elapsed_sec: 0.0,
            duration_sec,
        });
        self.evaluate();
        Ok(())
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

    /// Advances playback / crossfade time by `dt_sec` and re-evaluates all bone, skinning,
    /// morph, and ragdoll outputs in-place with zero heap allocations.
    pub fn tick(&mut self, dt_sec: f32) {
        if !dt_sec.is_finite() || dt_sec < 0.0 {
            return;
        }
        let mut completed_crossfade = false;
        match &mut self.playback {
            ActivePlayback::Rest => {}
            ActivePlayback::Playing(state) => {
                if let Some(&ci) = self.clip_index_by_name.get(&state.clip_name) {
                    advance_playback(state, &self.skin.clips[ci], dt_sec);
                }
            }
            ActivePlayback::Crossfading(cf) => {
                if let Some(&from_ci) = self.clip_index_by_name.get(&cf.from.clip_name) {
                    advance_playback(&mut cf.from, &self.skin.clips[from_ci], dt_sec);
                }
                if let Some(&to_ci) = self.clip_index_by_name.get(&cf.to.clip_name) {
                    advance_playback(&mut cf.to, &self.skin.clips[to_ci], dt_sec);
                }
                cf.elapsed_sec += dt_sec;
                if cf.elapsed_sec >= cf.duration_sec {
                    completed_crossfade = true;
                }
            }
        }
        if completed_crossfade
            && let ActivePlayback::Crossfading(cf) =
                std::mem::replace(&mut self.playback, ActivePlayback::Rest)
        {
            self.playback = ActivePlayback::Playing(cf.to);
        }
        self.evaluate();
    }

    /// Evaluates the current animation/crossfade pose into pre-allocated `local_frames`,
    /// `world_frames`, GPU-ready column-major `skin_matrices`, `morph_weights`, and
    /// `ragdoll_world` capsules with zero heap allocations.
    pub fn evaluate(&mut self) {
        let bone_count = self.rest_local_frames.len();
        let morph_count = self.morph_weights.len();

        match &self.playback {
            ActivePlayback::Rest => {
                self.local_frames.clone_from_slice(&self.rest_local_frames);
                for mi in 0..morph_count {
                    self.morph_weights[mi] = self.morph_overrides[mi].unwrap_or(0.0);
                }
            }
            ActivePlayback::Playing(state) => {
                if let Some(&ci) = self.clip_index_by_name.get(&state.clip_name) {
                    sample_clip_into(
                        &self.rest_local_frames,
                        &self.skin.clips[ci],
                        &self.clip_key_morphs[ci],
                        state.time_sec,
                        state.looping,
                        &mut self.local_frames,
                        &mut self.morph_weights_a,
                    );
                    for mi in 0..morph_count {
                        self.morph_weights[mi] =
                            self.morph_overrides[mi].unwrap_or(self.morph_weights_a[mi]);
                    }
                } else {
                    self.local_frames.clone_from_slice(&self.rest_local_frames);
                    for mi in 0..morph_count {
                        self.morph_weights[mi] = self.morph_overrides[mi].unwrap_or(0.0);
                    }
                }
            }
            ActivePlayback::Crossfading(cf) => {
                let u = if cf.duration_sec > 0.0 {
                    (f64::from(cf.elapsed_sec) / f64::from(cf.duration_sec)).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                // Smooth C¹ cosine blend curve.
                let alpha = 0.5 - 0.5 * (PI * u).cos();

                if let Some(&from_ci) = self.clip_index_by_name.get(&cf.from.clip_name) {
                    sample_clip_into(
                        &self.rest_local_frames,
                        &self.skin.clips[from_ci],
                        &self.clip_key_morphs[from_ci],
                        cf.from.time_sec,
                        cf.from.looping,
                        &mut self.blend_frames_a,
                        &mut self.morph_weights_a,
                    );
                } else {
                    self.blend_frames_a
                        .clone_from_slice(&self.rest_local_frames);
                    self.morph_weights_a.fill(0.0);
                }

                if let Some(&to_ci) = self.clip_index_by_name.get(&cf.to.clip_name) {
                    sample_clip_into(
                        &self.rest_local_frames,
                        &self.skin.clips[to_ci],
                        &self.clip_key_morphs[to_ci],
                        cf.to.time_sec,
                        cf.to.looping,
                        &mut self.blend_frames_b,
                        &mut self.morph_weights_b,
                    );
                } else {
                    self.blend_frames_b
                        .clone_from_slice(&self.rest_local_frames);
                    self.morph_weights_b.fill(0.0);
                }

                for i in 0..bone_count {
                    self.local_frames[i] =
                        blend_frame_fast(&self.blend_frames_a[i], &self.blend_frames_b[i], alpha);
                }
                let one_minus = 1.0 - alpha;
                for mi in 0..morph_count {
                    let blended = (one_minus * f64::from(self.morph_weights_a[mi])
                        + alpha * f64::from(self.morph_weights_b[mi]))
                        as f32;
                    self.morph_weights[mi] = self.morph_overrides[mi].unwrap_or(blended);
                }
            }
        }

        self.recompute_world_and_outputs();
    }

    fn recompute_world_and_outputs(&mut self) {
        let bone_count = self.skin.bones.len();
        for i in 0..bone_count {
            let world = match self.skin.bones[i].parent {
                Some(p) => compose_frame_f64(&self.world_frames[p as usize], &self.local_frames[i]),
                None => self.local_frames[i].clone(),
            };
            let world_mat = frame_to_col_major_mat4(&world);
            self.skin_matrices[i] =
                mul_col_major_mat4_f64(&world_mat, &self.skin.bones[i].inverse_bind_matrix);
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

        let r_root_new = mat3_from_quat_f64(quat_from_mat3_f64(mul_mat3_f64(r_du, r_root_old)));
        let r_mid_new = mat3_from_quat_f64(quat_from_mat3_f64(mul_mat3_f64(r_dl, r_mid_old)));

        let l_root_rot = match self.skin.bones[root_idx].parent {
            Some(p) => {
                let r_parent = self.world_frames[p as usize]
                    .rotation
                    .map(|row| row.map(f64::from));
                mat3_from_quat_f64(quat_from_mat3_f64(mul_mat3_f64(
                    transpose_mat3_f64(r_parent),
                    r_root_new,
                )))
            }
            None => r_root_new,
        };
        let l_mid_rot = mat3_from_quat_f64(quat_from_mat3_f64(mul_mat3_f64(
            transpose_mat3_f64(r_root_new),
            r_mid_new,
        )));

        // Sanity-check right-handed orthonormality before committing.
        if dot(l_root_rot[0], cross(l_root_rot[1], l_root_rot[2])) < 0.999
            || dot(l_mid_rot[0], cross(l_mid_rot[1], l_mid_rot[2])) < 0.999
        {
            return Err(invalid("IK produced non-orthonormal bone rotation"));
        }

        self.local_frames[root_idx].rotation = l_root_rot.map(|row| row.map(|v| v as f32));
        self.local_frames[mid_idx].rotation = l_mid_rot.map(|row| row.map(|v| v as f32));

        // Propagate cleanly to end_bone and all descendants, and refresh skin_matrices + ragdoll_world.
        self.recompute_world_and_outputs();
        Ok(solved)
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

    /// Name of the active clip (or the target clip while crossfading), or `None` at rest.
    pub fn active_clip(&self) -> Option<&str> {
        match &self.playback {
            ActivePlayback::Rest => None,
            ActivePlayback::Playing(p) => Some(p.clip_name.as_str()),
            ActivePlayback::Crossfading(cf) => Some(cf.to.clip_name.as_str()),
        }
    }

    /// Returns `true` while a smooth crossfade transition is in progress.
    pub fn is_crossfading(&self) -> bool {
        matches!(self.playback, ActivePlayback::Crossfading(_))
    }

    /// Active playback state when playing a single clip (not rest or crossfading).
    pub fn playback_state(&self) -> Option<&PlaybackState> {
        match &self.playback {
            ActivePlayback::Playing(p) => Some(p),
            _ => None,
        }
    }

    /// Active crossfade state while crossfading.
    pub fn crossfade_state(&self) -> Option<&CrossfadeState> {
        match &self.playback {
            ActivePlayback::Crossfading(cf) => Some(cf),
            _ => None,
        }
    }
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
}
