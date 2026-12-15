//! Direction magnitude is not part of an authored angular selection predicate.
use mesh_model::*;
fn source() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap()
}
#[test]
fn normal_selection_preserves_exact_positive_rescaling_and_direction_sense() {
    let mesh = source();
    let before = mesh.clone();
    let direction = [-0.125, 0.5, 1.];
    for threshold in [-1., -0.5, 0., 0.5, 0.999, 1.] {
        let expected = select_normal(&mesh, direction, threshold).unwrap();
        for exponent in [-900, -530, 0, 900] {
            let factor = 2_f64.powi(exponent);
            let scaled = direction.map(|value| value * factor);
            assert_eq!(scaled.map(|value| value / factor), direction);
            assert_eq!(select_normal(&mesh, scaled, threshold).unwrap(), expected);
            let query = queries::Query::Normal {
                direction: scaled,
                min_dot: threshold,
            };
            assert_eq!(queries::evaluate(&mesh, &query).unwrap().faces, expected);
        }
    }
    let positive = select_normal(&mesh, [1., 1., 0.], 0.6).unwrap();
    let negative = select_normal(&mesh, [-f64::MAX, -f64::MAX, 0.], 0.6).unwrap();
    assert_eq!(positive.len(), 2);
    assert_eq!(negative.len(), 2);
    assert!(positive.iter().all(|face| !negative.contains(face)));
    assert_eq!(mesh, before);
}
#[test]
fn normal_selection_rejects_the_same_zero_nonfinite_and_invalid_threshold_inputs() {
    let mesh = source();
    for direction in [
        [0.; 3],
        [-0.; 3],
        [f64::NAN, 0., 1.],
        [0., f64::INFINITY, 1.],
    ] {
        let error = select_normal(&mesh, direction, 0.999)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("normal query requires finite nonzero direction and min_dot in [-1,1]")
        );
    }
    for threshold in [-1.01, 1.01, f64::NAN, f64::INFINITY] {
        assert!(select_normal(&mesh, [0., 0., 1.], threshold).is_err());
    }
}

#[test]
fn general_direction_dyadic_rescaling_preserves_exact_inclusive_threshold_sides() {
    let mesh = source();
    let direction = [3., 5., 7.];
    let length = 83_f64.sqrt();
    let inclusive = 7. / length;
    let above = f64::from_bits(inclusive.to_bits() + 1);
    // The historical max-component fallback lands one ULP above the baseline.
    let naive = direction.map(|value| value / 7.);
    let naive_length = naive.iter().map(|value| value * value).sum::<f64>().sqrt();
    assert_eq!(naive[2] / naive_length, above);
    let expected_inclusive = select_normal(&mesh, direction, inclusive).unwrap();
    let expected_above = select_normal(&mesh, direction, above).unwrap();
    assert_eq!(expected_inclusive.len(), 1);
    assert!(expected_above.is_empty());
    for factor in [
        2_f64.powi(-900),
        2_f64.powi(-530),
        2_f64.powi(900),
        f64::from_bits(1),
    ] {
        let scaled = direction.map(|value| value * factor);
        assert!(scaled.iter().all(|value| value.is_finite() && *value != 0.));
        assert_eq!(
            select_normal(&mesh, scaled, inclusive).unwrap(),
            expected_inclusive
        );
        assert_eq!(select_normal(&mesh, scaled, above).unwrap(), expected_above);
    }
}
