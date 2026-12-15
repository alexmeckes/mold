use mesh_model::clothoid;
#[test]
fn clothoid_sampler_exposes_original_f64_points_without_changing_sample_law() {
    let start = [0.123456789, -0.25, 0.];
    let path = clothoid::path(start, [1., 0., 0.], [0., 0., 1.], 2., -0.2, 0.3, 32).unwrap();
    let sampler =
        clothoid::Sampler::new(start, [1., 0., 0.], [0., 0., 1.], 2., -0.2, 0.3, 32).unwrap();
    assert_eq!(sampler.points(), path.points.as_slice());
    assert_eq!(sampler.points()[0], start);
    assert_ne!(sampler.points()[0][0], f64::from(start[0] as f32));
    let endpoint = sampler.evaluate_many(&[2.]).unwrap();
    assert_eq!(endpoint[0].position, *sampler.points().last().unwrap());
    assert!((endpoint[0].tangent[0] - 0.1f64.cos()).abs() < 1e-15);
    assert!((endpoint[0].tangent[1] - 0.1f64.sin()).abs() < 1e-15);
}
