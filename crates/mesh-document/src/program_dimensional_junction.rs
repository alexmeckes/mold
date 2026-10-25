//! Dimensional junctions and physical blending rows preserve authored f64 controls.
use crate::{
    EntityKind, Result,
    program::{Edit, Program, Scalar, Target, failure},
};
use mesh_model::{boundary_blending_rows as rows, dimensional_profile_junction as junction};
fn point(v: &[Scalar; 3], p: &Program) -> Result<[f64; 3]> {
    Ok([
        v[0].evaluate_f64(p)?,
        v[1].evaluate_f64(p)?,
        v[2].evaluate_f64(p)?,
    ])
}
pub(crate) fn compile_rows(v: &rows::Params<Scalar>, p: &Program) -> Result<rows::Params> {
    if v.rows.is_empty()
        || v.rows.len() > 16
        || v.rows.iter().any(|r| {
            !(2..=32).contains(&r.directions.len())
                || !(1..=8).contains(&r.spacing.len())
                || r.spacing
                    .iter()
                    .any(|level| level.len() != r.directions.len())
        })
    {
        return Err(failure(
            None,
            "blending rows require 1..16 strips, 2..32 stations and 1..8 complete spacing levels",
        ));
    }
    Ok(rows::Params {
        boundary_anchor: point(&v.boundary_anchor, p)?,
        anchor_tolerance: v.anchor_tolerance.evaluate_f64(p)?,
        rows: v
            .rows
            .iter()
            .map(|r| {
                Ok(rows::Row {
                    start_station: r.start_station,
                    directions: r
                        .directions
                        .iter()
                        .map(|v| point(v, p))
                        .collect::<Result<_>>()?,
                    spacing: r
                        .spacing
                        .iter()
                        .map(|level| {
                            level
                                .iter()
                                .map(|v| v.evaluate_f64(p))
                                .collect::<Result<_>>()
                        })
                        .collect::<Result<_>>()?,
                    slope_falloff: r.slope_falloff.evaluate_f64(p)?,
                })
            })
            .collect::<Result<_>>()?,
        max_displacement: v.max_displacement.evaluate_f64(p)?,
        max_distance: v.max_distance.evaluate_f64(p)?,
        max_boundary_angle_radians: v.max_boundary_angle_radians.evaluate_f64(p)?,
        allow_sheet_boundary: v.allow_sheet_boundary,
    })
}
pub(crate) fn compile_junction(
    v: &junction::Params<Scalar>,
    p: &Program,
) -> Result<junction::Params> {
    if !(3..=4).contains(&v.incoming.len()) {
        return Err(failure(
            None,
            "dimensional junction requires three or four incoming sections",
        ));
    }
    Ok(junction::Params {
        background: v.background.clone(),
        background_normal: v.background_normal,
        background_mapping: v.background_mapping,
        boundary_anchor: point(&v.boundary_anchor, p)?,
        center_anchor: point(&v.center_anchor, p)?,
        radial_anchor: point(&v.radial_anchor, p)?,
        max_motion: v.max_motion.evaluate_f64(p)?,
        iterations: v.iterations,
        tolerance: v.tolerance.evaluate_f64(p)?,
        anchor_tolerance: v.anchor_tolerance.evaluate_f64(p)?,
        phase: v.phase,
        max_distance: v.max_distance.evaluate_f64(p)?,
        incoming: v
            .incoming
            .iter()
            .map(|s| {
                Ok(junction::Incoming {
                    bands: s.bands.clone(),
                    boundary_start: s.boundary_start,
                    boundary_count: s.boundary_count,
                    width: s.width.evaluate_f64(p)?,
                    depth: s.depth.evaluate_f64(p)?,
                    shoulder_radius: s.shoulder_radius.evaluate_f64(p)?,
                    blend_length: s.blend_length.evaluate_f64(p)?,
                })
            })
            .collect::<Result<_>>()?,
    })
}
pub(crate) fn validate_targets(edit: &Edit, primary: &Target) -> Result<()> {
    let maximum = match edit {
        Edit::BoundaryBlendingRows { .. } => 64,
        Edit::DimensionalProfileJunction { .. } => 256,
        _ => return Ok(()),
    };
    if primary.entity_kind != EntityKind::Face
        || primary.min_count < 1
        || primary.max_count > maximum
    {
        return Err(failure(
            None,
            "dimensional operations require bounded count-checked face targets",
        ));
    }
    if let Edit::BoundaryBlendingRows {
        pins: Some(pins), ..
    } = edit
        && (pins.entity_kind != EntityKind::Vertex || pins.min_count < 1 || pins.max_count > 81)
    {
        return Err(failure(
            None,
            "blending row pins require 1..81 count-checked vertices",
        ));
    }
    Ok(())
}
#[cfg(test)]
pub(crate) mod tests;
