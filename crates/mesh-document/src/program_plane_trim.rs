//! Ordinary selected plane controls retain their authored binary64 values.
use crate::{
    EntityKind, Result,
    program::{Edit, Program, Scalar, Target, failure},
};
pub type Params = mesh_model::plane_trim::Params<Scalar>;
pub(crate) fn compile(params: &Params, p: &Program) -> Result<mesh_model::plane_trim::Params> {
    let origin = [
        params.plane.origin[0].evaluate_f64(p)?,
        params.plane.origin[1].evaluate_f64(p)?,
        params.plane.origin[2].evaluate_f64(p)?,
    ];
    let normal = [
        params.plane.normal[0].evaluate_f64(p)?,
        params.plane.normal[1].evaluate_f64(p)?,
        params.plane.normal[2].evaluate_f64(p)?,
    ];
    let max_rounding_error = params.max_rounding_error.evaluate_f64(p)?;
    if max_rounding_error < 0. {
        return Err(failure(
            None,
            "plane trim max_rounding_error must be finite and nonnegative",
        ));
    }
    Ok(mesh_model::plane_trim::Params {
        plane: mesh_model::plane_trim::Plane { origin, normal },
        keep: params.keep,
        cap: params.cap,
        material: params.material,
        max_rounding_error,
    })
}
pub(crate) fn dependencies<'a>(edit: &'a Edit, primary: &Target) -> Result<Vec<&'a Target>> {
    if matches!(edit, Edit::PlaneTrim { .. })
        && (primary.entity_kind != EntityKind::Face
            || primary.min_count < 1
            || primary.max_count > 2048)
    {
        return Err(failure(
            None,
            "plane trim requires count-checked 1..2048 faces forming complete closed components",
        ));
    }
    Ok(vec![])
}
