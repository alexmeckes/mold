use mesh_model::*;

#[test]
fn actual_gpu_executes_polygon_edge_split_and_vertex_weld_recipes() {
    let ctx = mesh_gpu::GpuContext::new().unwrap();
    eprintln!("actual adapter: {:?}", ctx.adapter_info());
    let gpu = mesh_gpu::modeling::GpuModelExecutor::new(&ctx).unwrap();
    let source = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    let edge = *source.edges.keys().next().unwrap();
    let p = plan(
        &source,
        &Operation::SplitEdges {
            edges: vec![edge],
            fractions: vec![0.25, 0.5],
        },
    )
    .unwrap();
    let expected = evaluate_reference(&p).unwrap();
    let actual = gpu.execute(&ctx, &p).unwrap();
    assert_eq!(actual, expected);
    assert_eq!(actual.vertices.len(), 10);
    assert_eq!(actual.faces.len(), 6);
    validate(&actual).unwrap();
    let p = plan(
        &actual,
        &Operation::MergeVertices {
            vertices: p.vertex_roles["inserted"].clone(),
            target: merge_vertices::Target::Vertex {
                vertex: source.edges[&edge].vertices[0],
            },
        },
    )
    .unwrap();
    let expected = evaluate_reference(&p).unwrap();
    let actual = gpu.execute(&ctx, &p).unwrap();
    assert_eq!(actual, expected);
    assert_eq!(actual.faces, source.faces);
    assert_eq!(actual.vertices, source.vertices);
    validate(&actual).unwrap();
}
