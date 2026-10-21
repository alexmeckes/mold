use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;
#[test]
fn actual_gpu_preserves_declared_quad_diagonal_and_split_shading() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let source = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Plane { size: [2.; 2] }),
        )
        .unwrap(),
    )
    .unwrap();
    let face = *source.faces.keys().next().unwrap();
    let declared = plan(
        &source,
        &Operation::SetQuadDiagonal {
            faces: vec![face],
            diagonal: Some(QuadDiagonal::OneThree),
        },
    )
    .unwrap();
    let snapshot = gpu.evaluate(&ctx, &declared).unwrap().finish(&ctx).unwrap();
    let shaded = plan(
        snapshot.mesh(),
        &Operation::SetFaceShading {
            faces: vec![face],
            shading: FaceShading::Smooth,
        },
    )
    .unwrap();
    let snapshot = gpu
        .evaluate_from_snapshot(&ctx, &snapshot, &shaded)
        .unwrap()
        .finish(&ctx)
        .unwrap();
    let vertex = snapshot.mesh().faces[&face].vertices[2];
    let warp = plan(
        snapshot.mesh(),
        &Operation::Transform {
            vertices: vec![vertex],
            matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            offset: [0., 0., 0.5],
        },
    )
    .unwrap();
    let result = gpu
        .evaluate_from_snapshot(&ctx, &snapshot, &warp)
        .unwrap()
        .finish(&ctx)
        .unwrap();
    assert_eq!(result.mesh(), &evaluate_reference(&warp).unwrap());
    assert_eq!(
        result.mesh().faces[&face].quad_diagonal,
        Some(QuadDiagonal::OneThree)
    );
    assert_eq!(result.mesh().faces[&face].shading, FaceShading::Smooth);
    assert_eq!(
        face_triangles(result.mesh(), &result.mesh().faces[&face]).unwrap(),
        [[0, 1, 3], [1, 2, 3]]
    );
    assert_ne!(
        shading::corner_normals(result.mesh()).unwrap(),
        shading::corner_normals(&source).unwrap()
    );
    let mut forged = warp.clone();
    forged.source.faces.get_mut(&face).unwrap().shading = FaceShading::Flat;
    assert!(
        gpu.evaluate_from_snapshot(&ctx, &snapshot, &forged)
            .is_err()
    );
}
