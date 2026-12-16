//! Derived area-weighted split corner normals. Flat triangles remain faceted;
//! Smooth triangles join only through smooth faces and zero-crease edges.
use super::*;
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
pub fn corner_normals(m: &PolyMesh) -> Result<Vec<[[f32; 3]; 3]>, ModelError> {
    let t = triangulate(m)?;
    Ok(corner_normals_for_triangulation(m, &t))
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
    let mut normals = vec![];
    let mut links = vec![Vec::<usize>::new(); n];
    let sharp = m
        .edges
        .values()
        .filter(|e| e.crease > 0.)
        .map(|e| key(e.vertices))
        .collect::<BTreeSet<_>>();
    let mut edges = BTreeMap::<[VertexId; 2], Vec<usize>>::new();
    for (i, tri) in t.mesh.triangles.iter().enumerate() {
        let p = tri.map(|j| t.mesh.positions[j as usize]);
        normals.push(cross(sub(p[1], p[0]), sub(p[2], p[0])));
        for k in 0..3 {
            edges
                .entry(key([
                    t.vertex_ids[tri[k] as usize],
                    t.vertex_ids[tri[(k + 1) % 3] as usize],
                ]))
                .or_default()
                .push(i);
        }
    }
    for (edge, fs) in edges {
        if let [a, b] = fs.as_slice()
            && !sharp.contains(&edge)
            && m.faces[&t.triangle_faces[*a]].shading == FaceShading::Smooth
            && m.faces[&t.triangle_faces[*b]].shading == FaceShading::Smooth
        {
            links[*a].push(*b);
            links[*b].push(*a);
        }
    }
    let mut cache = BTreeMap::<(usize, u32), [f32; 3]>::new();
    let mut out = vec![[[0.; 3]; 3]; n];
    for (i, tri) in t.mesh.triangles.iter().enumerate() {
        for (k, &vertex) in tri.iter().enumerate() {
            if let Some(value) = cache.get(&(i, vertex)) {
                out[i][k] = *value;
                continue;
            }
            let mut reached = BTreeSet::from([i]);
            let mut pending = vec![i];
            while let Some(current) = pending.pop() {
                for &next in &links[current] {
                    if t.mesh.triangles[next].contains(&vertex) && reached.insert(next) {
                        pending.push(next);
                    }
                }
            }
            let sum =
                std::array::from_fn(|axis| reached.iter().map(|&j| normals[j][axis]).sum::<f64>());
            let length = dot(sum, sum).sqrt();
            let normal = if length > 0. && length.is_finite() {
                sum.map(|v| (v / length) as f32)
            } else {
                let length = dot(normals[i], normals[i]).sqrt();
                normals[i].map(|v| (v / length) as f32)
            };
            for j in reached {
                cache.insert((j, vertex), normal);
            }
            out[i][k] = normal;
        }
    }
    out
}
