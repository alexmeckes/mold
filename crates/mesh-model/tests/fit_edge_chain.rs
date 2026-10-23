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
    Operation::FitEdgeChain {
        edges: mesh
            .edges
            .iter()
            .filter(|(_, e)| e.vertices.iter().all(|v| mesh.vertices[v][1] == -1.))
            .map(|(&id, _)| id)
            .collect(),
        points: vec![[-1., -1., 0.], [0., -1.5, 0.], [1., -1., 0.]],
        landmarks: vec![
            CurveLandmark {
                source: [-1., -1., 0.],
                point_index: 0,
                pinned: true,
            },
            CurveLandmark {
                source: [1., -1., 0.],
                point_index: 2,
                pinned: true,
            },
        ],
        strength: 1.,
        deformation: None,
    }
}
#[test]
fn pinned_endpoints_arclength_reversal_and_identity() {
    let mesh = source();
    let op = operation(&mesh);
    let p = plan(&mesh, &op).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert!(out.vertices.values().any(|v| *v == [0., -1.5, 0.]));
    for (&id, &v) in &mesh.vertices {
        if v[0] != 0. || v[1] != -1. {
            assert_eq!(out.vertices[&id], v);
        }
    }
    assert_eq!(out.edges, mesh.edges);
    assert_eq!(out.faces, mesh.faces);
    assert_eq!(p.edge_roles["chain"].len(), 2);
    assert_eq!(p.vertex_roles["pins"].len(), 2);
    let mut reversed = op.clone();
    if let Operation::FitEdgeChain {
        edges,
        points,
        landmarks,
        ..
    } = &mut reversed
    {
        edges.reverse();
        points.reverse();
        landmarks.reverse();
        for l in landmarks {
            l.point_index = 2 - l.point_index;
        }
    }
    assert_eq!(
        out,
        evaluate_reference(&plan(&mesh, &reversed).unwrap()).unwrap()
    );
}
#[test]
fn invalid_endpoints_correspondence_closed_and_fold_are_atomic() {
    let mesh = source();
    let before = mesh.clone();
    for case in 0..7 {
        let mut op = operation(&mesh);
        if let Operation::FitEdgeChain {
            edges,
            points,
            landmarks,
            ..
        } = &mut op
        {
            match case {
                0 => landmarks[0].pinned = false,
                1 => landmarks[0].source = [0., -1., 0.],
                2 => points[0] = [-2., -1., 0.],
                3 => landmarks[1].point_index = 1,
                4 => *edges = mesh.edges.keys().copied().collect(),
                5 => points[1] = [0., 3., 0.],
                _ => points[1] = points[0],
            }
        }
        assert!(plan(&mesh, &op).is_err(), "case {case}");
        assert_eq!(mesh, before);
    }
}
#[test]
fn interior_landmark_and_partial_strength() {
    let mesh = source();
    let mut op = operation(&mesh);
    if let Operation::FitEdgeChain {
        landmarks,
        strength,
        ..
    } = &mut op
    {
        landmarks.insert(
            1,
            CurveLandmark {
                source: [0., -1., 0.],
                point_index: 1,
                pinned: false,
            },
        );
        *strength = 0.5;
    }
    let out = evaluate_reference(&plan(&mesh, &op).unwrap()).unwrap();
    assert!(out.vertices.values().any(|v| *v == [0., -1.25, 0.]));
}
#[test]
fn explicit_region_arap_preserves_pins_and_rejects_missing_chain() {
    let mut mesh=obj::import_obj("v -1 -1 0\nv 0 -1 0\nv 1 -1 0\nv -1 0 0\nv 0 0 0\nv 1 0 0\nv -1 1 0\nv 0 1 0\nv 1 1 0\nf 1 2 5 4\nf 2 3 6 5\nf 4 5 8 7\nf 5 6 9 8\n",&obj::ImportOptions::default(),1).unwrap().mesh;
    for f in mesh.faces.values_mut() {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    let mut op = operation(&mesh);
    if let Operation::FitEdgeChain {
        points,
        deformation,
        ..
    } = &mut op
    {
        points[1][1] = -1.1;
        *deformation = Some(loop_shaping::ChainDeformation {
            vertices: mesh
                .vertices
                .iter()
                .filter(|(_, p)| p[1] < 1.)
                .map(|(&v, _)| v)
                .collect(),
            params: arap_deform::Params {
                iterations: 256,
                tolerance: 1e-4,
            },
        });
    }
    let out = evaluate_reference(&plan(&mesh, &op).unwrap()).unwrap();
    assert!(out.vertices.values().any(|v| *v == [0., -1.1, 0.]));
    assert_eq!(out.edges, mesh.edges);
    assert_eq!(out.faces, mesh.faces);
    for (&v, &p) in &mesh.vertices {
        if p == [-1., -1., 0.] || p == [1., -1., 0.] {
            assert_eq!(out.vertices[&v], p);
        }
    }
    if let Operation::FitEdgeChain { points, .. } = &mut op {
        points[1][1] = -1.;
    }
    let rest = plan(&mesh, &op).unwrap();
    assert_eq!(evaluate_reference(&rest).unwrap(), mesh);
    assert!(rest.vertex_roles["moved"].is_empty());
    if let Operation::FitEdgeChain {
        deformation: Some(d),
        ..
    } = &mut op
    {
        d.vertices.pop();
        d.vertices.remove(0);
    }
    assert!(plan(&mesh, &op).is_err());
}
#[test]
fn cancellation_and_nonplanar_candidates_reject() {
    let mesh = source();
    for case in 0..2 {
        let mut op = operation(&mesh);
        if let Operation::FitEdgeChain { points, .. } = &mut op {
            if case == 0 {
                points[1] = [68_719_476_736., -1.5, 0.];
            } else {
                points[1][2] = 0.2;
            }
        }
        assert!(plan(&mesh, &op).is_err());
    }
}
