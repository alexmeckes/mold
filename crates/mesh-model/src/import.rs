//! Multi-format mesh import (OBJ, binary/ASCII STL, GLB, 3MF) and deterministic
//! manifold repair pipeline.

use crate::game::export::{AlphaMode, Material};
use crate::{
    EdgeId, FaceId, FaceShading, ModelError, PolyEdge, PolyFace, PolyMesh, QuadDiagonal, VertexId,
    add_vertex, alloc, cross, dot, invalid, key, rebuild_edges_with_boundary, sub, unsupported,
    validate,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct ImportOptions {
    pub scale: f64,
    pub center_origin: bool,
    pub weld_epsilon: f64,
    pub remove_degenerates: bool,
    pub fix_winding: bool,
    pub fill_holes: bool,
    pub max_hole_edges: usize,
    pub include_auxiliary_nodes: bool,
}

impl Default for ImportOptions {
    fn default() -> Self {
        Self {
            scale: 1.0,
            center_origin: false,
            weld_epsilon: 1e-5,
            remove_degenerates: true,
            fix_winding: true,
            fill_holes: true,
            max_hole_edges: 64,
            include_auxiliary_nodes: false,
        }
    }
}

impl ImportOptions {
    fn repair_options(&self) -> RepairOptions {
        RepairOptions {
            weld_epsilon: self.weld_epsilon,
            remove_degenerates: self.remove_degenerates,
            fix_winding: self.fix_winding,
            fill_holes: self.fill_holes,
            max_hole_edges: self.max_hole_edges,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct RepairOptions {
    pub weld_epsilon: f64,
    pub remove_degenerates: bool,
    pub fix_winding: bool,
    pub fill_holes: bool,
    pub max_hole_edges: usize,
}

impl Default for RepairOptions {
    fn default() -> Self {
        Self {
            weld_epsilon: 1e-5,
            remove_degenerates: true,
            fix_winding: true,
            fill_holes: true,
            max_hole_edges: 64,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct RepairStats {
    pub welded_vertices: usize,
    pub removed_degenerate_faces: usize,
    pub removed_duplicate_faces: usize,
    pub flipped_faces: usize,
    pub filled_holes: usize,
    pub filled_faces: usize,
    pub boundary_edges: usize,
    pub is_closed_solid: bool,
    pub euler_characteristic: i64,
    pub self_intersections: usize,
}

#[derive(Clone, Debug)]
pub struct RepairReport {
    pub mesh: PolyMesh,
    pub filled_face_ids: Vec<FaceId>,
    pub stats: RepairStats,
}

#[derive(Clone, Debug)]
pub struct ImportReport {
    pub format: String,
    pub mesh: PolyMesh,
    pub materials: BTreeMap<u32, Material>,
    pub material_names: BTreeMap<String, u32>,
    pub source_vertices: usize,
    pub source_faces: usize,
    pub stats: RepairStats,
}

type EdgeIncidenceMap = BTreeMap<(usize, usize), Vec<(usize, usize, usize)>>;
type EdgePolicyMap = BTreeMap<(usize, usize), (bool, f32)>;
type Mat4 = [[f64; 4]; 4];

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum WeldKey {
    Quantized([i128; 3]),
    Exact([u32; 3]),
}

struct WorkingFace {
    vertices: Vec<usize>,
    corner_uvs: Vec<[f32; 2]>,
    colors: Option<Vec<[f32; 4]>>,
    uv1: Option<Vec<[f32; 2]>>,
    material: u32,
    shading: FaceShading,
    quad_diagonal: Option<QuadDiagonal>,
    hole_starts: Vec<u32>,
    hole_names: Vec<String>,
    is_filled: bool,
}

struct RawFace {
    vertices: Vec<usize>,
    corner_uvs: Vec<[f32; 2]>,
    material: u32,
}

fn validate_import_options(options: &ImportOptions) -> Result<(), ModelError> {
    if !options.scale.is_finite() || options.scale <= 0.0 {
        return Err(invalid("import scale must be finite and positive"));
    }
    if !options.weld_epsilon.is_finite() || options.weld_epsilon < 0.0 {
        return Err(invalid("weld_epsilon must be finite and nonnegative"));
    }
    Ok(())
}

fn normalize_zero_bits(value: f32) -> u32 {
    if value == 0.0 {
        0.0_f32.to_bits()
    } else {
        value.to_bits()
    }
}

fn quantize_coord(value: f32, eps: f64) -> Result<i128, ModelError> {
    let scaled = (f64::from(value) / eps).round();
    if !scaled.is_finite() || scaled < (i128::MIN as f64) || scaled > (i128::MAX as f64) {
        return Err(invalid(
            "vertex coordinate overflows weld quantization grid",
        ));
    }
    Ok(scaled as i128)
}

fn weld_key(pos: [f32; 3], eps: f64) -> Result<WeldKey, ModelError> {
    if eps > 0.0 {
        Ok(WeldKey::Quantized([
            quantize_coord(pos[0], eps)?,
            quantize_coord(pos[1], eps)?,
            quantize_coord(pos[2], eps)?,
        ]))
    } else {
        Ok(WeldKey::Exact(pos.map(normalize_zero_bits)))
    }
}

fn working_face_ring_ranges(face: &WorkingFace) -> Vec<std::ops::Range<usize>> {
    let n = face.vertices.len();
    if face.hole_starts.is_empty() {
        return std::iter::once(0..n).collect();
    }
    let mut starts = Vec::with_capacity(face.hole_starts.len() + 2);
    starts.push(0);
    starts.extend(face.hole_starts.iter().map(|&s| s as usize));
    starts.push(n);
    let mut ranges = Vec::with_capacity(starts.len() - 1);
    for pair in starts.windows(2) {
        if pair[0] < pair[1] && pair[1] <= n {
            ranges.push(pair[0]..pair[1]);
        }
    }
    ranges
}

fn for_each_working_edge(face: &WorkingFace, mut f: impl FnMut(usize, usize)) {
    for r in working_face_ring_ranges(face) {
        if r.len() < 2 {
            continue;
        }
        for i in r.clone() {
            let j = if i + 1 == r.end { r.start } else { i + 1 };
            f(face.vertices[i], face.vertices[j]);
        }
    }
}

fn flip_working_face(face: &mut WorkingFace) {
    let ranges = working_face_ring_ranges(face);
    for r in ranges {
        if r.len() >= 3 {
            let tail = (r.start + 1)..r.end;
            face.vertices[tail.clone()].reverse();
            face.corner_uvs[tail.clone()].reverse();
            if let Some(colors) = &mut face.colors {
                colors[tail.clone()].reverse();
            }
            if let Some(uv1) = &mut face.uv1 {
                uv1[tail].reverse();
            }
        }
    }
}

fn normalize3(v: [f64; 3]) -> Option<[f64; 3]> {
    let len = dot(v, v).sqrt();
    if len.is_finite() && len > 1e-18 {
        Some([v[0] / len, v[1] / len, v[2] / len])
    } else {
        None
    }
}

fn newell_normal(pts: &[[f64; 3]]) -> Option<[f64; 3]> {
    if pts.len() < 3 {
        return None;
    }
    let mut n = [0.0_f64; 3];
    for (i, &a) in pts.iter().enumerate() {
        let b = pts[(i + 1) % pts.len()];
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    normalize3(n)
}

fn polygon_area_sq(positions: &[[f32; 3]], verts: &[usize]) -> f64 {
    if verts.len() < 3 {
        return 0.0;
    }
    let p0 = positions[verts[0]];
    let mut sum = [0.0_f64; 3];
    for pair in verts[1..].windows(2) {
        let c = cross(sub(positions[pair[0]], p0), sub(positions[pair[1]], p0));
        sum[0] += c[0];
        sum[1] += c[1];
        sum[2] += c[2];
    }
    0.25 * dot(sum, sum)
}

fn quad_is_strictly_planar(p: [[f32; 3]; 4]) -> bool {
    let origin = p[0];
    let d1 = sub(p[1], origin);
    let d2 = sub(p[2], origin);
    let d3 = sub(p[3], origin);
    let n1 = cross(d1, d2);
    let n2 = cross(d2, d3);
    let normal = [n1[0] + n2[0], n1[1] + n2[1], n1[2] + n2[2]];
    let Some(unit_n) = normalize3(normal) else {
        return false;
    };
    let extent = dot(d1, d1)
        .sqrt()
        .max(dot(d2, d2).sqrt())
        .max(dot(d3, d3).sqrt());
    let limit = extent.max(1e-20) * 1e-5;
    if dot(d1, unit_n).abs() > limit
        || dot(d2, unit_n).abs() > limit
        || dot(d3, unit_n).abs() > limit
    {
        return false;
    }
    // Also verify projected 2D quad is non-self-crossing and non-degenerate.
    let drop = (0..3)
        .max_by(|&a, &b| unit_n[a].abs().total_cmp(&unit_n[b].abs()))
        .unwrap_or(2);
    let axes = match drop {
        0 => [1, 2],
        1 => [2, 0],
        _ => [0, 1],
    };
    let q = p.map(|pt| [pt[axes[0]], pt[axes[1]]]);
    if q[0] == q[1] || q[1] == q[2] || q[2] == q[3] || q[3] == q[0] {
        return false;
    }
    if (0..4).any(|i| crate::orient(q[(i + 3) % 4], q[i], q[(i + 1) % 4]) == 0) {
        return false;
    }
    !crate::intersect(q[0], q[1], q[2], q[3]) && !crate::intersect(q[1], q[2], q[3], q[0])
}

fn plane_basis(n: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let ref_axis = if n[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let u = normalize3(cross(n, ref_axis)).unwrap_or([1.0, 0.0, 0.0]);
    let v = cross(n, u);
    (u, v)
}

fn cross2(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn dist2_2d(a: [f64; 2], b: [f64; 2]) -> f64 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    dx * dx + dy * dy
}

fn point_in_or_on_triangle_2d(
    p: [f64; 2],
    a: [f64; 2],
    b: [f64; 2],
    c: [f64; 2],
    eps: f64,
) -> bool {
    let c0 = cross2(a, b, p);
    let c1 = cross2(b, c, p);
    let c2 = cross2(c, a, p);
    c0 >= -eps && c1 >= -eps && c2 >= -eps
}

fn ear_clip_polygon(
    positions: &[[f32; 3]],
    ring: &[usize],
    normal: [f64; 3],
    existing_edges: Option<&BTreeSet<(usize, usize)>>,
) -> Option<Vec<[usize; 3]>> {
    let k = ring.len();
    if k < 3 {
        return None;
    }
    let pts3: Vec<[f64; 3]> = ring
        .iter()
        .map(|&vi| positions[vi].map(f64::from))
        .collect();
    let mut centroid = [0.0_f64; 3];
    for p in &pts3 {
        centroid[0] += p[0];
        centroid[1] += p[1];
        centroid[2] += p[2];
    }
    let inv_k = 1.0 / (k as f64);
    centroid = centroid.map(|c| c * inv_k);
    let (u, v) = plane_basis(normal);
    let pts2: Vec<[f64; 2]> = pts3
        .iter()
        .map(|p| {
            let d = [p[0] - centroid[0], p[1] - centroid[1], p[2] - centroid[2]];
            [dot(d, u), dot(d, v)]
        })
        .collect();

    let mut remaining: Vec<usize> = (0..k).collect();
    let mut tris = Vec::with_capacity(k - 2);
    let mut used_chords = BTreeSet::new();

    while remaining.len() > 3 {
        let m = remaining.len();
        let mut best: Option<(usize, f64)> = None;
        for idx in 0..m {
            let prev = remaining[(idx + m - 1) % m];
            let curr = remaining[idx];
            let next = remaining[(idx + 1) % m];
            let a = pts2[prev];
            let b = pts2[curr];
            let c = pts2[next];
            let area2 = cross2(a, b, c);
            if area2 <= 1e-18 {
                continue;
            }
            let tri_v = [ring[prev], ring[curr], ring[next]];
            if mesh_core::triangle_degenerate(tri_v.map(|vi| positions[vi])) {
                continue;
            }
            let chord = (tri_v[0].min(tri_v[2]), tri_v[0].max(tri_v[2]));
            if existing_edges.is_some_and(|edges| edges.contains(&chord))
                || used_chords.contains(&chord)
            {
                continue;
            }
            let eps = 1e-12 * area2;
            let contains_other = remaining.iter().copied().any(|other| {
                other != prev
                    && other != curr
                    && other != next
                    && point_in_or_on_triangle_2d(pts2[other], a, b, c, eps)
            });
            if contains_other {
                continue;
            }
            let denom = (dist2_2d(a, b) + dist2_2d(b, c) + dist2_2d(c, a)).max(1e-30);
            let quality = area2 / denom;
            if best.is_none_or(|(_, best_q)| quality > best_q) {
                best = Some((idx, quality));
            }
        }
        let (ear_idx, _) = best?;
        let prev = remaining[(ear_idx + m - 1) % m];
        let curr = remaining[ear_idx];
        let next = remaining[(ear_idx + 1) % m];
        let chord = (ring[prev].min(ring[next]), ring[prev].max(ring[next]));
        used_chords.insert(chord);
        tris.push([prev, curr, next]);
        remaining.remove(ear_idx);
    }

    let [i0, i1, i2] = [remaining[0], remaining[1], remaining[2]];
    let area2 = cross2(pts2[i0], pts2[i1], pts2[i2]);
    if area2 <= 1e-18 {
        return None;
    }
    let tri_v = [ring[i0], ring[i1], ring[i2]];
    if mesh_core::triangle_degenerate(tri_v.map(|vi| positions[vi])) {
        return None;
    }
    tris.push([i0, i1, i2]);
    Some(tris)
}

fn component_signed_volume(
    positions: &[[f32; 3]],
    faces: &[WorkingFace],
    component: &[usize],
    flip_flag: &[bool],
) -> f64 {
    let Some(&first_fi) = component.first() else {
        return 0.0;
    };
    let Some(&anchor_vi) = faces[first_fi].vertices.first() else {
        return 0.0;
    };
    let anchor = positions[anchor_vi].map(f64::from);
    let mut sum6 = 0.0_f64;
    for &fi in component {
        let f = &faces[fi];
        let sign = if flip_flag[fi] { -1.0 } else { 1.0 };
        for r in working_face_ring_ranges(f) {
            if r.len() < 3 {
                continue;
            }
            let p0 = positions[f.vertices[r.start]].map(f64::from);
            let a = [p0[0] - anchor[0], p0[1] - anchor[1], p0[2] - anchor[2]];
            for pair in f.vertices[r.start + 1..r.end].windows(2) {
                let p1 = positions[pair[0]].map(f64::from);
                let p2 = positions[pair[1]].map(f64::from);
                let b = [p1[0] - anchor[0], p1[1] - anchor[1], p1[2] - anchor[2]];
                let c = [p2[0] - anchor[0], p2[1] - anchor[1], p2[2] - anchor[2]];
                sum6 += sign * dot(a, cross(b, c));
            }
        }
    }
    sum6 / 6.0
}

fn build_edge_incidence(faces: &[WorkingFace]) -> EdgeIncidenceMap {
    let mut incidence: EdgeIncidenceMap = BTreeMap::new();
    for (fi, face) in faces.iter().enumerate() {
        for_each_working_edge(face, |u, v| {
            let ek = (u.min(v), u.max(v));
            incidence.entry(ek).or_default().push((fi, u, v));
        });
    }
    incidence
}

fn fix_winding_pass(
    positions: &[[f32; 3]],
    faces: &mut [WorkingFace],
    closed_shells_only: bool,
) -> usize {
    if faces.is_empty() {
        return 0;
    }
    let incidence = build_edge_incidence(faces);
    let mut adj: Vec<Vec<(usize, bool)>> = vec![Vec::new(); faces.len()];
    let mut face_not_closed = vec![false; faces.len()];

    for incidents in incidence.values() {
        if incidents.len() == 2 {
            let (f0, u0, v0) = incidents[0];
            let (f1, u1, v1) = incidents[1];
            if f0 != f1 {
                let same_dir = u0 == u1 && v0 == v1;
                adj[f0].push((f1, same_dir));
                adj[f1].push((f0, same_dir));
            }
        } else {
            for &(fi, _, _) in incidents {
                face_not_closed[fi] = true;
            }
        }
    }
    for neighbors in &mut adj {
        neighbors.sort_unstable();
        neighbors.dedup();
    }

    let mut visited = vec![false; faces.len()];
    let mut flip_flag = vec![false; faces.len()];
    let mut queue = VecDeque::new();

    for seed in 0..faces.len() {
        if visited[seed] {
            continue;
        }
        visited[seed] = true;
        flip_flag[seed] = false;
        queue.push_back(seed);
        let mut component = Vec::new();
        let mut is_closed = true;
        let mut flipped_in_comp = 0usize;

        while let Some(cur) = queue.pop_front() {
            component.push(cur);
            if face_not_closed[cur] {
                is_closed = false;
            }
            if flip_flag[cur] {
                flipped_in_comp += 1;
            }
            for &(nbr, same_dir) in &adj[cur] {
                if !visited[nbr] {
                    visited[nbr] = true;
                    flip_flag[nbr] = if closed_shells_only {
                        false
                    } else {
                        flip_flag[cur] ^ same_dir
                    };
                    queue.push_back(nbr);
                }
            }
        }

        if is_closed {
            let vol = component_signed_volume(positions, faces, &component, &flip_flag);
            if vol < 0.0 {
                for &fi in &component {
                    flip_flag[fi] = !flip_flag[fi];
                }
            }
        } else if !closed_shells_only && flipped_in_comp * 2 > component.len() {
            for &fi in &component {
                flip_flag[fi] = !flip_flag[fi];
            }
        }
    }

    let mut flipped_count = 0usize;
    for (face, &should_flip) in faces.iter_mut().zip(&flip_flag) {
        if should_flip {
            flip_working_face(face);
            flipped_count += 1;
        }
    }
    flipped_count
}

fn fill_boundary_holes(
    positions: &mut Vec<[f32; 3]>,
    faces: &mut Vec<WorkingFace>,
    max_hole_edges: usize,
) -> (usize, usize) {
    if max_hole_edges < 3 || faces.is_empty() {
        return (0, 0);
    }

    let incidence = build_edge_incidence(faces);
    let mut existing_edges: BTreeSet<(usize, usize)> = incidence.keys().copied().collect();
    let mut seen_face_sets: BTreeSet<Vec<usize>> = faces
        .iter()
        .map(|f| {
            let mut v = f.vertices.clone();
            v.sort_unstable();
            v
        })
        .collect();

    let mut remaining: BTreeSet<(usize, usize)> = BTreeSet::new();
    let mut edge_material: BTreeMap<(usize, usize), u32> = BTreeMap::new();
    let mut outgoing: BTreeMap<usize, Vec<usize>> = BTreeMap::new();

    for incidents in incidence.values() {
        if incidents.len() == 1 {
            let (fi, u, v) = incidents[0];
            if u != v && remaining.insert((u, v)) {
                edge_material.insert((u, v), faces[fi].material);
                outgoing.entry(u).or_default().push(v);
            }
        }
    }
    for targets in outgoing.values_mut() {
        targets.sort_unstable();
        targets.dedup();
    }

    let mut loops: Vec<(Vec<usize>, u32)> = Vec::new();
    while let Some(&(start_u, start_v)) = remaining.first() {
        remaining.remove(&(start_u, start_v));
        let mat = edge_material.get(&(start_u, start_v)).copied().unwrap_or(0);
        let mut chain = vec![start_u, start_v];
        let mut pos_in_chain: BTreeMap<usize, usize> = BTreeMap::new();
        pos_in_chain.insert(start_u, 0);
        pos_in_chain.insert(start_v, 1);

        loop {
            let cur = *chain.last().unwrap();
            let next_v = outgoing.get(&cur).and_then(|targets| {
                targets
                    .iter()
                    .copied()
                    .find(|&v| remaining.contains(&(cur, v)))
            });
            let Some(next_v) = next_v else {
                break;
            };
            remaining.remove(&(cur, next_v));
            if next_v == start_u {
                loops.push((chain, mat));
                break;
            }
            if let Some(&pinch_pos) = pos_in_chain.get(&next_v) {
                let sub_loop = chain[pinch_pos..].to_vec();
                let sub_mat = edge_material
                    .get(&(sub_loop[0], sub_loop[1]))
                    .copied()
                    .unwrap_or(mat);
                loops.push((sub_loop, sub_mat));
                for &removed_v in &chain[pinch_pos + 1..] {
                    pos_in_chain.remove(&removed_v);
                }
                chain.truncate(pinch_pos + 1);
            } else {
                pos_in_chain.insert(next_v, chain.len());
                chain.push(next_v);
            }
        }
    }

    let mut filled_holes = 0usize;
    let mut filled_faces = 0usize;

    for (ring, material) in loops {
        let len = ring.len();
        if !(3..=max_hole_edges).contains(&len) {
            continue;
        }
        let cap: Vec<usize> = ring.into_iter().rev().collect();
        let pts3: Vec<[f64; 3]> = cap.iter().map(|&vi| positions[vi].map(f64::from)).collect();
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        let mut centroid = [0.0_f64; 3];
        for p in &pts3 {
            for ((lo_c, hi_c), (cen_c, &val)) in
                lo.iter_mut().zip(&mut hi).zip(centroid.iter_mut().zip(p))
            {
                *lo_c = lo_c.min(val);
                *hi_c = hi_c.max(val);
                *cen_c += val;
            }
        }
        let inv_len = 1.0 / (len as f64);
        centroid = centroid.map(|c| c * inv_len);
        let diag = {
            let d = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
            dot(d, d).sqrt()
        };
        let normal = newell_normal(&pts3);
        let max_plane_dist = normal.map_or(f64::INFINITY, |n| {
            pts3.iter()
                .map(|p| {
                    let d = [p[0] - centroid[0], p[1] - centroid[1], p[2] - centroid[2]];
                    dot(d, n).abs()
                })
                .fold(0.0_f64, f64::max)
        });
        let planar_tol = 1e-4 * diag.max(1.0);
        let is_planar = normal.is_some() && max_plane_dist <= planar_tol;

        let mut emitted: Vec<(Vec<usize>, Option<QuadDiagonal>)> = Vec::new();
        let mut added_centroid = false;

        if len == 3 {
            let tri = [cap[0], cap[1], cap[2]];
            if !mesh_core::triangle_degenerate(tri.map(|vi| positions[vi])) {
                let mut key_v = tri.to_vec();
                key_v.sort_unstable();
                if !seen_face_sets.contains(&key_v) {
                    emitted.push((tri.to_vec(), None));
                }
            }
        } else if len == 4 {
            let p4 = [
                positions[cap[0]],
                positions[cap[1]],
                positions[cap[2]],
                positions[cap[3]],
            ];
            let mut key_quad = cap.clone();
            key_quad.sort_unstable();
            if is_planar && !seen_face_sets.contains(&key_quad) && quad_is_strictly_planar(p4) {
                emitted.push((cap.clone(), None));
            } else {
                let d02 = {
                    let d = sub(p4[2], p4[0]);
                    dot(d, d)
                };
                let d13 = {
                    let d = sub(p4[3], p4[1]);
                    dot(d, d)
                };
                let order = if d02 <= d13 {
                    [QuadDiagonal::ZeroTwo, QuadDiagonal::OneThree]
                } else {
                    [QuadDiagonal::OneThree, QuadDiagonal::ZeroTwo]
                };
                if is_planar
                    && !seen_face_sets.contains(&key_quad)
                    && let Some(valid_diag) = order
                        .into_iter()
                        .find(|&diag| crate::quad::triangles_from_positions_array(p4, diag).is_ok())
                {
                    emitted.push((cap.clone(), Some(valid_diag)));
                }
                if emitted.is_empty() {
                    for diag in order {
                        let (t0, t1, chord) = match diag {
                            QuadDiagonal::ZeroTwo => (
                                [cap[0], cap[1], cap[2]],
                                [cap[0], cap[2], cap[3]],
                                (cap[0].min(cap[2]), cap[0].max(cap[2])),
                            ),
                            QuadDiagonal::OneThree => (
                                [cap[0], cap[1], cap[3]],
                                [cap[1], cap[2], cap[3]],
                                (cap[1].min(cap[3]), cap[1].max(cap[3])),
                            ),
                        };
                        let mut k0 = t0.to_vec();
                        k0.sort_unstable();
                        let mut k1 = t1.to_vec();
                        k1.sort_unstable();
                        if !existing_edges.contains(&chord)
                            && !seen_face_sets.contains(&k0)
                            && !seen_face_sets.contains(&k1)
                            && !mesh_core::triangle_degenerate(t0.map(|vi| positions[vi]))
                            && !mesh_core::triangle_degenerate(t1.map(|vi| positions[vi]))
                        {
                            emitted.push((t0.to_vec(), None));
                            emitted.push((t1.to_vec(), None));
                            break;
                        }
                    }
                }
            }
        } else {
            if is_planar
                && let Some(n) = normal
                && let Some(tris) = ear_clip_polygon(positions, &cap, n, Some(&existing_edges))
            {
                let mut all_valid = true;
                let mut candidate = Vec::with_capacity(tris.len());
                for [a, b, c] in tris {
                    let tri = vec![cap[a], cap[b], cap[c]];
                    let mut kt = tri.clone();
                    kt.sort_unstable();
                    if seen_face_sets.contains(&kt) {
                        all_valid = false;
                        break;
                    }
                    candidate.push((tri, None));
                }
                if all_valid {
                    emitted = candidate;
                }
            }
            if emitted.is_empty() {
                let c_pos = centroid.map(|x| x as f32);
                if c_pos.iter().all(|x| x.is_finite()) {
                    let c_idx = positions.len();
                    let fan_valid = (0..len).all(|i| {
                        let a = positions[cap[i]];
                        let b = positions[cap[(i + 1) % len]];
                        !mesh_core::triangle_degenerate([c_pos, a, b])
                    });
                    if fan_valid {
                        positions.push(c_pos);
                        added_centroid = true;
                        for i in 0..len {
                            emitted.push((vec![c_idx, cap[i], cap[(i + 1) % len]], None));
                        }
                    }
                }
            }
        }

        if emitted.is_empty() {
            if added_centroid {
                positions.pop();
            }
            continue;
        }

        filled_holes += 1;
        filled_faces += emitted.len();
        for (verts, quad_diagonal) in emitted {
            let mut key_v = verts.clone();
            key_v.sort_unstable();
            seen_face_sets.insert(key_v);
            for i in 0..verts.len() {
                let u = verts[i];
                let v = verts[(i + 1) % verts.len()];
                existing_edges.insert((u.min(v), u.max(v)));
            }
            let corner_uvs = vec![[0.0, 0.0]; verts.len()];
            faces.push(WorkingFace {
                vertices: verts,
                corner_uvs,
                colors: None,
                uv1: None,
                material,
                shading: FaceShading::Flat,
                quad_diagonal,
                hole_starts: Vec::new(),
                hole_names: Vec::new(),
                is_filled: true,
            });
        }
    }

    (filled_holes, filled_faces)
}

fn collapse_consecutive_vertices(face: &mut WorkingFace) {
    let n = face.vertices.len();
    if n < 2 || !face.hole_starts.is_empty() {
        return;
    }
    let mut keep_indices = Vec::with_capacity(n);
    for (i, &v) in face.vertices.iter().enumerate() {
        if keep_indices
            .last()
            .is_none_or(|&prev_i: &usize| face.vertices[prev_i] != v)
        {
            keep_indices.push(i);
        }
    }
    while keep_indices.len() > 1
        && face.vertices[*keep_indices.first().unwrap()]
            == face.vertices[*keep_indices.last().unwrap()]
    {
        keep_indices.pop();
    }
    if keep_indices.len() == n {
        return;
    }
    face.vertices = keep_indices.iter().map(|&i| face.vertices[i]).collect();
    face.corner_uvs = keep_indices.iter().map(|&i| face.corner_uvs[i]).collect();
    if let Some(colors) = &mut face.colors {
        *colors = keep_indices.iter().map(|&i| colors[i]).collect();
    }
    if let Some(uv1) = &mut face.uv1 {
        *uv1 = keep_indices.iter().map(|&i| uv1[i]).collect();
    }
    if face.vertices.len() != 4 {
        face.quad_diagonal = None;
    }
}

fn split_nonplanar_or_oversized_face(
    positions: &mut Vec<[f32; 3]>,
    face: WorkingFace,
) -> Vec<WorkingFace> {
    if !face.hole_starts.is_empty() {
        return vec![face];
    }
    let n = face.vertices.len();
    if n == 3 {
        return vec![face];
    }
    if n == 4 {
        let p4 = [
            positions[face.vertices[0]],
            positions[face.vertices[1]],
            positions[face.vertices[2]],
            positions[face.vertices[3]],
        ];
        if face.quad_diagonal.is_none() && quad_is_strictly_planar(p4) {
            return vec![face];
        }
        if let Some(diag) = face.quad_diagonal
            && crate::quad::triangles_from_positions_array(p4, diag).is_ok()
        {
            return vec![face];
        }
        let d02 = {
            let d = sub(p4[2], p4[0]);
            dot(d, d)
        };
        let d13 = {
            let d = sub(p4[3], p4[1]);
            dot(d, d)
        };
        let order = if d02 <= d13 {
            [QuadDiagonal::ZeroTwo, QuadDiagonal::OneThree]
        } else {
            [QuadDiagonal::OneThree, QuadDiagonal::ZeroTwo]
        };
        for diag in order {
            if crate::quad::triangles_from_positions_array(p4, diag).is_ok() {
                let mut f = face;
                f.quad_diagonal = Some(diag);
                return vec![f];
            }
        }
        // Quad is folded past 90 deg; split into 2 triangles along shorter diagonal.
        let tris = match order[0] {
            QuadDiagonal::ZeroTwo => [[0usize, 1, 2], [0, 2, 3]],
            QuadDiagonal::OneThree => [[0, 1, 3], [1, 2, 3]],
        };
        return tris
            .into_iter()
            .filter_map(|t| {
                let verts: Vec<usize> = t.into_iter().map(|k| face.vertices[k]).collect();
                if mesh_core::triangle_degenerate([
                    positions[verts[0]],
                    positions[verts[1]],
                    positions[verts[2]],
                ]) {
                    return None;
                }
                Some(WorkingFace {
                    vertices: verts,
                    corner_uvs: t.into_iter().map(|k| face.corner_uvs[k]).collect(),
                    colors: face
                        .colors
                        .as_ref()
                        .map(|c| t.into_iter().map(|k| c[k]).collect()),
                    uv1: face
                        .uv1
                        .as_ref()
                        .map(|u| t.into_iter().map(|k| u[k]).collect()),
                    material: face.material,
                    shading: face.shading,
                    quad_diagonal: None,
                    hole_starts: Vec::new(),
                    hole_names: Vec::new(),
                    is_filled: face.is_filled,
                })
            })
            .collect();
    }

    // For N > 4, check if it fits the 64-vertex planar polygon contract.
    let pts3: Vec<[f64; 3]> = face
        .vertices
        .iter()
        .map(|&vi| positions[vi].map(f64::from))
        .collect();
    let normal = newell_normal(&pts3);
    let is_strictly_planar = n <= 64
        && normal.is_some_and(|unit_n| {
            let origin = positions[face.vertices[0]];
            let extent = face
                .vertices
                .iter()
                .map(|&vi| {
                    let d = sub(positions[vi], origin);
                    dot(d, d).sqrt()
                })
                .fold(0.0_f64, f64::max);
            let limit = extent.max(1e-20) * 1e-5;
            face.vertices
                .iter()
                .all(|&vi| dot(sub(positions[vi], origin), unit_n).abs() <= limit)
        });
    if is_strictly_planar {
        return vec![face];
    }

    if let Some(unit_n) = normal
        && let Some(tris) = ear_clip_polygon(positions, &face.vertices, unit_n, None)
    {
        return tris
            .into_iter()
            .map(|t| WorkingFace {
                vertices: t.into_iter().map(|k| face.vertices[k]).collect(),
                corner_uvs: t.into_iter().map(|k| face.corner_uvs[k]).collect(),
                colors: face
                    .colors
                    .as_ref()
                    .map(|c| t.into_iter().map(|k| c[k]).collect()),
                uv1: face
                    .uv1
                    .as_ref()
                    .map(|u| t.into_iter().map(|k| u[k]).collect()),
                material: face.material,
                shading: face.shading,
                quad_diagonal: None,
                hole_starts: Vec::new(),
                hole_names: Vec::new(),
                is_filled: face.is_filled,
            })
            .collect();
    }

    // Centroid fan fallback for non-planar N-gons.
    let mut centroid = [0.0_f64; 3];
    let mut uv_avg = [0.0_f64; 2];
    for (p, uv) in pts3.iter().zip(&face.corner_uvs) {
        centroid[0] += p[0];
        centroid[1] += p[1];
        centroid[2] += p[2];
        uv_avg[0] += f64::from(uv[0]);
        uv_avg[1] += f64::from(uv[1]);
    }
    let inv_n = 1.0 / (n as f64);
    let c_pos = centroid.map(|x| (x * inv_n) as f32);
    let c_uv = uv_avg.map(|x| (x * inv_n) as f32);
    let c_idx = positions.len();
    positions.push(c_pos);
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let j = (i + 1) % n;
        let tri = [c_idx, face.vertices[i], face.vertices[j]];
        if mesh_core::triangle_degenerate(tri.map(|vi| positions[vi])) {
            continue;
        }
        out.push(WorkingFace {
            vertices: tri.to_vec(),
            corner_uvs: vec![c_uv, face.corner_uvs[i], face.corner_uvs[j]],
            colors: None,
            uv1: None,
            material: face.material,
            shading: face.shading,
            quad_diagonal: None,
            hole_starts: Vec::new(),
            hole_names: Vec::new(),
            is_filled: face.is_filled,
        });
    }
    out
}

pub fn repair_mesh(mesh: &PolyMesh, options: &RepairOptions) -> Result<RepairReport, ModelError> {
    if !options.weld_epsilon.is_finite() || options.weld_epsilon < 0.0 {
        return Err(invalid("weld_epsilon must be finite and nonnegative"));
    }
    for &p in mesh.vertices.values() {
        if p.iter().any(|x| !x.is_finite()) {
            return Err(invalid("mesh contains nonfinite vertex coordinate"));
        }
    }
    if mesh.faces.is_empty() {
        return Ok(RepairReport {
            mesh: PolyMesh::default(),
            filled_face_ids: Vec::new(),
            stats: RepairStats {
                welded_vertices: 0,
                removed_degenerate_faces: 0,
                removed_duplicate_faces: 0,
                flipped_faces: 0,
                filled_holes: 0,
                filled_faces: 0,
                boundary_edges: 0,
                is_closed_solid: false,
                euler_characteristic: 0,
                self_intersections: 0,
            },
        });
    }

    // Step 1: Deterministic vertex welding in ascending VertexId order.
    let mut positions: Vec<[f32; 3]> = Vec::with_capacity(mesh.vertices.len());
    let mut weld_table: BTreeMap<WeldKey, usize> = BTreeMap::new();
    let mut vertex_remap: BTreeMap<VertexId, usize> = BTreeMap::new();
    let mut welded_vertices = 0usize;

    for (&vid, &pos) in &mesh.vertices {
        let wk = weld_key(pos, options.weld_epsilon)?;
        if let Some(&existing_idx) = weld_table.get(&wk) {
            vertex_remap.insert(vid, existing_idx);
            welded_vertices += 1;
        } else {
            let new_idx = positions.len();
            positions.push(pos);
            weld_table.insert(wk, new_idx);
            vertex_remap.insert(vid, new_idx);
        }
    }

    // Preserve edge seam/crease policies across vertex remapping.
    let mut edge_policies: EdgePolicyMap = BTreeMap::new();
    for edge in mesh.edges.values() {
        if let (Some(&a), Some(&b)) = (
            vertex_remap.get(&edge.vertices[0]),
            vertex_remap.get(&edge.vertices[1]),
        ) && a != b
        {
            let entry = edge_policies.entry((a.min(b), a.max(b))).or_default();
            entry.0 |= edge.seam;
            if edge.crease.is_finite() {
                entry.1 = entry.1.max(edge.crease.clamp(0.0, 1.0));
            }
        }
    }

    // Step 2: Build working faces, remove degenerates & duplicates.
    let mut working_faces: Vec<WorkingFace> = Vec::with_capacity(mesh.faces.len());
    let mut seen_face_sets: BTreeSet<Vec<usize>> = BTreeSet::new();
    let mut removed_degenerate_faces = 0usize;
    let mut removed_duplicate_faces = 0usize;

    for (&fid, face) in &mesh.faces {
        let mut verts = Vec::with_capacity(face.vertices.len());
        for v in &face.vertices {
            let idx = *vertex_remap
                .get(v)
                .ok_or_else(|| invalid("face references missing vertex"))?;
            verts.push(idx);
        }
        let corner_uvs = if face.corner_uvs.is_empty() {
            vec![[0.0, 0.0]; verts.len()]
        } else if face.corner_uvs.len() == verts.len() {
            if face.corner_uvs.iter().flatten().any(|x| !x.is_finite()) {
                return Err(invalid("face contains nonfinite UV coordinate"));
            }
            face.corner_uvs.clone()
        } else {
            return Err(invalid("face corner_uvs length does not match vertices"));
        };
        let colors = mesh
            .game_attributes
            .colors
            .get(&fid)
            .filter(|c| c.len() == verts.len())
            .cloned();
        let uv1 = mesh
            .game_attributes
            .uv1
            .get(&fid)
            .filter(|u| u.len() == verts.len())
            .cloned();

        let mut wf = WorkingFace {
            vertices: verts,
            corner_uvs,
            colors,
            uv1,
            material: face.material,
            shading: face.shading,
            quad_diagonal: face.quad_diagonal,
            hole_starts: face.hole_starts.clone(),
            hole_names: face.hole_names.clone(),
            is_filled: false,
        };

        if options.remove_degenerates {
            collapse_consecutive_vertices(&mut wf);
            let unique_count = wf.vertices.iter().collect::<BTreeSet<_>>().len();
            if wf.vertices.len() < 3 || unique_count != wf.vertices.len() {
                removed_degenerate_faces += 1;
                continue;
            }
            let area_sq = polygon_area_sq(&positions, &wf.vertices);
            let tri_deg = wf.vertices.len() == 3
                && mesh_core::triangle_degenerate([
                    positions[wf.vertices[0]],
                    positions[wf.vertices[1]],
                    positions[wf.vertices[2]],
                ]);
            if !area_sq.is_finite() || area_sq <= 1e-18 || tri_deg {
                removed_degenerate_faces += 1;
                continue;
            }
            let mut canonical = wf.vertices.clone();
            canonical.sort_unstable();
            if !seen_face_sets.insert(canonical) {
                removed_duplicate_faces += 1;
                continue;
            }
        }

        let normalized = split_nonplanar_or_oversized_face(&mut positions, wf);
        if normalized.is_empty() && options.remove_degenerates {
            removed_degenerate_faces += 1;
            continue;
        }
        working_faces.extend(normalized);
    }

    // Prune unreferenced vertices deterministically while preserving order.
    let mut used_vertices = vec![false; positions.len()];
    for face in &working_faces {
        for &vi in &face.vertices {
            used_vertices[vi] = true;
        }
    }
    let mut compact_remap = vec![usize::MAX; positions.len()];
    let mut compact_positions = Vec::with_capacity(positions.len());
    for (old_i, (&pos, &used)) in positions.iter().zip(&used_vertices).enumerate() {
        if used {
            compact_remap[old_i] = compact_positions.len();
            compact_positions.push(pos);
        }
    }
    positions = compact_positions;
    for face in &mut working_faces {
        for vi in &mut face.vertices {
            *vi = compact_remap[*vi];
        }
    }
    let mut compact_policies: EdgePolicyMap = BTreeMap::new();
    for ((a, b), policy) in edge_policies {
        if a < compact_remap.len() && b < compact_remap.len() {
            let na = compact_remap[a];
            let nb = compact_remap[b];
            if na != usize::MAX && nb != usize::MAX && na != nb {
                let entry = compact_policies
                    .entry((na.min(nb), na.max(nb)))
                    .or_default();
                entry.0 |= policy.0;
                entry.1 = entry.1.max(policy.1);
            }
        }
    }
    edge_policies = compact_policies;

    // Step 3: Consistent winding & outward orientation.
    let mut flipped_faces = 0usize;
    if options.fix_winding {
        flipped_faces += fix_winding_pass(&positions, &mut working_faces, false);
    }

    // Step 4: Boundary hole filling.
    let (filled_holes, filled_faces) = if options.fill_holes && options.max_hole_edges >= 3 {
        fill_boundary_holes(&mut positions, &mut working_faces, options.max_hole_edges)
    } else {
        (0, 0)
    };

    // Re-run closed-shell signed-volume check if holes closed any shell.
    if filled_holes > 0 && options.fix_winding {
        flipped_faces += fix_winding_pass(&positions, &mut working_faces, true);
    }

    // Guard against non-manifold edges before validation.
    let final_incidence = build_edge_incidence(&working_faces);
    for (&(u, v), incidents) in &final_incidence {
        if incidents.len() > 2 {
            return Err(invalid(format!(
                "non-manifold edge ({u}, {v}) has {} incident faces after repair",
                incidents.len()
            )));
        }
    }

    // Step 5: Assemble final PolyMesh, rebuild edges, and validate.
    let mut out = PolyMesh::default();
    let mut vid_map = Vec::with_capacity(positions.len());
    for pos in positions {
        vid_map.push(add_vertex(&mut out, pos)?);
    }

    let mut filled_face_ids = Vec::with_capacity(filled_faces);
    for wf in working_faces {
        let fid = FaceId(alloc(&mut out)?);
        let verts: Vec<VertexId> = wf.vertices.into_iter().map(|i| vid_map[i]).collect();
        if let Some(colors) = wf.colors {
            out.game_attributes.colors.insert(fid, colors);
        }
        if let Some(uv1) = wf.uv1 {
            out.game_attributes.uv1.insert(fid, uv1);
        }
        out.faces.insert(
            fid,
            PolyFace {
                quad_diagonal: wf.quad_diagonal,
                shading: wf.shading,
                vertices: verts,
                corner_uvs: wf.corner_uvs,
                material: wf.material,
                hole_starts: wf.hole_starts,
                hole_names: wf.hole_names,
            },
        );
        if wf.is_filled {
            filled_face_ids.push(fid);
        }
    }

    for ((a, b), (seam, crease)) in edge_policies {
        if (seam || crease > 0.0) && final_incidence.contains_key(&(a, b)) {
            let eid = EdgeId(alloc(&mut out)?);
            out.edges.insert(
                eid,
                PolyEdge {
                    vertices: key([vid_map[a], vid_map[b]]),
                    seam,
                    crease,
                },
            );
        }
    }

    let boundary_edge_ids = rebuild_edges_with_boundary(&mut out)?;
    let boundary_edges = boundary_edge_ids.len();
    validate(&out)?;
    let self_intersections = crate::spatial::check_intersections(&out)?.len();
    let is_closed_solid = !out.faces.is_empty()
        && boundary_edges == 0
        && crate::solid_orientation::certify(&out).is_ok();
    let euler_characteristic =
        out.vertices.len() as i64 - out.edges.len() as i64 + out.faces.len() as i64;

    Ok(RepairReport {
        mesh: out,
        filled_face_ids,
        stats: RepairStats {
            welded_vertices,
            removed_degenerate_faces,
            removed_duplicate_faces,
            flipped_faces,
            filled_holes,
            filled_faces,
            boundary_edges,
            is_closed_solid,
            euler_characteristic,
            self_intersections,
        },
    })
}

fn build_and_repair_raw_mesh(
    mut raw_positions: Vec<[f64; 3]>,
    raw_faces: Vec<RawFace>,
    options: &ImportOptions,
) -> Result<RepairReport, ModelError> {
    if raw_faces.is_empty() {
        return Err(invalid("imported mesh contains no faces"));
    }

    for pos in &mut raw_positions {
        for c in pos.iter_mut() {
            *c *= options.scale;
            if !c.is_finite() {
                return Err(invalid("scaled vertex coordinate is nonfinite"));
            }
        }
    }

    if options.center_origin {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        let mut any = false;
        for f in &raw_faces {
            for &vi in &f.vertices {
                let p = raw_positions[vi];
                for ((lo_c, hi_c), val) in lo.iter_mut().zip(&mut hi).zip(p) {
                    *lo_c = lo_c.min(val);
                    *hi_c = hi_c.max(val);
                }
                any = true;
            }
        }
        if any {
            let center = [
                0.5 * (lo[0] + hi[0]),
                0.5 * (lo[1] + hi[1]),
                0.5 * (lo[2] + hi[2]),
            ];
            for pos in &mut raw_positions {
                for (coord, center_c) in pos.iter_mut().zip(center) {
                    *coord -= center_c;
                }
            }
        }
    }

    let mut raw = PolyMesh::default();
    let mut vids = Vec::with_capacity(raw_positions.len());
    for pos in raw_positions {
        let p32 = pos.map(|x| x as f32);
        if p32.iter().any(|x| !x.is_finite()) {
            return Err(invalid("vertex coordinate overflows f32"));
        }
        vids.push(add_vertex(&mut raw, p32)?);
    }

    for rf in raw_faces {
        let fid = FaceId(alloc(&mut raw)?);
        let vertices = rf.vertices.into_iter().map(|i| vids[i]).collect();
        raw.faces.insert(
            fid,
            PolyFace {
                quad_diagonal: None,
                shading: FaceShading::Flat,
                vertices,
                corner_uvs: rf.corner_uvs,
                material: rf.material,
                hole_starts: Vec::new(),
                hole_names: Vec::new(),
            },
        );
    }

    repair_mesh(&raw, &options.repair_options())
}

fn resolve_obj_index(
    token: &str,
    count: usize,
    line: usize,
    domain: &str,
) -> Result<usize, ModelError> {
    let idx = token
        .parse::<i64>()
        .map_err(|_| invalid(format!("OBJ line {line}: invalid {domain} index {token:?}")))?;
    let resolved = if idx > 0 {
        idx - 1
    } else if idx < 0 {
        (count as i64) + idx
    } else {
        -1
    };
    if resolved < 0 || (resolved as usize) >= count {
        return Err(invalid(format!(
            "OBJ line {line}: {domain} index {idx} out of range (0..{count})"
        )));
    }
    Ok(resolved as usize)
}

fn parse_finite_f64(token: &str, ctx: &str) -> Result<f64, ModelError> {
    let val = token
        .parse::<f64>()
        .map_err(|_| invalid(format!("{ctx}: invalid number {token:?}")))?;
    if !val.is_finite() {
        return Err(invalid(format!("{ctx}: nonfinite number {token:?}")));
    }
    Ok(val)
}

pub fn import_obj(text: &str, options: &ImportOptions) -> Result<ImportReport, ModelError> {
    validate_import_options(options)?;

    let mut raw_positions: Vec<[f64; 3]> = Vec::new();
    let mut raw_uvs: Vec<[f32; 2]> = Vec::new();
    let mut raw_faces: Vec<RawFace> = Vec::new();

    let mut materials: BTreeMap<u32, Material> = BTreeMap::new();
    let mut material_names: BTreeMap<String, u32> = BTreeMap::new();
    let mut next_material_id: u32 = 0;
    let mut current_material: Option<u32> = None;
    let mut used_default_material = false;

    for (line_idx, raw_line) in text.lines().enumerate() {
        let line_no = line_idx + 1;
        let line = raw_line
            .trim_start_matches('\u{feff}')
            .split('#')
            .next()
            .unwrap_or("")
            .trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(keyword) = parts.next() else {
            continue;
        };
        match keyword {
            "v" => {
                let coords: Vec<&str> = parts.collect();
                if coords.len() < 3 {
                    return Err(invalid(format!(
                        "OBJ line {line_no}: vertex requires at least 3 coordinates"
                    )));
                }
                let ctx = format!("OBJ line {line_no}");
                let x = parse_finite_f64(coords[0], &ctx)?;
                let y = parse_finite_f64(coords[1], &ctx)?;
                let z = parse_finite_f64(coords[2], &ctx)?;
                raw_positions.push([x, y, z]);
            }
            "vt" => {
                let coords: Vec<&str> = parts.collect();
                if coords.is_empty() {
                    return Err(invalid(format!(
                        "OBJ line {line_no}: texture coordinate requires at least 1 component"
                    )));
                }
                let ctx = format!("OBJ line {line_no}");
                let u = parse_finite_f64(coords[0], &ctx)? as f32;
                let v = if coords.len() >= 2 {
                    parse_finite_f64(coords[1], &ctx)? as f32
                } else {
                    0.0
                };
                if !u.is_finite() || !v.is_finite() {
                    return Err(invalid(format!("OBJ line {line_no}: UV overflows f32")));
                }
                raw_uvs.push([u, v]);
            }
            "usemtl" => {
                let name = line.strip_prefix("usemtl").unwrap_or("").trim();
                if !name.is_empty() {
                    if let Some(&existing_id) = material_names.get(name) {
                        current_material = Some(existing_id);
                    } else {
                        let slot = next_material_id;
                        next_material_id = next_material_id
                            .checked_add(1)
                            .ok_or_else(|| unsupported("OBJ material count exceeds u32"))?;
                        material_names.insert(name.to_string(), slot);
                        materials.insert(
                            slot,
                            Material {
                                name: Some(name.to_string()),
                                ..Default::default()
                            },
                        );
                        current_material = Some(slot);
                    }
                }
            }
            "f" => {
                let tokens: Vec<&str> = parts.collect();
                if tokens.len() < 3 {
                    return Err(invalid(format!(
                        "OBJ line {line_no}: face requires at least 3 vertices"
                    )));
                }
                let mat_id = match current_material {
                    Some(id) => id,
                    None => {
                        if !used_default_material {
                            used_default_material = true;
                            if next_material_id == 0 {
                                next_material_id = 1;
                            }
                            materials.entry(0).or_default();
                        }
                        0
                    }
                };
                let mut verts = Vec::with_capacity(tokens.len());
                let mut uvs = Vec::with_capacity(tokens.len());
                for token in tokens {
                    let mut segs = token.split('/');
                    let v_tok = segs.next().unwrap_or("");
                    let vt_tok = segs.next().unwrap_or("");
                    let vi = resolve_obj_index(v_tok, raw_positions.len(), line_no, "vertex")?;
                    let uv = if vt_tok.is_empty() {
                        [0.0, 0.0]
                    } else {
                        let ti = resolve_obj_index(vt_tok, raw_uvs.len(), line_no, "texcoord")?;
                        raw_uvs[ti]
                    };
                    verts.push(vi);
                    uvs.push(uv);
                }
                raw_faces.push(RawFace {
                    vertices: verts,
                    corner_uvs: uvs,
                    material: mat_id,
                });
            }
            _ => {}
        }
    }

    let source_vertices = raw_positions.len();
    let source_faces = raw_faces.len();
    let report = build_and_repair_raw_mesh(raw_positions, raw_faces, options)?;

    Ok(ImportReport {
        format: "obj".into(),
        mesh: report.mesh,
        materials,
        material_names,
        source_vertices,
        source_faces,
        stats: report.stats,
    })
}

fn is_binary_stl(bytes: &[u8]) -> Option<usize> {
    if bytes.len() < 84 {
        return None;
    }
    let count = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
    let expected = count.checked_mul(50)?.checked_add(84)?;
    if bytes.len() == expected {
        Some(count)
    } else {
        None
    }
}

pub fn import_stl(bytes: &[u8], options: &ImportOptions) -> Result<ImportReport, ModelError> {
    validate_import_options(options)?;

    let mut raw_positions: Vec<[f64; 3]> = Vec::new();
    let mut raw_faces: Vec<RawFace> = Vec::new();
    let format: String;

    if let Some(tri_count) = is_binary_stl(bytes) {
        if tri_count == 0 {
            return Err(invalid("binary STL contains zero triangles"));
        }
        format = "stl_binary".into();
        raw_positions.reserve(tri_count * 3);
        raw_faces.reserve(tri_count);
        for (ti, record) in bytes[84..].as_chunks::<50>().0.iter().enumerate() {
            let words = record[..48].as_chunks::<4>().0;
            let base = raw_positions.len();
            for vertex_words in words[3..12].as_chunks::<3>().0 {
                let x = f32::from_le_bytes(vertex_words[0]);
                let y = f32::from_le_bytes(vertex_words[1]);
                let z = f32::from_le_bytes(vertex_words[2]);
                if !x.is_finite() || !y.is_finite() || !z.is_finite() {
                    return Err(invalid(format!(
                        "binary STL triangle {ti} contains nonfinite vertex coordinate"
                    )));
                }
                raw_positions.push([f64::from(x), f64::from(y), f64::from(z)]);
            }
            raw_faces.push(RawFace {
                vertices: vec![base, base + 1, base + 2],
                corner_uvs: vec![[0.0, 0.0]; 3],
                material: 0,
            });
        }
    } else {
        let text = std::str::from_utf8(bytes).map_err(|_| {
            invalid("STL input is neither valid binary STL nor valid UTF-8 ASCII STL")
        })?;
        format = "stl_ascii".into();
        let mut loop_verts: Vec<usize> = Vec::new();
        let mut in_loop = false;
        for (line_idx, raw_line) in text.lines().enumerate() {
            let line_no = line_idx + 1;
            let trimmed = raw_line.trim_start_matches('\u{feff}').trim();
            if trimmed.is_empty() {
                continue;
            }
            let mut parts = trimmed.split_whitespace();
            let Some(first) = parts.next() else {
                continue;
            };
            if first.eq_ignore_ascii_case("outer")
                && parts
                    .next()
                    .is_some_and(|second| second.eq_ignore_ascii_case("loop"))
            {
                loop_verts.clear();
                in_loop = true;
            } else if first.eq_ignore_ascii_case("vertex") {
                let coords: Vec<&str> = parts.collect();
                if coords.len() < 3 {
                    return Err(invalid(format!(
                        "ASCII STL line {line_no}: vertex requires 3 coordinates"
                    )));
                }
                let ctx = format!("ASCII STL line {line_no}");
                let x = parse_finite_f64(coords[0], &ctx)?;
                let y = parse_finite_f64(coords[1], &ctx)?;
                let z = parse_finite_f64(coords[2], &ctx)?;
                let idx = raw_positions.len();
                raw_positions.push([x, y, z]);
                loop_verts.push(idx);
                if !in_loop && loop_verts.len() == 3 {
                    raw_faces.push(RawFace {
                        vertices: std::mem::take(&mut loop_verts),
                        corner_uvs: vec![[0.0, 0.0]; 3],
                        material: 0,
                    });
                }
            } else if first.eq_ignore_ascii_case("endloop") {
                if loop_verts.len() != 3 {
                    return Err(invalid(format!(
                        "ASCII STL line {line_no}: expected 3 vertices in facet loop, found {}",
                        loop_verts.len()
                    )));
                }
                raw_faces.push(RawFace {
                    vertices: std::mem::take(&mut loop_verts),
                    corner_uvs: vec![[0.0, 0.0]; 3],
                    material: 0,
                });
                in_loop = false;
            }
        }
        if raw_faces.is_empty() {
            return Err(invalid("ASCII STL contains no facets"));
        }
    }

    let source_vertices = raw_positions.len();
    let source_faces = raw_faces.len();
    let report = build_and_repair_raw_mesh(raw_positions, raw_faces, options)?;

    Ok(ImportReport {
        format,
        mesh: report.mesh,
        materials: BTreeMap::new(),
        material_names: BTreeMap::new(),
        source_vertices,
        source_faces,
        stats: report.stats,
    })
}

/// Converts glTF 2.0 Y-up coordinates `[x, y, z]` into Mold Z-up `[x, -z, y]`
/// (`Rx(+90 deg)`), the exact inverse of the `-90 deg` X-axis root rotation
/// written by `game::export::glb` and `game::export::glb_bundle`.
fn mat4_gltf_y_up_to_mold_z_up() -> Mat4 {
    [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, -1.0, 0.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

fn mat4_mul(a: Mat4, b: Mat4) -> Mat4 {
    std::array::from_fn(|col| {
        std::array::from_fn(|row| {
            a[0][row] * b[col][0]
                + a[1][row] * b[col][1]
                + a[2][row] * b[col][2]
                + a[3][row] * b[col][3]
        })
    })
}

fn mat4_transform_point(m: Mat4, p: [f64; 3]) -> [f64; 3] {
    [
        m[0][0] * p[0] + m[1][0] * p[1] + m[2][0] * p[2] + m[3][0],
        m[0][1] * p[0] + m[1][1] * p[1] + m[2][1] * p[2] + m[3][1],
        m[0][2] * p[0] + m[1][2] * p[1] + m[2][2] * p[2] + m[3][2],
    ]
}

fn mat4_det3(m: Mat4) -> f64 {
    m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
        - m[1][0] * (m[0][1] * m[2][2] - m[0][2] * m[2][1])
        + m[2][0] * (m[0][1] * m[1][2] - m[0][2] * m[1][1])
}

fn json_f64_array<const N: usize>(value: &Value) -> Result<[f64; N], ModelError> {
    let arr = value
        .as_array()
        .ok_or_else(|| invalid("expected JSON array in glTF"))?;
    if arr.len() != N {
        return Err(invalid(format!(
            "expected glTF array of length {N}, found {}",
            arr.len()
        )));
    }
    let mut out = [0.0_f64; N];
    for (slot, item) in out.iter_mut().zip(arr) {
        let v = item
            .as_f64()
            .ok_or_else(|| invalid("expected finite number in glTF array"))?;
        if !v.is_finite() {
            return Err(invalid("nonfinite number in glTF array"));
        }
        *slot = v;
    }
    Ok(out)
}

fn parse_gltf_node_matrix(node: &Value) -> Result<Mat4, ModelError> {
    if let Some(mat_val) = node.get("matrix") {
        let vals = json_f64_array::<16>(mat_val)?;
        let mut m = [[0.0_f64; 4]; 4];
        for (col, chunk) in vals.as_chunks::<4>().0.iter().enumerate() {
            m[col] = *chunk;
        }
        return Ok(m);
    }

    let t = match node.get("translation") {
        Some(v) => json_f64_array::<3>(v)?,
        None => [0.0, 0.0, 0.0],
    };
    let s = match node.get("scale") {
        Some(v) => json_f64_array::<3>(v)?,
        None => [1.0, 1.0, 1.0],
    };
    let mut q = match node.get("rotation") {
        Some(v) => json_f64_array::<4>(v)?,
        None => [0.0, 0.0, 0.0, 1.0],
    };
    let q_len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if q_len.is_finite() && q_len > 1e-18 {
        q = q.map(|c| c / q_len);
    } else {
        q = [0.0, 0.0, 0.0, 1.0];
    }
    let [x, y, z, w] = q;
    let r00 = 1.0 - 2.0 * (y * y + z * z);
    let r10 = 2.0 * (x * y + z * w);
    let r20 = 2.0 * (x * z - y * w);

    let r01 = 2.0 * (x * y - z * w);
    let r11 = 1.0 - 2.0 * (x * x + z * z);
    let r21 = 2.0 * (y * z + x * w);

    let r02 = 2.0 * (x * z + y * w);
    let r12 = 2.0 * (y * z - x * w);
    let r22 = 1.0 - 2.0 * (x * x + y * y);

    Ok([
        [r00 * s[0], r10 * s[0], r20 * s[0], 0.0],
        [r01 * s[1], r11 * s[1], r21 * s[1], 0.0],
        [r02 * s[2], r12 * s[2], r22 * s[2], 0.0],
        [t[0], t[1], t[2], 1.0],
    ])
}

fn lod_level_from_name(name: &str) -> Option<u32> {
    let suffix = name
        .strip_prefix("LOD")
        .or_else(|| name.rsplit_once("_LOD").map(|(_, rest)| rest))?;
    if !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit()) {
        suffix.parse::<u32>().ok()
    } else {
        None
    }
}

fn is_auxiliary_node(node: &Value, has_lod0: bool) -> bool {
    let name = node.get("name").and_then(Value::as_str).unwrap_or("");
    if name.starts_with("UCX_") || name.starts_with("UBX_") || name.starts_with("UCP_") {
        return true;
    }
    if node
        .get("extras")
        .and_then(|e| e.get("mold_role"))
        .and_then(Value::as_str)
        == Some("collider")
    {
        return true;
    }
    if has_lod0 && lod_level_from_name(name).is_some_and(|level| level > 0) {
        return true;
    }
    false
}

type ParsedMaterialSet = (BTreeMap<u32, Material>, BTreeMap<String, u32>);

fn parse_gltf_materials(doc: &Value) -> Result<ParsedMaterialSet, ModelError> {
    let mut materials = BTreeMap::new();
    let mut material_names = BTreeMap::new();
    let Some(mat_array) = doc.get("materials").and_then(Value::as_array) else {
        return Ok((materials, material_names));
    };

    for (idx, item) in mat_array.iter().enumerate() {
        let slot = u32::try_from(idx).map_err(|_| unsupported("GLB material count exceeds u32"))?;
        let mut mat = Material::default();
        if let Some(name) = item.get("name").and_then(Value::as_str)
            && !name.is_empty()
        {
            mat.name = Some(name.to_string());
            material_names.entry(name.to_string()).or_insert(slot);
        }
        if let Some(pbr) = item.get("pbrMetallicRoughness") {
            if let Some(bc) = pbr.get("baseColorFactor") {
                let v = json_f64_array::<4>(bc)?;
                mat.base_color = v.map(|c| c as f32);
            }
            if let Some(m) = pbr.get("metallicFactor").and_then(Value::as_f64)
                && m.is_finite()
            {
                mat.metallic = m as f32;
            }
            if let Some(r) = pbr.get("roughnessFactor").and_then(Value::as_f64)
                && r.is_finite()
            {
                mat.roughness = r as f32;
            }
        }
        if let Some(ef) = item.get("emissiveFactor") {
            let v = json_f64_array::<3>(ef)?;
            mat.emissive_factor = v.map(|c| c as f32);
        }
        if let Some(ds) = item.get("doubleSided").and_then(Value::as_bool) {
            mat.double_sided = ds;
        }
        if let Some(mode) = item.get("alphaMode").and_then(Value::as_str) {
            mat.alpha_mode = match mode {
                "OPAQUE" => Some(AlphaMode::Opaque),
                "MASK" => Some(AlphaMode::Mask),
                "BLEND" => Some(AlphaMode::Blend),
                _ => None,
            };
        }
        if let Some(cutoff) = item.get("alphaCutoff").and_then(Value::as_f64)
            && cutoff.is_finite()
        {
            mat.alpha_cutoff = cutoff as f32;
        }
        if let Some(scale) = item
            .get("normalTexture")
            .and_then(|nt| nt.get("scale"))
            .and_then(Value::as_f64)
            && scale.is_finite()
        {
            mat.normal_scale = Some(scale as f32);
        }
        if let Some(strength) = item
            .get("occlusionTexture")
            .and_then(|ot| ot.get("strength"))
            .and_then(Value::as_f64)
            && strength.is_finite()
        {
            mat.occlusion_strength = Some(strength as f32);
        }
        materials.insert(slot, mat);
    }

    Ok((materials, material_names))
}

struct GlbAccessorSlice<'a> {
    bytes: &'a [u8],
    count: usize,
    stride: usize,
    component_type: u64,
    kind: &'a str,
}

fn glb_accessor_slice<'a>(
    doc: &'a Value,
    bin: &'a [u8],
    accessor_index: usize,
    element_size: usize,
) -> Result<GlbAccessorSlice<'a>, ModelError> {
    let accessors = doc
        .get("accessors")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("GLB missing accessors array"))?;
    let acc = accessors
        .get(accessor_index)
        .ok_or_else(|| invalid(format!("GLB accessor index {accessor_index} out of range")))?;
    let view_index = acc
        .get("bufferView")
        .and_then(Value::as_u64)
        .ok_or_else(|| unsupported("GLB accessor without bufferView is unsupported"))?
        as usize;
    let count = acc
        .get("count")
        .and_then(Value::as_u64)
        .ok_or_else(|| invalid("GLB accessor missing count"))? as usize;
    let component_type = acc
        .get("componentType")
        .and_then(Value::as_u64)
        .ok_or_else(|| invalid("GLB accessor missing componentType"))?;
    let kind = acc
        .get("type")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("GLB accessor missing type"))?;
    let acc_offset = acc.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize;

    let views = doc
        .get("bufferViews")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("GLB missing bufferViews array"))?;
    let view = views
        .get(view_index)
        .ok_or_else(|| invalid(format!("GLB bufferView index {view_index} out of range")))?;
    let view_offset = view.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize;
    let view_length =
        view.get("byteLength")
            .and_then(Value::as_u64)
            .ok_or_else(|| invalid("GLB bufferView missing byteLength"))? as usize;
    let stride = view
        .get("byteStride")
        .and_then(Value::as_u64)
        .map(|s| s as usize)
        .unwrap_or(element_size);
    if stride < element_size {
        return Err(invalid(
            "GLB bufferView byteStride smaller than element size",
        ));
    }

    let view_end = view_offset
        .checked_add(view_length)
        .ok_or_else(|| invalid("GLB bufferView range overflow"))?;
    if view_end > bin.len() {
        return Err(invalid("GLB bufferView exceeds BIN chunk length"));
    }
    let start = view_offset
        .checked_add(acc_offset)
        .ok_or_else(|| invalid("GLB accessor byteOffset overflow"))?;
    let required = if count == 0 {
        0
    } else {
        (count - 1)
            .checked_mul(stride)
            .and_then(|n| n.checked_add(element_size))
            .ok_or_else(|| invalid("GLB accessor byte span overflow"))?
    };
    let end = start
        .checked_add(required)
        .ok_or_else(|| invalid("GLB accessor end offset overflow"))?;
    if end > view_end {
        return Err(invalid("GLB accessor exceeds bufferView bounds"));
    }

    Ok(GlbAccessorSlice {
        bytes: &bin[start..end],
        count,
        stride,
        component_type,
        kind,
    })
}

fn read_glb_vec3_f32(
    doc: &Value,
    bin: &[u8],
    accessor_index: usize,
) -> Result<Vec<[f32; 3]>, ModelError> {
    let slice = glb_accessor_slice(doc, bin, accessor_index, 12)?;
    if slice.component_type != 5126 || slice.kind != "VEC3" {
        return Err(unsupported(
            "GLB POSITION accessor must be VEC3 with f32 componentType 5126",
        ));
    }
    let mut out = Vec::with_capacity(slice.count);
    for i in 0..slice.count {
        let base = i * slice.stride;
        let words = slice.bytes[base..base + 12].as_chunks::<4>().0;
        let p = [
            f32::from_le_bytes(words[0]),
            f32::from_le_bytes(words[1]),
            f32::from_le_bytes(words[2]),
        ];
        if p.iter().any(|c| !c.is_finite()) {
            return Err(invalid("GLB POSITION contains nonfinite coordinate"));
        }
        out.push(p);
    }
    Ok(out)
}

fn read_glb_vec2_f32(
    doc: &Value,
    bin: &[u8],
    accessor_index: usize,
) -> Result<Vec<[f32; 2]>, ModelError> {
    let slice = glb_accessor_slice(doc, bin, accessor_index, 8)?;
    if slice.component_type != 5126 || slice.kind != "VEC2" {
        return Err(unsupported(
            "GLB TEXCOORD_0 accessor must be VEC2 with f32 componentType 5126",
        ));
    }
    let mut out = Vec::with_capacity(slice.count);
    for i in 0..slice.count {
        let base = i * slice.stride;
        let words = slice.bytes[base..base + 8].as_chunks::<4>().0;
        let uv = [f32::from_le_bytes(words[0]), f32::from_le_bytes(words[1])];
        if uv.iter().any(|c| !c.is_finite()) {
            return Err(invalid("GLB TEXCOORD_0 contains nonfinite coordinate"));
        }
        out.push(uv);
    }
    Ok(out)
}

fn read_glb_indices(
    doc: &Value,
    bin: &[u8],
    accessor_index: usize,
) -> Result<Vec<usize>, ModelError> {
    let accessors = doc
        .get("accessors")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("GLB missing accessors array"))?;
    let acc = accessors
        .get(accessor_index)
        .ok_or_else(|| invalid("GLB index accessor out of range"))?;
    let comp = acc
        .get("componentType")
        .and_then(Value::as_u64)
        .ok_or_else(|| invalid("GLB index accessor missing componentType"))?;
    let elem_size = match comp {
        5121 => 1usize,
        5123 => 2usize,
        5125 => 4usize,
        _ => {
            return Err(unsupported(format!(
                "GLB index componentType {comp} is unsupported"
            )));
        }
    };
    let slice = glb_accessor_slice(doc, bin, accessor_index, elem_size)?;
    if slice.kind != "SCALAR" {
        return Err(unsupported("GLB index accessor must have type SCALAR"));
    }
    let mut out = Vec::with_capacity(slice.count);
    for i in 0..slice.count {
        let base = i * slice.stride;
        let idx = match comp {
            5121 => usize::from(slice.bytes[base]),
            5123 => usize::from(u16::from_le_bytes([
                slice.bytes[base],
                slice.bytes[base + 1],
            ])),
            5125 => u32::from_le_bytes([
                slice.bytes[base],
                slice.bytes[base + 1],
                slice.bytes[base + 2],
                slice.bytes[base + 3],
            ]) as usize,
            _ => unreachable!(),
        };
        out.push(idx);
    }
    Ok(out)
}

struct GlbExtractContext<'a> {
    doc: &'a Value,
    bin: &'a [u8],
    nodes: &'a [Value],
    meshes: &'a [Value],
    include_auxiliary_nodes: bool,
    has_lod0: bool,
    raw_positions: Vec<[f64; 3]>,
    raw_faces: Vec<RawFace>,
}

impl GlbExtractContext<'_> {
    fn visit_node(
        &mut self,
        node_index: usize,
        parent_matrix: Mat4,
        depth: usize,
    ) -> Result<(), ModelError> {
        if depth > 64 {
            return Err(invalid("GLB node hierarchy exceeds maximum depth 64"));
        }
        let node = self
            .nodes
            .get(node_index)
            .ok_or_else(|| invalid(format!("GLB node index {node_index} out of range")))?;
        if !self.include_auxiliary_nodes && is_auxiliary_node(node, self.has_lod0) {
            return Ok(());
        }
        let local = parse_gltf_node_matrix(node)?;
        let world = mat4_mul(parent_matrix, local);
        if let Some(mesh_idx) = node.get("mesh").and_then(Value::as_u64) {
            self.extract_mesh(mesh_idx as usize, world)?;
        }
        if let Some(children) = node.get("children").and_then(Value::as_array) {
            for child in children {
                let child_idx = child
                    .as_u64()
                    .ok_or_else(|| invalid("GLB node child index must be unsigned integer"))?
                    as usize;
                self.visit_node(child_idx, world, depth + 1)?;
            }
        }
        Ok(())
    }

    fn extract_mesh(&mut self, mesh_index: usize, world: Mat4) -> Result<(), ModelError> {
        let mesh = self
            .meshes
            .get(mesh_index)
            .ok_or_else(|| invalid(format!("GLB mesh index {mesh_index} out of range")))?;
        let Some(primitives) = mesh.get("primitives").and_then(Value::as_array) else {
            return Ok(());
        };
        let det = mat4_det3(world);
        let flip_winding = det < 0.0;

        for prim in primitives {
            let mode = prim.get("mode").and_then(Value::as_u64).unwrap_or(4);
            if mode != 4 {
                continue;
            }
            let attrs = prim
                .get("attributes")
                .ok_or_else(|| invalid("GLB primitive missing attributes"))?;
            let pos_acc = attrs
                .get("POSITION")
                .and_then(Value::as_u64)
                .ok_or_else(|| invalid("GLB primitive missing POSITION attribute"))?
                as usize;
            let positions = read_glb_vec3_f32(self.doc, self.bin, pos_acc)?;
            let uvs = match attrs.get("TEXCOORD_0").and_then(Value::as_u64) {
                Some(uv_acc) => {
                    let parsed = read_glb_vec2_f32(self.doc, self.bin, uv_acc as usize)?;
                    if parsed.len() == positions.len() {
                        Some(parsed)
                    } else {
                        None
                    }
                }
                None => None,
            };
            let indices = match prim.get("indices").and_then(Value::as_u64) {
                Some(idx_acc) => read_glb_indices(self.doc, self.bin, idx_acc as usize)?,
                None => (0..positions.len()).collect(),
            };
            let material = prim
                .get("material")
                .and_then(Value::as_u64)
                .map(|m| u32::try_from(m).unwrap_or(0))
                .unwrap_or(0);

            let base_vertex = self.raw_positions.len();
            self.raw_positions.reserve(positions.len());
            for p in &positions {
                let transformed = mat4_transform_point(world, p.map(f64::from));
                if transformed.iter().any(|c| !c.is_finite()) {
                    return Err(invalid("GLB transformed vertex coordinate is nonfinite"));
                }
                self.raw_positions.push(transformed);
            }

            for tri in indices.as_chunks::<3>().0 {
                let [i0, i1, i2] = *tri;
                if i0 >= positions.len() || i1 >= positions.len() || i2 >= positions.len() {
                    return Err(invalid("GLB triangle index out of range"));
                }
                let ordered = if flip_winding {
                    [i0, i2, i1]
                } else {
                    [i0, i1, i2]
                };
                let corner_uvs = match &uvs {
                    Some(uv_buf) => {
                        vec![uv_buf[ordered[0]], uv_buf[ordered[1]], uv_buf[ordered[2]]]
                    }
                    None => vec![[0.0, 0.0]; 3],
                };
                self.raw_faces.push(RawFace {
                    vertices: vec![
                        base_vertex + ordered[0],
                        base_vertex + ordered[1],
                        base_vertex + ordered[2],
                    ],
                    corner_uvs,
                    material,
                });
            }
        }
        Ok(())
    }
}

