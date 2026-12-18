//! Vertex color (`COLOR_0`) procedural baking (AO, curvature, terrain splatting, packed utility)
//! and deterministic spline road/river/plateau heightfield carving.

use crate::{
    FaceId, ModelError, PolyMesh, QuadDiagonal, VertexId, cross, dot, face_projection, invalid,
    quad, triangulate, validate,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Channel encoding mode for procedural `COLOR_0` vertex color baking.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VertexColorMode {
    AmbientOcclusion,
    Curvature,
    TerrainSplat,
    PackedUtility,
}

/// Parameters controlling procedural per-vertex `COLOR_0` baking.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct VertexColorOptions {
    pub mode: VertexColorMode,
    pub ao_samples: u32,
    pub ao_radius_fraction: f32,
    pub curvature_gain: f32,
    pub snow_height: f32,
    pub rock_slope_threshold: f32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path_points: Vec<[f32; 2]>,
    pub path_half_width: f32,
    pub path_falloff: f32,
}

impl Default for VertexColorOptions {
    fn default() -> Self {
        Self {
            mode: VertexColorMode::TerrainSplat,
            ao_samples: 16,
            ao_radius_fraction: 0.35,
            curvature_gain: 1.5,
            snow_height: 0.65,
            rock_slope_threshold: 0.72,
            path_points: Vec::new(),
            path_half_width: 0.5,
            path_falloff: 0.35,
        }
    }
}

/// Summary statistics for baked vertex colors.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct VertexColorStats {
    pub mode: VertexColorMode,
    pub colored_faces: usize,
    pub colored_vertices: usize,
    pub mean_rgba: [f32; 4],
    pub min_ao: f32,
    pub max_ao: f32,
}

/// Output mesh with populated `game_attributes.colors` and baking statistics.
#[derive(Clone, Debug)]
pub struct VertexColorReport {
    pub mesh: PolyMesh,
    pub stats: VertexColorStats,
}

/// Earthwork profile kind carved along an XY polyline on a terrain or heightfield.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CarveKind {
    Road,
    River,
    Plateau,
}

/// Parameters controlling deterministic spline path carving on heightfields.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct CarvePathOptions {
    pub kind: CarveKind,
    pub points: Vec<[f32; 2]>,
    pub width: f32,
    pub bank_falloff: f32,
    pub depth: f32,
    pub target_elevation: Option<f32>,
    pub paint_vertex_colors: bool,
}

impl Default for CarvePathOptions {
    fn default() -> Self {
        Self {
            kind: CarveKind::Road,
            points: Vec::new(),
            width: 1.5,
            bank_falloff: 1.2,
            depth: 0.6,
            target_elevation: None,
            paint_vertex_colors: true,
        }
    }
}

/// Summary statistics for heightfield path carving.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct CarvePathStats {
    pub kind: CarveKind,
    pub modified_vertices: usize,
    pub min_delta_z: f32,
    pub max_delta_z: f32,
    pub painted_vertex_colors: bool,
}

/// Output carved terrain mesh and earthwork statistics.
#[derive(Clone, Debug)]
pub struct CarvePathReport {
    pub mesh: PolyMesh,
    pub stats: CarvePathStats,
}

