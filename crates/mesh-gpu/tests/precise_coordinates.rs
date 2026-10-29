//! Actual configured-adapter evidence for the explicit anchored recipe boundary.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::precise::{
    PreciseMeshV1, PreciseOperationPlanV1, PrecisePositionRecipeV1, execute_reference,
    validate_plan,
};
use mesh_model::{Operation, PolyMesh, Primitive, evaluate_reference, plan};

fn translated_plan(translation: f64) -> PreciseOperationPlanV1 {
    let legacy = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    let mut source = PreciseMeshV1::from(&legacy);
    for position in source.vertices.values_mut() {
        for coordinate in position {
            *coordinate += translation;
        }
    }
    let mut topology = source.clone();
    let positions = source
        .vertices
        .iter()
        .map(|(&vertex, &anchor)| {
            // Both operands are nonzero. The output must be the actual GPU sum,
            // with binary64 anchor decoding, rather than a precomputed world value.
            let residual = [1.0_f32, -0.02, 0.03];
            let offset = [f32::from_bits(0x3300_0000), 0.007, -0.011];
            let target =
                std::array::from_fn(|k| anchor[k] + f64::from(residual[k]) + f64::from(offset[k]));
            topology.vertices.insert(vertex, target);
            PrecisePositionRecipeV1 {
                vertex,
                anchor_vertex: vertex,
                anchor,
                residual,
                offset,
                target,
                max_error: 2e-8,
            }
        })
        .collect();
    PreciseOperationPlanV1 {
        authored_anchors: Default::default(),
        geometry_checks: vec![],
        audit: None,
        source,
        topology,
        positions,
        output_roles: Default::default(),
        vertex_roles: Default::default(),
        edge_roles: Default::default(),
        provenance: Default::default(),
    }
}

#[test]
fn actual_gpu_local_arithmetic_preserves_large_translation_and_matches_oracle() {
    let ctx = GpuContext::new().unwrap();
    eprintln!("precise v1 actual adapter: {:?}", ctx.adapter_info());
    let executor = GpuModelExecutor::new(&ctx).unwrap();
    for translation in [0., 1024.123456789] {
        let plan = translated_plan(translation);
        let source = plan.source.clone();
        // 1 + 2^-25 rounds to 1 in f32; the nonzero tail must survive on GPU.
        assert!(plan.positions.iter().all(|recipe| {
            mesh_model::precise::evaluate_residual_pair(recipe)[1][0] == f32::from_bits(0x3300_0000)
        }));
        let expected = execute_reference(&plan).unwrap();
        let (actual, stats) = executor.execute_precise_with_stats(&ctx, &plan).unwrap();
        assert_eq!(actual, expected);
        assert_eq!(plan.source, source);
        assert_eq!(stats.constructed_vertices, plan.positions.len());
        assert_eq!(
            stats.geometry_readback_bytes,
            (plan.positions.len() * 24) as u64
        );
        assert!(stats.plan_bytes > 0 && stats.output_bytes > 0);
        for recipe in &plan.positions {
            let actual_position = actual.vertices[&recipe.vertex];
            assert_ne!(actual_position, recipe.anchor);
            for (k, &value) in actual_position.iter().enumerate() {
                let sum = recipe.residual[k] + recipe.offset[k];
                let recovered_offset = sum - recipe.residual[k];
                let recovered_source = sum - recovered_offset;
                let error =
                    (recipe.residual[k] - recovered_source) + (recipe.offset[k] - recovered_offset);
                assert_eq!(
                    value.to_bits(),
                    (recipe.anchor[k] + (f64::from(sum) + f64::from(error))).to_bits()
                );
                assert!((value - recipe.target[k]).abs() <= recipe.max_error);
            }
        }
        assert!(
            plan.positions.iter().any(|recipe| (0..3).any(|k| {
                let rounded = recipe.residual[k] + recipe.offset[k];
                actual.vertices[&recipe.vertex][k].to_bits()
                    != (recipe.anchor[k] + f64::from(rounded)).to_bits()
            })),
            "GPU output must retain a nonzero addition compensation"
        );
        if translation > 0. {
            assert!(
                actual
                    .vertices
                    .values()
                    .flatten()
                    .any(|&value| { (f64::from(value as f32) - value).abs() > 2e-8 })
            );
        }
    }
}

#[test]
fn actual_gpu_rejects_invalid_precise_representations_before_publication() {
    let ctx = GpuContext::new().unwrap();
    let executor = GpuModelExecutor::new(&ctx).unwrap();
    let valid = translated_plan(0.);
    let mut invalid = Vec::new();
    let mut p = valid.clone();
    p.positions.push(p.positions[0].clone());
    invalid.push(p);
    let mut p = valid.clone();
    p.positions.pop();
    invalid.push(p);
    let mut p = valid.clone();
    p.positions[0].anchor[0] += 0.5;
    invalid.push(p);
    let mut p = valid.clone();
    p.positions[0].offset[0] = f32::NAN;
    invalid.push(p);
    let mut p = valid.clone();
    p.positions[0].target[0] += 1.;
    invalid.push(p);
    for plan in invalid {
        assert!(validate_plan(&plan).is_err());
        assert!(executor.execute_precise(&ctx, &plan).is_err());
    }
}
