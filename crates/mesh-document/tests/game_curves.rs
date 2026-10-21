use mesh_document::{program::Program, *};
use mesh_model::*;
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
#[test]
fn parameterized_cable_reopens() {
    let program:Program=serde_json::from_value(serde_json::json!({"version":1,"parameters":{"r":{"value":0.1,"min":0.05,"max":0.2}},"steps":[{"name":"cable","action":{"kind":"game_surface","surface":{"kind":"bezier_sweep","control_points":[[0,0,0],[0,0,1],[1,0,2],[1,1,3]],"segments":12,"sides":8,"radius":[{"parameter":"r"},{"parameter":"r"}],"width":[0.1,0.15],"roll":[0,1],"up":[1,0,0],"capped":true},"origin":[0,0,0],"material":0}}]})).unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "cable",
        vec![Command::DefineProgram { program }],
        &mut Reference,
    )
    .unwrap();
    let before = d.mesh().clone();
    d.apply_commands(
        "resize",
        vec![Command::SetParameters {
            values: std::collections::BTreeMap::from([("r".into(), 0.18)]),
        }],
        &mut Reference,
    )
    .unwrap();
    assert_ne!(before.vertices, d.mesh().vertices);
    let reopened = Document::from_json(&d.to_json().unwrap()).unwrap();
    assert_eq!(reopened.mesh(), d.mesh());
}
