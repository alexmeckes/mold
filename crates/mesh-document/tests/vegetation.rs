//! Explicit reference execution; GPU agreement belongs to the GPU integration suite.
use mesh_document::{program::Program, *};
use mesh_model::{OperationPlan, PolyMesh, evaluate_reference};
use serde_json::{Value, json};
use std::collections::BTreeMap;
#[derive(Default)]
struct Reference {
    calls: usize,
}
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "vegetation-test-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        self.calls += 1;
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn cases() -> Vec<(Value, f64, f64)> {
    let control = json!({"parameter":"control"});
    let station = |position: Value, width: Value| json!({"position":position,"width":width,"camber":0,"twist":0});
    let arm = |a: Value, b: Value, c: Value| json!({"stations":[{"center":a,"radius":control},{"center":b,"radius":0.2},{"center":c,"radius":0.1}]});
    vec![
        (
            json!({"kind":"leaf_blade","params":{"stations":[station(json!([0,0,0]),json!(0.5)),station(json!([0,1,0]),control.clone()),station(json!([0,2,0]),json!(0))],"up":[0,0,1],"tip":"pointed","material":5}}),
            1.,
            1.2,
        ),
        (
            json!({"kind":"frond","params":{"origin":[0,0,0],"direction":[0,1,0],"up":[0,0,1],"length":control,"arch":0.2,"rachis_width":0.2,"leaflet_pairs":3,"arrangement":"paired","start_fraction":0.2,"end_fraction":0.8,"leaflet_length":1.5,"leaflet_width":0.7,"root_span":0.3,"forward_angle":0.15,"leaflet_camber":0.1,"taper":0.5,"material":5}}),
            8.,
            9.,
        ),
        (
            json!({"kind":"root_flare","params":{"origin":[0,0,0],"height":control,"trunk_radius":0.4,"base_radius":0.8,"rotation":0.1,"radial_segments":16,"height_segments":3,"lobes":[{"angle":0,"reach":0.3,"angular_width":1}],"cap_top":true,"material":5}}),
            2.,
            2.5,
        ),
        (
            json!({"kind":"branch_network","params":{"junction":[0,0,3],"junction_radius":control,"collar_segments":3,"radial_segments":8,"arms":[arm(json!([0,2]),json!([0,1]),json!([0.15,0.25])),arm(json!([1,4]),json!([2,5]),json!([2.7,6.2])),arm(json!([-1,4]),json!([-2,5]),json!([-2.7,6]))],"material":5}}),
            0.25,
            0.3,
        ),
    ]
}
#[test]
fn vegetation_preview_replay_regenerate_atomic_failure_and_native_recovery() {
    for (action, initial, changed) in cases() {
        let kind = action["kind"].as_str().unwrap().to_owned();
        let program:Program=serde_json::from_value(json!({"version":1,"parameters":{"control":{"value":initial,"min":0,"max":12}},"steps":[{"name":"plant","action":action}]})).unwrap();
        let frozen = serde_json::to_value(&program).unwrap()["steps"][0]["action"].clone();
        let mut d = Document::new(PolyMesh::default()).unwrap();
        let mut ex = Reference::default();
        let before = d.content().clone();
        let rev = d.revision();
        let commands = vec![Command::DefineProgram { program }];
        let p = d
            .prepare_commands("define", commands.clone(), &mut ex)
            .unwrap_or_else(|e| panic!("{kind} prepare: {e}"));
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), rev);
        assert!(!p.preview().mesh.faces.is_empty());
        d.commit(p).unwrap();
        let original = d.content().clone();
        let calls = ex.calls;
        assert!(
            d.apply_commands("define", commands, &mut ex)
                .unwrap()
                .replayed
        );
        assert_eq!(ex.calls, calls);
        d.apply_commands(
            "regenerate",
            vec![Command::SetParameters {
                values: BTreeMap::from([("control".into(), changed)]),
            }],
            &mut ex,
        )
        .unwrap_or_else(|e| panic!("{kind} regenerate: {e}"));
        let regenerated = d.content().clone();
        let rev = d.revision();
        assert_ne!(original.mesh, regenerated.mesh, "{kind}");
        assert!(
            d.apply_commands(
                "invalid",
                vec![Command::SetParameters {
                    values: BTreeMap::from([("control".into(), 0.)])
                }],
                &mut ex
            )
            .is_err(),
            "{kind}"
        );
        assert_eq!(d.content(), &regenerated);
        assert_eq!(d.revision(), rev);
        d.undo().unwrap();
        assert_eq!(d.content(), &original);
        d.redo().unwrap();
        assert_eq!(d.content(), &regenerated);
        let loaded = Document::from_json(&d.to_json().unwrap()).unwrap();
        assert_eq!(loaded.content(), &regenerated);
        let mut checkpoint = Document::from_json(&d.to_current_json().unwrap()).unwrap();
        assert_eq!(checkpoint.content(), &regenerated);
        assert_eq!(checkpoint.revision(), d.revision());
        assert!(checkpoint.undo().is_err());
        assert_eq!(
            serde_json::to_value(&loaded.content().program.as_ref().unwrap().definition).unwrap()["steps"]
                [0]["action"],
            frozen
        );
    }
}
#[test]
fn vegetation_discovery_exposes_contracts_and_typed_actions() {
    for (action, _, _) in cases() {
        let kind = action["kind"].as_str().unwrap();
        let description = schema::describe_operation(kind).unwrap();
        assert_eq!(description["operation"], kind);
        assert!(!description["contract"].is_null(), "{kind}");
        assert!(!description["schemas"]["operation"].is_null());
        assert!(!description["schemas"]["program_action"].is_null());
        assert!(description["schemas"]["selection_operation"].is_null());
    }
}
