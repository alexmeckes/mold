use mesh_model::{loop_shaping::CurveLandmark, *};
fn source() -> PolyMesh {
    obj::import_obj(
        "v -1 -1 0\nv 0 -1 0\nv 1 -1 0\nv 1 1 0\nv 0 1 0\nv -1 1 0\nf 1 2 3 4 5 6\n",
        &obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh
}
fn operation(mesh: &PolyMesh) -> Operation {
    Operation::FitLoopCurve {
        edges: mesh.edges.keys().copied().collect(),
        points: vec![
            [-1., -1., 0.],
            [0., -1.5, 0.],
            [1., -1., 0.],
            [1., 1., 0.],
            [-1., 1., 0.],
        ],
        landmarks: vec![
            CurveLandmark {
                source: [-1., -1., 0.],
                point_index: 0,
                pinned: true,
            },
            CurveLandmark {
                source: [1., -1., 0.],
                point_index: 2,
                pinned: false,
            },
            CurveLandmark {
                source: [1., 1., 0.],
                point_index: 3,
                pinned: true,
            },
        ],
        strength: 1.,
    }
}
#[test]
fn authored_arclength_and_input_order_preserve_identity_and_attributes() {
    let mesh = source();
    let operation = operation(&mesh);
    let p = plan(&mesh, &operation).unwrap();
    let result = evaluate_reference(&p).unwrap();
    let id = *mesh
        .vertices
        .iter()
        .find(|(_, p)| **p == [0., -1., 0.])
        .unwrap()
        .0;
    assert_eq!(result.vertices[&id], [0., -1.5, 0.]);
    // Closing span has length 4 over three source edges: reaches x=-1/3 on top.
    let id = *mesh
        .vertices
        .iter()
        .find(|(_, p)| **p == [0., 1., 0.])
        .unwrap()
        .0;
    assert!((result.vertices[&id][0] + 1. / 3.).abs() < 1e-6);
    assert_eq!(mesh.edges, result.edges);
    assert_eq!(mesh.faces, result.faces);
    assert_eq!(p.vertex_roles["pins"].len(), 2);
    let mut reversed = operation.clone();
    if let Operation::FitLoopCurve { edges, .. } = &mut reversed {
        edges.reverse();
    }
    assert_eq!(
        result,
        evaluate_reference(&plan(&mesh, &reversed).unwrap()).unwrap()
    );
}
#[test]
fn invalid_correspondence_pins_degeneracy_and_warp_reject_without_mutation() {
    let mesh = source();
    let before = mesh.clone();
    for case in 0..5 {
        let mut op = operation(&mesh);
        if let Operation::FitLoopCurve {
            points, landmarks, ..
        } = &mut op
        {
            match case {
                0 => landmarks[1].source = [9., 9., 9.],
                1 => landmarks[1].point_index = 0,
                2 => points[0][0] = -2.,
                3 => points[1] = points[0],
                _ => points[1][2] = 0.5,
            }
        }
        assert!(plan(&mesh, &op).is_err(), "case {case}");
        assert_eq!(mesh, before);
    }
}

#[test]
fn spatial_authored_contour_on_triangle_neighborhood() {
    let mesh = obj::import_obj(
        "v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nv 0 0 0\nf 1 2 5\nf 2 3 5\nf 3 4 5\nf 4 1 5\n",
        &obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh;
    let edges = mesh
        .edges
        .iter()
        .filter(|(_, e)| !e.vertices.iter().any(|v| mesh.vertices[v] == [0.; 3]))
        .map(|(&id, _)| id)
        .collect();
    let points = vec![
        [-1., -1., 0.],
        [1., -1., 0.2],
        [1., 1., 0.],
        [-1., 1., -0.15],
    ];
    let landmarks = points
        .iter()
        .enumerate()
        .map(|(i, p)| CurveLandmark {
            source: [p[0], p[1], 0.],
            point_index: i as u32,
            pinned: i % 2 == 0,
        })
        .collect();
    let result = evaluate_reference(
        &plan(
            &mesh,
            &Operation::FitLoopCurve {
                edges,
                points: points.clone(),
                landmarks,
                strength: 1.,
            },
        )
        .unwrap(),
    )
    .unwrap();
    for p in points {
        assert!(result.vertices.values().any(|v| *v == p));
    }
    assert_eq!(mesh.faces, result.faces);
    assert_eq!(mesh.edges, result.edges);
}

#[test]
fn geometric_landmarks_are_independent_of_generated_vertex_ids() {
    let a = source();
    let b = obj::import_obj(
        "v 1 1 0\nv 0 1 0\nv -1 1 0\nv -1 -1 0\nv 0 -1 0\nv 1 -1 0\nf 4 5 6 1 2 3\n",
        &obj::ImportOptions::default(),
        100,
    )
    .unwrap()
    .mesh;
    let positions = |mesh: &PolyMesh| {
        let result = evaluate_reference(&plan(mesh, &operation(mesh)).unwrap()).unwrap();
        let mut points = result
            .vertices
            .values()
            .map(|p| p.map(f32::to_bits))
            .collect::<Vec<_>>();
        points.sort();
        points
    };
    assert_eq!(positions(&a), positions(&b));
}

#[test]
fn unsampled_remote_detour_cannot_corrupt_another_landmark_span() {
    let mesh = source();
    let mut op = operation(&mesh);
    if let Operation::FitLoopCurve {
        points, landmarks, ..
    } = &mut op
    {
        *points = vec![
            [-1., -1., 0.],
            [0., -1.5, 0.],
            [1., -1., 0.],
            [68_719_476_736., -1., 0.],
            [68_719_476_736., 1., 0.],
            [1., 1., 0.],
            [-1., 1., 0.],
        ];
        landmarks[2].point_index = 5;
    }
    let result = evaluate_reference(&plan(&mesh, &op).unwrap()).unwrap();
    let top = *mesh
        .vertices
        .iter()
        .find(|(_, p)| **p == [0., 1., 0.])
        .unwrap()
        .0;
    assert_eq!(result.vertices[&top], [-1. / 3., 1., 0.]);
    let ordinary = evaluate_reference(&plan(&mesh, &operation(&mesh)).unwrap()).unwrap();
    assert_eq!(result, ordinary);
}

#[test]
fn sampled_remote_detour_rejects_ill_conditioned_arc_arithmetic() {
    let mesh = source();
    let mut op = operation(&mesh);
    if let Operation::FitLoopCurve {
        points, landmarks, ..
    } = &mut op
    {
        *points = vec![
            [-1., -1., 0.],
            [68_719_476_736., -1.5, 0.],
            [1., -1., 0.],
            [1., 1., 0.],
            [-1., 1., 0.],
        ];
        landmarks[2].point_index = 3;
    }
    let error = plan(&mesh, &op).unwrap_err();
    assert!(
        error.to_string().contains("local arithmetic conditioning"),
        "{error}"
    );
}
