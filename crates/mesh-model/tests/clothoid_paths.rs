use mesh_model::{
    authored_path::{self, Path},
    clothoid,
};

fn ordinary(path: &Path) -> Path {
    Path {
        points: path
            .points
            .iter()
            .map(|p| p.map(|x| f64::from(x as f32)))
            .collect(),
    }
}
fn reference(t: f64, length: f64, k0: f64, k1: f64) -> [f64; 2] {
    // Independent integrated complex power-series recurrence, not Simpson.
    // f'=i*(a+delta*t)*f, so(n+1)c[n+1]=i*a*c[n]+i*delta*c[n-1].
    let a = k0 * length;
    let delta = (k1 - k0) * length;
    let mut previous = [0.; 2];
    let mut coefficient = [1., 0.];
    let mut power = t;
    let mut sum = [0.; 2];
    for n in 0..128 {
        for k in 0..2 {
            sum[k] += coefficient[k] * power / (n + 1) as f64;
        }
        let next = [
            (-a * coefficient[1] - delta * previous[1]) / (n + 1) as f64,
            (a * coefficient[0] + delta * previous[0]) / (n + 1) as f64,
        ];
        previous = coefficient;
        coefficient = next;
        power *= t;
    }
    sum.map(|v| length * v)
}

#[test]
fn clothoid_straight_uniform_stations_and_rotated_ordinary_translation() {
    let straight = clothoid::path([0.; 3], [1., 0., 0.], [0., 0., 1.], 2., 0., 0., 4).unwrap();
    assert_eq!(
        straight.points,
        vec![
            [0., 0., 0.],
            [0.5, 0., 0.],
            [1., 0., 0.],
            [1.5, 0., 0.],
            [2., 0., 0.]
        ]
    );
    let start = [0.125, 0.25, 0.5];
    let direction = [1., 2., 3.];
    let normal = [2., -1., 0.];
    let path = clothoid::path(start, direction, normal, 2., 0., 0., 48).unwrap();
    clothoid::validate_ordinary(
        &path,
        &ordinary(&path),
        start,
        direction,
        normal,
        2.,
        0.,
        0.,
    )
    .unwrap();
    assert_eq!(path.points[0], start);
    assert!(authored_path::validate(&path).unwrap() > 1.999999999);
}

#[test]
fn clothoid_constant_circle_sign_orientation_and_full_turn_rejection() {
    let length = std::f64::consts::FRAC_PI_2;
    for sign in [-1., 1.] {
        let path =
            clothoid::path([0.; 3], [1., 0., 0.], [0., 0., 1.], length, sign, sign, 16).unwrap();
        for (i, p) in path.points.iter().enumerate() {
            let s = length * i as f64 / 16.;
            assert!((p[0] - s.sin()).abs() < 2e-15);
            assert!((p[1] - sign * (1. - s.cos())).abs() < 2e-15);
            assert_eq!(p[2], 0.);
        }
    }
    let p = clothoid::path([0.; 3], [1., 0., 0.], [0., 1., 0.], 2., 0., 0.3, 48).unwrap();
    let q = clothoid::path([0.; 3], [1., 0., 0.], [0., 0., 1.], 2., 0., 0.3, 48).unwrap();
    for (a, b) in p.points.iter().zip(q.points) {
        assert_eq!(a[0], b[0]);
        assert_eq!(a[1], 0.);
        assert!((a[2] + b[1]).abs() < 1e-14);
    }
    for power in [-20, 0, 20, 200] {
        let radius = 2.0f64.powi(power);
        let length = std::f64::consts::TAU * radius;
        for sign in [-1., 1.] {
            assert!(
                clothoid::path(
                    [0.; 3],
                    [1., 0., 0.],
                    [0., 0., 1.],
                    length,
                    sign / radius,
                    sign / radius,
                    64
                )
                .unwrap_err()
                .to_string()
                .contains("closed")
            );
        }
    }
}

#[test]
fn clothoid_varying_signed_curvature_matches_independent_series_and_reverses() {
    for (length, k0, k1) in [
        (2., 0., 1. / 3.),
        (2.3, 0., 1. / 3.5),
        (2., -0.35, 0.28),
        (2., 0.3, -0.2),
    ] {
        let path = clothoid::path([0.; 3], [1., 0., 0.], [0., 0., 1.], length, k0, k1, 48).unwrap();
        assert_eq!(path.points.len(), 49);
        for (i, p) in path.points.iter().enumerate() {
            let expected = reference(i as f64 / 48., length, k0, k1);
            assert!(
                (p[0] - expected[0]).hypot(p[1] - expected[1]) < 8e-12 * length,
                "{length},{k0},{k1} station{i}: {p:?} vs{expected:?}"
            );
        }
        clothoid::validate_ordinary(
            &path,
            &ordinary(&path),
            [0.; 3],
            [1., 0., 0.],
            [0., 0., 1.],
            length,
            k0,
            k1,
        )
        .unwrap();
        let mirrored =
            clothoid::path([0.; 3], [1., 0., 0.], [0., 0., -1.], length, k0, k1, 48).unwrap();
        for (a, b) in path.points.iter().zip(mirrored.points) {
            assert!((a[0] - b[0]).abs() < 1e-13);
            assert!((a[1] + b[1]).abs() < 1e-13);
        }
    }
}

