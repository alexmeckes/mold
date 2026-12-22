//! Owned deterministic BVH and exact intersection rejection for represented f32
//! triangles. Query hit coordinates/distances use approximate f64 arithmetic;
//! intersection predicates use integer dyadics and rational intersection points.
use crate::{FaceId, ModelError, PolyMesh, VertexId};
use num_bigint::BigInt;
use num_rational::BigRational;
use num_traits::{Signed, ToPrimitive, Zero};
use serde::{Deserialize, Serialize};
pub const MAX_TRIANGLES: usize = 1_000_000;
pub const MAX_PAIRS: usize = 2_000_000;
pub const MAX_DIAGNOSTICS: usize = 64;
pub(crate) mod audit_reuse;
pub use audit_reuse::with_intersection_audit_reuse;
pub fn remember_validated_mesh(mesh: &PolyMesh) {
    audit_reuse::remember_mesh(mesh);
}
pub fn contains_validated_mesh(mesh: &PolyMesh) -> bool {
    audit_reuse::contains_mesh(mesh)
}
pub fn same_represented_geometry(a: &PolyMesh, b: &PolyMesh) -> bool {
    audit_reuse::same_represented_geometry(a, b)
}
static ACTIVE_INTERSECTION_CALLERS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);
static PARALLEL_INTERSECTIONS_IN_FLIGHT: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
pub(crate) fn cached_parallelism() -> usize {
    static THREADS: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *THREADS.get_or_init(|| {
        std::thread::available_parallelism()
            .map(std::num::NonZeroUsize::get)
            .unwrap_or(1)
    })
}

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
    #[inline]
    fn triangle(p: [[f64; 3]; 3]) -> Self {
        Self {
            low: [
                p[0][0].min(p[1][0]).min(p[2][0]),
                p[0][1].min(p[1][1]).min(p[2][1]),
                p[0][2].min(p[1][2]).min(p[2][2]),
            ],
            high: [
                p[0][0].max(p[1][0]).max(p[2][0]),
                p[0][1].max(p[1][1]).max(p[2][1]),
                p[0][2].max(p[1][2]).max(p[2][2]),
            ],
        }
    }
    #[inline]
    fn merge(self, b: Self) -> Self {
        Self {
            low: [
                self.low[0].min(b.low[0]),
                self.low[1].min(b.low[1]),
                self.low[2].min(b.low[2]),
            ],
            high: [
                self.high[0].max(b.high[0]),
                self.high[1].max(b.high[1]),
                self.high[2].max(b.high[2]),
            ],
        }
    }
    #[inline(always)]
    fn overlaps(self, b: Self) -> bool {
        self.low[0] <= b.high[0]
            && b.low[0] <= self.high[0]
            && self.low[1] <= b.high[1]
            && b.low[1] <= self.high[1]
            && self.low[2] <= b.high[2]
            && b.low[2] <= self.high[2]
    }
    #[inline]
    fn distance2(self, p: [f64; 3]) -> f64 {
        let d0 = (self.low[0] - p[0]).max(0.).max(p[0] - self.high[0]);
        let d1 = (self.low[1] - p[1]).max(0.).max(p[1] - self.high[1]);
        let d2 = (self.low[2] - p[2]).max(0.).max(p[2] - self.high[2]);
        d0 * d0 + d1 * d1 + d2 * d2
    }
    #[inline]
    fn ray_inv(self, o: [f64; 3], d: [f64; 3], inv_d: [f64; 3], limit: f64) -> Option<f64> {
        let mut near = 0f64;
        let mut far = limit;
        for k in 0..3 {
            let (a, b) = if inv_d[k].is_finite() {
                (
                    (self.low[k] - o[k]) * inv_d[k],
                    (self.high[k] - o[k]) * inv_d[k],
                )
            } else if d[k] == 0. {
                if o[k] < self.low[k] || o[k] > self.high[k] {
                    return None;
                }
                continue;
            } else {
                ((self.low[k] - o[k]) / d[k], (self.high[k] - o[k]) / d[k])
            };
            let t_min = a.min(b);
            let t_max = a.max(b);
            let t_min_safe = if t_min > 0. {
                t_min * (1.0 - 16.0 * f64::EPSILON)
            } else {
                t_min
            };
            let t_max_safe = if t_max > 0. {
                t_max * (1.0 + 16.0 * f64::EPSILON)
            } else {
                t_max * (1.0 - 16.0 * f64::EPSILON)
            };
            near = near.max(t_min_safe);
            far = far.min(t_max_safe);
            if near > far {
                return None;
            }
        }
        Some(near)
    }
}
#[derive(Clone, Copy)]
struct Triangle {
    p: [[f64; 3]; 3],
    raw: [[f32; 3]; 3],
    vertices: [VertexId; 3],
    face: FaceId,
    bounds: Bounds,
    normal: [f64; 3],
    normal_mag: [f64; 3],
    dom_axis: u8,
}
impl Triangle {
    fn compute_derived(p: [[f64; 3]; 3]) -> ([f64; 3], [f64; 3], u8) {
        let (normal, normal_mag) = cross_with_mag(sub(p[1], p[0]), sub(p[2], p[0]));
        let abs_n = normal.map(f64::abs);
        let mut dom_axis = 0u8;
        if abs_n[1].total_cmp(&abs_n[dom_axis as usize]).is_ge() {
            dom_axis = 1;
        }
        if abs_n[2].total_cmp(&abs_n[dom_axis as usize]).is_ge() {
            dom_axis = 2;
        }
        (normal, normal_mag, dom_axis)
    }
    fn new(p: [[f64; 3]; 3], raw: [[f32; 3]; 3], vertices: [VertexId; 3], face: FaceId) -> Self {
        let bounds = Bounds::triangle(p);
        let (normal, normal_mag, dom_axis) = Self::compute_derived(p);
        Self {
            p,
            raw,
            vertices,
            face,
            bounds,
            normal,
            normal_mag,
            dom_axis,
        }
    }
    fn refresh_derived(&mut self) {
        self.bounds = Bounds::triangle(self.p);
        let (normal, normal_mag, dom_axis) = Self::compute_derived(self.p);
        self.normal = normal;
        self.normal_mag = normal_mag;
        self.dom_axis = dom_axis;
    }
}
#[derive(Clone, Copy)]
enum NodeKind {
    Leaf { start: u32, end: u32 },
    Branch { left: u32, right: u32 },
}
struct Node {
    bounds: Bounds,
    kind: NodeKind,
}
const _: () = assert!(std::mem::size_of::<Node>() <= 64);

