//! Position-only radial projection onto an explicit axis-aligned ellipsoid.
use super::*;

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.into_iter()
        .zip(b)
        .map(|(a, b)| (a - b).powi(2))
        .sum::<f64>()
        .sqrt()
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
    if !length.is_finite() || length == 0. {
        return Err(unsupported("spherize collapses an ordinary polygon"));
    }
    let normal = normal.map(|v| v / length);
    let extent = face
        .vertices
        .iter()
        .map(|v| {
            let d = sub(mesh.vertices[v], origin);
            dot(d, d).sqrt()
        })
        .fold(0., f64::max);
    if face
        .vertices
        .iter()
        .any(|v| dot(sub(mesh.vertices[v], origin), normal).abs() > extent * 2e-7)
    {
        return Err(unsupported(
            "spherize requires ordinary affected polygons to remain planar; triangulate or author explicit quad diagonals first",
        ));
    }
    Ok(())
}

pub(crate) fn build(
    source: &PolyMesh,
    vertices: &[VertexId],
    center: [f32; 3],
    radii: [f32; 3],
    strength: f32,
) -> Result<OperationPlan, ModelError> {
    if center.iter().chain(&radii).any(|v| !v.is_finite())
        || radii.iter().any(|&r| r <= 0.)
        || !strength.is_finite()
        || strength <= 0.
        || strength > 1.
    {
        return Err(invalid(
            "spherize requires finite center, positive finite radii and strength in (0,1]",
        ));
    }
    if vertices.is_empty() || vertices.len() > 4096 {
        return Err(invalid("spherize requires 1..4096 selected vertices"));
    }
    if source.faces.len() > 4096 || source.vertices.len() > 16384 || source.edges.len() > 32768 {
        return Err(unsupported(
            "spherize source exceeds 4096 faces, 16384 vertices or 32768 edges",
        ));
    }
    let selected = vertices.iter().copied().collect::<BTreeSet<_>>();
    if selected.len() != vertices.len() || selected.iter().any(|v| !source.vertices.contains_key(v))
    {
        return Err(invalid("spherize requires distinct live vertices"));
    }
    let affected = source
        .faces
        .iter()
        .filter(|(_, f)| f.vertices.iter().any(|v| selected.contains(v)))
        .map(|(&id, _)| id)
        .collect::<Vec<_>>();
    if affected.is_empty() || affected.len() > 1024 {
        return Err(unsupported("spherize requires 1..1024 affected faces"));
    }
    if affected.iter().any(|id| {
        let f = &source.faces[id];
        !f.hole_starts.is_empty() || !(3..=64).contains(&f.vertices.len())
    }) {
        return Err(unsupported(
            "spherize affected faces require 3..64 corners and no holes",
        ));
    }
    // Bound every source/selection/affected-face workload before full validation.
    boundary_extrude::source_budget(source)?;
    let center = center.map(f64::from);
    let radii = radii.map(f64::from);
    let max_radius = radii.into_iter().fold(0., f64::max);
    let min_radius = radii.into_iter().fold(f64::INFINITY, f64::min);
    let mut precise = BTreeMap::new();
    let mut operands = BTreeMap::new();
    for &id in &selected {
        let old = source.vertices[&id].map(f64::from);
        let d = std::array::from_fn::<_, 3, _>(|k| old[k] - center[k]);
        let local_edge = source
            .edges
            .values()
            .filter(|e| e.vertices.contains(&id))
            .map(|e| {
                distance(
                    source.vertices[&e.vertices[0]].map(f64::from),
                    source.vertices[&e.vertices[1]].map(f64::from),
                )
            })
            .fold(f64::INFINITY, f64::min);
        if distance(old, center) <= local_edge * 1e-8 {
            return Err(unsupported(
                "spherize source vertex is too near the ellipsoid center relative to incident edges",
            ));
        }
        let length = (d[0] / radii[0])
            .hypot(d[1] / radii[1])
            .hypot(d[2] / radii[2]);
        if length == 0. || !length.is_finite() {
            return Err(invalid(
                "spherize source vertex coincides with ellipsoid center",
            ));
        }
        // Bound subtraction, normalized radial direction and anisotropy before
        // allowing arithmetic cancellation to masquerade as a local/no-op edit.
        let offset_scale = d.into_iter().map(f64::abs).fold(0., f64::max);
        let operand = center
            .into_iter()
            .map(f64::abs)
            .fold(max_radius, f64::max)
            .max(offset_scale)
            .max(max_radius * offset_scale / min_radius / length);
        operands.insert(id, operand);
        let target = std::array::from_fn::<_, 3, _>(|k| center[k] + d[k] / length);
        precise.insert(
            id,
            std::array::from_fn::<_, 3, _>(|k| old[k] + (target[k] - old[k]) * f64::from(strength)),
        );
    }
    let position = |v: VertexId| {
        precise
            .get(&v)
            .copied()
            .unwrap_or(source.vertices[&v].map(f64::from))
    };
    let mut mesh = source.clone();
    let mut moved = vec![];
    for (&id, &p) in &precise {
        let mut feature = f64::INFINITY;
        for edge in source.edges.values().filter(|e| e.vertices.contains(&id)) {
            let [a, b] = edge.vertices;
            feature = feature
                .min(distance(
                    source.vertices[&a].map(f64::from),
                    source.vertices[&b].map(f64::from),
                ))
                .min(distance(position(a), position(b)));
        }
        if !feature.is_finite() || feature <= 0. {
            return Err(unsupported(
                "spherize collapses an incident edge or selects an unused vertex",
            ));
        }
        let motion = distance(p, source.vertices[&id].map(f64::from));
        let dimension = if motion <= feature * 1e-12 {
            feature
        } else {
            feature.min(motion)
        };
        if !operands[&id].is_finite() || operands[&id] > dimension * 1e8 {
            return Err(unsupported(
                "spherize projection operands exceed dimension-relative conditioning bound",
            ));
        }
        if motion <= feature * 1e-12 {
            continue;
        }
        let q = boundary_extrude::represented(p, dimension)?;
        if q == source.vertices[&id] {
            return Err(unsupported("spherize movement is unresolved in f32"));
        }
        mesh.vertices.insert(id, q);
        moved.push(id);
    }
    for id in &affected {
        let face = &source.faces[id];
        if face.quad_diagonal.is_none() {
            planar(source, face)?;
            planar(&mesh, &mesh.faces[id])?;
        }
        let old = face_triangles(source, face)?;
        face_triangles(&mesh, &mesh.faces[id])?;
        for triangle in old {
            let before = triangle.map(|i| source.vertices[&face.vertices[i]]);
            let after = triangle.map(|i| mesh.vertices[&face.vertices[i]]);
            if dot(
                cross(sub(before[1], before[0]), sub(before[2], before[0])),
                cross(sub(after[1], after[0]), sub(after[2], after[0])),
            ) <= 0.
            {
                return Err(unsupported(
                    "spherize would invert or collapse an affected source triangle",
                ));
            }
        }
    }
    let provenance = affected.iter().map(|&id| (id, vec![id])).collect();
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("faces".into(), affected)]),
        provenance,
    )?;
    plan.vertex_roles.insert("moved".into(), moved);
    plan.vertex_roles
        .insert("selected".into(), selected.into_iter().collect());
    Ok(plan)
}
