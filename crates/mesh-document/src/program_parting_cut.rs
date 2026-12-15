//! Bounded selected physical kerfs retain all eight authored f64 Scalar leaves.
use crate::{
    EntityKind, Result,
    program::{Edit, Program, Scalar, Target, failure},
};
pub type Params = mesh_model::parting_cut::Params<Scalar>;
pub(crate) fn compile(params: &Params, p: &Program) -> Result<mesh_model::parting_cut::Params> {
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
    let kerf_width = params.kerf_width.evaluate_f64(p)?;
    let max_rounding_error = params.max_rounding_error.evaluate_f64(p)?;
    if kerf_width <= 0. || max_rounding_error < 0. {
        return Err(failure(
            None,
            "parting_cut requires positive finite kerf_width and nonnegative finite max_rounding_error",
        ));
    }
    Ok(mesh_model::parting_cut::Params {
        plane: mesh_model::plane_trim::Plane { origin, normal },
        kerf_width,
        negative_material: params.negative_material,
        positive_material: params.positive_material,
        max_rounding_error,
    })
}
pub(crate) fn dependencies<'a>(edit: &'a Edit, primary: &Target) -> Result<Vec<&'a Target>> {
    if matches!(edit, Edit::PartingCut { .. })
        && (primary.entity_kind != EntityKind::Face
            || primary.min_count < 1
            || primary.max_count > 2048
            || primary.min_count > primary.max_count)
    {
        return Err(failure(
            None,
            "parting_cut requires count-checked 1..2048 faces forming complete closed components",
        ));
    }
    Ok(vec![])
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn parting_cut_controls_evaluate_eight_f64_leaves_without_narrowing() {
        let p:Program=serde_json::from_value(json!({"version":1,"parameters":{"height":{"value":1.0000000000000002,"min":0,"max":4}},"steps":[]})).unwrap();
        let controls:Params=serde_json::from_value(json!({"plane":{"origin":[0,0,{"parameter":"height"}],"normal":[-0.75,0,1]},"kerf_width":0.625,"negative_material":81,"positive_material":82,"max_rounding_error":0})).unwrap();
        let v = compile(&controls, &p).unwrap();
        assert_eq!(v.plane.origin[2].to_bits(), 1.0000000000000002f64.to_bits());
        assert_eq!(v.kerf_width, 0.625);
        for (width, error) in [(0., 0.), (-1., 0.), (1., -1.)] {
            let mut q = controls.clone();
            q.kerf_width = Scalar::Literal(width);
            q.max_rounding_error = Scalar::Literal(error);
            assert!(compile(&q, &p).is_err());
        }
    }
}
