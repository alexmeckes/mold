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
pub struct PartialStrip {
    pub row: Vec<[Scalar; 3]>,
    pub patch: Patch,
    pub end_transitions: [Vec<u32>; 2],
}
impl PartialStrip {
    pub(crate) fn compile_insert(
        &self,
        program: &Program,
    ) -> Result<mesh_model::partial_quad_strip_insert::Params> {
        let p = self.compile(program)?;
        Ok(mesh_model::partial_quad_strip_insert::Params {
            row: p.row,
            patch: p.patch,
            end_transitions: p.end_transitions,
        })
    }

    pub(crate) fn compile(
        &self,
        program: &Program,
    ) -> Result<mesh_model::partial_quad_strip_remove::Params> {
        if !(4..=32).contains(&self.row.len()) {
            return Err(failure(None, "partial strip requires 4..32 row anchors"));
        }
        Ok(mesh_model::partial_quad_strip_remove::Params {
            row: self
                .row
                .iter()
                .map(|v| values(v, program))
                .collect::<Result<_>>()?,
            patch: self.patch.compile(program)?,
            end_transitions: self.end_transitions.clone(),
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
        Edit::SolvedQuadStripInsert { .. } => (EntityKind::Face, 3, 16),
        Edit::ProfileQuadRow { .. } => (EntityKind::Edge, 3, 33),
        Edit::SubdivisionPatchFair { .. } | Edit::SubdivisionCreaseFair { .. } => {
            (EntityKind::Face, 4, 64)
        }
        Edit::SolvedPartialQuadStripRemove { .. } => (EntityKind::Face, 20, 20),
        Edit::SolvedPartialQuadStripInsert { .. } => (EntityKind::Face, 2, 2),
        Edit::PartialQuadStripInsert { .. }
        | Edit::PartialQuadStripRemove { .. }
        | Edit::QuadPatchReplace { .. } => (EntityKind::Face, 1, 64),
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

#[cfg(test)]
mod partial_strip_tests {
    use super::*;
    #[test]
    fn partial_strip_scalars_resolve_and_target_kind_is_checked() {
        let p: Program = serde_json::from_value(serde_json::json!({"version":1,"parameters":{"height":{"value":0.25,"min":0.1,"max":0.5}},"steps":[]})).unwrap();
        let controls: PartialStrip = serde_json::from_value(serde_json::json!({"row":[[1,2,{"parameter":"height"}],[2,2,0],[3,2,0],[4,2,0]],"patch":{"boundary_anchor":[0,0,0],"anchor_tolerance":0.0001,"interior_points":[[1,1,{"parameter":"height"}]],"topology":{"kind":"authored","quads":[[0,1,2,3]]},"max_distance":{"parameter":"height"}},"end_transitions":[[0],[1]]})).unwrap();
        let compiled = controls.compile(&p).unwrap();
        assert_eq!(compiled.row[0][2], 0.25);
        assert_eq!(compiled.patch.interior_points[0][2], 0.25);
        assert_eq!(compiled.patch.max_distance, 0.25);
        let edit = Edit::PartialQuadStripRemove {
            params: Box::new(controls),
        };
        let face:Target=serde_json::from_value(serde_json::json!({"source":{"kind":"query","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.9}},"entity_kind":"face","min_count":20,"max_count":20})).unwrap();
        assert!(dependencies(&edit, &face).is_ok());
        let mut edge = face.clone();
        edge.entity_kind = EntityKind::Edge;
        assert!(dependencies(&edit, &edge).is_err());
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SolvedPartialStrip {
    pub boundary_anchor: [Scalar; 3],
    pub anchor_tolerance: Scalar,
    pub row: Vec<[Scalar; 3]>,
    pub iterations: u32,
    pub tolerance: Scalar,
    pub max_distance: Scalar,
}
impl SolvedPartialStrip {
    pub(crate) fn compile(
        &self,
        program: &Program,
    ) -> Result<mesh_model::solved_partial_quad_strip_remove::Params> {
        Ok(mesh_model::solved_partial_quad_strip_remove::Params {
            boundary_anchor: values(&self.boundary_anchor, program)?,
            anchor_tolerance: self.anchor_tolerance.evaluate(program)?,
            row: self
                .row
                .iter()
                .map(|p| values(p, program))
                .collect::<Result<_>>()?,
            iterations: self.iterations,
            tolerance: self.tolerance.evaluate(program)?,
            max_distance: self.max_distance.evaluate(program)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SolvedInsert {
    pub boundary_anchor: [Scalar; 3],
    pub anchor_tolerance: Scalar,
    pub max_distance: Scalar,
}
impl SolvedInsert {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::solved_partial_quad_strip_insert::Params> {
        Ok(mesh_model::solved_partial_quad_strip_insert::Params {
            boundary_anchor: values(&self.boundary_anchor, p)?,
            anchor_tolerance: self.anchor_tolerance.evaluate(p)?,
            max_distance: self.max_distance.evaluate(p)?,
        })
    }
}

#[cfg(test)]
mod row_insert_tests {
    use super::*;
    #[test]
    fn insertion_scalar_controls_resolve_and_target_kinds_reject() {
        let p:Program=serde_json::from_value(serde_json::json!({"version":1,"parameters":{"bound":{"value":0.1,"min":0.01,"max":1.}},"steps":[]})).unwrap();
        let controls:SolvedInsert=serde_json::from_value(serde_json::json!({"boundary_anchor":[0,0,0],"anchor_tolerance":0.0001,"max_distance":{"parameter":"bound"}})).unwrap();
        assert_eq!(controls.compile(&p).unwrap().max_distance, 0.1);
        let edit = Edit::SolvedPartialQuadStripInsert { params: controls };
        let mut target:Target=serde_json::from_value(serde_json::json!({"source":{"kind":"query","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.9}},"entity_kind":"face","min_count":2,"max_count":2})).unwrap();
        assert!(dependencies(&edit, &target).is_ok());
        target.entity_kind = EntityKind::Edge;
        assert!(dependencies(&edit, &target).is_err());
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Fair {
    pub strength: Scalar,
    pub iterations: u32,
    pub tolerance: Scalar,
    pub max_displacement: Scalar,
}
impl Fair {
    pub(crate) fn compile(
        &self,
        program: &Program,
    ) -> Result<mesh_model::subdivision_patch_fair::Params> {
        Ok(mesh_model::subdivision_patch_fair::Params {
            strength: self.strength.evaluate(program)?,
            iterations: self.iterations,
            tolerance: self.tolerance.evaluate(program)?,
            max_displacement: self.max_displacement.evaluate(program)?,
        })
    }
}
