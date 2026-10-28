use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{
    game::{GameOperation, HeightfieldDiagonal, Surface},
    *,
};
use serde_json::json;
#[test]
fn actual_gpu_site_access_four_operations_match_reference() {
    let ctx = GpuContext::new().unwrap();
    eprintln!("actual GPU adapter: {:?}", ctx.adapter_info());
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let p = plan(
        &PolyMesh::default(),
        &Operation::Game(GameOperation::Create {
            surface: Surface::Heightfield {
                size: [8., 8.],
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
    let contracts: serde_json::Value = serde_json::from_str(include_str!(
        "../../mesh-document/src/operation-contracts.json"
    ))
    .unwrap();
    for kind in [
        "terrain_corridor",
        "terrain_earthwork",
        "retaining_wall",
        "stairs",
    ] {
        let mut parameters = contracts[kind]["example"]["parameters"].clone();
        if kind != "stairs" {
            parameters["faces"] = json!(p.output_roles["top"]);
        }
        let op: Operation =
            serde_json::from_value(json!({"kind":kind,"parameters":parameters})).unwrap();
        let empty = PolyMesh::default();
        let input = if kind == "stairs" { &empty } else { &source };
        let p = plan(input, &op).unwrap();
        let expected = evaluate_reference(&p).unwrap();
        let actual = gpu.evaluate(&ctx, &p).unwrap().finish(&ctx).unwrap();
        assert_eq!(actual.mesh(), &expected, "{kind}");
        assert!(!p.output_roles["faces"].is_empty());
    }
}
