//! Configured executor coverage for source-anchored binary64 quad shells.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{
    Operation, PolyMesh, Primitive,
    precise::{self, PreciseMeshV1, PreciseQuadShellParams},
    variable_shell::ShellPlacement,
};

fn fixture() -> PreciseMeshV1 {
    let legacy = mesh_model::evaluate_reference(
        &mesh_model::plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Plane { size: [3.; 2] }),
        )
        .unwrap(),
    )
    .unwrap();
    let mut source = PreciseMeshV1::from(&legacy);
    for p in source.vertices.values_mut() {
        let old = *p;
        *p = [
            old[0] + 0.23 * old[2] + 2.4175721600259523,
            4.44551924711307 + 0.31 * old[0] + old[1],
            old[2] + 0.17 * old[0],
        ];
    }
    source
}
fn check(ctx: Option<&GpuContext>) {
    let source = fixture();
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    for thickness in [0.1, 0.12] {
        let plan = precise::plan_quad_shell(
            &source,
            &faces,
            &PreciseQuadShellParams {
                thickness,
                placement: ShellPlacement::Centered,
                weights: vec![],
            },
        )
        .unwrap();
        let expected = precise::execute_reference(&plan).unwrap();
        let actual = if let Some(ctx) = ctx {
            let executor = GpuModelExecutor::new(ctx).unwrap();
            let (mesh, stats) = executor.execute_precise_with_stats(ctx, &plan).unwrap();
            assert_eq!(stats.constructed_vertices, plan.positions.len());
            assert!(stats.output_bytes > 0);
            mesh
        } else {
            expected.clone()
        };
        assert_eq!(
            serde_json::to_vec(&expected).unwrap(),
            serde_json::to_vec(&actual).unwrap()
        );
        for (&a, &b) in plan.vertex_roles["front"]
            .iter()
            .zip(&plan.vertex_roles["back"])
        {
            let d = (0..3)
                .map(|k| (actual.vertices[&a][k] - actual.vertices[&b][k]).powi(2))
                .sum::<f64>()
                .sqrt();
            assert!((d - thickness).abs() < 1e-12);
        }
        assert_eq!(actual.faces.len(), 6);
        assert!(actual.faces.values().all(|f| f.vertices.len() == 4));
    }
}
#[test]
fn precise_shell_reference_executor() {
    check(None)
}
#[test]
fn precise_shell_actual_gpu_matches_reference() {
    let ctx = GpuContext::new().unwrap();
    eprintln!("precise shell actual adapter: {:?}", ctx.adapter_info());
    check(Some(&ctx));
}
