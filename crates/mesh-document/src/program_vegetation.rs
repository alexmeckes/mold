//! Vegetation construction controls preserve authored f64 arithmetic through regeneration.
use crate::{
    Result,
    program::{Program, Scalar},
};
use serde::{Deserialize, Serialize};
fn pair(v: &[Scalar; 2], p: &Program) -> Result<[f64; 2]> {
    Ok([v[0].evaluate_f64(p)?, v[1].evaluate_f64(p)?])
}
fn triple(v: &[Scalar; 3], p: &Program) -> Result<[f64; 3]> {
    Ok([
        v[0].evaluate_f64(p)?,
        v[1].evaluate_f64(p)?,
        v[2].evaluate_f64(p)?,
    ])
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LeafStation {
    pub position: [Scalar; 3],
    pub width: Scalar,
    pub camber: Scalar,
    pub twist: Scalar,
}
impl LeafStation {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::leaf_blade::LeafStation> {
        Ok(mesh_model::leaf_blade::LeafStation {
            position: triple(&self.position, p)?,
            width: self.width.evaluate_f64(p)?,
            camber: self.camber.evaluate_f64(p)?,
            twist: self.twist.evaluate_f64(p)?,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LeafBlade {
    pub stations: Vec<LeafStation>,
    pub up: [Scalar; 3],
    pub tip: mesh_model::leaf_blade::LeafTip,
    pub material: u32,
}
impl LeafBlade {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::leaf_blade::LeafBladeParams> {
        Ok(mesh_model::leaf_blade::LeafBladeParams {
            stations: self
                .stations
                .iter()
                .map(|s| s.compile(p))
                .collect::<Result<_>>()?,
            up: triple(&self.up, p)?,
            tip: self.tip,
            material: self.material,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Frond {
    pub origin: [Scalar; 3],
    pub direction: [Scalar; 3],
    pub up: [Scalar; 3],
    pub length: Scalar,
    pub arch: Scalar,
    pub rachis_width: Scalar,
    pub leaflet_pairs: u32,
    pub arrangement: mesh_model::frond::LeafletArrangement,
    pub start_fraction: Scalar,
    pub end_fraction: Scalar,
    pub leaflet_length: Scalar,
    pub leaflet_width: Scalar,
    pub root_span: Scalar,
    pub forward_angle: Scalar,
    pub leaflet_camber: Scalar,
    pub taper: Scalar,
    pub material: u32,
}
impl Frond {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::frond::FrondParams> {
        Ok(mesh_model::frond::FrondParams {
            origin: triple(&self.origin, p)?,
            direction: triple(&self.direction, p)?,
            up: triple(&self.up, p)?,
            length: self.length.evaluate_f64(p)?,
            arch: self.arch.evaluate_f64(p)?,
            rachis_width: self.rachis_width.evaluate_f64(p)?,
            leaflet_pairs: self.leaflet_pairs,
            arrangement: self.arrangement,
            start_fraction: self.start_fraction.evaluate_f64(p)?,
            end_fraction: self.end_fraction.evaluate_f64(p)?,
            leaflet_length: self.leaflet_length.evaluate_f64(p)?,
            leaflet_width: self.leaflet_width.evaluate_f64(p)?,
            root_span: self.root_span.evaluate_f64(p)?,
            forward_angle: self.forward_angle.evaluate_f64(p)?,
            leaflet_camber: self.leaflet_camber.evaluate_f64(p)?,
            taper: self.taper.evaluate_f64(p)?,
            material: self.material,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RootFlareLobe {
    pub angle: Scalar,
    pub reach: Scalar,
    pub angular_width: Scalar,
}
impl RootFlareLobe {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::root_flare::RootFlareLobe> {
        Ok(mesh_model::root_flare::RootFlareLobe {
            angle: self.angle.evaluate_f64(p)?,
            reach: self.reach.evaluate_f64(p)?,
            angular_width: self.angular_width.evaluate_f64(p)?,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RootFlare {
    pub origin: [Scalar; 3],
    pub height: Scalar,
    pub trunk_radius: Scalar,
    pub base_radius: Scalar,
    pub rotation: Scalar,
    pub radial_segments: u32,
    pub height_segments: u32,
    pub lobes: Vec<RootFlareLobe>,
    pub cap_top: bool,
    pub material: u32,
}
impl RootFlare {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::root_flare::RootFlareParams> {
        Ok(mesh_model::root_flare::RootFlareParams {
            origin: triple(&self.origin, p)?,
            height: self.height.evaluate_f64(p)?,
            trunk_radius: self.trunk_radius.evaluate_f64(p)?,
            base_radius: self.base_radius.evaluate_f64(p)?,
            rotation: self.rotation.evaluate_f64(p)?,
            radial_segments: self.radial_segments,
            height_segments: self.height_segments,
            lobes: self
                .lobes
                .iter()
                .map(|l| l.compile(p))
                .collect::<Result<_>>()?,
            cap_top: self.cap_top,
            material: self.material,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BranchNetworkStation {
    pub center: [Scalar; 2],
    pub radius: Scalar,
}
impl BranchNetworkStation {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::branch_network::BranchNetworkStation> {
        Ok(mesh_model::branch_network::BranchNetworkStation {
            center: pair(&self.center, p)?,
            radius: self.radius.evaluate_f64(p)?,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BranchNetworkArm {
    pub stations: Vec<BranchNetworkStation>,
}
impl BranchNetworkArm {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::branch_network::BranchNetworkArm> {
        Ok(mesh_model::branch_network::BranchNetworkArm {
            stations: self
                .stations
                .iter()
                .map(|s| s.compile(p))
                .collect::<Result<_>>()?,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BranchNetwork {
    pub junction: [Scalar; 3],
    pub junction_radius: Scalar,
    pub collar_segments: u32,
    pub radial_segments: u32,
    pub arms: [BranchNetworkArm; 3],
    pub material: u32,
}
impl BranchNetwork {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::branch_network::BranchNetworkParams> {
        Ok(mesh_model::branch_network::BranchNetworkParams {
            junction: triple(&self.junction, p)?,
            junction_radius: self.junction_radius.evaluate_f64(p)?,
            collar_segments: self.collar_segments,
            radial_segments: self.radial_segments,
            arms: [
                self.arms[0].compile(p)?,
                self.arms[1].compile(p)?,
                self.arms[2].compile(p)?,
            ],
            material: self.material,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vegetation_scalar_compilation_preserves_f64() {
        let p = Program {
            version: 1,
            parameters: Default::default(),
            steps: vec![],
        };
        let exact = 0.100000000000123_f64;
        for kind in ["leaf_blade", "frond", "root_flare", "branch_network"] {
            let mut value =
                crate::schema::contracts()[kind]["example"]["parameters"]["params"].clone();
            match kind {
                "leaf_blade" => {
                    value["stations"][0]["width"] = serde_json::json!(exact);
                    value["stations"][0]["position"][0] = serde_json::json!(exact);
                    let typed: LeafBlade = serde_json::from_value(value.clone()).unwrap();
                    assert_eq!(
                        typed.compile(&p).unwrap(),
                        serde_json::from_value(value).unwrap()
                    );
                }
                "frond" => {
                    value["leaflet_camber"] = serde_json::json!(exact);
                    value["origin"][0] = serde_json::json!(exact);
                    let typed: Frond = serde_json::from_value(value.clone()).unwrap();
                    assert_eq!(
                        typed.compile(&p).unwrap(),
                        serde_json::from_value(value).unwrap()
                    );
                }
                "root_flare" => {
                    value["height"] = serde_json::json!(exact);
                    value["lobes"][0]["reach"] = serde_json::json!(exact);
                    let typed: RootFlare = serde_json::from_value(value.clone()).unwrap();
                    assert_eq!(
                        typed.compile(&p).unwrap(),
                        serde_json::from_value(value).unwrap()
                    );
                }
                _ => {
                    value["junction_radius"] = serde_json::json!(exact);
                    value["arms"][0]["stations"][0]["radius"] = serde_json::json!(exact);
                    let typed: BranchNetwork = serde_json::from_value(value.clone()).unwrap();
                    assert_eq!(
                        typed.compile(&p).unwrap(),
                        serde_json::from_value(value).unwrap()
                    );
                }
            }
        }
    }
}
