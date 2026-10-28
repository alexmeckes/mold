//! Composable plant controls preserve authored f64 values through regeneration.
use crate::{
    Result,
    program::{Program, Scalar},
};
use serde::{Deserialize, Serialize};
fn triple(v: &[Scalar; 3], p: &Program) -> Result<[f64; 3]> {
    Ok([
        v[0].evaluate_f64(p)?,
        v[1].evaluate_f64(p)?,
        v[2].evaluate_f64(p)?,
    ])
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShapedLeafStation {
    pub position: [Scalar; 3],
    pub left_width: Scalar,
    pub right_width: Scalar,
    pub camber: Scalar,
    pub twist: Scalar,
}
impl ShapedLeafStation {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::shaped_leaf::ShapedLeafStation> {
        Ok(mesh_model::shaped_leaf::ShapedLeafStation {
            position: triple(&self.position, p)?,
            left_width: self.left_width.evaluate_f64(p)?,
            right_width: self.right_width.evaluate_f64(p)?,
            camber: self.camber.evaluate_f64(p)?,
            twist: self.twist.evaluate_f64(p)?,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LeafOutlineSample {
    pub span: u32,
    pub fraction: Scalar,
    pub left_width: Scalar,
    pub right_width: Scalar,
}
impl LeafOutlineSample {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::shaped_leaf::LeafOutlineSample> {
        Ok(mesh_model::shaped_leaf::LeafOutlineSample {
            span: self.span,
            fraction: self.fraction.evaluate_f64(p)?,
            left_width: self.left_width.evaluate_f64(p)?,
            right_width: self.right_width.evaluate_f64(p)?,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShapedLeaf {
    pub stations: Vec<ShapedLeafStation>,
    #[serde(default)]
    pub outline: Vec<LeafOutlineSample>,
    pub up: [Scalar; 3],
    pub tip: mesh_model::leaf_blade::LeafTip,
    pub material: u32,
}
impl ShapedLeaf {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::shaped_leaf::ShapedLeafParams> {
        Ok(mesh_model::shaped_leaf::ShapedLeafParams {
            stations: self
                .stations
                .iter()
                .map(|v| v.compile(p))
                .collect::<Result<_>>()?,
            outline: self
                .outline
                .iter()
                .map(|v| v.compile(p))
                .collect::<Result<_>>()?,
            up: triple(&self.up, p)?,
            tip: self.tip,
            material: self.material,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RosetteBlade {
    pub angle: Scalar,
    pub spread: Scalar,
    pub lean: Scalar,
    pub height: Scalar,
    pub curl: Scalar,
    pub width: Scalar,
    pub camber: Scalar,
    pub twist: Scalar,
}
impl RosetteBlade {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::plant_rosette::RosetteBlade> {
        Ok(mesh_model::plant_rosette::RosetteBlade {
            angle: self.angle.evaluate_f64(p)?,
            spread: self.spread.evaluate_f64(p)?,
            lean: self.lean.evaluate_f64(p)?,
            height: self.height.evaluate_f64(p)?,
            curl: self.curl.evaluate_f64(p)?,
            width: self.width.evaluate_f64(p)?,
            camber: self.camber.evaluate_f64(p)?,
            twist: self.twist.evaluate_f64(p)?,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlantRosette {
    pub origin: [Scalar; 3],
    pub base_radius: Scalar,
    pub segments: u32,
    pub blades: Vec<RosetteBlade>,
    pub material: u32,
}
impl PlantRosette {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::plant_rosette::PlantRosetteParams> {
        Ok(mesh_model::plant_rosette::PlantRosetteParams {
            origin: triple(&self.origin, p)?,
            base_radius: self.base_radius.evaluate_f64(p)?,
            segments: self.segments,
            blades: self
                .blades
                .iter()
                .map(|v| v.compile(p))
                .collect::<Result<_>>()?,
            material: self.material,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BranchGraphStation {
    pub center: [Scalar; 3],
    pub radius: Scalar,
    pub up: [Scalar; 3],
}
impl BranchGraphStation {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::branch_graph::BranchGraphStation> {
        Ok(mesh_model::branch_graph::BranchGraphStation {
            center: triple(&self.center, p)?,
            radius: self.radius.evaluate_f64(p)?,
            up: triple(&self.up, p)?,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BranchGraphEdge {
    pub name: String,
    pub start: String,
    pub end: String,
    pub stations: Vec<BranchGraphStation>,
}
impl BranchGraphEdge {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::branch_graph::BranchGraphEdge> {
        Ok(mesh_model::branch_graph::BranchGraphEdge {
            name: self.name.clone(),
            start: self.start.clone(),
            end: self.end.clone(),
            stations: self
                .stations
                .iter()
                .map(|v| v.compile(p))
                .collect::<Result<_>>()?,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BranchGraphNode {
    pub name: String,
    pub position: [Scalar; 3],
    #[serde(flatten)]
    pub kind: BranchGraphNodeKind,
}
impl BranchGraphNode {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::branch_graph::BranchGraphNode> {
        Ok(mesh_model::branch_graph::BranchGraphNode {
            name: self.name.clone(),
            position: triple(&self.position, p)?,
            kind: self.kind.compile(p)?,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BranchGraph {
    pub nodes: Vec<BranchGraphNode>,
    pub edges: Vec<BranchGraphEdge>,
    pub radial_segments: u32,
    pub collar_segments: u32,
    pub material: u32,
}
impl BranchGraph {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::branch_graph::BranchGraphParams> {
        Ok(mesh_model::branch_graph::BranchGraphParams {
            nodes: self
                .nodes
                .iter()
                .map(|v| v.compile(p))
                .collect::<Result<_>>()?,
            edges: self
                .edges
                .iter()
                .map(|v| v.compile(p))
                .collect::<Result<_>>()?,
            radial_segments: self.radial_segments,
            collar_segments: self.collar_segments,
            material: self.material,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum BranchGraphNodeKind {
    Fork { normal: [Scalar; 3], radius: Scalar },
    Terminal { radius: Scalar, cap: bool },
}
impl BranchGraphNodeKind {
    fn compile(&self, p: &Program) -> Result<mesh_model::branch_graph::BranchGraphNodeKind> {
        use mesh_model::branch_graph::BranchGraphNodeKind as Node;
        Ok(match self {
            Self::Fork { normal, radius } => Node::Fork {
                normal: triple(normal, p)?,
                radius: radius.evaluate_f64(p)?,
            },
            Self::Terminal { radius, cap } => Node::Terminal {
                radius: radius.evaluate_f64(p)?,
                cap: *cap,
            },
        })
    }
}

impl<'de> Deserialize<'de> for BranchGraphNode {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
        enum Wire {
            Fork {
                name: String,
                position: [Scalar; 3],
                normal: [Scalar; 3],
                radius: Scalar,
            },
            Terminal {
                name: String,
                position: [Scalar; 3],
                radius: Scalar,
                cap: bool,
            },
        }
        Ok(match Wire::deserialize(deserializer)? {
            Wire::Fork {
                name,
                position,
                normal,
                radius,
            } => Self {
                name,
                position,
                kind: BranchGraphNodeKind::Fork { normal, radius },
            },
            Wire::Terminal {
                name,
                position,
                radius,
                cap,
            } => Self {
                name,
                position,
                kind: BranchGraphNodeKind::Terminal { radius, cap },
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn composable_plant_scalars_keep_f64_and_flat_node_wire_shape() {
        let exact = 0.100000000000123_f64;
        let p: Program = serde_json::from_value(serde_json::json!({"version":1,"parameters":{"d":{"value":exact,"min":0,"max":1}},"steps":[]})).unwrap();
        let reference = serde_json::json!({"parameter":"d"});
        for kind in ["branch_graph", "shaped_leaf", "plant_rosette"] {
            let mut direct =
                crate::schema::contracts()[kind]["example"]["parameters"]["params"].clone();
            let pointers: &[&str] = match kind {
                "branch_graph" => &[
                    "/nodes/0/radius",
                    "/edges/0/stations/0/radius",
                    "/nodes/0/position/0",
                ],
                "shaped_leaf" => &[
                    "/stations/1/left_width",
                    "/outline/0/fraction",
                    "/stations/1/position/0",
                ],
                _ => &["/base_radius", "/blades/0/curl", "/origin/0"],
            };
            for pointer in pointers {
                *direct.pointer_mut(pointer).unwrap() = serde_json::json!(exact);
            }
            let mut authored = direct.clone();
            for pointer in pointers {
                *authored.pointer_mut(pointer).unwrap() = reference.clone();
            }
            match kind {
                "branch_graph" => {
                    let typed: BranchGraph = serde_json::from_value(authored.clone()).unwrap();
                    assert_eq!(
                        typed.compile(&p).unwrap(),
                        serde_json::from_value(direct).unwrap()
                    );
                    let wire = serde_json::to_value(&typed).unwrap();
                    assert_eq!(wire["nodes"][0]["kind"], "terminal");
                    assert_eq!(typed, serde_json::from_value::<BranchGraph>(wire).unwrap());
                    authored["nodes"][0]["unknown"] = serde_json::json!(0);
                    assert!(serde_json::from_value::<BranchGraph>(authored).is_err());
                }
                "shaped_leaf" => {
                    let typed: ShapedLeaf = serde_json::from_value(authored).unwrap();
                    assert_eq!(
                        typed.compile(&p).unwrap(),
                        serde_json::from_value(direct).unwrap()
                    );
                }
                _ => {
                    let typed: PlantRosette = serde_json::from_value(authored).unwrap();
                    assert_eq!(
                        typed.compile(&p).unwrap(),
                        serde_json::from_value(direct).unwrap()
                    );
                }
            }
        }
    }
}
