use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;
#[test]
fn actual_gpu_exactly_materializes_refined_vertex_caps_and_nonconstant_fields() {
    let mut mesh = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    for (&id, f) in &mesh.faces {
        mesh.game_attributes.uv1.insert(
            id,
            f.vertices
                .iter()
                .map(|v| [mesh.vertices[v][0] + id.0 as f32, mesh.vertices[v][2]])
                .collect(),
        );
        mesh.game_attributes.colors.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    [
                        (mesh.vertices[v][0] + 1.) * 0.5,
                        (mesh.vertices[v][1] + 1.) * 0.5,
                        (mesh.vertices[v][2] + 1.) * 0.5,
                        1.,
                    ]
                })
                .collect(),
        );
    }
    let v = *mesh.vertices.keys().next().unwrap();
    let ctx = GpuContext::new().unwrap();
    eprintln!("actual GPU adapter: {:?}", ctx.adapter_info());
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    for segments in [1, 2, 4] {
        let op = Operation::BevelVertices {
            vertices: vec![v],
            width: 0.25,
            segments,
        };
        let p = plan(&mesh, &op).unwrap();
        let expected = evaluate_reference(&p).unwrap();
        let actual = gpu.evaluate(&ctx, &p).unwrap().finish(&ctx).unwrap();
        assert_eq!(actual.mesh(), &expected);
        validate(actual.mesh()).unwrap();
        assert_eq!(
            p.output_roles["bevel_faces"].len(),
            3 * (segments as usize - 1) + 1
        );
    }
}
