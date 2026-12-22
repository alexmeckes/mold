//! Topological precondition planners for multi-variant edge beveling, prismatic subset
//! beveling, simple face inset eligibility, and planar cap chamfer synthesis.
//!
//! Extracted into `mesh-model` so both the CLI/MCP server and Rust facade callers can share a
//! single deterministic, `BTreeMap`/`BTreeSet`-backed planning layer instead of duplicating
//! topological precondition checks in presentation crates.

use crate::{
    BevelAttributePolicy, EdgeId, FaceId, IDENTITY, Operation, PolyEdge, PolyFace, PolyMesh,
    RegionAttributePolicy, VertexId, cross, dot, plan, plan_and_evaluate,
};
use std::collections::{BTreeMap, BTreeSet};

/// Target scope for planar cap chamfer planning.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BevelTarget {
    /// Inspect all eligible planar caps on the mesh.
    All,
    /// Inspect only the caller-specified faces.
    Faces(Vec<FaceId>),
    /// Inspect caps whose complete outer perimeter matches the specified edges.
    Edges(Vec<EdgeId>),
}

/// Planned bevel operation selected by [`try_plan_bevel_component`] or
/// [`try_plan_prismatic_subset`].
#[derive(Clone, Debug)]
pub struct PlannedBevel {
    pub operation: Operation,
    pub kernel_op: &'static str,
    pub beveled_edge_count: usize,
    pub evaluated_mesh: Option<PolyMesh>,
}

/// One planar cap chamfer pair (`Inset`/`InsetRegion` followed by perimeter `Transform`) planned
/// by [`try_plan_planar_cap_chamfers`].
#[derive(Clone, Debug)]
pub struct PlannedCapChamfer {
    pub inset_op: Operation,
    pub transform_op: Operation,
    pub edge_count: usize,
}

#[inline]
fn edge_key(pair: [VertexId; 2]) -> [VertexId; 2] {
    if pair[0] < pair[1] {
        pair
    } else {
        [pair[1], pair[0]]
    }
}

#[inline]
fn face_outer_ring(face: &PolyFace) -> &[VertexId] {
    let outer_end = face
        .hole_starts
        .first()
        .map_or(face.vertices.len(), |&n| n as usize);
    &face.vertices[..outer_end]
}

fn normalize_f64(v: [f64; 3]) -> Option<[f64; 3]> {
    let len = dot(v, v).sqrt();
    if !len.is_finite() || len <= 1e-12 {
        return None;
    }
    Some([v[0] / len, v[1] / len, v[2] / len])
}

fn to_f32_vec3(v: [f64; 3]) -> Option<[f32; 3]> {
    let out = [v[0] as f32, v[1] as f32, v[2] as f32];
    if out.iter().any(|c| !c.is_finite()) {
        return None;
    }
    Some(out)
}

fn face_area_and_normal_f64(mesh: &PolyMesh, face_id: FaceId) -> Option<(f64, [f64; 3])> {
    let face = mesh.faces.get(&face_id)?;
    let outer = face_outer_ring(face);
    if outer.len() < 3 {
        return None;
    }
    let mut n = [0.0f64; 3];
    for i in 0..outer.len() {
        let a = mesh.vertices.get(&outer[i])?;
        let b = mesh.vertices.get(&outer[(i + 1) % outer.len()])?;
        let (ax, ay, az) = (f64::from(a[0]), f64::from(a[1]), f64::from(a[2]));
        let (bx, by, bz) = (f64::from(b[0]), f64::from(b[1]), f64::from(b[2]));
        n[0] += (ay - by) * (az + bz);
        n[1] += (az - bz) * (ax + bx);
        n[2] += (ax - bx) * (ay + by);
    }
    let len = dot(n, n).sqrt();
    if !len.is_finite() || len <= 1e-12 {
        return None;
    }
    Some((0.5 * len, [n[0] / len, n[1] / len, n[2] / len]))
}

fn face_normal_f64(mesh: &PolyMesh, face_id: FaceId) -> Option<[f64; 3]> {
    face_area_and_normal_f64(mesh, face_id).map(|(_, n)| n)
}

fn mesh_aabb(mesh: &PolyMesh) -> Option<([f64; 3], [f64; 3])> {
    let mut iter = mesh.vertices.values();
    let first = iter.next()?;
    let mut min = [
        f64::from(first[0]),
        f64::from(first[1]),
        f64::from(first[2]),
    ];
    let mut max = min;
    for p in iter {
        for k in 0..3 {
            let v = f64::from(p[k]);
            min[k] = min[k].min(v);
            max[k] = max[k].max(v);
        }
    }
    Some((min, max))
}

fn face_edge_neighbor(face: &PolyFace, v: VertexId, other: VertexId) -> Option<VertexId> {
    let pairs = face.boundary_corner_pairs().ok()?;
    for (i, j) in pairs {
        let a = face.vertices[i];
        let b = face.vertices[j];
        if a == v && b != other {
            return Some(b);
        }
        if b == v && a != other {
            return Some(a);
        }
    }
    None
}

