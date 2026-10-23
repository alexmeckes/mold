//! Independent adversarial construction-program review; the production backend
//! remains GPU. This explicit CPU oracle keeps document policy tests portable.
use mesh_document::{
    Command, CommitReceipt, Content, Document, DocumentError, EntityRef, Executor, RevisionRef,
    program::Program,
};
use mesh_model::{Operation, OperationPlan, PolyMesh, Primitive};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;
#[derive(Default)]
struct Reference {
    calls: usize,
}
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "program-review-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> Result<PolyMesh, String> {
        self.calls += 1;
        mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn program() -> Program {
    serde_json::from_value(json!({"version":1,"parameters":{"width":{"value":2.,"min":1.,"max":4.},"height":{"value":0.5,"min":0.25,"max":2.},"inset":{"value":0.25,"min":0.05,"max":2.}},"steps":[
 {"name":"body","action":{"kind":"box","size":[{"parameter":"width"},2.,2.]}},
 {"name":"raise","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"normal","direction":[0.,0.,1.],"min_dot":0.999}},"entity_kind":"face","min_count":1,"max_count":1},"operation":{"kind":"extrude","offset":[0.,0.,{"parameter":"height"}]}}},
 {"name":"detail","action":{"kind":"edit","target":{"source":{"kind":"output","step":"raise","role":"cap"},"entity_kind":"face","min_count":1,"max_count":1},"operation":{"kind":"inset","distance":{"parameter":"inset"}}}}
 ]})).unwrap()
}
fn install() -> (Document, Reference) {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let mut r = Reference::default();
    d.apply_commands(
        "define",
        vec![Command::DefineProgram { program: program() }],
        &mut r,
    )
    .unwrap();
    (d, r)
}
fn update(name: &str, value: f64) -> Command {
    Command::SetParameters {
        values: BTreeMap::from([(name.into(), value)]),
    }
}
#[test]
fn failed_regeneration_preserves_every_published_field_and_replay_is_execution_free() {
    let (mut d, mut r) = install();
    let before = d.content().clone();
    let revision = d.revision();
    let history = d.history();
    let high = d.next_id();
    let calls = r.calls;
    let error = d
        .apply_commands("bad", vec![update("inset", 2.)], &mut r)
        .unwrap_err();
    assert!(matches!(error,DocumentError::Program{step:Some(ref step),..} if step=="detail"));
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
    assert_eq!(d.history(), history);
    assert!(d.next_id() > high);
    assert_eq!(r.calls, calls + 2);
    // Failed request IDs are not committed ledger entries.
    let good = vec![update("width", 3.)];
    let receipt = d.apply_commands("bad", good.clone(), &mut r).unwrap();
    let old_cap = before.outputs["detail.cap"].entities.clone();
    assert_ne!(d.output("detail.cap").unwrap().entities, old_cap);
    d.apply_commands("later", vec![update("width", 3.5)], &mut r)
        .unwrap();
    d.undo().unwrap();
    let stable = d.content().clone();
    let high = d.next_id();
    let calls = r.calls;
    let replay = d.apply_commands("bad", good, &mut r).unwrap();
    assert!(replay.replayed);
    assert_eq!(replay.revision, receipt.revision);
    assert_eq!(d.content(), &stable);
    assert_eq!(d.next_id(), high);
    assert_eq!(r.calls, calls);
    assert!(matches!(
        d.apply_commands("bad", vec![update("width", 2.5)], &mut r),
        Err(DocumentError::RequestConflict)
    ));
    // Unknown and out-of-bounds parameter patches cannot partially alter the live definition.
    for values in [
        BTreeMap::from([("height".into(), 1.), ("unknown".into(), 2.)]),
        BTreeMap::from([("height".into(), 1.), ("width".into(), 100.)]),
    ] {
        let before = d.content().clone();
        assert!(
            d.apply_commands(
                "invalid_parameters",
                vec![Command::SetParameters { values }],
                &mut r
            )
            .is_err()
        );
        assert_eq!(d.content(), &before);
    }
}
#[test]
fn active_program_gate_bake_and_stale_preview_are_undoable() {
    let (mut d, mut r) = install();
    let before = d.content().clone();
    let face = *d.mesh().faces.keys().next().unwrap();
    let edit = Command::from(Operation::SetMaterial {
        faces: vec![face],
        material: 7,
    });
    assert!(
        d.apply_commands("blocked", vec![edit.clone()], &mut r)
            .is_err()
    );
    assert_eq!(d.content(), &before);
    let preview = d
        .prepare_commands("preview", vec![update("width", 3.)], &mut r)
        .unwrap();
    d.apply_commands("bake", vec![Command::BakeProgram {}], &mut r)
        .unwrap();
    assert!(d.content().program.is_none());
    assert!(matches!(d.commit(preview), Err(DocumentError::Stale)));
    d.apply_commands("material", vec![edit], &mut r).unwrap();
    assert_eq!(d.mesh().faces[&face].material, 7);
    d.undo().unwrap();
    assert!(d.content().program.is_none());
    d.undo().unwrap();
    assert_eq!(d.content(), &before);
    assert!(d.content().program.is_some());
    assert!(
        d.apply_commands(
            "again_blocked",
            vec![Command::from(Operation::SetMaterial {
                faces: vec![face],
                material: 8
            })],
            &mut r
        )
        .is_err()
    );
}
#[test]
fn immutable_nonempty_base_ids_survive_and_regeneration_is_not_cumulative() {
    let base = mesh_model::evaluate_reference(
        &mesh_model::plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    let definition:Program=serde_json::from_value(json!({"version":1,"parameters":{"lift":{"value":0.25,"min":0.1,"max":1.}},"steps":[{"name":"lift","action":{"kind":"edit","target":{"source":{"kind":"face_vertices","query":{"kind":"normal","direction":[0.,0.,1.],"min_dot":0.999}},"entity_kind":"vertex","min_count":4,"max_count":4},"operation":{"kind":"transform","matrix":[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]],"offset":[0.,0.,{"parameter":"lift"}]}}}]})).unwrap();
    let mut d = Document::new(base.clone()).unwrap();
    let mut r = Reference::default();
    d.apply_commands(
        "define",
        vec![Command::DefineProgram {
            program: definition,
        }],
        &mut r,
    )
    .unwrap();
    let id = *base.vertices.keys().next().unwrap();
    let reference = RevisionRef {
        document_id: d.id().into(),
        revision: d.revision(),
        entity: EntityRef::Vertex(id),
    };
    d.apply_commands("lift", vec![update("lift", 0.5)], &mut r)
        .unwrap();
    assert_eq!(
        d.mesh().vertices.keys().collect::<Vec<_>>(),
        base.vertices.keys().collect::<Vec<_>>()
    );
    assert_eq!(d.content().program.as_ref().unwrap().base, base);
    assert_eq!(
        d.mesh()
            .vertices
            .values()
            .map(|p| p[2])
            .fold(f32::NEG_INFINITY, f32::max),
        1.5
    );
    assert!(matches!(d.check_ref(&reference), Err(DocumentError::Stale)));
    let mut loaded = Document::from_json(&d.to_json().unwrap()).unwrap();
    let calls = r.calls;
    loaded
        .apply_commands("lift_again", vec![update("lift", 0.75)], &mut r)
        .unwrap();
    assert!(r.calls > calls);
    assert_eq!(
        loaded
            .mesh()
            .vertices
            .values()
            .map(|p| p[2])
            .fold(f32::NEG_INFINITY, f32::max),
        1.75
    );
    assert_eq!(loaded.content().program.as_ref().unwrap().base, base);
}
#[test]
fn dependencies_kind_and_cardinality_fail_in_named_steps_without_publication() {
    for (field, value) in [
        (
            "source",
            json!({"kind":"output","step":"body","role":"missing"}),
        ),
        ("entity_kind", json!("edge")),
        ("max_count", json!(2)),
        (
            "source",
            json!({"kind":"query","query":{"kind":"material","material":0}}),
        ),
    ] {
        let mut p = serde_json::to_value(program()).unwrap();
        p["steps"][1]["action"]["target"][field] = value;
        if field == "max_count" {
            p["steps"][1]["action"]["target"]["min_count"] = json!(2);
        }
        let mut d = Document::new(PolyMesh::default()).unwrap();
        let before = d.content().clone();
        let error = d
            .apply_commands(
                "define",
                vec![Command::DefineProgram {
                    program: serde_json::from_value(p).unwrap(),
                }],
                &mut Reference::default(),
            )
            .unwrap_err();
        assert!(matches!(error,DocumentError::Program{step:Some(ref step),..} if step=="raise"));
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), 0);
    }
    for producer in ["raise", "detail", "unknown"] {
        let mut p = serde_json::to_value(program()).unwrap();
        p["steps"][1]["action"]["target"]["source"] =
            json!({"kind":"output","step":producer,"role":"cap"});
        assert!(
            serde_json::from_value::<Program>(p)
                .unwrap()
                .validate()
                .is_err()
        );
    }
    let mut p = program();
    p.steps[1].name = p.steps[0].name.clone();
    assert!(p.validate().is_err());
}
// Mirrors preserve the private checkpoint's declared serialization order, allowing
// independent semantic corruption tests with an intentionally recomputed checksum.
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
#[test]
fn legacy_checkpoints_migrate_only_when_entire_history_is_program_free() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply(
        "primitive",
        vec![Operation::Primitive(Primitive::Box { size: [2.; 3] })],
        &mut Reference::default(),
    )
    .unwrap();
    let mut legacy = state(&d);
    legacy.capabilities.retain(|v| {
        v != "construction_program_v1"
            && v != "profiles_with_holes_v1"
            && v != "revolve_v1"
            && v != "rotational_primitives_v1"
            && v != "sweep_v1"
            && v != "quad_modeling_v1"
            && v != "solid_tools_v1"
            && v != "composable_solids_v1"
            && v != "modeling_primitives_v1"
            && v != "mechanical_modeling_v1"
            && v != "angled_modeling_v1"
            && v != "game_assets_v1"
            && v != "modular_game_assets_v1"
            && v != "articulated_game_assets_v1"
            && v != "curved_hard_surface_v1"
            && v != "surface_detailing_v1"
            && v != "shell_finishing_v1"
            && v != "opening_rims_v1"
            && v != "shaped_opening_rims_v1"
            && v != "concave_profile_offsets_v1"
            && v != "panel_seats_v1"
            && v != "profile_append_v1"
            && v != "edited_opening_rims_v1"
            && v != "connected_bevel_v1"
            && v != "rounded_bevel_v1"
            && v != "integrated_pockets_v1"
            && v != "feature_finishing_v1"
            && v != "closed_features_v1"
            && v != "mesh_edit_primitives_v1"
            && v != "local_mesh_modeling_v1"
            && v != "topology_editing_v1"
            && v != "mesh_shaping_v1"
            && v != "edge_frame_primitives_v1"
            && v != "loop_connections_v1"
            && v != "boundary_shape_primitives_v1"
            && v != "elbow_modeling_primitives_v1"
            && v != "shoulder_modeling_primitives_v1"
            && v != "wrist_topology_primitives_v1"
            && v != "character_modeling_v1"
            && v != "organic_character_tools_v1"
            && v != "anatomy_modeling_tools_v1"
            && v != "facial_modeling_tools_v1"
            && v != "subdivision_topology_tools_v1"
            && v != "quad_region_inset_v1"
            && v != "curved_region_extrusion_v1"
            && v != "fit_loop_curve_v1"
            && v != "extrude_normal_region_v1"
            && v != "inset_curved_region_v1"
            && v != "fit_patch_boundary_v1"
            && v != "solved_quad_junction_v1"
            && v != "fit_edge_chain_v1"
            && v != "partial_quad_strip_remove_v1"
            && v != "solved_partial_quad_strip_remove_v1"
            && v != "quad_pole_relocate_v1"
            && v != "partial_quad_strip_insert_v1"
            && v != "quad_pole_route_v1"
            && v != "quad_support_rows_v1"
            && v != "subdivision_patch_fair_v1"
            && v != "curved_quad_editing_v1"
            && v != "surface_attachments_v1"
            && v != "finishing_attributes_v1"
            && v != "fitted_panels_v1"
            && v != "prismatic_bevel_v1"
    });
    let loaded = Document::from_json(&checkpoint(legacy)).unwrap();
    assert_eq!(loaded.content(), d.content());
    assert!(
        loaded
            .capabilities()
            .iter()
            .any(|v| v == "construction_program_v1")
    );
    let (mut d, mut r) = install();
    let mut invalid = state(&d);
    invalid.capabilities.retain(|v| {
        v != "construction_program_v1"
            && v != "profiles_with_holes_v1"
            && v != "revolve_v1"
            && v != "rotational_primitives_v1"
            && v != "sweep_v1"
            && v != "quad_modeling_v1"
            && v != "solid_tools_v1"
            && v != "composable_solids_v1"
            && v != "modeling_primitives_v1"
            && v != "mechanical_modeling_v1"
            && v != "angled_modeling_v1"
            && v != "game_assets_v1"
            && v != "modular_game_assets_v1"
            && v != "articulated_game_assets_v1"
            && v != "curved_hard_surface_v1"
            && v != "surface_detailing_v1"
            && v != "shell_finishing_v1"
            && v != "opening_rims_v1"
            && v != "shaped_opening_rims_v1"
            && v != "concave_profile_offsets_v1"
            && v != "panel_seats_v1"
            && v != "profile_append_v1"
            && v != "edited_opening_rims_v1"
            && v != "connected_bevel_v1"
            && v != "rounded_bevel_v1"
            && v != "integrated_pockets_v1"
            && v != "feature_finishing_v1"
            && v != "closed_features_v1"
            && v != "mesh_edit_primitives_v1"
            && v != "local_mesh_modeling_v1"
            && v != "topology_editing_v1"
            && v != "mesh_shaping_v1"
            && v != "edge_frame_primitives_v1"
            && v != "loop_connections_v1"
            && v != "boundary_shape_primitives_v1"
            && v != "elbow_modeling_primitives_v1"
            && v != "shoulder_modeling_primitives_v1"
            && v != "wrist_topology_primitives_v1"
            && v != "character_modeling_v1"
            && v != "organic_character_tools_v1"
            && v != "anatomy_modeling_tools_v1"
            && v != "facial_modeling_tools_v1"
            && v != "subdivision_topology_tools_v1"
            && v != "quad_region_inset_v1"
            && v != "curved_region_extrusion_v1"
            && v != "fit_loop_curve_v1"
            && v != "extrude_normal_region_v1"
            && v != "inset_curved_region_v1"
            && v != "fit_patch_boundary_v1"
            && v != "solved_quad_junction_v1"
            && v != "fit_edge_chain_v1"
            && v != "partial_quad_strip_remove_v1"
            && v != "solved_partial_quad_strip_remove_v1"
            && v != "quad_pole_relocate_v1"
            && v != "partial_quad_strip_insert_v1"
            && v != "quad_pole_route_v1"
            && v != "quad_support_rows_v1"
            && v != "subdivision_patch_fair_v1"
            && v != "curved_quad_editing_v1"
            && v != "surface_attachments_v1"
            && v != "finishing_attributes_v1"
            && v != "fitted_panels_v1"
            && v != "prismatic_bevel_v1"
    });
    assert!(Document::from_json(&checkpoint(invalid)).is_err());
    d.apply_commands("bake", vec![Command::BakeProgram {}], &mut r)
        .unwrap();
    d.undo().unwrap();
    d.undo().unwrap();
    d.apply(
        "branch",
        vec![Operation::Primitive(Primitive::Plane { size: [2.; 2] })],
        &mut r,
    )
    .unwrap();
    assert!(d.content().program.is_none());
    let mut invalid = state(&d);
    invalid.capabilities.retain(|v| {
        v != "construction_program_v1"
            && v != "profiles_with_holes_v1"
            && v != "revolve_v1"
            && v != "rotational_primitives_v1"
            && v != "sweep_v1"
            && v != "quad_modeling_v1"
            && v != "solid_tools_v1"
            && v != "composable_solids_v1"
            && v != "modeling_primitives_v1"
            && v != "mechanical_modeling_v1"
            && v != "angled_modeling_v1"
            && v != "game_assets_v1"
            && v != "modular_game_assets_v1"
            && v != "articulated_game_assets_v1"
            && v != "curved_hard_surface_v1"
            && v != "surface_detailing_v1"
            && v != "shell_finishing_v1"
            && v != "opening_rims_v1"
            && v != "shaped_opening_rims_v1"
            && v != "concave_profile_offsets_v1"
            && v != "panel_seats_v1"
            && v != "profile_append_v1"
            && v != "edited_opening_rims_v1"
            && v != "connected_bevel_v1"
            && v != "rounded_bevel_v1"
            && v != "integrated_pockets_v1"
            && v != "feature_finishing_v1"
            && v != "closed_features_v1"
            && v != "mesh_edit_primitives_v1"
            && v != "local_mesh_modeling_v1"
            && v != "topology_editing_v1"
            && v != "mesh_shaping_v1"
            && v != "edge_frame_primitives_v1"
            && v != "loop_connections_v1"
            && v != "boundary_shape_primitives_v1"
            && v != "elbow_modeling_primitives_v1"
            && v != "shoulder_modeling_primitives_v1"
            && v != "wrist_topology_primitives_v1"
            && v != "character_modeling_v1"
            && v != "organic_character_tools_v1"
            && v != "anatomy_modeling_tools_v1"
            && v != "facial_modeling_tools_v1"
            && v != "subdivision_topology_tools_v1"
            && v != "quad_region_inset_v1"
            && v != "curved_region_extrusion_v1"
            && v != "fit_loop_curve_v1"
            && v != "extrude_normal_region_v1"
            && v != "inset_curved_region_v1"
            && v != "fit_patch_boundary_v1"
            && v != "solved_quad_junction_v1"
            && v != "fit_edge_chain_v1"
            && v != "partial_quad_strip_remove_v1"
            && v != "solved_partial_quad_strip_remove_v1"
            && v != "quad_pole_relocate_v1"
            && v != "partial_quad_strip_insert_v1"
            && v != "quad_pole_route_v1"
            && v != "quad_support_rows_v1"
            && v != "subdivision_patch_fair_v1"
            && v != "curved_quad_editing_v1"
            && v != "surface_attachments_v1"
            && v != "finishing_attributes_v1"
            && v != "fitted_panels_v1"
            && v != "prismatic_bevel_v1"
    });
    assert!(
        Document::from_json(&checkpoint(invalid)).is_err(),
        "abandoned program request ledger still requires program capability"
    );
}
#[test]
fn checkpoint_rejects_invalid_definition_and_base_without_reexecuting() {
    let (d, _) = install();
    let mut invalid = state(&d);
    invalid.content.program.as_mut().unwrap().definition.version = 999;
    invalid.history.last_mut().unwrap().after = invalid.content.clone();
    assert!(Document::from_json(&checkpoint(invalid)).is_err());
    let mut invalid = state(&d);
    invalid.content.program.as_mut().unwrap().base.next_id = invalid.next_id + 1;
    invalid.history.last_mut().unwrap().after = invalid.content.clone();
    assert!(Document::from_json(&checkpoint(invalid)).is_err());
    let loaded = Document::from_json(&d.to_json().unwrap()).unwrap();
    assert_eq!(loaded.content(), d.content());
    assert_eq!(loaded.history(), d.history());
}

