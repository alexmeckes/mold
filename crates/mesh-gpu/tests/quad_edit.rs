use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;
fn run(
    ctx: &GpuContext,
    gpu: &GpuModelExecutor,
    source: &PolyMesh,
    operation: Operation,
) -> (PolyMesh, OperationPlan) {
    let p = plan(source, &operation).unwrap();
    let expected = evaluate_reference(&p).unwrap();
    let result = gpu.evaluate(ctx, &p).unwrap().finish(ctx).unwrap();
    let actual = result.mesh().clone();
    assert_eq!(actual.faces, expected.faces);
    assert_eq!(actual.edges, expected.edges);
    assert_eq!(actual.next_id, expected.next_id);
    for (id, value) in &actual.vertices {
        for (a, b) in value.iter().zip(expected.vertices[id]) {
            assert!((a - b).abs() < 1e-6);
        }
    }
    validate(&actual).unwrap();
    (actual, p)
}
#[test]
fn actual_gpu_quad_cut_slide_dissolve_preserves_attributes_and_identity() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let (mut source, _) = run(
        &ctx,
        &gpu,
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Plane { size: [2., 2.] }),
    );
    source.faces.values_mut().next().unwrap().material = 11;
    let seed = *source
        .edges
        .iter()
        .find(|(_, e)| e.vertices.iter().all(|id| source.vertices[id][1] == -1.))
        .unwrap()
        .0;
    source.edges.get_mut(&seed).unwrap().crease = 0.5;
    source.edges.get_mut(&seed).unwrap().seam = true;
    let (cut, p) = run(
        &ctx,
        &gpu,
        &source,
        Operation::LoopCut {
            edge: seed,
            factor: 0.3,
        },
    );
    assert_eq!(cut.faces.len(), 2);
    assert_eq!(cut.edges.values().filter(|e| e.crease == 0.5).count(), 2);
    let selected = p.edge_roles["cut_edges"].clone();
    let rails = p.vertex_roles["cut_vertices"]
        .iter()
        .map(|&id| {
            [
                id,
                *cut.vertices
                    .iter()
                    .find(|(_, v)| v[0] == 1. && v[1] == cut.vertices[&id][1])
                    .unwrap()
                    .0,
            ]
        })
        .collect();
    let (slid, _) = run(
        &ctx,
        &gpu,
        &cut,
        Operation::EdgeSlide {
            edges: selected.clone(),
            rails,
            factor: 0.25,
        },
    );
    assert_eq!(slid.faces, cut.faces);
    assert_eq!(slid.edges, cut.edges);
    let (dissolved, dp) = run(
        &ctx,
        &gpu,
        &slid,
        Operation::DissolveEdges { edges: selected },
    );
    assert_eq!(dissolved.faces.len(), 1);
    assert_eq!(dp.provenance.values().filter(|v| v.len() == 2).count(), 1);
    assert!(dissolved.faces.values().all(|f| f.material == 11));
}
