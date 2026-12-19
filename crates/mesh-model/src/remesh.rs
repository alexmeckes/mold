//! General deterministic isotropic surface remesher (Botsch-Kobbelt).
//!
//! Refines, coarsens, equalizes valences, and tangentially relaxes triangulated
//! surfaces while preserving sharp feature edges, corners, boundary loops,
//! material seams, corner UVs, and surface fidelity via a deterministic AABB BVH.
use crate::{
    FaceId, FaceShading, ModelError, PolyMesh, VertexId, add_face, add_vertex, invalid, key,
    rebuild_edges_with_boundary, triangulate, unsupported, validate,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const MAX_INPUT_TRIANGLES: usize = 50_000;
const MIN_MAX_TRIANGLES: usize = 4;
const MAX_OUTPUT_TRIANGLES: usize = 50_000;
const MAX_SPLIT_SUBPASSES: usize = 16;
const MAX_FLIP_SUBPASSES: usize = 3;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct IsotropicRemeshOptions {
    /// Target triangle edge length in model units. When `None`, auto-computed as
    /// `bounding_box_diagonal / 24.0` (clamped to a safe positive value).
    pub target_edge_length: Option<f32>,
    /// Number of Botsch-Kobbelt remesh iterations (1..=20, default 5).
    pub iterations: u32,
    /// Sharp feature edge preservation dihedral angle in degrees (default 35.0; 180.0 disables feature locks).
    pub feature_angle_deg: f32,
    /// Tangential Laplacian relaxation factor in 0.0..=1.0 (default 0.5).
    pub relaxation: f32,
    /// Re-project smoothed vertices onto the original surface BVH (default true).
    pub project_to_surface: bool,
    /// Hard cap on output triangles to prevent runaway subdivision (default 20_000, max 50_000).
    pub max_triangles: usize,
}

impl Default for IsotropicRemeshOptions {
    fn default() -> Self {
        Self {
            target_edge_length: None,
            iterations: 5,
            feature_angle_deg: 35.0,
            relaxation: 0.5,
            project_to_surface: true,
            max_triangles: 20_000,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct IsotropicRemeshStats {
    pub input_triangles: usize,
    pub output_triangles: usize,
    pub splits: usize,
    pub collapses: usize,
    pub flips: usize,
    pub target_edge_length: f32,
    pub mean_edge_length: f32,
    pub min_angle_deg: f32,
}

#[derive(Clone, Debug)]
pub struct IsotropicRemeshReport {
    pub mesh: PolyMesh,
    pub stats: IsotropicRemeshStats,
}

// ============================================================================
// Vector & Geometry Primitives (f64)
// ============================================================================

#[inline]
fn add3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn scale3(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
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
fn norm2(a: [f64; 3]) -> f64 {
    dot3(a, a)
}

#[inline]
fn norm3(a: [f64; 3]) -> f64 {
    norm2(a).sqrt()
}

#[inline]
fn dist2(a: [f64; 3], b: [f64; 3]) -> f64 {
    norm2(sub3(a, b))
}

#[inline]
fn normalize3(a: [f64; 3]) -> Option<[f64; 3]> {
    let l = norm3(a);
    if l.is_finite() && l > 1e-18 {
        Some(scale3(a, 1.0 / l))
    } else {
        None
    }
}

#[inline]
fn mid3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        0.5 * (a[0] + b[0]),
        0.5 * (a[1] + b[1]),
        0.5 * (a[2] + b[2]),
    ]
}

#[inline]
fn to_f32(p: [f64; 3]) -> [f32; 3] {
    [p[0] as f32, p[1] as f32, p[2] as f32]
}

#[inline]
fn edge_key(a: usize, b: usize) -> (usize, usize) {
    if a < b { (a, b) } else { (b, a) }
}

/// Checks whether the rounded f32 triangle passes the exact predicates used by `validation.rs`.
fn tri_valid_f32(a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> bool {
    let p = [to_f32(a), to_f32(b), to_f32(c)];
    if p.iter().flatten().any(|x| !x.is_finite()) {
        return false;
    }
    if p[0] == p[1] || p[1] == p[2] || p[2] == p[0] {
        return false;
    }
    let d1 = [
        f64::from(p[1][0]) - f64::from(p[0][0]),
        f64::from(p[1][1]) - f64::from(p[0][1]),
        f64::from(p[1][2]) - f64::from(p[0][2]),
    ];
    let d2 = [
        f64::from(p[2][0]) - f64::from(p[0][0]),
        f64::from(p[2][1]) - f64::from(p[0][1]),
        f64::from(p[2][2]) - f64::from(p[0][2]),
    ];
    let n = cross3(d1, d2);
    let len = norm3(n);
    if !len.is_finite() || len <= 1e-18 {
        return false;
    }
    let unit = scale3(n, 1.0 / len);
    let extent = norm3(d1).max(norm3(d2));
    let limit = extent.max(1e-20) * 1e-5;
    if dot3(d1, unit).abs() > limit || dot3(d2, unit).abs() > limit {
        return false;
    }
    let drop = (0..3)
        .max_by(|&i, &j| unit[i].abs().total_cmp(&unit[j].abs()))
        .unwrap();
    let axes = match drop {
        0 => [1, 2],
        1 => [2, 0],
        _ => [0, 1],
    };
    let q = [
        [p[0][axes[0]], p[0][axes[1]]],
        [p[1][axes[0]], p[1][axes[1]]],
        [p[2][axes[0]], p[2][axes[1]]],
    ];
    if q[0] == q[1] || q[1] == q[2] || q[2] == q[0] {
        return false;
    }
    let area = (f64::from(q[1][0]) - f64::from(q[0][0]))
        * (f64::from(q[2][1]) - f64::from(q[0][1]))
        - (f64::from(q[1][1]) - f64::from(q[0][1])) * (f64::from(q[2][0]) - f64::from(q[0][0]));
    if area == 0.0 || !area.is_finite() {
        return false;
    }
    let o = mesh_core::orient2d_filtered(q[0], q[1], q[2]).unwrap_or(0);
    if area > 0.0 { o > 0 } else { o < 0 }
}

/// Minimum interior angle of triangle `(a, b, c)` in radians.
fn tri_min_angle_rad(a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> f64 {
    let corner_angle = |o: [f64; 3], p: [f64; 3], q: [f64; 3]| -> f64 {
        let u = sub3(p, o);
        let v = sub3(q, o);
        let sin_mag = norm3(cross3(u, v));
        let cos_mag = dot3(u, v);
        if sin_mag == 0.0 && cos_mag == 0.0 {
            0.0
        } else {
            sin_mag.atan2(cos_mag)
        }
    };
    corner_angle(a, b, c)
        .min(corner_angle(b, c, a))
        .min(corner_angle(c, a, b))
}

/// Exact Voronoi-region closest point on triangle `(a, b, c)` to query `p`
/// (Christer Ericson, *Real-Time Collision Detection*, §5.1.5).
fn closest_point_on_triangle(p: [f64; 3], a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> [f64; 3] {
    let ab = sub3(b, a);
    let ac = sub3(c, a);
    let ap = sub3(p, a);
    let d1 = dot3(ab, ap);
    let d2 = dot3(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }

    let bp = sub3(p, b);
    let d3 = dot3(ab, bp);
    let d4 = dot3(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }

    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let denom = d1 - d3;
        if denom > 0.0 {
            return add3(a, scale3(ab, d1 / denom));
        }
        return a;
    }

    let cp = sub3(p, c);
    let d5 = dot3(ab, cp);
    let d6 = dot3(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }

    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let denom = d2 - d6;
        if denom > 0.0 {
            return add3(a, scale3(ac, d2 / denom));
        }
        return a;
    }

    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let denom = (d4 - d3) + (d5 - d6);
        if denom > 0.0 {
            let w = (d4 - d3) / denom;
            return add3(b, scale3(sub3(c, b), w));
        }
        return b;
    }

    let sum = va + vb + vc;
    if sum > 0.0 && sum.is_finite() {
        let denom = 1.0 / sum;
        let v = vb * denom;
        let w = vc * denom;
        add3(add3(a, scale3(ab, v)), scale3(ac, w))
    } else {
        // Degenerate fallback: nearest of the three vertices.
        let da = dist2(p, a);
        let db = dist2(p, b);
        let dc = dist2(p, c);
        if da <= db && da <= dc {
            a
        } else if db <= dc {
            b
        } else {
            c
        }
    }
}

fn closest_point_on_segment(p: [f64; 3], a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    let ab = sub3(b, a);
    let len2 = norm2(ab);
    if len2 <= 1e-24 {
        return a;
    }
    let t = (dot3(sub3(p, a), ab) / len2).clamp(0.0, 1.0);
    add3(a, scale3(ab, t))
}

// ============================================================================
// Compact Deterministic Reference Surface BVH + Feature Segment Index
// ============================================================================

#[derive(Clone, Copy, Debug)]
struct Aabb {
    lo: [f64; 3],
    hi: [f64; 3],
}

impl Aabb {
    fn from_points(pts: &[[f64; 3]]) -> Self {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in pts {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        Self { lo, hi }
    }

    fn merge(self, other: Self) -> Self {
        Self {
            lo: [
                self.lo[0].min(other.lo[0]),
                self.lo[1].min(other.lo[1]),
                self.lo[2].min(other.lo[2]),
            ],
            hi: [
                self.hi[0].max(other.hi[0]),
                self.hi[1].max(other.hi[1]),
                self.hi[2].max(other.hi[2]),
            ],
        }
    }

    #[inline]
    fn dist2(self, p: [f64; 3]) -> f64 {
        let mut d2 = 0.0;
        for (k, &pk) in p.iter().enumerate() {
            let d = (self.lo[k] - pk).max(0.0).max(pk - self.hi[k]);
            d2 += d * d;
        }
        d2
    }
}

#[derive(Clone, Copy)]
struct RefTri {
    a: [f64; 3],
    b: [f64; 3],
    c: [f64; 3],
    normal: [f64; 3],
    bounds: Aabb,
    centroid: [f64; 3],
}

#[derive(Clone, Copy)]
enum BvhKind {
    Leaf { start: usize, end: usize },
    Branch { left: usize, right: usize },
}

#[derive(Clone, Copy)]
struct BvhNode {
    bounds: Aabb,
    kind: BvhKind,
}

struct RefBvh {
    tris: Vec<RefTri>,
    order: Vec<usize>,
    nodes: Vec<BvhNode>,
    root: Option<usize>,
}

impl RefBvh {
    fn build(tris: Vec<RefTri>) -> Self {
        let mut order: Vec<usize> = (0..tris.len()).collect();
        let mut nodes = Vec::with_capacity(tris.len().saturating_mul(2));
        let root = if tris.is_empty() {
            None
        } else {
            Some(Self::build_node(
                &tris,
                &mut order,
                &mut nodes,
                0,
                tris.len(),
                0,
            ))
        };
        Self {
            tris,
            order,
            nodes,
            root,
        }
    }

    fn build_node(
        tris: &[RefTri],
        order: &mut [usize],
        nodes: &mut Vec<BvhNode>,
        start: usize,
        end: usize,
        depth: usize,
    ) -> usize {
        let mut bounds = tris[order[start]].bounds;
        let mut c_lo = tris[order[start]].centroid;
        let mut c_hi = c_lo;
        for &idx in &order[start + 1..end] {
            let t = &tris[idx];
            bounds = bounds.merge(t.bounds);
            for k in 0..3 {
                c_lo[k] = c_lo[k].min(t.centroid[k]);
                c_hi[k] = c_hi[k].max(t.centroid[k]);
            }
        }
        if end - start <= 4 || depth >= 48 {
            let id = nodes.len();
            nodes.push(BvhNode {
                bounds,
                kind: BvhKind::Leaf { start, end },
            });
            return id;
        }
        let ext = [c_hi[0] - c_lo[0], c_hi[1] - c_lo[1], c_hi[2] - c_lo[2]];
        let mut axis = 0usize;
        if ext[1] > ext[axis] {
            axis = 1;
        }
        if ext[2] > ext[axis] {
            axis = 2;
        }
        order[start..end].sort_unstable_by(|&a, &b| {
            tris[a].centroid[axis]
                .total_cmp(&tris[b].centroid[axis])
                .then_with(|| a.cmp(&b))
        });
        let mid = start + (end - start) / 2;
        let id = nodes.len();
        nodes.push(BvhNode {
            bounds,
            kind: BvhKind::Leaf { start, end },
        });
        let left = Self::build_node(tris, order, nodes, start, mid, depth + 1);
        let right = Self::build_node(tris, order, nodes, mid, end, depth + 1);
        nodes[id].kind = BvhKind::Branch { left, right };
        id
    }

    fn closest_point_query(&self, p: [f64; 3], hint_normal: Option<[f64; 3]>) -> Option<[f64; 3]> {
        let root = self.root?;
        let mut stack = [0usize; 64];
        let mut sp = 1usize;
        stack[0] = root;
        let mut best_d2 = f64::INFINITY;
        let mut best_tri = usize::MAX;
        let mut best_pt = p;

        while sp > 0 {
            sp -= 1;
            let node = self.nodes[stack[sp]];
            if node.bounds.dist2(p) > best_d2 {
                continue;
            }
            match node.kind {
                BvhKind::Leaf { start, end } => {
                    for &tid in &self.order[start..end] {
                        let t = &self.tris[tid];
                        if let Some(hn) = hint_normal
                            && dot3(t.normal, hn) <= 0.1
                        {
                            continue;
                        }
                        if t.bounds.dist2(p) > best_d2 {
                            continue;
                        }
                        let q = closest_point_on_triangle(p, t.a, t.b, t.c);
                        let d2 = dist2(p, q);
                        if d2 < best_d2 || (d2 == best_d2 && tid < best_tri) {
                            best_d2 = d2;
                            best_tri = tid;
                            best_pt = q;
                        }
                    }
                }
                BvhKind::Branch { left, right } => {
                    let dl = self.nodes[left].bounds.dist2(p);
                    let dr = self.nodes[right].bounds.dist2(p);
                    // Push farther child first so the nearer child is popped first.
                    if dl <= dr {
                        if dr <= best_d2 && sp < stack.len() {
                            stack[sp] = right;
                            sp += 1;
                        }
                        if dl <= best_d2 && sp < stack.len() {
                            stack[sp] = left;
                            sp += 1;
                        }
                    } else {
                        if dl <= best_d2 && sp < stack.len() {
                            stack[sp] = left;
                            sp += 1;
                        }
                        if dr <= best_d2 && sp < stack.len() {
                            stack[sp] = right;
                            sp += 1;
                        }
                    }
                }
            }
        }
        if best_tri != usize::MAX {
            Some(best_pt)
        } else {
            None
        }
    }

    fn closest_point(&self, p: [f64; 3], hint_normal: Option<[f64; 3]>) -> [f64; 3] {
        if let Some(hn) = hint_normal
            && let Some(q) = self.closest_point_query(p, Some(hn))
        {
            return q;
        }
        self.closest_point_query(p, None).unwrap_or(p)
    }
}

#[derive(Clone, Copy)]
struct RefSeg {
    a: [f64; 3],
    b: [f64; 3],
    bounds: Aabb,
    centroid: [f64; 3],
}

struct FeatureSegBvh {
    segs: Vec<RefSeg>,
    order: Vec<usize>,
    nodes: Vec<BvhNode>,
    root: Option<usize>,
}

impl FeatureSegBvh {
    fn build(segments: &[([f64; 3], [f64; 3])]) -> Self {
        let segs: Vec<RefSeg> = segments
            .iter()
            .map(|&(a, b)| RefSeg {
                a,
                b,
                bounds: Aabb::from_points(&[a, b]),
                centroid: mid3(a, b),
            })
            .collect();
        let mut order: Vec<usize> = (0..segs.len()).collect();
        let mut nodes = Vec::with_capacity(segs.len().saturating_mul(2));
        let root = if segs.is_empty() {
            None
        } else {
            Some(Self::build_node(
                &segs,
                &mut order,
                &mut nodes,
                0,
                segs.len(),
                0,
            ))
        };
        Self {
            segs,
            order,
            nodes,
            root,
        }
    }

    fn build_node(
        segs: &[RefSeg],
        order: &mut [usize],
        nodes: &mut Vec<BvhNode>,
        start: usize,
        end: usize,
        depth: usize,
    ) -> usize {
        let mut bounds = segs[order[start]].bounds;
        let mut c_lo = segs[order[start]].centroid;
        let mut c_hi = c_lo;
        for &idx in &order[start + 1..end] {
            let s = &segs[idx];
            bounds = bounds.merge(s.bounds);
            for k in 0..3 {
                c_lo[k] = c_lo[k].min(s.centroid[k]);
                c_hi[k] = c_hi[k].max(s.centroid[k]);
            }
        }
        if end - start <= 4 || depth >= 48 {
            let id = nodes.len();
            nodes.push(BvhNode {
                bounds,
                kind: BvhKind::Leaf { start, end },
            });
            return id;
        }
        let ext = [c_hi[0] - c_lo[0], c_hi[1] - c_lo[1], c_hi[2] - c_lo[2]];
        let mut axis = 0usize;
        if ext[1] > ext[axis] {
            axis = 1;
        }
        if ext[2] > ext[axis] {
            axis = 2;
        }
        order[start..end].sort_unstable_by(|&a, &b| {
            segs[a].centroid[axis]
                .total_cmp(&segs[b].centroid[axis])
                .then_with(|| a.cmp(&b))
        });
        let mid = start + (end - start) / 2;
        let id = nodes.len();
        nodes.push(BvhNode {
            bounds,
            kind: BvhKind::Leaf { start, end },
        });
        let left = Self::build_node(segs, order, nodes, start, mid, depth + 1);
        let right = Self::build_node(segs, order, nodes, mid, end, depth + 1);
        nodes[id].kind = BvhKind::Branch { left, right };
        id
    }

    fn closest_point(&self, p: [f64; 3]) -> Option<[f64; 3]> {
        let root = self.root?;
        let mut stack = [0usize; 64];
        let mut sp = 1usize;
        stack[0] = root;
        let mut best_d2 = f64::INFINITY;
        let mut best_seg = usize::MAX;
        let mut best_pt = p;

        while sp > 0 {
            sp -= 1;
            let node = self.nodes[stack[sp]];
            if node.bounds.dist2(p) > best_d2 {
                continue;
            }
            match node.kind {
                BvhKind::Leaf { start, end } => {
                    for &sid in &self.order[start..end] {
                        let s = &self.segs[sid];
                        if s.bounds.dist2(p) > best_d2 {
                            continue;
                        }
                        let q = closest_point_on_segment(p, s.a, s.b);
                        let d2 = dist2(p, q);
                        if d2 < best_d2 || (d2 == best_d2 && sid < best_seg) {
                            best_d2 = d2;
                            best_seg = sid;
                            best_pt = q;
                        }
                    }
                }
                BvhKind::Branch { left, right } => {
                    let dl = self.nodes[left].bounds.dist2(p);
                    let dr = self.nodes[right].bounds.dist2(p);
                    if dl <= dr {
                        if dr <= best_d2 && sp < stack.len() {
                            stack[sp] = right;
                            sp += 1;
                        }
                        if dl <= best_d2 && sp < stack.len() {
                            stack[sp] = left;
                            sp += 1;
                        }
                    } else {
                        if dl <= best_d2 && sp < stack.len() {
                            stack[sp] = left;
                            sp += 1;
                        }
                        if dr <= best_d2 && sp < stack.len() {
                            stack[sp] = right;
                            sp += 1;
                        }
                    }
                }
            }
        }
        if best_seg != usize::MAX {
            Some(best_pt)
        } else {
            None
        }
    }
}

// ============================================================================
// Working Indexed Triangle Mesh with O(1) Local Adjacency
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum VertKind {
    Interior = 0,
    Crease = 1,
    Corner = 2,
}

#[derive(Clone, Debug)]
struct RemeshVert {
    pos: [f64; 3],
    kind: VertKind,
    alive: bool,
    tris: Vec<usize>,
}

#[derive(Clone, Debug)]
struct RemeshTri {
    v: [usize; 3],
    uv: [[f32; 2]; 3],
    mat: u32,
    alive: bool,
}

#[derive(Clone, Copy, Default)]
struct EdgeTris {
    tris: [usize; 2],
    len: usize,
}

impl EdgeTris {
    #[inline]
    fn push(&mut self, tid: usize) {
        if self.len < 2 {
            self.tris[self.len] = tid;
        }
        self.len += 1;
    }

    #[inline]
    fn len(self) -> usize {
        self.len
    }

    #[inline]
    fn is_empty(self) -> bool {
        self.len == 0
    }

    #[inline]
    fn as_slice(&self) -> &[usize] {
        &self.tris[..self.len.min(2)]
    }

    #[inline]
    fn contains(self, tid: usize) -> bool {
        let n = self.len.min(2);
        (n >= 1 && self.tris[0] == tid) || (n >= 2 && self.tris[1] == tid)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum RelaxProposal {
    None,
    InteriorProjected { p_tan: [f64; 3], p_proj: [f64; 3] },
    InteriorTangential { p_tan: [f64; 3] },
    CreaseStraight { p_cand: [f64; 3] },
    CreaseProjected { p_proj: [f64; 3] },
}

#[derive(Clone, Copy)]
struct RelaxConfig {
    relaxation: f64,
    cos_feature: f64,
    check_dihedral: bool,
    project_to_surface: bool,
}

#[derive(Default)]
struct RemeshScratch {
    edges: Vec<(usize, usize)>,
    long_edges: Vec<(f64, usize, usize)>,
    short_edges: Vec<(f64, usize, usize)>,
    nbrs_u: Vec<usize>,
    nbrs_v: Vec<usize>,
    feat_u: Vec<usize>,
    feat_v: Vec<usize>,
    common: Vec<usize>,
    opposites: Vec<usize>,
    affected_tris: Vec<usize>,
    drop_feat_nbrs: Vec<usize>,
    normals: Vec<[f64; 3]>,
    snapshot: Vec<[f64; 3]>,
    relax_proposals: Vec<RelaxProposal>,
}

#[derive(Clone)]
struct RemeshMesh {
    verts: Vec<RemeshVert>,
    tris: Vec<RemeshTri>,
    feature_edges: BTreeSet<(usize, usize)>,
    alive_tri_count: usize,
}

impl RemeshMesh {
    fn add_vert(&mut self, pos: [f64; 3], kind: VertKind) -> usize {
        let id = self.verts.len();
        self.verts.push(RemeshVert {
            pos,
            kind,
            alive: true,
            tris: Vec::with_capacity(8),
        });
        id
    }

    fn add_tri(&mut self, v: [usize; 3], uv: [[f32; 2]; 3], mat: u32) -> usize {
        let tid = self.tris.len();
        self.tris.push(RemeshTri {
            v,
            uv,
            mat,
            alive: true,
        });
        for &vid in &v {
            self.verts[vid].tris.push(tid);
        }
        self.alive_tri_count += 1;
        tid
    }

    fn kill_tri(&mut self, tid: usize) {
        if !self.tris[tid].alive {
            return;
        }
        self.tris[tid].alive = false;
        let v = self.tris[tid].v;
        for vid in v {
            self.verts[vid].tris.retain(|&t| t != tid);
        }
        self.alive_tri_count -= 1;
    }

    fn edge_tris(&self, u: usize, v: usize) -> EdgeTris {
        let (scan, other) = if self.verts[u].tris.len() <= self.verts[v].tris.len() {
            (&self.verts[u].tris, v)
        } else {
            (&self.verts[v].tris, u)
        };
        let mut out = EdgeTris::default();
        for &tid in scan {
            let tv = self.tris[tid].v;
            if tv[0] == other || tv[1] == other || tv[2] == other {
                out.push(tid);
            }
        }
        out
    }

    fn edge_exists(&self, u: usize, v: usize) -> bool {
        let (scan, other) = if self.verts[u].tris.len() <= self.verts[v].tris.len() {
            (&self.verts[u].tris, v)
        } else {
            (&self.verts[v].tris, u)
        };
        for &tid in scan {
            let tv = self.tris[tid].v;
            if tv[0] == other || tv[1] == other || tv[2] == other {
                return true;
            }
        }
        false
    }

    fn fill_vertex_neighbors(&self, u: usize, nbrs: &mut Vec<usize>) {
        nbrs.clear();
        for &tid in &self.verts[u].tris {
            for &vid in &self.tris[tid].v {
                if vid != u {
                    nbrs.push(vid);
                }
            }
        }
        nbrs.sort_unstable();
        nbrs.dedup();
    }

    fn vertex_valence_with_scratch(&self, u: usize, nbrs: &mut Vec<usize>) -> usize {
        self.fill_vertex_neighbors(u, nbrs);
        nbrs.len()
    }

    fn tri_unit_normal(&self, tid: usize) -> Option<[f64; 3]> {
        let tv = self.tris[tid].v;
        let a = self.verts[tv[0]].pos;
        let b = self.verts[tv[1]].pos;
        let c = self.verts[tv[2]].pos;
        normalize3(cross3(sub3(b, a), sub3(c, a)))
    }

    fn collect_alive_edges_into(&self, edges: &mut Vec<(usize, usize)>) {
        edges.clear();
        let needed = self.alive_tri_count * 3;
        if edges.capacity() < needed {
            edges.reserve(needed - edges.capacity());
        }
        for t in &self.tris {
            if !t.alive {
                continue;
            }
            edges.push(edge_key(t.v[0], t.v[1]));
            edges.push(edge_key(t.v[1], t.v[2]));
            edges.push(edge_key(t.v[2], t.v[0]));
        }
        edges.sort_unstable();
        edges.dedup();
    }

    fn fill_feature_neighbors(&self, u: usize, nbr_scratch: &mut Vec<usize>, out: &mut Vec<usize>) {
        self.fill_vertex_neighbors(u, nbr_scratch);
        out.clear();
        for &w in nbr_scratch.iter() {
            if self.feature_edges.contains(&edge_key(u, w)) {
                out.push(w);
            }
        }
    }

    fn feature_neighbor_count(&self, u: usize, nbr_scratch: &mut Vec<usize>) -> usize {
        self.fill_vertex_neighbors(u, nbr_scratch);
        nbr_scratch
            .iter()
            .filter(|&&w| self.feature_edges.contains(&edge_key(u, w)))
            .count()
    }

    /// Checks whether moving vertex `vid` to `new_pos` keeps all incident triangles
    /// valid, non-degenerate, and aligned with their current normals (`dot > min_dot`).
    fn move_preserves_triangles(
        &self,
        vid: usize,
        new_pos: [f64; 3],
        min_cross_len: f64,
        min_dot: f64,
    ) -> bool {
        if new_pos.iter().any(|x| !x.is_finite()) {
            return false;
        }
        for &tid in &self.verts[vid].tris {
            let tv = self.tris[tid].v;
            let p_old = [
                self.verts[tv[0]].pos,
                self.verts[tv[1]].pos,
                self.verts[tv[2]].pos,
            ];
            let Some(old_n) =
                normalize3(cross3(sub3(p_old[1], p_old[0]), sub3(p_old[2], p_old[0])))
            else {
                return false;
            };
            let mut p_new = p_old;
            for k in 0..3 {
                if tv[k] == vid {
                    p_new[k] = new_pos;
                }
            }
            let new_cr = cross3(sub3(p_new[1], p_new[0]), sub3(p_new[2], p_new[0]));
            let new_len = norm3(new_cr);
            if !new_len.is_finite() || new_len <= min_cross_len {
                return false;
            }
            let new_n = scale3(new_cr, 1.0 / new_len);
            if dot3(old_n, new_n) <= min_dot {
                return false;
            }
            if !tri_valid_f32(p_new[0], p_new[1], p_new[2]) {
                return false;
            }
        }
        true
    }
}

// ============================================================================
// Validation & Initialization
// ============================================================================

fn validate_options(options: &IsotropicRemeshOptions) -> Result<(), ModelError> {
    if let Some(len) = options.target_edge_length
        && (!len.is_finite() || len <= 0.0)
    {
        return Err(invalid("target_edge_length must be finite and positive"));
    }
    if !(1..=20).contains(&options.iterations) {
        return Err(invalid("iterations must be in 1..=20"));
    }
    if !options.feature_angle_deg.is_finite() || !(0.0..=180.0).contains(&options.feature_angle_deg)
    {
        return Err(invalid(
            "feature_angle_deg must be finite and in 0.0..=180.0",
        ));
    }
    if !options.relaxation.is_finite() || !(0.0..=1.0).contains(&options.relaxation) {
        return Err(invalid("relaxation must be finite and in 0.0..=1.0"));
    }
    if !(MIN_MAX_TRIANGLES..=MAX_OUTPUT_TRIANGLES).contains(&options.max_triangles) {
        return Err(invalid("max_triangles must be in 4..=50_000"));
    }
    Ok(())
}

struct PreparedInput {
    mesh: RemeshMesh,
    ref_bvh: RefBvh,
    feature_bvh: FeatureSegBvh,
    target_edge_length: f64,
    bbox_diag: f64,
    input_triangles: usize,
}

fn prepare_input(
    source: &PolyMesh,
    options: &IsotropicRemeshOptions,
) -> Result<PreparedInput, ModelError> {
    validate_options(options)?;
    validate(source)?;
    let tri = triangulate(source)?;
    let input_triangles = tri.mesh.triangles.len();
    if input_triangles == 0 || tri.mesh.positions.is_empty() {
        return Err(invalid("cannot remesh empty mesh"));
    }
    if input_triangles > MAX_INPUT_TRIANGLES {
        return Err(unsupported("input triangle count exceeds 50_000 limit"));
    }

    let mut mesh = RemeshMesh {
        verts: Vec::with_capacity(tri.mesh.positions.len()),
        tris: Vec::with_capacity(input_triangles),
        feature_edges: BTreeSet::new(),
        alive_tri_count: 0,
    };
    for p in &tri.mesh.positions {
        mesh.add_vert(
            [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])],
            VertKind::Interior,
        );
    }

    let mut ref_tris = Vec::with_capacity(input_triangles);
    let mut bb_lo = [f64::INFINITY; 3];
    let mut bb_hi = [f64::NEG_INFINITY; 3];

    for (i, &t) in tri.mesh.triangles.iter().enumerate() {
        let v = [t[0] as usize, t[1] as usize, t[2] as usize];
        let uv = tri.mesh.corner_uvs[i];
        let mat = source.faces[&tri.triangle_faces[i]].material;
        mesh.add_tri(v, uv, mat);

        let a = mesh.verts[v[0]].pos;
        let b = mesh.verts[v[1]].pos;
        let c = mesh.verts[v[2]].pos;
        for pt in [a, b, c] {
            for k in 0..3 {
                bb_lo[k] = bb_lo[k].min(pt[k]);
                bb_hi[k] = bb_hi[k].max(pt[k]);
            }
        }
        let normal = normalize3(cross3(sub3(b, a), sub3(c, a))).unwrap_or([0.0, 0.0, 0.0]);
        let centroid = [
            (a[0] + b[0] + c[0]) / 3.0,
            (a[1] + b[1] + c[1]) / 3.0,
            (a[2] + b[2] + c[2]) / 3.0,
        ];
        ref_tris.push(RefTri {
            a,
            b,
            c,
            normal,
            bounds: Aabb::from_points(&[a, b, c]),
            centroid,
        });
    }

    // Mark any unreferenced vertices dead.
    for v in &mut mesh.verts {
        if v.tris.is_empty() {
            v.alive = false;
        }
    }

    let diag = norm3(sub3(bb_hi, bb_lo));
    if !diag.is_finite() || diag <= 0.0 {
        return Err(invalid("degenerate mesh bounding box"));
    }
    let target_edge_length = match options.target_edge_length {
        Some(t) => f64::from(t),
        None => (diag / 24.0).max(1e-4),
    };

    // Classify edges into boundary, material seam, and sharp dihedral features.
    let mut edge_inc: BTreeMap<(usize, usize), EdgeTris> = BTreeMap::new();
    for (tid, t) in mesh.tris.iter().enumerate() {
        for k in 0..3 {
            let ek = edge_key(t.v[k], t.v[(k + 1) % 3]);
            edge_inc.entry(ek).or_default().push(tid);
        }
    }

    let cos_feature = f64::from(options.feature_angle_deg).to_radians().cos();
    let check_dihedral = options.feature_angle_deg < 180.0;

    // Track per-edge classification tags so mixed boundary/material junctions become corners.
    let mut feature_edge_tag: BTreeMap<(usize, usize), (bool, u32, u32)> = BTreeMap::new();
    let mut feature_segments: Vec<([f64; 3], [f64; 3])> = Vec::new();

    for (&ek, &inc) in &edge_inc {
        let is_boundary = inc.len() != 2;
        let is_seam = inc.len() == 2 && mesh.tris[inc.tris[0]].mat != mesh.tris[inc.tris[1]].mat;
        let is_sharp = if check_dihedral && inc.len() == 2 {
            if options.feature_angle_deg <= 0.0 {
                true
            } else {
                let d = dot3(ref_tris[inc.tris[0]].normal, ref_tris[inc.tris[1]].normal)
                    .clamp(-1.0, 1.0);
                d <= cos_feature + 1e-12
            }
        } else {
            false
        };
        if is_boundary || is_seam || is_sharp {
            mesh.feature_edges.insert(ek);
            let tag = if inc.len() == 2 {
                let m0 = mesh.tris[inc.tris[0]].mat;
                let m1 = mesh.tris[inc.tris[1]].mat;
                (false, m0.min(m1), m0.max(m1))
            } else {
                let m0 = mesh.tris[inc.tris[0]].mat;
                (true, m0, u32::MAX)
            };
            feature_edge_tag.insert(ek, tag);
            feature_segments.push((mesh.verts[ek.0].pos, mesh.verts[ek.1].pos));
        }
    }

    // Classify vertices into Interior, Crease, or Corner.
    let mut vert_feat_nbrs: Vec<Vec<usize>> = vec![Vec::new(); mesh.verts.len()];
    for &(u, v) in &mesh.feature_edges {
        vert_feat_nbrs[u].push(v);
        vert_feat_nbrs[v].push(u);
    }

    for (vid, nbrs) in vert_feat_nbrs.iter().enumerate() {
        if !mesh.verts[vid].alive || nbrs.is_empty() {
            continue;
        }
        if nbrs.len() != 2 {
            mesh.verts[vid].kind = VertKind::Corner;
            continue;
        }
        let e0 = edge_key(vid, nbrs[0]);
        let e1 = edge_key(vid, nbrs[1]);
        if feature_edge_tag.get(&e0) != feature_edge_tag.get(&e1) {
            mesh.verts[vid].kind = VertKind::Corner;
            continue;
        }
        let p = mesh.verts[vid].pos;
        let p0 = mesh.verts[nbrs[0]].pos;
        let p1 = mesh.verts[nbrs[1]].pos;
        let bend_sharp = if check_dihedral {
            if options.feature_angle_deg <= 0.0 {
                true
            } else if let (Some(d0), Some(d1)) = (normalize3(sub3(p, p0)), normalize3(sub3(p1, p)))
            {
                dot3(d0, d1).clamp(-1.0, 1.0) <= cos_feature + 1e-12
            } else {
                true
            }
        } else {
            false
        };
        mesh.verts[vid].kind = if bend_sharp {
            VertKind::Corner
        } else {
            VertKind::Crease
        };
    }

    let ref_bvh = RefBvh::build(ref_tris);
    let feature_bvh = FeatureSegBvh::build(&feature_segments);

    Ok(PreparedInput {
        mesh,
        ref_bvh,
        feature_bvh,
        target_edge_length,
        bbox_diag: diag,
        input_triangles,
    })
}

// ============================================================================
// Step A: Split Long Edges (len > hi)
// ============================================================================

fn split_long_edges(
    mesh: &mut RemeshMesh,
    ref_bvh: &RefBvh,
    hi: f64,
    min_cross_len: f64,
    project_to_surface: bool,
    max_triangles: usize,
    scratch: &mut RemeshScratch,
) -> usize {
    let hi2 = hi * hi;
    let mut total_splits = 0usize;

    for _pass in 0..MAX_SPLIT_SUBPASSES {
        if mesh.alive_tri_count >= max_triangles {
            break;
        }
        mesh.collect_alive_edges_into(&mut scratch.edges);
        scratch.long_edges.clear();
        for &(u, v) in &scratch.edges {
            let l2 = dist2(mesh.verts[u].pos, mesh.verts[v].pos);
            if l2 > hi2 {
                scratch.long_edges.push((l2, u, v));
            }
        }
        if scratch.long_edges.is_empty() {
            break;
        }
        // Sort descending by length, deterministic tie-break by (u, v).
        scratch.long_edges.sort_unstable_by(|a, b| {
            b.0.total_cmp(&a.0)
                .then_with(|| a.1.cmp(&b.1))
                .then_with(|| a.2.cmp(&b.2))
        });

        let mut pass_splits = 0usize;
        for edge_idx in 0..scratch.long_edges.len() {
            let (_, u, v) = scratch.long_edges[edge_idx];
            if !mesh.verts[u].alive || !mesh.verts[v].alive {
                continue;
            }
            let pu = mesh.verts[u].pos;
            let pv = mesh.verts[v].pos;
            if dist2(pu, pv) <= hi2 {
                continue;
            }
            let inc = mesh.edge_tris(u, v);
            if inc.is_empty() || inc.len() > 2 {
                continue;
            }
            if mesh.alive_tri_count + inc.len() > max_triangles {
                continue;
            }

            let ek = edge_key(u, v);
            let is_feature = mesh.feature_edges.contains(&ek) || inc.len() == 1;
            let raw_mid = mid3(pu, pv);
            let mid_kind = if is_feature {
                VertKind::Crease
            } else {
                VertKind::Interior
            };

            // Determine midpoint position: feature edges stay strictly on (u, v);
            // interior edges project onto the reference BVH if enabled and valid.
            let check_split_pos = |cand: [f64; 3]| -> bool {
                if to_f32(cand) == to_f32(pu) || to_f32(cand) == to_f32(pv) {
                    return false;
                }
                for &tid in inc.as_slice() {
                    let t = &mesh.tris[tid];
                    let Some(old_n) = mesh.tri_unit_normal(tid) else {
                        return false;
                    };
                    let iu = t.v.iter().position(|&x| x == u).unwrap();
                    let iv = t.v.iter().position(|&x| x == v).unwrap();
                    let iw = 3 - iu - iv;
                    let pw = mesh.verts[t.v[iw]].pos;
                    let (pair1, pair2) = if (iu + 1) % 3 == iv {
                        ([pu, cand, pw], [cand, pv, pw])
                    } else {
                        ([pv, cand, pw], [cand, pu, pw])
                    };
                    for tri_pts in [pair1, pair2] {
                        let cr = cross3(sub3(tri_pts[1], tri_pts[0]), sub3(tri_pts[2], tri_pts[0]));
                        let len = norm3(cr);
                        if !len.is_finite() || len <= min_cross_len {
                            return false;
                        }
                        if dot3(old_n, scale3(cr, 1.0 / len)) <= 0.25 {
                            return false;
                        }
                        if !tri_valid_f32(tri_pts[0], tri_pts[1], tri_pts[2]) {
                            return false;
                        }
                    }
                }
                true
            };

            let mid_pos = if !is_feature && project_to_surface {
                let mut avg_n = [0.0; 3];
                for &tid in inc.as_slice() {
                    if let Some(n) = mesh.tri_unit_normal(tid) {
                        avg_n = add3(avg_n, n);
                    }
                }
                let hint = normalize3(avg_n);
                let proj = ref_bvh.closest_point(raw_mid, hint);
                if check_split_pos(proj) {
                    proj
                } else if check_split_pos(raw_mid) {
                    raw_mid
                } else {
                    continue;
                }
            } else if check_split_pos(raw_mid) {
                raw_mid
            } else {
                continue;
            };

            let mid = mesh.add_vert(mid_pos, mid_kind);
            if is_feature {
                mesh.feature_edges.remove(&ek);
                mesh.feature_edges.insert(edge_key(u, mid));
                mesh.feature_edges.insert(edge_key(mid, v));
            }

            for &tid in inc.as_slice() {
                let t = mesh.tris[tid].clone();
                let iu = t.v.iter().position(|&x| x == u).unwrap();
                let iv = t.v.iter().position(|&x| x == v).unwrap();
                let iw = 3 - iu - iv;
                let w = t.v[iw];
                let uv_u = t.uv[iu];
                let uv_v = t.uv[iv];
                let uv_w = t.uv[iw];
                let uv_mid = [0.5 * (uv_u[0] + uv_v[0]), 0.5 * (uv_u[1] + uv_v[1])];

                mesh.kill_tri(tid);
                if (iu + 1) % 3 == iv {
                    mesh.add_tri([u, mid, w], [uv_u, uv_mid, uv_w], t.mat);
                    mesh.add_tri([mid, v, w], [uv_mid, uv_v, uv_w], t.mat);
                } else {
                    mesh.add_tri([v, mid, w], [uv_v, uv_mid, uv_w], t.mat);
                    mesh.add_tri([mid, u, w], [uv_mid, uv_u, uv_w], t.mat);
                }
            }
            pass_splits += 1;
            total_splits += 1;
        }
        if pass_splits == 0 {
            break;
        }
    }

    total_splits
}

// ============================================================================
// Step B: Collapse Short Edges (len < lo)
// ============================================================================

#[allow(clippy::too_many_arguments)]
fn collapse_short_edges(
    mesh: &mut RemeshMesh,
    ref_bvh: &RefBvh,
    feature_bvh: &FeatureSegBvh,
    lo: f64,
    hi: f64,
    sliver_len: f64,
    min_cross_len: f64,
    cos_feature: f64,
    check_dihedral: bool,
    project_to_surface: bool,
    scratch: &mut RemeshScratch,
) -> usize {
    const MAX_SLIVER_SUBPASSES: usize = 4;
    let lo2 = lo * lo;
    let hi2 = hi * hi;
    let sliver_len2 = sliver_len * sliver_len;

    let mut collapses = 0usize;

    for subpass in 0..MAX_SLIVER_SUBPASSES {
        let limit2 = if subpass == 0 { lo2 } else { sliver_len2 };
        mesh.collect_alive_edges_into(&mut scratch.edges);
        scratch.short_edges.clear();
        for &(u, v) in &scratch.edges {
            let l2 = dist2(mesh.verts[u].pos, mesh.verts[v].pos);
            if l2 < limit2 {
                scratch.short_edges.push((l2, u, v));
            }
        }
        if scratch.short_edges.is_empty() {
            break;
        }
        // Sort ascending by length, deterministic tie-break by (u, v).
        scratch.short_edges.sort_unstable_by(|a, b| {
            a.0.total_cmp(&b.0)
                .then_with(|| a.1.cmp(&b.1))
                .then_with(|| a.2.cmp(&b.2))
        });

        let mut pass_sliver_collapses = 0usize;

        for edge_idx in 0..scratch.short_edges.len() {
            let (_, u, v) = scratch.short_edges[edge_idx];
            if !mesh.verts[u].alive || !mesh.verts[v].alive {
                continue;
            }
            let pu = mesh.verts[u].pos;
            let pv = mesh.verts[v].pos;
            let cur_l2 = dist2(pu, pv);
            if cur_l2 >= limit2 {
                continue;
            }
            let inc = mesh.edge_tris(u, v);
            if inc.is_empty() || inc.len() > 2 {
                continue;
            }
            // Prevent collapsing the entire mesh down below a valid surface.
            if mesh.alive_tri_count <= inc.len() + 2 {
                continue;
            }

            let ek = edge_key(u, v);
            let is_feature = mesh.feature_edges.contains(&ek) || inc.len() == 1;
            let is_sliver = cur_l2 < sliver_len2;
            let ku = mesh.verts[u].kind;
            let kv = mesh.verts[v].kind;

            // Enforce vertex constraint hierarchy (micro-slivers < sliver_len are
            // allowed to collapse onto the more constrained endpoint to eliminate
            // boolean-seam artifacts without moving sharp silhouettes).
            if !is_sliver && ku == VertKind::Corner && kv == VertKind::Corner {
                continue;
            }
            let (mut keep, mut drop, candidate_pos, mut uv_blend_t) = if is_sliver {
                if ku > kv {
                    (u, v, pu, 0.0f32)
                } else if kv > ku {
                    (v, u, pv, 1.0f32)
                } else {
                    let deg_u = mesh.feature_neighbor_count(u, &mut scratch.nbrs_u);
                    let deg_v = mesh.feature_neighbor_count(v, &mut scratch.nbrs_u);
                    if deg_v > deg_u {
                        (v, u, pv, 1.0f32)
                    } else {
                        (u, v, pu, 0.0f32)
                    }
                }
            } else if !is_feature {
                if ku != VertKind::Interior && kv != VertKind::Interior {
                    // Never pinch two separate feature/boundary chains together.
                    continue;
                }
                if ku != VertKind::Interior {
                    (u, v, pu, 0.0f32)
                } else if kv != VertKind::Interior {
                    (v, u, pv, 1.0f32)
                } else {
                    let raw = mid3(pu, pv);
                    let pos = if project_to_surface {
                        let mut avg_n = [0.0; 3];
                        for &tid in inc.as_slice() {
                            if let Some(n) = mesh.tri_unit_normal(tid) {
                                avg_n = add3(avg_n, n);
                            }
                        }
                        ref_bvh.closest_point(raw, normalize3(avg_n))
                    } else {
                        raw
                    };
                    (u, v, pos, 0.5f32)
                }
            } else {
                // Feature / boundary / material-seam edge collapse.
                let edge_is_boundary = inc.len() == 1;
                let edge_mats = if inc.len() == 2 {
                    let m0 = mesh.tris[inc.tris[0]].mat;
                    let m1 = mesh.tris[inc.tris[1]].mat;
                    (m0.min(m1), m0.max(m1))
                } else {
                    (mesh.tris[inc.tris[0]].mat, u32::MAX)
                };

                let same_feature_type = |a: usize, b: usize| -> bool {
                    let other_inc = mesh.edge_tris(a, b);
                    let other_boundary = other_inc.len() == 1;
                    if other_boundary != edge_is_boundary
                        || other_inc.is_empty()
                        || other_inc.len() > 2
                    {
                        return false;
                    }
                    let other_mats = if other_inc.len() == 2 {
                        let m0 = mesh.tris[other_inc.tris[0]].mat;
                        let m1 = mesh.tris[other_inc.tris[1]].mat;
                        (m0.min(m1), m0.max(m1))
                    } else {
                        (mesh.tris[other_inc.tris[0]].mat, u32::MAX)
                    };
                    other_mats == edge_mats
                };

                if ku == VertKind::Corner {
                    if kv != VertKind::Crease {
                        continue;
                    }
                    mesh.fill_feature_neighbors(v, &mut scratch.nbrs_u, &mut scratch.feat_u);
                    if scratch.feat_u.len() != 2 {
                        continue;
                    }
                    let other = if scratch.feat_u[0] == u {
                        scratch.feat_u[1]
                    } else {
                        scratch.feat_u[0]
                    };
                    if !same_feature_type(v, other) {
                        continue;
                    }
                    (u, v, pu, 0.0f32)
                } else if kv == VertKind::Corner {
                    if ku != VertKind::Crease {
                        continue;
                    }
                    mesh.fill_feature_neighbors(u, &mut scratch.nbrs_u, &mut scratch.feat_u);
                    if scratch.feat_u.len() != 2 {
                        continue;
                    }
                    let other = if scratch.feat_u[0] == v {
                        scratch.feat_u[1]
                    } else {
                        scratch.feat_u[0]
                    };
                    if !same_feature_type(u, other) {
                        continue;
                    }
                    (v, u, pv, 1.0f32)
                } else {
                    // Both endpoints are Crease vertices.
                    mesh.fill_feature_neighbors(u, &mut scratch.nbrs_u, &mut scratch.feat_u);
                    mesh.fill_feature_neighbors(v, &mut scratch.nbrs_v, &mut scratch.feat_v);
                    if scratch.feat_u.len() != 2 || scratch.feat_v.len() != 2 {
                        continue;
                    }
                    let u_other = if scratch.feat_u[0] == v {
                        scratch.feat_u[1]
                    } else {
                        scratch.feat_u[0]
                    };
                    let v_other = if scratch.feat_v[0] == u {
                        scratch.feat_v[1]
                    } else {
                        scratch.feat_v[0]
                    };
                    if u_other == v_other
                        || !same_feature_type(u, u_other)
                        || !same_feature_type(v, v_other)
                    {
                        continue;
                    }
                    let raw = mid3(pu, pv);
                    let pos = if project_to_surface {
                        if let Some(proj) = feature_bvh.closest_point(raw)
                            && dist2(proj, raw) <= dist2(pu, raw) + 1e-12
                        {
                            proj
                        } else {
                            raw
                        }
                    } else {
                        raw
                    };
                    // Keep curved creases from introducing a sharp kink exceeding feature_angle_deg.
                    if check_dihedral {
                        let d1 = normalize3(sub3(pos, mesh.verts[u_other].pos));
                        let d2 = normalize3(sub3(mesh.verts[v_other].pos, pos));
                        match (d1, d2) {
                            (Some(a), Some(b)) => {
                                if options_bend_exceeds(a, b, cos_feature) {
                                    continue;
                                }
                            }
                            _ => continue,
                        }
                    }
                    (u, v, pos, 0.5f32)
                }
            };

            // Strict manifold link condition: common_neighbors(u, v) == exact opposite vertices of `inc`.
            mesh.fill_vertex_neighbors(u, &mut scratch.nbrs_u);
            mesh.fill_vertex_neighbors(v, &mut scratch.nbrs_v);
            scratch.common.clear();
            let (mut i, mut j) = (0usize, 0usize);
            while i < scratch.nbrs_u.len() && j < scratch.nbrs_v.len() {
                match scratch.nbrs_u[i].cmp(&scratch.nbrs_v[j]) {
                    std::cmp::Ordering::Less => i += 1,
                    std::cmp::Ordering::Greater => j += 1,
                    std::cmp::Ordering::Equal => {
                        scratch.common.push(scratch.nbrs_u[i]);
                        i += 1;
                        j += 1;
                    }
                }
            }
            scratch.opposites.clear();
            for &tid in inc.as_slice() {
                let tv = mesh.tris[tid].v;
                let opp = tv.iter().copied().find(|&x| x != u && x != v).unwrap();
                scratch.opposites.push(opp);
            }
            scratch.opposites.sort_unstable();
            scratch.opposites.dedup();
            if scratch.common != scratch.opposites || scratch.opposites.len() != inc.len() {
                continue;
            }

            // Reject collapsing a dangling ear whose other edges are both boundary, or
            // collapsing across a feature edge incident to `drop` and an opposite vertex
            // (micro-slivers < sliver_len are permitted to transfer that feature edge).
            let mut opp_ok = true;
            for &opp in &scratch.opposites {
                if mesh.edge_tris(u, opp).len() + mesh.edge_tris(v, opp).len() < 3 {
                    opp_ok = false;
                    break;
                }
                if !is_sliver && mesh.feature_edges.contains(&edge_key(drop, opp)) {
                    opp_ok = false;
                    break;
                }
                // Ensure `opp` keeps at least one surviving triangle.
                if mesh.verts[opp].tris.len() <= inc.len()
                    && mesh.verts[opp].tris.iter().all(|&t| inc.contains(t))
                {
                    opp_ok = false;
                    break;
                }
            }
            if !opp_ok {
                continue;
            }

            // Gather all surviving triangles incident to u or v.
            scratch.affected_tris.clear();
            for &tid in mesh.verts[u].tris.iter().chain(mesh.verts[v].tris.iter()) {
                if !inc.contains(tid) {
                    scratch.affected_tris.push(tid);
                }
            }
            scratch.affected_tris.sort_unstable();
            scratch.affected_tris.dedup();
            if scratch.affected_tris.is_empty() {
                continue;
            }

            // Validate candidate position (with fallback to unprojected midpoint for interior-interior,
            // or opposite endpoint for equal-kind micro-slivers).
            let validate_collapse_pos = |pos: [f64; 3]| -> bool {
                if pos.iter().any(|x| !x.is_finite()) {
                    return false;
                }
                let pos_f32 = to_f32(pos);
                // Check no resulting edge exceeds `hi` (for normal collapses) or collapses to zero in f32.
                for &w in scratch.nbrs_u.iter().chain(scratch.nbrs_v.iter()) {
                    if w == u || w == v {
                        continue;
                    }
                    if !is_sliver && dist2(pos, mesh.verts[w].pos) > hi2 {
                        return false;
                    }
                    if to_f32(mesh.verts[w].pos) == pos_f32 {
                        return false;
                    }
                }
                // Check no surviving incident triangle flips normal or degenerates.
                for &tid in &scratch.affected_tris {
                    let tv = mesh.tris[tid].v;
                    let p_old = [
                        mesh.verts[tv[0]].pos,
                        mesh.verts[tv[1]].pos,
                        mesh.verts[tv[2]].pos,
                    ];
                    let Some(old_n) =
                        normalize3(cross3(sub3(p_old[1], p_old[0]), sub3(p_old[2], p_old[0])))
                    else {
                        return false;
                    };
                    let mut p_new = p_old;
                    for k in 0..3 {
                        if tv[k] == u || tv[k] == v {
                            p_new[k] = pos;
                        }
                    }
                    let new_cr = cross3(sub3(p_new[1], p_new[0]), sub3(p_new[2], p_new[0]));
                    let new_len = norm3(new_cr);
                    if !new_len.is_finite() || new_len <= min_cross_len {
                        return false;
                    }
                    if dot3(old_n, scale3(new_cr, 1.0 / new_len)) <= 0.25 {
                        return false;
                    }
                    if !tri_valid_f32(p_new[0], p_new[1], p_new[2]) {
                        return false;
                    }
                }
                true
            };

            let final_pos = if validate_collapse_pos(candidate_pos) {
                candidate_pos
            } else if is_sliver && ku == kv {
                let alt_pos = mesh.verts[drop].pos;
                if validate_collapse_pos(alt_pos) {
                    std::mem::swap(&mut keep, &mut drop);
                    uv_blend_t = if keep == u { 0.0f32 } else { 1.0f32 };
                    alt_pos
                } else {
                    continue;
                }
            } else if !is_sliver
                && ku == VertKind::Interior
                && kv == VertKind::Interior
                && project_to_surface
            {
                let raw = mid3(pu, pv);
                if validate_collapse_pos(raw) {
                    raw
                } else {
                    continue;
                }
            } else {
                continue;
            };

            // Compute optional blended UV reference from the first incident triangle.
            let ref_uv_pair = {
                let t0 = &mesh.tris[inc.tris[0]];
                let iu = t0.v.iter().position(|&x| x == u).unwrap();
                let iv = t0.v.iter().position(|&x| x == v).unwrap();
                let uv_u = t0.uv[iu];
                let uv_v = t0.uv[iv];
                let uv_new = [
                    uv_u[0] * (1.0 - uv_blend_t) + uv_v[0] * uv_blend_t,
                    uv_u[1] * (1.0 - uv_blend_t) + uv_v[1] * uv_blend_t,
                ];
                (uv_u, uv_v, uv_new)
            };

            // Commit collapse: kill incident triangles, transfer drop -> keep.
            for &tid in inc.as_slice() {
                mesh.kill_tri(tid);
            }
            mesh.feature_edges.remove(&ek);
            mesh.verts[keep].pos = final_pos;
            mesh.verts[keep].kind = ku.max(kv);

            // Transfer feature edges incident to `drop` over to `keep`.
            scratch.drop_feat_nbrs.clear();
            let drop_nbrs = if drop == u {
                &scratch.nbrs_u
            } else {
                &scratch.nbrs_v
            };
            for &w in drop_nbrs {
                if w != keep && mesh.feature_edges.contains(&edge_key(drop, w)) {
                    scratch.drop_feat_nbrs.push(w);
                }
            }
            for &w in &scratch.drop_feat_nbrs {
                mesh.feature_edges.remove(&edge_key(drop, w));
                mesh.feature_edges.insert(edge_key(keep, w));
            }

            // Update surviving triangles referencing `drop` (and blend UVs when continuous).
            let drop_tris = std::mem::take(&mut mesh.verts[drop].tris);
            for tid in drop_tris {
                if !mesh.tris[tid].alive {
                    continue;
                }
                let mut corner_idx = None;
                for k in 0..3 {
                    if mesh.tris[tid].v[k] == drop {
                        mesh.tris[tid].v[k] = keep;
                        corner_idx = Some(k);
                    }
                }
                if let Some(k) = corner_idx {
                    let ref_uv_drop = if drop == u {
                        ref_uv_pair.0
                    } else {
                        ref_uv_pair.1
                    };
                    let cur = mesh.tris[tid].uv[k];
                    let du = cur[0] - ref_uv_drop[0];
                    let dv = cur[1] - ref_uv_drop[1];
                    if du * du + dv * dv <= 1e-6 {
                        mesh.tris[tid].uv[k] = ref_uv_pair.2;
                    }
                }
                mesh.verts[keep].tris.push(tid);
            }
            // Also update UV at `keep` corners when collapsing to midpoint.
            if (uv_blend_t - 0.5).abs() < 1e-6 {
                let ref_uv_keep = if keep == u {
                    ref_uv_pair.0
                } else {
                    ref_uv_pair.1
                };
                for &tid in &mesh.verts[keep].tris {
                    if !mesh.tris[tid].alive {
                        continue;
                    }
                    for k in 0..3 {
                        if mesh.tris[tid].v[k] == keep {
                            let cur = mesh.tris[tid].uv[k];
                            let du = cur[0] - ref_uv_keep[0];
                            let dv = cur[1] - ref_uv_keep[1];
                            if du * du + dv * dv <= 1e-6 {
                                mesh.tris[tid].uv[k] = ref_uv_pair.2;
                            }
                        }
                    }
                }
            }
            mesh.verts[keep].tris.sort_unstable();
            mesh.verts[keep].tris.dedup();
            mesh.verts[drop].alive = false;
            collapses += 1;
            if is_sliver {
                pass_sliver_collapses += 1;
            }
        }

        if pass_sliver_collapses == 0 {
            break;
        }
    }

    collapses
}

#[inline]
fn options_bend_exceeds(d1: [f64; 3], d2: [f64; 3], cos_feature: f64) -> bool {
    dot3(d1, d2).clamp(-1.0, 1.0) <= cos_feature + 1e-12
}

// ============================================================================
// Step C: Equalize Valences (Edge Flips)
// ============================================================================

fn equalize_valences(
    mesh: &mut RemeshMesh,
    min_cross_len: f64,
    scratch: &mut RemeshScratch,
) -> usize {
    let mut total_flips = 0usize;
    let min_sliver_angle = 15.0_f64.to_radians();
    let delaunay_gain = 2.0_f64.to_radians();

    for _pass in 0..MAX_FLIP_SUBPASSES {
        mesh.collect_alive_edges_into(&mut scratch.edges);
        let mut pass_flips = 0usize;

        for edge_idx in 0..scratch.edges.len() {
            let (a, b) = scratch.edges[edge_idx];
            let ek = edge_key(a, b);
            if mesh.feature_edges.contains(&ek) {
                continue;
            }
            let inc = mesh.edge_tris(a, b);
            if inc.len() != 2 {
                continue;
            }
            let mut t0 = inc.tris[0];
            let mut t1 = inc.tris[1];
            if mesh.tris[t0].mat != mesh.tris[t1].mat {
                continue;
            }

            // Orient diamond so t0 = (a, b, c) and t1 = (b, a, d).
            let find_edge_dir = |tid: usize, x: usize, y: usize| -> Option<(usize, usize, usize)> {
                let tv = mesh.tris[tid].v;
                for i in 0..3 {
                    let j = (i + 1) % 3;
                    if tv[i] == x && tv[j] == y {
                        return Some((i, j, (i + 2) % 3));
                    }
                }
                None
            };

            let (i0_a, i0_b, i0_c, i1_b, i1_a, i1_d) =
                if let (Some((ia0, ib0, ic0)), Some((ib1, ia1, id1))) =
                    (find_edge_dir(t0, a, b), find_edge_dir(t1, b, a))
                {
                    (ia0, ib0, ic0, ib1, ia1, id1)
                } else if let (Some((ia0, ib0, ic0)), Some((ib1, ia1, id1))) =
                    (find_edge_dir(t1, a, b), find_edge_dir(t0, b, a))
                {
                    std::mem::swap(&mut t0, &mut t1);
                    (ia0, ib0, ic0, ib1, ia1, id1)
                } else {
                    continue;
                };

            let c = mesh.tris[t0].v[i0_c];
            let d = mesh.tris[t1].v[i1_d];
            if c == d || mesh.edge_exists(c, d) {
                continue;
            }

            // Avoid flipping across UV chart discontinuities.
            let uv_a0 = mesh.tris[t0].uv[i0_a];
            let uv_b0 = mesh.tris[t0].uv[i0_b];
            let uv_c = mesh.tris[t0].uv[i0_c];
            let uv_a1 = mesh.tris[t1].uv[i1_a];
            let uv_b1 = mesh.tris[t1].uv[i1_b];
            let uv_d = mesh.tris[t1].uv[i1_d];
            let uv_seam = (uv_a0[0] - uv_a1[0]).powi(2) + (uv_a0[1] - uv_a1[1]).powi(2) > 1e-4
                || (uv_b0[0] - uv_b1[0]).powi(2) + (uv_b0[1] - uv_b1[1]).powi(2) > 1e-4;
            if uv_seam {
                continue;
            }

            let target_val = |v: usize| -> isize {
                if mesh.verts[v].kind == VertKind::Interior {
                    6
                } else {
                    4
                }
            };
            let va = mesh.vertex_valence_with_scratch(a, &mut scratch.nbrs_u) as isize;
            let vb = mesh.vertex_valence_with_scratch(b, &mut scratch.nbrs_u) as isize;
            let vc = mesh.vertex_valence_with_scratch(c, &mut scratch.nbrs_u) as isize;
            let vd = mesh.vertex_valence_with_scratch(d, &mut scratch.nbrs_u) as isize;
            if va <= 3 || vb <= 3 {
                continue;
            }

            let ta = target_val(a);
            let tb = target_val(b);
            let tc = target_val(c);
            let td = target_val(d);

            let dev_before =
                (va - ta).pow(2) + (vb - tb).pow(2) + (vc - tc).pow(2) + (vd - td).pow(2);
            let dev_after = (va - 1 - ta).pow(2)
                + (vb - 1 - tb).pow(2)
                + (vc + 1 - tc).pow(2)
                + (vd + 1 - td).pow(2);

            if dev_after > dev_before {
                continue;
            }

            let pa = mesh.verts[a].pos;
            let pb = mesh.verts[b].pos;
            let pc = mesh.verts[c].pos;
            let pd = mesh.verts[d].pos;

            let (Some(n0), Some(n1)) = (mesh.tri_unit_normal(t0), mesh.tri_unit_normal(t1)) else {
                continue;
            };
            let new_cr0 = cross3(sub3(pd, pa), sub3(pc, pa));
            let new_cr1 = cross3(sub3(pc, pb), sub3(pd, pb));
            let new_len0 = norm3(new_cr0);
            let new_len1 = norm3(new_cr1);
            if !new_len0.is_finite()
                || !new_len1.is_finite()
                || new_len0 <= min_cross_len
                || new_len1 <= min_cross_len
            {
                continue;
            }
            let new_n0 = scale3(new_cr0, 1.0 / new_len0);
            let new_n1 = scale3(new_cr1, 1.0 / new_len1);
            if dot3(new_n0, n0) <= 0.5
                || dot3(new_n0, n1) <= 0.5
                || dot3(new_n1, n0) <= 0.5
                || dot3(new_n1, n1) <= 0.5
            {
                continue;
            }
            if !tri_valid_f32(pa, pd, pc) || !tri_valid_f32(pb, pc, pd) {
                continue;
            }

            let old_min = tri_min_angle_rad(pa, pb, pc).min(tri_min_angle_rad(pb, pa, pd));
            let new_min = tri_min_angle_rad(pa, pd, pc).min(tri_min_angle_rad(pb, pc, pd));
            if dev_after < dev_before {
                if new_min < (old_min * 0.6).min(min_sliver_angle) {
                    continue;
                }
            } else if new_min <= old_min + delaunay_gain {
                continue;
            }

            let mat = mesh.tris[t0].mat;
            mesh.kill_tri(t0);
            mesh.kill_tri(t1);
            mesh.add_tri([a, d, c], [uv_a0, uv_d, uv_c], mat);
            mesh.add_tri([b, c, d], [uv_b1, uv_c, uv_d], mat);
            pass_flips += 1;
            total_flips += 1;
        }

        if pass_flips == 0 {
            break;
        }
    }

    total_flips
}

// ============================================================================
// Step D: Tangential Laplacian Relaxation + BVH Projection
// ============================================================================

#[allow(clippy::too_many_arguments)]
fn project_vertex_range(
    start_vid: usize,
    mesh: &RemeshMesh,
    ref_bvh: &RefBvh,
    feature_bvh: &FeatureSegBvh,
    normals: &[[f64; 3]],
    snapshot: &[[f64; 3]],
    cfg: RelaxConfig,
    out: &mut [RelaxProposal],
    nbrs_scratch: &mut Vec<usize>,
    feat_scratch: &mut Vec<usize>,
) {
    for (offset, slot) in out.iter_mut().enumerate() {
        let vid = start_vid + offset;
        *slot = RelaxProposal::None;
        if !mesh.verts[vid].alive {
            continue;
        }
        match mesh.verts[vid].kind {
            VertKind::Corner => {}
            VertKind::Interior => {
                let Some(vn) = normalize3(normals[vid]) else {
                    continue;
                };
                mesh.fill_vertex_neighbors(vid, nbrs_scratch);
                if nbrs_scratch.is_empty() {
                    continue;
                }
                let mut sum = [0.0; 3];
                for &w in nbrs_scratch.iter() {
                    sum = add3(sum, snapshot[w]);
                }
                let centroid = scale3(sum, 1.0 / (nbrs_scratch.len() as f64));
                let p = snapshot[vid];
                let delta = sub3(centroid, p);
                let tang = sub3(delta, scale3(vn, dot3(delta, vn)));
                let p_tan = add3(p, scale3(tang, cfg.relaxation));

                if cfg.project_to_surface {
                    let p_proj = ref_bvh.closest_point(p_tan, Some(vn));
                    *slot = RelaxProposal::InteriorProjected { p_tan, p_proj };
                } else {
                    *slot = RelaxProposal::InteriorTangential { p_tan };
                }
            }
            VertKind::Crease => {
                mesh.fill_feature_neighbors(vid, nbrs_scratch, feat_scratch);
                if feat_scratch.len() != 2 {
                    continue;
                }
                let p = snapshot[vid];
                let p0 = snapshot[feat_scratch[0]];
                let p1 = snapshot[feat_scratch[1]];
                let (Some(d0), Some(d1)) = (normalize3(sub3(p, p0)), normalize3(sub3(p1, p)))
                else {
                    continue;
                };
                let alignment = dot3(d0, d1).clamp(-1.0, 1.0);
                if cfg.check_dihedral && alignment <= cfg.cos_feature + 1e-12 {
                    continue;
                }
                let p_mid = mid3(p0, p1);
                let p_cand = add3(p, scale3(sub3(p_mid, p), 0.5 * cfg.relaxation));

                if alignment > 0.9999 {
                    // Straight crease segment: sliding stays strictly on the feature line.
                    *slot = RelaxProposal::CreaseStraight { p_cand };
                } else if cfg.project_to_surface
                    && let Some(p_proj) = feature_bvh.closest_point(p_cand)
                    && dist2(p_proj, p_cand) <= dist2(p, p_cand) + 1e-12
                {
                    *slot = RelaxProposal::CreaseProjected { p_proj };
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn project_vertices_to_reference_with_workers(
    mesh: &RemeshMesh,
    ref_bvh: &RefBvh,
    feature_bvh: &FeatureSegBvh,
    normals: &[[f64; 3]],
    snapshot: &[[f64; 3]],
    cfg: RelaxConfig,
    proposals: &mut Vec<RelaxProposal>,
    nbrs_scratch: &mut Vec<usize>,
    feat_scratch: &mut Vec<usize>,
    workers: usize,
) {
    let n_verts = mesh.verts.len();
    proposals.clear();
    proposals.resize(n_verts, RelaxProposal::None);
    if workers <= 1 || n_verts < 256 {
        project_vertex_range(
            0,
            mesh,
            ref_bvh,
            feature_bvh,
            normals,
            snapshot,
            cfg,
            proposals,
            nbrs_scratch,
            feat_scratch,
        );
        return;
    }
    let chunk_size = n_verts.div_ceil(workers);
    let mut chunks = proposals.chunks_mut(chunk_size).enumerate();
    let Some((_, first_chunk)) = chunks.next() else {
        return;
    };
    std::thread::scope(|scope| {
        let handles: Vec<_> = chunks
            .map(|(chunk_idx, chunk)| {
                let start_vid = chunk_idx * chunk_size;
                scope.spawn(move || {
                    let mut local_nbrs = Vec::with_capacity(16);
                    let mut local_feat = Vec::with_capacity(4);
                    project_vertex_range(
                        start_vid,
                        mesh,
                        ref_bvh,
                        feature_bvh,
                        normals,
                        snapshot,
                        cfg,
                        chunk,
                        &mut local_nbrs,
                        &mut local_feat,
                    );
                })
            })
            .collect();
        project_vertex_range(
            0,
            mesh,
            ref_bvh,
            feature_bvh,
            normals,
            snapshot,
            cfg,
            first_chunk,
            nbrs_scratch,
            feat_scratch,
        );
        for h in handles {
            h.join().expect("remesh surface projection worker panicked");
        }
    });
}

fn project_vertices_to_reference(
    mesh: &RemeshMesh,
    ref_bvh: &RefBvh,
    feature_bvh: &FeatureSegBvh,
    cfg: RelaxConfig,
    scratch: &mut RemeshScratch,
) {
    let n_verts = mesh.verts.len();
    let workers = if n_verts >= 256 {
        std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(n_verts / 64)
            .min(8)
    } else {
        1
    };
    project_vertices_to_reference_with_workers(
        mesh,
        ref_bvh,
        feature_bvh,
        &scratch.normals,
        &scratch.snapshot,
        cfg,
        &mut scratch.relax_proposals,
        &mut scratch.nbrs_u,
        &mut scratch.feat_u,
        workers,
    );
}

#[allow(clippy::too_many_arguments)]
fn tangential_relaxation(
    mesh: &mut RemeshMesh,
    ref_bvh: &RefBvh,
    feature_bvh: &FeatureSegBvh,
    relaxation: f64,
    min_cross_len: f64,
    cos_feature: f64,
    check_dihedral: bool,
    project_to_surface: bool,
    scratch: &mut RemeshScratch,
) {
    if relaxation <= 0.0 {
        return;
    }

    let n_verts = mesh.verts.len();
    scratch.normals.clear();
    scratch.normals.resize(n_verts, [0.0f64; 3]);
    for t in &mesh.tris {
        if !t.alive {
            continue;
        }
        let a = mesh.verts[t.v[0]].pos;
        let b = mesh.verts[t.v[1]].pos;
        let c = mesh.verts[t.v[2]].pos;
        let cr = cross3(sub3(b, a), sub3(c, a));
        for &vid in &t.v {
            scratch.normals[vid] = add3(scratch.normals[vid], cr);
        }
    }

    scratch.snapshot.clear();
    scratch.snapshot.extend(mesh.verts.iter().map(|v| v.pos));

    let cfg = RelaxConfig {
        relaxation,
        cos_feature,
        check_dihedral,
        project_to_surface,
    };
    project_vertices_to_reference(mesh, ref_bvh, feature_bvh, cfg, scratch);

    for (vid, &proposal) in scratch.relax_proposals.iter().enumerate() {
        match proposal {
            RelaxProposal::None => {}
            RelaxProposal::InteriorProjected { p_tan, p_proj } => {
                if mesh.move_preserves_triangles(vid, p_proj, min_cross_len, 0.25) {
                    mesh.verts[vid].pos = p_proj;
                } else {
                    let damped = mid3(scratch.snapshot[vid], p_proj);
                    if mesh.move_preserves_triangles(vid, damped, min_cross_len, 0.25) {
                        mesh.verts[vid].pos = damped;
                    } else if mesh.move_preserves_triangles(vid, p_tan, min_cross_len, 0.25) {
                        mesh.verts[vid].pos = p_tan;
                    }
                }
            }
            RelaxProposal::InteriorTangential { p_tan } => {
                if mesh.move_preserves_triangles(vid, p_tan, min_cross_len, 0.25) {
                    mesh.verts[vid].pos = p_tan;
                }
            }
            RelaxProposal::CreaseStraight { p_cand } => {
                if mesh.move_preserves_triangles(vid, p_cand, min_cross_len, 0.25) {
                    mesh.verts[vid].pos = p_cand;
                }
            }
            RelaxProposal::CreaseProjected { p_proj } => {
                if mesh.move_preserves_triangles(vid, p_proj, min_cross_len, 0.5) {
                    mesh.verts[vid].pos = p_proj;
                }
            }
        }
    }
}

// ============================================================================
// Compaction, Validation & Stats
// ============================================================================

fn build_polymesh(
    mesh: &RemeshMesh,
    options: &IsotropicRemeshOptions,
) -> Result<(PolyMesh, BTreeMap<FaceId, usize>), ModelError> {
    let mut out = PolyMesh::default();
    let mut v_map: Vec<Option<VertexId>> = vec![None; mesh.verts.len()];

    for (vid, v) in mesh.verts.iter().enumerate() {
        if !v.alive || v.tris.is_empty() {
            continue;
        }
        v_map[vid] = Some(add_vertex(&mut out, to_f32(v.pos))?);
    }

    let shading = if options.feature_angle_deg == 0.0 {
        FaceShading::Flat
    } else {
        FaceShading::Smooth
    };

    let mut face_to_tri: BTreeMap<FaceId, usize> = BTreeMap::new();
    for (tid, t) in mesh.tris.iter().enumerate() {
        if !t.alive {
            continue;
        }
        let vids = vec![
            v_map[t.v[0]].ok_or_else(|| invalid("missing remesh vertex"))?,
            v_map[t.v[1]].ok_or_else(|| invalid("missing remesh vertex"))?,
            v_map[t.v[2]].ok_or_else(|| invalid("missing remesh vertex"))?,
        ];
        let fid = add_face(&mut out, vids, t.uv.to_vec(), t.mat)?;
        if let Some(face) = out.faces.get_mut(&fid) {
            face.shading = shading;
        }
        face_to_tri.insert(fid, tid);
    }

    let _boundary = rebuild_edges_with_boundary(&mut out)?;

    // Mark preserved feature edges with sharp crease metadata for smooth shading splits.
    if options.feature_angle_deg > 0.0 && options.feature_angle_deg < 180.0 {
        let mut sharp_keys: BTreeSet<[VertexId; 2]> = BTreeSet::new();
        for &(u, v) in &mesh.feature_edges {
            if let (Some(vu), Some(vv)) = (v_map[u], v_map[v]) {
                sharp_keys.insert(key([vu, vv]));
            }
        }
        for edge in out.edges.values_mut() {
            if sharp_keys.contains(&key(edge.vertices)) {
                edge.crease = 1.0;
            }
        }
    }

    Ok((out, face_to_tri))
}

fn compute_stats(
    out: &PolyMesh,
    input_triangles: usize,
    splits: usize,
    collapses: usize,
    flips: usize,
    target_edge_length: f64,
) -> IsotropicRemeshStats {
    let mut edge_sum = 0.0f64;
    let mut edge_count = 0usize;
    for edge in out.edges.values() {
        let a = out.vertices[&edge.vertices[0]].map(f64::from);
        let b = out.vertices[&edge.vertices[1]].map(f64::from);
        edge_sum += norm3(sub3(b, a));
        edge_count += 1;
    }
    let mean_edge_length = if edge_count > 0 {
        (edge_sum / (edge_count as f64)) as f32
    } else {
        0.0
    };

    let mut min_angle_rad = f64::INFINITY;
    for face in out.faces.values() {
        if face.vertices.len() != 3 {
            continue;
        }
        let a = out.vertices[&face.vertices[0]].map(f64::from);
        let b = out.vertices[&face.vertices[1]].map(f64::from);
        let c = out.vertices[&face.vertices[2]].map(f64::from);
        min_angle_rad = min_angle_rad.min(tri_min_angle_rad(a, b, c));
    }
    let min_angle_deg = if min_angle_rad.is_finite() {
        min_angle_rad.to_degrees() as f32
    } else {
        0.0
    };

    IsotropicRemeshStats {
        input_triangles,
        output_triangles: out.faces.len(),
        splits,
        collapses,
        flips,
        target_edge_length: target_edge_length as f32,
        mean_edge_length,
        min_angle_deg,
    }
}

fn run_remesh_loop(
    mesh: &mut RemeshMesh,
    ref_bvh: &RefBvh,
    feature_bvh: &FeatureSegBvh,
    target: f64,
    bbox_diag: f64,
    options: &IsotropicRemeshOptions,
) -> (usize, usize, usize, Vec<[f64; 3]>) {
    let hi = (4.0 / 3.0) * target;
    let lo = (4.0 / 5.0) * target;
    let sliver_len = (target * 0.05).max(bbox_diag * 1e-4);
    let min_cross_len = (2e-12 * target * target).max(1e-18);
    let cos_feature = f64::from(options.feature_angle_deg).to_radians().cos();
    let check_dihedral = options.feature_angle_deg < 180.0;
    let relaxation = f64::from(options.relaxation);

    let mut total_splits = 0usize;
    let mut total_collapses = 0usize;
    let mut total_flips = 0usize;
    let mut pre_relax_pos: Vec<[f64; 3]> = Vec::with_capacity(mesh.verts.len());
    pre_relax_pos.extend(mesh.verts.iter().map(|v| v.pos));
    let mut scratch = RemeshScratch::default();

    for _iter in 0..options.iterations {
        total_splits += split_long_edges(
            mesh,
            ref_bvh,
            hi,
            min_cross_len,
            options.project_to_surface,
            options.max_triangles,
            &mut scratch,
        );
        total_collapses += collapse_short_edges(
            mesh,
            ref_bvh,
            feature_bvh,
            lo,
            hi,
            sliver_len,
            min_cross_len,
            cos_feature,
            check_dihedral,
            options.project_to_surface,
            &mut scratch,
        );
        total_flips += equalize_valences(mesh, min_cross_len, &mut scratch);
        pre_relax_pos.clear();
        pre_relax_pos.extend(mesh.verts.iter().map(|v| v.pos));
        tangential_relaxation(
            mesh,
            ref_bvh,
            feature_bvh,
            relaxation,
            min_cross_len,
            cos_feature,
            check_dihedral,
            options.project_to_surface,
            &mut scratch,
        );
    }

    (total_splits, total_collapses, total_flips, pre_relax_pos)
}

/// Performs general deterministic Botsch-Kobbelt isotropic surface remeshing on `source`.
///
/// Preserves sharp feature edges, corner vertices, boundary loops, material seams,
/// and corner UVs while improving triangle uniformity and guaranteeing a validated,
/// intersection-free `PolyMesh`.
pub fn isotropic_remesh(
    source: &PolyMesh,
    options: &IsotropicRemeshOptions,
) -> Result<IsotropicRemeshReport, ModelError> {
    let prepared = prepare_input(source, options)?;
    let target = prepared.target_edge_length;
    let input_triangles = prepared.input_triangles;

    let mut mesh = prepared.mesh.clone();
    let (mut splits, mut collapses, mut flips, pre_relax_pos) = run_remesh_loop(
        &mut mesh,
        &prepared.ref_bvh,
        &prepared.feature_bvh,
        target,
        prepared.bbox_diag,
        options,
    );

    let (mut out, face_to_tri) = build_polymesh(&mesh, options)?;
    if let Err(err) = validate(&out) {
        // Graceful fallback for rare grazing self-intersections on thin shells:
        // 1. Revert only vertices involved in the reported intersecting faces to pre-relaxation.
        if let ModelError::Intersection { diagnostics, .. } = &err {
            let mut offenders = BTreeSet::new();
            for diag in diagnostics {
                for &fid in &diag.faces {
                    if let Some(&tid) = face_to_tri.get(&fid) {
                        for &vid in &mesh.tris[tid].v {
                            offenders.insert(vid);
                        }
                    }
                }
            }
            if !offenders.is_empty() {
                for &vid in &offenders {
                    if vid < pre_relax_pos.len() {
                        mesh.verts[vid].pos = pre_relax_pos[vid];
                    }
                }
                if let Ok((candidate, _)) = build_polymesh(&mesh, options)
                    && validate(&candidate).is_ok()
                {
                    out = candidate;
                    let stats =
                        compute_stats(&out, input_triangles, splits, collapses, flips, target);
                    return Ok(IsotropicRemeshReport { mesh: out, stats });
                }
            }
        }

        // 2. Revert the entire final relaxation pass.
        for (vid, &p) in pre_relax_pos.iter().enumerate() {
            if vid < mesh.verts.len() {
                mesh.verts[vid].pos = p;
            }
        }
        if let Ok((candidate, _)) = build_polymesh(&mesh, options)
            && validate(&candidate).is_ok()
        {
            out = candidate;
            let stats = compute_stats(&out, input_triangles, splits, collapses, flips, target);
            return Ok(IsotropicRemeshReport { mesh: out, stats });
        }

        // 3. Retry without surface re-projection (keeps splits/collapses/flips on existing planes).
        if options.project_to_surface {
            let mut safe_opts = options.clone();
            safe_opts.project_to_surface = false;
            let mut retry_mesh = prepared.mesh.clone();
            let (s2, c2, f2, _) = run_remesh_loop(
                &mut retry_mesh,
                &prepared.ref_bvh,
                &prepared.feature_bvh,
                target,
                prepared.bbox_diag,
                &safe_opts,
            );
            let (candidate, _) = build_polymesh(&retry_mesh, &safe_opts)?;
            validate(&candidate)?;
            splits = s2;
            collapses = c2;
            flips = f2;
            out = candidate;
        } else {
            return Err(err);
        }
    }

    let stats = compute_stats(&out, input_triangles, splits, collapses, flips, target);
    Ok(IsotropicRemeshReport { mesh: out, stats })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BooleanKind, Operation, Primitive, evaluate_reference, plan};

    fn make_primitive(primitive: Primitive) -> PolyMesh {
        let p = plan(&PolyMesh::default(), &Operation::Primitive(primitive)).unwrap();
        evaluate_reference(&p).unwrap()
    }

    fn mesh_bounds(m: &PolyMesh) -> ([f32; 3], [f32; 3]) {
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for p in m.vertices.values() {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        (lo, hi)
    }

    fn boundary_edge_count(m: &PolyMesh) -> usize {
        let mut counts: BTreeMap<[VertexId; 2], usize> = BTreeMap::new();
        for f in m.faces.values() {
            f.for_each_boundary_edge(|e| {
                *counts.entry(key(e)).or_insert(0) += 1;
            })
            .unwrap();
        }
        counts.values().filter(|&&c| c == 1).count()
    }

    fn euler_characteristic(m: &PolyMesh) -> isize {
        m.vertices.len() as isize - m.edges.len() as isize + m.faces.len() as isize
    }

    fn min_triangle_angle_deg(m: &PolyMesh) -> f64 {
        let t = triangulate(m).unwrap();
        let mut min_rad = f64::INFINITY;
        for tri in &t.mesh.triangles {
            let a = t.mesh.positions[tri[0] as usize].map(f64::from);
            let b = t.mesh.positions[tri[1] as usize].map(f64::from);
            let c = t.mesh.positions[tri[2] as usize].map(f64::from);
            min_rad = min_rad.min(tri_min_angle_rad(a, b, c));
        }
        min_rad.to_degrees()
    }

    #[test]
    fn isotropic_remesh_turns_stretched_box_into_uniform_manifold_solid() {
        let box_mesh = make_primitive(Primitive::Box {
            size: [4.0, 1.0, 0.5],
        });
        let (in_lo, in_hi) = mesh_bounds(&box_mesh);

        let opts = IsotropicRemeshOptions {
            target_edge_length: Some(0.35),
            ..Default::default()
        };
        let report = isotropic_remesh(&box_mesh, &opts).unwrap();

        validate(&report.mesh).unwrap();
        assert_eq!(report.stats.input_triangles, 12);
        assert!(
            report.stats.output_triangles > 100,
            "expected > 100 triangles, got {}",
            report.stats.output_triangles
        );
        assert_eq!(
            boundary_edge_count(&report.mesh),
            0,
            "remeshed box must remain closed manifold"
        );
        assert_eq!(
            euler_characteristic(&report.mesh),
            2,
            "remeshed box must preserve Euler characteristic 2"
        );
        assert!(
            (0.22..=0.50).contains(&report.stats.mean_edge_length),
            "mean edge length {} outside [0.22, 0.50]",
            report.stats.mean_edge_length
        );
        assert!(
            report.stats.min_angle_deg > 20.0,
            "expected min_angle_deg > 20.0, got {}",
            report.stats.min_angle_deg
        );

        let (out_lo, out_hi) = mesh_bounds(&report.mesh);
        for k in 0..3 {
            assert!(
                (in_lo[k] - out_lo[k]).abs() < 1e-3 && (in_hi[k] - out_hi[k]).abs() < 1e-3,
                "bounding box axis {k} drifted: in=({},{}) out=({},{})",
                in_lo[k],
                in_hi[k],
                out_lo[k],
                out_hi[k]
            );
        }
    }

    #[test]
    fn isotropic_remesh_boolean_drilled_plate_improves_triangles_and_preserves_features() {
        let plate = make_primitive(Primitive::Box {
            size: [3.0, 3.0, 0.6],
        });
        let drill = make_primitive(Primitive::Cylinder {
            radius: 0.6,
            height: 1.2,
            segments: 24,
        });
        let drilled = evaluate_reference(
            &plan(
                &plate,
                &Operation::Boolean {
                    kind: BooleanKind::Difference,
                    operand: Box::new(drill),
                },
            )
            .unwrap(),
        )
        .unwrap();

        let input_min_angle = min_triangle_angle_deg(&drilled);
        let (in_lo, in_hi) = mesh_bounds(&drilled);

        let opts = IsotropicRemeshOptions {
            target_edge_length: Some(0.30),
            iterations: 5,
            feature_angle_deg: 35.0,
            relaxation: 0.5,
            project_to_surface: true,
            max_triangles: 20_000,
        };
        let report = isotropic_remesh(&drilled, &opts).unwrap();

        validate(&report.mesh).unwrap();
        assert_eq!(
            boundary_edge_count(&report.mesh),
            0,
            "drilled plate must remain watertight"
        );
        assert_eq!(
            euler_characteristic(&report.mesh),
            0,
            "drilled plate through-hole must preserve genus-1 Euler characteristic 0"
        );
        assert!(
            f64::from(report.stats.min_angle_deg) > input_min_angle,
            "expected min_angle_deg to improve over input ({input_min_angle:.2} -> {:.2})",
            report.stats.min_angle_deg
        );

        // Verify outer bounding box is preserved.
        let (out_lo, out_hi) = mesh_bounds(&report.mesh);
        for k in 0..3 {
            assert!(
                (in_lo[k] - out_lo[k]).abs() < 1e-3 && (in_hi[k] - out_hi[k]).abs() < 1e-3,
                "outer plate bounds drifted on axis {k}"
            );
        }

        // Verify the central cylindrical bore remains open (no vertices inside r < 0.50).
        for p in report.mesh.vertices.values() {
            let r = (f64::from(p[0]).powi(2) + f64::from(p[1]).powi(2)).sqrt();
            assert!(
                r >= 0.52,
                "vertex {p:?} intruded into central through-hole (r={r})"
            );
        }
    }

    #[test]
    fn isotropic_remesh_is_deterministic() {
        let box_mesh = make_primitive(Primitive::Box {
            size: [3.0, 1.5, 0.75],
        });
        let opts = IsotropicRemeshOptions {
            target_edge_length: Some(0.35),
            ..Default::default()
        };
        let a = isotropic_remesh(&box_mesh, &opts).unwrap();
        let b = isotropic_remesh(&box_mesh, &opts).unwrap();

        assert_eq!(a.mesh, b.mesh);
        assert_eq!(a.stats, b.stats);
    }

    #[test]
    fn isotropic_remesh_rejects_invalid_options_and_empty_mesh() {
        let box_mesh = make_primitive(Primitive::Box {
            size: [1.0, 1.0, 1.0],
        });
        assert!(
            isotropic_remesh(&PolyMesh::default(), &IsotropicRemeshOptions::default()).is_err()
        );

        let bad_cases = [
            IsotropicRemeshOptions {
                target_edge_length: Some(0.0),
                ..Default::default()
            },
            IsotropicRemeshOptions {
                target_edge_length: Some(f32::NAN),
                ..Default::default()
            },
            IsotropicRemeshOptions {
                iterations: 0,
                ..Default::default()
            },
            IsotropicRemeshOptions {
                iterations: 21,
                ..Default::default()
            },
            IsotropicRemeshOptions {
                feature_angle_deg: -1.0,
                ..Default::default()
            },
            IsotropicRemeshOptions {
                feature_angle_deg: 181.0,
                ..Default::default()
            },
            IsotropicRemeshOptions {
                relaxation: -0.1,
                ..Default::default()
            },
            IsotropicRemeshOptions {
                relaxation: 1.1,
                ..Default::default()
            },
            IsotropicRemeshOptions {
                max_triangles: 3,
                ..Default::default()
            },
            IsotropicRemeshOptions {
                max_triangles: 50_001,
                ..Default::default()
            },
        ];
        for opts in bad_cases {
            assert!(isotropic_remesh(&box_mesh, &opts).is_err(), "{opts:?}");
        }
    }

    fn min_edge_length(m: &PolyMesh) -> f64 {
        m.edges
            .values()
            .map(|e| {
                let a = m.vertices[&e.vertices[0]].map(f64::from);
                let b = m.vertices[&e.vertices[1]].map(f64::from);
                norm3(sub3(b, a))
            })
            .fold(f64::INFINITY, f64::min)
    }

    #[test]
    fn isotropic_remesh_collapses_microscopic_boolean_seam_sliver_on_sharp_crease() {
        // Construct a watertight triangulated box with an injected microscopic (1.5e-5)
        // boolean-seam sliver edge directly on a 90-degree vertical crease next to a corner.
        let base_box = make_primitive(Primitive::Box {
            size: [0.8, 0.8, 2.0],
        });
        let tri = triangulate(&base_box).unwrap();
        let mut sliver_mesh = PolyMesh::default();
        let mut vids = Vec::with_capacity(tri.mesh.positions.len());
        for &p in &tri.mesh.positions {
            vids.push(add_vertex(&mut sliver_mesh, p).unwrap());
        }

        // Locate the vertical 90-degree crease edge at (x=+0.4, y=+0.4, z=-1.0..+1.0).
        let bot_idx = tri
            .mesh
            .positions
            .iter()
            .position(|p| {
                (p[0] - 0.4).abs() < 1e-5 && (p[1] - 0.4).abs() < 1e-5 && (p[2] + 1.0).abs() < 1e-5
            })
            .expect("bottom crease corner");
        let top_idx = tri
            .mesh
            .positions
            .iter()
            .position(|p| {
                (p[0] - 0.4).abs() < 1e-5 && (p[1] - 0.4).abs() < 1e-5 && (p[2] - 1.0).abs() < 1e-5
            })
            .expect("top crease corner");
        let v_bot = vids[bot_idx];
        let v_top = vids[top_idx];
        let v_sliver = add_vertex(&mut sliver_mesh, [0.4, 0.4, 1.0 - 1.5e-5]).unwrap();

        let mut split_count = 0usize;
        for (ti, &t) in tri.mesh.triangles.iter().enumerate() {
            let tv = [
                vids[t[0] as usize],
                vids[t[1] as usize],
                vids[t[2] as usize],
            ];
            let uv = tri.mesh.corner_uvs[ti];
            let has_bot = tv.iter().position(|&v| v == v_bot);
            let has_top = tv.iter().position(|&v| v == v_top);
            if let (Some(ib), Some(it)) = (has_bot, has_top) {
                let io = 3 - ib - it;
                let uv_s = uv[it];
                let sliver_mat = if split_count == 0 { 1 } else { 0 };
                if (ib + 1) % 3 == it {
                    add_face(
                        &mut sliver_mesh,
                        vec![tv[ib], v_sliver, tv[io]],
                        vec![uv[ib], uv_s, uv[io]],
                        0,
                    )
                    .unwrap();
                    add_face(
                        &mut sliver_mesh,
                        vec![v_sliver, tv[it], tv[io]],
                        vec![uv_s, uv[it], uv[io]],
                        sliver_mat,
                    )
                    .unwrap();
                } else {
                    add_face(
                        &mut sliver_mesh,
                        vec![tv[it], v_sliver, tv[io]],
                        vec![uv[it], uv_s, uv[io]],
                        sliver_mat,
                    )
                    .unwrap();
                    add_face(
                        &mut sliver_mesh,
                        vec![v_sliver, tv[ib], tv[io]],
                        vec![uv_s, uv[ib], uv[io]],
                        0,
                    )
                    .unwrap();
                }
                split_count += 1;
            } else {
                add_face(&mut sliver_mesh, tv.to_vec(), uv.to_vec(), 0).unwrap();
            }
        }
        assert_eq!(
            split_count, 2,
            "expected 2 triangles sharing the 90-degree crease edge"
        );
        rebuild_edges_with_boundary(&mut sliver_mesh).unwrap();
        validate(&sliver_mesh).unwrap();
        assert!(
            min_edge_length(&sliver_mesh) < 2.0e-5,
            "input mesh must contain the injected microscopic sliver edge"
        );

        let (in_lo, in_hi) = mesh_bounds(&sliver_mesh);
        let opts = IsotropicRemeshOptions::default(); // feature_angle_deg: 35.0
        let report = isotropic_remesh(&sliver_mesh, &opts).unwrap();

        validate(&report.mesh).unwrap();
        assert_eq!(boundary_edge_count(&report.mesh), 0);
        assert_eq!(euler_characteristic(&report.mesh), 2);
        let out_min_edge = min_edge_length(&report.mesh);
        assert!(
            out_min_edge > 1e-2,
            "microscopic 90-degree crease sliver must collapse cleanly; got min_edge_length={out_min_edge}"
        );
        let (out_lo, out_hi) = mesh_bounds(&report.mesh);
        for k in 0..3 {
            assert!(
                (in_lo[k] - out_lo[k]).abs() < 1e-3 && (in_hi[k] - out_hi[k]).abs() < 1e-3,
                "sharp silhouette bounds drifted on axis {k}"
            );
        }

        // Verify character skinning & animation deformation succeed without hitting the
        // minimum-rest-edge-relative f32 rounding bound.
        let bones = crate::character_skin::preset_bones(
            &report.mesh,
            crate::character_skin::RigPreset::SpineChain,
            Some(3),
        )
        .unwrap();
        let def = crate::character_skin::auto_bind(
            &report.mesh,
            1,
            bones,
            &crate::character_skin::AutoSkinOptions::default(),
        )
        .unwrap()
        .definition;
        let clip = crate::character_skin::procedural_clip(
            &def,
            crate::character_skin::AnimationPreset::WindSway,
            1.2,
            0.8,
            Some("sway"),
        )
        .unwrap();
        for key in &clip.keys {
            let deformed = crate::character_skin::deform(&report.mesh, 1, &def, &key.pose).unwrap();
            assert!(deformed.report.geometry_valid);
        }
    }

    #[test]
    fn project_vertices_to_reference_parallel_matches_sequential_bit_exact() {
        let base = make_primitive(Primitive::Box {
            size: [2.4, 1.6, 1.2],
        });
        let faces: Vec<FaceId> = base.faces.keys().copied().collect();
        let dense = evaluate_reference(
            &plan(&base, &Operation::SubdivideFaces { faces, segments: 8 }).unwrap(),
        )
        .unwrap();
        let opts = IsotropicRemeshOptions {
            target_edge_length: Some(0.22),
            iterations: 2,
            ..Default::default()
        };
        let prepared = prepare_input(&dense, &opts).unwrap();
        assert!(
            prepared.mesh.verts.len() >= 256,
            "expected >= 256 vertices to exercise parallel projection (got {})",
            prepared.mesh.verts.len()
        );

        let n_verts = prepared.mesh.verts.len();
        let mut normals = vec![[0.0f64; 3]; n_verts];
        for t in &prepared.mesh.tris {
            if !t.alive {
                continue;
            }
            let a = prepared.mesh.verts[t.v[0]].pos;
            let b = prepared.mesh.verts[t.v[1]].pos;
            let c = prepared.mesh.verts[t.v[2]].pos;
            let cr = cross3(sub3(b, a), sub3(c, a));
            for &vid in &t.v {
                normals[vid] = add3(normals[vid], cr);
            }
        }
        let snapshot: Vec<[f64; 3]> = prepared.mesh.verts.iter().map(|v| v.pos).collect();
        let cfg = RelaxConfig {
            relaxation: f64::from(opts.relaxation),
            cos_feature: f64::from(opts.feature_angle_deg).to_radians().cos(),
            check_dihedral: opts.feature_angle_deg < 180.0,
            project_to_surface: true,
        };

        let mut seq_proposals = Vec::new();
        let mut par_proposals = Vec::new();
        let mut nbrs_scratch = Vec::new();
        let mut feat_scratch = Vec::new();
        project_vertices_to_reference_with_workers(
            &prepared.mesh,
            &prepared.ref_bvh,
            &prepared.feature_bvh,
            &normals,
            &snapshot,
            cfg,
            &mut seq_proposals,
            &mut nbrs_scratch,
            &mut feat_scratch,
            1,
        );
        project_vertices_to_reference_with_workers(
            &prepared.mesh,
            &prepared.ref_bvh,
            &prepared.feature_bvh,
            &normals,
            &snapshot,
            cfg,
            &mut par_proposals,
            &mut nbrs_scratch,
            &mut feat_scratch,
            4,
        );
        assert_eq!(par_proposals, seq_proposals);
    }
}