#[derive(Clone, Copy)]
struct BuildItem {
    index: u32,
    center: [f64; 3],
}
/// Rebuild after a geometry/topology revision. No borrowed document state or
/// mutable mesh can invalidate this owned index.
pub struct SpatialIndex {
    triangles: Vec<Triangle>,
    ordered_triangles: Vec<Triangle>,
    order: Vec<usize>,
    leaf_bounds: Vec<Bounds>,
    nodes: Vec<Node>,
    root: Option<u32>,
    represented_exact: bool,
}
impl SpatialIndex {
    fn from_triangles(triangles: Vec<Triangle>, represented_exact: bool) -> Self {
        let n = triangles.len();
        let mut items = Vec::with_capacity(n);
        for (i, t) in triangles.iter().enumerate() {
            items.push(BuildItem {
                index: i as u32,
                center: [
                    (t.bounds.low[0] + t.bounds.high[0]) * 0.5,
                    (t.bounds.low[1] + t.bounds.high[1]) * 0.5,
                    (t.bounds.low[2] + t.bounds.high[2]) * 0.5,
                ],
            });
        }
        let mut nodes = Vec::with_capacity(n);
        let root = if n == 0 {
            None
        } else {
            Some(build(&triangles, &mut items, &mut nodes, 0, n))
        };
        let mut order = Vec::with_capacity(n);
        let mut leaf_bounds = Vec::with_capacity(n);
        let mut ordered_triangles = Vec::with_capacity(n);
        for item in &items {
            let idx = item.index as usize;
            let tri = triangles[idx];
            order.push(idx);
            leaf_bounds.push(tri.bounds);
            ordered_triangles.push(tri);
        }
        Self {
            triangles,
            ordered_triangles,
            order,
            leaf_bounds,
            nodes,
            root,
            represented_exact,
        }
    }
    pub fn new(mesh: &PolyMesh) -> Result<Self, ModelError> {
        let triangles = validated_triangles_from_mesh(mesh)?;
        Ok(Self::from_triangles(triangles, true))
    }
    pub fn triangle_count(&self) -> usize {
        self.triangles.len()
    }
    /// Up to 64 deterministic exact contact diagnostics for this owned snapshot.
    /// Uses the same traversal, diagnostic cap and pair-budget error as
    /// `check_intersections`; no successful-publication shortcut is taken.
    /// Construct a new index after mesh changes. Profile construction separately
    /// or in the enclosing query when including cold index-building time.
    pub fn intersections(&self) -> Result<Vec<IntersectionDiagnostic>, ModelError> {
        if audit_reuse::contains(self) {
            return Ok(Vec::new());
        }
        struct CallerGuard(bool);
        impl Drop for CallerGuard {
            fn drop(&mut self) {
                if self.0 {
                    PARALLEL_INTERSECTIONS_IN_FLIGHT
                        .store(false, std::sync::atomic::Ordering::Release);
                }
                ACTIVE_INTERSECTION_CALLERS.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
            }
        }
        let prev_callers =
            ACTIVE_INTERSECTION_CALLERS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut guard = CallerGuard(false);
        let threads = cached_parallelism();
        let use_parallel = self.triangles.len() >= 1_024
            && threads >= 2
            && prev_callers == 0
            && PARALLEL_INTERSECTIONS_IN_FLIGHT
                .compare_exchange(
                    false,
                    true,
                    std::sync::atomic::Ordering::Acquire,
                    std::sync::atomic::Ordering::Relaxed,
                )
                .is_ok();
        if use_parallel {
            guard.0 = true;
        }
        let (diagnostics, _pairs) = if use_parallel {
            let workers = (self.triangles.len() / 512).clamp(2, threads.min(8));
            self.intersections_parallel(workers)?
        } else {
            self.intersections_serial()?
        };
        drop(guard);
        if diagnostics.is_empty() {
            audit_reuse::remember(self);
        }
        Ok(diagnostics)
    }
    fn intersections_serial(&self) -> Result<(Vec<IntersectionDiagnostic>, usize), ModelError> {
        let Some(root) = self.root else {
            return Ok((Vec::new(), 0));
        };
        let mut diagnostics = Vec::new();
        let pairs = self.visit_ordered_pairs_from((root, root), |ia, ib, _| {
            let tri_a = &self.ordered_triangles[ia];
            let tri_b = &self.ordered_triangles[ib];
            if let Some(kind) = illegal_pair_with_exact(tri_a, tri_b, self.represented_exact) {
                let x = self.order[ia];
                let y = self.order[ib];
                let (orig_a, orig_b, face_a, face_b) = if x < y {
                    (x, y, tri_a.face, tri_b.face)
                } else {
                    (y, x, tri_b.face, tri_a.face)
                };
                diagnostics.push(IntersectionDiagnostic {
                    faces: [face_a, face_b],
                    triangles: [orig_a, orig_b],
                    kind,
                });
            }
            diagnostics.len() >= MAX_DIAGNOSTICS
        })?;
        diagnostics.sort_by_key(|d| d.triangles);
        Ok((diagnostics, pairs))
    }
    fn expand_pair_frontier(&self, root: u32, target: usize) -> Vec<(u32, u32)> {
        let mut frontier = vec![(root, root)];
        while frontier.len() < target {
            let mut next = Vec::with_capacity(frontier.len() * 2);
            let mut expanded_any = false;
            for (a, b) in frontier {
                let na = &self.nodes[a as usize];
                let nb = &self.nodes[b as usize];
                if !na.bounds.overlaps(nb.bounds) {
                    continue;
                }
                match (na.kind, nb.kind) {
                    (NodeKind::Leaf { .. }, NodeKind::Leaf { .. }) => {
                        next.push((a, b));
                    }
                    (NodeKind::Branch { left, right }, _) if a == b => {
                        next.push((left, left));
                        next.push((left, right));
                        next.push((right, right));
                        expanded_any = true;
                    }
                    (NodeKind::Branch { left, right }, _) => {
                        next.push((left, b));
                        next.push((right, b));
                        expanded_any = true;
                    }
                    (_, NodeKind::Branch { left, right }) => {
                        next.push((a, left));
                        next.push((a, right));
                        expanded_any = true;
                    }
                }
            }
            frontier = next;
            if !expanded_any || frontier.is_empty() {
                break;
            }
        }
        frontier
    }
    fn intersections_parallel(
        &self,
        threads: usize,
    ) -> Result<(Vec<IntersectionDiagnostic>, usize), ModelError> {
        let Some(root) = self.root else {
            return Ok((Vec::new(), 0));
        };
        let worker_count = threads.max(1);
        let frontier = self.expand_pair_frontier(root, (worker_count * 4).max(8));
        if frontier.len() <= 1 || worker_count <= 1 {
            return self.intersections_serial();
        }
        let active_workers = worker_count.min(frontier.len());
        struct TaskOutcome {
            pairs: usize,
            error: Option<ModelError>,
            diagnostics: Vec<(usize, IntersectionDiagnostic)>,
        }
        let next_task = std::sync::atomic::AtomicUsize::new(0);
        let stop_after = std::sync::atomic::AtomicUsize::new(usize::MAX);
        let frontier_ref = &frontier;
        let next_task_ref = &next_task;
        let stop_after_ref = &stop_after;

        let run_worker = || -> Vec<(usize, TaskOutcome)> {
            let mut local = Vec::new();
            loop {
                let idx = next_task_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if idx >= frontier_ref.len()
                    || idx > stop_after_ref.load(std::sync::atomic::Ordering::Relaxed)
                {
                    break;
                }
                let mut diagnostics = Vec::new();
                let visit_result =
                    self.visit_ordered_pairs_from(frontier_ref[idx], |ia, ib, local_pairs| {
                        let tri_a = &self.ordered_triangles[ia];
                        let tri_b = &self.ordered_triangles[ib];
                        if let Some(kind) =
                            illegal_pair_with_exact(tri_a, tri_b, self.represented_exact)
                        {
                            let x = self.order[ia];
                            let y = self.order[ib];
                            let (orig_a, orig_b, face_a, face_b) = if x < y {
                                (x, y, tri_a.face, tri_b.face)
                            } else {
                                (y, x, tri_b.face, tri_a.face)
                            };
                            diagnostics.push((
                                local_pairs,
                                IntersectionDiagnostic {
                                    faces: [face_a, face_b],
                                    triangles: [orig_a, orig_b],
                                    kind,
                                },
                            ));
                        }
                        diagnostics.len() >= MAX_DIAGNOSTICS
                    });
                let (pairs, error) = match visit_result {
                    Ok(pairs) => (pairs, None),
                    Err(err) => (MAX_PAIRS, Some(err)),
                };
                if error.is_some() || diagnostics.len() >= MAX_DIAGNOSTICS {
                    stop_after_ref.fetch_min(idx, std::sync::atomic::Ordering::Relaxed);
                }
                local.push((
                    idx,
                    TaskOutcome {
                        pairs,
                        error,
                        diagnostics,
                    },
                ));
            }
            local
        };

        let per_worker: Vec<Vec<(usize, TaskOutcome)>> = std::thread::scope(|scope| {
            let handles: Vec<_> = (1..active_workers)
                .map(|_| scope.spawn(run_worker))
                .collect();
            let mut all = Vec::with_capacity(active_workers);
            all.push(run_worker());
            for h in handles {
                all.push(h.join().expect("spatial intersection worker panicked"));
            }
            all
        });

        let mut ordered: Vec<Option<TaskOutcome>> = (0..frontier.len()).map(|_| None).collect();
        for batch in per_worker {
            for (idx, outcome) in batch {
                ordered[idx] = Some(outcome);
            }
        }

        let mut total_pairs = 0usize;
        let mut diagnostics = Vec::new();
        for maybe_outcome in ordered {
            let Some(outcome) = maybe_outcome else {
                break;
            };
            let remaining_budget = MAX_PAIRS.saturating_sub(total_pairs);
            for (local_pairs, diag) in outcome.diagnostics {
                if local_pairs > remaining_budget {
                    return Err(ModelError::Unsupported(
                        "spatial overlap candidate budget exceeds 2000000".into(),
                    ));
                }
                diagnostics.push(diag);
                if diagnostics.len() >= MAX_DIAGNOSTICS {
                    diagnostics.sort_by_key(|d| d.triangles);
                    return Ok((diagnostics, total_pairs + local_pairs));
                }
            }
            if let Some(err) = outcome.error {
                return Err(err);
            }
            if outcome.pairs > remaining_budget {
                return Err(ModelError::Unsupported(
                    "spatial overlap candidate budget exceeds 2000000".into(),
                ));
            }
            total_pairs += outcome.pairs;
        }
        diagnostics.sort_by_key(|d| d.triangles);
        Ok((diagnostics, total_pairs))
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
        self.visit_ordered_pairs_from((root, root), |ia, ib, _| {
            let x = self.order[ia];
            let y = self.order[ib];
            visit(x.min(y), x.max(y))
        })?;
        Ok(())
    }
    fn visit_ordered_pairs_from(
        &self,
        initial: (u32, u32),
        mut visit: impl FnMut(usize, usize, usize) -> bool,
    ) -> Result<usize, ModelError> {
        let mut stack = PairStack::new(initial);
        let mut pairs = 0usize;
        while let Some((a, b)) = stack.pop() {
            let na = &self.nodes[a as usize];
            let nb = &self.nodes[b as usize];
            if !na.bounds.overlaps(nb.bounds) {
                continue;
            }
            match (na.kind, nb.kind) {
                (NodeKind::Leaf { start: sa, end: ea }, NodeKind::Leaf { start: sb, end: eb }) => {
                    let (sa, ea, sb, eb) = (sa as usize, ea as usize, sb as usize, eb as usize);
                    for ia in sa..ea {
                        let ba = self.leaf_bounds[ia];
                        let start_b = if a == b { ia + 1 } else { sb };
                        for ib in start_b..eb {
                            if !ba.overlaps(self.leaf_bounds[ib]) {
                                continue;
                            }
                            pairs += 1;
                            if pairs > MAX_PAIRS {
                                return Err(ModelError::Unsupported(
                                    "spatial overlap candidate budget exceeds 2000000".into(),
                                ));
                            }
                            if visit(ia, ib, pairs) {
                                return Ok(pairs);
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
        Ok(pairs)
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
        let inv_dir = [1.0 / d[0], 1.0 / d[1], 1.0 / d[2]];
        let Some(root_t) =
            self.nodes[root as usize]
                .bounds
                .ray_inv(origin, d, inv_dir, f64::INFINITY)
        else {
            return Ok(None);
        };
        let mut stack = TraversalStack::new(root as usize, root_t);
        let mut best: Option<SurfaceHit> = None;
        let mut limit = f64::INFINITY;
        while let Some((node, entry)) = stack.pop() {
            if entry > limit {
                continue;
            }
            match self.nodes[node].kind {
                NodeKind::Leaf { start, end } => {
                    for idx in start as usize..end as usize {
                        if self.leaf_bounds[idx]
                            .ray_inv(origin, d, inv_dir, limit)
                            .is_none()
                        {
                            continue;
                        }
                        let tri = &self.ordered_triangles[idx];
                        if let Some(distance) = ray_triangle(tri.p, origin, d) {
                            let hit = SurfaceHit {
                                face: tri.face,
                                triangle: self.order[idx],
                                point: add(origin, mul(d, distance)),
                                distance,
                                approximate: true,
                                boundary_fallback: false,
                            };
                            if better(&hit, best.as_ref()) {
                                limit = hit.distance;
                                best = Some(hit);
                            }
                        }
                    }
                }
                NodeKind::Branch { left, right } => {
                    let (left, right) = (left as usize, right as usize);
                    let l = self.nodes[left].bounds.ray_inv(origin, d, inv_dir, limit);
                    let r = self.nodes[right].bounds.ray_inv(origin, d, inv_dir, limit);
                    push_ordered(&mut stack, left, right, l, r);
                }
            }
        }
        Ok(best)
    }
    pub fn ray_cast_batch(
        &self,
        rays: &[([f64; 3], [f64; 3])],
    ) -> Result<Vec<Option<SurfaceHit>>, ModelError> {
        let threads = cached_parallelism();
        if rays.len() < 64 || threads < 2 {
            return rays.iter().map(|&(o, d)| self.ray_cast(o, d)).collect();
        }
        let worker_count = threads.min(rays.len().div_ceil(32)).max(1);
        let chunk_size = rays.len().div_ceil(worker_count);
        let chunk_results: Vec<Result<Vec<Option<SurfaceHit>>, ModelError>> =
            std::thread::scope(|scope| {
                let handles: Vec<_> = rays
                    .chunks(chunk_size)
                    .map(|chunk| {
                        scope.spawn(move || {
                            chunk
                                .iter()
                                .map(|&(o, d)| self.ray_cast(o, d))
                                .collect::<Result<Vec<_>, _>>()
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .map(|h| h.join().expect("spatial ray_cast_batch worker panicked"))
                    .collect()
            });
        let mut out = Vec::with_capacity(rays.len());
        for chunk in chunk_results {
            out.extend(chunk?);
        }
        Ok(out)
    }
    pub fn nearest(&self, point: [f64; 3]) -> Result<Option<SurfaceHit>, ModelError> {
        query_point(point)?;
        let Some(root) = self.root else {
            return Ok(None);
        };
        let root_d2 = self.nodes[root as usize].bounds.distance2(point);
        let mut stack = TraversalStack::new(root as usize, root_d2);
        let mut best: Option<SurfaceHit> = None;
        let mut limit = f64::INFINITY;
        while let Some((node, dist2)) = stack.pop() {
            if dist2 > limit {
                continue;
            }
            match self.nodes[node].kind {
                NodeKind::Leaf { start, end } => {
                    for idx in start as usize..end as usize {
                        if self.leaf_bounds[idx].distance2(point) > limit {
                            continue;
                        }
                        let tri = &self.ordered_triangles[idx];
                        let (closest, boundary_fallback) = nearest_triangle(tri.p, point);
                        let d2 = dot(sub(closest, point), sub(closest, point));
                        let distance = d2.sqrt();
                        let hit = SurfaceHit {
                            face: tri.face,
                            triangle: self.order[idx],
                            point: closest,
                            distance,
                            approximate: true,
                            boundary_fallback,
                        };
                        if better(&hit, best.as_ref()) {
                            limit = if d2 == 0. {
                                0.
                            } else {
                                d2 * (1.0 + 4.0 * f64::EPSILON)
                            };
                            best = Some(hit);
                        }
                    }
                }
                NodeKind::Branch { left, right } => {
                    let (left, right) = (left as usize, right as usize);
                    let ld = self.nodes[left].bounds.distance2(point);
                    let rd = self.nodes[right].bounds.distance2(point);
                    push_ordered(
                        &mut stack,
                        left,
                        right,
                        (ld <= limit).then_some(ld),
                        (rd <= limit).then_some(rd),
                    );
                }
            }
        }
        Ok(best)
    }
    pub fn nearest_batch(
        &self,
        points: &[[f64; 3]],
    ) -> Result<Vec<Option<SurfaceHit>>, ModelError> {
        let threads = cached_parallelism();
        if points.len() < 64 || threads < 2 {
            return points.iter().map(|&p| self.nearest(p)).collect();
        }
        let worker_count = threads.min(points.len().div_ceil(32)).max(1);
        let chunk_size = points.len().div_ceil(worker_count);
        let chunk_results: Vec<Result<Vec<Option<SurfaceHit>>, ModelError>> =
            std::thread::scope(|scope| {
                let handles: Vec<_> = points
                    .chunks(chunk_size)
                    .map(|chunk| {
                        scope.spawn(move || {
                            chunk
                                .iter()
                                .map(|&p| self.nearest(p))
                                .collect::<Result<Vec<_>, _>>()
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .map(|h| h.join().expect("spatial nearest_batch worker panicked"))
                    .collect()
            });
        let mut out = Vec::with_capacity(points.len());
        for chunk in chunk_results {
            out.extend(chunk?);
        }
        Ok(out)
    }
}
fn validated_triangles_from_mesh(mesh: &PolyMesh) -> Result<Vec<Triangle>, ModelError> {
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
    let derived = crate::validated_topology_triangulation(mesh)?;
    if derived.mesh.triangles.len() > MAX_TRIANGLES {
        return Err(ModelError::Unsupported(
            "spatial derived-triangle budget exceeds 1000000".into(),
        ));
    }
    let mut triangles = Vec::with_capacity(derived.mesh.triangles.len());
    let positions = &derived.mesh.positions;
    let vertex_ids = &derived.vertex_ids;
    let triangle_faces = &derived.triangle_faces;
    for (i, &[v0, v1, v2]) in derived.mesh.triangles.iter().enumerate() {
        let r0 = positions[v0 as usize];
        let r1 = positions[v1 as usize];
        let r2 = positions[v2 as usize];
        let p = [
            [f64::from(r0[0]), f64::from(r0[1]), f64::from(r0[2])],
            [f64::from(r1[0]), f64::from(r1[1]), f64::from(r1[2])],
            [f64::from(r2[0]), f64::from(r2[1]), f64::from(r2[2])],
        ];
        triangles.push(Triangle::new(
            p,
            [r0, r1, r2],
            [
                vertex_ids[v0 as usize],
                vertex_ids[v1 as usize],
                vertex_ids[v2 as usize],
            ],
            triangle_faces[i],
        ));
    }
    Ok(triangles)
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
struct TraversalStack {
    inline: [(usize, f64); 64],
    inline_len: usize,
    overflow: Vec<(usize, f64)>,
}
impl TraversalStack {
    #[inline]
    fn new(root: usize, dist: f64) -> Self {
        let mut inline = [(0usize, 0.0f64); 64];
        inline[0] = (root, dist);
        Self {
            inline,
            inline_len: 1,
            overflow: Vec::new(),
        }
    }
    #[inline]
    fn push(&mut self, item: (usize, f64)) {
        if self.inline_len < self.inline.len() {
            self.inline[self.inline_len] = item;
            self.inline_len += 1;
        } else {
            self.overflow.push(item);
        }
    }
    #[inline]
    fn pop(&mut self) -> Option<(usize, f64)> {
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
#[inline]
fn push_ordered(
    stack: &mut TraversalStack,
    left: usize,
    right: usize,
    l: Option<f64>,
    r: Option<f64>,
) {
    match (l, r) {
        (Some(a), Some(b)) if a <= b => {
            stack.push((right, b));
            stack.push((left, a));
        }
        (Some(a), Some(b)) => {
            stack.push((left, a));
            stack.push((right, b));
        }
        (Some(a), None) => stack.push((left, a)),
        (None, Some(b)) => stack.push((right, b)),
        (None, None) => {}
    }
}
struct PairStack {
    inline: [(u32, u32); 64],
    inline_len: usize,
    overflow: Vec<(u32, u32)>,
}
impl PairStack {
    #[inline]
    fn new(initial: (u32, u32)) -> Self {
        let mut inline = [(0u32, 0u32); 64];
        inline[0] = initial;
        Self {
            inline,
            inline_len: 1,
            overflow: Vec::new(),
        }
    }
    #[inline]
    fn push(&mut self, item: (u32, u32)) {
        if self.inline_len < self.inline.len() {
            self.inline[self.inline_len] = item;
            self.inline_len += 1;
        } else {
            self.overflow.push(item);
        }
    }
    #[inline]
    fn pop(&mut self) -> Option<(u32, u32)> {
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
fn build(
    triangles: &[Triangle],
    items: &mut [BuildItem],
    nodes: &mut Vec<Node>,
    start: usize,
    end: usize,
) -> u32 {
    if end - start <= 4 {
        let mut bounds = triangles[items[start].index as usize].bounds;
        for item in &items[start + 1..end] {
            bounds = bounds.merge(triangles[item.index as usize].bounds);
        }
        let node = nodes.len() as u32;
        nodes.push(Node {
            bounds,
            kind: NodeKind::Leaf {
                start: start as u32,
                end: end as u32,
            },
        });
        return node;
    }
    let mut c_low = items[start].center;
    let mut c_high = c_low;
    for item in &items[start + 1..end] {
        let c = item.center;
        c_low[0] = c_low[0].min(c[0]);
        c_low[1] = c_low[1].min(c[1]);
        c_low[2] = c_low[2].min(c[2]);
        c_high[0] = c_high[0].max(c[0]);
        c_high[1] = c_high[1].max(c[1]);
        c_high[2] = c_high[2].max(c[2]);
    }
    let s0 = c_high[0] - c_low[0];
    let s1 = c_high[1] - c_low[1];
    let s2 = c_high[2] - c_low[2];
    let mut axis = 0usize;
    let mut best_span = s0;
    if s1.total_cmp(&best_span).is_gt() {
        axis = 1;
        best_span = s1;
    }
    if s2.total_cmp(&best_span).is_gt() {
        axis = 2;
    }
    let mid_offset = (end - start) / 2;
    items[start..end].select_nth_unstable_by(mid_offset, |a, b| {
        a.center[axis]
            .total_cmp(&b.center[axis])
            .then_with(|| a.index.cmp(&b.index))
    });
    let mid = start + mid_offset;
    let node = nodes.len() as u32;
    nodes.push(Node {
        bounds: Bounds {
            low: [0.0; 3],
            high: [0.0; 3],
        },
        kind: NodeKind::Leaf {
            start: start as u32,
            end: end as u32,
        },
    });
    let left = build(triangles, items, nodes, start, mid);
    let right = build(triangles, items, nodes, mid, end);
    let bounds = nodes[left as usize]
        .bounds
        .merge(nodes[right as usize].bounds);
    nodes[node as usize] = Node {
        bounds,
        kind: NodeKind::Branch { left, right },
    };
    node
}
#[inline(always)]
fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
#[inline(always)]
fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
#[inline(always)]
fn mul(a: [f64; 3], b: f64) -> [f64; 3] {
    [a[0] * b, a[1] * b, a[2] * b]
}
#[inline(always)]
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    (a[0] * b[0] + a[1] * b[1]) + a[2] * b[2]
}
#[inline(always)]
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
// Independent full-range representation for differential contact tests.
#[cfg(test)]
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
/// All six triangle vertices use the same unit. Removing powers of two shared
/// by every coordinate preserves incidence, orientation and rational witnesses.
#[cfg(test)]
fn contact_unit_shift(a: &[[f32; 3]; 3], b: &[[f32; 3]; 3]) -> u32 {
    let mut min_exp = u32::MAX;
    for &v in a.iter().chain(b).flatten() {
        if v != 0. {
            let exp = ((v.to_bits() >> 23) & 255).saturating_sub(1);
            min_exp = min_exp.min(exp);
        }
    }
    if min_exp == u32::MAX { 0 } else { min_exp }
}

/// Independent positive power-of-two scaling per axis is an invertible positive
/// diagonal affine map, preserving incidence, coplanarity, orientation signs,
/// shared simplices, and rational edge-plane intersection parameters exactly.
fn contact_unit_and_max_shift(a: &[[f32; 3]; 3], b: &[[f32; 3]; 3]) -> ([u32; 3], u32) {
    let mut unit = [0u32; 3];
    let mut max_shift = 0u32;
    for k in 0..3 {
        let mut min_exp = u32::MAX;
        let mut max_exp = 0u32;
        for p in a.iter().chain(b) {
            let v = p[k];
            if v != 0. {
                let exp = ((v.to_bits() >> 23) & 255).saturating_sub(1);
                min_exp = min_exp.min(exp);
                max_exp = max_exp.max(exp);
            }
        }
        if min_exp != u32::MAX {
            unit[k] = min_exp;
            max_shift = max_shift.max(max_exp - min_exp);
        }
    }
    (unit, max_shift)
}

fn contact_coordinate_i128(value: f32, unit_shift: u32) -> i128 {
    if value == 0. {
        return 0;
    }
    let bits = value.to_bits();
    let exponent = (bits >> 23) & 255;
    let fraction = bits & 0x7fffff;
    let significand = if exponent == 0 {
        fraction
    } else {
        fraction | 0x800000
    };
    let shift = exponent.saturating_sub(1) - unit_shift;
    let integer = (significand as i128) << shift;
    if bits >> 31 != 0 { -integer } else { integer }
}

fn contact_coordinate(value: f32, unit_shift: u32) -> BigInt {
    if value == 0. {
        return BigInt::zero();
    }
    let bits = value.to_bits();
    let exponent = (bits >> 23) & 255;
    let fraction = bits & 0x7fffff;
    let significand = if exponent == 0 {
        fraction
    } else {
        fraction | 0x800000
    };
    let shift = exponent.saturating_sub(1) - unit_shift;
    let integer = BigInt::from(significand) << shift as usize;
    if bits >> 31 != 0 { -integer } else { integer }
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
    if !projection.is_positive() || zero(&denominator) {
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
        !idot(
            &icross(&isub(&t[(k + 1) % 3], &t[k]), &isub(&p, &t[k])),
            &normal,
        )
        .is_negative()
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
    if s.is_negative() || t.is_negative() || s > denominator || t > denominator {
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
#[allow(dead_code)]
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
            if det.is_zero() {
                if dot(&s, &icross(&e1, &e2)).is_zero() {
                    ambiguous = true;
                    break;
                }
                continue;
            }
            let q = icross(&s, &e1);
            let mut u = dot(&s, &h);
            let mut v = dot(&d, &q);
            let mut t = dot(&e2, &q);
            if det.is_negative() {
                det = -det;
                u = -u;
                v = -v;
                t = -t;
            }
            if t.is_negative() || u.is_negative() || v.is_negative() || &u + &v > det {
                continue;
            }
            if t.is_zero() || u.is_zero() || v.is_zero() || &u + &v == det {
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
#[cfg(test)]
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
    v.is_zero()
}
#[cfg(test)]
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
#[cfg(test)]
fn inside(t: &[IPoint; 3], p: &RationalPoint) -> bool {
    let ax = axes(t);
    let sign = orient2(&t[0], &t[1], &RationalPoint::integer(&t[2]), ax);
    (0..3).all(|k| {
        let s = orient2(&t[k], &t[(k + 1) % 3], p, ax);
        s.is_zero() || s.is_positive() == sign.is_positive()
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
    if d.is_negative() {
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
    if d.is_negative() {
        d = -d;
        t = -t;
        u = -u;
    }
    if t.is_negative() || t > d || u.is_negative() || u > d {
        return vec![];
    }
    vec![RationalPoint {
        n: std::array::from_fn(|k| &p[k] * &d + &t * &r[k]),
        d,
    }]
}
type I128Point = [i128; 3];
#[derive(Clone, Copy)]
struct I128RationalPoint {
    n: I128Point,
    d: i128,
}
impl I128RationalPoint {
    fn integer(p: I128Point) -> Self {
        Self { n: p, d: 1 }
    }
}
fn isub128(a: I128Point, b: I128Point) -> Option<I128Point> {
    Some([
        a[0].checked_sub(b[0])?,
        a[1].checked_sub(b[1])?,
        a[2].checked_sub(b[2])?,
    ])
}
fn icross128(a: I128Point, b: I128Point) -> Option<I128Point> {
    Some([
        a[1].checked_mul(b[2])?
            .checked_sub(a[2].checked_mul(b[1])?)?,
        a[2].checked_mul(b[0])?
            .checked_sub(a[0].checked_mul(b[2])?)?,
        a[0].checked_mul(b[1])?
            .checked_sub(a[1].checked_mul(b[0])?)?,
    ])
}
fn idot128(a: I128Point, b: I128Point) -> Option<i128> {
    a[0].checked_mul(b[0])?
        .checked_add(a[1].checked_mul(b[1])?)?
        .checked_add(a[2].checked_mul(b[2])?)
}
fn cross2_128(a: I128Point, b: I128Point, ax: [usize; 2]) -> Option<i128> {
    a[ax[0]]
        .checked_mul(b[ax[1]])?
        .checked_sub(a[ax[1]].checked_mul(b[ax[0]])?)
}
fn orient2_128(a: I128Point, b: I128Point, c: I128RationalPoint, axes: [usize; 2]) -> Option<i128> {
    let [x, y] = axes;
    let dx = b[x].checked_sub(a[x])?;
    let dy = b[y].checked_sub(a[y])?;
    let cy = c.n[y].checked_sub(a[y].checked_mul(c.d)?)?;
    let cx = c.n[x].checked_sub(a[x].checked_mul(c.d)?)?;
    dx.checked_mul(cy)?.checked_sub(dy.checked_mul(cx)?)
}
fn same_point_128(p: I128RationalPoint, v: I128Point) -> Option<bool> {
    for (k, &vk) in v.iter().enumerate() {
        if p.n[k] != vk.checked_mul(p.d)? {
            return Some(false);
        }
    }
    Some(true)
}
fn on_segment_128(p: I128RationalPoint, a: I128Point, b: I128Point) -> Option<bool> {
    let d = isub128(b, a)?;
    let r = [
        p.n[0].checked_sub(a[0].checked_mul(p.d)?)?,
        p.n[1].checked_sub(a[1].checked_mul(p.d)?)?,
        p.n[2].checked_sub(a[2].checked_mul(p.d)?)?,
    ];
    let c = icross128(d, r)?;
    if c[0] != 0 || c[1] != 0 || c[2] != 0 {
        return Some(false);
    }
    for k in 0..3 {
        let x = a[k].checked_mul(p.d)?;
        let y = b[k].checked_mul(p.d)?;
        if p.n[k] < x.min(y) || p.n[k] > x.max(y) {
            return Some(false);
        }
    }
    Some(true)
}
fn allowed_128(p: I128RationalPoint, shared: &[I128Point]) -> Option<bool> {
    match shared {
        [] => Some(false),
        [v] => same_point_128(p, *v),
        [a, b] => on_segment_128(p, *a, *b),
        _ => Some(false),
    }
}
fn segment_plane_128(p: I128Point, q: I128Point, sp: i128, sq: i128) -> Option<I128RationalPoint> {
    let mut d = sq.checked_sub(sp)?;
    let mut n = [
        sq.checked_mul(p[0])?.checked_sub(sp.checked_mul(q[0])?)?,
        sq.checked_mul(p[1])?.checked_sub(sp.checked_mul(q[1])?)?,
        sq.checked_mul(p[2])?.checked_sub(sp.checked_mul(q[2])?)?,
    ];
    if d < 0 {
        d = d.checked_neg()?;
        n = [
            n[0].checked_neg()?,
            n[1].checked_neg()?,
            n[2].checked_neg()?,
        ];
    }
    Some(I128RationalPoint { n, d })
}
#[allow(clippy::large_enum_variant)]
enum SegmentHit128 {
    Points([I128RationalPoint; 4], usize),
    StrictInteriorCross,
}
fn segments_128(
    p: I128Point,
    q: I128Point,
    a: I128Point,
    b: I128Point,
    ax: [usize; 2],
    second_nondeg: bool,
    can_shortcut_interior: bool,
) -> Option<SegmentHit128> {
    let r = isub128(q, p)?;
    let s = isub128(b, a)?;
    let ap = isub128(a, p)?;
    let mut d = cross2_128(r, s, ax)?;
    let mut out = [I128RationalPoint::integer([0; 3]); 4];
    let mut len = 0;
    if d == 0 {
        if cross2_128(ap, r, ax)? != 0 {
            return Some(SegmentHit128::Points(out, 0));
        }
        for pt in [p, q, a, b] {
            let v = I128RationalPoint::integer(pt);
            if on_segment_128(v, p, q)? && on_segment_128(v, a, b)? {
                out[len] = v;
                len += 1;
            }
        }
        return Some(SegmentHit128::Points(out, len));
    }
    let mut t = cross2_128(ap, s, ax)?;
    let mut u = cross2_128(ap, r, ax)?;
    if d < 0 {
        d = d.checked_neg()?;
        t = t.checked_neg()?;
        u = u.checked_neg()?;
    }
    if t < 0 || t > d || u < 0 || u > d {
        return Some(SegmentHit128::Points(out, 0));
    }
    if t == 0 {
        out[0] = I128RationalPoint::integer(p);
        return Some(SegmentHit128::Points(out, 1));
    }
    if t == d {
        out[0] = I128RationalPoint::integer(q);
        return Some(SegmentHit128::Points(out, 1));
    }
    if second_nondeg {
        if u == 0 {
            out[0] = I128RationalPoint::integer(a);
            return Some(SegmentHit128::Points(out, 1));
        }
        if u == d {
            out[0] = I128RationalPoint::integer(b);
            return Some(SegmentHit128::Points(out, 1));
        }
    }
    if can_shortcut_interior && t > 0 && t < d && u > 0 && u < d {
        return Some(SegmentHit128::StrictInteriorCross);
    }
    out[0] = I128RationalPoint {
        n: [
            p[0].checked_mul(d)?.checked_add(t.checked_mul(r[0])?)?,
            p[1].checked_mul(d)?.checked_add(t.checked_mul(r[1])?)?,
            p[2].checked_mul(d)?.checked_add(t.checked_mul(r[2])?)?,
        ],
        d,
    };
    Some(SegmentHit128::Points(out, 1))
}
struct ContactPlane128 {
    normal: I128Point,
    axes: [usize; 2],
    positive_orientation: bool,
}
impl ContactPlane128 {
    fn new(t: &[I128Point; 3]) -> Option<Self> {
        let normal = icross128(isub128(t[1], t[0])?, isub128(t[2], t[0])?)?;
        let axis = if normal[0] != 0 {
            0
        } else if normal[1] != 0 {
            1
        } else {
            2
        };
        let positive_orientation = normal[axis] > 0;
        let axes = match axis {
            0 => [1, 2],
            1 => [2, 0],
            _ => [0, 1],
        };
        Some(Self {
            normal,
            axes,
            positive_orientation,
        })
    }
    fn side(&self, origin: I128Point, p: I128Point) -> Option<i128> {
        idot128(self.normal, isub128(p, origin)?)
    }
    fn contains(&self, t: &[I128Point; 3], p: I128RationalPoint) -> Option<bool> {
        for k in 0..3 {
            let s = orient2_128(t[k], t[(k + 1) % 3], p, self.axes)?;
            if s != 0 && (s > 0) != self.positive_orientation {
                return Some(false);
            }
        }
        Some(true)
    }
}
fn supported_shared_simplex_128(sides: &[i128; 3], shared: [bool; 3]) -> bool {
    let mut sign = None;
    for (&side, shared) in sides.iter().zip(shared) {
        if side == 0 {
            if !shared {
                return false;
            }
        } else {
            let positive = side > 0;
            if sign.is_some_and(|s| s != positive) {
                return false;
            }
            sign = Some(positive);
        }
    }
    sign.is_some()
}
fn illegal_integer_pair_i128(
    ta: &[I128Point; 3],
    tb: &[I128Point; 3],
    a_vertices: &[VertexId; 3],
    b_vertices: &[VertexId; 3],
    shared_masks: Option<([bool; 3], [bool; 3])>,
) -> Option<Option<IntersectionKind>> {
    let mut shared = [[0i128; 3]; 3];
    let mut shared_len = 0usize;
    for (k, id) in a_vertices.iter().enumerate() {
        if b_vertices.contains(id) {
            shared[shared_len] = ta[k];
            shared_len += 1;
        }
    }
    if shared_len == 3 {
        return Some(Some(IntersectionKind::DuplicateTriangle));
    }
    let shared_slice = &shared[..shared_len];
    let a_plane = ContactPlane128::new(ta)?;
    let b_plane = ContactPlane128::new(tb)?;
    let a_sides = [
        b_plane.side(tb[0], ta[0])?,
        b_plane.side(tb[0], ta[1])?,
        b_plane.side(tb[0], ta[2])?,
    ];
    let a_nondeg = a_plane.normal.iter().any(|&v| v != 0);
    let b_nondeg = b_plane.normal.iter().any(|&v| v != 0);
    if let Some((a_shared, _)) = shared_masks
        && a_nondeg
        && b_nondeg
        && supported_shared_simplex_128(&a_sides, a_shared)
    {
        return Some(None);
    }
    let b_sides = [
        a_plane.side(ta[0], tb[0])?,
        a_plane.side(ta[0], tb[1])?,
        a_plane.side(ta[0], tb[2])?,
    ];
    if let Some((_, b_shared)) = shared_masks
        && a_nondeg
        && b_nondeg
        && supported_shared_simplex_128(&b_sides, b_shared)
    {
        return Some(None);
    }
    let coplanar = b_sides.iter().all(|&s| s == 0);
    let can_shortcut_interior = shared_masks.is_some() && a_nondeg && b_nondeg;
    for (pass, (first, second, sides, plane, second_nondeg)) in [
        (ta, tb, &a_sides, &b_plane, b_nondeg),
        (tb, ta, &b_sides, &a_plane, a_nondeg),
    ]
    .into_iter()
    .enumerate()
    {
        for (k, &pt) in first.iter().enumerate() {
            if sides[k] == 0 {
                let rp = I128RationalPoint::integer(pt);
                if plane.contains(second, rp)? && !allowed_128(rp, shared_slice)? {
                    return Some(Some(kind(coplanar, shared_len)));
                }
            }
        }
        if pass == 1 && coplanar && a_nondeg && b_nondeg {
            continue;
        }
        for k in 0..3 {
            let p = first[k];
            let q = first[(k + 1) % 3];
            let sp = sides[k];
            let sq = sides[(k + 1) % 3];
            if sp == 0 && sq == 0 {
                for j in 0..3 {
                    match segments_128(
                        p,
                        q,
                        second[j],
                        second[(j + 1) % 3],
                        plane.axes,
                        second_nondeg,
                        can_shortcut_interior,
                    )? {
                        SegmentHit128::StrictInteriorCross => {
                            return Some(Some(kind(coplanar, shared_len)));
                        }
                        SegmentHit128::Points(hits, len) => {
                            for hit in &hits[..len] {
                                if !allowed_128(*hit, shared_slice)? {
                                    return Some(Some(kind(coplanar, shared_len)));
                                }
                            }
                        }
                    }
                }
            } else if sp != 0 && sq != 0 && (sp > 0) != (sq > 0) {
                let hit = segment_plane_128(p, q, sp, sq)?;
                if plane.contains(second, hit)? && !allowed_128(hit, shared_slice)? {
                    return Some(Some(kind(coplanar, shared_len)));
                }
            }
        }
    }
    Some(None)
}
// Completeness: two triangles are convex. Their coplanar intersection's
// extreme points are contained input vertices or edge/edge intersections;
// a noncoplanar intersection's endpoints are edge/plane intersections (including
// input vertices on the plane). We inspect all such witnesses exactly. The
// allowed shared vertex/edge is convex too, so all witnesses lie in that simplex
// iff the entire intersection does. No adjacency pair is skipped wholesale.
#[cfg(test)]
fn illegal_pair(a: &Triangle, b: &Triangle) -> Option<IntersectionKind> {
    illegal_pair_with_exact(a, b, false)
}

#[inline(always)]
fn shared_masks_exact(av: &[VertexId; 3], bv: &[VertexId; 3]) -> Option<(u8, u8, u8)> {
    let a0 = av[0];
    let a1 = av[1];
    let a2 = av[2];
    let b0 = bv[0];
    let b1 = bv[1];
    let b2 = bv[2];
    let mut a_mask = 0u8;
    let mut b_mask = 0u8;
    let mut count = 0u8;
    if a0 == b0 {
        a_mask |= 1;
        b_mask |= 1;
        count += 1;
    } else if a0 == b1 {
        a_mask |= 1;
        b_mask |= 2;
        count += 1;
    } else if a0 == b2 {
        a_mask |= 1;
        b_mask |= 4;
        count += 1;
    }
    if a1 == b0 {
        a_mask |= 2;
        b_mask |= 1;
        count += 1;
    } else if a1 == b1 {
        a_mask |= 2;
        b_mask |= 2;
        count += 1;
    } else if a1 == b2 {
        a_mask |= 2;
        b_mask |= 4;
        count += 1;
    }
    if a2 == b0 {
        a_mask |= 4;
        b_mask |= 1;
        count += 1;
    } else if a2 == b1 {
        a_mask |= 4;
        b_mask |= 2;
        count += 1;
    } else if a2 == b2 {
        a_mask |= 4;
        b_mask |= 4;
        count += 1;
    }
    (count < 3).then_some((a_mask, b_mask, count))
}

#[inline]
fn translate_i128_pair(
    ta: [I128Point; 3],
    tb: [I128Point; 3],
) -> Option<([I128Point; 3], [I128Point; 3])> {
    let origin = ta[0];
    Some((
        [[0; 3], isub128(ta[1], origin)?, isub128(ta[2], origin)?],
        [
            isub128(tb[0], origin)?,
            isub128(tb[1], origin)?,
            isub128(tb[2], origin)?,
        ],
    ))
}

fn illegal_pair_with_exact(
    a: &Triangle,
    b: &Triangle,
    represented_exact: bool,
) -> Option<IntersectionKind> {
    let shared = if represented_exact {
        if let Some((am, bm, count)) = shared_masks_exact(&a.vertices, &b.vertices) {
            if projected_separation_masked(a, b, am, bm, count, true) {
                return None;
            }
            Some((
                [am & 1 != 0, am & 2 != 0, am & 4 != 0],
                [bm & 1 != 0, bm & 2 != 0, bm & 4 != 0],
            ))
        } else {
            None
        }
    } else {
        let masks = represented_shared_vertices(a, b);
        if masks.is_some_and(|m| projected_separation(a, b, m, false)) {
            return None;
        }
        masks
    };
    let (unit_shift, max_shift) = contact_unit_and_max_shift(&a.raw, &b.raw);
    if max_shift <= 100
        && (represented_exact || a.raw.iter().chain(&b.raw).flatten().all(|v| v.is_finite()))
    {
        let coords =
            |p: [f32; 3]| std::array::from_fn(|k| contact_coordinate_i128(p[k], unit_shift[k]));
        let ta_raw = a.raw.map(coords);
        let tb_raw = b.raw.map(coords);
        if let Some((ta, tb)) = translate_i128_pair(ta_raw, tb_raw)
            && let Some(result) =
                illegal_integer_pair_i128(&ta, &tb, &a.vertices, &b.vertices, shared)
        {
            return result;
        }
    }
    let coordinates =
        |p: [f32; 3]| std::array::from_fn(|k| contact_coordinate(p[k], unit_shift[k]));
    let ta = a.raw.map(coordinates);
    let tb = b.raw.map(coordinates);
    illegal_integer_pair_impl(&ta, &tb, &a.vertices, &b.vertices, shared)
}

#[inline(always)]
fn touching_shared_vertex_fast(
    a: &Triangle,
    b: &Triangle,
    ai: usize,
    bj: usize,
    known_nondegenerate: bool,
) -> bool {
    let a1 = a.p[(ai + 1) % 3];
    let a2 = a.p[(ai + 2) % 3];
    let b1 = b.p[(bj + 1) % 3];
    let b2 = b.p[(bj + 2) % 3];
    let ah = a.bounds.high;
    let al = a.bounds.low;
    let bh = b.bounds.high;
    let bl = b.bounds.low;
    let touching = (ah[0] == bl[0]
        && ((a1[0] != ah[0] && a2[0] != ah[0]) || (b1[0] != bl[0] && b2[0] != bl[0])))
        || (al[0] == bh[0]
            && ((a1[0] != al[0] && a2[0] != al[0]) || (b1[0] != bh[0] && b2[0] != bh[0])))
        || (ah[1] == bl[1]
            && ((a1[1] != ah[1] && a2[1] != ah[1]) || (b1[1] != bl[1] && b2[1] != bl[1])))
        || (al[1] == bh[1]
            && ((a1[1] != al[1] && a2[1] != al[1]) || (b1[1] != bh[1] && b2[1] != bh[1])))
        || (ah[2] == bl[2]
            && ((a1[2] != ah[2] && a2[2] != ah[2]) || (b1[2] != bl[2] && b2[2] != bl[2])))
        || (al[2] == bh[2]
            && ((a1[2] != al[2] && a2[2] != al[2]) || (b1[2] != bh[2] && b2[2] != bh[2])));
    touching
        && (known_nondegenerate || (represented_nondegenerate(a) && represented_nondegenerate(b)))
}

#[inline(always)]
fn separated_across_shared_edge_fast(a: &Triangle, b: &Triangle, am: u8, bm: u8) -> bool {
    let i = (!am & 7).trailing_zeros() as usize;
    let j = (!bm & 7).trailing_zeros() as usize;
    let start = a.p[(i + 1) % 3];
    let edge = sub(a.p[(i + 2) % 3], start);
    let u = sub(a.p[i], start);
    let v = sub(b.p[j], start);
    let ax0 = a.dom_axis as usize;
    if let (Some(l), Some(r)) = (
        projected_orientation(edge, u, ax0),
        projected_orientation(edge, v, ax0),
    ) && l != r
    {
        return true;
    }
    let ax1 = (ax0 + 1) % 3;
    if let (Some(l), Some(r)) = (
        projected_orientation(edge, u, ax1),
        projected_orientation(edge, v, ax1),
    ) && l != r
    {
        return true;
    }
    let ax2 = (ax0 + 2) % 3;
    matches!(
        (
            projected_orientation(edge, u, ax2),
            projected_orientation(edge, v, ax2),
        ),
        (Some(l), Some(r)) if l != r
    )
}

#[inline(always)]
fn supported_by_plane_one(
    face: &Triangle,
    p: [f64; 3],
    other: &Triangle,
    known_nondegenerate: bool,
) -> bool {
    let o = sub(p, face.p[0]);
    let d = dot(face.normal, o);
    let bound = 64.
        * f64::EPSILON
        * ((face.normal_mag[0] * o[0].abs() + face.normal_mag[1] * o[1].abs())
            + face.normal_mag[2] * o[2].abs());
    d.abs() > bound && (known_nondegenerate || represented_nondegenerate(other))
}

#[inline(always)]
fn supported_by_plane_two(
    face: &Triangle,
    p1: [f64; 3],
    p2: [f64; 3],
    other: &Triangle,
    known_nondegenerate: bool,
) -> bool {
    let origin = face.p[0];
    let n = face.normal;
    let mag = face.normal_mag;
    let o1 = sub(p1, origin);
    let d1 = dot(n, o1);
    let b1 =
        64. * f64::EPSILON * ((mag[0] * o1[0].abs() + mag[1] * o1[1].abs()) + mag[2] * o1[2].abs());
    if d1.abs() <= b1 {
        return false;
    }
    let o2 = sub(p2, origin);
    let d2 = dot(n, o2);
    let b2 =
        64. * f64::EPSILON * ((mag[0] * o2[0].abs() + mag[1] * o2[1].abs()) + mag[2] * o2[2].abs());
    if d2.abs() <= b2 || d1.is_sign_positive() != d2.is_sign_positive() {
        return false;
    }
    known_nondegenerate || represented_nondegenerate(other)
}

#[inline(always)]
fn supported_by_plane_all(face: &Triangle, other: &Triangle, known_nondegenerate: bool) -> bool {
    let origin = face.p[0];
    let n = face.normal;
    let mag = face.normal_mag;
    let o0 = sub(other.p[0], origin);
    let d0 = dot(n, o0);
    let b0 =
        64. * f64::EPSILON * ((mag[0] * o0[0].abs() + mag[1] * o0[1].abs()) + mag[2] * o0[2].abs());
    if d0.abs() <= b0 {
        return false;
    }
    let s = d0.is_sign_positive();
    let o1 = sub(other.p[1], origin);
    let d1 = dot(n, o1);
    let b1 =
        64. * f64::EPSILON * ((mag[0] * o1[0].abs() + mag[1] * o1[1].abs()) + mag[2] * o1[2].abs());
    if d1.abs() <= b1 || d1.is_sign_positive() != s {
        return false;
    }
    let o2 = sub(other.p[2], origin);
    let d2 = dot(n, o2);
    let b2 =
        64. * f64::EPSILON * ((mag[0] * o2[0].abs() + mag[1] * o2[1].abs()) + mag[2] * o2[2].abs());
    if d2.abs() <= b2 || d2.is_sign_positive() != s {
        return false;
    }
    known_nondegenerate || represented_nondegenerate(other)
}

#[inline]
fn projected_separation_masked(
    a: &Triangle,
    b: &Triangle,
    am: u8,
    bm: u8,
    shared_count: u8,
    known_nondegenerate: bool,
) -> bool {
    match shared_count {
        2 => {
            if separated_across_shared_edge_fast(a, b, am, bm) {
                return true;
            }
            let left = [am & 1 != 0, am & 2 != 0, am & 4 != 0];
            let right = [bm & 1 != 0, bm & 2 != 0, bm & 4 != 0];
            if touching_shared_simplex(a, b, left, right, known_nondegenerate) {
                return true;
            }
            let i = (!am & 7).trailing_zeros() as usize;
            let j = (!bm & 7).trailing_zeros() as usize;
            supported_by_plane_one(a, b.p[j], b, known_nondegenerate)
                || supported_by_plane_one(b, a.p[i], a, known_nondegenerate)
                || separated_projected_triangles(a, b)
        }
        1 => {
            let ai = am.trailing_zeros() as usize;
            let bj = bm.trailing_zeros() as usize;
            if touching_shared_vertex_fast(a, b, ai, bj, known_nondegenerate) {
                return true;
            }
            if supported_by_plane_two(
                a,
                b.p[(bj + 1) % 3],
                b.p[(bj + 2) % 3],
                b,
                known_nondegenerate,
            ) || supported_by_plane_two(
                b,
                a.p[(ai + 1) % 3],
                a.p[(ai + 2) % 3],
                a,
                known_nondegenerate,
            ) || separated_projected_triangles(a, b)
            {
                return true;
            }
            let left = [am & 1 != 0, am & 2 != 0, am & 4 != 0];
            let right = [bm & 1 != 0, bm & 2 != 0, bm & 4 != 0];
            separated_shared_vertex_2d(a, b, left, right, known_nondegenerate)
                || separated_by_edge_cross_edge(a, b, left, right, known_nondegenerate)
        }
        _ => {
            supported_by_plane_all(a, b, known_nondegenerate)
                || supported_by_plane_all(b, a, known_nondegenerate)
                || separated_projected_triangles(a, b)
                || separated_by_edge_cross_edge(a, b, [false; 3], [false; 3], known_nondegenerate)
        }
    }
}

/// Certified 2D separating line through a single shared vertex `O`.
/// Tests lines parallel to the opposite edge of each triangle on the dominant
/// projection axis; catches coplanar opposite-quadrant quad-grid vertex pairs.
fn separated_shared_vertex_2d(
    a: &Triangle,
    b: &Triangle,
    a_shared: [bool; 3],
    b_shared: [bool; 3],
    known_nondegenerate: bool,
) -> bool {
    if a_shared.iter().filter(|&&s| s).count() != 1 {
        return false;
    }
    let ai = a_shared.iter().position(|&s| s).unwrap();
    let bj = b_shared.iter().position(|&s| s).unwrap();
    let origin = a.p[ai];
    let a1 = a.p[(ai + 1) % 3];
    let a2 = a.p[(ai + 2) % 3];
    let b1 = b.p[(bj + 1) % 3];
    let b2 = b.p[(bj + 2) % 3];
    let ea1 = sub(a1, origin);
    let ea2 = sub(a2, origin);
    let eb1 = sub(b1, origin);
    let eb2 = sub(b2, origin);
    let dirs = [sub(a2, a1), sub(b2, b1)];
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
    let axis_a = a.dom_axis as usize;
    let separated =
        check_axis(axis_a) || (b.dom_axis as usize != axis_a && check_axis(b.dom_axis as usize));
    separated
        && (known_nondegenerate || (represented_nondegenerate(a) && represented_nondegenerate(b)))
}

fn projected_separation(
    a: &Triangle,
    b: &Triangle,
    masks: ([bool; 3], [bool; 3]),
    known_nondegenerate: bool,
) -> bool {
    let (left, right) = masks;
    let am = u8::from(left[0]) | (u8::from(left[1]) << 1) | (u8::from(left[2]) << 2);
    let bm = u8::from(right[0]) | (u8::from(right[1]) << 1) | (u8::from(right[2]) << 2);
    let count = am.count_ones() as u8;
    projected_separation_masked(a, b, am, bm, count, known_nondegenerate)
}

#[inline(always)]
fn cross_with_mag(u: [f64; 3], v: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let p0 = u[1] * v[2];
    let n0 = u[2] * v[1];
    let p1 = u[2] * v[0];
    let n1 = u[0] * v[2];
    let p2 = u[0] * v[1];
    let n2 = u[1] * v[0];
    (
        [p0 - n0, p1 - n1, p2 - n2],
        [
            p0.abs() + n0.abs(),
            p1.abs() + n1.abs(),
            p2.abs() + n2.abs(),
        ],
    )
}

#[inline(always)]
fn certified_dot_sign(normal: [f64; 3], magnitude: [f64; 3], offset: [f64; 3]) -> Option<bool> {
    let orientation = dot(normal, offset);
    let bound = 64.
        * f64::EPSILON
        * ((magnitude[0] * offset[0].abs() + magnitude[1] * offset[1].abs())
            + magnitude[2] * offset[2].abs());
    (orientation.abs() > bound).then_some(orientation.is_sign_positive())
}

/// Certified f64 3D edge-cross-edge SAT separating-axis filter.
/// Handles non-adjacent pairs and vertex-adjacent saddle pairs where neither
/// triangle's plane separates the other.
fn separated_by_edge_cross_edge(
    a: &Triangle,
    b: &Triangle,
    a_shared: [bool; 3],
    b_shared: [bool; 3],
    known_nondegenerate: bool,
) -> bool {
    let shared_count = a_shared.iter().filter(|&&s| s).count();
    if shared_count > 1 {
        return false;
    }
    let separated = if shared_count == 1 {
        let ai = a_shared.iter().position(|&s| s).unwrap();
        let bj = b_shared.iter().position(|&s| s).unwrap();
        let origin = a.p[ai];
        let a1 = (ai + 1) % 3;
        let a2 = (ai + 2) % 3;
        let b1 = (bj + 1) % 3;
        let b2 = (bj + 2) % 3;
        let ea = [sub(a.p[a1], origin), sub(a.p[a2], origin)];
        let eb = [sub(b.p[b1], origin), sub(b.p[b2], origin)];
        let mut ok = false;
        'shared_one: for ia in 0..2 {
            for jb in 0..2 {
                let (n, mag) = cross_with_mag(ea[ia], eb[jb]);
                if let (Some(sa), Some(sb)) = (
                    certified_dot_sign(n, mag, ea[1 - ia]),
                    certified_dot_sign(n, mag, eb[1 - jb]),
                ) && sa != sb
                {
                    ok = true;
                    break 'shared_one;
                }
            }
        }
        if !ok {
            let eb_opp = sub(b.p[b2], b.p[b1]);
            for ia in 0..2 {
                let (n, mag) = cross_with_mag(ea[ia], eb_opp);
                if let (Some(sa), Some(sb)) = (
                    certified_dot_sign(n, mag, ea[1 - ia]),
                    certified_dot_sign(n, mag, eb[0]),
                ) && sa != sb
                {
                    ok = true;
                    break;
                }
            }
        }
        if !ok {
            let ea_opp = sub(a.p[a2], a.p[a1]);
            for jb in 0..2 {
                let (n, mag) = cross_with_mag(ea_opp, eb[jb]);
                if let (Some(sa), Some(sb)) = (
                    certified_dot_sign(n, mag, ea[0]),
                    certified_dot_sign(n, mag, eb[1 - jb]),
                ) && sa != sb
                {
                    ok = true;
                    break;
                }
            }
        }
        ok
    } else {
        let edges_a = [
            sub(a.p[1], a.p[0]),
            sub(a.p[2], a.p[1]),
            sub(a.p[0], a.p[2]),
        ];
        let edges_b = [
            sub(b.p[1], b.p[0]),
            sub(b.p[2], b.p[1]),
            sub(b.p[0], b.p[2]),
        ];
        let mut ok = false;
        'disjoint: for (i, &ea) in edges_a.iter().enumerate() {
            let oa = a.p[i];
            let a_opp = sub(a.p[(i + 2) % 3], oa);
            for (j, &eb) in edges_b.iter().enumerate() {
                let (n, mag) = cross_with_mag(ea, eb);
                if let Some(sa) = certified_dot_sign(n, mag, a_opp)
                    && certified_dot_sign(n, mag, sub(b.p[j], oa)) == Some(!sa)
                    && certified_dot_sign(n, mag, sub(b.p[(j + 2) % 3], oa)) == Some(!sa)
                {
                    ok = true;
                    break 'disjoint;
                }
                let ob = b.p[j];
                if let Some(sb) = certified_dot_sign(n, mag, sub(b.p[(j + 2) % 3], ob))
                    && certified_dot_sign(n, mag, sub(oa, ob)) == Some(!sb)
                    && certified_dot_sign(n, mag, sub(a.p[(i + 2) % 3], ob)) == Some(!sb)
                {
                    ok = true;
                    break 'disjoint;
                }
            }
        }
        ok
    };
    separated
        && (known_nondegenerate || (represented_nondegenerate(a) && represented_nondegenerate(b)))
}

/// Strict 3D support confines any intersection to the shared vertices. The
/// caller supplies binary32 values widened exactly or finite binary64 values
/// in projection_domain64. For the latter each difference is a multiple of
/// 2^-252 of magnitude below 2^202. Products of three rounded differences,
/// cancellation residues and the error bound are all in the normal range
/// when nonzero. 64*epsilon covers the three differences, products and sums
/// in each signed term, plus rounding the sum of absolute terms.
#[cfg(test)]
fn supported_by_plane(
    face: &Triangle,
    other: &Triangle,
    shared: [bool; 3],
    known_nondegenerate: bool,
) -> bool {
    let normal = face.normal;
    let magnitude = face.normal_mag;
    let mut side = None;
    for (k, &on_plane) in shared.iter().enumerate() {
        if on_plane {
            continue;
        }
        let offset = sub(other.p[k], face.p[0]);
        let orientation = dot(normal, offset);
        let bound = 64. * f64::EPSILON * dot(magnitude, offset.map(f64::abs));
        if orientation.abs() <= bound || side.is_some_and(|s| s != orientation.is_sign_positive()) {
            return false;
        }
        side = Some(orientation.is_sign_positive());
    }
    // A certified determinant already proves the supporting face has area.
    // Preserve exact-witness behavior on degenerate probe triangles as well.
    side.is_some() && (known_nondegenerate || represented_nondegenerate(other))
}

/// A certificate must use the same geometric simplex as the exact witnesses.
/// Malformed identities, duplicate triangles and nonfinite inputs defer to them.
fn represented_shared_vertices(a: &Triangle, b: &Triangle) -> Option<([bool; 3], [bool; 3])> {
    for t in [a, b] {
        if t.raw.iter().flatten().any(|v| !v.is_finite()) || t.p != t.raw.map(|p| p.map(f64::from))
        {
            return None;
        }
    }
    shared_identity_masks(&a.raw, &b.raw, &a.vertices, &b.vertices)
}

/// A topological ID may witness legal contact only if both triangles represent
/// the very same point there. The check works in each caller's actual domain.
fn shared_identity_masks<P: PartialEq>(
    a: &[P; 3],
    b: &[P; 3],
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

#[inline]
fn triangle_projected_orientation(t: &Triangle, axis: usize) -> Option<bool> {
    let area = t.normal[axis];
    (area.abs() > 16. * f64::EPSILON * t.normal_mag[axis]).then_some(area.is_sign_positive())
}

fn represented_nondegenerate(t: &Triangle) -> bool {
    (0..3).any(|axis| triangle_projected_orientation(t, axis).is_some())
}

/// Certify the sign of a projected determinant on differences of finite f32
/// points widened to f64, or binary64 points in the certified exponent range.
/// The products cannot overflow or underflow. The
/// error bound covers the input differences, products and final subtraction.
#[inline(always)]
fn projected_orientation(u: [f64; 3], v: [f64; 3], axis: usize) -> Option<bool> {
    let (x, y) = match axis {
        0 => (1, 2),
        1 => (2, 0),
        _ => (0, 1),
    };
    let p = u[x] * v[y];
    let q = u[y] * v[x];
    let area = p - q;
    (area.abs() > 16. * f64::EPSILON * (p.abs() + q.abs())).then_some(area.is_sign_positive())
}

/// If the two opposite vertices are strictly on opposite sides of a plane
/// through the common edge, the triangles can meet only on that edge.
/// Projecting to a coordinate pair supplies three such planes. A small or
/// indeterminate determinant simply leaves the exact witness path in charge.
#[cfg(test)]
fn separated_across_shared_edge(
    a: &Triangle,
    b: &Triangle,
    a_shared: [bool; 3],
    b_shared: [bool; 3],
) -> bool {
    if a_shared.iter().filter(|&&shared| shared).count() != 2 {
        return false;
    }
    // The identity masks ensure that both triangles
    // have the same two distinct identities at exactly the same positions.
    let Some(i) = a_shared.iter().position(|&shared| !shared) else {
        return false;
    };
    let Some(j) = b_shared.iter().position(|&shared| !shared) else {
        return false;
    };
    let start = a.p[(i + 1) % 3];
    let edge = sub(a.p[(i + 2) % 3], start);
    let u = sub(a.p[i], start);
    let v = sub(b.p[j], start);
    (0..3).any(|axis| {
        matches!(
            (projected_orientation(edge, u, axis), projected_orientation(edge, v, axis)),
            (Some(left), Some(right)) if left != right
        )
    })
}

/// Orthogonal projection preserves convex combinations. If a projected edge
/// strictly separates the other triangle except for matching endpoint IDs, any
/// 3D intersection is confined to those actual endpoints or their shared edge.
/// Both projected triangles must have certified nonzero area, so a projected
/// corner or edge has a unique preimage within its triangle.
fn separated_projected_on_axis(a: &Triangle, b: &Triangle, axis: usize) -> bool {
    let (Some(a_inside), Some(b_inside)) = (
        triangle_projected_orientation(a, axis),
        triangle_projected_orientation(b, axis),
    ) else {
        return false;
    };
    for (face, other, inside) in [(a, b, a_inside), (b, a, b_inside)] {
        for i in 0..3 {
            let j = (i + 1) % 3;
            let start = face.p[i];
            let edge = sub(face.p[j], start);
            if (0..3).all(|k| {
                other.vertices[k] == face.vertices[i]
                    || other.vertices[k] == face.vertices[j]
                    || projected_orientation(edge, sub(other.p[k], start), axis) == Some(!inside)
            }) {
                return true;
            }
        }
    }
    false
}

fn separated_projected_triangles(a: &Triangle, b: &Triangle) -> bool {
    // Largest normal component only chooses a projection. Every sign used by
    // the certificate is checked independently by projected_orientation.
    let axis_a = a.dom_axis as usize;
    if separated_projected_on_axis(a, b, axis_a) {
        return true;
    }
    let axis_b = b.dom_axis as usize;
    axis_b != axis_a && separated_projected_on_axis(a, b, axis_b)
}

fn touching_shared_simplex(
    a: &Triangle,
    b: &Triangle,
    a_shared: [bool; 3],
    b_shared: [bool; 3],
    known_nondegenerate: bool,
) -> bool {
    let extreme_is_shared = |t: &Triangle, shared: [bool; 3], axis, value| {
        (0..3).all(|k| t.p[k][axis] != value || shared[k])
    };
    // At touching bounds, every intersection lies on the supporting coordinate
    // plane. Its section of either triangle is exactly the convex hull of that
    // triangle's extreme vertices. If these all belong to the allowed shared
    // vertex/edge, every possible contact is allowed. No epsilon is used.
    let touching = (0..3).any(|axis| {
        [
            (a.bounds.high[axis], b.bounds.low[axis]),
            (a.bounds.low[axis], b.bounds.high[axis]),
        ]
        .into_iter()
        .any(|(x, y)| {
            x == y
                && (extreme_is_shared(a, a_shared, axis, x)
                    || extreme_is_shared(b, b_shared, axis, y))
        })
    });
    touching
        && (known_nondegenerate || (represented_nondegenerate(a) && represented_nondegenerate(b)))
}
/// Exact data shared by all witnesses against one triangle within a pair.
/// The projection orientation is the corresponding component of its normal:
/// cyclic axes [1,2], [2,0], [0,1] preserve that component's sign exactly.
struct ContactPlane {
    normal: IPoint,
    axes: [usize; 2],
    positive_orientation: bool,
}
impl ContactPlane {
    fn new(t: &[IPoint; 3]) -> Self {
        let normal = icross(&isub(&t[1], &t[0]), &isub(&t[2], &t[0]));
        let axis = if !zero(&normal[0]) {
            0
        } else if !zero(&normal[1]) {
            1
        } else {
            2
        };
        let positive_orientation = normal[axis].is_positive();
        let axes = match axis {
            0 => [1, 2],
            1 => [2, 0],
            _ => [0, 1],
        };
        Self {
            normal,
            axes,
            positive_orientation,
        }
    }
    fn side(&self, origin: &IPoint, p: &IPoint) -> BigInt {
        let d = isub(p, origin);
        (&self.normal[0] * &d[0] + &self.normal[1] * &d[1]) + &self.normal[2] * &d[2]
    }
    fn contains(&self, t: &[IPoint; 3], p: &RationalPoint) -> bool {
        (0..3).all(|k| {
            let s = orient2(&t[k], &t[(k + 1) % 3], p, self.axes);
            s.is_zero() || s.is_positive() == self.positive_orientation
        })
    }
}
fn illegal_integer_pair(
    ta: &[IPoint; 3],
    tb: &[IPoint; 3],
    a_vertices: &[VertexId; 3],
    b_vertices: &[VertexId; 3],
) -> Option<IntersectionKind> {
    let shared = shared_identity_masks(ta, tb, a_vertices, b_vertices);
    illegal_integer_pair_impl(ta, tb, a_vertices, b_vertices, shared)
}

fn illegal_integer_pair_impl(
    ta: &[IPoint; 3],
    tb: &[IPoint; 3],
    a_vertices: &[VertexId; 3],
    b_vertices: &[VertexId; 3],
    shared_masks: Option<([bool; 3], [bool; 3])>,
) -> Option<IntersectionKind> {
    if ta.iter().chain(tb).flatten().all(|v| v.bits() <= 120) {
        let mut a128 = [[0i128; 3]; 3];
        let mut b128 = [[0i128; 3]; 3];
        let mut ok = true;
        for i in 0..3 {
            for k in 0..3 {
                if let (Some(va), Some(vb)) = (ta[i][k].to_i128(), tb[i][k].to_i128()) {
                    a128[i][k] = va;
                    b128[i][k] = vb;
                } else {
                    ok = false;
                    break;
                }
            }
            if !ok {
                break;
            }
        }
        if ok
            && let Some((a_local, b_local)) = translate_i128_pair(a128, b128)
            && let Some(result) =
                illegal_integer_pair_i128(&a_local, &b_local, a_vertices, b_vertices, shared_masks)
        {
            return result;
        }
    }
    let shared = a_vertices
        .iter()
        .enumerate()
        .filter(|(_, id)| b_vertices.contains(id))
        .map(|(k, _)| ta[k].clone())
        .collect::<Vec<_>>();
    if shared.len() == 3 {
        return Some(IntersectionKind::DuplicateTriangle);
    }
    let a_plane = ContactPlane::new(ta);
    let b_plane = ContactPlane::new(tb);
    let a_nondeg = a_plane.normal.iter().any(|v| !zero(v));
    let b_nondeg = b_plane.normal.iter().any(|v| !zero(v));
    let a_sides: [BigInt; 3] = std::array::from_fn(|k| b_plane.side(&tb[0], &ta[k]));
    if let Some((a_shared, _)) = shared_masks
        && a_nondeg
        && b_nondeg
        && supported_shared_simplex(&a_sides, a_shared)
    {
        return None;
    }
    let b_sides: [BigInt; 3] = std::array::from_fn(|k| a_plane.side(&ta[0], &tb[k]));
    if let Some((_, b_shared)) = shared_masks
        && a_nondeg
        && b_nondeg
        && supported_shared_simplex(&b_sides, b_shared)
    {
        return None;
    }
    let coplanar = b_sides.iter().all(zero);
    let bad = |p: &RationalPoint| !allowed(p, &shared);
    // Preserve the original witness order; only exact repeated calculations are
    // shared. Each endpoint's plane sign also serves both incident edges.
    for (pass, (first, second, sides, plane)) in
        [(ta, tb, &a_sides, &b_plane), (tb, ta, &b_sides, &a_plane)]
            .into_iter()
            .enumerate()
    {
        for (k, p) in first.iter().enumerate() {
            if zero(&sides[k]) {
                let p = RationalPoint::integer(p);
                if plane.contains(second, &p) && bad(&p) {
                    return Some(kind(coplanar, shared.len()));
                }
            }
        }
        if pass == 1 && coplanar && a_nondeg && b_nondeg {
            continue;
        }
        for k in 0..3 {
            let p = &first[k];
            let q = &first[(k + 1) % 3];
            let sp = &sides[k];
            let sq = &sides[(k + 1) % 3];
            if zero(sp) && zero(sq) {
                for j in 0..3 {
                    for hit in segments(p, q, &second[j], &second[(j + 1) % 3], plane.axes) {
                        if bad(&hit) {
                            return Some(kind(coplanar, shared.len()));
                        }
                    }
                }
            } else if !zero(sp) && !zero(sq) && sp.is_positive() != sq.is_positive() {
                let hit = segment_plane(p, q, sp, sq);
                if plane.contains(second, &hit) && bad(&hit) {
                    return Some(kind(coplanar, shared.len()));
                }
            }
        }
    }
    None
}

fn supported_shared_simplex(sides: &[BigInt; 3], shared: [bool; 3]) -> bool {
    let mut sign = None;
    for (side, shared) in sides.iter().zip(shared) {
        if side.is_zero() {
            if !shared {
                return false;
            }
        } else {
            let positive = side.is_positive();
            if sign.is_some_and(|sign| sign != positive) {
                return false;
            }
            sign = Some(positive);
        }
    }
    // With a strict side, the triangle-plane intersection is empty or exactly
    // the convex hull of its zero-side vertices, all in the shared simplex.
    sign.is_some()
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
    let _timing = crate::stage_timing::Stage::new("exact_intersections");
    let index = SpatialIndex::new(mesh)?;
    index.intersections()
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

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct ContactTriangleIdentity {
    vertices: [VertexId; 3],
    positions: [[u32; 3]; 3],
}
impl ContactTriangleIdentity {
    fn of(triangle: &Triangle) -> Self {
        Self {
            vertices: triangle.vertices,
            positions: triangle.raw.map(|p| p.map(f32::to_bits)),
        }
    }
}

/// Operation-local proof of successful represented-surface contact validation.
/// An empty proof certifies nothing. Only a successful complete candidate check
/// can populate it; callers retain the result only when accepting that candidate.
#[derive(Clone, Default)]
pub(crate) struct ValidatedContactSurface {
    triangles: std::collections::BTreeMap<(FaceId, usize), ContactTriangleIdentity>,
}
impl ValidatedContactSurface {
    /// Exact count from this certificate's complete validated triangulation.
    /// Every physical triangle has one distinct (face, ordinal) entry.
    pub(crate) fn triangle_count(&self) -> usize {
        self.triangles.len()
    }

    pub(crate) fn validate_candidate(&self, mesh: &PolyMesh) -> Result<Self, ModelError> {
        self.validate_surface(mesh, false)
    }

    /// A triangulated source copy assigns fresh face IDs without changing its
    /// physical triangles. Match those identities injectively: a duplicated
    /// triangle must not spend the same certified triangle twice.
    pub(crate) fn validate_triangulated_copy(&self, mesh: &PolyMesh) -> Result<Self, ModelError> {
        self.validate_surface(mesh, true)
    }

    fn validate_surface(&self, mesh: &PolyMesh, rekey: bool) -> Result<Self, ModelError> {
        // Keep validate's attribute ordering and the complete structural,
        // triangulation, precision, resource and BVH checks for every candidate.
        mesh.game_attributes.validate(mesh)?;
        let index = SpatialIndex::new(mesh)?;
        let mut available =
            crate::fast_hash::map_with_capacity::<&ContactTriangleIdentity, usize>(if rekey {
                self.triangles.len()
            } else {
                0
            });
        if rekey {
            for identity in self.triangles.values() {
                *available.entry(identity).or_default() += 1;
            }
        }
        let mut ordinals = crate::fast_hash::map_with_capacity::<FaceId, usize>(mesh.faces.len());
        let mut triangles = std::collections::BTreeMap::new();
        let mut unchanged = Vec::with_capacity(index.triangles.len());
        for triangle in &index.triangles {
            let ordinal = ordinals.entry(triangle.face).or_default();
            let key = (triangle.face, *ordinal);
            *ordinal += 1;
            let identity = ContactTriangleIdentity::of(triangle);
            unchanged.push(if rekey {
                available.get_mut(&identity).is_some_and(|remaining| {
                    if *remaining == 0 {
                        false
                    } else {
                        *remaining -= 1;
                        true
                    }
                })
            } else {
                self.triangles.get(&key) == Some(&identity)
            });
            triangles.insert(key, identity);
        }
        let mut diagnostics = Vec::new();
        index.visit_pairs(|a, b| {
            // The identity matching is injective and fixes every input to illegal_pair.
            // Both unchanged triangles belonged to the certified legal surface,
            // with the same bounds and allowed shared simplex. Continue visiting
            // every pair so traversal order and the broadphase budget stay exact.
            if !(unchanged[a] && unchanged[b])
                && let Some(kind) = illegal_pair_with_exact(
                    &index.triangles[a],
                    &index.triangles[b],
                    index.represented_exact,
                )
            {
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
            Ok(Self { triangles })
        } else {
            Err(ModelError::Intersection {
                diagnostics,
                candidate_next_id: mesh.next_id,
            })
        }
    }
}

#[cfg(test)]
mod contact_certificate_tests {
    use super::*;

    fn import(source: &str) -> PolyMesh {
        crate::obj::import_obj(source, &crate::obj::ImportOptions::default(), 1)
            .unwrap()
            .mesh
    }

    #[test]
    fn certified_triangle_count_matches_validated_physical_surfaces() {
        use crate::profile::{Profile, ProfileHole, ProfileShape};
        let triangle = import("v 0 0 0\nv 2 0 0\nv 0 2 0\nf 1 2 3\n");
        let quad = import("v 0 0 0\nv 2 0 0\nv 2 2 0\nv 0 2 0\nf 1 2 3 4\n");
        let concave = import("v 0 0 0\nv 2 0 0\nv 2 2 0\nv 1 1 0\nv 0 2 0\nf 1 2 3 4 5\n");
        let mut folded = quad.clone();
        let face = *folded.faces.keys().next().unwrap();
        let vertex = folded.faces[&face].vertices[2];
        folded.vertices.get_mut(&vertex).unwrap()[2] = 0.5;
        folded.faces.get_mut(&face).unwrap().quad_diagonal = Some(crate::QuadDiagonal::OneThree);
        folded
            .game_attributes
            .uv1
            .insert(face, vec![[0.25, 0.75]; 4]);
        folded
            .game_attributes
            .colors
            .insert(face, vec![[1., 0.5, 0.25, 1.]; 4]);
        let holed = crate::evaluate_reference(
            &crate::plan(
                &PolyMesh::default(),
                &crate::Operation::Primitive(crate::Primitive::Profile {
                    profile: Profile {
                        outer: ProfileShape::Rectangle {
                            center: [0.; 2],
                            size: [4.; 2],
                        },
                        holes: vec![ProfileHole {
                            name: "opening".into(),
                            shape: ProfileShape::Rectangle {
                                center: [0.; 2],
                                size: [2.; 2],
                            },
                        }],
                    },
                }),
            )
            .unwrap(),
        )
        .unwrap();
        let empty = ValidatedContactSurface::default();
        assert_eq!(empty.triangle_count(), 0);
        for (mesh, expected) in [
            (PolyMesh::default(), 0),
            (triangle, 1),
            (quad, 2),
            (concave, 3),
            (folded, 2),
            (holed, 8),
        ] {
            let before = mesh.clone();
            let proof = empty.validate_candidate(&mesh).unwrap();
            assert_eq!(proof.triangle_count(), expected);
            assert_eq!(
                proof.triangle_count(),
                crate::triangulate(&mesh).unwrap().mesh.triangles.len()
            );
            let next = proof.validate_candidate(&mesh).unwrap();
            assert_eq!(next.triangle_count(), expected);
            let rekeyed = proof.validate_triangulated_copy(&mesh).unwrap();
            assert_eq!(rekeyed.triangle_count(), expected);
            assert_eq!(mesh, before);
            assert_eq!(empty.triangle_count(), 0);
        }
    }

    fn assert_intersection_parity(proof: &ValidatedContactSurface, mesh: &PolyMesh) {
        match (crate::validate(mesh), proof.validate_candidate(mesh)) {
            (
                Err(ModelError::Intersection {
                    diagnostics: expected,
                    candidate_next_id: expected_next,
                }),
                Err(ModelError::Intersection {
                    diagnostics: actual,
                    candidate_next_id: actual_next,
                }),
            ) => {
                assert_eq!(actual, expected);
                assert_eq!(actual_next, expected_next);
            }
            (expected, actual) => panic!(
                "expected identical intersection rejection; full={:?}, certified={:?}",
                expected,
                actual.map(|_| ())
            ),
        }
    }

    #[test]
    fn empty_certificate_checks_contacts_and_rejected_candidates_do_not_seed_it() {
        let mesh =
            import("v 0 0 0\nv 2 0 0\nv 0 2 0\nv 3 0 1\nv 4 0 1\nv 3 1 1\nf 1 2 3\nf 4 5 6\n");
        let empty = ValidatedContactSurface::default();
        let proof = empty.validate_candidate(&mesh).unwrap();
        proof.validate_candidate(&mesh).unwrap();
        let mut candidate = mesh.clone();
        let vertices = candidate.faces.values().nth(1).unwrap().vertices.clone();
        for (v, p) in
            vertices
                .into_iter()
                .zip([[0.25, 0.25, -1.0], [0.75, 0.25, 1.0], [0.25, 0.75, 1.0]])
        {
            candidate.vertices.insert(v, p);
        }
        assert_intersection_parity(&empty, &candidate);
        assert!(empty.triangles.is_empty());
        assert_intersection_parity(&proof, &candidate);
        assert_intersection_parity(&proof, &candidate);
        assert_eq!(
            proof.triangles,
            proof.validate_candidate(&mesh).unwrap().triangles
        );
    }

    #[test]
    fn certificate_rechecks_changed_vertex_ids_at_identical_positions() {
        let mut mesh = import("v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3\nf 1 3 4\n");
        let proof = ValidatedContactSurface::default()
            .validate_candidate(&mesh)
            .unwrap();
        let first = mesh.faces.values().next().unwrap().vertices.clone();
        let face = *mesh.faces.keys().nth(1).unwrap();
        let mut vertices = mesh.faces[&face].vertices.clone();
        for v in &mut vertices {
            if first.contains(v) {
                let replacement = VertexId(mesh.next_id);
                mesh.next_id += 1;
                mesh.vertices.insert(replacement, mesh.vertices[v]);
                *v = replacement;
            }
        }
        mesh.faces.get_mut(&face).unwrap().vertices = vertices;
        crate::rebuild_edges(&mut mesh).unwrap();
        // The shared geometric edge is now contact between different IDs, so
        // the formerly allowed simplex must no longer exempt the intersection.
        assert_intersection_parity(&proof, &mesh);
    }

    #[test]
    fn certificate_rechecks_changed_declared_quad_diagonal() {
        let mut mesh = import(
            "v 0 0 0\nv 2 0 0\nv 2 2 0\nv 0 2 0\nv 0.875 0.875 0.125\nv 1.5 0.875 0.125\nv 0.875 1.5 0.125\nf 1 2 3 4\nf 5 6 7\n",
        );
        let face = *mesh.faces.keys().next().unwrap();
        let raised = mesh.faces[&face].vertices[2];
        mesh.vertices.get_mut(&raised).unwrap()[2] = 1.0;
        mesh.faces.get_mut(&face).unwrap().quad_diagonal = Some(crate::QuadDiagonal::ZeroTwo);
        let proof = ValidatedContactSurface::default()
            .validate_candidate(&mesh)
            .unwrap();
        // The alternate physical surface intersects the separate small triangle,
        // despite retaining every face ID, vertex ID and source coordinate.
        mesh.faces.get_mut(&face).unwrap().quad_diagonal = Some(crate::QuadDiagonal::OneThree);
        assert_intersection_parity(&proof, &mesh);
    }

    #[test]
    fn unchanged_contact_proof_still_checks_attributes_and_topology() {
        let mesh = import("v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n");
        let proof = ValidatedContactSurface::default()
            .validate_candidate(&mesh)
            .unwrap();
        let mut bad_attributes = mesh.clone();
        let face = *mesh.faces.keys().next().unwrap();
        bad_attributes.game_attributes.uv1.insert(face, vec![]);
        let mut bad_topology = mesh.clone();
        bad_topology.next_id = 0;
        for candidate in [bad_attributes, bad_topology] {
            let expected = crate::validate(&candidate).unwrap_err();
            let actual = proof.validate_candidate(&candidate).err().unwrap();
            assert_eq!(format!("{actual:?}"), format!("{expected:?}"));
        }
    }

    #[test]
    fn triangulated_copy_certificate_rekeys_exact_physical_triangles() {
        let source = import("v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3\nf 1 3 4\n");
        let proof = ValidatedContactSurface::default()
            .validate_candidate(&source)
            .unwrap();
        let mut renamed = source.clone();
        renamed.faces.clear();
        for face in source.faces.values() {
            let id = FaceId(crate::alloc(&mut renamed).unwrap());
            renamed.faces.insert(id, face.clone());
        }
        crate::validate(&renamed).unwrap();
        let rekeyed = proof.validate_triangulated_copy(&renamed).unwrap();
        assert_ne!(proof.triangles, rekeyed.triangles);
        let full = ValidatedContactSurface::default()
            .validate_candidate(&renamed)
            .unwrap();
        assert_eq!(rekeyed.triangles, full.triangles);
        assert_eq!(
            rekeyed.triangles,
            rekeyed.validate_candidate(&renamed).unwrap().triangles
        );
    }

    #[test]
    fn triangulated_copy_certificate_cannot_reuse_one_triangle_for_duplicates() {
        let mut mesh = import("v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n");
        let proof = ValidatedContactSurface::default()
            .validate_candidate(&mesh)
            .unwrap();
        let duplicate = mesh.faces.values().next().unwrap().clone();
        let id = FaceId(crate::alloc(&mut mesh).unwrap());
        mesh.faces.insert(id, duplicate);
        let expected = crate::validate(&mesh).unwrap_err();
        let actual = proof.validate_triangulated_copy(&mesh).err().unwrap();
        // The structural triangle validator rejects this duplicate before
        // contact matching. Rekeying must preserve that exact rejection too.
        assert!(matches!(expected, ModelError::Invalid(_)));
        assert_eq!(format!("{actual:?}"), format!("{expected:?}"));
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
    let mut triangles = validated_triangles_from_mesh(mesh)?;
    for triangle in &mut triangles {
        triangle.p = std::array::from_fn(|i| {
            positions
                .get(&triangle.vertices[i])
                .copied()
                .unwrap_or(triangle.p[i])
        });
        triangle.refresh_derived();
    }
    let index = SpatialIndex::from_triangles(triangles, false);
    check_binary64_surface(
        &index,
        "ideal surface contains a degenerate triangle",
        mesh.next_id,
    )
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
        .map(|&(face, vertices, p)| Triangle::new(p, [[0.; 3]; 3], vertices, face))
        .collect::<Vec<_>>();
    let index = SpatialIndex::from_triangles(triangles, false);
    check_binary64_surface(
        &index,
        "precise surface contains a degenerate triangle",
        mesh.next_id,
    )
}

/// Finite coordinates with unbiased exponents in [-200, 200] (and zero).
/// Each is an exact multiple of 2^-252, and differences have magnitude <2^202.
/// Nonzero products of differences, their error bounds, and any nonzero
/// cancellation remainder all fit normal binary64. This lets the existing
/// conservative projected determinant filter certify signs in the authored
/// domain. Subnormals and extreme exponents retain the integer witnesses.
fn projection_domain64(t: &Triangle) -> bool {
    t.p.iter().flatten().all(|v| {
        let exponent = (v.to_bits() >> 52) & 0x7ff;
        *v == 0. || (823..=1223).contains(&exponent)
    })
}

#[cfg(test)]
fn binary64_pair(
    a: &Triangle,
    b: &Triangle,
    ta: &[IPoint; 3],
    tb: &[IPoint; 3],
    filtered: bool,
) -> Option<IntersectionKind> {
    let shared = shared_identity_masks(&a.p, &b.p, &a.vertices, &b.vertices);
    if filtered && shared.is_some_and(|masks| projected_separation(a, b, masks, false)) {
        return None;
    }
    illegal_integer_pair_impl(ta, tb, &a.vertices, &b.vertices, shared)
}

fn ensure_precise_triangle(
    triangles: &[Triangle],
    unit_shift: &mut Option<u64>,
    precise: &mut [Option<[IPoint; 3]>],
    idx: usize,
) {
    if precise[idx].is_none() {
        let shift = *unit_shift.get_or_insert_with(|| {
            common_dyadic_shift64(triangles.iter().flat_map(|t| t.p.iter().flatten()))
        });
        precise[idx] = Some(
            triangles[idx]
                .p
                .map(|p| p.map(|v| scaled_dyadic64(v, shift))),
        );
    }
}

fn check_binary64_surface(
    index: &SpatialIndex,
    degenerate_message: &str,
    candidate_next_id: u64,
) -> Result<(), ModelError> {
    // This guard is a property of the actual binary64 coordinates. A single
    // out-of-range ordinate keeps the full surface on the integer path.
    let filtered = index.triangles.iter().all(projection_domain64);
    let mut unit_shift: Option<u64> = None;
    let mut precise: Vec<Option<[IPoint; 3]>> = vec![None; index.triangles.len()];
    for i in 0..index.triangles.len() {
        if filtered && represented_nondegenerate(&index.triangles[i]) {
            continue;
        }
        ensure_precise_triangle(&index.triangles, &mut unit_shift, &mut precise, i);
        let triangle = precise[i].as_ref().unwrap();
        if icross(
            &isub(&triangle[1], &triangle[0]),
            &isub(&triangle[2], &triangle[0]),
        )
        .iter()
        .all(zero)
        {
            return Err(invalid(degenerate_message));
        }
    }
    let mut diagnostics = Vec::new();
    index.visit_pairs(|a, b| {
        let tri_a = &index.triangles[a];
        let tri_b = &index.triangles[b];
        let shared = shared_identity_masks(&tri_a.p, &tri_b.p, &tri_a.vertices, &tri_b.vertices);
        if filtered && shared.is_some_and(|masks| projected_separation(tri_a, tri_b, masks, true)) {
            return false;
        }
        ensure_precise_triangle(&index.triangles, &mut unit_shift, &mut precise, a);
        ensure_precise_triangle(&index.triangles, &mut unit_shift, &mut precise, b);
        let ta = precise[a].as_ref().unwrap();
        let tb = precise[b].as_ref().unwrap();
        if let Some(kind) =
            illegal_integer_pair_impl(ta, tb, &tri_a.vertices, &tri_b.vertices, shared)
        {
            diagnostics.push(IntersectionDiagnostic {
                faces: [tri_a.face, tri_b.face],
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
            candidate_next_id,
        })
    }
}

/// Both contact validators prepare their triangles once, so every pair must
/// use a common unit. All nonzero coordinates are exact multiples of this
/// power of two. Incidence and degeneracy depend only on signs and equality.
#[cfg(test)]
fn contact_triangles64(triangles: &[Triangle]) -> Vec<[IPoint; 3]> {
    let shift = common_dyadic_shift64(triangles.iter().flat_map(|t| t.p.iter().flatten()));
    triangles
        .iter()
        .map(|t| t.p.map(|p| p.map(|v| scaled_dyadic64(v, shift))))
        .collect()
}

/// All supplied binary64 coordinates use one exact integer scale. Ignoring
/// either sign of zero keeps it valid for translated and subnormal geometry.
pub(crate) fn common_dyadic_shift64<'a>(values: impl Iterator<Item = &'a f64>) -> u64 {
    values
        .filter(|&&value| value != 0.)
        .map(|value| ((value.to_bits() >> 52) & 2047).saturating_sub(1))
        .min()
        .unwrap_or(0)
}

pub(crate) fn scaled_dyadic64(value: f64, unit_shift: u64) -> BigInt {
    if value == 0. {
        return BigInt::zero();
    }
    let bits = value.to_bits();
    let exponent = (bits >> 52) & 2047;
    let fraction = bits & 0x000f_ffff_ffff_ffff;
    let mantissa = if exponent == 0 {
        fraction
    } else {
        fraction | (1u64 << 52)
    };
    let shift = exponent.saturating_sub(1) - unit_shift;
    let integer = BigInt::from(mantissa) << shift as usize;
    if bits >> 63 != 0 { -integer } else { integer }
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

#[cfg(test)]
mod pair_preparation_tests {
    use super::*;

    fn represented_triangle(raw: [[f32; 3]; 3], vertices: [VertexId; 3]) -> Triangle {
        let p = raw.map(|p| p.map(f64::from));
        Triangle::new(p, raw, vertices, FaceId(1))
    }

    #[test]
    fn prepared_binary64_contact_coordinates_share_one_exact_unit_across_triangles() {
        let mut seed = 0xb0d4_982c_381e_dac1;
        for case in 0..1024 {
            let mut t = represented_triangle([[0.; 3]; 3], [VertexId(1), VertexId(2), VertexId(3)]);
            let make_point = |seed: &mut u64| {
                std::array::from_fn(|_| {
                    let bits = next(seed);
                    let exponent = if case % 2 == 0 {
                        case * 2
                    } else {
                        (bits >> 19) % 2047
                    };
                    f64::from_bits((bits & 0x800f_ffff_ffff_ffff) | (exponent << 52))
                })
            };
            t.p = std::array::from_fn(|_| make_point(&mut seed));
            let mut other =
                represented_triangle([[0.; 3]; 3], [VertexId(4), VertexId(5), VertexId(6)]);
            other.p = std::array::from_fn(|_| make_point(&mut seed));
            t.p[0][1] = -0.;
            if case % 7 == 0 {
                other.p[2] = [f64::from_bits(1), -f64::MAX, f64::MIN_POSITIVE];
            }
            let triangles = [t, other];
            let actual = contact_triangles64(&triangles);
            // The unit ratio can be recovered independently from any nonzero
            // coordinate; every other coordinate must obey that same ratio.
            let mut ratio = None;
            for (triangle, prepared) in triangles.iter().zip(actual) {
                for (&point, integer) in triangle.p.iter().flatten().zip(prepared.iter().flatten())
                {
                    let full = dyadic64(point);
                    if point != 0. && ratio.is_none() {
                        assert!(!zero(integer));
                        let factor = &full / integer;
                        assert!(factor > BigInt::from(0));
                        ratio = Some(factor);
                    }
                    if let Some(factor) = &ratio {
                        assert_eq!(integer * factor, full);
                    } else {
                        assert!(zero(integer) && zero(&full));
                    }
                }
            }
        }
    }

    #[test]
    fn contact_units_reconstruct_full_range_coordinates_bit_exactly() {
        let mut seed = 0x81e5_165d_8a00_129b;
        for i in 0..1024 {
            let mut coordinate = || {
                let bits = next(&mut seed) as u32;
                let exponent = if i % 2 == 0 {
                    i % 255
                } else {
                    (bits >> 11) % 255
                };
                f32::from_bits((bits & 0x807f_ffff) | (exponent << 23))
            };
            let mut a = std::array::from_fn(|_| std::array::from_fn(|_| coordinate()));
            let mut b = std::array::from_fn(|_| std::array::from_fn(|_| coordinate()));
            a[0][0] = -0.;
            b[0][0] = 0.;
            if i % 11 == 0 {
                a[1] = [f32::from_bits(1), f32::MIN_POSITIVE, -f32::MAX];
            }
            let shift = contact_unit_shift(&a, &b);
            for &value in a.iter().chain(&b).flatten() {
                assert_eq!(
                    contact_coordinate(value, shift) << shift as usize,
                    dyadic(value)
                );
            }
        }
        assert_eq!(contact_unit_shift(&[[0.; 3]; 3], &[[-0.; 3]; 3]), 0);
        assert_eq!(contact_unit_shift(&[[1.; 3]; 3], &[[-0.; 3]; 3]), 126);
    }

    fn compare_represented(a: &Triangle, b: &Triangle) {
        let expected = legacy_illegal_integer_pair(
            &a.raw.map(|p| p.map(dyadic)),
            &b.raw.map(|p| p.map(dyadic)),
            &a.vertices,
            &b.vertices,
        );
        assert_eq!(
            illegal_pair(a, b),
            expected,
            "a={:?}, b={:?}, av={:?}, bv={:?}",
            a.raw,
            b.raw,
            a.vertices,
            b.vertices
        );
    }

    #[test]
    fn planar_supporting_edges_require_strict_separation_except_shared_endpoints() {
        for axis in 0..3 {
            let flat = |u, v| {
                let mut p = [0.; 3];
                p[axis] = -0.;
                p[(axis + 1) % 3] = u;
                p[(axis + 2) % 3] = v;
                p
            };
            let tri = |points: [(f32, f32); 3], ids: [u64; 3]| {
                represented_triangle(points.map(|(u, v)| flat(u, v)), ids.map(VertexId))
            };
            let a = tri([(0., 0.), (4., 0.), (0., 4.)], [1, 2, 3]);
            for (coords, ids, separated) in [
                ([(3., 2.), (2., 3.), (4., 4.)], [4, 5, 6], true),
                ([(0., 4.), (3., 2.), (4., 4.)], [3, 5, 6], true),
                ([(0., 4.), (4., 0.), (4., 4.)], [3, 2, 6], true),
                ([(0., 4.), (4., 0.), (4., 4.)], [3, 5, 6], false),
                ([(2., 2.), (2., 3.), (4., 4.)], [4, 5, 6], false),
                ([(1., 1.), (2., 3.), (4., 4.)], [4, 5, 6], false),
                ([(2., 2.), (2., 2.), (4., 4.)], [4, 5, 6], false),
            ] {
                for reverse in [false, true] {
                    let mut coords = coords;
                    let mut ids = ids;
                    if reverse {
                        coords.swap(0, 2);
                        ids.swap(0, 2);
                    }
                    let b = tri(coords, ids);
                    assert_eq!(separated_projected_triangles(&a, &b), separated);
                    assert_eq!(separated_projected_triangles(&b, &a), separated);
                    compare_represented(&a, &b);
                    compare_represented(&b, &a);
                }
            }
        }
    }

    #[test]
    fn oblique_projection_only_accepts_disjoint_interiors_and_verified_identities() {
        for axis in 0..3 {
            let lift = |u: f32, v: f32, h: f32| {
                let mut p = [0.; 3];
                p[axis] = u * 0.125 + v * 0.25 + h;
                p[(axis + 1) % 3] = u;
                p[(axis + 2) % 3] = v;
                p
            };
            let tri = |xyz: [(f32, f32, f32); 3], ids: [u64; 3]| {
                represented_triangle(xyz.map(|(u, v, h)| lift(u, v, h)), ids.map(VertexId))
            };
            let a = tri([(0., 0., 0.), (4., 0., 0.), (0., 4., 0.)], [1, 2, 3]);
            for (points, ids, certified) in [
                ([(3., 2., 0.), (2., 3., 0.), (4., 4., 0.)], [4, 5, 6], true),
                (
                    [(3., 2., 0.25), (2., 3., -0.5), (4., 4., 0.)],
                    [4, 5, 6],
                    true,
                ),
                (
                    [(4., 0., 0.), (0., 4., 0.), (4., 4., 0.25)],
                    [2, 3, 6],
                    true,
                ),
                (
                    [(4., 0., 0.), (0., 4., 0.), (4., 4., 0.25)],
                    [2, 5, 6],
                    false,
                ),
                (
                    [(1., 1., 0.25), (2., 3., -0.5), (4., 4., 0.)],
                    [4, 5, 6],
                    false,
                ),
            ] {
                let b = tri(points, ids);
                assert_eq!(separated_projected_triangles(&a, &b), certified);
                compare_represented(&a, &b);
                compare_represented(&b, &a);
            }
        }
    }

    #[test]
    fn represented_certificates_match_exact_witnesses_on_exhaustive_small_grids() {
        for points in [
            (0..8)
                .map(|i| [(i & 1) as f32, ((i >> 1) & 1) as f32, ((i >> 2) & 1) as f32])
                .collect::<Vec<_>>(),
            (0..6)
                .map(|i| [(i % 3) as f32, (i / 3) as f32, 0.])
                .collect(),
        ] {
            let mut triangles = Vec::new();
            for i in 0..points.len() {
                for j in i + 1..points.len() {
                    for k in j + 1..points.len() {
                        triangles.push(represented_triangle(
                            [points[i], points[j], points[k]],
                            [VertexId(i as u64), VertexId(j as u64), VertexId(k as u64)],
                        ));
                    }
                }
            }
            for a in &triangles {
                for b in &triangles {
                    compare_represented(a, b);
                    let disjoint =
                        represented_triangle(b.raw, b.vertices.map(|id| VertexId(id.0 + 10)));
                    compare_represented(a, &disjoint);
                }
            }
        }
    }

    #[test]
    fn represented_certificates_match_exact_extreme_and_malformed_cases() {
        let mut seed = 0xc302_39dc_7bad_b1de;
        for case in 0..1024 {
            let exponent = [-140, -100, -30, 0, 30, 100][case % 6];
            let mut point = || {
                std::array::from_fn(|axis| {
                    let bits = next(&mut seed);
                    if case % 5 == 0 {
                        // Independent finite exponents exercise cancellation
                        // and the complete f32 dynamic range within one pair.
                        f32::from_bits(
                            (bits as u32 & 0x807f_ffff) | ((((bits >> 32) % 255) as u32) << 23),
                        )
                    } else if case % 4 == 0 && axis == case / 4 % 3 {
                        -0.
                    } else {
                        (((bits >> 32) % 33) as f64 * 0.25 - 4.) as f32 * 2f32.powi(exponent)
                    }
                })
            };
            let a = represented_triangle(
                [point(), point(), point()],
                [VertexId(1), VertexId(2), VertexId(3)],
            );
            let mut b = represented_triangle(
                [point(), point(), point()],
                [VertexId(4), VertexId(5), VertexId(6)],
            );
            for k in 0..case % 4 {
                b.raw[k] = a.raw[k];
                b.vertices[k] = a.vertices[k];
            }
            b = represented_triangle(b.raw, b.vertices);
            compare_represented(&a, &b);
            compare_represented(&b, &a);
            if case % 8 == 0 {
                b.vertices[0] = a.vertices[0]; // Deliberately inconsistent ID geometry.
                compare_represented(&a, &b);
                b.vertices[1] = b.vertices[0]; // Duplicate IDs must also defer.
                compare_represented(&a, &b);
            }
        }
        let a = represented_triangle(
            [[0., 0., 0.], [2., 0., 0.], [0., 2., 0.]],
            [VertexId(1), VertexId(2), VertexId(3)],
        );
        for gap in [f32::from_bits(1), -f32::from_bits(1), f32::MAX, -f32::MAX] {
            let b = represented_triangle(
                a.raw.map(|mut p| {
                    p[2] = gap;
                    p
                }),
                [VertexId(4), VertexId(5), VertexId(6)],
            );
            compare_represented(&a, &b);
        }
        for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut b = represented_triangle(a.raw, a.vertices);
            b.raw[0][0] = value;
            assert!(represented_shared_vertices(&a, &b).is_none());
        }
    }

    #[test]
    fn represented_certificates_cover_touching_bounds_and_support_planes() {
        let a = represented_triangle(
            [[0., 0., 0.], [2., 0., 0.], [0., 2., 0.]],
            [VertexId(1), VertexId(2), VertexId(3)],
        );
        let b = represented_triangle(
            [[0., -0., 0.], [0., -2., 0.], [2., 0., 0.]],
            [VertexId(1), VertexId(4), VertexId(2)],
        );
        let (sa, sb) = represented_shared_vertices(&a, &b).unwrap();
        assert!(touching_shared_simplex(&a, &b, sa, sb, false));
        compare_represented(&a, &b);
        let a = represented_triangle(
            [[0., 0., 0.], [2., 1., 1.], [1., 3., 2.]],
            [VertexId(1), VertexId(2), VertexId(3)],
        );
        let b = represented_triangle(
            [[0., 0., 0.], [2., 1., 1.], [1., -1., 3.]],
            [VertexId(1), VertexId(2), VertexId(4)],
        );
        let (sa, sb) = represented_shared_vertices(&a, &b).unwrap();
        assert!(!touching_shared_simplex(&a, &b, sa, sb, false));
        let ta = a.raw.map(|p| p.map(dyadic));
        let tb = b.raw.map(|p| p.map(dyadic));
        let plane = ContactPlane::new(&ta);
        let sides = std::array::from_fn(|k| plane.side(&ta[0], &tb[k]));
        assert!(supported_shared_simplex(&sides, sb));
        compare_represented(&a, &b);
    }

    #[test]
    fn projected_shared_edge_accepts_only_certified_opposite_sides() {
        let a = represented_triangle(
            [[0., 0., 0.], [3., 2., 0.], [0., 2., 0.]],
            [VertexId(1), VertexId(2), VertexId(3)],
        );
        for (opposite, expected) in [
            ([3., 0., 0.], true),
            ([3., 0., 1.], true),
            ([0., 1., 0.], false),
            ([1.5, 1., 0.], false),
        ] {
            let b = represented_triangle(
                [a.raw[1], opposite, a.raw[0]],
                [VertexId(2), VertexId(4), VertexId(1)],
            );
            let (sa, sb) = represented_shared_vertices(&a, &b).unwrap();
            assert_eq!(separated_across_shared_edge(&a, &b, sa, sb), expected);
            compare_represented(&a, &b);
            compare_represented(&b, &a);
        }
    }

    fn compare(
        a: &[IPoint; 3],
        b: &[IPoint; 3],
        av: &[VertexId; 3],
        bv: &[VertexId; 3],
    ) -> Option<IntersectionKind> {
        let expected = legacy_illegal_integer_pair(a, b, av, bv);
        let actual = illegal_integer_pair(a, b, av, bv);
        assert_eq!(actual, expected, "a={a:?}, b={b:?}, av={av:?}, bv={bv:?}");
        assert_eq!(
            illegal_integer_pair(b, a, bv, av),
            legacy_illegal_integer_pair(b, a, bv, av),
            "reversed pair: a={a:?}, b={b:?}, av={av:?}, bv={bv:?}",
        );
        actual
    }

    #[test]
    fn exact_support_preserves_binary64_identity_and_degeneracy_diagnostics() {
        // These points differ by one binary64 step which disappears in binary32.
        let next = 1f64.next_up();
        let a = [[0., 0., 0.], [1., 0., 0.], [0., 2., 0.]].map(|p| p.map(dyadic64));
        let av = [VertexId(1), VertexId(2), VertexId(3)];
        for (points, ids, masks) in [
            ([[0., 0., 0.], [1., 0., 0.], [0., 0., 1.]], [1, 2, 4], true),
            (
                [[0., 0., 0.], [next, 0., 0.], [0., 0., 1.]],
                [1, 2, 4],
                false,
            ),
            ([[0., 0., 0.], [1., 0., 0.], [0., 0., 1.]], [1, 1, 4], false),
            ([[0., 0., 0.], [1., 0., 0.], [0., 2., 0.]], [1, 2, 3], false),
            ([[0., 0., 0.], [1., 0., 0.], [2., 0., 0.]], [1, 2, 4], true),
            (
                [[0., 0., 0.], [1., 0., 0.], [0., 0., f64::from_bits(1)]],
                [1, 2, 4],
                true,
            ),
        ] {
            let b = points.map(|p| p.map(dyadic64));
            let bv = ids.map(VertexId);
            assert_eq!(shared_identity_masks(&a, &b, &av, &bv).is_some(), masks);
            compare(&a, &b, &av, &bv);
        }
    }

    #[test]
    fn prepared_pairs_preserve_known_witness_classes_and_binary64_gaps() {
        let a = [[0., 0., 0.], [2., 0., 0.], [0., 2., 0.]];
        let av = [VertexId(1), VertexId(2), VertexId(3)];
        let disjoint_ids = [VertexId(4), VertexId(5), VertexId(6)];
        let fixtures = [
            (a, av, Some(IntersectionKind::DuplicateTriangle)),
            (a, disjoint_ids, Some(IntersectionKind::CoplanarContact)),
            (
                [[0., 0., 0.], [0., -2., 0.], [2., 0., 0.]],
                [av[0], VertexId(4), av[1]],
                None,
            ),
            (
                [[0., 0., 0.], [1., 0.5, 0.], [2., 0., 0.]],
                [av[0], VertexId(4), av[1]],
                Some(IntersectionKind::AdjacentOverlap),
            ),
            (
                [[0.5, 0.5, -1.], [0.5, 0.5, 1.], [0.5, 1., 1.]],
                disjoint_ids,
                Some(IntersectionKind::NonCoplanarContact),
            ),
            (
                [[2., 2., 0.], [3., 2., 0.], [2., 3., 0.]],
                disjoint_ids,
                None,
            ),
        ];
        for exponent in [-1000, -30, 0, 700] {
            for (b, bv, expected) in fixtures {
                // Cycle coordinates through all exact projection choices.
                for axis in 0..3 {
                    let transform = |triangle: [[f64; 3]; 3]| {
                        triangle.map(|p| {
                            std::array::from_fn(|k| {
                                dyadic64(p[(k + axis) % 3] * 2f64.powi(exponent))
                            })
                        })
                    };
                    assert_eq!(compare(&transform(a), &transform(b), &av, &bv), expected);
                }
            }
        }
        for gap in [f64::from_bits(1), 2f64.powi(-1000), 2f64.powi(-100)] {
            let b = a.map(|mut p| {
                p[2] = gap;
                p
            });
            assert_eq!(
                compare(
                    &a.map(|p| p.map(dyadic64)),
                    &b.map(|p| p.map(dyadic64)),
                    &av,
                    &disjoint_ids
                ),
                None,
            );
        }
    }

    fn next(seed: &mut u64) -> u64 {
        *seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        *seed
    }

    fn deterministic_pairs(binary64: bool) {
        let mut seed = 0x2c34_78ab_5e91_06df;
        for case in 0..256 {
            let exponent = if binary64 {
                [-1000, -40, 0, 700][case % 4]
            } else {
                [-140, -30, 0, 100][case % 4]
            };
            let mut point = || {
                std::array::from_fn(|axis| {
                    let bits = next(&mut seed);
                    let value = if case % 3 == 0 && axis == (case / 3) % 3 {
                        0.
                    } else {
                        ((bits >> 32) % 33) as f64 * 0.25 - 4.
                    };
                    let value = value * 2f64.powi(exponent);
                    if binary64 {
                        dyadic64(value)
                    } else {
                        dyadic(value as f32)
                    }
                })
            };
            let a = [point(), point(), point()];
            let mut b = [point(), point(), point()];
            let av = [VertexId(1), VertexId(2), VertexId(3)];
            let mut bv = [VertexId(4), VertexId(5), VertexId(6)];
            // Exercise every allowed shared simplex, with exact coordinate identity.
            let shared = case % 4;
            b[..shared].clone_from_slice(&a[..shared]);
            bv[..shared].copy_from_slice(&av[..shared]);
            if [&a, &b].iter().any(|t| {
                icross(&isub(&t[1], &t[0]), &isub(&t[2], &t[0]))
                    .iter()
                    .all(zero)
            }) {
                continue;
            }
            compare(&a, &b, &av, &bv);
            b.swap(1, 2);
            bv.swap(1, 2);
            compare(&a, &b, &av, &bv);
        }
    }

    #[test]
    fn prepared_pairs_match_legacy_on_deterministic_binary32_domains() {
        deterministic_pairs(false);
    }

    #[test]
    fn prepared_pairs_match_legacy_on_deterministic_binary64_domains() {
        deterministic_pairs(true);
    }

    #[test]
    fn tilted_support_planes_certify_true_gaps_and_keep_physical_contact() {
        fn triangle(p: [[f64; 3]; 3], ids: [u64; 3]) -> Triangle {
            Triangle::new(p, [[0.; 3]; 3], ids.map(VertexId), FaceId(1))
        }
        let a = triangle([[0., 0., 0.], [2., 0., 2.], [0., 2., 2.]], [1, 2, 3]);
        for delta in [1. / 16., -1. / 16., 2f64.powi(-37), -2f64.powi(-37)] {
            let mut b = triangle(a.p.map(|p| [p[0], p[1], p[2] + delta]), [4, 5, 6]);
            assert!(a.bounds.overlaps(b.bounds));
            assert!(!separated_projected_triangles(&a, &b));
            assert!(supported_by_plane(&a, &b, [false; 3], false));
            let ta = a.p.map(|p| p.map(dyadic64));
            let tb = b.p.map(|p| p.map(dyadic64));
            assert_eq!(
                binary64_pair(&a, &b, &ta, &tb, true),
                legacy_illegal_integer_pair(&ta, &tb, &a.vertices, &b.vertices)
            );
            b.p[0][2] = -delta;
            b.refresh_derived();
            let tb = b.p.map(|p| p.map(dyadic64));
            assert!(!supported_by_plane(&a, &b, [false; 3], false));
            assert!(binary64_pair(&a, &b, &ta, &tb, true).is_some());
        }
        let near = triangle(a.p.map(|p| [p[0], p[1], p[2] + 2f64.powi(-51)]), [4, 5, 6]);
        assert!(!supported_by_plane(&a, &near, [false; 3], false));
        let ta = a.p.map(|p| p.map(dyadic64));
        let tb = near.p.map(|p| p.map(dyadic64));
        assert_eq!(binary64_pair(&a, &near, &ta, &tb, true), None);
        assert_eq!(
            legacy_illegal_integer_pair(&ta, &tb, &a.vertices, &near.vertices),
            None
        );
        let b = triangle([a.p[0], a.p[1], [0., 2., 2.25]], [1, 2, 6]);
        assert!(supported_by_plane(&a, &b, [true, true, false], false));
        let overlap = triangle([a.p[0], a.p[1], [0.5, 0.5, 1.]], [1, 2, 6]);
        assert!(!supported_by_plane(
            &a,
            &overlap,
            [true, true, false],
            false
        ));
        let ta = a.p.map(|p| p.map(dyadic64));
        let tb = overlap.p.map(|p| p.map(dyadic64));
        assert!(binary64_pair(&a, &overlap, &ta, &tb, true).is_some());
    }

    #[test]
    fn canonical_binary64_projection_matches_original_integer_witnesses() {
        fn t(p: [[f64; 3]; 3], ids: [u64; 3]) -> Triangle {
            Triangle::new(p, [[0.; 3]; 3], ids.map(VertexId), FaceId(1))
        }
        fn check(a: &Triangle, b: &Triangle) {
            let ta = a.p.map(|p| p.map(dyadic64));
            let tb = b.p.map(|p| p.map(dyadic64));
            let expected = legacy_illegal_integer_pair(&ta, &tb, &a.vertices, &b.vertices);
            let filtered = projection_domain64(a) && projection_domain64(b);
            assert_eq!(binary64_pair(a, b, &ta, &tb, filtered), expected);
        }
        let seed_points = [[0., 0., 0.], [2., 0., 0.], [0., 2., 0.]];
        let mut seed = 0x31d5_02b6_09d3_4d2c;
        for case in 0..512 {
            let exponent = [-1000, -201, -200, -80, 0, 80, 199, 201][case % 8];
            let scale = 2f64.powi(exponent);
            let mut pos = || {
                std::array::from_fn(|k| {
                    let bits = next(&mut seed);
                    let v = if k == 2 && case % 3 == 0 {
                        0.
                    } else {
                        ((bits >> 33) % 31) as f64 / 6. - 2.
                    };
                    v * scale
                })
            };
            let a = t([pos(), pos(), pos()], [1, 2, 3]);
            let mut b = t([pos(), pos(), pos()], [4, 5, 6]);
            for k in 0..case % 4 {
                b.p[k] = a.p[k];
                b.vertices[k] = a.vertices[k];
            }
            if case % 5 == 1 && case % 4 > 0 {
                b.p[0][0] = b.p[0][0].next_up();
            }
            b.refresh_derived();
            check(&a, &b);
            check(&b, &a);
        }
        for value in [
            f64::from_bits(1),
            2f64.powi(-201),
            2f64.powi(-200),
            2f64.powi(200),
            2f64.powi(201),
        ] {
            let a = t(seed_points, [1, 2, 3]);
            let b = t(
                seed_points.map(|mut p| {
                    p[2] = value;
                    p
                }),
                [4, 5, 6],
            );
            assert_eq!(
                projection_domain64(&b),
                (2f64.powi(-200)..=2f64.powi(200)).contains(&value)
            );
            check(&a, &b);
        }
        // True coplanar contact persists between different IDs separated by
        // one f64 ULP along one edge; a binary32 conversion would lose it.
        let almost = 2.0_f64.next_down();
        let a = t(seed_points, [1, 2, 3]);
        for (x, contact) in [(almost, true), (2., true), (2.0_f64.next_up(), false)] {
            let b = t([[x, 0., 0.], [3., 0., 0.], [x, 1., 0.]], [4, 5, 6]);
            check(&a, &b);
            let ta = a.p.map(|p| p.map(dyadic64));
            let tb = b.p.map(|p| p.map(dyadic64));
            assert_eq!(binary64_pair(&a, &b, &ta, &tb, true).is_some(), contact);
        }
    }

    fn legacy_illegal_integer_pair(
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
                } else if !zero(&sp)
                    && !zero(&sq)
                    && (sp > BigInt::from(0)) != (sq > BigInt::from(0))
                {
                    let hit = segment_plane(p, q, &sp, &sq);
                    if inside(second, &hit) && bad(&hit) {
                        return Some(kind(coplanar, shared.len()));
                    }
                }
            }
        }
        None
    }

    fn grid_mesh(cols: usize, rows: usize, z_offset: f32, shift_x: f32) -> PolyMesh {
        let mut mesh = PolyMesh::default();
        let mut verts = Vec::with_capacity((cols + 1) * (rows + 1));
        for y in 0..=rows {
            for x in 0..=cols {
                let id =
                    crate::add_vertex(&mut mesh, [x as f32 + shift_x, y as f32, z_offset]).unwrap();
                verts.push(id);
            }
        }
        let stride = cols + 1;
        for y in 0..rows {
            for x in 0..cols {
                let v00 = verts[y * stride + x];
                let v10 = verts[y * stride + x + 1];
                let v11 = verts[(y + 1) * stride + x + 1];
                let v01 = verts[(y + 1) * stride + x];
                crate::add_face(
                    &mut mesh,
                    vec![v00, v10, v11],
                    vec![[0., 0.], [1., 0.], [1., 1.]],
                    0,
                )
                .unwrap();
                crate::add_face(
                    &mut mesh,
                    vec![v00, v11, v01],
                    vec![[0., 0.], [1., 1.], [0., 1.]],
                    0,
                )
                .unwrap();
            }
        }
        crate::rebuild_edges(&mut mesh).unwrap();
        mesh
    }

    #[test]
    fn parallel_intersections_match_serial_on_clean_and_intersecting_high_triangle_meshes() {
        // Clean mesh: 18x18 grid = 648 triangles (>= 512).
        let clean = grid_mesh(18, 18, 0.0, 0.0);
        let clean_index = SpatialIndex::new(&clean).unwrap();
        assert!(clean_index.triangle_count() >= 512);
        let (serial_diags, serial_pairs) = clean_index.intersections_serial().unwrap();
        assert!(serial_diags.is_empty());
        assert!(serial_pairs > 0);
        for threads in [2, 4, 8] {
            let (par_diags, par_pairs) = clean_index.intersections_parallel(threads).unwrap();
            assert_eq!(par_pairs, serial_pairs);
            assert_eq!(par_diags, serial_diags);
        }
        assert_eq!(clean_index.intersections().unwrap(), serial_diags);

        // Intersecting mesh (< 64 hits): 18x18 grid + 5 crossing triangles (653 triangles >= 512).
        let mut intersecting = clean.clone();
        for k in 0..5 {
            let x = 2.5 + k as f32 * 3.0;
            let y = 2.5 + k as f32 * 2.0;
            let a = crate::add_vertex(&mut intersecting, [x, y, -1.0]).unwrap();
            let b = crate::add_vertex(&mut intersecting, [x + 1.5, y, 1.0]).unwrap();
            let c = crate::add_vertex(&mut intersecting, [x, y + 1.5, 1.0]).unwrap();
            crate::add_face(
                &mut intersecting,
                vec![a, b, c],
                vec![[0., 0.], [1., 0.], [0., 1.]],
                0,
            )
            .unwrap();
        }
        crate::rebuild_edges(&mut intersecting).unwrap();
        let hit_index = SpatialIndex::new(&intersecting).unwrap();
        assert!(hit_index.triangle_count() >= 512);
        let (serial_diags, serial_pairs) = hit_index.intersections_serial().unwrap();
        assert!(!serial_diags.is_empty());
        assert!(serial_diags.len() < MAX_DIAGNOSTICS);
        for threads in [2, 4, 8] {
            let (par_diags, par_pairs) = hit_index.intersections_parallel(threads).unwrap();
            assert_eq!(par_pairs, serial_pairs);
            assert_eq!(par_diags, serial_diags);
        }
        assert_eq!(hit_index.intersections().unwrap(), serial_diags);

        // Heavily intersecting mesh (> 64 hits): two overlapping coplanar 18x18 grids (1296 tris).
        let mut dense = clean;
        let second = grid_mesh(18, 18, 0.0, 0.5);
        let mut remap = std::collections::BTreeMap::new();
        for (&old_v, &pos) in &second.vertices {
            let new_v = crate::add_vertex(&mut dense, pos).unwrap();
            remap.insert(old_v, new_v);
        }
        for face in second.faces.values() {
            let verts = face.vertices.iter().map(|v| remap[v]).collect();
            crate::add_face(&mut dense, verts, face.corner_uvs.clone(), face.material).unwrap();
        }
        crate::rebuild_edges(&mut dense).unwrap();
        let dense_index = SpatialIndex::new(&dense).unwrap();
        assert!(dense_index.triangle_count() >= 512);
        let (serial_diags, serial_pairs) = dense_index.intersections_serial().unwrap();
        assert_eq!(serial_diags.len(), MAX_DIAGNOSTICS);
        for threads in [2, 4, 8] {
            let (par_diags, par_pairs) = dense_index.intersections_parallel(threads).unwrap();
            assert_eq!(par_pairs, serial_pairs);
            assert_eq!(par_diags, serial_diags);
        }
        assert_eq!(dense_index.intersections().unwrap(), serial_diags);
    }

    fn brute_ray_cast(
        index: &SpatialIndex,
        origin: [f64; 3],
        direction: [f64; 3],
    ) -> Option<SurfaceHit> {
        let scale = direction.iter().copied().map(f64::abs).fold(0., f64::max);
        let d = direction.map(|v| v / scale);
        let length = dot(d, d).sqrt();
        let d = d.map(|v| v / length);
        let mut best: Option<SurfaceHit> = None;
        for (i, tri) in index.triangles.iter().enumerate() {
            if let Some(distance) = ray_triangle(tri.p, origin, d) {
                let hit = SurfaceHit {
                    face: tri.face,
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
        best
    }

    fn brute_nearest(index: &SpatialIndex, point: [f64; 3]) -> Option<SurfaceHit> {
        let mut best: Option<SurfaceHit> = None;
        for (i, tri) in index.triangles.iter().enumerate() {
            let (closest, boundary_fallback) = nearest_triangle(tri.p, point);
            let distance = dot(sub(closest, point), sub(closest, point)).sqrt();
            let hit = SurfaceHit {
                face: tri.face,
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
        best
    }

    #[test]
    fn optimized_ray_cast_nearest_and_batches_match_bruteforce_on_large_mesh() {
        // 24x24 quad grid split into 1,152 triangles (> 1,000 triangles).
        let mesh = grid_mesh(24, 24, 0.0, 0.0);
        let index = SpatialIndex::new(&mesh).unwrap();
        assert!(index.triangle_count() >= 1000);

        let mut state = 0x517c_c1b7_2722_0a95u64;
        let mut next_unit = || -> f64 {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((state >> 11) as f64) / ((1u64 << 53) as f64)
        };

        // Build 160 diverse rays: hits, misses, axis-aligned zeros, edge/vertex hits.
        let mut rays = Vec::with_capacity(160);
        for k in 0..40 {
            let x = (k % 24) as f64 + 0.5;
            let y = (k / 24) as f64 * 12.0 + 0.5;
            rays.push(([x, y, 5.0], [0.0, 0.0, -1.0]));
        }
        for k in 0..40 {
            // Exact grid vertex / shared edge tie-breaks.
            let x = (k % 20 + 1) as f64;
            let y = ((k / 20) * 10 + 1) as f64;
            rays.push(([x, y, 3.0], [0.0, 0.0, -1.0]));
        }
        for _ in 0..80 {
            let ox = next_unit() * 28.0 - 2.0;
            let oy = next_unit() * 28.0 - 2.0;
            let oz = next_unit() * 10.0 - 3.0;
            let dx = next_unit() * 2.0 - 1.0;
            let dy = next_unit() * 2.0 - 1.0;
            let dz = next_unit() * 2.0 - 1.0;
            rays.push(([ox, oy, oz], [dx, dy, if dz == 0.0 { -1.0 } else { dz }]));
        }

        let serial_rays: Vec<Option<SurfaceHit>> = rays
            .iter()
            .map(|&(o, d)| {
                let got = index.ray_cast(o, d).unwrap();
                let expected = brute_ray_cast(&index, o, d);
                assert_eq!(got, expected, "ray mismatch for origin={o:?} dir={d:?}");
                got
            })
            .collect();
        assert!(serial_rays.iter().any(Option::is_some));
        assert!(serial_rays.iter().any(Option::is_none));

        let batch_rays = index.ray_cast_batch(&rays).unwrap();
        assert_eq!(batch_rays, serial_rays);
        // Also exercise the < 64 serial fallback path.
        assert_eq!(
            index.ray_cast_batch(&rays[..16]).unwrap(),
            serial_rays[..16]
        );

        // Error propagation parity in ray_cast_batch.
        let mut bad_rays = rays.clone();
        bad_rays[70] = ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
        assert!(index.ray_cast_batch(&bad_rays).is_err());

        // Build 160 diverse query points for nearest / nearest_batch.
        let mut points = Vec::with_capacity(160);
        for k in 0..40 {
            // Exact vertices & edges (zero-distance and tie-break queries).
            let x = (k % 20 + 1) as f64;
            let y = ((k / 20) * 10 + 1) as f64;
            points.push([x, y, 0.0]);
        }
        for _ in 0..120 {
            let px = next_unit() * 32.0 - 4.0;
            let py = next_unit() * 32.0 - 4.0;
            let pz = next_unit() * 12.0 - 6.0;
            points.push([px, py, pz]);
        }

        let serial_nearest: Vec<Option<SurfaceHit>> = points
            .iter()
            .map(|&p| {
                let got = index.nearest(p).unwrap();
                let expected = brute_nearest(&index, p);
                assert_eq!(got, expected, "nearest mismatch for point={p:?}");
                got
            })
            .collect();
        assert!(serial_nearest.iter().all(Option::is_some));

        let batch_nearest = index.nearest_batch(&points).unwrap();
        assert_eq!(batch_nearest, serial_nearest);
        assert_eq!(
            index.nearest_batch(&points[..16]).unwrap(),
            serial_nearest[..16]
        );

        let mut bad_points = points.clone();
        bad_points[75] = [f64::NAN, 0.0, 0.0];
        assert!(index.nearest_batch(&bad_points).is_err());
    }
}
