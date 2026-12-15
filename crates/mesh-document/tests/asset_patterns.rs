//! Bounded asset recipes verified with an explicit CPU recipe oracle.
use mesh_document::{
    Executor,
    local_parts::{AssetDocument, Command},
};
use mesh_model::{OperationPlan, PolyMesh};
use serde_json::{Value, json};
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "asset-pattern-reference"
    }
    fn execute(&mut self, plan: &OperationPlan) -> Result<PolyMesh, String> {
        mesh_model::evaluate_reference(plan).map_err(|e| e.to_string())
    }
}
fn cmd(v: Value) -> Command {
    serde_json::from_value(v).unwrap()
}
fn lit(v: f64) -> Value {
    json!({"kind":"literal","value":v})
}
fn control(n: &str) -> Value {
    json!({"kind":"reference","name":n})
}
fn frame(p: [f64; 3]) -> Value {
    json!({"translation":p,"rotation":[[1,0,0],[0,1,0],[0,0,1]]})
}
fn pattern(kind: Value) -> Value {
    json!({"name":"copies","part":"unit","base_frame":frame([2.,0.,0.]),"pattern":kind,"tolerance":1e-6})
}
fn linear(n: Value) -> Value {
    pattern(json!({"kind":"linear","count":n,"spacing":[control("spacing"),lit(0.),lit(0.)]}))
}
fn patterns(p: Value) -> Command {
    cmd(json!({"command":"set_patterns","patterns":p}))
}
fn update(name: &str, v: f64) -> Command {
    cmd(json!({"command":"set_asset_parameters","values":{name:v}}))
}
fn setup() -> AssetDocument {
    let mut a = AssetDocument::new().unwrap();
    a.apply(0,"source",vec![cmd(json!({"command":"define_part","name":"unit","program":{"version":1,"parameters":{},"steps":[{"name":"body","action":{"kind":"box","size":[1.,1.,1.]}}]},"sockets":{"socket":frame([0.,0.,0.])}})),cmd(json!({"command":"set_parametric","definition":{"parameters":{"count":{"value":2.,"min":0.,"max":1024.},"spacing":{"value":3.,"min":-100.,"max":100.},"angle":{"value":0.,"min":-10.,"max":10.}},"derived":{},"bindings":[]}}))],&mut Reference).unwrap();
    a
}
fn pos(a: &AssetDocument, n: &str) -> [f32; 3] {
    a.resolve()
        .unwrap()
        .instances
        .into_iter()
        .find(|i| i.name == n)
        .unwrap()
        .frame
        .translation
}
fn assert_pos(a: [f32; 3], b: [f32; 3]) {
    for i in 0..3 {
        assert!((a[i] - b[i]).abs() < 1e-5, "{a:?} != {b:?}");
    }
}
#[test]
fn linear_count_spacing_preview_identity_and_zero_removal() {
    let mut a = setup();
    a.apply(
        1,
        "pattern",
        vec![patterns(json!([linear(control("count"))]))],
        &mut Reference,
    )
    .unwrap();
    assert_pos(pos(&a, "copies[1]"), [5., 0., 0.]);
    let source = a.part("unit").unwrap().to_json().unwrap();
    let before = a.to_json().unwrap();
    let changes = a.preview(
        2,
        vec![update("count", 3.), update("spacing", 4.)],
        &mut Reference,
    );
    // One shared-parameter command per batch is deliberate.
    assert!(!changes.valid);
    let edit = cmd(json!({"command":"set_asset_parameters","values":{"count":3.,"spacing":4.}}));
    let changes = a
        .preview(2, vec![edit.clone()], &mut Reference)
        .changes
        .unwrap();
    assert_eq!(changes.added_instances, vec!["copies[2]"]);
    assert!(changes.removed_instances.is_empty());
    assert_eq!(a.to_json().unwrap(), before);
    a.apply(2, "grow", vec![edit], &mut Reference).unwrap();
    assert_pos(pos(&a, "copies[1]"), [6., 0., 0.]);
    assert_eq!(a.inspect().pattern_membership["copies[2]"].index, vec![2]);
    assert_eq!(a.part("unit").unwrap().to_json().unwrap(), source);
    let p = a.preview(3, vec![update("count", 0.)], &mut Reference);
    assert_eq!(p.changes.unwrap().removed_instances.len(), 3);
    a.apply(3, "clear", vec![patterns(json!([]))], &mut Reference)
        .unwrap();
    assert!(a.inspect().instances.is_empty());
}
#[test]
fn grid_radial_and_prototype_rotation_have_predictable_geometry() {
    let mut a = setup();
    a.apply(1,"grid",vec![patterns(json!([pattern(json!({"kind":"grid","counts":[lit(2.),lit(3.)],"spacing":[[lit(0.),lit(4.),lit(0.)],[lit(3.),lit(0.),lit(0.)]]}))]))],&mut Reference).unwrap();
    assert_pos(pos(&a, "copies[1,2]"), [8., 4., 0.]);
    let mut radial = pattern(
        json!({"kind":"radial","count":lit(4.),"pivot":[0.,0.,0.],"axis":[0.,0.,1.],"angle_step":lit(std::f64::consts::FRAC_PI_2)}),
    );
    radial["rotation"] = json!({"pivot":[0.,0.,0.],"axis":[1.,0.,0.],"angle":control("angle")});
    a.apply(2, "radial", vec![patterns(json!([radial]))], &mut Reference)
        .unwrap();
    assert_pos(pos(&a, "copies[1]"), [0., 2., 0.]);
    assert_pos(pos(&a, "copies[2]"), [-2., 0., 0.]);
    let r = a.resolve().unwrap().instances[1].frame.rotation;
    assert!((r[1][0] - 1.).abs() < 1e-6);
}
#[test]
fn invalid_counts_collisions_broken_snap_and_limits_are_atomic() {
    let mut a = setup();
    a.apply(
        1,
        "pattern",
        vec![patterns(json!([linear(control("count"))]))],
        &mut Reference,
    )
    .unwrap();
    let before = a.to_json().unwrap();
    for n in [1.5, 1024.] {
        let p = a.preview(2, vec![update("count", n)], &mut Reference);
        if n == 1.5 {
            assert!(!p.valid);
        } else {
            assert!(p.valid);
        }
    }
    let snap = cmd(
        json!({"command":"set_instances","instances":[{"name":"attached","part":"unit","placement":{"kind":"snap","target_instance":"copies[1]","target_socket":"socket","source_socket":"socket"}}]}),
    );
    a.apply(2, "snap", vec![snap], &mut Reference).unwrap();
    let snap_before = a.to_json().unwrap();
    let bad = a.preview(3, vec![update("count", 1.)], &mut Reference);
    assert!(!bad.valid);
    assert!(bad.diagnostic.unwrap().message.contains("snap target"));
    assert!(
        a.apply(3, "bad", vec![update("count", 1.)], &mut Reference)
            .is_err()
    );
    assert_eq!(a.to_json().unwrap(), snap_before);
    let collision = cmd(
        json!({"command":"set_instances","instances":[{"name":"copies[0]","part":"unit","placement":{"kind":"frame","frame":frame([0.,0.,0.])}}]}),
    );
    assert!(!a.preview(3, vec![collision], &mut Reference).valid);
    assert!(
        !a.preview(3, vec![update("count", 1024.)], &mut Reference)
            .valid
    );
    assert_ne!(a.to_json().unwrap(), before);
}
#[test]
fn standalone_rotation_absolute_recovery_and_authored_translation_coexist() {
    let mut a = setup();
    let instances = cmd(
        json!({"command":"set_instances","instances":[{"name":"hinge","part":"unit","placement":{"kind":"frame","frame":frame([2.,10.,0.])}},{"name":"offset","part":"unit","placement":{"kind":"frame","frame":frame([0.,0.,0.])}}]}),
    );
    let d = cmd(
        json!({"command":"set_parametric","definition":{"parameters":{"angle":{"value":0.,"min":-10.,"max":10.}},"derived":{},"bindings":[{"kind":"instance_rotation","instance":"hinge","base_frame":frame([2.,10.,0.]),"pivot":[0.,10.,0.],"axis":[0.,0.,1.],"angle":control("angle"),"tolerance":1e-6},{"kind":"instance_translation","instance":"offset","value":[control("angle"),lit(0.),lit(0.)],"tolerance":1e-6}]}}),
    );
    let static_linear =
        pattern(json!({"kind":"linear","count":lit(2.),"spacing":[lit(3.),lit(0.),lit(0.)]}));
    a.apply(
        1,
        "controls",
        vec![instances, d, patterns(json!([static_linear]))],
        &mut Reference,
    )
    .unwrap();
    a.apply(
        2,
        "rotate",
        vec![update("angle", std::f64::consts::FRAC_PI_2)],
        &mut Reference,
    )
    .unwrap();
    assert_pos(pos(&a, "hinge"), [0., 12., 0.]);
    assert_pos(pos(&a, "offset"), [std::f32::consts::FRAC_PI_2, 0., 0.]);
    let mut loaded = AssetDocument::from_json(&a.to_json().unwrap()).unwrap();
    loaded
        .apply(3, "back", vec![update("angle", 0.)], &mut Reference)
        .unwrap();
    assert_eq!(pos(&loaded, "hinge"), [2., 10., 0.]);
    loaded.undo(4).unwrap();
    assert_pos(pos(&loaded, "hinge"), [0., 12., 0.]);
    assert!(loaded.inspect().can_redo);
}
#[test]
fn prototype_controls_and_expression_budget_are_shared_and_checked() {
    let mut a = setup();
    let mut p = linear(control("count"));
    p["rotation"] = json!({"pivot":[0.,0.,0.],"axis":[0.,0.,1.],"angle":control("angle")});
    p["translation"] = json!([control("spacing"), lit(1.), lit(0.)]);
    a.apply(1, "prototype", vec![patterns(json!([p]))], &mut Reference)
        .unwrap();
    a.apply(
        2,
        "tilt",
        vec![update("angle", std::f64::consts::FRAC_PI_2)],
        &mut Reference,
    )
    .unwrap();
    assert_eq!(pos(&a, "copies[0]"), [3., 1., 0.]);
    assert_eq!(pos(&a, "copies[1]"), [6., 1., 0.]);
    let mut deep = lit(0.);
    for _ in 0..32 {
        deep = json!({"kind":"negate","value":deep});
    }
    assert!(
        !a.preview(3, vec![patterns(json!([linear(deep)]))], &mut Reference)
            .valid
    );
    let mut nonunit = linear(lit(0.));
    nonunit["rotation"] = json!({"pivot":[0.,0.,0.],"axis":[0.,0.,2.],"angle":lit(0.)});
    assert!(
        !a.preview(3, vec![patterns(json!([nonunit]))], &mut Reference)
            .valid
    );
}
