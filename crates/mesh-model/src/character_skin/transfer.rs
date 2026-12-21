//! Body-to-garment skin weight transfer, rigid bone attachment, L/R symmetry
//! weight & morph mirroring, and quantitative character readiness auditing.
use super::{
    Bone, Clip, Definition, DeformContext, Influence, MAX_INFLUENCES, MorphDelta, MorphTarget,
    Pose, bind, closed, deduplicate_poses, sub, valid_name, validate, validate_and_triangulate,
    validate_definition_with_binding, world64,
};
use crate::fast_hash::VertexLookup;
use crate::{ModelError, PolyMesh, cross, dot, invalid, spatial, triangulate};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Sampling strategy for [`transfer_skin_weights`].
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum WeightTransferMode {
    /// Closest point on the triangulated source surface with barycentric weight interpolation.
    #[default]
    SmoothNearestSurface,
    /// Direct weight copy from the closest source vertex.
    NearestVertex,
}

/// Options controlling [`transfer_skin_weights`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct WeightTransferOptions {
    pub mode: WeightTransferMode,
    pub smooth_iterations: u32,
    pub smooth_factor: f32,
    pub max_influences: usize,
    pub copy_clips: bool,
}

impl Default for WeightTransferOptions {
    fn default() -> Self {
        Self {
            mode: WeightTransferMode::SmoothNearestSurface,
            smooth_iterations: 2,
            smooth_factor: 0.35,
            max_influences: 4,
            copy_clips: true,
        }
    }
}

/// Summary report returned by [`transfer_skin_weights`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct WeightTransferReport {
    pub transferred_vertices: usize,
    pub max_surface_distance: f32,
    pub mean_surface_distance: f32,
    pub mode: WeightTransferMode,
}

/// Options controlling [`mirror_skin_weights`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct MirrorWeightsOptions {
    /// When `true`, copies weights from `+X` to `-X`; when `false`, copies `-X` to `+X`.
    pub source_positive_x: bool,
    /// Vertices with `|x| <= center_tolerance` receive symmetrically averaged L/R weights.
    pub center_tolerance: f32,
    pub max_influences: usize,
}

impl Default for MirrorWeightsOptions {
    fn default() -> Self {
        Self {
            source_positive_x: true,
            center_tolerance: 1e-3,
            max_influences: 4,
        }
    }
}

/// Summary report returned by [`mirror_skin_weights`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct MirrorWeightsReport {
    pub mirrored_vertices: usize,
    pub centerline_vertices: usize,
    pub paired_bones: usize,
    pub max_mirror_match_distance: f32,
}

/// Options controlling [`audit_character`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct CharacterAuditOptions {
    pub ground_tolerance: f32,
    pub clip_sample_steps: usize,
    pub max_allowed_stretch: f32,
}

impl Default for CharacterAuditOptions {
    fn default() -> Self {
        Self {
            ground_tolerance: 0.025,
            clip_sample_steps: 4,
            max_allowed_stretch: 2.5,
        }
    }
}

/// Per-clip pose deformation stress metrics sampled by [`audit_character`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PoseStressSample {
    pub clip_name: String,
    pub time_sec: f32,
    pub max_edge_stretch_ratio: f32,
    pub min_edge_compression_ratio: f32,
    pub collapsed_triangles: usize,
    pub valid: bool,
}

/// Quantitative proportion, symmetry, skinning, and animation readiness report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct CharacterAuditReport {
    pub height: f32,
    pub width: f32,
    pub depth: f32,
    pub ground_contact_z: f32,
    pub is_grounded: bool,
    pub width_to_height_ratio: f32,
    pub estimated_head_ratio: Option<f32>,
    pub symmetry_mean_error: f32,
    pub symmetry_max_error: f32,
    pub vertex_count: usize,
    pub triangle_count: usize,
    pub watertight: bool,
    pub has_skin: bool,
    pub bone_count: usize,
    pub morph_count: usize,
    pub clip_count: usize,
    pub max_weight_sum_error: f32,
    pub pose_stress_samples: Vec<PoseStressSample>,
    pub animation_ready: bool,
    pub garment_poke_through_vertices: Option<usize>,
    pub warnings: Vec<String>,
}

// ---------------------------------------------------------------------------
// Deterministic AABB-pruned Point BVH for O(N log M) nearest-vertex queries
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum PointNodeKind {
    Leaf { start: usize, end: usize },
    Branch { left: usize, right: usize },
}

#[derive(Clone, Copy)]
struct PointNode {
    low: [f64; 3],
    high: [f64; 3],
    kind: PointNodeKind,
}

impl PointNode {
    #[inline]
    fn dist_sq(&self, p: [f64; 3]) -> f64 {
        let mut sum = 0.0;
        for ((&lo, &hi), &coord) in self.low.iter().zip(&self.high).zip(&p) {
            let d = (lo - coord).max(0.0).max(coord - hi);
            sum += d * d;
        }
        sum
    }
}

struct PointBvh {
    points: Vec<[f64; 3]>,
    order: Vec<usize>,
    nodes: Vec<PointNode>,
    root: Option<usize>,
}

impl PointBvh {
    const LEAF_SIZE: usize = 16;

    fn new(points: Vec<[f64; 3]>) -> Self {
        let mut order: Vec<usize> = (0..points.len()).collect();
        let mut nodes = Vec::with_capacity(points.len() / 4 + 1);
        let root = if order.is_empty() {
            None
        } else {
            let len = order.len();
            Some(Self::build(&points, &mut order, &mut nodes, 0, len))
        };
        Self {
            points,
            order,
            nodes,
            root,
        }
    }

    fn build(
        points: &[[f64; 3]],
        order: &mut [usize],
        nodes: &mut Vec<PointNode>,
        start: usize,
        end: usize,
    ) -> usize {
        let mut low = [f64::INFINITY; 3];
        let mut high = [f64::NEG_INFINITY; 3];
        for &idx in &order[start..end] {
            let p = points[idx];
            for k in 0..3 {
                low[k] = low[k].min(p[k]);
                high[k] = high[k].max(p[k]);
            }
        }
        let count = end - start;
        if count <= Self::LEAF_SIZE {
            let id = nodes.len();
            nodes.push(PointNode {
                low,
                high,
                kind: PointNodeKind::Leaf { start, end },
            });
            return id;
        }

        let extents = [high[0] - low[0], high[1] - low[1], high[2] - low[2]];
        let mut axis = 0usize;
        if extents[1] > extents[axis] {
            axis = 1;
        }
        if extents[2] > extents[axis] {
            axis = 2;
        }
        let mid_rel = count / 2;
        order[start..end].select_nth_unstable_by(mid_rel, |&a, &b| {
            points[a][axis]
                .total_cmp(&points[b][axis])
                .then_with(|| a.cmp(&b))
        });
        let mid = start + mid_rel;

        let id = nodes.len();
        nodes.push(PointNode {
            low,
            high,
            kind: PointNodeKind::Leaf { start, end },
        });
        let left = Self::build(points, order, nodes, start, mid);
        let right = Self::build(points, order, nodes, mid, end);
        nodes[id].kind = PointNodeKind::Branch { left, right };
        id
    }

    fn nearest(&self, query: [f64; 3]) -> Option<(usize, f64)> {
        let root = self.root?;
        let mut best_idx = usize::MAX;
        let mut best_d2 = f64::INFINITY;
        let mut inline = [(0usize, 0.0f64); 64];
        let mut inline_len = 1usize;
        inline[0] = (root, self.nodes[root].dist_sq(query));
        let mut overflow: Vec<(usize, f64)> = Vec::new();

        while let Some((node_idx, box_d2)) = if let Some(item) = overflow.pop() {
            Some(item)
        } else if inline_len > 0 {
            inline_len -= 1;
            Some(inline[inline_len])
        } else {
            None
        } {
            if box_d2 > best_d2 {
                continue;
            }
            match self.nodes[node_idx].kind {
                PointNodeKind::Leaf { start, end } => {
                    for &orig_idx in &self.order[start..end] {
                        let d = sub(self.points[orig_idx], query);
                        let d2 = dot(d, d);
                        if d2 < best_d2 || (d2 == best_d2 && orig_idx < best_idx) {
                            best_d2 = d2;
                            best_idx = orig_idx;
                        }
                    }
                }
                PointNodeKind::Branch { left, right } => {
                    let ld = self.nodes[left].dist_sq(query);
                    let rd = self.nodes[right].dist_sq(query);
                    let mut push = |item: (usize, f64)| {
                        if inline_len < inline.len() {
                            inline[inline_len] = item;
                            inline_len += 1;
                        } else {
                            overflow.push(item);
                        }
                    };
                    if ld <= rd {
                        if rd <= best_d2 {
                            push((right, rd));
                        }
                        if ld <= best_d2 {
                            push((left, ld));
                        }
                    } else {
                        if ld <= best_d2 {
                            push((left, ld));
                        }
                        if rd <= best_d2 {
                            push((right, rd));
                        }
                    }
                }
            }
        }

        (best_idx != usize::MAX).then_some((best_idx, best_d2.sqrt()))
    }
}

