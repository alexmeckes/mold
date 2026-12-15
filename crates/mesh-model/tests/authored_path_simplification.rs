use mesh_model::{
    authored_path::{self, Path},
    catenary,
};

fn path(points: &[[f64; 3]]) -> Path {
    Path {
        points: points.to_vec(),
    }
}
fn rounded(source: &Path) -> Path {
    Path {
        points: source
            .points
            .iter()
            .map(|p| p.map(|v| f64::from(v as f32)))
            .collect(),
    }
}

#[test]
fn path_simplification_exact_boundary_zero_and_source_bits() {
    let source = path(&[[0., -0., 0.], [1., 1., 0.], [2., -0., 0.]]);
    let before = source.clone();
    let result = authored_path::simplify(&source, 1., 2, false).unwrap();
    assert_eq!(result.points.len(), 2);
    assert_eq!(
        result.points[0].map(f64::to_bits),
        source.points[0].map(f64::to_bits)
    );
    assert_eq!(
        result.points[1].map(f64::to_bits),
        source.points[2].map(f64::to_bits)
    );
    let error = authored_path::simplify(&source, 1.0f64.next_down(), 2, false)
        .unwrap_err()
        .to_string();
    assert!(error.contains("retained 3 stations") && error.contains("max_stations 2"));
    assert_eq!(
        authored_path::simplify(&source, 0., 3, false).unwrap(),
        source
    );
    assert_eq!(source, before);
    // An enormous tolerance is compared exactly, never squared in f64.
    assert_eq!(
        authored_path::simplify(&source, f64::MAX, 2, false)
            .unwrap()
            .points
            .len(),
        2
    );
    // Squaring these nonzero authored tolerances in f64 would underflow.
    let height = 2.0f64.powi(-600);
    let tiny = path(&[[0., 0., 0.], [1., height, 0.], [2., 0., 0.]]);
    assert_eq!(
        authored_path::simplify(&tiny, height, 2, false)
            .unwrap()
            .points
            .len(),
        2
    );
    assert!(authored_path::simplify(&tiny, height.next_down(), 2, false).is_err());
    let line = path(&[
        [0., -0., 0.],
        [0.25, -0., 0.],
        [0.5, -0., 0.],
        [0.75, -0., 0.],
        [1., -0., 0.],
    ]);
    assert_eq!(
        authored_path::simplify(&line, 0., 2, false).unwrap().points,
        vec![line.points[0], line.points[4]]
    );
}

#[test]
fn path_simplification_retains_endpoint_chords_and_rejects_reversed_traversal_shortcut() {
    let line = path(&[
        [0., 0., 0.],
        [0.25, 0., 0.],
        [0.5, 0., 0.],
        [0.75, 0., 0.],
        [1., 0., 0.],
    ]);
    let result = authored_path::simplify(&line, 0., 4, true).unwrap();
    assert_eq!(
        result.points,
        vec![
            line.points[0],
            line.points[1],
            line.points[3],
            line.points[4]
        ]
    );
    assert!(
        authored_path::simplify(&line, 0., 3, true)
            .unwrap_err()
            .to_string()
            .contains("retained 4 stations")
    );
    let source = path(&[[0., 0., 0.], [2., 0.1, 0.], [1., -0.1, 0.], [3., 0., 0.]]);
    authored_path::validate(&source).unwrap();
    // All points are close to the overall chord, but projection order reverses.
    assert!(authored_path::simplify(&source, 100., 2, false).is_err());
    let result = authored_path::simplify(&source, 100., 4, false).unwrap();
    assert!(result.points.len() > 2);
    authored_path::validate_simplified_representation(&source, &result, &result, 100.).unwrap();
}

