//! Focused checked rigid-frame math for asset pattern placement.
use mesh_model::assembly::{Frame, checked_frame, pivoted_components, pivoted_frame};

#[test]
fn quarter_turn_about_offset_pivot_rotates_position_and_orientation() {
    let base = Frame {
        translation: [2., 10., 0.],
        ..Frame::default()
    };
    let f = pivoted_frame(
        &base,
        [0., 10., 0.],
        [0., 0., 1.],
        std::f64::consts::FRAC_PI_2,
        1e-6,
    )
    .unwrap();
    assert!((f.translation[0]).abs() < 1e-6);
    assert!((f.translation[1] - 12.).abs() < 1e-6);
    assert!((f.rotation[1][0] - 1.).abs() < 1e-6);
    assert!((f.rotation[0][1] + 1.).abs() < 1e-6);
}
#[test]
fn conversion_and_unit_axis_reject_without_normalization() {
    let base = Frame {
        translation: [2., 0., 0.],
        ..Frame::default()
    };
    assert_eq!(
        pivoted_frame(&base, [1e30, 0., 0.], [0., 0., 1.], 0., 0.).unwrap(),
        base
    );
    assert!(
        pivoted_components(
            [f64::NAN, 0., 0.],
            [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            [0.; 3],
            [0., 0., 1.],
            0.
        )
        .is_err()
    );
    assert!(pivoted_frame(&Frame::default(), [0.; 3], [0., 0., 2.], 0., 1e-6).is_err());
    assert!(
        checked_frame(
            [0.1, 0., 0.],
            [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            0.
        )
        .is_err()
    );
    assert!(
        checked_frame(
            [f64::MIN_POSITIVE, 0., 0.],
            [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            1.
        )
        .is_err()
    );
}
