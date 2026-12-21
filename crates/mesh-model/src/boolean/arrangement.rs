//! Exact local triangle mesh arrangement engine (binary & single-pass N-ary).
//!
//! 1. Builds a deterministic BVH over all operand triangles to find ONLY overlapping
//!    cross-mesh triangle pairs (`O((N + K) log N)`). Untouched triangles (~95% of large
//!    meshes) are never split and keep 100% original vertices and attributes.
//! 2. Computes exact transverse and coplanar triangle-triangle intersection points/segments
//!    stored symbolically in [`ImplicitArena`].
//! 3. Resolves segment-segment crossings (`Tpi` / `CoplanarCross`) and collinear splits per
//!    intersected triangle, then runs exact 2D Constrained Delaunay Triangulation (`cdt2d`)
//!    in parallel (gated on non-wasm32) with deterministic gather.
//! 4. Deduplicates coplanar overlapping sub-triangles into canonical [`ArrangementFacet`]s.

use super::cdt2d::triangulate_triangle_pslg;
use super::implicit::{ExactHomo, ImplicitArena};
use crate::{FaceId, FaceShading, ModelError, PolyMesh, face_triangles, unsupported};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

/// Maximum input triangles per operand supported by the exact local arrangement engine.
pub const MAX_ARRANGEMENT_TRIANGLES: usize = 100_000;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Aabb64 {
    pub(crate) lo: [f64; 3],
    pub(crate) hi: [f64; 3],
}

impl Aabb64 {
    pub(crate) fn from_tri(p: [[f64; 3]; 3]) -> Self {
        Self {
            lo: std::array::from_fn(|k| p[0][k].min(p[1][k]).min(p[2][k])),
            hi: std::array::from_fn(|k| p[0][k].max(p[1][k]).max(p[2][k])),
        }
    }

    pub(crate) fn merge(self, other: Self) -> Self {
        Self {
            lo: std::array::from_fn(|k| self.lo[k].min(other.lo[k])),
            hi: std::array::from_fn(|k| self.hi[k].max(other.hi[k])),
        }
    }

    #[inline]
    pub(crate) fn overlaps(self, other: Self) -> bool {
        self.lo[0] <= other.hi[0]
            && other.lo[0] <= self.hi[0]
            && self.lo[1] <= other.hi[1]
            && other.lo[1] <= self.hi[1]
            && self.lo[2] <= other.hi[2]
            && other.lo[2] <= self.hi[2]
    }

    #[inline]
    pub(crate) fn diag_len(self) -> f64 {
        let dx = self.hi[0] - self.lo[0];
        let dy = self.hi[1] - self.lo[1];
        let dz = self.hi[2] - self.lo[2];
        (dx * dx + dy * dy + dz * dz).sqrt()
    }

    /// Conservative ray-AABB hit test for ray `o + t * d` (`t >= 0`).
    /// Expands AABB slightly by 16*EPS to guarantee zero false negatives for exact rays.
    #[inline]
    pub(crate) fn ray_may_hit(self, o: [f64; 3], d: [f64; 3]) -> bool {
        let mut t_enter = 0.0f64;
        let mut t_exit = f64::INFINITY;
        for k in 0..3 {
            let scale = self.lo[k]
                .abs()
                .max(self.hi[k].abs())
                .max(o[k].abs())
                .max(1.0);
            let pad = 32.0 * f64::EPSILON * scale;
            let lo = self.lo[k] - pad;
            let hi = self.hi[k] + pad;
            if d[k] == 0.0 {
                if o[k] < lo || o[k] > hi {
                    return false;
                }
            } else {
                let inv = 1.0 / d[k];
                let t0 = (lo - o[k]) * inv;
                let t1 = (hi - o[k]) * inv;
                let t_min = t0.min(t1);
                let t_max = t0.max(t1);
                if !t_min.is_finite() || !t_max.is_finite() {
                    return true;
                }
                t_enter = t_enter.max(t_min);
                t_exit = t_exit.min(t_max);
                if t_enter > t_exit {
                    return false;
                }
            }
        }
        true
    }
}

#[derive(Clone, Debug)]
struct BvhNode {
    bounds: Aabb64,
    /// When `count > 0`, leaf covering `indices[left_or_start .. left_or_start + count]`.
    /// When `count == 0`, internal node with children `left_or_start` and `right`.
    left_or_start: usize,
    right: usize,
    count: usize,
}

/// Compact deterministic median-split BVH over triangle indices.
pub(crate) struct TriBvh {
    nodes: Vec<BvhNode>,
    indices: Vec<usize>,
}

impl TriBvh {
    pub(crate) fn build(tri_indices: Vec<usize>, bounds: &[Aabb64]) -> Self {
        let mut bvh = Self {
            nodes: Vec::with_capacity(tri_indices.len().saturating_mul(2).max(1)),
            indices: tri_indices,
        };
        if !bvh.indices.is_empty() {
            let len = bvh.indices.len();
            bvh.build_node(0, len, bounds);
        }
        bvh
    }

