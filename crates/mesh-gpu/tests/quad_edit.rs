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

#[test]
fn actual_gpu_curved_cut_slide_and_support_loop_preserve_stencils_and_channels() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let (mut m, _) = run(
        &ctx,
        &gpu,
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Plane { size: [2., 2.] }),
    );
    let raised = *m
        .vertices
        .iter()
        .find(|(_, p)| p[0] == 1. && p[1] == 1.)
        .unwrap()
        .0;
    m.vertices.get_mut(&raised).unwrap()[2] = 0.6;
    let face = *m.faces.keys().next().unwrap();
    m.faces.get_mut(&face).unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    m.game_attributes
        .uv1
        .insert(face, vec![[0., 0.], [2., 0.], [2., 2.], [0., 2.]]);
    m.game_attributes.colors.insert(
        face,
        vec![
            [1., 0., 0., 1.],
            [0., 1., 0., 1.],
            [0., 0., 1., 1.],
            [1., 1., 1., 1.],
        ],
    );
    validate(&m).unwrap();
    let seed = *m
        .edges
        .iter()
        .find(|(_, e)| e.vertices.iter().all(|v| m.vertices[v][1] == -1.))
        .unwrap()
        .0;
    m.edges.get_mut(&seed).unwrap().seam = true;
    m.edges.get_mut(&seed).unwrap().crease = 0.75;
    let (cut, p) = run(
        &ctx,
        &gpu,
        &m,
        Operation::CurvedLoopCutReprofile {
            edge: seed,
            factor: 0.3,
        },
    );
    let expected = evaluate_reference(&p).unwrap();
    assert_eq!(cut.game_attributes, expected.game_attributes);
    assert_eq!(
        cut.edges
            .values()
            .filter(|e| e.crease == 0.75 && e.seam)
            .count(),
        2
    );
    let rails = p.vertex_roles["cut_vertices"]
        .iter()
        .map(|&v| {
            [
                v,
                *cut.vertices
                    .iter()
                    .find(|(_, q)| q[0] == 1. && q[1] == cut.vertices[&v][1])
                    .unwrap()
                    .0,
            ]
        })
        .collect();
    let (slide, _) = run(
        &ctx,
        &gpu,
        &cut,
        Operation::CurvedEdgeSlide {
            edges: p.edge_roles["cut_edges"].clone(),
            rails,
            factor: 0.2,
        },
    );
    assert_eq!(slide.game_attributes, cut.game_attributes);
    let seed = *slide
        .edges
        .iter()
        .find(|(_, e)| e.vertices.iter().all(|v| slide.vertices[v][0] == -1.))
        .unwrap()
        .0;
    let (support, p) = run(
        &ctx,
        &gpu,
        &slide,
        Operation::CurvedLoopCutReprofile {
            edge: seed,
            factor: 0.15,
        },
    );
    assert_eq!(support.faces.len(), 4);
    assert_eq!(
        support.game_attributes,
        evaluate_reference(&p).unwrap().game_attributes
    );
}
