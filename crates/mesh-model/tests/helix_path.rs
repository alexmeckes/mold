use mesh_model::authored_path::{helix, helix_at_origin, sample, validate};

#[test]
fn translated_helix_preserves_local_offsets_or_rejects_precision_loss() {
    let p = helix_at_origin(2., 3., 0.25, 8, false, [10., 20., 30.]).unwrap();
    assert_eq!(p.points[0], [12., 20., 30.]);
    assert_eq!(p.points[2], [10., 22., 30.75]);
    assert!(helix_at_origin(1., 1., 1., 8, false, [f64::INFINITY, 0., 0.]).is_err());
    assert!(helix_at_origin(1., 1., 1., 8, false, [1e20, 0., 0.]).is_err());
    // A large radial chord cannot hide loss of the independent pitch component.
    assert!(helix_at_origin(1e6, 1e-6, 1., 8, false, [0., 0., 1e12]).is_err());
}

#[test]
fn fractional_turns_keep_regular_stations_and_exact_cardinal_endpoint() {
    let p = helix(2., 3., 1.25, 8, false).unwrap();
    assert_eq!(p.points.len(), 11);
    assert_eq!(p.points[0], [2., 0., 0.]);
    assert_eq!(p.points[2], [0., 2., 0.75]);
    assert_eq!(p.points[4], [-2., 0., 1.5]);
    assert_eq!(p.points[6], [0., -2., 2.25]);
    assert_eq!(p.points[8], [2., 0., 3.]);
    assert_eq!(p.points[10], [0., 2., 3.75]);
    let length = validate(&p).unwrap();
    assert_eq!(sample(&p, 0.).unwrap().position, p.points[0]);
    assert_eq!(sample(&p, length).unwrap().position, p.points[10]);
    assert!(length < 1.25 * ((std::f64::consts::TAU * 2.).hypot(3.)));
}

#[test]
fn partial_final_interval_preserves_authored_height_and_handedness() {
    let turns = 1.1000000000000003;
    let right = helix(2., 3., turns, 8, false).unwrap();
    let left = helix(2., 3., turns, 8, true).unwrap();
    assert_eq!(right.points.len(), 10);
    assert_eq!(right.points[8], [2., 0., 3.]);
    assert_eq!(
        right.points.last().unwrap()[2].to_bits(),
        (3. * turns).to_bits()
    );
    for (r, l) in right.points.iter().zip(&left.points) {
        assert_eq!(r[0], l[0]);
        assert_eq!(r[1], -l[1]);
        assert_eq!(r[2], l[2]);
    }
    assert_eq!(validate(&right).unwrap(), validate(&left).unwrap());
}

#[test]
fn station_budget_and_resolution_limits_are_checked_without_downsampling() {
    assert_eq!(helix(1., 1., 1., 512, false).unwrap().points.len(), 513);
    assert_eq!(helix(1., 1., 128., 4, false).unwrap().points.len(), 513);
    for (turns, resolution) in [(1., 3), (1., 513), (128.0001, 4), (1.0001, 512)] {
        assert!(helix(1., 1., turns, resolution, false).is_err());
    }
}

#[test]
fn invalid_and_collapsed_controls_reject() {
    for radius in [0., -1., f64::NAN, f64::INFINITY] {
        assert!(helix(radius, 1., 1., 8, false).is_err());
    }
    for pitch in [0., -1., f64::NAN, f64::INFINITY] {
        assert!(helix(1., pitch, 1., 8, false).is_err());
    }
    for turns in [0., -1., f64::NAN, f64::INFINITY] {
        assert!(helix(1., 1., turns, 8, false).is_err());
    }
    assert!(helix(1e-20, 1e-20, 1., 8, false).is_err());
    assert!(helix(f64::MAX, f64::MAX, 2., 8, false).is_err());
}

#[test]
fn helix_uses_each_represented_grid_station_once() {
    let path = helix(1., 1., 0.14, 100, false).unwrap();
    assert_eq!(path.points.len(), 15);
    assert_eq!(path.points.last().unwrap()[2], 0.14);
    let coil = helix(1., 1., 2., 15, false).unwrap();
    for i in 0..=15 {
        assert_eq!(coil.points[i][..2], coil.points[i + 15][..2]);
    }
    // A steep pitch cannot hide erosion of the transverse radius at a large Y.
    assert!(helix_at_origin(10., 1e14, 1., 8, false, [0., 1e16, 0.]).is_err());
}
