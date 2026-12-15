//! Rigid surface attachments over immutable selected physical triangles.
use super::*;
#[derive(Debug, Clone)]
pub struct Controls {
    pub projection: conform::Projection,
    pub max_distance: f32,
    pub normal_policy: conform::NormalPolicy,
    pub ambiguity: conform::AmbiguityPolicy,
    pub anchor: [f64; 3],
    pub source_forward: [f64; 3],
    pub source_up: [f64; 3],
    pub target_forward: [f64; 3],
    pub normal_offset: f64,
    pub roll: f64,
}
#[derive(Debug, Clone)]
pub struct Attachment {
    pub origin: [f64; 3],
    pub contact: conform::ProjectionSample,
    pub contact_vertices: [VertexId; 3],
    pub normal_vertices: [VertexId; 3],
    pub translation: [f64; 3],
    pub rotation: [[f64; 3]; 3],
}
fn unit(v: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let n = v[0].hypot(v[1]).hypot(v[2]);
    if !n.is_finite() || n <= 1e-12 {
        return Err(invalid(
            "surface attachment requires finite noncollapsed frame directions",
        ));
    }
    Ok(v.map(|x| x / n))
}
fn project(v: [f64; 3], normal: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let v = unit(v)?;
    let d = dot(v, normal);
    unit(std::array::from_fn(|i| v[i] - d * normal[i]))
}
/// Preserve selected face/vertex/edge identities and attributes. Projection uses
/// the selected surface's shading context, never an implicit unselected target.
pub fn inspect(
    target: &PolyMesh,
    faces: &[FaceId],
    samples: &[[f64; 3]],
    c: &Controls,
) -> Result<Vec<Attachment>, ModelError> {
    if !(1..=16).contains(&samples.len()) {
        return Err(invalid("surface attachment requires 1..16 samples"));
    }
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    if selected.is_empty()
        || selected.len() != faces.len()
        || selected.iter().any(|f| !target.faces.contains_key(f))
    {
        return Err(invalid(
            "surface attachment requires unique live target faces",
        ));
    }
    let surface = game::extract(target, faces, game::RegionCap::Open)?;
    let su = unit(c.source_up)?;
    let sf = project(c.source_forward, su)?;
    let sr = cross(su, sf);
    if !c.normal_offset.is_finite()
        || !c.roll.is_finite()
        || c.anchor.iter().any(|v| !v.is_finite())
    {
        return Err(invalid(
            "surface attachment anchor, offset and roll must be finite",
        ));
    }
    let triangles = triangulate(&surface)?;
    let report = conform::inspect_projection_precise(
        &surface,
        samples,
        &c.projection,
        c.max_distance,
        c.normal_policy,
        c.ambiguity,
    )?;
    report
        .samples
        .into_iter()
        .enumerate()
        .map(|(index, hit)| {
            let contact = hit.ok_or_else(|| {
                invalid(format!(
                    "surface attachment sample {index} missed selected target within max_distance"
                ))
            })?;
            let normal = unit(contact.normal)?;
            let f = project(c.target_forward, normal).map_err(|e| {
                invalid(format!(
                    "surface attachment sample {index} tangent frame: {e}"
                ))
            })?;
            let (sin, cos) = c.roll.sin_cos();
            let side = cross(normal, f);
            let f = std::array::from_fn(|k| cos * f[k] + sin * side[k]);
            let right = cross(normal, f);
            let rotation = std::array::from_fn(|i| {
                std::array::from_fn(|j| right[i] * sr[j] + normal[i] * su[j] + f[i] * sf[j])
            });
            let translation = std::array::from_fn(|i| {
                contact.point[i] + c.normal_offset * normal[i] - dot(rotation[i], c.anchor)
            });
            let contact_vertices = triangles.mesh.triangles[contact.triangle]
                .map(|v| triangles.vertex_ids[v as usize]);
            let normal_vertices = triangles.mesh.triangles[contact.normal_triangle]
                .map(|v| triangles.vertex_ids[v as usize]);
            Ok(Attachment {
                contact_vertices,
                normal_vertices,
                origin: samples[index],
                contact,
                translation,
                rotation,
            })
        })
        .collect()
}
/// Compose target-local attachment, immutable source adjustment, then explicit
/// target-part-to-asset placement in f64 before the single checked conversion.
pub fn frame(
    a: &Attachment,
    base: assembly::FrameComponents,
    target: &assembly::Frame,
    tolerance: f64,
) -> Result<assembly::Frame, ModelError> {
    target.validate()?;
    let (t, r) = base;
    let local_t = std::array::from_fn(|i| a.translation[i] + dot(a.rotation[i], t));
    let local_r: [[f64; 3]; 3] = std::array::from_fn(|i| {
        std::array::from_fn(|j| (0..3).map(|k| a.rotation[i][k] * r[k][j]).sum())
    });
    let tr = target.rotation.map(|r| r.map(f64::from));
    let translation =
        std::array::from_fn(|i| f64::from(target.translation[i]) + dot(tr[i], local_t));
    let rotation = std::array::from_fn(|i| {
        std::array::from_fn(|j| (0..3).map(|k| tr[i][k] * local_r[k][j]).sum())
    });
    assembly::checked_frame(translation, rotation, tolerance)
}
