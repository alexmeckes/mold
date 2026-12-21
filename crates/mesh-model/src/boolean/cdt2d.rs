//! Exact 2D Constrained Delaunay Triangulation (CDT) over implicit arrangement vertices
//! inside a single parent triangle projected onto its dominant coordinate plane.
//!
//! All orientation, point-location, cavity ear-clipping, and Lawson incircle flip decisions
//! use [`ImplicitArena`]'s exact indirect predicates with strict `BTreeMap`/`BTreeSet`
//! determinism and zero floating-point tolerances.

use super::implicit::ImplicitArena;
use crate::{ModelError, unsupported};
use std::collections::{BTreeMap, BTreeSet};

struct TriMesh2D {
    /// Live triangles (`None` = deleted slot). Always CCW in `axes`.
    tris: Vec<Option<[u32; 3]>>,
    /// Directed halfedge `(u, v) -> tri_idx` for O(log N) adjacency queries.
    halfedges: BTreeMap<(u32, u32), usize>,
}

impl TriMesh2D {
    fn new(root: [u32; 3]) -> Self {
        let mut m = Self {
            tris: Vec::with_capacity(16),
            halfedges: BTreeMap::new(),
        };
        m.add_tri(root);
        m
    }

    fn add_tri(&mut self, t: [u32; 3]) -> usize {
        let idx = self.tris.len();
        self.tris.push(Some(t));
        self.halfedges.insert((t[0], t[1]), idx);
        self.halfedges.insert((t[1], t[2]), idx);
        self.halfedges.insert((t[2], t[0]), idx);
        idx
    }

    fn remove_tri(&mut self, idx: usize) -> [u32; 3] {
        let t = self.tris[idx].take().expect("removing live CDT triangle");
        self.halfedges.remove(&(t[0], t[1]));
        self.halfedges.remove(&(t[1], t[2]));
        self.halfedges.remove(&(t[2], t[0]));
        t
    }

    fn has_undirected_edge(&self, u: u32, v: u32) -> bool {
        self.halfedges.contains_key(&(u, v)) || self.halfedges.contains_key(&(v, u))
    }

    /// Find the live triangle containing `p` (either strictly inside or on one of its 3 edges).
    /// Returns `(tri_idx, Some(edge_local_idx))` if on edge `(t[i], t[(i+1)%3])`, or
    /// `(tri_idx, None)` if strictly interior.
    fn locate_point(
        &self,
        arena: &ImplicitArena,
        axes: [usize; 2],
        p: u32,
        hint: usize,
    ) -> Option<(usize, Option<usize>)> {
        // Walk from hint triangle using exact orient2d signs; fall back to linear scan on cycles.
        let mut cur = if hint < self.tris.len() && self.tris[hint].is_some() {
            hint
        } else {
            self.tris.iter().position(Option::is_some)?
        };
        let max_steps = self.tris.len().max(4) * 2;
        for _ in 0..max_steps {
            let Some(t) = self.tris[cur] else {
                break;
            };
            if t[0] == p || t[1] == p || t[2] == p {
                return None; // Already inserted.
            }
            let s0 = arena.orient2d(t[0], t[1], p, axes);
            let s1 = arena.orient2d(t[1], t[2], p, axes);
            let s2 = arena.orient2d(t[2], t[0], p, axes);
            if s0 >= 0 && s1 >= 0 && s2 >= 0 {
                if s0 == 0 {
                    return Some((cur, Some(0)));
                }
                if s1 == 0 {
                    return Some((cur, Some(1)));
                }
                if s2 == 0 {
                    return Some((cur, Some(2)));
                }
                return Some((cur, None));
            }
            // Step across the first edge with strictly negative orientation that has a neighbor.
            let mut stepped = false;
            for (ei, s) in [(0, s0), (1, s1), (2, s2)] {
                if s < 0 {
                    let a = t[ei];
                    let b = t[(ei + 1) % 3];
                    if let Some(&nbr) = self.halfedges.get(&(b, a)) {
                        cur = nbr;
                        stepped = true;
                        break;
                    }
                }
            }
            if !stepped {
                break;
            }
        }
        // Exhaustive exact scan fallback (handles non-convex intermediate states if any).
        for (idx, slot) in self.tris.iter().enumerate() {
            let Some(t) = *slot else {
                continue;
            };
            if t[0] == p || t[1] == p || t[2] == p {
                return None;
            }
            let s0 = arena.orient2d(t[0], t[1], p, axes);
            let s1 = arena.orient2d(t[1], t[2], p, axes);
            let s2 = arena.orient2d(t[2], t[0], p, axes);
            if s0 >= 0 && s1 >= 0 && s2 >= 0 {
                if s0 == 0 {
                    return Some((idx, Some(0)));
                }
                if s1 == 0 {
                    return Some((idx, Some(1)));
                }
                if s2 == 0 {
                    return Some((idx, Some(2)));
                }
                return Some((idx, None));
            }
        }
        None
    }