// ---------------------------------------------------------------------------
// Internal Weight & Geometry Helpers
// ---------------------------------------------------------------------------

#[inline]
fn add_bone_weight(accum: &mut Vec<(u32, f64)>, bone: u32, weight: f64) {
    for entry in accum.iter_mut() {
        if entry.0 == bone {
            entry.1 += weight;
            return;
        }
    }
    accum.push((bone, weight));
}

fn prune_and_normalize_scratch(
    accum: &mut Vec<(u32, f64)>,
    max_influences: usize,
    fallback_bone: u32,
) -> Vec<Influence> {
    accum.retain(|&(_, w)| w.is_finite() && w > 0.0);
    accum.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    accum.truncate(max_influences.clamp(1, MAX_INFLUENCES));

    let total: f64 = accum.iter().map(|&(_, w)| w).sum();
    if accum.is_empty() || !total.is_finite() || total <= 0.0 {
        return vec![Influence {
            bone: fallback_bone,
            weight: 1.0,
        }];
    }

    let mut out: Vec<Influence> = accum
        .iter()
        .filter_map(|&(bone, w)| {
            let wf = (w / total) as f32;
            (wf.is_finite() && wf > 0.0).then_some(Influence { bone, weight: wf })
        })
        .collect();

    if out.is_empty() {
        out.push(Influence {
            bone: accum[0].0,
            weight: 1.0,
        });
    } else {
        let sum: f64 = out.iter().map(|inf| f64::from(inf.weight)).sum();
        if (sum - 1.0).abs() > 5e-7 && sum > 0.0 {
            for inf in &mut out {
                inf.weight = (f64::from(inf.weight) / sum) as f32;
            }
        }
        out.sort_by_key(|inf| inf.bone);
    }

    out
}

fn barycentric_weights(p: [[f64; 3]; 3], point: [f64; 3]) -> [f64; 3] {
    let a = sub(p[1], p[0]);
    let b = sub(p[2], p[0]);
    let q = sub(point, p[0]);
    let aa = dot(a, a);
    let ab = dot(a, b);
    let bb = dot(b, b);
    let den = aa * bb - ab * ab;
    if den > 1e-24 && den.is_finite() {
        let v = (bb * dot(q, a) - ab * dot(q, b)) / den;
        let w = (aa * dot(q, b) - ab * dot(q, a)) / den;
        let u = 1.0 - v - w;
        if u.is_finite() && v.is_finite() && w.is_finite() {
            let cu = u.clamp(0.0, 1.0);
            let cv = v.clamp(0.0, 1.0);
            let cw = w.clamp(0.0, 1.0);
            let sum = cu + cv + cw;
            if sum > 1e-12 {
                return [cu / sum, cv / sum, cw / sum];
            }
        }
    }
    let mut best_k = 0usize;
    let mut best_d2 = f64::INFINITY;
    for (k, &corner) in p.iter().enumerate() {
        let d = sub(corner, point);
        let d2 = dot(d, d);
        if d2 < best_d2 {
            best_d2 = d2;
            best_k = k;
        }
    }
    let mut bary = [0.0; 3];
    bary[best_k] = 1.0;
    bary
}

fn vertex_adjacency(mesh: &PolyMesh) -> Vec<Vec<usize>> {
    let v_count = mesh.vertices.len();
    let vert_index = VertexLookup::from_vertices(&mesh.vertices);
    let mut adj = vec![Vec::new(); v_count];
    for edge in mesh.edges.values() {
        if let (Some(a), Some(b)) = (
            vert_index.get(edge.vertices[0]),
            vert_index.get(edge.vertices[1]),
        ) && a != b
        {
            adj[a as usize].push(b as usize);
            adj[b as usize].push(a as usize);
        }
    }
    for list in &mut adj {
        list.sort_unstable();
        list.dedup();
    }
    adj
}

fn mesh_bounds_f64(mesh: &PolyMesh) -> Result<([f64; 3], [f64; 3]), ModelError> {
    if mesh.vertices.is_empty() {
        return Err(invalid("character operation requires a non-empty mesh"));
    }
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for pos in mesh.vertices.values() {
        for (k, &coord) in pos.iter().enumerate() {
            let v = f64::from(coord);
            if !v.is_finite() {
                return Err(invalid("mesh coordinates must be finite"));
            }
            min[k] = min[k].min(v);
            max[k] = max[k].max(v);
        }
    }
    Ok((min, max))
}

fn unit_vec(v: [f64; 3]) -> [f64; 3] {
    let len = dot(v, v).sqrt();
    if len > 1e-18 && len.is_finite() {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        [0.0, 0.0, 0.0]
    }
}

fn angle_between(a: [f64; 3], b: [f64; 3]) -> f64 {
    let la = dot(a, a).sqrt();
    let lb = dot(b, b).sqrt();
    if la <= 1e-18 || lb <= 1e-18 {
        return 0.0;
    }
    (dot(a, b) / (la * lb)).clamp(-1.0, 1.0).acos()
}

fn count_garment_poke_through(
    garment_points: &[[f64; 3]],
    body: &PolyMesh,
) -> Result<usize, ModelError> {
    let body_index = spatial::SpatialIndex::new(body)?;
    let body_tri = triangulate(body)?;
    let v_count = body_tri.mesh.positions.len();
    let t_count = body_tri.mesh.triangles.len();

    let mut tri_normals = Vec::with_capacity(t_count);
    let mut vert_normals = vec![[0.0_f64; 3]; v_count];
    let mut edge_normals: BTreeMap<[u32; 2], [f64; 3]> = BTreeMap::new();

    for tri in &body_tri.mesh.triangles {
        let p = tri.map(|idx| body_tri.mesh.positions[idx as usize].map(f64::from));
        let n = unit_vec(cross(sub(p[1], p[0]), sub(p[2], p[0])));
        tri_normals.push(n);

        let angles = [
            angle_between(sub(p[1], p[0]), sub(p[2], p[0])),
            angle_between(sub(p[2], p[1]), sub(p[0], p[1])),
            angle_between(sub(p[0], p[2]), sub(p[1], p[2])),
        ];
        for (local_i, &vi) in tri.iter().enumerate() {
            let dst = &mut vert_normals[vi as usize];
            dst[0] += angles[local_i] * n[0];
            dst[1] += angles[local_i] * n[1];
            dst[2] += angles[local_i] * n[2];
        }
        for e in 0..3 {
            let a = tri[e];
            let b = tri[(e + 1) % 3];
            let edge_key = [a.min(b), a.max(b)];
            let entry = edge_normals.entry(edge_key).or_insert([0.0; 3]);
            entry[0] += n[0];
            entry[1] += n[1];
            entry[2] += n[2];
        }
    }
    for vn in &mut vert_normals {
        *vn = unit_vec(*vn);
    }
    for en in edge_normals.values_mut() {
        *en = unit_vec(*en);
    }

    let hits = body_index.nearest_batch(garment_points)?;
    let mut poke_through = 0usize;
    const BARY_EPS: f64 = 1e-6;
    const INSIDE_TOL: f64 = 1e-4;

    for (&pt, hit_opt) in garment_points.iter().zip(hits) {
        let Some(hit) = hit_opt else {
            continue;
        };
        if hit.distance <= INSIDE_TOL {
            continue;
        }
        let tri = body_tri.mesh.triangles[hit.triangle];
        let p = tri.map(|idx| body_tri.mesh.positions[idx as usize].map(f64::from));
        let bary = barycentric_weights(p, hit.point);

        let pseudo_normal = if bary[1] <= BARY_EPS && bary[2] <= BARY_EPS {
            vert_normals[tri[0] as usize]
        } else if bary[0] <= BARY_EPS && bary[2] <= BARY_EPS {
            vert_normals[tri[1] as usize]
        } else if bary[0] <= BARY_EPS && bary[1] <= BARY_EPS {
            vert_normals[tri[2] as usize]
        } else if bary[2] <= BARY_EPS {
            let k = [tri[0].min(tri[1]), tri[0].max(tri[1])];
            edge_normals
                .get(&k)
                .copied()
                .unwrap_or(tri_normals[hit.triangle])
        } else if bary[0] <= BARY_EPS {
            let k = [tri[1].min(tri[2]), tri[1].max(tri[2])];
            edge_normals
                .get(&k)
                .copied()
                .unwrap_or(tri_normals[hit.triangle])
        } else if bary[1] <= BARY_EPS {
            let k = [tri[2].min(tri[0]), tri[2].max(tri[0])];
            edge_normals
                .get(&k)
                .copied()
                .unwrap_or(tri_normals[hit.triangle])
        } else {
            tri_normals[hit.triangle]
        };

        let delta = sub(pt, hit.point);
        if dot(delta, pseudo_normal) < -INSIDE_TOL {
            poke_through += 1;
        }
    }

    Ok(poke_through)
}

