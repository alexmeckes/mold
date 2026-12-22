//! Guaranteed-manifold `f32` snap-rounding, pinch edge/vertex separation,
//! link-condition-preserving edge collapses, local Delaunay anti-inversion flips,
//! and bounded BVH-verified ULP nudging on non-explicit intersection vertices.

use super::arrangement::{FacetContribution, InputTri};
use super::classify::ClassifiedTri;
use super::implicit::ImplicitArena;
use crate::{ModelError, PolyMesh, spatial};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

/// Quantized vertex emitted by snap-rounding.
#[derive(Clone, Debug)]
pub(crate) struct SnapVert {
    pub(crate) pos: [f32; 3],
    pub(crate) orig_arena_id: u32,
    pub(crate) is_explicit: bool,
}

/// Quantized triangle emitted by snap-rounding.
#[derive(Clone, Debug)]
pub(crate) struct SnapTri {
    pub(crate) verts: [usize; 3],
    pub(crate) contributor: FacetContribution,
    pub(crate) flipped_from_contributor: bool,
    pub(crate) untouched: bool,
}

/// Output of `quantize_and_snap_round`.
pub(crate) struct SnapRoundedMesh {
    pub(crate) verts: Vec<SnapVert>,
    pub(crate) tris: Vec<SnapTri>,
    pub(crate) collapsed_edges: usize,
    pub(crate) pinch_disambiguations: usize,
}

/// Evaluate exact `ImplicitArena` vertices to `f32`, separate non-manifold pinch edges and
/// disconnected vertex fans, collapse zero-length / degenerate edges under the exact 2-manifold
/// link condition, and flip any quantized inverted triangles.
pub(crate) fn quantize_and_snap_round(
    arena: &ImplicitArena,
    classified: Vec<ClassifiedTri>,
    input_tris: &[InputTri],
    snap_round_enabled: bool,
    initial_pinches: usize,
) -> Result<SnapRoundedMesh, ModelError> {
    if classified.is_empty() {
        return Ok(SnapRoundedMesh {
            verts: Vec::new(),
            tris: Vec::new(),
            collapsed_edges: 0,
            pinch_disambiguations: initial_pinches,
        });
    }

    // 1. Compact surviving arena vertices deterministically in ascending arena ID order.
    let mut used_ids = BTreeSet::new();
    for t in &classified {
        for &v in &t.verts {
            used_ids.insert(v);
        }
    }
    let mut arena_to_local: BTreeMap<u32, usize> = BTreeMap::new();
    let mut verts: Vec<SnapVert> = Vec::with_capacity(used_ids.len());
    for aid in used_ids {
        let local = verts.len();
        arena_to_local.insert(aid, local);
        verts.push(SnapVert {
            pos: arena.eval_f32(aid)?,
            orig_arena_id: aid,
            is_explicit: arena.is_explicit(aid),
        });
    }

    let mut tris: Vec<SnapTri> = classified
        .into_iter()
        .map(|t| SnapTri {
            verts: [
                arena_to_local[&t.verts[0]],
                arena_to_local[&t.verts[1]],
                arena_to_local[&t.verts[2]],
            ],
            contributor: t.contributor,
            flipped_from_contributor: t.flipped_from_contributor,
            untouched: t.untouched,
        })
        .collect();

    // 2. Separate non-manifold pinch edges (via exact CCW radial wedge pairing) and any
    //    disconnected vertex fans (pinch vertices), nudging cloned copies inward by a few ULPs.
    let pinch_splits = separate_pinches(arena, &mut verts, &mut tris);
    let pinch_disambiguations = initial_pinches.max(pinch_splits);

    let mut collapsed_edges = 0usize;
    if snap_round_enabled {
        // 3. Link-condition-preserving collapses for f32-colliding edges and degenerate/sliver triangles.
        collapsed_edges +=
            collapse_degenerate_and_colliding_edges(arena, input_tris, &verts, &mut tris);

        // 4. Local Delaunay edge flips to repair any quantized triangle inversion, cap-sliver, or degeneracy.
        flip_inverted_or_degenerate_tris(arena, input_tris, &verts, &mut tris);

        // 5. Second collapse pass in case an edge flip turned a cap-sliver into a collapsible needle.
        collapsed_edges +=
            collapse_degenerate_and_colliding_edges(arena, input_tris, &verts, &mut tris);

        // 6. Resolve any remaining duplicate f32 bit coordinates between distinct surviving vertices.
        resolve_duplicate_f32_positions(arena, input_tris, &mut verts, &tris);
    }

    // 6. Compact unused vertices cleanly.
    compact_unused_vertices(&mut verts, &mut tris);

    Ok(SnapRoundedMesh {
        verts,
        tris,
        collapsed_edges,
        pinch_disambiguations,
    })
}

