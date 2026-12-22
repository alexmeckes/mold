//! Patch-level inside/outside winding classification (exact BVH-accelerated ray-parity AND
//! generalized winding numbers for open/noisy shells), N-ary Boolean truth-table evaluation,
//! and radial dihedral sorting for non-manifold pinch edge disambiguation.

use super::arrangement::{
    Arrangement, ArrangementFacet, FacetContribution, exact_ray_triangle_crossing,
};
use super::implicit::ImplicitArena;
use crate::{ModelError, unsupported};
use std::collections::{BTreeMap, BTreeSet};

/// Boolean set operation supported by the exact local arrangement engine (including `Xor` and N-ary).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArrangementBooleanKind {
    Union,
    Difference,
    Intersection,
    Xor,
}

/// Inside/outside classification oracle for arrangement Booleans.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BooleanMode {
    /// Exact ray-parity signed winding numbers over closed solids (default).
    #[default]
    ExactSolid,
    /// Generalized Winding Numbers (Van Oosterom–Strackee solid angle sum, `w >= 0.5`),
    /// supporting open shells and noisy/messy operands.
    GeneralizedWinding,
}

/// One surviving oriented triangle selected by the Boolean classifier.
#[derive(Clone, Debug)]
pub(crate) struct ClassifiedTri {
    pub(crate) verts: [u32; 3],
    pub(crate) contributor: FacetContribution,
    pub(crate) flipped_from_contributor: bool,
    /// `true` if this triangle came from a non-split untouched input triangle.
    pub(crate) untouched: bool,
}

pub(crate) struct ClassificationResult {
    pub(crate) tris: Vec<ClassifiedTri>,
    pub(crate) pinch_disambiguations: usize,
}

#[inline]
fn eval_predicate(kind: ArrangementBooleanKind, winding: &[i32]) -> bool {
    match kind {
        ArrangementBooleanKind::Union => winding.iter().any(|&w| w > 0),
        ArrangementBooleanKind::Difference => {
            winding[0] > 0 && winding[1..].iter().all(|&w| w <= 0)
        }
        ArrangementBooleanKind::Intersection => winding.iter().all(|&w| w > 0),
        ArrangementBooleanKind::Xor => (winding.iter().filter(|&&w| w > 0).count() % 2) == 1,
    }
}

