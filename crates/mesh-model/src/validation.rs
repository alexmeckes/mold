//! Polygon projection, deterministic triangulation, and topology/geometry validation.
use crate::fast_hash::{self, FastHashMap, VertexLookup};
use crate::{
    FaceId, ModelError, PolyFace, PolyMesh, VertexId, cross, dot, invalid, key, profile, quad,
    spatial, sub, topology_ids, unsupported,
};
use std::collections::BTreeSet;

pub(crate) fn face_projection(
    m: &PolyMesh,
    f: &PolyFace,
) -> Result<(Vec<[f32; 2]>, f64), ModelError> {
    let ranges = f.ring_ranges()?;
    let outer_end = ranges[0].end;
    let p = f
        .vertices
        .iter()
        .map(|v| {
            m.vertices
                .get(v)
                .copied()
                .ok_or_else(|| invalid("missing face vertex"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let origin = p[0];
    let mut normal = [0.; 3];
    for i in 1..outer_end - 1 {
        let n = cross(sub(p[i], origin), sub(p[i + 1], origin));
        for k in 0..3 {
            normal[k] += n[k];
        }
    }
    let length = dot(normal, normal).sqrt();
    if length == 0. || !length.is_finite() {
        return Err(invalid("degenerate polygon"));
    }
    normal = normal.map(|x| x / length);
    let extent = p
        .iter()
        .map(|&p| dot(sub(p, origin), sub(p, origin)).sqrt())
        .fold(0., f64::max);
    if p.iter()
        .any(|&p| dot(sub(p, origin), normal).abs() > extent.max(1e-20) * 1e-5)
    {
        return Err(unsupported("nonplanar polygon"));
    }
    let drop = (0..3)
        .max_by(|&a, &b| normal[a].abs().total_cmp(&normal[b].abs()))
        .unwrap();
    let axes = match drop {
        0 => [1, 2],
        1 => [2, 0],
        _ => [0, 1],
    };
    let projected = p
        .iter()
        .map(|p| [p[axes[0]], p[axes[1]]])
        .collect::<Vec<_>>();
    let area = (0..outer_end)
        .map(|i| {
            let a = projected[i];
            let b = projected[(i + 1) % outer_end];
            let origin = projected[0];
            (f64::from(a[0]) - f64::from(origin[0])) * (f64::from(b[1]) - f64::from(origin[1]))
                - (f64::from(a[1]) - f64::from(origin[1]))
                    * (f64::from(b[0]) - f64::from(origin[0]))
        })
        .sum::<f64>();
    if area == 0. {
        return Err(invalid("zero polygon area"));
    }
    Ok((projected, area.signum()))
}

pub(crate) fn orient(a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> i8 {
    mesh_core::orient2d_filtered(a, b, c).unwrap_or(0)
}

pub(crate) fn on_segment(a: [f32; 2], b: [f32; 2], p: [f32; 2]) -> bool {
    orient(a, b, p) == 0 && (0..2).all(|k| p[k] >= a[k].min(b[k]) && p[k] <= a[k].max(b[k]))
}

#[inline]
fn intersect_with_orients(
    a: [f32; 2],
    b: [f32; 2],
    c: [f32; 2],
    d: [f32; 2],
    [x, y, z, w]: [i8; 4],
) -> bool {
    if a[0].max(b[0]) < c[0].min(d[0])
        || c[0].max(d[0]) < a[0].min(b[0])
        || a[1].max(b[1]) < c[1].min(d[1])
        || c[1].max(d[1]) < a[1].min(b[1])
    {
        return false;
    }
    let in_box = |p: [f32; 2], q: [f32; 2], r: [f32; 2]| {
        r[0] >= p[0].min(q[0])
            && r[0] <= p[0].max(q[0])
            && r[1] >= p[1].min(q[1])
            && r[1] <= p[1].max(q[1])
    };
    (x * y < 0 && z * w < 0)
        || (x == 0 && in_box(a, b, c))
        || (y == 0 && in_box(a, b, d))
        || (z == 0 && in_box(c, d, a))
        || (w == 0 && in_box(c, d, b))
}

pub(crate) fn intersect(a: [f32; 2], b: [f32; 2], c: [f32; 2], d: [f32; 2]) -> bool {
    if a[0].max(b[0]) < c[0].min(d[0])
        || c[0].max(d[0]) < a[0].min(b[0])
        || a[1].max(b[1]) < c[1].min(d[1])
        || c[1].max(d[1]) < a[1].min(b[1])
    {
        return false;
    }
    intersect_with_orients(
        a,
        b,
        c,
        d,
        [
            orient(a, b, c),
            orient(a, b, d),
            orient(c, d, a),
            orient(c, d, b),
        ],
    )
}

/// Recognize the complete oriented incidence of one triangle or a split quad.
/// The general boundary audit handles every other triangle list.
fn simple_face_boundary(corners: usize, triangles: &[[usize; 3]]) -> bool {
    fn same_winding(triangle: [usize; 3], [a, b, c]: [usize; 3]) -> bool {
        triangle == [a, b, c] || triangle == [b, c, a] || triangle == [c, a, b]
    }
    match (corners, triangles) {
        (3, &[triangle]) => same_winding(triangle, [0, 1, 2]),
        (4, &[first, second]) => (0..4).any(|a| {
            let b = (a + 1) % 4;
            let c = (a + 2) % 4;
            let d = (a + 3) % 4;
            same_winding(first, [a, b, c]) && same_winding(second, [a, c, d])
        }),
        _ => false,
    }
}

/// Zero-allocation triangulation fast-path for simple 3-vertex hole-free faces.
/// Preserves exact projection, error messages, and cyclic corner rotation.
fn simple_triangle_corners(p: [[f32; 3]; 3]) -> Result<[usize; 3], ModelError> {
    let origin = p[0];
    let d1 = sub(p[1], origin);
    let d2 = sub(p[2], origin);
    let mut normal = cross(d1, d2);
    let length = dot(normal, normal).sqrt();
    if length == 0. || !length.is_finite() {
        return Err(invalid("degenerate polygon"));
    }
    normal = normal.map(|x| x / length);
    let extent = dot(d1, d1).max(dot(d2, d2)).sqrt();
    let limit = extent.max(1e-20) * 1e-5;
    if dot(d1, normal).abs() > limit || dot(d2, normal).abs() > limit {
        return Err(unsupported("nonplanar polygon"));
    }
    let a0 = normal[0].abs();
    let a1 = normal[1].abs();
    let a2 = normal[2].abs();
    let mut drop = 0usize;
    let mut best = a0;
    if a1.total_cmp(&best).is_ge() {
        drop = 1;
        best = a1;
    }
    if a2.total_cmp(&best).is_ge() {
        drop = 2;
    }
    let axes = match drop {
        0 => [1, 2],
        1 => [2, 0],
        _ => [0, 1],
    };
    let q = [
        [p[0][axes[0]], p[0][axes[1]]],
        [p[1][axes[0]], p[1][axes[1]]],
        [p[2][axes[0]], p[2][axes[1]]],
    ];
    let area = (f64::from(q[1][0]) - f64::from(q[0][0]))
        * (f64::from(q[2][1]) - f64::from(q[0][1]))
        - (f64::from(q[1][1]) - f64::from(q[0][1])) * (f64::from(q[2][0]) - f64::from(q[0][0]));
    if area == 0. {
        return Err(invalid("zero polygon area"));
    }
    if q[0] == q[1] || q[1] == q[2] || q[2] == q[0] {
        return Err(invalid("zero-length profile edge"));
    }
    let o = orient(q[0], q[1], q[2]);
    if o == 0 {
        return Err(invalid("profile loop has a degenerate extreme corner"));
    }
    if area > 0. {
        if o <= 0 {
            return Err(invalid("degenerate final profile triangle"));
        }
        Ok([0, 1, 2])
    } else {
        if o >= 0 {
            return Err(invalid("degenerate final profile triangle"));
        }
        Ok([2, 0, 1])
    }
}

/// Zero-allocation triangulation fast-path for simple 4-vertex hole-free planar faces.
/// Matches `face_projection` + `profile::triangulate_boundaries` error checks and ear order.
fn simple_quad_corners(p: [[f32; 3]; 4]) -> Result<[[usize; 3]; 2], ModelError> {
    let origin = p[0];
    let d1 = sub(p[1], origin);
    let d2 = sub(p[2], origin);
    let d3 = sub(p[3], origin);
    let n1 = cross(d1, d2);
    let n2 = cross(d2, d3);
    let mut normal = [n1[0] + n2[0], n1[1] + n2[1], n1[2] + n2[2]];
    let length = dot(normal, normal).sqrt();
    if length == 0. || !length.is_finite() {
        return Err(invalid("degenerate polygon"));
    }
    normal = normal.map(|x| x / length);
    let extent = dot(d1, d1).max(dot(d2, d2)).max(dot(d3, d3)).sqrt();
    let limit = extent.max(1e-20) * 1e-5;
    if dot(d1, normal).abs() > limit
        || dot(d2, normal).abs() > limit
        || dot(d3, normal).abs() > limit
    {
        return Err(unsupported("nonplanar polygon"));
    }
    let a0 = normal[0].abs();
    let a1 = normal[1].abs();
    let a2 = normal[2].abs();
    let mut drop = 0usize;
    let mut best = a0;
    if a1.total_cmp(&best).is_ge() {
        drop = 1;
        best = a1;
    }
    if a2.total_cmp(&best).is_ge() {
        drop = 2;
    }
    let axes = match drop {
        0 => [1, 2],
        1 => [2, 0],
        _ => [0, 1],
    };
    let q = [
        [p[0][axes[0]], p[0][axes[1]]],
        [p[1][axes[0]], p[1][axes[1]]],
        [p[2][axes[0]], p[2][axes[1]]],
        [p[3][axes[0]], p[3][axes[1]]],
    ];
    let o0 = f64::from(q[0][0]);
    let o1 = f64::from(q[0][1]);
    let area = ((f64::from(q[1][0]) - o0) * (f64::from(q[2][1]) - o1)
        - (f64::from(q[1][1]) - o1) * (f64::from(q[2][0]) - o0))
        + ((f64::from(q[2][0]) - o0) * (f64::from(q[3][1]) - o1)
            - (f64::from(q[2][1]) - o1) * (f64::from(q[3][0]) - o0));
    if area == 0. {
        return Err(invalid("zero polygon area"));
    }
    // Exact check order matching `profile::check`.
    if q[0] == q[1] {
        return Err(invalid("zero-length profile edge"));
    }
    // Compute the 4 canonical exact orientation signs once and derive all
    // intersection, extreme-corner, and ear-clipping checks from them.
    let o012 = orient(q[0], q[1], q[2]);
    let o013 = orient(q[0], q[1], q[3]);
    let o230 = orient(q[2], q[3], q[0]);
    let o231 = orient(q[2], q[3], q[1]);
    if intersect_with_orients(q[0], q[1], q[2], q[3], [o012, o013, o230, o231]) {
        return Err(invalid("self-crossing or touching profile loop"));
    }
    if q[1] == q[2] {
        return Err(invalid("zero-length profile edge"));
    }
    if intersect_with_orients(q[1], q[2], q[3], q[0], [o231, o012, o013, o230]) {
        return Err(invalid("self-crossing or touching profile loop"));
    }
    if q[2] == q[3] || q[3] == q[0] {
        return Err(invalid("zero-length profile edge"));
    }
    let ext = (0..4)
        .min_by(|&a, &b| {
            if q[a][0] == q[b][0] {
                q[a][1].total_cmp(&q[b][1])
            } else {
                q[a][0].total_cmp(&q[b][0])
            }
        })
        .unwrap();
    // corner_sign[v] == orient(q[(v + 3) % 4], q[v], q[(v + 1) % 4])
    let corner_sign = [o013, o012, o231, o230];
    if corner_sign[ext] == 0 {
        return Err(invalid("profile loop has a degenerate extreme corner"));
    }
    let (poly, s) = if area < 0. {
        ([3usize, 2, 1, 0], -1i8)
    } else {
        ([0usize, 1, 2, 3], 1i8)
    };
    for k in 0..4 {
        let a = poly[(k + 3) % 4];
        let b = poly[k];
        let c = poly[(k + 1) % 4];
        let d = poly[(k + 2) % 4];
        if s * corner_sign[b] <= 0 {
            continue;
        }
        let contains = q[d] != q[a]
            && q[d] != q[b]
            && q[d] != q[c]
            && s * corner_sign[a] >= 0
            && s * corner_sign[c] >= 0
            && -s * corner_sign[d] >= 0;
        if !contains {
            let mut t0 = [a, b, c];
            let mut t1 = match k {
                0 => [poly[1], poly[2], poly[3]],
                1 => [poly[0], poly[2], poly[3]],
                2 => [poly[0], poly[1], poly[3]],
                _ => [poly[0], poly[1], poly[2]],
            };
            if s * corner_sign[d] <= 0 {
                return Err(invalid("degenerate final profile triangle"));
            }
            if area < 0. {
                t0.swap(1, 2);
                t1.swap(1, 2);
            }
            return Ok([t0, t1]);
        }
    }
    Err(unsupported(
        "hole triangulation could not find a nondegenerate ear",
    ))
}

pub fn face_triangles(m: &PolyMesh, f: &PolyFace) -> Result<Vec<[usize; 3]>, ModelError> {
    if let Some(diagonal) = f.quad_diagonal {
        return quad::triangles(m, f, diagonal);
    }
    if f.hole_starts.is_empty() && f.hole_names.is_empty() {
        if f.vertices.len() == 3 {
            let p = [
                *m.vertices
                    .get(&f.vertices[0])
                    .ok_or_else(|| invalid("missing face vertex"))?,
                *m.vertices
                    .get(&f.vertices[1])
                    .ok_or_else(|| invalid("missing face vertex"))?,
                *m.vertices
                    .get(&f.vertices[2])
                    .ok_or_else(|| invalid("missing face vertex"))?,
            ];
            return Ok(vec![simple_triangle_corners(p)?]);
        }
        if f.vertices.len() == 4 {
            let p = [
                *m.vertices
                    .get(&f.vertices[0])
                    .ok_or_else(|| invalid("missing face vertex"))?,
                *m.vertices
                    .get(&f.vertices[1])
                    .ok_or_else(|| invalid("missing face vertex"))?,
                *m.vertices
                    .get(&f.vertices[2])
                    .ok_or_else(|| invalid("missing face vertex"))?,
                *m.vertices
                    .get(&f.vertices[3])
                    .ok_or_else(|| invalid("missing face vertex"))?,
            ];
            return Ok(simple_quad_corners(p)?.to_vec());
        }
    }
    let (projected, sign) = face_projection(m, f)?;
    let triangles = profile::triangulate_boundaries(&projected, &f.ring_ranges()?, sign)?;
    if triangles.len() != f.vertices.len() + 2 * f.hole_starts.len() - 2 {
        return Err(invalid(
            "triangulation triangle count does not match polygon holes",
        ));
    }
    if f.hole_starts.is_empty() && simple_face_boundary(f.vertices.len(), &triangles) {
        return Ok(triangles);
    }
    let mut incidence: FastHashMap<(usize, usize), (usize, usize, u8)> =
        fast_hash::map_with_capacity(triangles.len() * 3 / 2 + 1);
    for t in &triangles {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let key = (a.min(b), a.max(b));
            match incidence.get_mut(&key) {
                None => {
                    incidence.insert(key, (a, b, 1));
                }
                Some(entry) => {
                    if entry.2 == 1 && entry.0 == b && entry.1 == a {
                        entry.2 = 2;
                    } else {
                        return Err(invalid(
                            "triangulation incidence is not an oriented surface",
                        ));
                    }
                }
            }
        }
    }
    let mut boundary = fast_hash::set_with_capacity(f.vertices.len());
    for &(a, b, count) in incidence.values() {
        if count == 1 {
            boundary.insert((a, b));
        }
    }
    let expected = f.boundary_corner_pairs()?;
    if boundary.len() != expected.len() || expected.iter().any(|e| !boundary.contains(e)) {
        return Err(invalid(
            "triangulation does not preserve every polygon boundary",
        ));
    }
    Ok(triangles)
}

#[derive(Clone, Debug)]
pub struct Triangulation {
    pub mesh: mesh_core::Mesh,
    pub triangle_faces: Vec<FaceId>,
    pub vertex_ids: Vec<VertexId>,
}

pub fn triangulate(m: &PolyMesh) -> Result<Triangulation, ModelError> {
    let mut vertex_ids = Vec::with_capacity(m.vertices.len());
    let mut positions = Vec::with_capacity(m.vertices.len());
    for (&vid, &pos) in &m.vertices {
        vertex_ids.push(vid);
        positions.push(pos);
    }
    let indices = VertexLookup::from_vertices(&m.vertices);
    let est_tris: usize = m
        .faces
        .values()
        .map(|f| f.vertices.len().saturating_sub(2) + 2 * f.hole_starts.len())
        .sum();
    let mut result = Triangulation {
        mesh: mesh_core::Mesh {
            positions,
            triangles: Vec::with_capacity(est_tris),
            corner_uvs: Vec::with_capacity(est_tris),
        },
        triangle_faces: Vec::with_capacity(est_tris),
        vertex_ids,
    };
    for (&id, f) in &m.faces {
        if f.corner_uvs.len() != f.vertices.len() {
            return Err(invalid("corner attribute count"));
        }
        if f.hole_starts.is_empty() && f.hole_names.is_empty() {
            if let Some(diag) = f.quad_diagonal
                && f.vertices.len() == 4
            {
                let v_idx = [
                    indices
                        .get(f.vertices[0])
                        .ok_or_else(|| invalid("missing quad vertex"))?,
                    indices
                        .get(f.vertices[1])
                        .ok_or_else(|| invalid("missing quad vertex"))?,
                    indices
                        .get(f.vertices[2])
                        .ok_or_else(|| invalid("missing quad vertex"))?,
                    indices
                        .get(f.vertices[3])
                        .ok_or_else(|| invalid("missing quad vertex"))?,
                ];
                let p = v_idx.map(|i| result.mesh.positions[i as usize]);
                let tris = quad::triangles_from_positions_array(p, diag)?;
                for t in tris {
                    result.mesh.triangles.push(t.map(|k| v_idx[k]));
                    result.mesh.corner_uvs.push(t.map(|k| f.corner_uvs[k]));
                    result.triangle_faces.push(id);
                }
                continue;
            }
            if f.quad_diagonal.is_none() {
                if f.vertices.len() == 3 {
                    let v_idx = [
                        indices
                            .get(f.vertices[0])
                            .ok_or_else(|| invalid("missing face vertex"))?,
                        indices
                            .get(f.vertices[1])
                            .ok_or_else(|| invalid("missing face vertex"))?,
                        indices
                            .get(f.vertices[2])
                            .ok_or_else(|| invalid("missing face vertex"))?,
                    ];
                    let p = v_idx.map(|i| result.mesh.positions[i as usize]);
                    let t = simple_triangle_corners(p)?;
                    result.mesh.triangles.push(t.map(|k| v_idx[k]));
                    result.mesh.corner_uvs.push(t.map(|k| f.corner_uvs[k]));
                    result.triangle_faces.push(id);
                    continue;
                }
                if f.vertices.len() == 4 {
                    let v_idx = [
                        indices
                            .get(f.vertices[0])
                            .ok_or_else(|| invalid("missing face vertex"))?,
                        indices
                            .get(f.vertices[1])
                            .ok_or_else(|| invalid("missing face vertex"))?,
                        indices
                            .get(f.vertices[2])
                            .ok_or_else(|| invalid("missing face vertex"))?,
                        indices
                            .get(f.vertices[3])
                            .ok_or_else(|| invalid("missing face vertex"))?,
                    ];
                    let p = v_idx.map(|i| result.mesh.positions[i as usize]);
                    let tris = simple_quad_corners(p)?;
                    for t in tris {
                        result.mesh.triangles.push(t.map(|k| v_idx[k]));
                        result.mesh.corner_uvs.push(t.map(|k| f.corner_uvs[k]));
                        result.triangle_faces.push(id);
                    }
                    continue;
                }
            }
        }
        for t in face_triangles(m, f)? {
            result
                .mesh
                .triangles
                .push(t.map(|k| indices.get(f.vertices[k]).unwrap()));
            result.mesh.corner_uvs.push(t.map(|k| f.corner_uvs[k]));
            result.triangle_faces.push(id);
        }
    }
    Ok(result)
}

pub fn validate_topology(m: &PolyMesh) -> Result<(), ModelError> {
    validated_topology_triangulation(m).map(|_| ())
}

/// Keep the triangulation already checked by the complete topology validator.
/// The public validator retains its result type and the same rejection order.
pub(crate) fn validated_topology_triangulation(m: &PolyMesh) -> Result<Triangulation, ModelError> {
    m.game_attributes.validate(m)?;
    if m.next_id == 0 {
        return Err(invalid("persistent ID high-water mark must be nonzero"));
    }
    if m.vertices.len() > 100_000 || m.faces.len() > 100_000 {
        return Err(unsupported("100000 entity budget"));
    }
    if m.vertices.values().flatten().any(|x| !x.is_finite()) {
        return Err(invalid("nonfinite position"));
    }
    if !topology_ids::valid(m) {
        return Err(invalid("persistent ID uniqueness/high-water violation"));
    }
    // Only membership matters for these edge tables. Diagnostics are produced
    // while visiting the original ordered faces and edges.
    if m.next_id <= u64::from(u32::MAX) {
        validate_faces_and_edges_packed(m)?;
    } else {
        validate_faces_and_edges_wide(m)?;
    }
    let t = triangulate(m)?;
    mesh_core::validate_mesh_with(&t.mesh, mesh_core::ValidationMode::Optimized)
        .map_err(|e| invalid(e.to_string()))?;
    Ok(t)
}

#[inline]
fn pack_edge_u64(a: VertexId, b: VertexId) -> Option<u64> {
    let x = a.0;
    let y = b.0;
    if (x | y) > u64::from(u32::MAX) {
        return None;
    }
    Some(if x <= y { (x << 32) | y } else { (y << 32) | x })
}

fn validate_faces_and_edges_packed(m: &PolyMesh) -> Result<(), ModelError> {
    let mut wanted: FastHashMap<u64, bool> = fast_hash::map_with_capacity(m.edges.len());
    let mut overflow = false;
    for f in m.faces.values() {
        let corners = &f.vertices;
        let n = corners.len();
        if f.hole_starts.is_empty() && f.hole_names.is_empty() && (n == 3 || n == 4) {
            if n == 3 {
                let [v0, v1, v2] = [corners[0], corners[1], corners[2]];
                if v0 == v1 || v1 == v2 || v2 == v0 {
                    return Err(invalid("repeated polygon vertex"));
                }
                if f.corner_uvs
                    .iter()
                    .any(|uv| !uv[0].is_finite() || !uv[1].is_finite())
                {
                    return Err(invalid("nonfinite UV"));
                }
                if let (Some(k0), Some(k1), Some(k2)) = (
                    pack_edge_u64(v0, v1),
                    pack_edge_u64(v1, v2),
                    pack_edge_u64(v2, v0),
                ) {
                    wanted.insert(k0, false);
                    wanted.insert(k1, false);
                    wanted.insert(k2, false);
                } else {
                    overflow = true;
                    break;
                }
            } else {
                let [v0, v1, v2, v3] = [corners[0], corners[1], corners[2], corners[3]];
                if v0 == v1 || v0 == v2 || v0 == v3 || v1 == v2 || v1 == v3 || v2 == v3 {
                    return Err(invalid("repeated polygon vertex"));
                }
                if f.corner_uvs
                    .iter()
                    .any(|uv| !uv[0].is_finite() || !uv[1].is_finite())
                {
                    return Err(invalid("nonfinite UV"));
                }
                if let (Some(k0), Some(k1), Some(k2), Some(k3)) = (
                    pack_edge_u64(v0, v1),
                    pack_edge_u64(v1, v2),
                    pack_edge_u64(v2, v3),
                    pack_edge_u64(v3, v0),
                ) {
                    wanted.insert(k0, false);
                    wanted.insert(k1, false);
                    wanted.insert(k2, false);
                    wanted.insert(k3, false);
                } else {
                    overflow = true;
                    break;
                }
            }
            continue;
        }
        let repeated = if n <= 4 {
            corners
                .iter()
                .enumerate()
                .any(|(i, v)| corners[..i].contains(v))
        } else {
            corners.iter().collect::<BTreeSet<_>>().len() != n
        };
        if repeated {
            return Err(invalid("repeated polygon vertex"));
        }
        if f.corner_uvs.iter().flatten().any(|v| !v.is_finite()) {
            return Err(invalid("nonfinite UV"));
        }
        f.for_each_boundary_edge(|e| {
            if let Some(k) = pack_edge_u64(e[0], e[1]) {
                wanted.insert(k, false);
            } else {
                overflow = true;
            }
        })?;
        if overflow {
            break;
        }
    }
    if overflow {
        return validate_faces_and_edges_wide(m);
    }
    let mut matched = 0usize;
    let mut extra_edges: Vec<[VertexId; 2]> = Vec::new();
    for e in m.edges.values() {
        if e.vertices[0] == e.vertices[1]
            || !e.crease.is_finite()
            || !(0.0..=1.0).contains(&e.crease)
        {
            return Err(invalid("invalid edge metadata"));
        }
        if let Some(k) = pack_edge_u64(e.vertices[0], e.vertices[1])
            && let Some(seen) = wanted.get_mut(&k)
        {
            if *seen {
                return Err(invalid("invalid edge metadata"));
            }
            *seen = true;
            matched += 1;
        } else {
            extra_edges.push(key(e.vertices));
        }
    }
    if !extra_edges.is_empty() {
        extra_edges.sort_unstable();
        if extra_edges.windows(2).any(|w| w[0] == w[1]) {
            return Err(invalid("invalid edge metadata"));
        }
        return Err(invalid("edge table does not match polygon boundaries"));
    }
    if matched != wanted.len() {
        return Err(invalid("edge table does not match polygon boundaries"));
    }
    Ok(())
}

fn validate_faces_and_edges_wide(m: &PolyMesh) -> Result<(), ModelError> {
    let mut wanted: FastHashMap<[VertexId; 2], bool> = fast_hash::map_with_capacity(m.edges.len());
    for f in m.faces.values() {
        let corners = &f.vertices;
        let repeated = if corners.len() <= 4 {
            corners
                .iter()
                .enumerate()
                .any(|(i, v)| corners[..i].contains(v))
        } else {
            corners.iter().collect::<BTreeSet<_>>().len() != corners.len()
        };
        if repeated {
            return Err(invalid("repeated polygon vertex"));
        }
        if f.corner_uvs.iter().flatten().any(|v| !v.is_finite()) {
            return Err(invalid("nonfinite UV"));
        }
        f.for_each_boundary_edge(|e| {
            wanted.insert(key(e), false);
        })?;
    }
    let mut matched = 0usize;
    let mut extra_edges: Vec<[VertexId; 2]> = Vec::new();
    for e in m.edges.values() {
        if e.vertices[0] == e.vertices[1]
            || !e.crease.is_finite()
            || !(0.0..=1.0).contains(&e.crease)
        {
            return Err(invalid("invalid edge metadata"));
        }
        let k = key(e.vertices);
        if let Some(seen) = wanted.get_mut(&k) {
            if *seen {
                return Err(invalid("invalid edge metadata"));
            }
            *seen = true;
            matched += 1;
        } else {
            extra_edges.push(k);
        }
    }
    if !extra_edges.is_empty() {
        extra_edges.sort_unstable();
        if extra_edges.windows(2).any(|w| w[0] == w[1]) {
            return Err(invalid("invalid edge metadata"));
        }
        return Err(invalid("edge table does not match polygon boundaries"));
    }
    if matched != wanted.len() {
        return Err(invalid("edge table does not match polygon boundaries"));
    }
    Ok(())
}

pub fn validate(m: &PolyMesh) -> Result<(), ModelError> {
    if spatial::audit_reuse::contains_mesh(m) {
        return Ok(());
    }
    if spatial::audit_reuse::contains_geometry(m) {
        validate_topology(m)?;
        spatial::audit_reuse::remember_mesh(m);
        return Ok(());
    }
    // SpatialIndex checks its derived-triangle budget before structural
    // validation/triangulation, and then checks every geometric contact.
    spatial::reject_intersections(m)?;
    spatial::audit_reuse::remember_mesh(m);
    Ok(())
}

#[cfg(test)]
mod simple_face_boundary_tests {
    use super::simple_face_boundary;

    #[test]
    fn matches_oriented_edge_counts_for_all_triangle_and_quad_index_sequences() {
        for corners in [3usize, 4] {
            let count = 3 * (corners - 2);
            for mut code in 0..corners.pow(count as u32) {
                let mut triangles = Vec::new();
                let mut directed = [[0u8; 4]; 4];
                for _ in 0..corners - 2 {
                    let t: [usize; 3] = std::array::from_fn(|_| {
                        let v = code % corners;
                        code /= corners;
                        v
                    });
                    for i in 0..3 {
                        directed[t[i]][t[(i + 1) % 3]] += 1;
                    }
                    triangles.push(t);
                }
                let valid = (0..corners).all(|a| {
                    (0..corners).all(|b| {
                        let edges = directed[a][b];
                        if a == b || a == (b + 1) % corners {
                            edges == 0
                        } else if b == (a + 1) % corners {
                            edges == 1
                        } else {
                            edges == directed[b][a] && edges <= 1
                        }
                    })
                });
                assert_eq!(
                    simple_face_boundary(corners, &triangles),
                    valid,
                    "{triangles:?}"
                );
            }
        }
    }

    #[test]
    fn simple_quad_corners_matches_general_profile_triangulation() {
        use super::{face_projection, simple_quad_corners};
        use crate::{PolyMesh, add_face, add_vertex, profile, rebuild_edges};
        let quads: [[[f32; 3]; 4]; 8] = [
            // CCW square
            [[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.]],
            // CW square
            [[0., 0., 0.], [0., 1., 0.], [1., 1., 0.], [1., 0., 0.]],
            // Concave arrow (reflex at 2)
            [[0., 0., 0.], [4., 0., 0.], [1., 1., 0.], [0., 4., 0.]],
            // Concave arrow CW (reflex at 0)
            [[1., 1., 0.], [4., 0., 0.], [0., 0., 0.], [0., 4., 0.]],
            // Tilted plane (YZ dominant)
            [[2., 0., 0.], [2., 3., 1.], [2., 2., 4.], [2., -1., 2.]],
            // Bowtie self-crossing
            [[0., 0., 0.], [2., 2., 0.], [2., 0., 0.], [0., 2., 0.]],
            // Nonplanar quad
            [[0., 0., 0.], [1., 0., 0.], [1., 1., 0.5], [0., 1., 0.]],
            // Collinear/degenerate quad
            [[0., 0., 0.], [1., 0., 0.], [2., 0., 0.], [3., 0., 0.]],
        ];
        for p in quads {
            let mut m = PolyMesh::default();
            let vs: Vec<_> = p
                .iter()
                .map(|&pt| add_vertex(&mut m, pt).unwrap())
                .collect();
            let fid = add_face(&mut m, vs, vec![[0., 0.]; 4], 0).unwrap();
            let _ = rebuild_edges(&mut m);
            let f = &m.faces[&fid];
            #[allow(clippy::single_range_in_vec_init)]
            let expected = face_projection(&m, f)
                .and_then(|(proj, sign)| profile::triangulate_boundaries(&proj, &[0..4], sign));
            let actual = simple_quad_corners(p).map(|t| t.to_vec());
            match (actual, expected) {
                (Ok(a), Ok(b)) => assert_eq!(a, b, "quad {p:?}"),
                (Err(ea), Err(eb)) => assert_eq!(ea.to_string(), eb.to_string(), "quad {p:?}"),
                (a, b) => panic!("mismatch for quad {p:?}: fast={a:?} vs general={b:?}"),
            }
        }
    }
}