pub fn import_glb(bytes: &[u8], options: &ImportOptions) -> Result<ImportReport, ModelError> {
    validate_import_options(options)?;

    if bytes.len() < 12 {
        return Err(invalid("GLB file shorter than 12-byte header"));
    }
    if &bytes[0..4] != b"glTF" {
        return Err(invalid("GLB magic header mismatch (expected \"glTF\")"));
    }
    let version = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    if version != 2 {
        return Err(unsupported(format!(
            "unsupported glTF version {version} (expected 2)"
        )));
    }
    let total_len = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
    if total_len < 12 || total_len > bytes.len() {
        return Err(invalid("GLB header length out of bounds"));
    }

    let mut json_chunk: Option<&[u8]> = None;
    let mut bin_chunk: Option<&[u8]> = None;
    let mut offset = 12usize;
    while offset + 8 <= total_len {
        let chunk_len = u32::from_le_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ]) as usize;
        let chunk_type = u32::from_le_bytes([
            bytes[offset + 4],
            bytes[offset + 5],
            bytes[offset + 6],
            bytes[offset + 7],
        ]);
        let data_start = offset + 8;
        let data_end = data_start
            .checked_add(chunk_len)
            .ok_or_else(|| invalid("GLB chunk length overflow"))?;
        if data_end > total_len {
            return Err(invalid("GLB chunk exceeds container total length"));
        }
        let chunk_data = &bytes[data_start..data_end];
        match chunk_type {
            0x4E4F_534A => {
                json_chunk.get_or_insert(chunk_data);
            }
            0x004E_4942 => {
                bin_chunk.get_or_insert(chunk_data);
            }
            _ => {}
        }
        offset = data_end;
    }

    let json_bytes = json_chunk.ok_or_else(|| invalid("GLB missing JSON chunk"))?;
    let bin_bytes = bin_chunk.unwrap_or(&[]);
    let doc: Value = serde_json::from_slice(json_bytes)
        .map_err(|e| invalid(format!("GLB JSON chunk parse error: {e}")))?;

    let (materials, material_names) = parse_gltf_materials(&doc)?;
    let nodes = doc
        .get("nodes")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let meshes = doc
        .get("meshes")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let has_lod0 = nodes.iter().any(|n| {
        n.get("name")
            .and_then(Value::as_str)
            .and_then(lod_level_from_name)
            == Some(0)
    });

    let root_nodes: Vec<usize> = if let Some(scenes) = doc.get("scenes").and_then(Value::as_array)
        && !scenes.is_empty()
    {
        let scene_idx = doc.get("scene").and_then(Value::as_u64).unwrap_or(0) as usize;
        let scene = scenes
            .get(scene_idx)
            .ok_or_else(|| invalid(format!("GLB scene index {scene_idx} out of range")))?;
        scene
            .get("nodes")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_u64)
                    .map(|idx| idx as usize)
                    .collect()
            })
            .unwrap_or_default()
    } else {
        let mut child_set = BTreeSet::new();
        for node in nodes {
            if let Some(children) = node.get("children").and_then(Value::as_array) {
                child_set.extend(
                    children
                        .iter()
                        .filter_map(Value::as_u64)
                        .map(|ci| ci as usize),
                );
            }
        }
        (0..nodes.len())
            .filter(|i| !child_set.contains(i))
            .collect()
    };

    let mut ctx = GlbExtractContext {
        doc: &doc,
        bin: bin_bytes,
        nodes,
        meshes,
        include_auxiliary_nodes: options.include_auxiliary_nodes,
        has_lod0,
        raw_positions: Vec::new(),
        raw_faces: Vec::new(),
    };
    for root in root_nodes {
        ctx.visit_node(root, mat4_gltf_y_up_to_mold_z_up(), 0)?;
    }

    let source_vertices = ctx.raw_positions.len();
    let source_faces = ctx.raw_faces.len();
    let report = build_and_repair_raw_mesh(ctx.raw_positions, ctx.raw_faces, options)?;

    Ok(ImportReport {
        format: "glb".into(),
        mesh: report.mesh,
        materials,
        material_names,
        source_vertices,
        source_faces,
        stats: report.stats,
    })
}

