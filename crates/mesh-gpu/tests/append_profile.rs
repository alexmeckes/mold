use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{
    profile::{Profile, ProfileHole, ProfileShape},
    *,
};
#[test]
fn actual_gpu_append_profile_preserves_existing_component_and_matches_reference() {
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
    for (&id, f) in &m.faces {
        m.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        m.game_attributes
            .colors
            .insert(id, vec![[0.2, 0.4, 0.6, 1.]; f.vertices.len()]);
    }
    let p = plan(
        &m,
        &Operation::AppendProfile {
            profile: Profile {
                outer: ProfileShape::Rectangle {
                    center: [4., 0.],
                    size: [2., 2.],
                },
                holes: vec![ProfileHole {
                    name: "bore".into(),
                    shape: ProfileShape::Rectangle {
                        center: [4., 0.],
                        size: [0.5, 0.5],
                    },
                }],
            },
        },
    )
    .unwrap();
    let expected = evaluate_reference(&p).unwrap();
    let output = gpu.evaluate(&ctx, &p).unwrap().finish(&ctx).unwrap();
    assert_eq!(output.mesh(), &expected);
    for (id, v) in &m.vertices {
        assert_eq!(&output.mesh().vertices[id], v);
    }
    assert_eq!(output.mesh().game_attributes, m.game_attributes);
    validate(output.mesh()).unwrap();
}
