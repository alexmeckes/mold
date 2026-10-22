use mesh_model::{
    profile::{Profile, ProfileHole, ProfileShape},
    *,
};
fn l_shape() -> Vec<[f32; 2]> {
    vec![[0., 0.], [6., 0.], [6., 2.], [2., 2.], [2., 6.], [0., 6.]]
}
fn square(min: f32, max: f32) -> Vec<[f32; 2]> {
    vec![[min, min], [max, min], [max, max], [min, max]]
}
#[test]
fn concave_miters_have_exact_dimensions_in_both_directions() {
    let p = l_shape();
    let outward = offset_profile_loops(std::slice::from_ref(&p), 0.25).unwrap();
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
    let inward = offset_profile_loops(std::slice::from_ref(&p), -0.25).unwrap();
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
    assert_eq!(
        offset_profile_loops(std::slice::from_ref(&p), 0.).unwrap()[0],
        p
    );
}
#[test]
fn hole_offsets_expand_material_and_preserve_face_identity_and_attributes() {
    let mut m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile {
                profile: Profile {
                    outer: ProfileShape::Polygon { points: l_shape() },
                    holes: vec![ProfileHole {
                        name: "bore".into(),
                        shape: ProfileShape::Rectangle {
                            center: [1., 3.],
                            size: [0.5, 1.],
                        },
                    }],
                },
            }),
        )
        .unwrap(),
    )
    .unwrap();
    let face = *m.faces.keys().next().unwrap();
    let corners = m.faces[&face].vertices.len();
    m.faces.get_mut(&face).unwrap().material = 7;
    m.game_attributes
        .uv1
        .insert(face, vec![[0.25, 0.75]; corners]);
    m.game_attributes
        .colors
        .insert(face, vec![[0.2, 0.4, 0.6, 1.]; corners]);
    for edge in m.edges.values_mut() {
        edge.seam = true;
        edge.crease = 0.5;
    }
    let result = evaluate_reference(
        &plan(
            &m,
            &Operation::ProfileOffsetMiter {
                face,
                distance: 0.125,
            },
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(result.game_attributes, m.game_attributes);
    assert_eq!(result.faces, m.faces);
    assert_eq!(result.edges, m.edges);
    assert_eq!(result.next_id, m.next_id);
    assert_eq!(result.faces[&face].hole_names, ["bore"]);
    let ranges = result.faces[&face].ring_ranges().unwrap();
    let hole = ranges[1]
        .clone()
        .map(|i| result.vertices[&result.faces[&face].vertices[i]])
        .collect::<Vec<_>>();
    assert_eq!(
        hole.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min),
        0.875
    );
    assert_eq!(
        hole.iter().map(|p| p[0]).fold(f32::NEG_INFINITY, f32::max),
        1.125
    );
    validate(&result).unwrap();
    triangulate(&result).unwrap();
    assert!(
        plan(
            &m,
            &Operation::ProfileOffset {
                face,
                distance: 0.125
            }
        )
        .is_err()
    );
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
#[test]
fn disconnected_lobes_and_bounded_domain_reject() {
    let dumbbell = vec![
        [0., 0.],
        [3., 0.],
        [3., 1.],
        [5., 1.],
        [5., 0.],
        [8., 0.],
        [8., 4.],
        [5., 4.],
        [5., 3.],
        [3., 3.],
        [3., 4.],
        [0., 4.],
    ];
    assert!(offset_profile_loops(std::slice::from_ref(&dumbbell), -0.5).is_ok());
    assert!(offset_profile_loops(&[dumbbell], -1.).is_err());
    assert!(offset_profile_loops(&[], 0.1).is_err());
    assert!(offset_profile_loops(&[vec![[0., 0.]; 65]], 0.1).is_err());
    let mut clockwise = square(0., 4.);
    clockwise.reverse();
    assert!(offset_profile_loops(&[clockwise], 0.1).is_err());
    let mut nested = square(1., 2.);
    nested.reverse();
    assert!(offset_profile_loops(&[square(0., 4.), nested.clone(), nested], 0.1).is_err());
}