// ---------------------------------------------------------------------------
// 1. Body -> Garment Skin Weight Transfer
// ---------------------------------------------------------------------------

/// Transfers normalized skin weights from a rigged `source_mesh` (e.g. character body)
/// onto a `target_mesh` (e.g. fitted garment or layered cloth), with optional deterministic
/// Laplacian smoothing across `target_mesh`'s edge graph.
pub fn transfer_skin_weights(
    source_mesh: &PolyMesh,
    source_skin: &Definition,
    target_mesh: &PolyMesh,
    rest_revision: u64,
    options: &WeightTransferOptions,
) -> Result<(Definition, WeightTransferReport), ModelError> {
    spatial::with_intersection_audit_reuse(|| {
        transfer_skin_weights_inner(
            source_mesh,
            source_skin,
            target_mesh,
            rest_revision,
            options,
        )
    })
}

fn transfer_skin_weights_inner(
    source_mesh: &PolyMesh,
    source_skin: &Definition,
    target_mesh: &PolyMesh,
    rest_revision: u64,
    options: &WeightTransferOptions,
) -> Result<(Definition, WeightTransferReport), ModelError> {
    if options.smooth_iterations > 16 {
        return Err(invalid(
            "transfer_skin_weights smooth_iterations must be in 0..=16",
        ));
    }
    if !options.smooth_factor.is_finite() || !(0.0..=1.0).contains(&options.smooth_factor) {
        return Err(invalid(
            "transfer_skin_weights smooth_factor must be finite in 0.0..=1.0",
        ));
    }
    if !(1..=MAX_INFLUENCES).contains(&options.max_influences) {
        return Err(invalid(
            "transfer_skin_weights max_influences must be in 1..=4",
        ));
    }

    let (_, source_tri) = validate_and_triangulate(
        source_mesh,
        source_skin.binding.source_revision,
        source_skin,
    )?;
    mesh_bounds_f64(target_mesh)?;

    let target_points: Vec<[f64; 3]> = target_mesh
        .vertices
        .values()
        .map(|p| p.map(f64::from))
        .collect();
    let v_count = target_points.len();
    let threads = spatial::cached_parallelism();
    let max_influences = options.max_influences;
    let mut weights: Vec<Vec<Influence>> = vec![Vec::new(); v_count];
    let mut distances: Vec<f64> = vec![0.0_f64; v_count];

    match options.mode {
        WeightTransferMode::SmoothNearestSurface => {
            let index = spatial::SpatialIndex::new(source_mesh)?;
            let process_chunk = |pts: &[[f64; 3]],
                                 out_w: &mut [Vec<Influence>],
                                 out_d: &mut [f64]|
             -> Result<(), ModelError> {
                let mut accum: Vec<(u32, f64)> = Vec::with_capacity(12);
                for ((&pt, w_dst), d_dst) in pts.iter().zip(out_w.iter_mut()).zip(out_d.iter_mut())
                {
                    let hit = index
                        .nearest(pt)?
                        .ok_or_else(|| invalid("transfer source mesh contains no triangles"))?;
                    *d_dst = hit.distance;

                    let tri = source_tri.mesh.triangles[hit.triangle];
                    let corners =
                        tri.map(|idx| source_tri.mesh.positions[idx as usize].map(f64::from));
                    let bary = barycentric_weights(corners, hit.point);

                    accum.clear();
                    for (k, &bw) in bary.iter().enumerate() {
                        if bw <= 0.0 {
                            continue;
                        }
                        for inf in &source_skin.weights[tri[k] as usize] {
                            add_bone_weight(&mut accum, inf.bone, bw * f64::from(inf.weight));
                        }
                    }
                    let fallback = source_skin.weights[tri[0] as usize]
                        .first()
                        .map_or(0, |inf| inf.bone);
                    *w_dst = prune_and_normalize_scratch(&mut accum, max_influences, fallback);
                }
                Ok(())
            };

            if v_count < 64 || threads < 2 {
                process_chunk(&target_points, &mut weights, &mut distances)?;
            } else {
                let worker_count = threads.min(v_count.div_ceil(32)).max(1);
                let chunk_size = v_count.div_ceil(worker_count);
                let results: Vec<Result<(), ModelError>> = std::thread::scope(|scope| {
                    let mut handles = Vec::with_capacity(worker_count);
                    for ((pts, out_w), out_d) in target_points
                        .chunks(chunk_size)
                        .zip(weights.chunks_mut(chunk_size))
                        .zip(distances.chunks_mut(chunk_size))
                    {
                        handles.push(scope.spawn(move || process_chunk(pts, out_w, out_d)));
                    }
                    handles
                        .into_iter()
                        .map(|h| h.join().expect("transfer_skin_weights worker panicked"))
                        .collect()
                });
                for res in results {
                    res?;
                }
            }
        }
        WeightTransferMode::NearestVertex => {
            let source_points: Vec<[f64; 3]> = source_mesh
                .vertices
                .values()
                .map(|p| p.map(f64::from))
                .collect();
            let bvh = PointBvh::new(source_points);
            let process_chunk = |pts: &[[f64; 3]],
                                 out_w: &mut [Vec<Influence>],
                                 out_d: &mut [f64]|
             -> Result<(), ModelError> {
                let mut accum: Vec<(u32, f64)> = Vec::with_capacity(MAX_INFLUENCES);
                for ((&pt, w_dst), d_dst) in pts.iter().zip(out_w.iter_mut()).zip(out_d.iter_mut())
                {
                    let (src_vi, dist) = bvh
                        .nearest(pt)
                        .ok_or_else(|| invalid("transfer source mesh contains no vertices"))?;
                    *d_dst = dist;

                    accum.clear();
                    for inf in &source_skin.weights[src_vi] {
                        add_bone_weight(&mut accum, inf.bone, f64::from(inf.weight));
                    }
                    let fallback = source_skin.weights[src_vi]
                        .first()
                        .map_or(0, |inf| inf.bone);
                    *w_dst = prune_and_normalize_scratch(&mut accum, max_influences, fallback);
                }
                Ok(())
            };

            if v_count < 64 || threads < 2 {
                process_chunk(&target_points, &mut weights, &mut distances)?;
            } else {
                let worker_count = threads.min(v_count.div_ceil(32)).max(1);
                let chunk_size = v_count.div_ceil(worker_count);
                let results: Vec<Result<(), ModelError>> = std::thread::scope(|scope| {
                    let mut handles = Vec::with_capacity(worker_count);
                    for ((pts, out_w), out_d) in target_points
                        .chunks(chunk_size)
                        .zip(weights.chunks_mut(chunk_size))
                        .zip(distances.chunks_mut(chunk_size))
                    {
                        handles.push(scope.spawn(move || process_chunk(pts, out_w, out_d)));
                    }
                    handles
                        .into_iter()
                        .map(|h| h.join().expect("transfer_skin_weights worker panicked"))
                        .collect()
                });
                for res in results {
                    res?;
                }
            }
        }
    }

    let mut max_dist = 0.0_f64;
    let mut sum_dist = 0.0_f64;
    for &dist in &distances {
        max_dist = max_dist.max(dist);
        sum_dist += dist;
    }

    if options.smooth_iterations > 0 && options.smooth_factor > 0.0 {
        let neighbors = vertex_adjacency(target_mesh);
        let factor = f64::from(options.smooth_factor);
        let keep = 1.0 - factor;
        let mut cur = weights;
        let mut next = vec![Vec::new(); v_count];

        for _ in 0..options.smooth_iterations {
            if v_count < 256 || threads < 2 {
                let mut accum: Vec<(u32, f64)> = Vec::with_capacity(16);
                for (v, dst) in next.iter_mut().enumerate() {
                    if neighbors[v].is_empty() {
                        dst.clone_from(&cur[v]);
                        continue;
                    }
                    let inv_deg = factor / (neighbors[v].len() as f64);
                    accum.clear();
                    for inf in &cur[v] {
                        add_bone_weight(&mut accum, inf.bone, keep * f64::from(inf.weight));
                    }
                    for &n in &neighbors[v] {
                        for inf in &cur[n] {
                            add_bone_weight(&mut accum, inf.bone, inv_deg * f64::from(inf.weight));
                        }
                    }
                    let fallback = cur[v].first().map_or(0, |inf| inf.bone);
                    *dst = prune_and_normalize_scratch(&mut accum, max_influences, fallback);
                }
            } else {
                let worker_count = threads.min(v_count.div_ceil(128)).max(1);
                let chunk_size = v_count.div_ceil(worker_count);
                let cur_ref = &cur;
                let neighbors_ref = &neighbors;
                std::thread::scope(|scope| {
                    let mut handles = Vec::with_capacity(worker_count);
                    for (ci, next_chunk) in next.chunks_mut(chunk_size).enumerate() {
                        let start_v = ci * chunk_size;
                        handles.push(scope.spawn(move || {
                            let mut accum: Vec<(u32, f64)> = Vec::with_capacity(16);
                            for (offset, dst) in next_chunk.iter_mut().enumerate() {
                                let v = start_v + offset;
                                if neighbors_ref[v].is_empty() {
                                    dst.clone_from(&cur_ref[v]);
                                    continue;
                                }
                                let inv_deg = factor / (neighbors_ref[v].len() as f64);
                                accum.clear();
                                for inf in &cur_ref[v] {
                                    add_bone_weight(
                                        &mut accum,
                                        inf.bone,
                                        keep * f64::from(inf.weight),
                                    );
                                }
                                for &n in &neighbors_ref[v] {
                                    for inf in &cur_ref[n] {
                                        add_bone_weight(
                                            &mut accum,
                                            inf.bone,
                                            inv_deg * f64::from(inf.weight),
                                        );
                                    }
                                }
                                let fallback = cur_ref[v].first().map_or(0, |inf| inf.bone);
                                *dst = prune_and_normalize_scratch(
                                    &mut accum,
                                    max_influences,
                                    fallback,
                                );
                            }
                        }));
                    }
                    for h in handles {
                        h.join().expect("weight smoothing worker panicked");
                    }
                });
            }
            std::mem::swap(&mut cur, &mut next);
        }
        weights = cur;
    }

    let mut def = bind(
        target_mesh,
        rest_revision,
        source_skin.bones.clone(),
        weights,
    )?;
    if options.copy_clips && !source_skin.clips.is_empty() {
        let copied_clips: Vec<Clip> = source_skin
            .clips
            .iter()
            .map(|clip| {
                let mut cloned = clip.clone();
                // Strip source-mesh morph weights because target_mesh does not inherit morph targets.
                for key in &mut cloned.keys {
                    key.pose.morph_weights.clear();
                }
                cloned
            })
            .collect();
        def.clips = copied_clips;
        validate_definition_with_binding(&def.binding, &def)?;
    }

    let mean_dist = if v_count > 0 {
        sum_dist / (v_count as f64)
    } else {
        0.0
    };
    let report = WeightTransferReport {
        transferred_vertices: v_count,
        max_surface_distance: max_dist as f32,
        mean_surface_distance: mean_dist as f32,
        mode: options.mode,
    };
    Ok((def, report))
}

