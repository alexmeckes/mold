use mesh_model::authored_path::{CircularArcSampler, circular_arc, circular_arc_with_tangents};

#[test]
fn ideal_arc_distance_uses_signed_analytic_plane_and_exact_source_endpoints() {
    let center = [0.125, -0.25, 0.5];
    for sweep in [225_f64, -225., 137.5, -137.5] {
        let sampler =
            CircularArcSampler::new(center, [0., -2., 0.], [3., 0., 0.], 2., sweep, 8).unwrap();
        assert_eq!(
            sampler.points(),
            circular_arc(center, [0., -2., 0.], [3., 0., 0.], 2., sweep, 8)
                .unwrap()
                .points
        );
        assert_eq!(sampler.length(), 2. * sweep.abs().to_radians());
        let endpoints =
            circular_arc_with_tangents(center, [0., -2., 0.], [3., 0., 0.], 2., sweep, 8).unwrap();
        assert_eq!(sampler.sample(0.).unwrap().position, sampler.points()[0]);
        assert_eq!(sampler.sample(0.).unwrap().tangent, endpoints.start_tangent);
        assert_eq!(
            sampler.sample(sampler.length()).unwrap().position,
            *sampler.points().last().unwrap()
        );
        assert_eq!(
            sampler.sample(sampler.length()).unwrap().tangent,
            endpoints.end_tangent
        );
        for distance in [0.123456789123, 1., 2.25] {
            let sample = sampler.sample(distance).unwrap();
            let theta = sweep.signum() * distance / 2.;
            let (sin, cos) = theta.sin_cos();
            let expected = [center[0] + 2. * cos, center[1], center[2] + 2. * sin];
            let tangent = [-sweep.signum() * sin, 0., sweep.signum() * cos];
            for i in 0..3 {
                assert!((sample.position[i] - expected[i]).abs() < 2e-14);
                assert!((sample.tangent[i] - tangent[i]).abs() < 2e-14);
            }
            assert_eq!(sample.distance, distance);
        }
    }
}

#[test]
fn ideal_arc_exact_domain_and_source_guards_reject() {
    let sampler =
        CircularArcSampler::new([0.; 3], [0., 0., 1.], [1., 0., 0.], 2., -90., 8).unwrap();
    for d in [
        -f64::MIN_POSITIVE,
        f64::NAN,
        f64::INFINITY,
        f64::from_bits(sampler.length().to_bits() + 1),
    ] {
        assert!(sampler.sample(d).is_err(), "{d}");
    }
    for (center, normal, radius, sweep, segments) in [
        ([1e20, 1e20, 0.], [0., 0., 1.], 1., 90., 8),
        ([0.; 3], [1., 0., 0.], 1., 90., 8),
        ([0.; 3], [0., 0., 1.], 0., 90., 8),
        ([0.; 3], [0., 0., 1.], 1., 360., 8),
        ([0.; 3], [0., 0., 1.], 1., 90., 129),
    ] {
        assert!(
            CircularArcSampler::new(center, normal, [1., 0., 0.], radius, sweep, segments).is_err()
        );
    }
}

#[test]
fn analytic_ring_axes_use_authored_grid_and_fractional_endpoint_without_distance_inversion() {
    for sweep in [137.5_f64, -137.5] {
        let sampler = CircularArcSampler::new(
            [0.125, -0.25, 0.5],
            [0., -0.6, 0.8],
            [1., 0., 0.],
            2.,
            sweep,
            8,
        )
        .unwrap();
        let points = sampler.points().to_vec();
        let (path, axes) = sampler.into_path_and_tangents().unwrap();
        assert_eq!(path.points, points);
        assert_eq!(axes.len(), 14);
        for (i, axis) in axes.iter().enumerate() {
            let theta = (if i == 13 {
                sweep
            } else {
                sweep.signum() * i as f64 * 11.25
            })
            .to_radians();
            let expected = [
                -sweep.signum() * theta.sin(),
                sweep.signum() * 0.8 * theta.cos(),
                sweep.signum() * 0.6 * theta.cos(),
            ];
            for k in 0..3 {
                assert!((axis[k] - expected[k]).abs() < 1e-14);
            }
        }
    }
}
