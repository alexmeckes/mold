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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutoSmoothPlan {
    pub smooth_faces: Vec<FaceId>,
    pub sharp_edges: Vec<EdgeId>,
    pub soft_edges: Vec<EdgeId>,
}

/// Classify edges touching `faces` into sharp vs. soft creases based on face
/// dihedral angle (`angle_degrees`), material boundaries, and non-manifold or
/// boundary incidence.
pub fn auto_smooth_edges(
    mesh: &PolyMesh,
    faces: &[FaceId],
    angle_degrees: f32,
) -> Result<AutoSmoothPlan, ModelError> {
    if !angle_degrees.is_finite() || !(0.0..=180.0).contains(&angle_degrees) {
        return Err(invalid(
            "auto-smooth angle_degrees must be finite and in 0..=180",
        ));
    }
    if faces.is_empty() {
        return Err(invalid("auto-smooth requires at least one face"));
    }
    let mut smooth_set = BTreeSet::new();
    for &fid in faces {
        if !mesh.faces.contains_key(&fid) {
            return Err(invalid("unknown face id in auto_smooth_edges"));
        }
        smooth_set.insert(fid);
    }
    let smooth_faces: Vec<FaceId> = smooth_set.iter().copied().collect();

    let mut face_normals = BTreeMap::<FaceId, [f64; 3]>::new();
    let mut edge_faces = BTreeMap::<[VertexId; 2], Vec<FaceId>>::new();
    for (&fid, face) in &mesh.faces {
        let mut n = [0.0_f64; 3];
        for tri in face_triangles(mesh, face)? {
            let a = mesh
                .vertices
                .get(&face.vertices[tri[0]])
                .copied()
                .ok_or_else(|| invalid("missing face vertex"))?;
            let b = mesh
                .vertices
                .get(&face.vertices[tri[1]])
                .copied()
                .ok_or_else(|| invalid("missing face vertex"))?;
            let c = mesh
                .vertices
                .get(&face.vertices[tri[2]])
                .copied()
                .ok_or_else(|| invalid("missing face vertex"))?;
            let cr = cross(sub(b, a), sub(c, a));
            n[0] += cr[0];
            n[1] += cr[1];
            n[2] += cr[2];
        }
        let len = dot(n, n).sqrt();
        if !len.is_finite() || len <= 1e-20 {
            return Err(invalid("degenerate face normal in auto_smooth_edges"));
        }
        face_normals.insert(fid, n.map(|x| x / len));
        face.for_each_boundary_edge(|pair| {
            edge_faces.entry(key(pair)).or_default().push(fid);
        })?;
    }

    let cos_threshold = f64::from(angle_degrees).to_radians().cos();
    let mut sharp_edges = Vec::new();
    let mut soft_edges = Vec::new();
    for (&eid, edge) in &mesh.edges {
        let Some(incident) = edge_faces.get(&key(edge.vertices)) else {
            continue;
        };
        if !incident.iter().any(|fid| smooth_set.contains(fid)) {
            continue;
        }
        let is_sharp = if incident.len() != 2 {
            true
        } else {
            let f0 = incident[0];
            let f1 = incident[1];
            mesh.faces[&f0].material != mesh.faces[&f1].material
                || dot(face_normals[&f0], face_normals[&f1]).clamp(-1.0, 1.0) < cos_threshold
        };
        if is_sharp {
            sharp_edges.push(eid);
        } else {
            soft_edges.push(eid);
        }
    }

    Ok(AutoSmoothPlan {
        smooth_faces,
        sharp_edges,
        soft_edges,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit_face_normal(mesh: &PolyMesh, fid: FaceId) -> [f64; 3] {
        let face = &mesh.faces[&fid];
        let mut n = [0.0_f64; 3];
        for tri in face_triangles(mesh, face).unwrap() {
            let a = mesh.vertices[&face.vertices[tri[0]]];
            let b = mesh.vertices[&face.vertices[tri[1]]];
            let c = mesh.vertices[&face.vertices[tri[2]]];
            let cr = cross(sub(b, a), sub(c, a));
            n[0] += cr[0];
            n[1] += cr[1];
            n[2] += cr[2];
        }
        let len = dot(n, n).sqrt();
        n.map(|x| x / len)
    }

    #[test]
    fn auto_smooth_beveled_box_splits_90_deg_and_smooths_arcs() {
        let box_mesh = evaluate_reference(
            &crate::plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Box {
                    size: [2.0, 2.0, 2.0],
                }),
            )
            .unwrap(),
        )
        .unwrap();
        let vertical_edges: Vec<EdgeId> = box_mesh
            .edges
            .iter()
            .filter(|(_, e)| {
                let a = box_mesh.vertices[&e.vertices[0]];
                let b = box_mesh.vertices[&e.vertices[1]];
                (a[0] - b[0]).abs() < 1e-4
                    && (a[1] - b[1]).abs() < 1e-4
                    && (a[2] - b[2]).abs() > 0.5
            })
            .map(|(&id, _)| id)
            .collect();
        assert_eq!(vertical_edges.len(), 4);

        let mut mesh = evaluate_reference(
            &crate::game::plan(
                &box_mesh,
                &crate::game::GameOperation::PrismaticFillet {
                    edges: vertical_edges,
                    width: 0.3,
                    segments: 4,
                },
            )
            .unwrap(),
        )
        .unwrap();

        let all_faces: Vec<FaceId> = mesh.faces.keys().copied().collect();
        let plan = auto_smooth_edges(&mesh, &all_faces, 35.0).unwrap();

        assert_eq!(plan.smooth_faces, all_faces);
        assert!(
            !plan.soft_edges.is_empty(),
            "expected rounded-arc edges to be soft"
        );
        assert!(
            !plan.sharp_edges.is_empty(),
            "expected 90-degree cap edges to be sharp"
        );
        assert_eq!(
            plan.soft_edges.len() + plan.sharp_edges.len(),
            mesh.edges.len()
        );

        // Every soft edge must be vertical (rounded arc) and every sharp edge horizontal (90 deg).
        for &eid in &plan.soft_edges {
            let e = &mesh.edges[&eid];
            let a = mesh.vertices[&e.vertices[0]];
            let b = mesh.vertices[&e.vertices[1]];
            assert!(
                (a[2] - b[2]).abs() > 0.5,
                "soft edge should lie along a vertical rounded arc: {a:?}..{b:?}"
            );
        }
        for &eid in &plan.sharp_edges {
            let e = &mesh.edges[&eid];
            let a = mesh.vertices[&e.vertices[0]];
            let b = mesh.vertices[&e.vertices[1]];
            assert!(
                (a[2] - b[2]).abs() < 1e-4,
                "sharp edge should lie along a 90-degree cap rim: {a:?}..{b:?}"
            );
        }

        // Apply the AutoSmoothPlan to the mesh.
        for &fid in &plan.smooth_faces {
            mesh.faces.get_mut(&fid).unwrap().shading = FaceShading::Smooth;
        }
        for &eid in &plan.sharp_edges {
            mesh.edges.get_mut(&eid).unwrap().crease = 1.0;
        }
        for &eid in &plan.soft_edges {
            mesh.edges.get_mut(&eid).unwrap().crease = 0.0;
        }

        let (normals, face_tris) = corner_normals_with_face_triangles(&mesh).unwrap();
        let mut corner_normal_map = BTreeMap::<(FaceId, VertexId), [f32; 3]>::new();
        for (tri_normals, &(fid, tri)) in normals.iter().zip(&face_tris) {
            let face = &mesh.faces[&fid];
            for (k, &corner) in tri.iter().enumerate() {
                corner_normal_map.insert((fid, face.vertices[corner]), tri_normals[k]);
            }
        }

        let mut edge_faces = BTreeMap::<[VertexId; 2], Vec<FaceId>>::new();
        for (&fid, face) in &mesh.faces {
            face.for_each_boundary_edge(|pair| {
                edge_faces.entry(key(pair)).or_default().push(fid);
            })
            .unwrap();
        }

        // Across soft rounded-arc edges, adjacent faces share averaged smooth normals
        // that differ from each face's own flat normal.
        let mut checked_soft = 0usize;
        let mut interior_arc_averaged = 0usize;
        for &eid in &plan.soft_edges {
            let e = &mesh.edges[&eid];
            let inc = &edge_faces[&key(e.vertices)];
            assert_eq!(inc.len(), 2);
            let (f0, f1) = (inc[0], inc[1]);
            let flat0 = unit_face_normal(&mesh, f0);
            let flat1 = unit_face_normal(&mesh, f1);
            for &vid in &e.vertices {
                let n0 = corner_normal_map[&(f0, vid)];
                let n1 = corner_normal_map[&(f1, vid)];
                let same_dot = dot(n0.map(f64::from), n1.map(f64::from));
                assert!(
                    same_dot > 0.9999,
                    "soft arc edge must yield matching averaged normals, got dot={same_dot}"
                );
                let d0 = dot(n0.map(f64::from), flat0);
                let d1 = dot(n1.map(f64::from), flat1);
                assert!(
                    d0.min(d1) < 0.995,
                    "averaged arc normal must deviate from flat face normals, got d0={d0}, d1={d1}"
                );
                if d0 < 0.995 && d1 < 0.995 {
                    interior_arc_averaged += 1;
                }
                checked_soft += 1;
            }
        }
        assert!(checked_soft > 0);
        assert!(interior_arc_averaged > 0);

        // Across 90-degree sharp edges, cap and side/arc normals stay split (orthogonal).
        let mut checked_sharp = 0usize;
        for &eid in &plan.sharp_edges {
            let e = &mesh.edges[&eid];
            let inc = &edge_faces[&key(e.vertices)];
            assert_eq!(inc.len(), 2);
            let (f0, f1) = (inc[0], inc[1]);
            for &vid in &e.vertices {
                let n0 = corner_normal_map[&(f0, vid)];
                let n1 = corner_normal_map[&(f1, vid)];
                let split_dot = dot(n0.map(f64::from), n1.map(f64::from)).abs();
                assert!(
                    split_dot < 1e-3,
                    "90-degree sharp edge must split normals, got |dot|={split_dot}"
                );
                checked_sharp += 1;
            }
        }
        assert!(checked_sharp > 0);

        // Input validation guards.
        assert!(auto_smooth_edges(&mesh, &[], 35.0).is_err());
        assert!(auto_smooth_edges(&mesh, &[FaceId(999_999)], 35.0).is_err());
        assert!(auto_smooth_edges(&mesh, &all_faces, -1.0).is_err());
        assert!(auto_smooth_edges(&mesh, &all_faces, 181.0).is_err());
        assert!(auto_smooth_edges(&mesh, &all_faces, f32::NAN).is_err());
    }
}