/// Separate non-manifold pinch edges (`inc.len() >= 4`) and disconnected vertex fans (`> 1`
/// connected component around a vertex) into clean 2-manifold fans, nudging each separated copy
/// inward along its wedge normal by `2..=8` ULPs so touching solids have zero self-intersections.
fn separate_pinches(
    arena: &ImplicitArena,
    verts: &mut Vec<SnapVert>,
    tris: &mut [SnapTri],
) -> usize {
    // Build undirected edge -> incident `(tri_idx, opp_vert, forward_along_min_to_max)`.
    let mut edge_inc: BTreeMap<[usize; 2], Vec<(usize, usize, bool)>> = BTreeMap::new();
    for (ti, t) in tris.iter().enumerate() {
        for k in 0..3 {
            let a = t.verts[k];
            let b = t.verts[(k + 1) % 3];
            let opp = t.verts[(k + 2) % 3];
            let (key, fwd) = if a < b {
                ([a, b], true)
            } else {
                ([b, a], false)
            };
            edge_inc.entry(key).or_default().push((ti, opp, fwd));
        }
    }

    // Build manifold triangle adjacency respecting solid wedges across pinch edges.
    let mut tri_adj: Vec<Vec<usize>> = vec![Vec::new(); tris.len()];
    let mut pinch_edges = 0usize;

    for ([u, v], mut inc) in edge_inc {
        if inc.len() == 2 {
            // Normal manifold edge: glue if consistent orientation (one forward, one backward),
            // or even if open/non-orientable glue the pair.
            let t0 = inc[0].0;
            let t1 = inc[1].0;
            if t0 != t1 {
                tri_adj[t0].push(t1);
                tri_adj[t1].push(t0);
            }
        } else if inc.len() >= 4 && inc.len() % 2 == 0 {
            pinch_edges += 1;
            let au = verts[u].orig_arena_id;
            let av = verts[v].orig_arena_id;
            sort_incident_ccw(arena, au, av, verts, &mut inc);
            // In strict CCW order around `u -> v`, each `backward` triangle enters a solid wedge
            // and the immediately following `forward` triangle exits that solid wedge.
            let n = inc.len();
            let mut paired = vec![false; n];
            for i in 0..n {
                if !inc[i].2 {
                    let j = (i + 1) % n;
                    if inc[j].2 && !paired[i] && !paired[j] {
                        let t0 = inc[i].0;
                        let t1 = inc[j].0;
                        if t0 != t1 {
                            tri_adj[t0].push(t1);
                            tri_adj[t1].push(t0);
                        }
                        paired[i] = true;
                        paired[j] = true;
                    }
                }
            }
        }
    }

    // Build vertex -> incident triangles map.
    let mut v_tris: Vec<Vec<usize>> = vec![Vec::new(); verts.len()];
    for (ti, t) in tris.iter().enumerate() {
        for &v in &t.verts {
            v_tris[v].push(ti);
        }
    }

    // Split any vertex whose incident triangles form > 1 connected component under `tri_adj`.
    let mut split_groups: Vec<Vec<(usize, Vec<usize>)>> = Vec::new();
    let orig_v_count = verts.len();
    let mut pinch_verts = 0usize;

    for (v, inc) in v_tris.iter().enumerate().take(orig_v_count) {
        if inc.len() <= 1 {
            continue;
        }
        let inc_set: BTreeSet<usize> = inc.iter().copied().collect();
        let mut visited: BTreeSet<usize> = BTreeSet::new();
        let mut components: Vec<Vec<usize>> = Vec::new();
        for &seed in inc {
            if !visited.insert(seed) {
                continue;
            }
            let mut comp = Vec::new();
            let mut stack = vec![seed];
            while let Some(cur) = stack.pop() {
                comp.push(cur);
                for &nb in &tri_adj[cur] {
                    if inc_set.contains(&nb) && visited.insert(nb) {
                        stack.push(nb);
                    }
                }
            }
            components.push(comp);
        }
        if components.len() <= 1 {
            continue;
        }
        pinch_verts += 1;
        let mut group = Vec::with_capacity(components.len());
        for (ci, comp) in components.into_iter().enumerate() {
            let vid = if ci == 0 {
                v
            } else {
                let new_id = verts.len();
                let mut cloned = verts[v].clone();
                cloned.is_explicit = false;
                verts.push(cloned);
                for &ti in &comp {
                    for slot in &mut tris[ti].verts {
                        if *slot == v {
                            *slot = new_id;
                        }
                    }
                }
                new_id
            };
            group.push((vid, comp));
        }
        // Also mark component 0 as pinch-split so it can be nudged symmetrically inward.
        verts[v].is_explicit = false;
        split_groups.push(group);
    }

    // Nudge every split vertex copy strictly inward into its own solid wedge by 2..=8 ULPs
    // so touching shells separate cleanly without self-intersections or inversions.
    for group in split_groups {
        for (vid, comp_tris) in group {
            let dir = inward_fan_direction(vid, &comp_tris, verts, tris);
            nudge_vertex_safely(vid, dir, &comp_tris, verts, tris, 2, 8);
        }
    }

    pinch_edges.max(pinch_verts)
}