const THREEMF_ZIP_LOCAL_HEADER_SIG: u32 = 0x0403_4B50;
const THREEMF_ZIP_CENTRAL_DIR_SIG: u32 = 0x0201_4B50;
const THREEMF_ZIP_EOCD_SIG: u32 = 0x0605_4B50;
const THREEMF_ZIP_METHOD_STORED: u16 = 0;
const THREEMF_ZIP_METHOD_DEFLATE: u16 = 8;
const THREEMF_ZIP_FLAG_ENCRYPTED: u16 = 0x0001;
const THREEMF_ZIP_FLAG_DATA_DESCRIPTOR: u16 = 0x0008;
const THREEMF_MAX_UNCOMPRESSED_BYTES: usize = 64 * 1024 * 1024;
const THREEMF_MAX_COMPONENT_DEPTH: usize = 64;

const DEFLATE_MAX_BITS: usize = 15;
const DEFLATE_CODE_LENGTH_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];
const DEFLATE_LENGTH_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const DEFLATE_LENGTH_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DEFLATE_DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DEFLATE_DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

const MAT4_IDENTITY: Mat4 = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

const CRC32_IEEE_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0u32;
    while i < 256 {
        let mut crc = i;
        let mut bit = 0;
        while bit < 8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
            bit += 1;
        }
        table[i as usize] = crc;
        i += 1;
    }
    table
};

fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        let idx = ((crc ^ u32::from(byte)) & 0xFF) as usize;
        crc = (crc >> 8) ^ CRC32_IEEE_TABLE[idx];
    }
    !crc
}

fn read_zip_u16_le(bytes: &[u8], offset: usize) -> Result<u16, ModelError> {
    let end = offset
        .checked_add(2)
        .ok_or_else(|| invalid("3MF ZIP offset overflow"))?;
    let slice = bytes
        .get(offset..end)
        .ok_or_else(|| invalid("unexpected end of 3MF ZIP archive"))?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_zip_u32_le(bytes: &[u8], offset: usize) -> Result<u32, ModelError> {
    let end = offset
        .checked_add(4)
        .ok_or_else(|| invalid("3MF ZIP offset overflow"))?;
    let slice = bytes
        .get(offset..end)
        .ok_or_else(|| invalid("unexpected end of 3MF ZIP archive"))?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

struct DeflateBitReader<'a> {
    src: &'a [u8],
    byte_pos: usize,
    bit_buf: u32,
    bit_count: u8,
}

impl<'a> DeflateBitReader<'a> {
    fn new(src: &'a [u8]) -> Self {
        Self {
            src,
            byte_pos: 0,
            bit_buf: 0,
            bit_count: 0,
        }
    }

    fn read_bit(&mut self) -> Result<u8, ModelError> {
        if self.bit_count == 0 {
            let byte = *self
                .src
                .get(self.byte_pos)
                .ok_or_else(|| invalid("unexpected end of DEFLATE bitstream"))?;
            self.byte_pos += 1;
            self.bit_buf = u32::from(byte);
            self.bit_count = 8;
        }
        let bit = (self.bit_buf & 1) as u8;
        self.bit_buf >>= 1;
        self.bit_count -= 1;
        Ok(bit)
    }

    fn read_bits(&mut self, count: u8) -> Result<u16, ModelError> {
        debug_assert!(count <= 16);
        if count == 0 {
            return Ok(0);
        }
        while self.bit_count < count {
            let byte = *self
                .src
                .get(self.byte_pos)
                .ok_or_else(|| invalid("unexpected end of DEFLATE bitstream"))?;
            self.byte_pos += 1;
            self.bit_buf |= u32::from(byte) << u32::from(self.bit_count);
            self.bit_count += 8;
        }
        let mask = (1u32 << u32::from(count)) - 1;
        let value = (self.bit_buf & mask) as u16;
        self.bit_buf >>= u32::from(count);
        self.bit_count -= count;
        Ok(value)
    }

    fn align_byte(&mut self) {
        self.bit_buf = 0;
        self.bit_count = 0;
    }

    fn read_aligned_u16(&mut self) -> Result<u16, ModelError> {
        let bytes = self.read_aligned_bytes(2)?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    fn read_aligned_bytes(&mut self, len: usize) -> Result<&'a [u8], ModelError> {
        debug_assert_eq!(self.bit_count, 0);
        let end = self
            .byte_pos
            .checked_add(len)
            .ok_or_else(|| invalid("DEFLATE stream offset overflow"))?;
        let slice = self
            .src
            .get(self.byte_pos..end)
            .ok_or_else(|| invalid("truncated DEFLATE stored block"))?;
        self.byte_pos = end;
        Ok(slice)
    }
}

struct HuffmanTable {
    counts: [u16; DEFLATE_MAX_BITS + 1],
    symbols: Vec<u16>,
}

impl HuffmanTable {
    fn from_lengths(lengths: &[u8]) -> Result<Self, ModelError> {
        let mut counts = [0u16; DEFLATE_MAX_BITS + 1];
        let mut total_symbols = 0usize;
        for &len in lengths {
            let len_usize = usize::from(len);
            if len_usize > DEFLATE_MAX_BITS {
                return Err(invalid("DEFLATE Huffman code length exceeds 15 bits"));
            }
            if len_usize > 0 {
                counts[len_usize] = counts[len_usize]
                    .checked_add(1)
                    .ok_or_else(|| invalid("DEFLATE Huffman symbol count overflow"))?;
                total_symbols += 1;
            }
        }
        if total_symbols == 0 {
            return Err(invalid("DEFLATE Huffman tree has no symbols"));
        }

        let mut left = 1i32;
        for &count in &counts[1..] {
            left = (left << 1) - i32::from(count);
            if left < 0 {
                return Err(invalid("DEFLATE Huffman tree is oversubscribed"));
            }
        }
        if left > 0 && total_symbols > 1 {
            return Err(invalid("DEFLATE Huffman tree is incomplete"));
        }

        let mut offsets = [0usize; DEFLATE_MAX_BITS + 1];
        let mut sum = 0usize;
        for (offset, &count) in offsets[1..].iter_mut().zip(&counts[1..]) {
            *offset = sum;
            sum += usize::from(count);
        }

        let mut symbols = vec![0u16; total_symbols];
        for (sym, &len) in lengths.iter().enumerate() {
            let len_usize = usize::from(len);
            if len_usize > 0 {
                let sym_u16 = u16::try_from(sym)
                    .map_err(|_| invalid("DEFLATE Huffman symbol index exceeds u16"))?;
                symbols[offsets[len_usize]] = sym_u16;
                offsets[len_usize] += 1;
            }
        }

        Ok(Self { counts, symbols })
    }

    fn decode(&self, reader: &mut DeflateBitReader<'_>) -> Result<u16, ModelError> {
        let mut code = 0i32;
        let mut first = 0i32;
        let mut index = 0usize;
        for &count_u16 in &self.counts[1..] {
            code |= i32::from(reader.read_bit()?);
            let count = i32::from(count_u16);
            if code - count < first {
                return Ok(self.symbols[index + (code - first) as usize]);
            }
            index += count as usize;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err(invalid("invalid DEFLATE Huffman code"))
    }
}

fn build_fixed_huffman_tables() -> Result<(HuffmanTable, HuffmanTable), ModelError> {
    let mut litlen_lengths = [0u8; 288];
    litlen_lengths[0..=143].fill(8);
    litlen_lengths[144..=255].fill(9);
    litlen_lengths[256..=279].fill(7);
    litlen_lengths[280..=287].fill(8);
    let dist_lengths = [5u8; 32];
    Ok((
        HuffmanTable::from_lengths(&litlen_lengths)?,
        HuffmanTable::from_lengths(&dist_lengths)?,
    ))
}

fn read_dynamic_huffman_tables(
    reader: &mut DeflateBitReader<'_>,
) -> Result<(HuffmanTable, Option<HuffmanTable>), ModelError> {
    let hlit = usize::from(reader.read_bits(5)?) + 257;
    let hdist = usize::from(reader.read_bits(5)?) + 1;
    let hclen = usize::from(reader.read_bits(4)?) + 4;
    if hlit > 286 {
        return Err(invalid("DEFLATE dynamic block HLIT exceeds 286"));
    }

    let mut cl_lengths = [0u8; 19];
    for &slot in &DEFLATE_CODE_LENGTH_ORDER[..hclen] {
        cl_lengths[slot] = reader.read_bits(3)? as u8;
    }
    let cl_table = HuffmanTable::from_lengths(&cl_lengths)?;

    let total_codes = hlit + hdist;
    let mut lengths = Vec::with_capacity(total_codes);
    while lengths.len() < total_codes {
        let sym = cl_table.decode(reader)?;
        match sym {
            0..=15 => lengths.push(sym as u8),
            16 => {
                let prev = *lengths.last().ok_or_else(|| {
                    invalid("DEFLATE repeat code 16 with no previous code length")
                })?;
                let repeat = usize::from(reader.read_bits(2)?) + 3;
                if lengths.len() + repeat > total_codes {
                    return Err(invalid(
                        "DEFLATE code length repeat 16 overflows header count",
                    ));
                }
                lengths.resize(lengths.len() + repeat, prev);
            }
            17 => {
                let repeat = usize::from(reader.read_bits(3)?) + 3;
                if lengths.len() + repeat > total_codes {
                    return Err(invalid(
                        "DEFLATE code length repeat 17 overflows header count",
                    ));
                }
                lengths.resize(lengths.len() + repeat, 0);
            }
            18 => {
                let repeat = usize::from(reader.read_bits(7)?) + 11;
                if lengths.len() + repeat > total_codes {
                    return Err(invalid(
                        "DEFLATE code length repeat 18 overflows header count",
                    ));
                }
                lengths.resize(lengths.len() + repeat, 0);
            }
            _ => return Err(invalid("invalid DEFLATE code length symbol")),
        }
    }

    let (litlen_lengths, dist_lengths) = lengths.split_at(hlit);
    if litlen_lengths[256] == 0 {
        return Err(invalid(
            "DEFLATE dynamic block missing end-of-block symbol 256",
        ));
    }
    let litlen_table = HuffmanTable::from_lengths(litlen_lengths)?;
    let dist_table = if dist_lengths.iter().all(|&len| len == 0) {
        None
    } else {
        Some(HuffmanTable::from_lengths(dist_lengths)?)
    };
    Ok((litlen_table, dist_table))
}

fn decode_huffman_block(
    reader: &mut DeflateBitReader<'_>,
    litlen_table: &HuffmanTable,
    dist_table: Option<&HuffmanTable>,
    out: &mut Vec<u8>,
    max_output: usize,
) -> Result<(), ModelError> {
    loop {
        let sym = litlen_table.decode(reader)?;
        match sym {
            0..=255 => {
                if out.len() >= max_output {
                    return Err(invalid(
                        "DEFLATE decompressed output exceeds maximum allowed size",
                    ));
                }
                out.push(sym as u8);
            }
            256 => break,
            257..=285 => {
                let len_idx = usize::from(sym - 257);
                let extra_len = usize::from(reader.read_bits(DEFLATE_LENGTH_EXTRA[len_idx])?);
                let length = usize::from(DEFLATE_LENGTH_BASE[len_idx]) + extra_len;

                let dist_sym = dist_table
                    .ok_or_else(|| {
                        invalid("DEFLATE back-reference encountered with empty distance table")
                    })?
                    .decode(reader)?;
                if dist_sym >= 30 {
                    return Err(invalid("invalid DEFLATE distance symbol"));
                }
                let dist_idx = usize::from(dist_sym);
                let extra_dist = usize::from(reader.read_bits(DEFLATE_DIST_EXTRA[dist_idx])?);
                let distance = usize::from(DEFLATE_DIST_BASE[dist_idx]) + extra_dist;

                if distance == 0 || distance > out.len() {
                    return Err(invalid(
                        "DEFLATE back-reference distance exceeds output window",
                    ));
                }
                if out
                    .len()
                    .checked_add(length)
                    .is_none_or(|next_len| next_len > max_output)
                {
                    return Err(invalid(
                        "DEFLATE decompressed output exceeds maximum allowed size",
                    ));
                }

                // Copy byte-by-byte to support overlapping LZ77 copies (`distance < length`).
                out.reserve(length);
                let start = out.len() - distance;
                for i in 0..length {
                    let byte = out[start + i];
                    out.push(byte);
                }
            }
            _ => {
                return Err(invalid("invalid DEFLATE literal/length symbol"));
            }
        }
    }
    Ok(())
}

fn inflate_raw(src: &[u8], max_output: usize) -> Result<Vec<u8>, ModelError> {
    let mut reader = DeflateBitReader::new(src);
    let mut out = Vec::new();
    let mut fixed_tables: Option<(HuffmanTable, HuffmanTable)> = None;

    loop {
        let bfinal = reader.read_bit()?;
        let btype = reader.read_bits(2)?;
        match btype {
            0 => {
                reader.align_byte();
                let len = usize::from(reader.read_aligned_u16()?);
                let nlen = usize::from(reader.read_aligned_u16()?);
                if (len ^ nlen) != 0xFFFF {
                    return Err(invalid("corrupt DEFLATE stored block length complement"));
                }
                if out
                    .len()
                    .checked_add(len)
                    .is_none_or(|next_len| next_len > max_output)
                {
                    return Err(invalid(
                        "DEFLATE decompressed output exceeds maximum allowed size",
                    ));
                }
                let literal = reader.read_aligned_bytes(len)?;
                out.extend_from_slice(literal);
            }
            1 => {
                if fixed_tables.is_none() {
                    fixed_tables = Some(build_fixed_huffman_tables()?);
                }
                if let Some((litlen, dist)) = &fixed_tables {
                    decode_huffman_block(&mut reader, litlen, Some(dist), &mut out, max_output)?;
                }
            }
            2 => {
                let (litlen, dist) = read_dynamic_huffman_tables(&mut reader)?;
                decode_huffman_block(&mut reader, &litlen, dist.as_ref(), &mut out, max_output)?;
            }
            _ => {
                return Err(invalid("reserved DEFLATE block type 3"));
            }
        }
        if bfinal != 0 {
            break;
        }
    }

    Ok(out)
}

struct ZipCdEntry<'a> {
    name_bytes: &'a [u8],
    method: u16,
    crc: u32,
    comp_size: usize,
    uncomp_size: usize,
    local_offset: usize,
}

fn extract_3mf_model_xml(bytes: &[u8]) -> Result<Cow<'_, str>, ModelError> {
    if bytes.len() < 22 {
        return Err(invalid("3MF ZIP archive shorter than EOCD record"));
    }
    let min_eocd = bytes.len().saturating_sub(22 + usize::from(u16::MAX));
    let mut eocd_pos = None;
    for pos in (min_eocd..=bytes.len() - 22).rev() {
        if read_zip_u32_le(bytes, pos)? == THREEMF_ZIP_EOCD_SIG {
            let comment_len = usize::from(read_zip_u16_le(bytes, pos + 20)?);
            if pos + 22 + comment_len == bytes.len() {
                eocd_pos = Some(pos);
                break;
            }
        }
    }
    let eocd_pos = eocd_pos.ok_or_else(|| invalid("3MF missing ZIP End of Central Directory"))?;

    let disk_num = read_zip_u16_le(bytes, eocd_pos + 4)?;
    let cd_disk = read_zip_u16_le(bytes, eocd_pos + 6)?;
    let entries_on_disk = read_zip_u16_le(bytes, eocd_pos + 8)?;
    let total_entries = read_zip_u16_le(bytes, eocd_pos + 10)?;
    let cd_size = read_zip_u32_le(bytes, eocd_pos + 12)? as usize;
    let cd_offset = read_zip_u32_le(bytes, eocd_pos + 16)? as usize;

    if disk_num != 0 || cd_disk != 0 || entries_on_disk != total_entries {
        return Err(unsupported("multi-disk 3MF ZIP archives are not supported"));
    }
    let cd_end = cd_offset
        .checked_add(cd_size)
        .ok_or_else(|| invalid("3MF ZIP central directory range overflow"))?;
    if cd_end > eocd_pos {
        return Err(invalid("3MF ZIP central directory extends past EOCD"));
    }

    let mut canonical_entry: Option<ZipCdEntry<'_>> = None;
    let mut fallback_entries: BTreeMap<String, ZipCdEntry<'_>> = BTreeMap::new();
    let mut cursor = cd_offset;
    for _ in 0..total_entries {
        if cursor.checked_add(46).is_none_or(|end| end > cd_end) {
            return Err(invalid("truncated 3MF ZIP central directory header"));
        }
        if read_zip_u32_le(bytes, cursor)? != THREEMF_ZIP_CENTRAL_DIR_SIG {
            return Err(invalid("invalid 3MF ZIP central directory signature"));
        }
        let method = read_zip_u16_le(bytes, cursor + 10)?;
        let crc = read_zip_u32_le(bytes, cursor + 16)?;
        let comp_size = read_zip_u32_le(bytes, cursor + 20)? as usize;
        let uncomp_size = read_zip_u32_le(bytes, cursor + 24)? as usize;
        let name_len = usize::from(read_zip_u16_le(bytes, cursor + 28)?);
        let extra_len = usize::from(read_zip_u16_le(bytes, cursor + 30)?);
        let comment_len = usize::from(read_zip_u16_le(bytes, cursor + 32)?);
        let local_offset = read_zip_u32_le(bytes, cursor + 42)? as usize;

        let name_start = cursor + 46;
        let name_end = name_start
            .checked_add(name_len)
            .ok_or_else(|| invalid("3MF ZIP central directory filename overflow"))?;
        let next_cursor = name_end
            .checked_add(extra_len)
            .and_then(|v| v.checked_add(comment_len))
            .ok_or_else(|| invalid("3MF ZIP central directory record overflow"))?;
        if next_cursor > cd_end {
            return Err(invalid("3MF ZIP central directory entry exceeds bounds"));
        }
        let name_bytes = &bytes[name_start..name_end];
        let name = std::str::from_utf8(name_bytes)
            .map_err(|_| invalid("3MF ZIP entry filename is not valid UTF-8"))?;
        cursor = next_cursor;

        let normalized = name.replace('\\', "/");
        let lower = normalized.trim_start_matches('/').to_ascii_lowercase();
        let entry = ZipCdEntry {
            name_bytes,
            method,
            crc,
            comp_size,
            uncomp_size,
            local_offset,
        };
        if lower == "3d/3dmodel.model" {
            canonical_entry.get_or_insert(entry);
        } else if lower.ends_with(".model") {
            fallback_entries.entry(lower).or_insert(entry);
        }
    }
    if cursor != cd_end {
        return Err(invalid(
            "3MF ZIP central directory trailing bytes do not match entry count",
        ));
    }

    let target = canonical_entry
        .or_else(|| fallback_entries.into_values().next())
        .ok_or_else(|| invalid("3MF archive missing 3D/3dmodel.model entry"))?;

    if target.method != THREEMF_ZIP_METHOD_STORED && target.method != THREEMF_ZIP_METHOD_DEFLATE {
        return Err(unsupported(format!(
            "unsupported 3MF ZIP compression method {} (expected 0/stored or 8/deflate)",
            target.method
        )));
    }
    if target.uncomp_size > THREEMF_MAX_UNCOMPRESSED_BYTES {
        return Err(invalid(
            "3MF model entry exceeds maximum uncompressed size limit",
        ));
    }

    let local_offset = target.local_offset;
    if local_offset
        .checked_add(30)
        .is_none_or(|end| end > bytes.len())
    {
        return Err(invalid("truncated 3MF ZIP local file header"));
    }
    if read_zip_u32_le(bytes, local_offset)? != THREEMF_ZIP_LOCAL_HEADER_SIG {
        return Err(invalid("invalid 3MF ZIP local file header signature"));
    }
    let local_flags = read_zip_u16_le(bytes, local_offset + 6)?;
    if local_flags & THREEMF_ZIP_FLAG_ENCRYPTED != 0 {
        return Err(unsupported("encrypted 3MF ZIP entries are not supported"));
    }
    let local_method = read_zip_u16_le(bytes, local_offset + 8)?;
    if local_method != target.method {
        return Err(invalid(
            "3MF ZIP local header compression method disagrees with central directory",
        ));
    }
    let local_crc = read_zip_u32_le(bytes, local_offset + 14)?;
    let local_comp = read_zip_u32_le(bytes, local_offset + 18)? as usize;
    let local_uncomp = read_zip_u32_le(bytes, local_offset + 22)? as usize;
    let local_name_len = usize::from(read_zip_u16_le(bytes, local_offset + 26)?);
    let local_extra_len = usize::from(read_zip_u16_le(bytes, local_offset + 28)?);

    // When bit 3 (0x0008, data descriptor) is set, local header crc/sizes may be zeroed;
    // the Central Directory metadata is authoritative.
    if local_flags & THREEMF_ZIP_FLAG_DATA_DESCRIPTOR == 0
        && (local_crc != target.crc
            || local_comp != target.comp_size
            || local_uncomp != target.uncomp_size)
    {
        return Err(invalid(
            "3MF ZIP local header metadata disagrees with central directory",
        ));
    }

    let local_name_start = local_offset + 30;
    let local_name_end = local_name_start
        .checked_add(local_name_len)
        .ok_or_else(|| invalid("3MF ZIP local filename overflow"))?;
    let data_start = local_name_end
        .checked_add(local_extra_len)
        .ok_or_else(|| invalid("3MF ZIP local extra field overflow"))?;
    let data_end = data_start
        .checked_add(target.comp_size)
        .ok_or_else(|| invalid("3MF ZIP payload range overflow"))?;
    if data_end > cd_offset {
        return Err(invalid(
            "3MF ZIP entry payload extends into central directory",
        ));
    }
    if &bytes[local_name_start..local_name_end] != target.name_bytes {
        return Err(invalid(
            "3MF ZIP local filename disagrees with central directory",
        ));
    }

    let payload = &bytes[data_start..data_end];
    match target.method {
        THREEMF_ZIP_METHOD_STORED => {
            if target.comp_size != target.uncomp_size {
                return Err(invalid(
                    "stored 3MF ZIP entry compressed and uncompressed sizes differ",
                ));
            }
            if crc32_ieee(payload) != target.crc {
                return Err(invalid("3MF ZIP CRC-32 checksum mismatch"));
            }
            let xml = std::str::from_utf8(payload)
                .map_err(|_| invalid("3MF model entry is not valid UTF-8"))?;
            Ok(Cow::Borrowed(xml.strip_prefix('\u{feff}').unwrap_or(xml)))
        }
        THREEMF_ZIP_METHOD_DEFLATE => {
            let uncompressed = inflate_raw(payload, THREEMF_MAX_UNCOMPRESSED_BYTES)?;
            if uncompressed.len() != target.uncomp_size {
                return Err(invalid(
                    "deflated 3MF ZIP entry uncompressed size disagrees with central directory",
                ));
            }
            if crc32_ieee(&uncompressed) != target.crc {
                return Err(invalid("3MF ZIP CRC-32 checksum mismatch"));
            }
            let mut xml = String::from_utf8(uncompressed)
                .map_err(|_| invalid("3MF model entry is not valid UTF-8"))?;
            if xml.starts_with('\u{feff}') {
                xml.drain(..'\u{feff}'.len_utf8());
            }
            Ok(Cow::Owned(xml))
        }
        other => Err(unsupported(format!(
            "unsupported 3MF ZIP compression method {other} (expected 0/stored or 8/deflate)"
        ))),
    }
}