/// Classify every canonical arrangement facet using connected-patch flood-fill + 1 ray per patch,
/// evaluate the Boolean truth table, and disambiguate any non-manifold pinch edges.
pub(crate) fn classify_arrangement(
    arr: &Arrangement,
    operand_count: usize,
    kind: ArrangementBooleanKind,
    mode: BooleanMode,
) -> Result<ClassificationResult, ModelError> {
    let facet_count = arr.facets.len();
    if facet_count == 0 {
        return Ok(ClassificationResult {
            tris: Vec::new(),
            pinch_disambiguations: 0,
        });
    }

    // 1. Build undirected edge -> incident facets map to identify seam/branch edges.
    let mut edge_facets: BTreeMap<[u32; 2], Vec<usize>> = BTreeMap::new();
    for (fi, f) in arr.facets.iter().enumerate() {
        for k in 0..3 {
            let a = f.verts[k];
            let b = f.verts[(k + 1) % 3];
            let key = if a < b { [a, b] } else { [b, a] };
            edge_facets.entry(key).or_default().push(fi);
        }
    }

    // Precompute per-facet contributor signature `(mesh_idx, same_orientation)` for patch grouping.
    let facet_sig = |fi: usize| -> Vec<(usize, bool)> {
        let mut s: Vec<(usize, bool)> = arr.facets[fi]
            .contributors
            .iter()
            .map(|c| (c.mesh_idx, c.same_orientation))
            .collect();
        s.sort();
        s.dedup();
        s
    };

    // Build manifold non-seam adjacency for patch flood-fill.
    // Two facets sharing edge `e` belong to the same continuous winding patch when:
    // - `e` has exactly 2 incident facets `(f0, f1)` (not a branch/seam edge), AND
    // - `f0` and `f1` have identical contributing mesh sets (accounting for relative edge orientation).
    let mut adj: Vec<Vec<(usize, bool)>> = vec![Vec::new(); facet_count];
    for (edge, inc) in &edge_facets {
        if inc.len() != 2 {
            continue;
        }
        let f0 = inc[0];
        let f1 = inc[1];
        if f0 == f1 {
            continue;
        }
        let d0 = directed_edge_sign(arr.facets[f0].verts, *edge);
        let d1 = directed_edge_sign(arr.facets[f1].verts, *edge);
        let same_side = d0 != d1; // Opposite traversal of shared edge => consistent orientation!
        let s0 = facet_sig(f0);
        let mut s1 = facet_sig(f1);
        if !same_side {
            for item in &mut s1 {
                item.1 = !item.1;
            }
            s1.sort();
        }
        if s0 == s1 {
            adj[f0].push((f1, same_side));
            adj[f1].push((f0, same_side));
        }
    }

    // 2. Flood-fill connected patches (storing each facet's orientation relative to patch seed).
    let mut visited = vec![false; facet_count];
    let mut patches: Vec<Vec<(usize, bool)>> = Vec::new();
    for seed in 0..facet_count {
        if visited[seed] {
            continue;
        }
        let mut patch = Vec::new();
        let mut stack = vec![(seed, true)];
        visited[seed] = true;
        while let Some((fi, rel_same)) = stack.pop() {
            patch.push((fi, rel_same));
            for &(nb, edge_same) in &adj[fi] {
                if !visited[nb] {
                    visited[nb] = true;
                    stack.push((nb, rel_same == edge_same));
                }
            }
        }
        patches.push(patch);
    }

    // 3. Classify each patch once using exact ray-parity (or GWN), then emit surviving facets.
    let mut surviving: Vec<ClassifiedTri> = Vec::with_capacity(facet_count);
    let mut ray_candidates = Vec::new();

    for patch in patches {
        let (seed_fi, _) = patch[0];
        let seed_facet = &arr.facets[seed_fi];

        // Compute exact winding numbers `(w_pos, w_neg)` on the `+normal(seed)` and `-normal(seed)` sides.
        let (w_pos, w_neg) = match mode {
            BooleanMode::ExactSolid => {
                classify_facet_exact_ray(arr, seed_facet, operand_count, &mut ray_candidates)?
            }
            BooleanMode::GeneralizedWinding => classify_facet_gwn(arr, seed_facet, operand_count),
        };

        let in_pos = eval_predicate(kind, &w_pos);
        let in_neg = eval_predicate(kind, &w_neg);
        if in_pos == in_neg {
            continue; // Strictly interior or strictly exterior -> discard whole patch!
        }
        // Outward normal should point toward the exterior side (`!in`).
        // If `!in_pos && in_neg`, seed's `+normal` already points outward (`keep_seed_orient = true`).
        // If `in_pos && !in_neg`, seed's `+normal` points inward -> flip (`keep_seed_orient = false`).
        let keep_seed_orient = !in_pos && in_neg;

        for (fi, rel_same) in patch {
            let facet = &arr.facets[fi];
            let want_facet_same = if rel_same {
                keep_seed_orient
            } else {
                !keep_seed_orient
            };
            let out_verts = if want_facet_same {
                facet.verts
            } else {
                [facet.verts[0], facet.verts[2], facet.verts[1]]
            };

            // Pick canonical contributor (prefer lowest mesh_idx matching outward orientation,
            // else lowest mesh_idx overall so source material/UVs win on coplanar faces).
            let contributor = facet
                .contributors
                .iter()
                .copied()
                .find(|c| c.same_orientation == want_facet_same)
                .unwrap_or(facet.contributors[0]);
            let flipped_from_contributor = contributor.same_orientation != want_facet_same;
            let orig = &arr.input_tris[contributor.input_tri_idx];
            let untouched =
                facet.contributors.len() == 1 && same_unordered_tri(out_verts, orig.verts);

            surviving.push(ClassifiedTri {
                verts: out_verts,
                contributor,
                flipped_from_contributor,
                untouched,
            });
        }
    }

    // 4. Check & radially sort any non-manifold pinch edges (e.g. kissing cubes sharing an edge).
    let pinch_disambiguations = count_and_sort_pinch_edges(&arr.arena, &mut surviving);

    Ok(ClassificationResult {
        tris: surviving,
        pinch_disambiguations,
    })
}

