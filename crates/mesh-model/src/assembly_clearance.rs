//! Bounded CPU diagnostics on represented part surfaces placed using f64 arithmetic.
//! Distances are approximate; exact predicates classify contacts and parity containment.
use super::*;
use num_bigint::BigInt;
use num_traits::{Signed, Zero};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

pub const MAX_PAIRS: usize = 128;
pub const MAX_TRIANGLE_PAIRS: usize = 2_000_000;
pub const MAX_TRIANGLES_PER_PART: usize = 2048;
pub const MAX_CONTAINMENT_WORK: usize = 2_000_000;

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Pair {
    pub first: String,
    pub second: String,
    pub minimum_clearance: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub pairs: Vec<Pair>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Classification {
    Separated,
    SurfaceContact,
    Containment,
    Indeterminate,
}
#[derive(Clone, Debug, PartialEq, Serialize, schemars::JsonSchema)]
pub struct Witness {
    pub instance: String,
    pub face: FaceId,
    /// Index in the deterministic whole-part triangulation, scoped to this assembly.
    pub triangle: usize,
}
#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct PairReport {
    pub first: String,
    pub second: String,
    pub minimum_clearance: f64,
    pub minimum_surface_distance: f64,
    pub distance_approximate: bool,
    /// Conservative numerical comparison guard, not a certified distance error bound.
    pub comparison_guard: f64,
    pub classification: Classification,
    /// None means numerical ambiguity or unsupported solid interpretation.
    pub clearance_pass: Option<bool>,
    pub witnesses: [Witness; 2],
    pub contact_kind: Option<spatial::IntersectionKind>,
    pub first_inside_second: Option<bool>,
    pub second_inside_first: Option<bool>,
    pub diagnostic: String,
}
#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct Report {
    pub executor: String,
    pub all_clear: bool,
    pub pairs: Vec<PairReport>,
    pub triangle_pairs_tested: usize,
    pub containment_triangle_tests: usize,
}