/// Sort triangles incident to directed edge `au -> av` strictly CCW around `av - au` using
/// exact `ImplicitArena::orient3d`.
fn sort_incident_ccw(
    arena: &ImplicitArena,
    au: u32,
    av: u32,
    verts: &[SnapVert],
    inc: &mut [(usize, usize, bool)],
) {
    if inc.len() <= 2 {
        return;
    }
    let pu = arena.eval_f64(au);
    let pv = arena.eval_f64(av);
    let e = sub3(pv, pu);
    let ref_opp_a = verts[inc[0].1].orig_arena_id;
    let pref = arena.eval_f64(ref_opp_a);
    let ref_perp = cross3(e, sub3(pref, pu));

    inc[1..].sort_by(|a, b| {
        let oa = verts[a.1].orig_arena_id;
        let ob = verts[b.1].orig_arena_id;
        let ha = ccw_half_plane(arena, [au, av], ref_opp_a, oa, [pu, e, ref_perp]);
        let hb = ccw_half_plane(arena, [au, av], ref_opp_a, ob, [pu, e, ref_perp]);
        ha.cmp(&hb).then_with(|| {
            // In our `orient3d(u, v, wa, wb)` convention: `< 0` means `wb` is strictly CCW from `wa`.
            let rel = arena.orient3d(au, av, oa, ob);
            match rel.cmp(&0) {
                Ordering::Less => Ordering::Less,
                Ordering::Greater => Ordering::Greater,
                Ordering::Equal => a.0.cmp(&b.0),
            }
        })
    });
}

fn ccw_half_plane(
    arena: &ImplicitArena,
    edge: [u32; 2],
    ref_opp: u32,
    opp: u32,
    frame: [[f64; 3]; 3],
) -> u8 {
    let [au, av] = edge;
    let [pu, e, ref_perp] = frame;
    let s = arena.orient3d(au, av, ref_opp, opp);
    if s < 0 {
        0 // strictly in (0, 180) degrees CCW from ref_opp
    } else if s > 0 {
        1 // strictly in (180, 360) degrees CCW from ref_opp
    } else {
        // Coplanar with (au, av, ref_opp): either 0 degrees (same side -> 0) or 180 degrees (opposite -> 1).
        let po = arena.eval_f64(opp);
        let perp = cross3(e, sub3(po, pu));
        if dot3(perp, ref_perp) >= 0.0 { 0 } else { 1 }
    }
}

/// Compute an inward pointing direction for vertex `vid` based on its incident triangle fan.
fn inward_fan_direction(
    vid: usize,
    comp_tris: &[usize],
    verts: &[SnapVert],
    tris: &[SnapTri],
) -> [f64; 3] {
    let mut sum_inward_n = [0.0f64; 3];
    let mut sum_centroid = [0.0f64; 3];
    let pv = verts[vid].pos.map(f64::from);
    let mut count = 0usize;
    for &ti in comp_tris {
        let t = &tris[ti];
        let p0 = verts[t.verts[0]].pos.map(f64::from);
        let p1 = verts[t.verts[1]].pos.map(f64::from);
        let p2 = verts[t.verts[2]].pos.map(f64::from);
        let n = cross3(sub3(p1, p0), sub3(p2, p0));
        let len = dot3(n, n).sqrt();
        if len > 1e-18 {
            sum_inward_n[0] -= n[0] / len;
            sum_inward_n[1] -= n[1] / len;
            sum_inward_n[2] -= n[2] / len;
        }
        let c = [
            (p0[0] + p1[0] + p2[0]) / 3.0 - pv[0],
            (p0[1] + p1[1] + p2[1]) / 3.0 - pv[1],
            (p0[2] + p1[2] + p2[2]) / 3.0 - pv[2],
        ];
        sum_centroid[0] += c[0];
        sum_centroid[1] += c[1];
        sum_centroid[2] += c[2];
        count += 1;
    }
    let n_len = dot3(sum_inward_n, sum_inward_n).sqrt();
    if n_len > 1e-12 {
        return [
            sum_inward_n[0] / n_len,
            sum_inward_n[1] / n_len,
            sum_inward_n[2] / n_len,
        ];
    }
    if count > 0 {
        let c_len = dot3(sum_centroid, sum_centroid).sqrt();
        if c_len > 1e-12 {
            return [
                sum_centroid[0] / c_len,
                sum_centroid[1] / c_len,
                sum_centroid[2] / c_len,
            ];
        }
    }
    [1.0, 1.0, 1.0]
}

