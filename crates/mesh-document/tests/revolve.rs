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
fn program() -> Program {
    serde_json::from_value(json!({"version":1,"parameters":{"angle":{"value":360.,"min":0.,"max":360.}},"steps":[
{"name":"section","action":{"kind":"profile","outer":{"kind":"rectangle","center":[1.5,0.],"size":[1.,2.]},"holes":[]}},
{"name":"lathe","action":{"kind":"edit","target":{"source":{"kind":"output","step":"section","role":"faces"},"entity_kind":"face","min_count":1,"max_count":1},"operation":{"kind":"revolve","axis_origin":[0.,0.,0.],"axis_direction":[0.,1.,0.],"angle_degrees":{"parameter":"angle"},"segments":12}}}]})).unwrap()
}
#[test]
fn parameterized_revolve_atomic_replay_and_persistence() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let mut r = Reference::default();
    d.apply_commands(
        "define",
        vec![Command::DefineProgram { program: program() }],
        &mut r,
    )
    .unwrap();
    let before = d.content().clone();
    let revision = d.revision();
    let high = d.next_id();
    let err = d
        .apply_commands(
            "bad",
            vec![Command::SetParameters {
                values: BTreeMap::from([("angle".into(), 0.)]),
            }],
            &mut r,
        )
        .unwrap_err();
    assert!(matches!(err,DocumentError::Program{step:Some(ref s),..} if s=="lathe"));
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
    assert!(d.next_id() > high);
    let cmd = vec![Command::SetParameters {
        values: BTreeMap::from([("angle".into(), 90.)]),
    }];
    d.apply_commands("quarter", cmd.clone(), &mut r).unwrap();
    let partial = d.content().clone();
    assert_ne!(partial.mesh, before.mesh);
    let calls = r.calls;
    let high = d.next_id();
    d.apply_commands("quarter", cmd, &mut r).unwrap();
    assert_eq!(r.calls, calls);
    assert_eq!(d.next_id(), high);
    let mut loaded = Document::from_json(&d.to_json().unwrap()).unwrap();
    assert_eq!(loaded.content(), d.content());
    assert!(loaded.capabilities().contains(&"revolve_v1".into()));
    let persisted_high = loaded.next_id();
    loaded
        .apply_commands(
            "half-after-load",
            vec![Command::SetParameters {
                values: BTreeMap::from([("angle".into(), 180.)]),
            }],
            &mut r,
        )
        .unwrap();
    assert!(loaded.next_id() > persisted_high);
    assert_eq!(
        loaded.content().program.as_ref().unwrap().base,
        PolyMesh::default()
    );
    assert_ne!(loaded.content().mesh, partial.mesh);

    d.undo().unwrap();
    assert_eq!(d.content(), &before);
    d.redo().unwrap();
    assert_eq!(d.content(), &partial);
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

fn downgrade(d: &Document) -> String {
    let mut s = state(d);
    s.capabilities.retain(|c| {
        c != "revolve_v1"
            && c != "rotational_primitives_v1"
            && c != "sweep_v1"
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
#[test]
fn revolve_capability_cannot_be_removed_from_active_baked_or_abandoned_program() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let mut r = Reference::default();
    assert!(
        Document::from_json(&downgrade(&d))
            .unwrap()
            .capabilities()
            .contains(&"revolve_v1".into())
    );
    d.apply_commands(
        "define",
        vec![Command::DefineProgram { program: program() }],
        &mut r,
    )
    .unwrap();
    assert!(Document::from_json(&downgrade(&d)).is_err());
    d.apply_commands("bake", vec![Command::BakeProgram {}], &mut r)
        .unwrap();
    assert!(Document::from_json(&downgrade(&d)).is_err());
    d.undo().unwrap();
    d.undo().unwrap();
    d.apply(
        "branch",
        vec![Operation::Primitive(Primitive::Box { size: [1.; 3] })],
        &mut r,
    )
    .unwrap();
    assert!(d.content().program.is_none());
    assert!(Document::from_json(&downgrade(&d)).is_err());
}
#[test]
fn revolve_selection_requires_exactly_one_face_and_strict_fields() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let mut r = Reference::default();
    d.apply(
        "box",
        vec![Operation::Primitive(Primitive::Box { size: [1.; 3] })],
        &mut r,
    )
    .unwrap();
    d.apply_commands(
        "select",
        vec![Command::SelectQuery {
            name: "all".into(),
            query: mesh_model::queries::Query::Material { material: 0 },
        }],
        &mut r,
    )
    .unwrap();
    let before = d.content().clone();
    assert!(
        d.apply_commands(
            "revolve",
            vec![Command::ApplyToSelection {
                name: "all".into(),
                operation: SelectionOperation::Revolve {
                    axis_origin: [0.; 3],
                    axis_direction: [0., 1., 0.],
                    angle_degrees: 360.,
                    segments: 12
                },
                output_prefix: None
            }],
            &mut r
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
    let value = json!({"kind":"revolve","axis_origin":[0.,0.,0.],"axis_direction":[0.,1.,0.],"angle_degrees":360.,"segments":12,"surprise":true});
    assert!(serde_json::from_value::<SelectionOperation>(value).is_err());
}

#[test]
fn direct_revolve_request_ledger_keeps_capability_after_undo_branch() {
    use mesh_model::profile::{Profile, ProfileShape};
    let base = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile {
                profile: Profile {
                    outer: ProfileShape::Rectangle {
                        center: [1.5, 0.],
                        size: [1., 2.],
                    },
                    holes: vec![],
                },
            }),
        )
        .unwrap(),
    )
    .unwrap();
    let face = *base.faces.keys().next().unwrap();
    let mut d = Document::new(base).unwrap();
    let mut r = Reference::default();
    assert!(Document::from_json(&downgrade(&d)).is_ok());
    d.apply(
        "direct",
        vec![Operation::Revolve {
            face,
            axis_origin: [0.; 3],
            axis_direction: [0., 1., 0.],
            angle_degrees: 360.,
            segments: 12,
        }],
        &mut r,
    )
    .unwrap();
    assert!(Document::from_json(&downgrade(&d)).is_err());
    d.undo().unwrap();
    d.apply(
        "branch",
        vec![Operation::SetMaterial {
            faces: vec![face],
            material: 8,
        }],
        &mut r,
    )
    .unwrap();
    assert!(Document::from_json(&downgrade(&d)).is_err());
}