#[test]
fn clothoid_bounds_directions_and_precision_adversaries_reject() {
    for (length, k0, k1, segments) in [
        (0., 0., 0., 48),
        (-1., 0., 0., 48),
        (f64::INFINITY, 0., 0., 48),
        (2., f64::NAN, 0., 48),
        (2., 0., 4., 48),
        (2., 0., 1., 2),
        (2., 0., 0., 1),
        (2., 0., 0., 513),
    ] {
        assert!(
            clothoid::path(
                [0.; 3],
                [1., 0., 0.],
                [0., 0., 1.],
                length,
                k0,
                k1,
                segments
            )
            .is_err()
        );
    }
    for (direction, normal) in [
        ([0.; 3], [0., 0., 1.]),
        ([1., 0., 0.], [0.; 3]),
        ([1., 0., 0.], [1., 0., 1.]),
        ([f64::NAN, 0., 0.], [0., 0., 1.]),
    ] {
        assert!(clothoid::path([0.; 3], direction, normal, 2., 0., 0.3, 48).is_err());
    }
    // Scale-safe normalization accepts finite huge/subnormal direction scales.
    clothoid::path(
        [0.; 3],
        [f64::from_bits(1), 0., 0.],
        [0., 0., f64::MAX],
        2.,
        0.,
        0.3,
        48,
    )
    .unwrap();
    assert!(clothoid::path([0., 1e8, 0.], [1., 0., 0.], [0., 0., 1.], 2., 0., 1e-8, 48).is_err());
    let start = [1e8, 0., 0.];
    let path = clothoid::path(start, [1., 0., 0.], [0., 0., 1.], 2., 0., 0., 4).unwrap();
    assert!(
        clothoid::validate_ordinary(
            &path,
            &ordinary(&path),
            start,
            [1., 0., 0.],
            [0., 0., 1.],
            2.,
            0.,
            0.
        )
        .is_err()
    );
    // Near-straight curvature is retained rather than erased by1-cos(angle).
    let path = clothoid::path([0.; 3], [1., 0., 0.], [0., 0., 1.], 2., 1e-9, 1e-9, 48).unwrap();
    assert!((path.points.last().unwrap()[1] - 2e-9).abs() < 1e-23);
    let flat = Path {
        points: path.points.iter().map(|p| [p[0], 0., p[2]]).collect(),
    };
    assert!(
        clothoid::validate_ordinary(
            &path,
            &flat,
            [0.; 3],
            [1., 0., 0.],
            [0., 0., 1.],
            2.,
            1e-9,
            1e-9
        )
        .is_err()
    );
    clothoid::validate_ordinary(
        &path,
        &ordinary(&path),
        [0.; 3],
        [1., 0., 0.],
        [0., 0., 1.],
        2.,
        1e-9,
        1e-9,
    )
    .unwrap();
}

#[test]
fn clothoid_analytic_station_tangents_follow_all_physical_stations_and_scope_basis() {
    for (length, k0, k1) in [(2., 0., 1. / 3.), (2.3, 0., 1. / 3.5), (2., -0.35, 0.28)] {
        let axes =
            clothoid::station_tangents([0.; 3], [1., 0., 0.], [0., 0., 1.], length, k0, k1, 48)
                .unwrap();
        assert_eq!(axes.len(), 49);
        for (i, axis) in axes.iter().enumerate() {
            let s = length * i as f64 / 48.;
            let angle = k0 * s + 0.5 * (k1 - k0) * s * s / length;
            assert!((axis[0] - angle.cos()).abs() < 2e-15);
            assert!((axis[1] - angle.sin()).abs() < 2e-15);
            assert_eq!(axis[2], 0.);
            assert!((axis[0].hypot(axis[1]) - 1.).abs() < 4e-16);
        }
    }
    let axes =
        clothoid::station_tangents([1., 2., 3.], [0., 1., 0.], [1., 0., 0.], 2., 0., 0.3, 48)
            .unwrap();
    for (i, a) in axes.iter().enumerate() {
        let angle = 0.3 * (i as f64 / 48.).powi(2);
        assert_eq!(a[0], 0.);
        assert!((a[1] - angle.cos()).abs() < 2e-15);
        assert!((a[2] - angle.sin()).abs() < 2e-15);
    }
    assert!(
        clothoid::station_tangents([0.; 3], [1., 0., 0.], [1., 0., 1.], 2., 0., 0.3, 48).is_err()
    );
}
