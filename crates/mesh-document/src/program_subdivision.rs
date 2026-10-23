//! Scalar controls for authored subdivision-ready topology. Targets remain revision scoped.
use crate::{
    EntityKind, Result,
    program::{Edit, Program, Scalar, Target, failure, values},
};
use mesh_model::{quad_inset_band, quad_patch_replace};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Patch {
    pub boundary_anchor: [Scalar; 3],
    pub anchor_tolerance: Scalar,
    pub interior_points: Vec<[Scalar; 3]>,
    pub topology: mesh_model::quad_junction::QuadJunctionTopology,
    pub max_distance: Scalar,
    #[serde(default)]
    pub reference: Option<mesh_model::character_topology::ReferenceSurface>,
}
impl Patch {
    pub(crate) fn compile(
        &self,
        program: &Program,
    ) -> Result<quad_patch_replace::QuadPatchReplaceParams> {
        if self.interior_points.len() > 64 {
            return Err(failure(
                None,
                "quad patch replacement accepts at most 64 interior guides",
            ));
        }
        Ok(quad_patch_replace::QuadPatchReplaceParams {
            boundary_anchor: values(&self.boundary_anchor, program)?,
            anchor_tolerance: self.anchor_tolerance.evaluate(program)?,
            interior_points: self
                .interior_points
                .iter()
                .map(|v| values(v, program))
                .collect::<Result<_>>()?,
            topology: self.topology.clone(),
            max_distance: self.max_distance.evaluate(program)?,
            reference: self.reference.clone(),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Ring {
    pub fraction: Scalar,
    #[serde(default = "zero")]
    pub normal_offset: Scalar,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Band {
    pub rings: Vec<Ring>,
}
impl Band {
    pub(crate) fn compile(
        &self,
        program: &Program,
    ) -> Result<quad_inset_band::QuadInsetBandParams> {
        if !(1..=16).contains(&self.rings.len()) {
            return Err(failure(None, "quad inset band requires 1..16 rings"));
        }
        Ok(quad_inset_band::QuadInsetBandParams {
            rings: self
                .rings
                .iter()
                .map(|ring| {
                    Ok(quad_inset_band::QuadInsetRing {
                        fraction: ring.fraction.evaluate(program)?,
                        normal_offset: ring.normal_offset.evaluate(program)?,
                    })
                })
                .collect::<Result<_>>()?,
        })
    }
}

pub(crate) fn dependencies<'a>(edit: &'a Edit, primary: &Target) -> Result<Vec<&'a Target>> {
    let (kind, min, max) = match edit {
        Edit::QuadPatchReplace { .. } => (EntityKind::Face, 1, 64),
        Edit::InsetCurvedRegion { .. } | Edit::QuadRegionInset { .. } => (EntityKind::Face, 2, 32),
        Edit::QuadInsetBand { .. } => (EntityKind::Face, 1, 1),
        Edit::QuadStripRemove { .. } => (EntityKind::Edge, 4, 64),
        _ => return Ok(vec![]),
    };
    if primary.entity_kind != kind || primary.min_count < min || primary.max_count > max {
        return Err(failure(
            None,
            format!(
                "subdivision topology target requires count-checked {kind:?} within {min}..{max}"
            ),
        ));
    }
    Ok(vec![])
}

fn zero() -> Scalar {
    Scalar::Literal(0.)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn program_ring_defaults_normal_offset_like_direct_and_selection_forms() {
        let band: Band =
            serde_json::from_value(serde_json::json!({"rings":[{"fraction":0.12}]})).unwrap();
        let program: Program =
            serde_json::from_value(serde_json::json!({"version":1,"parameters":{},"steps":[]}))
                .unwrap();
        let compiled = band.compile(&program).unwrap();
        let direct: quad_inset_band::QuadInsetBandParams =
            serde_json::from_value(serde_json::json!({"rings":[{"fraction":0.12}]})).unwrap();
        assert_eq!(compiled, direct);
        assert_eq!(compiled.rings[0].normal_offset, 0.);
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RegionInset {
    pub boundary_anchor: [Scalar; 3],
    pub anchor_tolerance: Scalar,
    pub rings: Vec<Vec<[Scalar; 3]>>,
}
impl RegionInset {
    pub(crate) fn compile(
        &self,
        program: &Program,
    ) -> Result<mesh_model::quad_region_inset::Params> {
        if self.rings.len() > 4 || self.rings.iter().map(Vec::len).sum::<usize>() > 64 {
            return Err(failure(None, "quad region inset guide budget exceeded"));
        }
        Ok(mesh_model::quad_region_inset::Params {
            boundary_anchor: values(&self.boundary_anchor, program)?,
            anchor_tolerance: self.anchor_tolerance.evaluate(program)?,
            rings: self
                .rings
                .iter()
                .map(|r| r.iter().map(|p| values(p, program)).collect())
                .collect::<Result<_>>()?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CurvedInsetRing {
    pub chart_width: Scalar,
    pub depth: Scalar,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CurvedInset {
    pub projection_normal: [Scalar; 3],
    pub rings: Vec<CurvedInsetRing>,
}
impl CurvedInset {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::inset_curved_region::Params> {
        if !(1..=4).contains(&self.rings.len()) {
            return Err(failure(None, "curved inset requires 1..4 rings"));
        }
        Ok(mesh_model::inset_curved_region::Params {
            projection_normal: values(&self.projection_normal, p)?,
            rings: self
                .rings
                .iter()
                .map(|r| {
                    Ok(mesh_model::inset_curved_region::Ring {
                        chart_width: r.chart_width.evaluate(p)?,
                        depth: r.depth.evaluate(p)?,
                    })
                })
                .collect::<Result<_>>()?,
        })
    }
}
