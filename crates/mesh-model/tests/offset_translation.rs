use mesh_model::assembly::{OffsetTranslation, validate_offset_translation};
fn terms() -> OffsetTranslation {
    OffsetTranslation {
        origin: [2f32.powi(60); 3],
        source_rotation: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
        source_position: [1., 0., 0.],
        alignment_rotation: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
        anchor: [0.; 3],
        base_translation: [0.; 3],
    }
}
#[test]
fn analytic_offset_translation_preserves_original_terms_and_inclusive_tolerance() {
    let mut t = terms();
    let candidate = t.origin;
    assert!(validate_offset_translation(candidate, &t, 1e-9).is_err());
    t.anchor = [0.25, 0.125, -0.25];
    t.base_translation = [0.5, 0.25, 0.5];
    assert!(validate_offset_translation(candidate, &t, 1e-9).is_err());
    t.anchor = [0.; 3];
    t.base_translation = [0.; 3];
    t.source_position = [1.25, 0., 0.];
    assert!(validate_offset_translation(candidate, &t, 1.25).is_ok());
    assert!(
        validate_offset_translation(candidate, &t, f64::from_bits(1.25f64.to_bits() - 1)).is_err()
    );
    t.source_position = [0.; 3];
    assert!(validate_offset_translation(candidate, &t, 0.).is_ok());
    t.source_position = [1., 0., 0.];
    t.anchor = [1., 0., 0.];
    assert!(validate_offset_translation(candidate, &t, 0.).is_ok());
    // No blanket huge-origin rejection: this offset is actually representable.
    t.anchor = [0.; 3];
    t.source_position = [2f64.powi(40), 0., 0.];
    let fit = [candidate[0] + 2f32.powi(40), candidate[1], candidate[2]];
    assert!(validate_offset_translation(fit, &t, 0.).is_ok());
}
#[test]
fn analytic_offset_translation_guard_never_replaces_a_wrong_candidate() {
    let mut t = terms();
    t.anchor = [f64::from(t.origin[0]), 0., 0.];
    let old = [0., t.origin[1], t.origin[2]];
    // Exact result1 would fit, but existing candidate0 must reject, not repair.
    assert!(validate_offset_translation(old, &t, 0.).is_err());
    // Exact target is just above the f32 midpoint; even a valid upper neighbor
    // cannot rescue the lower candidate selected by the unchanged f64 path.
    t.origin = [0.; 3];
    t.anchor = [-2f64.powi(-80), 0., 0.];
    t.base_translation = [2f64.powi(-24), 0., 0.];
    assert!(validate_offset_translation([1., 0., 0.], &t, 2f64.powi(-24)).is_err());
    assert!(validate_offset_translation([1., 0., 0.], &t, -1.).is_err());
}