#[inline]
fn directed_edge_sign(tri: [u32; 3], key: [u32; 2]) -> i8 {
    for k in 0..3 {
        let a = tri[k];
        let b = tri[(k + 1) % 3];
        if a == key[0] && b == key[1] {
            return 1;
        }
        if a == key[1] && b == key[0] {
            return -1;
        }
    }
    0
}

#[inline]
fn same_unordered_tri(a: [u32; 3], b: [u32; 3]) -> bool {
    (a[0] == b[0] || a[0] == b[1] || a[0] == b[2])
        && (a[1] == b[0] || a[1] == b[1] || a[1] == b[2])
        && (a[2] == b[0] || a[2] == b[1] || a[2] == b[2])
}

/// Exact BVH-accelerated ray-parity classification for a single seed facet.
/// Returns `(w_pos, w_neg)` on the `+normal(facet)` and `-normal(facet)` sides.
fn classify_facet_exact_ray(
    arr: &Arrangement,
    facet: &ArrangementFacet,
    operand_count: usize,
    candidates: &mut Vec<usize>,
) -> Result<(Vec<i32>, Vec<i32>), ModelError> {
    let sample = arr.arena.exact_barycenter(facet.verts);
    let sample_f64 = sample.eval_f64(arr.arena.unit_shift());

    // Exact facet normal direction in f64 (used only to pick ray hemisphere; exact sign checked below).
    let p0 = arr.arena.eval_f64(facet.verts[0]);
    let p1 = arr.arena.eval_f64(facet.verts[1]);
    let p2 = arr.arena.eval_f64(facet.verts[2]);
    let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
    let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
    let n_f64 = [
        e1[1] * e2[2] - e1[2] * e2[1],
        e1[2] * e2[0] - e1[0] * e2[2],
        e1[0] * e2[1] - e1[1] * e2[0],
    ];

    // Collect parent input triangles belonging to this facet so we skip them when shooting from `+normal`.
    let own_tris: BTreeSet<usize> = facet.contributors.iter().map(|c| c.input_tri_idx).collect();

    // Compute exact per-operand winding jump across `facet` from `+normal` side to `-normal` side.
    let mut delta = vec![0i32; operand_count];
    for c in &facet.contributors {
        delta[c.mesh_idx] += if c.same_orientation { 1 } else { -1 };
    }

    // Try up to 64 deterministic quadratic directions `d = ±[1, k, k^2 + 1]` in the `+normal` hemisphere.
    for k in 1..=64i64 {
        let mut dir = [1i64, k, k * k + 1];
        let mut df = [1.0, k as f64, (k * k + 1) as f64];
        let dot_n = n_f64[0] * df[0] + n_f64[1] * df[1] + n_f64[2] * df[2];
        if dot_n == 0.0 {
            continue;
        }
        if dot_n < 0.0 {
            dir = [-dir[0], -dir[1], -dir[2]];
            df = [-df[0], -df[1], -df[2]];
        }
        // Verify with exact BigInt that `dir` strictly points into the `+normal(facet)` half-space.
        let exact_hemisphere = exact_ray_dot_normal(&arr.arena, facet.verts, dir);
        if exact_hemisphere == 0 {
            continue;
        }
        if exact_hemisphere < 0 {
            dir = [-dir[0], -dir[1], -dir[2]];
            df = [-df[0], -df[1], -df[2]];
        }

        let mut w_pos = vec![0i32; operand_count];
        let mut ambiguous = false;
        for (m, bvh) in arr.operand_bvhs.iter().enumerate() {
            bvh.query_ray(sample_f64, df, candidates);
            let mut w = 0i32;
            for &ti in candidates.iter() {
                if own_tris.contains(&ti) {
                    continue;
                }
                match exact_ray_triangle_crossing(
                    &arr.arena,
                    &sample,
                    dir,
                    arr.input_tris[ti].verts,
                ) {
                    Ok(sign) => w += sign,
                    Err(()) => {
                        ambiguous = true;
                        break;
                    }
                }
            }
            if ambiguous {
                break;
            }
            w_pos[m] = w;
        }
        if !ambiguous {
            let w_neg: Vec<i32> = w_pos.iter().zip(&delta).map(|(&wp, &d)| wp + d).collect();
            return Ok((w_pos, w_neg));
        }
    }

    Err(unsupported(
        "exact ray-parity classification could not find a non-grazing ray direction",
    ))
}