#[inline]
fn sub64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn add64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
fn scale64(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

#[inline]
fn normalize64(v: [f64; 3]) -> Option<[f64; 3]> {
    let len = dot(v, v).sqrt();
    if len.is_finite() && len > 1e-12 {
        Some([v[0] / len, v[1] / len, v[2] / len])
    } else {
        None
    }
}

#[inline]
fn orthonormal_basis(n: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let axis = if n[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let u = normalize64(cross(axis, n)).unwrap_or([1.0, 0.0, 0.0]);
    let v = cross(n, u);
    (u, v)
}

#[inline]
fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    let denom = edge1 - edge0;
    if denom.abs() <= 1e-12 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / denom).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn vertex_azimuth_angle(id: u64) -> f64 {
    let mut h = id.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h ^= h >> 30;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^= h >> 31;
    let frac = ((h >> 11) as f64) / ((1u64 << 53) as f64);
    frac * std::f64::consts::TAU
}

#[inline]
fn worker_count() -> usize {
    std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .clamp(1, 16)
}

fn cosine_hemisphere_samples(count: u32) -> Vec<[f64; 3]> {
    let golden_angle = std::f64::consts::PI * (3.0 - 5.0_f64.sqrt());
    let lz_min_sq = 0.08_f64 * 0.08_f64;
    let mut dirs = Vec::with_capacity(count as usize);
    for i in 0..count {
        let u = (f64::from(i) + 0.5) / f64::from(count);
        let z_sq = lz_min_sq + (1.0 - lz_min_sq) * (1.0 - u);
        let lz = z_sq.sqrt();
        let r = (1.0 - z_sq).max(0.0).sqrt();
        let phi = golden_angle * (f64::from(i) + 0.5);
        let (s, c) = phi.sin_cos();
        dirs.push([r * c, r * s, lz]);
    }
    dirs
}

#[derive(Clone, Copy)]
struct BuildTri {
    p0: [f64; 3],
    e1: [f64; 3],
    e2: [f64; 3],
    min: [f64; 3],
    max: [f64; 3],
    centroid: [f64; 3],
    orig_idx: u32,
}

#[derive(Clone, Copy)]
struct BvhTri {
    p0: [f64; 3],
    e1: [f64; 3],
    e2: [f64; 3],
}

struct BvhNode {
    min: [f64; 3],
    max: [f64; 3],
    left_or_first: usize,
    right_or_count: usize,
    is_leaf: bool,
}

struct Bvh {
    nodes: Vec<BvhNode>,
    tris: Vec<BvhTri>,
}

impl Bvh {
    fn build(mut build_tris: Vec<BuildTri>) -> Self {
        let mut nodes = Vec::with_capacity(build_tris.len().saturating_mul(2).max(1));
        if !build_tris.is_empty() {
            let len = build_tris.len();
            Self::build_node(&mut nodes, &mut build_tris, 0, len, 0);
        }
        let tris = build_tris
            .into_iter()
            .map(|t| BvhTri {
                p0: t.p0,
                e1: t.e1,
                e2: t.e2,
            })
            .collect();
        Self { nodes, tris }
    }

    fn build_node(
        nodes: &mut Vec<BvhNode>,
        tris: &mut [BuildTri],
        start: usize,
        len: usize,
        depth: u32,
    ) -> usize {
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        let mut cmin = [f64::INFINITY; 3];
        let mut cmax = [f64::NEG_INFINITY; 3];
        for t in &tris[start..start + len] {
            for k in 0..3 {
                min[k] = min[k].min(t.min[k]);
                max[k] = max[k].max(t.max[k]);
                cmin[k] = cmin[k].min(t.centroid[k]);
                cmax[k] = cmax[k].max(t.centroid[k]);
            }
        }
        if len <= 4 || depth >= 48 {
            let idx = nodes.len();
            nodes.push(BvhNode {
                min,
                max,
                left_or_first: start,
                right_or_count: len,
                is_leaf: true,
            });
            return idx;
        }
        let ext = [cmax[0] - cmin[0], cmax[1] - cmin[1], cmax[2] - cmin[2]];
        let axis = if ext[0] >= ext[1] && ext[0] >= ext[2] {
            0
        } else if ext[1] >= ext[2] {
            1
        } else {
            2
        };
        let mid = len / 2;
        tris[start..start + len].select_nth_unstable_by(mid, |a, b| {
            a.centroid[axis]
                .total_cmp(&b.centroid[axis])
                .then_with(|| a.orig_idx.cmp(&b.orig_idx))
        });
        let idx = nodes.len();
        nodes.push(BvhNode {
            min,
            max,
            left_or_first: 0,
            right_or_count: 0,
            is_leaf: false,
        });
        let left = Self::build_node(nodes, tris, start, mid, depth + 1);
        let right = Self::build_node(nodes, tris, start + mid, len - mid, depth + 1);
        nodes[idx].left_or_first = left;
        nodes[idx].right_or_count = right;
        idx
    }

    fn any_hit(&self, origin: [f64; 3], dir: [f64; 3], t_min: f64, t_max: f64) -> bool {
        if self.nodes.is_empty() {
            return false;
        }
        let par = [
            dir[0].abs() <= 1e-15,
            dir[1].abs() <= 1e-15,
            dir[2].abs() <= 1e-15,
        ];
        let inv_dir = [
            if par[0] { 0.0 } else { 1.0 / dir[0] },
            if par[1] { 0.0 } else { 1.0 / dir[1] },
            if par[2] { 0.0 } else { 1.0 / dir[2] },
        ];
        let neg = [inv_dir[0] < 0.0, inv_dir[1] < 0.0, inv_dir[2] < 0.0];
        let any_par = par[0] || par[1] || par[2];

        let root = &self.nodes[0];
        let root_hit = if any_par {
            aabb_hit_par(root.min, root.max, origin, inv_dir, par, neg, t_min, t_max)
        } else {
            aabb_hit_fast(root.min, root.max, origin, inv_dir, neg, t_min, t_max)
        };
        if root_hit.is_none() {
            return false;
        }

        let mut stack = [0usize; 64];
        let mut sp = 0usize;
        let mut curr = 0usize;

        loop {
            let node = &self.nodes[curr];
            if node.is_leaf {
                let start = node.left_or_first;
                let end = start + node.right_or_count;
                for tri in &self.tris[start..end] {
                    if intersect_tri_hit(tri, origin, dir, t_min, t_max) {
                        return true;
                    }
                }
            } else {
                let l_idx = node.left_or_first;
                let r_idx = node.right_or_count;
                let l_node = &self.nodes[l_idx];
                let r_node = &self.nodes[r_idx];
                let (l_hit, r_hit) = if any_par {
                    (
                        aabb_hit_par(
                            l_node.min, l_node.max, origin, inv_dir, par, neg, t_min, t_max,
                        ),
                        aabb_hit_par(
                            r_node.min, r_node.max, origin, inv_dir, par, neg, t_min, t_max,
                        ),
                    )
                } else {
                    (
                        aabb_hit_fast(l_node.min, l_node.max, origin, inv_dir, neg, t_min, t_max),
                        aabb_hit_fast(r_node.min, r_node.max, origin, inv_dir, neg, t_min, t_max),
                    )
                };
                match (l_hit, r_hit) {
                    (Some(lt), Some(rt)) => {
                        if lt <= rt {
                            if sp < stack.len() {
                                stack[sp] = r_idx;
                                sp += 1;
                            }
                            curr = l_idx;
                            continue;
                        } else {
                            if sp < stack.len() {
                                stack[sp] = l_idx;
                                sp += 1;
                            }
                            curr = r_idx;
                            continue;
                        }
                    }
                    (Some(_), None) => {
                        curr = l_idx;
                        continue;
                    }
                    (None, Some(_)) => {
                        curr = r_idx;
                        continue;
                    }
                    (None, None) => {}
                }
            }
            if sp == 0 {
                return false;
            }
            sp -= 1;
            curr = stack[sp];
        }
    }
}

#[inline]
fn aabb_hit_fast(
    min: [f64; 3],
    max: [f64; 3],
    origin: [f64; 3],
    inv_dir: [f64; 3],
    neg: [bool; 3],
    t_min: f64,
    t_max: f64,
) -> Option<f64> {
    let mut lo = t_min;
    let mut hi = t_max;

    let (b0_min, b0_max) = if neg[0] {
        (max[0], min[0])
    } else {
        (min[0], max[0])
    };
    lo = lo.max((b0_min - origin[0]) * inv_dir[0]);
    hi = hi.min((b0_max - origin[0]) * inv_dir[0]);
    if lo > hi {
        return None;
    }

    let (b1_min, b1_max) = if neg[1] {
        (max[1], min[1])
    } else {
        (min[1], max[1])
    };
    lo = lo.max((b1_min - origin[1]) * inv_dir[1]);
    hi = hi.min((b1_max - origin[1]) * inv_dir[1]);
    if lo > hi {
        return None;
    }

    let (b2_min, b2_max) = if neg[2] {
        (max[2], min[2])
    } else {
        (min[2], max[2])
    };
    lo = lo.max((b2_min - origin[2]) * inv_dir[2]);
    hi = hi.min((b2_max - origin[2]) * inv_dir[2]);
    (lo <= hi).then_some(lo)
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn aabb_hit_par(
    min: [f64; 3],
    max: [f64; 3],
    origin: [f64; 3],
    inv_dir: [f64; 3],
    par: [bool; 3],
    neg: [bool; 3],
    t_min: f64,
    t_max: f64,
) -> Option<f64> {
    let mut lo = t_min;
    let mut hi = t_max;
    for k in 0..3 {
        if par[k] {
            if origin[k] < min[k] || origin[k] > max[k] {
                return None;
            }
        } else {
            let (b_min, b_max) = if neg[k] {
                (max[k], min[k])
            } else {
                (min[k], max[k])
            };
            lo = lo.max((b_min - origin[k]) * inv_dir[k]);
            hi = hi.min((b_max - origin[k]) * inv_dir[k]);
            if lo > hi {
                return None;
            }
        }
    }
    Some(lo)
}

#[inline]
fn intersect_tri_hit(
    tri: &BvhTri,
    origin: [f64; 3],
    dir: [f64; 3],
    t_min: f64,
    t_max: f64,
) -> bool {
    let pvec = cross(dir, tri.e2);
    let det = dot(tri.e1, pvec);
    if det.abs() <= 1e-12 {
        return false;
    }
    let inv_det = 1.0 / det;
    let tvec = sub64(origin, tri.p0);
    let u = dot(tvec, pvec) * inv_det;
    if !(-1e-7..=1.0 + 1e-7).contains(&u) {
        return false;
    }
    let qvec = cross(tvec, tri.e1);
    let v = dot(dir, qvec) * inv_det;
    if v < -1e-7 || u + v > 1.0 + 1e-7 {
        return false;
    }
    let t = dot(tri.e2, qvec) * inv_det;
    (t_min..=t_max).contains(&t)
}

struct AoContext<'a> {
    positions: &'a [[f64; 3]],
    normals: &'a [[f64; 3]],
    vertex_ids: &'a [VertexId],
    bvh: &'a Bvh,
    hemi_dirs: &'a [[f64; 3]],
    origin_eps: f64,
    t_min: f64,
    t_max: f64,
}

fn compute_ao_range(ctx: &AoContext<'_>, start: usize, out: &mut [f64]) {
    let sample_count = ctx.hemi_dirs.len() as f64;
    for (offset, slot) in out.iter_mut().enumerate() {
        let i = start + offset;
        let p = ctx.positions[i];
        let n = ctx.normals[i];
        let origin = add64(p, scale64(n, ctx.origin_eps));
        let (u, v) = orthonormal_basis(n);
        let (rot_sin, rot_cos) = vertex_azimuth_angle(ctx.vertex_ids[i].0).sin_cos();

        let mut hits = 0u32;
        for &[lx, ly, lz] in ctx.hemi_dirs {
            let rx = lx * rot_cos - ly * rot_sin;
            let ry = lx * rot_sin + ly * rot_cos;
            let dir = [
                u[0] * rx + v[0] * ry + n[0] * lz,
                u[1] * rx + v[1] * ry + n[1] * lz,
                u[2] * rx + v[2] * ry + n[2] * lz,
            ];
            if ctx.bvh.any_hit(origin, dir, ctx.t_min, ctx.t_max) {
                hits += 1;
            }
        }
        *slot = (1.0 - f64::from(hits) / sample_count).clamp(0.0, 1.0);
    }
}

fn point_to_segment_distance_2d(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> (f64, f64) {
    let abx = b[0] - a[0];
    let aby = b[1] - a[1];
    let len_sq = abx * abx + aby * aby;
    let t = if len_sq <= 1e-18 {
        0.0
    } else {
        (((p[0] - a[0]) * abx + (p[1] - a[1]) * aby) / len_sq).clamp(0.0, 1.0)
    };
    let qx = a[0] + t * abx;
    let qy = a[1] + t * aby;
    let d = (p[0] - qx).hypot(p[1] - qy);
    (d, t)
}

fn compute_path_mask(xy: [f64; 2], path_points: &[[f32; 2]], half_width: f64, falloff: f64) -> f64 {
    if path_points.is_empty() {
        return 0.0;
    }
    let dist = if path_points.len() == 1 {
        let p0 = [f64::from(path_points[0][0]), f64::from(path_points[0][1])];
        (xy[0] - p0[0]).hypot(xy[1] - p0[1])
    } else {
        let mut best = f64::INFINITY;
        for seg in path_points.windows(2) {
            let a = [f64::from(seg[0][0]), f64::from(seg[0][1])];
            let b = [f64::from(seg[1][0]), f64::from(seg[1][1])];
            let (d, _) = point_to_segment_distance_2d(xy, a, b);
            if d < best {
                best = d;
            }
        }
        best
    };

    let r0 = half_width;
    let r1 = half_width + falloff;
    if dist <= r0 {
        1.0
    } else if falloff <= 0.0 || dist >= r1 {
        0.0
    } else {
        1.0 - smoothstep(r0, r1, dist)
    }
}

fn validate_vertex_color_options(options: &VertexColorOptions) -> Result<(), ModelError> {
    if !(4..=64).contains(&options.ao_samples) {
        return Err(invalid("ao_samples must be in 4..=64"));
    }
    if !options.ao_radius_fraction.is_finite()
        || !(0.05..=2.0).contains(&options.ao_radius_fraction)
    {
        return Err(invalid(
            "ao_radius_fraction must be finite and in 0.05..=2.0",
        ));
    }
    if !options.curvature_gain.is_finite() || !(0.1..=5.0).contains(&options.curvature_gain) {
        return Err(invalid("curvature_gain must be finite and in 0.1..=5.0"));
    }
    if !options.snow_height.is_finite() || !(0.0..=1.0).contains(&options.snow_height) {
        return Err(invalid("snow_height must be finite and in 0.0..=1.0"));
    }
    if !options.rock_slope_threshold.is_finite()
        || !(-1.0..=1.0).contains(&options.rock_slope_threshold)
    {
        return Err(invalid(
            "rock_slope_threshold must be finite and in -1.0..=1.0",
        ));
    }
    if !options.path_half_width.is_finite() || options.path_half_width < 0.0 {
        return Err(invalid("path_half_width must be finite and >= 0"));
    }
    if !options.path_falloff.is_finite() || options.path_falloff < 0.0 {
        return Err(invalid("path_falloff must be finite and >= 0"));
    }
    if options.path_points.len() > 64 {
        return Err(invalid("path_points supports at most 64 control points"));
    }
    if options.path_points.iter().flatten().any(|v| !v.is_finite()) {
        return Err(invalid("all path_points coordinates must be finite"));
    }
    Ok(())
}

/// Bake procedural linear RGBA vertex colors (`COLOR_0`) onto every face corner of `source`.
pub fn bake_vertex_colors(
    source: &PolyMesh,
    options: &VertexColorOptions,
) -> Result<VertexColorReport, ModelError> {
    validate(source)?;
    if source.vertices.is_empty() || source.faces.is_empty() {
        return Err(invalid("bake_vertex_colors requires a non-empty mesh"));
    }
    validate_vertex_color_options(options)?;

    let tri = triangulate(source)?;
    let n_verts = tri.vertex_ids.len();
    let positions: Vec<[f64; 3]> = tri
        .mesh
        .positions
        .iter()
        .map(|p| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])])
        .collect();

    let mut vid_to_idx: BTreeMap<VertexId, usize> = BTreeMap::new();
    for (idx, &vid) in tri.vertex_ids.iter().enumerate() {
        vid_to_idx.insert(vid, idx);
    }

    // Compute AABB bounds and diagonal.
    let mut min_p = [f64::INFINITY; 3];
    let mut max_p = [f64::NEG_INFINITY; 3];
    for p in &positions {
        for k in 0..3 {
            min_p[k] = min_p[k].min(p[k]);
            max_p[k] = max_p[k].max(p[k]);
        }
    }
    let min_z = min_p[2];
    let max_z = max_p[2];
    let diag = ((max_p[0] - min_p[0]).powi(2)
        + (max_p[1] - min_p[1]).powi(2)
        + (max_p[2] - min_p[2]).powi(2))
    .sqrt()
    .max(1e-6);

    // Accumulate area-weighted outward vertex normals and construct BVH triangles.
    let mut accum_normals = vec![[0.0_f64; 3]; n_verts];
    let mut build_tris = Vec::with_capacity(tri.mesh.triangles.len());
    for (tri_idx, &[a, b, c]) in tri.mesh.triangles.iter().enumerate() {
        let i0 = a as usize;
        let i1 = b as usize;
        let i2 = c as usize;
        let p0 = positions[i0];
        let p1 = positions[i1];
        let p2 = positions[i2];
        let e1 = sub64(p1, p0);
        let e2 = sub64(p2, p0);
        let fnorm = cross(e1, e2);
        for &vi in &[i0, i1, i2] {
            accum_normals[vi][0] += fnorm[0];
            accum_normals[vi][1] += fnorm[1];
            accum_normals[vi][2] += fnorm[2];
        }
        let tmin = [
            p0[0].min(p1[0]).min(p2[0]),
            p0[1].min(p1[1]).min(p2[1]),
            p0[2].min(p1[2]).min(p2[2]),
        ];
        let tmax = [
            p0[0].max(p1[0]).max(p2[0]),
            p0[1].max(p1[1]).max(p2[1]),
            p0[2].max(p1[2]).max(p2[2]),
        ];
        let centroid = [
            (p0[0] + p1[0] + p2[0]) / 3.0,
            (p0[1] + p1[1] + p2[1]) / 3.0,
            (p0[2] + p1[2] + p2[2]) / 3.0,
        ];
        build_tris.push(BuildTri {
            p0,
            e1,
            e2,
            min: tmin,
            max: tmax,
            centroid,
            orig_idx: tri_idx as u32,
        });
    }

    let normals: Vec<[f64; 3]> = accum_normals
        .into_iter()
        .map(|n| normalize64(n).unwrap_or([0.0, 0.0, 1.0]))
        .collect();

    let bvh = Bvh::build(build_tris);
    let hemi_dirs = cosine_hemisphere_samples(options.ao_samples);
    let origin_eps = 1e-4 * diag;
    let t_min = 1e-5 * diag;
    let t_max = (f64::from(options.ao_radius_fraction) * diag).max(t_min + 1e-6);

    let ao_ctx = AoContext {
        positions: &positions,
        normals: &normals,
        vertex_ids: &tri.vertex_ids,
        bvh: &bvh,
        hemi_dirs: &hemi_dirs,
        origin_eps,
        t_min,
        t_max,
    };

    let mut ao_values = vec![1.0_f64; n_verts];
    let workers = if n_verts >= 128 { worker_count() } else { 1 };
    if workers <= 1 {
        compute_ao_range(&ao_ctx, 0, &mut ao_values);
    } else {
        let chunk_size = n_verts.div_ceil(workers);
        std::thread::scope(|scope| {
            for (chunk_idx, out_chunk) in ao_values.chunks_mut(chunk_size).enumerate() {
                let start = chunk_idx * chunk_size;
                let ctx_ref = &ao_ctx;
                scope.spawn(move || {
                    compute_ao_range(ctx_ref, start, out_chunk);
                });
            }
        });
    }

    // Build deterministic 1-ring neighbor sets from mesh edges.
    let mut neighbors: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); n_verts];
    for edge in source.edges.values() {
        if let (Some(&i0), Some(&i1)) = (
            vid_to_idx.get(&edge.vertices[0]),
            vid_to_idx.get(&edge.vertices[1]),
        ) {
            neighbors[i0].insert(i1);
            neighbors[i1].insert(i0);
        }
    }

    let curv_gain = f64::from(options.curvature_gain);
    let mut curv_values = vec![0.5_f64; n_verts];
    for (i, (ring, curv_slot)) in neighbors.iter().zip(curv_values.iter_mut()).enumerate() {
        if ring.is_empty() {
            continue;
        }
        let p = positions[i];
        let mut centroid = [0.0_f64; 3];
        let mut edge_len_sum = 0.0_f64;
        for &j in ring {
            let q = positions[j];
            centroid[0] += q[0];
            centroid[1] += q[1];
            centroid[2] += q[2];
            let d = sub64(q, p);
            edge_len_sum += dot(d, d).sqrt();
        }
        let inv_count = 1.0 / (ring.len() as f64);
        centroid[0] *= inv_count;
        centroid[1] *= inv_count;
        centroid[2] *= inv_count;
        let mean_edge_len = edge_len_sum * inv_count;
        if mean_edge_len > 1e-12 {
            let raw = -dot(sub64(centroid, p), normals[i]) / mean_edge_len;
            *curv_slot = (0.5 + 0.5 * (raw * curv_gain).tanh()).clamp(0.0, 1.0);
        }
    }

    // Map per-vertex attributes to linear RGBA in 0.0..=1.0.
    let height_span = (max_z - min_z).max(1e-6);
    let rock_thresh = f64::from(options.rock_slope_threshold);
    let snow_h = f64::from(options.snow_height);
    let path_half_w = f64::from(options.path_half_width);
    let path_falloff = f64::from(options.path_falloff);

    let mut vertex_colors = Vec::with_capacity(n_verts);
    let mut sum_rgba = [0.0_f64; 4];
    let mut min_ao = f64::INFINITY;
    let mut max_ao = f64::NEG_INFINITY;

    for ((&ao_raw, &curv_raw), (&p, &normal)) in ao_values
        .iter()
        .zip(&curv_values)
        .zip(positions.iter().zip(&normals))
    {
        let ao = ao_raw.clamp(0.0, 1.0);
        let curv = curv_raw.clamp(0.0, 1.0);
        let n_z = normal[2];
        let h = ((p[2] - min_z) / height_span).clamp(0.0, 1.0);

        min_ao = min_ao.min(ao);
        max_ao = max_ao.max(ao);

        let rgba_f64 = match options.mode {
            VertexColorMode::AmbientOcclusion => [ao, ao, ao, 1.0],
            VertexColorMode::Curvature => [curv, curv, curv, 1.0],
            VertexColorMode::TerrainSplat => {
                let rock = smoothstep(rock_thresh + 0.12, rock_thresh - 0.12, n_z);
                let snow =
                    smoothstep(snow_h - 0.08, snow_h + 0.12, h) * smoothstep(0.35, 0.70, n_z);
                let grass = (1.0 - rock).max(0.0) * (1.0 - snow).max(0.0);

                let path_mask = if options.path_points.is_empty() {
                    0.0
                } else {
                    compute_path_mask(
                        [p[0], p[1]],
                        &options.path_points,
                        path_half_w,
                        path_falloff,
                    )
                };

                let (mut r, mut g, mut b) = (grass, rock, snow);
                if path_mask > 0.0 {
                    r = r * (1.0 - path_mask) + 0.15 * path_mask;
                    g = g * (1.0 - path_mask) + 0.85 * path_mask;
                    b *= 1.0 - path_mask;
                }
                let rgb_sum = r + g + b;
                if rgb_sum > 1e-6 {
                    r /= rgb_sum;
                    g /= rgb_sum;
                    b /= rgb_sum;
                } else {
                    r = 0.0;
                    g = 1.0;
                    b = 0.0;
                }
                [r, g, b, ao]
            }
            VertexColorMode::PackedUtility => [ao, curv, n_z.clamp(0.0, 1.0), h],
        };

        let rgba = [
            rgba_f64[0].clamp(0.0, 1.0) as f32,
            rgba_f64[1].clamp(0.0, 1.0) as f32,
            rgba_f64[2].clamp(0.0, 1.0) as f32,
            rgba_f64[3].clamp(0.0, 1.0) as f32,
        ];
        for k in 0..4 {
            sum_rgba[k] += f64::from(rgba[k]);
        }
        vertex_colors.push(rgba);
    }

    let mut out = source.clone();
    let mut face_colors: BTreeMap<FaceId, Vec<[f32; 4]>> = BTreeMap::new();
    for (&face_id, face) in &out.faces {
        let mut corners = Vec::with_capacity(face.vertices.len());
        for &vid in &face.vertices {
            let idx = *vid_to_idx
                .get(&vid)
                .ok_or_else(|| invalid("face references missing vertex"))?;
            corners.push(vertex_colors[idx]);
        }
        face_colors.insert(face_id, corners);
    }
    out.game_attributes.colors = face_colors;
    out.game_attributes.validate(&out)?;

    let inv_verts = 1.0 / (n_verts as f64);
    let mean_rgba = [
        (sum_rgba[0] * inv_verts) as f32,
        (sum_rgba[1] * inv_verts) as f32,
        (sum_rgba[2] * inv_verts) as f32,
        (sum_rgba[3] * inv_verts) as f32,
    ];

    Ok(VertexColorReport {
        stats: VertexColorStats {
            mode: options.mode,
            colored_faces: out.faces.len(),
            colored_vertices: n_verts,
            mean_rgba,
            min_ao: min_ao as f32,
            max_ao: max_ao as f32,
        },
        mesh: out,
    })
}

