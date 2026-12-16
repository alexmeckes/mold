//! Polygon projection, deterministic triangulation, and topology/geometry validation.
use crate::{
    FaceId, ModelError, PolyFace, PolyMesh, VertexId, cross, dot, invalid, key, profile, quad,
    spatial, sub, topology_ids, unsupported,
};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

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

pub(crate) fn intersect(a: [f32; 2], b: [f32; 2], c: [f32; 2], d: [f32; 2]) -> bool {
    let (x, y, z, w) = (
        orient(a, b, c),
        orient(a, b, d),
        orient(c, d, a),
        orient(c, d, b),
    );
    (x * y < 0 && z * w < 0)
        || on_segment(a, b, c)
        || on_segment(a, b, d)
        || on_segment(c, d, a)
        || on_segment(c, d, b)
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
    let extent = dot(d1, d1).sqrt().max(dot(d2, d2).sqrt());
    let limit = extent.max(1e-20) * 1e-5;
    if dot(d1, normal).abs() > limit || dot(d2, normal).abs() > limit {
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

pub fn face_triangles(m: &PolyMesh, f: &PolyFace) -> Result<Vec<[usize; 3]>, ModelError> {
    if let Some(diagonal) = f.quad_diagonal {
        return quad::triangles(m, f, diagonal);
    }
    if f.hole_starts.is_empty() && f.hole_names.is_empty() && f.vertices.len() == 3 {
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
    let mut incidence: BTreeMap<(usize, usize), Vec<(usize, usize)>> = BTreeMap::new();
    for t in &triangles {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            incidence
                .entry((a.min(b), a.max(b)))
                .or_default()
                .push((a, b));
        }
    }
    let mut boundary = BTreeSet::new();
    for edges in incidence.values() {
        match edges.as_slice() {
            [edge] => {
                boundary.insert(*edge);
            }
            [a, b] if a.0 == b.1 && a.1 == b.0 => {}
            _ => {
                return Err(invalid(
                    "triangulation incidence is not an oriented surface",
                ));
            }
        }
    }
    if boundary != f.boundary_corner_pairs()?.into_iter().collect() {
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
    let vertex_ids = m.vertices.keys().copied().collect::<Vec<_>>();
    let mut indices = HashMap::with_capacity(vertex_ids.len());
    for (i, &v) in vertex_ids.iter().enumerate() {
        indices.insert(v, i as u32);
    }
    let est_tris: usize = m
        .faces
        .values()
        .map(|f| f.vertices.len().saturating_sub(2) + 2 * f.hole_starts.len())
        .sum();
    let mut result = Triangulation {
        mesh: mesh_core::Mesh {
            positions: m.vertices.values().copied().collect(),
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
        if f.quad_diagonal.is_none()
            && f.hole_starts.is_empty()
            && f.hole_names.is_empty()
            && f.vertices.len() == 3
        {
            let v_idx = [
                *indices
                    .get(&f.vertices[0])
                    .ok_or_else(|| invalid("missing face vertex"))?,
                *indices
                    .get(&f.vertices[1])
                    .ok_or_else(|| invalid("missing face vertex"))?,
                *indices
                    .get(&f.vertices[2])
                    .ok_or_else(|| invalid("missing face vertex"))?,
            ];
            let p = v_idx.map(|i| result.mesh.positions[i as usize]);
            let t = simple_triangle_corners(p)?;
            result.mesh.triangles.push(t.map(|k| v_idx[k]));
            result.mesh.corner_uvs.push(t.map(|k| f.corner_uvs[k]));
            result.triangle_faces.push(id);
            continue;
        }
        for t in face_triangles(m, f)? {
            result
                .mesh
                .triangles
                .push(t.map(|k| indices[&f.vertices[k]]));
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
    let mut wanted = HashSet::with_capacity(m.edges.len());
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
            wanted.insert(key(e));
        })?;
    }
    let mut found = HashSet::with_capacity(m.edges.len());
    for e in m.edges.values() {
        if e.vertices[0] == e.vertices[1]
            || !e.crease.is_finite()
            || !(0.0..=1.0).contains(&e.crease)
            || !found.insert(key(e.vertices))
        {
            return Err(invalid("invalid edge metadata"));
        }
    }
    if wanted != found {
        return Err(invalid("edge table does not match polygon boundaries"));
    }
    let t = triangulate(m)?;
    mesh_core::validate_mesh_with(&t.mesh, mesh_core::ValidationMode::Optimized)
        .map_err(|e| invalid(e.to_string()))?;
    Ok(t)
}

pub fn validate(m: &PolyMesh) -> Result<(), ModelError> {
    m.game_attributes.validate(m)?;
    // SpatialIndex checks its derived-triangle budget before structural
    // validation/triangulation, and then checks every geometric contact.
    spatial::reject_intersections(m)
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
}
