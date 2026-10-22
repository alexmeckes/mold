//! Bounded scalar wrappers for surface detailing construction programs.
use crate::{
    Result,
    program::{Program, Scalar, values},
};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SweepSpan {
    pub control_points: [[Scalar; 3]; 4],
    pub segments: u32,
    pub scale: [[Scalar; 2]; 4],
    pub twist: [Scalar; 4],
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MultiSweep {
    pub profile: Vec<[Scalar; 2]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub holes: Vec<crate::program::ProfileHole>,
    pub spans: Vec<SweepSpan>,
    pub up: [Scalar; 3],
    pub capped: bool,
    #[serde(default)]
    pub material: u32,
}
impl MultiSweep {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::multi_sweep::Params> {
        Ok(mesh_model::multi_sweep::Params {
            profile: self
                .profile
                .iter()
                .map(|v| values(v, p))
                .collect::<Result<_>>()?,
            holes: self
                .holes
                .iter()
                .map(|h| {
                    Ok(mesh_model::profile::ProfileHole {
                        name: h.name.clone(),
                        shape: h.shape.compile(p)?,
                    })
                })
                .collect::<Result<_>>()?,
            spans: self
                .spans
                .iter()
                .map(|s| {
                    Ok(mesh_model::multi_sweep::Span {
                        control_points: [
                            values(&s.control_points[0], p)?,
                            values(&s.control_points[1], p)?,
                            values(&s.control_points[2], p)?,
                            values(&s.control_points[3], p)?,
                        ],
                        segments: s.segments,
                        scale: [
                            values(&s.scale[0], p)?,
                            values(&s.scale[1], p)?,
                            values(&s.scale[2], p)?,
                            values(&s.scale[3], p)?,
                        ],
                        twist: values(&s.twist, p)?,
                    })
                })
                .collect::<Result<_>>()?,
            up: values(&self.up, p)?,
            capped: self.capped,
            material: self.material,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum RimProfile {
    Straight,
    Chamfer { width: Scalar },
    Round { width: Scalar, segments: u32 },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShellFinish {
    pub thickness: Scalar,
    pub material: u32,
    pub rim: RimProfile,
}
impl ShellFinish {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::shell_finish::ShellParams> {
        use mesh_model::shell_finish::RimProfile as R;
        Ok(mesh_model::shell_finish::ShellParams {
            thickness: self.thickness.evaluate(p)?,
            material: self.material,
            rim: match &self.rim {
                RimProfile::Straight => R::Straight,
                RimProfile::Chamfer { width } => R::Chamfer {
                    width: width.evaluate(p)?,
                },
                RimProfile::Round { width, segments } => R::Round {
                    width: width.evaluate(p)?,
                    segments: *segments,
                },
            },
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub enum CurveDistribution {
    Count { count: u32 },
    Spacing { spacing: Scalar },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub enum CurveOrientation {
    Fixed,
    Transported {
        up: [Scalar; 3],
        twist_degrees: Scalar,
    },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CurveRepeat {
    pub path: Vec<[Scalar; 3]>,
    pub distribution: CurveDistribution,
    pub start_margin: Scalar,
    pub end_margin: Scalar,
    pub anchor: [Scalar; 3],
    pub source_forward: [Scalar; 3],
    pub source_up: [Scalar; 3],
    pub orientation: CurveOrientation,
    pub keep_original: bool,
}
impl CurveRepeat {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::curve_repeat::CurveRepeatParams> {
        use mesh_model::curve_repeat::{CurveDistribution as D, CurveOrientation as O};
        Ok(mesh_model::curve_repeat::CurveRepeatParams {
            path: self
                .path
                .iter()
                .map(|v| values(v, p))
                .collect::<Result<_>>()?,
            distribution: match &self.distribution {
                CurveDistribution::Count { count } => D::Count { count: *count },
                CurveDistribution::Spacing { spacing } => D::Spacing {
                    spacing: spacing.evaluate(p)?,
                },
            },
            start_margin: self.start_margin.evaluate(p)?,
            end_margin: self.end_margin.evaluate(p)?,
            anchor: values(&self.anchor, p)?,
            source_forward: values(&self.source_forward, p)?,
            source_up: values(&self.source_up, p)?,
            orientation: match &self.orientation {
                CurveOrientation::Fixed => O::Fixed,
                CurveOrientation::Transported { up, twist_degrees } => O::Transported {
                    up: values(up, p)?,
                    twist_degrees: twist_degrees.evaluate(p)?,
                },
            },
            keep_original: self.keep_original,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SurfaceAttach {
    pub samples: Vec<[Scalar; 3]>,
    pub projection: super::program::ConformProjection,
    pub max_distance: Scalar,
    pub normal_offset: Scalar,
    pub anchor: [Scalar; 3],
    pub source_forward: [Scalar; 3],
    pub source_up: [Scalar; 3],
    pub target_forward: [Scalar; 3],
    pub normal_policy: mesh_model::conform::NormalPolicy,
    pub ambiguity: mesh_model::conform::AmbiguityPolicy,
    pub keep_original: bool,
}
impl SurfaceAttach {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::surface_attach::SurfaceAttachParams> {
        Ok(mesh_model::surface_attach::SurfaceAttachParams {
            samples: self
                .samples
                .iter()
                .map(|v| values(v, p))
                .collect::<Result<_>>()?,
            projection: self.projection.compile(p)?,
            max_distance: self.max_distance.evaluate(p)?,
            normal_offset: self.normal_offset.evaluate(p)?,
            anchor: values(&self.anchor, p)?,
            source_forward: values(&self.source_forward, p)?,
            source_up: values(&self.source_up, p)?,
            target_forward: values(&self.target_forward, p)?,
            normal_policy: self.normal_policy,
            ambiguity: self.ambiguity,
            keep_original: self.keep_original,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FittedPanel {
    pub projection: crate::program::ConformProjection,
    pub max_distance: Scalar,
    pub clearance: Scalar,
    pub minimum_separation: Scalar,
    pub thickness: Scalar,
    pub normal_policy: mesh_model::conform::NormalPolicy,
    pub ambiguity: mesh_model::conform::AmbiguityPolicy,
    pub material: u32,
}
impl FittedPanel {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::fitted_panel::Params> {
        Ok(mesh_model::fitted_panel::Params {
            projection: self.projection.compile(p)?,
            max_distance: self.max_distance.evaluate(p)?,
            clearance: self.clearance.evaluate(p)?,
            minimum_separation: self.minimum_separation.evaluate(p)?,
            thickness: self.thickness.evaluate(p)?,
            normal_policy: self.normal_policy,
            ambiguity: self.ambiguity,
            material: self.material,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PanelSeatGasket {
    pub width: Scalar,
    pub thickness: Scalar,
    pub material: u32,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PanelSeat {
    pub gap: Scalar,
    pub recess_depth: Scalar,
    pub lip_width: Scalar,
    pub wall_width: Scalar,
    pub seat_thickness: Scalar,
    pub cover_thickness: Scalar,
    pub part_spacing: Scalar,
    pub material: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gasket: Option<PanelSeatGasket>,
}
impl PanelSeat {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::panel_seat::Params> {
        Ok(mesh_model::panel_seat::Params {
            gap: self.gap.evaluate(p)?,
            recess_depth: self.recess_depth.evaluate(p)?,
            lip_width: self.lip_width.evaluate(p)?,
            wall_width: self.wall_width.evaluate(p)?,
            seat_thickness: self.seat_thickness.evaluate(p)?,
            cover_thickness: self.cover_thickness.evaluate(p)?,
            part_spacing: self.part_spacing.evaluate(p)?,
            material: self.material,
            gasket: self
                .gasket
                .as_ref()
                .map(|g| -> Result<mesh_model::panel_seat::Gasket> {
                    Ok(mesh_model::panel_seat::Gasket {
                        width: g.width.evaluate(p)?,
                        thickness: g.thickness.evaluate(p)?,
                        material: g.material,
                    })
                })
                .transpose()?,
        })
    }
}
