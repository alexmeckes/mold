//! Real-device publication of attributed and creased bevel/fillet plans.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;

#[test]
fn attributed_crease_rounding_matches_reference_on_actual_gpu() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let mut source = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [4.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    for (&id, face) in &source.faces {
        source
            .game_attributes
            .uv1
            .insert(id, face.corner_uvs.clone());
        source
            .game_attributes
            .colors
            .insert(id, vec![[0.25, 0.5, 0.75, 1.]; face.vertices.len()]);
    }
    for (i, edge) in source.edges.values_mut().enumerate() {
        edge.seam = true;
        edge.crease = (i + 1) as f32 / 32.;
    }
    let edge = *source.edges.keys().next().unwrap();
    let all = source.edges.keys().copied().collect::<Vec<_>>();
    for operation in [
        Operation::Bevel { edge, width: 0.25 },
        Operation::BevelEdges {
            edges: vec![edge],
            width: 0.25,
        },
        Operation::ChamferNetwork {
            edges: vec![edge],
            width: 0.25,
        },
        Operation::FilletEdges {
            edges: vec![edge],
            radius: 0.25,
            segments: 4,
        },
        Operation::FilletNetwork {
            edges: all,
            radius: 0.25,
            segments: 4,
        },
    ] {
        let plan = plan(&source, &operation).unwrap();
        let expected = evaluate_reference(&plan).unwrap();
        let actual = gpu.evaluate(&ctx, &plan).unwrap().finish(&ctx).unwrap();
        assert_eq!(actual.mesh(), &expected);
        assert!(actual.stats().geometry_readback_bytes > 0);
        validate(actual.mesh()).unwrap();
        assert_eq!(
            actual.mesh().game_attributes.uv1.len(),
            actual.mesh().faces.len()
        );
        assert!(
            actual
                .mesh()
                .game_attributes
                .colors
                .values()
                .flatten()
                .all(|&c| c == [0.25, 0.5, 0.75, 1.])
        );
        if matches!(operation, Operation::FilletNetwork { .. }) {
            assert!(actual.mesh().edges.values().all(|e| e.crease == 0.));
        } else {
            assert_eq!(
                actual
                    .mesh()
                    .edges
                    .values()
                    .filter(|e| e.crease != 0.)
                    .count(),
                11
            );
        }
    }
}