fn xml_unescape(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp + 1..];
        if let Some(semi) = rest.find(';') {
            let entity = &rest[..semi];
            let decoded = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ => entity.strip_prefix('#').and_then(|num| {
                    let code = if let Some(hex) =
                        num.strip_prefix('x').or_else(|| num.strip_prefix('X'))
                    {
                        u32::from_str_radix(hex, 16).ok()?
                    } else {
                        num.parse::<u32>().ok()?
                    };
                    char::from_u32(code)
                }),
            };
            if let Some(ch) = decoded {
                out.push(ch);
                rest = &rest[semi + 1..];
                continue;
            }
        }
        out.push('&');
    }
    out.push_str(rest);
    out
}

fn find_xml_tag_end(rest: &str) -> Option<usize> {
    let bytes = rest.as_bytes();
    let mut i = 0usize;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => return Some(i),
            None => {}
        }
        i += 1;
    }
    None
}

fn extract_xml_attr_raw<'a>(attrs: &'a str, attr_name: &str) -> Option<&'a str> {
    let bytes = attrs.as_bytes();
    let name_bytes = attr_name.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let key_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' {
            i += 1;
        }
        let key = &bytes[key_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            break;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let quote = bytes[i];
        if quote != b'"' && quote != b'\'' {
            break;
        }
        i += 1;
        let val_start = i;
        while i < bytes.len() && bytes[i] != quote {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let val = &attrs[val_start..i];
        i += 1;
        if key == name_bytes {
            return Some(val);
        }
    }
    None
}

