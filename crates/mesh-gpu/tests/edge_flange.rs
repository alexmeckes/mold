use mesh_model::*;
#[test]
fn actual_gpu_constructs_integrated_edge_flange_with_metric_charts() {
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
    let edge = m
        .edges
        .iter()
        .find_map(|(&id, e)| {
            e.vertices
                .iter()
                .all(|v| m.vertices[v][1] == -3. && m.vertices[v][2] == 2.)
                .then_some(id)
        })
        .unwrap();
    for (&id, f) in &m.faces {
        m.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        m.game_attributes
            .colors
            .insert(id, vec![[0.3, 0.5, 0.7, 1.]; f.vertices.len()]);
    }
    for p in m.vertices.values_mut() {
        let [x, y, z] = *p;
        *p = [x, 0.8 * y - 0.6 * z, 0.6 * y + 0.8 * z];
    }
    let p = plan(
        &m,
        &Operation::EdgeFlange {
            face,
            edge,
            params: edge_flange::Params {
                span: [1., 3.],
                reach: 2.,
                thickness: 1.,
            },
        },
    )
    .unwrap();
    let expected = evaluate_reference(&p).unwrap();
    let actual = gpu.execute(&ctx, &p).unwrap();
    assert_eq!(actual, expected);
    validate(&actual).unwrap();
    assert_eq!(actual.faces.len(), 11);
}
