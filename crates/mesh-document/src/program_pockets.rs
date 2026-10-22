//! Parameter and semantic exit-face inputs for integrated planar cuts.
use crate::{
    Result,
    program::{Program, Scalar, Target, values},
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Termination {
    Blind { depth: Scalar },
    Through { exit: Box<Target> },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProfilePocket {
    pub anchor: [Scalar; 3],
    pub tangent: [Scalar; 3],
    pub profile: crate::program::ProfileShape,
    pub termination: Termination,
    pub name: String,
}
impl ProfilePocket {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::profile_pocket::Params> {
        Ok(mesh_model::profile_pocket::Params {
            anchor: values(&self.anchor, p)?,
            tangent: values(&self.tangent, p)?,
            profile: self.profile.compile(p)?,
            name: self.name.clone(),
            termination: match &self.termination {
                Termination::Blind { depth } => mesh_model::profile_pocket::Termination::Blind {
                    depth: depth.evaluate(p)?,
                },
                // Validation compiles numeric fields before a mesh exists. Step compilation
                // always replaces this placeholder with the count-checked semantic target.
                Termination::Through { .. } => mesh_model::profile_pocket::Termination::Through {
                    exit_face: mesh_model::FaceId(0),
                },
            },
        })
    }
    pub(crate) fn exit(&self) -> Option<&Target> {
        match &self.termination {
            Termination::Blind { .. } => None,
            Termination::Through { exit } => Some(exit),
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IntegratedPanelSeat {
    pub anchor: [Scalar; 3],
    pub tangent: [Scalar; 3],
    pub profile: crate::program::ProfileShape,
    pub exit: Box<Target>,
    pub recess_depth: Scalar,
    pub lip_width: Scalar,
    pub gap: Scalar,
    pub cover_thickness: Scalar,
    pub part_spacing: Scalar,
    pub material: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gasket: Option<crate::program_detail::PanelSeatGasket>,
}
impl IntegratedPanelSeat {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::integrated_panel::Params> {
        Ok(mesh_model::integrated_panel::Params {
            anchor: values(&self.anchor, p)?,
            tangent: values(&self.tangent, p)?,
            profile: self.profile.compile(p)?,
            exit_face: mesh_model::FaceId(0),
            recess_depth: self.recess_depth.evaluate(p)?,
            lip_width: self.lip_width.evaluate(p)?,
            gap: self.gap.evaluate(p)?,
            cover_thickness: self.cover_thickness.evaluate(p)?,
            part_spacing: self.part_spacing.evaluate(p)?,
            material: self.material,
            gasket: self
                .gasket
                .as_ref()
                .map(|g| -> Result<_> {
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
