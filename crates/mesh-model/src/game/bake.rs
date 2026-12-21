//! Zero-dependency procedural PBR texture baker (AO, curvature, tangent-space normal).
use super::*;

/// Parameters controlling procedural PBR map baking into UV0 space.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BakeOptions {
    /// Output square texture resolution in pixels (`64..=1024`, default `256`).
    pub resolution: u32,
    /// Number of deterministic cosine-weighted hemisphere rays per texel (`4..=64`, default `16`).
    pub ao_samples: u32,
    /// Maximum ambient-occlusion ray distance. `None` uses `0.35 * bbox_diag`.
    pub ao_radius: Option<f32>,
    /// Whether to bake the ambient-occlusion RGB PNG.
    pub bake_ao: bool,
    /// Whether to bake the vertex-curvature RGB PNG.
    pub bake_curvature: bool,
    /// Whether to bake the tangent-space normal RGB PNG.
    pub bake_normal: bool,
    /// Number of 8-neighbor gutter dilation passes (`0..=16`, default `4`).
    pub dilation_px: u32,
}

impl Default for BakeOptions {
    fn default() -> Self {
        Self {
            resolution: 256,
            ao_samples: 16,
            ao_radius: None,
            bake_ao: true,
            bake_curvature: true,
            bake_normal: true,
            dilation_px: 4,
        }
    }
}

/// Parameters controlling high-poly to low-poly PBR map baking into the low-poly UV0 space.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HighToLowBakeOptions {
    pub bake: BakeOptions,
    /// Outward offset along the low-poly smooth normal before casting inward rays into the high-poly mesh.
    /// `None` uses `0.08 * bbox_diag`.
    pub cage_distance: Option<f32>,
    /// Maximum inward ray search distance past the low-poly surface.
    /// `None` uses `0.25 * bbox_diag`.
    pub max_ray_distance: Option<f32>,
}

