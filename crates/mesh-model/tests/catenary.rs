//! Expected curves use prechosen a,u0,u1; no inverse solve generates expectations.
use mesh_model::{authored_path::Path, catenary};

type Point = [f64; 3];
fn distance(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2])
}
fn lower(path: &Path) -> Path {
    Path {
        points: path
            .points
            .iter()
            .map(|point| point.map(|v| f64::from(v as f32)))
            .collect(),
    }
}
fn chords(path: &Path) -> f64 {
    path.points
        .windows(2)
        .map(|pair| distance(pair[0], pair[1]))
        .sum()
}
struct Known {
    a: f64,
    u0: f64,
    u1: f64,
    start: Point,
    horizontal: Point,
    up: Point,
}
impl Known {
    fn point(&self, t: f64) -> Point {
        let u = self.u0 + (self.u1 - self.u0) * t;
        let x = self.a * (u - self.u0);
        // Cancellation-safe *forward* closed form from the prechosen curve.
        let y = 2. * self.a * ((u + self.u0) / 2.).sinh() * ((u - self.u0) / 2.).sinh();
        std::array::from_fn(|i| self.start[i] + self.horizontal[i] * x + self.up[i] * y)
    }
    fn length(&self) -> f64 {
        2. * self.a * ((self.u1 + self.u0) / 2.).cosh() * ((self.u1 - self.u0) / 2.).sinh()
    }
    fn gravity(&self) -> Point {
        self.up.map(|v| -v)
    }
    fn sample(&self, n: u32, bound: f64) -> Path {
        catenary::path(
            self.start,
            self.point(1.),
            self.gravity(),
            self.length(),
            n,
            bound,
        )
        .unwrap()
    }
}
fn equal() -> Known {
    Known {
        a: 1.,
        u0: -1.,
        u1: 1.,
        start: [0.; 3],
        horizontal: [1., 0., 0.],
        up: [0., 0., 1.],
    }
}
#[test]
fn equal_unequal_and_oblique_anchors_match_independent_forward_curves() {
    let cases = [
        equal(),
        Known {
            u0: -0.5,
            u1: 1.5,
            ..equal()
        },
        Known {
            a: 0.8,
            u0: -0.8,
            u1: 1.2,
            start: [1.25, -2.5, 0.75],
            horizontal: [3. / 13_f64.sqrt(), 2. / 13_f64.sqrt(), 0.],
            up: [-2. / 7., 3. / 7., 6. / 7.],
        },
    ];
    for known in cases {
        let authored = known.sample(48, 0.001);
        assert_eq!(authored.points[0], known.start);
        assert_eq!(*authored.points.last().unwrap(), known.point(1.));
        for (index, point) in authored.points.iter().enumerate() {
            assert!(distance(*point, known.point(index as f64 / 48.)) < 2e-13);
        }
        let represented = lower(&authored);
        catenary::validate_ordinary(
            &authored,
            &represented,
            known.start,
            known.point(1.),
            known.gravity(),
            known.length(),
            0.001,
        )
        .unwrap();
        assert!(known.length() - chords(&authored) > 0.);
        assert!(known.length() - chords(&authored) < 0.001);
    }
}
#[test]
fn nearly_taut_resolved_sag_survives_but_ill_conditioned_controls_reject() {
    let known = Known {
        a: 1000.,
        u0: -0.001,
        u1: 0.001,
        ..equal()
    };
    let authored = known.sample(48, 1e-8);
    // Independent Decimal70 golden sag, a=1000 and u in [-.001,.001].
    assert!((authored.points[24][2] + 0.0005000000416666681).abs() < 3e-12);
    catenary::validate_ordinary(
        &authored,
        &lower(&authored),
        known.start,
        known.point(1.),
        known.gravity(),
        known.length(),
        1e-8,
    )
    .unwrap();
    assert!(
        catenary::path(
            [0.; 3],
            [2., 0., 0.],
            [0., 0., -1.],
            2.0000000000000036,
            48,
            1e-8
        )
        .is_err()
    );
    assert!(catenary::path([0.; 3], [2., 0., 0.], [0., 0., -1.], 2., 48, 1e-8).is_err());
}
#[test]
fn chord_deficit_is_a_forward_sampled_bound_not_an_alias_for_analytic_length() {
    let known = equal();
    let mut previous = f64::INFINITY;
    for n in [12, 24, 48, 63, 512] {
        let authored = known.sample(n, 0.01);
        let deficit = known.length() - chords(&authored);
        assert!(deficit > 0. && deficit < previous);
        previous = deficit;
    }
    // Decimal70 independent 49-station ideal deficit; production is ordinary f64.
    let authored = known.sample(48, 0.001);
    assert!((known.length() - chords(&authored) - 0.00012526291188838443).abs() < 2e-14);
    assert!(
        catenary::path(
            known.start,
            known.point(1.),
            known.gravity(),
            known.length(),
            48,
            0.0001
        )
        .is_err()
    );
    for invalid in [0., -1., f64::NAN, f64::INFINITY] {
        assert!(
            catenary::path(
                known.start,
                known.point(1.),
                known.gravity(),
                known.length(),
                48,
                invalid
            )
            .is_err()
        );
    }
}
#[test]
fn ordinary_checks_reject_flattened_eroded_and_unresolved_placement() {
    let known = equal();
    let authored = known.sample(48, 0.001);
    let check = |candidate: &Path| {
        catenary::validate_ordinary(
            &authored,
            candidate,
            known.start,
            known.point(1.),
            known.gravity(),
            known.length(),
            0.001,
        )
    };
    for scale in [0., 0.5] {
        let mut eroded = lower(&authored);
        for point in &mut eroded.points {
            point[2] *= scale;
        }
        assert!(check(&eroded).is_err());
    }
    let shifted = Known {
        start: [1e4; 3],
        ..equal()
    };
    let source = shifted.sample(48, 0.001);
    assert!(
        catenary::validate_ordinary(
            &source,
            &lower(&source),
            shifted.start,
            shifted.point(1.),
            shifted.gravity(),
            shifted.length(),
            0.001
        )
        .is_err()
    );
    assert!(
        catenary::path(
            [1e16; 3],
            [1e16 + 2., 1e16, 1e16],
            [0., 0., -1.],
            known.length(),
            48,
            0.001
        )
        .is_err()
    );
    // A small represented shortening fits ordinary position/chord precision but
    // must still satisfy the caller's independently authored deficit bound.
    let shortened = Path {
        points: authored
            .points
            .iter()
            .map(|point| point.map(|v| f64::from((v * (1. - 1e-7)) as f32)))
            .collect(),
    };
    let source_deficit = known.length() - chords(&authored);
    assert!(
        catenary::validate_ordinary(
            &authored,
            &shortened,
            known.start,
            known.point(1.),
            known.gravity(),
            known.length(),
            source_deficit + 1e-8
        )
        .is_err()
    );
}
#[test]
fn bounds_degenerate_frames_and_nonfinite_data_reject_without_fallback() {
    let known = equal();
    for n in [0, 1, 513, u32::MAX] {
        assert!(
            catenary::path(
                known.start,
                known.point(1.),
                known.gravity(),
                known.length(),
                n,
                0.01
            )
            .is_err()
        );
    }
    for length in [1.9, 2., 4.1, f64::NAN, f64::INFINITY] {
        assert!(catenary::path([0.; 3], [2., 0., 0.], [0., 0., -1.], length, 48, 0.01).is_err());
    }
    for gravity in [[0.; 3], [0., 0., f64::INFINITY], [f64::NAN, 0., 1.]] {
        assert!(
            catenary::path(
                known.start,
                known.point(1.),
                gravity,
                known.length(),
                48,
                0.01
            )
            .is_err()
        );
    }
    assert!(catenary::path([0.; 3], [0., 0., 1.], [0., 0., -1.], 1.2, 48, 0.01).is_err());
    assert!(catenary::path([0.; 3], [0.; 3], [0., 0., -1.], 1.2, 48, 0.01).is_err());
    assert!(catenary::path([0.; 3], [0.01, 0., 1.], [0., 0., -1.], 1.2, 48, 0.01).is_err());
    assert!(
        catenary::path(
            [f64::INFINITY, 0., 0.],
            [2., 0., 0.],
            [0., 0., -1.],
            2.4,
            48,
            0.01
        )
        .is_err()
    );
}
#[test]
fn gravity_scale_does_not_change_the_authored_path() {
    let known = equal();
    let expected = known.sample(48, 0.001);
    for magnitude in [f64::from_bits(1), f64::MAX] {
        assert_eq!(
            catenary::path(
                known.start,
                known.point(1.),
                [0., 0., -magnitude],
                known.length(),
                48,
                0.001
            )
            .unwrap(),
            expected
        );
    }
}

