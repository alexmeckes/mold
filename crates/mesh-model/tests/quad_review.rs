use mesh_model::*;
fn execute(m: &PolyMesh, op: Operation) -> PolyMesh {
    evaluate_reference(&plan(m, &op).unwrap()).unwrap()
}
fn box_mesh() -> PolyMesh {
    execute(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [4.; 3] }),
    )
}
#[test]
fn narrow_bevel_at_large_world_offset_must_not_silently_change_requested_width() {
    let mut m = box_mesh();
    for p in m.vertices.values_mut() {
        p[0] += 1_000_000.;
        p[1] += 1_000_000.;
    }
    validate(&m).unwrap();
    let edge = *m
        .edges
        .iter()
        .find(|(_, e)| {
            e.vertices
                .iter()
                .all(|v| m.vertices[v][0] == 999_998. && m.vertices[v][1] == 999_998.)
        })
        .unwrap()
        .0;
    assert!(
        plan(
            &m,
            &Operation::BevelProfile {
                edges: vec![edge],
                width: 0.3,
                segments: 1,
                attribute_policy: Default::default(),
            }
        )
        .is_err(),
        "a 0.3-unit bevel at this offset cannot be represented to local feature precision"
    );
}
#[test]
fn explicit_quad_diagonal_survives_affine_transform_and_changes_the_surface_when_switched() {
    let m = execute(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Plane { size: [2.; 2] }),
    );
    let f = *m.faces.keys().next().unwrap();
    let v = m.faces[&f].vertices[2];
    let m = execute(
        &m,
        Operation::SetQuadDiagonal {
            faces: vec![f],
            diagonal: Some(QuadDiagonal::ZeroTwo),
        },
    );
    let warped = execute(
        &m,
        Operation::Transform {
            vertices: vec![v],
            matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            offset: [0., 0., 0.4],
        },
    );
    let before = face_triangles(&warped, &warped.faces[&f]).unwrap();
    let moved = execute(
        &warped,
        Operation::Transform {
            vertices: warped.vertices.keys().copied().collect(),
            matrix: [[0., -1., 0.], [1., 0., 0.], [0., 0., 1.]],
            offset: [3., 4., 5.],
        },
    );
    assert_eq!(face_triangles(&moved, &moved.faces[&f]).unwrap(), before);
    let switched = execute(
        &warped,
        Operation::SetQuadDiagonal {
            faces: vec![f],
            diagonal: Some(QuadDiagonal::OneThree),
        },
    );
    assert_ne!(
        face_triangles(&switched, &switched.faces[&f]).unwrap(),
        before
    );
    assert_eq!(switched.vertices, warped.vertices);
}
