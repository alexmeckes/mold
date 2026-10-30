//! Owned deterministic BVH and exact intersection rejection for represented f32
//! triangles. Query hit coordinates/distances use approximate f64 arithmetic;
//! intersection predicates use integer dyadics and rational intersection points.
use crate::{FaceId, ModelError, PolyMesh, VertexId};
use num_bigint::BigInt;
use num_rational::BigRational;
use num_traits::ToPrimitive;
use serde::{Deserialize, Serialize};
pub const MAX_TRIANGLES: usize = 1_000_000;
pub const MAX_PAIRS: usize = 2_000_000;
pub const MAX_DIAGNOSTICS: usize = 64;
fn invalid(s: impl Into<String>) -> ModelError {
    ModelError::Invalid(s.into())
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SurfaceHit {
    pub face: FaceId,
    pub triangle: usize,
    pub point: [f64; 3],
    pub distance: f64,
    /// Query coordinates and distances use approximate f64, not exact predicates.
    pub approximate: bool,
    /// Ill-conditioned nearest-triangle region tests used a finite boundary fallback.
    pub boundary_fallback: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum IntersectionKind {
    CoplanarContact,
    NonCoplanarContact,
    AdjacentOverlap,
    DuplicateTriangle,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct IntersectionDiagnostic {
    pub faces: [FaceId; 2],
    pub triangles: [usize; 2],
    pub kind: IntersectionKind,
}
#[derive(Clone, Copy, Debug)]
struct Bounds {
    low: [f64; 3],
    high: [f64; 3],
}
impl Bounds {
    fn triangle(p: [[f64; 3]; 3]) -> Self {
        Self {
            low: std::array::from_fn(|k| p.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min)),
            high: std::array::from_fn(|k| p.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max)),
        }
    }
    fn merge(self, b: Self) -> Self {
        Self {
            low: std::array::from_fn(|k| self.low[k].min(b.low[k])),
            high: std::array::from_fn(|k| self.high[k].max(b.high[k])),
        }
    }
    fn overlaps(self, b: Self) -> bool {
        (0..3).all(|k| self.low[k] <= b.high[k] && b.low[k] <= self.high[k])
    }
    fn distance2(self, p: [f64; 3]) -> f64 {
        (0..3)
            .map(|k| {
                let d = (self.low[k] - p[k]).max(0.).max(p[k] - self.high[k]);
                d * d
            })
            .sum()
    }
    fn ray(self, o: [f64; 3], d: [f64; 3], limit: f64) -> Option<f64> {
        let mut near = 0f64;
        let mut far = limit;
        for k in 0..3 {
            if d[k] == 0. {
                if o[k] < self.low[k] || o[k] > self.high[k] {
                    return None;
                }
            } else {
                let a = (self.low[k] - o[k]) / d[k];
                let b = (self.high[k] - o[k]) / d[k];
                near = near.max(a.min(b));
                far = far.min(a.max(b));
                if near > far {
                    return None;
                }
            }
        }
        Some(near)
    }
}
struct Triangle {
    p: [[f64; 3]; 3],
    raw: [[f32; 3]; 3],
    vertices: [VertexId; 3],
    face: FaceId,
    bounds: Bounds,
}
#[derive(Clone, Copy)]
enum NodeKind {
    Leaf { start: usize, end: usize },
    Branch { left: usize, right: usize },
}
struct Node {
    bounds: Bounds,
    kind: NodeKind,
}
/// Rebuild after a geometry/topology revision. No borrowed document state or
/// mutable mesh can invalidate this owned index.
pub struct SpatialIndex {
    triangles: Vec<Triangle>,
    order: Vec<usize>,
    nodes: Vec<Node>,
    root: Option<usize>,
}
impl SpatialIndex {
    pub fn new(mesh: &PolyMesh) -> Result<Self, ModelError> {
        let estimate = mesh
            .faces
            .values()
            .try_fold(0usize, |count, f| {
                count
                    .checked_add(f.vertices.len().saturating_sub(2))?
                    .checked_add(f.hole_starts.len().checked_mul(2)?)
            })
            .ok_or_else(|| ModelError::Unsupported("spatial triangle count overflow".into()))?;
        if estimate > MAX_TRIANGLES {
            return Err(ModelError::Unsupported(
                "spatial derived-triangle budget exceeds 1000000".into(),
            ));
        }
        crate::validate_topology(mesh)?;
        let derived = crate::triangulate(mesh)?;
        if derived.mesh.triangles.len() > MAX_TRIANGLES {
            return Err(ModelError::Unsupported(
                "spatial derived-triangle budget exceeds 1000000".into(),
            ));
        }
        let triangles = derived
            .mesh
            .triangles
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let raw = t.map(|v| derived.mesh.positions[v as usize]);
                let p = raw.map(|p| p.map(f64::from));
                Triangle {
                    p,
                    raw,
                    vertices: t.map(|v| derived.vertex_ids[v as usize]),
                    face: derived.triangle_faces[i],
                    bounds: Bounds::triangle(p),
                }
            })
            .collect::<Vec<_>>();
        let mut order = (0..triangles.len()).collect::<Vec<_>>();
        let mut nodes = Vec::new();
        let root = if order.is_empty() {
            None
        } else {
            let end = order.len();
            Some(build(&triangles, &mut order, &mut nodes, 0, end))
        };
        Ok(Self {
            triangles,
            order,
            nodes,
            root,
        })
    }
    pub fn triangle_count(&self) -> usize {
        self.triangles.len()
    }
    /// Exact broadphase candidates, including touching boxes; IDs are global
    /// derived-triangle indices. Useful for independent brute-force verification.
    pub fn overlap_candidates(&self) -> Result<Vec<[usize; 2]>, ModelError> {
        let mut pairs = Vec::new();
        self.visit_pairs(|a, b| {
            pairs.push([a, b]);
            false
        })?;
        pairs.sort_unstable();
        Ok(pairs)
    }
    fn visit_pairs(&self, mut visit: impl FnMut(usize, usize) -> bool) -> Result<(), ModelError> {
        let Some(root) = self.root else {
            return Ok(());
        };
        let mut stack = vec![(root, root)];
        let mut pairs = 0usize;
        while let Some((a, b)) = stack.pop() {
            let na = &self.nodes[a];
            let nb = &self.nodes[b];
            if !na.bounds.overlaps(nb.bounds) {
                continue;
            }
            match (na.kind, nb.kind) {
                (NodeKind::Leaf { start: sa, end: ea }, NodeKind::Leaf { start: sb, end: eb }) => {
                    for ia in sa..ea {
                        for ib in sb..eb {
                            if a == b && ib <= ia {
                                continue;
                            }
                            let x = self.order[ia];
                            let y = self.order[ib];
                            if !self.triangles[x].bounds.overlaps(self.triangles[y].bounds) {
                                continue;
                            }
                            pairs += 1;
                            if pairs > MAX_PAIRS {
                                return Err(ModelError::Unsupported(
                                    "spatial overlap candidate budget exceeds 2000000".into(),
                                ));
                            }
                            if visit(x.min(y), x.max(y)) {
                                return Ok(());
                            }
                        }
                    }
                }
                (NodeKind::Branch { left, right }, _) if a == b => {
                    stack.push((right, right));
                    stack.push((left, right));
                    stack.push((left, left));
                }
                (NodeKind::Branch { left, right }, _) => {
                    stack.push((right, b));
                    stack.push((left, b));
                }
                (_, NodeKind::Branch { left, right }) => {
                    stack.push((a, right));
                    stack.push((a, left));
                }
            }
        }
        Ok(())
    }
    pub fn ray_cast(
        &self,
        origin: [f64; 3],
        direction: [f64; 3],
    ) -> Result<Option<SurfaceHit>, ModelError> {
        query_point(origin)?;
        if direction.iter().any(|v| !v.is_finite()) {
            return Err(invalid("ray direction must be finite"));
        }
        let scale = direction.iter().copied().map(f64::abs).fold(0., f64::max);
        if scale == 0. {
            return Err(invalid("ray direction must be nonzero"));
        }
        let d = direction.map(|v| v / scale);
        let length = dot(d, d).sqrt();
        let d = d.map(|v| v / length);
        let Some(root) = self.root else {
            return Ok(None);
        };
        let mut stack = vec![root];
        let mut best: Option<SurfaceHit> = None;
        while let Some(node) = stack.pop() {
            let limit = best.as_ref().map_or(f64::INFINITY, |h| h.distance);
            if self.nodes[node].bounds.ray(origin, d, limit).is_none() {
                continue;
            }
            match self.nodes[node].kind {
                NodeKind::Leaf { start, end } => {
                    for &i in &self.order[start..end] {
                        if let Some(distance) = ray_triangle(self.triangles[i].p, origin, d) {
                            let hit = SurfaceHit {
                                face: self.triangles[i].face,
                                triangle: i,
                                point: add(origin, mul(d, distance)),
                                distance,
                                approximate: true,
                                boundary_fallback: false,
                            };
                            if better(&hit, best.as_ref()) {
                                best = Some(hit);
                            }
                        }
                    }
                }
                NodeKind::Branch { left, right } => {
                    let l = self.nodes[left].bounds.ray(origin, d, limit);
                    let r = self.nodes[right].bounds.ray(origin, d, limit);
                    push_ordered(&mut stack, left, right, l, r);
                }
            }
        }
        Ok(best)
    }
    pub fn nearest(&self, point: [f64; 3]) -> Result<Option<SurfaceHit>, ModelError> {
        query_point(point)?;
        let Some(root) = self.root else {
            return Ok(None);
        };
        let mut stack = vec![root];
        let mut best: Option<SurfaceHit> = None;
        while let Some(node) = stack.pop() {
            let limit = best
                .as_ref()
                .map_or(f64::INFINITY, |h| h.distance * h.distance);
            if self.nodes[node].bounds.distance2(point) > limit {
                continue;
            }
            match self.nodes[node].kind {
                NodeKind::Leaf { start, end } => {
                    for &i in &self.order[start..end] {
                        let (closest, boundary_fallback) =
                            nearest_triangle(self.triangles[i].p, point);
                        let distance = dot(sub(closest, point), sub(closest, point)).sqrt();
                        let hit = SurfaceHit {
                            face: self.triangles[i].face,
                            triangle: i,
                            point: closest,
                            distance,
                            approximate: true,
                            boundary_fallback,
                        };
                        if better(&hit, best.as_ref()) {
                            best = Some(hit);
                        }
                    }
                }
                NodeKind::Branch { left, right } => push_ordered(
                    &mut stack,
                    left,
                    right,
                    Some(self.nodes[left].bounds.distance2(point)),
                    Some(self.nodes[right].bounds.distance2(point)),
                ),
            }
        }
        Ok(best)
    }
}
fn query_point(p: [f64; 3]) -> Result<(), ModelError> {
    if p.iter()
        .any(|v| !v.is_finite() || v.abs() > f64::from(f32::MAX))
    {
        Err(invalid(
            "query coordinates must be finite and within the model's f32 coordinate domain",
        ))
    } else {
        Ok(())
    }
}
fn better(hit: &SurfaceHit, best: Option<&SurfaceHit>) -> bool {
    best.is_none_or(|old| {
        hit.distance < old.distance
            || (hit.distance == old.distance && (hit.face, hit.triangle) < (old.face, old.triangle))
    })
}
fn push_ordered(stack: &mut Vec<usize>, left: usize, right: usize, l: Option<f64>, r: Option<f64>) {
    match (l, r) {
        (Some(a), Some(b)) if a <= b => {
            stack.push(right);
            stack.push(left);
        }
        (Some(_), Some(_)) => {
            stack.push(left);
            stack.push(right);
        }
        (Some(_), None) => stack.push(left),
        (None, Some(_)) => stack.push(right),
        _ => {}
    }
}
fn build(
    triangles: &[Triangle],
    order: &mut [usize],
    nodes: &mut Vec<Node>,
    start: usize,
    end: usize,
) -> usize {
    let bounds = order[start..end]
        .iter()
        .map(|&i| triangles[i].bounds)
        .reduce(Bounds::merge)
        .unwrap();
    let node = nodes.len();
    nodes.push(Node {
        bounds,
        kind: NodeKind::Leaf { start, end },
    });
    if end - start > 4 {
        let axis = (0..3)
            .max_by(|&a, &b| {
                (bounds.high[a] - bounds.low[a])
                    .total_cmp(&(bounds.high[b] - bounds.low[b]))
                    .then_with(|| b.cmp(&a))
            })
            .unwrap();
        order[start..end].sort_by(|&a, &b| {
            let a_center = (triangles[a].bounds.low[axis] + triangles[a].bounds.high[axis]) * 0.5;
            let b_center = (triangles[b].bounds.low[axis] + triangles[b].bounds.high[axis]) * 0.5;
            a_center.total_cmp(&b_center).then(a.cmp(&b))
        });
        let mid = start + (end - start) / 2;
        let left = build(triangles, order, nodes, start, mid);
        let right = build(triangles, order, nodes, mid, end);
        nodes[node].kind = NodeKind::Branch { left, right };
    }
    node
}
fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}
fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k] + b[k])
}
fn mul(a: [f64; 3], b: f64) -> [f64; 3] {
    a.map(|v| v * b)
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    (a[0] * b[0] + a[1] * b[1]) + a[2] * b[2]
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn ray_triangle(p: [[f64; 3]; 3], o: [f64; 3], d: [f64; 3]) -> Option<f64> {
    let e1 = sub(p[1], p[0]);
    let e2 = sub(p[2], p[0]);
    let h = cross(d, e2);
    let det = dot(e1, h);
    if det == 0. {
        return None;
    }
    let s = sub(o, p[0]);
    let u = dot(s, h) / det;
    if !(0. ..=1.).contains(&u) {
        return None;
    }
    let q = cross(s, e1);
    let v = dot(d, q) / det;
    if v < 0. || u + v > 1. {
        return None;
    }
    let t = dot(e2, q) / det;
    // Both source vertices and origins are in the finite-f32 cube; every
    // genuine hit is at most 2*sqrt(3)*f32::MAX away. Reject a numerically
    // unrepresentative far result instead of publishing an arbitrary point.
    (t >= 0. && t.is_finite() && t <= 4.0 * f64::from(f32::MAX)).then_some(t)
}
pub(crate) fn nearest_triangle(t: [[f64; 3]; 3], p: [f64; 3]) -> ([f64; 3], bool) {
    let candidate = nearest_triangle_unchecked(t, p);
    if candidate.iter().all(|v| v.is_finite()) {
        return (candidate, false);
    }
    // Ill-conditioned represented triangles can defeat f64 region tests. The
    // query API is approximate, but must never publish a NaN hit. Fall back to
    // the nearest boundary point rather than claiming certified exact distance.
    let boundary = (0..3)
        .map(|k| {
            let a = t[k];
            let b = t[(k + 1) % 3];
            let edge = sub(b, a);
            let u = (dot(sub(p, a), edge) / dot(edge, edge)).clamp(0., 1.);
            add(a, mul(edge, u))
        })
        .min_by(|a, b| dot(sub(*a, p), sub(*a, p)).total_cmp(&dot(sub(*b, p), sub(*b, p))))
        .unwrap();
    (boundary, true)
}
fn nearest_triangle_unchecked(t: [[f64; 3]; 3], p: [f64; 3]) -> [f64; 3] {
    let [a, b, c] = t;
    let ab = sub(b, a);
    let ac = sub(c, a);
    let ap = sub(p, a);
    let d1 = dot(ab, ap);
    let d2 = dot(ac, ap);
    if d1 <= 0. && d2 <= 0. {
        return a;
    }
    let bp = sub(p, b);
    let d3 = dot(ab, bp);
    let d4 = dot(ac, bp);
    if d3 >= 0. && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0. && d1 >= 0. && d3 <= 0. {
        return add(a, mul(ab, d1 / (d1 - d3)));
    }
    let cp = sub(p, c);
    let d5 = dot(ab, cp);
    let d6 = dot(ac, cp);
    if d6 >= 0. && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0. && d2 >= 0. && d6 <= 0. {
        return add(a, mul(ac, d2 / (d2 - d6)));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0. && (d4 - d3) >= 0. && (d5 - d6) >= 0. {
        return add(b, mul(sub(c, b), (d4 - d3) / ((d4 - d3) + (d5 - d6))));
    }
    let denominator = 1. / (va + vb + vc);
    add(a, add(mul(ab, vb * denominator), mul(ac, vc * denominator)))
}
// Finite f32 coordinates represented exactly in integer units of 2^-149.
fn dyadic(v: f32) -> BigInt {
    let bits = v.to_bits();
    let exponent = (bits >> 23) & 255;
    let mantissa = bits & 0x7fffff;
    let n = if exponent == 0 {
        BigInt::from(mantissa)
    } else {
        BigInt::from(mantissa | 0x800000) << ((exponent - 1) as usize)
    };
    if bits >> 31 != 0 { -n } else { n }
}
pub(crate) fn nondegenerate64(t: [[f64; 3]; 3]) -> bool {
    let t = t.map(|p| p.map(dyadic64));
    icross(&isub(&t[1], &t[0]), &isub(&t[2], &t[0]))
        .iter()
        .any(|v| !zero(v))
}
pub(crate) fn contact64(a: [[f64; 3]; 3], b: [[f64; 3]; 3]) -> Option<IntersectionKind> {
    contact64_with_vertices(
        a,
        b,
        &[VertexId(0), VertexId(1), VertexId(2)],
        &[VertexId(3), VertexId(4), VertexId(5)],
    )
}
/// Shared topology permits contact only on its exact represented simplex.
pub(crate) fn contact64_with_vertices(
    a: [[f64; 3]; 3],
    b: [[f64; 3]; 3],
    a_vertices: &[VertexId; 3],
    b_vertices: &[VertexId; 3],
) -> Option<IntersectionKind> {
    illegal_integer_pair(
        &a.map(|p| p.map(dyadic64)),
        &b.map(|p| p.map(dyadic64)),
        a_vertices,
        b_vertices,
    )
}
fn idot(a: &IPoint, b: &IPoint) -> BigInt {
    (0..3).map(|k| &a[k] * &b[k]).sum()
}
fn metric64(squared: BigRational) -> Option<f64> {
    let value = squared.to_f64()?;
    if !value.is_finite() || value < 0. || (value == 0. && !zero(squared.numer())) {
        return None;
    }
    Some(value.sqrt())
}
fn point_segment_squared64(p: &IPoint, a: &IPoint, b: &IPoint) -> BigRational {
    let e = isub(b, a);
    let w = isub(p, a);
    let denominator = idot(&e, &e);
    let projection = idot(&w, &e);
    if projection <= BigInt::from(0) || zero(&denominator) {
        return BigRational::new(idot(&w, &w), BigInt::from(1) << 2148usize);
    }
    if projection >= denominator {
        let w = isub(p, b);
        return BigRational::new(idot(&w, &w), BigInt::from(1) << 2148usize);
    }
    BigRational::new(
        idot(&w, &w) * &denominator - &projection * &projection,
        denominator << 2148usize,
    )
}
/// Exact projected-region tests and squared feature metric. Only conversion of
/// the final squared metric and sqrt are approximate; None rejects underflow or
/// nonfinite conversion rather than presenting an overestimated boundary gap.
pub(crate) fn point_triangle_distance64(t: [[f64; 3]; 3], p: [f64; 3]) -> Option<f64> {
    let t = t.map(|p| p.map(dyadic64));
    let p = p.map(dyadic64);
    let normal = icross(&isub(&t[1], &t[0]), &isub(&t[2], &t[0]));
    let norm2 = idot(&normal, &normal);
    if zero(&norm2) {
        return None;
    }
    let projected_inside = (0..3).all(|k| {
        idot(
            &icross(&isub(&t[(k + 1) % 3], &t[k]), &isub(&p, &t[k])),
            &normal,
        ) >= BigInt::from(0)
    });
    let squared = if projected_inside {
        let height = idot(&normal, &isub(&p, &t[0]));
        BigRational::new(&height * &height, norm2 << 2148usize)
    } else {
        (0..3)
            .map(|k| point_segment_squared64(&p, &t[k], &t[(k + 1) % 3]))
            .min()?
    };
    metric64(squared)
}
/// Exact interior edge/edge stationary feature. Infinity with false means that
/// no interior stationary point exists; true flags scalar metric ambiguity.
pub(crate) fn segment_distance64(
    a: [f64; 3],
    b: [f64; 3],
    c: [f64; 3],
    d: [f64; 3],
) -> (f64, bool) {
    let a = a.map(dyadic64);
    let b = b.map(dyadic64);
    let c = c.map(dyadic64);
    let d = d.map(dyadic64);
    let u = isub(&b, &a);
    let v = isub(&d, &c);
    let w = isub(&a, &c);
    let normal = icross(&u, &v);
    let denominator = idot(&normal, &normal);
    if zero(&denominator) {
        return (f64::INFINITY, false);
    }
    let s = idot(&icross(&v, &w), &normal);
    let t = idot(&icross(&u, &w), &normal);
    if s < BigInt::from(0) || t < BigInt::from(0) || s > denominator || t > denominator {
        return (f64::INFINITY, false);
    }
    let delta = std::array::from_fn(|k| &w[k] * &denominator + &s * &u[k] - &t * &v[k]);
    let squared = BigRational::new(
        idot(&delta, &delta),
        (&denominator * &denominator) << 2148usize,
    );
    match metric64(squared) {
        Some(distance) => (distance, false),
        None => (f64::INFINITY, true),
    }
}
/// Exact parity rays; None means all bounded directions were ambiguous.
pub(crate) fn inside64(
    point: [f64; 3],
    triangles: &[[[f64; 3]; 3]],
    work: &mut usize,
    limit: usize,
) -> Option<bool> {
    let p = point.map(dyadic64);
    let triangles = triangles
        .iter()
        .map(|t| t.map(|p| p.map(dyadic64)))
        .collect::<Vec<_>>();
    let zero = BigInt::from(0);
    for k in 1..=16i32 {
        let d = [BigInt::from(1), BigInt::from(k), BigInt::from(k * k + 1)];
        let mut crossings = 0;
        let mut ambiguous = false;
        for [a, b, c] in &triangles {
            if *work >= limit {
                return None;
            }
            *work += 1;
            let e1 = isub(b, a);
            let e2 = isub(c, a);
            let s = isub(&p, a);
            let h = icross(&d, &e2);
            let dot = |a: &IPoint, b: &IPoint| (0..3).map(|i| &a[i] * &b[i]).sum::<BigInt>();
            let mut det = dot(&e1, &h);
            if det == zero {
                if dot(&s, &icross(&e1, &e2)) == zero {
                    ambiguous = true;
                    break;
                }
                continue;
            }
            let q = icross(&s, &e1);
            let mut u = dot(&s, &h);
            let mut v = dot(&d, &q);
            let mut t = dot(&e2, &q);
            if det < zero {
                det = -det;
                u = -u;
                v = -v;
                t = -t;
            }
            if t < zero || u < zero || v < zero || &u + &v > det {
                continue;
            }
            if t == zero || u == zero || v == zero || &u + &v == det {
                ambiguous = true;
                break;
            }
            crossings += 1;
        }
        if !ambiguous {
            return Some(crossings % 2 == 1);
        }
    }
    None
}
type IPoint = [BigInt; 3];
fn isub(a: &IPoint, b: &IPoint) -> IPoint {
    std::array::from_fn(|k| &a[k] - &b[k])
}
fn icross(a: &IPoint, b: &IPoint) -> IPoint {
    [
        &a[1] * &b[2] - &a[2] * &b[1],
        &a[2] * &b[0] - &a[0] * &b[2],
        &a[0] * &b[1] - &a[1] * &b[0],
    ]
}
fn orient3(a: &IPoint, b: &IPoint, c: &IPoint, p: &IPoint) -> BigInt {
    let n = icross(&isub(b, a), &isub(c, a));
    let d = isub(p, a);
    (&n[0] * &d[0] + &n[1] * &d[1]) + &n[2] * &d[2]
}
#[derive(Clone)]
struct RationalPoint {
    n: IPoint,
    d: BigInt,
}
impl RationalPoint {
    fn integer(p: &IPoint) -> Self {
        Self {
            n: p.clone(),
            d: BigInt::from(1),
        }
    }
}
fn zero(v: &BigInt) -> bool {
    *v == BigInt::from(0)
}
fn axes(t: &[IPoint; 3]) -> [usize; 2] {
    let n = icross(&isub(&t[1], &t[0]), &isub(&t[2], &t[0]));
    if !zero(&n[0]) {
        [1, 2]
    } else if !zero(&n[1]) {
        [2, 0]
    } else {
        [0, 1]
    }
}
fn orient2(a: &IPoint, b: &IPoint, c: &RationalPoint, axes: [usize; 2]) -> BigInt {
    let [x, y] = axes;
    (&b[x] - &a[x]) * (&c.n[y] - &a[y] * &c.d) - (&b[y] - &a[y]) * (&c.n[x] - &a[x] * &c.d)
}
fn inside(t: &[IPoint; 3], p: &RationalPoint) -> bool {
    let ax = axes(t);
    let sign = orient2(&t[0], &t[1], &RationalPoint::integer(&t[2]), ax);
    (0..3).all(|k| {
        let s = orient2(&t[k], &t[(k + 1) % 3], p, ax);
        zero(&s) || (s > BigInt::from(0)) == (sign > BigInt::from(0))
    })
}
fn same_point(p: &RationalPoint, v: &IPoint) -> bool {
    (0..3).all(|k| p.n[k] == &v[k] * &p.d)
}
fn on_segment(p: &RationalPoint, a: &IPoint, b: &IPoint) -> bool {
    let d = isub(b, a);
    let r = std::array::from_fn(|k| &p.n[k] - &a[k] * &p.d);
    let c = icross(&d, &r);
    c.iter().all(zero)
        && (0..3).all(|k| {
            let x = &a[k] * &p.d;
            let y = &b[k] * &p.d;
            p.n[k] >= x.clone().min(y.clone()) && p.n[k] <= x.max(y)
        })
}
fn allowed(p: &RationalPoint, shared: &[IPoint]) -> bool {
    match shared {
        [] => false,
        [v] => same_point(p, v),
        [a, b] => on_segment(p, a, b),
        _ => false,
    }
}
fn segment_plane(p: &IPoint, q: &IPoint, sp: &BigInt, sq: &BigInt) -> RationalPoint {
    let mut d = sq - sp;
    let mut n = std::array::from_fn(|k| sq * &p[k] - sp * &q[k]);
    if d < BigInt::from(0) {
        d = -d;
        n = n.map(|x| -x);
    }
    RationalPoint { n, d }
}
fn cross2(a: &IPoint, b: &IPoint, ax: [usize; 2]) -> BigInt {
    &a[ax[0]] * &b[ax[1]] - &a[ax[1]] * &b[ax[0]]
}
fn segments(p: &IPoint, q: &IPoint, a: &IPoint, b: &IPoint, ax: [usize; 2]) -> Vec<RationalPoint> {
    let r = isub(q, p);
    let s = isub(b, a);
    let ap = isub(a, p);
    let mut d = cross2(&r, &s, ax);
    if zero(&d) {
        if !zero(&cross2(&ap, &r, ax)) {
            return vec![];
        }
        return [p, q, a, b]
            .into_iter()
            .map(RationalPoint::integer)
            .filter(|v| on_segment(v, p, q) && on_segment(v, a, b))
            .collect();
    }
    let mut t = cross2(&ap, &s, ax);
    let mut u = cross2(&ap, &r, ax);
    if d < BigInt::from(0) {
        d = -d;
        t = -t;
        u = -u;
    }
    if t < BigInt::from(0) || t > d || u < BigInt::from(0) || u > d {
        return vec![];
    }
    vec![RationalPoint {
        n: std::array::from_fn(|k| &p[k] * &d + &t * &r[k]),
        d,
    }]
}
// Completeness: two triangles are convex. Their coplanar intersection's
// extreme points are contained input vertices or edge/edge intersections;
// a noncoplanar intersection's endpoints are edge/plane intersections (including
// input vertices on the plane). We inspect all such witnesses exactly. The
// allowed shared vertex/edge is convex too, so all witnesses lie in that simplex
// iff the entire intersection does. No adjacency pair is skipped wholesale.
fn illegal_pair(a: &Triangle, b: &Triangle) -> Option<IntersectionKind> {
    let ta = a.raw.map(|p| p.map(dyadic));
    let tb = b.raw.map(|p| p.map(dyadic));
    illegal_integer_pair(&ta, &tb, &a.vertices, &b.vertices)
}
fn illegal_integer_pair(
    ta: &[IPoint; 3],
    tb: &[IPoint; 3],
    a_vertices: &[VertexId; 3],
    b_vertices: &[VertexId; 3],
) -> Option<IntersectionKind> {
    let shared = a_vertices
        .iter()
        .enumerate()
        .filter(|(_, id)| b_vertices.contains(id))
        .map(|(k, _)| ta[k].clone())
        .collect::<Vec<_>>();
    if shared.len() == 3 {
        return Some(IntersectionKind::DuplicateTriangle);
    }
    let coplanar = tb.iter().all(|p| zero(&orient3(&ta[0], &ta[1], &ta[2], p)));
    let bad = |p: &RationalPoint| !allowed(p, &shared);
    for (first, second) in [(ta, tb), (tb, ta)] {
        for p in first {
            if zero(&orient3(&second[0], &second[1], &second[2], p)) {
                let p = RationalPoint::integer(p);
                if inside(second, &p) && bad(&p) {
                    return Some(kind(coplanar, shared.len()));
                }
            }
        }
        for k in 0..3 {
            let p = &first[k];
            let q = &first[(k + 1) % 3];
            let sp = orient3(&second[0], &second[1], &second[2], p);
            let sq = orient3(&second[0], &second[1], &second[2], q);
            if zero(&sp) && zero(&sq) {
                let ax = axes(second);
                for j in 0..3 {
                    for hit in segments(p, q, &second[j], &second[(j + 1) % 3], ax) {
                        if bad(&hit) {
                            return Some(kind(coplanar, shared.len()));
                        }
                    }
                }
            } else if !zero(&sp) && !zero(&sq) && (sp > BigInt::from(0)) != (sq > BigInt::from(0)) {
                let hit = segment_plane(p, q, &sp, &sq);
                if inside(second, &hit) && bad(&hit) {
                    return Some(kind(coplanar, shared.len()));
                }
            }
        }
    }
    None
}
fn kind(coplanar: bool, shared: usize) -> IntersectionKind {
    if shared > 0 {
        IntersectionKind::AdjacentOverlap
    } else if coplanar {
        IntersectionKind::CoplanarContact
    } else {
        IntersectionKind::NonCoplanarContact
    }
}
/// Up to 64 deterministic diagnostics. A full list is deliberately not promised
/// after the cap is reached; one diagnostic already proves rejection. Exceeding
/// the broadphase pair budget is an explicit Unsupported error, never a pass.
pub fn check_intersections(mesh: &PolyMesh) -> Result<Vec<IntersectionDiagnostic>, ModelError> {
    let index = SpatialIndex::new(mesh)?;
    let mut diagnostics = Vec::new();
    index.visit_pairs(|a, b| {
        if let Some(kind) = illegal_pair(&index.triangles[a], &index.triangles[b]) {
            diagnostics.push(IntersectionDiagnostic {
                faces: [index.triangles[a].face, index.triangles[b].face],
                triangles: [a, b],
                kind,
            });
        }
        diagnostics.len() >= MAX_DIAGNOSTICS
    })?;
    diagnostics.sort_by_key(|d| d.triangles);
    Ok(diagnostics)
}
pub fn reject_intersections(mesh: &PolyMesh) -> Result<(), ModelError> {
    let diagnostics = check_intersections(mesh)?;
    if diagnostics.is_empty() {
        Ok(())
    } else {
        Err(ModelError::Intersection {
            diagnostics,
            candidate_next_id: mesh.next_id,
        })
    }
}

/// Validate the authored finite-f64 target surface before f32 publication.
/// The mesh determines topology and triangle diagonals; overrides supply exact
/// dyadic coordinates, never a second rounded mesh. Existing contact/adjacency
/// and broadphase resource policies are retained. Internal callers must audit
/// target triangle orientation and feature precision as well.
pub(crate) fn reject_intersections_with_positions(
    mesh: &PolyMesh,
    positions: &std::collections::BTreeMap<VertexId, [f64; 3]>,
) -> Result<(), ModelError> {
    for (id, point) in positions {
        if !mesh.vertices.contains_key(id)
            || point
                .iter()
                .any(|v| !v.is_finite() || v.abs() > f64::from(f32::MAX))
        {
            return Err(invalid(
                "ideal surface positions require live vertices and finite model-domain coordinates",
            ));
        }
    }
    let mut index = SpatialIndex::new(mesh)?;
    for triangle in &mut index.triangles {
        triangle.p = std::array::from_fn(|i| {
            positions
                .get(&triangle.vertices[i])
                .copied()
                .unwrap_or(triangle.p[i])
        });
        triangle.bounds = Bounds::triangle(triangle.p);
    }
    index.nodes.clear();
    index.root = if index.order.is_empty() {
        None
    } else {
        let count = index.order.len();
        Some(build(
            &index.triangles,
            &mut index.order,
            &mut index.nodes,
            0,
            count,
        ))
    };
    let precise = index
        .triangles
        .iter()
        .map(|t| t.p.map(|p| p.map(dyadic64)))
        .collect::<Vec<_>>();
    for triangle in &precise {
        if icross(
            &isub(&triangle[1], &triangle[0]),
            &isub(&triangle[2], &triangle[0]),
        )
        .iter()
        .all(zero)
        {
            return Err(invalid("ideal surface contains a degenerate triangle"));
        }
    }
    let mut diagnostics = Vec::new();
    index.visit_pairs(|a, b| {
        if let Some(kind) = illegal_integer_pair(
            &precise[a],
            &precise[b],
            &index.triangles[a].vertices,
            &index.triangles[b].vertices,
        ) {
            diagnostics.push(IntersectionDiagnostic {
                faces: [index.triangles[a].face, index.triangles[b].face],
                triangles: [a, b],
                kind,
            });
        }
        diagnostics.len() >= MAX_DIAGNOSTICS
    })?;
    diagnostics.sort_by_key(|d| d.triangles);
    if diagnostics.is_empty() {
        Ok(())
    } else {
        Err(ModelError::Intersection {
            diagnostics,
            candidate_next_id: mesh.next_id,
        })
    }
}

/// Exact bounded contact validation of canonical binary64 triangles. Geometry
/// and triangulation have already been validated without a rounded surrogate.
pub(crate) fn reject_precise_triangles(
    mesh: &crate::precise::PreciseMeshV1,
    inputs: &[crate::precise::PreciseTriangle],
) -> Result<(), ModelError> {
    if inputs.len() > MAX_TRIANGLES {
        return Err(crate::unsupported(
            "spatial derived-triangle budget exceeds 1000000",
        ));
    }
    let triangles = inputs
        .iter()
        .map(|&(face, vertices, p)| Triangle {
            face,
            vertices,
            p,
            raw: [[0.; 3]; 3],
            bounds: Bounds::triangle(p),
        })
        .collect::<Vec<_>>();
    let mut order = (0..triangles.len()).collect::<Vec<_>>();
    let mut nodes = Vec::new();
    let root = if order.is_empty() {
        None
    } else {
        let n = order.len();
        Some(build(&triangles, &mut order, &mut nodes, 0, n))
    };
    let index = SpatialIndex {
        triangles,
        order,
        nodes,
        root,
    };
    let precise = index
        .triangles
        .iter()
        .map(|t| t.p.map(|p| p.map(dyadic64)))
        .collect::<Vec<_>>();
    for triangle in &precise {
        if icross(
            &isub(&triangle[1], &triangle[0]),
            &isub(&triangle[2], &triangle[0]),
        )
        .iter()
        .all(zero)
        {
            return Err(invalid("precise surface contains a degenerate triangle"));
        }
    }
    let mut diagnostics = Vec::new();
    index.visit_pairs(|a, b| {
        if let Some(kind) = illegal_integer_pair(
            &precise[a],
            &precise[b],
            &index.triangles[a].vertices,
            &index.triangles[b].vertices,
        ) {
            diagnostics.push(IntersectionDiagnostic {
                faces: [index.triangles[a].face, index.triangles[b].face],
                triangles: [a, b],
                kind,
            });
        }
        diagnostics.len() >= MAX_DIAGNOSTICS
    })?;
    diagnostics.sort_by_key(|d| d.triangles);
    if diagnostics.is_empty() {
        Ok(())
    } else {
        Err(ModelError::Intersection {
            diagnostics,
            candidate_next_id: mesh.next_id,
        })
    }
}

// Finite f64 coordinates represented exactly in integer units of 2^-1074.
pub(crate) fn dyadic64(value: f64) -> BigInt {
    let bits = value.to_bits();
    let exponent = (bits >> 52) & 2047;
    let mantissa = bits & 0x000f_ffff_ffff_ffff;
    let value = if exponent == 0 {
        BigInt::from(mantissa)
    } else {
        BigInt::from(mantissa | (1u64 << 52)) << ((exponent - 1) as usize)
    };
    if bits >> 63 != 0 { -value } else { value }
}

#[cfg(test)]
mod ideal_surface_tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn f64_dyadics_keep_subnormal_and_sub_f32_increments() {
        assert_eq!(dyadic64(f64::from_bits(1)), BigInt::from(1));
        assert_eq!(dyadic64(-f64::from_bits(1)), BigInt::from(-1));
        assert_eq!(dyadic64(1.0), BigInt::from(1) << 1074usize);
        assert_eq!(
            dyadic64(1.0 + 2f64.powi(-52)) - dyadic64(1.0),
            BigInt::from(1) << 1022usize
        );
        assert_eq!(dyadic64(-0.0), BigInt::from(0));
    }

    #[test]
    fn ideal_targets_rebuild_bounds_and_reject_contact_without_changing_mesh() {
        let mesh = crate::obj::import_obj(
            "v 0 0 0\nv 2 0 0\nv 0 2 0\nv 3 0 1\nv 4 0 1\nv 3 1 1\nf 1 2 3\nf 4 5 6\n",
            &crate::obj::ImportOptions::default(),
            1,
        )
        .unwrap()
        .mesh;
        let before = mesh.clone();
        reject_intersections_with_positions(&mesh, &BTreeMap::new()).unwrap();
        let triangle = mesh.faces.values().nth(1).unwrap();
        let positions = triangle
            .vertices
            .iter()
            .copied()
            .zip([[0.25, 0.25, -1.0], [0.75, 0.25, 1.0], [0.25, 0.75, 1.0]])
            .collect();
        assert!(matches!(
            reject_intersections_with_positions(&mesh, &positions),
            Err(ModelError::Intersection { .. })
        ));
        assert_eq!(mesh, before);
        assert!(
            reject_intersections_with_positions(
                &mesh,
                &BTreeMap::from([(VertexId(u64::MAX), [0.; 3])])
            )
            .is_err()
        );
        assert!(
            reject_intersections_with_positions(
                &mesh,
                &BTreeMap::from([(triangle.vertices[0], [f64::NAN; 3])])
            )
            .is_err()
        );
    }

    #[test]
    fn ideal_predicates_preserve_allowed_shared_edges_and_detect_collapsed_targets() {
        let mesh = crate::obj::import_obj(
            "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3\nf 1 3 4\n",
            &crate::obj::ImportOptions::default(),
            1,
        )
        .unwrap()
        .mesh;
        let positions = mesh
            .vertices
            .iter()
            .map(|(&id, p)| (id, p.map(|v| f64::from(v) + 2f64.powi(-30))))
            .collect();
        reject_intersections_with_positions(&mesh, &positions).unwrap();
        let first = mesh.faces.values().next().unwrap();
        let collapsed = BTreeMap::from([(
            first.vertices[1],
            mesh.vertices[&first.vertices[0]].map(f64::from),
        )]);
        assert!(reject_intersections_with_positions(&mesh, &collapsed).is_err());
    }
}