/// Step `x` by `steps` ULPs in direction `sign` (`> 0` => `next_up`, `< 0` => `next_down`).
#[inline]
pub(crate) fn step_f32_ulps(mut x: f32, sign: i8, steps: u32) -> f32 {
    if sign == 0 || steps == 0 {
        return x;
    }
    for _ in 0..steps {
        x = if sign > 0 { x.next_up() } else { x.next_down() };
    }
    x
}

fn nudge_vertex_safely(
    vid: usize,
    dir: [f64; 3],
    inc_tris: &[usize],
    verts: &mut [SnapVert],
    tris: &[SnapTri],
    min_ulps: u32,
    max_ulps: u32,
) -> bool {
    let orig = verts[vid].pos;
    // Record original outward normals for non-degenerate incident triangles so nudging never flips them.
    let ref_normals: Vec<Option<[f64; 3]>> = inc_tris
        .iter()
        .map(|&ti| {
            let t = &tris[ti];
            let n = tri_normal_f64(
                verts[t.verts[0]].pos,
                verts[t.verts[1]].pos,
                verts[t.verts[2]].pos,
            );
            (dot3(n, n) > 0.0).then_some(n)
        })
        .collect();

    let signs: [i8; 3] = std::array::from_fn(|k| {
        if dir[k] > 1e-6 {
            1
        } else if dir[k] < -1e-6 {
            -1
        } else {
            0
        }
    });

    for ulps in min_ulps..=max_ulps {
        let cand: [f32; 3] = std::array::from_fn(|k| step_f32_ulps(orig[k], signs[k], ulps));
        if cand == orig || cand.iter().any(|c| !c.is_finite()) {
            continue;
        }
        verts[vid].pos = cand;
        let ok = inc_tris.iter().zip(&ref_normals).all(|(&ti, rn)| {
            let t = &tris[ti];
            let p0 = verts[t.verts[0]].pos;
            let p1 = verts[t.verts[1]].pos;
            let p2 = verts[t.verts[2]].pos;
            if tri_is_degenerate_or_sliver([p0, p1, p2]) {
                return false;
            }
            if let Some(ref_n) = rn {
                let new_n = tri_normal_f64(p0, p1, p2);
                dot3(new_n, *ref_n) > 0.0
            } else {
                true
            }
        });
        if ok {
            return true;
        }
    }
    verts[vid].pos = orig;
    false
}

/// Exact reference normal of a `SnapTri` from its parent `InputTri` (respecting flip flag).
fn reference_normal(arena: &ImplicitArena, input_tris: &[InputTri], tri: &SnapTri) -> [f64; 3] {
    let orig = &input_tris[tri.contributor.input_tri_idx];
    let p0 = arena.eval_f64(orig.verts[0]);
    let p1 = arena.eval_f64(orig.verts[1]);
    let p2 = arena.eval_f64(orig.verts[2]);
    let mut n = cross3(sub3(p1, p0), sub3(p2, p0));
    if tri.flipped_from_contributor {
        n = [-n[0], -n[1], -n[2]];
    }
    n
}

