//! Simultaneous signed motion along explicitly weighted source vertex normals.
use super::*;

/// Weighting of the represented source triangles incident to each moving vertex.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum NormalMode {
    /// Sum oriented triangle area vectors, then normalize once per vertex.
    AreaWeighted,
    /// Sum unit triangle normals times their corner angle, then normalize.
    AngleWeighted,
}

fn planar(mesh: &PolyMesh, face: &PolyFace) -> Result<(), ModelError> {
    let origin = mesh.vertices[&face.vertices[0]];
    let mut normal = [0.; 3];
    for pair in face.vertices[1..].windows(2) {
        let n = cross(
            sub(mesh.vertices[&pair[0]], origin),
            sub(mesh.vertices[&pair[1]], origin),
        );
        for k in 0..3 {
            normal[k] += n[k];
        }
    }
    let length = dot(normal, normal).sqrt();
    if length == 0. || !length.is_finite() {
        return Err(unsupported("shrink/fatten collapses an ordinary polygon"));
    }
    let extent = face
        .vertices
        .iter()
        .map(|v| sub(mesh.vertices[v], origin))
        .map(|d| dot(d, d).sqrt())
        .fold(0., f64::max);
    if face
        .vertices
        .iter()
        .any(|v| dot(sub(mesh.vertices[v], origin), normal).abs() / length > extent * 2e-7)
    {
        return Err(unsupported(
            "shrink/fatten requires ordinary affected polygons to remain planar; explicit quad diagonals are retained without reprofile",
        ));
    }
    Ok(())
}

pub(crate) fn build(
    source: &PolyMesh,
    vertices: &[VertexId],
    distance: f32,
    normal_mode: NormalMode,
) -> Result<OperationPlan, ModelError> {
    if vertices.is_empty() || vertices.len() > 256 || !distance.is_finite() || distance == 0. {
        return Err(invalid(
            "shrink/fatten requires 1..256 vertices and a finite nonzero signed distance",
        ));
    }
    if source.faces.len() > 4096 || source.vertices.len() > 16384 || source.edges.len() > 32768 {
        return Err(unsupported(
            "shrink/fatten source exceeds 4096 faces, 16384 vertices or 32768 edges",
        ));
    }
    let moving = vertices.iter().copied().collect::<BTreeSet<_>>();
    if moving.len() != vertices.len() || moving.iter().any(|v| !source.vertices.contains_key(v)) {
        return Err(invalid("shrink/fatten requires distinct live vertices"));
    }
    let affected = source
        .faces
        .iter()
        .filter(|(_, face)| face.vertices.iter().any(|v| moving.contains(v)))
        .map(|(&id, _)| id)
        .collect::<Vec<_>>();
    if affected.is_empty() || affected.len() > 1024 {
        return Err(unsupported("shrink/fatten requires 1..1024 affected faces"));
    }
    if affected.iter().any(|id| {
        let face = &source.faces[id];
        !face.hole_starts.is_empty() || !(3..=64).contains(&face.vertices.len())
    }) {
        return Err(unsupported(
            "shrink/fatten affected faces require 3..64 corners and no holes",
        ));
    }
    // Bound derived triangles before exact validation or source triangulation.
    boundary_extrude::source_budget(source)?;
    let mut sums = moving
        .iter()
        .map(|&v| (v, ([0.; 3], 0., 0u32)))
        .collect::<BTreeMap<_, _>>();
    let mut triangles = Vec::new();
    for id in &affected {
        let face = &source.faces[id];
        if face.quad_diagonal.is_none() {
            planar(source, face)?;
        }
        for triangle in face_triangles(source, face)? {
            let ids = triangle.map(|i| face.vertices[i]);
            let p = ids.map(|v| source.vertices[&v]);
            let normal = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            let length = dot(normal, normal).sqrt();
            for corner in 0..3 {
                if let Some((sum, weights, count)) = sums.get_mut(&ids[corner]) {
                    let weight = match normal_mode {
                        NormalMode::AreaWeighted => length,
                        NormalMode::AngleWeighted => {
                            let a = sub(p[(corner + 1) % 3], p[corner]);
                            let b = sub(p[(corner + 2) % 3], p[corner]);
                            let cross = cross(a, b);
                            dot(cross, cross).sqrt().atan2(dot(a, b))
                        }
                    };
                    for k in 0..3 {
                        sum[k] += match normal_mode {
                            NormalMode::AreaWeighted => normal[k],
                            NormalMode::AngleWeighted => normal[k] / length * weight,
                        };
                    }
                    *weights += weight;
                    *count += 1;
                }
            }
            triangles.push(ids);
        }
    }
    let mut precise = BTreeMap::new();
    for (&id, &(sum, weights, count)) in &sums {
        let length = dot(sum, sum).sqrt();
        // A tiny resultant amplifies contribution and summation roundoff before
        // the later f32 placement audit can observe it. Reserve a 1e-6 relative
        // normalization budget, with 64 epsilon per contribution and a fixed
        // minimum conditioning margin. Count only this vertex's contributions.
        let cancellation = (64. * f64::EPSILON * (f64::from(count) + 1.) / 1e-6).max(1e-8);
        if !length.is_finite() || length <= weights * cancellation || weights == 0. {
            return Err(unsupported(
                "shrink/fatten requires a non-cancelling incident source normal within the normal conditioning bound at every selected vertex",
            ));
        }
        precise.insert(
            id,
            std::array::from_fn::<_, 3, _>(|k| {
                f64::from(source.vertices[&id][k]) + f64::from(distance) * (sum[k] / length)
            }),
        );
    }
    let position = |v: VertexId| {
        precise
            .get(&v)
            .copied()
            .unwrap_or(source.vertices[&v].map(f64::from))
    };
    let mut mesh = source.clone();
    for &id in &moving {
        let mut feature = f64::from(distance).abs();
        for edge in source.edges.values().filter(|e| e.vertices.contains(&id)) {
            let old = sub(
                source.vertices[&edge.vertices[0]],
                source.vertices[&edge.vertices[1]],
            );
            let [a, b] = edge.vertices.map(position);
            let new = std::array::from_fn(|k| a[k] - b[k]);
            feature = feature.min(dot(old, old).sqrt()).min(dot(new, new).sqrt());
        }
        if !feature.is_finite() || feature <= 0. {
            return Err(unsupported("shrink/fatten collapses an incident edge"));
        }
        let represented = boundary_extrude::represented(precise[&id], feature)?;
        if represented == source.vertices[&id] {
            return Err(unsupported("shrink/fatten movement is unresolved in f32"));
        }
        mesh.vertices.insert(id, represented);
    }
    for id in &affected {
        let face = &mesh.faces[id];
        if face.quad_diagonal.is_none() {
            planar(&mesh, face)?;
        }
        face_triangles(&mesh, face)?;
    }
    for ids in triangles {
        let before = ids.map(|v| source.vertices[&v]);
        let after = ids.map(|v| mesh.vertices[&v]);
        let n = cross(sub(before[1], before[0]), sub(before[2], before[0]));
        let m = cross(sub(after[1], after[0]), sub(after[2], after[0]));
        if dot(n, m) <= 0. {
            return Err(unsupported(
                "shrink/fatten would invert or collapse an affected source triangle",
            ));
        }
    }
    let provenance = affected.iter().map(|&id| (id, vec![id])).collect();
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("faces".into(), affected)]),
        provenance,
    )?;
    plan.vertex_roles
        .insert("moved".into(), moving.into_iter().collect());
    Ok(plan)
}
