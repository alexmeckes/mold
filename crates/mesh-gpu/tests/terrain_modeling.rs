use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{
    game::{GameOperation, HeightfieldDiagonal, Surface},
    terrain_strip::TerrainStripParams,
    *,
};
#[test]
fn actual_gpu_heightfield_and_cross_triangle_strip_match_reference() {
    let ctx = GpuContext::new().unwrap();
    eprintln!("actual GPU adapter: {:?}", ctx.adapter_info());
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let evaluate = |p: &OperationPlan| {
        let reference = evaluate_reference(p).unwrap();
        let result = gpu.evaluate(&ctx, p).unwrap().finish(&ctx).unwrap();
        assert_eq!(result.mesh(), &reference);
        reference
    };
    for diagonal in [
        HeightfieldDiagonal::SouthwestNortheast,
        HeightfieldDiagonal::SoutheastNorthwest,
    ] {
        let p = plan(
            &PolyMesh::default(),
            &Operation::Game(GameOperation::Create {
                surface: Surface::Heightfield {
                    size: [4., 4.],
                    divisions: [2, 2],
                    heights: vec![0., 0.5, 0., 0., 1., 0., 0., 0.5, 0.],
                    diagonal,
                    base: Some(-1.),
                },
                origin: [0.; 3],
                material: 2,
            }),
        )
        .unwrap();
        let terrain = evaluate(&p);
        let strip = plan(
            &terrain,
            &Operation::TerrainStrip {
                faces: p.output_roles["top"].clone(),
                params: TerrainStripParams {
                    path: vec![[-1.5, 0.2], [1.5, 0.2]],
                    width: 0.4,
                    thickness: Some(0.1),
                    vertical_offset: 0.15,
                    miter_limit: 4.,
                },
            },
        )
        .unwrap();
        evaluate(&strip);
    }
}
