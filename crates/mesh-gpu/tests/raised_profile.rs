use mesh_model::*;
#[test]
fn actual_gpu_constructs_raised_concave_profile_with_preserved_attributes() {
    let ctx = mesh_gpu::GpuContext::new().unwrap();
    eprintln!("actual adapter: {:?}", ctx.adapter_info());
    let gpu = mesh_gpu::modeling::GpuModelExecutor::new(&ctx).unwrap();
    let mut m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [8., 6., 4.] }),
        )
        .unwrap(),
    )
    .unwrap();
    let face = select_normal(&m, [0., 0., 1.], 0.999).unwrap()[0];
    m.game_attributes
        .uv1
        .insert(face, m.faces[&face].corner_uvs.clone());
    m.game_attributes
        .colors
        .insert(face, vec![[0.2, 0.3, 0.4, 1.]; 4]);
    let p = plan(
        &m,
        &Operation::RaisedProfile {
            face,
            params: raised_profile::Params {
                anchor: [0., 0., 2.],
                tangent: [1., 0., 0.],
                profile: ProfileShape::Polygon {
                    points: vec![
                        [-2., -1.],
                        [2., -1.],
                        [2., 1.],
                        [0., 1.],
                        [0., 0.],
                        [-2., 0.],
                    ],
                },
                height: 1.5,
                name: "tab".into(),
            },
        },
    )
    .unwrap();
    let expected = evaluate_reference(&p).unwrap();
    let actual = gpu.execute(&ctx, &p).unwrap();
    assert_eq!(actual, expected);
    validate(&actual).unwrap();
}