#[test]
fn tilted_unequal_anchor_sag_checks_reject_real_flattening_and_cross_plane_motion() {
    let known = Known {
        a: 0.8,
        u0: -0.8,
        u1: 1.2,
        start: [1.25, -2.5, 0.75],
        horizontal: [3. / 13_f64.sqrt(), 2. / 13_f64.sqrt(), 0.],
        up: [-2. / 7., 3. / 7., 6. / 7.],
    };
    let authored = known.sample(48, 0.001);
    let check = |candidate: &Path| {
        catenary::validate_ordinary(
            &authored,
            candidate,
            known.start,
            known.point(1.),
            known.gravity(),
            known.length(),
            0.001,
        )
    };
    check(&lower(&authored)).unwrap();
    let end = known.point(1.);
    for retained in [0., 0.5] {
        let flattened = Path {
            points: authored
                .points
                .iter()
                .enumerate()
                .map(|(index, point)| {
                    let t = index as f64 / 48.;
                    std::array::from_fn(|i| {
                        let baseline = known.start[i] + (end[i] - known.start[i]) * t;
                        f64::from((baseline + retained * (point[i] - baseline)) as f32)
                    })
                })
                .collect(),
        };
        assert!(check(&flattened).is_err());
    }
    // Small cross-plane motion can fit the absolute position guard but cannot
    // be hidden by removing along-span rounding from the sag check.
    let mut warped = lower(&authored);
    let normal = [
        known.horizontal[1] * known.up[2] - known.horizontal[2] * known.up[1],
        known.horizontal[2] * known.up[0] - known.horizontal[0] * known.up[2],
        known.horizontal[0] * known.up[1] - known.horizontal[1] * known.up[0],
    ];
    for (coordinate, normal) in warped.points[24].iter_mut().zip(normal) {
        *coordinate += normal * 2e-6;
    }
    assert!(check(&warped).is_err());
}