/// Compute a deterministic geometric upper bound on bevel width for `edges` on `mesh`.
///
/// Inspects every edge incident to the beveled endpoints as well as adjacent face heights,
/// triangle altitudes, and hole-ring clearances so beveled rails cannot overshoot opposite
/// edges or holes (applying a conservative `0.45` / `0.42` safety margin).
pub fn compute_safe_bevel_width(mesh: &PolyMesh, edges: &[EdgeId], requested_width: f32) -> f32 {
    if !requested_width.is_finite() || requested_width <= 0.0 || edges.is_empty() {
        return 0.0;
    }

    let mut affected_verts: BTreeSet<VertexId> = BTreeSet::new();
    let mut selected_pairs: BTreeSet<[VertexId; 2]> = BTreeSet::new();
    for eid in edges {
        if let Some(edge) = mesh.edges.get(eid) {
            affected_verts.insert(edge.vertices[0]);
            affected_verts.insert(edge.vertices[1]);
            selected_pairs.insert(edge_key(edge.vertices));
        }
    }
    if selected_pairs.is_empty() {
        return 0.0;
    }

    let mut max_w = f64::from(requested_width);

    // 1. Incident edge length bound: prevent opposing bevel fronts from crossing along any
    //    shared rail edge or beveled chain segment.
    for edge in mesh.edges.values() {
        let ek = edge_key(edge.vertices);
        let touches_a = affected_verts.contains(&edge.vertices[0]);
        let touches_b = affected_verts.contains(&edge.vertices[1]);
        if !touches_a && !touches_b {
            continue;
        }
        let (Some(&pa), Some(&pb)) = (
            mesh.vertices.get(&edge.vertices[0]),
            mesh.vertices.get(&edge.vertices[1]),
        ) else {
            continue;
        };
        let d = [
            f64::from(pb[0]) - f64::from(pa[0]),
            f64::from(pb[1]) - f64::from(pa[1]),
            f64::from(pb[2]) - f64::from(pa[2]),
        ];
        let len = dot(d, d).sqrt();
        if len.is_finite() && len > 1e-12 {
            let is_only_edge = selected_pairs.len() == 1 && selected_pairs.contains(&ek);
            if !is_only_edge {
                max_w = max_w.min(0.45 * len);
            }
        }
    }

    // 2. Adjacent face inradius / opposite-edge & hole-ring clearance bound.
    for (&fid, face) in &mesh.faces {
        if !face.vertices.iter().any(|v| affected_verts.contains(v)) {
            continue;
        }
        let Some(normal) = face_normal_f64(mesh, fid) else {
            continue;
        };
        let Ok(pairs) = face.boundary_corner_pairs() else {
            continue;
        };
        // Precompute inward unit normal and endpoints for every boundary edge of this face so we
        // can measure both face altitude (`max_proj`) and true opposing-wall / hole clearances
        // without falsely clamping on nearly-collinear vertices along a curved rim.
        let mut edge_geoms = Vec::with_capacity(pairs.len());
        for &(i, j) in &pairs {
            let va = face.vertices[i];
            let vb = face.vertices[j];
            let (Some(&pa_f), Some(&pb_f)) = (mesh.vertices.get(&va), mesh.vertices.get(&vb))
            else {
                continue;
            };
            let pa = pa_f.map(f64::from);
            let pb = pb_f.map(f64::from);
            let edge_vec = [pb[0] - pa[0], pb[1] - pa[1], pb[2] - pa[2]];
            let len = dot(edge_vec, edge_vec).sqrt();
            let Some(edge_dir) = normalize_f64(edge_vec) else {
                continue;
            };
            let Some(inward) = normalize_f64(cross(normal, edge_dir)) else {
                continue;
            };
            edge_geoms.push((va, vb, pa, pb, len, edge_dir, inward));
        }

        for &(va, vb, pa, _pb, edge_len, edge_dir, inward) in &edge_geoms {
            if !selected_pairs.contains(&edge_key([va, vb])) {
                continue;
            }
            // Altitude of the face perpendicular to `(va, vb)` in the inward direction.
            let mut max_proj = 0.0f64;
            for &vc in &face.vertices {
                if vc == va || vc == vb {
                    continue;
                }
                let Some(&pc_f) = mesh.vertices.get(&vc) else {
                    continue;
                };
                let rel = [
                    f64::from(pc_f[0]) - pa[0],
                    f64::from(pc_f[1]) - pa[1],
                    f64::from(pc_f[2]) - pa[2],
                ];
                let proj = dot(rel, inward);
                if proj.is_finite() && proj > max_proj {
                    max_proj = proj;
                }
            }
            let mut face_span = if max_proj > 1e-9 {
                max_proj
            } else {
                f64::INFINITY
            };

            // Clearance to genuine opposing walls or hole edges facing back toward `(va, vb)`
            // (`dot(other_inward, inward) < -0.25`) whose projection overlaps the edge slab.
            for &(oa, ob, opa, opb, _olen, _odir, oinward) in &edge_geoms {
                if oa == va || oa == vb || ob == va || ob == vb {
                    continue;
                }
                if dot(oinward, inward) >= -0.25 {
                    continue;
                }
                for pt in [
                    opa,
                    opb,
                    [
                        0.5 * (opa[0] + opb[0]),
                        0.5 * (opa[1] + opb[1]),
                        0.5 * (opa[2] + opb[2]),
                    ],
                ] {
                    let rel = [pt[0] - pa[0], pt[1] - pa[1], pt[2] - pa[2]];
                    let along = dot(rel, edge_dir);
                    if along < -0.25 * edge_len || along > 1.25 * edge_len {
                        continue;
                    }
                    let proj = dot(rel, inward);
                    if proj.is_finite() && proj > 1e-6 {
                        face_span = face_span.min(proj);
                    }
                }
            }

            if face_span.is_finite() && face_span > 1e-9 {
                max_w = max_w.min(0.42 * face_span);
            }
        }
    }

    if !max_w.is_finite() || max_w <= 0.0 {
        0.0
    } else {
        (max_w as f32).min(requested_width)
    }
}