    fn build_node(&mut self, start: usize, end: usize, bounds: &[Aabb64]) -> usize {
        let mut node_bounds = bounds[self.indices[start]];
        for &idx in &self.indices[start + 1..end] {
            node_bounds = node_bounds.merge(bounds[idx]);
        }
        let count = end - start;
        let node_idx = self.nodes.len();
        if count <= 8 {
            self.nodes.push(BvhNode {
                bounds: node_bounds,
                left_or_start: start,
                right: 0,
                count,
            });
            return node_idx;
        }
        let mut axis = 0usize;
        let mut max_ext = node_bounds.hi[0] - node_bounds.lo[0];
        for k in 1..3 {
            let ext = node_bounds.hi[k] - node_bounds.lo[k];
            if ext > max_ext {
                max_ext = ext;
                axis = k;
            }
        }
        let mid = start + count / 2;
        self.indices[start..end].sort_by(|&a, &b| {
            let ca = bounds[a].lo[axis] + bounds[a].hi[axis];
            let cb = bounds[b].lo[axis] + bounds[b].hi[axis];
            ca.total_cmp(&cb).then_with(|| a.cmp(&b))
        });
        self.nodes.push(BvhNode {
            bounds: node_bounds,
            left_or_start: 0,
            right: 0,
            count: 0,
        });
        let left = self.build_node(start, mid, bounds);
        let right = self.build_node(mid, end, bounds);
        self.nodes[node_idx].left_or_start = left;
        self.nodes[node_idx].right = right;
        node_idx
    }

    /// Collect all overlapping index pairs `(a, b)` between `self` and `other` (`a` from `self`, `b` from `other`).
    pub(crate) fn query_cross_pairs(
        &self,
        other: &Self,
        bounds: &[Aabb64],
        out: &mut Vec<(usize, usize)>,
    ) {
        if self.nodes.is_empty() || other.nodes.is_empty() {
            return;
        }
        let mut stack = vec![(0usize, 0usize)];
        while let Some((na, nb)) = stack.pop() {
            let a = &self.nodes[na];
            let b = &other.nodes[nb];
            if !a.bounds.overlaps(b.bounds) {
                continue;
            }
            match (a.count > 0, b.count > 0) {
                (true, true) => {
                    for &ia in &self.indices[a.left_or_start..a.left_or_start + a.count] {
                        let ba = bounds[ia];
                        for &ib in &other.indices[b.left_or_start..b.left_or_start + b.count] {
                            if ba.overlaps(bounds[ib]) {
                                out.push((ia, ib));
                            }
                        }
                    }
                }
                (true, false) => {
                    stack.push((na, b.right));
                    stack.push((na, b.left_or_start));
                }
                (false, true) => {
                    stack.push((a.right, nb));
                    stack.push((a.left_or_start, nb));
                }
                (false, false) => {
                    if a.bounds.diag_len() >= b.bounds.diag_len() {
                        stack.push((a.right, nb));
                        stack.push((a.left_or_start, nb));
                    } else {
                        stack.push((na, b.right));
                        stack.push((na, b.left_or_start));
                    }
                }
            }
        }
    }

    /// Collect all candidate triangle indices whose AABB may intersect ray `o + t*d` (`t >= 0`).
    pub(crate) fn query_ray(&self, o: [f64; 3], d: [f64; 3], out: &mut Vec<usize>) {
        out.clear();
        if self.nodes.is_empty() {
            return;
        }
        let mut stack = vec![0usize];
        while let Some(ni) = stack.pop() {
            let node = &self.nodes[ni];
            if !node.bounds.ray_may_hit(o, d) {
                continue;
            }
            if node.count > 0 {
                out.extend_from_slice(
                    &self.indices[node.left_or_start..node.left_or_start + node.count],
                );
            } else {
                stack.push(node.right);
                stack.push(node.left_or_start);
            }
        }
    }

    /// Return all triangle indices stored in this BVH.
    pub(crate) fn all_indices(&self) -> &[usize] {
        &self.indices
    }
}

/// One triangulated input face triangle from operand `mesh_idx`.
#[derive(Clone, Debug)]
pub(crate) struct InputTri {
    pub(crate) mesh_idx: usize,
    pub(crate) face_id: FaceId,
    pub(crate) verts: [u32; 3],
    pub(crate) uv0: [[f32; 2]; 3],
    pub(crate) uv1: Option<[[f32; 2]; 3]>,
    pub(crate) colors: Option<[[f32; 4]; 3]>,
    pub(crate) material: u32,
    pub(crate) shading: FaceShading,
    pub(crate) axes: [usize; 2],
    pub(crate) bounds: Aabb64,
}

/// One original operand triangle contributing to a canonical [`ArrangementFacet`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct FacetContribution {
    pub(crate) mesh_idx: usize,
    pub(crate) input_tri_idx: usize,
    /// `true` if `input_tri` has the same winding orientation as `ArrangementFacet::verts`.
    pub(crate) same_orientation: bool,
}

/// Canonical sub-triangle in the conforming exact mesh arrangement.
#[derive(Clone, Debug)]
pub(crate) struct ArrangementFacet {
    pub(crate) verts: [u32; 3],
    pub(crate) contributors: Vec<FacetContribution>,
}

/// Complete conforming exact arrangement over `mesh_count` operands.
pub(crate) struct Arrangement {
    pub(crate) arena: ImplicitArena,
    pub(crate) input_tris: Vec<InputTri>,
    pub(crate) operand_bvhs: Vec<TriBvh>,
    pub(crate) facets: Vec<ArrangementFacet>,
    pub(crate) untouched_triangles: usize,
    pub(crate) split_triangles: usize,
}

#[derive(Clone, Copy, Debug)]
struct RawSegment {
    u: u32,
    v: u32,
    /// When the segment arose from transverse intersection with `other_tri`, stores `Some(other_tri)`.
    /// When it arose from a coplanar triangle's edge, stores `None`.
    source_tri: Option<usize>,
}

