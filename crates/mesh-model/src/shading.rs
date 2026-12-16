//! Derived area-weighted split corner normals. Flat triangles remain faceted;
//! Smooth triangles join only through smooth faces and zero-crease edges.
use super::*;
use std::collections::{HashMap, HashSet};

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum FaceShading {
    #[default]
    Flat,
    Smooth,
}
impl FaceShading {
    pub fn is_flat(&self) -> bool {
        *self == Self::Flat
    }
}

#[derive(Clone, Copy)]
enum EdgeIncidence {
    One(usize),
    Two(usize, usize),
    Many,
}

pub fn corner_normals(m: &PolyMesh) -> Result<Vec<[[f32; 3]; 3]>, ModelError> {
    let (normals, _) = corner_normals_with_face_triangles(m)?;
    Ok(normals)
}

/// Derive shading normals and per-face corner-index triangles in a single
/// triangulation pass. Triangle order matches `m.faces` (`BTreeMap` order) and
/// `face_triangles`, so exporters need not triangulate the mesh again.
#[allow(clippy::type_complexity)]
pub fn corner_normals_with_face_triangles(
    m: &PolyMesh,
) -> Result<(Vec<[[f32; 3]; 3]>, Vec<(FaceId, [usize; 3])>), ModelError> {
    let est_tris: usize = m
        .faces
        .values()
        .map(|f| f.vertices.len().saturating_sub(2) + 2 * f.hole_starts.len())
        .sum();
    let all_flat = m.faces.values().all(|f| f.shading == FaceShading::Flat);
    let mut face_tris = Vec::with_capacity(est_tris);
    if all_flat {
        let mut out = Vec::with_capacity(est_tris);
        for (&id, f) in &m.faces {
            if f.corner_uvs.len() != f.vertices.len() {
                return Err(invalid("corner attribute count"));
            }
            for tri in face_triangles(m, f)? {
                let p = tri.map(|c| m.vertices[&f.vertices[c]]);
                let normal = cross(sub(p[1], p[0]), sub(p[2], p[0]));
                let length = dot(normal, normal).sqrt();
                let unit = normal.map(|v| (v / length) as f32);
                out.push([unit; 3]);
                face_tris.push((id, tri));
            }
        }
        return Ok((out, face_tris));
    }
    let mut tri_vids = Vec::with_capacity(est_tris);
    let mut tri_smooth = Vec::with_capacity(est_tris);
    let mut normals = Vec::with_capacity(est_tris);
    for (&id, f) in &m.faces {
        if f.corner_uvs.len() != f.vertices.len() {
            return Err(invalid("corner attribute count"));
        }
        let is_smooth = f.shading == FaceShading::Smooth;
        for tri in face_triangles(m, f)? {
            let vids = tri.map(|c| f.vertices[c]);
            let p = vids.map(|v| m.vertices[&v]);
            normals.push(cross(sub(p[1], p[0]), sub(p[2], p[0])));
            tri_vids.push(vids);
            tri_smooth.push(is_smooth);
            face_tris.push((id, tri));
        }
    }
    let out = smooth_corner_normals(m, &tri_vids, &tri_smooth, &normals);
    Ok((out, face_tris))
}

/// Derive shading normals and their matching triangulation from one immutable mesh.
/// Normal triangle and corner order exactly matches the returned triangulation.
#[allow(clippy::type_complexity)]
pub fn triangulate_with_corner_normals(
    m: &PolyMesh,
) -> Result<(Triangulation, Vec<[[f32; 3]; 3]>), ModelError> {
    let t = triangulate(m)?;
    let normals = corner_normals_for_triangulation(m, &t);
    Ok((t, normals))
}

