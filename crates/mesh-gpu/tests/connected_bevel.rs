use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;
#[test]
fn gpu_materializes_mixed_reentrant_connected_chamfer_junctions_and_channels() {
    let profile = Profile {
        outer: ProfileShape::Polygon {
            points: vec![
                [-3., -2.],
                [3., -2.],
                [3., 2.],
                [2., 2.],
                [2., -1.],
                [-2., -1.],
                [-2., 2.],
                [-3., 2.],
            ],
        },
        holes: vec![],
    };
    let flat = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile { profile }),
        )
        .unwrap(),
    )
    .unwrap();
    let mut mesh = evaluate_reference(
        &plan(
            &flat,
            &Operation::ExtrudeProfile {
                face: *flat.faces.keys().next().unwrap(),
                height: 0.5,
            },
        )
        .unwrap(),
    )
    .unwrap();
    for (&id, f) in &mesh.faces {
        mesh.game_attributes.uv1.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    [
                        mesh.vertices[v][0] * 0.1 + id.0 as f32,
                        mesh.vertices[v][1] * 0.2,
                    ]
                })
                .collect(),
        );
        mesh.game_attributes
            .colors
            .insert(id, vec![[0.2, 0.4, 0.6, 1.]; f.vertices.len()]);
    }
    let edges = mesh
        .edges
        .iter()
        .filter_map(|(&id, e)| {
            e.vertices
                .iter()
                .all(|v| mesh.vertices[v][0] >= -2.01)
                .then_some(id)
        })
        .collect();
    let p = plan(&mesh, &Operation::ConnectedBevel { edges, width: 0.04 }).unwrap();
    let expected = evaluate_reference(&p).unwrap();
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let actual = gpu.evaluate(&ctx, &p).unwrap().finish(&ctx).unwrap();
    assert_eq!(actual.mesh(), &expected);
    validate(actual.mesh()).unwrap();
    assert_eq!(p.output_roles["bevel_faces"].len(), 16);
    assert!(p.output_roles["junction_faces"].len() > 16);
}
