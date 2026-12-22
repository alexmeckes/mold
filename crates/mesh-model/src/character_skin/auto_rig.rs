//! Automatic skeleton presets, heat-like distance/Laplacian skinning, and pose helpers.
use super::{
    Bone, Clip, DFrame, Definition, Influence, MAX_BONES, MAX_INFLUENCES, MAX_MORPHS, MorphDelta,
    MorphTarget, Pose, PoseKey, PoseReport, bind, deform, skin_frames, sub, valid_name, validate,
    validate_frame, validate_pose, world64,
};
use crate::{ModelError, PolyMesh, assembly::Frame, cross, dot, invalid, triangulate};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RigPreset {
    Biped,
    HeroBiped,
    SpineChain,
    Hinge,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AnimationPreset {
    IdleBreathe,
    WalkCycle,
    WindSway,
    HingeSwing,
    AttackSwing,
    RunCycle,
    JumpLand,
    CrouchIdle,
    DodgeRoll,
    SwordSlash,
    BowDraw,
    HitReact,
    DeathCollapse,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MorphPreset {
    Inflate,
    SquashStretch,
    TaperTop,
    BendX,
    TwistZ,
    BulgeCenter,
    DamageDent,
    BlinkL,
    BlinkR,
    Smile,
    Snarl,
    Shock,
    MouthOpen,
    CheekPuff,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct AutoSkinOptions {
    pub falloff: f64,
    pub smooth_iterations: u32,
    pub smooth_factor: f64,
    pub max_influences: usize,
    pub min_weight: f64,
}

impl Default for AutoSkinOptions {
    fn default() -> Self {
        Self {
            falloff: 3.0,
            smooth_iterations: 4,
            smooth_factor: 0.45,
            max_influences: 4,
            min_weight: 1e-4,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct BoneSummary {
    pub index: u32,
    pub name: String,
    pub parent: Option<u32>,
    pub world_position: [f32; 3],
    pub influenced_vertices: usize,
    pub max_weight: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct AutoRigReport {
    pub definition: Definition,
    pub bone_summaries: Vec<BoneSummary>,
    pub average_influences_per_vertex: f32,
}

fn euler_xyz_rotation_f64(rotation_deg: [f64; 3]) -> Result<[[f64; 3]; 3], ModelError> {
    if rotation_deg.iter().any(|x| !x.is_finite()) {
        return Err(invalid("Euler rotation angles must be finite"));
    }
    let [rx, ry, rz] = rotation_deg.map(f64::to_radians);
    let (sx, cx) = rx.sin_cos();
    let (sy, cy) = ry.sin_cos();
    let (sz, cz) = rz.sin_cos();

    // Exact Rz * Ry * Rx in f64.
    Ok([
        [cz * cy, cz * sy * sx - sz * cx, cz * sy * cx + sz * sx],
        [sz * cy, sz * sy * sx + cz * cx, sz * sy * cx - cz * sx],
        [-sy, cy * sx, cy * cx],
    ])
}

/// Builds a validated `Frame` from translation and XYZ Euler degrees (`Rz * Ry * Rx`).
pub fn frame_from_translation_euler_deg(
    translation: [f32; 3],
    rotation_deg: [f64; 3],
) -> Result<Frame, ModelError> {
    let rotation = euler_xyz_rotation_f64(rotation_deg)?.map(|row| row.map(|v| v as f32));
    let frame = Frame {
        translation,
        rotation,
    };
    validate_frame(&frame)?;
    Ok(frame)
}

fn mesh_aabb(source: &PolyMesh) -> Result<([f64; 3], [f64; 3]), ModelError> {
    if source.vertices.is_empty() {
        return Err(invalid("auto-rigging requires a non-empty mesh"));
    }
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for pos in source.vertices.values() {
        for (k, &coord) in pos.iter().enumerate() {
            let v = f64::from(coord);
            if !v.is_finite() {
                return Err(invalid("auto-rigging requires finite vertex coordinates"));
            }
            min[k] = min[k].min(v);
            max[k] = max[k].max(v);
        }
    }
    Ok((min, max))
}

fn bones_from_world(specs: Vec<(String, Option<u32>, [f64; 3])>) -> Result<Vec<Bone>, ModelError> {
    let mut world_positions: Vec<[f64; 3]> = Vec::with_capacity(specs.len());
    let mut bones = Vec::with_capacity(specs.len());
    for (idx, (name, parent, world)) in specs.into_iter().enumerate() {
        if parent.is_some_and(|p| p as usize >= idx) {
            return Err(invalid("preset bone parent must strictly precede child"));
        }
        let local_t = match parent {
            Some(p) => {
                let parent_world = world_positions[p as usize];
                std::array::from_fn(|k| (world[k] - parent_world[k]) as f32)
            }
            None => world.map(|v| v as f32),
        };
        let rest_local = Frame {
            translation: local_t,
            ..Frame::default()
        };
        validate_frame(&rest_local)?;
        world_positions.push(world);
        bones.push(Bone {
            name,
            parent,
            rest_local,
        });
    }
    Ok(bones)
}

fn hero_biped_specs(
    source: &PolyMesh,
    min: [f64; 3],
    max: [f64; 3],
) -> Vec<(String, Option<u32>, [f64; 3])> {
    let center: [f64; 3] = std::array::from_fn(|k| 0.5 * (min[k] + max[k]));
    let size = sub(max, min);
    let [sx, sy, sz] = size;
    // Snap near-zero X center to exact 0.0 so symmetric meshes yield exact L/R symmetry across X = 0.
    let cx = if center[0].abs() <= 1e-6 * sx.max(1.0) {
        0.0
    } else {
        center[0]
    };
    let cy = center[1];
    let min_z = min[2];

    // Measure head sub-band (z >= min_z + 0.85 * sz) for accurate eye/jaw placement on both
    // organic characters and bounding boxes.
    let head_z_cut = min_z + 0.85 * sz;
    let mut head_count = 0usize;
    let mut head_max_abs_x = 0.0_f64;
    let mut head_min_y = f64::INFINITY;
    let mut head_max_y = f64::NEG_INFINITY;

    // Measure leg band (0.08..=0.42 height) mean |x - cx| so hips/knees/feet sit inside legs
    // regardless of A-pose vs T-pose arm span.
    let leg_z_lo = min_z + 0.08 * sz;
    let leg_z_hi = min_z + 0.42 * sz;
    let mut leg_count = 0usize;
    let mut leg_abs_x_sum = 0.0_f64;

    // Symmetric radial X bins in upper torso/arm band to detect A-pose vs T-pose arm slope.
    let arm_z_lo = min_z + 0.42 * sz;
    let arm_z_hi = min_z + 0.90 * sz;
    let sh_z_lo = min_z + 0.72 * sz;
    let sh_z_hi = min_z + 0.88 * sz;

    let mut sh_count = 0usize;
    let mut sh_z_sum = 0.0_f64;
    let mut sh_z_min = f64::INFINITY;
    let mut sh_z_max = f64::NEG_INFINITY;

    let mut el_count = 0usize;
    let mut el_z_sum = 0.0_f64;
    let mut el_z_min = f64::INFINITY;
    let mut el_z_max = f64::NEG_INFINITY;

    let mut ha_count = 0usize;
    let mut ha_z_sum = 0.0_f64;
    let mut ha_z_min = f64::INFINITY;
    let mut ha_z_max = f64::NEG_INFINITY;

    for pos in source.vertices.values() {
        let px = f64::from(pos[0]);
        let py = f64::from(pos[1]);
        let pz = f64::from(pos[2]);
        let ax = (px - cx).abs();

        if pz >= head_z_cut {
            head_count += 1;
            head_max_abs_x = head_max_abs_x.max(ax);
            head_min_y = head_min_y.min(py);
            head_max_y = head_max_y.max(py);
        }
        if pz >= leg_z_lo && pz <= leg_z_hi && ax > 0.02 * sx {
            leg_count += 1;
            leg_abs_x_sum += ax;
        }
        if pz >= sh_z_lo && pz <= sh_z_hi && ax >= 0.12 * sx && ax <= 0.20 * sx {
            sh_count += 1;
            sh_z_sum += pz;
            sh_z_min = sh_z_min.min(pz);
            sh_z_max = sh_z_max.max(pz);
        }
        if pz >= arm_z_lo && pz <= arm_z_hi {
            if ax >= 0.23 * sx && ax <= 0.33 * sx {
                el_count += 1;
                el_z_sum += pz;
                el_z_min = el_z_min.min(pz);
                el_z_max = el_z_max.max(pz);
            } else if ax >= 0.35 * sx && ax <= 0.48 * sx {
                ha_count += 1;
                ha_z_sum += pz;
                ha_z_min = ha_z_min.min(pz);
                ha_z_max = ha_z_max.max(pz);
            }
        }
    }

    let clavicle_x = 0.07 * sx;
    let shoulder_x = 0.15 * sx;
    let elbow_x = 0.28 * sx;
    let hand_x = 0.41 * sx;

    // Default A-pose arm heights, adapted smoothly when slender outstretched arms are detected.
    let mut shoulder_z = min_z + 0.79 * sz;
    let mut elbow_z = min_z + 0.69 * sz;
    let mut hand_z = min_z + 0.59 * sz;

    if ha_count >= 4 && (ha_z_max - ha_z_min) <= 0.24 * sz {
        hand_z = (ha_z_sum / ha_count as f64).clamp(min_z + 0.46 * sz, min_z + 0.85 * sz);
        if sh_count >= 4 && (sh_z_max - sh_z_min) <= 0.18 * sz {
            shoulder_z = (sh_z_sum / sh_count as f64).clamp(min_z + 0.74 * sz, min_z + 0.85 * sz);
        }
        if el_count >= 4 && (el_z_max - el_z_min) <= 0.26 * sz {
            elbow_z = (el_z_sum / el_count as f64).clamp(min_z + 0.52 * sz, min_z + 0.85 * sz);
        } else {
            elbow_z = 0.5 * (shoulder_z + hand_z);
        }
    }
    let clavicle_z = (shoulder_z - 0.005 * sz).clamp(min_z + 0.74 * sz, min_z + 0.84 * sz);

    let leg_x = if leg_count >= 4 {
        (leg_abs_x_sum / leg_count as f64).clamp(0.05 * sx, 0.14 * sx)
    } else {
        0.12 * sx
    };

    let (eye_x, eye_y, jaw_y) = if head_count >= 4 && head_max_y > head_min_y {
        let head_cy = 0.5 * (head_min_y + head_max_y);
        let head_half_y = 0.5 * (head_max_y - head_min_y);
        let ex = (0.36 * head_max_abs_x).clamp(0.015 * sx, 0.08 * sx);
        let ey = (head_cy + (0.55 * head_half_y).min(0.28 * sy)).clamp(min[1], max[1]);
        let jy = (head_cy + (0.42 * head_half_y).min(0.24 * sy)).clamp(min[1], max[1]);
        (ex, ey, jy)
    } else {
        (
            0.045 * sx,
            (cy + 0.22 * sy).clamp(min[1], max[1]),
            (cy + 0.18 * sy).clamp(min[1], max[1]),
        )
    };

    let clamp_pt = |p: [f64; 3]| -> [f64; 3] {
        [
            p[0].clamp(min[0], max[0]),
            p[1].clamp(min[1], max[1]),
            p[2].clamp(min[2], max[2]),
        ]
    };

    vec![
        ("root".into(), None, clamp_pt([cx, cy, min_z + 0.50 * sz])),
        (
            "spine".into(),
            Some(0),
            clamp_pt([cx, cy, min_z + 0.60 * sz]),
        ),
        (
            "chest".into(),
            Some(1),
            clamp_pt([cx, cy, min_z + 0.73 * sz]),
        ),
        (
            "neck".into(),
            Some(2),
            clamp_pt([cx, cy, min_z + 0.835 * sz]),
        ),
        (
            "head".into(),
            Some(3),
            clamp_pt([cx, cy, min_z + 0.915 * sz]),
        ),
        (
            "jaw".into(),
            Some(4),
            clamp_pt([cx, jaw_y, min_z + 0.875 * sz]),
        ),
        (
            "eye_l".into(),
            Some(4),
            clamp_pt([cx + eye_x, eye_y, min_z + 0.935 * sz]),
        ),
        (
            "eye_r".into(),
            Some(4),
            clamp_pt([cx - eye_x, eye_y, min_z + 0.935 * sz]),
        ),
        (
            "clavicle_l".into(),
            Some(2),
            clamp_pt([cx + clavicle_x, cy, clavicle_z]),
        ),
        (
            "arm_l".into(),
            Some(8),
            clamp_pt([cx + shoulder_x, cy, shoulder_z]),
        ),
        (
            "forearm_l".into(),
            Some(9),
            clamp_pt([cx + elbow_x, cy, elbow_z]),
        ),
        (
            "hand_l".into(),
            Some(10),
            clamp_pt([cx + hand_x, cy, hand_z]),
        ),
        (
            "clavicle_r".into(),
            Some(2),
            clamp_pt([cx - clavicle_x, cy, clavicle_z]),
        ),
        (
            "arm_r".into(),
            Some(12),
            clamp_pt([cx - shoulder_x, cy, shoulder_z]),
        ),
        (
            "forearm_r".into(),
            Some(13),
            clamp_pt([cx - elbow_x, cy, elbow_z]),
        ),
        (
            "hand_r".into(),
            Some(14),
            clamp_pt([cx - hand_x, cy, hand_z]),
        ),
        (
            "leg_l".into(),
            Some(0),
            clamp_pt([cx + leg_x, cy, min_z + 0.47 * sz]),
        ),
        (
            "shin_l".into(),
            Some(16),
            clamp_pt([cx + leg_x, cy, min_z + 0.255 * sz]),
        ),
        (
            "foot_l".into(),
            Some(17),
            clamp_pt([cx + leg_x, cy, min_z + 0.04 * sz]),
        ),
        (
            "leg_r".into(),
            Some(0),
            clamp_pt([cx - leg_x, cy, min_z + 0.47 * sz]),
        ),
        (
            "shin_r".into(),
            Some(19),
            clamp_pt([cx - leg_x, cy, min_z + 0.255 * sz]),
        ),
        (
            "foot_r".into(),
            Some(20),
            clamp_pt([cx - leg_x, cy, min_z + 0.04 * sz]),
        ),
    ]
}

/// Generates a preset bone hierarchy fitted to `source`'s AABB.
pub fn preset_bones(
    source: &PolyMesh,
    preset: RigPreset,
    chain_bones: Option<usize>,
) -> Result<Vec<Bone>, ModelError> {
    let (min, max) = mesh_aabb(source)?;
    let center: [f64; 3] = std::array::from_fn(|k| 0.5 * (min[k] + max[k]));
    let size = sub(max, min);
    let [cx, cy, _] = center;
    let [sx, _, sz] = size;
    let [_, max_y, _] = max;
    let [_, _, min_z] = min;

    let specs = match preset {
        RigPreset::SpineChain => {
            let n = chain_bones.unwrap_or(4);
            if !(2..=32).contains(&n) {
                return Err(invalid("spine_chain preset requires 2..=32 bones"));
            }
            let denom = (n - 1) as f64;
            (0..n)
                .map(|i| {
                    let t = i as f64 / denom;
                    let z = min_z + (0.05 + 0.90 * t) * sz;
                    let parent = i.checked_sub(1).map(|p| p as u32);
                    (format!("bone_{i}"), parent, [cx, cy, z])
                })
                .collect()
        }
        RigPreset::Hinge => vec![
            ("base".into(), None, [cx, cy, min_z]),
            ("lid".into(), Some(0), [cx, max_y, min_z + 0.65 * sz]),
        ],
        RigPreset::HeroBiped => hero_biped_specs(source, min, max),
        RigPreset::Biped => vec![
            ("root".into(), None, [cx, cy, min_z + 0.48 * sz]),
            ("spine".into(), Some(0), [cx, cy, min_z + 0.58 * sz]),
            ("chest".into(), Some(1), [cx, cy, min_z + 0.72 * sz]),
            ("neck".into(), Some(2), [cx, cy, min_z + 0.83 * sz]),
            ("head".into(), Some(3), [cx, cy, min_z + 0.92 * sz]),
            (
                "arm_l".into(),
                Some(2),
                [cx - 0.22 * sx, cy, min_z + 0.76 * sz],
            ),
            (
                "forearm_l".into(),
                Some(5),
                [cx - 0.38 * sx, cy, min_z + 0.62 * sz],
            ),
            (
                "arm_r".into(),
                Some(2),
                [cx + 0.22 * sx, cy, min_z + 0.76 * sz],
            ),
            (
                "forearm_r".into(),
                Some(7),
                [cx + 0.38 * sx, cy, min_z + 0.62 * sz],
            ),
            (
                "leg_l".into(),
                Some(0),
                [cx - 0.14 * sx, cy, min_z + 0.44 * sz],
            ),
            (
                "shin_l".into(),
                Some(9),
                [cx - 0.14 * sx, cy, min_z + 0.22 * sz],
            ),
            (
                "leg_r".into(),
                Some(0),
                [cx + 0.14 * sx, cy, min_z + 0.44 * sz],
            ),
            (
                "shin_r".into(),
                Some(11),
                [cx + 0.14 * sx, cy, min_z + 0.22 * sz],
            ),
        ],
    };

    bones_from_world(specs)
}

fn validate_options(options: &AutoSkinOptions) -> Result<(), ModelError> {
    if !options.falloff.is_finite() || !(0.5..=12.0).contains(&options.falloff) {
        return Err(invalid("auto_skin falloff must be finite in 0.5..=12.0"));
    }
    if options.smooth_iterations > 32 {
        return Err(invalid("auto_skin smooth_iterations must be <= 32"));
    }
    if !options.smooth_factor.is_finite() || !(0.0..=1.0).contains(&options.smooth_factor) {
        return Err(invalid(
            "auto_skin smooth_factor must be finite in 0.0..=1.0",
        ));
    }
    if !(1..=MAX_INFLUENCES).contains(&options.max_influences) {
        return Err(invalid(
            "auto_skin max_influences must be in 1..=MAX_INFLUENCES",
        ));
    }
    if !options.min_weight.is_finite() || !(0.0..=0.25).contains(&options.min_weight) {
        return Err(invalid("auto_skin min_weight must be finite in 0.0..=0.25"));
    }
    Ok(())
}

fn validate_bones(bones: &[Bone]) -> Result<(), ModelError> {
    if bones.is_empty() || bones.len() > MAX_BONES {
        return Err(invalid("auto_bind requires 1..=256 bones"));
    }
    let mut names = BTreeSet::new();
    for (i, b) in bones.iter().enumerate() {
        valid_name(&b.name)?;
        validate_frame(&b.rest_local)?;
        if !names.insert(&b.name) || b.parent.is_some_and(|p| p as usize >= i) {
            return Err(invalid(
                "bone names must be unique and parents must precede children",
            ));
        }
    }
    Ok(())
}

fn rest_world_frames(bones: &[Bone]) -> Vec<DFrame> {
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

fn point_segment_dist(p: [f64; 3], a: [f64; 3], b: [f64; 3]) -> f64 {
    let ab = sub(b, a);
    let ap = sub(p, a);
    let ab_len_sq = dot(ab, ab);
    if ab_len_sq <= 1e-24 {
        return dot(ap, ap).sqrt();
    }
    let t = (dot(ap, ab) / ab_len_sq).clamp(0.0, 1.0);
    let closest = std::array::from_fn(|k| a[k] + t * ab[k]);
    let diff = sub(p, closest);
    dot(diff, diff).sqrt()
}

/// Computes automatic inverse-distance + Laplacian-smoothed skin weights and binds them.
pub fn auto_bind(
    source: &PolyMesh,
    revision: u64,
    bones: Vec<Bone>,
    options: &AutoSkinOptions,
) -> Result<AutoRigReport, ModelError> {
    validate_options(options)?;
    validate_bones(&bones)?;

    let (min, max) = mesh_aabb(source)?;
    let size = sub(max, min);
    let diag = dot(size, size).sqrt();
    if !diag.is_finite() || diag <= 0.0 {
        return Err(invalid("auto_bind requires non-degenerate mesh bounds"));
    }

    let bone_count = bones.len();
    let world_frames = rest_world_frames(&bones);
    let heads: Vec<[f64; 3]> = world_frames.iter().map(|f| f.translation).collect();

    let mut children = vec![Vec::new(); bone_count];
    for (i, b) in bones.iter().enumerate() {
        if let Some(p) = b.parent {
            children[p as usize].push(i);
        }
    }

    let segments: Vec<([f64; 3], [f64; 3])> = (0..bone_count)
        .map(|i| {
            let head = heads[i];
            let tail = if !children[i].is_empty() {
                let count = children[i].len() as f64;
                let mut sum = [0.0f64; 3];
                for &c in &children[i] {
                    for (dst, &src) in sum.iter_mut().zip(&heads[c]) {
                        *dst += src;
                    }
                }
                sum.map(|v| v / count)
            } else if let Some(p) = bones[i].parent {
                let parent_head = heads[p as usize];
                std::array::from_fn(|k| head[k] + 0.35 * (head[k] - parent_head[k]))
            } else {
                head
            };
            (head, tail)
        })
        .collect();

    let eps = (diag * 1e-4).powf(options.falloff).max(1e-12);
    let v_count = source.vertices.len();
    let mut cur = Vec::with_capacity(v_count);
    let mut vert_index = BTreeMap::new();

    for (vi, (&vid, pos)) in source.vertices.iter().enumerate() {
        vert_index.insert(vid, vi);
        let p = pos.map(f64::from);
        let mut row = Vec::with_capacity(bone_count);
        let mut nearest_bone = 0usize;
        let mut nearest_dist = f64::INFINITY;
        for (b, &(head, tail)) in segments.iter().enumerate() {
            let d = point_segment_dist(p, head, tail);
            if d < nearest_dist {
                nearest_dist = d;
                nearest_bone = b;
            }
            row.push(1.0 / (d.powf(options.falloff) + eps));
        }
        let total: f64 = row.iter().sum();
        if total > 0.0 && total.is_finite() {
            for w in &mut row {
                *w /= total;
            }
        } else {
            row.fill(0.0);
            row[nearest_bone] = 1.0;
        }
        cur.push(row);
    }

    if options.smooth_iterations > 0 && options.smooth_factor > 0.0 {
        let mut adj_sets = vec![BTreeSet::new(); v_count];
        for edge in source.edges.values() {
            if let (Some(&a), Some(&b)) = (
                vert_index.get(&edge.vertices[0]),
                vert_index.get(&edge.vertices[1]),
            ) && a != b
            {
                adj_sets[a].insert(b);
                adj_sets[b].insert(a);
            }
        }
        let neighbors: Vec<Vec<usize>> = adj_sets
            .into_iter()
            .map(|set| set.into_iter().collect())
            .collect();

        let factor = options.smooth_factor;
        let keep = 1.0 - factor;
        let mut next = vec![vec![0.0f64; bone_count]; v_count];
        for _ in 0..options.smooth_iterations {
            for v in 0..v_count {
                if neighbors[v].is_empty() {
                    next[v].copy_from_slice(&cur[v]);
                    continue;
                }
                let deg = neighbors[v].len() as f64;
                let mut sum = 0.0f64;
                for (b, dst) in next[v].iter_mut().enumerate() {
                    let avg = neighbors[v].iter().map(|&n| cur[n][b]).sum::<f64>() / deg;
                    let val = keep * cur[v][b] + factor * avg;
                    *dst = val;
                    sum += val;
                }
                if sum > 0.0 && sum.is_finite() {
                    for w in &mut next[v] {
                        *w /= sum;
                    }
                }
            }
            std::mem::swap(&mut cur, &mut next);
        }
    }

    let mut weights = Vec::with_capacity(v_count);
    for row in &cur {
        let mut ranked: Vec<(u32, f64)> = row
            .iter()
            .enumerate()
            .map(|(b, &w)| (b as u32, w))
            .collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

        let mut kept = Vec::with_capacity(options.max_influences);
        for (idx, &(bone, w)) in ranked.iter().take(options.max_influences).enumerate() {
            if idx == 0 {
                kept.push((bone, if w > 0.0 { w } else { 1.0 }));
            } else if w >= options.min_weight && w > 0.0 {
                kept.push((bone, w));
            }
        }

        let total: f64 = kept.iter().map(|&(_, w)| w).sum();
        let mut influences: Vec<Influence> = kept
            .into_iter()
            .filter_map(|(bone, w)| {
                let norm = (w / total) as f32;
                (norm > 0.0).then_some(Influence { bone, weight: norm })
            })
            .collect();
        if influences.is_empty() {
            influences.push(Influence {
                bone: ranked[0].0,
                weight: 1.0,
            });
        }
        influences.sort_by_key(|inf| inf.bone);
        weights.push(influences);
    }

    let definition = bind(source, revision, bones, weights)?;
    let bound_world = world64(&definition, &Pose::default());

    let mut influenced_counts = vec![0usize; definition.bones.len()];
    let mut max_weights = vec![0.0f32; definition.bones.len()];
    let mut total_influences = 0usize;
    for vertex_weights in &definition.weights {
        total_influences += vertex_weights.len();
        for inf in vertex_weights {
            let b = inf.bone as usize;
            if inf.weight > 0.01 {
                influenced_counts[b] += 1;
            }
            if inf.weight > max_weights[b] {
                max_weights[b] = inf.weight;
            }
        }
    }

    let bone_summaries = definition
        .bones
        .iter()
        .enumerate()
        .map(|(i, bone)| BoneSummary {
            index: i as u32,
            name: bone.name.clone(),
            parent: bone.parent,
            world_position: bound_world[i].translation.map(|v| v as f32),
            influenced_vertices: influenced_counts[i],
            max_weight: max_weights[i],
        })
        .collect();

    let average_influences_per_vertex =
        (total_influences as f64 / definition.weights.len() as f64) as f32;

    Ok(AutoRigReport {
        definition,
        bone_summaries,
        average_influences_per_vertex,
    })
}

/// Configuration for [`auto_bind_voxel_heat`] volumetric geodesic heat-diffusion skinning.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct VoxelHeatBindOptions {
    /// Grid resolution along the longest padded bounding-box axis (`12..=128`, default `48`).
    pub resolution: u32,
    /// Number of interior-only Gauss-Seidel screened heat-diffusion sweeps (`1..=2000`, default `64`).
    pub diffusion_iterations: u32,
    /// Maximum number of bone influences kept per vertex (`1..=4`, default `4`).
    pub max_influences: usize,
}

impl Default for VoxelHeatBindOptions {
    fn default() -> Self {
        Self {
            resolution: 48,
            diffusion_iterations: 64,
            max_influences: 4,
        }
    }
}

struct VoxelHeatTri {
    a: [f64; 3],
    b: [f64; 3],
    c: [f64; 3],
    lo: [f64; 3],
    hi: [f64; 3],
    centroid: [f64; 3],
    area: f64,
    area_normal: [f64; 3],
}

struct VoxelHeatBvhNode {
    centroid: [f64; 3],
    radius: f64,
    area_normal: [f64; 3],
    left: u32,
    right: u32,
    start: u32,
    count: u32,
}

struct VoxelHeatBvh {
    tris: Vec<VoxelHeatTri>,
    nodes: Vec<VoxelHeatBvhNode>,
}

impl VoxelHeatBvh {
    fn build(mut tris: Vec<VoxelHeatTri>) -> Self {
        let n = tris.len();
        let mut nodes = Vec::with_capacity(n.saturating_mul(2).max(1));
        if n > 0 {
            Self::build_node(&mut tris, &mut nodes, 0, n);
        }
        Self { tris, nodes }
    }

    fn build_node(
        tris: &mut [VoxelHeatTri],
        nodes: &mut Vec<VoxelHeatBvhNode>,
        start: usize,
        end: usize,
    ) -> u32 {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        let mut area_sum = 0.0f64;
        let mut w_centroid = [0.0f64; 3];
        let mut area_normal = [0.0f64; 3];
        for t in &tris[start..end] {
            for k in 0..3 {
                lo[k] = lo[k].min(t.lo[k]);
                hi[k] = hi[k].max(t.hi[k]);
                w_centroid[k] += t.area * t.centroid[k];
                area_normal[k] += t.area_normal[k];
            }
            area_sum += t.area;
        }
        let centroid = if area_sum > 1e-18 {
            [
                w_centroid[0] / area_sum,
                w_centroid[1] / area_sum,
                w_centroid[2] / area_sum,
            ]
        } else {
            [
                0.5 * (lo[0] + hi[0]),
                0.5 * (lo[1] + hi[1]),
                0.5 * (lo[2] + hi[2]),
            ]
        };
        let mut radius_sq = 0.0f64;
        for t in &tris[start..end] {
            for v in [t.a, t.b, t.c] {
                let d = sub(v, centroid);
                radius_sq = radius_sq.max(dot(d, d));
            }
        }
        let radius = radius_sq.sqrt();
        let count = end - start;
        let idx = nodes.len() as u32;
        nodes.push(VoxelHeatBvhNode {
            centroid,
            radius,
            area_normal,
            left: 0,
            right: 0,
            start: start as u32,
            count: count as u32,
        });
        if count <= 8 {
            return idx;
        }
        let ext = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
        let axis = if ext[0] >= ext[1] && ext[0] >= ext[2] {
            0
        } else if ext[1] >= ext[2] {
            1
        } else {
            2
        };
        let mid = start + count / 2;
        tris[start..end].sort_by(|a, b| {
            a.centroid[axis]
                .total_cmp(&b.centroid[axis])
                .then_with(|| a.centroid[0].total_cmp(&b.centroid[0]))
                .then_with(|| a.centroid[1].total_cmp(&b.centroid[1]))
                .then_with(|| a.centroid[2].total_cmp(&b.centroid[2]))
        });
        let left = Self::build_node(tris, nodes, start, mid);
        let right = Self::build_node(tris, nodes, mid, end);
        nodes[idx as usize].left = left;
        nodes[idx as usize].right = right;
        nodes[idx as usize].count = 0;
        idx
    }

    fn triangle_solid_angle(p: [f64; 3], t: &VoxelHeatTri) -> f64 {
        let ra = sub(t.a, p);
        let rb = sub(t.b, p);
        let rc = sub(t.c, p);
        let la = dot(ra, ra).sqrt();
        let lb = dot(rb, rb).sqrt();
        let lc = dot(rc, rc).sqrt();
        if la < 1e-12 || lb < 1e-12 || lc < 1e-12 {
            return 0.0;
        }
        let num = dot(ra, cross(rb, rc));
        let den = la * lb * lc + dot(ra, rb) * lc + dot(rb, rc) * la + dot(rc, ra) * lb;
        2.0 * num.atan2(den)
    }

    fn generalized_winding_number(&self, p: [f64; 3]) -> f64 {
        if self.nodes.is_empty() {
            return 0.0;
        }
        let mut stack = [0u32; 64];
        let mut sp = 1usize;
        stack[0] = 0;
        let mut omega = 0.0f64;
        while sp > 0 {
            sp -= 1;
            let node = &self.nodes[stack[sp] as usize];
            if node.count > 0 {
                let s = node.start as usize;
                let e = s + node.count as usize;
                for t in &self.tris[s..e] {
                    omega += Self::triangle_solid_angle(p, t);
                }
                continue;
            }
            let d = sub(node.centroid, p);
            let dist_sq = dot(d, d);
            // Far-field dipole approximation when strictly separated from node sphere.
            let thresh = 2.2 * node.radius;
            if dist_sq > thresh * thresh && dist_sq > 1e-18 {
                let inv_r3 = 1.0 / (dist_sq * dist_sq.sqrt());
                omega += dot(node.area_normal, d) * inv_r3;
                continue;
            }
            if sp + 2 <= stack.len() {
                stack[sp] = node.right;
                stack[sp + 1] = node.left;
                sp += 2;
            } else {
                // Fallback direct traversal if deep tree ever exceeds fixed stack.
                let mut dyn_stack = vec![node.right, node.left];
                while let Some(ni) = dyn_stack.pop() {
                    let cur = &self.nodes[ni as usize];
                    if cur.count > 0 {
                        let s = cur.start as usize;
                        let e = s + cur.count as usize;
                        for t in &self.tris[s..e] {
                            omega += Self::triangle_solid_angle(p, t);
                        }
                    } else {
                        dyn_stack.push(cur.right);
                        dyn_stack.push(cur.left);
                    }
                }
            }
        }
        omega / (4.0 * PI)
    }
}

/// Computes volumetric geodesic heat-diffusion skin weights (`auto_bind_voxel_heat`) over an
/// interior occupancy voxel grid classified via hierarchical BVH + Generalized Winding Numbers.
///
/// Exterior air gaps between closely-spaced limbs, legs, arms, or fingers act as zero-flux
/// barriers so bone heat diffuses strictly through interior mesh volume without cross-limb bleed.
pub fn auto_bind_voxel_heat(
    mesh: &PolyMesh,
    skeleton: &Definition,
    opts: &VoxelHeatBindOptions,
) -> Result<super::CharacterSkin, ModelError> {
    if !(12..=128).contains(&opts.resolution) {
        return Err(invalid(
            "auto_bind_voxel_heat resolution must be in 12..=128",
        ));
    }
    if !(1..=2000).contains(&opts.diffusion_iterations) {
        return Err(invalid(
            "auto_bind_voxel_heat diffusion_iterations must be in 1..=2000",
        ));
    }
    if !(1..=MAX_INFLUENCES).contains(&opts.max_influences) {
        return Err(invalid(
            "auto_bind_voxel_heat max_influences must be in 1..=4",
        ));
    }
    validate_bones(&skeleton.bones)?;

    let (min_b, max_b) = mesh_aabb(mesh)?;
    let size = sub(max_b, min_b);
    let max_extent = size[0].max(size[1]).max(size[2]);
    if !max_extent.is_finite() || max_extent <= 1e-12 {
        return Err(invalid(
            "auto_bind_voxel_heat requires non-degenerate mesh bounds",
        ));
    }

    let tri_data = triangulate(mesh)?;
    let mut bvh_tris = Vec::with_capacity(tri_data.mesh.triangles.len());
    let mut vert_normals = vec![[0.0f64; 3]; tri_data.vertex_ids.len()];
    for tri in &tri_data.mesh.triangles {
        let a = tri_data.mesh.positions[tri[0] as usize].map(f64::from);
        let b = tri_data.mesh.positions[tri[1] as usize].map(f64::from);
        let c = tri_data.mesh.positions[tri[2] as usize].map(f64::from);
        let n_raw = cross(sub(b, a), sub(c, a));
        let area2 = dot(n_raw, n_raw).sqrt();
        if !area2.is_finite() || area2 <= 1e-18 {
            continue;
        }
        let area_normal = [0.5 * n_raw[0], 0.5 * n_raw[1], 0.5 * n_raw[2]];
        for &vi in tri {
            let vn = &mut vert_normals[vi as usize];
            vn[0] += area_normal[0];
            vn[1] += area_normal[1];
            vn[2] += area_normal[2];
        }
        let centroid = [
            (a[0] + b[0] + c[0]) / 3.0,
            (a[1] + b[1] + c[1]) / 3.0,
            (a[2] + b[2] + c[2]) / 3.0,
        ];
        let lo = [
            a[0].min(b[0]).min(c[0]),
            a[1].min(b[1]).min(c[1]),
            a[2].min(b[2]).min(c[2]),
        ];
        let hi = [
            a[0].max(b[0]).max(c[0]),
            a[1].max(b[1]).max(c[1]),
            a[2].max(b[2]).max(c[2]),
        ];
        bvh_tris.push(VoxelHeatTri {
            a,
            b,
            c,
            lo,
            hi,
            centroid,
            area: 0.5 * area2,
            area_normal,
        });
    }
    for vn in &mut vert_normals {
        let len = dot(*vn, *vn).sqrt();
        if len > 1e-12 && len.is_finite() {
            vn[0] /= len;
            vn[1] /= len;
            vn[2] /= len;
        }
    }
    let bvh = VoxelHeatBvh::build(bvh_tris);

    // Build padded voxel grid; cell size derives from longest axis.
    let res = opts.resolution as usize;
    let cell = max_extent / (res.saturating_sub(4).max(8) as f64);
    let pad = 2.0 * cell;
    let origin = [min_b[0] - pad, min_b[1] - pad, min_b[2] - pad];
    let dims: [usize; 3] = std::array::from_fn(|k| {
        (((max_b[k] - min_b[k] + 2.0 * pad) / cell).ceil() as usize).clamp(5, 140)
    });
    let [nx, ny, nz] = dims;
    let total_voxels = nx * ny * nz;
    let flat = |ix: usize, iy: usize, iz: usize| (iz * ny + iy) * nx + ix;
    let voxel_center = |ix: usize, iy: usize, iz: usize| {
        [
            origin[0] + (ix as f64 + 0.5) * cell,
            origin[1] + (iy as f64 + 0.5) * cell,
            origin[2] + (iz as f64 + 0.5) * cell,
        ]
    };

    // Classify interior occupancy via hierarchical GWN (> 0.5 = inside solid, <= 0.5 = air barrier).
    let mut grid_to_active = vec![u32::MAX; total_voxels];
    let mut active_coords: Vec<[usize; 3]> = Vec::new();
    let mut active_centers: Vec<[f64; 3]> = Vec::new();
    for iz in 0..nz {
        for iy in 0..ny {
            for ix in 0..nx {
                let p = voxel_center(ix, iy, iz);
                if bvh.generalized_winding_number(p) > 0.5 {
                    let a_idx = active_coords.len() as u32;
                    grid_to_active[flat(ix, iy, iz)] = a_idx;
                    active_coords.push([ix, iy, iz]);
                    active_centers.push(p);
                }
            }
        }
    }

    if active_coords.is_empty() {
        return Err(invalid(
            "auto_bind_voxel_heat found no interior voxels at requested resolution (increase resolution or ensure closed outward-oriented mesh)",
        ));
    }

    let n_active = active_coords.len();
    let bone_count = skeleton.bones.len();
    let world_frames = rest_world_frames(&skeleton.bones);
    let heads: Vec<[f64; 3]> = world_frames.iter().map(|f| f.translation).collect();
    let mut children = vec![Vec::new(); bone_count];
    for (i, b) in skeleton.bones.iter().enumerate() {
        if let Some(p) = b.parent {
            children[p as usize].push(i);
        }
    }
    let segments: Vec<([f64; 3], [f64; 3])> = (0..bone_count)
        .map(|i| {
            let head = heads[i];
            let tail = if !children[i].is_empty() {
                let count = children[i].len() as f64;
                let mut sum = [0.0f64; 3];
                for &c in &children[i] {
                    for (dst, &src) in sum.iter_mut().zip(&heads[c]) {
                        *dst += src;
                    }
                }
                sum.map(|v| v / count)
            } else if let Some(p) = skeleton.bones[i].parent {
                let parent_head = heads[p as usize];
                std::array::from_fn(|k| head[k] + 0.35 * (head[k] - parent_head[k]))
            } else {
                head
            };
            (head, tail)
        })
        .collect();

    // Seed interior voxels along every bone segment (clamping to nearest interior voxel if a bone
    // sample lies slightly outside). When multiple bones touch the same voxel, assign it to the
    // strictly nearest bone segment for clean Dirichlet boundary conditions.
    let mut seed_owner: Vec<Option<(usize, f64)>> = vec![None; n_active];
    let mut bone_seeded = vec![false; bone_count];

    let pos_to_grid = |p: [f64; 3]| -> [usize; 3] {
        [
            ((p[0] - origin[0]) / cell)
                .floor()
                .clamp(0.0, (nx - 1) as f64) as usize,
            ((p[1] - origin[1]) / cell)
                .floor()
                .clamp(0.0, (ny - 1) as f64) as usize,
            ((p[2] - origin[2]) / cell)
                .floor()
                .clamp(0.0, (nz - 1) as f64) as usize,
        ]
    };

    for (b, &(head, tail)) in segments.iter().enumerate() {
        let seg_vec = sub(tail, head);
        let seg_len = dot(seg_vec, seg_vec).sqrt();
        let steps = ((seg_len / (0.35 * cell)).ceil() as usize).max(4);
        for s in 0..=steps {
            let t = s as f64 / steps as f64;
            let p = [
                head[0] + t * seg_vec[0],
                head[1] + t * seg_vec[1],
                head[2] + t * seg_vec[2],
            ];
            let [gx, gy, gz] = pos_to_grid(p);
            let a_idx = grid_to_active[flat(gx, gy, gz)];
            if a_idx != u32::MAX {
                let ai = a_idx as usize;
                let d = point_segment_dist(active_centers[ai], head, tail);
                let replace = match seed_owner[ai] {
                    None => true,
                    Some((prev_b, prev_d)) => {
                        d < prev_d - 1e-12 || ((d - prev_d).abs() <= 1e-12 && b < prev_b)
                    }
                };
                if replace {
                    seed_owner[ai] = Some((b, d));
                }
                bone_seeded[b] = true;
            }
        }
        if !bone_seeded[b] {
            // Clamp to globally nearest interior voxel for this bone segment.
            let mut best: Option<(usize, f64)> = None;
            for (ai, &center) in active_centers.iter().enumerate() {
                let d = point_segment_dist(center, head, tail);
                if best.is_none_or(|(_, bd)| d < bd) {
                    best = Some((ai, d));
                }
            }
            if let Some((ai, d)) = best {
                let replace = match seed_owner[ai] {
                    None => true,
                    Some((prev_b, prev_d)) => {
                        d < prev_d - 1e-12 || ((d - prev_d).abs() <= 1e-12 && b < prev_b)
                    }
                };
                if replace {
                    seed_owner[ai] = Some((b, d));
                }
            }
        }
    }

    // Build 6-connected interior-only adjacency list (zero flux across exterior air barriers!).
    let mut adj: Vec<[u32; 6]> = vec![[u32::MAX; 6]; n_active];
    let mut adj_len: Vec<u8> = vec![0; n_active];
    for (ai, &[ix, iy, iz]) in active_coords.iter().enumerate() {
        let mut cnt = 0usize;
        let offsets: [(isize, isize, isize); 6] = [
            (-1, 0, 0),
            (1, 0, 0),
            (0, -1, 0),
            (0, 1, 0),
            (0, 0, -1),
            (0, 0, 1),
        ];
        for (dx, dy, dz) in offsets {
            let nx_i = ix as isize + dx;
            let ny_i = iy as isize + dy;
            let nz_i = iz as isize + dz;
            if nx_i >= 0
                && ny_i >= 0
                && nz_i >= 0
                && (nx_i as usize) < nx
                && (ny_i as usize) < ny
                && (nz_i as usize) < nz
            {
                let nb = grid_to_active[flat(nx_i as usize, ny_i as usize, nz_i as usize)];
                if nb != u32::MAX {
                    adj[ai][cnt] = nb;
                    cnt += 1;
                }
            }
        }
        adj_len[ai] = cnt as u8;
    }

    // Solve screened discrete heat diffusion per bone via deterministic Gauss-Seidel sweeps:
    // Dirichlet boundary: u_b = 1.0 on bone b's seed voxels, 0.0 on other bones' seed voxels.
    // Neumann zero-flux boundary across all exterior air voxels.
    let absorption = 0.008_f64;
    let keep_factor = 1.0 - absorption;
    let mut heat_fields: Vec<Vec<f64>> = Vec::with_capacity(bone_count);
    for b in 0..bone_count {
        let mut u = vec![0.0f64; n_active];
        for (ai, own) in seed_owner.iter().enumerate() {
            if let Some((ob, _)) = *own
                && ob == b
            {
                u[ai] = 1.0;
            }
        }
        for _ in 0..opts.diffusion_iterations {
            for ai in 0..n_active {
                if seed_owner[ai].is_some() {
                    continue;
                }
                let deg = adj_len[ai] as usize;
                if deg == 0 {
                    continue;
                }
                let mut sum = 0.0f64;
                for k in 0..deg {
                    sum += u[adj[ai][k] as usize];
                }
                u[ai] = keep_factor * (sum / deg as f64);
            }
        }
        heat_fields.push(u);
    }

    // Sample normalized heat weights at every mesh vertex by probing strictly inward along
    // `-0.45 * cell * vertex_normal` so surface vertices read their own limb's interior volume
    // and never jump across an air gap to an adjacent limb!
    let v_count = tri_data.vertex_ids.len();
    let mut cur: Vec<Vec<f64>> = Vec::with_capacity(v_count);
    for (pos_f32, &vn) in tri_data.mesh.positions.iter().zip(&vert_normals) {
        let p = pos_f32.map(f64::from);
        let p_in = [
            p[0] - 0.45 * cell * vn[0],
            p[1] - 0.45 * cell * vn[1],
            p[2] - 0.45 * cell * vn[2],
        ];
        let [gx, gy, gz] = pos_to_grid(p_in);

        // First try inverse-distance interpolation over interior voxels in the immediate 3x3x3
        // neighborhood around `p_in` (filtering out any voxel on the far side of the vertex plane).
        let mut row = vec![0.0f64; bone_count];
        let mut w_total = 0.0f64;
        for dz in -1isize..=1 {
            let iz = gz as isize + dz;
            if iz < 0 || (iz as usize) >= nz {
                continue;
            }
            for dy in -1isize..=1 {
                let iy = gy as isize + dy;
                if iy < 0 || (iy as usize) >= ny {
                    continue;
                }
                for dx in -1isize..=1 {
                    let ix = gx as isize + dx;
                    if ix < 0 || (ix as usize) >= nx {
                        continue;
                    }
                    let a_idx = grid_to_active[flat(ix as usize, iy as usize, iz as usize)];
                    if a_idx == u32::MAX {
                        continue;
                    }
                    let ai = a_idx as usize;
                    let vc = active_centers[ai];
                    let rel_from_surf = sub(vc, p);
                    // Reject interior voxels on the opposite side of an air gap (strictly outward of surface normal).
                    if dot(rel_from_surf, vn) > 0.35 * cell {
                        continue;
                    }
                    let d_in = sub(vc, p_in);
                    let dist = dot(d_in, d_in).sqrt();
                    let w = 1.0 / (dist + 0.1 * cell);
                    w_total += w;
                    for b in 0..bone_count {
                        row[b] += w * heat_fields[b][ai];
                    }
                }
            }
        }

        // If 3x3x3 inward probe missed (e.g., thin spire tip), find nearest interior voxel in 5x5x5 or globally.
        if w_total <= 1e-12 {
            let mut best: Option<(usize, f64)> = None;
            for dz in -2isize..=2 {
                let iz = gz as isize + dz;
                if iz < 0 || (iz as usize) >= nz {
                    continue;
                }
                for dy in -2isize..=2 {
                    let iy = gy as isize + dy;
                    if iy < 0 || (iy as usize) >= ny {
                        continue;
                    }
                    for dx in -2isize..=2 {
                        let ix = gx as isize + dx;
                        if ix < 0 || (ix as usize) >= nx {
                            continue;
                        }
                        let a_idx = grid_to_active[flat(ix as usize, iy as usize, iz as usize)];
                        if a_idx == u32::MAX {
                            continue;
                        }
                        let ai = a_idx as usize;
                        let d = sub(active_centers[ai], p_in);
                        let d2 = dot(d, d);
                        if best.is_none_or(|(_, bd2)| d2 < bd2) {
                            best = Some((ai, d2));
                        }
                    }
                }
            }
            if best.is_none() {
                for (ai, &vc) in active_centers.iter().enumerate() {
                    let d = sub(vc, p);
                    let d2 = dot(d, d);
                    if best.is_none_or(|(_, bd2)| d2 < bd2) {
                        best = Some((ai, d2));
                    }
                }
            }
            if let Some((ai, _)) = best {
                for b in 0..bone_count {
                    row[b] = heat_fields[b][ai];
                }
            }
        }

        let row_sum: f64 = row.iter().sum();
        if row_sum > 1e-12 && row_sum.is_finite() {
            for val in &mut row {
                *val /= row_sum;
            }
        } else {
            // Fallback for an unseeded disconnected component: nearest bone segment.
            let mut best_b = 0usize;
            let mut best_d = f64::INFINITY;
            for (b, &(head, tail)) in segments.iter().enumerate() {
                let d = point_segment_dist(p, head, tail);
                if d < best_d {
                    best_d = d;
                    best_b = b;
                }
            }
            row.fill(0.0);
            row[best_b] = 1.0;
        }
        cur.push(row);
    }

    // One gentle topological 1-ring smoothing pass strictly along connected mesh edges
    // (preserves zero cross-limb bleed while removing voxel-staircase jitter).
    let mut vert_index = BTreeMap::new();
    for (vi, &vid) in tri_data.vertex_ids.iter().enumerate() {
        vert_index.insert(vid, vi);
    }
    let mut adj_sets = vec![BTreeSet::new(); v_count];
    for edge in mesh.edges.values() {
        if let (Some(&a), Some(&b)) = (
            vert_index.get(&edge.vertices[0]),
            vert_index.get(&edge.vertices[1]),
        ) && a != b
        {
            adj_sets[a].insert(b);
            adj_sets[b].insert(a);
        }
    }
    let mut smoothed = vec![vec![0.0f64; bone_count]; v_count];
    for v in 0..v_count {
        if adj_sets[v].is_empty() {
            smoothed[v].copy_from_slice(&cur[v]);
            continue;
        }
        let deg = adj_sets[v].len() as f64;
        let mut sum = 0.0f64;
        for b in 0..bone_count {
            let avg = adj_sets[v].iter().map(|&nb| cur[nb][b]).sum::<f64>() / deg;
            let val = 0.75 * cur[v][b] + 0.25 * avg;
            smoothed[v][b] = val;
            sum += val;
        }
        if sum > 1e-12 && sum.is_finite() {
            for val in &mut smoothed[v] {
                *val /= sum;
            }
        }
    }

    // Truncate to top `opts.max_influences`, re-normalize, and bind cleanly.
    let mut weights = Vec::with_capacity(v_count);
    for row in &smoothed {
        let mut ranked: Vec<(u32, f64)> = row
            .iter()
            .enumerate()
            .map(|(b, &w)| (b as u32, w))
            .collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

        let mut kept = Vec::with_capacity(opts.max_influences);
        for (idx, &(bone, w)) in ranked.iter().take(opts.max_influences).enumerate() {
            if idx == 0 {
                kept.push((bone, if w > 0.0 { w } else { 1.0 }));
            } else if w >= 1e-4 {
                kept.push((bone, w));
            }
        }
        let total: f64 = kept.iter().map(|&(_, w)| w).sum();
        let mut influences: Vec<Influence> = kept
            .into_iter()
            .filter_map(|(bone, w)| {
                let norm = (w / total) as f32;
                (norm > 0.0).then_some(Influence { bone, weight: norm })
            })
            .collect();
        if influences.is_empty() {
            influences.push(Influence {
                bone: ranked[0].0,
                weight: 1.0,
            });
        }
        influences.sort_by_key(|inf| inf.bone);
        weights.push(influences);
    }

    let mut definition = bind(
        mesh,
        skeleton.binding.source_revision,
        skeleton.bones.clone(),
        weights,
    )?;
    if !skeleton.clips.is_empty() {
        definition.clips = skeleton.clips.clone();
    }
    if !skeleton.morph_targets.is_empty() && skeleton.binding.vertex_count == mesh.vertices.len() {
        definition.morph_targets = skeleton.morph_targets.clone();
    }
    validate(mesh, definition.binding.source_revision, &definition)?;
    Ok(definition)
}

/// Summary of a verified glTF 2.0 skinned binary container.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SkinnedGlbSummary {
    pub joint_count: usize,
    pub primitive_count: usize,
    pub animation_count: usize,
    pub vertex_count: usize,
}

/// Verifies a glTF 2.0 skinned `.glb` container (header, JSON/BIN chunks,
/// `skins[0]` joints & `MAT4` `inverseBindMatrices`, per-primitive `JOINTS_0`
/// and `WEIGHTS_0` accessors in BIN bounds, and animation channels/samplers).
pub fn verify_skinned_glb(bytes: &[u8]) -> Result<SkinnedGlbSummary, ModelError> {
    if bytes.len() < 20 || &bytes[0..4] != b"glTF" {
        return Err(invalid("skinned GLB missing valid glTF header"));
    }
    let version = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    if version != 2 {
        return Err(invalid(format!("expected glTF version 2, got {version}")));
    }
    let declared_len = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
    if declared_len != bytes.len() {
        return Err(invalid("skinned GLB declared byte length mismatch"));
    }
    let json_len = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    let json_type = u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    if json_type != 0x4E4F_534A || 20 + json_len + 8 > bytes.len() {
        return Err(invalid("skinned GLB missing valid JSON chunk"));
    }
    let doc: serde_json::Value = serde_json::from_slice(&bytes[20..20 + json_len])
        .map_err(|e| invalid(format!("skinned GLB JSON parse error: {e}")))?;
    let bin_hdr = 20 + json_len;
    let bin_len = u32::from_le_bytes([
        bytes[bin_hdr],
        bytes[bin_hdr + 1],
        bytes[bin_hdr + 2],
        bytes[bin_hdr + 3],
    ]) as usize;
    let bin_type = u32::from_le_bytes([
        bytes[bin_hdr + 4],
        bytes[bin_hdr + 5],
        bytes[bin_hdr + 6],
        bytes[bin_hdr + 7],
    ]);
    if bin_type != 0x004E_4942 || bin_hdr + 8 + bin_len > bytes.len() {
        return Err(invalid("skinned GLB missing valid BIN chunk"));
    }
    let views = doc["bufferViews"]
        .as_array()
        .ok_or_else(|| invalid("skinned GLB missing bufferViews"))?;
    let accessors = doc["accessors"]
        .as_array()
        .ok_or_else(|| invalid("skinned GLB missing accessors"))?;
    let check_accessor =
        |idx: usize, expected_type: &str, expected_comp: u64| -> Result<usize, ModelError> {
            let acc = accessors
                .get(idx)
                .ok_or_else(|| invalid(format!("skinned GLB accessor {idx} out of bounds")))?;
            if acc["type"].as_str() != Some(expected_type)
                || acc["componentType"].as_u64() != Some(expected_comp)
            {
                return Err(invalid(format!(
                    "skinned GLB accessor {idx} shape/component mismatch"
                )));
            }
            let count = acc["count"]
                .as_u64()
                .ok_or_else(|| invalid("skinned GLB accessor missing count"))?
                as usize;
            let view_idx = acc["bufferView"]
                .as_u64()
                .ok_or_else(|| invalid("skinned GLB accessor missing bufferView"))?
                as usize;
            let view = views
                .get(view_idx)
                .ok_or_else(|| invalid("skinned GLB bufferView out of bounds"))?;
            let v_off = view
                .get("byteOffset")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0) as usize;
            let v_len = view
                .get("byteLength")
                .and_then(serde_json::Value::as_u64)
                .ok_or_else(|| invalid("skinned GLB bufferView missing byteLength"))?
                as usize;
            let a_off = acc
                .get("byteOffset")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0) as usize;
            let elem_bytes = match (expected_type, expected_comp) {
                ("VEC3", 5126) => 12,
                ("VEC4", 5123) => 8,
                ("VEC4", 5126) => 16,
                ("MAT4", 5126) => 64,
                _ => return Err(invalid("unexpected accessor check type")),
            };
            if v_off + v_len > bin_len || a_off + count * elem_bytes > v_len {
                return Err(invalid("skinned GLB accessor exceeds BIN buffer bounds"));
            }
            Ok(count)
        };

    let skins = doc["skins"]
        .as_array()
        .ok_or_else(|| invalid("skinned GLB missing skins array"))?;
    let skin0 = skins
        .first()
        .ok_or_else(|| invalid("skinned GLB skins array is empty"))?;
    let joint_count = skin0["joints"]
        .as_array()
        .map(Vec::len)
        .filter(|&n| n > 0)
        .ok_or_else(|| invalid("skinned GLB skin has no joints"))?;
    let ibm_idx = skin0["inverseBindMatrices"]
        .as_u64()
        .ok_or_else(|| invalid("skinned GLB missing inverseBindMatrices"))?
        as usize;
    let ibm_count = check_accessor(ibm_idx, "MAT4", 5126)?;
    if ibm_count != joint_count {
        return Err(invalid(
            "skinned GLB inverseBindMatrices count does not match joint count",
        ));
    }

    let primitives = doc["meshes"][0]["primitives"]
        .as_array()
        .filter(|p| !p.is_empty())
        .ok_or_else(|| invalid("skinned GLB mesh 0 has no primitives"))?;
    let mut vertex_count = 0usize;
    for prim in primitives {
        let attrs = &prim["attributes"];
        let pos_idx = attrs["POSITION"]
            .as_u64()
            .ok_or_else(|| invalid("skinned GLB primitive missing POSITION"))?
            as usize;
        let j_idx = attrs["JOINTS_0"]
            .as_u64()
            .ok_or_else(|| invalid("skinned GLB primitive missing JOINTS_0"))?
            as usize;
        let w_idx = attrs["WEIGHTS_0"]
            .as_u64()
            .ok_or_else(|| invalid("skinned GLB primitive missing WEIGHTS_0"))?
            as usize;
        let pc = check_accessor(pos_idx, "VEC3", 5126)?;
        let jc = check_accessor(j_idx, "VEC4", 5123)?;
        let wc = check_accessor(w_idx, "VEC4", 5126)?;
        if pc != jc || pc != wc || pc == 0 {
            return Err(invalid(
                "skinned GLB primitive POSITION/JOINTS_0/WEIGHTS_0 counts mismatch",
            ));
        }
        vertex_count += pc;
    }

    let animation_count = doc
        .get("animations")
        .and_then(serde_json::Value::as_array)
        .map_or(0, Vec::len);

    Ok(SkinnedGlbSummary {
        joint_count,
        primitive_count: primitives.len(),
        animation_count,
        vertex_count,
    })
}

/// Computes column-major inverse bind matrices matching glTF `MAT4` layout.
pub fn inverse_bind_matrices(d: &Definition) -> Vec<[f32; 16]> {
    world64(d, &Pose::default())
        .iter()
        .map(|f| {
            let inv = f.inverse();
            let r = inv.rotation.map(|row| row.map(|x| x as f32));
            let t = inv.translation.map(|x| x as f32);
            [
                r[0][0], r[1][0], r[2][0], 0.0, r[0][1], r[1][1], r[2][1], 0.0, r[0][2], r[1][2],
                r[2][2], 0.0, t[0], t[1], t[2], 1.0,
            ]
        })
        .collect()
}

/// Builds a validated `Pose` by applying per-bone translation/Euler deltas to rest transforms.
pub fn pose_from_bone_deltas(
    d: &Definition,
    bone_deltas: &BTreeMap<String, ([f32; 3], [f64; 3])>,
    morph_weights: BTreeMap<String, f32>,
) -> Result<Pose, ModelError> {
    let known: BTreeSet<&str> = d.bones.iter().map(|b| b.name.as_str()).collect();
    for name in bone_deltas.keys() {
        if !known.contains(name.as_str()) {
            return Err(invalid(format!(
                "unknown bone name in pose_from_bone_deltas: {name}"
            )));
        }
    }

    let mut local_transforms = Vec::with_capacity(d.bones.len());
    for bone in &d.bones {
        if let Some(&(delta_t, rot_deg)) = bone_deltas.get(&bone.name) {
            if delta_t.iter().any(|x| !x.is_finite()) {
                return Err(invalid("bone translation delta must be finite"));
            }
            let delta_r = euler_xyz_rotation_f64(rot_deg)?;
            let rest_t = bone.rest_local.translation;
            let translation: [f32; 3] =
                std::array::from_fn(|i| (f64::from(rest_t[i]) + f64::from(delta_t[i])) as f32);
            let rest_r = bone.rest_local.rotation.map(|row| row.map(f64::from));
            let rotation: [[f32; 3]; 3] = std::array::from_fn(|i| {
                std::array::from_fn(|j| {
                    (0..3).map(|k| rest_r[i][k] * delta_r[k][j]).sum::<f64>() as f32
                })
            });
            let frame = Frame {
                translation,
                rotation,
            };
            validate_frame(&frame)?;
            local_transforms.push(frame);
        } else {
            validate_frame(&bone.rest_local)?;
            local_transforms.push(bone.rest_local.clone());
        }
    }

    let pose = Pose {
        local_transforms,
        morph_weights,
    };
    validate_pose(d, &pose)?;
    Ok(pose)
}

/// Computes column-major 4x4 linear-blend skinning matrices (`posed_world * inverse_bind`) for `pose`.
///
/// At rest pose (`Pose::default()`), every bone matrix equals the identity matrix.
pub fn skin_matrices_for_pose(def: &Definition, pose: &Pose) -> Vec<[f32; 16]> {
    skin_frames(def, pose)
        .into_iter()
        .map(|f| {
            let r = f.rotation.map(|row| row.map(|x| x as f32));
            let t = f.translation.map(|x| x as f32);
            [
                r[0][0], r[1][0], r[2][0], 0.0, r[0][1], r[1][1], r[2][1], 0.0, r[0][2], r[1][2],
                r[2][2], 0.0, t[0], t[1], t[2], 1.0,
            ]
        })
        .collect()
}

/// Generates a deterministic, geometry-safe skeletal animation [`Clip`] for `preset`.
///
/// Cyclic presets produce seamless loops (`keys.first().pose == keys.last().pose`);
/// one-shot presets such as [`AnimationPreset::DeathCollapse`] finish in their terminal pose.
pub fn procedural_clip(
    def: &Definition,
    preset: AnimationPreset,
    duration_secs: f32,
    amplitude: f32,
    name: Option<&str>,
) -> Result<Clip, ModelError> {
    if !duration_secs.is_finite() || duration_secs <= 0.0 {
        return Err(invalid(
            "procedural_clip duration_secs must be finite and positive",
        ));
    }
    if !amplitude.is_finite() || amplitude <= 0.0 || amplitude > 3.0 {
        return Err(invalid(
            "procedural_clip amplitude must be finite in (0.0, 3.0]",
        ));
    }
    if def.bones.is_empty() {
        return Err(invalid("procedural_clip requires at least one bone"));
    }

    let clip_name = match name {
        Some(n) => n,
        None => match preset {
            AnimationPreset::IdleBreathe => "idle_breathe",
            AnimationPreset::WalkCycle => "walk_cycle",
            AnimationPreset::WindSway => "wind_sway",
            AnimationPreset::HingeSwing => "hinge_swing",
            AnimationPreset::AttackSwing => "attack_swing",
            AnimationPreset::RunCycle => "run_cycle",
            AnimationPreset::JumpLand => "jump_land",
            AnimationPreset::CrouchIdle => "crouch_idle",
            AnimationPreset::DodgeRoll => "dodge_roll",
            AnimationPreset::SwordSlash => "sword_slash",
            AnimationPreset::BowDraw => "bow_draw",
            AnimationPreset::HitReact => "hit_react",
            AnimationPreset::DeathCollapse => "death_collapse",
        },
    };
    valid_name(clip_name)?;

    const KEY_COUNT: usize = 9;
    const ATTACK_PROFILE: [f64; KEY_COUNT] = [0.0, -0.45, -0.80, 0.25, 1.00, 0.75, 0.35, 0.10, 0.0];
    const JUMP_Z_PROFILE: [f64; KEY_COUNT] =
        [0.0, -0.09, 0.14, 0.26, 0.30, 0.12, -0.10, -0.03, 0.0];
    const JUMP_CROUCH_PROFILE: [f64; KEY_COUNT] =
        [0.0, 1.0, -0.25, 0.0, 0.0, 0.15, 1.05, 0.30, 0.0];
    const JUMP_TUCK_PROFILE: [f64; KEY_COUNT] = [0.0, 0.0, 0.20, 0.90, 1.00, 0.35, 0.0, 0.0, 0.0];
    const JUMP_ARM_PROFILE: [f64; KEY_COUNT] =
        [0.0, -0.65, 0.85, 1.00, 0.90, 0.45, -0.35, -0.10, 0.0];
    const ROLL_PITCH_PROFILE: [f64; KEY_COUNT] = [
        0.0, -35.0, -105.0, -180.0, -255.0, -320.0, -352.0, -360.0, 0.0,
    ];
    const ROLL_CANT_PROFILE: [f64; KEY_COUNT] = [0.0, 10.0, 18.0, 12.0, -6.0, -8.0, -3.0, 0.0, 0.0];
    const ROLL_Z_PROFILE: [f64; KEY_COUNT] =
        [0.0, -0.11, -0.22, -0.25, -0.21, -0.14, -0.07, -0.02, 0.0];
    const ROLL_TUCK_PROFILE: [f64; KEY_COUNT] =
        [0.0, 0.55, 1.00, 1.00, 0.90, 0.55, 0.30, 0.10, 0.0];
    const SLASH_WIND_PROFILE: [f64; KEY_COUNT] =
        [0.0, 0.65, 1.00, -0.25, -1.00, -0.80, -0.35, -0.10, 0.0];
    const SLASH_RAISE_PROFILE: [f64; KEY_COUNT] =
        [0.0, 0.70, 1.00, 0.25, -0.55, -0.45, -0.15, 0.0, 0.0];
    const SLASH_LUNGE_PROFILE: [f64; KEY_COUNT] =
        [0.0, 0.15, 0.25, 0.75, 1.00, 0.65, 0.25, 0.08, 0.0];
    const BOW_STANCE_PROFILE: [f64; KEY_COUNT] =
        [0.0, 0.70, 0.95, 1.00, 1.00, 0.95, 0.75, 0.30, 0.0];
    const BOW_DRAW_PROFILE: [f64; KEY_COUNT] = [0.0, 0.35, 0.75, 1.00, 1.00, 0.35, 0.15, 0.05, 0.0];
    const BOW_RECOIL_PROFILE: [f64; KEY_COUNT] = [0.0, 0.0, 0.0, 0.0, 0.0, 1.00, 0.35, 0.0, 0.0];
    const HIT_RECOIL_PROFILE: [f64; KEY_COUNT] =
        [0.0, 0.90, 1.00, 0.65, 0.15, -0.15, -0.05, 0.0, 0.0];
    const HIT_FLAIL_PROFILE: [f64; KEY_COUNT] = [0.0, 1.00, 0.85, 0.45, 0.15, 0.05, 0.0, 0.0, 0.0];
    const DEATH_Z_PROFILE: [f64; KEY_COUNT] =
        [0.0, -0.04, -0.15, -0.27, -0.37, -0.43, -0.41, -0.43, -0.43];
    const DEATH_Y_PROFILE: [f64; KEY_COUNT] =
        [0.0, -0.04, -0.10, -0.18, -0.24, -0.28, -0.28, -0.29, -0.29];
    const DEATH_RX_PROFILE: [f64; KEY_COUNT] =
        [0.0, 10.0, 22.0, 46.0, 70.0, 84.0, 82.0, 87.0, 88.0];
    const DEATH_RY_PROFILE: [f64; KEY_COUNT] = [0.0, 3.0, 7.0, 13.0, 17.0, 18.0, 16.0, 16.0, 16.0];
    const DEATH_STAGGER_PROFILE: [f64; KEY_COUNT] =
        [0.0, 1.00, 0.65, 0.25, 0.05, 0.0, 0.0, 0.0, 0.0];
    const DEATH_BUCKLE_PROFILE: [f64; KEY_COUNT] =
        [0.0, 0.20, 0.90, 0.65, 0.35, 0.20, 0.22, 0.18, 0.18];
    const DEATH_SLACK_PROFILE: [f64; KEY_COUNT] =
        [0.0, 0.10, 0.35, 0.65, 0.85, 1.00, 0.95, 1.00, 1.00];

    let bone_names: BTreeSet<&str> = def.bones.iter().map(|b| b.name.as_str()).collect();
    let has = |n: &str| bone_names.contains(n);
    let amp = f64::from(amplitude);
    let n_bones = def.bones.len();
    let is_cyclic = !matches!(preset, AnimationPreset::DeathCollapse);

    // Derive scale-invariant height and left/right X polarity from the rest skeleton
    // so both 13-bone Biped (-X left) and 22-bone HeroBiped (+X left) articulate identically.
    let rest_worlds = rest_world_frames(&def.bones);
    let root_idx = def
        .bones
        .iter()
        .position(|b| b.parent.is_none())
        .unwrap_or(0);
    let root_pos = rest_worlds[root_idx].translation;
    let mut min_z = f64::INFINITY;
    let mut max_z = f64::NEG_INFINITY;
    for wf in &rest_worlds {
        min_z = min_z.min(wf.translation[2]);
        max_z = max_z.max(wf.translation[2]);
    }
    let rig_scale = (max_z - min_z).max(root_pos[2].abs() * 1.5).max(0.25);
    let l_side = def
        .bones
        .iter()
        .position(|b| b.name == "arm_l")
        .or_else(|| def.bones.iter().position(|b| b.name == "leg_l"))
        .map_or(1.0_f64, |idx| {
            if rest_worlds[idx].translation[0] >= root_pos[0] {
                1.0
            } else {
                -1.0
            }
        });
    let r_side = -l_side;
    let clamp_deg = |deg: f64, max_abs: f64| deg.clamp(-max_abs, max_abs);

    let mut keys: Vec<PoseKey> = Vec::with_capacity(KEY_COUNT);
    for (i, &attack_s) in ATTACK_PROFILE.iter().enumerate() {
        let u = i as f64 / (KEY_COUNT - 1) as f64;
        let time = if i == 0 {
            0.0
        } else if i == KEY_COUNT - 1 {
            duration_secs
        } else {
            (f64::from(duration_secs) * u) as f32
        };
        if let Some(prev) = keys.last()
            && time <= prev.time
        {
            return Err(invalid(
                "procedural_clip duration_secs is too small for strictly increasing f32 timestamps",
            ));
        }

        if is_cyclic && i == KEY_COUNT - 1 {
            keys.push(PoseKey {
                time,
                pose: keys[0].pose.clone(),
            });
            continue;
        }

        let wave = (2.0 * PI * u).sin();
        let pulse = 0.5 * (1.0 - (2.0 * PI * u).cos());
        let mut rot_deltas: BTreeMap<String, [f64; 3]> = BTreeMap::new();
        let mut xform_deltas: BTreeMap<String, ([f32; 3], [f64; 3])> = BTreeMap::new();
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

        match preset {
            AnimationPreset::IdleBreathe => {
                if has("spine") || has("chest") || has("head") || has("arm_l") || has("arm_r") {
                    set_rot("spine", [3.5 * amp * pulse, 0.0, 0.0]);
                    set_rot("chest", [5.5 * amp * pulse, 0.0, 0.0]);
                    set_rot("head", [-3.5 * amp * pulse, 0.0, 2.0 * amp * wave]);
                    set_rot("jaw", [1.5 * amp * pulse, 0.0, 0.0]);
                    set_rot("clavicle_l", [0.0, -1.8 * amp * pulse, 0.0]);
                    set_rot("clavicle_r", [0.0, 1.8 * amp * pulse, 0.0]);
                    set_rot("arm_l", [0.0, -4.0 * amp * pulse, 2.0 * amp * wave]);
                    set_rot("arm_r", [0.0, 4.0 * amp * pulse, -2.0 * amp * wave]);
                    set_rot("hand_l", [2.0 * amp * wave, 0.0, 0.0]);
                    set_rot("hand_r", [-2.0 * amp * wave, 0.0, 0.0]);
                    set_rot("foot_l", [0.5 * amp * pulse, 0.0, 0.0]);
                    set_rot("foot_r", [0.5 * amp * pulse, 0.0, 0.0]);
                } else if has("lid") {
                    set_rot("lid", [8.0 * amp * pulse, 0.0, 0.0]);
                } else if n_bones == 1 {
                    set_rot(&def.bones[0].name, [5.0 * amp * pulse, 0.0, 0.0]);
                } else {
                    let denom = (n_bones - 1) as f64;
                    for b in 1..n_bones {
                        let frac = b as f64 / denom;
                        set_rot(
                            &def.bones[b].name,
                            [4.5 * amp * frac * pulse, 1.8 * amp * frac * wave, 0.0],
                        );
                    }
                }
            }
            AnimationPreset::WalkCycle => {
                if has("leg_l") || has("leg_r") || has("arm_l") || has("arm_r") {
                    set_rot("root", [0.0, 2.0 * amp * wave, 4.0 * amp * wave]);
                    set_rot("spine", [0.0, -1.5 * amp * wave, -3.0 * amp * wave]);
                    set_rot("chest", [0.0, -1.5 * amp * wave, -3.0 * amp * wave]);
                    set_rot("jaw", [1.0 * amp * pulse, 0.0, 0.0]);
                    set_rot("clavicle_l", [0.0, 0.0, -2.5 * amp * wave]);
                    set_rot("clavicle_r", [0.0, 0.0, -2.5 * amp * wave]);
                    set_rot("leg_l", [11.0 * amp * wave, 0.0, 0.0]);
                    set_rot("shin_l", [-6.0 * amp * wave, 0.0, 0.0]);
                    set_rot("foot_l", [5.0 * amp * wave, 0.0, 0.0]);
                    set_rot("leg_r", [-11.0 * amp * wave, 0.0, 0.0]);
                    set_rot("shin_r", [6.0 * amp * wave, 0.0, 0.0]);
                    set_rot("foot_r", [-5.0 * amp * wave, 0.0, 0.0]);
                    set_rot("arm_l", [-11.0 * amp * wave, 0.0, 0.0]);
                    set_rot("forearm_l", [-5.0 * amp * wave, 0.0, 0.0]);
                    set_rot("hand_l", [-3.0 * amp * wave, 0.0, 0.0]);
                    set_rot("arm_r", [11.0 * amp * wave, 0.0, 0.0]);
                    set_rot("forearm_r", [5.0 * amp * wave, 0.0, 0.0]);
                    set_rot("hand_r", [3.0 * amp * wave, 0.0, 0.0]);
                } else if has("lid") {
                    set_rot("lid", [16.0 * amp * pulse, 0.0, 0.0]);
                } else if n_bones == 1 {
                    set_rot(&def.bones[0].name, [0.0, 10.0 * amp * wave, 0.0]);
                } else {
                    let per_bone = (9.0 / ((n_bones - 1) as f64).sqrt()).clamp(2.5, 9.0);
                    for b in 1..n_bones {
                        let phase = 2.0 * PI * (u - 0.18 * (b as f64));
                        set_rot(
                            &def.bones[b].name,
                            [
                                0.0,
                                per_bone * amp * phase.sin(),
                                0.45 * per_bone * amp * phase.cos(),
                            ],
                        );
                    }
                }
            }
            AnimationPreset::WindSway => {
                let biped_chain: Vec<&str> = ["spine", "chest", "neck", "head"]
                    .into_iter()
                    .filter(|n| has(n))
                    .collect();
                if !biped_chain.is_empty() {
                    let chain_len = biped_chain.len() as f64;
                    for (idx, bone_name) in biped_chain.into_iter().enumerate() {
                        let phase = 2.0 * PI * (u - 0.12 * (idx as f64));
                        let scale = 3.5 + 2.5 * ((idx + 1) as f64 / chain_len);
                        set_rot(
                            bone_name,
                            [
                                0.65 * scale * amp * phase.sin(),
                                scale * amp * (phase + 0.45).sin(),
                                0.0,
                            ],
                        );
                    }
                    let arm_phase = 2.0 * PI * (u - 0.2);
                    set_rot(
                        "arm_l",
                        [
                            3.5 * amp * arm_phase.sin(),
                            4.5 * amp * (arm_phase + 0.45).sin(),
                            0.0,
                        ],
                    );
                    set_rot(
                        "arm_r",
                        [
                            3.5 * amp * arm_phase.sin(),
                            4.5 * amp * (arm_phase + 0.45).sin(),
                            0.0,
                        ],
                    );
                } else if has("lid") {
                    set_rot("lid", [12.0 * amp * pulse, 4.0 * amp * wave, 0.0]);
                } else if n_bones == 1 {
                    set_rot(
                        &def.bones[0].name,
                        [
                            6.0 * amp * wave,
                            8.0 * amp * (2.0 * PI * u + 0.45).sin(),
                            0.0,
                        ],
                    );
                } else {
                    let denom = (n_bones - 1) as f64;
                    let base_scale = (8.5 / denom.sqrt()).clamp(2.5, 8.5);
                    for b in 1..n_bones {
                        let frac = b as f64 / denom;
                        let phase = 2.0 * PI * (u - 0.15 * (b as f64));
                        let scale = (0.45 + 0.55 * frac) * base_scale;
                        set_rot(
                            &def.bones[b].name,
                            [
                                0.65 * scale * amp * phase.sin(),
                                scale * amp * (phase + 0.45).sin(),
                                0.0,
                            ],
                        );
                    }
                }
            }
            AnimationPreset::HingeSwing => {
                if has("lid") {
                    set_rot("lid", [35.0 * amp * pulse, 0.0, 0.0]);
                } else if n_bones == 2 {
                    set_rot(&def.bones[1].name, [35.0 * amp * pulse, 0.0, 0.0]);
                } else if n_bones > 2 {
                    set_rot(&def.bones[1].name, [20.0 * amp * pulse, 0.0, 0.0]);
                } else {
                    set_rot(&def.bones[0].name, [35.0 * amp * pulse, 0.0, 0.0]);
                }
            }
            AnimationPreset::AttackSwing => {
                let s = attack_s;
                if has("arm_r") || has("forearm_r") || has("spine") || has("chest") {
                    set_rot("spine", [3.5 * amp * s, 0.0, -4.5 * amp * s]);
                    set_rot("chest", [4.5 * amp * s, 0.0, -5.5 * amp * s]);
                    set_rot("jaw", [4.0 * amp * s.max(0.0), 0.0, 0.0]);
                    set_rot("clavicle_r", [2.5 * amp * s, 2.0 * amp * s, -3.0 * amp * s]);
                    set_rot("clavicle_l", [-1.5 * amp * s, 0.0, 2.0 * amp * s]);
                    set_rot("arm_r", [15.0 * amp * s, 5.0 * amp * s, -7.0 * amp * s]);
                    set_rot(
                        "forearm_r",
                        [9.0 * amp * s.max(0.0) - 7.0 * amp * (-s).max(0.0), 0.0, 0.0],
                    );
                    set_rot("hand_r", [6.0 * amp * s, 0.0, -3.5 * amp * s]);
                    set_rot("arm_l", [-5.0 * amp * s, 0.0, 3.5 * amp * s]);
                    set_rot("hand_l", [-3.0 * amp * s, 0.0, 2.0 * amp * s]);
                    set_rot("foot_l", [-2.0 * amp * s, 0.0, 0.0]);
                    set_rot("foot_r", [2.0 * amp * s, 0.0, 0.0]);
                } else if has("lid") {
                    set_rot(
                        "lid",
                        [
                            22.0 * amp * s.max(0.0) - 8.0 * amp * (-s).max(0.0),
                            0.0,
                            0.0,
                        ],
                    );
                } else if n_bones == 1 {
                    set_rot(&def.bones[0].name, [14.0 * amp * s, 0.0, -6.0 * amp * s]);
                } else {
                    let denom = (n_bones - 1) as f64;
                    let per_bone = (10.0 / denom.sqrt()).clamp(2.5, 10.0);
                    for b in 1..n_bones {
                        let frac = b as f64 / denom;
                        set_rot(
                            &def.bones[b].name,
                            [
                                per_bone * frac * amp * s,
                                0.0,
                                -0.45 * per_bone * frac * amp * s,
                            ],
                        );
                    }
                }
            }
            AnimationPreset::RunCycle => {
                let bob = 0.5 * (1.0 - (4.0 * PI * u).cos());
                let lift_l = wave.max(0.0);
                let lift_r = (-wave).max(0.0);
                if has("leg_l") || has("leg_r") || has("arm_l") || has("arm_r") {
                    let root_z = (0.028 * rig_scale * amp.min(1.8) * bob) as f32;
                    set_xform(
                        "root",
                        [0.0, 0.0, root_z],
                        [
                            clamp_deg(-4.0 * amp, 12.0),
                            clamp_deg(3.0 * amp * wave, 10.0),
                            clamp_deg(l_side * 6.0 * amp * wave, 16.0),
                        ],
                    );
                    set_rot(
                        "spine",
                        [
                            clamp_deg(-4.0 * amp, 12.0),
                            clamp_deg(-2.0 * amp * wave, 8.0),
                            clamp_deg(-l_side * 4.5 * amp * wave, 14.0),
                        ],
                    );
                    set_rot(
                        "chest",
                        [
                            clamp_deg(-3.5 * amp, 12.0),
                            clamp_deg(-1.8 * amp * wave, 8.0),
                            clamp_deg(-l_side * 5.5 * amp * wave, 15.0),
                        ],
                    );
                    set_rot(
                        "neck",
                        [
                            clamp_deg(3.5 * amp, 12.0),
                            0.0,
                            clamp_deg(l_side * 2.5 * amp * wave, 10.0),
                        ],
                    );
                    set_rot(
                        "head",
                        [
                            clamp_deg(4.0 * amp, 12.0),
                            0.0,
                            clamp_deg(l_side * 2.5 * amp * wave, 10.0),
                        ],
                    );
                    set_rot("jaw", [clamp_deg(2.5 * amp * pulse, 8.0), 0.0, 0.0]);
                    set_rot(
                        "clavicle_l",
                        [
                            0.0,
                            -l_side * clamp_deg(1.8 * amp * wave, 7.0),
                            l_side * clamp_deg(-4.0 * amp * wave, 12.0),
                        ],
                    );
                    set_rot(
                        "clavicle_r",
                        [
                            0.0,
                            -r_side * clamp_deg(-1.8 * amp * wave, 7.0),
                            r_side * clamp_deg(4.0 * amp * wave, 12.0),
                        ],
                    );
                    set_rot(
                        "leg_l",
                        [
                            clamp_deg(12.5 * amp * wave + 2.0 * amp * lift_l, 20.0),
                            0.0,
                            0.0,
                        ],
                    );
                    set_rot(
                        "shin_l",
                        [
                            clamp_deg(
                                -7.5 * amp * (0.30 + 0.70 * lift_r) - 2.5 * amp * lift_l,
                                16.0,
                            ),
                            0.0,
                            0.0,
                        ],
                    );
                    set_rot(
                        "foot_l",
                        [
                            clamp_deg(6.5 * amp * wave - 2.5 * amp * lift_r, 14.0),
                            0.0,
                            0.0,
                        ],
                    );
                    set_rot(
                        "leg_r",
                        [
                            clamp_deg(-12.5 * amp * wave + 2.0 * amp * lift_r, 20.0),
                            0.0,
                            0.0,
                        ],
                    );
                    set_rot(
                        "shin_r",
                        [
                            clamp_deg(
                                -7.5 * amp * (0.30 + 0.70 * lift_l) - 2.5 * amp * lift_r,
                                16.0,
                            ),
                            0.0,
                            0.0,
                        ],
                    );
                    set_rot(
                        "foot_r",
                        [
                            clamp_deg(-6.5 * amp * wave - 2.5 * amp * lift_l, 14.0),
                            0.0,
                            0.0,
                        ],
                    );
                    set_rot(
                        "arm_l",
                        [
                            clamp_deg(-13.5 * amp * wave, 20.0),
                            -l_side * clamp_deg(2.5 * amp, 8.0),
                            0.0,
                        ],
                    );
                    set_rot("forearm_l", [clamp_deg(-7.5 * amp * wave, 14.0), 0.0, 0.0]);
                    set_rot("hand_l", [clamp_deg(-4.0 * amp * wave, 10.0), 0.0, 0.0]);
                    set_rot(
                        "arm_r",
                        [
                            clamp_deg(13.5 * amp * wave, 20.0),
                            -r_side * clamp_deg(2.5 * amp, 8.0),
                            0.0,
                        ],
                    );
                    set_rot("forearm_r", [clamp_deg(7.5 * amp * wave, 14.0), 0.0, 0.0]);
                    set_rot("hand_r", [clamp_deg(4.0 * amp * wave, 10.0), 0.0, 0.0]);
                } else if has("lid") {
                    set_rot("lid", [clamp_deg(24.0 * amp * pulse, 45.0), 0.0, 0.0]);
                } else if n_bones == 1 {
                    set_rot(
                        &def.bones[0].name,
                        [0.0, clamp_deg(14.0 * amp * wave, 35.0), 0.0],
                    );
                } else {
                    let per_bone = (11.0 / ((n_bones - 1) as f64).sqrt()).clamp(3.0, 11.0);
                    for b in 1..n_bones {
                        let phase = 2.0 * PI * (u - 0.16 * (b as f64));
                        set_rot(
                            &def.bones[b].name,
                            [
                                clamp_deg(-3.0 * amp, 10.0),
                                clamp_deg(per_bone * amp * phase.sin(), 25.0),
                                clamp_deg(0.5 * per_bone * amp * phase.cos(), 20.0),
                            ],
                        );
                    }
                }
            }
            AnimationPreset::JumpLand => {
                let rz_off = JUMP_Z_PROFILE[i];
                let crouch = JUMP_CROUCH_PROFILE[i];
                let tuck = JUMP_TUCK_PROFILE[i];
                let arm_up = JUMP_ARM_PROFILE[i];
                if has("root") || has("leg_l") || has("leg_r") || has("spine") {
                    let root_z = (rz_off * rig_scale * amp.min(1.8)) as f32;
                    set_xform(
                        "root",
                        [0.0, 0.0, root_z],
                        [
                            clamp_deg(-1.5 * amp * crouch - 1.5 * amp * tuck, 8.0),
                            0.0,
                            0.0,
                        ],
                    );
                    set_rot(
                        "spine",
                        [
                            clamp_deg(-2.5 * amp * crouch - 2.0 * amp * tuck, 10.0),
                            0.0,
                            0.0,
                        ],
                    );
                    set_rot(
                        "chest",
                        [
                            clamp_deg(-2.0 * amp * crouch - 1.5 * amp * tuck, 10.0),
                            0.0,
                            0.0,
                        ],
                    );
                    set_rot(
                        "neck",
                        [
                            clamp_deg(2.0 * amp * crouch + 1.5 * amp * tuck, 8.0),
                            0.0,
                            0.0,
                        ],
                    );
                    set_rot("head", [clamp_deg(2.0 * amp * crouch, 8.0), 0.0, 0.0]);
                    set_rot("jaw", [clamp_deg(2.5 * amp * tuck, 8.0), 0.0, 0.0]);
                    set_rot(
                        "clavicle_l",
                        [
                            0.0,
                            -l_side * clamp_deg(3.0 * amp * arm_up.max(0.0), 10.0),
                            0.0,
                        ],
                    );
                    set_rot(
                        "clavicle_r",
                        [
                            0.0,
                            -r_side * clamp_deg(3.0 * amp * arm_up.max(0.0), 10.0),
                            0.0,
                        ],
                    );
                    set_rot(
                        "arm_l",
                        [
                            clamp_deg(6.5 * amp * arm_up, 14.0),
                            -l_side * clamp_deg(8.0 * amp * arm_up.max(0.0) + 1.5 * amp, 16.0),
                            0.0,
                        ],
                    );
                    set_rot("forearm_l", [clamp_deg(4.5 * amp * arm_up, 10.0), 0.0, 0.0]);
                    set_rot("hand_l", [clamp_deg(3.5 * amp * arm_up, 10.0), 0.0, 0.0]);
                    set_rot(
                        "arm_r",
                        [
                            clamp_deg(6.5 * amp * arm_up, 14.0),
                            -r_side * clamp_deg(8.0 * amp * arm_up.max(0.0) + 1.5 * amp, 16.0),
                            0.0,
                        ],
                    );
                    set_rot("forearm_r", [clamp_deg(4.5 * amp * arm_up, 10.0), 0.0, 0.0]);
                    set_rot("hand_r", [clamp_deg(3.5 * amp * arm_up, 10.0), 0.0, 0.0]);
                    let hip_flex = clamp_deg(
                        5.5 * amp * crouch.max(0.0) + 8.5 * amp * tuck
                            - 3.0 * amp * (-crouch).max(0.0),
                        14.0,
                    );
                    let knee_bend =
                        clamp_deg(-5.5 * amp * crouch.max(0.0) - 8.5 * amp * tuck, 14.0);
                    let ankle_flex =
                        clamp_deg(3.5 * amp * crouch.max(0.0) - 5.0 * amp * tuck, 12.0);
                    set_rot("leg_l", [hip_flex, 0.0, 0.0]);
                    set_rot("shin_l", [knee_bend, 0.0, 0.0]);
                    set_rot("foot_l", [ankle_flex, 0.0, 0.0]);
                    set_rot("leg_r", [hip_flex, 0.0, 0.0]);
                    set_rot("shin_r", [knee_bend, 0.0, 0.0]);
                    set_rot("foot_r", [ankle_flex, 0.0, 0.0]);
                } else {
                    let root_z = (rz_off * rig_scale * amp.min(1.5)) as f32;
                    set_xform(
                        &def.bones[0].name,
                        [0.0, 0.0, root_z],
                        [clamp_deg(-8.0 * amp * crouch, 20.0), 0.0, 0.0],
                    );
                }
            }
            AnimationPreset::CrouchIdle => {
                let c = amp.min(1.5);
                if has("root") || has("leg_l") || has("leg_r") || has("spine") {
                    let root_z = ((-0.12 * c + 0.012 * amp * pulse) * rig_scale) as f32;
                    set_xform(
                        "root",
                        [0.0, 0.0, root_z],
                        [clamp_deg(-4.0 * c, 12.0), 0.0, 0.0],
                    );
                    set_rot(
                        "spine",
                        [
                            clamp_deg(-9.5 * c + 2.5 * amp * pulse, 20.0),
                            0.0,
                            clamp_deg(1.5 * amp * wave, 8.0),
                        ],
                    );
                    set_rot(
                        "chest",
                        [
                            clamp_deg(-7.5 * c + 3.5 * amp * pulse, 18.0),
                            0.0,
                            clamp_deg(1.5 * amp * wave, 8.0),
                        ],
                    );
                    set_rot(
                        "neck",
                        [
                            clamp_deg(7.5 * c - 2.0 * amp * pulse, 16.0),
                            0.0,
                            clamp_deg(-amp * wave, 8.0),
                        ],
                    );
                    set_rot(
                        "head",
                        [
                            clamp_deg(6.5 * c - 2.0 * amp * pulse, 16.0),
                            0.0,
                            clamp_deg(-1.5 * amp * wave, 8.0),
                        ],
                    );
                    set_rot("jaw", [clamp_deg(1.5 * amp * pulse, 6.0), 0.0, 0.0]);
                    set_rot(
                        "clavicle_l",
                        [
                            0.0,
                            -l_side * clamp_deg(1.8 * amp * pulse, 8.0),
                            l_side * clamp_deg(3.0 * c, 10.0),
                        ],
                    );
                    set_rot(
                        "clavicle_r",
                        [
                            0.0,
                            -r_side * clamp_deg(1.8 * amp * pulse, 8.0),
                            r_side * clamp_deg(3.0 * c, 10.0),
                        ],
                    );
                    set_rot(
                        "arm_l",
                        [
                            0.0,
                            -l_side * clamp_deg(-4.0 * c + 2.0 * amp * pulse, 14.0),
                            l_side * clamp_deg(14.0 * c + 2.5 * amp * pulse, 26.0),
                        ],
                    );
                    set_rot(
                        "forearm_l",
                        [
                            0.0,
                            0.0,
                            l_side * clamp_deg(20.0 * c + 3.0 * amp * pulse, 34.0),
                        ],
                    );
                    set_rot("hand_l", [clamp_deg(3.0 * amp * wave, 12.0), 0.0, 0.0]);
                    set_rot(
                        "arm_r",
                        [
                            0.0,
                            -r_side * clamp_deg(-4.0 * c + 2.0 * amp * pulse, 14.0),
                            r_side * clamp_deg(14.0 * c + 2.5 * amp * pulse, 26.0),
                        ],
                    );
                    set_rot(
                        "forearm_r",
                        [
                            0.0,
                            0.0,
                            r_side * clamp_deg(20.0 * c + 3.0 * amp * pulse, 34.0),
                        ],
                    );
                    set_rot("hand_r", [clamp_deg(-3.0 * amp * wave, 12.0), 0.0, 0.0]);
                    let hip_flex = clamp_deg(20.0 * c - 2.0 * amp * pulse, 36.0);
                    let knee_bend = clamp_deg(-26.0 * c + 2.5 * amp * pulse, 42.0);
                    let ankle_flex = clamp_deg(9.0 * c - 1.0 * amp * pulse, 20.0);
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
                        [clamp_deg(-6.0 * c + 2.0 * amp * pulse, 18.0), 0.0, 0.0],
                    );
                }
            }
            AnimationPreset::DodgeRoll => {
                let pitch = ROLL_PITCH_PROFILE[i];
                let cant = ROLL_CANT_PROFILE[i];
                let z_off = ROLL_Z_PROFILE[i];
                let tuck = ROLL_TUCK_PROFILE[i];
                let c = amp.min(1.5);
                if has("root") || has("spine") || has("chest") {
                    let root_z = (z_off * rig_scale * c) as f32;
                    set_xform("root", [0.0, 0.0, root_z], [pitch, r_side * cant * c, 0.0]);
                    set_rot(
                        "spine",
                        [
                            clamp_deg(-12.0 * amp * tuck, 24.0),
                            0.0,
                            l_side * clamp_deg(5.5 * amp * tuck, 14.0),
                        ],
                    );
                    set_rot(
                        "chest",
                        [
                            clamp_deg(-12.0 * amp * tuck, 24.0),
                            0.0,
                            l_side * clamp_deg(5.5 * amp * tuck, 14.0),
                        ],
                    );
                    set_rot("neck", [clamp_deg(-9.0 * amp * tuck, 18.0), 0.0, 0.0]);
                    set_rot("head", [clamp_deg(-9.0 * amp * tuck, 18.0), 0.0, 0.0]);
                    set_rot("jaw", [clamp_deg(2.0 * amp * tuck, 8.0), 0.0, 0.0]);
                    set_rot(
                        "clavicle_l",
                        [0.0, 0.0, l_side * clamp_deg(5.0 * amp * tuck, 14.0)],
                    );
                    set_rot(
                        "clavicle_r",
                        [0.0, 0.0, r_side * clamp_deg(5.0 * amp * tuck, 14.0)],
                    );
                    set_rot(
                        "arm_l",
                        [
                            0.0,
                            -l_side * clamp_deg(-6.0 * amp * tuck, 16.0),
                            l_side * clamp_deg(18.0 * amp * tuck, 30.0),
                        ],
                    );
                    set_rot(
                        "forearm_l",
                        [0.0, 0.0, l_side * clamp_deg(22.0 * amp * tuck, 36.0)],
                    );
                    set_rot("hand_l", [clamp_deg(6.0 * amp * tuck, 14.0), 0.0, 0.0]);
                    set_rot(
                        "arm_r",
                        [
                            0.0,
                            -r_side * clamp_deg(-6.0 * amp * tuck, 16.0),
                            r_side * clamp_deg(18.0 * amp * tuck, 30.0),
                        ],
                    );
                    set_rot(
                        "forearm_r",
                        [0.0, 0.0, r_side * clamp_deg(22.0 * amp * tuck, 36.0)],
                    );
                    set_rot("hand_r", [clamp_deg(6.0 * amp * tuck, 14.0), 0.0, 0.0]);
                    let hip_tuck = clamp_deg(22.0 * amp * tuck, 36.0);
                    let knee_tuck = clamp_deg(-26.0 * amp * tuck, 42.0);
                    let foot_tuck = clamp_deg(-9.0 * amp * tuck, 18.0);
                    set_rot("leg_l", [hip_tuck, 0.0, 0.0]);
                    set_rot("shin_l", [knee_tuck, 0.0, 0.0]);
                    set_rot("foot_l", [foot_tuck, 0.0, 0.0]);
                    set_rot("leg_r", [hip_tuck, 0.0, 0.0]);
                    set_rot("shin_r", [knee_tuck, 0.0, 0.0]);
                    set_rot("foot_r", [foot_tuck, 0.0, 0.0]);
                } else {
                    let root_z = (z_off * rig_scale * c) as f32;
                    set_xform(&def.bones[0].name, [0.0, 0.0, root_z], [pitch, 0.0, 0.0]);
                }
            }
            AnimationPreset::SwordSlash => {
                let wind = SLASH_WIND_PROFILE[i];
                let raise = SLASH_RAISE_PROFILE[i];
                let lunge = SLASH_LUNGE_PROFILE[i];
                let slash_hit = (-wind).max(0.0);
                if has("arm_r") || has("forearm_r") || has("spine") || has("chest") {
                    let root_z = (-0.025 * rig_scale * amp.min(1.5) * lunge) as f32;
                    set_xform(
                        "root",
                        [0.0, 0.0, root_z],
                        [
                            clamp_deg(1.5 * amp * slash_hit, 6.0),
                            0.0,
                            l_side * clamp_deg(4.5 * amp * wind, 12.0),
                        ],
                    );
                    set_rot(
                        "spine",
                        [
                            clamp_deg(3.0 * amp * slash_hit - 2.0 * amp * wind.max(0.0), 10.0),
                            0.0,
                            l_side * clamp_deg(4.5 * amp * wind, 12.0),
                        ],
                    );
                    set_rot(
                        "chest",
                        [
                            clamp_deg(3.5 * amp * slash_hit - 2.0 * amp * wind.max(0.0), 10.0),
                            0.0,
                            l_side * clamp_deg(5.5 * amp * wind, 12.0),
                        ],
                    );
                    set_rot(
                        "neck",
                        [
                            clamp_deg(-1.5 * amp * slash_hit, 8.0),
                            0.0,
                            -l_side * clamp_deg(3.0 * amp * wind, 10.0),
                        ],
                    );
                    set_rot(
                        "head",
                        [
                            clamp_deg(-1.5 * amp * slash_hit, 8.0),
                            0.0,
                            -l_side * clamp_deg(3.5 * amp * wind, 10.0),
                        ],
                    );
                    set_rot("jaw", [clamp_deg(3.0 * amp * slash_hit, 8.0), 0.0, 0.0]);
                    set_rot(
                        "clavicle_r",
                        [
                            clamp_deg(2.0 * amp * slash_hit, 8.0),
                            -r_side * clamp_deg(4.0 * amp * raise.max(0.0), 10.0),
                            r_side * clamp_deg(-2.5 * amp * wind, 8.0),
                        ],
                    );
                    set_rot(
                        "arm_r",
                        [
                            clamp_deg(12.0 * amp * slash_hit - 6.0 * amp * wind.max(0.0), 18.0),
                            -r_side * clamp_deg(8.0 * amp * raise.max(0.0) + 2.0 * amp, 16.0),
                            r_side * clamp_deg(-5.0 * amp * wind, 10.0),
                        ],
                    );
                    set_rot(
                        "forearm_r",
                        [
                            clamp_deg(7.5 * amp * slash_hit - 3.5 * amp * wind.max(0.0), 14.0),
                            0.0,
                            0.0,
                        ],
                    );
                    set_rot(
                        "hand_r",
                        [
                            clamp_deg(5.5 * amp * slash_hit - 3.0 * amp * wind.max(0.0), 12.0),
                            0.0,
                            0.0,
                        ],
                    );
                    set_rot(
                        "clavicle_l",
                        [0.0, 0.0, l_side * clamp_deg(3.0 * amp * wind, 10.0)],
                    );
                    set_rot(
                        "arm_l",
                        [
                            clamp_deg(-4.0 * amp * lunge, 12.0),
                            -l_side * clamp_deg(2.5 * amp * lunge, 8.0),
                            0.0,
                        ],
                    );
                    set_rot("forearm_l", [clamp_deg(-4.0 * amp * lunge, 12.0), 0.0, 0.0]);
                    set_rot(
                        "hand_l",
                        [clamp_deg(-3.0 * amp * slash_hit, 10.0), 0.0, 0.0],
                    );
                    set_rot("leg_l", [clamp_deg(6.5 * amp * lunge, 14.0), 0.0, 0.0]);
                    set_rot("shin_l", [clamp_deg(-6.5 * amp * lunge, 14.0), 0.0, 0.0]);
                    set_rot("foot_l", [clamp_deg(3.5 * amp * lunge, 10.0), 0.0, 0.0]);
                    set_rot("leg_r", [clamp_deg(-5.0 * amp * lunge, 14.0), 0.0, 0.0]);
                    set_rot("shin_r", [clamp_deg(-5.0 * amp * lunge, 14.0), 0.0, 0.0]);
                    set_rot("foot_r", [clamp_deg(-4.0 * amp * lunge, 14.0), 0.0, 0.0]);
                } else if has("lid") {
                    set_rot(
                        "lid",
                        [
                            clamp_deg(28.0 * amp * slash_hit - 10.0 * amp * wind.max(0.0), 45.0),
                            0.0,
                            0.0,
                        ],
                    );
                } else {
                    let target_bone = if n_bones > 1 {
                        &def.bones[n_bones - 1].name
                    } else {
                        &def.bones[0].name
                    };
                    set_rot(
                        target_bone,
                        [
                            clamp_deg(18.0 * amp * slash_hit, 35.0),
                            0.0,
                            clamp_deg(14.0 * amp * wind, 30.0),
                        ],
                    );
                }
            }
            AnimationPreset::BowDraw => {
                let stance = BOW_STANCE_PROFILE[i];
                let draw = BOW_DRAW_PROFILE[i];
                let recoil = BOW_RECOIL_PROFILE[i];
                if has("arm_l") || has("arm_r") || has("spine") || has("chest") {
                    set_rot(
                        "root",
                        [0.0, 0.0, l_side * clamp_deg(8.0 * amp * stance, 18.0)],
                    );
                    set_rot(
                        "spine",
                        [
                            clamp_deg(-2.0 * amp * stance + 3.0 * amp * recoil, 10.0),
                            0.0,
                            l_side * clamp_deg(10.0 * amp * stance, 20.0),
                        ],
                    );
                    set_rot(
                        "chest",
                        [
                            clamp_deg(2.5 * amp * recoil, 10.0),
                            0.0,
                            l_side * clamp_deg(12.0 * amp * stance - 2.0 * amp * recoil, 22.0),
                        ],
                    );
                    set_rot(
                        "neck",
                        [0.0, 0.0, -l_side * clamp_deg(9.0 * amp * stance, 18.0)],
                    );
                    set_rot(
                        "head",
                        [
                            clamp_deg(2.0 * amp * recoil, 8.0),
                            0.0,
                            -l_side * clamp_deg(11.0 * amp * stance, 20.0),
                        ],
                    );
                    set_rot("jaw", [clamp_deg(2.5 * amp * recoil, 8.0), 0.0, 0.0]);
                    // Left bow arm: extended steady forward toward target.
                    set_rot(
                        "clavicle_l",
                        [
                            0.0,
                            -l_side * clamp_deg(4.0 * amp * stance, 12.0),
                            l_side * clamp_deg(4.0 * amp * stance, 12.0),
                        ],
                    );
                    set_rot(
                        "arm_l",
                        [
                            clamp_deg(6.0 * amp * stance, 14.0),
                            -l_side * clamp_deg(14.0 * amp * stance + 3.0 * amp * recoil, 24.0),
                            l_side * clamp_deg(9.0 * amp * stance, 18.0),
                        ],
                    );
                    set_rot(
                        "forearm_l",
                        [0.0, 0.0, l_side * clamp_deg(4.0 * amp * stance, 12.0)],
                    );
                    set_rot(
                        "hand_l",
                        [
                            clamp_deg(3.0 * amp * recoil, 10.0),
                            0.0,
                            l_side * clamp_deg(4.0 * amp * stance, 12.0),
                        ],
                    );
                    // Right draw arm: pulls bowstring back toward cheek, snaps back on release.
                    set_rot(
                        "clavicle_r",
                        [
                            0.0,
                            -r_side * clamp_deg(4.0 * amp * stance, 10.0),
                            r_side * clamp_deg(-4.0 * amp * draw - 2.5 * amp * recoil, 12.0),
                        ],
                    );
                    set_rot(
                        "arm_r",
                        [
                            clamp_deg(5.0 * amp * draw, 12.0),
                            -r_side * clamp_deg(13.0 * amp * stance + 4.0 * amp * recoil, 24.0),
                            r_side * clamp_deg(-6.0 * amp * draw - 5.0 * amp * recoil, 18.0),
                        ],
                    );
                    set_rot(
                        "forearm_r",
                        [
                            0.0,
                            0.0,
                            r_side * clamp_deg(13.0 * amp * draw - 5.0 * amp * recoil, 22.0),
                        ],
                    );
                    set_rot(
                        "hand_r",
                        [
                            clamp_deg(5.0 * amp * draw - 6.0 * amp * recoil, 16.0),
                            0.0,
                            r_side * clamp_deg(4.0 * amp * draw, 12.0),
                        ],
                    );
                    set_rot("leg_l", [clamp_deg(5.0 * amp * stance, 14.0), 0.0, 0.0]);
                    set_rot("shin_l", [clamp_deg(-6.0 * amp * stance, 16.0), 0.0, 0.0]);
                    set_rot("foot_l", [clamp_deg(3.0 * amp * stance, 10.0), 0.0, 0.0]);
                    set_rot("leg_r", [clamp_deg(-4.0 * amp * stance, 14.0), 0.0, 0.0]);
                    set_rot("shin_r", [clamp_deg(-5.0 * amp * stance, 16.0), 0.0, 0.0]);
                    set_rot("foot_r", [clamp_deg(-2.0 * amp * stance, 10.0), 0.0, 0.0]);
                } else {
                    let target_bone = if n_bones > 1 {
                        &def.bones[1].name
                    } else {
                        &def.bones[0].name
                    };
                    set_rot(
                        target_bone,
                        [
                            clamp_deg(6.0 * amp * recoil, 18.0),
                            0.0,
                            clamp_deg(16.0 * amp * draw, 32.0),
                        ],
                    );
                }
            }
            AnimationPreset::HitReact => {
                let hit = HIT_RECOIL_PROFILE[i];
                let flail = HIT_FLAIL_PROFILE[i];
                let hit_pos = hit.max(0.0);
                if has("spine") || has("chest") || has("head") || has("root") {
                    let c = amp.min(1.5);
                    set_xform(
                        "root",
                        [
                            0.0,
                            (-0.04 * rig_scale * c * hit_pos) as f32,
                            (-0.03 * rig_scale * c * hit_pos) as f32,
                        ],
                        [
                            clamp_deg(6.0 * amp * hit, 16.0),
                            0.0,
                            l_side * clamp_deg(5.0 * amp * hit, 14.0),
                        ],
                    );
                    set_rot(
                        "spine",
                        [
                            clamp_deg(10.0 * amp * hit, 22.0),
                            0.0,
                            l_side * clamp_deg(5.0 * amp * hit, 14.0),
                        ],
                    );
                    set_rot(
                        "chest",
                        [
                            clamp_deg(12.0 * amp * hit, 24.0),
                            0.0,
                            l_side * clamp_deg(6.0 * amp * hit, 16.0),
                        ],
                    );
                    set_rot("neck", [clamp_deg(11.0 * amp * hit, 22.0), 0.0, 0.0]);
                    set_rot(
                        "head",
                        [
                            clamp_deg(13.0 * amp * hit, 24.0),
                            r_side * clamp_deg(5.0 * amp * flail, 14.0),
                            0.0,
                        ],
                    );
                    set_rot("jaw", [clamp_deg(6.0 * amp * flail, 14.0), 0.0, 0.0]);
                    set_rot(
                        "clavicle_l",
                        [
                            0.0,
                            -l_side * clamp_deg(5.0 * amp * flail, 12.0),
                            l_side * clamp_deg(-4.0 * amp * flail, 12.0),
                        ],
                    );
                    set_rot(
                        "clavicle_r",
                        [
                            0.0,
                            -r_side * clamp_deg(5.0 * amp * flail, 12.0),
                            r_side * clamp_deg(-4.0 * amp * flail, 12.0),
                        ],
                    );
                    set_rot(
                        "arm_l",
                        [
                            0.0,
                            -l_side * clamp_deg(16.0 * amp * flail, 30.0),
                            l_side * clamp_deg(-10.0 * amp * flail, 22.0),
                        ],
                    );
                    set_rot(
                        "forearm_l",
                        [0.0, 0.0, l_side * clamp_deg(12.0 * amp * flail, 26.0)],
                    );
                    set_rot("hand_l", [clamp_deg(8.0 * amp * flail, 18.0), 0.0, 0.0]);
                    set_rot(
                        "arm_r",
                        [
                            0.0,
                            -r_side * clamp_deg(16.0 * amp * flail, 30.0),
                            r_side * clamp_deg(-10.0 * amp * flail, 22.0),
                        ],
                    );
                    set_rot(
                        "forearm_r",
                        [0.0, 0.0, r_side * clamp_deg(12.0 * amp * flail, 26.0)],
                    );
                    set_rot("hand_r", [clamp_deg(8.0 * amp * flail, 18.0), 0.0, 0.0]);
                    set_rot("leg_l", [clamp_deg(9.0 * amp * hit_pos, 22.0), 0.0, 0.0]);
                    set_rot("shin_l", [clamp_deg(-12.0 * amp * hit_pos, 26.0), 0.0, 0.0]);
                    set_rot("foot_l", [clamp_deg(5.0 * amp * hit_pos, 14.0), 0.0, 0.0]);
                    set_rot("leg_r", [clamp_deg(9.0 * amp * hit_pos, 22.0), 0.0, 0.0]);
                    set_rot("shin_r", [clamp_deg(-12.0 * amp * hit_pos, 26.0), 0.0, 0.0]);
                    set_rot("foot_r", [clamp_deg(5.0 * amp * hit_pos, 14.0), 0.0, 0.0]);
                } else {
                    set_rot(
                        &def.bones[0].name,
                        [clamp_deg(16.0 * amp * hit, 32.0), 0.0, 0.0],
                    );
                }
            }
            AnimationPreset::DeathCollapse => {
                let z_off = DEATH_Z_PROFILE[i];
                let y_off = DEATH_Y_PROFILE[i];
                let rx = DEATH_RX_PROFILE[i];
                let ry = DEATH_RY_PROFILE[i];
                let stagger = DEATH_STAGGER_PROFILE[i];
                let buckle = DEATH_BUCKLE_PROFILE[i];
                let slack = DEATH_SLACK_PROFILE[i];
                let c = amp.min(1.5);
                if has("root") || has("spine") || has("chest") {
                    set_xform(
                        "root",
                        [
                            0.0,
                            (y_off * rig_scale * c) as f32,
                            (z_off * rig_scale * c) as f32,
                        ],
                        [rx * amp.min(1.15), r_side * ry * amp.min(1.3), 0.0],
                    );
                    set_rot(
                        "spine",
                        [
                            clamp_deg(9.0 * amp * stagger - 3.0 * amp * slack, 20.0),
                            0.0,
                            0.0,
                        ],
                    );
                    set_rot(
                        "chest",
                        [
                            clamp_deg(10.0 * amp * stagger - 3.0 * amp * slack, 22.0),
                            0.0,
                            0.0,
                        ],
                    );
                    set_rot(
                        "neck",
                        [
                            clamp_deg(10.0 * amp * stagger - 4.0 * amp * slack, 20.0),
                            r_side * clamp_deg(6.0 * amp * slack, 14.0),
                            0.0,
                        ],
                    );
                    set_rot(
                        "head",
                        [
                            clamp_deg(12.0 * amp * stagger - 3.0 * amp * slack, 22.0),
                            r_side * clamp_deg(10.0 * amp * slack, 20.0),
                            l_side * clamp_deg(8.0 * amp * slack, 18.0),
                        ],
                    );
                    set_rot("jaw", [clamp_deg(5.5 * amp * slack, 12.0), 0.0, 0.0]);
                    set_rot(
                        "clavicle_l",
                        [0.0, -l_side * clamp_deg(4.0 * amp * stagger, 12.0), 0.0],
                    );
                    set_rot(
                        "clavicle_r",
                        [0.0, -r_side * clamp_deg(4.0 * amp * stagger, 12.0), 0.0],
                    );
                    set_rot(
                        "arm_l",
                        [
                            0.0,
                            -l_side * clamp_deg(14.0 * amp * stagger - 6.0 * amp * slack, 28.0),
                            l_side * clamp_deg(-8.0 * amp * stagger + 6.0 * amp * slack, 20.0),
                        ],
                    );
                    set_rot(
                        "forearm_l",
                        [0.0, 0.0, l_side * clamp_deg(12.0 * amp * slack, 24.0)],
                    );
                    set_rot("hand_l", [clamp_deg(6.0 * amp * slack, 14.0), 0.0, 0.0]);
                    set_rot(
                        "arm_r",
                        [
                            0.0,
                            -r_side * clamp_deg(14.0 * amp * stagger - 4.0 * amp * slack, 28.0),
                            r_side * clamp_deg(-8.0 * amp * stagger + 10.0 * amp * slack, 22.0),
                        ],
                    );
                    set_rot(
                        "forearm_r",
                        [0.0, 0.0, r_side * clamp_deg(14.0 * amp * slack, 26.0)],
                    );
                    set_rot("hand_r", [clamp_deg(6.0 * amp * slack, 14.0), 0.0, 0.0]);
                    set_rot("leg_l", [clamp_deg(18.0 * amp * buckle, 32.0), 0.0, 0.0]);
                    set_rot("shin_l", [clamp_deg(-24.0 * amp * buckle, 38.0), 0.0, 0.0]);
                    set_rot("foot_l", [clamp_deg(-10.0 * amp * slack, 20.0), 0.0, 0.0]);
                    set_rot("leg_r", [clamp_deg(14.0 * amp * buckle, 28.0), 0.0, 0.0]);
                    set_rot("shin_r", [clamp_deg(-18.0 * amp * buckle, 34.0), 0.0, 0.0]);
                    set_rot("foot_r", [clamp_deg(-12.0 * amp * slack, 20.0), 0.0, 0.0]);
                } else {
                    set_xform(
                        &def.bones[0].name,
                        [
                            0.0,
                            (y_off * rig_scale * c) as f32,
                            (z_off * rig_scale * c) as f32,
                        ],
                        [rx * amp.min(1.15), 0.0, 0.0],
                    );
                }
            }
        }

        let mut deltas: BTreeMap<String, ([f32; 3], [f64; 3])> = rot_deltas
            .into_iter()
            .map(|(k, r)| (k, ([0.0; 3], r)))
            .collect();
        deltas.extend(xform_deltas);
        let pose = pose_from_bone_deltas(def, &deltas, BTreeMap::new())?;
        keys.push(PoseKey { time, pose });
    }

    Ok(Clip {
        name: clip_name.to_owned(),
        keys,
        events: Vec::new(),
    })
}

/// Builds a sparse [`MorphTarget`] from the per-vertex difference `deformed - rest`.
pub fn morph_target_from_meshes(
    rest: &PolyMesh,
    deformed: &PolyMesh,
    name: impl Into<String>,
    epsilon: f32,
) -> Result<MorphTarget, ModelError> {
    let name = name.into();
    valid_name(&name)?;
    if !epsilon.is_finite() || epsilon < 0.0 {
        return Err(invalid(
            "morph_target_from_meshes epsilon must be finite and nonnegative",
        ));
    }
    if rest.vertices.is_empty() {
        return Err(invalid(
            "morph_target_from_meshes requires non-empty meshes",
        ));
    }
    if rest.vertices.len() != deformed.vertices.len() {
        return Err(invalid(
            "morph_target_from_meshes requires matching vertex counts",
        ));
    }

    let eps = f64::from(epsilon);
    let mut deltas = Vec::new();
    for (ordinal, ((&r_id, r_pos), (&d_id, d_pos))) in rest
        .vertices
        .iter()
        .zip(deformed.vertices.iter())
        .enumerate()
    {
        if r_id != d_id {
            return Err(invalid(
                "morph_target_from_meshes requires matching VertexId keys",
            ));
        }
        if r_pos.iter().any(|x| !x.is_finite()) || d_pos.iter().any(|x| !x.is_finite()) {
            return Err(invalid(
                "morph_target_from_meshes requires finite vertex coordinates",
            ));
        }
        let diff = [
            f64::from(d_pos[0]) - f64::from(r_pos[0]),
            f64::from(d_pos[1]) - f64::from(r_pos[1]),
            f64::from(d_pos[2]) - f64::from(r_pos[2]),
        ];
        let mut offset = [diff[0] as f32, diff[1] as f32, diff[2] as f32];
        for (off, &orig) in offset.iter_mut().zip(r_pos) {
            if !off.is_finite() || off.abs() > 1e6 {
                return Err(invalid(
                    "morph_target_from_meshes offset must be finite and within 1e6",
                ));
            }
            if (f64::from(orig) + f64::from(*off)) as f32 == orig {
                *off = 0.0;
            }
        }
        let len = (f64::from(offset[0]).powi(2)
            + f64::from(offset[1]).powi(2)
            + f64::from(offset[2]).powi(2))
        .sqrt();
        if len > eps {
            let vertex = u32::try_from(ordinal)
                .map_err(|_| invalid("vertex index exceeds u32 in morph_target_from_meshes"))?;
            deltas.push(MorphDelta { vertex, offset });
        }
    }

    if deltas.is_empty() {
        return Err(invalid(
            "morph_target_from_meshes found no vertex deltas exceeding epsilon",
        ));
    }
    Ok(MorphTarget { name, deltas })
}

struct FacialRegion {
    center: [f64; 3],
    radius: [f64; 3],
    scale: f64,
}

fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn facial_region_bounds(
    positions: &[[f32; 3]],
    skin: Option<&Definition>,
    min: [f64; 3],
    max: [f64; 3],
    size: [f64; 3],
    diag: f64,
) -> FacialRegion {
    let [sx, sy, sz] = size;
    let min_r = (0.04 * diag).max(1e-5);

    let sub_aabb = |z_cut: f64| -> Option<([f64; 3], [f64; 3])> {
        let mut hmin = [f64::INFINITY; 3];
        let mut hmax = [f64::NEG_INFINITY; 3];
        let mut count = 0usize;
        for pos in positions {
            let p = pos.map(f64::from);
            if p[2] >= z_cut {
                for k in 0..3 {
                    hmin[k] = hmin[k].min(p[k]);
                    hmax[k] = hmax[k].max(p[k]);
                }
                count += 1;
            }
        }
        (count >= 4).then_some((hmin, hmax))
    };

    let (hmin, hmax) = if let Some(def) = skin
        && let Some(head_idx) = def.bones.iter().position(|b| b.name == "head").or_else(|| {
            def.bones
                .iter()
                .position(|b| b.name.eq_ignore_ascii_case("head"))
        }) {
        let rest_world = world64(def, &Pose::default());
        let head_pos = rest_world[head_idx].translation;
        let neck_z = def
            .bones
            .iter()
            .position(|b| b.name == "neck")
            .or_else(|| {
                def.bones
                    .iter()
                    .position(|b| b.name.eq_ignore_ascii_case("neck"))
            })
            .map(|idx| rest_world[idx].translation[2]);
        let z_cut = if let Some(nz) = neck_z {
            nz
        } else if head_pos[2] > min[2] + 0.55 * sz {
            (head_pos[2] - (max[2] - head_pos[2]).max(0.06 * sz)).max(min[2])
        } else {
            min[2]
        };
        if let Some(bounds) = sub_aabb(z_cut) {
            bounds
        } else {
            let r = (max[2] - head_pos[2]).max(0.08 * sz).max(min_r);
            (
                [head_pos[0] - r, head_pos[1] - r, head_pos[2] - r],
                [head_pos[0] + r, head_pos[1] + r, head_pos[2] + r],
            )
        }
    } else if sy > 1e-9 && sz / sy >= 2.8 {
        sub_aabb(min[2] + 0.84 * sz).unwrap_or((min, max))
    } else {
        (min, max)
    };

    let center = std::array::from_fn(|k| 0.5 * (hmin[k] + hmax[k]));
    let radius = [
        (0.5 * (hmax[0] - hmin[0])).max(min_r).min(sx.max(min_r)),
        (0.5 * (hmax[1] - hmin[1])).max(min_r).min(sy.max(min_r)),
        (0.5 * (hmax[2] - hmin[2])).max(min_r).min(sz.max(min_r)),
    ];
    let scale = radius[0].min(radius[1]).min(radius[2]).max(min_r);
    FacialRegion {
        center,
        radius,
        scale,
    }
}

fn facial_morph_offset(
    preset: MorphPreset,
    p: [f64; 3],
    n: [f64; 3],
    head: &FacialRegion,
    s: f64,
) -> [f64; 3] {
    let [rx, ry, rz] = head.radius;
    let nx = (p[0] - head.center[0]) / rx;
    // Mold uses Z-up, -Y forward; ny = +1 at the front of the face.
    let ny = -(p[1] - head.center[1]) / ry;
    let nz = (p[2] - head.center[2]) / rz;

    // Exclude vertices well outside the head bounding region (e.g. torso/limbs on full bipeds).
    if nz < -1.25 || nz > 1.25 || nx.abs() > 1.35 || ny < -1.25 {
        return [0.0, 0.0, 0.0];
    }
    let head_envelope = smoothstep(-1.25, -0.95, nz) * (1.0 - smoothstep(1.05, 1.35, nx.abs()));
    let front_mask = ((ny + 0.15) / 1.15).clamp(0.0, 1.0).powi(2) * head_envelope;
    if front_mask <= 1e-9 {
        return [0.0, 0.0, 0.0];
    }

    match preset {
        MorphPreset::BlinkL => {
            let side = smoothstep(-0.05, 0.15, nx);
            let gx = (nx - 0.34) / 0.42;
            let gz = (nz - 0.16) / 0.38;
            let g = (-(gx * gx + gz * gz)).exp() * front_mask * side;
            let close_dir = ((nz - 0.08) / 0.38).clamp(-0.30, 1.0);
            [0.0, 0.025 * ry * s * g, -0.10 * rz * s * g * close_dir]
        }
        MorphPreset::BlinkR => {
            let side = smoothstep(-0.05, 0.15, -nx);
            let gx = (nx + 0.34) / 0.42;
            let gz = (nz - 0.16) / 0.38;
            let g = (-(gx * gx + gz * gz)).exp() * front_mask * side;
            let close_dir = ((nz - 0.08) / 0.38).clamp(-0.30, 1.0);
            [0.0, 0.025 * ry * s * g, -0.10 * rz * s * g * close_dir]
        }
        MorphPreset::Smile => {
            let cx = (nx.abs() - 0.36) / 0.36;
            let cz = (nz + 0.34) / 0.34;
            let g_corner = (-(cx * cx + cz * cz)).exp() * front_mask;
            let chx = (nx.abs() - 0.46) / 0.38;
            let chz = (nz + 0.08) / 0.34;
            let g_cheek = (-(chx * chx + chz * chz)).exp() * front_mask;
            [
                0.065 * rx * s * nx * g_corner,
                0.045 * ry * s * g_corner - 0.045 * ry * s * g_cheek,
                0.095 * rz * s * g_corner + 0.045 * rz * s * g_cheek,
            ]
        }
        MorphPreset::Snarl => {
            let lx = (nx.abs() - 0.20) / 0.34;
            let lz = (nz + 0.22) / 0.34;
            let g_lip = (-(lx * lx + lz * lz)).exp() * front_mask;
            let bx = (nx.abs() - 0.24) / 0.36;
            let bz = (nz - 0.34) / 0.34;
            let g_brow = (-(bx * bx + bz * bz)).exp() * front_mask;
            [
                -0.045 * rx * s * nx * g_brow + 0.030 * rx * s * nx * g_lip,
                -0.055 * ry * s * g_lip - 0.035 * ry * s * g_brow,
                0.085 * rz * s * g_lip - 0.070 * rz * s * g_brow,
            ]
        }
        MorphPreset::Shock => {
            let bx = nx / 0.55;
            let bz = (nz - 0.38) / 0.28;
            let g_brow = (-(bx * bx + bz * bz)).exp() * front_mask;
            let jx = nx / 0.45;
            let jz = (nz + 0.48) / 0.34;
            let g_jaw = (-(jx * jx + jz * jz)).exp() * front_mask;
            [
                -0.045 * rx * s * nx * g_jaw,
                -0.030 * ry * s * g_brow + 0.030 * ry * s * g_jaw,
                0.095 * rz * s * g_brow - 0.110 * rz * s * g_jaw,
            ]
        }
        MorphPreset::MouthOpen => {
            let jx = nx / 0.52;
            let jz = (nz + 0.52) / 0.38;
            let g_jaw = (-(jx * jx + jz * jz)).exp() * front_mask;
            let gate = smoothstep(0.12, 0.47, -nz);
            let w = g_jaw * gate;
            [0.0, 0.040 * ry * s * w, -0.120 * rz * s * w]
        }
        MorphPreset::CheekPuff => {
            let cx = (nx.abs() - 0.56) / 0.38;
            let cz = (nz + 0.18) / 0.36;
            let g_cheek = (-(cx * cx + cz * cz)).exp() * front_mask;
            let mag = 0.110 * head.scale * s * g_cheek;
            [n[0] * mag, n[1] * mag, 0.5 * n[2] * mag]
        }
        _ => [0.0, 0.0, 0.0],
    }
}

/// Generates a deterministic, geometry-safe procedural [`MorphTarget`] from a [`MorphPreset`].
pub fn procedural_morph_target(
    source: &PolyMesh,
    preset: MorphPreset,
    name: impl Into<String>,
    strength: f32,
) -> Result<MorphTarget, ModelError> {
    procedural_morph_target_for_skin(source, None, preset, name, strength)
}

/// Generates a deterministic, geometry-safe procedural [`MorphTarget`] from a [`MorphPreset`],
/// optionally using a character [`Definition`]'s `"head"`/`"neck"` bones to localize facial presets.
pub fn procedural_morph_target_for_skin(
    source: &PolyMesh,
    skin: Option<&Definition>,
    preset: MorphPreset,
    name: impl Into<String>,
    strength: f32,
) -> Result<MorphTarget, ModelError> {
    let name = name.into();
    valid_name(&name)?;
    if !strength.is_finite() || strength.abs() <= 1e-6 || strength.abs() > 1.0 {
        return Err(invalid(
            "procedural_morph_target strength must be finite with 1e-6 < |strength| <= 1.0",
        ));
    }

    let (min, max) = mesh_aabb(source)?;
    let center: [f64; 3] = std::array::from_fn(|k| 0.5 * (min[k] + max[k]));
    let size = sub(max, min);
    let diag = dot(size, size).sqrt();
    if !diag.is_finite() || diag <= 0.0 {
        return Err(invalid(
            "procedural_morph_target requires non-degenerate mesh bounds",
        ));
    }
    let [sx, sy, sz] = size;
    let min_extent = {
        let mut positive_min = f64::INFINITY;
        for extent in size {
            if extent > 1e-9 {
                positive_min = positive_min.min(extent);
            }
        }
        if positive_min.is_finite() {
            positive_min
        } else {
            diag
        }
    };

    let tri = triangulate(source)?;
    let v_count = tri.mesh.positions.len();
    let mut normals = vec![[0.0_f64; 3]; v_count];
    for t_idx in &tri.mesh.triangles {
        let pa = tri.mesh.positions[t_idx[0] as usize].map(f64::from);
        let pb = tri.mesh.positions[t_idx[1] as usize].map(f64::from);
        let pc = tri.mesh.positions[t_idx[2] as usize].map(f64::from);
        let fn_vec = cross(sub(pb, pa), sub(pc, pa));
        for &vi in t_idx {
            let dst = &mut normals[vi as usize];
            dst[0] += fn_vec[0];
            dst[1] += fn_vec[1];
            dst[2] += fn_vec[2];
        }
    }
    for (i, n) in normals.iter_mut().enumerate() {
        let len = dot(*n, *n).sqrt();
        if len > 1e-12 && len.is_finite() {
            *n = [n[0] / len, n[1] / len, n[2] / len];
        } else {
            let p = tri.mesh.positions[i].map(f64::from);
            let radial = sub(p, center);
            let r_len = dot(radial, radial).sqrt();
            if r_len > 1e-12 && r_len.is_finite() {
                *n = [radial[0] / r_len, radial[1] / r_len, radial[2] / r_len];
            } else {
                *n = [0.0, 0.0, 1.0];
            }
        }
    }

    let facial_region = matches!(
        preset,
        MorphPreset::BlinkL
            | MorphPreset::BlinkR
            | MorphPreset::Smile
            | MorphPreset::Snarl
            | MorphPreset::Shock
            | MorphPreset::MouthOpen
            | MorphPreset::CheekPuff
    )
    .then(|| facial_region_bounds(&tri.mesh.positions, skin, min, max, size, diag));

    let s = f64::from(strength);
    let noise_eps = 1e-7 * diag.max(1.0);
    let mut deltas = Vec::new();

    for (i, &orig) in tri.mesh.positions.iter().enumerate() {
        let p = orig.map(f64::from);
        let n = normals[i];
        let t = if sz > 1e-12 {
            ((p[2] - min[2]) / sz).clamp(0.0, 1.0)
        } else {
            0.5
        };

        let raw: [f64; 3] = match preset {
            MorphPreset::Inflate => {
                let mag = 0.08 * min_extent * s;
                [n[0] * mag, n[1] * mag, n[2] * mag]
            }
            MorphPreset::SquashStretch => {
                let scale_z = 1.0 + 0.18 * s;
                let scale_xy = 1.0 / scale_z.sqrt();
                [
                    (p[0] - center[0]) * (scale_xy - 1.0),
                    (p[1] - center[1]) * (scale_xy - 1.0),
                    (p[2] - center[2]) * (scale_z - 1.0),
                ]
            }
            MorphPreset::TaperTop => {
                let scale_xy = 1.0 - 0.22 * s * t;
                [
                    (p[0] - center[0]) * (scale_xy - 1.0),
                    (p[1] - center[1]) * (scale_xy - 1.0),
                    0.0,
                ]
            }
            MorphPreset::BendX => [0.15 * sz * s * t * t, 0.0, 0.0],
            MorphPreset::TwistZ => {
                let rx = p[0] - center[0];
                let ry = p[1] - center[1];
                let (sin_a, cos_a) = (0.35 * s * t).sin_cos();
                let new_x = center[0] + rx * cos_a - ry * sin_a;
                let new_y = center[1] + rx * sin_a + ry * cos_a;
                [new_x - p[0], new_y - p[1], 0.0]
            }
            MorphPreset::BulgeCenter => {
                let wave = (PI * t).sin();
                let min_xy = sx.min(sy);
                let max_xy = sx.max(sy);
                if min_xy > 1e-9 && max_xy > 1e-9 {
                    let factor = (0.28 * min_xy / max_xy) * s * wave;
                    [
                        (p[0] - center[0]) * factor,
                        (p[1] - center[1]) * factor,
                        0.0,
                    ]
                } else {
                    let mag = 0.14 * min_extent * s * wave;
                    [n[0] * mag, n[1] * mag, n[2] * mag]
                }
            }
            MorphPreset::DamageDent => {
                let impact = [center[0] + 0.35 * sx, center[1], center[2] + 0.25 * sz];
                let radius = 0.45 * diag;
                let d = sub(p, impact);
                let dist_sq = dot(d, d);
                let falloff = (-dist_sq / (radius * radius)).exp();
                let mag = -0.10 * min_extent * s * falloff;
                [n[0] * mag, n[1] * mag, n[2] * mag]
            }
            MorphPreset::BlinkL
            | MorphPreset::BlinkR
            | MorphPreset::Smile
            | MorphPreset::Snarl
            | MorphPreset::Shock
            | MorphPreset::MouthOpen
            | MorphPreset::CheekPuff => {
                let head = facial_region
                    .as_ref()
                    .expect("facial region computed for facial morph presets");
                facial_morph_offset(preset, p, n, head, s)
            }
        };

        let mut offset = [raw[0] as f32, raw[1] as f32, raw[2] as f32];
        for (off, orig_coord) in offset.iter_mut().zip(orig) {
            if !off.is_finite() || off.abs() > 1e6 {
                return Err(invalid(
                    "procedural_morph_target produced invalid vertex offset",
                ));
            }
            if f64::from(*off).abs() <= noise_eps
                || (f64::from(orig_coord) + f64::from(*off)) as f32 == orig_coord
            {
                *off = 0.0;
            }
        }
        let mag = (f64::from(offset[0]).powi(2)
            + f64::from(offset[1]).powi(2)
            + f64::from(offset[2]).powi(2))
        .sqrt();
        if mag > 1e-6 {
            let vertex = u32::try_from(i)
                .map_err(|_| invalid("vertex index exceeds u32 in procedural_morph_target"))?;
            deltas.push(MorphDelta { vertex, offset });
        }
    }

    if deltas.is_empty() {
        return Err(invalid(
            "procedural_morph_target produced no non-zero vertex deltas",
        ));
    }

    Ok(MorphTarget { name, deltas })
}

/// Validates and atomically adds or replaces a [`MorphTarget`] on `def`.
///
/// Runs unit-weight deformation (`weight = 1.0`) and refuses to mutate `def` if the
/// deformed geometry is invalid.
pub fn add_or_replace_morph_target(
    source: &PolyMesh,
    revision: u64,
    def: &mut Definition,
    target: MorphTarget,
) -> Result<PoseReport, ModelError> {
    valid_name(&target.name)?;
    if target.deltas.is_empty() {
        return Err(invalid("morph target requires at least one delta"));
    }
    let v_count = source.vertices.len();
    let mut seen_vertices = BTreeSet::new();
    for delta in &target.deltas {
        if delta.vertex as usize >= v_count
            || !seen_vertices.insert(delta.vertex)
            || delta.offset.iter().any(|x| !x.is_finite() || x.abs() > 1e6)
        {
            return Err(invalid(
                "morph target deltas require unique in-bounds vertex indices and finite offsets",
            ));
        }
    }

    let target_name = target.name.clone();
    let mut candidate = def.clone();
    if let Some(existing) = candidate
        .morph_targets
        .iter_mut()
        .find(|m| m.name == target_name)
    {
        *existing = target;
    } else {
        if candidate.morph_targets.len() >= MAX_MORPHS {
            return Err(invalid(format!(
                "morph target count exceeds MAX_MORPHS ({MAX_MORPHS})"
            )));
        }
        candidate.morph_targets.push(target);
    }

    validate(source, revision, &candidate)?;
    let unit_pose = Pose {
        morph_weights: BTreeMap::from([(target_name, 1.0)]),
        ..Pose::default()
    };
    let deformed = deform(source, revision, &candidate, &unit_pose)?;
    if !deformed.report.geometry_valid {
        return Err(invalid(
            "morph target failed unit-weight geometry validation",
        ));
    }

    def.morph_targets = candidate.morph_targets;
    Ok(deformed.report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::character_skin::glb;
    use crate::{Operation, Primitive, evaluate_reference, game, plan};
    use serde_json::Value;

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

    #[test]
    fn auto_bind_spine_chain_deforms_smoothly_and_exports_valid_glb() {
        let column = subdivided_box([1.0, 1.0, 4.0], 4);
        let bones = preset_bones(&column, RigPreset::SpineChain, Some(4)).unwrap();
        assert_eq!(bones.len(), 4);
        assert_eq!(bones[0].name, "bone_0");
        assert_eq!(bones[0].parent, None);
        assert_eq!(bones[3].name, "bone_3");
        assert_eq!(bones[3].parent, Some(2));

        let report = auto_bind(&column, 1, bones, &AutoSkinOptions::default()).unwrap();
        assert_eq!(report.bone_summaries.len(), 4);
        assert!(report.average_influences_per_vertex >= 1.0);
        assert!(report.average_influences_per_vertex <= MAX_INFLUENCES as f32);

        let ibms = inverse_bind_matrices(&report.definition);
        assert_eq!(ibms.len(), 4);

        let mut deltas = BTreeMap::new();
        deltas.insert("bone_2".into(), ([0.0, 0.0, 0.0], [0.0, 15.0, 0.0]));
        let bent_pose =
            pose_from_bone_deltas(&report.definition, &deltas, BTreeMap::new()).unwrap();

        let rest = deform(&column, 1, &report.definition, &Pose::default()).unwrap();
        let bent = deform(&column, 1, &report.definition, &bent_pose).unwrap();
        assert!(bent.report.geometry_valid);
        assert_ne!(bent.positions, rest.positions);

        let mut bad_deltas = BTreeMap::new();
        bad_deltas.insert("missing_bone".into(), ([0.0; 3], [0.0; 3]));
        assert!(pose_from_bone_deltas(&report.definition, &bad_deltas, BTreeMap::new()).is_err());

        let mut def = report.definition;
        def.clips.push(Clip {
            name: "bend".into(),
            keys: vec![
                PoseKey {
                    time: 0.0,
                    pose: Pose::default(),
                },
                PoseKey {
                    time: 1.0,
                    pose: bent_pose,
                },
            ],
            events: Vec::new(),
        });

        let bytes = glb(&column, 1, &def, &game::export::Options::default()).unwrap();
        assert_eq!(&bytes[..4], b"glTF");
        let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        let root: Value = serde_json::from_slice(&bytes[20..20 + json_len]).unwrap();

        assert!(root["skins"].as_array().is_some_and(|s| !s.is_empty()));
        assert!(root["skins"][0]["inverseBindMatrices"].as_u64().is_some());
        let attrs = &root["meshes"][0]["primitives"][0]["attributes"];
        assert!(attrs["JOINTS_0"].as_u64().is_some());
        assert!(attrs["WEIGHTS_0"].as_u64().is_some());
        assert!(root["animations"].as_array().is_some_and(|a| !a.is_empty()));
    }

    #[test]
    fn preset_bones_biped_and_hinge_cover_all_vertices_deterministically() {
        let mesh = subdivided_box([2.0, 1.0, 2.0], 4);
        let opts = AutoSkinOptions::default();

        let biped_bones = preset_bones(&mesh, RigPreset::Biped, None).unwrap();
        assert_eq!(biped_bones.len(), 13);
        let biped_a = auto_bind(&mesh, 3, biped_bones.clone(), &opts).unwrap();
        let biped_b = auto_bind(&mesh, 3, biped_bones, &opts).unwrap();
        assert_eq!(biped_a, biped_b);
        assert_eq!(biped_a.definition.weights.len(), mesh.vertices.len());
        assert!(
            biped_a
                .definition
                .weights
                .iter()
                .all(|w| !w.is_empty() && w.len() <= MAX_INFLUENCES)
        );
        assert!(
            biped_a
                .bone_summaries
                .iter()
                .all(|s| s.influenced_vertices > 0 && s.max_weight > 0.01)
        );

        let hinge_bones = preset_bones(&mesh, RigPreset::Hinge, None).unwrap();
        assert_eq!(hinge_bones.len(), 2);
        assert_eq!(hinge_bones[0].name, "base");
        assert_eq!(hinge_bones[1].name, "lid");
        assert_eq!(hinge_bones[1].parent, Some(0));

        let hinge_a = auto_bind(&mesh, 3, hinge_bones.clone(), &opts).unwrap();
        let hinge_b = auto_bind(&mesh, 3, hinge_bones, &opts).unwrap();
        assert_eq!(hinge_a, hinge_b);
        assert_eq!(hinge_a.definition.weights.len(), mesh.vertices.len());
        assert!(
            hinge_a
                .bone_summaries
                .iter()
                .all(|s| s.influenced_vertices > 0 && s.max_weight > 0.01)
        );

        let frame =
            frame_from_translation_euler_deg([1.0, -2.0, 3.0], [15.0, -30.0, 45.0]).unwrap();
        assert_eq!(frame.translation, [1.0, -2.0, 3.0]);
    }

    #[test]
    fn procedural_clips_all_presets_across_all_rigs_deform_and_export_cleanly() {
        let all_presets = [
            (AnimationPreset::IdleBreathe, "idle_breathe"),
            (AnimationPreset::WalkCycle, "walk_cycle"),
            (AnimationPreset::WindSway, "wind_sway"),
            (AnimationPreset::HingeSwing, "hinge_swing"),
            (AnimationPreset::AttackSwing, "attack_swing"),
        ];

        let biped_mesh = subdivided_box([2.0, 1.0, 2.0], 4);
        let spine_mesh = subdivided_box([1.0, 1.0, 4.0], 4);
        let hinge_mesh = subdivided_box([2.0, 1.0, 2.0], 4);
        let opts = AutoSkinOptions::default();

        let rigs = [
            (
                "biped",
                &biped_mesh,
                auto_bind(
                    &biped_mesh,
                    1,
                    preset_bones(&biped_mesh, RigPreset::Biped, None).unwrap(),
                    &opts,
                )
                .unwrap()
                .definition,
            ),
            (
                "spine_chain",
                &spine_mesh,
                auto_bind(
                    &spine_mesh,
                    1,
                    preset_bones(&spine_mesh, RigPreset::SpineChain, Some(4)).unwrap(),
                    &opts,
                )
                .unwrap()
                .definition,
            ),
            (
                "hinge",
                &hinge_mesh,
                auto_bind(
                    &hinge_mesh,
                    1,
                    preset_bones(&hinge_mesh, RigPreset::Hinge, None).unwrap(),
                    &opts,
                )
                .unwrap()
                .definition,
            ),
        ];

        for (rig_label, mesh, base_def) in &rigs {
            let rest = deform(mesh, 1, base_def, &Pose::default()).unwrap();
            for &(preset, expected_name) in &all_presets {
                let clip = procedural_clip(base_def, preset, 1.6, 1.0, None).unwrap();
                assert_eq!(clip.name, expected_name, "rig={rig_label}");
                assert!(
                    (5..=9).contains(&clip.keys.len()),
                    "rig={rig_label} preset={expected_name}"
                );
                assert_eq!(clip.keys.first().unwrap().time, 0.0);
                assert_eq!(clip.keys.last().unwrap().time, 1.6);
                assert!(
                    clip.keys.windows(2).all(|w| w[0].time < w[1].time),
                    "rig={rig_label} preset={expected_name} timestamps not strictly increasing"
                );
                assert_eq!(
                    clip.keys.first().unwrap().pose,
                    clip.keys.last().unwrap().pose,
                    "rig={rig_label} preset={expected_name} must loop seamlessly"
                );

                let mut moved_any = false;
                for key in &clip.keys {
                    let deformed = deform(mesh, 1, base_def, &key.pose).unwrap();
                    assert!(
                        deformed.report.geometry_valid,
                        "rig={rig_label} preset={expected_name} invalid at t={}: {:?}",
                        key.time, deformed.report
                    );
                    if deformed.positions != rest.positions {
                        moved_any = true;
                    }
                }
                assert!(
                    moved_any,
                    "rig={rig_label} preset={expected_name} did not deform mesh"
                );

                let mut def = base_def.clone();
                def.clips.push(clip);
                let bytes = glb(mesh, 1, &def, &game::export::Options::default()).unwrap();
                let summary = verify_skinned_glb(&bytes).unwrap();
                assert_eq!(summary.joint_count, def.bones.len());
                assert_eq!(summary.animation_count, 1);
            }
        }

        // Custom name and error validations.
        let def = &rigs[0].2;
        let custom = procedural_clip(
            def,
            AnimationPreset::IdleBreathe,
            2.0,
            0.5,
            Some("breath_v2"),
        )
        .unwrap();
        assert_eq!(custom.name, "breath_v2");
        assert!(procedural_clip(def, AnimationPreset::IdleBreathe, 0.0, 1.0, None).is_err());
        assert!(procedural_clip(def, AnimationPreset::IdleBreathe, -1.0, 1.0, None).is_err());
        assert!(procedural_clip(def, AnimationPreset::IdleBreathe, 1.0, 0.0, None).is_err());
        assert!(procedural_clip(def, AnimationPreset::IdleBreathe, 1.0, 3.5, None).is_err());
        assert!(procedural_clip(def, AnimationPreset::IdleBreathe, 1.0, f32::NAN, None).is_err());
        assert!(procedural_clip(def, AnimationPreset::IdleBreathe, 1.0, 1.0, Some("")).is_err());
    }

    #[test]
    fn procedural_morph_targets_from_meshes_replace_reject_and_export_glb() {
        let mesh = subdivided_box([1.2, 1.0, 2.0], 4);
        let bones = preset_bones(&mesh, RigPreset::SpineChain, Some(4)).unwrap();
        let mut def = auto_bind(&mesh, 7, bones, &AutoSkinOptions::default())
            .unwrap()
            .definition;

        let all_morphs = [
            (MorphPreset::Inflate, "inflate"),
            (MorphPreset::SquashStretch, "squash_stretch"),
            (MorphPreset::TaperTop, "taper_top"),
            (MorphPreset::BendX, "bend_x"),
            (MorphPreset::TwistZ, "twist_z"),
            (MorphPreset::BulgeCenter, "bulge_center"),
            (MorphPreset::DamageDent, "damage_dent"),
        ];

        for &(preset, name) in &all_morphs {
            let target = procedural_morph_target(&mesh, preset, name, 1.0).unwrap();
            assert!(!target.deltas.is_empty(), "preset={name}");
            let report = add_or_replace_morph_target(&mesh, 7, &mut def, target).unwrap();
            assert!(
                report.geometry_valid,
                "preset={name} failed geometry validation: {report:?}"
            );
        }
        assert_eq!(def.morph_targets.len(), all_morphs.len());

        // Replace an existing target in place without increasing count.
        let stronger_inflate =
            procedural_morph_target(&mesh, MorphPreset::Inflate, "inflate", 0.5).unwrap();
        let report =
            add_or_replace_morph_target(&mesh, 7, &mut def, stronger_inflate.clone()).unwrap();
        assert!(report.geometry_valid);
        assert_eq!(def.morph_targets.len(), all_morphs.len());
        assert_eq!(def.morph_targets[0], stronger_inflate);

        // Build morph target from a deformed copy of `mesh`.
        let all_verts = mesh.vertices.keys().copied().collect();
        let stretched = evaluate_reference(
            &plan(
                &mesh,
                &Operation::Transform {
                    vertices: all_verts,
                    matrix: [[1.05, 0.0, 0.0], [0.0, 1.05, 0.0], [0.0, 0.0, 1.1]],
                    offset: [0.0, 0.0, 0.0],
                },
            )
            .unwrap(),
        )
        .unwrap();
        let from_meshes = morph_target_from_meshes(&mesh, &stretched, "stretched", 1e-5).unwrap();
        assert_eq!(from_meshes.deltas.len(), mesh.vertices.len());
        let from_report = add_or_replace_morph_target(&mesh, 7, &mut def, from_meshes).unwrap();
        assert!(from_report.geometry_valid);
        assert_eq!(def.morph_targets.len(), all_morphs.len() + 1);

        // Identical mesh produces error (empty deltas).
        assert!(morph_target_from_meshes(&mesh, &mesh, "noop", 1e-5).is_err());

        // Invalid collapsing morph target must fail WITHOUT mutating `def`.
        let before = def.morph_targets.clone();
        let collapse_deltas = mesh
            .vertices
            .values()
            .enumerate()
            .map(|(i, p)| MorphDelta {
                vertex: i as u32,
                offset: [-p[0], -p[1], -p[2]],
            })
            .collect();
        let bad_target = MorphTarget {
            name: "collapse_all".into(),
            deltas: collapse_deltas,
        };
        assert!(add_or_replace_morph_target(&mesh, 7, &mut def, bad_target).is_err());
        assert_eq!(def.morph_targets, before);

        // Invalid strength arguments rejected.
        assert!(procedural_morph_target(&mesh, MorphPreset::Inflate, "zero", 0.0).is_err());
        assert!(procedural_morph_target(&mesh, MorphPreset::Inflate, "too_big", 1.5).is_err());

        // Add clip animating morph weights and verify exported GLB targets & weights channel.
        let mut mid_weights = BTreeMap::new();
        mid_weights.insert("inflate".into(), 1.0);
        mid_weights.insert("damage_dent".into(), 0.75);
        def.clips.push(Clip {
            name: "morph_pulse".into(),
            keys: vec![
                PoseKey {
                    time: 0.0,
                    pose: Pose::default(),
                },
                PoseKey {
                    time: 0.5,
                    pose: Pose {
                        local_transforms: vec![],
                        morph_weights: mid_weights,
                    },
                },
                PoseKey {
                    time: 1.0,
                    pose: Pose::default(),
                },
            ],
            events: Vec::new(),
        });

        let bytes = glb(&mesh, 7, &def, &game::export::Options::default()).unwrap();
        let summary = verify_skinned_glb(&bytes).unwrap();
        assert_eq!(summary.animation_count, 1);

        let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        let root: Value = serde_json::from_slice(&bytes[20..20 + json_len]).unwrap();
        let targets = root["meshes"][0]["primitives"][0]["targets"]
            .as_array()
            .unwrap();
        assert_eq!(targets.len(), def.morph_targets.len());
        for t in targets {
            assert!(t["POSITION"].as_u64().is_some());
            assert!(t["NORMAL"].as_u64().is_some());
        }
        assert_eq!(
            root["meshes"][0]["weights"].as_array().unwrap().len(),
            def.morph_targets.len()
        );
        let channels = root["animations"][0]["channels"].as_array().unwrap();
        assert!(
            channels
                .iter()
                .any(|ch| ch["target"]["path"].as_str() == Some("weights")),
            "expected glTF weights animation channel"
        );
    }

    #[test]
    fn skin_matrices_for_pose_identity_at_rest_and_matches_deform_when_posed() {
        let mesh = subdivided_box([1.0, 1.0, 4.0], 4);
        let bones = preset_bones(&mesh, RigPreset::SpineChain, Some(4)).unwrap();
        let def = auto_bind(&mesh, 1, bones, &AutoSkinOptions::default())
            .unwrap()
            .definition;

        let identity = [
            1.0_f32, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ];
        let rest_mats = skin_matrices_for_pose(&def, &Pose::default());
        assert_eq!(rest_mats.len(), def.bones.len());
        for mat in &rest_mats {
            for (actual, expected) in mat.iter().zip(identity) {
                assert!(
                    (*actual - expected).abs() <= 1e-6,
                    "expected identity at rest, got {mat:?}"
                );
            }
        }

        let mut deltas = BTreeMap::new();
        deltas.insert("bone_1".into(), ([0.05, -0.02, 0.0], [10.0, -8.0, 5.0]));
        deltas.insert("bone_2".into(), ([0.0, 0.0, 0.0], [0.0, 14.0, -6.0]));
        let pose = pose_from_bone_deltas(&def, &deltas, BTreeMap::new()).unwrap();

        let mats = skin_matrices_for_pose(&def, &pose);
        let deformed = deform(&mesh, 1, &def, &pose).unwrap();
        assert!(deformed.report.geometry_valid);

        for (vi, (_, rest_pos)) in mesh.vertices.iter().enumerate() {
            let mut blended = [0.0_f64; 3];
            for inf in &def.weights[vi] {
                let m = &mats[inf.bone as usize];
                let p = rest_pos.map(f64::from);
                let tx = f64::from(m[0]) * p[0]
                    + f64::from(m[4]) * p[1]
                    + f64::from(m[8]) * p[2]
                    + f64::from(m[12]);
                let ty = f64::from(m[1]) * p[0]
                    + f64::from(m[5]) * p[1]
                    + f64::from(m[9]) * p[2]
                    + f64::from(m[13]);
                let tz = f64::from(m[2]) * p[0]
                    + f64::from(m[6]) * p[1]
                    + f64::from(m[10]) * p[2]
                    + f64::from(m[14]);
                blended[0] += f64::from(inf.weight) * tx;
                blended[1] += f64::from(inf.weight) * ty;
                blended[2] += f64::from(inf.weight) * tz;
            }
            for (k, &blended_k) in blended.iter().enumerate() {
                assert!(
                    (blended_k - f64::from(deformed.positions[vi][k])).abs() <= 1e-5,
                    "vertex {vi} axis {k}: matrix={blended_k} vs deform={}",
                    deformed.positions[vi][k]
                );
            }
        }
    }

    #[test]
    fn hero_biped_22_bone_rig_clips_morphs_mirror_ragdoll_and_glb_pipeline() {
        use super::super::{
            MirrorWeightsOptions, RagdollOptions, fit_ragdoll_capsules, mirror_skin_weights,
            pair_symmetric_bone,
        };
        use crate::game::{CharacterBaseOptions, CharacterPose, build_character_base};

        let mesh = subdivided_box([1.8, 0.8, 1.8], 4);
        let bones = preset_bones(&mesh, RigPreset::HeroBiped, None).unwrap();
        assert_eq!(bones.len(), 22);

        let expected_hierarchy: [(&str, Option<u32>); 22] = [
            ("root", None),
            ("spine", Some(0)),
            ("chest", Some(1)),
            ("neck", Some(2)),
            ("head", Some(3)),
            ("jaw", Some(4)),
            ("eye_l", Some(4)),
            ("eye_r", Some(4)),
            ("clavicle_l", Some(2)),
            ("arm_l", Some(8)),
            ("forearm_l", Some(9)),
            ("hand_l", Some(10)),
            ("clavicle_r", Some(2)),
            ("arm_r", Some(12)),
            ("forearm_r", Some(13)),
            ("hand_r", Some(14)),
            ("leg_l", Some(0)),
            ("shin_l", Some(16)),
            ("foot_l", Some(17)),
            ("leg_r", Some(0)),
            ("shin_r", Some(19)),
            ("foot_r", Some(20)),
        ];
        for (i, &(name, parent)) in expected_hierarchy.iter().enumerate() {
            assert_eq!(bones[i].name, name, "bone {i} name mismatch");
            assert_eq!(bones[i].parent, parent, "bone {i} ({name}) parent mismatch");
        }

        // Verify all 22 world positions are inside AABB and L/R pairs are symmetric across X = 0.
        let (min, max) = mesh_aabb(&mesh).unwrap();
        let rest_worlds = rest_world_frames(&bones);
        for (i, wf) in rest_worlds.iter().enumerate() {
            for k in 0..3 {
                assert!(
                    wf.translation[k] >= min[k] - 1e-6 && wf.translation[k] <= max[k] + 1e-6,
                    "bone {} coord {} out of AABB: {}",
                    bones[i].name,
                    k,
                    wf.translation[k]
                );
            }
        }
        // Center bones sit at X = 0; jaw & eyes face +Y; foot_l/r sit near min_z + 0.04 * h.
        for &center_idx in &[0usize, 1, 2, 3, 4, 5] {
            assert!(
                rest_worlds[center_idx].translation[0].abs() < 1e-6,
                "center bone {} must lie on X = 0",
                bones[center_idx].name
            );
        }
        assert!(rest_worlds[5].translation[1] > 0.0, "jaw must face +Y");
        assert!(rest_worlds[6].translation[1] > 0.0, "eye_l must face +Y");
        assert!(rest_worlds[7].translation[1] > 0.0, "eye_r must face +Y");
        let h = max[2] - min[2];
        assert!((rest_worlds[18].translation[2] - (min[2] + 0.04 * h)).abs() < 1e-5);
        assert!((rest_worlds[21].translation[2] - (min[2] + 0.04 * h)).abs() < 1e-5);

        let lr_pairs: [(usize, usize); 8] = [
            (6, 7),   // eye_l / eye_r
            (8, 12),  // clavicle_l / clavicle_r
            (9, 13),  // arm_l / arm_r
            (10, 14), // forearm_l / forearm_r
            (11, 15), // hand_l / hand_r
            (16, 19), // leg_l / leg_r
            (17, 20), // shin_l / shin_r
            (18, 21), // foot_l / foot_r
        ];
        for &(li, ri) in &lr_pairs {
            assert_eq!(pair_symmetric_bone(&bones, li), ri);
            assert_eq!(pair_symmetric_bone(&bones, ri), li);
            let pl = rest_worlds[li].translation;
            let pr = rest_worlds[ri].translation;
            assert!(pl[0] > 0.0, "{} should be +X", bones[li].name);
            assert!(pr[0] < 0.0, "{} should be -X", bones[ri].name);
            assert!((pl[0] + pr[0]).abs() < 1e-6);
            assert!((pl[1] - pr[1]).abs() < 1e-6);
            assert!((pl[2] - pr[2]).abs() < 1e-6);
        }

        // Auto-bind + IdleBreathe, WalkCycle, AttackSwing procedural clips.
        let mut def = auto_bind(&mesh, 1, bones, &AutoSkinOptions::default())
            .unwrap()
            .definition;
        let idle = procedural_clip(&def, AnimationPreset::IdleBreathe, 1.6, 1.0, None).unwrap();
        let walk = procedural_clip(&def, AnimationPreset::WalkCycle, 1.2, 1.0, None).unwrap();
        let attack = procedural_clip(&def, AnimationPreset::AttackSwing, 0.9, 1.0, None).unwrap();

        // Confirm extra hero bones (jaw, clavicle_l/r, hand_l/r, foot_l/r) animate cleanly.
        let bone_moved_in_clip = |clip: &Clip, bone_idx: usize| -> bool {
            let rest_rot = def.bones[bone_idx].rest_local.rotation;
            clip.keys
                .iter()
                .any(|k| k.pose.local_transforms[bone_idx].rotation != rest_rot)
        };
        for &idx in &[5usize, 8, 11, 12, 15, 18, 21] {
            assert!(
                bone_moved_in_clip(&idle, idx),
                "idle_breathe should animate {}",
                def.bones[idx].name
            );
            assert!(
                bone_moved_in_clip(&walk, idx),
                "walk_cycle should animate {}",
                def.bones[idx].name
            );
            assert!(
                bone_moved_in_clip(&attack, idx),
                "attack_swing should animate {}",
                def.bones[idx].name
            );
        }

        for clip in [&idle, &walk, &attack] {
            for key in &clip.keys {
                let deformed = deform(&mesh, 1, &def, &key.pose).unwrap();
                assert!(
                    deformed.report.geometry_valid,
                    "HeroBiped clip '{}' invalid at t={}: {:?}",
                    clip.name, key.time, deformed.report
                );
            }
        }
        def.clips.push(idle);
        def.clips.push(walk);
        def.clips.push(attack);

        // Facial morphs (Smile, Shock) via procedural_morph_target_for_skin.
        let smile =
            procedural_morph_target_for_skin(&mesh, Some(&def), MorphPreset::Smile, "smile", 0.9)
                .unwrap();
        let shock =
            procedural_morph_target_for_skin(&mesh, Some(&def), MorphPreset::Shock, "shock", 0.9)
                .unwrap();
        assert!(!smile.deltas.is_empty());
        assert!(!shock.deltas.is_empty());
        assert!(
            add_or_replace_morph_target(&mesh, 1, &mut def, smile)
                .unwrap()
                .geometry_valid
        );
        assert!(
            add_or_replace_morph_target(&mesh, 1, &mut def, shock)
                .unwrap()
                .geometry_valid
        );

        // Mirror skin weights verifies all 8 L/R pairs (= 16 paired bones).
        let (mirrored_def, mirror_report) =
            mirror_skin_weights(&mesh, &def, &MirrorWeightsOptions::default()).unwrap();
        assert_eq!(mirror_report.paired_bones, 16);

        // Ragdoll capsules fit all 22 bones with valid radii, masses, and anatomical limits.
        let ragdoll_opts = RagdollOptions::default();
        let ragdoll = fit_ragdoll_capsules(&mesh, &mirrored_def, &ragdoll_opts).unwrap();
        assert_eq!(ragdoll.capsules.len(), 22);
        assert!(ragdoll.total_mass_kg.is_finite() && ragdoll.total_mass_kg > 0.0);
        for (i, cap) in ragdoll.capsules.iter().enumerate() {
            assert_eq!(cap.bone_index, i);
            assert!(cap.radius.is_finite() && cap.radius >= ragdoll_opts.min_radius);
            assert!(cap.mass_kg.is_finite() && cap.mass_kg >= 0.05);
            if i == 0 {
                assert!(cap.joint_limit.is_none());
            } else {
                let lim = cap.joint_limit.as_ref().unwrap();
                assert!(lim.swing_x_rad > 0.0 && lim.swing_y_rad > 0.0);
            }
        }
        // Jaw and eye limits should be tighter than shoulder/arm.
        let jaw_lim = ragdoll.capsules[5].joint_limit.as_ref().unwrap();
        let eye_lim = ragdoll.capsules[6].joint_limit.as_ref().unwrap();
        let clav_lim = ragdoll.capsules[8].joint_limit.as_ref().unwrap();
        let arm_lim = ragdoll.capsules[9].joint_limit.as_ref().unwrap();
        assert!(jaw_lim.swing_y_rad < arm_lim.swing_y_rad);
        assert!(eye_lim.swing_x_rad < arm_lim.swing_x_rad);
        assert!(clav_lim.swing_x_rad < arm_lim.swing_x_rad);

        // Export & verify skinned GLB.
        let glb_bytes = glb(&mesh, 1, &mirrored_def, &game::export::Options::default()).unwrap();
        let summary = verify_skinned_glb(&glb_bytes).unwrap();
        assert_eq!(summary.joint_count, 22);
        assert_eq!(summary.animation_count, 3);

        // Verify A-pose vs T-pose arm slope detection on real character base meshes.
        let a_char = build_character_base(&CharacterBaseOptions {
            pose: CharacterPose::APose,
            resolution: 18,
            ..CharacterBaseOptions::default()
        })
        .unwrap();
        let t_char = build_character_base(&CharacterBaseOptions {
            pose: CharacterPose::TPose,
            resolution: 18,
            ..CharacterBaseOptions::default()
        })
        .unwrap();
        let a_worlds =
            rest_world_frames(&preset_bones(&a_char.mesh, RigPreset::HeroBiped, None).unwrap());
        let t_worlds =
            rest_world_frames(&preset_bones(&t_char.mesh, RigPreset::HeroBiped, None).unwrap());
        // In A-pose, hand_l sits significantly lower than arm_l; in T-pose, hand_l stays level with arm_l.
        let a_arm_drop = a_worlds[9].translation[2] - a_worlds[11].translation[2];
        let t_arm_drop = (t_worlds[9].translation[2] - t_worlds[11].translation[2]).abs();
        assert!(
            a_arm_drop > 0.15,
            "A-pose arms should slope downward, got drop={a_arm_drop}"
        );
        assert!(
            t_arm_drop < 0.08,
            "T-pose arms should stay horizontal, got |drop|={t_arm_drop}"
        );
    }

    #[test]
    fn locomotion_and_combat_presets_work_on_hero_biped_and_13_bone_biped() {
        use crate::game::{
            CharacterArchetype, CharacterBaseOptions, CharacterPose, build_character_base,
        };

        let presets = [
            (AnimationPreset::RunCycle, "run_cycle", true),
            (AnimationPreset::JumpLand, "jump_land", true),
            (AnimationPreset::CrouchIdle, "crouch_idle", true),
            (AnimationPreset::DodgeRoll, "dodge_roll", true),
            (AnimationPreset::SwordSlash, "sword_slash", true),
            (AnimationPreset::BowDraw, "bow_draw", true),
            (AnimationPreset::HitReact, "hit_react", true),
            (AnimationPreset::DeathCollapse, "death_collapse", false),
        ];

        // Verify exact snake_case serde roundtrip for all 8 new variants.
        for &(preset, expected_name, _) in &presets {
            let encoded = serde_json::to_string(&preset).unwrap();
            assert_eq!(encoded, format!("\"{expected_name}\""));
            let decoded: AnimationPreset = serde_json::from_str(&encoded).unwrap();
            assert_eq!(decoded, preset);
        }

        let character = build_character_base(&CharacterBaseOptions {
            archetype: CharacterArchetype::Heroic,
            pose: CharacterPose::APose,
            height: 1.80,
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

        for (rig_label, base_def) in [("hero_biped_22", &hero_def), ("biped_13", &biped_def)] {
            let mut combined_def = base_def.clone();
            for &(preset, expected_name, is_cyclic) in &presets {
                let clip = procedural_clip(base_def, preset, 1.0, 1.0, None).unwrap();
                assert_eq!(clip.name, expected_name, "rig={rig_label}");
                assert_eq!(clip.keys.len(), 9, "rig={rig_label} preset={expected_name}");
                assert_eq!(clip.keys.first().unwrap().time, 0.0);
                assert_eq!(clip.keys.last().unwrap().time, 1.0);
                assert!(
                    clip.keys.windows(2).all(|w| w[0].time < w[1].time),
                    "rig={rig_label} preset={expected_name} timestamps must strictly increase"
                );

                if is_cyclic {
                    assert_eq!(
                        clip.keys.first().unwrap().pose,
                        clip.keys.last().unwrap().pose,
                        "rig={rig_label} preset={expected_name} must loop seamlessly"
                    );
                } else {
                    assert_ne!(
                        clip.keys.first().unwrap().pose,
                        clip.keys.last().unwrap().pose,
                        "rig={rig_label} preset={expected_name} must end in collapsed pose"
                    );
                    let rest_root_z = base_def.bones[0].rest_local.translation[2];
                    let end_root_z =
                        clip.keys.last().unwrap().pose.local_transforms[0].translation[2];
                    assert!(
                        end_root_z.is_finite()
                            && end_root_z < rest_root_z - 0.3
                            && end_root_z > -0.5,
                        "rig={rig_label} death_collapse end root Z out of range: {end_root_z} (rest={rest_root_z})"
                    );
                }

                // Verify distinct non-trivial bone motion across keyframes.
                let moved_bones = (0..base_def.bones.len())
                    .filter(|&bi| {
                        clip.keys
                            .iter()
                            .any(|k| k.pose.local_transforms[bi] != base_def.bones[bi].rest_local)
                    })
                    .count();
                assert!(
                    moved_bones >= 8,
                    "rig={rig_label} preset={expected_name} moved too few bones: {moved_bones}"
                );

                // On 22-bone HeroBiped, verify hero-specific bones (clavicles, hands, feet, jaw) animate cleanly.
                if base_def.bones.len() == 22 {
                    for &extra_idx in &[5usize, 8, 11, 12, 15, 18, 21] {
                        let extra_moved = clip.keys.iter().any(|k| {
                            k.pose.local_transforms[extra_idx]
                                != base_def.bones[extra_idx].rest_local
                        });
                        assert!(
                            extra_moved,
                            "HeroBiped preset={expected_name} should animate {}",
                            base_def.bones[extra_idx].name
                        );
                    }
                }

                // Validate every keyframe deformation on real character mesh (no collapsed/reversed/intersecting triangles).
                for key in &clip.keys {
                    let deformed = deform(&character.mesh, 1, base_def, &key.pose).unwrap();
                    assert!(
                        deformed.report.geometry_valid,
                        "rig={rig_label} preset={expected_name} invalid geometry at t={}: {:?}",
                        key.time, deformed.report
                    );
                }

                combined_def.clips.push(clip);
            }

            validate(&character.mesh, 1, &combined_def).unwrap();
            let bytes = glb(
                &character.mesh,
                1,
                &combined_def,
                &game::export::Options::default(),
            )
            .unwrap();
            let summary = verify_skinned_glb(&bytes).unwrap();
            assert_eq!(summary.joint_count, base_def.bones.len());
            assert_eq!(summary.animation_count, presets.len());
        }
    }
}
