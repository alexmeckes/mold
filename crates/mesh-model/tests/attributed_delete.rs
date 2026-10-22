use mesh_model::{
    game::{GameOperation, Surface},
    *,
};

#[test]
fn delete_faces_removes_only_deleted_corner_attributes_and_rejects_missing_ids() {
    let mut mesh = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Game(GameOperation::Create {
                surface: Surface::Grid {
                    size: [2., 2.],
                    divisions: [2, 2],
                },
                origin: [0.; 3],
                material: 3,
            }),
        )
        .unwrap(),
    )
    .unwrap();
    for (&id, face) in &mut mesh.faces {
        face.shading = FaceShading::Smooth;
        mesh.game_attributes.uv1.insert(id, vec![[0.2, 0.7]; 4]);
        mesh.game_attributes
            .colors
            .insert(id, vec![[0.1, 0.3, 0.5, 1.]; 4]);
    }
    let before = mesh.clone();
    let deleted = *mesh.faces.keys().next().unwrap();
    let result = evaluate_reference(
        &plan(
            &mesh,
            &Operation::DeleteFaces {
                faces: vec![deleted],
            },
        )
        .unwrap(),
    )
    .unwrap();
    validate(&result).unwrap();
    assert!(!result.faces.contains_key(&deleted));
    assert!(!result.game_attributes.uv1.contains_key(&deleted));
    assert!(!result.game_attributes.colors.contains_key(&deleted));
    for (&id, face) in &result.faces {
        assert_eq!(face, &mesh.faces[&id]);
        assert_eq!(
            result.game_attributes.uv1[&id],
            mesh.game_attributes.uv1[&id]
        );
        assert_eq!(
            result.game_attributes.colors[&id],
            mesh.game_attributes.colors[&id]
        );
    }
    assert!(
        plan(
            &mesh,
            &Operation::DeleteFaces {
                faces: vec![FaceId(u64::MAX)]
            }
        )
        .is_err()
    );
    assert_eq!(mesh, before);
    let empty = evaluate_reference(
        &plan(
            &mesh,
            &Operation::DeleteFaces {
                faces: mesh.faces.keys().copied().collect(),
            },
        )
        .unwrap(),
    )
    .unwrap();
    assert!(
        empty.faces.is_empty() && empty.vertices.is_empty() && empty.game_attributes.is_empty()
    );
    validate(&empty).unwrap();
}