fn validate_carve_path_options(options: &CarvePathOptions) -> Result<(), ModelError> {
    if !(2..=64).contains(&options.points.len()) {
        return Err(invalid("carve path requires between 2 and 64 XY points"));
    }
    if options.points.iter().flatten().any(|v| !v.is_finite()) {
        return Err(invalid("all carve path points must be finite"));
    }
    if !options.width.is_finite() || options.width <= 0.0 {
        return Err(invalid("carve width must be finite and > 0"));
    }
    if !options.bank_falloff.is_finite() || options.bank_falloff < 0.0 {
        return Err(invalid("carve bank_falloff must be finite and >= 0"));
    }
    if !options.depth.is_finite() {
        return Err(invalid("carve depth must be finite"));
    }
    if options.target_elevation.is_some_and(|z| !z.is_finite()) {
        return Err(invalid("carve target_elevation must be finite"));
    }
    Ok(())
}

/// Detect whether `source` is a closed-base heightfield solid (flat downward-facing bottom plane
/// at `min_z` with >= 4 vertices) and return the set of bottom-plane vertex IDs to keep pinned.
fn detect_closed_base_vertices(
    source: &PolyMesh,
) -> Result<(BTreeSet<VertexId>, f64, f64), ModelError> {
    let mut min_z = f64::INFINITY;
    let mut max_z = f64::NEG_INFINITY;
    for p in source.vertices.values() {
        let z = f64::from(p[2]);
        min_z = min_z.min(z);
        max_z = max_z.max(z);
    }
    let height_span = max_z - min_z;
    if height_span <= 1e-5 {
        return Ok((BTreeSet::new(), min_z, height_span));
    }

    let z_tol = 1e-5 * height_span.max(1.0);
    let tri = triangulate(source)?;
    let mut bottom_verts = BTreeSet::new();

    for &[a, b, c] in &tri.mesh.triangles {
        let i0 = a as usize;
        let i1 = b as usize;
        let i2 = c as usize;
        let p0 = tri.mesh.positions[i0].map(f64::from);
        let p1 = tri.mesh.positions[i1].map(f64::from);
        let p2 = tri.mesh.positions[i2].map(f64::from);
        if (p0[2] - min_z).abs() <= z_tol
            && (p1[2] - min_z).abs() <= z_tol
            && (p2[2] - min_z).abs() <= z_tol
            && let Some(n) = normalize64(cross(sub64(p1, p0), sub64(p2, p0)))
            && n[2] < -0.9
        {
            bottom_verts.insert(tri.vertex_ids[i0]);
            bottom_verts.insert(tri.vertex_ids[i1]);
            bottom_verts.insert(tri.vertex_ids[i2]);
        }
    }

    if bottom_verts.len() >= 4 {
        Ok((bottom_verts, min_z, height_span))
    } else {
        Ok((BTreeSet::new(), min_z, height_span))
    }
}