// ---------------------------------------------------------------------------
// 2. Rigid Armor / Helmet / Prop Bone Attachment
// ---------------------------------------------------------------------------

/// Binds 100% of `target_mesh` vertices exclusively (`weight = 1.0`) to `bone_index`,
/// guaranteeing strictly rigid motion without bending under animation.
pub fn attach_rigid_to_bone(
    target_mesh: &PolyMesh,
    bones: &[Bone],
    bone_index: usize,
    rest_revision: u64,
) -> Result<Definition, ModelError> {
    if bones.is_empty() || bone_index >= bones.len() {
        return Err(invalid(format!(
            "attach_rigid_to_bone bone_index {bone_index} out of bounds (bone_count={})",
            bones.len()
        )));
    }
    let bone_u32 = u32::try_from(bone_index)
        .map_err(|_| invalid("attach_rigid_to_bone bone_index exceeds u32"))?;
    let weights = vec![
        vec![Influence {
            bone: bone_u32,
            weight: 1.0,
        }];
        target_mesh.vertices.len()
    ];
    bind(target_mesh, rest_revision, bones.to_vec(), weights)
}

/// Resolves `bone_name` in `bones` and rigidly binds 100% of `target_mesh` vertices to it.
pub fn attach_rigid_to_bone_by_name(
    target_mesh: &PolyMesh,
    bones: &[Bone],
    bone_name: &str,
    rest_revision: u64,
) -> Result<Definition, ModelError> {
    let bone_index = bones
        .iter()
        .position(|b| b.name == bone_name)
        .ok_or_else(|| {
            invalid(format!(
                "attach_rigid_to_bone_by_name: unknown bone '{bone_name}'"
            ))
        })?;
    attach_rigid_to_bone(target_mesh, bones, bone_index, rest_revision)
}

// ---------------------------------------------------------------------------
// 3. Symmetry Weight & Morph Target Mirroring
// ---------------------------------------------------------------------------

fn symmetric_bone_candidates(name: &str) -> Vec<String> {
    const SUFFIX_PAIRS: &[(&str, &str)] = &[
        ("_l", "_r"),
        ("_L", "_R"),
        (".L", ".R"),
        (".l", ".r"),
        ("-l", "-r"),
        ("-L", "-R"),
        ("_left", "_right"),
        ("_Left", "_Right"),
        ("_LEFT", "_RIGHT"),
        (".left", ".right"),
        (".Left", ".Right"),
        (".LEFT", ".RIGHT"),
        ("-left", "-right"),
        ("-Left", "-Right"),
        ("-LEFT", "-RIGHT"),
    ];
    const PREFIX_PAIRS: &[(&str, &str)] = &[
        ("left_", "right_"),
        ("Left_", "Right_"),
        ("LEFT_", "RIGHT_"),
        ("L_", "R_"),
        ("l_", "r_"),
        ("left.", "right."),
        ("Left.", "Right."),
        ("L.", "R."),
        ("left-", "right-"),
        ("Left-", "Right-"),
        ("L-", "R-"),
    ];

    let mut out = Vec::new();
    for &(a, b) in SUFFIX_PAIRS {
        if let Some(stem) = name.strip_suffix(a) {
            out.push(format!("{stem}{b}"));
        } else if let Some(stem) = name.strip_suffix(b) {
            out.push(format!("{stem}{a}"));
        }
    }
    for &(a, b) in PREFIX_PAIRS {
        if let Some(rest) = name.strip_prefix(a) {
            out.push(format!("{b}{rest}"));
        } else if let Some(rest) = name.strip_prefix(b) {
            out.push(format!("{a}{rest}"));
        }
    }
    if let Some(rest) = name.strip_prefix("Left")
        && rest.starts_with(|c: char| c.is_ascii_uppercase())
    {
        out.push(format!("Right{rest}"));
    } else if let Some(rest) = name.strip_prefix("Right")
        && rest.starts_with(|c: char| c.is_ascii_uppercase())
    {
        out.push(format!("Left{rest}"));
    }
    out
}

/// Maps `bone_index` to its symmetric L/R partner in `bones` if one exists
/// (`*_l` <-> `*_r`, `*.L` <-> `*.R`, `*_left` <-> `*_right`, `left_*` <-> `right_*`,
/// `L_*` <-> `R_*`); unpaired center bones map to themselves.
pub fn pair_symmetric_bone(bones: &[Bone], bone_index: usize) -> usize {
    let Some(bone) = bones.get(bone_index) else {
        return bone_index;
    };
    for candidate in symmetric_bone_candidates(&bone.name) {
        if let Some(idx) = bones
            .iter()
            .position(|other| other.name == candidate)
            .filter(|&idx| idx != bone_index)
        {
            return idx;
        }
    }
    bone_index
}

