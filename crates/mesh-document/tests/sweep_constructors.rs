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
fn state(d: &Document) -> State {
    serde_json::from_value(
        serde_json::from_str::<serde_json::Value>(&d.to_json().unwrap()).unwrap()["payload"]
            .clone(),
    )
    .unwrap()
}
fn checkpoint(state: State) -> String {
    let hash = serde_json::to_vec(&state)
        .unwrap()
        .iter()
        .fold(0xcbf29ce484222325u64, |h, b| {
            (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
        });
    serde_json::to_string(
        &json!({"schema":1,"checksum":format!("fnv1a64:{hash:016x}"),"payload":state}),
    )
    .unwrap()
}

fn without(d: &Document, names: &[&str]) -> String {
    let mut s = state(d);
    s.capabilities.retain(|c| {
        !names.contains(&c.as_str())
            && c != "quad_modeling_v1"
            && c != "solid_tools_v1"
            && c != "composable_solids_v1"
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
    checkpoint(s)
}

fn sweep_program() -> Program {
    serde_json::from_value(json!({"version":1,"parameters":{"length":{"value":3,"min":0,"max":8}},"steps":[
        {"name":"profile","action":{"kind":"profile","outer":{"kind":"rectangle","center":[0,0],"size":[2,2]},"holes":[{"name":"bore","shape":{"kind":"rectangle","center":[0,0],"size":[1,1]}}]}} ,
        {"name":"tube","action":{"kind":"edit","target":{"source":{"kind":"output","step":"profile","role":"faces"},"entity_kind":"face","min_count":1,"max_count":1},"operation":{"kind":"sweep","path":[[0,0,0],[0,0,{"parameter":"length"}]],"initial_up":[0,1,0],"twist_degrees":0}}}
    ]})).unwrap()
}

#[test]
fn sweep_persistence_replay_undo_and_capability_survive_abandoned_history() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let mut executor = Reference::default();
    assert!(Document::from_json(&without(&d, &["sweep_v1", "rotational_primitives_v1"])).is_ok());
    d.apply_commands(
        "define",
        vec![Command::DefineProgram {
            program: sweep_program(),
        }],
        &mut executor,
    )
    .unwrap();
    let content = d.content().clone();
    let rev = d.revision();
    let err = d
        .apply_commands(
            "zero",
            vec![Command::SetParameters {
                values: BTreeMap::from([("length".into(), 0.)]),
            }],
            &mut executor,
        )
        .unwrap_err();
    assert!(matches!(err, DocumentError::Program { step: Some(ref step), .. } if step=="tube"));
    assert_eq!(d.content(), &content);
    assert_eq!(d.revision(), rev);
    let edits = vec![Command::SetParameters {
        values: BTreeMap::from([("length".into(), 4.)]),
    }];
    d.apply_commands("resize", edits.clone(), &mut executor)
        .unwrap();
    let resized = d.content().clone();
    let calls = executor.calls;
    d.apply_commands("resize", edits, &mut executor).unwrap();
    assert_eq!(executor.calls, calls);
    d.undo().unwrap();
    assert_eq!(d.content(), &content);
    d.redo().unwrap();
    assert_eq!(d.content(), &resized);
    let loaded = Document::from_json(&d.to_json().unwrap()).unwrap();
    assert_eq!(loaded.content(), d.content());
    let error = Document::from_json(&without(&d, &["sweep_v1"]))
        .err()
        .unwrap();
    assert!(error.to_string().contains("requires sweep_v1"), "{error}");
    d.undo().unwrap();
    d.undo().unwrap();
    d.apply(
        "branch",
        vec![Operation::Primitive(Primitive::Box { size: [1.; 3] })],
        &mut executor,
    )
    .unwrap();
    assert!(d.content().program.is_none());
    let error = Document::from_json(&without(&d, &["sweep_v1"]))
        .err()
        .unwrap();
    assert!(error.to_string().contains("requires sweep_v1"), "{error}");
}

#[test]
fn constructors_compile_parameters_regenerate_and_require_their_capability() {
    let shapes = [
        json!({"kind":"sphere","radius":{"parameter":"r"},"segments":8,"rings":4}),
        json!({"kind":"cone","radius":{"parameter":"r"},"height":2,"segments":8}),
        json!({"kind":"frustum","bottom_radius":{"parameter":"r"},"top_radius":0.5,"height":2,"segments":8}),
        json!({"kind":"torus","major_radius":3,"minor_radius":{"parameter":"r"},"segments":8,"minor_segments":8}),
        json!({"kind":"capsule","radius":{"parameter":"r"},"cylinder_height":2,"segments":8,"hemisphere_rings":2}),
    ];
    for shape in shapes {
        let mut d = Document::new(PolyMesh::default()).unwrap();
        let mut executor = Reference::default();
        let program = serde_json::from_value(json!({"version":1,"parameters":{"r":{"value":1,"min":0,"max":4}},"steps":[{"name":"solid","action":shape}]})).unwrap();
        d.apply_commands(
            "define",
            vec![Command::DefineProgram { program }],
            &mut executor,
        )
        .unwrap();
        let original = d.content().clone();
        d.apply_commands(
            "resize",
            vec![Command::SetParameters {
                values: BTreeMap::from([("r".into(), 1.25)]),
            }],
            &mut executor,
        )
        .unwrap();
        assert_ne!(d.content().mesh, original.mesh);
        let resized = d.content().clone();
        assert!(
            d.apply_commands(
                "zero",
                vec![Command::SetParameters {
                    values: BTreeMap::from([("r".into(), 0.)])
                }],
                &mut executor
            )
            .is_err()
        );
        assert_eq!(d.content(), &resized);
        assert_eq!(
            Document::from_json(&d.to_json().unwrap())
                .unwrap()
                .content(),
            &resized
        );
        let error = Document::from_json(&without(&d, &["rotational_primitives_v1", "sweep_v1"]))
            .err()
            .unwrap();
        assert!(
            error
                .to_string()
                .contains("requires rotational_primitives_v1"),
            "{error}"
        );
    }
}

#[test]
fn direct_constructor_request_keeps_capability_after_undo_and_branch() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let mut executor = Reference::default();
    d.apply(
        "sphere",
        vec![Operation::Primitive(Primitive::Sphere {
            radius: 1.,
            segments: 8,
            rings: 4,
        })],
        &mut executor,
    )
    .unwrap();
    d.undo().unwrap();
    d.apply(
        "box",
        vec![Operation::Primitive(Primitive::Box { size: [1.; 3] })],
        &mut executor,
    )
    .unwrap();
    let error = Document::from_json(&without(&d, &["rotational_primitives_v1", "sweep_v1"]))
        .err()
        .unwrap();
    assert!(
        error
            .to_string()
            .contains("requires rotational_primitives_v1"),
        "{error}"
    );
}

#[test]
fn sweep_selection_is_single_face_and_schema_is_strict() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let mut executor = Reference::default();
    d.apply(
        "box",
        vec![Operation::Primitive(Primitive::Box { size: [1.; 3] })],
        &mut executor,
    )
    .unwrap();
    d.apply_commands(
        "all",
        vec![Command::SelectQuery {
            name: "all".into(),
            query: queries::Query::Material { material: 0 },
        }],
        &mut executor,
    )
    .unwrap();
    let before = d.content().clone();
    let error = d
        .apply_commands(
            "sweep",
            vec![Command::ApplyToSelection {
                name: "all".into(),
                operation: SelectionOperation::Sweep {
                    path: vec![[0.; 3], [0., 0., 3.]],
                    initial_up: [0., 1., 0.],
                    twist_degrees: 0.,
                },
                output_prefix: None,
            }],
            &mut executor,
        )
        .unwrap_err();
    assert!(error.to_string().contains("exactly one face"));
    assert_eq!(d.content(), &before);
    let bad = json!({"kind":"sweep","path":[[0,0,0],[0,0,3]],"initial_up":[0,1,0],"twist_degrees":0,"resample":true});
    assert!(serde_json::from_value::<SelectionOperation>(bad).is_err());
}
