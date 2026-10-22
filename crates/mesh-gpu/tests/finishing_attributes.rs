use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;
#[test]
fn actual_gpu_materializes_varying_retained_channels_and_explicit_generated_charts() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let mut m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    for (&id, f) in &mut m.faces {
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| [id.0 as f32 + m.vertices[v][0], m.vertices[v][2]])
            .collect();
        m.game_attributes.uv1.insert(
            id,
            f.corner_uvs
                .iter()
                .map(|p| [p[0] * 2., p[1] * 3.])
                .collect(),
        );
        m.game_attributes.colors.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    [
                        id.0 as f32 * 0.01,
                        0.4,
                        0.6 + m.vertices[v][2] * 0.1,
                        0.9 + m.vertices[v][2] * 0.05,
                    ]
                })
                .collect(),
        );
    }
    let edge = *m
        .edges
        .iter()
        .find(|(_, e)| {
            e.vertices
                .iter()
                .all(|v| m.vertices[v][0] == -1. && m.vertices[v][1] == -1.)
        })
        .unwrap()
        .0;
    m.edges.get_mut(&edge).unwrap().seam = true;
    for profile in [false, true] {
        for segments in [1, 4, 16] {
            let op = if profile {
                Operation::BevelProfile {
                    edges: vec![edge],
                    width: 0.2,
                    segments,
                    attribute_policy: BevelAttributePolicy::GeneratedCharts,
                }
            } else {
                Operation::PrismaticBevel {
                    edges: vec![edge],
                    width: 0.2,
                    segments,
                    attribute_policy: BevelAttributePolicy::GeneratedCharts,
                }
            };
            let p = plan(&m, &op).unwrap();
            let expected = evaluate_reference(&p).unwrap();
            let actual = gpu.evaluate(&ctx, &p).unwrap().finish(&ctx).unwrap();
            assert_eq!(actual.mesh(), &expected);
            for id in &p.output_roles["bevel_faces"] {
                assert_eq!(
                    actual.mesh().game_attributes.uv1[id],
                    actual.mesh().faces[id].corner_uvs
                );
                assert_ne!(
                    actual.mesh().game_attributes.colors[id][0],
                    actual.mesh().game_attributes.colors[id][3]
                );
            }
        }
    }
}
