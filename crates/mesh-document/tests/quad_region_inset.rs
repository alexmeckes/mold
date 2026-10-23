use mesh_document::{program::Program, *};
use mesh_model::*;
use serde_json::json;
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(plan).map_err(|e| e.to_string())
    }
}
fn program() -> Program {
    let v: serde_json::Value = serde_json::from_str(
        include_str!("../../../docs/examples/quad-region-inset.jsonl")
            .lines()
            .nth(1)
            .unwrap(),
    )
    .unwrap();
    serde_json::from_value(v["commands"][0]["program"].clone()).unwrap()
}
#[test]
fn regenerate_replay_native_preview_atomicity_and_selection() {
    let mut doc = Document::new(PolyMesh::default()).unwrap();
    let commands = vec![Command::DefineProgram { program: program() }];
    let before = doc.content().clone();
    let preview = doc
        .prepare_commands("region", commands.clone(), &mut Reference)
        .unwrap();
    assert_eq!(preview.preview().mesh.faces.len(), 20);
    assert_eq!(doc.content(), &before);
    doc.commit(preview).unwrap();
    assert_eq!(doc.resolve_selection("$region.cap").unwrap().len(), 4);
    assert!(
        doc.apply_commands("region", commands, &mut Reference)
            .unwrap()
            .replayed
    );
    let first = doc.content().clone();
    doc.apply_commands(
        "depth",
        vec![Command::SetParameters {
            values: [("depth".into(), -0.1)].into(),
        }],
        &mut Reference,
    )
    .unwrap();
    assert_eq!(
        doc.mesh()
            .vertices
            .values()
            .filter(|p| p[2] == -0.1)
            .count(),
        16
    );
    assert_eq!(
        doc.mesh()
            .vertices
            .values()
            .filter(|p| p[0] == 0. && p[1] == 0. && p[2] == 0.)
            .count(),
        1
    );
    let changed = doc.content().clone();
    doc.undo().unwrap();
    assert_eq!(doc.content(), &first);
    doc.redo().unwrap();
    assert_eq!(doc.content(), &changed);
    let mut loaded = Document::from_json(&doc.to_json().unwrap()).unwrap();
    assert_eq!(loaded.content(), doc.content());
    assert!(
        loaded
            .capabilities()
            .contains(&"quad_region_inset_v1".into())
    );
    let rev = loaded.revision();
    assert!(
        loaded
            .apply_commands(
                "bad",
                vec![Command::SetParameters {
                    values: [("depth".into(), -1.)].into()
                }],
                &mut Reference
            )
            .is_err()
    );
    assert_eq!(loaded.revision(), rev);
    assert_eq!(loaded.content(), &changed);
    loaded.apply_commands("continue",vec![Command::BakeProgram {},Command::ApplyToSelection {
        name:"$region.cap".into(),operation:serde_json::from_value(json!({"kind":"quad_region_inset","params":{
            "boundary_anchor":[-0.75,-0.75,-0.1],"anchor_tolerance":0.001,"rings":[[[-0.6,-0.6,-0.1],[0.,-0.6,-0.1],[0.6,-0.6,-0.1],[0.6,0.,-0.1],[0.6,0.6,-0.1],[0.,0.6,-0.1],[-0.6,0.6,-0.1],[-0.6,0.,-0.1]]]
        }})).unwrap(),output_prefix:Some("again".into())}],&mut Reference).unwrap();
    assert_eq!(loaded.resolve_selection("$again.cap").unwrap().len(), 4);
}
#[test]
fn contract_and_scalar_target_counts() {
    let contract = &schema::contracts()["quad_region_inset"];
    assert_eq!(contract["native_capability"], "quad_region_inset_v1");
    let _: Operation = serde_json::from_value(contract["example"].clone()).unwrap();
    let mut bad = serde_json::to_value(program()).unwrap();
    bad["steps"][2]["action"]["target"]["max_count"] = json!(33);
    let mut doc = Document::new(PolyMesh::default()).unwrap();
    assert!(
        doc.apply_commands(
            "bad-count",
            vec![Command::DefineProgram {
                program: serde_json::from_value(bad).unwrap()
            }],
            &mut Reference
        )
        .is_err()
    );
}