    fn insert_point(&mut self, arena: &ImplicitArena, axes: [usize; 2], p: u32, hint: &mut usize) {
        let Some((ti, on_edge)) = self.locate_point(arena, axes, p, *hint) else {
            return;
        };
        match on_edge {
            None => {
                let [a, b, c] = self.remove_tri(ti);
                *hint = self.add_tri([a, b, p]);
                self.add_tri([b, c, p]);
                self.add_tri([c, a, p]);
            }
            Some(ei) => {
                let t = self.tris[ti].unwrap();
                let a = t[ei];
                let b = t[(ei + 1) % 3];
                let c = t[(ei + 2) % 3];
                let twin = self.halfedges.get(&(b, a)).copied();
                self.remove_tri(ti);
                *hint = self.add_tri([a, p, c]);
                self.add_tri([p, b, c]);
                if let Some(twin_idx) = twin {
                    let tt = self.remove_tri(twin_idx);
                    let d = opposite_vertex(tt, b, a);
                    self.add_tri([b, p, d]);
                    self.add_tri([p, a, d]);
                }
            }
        }
    }

    /// Enforce segment `(u, v)` into the triangulation by walking crossed triangles, removing
    /// them, and ear-clipping the upper and lower simple polygon cavities.
    fn enforce_segment(
        &mut self,
        arena: &ImplicitArena,
        axes: [usize; 2],
        u: u32,
        v: u32,
        locked: &mut BTreeSet<(u32, u32)>,
    ) -> Result<(), ModelError> {
        if u == v {
            return Ok(());
        }
        if self.has_undirected_edge(u, v) {
            locked.insert((u.min(v), u.max(v)));
            return Ok(());
        }

        // Collect all live triangles incident to `u` to find the first triangle crossed by u -> v.
        let mut start_tri = None;
        for (&(a, b), &ti) in self.halfedges.range((u, 0)..=(u, u32::MAX)) {
            debug_assert_eq!(a, u);
            let t = self.tris[ti].unwrap();
            let c = opposite_vertex(t, u, b);
            // Triangle is CCW `(u, b, c)`: ray u -> v enters interior between u->b and u->c
            // iff orient2d(u, b, v) > 0 && orient2d(u, c, v) < 0.
            // (If orient2d == 0 on u->b or u->c, an intermediate vertex lies strictly on (u, v);
            // handle gracefully by recursing on (u, mid) and (mid, v)!)
            let sb = arena.orient2d(u, b, v, axes);
            let sc = arena.orient2d(u, c, v, axes);
            if sb == 0 && point_strictly_between(arena, axes, u, v, b) {
                self.enforce_segment(arena, axes, u, b, locked)?;
                return self.enforce_segment(arena, axes, b, v, locked);
            }
            if sc == 0 && point_strictly_between(arena, axes, u, v, c) {
                self.enforce_segment(arena, axes, u, c, locked)?;
                return self.enforce_segment(arena, axes, c, v, locked);
            }
            if sb > 0 && sc < 0 {
                start_tri = Some((ti, b, c)); // b is right of u->v, c is left of u->v!
                break;
            }
        }
        let Some((first_ti, mut right_v, mut left_v)) = start_tri else {
            return Err(unsupported(
                "CDT constraint segment lies outside parent triangle",
            ));
        };

        let mut crossed = vec![first_ti];
        let mut upper = vec![left_v];
        let mut lower = vec![right_v];

        let max_steps = self.tris.len() + 2;
        let mut reached = false;
        for _ in 0..max_steps {
            // Next triangle shares directed edge `(left_v, right_v)` (opposite of `(right_v, left_v)`).
            let Some(&next_ti) = self.halfedges.get(&(left_v, right_v)) else {
                return Err(unsupported(
                    "CDT constraint walk hit boundary before target vertex",
                ));
            };
            crossed.push(next_ti);
            let next_t = self.tris[next_ti].unwrap();
            let opp = opposite_vertex(next_t, left_v, right_v);
            if opp == v {
                reached = true;
                break;
            }
            let side = arena.orient2d(u, v, opp, axes);
            if side == 0 {
                // Segment passes directly through an existing interior vertex `opp`; split and recurse!
                self.enforce_segment(arena, axes, u, opp, locked)?;
                return self.enforce_segment(arena, axes, opp, v, locked);
            } else if side > 0 {
                left_v = opp;
                upper.push(opp);
            } else {
                right_v = opp;
                lower.push(opp);
            }
        }
        if !reached {
            return Err(unsupported("CDT constraint walk exceeded triangle count"));
        }

        for ti in crossed {
            self.remove_tri(ti);
        }

        // Upper cavity CCW ring: `[u, v, upper_last, ..., upper_first]`.
        let mut upper_poly = Vec::with_capacity(upper.len() + 2);
        upper_poly.push(u);
        upper_poly.push(v);
        upper_poly.extend(upper.into_iter().rev());
        for tri in ear_clip_ccw(arena, axes, upper_poly)? {
            self.add_tri(tri);
        }

        // Lower cavity CCW ring: `[u, lower_first, ..., lower_last, v]`.
        let mut lower_poly = Vec::with_capacity(lower.len() + 2);
        lower_poly.push(u);
        lower_poly.extend(lower);
        lower_poly.push(v);
        for tri in ear_clip_ccw(arena, axes, lower_poly)? {
            self.add_tri(tri);
        }
        locked.insert((u.min(v), u.max(v)));
        Ok(())
    }

