use mesh_document::{
    Executor,
    local_parts::{AssetDocument, Command},
};
use mesh_model::{OperationPlan, PolyMesh};
use serde_json::{Value, json};
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "analytic-clothoid-pattern-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> Result<PolyMesh, String> {
        mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn command(v: Value) -> Command {
    serde_json::from_value(v).unwrap()
}
fn lit(x: f64) -> Value {
    json!({"kind":"literal","value":x})
}
fn pattern() -> Value {
    json!({"name":"ties","part":"tie","base_frame":{"translation":[0.1,0,0],"rotation":[[1,0,0],[0,1,0],[0,0,1]]},"tolerance":1e-5,"pattern":{"kind":"path","resource":{"kind":"clothoid","part":"guide","name":"source","frame":{"translation":[3,4,1],"rotation":[[0,-1,0],[1,0,0],[0,0,1]]}},"distribution":{"kind":"count","count":lit(9.)},"start_margin":lit(0.),"end_margin":lit(0.),"anchor":[0.02,0,0],"source_forward":[1,0,0],"source_up":[0,0,1],"target_up":[0,0,1],"orientation":"fixed_up","roll":lit(0.2)}})
}
fn set(p: Value) -> Command {
    command(json!({"command":"set_patterns","patterns":[p]}))
}
fn setup() -> AssetDocument {
    let mut a = AssetDocument::new().unwrap();
    a.apply(0,"parts",vec![command(json!({"command":"define_part","name":"guide","program":{"version":1,"parameters":{},"steps":[{"name":"source","action":{"kind":"define_clothoid","start":[0,0,0],"start_direction":[1,0,0],"normal":[0,0,1],"length":2,"start_curvature":0.125,"end_curvature":0.125,"segments":8}},{"name":"derived","action":{"kind":"derive_path","path":"source","edit":{"kind":"trim","start":0.1,"end":1.9}}},{"name":"body","action":{"kind":"box","size":[0.1,0.1,0.1]}}]}})),command(json!({"command":"define_part","name":"tie","program":{"version":1,"parameters":{},"steps":[{"name":"body","action":{"kind":"box","size":[0.1,0.2,0.1]}}]}}))],&mut Reference).unwrap();
    a
}
#[test]
fn analytic_clothoid_patterns_ideal_stations_transforms_and_native_history() {
    let mut a = setup();
    let old = a.to_json().unwrap();
    assert!(!old.contains("analytic_clothoid_asset_patterns_v1"));
    for sign in [1., -1.] {
        let mut p = pattern();
        p["pattern"]["target_up"] = json!([0, 0, sign]);
        a.apply(
            a.revision(),
            format!("place-{sign}"),
            vec![set(p)],
            &mut Reference,
        )
        .unwrap();
        let r = a.inspect_path_pattern(a.revision(), "ties").unwrap();
        assert_eq!(
            r.parameterization.as_deref(),
            Some("ideal_clothoid_arclength")
        );
        assert_eq!(r.length, 2.);
        assert_eq!(r.stations.len(), 9);
        for (i, station) in r.stations.iter().enumerate() {
            let s = i as f64 / 4.;
            let theta = 0.125 * s;
            let f = [-theta.sin(), theta.cos(), 0.];
            let pos = [
                3. - (1. - theta.cos()) / 0.125,
                4. + theta.sin() / 0.125,
                1.,
            ];
            assert_eq!(station.distance, s);
            for k in 0..3 {
                assert!((station.position[k] - pos[k]).abs() < 1e-10);
                assert!(
                    (f64::from(station.frame.translation[k]) - (pos[k] + 0.08 * f[k])).abs() < 1e-6
                );
            }
            let left = [-theta.cos(), -theta.sin(), 0.];
            let expected_up = std::array::from_fn::<_, 3, _>(|k| {
                sign * (0.2f64.sin() * left[k] + if k == 2 { 0.2f64.cos() } else { 0. })
            });
            for (k, expected) in expected_up.iter().enumerate() {
                assert!((f64::from(station.frame.rotation[k][2]) - expected).abs() < 1e-6);
            }
            let actual = station.frame.rotation.map(|row| f64::from(row[0]));
            assert!((actual[0] * f[1] - actual[1] * f[0]).abs() < 1e-6);
        }
    }
    let mut spacing = pattern();
    spacing["pattern"]["distribution"] = json!({"kind":"spacing","spacing":lit(0.25)});
    a.apply(a.revision(), "spacing", vec![set(spacing)], &mut Reference)
        .unwrap();
    assert_eq!(
        a.inspect_path_pattern(a.revision(), "ties")
            .unwrap()
            .stations
            .len(),
        9
    );
    let native = a.to_json().unwrap();
    assert!(native.contains("analytic_clothoid_asset_patterns_v1"));
    assert_eq!(
        AssetDocument::from_json(&native)
            .unwrap()
            .to_json()
            .unwrap(),
        native
    );
    a.undo(a.revision()).unwrap();
    a.apply(
        a.revision(),
        "branch",
        vec![command(json!({"command":"set_patterns","patterns":[]}))],
        &mut Reference,
    )
    .unwrap();
    let native = a.to_json().unwrap();
    assert!(native.contains("analytic_clothoid_asset_patterns_v1"));
    assert_eq!(
        AssetDocument::from_json(&native)
            .unwrap()
            .to_json()
            .unwrap(),
        native
    );
}
#[test]
fn analytic_clothoid_patterns_reject_wrong_scope_orientation_and_zero_count_atomically() {
    let mut a = setup();
    let before = a.to_json().unwrap();
    for kind in ["transported", "wrong_up", "derived", "closed"] {
        let mut p = pattern();
        p["pattern"]["distribution"] = json!({"kind":"count","count":lit(0.)});
        match kind {
            "transported" => p["pattern"]["orientation"] = json!("transported"),
            "wrong_up" => p["pattern"]["target_up"] = json!([1, 0, 0]),
            "derived" => p["pattern"]["resource"]["name"] = json!("derived"),
            _ => {
                p["pattern"]["kind"] = json!("closed_path");
                p["pattern"].as_object_mut().unwrap().remove("start_margin");
                p["pattern"].as_object_mut().unwrap().remove("end_margin");
                p["pattern"]["offset"] = lit(0.);
                p["pattern"]["seam"] = json!({"kind":"distribute"});
            }
        }
        let parsed =
            serde_json::from_value::<Command>(json!({"command":"set_patterns","patterns":[p]}))
                .unwrap();
        assert!(
            a.apply(a.revision(), kind, vec![parsed], &mut Reference)
                .is_err()
        );
        assert_eq!(a.to_json().unwrap(), before);
    }
    let mut legacy = pattern();
    legacy["pattern"]["resource"]["kind"] = json!("path");
    a.apply(a.revision(), "legacy", vec![set(legacy)], &mut Reference)
        .unwrap();
    let r = a.inspect_path_pattern(a.revision(), "ties").unwrap();
    assert!(r.parameterization.is_none());
    assert!(
        serde_json::to_value(r)
            .unwrap()
            .get("parameterization")
            .is_none()
    );
}

