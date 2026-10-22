//! Deterministic approximate surface projection onto an immutable external mesh.
//! Target queries use the owned BVH; positive offsets follow oriented triangle
//! normals, never vertex normals or an unrelated nearest face's attributes.
use super::*;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Projection {
    Nearest,
    Directional { direction: [f32; 3] },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MissPolicy {
    Reject,
    Keep,
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply(
    source: &PolyMesh,
    vertices: &[VertexId],
    target: &PolyMesh,
    projection: &Projection,
    max_distance: f32,
    offset: f32,
    miss: MissPolicy,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
) -> Result<(), ModelError> {
    validate(source)?;
    validate(target)?;
    let selected = vertices.iter().copied().collect::<BTreeSet<_>>();
    if selected.is_empty()
        || selected.len() != vertices.len()
        || selected.len() > 1024
        || source.faces.len() > 8192
        || selected.iter().any(|v| !source.vertices.contains_key(v))
    {
        return Err(invalid(
            "conform requires1..1024 unique live vertices and<=8192 source faces",
        ));
    }
    if source.faces.values().any(|f| {
        f.vertices.iter().any(|v| selected.contains(v))
            && f.vertices.iter().any(|v| !selected.contains(v))
    }) {
        return Err(unsupported("conform requires complete selected components"));
    }
    if !max_distance.is_finite()
        || max_distance <= 0.
        || max_distance > 1e6
        || !offset.is_finite()
        || offset.abs() > 1e6
    {
        return Err(invalid(
            "conform distance must be in(0,1e6] and offset finite within1e6",
        ));
    }
    if let Projection::Directional { direction } = projection {
        let length = dot(direction.map(f64::from), direction.map(f64::from));
        if !length.is_finite() || length <= 0. {
            return Err(invalid(
                "conform directional projection requires finite nonzero direction",
            ));
        }
    }
    let derived = triangulate(target)?;
    if derived.mesh.triangles.is_empty() || derived.mesh.triangles.len() > 2048 {
        return Err(unsupported("conform target requires1..2048 triangles"));
    }
    let index = spatial::SpatialIndex::new(target)?;
    let mut candidate = source.clone();
    let mut staged = BTreeMap::new();
    for &id in &selected {
        let p = source.vertices[&id].map(f64::from);
        let hit = match projection {
            Projection::Nearest => index.nearest(p)?,
            Projection::Directional { direction } => index.ray_cast(p, direction.map(f64::from))?,
        };
        let Some(hit) = hit.filter(|h| h.distance <= f64::from(max_distance)) else {
            if miss == MissPolicy::Reject {
                return Err(unsupported(format!(
                    "conform projection missed vertex{} within max_distance",
                    id.0
                )));
            }
            continue;
        };
        let triangle =
            derived.mesh.triangles[hit.triangle].map(|i| derived.mesh.positions[i as usize]);
        let normal = cross(sub(triangle[1], triangle[0]), sub(triangle[2], triangle[0]));
        let length = dot(normal, normal).sqrt();
        if length <= 0. || !length.is_finite() {
            return Err(unsupported("conform hit degenerate target triangle"));
        }
        let expected = std::array::from_fn::<_, 3, _>(|k| {
            hit.point[k] + normal[k] / length * f64::from(offset)
        });
        let position = expected.map(|x| x as f32);
        let tolerance = f64::from(max_distance).max(f64::from(offset.abs())) * 2e-6;
        if expected
            .iter()
            .zip(position)
            .any(|(a, b)| !b.is_finite() || (*a - f64::from(b)).abs() > tolerance)
        {
            return Err(unsupported(
                "conform exceeds projection-distance-relative f32 error bound2e-6",
            ));
        }
        candidate.vertices.insert(id, position);
        staged.insert(
            id,
            PositionRecipe {
                vertex: id,
                terms: vec![],
                matrix: IDENTITY,
                offset: position,
            },
        );
    }
    crate::lattice::declare_quads(&mut candidate, &selected);
    validate(&candidate)?;
    spatial::reject_intersections(&candidate)?;
    recipes.extend(staged);
    Ok(())
}