fn extract_xml_attr(attrs: &str, attr_name: &str) -> Option<String> {
    extract_xml_attr_raw(attrs, attr_name).map(xml_unescape)
}

fn xml_local_name(raw: &str) -> &str {
    raw.rsplit(':').next().unwrap_or(raw)
}

fn parse_3mf_f64_attr(attrs: &str, name: &str, ctx: &str) -> Result<f64, ModelError> {
    let raw = extract_xml_attr_raw(attrs, name)
        .ok_or_else(|| invalid(format!("{ctx}: missing {name} attribute")))?;
    parse_finite_f64(raw.trim(), ctx)
}

fn parse_3mf_usize_attr(attrs: &str, name: &str, ctx: &str) -> Result<usize, ModelError> {
    let raw = extract_xml_attr_raw(attrs, name)
        .ok_or_else(|| invalid(format!("{ctx}: missing {name} attribute")))?;
    raw.trim()
        .parse::<usize>()
        .map_err(|_| invalid(format!("{ctx}: invalid {name} value {raw:?}")))
}

fn parse_3mf_display_color(hex: &str) -> Result<([f32; 4], bool), ModelError> {
    let trimmed = hex.trim();
    let digits = trimmed
        .strip_prefix('#')
        .ok_or_else(|| invalid(format!("3MF displaycolor {hex:?} must start with '#'")))?;
    if !digits.is_ascii() || (digits.len() != 6 && digits.len() != 8) {
        return Err(invalid(format!(
            "3MF displaycolor {hex:?} must be #RRGGBB or #RRGGBBAA"
        )));
    }
    let parse_byte = |slice: &str| {
        u8::from_str_radix(slice, 16)
            .map_err(|_| invalid(format!("3MF displaycolor {hex:?} has invalid hex byte")))
    };
    let r = parse_byte(&digits[0..2])?;
    let g = parse_byte(&digits[2..4])?;
    let b = parse_byte(&digits[4..6])?;
    let a = if digits.len() == 8 {
        parse_byte(&digits[6..8])?
    } else {
        255
    };
    let rgba = [
        f32::from(r) / 255.0,
        f32::from(g) / 255.0,
        f32::from(b) / 255.0,
        f32::from(a) / 255.0,
    ];
    Ok((rgba, a < 255))
}

fn parse_3mf_transform(attr: &str) -> Result<Mat4, ModelError> {
    let tokens: Vec<&str> = attr.split_ascii_whitespace().collect();
    if tokens.len() != 12 {
        return Err(invalid(format!(
            "3MF transform must contain 12 numbers, found {}",
            tokens.len()
        )));
    }
    let mut vals = [0.0_f64; 12];
    for (slot, tok) in vals.iter_mut().zip(tokens) {
        *slot = parse_finite_f64(tok, "3MF transform")?;
    }
    // 3MF 3x4 row-vector transform:
    //   x' = x*m00 + y*m10 + z*m20 + m30
    //   y' = x*m01 + y*m11 + z*m21 + m31
    //   z' = x*m02 + y*m12 + z*m22 + m32
    Ok([
        [vals[0], vals[1], vals[2], 0.0],
        [vals[3], vals[4], vals[5], 0.0],
        [vals[6], vals[7], vals[8], 0.0],
        [vals[9], vals[10], vals[11], 1.0],
    ])
}

struct ThreeMfTriangle {
    v: [usize; 3],
    pid: Option<String>,
    p1: Option<usize>,
}

struct ThreeMfComponent {
    object_id: String,
    transform: Mat4,
}

struct ThreeMfObject {
    pid: Option<String>,
    pindex: Option<usize>,
    vertices: Vec<[f64; 3]>,
    triangles: Vec<ThreeMfTriangle>,
    components: Vec<ThreeMfComponent>,
}

struct ThreeMfBuildItem {
    object_id: String,
    transform: Mat4,
}

struct ThreeMfEmitContext<'a> {
    objects: &'a BTreeMap<String, ThreeMfObject>,
    base_material_slots: &'a BTreeMap<(String, usize), u32>,
    default_material_group: Option<&'a str>,
    raw_positions: Vec<[f64; 3]>,
    raw_faces: Vec<RawFace>,
}

impl ThreeMfEmitContext<'_> {
    fn resolve_material(
        &self,
        obj_pid: Option<&str>,
        obj_pindex: Option<usize>,
        tri: &ThreeMfTriangle,
    ) -> u32 {
        let eff_pid = tri
            .pid
            .as_deref()
            .or(obj_pid)
            .or(self.default_material_group);
        let eff_pindex = tri.p1.or(obj_pindex);
        match (eff_pid, eff_pindex) {
            (Some(pid), Some(idx)) => self
                .base_material_slots
                .get(&(pid.to_string(), idx))
                .copied()
                .unwrap_or_else(|| u32::try_from(idx).unwrap_or(0)),
            (None, Some(idx)) => u32::try_from(idx).unwrap_or(0),
            _ => 0,
        }
    }

    fn emit_object(
        &mut self,
        object_id: &str,
        world: Mat4,
        depth: usize,
    ) -> Result<(), ModelError> {
        if depth > THREEMF_MAX_COMPONENT_DEPTH {
            return Err(invalid("3MF component hierarchy exceeds maximum depth 64"));
        }
        let obj = self
            .objects
            .get(object_id)
            .ok_or_else(|| invalid(format!("3MF references unknown object id {object_id:?}")))?;

        if !obj.triangles.is_empty() {
            let flip_winding = mat4_det3(world) < 0.0;
            let base_vertex = self.raw_positions.len();
            self.raw_positions.reserve(obj.vertices.len());
            for &p in &obj.vertices {
                let transformed = mat4_transform_point(world, p);
                if transformed.iter().any(|c| !c.is_finite()) {
                    return Err(invalid("3MF transformed vertex coordinate is nonfinite"));
                }
                self.raw_positions.push(transformed);
            }
            self.raw_faces.reserve(obj.triangles.len());
            for tri in &obj.triangles {
                let [v1, v2, v3] = tri.v;
                if v1 >= obj.vertices.len() || v2 >= obj.vertices.len() || v3 >= obj.vertices.len()
                {
                    return Err(invalid("3MF triangle vertex index out of bounds"));
                }
                let verts = if flip_winding {
                    [base_vertex + v2, base_vertex + v1, base_vertex + v3]
                } else {
                    [base_vertex + v1, base_vertex + v2, base_vertex + v3]
                };
                let material = self.resolve_material(obj.pid.as_deref(), obj.pindex, tri);
                self.raw_faces.push(RawFace {
                    vertices: verts.to_vec(),
                    corner_uvs: vec![[0.0, 0.0]; 3],
                    material,
                });
            }
        }

        for comp in &obj.components {
            let child_world = mat4_mul(world, comp.transform);
            self.emit_object(&comp.object_id, child_world, depth + 1)?;
        }

        Ok(())
    }
}

pub fn import_3mf(bytes: &[u8], options: &ImportOptions) -> Result<ImportReport, ModelError> {
    validate_import_options(options)?;
    let xml = extract_3mf_model_xml(bytes)?;

    let mut materials: BTreeMap<u32, Material> = BTreeMap::new();
    let mut material_names: BTreeMap<String, u32> = BTreeMap::new();
    let mut base_material_slots: BTreeMap<(String, usize), u32> = BTreeMap::new();
    let mut default_material_group: Option<String> = None;
    let mut next_material_slot: u32 = 0;

    let mut objects: BTreeMap<String, ThreeMfObject> = BTreeMap::new();
    let mut object_order: Vec<String> = Vec::new();
    let mut build_items: Vec<ThreeMfBuildItem> = Vec::new();

    let mut in_basematerials: Option<(String, usize)> = None;
    let mut current_object: Option<(String, ThreeMfObject)> = None;
    let mut in_mesh = false;
    let mut in_vertices = false;
    let mut in_triangles = false;
    let mut in_components = false;
    let mut in_build = false;

    let mut rest = xml.as_ref();
    while let Some(lt) = rest.find('<') {
        rest = &rest[lt + 1..];
        if let Some(after_comment) = rest.strip_prefix("!--") {
            let end = after_comment
                .find("-->")
                .ok_or_else(|| invalid("unterminated XML comment in 3MF model"))?;
            rest = &after_comment[end + 3..];
            continue;
        }
        if let Some(after_cdata) = rest.strip_prefix("![CDATA[") {
            let end = after_cdata
                .find("]]>")
                .ok_or_else(|| invalid("unterminated CDATA section in 3MF model"))?;
            rest = &after_cdata[end + 3..];
            continue;
        }
        let gt =
            find_xml_tag_end(rest).ok_or_else(|| invalid("unterminated XML tag in 3MF model"))?;
        let tag = rest[..gt].trim();
        rest = &rest[gt + 1..];

        if tag.starts_with('?') || tag.starts_with('!') {
            continue;
        }
        if let Some(closing) = tag.strip_prefix('/') {
            match xml_local_name(closing.trim()) {
                "basematerials" => {
                    in_basematerials = None;
                }
                "object" => {
                    if let Some((id, obj)) = current_object.take() {
                        for tri in &obj.triangles {
                            if tri.v.iter().any(|&vi| vi >= obj.vertices.len()) {
                                return Err(invalid("3MF triangle vertex index out of bounds"));
                            }
                        }
                        if objects.insert(id.clone(), obj).is_some() {
                            return Err(invalid(format!("duplicate 3MF <object> id {id:?}")));
                        }
                        object_order.push(id);
                    }
                    in_mesh = false;
                    in_vertices = false;
                    in_triangles = false;
                    in_components = false;
                }
                "mesh" => {
                    in_mesh = false;
                    in_vertices = false;
                    in_triangles = false;
                }
                "vertices" => {
                    in_vertices = false;
                }
                "triangles" => {
                    in_triangles = false;
                }
                "components" => {
                    in_components = false;
                }
                "build" => {
                    in_build = false;
                }
                _ => {}
            }
            continue;
        }

        let self_closing = tag.ends_with('/');
        let body = tag.strip_suffix('/').unwrap_or(tag).trim();
        let name_end = body
            .find(|c: char| c.is_ascii_whitespace())
            .unwrap_or(body.len());
        let tag_name = xml_local_name(&body[..name_end]);
        let attrs = &body[name_end..];

        match tag_name {
            "basematerials" if !self_closing => {
                let id = extract_xml_attr(attrs, "id")
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| invalid("3MF <basematerials> missing id attribute"))?;
                if default_material_group.is_none() {
                    default_material_group = Some(id.clone());
                }
                in_basematerials = Some((id, 0));
            }
            "base" => {
                if let Some((group_id, next_idx)) = &mut in_basematerials {
                    let slot = next_material_slot;
                    next_material_slot = next_material_slot
                        .checked_add(1)
                        .ok_or_else(|| unsupported("3MF material count exceeds u32"))?;
                    let mut mat = Material::default();
                    if let Some(name) = extract_xml_attr(attrs, "name")
                        && !name.is_empty()
                    {
                        mat.name = Some(name.clone());
                        material_names.entry(name).or_insert(slot);
                    }
                    if let Some(color_hex) = extract_xml_attr_raw(attrs, "displaycolor") {
                        let (rgba, has_alpha) = parse_3mf_display_color(color_hex)?;
                        mat.base_color = rgba;
                        if has_alpha {
                            mat.alpha_mode = Some(AlphaMode::Blend);
                        }
                    }
                    materials.insert(slot, mat);
                    base_material_slots.insert((group_id.clone(), *next_idx), slot);
                    *next_idx += 1;
                }
            }
            "object" => {
                let id = extract_xml_attr(attrs, "id")
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| invalid("3MF <object> missing id attribute"))?;
                let pid = extract_xml_attr(attrs, "pid").filter(|s| !s.is_empty());
                let pindex =
                    match extract_xml_attr_raw(attrs, "pindex") {
                        Some(raw) => Some(raw.trim().parse::<usize>().map_err(|_| {
                            invalid(format!("3MF <object> invalid pindex {raw:?}"))
                        })?),
                        None => None,
                    };
                let obj = ThreeMfObject {
                    pid,
                    pindex,
                    vertices: Vec::new(),
                    triangles: Vec::new(),
                    components: Vec::new(),
                };
                if self_closing {
                    if objects.insert(id.clone(), obj).is_some() {
                        return Err(invalid(format!("duplicate 3MF <object> id {id:?}")));
                    }
                    object_order.push(id);
                } else {
                    current_object = Some((id, obj));
                }
            }
            "mesh" if current_object.is_some() && !self_closing => {
                in_mesh = true;
            }
            "vertices" if in_mesh && !self_closing => {
                in_vertices = true;
            }
            "vertex" if in_vertices => {
                if let Some((_, obj)) = &mut current_object {
                    let x = parse_3mf_f64_attr(attrs, "x", "3MF <vertex>")?;
                    let y = parse_3mf_f64_attr(attrs, "y", "3MF <vertex>")?;
                    let z = parse_3mf_f64_attr(attrs, "z", "3MF <vertex>")?;
                    obj.vertices.push([x, y, z]);
                }
            }
            "triangles" if in_mesh && !self_closing => {
                in_triangles = true;
            }
            "triangle" if in_triangles => {
                if let Some((_, obj)) = &mut current_object {
                    let v1 = parse_3mf_usize_attr(attrs, "v1", "3MF <triangle>")?;
                    let v2 = parse_3mf_usize_attr(attrs, "v2", "3MF <triangle>")?;
                    let v3 = parse_3mf_usize_attr(attrs, "v3", "3MF <triangle>")?;
                    let pid = extract_xml_attr(attrs, "pid").filter(|s| !s.is_empty());
                    let p1 = match extract_xml_attr_raw(attrs, "p1") {
                        Some(raw) => Some(raw.trim().parse::<usize>().map_err(|_| {
                            invalid(format!("3MF <triangle> invalid p1 value {raw:?}"))
                        })?),
                        None => None,
                    };
                    obj.triangles.push(ThreeMfTriangle {
                        v: [v1, v2, v3],
                        pid,
                        p1,
                    });
                }
            }
            "components" if current_object.is_some() && !self_closing => {
                in_components = true;
            }
            "component" if in_components => {
                if let Some((_, obj)) = &mut current_object {
                    let object_id = extract_xml_attr(attrs, "objectid")
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| invalid("3MF <component> missing objectid attribute"))?;
                    let transform = match extract_xml_attr_raw(attrs, "transform") {
                        Some(raw) => parse_3mf_transform(raw)?,
                        None => MAT4_IDENTITY,
                    };
                    obj.components.push(ThreeMfComponent {
                        object_id,
                        transform,
                    });
                }
            }
            "build" if !self_closing => {
                in_build = true;
            }
            "item" if in_build => {
                let object_id = extract_xml_attr(attrs, "objectid")
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| invalid("3MF <item> missing objectid attribute"))?;
                let transform = match extract_xml_attr_raw(attrs, "transform") {
                    Some(raw) => parse_3mf_transform(raw)?,
                    None => MAT4_IDENTITY,
                };
                build_items.push(ThreeMfBuildItem {
                    object_id,
                    transform,
                });
            }
            _ => {}
        }
    }

    if current_object.is_some() {
        return Err(invalid("unclosed <object> element in 3MF model"));
    }

    let mut ctx = ThreeMfEmitContext {
        objects: &objects,
        base_material_slots: &base_material_slots,
        default_material_group: default_material_group.as_deref(),
        raw_positions: Vec::new(),
        raw_faces: Vec::new(),
    };

    if build_items.is_empty() {
        for id in &object_order {
            ctx.emit_object(id, MAT4_IDENTITY, 0)?;
        }
    } else {
        for item in &build_items {
            ctx.emit_object(&item.object_id, item.transform, 0)?;
        }
    }

    if ctx.raw_faces.is_empty() {
        return Err(invalid("3MF model contains no triangles"));
    }

    let source_vertices = ctx.raw_positions.len();
    let source_faces = ctx.raw_faces.len();
    let report = build_and_repair_raw_mesh(ctx.raw_positions, ctx.raw_faces, options)?;

    Ok(ImportReport {
        format: "3mf".into(),
        mesh: report.mesh,
        materials,
        material_names,
        source_vertices,
        source_faces,
        stats: report.stats,
    })
}

