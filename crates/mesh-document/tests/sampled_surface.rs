//! Finite surface programs use the ordinary native document and CPU executor.
use mesh_document::{program::Program, *};
use mesh_model::{Operation, OperationPlan, PolyMesh};
use serde_json::{Value, json};
use std::collections::BTreeMap;

struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "sampled-surface-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn params() -> Value {
    json!({"u":{"range":[0,1],"segments":2,"periodic":false},"v":{"range":[0,1],"segments":2,"periodic":false},"position":[{"op":"u"},{"op":"v"},{"op":"scalar","value":0}],"orientation":"u_cross_v","coordinate_bound":10,"max_rounding_error":1e-6,"material":7})
}
fn program(p: Value) -> Program {
    serde_json::from_value(json!({"version":1,"parameters":{"amplitude":{"value":0.5000000000000001,"min":-2,"max":2}},"steps":[{"name":"sheet","action":{"kind":"sampled_surface","params":p}}]})).unwrap()
}
fn operation(p: Value) -> Operation {
    serde_json::from_value(json!({"kind":"sampled_surface","parameters":{"params":p}})).unwrap()
}
fn plan(p: Value) -> std::result::Result<OperationPlan, mesh_model::ModelError> {
    mesh_model::plan(&PolyMesh::default(), &operation(p))
}
fn update(d: &mut Document, name: &str, value: f64) -> Result<CommitReceipt> {
    d.apply_commands(
        name,
        vec![Command::SetParameters {
            values: BTreeMap::from([("amplitude".into(), value)]),
        }],
        &mut Reference,
    )
}
#[test]
fn native_parameter_edit_after_actual_reopen_preserves_expression_and_failure_is_atomic() {
    let mut p = params();
    p["position"][2] = json!({"op":"div","left":{"op":"mul","left":{"op":"u"},"right":{"op":"v"}},"right":{"op":"scalar","value":{"parameter":"amplitude"}}});
    let definition = program(p);
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "construct",
        vec![Command::DefineProgram {
            program: definition.clone(),
        }],
        &mut Reference,
    )
    .unwrap();
    assert_eq!(d.mesh().vertices.len(), 9);
    assert_eq!(d.mesh().faces.len(), 8);
    assert!(d.mesh().vertices.values().any(|p| *p == [1., 1., 2.]));
    assert!(
        d.mesh()
            .faces
            .values()
            .all(|f| f.material == 7 && f.vertices.len() == 3)
    );
    assert_eq!(d.content().outputs["sheet.faces"].entities.len(), 8);
    assert_eq!(d.content().outputs["sheet.edges.u_start"].entities.len(), 2);
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/local")
        .join(format!(
            "sampled-surface-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
    std::fs::create_dir_all(&path).unwrap();
    let checkpoint = path.join("surface.mesh.json");
    d.save(&checkpoint).unwrap();
    let mut reopened = Document::load(&checkpoint).unwrap();
    assert_eq!(
        reopened
            .content()
            .program
            .as_ref()
            .unwrap()
            .definition
            .parameters["amplitude"]
            .value
            .to_bits(),
        0.5000000000000001f64.to_bits()
    );
    assert_eq!(
        reopened.content().program.as_ref().unwrap().definition,
        definition
    );
    update(&mut reopened, "amplitude", 1.).unwrap();
    assert!(
        reopened
            .mesh()
            .vertices
            .values()
            .any(|p| *p == [1., 1., 1.])
    );
    let prior = reopened.to_json().unwrap();
    assert!(update(&mut reopened, "zero", 0.).is_err());
    assert_eq!(reopened.to_json().unwrap(), prior);
    assert!(update(&mut reopened, "bounds", 3.).is_err());
    assert_eq!(reopened.to_json().unwrap(), prior);
    reopened.save(&checkpoint).unwrap();
    let twice = Document::load(&checkpoint).unwrap();
    assert_eq!(twice.content(), reopened.content());
    assert_eq!(
        twice
            .content()
            .program
            .as_ref()
            .unwrap()
            .definition
            .parameters["amplitude"]
            .value,
        1.
    );
    assert_eq!(
        Document::from_json(&twice.to_current_json().unwrap())
            .unwrap()
            .content(),
        twice.content()
    );
    std::fs::remove_dir_all(path).unwrap();
}
#[test]
fn open_endpoints_orientation_uvs_and_finite_math_are_explicit() {
    let mut p = params();
    p["u"]["range"] = json!([0.1, 0.7]);
    p["u"]["segments"] = json!(3);
    p["orientation"] = json!("v_cross_u");
    p["position"][2] = json!({"op":"sub","left":{"op":"add","left":{"op":"sin","arg":{"op":"scalar","value":0}},"right":{"op":"cos","arg":{"op":"scalar","value":0}}},"right":{"op":"exp","arg":{"op":"scalar","value":0}}});
    let m = mesh_model::evaluate_reference(&plan(p).unwrap()).unwrap();
    assert!(m.vertices.values().any(|p| *p == [0.7f32, 1., 0.]));
    let f = m.faces.values().next().unwrap();
    let [a, b, c] = [0, 1, 2].map(|i| m.vertices[&f.vertices[i]]);
    assert!((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]) < 0.);
    assert_eq!(f.corner_uvs, vec![[0., 0.], [1. / 3., 0.5], [1. / 3., 0.]]);
}
#[test]
fn periodic_axis_shares_vertices_and_keeps_corner_uv_seam() {
    let mut p = params();
    p["u"] = json!({"range":[0,std::f64::consts::TAU],"segments":8,"periodic":true});
    p["position"] = json!([{"op":"cos","arg":{"op":"u"}},{"op":"sin","arg":{"op":"u"}},{"op":"v"}]);
    let planned = plan(p.clone()).unwrap();
    let m = mesh_model::evaluate_reference(&planned).unwrap();
    assert_eq!(m.vertices.len(), 24);
    assert_eq!(m.faces.len(), 32);
    assert!(!planned.edge_roles.contains_key("u_start"));
    assert_eq!(planned.edge_roles["v_start"].len(), 8);
    assert!(
        m.faces
            .values()
            .any(|f| f.corner_uvs.iter().any(|uv| uv[0] == 1.))
    );
    assert!(
        m.faces
            .values()
            .any(|f| f.corner_uvs.iter().any(|uv| uv[0] == 0.))
    );
    p["position"][0] = json!({"op":"u"});
    assert!(plan(p).is_err());
}
#[test]
fn invalid_domains_math_precision_and_resource_budgets_reject() {
    for patch in [
        json!({"range":[1,1],"segments":2,"periodic":false}),
        json!({"range":[1,0],"segments":2,"periodic":false}),
        json!({"range":[0,1],"segments":257,"periodic":false}),
        json!({"range":[0,1],"segments":2,"periodic":true}),
    ] {
        let mut p = params();
        p["u"] = patch;
        assert!(plan(p).is_err());
    }
    let mut p = params();
    p["u"]["segments"] = json!(256);
    p["v"]["segments"] = json!(256);
    assert!(plan(p).is_err());
    for expression in [
        json!({"op":"div","left":{"op":"scalar","value":1},"right":{"op":"scalar","value":0}}),
        json!({"op":"exp","arg":{"op":"scalar","value":1000}}),
    ] {
        let mut p = params();
        p["position"][2] = expression;
        assert!(plan(p).is_err());
    }
    let mut e = json!({"op":"u"});
    for _ in 0..32 {
        e = json!({"op":"sin","arg":e});
    }
    let mut p = params();
    p["position"][0] = e;
    assert!(plan(p).is_err());
    let mut p = params();
    p["coordinate_bound"] = json!(1.00000007);
    p["position"][2] = json!({"op":"scalar","value":1.000000065});
    assert!(
        plan(p).is_err(),
        "represented rounding must remain inside coordinate bound"
    );
    let mut p = params();
    p["max_rounding_error"] = json!(0);
    p["position"][2] = json!({"op":"scalar","value":0.1});
    assert!(plan(p).is_err());
    let mut p = params();
    p["position"][2] = json!({"op":"scalar","value":1e-300});
    assert!(plan(p).is_err());
    let mut malformed = mesh_model::evaluate_reference(&plan(params()).unwrap()).unwrap();
    malformed
        .faces
        .values_mut()
        .next()
        .unwrap()
        .vertices
        .clear();
    assert!(mesh_model::plan(&malformed, &operation(params())).is_err());
}
#[test]
fn discoverable_native_action_preserves_scalar_schema() {
    let description = mesh_document::schema::describe_operation("sampled_surface").unwrap();
    assert!(description["schemas"]["selection_operation"].is_null());
    assert!(description["schemas"]["program_edit"].is_null());
    assert!(description["schemas"]["program_action"].is_object());
    assert_eq!(
        description["examples"]["direct_operation"]["kind"],
        "sampled_surface"
    );
    let direct: Operation =
        serde_json::from_value(description["examples"]["direct_operation"].clone()).unwrap();
    assert!(matches!(direct, Operation::SampledSurface { .. }));
    assert!(
        serde_json::from_value::<Operation>(json!({"kind":"sampled_surface","params":params()}))
            .is_err()
    );
    assert!(
        mesh_document::schema::bundle()
            .to_string()
            .contains("sampled_surface")
    );
}