fn exact_ray_dot_normal(arena: &ImplicitArena, tri: [u32; 3], dir: [i64; 3]) -> i8 {
    use num_bigint::BigInt;
    use num_traits::Signed;
    let (p0, d0) = arena.exact_homo(tri[0]).to_big_parts();
    let (p1, d1) = arena.exact_homo(tri[1]).to_big_parts();
    let (p2, d2) = arena.exact_homo(tri[2]).to_big_parts();
    let u = std::array::from_fn::<BigInt, 3, _>(|k| &d0 * &p1[k] - &d1 * &p0[k]);
    let v = std::array::from_fn::<BigInt, 3, _>(|k| &d0 * &p2[k] - &d2 * &p0[k]);
    let n = [
        &u[1] * &v[2] - &u[2] * &v[1],
        &u[2] * &v[0] - &u[0] * &v[2],
        &u[0] * &v[1] - &u[1] * &v[0],
    ];
    let d =
        &n[0] * BigInt::from(dir[0]) + &n[1] * BigInt::from(dir[1]) + &n[2] * BigInt::from(dir[2]);
    if d.is_positive() {
        1
    } else if d.is_negative() {
        -1
    } else {
        0
    }
}

/// Generalized Winding Number classification (`w >= 0.5` => inside) for open or noisy meshes,
/// using exact Van Oosterom–Strackee solid angles.
fn classify_facet_gwn(
    arr: &Arrangement,
    facet: &ArrangementFacet,
    operand_count: usize,
) -> (Vec<i32>, Vec<i32>) {
    let p0 = arr.arena.eval_f64(facet.verts[0]);
    let p1 = arr.arena.eval_f64(facet.verts[1]);
    let p2 = arr.arena.eval_f64(facet.verts[2]);
    let center = [
        (p0[0] + p1[0] + p2[0]) / 3.0,
        (p0[1] + p1[1] + p2[1]) / 3.0,
        (p0[2] + p1[2] + p2[2]) / 3.0,
    ];
    let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
    let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
    let n = [
        e1[1] * e2[2] - e1[2] * e2[1],
        e1[2] * e2[0] - e1[0] * e2[2],
        e1[0] * e2[1] - e1[1] * e2[0],
    ];
    let n_len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    let unit_n = if n_len > 1e-18 {
        [n[0] / n_len, n[1] / n_len, n[2] / n_len]
    } else {
        [0.0, 0.0, 1.0]
    };
    let scale = p0[0].abs().max(p0[1].abs()).max(p0[2].abs()).max(1.0);
    let eps = 1e-5 * scale;
    let q_pos = [
        center[0] + unit_n[0] * eps,
        center[1] + unit_n[1] * eps,
        center[2] + unit_n[2] * eps,
    ];
    let q_neg = [
        center[0] - unit_n[0] * eps,
        center[1] - unit_n[1] * eps,
        center[2] - unit_n[2] * eps,
    ];

    let mut w_pos = vec![0i32; operand_count];
    let mut w_neg = vec![0i32; operand_count];
    for m in 0..operand_count {
        let wp = generalized_winding_number_point(arr, m, q_pos);
        let wn = generalized_winding_number_point(arr, m, q_neg);
        w_pos[m] = i32::from(wp >= 0.5);
        w_neg[m] = i32::from(wn >= 0.5);
    }
    (w_pos, w_neg)
}