/// Dominant 2D projection axes for triangle `(p0, p1, p2)` choosing the two axes perpendicular
/// to the largest component of the exact/f64 triangle normal.
pub(crate) fn dominant_axes(p0: [f64; 3], p1: [f64; 3], p2: [f64; 3]) -> [usize; 2] {
    let u = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
    let v = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
    let nx = (u[1] * v[2] - u[2] * v[1]).abs();
    let ny = (u[2] * v[0] - u[0] * v[2]).abs();
    let nz = (u[0] * v[1] - u[1] * v[0]).abs();
    if nz >= nx && nz >= ny {
        [0, 1]
    } else if nx >= ny {
        [1, 2]
    } else {
        [2, 0]
    }
}

/// Choose valid non-degenerate 2D projection axes for triangle `verts` using exact `orient2d`.
fn exact_dominant_axes(arena: &ImplicitArena, verts: [u32; 3]) -> Option<[usize; 2]> {
    let p0 = arena.eval_f64(verts[0]);
    let p1 = arena.eval_f64(verts[1]);
    let p2 = arena.eval_f64(verts[2]);
    let preferred = dominant_axes(p0, p1, p2);
    if arena.orient2d(verts[0], verts[1], verts[2], preferred) != 0 {
        return Some(preferred);
    }
    [[0, 1], [1, 2], [2, 0]]
        .into_iter()
        .find(|&cand| cand != preferred && arena.orient2d(verts[0], verts[1], verts[2], cand) != 0)
}

/// Build the exact local mesh arrangement for `operands` (`operands.len() >= 2`).
pub(crate) fn build_arrangement(operands: &[&PolyMesh]) -> Result<Arrangement, ModelError> {
    if operands.len() < 2 {
        return Err(unsupported(
            "Boolean arrangement requires at least 2 operands",
        ));
    }

    // 1. Collect all explicit vertex coordinates across all operands to compute shared dyadic shift.
    let mut raw_positions = Vec::new();
    for m in operands {
        if m.faces.is_empty() || m.vertices.is_empty() {
            return Err(unsupported("Boolean arrangement requires non-empty meshes"));
        }
        for &p in m.vertices.values() {
            if p.iter().any(|c| !c.is_finite()) {
                return Err(unsupported(
                    "Boolean arrangement requires finite vertex coordinates",
                ));
            }
            raw_positions.push(p);
        }
    }
    let mut arena = ImplicitArena::new(&raw_positions);

    // 2. Triangulate every input mesh deterministically into `InputTri` records.
    let mut input_tris = Vec::new();
    let mut per_mesh_indices: Vec<Vec<usize>> = vec![Vec::new(); operands.len()];
    for (mesh_idx, m) in operands.iter().enumerate() {
        let mut mesh_tri_count = 0usize;
        for (&face_id, face) in &m.faces {
            let tris = face_triangles(m, face)?;
            let uv1_face = m.game_attributes.uv1.get(&face_id);
            let col_face = m.game_attributes.colors.get(&face_id);
            for corners in tris {
                mesh_tri_count += 1;
                if mesh_tri_count > MAX_ARRANGEMENT_TRIANGLES {
                    return Err(unsupported(format!(
                        "Boolean arrangement operand {mesh_idx} exceeds {MAX_ARRANGEMENT_TRIANGLES} triangles"
                    )));
                }
                let verts = corners.map(|ci| arena.add_explicit(m.vertices[&face.vertices[ci]]));
                let Some(axes) = exact_dominant_axes(&arena, verts) else {
                    continue; // Skip zero-area degenerate input triangles cleanly.
                };
                let pts = verts.map(|v| arena.eval_f64(v));
                let bounds = Aabb64::from_tri(pts);
                let uv0 = corners.map(|ci| face.corner_uvs[ci]);
                let uv1 = uv1_face.map(|u| corners.map(|ci| u[ci]));
                let colors = col_face.map(|c| corners.map(|ci| c[ci]));
                let tri_idx = input_tris.len();
                input_tris.push(InputTri {
                    mesh_idx,
                    face_id,
                    verts,
                    uv0,
                    uv1,
                    colors,
                    material: face.material,
                    shading: face.shading,
                    axes,
                    bounds,
                });
                per_mesh_indices[mesh_idx].push(tri_idx);
            }
        }
    }

    // 3. Build deterministic per-operand BVHs and find all overlapping cross-mesh pairs.
    let all_bounds: Vec<Aabb64> = input_tris.iter().map(|t| t.bounds).collect();
    let operand_bvhs: Vec<TriBvh> = per_mesh_indices
        .into_iter()
        .map(|idxs| TriBvh::build(idxs, &all_bounds))
        .collect();

    let mut pairs: Vec<(usize, usize)> = Vec::new();
    for i in 0..operands.len() {
        for j in (i + 1)..operands.len() {
            operand_bvhs[i].query_cross_pairs(&operand_bvhs[j], &all_bounds, &mut pairs);
        }
    }
    pairs.sort_unstable();
    pairs.dedup();

    // 4. Exact triangle-triangle intersection on all BVH candidate pairs.
    let tri_count = input_tris.len();
    let mut tri_pts: Vec<Vec<u32>> = vec![Vec::new(); tri_count];
    let mut tri_segs: Vec<Vec<RawSegment>> = vec![Vec::new(); tri_count];
    let mut touched = vec![false; tri_count];

    for (ti, tj) in pairs {
        if ti == tj {
            continue;
        }
        let va = input_tris[ti].verts;
        let vb = input_tris[tj].verts;
        let axes_a = input_tris[ti].axes;
        let (pts_ti, pts_tj) = split_two_mut(&mut tri_pts, ti, tj);
        let (segs_ti, segs_tj) = split_two_mut(&mut tri_segs, ti, tj);
        let hit = intersect_triangle_pair(
            &mut arena, ti, va, axes_a, tj, vb, pts_ti, segs_ti, pts_tj, segs_tj,
        );
        if hit {
            touched[ti] = true;
            touched[tj] = true;
        }
    }

    // 5. Resolve segment-segment crossings (Tpi / CoplanarCross) and collinear interior splits
    //    on every touched triangle so each intersected triangle has a valid planar straight-line graph.
    let touched_indices: Vec<usize> = (0..tri_count).filter(|&i| touched[i]).collect();
    let mut prepared_pslgs: Vec<PreparedPslg> = Vec::with_capacity(touched_indices.len());

    for &ti in &touched_indices {
        let t = &input_tris[ti];
        let (pts, segs) = build_triangle_pslg(
            &mut arena,
            &input_tris,
            t.verts,
            t.axes,
            &tri_pts[ti],
            &tri_segs[ti],
        );
        prepared_pslgs.push((ti, pts, segs));
    }

    // 6. Run exact 2D CDT on every touched triangle (parallelized on non-wasm32; deterministic gather).
    let cdt_results: Vec<(usize, Vec<[u32; 3]>)> = run_cdts(&arena, &input_tris, &prepared_pslgs)?;

    // 7. Assemble canonical arrangement facets (merging duplicate coplanar sub-triangles).
    let mut untouched_triangles = 0usize;
    let mut split_triangles = 0usize;
    let mut facet_map: BTreeMap<[u32; 3], Vec<FacetContribution>> = BTreeMap::new();

    for (ti, t) in input_tris.iter().enumerate() {
        if !touched[ti] {
            untouched_triangles += 1;
            insert_canonical_facet(&mut facet_map, t.verts, t.mesh_idx, ti);
        }
    }
    for (ti, sub_tris) in cdt_results {
        split_triangles += 1;
        let mesh_idx = input_tris[ti].mesh_idx;
        for st in sub_tris {
            insert_canonical_facet(&mut facet_map, st, mesh_idx, ti);
        }
    }

    let mut facets = Vec::with_capacity(facet_map.len());
    for (verts, mut contributors) in facet_map {
        contributors.sort();
        contributors.dedup();
        facets.push(ArrangementFacet {
            verts,
            contributors,
        });
    }

    Ok(Arrangement {
        arena,
        input_tris,
        operand_bvhs,
        facets,
        untouched_triangles,
        split_triangles,
    })
}

