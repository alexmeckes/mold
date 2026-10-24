//! Uniform authored-direction separation of already detailed open quad sheets.
//!
//! The ideal skins are translations of the source, retaining its detailed profile
//! within the represented-position audits and its exact construction diagonals.
//! Thickness measures paired-vertex separation
//! along the normalized direction, not normal distance from the source surface.
//! The direction must point strictly into every source triangle's positive
//! hemisphere. All existing shell precision, contact and topology audits apply.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DirectionalQuadShellParams {
    pub thickness: f64,
    pub placement: variable_shell::ShellPlacement,
    /// Finite nonzero authored direction; normalized in f64 before construction.
    pub direction: [f64; 3],
}

pub(crate) fn plan(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &DirectionalQuadShellParams,
) -> Result<OperationPlan, ModelError> {
    if params.direction.iter().any(|x| !x.is_finite()) {
        return Err(invalid("directional quad shell direction must be finite"));
    }
    // Scale first: normalization must neither overflow nor underflow for finite
    // authored vectors. Scaling a direction does not change its meaning.
    let scale = params.direction.iter().fold(0_f64, |a, x| a.max(x.abs()));
    if scale == 0. {
        return Err(invalid("directional quad shell direction must be nonzero"));
    }
    let scaled = params.direction.map(|x| x / scale);
    let length = scaled.iter().map(|x| x * x).sum::<f64>().sqrt();
    let direction = scaled.map(|x| x / length);
    quad_shell::plan_directional(source, faces, params.thickness, params.placement, direction)
}
