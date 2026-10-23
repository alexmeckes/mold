//! Scalar controls and semantic width groups for shoulder modeling primitives.
use crate::{
    Content, DocumentError, EntityRef, Result,
    program::{Program, Scalar, Target, values},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProgramBevelWidth {
    pub target: Target,
    pub width: Scalar,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SelectionBevelWidth {
    pub selection: String,
    pub width: f32,
}
pub(crate) fn resolve_widths(
    c: &Content,
    widths: &[SelectionBevelWidth],
) -> Result<Vec<mesh_model::variable_profile_bevel::VertexBevelWidth>> {
    resolve_width_groups(c, widths, false)
}
pub(crate) fn resolve_tapered_widths(
    c: &Content,
    widths: &[SelectionBevelWidth],
) -> Result<Vec<mesh_model::variable_profile_bevel::VertexBevelWidth>> {
    resolve_width_groups(c, widths, true)
}
fn resolve_width_groups(
    c: &Content,
    widths: &[SelectionBevelWidth],
    allow_zero: bool,
) -> Result<Vec<mesh_model::variable_profile_bevel::VertexBevelWidth>> {
    if widths.is_empty() || widths.len() > 65 {
        return Err(DocumentError::Invalid(
            "variable bevel requires 1..65 width groups".into(),
        ));
    }
    let mut seen = BTreeSet::new();
    let mut result = Vec::new();
    for group in widths {
        if !group.width.is_finite() || group.width < 0. || (!allow_zero && group.width == 0.) {
            return Err(DocumentError::Invalid(
                "bevel widths must be finite and positive (zero is allowed only for tapered endpoints)".into(),
            ));
        }
        let selection = crate::resolve(c, &group.selection)?;
        if selection.entities.is_empty() {
            return Err(DocumentError::Invalid(
                "bevel width selection is empty".into(),
            ));
        }
        for entity in selection.entities {
            let EntityRef::Vertex(vertex) = entity else {
                return Err(DocumentError::Invalid(
                    "bevel widths require vertices".into(),
                ));
            };
            if !seen.insert(vertex) {
                return Err(DocumentError::Invalid("bevel width groups overlap".into()));
            }
            if result.len() == 65 {
                return Err(DocumentError::Invalid(
                    "bevel widths exceed 65 vertices".into(),
                ));
            }
            result.push(mesh_model::variable_profile_bevel::VertexBevelWidth {
                vertex,
                width: group.width,
            });
        }
    }
    result.sort_by_key(|w| w.vertex);
    Ok(result)
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BridgeParams {
    pub first_anchor: [Scalar; 3],
    pub second_anchor: [Scalar; 3],
    pub anchor_tolerance: Scalar,
    pub strength: [Scalar; 2],
    pub segments: u32,
    pub max_boundary_angle_radians: Scalar,
}
impl BridgeParams {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::SurfaceMatchedBridgeParameters> {
        Ok(mesh_model::SurfaceMatchedBridgeParameters {
            first_anchor: values(&self.first_anchor, p)?,
            second_anchor: values(&self.second_anchor, p)?,
            anchor_tolerance: self.anchor_tolerance.evaluate(p)?,
            strength: values(&self.strength, p)?,
            segments: self.segments,
            max_boundary_angle_radians: self.max_boundary_angle_radians.evaluate(p)?,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FillParams {
    pub corners: [[Scalar; 3]; 4],
    pub anchor_tolerance: Scalar,
    pub projection_normal: [Scalar; 3],
    pub strength: Scalar,
    pub max_boundary_angle_radians: Scalar,
    pub material: u32,
}
impl FillParams {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::SurfaceMatchedFillParameters> {
        Ok(mesh_model::SurfaceMatchedFillParameters {
            corners: [
                values(&self.corners[0], p)?,
                values(&self.corners[1], p)?,
                values(&self.corners[2], p)?,
                values(&self.corners[3], p)?,
            ],
            anchor_tolerance: self.anchor_tolerance.evaluate(p)?,
            projection_normal: values(&self.projection_normal, p)?,
            strength: self.strength.evaluate(p)?,
            max_boundary_angle_radians: self.max_boundary_angle_radians.evaluate(p)?,
            material: self.material,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BranchParams {
    pub anchors: [[Scalar; 3]; 3],
    pub anchor_tolerance: Scalar,
    pub junction_paths: [Vec<[Scalar; 3]>; 3],
    pub segments: u32,
}
impl BranchParams {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::branch_surface::BranchSurfaceParams> {
        let path = |v: &Vec<[Scalar; 3]>| {
            v.iter()
                .map(|point| values(point, p))
                .collect::<Result<Vec<_>>>()
        };
        Ok(mesh_model::branch_surface::BranchSurfaceParams {
            anchors: [
                values(&self.anchors[0], p)?,
                values(&self.anchors[1], p)?,
                values(&self.anchors[2], p)?,
            ],
            anchor_tolerance: self.anchor_tolerance.evaluate(p)?,
            junction_paths: [
                path(&self.junction_paths[0])?,
                path(&self.junction_paths[1])?,
                path(&self.junction_paths[2])?,
            ],
            segments: self.segments,
        })
    }
}
