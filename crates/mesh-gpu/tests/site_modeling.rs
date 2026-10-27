use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{
    game::{GameOperation, HeightfieldDiagonal, Surface},
    *,
};
use serde_json::json;
#[test]
fn actual_gpu_site_grade_concave_footprint_rounded_profile_and_junction_match_reference() {
    let ctx = GpuContext::new().unwrap();
    eprintln!("actual GPU adapter: {:?}", ctx.adapter_info());
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let p = plan(
        &PolyMesh::default(),
        &Operation::Game(GameOperation::Create {
            surface: Surface::Heightfield {
                size: [12., 12.],
                divisions: [2, 2],
                heights: vec![0.; 9],
                diagonal: HeightfieldDiagonal::SouthwestNortheast,
                base: None,
            },
            origin: [0.; 3],
            material: 2,
        }),
    )
    .unwrap();
    let source = evaluate_reference(&p).unwrap();
    let faces = p.output_roles["top"].clone();
    let params = [
        (
            "terrain_grade",
            json!({"footprint":[[-0.5,-0.5],[0.5,-0.5],[0.5,0.5],[-0.5,0.5]],"transition":[[-1.5,-1.5],[1.5,-1.5],[1.5,1.5],[-1.5,1.5]],"plane":[0.2,0,0],"max_displacement":1}),
        ),
        (
            "terrain_footprint",
            json!({"footprint":[[-1.5,-1.5],[1.5,-1.5],[1.5,1.5],[0.5,1.5],[0.5,0.5],[-1.5,0.5]],"top_plane":[1,0.02,0],"vertical_offset":3,"material":3}),
        ),
        (
            "terrain_network",
            json!({"nodes":[{"point":[-3,-2],"width":1,"turn":null},{"point":[0,-2],"width":1.2,"turn":{"radius":1.25,"segments":4}},{"point":[0,2],"width":1.6,"turn":null}],"edges":[[0,1],[1,2]],"profile":[{"fraction":-1,"height":0},{"fraction":0,"height":0.05},{"fraction":1,"height":0}],"vertical_offset":0.3,"thickness":0.12,"junction":null}),
        ),
        (
            "terrain_network",
            json!({"nodes":[{"point":[0,0],"width":0.7,"turn":null},{"point":[-3,-3],"width":0.7,"turn":null},{"point":[3,-3],"width":1,"turn":null},{"point":[0,4],"width":0.8,"turn":null}],"edges":[[0,1],[0,2],[0,3]],"profile":[{"fraction":-1,"height":0.15},{"fraction":-0.6,"height":0},{"fraction":0,"height":0},{"fraction":0.6,"height":0},{"fraction":1,"height":0.15}],"vertical_offset":0.2,"thickness":0.08,"junction":{"radius":1}}),
        ),
    ];
    for (kind, params) in params {
        let operation: Operation = serde_json::from_value(
            json!({"kind":kind,"parameters":{"faces":faces,"params":params}}),
        )
        .unwrap();
        let p = plan(&source, &operation).unwrap();
        let reference = evaluate_reference(&p).unwrap();
        let actual = gpu.evaluate(&ctx, &p).unwrap().finish(&ctx).unwrap();
        assert_eq!(actual.mesh(), &reference, "{kind}");
    }
}
