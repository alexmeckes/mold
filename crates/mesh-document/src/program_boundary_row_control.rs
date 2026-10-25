//! Boundary row authoring keeps f64 controls and independently resolves pins.
use crate::{
    EntityKind, Result,
    program::{Edit, Program, Scalar, Target, failure},
};
use mesh_model::boundary_row_control::{Params, Row};
fn point(v: &[Scalar; 3], p: &Program) -> Result<[f64; 3]> {
    Ok([
        v[0].evaluate_f64(p)?,
        v[1].evaluate_f64(p)?,
        v[2].evaluate_f64(p)?,
    ])
}
pub(crate) fn compile(v: &Params<Scalar>, p: &Program) -> Result<Params> {
    if v.rows.is_empty()
        || v.rows.len() > 16
        || v.rows.iter().any(|r| {
            !(2..=32).contains(&r.directions.len()) || r.spacing.len() != r.directions.len()
        })
    {
        return Err(failure(
            None,
            "boundary row controls require 1..16 rows with 2..32 directions and matching physical spacing",
        ));
    }
    Ok(Params {
        boundary_anchor: point(&v.boundary_anchor, p)?,
        anchor_tolerance: v.anchor_tolerance.evaluate_f64(p)?,
        rows: v
            .rows
            .iter()
            .map(|r| {
                Ok(Row {
                    start_station: r.start_station,
                    directions: r
                        .directions
                        .iter()
                        .map(|v| point(v, p))
                        .collect::<Result<_>>()?,
                    spacing: r
                        .spacing
                        .iter()
                        .map(|v| v.evaluate_f64(p))
                        .collect::<Result<_>>()?,
                })
            })
            .collect::<Result<_>>()?,
        max_displacement: v.max_displacement.evaluate_f64(p)?,
        max_distance: v.max_distance.evaluate_f64(p)?,
        max_boundary_angle_radians: v.max_boundary_angle_radians.evaluate_f64(p)?,
        allow_sheet_boundary: v.allow_sheet_boundary,
    })
}
pub(crate) fn validate_targets(edit: &Edit, primary: &Target) -> Result<()> {
    if let Edit::BoundaryRowControl { pins, .. } = edit {
        if primary.entity_kind != EntityKind::Face
            || primary.min_count < 1
            || primary.max_count > 64
        {
            return Err(failure(
                None,
                "boundary row controls require 1..64 count-checked faces",
            ));
        }
        if let Some(pins) = pins
            && (pins.entity_kind != EntityKind::Vertex || pins.min_count < 1 || pins.max_count > 81)
        {
            return Err(failure(
                None,
                "boundary row pins require 1..81 count-checked vertices",
            ));
        }
    }
    Ok(())
}
#[cfg(test)]
pub(crate) mod tests;