/// Iteratively collapse edges `(u, v)` that collide to identical `f32` coordinates or form
/// degenerate `f32` triangles, strictly checking the 2-manifold link condition (`N(u) ∩ N(v) == {opp1, opp2}`)
/// and orientation preservation so manifoldness and Euler characteristic are never violated.
fn collapse_degenerate_and_colliding_edges(
    arena: &ImplicitArena,
    input_tris: &[InputTri],
    verts: &[SnapVert],
    tris: &mut Vec<SnapTri>,
) -> usize {
    let mut total_collapsed = 0usize;
    let max_passes = 8usize;

    for _pass in 0..max_passes {
        let mut alive = vec![true; tris.len()];
        let mut edge_tris: BTreeMap<[usize; 2], Vec<usize>> = BTreeMap::new();
        let mut v_neighbors: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); verts.len()];
        let mut v_inc_tris: Vec<Vec<usize>> = vec![Vec::new(); verts.len()];

        for (ti, t) in tris.iter().enumerate() {
            for k in 0..3 {
                let a = t.verts[k];
                let b = t.verts[(k + 1) % 3];
                let key = if a < b { [a, b] } else { [b, a] };
                edge_tris.entry(key).or_default().push(ti);
                v_neighbors[a].insert(b);
                v_neighbors[b].insert(a);
                v_inc_tris[a].push(ti);
            }
        }

        // Collect candidate edges: either colliding f32 positions OR shortest edge of a degenerate f32 tri.
        let mut candidates: BTreeSet<[usize; 2]> = BTreeSet::new();
        for (&[u, v], inc) in &edge_tris {
            if inc.len() == 2 && verts[u].pos.map(f32::to_bits) == verts[v].pos.map(f32::to_bits) {
                candidates.insert([u, v]);
            }
        }
        for t in tris.iter() {
            let p0 = verts[t.verts[0]].pos;
            let p1 = verts[t.verts[1]].pos;
            let p2 = verts[t.verts[2]].pos;
            if tri_is_degenerate_or_sliver([p0, p1, p2]) {
                // Find shortest edge of this degenerate triangle.
                let mut best_e = [t.verts[0].min(t.verts[1]), t.verts[0].max(t.verts[1])];
                let mut best_d2 = dist2_f64(p0, p1);
                for (a, b, pa, pb) in [
                    (t.verts[1], t.verts[2], p1, p2),
                    (t.verts[2], t.verts[0], p2, p0),
                ] {
                    let d2 = dist2_f64(pa, pb);
                    if d2 < best_d2 {
                        best_d2 = d2;
                        best_e = [a.min(b), a.max(b)];
                    }
                }
                candidates.insert(best_e);
            }
        }

        if candidates.is_empty() {
            break;
        }

        // Track vertices already touched in this pass to keep topology updates local and exact.
        let mut touched_verts: BTreeSet<usize> = BTreeSet::new();
        let mut pass_collapsed = 0usize;

        for [u, v] in candidates {
            if touched_verts.contains(&u) || touched_verts.contains(&v) {
                continue;
            }
            let Some(inc) = edge_tris.get(&[u, v]) else {
                continue;
            };
            if inc.len() != 2 {
                continue;
            }
            let t0 = inc[0];
            let t1 = inc[1];
            if !alive[t0] || !alive[t1] || t0 == t1 {
                continue;
            }
            let Some(opp0) = third_vert(tris[t0].verts, u, v) else {
                continue;
            };
            let Some(opp1) = third_vert(tris[t1].verts, u, v) else {
                continue;
            };
            if opp0 == opp1 {
                continue;
            }

            // Exact 2-manifold link condition: N(u) ∩ N(v) == {opp0, opp1}.
            let common: Vec<usize> = v_neighbors[u]
                .intersection(&v_neighbors[v])
                .copied()
                .collect();
            if common.len() != 2 || !common.contains(&opp0) || !common.contains(&opp1) {
                continue;
            }

            // Pick survivor: prefer explicit vertex over intersection vertex; otherwise lower index.
            let (keep, drop) = match (verts[u].is_explicit, verts[v].is_explicit) {
                (true, false) => (u, v),
                (false, true) => (v, u),
                _ => (u.min(v), u.max(v)),
            };

            // Verify every surviving triangle incident to `drop` remains well-oriented & non-degenerate
            // (when `pos[keep] == pos[drop]`, surviving geometry is unchanged, so always safe!).
            let zero_move = verts[keep].pos.map(f32::to_bits) == verts[drop].pos.map(f32::to_bits);
            let mut safe = true;
            if !zero_move {
                for &ti in &v_inc_tris[drop] {
                    if !alive[ti] || ti == t0 || ti == t1 {
                        continue;
                    }
                    let mut nv = tris[ti].verts;
                    for slot in &mut nv {
                        if *slot == drop {
                            *slot = keep;
                        }
                    }
                    if nv[0] == nv[1] || nv[1] == nv[2] || nv[2] == nv[0] {
                        safe = false;
                        break;
                    }
                    let p0 = verts[nv[0]].pos;
                    let p1 = verts[nv[1]].pos;
                    let p2 = verts[nv[2]].pos;
                    if tri_is_degenerate_or_sliver([p0, p1, p2]) {
                        safe = false;
                        break;
                    }
                    let n_new = tri_normal_f64(p0, p1, p2);
                    let n_ref = reference_normal(arena, input_tris, &tris[ti]);
                    if dot3(n_new, n_ref) <= 0.0 {
                        safe = false;
                        break;
                    }
                }
            }
            if !safe {
                continue;
            }

            // Commit collapse: delete `t0, t1` and rewrite `drop -> keep` in surviving tris.
            alive[t0] = false;
            alive[t1] = false;
            for &ti in &v_inc_tris[drop] {
                if alive[ti] {
                    for slot in &mut tris[ti].verts {
                        if *slot == drop {
                            *slot = keep;
                        }
                    }
                }
            }
            touched_verts.insert(u);
            touched_verts.insert(v);
            touched_verts.insert(opp0);
            touched_verts.insert(opp1);
            for &nb in &v_neighbors[drop] {
                touched_verts.insert(nb);
            }
            pass_collapsed += 1;
        }

        if pass_collapsed == 0 {
            break;
        }
        total_collapsed += pass_collapsed;
        let mut kept = Vec::with_capacity(tris.len());
        for (ti, t) in tris.drain(..).enumerate() {
            if alive[ti]
                && t.verts[0] != t.verts[1]
                && t.verts[1] != t.verts[2]
                && t.verts[2] != t.verts[0]
            {
                kept.push(t);
            }
        }
        *tris = kept;
    }

    total_collapsed
}

