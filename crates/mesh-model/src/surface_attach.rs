//! Rigid, attributed component copies seated on explicitly selected triangles.
//! Samples are reprojection origins, never baked contact positions. No welding
//! or collision avoidance is implied; optional document validation remains active.
use super::*;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SurfaceAttachParams {
    pub samples: Vec<[f32; 3]>,
    pub projection: conform::Projection,
    pub max_distance: f32,
    pub normal_offset: f32,
    pub anchor: [f32; 3],
    pub source_forward: [f32; 3],
    pub source_up: [f32; 3],
    pub target_forward: [f32; 3],
    pub normal_policy: conform::NormalPolicy,
    pub ambiguity: conform::AmbiguityPolicy,
    pub keep_original: bool,
}
fn unit(v: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let n = dot(v, v).sqrt();
    if !n.is_finite() || n <= 1e-12 {
        return Err(invalid(
            "surface attachment requires finite nonparallel frame axes",
        ));
    }
    Ok(v.map(|x| x / n))
}
fn tangent(v: [f64; 3], n: [f64; 3]) -> Result<[f64; 3], ModelError> {
    unit(std::array::from_fn(|i| v[i] - dot(v, n) * n[i]))
}
/// Actual triangle contacts, barycentrics, oriented normals and ambiguity details.
/// Target IDs are retained. Only these selected faces participate in projection.
pub fn inspect_contacts(
    source: &PolyMesh,
    target_faces: &[FaceId],
    params: &SurfaceAttachParams,
) -> Result<conform::ProjectionReport, ModelError> {
    if !(1..=16).contains(&params.samples.len())
        || !params.normal_offset.is_finite()
        || params.anchor.iter().any(|x| !x.is_finite())
    {
        return Err(invalid(
            "surface attachment requires 1..16 samples and finite offset/anchor",
        ));
    }
    let unique = target_faces.iter().copied().collect::<BTreeSet<_>>();
    if unique.is_empty()
        || unique.len() != target_faces.len()
        || unique.iter().any(|f| !source.faces.contains_key(f))
    {
        return Err(invalid(
            "surface attachment requires unique existing target faces",
        ));
    }
    let target = game::extract(source, target_faces, game::RegionCap::Open)?;
    let report = conform::inspect_projection(
        &target,
        &params.samples,
        &params.projection,
        params.max_distance,
        params.normal_policy,
        params.ambiguity,
    )?;
    if report.samples.iter().any(Option::is_none) {
        return Err(invalid(
            "surface attachment sample missed selected target within max_distance",
        ));
    }
    Ok(report)
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn build(
    source: &PolyMesh,
    out: &mut PolyMesh,
    faces: &[FaceId],
    target_faces: &[FaceId],
    params: &SurfaceAttachParams,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<repetition::RepeatOutput, ModelError> {
    let (_, vertices) = repetition::complete_selection(source, faces)?;
    if target_faces
        .iter()
        .filter_map(|f| source.faces.get(f))
        .any(|f| f.vertices.iter().any(|v| vertices.contains(v)))
    {
        return Err(invalid(
            "surface attachment source and target must be disjoint",
        ));
    }
    let report = inspect_contacts(source, target_faces, params)?;
    let up = unit(params.source_up.map(f64::from))?;
    let forward = tangent(params.source_forward.map(f64::from), up)?;
    let right = cross(up, forward);
    let mut transforms = vec![];
    for hit in report.samples.into_iter().flatten() {
        let u = hit.normal;
        let f = tangent(params.target_forward.map(f64::from), u)?;
        let r = cross(u, f);
        let matrix = std::array::from_fn::<_, 3, _>(|i| {
            std::array::from_fn(|j| r[i] * right[j] + u[i] * up[j] + f[i] * forward[j])
        });
        let anchor = params.anchor.map(f64::from);
        let offset = std::array::from_fn(|i| {
            hit.point[i] + f64::from(params.normal_offset) * u[i] - dot(matrix[i], anchor)
        });
        transforms.push((matrix, offset, false));
    }
    repetition::copies(
        source,
        out,
        faces,
        transforms,
        params.keep_original,
        recipes,
        provenance,
    )
}
