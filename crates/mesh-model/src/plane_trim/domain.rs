//! Shared ordinary source gates. The exact solver handles selected tri/quads;
//! unrelated ordinary polygons are transported by identity, never retessellated.
use super::*;
pub(super) struct Input {
    pub signs: BTreeMap<VertexId, bool>,
    pub working: precise::PreciseMeshV1,
    pub selected_only: bool,
}
pub(super) fn triangles(mesh: &PolyMesh, limit: usize, context: &str) -> Result<(), ModelError> {
    // For a valid polygon this is the exact physical triangle count, including
    // holes. Enforce it before general validation/triangulation, then validation
    // proves every face realizes the count and preserves its boundaries.
    let count = mesh.faces.values().try_fold(0usize, |sum, face| {
        sum.checked_add(
            face.vertices
                .len()
                .checked_add(face.hole_starts.len().checked_mul(2)?)?
                .checked_sub(2)?,
        )
    });
    if count.is_none_or(|count| count > limit) {
        return Err(unsupported(format!(
            "{context} exceeds {limit} physical triangles"
        )));
    }
    Ok(())
}
pub(super) fn prepare(
    source: &PolyMesh,
    faces: &[FaceId],
    plane: &Plane,
    context: &str,
    rounding_error: Option<f64>,
) -> Result<Input, ModelError> {
    if source.faces.len() > 4096 || source.vertices.len() > 16384 || source.edges.len() > 32768 {
        return Err(unsupported(format!(
            "{context} source exceeds 4096 faces, 16384 vertices or 32768 edges"
        )));
    }
    triangles(source, 8192, &format!("{context} source"))?;
    if faces.is_empty()
        || faces.len() > 2048
        || faces.iter().collect::<BTreeSet<_>>().len() != faces.len()
        || faces.iter().any(|id| !source.faces.contains_key(id))
    {
        return Err(invalid(format!(
            "{context} requires 1..2048 distinct live component faces"
        )));
    }
    let simple = |f: &PolyFace| f.hole_starts.is_empty() && (3..=4).contains(&f.vertices.len());
    if faces.iter().any(|id| !simple(&source.faces[id])) {
        return Err(unsupported(format!(
            "{context} v1 source requires simple triangles or quads"
        )));
    }
    if plane
        .origin
        .iter()
        .chain(&plane.normal)
        .any(|x| !x.is_finite())
        || plane.normal == [0.; 3]
        || rounding_error.is_some_and(|v| !v.is_finite() || v < 0.)
    {
        return Err(invalid(if rounding_error.is_some() {
            format!(
                "{context} requires finite plane, nonzero normal and nonnegative finite max_rounding_error"
            )
        } else {
            format!("{context} requires finite plane and nonzero normal")
        }));
    }
    if faces
        .iter()
        .map(|id| source.faces[id].vertices.len() - 2)
        .sum::<usize>()
        > 2048
    {
        return Err(unsupported(format!(
            "{context} selected source exceeds 2048 physical triangles"
        )));
    }
    validate(source)?;
    merge_vertices::manifold(source)
        .map_err(|e| unsupported(format!("{context} source manifold: {e}")))?;
    let signs = transverse(source, faces, plane)?;
    let selected_only = source.faces.values().any(|f| !simple(f));
    // Preserve the original full-source exact-kernel route and diagnostics for
    // the entire previously supported domain. Extract only for the new domain.
    let working = if selected_only {
        let selected = faces.iter().copied().collect::<BTreeSet<_>>();
        let mut subset = source.clone();
        subset.faces.retain(|id, _| selected.contains(id));
        subset
            .game_attributes
            .uv1
            .retain(|id, _| selected.contains(id));
        subset
            .game_attributes
            .colors
            .retain(|id, _| selected.contains(id));
        subset.vertices.retain(|id, _| signs.contains_key(id));
        subset
            .edges
            .retain(|_, e| e.vertices.iter().all(|v| signs.contains_key(v)));
        // Keep global next_id: newly allocated identities cannot alias any
        // protected face, edge, vertex or valid isolated source vertex.
        frozen_source(&subset)?
    } else {
        frozen_source(source)?
    };
    Ok(Input {
        signs,
        working,
        selected_only,
    })
}
pub(super) fn restore(
    source: &PolyMesh,
    selected: &[FaceId],
    signs: &BTreeMap<VertexId, bool>,
    mesh: &mut PolyMesh,
) -> Result<(), ModelError> {
    let selected = selected.iter().copied().collect::<BTreeSet<_>>();
    for (&id, point) in &source.vertices {
        if !signs.contains_key(&id) {
            if mesh.vertices.insert(id, *point).is_some() {
                return Err(invalid(
                    "ordinary plane trim protected vertex identity collision",
                ));
            }
        }
    }
    for (&id, face) in &source.faces {
        if !selected.contains(&id) {
            if mesh.faces.insert(id, face.clone()).is_some() {
                return Err(invalid(
                    "ordinary plane trim protected face identity collision",
                ));
            }
            if let Some(data) = source.game_attributes.uv1.get(&id) {
                mesh.game_attributes.uv1.insert(id, data.clone());
            }
            if let Some(data) = source.game_attributes.colors.get(&id) {
                mesh.game_attributes.colors.insert(id, data.clone());
            }
        }
    }
    for (&id, edge) in &source.edges {
        if edge.vertices.iter().all(|v| !signs.contains_key(v))
            && mesh.edges.insert(id, edge.clone()).is_some()
        {
            return Err(invalid(
                "ordinary plane trim protected edge identity collision",
            ));
        }
    }
    Ok(())
}
/// Match the existing f64 edge/altitude feature policy on unchanged ordinary
/// physical triangles, including actual holes and undeclared quad diagonals.
pub(super) fn protected_feature(source: &PolyMesh, selected: &[FaceId]) -> Result<f64, ModelError> {
    let selected = selected.iter().copied().collect::<BTreeSet<_>>();
    let mut feature = f64::INFINITY;
    for (&id, face) in &source.faces {
        if selected.contains(&id) {
            continue;
        }
        for triangle in face_triangles(source, face)? {
            let p = triangle.map(|i| source.vertices[&face.vertices[i]].map(f64::from));
            let minus = |a: [f64; 3], b: [f64; 3]| std::array::from_fn(|k| a[k] - b[k]);
            let normal = cross(minus(p[1], p[0]), minus(p[2], p[0]));
            let area = dot(normal, normal).sqrt();
            for i in 0..3 {
                let d = minus(p[i], p[(i + 1) % 3]);
                let length = dot(d, d).sqrt();
                feature = feature.min(length).min(area / length);
            }
        }
    }
    if feature <= 0. || feature.is_nan() {
        return Err(unsupported(
            "ordinary plane trim has collapsed or unresolved local feature",
        ));
    }
    Ok(feature)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn physical_triangle_ceiling_counts_protected_holes() {
        let mesh: PolyMesh = serde_json::from_str(include_str!(
            "../../tests/fixtures/plane-trim-mixed-components.mesh.json"
        ))
        .unwrap();
        assert_eq!(triangulate(&mesh).unwrap().mesh.triangles.len(), 96);
        triangles(&mesh, 96, "test").unwrap();
        assert!(triangles(&mesh, 95, "test").is_err());
        // Counting each 8-corner holed cap as n-2 would incorrectly yield92.
        assert_eq!(
            mesh.faces
                .values()
                .map(|f| f.vertices.len() - 2)
                .sum::<usize>(),
            92
        );
    }
}
