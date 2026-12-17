//! Automatic skeleton presets, heat-like distance/Laplacian skinning, and pose helpers.
use super::{
    Bone, DFrame, Definition, Influence, MAX_BONES, MAX_INFLUENCES, Pose, bind, sub, valid_name,
    validate_frame, validate_pose, world64,
};
use crate::{ModelError, PolyMesh, assembly::Frame, dot, invalid};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RigPreset {
    Biped,
    SpineChain,
    Hinge,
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

/// Generates a preset bone hierarchy fitted to `source`'s AABB.
pub fn preset_bones(
    source: &PolyMesh,
    preset: RigPreset,
    chain_bones: Option<usize>,
) -> Result<Vec<Bone>, ModelError> {
    let (min, max) = mesh_aabb(source)?;
    let center = std::array::from_fn(|k| 0.5 * (min[k] + max[k]));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::character_skin::{Clip, PoseKey, deform, glb};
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
}
