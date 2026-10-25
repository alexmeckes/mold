//! Generated topology controls retain authored f64 values through regeneration.
use crate::{
    EntityKind, Result,
    program::{Edit, Program, Scalar, Target, failure},
};
use mesh_model::{controlled_shoulder_transition, generated_pole_patch, tangent_junction_patch};

fn point(v: &[Scalar; 3], p: &Program) -> Result<[f64; 3]> {
    Ok([
        v[0].evaluate_f64(p)?,
        v[1].evaluate_f64(p)?,
        v[2].evaluate_f64(p)?,
    ])
}

pub(crate) fn compile_pole(
    v: &generated_pole_patch::Params<Scalar>,
    p: &Program,
) -> Result<generated_pole_patch::Params> {
    Ok(generated_pole_patch::Params {
        boundary_anchor: point(&v.boundary_anchor, p)?,
        anchor_tolerance: v.anchor_tolerance.evaluate_f64(p)?,
        short_side: v.short_side,
        pole_cell: v.pole_cell,
        iterations: v.iterations,
        tolerance: v.tolerance.evaluate_f64(p)?,
        max_distance: v.max_distance.evaluate_f64(p)?,
        reference: v.reference.clone(),
    })
}

pub(crate) fn compile_shoulder(
    v: &controlled_shoulder_transition::Params<Scalar>,
    p: &Program,
) -> Result<controlled_shoulder_transition::Params> {
    if v.spacing.len() > 8 || v.transition_starts.len() > 32 {
        return Err(failure(
            None,
            "controlled shoulder exceeds spacing or transition budgets",
        ));
    }
    Ok(controlled_shoulder_transition::Params {
        first_anchor: point(&v.first_anchor, p)?,
        second_anchor: point(&v.second_anchor, p)?,
        anchor_tolerance: v.anchor_tolerance.evaluate_f64(p)?,
        spacing: v
            .spacing
            .iter()
            .map(|x| x.evaluate_f64(p))
            .collect::<Result<_>>()?,
        transition_row: v.transition_row,
        transition_starts: v.transition_starts.clone(),
        pole_bias: v
            .pole_bias
            .as_ref()
            .map(|x| x.evaluate_f64(p))
            .transpose()?,
        reference: v.reference.clone(),
    })
}

pub(crate) fn validate_targets(edit: &Edit, primary: &Target) -> Result<()> {
    let check = |target: &Target, kind, min, max| {
        if target.entity_kind != kind || target.min_count < min || target.max_count > max {
            Err(failure(
                None,
                "surface topology operation requires bounded count-checked targets",
            ))
        } else {
            Ok(())
        }
    };
    match edit {
        Edit::TangentJunctionPatch { .. } | Edit::GeneratedPolePatch { .. } => {
            check(primary, EntityKind::Face, 1, 64)
        }
        Edit::ControlledShoulderTransition {
            second,
            replace_faces,
            ..
        } => {
            if let Some(patch) = replace_faces {
                check(patch, EntityKind::Face, 1, 256)?;
            }
            check(primary, EntityKind::Edge, 4, 64)?;
            check(second, EntityKind::Edge, 4, 64)
        }
        _ => Ok(()),
    }
}

pub(crate) fn compile_junction(
    v: &tangent_junction_patch::Params<Scalar>,
    p: &Program,
) -> Result<tangent_junction_patch::Params> {
    if !(3..=4).contains(&v.incoming.len()) {
        return Err(failure(
            None,
            "tangent junction requires three or four incoming sections",
        ));
    }
    Ok(tangent_junction_patch::Params {
        base: compile_pole(&v.base, p)?,
        incoming: v
            .incoming
            .iter()
            .map(|x| {
                Ok(tangent_junction_patch::Incoming {
                    boundary_station: x.boundary_station,
                    direction: point(&x.direction, p)?,
                    cross_section: point(&x.cross_section, p)?,
                })
            })
            .collect::<Result<_>>()?,
        blend_extent: v.blend_extent.evaluate_f64(p)?,
        allow_sheet_boundary: v.allow_sheet_boundary,
        max_boundary_angle_radians: v.max_boundary_angle_radians.evaluate_f64(p)?,
    })
}

#[cfg(test)]
pub(crate) mod tests;

pub(crate) fn resolve_faces(
    c: &crate::Content,
    name: Option<&str>,
) -> Result<Vec<mesh_model::FaceId>> {
    let Some(name) = name else {
        return Ok(Vec::new());
    };
    let selection = crate::resolve(c, name)?;
    if !(1..=256).contains(&selection.entities.len()) {
        return Err(failure(
            None,
            "controlled shoulder replacement requires 1..256 selected faces",
        ));
    }
    selection
        .entities
        .into_iter()
        .map(|entity| match entity {
            crate::EntityRef::Face(id) => Ok(id),
            _ => Err(failure(
                None,
                "controlled shoulder replacement requires a face selection",
            )),
        })
        .collect()
}