#[test]
fn public_parameter_setter_is_atomic_for_invalid_patches() {
    let original = program();
    for updates in [
        BTreeMap::from([("height".into(), 1.), ("unknown".into(), 2.)]),
        BTreeMap::from([("height".into(), 1.), ("width".into(), 10.)]),
        BTreeMap::from([("height".into(), f64::NAN)]),
        BTreeMap::new(),
    ] {
        let mut definition = original.clone();
        assert!(definition.set_parameters(&updates).is_err());
        assert_eq!(definition, original);
    }
    let mut definition = original.clone();
    definition
        .set_parameters(&BTreeMap::from([("height".into(), 1.)]))
        .unwrap();
    assert_eq!(definition.parameters["height"].value, 1.);
    assert_eq!(original.parameters["height"].value, 0.5);
}

#[test]
fn profile_capability_cannot_be_removed_from_current_or_abandoned_history() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let mut r = Reference::default();
    d.apply(
        "profile",
        vec![Operation::Primitive(Primitive::Profile {
            profile: mesh_model::Profile {
                outer: mesh_model::ProfileShape::Rectangle {
                    center: [0.; 2],
                    size: [4.; 2],
                },
                holes: vec![],
            },
        })],
        &mut r,
    )
    .unwrap();
    let mut current = state(&d);
    current.capabilities.retain(|c| {
        c != "profiles_with_holes_v1"
            && c != "revolve_v1"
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
    assert!(Document::from_json(&checkpoint(current)).is_err());
    d.undo().unwrap();
    d.apply(
        "box-after-undo",
        vec![Operation::Primitive(Primitive::Box { size: [2.; 3] })],
        &mut r,
    )
    .unwrap();
    let mut abandoned = state(&d);
    abandoned.capabilities.retain(|c| {
        c != "profiles_with_holes_v1"
            && c != "revolve_v1"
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
    assert!(Document::from_json(&checkpoint(abandoned)).is_err());
    // A genuine pre-profile program checkpoint upgrades without replay.
    let (plain, _) = install();
    let mut old = state(&plain);
    old.capabilities.retain(|c| {
        c != "profiles_with_holes_v1"
            && c != "revolve_v1"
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
    let restored = Document::from_json(&checkpoint(old)).unwrap();
    assert_eq!(restored.content(), plain.content());
}