    fn lawson_flip_pass(
        &mut self,
        arena: &ImplicitArena,
        axes: [usize; 2],
        locked: &BTreeSet<(u32, u32)>,
    ) {
        let mut queue: BTreeSet<(u32, u32)> = BTreeSet::new();
        for &(a, b) in self.halfedges.keys() {
            if a < b && self.halfedges.contains_key(&(b, a)) && !locked.contains(&(a, b)) {
                queue.insert((a, b));
            }
        }
        let max_flips = self.tris.len().saturating_mul(8).max(64);
        let mut flips = 0usize;
        while let Some((a, b)) = queue.pop_first() {
            if flips >= max_flips {
                break;
            }
            if locked.contains(&(a, b)) {
                continue;
            }
            let (Some(&t1_idx), Some(&t2_idx)) =
                (self.halfedges.get(&(a, b)), self.halfedges.get(&(b, a)))
            else {
                continue;
            };
            let t1 = self.tris[t1_idx].unwrap();
            let t2 = self.tris[t2_idx].unwrap();
            let c = opposite_vertex(t1, a, b);
            let d = opposite_vertex(t2, b, a);
            if c == d {
                continue;
            }
            // Strict convexity of quad `(a, d, b, c)` => both new triangles `(a, d, c)` and `(b, c, d)` CCW.
            if arena.orient2d(a, d, c, axes) <= 0 || arena.orient2d(b, c, d, axes) <= 0 {
                continue;
            }
            if arena.incircle(a, b, c, d, axes) <= 0 {
                continue;
            }
            // Flip diagonal (a, b) -> (c, d).
            self.remove_tri(t1_idx);
            self.remove_tri(t2_idx);
            self.add_tri([a, d, c]);
            self.add_tri([b, c, d]);
            flips += 1;
            for (u, v) in [(a, d), (d, b), (b, c), (c, a)] {
                let key = (u.min(v), u.max(v));
                if !locked.contains(&key) {
                    queue.insert(key);
                }
            }
        }
    }
}

