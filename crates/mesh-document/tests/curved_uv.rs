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
fn parameterized_disk_uv_replays_resizes_and_reopens() {
    let program:Program=serde_json::from_value(serde_json::json!({"version":1,"parameters":{"width":{"value":2,"min":1,"max":4},"pad":{"value":0.01,"min":0,"max":0.1}},"steps":[{"name":"sheet","action":{"kind":"game_surface","surface":{"kind":"grid","size":[{"parameter":"width"},2],"divisions":[3,3]},"origin":[0,0,0],"material":0}},{"name":"uv","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"material","material":0}},"entity_kind":"face","min_count":9,"max_count":9},"operation":{"kind":"game","edit":{"kind":"unwrap_disk","channel":1,"padding":{"parameter":"pad"}}}}}]})).unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "define",
        vec![Command::DefineProgram { program }],
        &mut Reference,
    )
    .unwrap();
    let before = d.mesh().clone();
    d.apply_commands(
        "resize",
        vec![Command::SetParameters {
            values: [("width".into(), 3.), ("pad".into(), 0.02)].into(),
        }],
        &mut Reference,
    )
    .unwrap();
    assert_ne!(before.vertices, d.mesh().vertices);
    assert_eq!(d.mesh().game_attributes.uv1.len(), 9);
    assert!(
        game::uv_diagnostics::inspect(
            d.mesh(),
            &d.mesh().faces.keys().copied().collect::<Vec<_>>(),
            1,
            [512; 2]
        )
        .unwrap()
        .overlaps
        .is_empty()
    );
    assert_eq!(
        Document::from_json(&d.to_json().unwrap()).unwrap().mesh(),
        d.mesh()
    );
}
