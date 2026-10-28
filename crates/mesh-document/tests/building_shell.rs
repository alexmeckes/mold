//! Building constructors use explicit CPU reference execution in this suite.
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
        "building-shell-test-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        self.calls += 1;
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn actions() -> Vec<Value> {
    vec![
        json!({"kind":"wall_path","params":{"nodes":[[0,0],[8,0]],"segments":[[0,1]],"thickness":{"parameter":"control"},"base_elevation":0,"top_elevation":3,"openings":[{"segment":0,"position":{"kind":"fraction","value":0.37500000000000006},"width":1.0000000000000002,"sill":0,"height":2}],"material":2}}),
        json!({"kind":"building_roof","params":{"footprint":{"kind":"rectangle","min":[0,0],"size":[8,4]},"style":"hip","eave_height":3,"pitch":{"parameter":"control"},"thickness":0.25,"overhang":0.25,"material":3}}),
        json!({"kind":"stair_flights","params":{"origin":[0,0],"direction":[1,0],"start_elevation":0,"end_elevation":3,"width":{"parameter":"control"},"flight_riser_counts":[3,3],"tread_depth":0.5,"bottom_elevation":-0.5,"start_landing":1,"end_landing":1,"turn":"left_quarter","material":4}}),
    ]
}
#[test]
fn building_constructors_preview_replay_regenerate_and_native_recovery() {
    for action in actions() {
        let kind = action["kind"].as_str().unwrap();
        let authored = json!({"version":1,"parameters":{"control":{"value":0.8000000000000002,"min":0,"max":2}},"steps":[{"name":"building","action":action}]});
        let program: Program = serde_json::from_value(authored.clone()).unwrap();
        let frozen_action = serde_json::to_value(&program).unwrap()["steps"][0]["action"].clone();
        if kind == "wall_path" {
            assert_eq!(
                frozen_action["params"]["openings"][0]["width"].as_f64(),
                Some(1.0000000000000002)
            );
            assert_eq!(
                frozen_action["params"]["openings"][0]["position"]["value"].as_f64(),
                Some(0.37500000000000006)
            );
        }
        let mut d = Document::new(PolyMesh::default()).unwrap();
        let mut ex = Reference::default();
        let commands = vec![Command::DefineProgram { program }];
        let before = d.content().clone();
        let revision = d.revision();
        let preview = d
            .prepare_commands("define", commands.clone(), &mut ex)
            .unwrap();
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), revision);
        assert!(!preview.preview().mesh.faces.is_empty());
        d.commit(preview).unwrap();
        let original = d.content().clone();
        let calls = ex.calls;
        assert!(
            d.apply_commands("define", commands, &mut ex)
                .unwrap()
                .replayed
        );
        assert_eq!(ex.calls, calls);
        d.apply_commands(
            "change",
            vec![Command::SetParameters {
                values: BTreeMap::from([("control".into(), 1.25)]),
            }],
            &mut ex,
        )
        .unwrap();
        let changed = d.content().clone();
        assert_ne!(original.mesh, changed.mesh, "{kind}");
        let revision = d.revision();
        assert!(
            d.apply_commands(
                "invalid",
                vec![Command::SetParameters {
                    values: BTreeMap::from([("control".into(), 0.)])
                }],
                &mut ex
            )
            .is_err()
        );
        assert_eq!(d.content(), &changed);
        assert_eq!(d.revision(), revision);
        d.undo().unwrap();
        assert_eq!(d.content(), &original);
        d.redo().unwrap();
        assert_eq!(d.content(), &changed);
        let full = Document::from_json(&d.to_json().unwrap()).unwrap();
        assert_eq!(full.content(), &changed);
        let mut current = Document::from_json(&d.to_current_json().unwrap()).unwrap();
        assert_eq!(current.content(), &changed);
        assert_eq!(current.revision(), d.revision());
        assert!(current.undo().is_err());
        let retained = serde_json::to_value(full.content().program.as_ref().unwrap()).unwrap();
        assert_eq!(retained["definition"]["steps"][0]["action"], frozen_action);
        let discovery = schema::describe_operation(kind).unwrap();
        assert_eq!(discovery["operation"], kind);
        assert!(!discovery["contract"].is_null());
        assert!(!discovery["schemas"]["operation"].is_null());
        assert!(!discovery["schemas"]["program_action"].is_null());
        assert!(discovery["schemas"]["selection_operation"].is_null());
    }
}