#[inline]
fn opposite_vertex(t: [u32; 3], a: u32, b: u32) -> u32 {
    if t[0] != a && t[0] != b {
        t[0]
    } else if t[1] != a && t[1] != b {
        t[1]
    } else {
        t[2]
    }
}

fn point_strictly_between(arena: &ImplicitArena, axes: [usize; 2], a: u32, b: u32, p: u32) -> bool {
    if p == a || p == b {
        return false;
    }
    let ax = if arena.point_cmp_axis(a, b, axes[0]) != std::cmp::Ordering::Equal {
        axes[0]
    } else {
        axes[1]
    };
    let (lo, hi) = if arena.point_cmp_axis(a, b, ax) == std::cmp::Ordering::Less {
        (a, b)
    } else {
        (b, a)
    };
    arena.point_cmp_axis(lo, p, ax) == std::cmp::Ordering::Less
        && arena.point_cmp_axis(p, hi, ax) == std::cmp::Ordering::Less
}

/// Exact ear-clipping of a simple CCW polygon `poly` using `orient2d`.
fn ear_clip_ccw(
    arena: &ImplicitArena,
    axes: [usize; 2],
    mut poly: Vec<u32>,
) -> Result<Vec<[u32; 3]>, ModelError> {
    if poly.len() < 3 {
        return Ok(Vec::new());
    }
    let mut out = Vec::with_capacity(poly.len() - 2);
    while poly.len() > 3 {
        let n = poly.len();
        let mut clipped = false;
        for i in 0..n {
            let prev = poly[(i + n - 1) % n];
            let curr = poly[i];
            let next = poly[(i + 1) % n];
            if arena.orient2d(prev, curr, next, axes) <= 0 {
                continue;
            }
            let mut empty = true;
            for (j, &q) in poly.iter().enumerate() {
                if j == i || j == (i + n - 1) % n || j == (i + 1) % n {
                    continue;
                }
                if q == prev || q == curr || q == next {
                    continue;
                }
                let s0 = arena.orient2d(prev, curr, q, axes);
                let s1 = arena.orient2d(curr, next, q, axes);
                let s2 = arena.orient2d(next, prev, q, axes);
                if s0 >= 0 && s1 >= 0 && s2 >= 0 {
                    empty = false;
                    break;
                }
            }
            if empty {
                out.push([prev, curr, next]);
                poly.remove(i);
                clipped = true;
                break;
            }
        }
        if !clipped {
            return Err(unsupported("CDT cavity ear-clipping found no valid ear"));
        }
    }
    if poly.len() == 3 && arena.orient2d(poly[0], poly[1], poly[2], axes) > 0 {
        out.push([poly[0], poly[1], poly[2]]);
    }
    Ok(out)
}

