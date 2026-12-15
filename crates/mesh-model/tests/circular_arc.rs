use mesh_model::authored_path::{circular_arc, sample, validate};

fn arc(sweep: f64, resolution: u32) -> mesh_model::authored_path::Path {
    circular_arc(
        [10., 20., 30.],
        [0., 0., 1.],
        [1., 0., 0.],
        2.,
        sweep,
        resolution,
    )
    .unwrap()
}

#[test]
fn cardinal_stations_and_fractional_endpoint_keep_the_regular_grid() {
    let p = arc(270., 2);
    assert_eq!(p.points.len(), 7);
    assert_eq!(p.points[0], [12., 20., 30.]);
    assert_eq!(p.points[2], [10., 22., 30.]);
    assert_eq!(p.points[4], [8., 20., 30.]);
    assert_eq!(p.points[6], [10., 18., 30.]);
    let partial = arc(110., 2);
    assert_eq!(partial.points.len(), 4);
    assert_eq!(&partial.points[..3], &p.points[..3]);
    let radians = 110_f64.to_radians();
    let end = partial.points.last().unwrap();
    assert!((end[0] - (10. + 2. * radians.cos())).abs() < 1e-13);
    assert!((end[1] - (20. + 2. * radians.sin())).abs() < 1e-13);
    let length = validate(&partial).unwrap();
    assert_eq!(sample(&partial, 0.).unwrap().position, partial.points[0]);
    assert_eq!(sample(&partial, length).unwrap().position, *end);
    assert!(length < 2. * radians);
}

#[test]
fn sweep_sign_and_normal_control_oriented_plane() {
    let positive = circular_arc([1., 2., 3.], [0., 2., 0.], [3., 0., 0.], 4., 90., 2).unwrap();
    let negative = circular_arc([1., 2., 3.], [0., 2., 0.], [3., 0., 0.], 4., -90., 2).unwrap();
    assert_eq!(positive.points[0], [5., 2., 3.]);
    assert_eq!(positive.points[2], [1., 2., -1.]);
    assert_eq!(negative.points[2], [1., 2., 7.]);
    let flipped = circular_arc([1., 2., 3.], [0., -2., 0.], [3., 0., 0.], 4., 90., 2).unwrap();
    assert_eq!(negative.points, flipped.points);
    assert_eq!(validate(&positive).unwrap(), validate(&negative).unwrap());
}

#[test]
fn resolution_bounds_and_open_station_budget_are_enforced() {
    assert_eq!(arc(1., 1).points.len(), 2);
    assert_eq!(arc(359.9, 128).points.len(), 513);
    for count in [0, 129, u32::MAX] {
        assert!(circular_arc([0.; 3], [0., 0., 1.], [1., 0., 0.], 1., 90., count).is_err());
    }
}

#[test]
fn invalid_frames_controls_and_eroded_f64_offsets_reject() {
    for radius in [0., -1., f64::NAN, f64::INFINITY] {
        assert!(circular_arc([0.; 3], [0., 0., 1.], [1., 0., 0.], radius, 90., 2).is_err());
    }
    for sweep in [0., 360., -360., 361., -361., f64::NAN, f64::INFINITY] {
        assert!(circular_arc([0.; 3], [0., 0., 1.], [1., 0., 0.], 1., sweep, 2).is_err());
    }
    for (normal, start) in [
        ([0.; 3], [1., 0., 0.]),
        ([0., 0., 1.], [0.; 3]),
        ([0., 0., 1.], [0., 0., 1.]),
        ([f64::NAN, 0., 1.], [1., 0., 0.]),
        ([0., 0., 1.], [f64::INFINITY, 0., 0.]),
    ] {
        assert!(circular_arc([0.; 3], normal, start, 1., 90., 2).is_err());
    }
    for center in [[f64::INFINITY, 0., 0.], [1e20, 1e20, 0.]] {
        assert!(circular_arc(center, [0., 0., 1.], [1., 0., 0.], 1., 90., 2).is_err());
    }
}

#[test]
fn oblique_frame_uses_direction_even_at_extreme_scales() {
    let tiny = f64::from_bits(1);
    let points = circular_arc(
        [0.; 3],
        [f64::MAX, f64::MAX, 0.],
        [tiny, -tiny, 0.],
        2.,
        -45.,
        2,
    )
    .unwrap()
    .points;
    assert_eq!(points.len(), 2);
    let end = points[1];
    assert!((end[0] - 1.).abs() < 1e-14);
    assert!((end[1] + 1.).abs() < 1e-14);
    assert!((end[2] - 2_f64.sqrt()).abs() < 1e-14);
}