/// Exact Van Oosterom–Strackee solid angle winding number of operand `mesh_idx` at query point `q`.
pub(crate) fn generalized_winding_number_point(
    arr: &Arrangement,
    mesh_idx: usize,
    q: [f64; 3],
) -> f64 {
    let mut omega = 0.0f64;
    for &ti in arr.operand_bvhs[mesh_idx].all_indices() {
        let t = &arr.input_tris[ti];
        let a = sub3(arr.arena.eval_f64(t.verts[0]), q);
        let b = sub3(arr.arena.eval_f64(t.verts[1]), q);
        let c = sub3(arr.arena.eval_f64(t.verts[2]), q);
        omega += solid_angle_triangle(a, b, c);
    }
    omega / (4.0 * std::f64::consts::PI)
}

/// Public Generalized Winding Number helper for arbitrary `PolyMesh` query points (usable on
/// open or noisy shells). Returns `~1.0` inside, `~0.0` outside.
pub fn generalized_winding_number(
    mesh: &crate::PolyMesh,
    point: [f64; 3],
) -> Result<f64, ModelError> {
    let mut omega = 0.0f64;
    for face in mesh.faces.values() {
        for corners in crate::face_triangles(mesh, face)? {
            let a = sub3(
                mesh.vertices[&face.vertices[corners[0]]].map(f64::from),
                point,
            );
            let b = sub3(
                mesh.vertices[&face.vertices[corners[1]]].map(f64::from),
                point,
            );
            let c = sub3(
                mesh.vertices[&face.vertices[corners[2]]].map(f64::from),
                point,
            );
            omega += solid_angle_triangle(a, b, c);
        }
    }
    Ok(omega / (4.0 * std::f64::consts::PI))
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
fn solid_angle_triangle(a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> f64 {
    let la = dot3(a, a).sqrt();
    let lb = dot3(b, b).sqrt();
    let lc = dot3(c, c).sqrt();
    if la <= 1e-18 || lb <= 1e-18 || lc <= 1e-18 {
        return 0.0;
    }
    let det = a[0] * (b[1] * c[2] - b[2] * c[1])
        + a[1] * (b[2] * c[0] - b[0] * c[2])
        + a[2] * (b[0] * c[1] - b[1] * c[0]);
    let denom = la * lb * lc + dot3(a, b) * lc + dot3(b, c) * la + dot3(c, a) * lb;
    2.0 * det.atan2(denom)
}

/// Detect non-manifold pinch edges (`incident.len() > 2`, e.g., kissing solids touching along
/// a shared edge) and order their incident triangles radially around the shared edge via exact
/// `orient3d` dihedral comparisons, recording how many pinch edges were disambiguated.
fn count_and_sort_pinch_edges(arena: &ImplicitArena, tris: &mut [ClassifiedTri]) -> usize {
    let mut edge_inc: BTreeMap<[u32; 2], Vec<(usize, u32, bool)>> = BTreeMap::new();
    for (ti, t) in tris.iter().enumerate() {
        for k in 0..3 {
            let a = t.verts[k];
            let b = t.verts[(k + 1) % 3];
            let opp = t.verts[(k + 2) % 3];
            let (key, forward) = if a < b {
                ([a, b], true)
            } else {
                ([b, a], false)
            };
            edge_inc.entry(key).or_default().push((ti, opp, forward));
        }
    }
    let mut pinch_count = 0usize;
    for ([u, v], mut inc) in edge_inc {
        if inc.len() <= 2 {
            continue;
        }
        pinch_count += 1;
        // Sort radially around directed edge u -> v using exact `orient3d(u, v, ref_opp, opp)`
        // splitting into upper/lower half-planes relative to reference triangle `inc[0]`.
        let ref_opp = inc[0].1;
        inc[1..].sort_by(|a, b| {
            let sa = arena.orient3d(u, v, ref_opp, a.1);
            let sb = arena.orient3d(u, v, ref_opp, b.1);
            let half_a = sa < 0;
            let half_b = sb < 0;
            half_a.cmp(&half_b).then_with(|| {
                let rel = arena.orient3d(u, v, a.1, b.1);
                match rel.cmp(&0) {
                    std::cmp::Ordering::Greater => std::cmp::Ordering::Less,
                    std::cmp::Ordering::Less => std::cmp::Ordering::Greater,
                    std::cmp::Ordering::Equal => a.0.cmp(&b.0),
                }
            })
        });
    }
    pinch_count
}
