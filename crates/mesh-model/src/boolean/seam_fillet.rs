//! Exact Boolean-Seam Auto-Filleting (`boolean_with_seam_fillet`).
//!
//! Runs the exact local arrangement Boolean (`boolean_arrangement`) between two closed solids,
//! extracts the exact intersection seam edge loops separating operand-A faces from operand-B
//! faces, and applies auto-clamping general beveling/filleting along the seam so CSG unions,
//! differences, and intersections produce smooth, chamfered or rounded transitions instead of
//! razor-sharp creases.

use super::repolygonize::{ArrangementOptions, boolean_arrangement};
use super::{ArrangementBooleanKind, BooleanKind};
use crate::general_bevel::general_bevel_edges;
use crate::{
    EdgeId, FaceId, ModelError, PolyMesh, VertexId, cross, dot, invalid, key,
    rebuild_edges_with_boundary, validate,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Configuration for [`boolean_with_seam_fillet`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct SeamFilletOptions {
    /// Requested bevel/fillet half-width in model units (`> 0.0`, default `0.04`).
    pub width: f64,
    /// Number of bevel profile segments (`1..=16`, default `2`).
    pub segments: usize,
    /// Fillet profile curvature in `0.0..=1.0` (`0.5` = circular arc, `0.0` = flat chamfer,
    /// `> 0.5` = tighter convex profile; default `0.5`).
    pub profile: f64,
    /// Automatically clamp bevel width against local edge/face clearance so tight Boolean
    /// seams never overshoot or self-intersect (default `true`).
    pub auto_clamp: bool,
}

impl Default for SeamFilletOptions {
    fn default() -> Self {
        Self {
            width: 0.04,
            segments: 2,
            profile: 0.5,
            auto_clamp: true,
        }
    }
}

/// Deterministic summary report emitted by [`boolean_with_seam_fillet`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SeamFilletReport {
    /// Number of geometric Boolean intersection seam edges extracted between operands A and B.
    pub seam_edge_count: usize,
    /// Number of seam edges successfully filleted/beveled.
    pub filleted_edge_count: usize,
    /// Number of seam edges whose bevel width was clamped below the requested width.
    pub clamped_edge_count: usize,
    /// Minimum applied fillet width across filleted seam edges.
    pub effective_min_width: f64,
    /// Maximum applied fillet width across filleted seam edges.
    pub effective_max_width: f64,
    /// Face count of the Boolean result immediately before seam filleting.
    pub face_count_before: usize,
    /// Face count of the validated mesh after seam filleting.
    pub face_count_after: usize,
}

fn validate_seam_fillet_options(options: &SeamFilletOptions) -> Result<(), ModelError> {
    if !options.width.is_finite() || options.width <= 0.0 {
        return Err(invalid("seam fillet width must be finite and > 0"));
    }
    if !(1..=16).contains(&options.segments) {
        return Err(invalid("seam fillet segments must be in 1..=16"));
    }
    if !options.profile.is_finite() || !(0.0..=1.0).contains(&options.profile) {
        return Err(invalid("seam fillet profile must be finite in 0.0..=1.0"));
    }
    Ok(())
}

fn face_unit_normal(mesh: &PolyMesh, fid: FaceId) -> Option<[f64; 3]> {
    let f = mesh.faces.get(&fid)?;
    if f.vertices.len() < 3 {
        return None;
    }
    let p0 = mesh.vertices.get(&f.vertices[0])?.map(f64::from);
    let mut sum = [0.0_f64; 3];
    for i in 1..(f.vertices.len() - 1) {
        let p1 = mesh.vertices.get(&f.vertices[i])?.map(f64::from);
        let p2 = mesh.vertices.get(&f.vertices[i + 1])?.map(f64::from);
        let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
        let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
        let c = cross(e1, e2);
        sum[0] += c[0];
        sum[1] += c[1];
        sum[2] += c[2];
    }
    let len = dot(sum, sum).sqrt();
    if len > 1e-12 && len.is_finite() {
        Some([sum[0] / len, sum[1] / len, sum[2] / len])
    } else {
        None
    }
}

/// Collapse 1-ULP / micro-sliver edges (`< 1e-5 * bbox_diag`) produced when exact rational
/// Boolean intersection points quantize onto nearly identical `f32` coordinates, removing
/// degenerate micro-sliver triangles while certifying every collapse with `validate()`.
fn collapse_micro_sliver_edges(
    mesh: &PolyMesh,
    output_roles: &mut BTreeMap<String, Vec<FaceId>>,
    edge_roles: &mut BTreeMap<String, Vec<[VertexId; 2]>>,
) -> PolyMesh {
    let mut bmin = [f64::INFINITY; 3];
    let mut bmax = [f64::NEG_INFINITY; 3];
    for p in mesh.vertices.values() {
        for axis in 0..3 {
            bmin[axis] = bmin[axis].min(f64::from(p[axis]));
            bmax[axis] = bmax[axis].max(f64::from(p[axis]));
        }
    }
    let diag = if bmin[0].is_finite() {
        let d = [bmax[0] - bmin[0], bmax[1] - bmin[1], bmax[2] - bmin[2]];
        dot(d, d).sqrt()
    } else {
        1.0
    };
    let micro_tol = (diag * 1.0e-5).max(1.0e-6);

    let mut candidate = mesh.clone();
    let mut skipped: BTreeSet<[VertexId; 2]> = BTreeSet::new();

    for _ in 0..64 {
        let mut best_edge: Option<(f64, [VertexId; 2])> = None;
        for edge in candidate.edges.values() {
            let ek = key(edge.vertices);
            if skipped.contains(&ek) {
                continue;
            }
            let (Some(&pa), Some(&pb)) = (
                candidate.vertices.get(&ek[0]),
                candidate.vertices.get(&ek[1]),
            ) else {
                continue;
            };
            let d = [
                f64::from(pb[0]) - f64::from(pa[0]),
                f64::from(pb[1]) - f64::from(pa[1]),
                f64::from(pb[2]) - f64::from(pa[2]),
            ];
            let len = dot(d, d).sqrt();
            if len < micro_tol
                && best_edge.is_none_or(|(best_len, best_k)| {
                    len < best_len - 1e-12 || ((len - best_len).abs() <= 1e-12 && ek < best_k)
                })
            {
                best_edge = Some((len, ek));
            }
        }

        let Some((_len, ek)) = best_edge else {
            break;
        };

        let mut collapsed = false;
        for (keep, drop_v) in [(ek[0], ek[1]), (ek[1], ek[0])] {
            let mut trial = candidate.clone();
            let mut dropped_faces = BTreeSet::new();
            let face_ids: Vec<FaceId> = trial.faces.keys().copied().collect();
            let mut ok_rings = true;
            for fid in face_ids {
                let Some(face) = trial.faces.get_mut(&fid) else {
                    continue;
                };
                let Ok(ranges) = face.ring_ranges() else {
                    ok_rings = false;
                    break;
                };
                let has_uvs = face.corner_uvs.len() == face.vertices.len();
                let mut new_verts = Vec::with_capacity(face.vertices.len());
                let mut new_uvs = Vec::with_capacity(face.corner_uvs.len());
                let mut new_hole_starts = Vec::new();
                let mut new_hole_names = Vec::new();
                let mut outer_valid = true;

                for (ridx, range) in ranges.into_iter().enumerate() {
                    let mut rverts = Vec::with_capacity(range.len());
                    let mut ruvs = Vec::with_capacity(range.len());
                    for idx in range {
                        let v = if face.vertices[idx] == drop_v {
                            keep
                        } else {
                            face.vertices[idx]
                        };
                        if rverts.last().copied() != Some(v) {
                            rverts.push(v);
                            if has_uvs {
                                ruvs.push(face.corner_uvs[idx]);
                            }
                        }
                    }
                    while rverts.len() > 1 && rverts.first() == rverts.last() {
                        rverts.pop();
                        if has_uvs {
                            ruvs.pop();
                        }
                    }
                    if ridx == 0 {
                        if rverts.len() < 3 {
                            outer_valid = false;
                            break;
                        }
                        new_verts.extend(rverts);
                        if has_uvs {
                            new_uvs.extend(ruvs);
                        }
                    } else if rverts.len() >= 3 {
                        new_hole_starts.push(new_verts.len() as u32);
                        if let Some(hn) = face.hole_names.get(ridx - 1) {
                            new_hole_names.push(hn.clone());
                        }
                        new_verts.extend(rverts);
                        if has_uvs {
                            new_uvs.extend(ruvs);
                        }
                    }
                }

                if !outer_valid {
                    trial.faces.remove(&fid);
                    dropped_faces.insert(fid);
                } else {
                    face.vertices = new_verts;
                    face.hole_starts = new_hole_starts;
                    face.hole_names = new_hole_names;
                    if has_uvs {
                        face.corner_uvs = new_uvs;
                    }
                    if face.vertices.len() != 4 {
                        face.quad_diagonal = None;
                    }
                }
            }
            if !ok_rings {
                continue;
            }
            trial.vertices.remove(&drop_v);
            if rebuild_edges_with_boundary(&mut trial).is_ok() && validate(&trial).is_ok() {
                candidate = trial;
                for faces in output_roles.values_mut() {
                    faces.retain(|fid| !dropped_faces.contains(fid));
                }
                for pairs in edge_roles.values_mut() {
                    for p in pairs.iter_mut() {
                        if p[0] == drop_v {
                            p[0] = keep;
                        }
                        if p[1] == drop_v {
                            p[1] = keep;
                        }
                    }
                    pairs.retain(|p| p[0] != p[1]);
                }
                collapsed = true;
                break;
            }
        }

        if !collapsed {
            skipped.insert(ek);
        }
    }

    candidate
}

/// Remove redundant collinear valence-2 vertices left over from Boolean arrangement
/// repolygonization so every straight intersection segment is a single manifold edge and
/// every seam corner has valence >= 3 for general beveling.
fn collapse_collinear_valence2_vertices(
    mesh: &PolyMesh,
    edge_roles: &mut BTreeMap<String, Vec<[VertexId; 2]>>,
) -> PolyMesh {
    type CornerOccurrence = (FaceId, usize, usize, VertexId, VertexId);
    type RingSlot = (FaceId, usize, usize);
    type Valence2Target = (VertexId, VertexId, VertexId, [RingSlot; 2]);

    let mut candidate = mesh.clone();

    loop {
        let mut vert_corners: BTreeMap<VertexId, Vec<CornerOccurrence>> = BTreeMap::new();
        let mut ring_lens: BTreeMap<(FaceId, usize), usize> = BTreeMap::new();
        let mut existing_edges: BTreeSet<[VertexId; 2]> = BTreeSet::new();

        for (&fid, face) in &candidate.faces {
            let Ok(ranges) = face.ring_ranges() else {
                return mesh.clone();
            };
            for (ridx, range) in ranges.into_iter().enumerate() {
                let ring = &face.vertices[range];
                let n = ring.len();
                ring_lens.insert((fid, ridx), n);
                for i in 0..n {
                    let prev = ring[(i + n - 1) % n];
                    let curr = ring[i];
                    let next = ring[(i + 1) % n];
                    existing_edges.insert(key([curr, next]));
                    vert_corners
                        .entry(curr)
                        .or_default()
                        .push((fid, ridx, i, prev, next));
                }
            }
        }

        // Find the first deterministic removable collinear valence-2 vertex.
        let mut target: Option<Valence2Target> = None;
        for (&v, corners) in &vert_corners {
            if corners.len() != 2 {
                continue;
            }
            let (f0, r0, i0, prev0, next0) = corners[0];
            let (f1, r1, i1, prev1, next1) = corners[1];
            if f0 == f1 {
                continue;
            }
            if prev0 != next1 || next0 != prev1 || prev0 == next0 {
                continue;
            }
            if ring_lens.get(&(f0, r0)).copied().unwrap_or(0) < 4
                || ring_lens.get(&(f1, r1)).copied().unwrap_or(0) < 4
            {
                continue;
            }
            if existing_edges.contains(&key([prev0, next0])) {
                continue;
            }
            let (Some(&pu), Some(&pv), Some(&pw)) = (
                candidate.vertices.get(&prev0),
                candidate.vertices.get(&v),
                candidate.vertices.get(&next0),
            ) else {
                continue;
            };
            let d1 = [
                f64::from(pv[0]) - f64::from(pu[0]),
                f64::from(pv[1]) - f64::from(pu[1]),
                f64::from(pv[2]) - f64::from(pu[2]),
            ];
            let d2 = [
                f64::from(pw[0]) - f64::from(pv[0]),
                f64::from(pw[1]) - f64::from(pv[1]),
                f64::from(pw[2]) - f64::from(pv[2]),
            ];
            let l1 = dot(d1, d1).sqrt();
            let l2 = dot(d2, d2).sqrt();
            if l1 <= 1e-12 || l2 <= 1e-12 {
                continue;
            }
            let cos_angle = dot(d1, d2) / (l1 * l2);
            if cos_angle > 1.0 - 1e-5 {
                target = Some((v, prev0, next0, [(f0, r0, i0), (f1, r1, i1)]));
                break;
            }
        }

        let Some((v, u, w, occs)) = target else {
            break;
        };

        for (fid, ridx, local_idx) in occs {
            let Some(face) = candidate.faces.get_mut(&fid) else {
                return mesh.clone();
            };
            let Ok(ranges) = face.ring_ranges() else {
                return mesh.clone();
            };
            let abs_idx = ranges[ridx].start + local_idx;
            face.vertices.remove(abs_idx);
            if abs_idx < face.corner_uvs.len() {
                face.corner_uvs.remove(abs_idx);
            }
            for hs in &mut face.hole_starts {
                if (*hs as usize) > abs_idx {
                    *hs -= 1;
                }
            }
            if face.vertices.len() != 4 {
                face.quad_diagonal = None;
            }
        }
        candidate.vertices.remove(&v);

        let k_uv = key([u, v]);
        let k_vw = key([v, w]);
        for pairs in edge_roles.values_mut() {
            let had = pairs.iter().any(|&p| {
                let kp = key(p);
                kp == k_uv || kp == k_vw
            });
            if had {
                pairs.retain(|&p| {
                    let kp = key(p);
                    kp != k_uv && kp != k_vw
                });
                pairs.push([u, w]);
            }
        }
    }

    if rebuild_edges_with_boundary(&mut candidate).is_ok() && validate(&candidate).is_ok() {
        candidate
    } else {
        mesh.clone()
    }
}

/// Extract non-coplanar Boolean intersection seam `EdgeId`s from an arrangement Boolean report.
fn extract_intersection_seam_edges(
    mesh: &PolyMesh,
    output_roles: &BTreeMap<String, Vec<FaceId>>,
    edge_roles: &BTreeMap<String, Vec<[VertexId; 2]>>,
) -> Vec<EdgeId> {
    let mut seam_keys: BTreeSet<[VertexId; 2]> = BTreeSet::new();

    if let Some(pairs) = edge_roles.get("intersection") {
        for &pair in pairs {
            seam_keys.insert(key(pair));
        }
    }

    // Cross-check face provenance (`source` vs `operand`) to catch every cross-operand edge.
    let mut source_faces: BTreeSet<FaceId> = BTreeSet::new();
    let mut operand_faces: BTreeSet<FaceId> = BTreeSet::new();
    if let Some(fs) = output_roles.get("source") {
        source_faces.extend(fs.iter().copied());
    }
    if let Some(fs) = output_roles.get("operand") {
        operand_faces.extend(fs.iter().copied());
    }

    let mut edge_to_faces: BTreeMap<[VertexId; 2], Vec<FaceId>> = BTreeMap::new();
    for (&fid, face) in &mesh.faces {
        let _ = face.for_each_boundary_edge(|e| {
            edge_to_faces.entry(key(e)).or_default().push(fid);
        });
    }

    if !source_faces.is_empty() && !operand_faces.is_empty() {
        for (&ek, owners) in &edge_to_faces {
            if owners.len() == 2 {
                let a_src = source_faces.contains(&owners[0]);
                let b_src = source_faces.contains(&owners[1]);
                let a_op = operand_faces.contains(&owners[0]);
                let b_op = operand_faces.contains(&owners[1]);
                if (a_src && b_op) || (a_op && b_src) {
                    seam_keys.insert(ek);
                }
            }
        }
    }

    // Filter out near-coplanar edges (< 1° dihedral angle) so only genuine geometric seams
    // are passed to the bevel kernel.
    let cos_coplanar_limit = 1.0_f64.to_radians().cos();
    let mut seam_edge_ids = Vec::new();
    for (&eid, edge) in &mesh.edges {
        let ek = key(edge.vertices);
        if !seam_keys.contains(&ek) {
            continue;
        }
        let Some(owners) = edge_to_faces.get(&ek) else {
            continue;
        };
        if owners.len() != 2 {
            continue;
        }
        if let (Some(na), Some(nb)) = (
            face_unit_normal(mesh, owners[0]),
            face_unit_normal(mesh, owners[1]),
        ) && dot(na, nb) < cos_coplanar_limit
        {
            seam_edge_ids.push(eid);
        }
    }
    seam_edge_ids
}

/// Partition `seam_edges` into connected vertex-sharing seam components in deterministic order.
fn seam_edge_components(mesh: &PolyMesh, seam_edges: &[EdgeId]) -> Vec<Vec<EdgeId>> {
    let mut vert_to_edges: BTreeMap<VertexId, Vec<usize>> = BTreeMap::new();
    for (idx, eid) in seam_edges.iter().enumerate() {
        if let Some(edge) = mesh.edges.get(eid) {
            vert_to_edges.entry(edge.vertices[0]).or_default().push(idx);
            vert_to_edges.entry(edge.vertices[1]).or_default().push(idx);
        }
    }

    let mut visited = vec![false; seam_edges.len()];
    let mut components = Vec::new();
    for start in 0..seam_edges.len() {
        if visited[start] {
            continue;
        }
        visited[start] = true;
        let mut stack = vec![start];
        let mut comp = Vec::new();
        while let Some(cur) = stack.pop() {
            comp.push(seam_edges[cur]);
            if let Some(edge) = mesh.edges.get(&seam_edges[cur]) {
                for v in edge.vertices {
                    if let Some(nbrs) = vert_to_edges.get(&v) {
                        for &ni in nbrs {
                            if !visited[ni] {
                                visited[ni] = true;
                                stack.push(ni);
                            }
                        }
                    }
                }
            }
        }
        comp.sort();
        components.push(comp);
    }
    components
}

/// Adjust interior bevel strip vertices according to `profile` (`0.5` = untouched circular arc,
/// `0.0` = flat chord chamfer, `1.0` = sharp corner-hugging profile). Leaves `mesh` unchanged if
/// the adjusted positions would fail `validate()`.
fn apply_fillet_profile_if_needed(
    mesh: &mut PolyMesh,
    bevel_faces: &[FaceId],
    profile: f64,
    segments: usize,
) {
    if segments < 2 || (profile - 0.5).abs() < 1e-4 || bevel_faces.is_empty() {
        return;
    }

    // Collect vertices strictly interior to the bevel strip (incident ONLY to bevel_faces).
    let bevel_set: BTreeSet<FaceId> = bevel_faces.iter().copied().collect();
    let mut vert_non_bevel: BTreeSet<VertexId> = BTreeSet::new();
    let mut vert_bevel: BTreeSet<VertexId> = BTreeSet::new();
    let mut adj: BTreeMap<VertexId, BTreeSet<VertexId>> = BTreeMap::new();

    for (&fid, face) in &mesh.faces {
        let is_bevel = bevel_set.contains(&fid);
        let n = face.vertices.len();
        for i in 0..n {
            let v = face.vertices[i];
            let next = face.vertices[(i + 1) % n];
            if is_bevel {
                vert_bevel.insert(v);
                adj.entry(v).or_default().insert(next);
                adj.entry(next).or_default().insert(v);
            } else {
                vert_non_bevel.insert(v);
            }
        }
    }

    let interior: Vec<VertexId> = vert_bevel
        .into_iter()
        .filter(|v| !vert_non_bevel.contains(v))
        .collect();
    if interior.is_empty() {
        return;
    }

    // Move interior strip vertices toward (profile < 0.5) or away from (profile > 0.5) the
    // average of their bevel-strip neighbors (Laplacian chord projection).
    let factor = (0.5 - profile) * 1.2;
    let mut candidate = mesh.clone();
    for &vid in &interior {
        let Some(&p) = mesh.vertices.get(&vid) else {
            continue;
        };
        let Some(nbrs) = adj.get(&vid) else {
            continue;
        };
        if nbrs.is_empty() {
            continue;
        }
        let mut avg = [0.0_f64; 3];
        let mut cnt = 0.0_f64;
        for &nb in nbrs {
            if let Some(&np) = mesh.vertices.get(&nb) {
                avg[0] += f64::from(np[0]);
                avg[1] += f64::from(np[1]);
                avg[2] += f64::from(np[2]);
                cnt += 1.0;
            }
        }
        if cnt > 0.0 {
            avg[0] /= cnt;
            avg[1] /= cnt;
            avg[2] /= cnt;
            let moved = [
                (f64::from(p[0]) + (avg[0] - f64::from(p[0])) * factor) as f32,
                (f64::from(p[1]) + (avg[1] - f64::from(p[1])) * factor) as f32,
                (f64::from(p[2]) + (avg[2] - f64::from(p[2])) * factor) as f32,
            ];
            if moved.iter().all(|v| v.is_finite()) {
                candidate.vertices.insert(vid, moved);
            }
        }
    }

    if validate(&candidate).is_ok() {
        *mesh = candidate;
    }
}

/// Run an exact solid Boolean (`Union`, `Difference`, or `Intersection`) between closed solids
/// `a` and `b`, extract the exact Boolean intersection seam edge loop(s), and auto-fillet those
/// seam edges with geometric width clamping and guaranteed `validate()` output.
pub fn boolean_with_seam_fillet(
    a: &PolyMesh,
    b: &PolyMesh,
    kind: BooleanKind,
    options: &SeamFilletOptions,
) -> Result<(PolyMesh, SeamFilletReport), ModelError> {
    validate_seam_fillet_options(options)?;

    let arr_kind: ArrangementBooleanKind = kind.into();
    let mut arr = boolean_arrangement(a, b, arr_kind, ArrangementOptions::default())?;
    let collapsed =
        collapse_micro_sliver_edges(&arr.mesh, &mut arr.output_roles, &mut arr.edge_roles);
    let bool_mesh = collapse_collinear_valence2_vertices(&collapsed, &mut arr.edge_roles);
    validate(&bool_mesh)?;

    let face_count_before = bool_mesh.faces.len();
    let seam_edges =
        extract_intersection_seam_edges(&bool_mesh, &arr.output_roles, &arr.edge_roles);
    let seam_edge_count = seam_edges.len();

    if seam_edge_count == 0 {
        return Ok((
            bool_mesh,
            SeamFilletReport {
                seam_edge_count: 0,
                filleted_edge_count: 0,
                clamped_edge_count: 0,
                effective_min_width: 0.0,
                effective_max_width: 0.0,
                face_count_before,
                face_count_after: face_count_before,
            },
        ));
    }

    let req_w = options.width as f32;
    let segs = options.segments as u32;

    // 1. Primary path: bevel all extracted intersection seam edges together in one pass.
    let primary_err =
        match general_bevel_edges(&bool_mesh, &seam_edges, req_w, segs, options.auto_clamp) {
            Ok(mut res) => {
                apply_fillet_profile_if_needed(
                    &mut res.mesh,
                    &res.bevel_faces,
                    options.profile,
                    options.segments,
                );
                validate(&res.mesh)?;
                let applied = f64::from(res.applied_width);
                let clamped_count = if res.clamped { seam_edge_count } else { 0 };
                let face_count_after = res.mesh.faces.len();
                return Ok((
                    res.mesh,
                    SeamFilletReport {
                        seam_edge_count,
                        filleted_edge_count: seam_edge_count,
                        clamped_edge_count: clamped_count,
                        effective_min_width: applied,
                        effective_max_width: applied,
                        face_count_before,
                        face_count_after,
                    },
                ));
            }
            Err(err) => err,
        };

    if !options.auto_clamp {
        return Err(invalid(format!(
            "boolean_with_seam_fillet failed at requested width {} without auto_clamp: {primary_err}",
            options.width
        )));
    }

    // 2. Auto-clamp backoff path: try scaled widths across the full seam set first.
    for scale in [0.5_f32, 0.25, 0.125, 0.06] {
        let try_w = req_w * scale;
        if try_w <= 1e-6 {
            break;
        }
        if let Ok(mut res) = general_bevel_edges(&bool_mesh, &seam_edges, try_w, segs, true) {
            apply_fillet_profile_if_needed(
                &mut res.mesh,
                &res.bevel_faces,
                options.profile,
                options.segments,
            );
            validate(&res.mesh)?;
            let applied = f64::from(res.applied_width);
            let face_count_after = res.mesh.faces.len();
            return Ok((
                res.mesh,
                SeamFilletReport {
                    seam_edge_count,
                    filleted_edge_count: seam_edge_count,
                    clamped_edge_count: seam_edge_count,
                    effective_min_width: applied,
                    effective_max_width: applied,
                    face_count_before,
                    face_count_after,
                },
            ));
        }
    }

    // 3. Component-wise fallback: fillet each connected seam loop component sequentially so a
    //    single degenerate sliver in one loop never blocks filleting other clean seam loops.
    let components = seam_edge_components(&bool_mesh, &seam_edges);
    let comp_endpoint_coords: Vec<Vec<([f32; 3], [f32; 3])>> = components
        .iter()
        .map(|comp| {
            comp.iter()
                .filter_map(|eid| {
                    let e = bool_mesh.edges.get(eid)?;
                    let pa = *bool_mesh.vertices.get(&e.vertices[0])?;
                    let pb = *bool_mesh.vertices.get(&e.vertices[1])?;
                    Some((pa, pb))
                })
                .collect()
        })
        .collect();
    let mut cur_mesh = bool_mesh;
    let mut filleted_edge_count = 0usize;
    let mut clamped_edge_count = 0usize;
    let mut min_w = f64::INFINITY;
    let mut max_w = 0.0_f64;

    for coord_pairs in &comp_endpoint_coords {
        // Re-resolve component edges by endpoint coordinates on the evolving mesh.
        let mut live_edges = Vec::new();
        for &(pa, pb) in coord_pairs {
            for (&eid, e) in &cur_mesh.edges {
                let (Some(&ea), Some(&eb)) = (
                    cur_mesh.vertices.get(&e.vertices[0]),
                    cur_mesh.vertices.get(&e.vertices[1]),
                ) else {
                    continue;
                };
                let same_fwd = (ea[0] - pa[0]).abs() < 1e-5
                    && (ea[1] - pa[1]).abs() < 1e-5
                    && (ea[2] - pa[2]).abs() < 1e-5
                    && (eb[0] - pb[0]).abs() < 1e-5
                    && (eb[1] - pb[1]).abs() < 1e-5
                    && (eb[2] - pb[2]).abs() < 1e-5;
                let same_rev = (ea[0] - pb[0]).abs() < 1e-5
                    && (ea[1] - pb[1]).abs() < 1e-5
                    && (ea[2] - pb[2]).abs() < 1e-5
                    && (eb[0] - pa[0]).abs() < 1e-5
                    && (eb[1] - pa[1]).abs() < 1e-5
                    && (eb[2] - pa[2]).abs() < 1e-5;
                if same_fwd || same_rev {
                    live_edges.push(eid);
                    break;
                }
            }
        }
        if live_edges.is_empty() {
            continue;
        }
        for scale in [1.0_f32, 0.5, 0.25, 0.1] {
            let try_w = req_w * scale;
            if try_w <= 1e-6 {
                break;
            }
            if let Ok(mut res) = general_bevel_edges(&cur_mesh, &live_edges, try_w, segs, true) {
                apply_fillet_profile_if_needed(
                    &mut res.mesh,
                    &res.bevel_faces,
                    options.profile,
                    options.segments,
                );
                if validate(&res.mesh).is_ok() {
                    let applied = f64::from(res.applied_width);
                    filleted_edge_count += live_edges.len();
                    if res.clamped || scale < 1.0 {
                        clamped_edge_count += live_edges.len();
                    }
                    min_w = min_w.min(applied);
                    max_w = max_w.max(applied);
                    cur_mesh = res.mesh;
                    break;
                }
            }
        }
    }

    validate(&cur_mesh)?;
    let face_count_after = cur_mesh.faces.len();
    Ok((
        cur_mesh,
        SeamFilletReport {
            seam_edge_count,
            filleted_edge_count,
            clamped_edge_count,
            effective_min_width: if min_w.is_finite() { min_w } else { 0.0 },
            effective_max_width: max_w,
            face_count_before,
            face_count_after,
        },
    ))
}
