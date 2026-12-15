use mesh_model::{authored_path::Path, curve_asset_pattern::*};
fn controls() -> Controls {
    Controls {
        distribution: Distribution::Count(3),
        start_margin: 0.5,
        end_margin: 0.5,
        anchor: [0.2, 0., 0.],
        source_forward: [1., 0., 0.],
        source_up: [0., 0., 1.],
        target_up: [0., 0., 1.],
        orientation: PathOrientation::FixedUp,
        roll: 0.,
    }
}
fn near(a: [f64; 3], b: [f64; 3]) {
    for i in 0..3 {
        assert!((a[i] - b[i]).abs() < 1e-12, "{a:?} != {b:?}");
    }
}
fn transform(s: &Station, p: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| s.translation[i] + (0..3).map(|j| s.rotation[i][j] * p[j]).sum::<f64>())
}
#[test]
fn bent_stations_use_physical_distance_incoming_tangents_and_anchor() {
    let path = Path {
        points: vec![[0., 0., 0.], [2., 0., 0.], [2., 2., 0.]],
    };
    let c = controls();
    let s = stations(&path, &c).unwrap();
    for (s, p) in s.iter().zip([[0.5, 0., 0.], [2., 0., 0.], [2., 1.5, 0.]]) {
        near(s.position, p);
        near(transform(s, c.anchor), p);
    }
    assert_eq!(
        s.iter().map(|s| s.distance).collect::<Vec<_>>(),
        vec![0.5, 2., 3.5]
    );
    near(s[1].tangent, [1., 0., 0.]);
    near(s[2].tangent, [0., 1., 0.]);
    near(s[2].rotation.map(|r| r[0]), [0., 1., 0.]);
    near(s[2].rotation.map(|r| r[2]), [0., 0., 1.]);
    // Independent composition: translating the source by its anchor places its
    // origin on the station; a local +90° Z rotation then maps X toward -X here.
    let base = ([0.2, 0., 0.], [[0., -1., 0.], [1., 0., 0.], [0., 0., 1.]]);
    let (t, r) = compose(&s[2], base);
    near(t, [2., 1.5, 0.]);
    near(r.map(|row| row[0]), [-1., 0., 0.]);
}
#[test]
fn transported_frames_follow_all_segments_and_roll_without_accumulation() {
    let path = Path {
        points: vec![[0., 0., 0.], [2., 0., 0.], [2., 2., 0.], [2., 2., 2.]],
    };
    let mut c = controls();
    c.distribution = Distribution::Count(2);
    c.start_margin = 0.;
    c.end_margin = 0.;
    c.orientation = PathOrientation::Transported;
    c.roll = std::f64::consts::FRAC_PI_2;
    let s = stations(&path, &c).unwrap();
    near(s[1].rotation.map(|r| r[0]), [0., 0., 1.]);
    // Transport X→Y→Z sends initial up Z→Z→-Y; roll then sends it -X.
    near(s[1].rotation.map(|r| r[2]), [-1., 0., 0.]);
    assert_eq!(s, stations(&path, &c).unwrap());
    assert!(
        stations(
            &path,
            &Controls {
                orientation: PathOrientation::FixedUp,
                ..c.clone()
            }
        )
        .is_err()
    );
}
#[test]
fn distributions_bounds_and_invalid_domains_reject_before_expansion() {
    let path = Path {
        points: vec![[0., 0., 0.], [4., 0., 0.]],
    };
    let c = controls();
    let s = stations(
        &path,
        &Controls {
            distribution: Distribution::Spacing(0.75),
            ..c.clone()
        },
    )
    .unwrap();
    assert_eq!(
        s.iter().map(|s| s.distance).collect::<Vec<_>>(),
        vec![0.5, 1.25, 2., 2.75, 3.5]
    );
    assert!(
        stations(
            &path,
            &Controls {
                distribution: Distribution::Count(0),
                ..c.clone()
            }
        )
        .unwrap()
        .is_empty()
    );
    for bad in [
        Controls {
            distribution: Distribution::Count(1025),
            ..c.clone()
        },
        Controls {
            distribution: Distribution::Spacing(0.),
            ..c.clone()
        },
        Controls {
            distribution: Distribution::Spacing(1e-6),
            ..c.clone()
        },
        Controls {
            start_margin: 4.,
            ..c.clone()
        },
        Controls {
            target_up: [1., 0., 0.],
            ..c.clone()
        },
        Controls {
            source_up: [1., 0., 0.],
            ..c.clone()
        },
    ] {
        assert!(stations(&path, &bad).is_err());
    }
    let too_many = Path {
        points: (0..258).map(|i| [i as f64, 0., 0.]).collect(),
    };
    assert!(stations(&too_many, &c).is_err());
    let closed = Path {
        points: vec![[0., 0., 0.], [1., 0., 0.], [0., 0., 0.]],
    };
    assert!(stations(&closed, &c).is_err());
}