/// Triangulate a planar straight-line graph (PSLG) consisting of `points` and non-crossing
/// constraint `segments` lying inside or on the boundary of parent triangle `boundary`,
/// projected onto `axes`.
///
/// Returned sub-triangles preserve the exact 3D winding orientation of `boundary`.
pub(crate) fn triangulate_triangle_pslg(
    arena: &ImplicitArena,
    boundary: [u32; 3],
    axes: [usize; 2],
    points: &[u32],
    segments: &[(u32, u32)],
) -> Result<Vec<[u32; 3]>, ModelError> {
    let orient = arena.orient2d(boundary[0], boundary[1], boundary[2], axes);
    if orient == 0 {
        return Ok(Vec::new());
    }
    let flipped = orient < 0;
    let ccw_root = if flipped {
        [boundary[0], boundary[2], boundary[1]]
    } else {
        boundary
    };

    // Collect all unique vertices (boundary + explicit points + segment endpoints).
    let mut all_pts: BTreeSet<u32> = points.iter().copied().collect();
    for &(u, v) in segments {
        all_pts.insert(u);
        all_pts.insert(v);
    }
    for v in ccw_root {
        all_pts.remove(&v);
    }

    if all_pts.is_empty() && segments.is_empty() {
        return Ok(vec![boundary]);
    }

    let mut mesh = TriMesh2D::new(ccw_root);
    let mut hint = 0usize;
    for p in all_pts {
        mesh.insert_point(arena, axes, p, &mut hint);
    }

    let mut locked: BTreeSet<(u32, u32)> = BTreeSet::new();
    let mut unique_segs: BTreeSet<(u32, u32)> = BTreeSet::new();
    for &(u, v) in segments {
        if u != v {
            unique_segs.insert((u.min(v), u.max(v)));
        }
    }
    for &(u, v) in &unique_segs {
        mesh.enforce_segment(arena, axes, u, v, &mut locked)?;
    }

    mesh.lawson_flip_pass(arena, axes, &locked);

    let mut result = Vec::with_capacity(mesh.tris.len());
    for t in mesh.tris.into_iter().flatten() {
        if flipped {
            result.push([t[0], t[2], t[1]]);
        } else {
            result.push(t);
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cdt_handles_interior_points_boundary_splits_and_constraints() {
        let mut arena = ImplicitArena::new(&[
            [0.0, 0.0, 0.0],
            [4.0, 0.0, 0.0],
            [0.0, 4.0, 0.0],
            [2.0, 0.0, 0.0], // midpoint on bottom edge
            [0.0, 2.0, 0.0], // midpoint on left edge
            [2.0, 2.0, 0.0], // midpoint on hypotenuse
            [1.0, 1.0, 0.0], // midpoint on segment (3, 4)
            [1.5, 1.5, 0.0], // interior point inside (3, 5, 4), non-crossing with (4, 5)
        ]);
        let segs = vec![(3, 4), (4, 5), (5, 3), (6, 7)];
        let tris =
            triangulate_triangle_pslg(&arena, [0, 1, 2], [0, 1], &[3, 4, 5, 6, 7], &segs).unwrap();
        assert!(tris.len() >= 6);

        // Verify exact area sum == 8.0 and every triangle strictly CCW.
        let mut area2 = 0.0f64;
        let mut edge_set = BTreeSet::new();
        for t in &tris {
            assert_eq!(arena.orient2d(t[0], t[1], t[2], [0, 1]), 1);
            let p0 = arena.eval_f64(t[0]);
            let p1 = arena.eval_f64(t[1]);
            let p2 = arena.eval_f64(t[2]);
            area2 += (p1[0] - p0[0]) * (p2[1] - p0[1]) - (p1[1] - p0[1]) * (p2[0] - p0[0]);
            for k in 0..3 {
                let a = t[k];
                let b = t[(k + 1) % 3];
                edge_set.insert((a.min(b), a.max(b)));
            }
        }
        assert!((area2 - 16.0).abs() < 1e-10, "area2 = {area2}");
        // Every constrained segment must appear in the final CDT (note vertex 6 = (1, 1) lies
        // exactly on segment (3, 4) = (2, 0)-(0, 2), so (3, 4) splits cleanly into (3, 6) & (6, 4)).
        for &(u, v) in &[(3, 6), (6, 4), (4, 5), (5, 3), (6, 7)] {
            assert!(
                edge_set.contains(&(u.min(v), u.max(v))),
                "missing constrained edge ({u}, {v})"
            );
        }

        // Also test reversed CW boundary orientation is faithfully preserved.
        let _ = arena.add_explicit([1.5, 0.5, 0.0]);
        let cw_tris =
            triangulate_triangle_pslg(&arena, [0, 2, 1], [0, 1], &[3, 4, 5, 6, 7], &segs).unwrap();
        assert_eq!(cw_tris.len(), tris.len());
        for t in &cw_tris {
            assert_eq!(arena.orient2d(t[0], t[1], t[2], [0, 1]), -1);
        }
    }
}
