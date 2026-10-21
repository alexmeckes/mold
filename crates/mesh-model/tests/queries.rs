use mesh_model::{
    FaceId, Operation, PolyMesh, Primitive, evaluate_reference, plan,
    queries::{BoundsMode, Query, SelectionKind, evaluate},
};
fn box_mesh() -> PolyMesh {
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
fn box_queries_are_typed_stable_and_geometric() {
    let m = box_mesh();
    let top = evaluate(
        &m,
        &Query::Normal {
            direction: [0., 0., 1.],
            min_dot: 0.99,
        },
    )
    .unwrap();
    assert_eq!(top.kind, SelectionKind::Faces);
    assert_eq!(top.faces.len(), 1);
    assert!(top.edges.is_empty());
    let material = evaluate(&m, &Query::Material { material: 0 }).unwrap();
    assert_eq!(material.faces.len(), 6);
    let connected = evaluate(
        &m,
        &Query::ConnectedFaces {
            seeds: top.faces.clone(),
            material_barrier: false,
        },
    )
    .unwrap();
    assert_eq!(connected.faces.len(), 6);
    let sharp = evaluate(
        &m,
        &Query::SharpEdges {
            minimum_angle_degrees: 80.,
            include_boundary: false,
        },
    )
    .unwrap();
    assert_eq!(sharp.kind, SelectionKind::Edges);
    assert_eq!(sharp.edges.len(), 12);
    assert!(
        evaluate(
            &m,
            &Query::SharpEdges {
                minimum_angle_degrees: 100.,
                include_boundary: false
            }
        )
        .unwrap()
        .edges
        .is_empty()
    );
    assert!(
        evaluate(&m, &Query::BoundaryLoops {})
            .unwrap()
            .boundary_loops
            .is_empty()
    );
    let bounds = evaluate(
        &m,
        &Query::FaceBounds {
            min: [-2., -2., 0.9],
            max: [2., 2., 1.1],
            mode: BoundsMode::Contained,
        },
    )
    .unwrap();
    assert_eq!(bounds.faces, top.faces);
}
#[test]
fn connected_material_barrier_and_boundary_order() {
    let mut m = box_mesh();
    let face = *m.faces.keys().next().unwrap();
    m.faces.get_mut(&face).unwrap().material = 7;
    assert_eq!(
        evaluate(
            &m,
            &Query::ConnectedFaces {
                seeds: vec![face],
                material_barrier: true
            }
        )
        .unwrap()
        .faces,
        vec![face]
    );
    let plane = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Plane { size: [2.; 2] }),
        )
        .unwrap(),
    )
    .unwrap();
    let r = evaluate(&plane, &Query::BoundaryLoops {}).unwrap();
    assert_eq!(r.kind, SelectionKind::Vertices);
    assert_eq!(r.vertices.len(), 4);
    assert_eq!(r.edges.len(), 4);
    assert_eq!(r.boundary_loops.len(), 1);
    assert_eq!(r.boundary_loops[0].len(), 4);
    assert_eq!(r.boundary_loops[0][0], *r.vertices.first().unwrap());
    for i in 0..4 {
        let a = r.boundary_loops[0][i];
        let b = r.boundary_loops[0][(i + 1) % 4];
        assert!(
            plane
                .edges
                .values()
                .any(|e| e.vertices.contains(&a) && e.vertices.contains(&b))
        );
    }
}
#[test]
fn invalid_queries_and_unknown_protocol_fields_fail() {
    let m = box_mesh();
    assert!(
        evaluate(
            &m,
            &Query::ConnectedFaces {
                seeds: vec![FaceId(u64::MAX)],
                material_barrier: false
            }
        )
        .is_err()
    );
    assert!(
        evaluate(
            &m,
            &Query::SharpEdges {
                minimum_angle_degrees: f64::NAN,
                include_boundary: false
            }
        )
        .is_err()
    );
    assert!(
        evaluate(
            &m,
            &Query::FaceBounds {
                min: [1.; 3],
                max: [0.; 3],
                mode: BoundsMode::Intersects
            }
        )
        .is_err()
    );
    assert!(
        serde_json::from_str::<Query>(r#"{"kind":"boundary_loops","silently_ignored":1}"#).is_err()
    );
}
