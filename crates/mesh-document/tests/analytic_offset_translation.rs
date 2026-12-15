use mesh_document::{
    Executor,
    local_parts::{AssetDocument, Command},
};
use mesh_model::{OperationPlan, PolyMesh};
use serde_json::{Value, json};
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "analytic-offset-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> Result<PolyMesh, String> {
        mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn cmd(v: Value) -> Command {
    serde_json::from_value(v).unwrap()
}
fn lit(x: f64) -> Value {
    json!({"kind":"literal","value":x})
}
fn setup() -> AssetDocument {
    let mut a = AssetDocument::new().unwrap();
    a.apply(0,"parts",vec![cmd(json!({"command":"define_part","name":"guide","program":{"version":1,"parameters":{},"steps":[{"name":"source","action":{"kind":"define_clothoid","start":[0,0,0],"start_direction":[1,0,0],"normal":[0,0,1],"length":2,"start_curvature":0,"end_curvature":0,"segments":2}},{"name":"off_origin","action":{"kind":"define_clothoid","start":[1,1,1],"start_direction":[1,0,0],"normal":[0,0,1],"length":2,"start_curvature":0,"end_curvature":0,"segments":2}},{"name":"body","action":{"kind":"box","size":[1,1,1]}}]}})),cmd(json!({"command":"define_part","name":"tie","program":{"version":1,"parameters":{},"steps":[{"name":"body","action":{"kind":"box","size":[1,1,1]}}]}}))],&mut Reference).unwrap();
    a
}
fn pattern() -> Value {
    json!({"name":"ties","part":"tie","base_frame":{"translation":[0.5,0.25,0.5],"rotation":[[1,0,0],[0,1,0],[0,0,1]]},"tolerance":1e-9,"pattern":{"kind":"path","resource":{"part":"guide","name":"source","kind":"clothoid","frame":{"translation":vec![2f64.powi(60);3],"rotation":[[1,0,0],[0,1,0],[0,0,1]]}},"distribution":{"kind":"count","count":lit(1.)},"start_margin":lit(1.),"end_margin":lit(0.),"anchor":[0.25,0.125,-0.25],"source_forward":[1,0,0],"source_up":[0,0,1],"target_up":[0,0,1],"orientation":"fixed_up","roll":lit(0.)}})
}
fn set(p: Value) -> Command {
    cmd(json!({"command":"set_patterns","patterns":[p]}))
}
#[test]
fn analytic_offset_publication_rejects_count_one_duplicates_and_off_origin_atomically() {
    let mut a = setup();
    let before = a.to_json().unwrap();
    for mode in ["one", "duplicates", "off_origin"] {
        let mut p = pattern();
        if mode == "duplicates" {
            p["pattern"]["distribution"] = json!({"kind":"count","count":lit(3.)});
            p["pattern"]["end_margin"] = lit(1.);
        }
        if mode == "off_origin" {
            p["pattern"]["resource"]["name"] = json!("off_origin");
            p["pattern"]["start_margin"] = lit(0.);
        }
        assert!(
            a.apply(a.revision(), mode, vec![set(p)], &mut Reference)
                .is_err()
        );
        assert_eq!(a.to_json().unwrap(), before);
    }
}
#[test]
fn analytic_offset_publication_allows_exact_zero_and_cancellation_shared_with_inspection() {
    let mut a = setup();
    let mut p = pattern();
    p["base_frame"]["translation"] = json!([0, 0, 0]);
    p["pattern"]["start_margin"] = lit(0.);
    p["pattern"]["anchor"] = json!([0, 0, 0]);
    a.apply(a.revision(), "zero", vec![set(p.clone())], &mut Reference)
        .unwrap();
    let r = a.inspect_path_pattern(a.revision(), "ties").unwrap();
    assert_eq!(r.stations[0].frame.translation, [2f32.powi(60); 3]);
    p["pattern"]["start_margin"] = lit(1.);
    p["pattern"]["anchor"] = json!([1, 0, 0]);
    a.apply(a.revision(), "cancel", vec![set(p)], &mut Reference)
        .unwrap();
    let r = a.inspect_path_pattern(a.revision(), "ties").unwrap();
    let desired = [2f32.powi(60); 3];
    assert_eq!(r.stations[0].frame.translation, desired);
    let assembly = a.resolve().unwrap();
    assert_eq!(assembly.instances[0].frame.translation, desired);
    // The existing report position is f64-rounded world coordinates.
    assert_eq!(r.stations[0].position, [2f64.powi(60); 3]);
    let mut p = pattern();
    p["pattern"]["resource"]["frame"]["translation"] = json!([0, 0, 0]);
    p["pattern"]["anchor"] = json!([0.25, 0, 0]);
    p["base_frame"]["translation"] = json!([0.5, 0, 0]);
    p["tolerance"] = json!(0.);
    a.apply(
        a.revision(),
        "distinct-report-domain",
        vec![set(p)],
        &mut Reference,
    )
    .unwrap();
    let r = a.inspect_path_pattern(a.revision(), "ties").unwrap();
    assert_eq!(r.stations[0].position, [1., 0., 0.]);
    assert_eq!(r.stations[0].frame.translation, [1.25, 0., 0.]);
}
