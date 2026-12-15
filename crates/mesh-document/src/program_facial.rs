//! Scalar facial controls with revision-scoped, count-checked dependencies.
use crate::{
    Content, EntityKind, Result, SelectionOperation,
    program::{Edit, Program, Scalar, Target, failure, values},
    program_anatomy::{ProgramTrace, SelectionTrace},
    program_character,
};
use mesh_model::{
    arap_deform as arap, character_remesh as remesh, irregular_quad_fill as fill,
    surface_offset_band as band,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Band<T, S> {
    pub curve: T,
    pub distances: Vec<S>,
    pub miter_limit: S,
    pub mark_seam: bool,
}
pub type SelectionBand = Band<SelectionTrace, f32>;
pub type ProgramBand = Band<ProgramTrace, Scalar>;
impl SelectionBand {
    pub(crate) fn resolve(&self, c: &Content) -> Result<band::Params> {
        Ok(band::Params {
            curve: self.curve.resolve(c)?,
            distances: self.distances.clone(),
            miter_limit: self.miter_limit,
            mark_seam: self.mark_seam,
        })
    }
}
impl ProgramBand {
    pub(crate) fn compile(&self, p: &Program) -> Result<SelectionBand> {
        if !(2..=8).contains(&self.distances.len()) {
            return Err(failure(None, "surface band requires 2..8 distances"));
        }
        Ok(SelectionBand {
            curve: self.curve.compile(p)?,
            distances: self
                .distances
                .iter()
                .map(|x| x.evaluate(p))
                .collect::<Result<_>>()?,
            miter_limit: self.miter_limit.evaluate(p)?,
            mark_seam: self.mark_seam,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Fill {
    pub boundary_anchor: [Scalar; 3],
    pub anchor_tolerance: Scalar,
    pub projection_normal: [Scalar; 3],
    pub interior_points: Vec<[Scalar; 3]>,
    pub topology: mesh_model::quad_junction::QuadJunctionTopology,
    pub material: u32,
    #[serde(default)]
    pub reference: Option<mesh_model::character_topology::ReferenceSurface>,
}
impl Fill {
    pub(crate) fn compile(&self, p: &Program) -> Result<fill::IrregularQuadFillPatch> {
        if !(1..=64).contains(&self.interior_points.len()) {
            return Err(failure(
                None,
                "irregular fill accepts 1..64 interior points",
            ));
        }
        Ok(fill::IrregularQuadFillPatch {
            boundary_anchor: values(&self.boundary_anchor, p)?,
            anchor_tolerance: self.anchor_tolerance.evaluate(p)?,
            projection_normal: values(&self.projection_normal, p)?,
            interior_points: self
                .interior_points
                .iter()
                .map(|v| values(v, p))
                .collect::<Result<_>>()?,
            topology: self.topology.clone(),
            material: self.material,
            reference: self.reference.clone(),
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DensityGroup<T, S> {
    pub target: T,
    pub target_length: S,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Density<T, S> {
    pub groups: Vec<DensityGroup<T, S>>,
    pub iterations: u32,
    pub max_edits: u32,
    pub relaxation: S,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<remesh::RemeshQuality>,
}
pub type SelectionDensity = Density<String, f32>;
pub type ProgramDensity = Density<Target, Scalar>;
impl SelectionDensity {
    pub fn resolve_with(
        &self,
        mut selected: impl FnMut(&str) -> Result<Vec<mesh_model::VertexId>>,
    ) -> Result<remesh::DensityRemeshParams> {
        if self.groups.is_empty() || self.groups.len() > 512 {
            return Err(failure(
                None,
                "density requires 1..512 disjoint vertex groups",
            ));
        }
        let mut seen = std::collections::BTreeSet::new();
        let mut lengths = Vec::new();
        for g in &self.groups {
            let vertices = selected(&g.target)?;
            if vertices.is_empty() || vertices.len() > 1536 {
                return Err(failure(None, "density groups require 1..1536 vertices"));
            }
            for vertex in vertices {
                if !seen.insert(vertex) {
                    return Err(failure(None, "density groups overlap"));
                }
                lengths.push(remesh::VertexTargetLength {
                    vertex,
                    target_length: g.target_length,
                });
            }
            if lengths.len() > 1536 {
                return Err(failure(None, "density field exceeds 1536 vertices"));
            }
        }
        Ok(remesh::DensityRemeshParams {
            target_lengths: lengths,
            iterations: self.iterations,
            max_edits: self.max_edits,
            relaxation: self.relaxation,
            quality: self.quality.clone(),
        })
    }
    pub(crate) fn resolve(&self, c: &Content) -> Result<remesh::DensityRemeshParams> {
        self.resolve_with(|name| program_character::resolve_vertices(c, Some(name)))
    }
}
impl ProgramDensity {
    pub(crate) fn compile(&self, p: &Program) -> Result<SelectionDensity> {
        if self.groups.is_empty() || self.groups.len() > 512 {
            return Err(failure(None, "density requires 1..512 groups"));
        }
        Ok(SelectionDensity {
            groups: self
                .groups
                .iter()
                .map(|g| {
                    Ok(DensityGroup {
                        target: String::new(),
                        target_length: g.target_length.evaluate(p)?,
                    })
                })
                .collect::<Result<_>>()?,
            iterations: self.iterations,
            max_edits: self.max_edits,
            relaxation: self.relaxation.evaluate(p)?,
            quality: self.quality.clone(),
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Volume<T, S> {
    pub iterations: u32,
    pub tolerance: S,
    pub volume_tolerance: S,
    pub components: Vec<T>,
}
pub type SelectionVolume = Volume<String, f32>;
pub type ProgramVolume = Volume<Target, Scalar>;
impl SelectionVolume {
    pub fn resolve_with(
        &self,
        mut selected: impl FnMut(&str) -> Result<Vec<mesh_model::VertexId>>,
    ) -> Result<arap::VolumeParams> {
        if self.components.is_empty() || self.components.len() > 32 {
            return Err(failure(
                None,
                "volume ARAP requires 1..32 complete components",
            ));
        }
        Ok(arap::VolumeParams {
            iterations: self.iterations,
            tolerance: self.tolerance,
            volume_tolerance: self.volume_tolerance,
            components: self
                .components
                .iter()
                .map(|x| selected(x))
                .collect::<Result<_>>()?,
        })
    }
    pub(crate) fn resolve(&self, c: &Content) -> Result<arap::VolumeParams> {
        self.resolve_with(|name| program_character::resolve_vertices(c, Some(name)))
    }
}
impl ProgramVolume {
    pub(crate) fn compile(&self, p: &Program) -> Result<SelectionVolume> {
        if self.components.is_empty() || self.components.len() > 32 {
            return Err(failure(None, "volume ARAP requires 1..32 components"));
        }
        Ok(SelectionVolume {
            iterations: self.iterations,
            tolerance: self.tolerance.evaluate(p)?,
            volume_tolerance: self.volume_tolerance.evaluate(p)?,
            components: vec![String::new(); self.components.len()],
        })
    }
}
fn check_target(target: &Target, kind: EntityKind, max: usize) -> Result<()> {
    if target.entity_kind != kind || target.min_count < 1 || target.max_count > max {
        return Err(failure(
            None,
            format!("facial target requires count-checked {kind:?} within 1..{max}"),
        ));
    }
    Ok(())
}
/// Return secondary targets in their authored order for the forward-dependency audit.
pub(crate) fn dependencies<'a>(edit: &'a Edit, primary: &Target) -> Result<Vec<&'a Target>> {
    let mut dependencies = vec![];
    match edit {
        Edit::SurfaceOffsetBand { params } => {
            check_target(primary, EntityKind::Face, 64)?;
            for target in params.curve.spans.iter().flat_map(|span| &span.route) {
                check_target(target, EntityKind::Face, 1)?;
                dependencies.push(target);
            }
        }
        Edit::IrregularQuadFill { .. } => check_target(primary, EntityKind::Edge, 64)?,
        Edit::RemeshDensity { pins, params, .. } => {
            check_target(primary, EntityKind::Face, 512)?;
            for target in pins
                .iter()
                .chain(params.groups.iter().map(|group| &group.target))
            {
                check_target(target, EntityKind::Vertex, 1536)?;
                dependencies.push(target);
            }
        }
        Edit::VolumeArap {
            pins,
            handles,
            params,
        } => {
            check_target(primary, EntityKind::Vertex, 4096)?;
            if handles.is_empty() || handles.len() > 256 {
                return Err(failure(None, "volume ARAP requires 1..256 handles"));
            }
            for target in pins
                .iter()
                .chain(handles.iter().map(|h| &h.target))
                .chain(&params.components)
            {
                check_target(target, EntityKind::Vertex, 4096)?;
                dependencies.push(target);
            }
        }
        _ => {}
    }
    Ok(dependencies)
}
fn bind_target(c: &mut Content, step: &str, label: &str, target: &Target) -> Result<String> {
    let selection = target.resolve(c, step)?;
    let key = format!("facial:{step}:{label}");
    c.selections.insert(key.clone(), selection);
    Ok(key)
}
/// Replace compiled placeholders with selections resolved against this regeneration.
pub(crate) fn bind(
    edit: &Edit,
    compiled: &mut SelectionOperation,
    c: &mut Content,
    step: &str,
) -> Result<()> {
    match (edit, compiled) {
        (
            Edit::SurfaceOffsetBand { params },
            SelectionOperation::SurfaceOffsetBand { params: out },
        ) => params.curve.bind(&mut out.curve, c, step)?,
        (
            Edit::RemeshDensity { pins, params, .. },
            SelectionOperation::RemeshDensity {
                pins: rp,
                params: out,
                ..
            },
        ) => {
            if let Some(t) = pins {
                *rp = Some(bind_target(c, step, "pins", t)?);
            }
            for (i, (g, r)) in params.groups.iter().zip(&mut out.groups).enumerate() {
                r.target = bind_target(c, step, &format!("density:{i}"), &g.target)?;
            }
        }
        (
            Edit::VolumeArap {
                pins,
                handles,
                params,
            },
            SelectionOperation::VolumeArap {
                pins: rp,
                handles: rh,
                params: out,
            },
        ) => {
            if let Some(t) = pins {
                *rp = Some(bind_target(c, step, "pins", t)?);
            }
            for (i, (h, r)) in handles.iter().zip(rh).enumerate() {
                r.selection = bind_target(c, step, &format!("handle:{i}"), &h.target)?;
            }
            for (i, (t, r)) in params
                .components
                .iter()
                .zip(&mut out.components)
                .enumerate()
            {
                *r = bind_target(c, step, &format!("component:{i}"), t)?;
            }
        }
        _ => {}
    }
    Ok(())
}