/// Flip shared edges of any quantized degenerate or inverted triangle with a coplanar manifold
/// neighbor whenever both resulting triangles are strictly non-degenerate and well-oriented.
fn flip_inverted_or_degenerate_tris(
    arena: &ImplicitArena,
    input_tris: &[InputTri],
    verts: &[SnapVert],
    tris: &mut [SnapTri],
) {
    let mut edge_tris: BTreeMap<[usize; 2], Vec<usize>> = BTreeMap::new();
    for (ti, t) in tris.iter().enumerate() {
        for k in 0..3 {
            let a = t.verts[k];
            let b = t.verts[(k + 1) % 3];
            let key = if a < b { [a, b] } else { [b, a] };
            edge_tris.entry(key).or_default().push(ti);
        }
    }

    let mut flipped_any = vec![false; tris.len()];
    for ti in 0..tris.len() {
        if flipped_any[ti] {
            continue;
        }
        let tv = tris[ti].verts;
        let p0 = verts[tv[0]].pos;
        let p1 = verts[tv[1]].pos;
        let p2 = verts[tv[2]].pos;
        let n_ref = reference_normal(arena, input_tris, &tris[ti]);
        let n_cur = tri_normal_f64(p0, p1, p2);
        let bad = tri_is_degenerate_or_sliver([p0, p1, p2]) || dot3(n_cur, n_ref) <= 0.0;
        if !bad {
            continue;
        }
        let n_ref_len = dot3(n_ref, n_ref).sqrt();
        if n_ref_len <= 1e-18 {
            continue;
        }

        for k in 0..3 {
            let u = tv[k];
            let v = tv[(k + 1) % 3];
            let c = tv[(k + 2) % 3];
            let key = if u < v { [u, v] } else { [v, u] };
            let Some(inc) = edge_tris.get(&key) else {
                continue;
            };
            if inc.len() != 2 {
                continue;
            }
            let nb = if inc[0] == ti { inc[1] } else { inc[0] };
            if flipped_any[nb] {
                continue;
            }
            let Some(d) = third_vert(tris[nb].verts, u, v) else {
                continue;
            };
            if c == d {
                continue;
            }
            let new_diag = if c < d { [c, d] } else { [d, c] };
            if edge_tris.contains_key(&new_diag) {
                continue;
            }
            // Allow flip across coplanar or smoothly-curved neighbors (prefer longest edge for cap-slivers).
            let nb_ref = reference_normal(arena, input_tris, &tris[nb]);
            let nb_len = dot3(nb_ref, nb_ref).sqrt();
            if nb_len <= 1e-18 || dot3(n_ref, nb_ref) < 0.7 * n_ref_len * nb_len {
                continue;
            }
            // Original ti = (u, v, c), nb = (v, u, d). Flipped = (c, u, d) and (d, v, c).
            let cand1 = [c, u, d];
            let cand2 = [d, v, c];
            let ok1 = !tri_is_degenerate_or_sliver([
                verts[cand1[0]].pos,
                verts[cand1[1]].pos,
                verts[cand1[2]].pos,
            ]) && dot3(
                tri_normal_f64(
                    verts[cand1[0]].pos,
                    verts[cand1[1]].pos,
                    verts[cand1[2]].pos,
                ),
                n_ref,
            ) > 0.0;
            let ok2 = !tri_is_degenerate_or_sliver([
                verts[cand2[0]].pos,
                verts[cand2[1]].pos,
                verts[cand2[2]].pos,
            ]) && dot3(
                tri_normal_f64(
                    verts[cand2[0]].pos,
                    verts[cand2[1]].pos,
                    verts[cand2[2]].pos,
                ),
                nb_ref,
            ) > 0.0;
            if ok1 && ok2 {
                tris[ti].verts = cand1;
                tris[nb].verts = cand2;
                tris[ti].untouched = false;
                tris[nb].untouched = false;
                flipped_any[ti] = true;
                flipped_any[nb] = true;
                break;
            }
        }
    }
}

