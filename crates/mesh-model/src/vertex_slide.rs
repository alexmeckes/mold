//! Bounded vertex motion on explicit adjacent source-edge rails.
use super::*;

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
        return Err(unsupported("vertex slide collapses an ordinary polygon"));
    }
    let normal = normal.map(|v| v / length);
    let extent = face
        .vertices
        .iter()
        .map(|v| sub(mesh.vertices[v], origin))
        .map(|d| dot(d, d).sqrt())
        .fold(0., f64::max);
    if face
        .vertices
        .iter()
        .any(|v| dot(sub(mesh.vertices[v], origin), normal).abs() > extent * 2e-7)
    {
        return Err(unsupported(
            "vertex slide requires ordinary affected polygons to remain planar; explicit quad diagonals are retained without reprofile",
        ));
    }
    Ok(())
}

pub(crate) fn build(
    source: &PolyMesh,
    vertices: &[VertexId],
    rails: &[[VertexId; 2]],
    factor: f32,
) -> Result<OperationPlan, ModelError> {
    if vertices.is_empty()
        || vertices.len() > 256
        || !factor.is_finite()
        || !(0. ..1.).contains(&factor)
        || factor == 0.
    {
        return Err(invalid(
            "vertex slide requires 1..256 vertices and a finite factor in (0,1)",
        ));
    }
    if source.faces.len() > 4096 || source.vertices.len() > 16384 || source.edges.len() > 32768 {
        return Err(unsupported(
            "vertex slide source exceeds 4096 faces, 16384 vertices or 32768 edges",
        ));
    }
    let moving = vertices.iter().copied().collect::<BTreeSet<_>>();
    if moving.len() != vertices.len()
        || rails.len() != moving.len()
        || moving.iter().any(|v| !source.vertices.contains_key(v))
    {
        return Err(invalid(
            "vertex slide requires distinct live vertices and exactly one rail per moving vertex",
        ));
    }
    let edge_ids = source
        .edges
        .iter()
        .map(|(&id, e)| (key(e.vertices), id))
        .collect::<BTreeMap<_, _>>();
    let mut mapping = BTreeMap::new();
    let mut rail_ids = vec![];
    for &[from, to] in rails {
        if !moving.contains(&from)
            || moving.contains(&to)
            || !source.vertices.contains_key(&to)
            || mapping.insert(from, to).is_some()
        {
            return Err(invalid(
                "vertex slide rails require unique moving-to-adjacent-unselected vertex pairs",
            ));
        }
        rail_ids.push(
            *edge_ids
                .get(&key([from, to]))
                .ok_or_else(|| invalid("vertex slide rail is not an existing source edge"))?,
        );
    }
    let affected = source
        .faces
        .iter()
        .filter(|(_, face)| face.vertices.iter().any(|v| moving.contains(v)))
        .map(|(&id, _)| id)
        .collect::<Vec<_>>();
    if affected.is_empty() || affected.len() > 1024 {
        return Err(unsupported("vertex slide requires 1..1024 affected faces"));
    }
    if affected.iter().any(|id| {
        let f = &source.faces[id];
        !f.hole_starts.is_empty() || !(3..=64).contains(&f.vertices.len())
    }) {
        return Err(unsupported(
            "vertex slide affected faces require 3..64 corners and no holes",
        ));
    }
    // This helper bounds derived source triangles before exact source geometry
    // validation. Topology and entity IDs do not grow during this operation.
    boundary_extrude::source_budget(source)?;
    let precise = mapping
        .iter()
        .map(|(&from, &to)| {
            let p = std::array::from_fn::<_, 3, _>(|k| {
                f64::from(source.vertices[&from][k])
                    + (f64::from(source.vertices[&to][k]) - f64::from(source.vertices[&from][k]))
                        * f64::from(factor)
            });
            (from, p)
        })
        .collect::<BTreeMap<_, _>>();
    let position = |v: &VertexId| {
        precise
            .get(v)
            .copied()
            .unwrap_or(source.vertices[v].map(f64::from))
    };
    let mut mesh = source.clone();
    for (&from, &to) in &mapping {
        let d = sub(source.vertices[&to], source.vertices[&from]);
        let length = dot(d, d).sqrt();
        let mut feature = length * f64::from(factor).min(1. - f64::from(factor));
        for edge in source.edges.values().filter(|e| e.vertices.contains(&from)) {
            let old = sub(
                source.vertices[&edge.vertices[0]],
                source.vertices[&edge.vertices[1]],
            );
            let [a, b] = edge.vertices.map(|v| position(&v));
            let new = std::array::from_fn(|k| a[k] - b[k]);
            feature = feature.min(dot(old, old).sqrt()).min(dot(new, new).sqrt());
        }
        if !feature.is_finite() || feature <= 0. {
            return Err(unsupported("vertex slide collapses an incident edge"));
        }
        let represented = boundary_extrude::represented(precise[&from], feature)?;
        if represented == source.vertices[&from] || represented == source.vertices[&to] {
            return Err(unsupported(
                "vertex slide movement or remaining rail is unresolved in f32; endpoint welding is not supported",
            ));
        }
        mesh.vertices.insert(from, represented);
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
            let n = cross(sub(before[1], before[0]), sub(before[2], before[0]));
            let m = cross(sub(after[1], after[0]), sub(after[2], after[0]));
            if dot(n, m) <= 0. {
                return Err(unsupported(
                    "vertex slide would invert or collapse an affected source triangle",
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
    plan.vertex_roles
        .insert("moved".into(), moving.into_iter().collect());
    rail_ids.sort();
    plan.edge_roles.insert("rails".into(), rail_ids);
    Ok(plan)
}