/// Mirrors skin weights across the `X = 0` symmetry plane, swapping paired L/R bones
/// and symmetrically averaging centerline vertices within `options.center_tolerance`.
pub fn mirror_skin_weights(
    mesh: &PolyMesh,
    skin: &Definition,
    options: &MirrorWeightsOptions,
) -> Result<(Definition, MirrorWeightsReport), ModelError> {
    if !options.center_tolerance.is_finite() || options.center_tolerance < 0.0 {
        return Err(invalid(
            "mirror_skin_weights center_tolerance must be finite and nonnegative",
        ));
    }
    if !(1..=MAX_INFLUENCES).contains(&options.max_influences) {
        return Err(invalid(
            "mirror_skin_weights max_influences must be in 1..=4",
        ));
    }

    validate(mesh, skin.binding.source_revision, skin)?;

    let bone_pair: Vec<usize> = (0..skin.bones.len())
        .map(|i| pair_symmetric_bone(&skin.bones, i))
        .collect();
    let paired_bones = bone_pair
        .iter()
        .enumerate()
        .filter(|&(i, &partner)| partner != i)
        .count();

    let points: Vec<[f64; 3]> = mesh.vertices.values().map(|p| p.map(f64::from)).collect();
    let bvh = PointBvh::new(points.clone());

    let tol = f64::from(options.center_tolerance);
    let mut new_weights = Vec::with_capacity(points.len());
    let mut mirrored_vertices = 0usize;
    let mut centerline_vertices = 0usize;
    let mut max_match_dist = 0.0_f64;
    let mut accum: Vec<(u32, f64)> = Vec::with_capacity(MAX_INFLUENCES * 2);

    for (vi, &p) in points.iter().enumerate() {
        let fallback = skin.weights[vi].first().map_or(0, |inf| inf.bone);
        if p[0].abs() <= tol {
            centerline_vertices += 1;
            accum.clear();
            for inf in &skin.weights[vi] {
                let half = 0.5 * f64::from(inf.weight);
                add_bone_weight(&mut accum, inf.bone, half);
                let partner = bone_pair[inf.bone as usize] as u32;
                add_bone_weight(&mut accum, partner, half);
            }
            new_weights.push(prune_and_normalize_scratch(
                &mut accum,
                options.max_influences,
                fallback,
            ));
            continue;
        }

        let is_source = if options.source_positive_x {
            p[0] > tol
        } else {
            p[0] < -tol
        };
        if is_source {
            accum.clear();
            for inf in &skin.weights[vi] {
                add_bone_weight(&mut accum, inf.bone, f64::from(inf.weight));
            }
            new_weights.push(prune_and_normalize_scratch(
                &mut accum,
                options.max_influences,
                fallback,
            ));
        } else {
            mirrored_vertices += 1;
            let mirror_query = [-p[0], p[1], p[2]];
            let (src_vi, dist) = bvh
                .nearest(mirror_query)
                .ok_or_else(|| invalid("mirror_skin_weights requires a non-empty mesh"))?;
            max_match_dist = max_match_dist.max(dist);

            accum.clear();
            for inf in &skin.weights[src_vi] {
                let mapped = bone_pair[inf.bone as usize] as u32;
                add_bone_weight(&mut accum, mapped, f64::from(inf.weight));
            }
            let src_fallback = bone_pair[skin.weights[src_vi]
                .first()
                .map_or(0, |inf| inf.bone as usize)] as u32;
            new_weights.push(prune_and_normalize_scratch(
                &mut accum,
                options.max_influences,
                src_fallback,
            ));
        }
    }

    let mut out = skin.clone();
    out.weights = new_weights;
    validate_definition_with_binding(&skin.binding, &out)?;

    Ok((
        out,
        MirrorWeightsReport {
            mirrored_vertices,
            centerline_vertices,
            paired_bones,
            max_mirror_match_distance: max_match_dist as f32,
        },
    ))
}

/// Mirrors a sparse [`MorphTarget`] across the `X = 0` plane (`dx -> -dx`, preserving `dy, dz`),
/// symmetrically averaging centerline vertices (`dx = 0`).
pub fn mirror_morph_target(
    mesh: &PolyMesh,
    target: &MorphTarget,
    out_name: impl Into<String>,
    center_tolerance: f32,
) -> Result<MorphTarget, ModelError> {
    let out_name = out_name.into();
    valid_name(&out_name)?;
    if !center_tolerance.is_finite() || center_tolerance < 0.0 {
        return Err(invalid(
            "mirror_morph_target center_tolerance must be finite and nonnegative",
        ));
    }
    mesh_bounds_f64(mesh)?;

    let v_count = mesh.vertices.len();
    let mut src_deltas = vec![[0.0_f64; 3]; v_count];
    let mut seen = vec![false; v_count];
    for delta in &target.deltas {
        let vi = delta.vertex as usize;
        if vi >= v_count || seen[vi] || delta.offset.iter().any(|x| !x.is_finite() || x.abs() > 1e6)
        {
            return Err(invalid(
                "mirror_morph_target requires unique in-bounds vertex deltas with finite offsets",
            ));
        }
        seen[vi] = true;
        src_deltas[vi] = delta.offset.map(f64::from);
    }

    let positions_f32: Vec<[f32; 3]> = mesh.vertices.values().copied().collect();
    let points: Vec<[f64; 3]> = positions_f32.iter().map(|p| p.map(f64::from)).collect();
    let bvh = PointBvh::new(points.clone());

    let tol = f64::from(center_tolerance);
    let mut deltas = Vec::new();
    for (vi, &p) in points.iter().enumerate() {
        let (src_vi, _) = bvh
            .nearest([-p[0], p[1], p[2]])
            .ok_or_else(|| invalid("mirror_morph_target requires a non-empty mesh"))?;
        let d_mirror = src_deltas[src_vi];
        let raw = if p[0].abs() <= tol {
            let d_self = src_deltas[vi];
            [
                0.0,
                0.5 * (d_self[1] + d_mirror[1]),
                0.5 * (d_self[2] + d_mirror[2]),
            ]
        } else {
            [-d_mirror[0], d_mirror[1], d_mirror[2]]
        };

        let mut offset = [raw[0] as f32, raw[1] as f32, raw[2] as f32];
        for (off, &orig) in offset.iter_mut().zip(&positions_f32[vi]) {
            if !off.is_finite() || off.abs() > 1e6 {
                return Err(invalid(
                    "mirror_morph_target produced non-finite or out-of-range offset",
                ));
            }
            if (f64::from(orig) + f64::from(*off)) as f32 == orig {
                *off = 0.0;
            }
        }
        if offset != [0.0, 0.0, 0.0] {
            let vertex = u32::try_from(vi)
                .map_err(|_| invalid("vertex index exceeds u32 in mirror_morph_target"))?;
            deltas.push(MorphDelta { vertex, offset });
        }
    }

    Ok(MorphTarget {
        name: out_name,
        deltas,
    })
}

// ---------------------------------------------------------------------------
// 5. Quantitative Character Proportions, Symmetry & Animation Stress Audit
// ---------------------------------------------------------------------------

/// Runs a deterministic quantitative audit of character proportions, grounding, X-symmetry,
/// manifold watertightness, skin weights, clip deformation stress, and optional garment
/// poke-through against a `reference_body`.
pub fn audit_character(
    mesh: &PolyMesh,
    skin: Option<&Definition>,
    reference_body: Option<&PolyMesh>,
    options: &CharacterAuditOptions,
) -> Result<CharacterAuditReport, ModelError> {
    spatial::with_intersection_audit_reuse(|| {
        audit_character_inner(mesh, skin, reference_body, options)
    })
}