#[derive(Clone, Copy, Debug)]
struct Aabb {
    lo: [f64; 3],
    hi: [f64; 3],
}
impl Aabb {
    #[inline]
    fn from_triangle(tri: &[[f64; 3]; 3]) -> Self {
        let mut lo = tri[0];
        let mut hi = tri[0];
        for p in &tri[1..] {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        Self { lo, hi }
    }
    #[inline]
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
    fn overlaps(self, other: Self) -> bool {
        self.lo[0] <= other.hi[0]
            && other.lo[0] <= self.hi[0]
            && self.lo[1] <= other.hi[1]
            && other.lo[1] <= self.hi[1]
            && self.lo[2] <= other.hi[2]
            && other.lo[2] <= self.hi[2]
    }
    #[inline]
    fn contains_point(self, p: [f64; 3]) -> bool {
        p[0] >= self.lo[0]
            && p[0] <= self.hi[0]
            && p[1] >= self.lo[1]
            && p[1] <= self.hi[1]
            && p[2] >= self.lo[2]
            && p[2] <= self.hi[2]
    }
    #[inline]
    fn max_extent(self) -> f64 {
        (self.hi[0] - self.lo[0])
            .max(self.hi[1] - self.lo[1])
            .max(self.hi[2] - self.lo[2])
    }
    #[inline]
    fn max_abs_coord(self) -> f64 {
        self.lo[0]
            .abs()
            .max(self.hi[0].abs())
            .max(self.lo[1].abs())
            .max(self.hi[1].abs())
            .max(self.lo[2].abs())
            .max(self.hi[2].abs())
    }
    /// Certified Euclidean lower bound on distance between any point in `self` and any point in `other`.
    /// Preserves exact single-axis gaps with zero epsilon shrinkage when subtraction is exact.
    #[inline]
    fn exact_distance_lb(self, other: Self) -> f64 {
        let dx = exact_axis_gap_lb(self.lo[0], self.hi[0], other.lo[0], other.hi[0]);
        let dy = exact_axis_gap_lb(self.lo[1], self.hi[1], other.lo[1], other.hi[1]);
        let dz = exact_axis_gap_lb(self.lo[2], self.hi[2], other.lo[2], other.hi[2]);
        let nonzero = usize::from(dx > 0.0) + usize::from(dy > 0.0) + usize::from(dz > 0.0);
        if nonzero == 0 {
            return 0.0;
        }
        if nonzero == 1 {
            return dx + dy + dz;
        }
        let max_d = dx.max(dy).max(dz);
        if max_d < 1e150 {
            let raw = (dx * dx + dy * dy + dz * dz).sqrt();
            let lb = raw * (1.0 - 8.0 * f64::EPSILON);
            if lb.is_finite() && lb > 0.0 { lb } else { 0.0 }
        } else {
            let raw = dx.hypot(dy).hypot(dz);
            if raw.is_finite() {
                (raw * (1.0 - 16.0 * f64::EPSILON)).max(0.0)
            } else {
                max_d
            }
        }
    }
    /// Conservative upper bound on maximum distance between any point in `self` and any point in `other`.
    #[inline]
    fn distance_ub(self, other: Self) -> f64 {
        let dx = (self.hi[0] - other.lo[0])
            .abs()
            .max((other.hi[0] - self.lo[0]).abs());
        let dy = (self.hi[1] - other.lo[1])
            .abs()
            .max((other.hi[1] - self.lo[1]).abs());
        let dz = (self.hi[2] - other.lo[2])
            .abs()
            .max((other.hi[2] - self.lo[2]).abs());
        if !dx.is_finite() || !dy.is_finite() || !dz.is_finite() {
            return f64::INFINITY;
        }
        let max_d = dx.max(dy).max(dz);
        if max_d < 1e150 {
            (dx * dx + dy * dy + dz * dz).sqrt() * (1.0 + 16.0 * f64::EPSILON)
        } else {
            dx.hypot(dy).hypot(dz) * (1.0 + 16.0 * f64::EPSILON)
        }
    }
}

/// Knuth TwoSum check: returns true iff `fl(a + b) == a + b` with zero rounding error.
#[inline]
fn exact_add_f64(a: f64, b: f64, sum: f64) -> bool {
    if !sum.is_finite() {
        return false;
    }
    let s = a + b;
    if s != sum || !s.is_finite() {
        return false;
    }
    let b_virtual = s - a;
    let a_virtual = s - b_virtual;
    let b_roundoff = b - b_virtual;
    let a_roundoff = a - a_virtual;
    a_roundoff == 0.0 && b_roundoff == 0.0
}

#[inline]
fn exact_axis_gap_lb(a_lo: f64, a_hi: f64, b_lo: f64, b_hi: f64) -> f64 {
    let (hi, lo) = if a_lo > b_hi {
        (a_lo, b_hi)
    } else if b_lo > a_hi {
        (b_lo, a_hi)
    } else {
        return 0.0;
    };
    let d = hi - lo;
    if !d.is_finite() {
        return f64::MAX;
    }
    // Check TwoSum(d, lo) == (hi, 0.0): certifies hi - lo == d with zero rounding error.
    let s = d + lo;
    let v = s - d;
    let err = (d - (s - v)) + (lo - v);
    if s == hi && err == 0.0 {
        d
    } else {
        d.next_down().max(0.0)
    }
}

#[inline]
fn sub64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn dot64(a: [f64; 3], b: [f64; 3]) -> f64 {
    (a[0] * b[0] + a[1] * b[1]) + a[2] * b[2]
}

#[inline]
fn cross_with_mag(u: [f64; 3], v: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let pos = [u[1] * v[2], u[2] * v[0], u[0] * v[1]];
    let neg = [u[2] * v[1], u[0] * v[2], u[1] * v[0]];
    let normal = [pos[0] - neg[0], pos[1] - neg[1], pos[2] - neg[2]];
    let mag = [
        pos[0].abs() + neg[0].abs(),
        pos[1].abs() + neg[1].abs(),
        pos[2].abs() + neg[2].abs(),
    ];
    (normal, mag)
}

#[inline]
fn scale_dir_unit_box(raw_n: [f64; 3]) -> Option<[f64; 3]> {
    let max_c = raw_n[0].abs().max(raw_n[1].abs()).max(raw_n[2].abs());
    if !max_c.is_finite() || max_c == 0.0 {
        return None;
    }
    let n = [raw_n[0] / max_c, raw_n[1] / max_c, raw_n[2] / max_c];
    if n.iter().all(|v| v.is_finite()) {
        Some(n)
    } else {
        None
    }
}

#[inline]
fn projection_domain64(tri: &[[f64; 3]; 3]) -> bool {
    tri.iter().flatten().all(|&v| {
        let exponent = (v.to_bits() >> 52) & 0x7ff;
        v == 0.0 || (823..=1223).contains(&exponent)
    })
}

#[derive(Clone, Copy)]
struct TriMeta {
    bounds: Aabb,
    normal: [f64; 3],
    normal_mag: [f64; 3],
    unit_normal: Option<[f64; 3]>,
    centroid: [f64; 3],
    dom_axis: u8,
    in_proj_domain: bool,
}
impl TriMeta {
    #[inline]
    fn from_triangle(tri: &[[f64; 3]; 3]) -> Self {
        let bounds = Aabb::from_triangle(tri);
        let (normal, normal_mag) = cross_with_mag(sub64(tri[1], tri[0]), sub64(tri[2], tri[0]));
        let abs_n = [normal[0].abs(), normal[1].abs(), normal[2].abs()];
        let mut dom_axis = 0u8;
        if abs_n[1].total_cmp(&abs_n[dom_axis as usize]).is_ge() {
            dom_axis = 1;
        }
        if abs_n[2].total_cmp(&abs_n[dom_axis as usize]).is_ge() {
            dom_axis = 2;
        }
        let unit_normal = scale_dir_unit_box(normal);
        let centroid = [
            (tri[0][0] + tri[1][0] + tri[2][0]) / 3.0,
            (tri[0][1] + tri[1][1] + tri[2][1]) / 3.0,
            (tri[0][2] + tri[1][2] + tri[2][2]) / 3.0,
        ];
        Self {
            bounds,
            normal,
            normal_mag,
            unit_normal,
            centroid,
            dom_axis,
            in_proj_domain: projection_domain64(tri),
        }
    }
    #[inline]
    fn certified_nondegenerate(&self) -> bool {
        self.in_proj_domain
            && (0..3)
                .any(|axis| self.normal[axis].abs() > 16.0 * f64::EPSILON * self.normal_mag[axis])
    }
}

#[derive(Clone, Copy)]
enum BvhNodeKind {
    Leaf { start: usize, end: usize },
    Branch { left: usize, right: usize },
}
#[derive(Clone, Copy)]
struct BvhNode {
    bounds: Aabb,
    min_tri_idx: usize,
    kind: BvhNodeKind,
}
struct Bvh {
    nodes: Vec<BvhNode>,
    order: Vec<usize>,
    root: Option<usize>,
}
impl Bvh {
    fn build(meta: &[TriMeta]) -> Self {
        if meta.is_empty() {
            return Self {
                nodes: Vec::new(),
                order: Vec::new(),
                root: None,
            };
        }
        let mut order: Vec<usize> = (0..meta.len()).collect();
        let centers: Vec<[f64; 3]> = meta
            .iter()
            .map(|m| {
                [
                    (m.bounds.lo[0] + m.bounds.hi[0]) * 0.5,
                    (m.bounds.lo[1] + m.bounds.hi[1]) * 0.5,
                    (m.bounds.lo[2] + m.bounds.hi[2]) * 0.5,
                ]
            })
            .collect();
        let mut nodes = Vec::with_capacity(meta.len());
        let end = order.len();
        let root = build_bvh_rec(meta, &centers, &mut order, &mut nodes, 0, end);
        Self {
            nodes,
            order,
            root: Some(root),
        }
    }
    fn visit_self_overlaps(&self, meta: &[TriMeta], mut visit: impl FnMut(usize, usize) -> bool) {
        let Some(root) = self.root else {
            return;
        };
        let mut stack = PairStack::new((root, root));
        while let Some((a, b)) = stack.pop() {
            let na = self.nodes[a];
            let nb = self.nodes[b];
            if !na.bounds.overlaps(nb.bounds) {
                continue;
            }
            match (na.kind, nb.kind) {
                (
                    BvhNodeKind::Leaf { start: sa, end: ea },
                    BvhNodeKind::Leaf { start: sb, end: eb },
                ) => {
                    for ia in sa..ea {
                        let ta = self.order[ia];
                        let ba = meta[ta].bounds;
                        let start_b = if a == b { ia + 1 } else { sb };
                        for ib in start_b..eb {
                            let tb = self.order[ib];
                            if !ba.overlaps(meta[tb].bounds) {
                                continue;
                            }
                            let (first, second) = if ta < tb { (ta, tb) } else { (tb, ta) };
                            if visit(first, second) {
                                return;
                            }
                        }
                    }
                }
                (BvhNodeKind::Branch { left, right }, _) if a == b => {
                    stack.push((right, right));
                    stack.push((left, right));
                    stack.push((left, left));
                }
                (BvhNodeKind::Branch { left, right }, _) => {
                    stack.push((right, b));
                    stack.push((left, b));
                }
                (_, BvhNodeKind::Branch { left, right }) => {
                    stack.push((a, right));
                    stack.push((a, left));
                }
            }
        }
    }
}

fn build_bvh_rec(
    meta: &[TriMeta],
    centers: &[[f64; 3]],
    order: &mut [usize],
    nodes: &mut Vec<BvhNode>,
    start: usize,
    end: usize,
) -> usize {
    if end - start <= 4 {
        order[start..end].sort_unstable();
        let mut bounds = meta[order[start]].bounds;
        for &idx in &order[start + 1..end] {
            bounds = bounds.merge(meta[idx].bounds);
        }
        let min_tri_idx = order[start];
        let node = nodes.len();
        nodes.push(BvhNode {
            bounds,
            min_tri_idx,
            kind: BvhNodeKind::Leaf { start, end },
        });
        return node;
    }
    let mut c_lo = centers[order[start]];
    let mut c_hi = c_lo;
    for &idx in &order[start + 1..end] {
        let c = centers[idx];
        for k in 0..3 {
            c_lo[k] = c_lo[k].min(c[k]);
            c_hi[k] = c_hi[k].max(c[k]);
        }
    }
    let axis = (0..3)
        .max_by(|&a, &b| {
            (c_hi[a] - c_lo[a])
                .total_cmp(&(c_hi[b] - c_lo[b]))
                .then_with(|| b.cmp(&a))
        })
        .unwrap();
    let mid_offset = (end - start) / 2;
    order[start..end].select_nth_unstable_by(mid_offset, |&a, &b| {
        centers[a][axis]
            .total_cmp(&centers[b][axis])
            .then_with(|| a.cmp(&b))
    });
    let mid = start + mid_offset;
    let node = nodes.len();
    nodes.push(BvhNode {
        bounds: Aabb {
            lo: [0.0; 3],
            hi: [0.0; 3],
        },
        min_tri_idx: 0,
        kind: BvhNodeKind::Leaf { start, end },
    });
    let left = build_bvh_rec(meta, centers, order, nodes, start, mid);
    let right = build_bvh_rec(meta, centers, order, nodes, mid, end);
    let bounds = nodes[left].bounds.merge(nodes[right].bounds);
    let min_tri_idx = nodes[left].min_tri_idx.min(nodes[right].min_tri_idx);
    nodes[node] = BvhNode {
        bounds,
        min_tri_idx,
        kind: BvhNodeKind::Branch { left, right },
    };
    node
}

struct PairStack {
    inline: [(usize, usize); 64],
    inline_len: usize,
    overflow: Vec<(usize, usize)>,
}
impl PairStack {
    #[inline]
    fn new(initial: (usize, usize)) -> Self {
        let mut inline = [(0usize, 0usize); 64];
        inline[0] = initial;
        Self {
            inline,
            inline_len: 1,
            overflow: Vec::new(),
        }
    }
    #[inline]
    fn push(&mut self, item: (usize, usize)) {
        if self.inline_len < self.inline.len() {
            self.inline[self.inline_len] = item;
            self.inline_len += 1;
        } else {
            self.overflow.push(item);
        }
    }
    #[inline]
    fn pop(&mut self) -> Option<(usize, usize)> {
        if let Some(item) = self.overflow.pop() {
            Some(item)
        } else if self.inline_len > 0 {
            self.inline_len -= 1;
            Some(self.inline[self.inline_len])
        } else {
            None
        }
    }
}

struct NodeStack {
    inline: [usize; 64],
    inline_len: usize,
    overflow: Vec<usize>,
}
impl NodeStack {
    #[inline]
    fn new(root: usize) -> Self {
        let mut inline = [0usize; 64];
        inline[0] = root;
        Self {
            inline,
            inline_len: 1,
            overflow: Vec::new(),
        }
    }
    #[inline]
    fn push(&mut self, item: usize) {
        if self.inline_len < self.inline.len() {
            self.inline[self.inline_len] = item;
            self.inline_len += 1;
        } else {
            self.overflow.push(item);
        }
    }
    #[inline]
    fn pop(&mut self) -> Option<usize> {
        if let Some(item) = self.overflow.pop() {
            Some(item)
        } else if self.inline_len > 0 {
            self.inline_len -= 1;
            Some(self.inline[self.inline_len])
        } else {
            None
        }
    }
}

// ============================================================================
// Certified f64 separation filters for exact binary64 triangle contact pruning
// ============================================================================

#[inline]
fn certified_dot_sign(normal: [f64; 3], magnitude: [f64; 3], offset: [f64; 3]) -> Option<bool> {
    let orientation = dot64(normal, offset);
    let bound = 64.0 * f64::EPSILON * dot64(magnitude, offset.map(f64::abs));
    (orientation.abs() > bound).then_some(orientation.is_sign_positive())
}

#[inline]
fn projected_orientation(u: [f64; 3], v: [f64; 3], axis: usize) -> Option<bool> {
    let x = (axis + 1) % 3;
    let y = (axis + 2) % 3;
    let p = u[x] * v[y];
    let q = u[y] * v[x];
    let area = p - q;
    (area.abs() > 16.0 * f64::EPSILON * (p.abs() + q.abs())).then_some(area.is_sign_positive())
}

#[inline]
fn tri_projected_orientation(meta: &TriMeta, axis: usize) -> Option<bool> {
    let area = meta.normal[axis];
    (area.abs() > 16.0 * f64::EPSILON * meta.normal_mag[axis]).then_some(area.is_sign_positive())
}

fn shared_identity_masks(
    a: &[[f64; 3]; 3],
    b: &[[f64; 3]; 3],
    av: &[VertexId; 3],
    bv: &[VertexId; 3],
) -> Option<([bool; 3], [bool; 3])> {
    if [av, bv]
        .iter()
        .any(|ids| (0..3).any(|i| ids[i + 1..].contains(&ids[i])))
    {
        return None;
    }
    let mut a_shared = [false; 3];
    let mut b_shared = [false; 3];
    for (i, shared) in a_shared.iter_mut().enumerate() {
        for (j, other_shared) in b_shared.iter_mut().enumerate() {
            if av[i] == bv[j] {
                if a[i] != b[j] {
                    return None;
                }
                *shared = true;
                *other_shared = true;
            }
        }
    }
    (a_shared.iter().filter(|&&shared| shared).count() < 3).then_some((a_shared, b_shared))
}

fn touching_shared_simplex(
    a: &[[f64; 3]; 3],
    ma: &TriMeta,
    b: &[[f64; 3]; 3],
    mb: &TriMeta,
    a_shared: [bool; 3],
    b_shared: [bool; 3],
) -> bool {
    let extreme_is_shared = |t: &[[f64; 3]; 3], shared: [bool; 3], axis: usize, value: f64| {
        (0..3).all(|k| t[k][axis] != value || shared[k])
    };
    (0..3).any(|axis| {
        [
            (ma.bounds.hi[axis], mb.bounds.lo[axis]),
            (ma.bounds.lo[axis], mb.bounds.hi[axis]),
        ]
        .into_iter()
        .any(|(x, y)| {
            x == y
                && (extreme_is_shared(a, a_shared, axis, x)
                    || extreme_is_shared(b, b_shared, axis, y))
        })
    })
}

fn separated_across_shared_edge(
    a: &[[f64; 3]; 3],
    b: &[[f64; 3]; 3],
    a_shared: [bool; 3],
    b_shared: [bool; 3],
) -> bool {
    if a_shared.iter().filter(|&&s| s).count() != 2 {
        return false;
    }
    let Some(i) = a_shared.iter().position(|&s| !s) else {
        return false;
    };
    let Some(j) = b_shared.iter().position(|&s| !s) else {
        return false;
    };
    let start = a[(i + 1) % 3];
    let edge = sub64(a[(i + 2) % 3], start);
    let u = sub64(a[i], start);
    let v = sub64(b[j], start);
    (0..3).any(|axis| {
        matches!(
            (projected_orientation(edge, u, axis), projected_orientation(edge, v, axis)),
            (Some(left), Some(right)) if left != right
        )
    })
}

fn supported_by_plane(
    face: &[[f64; 3]; 3],
    face_meta: &TriMeta,
    other: &[[f64; 3]; 3],
    shared: [bool; 3],
) -> bool {
    let mut side = None;
    for (k, &on_plane) in shared.iter().enumerate() {
        if on_plane {
            continue;
        }
        let offset = sub64(other[k], face[0]);
        let orientation = dot64(face_meta.normal, offset);
        let bound = 64.0 * f64::EPSILON * dot64(face_meta.normal_mag, offset.map(f64::abs));
        if orientation.abs() <= bound || side.is_some_and(|s| s != orientation.is_sign_positive()) {
            return false;
        }
        side = Some(orientation.is_sign_positive());
    }
    side.is_some()
}

fn separated_projected_on_axis(
    a: &[[f64; 3]; 3],
    ma: &TriMeta,
    av: &[VertexId; 3],
    b: &[[f64; 3]; 3],
    mb: &TriMeta,
    bv: &[VertexId; 3],
    axis: usize,
) -> bool {
    let (Some(a_inside), Some(b_inside)) = (
        tri_projected_orientation(ma, axis),
        tri_projected_orientation(mb, axis),
    ) else {
        return false;
    };
    for (face, face_ids, other, other_ids, inside) in
        [(a, av, b, bv, a_inside), (b, bv, a, av, b_inside)]
    {
        for i in 0..3 {
            let j = (i + 1) % 3;
            let start = face[i];
            let edge = sub64(face[j], start);
            if (0..3).all(|k| {
                other_ids[k] == face_ids[i]
                    || other_ids[k] == face_ids[j]
                    || projected_orientation(edge, sub64(other[k], start), axis) == Some(!inside)
            }) {
                return true;
            }
        }
    }
    false
}

fn separated_projected_triangles(
    a: &[[f64; 3]; 3],
    ma: &TriMeta,
    av: &[VertexId; 3],
    b: &[[f64; 3]; 3],
    mb: &TriMeta,
    bv: &[VertexId; 3],
) -> bool {
    let axis_a = ma.dom_axis as usize;
    if separated_projected_on_axis(a, ma, av, b, mb, bv, axis_a) {
        return true;
    }
    let axis_b = mb.dom_axis as usize;
    axis_b != axis_a && separated_projected_on_axis(a, ma, av, b, mb, bv, axis_b)
}

fn separated_shared_vertex_2d(
    a: &[[f64; 3]; 3],
    ma: &TriMeta,
    b: &[[f64; 3]; 3],
    mb: &TriMeta,
    a_shared: [bool; 3],
    b_shared: [bool; 3],
) -> bool {
    if a_shared.iter().filter(|&&s| s).count() != 1 {
        return false;
    }
    let ai = a_shared.iter().position(|&s| s).unwrap();
    let bj = b_shared.iter().position(|&s| s).unwrap();
    let origin = a[ai];
    let a1 = a[(ai + 1) % 3];
    let a2 = a[(ai + 2) % 3];
    let b1 = b[(bj + 1) % 3];
    let b2 = b[(bj + 2) % 3];
    let ea1 = sub64(a1, origin);
    let ea2 = sub64(a2, origin);
    let eb1 = sub64(b1, origin);
    let eb2 = sub64(b2, origin);
    let dirs = [sub64(a2, a1), sub64(b2, b1)];
    let check_axis = |axis: usize| {
        dirs.iter().any(|&dir| {
            let Some(sa) = projected_orientation(dir, ea1, axis) else {
                return false;
            };
            projected_orientation(dir, ea2, axis) == Some(sa)
                && projected_orientation(dir, eb1, axis) == Some(!sa)
                && projected_orientation(dir, eb2, axis) == Some(!sa)
        })
    };
    let axis_a = ma.dom_axis as usize;
    check_axis(axis_a) || (mb.dom_axis as usize != axis_a && check_axis(mb.dom_axis as usize))
}

fn separated_by_edge_cross_edge(
    a: &[[f64; 3]; 3],
    b: &[[f64; 3]; 3],
    a_shared: [bool; 3],
    b_shared: [bool; 3],
) -> bool {
    let shared_count = a_shared.iter().filter(|&&s| s).count();
    if shared_count > 1 {
        return false;
    }
    if shared_count == 1 {
        let ai = a_shared.iter().position(|&s| s).unwrap();
        let bj = b_shared.iter().position(|&s| s).unwrap();
        let origin = a[ai];
        let a1 = (ai + 1) % 3;
        let a2 = (ai + 2) % 3;
        let b1 = (bj + 1) % 3;
        let b2 = (bj + 2) % 3;
        let ea = [sub64(a[a1], origin), sub64(a[a2], origin)];
        let eb = [sub64(b[b1], origin), sub64(b[b2], origin)];
        for ia in 0..2 {
            for jb in 0..2 {
                let (n, mag) = cross_with_mag(ea[ia], eb[jb]);
                if let (Some(sa), Some(sb)) = (
                    certified_dot_sign(n, mag, ea[1 - ia]),
                    certified_dot_sign(n, mag, eb[1 - jb]),
                ) && sa != sb
                {
                    return true;
                }
            }
        }
        let eb_opp = sub64(b[b2], b[b1]);
        for ia in 0..2 {
            let (n, mag) = cross_with_mag(ea[ia], eb_opp);
            if let (Some(sa), Some(sb)) = (
                certified_dot_sign(n, mag, ea[1 - ia]),
                certified_dot_sign(n, mag, eb[0]),
            ) && sa != sb
            {
                return true;
            }
        }
        let ea_opp = sub64(a[a2], a[a1]);
        for jb in 0..2 {
            let (n, mag) = cross_with_mag(ea_opp, eb[jb]);
            if let (Some(sa), Some(sb)) = (
                certified_dot_sign(n, mag, ea[0]),
                certified_dot_sign(n, mag, eb[1 - jb]),
            ) && sa != sb
            {
                return true;
            }
        }
        false
    } else {
        let edges_a = [sub64(a[1], a[0]), sub64(a[2], a[1]), sub64(a[0], a[2])];
        let edges_b = [sub64(b[1], b[0]), sub64(b[2], b[1]), sub64(b[0], b[2])];
        for (i, &ea) in edges_a.iter().enumerate() {
            let oa = a[i];
            let a_opp = sub64(a[(i + 2) % 3], oa);
            for (j, &eb) in edges_b.iter().enumerate() {
                let (n, mag) = cross_with_mag(ea, eb);
                if let Some(sa) = certified_dot_sign(n, mag, a_opp)
                    && certified_dot_sign(n, mag, sub64(b[j], oa)) == Some(!sa)
                    && certified_dot_sign(n, mag, sub64(b[(j + 2) % 3], oa)) == Some(!sa)
                {
                    return true;
                }
                let ob = b[j];
                if let Some(sb) = certified_dot_sign(n, mag, sub64(b[(j + 2) % 3], ob))
                    && certified_dot_sign(n, mag, sub64(oa, ob)) == Some(!sb)
                    && certified_dot_sign(n, mag, sub64(a[(i + 2) % 3], ob)) == Some(!sb)
                {
                    return true;
                }
            }
        }
        false
    }
}

/// Certified binary64 non-contact filter (assumes both triangles are already certified nondegenerate
/// and in `projection_domain64`).
fn certified_separated(
    a: &[[f64; 3]; 3],
    ma: &TriMeta,
    av: &[VertexId; 3],
    b: &[[f64; 3]; 3],
    mb: &TriMeta,
    bv: &[VertexId; 3],
    masks: ([bool; 3], [bool; 3]),
) -> bool {
    if !ma.in_proj_domain || !mb.in_proj_domain {
        return false;
    }
    let (left, right) = masks;
    touching_shared_simplex(a, ma, b, mb, left, right)
        || separated_across_shared_edge(a, b, left, right)
        || supported_by_plane(a, ma, b, right)
        || supported_by_plane(b, mb, a, left)
        || separated_projected_triangles(a, ma, av, b, mb, bv)
        || separated_shared_vertex_2d(a, ma, b, mb, left, right)
        || separated_by_edge_cross_edge(a, b, left, right)
}

// ============================================================================
// Certified f64 triangle-triangle distance lower bound (Cauchy-Schwarz slabs)
// ============================================================================

#[inline]
fn slab_lower_bound(a: &[[f64; 3]; 3], b: &[[f64; 3]; 3], n: [f64; 3]) -> f64 {
    let o = a[0];
    let mut a_min = 0.0_f64;
    let mut a_max = 0.0_f64;
    for p in &a[1..] {
        let d = sub64(*p, o);
        let p0 = n[0] * d[0];
        let p1 = n[1] * d[1];
        let p2 = n[2] * d[2];
        let val = (p0 + p1) + p2;
        let mag = p0.abs() + p1.abs() + p2.abs();
        if !val.is_finite() || !mag.is_finite() {
            return 0.0;
        }
        let err = 16.0 * f64::EPSILON * mag + 8.0 * f64::MIN_POSITIVE;
        a_min = a_min.min(val - err);
        a_max = a_max.max(val + err);
    }
    let mut b_min = f64::INFINITY;
    let mut b_max = f64::NEG_INFINITY;
    for q in b {
        let d = sub64(*q, o);
        let p0 = n[0] * d[0];
        let p1 = n[1] * d[1];
        let p2 = n[2] * d[2];
        let val = (p0 + p1) + p2;
        let mag = p0.abs() + p1.abs() + p2.abs();
        if !val.is_finite() || !mag.is_finite() {
            return 0.0;
        }
        let err = 16.0 * f64::EPSILON * mag + 8.0 * f64::MIN_POSITIVE;
        b_min = b_min.min(val - err);
        b_max = b_max.max(val + err);
    }
    let gap_ab = a_min - b_max;
    let gap_ba = b_min - a_max;
    let (raw_gap, gap_mag) = if gap_ab >= gap_ba {
        (gap_ab, a_min.abs() + b_max.abs())
    } else {
        (gap_ba, b_min.abs() + a_max.abs())
    };
    if !raw_gap.is_finite() || raw_gap <= 0.0 {
        return 0.0;
    }
    let gap_lb = raw_gap - 2.0 * f64::EPSILON * gap_mag - 4.0 * f64::MIN_POSITIVE;
    if !gap_lb.is_finite() || gap_lb <= 0.0 {
        return 0.0;
    }
    let n2 = n[0] * n[0] + n[1] * n[1] + n[2] * n[2];
    let norm_ub = n2.sqrt() * (1.0 + 16.0 * f64::EPSILON);
    if !norm_ub.is_finite() || norm_ub <= 0.0 {
        return 0.0;
    }
    let lb = (gap_lb / norm_ub) * (1.0 - 8.0 * f64::EPSILON);
    if lb.is_finite() && lb > 0.0 { lb } else { 0.0 }
}

fn certified_tri_dist_lb(
    a: &[[f64; 3]; 3],
    ma: &TriMeta,
    b: &[[f64; 3]; 3],
    mb: &TriMeta,
    best: f64,
) -> f64 {
    let mut lb = 0.0_f64;
    if let Some(n) = ma.unit_normal {
        lb = lb.max(slab_lower_bound(a, b, n));
        if lb > best {
            return lb;
        }
    }
    if let Some(n) = mb.unit_normal {
        lb = lb.max(slab_lower_bound(a, b, n));
        if lb > best {
            return lb;
        }
    }
    if let Some(n) = scale_dir_unit_box(sub64(ma.centroid, mb.centroid)) {
        lb = lb.max(slab_lower_bound(a, b, n));
        if lb > best {
            return lb;
        }
    }
    if best.is_finite() {
        let mut best_sq = f64::INFINITY;
        let mut best_dir = [0.0_f64; 3];
        for p in a {
            let (q, _) = spatial::nearest_triangle(*b, *p);
            let d = sub64(*p, q);
            let sq = dot64(d, d);
            if sq < best_sq {
                best_sq = sq;
                best_dir = d;
            }
        }
        for q in b {
            let (p, _) = spatial::nearest_triangle(*a, *q);
            let d = sub64(p, *q);
            let sq = dot64(d, d);
            if sq < best_sq {
                best_sq = sq;
                best_dir = d;
            }
        }
        if let Some(n) = scale_dir_unit_box(best_dir) {
            lb = lb.max(slab_lower_bound(a, b, n));
        }
    }
    lb
}

// ============================================================================
// Exact i128 fast path for triangle-triangle distance (bit-exact with spatial::*)
// ============================================================================

type I128Pt = [i128; 3];

#[inline]
fn isub128(a: I128Pt, b: I128Pt) -> Option<I128Pt> {
    Some([
        a[0].checked_sub(b[0])?,
        a[1].checked_sub(b[1])?,
        a[2].checked_sub(b[2])?,
    ])
}

#[inline]
fn idot128(a: I128Pt, b: I128Pt) -> Option<i128> {
    a[0].checked_mul(b[0])?
        .checked_add(a[1].checked_mul(b[1])?)?
        .checked_add(a[2].checked_mul(b[2])?)
}

#[inline]
fn icross128(a: I128Pt, b: I128Pt) -> Option<I128Pt> {
    Some([
        a[1].checked_mul(b[2])?
            .checked_sub(a[2].checked_mul(b[1])?)?,
        a[2].checked_mul(b[0])?
            .checked_sub(a[0].checked_mul(b[2])?)?,
        a[0].checked_mul(b[1])?
            .checked_sub(a[1].checked_mul(b[0])?)?,
    ])
}

/// Decompose finite nonzero `v` into `(odd_signed_mantissa, bit_exp)` such that
/// `v == odd_signed_mantissa * 2^bit_exp` exactly.
#[inline]
fn decompose_f64(v: f64) -> Option<(i64, i32)> {
    if v == 0.0 {
        return None;
    }
    let bits = v.to_bits();
    let raw_exp = ((bits >> 52) & 0x7ff) as i32;
    let frac = bits & 0x000f_ffff_ffff_ffff;
    let (sig, base_exp) = if raw_exp == 0 {
        (frac, -1074)
    } else {
        (frac | (1u64 << 52), raw_exp - 1075)
    };
    let tz = sig.trailing_zeros();
    let reduced = (sig >> tz) as i64;
    let signed = if (bits >> 63) != 0 { -reduced } else { reduced };
    Some((signed, base_exp + tz as i32))
}

/// Convert exact `(num / den) * 2^exp2` (`den > 0`) to `metric64`'s `Option<f64>` (`sqrt`).
/// Returns `None` if the computation should defer to `BigRational`.
#[inline]
fn metric64_u128_pow2(mut num: u128, mut den: u128, mut exp2: i32) -> Option<Option<f64>> {
    if num == 0 {
        return Some(Some(0.0));
    }
    let tz_n = num.trailing_zeros();
    let tz_d = den.trailing_zeros();
    num >>= tz_n;
    den >>= tz_d;
    exp2 = exp2.checked_add(tz_n as i32)?.checked_sub(tz_d as i32)?;

    const MAX_EXACT_INT: u128 = 1u128 << 53;
    if num <= MAX_EXACT_INT && den <= MAX_EXACT_INT && (-950..=950).contains(&exp2) {
        let ratio = (num as f64) / (den as f64);
        let scale = f64::from_bits(((exp2 + 1023) as u64) << 52);
        return Some(Some((ratio * scale).sqrt()));
    }

    let bn = 128 - num.leading_zeros() as i32;
    let bd = 128 - den.leading_zeros() as i32;
    let n_norm = num << (128 - bn);
    let d_norm = den << (128 - bd);
    let q_exp = (bn - bd) - i32::from(n_norm < d_norm);
    let mut e = q_exp.checked_add(exp2)?;

    if !(-1075..=1023).contains(&e) {
        return Some(None);
    }
    if !(-1020..=1020).contains(&e) {
        return None;
    }

    let s = 52 - q_exp;
    let (mut q, round_up) = if s >= 0 {
        let sh = s as u32;
        if sh > num.leading_zeros() {
            return None;
        }
        let scaled_n = num << sh;
        let q = (scaled_n / den) as u64;
        let rem = scaled_n % den;
        let half_diff = den - rem;
        let round_up = rem > half_diff || (rem == half_diff && (q & 1) == 1);
        (q, round_up)
    } else {
        let sh = (-s) as u32;
        if sh > den.leading_zeros() {
            return None;
        }
        let scaled_d = den << sh;
        let q = (num / scaled_d) as u64;
        let rem = num % scaled_d;
        let half_diff = scaled_d - rem;
        let round_up = rem > half_diff || (rem == half_diff && (q & 1) == 1);
        (q, round_up)
    };
    if round_up {
        q += 1;
        if q == (1u64 << 53) {
            q >>= 1;
            e += 1;
        }
    }
    let bits = (((e + 1023) as u64) << 52) | (q & 0x000f_ffff_ffff_ffff);
    Some(Some(f64::from_bits(bits).sqrt()))
}

#[inline]
fn ratio_lt_u128(a: (u128, u128), b: (u128, u128)) -> Option<bool> {
    Some(a.0.checked_mul(b.1)? < b.0.checked_mul(a.1)?)
}

#[inline]
fn point_segment_sq_i128(p: I128Pt, a: I128Pt, b: I128Pt) -> Option<(u128, u128)> {
    let e = isub128(b, a)?;
    let w = isub128(p, a)?;
    let denom = idot128(e, e)?;
    let proj = idot128(w, e)?;
    if proj <= 0 || denom == 0 {
        let ww = idot128(w, w)?;
        if ww < 0 {
            return None;
        }
        return Some((ww as u128, 1));
    }
    if proj >= denom {
        let wb = isub128(p, b)?;
        let ww = idot128(wb, wb)?;
        if ww < 0 {
            return None;
        }
        return Some((ww as u128, 1));
    }
    let ww = idot128(w, w)?;
    let num = ww
        .checked_mul(denom)?
        .checked_sub(proj.checked_mul(proj)?)?;
    if num < 0 || denom <= 0 {
        return None;
    }
    Some((num as u128, denom as u128))
}

fn point_triangle_distance_i128(
    t: &[I128Pt; 3],
    normal: I128Pt,
    norm2: i128,
    p: I128Pt,
    exp2: i32,
) -> Option<Option<f64>> {
    if norm2 <= 0 {
        return Some(None);
    }
    let mut projected_inside = true;
    for k in 0..3 {
        let edge = isub128(t[(k + 1) % 3], t[k])?;
        let rel = isub128(p, t[k])?;
        let side = idot128(icross128(edge, rel)?, normal)?;
        if side < 0 {
            projected_inside = false;
            break;
        }
    }
    let (num, den) = if projected_inside {
        let height = idot128(normal, isub128(p, t[0])?)?;
        let h2 = height.checked_mul(height)?;
        if h2 < 0 {
            return None;
        }
        (h2 as u128, norm2 as u128)
    } else {
        let mut best_r = point_segment_sq_i128(p, t[0], t[1])?;
        let r1 = point_segment_sq_i128(p, t[1], t[2])?;
        if ratio_lt_u128(r1, best_r)? {
            best_r = r1;
        }
        let r2 = point_segment_sq_i128(p, t[2], t[0])?;
        if ratio_lt_u128(r2, best_r)? {
            best_r = r2;
        }
        best_r
    };
    metric64_u128_pow2(num, den, exp2)
}

fn segment_distance_i128(
    a: I128Pt,
    b: I128Pt,
    c: I128Pt,
    d: I128Pt,
    exp2: i32,
) -> Option<(f64, bool)> {
    let u = isub128(b, a)?;
    let v = isub128(d, c)?;
    let w = isub128(a, c)?;
    let normal = icross128(u, v)?;
    let denom = idot128(normal, normal)?;
    if denom == 0 {
        return Some((f64::INFINITY, false));
    }
    let s = idot128(icross128(v, w)?, normal)?;
    let t = idot128(icross128(u, w)?, normal)?;
    if s < 0 || t < 0 || s > denom || t > denom {
        return Some((f64::INFINITY, false));
    }
    // Exact identity: stationary delta is parallel to normal = u x v, so
    // |delta|^2 / denom^2 == (w . normal)^2 / denom.
    let wn = idot128(w, normal)?;
    let num = wn.checked_mul(wn)?;
    if num < 0 || denom <= 0 {
        return None;
    }
    match metric64_u128_pow2(num as u128, denom as u128, exp2)? {
        Some(dist) => Some((dist, false)),
        None => Some((f64::INFINITY, true)),
    }
}

fn prepare_pair_i128(
    a: &[[f64; 3]; 3],
    b: &[[f64; 3]; 3],
) -> Option<([I128Pt; 3], [I128Pt; 3], i32)> {
    let mut min_exp = i32::MAX;
    for &v in a.iter().chain(b).flatten() {
        if let Some((_, e)) = decompose_f64(v) {
            min_exp = min_exp.min(e);
        }
    }
    if min_exp == i32::MAX {
        return Some(([[0; 3]; 3], [[0; 3]; 3], 0));
    }
    let scale_pt = |p: [f64; 3]| -> Option<I128Pt> {
        let mut out = [0i128; 3];
        for k in 0..3 {
            if let Some((m, e)) = decompose_f64(p[k]) {
                let shift = e.checked_sub(min_exp)?;
                if !(0..=70).contains(&shift) {
                    return None;
                }
                out[k] = (m as i128) << shift;
            }
        }
        Some(out)
    };
    let ta_raw = [scale_pt(a[0])?, scale_pt(a[1])?, scale_pt(a[2])?];
    let tb_raw = [scale_pt(b[0])?, scale_pt(b[1])?, scale_pt(b[2])?];
    let origin = ta_raw[0];
    let ta = [
        [0, 0, 0],
        isub128(ta_raw[1], origin)?,
        isub128(ta_raw[2], origin)?,
    ];
    let tb = [
        isub128(tb_raw[0], origin)?,
        isub128(tb_raw[1], origin)?,
        isub128(tb_raw[2], origin)?,
    ];
    let exp2 = min_exp.checked_mul(2)?;
    Some((ta, tb, exp2))
}

fn distance(a: [[f64; 3]; 3], b: [[f64; 3]; 3]) -> (f64, bool) {
    let mut best = f64::INFINITY;
    let mut fallback = false;
    if let Some((ta, tb, exp2)) = prepare_pair_i128(&a, &b) {
        let na = isub128(ta[1], ta[0])
            .and_then(|e1| isub128(ta[2], ta[0]).and_then(|e2| icross128(e1, e2)))
            .and_then(|n| idot128(n, n).map(|n2| (n, n2)));
        let nb = isub128(tb[1], tb[0])
            .and_then(|e1| isub128(tb[2], tb[0]).and_then(|e2| icross128(e1, e2)))
            .and_then(|n| idot128(n, n).map(|n2| (n, n2)));

        for k in 0..3 {
            let res = nb
                .and_then(|(n, n2)| point_triangle_distance_i128(&tb, n, n2, ta[k], exp2))
                .unwrap_or_else(|| spatial::point_triangle_distance64(b, a[k]));
            match res {
                Some(d) => best = best.min(d),
                None => fallback = true,
            }
        }
        for k in 0..3 {
            let res = na
                .and_then(|(n, n2)| point_triangle_distance_i128(&ta, n, n2, tb[k], exp2))
                .unwrap_or_else(|| spatial::point_triangle_distance64(a, b[k]));
            match res {
                Some(d) => best = best.min(d),
                None => fallback = true,
            }
        }
        for i in 0..3 {
            let ia1 = (i + 1) % 3;
            for j in 0..3 {
                let jb1 = (j + 1) % 3;
                let (d, ambiguous) = segment_distance_i128(ta[i], ta[ia1], tb[j], tb[jb1], exp2)
                    .unwrap_or_else(|| spatial::segment_distance64(a[i], a[ia1], b[j], b[jb1]));
                best = best.min(d);
                fallback |= ambiguous;
            }
        }
    } else {
        for (first, second) in [(a, b), (b, a)] {
            for p in first {
                match spatial::point_triangle_distance64(second, p) {
                    Some(d) => best = best.min(d),
                    None => fallback = true,
                }
            }
        }
        for i in 0..3 {
            for j in 0..3 {
                let (d, ambiguous) =
                    spatial::segment_distance64(a[i], a[(i + 1) % 3], b[j], b[(j + 1) % 3]);
                best = best.min(d);
                fallback |= ambiguous;
            }
        }
    }
    if !best.is_finite() {
        // Preserve a finite diagnostic upper estimate if scalar metric
        // conversion fails for every candidate; fallback forbids a pass.
        best = (0..3).fold(0_f64, |d, k| d.hypot(a[0][k] - b[0][k]));
        fallback = true;
    }
    (best, fallback)
}

// ============================================================================
// Exact BVH-accelerated containment parity check
// ============================================================================

#[derive(Clone, Copy, PartialEq, Eq)]
enum RayHit {
    Miss,
    Cross,
    Ambiguous,
}

#[inline]
fn ray_hits_aabb_conservative(p: [f64; 3], d: [f64; 3], bounds: Aabb) -> bool {
    // All components of d = [1, k, k*k + 1] are strictly positive (>= 1.0).
    if p[0] > bounds.hi[0] || p[1] > bounds.hi[1] || p[2] > bounds.hi[2] {
        return false;
    }
    let mut t_near = 0.0_f64;
    let mut t_far = f64::INFINITY;
    for m in 0..3 {
        let lo_diff = bounds.lo[m] - p[m];
        let hi_diff = bounds.hi[m] - p[m];
        if !lo_diff.is_finite() || !hi_diff.is_finite() {
            return true;
        }
        let t_lo_raw = lo_diff / d[m];
        let t_hi_raw = hi_diff / d[m];
        if !t_lo_raw.is_finite() || !t_hi_raw.is_finite() {
            return true;
        }
        let t_lo = if t_lo_raw > 0.0 {
            t_lo_raw * (1.0 - 64.0 * f64::EPSILON)
        } else {
            0.0
        };
        let t_hi = t_hi_raw * (1.0 + 64.0 * f64::EPSILON) + 8.0 * f64::MIN_POSITIVE;
        t_near = t_near.max(t_lo);
        t_far = t_far.min(t_hi);
        if t_near > t_far {
            return false;
        }
    }
    true
}

fn ray_triangle_i128(p: [f64; 3], d: I128Pt, tri: &[[f64; 3]; 3]) -> Option<RayHit> {
    let mut min_exp = i32::MAX;
    for &v in p.iter().chain(tri.iter().flatten()) {
        if let Some((_, e)) = decompose_f64(v) {
            min_exp = min_exp.min(e);
        }
    }
    if min_exp == i32::MAX {
        return Some(RayHit::Ambiguous);
    }
    let scale = |pt: [f64; 3]| -> Option<I128Pt> {
        let mut out = [0i128; 3];
        for k in 0..3 {
            if let Some((m, e)) = decompose_f64(pt[k]) {
                let shift = e.checked_sub(min_exp)?;
                if !(0..=70).contains(&shift) {
                    return None;
                }
                out[k] = (m as i128) << shift;
            }
        }
        Some(out)
    };
    let a = scale(tri[0])?;
    let b = scale(tri[1])?;
    let c = scale(tri[2])?;
    let orig = scale(p)?;
    let e1 = isub128(b, a)?;
    let e2 = isub128(c, a)?;
    let s = isub128(orig, a)?;
    let h = icross128(d, e2)?;
    let mut det = idot128(e1, h)?;
    if det == 0 {
        return if idot128(s, icross128(e1, e2)?)? == 0 {
            Some(RayHit::Ambiguous)
        } else {
            Some(RayHit::Miss)
        };
    }
    let q = icross128(s, e1)?;
    let mut u = idot128(s, h)?;
    let mut v = idot128(d, q)?;
    let mut t = idot128(e2, q)?;
    if det < 0 {
        det = det.checked_neg()?;
        u = u.checked_neg()?;
        v = v.checked_neg()?;
        t = t.checked_neg()?;
    }
    let uv = u.checked_add(v)?;
    if t < 0 || u < 0 || v < 0 || uv > det {
        return Some(RayHit::Miss);
    }
    if t == 0 || u == 0 || v == 0 || uv == det {
        return Some(RayHit::Ambiguous);
    }
    Some(RayHit::Cross)
}

fn ray_triangle_bigint(p: [f64; 3], k: i32, tri: &[[f64; 3]; 3]) -> RayHit {
    let shift = spatial::common_dyadic_shift64(p.iter().chain(tri.iter().flatten()));
    let to_big = |pt: [f64; 3]| pt.map(|v| spatial::scaled_dyadic64(v, shift));
    let sub_b = |x: &[BigInt; 3], y: &[BigInt; 3]| -> [BigInt; 3] {
        std::array::from_fn(|m| &x[m] - &y[m])
    };
    let dot_b = |x: &[BigInt; 3], y: &[BigInt; 3]| -> BigInt {
        (&x[0] * &y[0] + &x[1] * &y[1]) + &x[2] * &y[2]
    };
    let cross_b = |x: &[BigInt; 3], y: &[BigInt; 3]| -> [BigInt; 3] {
        [
            &x[1] * &y[2] - &x[2] * &y[1],
            &x[2] * &y[0] - &x[0] * &y[2],
            &x[0] * &y[1] - &x[1] * &y[0],
        ]
    };
    let a = to_big(tri[0]);
    let b = to_big(tri[1]);
    let c = to_big(tri[2]);
    let orig = to_big(p);
    let d = [BigInt::from(1), BigInt::from(k), BigInt::from(k * k + 1)];
    let e1 = sub_b(&b, &a);
    let e2 = sub_b(&c, &a);
    let s = sub_b(&orig, &a);
    let h = cross_b(&d, &e2);
    let mut det = dot_b(&e1, &h);
    if det.is_zero() {
        return if dot_b(&s, &cross_b(&e1, &e2)).is_zero() {
            RayHit::Ambiguous
        } else {
            RayHit::Miss
        };
    }
    let q = cross_b(&s, &e1);
    let mut u = dot_b(&s, &h);
    let mut v = dot_b(&d, &q);
    let mut t = dot_b(&e2, &q);
    if det.is_negative() {
        det = -det;
        u = -u;
        v = -v;
        t = -t;
    }
    let uv = &u + &v;
    if t.is_negative() || u.is_negative() || v.is_negative() || uv > det {
        return RayHit::Miss;
    }
    if t.is_zero() || u.is_zero() || v.is_zero() || uv == det {
        return RayHit::Ambiguous;
    }
    RayHit::Cross
}

fn point_inside_bvh(p: [f64; 3], b: &Surface, work: &mut usize, limit: usize) -> Option<bool> {
    let Some(root) = b.bvh.root else {
        return Some(false);
    };
    for k in 1..=16i32 {
        let d_f64 = [1.0, k as f64, (k * k + 1) as f64];
        let d_i128 = [1i128, k as i128, (k * k + 1) as i128];
        let mut crossings = 0usize;
        let mut ambiguous = false;
        let mut stack = NodeStack::new(root);
        while let Some(node_idx) = stack.pop() {
            let node = b.bvh.nodes[node_idx];
            if !ray_hits_aabb_conservative(p, d_f64, node.bounds) {
                continue;
            }
            match node.kind {
                BvhNodeKind::Leaf { start, end } => {
                    for &tri_idx in &b.bvh.order[start..end] {
                        if !ray_hits_aabb_conservative(p, d_f64, b.meta[tri_idx].bounds) {
                            continue;
                        }
                        if *work >= limit {
                            return None;
                        }
                        *work += 1;
                        let hit = ray_triangle_i128(p, d_i128, &b.triangles[tri_idx])
                            .unwrap_or_else(|| ray_triangle_bigint(p, k, &b.triangles[tri_idx]));
                        match hit {
                            RayHit::Miss => {}
                            RayHit::Cross => crossings += 1,
                            RayHit::Ambiguous => {
                                ambiguous = true;
                                break;
                            }
                        }
                    }
                    if ambiguous {
                        break;
                    }
                }
                BvhNodeKind::Branch { left, right } => {
                    stack.push(right);
                    stack.push(left);
                }
            }
        }
        if !ambiguous {
            return Some(crossings % 2 == 1);
        }
    }
    None
}

#[inline]
fn canonical_point_bits(p: [f64; 3]) -> [u64; 3] {
    p.map(|v| if v == 0.0 { 0u64 } else { v.to_bits() })
}

fn any_inside(a: &Surface, b: &Surface, work: &mut usize, limit: usize) -> Option<bool> {
    if !b.solid {
        return None;
    }
    // Partition `a` into vertex-connected components. Since contact is already known to be
    // empty, every path-connected component of `a` is entirely inside or entirely outside
    // the certified closed solid `b`.
    let mut point_to_id: BTreeMap<[u64; 3], usize> = BTreeMap::new();
    let mut id_to_point: Vec<[f64; 3]> = Vec::new();
    let mut tri_verts: Vec<[usize; 3]> = Vec::with_capacity(a.triangles.len());
    for tri in &a.triangles {
        let mut ids = [0usize; 3];
        for (slot, &pt) in ids.iter_mut().zip(tri) {
            let key = canonical_point_bits(pt);
            let id = *point_to_id.entry(key).or_insert_with(|| {
                let next = id_to_point.len();
                id_to_point.push(pt);
                next
            });
            *slot = id;
        }
        tri_verts.push(ids);
    }
    let mut parent: Vec<usize> = (0..id_to_point.len()).collect();
    let find = |parent: &mut [usize], mut x: usize| -> usize {
        while parent[x] != x {
            parent[x] = parent[parent[x]];
            x = parent[x];
        }
        x
    };
    for [v0, v1, v2] in tri_verts {
        let r0 = find(&mut parent, v0);
        let r1 = find(&mut parent, v1);
        if r0 != r1 {
            let (lo, hi) = if r0 < r1 { (r0, r1) } else { (r1, r0) };
            parent[hi] = lo;
        }
        let r0 = find(&mut parent, v0);
        let r2 = find(&mut parent, v2);
        if r0 != r2 {
            let (lo, hi) = if r0 < r2 { (r0, r2) } else { (r2, r0) };
            parent[hi] = lo;
        }
    }
    // Track per-component: (has_vertex_outside_b_bounds, deterministic_rep_point).
    let mut components: BTreeMap<usize, (bool, [u64; 3])> = BTreeMap::new();
    for (id, &pt) in id_to_point.iter().enumerate() {
        let root = find(&mut parent, id);
        let outside_box = !b.root_bounds.contains_point(pt);
        let bits = canonical_point_bits(pt);
        components
            .entry(root)
            .and_modify(|(out, rep)| {
                *out |= outside_box;
                if bits < *rep {
                    *rep = bits;
                }
            })
            .or_insert((outside_box, bits));
    }
    for (_, (outside_box, rep_bits)) in components {
        if outside_box {
            // A point outside b's bounding box is strictly outside b, certifying
            // the entire non-contacting connected component is outside b.
            continue;
        }
        match point_inside_bvh(rep_bits.map(f64::from_bits), b, work, limit) {
            Some(true) => return Some(true),
            Some(false) => {}
            None => return None,
        }
    }
    Some(false)
}

// ============================================================================
// Surface representation and dual-BVH pairwise clearance evaluation
// ============================================================================

struct Surface {
    triangles: Vec<[[f64; 3]; 3]>,
    meta: Vec<TriMeta>,
    faces: Vec<FaceId>,
    root_bounds: Aabb,
    max_abs: f64,
    bvh: Bvh,
    solid: bool,
}

const DISJOINT_IDS_A: [VertexId; 3] = [VertexId(0), VertexId(1), VertexId(2)];
const DISJOINT_IDS_B: [VertexId; 3] = [VertexId(3), VertexId(4), VertexId(5)];

fn find_lex_smallest_contact(
    a: &Surface,
    b: &Surface,
) -> Option<([usize; 2], spatial::IntersectionKind)> {
    if !a.root_bounds.overlaps(b.root_bounds) {
        return None;
    }
    let (Some(root_a), Some(root_b)) = (a.bvh.root, b.bvh.root) else {
        return None;
    };
    let na = a.bvh.nodes[root_a];
    let nb = b.bvh.nodes[root_b];
    let mut heap: BinaryHeap<Reverse<(usize, usize, usize, usize)>> = BinaryHeap::new();
    heap.push(Reverse((na.min_tri_idx, nb.min_tri_idx, root_a, root_b)));

    let mut best: Option<([usize; 2], spatial::IntersectionKind)> = None;
    while let Some(Reverse((min_i, min_j, idx_a, idx_b))) = heap.pop() {
        if let Some((bw, _)) = best
            && (min_i, min_j) >= (bw[0], bw[1])
        {
            break;
        }
        let na = a.bvh.nodes[idx_a];
        let nb = b.bvh.nodes[idx_b];
        match (na.kind, nb.kind) {
            (
                BvhNodeKind::Leaf { start: sa, end: ea },
                BvhNodeKind::Leaf { start: sb, end: eb },
            ) => {
                for &i in &a.bvh.order[sa..ea] {
                    if let Some((bw, _)) = best
                        && i > bw[0]
                    {
                        break;
                    }
                    let ma = &a.meta[i];
                    let ta = &a.triangles[i];
                    for &j in &b.bvh.order[sb..eb] {
                        if let Some((bw, _)) = best
                            && (i, j) >= (bw[0], bw[1])
                        {
                            break;
                        }
                        let mb = &b.meta[j];
                        if !ma.bounds.overlaps(mb.bounds) {
                            continue;
                        }
                        let tb = &b.triangles[j];
                        if certified_separated(
                            ta,
                            ma,
                            &DISJOINT_IDS_A,
                            tb,
                            mb,
                            &DISJOINT_IDS_B,
                            ([false; 3], [false; 3]),
                        ) {
                            continue;
                        }
                        if let Some(kind) = spatial::contact64(*ta, *tb) {
                            best = Some(([i, j], kind));
                            break;
                        }
                    }
                }
            }
            (BvhNodeKind::Branch { left, right }, BvhNodeKind::Leaf { .. }) => {
                for child in [left, right] {
                    let cn = a.bvh.nodes[child];
                    if cn.bounds.overlaps(nb.bounds)
                        && best
                            .is_none_or(|(bw, _)| (cn.min_tri_idx, nb.min_tri_idx) < (bw[0], bw[1]))
                    {
                        heap.push(Reverse((cn.min_tri_idx, nb.min_tri_idx, child, idx_b)));
                    }
                }
            }
            (BvhNodeKind::Leaf { .. }, BvhNodeKind::Branch { left, right }) => {
                for child in [left, right] {
                    let cn = b.bvh.nodes[child];
                    if na.bounds.overlaps(cn.bounds)
                        && best
                            .is_none_or(|(bw, _)| (na.min_tri_idx, cn.min_tri_idx) < (bw[0], bw[1]))
                    {
                        heap.push(Reverse((na.min_tri_idx, cn.min_tri_idx, idx_a, child)));
                    }
                }
            }
            (
                BvhNodeKind::Branch {
                    left: la,
                    right: ra,
                },
                BvhNodeKind::Branch {
                    left: lb,
                    right: rb,
                },
            ) => {
                if na.bounds.max_extent() >= nb.bounds.max_extent() {
                    for child in [la, ra] {
                        let cn = a.bvh.nodes[child];
                        if cn.bounds.overlaps(nb.bounds)
                            && best.is_none_or(|(bw, _)| {
                                (cn.min_tri_idx, nb.min_tri_idx) < (bw[0], bw[1])
                            })
                        {
                            heap.push(Reverse((cn.min_tri_idx, nb.min_tri_idx, child, idx_b)));
                        }
                    }
                } else {
                    for child in [lb, rb] {
                        let cn = b.bvh.nodes[child];
                        if na.bounds.overlaps(cn.bounds)
                            && best.is_none_or(|(bw, _)| {
                                (na.min_tri_idx, cn.min_tri_idx) < (bw[0], bw[1])
                            })
                        {
                            heap.push(Reverse((na.min_tri_idx, cn.min_tri_idx, idx_a, child)));
                        }
                    }
                }
            }
        }
    }
    best
}

#[inline]
fn norm_nonneg_bits(v: f64) -> u64 {
    if v == 0.0 { 0 } else { v.to_bits() }
}

#[inline]
fn can_prune_distance(
    lb: f64,
    ub: f64,
    min_i: usize,
    min_j: usize,
    best: f64,
    witness: [usize; 2],
) -> bool {
    if !best.is_finite() {
        return false;
    }
    let fallback_impossible = lb >= 1e-140 && ub <= 1e140;
    if lb > best && (fallback_impossible || lb > best * (1.0 + 1e-9) + 1e-12) {
        return true;
    }
    lb == best && fallback_impossible && (min_i, min_j) >= (witness[0], witness[1])
}

fn find_min_distance(a: &Surface, b: &Surface) -> (f64, [usize; 2], bool) {
    let (Some(root_a), Some(root_b)) = (a.bvh.root, b.bvh.root) else {
        return (f64::INFINITY, [0, 0], false);
    };
    let global_ub = a.root_bounds.distance_ub(b.root_bounds);
    let na = a.bvh.nodes[root_a];
    let nb = b.bvh.nodes[root_b];
    let root_lb = na.bounds.exact_distance_lb(nb.bounds);

    type DistHeapKey = (u64, usize, usize, usize, usize);
    let mut heap: BinaryHeap<Reverse<DistHeapKey>> = BinaryHeap::new();
    heap.push(Reverse((
        norm_nonneg_bits(root_lb),
        na.min_tri_idx,
        nb.min_tri_idx,
        root_a,
        root_b,
    )));

    let mut best = f64::INFINITY;
    let mut witness = [0usize, 0usize];
    let mut fallback = false;
    let mut leaf_pairs = [(0u64, 0.0_f64, 0usize, 0usize); 16];

    while let Some(Reverse((lb_bits, min_i, min_j, idx_a, idx_b))) = heap.pop() {
        let node_lb = f64::from_bits(lb_bits);
        if best.is_finite()
            && global_ub <= 1e140
            && node_lb >= 1e-140
            && (node_lb > best || (node_lb == best && (min_i, min_j) >= (witness[0], witness[1])))
        {
            break;
        }
        let na = a.bvh.nodes[idx_a];
        let nb = b.bvh.nodes[idx_b];
        let node_ub = if global_ub <= 1e140 {
            global_ub
        } else {
            na.bounds.distance_ub(nb.bounds)
        };
        if can_prune_distance(node_lb, node_ub, min_i, min_j, best, witness) {
            continue;
        }
        match (na.kind, nb.kind) {
            (
                BvhNodeKind::Leaf { start: sa, end: ea },
                BvhNodeKind::Leaf { start: sb, end: eb },
            ) => {
                let mut count = 0usize;
                for &i in &a.bvh.order[sa..ea] {
                    let ba = a.meta[i].bounds;
                    for &j in &b.bvh.order[sb..eb] {
                        let pair_lb = ba.exact_distance_lb(b.meta[j].bounds);
                        leaf_pairs[count] = (norm_nonneg_bits(pair_lb), pair_lb, i, j);
                        count += 1;
                    }
                }
                leaf_pairs[..count].sort_unstable_by_key(|&(bits, _, i, j)| (bits, i, j));
                for &(_, pair_lb, i, j) in &leaf_pairs[..count] {
                    let pair_ub = if node_ub <= 1e140 {
                        node_ub
                    } else {
                        a.meta[i].bounds.distance_ub(b.meta[j].bounds)
                    };
                    if can_prune_distance(pair_lb, pair_ub, i, j, best, witness) {
                        continue;
                    }
                    let ta = &a.triangles[i];
                    let tb = &b.triangles[j];
                    if best.is_finite() {
                        let tri_lb = certified_tri_dist_lb(ta, &a.meta[i], tb, &b.meta[j], best);
                        let eff_lb = pair_lb.max(tri_lb);
                        if can_prune_distance(eff_lb, pair_ub, i, j, best, witness) {
                            continue;
                        }
                    }
                    let (d, f) = distance(*ta, *tb);
                    fallback |= f;
                    if d < best || (d == best && best.is_finite() && [i, j] < witness) {
                        best = d;
                        witness = [i, j];
                    }
                }
            }
            (BvhNodeKind::Branch { left, right }, BvhNodeKind::Leaf { .. }) => {
                for child in [left, right] {
                    let cn = a.bvh.nodes[child];
                    let clb = cn.bounds.exact_distance_lb(nb.bounds);
                    let cub = if global_ub <= 1e140 {
                        global_ub
                    } else {
                        cn.bounds.distance_ub(nb.bounds)
                    };
                    if !can_prune_distance(clb, cub, cn.min_tri_idx, nb.min_tri_idx, best, witness)
                    {
                        heap.push(Reverse((
                            norm_nonneg_bits(clb),
                            cn.min_tri_idx,
                            nb.min_tri_idx,
                            child,
                            idx_b,
                        )));
                    }
                }
            }
            (BvhNodeKind::Leaf { .. }, BvhNodeKind::Branch { left, right }) => {
                for child in [left, right] {
                    let cn = b.bvh.nodes[child];
                    let clb = na.bounds.exact_distance_lb(cn.bounds);
                    let cub = if global_ub <= 1e140 {
                        global_ub
                    } else {
                        na.bounds.distance_ub(cn.bounds)
                    };
                    if !can_prune_distance(clb, cub, na.min_tri_idx, cn.min_tri_idx, best, witness)
                    {
                        heap.push(Reverse((
                            norm_nonneg_bits(clb),
                            na.min_tri_idx,
                            cn.min_tri_idx,
                            idx_a,
                            child,
                        )));
                    }
                }
            }
            (
                BvhNodeKind::Branch {
                    left: la,
                    right: ra,
                },
                BvhNodeKind::Branch {
                    left: lb,
                    right: rb,
                },
            ) => {
                if na.bounds.max_extent() >= nb.bounds.max_extent() {
                    for child in [la, ra] {
                        let cn = a.bvh.nodes[child];
                        let clb = cn.bounds.exact_distance_lb(nb.bounds);
                        let cub = if global_ub <= 1e140 {
                            global_ub
                        } else {
                            cn.bounds.distance_ub(nb.bounds)
                        };
                        if !can_prune_distance(
                            clb,
                            cub,
                            cn.min_tri_idx,
                            nb.min_tri_idx,
                            best,
                            witness,
                        ) {
                            heap.push(Reverse((
                                norm_nonneg_bits(clb),
                                cn.min_tri_idx,
                                nb.min_tri_idx,
                                child,
                                idx_b,
                            )));
                        }
                    }
                } else {
                    for child in [lb, rb] {
                        let cn = b.bvh.nodes[child];
                        let clb = na.bounds.exact_distance_lb(cn.bounds);
                        let cub = if global_ub <= 1e140 {
                            global_ub
                        } else {
                            na.bounds.distance_ub(cn.bounds)
                        };
                        if !can_prune_distance(
                            clb,
                            cub,
                            na.min_tri_idx,
                            cn.min_tri_idx,
                            best,
                            witness,
                        ) {
                            heap.push(Reverse((
                                norm_nonneg_bits(clb),
                                na.min_tri_idx,
                                cn.min_tri_idx,
                                idx_a,
                                child,
                            )));
                        }
                    }
                }
            }
        }
    }
    (best, witness, fallback)
}

struct PairEvalResult {
    report: PairReport,
    triangle_pairs_tested: usize,
    containment_tests: usize,
}

fn evaluate_pair(p: &Pair, a: &Surface, b: &Surface, containment_limit: usize) -> PairEvalResult {
    let triangle_pairs_tested = a.triangles.len() * b.triangles.len();
    let mut containment_tests = 0usize;

    let (best, witness, contact, fallback) =
        if let Some((w, kind)) = find_lex_smallest_contact(a, b) {
            (0.0, w, Some(kind), false)
        } else {
            let (d, w, f) = find_min_distance(a, b);
            (d, w, None, f)
        };

    let scale = a.max_abs.max(b.max_abs).max(best.max(p.minimum_clearance));
    let guard = scale.max(f64::MIN_POSITIVE) * (128.0 * f64::EPSILON);
    let disjoint = !a.root_bounds.overlaps(b.root_bounds);
    let (inside_ab, inside_ba) = if contact.is_some() {
        (None, None)
    } else if disjoint {
        (Some(false), Some(false))
    } else {
        (
            any_inside(a, b, &mut containment_tests, containment_limit),
            any_inside(b, a, &mut containment_tests, containment_limit),
        )
    };
    let classification = if contact.is_some() {
        Classification::SurfaceContact
    } else if inside_ab == Some(true) || inside_ba == Some(true) {
        Classification::Containment
    } else if inside_ab.is_none() || inside_ba.is_none() || fallback {
        Classification::Indeterminate
    } else {
        Classification::Separated
    };
    let pass = match classification {
        Classification::SurfaceContact | Classification::Containment => Some(false),
        Classification::Indeterminate => None,
        Classification::Separated => {
            if best - p.minimum_clearance > guard {
                Some(true)
            } else if p.minimum_clearance - best > guard {
                Some(false)
            } else {
                None
            }
        }
    };
    let diagnostic = match classification {
        Classification::SurfaceContact => "exact represented-triangle surface contact",
        Classification::Containment => "exact parity containment in a certified closed part",
        Classification::Indeterminate => {
            "open/unsupported solid interpretation, ray ambiguity, or distance conversion fallback"
        }
        Classification::Separated => {
            "approximate finite surface distance; threshold within comparison guard remains indeterminate"
        }
    }
    .into();

    PairEvalResult {
        report: PairReport {
            first: p.first.clone(),
            second: p.second.clone(),
            minimum_clearance: p.minimum_clearance,
            minimum_surface_distance: best,
            distance_approximate: true,
            comparison_guard: guard,
            classification,
            clearance_pass: pass,
            witnesses: [
                Witness {
                    instance: p.first.clone(),
                    face: a.faces[witness[0]],
                    triangle: witness[0],
                },
                Witness {
                    instance: p.second.clone(),
                    face: b.faces[witness[1]],
                    triangle: witness[1],
                },
            ],
            contact_kind: contact,
            first_inside_second: inside_ab,
            second_inside_first: inside_ba,
            diagnostic,
        },
        triangle_pairs_tested,
        containment_tests,
    }
}

struct PreparedPart {
    triangulation: Triangulation,
    solid: bool,
}

fn build_surface(
    instance: &assembly::ResolvedInstance,
    prepared: &PreparedPart,
) -> Result<Surface, ModelError> {
    let t = &prepared.triangulation;
    let is_identity_rot = instance.frame.rotation == IDENTITY;
    let mut is_exact_translation = is_identity_rot;
    let world_positions: Vec<[f64; 3]> = t
        .mesh
        .positions
        .iter()
        .map(|p| {
            std::array::from_fn(|k| {
                let tr = instance.frame.translation[k] as f64;
                let w = tr
                    + (0..3)
                        .map(|j| instance.frame.rotation[k][j] as f64 * p[j] as f64)
                        .sum::<f64>();
                if is_exact_translation && !exact_add_f64(tr, p[k] as f64, w) {
                    is_exact_translation = false;
                }
                w
            })
        })
        .collect();

    let triangles: Vec<[[f64; 3]; 3]> = t
        .mesh
        .triangles
        .iter()
        .map(|tri| tri.map(|v| world_positions[v as usize]))
        .collect();
    let meta: Vec<TriMeta> = triangles.iter().map(TriMeta::from_triangle).collect();

    // If placement is an exact zero-rounding translation of the already-validated
    // local f32 mesh, every triangle is mathematically guaranteed nondegenerate and
    // free of illegal self-contact.
    if !is_exact_translation {
        for (tri, m) in triangles.iter().zip(&meta) {
            if !m.certified_nondegenerate() && !spatial::nondegenerate64(*tri) {
                return Err(unsupported(
                    "assembly clearance placement collapses a triangle in represented f64 coordinates",
                ));
            }
        }
    }

    let bvh = Bvh::build(&meta);
    let root_bounds = bvh.root.map(|r| bvh.nodes[r].bounds).unwrap_or(Aabb {
        lo: [0.0; 3],
        hi: [0.0; 3],
    });
    let max_abs = root_bounds.max_abs_coord();

    if !is_exact_translation {
        // Local certification alone is insufficient: at a large world origin,
        // f64 rounding can bring disjoint shell faces into contact without
        // degenerating any individual triangle. Audit the represented world
        // surface while allowing only its original shared vertex/edge simplex.
        let mut self_contact = false;
        bvh.visit_self_overlaps(&meta, |first, second| {
            let ids_a = t.mesh.triangles[first].map(|v| t.vertex_ids[v as usize]);
            let ids_b = t.mesh.triangles[second].map(|v| t.vertex_ids[v as usize]);
            let ta = &triangles[first];
            let tb = &triangles[second];
            let ma = &meta[first];
            let mb = &meta[second];
            if let Some(masks) = shared_identity_masks(ta, tb, &ids_a, &ids_b)
                && certified_separated(ta, ma, &ids_a, tb, mb, &ids_b, masks)
            {
                return false;
            }
            if spatial::contact64_with_vertices(*ta, *tb, &ids_a, &ids_b).is_some() {
                self_contact = true;
                return true;
            }
            false
        });
        if self_contact {
            return Err(unsupported(
                "assembly clearance placed surface self-contact exceeds shared topology",
            ));
        }
    }

    Ok(Surface {
        triangles,
        meta,
        faces: t.triangle_faces.clone(),
        root_bounds,
        max_abs,
        bvh,
        solid: prepared.solid,
    })
}

/// Read-only inspection. All pair and preparation bounds are preflighted before
/// triangulation/exact pairwork; no mesh or frame is mutated.
pub fn inspect(output: &assembly::Output, params: &Params) -> Result<Report, ModelError> {
    if params.pairs.is_empty() || params.pairs.len() > MAX_PAIRS {
        return Err(invalid("assembly clearance requires 1..128 explicit pairs"));
    }
    let input_entities = output
        .parts
        .values()
        .try_fold(0usize, |n, p| {
            n.checked_add(p.mesh.vertices.len())?
                .checked_add(p.mesh.faces.len())?
                .checked_add(p.mesh.edges.len())
        })
        .ok_or_else(|| unsupported("assembly clearance input entity budget"))?;
    if input_entities > 131_072 {
        return Err(unsupported("assembly clearance input entity budget 131072"));
    }
    let instances = output
        .instances
        .iter()
        .map(|i| (i.name.as_str(), i))
        .collect::<BTreeMap<_, _>>();
    let mut unique = BTreeSet::new();
    let mut used = BTreeSet::new();
    let mut counts = BTreeMap::new();
    for p in &params.pairs {
        if !p.minimum_clearance.is_finite() || p.minimum_clearance < 0. || p.first == p.second {
            return Err(invalid(
                "clearance requires distinct named instances and finite nonnegative minimum",
            ));
        }
        let mut names = [p.first.as_str(), p.second.as_str()];
        names.sort();
        if !unique.insert(names) {
            return Err(invalid("duplicate unordered assembly clearance pair"));
        }
        for name in names {
            let i = instances
                .get(name)
                .ok_or_else(|| invalid("unknown clearance instance"))?;
            let part = output
                .parts
                .get(&i.part)
                .ok_or_else(|| invalid("missing clearance part"))?;
            used.insert(name);
            // Polygon with holes: each hole contributes two bridge corners.
            let mut count = 0usize;
            for f in part.mesh.faces.values() {
                let n = f
                    .vertices
                    .len()
                    .checked_add(2 * f.hole_starts.len())
                    .ok_or_else(|| unsupported("clearance topology budget"))?;
                count = count
                    .checked_add(n.saturating_sub(2))
                    .ok_or_else(|| unsupported("clearance triangle budget"))?;
            }
            if count == 0 || count > MAX_TRIANGLES_PER_PART {
                return Err(unsupported("clearance part triangle budget 2048"));
            }
            counts.insert(name, count);
        }
    }
    let pairwork = params
        .pairs
        .iter()
        .try_fold(0usize, |n, p| {
            n.checked_add(counts[p.first.as_str()] * counts[p.second.as_str()])
        })
        .ok_or_else(|| unsupported("clearance pair budget"))?;
    let prepwork = used.iter().map(|n| counts[n] * counts[n]).sum::<usize>();
    if pairwork > MAX_TRIANGLE_PAIRS || prepwork > MAX_TRIANGLE_PAIRS {
        return Err(unsupported(
            "clearance total triangle pair/preparation budget 2000000",
        ));
    }
    assembly::validate_output(output)?;

    // Triangulate and certify solid orientation once per unique referenced part.
    // Note: `assembly::validate_output` already verified `spatial::reject_intersections`
    // on every part mesh, so `check_intersections(&part.mesh)?.is_empty()` is guaranteed.
    let mut used_parts = BTreeSet::new();
    for &name in &used {
        used_parts.insert(instances[name].part.as_str());
    }
    let mut prepared_parts = BTreeMap::new();
    for part_name in used_parts {
        let part = &output.parts[part_name];
        let triangulation = triangulate(&part.mesh)?;
        let solid = solid_orientation::certify(&part.mesh).is_ok();
        prepared_parts.insert(
            part_name,
            PreparedPart {
                triangulation,
                solid,
            },
        );
    }

    let used_vec: Vec<&str> = used.into_iter().collect();
    let threads = spatial::cached_parallelism();
    let non_identity_count = used_vec
        .iter()
        .filter(|&&name| instances[name].frame.rotation != IDENTITY)
        .count();
    let built_surfaces: Vec<Result<Surface, ModelError>> = if used_vec.len() >= 2
        && threads >= 2
        && (non_identity_count >= 2 || prepwork >= 65_536)
    {
        let worker_count = threads.min(used_vec.len());
        let next_idx = std::sync::atomic::AtomicUsize::new(0);
        let used_ref = &used_vec;
        let instances_ref = &instances;
        let prepared_ref = &prepared_parts;
        let next_ref = &next_idx;
        let batches: Vec<Vec<(usize, Result<Surface, ModelError>)>> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..worker_count)
                .map(|_| {
                    scope.spawn(move || {
                        let mut local = Vec::new();
                        loop {
                            let idx = next_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            if idx >= used_ref.len() {
                                break;
                            }
                            let inst = instances_ref[used_ref[idx]];
                            let prep = &prepared_ref[inst.part.as_str()];
                            local.push((idx, build_surface(inst, prep)));
                        }
                        local
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|h| {
                    h.join()
                        .expect("assembly clearance surface worker panicked")
                })
                .collect()
        });
        let mut slots: Vec<Option<Result<Surface, ModelError>>> =
            (0..used_vec.len()).map(|_| None).collect();
        for batch in batches {
            for (idx, res) in batch {
                slots[idx] = Some(res);
            }
        }
        slots.into_iter().map(Option::unwrap).collect()
    } else {
        used_vec
            .iter()
            .map(|&name| {
                let inst = instances[name];
                build_surface(inst, &prepared_parts[inst.part.as_str()])
            })
            .collect()
    };

    let mut surfaces = BTreeMap::new();
    for (name, surface) in used_vec.into_iter().zip(built_surfaces) {
        surfaces.insert(name, surface?);
    }

    let mut report = Report {
        executor: "cpu_diagnostic".into(),
        all_clear: true,
        pairs: Vec::with_capacity(params.pairs.len()),
        triangle_pairs_tested: 0,
        containment_triangle_tests: 0,
    };

    if params.pairs.len() >= 2 && threads >= 2 && pairwork >= 2_048 {
        let worker_count = threads.min(params.pairs.len());
        let next_idx = std::sync::atomic::AtomicUsize::new(0);
        let pairs_ref = &params.pairs;
        let surfaces_ref = &surfaces;
        let next_ref = &next_idx;
        let batches: Vec<Vec<(usize, PairEvalResult)>> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..worker_count)
                .map(|_| {
                    scope.spawn(move || {
                        let mut local = Vec::new();
                        loop {
                            let idx = next_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            if idx >= pairs_ref.len() {
                                break;
                            }
                            let pair = &pairs_ref[idx];
                            let a = &surfaces_ref[pair.first.as_str()];
                            let b = &surfaces_ref[pair.second.as_str()];
                            local.push((idx, evaluate_pair(pair, a, b, MAX_CONTAINMENT_WORK)));
                        }
                        local
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().expect("assembly clearance pair worker panicked"))
                .collect()
        });
        let mut slots: Vec<Option<PairEvalResult>> =
            (0..params.pairs.len()).map(|_| None).collect();
        for batch in batches {
            for (idx, res) in batch {
                slots[idx] = Some(res);
            }
        }
        let total_containment: usize = slots
            .iter()
            .map(|s| s.as_ref().unwrap().containment_tests)
            .sum();
        if total_containment <= MAX_CONTAINMENT_WORK {
            for slot in slots {
                let res = slot.unwrap();
                report.triangle_pairs_tested += res.triangle_pairs_tested;
                report.containment_triangle_tests += res.containment_tests;
                report.all_clear &= res.report.clearance_pass == Some(true);
                report.pairs.push(res.report);
            }
            return Ok(report);
        }
        // Rare cumulative containment budget overflow across parallel pairs:
        // re-evaluate serially to enforce the shared cumulative limit deterministically.
    }

    for p in &params.pairs {
        let a = &surfaces[p.first.as_str()];
        let b = &surfaces[p.second.as_str()];
        let remaining = MAX_CONTAINMENT_WORK.saturating_sub(report.containment_triangle_tests);
        let res = evaluate_pair(p, a, b, remaining);
        report.triangle_pairs_tested += res.triangle_pairs_tested;
        report.containment_triangle_tests += res.containment_tests;
        report.all_clear &= res.report.clearance_pass == Some(true);
        report.pairs.push(res.report);
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nearly_parallel_skew_edges_keep_interior_distance() {
        let a = [-1e8, 0., 0.];
        let b = [1e8, 0., 0.];
        let c = [-1e8, -1., 1.];
        let d = [1e8, 1., 1.];
        // aa*cc-bb*bb rounds to zero here despite a nonzero cross product.
        assert_eq!(spatial::segment_distance64(a, b, c, d), (1., false));
        let (distance, fallback) = distance([a, b, [-1e8, -0.1, 0.]], [c, d, [-1e8, -0.9, 1.]]);
        assert!(!fallback);
        assert_eq!(distance, 1.);
    }
    #[test]
    fn containment_budget_counter_never_exceeds_limit() {
        let triangles = [[[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]]];
        let mut work = 0;
        assert_eq!(
            spatial::inside64([0.25, 0.25, 1.], &triangles, &mut work, 1),
            Some(false)
        );
        assert_eq!(work, 1);
        assert_eq!(
            spatial::inside64([0.1, 0.2, 1.], &triangles, &mut work, 1),
            None
        );
        assert_eq!(work, 1);
    }
    #[test]
    fn nonzero_squared_metric_underflow_is_explicit() {
        assert_eq!(
            spatial::point_triangle_distance64(
                [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
                [0.25, 0.25, 1e-200]
            ),
            None
        );
    }
}