fn canonicalize<T: serde::de::DeserializeOwned + serde::Serialize>(v: &mut Value) {
    *v = serde_json::to_value(serde_json::from_value::<T>(v.clone()).unwrap()).unwrap();
}
fn rechecksum(value: &mut Value) {
    // Reproduce typed native f32 boundaries; embedded ordinary documents stay Values.
    for r in value["payload"]["records"].as_array_mut().unwrap() {
        for p in r["recipes"].as_array_mut().unwrap() {
            canonicalize::<OperationPlan>(&mut p["plan"]);
            canonicalize::<PolyMesh>(&mut p["output"]);
        }
        canonicalize::<mesh_document::local_parts::Receipt>(&mut r["receipt"]);
        canonicalize::<Vec<Command>>(&mut r["commands"]);
    }
    for s in value["payload"]["snapshots"].as_array_mut().unwrap() {
        canonicalize::<Vec<mesh_model::assembly::Instance>>(&mut s["instances"]);
        if s.get("authored_instances").is_some() {
            canonicalize::<Vec<mesh_model::assembly::Instance>>(&mut s["authored_instances"]);
        }
        if s.get("parametric").is_some() {
            canonicalize::<mesh_document::local_parts::ParametricDefinition>(&mut s["parametric"]);
        }
        if s.get("patterns").is_some() {
            canonicalize::<Vec<mesh_document::local_parts::Pattern>>(&mut s["patterns"]);
        }
        if s.get("surface_sockets").is_some() {
            canonicalize::<Vec<mesh_document::local_parts::SurfaceSocket>>(
                &mut s["surface_sockets"],
            );
        }
        for p in s["parts"].as_object_mut().unwrap().values_mut() {
            canonicalize::<std::collections::BTreeMap<String, mesh_model::assembly::Frame>>(
                &mut p["sockets"],
            );
        }
    }
    let bytes = serde_json::to_vec(&value["payload"]).unwrap();
    let hash = bytes.iter().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
    });
    value["checksum"] = json!(format!("fnv1a64:{hash:016x}"));
}

