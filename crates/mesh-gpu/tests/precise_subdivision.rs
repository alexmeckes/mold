//! Actual configured-adapter evidence for precise binary-crease subdivision.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::precise::{self, PreciseMeshV1};
use mesh_model::{FaceShading, Operation, PolyMesh, Primitive};

fn cube() -> PreciseMeshV1 {
    let legacy = mesh_model::evaluate_reference(
        &mesh_model::plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    let mut source = PreciseMeshV1::from(&legacy);
    for (&id, face) in &mut source.faces {
        face.material = 17;
        face.shading = FaceShading::Smooth;
        source.game_attributes.uv1.insert(
            id,
            face.corner_uvs
                .iter()
                .map(|p| [p[0] + 2., p[1] + 3.])
                .collect(),
        );
        source.game_attributes.colors.insert(
            id,
            face.corner_uvs
                .iter()
                .map(|p| [p[0], p[1], 0.25, 1.])
                .collect(),
        );
    }
    let edge = source.edges.values_mut().next().unwrap();
    edge.seam = true;
    edge.crease = 1.;
    source
}

fn compare_payload_bits(expected: &PreciseMeshV1, actual: &PreciseMeshV1) {
    assert_eq!(expected.vertices.len(), actual.vertices.len());
    for (id, point) in &expected.vertices {
        assert_eq!(
            point.map(f64::to_bits),
            actual.vertices[id].map(f64::to_bits)
        );
    }
    // Round-trip decimal serialization retains every finite f32/f64 bit,
    // including signed zero, and covers all face/edge/attribute metadata.
    assert_eq!(
        serde_json::to_vec(expected).unwrap(),
        serde_json::to_vec(actual).unwrap()
    );
}

fn check_fields(mesh: &PreciseMeshV1) {
    for (id, face) in &mesh.faces {
        assert_eq!(face.material, 17);
        assert_eq!(face.shading, FaceShading::Smooth);
        for (i, uv) in face.corner_uvs.iter().enumerate() {
            assert_eq!(mesh.game_attributes.uv1[id][i], [uv[0] + 2., uv[1] + 3.]);
            assert_eq!(mesh.game_attributes.colors[id][i], [uv[0], uv[1], 0.25, 1.]);
        }
    }
}

#[test]
fn actual_gpu_two_precise_subdivisions_match_reference_and_analytical_cube() {
    let ctx = GpuContext::new().unwrap();
    eprintln!(
        "precise subdivision actual adapter: {:?}",
        ctx.adapter_info()
    );
    let executor = GpuModelExecutor::new(&ctx).unwrap();
    let original = cube();
    let mut source = original.clone();
    for level in 1..=2 {
        let faces = source.faces.keys().copied().collect();
        let plan = precise::plan(&source, &Operation::Subdivide { faces }).unwrap();
        assert!(
            plan.positions
                .iter()
                .any(|r| r.residual.iter().any(|&x| x != 0.) && r.offset.iter().any(|&x| x != 0.))
        );
        let expected = precise::execute_reference(&plan).unwrap();
        let (actual, stats) = executor.execute_precise_with_stats(&ctx, &plan).unwrap();
        compare_payload_bits(&expected, &actual);
        check_fields(&actual);
        assert_eq!(stats.constructed_vertices, plan.positions.len());
        assert_eq!(
            stats.geometry_readback_bytes,
            (plan.positions.len() * 24) as u64
        );
        assert!(stats.plan_bytes > 0 && stats.output_bytes > 0);
        let (vertices, faces, edges, sharp_children) = if level == 1 {
            (26, 24, 48, 2)
        } else {
            (98, 96, 192, 4)
        };
        assert_eq!(actual.vertices.len(), vertices);
        assert_eq!(actual.faces.len(), faces);
        assert_eq!(actual.edges.len(), edges);
        assert_eq!(
            actual
                .edges
                .values()
                .filter(|e| e.seam && e.crease == 1.)
                .count(),
            sharp_children
        );
        if level == 1 {
            // One isolated hard edge is a dart: both endpoint vertex masks
            // retain the ordinary valence-three Catmull-Clark corner stencil.
            for (id, point) in &original.vertices {
                for (k, &coordinate) in point.iter().enumerate() {
                    assert!((actual.vertices[id][k] - coordinate * (5. / 9.)).abs() < 1e-14);
                }
            }
        } else {
            assert!(
                actual
                    .vertices
                    .values()
                    .flatten()
                    .any(|&x| x.to_bits() != f64::from(x as f32).to_bits())
            );
        }
        precise::validate(&actual).unwrap();
        source = actual;
    }
    assert_eq!(original, cube());
}

#[test]
fn partial_precise_component_rejects_before_gpu_execution() {
    let source = cube();
    let faces = vec![*source.faces.keys().next().unwrap()];
    let error = precise::plan(&source, &Operation::Subdivide { faces }).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("complete vertex-connected components")
    );
    assert_eq!(source, cube());
}
