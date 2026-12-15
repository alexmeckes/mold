//! Scalar controls for generated support rows and physical spacing profiles.
use crate::{
    Result,
    program::{Program, Scalar, values},
};
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Insert {
    pub start_anchor: [Scalar; 3],
    pub end_anchor: [Scalar; 3],
    pub anchor_tolerance: Scalar,
    pub max_distance: Scalar,
}
impl Insert {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::solved_quad_strip_insert::Params> {
        Ok(mesh_model::solved_quad_strip_insert::Params {
            start_anchor: values(&self.start_anchor, p)?,
            end_anchor: values(&self.end_anchor, p)?,
            anchor_tolerance: self.anchor_tolerance.evaluate(p)?,
            max_distance: self.max_distance.evaluate(p)?,
        })
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Rail {
    pub vertex_anchor: [Scalar; 3],
    pub toward_anchor: [Scalar; 3],
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    pub at: Scalar,
    pub distance: Scalar,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CyclicRow {
    pub seam_anchor: [Scalar; 3],
    pub direction_anchor: [Scalar; 3],
    pub ordering_tolerance: Scalar,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(transform = mesh_model::profile_quad_row::ordering_schema)]
pub struct Profile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_anchor: Option<[Scalar; 3]>,
    pub anchor_tolerance: Scalar,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cyclic: Option<CyclicRow>,
    #[serde(default)]
    pub pin_anchors: Vec<[Scalar; 3]>,
    pub rails: Vec<Rail>,
    pub profile: Vec<Sample>,
    pub taper_length: Scalar,
    pub max_distance: Scalar,
}
impl Profile {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::profile_quad_row::Params> {
        if self.pin_anchors.len() > 32
            || self.rails.len() > 32
            || !(2..=32).contains(&self.profile.len())
        {
            return Err(crate::program::failure(
                None,
                "profile support row exceeds bounded controls",
            ));
        }
        if self.cyclic.is_some() == self.start_anchor.is_some() {
            return Err(crate::program::failure(
                None,
                "profile row requires exactly one ordering form: start_anchor or cyclic",
            ));
        }
        if self.cyclic.is_some()
            && self.profile[0].distance.evaluate_f64(p)?
                != self.profile.last().unwrap().distance.evaluate_f64(p)?
        {
            return Err(crate::program::failure(
                None,
                "cyclic row authored profile distances must agree exactly at 0 and 1",
            ));
        }
        Ok(mesh_model::profile_quad_row::Params {
            cyclic: self
                .cyclic
                .as_ref()
                .map(|c| -> Result<_> {
                    let values64 = |a: &[Scalar; 3]| -> Result<[f64; 3]> {
                        Ok([
                            a[0].evaluate_f64(p)?,
                            a[1].evaluate_f64(p)?,
                            a[2].evaluate_f64(p)?,
                        ])
                    };
                    Ok(mesh_model::profile_quad_row::CyclicRow {
                        seam_anchor: values64(&c.seam_anchor)?,
                        direction_anchor: values64(&c.direction_anchor)?,
                        ordering_tolerance: c.ordering_tolerance.evaluate_f64(p)?,
                    })
                })
                .transpose()?,
            start_anchor: self
                .start_anchor
                .as_ref()
                .map(|a| values(a, p))
                .transpose()?,
            anchor_tolerance: self.anchor_tolerance.evaluate(p)?,
            pin_anchors: self
                .pin_anchors
                .iter()
                .map(|v| values(v, p))
                .collect::<Result<_>>()?,
            rails: self
                .rails
                .iter()
                .map(|r| {
                    Ok(mesh_model::profile_quad_row::Rail {
                        vertex_anchor: values(&r.vertex_anchor, p)?,
                        toward_anchor: values(&r.toward_anchor, p)?,
                    })
                })
                .collect::<Result<_>>()?,
            profile: self
                .profile
                .iter()
                .map(|s| {
                    Ok(mesh_model::profile_quad_row::Sample {
                        at: s.at.evaluate(p)?,
                        distance: s.distance.evaluate(p)?,
                    })
                })
                .collect::<Result<_>>()?,
            taper_length: self.taper_length.evaluate(p)?,
            max_distance: self.max_distance.evaluate(p)?,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn support_row_scalars_resolve_all_physical_and_anchor_controls() {
        let program:Program=serde_json::from_value(serde_json::json!({"version":1,"parameters":{"n":{"value":0.025,"min":0.001,"max":1.}},"steps":[]})).unwrap();
        let p:Profile=serde_json::from_value(serde_json::json!({"start_anchor":[{"parameter":"n"},0,0],"anchor_tolerance":{"parameter":"n"},"pin_anchors":[[0,{"parameter":"n"},0]],"rails":[{"vertex_anchor":[0,0,{"parameter":"n"}],"toward_anchor":[0,1,0]}],"profile":[{"at":0,"distance":{"parameter":"n"}},{"at":1,"distance":0.02}],"taper_length":{"parameter":"n"},"max_distance":{"parameter":"n"}})).unwrap();
        let out = p.compile(&program).unwrap();
        assert_eq!(out.start_anchor.unwrap()[0], 0.025);
        assert_eq!(out.anchor_tolerance, 0.025);
        assert_eq!(out.pin_anchors[0][1], 0.025);
        assert_eq!(out.rails[0].vertex_anchor[2], 0.025);
        assert_eq!(out.profile[0].distance, 0.025);
        assert_eq!(out.taper_length, 0.025);
        assert_eq!(out.max_distance, 0.025);
    }
}
