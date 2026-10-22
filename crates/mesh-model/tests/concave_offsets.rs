use mesh_model::*;
fn l_shape() -> Vec<[f32; 2]> {
    vec![[0., 0.], [6., 0.], [6., 2.], [2., 2.], [2., 6.], [0., 6.]]
}
fn square(min: f32, max: f32) -> Vec<[f32; 2]> {
    vec![[min, min], [max, min], [max, max], [min, max]]
}
#[test]
fn concave_miters_have_exact_dimensions_in_both_directions() {
    let p = l_shape();
    let outward = offset_profile_loops(&[p.clone()], 0.25).unwrap();
    assert_eq!(
        outward[0],
        vec![
            [-0.25, -0.25],
            [6.25, -0.25],
            [6.25, 2.25],
            [2.25, 2.25],
            [2.25, 6.25],
            [-0.25, 6.25]
        ]
    );
    let inward = offset_profile_loops(&[p.clone()], -0.25).unwrap();
    assert_eq!(
        inward[0],
        vec![
            [0.25, 0.25],
            [5.75, 0.25],
            [5.75, 1.75],
            [1.75, 1.75],
            [1.75, 5.75],
            [0.25, 5.75]
        ]
    );
    assert_eq!(offset_profile_loops(&[p.clone()], 0.).unwrap()[0], p);
}
#[test]
fn rejects_topology_events_and_unsupported_input_without_mutation() {
    let mut hole = square(1., 2.);
    hole.reverse();
    let mut other = square(3., 4.);
    other.reverse();
    for (loops, distance) in [
        (vec![l_shape()], -1.),                       // two arms collapse
        (vec![square(0., 6.), hole.clone()], 0.5),    // hole vanishes
        (vec![square(0., 6.), hole.clone()], -1.),    // hole meets outline
        (vec![square(-10., 10.), hole, other], -0.5), // holes merge
        (
            vec![vec![[0., 0.], [1., 0.], [2., 0.], [2., 2.], [0., 2.]]],
            0.1,
        ),
        (
            vec![vec![[0., 0.], [1., 0.], [2., 1e-10], [2., 2.], [0., 2.]]],
            0.1,
        ),
        (vec![square(1e7, 1e7 + 10.)], 0.125), // f32 cannot represent requested movement
        (vec![l_shape()], f32::NAN),
    ] {
        let before = loops.clone();
        assert!(
            offset_profile_loops(&loops, distance).is_err(),
            "{before:?}, {distance}"
        );
        assert_eq!(loops, before);
    }
}
#[test]
fn concave_hole_and_two_distinct_named_holes_succeed() {
    let outer = square(-10., 10.);
    let mut hole = l_shape();
    hole.reverse();
    let mut small = square(-5., -3.);
    small.reverse();
    for distance in [-0.125, 0.125] {
        let q =
            offset_profile_loops(&[outer.clone(), hole.clone(), small.clone()], distance).unwrap();
        assert_eq!(q.iter().map(Vec::len).collect::<Vec<_>>(), vec![4, 6, 4]);
    }
}