fn audit_character_inner(
    mesh: &PolyMesh,
    skin: Option<&Definition>,
    reference_body: Option<&PolyMesh>,
    options: &CharacterAuditOptions,
) -> Result<CharacterAuditReport, ModelError> {
    if !options.ground_tolerance.is_finite() || options.ground_tolerance < 0.0 {
        return Err(invalid(
            "audit_character ground_tolerance must be finite and nonnegative",
        ));
    }
    if !options.max_allowed_stretch.is_finite() || options.max_allowed_stretch < 1.0 {
        return Err(invalid(
            "audit_character max_allowed_stretch must be finite and >= 1.0",
        ));
    }

    let (min, max) = mesh_bounds_f64(mesh)?;
    let width = (max[0] - min[0]) as f32;
    let depth = (max[1] - min[1]) as f32;
    let height = (max[2] - min[2]) as f32;
    let ground_contact_z = min[2] as f32;
    let is_grounded = min[2].abs() <= f64::from(options.ground_tolerance);
    let width_to_height_ratio = if f64::from(height) > 1e-6 {
        ((max[0] - min[0]) / (max[2] - min[2])) as f32
    } else {
        0.0
    };

    let mut warnings = Vec::new();
    if !is_grounded {
        warnings.push(format!(
            "character ground_contact_z={ground_contact_z:.4} exceeds ground_tolerance={:.4}",
            options.ground_tolerance
        ));
    }

    let tri = triangulate(mesh)?;
    let vertex_count = mesh.vertices.len();
    let triangle_count = tri.mesh.triangles.len();
    let watertight = closed(&tri.mesh.triangles);
    if !watertight {
        warnings.push("mesh is not watertight (open boundary or non-manifold edges)".into());
    }

    let points: Vec<[f64; 3]> = mesh.vertices.values().map(|p| p.map(f64::from)).collect();
    let bvh = PointBvh::new(points.clone());
    let mut sym_sum = 0.0_f64;
    let mut sym_max = 0.0_f64;
    for &p in &points {
        if let Some((_, dist)) = bvh.nearest([-p[0], p[1], p[2]]) {
            sym_sum += dist;
            sym_max = sym_max.max(dist);
        }
    }
    let symmetry_mean_error = (sym_sum / (vertex_count as f64)) as f32;
    let symmetry_max_error = sym_max as f32;

    let estimated_head_ratio = if let Some(def) = skin
        && let Some(head_idx) = def.bones.iter().position(|b| b.name == "head").or_else(|| {
            def.bones
                .iter()
                .position(|b| b.name.eq_ignore_ascii_case("head"))
        })
        && (max[2] - min[2]) > 1e-6
    {
        let rest_world = world64(def, &Pose::default());
        let head_height = if let Some(neck_idx) =
            def.bones.iter().position(|b| b.name == "neck").or_else(|| {
                def.bones
                    .iter()
                    .position(|b| b.name.eq_ignore_ascii_case("neck"))
            }) {
            (max[2] - rest_world[neck_idx].translation[2]).max(0.0)
        } else {
            (2.0 * (max[2] - rest_world[head_idx].translation[2])).clamp(0.0, max[2] - min[2])
        };
        Some((head_height / (max[2] - min[2])) as f32)
    } else {
        None
    };

    let mut has_skin = false;
    let mut bone_count = 0usize;
    let mut morph_count = 0usize;
    let mut clip_count = 0usize;
    let mut max_weight_sum_error = 0.0_f32;
    let mut pose_stress_samples = Vec::new();
    let mut animation_ready = false;

    if let Some(def) = skin {
        has_skin = true;
        bone_count = def.bones.len();
        morph_count = def.morph_targets.len();
        clip_count = def.clips.len();

        let mut max_w_err = 0.0_f64;
        for w in &def.weights {
            let sum: f64 = w.iter().map(|inf| f64::from(inf.weight)).sum();
            max_w_err = max_w_err.max((sum - 1.0).abs());
        }
        max_weight_sum_error = max_w_err as f32;
        if max_w_err > 1e-4 {
            warnings.push(format!(
                "skin weight normalization error {max_w_err:.6} exceeds 1e-4"
            ));
        }

        match DeformContext::new(mesh, def.binding.source_revision, def) {
            Ok(ctx) => {
                let rest_positions = ctx.rest_positions_f64();
                let triangles = &ctx.triangulation().mesh.triangles;
                let max_stretch_limit = f64::from(options.max_allowed_stretch);
                let min_comp_limit = 1.0 / max_stretch_limit;
                let mut all_samples_valid = true;

                if options.clip_sample_steps > 0 {
                    let mut sample_meta: Vec<(&str, f32)> = Vec::new();
                    let mut sample_poses: Vec<&Pose> = Vec::new();
                    for clip in &def.clips {
                        let duration = clip.keys.last().map_or(0.0_f32, |k| k.time);
                        for step in 0..options.clip_sample_steps {
                            let frac = (step as f64) / (options.clip_sample_steps as f64);
                            let time_sec = (f64::from(duration) * frac) as f32;
                            let key = clip
                                .keys
                                .iter()
                                .rev()
                                .find(|k| k.time <= time_sec)
                                .unwrap_or(&clip.keys[0]);
                            sample_meta.push((clip.name.as_str(), time_sec));
                            sample_poses.push(&key.pose);
                        }
                    }

                    struct StressEval {
                        max_stretch: f64,
                        min_comp: f64,
                        collapsed_edge: bool,
                        collapsed_triangles: usize,
                        geometry_valid: bool,
                    }

                    let (unique_poses, pose_mapping) = deduplicate_poses(&sample_poses);
                    let eval_unique =
                        |pose: &Pose, snapshot: &mut PolyMesh| -> Result<StressEval, String> {
                            match ctx.evaluate_pose_core_with_scratch(def, pose, false, snapshot) {
                                Ok((posed_positions, _, report, _)) => {
                                    let mut max_stretch = 1.0_f64;
                                    let mut min_comp = 1.0_f64;
                                    let mut collapsed_edge = false;

                                    for t in triangles {
                                        for e in 0..3 {
                                            let a = t[e] as usize;
                                            let b = t[(e + 1) % 3] as usize;
                                            let rest_d = sub(rest_positions[a], rest_positions[b]);
                                            let rest_len = dot(rest_d, rest_d).sqrt();
                                            if rest_len <= 1e-18 {
                                                continue;
                                            }
                                            let pa = posed_positions[a].map(f64::from);
                                            let pb = posed_positions[b].map(f64::from);
                                            let posed_d = sub(pa, pb);
                                            let posed_len = dot(posed_d, posed_d).sqrt();
                                            if posed_len <= 1e-18 {
                                                collapsed_edge = true;
                                                min_comp = 0.0;
                                            } else {
                                                let ratio = posed_len / rest_len;
                                                max_stretch = max_stretch.max(ratio);
                                                min_comp = min_comp.min(ratio);
                                            }
                                        }
                                    }

                                    Ok(StressEval {
                                        max_stretch,
                                        min_comp,
                                        collapsed_edge,
                                        collapsed_triangles: report.collapsed_triangles.len(),
                                        geometry_valid: report.geometry_valid,
                                    })
                                }
                                Err(err) => Err(err.to_string()),
                            }
                        };

                    let threads = spatial::cached_parallelism();
                    let worker_count = threads.min(unique_poses.len());
                    let unique_results: Vec<Result<StressEval, String>> = if worker_count <= 1 {
                        let mut snapshot = ctx.clone_snapshot_template();
                        unique_poses
                            .iter()
                            .map(|pose| eval_unique(pose, &mut snapshot))
                            .collect()
                    } else {
                        let next_idx = std::sync::atomic::AtomicUsize::new(0);
                        let worker_chunks: Vec<Vec<(usize, Result<StressEval, String>)>> =
                            std::thread::scope(|scope| {
                                let next_ref = &next_idx;
                                let unique_ref = &unique_poses;
                                let eval_ref = &eval_unique;
                                let ctx_ref = &ctx;
                                let mut handles = Vec::with_capacity(worker_count - 1);
                                for _ in 1..worker_count {
                                    handles.push(scope.spawn(move || {
                                        let mut local = Vec::new();
                                        let mut snapshot: Option<PolyMesh> = None;
                                        loop {
                                            let u = next_ref
                                                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                            if u >= unique_ref.len() {
                                                break;
                                            }
                                            let scratch = snapshot.get_or_insert_with(|| {
                                                ctx_ref.clone_snapshot_template()
                                            });
                                            local.push((u, eval_ref(unique_ref[u], scratch)));
                                        }
                                        local
                                    }));
                                }
                                let mut main_local = Vec::new();
                                let mut snapshot: Option<PolyMesh> = None;
                                loop {
                                    let u =
                                        next_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                    if u >= unique_ref.len() {
                                        break;
                                    }
                                    let scratch = snapshot
                                        .get_or_insert_with(|| ctx_ref.clone_snapshot_template());
                                    main_local.push((u, eval_ref(unique_ref[u], scratch)));
                                }
                                let mut all = Vec::with_capacity(worker_count);
                                all.push(main_local);
                                for h in handles {
                                    all.push(h.join().expect("audit_character worker panicked"));
                                }
                                all
                            });
                        let mut slots: Vec<Option<Result<StressEval, String>>> =
                            (0..unique_poses.len()).map(|_| None).collect();
                        for chunk in worker_chunks {
                            for (u, res) in chunk {
                                slots[u] = Some(res);
                            }
                        }
                        slots
                            .into_iter()
                            .map(|s| s.expect("missing audit_character stress slot"))
                            .collect()
                    };

                    for (&(clip_name, time_sec), &u) in sample_meta.iter().zip(&pose_mapping) {
                        match &unique_results[u] {
                            Ok(eval) => {
                                let valid = eval.geometry_valid
                                    && !eval.collapsed_edge
                                    && eval.collapsed_triangles == 0
                                    && eval.max_stretch <= max_stretch_limit
                                    && eval.min_comp >= min_comp_limit;
                                if !valid {
                                    all_samples_valid = false;
                                    warnings.push(format!(
                                        "clip '{clip_name}' at t={time_sec:.3}s failed stress audit (stretch={:.3}, comp={:.3}, collapsed={}, geom_valid={})",
                                        eval.max_stretch,
                                        eval.min_comp,
                                        eval.collapsed_triangles,
                                        eval.geometry_valid
                                    ));
                                }
                                pose_stress_samples.push(PoseStressSample {
                                    clip_name: clip_name.to_owned(),
                                    time_sec,
                                    max_edge_stretch_ratio: if eval.collapsed_edge {
                                        1e6
                                    } else {
                                        eval.max_stretch as f32
                                    },
                                    min_edge_compression_ratio: eval.min_comp as f32,
                                    collapsed_triangles: eval.collapsed_triangles,
                                    valid,
                                });
                            }
                            Err(err) => {
                                all_samples_valid = false;
                                warnings.push(format!(
                                    "clip '{clip_name}' at t={time_sec:.3}s failed deformation: {err}"
                                ));
                                pose_stress_samples.push(PoseStressSample {
                                    clip_name: clip_name.to_owned(),
                                    time_sec,
                                    max_edge_stretch_ratio: 1e6,
                                    min_edge_compression_ratio: 0.0,
                                    collapsed_triangles: triangle_count,
                                    valid: false,
                                });
                            }
                        }
                    }
                }

                let rest_ok = if def.clips.is_empty() || options.clip_sample_steps == 0 {
                    match ctx.deform_pose_report(def, &Pose::default()) {
                        Ok(rep) => rep.geometry_valid,
                        Err(err) => {
                            warnings.push(format!("rest pose validation failed: {err}"));
                            false
                        }
                    }
                } else {
                    true
                };

                animation_ready = max_w_err <= 1e-4 && all_samples_valid && rest_ok;
            }
            Err(err) => {
                warnings.push(format!("skin definition failed validation: {err}"));
            }
        }
    } else {
        warnings.push("no skin definition provided".into());
    }

    let garment_poke_through_vertices = if let Some(body) = reference_body {
        let count = count_garment_poke_through(&points, body)?;
        if count > 0 {
            warnings.push(format!(
                "{count} garment vertices penetrate inside reference_body"
            ));
        }
        Some(count)
    } else {
        None
    };

    Ok(CharacterAuditReport {
        height,
        width,
        depth,
        ground_contact_z,
        is_grounded,
        width_to_height_ratio,
        estimated_head_ratio,
        symmetry_mean_error,
        symmetry_max_error,
        vertex_count,
        triangle_count,
        watertight,
        has_skin,
        bone_count,
        morph_count,
        clip_count,
        max_weight_sum_error,
        pose_stress_samples,
        animation_ready,
        garment_poke_through_vertices,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::character_skin::{
        AnimationPreset, AutoSkinOptions, MorphPreset, RigPreset, add_or_replace_morph_target,
        auto_bind, deform, pose_from_bone_deltas, preset_bones, procedural_clip,
        procedural_morph_target, procedural_morph_target_for_skin,
    };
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

    fn translate_mesh(mesh: &PolyMesh, offset: [f32; 3]) -> PolyMesh {
        let vertices = mesh.vertices.keys().copied().collect();
        evaluate_reference(
            &plan(
                mesh,
                &Operation::Transform {
                    vertices,
                    matrix: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                    offset,
                },
            )
            .unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn transfer_skin_weights_copies_body_weights_to_fitted_garment_smoothly() {
        let body = translate_mesh(&subdivided_box([0.60, 0.30, 1.80], 4), [0.0, 0.0, 0.90]);
        let bones = preset_bones(&body, RigPreset::Biped, None).unwrap();
        let mut body_skin = auto_bind(&body, 1, bones, &AutoSkinOptions::default())
            .unwrap()
            .definition;
        let walk = procedural_clip(&body_skin, AnimationPreset::WalkCycle, 1.2, 1.0, None).unwrap();
        body_skin.clips.push(walk);

        // Fitted bodysuit enclosing the body cleanly with outward clearance.
        let garment = translate_mesh(&subdivided_box([0.66, 0.36, 1.86], 4), [0.0, 0.0, 0.90]);

        let opts = WeightTransferOptions::default();
        let (garment_skin, report) =
            transfer_skin_weights(&body, &body_skin, &garment, 2, &opts).unwrap();

        assert_eq!(report.transferred_vertices, garment.vertices.len());
        assert_eq!(report.mode, WeightTransferMode::SmoothNearestSurface);
        assert!(report.max_surface_distance > 0.0 && report.max_surface_distance < 0.15);
        assert!(report.mean_surface_distance <= report.max_surface_distance);
        assert_eq!(garment_skin.bones.len(), body_skin.bones.len());
        assert_eq!(garment_skin.clips.len(), 1);
        assert_eq!(garment_skin.weights.len(), garment.vertices.len());

        // Verify garment deforms cleanly under the transferred walk clip.
        let rest = deform(&garment, 2, &garment_skin, &Pose::default()).unwrap();
        let mid_pose = &garment_skin.clips[0].keys[2].pose;
        let posed = deform(&garment, 2, &garment_skin, mid_pose).unwrap();
        assert!(posed.report.geometry_valid);
        assert_ne!(posed.positions, rest.positions);

        // Verify NearestVertex mode works deterministically and produces valid weights.
        let nv_opts = WeightTransferOptions {
            mode: WeightTransferMode::NearestVertex,
            smooth_iterations: 0,
            copy_clips: false,
            ..WeightTransferOptions::default()
        };
        let (nv_skin, nv_report) =
            transfer_skin_weights(&body, &body_skin, &garment, 2, &nv_opts).unwrap();
        assert_eq!(nv_report.mode, WeightTransferMode::NearestVertex);
        assert!(nv_skin.clips.is_empty());
        assert_eq!(nv_skin.weights.len(), garment.vertices.len());
    }

    #[test]
    fn attach_rigid_to_bone_pins_armor_plate_rigidly_under_animation() {
        let body = translate_mesh(&subdivided_box([0.60, 0.30, 1.80], 4), [0.0, 0.0, 0.90]);
        let bones = preset_bones(&body, RigPreset::Biped, None).unwrap();

        // Rigid helmet box sitting at head height.
        let helmet = translate_mesh(&subdivided_box([0.28, 0.28, 0.28], 2), [0.0, 0.0, 1.72]);
        let helmet_skin = attach_rigid_to_bone_by_name(&helmet, &bones, "head", 3).unwrap();

        let head_idx = bones.iter().position(|b| b.name == "head").unwrap() as u32;
        assert!(
            helmet_skin
                .weights
                .iter()
                .all(|w| w.len() == 1 && w[0].bone == head_idx && (w[0].weight - 1.0).abs() < 1e-6)
        );

        let mut deltas = BTreeMap::new();
        deltas.insert("spine".into(), ([0.0; 3], [8.0, 0.0, 5.0]));
        deltas.insert("head".into(), ([0.0; 3], [-12.0, 15.0, -10.0]));
        let pose = pose_from_bone_deltas(&helmet_skin, &deltas, BTreeMap::new()).unwrap();

        let rest = deform(&helmet, 3, &helmet_skin, &Pose::default()).unwrap();
        let posed = deform(&helmet, 3, &helmet_skin, &pose).unwrap();
        assert!(posed.report.geometry_valid);
        assert_ne!(posed.positions, rest.positions);

        // Every triangle edge length must be preserved strictly (pure rigid body motion).
        for tri in &rest.triangles {
            for e in 0..3 {
                let a = tri[e] as usize;
                let b = tri[(e + 1) % 3] as usize;
                let ra = rest.positions[a].map(f64::from);
                let rb = rest.positions[b].map(f64::from);
                let pa = posed.positions[a].map(f64::from);
                let pb = posed.positions[b].map(f64::from);
                let r_len = dot(sub(ra, rb), sub(ra, rb)).sqrt();
                let p_len = dot(sub(pa, pb), sub(pa, pb)).sqrt();
                assert!(
                    (p_len - r_len).abs() <= 1e-5,
                    "rigid helmet edge stretched: rest={r_len} posed={p_len}"
                );
            }
        }

        // Unknown bone name and out-of-bounds index are rejected cleanly.
        assert!(attach_rigid_to_bone_by_name(&helmet, &bones, "nonexistent", 3).is_err());
        assert!(attach_rigid_to_bone(&helmet, &bones, bones.len(), 3).is_err());
    }

    #[test]
    fn mirror_skin_weights_and_mirror_morph_target_swap_left_right_cleanly() {
        let mesh = translate_mesh(&subdivided_box([0.80, 0.40, 1.80], 4), [0.0, 0.0, 0.90]);
        let bones = preset_bones(&mesh, RigPreset::Biped, None).unwrap();
        let skin = auto_bind(&mesh, 1, bones, &AutoSkinOptions::default())
            .unwrap()
            .definition;

        // Verify symmetric bone pairing rules across conventions.
        let arm_l = skin.bones.iter().position(|b| b.name == "arm_l").unwrap();
        let arm_r = skin.bones.iter().position(|b| b.name == "arm_r").unwrap();
        let spine = skin.bones.iter().position(|b| b.name == "spine").unwrap();
        assert_eq!(pair_symmetric_bone(&skin.bones, arm_l), arm_r);
        assert_eq!(pair_symmetric_bone(&skin.bones, arm_r), arm_l);
        assert_eq!(pair_symmetric_bone(&skin.bones, spine), spine);

        let (mirrored_skin, report) =
            mirror_skin_weights(&mesh, &skin, &MirrorWeightsOptions::default()).unwrap();
        assert_eq!(report.paired_bones, 8);
        assert!(report.mirrored_vertices > 0);
        assert!(report.centerline_vertices > 0);
        assert!(report.max_mirror_match_distance <= 1e-5);

        // Verify mirrored vertex weights match swapped source weights.
        let points: Vec<[f64; 3]> = mesh.vertices.values().map(|p| p.map(f64::from)).collect();
        let bvh = PointBvh::new(points.clone());
        for (vi, &p) in points.iter().enumerate() {
            if p[0] < -1e-3 {
                let (src_vi, dist) = bvh.nearest([-p[0], p[1], p[2]]).unwrap();
                assert!(dist <= 1e-5);
                let expected: BTreeMap<u32, f32> = mirrored_skin.weights[src_vi]
                    .iter()
                    .map(|inf| {
                        (
                            pair_symmetric_bone(&mirrored_skin.bones, inf.bone as usize) as u32,
                            inf.weight,
                        )
                    })
                    .collect();
                let actual: BTreeMap<u32, f32> = mirrored_skin.weights[vi]
                    .iter()
                    .map(|inf| (inf.bone, inf.weight))
                    .collect();
                assert_eq!(expected.len(), actual.len());
                for (bone, w_exp) in expected {
                    let w_act = actual[&bone];
                    assert!((w_exp - w_act).abs() <= 1e-5);
                }
            }
        }

        // Mirror BlinkL morph target onto a standalone symmetric head mesh -> produces -X BlinkR.
        let head = subdivided_box([0.24, 0.24, 0.28], 4);
        let head_bones = preset_bones(&head, RigPreset::SpineChain, Some(2)).unwrap();
        let mut head_skin = auto_bind(&head, 5, head_bones, &AutoSkinOptions::default())
            .unwrap()
            .definition;
        let blink_l = procedural_morph_target(&head, MorphPreset::BlinkL, "blink_l", 0.8).unwrap();
        let blink_r = mirror_morph_target(&head, &blink_l, "blink_r_mirrored", 1e-3).unwrap();
        assert_eq!(blink_r.name, "blink_r_mirrored");
        assert!(!blink_r.deltas.is_empty());

        let head_positions: Vec<[f32; 3]> = head.vertices.values().copied().collect();
        let avg_x_l: f64 = blink_l
            .deltas
            .iter()
            .map(|d| f64::from(head_positions[d.vertex as usize][0]))
            .sum::<f64>()
            / (blink_l.deltas.len() as f64);
        let avg_x_r: f64 = blink_r
            .deltas
            .iter()
            .map(|d| f64::from(head_positions[d.vertex as usize][0]))
            .sum::<f64>()
            / (blink_r.deltas.len() as f64);
        assert!(avg_x_l > 0.0, "expected BlinkL on +X side, got {avg_x_l}");
        assert!(
            avg_x_r < 0.0,
            "expected mirrored BlinkR on -X side, got {avg_x_r}"
        );
        assert!((avg_x_l + avg_x_r).abs() <= 1e-5);

        let morph_report = add_or_replace_morph_target(&head, 5, &mut head_skin, blink_r).unwrap();
        assert!(morph_report.geometry_valid);
    }

    #[test]
    fn facial_morph_presets_all_produce_valid_deformable_targets() {
        let facial_presets = [
            (MorphPreset::BlinkL, "blink_l"),
            (MorphPreset::BlinkR, "blink_r"),
            (MorphPreset::Smile, "smile"),
            (MorphPreset::Snarl, "snarl"),
            (MorphPreset::Shock, "shock"),
            (MorphPreset::MouthOpen, "mouth_open"),
            (MorphPreset::CheekPuff, "cheek_puff"),
        ];

        // 1. Standalone head mesh (no skin required for procedural_morph_target).
        let head = subdivided_box([0.24, 0.26, 0.28], 4);
        let head_bones = preset_bones(&head, RigPreset::SpineChain, Some(2)).unwrap();
        let mut head_skin = auto_bind(&head, 1, head_bones, &AutoSkinOptions::default())
            .unwrap()
            .definition;
        let head_pos: Vec<[f32; 3]> = head.vertices.values().copied().collect();

        for &(preset, name) in &facial_presets {
            let target = procedural_morph_target(&head, preset, name, 1.0).unwrap();
            assert!(!target.deltas.is_empty(), "standalone head preset={name}");

            if preset == MorphPreset::BlinkL {
                let mean_x: f64 = target
                    .deltas
                    .iter()
                    .map(|d| f64::from(head_pos[d.vertex as usize][0]))
                    .sum::<f64>()
                    / (target.deltas.len() as f64);
                assert!(mean_x > 0.0, "BlinkL must localize to +X eye socket");
            } else if preset == MorphPreset::BlinkR {
                let mean_x: f64 = target
                    .deltas
                    .iter()
                    .map(|d| f64::from(head_pos[d.vertex as usize][0]))
                    .sum::<f64>()
                    / (target.deltas.len() as f64);
                assert!(mean_x < 0.0, "BlinkR must localize to -X eye socket");
            }

            let rep = add_or_replace_morph_target(&head, 1, &mut head_skin, target).unwrap();
            assert!(
                rep.geometry_valid,
                "standalone head preset={name} invalid: {rep:?}"
            );
        }

        // 2. Full 1.8m rigged biped using the `"head"` bone via procedural_morph_target_for_skin.
        let biped = translate_mesh(&subdivided_box([0.60, 0.30, 1.80], 8), [0.0, 0.0, 0.90]);
        let biped_bones = preset_bones(&biped, RigPreset::Biped, None).unwrap();
        let mut biped_skin = auto_bind(&biped, 2, biped_bones, &AutoSkinOptions::default())
            .unwrap()
            .definition;
        let biped_pos: Vec<[f32; 3]> = biped.vertices.values().copied().collect();

        for &(preset, name) in &facial_presets {
            let target =
                procedural_morph_target_for_skin(&biped, Some(&biped_skin), preset, name, 0.85)
                    .unwrap();
            assert!(!target.deltas.is_empty(), "biped preset={name}");
            // All facial deltas on a 1.8m biped must stay localized in the upper head region.
            assert!(
                target
                    .deltas
                    .iter()
                    .all(|d| biped_pos[d.vertex as usize][2] > 1.25),
                "biped preset={name} leaked outside head region"
            );
            let rep = add_or_replace_morph_target(&biped, 2, &mut biped_skin, target).unwrap();
            assert!(rep.geometry_valid, "biped preset={name} invalid: {rep:?}");
        }
    }

    #[test]
    fn audit_character_measures_proportions_symmetry_grounding_and_clip_stress() {
        let body = translate_mesh(&subdivided_box([0.60, 0.30, 1.80], 4), [0.0, 0.0, 0.90]);
        let bones = preset_bones(&body, RigPreset::Biped, None).unwrap();
        let mut skin = auto_bind(&body, 1, bones, &AutoSkinOptions::default())
            .unwrap()
            .definition;
        let idle = procedural_clip(&skin, AnimationPreset::IdleBreathe, 1.6, 1.0, None).unwrap();
        let walk = procedural_clip(&skin, AnimationPreset::WalkCycle, 1.2, 1.0, None).unwrap();
        skin.clips.push(idle);
        skin.clips.push(walk);

        let report =
            audit_character(&body, Some(&skin), None, &CharacterAuditOptions::default()).unwrap();
        assert!((report.height - 1.80).abs() <= 1e-4);
        assert!((report.width - 0.60).abs() <= 1e-4);
        assert!((report.depth - 0.30).abs() <= 1e-4);
        assert!(report.ground_contact_z.abs() <= 1e-4);
        assert!(report.is_grounded);
        assert!((report.width_to_height_ratio - (0.60 / 1.80)).abs() <= 1e-4);
        let head_ratio = report
            .estimated_head_ratio
            .expect("expected estimated_head_ratio with head bone");
        assert!(
            (0.08..=0.30).contains(&head_ratio),
            "unexpected head ratio {head_ratio}"
        );
        assert!(report.symmetry_mean_error <= 1e-5);
        assert!(report.symmetry_max_error <= 1e-5);
        assert!(report.watertight);
        assert!(report.has_skin);
        assert_eq!(report.bone_count, 13);
        assert_eq!(report.clip_count, 2);
        assert!(report.max_weight_sum_error <= 1e-5);
        assert_eq!(report.pose_stress_samples.len(), 8);
        assert!(report.pose_stress_samples.iter().all(|s| s.valid));
        assert!(report.animation_ready);
        assert_eq!(report.garment_poke_through_vertices, None);

        // Armor chestplate cleanly outside body's front (-Y) surface -> 0 poke-through vertices.
        let clean_garment =
            translate_mesh(&subdivided_box([0.50, 0.06, 0.50], 3), [0.0, -0.20, 1.25]);
        let clean_report = audit_character(
            &clean_garment,
            None,
            Some(&body),
            &CharacterAuditOptions::default(),
        )
        .unwrap();
        assert_eq!(clean_report.garment_poke_through_vertices, Some(0));
        assert!(!clean_report.is_grounded);
        assert!(!clean_report.animation_ready);

        // Smaller box embedded inside body -> detects penetrating poke-through vertices.
        let poked_garment =
            translate_mesh(&subdivided_box([0.40, 0.20, 0.50], 3), [0.0, 0.0, 1.15]);
        let poked_report = audit_character(
            &poked_garment,
            None,
            Some(&body),
            &CharacterAuditOptions::default(),
        )
        .unwrap();
        assert!(
            poked_report
                .garment_poke_through_vertices
                .is_some_and(|n| n > 0),
            "expected poke-through detection on penetrating garment"
        );
    }
}
