//! Building constructor controls retain authored f64 arithmetic during regeneration.
use crate::{
    Result,
    program::{Program, Scalar},
};
use serde::{Deserialize, Serialize};
fn pair(v: &[Scalar; 2], p: &Program) -> Result<[f64; 2]> {
    Ok([v[0].evaluate_f64(p)?, v[1].evaluate_f64(p)?])
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WallOpeningPosition {
    Fraction { value: Scalar },
    Distance { value: Scalar },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WallOpening {
    pub segment: u32,
    pub position: WallOpeningPosition,
    pub width: Scalar,
    pub sill: Scalar,
    pub height: Scalar,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WallPath {
    pub nodes: Vec<[Scalar; 2]>,
    pub segments: Vec<[u32; 2]>,
    pub thickness: Scalar,
    pub base_elevation: Scalar,
    pub top_elevation: Scalar,
    #[serde(default)]
    pub openings: Vec<WallOpening>,
    pub material: u32,
}
impl WallPath {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::wall_path::WallPathParams> {
        use mesh_model::wall_path as w;
        Ok(w::WallPathParams {
            nodes: self
                .nodes
                .iter()
                .map(|v| pair(v, p))
                .collect::<Result<_>>()?,
            segments: self.segments.clone(),
            thickness: self.thickness.evaluate_f64(p)?,
            base_elevation: self.base_elevation.evaluate_f64(p)?,
            top_elevation: self.top_elevation.evaluate_f64(p)?,
            openings: self
                .openings
                .iter()
                .map(|o| {
                    Ok(w::WallOpening {
                        segment: o.segment,
                        position: match &o.position {
                            WallOpeningPosition::Fraction { value } => {
                                w::WallOpeningPosition::Fraction {
                                    value: value.evaluate_f64(p)?,
                                }
                            }
                            WallOpeningPosition::Distance { value } => {
                                w::WallOpeningPosition::Distance {
                                    value: value.evaluate_f64(p)?,
                                }
                            }
                        },
                        width: o.width.evaluate_f64(p)?,
                        sill: o.sill.evaluate_f64(p)?,
                        height: o.height.evaluate_f64(p)?,
                    })
                })
                .collect::<Result<_>>()?,
            material: self.material,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum RoofFootprint {
    Rectangle {
        min: [Scalar; 2],
        size: [Scalar; 2],
    },
    JoinedWings {
        min: [Scalar; 2],
        main_length: Scalar,
        main_depth: Scalar,
        wing_width: Scalar,
        wing_length: Scalar,
    },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BuildingRoof {
    pub footprint: RoofFootprint,
    pub style: mesh_model::building_roof::RoofStyle,
    pub eave_height: Scalar,
    pub pitch: Scalar,
    pub thickness: Scalar,
    pub overhang: Scalar,
    pub material: u32,
}
impl BuildingRoof {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::building_roof::BuildingRoofParams> {
        use mesh_model::building_roof as r;
        Ok(r::BuildingRoofParams {
            footprint: match &self.footprint {
                RoofFootprint::Rectangle { min, size } => r::RoofFootprint::Rectangle {
                    min: pair(min, p)?,
                    size: pair(size, p)?,
                },
                RoofFootprint::JoinedWings {
                    min,
                    main_length,
                    main_depth,
                    wing_width,
                    wing_length,
                } => r::RoofFootprint::JoinedWings {
                    min: pair(min, p)?,
                    main_length: main_length.evaluate_f64(p)?,
                    main_depth: main_depth.evaluate_f64(p)?,
                    wing_width: wing_width.evaluate_f64(p)?,
                    wing_length: wing_length.evaluate_f64(p)?,
                },
            },
            style: self.style,
            eave_height: self.eave_height.evaluate_f64(p)?,
            pitch: self.pitch.evaluate_f64(p)?,
            thickness: self.thickness.evaluate_f64(p)?,
            overhang: self.overhang.evaluate_f64(p)?,
            material: self.material,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StairFlights {
    pub origin: [Scalar; 2],
    pub direction: [Scalar; 2],
    pub start_elevation: Scalar,
    pub end_elevation: Scalar,
    pub width: Scalar,
    pub flight_riser_counts: [u32; 2],
    pub tread_depth: Scalar,
    pub bottom_elevation: Scalar,
    pub start_landing: Scalar,
    pub end_landing: Scalar,
    pub turn: mesh_model::stair_flights::StairTurn,
    pub material: u32,
}
impl StairFlights {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::stair_flights::StairFlightsParams> {
        Ok(mesh_model::stair_flights::StairFlightsParams {
            origin: pair(&self.origin, p)?,
            direction: pair(&self.direction, p)?,
            start_elevation: self.start_elevation.evaluate_f64(p)?,
            end_elevation: self.end_elevation.evaluate_f64(p)?,
            width: self.width.evaluate_f64(p)?,
            flight_riser_counts: self.flight_riser_counts,
            tread_depth: self.tread_depth.evaluate_f64(p)?,
            bottom_elevation: self.bottom_elevation.evaluate_f64(p)?,
            start_landing: self.start_landing.evaluate_f64(p)?,
            end_landing: self.end_landing.evaluate_f64(p)?,
            turn: self.turn,
            material: self.material,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn building_scalar_compile_retains_authored_f64() {
        let p = Program {
            version: 1,
            parameters: Default::default(),
            steps: vec![],
        };
        let exact = 0.100000000000123_f64;
        for kind in ["wall_path", "building_roof", "stair_flights"] {
            let mut value =
                crate::schema::contracts()[kind]["example"]["parameters"]["params"].clone();
            match kind {
                "wall_path" => {
                    value["thickness"] = serde_json::json!(exact);
                    value["openings"][0]["position"]["value"] = serde_json::json!(exact);
                    let typed: WallPath = serde_json::from_value(value.clone()).unwrap();
                    assert_eq!(
                        typed.compile(&p).unwrap(),
                        serde_json::from_value(value).unwrap()
                    );
                }
                "building_roof" => {
                    value["pitch"] = serde_json::json!(exact);
                    value["footprint"]["min"][0] = serde_json::json!(exact);
                    let typed: BuildingRoof = serde_json::from_value(value.clone()).unwrap();
                    assert_eq!(
                        typed.compile(&p).unwrap(),
                        serde_json::from_value(value).unwrap()
                    );
                }
                _ => {
                    value["start_elevation"] = serde_json::json!(exact);
                    value["origin"][0] = serde_json::json!(exact);
                    let typed: StairFlights = serde_json::from_value(value.clone()).unwrap();
                    assert_eq!(
                        typed.compile(&p).unwrap(),
                        serde_json::from_value(value).unwrap()
                    );
                }
            }
        }
    }
}
