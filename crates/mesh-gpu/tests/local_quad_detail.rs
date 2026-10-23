use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;

fn fixture(text: &str) -> PolyMesh {
    obj::import_obj(text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh
}

fn compare(source: &PolyMesh, operation: Operation) -> PolyMesh {
    let context = GpuContext::new().unwrap();
    let executor = GpuModelExecutor::new(&context).unwrap();
    let operation = plan(source, &operation).unwrap();
    let expected = evaluate_reference(&operation).unwrap();
    let result = executor
        .evaluate(&context, &operation)
        .unwrap()
        .finish(&context)
        .unwrap();
    assert_eq!(result.mesh(), &expected);
    expected
}

#[test]
fn actual_gpu_constructs_solved_local_support_row() {
    let source = fixture(include_str!(
        "../../../docs/examples/partial-row-insert-source.obj"
    ));
    let mesh = compare(
        &source,
        Operation::SolvedPartialQuadStripInsert {
            faces: source.faces.keys().copied().collect(),
            params: solved_partial_quad_strip_insert::Params {
                boundary_anchor: [0., 0., 0.],
                anchor_tolerance: 0.0001,
                max_distance: 0.1,
            },
        },
    );
    assert_eq!(mesh.faces.len(), 4);
    assert_eq!(mesh.vertices.len(), source.vertices.len() + 2);
    for (id, point) in &source.vertices {
        assert_eq!(mesh.vertices[id], *point);
    }
}

#[test]
fn actual_gpu_constructs_solved_strip_termination() {
    let source = fixture(include_str!(
        "../../../docs/examples/partial-strip-source.obj"
    ));
    let mesh = compare(
        &source,
        Operation::SolvedPartialQuadStripRemove {
            faces: source.faces.keys().copied().collect(),
            params: Box::new(solved_partial_quad_strip_remove::Params {
                boundary_anchor: [0.; 3],
                anchor_tolerance: 0.0001,
                row: (1..5).map(|x| [x as f32, 2., 0.]).collect(),
                iterations: 512,
                tolerance: 0.00001,
                max_distance: 0.1,
            }),
        },
    );
    assert_eq!(mesh.faces.len(), 18);
    assert_eq!(mesh.vertices.len(), 28);
}

#[test]
fn actual_gpu_relocates_pole_pair_without_moving_vertices() {
    let source = fixture(include_str!(
        "../../../docs/examples/pole-relocate-source.obj"
    ));
    let selected = queries::evaluate(
        &source,
        &queries::Query::EdgeBounds {
            min: [-0.151, 0.999, -0.001],
            max: [1.142, 1.351, 0.001],
            mode: queries::BoundsMode::Contained,
        },
    )
    .unwrap();
    assert_eq!(selected.edges.len(), 1);
    let mesh = compare(
        &source,
        Operation::QuadPoleRelocate {
            edge: selected.edges[0],
            rotation: 1,
            max_distance: 0.01,
        },
    );
    assert_eq!(mesh.vertices, source.vertices);
    assert_eq!(mesh.faces.len(), source.faces.len());
    assert_eq!(mesh.edges.len(), source.edges.len());
}
