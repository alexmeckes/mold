//! Closed cubic instance recipes with CPU reference construction and recovery.
use mesh_document::{
    Executor,
    local_parts::{AssetDocument, Command},
};
use mesh_model::{OperationPlan, PolyMesh};
use serde_json::{Value, json};
struct Reference {
    calls: usize,
}
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "closed-asset-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> Result<PolyMesh, String> {
        self.calls += 1;
        mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn executor() -> Reference {
    Reference { calls: 0 }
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
fn frame(x: f64) -> Value {
    json!({"translation":[x,0,0],"rotation":[[1,0,0],[0,1,0],[0,0,1]]})
}
fn scalar(scale: f64) -> Value {
    json!({"parameter":"radius","scale":scale,"offset":0})
}
fn program() -> Value {
    json!({"version":1,"parameters":{"radius":{"value":2.,"min":1.,"max":4.}},"steps":[
        {"name":"oval","action":{"kind":"define_closed_curve","spans":[
            {"control_points":[[scalar(1.),0,0],[scalar(1.),0.5,0],[scalar(0.5),1,0],[0,1,0]],"segments":4},
            {"control_points":[[0,1,0],[scalar(-0.5),1,0],[scalar(-1.),0.5,0],[scalar(-1.),0,0]],"segments":4},
            {"control_points":[[scalar(-1.),0,0],[scalar(-1.),-0.5,0],[scalar(-0.5),-1,0],[0,-1,0]],"segments":4},
            {"control_points":[[0,-1,0],[scalar(0.5),-1,0],[scalar(1.),-0.5,0],[scalar(1.),0,0]],"segments":4}]}},
        {"name":"open","action":{"kind":"define_curve","spans":[{"control_points":[[0,0,0],[1,0,0],[2,1,0],[3,1,0]],"segments":4}]}},
        {"name":"body","action":{"kind":"box","size":[0.125,0.125,0.125]}}
    ]})
}
fn part(n: &str) -> Command {
    let p = if n == "loop" {
        program()
    } else {
        json!({"version":1,"parameters":{},"steps":[{"name":"body","action":{"kind":"box","size":[0.125,0.125,0.125]}}]})
    };
    command(json!({"command":"define_part","name":n,"program":p}))
}
fn pattern() -> Value {
    json!({"name":"clips","part":"clip","base_frame":frame(0.),"tolerance":1e-6,"pattern":{"kind":"closed_path","resource":{"part":"loop","name":"oval","kind":"curve"},"distribution":{"kind":"count","count":lit(8.)},"offset":lit(0.),"anchor":[0,0,0],"source_forward":[1,0,0],"source_up":[0,0,1],"target_up":[0,0,1],"orientation":"fixed_up","roll":lit(0.),"seam":{"kind":"distribute"}}})
}
fn set(p: Value) -> Command {
    command(json!({"command":"set_patterns","patterns":[p]}))
}
fn setup() -> AssetDocument {
    let mut a = AssetDocument::new().unwrap();
    a.apply(
        0,
        "create",
        vec![part("loop"), part("clip"), part("fixed"), set(pattern())],
        &mut executor(),
    )
    .unwrap();
    a
}
fn near(a: [f64; 3], b: [f64; 3], tol: f64) {
    for i in 0..3 {
        assert!((a[i] - b[i]).abs() < tol, "{a:?} != {b:?}");
    }
}
#[test]
fn closed_resource_identity_cyclic_gaps_and_distinct_members_are_inspectable() {
    let a = setup();
    let r = a.inspect_closed_path_pattern(1, "clips").unwrap();
    assert_eq!(r.entity_scope, "published_asset");
    assert_eq!(r.coordinate_space, "asset");
    assert_eq!(r.source_document_id, a.part("loop").unwrap().id());
    assert_eq!(r.instance_document_id, a.part("clip").unwrap().id());
    assert_eq!(r.stations.len(), 8);
    assert!(r.stations.iter().all(|s| s.distance < r.length));
    assert!((r.cyclic_gaps.iter().sum::<f64>() - r.length).abs() < 1e-12);
    for (i, s) in r.stations.iter().enumerate() {
        assert_eq!(s.instance, format!("clips[{i}]"));
        assert_eq!(a.inspect().pattern_membership[&s.instance].index, vec![i]);
        near(s.frame.rotation.map(|r| f64::from(r[0])), s.tangent, 1e-6);
        near(
            s.frame.rotation.map(|r| f64::from(r[2])),
            [0., 0., 1.],
            1e-6,
        );
    }
    near(r.stations[0].position, [2., 0., 0.], 1e-12);
    assert!(r.seam.tangent_seam_angle > 0.);
    assert_eq!(r.seam.raw_residual_roll, None);
    assert!(a.inspect_path_pattern(1, "clips").is_err());
    assert!(a.inspect_closed_path_pattern(0, "clips").is_err());
}
#[test]
fn shared_radius_count_and_offset_edit_is_private_and_regenerates_one_source() {
    let mut a = setup();
    let mut p = pattern();
    p["pattern"]["distribution"]["count"] = reference("count");
    p["pattern"]["offset"] = reference("offset");
    let def = command(
        json!({"command":"set_parametric","definition":{"parameters":{"radius":{"value":2.,"min":1.,"max":4.},"count":{"value":8.,"min":0.,"max":1024.},"offset":{"value":0.,"min":-100.,"max":100.}},"derived":{},"bindings":[{"kind":"part_parameter","part":"loop","parameter":"radius","value":reference("radius")}]}}),
    );
    a.apply(1, "bind", vec![def, set(p)], &mut executor())
        .unwrap();
    let before = a.to_json().unwrap();
    let source = a.part("clip").unwrap().to_json().unwrap();
    let fixed = a.part("fixed").unwrap().to_json().unwrap();
    let old = a.inspect_closed_path_pattern(2, "clips").unwrap();
    let edit = command(
        json!({"command":"set_asset_parameters","values":{"radius":3.,"count":12.,"offset":0.25}}),
    );
    let mut ex = executor();
    let p = a.preview(2, vec![edit.clone()], &mut ex);
    assert!(p.valid, "{:?}", p.diagnostic);
    assert_eq!(ex.calls, 1);
    let changes = p.changes.unwrap();
    assert_eq!(changes.affected_parts, vec!["loop"]);
    assert_eq!(changes.added_instances.len(), 4);
    let r = &changes.closed_path_patterns["clips"];
    assert_eq!(r.entity_scope, "unpublished_asset_candidate");
    assert_eq!(r.source_revision, 2);
    assert_eq!(r.stations.len(), 12);
    assert!(r.length > old.length);
    assert_eq!(r.wrapped_offset, 0.25);
    assert_eq!(a.to_json().unwrap(), before);
    let mut ex = executor();
    a.apply(2, "edit", vec![edit.clone()], &mut ex).unwrap();
    assert_eq!(ex.calls, 1);
    assert_eq!(a.part("clip").unwrap().to_json().unwrap(), source);
    assert_eq!(a.part("fixed").unwrap().to_json().unwrap(), fixed);
    assert!(a.apply(0, "edit", vec![edit], &mut ex).unwrap().replayed);
    a.undo(3).unwrap();
    assert_eq!(
        a.inspect_closed_path_pattern(4, "clips").unwrap().length,
        old.length
    );
    a.redo(4).unwrap();
    assert_eq!(
        a.inspect_closed_path_pattern(5, "clips")
            .unwrap()
            .stations
            .len(),
        12
    );
}
#[test]
fn spacing_policies_wrapped_offsets_zero_count_and_candidate_length_are_explicit() {
    let mut a = setup();
    let old = a.inspect_closed_path_pattern(1, "clips").unwrap();
    let spacing = old.length / 8.;
    let mut p = pattern();
    p["pattern"]["distribution"] =
        json!({"kind":"spacing","spacing":lit(spacing),"closing_gap":"require_exact"});
    p["pattern"]["offset"] = lit(-2. * old.length);
    a.apply(1, "exact", vec![set(p.clone())], &mut executor())
        .unwrap();
    let r = a.inspect_closed_path_pattern(2, "clips").unwrap();
    assert_eq!(r.stations.len(), 8);
    assert_eq!(r.wrapped_offset, 0.);
    p["pattern"]["distribution"] =
        json!({"kind":"spacing","spacing":lit(old.length/7.5),"closing_gap":"keep_spacing"});
    let update = command(
        json!({"command":"edit_part","part":"loop","commands":[{"command":"set_parameters","values":{"radius":3.}}]}),
    );
    let preview = a.preview(2, vec![update.clone(), set(p.clone())], &mut executor());
    assert!(preview.valid, "{:?}", preview.diagnostic);
    let r = &preview.changes.unwrap().closed_path_patterns["clips"];
    assert_eq!(
        r.stations.len(),
        (r.length / (old.length / 7.5)).ceil() as usize
    );
    assert!(r.length > old.length);
    assert!(r.cyclic_gaps.last().unwrap() < &(old.length / 7.5));
    p["pattern"]["distribution"]["closing_gap"] = json!("require_exact");
    assert!(!a.preview(2, vec![set(p)], &mut executor()).valid);
    let mut zero = pattern();
    zero["pattern"]["distribution"]["count"] = lit(0.);
    let preview = a.preview(2, vec![set(zero.clone())], &mut executor());
    assert!(preview.valid);
    assert!(
        preview.changes.unwrap().closed_path_patterns["clips"]
            .stations
            .is_empty()
    );
    zero["pattern"]["target_up"] = json!([0, 0, 0]);
    assert!(!a.preview(2, vec![set(zero)], &mut executor()).valid);
}
#[test]
fn immutable_source_adjustment_anchor_roll_and_resource_frame_compose_once() {
    let a = setup();
    let baseline = a.inspect_closed_path_pattern(1, "clips").unwrap();
    let mut p = pattern();
    p["pattern"]["resource"]["frame"] =
        json!({"translation":[10,2,0],"rotation":[[0,-1,0],[1,0,0],[0,0,1]]});
    p["base_frame"]["translation"] = json!([0.25, 0, 0]);
    p["pattern"]["anchor"] = json!([0.25, 0, 0]);
    p["pattern"]["roll"] = lit(std::f64::consts::FRAC_PI_2);
    let before = a.to_json().unwrap();
    let one = a.preview(1, vec![set(p.clone())], &mut executor());
    let two = a.preview(1, vec![set(p)], &mut executor());
    assert!(one.valid, "{:?}", one.diagnostic);
    assert!(two.valid);
    let r = &one.changes.unwrap().closed_path_patterns["clips"];
    assert_eq!(r, &two.changes.unwrap().closed_path_patterns["clips"]);
    let s = &r.stations[0];
    let old = &baseline.stations[0];
    near(
        s.position,
        [10. - old.position[1], 2. + old.position[0], old.position[2]],
        1e-12,
    );
    near(s.frame.translation.map(f64::from), s.position, 1e-6);
    near(
        s.frame.rotation.map(|r| f64::from(r[2])),
        [-s.tangent[1], s.tangent[0], 0.],
        1e-6,
    );
    assert_eq!(a.to_json().unwrap(), before);
}
#[test]
fn open_wrong_kind_missing_resources_counts_and_global_limits_roll_back() {
    let mut a = setup();
    let before = a.to_json().unwrap();
    let mut cases = vec![];
    let mut p = pattern();
    p["pattern"]["resource"]["name"] = json!("open");
    cases.push((p, "open curve"));
    let mut p = pattern();
    p["pattern"]["resource"]["kind"] = json!("path");
    cases.push((p, "closed cubic"));
    let mut p = pattern();
    p["pattern"]["resource"]["part"] = json!("missing");
    cases.push((p, "resource part"));
    let mut p = pattern();
    p["pattern"]["distribution"]["count"] = lit(8.5);
    cases.push((p, "exact integer"));
    for (i, (p, expected)) in cases.into_iter().enumerate() {
        let preview = a.preview(1, vec![set(p.clone())], &mut executor());
        assert!(!preview.valid);
        assert!(preview.diagnostic.unwrap().message.contains(expected));
        assert!(
            a.apply(1, format!("bad{i}"), vec![set(p)], &mut executor())
                .is_err()
        );
        assert_eq!(a.to_json().unwrap(), before);
    }
    let mut p = pattern();
    p["pattern"]["distribution"]["count"] = lit(1024.);
    let authored = command(
        json!({"command":"set_instances","instances":[{"name":"fixed","part":"fixed","placement":{"kind":"frame","frame":frame(0.)}}]}),
    );
    assert!(!a.preview(1, vec![set(p), authored], &mut executor()).valid);
    let mut oversized = program();
    for span in oversized["steps"][0]["action"]["spans"]
        .as_array_mut()
        .unwrap()
    {
        span["segments"] = json!(128);
    }
    let replacement = command(
        json!({"command":"edit_part","part":"loop","commands":[{"command":"replace_program","program":oversized}]}),
    );
    let p = a.preview(1, vec![replacement], &mut executor());
    assert!(!p.valid);
    assert!(p.diagnostic.unwrap().message.contains("256"));
    assert_eq!(a.to_json().unwrap(), before);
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

#[test]
fn native_current_undone_history_semantic_tamper_and_old_patterns_roundtrip() {
    let mut a = setup();
    let text = a.to_json().unwrap();
    let b = AssetDocument::from_json(&text).unwrap();
    assert_eq!(b.to_json().unwrap(), text);
    assert_eq!(
        a.inspect_closed_path_pattern(1, "clips").unwrap(),
        b.inspect_closed_path_pattern(1, "clips").unwrap()
    );
    a.undo(1).unwrap();
    let history = a.to_json().unwrap();
    let mut missing: Value = serde_json::from_str(&history).unwrap();
    missing["payload"]["required_capabilities"]
        .as_array_mut()
        .unwrap()
        .retain(|v| v != "closed_asset_patterns_v1");
    rechecksum(&mut missing);
    let error = AssetDocument::from_json(&missing.to_string())
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("closed_asset_patterns_v1"), "{error}");
    let mut tampered: Value = serde_json::from_str(&text).unwrap();
    let s = tampered["payload"]["snapshots"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|s| s.get("patterns").is_some())
        .unwrap();
    s["instances"][0]["placement"]["frame"]["translation"][0] = json!(0.75);
    rechecksum(&mut tampered);
    let error = AssetDocument::from_json(&tampered.to_string())
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("native asset bindings differ"), "{error}");
    let mut old = AssetDocument::new().unwrap();
    let mut p = pattern();
    p["pattern"] = json!({"kind":"linear","count":lit(2.),"spacing":[lit(1.),lit(0.),lit(0.)]});
    old.apply(0, "legacy", vec![part("clip"), set(p)], &mut executor())
        .unwrap();
    let text = old.to_json().unwrap();
    assert!(!text.contains("closed_asset_patterns_v1"));
    assert_eq!(
        AssetDocument::from_json(&text).unwrap().to_json().unwrap(),
        text
    );
}
