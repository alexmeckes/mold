use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;

#[test]
fn actual_gpu_batch_targets_match_authored_expectations_and_preserve_fields() {
    let context = GpuContext::new().unwrap();
    eprintln!("set_vertex_positions adapter: {:?}", context.adapter_info());
    let executor = GpuModelExecutor::new(&context).unwrap();
    let mut source = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    for (&face, definition) in &mut source.faces {
        definition.material = 7;
        definition.shading = FaceShading::Smooth;
        definition.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        source
            .game_attributes
            .uv1
            .insert(face, vec![[0.25, 0.5]; 4]);
        source
            .game_attributes
            .colors
            .insert(face, vec![[0.1, 0.2, 0.3, 1.]; 4]);
    }
    for edge in source.edges.values_mut() {
        edge.seam = true;
        edge.crease = 0.5;
    }
    let updates = source
        .vertices
        .iter()
        .map(|(&vertex, p)| VertexPositionUpdate {
            vertex,
            position: [
                f64::from(p[0]) + 0.25,
                f64::from(p[1]) + 1e-9,
                f64::from(p[2]) + 0.5,
            ],
        })
        .collect();
    let planned = plan(
        &source,
        &Operation::SetVertexPositions {
            updates,
            coordinate_bound: 10.,
            max_rounding_error: 1e-7,
        },
    )
    .unwrap();
    assert!(
        planned
            .positions
            .iter()
            .all(|recipe| recipe.terms.is_empty())
    );
    let actual = executor.execute(&context, &planned).unwrap();
    let mut expected = source.clone();
    for p in expected.vertices.values_mut() {
        p[0] += 0.25;
        p[2] += 0.5;
    }
    assert_eq!(actual, expected);
    assert_eq!(actual, evaluate_reference(&planned).unwrap());
    validate(&actual).unwrap();
}