/// Baked RGB PNG maps and rasterization statistics.
#[derive(Clone, Debug, PartialEq)]
pub struct BakedMaps {
    pub resolution: u32,
    pub ao_png: Option<Vec<u8>>,
    pub curvature_png: Option<Vec<u8>>,
    pub normal_png: Option<Vec<u8>>,
    pub coverage: f32,
    pub mean_ao: f32,
    pub rasterized_texels: usize,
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
fn float_to_u8(v: f64) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

#[inline]
fn texel_angle(x: u32, y: u32) -> f64 {
    let mut h = x.wrapping_mul(0x9E37_79B9) ^ y.wrapping_mul(0x85EB_CA6B);
    h ^= h >> 13;
    h = h.wrapping_mul(0xC2B2_AE35);
    h ^= h >> 16;
    (f64::from(h) / f64::from(u32::MAX)) * std::f64::consts::TAU
}

#[inline]
fn worker_count() -> usize {
    std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .clamp(1, 16)
}

#[derive(Clone, Copy)]
struct TexelHit {
    tri: u32,
    b0: f64,
    b1: f64,
    b2: f64,
}

impl TexelHit {
    const EMPTY: Self = Self {
        tri: u32::MAX,
        b0: 0.0,
        b1: 0.0,
        b2: 0.0,
    };
}

#[derive(Clone, Copy)]
struct ProceduralTriData {
    orig_ti: u32,
    p0: [f64; 3],
    p1: [f64; 3],
    p2: [f64; 3],
    n_g: [f64; 3],
    basis_u: [f64; 3],
    basis_v: [f64; 3],
    ns0: [f64; 3],
    ns1: [f64; 3],
    ns2: [f64; 3],
    tan0: [f64; 4],
    tan1: [f64; 4],
    tan2: [f64; 4],
    k: [f64; 3],
}

#[derive(Clone, Copy)]
struct HighToLowTriData {
    p0: [f64; 3],
    p1: [f64; 3],
    p2: [f64; 3],
    n_g_low: [f64; 3],
    ns0: [f64; 3],
    ns1: [f64; 3],
    ns2: [f64; 3],
    tan0: [f64; 4],
    tan1: [f64; 4],
    tan2: [f64; 4],
}

#[derive(Clone, Copy)]
struct RasterTri {
    uv0: [f64; 2],
    du1: f64,
    dv1: f64,
    du2: f64,
    dv2: f64,
    inv_denom: f64,
    x_min: usize,
    x_max: usize,
    y_min: usize,
    y_max: usize,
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
struct BvhHit {
    u: f64,
    v: f64,
    orig_idx: u32,
}

#[derive(Clone, Copy)]
struct BvhTri {
    p0: [f64; 3],
    e1: [f64; 3],
    e2: [f64; 3],
    orig_idx: u32,
}

struct BvhNode {
    min: [f64; 3],
    max: [f64; 3],
    left_or_first: u32,
    right_or_count: u32,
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
                orig_idx: t.orig_idx,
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
    ) -> u32 {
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
            let idx = nodes.len() as u32;
            nodes.push(BvhNode {
                min,
                max,
                left_or_first: start as u32,
                right_or_count: len as u32,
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
        let idx = nodes.len() as u32;
        nodes.push(BvhNode {
            min,
            max,
            left_or_first: 0,
            right_or_count: 0,
            is_leaf: false,
        });
        let left = Self::build_node(nodes, tris, start, mid, depth + 1);
        let right = Self::build_node(nodes, tris, start + mid, len - mid, depth + 1);
        nodes[idx as usize].left_or_first = left;
        nodes[idx as usize].right_or_count = right;
        idx
    }

    #[inline]
    fn closest_hit(&self, origin: [f64; 3], dir: [f64; 3], t_min: f64, t_max: f64) -> Option<f64> {
        if self.nodes.is_empty() {
            return None;
        }
        let par = [
            dir[0].abs() <= 1e-15,
            dir[1].abs() <= 1e-15,
            dir[2].abs() <= 1e-15,
        ];
        if !(par[0] || par[1] || par[2]) {
            self.closest_hit_fast(origin, dir, t_min, t_max)
        } else {
            self.closest_hit_par(origin, dir, par, t_min, t_max)
        }
    }

    fn closest_hit_fast(
        &self,
        origin: [f64; 3],
        dir: [f64; 3],
        t_min: f64,
        t_max: f64,
    ) -> Option<f64> {
        let inv_dir = [1.0 / dir[0], 1.0 / dir[1], 1.0 / dir[2]];
        let neg = [inv_dir[0] < 0.0, inv_dir[1] < 0.0, inv_dir[2] < 0.0];
        let root = &self.nodes[0];
        aabb_hit_fast(root.min, root.max, origin, inv_dir, neg, t_min, t_max)?;

        let mut best_t = t_max;
        let mut hit_any = false;
        let mut stack = [(0u32, 0.0_f64); 64];
        let mut sp = 0usize;
        let mut curr = 0u32;

        loop {
            let node = &self.nodes[curr as usize];
            if node.is_leaf {
                let start = node.left_or_first as usize;
                let end = start + node.right_or_count as usize;
                for tri in &self.tris[start..end] {
                    if let Some((t, _, _)) = intersect_tri(tri, origin, dir, t_min, best_t)
                        && (!hit_any || t < best_t)
                    {
                        best_t = t;
                        hit_any = true;
                    }
                }
            } else {
                let l_idx = node.left_or_first;
                let r_idx = node.right_or_count;
                let l_node = &self.nodes[l_idx as usize];
                let r_node = &self.nodes[r_idx as usize];
                let l_hit =
                    aabb_hit_fast(l_node.min, l_node.max, origin, inv_dir, neg, t_min, best_t);
                let r_hit =
                    aabb_hit_fast(r_node.min, r_node.max, origin, inv_dir, neg, t_min, best_t);
                match (l_hit, r_hit) {
                    (Some(lt), Some(rt)) => {
                        if lt <= rt {
                            if sp < stack.len() {
                                stack[sp] = (r_idx, rt);
                                sp += 1;
                            }
                            curr = l_idx;
                            continue;
                        } else {
                            if sp < stack.len() {
                                stack[sp] = (l_idx, lt);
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
            loop {
                if sp == 0 {
                    return hit_any.then_some(best_t);
                }
                sp -= 1;
                let (next_idx, next_t) = stack[sp];
                if next_t <= best_t {
                    curr = next_idx;
                    break;
                }
            }
        }
    }

    fn closest_hit_par(
        &self,
        origin: [f64; 3],
        dir: [f64; 3],
        par: [bool; 3],
        t_min: f64,
        t_max: f64,
    ) -> Option<f64> {
        let inv_dir = [
            if par[0] { 0.0 } else { 1.0 / dir[0] },
            if par[1] { 0.0 } else { 1.0 / dir[1] },
            if par[2] { 0.0 } else { 1.0 / dir[2] },
        ];
        let neg = [inv_dir[0] < 0.0, inv_dir[1] < 0.0, inv_dir[2] < 0.0];
        let root = &self.nodes[0];
        aabb_hit_par(root.min, root.max, origin, inv_dir, par, neg, t_min, t_max)?;

        let mut best_t = t_max;
        let mut hit_any = false;
        let mut stack = [(0u32, 0.0_f64); 64];
        let mut sp = 0usize;
        let mut curr = 0u32;

        loop {
            let node = &self.nodes[curr as usize];
            if node.is_leaf {
                let start = node.left_or_first as usize;
                let end = start + node.right_or_count as usize;
                for tri in &self.tris[start..end] {
                    if let Some((t, _, _)) = intersect_tri(tri, origin, dir, t_min, best_t)
                        && (!hit_any || t < best_t)
                    {
                        best_t = t;
                        hit_any = true;
                    }
                }
            } else {
                let l_idx = node.left_or_first;
                let r_idx = node.right_or_count;
                let l_node = &self.nodes[l_idx as usize];
                let r_node = &self.nodes[r_idx as usize];
                let l_hit = aabb_hit_par(
                    l_node.min, l_node.max, origin, inv_dir, par, neg, t_min, best_t,
                );
                let r_hit = aabb_hit_par(
                    r_node.min, r_node.max, origin, inv_dir, par, neg, t_min, best_t,
                );
                match (l_hit, r_hit) {
                    (Some(lt), Some(rt)) => {
                        if lt <= rt {
                            if sp < stack.len() {
                                stack[sp] = (r_idx, rt);
                                sp += 1;
                            }
                            curr = l_idx;
                            continue;
                        } else {
                            if sp < stack.len() {
                                stack[sp] = (l_idx, lt);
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
            loop {
                if sp == 0 {
                    return hit_any.then_some(best_t);
                }
                sp -= 1;
                let (next_idx, next_t) = stack[sp];
                if next_t <= best_t {
                    curr = next_idx;
                    break;
                }
            }
        }
    }

    fn closest_hit_info(
        &self,
        origin: [f64; 3],
        dir: [f64; 3],
        t_min: f64,
        t_max: f64,
    ) -> Option<BvhHit> {
        if self.nodes.is_empty() {
            return None;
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
        root_hit?;

        let mut best_t = t_max;
        let mut best_tri_pos = usize::MAX;
        let mut best_hit: Option<BvhHit> = None;
        let mut stack = [(0u32, 0.0_f64); 64];
        let mut sp = 0usize;
        let mut curr = 0u32;

        // Near-child-first pruning with exact left-before-right DFS tie-breaking via `tri_pos`:
        // since left-before-right DFS visits `self.tris` in strictly increasing index order,
        // breaking exact `t == best_t` ties by smaller `tri_pos` is bit-exact identical.
        loop {
            let node = &self.nodes[curr as usize];
            if node.is_leaf {
                let start = node.left_or_first as usize;
                let end = start + node.right_or_count as usize;
                for (offset, tri) in self.tris[start..end].iter().enumerate() {
                    let tri_pos = start + offset;
                    if let Some((t, u, v)) = intersect_tri(tri, origin, dir, t_min, best_t)
                        && (best_hit.is_none()
                            || t < best_t
                            || (t == best_t && tri_pos < best_tri_pos))
                    {
                        best_t = t;
                        best_tri_pos = tri_pos;
                        best_hit = Some(BvhHit {
                            u,
                            v,
                            orig_idx: tri.orig_idx,
                        });
                    }
                }
            } else {
                let l_idx = node.left_or_first;
                let r_idx = node.right_or_count;
                let l_node = &self.nodes[l_idx as usize];
                let r_node = &self.nodes[r_idx as usize];
                let (l_hit, r_hit) = if any_par {
                    (
                        aabb_hit_par(
                            l_node.min, l_node.max, origin, inv_dir, par, neg, t_min, best_t,
                        ),
                        aabb_hit_par(
                            r_node.min, r_node.max, origin, inv_dir, par, neg, t_min, best_t,
                        ),
                    )
                } else {
                    (
                        aabb_hit_fast(l_node.min, l_node.max, origin, inv_dir, neg, t_min, best_t),
                        aabb_hit_fast(r_node.min, r_node.max, origin, inv_dir, neg, t_min, best_t),
                    )
                };
                match (l_hit, r_hit) {
                    (Some(lt), Some(rt)) => {
                        if lt <= rt {
                            if sp < stack.len() {
                                stack[sp] = (r_idx, rt);
                                sp += 1;
                            }
                            curr = l_idx;
                            continue;
                        } else {
                            if sp < stack.len() {
                                stack[sp] = (l_idx, lt);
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
            loop {
                if sp == 0 {
                    return best_hit;
                }
                sp -= 1;
                let (next_idx, next_t) = stack[sp];
                if next_t <= best_t {
                    curr = next_idx;
                    break;
                }
            }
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
fn intersect_tri(
    tri: &BvhTri,
    origin: [f64; 3],
    dir: [f64; 3],
    t_min: f64,
    t_max: f64,
) -> Option<(f64, f64, f64)> {
    let pvec = cross(dir, tri.e2);
    let det = dot(tri.e1, pvec);
    if det.abs() <= 1e-12 {
        return None;
    }
    let inv_det = 1.0 / det;
    let tvec = sub64(origin, tri.p0);
    let u = dot(tvec, pvec) * inv_det;
    if !(-1e-7..=1.0 + 1e-7).contains(&u) {
        return None;
    }
    let qvec = cross(tvec, tri.e1);
    let v = dot(dir, qvec) * inv_det;
    if v < -1e-7 || u + v > 1.0 + 1e-7 {
        return None;
    }
    let t = dot(tri.e2, qvec) * inv_det;
    if (t_min..=t_max).contains(&t) {
        Some((t, u, v))
    } else {
        None
    }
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

enum TriVertexLookup {
    Flat { min_id: u64, table: Vec<u32> },
    Map(crate::fast_hash::FastHashMap<VertexId, u32>),
}

impl TriVertexLookup {
    fn from_ids(vertex_ids: &[VertexId]) -> Self {
        let count = vertex_ids.len();
        if count == 0 {
            return Self::Flat {
                min_id: 0,
                table: Vec::new(),
            };
        }
        let mut min_id = u64::MAX;
        let mut max_id = 0u64;
        for &vid in vertex_ids {
            min_id = min_id.min(vid.0);
            max_id = max_id.max(vid.0);
        }
        let span = max_id - min_id;
        let limit = (count.max(64) as u64).saturating_mul(4);
        if span <= limit && (count as u64) < u64::from(u32::MAX) {
            let mut table = vec![u32::MAX; (span as usize) + 1];
            for (i, &vid) in vertex_ids.iter().enumerate() {
                table[(vid.0 - min_id) as usize] = i as u32;
            }
            Self::Flat { min_id, table }
        } else {
            let mut map = crate::fast_hash::map_with_capacity(count);
            for (i, &vid) in vertex_ids.iter().enumerate() {
                map.insert(vid, i as u32);
            }
            Self::Map(map)
        }
    }

    #[inline]
    fn get(&self, id: VertexId) -> Option<u32> {
        match self {
            Self::Flat { min_id, table } => {
                let offset = id.0.checked_sub(*min_id)?;
                let idx = *table.get(offset as usize)?;
                (idx != u32::MAX).then_some(idx)
            }
            Self::Map(map) => map.get(&id).copied(),
        }
    }
}

fn fallback_tangent_frame(normal: [f32; 3]) -> Result<[f32; 4], ModelError> {
    let n = unit(normal.map(f64::from))?;
    let axis = if n[0].abs() < 0.9 {
        [1., 0., 0.]
    } else {
        [0., 1., 0.]
    };
    let t = unit(cross(axis, n))?;
    Ok([t[0] as f32, t[1] as f32, t[2] as f32, 1.])
}

/// Bit-exact equivalent of `crate::game::export::tangents(mesh)` reusing an already-computed
/// triangulation and corner normals without redundant validation or re-triangulation.
fn tangents_for_triangulation(
    triangulation: &Triangulation,
    corner_normals: &[[[f32; 3]; 3]],
) -> Result<Vec<[[f32; 4]; 3]>, ModelError> {
    struct Geometry<'a> {
        positions: &'a [[f32; 3]],
        triangles: &'a [[u32; 3]],
        uvs: &'a [[[f32; 2]; 3]],
        normals: &'a [[[f32; 3]; 3]],
        output: Vec<[[f32; 4]; 3]>,
    }
    impl mikktspace::Geometry for Geometry<'_> {
        fn num_faces(&self) -> usize {
            self.triangles.len()
        }
        fn num_vertices_of_face(&self, _: usize) -> usize {
            3
        }
        fn position(&self, f: usize, v: usize) -> [f32; 3] {
            self.positions[self.triangles[f][v] as usize]
        }
        fn normal(&self, f: usize, v: usize) -> [f32; 3] {
            self.normals[f][v]
        }
        fn tex_coord(&self, f: usize, v: usize) -> [f32; 2] {
            self.uvs[f][v]
        }
        fn set_tangent_encoded(&mut self, t: [f32; 4], f: usize, v: usize) {
            self.output[f][v] = t;
        }
    }

    let try_mikk = || -> Result<Vec<[[f32; 4]; 3]>, ModelError> {
        let uvs = triangulation.mesh.corner_uvs.as_slice();
        for uv in uvs {
            let det = (uv[1][0] as f64 - uv[0][0] as f64) * (uv[2][1] as f64 - uv[0][1] as f64)
                - (uv[1][1] as f64 - uv[0][1] as f64) * (uv[2][0] as f64 - uv[0][0] as f64);
            if det.abs() <= 1e-20 {
                return Err(invalid("MikkTSpace requires nondegenerate UV0 triangles"));
            }
        }
        let mut g = Geometry {
            positions: triangulation.mesh.positions.as_slice(),
            triangles: triangulation.mesh.triangles.as_slice(),
            uvs,
            normals: corner_normals,
            output: vec![[[f32::NAN; 4]; 3]; triangulation.mesh.triangles.len()],
        };
        if !mikktspace::generate_tangents(&mut g)
            || g.output.iter().flatten().flatten().any(|v| !v.is_finite())
        {
            return Err(invalid("MikkTSpace tangent generation failed"));
        }
        for (triangle, ns) in g.output.iter_mut().zip(corner_normals) {
            for (frame, &normal) in triangle.iter_mut().zip(ns) {
                let n = unit(normal.map(f64::from))?;
                let raw = [frame[0] as f64, frame[1] as f64, frame[2] as f64];
                let length = dot(raw, raw).sqrt();
                let orthogonal = dot(raw, n);
                if !length.is_finite()
                    || (length - 1.).abs() > 1e-3
                    || orthogonal.abs() > 1e-3
                    || ![-1., 1.].contains(&frame[3])
                {
                    return Err(unsupported(
                        "MikkTSpace produced an unsupported nonunit or nonorthogonal tangent frame",
                    ));
                }
                let tangent = unit(std::array::from_fn(|k| raw[k] - n[k] * orthogonal))?;
                frame[..3].copy_from_slice(&tangent.map(|x| x as f32));
            }
        }
        Ok(g.output)
    };

    match try_mikk() {
        Ok(t) => Ok(t),
        Err(_) => corner_normals
            .iter()
            .map(|ns| {
                let mut result = [[0.; 4]; 3];
                for (i, &n) in ns.iter().enumerate() {
                    result[i] = fallback_tangent_frame(n)?;
                }
                Ok(result)
            })
            .collect(),
    }
}

fn compute_vertex_curvatures(
    mesh: &PolyMesh,
    triangulation: &Triangulation,
) -> Result<Vec<f64>, ModelError> {
    let num_verts = triangulation.mesh.positions.len();
    let mut v_normals = vec![[0.0_f64; 3]; num_verts];
    for tri in &triangulation.mesh.triangles {
        let idx = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
        let p0 = triangulation.mesh.positions[idx[0]].map(f64::from);
        let p1 = triangulation.mesh.positions[idx[1]].map(f64::from);
        let p2 = triangulation.mesh.positions[idx[2]].map(f64::from);
        let n = cross(sub64(p1, p0), sub64(p2, p0));
        for vi in idx {
            v_normals[vi][0] += n[0];
            v_normals[vi][1] += n[1];
            v_normals[vi][2] += n[2];
        }
    }

    let vid_to_idx = TriVertexLookup::from_ids(&triangulation.vertex_ids);
    let mut directed_edges = Vec::<(u32, u32)>::with_capacity(mesh.edges.len().saturating_mul(2));
    for face in mesh.faces.values() {
        face.for_each_boundary_edge(|[va, vb]| {
            if let (Some(ia), Some(ib)) = (vid_to_idx.get(va), vid_to_idx.get(vb))
                && ia != ib
            {
                directed_edges.push((ia, ib));
                directed_edges.push((ib, ia));
            }
        })?;
    }
    directed_edges.sort_unstable();
    directed_edges.dedup();

    let mut curvatures = vec![0.0_f64; num_verts];
    let mut edge_pos = 0usize;
    while edge_pos < directed_edges.len() {
        let vi_u32 = directed_edges[edge_pos].0;
        let start = edge_pos;
        while edge_pos < directed_edges.len() && directed_edges[edge_pos].0 == vi_u32 {
            edge_pos += 1;
        }
        let vi = vi_u32 as usize;
        let Some(n_v) = normalize64(v_normals[vi]) else {
            continue;
        };
        let v_pos = triangulation.mesh.positions[vi].map(f64::from);
        let mut offset_sum = [0.0_f64; 3];
        let mut edge_len_sum = 0.0_f64;
        for &(_, ni_u32) in &directed_edges[start..edge_pos] {
            let diff = sub64(
                triangulation.mesh.positions[ni_u32 as usize].map(f64::from),
                v_pos,
            );
            offset_sum[0] += diff[0];
            offset_sum[1] += diff[1];
            offset_sum[2] += diff[2];
            edge_len_sum += dot(diff, diff).sqrt();
        }
        if edge_len_sum > 1e-12 {
            // Convex corners have dot(avg_nbr - v, n_v) < 0 => positive curvature (+k).
            // Concave cavities have dot(avg_nbr - v, n_v) > 0 => negative curvature (-k).
            curvatures[vi] = (-dot(offset_sum, n_v) / edge_len_sum).clamp(-1.0, 1.0);
        }
    }
    Ok(curvatures)
}

#[inline]
fn average_bake_neighbors(
    res: usize,
    x: usize,
    y: usize,
    filled: &[bool],
    ao_buf: Option<&[u8]>,
    curv_buf: Option<&[u8]>,
    norm_buf: Option<&[u8]>,
) -> Option<([u8; 3], [u8; 3], [u8; 3])> {
    let y_lo = y.saturating_sub(1);
    let y_hi = (y + 1).min(res - 1);
    let x_lo = x.saturating_sub(1);
    let x_hi = (x + 1).min(res - 1);
    let mut count = 0u32;
    let mut ao_acc = [0u32; 3];
    let mut curv_acc = [0u32; 3];
    let mut norm_acc = [0u32; 3];

    for ny in y_lo..=y_hi {
        let row = ny * res;
        for nx in x_lo..=x_hi {
            if nx == x && ny == y {
                continue;
            }
            let nidx = row + nx;
            if !filled[nidx] {
                continue;
            }
            count += 1;
            let off = nidx * 3;
            if let Some(buf) = ao_buf {
                ao_acc[0] += u32::from(buf[off]);
                ao_acc[1] += u32::from(buf[off + 1]);
                ao_acc[2] += u32::from(buf[off + 2]);
            }
            if let Some(buf) = curv_buf {
                curv_acc[0] += u32::from(buf[off]);
                curv_acc[1] += u32::from(buf[off + 1]);
                curv_acc[2] += u32::from(buf[off + 2]);
            }
            if let Some(buf) = norm_buf {
                norm_acc[0] += u32::from(buf[off]);
                norm_acc[1] += u32::from(buf[off + 1]);
                norm_acc[2] += u32::from(buf[off + 2]);
            }
        }
    }
    if count == 0 {
        return None;
    }
    let half = count / 2;
    let ao_px = if ao_buf.is_some() {
        [
            ((ao_acc[0] + half) / count) as u8,
            ((ao_acc[1] + half) / count) as u8,
            ((ao_acc[2] + half) / count) as u8,
        ]
    } else {
        [0; 3]
    };
    let curv_px = if curv_buf.is_some() {
        [
            ((curv_acc[0] + half) / count) as u8,
            ((curv_acc[1] + half) / count) as u8,
            ((curv_acc[2] + half) / count) as u8,
        ]
    } else {
        [0; 3]
    };
    let norm_px = if norm_buf.is_some() {
        [
            ((norm_acc[0] + half) / count) as u8,
            ((norm_acc[1] + half) / count) as u8,
            ((norm_acc[2] + half) / count) as u8,
        ]
    } else {
        [0; 3]
    };
    Some((ao_px, curv_px, norm_px))
}

fn dilate_maps(
    res: usize,
    passes: u32,
    filled: &mut [bool],
    mut ao_buf: Option<&mut [u8]>,
    mut curv_buf: Option<&mut [u8]>,
    mut norm_buf: Option<&mut [u8]>,
) {
    if passes == 0 || res == 0 || (ao_buf.is_none() && curv_buf.is_none() && norm_buf.is_none()) {
        return;
    }
    let total = res * res;
    type DilationUpdate = (usize, [u8; 3], [u8; 3], [u8; 3]);
    let mut updates: Vec<DilationUpdate> = Vec::with_capacity(res.saturating_mul(16));

    // Pass 0: single sequential scan over unfilled pixels touching the UV seam boundary.
    for y in 0..res {
        let row = y * res;
        for x in 0..res {
            let idx = row + x;
            if filled[idx] {
                continue;
            }
            if let Some((ao_px, curv_px, norm_px)) = average_bake_neighbors(
                res,
                x,
                y,
                filled,
                ao_buf.as_deref(),
                curv_buf.as_deref(),
                norm_buf.as_deref(),
            ) {
                updates.push((idx, ao_px, curv_px, norm_px));
            }
        }
    }
    if updates.is_empty() {
        return;
    }
    for &(idx, ao_px, curv_px, norm_px) in &updates {
        filled[idx] = true;
        let off = idx * 3;
        if let Some(buf) = ao_buf.as_deref_mut() {
            buf[off] = ao_px[0];
            buf[off + 1] = ao_px[1];
            buf[off + 2] = ao_px[2];
        }
        if let Some(buf) = curv_buf.as_deref_mut() {
            buf[off] = curv_px[0];
            buf[off + 1] = curv_px[1];
            buf[off + 2] = curv_px[2];
        }
        if let Some(buf) = norm_buf.as_deref_mut() {
            buf[off] = norm_px[0];
            buf[off + 1] = norm_px[1];
            buf[off + 2] = norm_px[2];
        }
    }
    if passes == 1 {
        return;
    }

    // Subsequent passes: expand strictly along the newly filled frontier ring (bit-exact).
    let mut queued = vec![false; total];
    let mut candidates = Vec::<usize>::with_capacity(updates.len().saturating_mul(2));
    for _ in 1..passes {
        candidates.clear();
        for &(idx, _, _, _) in &updates {
            let y = idx / res;
            let x = idx - y * res;
            let y_lo = y.saturating_sub(1);
            let y_hi = (y + 1).min(res - 1);
            let x_lo = x.saturating_sub(1);
            let x_hi = (x + 1).min(res - 1);
            for ny in y_lo..=y_hi {
                let row = ny * res;
                for nx in x_lo..=x_hi {
                    let nidx = row + nx;
                    if !filled[nidx] && !queued[nidx] {
                        queued[nidx] = true;
                        candidates.push(nidx);
                    }
                }
            }
        }
        if candidates.is_empty() {
            break;
        }
        updates.clear();
        for &idx in &candidates {
            queued[idx] = false;
            let y = idx / res;
            let x = idx - y * res;
            if let Some((ao_px, curv_px, norm_px)) = average_bake_neighbors(
                res,
                x,
                y,
                filled,
                ao_buf.as_deref(),
                curv_buf.as_deref(),
                norm_buf.as_deref(),
            ) {
                updates.push((idx, ao_px, curv_px, norm_px));
            }
        }
        if updates.is_empty() {
            break;
        }
        for &(idx, ao_px, curv_px, norm_px) in &updates {
            filled[idx] = true;
            let off = idx * 3;
            if let Some(buf) = ao_buf.as_deref_mut() {
                buf[off] = ao_px[0];
                buf[off + 1] = ao_px[1];
                buf[off + 2] = ao_px[2];
            }
            if let Some(buf) = curv_buf.as_deref_mut() {
                buf[off] = curv_px[0];
                buf[off + 1] = curv_px[1];
                buf[off + 2] = curv_px[2];
            }
            if let Some(buf) = norm_buf.as_deref_mut() {
                buf[off] = norm_px[0];
                buf[off + 1] = norm_px[1];
                buf[off + 2] = norm_px[2];
            }
        }
    }
}

fn encode_rgb_png(resolution: u32, rgb: &[u8]) -> Result<Vec<u8>, ModelError> {
    let mut bytes = Vec::with_capacity((rgb.len() / 4).max(256));
    {
        let mut encoder = png::Encoder::new(&mut bytes, resolution, resolution);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| invalid(format!("failed to write PNG header: {e}")))?;
        writer
            .write_image_data(rgb)
            .map_err(|e| invalid(format!("failed to encode PNG image: {e}")))?;
    }
    Ok(bytes)
}

#[allow(clippy::type_complexity)]
fn encode_baked_pngs(
    resolution: u32,
    workers: usize,
    ao_buf: Option<&[u8]>,
    curv_buf: Option<&[u8]>,
    norm_buf: Option<&[u8]>,
) -> Result<(Option<Vec<u8>>, Option<Vec<u8>>, Option<Vec<u8>>), ModelError> {
    let enabled = usize::from(ao_buf.is_some())
        + usize::from(curv_buf.is_some())
        + usize::from(norm_buf.is_some());
    if workers > 1 && enabled > 1 {
        std::thread::scope(|scope| {
            if let Some(ao) = ao_buf {
                let h_curv =
                    curv_buf.map(|buf| scope.spawn(move || encode_rgb_png(resolution, buf)));
                let h_norm =
                    norm_buf.map(|buf| scope.spawn(move || encode_rgb_png(resolution, buf)));
                let ao_png = Some(encode_rgb_png(resolution, ao)?);
                let curvature_png = match h_curv {
                    Some(h) => Some(h.join().expect("curvature PNG encoder panicked")?),
                    None => None,
                };
                let normal_png = match h_norm {
                    Some(h) => Some(h.join().expect("normal PNG encoder panicked")?),
                    None => None,
                };
                Ok((ao_png, curvature_png, normal_png))
            } else {
                let h_norm =
                    norm_buf.map(|buf| scope.spawn(move || encode_rgb_png(resolution, buf)));
                let curvature_png = match curv_buf {
                    Some(buf) => Some(encode_rgb_png(resolution, buf)?),
                    None => None,
                };
                let normal_png = match h_norm {
                    Some(h) => Some(h.join().expect("normal PNG encoder panicked")?),
                    None => None,
                };
                Ok((None, curvature_png, normal_png))
            }
        })
    } else {
        let ao_png = match ao_buf {
            Some(buf) => Some(encode_rgb_png(resolution, buf)?),
            None => None,
        };
        let curvature_png = match curv_buf {
            Some(buf) => Some(encode_rgb_png(resolution, buf)?),
            None => None,
        };
        let normal_png = match norm_buf {
            Some(buf) => Some(encode_rgb_png(resolution, buf)?),
            None => None,
        };
        Ok((ao_png, curvature_png, normal_png))
    }
}

fn validate_bake_options(options: &BakeOptions) -> Result<(), ModelError> {
    if !(64..=1024).contains(&options.resolution) {
        return Err(invalid("bake resolution must be in 64..=1024"));
    }
    if !(4..=64).contains(&options.ao_samples) {
        return Err(invalid("bake ao_samples must be in 4..=64"));
    }
    if options.dilation_px > 16 {
        return Err(invalid("bake dilation_px must be <= 16"));
    }
    if let Some(radius) = options.ao_radius
        && (!radius.is_finite() || radius <= 0.0)
    {
        return Err(invalid("bake ao_radius must be finite and positive"));
    }
    Ok(())
}

fn mesh_bbox_diag(positions: &[[f32; 3]]) -> f64 {
    let mut bbox_min = [f64::INFINITY; 3];
    let mut bbox_max = [f64::NEG_INFINITY; 3];
    for p in positions {
        for k in 0..3 {
            let v = f64::from(p[k]);
            bbox_min[k] = bbox_min[k].min(v);
            bbox_max[k] = bbox_max[k].max(v);
        }
    }
    let diag_vec = sub64(bbox_max, bbox_min);
    dot(diag_vec, diag_vec).sqrt()
}

fn build_mesh_bvh(triangulation: &Triangulation) -> Bvh {
    let tri_count = triangulation.mesh.triangles.len();
    let mut bvh_tris = Vec::with_capacity(tri_count);
    for (ti, tri) in triangulation.mesh.triangles.iter().enumerate() {
        let p0 = triangulation.mesh.positions[tri[0] as usize].map(f64::from);
        let p1 = triangulation.mesh.positions[tri[1] as usize].map(f64::from);
        let p2 = triangulation.mesh.positions[tri[2] as usize].map(f64::from);
        let e1 = sub64(p1, p0);
        let e2 = sub64(p2, p0);
        let cr = cross(e1, e2);
        if dot(cr, cr) <= 1e-24 {
            continue;
        }
        let min = [
            p0[0].min(p1[0]).min(p2[0]),
            p0[1].min(p1[1]).min(p2[1]),
            p0[2].min(p1[2]).min(p2[2]),
        ];
        let max = [
            p0[0].max(p1[0]).max(p2[0]),
            p0[1].max(p1[1]).max(p2[1]),
            p0[2].max(p1[2]).max(p2[2]),
        ];
        let centroid = [
            (p0[0] + p1[0] + p2[0]) / 3.0,
            (p0[1] + p1[1] + p2[1]) / 3.0,
            (p0[2] + p1[2] + p2[2]) / 3.0,
        ];
        bvh_tris.push(BuildTri {
            p0,
            e1,
            e2,
            min,
            max,
            centroid,
            orig_idx: ti as u32,
        });
    }
    Bvh::build(bvh_tris)
}

fn shade_procedural_normal_chunk(
    tri_data: &[ProceduralTriData],
    tangents: &[[[f32; 4]; 3]],
    hits: &[TexelHit],
    norm_buf: &mut [u8],
) {
    for (idx, &hit) in hits.iter().enumerate() {
        let off = idx * 3;
        if hit.tri == u32::MAX {
            norm_buf[off] = 128;
            norm_buf[off + 1] = 128;
            norm_buf[off + 2] = 255;
            continue;
        }
        let td = &tri_data[hit.tri as usize];
        let (b0, b1, b2) = (hit.b0, hit.b1, hit.b2);
        let tri_tan = &tangents[td.orig_ti as usize];
        let tan0 = tri_tan[0].map(f64::from);
        let tan1 = tri_tan[1].map(f64::from);
        let tan2 = tri_tan[2].map(f64::from);
        let n_s = normalize64([
            b0 * td.ns0[0] + b1 * td.ns1[0] + b2 * td.ns2[0],
            b0 * td.ns0[1] + b1 * td.ns1[1] + b2 * td.ns2[1],
            b0 * td.ns0[2] + b1 * td.ns1[2] + b2 * td.ns2[2],
        ])
        .unwrap_or(td.n_g);
        let t_raw = [
            b0 * tan0[0] + b1 * tan1[0] + b2 * tan2[0],
            b0 * tan0[1] + b1 * tan1[1] + b2 * tan2[1],
            b0 * tan0[2] + b1 * tan1[2] + b2 * tan2[2],
        ];
        let sign_raw = b0 * tan0[3] + b1 * tan1[3] + b2 * tan2[3];
        let sign = if sign_raw < 0.0 { -1.0 } else { 1.0 };
        let proj = dot(t_raw, td.n_g);
        let t_orth = [
            t_raw[0] - td.n_g[0] * proj,
            t_raw[1] - td.n_g[1] * proj,
            t_raw[2] - td.n_g[2] * proj,
        ];
        let t_vec = normalize64(t_orth).unwrap_or(td.basis_u);
        let b_vec = scale64(cross(td.n_g, t_vec), sign);
        let tx = dot(n_s, t_vec);
        let ty = dot(n_s, b_vec);
        let tz = dot(n_s, td.n_g).max(0.0);
        let ts_n = normalize64([tx, ty, tz]).unwrap_or([0.0, 0.0, 1.0]);
        norm_buf[off] = float_to_u8(ts_n[0] * 0.5 + 0.5);
        norm_buf[off + 1] = float_to_u8(ts_n[1] * 0.5 + 0.5);
        norm_buf[off + 2] = float_to_u8(ts_n[2] * 0.5 + 0.5);
    }
}

/// Bake deterministic procedural ambient occlusion, curvature, and tangent-space
/// normal maps in UV0 space as RGB 8-bit PNG byte buffers.
pub fn bake_procedural_maps(
    mesh: &PolyMesh,
    options: &BakeOptions,
) -> Result<BakedMaps, ModelError> {
    bake_procedural_maps_with_workers(mesh, options, worker_count())
}

fn bake_procedural_maps_with_workers(
    mesh: &PolyMesh,
    options: &BakeOptions,
    workers: usize,
) -> Result<BakedMaps, ModelError> {
    validate_bake_options(options)?;
    if mesh.faces.is_empty() || mesh.vertices.is_empty() {
        return Err(invalid("bake requires a nonempty mesh"));
    }
    validate(mesh)?;

    let (triangulation, corner_normals) = crate::shading::triangulate_with_corner_normals(mesh)?;
    let tri_count = triangulation.mesh.triangles.len();
    if tri_count == 0 || corner_normals.len() != tri_count {
        return Err(invalid("bake triangulation/attribute count mismatch"));
    }

    let bbox_diag = mesh_bbox_diag(&triangulation.mesh.positions);
    let ao_radius = options
        .ao_radius
        .map(f64::from)
        .unwrap_or_else(|| (0.35 * bbox_diag).max(1e-4));
    let ray_eps = 1e-4 * bbox_diag.max(1e-3);

    let workers = workers.clamp(1, 16);
    let defer_normal = options.bake_normal && options.bake_ao && workers > 1 && tri_count >= 64;

    let res = options.resolution as usize;
    let res_f = f64::from(options.resolution);
    let total_texels = res * res;
    let rows_per_band = if workers <= 1 { res } else { 4usize };
    let band_count = res.div_ceil(rows_per_band);

    let mut filled = vec![false; total_texels];
    let mut ao_buf = options.bake_ao.then(|| vec![0u8; total_texels * 3]);
    let mut curv_buf = options.bake_curvature.then(|| vec![0u8; total_texels * 3]);
    let mut norm_buf = options.bake_normal.then(|| vec![0u8; total_texels * 3]);
    let mut row_ao_sums = vec![0.0_f64; res];
    let mut band_texel_counts = vec![0usize; band_count];
    let mut deferred_hits = if defer_normal {
        vec![TexelHit::EMPTY; total_texels]
    } else {
        Vec::new()
    };

    // When both AO and normal baking are enabled on multi-core machines, run single-threaded
    // MikkTSpace tangent generation concurrently with BVH build + UV rasterization + AO raycasting,
    // then shade the normal buffer in parallel (~0.15 ms) once tangents finish!
    let (tri_data, deferred_tangents) = std::thread::scope(|outer_scope| {
        let h_deferred_tan = defer_normal.then(|| {
            outer_scope.spawn(|| tangents_for_triangulation(&triangulation, &corner_normals))
        });

        let (tangents, bvh, vertex_curvatures) = if defer_normal {
            let (bvh, curv) = if options.bake_curvature {
                std::thread::scope(|s| {
                    let hc = s.spawn(|| compute_vertex_curvatures(mesh, &triangulation));
                    let bvh = Some(build_mesh_bvh(&triangulation));
                    let curv = hc.join().expect("curvature worker panicked")?;
                    Ok::<_, ModelError>((bvh, curv))
                })?
            } else {
                (Some(build_mesh_bvh(&triangulation)), Vec::new())
            };
            (Vec::new(), bvh, curv)
        } else {
            let prep_tasks = usize::from(options.bake_normal)
                + usize::from(options.bake_curvature)
                + usize::from(options.bake_ao);
            if workers > 1 && prep_tasks > 1 && tri_count >= 64 {
                std::thread::scope(|scope| {
                    let h_tan = options.bake_normal.then(|| {
                        scope.spawn(|| tangents_for_triangulation(&triangulation, &corner_normals))
                    });
                    let h_curv = options
                        .bake_curvature
                        .then(|| scope.spawn(|| compute_vertex_curvatures(mesh, &triangulation)));
                    let bvh = options.bake_ao.then(|| build_mesh_bvh(&triangulation));
                    let tangents = match h_tan {
                        Some(h) => h.join().expect("tangent worker panicked")?,
                        None => Vec::new(),
                    };
                    let curv = match h_curv {
                        Some(h) => h.join().expect("curvature worker panicked")?,
                        None => Vec::new(),
                    };
                    Ok::<_, ModelError>((tangents, bvh, curv))
                })?
            } else {
                let tangents = if options.bake_normal {
                    tangents_for_triangulation(&triangulation, &corner_normals)?
                } else {
                    Vec::new()
                };
                let bvh = options.bake_ao.then(|| build_mesh_bvh(&triangulation));
                let curv = if options.bake_curvature {
                    compute_vertex_curvatures(mesh, &triangulation)?
                } else {
                    Vec::new()
                };
                (tangents, bvh, curv)
            }
        };
        if options.bake_normal && !defer_normal && tangents.len() != tri_count {
            return Err(invalid("bake triangulation/attribute count mismatch"));
        }

        let hemi_dirs = if options.bake_ao {
            cosine_hemisphere_samples(options.ao_samples)
        } else {
            Vec::new()
        };

        let texel_coords: Vec<f64> = (0..res).map(|i| (i as f64 + 0.5) / res_f).collect();
        let res_i = res as i64;
        let mut raster_tris = Vec::with_capacity(tri_count);
        let mut tri_data = Vec::with_capacity(tri_count);
        let mut band_bins: Vec<Vec<u32>> = vec![Vec::new(); band_count];
        let need_basis = options.bake_ao || options.bake_normal;

        for (ti, tri) in triangulation.mesh.triangles.iter().enumerate() {
            let idx0 = tri[0] as usize;
            let idx1 = tri[1] as usize;
            let idx2 = tri[2] as usize;
            let p0 = triangulation.mesh.positions[idx0].map(f64::from);
            let p1 = triangulation.mesh.positions[idx1].map(f64::from);
            let p2 = triangulation.mesh.positions[idx2].map(f64::from);
            let Some(n_g) = normalize64(cross(sub64(p1, p0), sub64(p2, p0))) else {
                continue;
            };

            let uv = triangulation.mesh.corner_uvs[ti];
            let uv0 = [f64::from(uv[0][0]), f64::from(uv[0][1])];
            let uv1 = [f64::from(uv[1][0]), f64::from(uv[1][1])];
            let uv2 = [f64::from(uv[2][0]), f64::from(uv[2][1])];

            let du1 = uv1[0] - uv0[0];
            let dv1 = uv1[1] - uv0[1];
            let du2 = uv2[0] - uv0[0];
            let dv2 = uv2[1] - uv0[1];
            let denom = du1 * dv2 - dv1 * du2;
            if denom.abs() <= 1e-14 {
                continue;
            }
            let inv_denom = 1.0 / denom;

            let min_u = uv0[0].min(uv1[0]).min(uv2[0]);
            let max_u = uv0[0].max(uv1[0]).max(uv2[0]);
            let min_v = uv0[1].min(uv1[1]).min(uv2[1]);
            let max_v = uv0[1].max(uv1[1]).max(uv2[1]);
            if max_u < 0.0 || min_u > 1.0 || max_v < 0.0 || min_v > 1.0 {
                continue;
            }

            let x_min = ((min_u * res_f).floor() as i64 - 1).clamp(0, res_i - 1) as usize;
            let x_max = ((max_u * res_f).ceil() as i64 + 1).clamp(0, res_i - 1) as usize;
            let y_min = ((min_v * res_f).floor() as i64 - 1).clamp(0, res_i - 1) as usize;
            let y_max = ((max_v * res_f).ceil() as i64 + 1).clamp(0, res_i - 1) as usize;

            let (basis_u, basis_v) = if need_basis {
                orthonormal_basis(n_g)
            } else {
                ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0])
            };
            let k = if options.bake_curvature {
                [
                    vertex_curvatures[idx0],
                    vertex_curvatures[idx1],
                    vertex_curvatures[idx2],
                ]
            } else {
                [0.0, 0.0, 0.0]
            };
            let (tan0, tan1, tan2) = if options.bake_normal && !defer_normal {
                (
                    tangents[ti][0].map(f64::from),
                    tangents[ti][1].map(f64::from),
                    tangents[ti][2].map(f64::from),
                )
            } else {
                ([0.0; 4], [0.0; 4], [0.0; 4])
            };

            let slot = raster_tris.len() as u32;
            raster_tris.push(RasterTri {
                uv0,
                du1,
                dv1,
                du2,
                dv2,
                inv_denom,
                x_min,
                x_max,
                y_min,
                y_max,
            });
            tri_data.push(ProceduralTriData {
                orig_ti: ti as u32,
                p0,
                p1,
                p2,
                n_g,
                basis_u,
                basis_v,
                ns0: corner_normals[ti][0].map(f64::from),
                ns1: corner_normals[ti][1].map(f64::from),
                ns2: corner_normals[ti][2].map(f64::from),
                tan0,
                tan1,
                tan2,
                k,
            });

            let band_lo = y_min / rows_per_band;
            let band_hi = y_max / rows_per_band;
            for bin in &mut band_bins[band_lo..=band_hi] {
                bin.push(slot);
            }
        }

        // Fused multi-core Pass 1 (deterministic UV rasterization per band) + Pass 2 (shading)
        // with dynamic work-stealing over L1-resident 4-row bands.
        let bvh_ref = bvh.as_ref();
        let hemi_dirs = hemi_dirs.as_slice();
        let raster_tris = raster_tris.as_slice();
        let tri_data_ref = tri_data.as_slice();
        let texel_coords = texel_coords.as_slice();
        let row_texels = rows_per_band * res;
        let row_bytes = row_texels * 3;
        let shade_any = options.bake_ao || options.bake_curvature || options.bake_normal;

        #[allow(clippy::too_many_arguments)]
        let process_band = |y_start: usize,
                            band_tris: &[u32],
                            filled_slice: &mut [bool],
                            row_ao_chunk: &mut [f64],
                            mut ao_slice: Option<&mut [u8]>,
                            mut curv_slice: Option<&mut [u8]>,
                            mut norm_slice: Option<&mut [u8]>,
                            mut out_hits: Option<&mut [TexelHit]>,
                            scratch_hits: &mut Vec<TexelHit>|
         -> usize {
            let band_rows = row_ao_chunk.len();
            let y_end = y_start + band_rows;
            let needed_hits = band_rows * res;
            let hits_slice: &mut [TexelHit] = if let Some(h) = out_hits.as_deref_mut() {
                h
            } else if shade_any {
                scratch_hits.clear();
                scratch_hits.resize(needed_hits, TexelHit::EMPTY);
                scratch_hits.as_mut_slice()
            } else {
                &mut []
            };
            let mut band_rasterized = 0usize;

            for &slot in band_tris {
                let rt = &raster_tris[slot as usize];
                let y_lo = rt.y_min.max(y_start);
                let y_hi = rt.y_max.min(y_end - 1);
                for y in y_lo..=y_hi {
                    let pv = texel_coords[y];
                    let dv = pv - rt.uv0[1];
                    let dv_du2 = dv * rt.du2;
                    let du1_dv = rt.du1 * dv;
                    let local_row = (y - y_start) * res;
                    for (x, &pu) in texel_coords
                        .iter()
                        .enumerate()
                        .take(rt.x_max + 1)
                        .skip(rt.x_min)
                    {
                        let local_idx = local_row + x;
                        if filled_slice[local_idx] {
                            continue;
                        }
                        let du = pu - rt.uv0[0];
                        let w1 = (du * rt.dv2 - dv_du2) * rt.inv_denom;
                        let w2 = (du1_dv - rt.dv1 * du) * rt.inv_denom;
                        let w0 = 1.0 - w1 - w2;
                        if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                            continue;
                        }
                        let c0 = w0.max(0.0);
                        let c1 = w1.max(0.0);
                        let c2 = w2.max(0.0);
                        let w_sum = c0 + c1 + c2;
                        let (b0, b1, b2) = if w_sum > 0.0 {
                            (c0 / w_sum, c1 / w_sum, c2 / w_sum)
                        } else {
                            (1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0)
                        };
                        filled_slice[local_idx] = true;
                        band_rasterized += 1;
                        if shade_any {
                            hits_slice[local_idx] = TexelHit {
                                tri: slot,
                                b0,
                                b1,
                                b2,
                            };
                        }
                    }
                }
            }

            if !shade_any {
                return band_rasterized;
            }

            for (local_y, row_ao_slot) in row_ao_chunk.iter_mut().enumerate() {
                let y = y_start + local_y;
                let local_row = local_y * res;
                let mut row_ao_sum = 0.0_f64;

                for x in 0..res {
                    let local_idx = local_row + x;
                    let local_off = local_idx * 3;
                    let hit = hits_slice[local_idx];
                    if hit.tri == u32::MAX {
                        if let Some(buf) = ao_slice.as_deref_mut() {
                            buf[local_off] = 255;
                            buf[local_off + 1] = 255;
                            buf[local_off + 2] = 255;
                        }
                        if let Some(buf) = curv_slice.as_deref_mut() {
                            buf[local_off] = 128;
                            buf[local_off + 1] = 128;
                            buf[local_off + 2] = 128;
                        }
                        if let Some(buf) = norm_slice.as_deref_mut() {
                            buf[local_off] = 128;
                            buf[local_off + 1] = 128;
                            buf[local_off + 2] = 255;
                        }
                        continue;
                    }
                    let td = &tri_data_ref[hit.tri as usize];
                    let (b0, b1, b2) = (hit.b0, hit.b1, hit.b2);

                    if let (Some(bvh_ref), Some(buf)) = (bvh_ref, ao_slice.as_deref_mut()) {
                        let pos = [
                            b0 * td.p0[0] + b1 * td.p1[0] + b2 * td.p2[0],
                            b0 * td.p0[1] + b1 * td.p1[1] + b2 * td.p2[1],
                            b0 * td.p0[2] + b1 * td.p1[2] + b2 * td.p2[2],
                        ];
                        let origin = add64(pos, scale64(td.n_g, ray_eps));
                        let (sin_a, cos_a) = texel_angle(x as u32, y as u32).sin_cos();
                        let u_rot = [
                            td.basis_u[0] * cos_a + td.basis_v[0] * sin_a,
                            td.basis_u[1] * cos_a + td.basis_v[1] * sin_a,
                            td.basis_u[2] * cos_a + td.basis_v[2] * sin_a,
                        ];
                        let v_rot = [
                            -td.basis_u[0] * sin_a + td.basis_v[0] * cos_a,
                            -td.basis_u[1] * sin_a + td.basis_v[1] * cos_a,
                            -td.basis_u[2] * sin_a + td.basis_v[2] * cos_a,
                        ];
                        let mut vis_sum = 0.0_f64;
                        for &[lx, ly, lz] in hemi_dirs {
                            let dir = [
                                u_rot[0] * lx + v_rot[0] * ly + td.n_g[0] * lz,
                                u_rot[1] * lx + v_rot[1] * ly + td.n_g[1] * lz,
                                u_rot[2] * lx + v_rot[2] * ly + td.n_g[2] * lz,
                            ];
                            if let Some(hit_t) = bvh_ref.closest_hit(origin, dir, 1e-9, ao_radius) {
                                let atten = (1.0 - hit_t / ao_radius).clamp(0.0, 1.0);
                                vis_sum += 1.0 - atten;
                            } else {
                                vis_sum += 1.0;
                            }
                        }
                        let ao = (vis_sum / hemi_dirs.len() as f64).clamp(0.0, 1.0);
                        row_ao_sum += ao;
                        let v = float_to_u8(ao);
                        buf[local_off] = v;
                        buf[local_off + 1] = v;
                        buf[local_off + 2] = v;
                    }

                    if let Some(buf) = curv_slice.as_deref_mut() {
                        let k = (b0 * td.k[0] + b1 * td.k[1] + b2 * td.k[2]).clamp(-1.0, 1.0);
                        let v = float_to_u8(0.5 + 0.5 * k);
                        buf[local_off] = v;
                        buf[local_off + 1] = v;
                        buf[local_off + 2] = v;
                    }

                    if let Some(buf) = norm_slice.as_deref_mut() {
                        let n_s = normalize64([
                            b0 * td.ns0[0] + b1 * td.ns1[0] + b2 * td.ns2[0],
                            b0 * td.ns0[1] + b1 * td.ns1[1] + b2 * td.ns2[1],
                            b0 * td.ns0[2] + b1 * td.ns1[2] + b2 * td.ns2[2],
                        ])
                        .unwrap_or(td.n_g);
                        let t_raw = [
                            b0 * td.tan0[0] + b1 * td.tan1[0] + b2 * td.tan2[0],
                            b0 * td.tan0[1] + b1 * td.tan1[1] + b2 * td.tan2[1],
                            b0 * td.tan0[2] + b1 * td.tan1[2] + b2 * td.tan2[2],
                        ];
                        let sign_raw = b0 * td.tan0[3] + b1 * td.tan1[3] + b2 * td.tan2[3];
                        let sign = if sign_raw < 0.0 { -1.0 } else { 1.0 };
                        let proj = dot(t_raw, td.n_g);
                        let t_orth = [
                            t_raw[0] - td.n_g[0] * proj,
                            t_raw[1] - td.n_g[1] * proj,
                            t_raw[2] - td.n_g[2] * proj,
                        ];
                        let t_vec = normalize64(t_orth).unwrap_or(td.basis_u);
                        let b_vec = scale64(cross(td.n_g, t_vec), sign);
                        let tx = dot(n_s, t_vec);
                        let ty = dot(n_s, b_vec);
                        let tz = dot(n_s, td.n_g).max(0.0);
                        let ts_n = normalize64([tx, ty, tz]).unwrap_or([0.0, 0.0, 1.0]);
                        buf[local_off] = float_to_u8(ts_n[0] * 0.5 + 0.5);
                        buf[local_off + 1] = float_to_u8(ts_n[1] * 0.5 + 0.5);
                        buf[local_off + 2] = float_to_u8(ts_n[2] * 0.5 + 0.5);
                    }
                }

                *row_ao_slot = row_ao_sum;
            }

            band_rasterized
        };

        if band_count <= 1 || workers <= 1 {
            let mut band_hits = Vec::new();
            band_texel_counts[0] = process_band(
                0,
                &band_bins[0],
                &mut filled,
                &mut row_ao_sums,
                ao_buf.as_deref_mut(),
                curv_buf.as_deref_mut(),
                if defer_normal {
                    None
                } else {
                    norm_buf.as_deref_mut()
                },
                if defer_normal {
                    Some(deferred_hits.as_mut_slice())
                } else {
                    None
                },
                &mut band_hits,
            );
        } else {
            let process_band_ref = &process_band;
            let mut ao_chunks = ao_buf.as_deref_mut().map(|b| b.chunks_mut(row_bytes));
            let mut curv_chunks = curv_buf.as_deref_mut().map(|b| b.chunks_mut(row_bytes));
            let mut norm_chunks = if defer_normal {
                None
            } else {
                norm_buf.as_deref_mut().map(|b| b.chunks_mut(row_bytes))
            };
            let mut hit_chunks = if defer_normal {
                Some(deferred_hits.chunks_mut(row_texels))
            } else {
                None
            };
            let mut filled_chunks = filled.chunks_mut(row_texels);

            let mut work_items = Vec::with_capacity(band_count);
            for (chunk_idx, ((row_ao_chunk, count_slot), band_tris)) in row_ao_sums
                .chunks_mut(rows_per_band)
                .zip(band_texel_counts.iter_mut())
                .zip(band_bins.iter())
                .enumerate()
            {
                let y_start = chunk_idx * rows_per_band;
                let Some(filled_slice) = filled_chunks.next() else {
                    continue;
                };
                let ao_slice = ao_chunks.as_mut().and_then(Iterator::next);
                let curv_slice = curv_chunks.as_mut().and_then(Iterator::next);
                let norm_slice = norm_chunks.as_mut().and_then(Iterator::next);
                let hit_slice = hit_chunks.as_mut().and_then(Iterator::next);
                work_items.push((
                    y_start,
                    band_tris.as_slice(),
                    filled_slice,
                    row_ao_chunk,
                    count_slot,
                    ao_slice,
                    curv_slice,
                    norm_slice,
                    hit_slice,
                ));
            }

            let active_workers = workers.min(work_items.len()).max(1);
            let queue = std::sync::Mutex::new(work_items.into_iter());
            let queue_ref = &queue;

            std::thread::scope(|scope| {
                for _ in 1..active_workers {
                    scope.spawn(move || {
                        let mut band_hits = Vec::with_capacity(if shade_any && !defer_normal {
                            row_texels
                        } else {
                            0
                        });
                        loop {
                            let next_item = {
                                let mut guard = queue_ref.lock().expect("bake band queue poisoned");
                                guard.next()
                            };
                            let Some((
                                y_start,
                                band_tris,
                                filled_slice,
                                row_ao_chunk,
                                count_slot,
                                ao_slice,
                                curv_slice,
                                norm_slice,
                                hit_slice,
                            )) = next_item
                            else {
                                break;
                            };
                            *count_slot = process_band_ref(
                                y_start,
                                band_tris,
                                filled_slice,
                                row_ao_chunk,
                                ao_slice,
                                curv_slice,
                                norm_slice,
                                hit_slice,
                                &mut band_hits,
                            );
                        }
                    });
                }
                let mut band_hits = Vec::with_capacity(if shade_any && !defer_normal {
                    row_texels
                } else {
                    0
                });
                loop {
                    let next_item = {
                        let mut guard = queue_ref.lock().expect("bake band queue poisoned");
                        guard.next()
                    };
                    let Some((
                        y_start,
                        band_tris,
                        filled_slice,
                        row_ao_chunk,
                        count_slot,
                        ao_slice,
                        curv_slice,
                        norm_slice,
                        hit_slice,
                    )) = next_item
                    else {
                        break;
                    };
                    *count_slot = process_band_ref(
                        y_start,
                        band_tris,
                        filled_slice,
                        row_ao_chunk,
                        ao_slice,
                        curv_slice,
                        norm_slice,
                        hit_slice,
                        &mut band_hits,
                    );
                }
            });
        }

        let deferred_tangents = match h_deferred_tan {
            Some(h) => Some(h.join().expect("tangent worker panicked")?),
            None => None,
        };
        Ok::<_, ModelError>((tri_data, deferred_tangents))
    })?;

    if let (Some(tangents), Some(buf)) = (deferred_tangents, norm_buf.as_deref_mut()) {
        if tangents.len() != tri_count {
            return Err(invalid("bake triangulation/attribute count mismatch"));
        }
        let tri_data_ref = tri_data.as_slice();
        let tangents_ref = tangents.as_slice();
        let hits_ref = deferred_hits.as_slice();
        let norm_workers = workers.clamp(1, 8);
        let chunk_texels = total_texels.div_ceil(norm_workers);
        std::thread::scope(|scope| {
            let mut norm_chunks = buf.chunks_mut(chunk_texels * 3);
            let mut hit_chunks = hits_ref.chunks(chunk_texels);
            let mut first = None;
            let mut handles = Vec::with_capacity(norm_workers);
            while let (Some(n_chunk), Some(h_chunk)) = (norm_chunks.next(), hit_chunks.next()) {
                if first.is_none() {
                    first = Some((n_chunk, h_chunk));
                } else {
                    handles.push(scope.spawn(move || {
                        shade_procedural_normal_chunk(tri_data_ref, tangents_ref, h_chunk, n_chunk);
                    }));
                }
            }
            if let Some((n_chunk, h_chunk)) = first {
                shade_procedural_normal_chunk(tri_data_ref, tangents_ref, h_chunk, n_chunk);
            }
            for h in handles {
                h.join().expect("normal shade worker panicked");
            }
        });
    }

    let rasterized_texels: usize = band_texel_counts.into_iter().sum();
    let ao_sum: f64 = row_ao_sums.into_iter().sum();

    dilate_maps(
        res,
        options.dilation_px,
        &mut filled,
        ao_buf.as_deref_mut(),
        curv_buf.as_deref_mut(),
        norm_buf.as_deref_mut(),
    );

    let (ao_png, curvature_png, normal_png) = encode_baked_pngs(
        options.resolution,
        workers,
        ao_buf.as_deref(),
        curv_buf.as_deref(),
        norm_buf.as_deref(),
    )?;

    let coverage = (rasterized_texels as f64 / total_texels as f64) as f32;
    let mean_ao = if options.bake_ao && rasterized_texels > 0 {
        (ao_sum / rasterized_texels as f64) as f32
    } else {
        1.0
    };

    Ok(BakedMaps {
        resolution: options.resolution,
        ao_png,
        curvature_png,
        normal_png,
        coverage,
        mean_ao,
        rasterized_texels,
    })
}

/// Bake deterministic high-poly to low-poly ambient occlusion, curvature, and tangent-space
/// normal maps into the low-poly mesh's UV0 space as RGB 8-bit PNG byte buffers.
pub fn bake_high_to_low(
    low_poly: &PolyMesh,
    high_poly: &PolyMesh,
    options: &HighToLowBakeOptions,
) -> Result<BakedMaps, ModelError> {
    bake_high_to_low_with_workers(low_poly, high_poly, options, worker_count())
}

fn bake_high_to_low_with_workers(
    low_poly: &PolyMesh,
    high_poly: &PolyMesh,
    options: &HighToLowBakeOptions,
    workers: usize,
) -> Result<BakedMaps, ModelError> {
    validate_bake_options(&options.bake)?;
    if let Some(cage) = options.cage_distance
        && (!cage.is_finite() || cage <= 0.0)
    {
        return Err(invalid("bake cage_distance must be finite and positive"));
    }
    if let Some(max_ray) = options.max_ray_distance
        && (!max_ray.is_finite() || max_ray <= 0.0)
    {
        return Err(invalid("bake max_ray_distance must be finite and positive"));
    }
    if low_poly.faces.is_empty() || low_poly.vertices.is_empty() {
        return Err(invalid(
            "bake_high_to_low requires a nonempty low-poly mesh",
        ));
    }
    if high_poly.faces.is_empty() || high_poly.vertices.is_empty() {
        return Err(invalid(
            "bake_high_to_low requires a nonempty high-poly mesh",
        ));
    }
    let workers = workers.clamp(1, 16);
    let (
        (low_tri, low_corner_normals, low_tangents),
        (high_tri, high_corner_normals, high_bvh, high_curvatures),
    ) = if workers > 1 {
        std::thread::scope(|scope| {
            let bake_normal = options.bake.bake_normal;
            let bake_curv = options.bake.bake_curvature;
            let h_high = scope.spawn(move || {
                validate(high_poly)?;
                let (ht, hcn) = crate::shading::triangulate_with_corner_normals(high_poly)?;
                if ht.mesh.triangles.is_empty() || hcn.len() != ht.mesh.triangles.len() {
                    return Err(invalid(
                        "bake_high_to_low high-poly triangulation/attribute count mismatch",
                    ));
                }
                let (bvh, curv) = if bake_curv {
                    std::thread::scope(|s2| {
                        let hc = s2.spawn(|| compute_vertex_curvatures(high_poly, &ht));
                        let bvh = build_mesh_bvh(&ht);
                        let curv = hc.join().expect("curvature worker panicked")?;
                        Ok::<_, ModelError>((bvh, curv))
                    })?
                } else {
                    (build_mesh_bvh(&ht), Vec::new())
                };
                Ok::<_, ModelError>((ht, hcn, bvh, curv))
            });
            let low_res = (|| {
                validate(low_poly)?;
                let (lt, lcn) = crate::shading::triangulate_with_corner_normals(low_poly)?;
                if lt.mesh.triangles.is_empty() || lcn.len() != lt.mesh.triangles.len() {
                    return Err(invalid(
                        "bake_high_to_low low-poly triangulation/attribute count mismatch",
                    ));
                }
                let ltan = if bake_normal {
                    tangents_for_triangulation(&lt, &lcn)?
                } else {
                    Vec::new()
                };
                Ok::<_, ModelError>((lt, lcn, ltan))
            })();
            let high_res = h_high.join().expect("high-poly prep worker panicked");
            Ok::<_, ModelError>((low_res?, high_res?))
        })?
    } else {
        validate(low_poly)?;
        validate(high_poly)?;
        let (lt, lcn) = crate::shading::triangulate_with_corner_normals(low_poly)?;
        if lt.mesh.triangles.is_empty() || lcn.len() != lt.mesh.triangles.len() {
            return Err(invalid(
                "bake_high_to_low low-poly triangulation/attribute count mismatch",
            ));
        }
        let (ht, hcn) = crate::shading::triangulate_with_corner_normals(high_poly)?;
        if ht.mesh.triangles.is_empty() || hcn.len() != ht.mesh.triangles.len() {
            return Err(invalid(
                "bake_high_to_low high-poly triangulation/attribute count mismatch",
            ));
        }
        let ltan = if options.bake.bake_normal {
            tangents_for_triangulation(&lt, &lcn)?
        } else {
            Vec::new()
        };
        let bvh = build_mesh_bvh(&ht);
        let curv = if options.bake.bake_curvature {
            compute_vertex_curvatures(high_poly, &ht)?
        } else {
            Vec::new()
        };
        ((lt, lcn, ltan), (ht, hcn, bvh, curv))
    };
    let low_tri_count = low_tri.mesh.triangles.len();
    if options.bake.bake_normal && low_tangents.len() != low_tri_count {
        return Err(invalid(
            "bake_high_to_low low-poly triangulation/attribute count mismatch",
        ));
    }

    let bbox_diag = mesh_bbox_diag(&low_tri.mesh.positions);
    let cage_dist = options
        .cage_distance
        .map(f64::from)
        .unwrap_or_else(|| (0.08 * bbox_diag).max(1e-4));
    let max_ray_dist = options
        .max_ray_distance
        .map(f64::from)
        .unwrap_or_else(|| (0.25 * bbox_diag).max(1e-4));
    let ao_radius = options
        .bake
        .ao_radius
        .map(f64::from)
        .unwrap_or_else(|| (0.35 * bbox_diag).max(1e-4));
    let ray_eps = 1e-4 * bbox_diag.max(1e-3);
    let ray_max = cage_dist + max_ray_dist;

    let hemi_dirs = if options.bake.bake_ao {
        cosine_hemisphere_samples(options.bake.ao_samples)
    } else {
        Vec::new()
    };

    let res = options.bake.resolution as usize;
    let res_f = f64::from(options.bake.resolution);
    let total_texels = res * res;
    let rows_per_band = if workers <= 1 { res } else { 4usize };
    let band_count = res.div_ceil(rows_per_band);

    let texel_coords: Vec<f64> = (0..res).map(|i| (i as f64 + 0.5) / res_f).collect();
    let res_i = res as i64;
    let mut raster_tris = Vec::with_capacity(low_tri_count);
    let mut tri_data = Vec::with_capacity(low_tri_count);
    let mut band_bins: Vec<Vec<u32>> = vec![Vec::new(); band_count];

    for (ti, tri) in low_tri.mesh.triangles.iter().enumerate() {
        let idx0 = tri[0] as usize;
        let idx1 = tri[1] as usize;
        let idx2 = tri[2] as usize;
        let p0 = low_tri.mesh.positions[idx0].map(f64::from);
        let p1 = low_tri.mesh.positions[idx1].map(f64::from);
        let p2 = low_tri.mesh.positions[idx2].map(f64::from);
        let Some(n_g_low) = normalize64(cross(sub64(p1, p0), sub64(p2, p0))) else {
            continue;
        };

        let uv = low_tri.mesh.corner_uvs[ti];
        let uv0 = [f64::from(uv[0][0]), f64::from(uv[0][1])];
        let uv1 = [f64::from(uv[1][0]), f64::from(uv[1][1])];
        let uv2 = [f64::from(uv[2][0]), f64::from(uv[2][1])];

        let du1 = uv1[0] - uv0[0];
        let dv1 = uv1[1] - uv0[1];
        let du2 = uv2[0] - uv0[0];
        let dv2 = uv2[1] - uv0[1];
        let denom = du1 * dv2 - dv1 * du2;
        if denom.abs() <= 1e-14 {
            continue;
        }
        let inv_denom = 1.0 / denom;

        let min_u = uv0[0].min(uv1[0]).min(uv2[0]);
        let max_u = uv0[0].max(uv1[0]).max(uv2[0]);
        let min_v = uv0[1].min(uv1[1]).min(uv2[1]);
        let max_v = uv0[1].max(uv1[1]).max(uv2[1]);
        if max_u < 0.0 || min_u > 1.0 || max_v < 0.0 || min_v > 1.0 {
            continue;
        }

        let x_min = ((min_u * res_f).floor() as i64 - 1).clamp(0, res_i - 1) as usize;
        let x_max = ((max_u * res_f).ceil() as i64 + 1).clamp(0, res_i - 1) as usize;
        let y_min = ((min_v * res_f).floor() as i64 - 1).clamp(0, res_i - 1) as usize;
        let y_max = ((max_v * res_f).ceil() as i64 + 1).clamp(0, res_i - 1) as usize;

        let (tan0, tan1, tan2) = if options.bake.bake_normal {
            (
                low_tangents[ti][0].map(f64::from),
                low_tangents[ti][1].map(f64::from),
                low_tangents[ti][2].map(f64::from),
            )
        } else {
            ([0.0; 4], [0.0; 4], [0.0; 4])
        };

        let slot = raster_tris.len() as u32;
        raster_tris.push(RasterTri {
            uv0,
            du1,
            dv1,
            du2,
            dv2,
            inv_denom,
            x_min,
            x_max,
            y_min,
            y_max,
        });
        tri_data.push(HighToLowTriData {
            p0,
            p1,
            p2,
            n_g_low,
            ns0: low_corner_normals[ti][0].map(f64::from),
            ns1: low_corner_normals[ti][1].map(f64::from),
            ns2: low_corner_normals[ti][2].map(f64::from),
            tan0,
            tan1,
            tan2,
        });

        let band_lo = y_min / rows_per_band;
        let band_hi = y_max / rows_per_band;
        for bin in &mut band_bins[band_lo..=band_hi] {
            bin.push(slot);
        }
    }

    let mut filled = vec![false; total_texels];
    let mut ao_buf = options.bake.bake_ao.then(|| vec![0u8; total_texels * 3]);
    let mut curv_buf = options
        .bake
        .bake_curvature
        .then(|| vec![0u8; total_texels * 3]);
    let mut norm_buf = options
        .bake
        .bake_normal
        .then(|| vec![0u8; total_texels * 3]);
    let mut row_ao_sums = vec![0.0_f64; res];
    let mut band_texel_counts = vec![0usize; band_count];

    // Fused multi-core Pass 1 (low-poly UV rasterization per band) + Pass 2 (cage raycast & shade)
    // with dynamic work-stealing over L1-resident 4-row bands.
    let high_bvh_ref = &high_bvh;
    let high_positions = high_tri.mesh.positions.as_slice();
    let high_triangles = high_tri.mesh.triangles.as_slice();
    let high_corner_normals = high_corner_normals.as_slice();
    let high_curvatures = high_curvatures.as_slice();
    let hemi_dirs = hemi_dirs.as_slice();
    let raster_tris = raster_tris.as_slice();
    let tri_data = tri_data.as_slice();
    let texel_coords = texel_coords.as_slice();
    let row_texels = rows_per_band * res;
    let row_bytes = row_texels * 3;
    let shade_any = options.bake.bake_ao || options.bake.bake_curvature || options.bake.bake_normal;

    #[allow(clippy::too_many_arguments)]
    let process_band = |y_start: usize,
                        band_tris: &[u32],
                        filled_slice: &mut [bool],
                        row_ao_chunk: &mut [f64],
                        mut ao_slice: Option<&mut [u8]>,
                        mut curv_slice: Option<&mut [u8]>,
                        mut norm_slice: Option<&mut [u8]>,
                        band_hits: &mut Vec<TexelHit>|
     -> usize {
        let band_rows = row_ao_chunk.len();
        let y_end = y_start + band_rows;
        let needed_hits = band_rows * res;
        if shade_any {
            band_hits.clear();
            band_hits.resize(needed_hits, TexelHit::EMPTY);
        }
        let mut band_rasterized = 0usize;

        for &slot in band_tris {
            let rt = &raster_tris[slot as usize];
            let y_lo = rt.y_min.max(y_start);
            let y_hi = rt.y_max.min(y_end - 1);
            for y in y_lo..=y_hi {
                let pv = texel_coords[y];
                let dv = pv - rt.uv0[1];
                let dv_du2 = dv * rt.du2;
                let du1_dv = rt.du1 * dv;
                let local_row = (y - y_start) * res;
                for (x, &pu) in texel_coords
                    .iter()
                    .enumerate()
                    .take(rt.x_max + 1)
                    .skip(rt.x_min)
                {
                    let local_idx = local_row + x;
                    if filled_slice[local_idx] {
                        continue;
                    }
                    let du = pu - rt.uv0[0];
                    let w1 = (du * rt.dv2 - dv_du2) * rt.inv_denom;
                    let w2 = (du1_dv - rt.dv1 * du) * rt.inv_denom;
                    let w0 = 1.0 - w1 - w2;
                    if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                        continue;
                    }
                    let c0 = w0.max(0.0);
                    let c1 = w1.max(0.0);
                    let c2 = w2.max(0.0);
                    let w_sum = c0 + c1 + c2;
                    let (b0, b1, b2) = if w_sum > 0.0 {
                        (c0 / w_sum, c1 / w_sum, c2 / w_sum)
                    } else {
                        (1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0)
                    };
                    filled_slice[local_idx] = true;
                    band_rasterized += 1;
                    if shade_any {
                        band_hits[local_idx] = TexelHit {
                            tri: slot,
                            b0,
                            b1,
                            b2,
                        };
                    }
                }
            }
        }

        if !shade_any {
            return band_rasterized;
        }

        for (local_y, row_ao_slot) in row_ao_chunk.iter_mut().enumerate() {
            let y = y_start + local_y;
            let local_row = local_y * res;
            let mut row_ao_sum = 0.0_f64;

            for x in 0..res {
                let local_idx = local_row + x;
                let local_off = local_idx * 3;
                let hit_uv = band_hits[local_idx];
                if hit_uv.tri == u32::MAX {
                    if let Some(buf) = ao_slice.as_deref_mut() {
                        buf[local_off] = 255;
                        buf[local_off + 1] = 255;
                        buf[local_off + 2] = 255;
                    }
                    if let Some(buf) = curv_slice.as_deref_mut() {
                        buf[local_off] = 128;
                        buf[local_off + 1] = 128;
                        buf[local_off + 2] = 128;
                    }
                    if let Some(buf) = norm_slice.as_deref_mut() {
                        buf[local_off] = 128;
                        buf[local_off + 1] = 128;
                        buf[local_off + 2] = 255;
                    }
                    continue;
                }
                let td = &tri_data[hit_uv.tri as usize];
                let (b0, b1, b2) = (hit_uv.b0, hit_uv.b1, hit_uv.b2);

                let p_low = [
                    b0 * td.p0[0] + b1 * td.p1[0] + b2 * td.p2[0],
                    b0 * td.p0[1] + b1 * td.p1[1] + b2 * td.p2[1],
                    b0 * td.p0[2] + b1 * td.p1[2] + b2 * td.p2[2],
                ];
                let n_s_low = normalize64([
                    b0 * td.ns0[0] + b1 * td.ns1[0] + b2 * td.ns2[0],
                    b0 * td.ns0[1] + b1 * td.ns1[1] + b2 * td.ns2[1],
                    b0 * td.ns0[2] + b1 * td.ns1[2] + b2 * td.ns2[2],
                ])
                .unwrap_or(td.n_g_low);

                let inward_origin = add64(p_low, scale64(n_s_low, cage_dist));
                let inward_dir = scale64(n_s_low, -1.0);
                let hit = high_bvh_ref
                    .closest_hit_info(inward_origin, inward_dir, 1e-9, ray_max)
                    .or_else(|| {
                        let outward_origin = add64(p_low, scale64(n_s_low, -0.25 * cage_dist));
                        high_bvh_ref.closest_hit_info(outward_origin, n_s_low, 1e-9, ray_max)
                    });

                let Some(hit) = hit else {
                    if let Some(buf) = ao_slice.as_deref_mut() {
                        row_ao_sum += 1.0;
                        buf[local_off] = 255;
                        buf[local_off + 1] = 255;
                        buf[local_off + 2] = 255;
                    }
                    if let Some(buf) = curv_slice.as_deref_mut() {
                        buf[local_off] = 128;
                        buf[local_off + 1] = 128;
                        buf[local_off + 2] = 128;
                    }
                    if let Some(buf) = norm_slice.as_deref_mut() {
                        buf[local_off] = 128;
                        buf[local_off + 1] = 128;
                        buf[local_off + 2] = 255;
                    }
                    continue;
                };

                let hi = hit.orig_idx as usize;
                let h_tri = high_triangles[hi];
                let h0 = h_tri[0] as usize;
                let h1 = h_tri[1] as usize;
                let h2 = h_tri[2] as usize;
                let hu = hit.u.clamp(0.0, 1.0);
                let hv = hit.v.clamp(0.0, 1.0);
                let hw = (1.0 - hu - hv).max(0.0);
                let h_sum = hw + hu + hv;
                let (hb0, hb1, hb2) = if h_sum > 0.0 {
                    (hw / h_sum, hu / h_sum, hv / h_sum)
                } else {
                    (1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0)
                };

                let n_high = if ao_slice.is_some() || norm_slice.is_some() {
                    let hns0 = high_corner_normals[hi][0].map(f64::from);
                    let hns1 = high_corner_normals[hi][1].map(f64::from);
                    let hns2 = high_corner_normals[hi][2].map(f64::from);
                    normalize64([
                        hb0 * hns0[0] + hb1 * hns1[0] + hb2 * hns2[0],
                        hb0 * hns0[1] + hb1 * hns1[1] + hb2 * hns2[1],
                        hb0 * hns0[2] + hb1 * hns1[2] + hb2 * hns2[2],
                    ])
                    .unwrap_or_else(|| {
                        let hp0 = high_positions[h0].map(f64::from);
                        let hp1 = high_positions[h1].map(f64::from);
                        let hp2 = high_positions[h2].map(f64::from);
                        normalize64(cross(sub64(hp1, hp0), sub64(hp2, hp0))).unwrap_or(n_s_low)
                    })
                } else {
                    n_s_low
                };

                if let Some(buf) = ao_slice.as_deref_mut() {
                    let hp0 = high_positions[h0].map(f64::from);
                    let hp1 = high_positions[h1].map(f64::from);
                    let hp2 = high_positions[h2].map(f64::from);
                    let p_high = [
                        hb0 * hp0[0] + hb1 * hp1[0] + hb2 * hp2[0],
                        hb0 * hp0[1] + hb1 * hp1[1] + hb2 * hp2[1],
                        hb0 * hp0[2] + hb1 * hp1[2] + hb2 * hp2[2],
                    ];
                    let origin = add64(p_high, scale64(n_high, ray_eps));
                    let (basis_u, basis_v) = orthonormal_basis(n_high);
                    let (sin_a, cos_a) = texel_angle(x as u32, y as u32).sin_cos();
                    let u_rot = [
                        basis_u[0] * cos_a + basis_v[0] * sin_a,
                        basis_u[1] * cos_a + basis_v[1] * sin_a,
                        basis_u[2] * cos_a + basis_v[2] * sin_a,
                    ];
                    let v_rot = [
                        -basis_u[0] * sin_a + basis_v[0] * cos_a,
                        -basis_u[1] * sin_a + basis_v[1] * cos_a,
                        -basis_u[2] * sin_a + basis_v[2] * cos_a,
                    ];
                    let mut vis_sum = 0.0_f64;
                    for &[lx, ly, lz] in hemi_dirs {
                        let dir = [
                            u_rot[0] * lx + v_rot[0] * ly + n_high[0] * lz,
                            u_rot[1] * lx + v_rot[1] * ly + n_high[1] * lz,
                            u_rot[2] * lx + v_rot[2] * ly + n_high[2] * lz,
                        ];
                        if let Some(hit_t) = high_bvh_ref.closest_hit(origin, dir, 1e-9, ao_radius)
                        {
                            let atten = (1.0 - hit_t / ao_radius).clamp(0.0, 1.0);
                            vis_sum += 1.0 - atten;
                        } else {
                            vis_sum += 1.0;
                        }
                    }
                    let ao = (vis_sum / hemi_dirs.len() as f64).clamp(0.0, 1.0);
                    row_ao_sum += ao;
                    let v = float_to_u8(ao);
                    buf[local_off] = v;
                    buf[local_off + 1] = v;
                    buf[local_off + 2] = v;
                }

                if let Some(buf) = curv_slice.as_deref_mut() {
                    let k_high = (hb0 * high_curvatures[h0]
                        + hb1 * high_curvatures[h1]
                        + hb2 * high_curvatures[h2])
                        .clamp(-1.0, 1.0);
                    let v = float_to_u8(0.5 + 0.5 * k_high);
                    buf[local_off] = v;
                    buf[local_off + 1] = v;
                    buf[local_off + 2] = v;
                }

                if let Some(buf) = norm_slice.as_deref_mut() {
                    let t_raw = [
                        b0 * td.tan0[0] + b1 * td.tan1[0] + b2 * td.tan2[0],
                        b0 * td.tan0[1] + b1 * td.tan1[1] + b2 * td.tan2[1],
                        b0 * td.tan0[2] + b1 * td.tan1[2] + b2 * td.tan2[2],
                    ];
                    let sign_raw = b0 * td.tan0[3] + b1 * td.tan1[3] + b2 * td.tan2[3];
                    let sign = if sign_raw < 0.0 { -1.0 } else { 1.0 };
                    let proj = dot(t_raw, n_s_low);
                    let t_orth = sub64(t_raw, scale64(n_s_low, proj));
                    let t_low = normalize64(t_orth).unwrap_or_else(|| orthonormal_basis(n_s_low).0);
                    let b_low = scale64(cross(n_s_low, t_low), sign);
                    let tx = dot(n_high, t_low);
                    let ty = dot(n_high, b_low);
                    let tz = dot(n_high, n_s_low).max(0.0);
                    let ts_n = normalize64([tx, ty, tz]).unwrap_or([0.0, 0.0, 1.0]);
                    buf[local_off] = float_to_u8(ts_n[0] * 0.5 + 0.5);
                    buf[local_off + 1] = float_to_u8(ts_n[1] * 0.5 + 0.5);
                    buf[local_off + 2] = float_to_u8(ts_n[2] * 0.5 + 0.5);
                }
            }

            *row_ao_slot = row_ao_sum;
        }

        band_rasterized
    };

    if band_count <= 1 || workers <= 1 {
        let mut band_hits = Vec::new();
        band_texel_counts[0] = process_band(
            0,
            &band_bins[0],
            &mut filled,
            &mut row_ao_sums,
            ao_buf.as_deref_mut(),
            curv_buf.as_deref_mut(),
            norm_buf.as_deref_mut(),
            &mut band_hits,
        );
    } else {
        let process_band_ref = &process_band;
        let mut ao_chunks = ao_buf.as_deref_mut().map(|b| b.chunks_mut(row_bytes));
        let mut curv_chunks = curv_buf.as_deref_mut().map(|b| b.chunks_mut(row_bytes));
        let mut norm_chunks = norm_buf.as_deref_mut().map(|b| b.chunks_mut(row_bytes));
        let mut filled_chunks = filled.chunks_mut(row_texels);

        let mut work_items = Vec::with_capacity(band_count);
        for (chunk_idx, ((row_ao_chunk, count_slot), band_tris)) in row_ao_sums
            .chunks_mut(rows_per_band)
            .zip(band_texel_counts.iter_mut())
            .zip(band_bins.iter())
            .enumerate()
        {
            let y_start = chunk_idx * rows_per_band;
            let Some(filled_slice) = filled_chunks.next() else {
                continue;
            };
            let ao_slice = ao_chunks.as_mut().and_then(Iterator::next);
            let curv_slice = curv_chunks.as_mut().and_then(Iterator::next);
            let norm_slice = norm_chunks.as_mut().and_then(Iterator::next);
            work_items.push((
                y_start,
                band_tris.as_slice(),
                filled_slice,
                row_ao_chunk,
                count_slot,
                ao_slice,
                curv_slice,
                norm_slice,
            ));
        }

        let active_workers = workers.min(work_items.len()).max(1);
        let queue = std::sync::Mutex::new(work_items.into_iter());
        let queue_ref = &queue;

        std::thread::scope(|scope| {
            for _ in 1..active_workers {
                scope.spawn(move || {
                    let mut band_hits = Vec::with_capacity(if shade_any { row_texels } else { 0 });
                    loop {
                        let next_item = {
                            let mut guard = queue_ref.lock().expect("bake band queue poisoned");
                            guard.next()
                        };
                        let Some((
                            y_start,
                            band_tris,
                            filled_slice,
                            row_ao_chunk,
                            count_slot,
                            ao_slice,
                            curv_slice,
                            norm_slice,
                        )) = next_item
                        else {
                            break;
                        };
                        *count_slot = process_band_ref(
                            y_start,
                            band_tris,
                            filled_slice,
                            row_ao_chunk,
                            ao_slice,
                            curv_slice,
                            norm_slice,
                            &mut band_hits,
                        );
                    }
                });
            }
            let mut band_hits = Vec::with_capacity(if shade_any { row_texels } else { 0 });
            loop {
                let next_item = {
                    let mut guard = queue_ref.lock().expect("bake band queue poisoned");
                    guard.next()
                };
                let Some((
                    y_start,
                    band_tris,
                    filled_slice,
                    row_ao_chunk,
                    count_slot,
                    ao_slice,
                    curv_slice,
                    norm_slice,
                )) = next_item
                else {
                    break;
                };
                *count_slot = process_band_ref(
                    y_start,
                    band_tris,
                    filled_slice,
                    row_ao_chunk,
                    ao_slice,
                    curv_slice,
                    norm_slice,
                    &mut band_hits,
                );
            }
        });
    }

    let rasterized_texels: usize = band_texel_counts.into_iter().sum();
    let ao_sum: f64 = row_ao_sums.into_iter().sum();

    dilate_maps(
        res,
        options.bake.dilation_px,
        &mut filled,
        ao_buf.as_deref_mut(),
        curv_buf.as_deref_mut(),
        norm_buf.as_deref_mut(),
    );

    let (ao_png, curvature_png, normal_png) = encode_baked_pngs(
        options.bake.resolution,
        workers,
        ao_buf.as_deref(),
        curv_buf.as_deref(),
        norm_buf.as_deref(),
    )?;

    let coverage = (rasterized_texels as f64 / total_texels as f64) as f32;
    let mean_ao = if options.bake.bake_ao && rasterized_texels > 0 {
        (ao_sum / rasterized_texels as f64) as f32
    } else {
        1.0
    };

    Ok(BakedMaps {
        resolution: options.bake.resolution,
        ao_png,
        curvature_png,
        normal_png,
        coverage,
        mean_ao,
        rasterized_texels,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::export::{
        AssetBundle, EmbeddedTextures, Material, Options, TextureReference, glb_bundle,
        glb_with_textures, validate_embedded_textures,
    };
    use serde_json::{Value, json};

    fn beveled_pocket_box() -> PolyMesh {
        let box_mesh = evaluate_reference(
            &crate::plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Box {
                    size: [4.0, 3.0, 2.0],
                }),
            )
            .unwrap(),
        )
        .unwrap();
        let top = select_normal(&box_mesh, [0.0, 0.0, 1.0], 0.999).unwrap()[0];
        let inset = evaluate_reference(
            &crate::plan(
                &box_mesh,
                &Operation::Inset {
                    face: top,
                    distance: 0.4,
                },
            )
            .unwrap(),
        )
        .unwrap();
        let drilled = evaluate_reference(
            &crate::plan(
                &inset,
                &Operation::Extrude {
                    faces: vec![top],
                    offset: [0.0, 0.0, -1.0],
                },
            )
            .unwrap(),
        )
        .unwrap();
        let edge = *drilled
            .edges
            .iter()
            .find(|(_, e)| {
                e.vertices.iter().all(|v| {
                    (drilled.vertices[v][2] - (-1.0)).abs() < 1e-4
                        && (drilled.vertices[v][1] - (-1.5)).abs() < 1e-4
                })
            })
            .unwrap()
            .0;
        let mut beveled = evaluate_reference(
            &crate::plan(&drilled, &Operation::Bevel { edge, width: 0.2 }).unwrap(),
        )
        .unwrap();

        let faces: Vec<FaceId> = beveled.faces.keys().copied().collect();
        smart_unwrap_and_pack(&mut beveled, &faces, &SmartUvOptions::default()).unwrap();
        beveled
    }

    #[test]
    fn bake_procedural_maps_produces_valid_pngs_and_embeds_in_glb_bundle() {
        let mesh = beveled_pocket_box();
        let bake_opts = BakeOptions {
            resolution: 128,
            ao_samples: 16,
            ..BakeOptions::default()
        };
        let baked = bake_procedural_maps(&mesh, &bake_opts).unwrap();
        let baked_again = bake_procedural_maps(&mesh, &bake_opts).unwrap();
        assert_eq!(baked, baked_again, "baking must be deterministic");

        assert_eq!(baked.resolution, 128);
        assert!(baked.rasterized_texels > 0);
        assert!(
            baked.coverage > 0.2 && baked.coverage <= 1.0,
            "unexpected coverage: {}",
            baked.coverage
        );
        assert!(
            baked.mean_ao > 0.15 && baked.mean_ao < 0.99,
            "unexpected mean_ao: {}",
            baked.mean_ao
        );

        let ao_png = baked.ao_png.expect("expected AO PNG");
        let curvature_png = baked.curvature_png.expect("expected curvature PNG");
        let normal_png = baked.normal_png.expect("expected normal PNG");

        let mut options = Options::default();
        options.materials.insert(
            0,
            Material {
                name: Some("baked_crate".into()),
                base_color: [0.8, 0.8, 0.8, 1.0],
                metallic: 0.1,
                roughness: 0.6,
                base_color_texture: Some(TextureReference {
                    uri: "curvature.png".into(),
                    tex_coord: 0,
                }),
                normal_texture: Some(TextureReference {
                    uri: "normal.png".into(),
                    tex_coord: 0,
                }),
                normal_scale: Some(1.0),
                occlusion_texture: Some(TextureReference {
                    uri: "ao.png".into(),
                    tex_coord: 0,
                }),
                occlusion_strength: Some(0.85),
                ..Default::default()
            },
        );

        let mut embedded = EmbeddedTextures::new();
        embedded.insert("ao.png".into(), ao_png);
        embedded.insert("curvature.png".into(), curvature_png);
        embedded.insert("normal.png".into(), normal_png);

        validate_embedded_textures(&mesh, &options, &embedded).unwrap();

        let bundle = AssetBundle {
            asset_name: "baked_crate",
            lod0: &mesh,
            lods: &[],
            colliders: &[],
        };
        let bundle_bytes = glb_bundle(&bundle, &options, &embedded).unwrap();
        let bundle_check = crate::export_checks::check_glb_bytes(&bundle_bytes).unwrap();
        assert_eq!(bundle_check["ok"], json!(true), "{bundle_check}");

        let json_len = u32::from_le_bytes(bundle_bytes[12..16].try_into().unwrap()) as usize;
        let doc: Value = serde_json::from_slice(&bundle_bytes[20..20 + json_len]).unwrap();
        let mat0 = &doc["materials"][0];
        assert!(mat0["occlusionTexture"]["index"].is_number());
        assert_eq!(mat0["occlusionTexture"]["texCoord"], json!(0));
        assert_eq!(mat0["occlusionTexture"]["strength"], json!(0.85_f32));
        assert!(mat0["normalTexture"]["index"].is_number());

        let single_bytes = glb_with_textures(&mesh, &options, &embedded).unwrap();
        let single_check = crate::export_checks::check_glb_bytes(&single_bytes).unwrap();
        assert_eq!(single_check["ok"], json!(true), "{single_check}");
        let fidelity = crate::export_checks::check_owned_glb_fidelity_with_textures(
            &single_bytes,
            &mesh,
            &options,
            &embedded,
        )
        .unwrap();
        assert!(fidelity.passed, "{fidelity:?}");
    }

    #[test]
    fn bake_options_validation_rejects_invalid_inputs() {
        let mesh = beveled_pocket_box();
        assert!(bake_procedural_maps(&PolyMesh::default(), &BakeOptions::default(),).is_err());
        assert!(
            bake_procedural_maps(
                &mesh,
                &BakeOptions {
                    resolution: 32,
                    ..BakeOptions::default()
                },
            )
            .is_err()
        );
        assert!(
            bake_procedural_maps(
                &mesh,
                &BakeOptions {
                    resolution: 2048,
                    ..BakeOptions::default()
                },
            )
            .is_err()
        );
        assert!(
            bake_procedural_maps(
                &mesh,
                &BakeOptions {
                    ao_samples: 2,
                    ..BakeOptions::default()
                },
            )
            .is_err()
        );
        assert!(
            bake_procedural_maps(
                &mesh,
                &BakeOptions {
                    ao_samples: 128,
                    ..BakeOptions::default()
                },
            )
            .is_err()
        );
        assert!(
            bake_procedural_maps(
                &mesh,
                &BakeOptions {
                    dilation_px: 17,
                    ..BakeOptions::default()
                },
            )
            .is_err()
        );
        assert!(
            bake_procedural_maps(
                &mesh,
                &BakeOptions {
                    ao_radius: Some(0.0),
                    ..BakeOptions::default()
                },
            )
            .is_err()
        );
        assert!(
            bake_procedural_maps(
                &mesh,
                &BakeOptions {
                    ao_radius: Some(f32::NAN),
                    ..BakeOptions::default()
                },
            )
            .is_err()
        );
    }

    #[test]
    fn bake_high_to_low_transfers_sculpted_detail_to_low_poly_normal_map() {
        let mut low_poly = evaluate_reference(
            &game::plan(
                &PolyMesh::default(),
                &GameOperation::Create {
                    surface: Surface::QuadSphere {
                        radii: [1.0, 1.0, 1.0],
                        divisions: 4,
                    },
                    origin: [0.0, 0.0, 0.0],
                    material: 0,
                },
            )
            .unwrap(),
        )
        .unwrap();
        for face in low_poly.faces.values_mut() {
            face.shading = FaceShading::Smooth;
        }
        let low_faces: Vec<FaceId> = low_poly.faces.keys().copied().collect();
        smart_unwrap_and_pack(&mut low_poly, &low_faces, &SmartUvOptions::default()).unwrap();

        let mut high_base = evaluate_reference(
            &game::plan(
                &PolyMesh::default(),
                &GameOperation::Create {
                    surface: Surface::QuadSphere {
                        radii: [1.0, 1.0, 1.0],
                        divisions: 8,
                    },
                    origin: [0.0, 0.0, 0.0],
                    material: 0,
                },
            )
            .unwrap(),
        )
        .unwrap();
        for face in high_base.faces.values_mut() {
            face.shading = FaceShading::Smooth;
        }
        let high_faces: Vec<FaceId> = high_base.faces.keys().copied().collect();
        let high_poly = evaluate_reference(
            &game::plan(
                &high_base,
                &GameOperation::Edit {
                    faces: high_faces,
                    edit: Edit::SculptNoise {
                        noise_kind: SculptNoiseKind::RockFacet,
                        amplitude: 0.12,
                        frequency: 2.6,
                        octaves: 3,
                        lacunarity: 2.0,
                        gain: 0.5,
                        seed: 19,
                        symmetry: None,
                        center: None,
                        radius: None,
                    },
                },
            )
            .unwrap(),
        )
        .unwrap();

        let h2l_opts = HighToLowBakeOptions {
            bake: BakeOptions {
                resolution: 128,
                ao_samples: 16,
                ..BakeOptions::default()
            },
            cage_distance: None,
            max_ray_distance: None,
        };
        let baked = bake_high_to_low(&low_poly, &high_poly, &h2l_opts).unwrap();
        let baked_again = bake_high_to_low(&low_poly, &high_poly, &h2l_opts).unwrap();
        assert_eq!(
            baked, baked_again,
            "high-to-low baking must be deterministic"
        );
        assert_eq!(baked.resolution, 128);
        assert!(baked.rasterized_texels > 0);
        assert!(baked.coverage > 0.2 && baked.coverage <= 1.0);

        let ao_png = baked.ao_png.expect("expected AO PNG");
        let curvature_png = baked.curvature_png.expect("expected curvature PNG");
        let normal_png = baked.normal_png.expect("expected normal PNG");

        let decoder = png::Decoder::new(std::io::Cursor::new(&normal_png));
        let mut reader = decoder.read_info().unwrap();
        let mut rgb = vec![0u8; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut rgb).unwrap();
        let pixels = &rgb[..info.buffer_size()];
        let chunks = pixels.as_chunks::<3>().0;
        let mut non_neutral = 0usize;
        let mut nx_sum = 0.0_f64;
        let mut ny_sum = 0.0_f64;
        for px in chunks {
            let nx = (f64::from(px[0]) / 255.0) * 2.0 - 1.0;
            let ny = (f64::from(px[1]) / 255.0) * 2.0 - 1.0;
            nx_sum += nx;
            ny_sum += ny;
            if px[0].abs_diff(128) > 4 || px[1].abs_diff(128) > 4 {
                non_neutral += 1;
            }
        }
        let n_px = chunks.len() as f64;
        let mean_x = nx_sum / n_px;
        let mean_y = ny_sum / n_px;
        let var = chunks
            .iter()
            .map(|px| {
                let dx = ((f64::from(px[0]) / 255.0) * 2.0 - 1.0) - mean_x;
                let dy = ((f64::from(px[1]) / 255.0) * 2.0 - 1.0) - mean_y;
                dx * dx + dy * dy
            })
            .sum::<f64>()
            / n_px;
        let std_dev = var.sqrt();
        assert!(
            std_dev > 0.01 && non_neutral > 100,
            "expected sculpted normal deviation (std_dev={std_dev}, non_neutral={non_neutral})"
        );

        let mut options = Options::default();
        options.materials.insert(
            0,
            Material {
                name: Some("sculpted_rock".into()),
                base_color: [0.75, 0.72, 0.68, 1.0],
                metallic: 0.0,
                roughness: 0.75,
                base_color_texture: Some(TextureReference {
                    uri: "curvature.png".into(),
                    tex_coord: 0,
                }),
                normal_texture: Some(TextureReference {
                    uri: "normal.png".into(),
                    tex_coord: 0,
                }),
                normal_scale: Some(1.0),
                occlusion_texture: Some(TextureReference {
                    uri: "ao.png".into(),
                    tex_coord: 0,
                }),
                occlusion_strength: Some(0.9),
                ..Default::default()
            },
        );
        let mut embedded = EmbeddedTextures::new();
        embedded.insert("ao.png".into(), ao_png);
        embedded.insert("curvature.png".into(), curvature_png);
        embedded.insert("normal.png".into(), normal_png);
        validate_embedded_textures(&low_poly, &options, &embedded).unwrap();

        let bundle = AssetBundle {
            asset_name: "sculpted_rock",
            lod0: &low_poly,
            lods: &[],
            colliders: &[],
        };
        let bundle_bytes = glb_bundle(&bundle, &options, &embedded).unwrap();
        let bundle_check = crate::export_checks::check_glb_bytes(&bundle_bytes).unwrap();
        assert_eq!(bundle_check["ok"], json!(true), "{bundle_check}");

        assert!(
            bake_high_to_low(
                &low_poly,
                &high_poly,
                &HighToLowBakeOptions {
                    cage_distance: Some(0.0),
                    ..HighToLowBakeOptions::default()
                },
            )
            .is_err()
        );
        assert!(
            bake_high_to_low(
                &low_poly,
                &high_poly,
                &HighToLowBakeOptions {
                    max_ray_distance: Some(-1.0),
                    ..HighToLowBakeOptions::default()
                },
            )
            .is_err()
        );
    }

    #[test]
    fn bake_multicore_matches_single_threaded_bit_exact() {
        let mesh = beveled_pocket_box();
        let bake_opts = BakeOptions {
            resolution: 64,
            ao_samples: 8,
            ..BakeOptions::default()
        };
        let proc_single = bake_procedural_maps_with_workers(&mesh, &bake_opts, 1).unwrap();
        let proc_multi = bake_procedural_maps_with_workers(&mesh, &bake_opts, 4).unwrap();
        assert_eq!(
            proc_single, proc_multi,
            "procedural bake must be bit-exact independent of worker count"
        );

        let h2l_opts = HighToLowBakeOptions {
            bake: bake_opts,
            cage_distance: None,
            max_ray_distance: None,
        };
        let h2l_single = bake_high_to_low_with_workers(&mesh, &mesh, &h2l_opts, 1).unwrap();
        let h2l_multi = bake_high_to_low_with_workers(&mesh, &mesh, &h2l_opts, 4).unwrap();
        assert_eq!(
            h2l_single, h2l_multi,
            "high-to-low bake must be bit-exact independent of worker count"
        );
    }
}
