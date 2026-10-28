use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;
use serde_json::json;

#[test]
fn actual_gpu_building_shell_constructors_match_reference() {
    let ctx = GpuContext::new().unwrap();
    eprintln!("actual GPU adapter: {:?}", ctx.adapter_info());
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let contracts: serde_json::Value = serde_json::from_str(include_str!(
        "../../mesh-document/src/operation-contracts.json"
    ))
    .unwrap();
    let mut cases = Vec::new();
    cases.push((
        "wall_path",
        contracts["wall_path"]["example"]["parameters"].clone(),
    ));
    for style in ["shed", "gable", "hip"] {
        let mut p = contracts["building_roof"]["example"]["parameters"].clone();
        p["params"]["style"] = json!(style);
        p["params"]["footprint"] = json!({"kind":"rectangle","min":[0.,0.],"size":[8.,6.]});
        cases.push(("building_roof", p));
    }
    cases.push(("building_roof",json!({"params":{"footprint":{"kind":"joined_wings","min":[0.,0.],"main_length":8.,"main_depth":4.,"wing_width":3.,"wing_length":7.},"style":"gable","eave_height":3.,"pitch":0.5,"thickness":0.25,"overhang":0.25,"material":2}})));
    for turn in ["left_quarter", "right_quarter", "left_half", "right_half"] {
        let mut p = contracts["stair_flights"]["example"]["parameters"].clone();
        p["params"]["turn"] = json!(turn);
        cases.push(("stair_flights", p));
    }
    for (kind, parameters) in cases {
        let joined = parameters["params"]["footprint"]["kind"] == "joined_wings";
        let op: Operation =
            serde_json::from_value(json!({"kind":kind,"parameters":parameters})).unwrap();
        eprintln!("checking actual GPU case: {op:?}");
        let p = plan(&PolyMesh::default(), &op).unwrap();
        let reference = evaluate_reference(&p).unwrap();
        let actual = gpu.evaluate(&ctx, &p).unwrap().finish(&ctx).unwrap();
        assert_eq!(actual.mesh(), &reference, "{op:?}");
        assert!(!p.output_roles["faces"].is_empty());
        if joined {
            assert!(!p.edge_roles["ridges"].is_empty());
            assert!(!p.edge_roles["valleys"].is_empty());
        }
        if kind == "wall_path" {
            assert!(!p.output_roles["reveals"].is_empty());
        }
    }
}
