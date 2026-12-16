//! Exact affine translation accounting for explicitly analytic placements.
use super::{ModelError, invalid};
use crate::spatial::dyadic64;
/// Original binary values, before adding the world origin or cancelling affine terms.
pub struct OffsetTranslation {
    pub origin: [f32; 3],
    pub source_rotation: [[f32; 3]; 3],
    pub source_position: [f64; 3],
    pub alignment_rotation: [[f64; 3]; 3],
    pub anchor: [f64; 3],
    pub base_translation: [f64; 3],
}
/// Validate the existing published origin against the frozen original affine
/// terms. This is guard-only: never replace a candidate, re-evaluate its f64
/// composition, or rescue a frame rejected by existing conversion/range guards.
/// Linear values use 2^-1074 units and products use 2^-2148; comparisons are exact.
pub fn validate_offset_translation(
    candidate: [f32; 3],
    t: &OffsetTranslation,
    tolerance: f64,
) -> Result<(), ModelError> {
    if !tolerance.is_finite()
        || tolerance < 0.
        || candidate.iter().chain(&t.origin).any(|v| !v.is_finite())
        || t.source_rotation.iter().flatten().any(|v| !v.is_finite())
        || t.source_position
            .iter()
            .chain(&t.anchor)
            .chain(&t.base_translation)
            .chain(t.alignment_rotation.iter().flatten())
            .any(|v| !v.is_finite())
    {
        return Err(invalid(
            "analytic translation terms and tolerance must be finite and valid",
        ));
    }
    let bound = dyadic64(tolerance) << 1074usize;
    for (i, &cand) in candidate.iter().enumerate() {
        let mut exact = dyadic64(f64::from(t.origin[i])) << 1074usize;
        for j in 0..3 {
            exact += dyadic64(f64::from(t.source_rotation[i][j])) * dyadic64(t.source_position[j]);
            exact -= dyadic64(t.alignment_rotation[i][j]) * dyadic64(t.anchor[j]);
            exact += dyadic64(t.alignment_rotation[i][j]) * dyadic64(t.base_translation[j]);
        }
        let error = (dyadic64(f64::from(cand)) << 1074usize) - exact;
        if error.magnitude() > bound.magnitude() {
            return Err(invalid(
                "analytic placement translation loses original local/anchor/base offsets beyond authored tolerance",
            ));
        }
    }
    Ok(())
}