fn required_capability(asset: &AssetDocument, required: bool) {
    let native = asset.to_json().unwrap();
    let mut value: Value = serde_json::from_str(&native).unwrap();
    let caps = value["payload"]["required_capabilities"]
        .as_array_mut()
        .unwrap();
    assert_eq!(
        caps.contains(&json!("analytic_clothoid_asset_patterns_v1")),
        required
    );
    assert_eq!(
        AssetDocument::from_json(&native)
            .unwrap()
            .to_json()
            .unwrap(),
        native
    );
    if required {
        caps.retain(|c| c != "analytic_clothoid_asset_patterns_v1");
    } else {
        caps.push(json!("analytic_clothoid_asset_patterns_v1"));
    }
    rechecksum(&mut value);
    let error = AssetDocument::from_json(&value.to_string())
        .err()
        .unwrap()
        .to_string();
    assert!(
        error.contains("analytic_clothoid_asset_patterns_v1"),
        "{error}"
    );
}
#[test]
fn analytic_clothoid_patterns_native_downgrade_undo_abandoned_replay_and_spoof_strings() {
    let mut a = setup();
    required_capability(&a, false);
    let commands = vec![set(pattern())];
    a.apply(a.revision(), "analytic", commands.clone(), &mut Reference)
        .unwrap();
    required_capability(&a, true);
    a.undo(a.revision()).unwrap();
    required_capability(&a, true);
    a.redo(a.revision()).unwrap();
    required_capability(&a, true);
    let before = a.to_json().unwrap();
    let receipt = a
        .apply(a.revision(), "analytic", commands.clone(), &mut Reference)
        .unwrap();
    assert!(receipt.replayed);
    assert_eq!(a.to_json().unwrap(), before);
    a.undo(a.revision()).unwrap();
    a.apply(
        a.revision(),
        "abandon",
        vec![command(json!({"command":"set_patterns","patterns":[]}))],
        &mut Reference,
    )
    .unwrap();
    required_capability(&a, true);
    let native = a.to_json().unwrap();
    let value: Value = serde_json::from_str(&native).unwrap();
    let current = value["payload"]["current"].as_u64().unwrap() as usize;
    assert!(
        value["payload"]["snapshots"][current]
            .get("patterns")
            .is_none_or(|v| v.as_array().unwrap().is_empty())
    );
    let mut recovered = AssetDocument::from_json(&native).unwrap();
    let before = recovered.to_json().unwrap();
    let receipt = recovered
        .apply(recovered.revision(), "analytic", commands, &mut Reference)
        .unwrap();
    assert!(receipt.replayed);
    assert_eq!(recovered.to_json().unwrap(), before);
    let mut spoof = setup();
    let mut p = pattern();
    p["name"] = json!("analytic_clothoid_asset_patterns_v1");
    p["pattern"]["resource"]["kind"] = json!("path");
    spoof
        .apply(
            spoof.revision(),
            "clothoid analytic metadata only",
            vec![set(p)],
            &mut Reference,
        )
        .unwrap();
    required_capability(&spoof, false);
}
#[test]
fn analytic_clothoid_patterns_zero_duplicate_and_malformed_controls() {
    let mut a = setup();
    let mut zero = pattern();
    zero["pattern"]["distribution"] = json!({"kind":"count","count":lit(0.)});
    a.apply(
        a.revision(),
        "zero",
        vec![set(zero.clone())],
        &mut Reference,
    )
    .unwrap();
    let report = a.inspect_path_pattern(a.revision(), "ties").unwrap();
    assert!(report.stations.is_empty());
    assert_eq!(report.length, 2.);
    assert_eq!(
        report.parameterization.as_deref(),
        Some("ideal_clothoid_arclength")
    );
    let before = a.to_json().unwrap();
    for name in [
        "start_negative",
        "end_negative",
        "sum_margins",
        "missing_part",
        "missing_name",
        "wrong_kind",
        "bad_resource_frame",
        "bad_base_frame",
        "zero_forward",
        "parallel_source_up",
        "zero_target_up",
        "bad_roll",
    ] {
        let mut p = zero.clone();
        match name {
            "start_negative" => p["pattern"]["start_margin"] = lit(-0.1),
            "end_negative" => p["pattern"]["end_margin"] = lit(-0.1),
            "sum_margins" => {
                p["pattern"]["start_margin"] = lit(1.5);
                p["pattern"]["end_margin"] = lit(1.);
            }
            "missing_part" => p["pattern"]["resource"]["part"] = json!("missing"),
            "missing_name" => p["pattern"]["resource"]["name"] = json!("missing"),
            "wrong_kind" => p["pattern"]["resource"]["name"] = json!("body"),
            "bad_resource_frame" => {
                p["pattern"]["resource"]["frame"]["rotation"] =
                    json!([[2, 0, 0], [0, 1, 0], [0, 0, 1]])
            }
            "bad_base_frame" => {
                p["base_frame"]["rotation"] = json!([[2, 0, 0], [0, 1, 0], [0, 0, 1]])
            }
            "zero_forward" => p["pattern"]["source_forward"] = json!([0, 0, 0]),
            "parallel_source_up" => p["pattern"]["source_up"] = json!([1, 0, 0]),
            "zero_target_up" => p["pattern"]["target_up"] = json!([0, 0, 0]),
            _ => p["pattern"]["roll"] = json!({"kind":"divide","left":lit(1.),"right":lit(0.)}),
        }
        assert!(
            a.apply(a.revision(), name, vec![set(p)], &mut Reference)
                .is_err(),
            "{name}"
        );
        assert_eq!(a.to_json().unwrap(), before);
    }
    let mut duplicate = pattern();
    duplicate["pattern"]["start_margin"] = lit(1.);
    duplicate["pattern"]["end_margin"] = lit(1.);
    duplicate["pattern"]["distribution"] = json!({"kind":"count","count":lit(3.)});
    a.apply(
        a.revision(),
        "duplicates",
        vec![set(duplicate)],
        &mut Reference,
    )
    .unwrap();
    let report = a.inspect_path_pattern(a.revision(), "ties").unwrap();
    assert_eq!(report.stations.len(), 3);
    for s in &report.stations {
        assert_eq!(s.distance, 1.);
        assert_eq!(s.position, report.stations[0].position);
        assert_eq!(s.frame, report.stations[0].frame);
    }
}
