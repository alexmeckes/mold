//! Finite subdivision patch fairing with exact authored crease rails.
//!
//! Uses the bounded patch-fairing solver and its represented convergence,
//! displacement, precision, orientation and contact audits. Positive crease
//! endpoints are frozen. Fractional and dart endpoints additionally freeze
//! their incident face supports, retaining their actual one-pass evaluated
//! vertex and edge samples, rather than only their cage coordinates.
//!
//! The bending objective omits crease vertex and crease edge residual centers;
//! all remaining rows use the actual finite semi-sharp Catmull–Clark masks.
//! `crease` and `protected` vertex outputs identify rail endpoints and the full
//! automatic support set, respectively. Caller `pinned` outputs stay separate.
//! This does not add position/frame/view target fitting or limit-surface locks.
use super::*;
pub use crate::subdivision_patch_fair::{Params, Report};
pub fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    build_with_report(source, faces, pins, params).map(|(plan, _)| plan)
}
pub fn build_with_report(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    params: &Params,
) -> Result<(OperationPlan, Report), ModelError> {
    crate::subdivision_patch_fair::build_mode(source, faces, pins, params, true)
}