fn corner_normals_for_triangulation(m: &PolyMesh, t: &Triangulation) -> Vec<[[f32; 3]; 3]> {
    let n = t.mesh.triangles.len();
    if m.faces.values().all(|f| f.shading == FaceShading::Flat) {
        let mut out = Vec::with_capacity(n);
        for tri in &t.mesh.triangles {
            let p = tri.map(|j| t.mesh.positions[j as usize]);
            let normal = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            let length = dot(normal, normal).sqrt();
            let unit = normal.map(|v| (v / length) as f32);
            out.push([unit; 3]);
        }
        return out;
    }
    let mut tri_vids = Vec::with_capacity(n);
    let mut tri_smooth = Vec::with_capacity(n);
    let mut normals = Vec::with_capacity(n);
    for (i, tri) in t.mesh.triangles.iter().enumerate() {
        let p = tri.map(|j| t.mesh.positions[j as usize]);
        normals.push(cross(sub(p[1], p[0]), sub(p[2], p[0])));
        tri_vids.push(tri.map(|j| t.vertex_ids[j as usize]));
        tri_smooth.push(m.faces[&t.triangle_faces[i]].shading == FaceShading::Smooth);
    }
    smooth_corner_normals(m, &tri_vids, &tri_smooth, &normals)
}

fn smooth_corner_normals(
    m: &PolyMesh,
    tri_vids: &[[VertexId; 3]],
    tri_smooth: &[bool],
    normals: &[[f64; 3]],
) -> Vec<[[f32; 3]; 3]> {
    let n = tri_vids.len();
    let mut links = vec![[usize::MAX; 3]; n];
    let mut link_len = vec![0u8; n];
    let mut sharp = HashSet::new();
    for e in m.edges.values() {
        if e.crease > 0. {
            sharp.insert(key(e.vertices));
        }
    }
    let mut edges = HashMap::<[VertexId; 2], EdgeIncidence>::with_capacity(n * 2);
    for (i, vids) in tri_vids.iter().enumerate() {
        for k in 0..3 {
            let edge_key = key([vids[k], vids[(k + 1) % 3]]);
            edges
                .entry(edge_key)
                .and_modify(|inc| {
                    *inc = match *inc {
                        EdgeIncidence::One(first) => EdgeIncidence::Two(first, i),
                        EdgeIncidence::Two(_, _) | EdgeIncidence::Many => EdgeIncidence::Many,
                    };
                })
                .or_insert(EdgeIncidence::One(i));
        }
    }
    for (edge, inc) in edges {
        if let EdgeIncidence::Two(a, b) = inc
            && !sharp.contains(&edge)
            && tri_smooth[a]
            && tri_smooth[b]
        {
            let la = link_len[a] as usize;
            links[a][la] = b;
            link_len[a] = (la + 1) as u8;
            let lb = link_len[b] as usize;
            links[b][lb] = a;
            link_len[b] = (lb + 1) as u8;
        }
    }
    let mut out = vec![[[0.; 3]; 3]; n];
    let mut done = vec![0u8; n];
    let mut visited = vec![0u32; n];
    let mut stamp = 0u32;
    let mut reached = Vec::with_capacity(16);
    let mut pending = Vec::with_capacity(16);
    for (i, vids) in tri_vids.iter().enumerate() {
        for (k, &vertex) in vids.iter().enumerate() {
            if done[i] & (1 << k) != 0 {
                continue;
            }
            stamp = stamp.wrapping_add(1);
            if stamp == 0 {
                visited.fill(0);
                stamp = 1;
            }
            reached.clear();
            pending.clear();
            visited[i] = stamp;
            reached.push(i);
            pending.push(i);
            while let Some(current) = pending.pop() {
                let len = link_len[current] as usize;
                for &next in &links[current][..len] {
                    if visited[next] != stamp && tri_vids[next].contains(&vertex) {
                        visited[next] = stamp;
                        reached.push(next);
                        pending.push(next);
                    }
                }
            }
            if reached.len() > 1 {
                reached.sort_unstable();
            }
            let mut sum = [0.0f64; 3];
            for &j in &reached {
                sum[0] += normals[j][0];
                sum[1] += normals[j][1];
                sum[2] += normals[j][2];
            }
            let length = dot(sum, sum).sqrt();
            let normal = if length > 0. && length.is_finite() {
                sum.map(|v| (v / length) as f32)
            } else {
                let length = dot(normals[i], normals[i]).sqrt();
                normals[i].map(|v| (v / length) as f32)
            };
            for &j in &reached {
                for (c, &v) in tri_vids[j].iter().enumerate() {
                    if v == vertex {
                        out[j][c] = normal;
                        done[j] |= 1 << c;
                    }
                }
            }
        }
    }
    out
}
