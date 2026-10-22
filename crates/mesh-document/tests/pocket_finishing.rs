use mesh_document::{program::Program, *};
use mesh_model::*;
use serde_json::json;
use std::collections::BTreeMap;

#[derive(Default)]
struct Reference {
    calls: usize,
}
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "pocket-finishing-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        self.calls += 1;
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn program() -> Program {
    let output = |step: &str, role: &str| json!({"source":{"kind":"output","step":step,"role":role},"entity_kind":"face","min_count":1,"max_count":1});
    serde_json::from_value(json!({"version":1,"parameters":{"finish_width":{"value":0.125,"min":0.01,"max":1.}},"steps":[
        {"name":"body","action":{"kind":"box","size":[8,6,4]}},
        {"name":"pocket","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.999}},"entity_kind":"face","min_count":1,"max_count":1},"operation":{"kind":"profile_pocket","params":{"anchor":[0,0,2],"tangent":[1,0,0],"profile":{"kind":"rectangle","center":[0,0],"size":[2,2]},"termination":{"kind":"blind","depth":1},"name":"service"}}}},
        {"name":"mouth","action":{"kind":"edit","target":output("pocket","rim"),"operation":{"kind":"pocket_finish","params":{"boundary":{"kind":"hole","name":"service"},"width":{"parameter":"finish_width"},"segments":4,"profile":"round"}}}},
        {"name":"floor","action":{"kind":"edit","target":output("pocket","floor"),"operation":{"kind":"pocket_finish","params":{"boundary":{"kind":"outer"},"width":{"parameter":"finish_width"},"segments":1,"profile":"chamfer"}}}}
    ]})).unwrap()
}

#[test]
fn composed_program_regeneration_provenance_replay_history_native_and_atomic_failure() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let mut r = Reference::default();
    d.apply_commands(
        "define",
        vec![Command::DefineProgram { program: program() }],
        &mut r,
    )
    .unwrap();
    assert_eq!(d.output("mouth.finish_faces").unwrap().entities.len(), 16);
    assert_eq!(d.output("floor.finish_faces").unwrap().entities.len(), 4);
    assert_eq!(d.output("floor.edges.boundary").unwrap().entities.len(), 4);
    let first = d.content().clone();
    let commands = vec![Command::SetParameters {
        values: BTreeMap::from([("finish_width".into(), 0.25)]),
    }];
    d.apply_commands("resize", commands.clone(), &mut r)
        .unwrap();
    let changed = d.content().clone();
    assert_ne!(first.mesh, changed.mesh);
    let calls = r.calls;
    assert!(
        d.apply_commands("resize", commands, &mut r)
            .unwrap()
            .replayed
    );
    assert_eq!(calls, r.calls);
    let revision = d.revision();
    assert!(
        d.apply_commands(
            "bad",
            vec![Command::SetParameters {
                values: BTreeMap::from([("finish_width".into(), 0.75)])
            }],
            &mut r
        )
        .is_err()
    );
    assert_eq!(d.content(), &changed);
    assert_eq!(d.revision(), revision);
    d.undo().unwrap();
    assert_eq!(d.content(), &first);
    d.redo().unwrap();
    assert_eq!(d.content(), &changed);
    let loaded = Document::from_json(&d.to_json().unwrap()).unwrap();
    assert_eq!(loaded.content(), &changed);
    let schema = mesh_document::schema::bundle().to_string();
    assert!(schema.contains("pocket_finish"));
}

#[test]
fn selected_named_outputs_preview_commit_replay_and_failure_recovery() {
    let mut p = program();
    p.steps.truncate(2);
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let mut r = Reference::default();
    d.apply_commands(
        "pocket",
        vec![
            Command::DefineProgram { program: p },
            Command::BakeProgram {},
        ],
        &mut r,
    )
    .unwrap();
    let command = |width| Command::ApplyToSelection {
        name: "$pocket.rim".into(),
        operation: SelectionOperation::PocketFinish {
            params: pocket_finish::Params {
                boundary: pocket_finish::Boundary::Hole {
                    name: "service".into(),
                },
                width,
                segments: 4,
                profile: opening_rim::Profile::Round,
            },
        },
        output_prefix: Some("finished".into()),
    };
    let before = d.content().clone();
    assert!(d.apply_commands("bad", vec![command(1.)], &mut r).is_err());
    assert_eq!(d.content(), &before);
    let commands = vec![command(0.125)];
    let prepared = d
        .prepare_commands("finish", commands.clone(), &mut r)
        .unwrap();
    assert_eq!(d.content(), &before);
    assert_eq!(
        prepared.preview().outputs["finished.finish_faces"]
            .entities
            .len(),
        16
    );
    let preview = prepared.preview().clone();
    d.commit(prepared).unwrap();
    assert_eq!(d.content(), &preview);
    let calls = r.calls;
    assert!(
        d.apply_commands("finish", commands, &mut r)
            .unwrap()
            .replayed
    );
    assert_eq!(calls, r.calls);
    assert_eq!(
        d.output("finished.vertices.wall_boundary")
            .unwrap()
            .entities
            .len(),
        4
    );
}
