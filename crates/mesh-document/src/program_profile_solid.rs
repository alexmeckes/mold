//! Profile-solid controls preserve authored f64 arithmetic during regeneration.
use crate::Result;
use crate::program::{Program, Scalar};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProfileStation {
    pub height: Scalar,
    pub offset: Scalar,
}
impl ProfileStation {
    fn compile(&self, p: &Program) -> Result<mesh_model::profile_solid::ProfileStation> {
        Ok(mesh_model::profile_solid::ProfileStation {
            height: self.height.evaluate_f64(p)?,
            offset: self.offset.evaluate_f64(p)?,
        })
    }
}
fn stations(
    values: &[ProfileStation],
    p: &Program,
) -> Result<Vec<mesh_model::profile_solid::ProfileStation>> {
    values.iter().map(|station| station.compile(p)).collect()
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProfileExtrudeDraftParams {
    pub height: Scalar,
    pub top_offset: Scalar,
}
impl ProfileExtrudeDraftParams {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::profile_solid::ProfileExtrudeDraftParams> {
        Ok(mesh_model::profile_solid::ProfileExtrudeDraftParams {
            height: self.height.evaluate_f64(p)?,
            top_offset: self.top_offset.evaluate_f64(p)?,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProfileExtrudeSteppedParams {
    pub stations: Vec<ProfileStation>,
}
impl ProfileExtrudeSteppedParams {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::profile_solid::ProfileExtrudeSteppedParams> {
        Ok(mesh_model::profile_solid::ProfileExtrudeSteppedParams {
            stations: stations(&self.stations, p)?,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProfileHollowParams {
    pub wall: Scalar,
    pub floor: Scalar,
    pub stations: Vec<ProfileStation>,
}
impl ProfileHollowParams {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::profile_solid::ProfileHollowParams> {
        Ok(mesh_model::profile_solid::ProfileHollowParams {
            wall: self.wall.evaluate_f64(p)?,
            floor: self.floor.evaluate_f64(p)?,
            stations: stations(&self.stations, p)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_authored_controls_keep_f64_values() {
        let p: Program =
            serde_json::from_value(serde_json::json!({"version":1,"parameters":{},"steps":[]}))
                .unwrap();
        let precise = 0.123456789012345;
        let scalar = || serde_json::from_value(serde_json::json!(precise)).unwrap();
        let draft = ProfileExtrudeDraftParams {
            height: scalar(),
            top_offset: scalar(),
        }
        .compile(&p)
        .unwrap();
        assert_eq!((draft.height, draft.top_offset), (precise, precise));
        let station = || ProfileStation {
            height: scalar(),
            offset: scalar(),
        };
        let stepped = ProfileExtrudeSteppedParams {
            stations: vec![station()],
        }
        .compile(&p)
        .unwrap();
        assert_eq!(
            (stepped.stations[0].height, stepped.stations[0].offset),
            (precise, precise)
        );
        let hollow = ProfileHollowParams {
            wall: scalar(),
            floor: scalar(),
            stations: vec![station()],
        }
        .compile(&p)
        .unwrap();
        assert_eq!((hollow.wall, hollow.floor), (precise, precise));
        assert_eq!(
            (hollow.stations[0].height, hollow.stations[0].offset),
            (precise, precise)
        );
    }
}
