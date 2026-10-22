//! Parameterized integrated details and repeated feature edits.
use crate::{
    Result,
    program::{Program, Scalar, Target, values},
};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClosedPathFeature {
    pub anchor: [Scalar; 3],
    pub tangent: [Scalar; 3],
    pub path: Vec<[Scalar; 2]>,
    pub width: Scalar,
    pub corner: mesh_model::closed_path_feature::CornerStyle,
    pub feature: crate::program_pockets::PathFeatureKind,
    pub name: String,
}
impl ClosedPathFeature {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::closed_path_feature::Params> {
        Ok(mesh_model::closed_path_feature::Params {
            anchor: values(&self.anchor, p)?,
            tangent: values(&self.tangent, p)?,
            path: self
                .path
                .iter()
                .map(|v| values(v, p))
                .collect::<Result<_>>()?,
            width: self.width.evaluate(p)?,
            corner: self.corner,
            feature: match &self.feature {
                crate::program_pockets::PathFeatureKind::Groove { depth } => {
                    mesh_model::path_feature::Feature::Groove {
                        depth: depth.evaluate(p)?,
                    }
                }
                crate::program_pockets::PathFeatureKind::Rib { height } => {
                    mesh_model::path_feature::Feature::Rib {
                        height: height.evaluate(p)?,
                    }
                }
            },
            name: self.name.clone(),
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EdgeFlange {
    pub span: [Scalar; 2],
    pub reach: Scalar,
    pub thickness: Scalar,
}
impl EdgeFlange {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::edge_flange::Params> {
        Ok(mesh_model::edge_flange::Params {
            span: values(&self.span, p)?,
            reach: self.reach.evaluate(p)?,
            thickness: self.thickness.evaluate(p)?,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Feature {
    Pocket {
        params: crate::program_pockets::ProfilePocket,
    },
    RaisedProfile {
        params: crate::program_pockets::RaisedProfile,
    },
    PathFeature {
        params: crate::program_pockets::PathFeature,
    },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Placement {
    Linear {
        step: [Scalar; 2],
        count: u32,
    },
    Radial {
        center: [Scalar; 2],
        step_degrees: Scalar,
        count: u32,
    },
    Explicit {
        offsets: Vec<[Scalar; 2]>,
    },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FeaturePattern {
    pub feature: Feature,
    pub placement: Placement,
}
impl FeaturePattern {
    pub(crate) fn exit(&self) -> Option<&Target> {
        match &self.feature {
            Feature::Pocket { params } => params.exit(),
            _ => None,
        }
    }
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::feature_pattern::Params> {
        use mesh_model::feature_pattern as model;
        Ok(model::Params {
            feature: match &self.feature {
                Feature::Pocket { params } => model::Feature::Pocket {
                    params: params.compile(p)?,
                },
                Feature::RaisedProfile { params } => model::Feature::RaisedProfile {
                    params: params.compile(p)?,
                },
                Feature::PathFeature { params } => model::Feature::PathFeature {
                    params: params.compile(p)?,
                },
            },
            placement: match &self.placement {
                Placement::Linear { step, count } => model::Placement::Linear {
                    step: values(step, p)?,
                    count: *count,
                },
                Placement::Radial {
                    center,
                    step_degrees,
                    count,
                } => model::Placement::Radial {
                    center: values(center, p)?,
                    step_degrees: step_degrees.evaluate(p)?,
                    count: *count,
                },
                Placement::Explicit { offsets } => model::Placement::Explicit {
                    offsets: offsets
                        .iter()
                        .map(|v| values(v, p))
                        .collect::<Result<_>>()?,
                },
            },
        })
    }
}