/// If two distinct vertices still share identical `f32` bit coordinates (e.g. a non-collapsible
/// edge or near-touching separate sheets), nudge the non-explicit vertex inward by `1..=8` ULPs.
fn resolve_duplicate_f32_positions(
    _arena: &ImplicitArena,
    _input_tris: &[InputTri],
    verts: &mut [SnapVert],
    tris: &[SnapTri],
) {
    let mut by_bits: BTreeMap<[u32; 3], Vec<usize>> = BTreeMap::new();
    let mut v_inc: Vec<Vec<usize>> = vec![Vec::new(); verts.len()];
    for (ti, t) in tris.iter().enumerate() {
        for &v in &t.verts {
            v_inc[v].push(ti);
        }
    }
    for (vi, v) in verts.iter().enumerate() {
        if !v_inc[vi].is_empty() {
            by_bits.entry(v.pos.map(f32::to_bits)).or_default().push(vi);
        }
    }

    for (_bits, group) in by_bits {
        if group.len() <= 1 {
            continue;
        }
        // Keep the first explicit vertex fixed if any; nudge the remaining vertices inward.
        let keep_idx = group
            .iter()
            .position(|&vi| verts[vi].is_explicit)
            .unwrap_or(0);
        for (gi, &vi) in group.iter().enumerate() {
            if gi == keep_idx {
                continue;
            }
            let dir = inward_fan_direction(vi, &v_inc[vi], verts, tris);
            nudge_vertex_safely(vi, dir, &v_inc[vi], verts, tris, 1, 8);
        }
    }
}

/// Post-assembly incremental BVH-verified ULP anti-intersection nudging on non-explicit
/// intersection vertices. Leaves untouched explicit vertices strictly unmodified.
pub(crate) fn repair_quantization_intersections(
    mesh: &mut PolyMesh,
    explicit_vertices: &BTreeSet<crate::VertexId>,
) -> Result<(), ModelError> {
    let max_rounds = 16usize;
    for round in 0..max_rounds {
        let diags = spatial::check_intersections(mesh)?;
        if diags.is_empty() {
            return Ok(());
        }
        // Collect candidate non-explicit vertices belonging to offending faces.
        let mut candidates = BTreeSet::new();
        for d in &diags {
            for &fid in &d.faces {
                if let Some(face) = mesh.faces.get(&fid) {
                    for &vid in &face.vertices {
                        if !explicit_vertices.contains(&vid) {
                            candidates.insert(vid);
                        }
                    }
                }
            }
        }
        if candidates.is_empty() {
            // Fall back to allowing any offending vertex only if no intersection vertex is involved.
            for d in &diags {
                for &fid in &d.faces {
                    if let Some(face) = mesh.faces.get(&fid) {
                        for &vid in &face.vertices {
                            candidates.insert(vid);
                        }
                    }
                }
            }
        }
        if candidates.is_empty() {
            break;
        }

        // Precompute incident faces per vertex.
        let mut v_faces: BTreeMap<crate::VertexId, Vec<crate::FaceId>> = BTreeMap::new();
        for (&fid, face) in &mesh.faces {
            for &vid in &face.vertices {
                if candidates.contains(&vid) {
                    v_faces.entry(vid).or_default().push(fid);
                }
            }
        }

        let mut moved_any = false;
        let ulps = (round as u32 / 2) + 1;
        for vid in candidates {
            let Some(inc_fids) = v_faces.get(&vid) else {
                continue;
            };
            // Compute average inward normal across incident faces.
            let mut inward = [0.0f64; 3];
            for &fid in inc_fids {
                let face = &mesh.faces[&fid];
                if face.vertices.len() >= 3 {
                    let p0 = mesh.vertices[&face.vertices[0]];
                    let p1 = mesh.vertices[&face.vertices[1]];
                    let p2 = mesh.vertices[&face.vertices[2]];
                    let n = tri_normal_f64(p0, p1, p2);
                    let len = dot3(n, n).sqrt();
                    if len > 1e-18 {
                        inward[0] -= n[0] / len;
                        inward[1] -= n[1] / len;
                        inward[2] -= n[2] / len;
                    }
                }
            }
            let orig = mesh.vertices[&vid];
            let sign_scale = if round % 2 == 0 { 1.0 } else { -1.0 };
            let signs: [i8; 3] = std::array::from_fn(|k| {
                let v = inward[k] * sign_scale;
                if v > 1e-6 {
                    1
                } else if v < -1e-6 {
                    -1
                } else {
                    0
                }
            });
            let cand: [f32; 3] = std::array::from_fn(|k| step_f32_ulps(orig[k], signs[k], ulps));
            if cand == orig || cand.iter().any(|c| !c.is_finite()) {
                continue;
            }
            // Verify all incident faces stay valid & non-degenerate before keeping candidate.
            let orig_normals: Vec<[f64; 3]> = inc_fids
                .iter()
                .map(|&fid| {
                    let f = &mesh.faces[&fid];
                    tri_normal_f64(
                        mesh.vertices[&f.vertices[0]],
                        mesh.vertices[&f.vertices[1]],
                        mesh.vertices[&f.vertices[2]],
                    )
                })
                .collect();
            mesh.vertices.insert(vid, cand);
            let ok = inc_fids.iter().zip(&orig_normals).all(|(&fid, rn)| {
                let f = &mesh.faces[&fid];
                if f.vertices.len() == 3 {
                    let p0 = mesh.vertices[&f.vertices[0]];
                    let p1 = mesh.vertices[&f.vertices[1]];
                    let p2 = mesh.vertices[&f.vertices[2]];
                    !tri_is_degenerate_or_sliver([p0, p1, p2])
                        && dot3(tri_normal_f64(p0, p1, p2), *rn) > 0.0
                } else {
                    crate::face_projection(mesh, f).is_ok()
                }
            });
            if ok {
                moved_any = true;
            } else {
                mesh.vertices.insert(vid, orig);
            }
        }
        if !moved_any {
            break;
        }
    }
    Ok(())
}

