//! CPU reference tests for independent curve-driven instance recipes.
use mesh_document::{
    Executor,
    local_parts::{AssetDocument, Command},
};
use mesh_model::{OperationPlan, PolyMesh};
use serde_json::{Value, json};
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "curve-asset-pattern-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> Result<PolyMesh, String> {
        mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn command(v: Value) -> Command {
    serde_json::from_value(v).unwrap()
}
fn lit(v: f64) -> Value {
    json!({"kind":"literal","value":v})
}
fn reference(n: &str) -> Value {
    json!({"kind":"reference","name":n})
}
fn frame() -> Value {
    json!({"translation":[0,0,0],"rotation":[[1,0,0],[0,1,0],[0,0,1]]})
}
fn part(name: &str) -> Command {
    let steps = if name == "track" {
        json!([
            {"name":"route","action":{"kind":"define_path","points":[[0,0,0],[2,0,0],[2,{"parameter":"length","scale":1,"offset":0},0]]}},
            {"name":"cubic","action":{"kind":"define_curve","spans":[{"control_points":[[0,0,0],[1,0,0],[2,1,0],[3,1,0]],"segments":8}]}},
            {"name":"body","action":{"kind":"box","size":[0.1,0.1,0.1]}}
        ])
    } else {
        json!([{"name":"body","action":{"kind":"box","size":[0.1,0.1,0.1]}}])
    };
    command(
        json!({"command":"define_part","name":name,"program":{"version":1,"parameters":{"length":{"value":2.,"min":0.5,"max":10.}},"steps":steps}}),
    )
}
fn pattern() -> Value {
    json!({"name":"posts","part":"post","base_frame":frame(),"tolerance":1e-6,"pattern":{"kind":"path","resource":{"part":"track","name":"route","kind":"path"},"distribution":{"kind":"count","count":lit(3.)},"start_margin":lit(0.5),"end_margin":lit(0.5),"anchor":[0,0,0],"source_forward":[1,0,0],"source_up":[0,0,1],"target_up":[0,0,1],"orientation":"fixed_up","roll":lit(0.)}})
}
fn set(p: Value) -> Command {
    command(json!({"command":"set_patterns","patterns":[p]}))
}
fn setup() -> AssetDocument {
    let mut a = AssetDocument::new().unwrap();
    a.apply(
        0,
        "create",
        vec![part("post"), part("track"), part("fixed"), set(pattern())],
        &mut Reference,
    )
    .unwrap();
    a
}
fn near(a: [f64; 3], b: [f64; 3]) {
    for i in 0..3 {
        assert!((a[i] - b[i]).abs() < 1e-12);
    }
}
#[test]
fn same_batch_named_resources_stations_and_distinct_source_mesh_identity() {
    let mut a = setup();
    let r = a.inspect_path_pattern(1, "posts").unwrap();
    assert_eq!(r.entity_scope, "published_asset");
    assert_eq!(r.length, 4.);
    assert_eq!(r.source_document_id, a.part("track").unwrap().id());
    assert_eq!(r.instance_document_id, a.part("post").unwrap().id());
    for (s, p) in r
        .stations
        .iter()
        .zip([[0.5, 0., 0.], [2., 0., 0.], [2., 1.5, 0.]])
    {
        near(s.position, p);
    }
    assert_eq!(r.stations[1].tangent, [1., 0., 0.]);
    assert_eq!(r.stations[2].tangent, [0., 1., 0.]);
    assert_eq!(r.stations[2].frame.rotation.map(|r| r[0]), [0., 1., 0.]);
    assert_eq!(a.inspect().pattern_membership["posts[2]"].index, vec![2]);
    assert_eq!(a.resolve().unwrap().parts.len(), 3);
    let mut transformed = pattern();
    transformed["pattern"]["resource"]["frame"] =
        json!({"translation":[3,4,0],"rotation":[[0,-1,0],[1,0,0],[0,0,1]]});
    transformed["base_frame"]["translation"] = json!([0.25, 0, 0]);
    transformed["pattern"]["anchor"] = json!([0.25, 0, 0]);
    let preview = a.preview(1, vec![set(transformed)], &mut Reference);
    assert!(preview.valid, "{:?}", preview.diagnostic);
    let changes = preview.changes.unwrap();
    for (s, p) in changes.path_patterns["posts"].stations.iter().zip([
        [3., 4.5, 0.],
        [3., 6., 0.],
        [1.5, 6., 0.],
    ]) {
        near(s.position, p);
        near(s.frame.translation.map(f64::from), p);
    }
    assert_eq!(
        changes.path_patterns["posts"].stations[2].tangent,
        [-1., 0., 0.]
    );
    let mut p = pattern();
    p["pattern"]["resource"]["kind"] = json!("curve");
    p["pattern"]["resource"]["name"] = json!("cubic");
    a.apply(1, "cubic", vec![set(p)], &mut Reference).unwrap();
    let r = a.inspect_path_pattern(2, "posts").unwrap();
    assert!(r.length > 3.);
    assert_eq!(r.stations.len(), 3);
    assert!(a.inspect_path_pattern(1, "posts").is_err());
}
#[test]
fn shared_resource_edits_regenerate_placements_only_and_preview_is_private() {
    let mut a = setup();
    let mut p = pattern();
    p["pattern"]["distribution"] = json!({"kind":"spacing","spacing":reference("spacing")});
    let definition = command(
        json!({"command":"set_parametric","definition":{"parameters":{"length":{"value":2.,"min":0.5,"max":10.},"spacing":{"value":1.,"min":0.1,"max":5.}},"derived":{},"bindings":[{"kind":"part_parameter","part":"track","parameter":"length","value":reference("length")}]}}),
    );
    a.apply(1, "bind", vec![definition, set(p)], &mut Reference)
        .unwrap();
    let post = a.part("post").unwrap().to_json().unwrap();
    let fixed = a.part("fixed").unwrap().to_json().unwrap();
    let before = a.to_json().unwrap();
    let edit =
        command(json!({"command":"set_asset_parameters","values":{"length":4.,"spacing":0.75}}));
    let preview = a.preview(2, vec![edit.clone()], &mut Reference);
    assert!(preview.valid, "{:?}", preview.diagnostic);
    let changes = preview.changes.unwrap();
    assert_eq!(changes.affected_parts, vec!["track"]);
    assert!(!changes.added_instances.is_empty());
    let r = &changes.path_patterns["posts"];
    assert_eq!(r.entity_scope, "unpublished_asset_candidate");
    assert_eq!(r.length, 6.);
    assert_eq!(r.stations.len(), 7);
    assert_eq!(r.source_revision, 2);
    assert_eq!(a.to_json().unwrap(), before);
    let receipt = a
        .apply(2, "edit", vec![edit.clone()], &mut Reference)
        .unwrap();
    assert_eq!(receipt.parts.keys().collect::<Vec<_>>(), vec!["track"]);
    assert_eq!(
        a.inspect_path_pattern(3, "posts").unwrap().stations.len(),
        7
    );
    assert_eq!(a.part("post").unwrap().to_json().unwrap(), post);
    assert_eq!(a.part("fixed").unwrap().to_json().unwrap(), fixed);
    assert!(
        a.apply(0, "edit", vec![edit], &mut Reference)
            .unwrap()
            .replayed
    );
    a.undo(3).unwrap();
    assert_eq!(a.inspect_path_pattern(4, "posts").unwrap().length, 4.);
    a.redo(4).unwrap();
    assert_eq!(a.inspect_path_pattern(5, "posts").unwrap().length, 6.);
}
#[test]
fn invalid_resource_counts_frames_and_aggregate_budgets_rollback() {
    let mut a = setup();
    let before = a.to_json().unwrap();
    let mut bads = vec![];
    for key in ["part", "name"] {
        let mut p = pattern();
        p["pattern"]["resource"][key] = json!("missing");
        bads.push(p);
    }
    for n in [1.5, 1025.] {
        let mut p = pattern();
        p["pattern"]["distribution"]["count"] = lit(n);
        bads.push(p);
    }
    let mut p = pattern();
    p["pattern"]["start_margin"] = lit(4.);
    bads.push(p);
    let mut p = pattern();
    p["pattern"]["target_up"] = json!([1, 0, 0]);
    bads.push(p);
    let mut p = pattern();
    p["pattern"]["distribution"] = json!({"kind":"spacing","spacing":lit(1e-9)});
    bads.push(p);
    for (i, p) in bads.into_iter().enumerate() {
        let preview = a.preview(1, vec![set(p.clone())], &mut Reference);
        assert!(!preview.valid);
        if i < 2 {
            assert!(preview.diagnostic.unwrap().part.is_some());
        }
        assert!(
            a.apply(1, format!("bad{i}"), vec![set(p)], &mut Reference)
                .is_err()
        );
        assert_eq!(a.to_json().unwrap(), before);
    }
    let mut p = pattern();
    p["pattern"]["distribution"]["count"] = lit(1024.);
    let other = command(
        json!({"command":"set_instances","instances":[{"name":"fixed","part":"fixed","placement":{"kind":"frame","frame":frame()}}]}),
    );
    assert!(!a.preview(1, vec![set(p), other], &mut Reference).valid);
    let binding = command(
        json!({"command":"set_parametric","definition":{"parameters":{},"derived":{},"bindings":[{"kind":"instance_translation","instance":"posts[2]","value":[lit(0.),lit(0.),lit(0.)],"tolerance":1e-6}]}}),
    );
    assert!(!a.preview(1, vec![binding], &mut Reference).valid);
    assert_eq!(a.to_json().unwrap(), before);
}
fn rechecksum(value: &mut Value) {
    // Native payloads retain typed recipes and receipts, while embedded document
    // checkpoints remain JSON Values. Reproduce that same f32 serialization
    // boundary before hashing a deliberately edited payload.
    for record in value["payload"]["records"].as_array_mut().unwrap() {
        for recipe in record["recipes"].as_array_mut().unwrap() {
            let plan: OperationPlan = serde_json::from_value(recipe["plan"].clone()).unwrap();
            recipe["plan"] = serde_json::to_value(plan).unwrap();
            let output: PolyMesh = serde_json::from_value(recipe["output"].clone()).unwrap();
            recipe["output"] = serde_json::to_value(output).unwrap();
        }
        let receipt: mesh_document::local_parts::Receipt =
            serde_json::from_value(record["receipt"].clone()).unwrap();
        record["receipt"] = serde_json::to_value(receipt).unwrap();
    }
    let bytes = serde_json::to_vec(&value["payload"]).unwrap();
    let hash = bytes.iter().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
    });
    value["checksum"] = json!(format!("fnv1a64:{hash:016x}"));
}
#[test]
fn native_capability_history_tamper_detection_and_backward_loading() {
    let mut a = setup();
    let text = a.to_json().unwrap();
    let b = AssetDocument::from_json(&text).unwrap();
    assert_eq!(b.to_json().unwrap(), text);
    assert_eq!(
        a.inspect_path_pattern(1, "posts").unwrap(),
        b.inspect_path_pattern(1, "posts").unwrap()
    );
    a.undo(1).unwrap();
    let history = a.to_json().unwrap();
    assert!(history.contains("curve_asset_patterns_v1"));
    let mut missing: Value = serde_json::from_str(&history).unwrap();
    missing["payload"]["required_capabilities"]
        .as_array_mut()
        .unwrap()
        .retain(|c| c != "curve_asset_patterns_v1");
    rechecksum(&mut missing);
    let error = AssetDocument::from_json(&missing.to_string())
        .err()
        .unwrap()
        .to_string();
    assert!(
        error.contains("curve_asset_patterns_v1"),
        "unexpected native error: {error}"
    );
    let mut tampered: Value = serde_json::from_str(&text).unwrap();
    let snapshots = tampered["payload"]["snapshots"].as_array_mut().unwrap();
    let s = snapshots
        .iter_mut()
        .find(|s| !s["instances"].as_array().unwrap().is_empty())
        .unwrap();
    s["instances"][0]["placement"]["frame"]["translation"][0] = json!(0.75);
    rechecksum(&mut tampered);
    let error = AssetDocument::from_json(&tampered.to_string())
        .err()
        .unwrap()
        .to_string();
    assert!(
        error.contains("native asset bindings differ"),
        "unexpected native error: {error}"
    );
    let mut old = AssetDocument::new().unwrap();
    old.apply(0, "old", vec![part("post")], &mut Reference)
        .unwrap();
    let text = old.to_json().unwrap();
    assert!(!text.contains("curve_asset_patterns_v1"));
    assert_eq!(
        AssetDocument::from_json(&text).unwrap().to_json().unwrap(),
        text
    );
}