/// If carving deformed any undeclared 4-vertex hole-free terrain quad out of planarity, assign a
/// valid piecewise-planar `QuadDiagonal` so validation preserves the quad mesh cleanly.
fn repair_nonplanar_quads(mesh: &mut PolyMesh) -> Result<(), ModelError> {
    let face_ids: Vec<FaceId> = mesh.faces.keys().copied().collect();
    for fid in face_ids {
        let needs_diag = {
            let face = &mesh.faces[&fid];
            face.vertices.len() == 4
                && face.hole_starts.is_empty()
                && face.hole_names.is_empty()
                && face.quad_diagonal.is_none()
                && face_projection(mesh, face).is_err()
        };
        if needs_diag {
            let mut p = [[0.0_f32; 3]; 4];
            for (slot, &vid) in p.iter_mut().zip(&mesh.faces[&fid].vertices) {
                *slot = *mesh
                    .vertices
                    .get(&vid)
                    .ok_or_else(|| invalid("missing quad vertex"))?;
            }
            let chosen = if quad::triangles_from_positions_array(p, QuadDiagonal::ZeroTwo).is_ok() {
                QuadDiagonal::ZeroTwo
            } else {
                QuadDiagonal::OneThree
            };
            mesh.faces.get_mut(&fid).unwrap().quad_diagonal = Some(chosen);
        }
    }
    Ok(())
}