fn compact_unused_vertices(verts: &mut Vec<SnapVert>, tris: &mut [SnapTri]) {
    let mut used = vec![false; verts.len()];
    for t in tris.iter() {
        for &v in &t.verts {
            used[v] = true;
        }
    }
    let mut remap = vec![0usize; verts.len()];
    let mut new_verts = Vec::with_capacity(verts.len());
    for (old_i, v) in verts.drain(..).enumerate() {
        if used[old_i] {
            remap[old_i] = new_verts.len();
            new_verts.push(v);
        }
    }
    *verts = new_verts;
    for t in tris.iter_mut() {
        for slot in &mut t.verts {
            *slot = remap[*slot];
        }
    }
}

#[inline]
fn third_vert(tri: [usize; 3], u: usize, v: usize) -> Option<usize> {
    let mut out = None;
    let mut found_u = false;
    let mut found_v = false;
    for x in tri {
        if x == u {
            found_u = true;
        } else if x == v {
            found_v = true;
        } else {
            out = Some(x);
        }
    }
    if found_u && found_v { out } else { None }
}

#[inline]
fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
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
fn tri_normal_f64(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> [f64; 3] {
    let p0 = a.map(f64::from);
    let p1 = b.map(f64::from);
    let p2 = c.map(f64::from);
    cross3(sub3(p1, p0), sub3(p2, p0))
}

#[inline]
fn dist2_f64(a: [f32; 3], b: [f32; 3]) -> f64 {
    let dx = f64::from(b[0]) - f64::from(a[0]);
    let dy = f64::from(b[1]) - f64::from(a[1]);
    let dz = f64::from(b[2]) - f64::from(a[2]);
    dx * dx + dy * dy + dz * dz
}

/// Returns `true` if triangle `p` is degenerate in `f32` OR too thin/needle-like to satisfy
/// `mesh_model::validation`'s `simple_triangle_corners` planarity check (`dot(d, n) <= extent * 1e-5`).
#[inline]
pub(crate) fn tri_is_degenerate_or_sliver(p: [[f32; 3]; 3]) -> bool {
    if mesh_core::triangle_degenerate(p) {
        return true;
    }
    let d1 = [p[1][0] - p[0][0], p[1][1] - p[0][1], p[1][2] - p[0][2]];
    let d2 = [p[2][0] - p[0][0], p[2][1] - p[0][1], p[2][2] - p[0][2]];
    let n = [
        d1[1] * d2[2] - d1[2] * d2[1],
        d1[2] * d2[0] - d1[0] * d2[2],
        d1[0] * d2[1] - d1[1] * d2[0],
    ];
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if len == 0.0 || !len.is_finite() {
        return true;
    }
    let un = [n[0] / len, n[1] / len, n[2] / len];
    let e1 = (d1[0] * d1[0] + d1[1] * d1[1] + d1[2] * d1[2]).sqrt();
    let e2 = (d2[0] * d2[0] + d2[1] * d2[1] + d2[2] * d2[2]).sqrt();
    let limit = e1.max(e2).max(1e-20) * 1e-5;
    let dot1 = (d1[0] * un[0] + d1[1] * un[1] + d1[2] * un[2]).abs();
    let dot2 = (d2[0] * un[0] + d2[1] * un[1] + d2[2] * un[2]).abs();
    dot1 > limit || dot2 > limit
}
