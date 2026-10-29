//! CPU reference program resource, regeneration, and persistence contracts.
use mesh_document::{program::Program, *};
use mesh_model::{OperationPlan, PolyMesh};
use serde_json::{Value, json};
use std::collections::BTreeMap;
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "surface-resource-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn program(steps: Vec<Value>) -> Program {
    serde_json::from_value(json!({"version":1,"parameters":{"width":{"value":2.000000000000001,"min":0,"max":4}},"steps":steps})).unwrap()
}
fn source() -> Value {
    json!({"name":"source","action":{"kind":"define_profile","outer":{"kind":"rectangle","center":[0,0],"size":[{"parameter":"width"},2]},"holes":[]}})
}
fn prepared() -> Value {
    json!({"name":"prepared","action":{"kind":"resample_profile","profile":"source","outer":{"edge_intervals":[2,2,2,2],"seam_offset":1},"holes":[]}})
}
fn section() -> Value {
    json!({"name":"section","action":{"kind":"define_open_section","points":[[0,0],[0.5,0.3],[1,0]]}})
}
fn path() -> Value {
    json!({"name":"path","action":{"kind":"define_path","points":[[0,0,0],[0,0,4]]}})
}
fn build(p: Program) -> Document {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "construct",
        vec![Command::DefineProgram { program: p }],
        &mut Reference,
    )
    .unwrap();
    d
}
#[test]
fn prepared_profile_preserves_f64_corners_and_explicit_correspondence() {
    let p = program(vec![source(), prepared()]);
    let r = p.inspect_profile("prepared").unwrap();
    assert_eq!(
        r.source.outer.points[1][0].to_bits(),
        (2.000000000000001f64 / 2.).to_bits()
    );
    assert_eq!(r.loops[0].points.len(), 8);
    for corner in &r.source.outer.points {
        assert!(r.loops[0].points.contains(corner));
    }
    let d = build(p);
    assert!(d.mesh().vertices.is_empty());
}
#[test]
fn surfaces_regenerate_atomically_and_roundtrip_native_full_and_current() {
    let p = program(vec![
        source(),
        prepared(),
        path(),
        json!({"name":"loft","action":{"kind":"path_loft_resources","path":"path","initial_up":[0,1,0],"stations":[{"profile":"prepared","distance":0,"rotation_degrees":0},{"profile":"prepared","distance":4,"rotation_degrees":0}],"material":7}}),
    ]);
    let mut d = build(p);
    let original = d.content().clone();
    assert_eq!(d.mesh().faces.len(), 10);
    assert!(d.mesh().faces.values().all(|f| f.material == 7));
    let xs = d.mesh().vertices.values().map(|p| p[0]);
    assert_eq!(xs.clone().fold(f32::INFINITY, f32::min), -1.);
    assert_eq!(xs.fold(f32::NEG_INFINITY, f32::max), 1.);
    d.apply_commands(
        "width",
        vec![Command::SetParameters {
            values: BTreeMap::from([("width".into(), 3.)]),
        }],
        &mut Reference,
    )
    .unwrap();
    let changed = d.content().clone();
    assert_ne!(changed, original);
    let revision = d.revision();
    let history = d.history();
    assert!(
        d.apply_commands(
            "invalid",
            vec![Command::SetParameters {
                values: BTreeMap::from([("width".into(), 0.)])
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &changed);
    assert_eq!(d.revision(), revision);
    assert_eq!(d.history(), history);
    d.undo().unwrap();
    assert_eq!(d.content(), &original);
    d.redo().unwrap();
    assert_eq!(d.content(), &changed);
    for text in [d.to_json().unwrap(), d.to_current_json().unwrap()] {
        assert_eq!(Document::from_json(&text).unwrap().content(), &changed);
    }
}
#[test]
fn all_surface_consumers_accept_local_resources() {
    for consumer in [
        json!({"name":"surface","action":{"kind":"profile_transition_resources","sections":[{"profile":"prepared","origin":[0,0,0],"axis_u":[1,0,0],"axis_v":[0,1,0]},{"profile":"prepared","origin":[0,0,4],"axis_u":[1,0,0],"axis_v":[0,1,0]}],"material":4}}),
        json!({"name":"surface","action":{"kind":"two_rail_sweep_resources","left_rail":"path","right_rail":"right","stations":[[0,0],[4,4]],"section":"section","material":4}}),
        json!({"name":"surface","action":{"kind":"open_section_sweep_resources","path":"path","section":"section","initial_up":[0,1,0],"material":4}}),
    ] {
        let p = program(vec![
            source(),
            prepared(),
            path(),
            json!({"name":"right","action":{"kind":"define_path","points":[[2,0,0],[2,0,4]]}}),
            section(),
            consumer,
        ]);
        let d = build(p);
        assert!(!d.mesh().faces.is_empty());
        assert!(d.mesh().faces.values().all(|f| f.material == 4));
    }
}
#[test]
fn unused_definitions_missing_wrong_kind_forward_scope_and_lowering_reject() {
    let mut wrong = prepared();
    wrong["action"]["profile"] = json!("path");
    let mut missing = prepared();
    missing["action"]["profile"] = json!("absent");
    let mut bad_sampling = prepared();
    bad_sampling["action"]["outer"]["edge_intervals"] = json!([2, 2, 2]);
    for steps in [
        vec![prepared(), source()],
        vec![path(), wrong],
        vec![missing],
        vec![source(), bad_sampling],
        vec![
            json!({"name":"collapsed","action":{"kind":"define_open_section","points":[[100000000,0],[100000001,0]]}}),
        ],
        vec![
            source(),
            json!({"name":"body","action":{"kind":"body","steps":[prepared()]}}),
        ],
    ] {
        let mut d = Document::new(PolyMesh::default()).unwrap();
        let before = d.content().clone();
        let rev = d.revision();
        assert!(
            d.apply_commands(
                "bad",
                vec![Command::DefineProgram {
                    program: program(steps)
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), rev);
    }
}
#[test]
fn different_source_counts_and_named_holes_have_explicit_matching_samples() {
    let p = program(vec![
        json!({"name":"circle","action":{"kind":"define_profile","outer":{"kind":"circle","center":[0,0],"radius":2,"segments":8},"holes":[{"name":"vent","shape":{"kind":"rectangle","center":[0,0],"size":[0.5,0.5]}}]}}),
        json!({"name":"sampled","action":{"kind":"resample_profile","profile":"circle","outer":{"edge_intervals":[1,1,1,1,1,1,1,1],"seam_offset":0},"holes":[{"name":"vent","sampling":{"edge_intervals":[1,1,1,1],"seam_offset":0}}]}}),
    ]);
    let report = p.inspect_profile("sampled").unwrap();
    assert_eq!(report.loops[0].points.len(), 8);
    assert_eq!(report.loops[1].name, "vent");
    assert_eq!(report.loops[1].points.len(), 4);
}
#[test]
fn prepared_profiles_compose_with_legacy_loft_without_mutating_source() {
    let mut steps = vec![source(), prepared()];
    steps.push(json!({"name":"legacy","action":{"kind":"loft_resources","sections":[{"profile":"prepared","origin":[0,0,0],"axis_u":[1,0,0],"axis_v":[0,1,0]},{"profile":"prepared","origin":[0,0,4],"axis_u":[1,0,0],"axis_v":[0,1,0]}],"material":6}}));
    let d = build(program(steps));
    assert_eq!(d.mesh().faces.len(), 10);
    let p = &d.content().program.as_ref().unwrap().definition;
    let report = p.inspect_profile("prepared").unwrap();
    assert_eq!(report.source.outer.points.len(), 4);
    assert_eq!(report.loops[0].points.len(), 8);
}
#[test]
fn circle_to_rectangle_transition_uses_authored_edge_intervals() {
    let steps = vec![
        source(),
        prepared(),
        json!({"name":"circle","action":{"kind":"define_profile","outer":{"kind":"circle","center":[0,0],"radius":1,"segments":8},"holes":[]}}),
        json!({"name":"round","action":{"kind":"resample_profile","profile":"circle","outer":{"edge_intervals":[1,1,1,1,1,1,1,1],"seam_offset":6},"holes":[]}}),
        json!({"name":"transition","action":{"kind":"profile_transition_resources","sections":[{"profile":"round","origin":[0,0,0],"axis_u":[1,0,0],"axis_v":[0,1,0]},{"profile":"prepared","origin":[0,0,4],"axis_u":[1,0,0],"axis_v":[0,1,0]}],"material":2}}),
    ];
    let d = build(program(steps));
    assert_eq!(d.mesh().faces.len(), 10);
    assert_eq!(d.mesh().vertices.len(), 16);
    assert_eq!(d.mesh().vertices.values().filter(|p| p[2] == 0.).count(), 8);
    assert_eq!(d.mesh().vertices.values().filter(|p| p[2] == 4.).count(), 8);
}
#[test]
fn raw_profile_inspection_preserves_authored_f64_and_checks_names() {
    let p = program(vec![source(), section()]);
    let report = p.inspect_profile("source").unwrap();
    assert_eq!(
        report.source.outer.points[1][0].to_bits(),
        (2.000000000000001f64 / 2.).to_bits()
    );
    assert_eq!(report.source.outer.edge_intervals, vec![1; 4]);
    assert_eq!(report.source.outer.seam_offset, 0);
    assert_eq!(report.loops[0].points.len(), 4);
    assert!(p.inspect_profile("absent").is_err());
    assert!(p.inspect_profile("section").is_err());
}
#[test]
fn unused_open_section_rejects_nonzero_component_underflow() {
    let p = program(vec![
        json!({"name":"underflow","action":{"kind":"define_open_section","points":[[0,1e-100],[1,1e-100]]}}),
    ]);
    let error = p.validate().unwrap_err().to_string();
    assert!(error.contains("f32"), "{error}");
}
