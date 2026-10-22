use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;
fn compare(ctx: &GpuContext, gpu: &GpuModelExecutor, m: &PolyMesh, op: Operation) -> PolyMesh {
    let plan = plan(m, &op).unwrap();
    let expected = evaluate_reference(&plan).unwrap();
    let result = gpu.evaluate(ctx, &plan).unwrap().finish(ctx).unwrap();
    let actual = result.mesh();
    assert_eq!(
        actual.vertices.keys().collect::<Vec<_>>(),
        expected.vertices.keys().collect::<Vec<_>>()
    );
    for (id, p) in &expected.vertices {
        for (k, v) in p.iter().enumerate() {
            assert!(
                (actual.vertices[id][k] - v).abs() <= 2e-6,
                "vertex{id:?} {k}: {} vs {v}",
                actual.vertices[id][k]
            );
        }
    }
    assert_eq!(actual.faces, expected.faces);
    assert_eq!(actual.edges, expected.edges);
    assert_eq!(actual.game_attributes, expected.game_attributes);
    validate(actual).unwrap();
    actual.clone()
}
#[test]
fn gpu_materializes_nonorthogonal_bevel_network_and_fractional_creases() {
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
    for p in m.vertices.values_mut() {
        let [x, y, z] = *p;
        *p = [x + 0.3 * y + 0.2 * z, y + 0.15 * z, z];
    }
    for (&id, f) in &m.faces {
        m.game_attributes
            .uv1
            .insert(id, vec![[0.2, 0.7]; f.vertices.len()]);
        m.game_attributes
            .colors
            .insert(id, vec![[0.25, 0.5, 0.75, 1.]; f.vertices.len()]);
    }
    let corner = *m.vertices.keys().next().unwrap();
    let edges = m
        .edges
        .iter()
        .filter(|(_, e)| e.vertices.contains(&corner))
        .map(|(&id, _)| id)
        .collect::<Vec<_>>();
    let bevel = compare(
        &ctx,
        &gpu,
        &m,
        Operation::LocalBevel {
            edges,
            width: 0.12,
            segments: 4,
        },
    );
    assert!(bevel.faces.len() > m.faces.len());
    let mut cage = m;
    for (i, e) in cage.edges.values_mut().enumerate() {
        e.crease = match i % 3 {
            0 => 0.2,
            1 => 0.6,
            _ => 0.9,
        };
    }
    let faces = cage.faces.keys().copied().collect();
    let smooth = compare(
        &ctx,
        &gpu,
        &cage,
        Operation::SubdivideSemiSharp { faces, decay: 0.25 },
    );
    assert!(smooth.faces.len() > cage.faces.len());
    assert!(
        smooth
            .edges
            .values()
            .any(|e| e.crease > 0. && e.crease < 1.)
    );
}
