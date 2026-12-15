use mesh_model::{closed_asset_pattern::*, curve_asset_pattern::PathOrientation};
fn square() -> Vec<[f64; 3]> {
    vec![[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.]]
}
fn controls() -> Controls {
    Controls {
        distribution: Distribution::Count(4),
        offset: 0.,
        anchor: [0.; 3],
        source_forward: [1., 0., 0.],
        source_up: [0., 0., 1.],
        target_up: [0., 0., 1.],
        orientation: PathOrientation::FixedUp,
        roll: 0.,
        seam: ClosedPathSeam::Distribute,
    }
}
fn near(a: [f64; 3], b: [f64; 3]) {
    for i in 0..3 {
        assert!((a[i] - b[i]).abs() < 1e-12, "{a:?}!={b:?}");
    }
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.into_iter().zip(b).map(|(x, y)| x * y).sum()
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn unit(a: [f64; 3]) -> [f64; 3] {
    let n = dot(a, a).sqrt();
    a.map(|x| x / n)
}
// Independent axis/angle Rodrigues oracle, rather than the helper's minimal
// rotation formula. Used across the closing tangent corner as well.
fn carry(u: [f64; 3], from: [f64; 3], to: [f64; 3]) -> [f64; 3] {
    let axis = cross(from, to);
    let s = dot(axis, axis).sqrt();
    if s < 1e-14 {
        return u;
    }
    let axis = axis.map(|x| x / s);
    let angle = s.atan2(dot(from, to));
    let (s, c) = angle.sin_cos();
    let v = cross(axis, u);
    std::array::from_fn(|i| c * u[i] + s * v[i] + (1. - c) * dot(axis, u) * axis[i])
}
#[test]
fn physical_count_offsets_and_incoming_seam_never_duplicate_endpoint() {
    let p = square();
    let mut c = controls();
    c.offset = 0.25;
    let r = inspect(&p, &c).unwrap();
    assert_eq!(r.length, 4.);
    assert_eq!(r.wrapped_offset, 0.25);
    assert_eq!(r.spacing, Some(1.));
    assert_eq!(r.cyclic_gaps, vec![1.; 4]);
    for (s, point) in r.stations.iter().zip([
        [0.25, 0., 0.],
        [1., 0.25, 0.],
        [0.75, 1., 0.],
        [0., 0.75, 0.],
    ]) {
        near(s.position, point);
        near(s.rotation.map(|r| r[0]), s.tangent);
        near(s.rotation.map(|r| r[2]), [0., 0., 1.]);
    }
    c.offset = -8.25;
    let r = inspect(&p, &c).unwrap();
    assert_eq!(r.authored_offset, -8.25);
    assert_eq!(r.wrapped_offset, 3.75);
    near(r.stations[0].position, [0., 0.25, 0.]);
    c.offset = 4.;
    let r = inspect(&p, &c).unwrap();
    near(r.stations[0].position, p[0]);
    near(r.stations[0].tangent, [0., -1., 0.]);
    assert!((r.seam.tangent_seam_angle - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
    assert_eq!(r.seam.raw_residual_roll, None);
    c.distribution = Distribution::Count(0);
    assert!(inspect(&p, &c).unwrap().stations.is_empty());
}
#[test]
fn spacing_has_explicit_residual_gap_or_exact_divisibility() {
    let p = square();
    let mut c = controls();
    c.distribution = Distribution::Spacing {
        spacing: 0.75,
        closing_gap: ClosingGapPolicy::KeepSpacing,
    };
    let r = inspect(&p, &c).unwrap();
    assert_eq!(r.stations.len(), 6);
    assert_eq!(r.cyclic_gaps, vec![0.75, 0.75, 0.75, 0.75, 0.75, 0.25]);
    assert!(r.stations.iter().all(|s| s.distance < 4.));
    c.distribution = Distribution::Spacing {
        spacing: 0.75,
        closing_gap: ClosingGapPolicy::RequireExact,
    };
    assert!(
        inspect(&p, &c)
            .unwrap_err()
            .to_string()
            .contains("exact integer")
    );
    c.distribution = Distribution::Spacing {
        spacing: 1.,
        closing_gap: ClosingGapPolicy::RequireExact,
    };
    assert_eq!(inspect(&p, &c).unwrap().cyclic_gaps, vec![1.; 4]);
    c.distribution = Distribution::Spacing {
        spacing: 5.,
        closing_gap: ClosingGapPolicy::KeepSpacing,
    };
    let r = inspect(&p, &c).unwrap();
    assert_eq!(r.stations.len(), 1);
    assert_eq!(r.cyclic_gaps, vec![4.]);
}
#[test]
fn nonplanar_transport_has_real_holonomy_and_distributed_correction_closes() {
    let p = vec![
        [0., 0., 0.],
        [2., 0., 0.],
        [2., 1., 1.],
        [0., 2., 0.],
        [-0.5, 0.5, 1.],
    ];
    let mut c = controls();
    c.orientation = PathOrientation::Transported;
    let r = inspect(&p, &c).unwrap();
    let t = (0..p.len())
        .map(|i| unit(std::array::from_fn(|k| p[(i + 1) % p.len()][k] - p[i][k])))
        .collect::<Vec<_>>();
    let mut u = [0., 0., 1.];
    for i in 0..t.len() {
        u = carry(u, t[i], t[(i + 1) % t.len()]);
    }
    let raw = dot(t[0], cross([0., 0., 1.], u)).atan2(dot([0., 0., 1.], u));
    assert!((raw + 0.49200763305022976).abs() < 1e-12);
    assert!((r.seam.raw_residual_roll.unwrap() - raw).abs() < 1e-12);
    assert!(r.seam.corrected_closure_error.unwrap() < 1e-12);
    let seam_up = r.stations[0].rotation.map(|row| row[2]);
    near(carry(seam_up, *t.last().unwrap(), t[0]), [0., 0., 1.]);
    c.seam = ClosedPathSeam::RequireClosure { tolerance: 0.1 };
    assert!(
        inspect(&p, &c)
            .unwrap_err()
            .to_string()
            .contains("residual")
    );
    c.seam = ClosedPathSeam::RequireClosure { tolerance: 1. };
    let r = inspect(&p, &c).unwrap();
    assert!((r.seam.corrected_closure_error.unwrap() - raw.abs()).abs() < 1e-12);
}
#[test]
fn cyclic_intersections_reversals_budgets_and_static_frames_reject() {
    let mut c = controls();
    let mut repeated = square();
    repeated.push(repeated[0]);
    assert!(inspect(&repeated, &c).is_err());
    assert!(inspect(&[[0., 0., 0.], [1., 0., 0.]], &c).is_err());
    // The open chain is simple; its closing edge intersects the middle edge.
    let crossing = [[0., 0., 0.], [2., 0., 0.], [0., 2., 0.], [2., 2., 0.]];
    assert!(
        inspect(&crossing, &c)
            .unwrap_err()
            .to_string()
            .contains("closing edge")
    );
    let reversal = [[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [2., 0., 0.]];
    assert!(inspect(&reversal, &c).is_err());
    // For represented L=4, offset=8/3 and step=4/3, the bounded-add
    // branch can round their sum to L. Reject rather than clamp to the seam.
    let rounded = Controls {
        distribution: Distribution::Count(3),
        offset: 8. / 3.,
        ..controls()
    };
    assert!(
        inspect(&square(), &rounded)
            .unwrap_err()
            .to_string()
            .contains("wrapped station")
    );
    c.distribution = Distribution::Count(1025);
    assert!(inspect(&square(), &c).is_err());
    c.distribution = Distribution::Count(0);
    c.target_up = [1., 0., 0.];
    assert!(inspect(&square(), &c).is_err());
    c.target_up = [0., 0., 1.];
    c.seam = ClosedPathSeam::RequireClosure { tolerance: -1. };
    assert!(inspect(&square(), &c).is_err());
    let p = (0..257)
        .map(|i| {
            let t = i as f64 * std::f64::consts::TAU / 257.;
            [t.cos(), t.sin(), 0.]
        })
        .collect::<Vec<_>>();
    assert!(inspect(&p, &controls()).is_err());
}