/// Carve a smooth road, sunken river channel, or flat plateau pad along an XY polyline on a
/// terrain/heightfield mesh, optionally baking terrain-splat `COLOR_0` vertex colors.
pub fn carve_heightfield_path(
    source: &PolyMesh,
    options: &CarvePathOptions,
) -> Result<CarvePathReport, ModelError> {
    validate(source)?;
    if source.vertices.is_empty() || source.faces.is_empty() {
        return Err(invalid("carve_heightfield_path requires a non-empty mesh"));
    }
    validate_carve_path_options(options)?;

    let (bottom_verts, min_z, height_span) = detect_closed_base_vertices(source)?;
    let is_closed_base = !bottom_verts.is_empty();
    let min_allowed_z = min_z + 0.05 * height_span.max(0.1);

    // Collect candidate top vertices in deterministic VertexId order.
    let top_vertices: Vec<(VertexId, [f32; 3])> = source
        .vertices
        .iter()
        .filter(|(vid, _)| !bottom_verts.contains(vid))
        .map(|(&vid, &pos)| (vid, pos))
        .collect();
    if top_vertices.is_empty() {
        return Err(invalid("no modifiable top surface vertices found"));
    }

    // Compute smooth reference elevation at each polyline control point.
    let search_radius = (f64::from(options.width) + f64::from(options.bank_falloff)).max(1e-3);
    let mut ctrl_z = Vec::with_capacity(options.points.len());
    if let Some(z0) = options.target_elevation {
        ctrl_z.resize(options.points.len(), f64::from(z0));
    } else {
        for &[px, py] in &options.points {
            let pxf = f64::from(px);
            let pyf = f64::from(py);
            let mut w_sum = 0.0_f64;
            let mut z_sum = 0.0_f64;
            let mut nearest_d = f64::INFINITY;
            let mut nearest_z = f64::from(top_vertices[0].1[2]);

            for &(_, pos) in &top_vertices {
                let d = (f64::from(pos[0]) - pxf).hypot(f64::from(pos[1]) - pyf);
                let vz = f64::from(pos[2]);
                if d < nearest_d {
                    nearest_d = d;
                    nearest_z = vz;
                }
                if d <= search_radius {
                    let w = 1.0 / (d + 1e-3);
                    w_sum += w;
                    z_sum += w * vz;
                }
            }
            if w_sum > 0.0 {
                ctrl_z.push(z_sum / w_sum);
            } else {
                ctrl_z.push(nearest_z);
            }
        }
    }
    let mean_path_z = ctrl_z.iter().sum::<f64>() / (ctrl_z.len() as f64);

    let r0 = 0.5 * f64::from(options.width);
    let r1 = r0 + f64::from(options.bank_falloff);
    let depth = f64::from(options.depth);
    let plateau_z = options
        .target_elevation
        .map(f64::from)
        .unwrap_or(mean_path_z);

    let mut out = source.clone();
    let mut modified_vertices = 0usize;
    let mut min_delta_z = f32::INFINITY;
    let mut max_delta_z = f32::NEG_INFINITY;

    for &(vid, pos) in &top_vertices {
        let xy = [f64::from(pos[0]), f64::from(pos[1])];
        let mut best_d = f64::INFINITY;
        let mut best_z_path = mean_path_z;

        for seg_idx in 0..options.points.len() - 1 {
            let a = [
                f64::from(options.points[seg_idx][0]),
                f64::from(options.points[seg_idx][1]),
            ];
            let b = [
                f64::from(options.points[seg_idx + 1][0]),
                f64::from(options.points[seg_idx + 1][1]),
            ];
            let (d, t) = point_to_segment_distance_2d(xy, a, b);
            if d < best_d {
                best_d = d;
                best_z_path = ctrl_z[seg_idx] + t * (ctrl_z[seg_idx + 1] - ctrl_z[seg_idx]);
            }
        }

        if best_d < r1 {
            let w = if best_d <= r0 || options.bank_falloff <= 0.0 {
                1.0
            } else {
                1.0 - smoothstep(r0, r1, best_d)
            };
            let z_goal = match options.kind {
                CarveKind::Road => best_z_path + depth,
                CarveKind::River => best_z_path - depth.abs(),
                CarveKind::Plateau => plateau_z,
            };
            let z_orig = f64::from(pos[2]);
            let mut z_new = z_orig + w * (z_goal - z_orig);
            if is_closed_base {
                z_new = z_new.max(min_allowed_z);
            }
            let z_new_f32 = z_new as f32;
            let dz = z_new_f32 - pos[2];
            if let Some(slot) = out.vertices.get_mut(&vid) {
                slot[2] = z_new_f32;
            }
            if dz.abs() > 1e-7 {
                modified_vertices += 1;
                min_delta_z = min_delta_z.min(dz);
                max_delta_z = max_delta_z.max(dz);
            }
        }
    }

    if modified_vertices == 0 {
        min_delta_z = 0.0;
        max_delta_z = 0.0;
    }

    repair_nonplanar_quads(&mut out)?;
    validate(&out)?;

    if options.paint_vertex_colors {
        let vcolor_report = bake_vertex_colors(
            &out,
            &VertexColorOptions {
                mode: VertexColorMode::TerrainSplat,
                path_points: options.points.clone(),
                path_half_width: 0.5 * options.width,
                path_falloff: options.bank_falloff,
                ..VertexColorOptions::default()
            },
        )?;
        out = vcolor_report.mesh;
    }

    Ok(CarvePathReport {
        mesh: out,
        stats: CarvePathStats {
            kind: options.kind,
            modified_vertices,
            min_delta_z,
            max_delta_z,
            painted_vertex_colors: options.paint_vertex_colors,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::evaluate_reference;
    use crate::export_checks::check_glb_bytes;
    use crate::game::{self, GameOperation, HeightfieldDiagonal, Surface};
    use serde_json::{Value, json};

    fn make_beveled_box() -> PolyMesh {
        let plan = game::plan(
            &PolyMesh::default(),
            &GameOperation::Create {
                surface: Surface::RoundedBox {
                    size: [3.0, 2.4, 1.8],
                    radius: 0.25,
                    segments: 2,
                },
                origin: [0.0, 0.0, 0.0],
                material: 0,
            },
        )
        .unwrap();
        evaluate_reference(&plan).unwrap()
    }

    fn make_rolling_heightfield(divisions: [u32; 2], base: Option<f32>) -> PolyMesh {
        let nx = divisions[0] as usize;
        let ny = divisions[1] as usize;
        let mut heights = Vec::with_capacity((nx + 1) * (ny + 1));
        for y in 0..=ny {
            for x in 0..=nx {
                let fx = x as f32 / nx as f32;
                let fy = y as f32 / ny as f32;
                let ridge = 1.4 * (fx * std::f32::consts::PI).sin()
                    + 0.7 * (fy * std::f32::consts::TAU).cos();
                let h = 1.8 + ridge + 0.35 * ((fx - 0.5).powi(2) + (fy - 0.5).powi(2));
                heights.push(h);
            }
        }
        let plan = game::plan(
            &PolyMesh::default(),
            &GameOperation::Create {
                surface: Surface::Heightfield {
                    size: [12.0, 12.0],
                    divisions,
                    heights,
                    diagonal: HeightfieldDiagonal::SouthwestNortheast,
                    base,
                },
                origin: [0.0, 0.0, 0.0],
                material: 0,
            },
        )
        .unwrap();
        evaluate_reference(&plan).unwrap()
    }

    fn glb_json_chunk(glb: &[u8]) -> Value {
        assert!(glb.len() >= 20, "GLB too short");
        assert_eq!(&glb[0..4], b"glTF");
        let json_len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        assert_eq!(&glb[16..20], b"JSON");
        serde_json::from_slice(&glb[20..20 + json_len]).unwrap()
    }

    #[test]
    fn bake_vertex_colors_all_four_modes_populate_valid_glb_color0() {
        let box_mesh = make_beveled_box();
        let terrain_mesh = make_rolling_heightfield([12, 12], None);

        let modes = [
            VertexColorMode::AmbientOcclusion,
            VertexColorMode::Curvature,
            VertexColorMode::TerrainSplat,
            VertexColorMode::PackedUtility,
        ];

        for mesh in [&box_mesh, &terrain_mesh] {
            for mode in modes {
                let mut opts = VertexColorOptions {
                    mode,
                    ao_samples: 12,
                    ..VertexColorOptions::default()
                };
                if mode == VertexColorMode::TerrainSplat {
                    opts.path_points = vec![[-4.0, -1.0], [0.0, 0.5], [4.0, 1.5]];
                }

                let first = bake_vertex_colors(mesh, &opts).unwrap();
                let second = bake_vertex_colors(mesh, &opts).unwrap();
                assert_eq!(
                    first.mesh, second.mesh,
                    "mode {mode:?} must be deterministic"
                );
                assert_eq!(
                    first.stats, second.stats,
                    "stats for mode {mode:?} must be deterministic"
                );
                assert_eq!(first.stats.mode, mode);
                assert_eq!(first.stats.colored_faces, mesh.faces.len());
                assert_eq!(first.stats.colored_vertices, mesh.vertices.len());
                assert!(
                    (0.0..=1.0).contains(&first.stats.min_ao)
                        && (0.0..=1.0).contains(&first.stats.max_ao)
                        && first.stats.min_ao <= first.stats.max_ao
                );
                assert!(first.mesh.game_attributes.validate(&first.mesh).is_ok());

                if mode == VertexColorMode::TerrainSplat {
                    for corners in first.mesh.game_attributes.colors.values() {
                        for rgba in corners {
                            let rgb_sum = rgba[0] + rgba[1] + rgba[2];
                            assert!(
                                (rgb_sum - 1.0).abs() < 1e-4,
                                "TerrainSplat RGB weights must sum to ~1.0, got {rgb_sum}"
                            );
                        }
                    }
                }

                let glb_bytes =
                    game::export::glb(&first.mesh, &game::export::Options::default()).unwrap();
                let check = check_glb_bytes(&glb_bytes).unwrap();
                assert_eq!(check["ok"], json!(true), "{check}");

                let doc = glb_json_chunk(&glb_bytes);
                let prims = doc["meshes"][0]["primitives"].as_array().unwrap();
                assert!(!prims.is_empty());
                for prim in prims {
                    assert!(
                        prim["attributes"].get("COLOR_0").is_some(),
                        "expected COLOR_0 attribute in GLB primitive for mode {mode:?}"
                    );
                }
            }
        }

        // Validation guards reject empty meshes and out-of-range parameters.
        assert!(bake_vertex_colors(&PolyMesh::default(), &VertexColorOptions::default()).is_err());
        assert!(
            bake_vertex_colors(
                &box_mesh,
                &VertexColorOptions {
                    ao_samples: 2,
                    ..VertexColorOptions::default()
                },
            )
            .is_err()
        );
        assert!(
            bake_vertex_colors(
                &box_mesh,
                &VertexColorOptions {
                    ao_radius_fraction: 0.01,
                    ..VertexColorOptions::default()
                },
            )
            .is_err()
        );
    }

    #[test]
    fn carve_heightfield_path_road_river_and_plateau_preserve_validity() {
        let open_terrain = make_rolling_heightfield([12, 12], None);
        let closed_terrain = make_rolling_heightfield([12, 12], Some(-2.0));
        let path = vec![[-5.0, -2.5], [0.0, 0.0], [5.0, 2.5]];

        let cases = [
            (
                CarveKind::Road,
                CarvePathOptions {
                    kind: CarveKind::Road,
                    points: path.clone(),
                    width: 1.8,
                    bank_falloff: 1.4,
                    depth: 0.0,
                    target_elevation: None,
                    paint_vertex_colors: true,
                },
            ),
            (
                CarveKind::River,
                CarvePathOptions {
                    kind: CarveKind::River,
                    points: path.clone(),
                    width: 1.6,
                    bank_falloff: 1.2,
                    depth: 0.9,
                    target_elevation: None,
                    paint_vertex_colors: true,
                },
            ),
            (
                CarveKind::Plateau,
                CarvePathOptions {
                    kind: CarveKind::Plateau,
                    points: vec![[-2.0, -1.0], [2.0, 1.0]],
                    width: 3.0,
                    bank_falloff: 1.5,
                    depth: 0.0,
                    target_elevation: Some(2.6),
                    paint_vertex_colors: true,
                },
            ),
        ];

        for (is_closed, terrain) in [(false, &open_terrain), (true, &closed_terrain)] {
            let base_verts: BTreeSet<VertexId> = if is_closed {
                terrain
                    .vertices
                    .iter()
                    .filter(|(_, p)| (p[2] - (-2.0)).abs() < 1e-5)
                    .map(|(&id, _)| id)
                    .collect()
            } else {
                BTreeSet::new()
            };

            for (kind, opts) in &cases {
                let report = carve_heightfield_path(terrain, opts).unwrap();
                assert_eq!(report.stats.kind, *kind);
                assert!(
                    report.stats.modified_vertices > 0,
                    "expected modified vertices for {kind:?} (closed={is_closed})"
                );
                if *kind == CarveKind::River {
                    assert!(
                        report.stats.min_delta_z < -0.2,
                        "expected River to lower center vertices (min_delta_z={})",
                        report.stats.min_delta_z
                    );
                }
                assert!(report.stats.painted_vertex_colors);
                assert_eq!(
                    report.mesh.game_attributes.colors.len(),
                    report.mesh.faces.len()
                );
                assert!(validate(&report.mesh).is_ok());

                if is_closed {
                    for &vid in &base_verts {
                        assert_eq!(
                            report.mesh.vertices[&vid][2], -2.0,
                            "closed-base floor vertex must remain untouched"
                        );
                    }
                    for (&vid, pos) in &report.mesh.vertices {
                        if !base_verts.contains(&vid) {
                            assert!(
                                pos[2] > -2.0,
                                "carved top vertex must stay strictly above floor"
                            );
                        }
                    }
                }

                let glb_bytes =
                    game::export::glb(&report.mesh, &game::export::Options::default()).unwrap();
                let check = check_glb_bytes(&glb_bytes).unwrap();
                assert_eq!(check["ok"], json!(true), "{check}");
                let doc = glb_json_chunk(&glb_bytes);
                assert!(
                    doc["meshes"][0]["primitives"][0]["attributes"]
                        .get("COLOR_0")
                        .is_some()
                );
            }
        }

        // Validation rejects degenerate path inputs.
        assert!(
            carve_heightfield_path(
                &open_terrain,
                &CarvePathOptions {
                    points: vec![[0.0, 0.0]],
                    ..CarvePathOptions::default()
                },
            )
            .is_err()
        );
        assert!(
            carve_heightfield_path(
                &open_terrain,
                &CarvePathOptions {
                    points: path,
                    width: 0.0,
                    ..CarvePathOptions::default()
                },
            )
            .is_err()
        );
    }
}
