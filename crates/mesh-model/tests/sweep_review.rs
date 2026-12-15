//! Independent geometric invariants for sweep review.
use mesh_model::*;
use std::collections::BTreeSet;

fn section() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile {
                profile: Profile {
                    outer: ProfileShape::Polygon {
                        points: vec![[-1., -0.7], [1.3, -0.7], [0.8, 1.2], [-1., 0.5]],
                    },
                    holes: vec![],
                },
            }),
        )
        .unwrap(),
    )
    .unwrap()
}

fn operation(m: &PolyMesh) -> Operation {
    Operation::Sweep {
        station_tangents: None,
        start_tangent: None,
        end_tangent: None,
        face: *m.faces.keys().next().unwrap(),
        path: vec![[0., 0., 0.], [0., 0., 4.], [2., 1., 8.]],
        initial_up: [0., 1., 0.],
        twist_degrees: 35.,
    }
}

fn side_geometry(p: &OperationPlan, m: &PolyMesh) -> BTreeSet<[[u32; 3]; 3]> {
    p.output_roles["outer_walls"]
        .iter()
        .map(|id| {
            let f = &m.faces[id];
            let mut points: [[u32; 3]; 3] =
                std::array::from_fn(|i| m.vertices[&f.vertices[i]].map(f32::to_bits));
            points.sort();
            points
        })
        .collect()
}

#[test]
fn reversing_profile_winding_preserves_the_triangulated_side_surface() {
    let source = section();
    let p = plan(&source, &operation(&source)).unwrap();
    let expected = evaluate_reference(&p).unwrap();
    let mut reversed = source.clone();
    for f in reversed.faces.values_mut() {
        for range in f.ring_ranges().unwrap() {
            f.vertices[range.clone()].reverse();
            f.corner_uvs[range].reverse();
        }
    }
    let q = plan(&reversed, &operation(&reversed)).unwrap();
    let actual = evaluate_reference(&q).unwrap();
    assert_eq!(side_geometry(&p, &expected), side_geometry(&q, &actual));
}

#[test]
fn rigidly_moving_path_and_up_rigidly_moves_every_output_vertex() {
    let source = section();
    let op = operation(&source);
    let expected = evaluate_reference(&plan(&source, &op).unwrap()).unwrap();
    let turn = |p: [f32; 3]| [-p[2], p[0], -p[1]];
    let translate = |p: [f32; 3]| {
        let p = turn(p);
        [p[0] + 8., p[1] - 5., p[2] + 3.]
    };
    let mut moved = op.clone();
    if let Operation::Sweep {
        path, initial_up, ..
    } = &mut moved
    {
        *path = path.iter().copied().map(translate).collect();
        *initial_up = turn(*initial_up);
    }
    let actual = evaluate_reference(&plan(&source, &moved).unwrap()).unwrap();
    assert_eq!(actual.faces, expected.faces);
    for (id, p) in &expected.vertices {
        let want = translate(*p);
        assert!(
            actual.vertices[id]
                .iter()
                .zip(want)
                .all(|(a, b)| (*a - b).abs() < 3e-6)
        );
    }
}

#[test]
fn inserting_a_collinear_path_sample_preserves_untwisted_geometry_volume() {
    let source = section();
    let make = |path| Operation::Sweep {
        station_tangents: None,
        start_tangent: None,
        end_tangent: None,
        face: *source.faces.keys().next().unwrap(),
        path,
        initial_up: [0., 1., 0.],
        twist_degrees: 0.,
    };
    let a =
        evaluate_reference(&plan(&source, &make(vec![[0.; 3], [0., 0., 7.]])).unwrap()).unwrap();
    let b = evaluate_reference(
        &plan(&source, &make(vec![[0.; 3], [0., 0., 2.], [0., 0., 7.]])).unwrap(),
    )
    .unwrap();
    let volume = |m: &PolyMesh| {
        let t = triangulate(m).unwrap().mesh;
        t.triangles
            .iter()
            .map(|tri| {
                let [a, b, c] = tri.map(|i| t.positions[i as usize].map(f64::from));
                (a[0] * (b[1] * c[2] - b[2] * c[1])
                    + a[1] * (b[2] * c[0] - b[0] * c[2])
                    + a[2] * (b[0] * c[1] - b[1] * c[0]))
                    / 6.
            })
            .sum::<f64>()
    };
    assert!((volume(&a) - volume(&b)).abs() < 1e-10);
}
