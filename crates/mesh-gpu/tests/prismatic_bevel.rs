use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;
#[test]
fn gpu_materializes_nonconvex_bore_profiles_with_named_holes_and_channels() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let profile = Profile {
        outer: ProfileShape::Rectangle {
            center: [4., 0.],
            size: [2.6, 0.95],
        },
        holes: vec![ProfileHole {
            name: "opening".into(),
            shape: ProfileShape::Rectangle {
                center: [4., 0.],
                size: [2.15, 0.62],
            },
        }],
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
                height: 0.22,
            },
        )
        .unwrap(),
    )
    .unwrap();
    for (&id, f) in &mesh.faces {
        mesh.game_attributes
            .uv1
            .insert(id, vec![[0.2, 0.7]; f.vertices.len()]);
        mesh.game_attributes
            .colors
            .insert(id, vec![[0.3, 0.5, 0.7, 1.]; f.vertices.len()]);
    }
    let edges = mesh
        .edges
        .iter()
        .filter(|(_, e)| {
            e.vertices.iter().all(|v| {
                let p = mesh.vertices[v];
                p[0] > 2.92499 && p[0] < 5.07501 && p[1].abs() < 0.31001
            }) && mesh.vertices[&e.vertices[0]][2] != mesh.vertices[&e.vertices[1]][2]
        })
        .map(|(&id, _)| id)
        .collect::<Vec<_>>();
    assert_eq!(edges.len(), 4);
    let p = plan(
        &mesh,
        &Operation::PrismaticBevel {
            edges,
            width: 0.045,
            segments: 4,
            attribute_policy: Default::default(),
        },
    )
    .unwrap();
    let expected = evaluate_reference(&p).unwrap();
    let actual = gpu.evaluate(&ctx, &p).unwrap().finish(&ctx).unwrap();
    assert_eq!(actual.mesh(), &expected);
    assert_eq!(p.output_roles["bevel_faces"].len(), 16);
    validate(actual.mesh()).unwrap();
}
