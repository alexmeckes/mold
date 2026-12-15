//! Literal source coordinates survive recipe construction on both executors.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{Operation, PositionTerm, edge_path_sweep, evaluate_reference, obj, plan};

#[test]
fn edge_path_publishes_signed_zero_source_and_rejects_nonliteral_recipes() {
    let source = obj::import_obj(
        "v -1 -1 0\nv 1 -1 -0\nv 1 1 0\nv -1 1 0\nf 1 2 3 4\n",
        &obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh;
    let (edge_id, edge) = source.edges.iter().next().unwrap();
    let params = edge_path_sweep::Params {
        ordering: edge_path_sweep::Ordering::Open {
            start: edge.vertices[0],
        },
        section: vec![[-0.05, 0.1], [0.05, 0.1], [0., 0.2]],
        initial_up: [0., 0., 1.],
        twist_degrees: 0.,
        material: 3,
    };
    let mut operation = plan(
        &source,
        &Operation::EdgePathSweep {
            edges: vec![*edge_id],
            params: Box::new(params),
        },
    )
    .unwrap();
    assert!(operation.literal_positions);
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let reference = evaluate_reference(&operation).unwrap();
    let device = gpu.execute(&ctx, &operation).unwrap();
    for (id, position) in &operation.topology.vertices {
        let expected = position.map(f32::to_bits);
        assert_eq!(reference.vertices[id].map(f32::to_bits), expected);
        assert_eq!(device.vertices[id].map(f32::to_bits), expected);
    }
    assert!(
        source
            .vertices
            .values()
            .any(|p| p[2].to_bits() == (-0f32).to_bits())
    );
    // An old plan omits the flag. Its affine constant recipe still adds +0.
    operation.literal_positions = false;
    let wire = serde_json::to_value(&operation).unwrap();
    assert!(wire.get("literal_positions").is_none());
    let legacy = serde_json::from_value(wire).unwrap();
    let signed = *source
        .vertices
        .iter()
        .find(|(_, p)| p[2].to_bits() == (-0f32).to_bits())
        .unwrap()
        .0;
    assert_eq!(
        evaluate_reference(&legacy).unwrap().vertices[&signed][2].to_bits(),
        0
    );
    assert_eq!(
        gpu.execute(&ctx, &legacy).unwrap().vertices[&signed][2].to_bits(),
        0
    );
    operation.literal_positions = true;
    operation.positions[0].terms.push(PositionTerm {
        source: edge.vertices[0],
        weight: 1.,
    });
    assert!(evaluate_reference(&operation).is_err());
    assert!(gpu.evaluate(&ctx, &operation).is_err());
}