#[test]
fn path_simplification_rechecks_inherited_guards_even_for_an_unchanged_result() {
    let source = path(&[
        [0., 0., 0.],
        [1., 0., 0.],
        [1., 1., 0.],
        [-1., 1., 0.],
        [-1., 0., 0.],
        [-2., 1., 0.],
    ]);
    authored_path::validate(&source).unwrap();
    // Preserved endpoint chords plus the accepted loose middle shortcut would
    // reverse onto the first chord; the existing output guard must reject it.
    assert!(
        authored_path::simplify(&source, 100., 6, true)
            .unwrap_err()
            .to_string()
            .contains("inherited path validity")
    );
    for source in [
        path(&[[0.; 3], [0.; 3]]),
        path(&[[0.; 3], [f64::NAN, 0., 0.]]),
        path(&[[0.; 3]]),
    ] {
        assert!(authored_path::simplify(&source, 0., 513, false).is_err());
    }
    let line = path(&[[0.; 3], [1., 0., 0.]]);
    for tolerance in [-1., f64::NAN, f64::INFINITY] {
        assert!(authored_path::simplify(&line, tolerance, 2, false).is_err());
    }
    for count in [0, 1, 514, u32::MAX] {
        assert!(authored_path::simplify(&line, 0., count, false).is_err());
    }
    assert_eq!(authored_path::simplify(&line, 0., 2, true).unwrap(), line);
}

#[test]
fn path_simplification_maximum_balanced_work_and_observed_station_budget() {
    for n in [512, 513] {
        let source = Path {
            points: (0..n)
                .map(|i| [i as f64, if i % 2 == 0 { 0. } else { 0.125 }, 0.])
                .collect(),
        };
        assert_eq!(
            authored_path::simplify(&source, 0., 513, false).unwrap(),
            source
        );
        assert!(
            authored_path::simplify(&source, 0., 511, false)
                .unwrap_err()
                .to_string()
                .contains(&format!("retained {n} stations"))
        );
    }
}

#[test]
fn path_simplification_dense_hanging_path_becomes_sweep_sized_and_representation_checked() {
    let source =
        catenary::path([-1., 0., 0.], [1., 0., 0.3], [0., 0., -1.], 2.5, 128, 0.005).unwrap();
    assert_eq!(source.points.len(), 129);
    let original = source.clone();
    let simple = authored_path::simplify(&source, 0.002, 64, true).unwrap();
    assert!(simple.points.len() <= 64 && simple.points.len() > 4);
    assert_eq!(simple.points[0..2], source.points[0..2]);
    assert_eq!(
        simple.points[simple.points.len() - 2..],
        source.points[source.points.len() - 2..]
    );
    let mut cursor = 0;
    for p in &simple.points {
        while source.points[cursor].map(f64::to_bits) != p.map(f64::to_bits) {
            cursor += 1;
        }
        cursor += 1;
    }
    authored_path::validate_simplified_representation(&source, &simple, &rounded(&simple), 0.002)
        .unwrap();
    assert_eq!(source, original);
}

#[test]
fn path_simplification_representation_uses_original_targets_and_forced_endpoint_parameters() {
    let source = path(&[[0.1, 0., 0.], [0.2, 0., 0.], [0.3, 0., 0.]]);
    let simple = authored_path::simplify(&source, 1e-12, 2, false).unwrap();
    authored_path::validate_simplified_representation(&source, &simple, &simple, 1e-12).unwrap();
    assert!(
        authored_path::validate_simplified_representation(
            &source,
            &simple,
            &rounded(&simple),
            1e-12
        )
        .is_err()
    );
    let line = path(&[[0.; 3], [1., 0., 0.], [2., 0., 0.]]);
    let simple = authored_path::simplify(&line, 0., 2, false).unwrap();
    let extended = path(&[[-0.2, 0., 0.], [2.2, 0., 0.]]);
    // All originals project ONTO the represented segment, but forcing endpoint
    // parameters0/1 correctly catches the extended endpoint error.
    assert!(
        authored_path::validate_simplified_representation(&line, &simple, &extended, 0.1).is_err()
    );
    authored_path::validate_simplified_representation(&line, &simple, &extended, 0.3).unwrap();
    let other = path(&[[0., 0., 0.], [0.5, 0., 0.], [2., 0., 0.]]);
    assert!(authored_path::validate_simplified_representation(&line, &other, &other, 1.).is_err());
    let invalid = path(&[[0., 0., 0.], [1., 1., 0.], [0., 1., 0.], [1., 0., 0.]]);
    assert!(
        authored_path::validate_simplified_representation(&line, &simple, &invalid, 100.).is_err()
    );
}