/// Canonicalize triangle winding by rotating so the smallest vertex ID is first; if two
/// opposite-wound coplanar triangles share the same 3 vertices, they share the same sorted
/// triple key `[min, mid, max]` with `same_orientation` recording whether the triangle's
/// cyclic order is even (`true`) or odd (`false`) relative to `[min, mid, max]`.
fn insert_canonical_facet(
    map: &mut BTreeMap<[u32; 3], Vec<FacetContribution>>,
    tri: [u32; 3],
    mesh_idx: usize,
    input_tri_idx: usize,
) {
    if tri[0] == tri[1] || tri[1] == tri[2] || tri[2] == tri[0] {
        return;
    }
    let mut sorted = tri;
    let mut swaps = 0u8;
    if sorted[0] > sorted[1] {
        sorted.swap(0, 1);
        swaps ^= 1;
    }
    if sorted[1] > sorted[2] {
        sorted.swap(1, 2);
        swaps ^= 1;
    }
    if sorted[0] > sorted[1] {
        sorted.swap(0, 1);
        swaps ^= 1;
    }
    let same_orientation = swaps == 0;
    map.entry(sorted).or_default().push(FacetContribution {
        mesh_idx,
        input_tri_idx,
        same_orientation,
    });
}

type PreparedPslg = (usize, Vec<u32>, Vec<(u32, u32)>);
type TriCdtResult = (usize, Vec<[u32; 3]>);

fn run_cdts(
    arena: &ImplicitArena,
    input_tris: &[InputTri],
    pslgs: &[PreparedPslg],
) -> Result<Vec<TriCdtResult>, ModelError> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let workers = std::thread::available_parallelism()
            .map(|n| n.get().min(8))
            .unwrap_or(1);
        if workers > 1 && pslgs.len() >= 32 {
            let chunk_size = pslgs.len().div_ceil(workers);
            let chunk_results: Vec<Result<Vec<TriCdtResult>, ModelError>> =
                std::thread::scope(|scope| {
                    let handles: Vec<_> = pslgs
                        .chunks(chunk_size)
                        .map(|chunk| {
                            scope.spawn(move || {
                                let mut out = Vec::with_capacity(chunk.len());
                                for (ti, pts, segs) in chunk {
                                    let t = &input_tris[*ti];
                                    let sub = triangulate_triangle_pslg(
                                        arena, t.verts, t.axes, pts, segs,
                                    )?;
                                    out.push((*ti, sub));
                                }
                                Ok(out)
                            })
                        })
                        .collect();
                    handles
                        .into_iter()
                        .map(|h| h.join().expect("arrangement CDT worker panicked"))
                        .collect()
                });
            let mut all = Vec::with_capacity(pslgs.len());
            for res in chunk_results {
                all.extend(res?);
            }
            return Ok(all);
        }
    }

    let mut out = Vec::with_capacity(pslgs.len());
    for (ti, pts, segs) in pslgs {
        let t = &input_tris[*ti];
        let sub = triangulate_triangle_pslg(arena, t.verts, t.axes, pts, segs)?;
        out.push((*ti, sub));
    }
    Ok(out)
}

