//! World-space section placement controls retain authored binary64 arithmetic.
use crate::{
    EntityKind, Result,
    program::{Edit, Program, Scalar, Target, failure},
};
pub type Params = mesh_model::section_extrude::Params<Scalar>;
pub(crate) fn compile(params: &Params, p: &Program) -> Result<mesh_model::section_extrude::Params> {
    // Exactly one evaluation per Scalar leaf; no local-XY f32 conversion.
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
    let start_offset = params.start_offset.evaluate_f64(p)?;
    let thickness = params.thickness.evaluate_f64(p)?;
    let coordinate_bound = params.coordinate_bound.evaluate_f64(p)?;
    let max_rounding_error = params.max_rounding_error.evaluate_f64(p)?;
    if thickness <= 0. || coordinate_bound <= 0. || max_rounding_error < 0. {
        return Err(failure(
            None,
            "section extrusion requires positive thickness and coordinate_bound, and nonnegative max_rounding_error",
        ));
    }
    Ok(mesh_model::section_extrude::Params {
        plane: mesh_model::plane_trim::Plane { origin, normal },
        start_offset,
        thickness,
        material: params.material,
        coordinate_bound,
        max_rounding_error,
    })
}
pub(crate) fn dependencies<'a>(edit: &'a Edit, primary: &Target) -> Result<Vec<&'a Target>> {
    if matches!(edit, Edit::ExtrudeSection { .. })
        && (primary.entity_kind != EntityKind::Face
            || primary.min_count < 1
            || primary.max_count > 2048
            || primary.min_count > primary.max_count)
    {
        return Err(failure(
            None,
            "section extrusion requires count-checked 1..2048 faces forming complete closed components",
        ));
    }
    Ok(vec![])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn section_extrude_controls_keep_all_authored_f64_leaves() {
        let h = f64::from_bits(0.5_f64.to_bits() + 1);
        let o = f64::from_bits(6.25_f64.to_bits() + 1);
        let p:Program=serde_json::from_value(serde_json::json!({"version":1,"parameters":{"h":{"value":h,"min":0,"max":1},"o":{"value":o,"min":0,"max":8}},"steps":[]})).unwrap();
        let params:Params=serde_json::from_value(serde_json::json!({"plane":{"origin":[0,0,{"parameter":"h"}],"normal":[-0.75,0,1]},"start_offset":{"parameter":"o"},"thickness":0.3125,"material":71,"coordinate_bound":32,"max_rounding_error":1e-7})).unwrap();
        let result = compile(&params, &p).unwrap();
        assert_eq!(result.plane.origin[2].to_bits(), h.to_bits());
        assert_eq!(result.start_offset.to_bits(), o.to_bits());
        assert_ne!(result.plane.origin[2], f64::from(h as f32));
        assert_ne!(result.start_offset, f64::from(o as f32));
        assert_eq!(result.plane.normal, [-0.75, 0., 1.]);
        assert_eq!(result.thickness, 0.3125);
        assert_eq!(result.coordinate_bound, 32.);
        assert_eq!(result.max_rounding_error, 1e-7);
    }
}
