//! Bounded full-profile selection and authored f64 junction controls.
use crate::{
    EntityKind, Result,
    program::{Edit, Program, Scalar, Target, failure},
};
use mesh_model::profile_junction_patch::{Guide, Params};

fn point(value: &[Scalar; 3], program: &Program) -> Result<[f64; 3]> {
    Ok([
        value[0].evaluate_f64(program)?,
        value[1].evaluate_f64(program)?,
        value[2].evaluate_f64(program)?,
    ])
}

pub(crate) fn compile(value: &Params<Scalar>, program: &Program) -> Result<Params> {
    if value.incoming.len() != 3 {
        return Err(failure(
            None,
            "profile junction requires three incoming sections",
        ));
    }
    if value.position_guides.len() > 64 {
        return Err(failure(
            None,
            "profile junction accepts at most64 position guides",
        ));
    }
    Ok(Params {
        boundary_anchor: point(&value.boundary_anchor, program)?,
        center_anchor: point(&value.center_anchor, program)?,
        radial_anchor: point(&value.radial_anchor, program)?,
        anchor_tolerance: value.anchor_tolerance.evaluate_f64(program)?,
        max_motion: value.max_motion.evaluate_f64(program)?,
        iterations: value.iterations,
        tolerance: value.tolerance.evaluate_f64(program)?,
        phase: value.phase,
        max_distance: value.max_distance.evaluate_f64(program)?,
        incoming: value.incoming.clone(),
        position_guides: value
            .position_guides
            .iter()
            .map(|guide| {
                Ok(Guide {
                    anchor: point(&guide.anchor, program)?,
                    position: point(&guide.position, program)?,
                })
            })
            .collect::<Result<_>>()?,
    })
}

pub(crate) fn validate_targets(edit: &Edit, primary: &Target) -> Result<()> {
    if matches!(edit, Edit::ProfileJunctionPatch { .. })
        && (primary.entity_kind != EntityKind::Face
            || primary.min_count < 1
            || primary.max_count > 256)
    {
        return Err(failure(
            None,
            "profile junction requires 1..256 count-checked faces",
        ));
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::{Value, json};

    pub(crate) fn params() -> Value {
        json!({"boundary_anchor":[0,0,0],"center_anchor":[2,2,0],
            "radial_anchor":[2,1,0],"anchor_tolerance":0.00001,
            "max_motion":2,"iterations":4096,"tolerance":0.00001,
            "phase":0,"max_distance":1,"incoming":[
                {"boundary_start":0,"boundary_count":5},
                {"boundary_start":25,"boundary_count":5},
                {"boundary_start":50,"boundary_count":5}]})
    }

    // A schema/native fixture; geometric acceptance is tested on the ten-star
    // model fixture and the complete curved-panel workflow.
    pub(crate) fn variant_program() -> Program {
        serde_json::from_value(json!({"version":1,"parameters":{
            "control":{"value":0.100000000000123,"min":0.01,"max":2}},"steps":[
            {"name":"source","action":{"kind":"game_surface","surface":{
                "kind":"grid","size":[4,4],"divisions":[4,4]},"origin":[2,2,0],"material":3}},
            {"name":"junction","action":{"kind":"edit","target":{
                "source":{"kind":"output","step":"source","role":"faces"},
                "entity_kind":"face","min_count":16,"max_count":16},
                "operation":{"kind":"profile_junction_patch","params":params()}}}
        ]}))
        .unwrap()
    }

    #[test]
    fn profile_controls_preserve_authored_f64_and_reject_unbounded_targets() {
        let program = variant_program();
        program.validate().unwrap();
        let mut value = params();
        let scalar = json!({"parameter":"control","scale":0.75,"offset":0.025000000000321});
        value["position_guides"] =
            json!([{"anchor":[scalar,scalar,scalar],"position":[scalar,scalar,scalar]}]);
        for name in ["boundary_anchor", "center_anchor", "radial_anchor"] {
            value[name] = json!([scalar, scalar, scalar]);
        }
        for name in [
            "anchor_tolerance",
            "max_motion",
            "tolerance",
            "max_distance",
        ] {
            value[name] = scalar.clone();
        }
        let compiled = compile(&serde_json::from_value(value.clone()).unwrap(), &program).unwrap();
        let exact = 0.100000000000123_f64 * 0.75 + 0.025000000000321;
        assert_eq!(compiled.boundary_anchor, [exact; 3]);
        assert_eq!(compiled.center_anchor, [exact; 3]);
        assert_eq!(compiled.radial_anchor, [exact; 3]);
        assert_eq!(compiled.position_guides[0].anchor, [exact; 3]);
        assert_eq!(compiled.position_guides[0].position, [exact; 3]);
        for result in [
            compiled.anchor_tolerance,
            compiled.max_motion,
            compiled.tolerance,
            compiled.max_distance,
        ] {
            assert_eq!(result, exact);
            assert_ne!(result, f64::from(result as f32));
        }
        value["unexpected"] = json!(true);
        assert!(serde_json::from_value::<Params<Scalar>>(value).is_err());
        for (field, value) in [
            ("max_count", json!(257)),
            ("min_count", json!(0)),
            ("entity_kind", json!("vertex")),
        ] {
            let mut invalid = serde_json::to_value(&program).unwrap();
            invalid["steps"][1]["action"]["target"][field] = value;
            assert!(
                serde_json::from_value::<Program>(invalid)
                    .unwrap()
                    .validate()
                    .is_err()
            );
        }
    }
}