#[test]
fn expression_nodes_and_program_evaluation_budget_reject_before_generation() {
    let mut expression = json!({"op":"u"});
    for _ in 0..7 {
        expression = json!({"op":"add","left":expression.clone(),"right":expression});
    }
    let mut p = params();
    p["position"][0] = expression;
    assert!(plan(p).is_err());
    let mut expression = json!({"op":"scalar","value":0});
    for _ in 0..6 {
        expression = json!({"op":"add","left":expression.clone(),"right":expression});
    }
    let mut p = params();
    p["position"][2] = expression;
    p["u"]["segments"] = json!(90);
    p["v"]["segments"] = json!(90);
    let mut definition = program(p);
    definition.steps.push(definition.steps[0].clone());
    definition.steps[1].name = "other".into();
    let error = definition.validate().unwrap_err().to_string();
    assert!(error.contains("2000000"), "{error}");
}

#[test]
fn append_preserves_source_fields_and_both_periodic_axes_are_closed() {
    let mut source = mesh_model::evaluate_reference(&plan(params()).unwrap()).unwrap();
    for p in source.vertices.values_mut() {
        p[0] += 10.;
    }
    for f in source.faces.values_mut() {
        f.material = 9;
        f.shading = mesh_model::FaceShading::Smooth;
    }
    for e in source.edges.values_mut() {
        e.crease = 0.5;
        e.seam = true;
    }
    let old = source.clone();
    let appended =
        mesh_model::evaluate_reference(&mesh_model::plan(&source, &operation(params())).unwrap())
            .unwrap();
    for (id, v) in &old.vertices {
        assert_eq!(appended.vertices[id], *v);
    }
    for (id, f) in &old.faces {
        assert_eq!(&appended.faces[id], f);
    }
    for (id, e) in &old.edges {
        assert_eq!(&appended.edges[id], e);
    }
    assert_eq!(appended.game_attributes, old.game_attributes);
    let mut p = params();
    p["u"] = json!({"range":[0,std::f64::consts::TAU],"segments":8,"periodic":true});
    p["v"] = p["u"].clone();
    let radius =
        json!({"op":"add","left":{"op":"scalar","value":2},"right":{"op":"cos","arg":{"op":"v"}}});
    p["position"] = json!([{"op":"mul","left":radius.clone(),"right":{"op":"cos","arg":{"op":"u"}}},{"op":"mul","left":radius,"right":{"op":"sin","arg":{"op":"u"}}},{"op":"sin","arg":{"op":"v"}}]);
    let planned = plan(p.clone()).unwrap();
    let mesh = mesh_model::evaluate_reference(&planned).unwrap();
    assert_eq!(mesh.vertices.len(), 64);
    assert_eq!(mesh.faces.len(), 128);
    assert!(planned.edge_roles["boundary"].is_empty());
    assert!(!planned.edge_roles.contains_key("v_start"));
    let baseline = p["position"][0].clone();
    p["position"][0] = json!({"op":"add","left":baseline,"right":{"op":"mul","left":{"op":"scalar","value":1e-7},"right":{"op":"add","left":{"op":"u"},"right":{"op":"v"}}}});
    assert!(plan(p).unwrap_err().to_string().contains("periodic seam"));
}
