//! Intentional part overlap belongs in an assembly; mesh rejection stays atomic.
use super::common;
use serde_json::{Value, json};
use std::fs;

fn two_boxes(second_origin: [f64; 3]) -> Value {
    let surface = json!({"kind":"segmented_box","size":[2,2,2],"divisions":[1,1,1]});
    json!({"version":1,"parameters":{},"steps":[
        {"name":"first","action":{"kind":"game_surface","surface":surface,"origin":[0,0,0],"material":0}},
        {"name":"second","action":{"kind":"game_surface","surface":surface,"origin":second_origin,"material":1}}
    ]})
}

fn define(id: &str, program: Value) -> Value {
    json!({"command":"apply","request_id":id,"expected_revision":0,"commands":[{"command":"define_program","program":program}]})
}

#[test]
fn reference_overlap_diagnostic_preserves_geometry_and_routes_separate_parts() {
    let directory = std::env::temp_dir().join(format!(
        "asset-trial-diagnostic-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&directory).unwrap();
    let export_path = directory.join("overlapping-parts.glb");
    let identity = json!([[1, 0, 0], [0, 1, 0], [0, 0, 1]]);
    // Staging is source storage only: the second instance retains [1, .25, .5].
    let original_placement = [1., 0.25, 0.5];
    let assembly = json!({
        "parts":[
            {"name":"first","selection":"first.faces","pivot":[0,0,0]},
            {"name":"second","selection":"second.faces","pivot":[8,0,0]}
        ],
        "instances":[
            {"name":"first","part":"first","placement":{"kind":"frame","frame":{"translation":[0,0,0],"rotation":identity}}},
            {"name":"second","part":"second","placement":{"kind":"frame","frame":{"translation":original_placement,"rotation":identity}}}
        ]
    });
    let requests = [
        json!({"command":"get_mesh"}),
        define("overlapping-mesh", two_boxes(original_placement)),
        json!({"command":"get_mesh"}),
        define("staged-sources", two_boxes([8., 0., 0.])),
        json!({"command":"get_mesh"}),
        json!({"command":"assemble","assembly":assembly}),
        json!({"command":"export_assembly_glb","path":export_path,"assembly":assembly}),
        json!({"command":"inspect_assembly_clearance","assembly":assembly,"params":{"pairs":[{"first":"first","second":"second","minimum_clearance":0}]}}),
        json!({"command":"get_mesh"}),
    ];
    let output = common::run_jsonl(true, &requests);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let responses: Vec<Value> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(responses.len(), requests.len());
    for (index, response) in responses.iter().enumerate() {
        assert_eq!(
            response["ok"],
            index != 1,
            "{}: {response}",
            requests[index]
        );
    }
    let rejection = &responses[1];
    assert_eq!(rejection["revision"], 0);
    assert!(rejection["error"].as_str().unwrap().contains("second"));
    let diagnostic = &rejection["diagnostic"];
    assert_eq!(diagnostic["code"], "program_failed");
    assert_eq!(diagnostic["step"], "second");
    let cause = &diagnostic["cause"];
    assert_eq!(cause["code"], "geometric_intersection");
    assert_eq!(
        cause["condition"],
        "surface contact outside shared topology"
    );
    assert_eq!(cause["entity_scope"], "unpublished_candidate");
    assert!(!cause["intersections"].as_array().unwrap().is_empty());
    let remedy = cause["remedy"].as_str().unwrap();
    for guidance in [
        "unintended collisions",
        "intentionally overlapping separate parts",
        "nonintersecting source parts",
        "assemble/export_assembly_glb",
        "preserve the original authored placements",
        "connected mesh",
        "integrated or Boolean modeling",
        "do not relax tolerances or automatically retry",
    ] {
        assert!(remedy.contains(guidance), "{remedy}");
    }
    assert_eq!(responses[0]["result"], responses[2]["result"]);
    assert_eq!(responses[4]["result"], responses[8]["result"]);
    let resolved = &responses[5]["result"]["assembly"];
    assert_eq!(
        resolved["instances"][1]["frame"]["translation"],
        json!(original_placement)
    );
    for name in ["first", "second"] {
        let vertices = resolved["parts"][name]["mesh"]["vertices"]
            .as_object()
            .unwrap();
        for axis in 0..3 {
            let lower = vertices
                .values()
                .map(|p| p[axis].as_f64().unwrap())
                .fold(f64::INFINITY, f64::min);
            let upper = vertices
                .values()
                .map(|p| p[axis].as_f64().unwrap())
                .fold(f64::NEG_INFINITY, f64::max);
            assert_eq!([lower, upper], [-1., 1.], "{name} axis {axis}");
        }
    }
    let clearance = &responses[7]["result"]["report"];
    assert_eq!(clearance["all_clear"], false);
    assert_eq!(clearance["pairs"][0]["classification"], "surface_contact");
    assert_eq!(clearance["pairs"][0]["clearance_pass"], false);
    // Inspect the exported instance transform as well as the read-only assembly.
    let bytes = fs::read(&export_path).unwrap();
    assert_eq!(&bytes[..4], b"glTF");
    let json_length = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let gltf: Value = serde_json::from_slice(&bytes[20..20 + json_length]).unwrap();
    let second = gltf["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["name"] == "second")
        .unwrap();
    assert_eq!(
        second["matrix"],
        json!([
            1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 1., 0.25, 0.5, 1.
        ])
    );
    fs::remove_dir_all(directory).unwrap();
}