#[test]
fn analytic_traversal_axes_follow_signed_cardinal_and_fractional_sweeps() {
    use mesh_model::authored_path::circular_arc_with_tangents;
    for angle in [
        90.0_f64, -90., 180., -180., 270., -270., 22.5, -22.5, 91.25, -91.25, 359.5, -359.5,
    ] {
        let arc =
            circular_arc_with_tangents([10., 20., 30.], [0., 0., 3.], [5., 0., 0.], 2., angle, 12)
                .unwrap();
        assert_eq!(arc.start_tangent, [0., angle.signum(), 0.]);
        let theta = angle.to_radians();
        let expected = [
            -angle.signum() * theta.sin(),
            angle.signum() * theta.cos(),
            0.,
        ];
        for (actual, expected) in arc.end_tangent.into_iter().zip(expected) {
            assert!(
                (actual - expected).abs() < 2e-15,
                "{angle}: {actual} != {expected}"
            );
        }
        assert!(
            (arc.end_tangent
                .iter()
                .map(|value| value * value)
                .sum::<f64>()
                - 1.)
                .abs()
                < 1e-15
        );
        assert_eq!(
            arc.path,
            circular_arc([10., 20., 30.], [0., 0., 3.], [5., 0., 0.], 2., angle, 12).unwrap()
        );
        // Cardinal endpoint components retain exact zeros rather than trig residuals.
        if angle.abs() == 90. || angle.abs() == 270. {
            assert_eq!(arc.end_tangent[1], 0.);
        }
        if angle.abs() == 180. {
            assert_eq!(arc.end_tangent[0], 0.);
        }
    }
}

#[test]
fn analytic_oblique_axes_share_the_scale_safe_source_basis() {
    use mesh_model::authored_path::circular_arc_with_tangents;
    let u = [1.0 / 2_f64.sqrt(), -1.0 / 2_f64.sqrt(), 0.];
    let v = [1.0 / 6_f64.sqrt(), 1.0 / 6_f64.sqrt(), -2.0 / 6_f64.sqrt()];
    for angle in [90.0_f64, -90., 137.25, -137.25] {
        let arc = circular_arc_with_tangents(
            [0.; 3],
            [f64::MAX; 3],
            [f64::from_bits(1), -f64::from_bits(1), 0.],
            2.,
            angle,
            8,
        )
        .unwrap();
        let theta = angle.to_radians();
        for k in 0..3 {
            let expected = angle.signum() * (-theta.sin() * u[k] + theta.cos() * v[k]);
            assert!((arc.start_tangent[k] - angle.signum() * v[k]).abs() < 2e-15);
            assert!((arc.end_tangent[k] - expected).abs() < 2e-15);
        }
        assert_eq!(
            arc.path,
            circular_arc(
                [0.; 3],
                [f64::MAX; 3],
                [f64::from_bits(1), -f64::from_bits(1), 0.],
                2.,
                angle,
                8
            )
            .unwrap()
        );
    }
}

#[test]
fn analytic_axes_keep_existing_validation_and_default_sample_bits() {
    use mesh_model::authored_path::circular_arc_with_tangents;
    for (normal, start) in [
        ([0.; 3], [1., 0., 0.]),
        ([0., 0., 1.], [0.; 3]),
        ([0., 0., 1.], [0., 0., 1.]),
        ([f64::INFINITY, 0., 0.], [0., 1., 0.]),
    ] {
        assert!(circular_arc_with_tangents([0.; 3], normal, start, 1., 90., 12).is_err());
    }
    for (radius, angle, resolution) in [
        (0., 90., 12),
        (1., 0., 12),
        (1., 360., 12),
        (1., 90., 0),
        (1., 90., 129),
    ] {
        assert!(
            circular_arc_with_tangents(
                [0.; 3],
                [0., 0., 1.],
                [1., 0., 0.],
                radius,
                angle,
                resolution
            )
            .is_err()
        );
    }
    assert!(
        circular_arc_with_tangents([1e20; 3], [0., 0., 1.], [1., 0., 0.], 1., 90., 12).is_err()
    );
    let arc = circular_arc_with_tangents([10., 20., 30.], [0., 0., 1.], [1., 0., 0.], 2., 270., 2)
        .unwrap();
    // Frozen pre-helper regular/cardinal samples; fractional stations retain the same arithmetic.
    let diagonal = 2.0 * (45_f64.to_radians().cos());
    let expected = vec![
        [12., 20., 30.],
        [10. + diagonal, 20. + diagonal, 30.],
        [10., 22., 30.],
        [10. - diagonal, 20. + diagonal, 30.],
        [8., 20., 30.],
        [10. - diagonal, 20. - diagonal, 30.],
        [10., 18., 30.],
    ];
    // Exact cardinal components plus tight independent non-cardinal coordinates.
    for (actual, expected) in arc.path.points.iter().zip(expected) {
        for (actual, expected) in actual.iter().zip(expected) {
            assert!((actual - expected).abs() < 4e-15);
        }
    }
    for angle in [90., 110., -137.25, 270.] {
        let old = circular_arc([10., 20., 30.], [0., 0., 1.], [1., 0., 0.], 2., angle, 12).unwrap();
        let new =
            circular_arc_with_tangents([10., 20., 30.], [0., 0., 1.], [1., 0., 0.], 2., angle, 12)
                .unwrap();
        assert_eq!(
            old.points
                .iter()
                .flatten()
                .map(|value| value.to_bits())
                .collect::<Vec<_>>(),
            new.path
                .points
                .iter()
                .flatten()
                .map(|value| value.to_bits())
                .collect::<Vec<_>>()
        );
    }
}