/// Exact triangle-triangle intersection between `va` (triangle `ti`) and `vb` (triangle `tj`).
/// Appends intersection points and constraint segments to both triangles; returns `true` iff
/// the two triangles intersect (transverse, boundary touch, or coplanar overlap).
#[allow(clippy::too_many_arguments)]
fn intersect_triangle_pair(
    arena: &mut ImplicitArena,
    ti: usize,
    va: [u32; 3],
    axes_a: [usize; 2],
    tj: usize,
    vb: [u32; 3],
    pts_a: &mut Vec<u32>,
    segs_a: &mut Vec<RawSegment>,
    pts_b: &mut Vec<u32>,
    segs_b: &mut Vec<RawSegment>,
) -> bool {
    let sa = [
        arena.orient3d(vb[0], vb[1], vb[2], va[0]),
        arena.orient3d(vb[0], vb[1], vb[2], va[1]),
        arena.orient3d(vb[0], vb[1], vb[2], va[2]),
    ];
    if (sa[0] > 0 && sa[1] > 0 && sa[2] > 0) || (sa[0] < 0 && sa[1] < 0 && sa[2] < 0) {
        return false;
    }

    // Coplanar case: all 3 vertices of `va` lie on `vb`'s plane.
    if sa == [0, 0, 0] {
        return intersect_coplanar_pair(arena, va, vb, axes_a, pts_a, segs_a, pts_b, segs_b);
    }

    let sb = [
        arena.orient3d(va[0], va[1], va[2], vb[0]),
        arena.orient3d(va[0], va[1], va[2], vb[1]),
        arena.orient3d(va[0], va[1], va[2], vb[2]),
    ];
    if (sb[0] > 0 && sb[1] > 0 && sb[2] > 0) || (sb[0] < 0 && sb[1] < 0 && sb[2] < 0) {
        return false;
    }

    // Transverse case: collect exact plane-crossing points on the intersection line from both triangles.
    let int_a = plane_cross_interval(arena, va, sa, vb);
    let int_b = plane_cross_interval(arena, vb, sb, va);
    let (Some((a0, a1)), Some((b0, b1))) = (int_a, int_b) else {
        return false;
    };

    let lo = if arena.point_cmp(a0, b0) == Ordering::Greater {
        a0
    } else {
        b0
    };
    let hi = if arena.point_cmp(a1, b1) == Ordering::Less {
        a1
    } else {
        b1
    };

    match arena.point_cmp(lo, hi) {
        Ordering::Greater => false,
        Ordering::Equal => {
            pts_a.push(lo);
            pts_b.push(lo);
            true
        }
        Ordering::Less => {
            pts_a.push(lo);
            pts_a.push(hi);
            segs_a.push(RawSegment {
                u: lo,
                v: hi,
                source_tri: Some(tj),
            });
            pts_b.push(lo);
            pts_b.push(hi);
            segs_b.push(RawSegment {
                u: lo,
                v: hi,
                source_tri: Some(ti),
            });
            true
        }
    }
}

/// Collect the sorted `[lo, hi]` interval of points where triangle `tri` intersects `plane_tri`.
fn plane_cross_interval(
    arena: &mut ImplicitArena,
    tri: [u32; 3],
    signs: [i8; 3],
    plane_tri: [u32; 3],
) -> Option<(u32, u32)> {
    let mut hits = [0u32; 4];
    let mut count = 0usize;
    let mut push_unique = |p: u32| {
        if !hits[..count].contains(&p) && count < 4 {
            hits[count] = p;
            count += 1;
        }
    };
    for i in 0..3 {
        if signs[i] == 0 {
            push_unique(tri[i]);
        }
        let j = (i + 1) % 3;
        if ((signs[i] > 0 && signs[j] < 0) || (signs[i] < 0 && signs[j] > 0))
            && let Some(p) = arena.add_lpi([tri[i], tri[j]], plane_tri)
        {
            push_unique(p);
        }
    }
    if count == 0 {
        return None;
    }
    let slice = &mut hits[..count];
    slice.sort_by(|&a, &b| arena.point_cmp(a, b));
    Some((slice[0], slice[count - 1]))
}

#[inline]
fn point_in_or_on_tri_2d(
    arena: &ImplicitArena,
    tri_ccw: [u32; 3],
    p: u32,
    axes: [usize; 2],
) -> bool {
    arena.orient2d(tri_ccw[0], tri_ccw[1], p, axes) >= 0
        && arena.orient2d(tri_ccw[1], tri_ccw[2], p, axes) >= 0
        && arena.orient2d(tri_ccw[2], tri_ccw[0], p, axes) >= 0
}

#[inline]
fn make_ccw_2d(arena: &ImplicitArena, tri: [u32; 3], axes: [usize; 2]) -> Option<[u32; 3]> {
    match arena.orient2d(tri[0], tri[1], tri[2], axes) {
        1 => Some(tri),
        -1 => Some([tri[0], tri[2], tri[1]]),
        _ => None,
    }
}