pub fn import_bytes(
    bytes: &[u8],
    format_hint: Option<&str>,
    options: &ImportOptions,
) -> Result<ImportReport, ModelError> {
    if let Some(hint) = format_hint {
        let normalized = hint.trim().trim_start_matches('.').to_ascii_lowercase();
        return match normalized.as_str() {
            "obj" => {
                let text = std::str::from_utf8(bytes)
                    .map_err(|_| invalid("OBJ input is not valid UTF-8"))?;
                import_obj(text, options)
            }
            "stl" | "stl_binary" | "stl_ascii" => import_stl(bytes, options),
            "glb" => import_glb(bytes, options),
            "3mf" => import_3mf(bytes, options),
            _ => Err(unsupported(format!("unsupported import format {hint:?}"))),
        };
    }

    if bytes.starts_with(b"glTF") {
        return import_glb(bytes, options);
    }
    if bytes.starts_with(b"PK\x03\x04") {
        return import_3mf(bytes, options);
    }
    if let Some(count) = is_binary_stl(bytes)
        && count > 0
    {
        return import_stl(bytes, options);
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        let trimmed = text.trim_start_matches('\u{feff}').trim_start();
        if (trimmed.starts_with("solid ")
            || trimmed.starts_with("solid\n")
            || trimmed.starts_with("solid\r"))
            && (trimmed.contains("facet ") || trimmed.contains("endsolid"))
        {
            return import_stl(bytes, options);
        }
        if trimmed.starts_with("v ")
            || trimmed.starts_with('#')
            || trimmed.starts_with("o ")
            || trimmed.starts_with("g ")
            || trimmed.starts_with("mtllib ")
            || trimmed.starts_with("usemtl ")
            || text.contains("\nv ")
            || text.contains("\r\nv ")
        {
            return import_obj(text, options);
        }
    }

    Err(invalid(
        "could not auto-detect mesh format (expected OBJ, STL, GLB, or 3MF)",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::export::{
        AssetBundle, BundleCollider, BundleLod, EmbeddedTextures, Options as ExportOptions, glb,
        glb_bundle,
    };
    use crate::{Operation, Primitive, evaluate_reference, plan, primitive_mesh, rebuild_edges};

    fn make_box(size: [f32; 3]) -> PolyMesh {
        let mut mesh = PolyMesh::default();
        primitive_mesh(&mut mesh, &Primitive::Box { size }).unwrap();
        rebuild_edges(&mut mesh).unwrap();
        mesh
    }

    #[test]
    fn obj_import_parses_quads_uvs_materials_and_negative_indices() {
        let obj = "\
# Unit cube with two materials, UVs, and negative indices
v 0 0 0
v 1 0 0
v 1 1 0
v 0 1 0
v 0 0 1
v 1 0 1
v 1 1 1
v 0 1 1
vt 0 0
vt 1 0
vt 1 1
vt 0 1
usemtl hull_metal
f 1/1 4/4 3/3 2/2
f 5/1 6/2 7/3 8/4
f 1/1 2/2 6/3 5/4
f 2/1 3/2 7/3 6/4
usemtl trim_rubber
f 3/1 4/2 8/3 7/4
f -5/-4 -8/-3 -4/-2 -1/-1
";
        // Verify direct import_obj and auto-detected import_bytes match.
        let report = import_obj(obj, &ImportOptions::default()).unwrap();
        assert_eq!(report.format, "obj");
        assert_eq!(report.source_vertices, 8);
        assert_eq!(report.source_faces, 6);
        assert_eq!(report.mesh.vertices.len(), 8);
        assert_eq!(report.mesh.faces.len(), 6);
        assert!(report.mesh.faces.values().all(|f| f.vertices.len() == 4));
        assert!(
            report
                .mesh
                .faces
                .values()
                .any(|f| f.corner_uvs.iter().any(|uv| uv[0] > 0.5 || uv[1] > 0.5))
        );
        assert_eq!(report.material_names.get("hull_metal"), Some(&0));
        assert_eq!(report.material_names.get("trim_rubber"), Some(&1));
        assert_eq!(report.materials[&0].name.as_deref(), Some("hull_metal"));
        assert_eq!(report.materials[&1].name.as_deref(), Some("trim_rubber"));
        assert!(report.stats.is_closed_solid);
        assert_eq!(report.stats.euler_characteristic, 2);
        assert_eq!(report.stats.self_intersections, 0);
        assert_eq!(report.stats.boundary_edges, 0);

        let auto = import_bytes(obj.as_bytes(), None, &ImportOptions::default()).unwrap();
        assert_eq!(auto.format, "obj");
        assert_eq!(auto.mesh, report.mesh);
    }

    #[test]
    fn stl_binary_and_ascii_roundtrip_welds_soup_into_closed_solid() {
        let base = make_box([2.0, 2.0, 2.0]);
        let edge = *base.edges.keys().next().unwrap();
        let bevel_plan = plan(&base, &Operation::Bevel { edge, width: 0.25 }).unwrap();
        let beveled = evaluate_reference(&bevel_plan).unwrap();

        let bin = crate::stl::to_binary_stl(&beveled, "beveled_box").unwrap();
        let ascii = crate::stl::to_ascii_stl(&beveled, "beveled_box").unwrap();

        // Also test a binary STL whose header illegally begins with "solid ".
        let mut fake_solid_bin = bin.clone();
        fake_solid_bin[..6].copy_from_slice(b"solid ");

        let opts = ImportOptions::default();
        let bin_report = import_bytes(&bin, None, &opts).unwrap();
        assert_eq!(bin_report.format, "stl_binary");
        assert!(bin_report.stats.welded_vertices > 0);
        assert!(bin_report.stats.is_closed_solid);
        assert_eq!(bin_report.stats.euler_characteristic, 2);
        assert_eq!(bin_report.stats.self_intersections, 0);
        assert_eq!(bin_report.stats.boundary_edges, 0);

        let fake_report = import_stl(&fake_solid_bin, &opts).unwrap();
        assert_eq!(fake_report.format, "stl_binary");
        assert!(fake_report.stats.is_closed_solid);
        assert_eq!(fake_report.mesh.faces.len(), bin_report.mesh.faces.len());

        let ascii_report = import_bytes(ascii.as_bytes(), None, &opts).unwrap();
        assert_eq!(ascii_report.format, "stl_ascii");
        assert!(ascii_report.stats.welded_vertices > 0);
        assert!(ascii_report.stats.is_closed_solid);
        assert_eq!(ascii_report.stats.euler_characteristic, 2);
        assert_eq!(ascii_report.stats.self_intersections, 0);
        assert_eq!(
            ascii_report.mesh.vertices.len(),
            bin_report.mesh.vertices.len()
        );
        assert_eq!(ascii_report.mesh.faces.len(), bin_report.mesh.faces.len());
    }

    #[test]
    fn glb_import_roundtrips_multi_material_transformed_asset_and_skips_colliders() {
        let mut lod0 = make_box([2.0, 2.0, 2.0]);
        let first_face = *lod0.faces.keys().next().unwrap();
        lod0.faces.get_mut(&first_face).unwrap().material = 1;

        let mut lod1 = make_box([1.8, 1.8, 1.8]);
        let first_face_1 = *lod1.faces.keys().next().unwrap();
        lod1.faces.get_mut(&first_face_1).unwrap().material = 1;

        let collider_mesh = make_box([2.2, 2.2, 2.2]);

        let mut export_opts = ExportOptions::default();
        export_opts.materials.insert(
            0,
            Material {
                name: Some("steel".into()),
                base_color: [0.6, 0.62, 0.65, 1.0],
                metallic: 0.9,
                roughness: 0.25,
                ..Default::default()
            },
        );
        export_opts.materials.insert(
            1,
            Material {
                name: Some("emissive_trim".into()),
                base_color: [0.1, 0.4, 0.8, 1.0],
                emissive_factor: [0.2, 0.6, 1.0],
                metallic: 0.0,
                roughness: 0.4,
                double_sided: true,
                ..Default::default()
            },
        );

        let single_glb = glb(&lod0, &export_opts).unwrap();
        let single_report = import_bytes(&single_glb, None, &ImportOptions::default()).unwrap();
        assert_eq!(single_report.format, "glb");
        assert!(single_report.stats.is_closed_solid);
        assert_eq!(single_report.stats.euler_characteristic, 2);
        assert_eq!(single_report.stats.self_intersections, 0);
        assert_eq!(single_report.mesh.vertices.len(), 8);
        assert_eq!(single_report.mesh.faces.len(), 12);
        assert_eq!(single_report.materials.len(), 2);
        assert_eq!(single_report.material_names.get("steel"), Some(&0));
        assert_eq!(single_report.material_names.get("emissive_trim"), Some(&1));
        assert!((single_report.materials[&0].metallic - 0.9).abs() < 1e-5);
        assert!(single_report.materials[&1].double_sided);

        let lods = [BundleLod {
            level: 1,
            mesh: &lod1,
        }];
        let colliders = [
            BundleCollider {
                name: "UCX_crate_0",
                kind: "convex_hull",
                mesh: &collider_mesh,
            },
            BundleCollider {
                name: "UBX_crate_1",
                kind: "box",
                mesh: &collider_mesh,
            },
        ];
        let bundle = AssetBundle {
            asset_name: "crate",
            lod0: &lod0,
            lods: &lods,
            colliders: &colliders,
        };
        let bundle_glb = glb_bundle(&bundle, &export_opts, &EmbeddedTextures::new()).unwrap();
        let bundle_report = import_glb(&bundle_glb, &ImportOptions::default()).unwrap();
        assert_eq!(bundle_report.format, "glb");
        assert_eq!(
            bundle_report.mesh.faces.len(),
            12,
            "LOD1 and UCX/UBX collider nodes must be skipped"
        );
        assert_eq!(bundle_report.mesh.vertices.len(), 8);
        assert!(bundle_report.stats.is_closed_solid);
        assert_eq!(bundle_report.stats.euler_characteristic, 2);
        assert_eq!(bundle_report.stats.self_intersections, 0);
        assert_eq!(bundle_report.materials.len(), 2);
    }

    #[test]
    fn repair_mesh_welds_fixes_inverted_winding_drops_degenerates_and_fills_open_hole() {
        // Build an intentionally broken cube:
        // - Unwelded per-face duplicate vertices (with tiny jitter inside weld_epsilon)
        // - Missing top (+Z) face -> 1 open 4-edge hole
        // - 1 flipped face (bottom face inverted)
        // - 1 degenerate zero-area face
        let mut broken = PolyMesh::default();
        let corners = [
            [0.0_f32, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
        ];
        // 5 faces of a unit cube (omitting top face [4, 5, 6, 7]),
        // with the bottom face intentionally inverted ([0, 1, 2, 3] instead of [0, 3, 2, 1]).
        let quads = [
            ([0usize, 1, 2, 3], 0.0_f32), // bottom (FLIPPED!)
            ([0, 1, 5, 4], 1e-7_f32),     // -Y side (outward)
            ([1, 2, 6, 5], -1e-7_f32),    // +X side (outward)
            ([2, 3, 7, 6], 2e-7_f32),     // +Y side (outward)
            ([3, 0, 4, 7], -2e-7_f32),    // -X side (outward)
        ];
        for (quad, jitter) in quads {
            let mut verts = Vec::with_capacity(4);
            for idx in quad {
                let p = corners[idx].map(|c| c + jitter);
                verts.push(add_vertex(&mut broken, p).unwrap());
            }
            let fid = FaceId(alloc(&mut broken).unwrap());
            broken.faces.insert(
                fid,
                PolyFace {
                    quad_diagonal: None,
                    shading: FaceShading::Flat,
                    vertices: verts,
                    corner_uvs: vec![[0.0, 0.0]; 4],
                    material: 0,
                    hole_starts: Vec::new(),
                    hole_names: Vec::new(),
                },
            );
        }
        // Add 1 degenerate collinear triangle.
        let d0 = add_vertex(&mut broken, [0.0, 0.0, 0.0]).unwrap();
        let d1 = add_vertex(&mut broken, [0.5, 0.0, 0.0]).unwrap();
        let d2 = add_vertex(&mut broken, [1.0, 0.0, 0.0]).unwrap();
        let deg_fid = FaceId(alloc(&mut broken).unwrap());
        broken.faces.insert(
            deg_fid,
            PolyFace {
                quad_diagonal: None,
                shading: FaceShading::Flat,
                vertices: vec![d0, d1, d2],
                corner_uvs: vec![[0.0, 0.0]; 3],
                material: 0,
                hole_starts: Vec::new(),
                hole_names: Vec::new(),
            },
        );

        let report = repair_mesh(&broken, &RepairOptions::default()).unwrap();
        assert!(report.stats.welded_vertices > 0);
        assert_eq!(report.stats.removed_degenerate_faces, 1);
        assert!(report.stats.flipped_faces >= 1);
        assert_eq!(report.stats.filled_holes, 1);
        assert_eq!(report.stats.filled_faces, report.filled_face_ids.len());
        assert!(report.stats.filled_faces >= 1);
        assert!(report.stats.is_closed_solid);
        assert_eq!(report.stats.boundary_edges, 0);
        assert_eq!(report.stats.euler_characteristic, 2);
        assert_eq!(report.stats.self_intersections, 0);
        assert_eq!(report.mesh.vertices.len(), 8);
        assert_eq!(report.mesh.faces.len(), 6);
    }

    #[test]
    fn game_operations_load_mesh_and_repair_mesh_plan_and_evaluate() {
        let base = make_box([1.0, 1.0, 1.0]);
        let mut shifted = make_box([1.0, 1.0, 1.0]);
        for p in shifted.vertices.values_mut() {
            p[0] += 3.0;
        }

        // Replace mode on empty mesh.
        let load_plan = crate::game::plan(
            &PolyMesh::default(),
            &crate::game::GameOperation::LoadMesh {
                mesh: Box::new(base),
                replace: true,
            },
        )
        .unwrap();
        let loaded = evaluate_reference(&load_plan).unwrap();
        assert_eq!(loaded.faces.len(), 6);
        assert_eq!(load_plan.output_roles["imported"].len(), 6);

        // Append mode combines both boxes without ID collisions.
        let append_plan = crate::game::plan(
            &loaded,
            &crate::game::GameOperation::LoadMesh {
                mesh: Box::new(shifted),
                replace: false,
            },
        )
        .unwrap();
        let combined = evaluate_reference(&append_plan).unwrap();
        assert_eq!(combined.faces.len(), 12);
        assert_eq!(combined.vertices.len(), 16);
        assert_eq!(append_plan.output_roles["imported"].len(), 6);

        // RepairMesh fills an open box missing its top face.
        let mut open_box = make_box([1.0, 1.0, 1.0]);
        let remove_face = *open_box.faces.keys().next().unwrap();
        open_box.faces.remove(&remove_face);
        rebuild_edges(&mut open_box).unwrap();

        let repair_plan = crate::game::plan(
            &open_box,
            &crate::game::GameOperation::RepairMesh {
                options: RepairOptions::default(),
            },
        )
        .unwrap();
        let repaired = evaluate_reference(&repair_plan).unwrap();
        assert_eq!(repaired.faces.len(), 6);
        assert_eq!(repair_plan.output_roles["repaired"].len(), 6);
        assert_eq!(repair_plan.output_roles["filled"].len(), 1);
    }

    fn mesh_bounds(mesh: &PolyMesh) -> ([f32; 3], [f32; 3]) {
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for p in mesh.vertices.values() {
            for ((lo_c, hi_c), &val) in lo.iter_mut().zip(&mut hi).zip(p) {
                *lo_c = lo_c.min(val);
                *hi_c = hi_c.max(val);
            }
        }
        (lo, hi)
    }

    #[test]
    fn threemf_import_roundtrips_single_and_transformed_assembly() {
        use crate::assembly::Frame;
        use crate::threemf::{ThreeMfPart, ThreeMfUnit, to_3mf, to_3mf_parts};

        let base = make_box([2.0, 2.0, 2.0]);
        let edge = *base.edges.keys().next().unwrap();
        let bevel_plan = plan(&base, &Operation::Bevel { edge, width: 0.25 }).unwrap();
        let beveled = evaluate_reference(&bevel_plan).unwrap();
        let (expected_lo, expected_hi) = mesh_bounds(&beveled);

        let single_3mf = to_3mf(&beveled, "beveled_box", ThreeMfUnit::Millimeter).unwrap();
        let auto_report = import_bytes(&single_3mf, None, &ImportOptions::default()).unwrap();
        assert_eq!(auto_report.format, "3mf");
        assert!(auto_report.stats.is_closed_solid);
        assert_eq!(auto_report.stats.euler_characteristic, 2);
        assert_eq!(auto_report.stats.self_intersections, 0);
        assert_eq!(auto_report.stats.boundary_edges, 0);
        let (lo, hi) = mesh_bounds(&auto_report.mesh);
        for axis in 0..3 {
            assert!(
                (lo[axis] - expected_lo[axis]).abs() < 1e-4,
                "single min[{axis}] = {}, expected {}",
                lo[axis],
                expected_lo[axis]
            );
            assert!(
                (hi[axis] - expected_hi[axis]).abs() < 1e-4,
                "single max[{axis}] = {}, expected {}",
                hi[axis],
                expected_hi[axis]
            );
        }

        // Tampering with stored XML payload must fail CRC-32 validation.
        let mut tampered = single_3mf.clone();
        let needle = b"beveled_box";
        let pos = tampered
            .windows(needle.len())
            .position(|w| w == needle)
            .unwrap();
        tampered[pos] ^= 0x01;
        assert!(import_3mf(&tampered, &ImportOptions::default()).is_err());

        // Two colored parts with a 90-degree Z rotation + translation on the second part.
        let housing = make_box([1.0, 1.0, 1.0]);
        let cap = make_box([2.0, 1.0, 1.0]);
        let cap_frame = Frame {
            translation: [10.0, 20.0, 30.0],
            rotation: [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
        };
        let parts_3mf = to_3mf_parts(
            &[
                ThreeMfPart {
                    name: "housing",
                    mesh: &housing,
                    transform: None,
                    color: Some([1.0, 0.5, 0.0, 1.0]),
                },
                ThreeMfPart {
                    name: "cap",
                    mesh: &cap,
                    transform: Some(cap_frame),
                    color: Some([0.0, 0.25, 1.0, 0.5]),
                },
            ],
            ThreeMfUnit::Millimeter,
        )
        .unwrap();

        let multi_report = import_3mf(&parts_3mf, &ImportOptions::default()).unwrap();
        assert_eq!(multi_report.format, "3mf");
        assert!(multi_report.stats.is_closed_solid);
        assert_eq!(multi_report.stats.euler_characteristic, 4);
        assert_eq!(multi_report.stats.self_intersections, 0);
        assert_eq!(multi_report.materials.len(), 2);
        assert_eq!(multi_report.material_names.get("housing"), Some(&0));
        assert_eq!(multi_report.material_names.get("cap"), Some(&1));

        let housing_color = multi_report.materials[&0].base_color;
        assert!((housing_color[0] - 1.0).abs() < 1e-2);
        assert!((housing_color[1] - 0.5).abs() < 1e-2);
        assert!(housing_color[2].abs() < 1e-2);
        assert!((housing_color[3] - 1.0).abs() < 1e-2);

        let cap_color = multi_report.materials[&1].base_color;
        assert!(cap_color[0].abs() < 1e-2);
        assert!((cap_color[1] - 0.25).abs() < 1e-2);
        assert!((cap_color[2] - 1.0).abs() < 1e-2);
        assert!((cap_color[3] - 0.5).abs() < 1e-2);

        assert!(multi_report.mesh.faces.values().any(|f| f.material == 0));
        assert!(multi_report.mesh.faces.values().any(|f| f.material == 1));

        // housing: [-0.5, 0.5]^3; rotated cap: [9.5, 10.5] x [19.0, 21.0] x [29.5, 30.5]
        let (multi_lo, multi_hi) = mesh_bounds(&multi_report.mesh);
        let exp_lo = [-0.5_f32, -0.5, -0.5];
        let exp_hi = [10.5_f32, 21.0, 30.5];
        for axis in 0..3 {
            assert!(
                (multi_lo[axis] - exp_lo[axis]).abs() < 1e-4,
                "min[{axis}] = {}, expected {}",
                multi_lo[axis],
                exp_lo[axis]
            );
            assert!(
                (multi_hi[axis] - exp_hi[axis]).abs() < 1e-4,
                "max[{axis}] = {}, expected {}",
                multi_hi[axis],
                exp_hi[axis]
            );
        }
    }

    struct TestDeflateBitWriter {
        out: Vec<u8>,
        bit_buf: u32,
        bit_count: u8,
    }

    impl TestDeflateBitWriter {
        fn new() -> Self {
            Self {
                out: Vec::new(),
                bit_buf: 0,
                bit_count: 0,
            }
        }

        fn write_bits_lsb(&mut self, value: u16, count: u8) {
            self.bit_buf |= u32::from(value) << u32::from(self.bit_count);
            self.bit_count += count;
            while self.bit_count >= 8 {
                self.out.push((self.bit_buf & 0xFF) as u8);
                self.bit_buf >>= 8;
                self.bit_count -= 8;
            }
        }

        fn write_huffman_msb(&mut self, code: u16, bits: u8) {
            for shift in (0..bits).rev() {
                let bit = (code >> shift) & 1;
                self.write_bits_lsb(bit, 1);
            }
        }

        fn align_byte(&mut self) {
            if self.bit_count > 0 {
                self.out.push((self.bit_buf & 0xFF) as u8);
                self.bit_buf = 0;
                self.bit_count = 0;
            }
        }

        fn write_bytes_aligned(&mut self, bytes: &[u8]) {
            self.align_byte();
            self.out.extend_from_slice(bytes);
        }

        fn finish(mut self) -> Vec<u8> {
            self.align_byte();
            self.out
        }
    }

    fn write_fixed_litlen(w: &mut TestDeflateBitWriter, sym: u16) {
        match sym {
            0..=143 => w.write_huffman_msb(0b0011_0000 + sym, 8),
            144..=255 => w.write_huffman_msb(0b1_1001_0000 + (sym - 144), 9),
            256..=279 => w.write_huffman_msb(sym - 256, 7),
            280..=287 => w.write_huffman_msb(0b1100_0000 + (sym - 280), 8),
            _ => panic!("invalid fixed literal/length symbol {sym}"),
        }
    }

    fn test_deflate_fixed_lz77(input: &[u8]) -> Vec<u8> {
        let mut w = TestDeflateBitWriter::new();
        // Single final fixed-Huffman block: BFINAL = 1, BTYPE = 1.
        w.write_bits_lsb(1, 1);
        w.write_bits_lsb(1, 2);

        let mut pos = 0usize;
        while pos < input.len() {
            let mut best_len = 0usize;
            let mut best_dist = 0usize;
            if pos + 3 <= input.len() {
                let max_dist = pos.min(256);
                let max_len = (input.len() - pos).min(10);
                for dist in 1..=max_dist {
                    let start = pos - dist;
                    let mut len = 0usize;
                    while len < max_len && input[start + len] == input[pos + len] {
                        len += 1;
                    }
                    if len >= 3 && len > best_len {
                        best_len = len;
                        best_dist = dist;
                        if best_len == max_len {
                            break;
                        }
                    }
                }
            }

            if best_len >= 3 {
                // Symbols 257..=264 encode lengths 3..=10 with 0 extra bits.
                write_fixed_litlen(&mut w, 257 + (best_len as u16 - 3));
                let dist_u16 = best_dist as u16;
                let dist_idx = DEFLATE_DIST_BASE
                    .iter()
                    .rposition(|&base| base <= dist_u16)
                    .unwrap();
                w.write_huffman_msb(dist_idx as u16, 5);
                let extra_bits = DEFLATE_DIST_EXTRA[dist_idx];
                if extra_bits > 0 {
                    w.write_bits_lsb(dist_u16 - DEFLATE_DIST_BASE[dist_idx], extra_bits);
                }
                pos += best_len;
            } else {
                write_fixed_litlen(&mut w, u16::from(input[pos]));
                pos += 1;
            }
        }

        write_fixed_litlen(&mut w, 256);
        w.finish()
    }

    fn test_build_zip_single_entry(
        name: &[u8],
        payload: &[u8],
        uncomp_size: u32,
        crc: u32,
        method: u16,
        use_data_descriptor: bool,
    ) -> Vec<u8> {
        let mut zip = Vec::new();
        let flags = if use_data_descriptor {
            THREEMF_ZIP_FLAG_DATA_DESCRIPTOR
        } else {
            0
        };
        let comp_size = payload.len() as u32;

        // Local file header (30 bytes + name).
        zip.extend_from_slice(&THREEMF_ZIP_LOCAL_HEADER_SIG.to_le_bytes());
        zip.extend_from_slice(&20u16.to_le_bytes()); // version needed
        zip.extend_from_slice(&flags.to_le_bytes());
        zip.extend_from_slice(&method.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes()); // mod time
        zip.extend_from_slice(&0u16.to_le_bytes()); // mod date
        zip.extend_from_slice(&(if use_data_descriptor { 0 } else { crc }).to_le_bytes());
        zip.extend_from_slice(&(if use_data_descriptor { 0 } else { comp_size }).to_le_bytes());
        zip.extend_from_slice(&(if use_data_descriptor { 0 } else { uncomp_size }).to_le_bytes());
        zip.extend_from_slice(&(name.len() as u16).to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes()); // extra len
        zip.extend_from_slice(name);
        zip.extend_from_slice(payload);

        if use_data_descriptor {
            zip.extend_from_slice(&0x0807_4B50u32.to_le_bytes());
            zip.extend_from_slice(&crc.to_le_bytes());
            zip.extend_from_slice(&comp_size.to_le_bytes());
            zip.extend_from_slice(&uncomp_size.to_le_bytes());
        }

        let cd_offset = zip.len() as u32;
        // Central directory file header (46 bytes + name).
        zip.extend_from_slice(&THREEMF_ZIP_CENTRAL_DIR_SIG.to_le_bytes());
        zip.extend_from_slice(&20u16.to_le_bytes()); // version made by
        zip.extend_from_slice(&20u16.to_le_bytes()); // version needed
        zip.extend_from_slice(&flags.to_le_bytes());
        zip.extend_from_slice(&method.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes()); // mod time
        zip.extend_from_slice(&0u16.to_le_bytes()); // mod date
        zip.extend_from_slice(&crc.to_le_bytes());
        zip.extend_from_slice(&comp_size.to_le_bytes());
        zip.extend_from_slice(&uncomp_size.to_le_bytes());
        zip.extend_from_slice(&(name.len() as u16).to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes()); // extra len
        zip.extend_from_slice(&0u16.to_le_bytes()); // comment len
        zip.extend_from_slice(&0u16.to_le_bytes()); // disk number start
        zip.extend_from_slice(&0u16.to_le_bytes()); // internal file attrs
        zip.extend_from_slice(&0u32.to_le_bytes()); // external file attrs
        zip.extend_from_slice(&0u32.to_le_bytes()); // local header offset
        zip.extend_from_slice(name);
        let cd_size = (zip.len() as u32) - cd_offset;

        // End of central directory record (22 bytes).
        zip.extend_from_slice(&THREEMF_ZIP_EOCD_SIG.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes()); // disk num
        zip.extend_from_slice(&0u16.to_le_bytes()); // cd disk
        zip.extend_from_slice(&1u16.to_le_bytes()); // entries on disk
        zip.extend_from_slice(&1u16.to_le_bytes()); // total entries
        zip.extend_from_slice(&cd_size.to_le_bytes());
        zip.extend_from_slice(&cd_offset.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes()); // comment len

        zip
    }

    #[test]
    fn inflate_raw_decodes_stored_fixed_dynamic_and_overlapping_lz77() {
        // 1. Multi-block stored stream (BTYPE = 0).
        let mut stored = TestDeflateBitWriter::new();
        let part1 = b"Hello, ";
        stored.write_bits_lsb(0, 1); // BFINAL = 0
        stored.write_bits_lsb(0, 2); // BTYPE = 0 (stored)
        stored.write_bytes_aligned(&(part1.len() as u16).to_le_bytes());
        stored.write_bytes_aligned(&(!(part1.len() as u16)).to_le_bytes());
        stored.write_bytes_aligned(part1);

        let part2 = b"3MF DEFLATE!";
        stored.write_bits_lsb(1, 1); // BFINAL = 1
        stored.write_bits_lsb(0, 2); // BTYPE = 0 (stored)
        stored.write_bytes_aligned(&(part2.len() as u16).to_le_bytes());
        stored.write_bytes_aligned(&(!(part2.len() as u16)).to_le_bytes());
        stored.write_bytes_aligned(part2);

        let decoded_stored = inflate_raw(&stored.finish(), 1024).unwrap();
        assert_eq!(decoded_stored, b"Hello, 3MF DEFLATE!");

        // 2. Fixed-Huffman block (BTYPE = 1) with overlapping RLE copy (distance = 1, length = 12),
        //    multi-byte overlapping copy (distance = 2, length = 5), and 9-bit literals (>= 144).
        let mut fixed = TestDeflateBitWriter::new();
        fixed.write_bits_lsb(1, 1); // BFINAL = 1
        fixed.write_bits_lsb(1, 2); // BTYPE = 1 (fixed)
        write_fixed_litlen(&mut fixed, u16::from(b'A'));
        // Length 12: symbol 265 (base 11, 1 extra bit = 1), distance 1 (symbol 0).
        write_fixed_litlen(&mut fixed, 265);
        fixed.write_bits_lsb(1, 1);
        fixed.write_huffman_msb(0, 5);
        write_fixed_litlen(&mut fixed, u16::from(b'B'));
        write_fixed_litlen(&mut fixed, u16::from(b'C'));
        // Length 5: symbol 259 (base 5, 0 extra bits), distance 2 (symbol 1).
        write_fixed_litlen(&mut fixed, 259);
        fixed.write_huffman_msb(1, 5);
        // 9-bit fixed literal symbols (144..=255).
        write_fixed_litlen(&mut fixed, 0xC3);
        write_fixed_litlen(&mut fixed, 0xA9);
        write_fixed_litlen(&mut fixed, 256); // EOB

        let decoded_fixed = inflate_raw(&fixed.finish(), 1024).unwrap();
        assert_eq!(decoded_fixed, b"AAAAAAAAAAAAABCBCBCB\xC3\xA9");

        // 3. Dynamic-Huffman block (BTYPE = 2) exercising HLIT/HDIST/HCLEN, code-length order,
        //    repeat codes 16, 17, and 18, overlapping RLE, and distance extra bits.
        //    Encodes "XYZZZZZXYZZZZZ" (14 bytes).
        let mut dyn_blk = TestDeflateBitWriter::new();
        dyn_blk.write_bits_lsb(1, 1); // BFINAL = 1
        dyn_blk.write_bits_lsb(2, 2); // BTYPE = 2 (dynamic)
        dyn_blk.write_bits_lsb(262 - 257, 5); // HLIT = 262
        dyn_blk.write_bits_lsb(6 - 1, 5); // HDIST = 6
        dyn_blk.write_bits_lsb(18 - 4, 4); // HCLEN = 18

        // Code-length alphabet tree (complete: 1/4 + 6/8 = 1):
        //   sym 18 => len 2 (code 00)
        //   sym 1  => len 3 (code 010)
        //   sym 2  => len 3 (code 011)
        //   sym 3  => len 3 (code 100)
        //   sym 4  => len 3 (code 101)
        //   sym 16 => len 3 (code 110)
        //   sym 17 => len 3 (code 111)
        // Written in DEFLATE_CODE_LENGTH_ORDER[..18]:
        //   [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1]
        let cl_order_lens: [u16; 18] = [3, 3, 2, 0, 0, 0, 0, 0, 0, 0, 0, 3, 0, 3, 0, 3, 0, 3];
        for len in cl_order_lens {
            dyn_blk.write_bits_lsb(len, 3);
        }

        // Encode 262 litlen lengths:
        //   0..88: 88 zeros via repeat 18 (77 + 11 = 88)
        dyn_blk.write_huffman_msb(0b00, 2);
        dyn_blk.write_bits_lsb(77, 7);
        //   88 ('X') => 2, 89 ('Y') => 2, 90 ('Z') => 3
        dyn_blk.write_huffman_msb(0b011, 3);
        dyn_blk.write_huffman_msb(0b011, 3);
        dyn_blk.write_huffman_msb(0b100, 3);
        //   91..256: 165 zeros = 138 + 27 via repeat 18
        dyn_blk.write_huffman_msb(0b00, 2);
        dyn_blk.write_bits_lsb(127, 7);
        dyn_blk.write_huffman_msb(0b00, 2);
        dyn_blk.write_bits_lsb(16, 7);
        //   256..=261: six 4s via literal 4 + repeat 16 (2 + 3 = 5 copies)
        dyn_blk.write_huffman_msb(0b101, 3);
        dyn_blk.write_huffman_msb(0b110, 3);
        dyn_blk.write_bits_lsb(2, 2);

        // Encode 6 distance lengths: [1, 0, 0, 0, 0, 1] via literal 1 + repeat 17 (1 + 3 = 4) + literal 1.
        dyn_blk.write_huffman_msb(0b010, 3);
        dyn_blk.write_huffman_msb(0b111, 3);
        dyn_blk.write_bits_lsb(1, 3);
        dyn_blk.write_huffman_msb(0b010, 3);

        // Resulting canonical litlen codes:
        //   88 ('X') => 00, 89 ('Y') => 01, 90 ('Z') => 100
        //   256 (EOB) => 1010, 257 => 1011, 258 (len=4) => 1100,
        //   259 => 1101, 260 => 1110, 261 (len=7) => 1111
        // Resulting canonical distance codes:
        //   0 (dist=1) => 0, 5 (dist=7..8) => 1
        dyn_blk.write_huffman_msb(0b00, 2); // 'X'
        dyn_blk.write_huffman_msb(0b01, 2); // 'Y'
        dyn_blk.write_huffman_msb(0b100, 3); // 'Z'
        dyn_blk.write_huffman_msb(0b1100, 4); // len = 4
        dyn_blk.write_huffman_msb(0b0, 1); // dist = 1 -> "XYZZZZZ"
        dyn_blk.write_huffman_msb(0b1111, 4); // len = 7
        dyn_blk.write_huffman_msb(0b1, 1); // dist sym 5 (base 7, 1 extra bit)
        dyn_blk.write_bits_lsb(0, 1); // extra = 0 => dist = 7 -> "XYZZZZZXYZZZZZ"
        dyn_blk.write_huffman_msb(0b1010, 4); // EOB

        let decoded_dyn = inflate_raw(&dyn_blk.finish(), 1024).unwrap();
        assert_eq!(decoded_dyn, b"XYZZZZZXYZZZZZ");

        // 4. Reject corrupt, reserved, oversubscribed, out-of-window, and truncated streams.
        assert!(inflate_raw(&[], 1024).is_err());
        // Reserved BTYPE == 3 (BFINAL = 1, BTYPE = 3).
        assert!(inflate_raw(&[0b0000_0111], 1024).is_err());
        // Stored block with invalid LEN != !NLEN.
        assert!(inflate_raw(&[0x01, 0x03, 0x00, 0x00, 0x00, b'a', b'b', b'c'], 1024).is_err());
        // Truncated fixed-Huffman block (literal 'A', missing EOB).
        let mut trunc_fixed = TestDeflateBitWriter::new();
        trunc_fixed.write_bits_lsb(1, 1);
        trunc_fixed.write_bits_lsb(1, 2);
        write_fixed_litlen(&mut trunc_fixed, u16::from(b'A'));
        assert!(inflate_raw(&trunc_fixed.finish(), 1024).is_err());
        // Valid stored stream exceeding max_output bound.
        let mut small_bound = TestDeflateBitWriter::new();
        small_bound.write_bits_lsb(1, 1);
        small_bound.write_bits_lsb(0, 2);
        small_bound.write_bytes_aligned(&5u16.to_le_bytes());
        small_bound.write_bytes_aligned(&(!5u16).to_le_bytes());
        small_bound.write_bytes_aligned(b"12345");
        assert!(inflate_raw(&small_bound.finish(), 4).is_err());
        // Valid fixed-Huffman LZ77 stream exceeding max_output bound.
        let mut fixed_bound = TestDeflateBitWriter::new();
        fixed_bound.write_bits_lsb(1, 1);
        fixed_bound.write_bits_lsb(1, 2);
        write_fixed_litlen(&mut fixed_bound, u16::from(b'A'));
        write_fixed_litlen(&mut fixed_bound, 265); // len = 12
        fixed_bound.write_bits_lsb(1, 1);
        fixed_bound.write_huffman_msb(0, 5); // dist = 1
        write_fixed_litlen(&mut fixed_bound, 256);
        assert!(inflate_raw(&fixed_bound.finish(), 10).is_err());
        // Invalid literal/length symbol 286 in fixed Huffman block.
        let mut bad_litlen = TestDeflateBitWriter::new();
        bad_litlen.write_bits_lsb(1, 1);
        bad_litlen.write_bits_lsb(1, 2);
        write_fixed_litlen(&mut bad_litlen, 286);
        assert!(inflate_raw(&bad_litlen.finish(), 1024).is_err());
        // Invalid distance symbol 30 in fixed Huffman block.
        let mut bad_dist = TestDeflateBitWriter::new();
        bad_dist.write_bits_lsb(1, 1);
        bad_dist.write_bits_lsb(1, 2);
        write_fixed_litlen(&mut bad_dist, u16::from(b'A'));
        write_fixed_litlen(&mut bad_dist, 257); // len = 3
        bad_dist.write_huffman_msb(30, 5);
        assert!(inflate_raw(&bad_dist.finish(), 1024).is_err());
        // Out-of-window back-reference (distance = 1 on empty output).
        let mut bad_window = TestDeflateBitWriter::new();
        bad_window.write_bits_lsb(1, 1);
        bad_window.write_bits_lsb(1, 2);
        write_fixed_litlen(&mut bad_window, 257);
        bad_window.write_huffman_msb(0, 5);
        assert!(inflate_raw(&bad_window.finish(), 1024).is_err());
        // Oversubscribed and empty Huffman trees.
        assert!(HuffmanTable::from_lengths(&[1, 1, 1]).is_err());
        assert!(HuffmanTable::from_lengths(&[0, 0, 0]).is_err());
    }

    #[test]
    fn threemf_import_supports_deflate_compressed_archives() {
        use crate::threemf::{ThreeMfUnit, to_3mf};

        let base = make_box([2.0, 2.0, 2.0]);
        let edge = *base.edges.keys().next().unwrap();
        let bevel_plan = plan(&base, &Operation::Bevel { edge, width: 0.25 }).unwrap();
        let beveled = evaluate_reference(&bevel_plan).unwrap();

        let stored_3mf = to_3mf(&beveled, "deflated_box", ThreeMfUnit::Millimeter).unwrap();
        let stored_report = import_3mf(&stored_3mf, &ImportOptions::default()).unwrap();

        let xml_owned = extract_3mf_model_xml(&stored_3mf).unwrap().into_owned();
        let xml_bytes = xml_owned.as_bytes();
        let crc = crc32_ieee(xml_bytes);
        let compressed = test_deflate_fixed_lz77(xml_bytes);
        assert!(
            compressed.len() < xml_bytes.len(),
            "expected fixed-Huffman LZ77 stream to compress 3MF XML ({} >= {})",
            compressed.len(),
            xml_bytes.len()
        );

        // 1. Standard DEFLATE (method = 8) 3MF archive without data descriptor.
        let deflate_zip = test_build_zip_single_entry(
            b"3D/3dmodel.model",
            &compressed,
            xml_bytes.len() as u32,
            crc,
            THREEMF_ZIP_METHOD_DEFLATE,
            false,
        );
        let direct_report = import_3mf(&deflate_zip, &ImportOptions::default()).unwrap();
        assert_eq!(direct_report.format, "3mf");
        assert!(direct_report.stats.is_closed_solid);
        assert_eq!(direct_report.stats.euler_characteristic, 2);
        assert_eq!(direct_report.stats.boundary_edges, 0);
        assert_eq!(direct_report.stats.self_intersections, 0);
        assert_eq!(direct_report.mesh, stored_report.mesh);

        // 2. DEFLATE (method = 8) 3MF archive with data-descriptor flag 0x0008 and zeroed local sizes.
        let dd_zip = test_build_zip_single_entry(
            b"3D/3dmodel.model",
            &compressed,
            xml_bytes.len() as u32,
            crc,
            THREEMF_ZIP_METHOD_DEFLATE,
            true,
        );
        let auto_report = import_bytes(&dd_zip, None, &ImportOptions::default()).unwrap();
        assert_eq!(auto_report.format, "3mf");
        assert!(auto_report.stats.is_closed_solid);
        assert_eq!(auto_report.stats.euler_characteristic, 2);
        assert_eq!(auto_report.stats.boundary_edges, 0);
        assert_eq!(auto_report.stats.self_intersections, 0);
        assert_eq!(auto_report.mesh, stored_report.mesh);

        // 3. Reject unsupported compression methods, wrong CRC, and wrong uncompressed size.
        let unsupported_zip = test_build_zip_single_entry(
            b"3D/3dmodel.model",
            &compressed,
            xml_bytes.len() as u32,
            crc,
            9, // Deflate64 (unsupported)
            false,
        );
        assert!(import_3mf(&unsupported_zip, &ImportOptions::default()).is_err());

        let bad_crc_zip = test_build_zip_single_entry(
            b"3D/3dmodel.model",
            &compressed,
            xml_bytes.len() as u32,
            crc ^ 0x0000_0001,
            THREEMF_ZIP_METHOD_DEFLATE,
            true,
        );
        assert!(import_3mf(&bad_crc_zip, &ImportOptions::default()).is_err());

        let bad_size_zip = test_build_zip_single_entry(
            b"3D/3dmodel.model",
            &compressed,
            (xml_bytes.len() as u32) + 1,
            crc,
            THREEMF_ZIP_METHOD_DEFLATE,
            true,
        );
        assert!(import_3mf(&bad_size_zip, &ImportOptions::default()).is_err());
    }
}