/// Attempts to plan a single bevel kernel operation (`ConnectedBevel`, `BevelEdges`,
/// `ChamferNetwork`, `RoundedBevel`, or `LocalBevel`) for a connected edge component after
/// running an O(|F| + |E|) topological precondition filter.
pub fn try_plan_bevel_component(
    mesh: &PolyMesh,
    edges: &[EdgeId],
    width: f32,
    segments: u32,
    need_mesh: bool,
) -> Option<PlannedBevel> {
    if edges.is_empty() {
        return None;
    }

    // Cheap O(|F| + |E|) precondition scan so we never invoke `plan` on kernel variants
    // guaranteed to reject (e.g. >64 edges, holed incident faces, non-trivalent/creased
    // endpoints, width >= 0.5*edge_len, or non-orthogonal planes).
    let mut affected_verts: BTreeSet<VertexId> = BTreeSet::new();
    let mut selected_pairs: BTreeSet<[VertexId; 2]> = BTreeSet::new();
    for eid in edges {
        if let Some(edge) = mesh.edges.get(eid) {
            affected_verts.insert(edge.vertices[0]);
            affected_verts.insert(edge.vertices[1]);
            selected_pairs.insert(edge_key(edge.vertices));
        }
    }
    let mut any_incident_hole = false;
    let mut any_incident_quad_diag = false;
    let mut face_deg: BTreeMap<VertexId, usize> = BTreeMap::new();
    let mut selected_edge_faces: BTreeMap<[VertexId; 2], Vec<FaceId>> = BTreeMap::new();
    for (&fid, face) in &mesh.faces {
        let mut touches = false;
        for &v in &face.vertices {
            if affected_verts.contains(&v) {
                touches = true;
                *face_deg.entry(v).or_default() += 1;
            }
        }
        if touches {
            if !face.hole_starts.is_empty() {
                any_incident_hole = true;
            }
            if face.quad_diagonal.is_some() {
                any_incident_quad_diag = true;
            }
            if let Ok(pairs) = face.boundary_corner_pairs() {
                for (i, j) in pairs {
                    let ek = edge_key([face.vertices[i], face.vertices[j]]);
                    if selected_pairs.contains(&ek) {
                        selected_edge_faces.entry(ek).or_default().push(fid);
                    }
                }
            }
        }
    }
    let mut edge_deg: BTreeMap<VertexId, usize> = BTreeMap::new();
    let mut any_incident_crease = false;
    let mut any_incident_seam = false;
    let mut bevel_width_ok = true;
    let width_f64 = f64::from(width);
    let single_selected = selected_pairs.len() == 1;
    for edge in mesh.edges.values() {
        let mut touches = false;
        for v in edge.vertices {
            if affected_verts.contains(&v) {
                touches = true;
                *edge_deg.entry(v).or_default() += 1;
            }
        }
        if touches {
            if edge.crease != 0.0 {
                any_incident_crease = true;
            }
            if edge.seam {
                any_incident_seam = true;
            }
            if bevel_width_ok
                && !(single_selected && selected_pairs.contains(&edge_key(edge.vertices)))
                && let (Some(pa), Some(pb)) = (
                    mesh.vertices.get(&edge.vertices[0]),
                    mesh.vertices.get(&edge.vertices[1]),
                )
            {
                let d = [
                    f64::from(pb[0]) - f64::from(pa[0]),
                    f64::from(pb[1]) - f64::from(pa[1]),
                    f64::from(pb[2]) - f64::from(pa[2]),
                ];
                let len = dot(d, d).sqrt();
                if width_f64 >= 0.5 * len {
                    bevel_width_ok = false;
                }
            }
        }
    }
    let all_trivalent = affected_verts
        .iter()
        .all(|v| face_deg.get(v) == Some(&3) && edge_deg.get(v) == Some(&3));
    let all_trivalent_no_crease = !any_incident_crease && all_trivalent;
    let all_interior = selected_pairs.iter().all(|ek| {
        selected_edge_faces
            .get(ek)
            .is_some_and(|adj| adj.len() == 2)
    });
    let within_8192 = mesh.vertices.len() <= 8192 && mesh.faces.len() <= 8192;

    let mut candidates: Vec<(Operation, &'static str)> = Vec::with_capacity(4);
    if segments == 1 {
        if edges.len() <= 64 && within_8192 && !any_incident_hole && all_trivalent_no_crease {
            candidates.push((
                Operation::ConnectedBevel {
                    edges: edges.to_vec(),
                    width,
                },
                "connected_bevel",
            ));
        }
        if edges.len() <= 256
            && all_trivalent
            && bevel_width_ok
            && all_interior
            && !any_incident_quad_diag
        {
            let mut normal_cache: BTreeMap<FaceId, Option<[f64; 3]>> = BTreeMap::new();
            let all_ortho = selected_pairs.iter().all(|ek| {
                let Some(adj) = selected_edge_faces.get(ek) else {
                    return false;
                };
                if adj.len() != 2 {
                    return false;
                }
                let n0 = *normal_cache
                    .entry(adj[0])
                    .or_insert_with(|| face_normal_f64(mesh, adj[0]));
                let n1 = *normal_cache
                    .entry(adj[1])
                    .or_insert_with(|| face_normal_f64(mesh, adj[1]));
                match (n0, n1) {
                    (Some(a), Some(b)) => dot(a, b).abs() <= 1e-5,
                    _ => false,
                }
            });
            if all_ortho {
                candidates.push((
                    Operation::BevelEdges {
                        edges: edges.to_vec(),
                        width,
                    },
                    "bevel_edges",
                ));
            }
        }
        if edges.len() <= 256
            && all_trivalent
            && bevel_width_ok
            && all_interior
            && !any_incident_hole
            && !any_incident_quad_diag
        {
            candidates.push((
                Operation::ChamferNetwork {
                    edges: edges.to_vec(),
                    width,
                },
                "chamfer_network",
            ));
        }
        if edges.len() <= 64 && !any_incident_hole && !any_incident_crease && !any_incident_seam {
            candidates.push((
                Operation::LocalBevel {
                    edges: edges.to_vec(),
                    width,
                    segments: 1,
                },
                "local_bevel",
            ));
        }
    } else {
        if edges.len() <= 64 && within_8192 && !any_incident_hole && all_trivalent_no_crease {
            candidates.push((
                Operation::RoundedBevel {
                    edges: edges.to_vec(),
                    width,
                    segments,
                },
                "rounded_bevel",
            ));
        }
        if edges.len() <= 64
            && edges.len() * (segments as usize) <= 512
            && !any_incident_hole
            && !any_incident_crease
            && !any_incident_seam
        {
            candidates.push((
                Operation::LocalBevel {
                    edges: edges.to_vec(),
                    width,
                    segments,
                },
                "local_bevel",
            ));
        }
    }
    for (op, kernel_op) in candidates {
        if need_mesh {
            if let Ok((_plan, next_mesh)) = plan_and_evaluate(mesh, &op) {
                return Some(PlannedBevel {
                    operation: op,
                    kernel_op,
                    beveled_edge_count: edges.len(),
                    evaluated_mesh: Some(next_mesh),
                });
            }
        } else if plan(mesh, &op).is_ok() {
            return Some(PlannedBevel {
                operation: op,
                kernel_op,
                beveled_edge_count: edges.len(),
                evaluated_mesh: None,
            });
        }
    }
    None
}

/// Filters `edges` to uncreased edges whose two endpoints both have edge-degree 3 and face-degree 3.
pub fn filter_trivalent_edges(mesh: &PolyMesh, edges: &[EdgeId]) -> Vec<EdgeId> {
    let mut edge_deg: BTreeMap<VertexId, usize> = BTreeMap::new();
    for edge in mesh.edges.values() {
        for v in edge.vertices {
            *edge_deg.entry(v).or_default() += 1;
        }
    }
    let mut face_deg: BTreeMap<VertexId, usize> = BTreeMap::new();
    for face in mesh.faces.values() {
        for &v in &face.vertices {
            *face_deg.entry(v).or_default() += 1;
        }
    }
    edges
        .iter()
        .copied()
        .filter(|eid| {
            mesh.edges.get(eid).is_some_and(|e| {
                e.crease == 0.0
                    && e.vertices
                        .iter()
                        .all(|v| edge_deg.get(v) == Some(&3) && face_deg.get(v) == Some(&3))
            })
        })
        .collect()
}

/// Pre-filters `edges` against `Operation::PrismaticBevel` preconditions in O(|F| + |E|) and
/// plans a single batched (up to 32 endpoint-disjoint edges) `PrismaticBevel` operation, falling
/// back to individual probing only when the batch fails.
pub fn try_plan_prismatic_subset(
    mesh: &PolyMesh,
    edges: &[EdgeId],
    width: f32,
    segments: u32,
    need_mesh: bool,
) -> Option<PlannedBevel> {
    if edges.is_empty()
        || mesh.vertices.len() > 8192
        || mesh.faces.len() > 8192
        || !width.is_finite()
        || width <= 0.0
        || !(1..=16).contains(&segments)
    {
        return None;
    }

    let mut edge_faces: BTreeMap<[VertexId; 2], Vec<FaceId>> = BTreeMap::new();
    let mut vertex_faces: BTreeMap<VertexId, Vec<FaceId>> = BTreeMap::new();
    for (&fid, face) in &mesh.faces {
        for &v in &face.vertices {
            vertex_faces.entry(v).or_default().push(fid);
        }
        if let Ok(pairs) = face.boundary_corner_pairs() {
            for (i, j) in pairs {
                edge_faces
                    .entry(edge_key([face.vertices[i], face.vertices[j]]))
                    .or_default()
                    .push(fid);
            }
        }
    }
    let mut vertex_edges: BTreeMap<VertexId, Vec<&PolyEdge>> = BTreeMap::new();
    for edge in mesh.edges.values() {
        for v in edge.vertices {
            vertex_edges.entry(v).or_default().push(edge);
        }
    }

    let mut face_normal_cache: BTreeMap<FaceId, Option<[f64; 3]>> = BTreeMap::new();
    let mut get_planar_normal = |fid: FaceId| -> Option<[f64; 3]> {
        if let Some(&cached) = face_normal_cache.get(&fid) {
            return cached;
        }
        let computed = (|| -> Option<[f64; 3]> {
            let f = mesh.faces.get(&fid)?;
            let o = mesh.vertices.get(&f.vertices[0])?;
            let o64 = [f64::from(o[0]), f64::from(o[1]), f64::from(o[2])];
            let pairs = f.boundary_corner_pairs().ok()?;
            let mut n = [0.0f64; 3];
            for (i, j) in pairs {
                let pa = mesh.vertices.get(&f.vertices[i])?;
                let pb = mesh.vertices.get(&f.vertices[j])?;
                let da = [
                    f64::from(pa[0]) - o64[0],
                    f64::from(pa[1]) - o64[1],
                    f64::from(pa[2]) - o64[2],
                ];
                let db = [
                    f64::from(pb[0]) - o64[0],
                    f64::from(pb[1]) - o64[1],
                    f64::from(pb[2]) - o64[2],
                ];
                let c = cross(da, db);
                n[0] += c[0];
                n[1] += c[1];
                n[2] += c[2];
            }
            let n_len = dot(n, n).sqrt();
            if !n_len.is_finite() || n_len <= 0.0 {
                return None;
            }
            let nu = [n[0] / n_len, n[1] / n_len, n[2] / n_len];
            let mut extent = 0.0f64;
            for &vid in &f.vertices {
                let pv = mesh.vertices.get(&vid)?;
                let dv = [
                    f64::from(pv[0]) - o64[0],
                    f64::from(pv[1]) - o64[1],
                    f64::from(pv[2]) - o64[2],
                ];
                extent = extent.max(dot(dv, dv).sqrt());
            }
            let tol = extent.max(1e-20) * 1e-6;
            for &vid in &f.vertices {
                let pv = mesh.vertices.get(&vid)?;
                let dv = [
                    f64::from(pv[0]) - o64[0],
                    f64::from(pv[1]) - o64[1],
                    f64::from(pv[2]) - o64[2],
                ];
                if dot(dv, nu).abs() > tol {
                    return None;
                }
            }
            Some(nu)
        })();
        face_normal_cache.insert(fid, computed);
        computed
    };

    let width_f64 = f64::from(width);
    let mut passing = Vec::new();
    for &eid in edges {
        let Some(edge) = mesh.edges.get(&eid) else {
            continue;
        };
        let ek = edge_key(edge.vertices);
        let Some(adj) = edge_faces.get(&ek) else {
            continue;
        };
        if adj.len() != 2 {
            continue;
        }
        let (f1, f2) = (adj[0], adj[1]);
        let first = &mesh.faces[&f1];
        let second = &mesh.faces[&f2];
        if !first.hole_starts.is_empty() || !second.hole_starts.is_empty() {
            continue;
        }
        let Ok(first_pairs) = first.boundary_corner_pairs() else {
            continue;
        };
        let Some((a, b)) = first_pairs.into_iter().find_map(|(i, j)| {
            let va = first.vertices[i];
            let vb = first.vertices[j];
            (edge_key([va, vb]) == ek).then_some((va, vb))
        }) else {
            continue;
        };
        let (Some(pa), Some(pb)) = (mesh.vertices.get(&a), mesh.vertices.get(&b)) else {
            continue;
        };
        let edge_vec = [
            f64::from(pb[0]) - f64::from(pa[0]),
            f64::from(pb[1]) - f64::from(pa[1]),
            f64::from(pb[2]) - f64::from(pa[2]),
        ];
        let edge_len = dot(edge_vec, edge_vec).sqrt();
        if !edge_len.is_finite() || edge_len <= 0.0 {
            continue;
        }
        let axis = [
            edge_vec[0] / edge_len,
            edge_vec[1] / edge_len,
            edge_vec[2] / edge_len,
        ];

        let mut dirs = [([0.0f64; 3], [0.0f64; 3]); 2];
        let mut endpoints_ok = true;
        for (idx, (v, other)) in [(a, b), (b, a)].into_iter().enumerate() {
            let (Some(inc_faces), Some(inc_edges)) = (vertex_faces.get(&v), vertex_edges.get(&v))
            else {
                endpoints_ok = false;
                break;
            };
            if inc_faces.len() != 3
                || inc_edges.len() != 3
                || inc_edges.iter().any(|e| e.crease != 0.0)
            {
                endpoints_ok = false;
                break;
            }
            let Some(&cap_id) = inc_faces.iter().find(|&&fid| fid != f1 && fid != f2) else {
                endpoints_ok = false;
                break;
            };
            let Some(cap_n) = get_planar_normal(cap_id) else {
                endpoints_ok = false;
                break;
            };
            if dot(cap_n, axis).abs() < 1.0 - 1e-5 {
                endpoints_ok = false;
                break;
            }
            let (Some(u), Some(w)) = (
                face_edge_neighbor(first, v, other),
                face_edge_neighbor(second, v, other),
            ) else {
                endpoints_ok = false;
                break;
            };
            let (Some(pv), Some(pu), Some(pw)) = (
                mesh.vertices.get(&v),
                mesh.vertices.get(&u),
                mesh.vertices.get(&w),
            ) else {
                endpoints_ok = false;
                break;
            };
            let du = [
                f64::from(pu[0]) - f64::from(pv[0]),
                f64::from(pu[1]) - f64::from(pv[1]),
                f64::from(pu[2]) - f64::from(pv[2]),
            ];
            let dw = [
                f64::from(pw[0]) - f64::from(pv[0]),
                f64::from(pw[1]) - f64::from(pv[1]),
                f64::from(pw[2]) - f64::from(pv[2]),
            ];
            let lu = dot(du, du).sqrt();
            let lw = dot(dw, dw).sqrt();
            if !lu.is_finite() || !lw.is_finite() || lu <= 0.0 || lw <= 0.0 {
                endpoints_ok = false;
                break;
            }
            if width_f64 >= 0.5 * lu.min(lw) {
                endpoints_ok = false;
                break;
            }
            let un = [du[0] / lu, du[1] / lu, du[2] / lu];
            let wn = [dw[0] / lw, dw[1] / lw, dw[2] / lw];
            if dot(un, axis).abs() > 1e-5 || dot(wn, axis).abs() > 1e-5 {
                endpoints_ok = false;
                break;
            }
            dirs[idx] = (un, wn);
        }
        if !endpoints_ok {
            continue;
        }
        let matching_ends = (0..3).all(|k| {
            (dirs[0].0[k] - dirs[1].0[k]).abs() <= 1e-5
                && (dirs[0].1[k] - dirs[1].1[k]).abs() <= 1e-5
        });
        if !matching_ends {
            continue;
        }
        let cos = dot(dirs[0].0, dirs[0].1).clamp(-1.0, 1.0);
        if !(-0.98..0.98).contains(&cos) {
            continue;
        }
        let (Some(n1), Some(n2)) = (get_planar_normal(f1), get_planar_normal(f2)) else {
            continue;
        };
        let d1 = dot(dirs[0].0, n2);
        let d2 = dot(dirs[0].1, n1);
        if d1.abs() < 1e-6 || d2.abs() < 1e-6 || d1.signum() != d2.signum() {
            continue;
        }
        passing.push(eid);
    }

    if passing.is_empty() {
        return None;
    }

    // Fast path: greedily select up to 32 endpoint-disjoint passing edges and run ONE batch call.
    let mut batch = Vec::with_capacity(passing.len().min(32));
    let mut used_verts = BTreeSet::new();
    for &eid in &passing {
        if batch.len() >= 32 {
            break;
        }
        let edge = &mesh.edges[&eid];
        if edge.vertices.iter().any(|v| used_verts.contains(v)) {
            continue;
        }
        used_verts.extend(edge.vertices);
        batch.push(eid);
    }
    let batch_count = batch.len();
    let batch_op = Operation::PrismaticBevel {
        edges: batch,
        width,
        segments,
        attribute_policy: BevelAttributePolicy::GeneratedCharts,
    };
    if need_mesh {
        if let Ok((_plan, next_mesh)) = plan_and_evaluate(mesh, &batch_op) {
            return Some(PlannedBevel {
                operation: batch_op,
                kernel_op: "prismatic_bevel",
                beveled_edge_count: batch_count,
                evaluated_mesh: Some(next_mesh),
            });
        }
    } else if plan(mesh, &batch_op).is_ok() {
        return Some(PlannedBevel {
            operation: batch_op,
            kernel_op: "prismatic_bevel",
            beveled_edge_count: batch_count,
            evaluated_mesh: None,
        });
    }

    // Fallback: only if the batch unexpectedly failed, probe the pre-filtered candidates individually.
    if batch_count == 1 && passing.len() == 1 {
        return None;
    }
    let mut chosen = Vec::new();
    let mut fallback_verts = BTreeSet::new();
    for &eid in &passing {
        if chosen.len() >= 32 {
            break;
        }
        let edge = &mesh.edges[&eid];
        if edge.vertices.iter().any(|v| fallback_verts.contains(v)) {
            continue;
        }
        let single = Operation::PrismaticBevel {
            edges: vec![eid],
            width,
            segments,
            attribute_policy: BevelAttributePolicy::GeneratedCharts,
        };
        if plan(mesh, &single).is_ok() {
            fallback_verts.extend(edge.vertices);
            chosen.push(eid);
        }
    }
    if chosen.is_empty() {
        return None;
    }
    let count = chosen.len();
    let op = Operation::PrismaticBevel {
        edges: chosen,
        width,
        segments,
        attribute_policy: BevelAttributePolicy::GeneratedCharts,
    };
    if need_mesh {
        let (_plan, next_mesh) = plan_and_evaluate(mesh, &op).ok()?;
        Some(PlannedBevel {
            operation: op,
            kernel_op: "prismatic_bevel",
            beveled_edge_count: count,
            evaluated_mesh: Some(next_mesh),
        })
    } else if count == 1 {
        Some(PlannedBevel {
            operation: op,
            kernel_op: "prismatic_bevel",
            beveled_edge_count: 1,
            evaluated_mesh: None,
        })
    } else {
        let _plan = plan(mesh, &op).ok()?;
        Some(PlannedBevel {
            operation: op,
            kernel_op: "prismatic_bevel",
            beveled_edge_count: count,
            evaluated_mesh: None,
        })
    }
}

/// Cheap O(N²) geometric pre-check matching `Operation::Inset` requirements (strictly convex
/// simple polygon with every offset corner strictly inside all half-planes and no collapsed edge).
pub fn can_simple_inset(mesh: &PolyMesh, face: &PolyFace, n_face: [f64; 3], distance: f64) -> bool {
    if !face.hole_starts.is_empty()
        || face.vertices.len() < 3
        || !distance.is_finite()
        || distance <= 0.0
    {
        return false;
    }
    let n = face.vertices.len();
    let Some(p0_raw) = mesh.vertices.get(&face.vertices[0]) else {
        return false;
    };
    let Some(p1_raw) = mesh.vertices.get(&face.vertices[1]) else {
        return false;
    };
    let p0 = [
        f64::from(p0_raw[0]),
        f64::from(p0_raw[1]),
        f64::from(p0_raw[2]),
    ];
    let e1 = [
        f64::from(p1_raw[0]) - p0[0],
        f64::from(p1_raw[1]) - p0[1],
        f64::from(p1_raw[2]) - p0[2],
    ];
    let e1_len = dot(e1, e1).sqrt();
    if !e1_len.is_finite() || e1_len <= 1e-12 {
        return false;
    }
    let u = [e1[0] / e1_len, e1[1] / e1_len, e1[2] / e1_len];
    let v = cross(n_face, u);

    let mut pts = Vec::with_capacity(n);
    for &vid in &face.vertices {
        let Some(pr) = mesh.vertices.get(&vid) else {
            return false;
        };
        let d = [
            f64::from(pr[0]) - p0[0],
            f64::from(pr[1]) - p0[1],
            f64::from(pr[2]) - p0[2],
        ];
        pts.push([dot(d, u), dot(d, v)]);
    }

    let mut inner = Vec::with_capacity(n);
    for i in 0..n {
        let a = pts[(i + n - 1) % n];
        let b = pts[i];
        let c = pts[(i + 1) % n];
        let ab = [b[0] - a[0], b[1] - a[1]];
        let bc = [c[0] - b[0], c[1] - b[1]];
        if ab[0] * bc[1] - ab[1] * bc[0] <= 0.0 {
            return false;
        }
        let lab = (ab[0] * ab[0] + ab[1] * ab[1]).sqrt();
        let lbc = (bc[0] * bc[0] + bc[1] * bc[1]).sqrt();
        if lab <= 0.0 || lbc <= 0.0 {
            return false;
        }
        let na = [-ab[1] / lab, ab[0] / lab];
        let nb = [-bc[1] / lbc, bc[0] / lbc];
        let denom = 1.0 + na[0] * nb[0] + na[1] * nb[1];
        if denom <= 1e-12 {
            return false;
        }
        let q = [
            b[0] + distance * (na[0] + nb[0]) / denom,
            b[1] + distance * (na[1] + nb[1]) / denom,
        ];
        for j in 0..n {
            let x = pts[j];
            let y = pts[(j + 1) % n];
            let inside = (y[0] - x[0]) * (q[1] - x[1]) - (y[1] - x[1]) * (q[0] - x[0]);
            if inside <= 0.0 {
                return false;
            }
        }
        inner.push(q);
    }
    for i in 0..n {
        let j = (i + 1) % n;
        let orig = [pts[j][0] - pts[i][0], pts[j][1] - pts[i][1]];
        let ins = [inner[j][0] - inner[i][0], inner[j][1] - inner[i][1]];
        if orig[0] * ins[0] + orig[1] * ins[1] <= 0.0 {
            return false;
        }
    }
    true
}

/// Plans deterministic planar cap chamfers (`Inset`/`InsetRegion` + inward outer-ring `Transform`)
/// for eligible caps matching `target`.
///
/// For holed caps, uses [`RegionAttributePolicy::GeneratedChartsOuterOnly`] so interior holes
/// remain at their exact authored positions and diameters.
pub fn try_plan_planar_cap_chamfers(
    mesh: &PolyMesh,
    target: &BevelTarget,
    width: f32,
) -> Option<Vec<PlannedCapChamfer>> {
    let mut incidence: BTreeMap<[VertexId; 2], Vec<FaceId>> = BTreeMap::new();
    let mut face_geom: BTreeMap<FaceId, (f64, [f64; 3])> = BTreeMap::new();
    for (&fid, face) in &mesh.faces {
        if let Some(geom) = face_area_and_normal_f64(mesh, fid) {
            face_geom.insert(fid, geom);
        }
        let Ok(pairs) = face.boundary_corner_pairs() else {
            return None;
        };
        for (i, j) in pairs {
            incidence
                .entry(edge_key([face.vertices[i], face.vertices[j]]))
                .or_default()
                .push(fid);
        }
    }

    let outer_edge_outward = |m: &PolyMesh, a: VertexId, b: VertexId, n_face: [f64; 3]| {
        let pa = m.vertices.get(&a)?;
        let pb = m.vertices.get(&b)?;
        let e = [
            f64::from(pb[0]) - f64::from(pa[0]),
            f64::from(pb[1]) - f64::from(pa[1]),
            f64::from(pb[2]) - f64::from(pa[2]),
        ];
        let e_unit = normalize_f64(e)?;
        normalize_f64(cross(e_unit, n_face))
    };

    let mut candidate_faces: Vec<FaceId> = match target {
        BevelTarget::Faces(fids) => {
            let unique: BTreeSet<FaceId> = fids.iter().copied().collect();
            unique
                .into_iter()
                .filter(|fid| {
                    mesh.faces
                        .get(fid)
                        .is_some_and(|f| f.quad_diagonal.is_none() && face_outer_ring(f).len() >= 3)
                })
                .collect()
        }
        BevelTarget::Edges(eids) => {
            let target_keys: BTreeSet<[VertexId; 2]> = eids
                .iter()
                .filter_map(|eid| mesh.edges.get(eid).map(|e| edge_key(e.vertices)))
                .collect();
            if target_keys.is_empty() {
                return None;
            }
            let mut matched = Vec::new();
            let mut covered: BTreeSet<[VertexId; 2]> = BTreeSet::new();
            for (&fid, face) in &mesh.faces {
                if face.quad_diagonal.is_some() {
                    continue;
                }
                let outer = face_outer_ring(face);
                if outer.len() < 3 {
                    continue;
                }
                let all_match = (0..outer.len()).all(|i| {
                    target_keys.contains(&edge_key([outer[i], outer[(i + 1) % outer.len()]]))
                });
                if all_match {
                    for i in 0..outer.len() {
                        covered.insert(edge_key([outer[i], outer[(i + 1) % outer.len()]]));
                    }
                    matched.push(fid);
                }
            }
            if matched.is_empty() || covered != target_keys {
                return None;
            }
            matched
        }
        BevelTarget::All => {
            let mut matched = Vec::new();
            for (&fid, face) in &mesh.faces {
                if face.quad_diagonal.is_some() {
                    continue;
                }
                let outer = face_outer_ring(face);
                if outer.len() < 3 || (outer.len() == 4 && face.hole_starts.is_empty()) {
                    continue;
                }
                let Some(&(_area, n_face)) = face_geom.get(&fid) else {
                    continue;
                };
                let mut valid_cap = true;
                for i in 0..outer.len() {
                    let a = outer[i];
                    let b = outer[(i + 1) % outer.len()];
                    let Some(adj) = incidence.get(&edge_key([a, b])) else {
                        valid_cap = false;
                        break;
                    };
                    if adj.len() != 2 {
                        valid_cap = false;
                        break;
                    }
                    let other_fid = if adj[0] == fid { adj[1] } else { adj[0] };
                    let Some(&(_, n_other)) = face_geom.get(&other_fid) else {
                        valid_cap = false;
                        break;
                    };
                    let Some(outward) = outer_edge_outward(mesh, a, b, n_face) else {
                        valid_cap = false;
                        break;
                    };
                    if dot(n_face, n_other).abs() >= 0.05 || dot(n_other, outward) <= 0.95 {
                        valid_cap = false;
                        break;
                    }
                }
                if valid_cap {
                    matched.push(fid);
                }
            }
            matched
        }
    };

    if candidate_faces.is_empty() {
        return None;
    }

    candidate_faces.sort_by(|a, b| {
        let fa = &mesh.faces[a];
        let fb = &mesh.faces[b];
        let holes_a = !fa.hole_starts.is_empty();
        let holes_b = !fb.hole_starts.is_empty();
        let len_a = face_outer_ring(fa).len();
        let len_b = face_outer_ring(fb).len();
        let (area_a, na) = face_geom.get(a).copied().unwrap_or((0.0, [0.0; 3]));
        let (area_b, nb) = face_geom.get(b).copied().unwrap_or((0.0, [0.0; 3]));
        holes_b
            .cmp(&holes_a)
            .then_with(|| len_b.cmp(&len_a))
            .then_with(|| {
                if (area_a - area_b).abs() > 1e-6 {
                    area_b.total_cmp(&area_a)
                } else {
                    std::cmp::Ordering::Equal
                }
            })
            .then_with(|| nb[2].total_cmp(&na[2]))
            .then_with(|| a.cmp(b))
    });

    let mut working = mesh.clone();
    let mut used_outer_verts: BTreeSet<VertexId> = BTreeSet::new();
    let mut planned: Vec<PlannedCapChamfer> = Vec::new();
    let mut adj_map = incidence;
    let mut adj_dirty = false;

    for &fid in &candidate_faces {
        let Some(face) = working.faces.get(&fid) else {
            continue;
        };
        if face.quad_diagonal.is_some() {
            continue;
        }
        let has_holes = !face.hole_starts.is_empty();
        let outer_verts = face_outer_ring(face).to_vec();
        if outer_verts.len() < 3 || outer_verts.iter().any(|v| used_outer_verts.contains(v)) {
            continue;
        }
        let Some(n_face) = face_normal_f64(&working, fid) else {
            continue;
        };

        if adj_dirty {
            adj_map.clear();
            let mut adj_valid = true;
            for (&wfid, wface) in &working.faces {
                let Ok(pairs) = wface.boundary_corner_pairs() else {
                    adj_valid = false;
                    break;
                };
                for (i, j) in pairs {
                    adj_map
                        .entry(edge_key([wface.vertices[i], wface.vertices[j]]))
                        .or_default()
                        .push(wfid);
                }
            }
            if !adj_valid {
                continue;
            }
            adj_dirty = false;
        }
        let mut adjacent_walls: Vec<(FaceId, [f64; 3])> = Vec::new();
        let mut seen_walls: BTreeSet<FaceId> = BTreeSet::new();
        let mut walls_convex = true;
        for i in 0..outer_verts.len() {
            let a = outer_verts[i];
            let b = outer_verts[(i + 1) % outer_verts.len()];
            let Some(adj) = adj_map.get(&edge_key([a, b])) else {
                walls_convex = false;
                break;
            };
            if adj.len() != 2 {
                walls_convex = false;
                break;
            }
            let other_fid = if adj[0] == fid { adj[1] } else { adj[0] };
            let Some(n_other) = face_normal_f64(&working, other_fid) else {
                walls_convex = false;
                break;
            };
            let Some(outward) = outer_edge_outward(&working, a, b, n_face) else {
                walls_convex = false;
                break;
            };
            if dot(n_other, outward) <= 0.0 {
                walls_convex = false;
                break;
            }
            if seen_walls.insert(other_fid) {
                adjacent_walls.push((other_fid, n_other));
            }
        }
        if !walls_convex {
            continue;
        }

        let Some(bbox_before) = mesh_aabb(&working) else {
            continue;
        };

        let use_simple_inset =
            !has_holes && can_simple_inset(&working, face, n_face, f64::from(width));
        let region_policy = if has_holes {
            RegionAttributePolicy::GeneratedChartsOuterOnly
        } else {
            RegionAttributePolicy::GeneratedCharts
        };
        let inset_candidates: Vec<Operation> = if use_simple_inset {
            vec![
                Operation::Inset {
                    face: fid,
                    distance: width,
                },
                Operation::InsetRegion {
                    faces: vec![fid],
                    distance: width,
                    attribute_policy: region_policy,
                },
            ]
        } else {
            vec![Operation::InsetRegion {
                faces: vec![fid],
                distance: width,
                attribute_policy: region_policy,
            }]
        };

        let mut step_a = None;
        for op in inset_candidates {
            if let Ok((_plan, next_mesh)) = plan_and_evaluate(&working, &op) {
                step_a = Some((op, next_mesh));
                break;
            }
        }
        let Some((inset_op, after_inset)) = step_a else {
            continue;
        };

        let Some(offset) = to_f32_vec3([
            -n_face[0] * f64::from(width),
            -n_face[1] * f64::from(width),
            -n_face[2] * f64::from(width),
        ]) else {
            continue;
        };
        let transform_op = Operation::Transform {
            vertices: outer_verts.clone(),
            matrix: IDENTITY,
            offset,
        };
        let Ok((_transform_plan, after_transform)) = plan_and_evaluate(&after_inset, &transform_op)
        else {
            continue;
        };
        let Some(bbox_after) = mesh_aabb(&after_transform) else {
            continue;
        };
        let bbox_preserved = (0..3).all(|k| {
            bbox_after.0[k] >= bbox_before.0[k] - 1e-4 && bbox_after.1[k] <= bbox_before.1[k] + 1e-4
        });
        if !bbox_preserved {
            continue;
        }
        let walls_preserved = adjacent_walls.iter().all(|&(wfid, old_n)| {
            face_normal_f64(&after_transform, wfid).is_some_and(|new_n| dot(old_n, new_n) > 0.99)
        });
        if !walls_preserved {
            continue;
        }

        working = after_transform;
        adj_dirty = true;
        used_outer_verts.extend(outer_verts.iter().copied());
        planned.push(PlannedCapChamfer {
            inset_op,
            transform_op,
            edge_count: outer_verts.len(),
        });
    }

    if planned.is_empty()
        || (matches!(target, BevelTarget::Edges(_)) && planned.len() != candidate_faces.len())
    {
        return None;
    }

    Some(planned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Primitive, evaluate_reference};

    fn make_box(size: [f32; 3]) -> PolyMesh {
        evaluate_reference(
            &plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Box { size }),
            )
            .unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn plans_box_bevel_and_prismatic_subset() {
        let mesh = make_box([2.0, 2.0, 2.0]);
        let all_edges: Vec<EdgeId> = mesh.edges.keys().copied().collect();
        let trivalent = filter_trivalent_edges(&mesh, &all_edges);
        assert_eq!(trivalent.len(), 12);

        let planned = try_plan_bevel_component(&mesh, &trivalent, 0.15, 1, true).unwrap();
        assert_eq!(planned.beveled_edge_count, 12);
        assert!(planned.evaluated_mesh.is_some());

        let prismatic = try_plan_prismatic_subset(&mesh, &trivalent, 0.15, 2, false).unwrap();
        assert_eq!(prismatic.kernel_op, "prismatic_bevel");
        assert!(prismatic.beveled_edge_count >= 1);
    }

    #[test]
    fn can_simple_inset_and_planar_cap_chamfers_work() {
        let mesh = make_box([2.0, 2.0, 2.0]);
        let (&top_fid, top_face) = mesh
            .faces
            .iter()
            .find(|&(&fid, _)| face_normal_f64(&mesh, fid).is_some_and(|n| n[2] > 0.99))
            .unwrap();
        assert!(can_simple_inset(&mesh, top_face, [0.0, 0.0, 1.0], 0.2));
        assert!(!can_simple_inset(&mesh, top_face, [0.0, 0.0, 1.0], 1.5));

        let caps =
            try_plan_planar_cap_chamfers(&mesh, &BevelTarget::Faces(vec![top_fid]), 0.15).unwrap();
        assert_eq!(caps.len(), 1);
        assert_eq!(caps[0].edge_count, 4);
    }
}