/// Exact coplanar triangle-triangle overlap decomposition in 2D projection `axes`.
#[allow(clippy::too_many_arguments)]
fn intersect_coplanar_pair(
    arena: &mut ImplicitArena,
    va: [u32; 3],
    vb: [u32; 3],
    axes: [usize; 2],
    pts_a: &mut Vec<u32>,
    segs_a: &mut Vec<RawSegment>,
    pts_b: &mut Vec<u32>,
    segs_b: &mut Vec<RawSegment>,
) -> bool {
    let (Some(ta), Some(tb)) = (make_ccw_2d(arena, va, axes), make_ccw_2d(arena, vb, axes)) else {
        return false;
    };

    let mut any_hit = false;
    // 1. Vertices of tb inside/on ta and vice versa.
    for v in tb {
        if point_in_or_on_tri_2d(arena, ta, v, axes) {
            pts_a.push(v);
            any_hit = true;
        }
    }
    for v in ta {
        if point_in_or_on_tri_2d(arena, tb, v, axes) {
            pts_b.push(v);
            any_hit = true;
        }
    }

    // 2. Pairwise edge crossings in 2D.
    let mut cross_on_a: [Vec<u32>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    let mut cross_on_b: [Vec<u32>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    for i in 0..3 {
        let ea = [ta[i], ta[(i + 1) % 3]];
        for j in 0..3 {
            let eb = [tb[j], tb[(j + 1) % 3]];
            if ea[0] == eb[0] || ea[0] == eb[1] || ea[1] == eb[0] || ea[1] == eb[1] {
                any_hit = true;
                continue;
            }
            let o1 = arena.orient2d(ea[0], ea[1], eb[0], axes);
            let o2 = arena.orient2d(ea[0], ea[1], eb[1], axes);
            let o3 = arena.orient2d(eb[0], eb[1], ea[0], axes);
            let o4 = arena.orient2d(eb[0], eb[1], ea[1], axes);
            if ((o1 > 0 && o2 < 0) || (o1 < 0 && o2 > 0))
                && ((o3 > 0 && o4 < 0) || (o3 < 0 && o4 > 0))
            {
                if let Some(p) = arena.add_coplanar_cross(ea, eb, axes) {
                    pts_a.push(p);
                    pts_b.push(p);
                    cross_on_a[i].push(p);
                    cross_on_b[j].push(p);
                    any_hit = true;
                }
            } else {
                // Handle T-touchings (endpoint of one edge strictly inside the other edge).
                for candidate in eb {
                    if arena.orient2d(ea[0], ea[1], candidate, axes) == 0
                        && point_on_open_segment(arena, ea[0], ea[1], candidate)
                    {
                        pts_a.push(candidate);
                        cross_on_a[i].push(candidate);
                        any_hit = true;
                    }
                }
                for candidate in ea {
                    if arena.orient2d(eb[0], eb[1], candidate, axes) == 0
                        && point_on_open_segment(arena, eb[0], eb[1], candidate)
                    {
                        pts_b.push(candidate);
                        cross_on_b[j].push(candidate);
                        any_hit = true;
                    }
                }
            }
        }
    }

    if !any_hit {
        return false;
    }

    // 3. Clip each edge of `tb` into `ta` and add interior/boundary sub-segments to `segs_a` (and vice versa).
    clip_coplanar_edges_into(arena, tb, &cross_on_b, ta, axes, pts_a, segs_a);
    clip_coplanar_edges_into(arena, ta, &cross_on_a, tb, axes, pts_b, segs_b);
    true
}

fn clip_coplanar_edges_into(
    arena: &ImplicitArena,
    src_tri: [u32; 3],
    src_cross: &[Vec<u32>; 3],
    dst_tri_ccw: [u32; 3],
    axes: [usize; 2],
    dst_pts: &mut Vec<u32>,
    dst_segs: &mut Vec<RawSegment>,
) {
    for i in 0..3 {
        let a = src_tri[i];
        let b = src_tri[(i + 1) % 3];
        let mut chain = Vec::with_capacity(src_cross[i].len() + 2);
        chain.push(a);
        chain.push(b);
        chain.extend(src_cross[i].iter().copied());
        // Also include any vertex of dst_tri_ccw that lies collinearly on segment (a, b).
        for v in dst_tri_ccw {
            if arena.orient2d(a, b, v, axes) == 0 && point_on_open_segment(arena, a, b, v) {
                chain.push(v);
            }
        }
        chain.sort_by(|&x, &y| arena.point_cmp(x, y));
        chain.dedup();
        for w in chain.windows(2) {
            let u = w[0];
            let v = w[1];
            if u == v {
                continue;
            }
            if segment_inside_or_on_tri_2d(arena, dst_tri_ccw, u, v, axes) {
                dst_pts.push(u);
                dst_pts.push(v);
                dst_segs.push(RawSegment {
                    u,
                    v,
                    source_tri: None,
                });
            }
        }
    }
}

fn segment_inside_or_on_tri_2d(
    arena: &ImplicitArena,
    tri_ccw: [u32; 3],
    u: u32,
    v: u32,
    axes: [usize; 2],
) -> bool {
    if !point_in_or_on_tri_2d(arena, tri_ccw, u, axes)
        || !point_in_or_on_tri_2d(arena, tri_ccw, v, axes)
    {
        return false;
    }
    // Check midpoint using exact average of u and v against each edge of tri_ccw:
    // Because tri_ccw is convex, if both endpoints lie inside/on tri_ccw, the entire segment
    // automatically lies inside/on tri_ccw!
    true
}

#[inline]
fn point_on_open_segment(arena: &ImplicitArena, a: u32, b: u32, p: u32) -> bool {
    if p == a || p == b {
        return false;
    }
    let (lo, hi) = if arena.point_cmp(a, b) == Ordering::Less {
        (a, b)
    } else {
        (b, a)
    };
    arena.point_cmp(lo, p) == Ordering::Less && arena.point_cmp(p, hi) == Ordering::Less
}

/// Resolve all interior segment-segment crossings (`Tpi` or `CoplanarCross`) and collinear
/// vertex splits on a single parent triangle `tri_verts`, returning a clean PSLG `(points, segments)`.
fn build_triangle_pslg(
    arena: &mut ImplicitArena,
    input_tris: &[InputTri],
    tri_verts: [u32; 3],
    axes: [usize; 2],
    raw_pts: &[u32],
    raw_segs: &[RawSegment],
) -> (Vec<u32>, Vec<(u32, u32)>) {
    let mut pts_set: BTreeSet<u32> = raw_pts.iter().copied().collect();
    for v in tri_verts {
        pts_set.insert(v);
    }

    // Deduplicate raw segments by undirected endpoint key while keeping transverse source_tri when available.
    let mut seg_map: BTreeMap<(u32, u32), Option<usize>> = BTreeMap::new();
    for seg in raw_segs {
        if seg.u == seg.v {
            pts_set.insert(seg.u);
            continue;
        }
        pts_set.insert(seg.u);
        pts_set.insert(seg.v);
        let key = (seg.u.min(seg.v), seg.u.max(seg.v));
        seg_map
            .entry(key)
            .and_modify(|existing| {
                if existing.is_none() {
                    *existing = seg.source_tri;
                }
            })
            .or_insert(seg.source_tri);
    }

    let segs: Vec<RawSegment> = seg_map
        .into_iter()
        .map(|((u, v), source_tri)| RawSegment { u, v, source_tri })
        .collect();

    // Find all pairwise strictly interior crossings between segments on this triangle.
    for i in 0..segs.len() {
        let si = segs[i];
        for sj in &segs[i + 1..] {
            if si.u == sj.u || si.u == sj.v || si.v == sj.u || si.v == sj.v {
                continue;
            }
            let o1 = arena.orient2d(si.u, si.v, sj.u, axes);
            let o2 = arena.orient2d(si.u, si.v, sj.v, axes);
            if !((o1 > 0 && o2 < 0) || (o1 < 0 && o2 > 0)) {
                continue;
            }
            let o3 = arena.orient2d(sj.u, sj.v, si.u, axes);
            let o4 = arena.orient2d(sj.u, sj.v, si.v, axes);
            if !((o3 > 0 && o4 < 0) || (o3 < 0 && o4 > 0)) {
                continue;
            }
            // Prefer bounded-degree TPI when both segments come from transverse input planes.
            let cross_pt = match (si.source_tri, sj.source_tri) {
                (Some(ta), Some(tb)) if ta != tb => arena
                    .add_tpi(tri_verts, input_tris[ta].verts, input_tris[tb].verts)
                    .or_else(|| arena.add_coplanar_cross([si.u, si.v], [sj.u, sj.v], axes)),
                _ => arena.add_coplanar_cross([si.u, si.v], [sj.u, sj.v], axes),
            };
            if let Some(p) = cross_pt {
                pts_set.insert(p);
            }
        }
    }

    let all_pts: Vec<u32> = pts_set.iter().copied().collect();

    // Split every segment at every collected point lying strictly in its interior.
    let mut split_segs: BTreeSet<(u32, u32)> = BTreeSet::new();
    for seg in &segs {
        let mut chain = vec![seg.u, seg.v];
        for &p in &all_pts {
            if p != seg.u
                && p != seg.v
                && arena.orient2d(seg.u, seg.v, p, axes) == 0
                && point_on_open_segment(arena, seg.u, seg.v, p)
            {
                chain.push(p);
            }
        }
        chain.sort_by(|&a, &b| arena.point_cmp(a, b));
        chain.dedup();
        for w in chain.windows(2) {
            if w[0] != w[1] {
                split_segs.insert((w[0].min(w[1]), w[0].max(w[1])));
            }
        }
    }

    // Also drop any segment that lies strictly on the parent triangle boundary (CDT boundary edges
    // are already present after vertex insertion).
    let filtered_segs: Vec<(u32, u32)> = split_segs
        .into_iter()
        .filter(|&(u, v)| {
            !(0..3).any(|k| {
                let b0 = tri_verts[k];
                let b1 = tri_verts[(k + 1) % 3];
                arena.orient2d(b0, b1, u, axes) == 0 && arena.orient2d(b0, b1, v, axes) == 0
            })
        })
        .collect();

    (all_pts, filtered_segs)
}

/// Evaluate exact signed ray-triangle crossing for ray `origin + t * dir` (`t > 0`) against
/// explicit/implicit triangle `tri = [a, b, c]` in `unit_shift` dyadic coordinates.
///
/// Returns:
/// - `Ok(1)` if the ray strictly exits the triangle (`dot(N, dir) > 0`, hit strictly interior, `t > 0`),
/// - `Ok(-1)` if the ray strictly enters the triangle (`dot(N, dir) < 0`, hit strictly interior, `t > 0`),
/// - `Ok(0)` if the ray strictly misses the triangle,
/// - `Err(())` if the ray is coplanar with or grazes an edge/vertex of the triangle (caller picks next ray `k`).
pub(crate) fn exact_ray_triangle_crossing(
    arena: &ImplicitArena,
    origin: &ExactHomo,
    dir: [i64; 3],
    tri: [u32; 3],
) -> Result<i32, ()> {
    use num_bigint::BigInt;
    use num_traits::{Signed, Zero};

    let (po, do_) = origin.to_big_parts();
    let (pa, da) = arena.exact_homo(tri[0]).to_big_parts();
    let (pb, db) = arena.exact_homo(tri[1]).to_big_parts();
    let (pc, dc) = arena.exact_homo(tri[2]).to_big_parts();
    let d_vec = dir.map(BigInt::from);

    // Shift triangle vertices relative to origin: Vi = do_ * Pi - di * Po (scaled by positive do_ * di).
    // Wait: to keep a single common scale across a, b, c, multiply all 3 by `do_ * da * db * dc`!
    // Even simpler: for Explicit input triangles (99.99% of cases!), da == db == dc == 1!
    let (va, vb, vc) = if da == BigInt::from(1) && db == BigInt::from(1) && dc == BigInt::from(1) {
        (
            std::array::from_fn::<BigInt, 3, _>(|k| &do_ * &pa[k] - &po[k]),
            std::array::from_fn::<BigInt, 3, _>(|k| &do_ * &pb[k] - &po[k]),
            std::array::from_fn::<BigInt, 3, _>(|k| &do_ * &pc[k] - &po[k]),
        )
    } else {
        let sa = &do_ * &db * &dc;
        let sb = &do_ * &da * &dc;
        let sc = &do_ * &da * &db;
        let so = &da * &db * &dc;
        (
            std::array::from_fn::<BigInt, 3, _>(|k| &sa * &pa[k] - &so * &po[k]),
            std::array::from_fn::<BigInt, 3, _>(|k| &sb * &pb[k] - &so * &po[k]),
            std::array::from_fn::<BigInt, 3, _>(|k| &sc * &pc[k] - &so * &po[k]),
        )
    };

    // Edge vectors e1 = vb - va, e2 = vc - va, triangle normal N = e1 × e2.
    let e1 = std::array::from_fn::<BigInt, 3, _>(|k| &vb[k] - &va[k]);
    let e2 = std::array::from_fn::<BigInt, 3, _>(|k| &vc[k] - &va[k]);
    let n = [
        &e1[1] * &e2[2] - &e1[2] * &e2[1],
        &e1[2] * &e2[0] - &e1[0] * &e2[2],
        &e1[0] * &e2[1] - &e1[1] * &e2[0],
    ];

    // Ray equation: t * d = va + u * e1 + v * e2 => t * (d · N) = va · N.
    let denom = &d_vec[0] * &n[0] + &d_vec[1] * &n[1] + &d_vec[2] * &n[2];
    let numer_t = &va[0] * &n[0] + &va[1] * &n[1] + &va[2] * &n[2];
    if denom.is_zero() {
        // Ray is parallel to triangle plane: if coplanar (numer_t == 0) treat as ambiguous.
        return if numer_t.is_zero() { Err(()) } else { Ok(0) };
    }
    if numer_t.is_zero() {
        // Ray crosses the triangle's plane at t == 0, strictly NOT in the open ray t > 0
        // (and all facets overlapping `sample` are already excluded via `own_tris`).
        return Ok(0);
    }
    // Check t > 0: numer_t and denom must have the same sign.
    if numer_t.is_positive() != denom.is_positive() {
        return Ok(0);
    }

    // Plücker / triple-product edge tests:
    // For ray D from 0, signed volumes vol(0, V_i, V_j, D) = (V_i × V_j) · D.
    // Hit is strictly inside triangle (va, vb, vc) iff all 3 triple products have the SAME strict sign
    // as `denom = (e1 × e2) · D`!
    // Check: (va + u*e1 + v*e2) = t*D =>
    //   (va × vb) · D = (va × (va + e1)) · D = (va × e1) · D = -(e1 × va) · D
    //   Wait: let's verify with va=(1,0,1), vb=(0,1,1), vc=(-1,-1,1), D=(0,0,1):
    //     e1 = (-1,1,0), e2 = (-2,-1,0), N = (0,0,3), denom = +3 > 0, numer_t = +3 > 0.
    //     (va × vb)·D = (1*1 - 0*0) = +1 > 0
    //     (vb × vc)·D = (0*-1 - 1*-1) = +1 > 0
    //     (vc × va)·D = (-1*0 - -1*1) = +1 > 0
    //   All 3 have the EXACT SAME sign as `denom`!
    let triple = |p: &[BigInt; 3], q: &[BigInt; 3]| -> BigInt {
        (&p[1] * &q[2] - &p[2] * &q[1]) * &d_vec[0]
            + (&p[2] * &q[0] - &p[0] * &q[2]) * &d_vec[1]
            + (&p[0] * &q[1] - &p[1] * &q[0]) * &d_vec[2]
    };

    let s0 = triple(&va, &vb);
    let s1 = triple(&vb, &vc);
    let s2 = triple(&vc, &va);

    let want_pos = denom.is_positive();
    let any_wrong = if want_pos {
        s0.is_negative() || s1.is_negative() || s2.is_negative()
    } else {
        s0.is_positive() || s1.is_positive() || s2.is_positive()
    };
    if any_wrong {
        return Ok(0);
    }
    if s0.is_zero() || s1.is_zero() || s2.is_zero() {
        // Ray grazed an edge or vertex of this triangle -> pick another ray direction.
        return Err(());
    }
    Ok(if want_pos { 1 } else { -1 })
}

#[inline]
fn split_two_mut<T>(slice: &mut [T], i: usize, j: usize) -> (&mut T, &mut T) {
    assert_ne!(i, j);
    if i < j {
        let (left, right) = slice.split_at_mut(j);
        (&mut left[i], &mut right[0])
    } else {
        let (left, right) = slice.split_at_mut(i);
        (&mut right[0], &mut left[j])
    }
}
