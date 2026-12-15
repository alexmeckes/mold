use mesh_model::clothoid;
fn reference(t: f64, length: f64, k0: f64, k1: f64) -> [f64; 2] {
    let a = k0 * length;
    let d = (k1 - k0) * length;
    let mut previous = [0.; 2];
    let mut c = [1., 0.];
    let mut power = t;
    let mut sum = [0.; 2];
    for n in 0..128 {
        for k in 0..2 {
            sum[k] += c[k] * power / (n + 1) as f64;
        }
        let next = [
            (-a * c[1] - d * previous[1]) / (n + 1) as f64,
            (a * c[0] + d * previous[0]) / (n + 1) as f64,
        ];
        previous = c;
        c = next;
        power *= t;
    }
    sum.map(|v| v * length)
}
#[test]
fn clothoid_sampler_ideal_arbitrary_and_uniform_distances_signed_curvature() {
    for (length, k0, k1) in [(2., 0., 1. / 3.), (2.3, 0., 1. / 3.5), (2., -0.35, 0.28)] {
        let sampler =
            clothoid::Sampler::new([0.; 3], [1., 0., 0.], [0., 0., 1.], length, k0, k1, 48)
                .unwrap();
        assert_eq!(sampler.length(), length);
        assert_eq!(sampler.plane_normal(), [0., 0., 1.]);
        let distances = [0., 1e-6, 0.123, 0.77, 1.2, length - 1e-6, length];
        let samples = sampler.evaluate_many(&distances).unwrap();
        for (s, distance) in samples.iter().zip(distances) {
            let t = distance / length;
            let p = reference(t, length, k0, k1);
            assert_eq!(s.distance, distance);
            assert!((s.position[0] - p[0]).hypot(s.position[1] - p[1]) < 1e-11 * length);
            let angle = t * (k0 * length + 0.5 * (k1 - k0) * length * t);
            assert!((s.tangent[0] - angle.cos()).abs() < 2e-15);
            assert!((s.tangent[1] - angle.sin()).abs() < 2e-15);
        }
        let uniform = (0..=48)
            .map(|i| {
                if i == 48 {
                    length
                } else {
                    length * (i as f64 / 48.)
                }
            })
            .collect::<Vec<_>>();
        let original =
            clothoid::path([0.; 3], [1., 0., 0.], [0., 0., 1.], length, k0, k1, 48).unwrap();
        let exact = sampler.evaluate_many(&uniform).unwrap();
        for (s, p) in exact.iter().zip(original.points) {
            assert_eq!(s.position, p);
        }
    }
}
#[test]
fn clothoid_sampler_empty_duplicates_limits_and_precision() {
    let sampler =
        clothoid::Sampler::new([0.; 3], [1., 0., 0.], [0., 0., 1.], 2., 0., 0.3, 48).unwrap();
    assert!(sampler.evaluate_many(&[]).unwrap().is_empty());
    let one = sampler.evaluate_many(&[0.5]).unwrap();
    let repeated = sampler.evaluate_many(&[0.5, 0.5]).unwrap();
    assert_eq!(repeated[0], one[0]);
    assert_eq!(repeated[0], repeated[1]);
    for distances in [
        vec![-1.],
        vec![2.0001],
        vec![1., 0.],
        vec![f64::NAN],
        vec![f64::INFINITY],
        vec![0.; 1025],
    ] {
        assert!(sampler.evaluate_many(&distances).is_err());
    }
    let many = (0..1024).map(|i| 2. * i as f64 / 1023.).collect::<Vec<_>>();
    assert_eq!(sampler.evaluate_many(&many).unwrap().len(), 1024);
    assert!(clothoid::Sampler::new([0.; 3], [0.; 3], [0., 0., 1.], 2., 0., 0.3, 48).is_err());
    assert!(
        clothoid::Sampler::new([0., 1e8, 0.], [1., 0., 0.], [0., 0., 1.], 2., 0., 1e-8, 48)
            .is_err()
    );
    let translated =
        clothoid::Sampler::new([1e6, 0., 0.], [1., 0., 0.], [0., 0., 1.], 2., 0., 0., 4).unwrap();
    assert!(translated.evaluate_many(&[0.5, 0.5 + 1e-12]).is_err());
}
#[test]
fn clothoid_sampler_straight_circle_frame_and_exact_endpoints() {
    let start = [1., 2., 3.];
    let straight =
        clothoid::Sampler::new(start, [0., 1., 0.], [1., 0., 0.], 2., 0., 0., 4).unwrap();
    let samples = straight.evaluate_many(&[0., 0.25, 2.]).unwrap();
    assert_eq!(samples[0].position, start);
    assert_eq!(samples[1].position, [1., 2.25, 3.]);
    assert_eq!(samples[2].position, [1., 4., 3.]);
    assert_eq!(straight.plane_normal(), [1., 0., 0.]);
    for sign in [-1., 1.] {
        let circle =
            clothoid::Sampler::new([0.; 3], [1., 0., 0.], [0., 0., 1.], 1., sign, sign, 16)
                .unwrap();
        for station in circle.evaluate_many(&[0., 0.137, 0.5, 1.]).unwrap() {
            assert!((station.position[0] - station.distance.sin()).abs() < 2e-15);
            assert!((station.position[1] - sign * (1. - station.distance.cos())).abs() < 2e-15);
        }
    }
}

#[test]
fn clothoid_sampler_preserves_frozen_uniform_wire_and_analytic_axes() {
    let golden: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/clothoid_uniform_golden.json")).unwrap();
    fn vector(v: &serde_json::Value) -> [f64; 3] {
        std::array::from_fn(|i| v[i].as_f64().unwrap())
    }
    for case in golden["cases"].as_array().unwrap() {
        let start = vector(&case["start"]);
        let direction = vector(&case["direction"]);
        let normal = vector(&case["normal"]);
        let length = case["length"].as_f64().unwrap();
        let k0 = case["k0"].as_f64().unwrap();
        let k1 = case["k1"].as_f64().unwrap();
        let segments = case["segments"].as_u64().unwrap() as u32;
        let source = clothoid::path(start, direction, normal, length, k0, k1, segments).unwrap();
        let sampler =
            clothoid::Sampler::new(start, direction, normal, length, k0, k1, segments).unwrap();
        let distances = (0..=segments)
            .map(|i| {
                if i == segments {
                    length
                } else {
                    length * (f64::from(i) / f64::from(segments))
                }
            })
            .collect::<Vec<_>>();
        let sampled = sampler.evaluate_many(&distances).unwrap();
        let axes =
            clothoid::station_tangents(start, direction, normal, length, k0, k1, segments).unwrap();
        for (i, expected) in case["points"].as_array().unwrap().iter().enumerate() {
            assert_eq!(
                source.points[i].map(f64::to_bits),
                vector(expected).map(f64::to_bits),
                "{} station {}",
                case["name"],
                i
            );
            assert_eq!(
                sampled[i].position.map(f64::to_bits),
                source.points[i].map(f64::to_bits)
            );
            assert_eq!(
                sampled[i].tangent.map(f64::to_bits),
                axes[i].map(f64::to_bits)
            );
        }
    }
}
