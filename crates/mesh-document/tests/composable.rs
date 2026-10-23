use mesh_document::{program::Program, *};
use mesh_model::*;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;
#[derive(Default)]
struct Reference {
    calls: usize,
}
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        self.calls += 1;
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
#[derive(Serialize, Deserialize)]
struct State {
    document_id: String,
    schema: u32,
    capabilities: Vec<String>,
    revision: u64,
    next_id: u64,
    content: Content,
    history: Vec<Entry>,
    cursor: usize,
    requests: BTreeMap<String, Request>,
}
#[derive(Serialize, Deserialize)]
struct Entry {
    before: Content,
    after: Content,
    commands: Vec<Command>,
    receipt: CommitReceipt,
    operation_version: u32,
}
#[derive(Serialize, Deserialize)]
struct Request {
    commands: Vec<Command>,
    receipt: CommitReceipt,
}
fn volume(m: &PolyMesh) -> f64 {
    m.faces
        .values()
        .flat_map(|f| {
            face_triangles(m, f)
                .unwrap()
                .into_iter()
                .map(move |t| t.map(|i| m.vertices[&f.vertices[i]].map(f64::from)))
        })
        .map(|[a, b, c]| {
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}

fn bracket() -> Program {
    serde_json::from_str(include_str!(
        "../../../artifacts/composable-bracket/bracket-program.json"
    ))
    .unwrap()
}
#[test]
fn mounting_bracket_repeated_cuts_and_reusable_edited_bodies() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let mut e = Reference::default();
    d.apply_commands(
        "bracket",
        vec![Command::DefineProgram { program: bracket() }],
        &mut e,
    )
    .unwrap();
    let expected =
        120. - 8. - 4. * (4. * 0.375f64.powi(2) * (std::f64::consts::PI / 4.).sin()) * 2. + 3.;
    assert!(
        (volume(d.mesh()) - expected).abs() < 1e-4,
        "{} vs {}",
        volume(d.mesh()),
        expected
    );
    assert!(
        !d.content().outputs["pocket.operand.floor"]
            .entities
            .is_empty()
    );
    assert!(
        !d.content().outputs["pocket.edges.intersection"]
            .entities
            .is_empty()
    );
    for i in 1..=4 {
        assert!(
            !d.content().outputs[&format!("hole_{i}.cut_surfaces")]
                .entities
                .is_empty()
        );
    }
    assert_eq!(
        Document::from_json(&d.to_json().unwrap())
            .unwrap()
            .content(),
        d.content()
    );
    assert!(
        Document::from_json(&without_composable(&d))
            .err()
            .unwrap()
            .to_string()
            .contains("requires composable_solids_v1")
    );
    let before = d.content().clone();
    let revision = d.revision();
    for (name, value) in [("depth", 0.), ("radius", 0.), ("radius", 1.)] {
        let error = d
            .apply_commands(
                format!("bad-{name}-{value}"),
                vec![Command::SetParameters {
                    values: BTreeMap::from([(name.into(), value)]),
                }],
                &mut e,
            )
            .unwrap_err();
        assert!(matches!(error, DocumentError::Program { .. }));
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), revision);
    }
    d.apply_commands(
        "resize",
        vec![Command::SetParameters {
            values: BTreeMap::from([
                ("width".into(), 12.),
                ("spacing".into(), 7.5),
                ("depth".into(), 0.75),
            ]),
        }],
        &mut e,
    )
    .unwrap();
    assert!(
        (volume(d.mesh())
            - (144. - 6. - 4. * (4. * 0.375f64.powi(2) * (std::f64::consts::PI / 4.).sin()) * 2.
                + 3.))
            .abs()
            < 1e-4
    );
    let after = d.content().clone();
    d.undo().unwrap();
    assert_eq!(d.content(), &before);
    d.redo().unwrap();
    assert_eq!(d.content(), &after);
    let calls = e.calls;
    d.apply_commands(
        "resize",
        vec![Command::SetParameters {
            values: BTreeMap::from([
                ("width".into(), 12.),
                ("spacing".into(), 7.5),
                ("depth".into(), 0.75),
            ]),
        }],
        &mut e,
    )
    .unwrap();
    assert_eq!(e.calls, calls);
    let mut reopened = Document::from_json(&d.to_json().unwrap()).unwrap();
    reopened
        .apply_commands(
            "reopen-edit",
            vec![Command::SetParameters {
                values: BTreeMap::from([("depth".into(), 1.)]),
            }],
            &mut e,
        )
        .unwrap();
    assert!(
        !reopened.content().outputs["pocket.operand.floor"]
            .entities
            .is_empty()
    );
}
fn without_composable(d: &Document) -> String {
    let mut s: State = serde_json::from_value(
        serde_json::from_str::<serde_json::Value>(&d.to_json().unwrap()).unwrap()["payload"]
            .clone(),
    )
    .unwrap();
    s.capabilities.retain(|c| {
        c != "composable_solids_v1"
            && c != "modeling_primitives_v1"
            && c != "mechanical_modeling_v1"
            && c != "angled_modeling_v1"
            && c != "game_assets_v1"
            && c != "modular_game_assets_v1"
            && c != "articulated_game_assets_v1"
            && c != "curved_hard_surface_v1"
            && c != "surface_detailing_v1"
            && c != "shell_finishing_v1"
            && c != "opening_rims_v1"
            && c != "shaped_opening_rims_v1"
            && c != "concave_profile_offsets_v1"
            && c != "panel_seats_v1"
            && c != "profile_append_v1"
            && c != "edited_opening_rims_v1"
            && c != "connected_bevel_v1"
            && c != "rounded_bevel_v1"
            && c != "integrated_pockets_v1"
            && c != "feature_finishing_v1"
            && c != "closed_features_v1"
            && c != "mesh_edit_primitives_v1"
            && c != "local_mesh_modeling_v1"
            && c != "topology_editing_v1"
            && c != "mesh_shaping_v1"
            && c != "edge_frame_primitives_v1"
            && c != "loop_connections_v1"
            && c != "boundary_shape_primitives_v1"
            && c != "elbow_modeling_primitives_v1"
            && c != "shoulder_modeling_primitives_v1"
            && c != "wrist_topology_primitives_v1"
            && c != "character_modeling_v1"
            && c != "organic_character_tools_v1"
            && c != "anatomy_modeling_tools_v1"
            && c != "facial_modeling_tools_v1"
            && c != "subdivision_topology_tools_v1"
            && c != "quad_region_inset_v1"
            && c != "curved_region_extrusion_v1"
            && c != "fit_loop_curve_v1"
            && c != "extrude_normal_region_v1"
            && c != "inset_curved_region_v1"
            && c != "fit_patch_boundary_v1"
            && c != "solved_quad_junction_v1"
            && c != "fit_edge_chain_v1"
            && c != "partial_quad_strip_remove_v1"
            && c != "solved_partial_quad_strip_remove_v1"
            && c != "quad_pole_relocate_v1"
            && c != "partial_quad_strip_insert_v1"
            && c != "quad_pole_route_v1"
            && c != "quad_support_rows_v1"
            && c != "subdivision_patch_fair_v1"
            && c != "curved_quad_editing_v1"
            && c != "surface_attachments_v1"
            && c != "finishing_attributes_v1"
            && c != "fitted_panels_v1"
            && c != "prismatic_bevel_v1"
    });
    let hash = serde_json::to_vec(&s)
        .unwrap()
        .iter()
        .fold(0xcbf29ce484222325u64, |h, b| {
            (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
        });
    serde_json::to_string(
        &json!({"schema":1,"checksum":format!("fnv1a64:{hash:016x}"),"payload":s}),
    )
    .unwrap()
}
#[test]
fn named_body_validation_rejects_forward_nested_and_wrong_kind_dependencies() {
    let base = serde_json::to_value(bracket()).unwrap();
    let mut forward = base.clone();
    forward["steps"].as_array_mut().unwrap().swap(0, 4);
    assert!(
        serde_json::from_value::<Program>(forward)
            .unwrap()
            .validate()
            .is_err()
    );
    let mut nested = base.clone();
    nested["steps"][0]["action"]["steps"][0] = base["steps"][1].clone();
    assert!(
        serde_json::from_value::<Program>(nested)
            .unwrap()
            .validate()
            .is_err()
    );
    let mut wrong = base.clone();
    wrong["steps"][0]["action"]["outputs"]["floor"]["entity_kind"] = json!("edge");
    assert!(
        serde_json::from_value::<Program>(wrong)
            .unwrap()
            .validate()
            .is_err()
    );
    let mut missing = base;
    missing["steps"][4]["action"]["body"] = json!("plate");
    assert!(
        serde_json::from_value::<Program>(missing)
            .unwrap()
            .validate()
            .is_err()
    );
}
#[test]
fn capability_guard_includes_raw_requests_after_undo_and_branch() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let mut e = Reference::default();
    assert!(Document::from_json(&without_composable(&d)).is_ok());
    d.apply(
        "box",
        vec![Operation::Primitive(Primitive::Box { size: [2.; 3] })],
        &mut e,
    )
    .unwrap();
    let operand = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [1.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    d.apply(
        "cavity",
        vec![Operation::BooleanSolid {
            kind: BooleanKind::Difference,
            operand: Box::new(operand),
            operand_roles: Default::default(),
        }],
        &mut e,
    )
    .unwrap();
    assert!(
        Document::from_json(&without_composable(&d))
            .err()
            .unwrap()
            .to_string()
            .contains("requires composable_solids_v1")
    );
    d.undo().unwrap();
    d.apply(
        "branch",
        vec![Operation::SetMaterial {
            faces: d.mesh().faces.keys().copied().collect(),
            material: 8,
        }],
        &mut e,
    )
    .unwrap();
    assert!(
        Document::from_json(&without_composable(&d))
            .err()
            .unwrap()
            .to_string()
            .contains("requires composable_solids_v1")
    );
}
#[test]
fn named_body_uses_the_configured_executor_and_failure_is_atomic() {
    struct Fail {
        calls: usize,
    }
    impl Executor for Fail {
        fn backend_name(&self) -> &str {
            "injected-body-failure"
        }
        fn execute(&mut self, _: &OperationPlan) -> std::result::Result<PolyMesh, String> {
            self.calls += 1;
            Err("body device failure".into())
        }
    }
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let before = d.content().clone();
    let mut e = Fail { calls: 0 };
    let err = d
        .apply_commands(
            "fail",
            vec![Command::DefineProgram { program: bracket() }],
            &mut e,
        )
        .unwrap_err();
    assert_eq!(e.calls, 1);
    let DocumentError::Program {
        step,
        source: Some(inner),
        ..
    } = err
    else {
        panic!("expected an attributed body failure");
    };
    assert_eq!(step.as_deref(), Some("pocket_tool"));
    let DocumentError::Program {
        step,
        source: Some(cause),
        ..
    } = *inner
    else {
        panic!("expected the original body-local failure");
    };
    assert_eq!(step.as_deref(), Some("blank"));
    assert!(
        matches!(*cause, DocumentError::Execution { reason, .. } if reason == "body device failure")
    );
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), 0);
}
