use super::*;
use crate::*;

/// Recreate a released prefix without listing every feature added after it.
fn capabilities_before(capability: &str) -> Vec<String> {
    let mut capabilities = capabilities();
    let index = capabilities
        .iter()
        .position(|name| name == capability)
        .unwrap();
    capabilities.truncate(index);
    capabilities
}

#[test]
fn native_capability_order_is_stable() {
    assert_eq!(
        capabilities(),
        [
            "polygon_mesh_v1",
            "stable_ids_v1",
            "transactions_v1",
            "named_selections_v1",
            "linear_history_v1",
            "construction_program_v1",
            "profiles_with_holes_v1",
            "revolve_v1",
            "rotational_primitives_v1",
            "sweep_v1",
            "quad_modeling_v1",
            "solid_tools_v1",
            "composable_solids_v1",
            "modeling_primitives_v1",
            "mechanical_modeling_v1",
            "angled_modeling_v1",
            "game_assets_v1",
            "modular_game_assets_v1",
            "articulated_game_assets_v1",
            "curved_hard_surface_v1",
            "surface_detailing_v1",
            "shell_finishing_v1",
            "surface_attachments_v1",
            "prismatic_bevel_v1",
            "curved_quad_editing_v1",
            "opening_rims_v1",
            "finishing_attributes_v1",
            "fitted_panels_v1",
            "concave_profile_offsets_v1",
            "shaped_opening_rims_v1",
            "panel_seats_v1",
            "profile_append_v1",
            "edited_opening_rims_v1",
            "connected_bevel_v1",
            "rounded_bevel_v1",
            "integrated_pockets_v1",
            "feature_finishing_v1",
            "closed_features_v1",
            "mesh_edit_primitives_v1",
            "local_mesh_modeling_v1",
            "topology_editing_v1",
            "mesh_shaping_v1",
            "edge_frame_primitives_v1",
            "loop_connections_v1",
            "boundary_shape_primitives_v1",
            "elbow_modeling_primitives_v1",
            "shoulder_modeling_primitives_v1",
            "wrist_topology_primitives_v1",
            "character_modeling_v1",
            "organic_character_tools_v1",
            "anatomy_modeling_tools_v1",
            "facial_modeling_tools_v1",
            "subdivision_topology_tools_v1",
            "quad_region_inset_v1",
            "curved_region_extrusion_v1",
            "fit_loop_curve_v1",
            "extrude_normal_region_v1",
            "inset_curved_region_v1",
            "fit_patch_boundary_v1",
            "solved_quad_junction_v1",
            "fit_edge_chain_v1",
            "partial_quad_strip_remove_v1",
            "solved_partial_quad_strip_remove_v1",
            "quad_pole_relocate_v1",
            "partial_quad_strip_insert_v1",
            "quad_pole_route_v1",
            "quad_support_rows_v1",
            "subdivision_patch_fair_v1",
            "subdivision_surface_control_v1",
            "subdivision_form_controls_v1",
            "subdivision_constrained_form_v1",
            "semantic_targets_v1",
            "guarded_transactions_v1",
            "flexible_quad_connections_v1",
            "curved_modeling_tools_v1",
            "controlled_curved_bevels_v1",
            "connected_curved_bevels_v1",
            "quad_bevel_routes_v1",
            "quad_detail_junctions_v1",
            "quad_profile_graphs_v1",
            "quad_profile_networks_v1",
            "profile_transition_controls_v1",
            "curved_profile_sections_v1",
            "modeling_composition_v1",
            "flexible_profile_networks_v1",
            "surface_profile_networks_v1",
            "surface_profile_paths_v1",
            "authored_path_finishing_v1",
            "surface_topology_transitions_v1",
            "full_profile_junctions_v1",
            "dimensional_junction_modeling_v1",
            "curved_dimensional_sections_v1",
            "dimensional_normal_charts_v1",
            "planar_profile_offsets_v1",
            "profile_solid_construction_v1",
            "terrain_modeling_v1",
            "site_modeling_v1",
            "current_state_checkpoint_v1",
            "site_access_v1",
            "building_shell_v1",
            "vegetation_v1",
            "composable_plants_v1",
            "reusable_resources_v1",
            "curve_driven_modeling_v1",
            "path_shaping_v1",
            "rail_guided_surfaces_v1",
            "connected_surface_modeling_v1",
        ]
    );
}

#[test]
fn every_released_prefix_migrates_without_changing_checkpoint_data() {
    let baseline = serde_json::to_value(checkpoint()).unwrap();
    let current = capabilities();
    for length in BASE_CAPABILITIES.len()..=current.len() {
        let mut state: Checkpoint = serde_json::from_value(baseline.clone()).unwrap();
        state.capabilities.truncate(length);
        let doc = Document::from_json(&with_valid_checksum(state)).unwrap();
        assert_eq!(
            serde_json::to_value(&doc.state).unwrap(),
            baseline,
            "prefix length {length}"
        );
        let text = doc.to_json().unwrap();
        assert_eq!(Document::from_json(&text).unwrap().to_json().unwrap(), text);
    }
}

#[test]
fn unreleased_capability_lists_keep_the_unsupported_checkpoint_diagnostic() {
    let current = capabilities();
    let mut invalid = Vec::new();
    for length in 0..BASE_CAPABILITIES.len() {
        invalid.push(current[..length].to_vec());
    }
    for index in 0..current.len() {
        let mut unknown = current.clone();
        unknown[index] = "unknown_v1".into();
        invalid.push(unknown);
        let mut duplicate = current.clone();
        duplicate.insert(index, current[index].clone());
        invalid.push(duplicate);
        if index + 1 < current.len() {
            let mut gap = current.clone();
            gap.remove(index);
            invalid.push(gap);
            let mut reordered = current.clone();
            reordered.swap(index, index + 1);
            invalid.push(reordered);
        }
    }
    let mut extra = current;
    extra.push("unknown_v1".into());
    invalid.push(extra);
    for capabilities in invalid {
        let mut state = checkpoint();
        state.capabilities = capabilities.clone();
        let error = Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap();
        assert_eq!(
            error.to_string(),
            "invalid document: unsupported checkpoint schema/capabilities",
            "{capabilities:?}"
        );
    }
}

#[test]
fn typed_migration_guards_cover_current_history_and_abandoned_requests() {
    use serde_json::json;
    let edit = |operation| {
        json!({
            "kind": "edit",
            "target": {
                "source": {"kind": "output", "step": "base", "role": "faces"},
                "entity_kind": "face", "min_count": 1, "max_count": 1
            },
            "operation": operation
        })
    };
    let cases = [
        (
            "construction_program_v1",
            "program data requires construction_program_v1 capability",
            json!({"kind": "box", "size": [1, 1, 1]}),
        ),
        (
            "profiles_with_holes_v1",
            "profile data requires profiles_with_holes_v1 capability",
            json!({"kind": "profile", "outer": {"kind": "rectangle", "center": [0, 0], "size": [1, 1]}, "holes": []}),
        ),
        (
            "revolve_v1",
            "revolve data requires revolve_v1 capability",
            edit(
                json!({"kind": "revolve", "axis_origin": [0, 0, 0], "axis_direction": [0, 1, 0], "angle_degrees": 360, "segments": 8}),
            ),
        ),
        (
            "rotational_primitives_v1",
            "constructor data requires rotational_primitives_v1 capability",
            json!({"kind": "sphere", "radius": 1, "segments": 8, "rings": 4}),
        ),
        (
            "sweep_v1",
            "sweep data requires sweep_v1 capability",
            edit(
                json!({"kind": "sweep", "path": [[0, 0, 0], [0, 0, 1]], "initial_up": [0, 1, 0], "twist_degrees": 0}),
            ),
        ),
        (
            "quad_modeling_v1",
            "quad modeling data requires quad_modeling_v1 capability",
            edit(json!({"kind": "set_quad_diagonal", "diagonal": null})),
        ),
        (
            "solid_tools_v1",
            "solid tool data requires solid_tools_v1 capability",
            edit(json!({"kind": "subdivide"})),
        ),
        (
            "composable_solids_v1",
            "composable solid data requires composable_solids_v1 capability",
            json!({"kind": "body", "steps": [], "outputs": {}}),
        ),
        (
            "modeling_primitives_v1",
            "new modeling data requires modeling_primitives_v1 capability",
            edit(json!({"kind": "profile_offset", "distance": 0.1})),
        ),
        (
            "mechanical_modeling_v1",
            "mechanical data requires mechanical_modeling_v1 capability",
            edit(json!({"kind": "inset_region", "distance": 0.1})),
        ),
    ];
    for (capability, diagnostic, action) in cases {
        let definition: program::Program = serde_json::from_value(json!({
            "version": 1, "parameters": {}, "steps": [{"name": "feature", "action": action}]
        }))
        .unwrap();
        // These typed payloads deliberately need not replay: capability rejection
        // precedes normal semantic validation in every historical migration.
        for location in 0..5 {
            let mut state = checkpoint();
            state.capabilities = capabilities_before(capability);
            let program = Some(program::ProgramState {
                definition: definition.clone(),
                base: PolyMesh::default(),
            });
            let command = Command::DefineProgram {
                program: definition.clone(),
            };
            match location {
                0 => state.content.program = program,
                1 => state.history[0].before.program = program,
                2 => state.history[0].after.program = program,
                3 => state.history[0].commands = vec![command],
                4 => state.requests.get_mut("box").unwrap().commands = vec![command],
                _ => unreachable!(),
            }
            let error = Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap();
            assert_eq!(
                error.to_string(),
                format!("invalid document: {diagnostic}"),
                "{capability} at location {location}"
            );
        }
    }
}

#[test]
fn construction_program_guard_checks_history_and_abandoned_receipt_provenance() {
    for abandoned in [false, true] {
        let mut state = checkpoint();
        state.capabilities = capabilities_before("construction_program_v1");
        let receipt = if abandoned {
            &mut state.requests.get_mut("box").unwrap().receipt
        } else {
            &mut state.history[0].receipt
        };
        receipt.provenance[0].program_step = Some("feature".into());
        let error = Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap();
        assert_eq!(
            error.to_string(),
            "invalid document: program data requires construction_program_v1 capability"
        );
    }
}

struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-only-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn checkpoint() -> Checkpoint {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply(
        "box",
        vec![Operation::Primitive(mesh_model::Primitive::Box {
            size: [2.; 3],
        })],
        &mut Reference,
    )
    .unwrap();
    let id = d.mesh().faces.keys().next().unwrap().0;
    d.set_selection("face", EntityKind::Face, vec![id]).unwrap();
    d.state
}
fn with_valid_checksum(state: Checkpoint) -> String {
    serde_json::to_string(&FileEnvelope {
        schema: SCHEMA,
        checksum: checksum(&state).unwrap(),
        payload: state,
    })
    .unwrap()
}
#[test]
fn semantic_history_and_allocator_corruption_rejected_even_with_recomputed_checksum() {
    let mut state = checkpoint();
    state.next_id = 1;
    assert!(Document::from_json(&with_valid_checksum(state)).is_err());
    let mut state = checkpoint();
    let id = *state.content.mesh.faces.keys().next().unwrap();
    state.history[1]
        .before
        .selections
        .insert("tamper".into(), Selection::faces([id]));
    assert!(Document::from_json(&with_valid_checksum(state)).is_err());
    let mut state = checkpoint();
    state.history[0].operation_version = 999;
    assert!(Document::from_json(&with_valid_checksum(state)).is_err());
    let mut state = checkpoint();
    state.capabilities.push("unknown".into());
    assert!(Document::from_json(&with_valid_checksum(state)).is_err());
}
#[test]
fn mechanical_capability_guards_active_and_abandoned_requests() {
    let mut old = checkpoint();
    old.capabilities = capabilities_before("mechanical_modeling_v1");
    assert!(Document::from_json(&with_valid_checksum(old)).is_ok());
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply(
        "box",
        vec![Operation::Primitive(mesh_model::Primitive::Box {
            size: [2.; 3],
        })],
        &mut Reference,
    )
    .unwrap();
    d.apply(
        "fillet",
        vec![Operation::FilletNetwork {
            edges: d.mesh().edges.keys().copied().collect(),
            radius: 0.25,
            segments: 2,
        }],
        &mut Reference,
    )
    .unwrap();
    let mut state: Checkpoint =
        serde_json::from_slice(&serde_json::to_vec(&d.state).unwrap()).unwrap();
    state.capabilities = capabilities_before("mechanical_modeling_v1");
    assert!(
        Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string()
            .contains("mechanical_modeling_v1")
    );
    d.undo().unwrap();
    d.apply(
        "branch",
        vec![Operation::SetMaterial {
            faces: d.mesh().faces.keys().copied().collect(),
            material: 9,
        }],
        &mut Reference,
    )
    .unwrap();
    let mut state: Checkpoint =
        serde_json::from_slice(&serde_json::to_vec(&d.state).unwrap()).unwrap();
    state.capabilities = capabilities_before("mechanical_modeling_v1");
    assert!(
        !state
            .history
            .iter()
            .flat_map(|e| &e.commands)
            .any(uses_mechanical)
    );
    assert!(
        Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string()
            .contains("mechanical_modeling_v1")
    );
}
#[test]
fn angled_capability_guards_active_history_and_abandoned_requests() {
    let mut old = checkpoint();
    old.capabilities = capabilities_before("angled_modeling_v1");
    assert!(Document::from_json(&with_valid_checksum(old)).is_ok());
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply(
        "box",
        vec![Operation::Primitive(mesh_model::Primitive::Box {
            size: [2.; 3],
        })],
        &mut Reference,
    )
    .unwrap();
    d.apply(
        "cut",
        vec![Operation::PlaneCut {
            origin: [0.; 3],
            normal: [0., 0., 1.],
            keep: mesh_model::boolean::CutSide::Negative,
            cap: true,
            cap_material: 0,
            separation: 0.,
        }],
        &mut Reference,
    )
    .unwrap();
    for abandoned in [false, true] {
        if abandoned {
            d.undo().unwrap();
            d.apply(
                "branch",
                vec![Operation::SetMaterial {
                    faces: d.mesh().faces.keys().copied().collect(),
                    material: 3,
                }],
                &mut Reference,
            )
            .unwrap();
            assert!(!d.state.history.iter().any(uses_angled));
        }
        let mut state: Checkpoint =
            serde_json::from_slice(&serde_json::to_vec(&d.state).unwrap()).unwrap();
        state.capabilities = capabilities_before("angled_modeling_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("angled_modeling_v1")
        );
    }
}
#[test]
fn game_capability_required_for_history_and_old_checkpoints_upgrade() {
    let mut state = checkpoint();
    state.capabilities = capabilities_before("game_assets_v1");
    assert!(
        Document::from_json(&with_valid_checksum(state))
            .unwrap()
            .capabilities()
            .contains(&"game_assets_v1".into())
    );
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply(
        "grid",
        vec![Operation::Game(mesh_model::game::GameOperation::Create {
            surface: mesh_model::game::Surface::Grid {
                size: [2.; 2],
                divisions: [2; 2],
            },
            origin: [0.; 3],
            material: 0,
        })],
        &mut Reference,
    )
    .unwrap();
    d.undo().unwrap();
    let mut state: Checkpoint =
        serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
    state.capabilities = capabilities_before("game_assets_v1");
    assert!(
        Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string()
            .contains("game_assets_v1")
    );
}
#[test]
fn modular_capability_checks_abandoned_history_and_upgrades_old_game_documents() {
    let mut state = checkpoint();
    state.capabilities = capabilities_before("modular_game_assets_v1");
    assert!(
        Document::from_json(&with_valid_checksum(state))
            .unwrap()
            .capabilities()
            .contains(&"modular_game_assets_v1".into())
    );
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply(
        "grid",
        vec![Operation::Game(mesh_model::game::GameOperation::Create {
            surface: mesh_model::game::Surface::Grid {
                size: [2.; 2],
                divisions: [2; 2],
            },
            origin: [0.; 3],
            material: 0,
        })],
        &mut Reference,
    )
    .unwrap();
    d.apply(
        "charts",
        vec![Operation::Game(mesh_model::game::GameOperation::Edit {
            faces: d.mesh().faces.keys().copied().collect(),
            edit: mesh_model::game::Edit::UnwrapCharts {
                padding: 0.01,
                channel: 0,
            },
        })],
        &mut Reference,
    )
    .unwrap();
    d.undo().unwrap();
    let mut state: Checkpoint =
        serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
    state.capabilities = capabilities_before("modular_game_assets_v1");
    assert!(
        Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string()
            .contains("modular_game_assets_v1")
    );
}
#[test]
fn articulated_capability_checks_current_history_and_abandoned_receipts() {
    let mut old = checkpoint();
    old.capabilities = capabilities_before("articulated_game_assets_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"articulated_game_assets_v1".into())
    );
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply(
        "box",
        vec![Operation::Primitive(mesh_model::Primitive::Box {
            size: [2.; 3],
        })],
        &mut Reference,
    )
    .unwrap();
    d.apply(
        "copy",
        vec![Operation::Game(mesh_model::game::GameOperation::Edit {
            faces: d.mesh().faces.keys().copied().collect(),
            edit: mesh_model::game::Edit::DuplicateRegion {
                offset: [4., 0., 0.],
                cap: mesh_model::game::RegionCap::Open,
            },
        })],
        &mut Reference,
    )
    .unwrap();
    for stage in 0..3 {
        if stage == 1 {
            d.undo().unwrap();
        }
        if stage == 2 {
            d.apply(
                "new-branch",
                vec![Operation::SetMaterial {
                    faces: d.mesh().faces.keys().copied().collect(),
                    material: 2,
                }],
                &mut Reference,
            )
            .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        state.capabilities = capabilities_before("articulated_game_assets_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("articulated_game_assets_v1")
        );
    }
}
#[test]
fn articulated_classifier_covers_program_and_selection_payloads() {
    for kind in [
        "duplicate_region",
        "separate_region",
        "cut_region",
        "connect_corners",
        "prismatic_fillet",
        "unwrap_disk",
    ] {
        assert!(uses_articulated(
            &serde_json::json!({"nested":[{"kind":kind}]})
        ));
    }
    assert!(!uses_articulated(&serde_json::json!({"kind":"grid"})));
}
#[test]
fn attachment_capability_covers_current_history_and_abandoned_receipts() {
    use mesh_model::{conform, surface_attach::SurfaceAttachParams};
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply(
        "box",
        vec![Operation::Primitive(mesh_model::Primitive::Box {
            size: [0.2; 3],
        })],
        &mut Reference,
    )
    .unwrap();
    let faces = d.mesh().faces.keys().copied().collect::<Vec<_>>();
    d.apply(
        "target",
        vec![Operation::LinearArray {
            faces: faces.clone(),
            offset: [0., 0., -3.],
            count: 2,
        }],
        &mut Reference,
    )
    .unwrap();
    let target_faces = d
        .mesh()
        .faces
        .iter()
        .filter(|(id, f)| {
            !faces.contains(id)
                && f.vertices
                    .iter()
                    .all(|v| (d.mesh().vertices[v][2] + 2.9).abs() < 1e-5)
        })
        .map(|(id, _)| *id)
        .collect();
    d.apply(
        "attach",
        vec![Operation::SurfaceAttach {
            faces,
            target_faces,
            params: SurfaceAttachParams {
                samples: vec![[0., 0., -2.]],
                projection: conform::Projection::Nearest,
                max_distance: 2.,
                normal_offset: 0.01,
                anchor: [0., 0., -0.1],
                source_forward: [1., 0., 0.],
                source_up: [0., 0., 1.],
                target_forward: [1., 0., 0.],
                normal_policy: conform::NormalPolicy::HitTriangle,
                ambiguity: conform::AmbiguityPolicy::Canonical,
                keep_original: false,
            },
        }],
        &mut Reference,
    )
    .unwrap();
    for stage in 0..3 {
        if stage == 1 {
            d.undo().unwrap();
        }
        if stage == 2 {
            d.apply(
                "branch",
                vec![Operation::SetMaterial {
                    faces: d.mesh().faces.keys().copied().collect(),
                    material: 2,
                }],
                &mut Reference,
            )
            .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        state.capabilities = capabilities_before("surface_attachments_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("surface_attachments_v1")
        );
    }
    let mut legacy = checkpoint();
    legacy.capabilities = capabilities_before("surface_attachments_v1");
    assert!(
        Document::from_json(&with_valid_checksum(legacy))
            .unwrap()
            .capabilities()
            .contains(&"surface_attachments_v1".into())
    );
}
#[test]
fn shell_capability_checks_current_history_and_abandoned_receipts() {
    let mut old = checkpoint();
    old.capabilities = capabilities_before("shell_finishing_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"shell_finishing_v1".into())
    );
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply(
        "plane",
        vec![Operation::Primitive(mesh_model::Primitive::Plane {
            size: [2.; 2],
        })],
        &mut Reference,
    )
    .unwrap();
    d.apply(
        "shell",
        vec![Operation::ShellFinish {
            faces: d.mesh().faces.keys().copied().collect(),
            params: mesh_model::shell_finish::ShellParams {
                thickness: 0.2,
                material: 0,
                rim: mesh_model::shell_finish::RimProfile::Chamfer { width: 0.05 },
            },
        }],
        &mut Reference,
    )
    .unwrap();
    for stage in 0..3 {
        if stage == 1 {
            d.undo().unwrap();
        }
        if stage == 2 {
            d.apply(
                "new-branch",
                vec![Operation::SetMaterial {
                    faces: d.mesh().faces.keys().copied().collect(),
                    material: 2,
                }],
                &mut Reference,
            )
            .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        state.capabilities = capabilities_before("shell_finishing_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("shell_finishing_v1")
        );
    }
}
#[test]
fn shell_classifier_distinguishes_legacy_multi_sweep() {
    use serde_json::json;
    for kind in ["shell_finish", "curve_repeat"] {
        assert!(uses_shell_finishing(&json!({"nested":[{"kind":kind}]})));
    }
    for payload in [
        json!({"kind":"multi_sweep","parameters":{"params":{"holes":[{"name":"bore"}]}}}),
        json!({"kind":"multi_sweep","params":{"holes":[{"name":"bore"}]}}),
    ] {
        assert!(uses_shell_finishing(&payload));
    }
    for payload in [
        json!({"kind":"multi_sweep","params":{}}),
        json!({"kind":"multi_sweep","params":{"holes":[]}}),
        json!({"kind":"solidify"}),
        json!({"kind":"profile","holes":[{"name":"bore"}]}),
    ] {
        assert!(!uses_shell_finishing(&payload));
    }
}
#[test]
fn detailing_capability_checks_current_history_and_abandoned_receipts() {
    let mut old = checkpoint();
    old.capabilities = capabilities_before("surface_detailing_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"surface_detailing_v1".into())
    );
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply(
        "plane",
        vec![Operation::Primitive(mesh_model::Primitive::Plane {
            size: [2.; 2],
        })],
        &mut Reference,
    )
    .unwrap();
    d.apply(
        "refine",
        vec![Operation::SurfaceRegion {
            faces: d.mesh().faces.keys().copied().collect(),
            spec: mesh_model::surface_region::Spec {
                inset: 0.05,
                depth: 0.05,
            },
        }],
        &mut Reference,
    )
    .unwrap();
    for stage in 0..3 {
        if stage == 1 {
            d.undo().unwrap();
        }
        if stage == 2 {
            d.apply(
                "new-branch",
                vec![Operation::SetMaterial {
                    faces: d.mesh().faces.keys().copied().collect(),
                    material: 2,
                }],
                &mut Reference,
            )
            .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        state.capabilities = capabilities_before("surface_detailing_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("surface_detailing_v1")
        );
    }
}
#[test]
fn detailing_classifier_covers_all_new_payloads() {
    for kind in [
        "surface_region",
        "surface_cut",
        "conform_surface",
        "multi_sweep",
    ] {
        assert!(uses_detailing(
            &serde_json::json!({"nested":[{"kind":kind}]})
        ));
    }
    assert!(!uses_detailing(&serde_json::json!({"kind":"conform"})));
}
#[test]
fn curved_capability_checks_current_history_and_abandoned_receipts() {
    let mut old = checkpoint();
    old.capabilities = capabilities_before("curved_hard_surface_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"curved_hard_surface_v1".into())
    );
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply(
        "box",
        vec![Operation::Primitive(mesh_model::Primitive::Box {
            size: [2.; 3],
        })],
        &mut Reference,
    )
    .unwrap();
    d.apply(
        "refine",
        vec![Operation::SubdivideSemiSharp {
            faces: d.mesh().faces.keys().copied().collect(),
            decay: 0.25,
        }],
        &mut Reference,
    )
    .unwrap();
    for stage in 0..3 {
        if stage == 1 {
            d.undo().unwrap();
        }
        if stage == 2 {
            d.apply(
                "new-branch",
                vec![Operation::SetMaterial {
                    faces: d.mesh().faces.keys().copied().collect(),
                    material: 2,
                }],
                &mut Reference,
            )
            .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        state.capabilities = capabilities_before("curved_hard_surface_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("curved_hard_surface_v1")
        );
    }
}
#[test]
fn prismatic_program_parameter_replay_and_native_roundtrip() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../docs/examples/prismatic-bevel.jsonl"
    ))
    .unwrap();
    let commands: Vec<Command> = serde_json::from_value(fixture["commands"].clone()).unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands("opening", commands, &mut Reference)
        .unwrap();
    assert_eq!(
        d.state.content.outputs["opening_bevel.bevel_faces"]
            .entities
            .len(),
        16
    );
    let saved = d.to_json().unwrap();
    let mut loaded = Document::from_json(&saved).unwrap();
    assert_eq!(loaded.mesh(), d.mesh());
    let command: Command = serde_json::from_value(
        serde_json::json!({"command":"set_parameters","values":{"width":0.035}}),
    )
    .unwrap();
    loaded
        .apply_commands("resize", vec![command], &mut Reference)
        .unwrap();
    mesh_model::validate(loaded.mesh()).unwrap();
    assert_ne!(loaded.mesh(), d.mesh());
    assert_eq!(
        loaded.state.content.outputs["opening_bevel.bevel_faces"]
            .entities
            .len(),
        16
    );
}
#[test]
fn shaped_opening_rim_capability_guards_program_history_and_abandoned_receipts() {
    let mut old = checkpoint();
    old.capabilities = capabilities_before("shaped_opening_rims_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"shaped_opening_rims_v1".into())
    );
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../docs/examples/shaped-opening-rim.jsonl"
    ))
    .unwrap();
    let commands: Vec<Command> = serde_json::from_value(fixture["commands"].clone()).unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands("shaped", commands, &mut Reference)
        .unwrap();
    for stage in 0..3 {
        if stage == 1 {
            d.undo().unwrap();
        }
        if stage == 2 {
            d.apply(
                "branch",
                vec![Operation::Primitive(mesh_model::Primitive::Box {
                    size: [2.; 3],
                })],
                &mut Reference,
            )
            .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        state.capabilities = capabilities_before("shaped_opening_rims_v1");
        let error = Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap();
        assert!(
            error.to_string().contains("shaped_opening_rims_v1"),
            "{error}"
        );
    }
    assert!(uses_shaped_opening_rim(
        &serde_json::json!({"nested":[{"kind":"shaped_opening_rim"}]})
    ));
}
#[test]
fn edited_opening_rim_capability_guards_program_history_and_abandoned_receipts() {
    let mut old = checkpoint();
    old.capabilities = capabilities_before("edited_opening_rims_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"edited_opening_rims_v1".into())
    );
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../docs/examples/edited-opening-rim.jsonl"
    ))
    .unwrap();
    let commands: Vec<Command> = serde_json::from_value(fixture["commands"].clone()).unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands("shaped", commands, &mut Reference)
        .unwrap();
    for stage in 0..3 {
        if stage == 1 {
            d.undo().unwrap();
        }
        if stage == 2 {
            d.apply(
                "branch",
                vec![Operation::Primitive(mesh_model::Primitive::Box {
                    size: [2.; 3],
                })],
                &mut Reference,
            )
            .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        state.capabilities = capabilities_before("edited_opening_rims_v1");
        let error = Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap();
        assert!(
            error.to_string().contains("edited_opening_rims_v1"),
            "{error}"
        );
    }
    assert!(uses_edited_opening_rim(
        &serde_json::json!({"nested":[{"kind":"edited_opening_rim"}]})
    ));
}
#[test]
fn opening_rim_capability_migrates_only_clean_states_and_checks_all_ledgers() {
    let mut old = checkpoint();
    old.capabilities = capabilities_before("opening_rims_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"opening_rims_v1".into())
    );
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let profile = mesh_model::Profile {
        outer: mesh_model::ProfileShape::Rectangle {
            center: [0.; 2],
            size: [8., 6.],
        },
        holes: vec![mesh_model::ProfileHole {
            name: "opening".into(),
            shape: mesh_model::ProfileShape::Rectangle {
                center: [0.; 2],
                size: [4., 2.],
            },
        }],
    };
    d.apply(
        "profile",
        vec![Operation::Primitive(mesh_model::Primitive::Profile {
            profile,
        })],
        &mut Reference,
    )
    .unwrap();
    let face = *d.mesh().faces.keys().next().unwrap();
    d.apply(
        "prism",
        vec![Operation::ExtrudeProfile { face, height: 3. }],
        &mut Reference,
    )
    .unwrap();
    let face = *d
        .mesh()
        .faces
        .iter()
        .find(|(_, f)| {
            !f.hole_names.is_empty() && f.vertices.iter().all(|v| d.mesh().vertices[v][2] == 3.)
        })
        .unwrap()
        .0;
    d.apply(
        "rim",
        vec![Operation::OpeningRim {
            face,
            hole: "opening".into(),
            width: 0.2,
            segments: 4,
            profile: mesh_model::opening_rim::Profile::Round,
        }],
        &mut Reference,
    )
    .unwrap();
    for stage in 0..3 {
        if stage == 1 {
            d.undo().unwrap();
        }
        if stage == 2 {
            d.apply(
                "branch",
                vec![Operation::SetMaterial {
                    faces: d.mesh().faces.keys().copied().collect(),
                    material: 2,
                }],
                &mut Reference,
            )
            .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        state.capabilities = capabilities_before("opening_rims_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("opening_rims_v1")
        );
    }
    assert!(uses_opening_rim(
        &serde_json::json!({"nested":[{"kind":"opening_rim"}]})
    ));
}
#[test]
fn prismatic_capability_checks_current_history_and_abandoned_receipts() {
    let mut old = checkpoint();
    old.capabilities = capabilities_before("prismatic_bevel_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"prismatic_bevel_v1".into())
    );
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply(
        "box",
        vec![Operation::Primitive(mesh_model::Primitive::Box {
            size: [2.; 3],
        })],
        &mut Reference,
    )
    .unwrap();
    let edge = *d.mesh().edges.keys().next().unwrap();
    d.apply(
        "bevel",
        vec![Operation::PrismaticBevel {
            edges: vec![edge],
            width: 0.1,
            segments: 3,
            attribute_policy: Default::default(),
        }],
        &mut Reference,
    )
    .unwrap();
    for stage in 0..3 {
        if stage == 1 {
            d.undo().unwrap();
        }
        if stage == 2 {
            d.apply(
                "new-branch",
                vec![Operation::SetMaterial {
                    faces: d.mesh().faces.keys().copied().collect(),
                    material: 2,
                }],
                &mut Reference,
            )
            .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        state.capabilities = capabilities_before("prismatic_bevel_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("prismatic_bevel_v1")
        );
    }
    assert!(uses_prismatic_bevel(
        &serde_json::json!({"nested":[{"kind":"prismatic_bevel"}]})
    ));
    assert!(!uses_curved(&serde_json::json!({"kind":"prismatic_bevel"})));
}
#[test]
fn finishing_attribute_capability_checks_current_history_and_abandoned_receipts() {
    let mut old = checkpoint();
    old.capabilities = capabilities_before("finishing_attributes_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"finishing_attributes_v1".into())
    );
    for profile in [false, true] {
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply(
            "box",
            vec![Operation::Primitive(mesh_model::Primitive::Box {
                size: [2.; 3],
            })],
            &mut Reference,
        )
        .unwrap();
        let edge = *d.mesh().edges.keys().next().unwrap();
        let op = if profile {
            Operation::BevelProfile {
                edges: vec![edge],
                width: 0.1,
                segments: 3,
                attribute_policy: mesh_model::BevelAttributePolicy::GeneratedCharts,
            }
        } else {
            Operation::PrismaticBevel {
                edges: vec![edge],
                width: 0.1,
                segments: 3,
                attribute_policy: mesh_model::BevelAttributePolicy::GeneratedCharts,
            }
        };
        d.apply("finish", vec![op], &mut Reference).unwrap();
        for stage in 0..3 {
            if stage == 1 {
                d.undo().unwrap();
            }
            if stage == 2 {
                d.apply(
                    "branch",
                    vec![Operation::SetMaterial {
                        faces: d.mesh().faces.keys().copied().collect(),
                        material: 2,
                    }],
                    &mut Reference,
                )
                .unwrap();
            }
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
            state.capabilities = capabilities_before("finishing_attributes_v1");
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("finishing_attributes_v1")
            );
        }
    }
    assert!(uses_finishing_attributes(
        &serde_json::json!({"nested":[{"kind":"prismatic_bevel","attribute_policy":"generated_charts"}]})
    ));
    assert!(!uses_finishing_attributes(
        &serde_json::json!({"kind":"prismatic_bevel"})
    ));
}
#[test]
fn curved_classifier_covers_nested_program_and_selection_payloads() {
    for kind in [
        "subdivide_semi_sharp",
        "local_bevel",
        "lattice",
        "conform",
        "conformal_uv",
        "stitch_uv",
        "pack_uv_density",
    ] {
        assert!(uses_curved(&serde_json::json!({"nested":[{"kind":kind}]})));
    }
    assert!(!uses_curved(&serde_json::json!({"kind":"subdivide"})));
}
#[test]
fn equal_revision_foreign_prepared_owner_is_rejected() {
    let mut a = Document::new(PolyMesh::default()).unwrap();
    let mut b = Document::new(PolyMesh::default()).unwrap();
    let p = a
        .prepare(
            "box",
            vec![Operation::Primitive(mesh_model::Primitive::Box {
                size: [2.; 3],
            })],
            &mut Reference,
        )
        .unwrap();
    assert_eq!(a.revision(), b.revision());
    assert!(matches!(b.commit(p), Err(DocumentError::Stale)));
}
#[test]
fn fitted_capability_covers_current_history_and_abandoned_receipts() {
    let mut old = checkpoint();
    old.capabilities = capabilities_before("fitted_panels_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"fitted_panels_v1".into())
    );
    let program = serde_json::from_str(include_str!(
        "../../../../artifacts/fitted-panels/panel-program.json"
    ))
    .unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "fitted",
        vec![Command::DefineProgram { program }],
        &mut Reference,
    )
    .unwrap();
    for stage in 0..3 {
        if stage == 1 {
            d.undo().unwrap();
        }
        if stage == 2 {
            d.apply(
                "new_branch",
                vec![Operation::Primitive(mesh_model::Primitive::Box {
                    size: [1.; 3],
                })],
                &mut Reference,
            )
            .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        state.capabilities = capabilities_before("fitted_panels_v1");
        let error = Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap();
        assert!(error.to_string().contains("fitted_panels_v1"), "{error}");
    }
    assert!(uses_fitted_panels(
        &serde_json::json!({"nested":[{"kind":"fitted_panel"}]})
    ));
    assert!(!uses_fitted_panels(
        &serde_json::json!({"kind":"shell_finish"})
    ));
}
#[test]
fn concave_offset_capability_covers_current_history_and_abandoned_receipts() {
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before("concave_profile_offsets_v1");
    assert!(
        Document::from_json(&with_valid_checksum(clean))
            .unwrap()
            .capabilities()
            .contains(&"concave_profile_offsets_v1".into())
    );
    let program = serde_json::from_str(include_str!(
        "../../../../artifacts/concave-offsets/offset-program.json"
    ))
    .unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "offset",
        vec![Command::DefineProgram { program }],
        &mut Reference,
    )
    .unwrap();
    for stage in 0..3 {
        if stage == 1 {
            d.undo().unwrap();
        }
        if stage == 2 {
            d.apply(
                "branch",
                vec![Operation::Primitive(mesh_model::Primitive::Box {
                    size: [1.; 3],
                })],
                &mut Reference,
            )
            .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        state.capabilities = capabilities_before("concave_profile_offsets_v1");
        let error = Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap();
        assert!(
            error.to_string().contains("concave_profile_offsets_v1"),
            "{error}"
        );
    }
}
#[test]
fn panel_seat_capability_covers_current_history_and_receipts() {
    let mut old = checkpoint();
    old.capabilities = capabilities_before("panel_seats_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"panel_seats_v1".into())
    );
    let program = serde_json::from_str(include_str!(
        "../../../../artifacts/panel-seats/panel-program.json"
    ))
    .unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "panel",
        vec![Command::DefineProgram { program }],
        &mut Reference,
    )
    .unwrap();
    for stage in 0..3 {
        if stage == 1 {
            d.undo().unwrap();
        }
        if stage == 2 {
            d.apply(
                "branch",
                vec![Operation::Primitive(mesh_model::Primitive::Box {
                    size: [1.; 3],
                })],
                &mut Reference,
            )
            .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        state.capabilities = capabilities_before("panel_seats_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("panel_seats_v1")
        );
    }
}
#[test]
fn profile_append_capability_guards_current_history_and_abandoned_receipts() {
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before("profile_append_v1");
    assert!(
        Document::from_json(&with_valid_checksum(clean))
            .unwrap()
            .capabilities()
            .contains(&"profile_append_v1".into())
    );
    let program = serde_json::from_str(include_str!(
        "../../../../artifacts/append-profile/program.json"
    ))
    .unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "append",
        vec![Command::DefineProgram { program }],
        &mut Reference,
    )
    .unwrap();
    for stage in 0..3 {
        if stage == 1 {
            d.undo().unwrap();
        }
        if stage == 2 {
            d.apply(
                "branch",
                vec![Operation::Primitive(mesh_model::Primitive::Box {
                    size: [1.; 3],
                })],
                &mut Reference,
            )
            .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        state.capabilities = capabilities_before("profile_append_v1");
        let error = Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap();
        assert!(error.to_string().contains("profile_append_v1"), "{error}");
    }
}
#[test]
fn connected_bevel_capability_guards_current_history_and_abandoned_receipts() {
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before("connected_bevel_v1");
    assert!(
        Document::from_json(&with_valid_checksum(clean))
            .unwrap()
            .capabilities()
            .contains(&"connected_bevel_v1".into())
    );
    let example: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../docs/examples/connected-bevel.jsonl"
    ))
    .unwrap();
    let program = serde_json::from_value(example["commands"][0]["program"].clone()).unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "connected",
        vec![Command::DefineProgram { program }],
        &mut Reference,
    )
    .unwrap();
    for stage in 0..3 {
        if stage == 1 {
            d.undo().unwrap();
        }
        if stage == 2 {
            d.apply(
                "branch",
                vec![Operation::Primitive(mesh_model::Primitive::Box {
                    size: [1.; 3],
                })],
                &mut Reference,
            )
            .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        state.capabilities = capabilities_before("connected_bevel_v1");
        let error = Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap();
        assert!(error.to_string().contains("connected_bevel_v1"), "{error}");
    }
    assert!(uses_connected_bevel(
        &serde_json::json!({"nested":[{"kind":"connected_bevel"}]})
    ));
}

#[test]
fn rounded_bevel_capability_guards_current_history_and_abandoned_receipts() {
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before("rounded_bevel_v1");
    assert!(
        Document::from_json(&with_valid_checksum(clean))
            .unwrap()
            .capabilities()
            .contains(&"rounded_bevel_v1".into())
    );
    let program = serde_json::from_value(serde_json::json!({
        "version":1,"parameters":{},"steps":[
            {"name":"body","action":{"kind":"box","size":[2,2,2]}},
            {"name":"round","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"edge_bounds","min":[-1,-1,-1],"max":[1,1,-1],"mode":"contained"}},"entity_kind":"edge","min_count":4,"max_count":4},"operation":{"kind":"rounded_bevel","width":0.1,"segments":4}}}
        ]
    })).unwrap();
    let mut document = Document::new(PolyMesh::default()).unwrap();
    document
        .apply_commands(
            "rounded",
            vec![Command::DefineProgram { program }],
            &mut Reference,
        )
        .unwrap();
    for stage in 0..3 {
        if stage == 1 {
            document.undo().unwrap();
        }
        if stage == 2 {
            document
                .apply(
                    "branch",
                    vec![Operation::Primitive(mesh_model::Primitive::Box {
                        size: [1.; 3],
                    })],
                    &mut Reference,
                )
                .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&document.state).unwrap()).unwrap();
        // Isolate each ledger so another copy of the same operation cannot mask a missing guard.
        match stage {
            0 => {
                assert!(uses_rounded_bevel(&state.content));
                state.history.clear();
                state.requests.clear();
            }
            1 => {
                assert!(!uses_rounded_bevel(&state.content));
                assert!(state.history.iter().any(uses_rounded_bevel));
                state.requests.clear();
            }
            2 => {
                assert!(!uses_rounded_bevel(&state.content));
                assert!(!state.history.iter().any(uses_rounded_bevel));
                assert!(state.requests.values().any(uses_rounded_bevel));
            }
            _ => unreachable!(),
        }
        state.capabilities = capabilities_before("rounded_bevel_v1");
        let error = Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap();
        assert!(error.to_string().contains("rounded_bevel_v1"), "{error}");
    }
    assert!(uses_rounded_bevel(
        &serde_json::json!({"nested":[{"kind":"rounded_bevel"}]})
    ));
}

#[test]
fn integrated_pockets_capability_guards_each_operation_in_isolated_ledgers() {
    use serde_json::json;
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before("integrated_pockets_v1");
    assert!(
        Document::from_json(&with_valid_checksum(clean))
            .unwrap()
            .capabilities()
            .contains(&"integrated_pockets_v1".into())
    );
    let exit = json!({"source":{"kind":"query","query":{"kind":"normal","direction":[0,0,-1],"min_dot":0.999}},"entity_kind":"face","min_count":1,"max_count":1});
    let edits = [
        json!({"kind":"profile_pocket","params":{"anchor":[0,0,1],"tangent":[1,0,0],"profile":{"kind":"rectangle","center":[0,0],"size":[3,2]},"termination":{"kind":"blind","depth":0.5},"name":"service"}}),
        json!({"kind":"profile_pocket","params":{"anchor":[0,0,1],"tangent":[1,0,0],"profile":{"kind":"rectangle","center":[0,0],"size":[3,2]},"termination":{"kind":"through","exit":exit.clone()},"name":"service"}}),
        json!({"kind":"integrated_panel_seat","params":{"anchor":[0,0,1],"tangent":[1,0,0],"profile":{"kind":"rectangle","center":[0,0],"size":[3,2]},"exit":exit,"recess_depth":0.5,"lip_width":0.3,"gap":0.05,"cover_thickness":0.15,"part_spacing":4,"material":2}}),
        json!({"kind":"inset_region","distance":0.15,"attribute_policy":"generated_charts"}),
        json!({"kind":"extrude_region","distance":0.15,"attribute_policy":"generated_charts"}),
    ];
    for edit in edits {
        let kind = edit["kind"].as_str().unwrap().to_owned();
        let p=serde_json::from_value(json!({"version":1,"parameters":{},"steps":[{"name":"body","action":{"kind":"box","size":[8,6,2]}},{"name":"feature","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.999}},"entity_kind":"face","min_count":1,"max_count":1},"operation":edit}}]})).unwrap();
        let mut document = Document::new(PolyMesh::default()).unwrap();
        document
            .apply_commands(
                "feature",
                vec![Command::DefineProgram { program: p }],
                &mut Reference,
            )
            .unwrap();
        for stage in 0..3 {
            if stage == 1 {
                document.undo().unwrap();
            }
            if stage == 2 {
                document
                    .apply(
                        "branch",
                        vec![Operation::Primitive(mesh_model::Primitive::Box {
                            size: [1.; 3],
                        })],
                        &mut Reference,
                    )
                    .unwrap();
            }
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&document.state).unwrap()).unwrap();
            match stage {
                0 => {
                    assert!(uses_integrated_pockets(&state.content), "{kind}");
                    state.history.clear();
                    state.requests.clear();
                }
                1 => {
                    assert!(!uses_integrated_pockets(&state.content), "{kind}");
                    assert!(state.history.iter().any(uses_integrated_pockets), "{kind}");
                    state.requests.clear();
                }
                2 => {
                    assert!(!uses_integrated_pockets(&state.content), "{kind}");
                    assert!(!state.history.iter().any(uses_integrated_pockets), "{kind}");
                    assert!(
                        state.requests.values().any(uses_integrated_pockets),
                        "{kind}"
                    );
                }
                _ => unreachable!(),
            }
            state.capabilities = capabilities_before("integrated_pockets_v1");
            let error = Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap();
            assert!(
                error.to_string().contains("integrated_pockets_v1"),
                "{kind}, stage {stage}: {error}"
            );
        }
    }
    for kind in ["inset_region", "extrude_region"] {
        assert!(!uses_integrated_pockets(&json!({"kind":kind})));
        assert!(!uses_integrated_pockets(
            &json!({"kind":kind,"attribute_policy":"legacy"})
        ));
        assert!(uses_integrated_pockets(
            &json!({"nested":[{"kind":kind,"attribute_policy":"generated_charts"}]})
        ));
    }
}

#[test]
fn feature_finishing_capability_guards_each_operation_in_isolated_ledgers() {
    use serde_json::json;
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before("feature_finishing_v1");
    assert!(
        Document::from_json(&with_valid_checksum(clean))
            .unwrap()
            .capabilities()
            .contains(&"feature_finishing_v1".into())
    );
    let edits = [
        json!({"kind":"raised_profile","params":{"anchor":[0,0,1],"tangent":[1,0,0],"profile":{"kind":"rectangle","center":[0,0],"size":[3,2]},"height":0.5,"name":"pad"}}),
        json!({"kind":"path_feature","params":{"anchor":[0,0,1],"tangent":[1,0,0],"path":[[-2,0],[0,0],[0,1]],"width":0.2,"feature":{"kind":"groove","depth":0.1},"name":"line"}}),
        json!({"kind":"path_feature","params":{"anchor":[0,0,1],"tangent":[1,0,0],"path":[[-2,0],[0,0],[0,1]],"width":0.2,"feature":{"kind":"rib","height":0.1},"name":"rib"}}),
        json!({"kind":"pocket_finish","params":{"boundary":{"kind":"hole","name":"service"},"width":0.1,"segments":3,"profile":"round"}}),
    ];
    for edit in edits {
        let kind = edit["kind"].as_str().unwrap().to_owned();
        let target = json!({"source":{"kind":"query","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.999}},"entity_kind":"face","min_count":1,"max_count":1});
        let mut steps = vec![json!({"name":"body","action":{"kind":"box","size":[8,6,2]}})];
        let mut feature_target = target.clone();
        if kind == "pocket_finish" {
            steps.push(json!({"name":"pocket","action":{"kind":"edit","target":target,"operation":{"kind":"profile_pocket","params":{"anchor":[0,0,1],"tangent":[1,0,0],"profile":{"kind":"rectangle","center":[0,0],"size":[3,2]},"termination":{"kind":"blind","depth":0.5},"name":"service"}}}}));
            feature_target = json!({"source":{"kind":"output","step":"pocket","role":"rim"},"entity_kind":"face","min_count":1,"max_count":1});
        }
        steps.push(json!({"name":"feature","action":{"kind":"edit","target":feature_target,"operation":edit}}));
        let p = serde_json::from_value(json!({"version":1,"parameters":{},"steps":steps})).unwrap();
        let mut document = Document::new(PolyMesh::default()).unwrap();
        document
            .apply_commands(
                "feature",
                vec![Command::DefineProgram { program: p }],
                &mut Reference,
            )
            .unwrap();
        for stage in 0..3 {
            if stage == 1 {
                document.undo().unwrap();
            }
            if stage == 2 {
                document
                    .apply(
                        "branch",
                        vec![Operation::Primitive(mesh_model::Primitive::Box {
                            size: [1.; 3],
                        })],
                        &mut Reference,
                    )
                    .unwrap();
            }
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&document.state).unwrap()).unwrap();
            match stage {
                0 => {
                    assert!(uses_feature_finishing(&state.content), "{kind}");
                    state.history.clear();
                    state.requests.clear();
                }
                1 => {
                    assert!(!uses_feature_finishing(&state.content), "{kind}");
                    assert!(state.history.iter().any(uses_feature_finishing), "{kind}");
                    state.requests.clear();
                }
                2 => {
                    assert!(!uses_feature_finishing(&state.content), "{kind}");
                    assert!(!state.history.iter().any(uses_feature_finishing), "{kind}");
                    assert!(
                        state.requests.values().any(uses_feature_finishing),
                        "{kind}"
                    );
                }
                _ => unreachable!(),
            }
            state.capabilities = capabilities_before("feature_finishing_v1");
            let error = Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap();
            assert!(
                error.to_string().contains("feature_finishing_v1"),
                "{kind}, stage {stage}: {error}"
            );
        }
    }
}

#[test]
fn closed_features_capability_guards_current_history_and_abandoned_requests() {
    use serde_json::json;
    let target = json!({"source":{"kind":"query","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.999}},"entity_kind":"face","min_count":1,"max_count":1});
    let edits = [
        json!({"kind":"closed_path_feature","params":{"anchor":[0,0,1],"tangent":[1,0,0],"path":[[-2,-1],[2,-1],[2,1],[-2,1]],"width":0.2,"corner":"miter","feature":{"kind":"groove","depth":0.1},"name":"loop"}}),
        json!({"kind":"edge_flange","edge":{"source":{"kind":"query","query":{"kind":"edge_bounds","min":[-4,-3,1],"max":[4,-3,1],"mode":"contained"}},"entity_kind":"edge","min_count":1,"max_count":1},"params":{"span":[1,3],"reach":0.5,"thickness":0.2}}),
        json!({"kind":"feature_pattern","params":{"feature":{"kind":"raised_profile","params":{"anchor":[-1,0,1],"tangent":[1,0,0],"profile":{"kind":"rectangle","center":[0,0],"size":[0.5,0.5]},"height":0.2,"name":"pads"}},"placement":{"kind":"linear","step":[2,0],"count":2}}}),
    ];
    let mut programs=edits.into_iter().map(|operation|json!({"version":1,"parameters":{},"steps":[{"name":"box","action":{"kind":"box","size":[8,6,2]}},{"name":"detail","action":{"kind":"edit","target":target,"operation":operation}}]})).collect::<Vec<_>>();
    programs.push(json!({"version":1,"parameters":{},"steps":[{"name":"box","action":{"kind":"box","size":[8,6,2]}},{"name":"body","action":{"kind":"define_component","selection":{"seed":target,"min_count":6,"max_count":100}}}]}));
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before("closed_features_v1");
    assert!(
        Document::from_json(&with_valid_checksum(clean))
            .unwrap()
            .capabilities()
            .contains(&"closed_features_v1".into())
    );
    for p in programs {
        let mut document = Document::new(PolyMesh::default()).unwrap();
        document
            .apply_commands(
                "feature",
                vec![Command::DefineProgram {
                    program: serde_json::from_value(p).unwrap(),
                }],
                &mut Reference,
            )
            .unwrap();
        for stage in 0..3 {
            if stage == 1 {
                document.undo().unwrap();
            }
            if stage == 2 {
                document
                    .apply(
                        "branch",
                        vec![Operation::Primitive(mesh_model::Primitive::Box {
                            size: [1.; 3],
                        })],
                        &mut Reference,
                    )
                    .unwrap();
            }
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&document.state).unwrap()).unwrap();
            match stage {
                0 => {
                    assert!(uses_closed_features(&state.content));
                    state.history.clear();
                    state.requests.clear();
                }
                1 => {
                    assert!(!uses_closed_features(&state.content));
                    assert!(state.history.iter().any(uses_closed_features));
                    state.requests.clear();
                }
                2 => {
                    assert!(!uses_closed_features(&state.content));
                    assert!(!state.history.iter().any(uses_closed_features));
                    assert!(state.requests.values().any(uses_closed_features));
                }
                _ => unreachable!(),
            }
            state.capabilities = capabilities_before("closed_features_v1");
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("closed_features_v1")
            );
        }
    }
    assert!(uses_closed_features(
        &json!({"command":"remove_component","name":"body"})
    ));
    assert!(uses_closed_features(
        &json!({"kind":"component","name":"body"})
    ));
    assert!(!uses_closed_features(&json!({"components":{}})));
}

#[test]
fn mesh_edit_primitives_capability_guards_current_history_and_abandoned_requests() {
    use serde_json::json;
    let face = json!({"source":{"kind":"query","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.999}},"entity_kind":"face","min_count":1,"max_count":1});
    let edges = json!({"source":{"kind":"face_edges","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.999}},"entity_kind":"edge","min_count":4,"max_count":4});
    let corner = json!({"source":{"kind":"query","query":{"kind":"vertex_bounds","min":[0.99,0.99,0.99],"max":[1.01,1.01,1.01]}},"entity_kind":"vertex","min_count":1,"max_count":1});
    let base = json!({"name":"box","action":{"kind":"box","size":[2,2,2]}});
    let mut programs = vec![
        json!({"version":1,"parameters":{},"steps":[base,{"name":"detail","action":{"kind":"edit","target":face,"operation":{"kind":"extrude_region_transform","params":{"offset":[0,0,1],"scale":[0.8,0.8],"twist_degrees":0,"segments":2,"pivot":[0,0,1],"tangent":[1,0,0]}}}}]}),
        json!({"version":1,"parameters":{},"steps":[base,{"name":"detail","action":{"kind":"edit","target":corner,"operation":{"kind":"bevel_vertices","width":0.2,"segments":2}}}]}),
        json!({"version":1,"parameters":{},"steps":[base,{"name":"detail","action":{"kind":"edit","target":edges,"operation":{"kind":"split_edges","fractions":[0.5]}}}]}),
    ];
    // Merge a new boundary midpoint into its adjacent corner, preserving every face.
    let split_edge = json!({"source":{"kind":"query","query":{"kind":"edge_bounds","min":[-1,-1,1],"max":[1,-1,1],"mode":"contained"}},"entity_kind":"edge","min_count":1,"max_count":1});
    programs.push(json!({"version":1,"parameters":{},"steps":[base,{"name":"split","action":{"kind":"edit","target":split_edge,"operation":{"kind":"split_edges","fractions":[0.5]}}},{"name":"detail","action":{"kind":"edit","target":{"source":{"kind":"output","step":"split","role":"vertices.inserted"},"entity_kind":"vertex","min_count":1,"max_count":1},"operation":{"kind":"merge_vertices","target":{"kind":"vertex","target":{"source":{"kind":"query","query":{"kind":"vertex_bounds","min":[-1,-1,1],"max":[-1,-1,1]}},"entity_kind":"vertex","min_count":1,"max_count":1}}}}}]}));
    programs.push(json!({"version":1,"parameters":{},"steps":[{"name":"plane","action":{"kind":"plane","size":[2,2]}},{"name":"detail","action":{"kind":"edit","target":edges,"operation":{"kind":"extrude_edges","offset":[0,0,1],"segments":2}}}]}));
    programs.push(json!({"version":1,"parameters":{},"steps":[base,{"name":"query_only","action":{"kind":"edit","target":corner,"operation":{"kind":"transform","matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0]}}}]}));
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before("mesh_edit_primitives_v1");
    assert!(
        Document::from_json(&with_valid_checksum(clean))
            .unwrap()
            .capabilities()
            .contains(&"mesh_edit_primitives_v1".into())
    );
    for p in programs {
        let mut document = Document::new(PolyMesh::default()).unwrap();
        document
            .apply_commands(
                "feature",
                vec![Command::DefineProgram {
                    program: serde_json::from_value(p).unwrap(),
                }],
                &mut Reference,
            )
            .unwrap();
        for stage in 0..3 {
            if stage == 1 {
                document.undo().unwrap();
            }
            if stage == 2 {
                document
                    .apply(
                        "branch",
                        vec![Operation::Primitive(mesh_model::Primitive::Box {
                            size: [1.; 3],
                        })],
                        &mut Reference,
                    )
                    .unwrap();
            }
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&document.state).unwrap()).unwrap();
            match stage {
                0 => {
                    assert!(uses_mesh_edit_primitives(&state.content));
                    state.history.clear();
                    state.requests.clear();
                }
                1 => {
                    assert!(!uses_mesh_edit_primitives(&state.content));
                    assert!(state.history.iter().any(uses_mesh_edit_primitives));
                    state.requests.clear();
                }
                2 => {
                    assert!(!uses_mesh_edit_primitives(&state.content));
                    assert!(!state.history.iter().any(uses_mesh_edit_primitives));
                    assert!(state.requests.values().any(uses_mesh_edit_primitives));
                }
                _ => unreachable!(),
            }
            state.capabilities = capabilities_before("mesh_edit_primitives_v1");
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("mesh_edit_primitives_v1")
            );
        }
    }
    assert!(uses_mesh_edit_primitives(
        &json!({"kind":"vertex_bounds","min":[0,0,0],"max":[1,1,1]})
    ));
}

#[test]
fn mesh_edit_capability_recognizes_each_independent_wire_kind() {
    for kind in [
        "split_edges",
        "merge_vertices",
        "bevel_vertices",
        "extrude_edges",
        "extrude_region_transform",
        "vertex_bounds",
    ] {
        assert!(uses_mesh_edit_primitives(&serde_json::json!({"kind":kind})));
    }
    assert!(!uses_mesh_edit_primitives(
        &serde_json::json!({"kind":"extrude_region"})
    ));
}

#[test]
fn local_mesh_modeling_capability_guards_independent_operations_in_all_ledgers() {
    use serde_json::json;
    let eval = |m: &PolyMesh, op: Operation| {
        mesh_model::evaluate_reference(&mesh_model::plan(m, &op).unwrap()).unwrap()
    };
    let plane = eval(
        &PolyMesh::default(),
        Operation::Primitive(mesh_model::Primitive::Plane { size: [2.; 2] }),
    );
    let face = *plane.faces.keys().next().unwrap();
    let grid = eval(
        &plane,
        Operation::SubdivideFaces {
            faces: vec![face],
            segments: 2,
        },
    );
    let edge = *plane.edges.keys().next().unwrap();
    let split = eval(
        &plane,
        Operation::SplitEdges {
            edges: vec![edge],
            fractions: vec![0.5],
        },
    );
    let midpoint = split
        .vertices
        .iter()
        .find(|(v, _)| !plane.vertices.contains_key(v))
        .unwrap()
        .1;
    let face_target = |n| json!({"source":{"kind":"query","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.999}},"entity_kind":"face","min_count":n,"max_count":n});
    let edge_target = json!({"source":{"kind":"query","query":{"kind":"edge_bounds","min":[0,-1,0],"max":[0,0,0],"mode":"contained"}},"entity_kind":"edge","min_count":1,"max_count":1});
    let vertex_target = json!({"source":{"kind":"query","query":{"kind":"vertex_bounds","min":midpoint,"max":midpoint}},"entity_kind":"vertex","min_count":1,"max_count":1});
    // Each program contains only one new operation. Fixture construction is outside
    // the document so another operation cannot accidentally satisfy its usage guard.
    let cases = vec![
        (
            plane.clone(),
            face_target(1),
            json!({"kind":"subdivide_faces","segments":2}),
        ),
        (
            plane.clone(),
            face_target(1),
            json!({"kind":"inset_faces_individual","distance":0.2}),
        ),
        (
            plane.clone(),
            face_target(1),
            json!({"kind":"extrude_faces_individual","distance":0.5,"scale":0.8}),
        ),
        (split, vertex_target, json!({"kind":"dissolve_vertices"})),
        (
            grid.clone(),
            edge_target,
            json!({"kind":"dissolve_edges_region"}),
        ),
        (grid, face_target(4), json!({"kind":"dissolve_faces"})),
        (
            plane,
            face_target(1),
            json!({"kind":"knife_path","points":[[-1,-0.25,0],[1,0.25,0]]}),
        ),
    ];
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before("local_mesh_modeling_v1");
    assert!(
        Document::from_json(&with_valid_checksum(clean))
            .unwrap()
            .capabilities()
            .contains(&"local_mesh_modeling_v1".into())
    );
    for (base, target, operation) in cases {
        let label = operation["kind"].as_str().unwrap().to_owned();
        assert!(uses_local_mesh_modeling(&operation), "{label}");
        let program = json!({"version":1,"parameters":{},"steps":[{"name":"detail","action":{"kind":"edit","target":target,"operation":operation}}]});
        let mut document = Document::new(base).unwrap();
        document
            .apply_commands(
                "feature",
                vec![Command::DefineProgram {
                    program: serde_json::from_value(program).unwrap(),
                }],
                &mut Reference,
            )
            .unwrap_or_else(|e| panic!("{label}: {e}"));
        for stage in 0..3 {
            if stage == 1 {
                document.undo().unwrap();
            }
            if stage == 2 {
                document
                    .apply_commands(
                        "branch",
                        vec![Command::SetSelection {
                            name: "branch".into(),
                            selection: Selection::faces(document.mesh().faces.keys().copied()),
                        }],
                        &mut Reference,
                    )
                    .unwrap();
            }
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&document.state).unwrap()).unwrap();
            match stage {
                0 => {
                    assert!(uses_local_mesh_modeling(&state.content), "{label}");
                    state.history.clear();
                    state.requests.clear();
                }
                1 => {
                    assert!(!uses_local_mesh_modeling(&state.content));
                    assert!(
                        state.history.iter().any(uses_local_mesh_modeling),
                        "{label}"
                    );
                    state.requests.clear();
                }
                2 => {
                    assert!(!uses_local_mesh_modeling(&state.content));
                    assert!(!state.history.iter().any(uses_local_mesh_modeling));
                    assert!(
                        state.requests.values().any(uses_local_mesh_modeling),
                        "{label}"
                    );
                }
                _ => unreachable!(),
            }
            state.capabilities = capabilities_before("local_mesh_modeling_v1");
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("local_mesh_modeling_v1"),
                "{label} stage {stage}"
            );
        }
    }
    assert!(!uses_local_mesh_modeling(&json!({"kind":"extrude_region"})));
}

#[test]
fn topology_editing_capability_guards_each_operation_in_current_history_and_receipts() {
    use serde_json::json;
    let eval = |mesh: &PolyMesh, op: Operation| {
        mesh_model::evaluate_reference(&mesh_model::plan(mesh, &op).unwrap()).unwrap()
    };
    let plane = eval(
        &PolyMesh::default(),
        Operation::Primitive(mesh_model::Primitive::Plane { size: [2.; 2] }),
    );
    let face = *plane.faces.keys().next().unwrap();
    let triangles = eval(&plane, Operation::TriangulateFaces { faces: vec![face] });
    let grid = eval(
        &plane,
        Operation::SubdivideFaces {
            faces: vec![face],
            segments: 2,
        },
    );
    let target = |kind, query, n| json!({"source":{"kind":"query","query":query},"entity_kind":kind,"min_count":n,"max_count":n});
    let all = target(
        "face",
        json!({"kind":"normal","direction":[0,0,1],"min_dot":0.999}),
        1,
    );
    let diagonal = target(
        "edge",
        json!({"kind":"edge_bounds","min":[0,0,0],"max":[0,0,0],"mode":"intersects"}),
        1,
    );
    let corner = target(
        "vertex",
        json!({"kind":"vertex_bounds","min":[-1,-1,0],"max":[-1,-1,0]}),
        1,
    );
    let seam = target(
        "edge",
        json!({"kind":"edge_bounds","min":[0,-1,0],"max":[0,1,0],"mode":"contained"}),
        2,
    );
    let side = target(
        "face",
        json!({"kind":"face_bounds","min":[-1,-1,0],"max":[0,1,0],"mode":"contained"}),
        2,
    );
    let endpoint = target(
        "vertex",
        json!({"kind":"vertex_bounds","min":[0,-1,0],"max":[0,-1,0]}),
        1,
    );
    let one_side = target(
        "face",
        json!({"kind":"face_bounds","min":[-1,-1,0],"max":[0,0,0],"mode":"contained"}),
        1,
    );
    let cases = vec![
        (plane.clone(), all, json!({"kind":"triangulate_faces"})),
        (triangles, diagonal, json!({"kind":"triangles_to_quads"})),
        (
            plane,
            corner,
            json!({"kind":"vertex_slide","direction":[1,0,0],"min_dot":0.999,"factor":0.25}),
        ),
        (
            grid.clone(),
            seam,
            json!({"kind":"rip_edges","side_faces":side,"offset":[-0.2,0,0]}),
        ),
        (
            grid,
            endpoint,
            json!({"kind":"rip_vertices","side_faces":one_side,"offset":[-0.2,0,0]}),
        ),
    ];
    let mut old = checkpoint();
    old.capabilities = capabilities_before("topology_editing_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"topology_editing_v1".into())
    );
    for (base, target, operation) in cases {
        let name = operation["kind"].as_str().unwrap().to_owned();
        assert!(uses_topology_editing(&operation), "{name}");
        let program = json!({"version":1,"parameters":{},"steps":[{"name":"edit","action":{"kind":"edit","target":target,"operation":operation}}]});
        let mut d = Document::new(base).unwrap();
        d.apply_commands(
            "edit",
            vec![Command::DefineProgram {
                program: serde_json::from_value(program).unwrap(),
            }],
            &mut Reference,
        )
        .unwrap_or_else(|e| panic!("{name}: {e}"));
        for stage in 0..3 {
            if stage == 1 {
                d.undo().unwrap();
            }
            if stage == 2 {
                d.apply_commands(
                    "branch",
                    vec![Command::SetSelection {
                        name: "branch".into(),
                        selection: Selection::faces(d.mesh().faces.keys().copied()),
                    }],
                    &mut Reference,
                )
                .unwrap();
            }
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
            match stage {
                0 => {
                    assert!(uses_topology_editing(&state.content));
                    state.history.clear();
                    state.requests.clear();
                }
                1 => {
                    assert!(!uses_topology_editing(&state.content));
                    assert!(state.history.iter().any(uses_topology_editing));
                    state.requests.clear();
                }
                2 => {
                    assert!(!uses_topology_editing(&state.content));
                    assert!(!state.history.iter().any(uses_topology_editing));
                    assert!(state.requests.values().any(uses_topology_editing));
                }
                _ => unreachable!(),
            }
            state.capabilities = capabilities_before("topology_editing_v1");
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("topology_editing_v1"),
                "{name} ledger {stage}"
            );
        }
    }
    assert!(!uses_topology_editing(&json!({"kind":"edge_slide"})));
}

#[test]
fn mesh_shaping_capability_guards_current_history_and_abandoned_receipts() {
    use serde_json::json;
    let plane = mesh_model::evaluate_reference(
        &mesh_model::plan(
            &PolyMesh::default(),
            &Operation::Primitive(mesh_model::Primitive::Plane { size: [2.; 2] }),
        )
        .unwrap(),
    )
    .unwrap();
    let target = |kind, query, n| json!({"source":{"kind":"query","query":query},"entity_kind":kind,"min_count":n,"max_count":n});
    let vertices = target(
        "vertex",
        json!({"kind":"vertex_bounds","min":[-1,-1,0],"max":[1,1,0]}),
        4,
    );
    let edges = target(
        "edge",
        json!({"kind":"edge_bounds","min":[-1,-1,0],"max":[1,1,0],"mode":"contained"}),
        4,
    );
    let pin = target(
        "vertex",
        json!({"kind":"vertex_bounds","min":[-1,-1,0],"max":[-1,-1,0]}),
        1,
    );
    let top = target(
        "edge",
        json!({"kind":"edge_bounds","min":[-1,1,0],"max":[1,1,0],"mode":"contained"}),
        1,
    );
    let cases = vec![
        (
            plane.clone(),
            vertices,
            json!({"kind":"shrink_fatten","distance":0.1,"normal_mode":"angle_weighted"}),
        ),
        (
            plane.clone(),
            edges.clone(),
            json!({"kind":"circularize_loop","center":[0,0,0],"normal":[0,0,1],"axis":[1,0,0],"radii":[2,2],"strength":1}),
        ),
        (
            plane.clone(),
            edges,
            json!({"kind":"space_loop","pins":pin,"strength":1}),
        ),
        (
            plane,
            top,
            json!({"kind":"spin_extrude","center":[0,0,0],"axis":[1,0,0],"angle_degrees":90,"axial_distance":0,"segments":4}),
        ),
    ];
    let mut old = checkpoint();
    old.capabilities = capabilities_before("mesh_shaping_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"mesh_shaping_v1".into())
    );
    for (base, target, operation) in cases {
        let name = operation["kind"].as_str().unwrap().to_owned();
        assert!(uses_mesh_shaping(&operation), "{name}");
        let program = json!({"version":1,"parameters":{},"steps":[{"name":"edit","action":{"kind":"edit","target":target,"operation":operation}}]});
        let mut d = Document::new(base).unwrap();
        d.apply_commands(
            "edit",
            vec![Command::DefineProgram {
                program: serde_json::from_value(program).unwrap(),
            }],
            &mut Reference,
        )
        .unwrap_or_else(|e| panic!("{name}: {e}"));
        for stage in 0..3 {
            if stage == 1 {
                d.undo().unwrap();
            }
            if stage == 2 {
                d.apply_commands(
                    "branch",
                    vec![Command::SetSelection {
                        name: "branch".into(),
                        selection: Selection::faces(d.mesh().faces.keys().copied()),
                    }],
                    &mut Reference,
                )
                .unwrap();
            }
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
            match stage {
                0 => {
                    assert!(uses_mesh_shaping(&state.content));
                    state.history.clear();
                    state.requests.clear();
                }
                1 => {
                    assert!(!uses_mesh_shaping(&state.content));
                    assert!(state.history.iter().any(uses_mesh_shaping));
                    state.requests.clear();
                }
                2 => {
                    assert!(!uses_mesh_shaping(&state.content));
                    assert!(!state.history.iter().any(uses_mesh_shaping));
                    assert!(state.requests.values().any(uses_mesh_shaping));
                }
                _ => unreachable!(),
            }
            state.capabilities = capabilities_before("mesh_shaping_v1");
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("mesh_shaping_v1"),
                "{name} ledger {stage}"
            );
        }
    }
    assert!(!uses_mesh_shaping(&json!({"kind":"edge_slide"})));
}

#[test]
fn edge_frame_capability_guards_current_history_and_abandoned_receipts() {
    use serde_json::json;
    let plane = mesh_model::evaluate_reference(
        &mesh_model::plan(
            &PolyMesh::default(),
            &Operation::Primitive(mesh_model::Primitive::Plane { size: [2.; 2] }),
        )
        .unwrap(),
    )
    .unwrap();
    let target = |kind, query, n| json!({"source":{"kind":"query","query":query},"entity_kind":kind,"min_count":n,"max_count":n});
    let vertices = target(
        "vertex",
        json!({"kind":"vertex_bounds","min":[-1,-1,0],"max":[1,1,0]}),
        4,
    );
    let edges = target(
        "edge",
        json!({"kind":"edge_bounds","min":[-1,-1,0],"max":[1,1,0],"mode":"contained"}),
        4,
    );
    let cube = mesh_model::evaluate_reference(
        &mesh_model::plan(
            &PolyMesh::default(),
            &Operation::Primitive(mesh_model::Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    let corner = target(
        "vertex",
        json!({"kind":"vertex_bounds","min":[-1,-1,-1],"max":[-1,-1,-1]}),
        1,
    );
    let faces = target(
        "face",
        json!({"kind":"normal","direction":[0,0,1],"min_dot":0.999}),
        1,
    );
    let cases = vec![
        (
            plane.clone(),
            edges,
            json!({"kind":"offset_edge_loop","distance":0.25,"miter_limit":4}),
        ),
        (
            plane.clone(),
            faces,
            json!({"kind":"wireframe","width":0.2,"thickness":0.1}),
        ),
        (
            cube,
            corner,
            json!({"kind":"rounded_bevel_vertices","width":0.3,"segments":4}),
        ),
        (
            plane,
            vertices,
            json!({"kind":"spherize","center":[0,0,0],"radii":[2,2,2],"strength":1}),
        ),
    ];
    let mut old = checkpoint();
    old.capabilities = capabilities_before("edge_frame_primitives_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"edge_frame_primitives_v1".into())
    );
    for (base, target, operation) in cases {
        let name = operation["kind"].as_str().unwrap().to_owned();
        assert!(uses_edge_frame_primitives(&operation), "{name}");
        let program = json!({"version":1,"parameters":{},"steps":[{"name":"edit","action":{"kind":"edit","target":target,"operation":operation}}]});
        let mut d = Document::new(base).unwrap();
        d.apply_commands(
            "edit",
            vec![Command::DefineProgram {
                program: serde_json::from_value(program).unwrap(),
            }],
            &mut Reference,
        )
        .unwrap_or_else(|e| panic!("{name}: {e}"));
        for stage in 0..3 {
            if stage == 1 {
                d.undo().unwrap();
            }
            if stage == 2 {
                d.apply_commands(
                    "branch",
                    vec![Command::SetSelection {
                        name: "branch".into(),
                        selection: Selection::faces(d.mesh().faces.keys().copied()),
                    }],
                    &mut Reference,
                )
                .unwrap();
            }
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
            match stage {
                0 => {
                    assert!(uses_edge_frame_primitives(&state.content));
                    state.history.clear();
                    state.requests.clear();
                }
                1 => {
                    assert!(!uses_edge_frame_primitives(&state.content));
                    assert!(state.history.iter().any(uses_edge_frame_primitives));
                    state.requests.clear();
                }
                2 => {
                    assert!(!uses_edge_frame_primitives(&state.content));
                    assert!(!state.history.iter().any(uses_edge_frame_primitives));
                    assert!(state.requests.values().any(uses_edge_frame_primitives));
                }
                _ => unreachable!(),
            }
            state.capabilities = capabilities_before("edge_frame_primitives_v1");
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("edge_frame_primitives_v1"),
                "{name} ledger {stage}"
            );
        }
    }
    assert!(!uses_edge_frame_primitives(&json!({"kind":"edge_slide"})));
}

fn loop_connection_fixtures() -> [(&'static str, &'static str); 4] {
    [
        (
            "offset_internal_edge_loop",
            include_str!("../../../../docs/examples/offset-internal-edge-loop.jsonl"),
        ),
        (
            "resample_boundary",
            include_str!("../../../../docs/examples/resample-boundary.jsonl"),
        ),
        (
            "curved_bridge",
            include_str!("../../../../docs/examples/curved-bridge.jsonl"),
        ),
        (
            "surface_wireframe",
            include_str!("../../../../docs/examples/surface-wireframe.jsonl"),
        ),
    ]
}

#[test]
fn loop_connection_capability_guards_current_history_and_abandoned_receipts() {
    use serde_json::json;
    let mut old = checkpoint();
    old.capabilities = capabilities_before("loop_connections_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"loop_connections_v1".into())
    );
    for (name, session) in loop_connection_fixtures() {
        let program = session
            .lines()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .find_map(|r| r["commands"][0].get("program").cloned())
            .unwrap();
        assert!(uses_loop_connections(&program));
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands(
            name,
            vec![Command::DefineProgram {
                program: serde_json::from_value(program).unwrap(),
            }],
            &mut Reference,
        )
        .unwrap_or_else(|e| panic!("{name}: {e}"));
        for stage in 0..3 {
            if stage == 1 {
                d.undo().unwrap();
            }
            if stage == 2 {
                d.apply_commands(
                    "branch",
                    vec![Command::SetSelection {
                        name: "branch".into(),
                        selection: Selection::faces(d.mesh().faces.keys().copied()),
                    }],
                    &mut Reference,
                )
                .unwrap();
            }
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
            match stage {
                0 => {
                    assert!(uses_loop_connections(&state.content));
                    state.history.clear();
                    state.requests.clear();
                }
                1 => {
                    assert!(!uses_loop_connections(&state.content));
                    assert!(state.history.iter().any(uses_loop_connections));
                    state.requests.clear();
                }
                _ => {
                    assert!(!uses_loop_connections(&state.content));
                    assert!(!state.history.iter().any(uses_loop_connections));
                    assert!(state.requests.values().any(uses_loop_connections));
                }
            }
            state.capabilities = capabilities_before("loop_connections_v1");
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("loop_connections_v1"),
                "{name} ledger{stage}"
            );
        }
    }
    assert!(!uses_loop_connections(&json!({"kind":"wireframe"})));
}

fn boundary_shape_fixtures() -> [(&'static str, &'static str); 4] {
    [
        (
            "extrude_along_curve",
            include_str!("../../../../docs/examples/attached-curve-extrude.jsonl"),
        ),
        (
            "offset_edge_chain",
            include_str!("../../../../docs/examples/offset-edge-chain.jsonl"),
        ),
        (
            "custom_profile_bevel",
            include_str!("../../../../docs/examples/custom-profile-bevel.jsonl"),
        ),
        (
            "guided_quad_fill",
            include_str!("../../../../docs/examples/guided-quad-fill.jsonl"),
        ),
    ]
}

#[test]
fn boundary_shape_capability_guards_current_history_and_abandoned_receipts() {
    use serde_json::json;
    let mut old = checkpoint();
    old.capabilities = capabilities_before("boundary_shape_primitives_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"boundary_shape_primitives_v1".into())
    );
    for (name, session) in boundary_shape_fixtures() {
        let program = session
            .lines()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .find_map(|r| r["commands"][0].get("program").cloned())
            .unwrap();
        assert!(uses_boundary_shapes(&program));
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands(
            name,
            vec![Command::DefineProgram {
                program: serde_json::from_value(program).unwrap(),
            }],
            &mut Reference,
        )
        .unwrap_or_else(|e| panic!("{name}: {e}"));
        for stage in 0..3 {
            if stage == 1 {
                d.undo().unwrap();
            }
            if stage == 2 {
                d.apply_commands(
                    "branch",
                    vec![Command::SetSelection {
                        name: "branch".into(),
                        selection: Selection::faces(d.mesh().faces.keys().copied()),
                    }],
                    &mut Reference,
                )
                .unwrap();
            }
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
            match stage {
                0 => {
                    assert!(uses_boundary_shapes(&state.content));
                    state.history.clear();
                    state.requests.clear();
                }
                1 => {
                    assert!(!uses_boundary_shapes(&state.content));
                    assert!(state.history.iter().any(uses_boundary_shapes));
                    state.requests.clear();
                }
                _ => {
                    assert!(!uses_boundary_shapes(&state.content));
                    assert!(!state.history.iter().any(uses_boundary_shapes));
                    assert!(state.requests.values().any(uses_boundary_shapes));
                }
            }
            state.capabilities = capabilities_before("boundary_shape_primitives_v1");
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("boundary_shape_primitives_v1"),
                "{name} ledger{stage}"
            );
        }
    }
    assert!(!uses_boundary_shapes(&json!({"kind":"wireframe"})));
}

fn elbow_modeling_fixtures() -> [(&'static str, &'static str); 4] {
    [
        (
            "attached_loft",
            include_str!("../../../../docs/examples/attached-loft.jsonl"),
        ),
        (
            "variable_shell",
            include_str!("../../../../docs/examples/variable-shell.jsonl"),
        ),
        (
            "angled_profile_bevel",
            include_str!("../../../../docs/examples/angled-profile-bevel.jsonl"),
        ),
        (
            "nonplanar_quad_fill",
            include_str!("../../../../docs/examples/nonplanar-quad-fill.jsonl"),
        ),
    ]
}

#[test]
fn elbow_modeling_capability_guards_current_history_and_abandoned_receipts() {
    use serde_json::json;
    let mut old = checkpoint();
    old.capabilities = capabilities_before("elbow_modeling_primitives_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"elbow_modeling_primitives_v1".into())
    );
    for (name, session) in elbow_modeling_fixtures() {
        let program = session
            .lines()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .find_map(|r| r["commands"][0].get("program").cloned())
            .unwrap();
        assert!(uses_elbow_modeling(&program));
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands(
            name,
            vec![Command::DefineProgram {
                program: serde_json::from_value(program).unwrap(),
            }],
            &mut Reference,
        )
        .unwrap_or_else(|e| panic!("{name}: {e}"));
        for stage in 0..3 {
            if stage == 1 {
                d.undo().unwrap();
            }
            if stage == 2 {
                d.apply_commands(
                    "branch",
                    vec![Command::SetSelection {
                        name: "branch".into(),
                        selection: Selection::faces(d.mesh().faces.keys().copied()),
                    }],
                    &mut Reference,
                )
                .unwrap();
            }
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
            match stage {
                0 => {
                    assert!(uses_elbow_modeling(&state.content));
                    state.history.clear();
                    state.requests.clear();
                }
                1 => {
                    assert!(!uses_elbow_modeling(&state.content));
                    assert!(state.history.iter().any(uses_elbow_modeling));
                    state.requests.clear();
                }
                _ => {
                    assert!(!uses_elbow_modeling(&state.content));
                    assert!(!state.history.iter().any(uses_elbow_modeling));
                    assert!(state.requests.values().any(uses_elbow_modeling));
                }
            }
            state.capabilities = capabilities_before("elbow_modeling_primitives_v1");
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("elbow_modeling_primitives_v1"),
                "{name} ledger{stage}"
            );
        }
    }
    assert!(!uses_elbow_modeling(&json!({"kind":"wireframe"})));
}

fn shoulder_modeling_fixtures() -> [(&'static str, &'static str); 5] {
    [
        (
            "variable_profile_bevel",
            include_str!("../../../../docs/examples/variable-profile-bevel.jsonl"),
        ),
        (
            "surface_matched_bridge",
            include_str!("../../../../docs/examples/surface-matched-bridge.jsonl"),
        ),
        (
            "surface_matched_fill",
            include_str!("../../../../docs/examples/surface-matched-fill.jsonl"),
        ),
        (
            "quad_shell",
            include_str!("../../../../docs/examples/quad-shell.jsonl"),
        ),
        (
            "branch_surface",
            include_str!("../../../../docs/examples/branch-surface.jsonl"),
        ),
    ]
}

#[test]
fn shoulder_modeling_capability_guards_current_history_and_abandoned_receipts() {
    use serde_json::json;
    let mut old = checkpoint();
    old.capabilities = capabilities_before("shoulder_modeling_primitives_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"shoulder_modeling_primitives_v1".into())
    );
    for (name, session) in shoulder_modeling_fixtures() {
        let program = session
            .lines()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .find_map(|r| r["commands"][0].get("program").cloned())
            .unwrap();
        assert!(uses_shoulder_modeling(&program));
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands(
            name,
            vec![Command::DefineProgram {
                program: serde_json::from_value(program).unwrap(),
            }],
            &mut Reference,
        )
        .unwrap_or_else(|e| panic!("{name}: {e}"));
        for stage in 0..3 {
            if stage == 1 {
                d.undo().unwrap();
            }
            if stage == 2 {
                d.apply_commands(
                    "branch",
                    vec![Command::SetSelection {
                        name: "branch".into(),
                        selection: Selection::faces(d.mesh().faces.keys().copied()),
                    }],
                    &mut Reference,
                )
                .unwrap();
            }
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
            match stage {
                0 => {
                    assert!(uses_shoulder_modeling(&state.content));
                    state.history.clear();
                    state.requests.clear();
                }
                1 => {
                    assert!(!uses_shoulder_modeling(&state.content));
                    assert!(state.history.iter().any(uses_shoulder_modeling));
                    state.requests.clear();
                }
                _ => {
                    assert!(!uses_shoulder_modeling(&state.content));
                    assert!(!state.history.iter().any(uses_shoulder_modeling));
                    assert!(state.requests.values().any(uses_shoulder_modeling));
                }
            }
            state.capabilities = capabilities_before("shoulder_modeling_primitives_v1");
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("shoulder_modeling_primitives_v1"),
                "{name} ledger{stage}"
            );
        }
    }
    assert!(!uses_shoulder_modeling(&json!({"kind":"wireframe"})));
}

fn wrist_topology_fixtures() -> [(&'static str, &'static str); 4] {
    [
        (
            "tapered_profile_bevel",
            include_str!("../../../../docs/examples/tapered-profile-bevel.jsonl"),
        ),
        (
            "quad_transition_bridge",
            include_str!("../../../../docs/examples/quad-transition-bridge.jsonl"),
        ),
        (
            "quad_resample_boundary",
            include_str!("../../../../docs/examples/quad-resample-boundary.jsonl"),
        ),
        (
            "offset_surface_edge_loop",
            include_str!("../../../../docs/examples/surface-support-loop.jsonl"),
        ),
    ]
}

#[test]
fn wrist_topology_capability_guards_current_history_and_abandoned_receipts() {
    use serde_json::json;
    let mut old = checkpoint();
    old.capabilities = capabilities_before("wrist_topology_primitives_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"wrist_topology_primitives_v1".into())
    );
    for (name, session) in wrist_topology_fixtures() {
        let program = session
            .lines()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .find_map(|r| r["commands"][0].get("program").cloned())
            .unwrap();
        assert!(uses_wrist_topology(&program));
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands(
            name,
            vec![Command::DefineProgram {
                program: serde_json::from_value(program).unwrap(),
            }],
            &mut Reference,
        )
        .unwrap_or_else(|e| panic!("{name}: {e}"));
        for stage in 0..3 {
            if stage == 1 {
                d.undo().unwrap();
            }
            if stage == 2 {
                d.apply_commands(
                    "branch",
                    vec![Command::SetSelection {
                        name: "branch".into(),
                        selection: Selection::faces(d.mesh().faces.keys().copied()),
                    }],
                    &mut Reference,
                )
                .unwrap();
            }
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
            match stage {
                0 => {
                    assert!(uses_wrist_topology(&state.content));
                    state.history.clear();
                    state.requests.clear();
                }
                1 => {
                    assert!(!uses_wrist_topology(&state.content));
                    assert!(state.history.iter().any(uses_wrist_topology));
                    state.requests.clear();
                }
                _ => {
                    assert!(!uses_wrist_topology(&state.content));
                    assert!(!state.history.iter().any(uses_wrist_topology));
                    assert!(state.requests.values().any(uses_wrist_topology));
                }
            }
            state.capabilities = capabilities_before("wrist_topology_primitives_v1");
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("wrist_topology_primitives_v1"),
                "{name} ledger{stage}"
            );
        }
    }
    assert!(!uses_wrist_topology(&json!({"kind":"wireframe"})));
}

#[test]
fn character_capability_guards_current_history_and_abandoned_receipts() {
    let mut old = checkpoint();
    old.capabilities = capabilities_before("character_modeling_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"character_modeling_v1".into())
    );
    for name in [
        "character_shape",
        "quad_rotate_edge",
        "retopo_draw_quad",
        "retopo_extrude_quad",
        "retopo_relax",
    ] {
        let example = crate::schema::contracts()[name]["example"].clone();
        let operation: mesh_model::Operation = serde_json::from_value(example).unwrap();
        assert!(uses_character_modeling(&operation));
    }
    let program = include_str!("../../../../docs/examples/character-shaping.jsonl")
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .find_map(|r| r["commands"][0].get("program").cloned())
        .unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "character",
        vec![Command::DefineProgram {
            program: serde_json::from_value(program).unwrap(),
        }],
        &mut Reference,
    )
    .unwrap();
    for stage in 0..3 {
        if stage == 1 {
            d.undo().unwrap();
        }
        if stage == 2 {
            d.apply_commands(
                "branch",
                vec![Command::SetSelection {
                    name: "branch".into(),
                    selection: Selection::faces(d.mesh().faces.keys().copied()),
                }],
                &mut Reference,
            )
            .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        match stage {
            0 => {
                assert!(uses_character_modeling(&state.content));
                state.history.clear();
                state.requests.clear();
            }
            1 => {
                assert!(!uses_character_modeling(&state.content));
                assert!(state.history.iter().any(uses_character_modeling));
                state.requests.clear();
            }
            _ => {
                assert!(!uses_character_modeling(&state.content));
                assert!(!state.history.iter().any(uses_character_modeling));
                assert!(state.requests.values().any(uses_character_modeling));
            }
        }
        state.capabilities = capabilities_before("character_modeling_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("character_modeling_v1")
        );
    }
    assert!(!uses_character_modeling(
        &serde_json::json!({"kind":"spherize"})
    ));
}

#[test]
fn organic_character_capability_guards_current_history_and_abandoned_receipts() {
    let mut old = checkpoint();
    old.capabilities = capabilities_before("organic_character_tools_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"organic_character_tools_v1".into())
    );
    for name in [
        "retopo_strip",
        "retopo_bridge",
        "retopo_patch",
        "remesh_triangles",
    ] {
        let example = crate::schema::contracts()[name]["example"].clone();
        let operation: mesh_model::Operation = serde_json::from_value(example).unwrap();
        assert!(uses_organic_character_tools(&operation));
    }
    let program = include_str!("../../../../docs/examples/organic-character.jsonl")
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .find_map(|r| r["commands"][0].get("program").cloned())
        .unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "character",
        vec![Command::DefineProgram {
            program: serde_json::from_value(program).unwrap(),
        }],
        &mut Reference,
    )
    .unwrap();
    for stage in 0..3 {
        if stage == 1 {
            d.undo().unwrap();
        }
        if stage == 2 {
            d.apply_commands(
                "branch",
                vec![Command::SetSelection {
                    name: "branch".into(),
                    selection: Selection::faces(d.mesh().faces.keys().copied()),
                }],
                &mut Reference,
            )
            .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        match stage {
            0 => {
                assert!(uses_organic_character_tools(&state.content));
                state.history.clear();
                state.requests.clear();
            }
            1 => {
                assert!(!uses_organic_character_tools(&state.content));
                assert!(state.history.iter().any(uses_organic_character_tools));
                state.requests.clear();
            }
            _ => {
                assert!(!uses_organic_character_tools(&state.content));
                assert!(!state.history.iter().any(uses_organic_character_tools));
                assert!(state.requests.values().any(uses_organic_character_tools));
            }
        }
        state.capabilities = capabilities_before("organic_character_tools_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("organic_character_tools_v1")
        );
    }
    assert!(!uses_organic_character_tools(
        &serde_json::json!({"kind":"spherize"})
    ));
}

#[test]
fn anatomy_modeling_capability_guards_current_history_and_abandoned_receipts() {
    let mut old = checkpoint();
    old.capabilities = capabilities_before("anatomy_modeling_tools_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"anatomy_modeling_tools_v1".into())
    );
    for name in [
        "surface_trace",
        "curve_sculpt",
        "arap_deform",
        "quad_junction",
    ] {
        let example = crate::schema::contracts()[name]["example"].clone();
        let operation: mesh_model::Operation = serde_json::from_value(example).unwrap();
        assert!(uses_anatomy_modeling_tools(&operation));
    }
    let program = include_str!("../../../../docs/examples/anatomy-modeling.jsonl")
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .find_map(|r| r["commands"][0].get("program").cloned())
        .unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "character",
        vec![Command::DefineProgram {
            program: serde_json::from_value(program).unwrap(),
        }],
        &mut Reference,
    )
    .unwrap();
    for stage in 0..3 {
        if stage == 1 {
            d.undo().unwrap();
        }
        if stage == 2 {
            d.apply_commands(
                "branch",
                vec![Command::SetSelection {
                    name: "branch".into(),
                    selection: Selection::faces(d.mesh().faces.keys().copied()),
                }],
                &mut Reference,
            )
            .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        match stage {
            0 => {
                assert!(uses_anatomy_modeling_tools(&state.content));
                state.history.clear();
                state.requests.clear();
            }
            1 => {
                assert!(!uses_anatomy_modeling_tools(&state.content));
                assert!(state.history.iter().any(uses_anatomy_modeling_tools));
                state.requests.clear();
            }
            _ => {
                assert!(!uses_anatomy_modeling_tools(&state.content));
                assert!(!state.history.iter().any(uses_anatomy_modeling_tools));
                assert!(state.requests.values().any(uses_anatomy_modeling_tools));
            }
        }
        state.capabilities = capabilities_before("anatomy_modeling_tools_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("anatomy_modeling_tools_v1")
        );
    }
    assert!(!uses_anatomy_modeling_tools(
        &serde_json::json!({"kind":"spherize"})
    ));
}

#[test]
fn facial_modeling_capability_guards_current_history_and_abandoned_receipts() {
    let mut old = checkpoint();
    old.capabilities = capabilities_before("facial_modeling_tools_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"facial_modeling_tools_v1".into())
    );
    for name in [
        "surface_offset_band",
        "irregular_quad_fill",
        "remesh_density",
        "volume_arap",
    ] {
        let example = crate::schema::contracts()[name]["example"].clone();
        let operation: mesh_model::Operation = serde_json::from_value(example).unwrap();
        assert!(uses_facial_modeling_tools(&operation));
    }
    let program = include_str!("../../../../docs/examples/facial-modeling.jsonl")
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .find_map(|r| r["commands"][0].get("program").cloned())
        .unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "character",
        vec![Command::DefineProgram {
            program: serde_json::from_value(program).unwrap(),
        }],
        &mut Reference,
    )
    .unwrap();
    for stage in 0..3 {
        if stage == 1 {
            d.undo().unwrap();
        }
        if stage == 2 {
            d.apply_commands(
                "branch",
                vec![Command::SetSelection {
                    name: "branch".into(),
                    selection: Selection::faces(d.mesh().faces.keys().copied()),
                }],
                &mut Reference,
            )
            .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        match stage {
            0 => {
                assert!(uses_facial_modeling_tools(&state.content));
                state.history.clear();
                state.requests.clear();
            }
            1 => {
                assert!(!uses_facial_modeling_tools(&state.content));
                assert!(state.history.iter().any(uses_facial_modeling_tools));
                state.requests.clear();
            }
            _ => {
                assert!(!uses_facial_modeling_tools(&state.content));
                assert!(!state.history.iter().any(uses_facial_modeling_tools));
                assert!(state.requests.values().any(uses_facial_modeling_tools));
            }
        }
        state.capabilities = capabilities_before("facial_modeling_tools_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("facial_modeling_tools_v1")
        );
    }
    assert!(!uses_facial_modeling_tools(
        &serde_json::json!({"kind":"spherize"})
    ));
}

#[test]
fn subdivision_topology_capability_guards_current_history_and_abandoned_receipts() {
    let mut old = checkpoint();
    old.capabilities = capabilities_before("subdivision_topology_tools_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"subdivision_topology_tools_v1".into())
    );
    for name in ["quad_patch_replace", "quad_inset_band", "quad_strip_remove"] {
        let example = crate::schema::contracts()[name]["example"].clone();
        let operation: mesh_model::Operation = serde_json::from_value(example).unwrap();
        assert!(uses_subdivision_topology_tools(&operation));
    }
    let program = include_str!("../../../../docs/examples/subdivision-topology.jsonl")
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .find_map(|r| r["commands"][0].get("program").cloned())
        .unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "character",
        vec![Command::DefineProgram {
            program: serde_json::from_value(program).unwrap(),
        }],
        &mut Reference,
    )
    .unwrap();
    for stage in 0..3 {
        if stage == 1 {
            d.undo().unwrap();
        }
        if stage == 2 {
            d.apply_commands(
                "branch",
                vec![Command::SetSelection {
                    name: "branch".into(),
                    selection: Selection::faces(d.mesh().faces.keys().copied()),
                }],
                &mut Reference,
            )
            .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        match stage {
            0 => {
                assert!(uses_subdivision_topology_tools(&state.content));
                state.history.clear();
                state.requests.clear();
            }
            1 => {
                assert!(!uses_subdivision_topology_tools(&state.content));
                assert!(state.history.iter().any(uses_subdivision_topology_tools));
                state.requests.clear();
            }
            _ => {
                assert!(!uses_subdivision_topology_tools(&state.content));
                assert!(!state.history.iter().any(uses_subdivision_topology_tools));
                assert!(state.requests.values().any(uses_subdivision_topology_tools));
            }
        }
        state.capabilities = capabilities_before("subdivision_topology_tools_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("subdivision_topology_tools_v1")
        );
    }
    assert!(!uses_subdivision_topology_tools(
        &serde_json::json!({"kind":"spherize"})
    ));
}

#[test]
fn quad_region_inset_capability_guards_current_history_and_abandoned_receipts() {
    let mut old = checkpoint();
    old.capabilities = capabilities_before("quad_region_inset_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"quad_region_inset_v1".into())
    );
    {
        let name = "quad_region_inset";
        let example = crate::schema::contracts()[name]["example"].clone();
        let operation: mesh_model::Operation = serde_json::from_value(example).unwrap();
        assert!(uses_quad_region_inset(&operation));
    }
    let program = include_str!("../../../../docs/examples/quad-region-inset.jsonl")
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .find_map(|r| r["commands"][0].get("program").cloned())
        .unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "character",
        vec![Command::DefineProgram {
            program: serde_json::from_value(program).unwrap(),
        }],
        &mut Reference,
    )
    .unwrap();
    for stage in 0..3 {
        if stage == 1 {
            d.undo().unwrap();
        }
        if stage == 2 {
            d.apply_commands(
                "branch",
                vec![Command::SetSelection {
                    name: "branch".into(),
                    selection: Selection::faces(d.mesh().faces.keys().copied()),
                }],
                &mut Reference,
            )
            .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        match stage {
            0 => {
                assert!(uses_quad_region_inset(&state.content));
                state.history.clear();
                state.requests.clear();
            }
            1 => {
                assert!(!uses_quad_region_inset(&state.content));
                assert!(state.history.iter().any(uses_quad_region_inset));
                state.requests.clear();
            }
            _ => {
                assert!(!uses_quad_region_inset(&state.content));
                assert!(!state.history.iter().any(uses_quad_region_inset));
                assert!(state.requests.values().any(uses_quad_region_inset));
            }
        }
        state.capabilities = capabilities_before("quad_region_inset_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("quad_region_inset_v1")
        );
    }
    assert!(!uses_quad_region_inset(
        &serde_json::json!({"kind":"spherize"})
    ));
}

#[test]
fn curved_region_extrusion_capability_guards_current_history_and_abandoned_receipts() {
    let mut old = checkpoint();
    old.capabilities = capabilities_before("curved_region_extrusion_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"curved_region_extrusion_v1".into())
    );
    {
        let name = "extrude_curved_region";
        let example = crate::schema::contracts()[name]["example"].clone();
        let operation: mesh_model::Operation = serde_json::from_value(example).unwrap();
        assert!(uses_curved_region_extrusion(&operation));
    }
    let program = include_str!("../../../../docs/examples/curved-region-extrude.jsonl")
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .find_map(|r| r["commands"][0].get("program").cloned())
        .unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "character",
        vec![Command::DefineProgram {
            program: serde_json::from_value(program).unwrap(),
        }],
        &mut Reference,
    )
    .unwrap();
    for stage in 0..3 {
        if stage == 1 {
            d.undo().unwrap();
        }
        if stage == 2 {
            d.apply_commands(
                "branch",
                vec![Command::SetSelection {
                    name: "branch".into(),
                    selection: Selection::faces(d.mesh().faces.keys().copied()),
                }],
                &mut Reference,
            )
            .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        match stage {
            0 => {
                assert!(uses_curved_region_extrusion(&state.content));
                state.history.clear();
                state.requests.clear();
            }
            1 => {
                assert!(!uses_curved_region_extrusion(&state.content));
                assert!(state.history.iter().any(uses_curved_region_extrusion));
                state.requests.clear();
            }
            _ => {
                assert!(!uses_curved_region_extrusion(&state.content));
                assert!(!state.history.iter().any(uses_curved_region_extrusion));
                assert!(state.requests.values().any(uses_curved_region_extrusion));
            }
        }
        state.capabilities = capabilities_before("curved_region_extrusion_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("curved_region_extrusion_v1")
        );
    }
    assert!(!uses_curved_region_extrusion(
        &serde_json::json!({"kind":"spherize"})
    ));
}

#[test]
fn fit_loop_curve_capability_guard_covers_retained_program_requests() {
    let request: serde_json::Value = serde_json::from_str(
        include_str!("../../../../docs/examples/fit-loop-curve.jsonl")
            .lines()
            .nth(1)
            .unwrap(),
    )
    .unwrap();
    let program: program::Program =
        serde_json::from_value(request["commands"][0]["program"].clone()).unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "fit",
        vec![Command::DefineProgram { program }],
        &mut Reference,
    )
    .unwrap();
    d.undo().unwrap();
    let mut state: FileEnvelope = serde_json::from_str(&d.to_json().unwrap()).unwrap();
    state.payload.capabilities = capabilities_before("fit_loop_curve_v1");
    assert!(
        Document::from_json(&with_valid_checksum(state.payload))
            .err()
            .unwrap()
            .to_string()
            .contains("fit_loop_curve_v1")
    );
    let mut old = checkpoint();
    old.capabilities = capabilities_before("fit_loop_curve_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"fit_loop_curve_v1".into())
    );
}

#[test]
fn extrude_normal_region_capability_guards_current_history_and_abandoned_receipts() {
    let mut old = checkpoint();
    old.capabilities = capabilities_before("extrude_normal_region_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"extrude_normal_region_v1".into())
    );
    {
        let name = "extrude_normal_region";
        let example = crate::schema::contracts()[name]["example"].clone();
        let operation: mesh_model::Operation = serde_json::from_value(example).unwrap();
        assert!(uses_extrude_normal_region(&operation));
    }
    let program = include_str!("../../../../docs/examples/extrude-normal-region.jsonl")
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .find_map(|r| r["commands"][0].get("program").cloned())
        .unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "character",
        vec![Command::DefineProgram {
            program: serde_json::from_value(program).unwrap(),
        }],
        &mut Reference,
    )
    .unwrap();
    for stage in 0..3 {
        if stage == 1 {
            d.undo().unwrap();
        }
        if stage == 2 {
            d.apply_commands(
                "branch",
                vec![Command::SetSelection {
                    name: "branch".into(),
                    selection: Selection::faces(d.mesh().faces.keys().copied()),
                }],
                &mut Reference,
            )
            .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        match stage {
            0 => {
                assert!(uses_extrude_normal_region(&state.content));
                state.history.clear();
                state.requests.clear();
            }
            1 => {
                assert!(!uses_extrude_normal_region(&state.content));
                assert!(state.history.iter().any(uses_extrude_normal_region));
                state.requests.clear();
            }
            _ => {
                assert!(!uses_extrude_normal_region(&state.content));
                assert!(!state.history.iter().any(uses_extrude_normal_region));
                assert!(state.requests.values().any(uses_extrude_normal_region));
            }
        }
        state.capabilities = capabilities_before("extrude_normal_region_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("extrude_normal_region_v1")
        );
    }
    assert!(!uses_extrude_normal_region(
        &serde_json::json!({"kind":"spherize"})
    ));
}

#[test]
fn inset_curved_region_capability_guards_current_history_and_abandoned_receipts() {
    let mut old = checkpoint();
    old.capabilities = capabilities_before("inset_curved_region_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"inset_curved_region_v1".into())
    );
    {
        let name = "inset_curved_region";
        let example = crate::schema::contracts()[name]["example"].clone();
        let operation: mesh_model::Operation = serde_json::from_value(example).unwrap();
        assert!(uses_inset_curved_region(&operation));
    }
    let program = include_str!("../../../../docs/examples/inset-curved-region.jsonl")
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .find_map(|r| r["commands"][0].get("program").cloned())
        .unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "character",
        vec![Command::DefineProgram {
            program: serde_json::from_value(program).unwrap(),
        }],
        &mut Reference,
    )
    .unwrap();
    for stage in 0..3 {
        if stage == 1 {
            d.undo().unwrap();
        }
        if stage == 2 {
            d.apply_commands(
                "branch",
                vec![Command::SetSelection {
                    name: "branch".into(),
                    selection: Selection::faces(d.mesh().faces.keys().copied()),
                }],
                &mut Reference,
            )
            .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        match stage {
            0 => {
                assert!(uses_inset_curved_region(&state.content));
                state.history.clear();
                state.requests.clear();
            }
            1 => {
                assert!(!uses_inset_curved_region(&state.content));
                assert!(state.history.iter().any(uses_inset_curved_region));
                state.requests.clear();
            }
            _ => {
                assert!(!uses_inset_curved_region(&state.content));
                assert!(!state.history.iter().any(uses_inset_curved_region));
                assert!(state.requests.values().any(uses_inset_curved_region));
            }
        }
        state.capabilities = capabilities_before("inset_curved_region_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("inset_curved_region_v1")
        );
    }
    assert!(!uses_inset_curved_region(
        &serde_json::json!({"kind":"spherize"})
    ));
}

#[test]
fn fit_patch_boundary_capability_guard_covers_current_history_redo_and_retained_receipts() {
    let request: serde_json::Value = serde_json::from_str(
        include_str!("../../../../docs/examples/fit-patch-boundary.jsonl")
            .lines()
            .nth(1)
            .unwrap(),
    )
    .unwrap();
    let program: program::Program =
        serde_json::from_value(request["commands"][0]["program"].clone()).unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "patch",
        vec![Command::DefineProgram { program }],
        &mut Reference,
    )
    .unwrap();
    for stage in 0..3 {
        let state: FileEnvelope = serde_json::from_str(&d.to_json().unwrap()).unwrap();
        let mut payload = state.payload;
        match stage {
            0 => {
                assert!(uses_fit_patch_boundary(&payload.content));
                payload.history.clear();
                payload.requests.clear();
            }
            1 => {
                assert!(!uses_fit_patch_boundary(&payload.content));
                assert!(payload.history.iter().any(uses_fit_patch_boundary));
                payload.requests.clear();
            }
            _ => {
                assert!(!uses_fit_patch_boundary(&payload.content));
                assert!(!payload.history.iter().any(uses_fit_patch_boundary));
                assert!(payload.requests.values().any(uses_fit_patch_boundary));
            }
        }
        payload.capabilities = capabilities_before("fit_patch_boundary_v1");
        assert!(
            Document::from_json(&with_valid_checksum(payload))
                .err()
                .unwrap()
                .to_string()
                .contains("fit_patch_boundary_v1"),
            "stage {stage}"
        );
        if stage == 0 {
            d.undo().unwrap();
        } else if stage == 1 {
            d.apply_commands(
                "replace-redo",
                vec![Command::Operation {
                    operation: Operation::Primitive(mesh_model::Primitive::Plane {
                        size: [2., 2.],
                    }),
                    output_prefix: None,
                }],
                &mut Reference,
            )
            .unwrap();
        }
    }
    let mut old = checkpoint();
    old.capabilities = capabilities_before("fit_patch_boundary_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"fit_patch_boundary_v1".into())
    );
    assert!(!uses_fit_patch_boundary(
        &serde_json::json!({"kind":"fit_loop_curve"})
    ));
}

#[test]
fn solved_quad_junction_capability_guard_covers_current_history_redo_and_retained_receipts() {
    let request: serde_json::Value = serde_json::from_str(
        include_str!("../../../../docs/examples/solved-quad-junction.jsonl")
            .lines()
            .nth(1)
            .unwrap(),
    )
    .unwrap();
    let program: program::Program =
        serde_json::from_value(request["commands"][0]["program"].clone()).unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "patch",
        vec![Command::DefineProgram { program }],
        &mut Reference,
    )
    .unwrap();
    for stage in 0..3 {
        let state: FileEnvelope = serde_json::from_str(&d.to_json().unwrap()).unwrap();
        let mut payload = state.payload;
        match stage {
            0 => {
                assert!(uses_solved_quad_junction(&payload.content));
                payload.history.clear();
                payload.requests.clear();
            }
            1 => {
                assert!(!uses_solved_quad_junction(&payload.content));
                assert!(payload.history.iter().any(uses_solved_quad_junction));
                payload.requests.clear();
            }
            _ => {
                assert!(!uses_solved_quad_junction(&payload.content));
                assert!(!payload.history.iter().any(uses_solved_quad_junction));
                assert!(payload.requests.values().any(uses_solved_quad_junction));
            }
        }
        payload.capabilities = capabilities_before("solved_quad_junction_v1");
        assert!(
            Document::from_json(&with_valid_checksum(payload))
                .err()
                .unwrap()
                .to_string()
                .contains("solved_quad_junction_v1"),
            "stage {stage}"
        );
        if stage == 0 {
            d.undo().unwrap();
        } else if stage == 1 {
            d.apply_commands(
                "replace-redo",
                vec![Command::Operation {
                    operation: Operation::Primitive(mesh_model::Primitive::Plane {
                        size: [2., 2.],
                    }),
                    output_prefix: None,
                }],
                &mut Reference,
            )
            .unwrap();
        }
    }
    let mut old = checkpoint();
    old.capabilities = capabilities_before("solved_quad_junction_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"solved_quad_junction_v1".into())
    );
    assert!(!uses_solved_quad_junction(
        &serde_json::json!({"kind":"fit_loop_curve"})
    ));
}

#[test]
fn fit_edge_chain_capability_guard_covers_current_history_redo_and_retained_receipts() {
    let request: serde_json::Value = serde_json::from_str(
        include_str!("../../../../docs/examples/fit-edge-chain.jsonl")
            .lines()
            .nth(1)
            .unwrap(),
    )
    .unwrap();
    let program: program::Program =
        serde_json::from_value(request["commands"][0]["program"].clone()).unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "patch",
        vec![Command::DefineProgram { program }],
        &mut Reference,
    )
    .unwrap();
    for stage in 0..3 {
        let state: FileEnvelope = serde_json::from_str(&d.to_json().unwrap()).unwrap();
        let mut payload = state.payload;
        match stage {
            0 => {
                assert!(uses_fit_edge_chain(&payload.content));
                payload.history.clear();
                payload.requests.clear();
            }
            1 => {
                assert!(!uses_fit_edge_chain(&payload.content));
                assert!(payload.history.iter().any(uses_fit_edge_chain));
                payload.requests.clear();
            }
            _ => {
                assert!(!uses_fit_edge_chain(&payload.content));
                assert!(!payload.history.iter().any(uses_fit_edge_chain));
                assert!(payload.requests.values().any(uses_fit_edge_chain));
            }
        }
        payload.capabilities = capabilities_before("fit_edge_chain_v1");
        assert!(
            Document::from_json(&with_valid_checksum(payload))
                .err()
                .unwrap()
                .to_string()
                .contains("fit_edge_chain_v1"),
            "stage {stage}"
        );
        if stage == 0 {
            d.undo().unwrap();
        } else if stage == 1 {
            d.apply_commands(
                "replace-redo",
                vec![Command::Operation {
                    operation: Operation::Primitive(mesh_model::Primitive::Plane {
                        size: [2., 2.],
                    }),
                    output_prefix: None,
                }],
                &mut Reference,
            )
            .unwrap();
        }
    }
    let mut old = checkpoint();
    old.capabilities = capabilities_before("fit_edge_chain_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"fit_edge_chain_v1".into())
    );
    assert!(!uses_fit_edge_chain(
        &serde_json::json!({"kind":"fit_loop_curve"})
    ));
}

#[test]
fn partial_quad_strip_capability_guards_current_history_and_abandoned_receipts() {
    let mut old = checkpoint();
    old.capabilities = capabilities_before("partial_quad_strip_remove_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"partial_quad_strip_remove_v1".into())
    );
    {
        let name = "partial_quad_strip_remove";
        let example = crate::schema::contracts()[name]["example"].clone();
        let operation: mesh_model::Operation = serde_json::from_value(example).unwrap();
        assert!(uses_partial_quad_strip_remove(&operation));
    }
    let params: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../docs/examples/partial-strip-params.json"
    ))
    .unwrap();
    let program = serde_json::json!({"version":1,"parameters":{},"steps":[{"name":"row","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.99}},"entity_kind":"face","min_count":20,"max_count":20},"operation":{"kind":"partial_quad_strip_remove","params":params}}}]});
    let mesh = mesh_model::obj::import_obj(
        include_str!("../../../../docs/examples/partial-strip-source.obj"),
        &mesh_model::obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh;
    let mut d = Document::new(mesh).unwrap();
    d.apply_commands(
        "character",
        vec![Command::DefineProgram {
            program: serde_json::from_value(program).unwrap(),
        }],
        &mut Reference,
    )
    .unwrap();
    for stage in 0..3 {
        if stage == 1 {
            d.undo().unwrap();
        }
        if stage == 2 {
            d.apply_commands(
                "branch",
                vec![Command::SetSelection {
                    name: "branch".into(),
                    selection: Selection::faces(d.mesh().faces.keys().copied()),
                }],
                &mut Reference,
            )
            .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        match stage {
            0 => {
                assert!(uses_partial_quad_strip_remove(&state.content));
                state.history.clear();
                state.requests.clear();
            }
            1 => {
                assert!(!uses_partial_quad_strip_remove(&state.content));
                assert!(state.history.iter().any(uses_partial_quad_strip_remove));
                state.requests.clear();
            }
            _ => {
                assert!(!uses_partial_quad_strip_remove(&state.content));
                assert!(!state.history.iter().any(uses_partial_quad_strip_remove));
                assert!(state.requests.values().any(uses_partial_quad_strip_remove));
            }
        }
        state.capabilities = capabilities_before("partial_quad_strip_remove_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("partial_quad_strip_remove_v1")
        );
    }
    assert!(!uses_partial_quad_strip_remove(
        &serde_json::json!({"kind":"spherize"})
    ));
}

#[test]
fn solved_partial_quad_strip_capability_guards_current_history_and_abandoned_receipts() {
    let mut old = checkpoint();
    old.capabilities = capabilities_before("solved_partial_quad_strip_remove_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"solved_partial_quad_strip_remove_v1".into())
    );
    {
        let name = "solved_partial_quad_strip_remove";
        let example = crate::schema::contracts()[name]["example"].clone();
        let operation: mesh_model::Operation = serde_json::from_value(example).unwrap();
        assert!(uses_solved_partial_quad_strip_remove(&operation));
    }
    let params: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../docs/examples/partial-strip-solved-params.json"
    ))
    .unwrap();
    let program = serde_json::json!({"version":1,"parameters":{},"steps":[{"name":"row","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.99}},"entity_kind":"face","min_count":20,"max_count":20},"operation":{"kind":"solved_partial_quad_strip_remove","params":params}}}]});
    let mesh = mesh_model::obj::import_obj(
        include_str!("../../../../docs/examples/partial-strip-source.obj"),
        &mesh_model::obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh;
    let mut d = Document::new(mesh).unwrap();
    d.apply_commands(
        "character",
        vec![Command::DefineProgram {
            program: serde_json::from_value(program).unwrap(),
        }],
        &mut Reference,
    )
    .unwrap();
    for stage in 0..3 {
        if stage == 1 {
            d.undo().unwrap();
        }
        if stage == 2 {
            d.apply_commands(
                "branch",
                vec![Command::SetSelection {
                    name: "branch".into(),
                    selection: Selection::faces(d.mesh().faces.keys().copied()),
                }],
                &mut Reference,
            )
            .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        match stage {
            0 => {
                assert!(uses_solved_partial_quad_strip_remove(&state.content));
                state.history.clear();
                state.requests.clear();
            }
            1 => {
                assert!(!uses_solved_partial_quad_strip_remove(&state.content));
                assert!(
                    state
                        .history
                        .iter()
                        .any(uses_solved_partial_quad_strip_remove)
                );
                state.requests.clear();
            }
            _ => {
                assert!(!uses_solved_partial_quad_strip_remove(&state.content));
                assert!(
                    !state
                        .history
                        .iter()
                        .any(uses_solved_partial_quad_strip_remove)
                );
                assert!(
                    state
                        .requests
                        .values()
                        .any(uses_solved_partial_quad_strip_remove)
                );
            }
        }
        state.capabilities = capabilities_before("solved_partial_quad_strip_remove_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("solved_partial_quad_strip_remove_v1")
        );
    }
    assert!(!uses_solved_partial_quad_strip_remove(
        &serde_json::json!({"kind":"spherize"})
    ));
}

#[test]
fn quad_pole_relocation_capability_and_wire_forms() {
    let mut old = checkpoint();
    old.capabilities = capabilities_before("quad_pole_relocate_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"quad_pole_relocate_v1".into())
    );
    let operation: mesh_model::Operation =
        serde_json::from_value(crate::schema::contracts()["quad_pole_relocate"]["example"].clone())
            .unwrap();
    assert!(uses_quad_pole_relocate(&operation));
    let selection: SelectionOperation = serde_json::from_value(
        serde_json::json!({"kind":"quad_pole_relocate","rotation":1,"max_distance":0.01}),
    )
    .unwrap();
    assert!(uses_quad_pole_relocate(&selection));
    let edit: crate::program::Edit = serde_json::from_value(serde_json::json!({"kind":"quad_pole_relocate","rotation":1,"max_distance":{"parameter":"bound"}})).unwrap();
    assert!(uses_quad_pole_relocate(&edit));
    assert!(!uses_quad_pole_relocate(
        &serde_json::json!({"kind":"quad_rotate_edge"})
    ));
}

#[test]
fn quad_pole_relocation_native_guards_program_history_and_receipts() {
    let mesh = mesh_model::obj::import_obj(
        include_str!("../../../../docs/examples/pole-relocate-source.obj"),
        &mesh_model::obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh;
    let program = serde_json::json!({"version":1,"parameters":{},"steps":[{"name":"moved","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"edge_bounds","min":[-0.151,0.999,-0.001],"max":[1.142,1.351,0.001],"mode":"contained"}},"entity_kind":"edge","min_count":1,"max_count":1},"operation":{"kind":"quad_pole_relocate","rotation":1,"max_distance":0.01}}}]});
    let mut d = Document::new(mesh).unwrap();
    d.apply_commands(
        "move",
        vec![Command::DefineProgram {
            program: serde_json::from_value(program).unwrap(),
        }],
        &mut Reference,
    )
    .unwrap();
    for stage in 0..3 {
        if stage == 1 {
            d.undo().unwrap();
        }
        if stage == 2 {
            d.apply_commands(
                "branch",
                vec![Command::SetSelection {
                    name: "branch".into(),
                    selection: Selection::faces(d.mesh().faces.keys().copied()),
                }],
                &mut Reference,
            )
            .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        match stage {
            0 => {
                assert!(uses_quad_pole_relocate(&state.content));
                state.history.clear();
                state.requests.clear();
            }
            1 => {
                assert!(state.history.iter().any(uses_quad_pole_relocate));
                state.requests.clear();
            }
            _ => {
                assert!(!state.history.iter().any(uses_quad_pole_relocate));
                assert!(state.requests.values().any(uses_quad_pole_relocate));
            }
        }
        state.capabilities = capabilities_before("quad_pole_relocate_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("quad_pole_relocate_v1")
        );
    }
}

#[test]
fn partial_quad_strip_insert_capability_guards_current_history_and_abandoned_receipts() {
    let mut old = checkpoint();
    old.capabilities = capabilities_before("partial_quad_strip_insert_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"partial_quad_strip_insert_v1".into())
    );
    {
        let name = "solved_partial_quad_strip_insert";
        let example = crate::schema::contracts()[name]["example"].clone();
        let operation: mesh_model::Operation = serde_json::from_value(example).unwrap();
        assert!(uses_partial_quad_strip_insert(&operation));
    }
    let params =
        serde_json::json!({"boundary_anchor":[0,0,0],"anchor_tolerance":0.0001,"max_distance":0.1});
    let program = serde_json::json!({"version":1,"parameters":{},"steps":[{"name":"row","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.99}},"entity_kind":"face","min_count":2,"max_count":2},"operation":{"kind":"solved_partial_quad_strip_insert","params":params}}}]});
    let mesh = mesh_model::obj::import_obj(
        include_str!("../../../../docs/examples/partial-row-insert-source.obj"),
        &mesh_model::obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh;
    let mut d = Document::new(mesh).unwrap();
    d.apply_commands(
        "character",
        vec![Command::DefineProgram {
            program: serde_json::from_value(program).unwrap(),
        }],
        &mut Reference,
    )
    .unwrap();
    for stage in 0..3 {
        if stage == 1 {
            d.undo().unwrap();
        }
        if stage == 2 {
            d.apply_commands(
                "branch",
                vec![Command::SetSelection {
                    name: "branch".into(),
                    selection: Selection::faces(d.mesh().faces.keys().copied()),
                }],
                &mut Reference,
            )
            .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        match stage {
            0 => {
                assert!(uses_partial_quad_strip_insert(&state.content));
                state.history.clear();
                state.requests.clear();
            }
            1 => {
                assert!(!uses_partial_quad_strip_insert(&state.content));
                assert!(state.history.iter().any(uses_partial_quad_strip_insert));
                state.requests.clear();
            }
            _ => {
                assert!(!uses_partial_quad_strip_insert(&state.content));
                assert!(!state.history.iter().any(uses_partial_quad_strip_insert));
                assert!(state.requests.values().any(uses_partial_quad_strip_insert));
            }
        }
        state.capabilities = capabilities_before("partial_quad_strip_insert_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("partial_quad_strip_insert_v1")
        );
    }
    assert!(!uses_partial_quad_strip_insert(
        &serde_json::json!({"kind":"spherize"})
    ));
}

#[test]
fn quad_pole_route_capability_guards_program_history_and_receipts() {
    let mut old = checkpoint();
    old.capabilities = capabilities_before("quad_pole_route_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"quad_pole_route_v1".into())
    );
    let operation: mesh_model::Operation =
        serde_json::from_value(crate::schema::contracts()["quad_pole_route"]["example"].clone())
            .unwrap();
    assert!(uses_quad_pole_route(&operation));
    let mesh = mesh_model::obj::import_obj(
        include_str!("../../../../docs/examples/pole-route-source.obj"),
        &mesh_model::obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh;
    let request: serde_json::Value = serde_json::from_str(
        include_str!("../../../../docs/examples/pole-route.jsonl")
            .lines()
            .nth(2)
            .unwrap(),
    )
    .unwrap();
    let mut d = Document::new(mesh).unwrap();
    d.apply_commands(
        "route",
        vec![Command::DefineProgram {
            program: serde_json::from_value(request["commands"][0]["program"].clone()).unwrap(),
        }],
        &mut Reference,
    )
    .unwrap();
    for stage in 0..3 {
        if stage == 1 {
            d.undo().unwrap();
        }
        if stage == 2 {
            d.apply_commands(
                "branch",
                vec![Command::SetSelection {
                    name: "branch".into(),
                    selection: Selection::faces(d.mesh().faces.keys().copied()),
                }],
                &mut Reference,
            )
            .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        match stage {
            0 => {
                assert!(uses_quad_pole_route(&state.content));
                state.history.clear();
                state.requests.clear();
            }
            1 => {
                assert!(state.history.iter().any(uses_quad_pole_route));
                state.requests.clear();
            }
            _ => {
                assert!(!state.history.iter().any(uses_quad_pole_route));
                assert!(state.requests.values().any(uses_quad_pole_route));
            }
        }
        state.capabilities = capabilities_before("quad_pole_route_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("quad_pole_route_v1")
        );
    }
    assert!(!uses_quad_pole_route(
        &serde_json::json!({"kind":"quad_pole_relocate"})
    ));
}

#[test]
fn quad_support_rows_capability_guards_current_history_and_abandoned_receipts() {
    let mut old = checkpoint();
    old.capabilities = capabilities_before("quad_support_rows_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"quad_support_rows_v1".into())
    );
    for name in ["solved_quad_strip_insert", "profile_quad_row"] {
        let example = crate::schema::contracts()[name]["example"].clone();
        let operation: mesh_model::Operation = serde_json::from_value(example).unwrap();
        assert!(uses_quad_support_rows(&operation));
    }
    let program: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../docs/examples/quad-support-rows-program.json"
    ))
    .unwrap();
    let mesh = mesh_model::obj::import_obj(
        include_str!("../../../../docs/examples/quad-support-strip.obj"),
        &mesh_model::obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh;
    let mut d = Document::new(mesh).unwrap();
    d.apply_commands(
        "character",
        vec![Command::DefineProgram {
            program: serde_json::from_value(program).unwrap(),
        }],
        &mut Reference,
    )
    .unwrap();
    for stage in 0..3 {
        if stage == 1 {
            d.undo().unwrap();
        }
        if stage == 2 {
            d.apply_commands(
                "branch",
                vec![Command::SetSelection {
                    name: "branch".into(),
                    selection: Selection::faces(d.mesh().faces.keys().copied()),
                }],
                &mut Reference,
            )
            .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        match stage {
            0 => {
                assert!(uses_quad_support_rows(&state.content));
                state.history.clear();
                state.requests.clear();
            }
            1 => {
                assert!(!uses_quad_support_rows(&state.content));
                assert!(state.history.iter().any(uses_quad_support_rows));
                state.requests.clear();
            }
            _ => {
                assert!(!uses_quad_support_rows(&state.content));
                assert!(!state.history.iter().any(uses_quad_support_rows));
                assert!(state.requests.values().any(uses_quad_support_rows));
            }
        }
        state.capabilities = capabilities_before("quad_support_rows_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("quad_support_rows_v1")
        );
    }
    assert!(!uses_quad_support_rows(
        &serde_json::json!({"kind":"spherize"})
    ));
}

#[test]
fn subdivision_patch_fair_guard_checks_current_history_and_abandoned_receipts() {
    let mut old = checkpoint();
    old.capabilities = capabilities_before("subdivision_patch_fair_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"subdivision_patch_fair_v1".into())
    );
    let request: serde_json::Value = serde_json::from_str(
        include_str!("../../../../docs/examples/subdivision-patch-fair.jsonl")
            .lines()
            .nth(1)
            .unwrap(),
    )
    .unwrap();
    let program = serde_json::from_value(request["commands"][0]["program"].clone()).unwrap();
    let mut d = Document::new(mesh_model::PolyMesh::default()).unwrap();
    d.apply_commands(
        "fair",
        vec![Command::DefineProgram { program }],
        &mut Reference,
    )
    .unwrap();
    for stage in 0..3 {
        if stage == 1 {
            d.undo().unwrap();
        }
        if stage == 2 {
            d.apply_commands(
                "branch",
                vec![Command::SetSelection {
                    name: "branch".into(),
                    selection: Selection::faces([]),
                }],
                &mut Reference,
            )
            .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        match stage {
            0 => {
                assert!(uses_subdivision_patch_fair(&state.content));
                state.history.clear();
                state.requests.clear();
            }
            1 => {
                assert!(!uses_subdivision_patch_fair(&state.content));
                assert!(state.history.iter().any(uses_subdivision_patch_fair));
                state.requests.clear();
            }
            _ => {
                assert!(!uses_subdivision_patch_fair(&state.content));
                assert!(!state.history.iter().any(uses_subdivision_patch_fair));
                assert!(state.requests.values().any(uses_subdivision_patch_fair));
            }
        }
        state.capabilities = capabilities_before("subdivision_patch_fair_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("subdivision_patch_fair_v1")
        );
    }
}

#[test]
fn subdivision_surface_control_guard_checks_current_history_and_abandoned_receipts() {
    let mut old = checkpoint();
    old.capabilities = capabilities_before("subdivision_surface_control_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"subdivision_surface_control_v1".into())
    );
    for kind in [
        "subdivision_surface_handles",
        "subdivision_contour_fit",
        "subdivision_patch_fit",
    ] {
        let program = crate::program_surface_control::tests::variant_program(kind);
        let mut d = Document::new(mesh_model::PolyMesh::default()).unwrap();
        d.apply_commands(
            "fair",
            vec![Command::DefineProgram { program }],
            &mut Reference,
        )
        .unwrap();
        for stage in 0..3 {
            if stage == 1 {
                d.undo().unwrap();
            }
            if stage == 2 {
                d.apply_commands(
                    "branch",
                    vec![Command::SetSelection {
                        name: "branch".into(),
                        selection: Selection::faces([]),
                    }],
                    &mut Reference,
                )
                .unwrap();
            }
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
            match stage {
                0 => {
                    assert!(uses_subdivision_surface_control(&state.content));
                    state.history.clear();
                    state.requests.clear();
                }
                1 => {
                    assert!(!uses_subdivision_surface_control(&state.content));
                    assert!(state.history.iter().any(uses_subdivision_surface_control));
                    state.requests.clear();
                }
                _ => {
                    assert!(!uses_subdivision_surface_control(&state.content));
                    assert!(!state.history.iter().any(uses_subdivision_surface_control));
                    assert!(
                        state
                            .requests
                            .values()
                            .any(uses_subdivision_surface_control)
                    );
                }
            }
            state.capabilities = capabilities_before("subdivision_surface_control_v1");
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("subdivision_surface_control_v1")
            );
        }
    }
}

#[test]
fn subdivision_form_controls_guard_checks_current_history_and_abandoned_receipts() {
    let mut old = checkpoint();
    old.capabilities = capabilities_before("subdivision_form_controls_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"subdivision_form_controls_v1".into())
    );
    for kind in [
        "subdivision_directional_handles",
        "subdivision_frame_fit",
        "subdivision_view_contour_fit",
    ] {
        let program = crate::program_form_control::tests::variant_program(kind);
        let mut d = Document::new(mesh_model::PolyMesh::default()).unwrap();
        d.apply_commands(
            "fair",
            vec![Command::DefineProgram { program }],
            &mut Reference,
        )
        .unwrap();
        for stage in 0..3 {
            if stage == 1 {
                d.undo().unwrap();
            }
            if stage == 2 {
                d.apply_commands(
                    "branch",
                    vec![Command::SetSelection {
                        name: "branch".into(),
                        selection: Selection::faces([]),
                    }],
                    &mut Reference,
                )
                .unwrap();
            }
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
            match stage {
                0 => {
                    assert!(uses_subdivision_form_controls(&state.content));
                    state.history.clear();
                    state.requests.clear();
                }
                1 => {
                    assert!(!uses_subdivision_form_controls(&state.content));
                    assert!(state.history.iter().any(uses_subdivision_form_controls));
                    state.requests.clear();
                }
                _ => {
                    assert!(!uses_subdivision_form_controls(&state.content));
                    assert!(!state.history.iter().any(uses_subdivision_form_controls));
                    assert!(state.requests.values().any(uses_subdivision_form_controls));
                }
            }
            state.capabilities = capabilities_before("subdivision_form_controls_v1");
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("subdivision_form_controls_v1")
            );
        }
    }
}

#[test]
fn subdivision_constrained_form_guard_checks_current_history_and_abandoned_receipts() {
    let mut old = checkpoint();
    old.capabilities = capabilities_before("subdivision_constrained_form_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"subdivision_constrained_form_v1".into())
    );
    for kind in [
        "subdivision_joint_fit",
        "subdivision_constrained_fair",
        "subdivision_curve_brush",
        "subdivision_contour_spacing",
    ] {
        let program = crate::program_constrained_form::tests::variant_program(kind);
        let mut d = Document::new(mesh_model::PolyMesh::default()).unwrap();
        d.apply_commands(
            "fair",
            vec![Command::DefineProgram { program }],
            &mut Reference,
        )
        .unwrap();
        for stage in 0..3 {
            if stage == 1 {
                d.undo().unwrap();
            }
            if stage == 2 {
                d.apply_commands(
                    "branch",
                    vec![Command::SetSelection {
                        name: "branch".into(),
                        selection: Selection::faces([]),
                    }],
                    &mut Reference,
                )
                .unwrap();
            }
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
            match stage {
                0 => {
                    assert!(uses_subdivision_constrained_form(&state.content));
                    state.history.clear();
                    state.requests.clear();
                }
                1 => {
                    assert!(!uses_subdivision_constrained_form(&state.content));
                    assert!(state.history.iter().any(uses_subdivision_constrained_form));
                    state.requests.clear();
                }
                _ => {
                    assert!(!uses_subdivision_constrained_form(&state.content));
                    assert!(!state.history.iter().any(uses_subdivision_constrained_form));
                    assert!(
                        state
                            .requests
                            .values()
                            .any(uses_subdivision_constrained_form)
                    );
                }
            }
            state.capabilities = capabilities_before("subdivision_constrained_form_v1");
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("subdivision_constrained_form_v1")
            );
        }
    }
}

#[test]
fn semantic_target_guard_checks_history_and_abandoned_receipts() {
    let mut d = Document::new(mesh_model::PolyMesh::default()).unwrap();
    d.apply(
        "box",
        vec![Operation::Primitive(mesh_model::Primitive::Box {
            size: [2.; 3],
        })],
        &mut Reference,
    )
    .unwrap();
    let target = serde_json::from_value(serde_json::json!({"source":{"kind":"query","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.999}},"entity_kind":"face","min_count":1,"max_count":1})).unwrap();
    d.apply_commands(
        "semantic",
        vec![Command::SelectTarget {
            name: "top".into(),
            target,
        }],
        &mut Reference,
    )
    .unwrap();
    for stage in 0..3 {
        if stage == 1 {
            d.undo().unwrap();
        }
        if stage == 2 {
            d.apply_commands(
                "branch",
                vec![Command::SetSelection {
                    name: "branch".into(),
                    selection: Selection::faces([]),
                }],
                &mut Reference,
            )
            .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        if stage < 2 {
            state.requests.clear();
        } else {
            assert!(!state.history.iter().any(uses_semantic_targets));
            assert!(state.requests.values().any(uses_semantic_targets));
        }
        state.capabilities = capabilities_before("semantic_targets_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("semantic_targets_v1")
        );
    }
}

#[test]
fn semantic_target_guard_checks_current_program_and_nested_sources() {
    let mut d = Document::new(mesh_model::PolyMesh::default()).unwrap();
    d.apply(
        "box",
        vec![Operation::Primitive(mesh_model::Primitive::Box {
            size: [2.; 3],
        })],
        &mut Reference,
    )
    .unwrap();
    let top = serde_json::json!({"source":{"kind":"query","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.999}},"entity_kind":"face","min_count":1,"max_count":1});
    let program=serde_json::from_value(serde_json::json!({"version":1,"parameters":{},"steps":[{"name":"shade","action":{"kind":"edit","target":{"source":{"kind":"union","targets":[top,top]},"entity_kind":"face","min_count":1,"max_count":1},"operation":{"kind":"set_face_shading","shading":"smooth"}}}]})).unwrap();
    d.apply_commands(
        "program",
        vec![Command::DefineProgram { program }],
        &mut Reference,
    )
    .unwrap();
    let mut state: Checkpoint =
        serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
    assert!(uses_semantic_targets(&state.content));
    state.history.clear();
    state.requests.clear();
    state.capabilities = capabilities_before("semantic_targets_v1");
    assert!(
        Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string()
            .contains("semantic_targets_v1")
    );
}

#[test]
fn transaction_goal_guard_checks_reports_history_and_abandoned_receipts() {
    let mut old = checkpoint();
    old.capabilities = capabilities_before("guarded_transactions_v1");
    assert!(
        Document::from_json(&with_valid_checksum(old))
            .unwrap()
            .capabilities()
            .contains(&"guarded_transactions_v1".into())
    );
    let mut d = Document::new(mesh_model::PolyMesh::default()).unwrap();
    let receipt = d
        .apply_commands(
            "goal",
            vec![
                Command::Operation {
                    operation: Operation::Primitive(mesh_model::Primitive::Box { size: [2.; 3] }),
                    output_prefix: None,
                },
                Command::CheckGoals {
                    goals: vec![crate::guards::Goal::Topology {
                        vertices: 8,
                        edges: 12,
                        faces: 6,
                        components: 1,
                        closed_components: 1,
                    }],
                },
            ],
            &mut Reference,
        )
        .unwrap();
    assert!(uses_goals(&receipt));
    for stage in 0..3 {
        if stage == 1 {
            d.undo().unwrap();
        }
        if stage == 2 {
            d.apply_commands(
                "branch",
                vec![Command::SetSelection {
                    name: "branch".into(),
                    selection: Selection::faces([]),
                }],
                &mut Reference,
            )
            .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        if stage < 2 {
            assert!(state.history.iter().any(uses_goals));
            state.requests.clear();
        } else {
            assert!(!state.history.iter().any(uses_goals));
            assert!(state.requests.values().any(uses_goals));
        }
        state.capabilities = capabilities_before("guarded_transactions_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("guarded_transactions_v1")
        );
    }
}

#[test]
fn flexible_quad_capability_guards_operations_selection_edits_and_nested_programs_in_all_ledgers() {
    let capability = "flexible_quad_connections_v1";
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before(capability);
    assert!(
        Document::from_json(&with_valid_checksum(clean))
            .unwrap()
            .capabilities()
            .contains(&capability.into())
    );
    for kind in ["adaptive_quad_bridge", "guided_irregular_quad_fill"] {
        let params = if kind == "adaptive_quad_bridge" {
            serde_json::json!({"first_anchor":[1,0,0],"second_anchor":[1,0,2],"anchor_tolerance":0.0001})
        } else {
            serde_json::json!({"boundary_anchor":[1,0,0],"anchor_tolerance":0.0001,"projection_normal":[0,0,1],"spoke_lengths":[1,1,1,1],"iterations":4096,"tolerance":0.0001,"material":3})
        };
        let mut operation = serde_json::json!({"kind":kind,"parameters":{"params":params}});
        if kind == "adaptive_quad_bridge" {
            operation["parameters"]["first"] = serde_json::json!([]);
            operation["parameters"]["second"] = serde_json::json!([]);
        } else {
            operation["parameters"]["edges"] = serde_json::json!([]);
        }
        let direct = Command::Operation {
            operation: serde_json::from_value(operation).unwrap(),
            output_prefix: None,
        };
        let mut selection = serde_json::json!({"kind":kind,"params":params});
        if kind == "adaptive_quad_bridge" {
            selection["second"] = serde_json::json!("other");
        }
        let selection = Command::ApplyToSelection {
            name: "first".into(),
            operation: serde_json::from_value(selection).unwrap(),
            output_prefix: None,
        };
        let program = crate::program_quad_connections::tests::variant_program(kind);
        let mut nested = program.clone();
        nested.steps = vec![program::Step {
            name: "body".into(),
            action: program::Action::Body {
                steps: program.steps.clone(),
                outputs: Default::default(),
            },
        }];
        for command in [
            direct,
            selection,
            Command::DefineProgram {
                program: program.clone(),
            },
            Command::DefineProgram {
                program: nested.clone(),
            },
        ] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                match location {
                    0 => state.history[0].commands = vec![command.clone()],
                    1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                    _ => {
                        state.history.clear();
                        state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                    }
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} location {location}"
                );
            }
        }
        for definition in [program, nested] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                let program = Some(program::ProgramState {
                    definition: definition.clone(),
                    base: PolyMesh::default(),
                });
                match location {
                    0 => state.content.program = program,
                    1 => state.history[0].before.program = program,
                    _ => state.history[0].after.program = program,
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} program location {location}"
                );
            }
        }
    }
}

#[test]
fn flexible_quad_capability_rejects_genuinely_abandoned_program_receipts() {
    for kind in ["adaptive_quad_bridge", "guided_irregular_quad_fill"] {
        let mut document = Document::new(PolyMesh::default()).unwrap();
        document
            .apply_commands(
                "connection",
                vec![Command::DefineProgram {
                    program: crate::program_quad_connections::tests::variant_program(kind),
                }],
                &mut Reference,
            )
            .unwrap();
        document.undo().unwrap();
        document
            .apply_commands(
                "branch",
                vec![Command::SetSelection {
                    name: "branch".into(),
                    selection: Selection::faces([]),
                }],
                &mut Reference,
            )
            .unwrap();
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&document.state).unwrap()).unwrap();
        assert!(!uses_flexible_quad_connections(&state.content));
        assert!(!state.history.iter().any(uses_flexible_quad_connections));
        assert!(state.requests.values().any(uses_flexible_quad_connections));
        state.capabilities = capabilities_before("flexible_quad_connections_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("flexible_quad_connections_v1")
        );
    }
}

#[test]
fn curved_modeling_capability_guards_operations_selection_edits_and_nested_programs_in_all_ledgers()
{
    let capability = "curved_modeling_tools_v1";
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before(capability);
    assert!(
        Document::from_json(&with_valid_checksum(clean))
            .unwrap()
            .capabilities()
            .contains(&capability.into())
    );
    for kind in ["inset_surface_region", "bevel_quad_chain"] {
        let params = if kind == "inset_surface_region" {
            serde_json::json!({"rings":[{"width":0.1,"depth":-0.025}]})
        } else {
            serde_json::json!({"width":0.1,"profile":[[1,0],[0.25,0.25],[0,1]]})
        };
        let mut operation = serde_json::json!({"kind":kind,"parameters":{"params":params}});
        operation["parameters"][if kind == "inset_surface_region" {
            "faces"
        } else {
            "edges"
        }] = serde_json::json!([]);
        let direct = Command::Operation {
            operation: serde_json::from_value(operation).unwrap(),
            output_prefix: None,
        };
        let selection = serde_json::json!({"kind":kind,"params":params});
        let selection = Command::ApplyToSelection {
            name: "first".into(),
            operation: serde_json::from_value(selection).unwrap(),
            output_prefix: None,
        };
        let program = crate::program_curved_modeling::tests::variant_program(kind);
        let mut nested = program.clone();
        nested.steps = vec![program::Step {
            name: "body".into(),
            action: program::Action::Body {
                steps: program.steps.clone(),
                outputs: Default::default(),
            },
        }];
        for command in [
            direct,
            selection,
            Command::DefineProgram {
                program: program.clone(),
            },
            Command::DefineProgram {
                program: nested.clone(),
            },
        ] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                match location {
                    0 => state.history[0].commands = vec![command.clone()],
                    1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                    _ => {
                        state.history.clear();
                        state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                    }
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} location {location}"
                );
            }
        }
        for definition in [program, nested] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                let program = Some(program::ProgramState {
                    definition: definition.clone(),
                    base: PolyMesh::default(),
                });
                match location {
                    0 => state.content.program = program,
                    1 => state.history[0].before.program = program,
                    _ => state.history[0].after.program = program,
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} program location {location}"
                );
            }
        }
    }
}

#[test]
fn curved_modeling_capability_rejects_genuinely_abandoned_program_receipts() {
    for kind in ["inset_surface_region", "bevel_quad_chain"] {
        let mut document = Document::new(PolyMesh::default()).unwrap();
        document
            .apply_commands(
                "connection",
                vec![Command::DefineProgram {
                    program: crate::program_curved_modeling::tests::variant_program(kind),
                }],
                &mut Reference,
            )
            .unwrap();
        document.undo().unwrap();
        document
            .apply_commands(
                "branch",
                vec![Command::SetSelection {
                    name: "branch".into(),
                    selection: Selection::faces([]),
                }],
                &mut Reference,
            )
            .unwrap();
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&document.state).unwrap()).unwrap();
        assert!(!uses_curved_modeling_tools(&state.content));
        assert!(!state.history.iter().any(uses_curved_modeling_tools));
        assert!(state.requests.values().any(uses_curved_modeling_tools));
        state.capabilities = capabilities_before("curved_modeling_tools_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("curved_modeling_tools_v1")
        );
    }
}

#[test]
fn controlled_curved_bevel_capability_guards_operations_selection_edits_and_nested_programs_in_all_ledgers()
 {
    let capability = "controlled_curved_bevels_v1";
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before(capability);
    assert!(
        Document::from_json(&with_valid_checksum(clean))
            .unwrap()
            .capabilities()
            .contains(&capability.into())
    );
    for kind in ["bevel_quad_chain_controlled", "bevel_quad_corner"] {
        let params = crate::program_controlled_bevel::tests::direct_params(kind);
        let operation = serde_json::json!({"kind":kind,"parameters":{"edges":[],"params":params}});
        let direct = Command::Operation {
            operation: serde_json::from_value(operation).unwrap(),
            output_prefix: None,
        };
        let selection = serde_json::json!({"kind":kind,"params":params});
        let selection = Command::ApplyToSelection {
            name: "first".into(),
            operation: serde_json::from_value(selection).unwrap(),
            output_prefix: None,
        };
        let program = crate::program_controlled_bevel::tests::variant_program(kind);
        let mut nested = program.clone();
        nested.steps = vec![program::Step {
            name: "body".into(),
            action: program::Action::Body {
                steps: program.steps.clone(),
                outputs: Default::default(),
            },
        }];
        for command in [
            direct,
            selection,
            Command::DefineProgram {
                program: program.clone(),
            },
            Command::DefineProgram {
                program: nested.clone(),
            },
        ] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                match location {
                    0 => state.history[0].commands = vec![command.clone()],
                    1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                    _ => {
                        state.history.clear();
                        state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                    }
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} location {location}"
                );
            }
        }
        for definition in [program, nested] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                let program = Some(program::ProgramState {
                    definition: definition.clone(),
                    base: PolyMesh::default(),
                });
                match location {
                    0 => state.content.program = program,
                    1 => state.history[0].before.program = program,
                    _ => state.history[0].after.program = program,
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} program location {location}"
                );
            }
        }
    }
}

#[test]
fn controlled_curved_bevel_capability_rejects_genuinely_abandoned_program_receipts() {
    for kind in ["bevel_quad_chain_controlled", "bevel_quad_corner"] {
        let mut document = Document::new(PolyMesh::default()).unwrap();
        document
            .apply_commands(
                "connection",
                vec![Command::DefineProgram {
                    program: crate::program_controlled_bevel::tests::variant_program(kind),
                }],
                &mut Reference,
            )
            .unwrap();
        document.undo().unwrap();
        document
            .apply_commands(
                "branch",
                vec![Command::SetSelection {
                    name: "branch".into(),
                    selection: Selection::faces([]),
                }],
                &mut Reference,
            )
            .unwrap();
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&document.state).unwrap()).unwrap();
        assert!(!uses_controlled_curved_bevels(&state.content));
        assert!(!state.history.iter().any(uses_controlled_curved_bevels));
        assert!(state.requests.values().any(uses_controlled_curved_bevels));
        state.capabilities = capabilities_before("controlled_curved_bevels_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("controlled_curved_bevels_v1")
        );
    }
}

#[test]
fn connected_curved_bevel_capability_guards_operations_selection_edits_and_nested_programs_in_all_ledgers()
 {
    let capability = "connected_curved_bevels_v1";
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before(capability);
    assert!(
        Document::from_json(&with_valid_checksum(clean))
            .unwrap()
            .capabilities()
            .contains(&capability.into())
    );
    for kind in [
        "insert_quad_chain_stations",
        "bevel_quad_chains_connected",
        "bevel_quad_chain_terminated",
    ] {
        let params = crate::program_connected_bevel::tests::direct_params(kind);
        let operation = serde_json::json!({"kind":kind,"parameters":{"edges":[],"params":params}});
        let direct = Command::Operation {
            operation: serde_json::from_value(operation).unwrap(),
            output_prefix: None,
        };
        let selection = serde_json::json!({"kind":kind,"params":params});
        let selection = Command::ApplyToSelection {
            name: "first".into(),
            operation: serde_json::from_value(selection).unwrap(),
            output_prefix: None,
        };
        let program = crate::program_connected_bevel::tests::variant_program(kind);
        let mut nested = program.clone();
        nested.steps = vec![program::Step {
            name: "body".into(),
            action: program::Action::Body {
                steps: program.steps.clone(),
                outputs: Default::default(),
            },
        }];
        for command in [
            direct,
            selection,
            Command::DefineProgram {
                program: program.clone(),
            },
            Command::DefineProgram {
                program: nested.clone(),
            },
        ] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                match location {
                    0 => state.history[0].commands = vec![command.clone()],
                    1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                    _ => {
                        state.history.clear();
                        state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                    }
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} location {location}"
                );
            }
        }
        for definition in [program, nested] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                let program = Some(program::ProgramState {
                    definition: definition.clone(),
                    base: PolyMesh::default(),
                });
                match location {
                    0 => state.content.program = program,
                    1 => state.history[0].before.program = program,
                    _ => state.history[0].after.program = program,
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} program location {location}"
                );
            }
        }
    }
}

#[test]
fn connected_curved_bevel_capability_rejects_genuinely_abandoned_program_receipts() {
    for kind in [
        "insert_quad_chain_stations",
        "bevel_quad_chains_connected",
        "bevel_quad_chain_terminated",
    ] {
        let mut document = Document::new(PolyMesh::default()).unwrap();
        document
            .apply_commands(
                "connection",
                vec![Command::DefineProgram {
                    program: crate::program_connected_bevel::tests::variant_program(kind),
                }],
                &mut Reference,
            )
            .unwrap();
        document.undo().unwrap();
        document
            .apply_commands(
                "branch",
                vec![Command::SetSelection {
                    name: "branch".into(),
                    selection: Selection::faces([]),
                }],
                &mut Reference,
            )
            .unwrap();
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&document.state).unwrap()).unwrap();
        assert!(!uses_connected_curved_bevels(&state.content));
        assert!(!state.history.iter().any(uses_connected_curved_bevels));
        assert!(state.requests.values().any(uses_connected_curved_bevels));
        state.capabilities = capabilities_before("connected_curved_bevels_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("connected_curved_bevels_v1")
        );
    }
}

#[test]
fn quad_bevel_route_capability_guards_operations_selection_edits_and_nested_programs_in_all_ledgers()
 {
    let capability = "quad_bevel_routes_v1";
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before(capability);
    assert!(
        Document::from_json(&with_valid_checksum(clean))
            .unwrap()
            .capabilities()
            .contains(&capability.into())
    );
    let kind = "bevel_quad_route";
    let params = crate::program_quad_bevel_route::tests::direct_params(kind);
    let operation = serde_json::json!({"kind":kind,"parameters":{"edges":[],"params":params}});
    let direct = Command::Operation {
        operation: serde_json::from_value(operation).unwrap(),
        output_prefix: None,
    };
    let selection = serde_json::json!({"kind":kind,"params":params});
    let selection = Command::ApplyToSelection {
        name: "first".into(),
        operation: serde_json::from_value(selection).unwrap(),
        output_prefix: None,
    };
    let program = crate::program_quad_bevel_route::tests::variant_program(kind);
    let mut nested = program.clone();
    nested.steps = vec![program::Step {
        name: "body".into(),
        action: program::Action::Body {
            steps: program.steps.clone(),
            outputs: Default::default(),
        },
    }];
    for command in [
        direct,
        selection,
        Command::DefineProgram {
            program: program.clone(),
        },
        Command::DefineProgram {
            program: nested.clone(),
        },
    ] {
        for location in 0..3 {
            let mut state = checkpoint();
            state.capabilities = capabilities_before(capability);
            match location {
                0 => state.history[0].commands = vec![command.clone()],
                1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                _ => {
                    state.history.clear();
                    state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                }
            }
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains(capability),
                "{kind} location {location}"
            );
        }
    }
    for definition in [program, nested] {
        for location in 0..3 {
            let mut state = checkpoint();
            state.capabilities = capabilities_before(capability);
            let program = Some(program::ProgramState {
                definition: definition.clone(),
                base: PolyMesh::default(),
            });
            match location {
                0 => state.content.program = program,
                1 => state.history[0].before.program = program,
                _ => state.history[0].after.program = program,
            }
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains(capability),
                "{kind} program location {location}"
            );
        }
    }
}

#[test]
fn quad_bevel_route_capability_rejects_genuinely_abandoned_program_receipts() {
    let kind = "bevel_quad_route";
    let mut document = Document::new(PolyMesh::default()).unwrap();
    document
        .apply_commands(
            "connection",
            vec![Command::DefineProgram {
                program: crate::program_quad_bevel_route::tests::variant_program(kind),
            }],
            &mut Reference,
        )
        .unwrap();
    document.undo().unwrap();
    document
        .apply_commands(
            "branch",
            vec![Command::SetSelection {
                name: "branch".into(),
                selection: Selection::faces([]),
            }],
            &mut Reference,
        )
        .unwrap();
    let mut state: Checkpoint =
        serde_json::from_value(serde_json::to_value(&document.state).unwrap()).unwrap();
    assert!(!uses_quad_bevel_routes(&state.content));
    assert!(!state.history.iter().any(uses_quad_bevel_routes));
    assert!(state.requests.values().any(uses_quad_bevel_routes));
    state.capabilities = capabilities_before("quad_bevel_routes_v1");
    assert!(
        Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string()
            .contains("quad_bevel_routes_v1")
    );
}

#[test]
fn quad_detail_graph_capability_guards_operations_selection_edits_and_nested_programs_in_all_ledgers()
 {
    let capability = "quad_detail_junctions_v1";
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before(capability);
    assert!(
        Document::from_json(&with_valid_checksum(clean))
            .unwrap()
            .capabilities()
            .contains(&capability.into())
    );
    let kind = "quad_detail_graph";
    let params = crate::program_quad_detail_graph::tests::direct_params(kind);
    let operation = serde_json::json!({"kind":kind,"parameters":{"edges":[],"params":params}});
    let direct = Command::Operation {
        operation: serde_json::from_value(operation).unwrap(),
        output_prefix: None,
    };
    let mut params = params;
    for node in params["nodes"].as_array_mut().unwrap() {
        node["vertex"] = serde_json::json!("first");
    }
    let selection = serde_json::json!({"kind":kind,"params":params});
    let selection = Command::ApplyToSelection {
        name: "first".into(),
        operation: serde_json::from_value(selection).unwrap(),
        output_prefix: None,
    };
    let program = crate::program_quad_detail_graph::tests::variant_program(kind);
    let mut nested = program.clone();
    nested.steps = vec![program::Step {
        name: "body".into(),
        action: program::Action::Body {
            steps: program.steps.clone(),
            outputs: Default::default(),
        },
    }];
    for command in [
        direct,
        selection,
        Command::DefineProgram {
            program: program.clone(),
        },
        Command::DefineProgram {
            program: nested.clone(),
        },
    ] {
        for location in 0..3 {
            let mut state = checkpoint();
            state.capabilities = capabilities_before(capability);
            match location {
                0 => state.history[0].commands = vec![command.clone()],
                1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                _ => {
                    state.history.clear();
                    state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                }
            }
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains(capability),
                "{kind} location {location}"
            );
        }
    }
    for definition in [program, nested] {
        for location in 0..3 {
            let mut state = checkpoint();
            state.capabilities = capabilities_before(capability);
            let program = Some(program::ProgramState {
                definition: definition.clone(),
                base: PolyMesh::default(),
            });
            match location {
                0 => state.content.program = program,
                1 => state.history[0].before.program = program,
                _ => state.history[0].after.program = program,
            }
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains(capability),
                "{kind} program location {location}"
            );
        }
    }
}

#[test]
fn quad_detail_graph_capability_rejects_genuinely_abandoned_program_receipts() {
    let kind = "quad_detail_graph";
    let mut document = Document::new(PolyMesh::default()).unwrap();
    document
        .apply_commands(
            "connection",
            vec![Command::DefineProgram {
                program: crate::program_quad_detail_graph::tests::variant_program(kind),
            }],
            &mut Reference,
        )
        .unwrap();
    document.undo().unwrap();
    document
        .apply_commands(
            "branch",
            vec![Command::SetSelection {
                name: "branch".into(),
                selection: Selection::faces([]),
            }],
            &mut Reference,
        )
        .unwrap();
    let mut state: Checkpoint =
        serde_json::from_value(serde_json::to_value(&document.state).unwrap()).unwrap();
    assert!(!uses_quad_detail_graphs(&state.content));
    assert!(!state.history.iter().any(uses_quad_detail_graphs));
    assert!(state.requests.values().any(uses_quad_detail_graphs));
    state.capabilities = capabilities_before("quad_detail_junctions_v1");
    assert!(
        Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string()
            .contains("quad_detail_junctions_v1")
    );
}

#[test]
fn quad_profile_graph_capability_guards_operations_selection_edits_and_nested_programs_in_all_ledgers()
 {
    let capability = "quad_profile_graphs_v1";
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before(capability);
    assert!(
        Document::from_json(&with_valid_checksum(clean))
            .unwrap()
            .capabilities()
            .contains(&capability.into())
    );
    let kind = "quad_profile_graph";
    let params = crate::program_quad_profile_graph::tests::direct_params();
    let operation =
        serde_json::json!({"kind":kind,"parameters":{"faces":[],"edges":[],"params":params}});
    let direct = Command::Operation {
        operation: serde_json::from_value(operation).unwrap(),
        output_prefix: None,
    };
    let selection = serde_json::json!({"kind":kind,"graph":"first","params":params});
    let selection = Command::ApplyToSelection {
        name: "first".into(),
        operation: serde_json::from_value(selection).unwrap(),
        output_prefix: None,
    };
    let program = crate::program_quad_profile_graph::tests::variant_program();
    let mut nested = program.clone();
    nested.steps = vec![program::Step {
        name: "body".into(),
        action: program::Action::Body {
            steps: program.steps.clone(),
            outputs: Default::default(),
        },
    }];
    for command in [
        direct,
        selection,
        Command::DefineProgram {
            program: program.clone(),
        },
        Command::DefineProgram {
            program: nested.clone(),
        },
    ] {
        for location in 0..3 {
            let mut state = checkpoint();
            state.capabilities = capabilities_before(capability);
            match location {
                0 => state.history[0].commands = vec![command.clone()],
                1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                _ => {
                    state.history.clear();
                    state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                }
            }
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains(capability),
                "{kind} location {location}"
            );
        }
    }
    for definition in [program, nested] {
        for location in 0..3 {
            let mut state = checkpoint();
            state.capabilities = capabilities_before(capability);
            let program = Some(program::ProgramState {
                definition: definition.clone(),
                base: PolyMesh::default(),
            });
            match location {
                0 => state.content.program = program,
                1 => state.history[0].before.program = program,
                _ => state.history[0].after.program = program,
            }
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains(capability),
                "{kind} program location {location}"
            );
        }
    }
}

#[test]
fn quad_profile_graph_capability_rejects_genuinely_abandoned_program_receipts() {
    let mut document = Document::new(PolyMesh::default()).unwrap();
    document
        .apply_commands(
            "connection",
            vec![Command::DefineProgram {
                program: crate::program_quad_profile_graph::tests::variant_program(),
            }],
            &mut Reference,
        )
        .unwrap();
    document.undo().unwrap();
    document
        .apply_commands(
            "branch",
            vec![Command::SetSelection {
                name: "branch".into(),
                selection: Selection::faces([]),
            }],
            &mut Reference,
        )
        .unwrap();
    let mut state: Checkpoint =
        serde_json::from_value(serde_json::to_value(&document.state).unwrap()).unwrap();
    assert!(!uses_quad_profile_graphs(&state.content));
    assert!(!state.history.iter().any(uses_quad_profile_graphs));
    assert!(state.requests.values().any(uses_quad_profile_graphs));
    state.capabilities = capabilities_before("quad_profile_graphs_v1");
    assert!(
        Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string()
            .contains("quad_profile_graphs_v1")
    );
}

#[test]
fn quad_profile_network_capability_guards_operations_selection_edits_and_nested_programs_in_all_ledgers()
 {
    let capability = "quad_profile_networks_v1";
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before(capability);
    assert!(
        Document::from_json(&with_valid_checksum(clean))
            .unwrap()
            .capabilities()
            .contains(&capability.into())
    );
    let kind = "quad_profile_network";
    let params = crate::program_quad_profile_network::tests::direct_params();
    let operation =
        serde_json::json!({"kind":kind,"parameters":{"faces":[],"edges":[],"params":params}});
    let direct = Command::Operation {
        operation: serde_json::from_value(operation).unwrap(),
        output_prefix: None,
    };
    let selection = serde_json::json!({"kind":kind,"graph":"first","params":params});
    let selection = Command::ApplyToSelection {
        name: "first".into(),
        operation: serde_json::from_value(selection).unwrap(),
        output_prefix: None,
    };
    let program = crate::program_quad_profile_network::tests::variant_program();
    let mut nested = program.clone();
    nested.steps = vec![program::Step {
        name: "body".into(),
        action: program::Action::Body {
            steps: program.steps.clone(),
            outputs: Default::default(),
        },
    }];
    for command in [
        direct,
        selection,
        Command::DefineProgram {
            program: program.clone(),
        },
        Command::DefineProgram {
            program: nested.clone(),
        },
    ] {
        for location in 0..3 {
            let mut state = checkpoint();
            state.capabilities = capabilities_before(capability);
            match location {
                0 => state.history[0].commands = vec![command.clone()],
                1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                _ => {
                    state.history.clear();
                    state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                }
            }
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains(capability),
                "{kind} location {location}"
            );
        }
    }
    for definition in [program, nested] {
        for location in 0..3 {
            let mut state = checkpoint();
            state.capabilities = capabilities_before(capability);
            let program = Some(program::ProgramState {
                definition: definition.clone(),
                base: PolyMesh::default(),
            });
            match location {
                0 => state.content.program = program,
                1 => state.history[0].before.program = program,
                _ => state.history[0].after.program = program,
            }
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains(capability),
                "{kind} program location {location}"
            );
        }
    }
}

#[test]
fn quad_profile_network_capability_rejects_genuinely_abandoned_program_receipts() {
    let mut document = Document::new(PolyMesh::default()).unwrap();
    document
        .apply_commands(
            "connection",
            vec![Command::DefineProgram {
                program: crate::program_quad_profile_network::tests::variant_program(),
            }],
            &mut Reference,
        )
        .unwrap();
    document.undo().unwrap();
    document
        .apply_commands(
            "branch",
            vec![Command::SetSelection {
                name: "branch".into(),
                selection: Selection::faces([]),
            }],
            &mut Reference,
        )
        .unwrap();
    let mut state: Checkpoint =
        serde_json::from_value(serde_json::to_value(&document.state).unwrap()).unwrap();
    assert!(!uses_quad_profile_networks(&state.content));
    assert!(!state.history.iter().any(uses_quad_profile_networks));
    assert!(state.requests.values().any(uses_quad_profile_networks));
    state.capabilities = capabilities_before("quad_profile_networks_v1");
    assert!(
        Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string()
            .contains("quad_profile_networks_v1")
    );
}

#[test]
fn profile_transition_controls_capability_guards_operations_selection_edits_and_nested_programs_in_all_ledgers()
 {
    let capability = "profile_transition_controls_v1";
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before(capability);
    assert!(
        Document::from_json(&with_valid_checksum(clean))
            .unwrap()
            .capabilities()
            .contains(&capability.into())
    );
    let kind = "quad_profile_network_refined";
    let params = crate::program_quad_profile_network_refined::tests::direct_params();
    let operation =
        serde_json::json!({"kind":kind,"parameters":{"faces":[],"edges":[],"params":params}});
    let direct = Command::Operation {
        operation: serde_json::from_value(operation).unwrap(),
        output_prefix: None,
    };
    let selection = serde_json::json!({"kind":kind,"graph":"first","params":params});
    let selection = Command::ApplyToSelection {
        name: "first".into(),
        operation: serde_json::from_value(selection).unwrap(),
        output_prefix: None,
    };
    let program = crate::program_quad_profile_network_refined::tests::variant_program();
    let mut nested = program.clone();
    nested.steps = vec![program::Step {
        name: "body".into(),
        action: program::Action::Body {
            steps: program.steps.clone(),
            outputs: Default::default(),
        },
    }];
    let fair_params = serde_json::json!({"strength":0.9,"iterations":256,"tolerance":0.00001,"max_displacement":0.5});
    let fair_direct = Command::Operation { operation: serde_json::from_value(serde_json::json!({"kind":"subdivision_crease_fair","parameters":{"faces":[],"pins":[],"params":fair_params}})).unwrap(), output_prefix:None };
    let fair_selection = Command::ApplyToSelection { name:"first".into(), operation:serde_json::from_value(serde_json::json!({"kind":"subdivision_crease_fair","pins":"pins","params":fair_params})).unwrap(), output_prefix:None };
    let mut fair_program = serde_json::to_value(&program).unwrap();
    fair_program["steps"][1]["action"]["operation"] =
        serde_json::json!({"kind":"subdivision_crease_fair","params":fair_params});
    let fair_program: program::Program = serde_json::from_value(fair_program).unwrap();
    for command in [
        fair_direct,
        fair_selection,
        Command::DefineProgram {
            program: fair_program.clone(),
        },
        direct,
        selection,
        Command::DefineProgram {
            program: program.clone(),
        },
        Command::DefineProgram {
            program: nested.clone(),
        },
    ] {
        for location in 0..3 {
            let mut state = checkpoint();
            state.capabilities = capabilities_before(capability);
            match location {
                0 => state.history[0].commands = vec![command.clone()],
                1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                _ => {
                    state.history.clear();
                    state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                }
            }
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains(capability),
                "{kind} location {location}"
            );
        }
    }
    for definition in [program, nested, fair_program] {
        for location in 0..3 {
            let mut state = checkpoint();
            state.capabilities = capabilities_before(capability);
            let program = Some(program::ProgramState {
                definition: definition.clone(),
                base: PolyMesh::default(),
            });
            match location {
                0 => state.content.program = program,
                1 => state.history[0].before.program = program,
                _ => state.history[0].after.program = program,
            }
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains(capability),
                "{kind} program location {location}"
            );
        }
    }
}

#[test]
fn profile_transition_controls_capability_rejects_genuinely_abandoned_program_receipts() {
    let mut document = Document::new(PolyMesh::default()).unwrap();
    document
        .apply_commands(
            "connection",
            vec![Command::DefineProgram {
                program: crate::program_quad_profile_network_refined::tests::variant_program(),
            }],
            &mut Reference,
        )
        .unwrap();
    document.undo().unwrap();
    document
        .apply_commands(
            "branch",
            vec![Command::SetSelection {
                name: "branch".into(),
                selection: Selection::faces([]),
            }],
            &mut Reference,
        )
        .unwrap();
    let mut state: Checkpoint =
        serde_json::from_value(serde_json::to_value(&document.state).unwrap()).unwrap();
    assert!(!uses_profile_transition_controls(&state.content));
    assert!(!state.history.iter().any(uses_profile_transition_controls));
    assert!(
        state
            .requests
            .values()
            .any(uses_profile_transition_controls)
    );
    state.capabilities = capabilities_before("profile_transition_controls_v1");
    assert!(
        Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string()
            .contains("profile_transition_controls_v1")
    );
}

#[test]
fn crease_transition_controls_capability_rejects_genuinely_abandoned_program_receipts() {
    let mut document = Document::new(PolyMesh::default()).unwrap();
    document
        .apply_commands(
            "connection",
            vec![Command::DefineProgram {
                program: {
                    let request: serde_json::Value = serde_json::from_str(
                        include_str!("../../../../docs/examples/subdivision-patch-fair.jsonl")
                            .lines()
                            .nth(1)
                            .unwrap(),
                    )
                    .unwrap();
                    let mut value = request["commands"][0]["program"].clone();
                    value["steps"][4]["action"]["operation"]["kind"] =
                        serde_json::json!("subdivision_crease_fair");
                    serde_json::from_value(value).unwrap()
                },
            }],
            &mut Reference,
        )
        .unwrap();
    document.undo().unwrap();
    document
        .apply_commands(
            "branch",
            vec![Command::SetSelection {
                name: "branch".into(),
                selection: Selection::faces([]),
            }],
            &mut Reference,
        )
        .unwrap();
    let mut state: Checkpoint =
        serde_json::from_value(serde_json::to_value(&document.state).unwrap()).unwrap();
    assert!(!uses_profile_transition_controls(&state.content));
    assert!(!state.history.iter().any(uses_profile_transition_controls));
    assert!(
        state
            .requests
            .values()
            .any(uses_profile_transition_controls)
    );
    state.capabilities = capabilities_before("profile_transition_controls_v1");
    assert!(
        Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string()
            .contains("profile_transition_controls_v1")
    );
}

#[test]
fn curved_profile_sections_capability_guards_operations_selection_edits_and_nested_programs_in_all_ledgers()
 {
    let capability = "curved_profile_sections_v1";
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before(capability);
    assert!(
        Document::from_json(&with_valid_checksum(clean))
            .unwrap()
            .capabilities()
            .contains(&capability.into())
    );
    let kind = "quad_profile_network_curved";
    let params = crate::program_quad_profile_network_curved::tests::direct_params();
    let operation =
        serde_json::json!({"kind":kind,"parameters":{"faces":[],"edges":[],"params":params}});
    let direct = Command::Operation {
        operation: serde_json::from_value(operation).unwrap(),
        output_prefix: None,
    };
    let selection = serde_json::json!({"kind":kind,"graph":"first","params":params});
    let selection = Command::ApplyToSelection {
        name: "first".into(),
        operation: serde_json::from_value(selection).unwrap(),
        output_prefix: None,
    };
    let program = crate::program_quad_profile_network_curved::tests::variant_program();
    let mut nested = program.clone();
    nested.steps = vec![program::Step {
        name: "body".into(),
        action: program::Action::Body {
            steps: program.steps.clone(),
            outputs: Default::default(),
        },
    }];
    for command in [
        direct,
        selection,
        Command::DefineProgram {
            program: program.clone(),
        },
        Command::DefineProgram {
            program: nested.clone(),
        },
    ] {
        for location in 0..3 {
            let mut state = checkpoint();
            state.capabilities = capabilities_before(capability);
            match location {
                0 => state.history[0].commands = vec![command.clone()],
                1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                _ => {
                    state.history.clear();
                    state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                }
            }
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains(capability),
                "{kind} location {location}"
            );
        }
    }
    for definition in [program, nested] {
        for location in 0..3 {
            let mut state = checkpoint();
            state.capabilities = capabilities_before(capability);
            let program = Some(program::ProgramState {
                definition: definition.clone(),
                base: PolyMesh::default(),
            });
            match location {
                0 => state.content.program = program,
                1 => state.history[0].before.program = program,
                _ => state.history[0].after.program = program,
            }
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains(capability),
                "{kind} program location {location}"
            );
        }
    }
}

#[test]
fn curved_profile_sections_capability_rejects_genuinely_abandoned_program_receipts() {
    let mut document = Document::new(PolyMesh::default()).unwrap();
    document
        .apply_commands(
            "connection",
            vec![Command::DefineProgram {
                program: crate::program_quad_profile_network_curved::tests::variant_program(),
            }],
            &mut Reference,
        )
        .unwrap();
    document.undo().unwrap();
    document
        .apply_commands(
            "branch",
            vec![Command::SetSelection {
                name: "branch".into(),
                selection: Selection::faces([]),
            }],
            &mut Reference,
        )
        .unwrap();
    let mut state: Checkpoint =
        serde_json::from_value(serde_json::to_value(&document.state).unwrap()).unwrap();
    assert!(!uses_curved_profile_sections(&state.content));
    assert!(!state.history.iter().any(uses_curved_profile_sections));
    assert!(state.requests.values().any(uses_curved_profile_sections));
    state.capabilities = capabilities_before("curved_profile_sections_v1");
    assert!(
        Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string()
            .contains("curved_profile_sections_v1")
    );
}

fn composition_guard_program(kind: &str) -> program::Program {
    if kind == "quad_profile_network_blended" {
        let mut value = serde_json::to_value(
            crate::program_quad_profile_network_curved::tests::variant_program(),
        )
        .unwrap();
        value["steps"].as_array_mut().unwrap().last_mut().unwrap()["action"]["operation"]["kind"] =
            serde_json::json!(kind);
        serde_json::from_value(value).unwrap()
    } else {
        serde_json::from_value(serde_json::json!({"version":1,"parameters":{},"steps":[
            {"name":"sheet","action":{"kind":"plane","size":[4,2]}},
            {"name":"shell","action":{"kind":"edit","target":{"source":{"kind":"output","step":"sheet","role":"faces"},"entity_kind":"face","min_count":1,"max_count":1},"operation":{"kind":kind,"params":{"thickness":0.0625,"placement":"centered","direction":[0,0,1]}}}}
        ]})).unwrap()
    }
}
#[test]
fn modeling_composition_capability_guards_all_api_shapes_and_ledgers() {
    let capability = "modeling_composition_v1";
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before(capability);
    assert!(
        Document::from_json(&with_valid_checksum(clean))
            .unwrap()
            .capabilities()
            .contains(&capability.into())
    );
    for kind in ["quad_profile_network_blended", "directional_quad_shell"] {
        let params = if kind == "directional_quad_shell" {
            serde_json::json!({"thickness":0.0625,"placement":"centered","direction":[0.,0.,1.]})
        } else {
            crate::program_quad_profile_network_curved::tests::direct_params()
        };
        let mut direct_parameters = serde_json::json!({"faces":[],"params":params});
        let mut selected = serde_json::json!({"kind":kind,"params":params});
        if kind == "quad_profile_network_blended" {
            direct_parameters["edges"] = serde_json::json!([]);
            selected["graph"] = serde_json::json!("first");
        }
        let direct = Command::Operation {
            operation: serde_json::from_value(
                serde_json::json!({"kind":kind,"parameters":direct_parameters}),
            )
            .unwrap(),
            output_prefix: None,
        };
        let selection = Command::ApplyToSelection {
            name: "first".into(),
            operation: serde_json::from_value(selected).unwrap(),
            output_prefix: None,
        };
        let program = composition_guard_program(kind);
        let mut nested = program.clone();
        nested.steps = vec![program::Step {
            name: "body".into(),
            action: program::Action::Body {
                steps: program.steps.clone(),
                outputs: Default::default(),
            },
        }];
        for command in [
            direct,
            selection,
            Command::DefineProgram {
                program: program.clone(),
            },
            Command::DefineProgram {
                program: nested.clone(),
            },
        ] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                match location {
                    0 => state.history[0].commands = vec![command.clone()],
                    1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                    _ => {
                        state.history.clear();
                        state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                    }
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} location {location}"
                );
            }
        }
        for definition in [program, nested] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                let program = Some(program::ProgramState {
                    definition: definition.clone(),
                    base: PolyMesh::default(),
                });
                match location {
                    0 => state.content.program = program,
                    1 => state.history[0].before.program = program,
                    _ => state.history[0].after.program = program,
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} program location {location}"
                );
            }
        }
    }
}

#[test]
fn modeling_composition_guards_abandoned_shell_receipt() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "shell",
        vec![Command::DefineProgram {
            program: composition_guard_program("directional_quad_shell"),
        }],
        &mut Reference,
    )
    .unwrap();
    d.undo().unwrap();
    d.apply_commands(
        "branch",
        vec![Command::SetSelection {
            name: "branch".into(),
            selection: Selection::faces([]),
        }],
        &mut Reference,
    )
    .unwrap();
    let mut state: Checkpoint =
        serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
    assert!(!uses_modeling_composition(&state.content));
    assert!(!state.history.iter().any(uses_modeling_composition));
    assert!(state.requests.values().any(uses_modeling_composition));
    state.capabilities = capabilities_before("modeling_composition_v1");
    assert!(
        Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string()
            .contains("modeling_composition_v1")
    );
}

#[test]
fn extended_profiles_capability_guards_all_api_shapes_and_ledgers() {
    let capability = "flexible_profile_networks_v1";
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before(capability);
    assert!(
        Document::from_json(&with_valid_checksum(clean))
            .unwrap()
            .capabilities()
            .contains(&capability.into())
    );
    for kind in ["quad_profile_network_extended"] {
        let params = if kind == "directional_quad_shell" {
            serde_json::json!({"thickness":0.0625,"placement":"centered","direction":[0.,0.,1.]})
        } else {
            serde_json::json!({"section":crate::program_quad_profile_network_curved::tests::direct_params(),"shoulder_spacing":[]})
        };
        let mut direct_parameters = serde_json::json!({"faces":[],"params":params});
        let mut selected = serde_json::json!({"kind":kind,"params":params});
        if kind == "quad_profile_network_extended" {
            direct_parameters["edges"] = serde_json::json!([]);
            selected["graph"] = serde_json::json!("first");
        }
        let direct = Command::Operation {
            operation: serde_json::from_value(
                serde_json::json!({"kind":kind,"parameters":direct_parameters}),
            )
            .unwrap(),
            output_prefix: None,
        };
        let selection = Command::ApplyToSelection {
            name: "first".into(),
            operation: serde_json::from_value(selected).unwrap(),
            output_prefix: None,
        };
        let program = crate::program_quad_profile_network_extended::tests::variant_program();
        let mut nested = program.clone();
        nested.steps = vec![program::Step {
            name: "body".into(),
            action: program::Action::Body {
                steps: program.steps.clone(),
                outputs: Default::default(),
            },
        }];
        for command in [
            direct,
            selection,
            Command::DefineProgram {
                program: program.clone(),
            },
            Command::DefineProgram {
                program: nested.clone(),
            },
        ] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                match location {
                    0 => state.history[0].commands = vec![command.clone()],
                    1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                    _ => {
                        state.history.clear();
                        state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                    }
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} location {location}"
                );
            }
        }
        for definition in [program, nested] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                let program = Some(program::ProgramState {
                    definition: definition.clone(),
                    base: PolyMesh::default(),
                });
                match location {
                    0 => state.content.program = program,
                    1 => state.history[0].before.program = program,
                    _ => state.history[0].after.program = program,
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} program location {location}"
                );
            }
        }
    }
}

#[test]
fn surface_profiles_capability_guards_all_api_shapes_and_ledgers() {
    let capability = "surface_profile_networks_v1";
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before(capability);
    assert!(
        Document::from_json(&with_valid_checksum(clean))
            .unwrap()
            .capabilities()
            .contains(&capability.into())
    );
    {
        let kind = "surface_profile_network";
        let params = crate::program_surface_profile_network::tests::direct_params();
        let mut direct_parameters = serde_json::json!({"faces":[],"params":params});
        let mut selected = serde_json::json!({"kind":kind,"params":params});
        direct_parameters["edges"] = serde_json::json!([]);
        selected["graph"] = serde_json::json!("first");
        let direct = Command::Operation {
            operation: serde_json::from_value(
                serde_json::json!({"kind":kind,"parameters":direct_parameters}),
            )
            .unwrap(),
            output_prefix: None,
        };
        let selection = Command::ApplyToSelection {
            name: "first".into(),
            operation: serde_json::from_value(selected).unwrap(),
            output_prefix: None,
        };
        let program = crate::program_surface_profile_network::tests::variant_program();
        let mut nested = program.clone();
        nested.steps = vec![program::Step {
            name: "body".into(),
            action: program::Action::Body {
                steps: program.steps.clone(),
                outputs: Default::default(),
            },
        }];
        for command in [
            direct,
            selection,
            Command::DefineProgram {
                program: program.clone(),
            },
            Command::DefineProgram {
                program: nested.clone(),
            },
        ] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                match location {
                    0 => state.history[0].commands = vec![command.clone()],
                    1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                    _ => {
                        state.history.clear();
                        state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                    }
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} location {location}"
                );
            }
        }
        for definition in [program, nested] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                let program = Some(program::ProgramState {
                    definition: definition.clone(),
                    base: PolyMesh::default(),
                });
                match location {
                    0 => state.content.program = program,
                    1 => state.history[0].before.program = program,
                    _ => state.history[0].after.program = program,
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} program location {location}"
                );
            }
        }
    }
}

#[test]
fn authored_surface_profile_paths_capability_guards_all_api_shapes_and_ledgers() {
    let capability = "surface_profile_paths_v1";
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before(capability);
    assert!(
        Document::from_json(&with_valid_checksum(clean))
            .unwrap()
            .capabilities()
            .contains(&capability.into())
    );
    {
        let kind = "surface_profile_paths";
        let params = crate::program_surface_profile_paths::tests::direct_params();
        let direct_parameters = serde_json::json!({"faces":[],"params":params});
        let selected = serde_json::json!({"kind":kind,"params":params});
        let direct = Command::Operation {
            operation: serde_json::from_value(
                serde_json::json!({"kind":kind,"parameters":direct_parameters}),
            )
            .unwrap(),
            output_prefix: None,
        };
        let selection = Command::ApplyToSelection {
            name: "first".into(),
            operation: serde_json::from_value(selected).unwrap(),
            output_prefix: None,
        };
        let program = crate::program_surface_profile_paths::tests::variant_program();
        let mut nested = program.clone();
        nested.steps = vec![program::Step {
            name: "body".into(),
            action: program::Action::Body {
                steps: program.steps.clone(),
                outputs: Default::default(),
            },
        }];
        for command in [
            direct,
            selection,
            Command::DefineProgram {
                program: program.clone(),
            },
            Command::DefineProgram {
                program: nested.clone(),
            },
        ] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                match location {
                    0 => state.history[0].commands = vec![command.clone()],
                    1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                    _ => {
                        state.history.clear();
                        state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                    }
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} location {location}"
                );
            }
        }
        for definition in [program, nested] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                let program = Some(program::ProgramState {
                    definition: definition.clone(),
                    base: PolyMesh::default(),
                });
                match location {
                    0 => state.content.program = program,
                    1 => state.history[0].before.program = program,
                    _ => state.history[0].after.program = program,
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} program location {location}"
                );
            }
        }
    }
}

#[test]
fn authored_surface_profile_paths_capability_guard_retains_undone_branched_requests() {
    let mut doc = Document::new(PolyMesh::default()).unwrap();
    doc.apply_commands(
        "authored",
        vec![Command::DefineProgram {
            program: crate::program_surface_profile_paths::tests::variant_program(),
        }],
        &mut Reference,
    )
    .unwrap();
    doc.undo().unwrap();
    doc.apply(
        "branch",
        vec![Operation::Primitive(mesh_model::Primitive::Box {
            size: [2.; 3],
        })],
        &mut Reference,
    )
    .unwrap();
    assert!(doc.state.content.program.is_none());
    assert!(
        doc.state
            .history
            .iter()
            .all(|e| !uses_surface_profile_paths(e))
    );
    assert!(uses_surface_profile_paths(
        doc.state.requests.get("authored").unwrap()
    ));
    let mut state = doc.state;
    state.capabilities = capabilities_before("surface_profile_paths_v1");
    assert!(
        Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string()
            .contains("surface_profile_paths_v1")
    );
}

#[test]
fn authored_path_finishing_capability_guards_all_api_shapes_and_ledgers() {
    let capability = "authored_path_finishing_v1";
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before(capability);
    assert!(
        Document::from_json(&with_valid_checksum(clean))
            .unwrap()
            .capabilities()
            .contains(&capability.into())
    );
    {
        let kind = "surface_profile_paths_finished";
        let params = crate::program_surface_profile_paths_finished::tests::direct_params();
        let direct_parameters = serde_json::json!({"faces":[],"params":params});
        let selected = serde_json::json!({"kind":kind,"params":params});
        let direct = Command::Operation {
            operation: serde_json::from_value(
                serde_json::json!({"kind":kind,"parameters":direct_parameters}),
            )
            .unwrap(),
            output_prefix: None,
        };
        let selection = Command::ApplyToSelection {
            name: "first".into(),
            operation: serde_json::from_value(selected).unwrap(),
            output_prefix: None,
        };
        let program = crate::program_surface_profile_paths_finished::tests::variant_program();
        let mut nested = program.clone();
        nested.steps = vec![program::Step {
            name: "body".into(),
            action: program::Action::Body {
                steps: program.steps.clone(),
                outputs: Default::default(),
            },
        }];
        for command in [
            direct,
            selection,
            Command::DefineProgram {
                program: program.clone(),
            },
            Command::DefineProgram {
                program: nested.clone(),
            },
        ] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                match location {
                    0 => state.history[0].commands = vec![command.clone()],
                    1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                    _ => {
                        state.history.clear();
                        state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                    }
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} location {location}"
                );
            }
        }
        for definition in [program, nested] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                let program = Some(program::ProgramState {
                    definition: definition.clone(),
                    base: PolyMesh::default(),
                });
                match location {
                    0 => state.content.program = program,
                    1 => state.history[0].before.program = program,
                    _ => state.history[0].after.program = program,
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} program location {location}"
                );
            }
        }
    }
}

#[test]
fn authored_path_finishing_capability_guard_retains_undone_branched_requests() {
    let mut doc = Document::new(PolyMesh::default()).unwrap();
    doc.apply_commands(
        "authored",
        vec![Command::DefineProgram {
            program: crate::program_surface_profile_paths_finished::tests::variant_program(),
        }],
        &mut Reference,
    )
    .unwrap();
    doc.undo().unwrap();
    doc.apply(
        "branch",
        vec![Operation::Primitive(mesh_model::Primitive::Box {
            size: [2.; 3],
        })],
        &mut Reference,
    )
    .unwrap();
    assert!(doc.state.content.program.is_none());
    assert!(
        doc.state
            .history
            .iter()
            .all(|e| !uses_authored_path_finishing(e))
    );
    assert!(uses_authored_path_finishing(
        doc.state.requests.get("authored").unwrap()
    ));
    let mut state = doc.state;
    state.capabilities = capabilities_before("authored_path_finishing_v1");
    assert!(
        Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string()
            .contains("authored_path_finishing_v1")
    );
}

#[test]
fn surface_topology_capability_guards_all_api_shapes_and_ledgers() {
    let capability = "surface_topology_transitions_v1";
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before(capability);
    assert!(
        Document::from_json(&with_valid_checksum(clean))
            .unwrap()
            .capabilities()
            .contains(&capability.into())
    );
    for kind in [
        "generated_pole_patch",
        "controlled_shoulder_transition",
        "tangent_junction_patch",
    ] {
        let params = crate::program_surface_topology::tests::params(kind);
        let direct_parameters = if kind == "controlled_shoulder_transition" {
            serde_json::json!({"first":[],"second":[],"params":params})
        } else {
            serde_json::json!({"faces":[],"params":params})
        };
        let mut selected = serde_json::json!({"kind":kind,"params":params});
        if kind == "controlled_shoulder_transition" {
            selected["second"] = serde_json::json!("second");
        }
        let direct = Command::Operation {
            operation: serde_json::from_value(
                serde_json::json!({"kind":kind,"parameters":direct_parameters}),
            )
            .unwrap(),
            output_prefix: None,
        };
        let selection = Command::ApplyToSelection {
            name: "first".into(),
            operation: serde_json::from_value(selected).unwrap(),
            output_prefix: None,
        };
        let program = crate::program_surface_topology::tests::variant_program(kind);
        let mut nested = program.clone();
        nested.steps = vec![program::Step {
            name: "body".into(),
            action: program::Action::Body {
                steps: program.steps.clone(),
                outputs: Default::default(),
            },
        }];
        for command in [
            direct,
            selection,
            Command::DefineProgram {
                program: program.clone(),
            },
            Command::DefineProgram {
                program: nested.clone(),
            },
        ] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                match location {
                    0 => state.history[0].commands = vec![command.clone()],
                    1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                    _ => {
                        state.history.clear();
                        state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                    }
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} location {location}"
                );
            }
        }
        for definition in [program, nested] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                let program = Some(program::ProgramState {
                    definition: definition.clone(),
                    base: PolyMesh::default(),
                });
                match location {
                    0 => state.content.program = program,
                    1 => state.history[0].before.program = program,
                    _ => state.history[0].after.program = program,
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} program location {location}"
                );
            }
        }
    }
}

#[test]
fn full_profile_capability_guards_all_api_shapes_and_ledgers() {
    let capability = "full_profile_junctions_v1";
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before(capability);
    assert!(
        Document::from_json(&with_valid_checksum(clean))
            .unwrap()
            .capabilities()
            .contains(&capability.into())
    );
    for kind in ["boundary_row_control", "profile_junction_patch"] {
        let params = if kind == "boundary_row_control" {
            crate::program_boundary_row_control::tests::params()
        } else {
            crate::program_profile_junction::tests::params()
        };
        let direct_parameters = if kind == "boundary_row_control" {
            serde_json::json!({"faces":[],"pins":[],"params":params})
        } else {
            serde_json::json!({"faces":[],"params":params})
        };
        let selected = serde_json::json!({"kind":kind,"params":params});
        let direct = Command::Operation {
            operation: serde_json::from_value(
                serde_json::json!({"kind":kind,"parameters":direct_parameters}),
            )
            .unwrap(),
            output_prefix: None,
        };
        let selection = Command::ApplyToSelection {
            name: "first".into(),
            operation: serde_json::from_value(selected).unwrap(),
            output_prefix: None,
        };
        let program = if kind == "boundary_row_control" {
            crate::program_boundary_row_control::tests::variant_program()
        } else {
            crate::program_profile_junction::tests::variant_program()
        };
        let mut nested = program.clone();
        nested.steps = vec![program::Step {
            name: "body".into(),
            action: program::Action::Body {
                steps: program.steps.clone(),
                outputs: Default::default(),
            },
        }];
        for command in [
            direct,
            selection,
            Command::DefineProgram {
                program: program.clone(),
            },
            Command::DefineProgram {
                program: nested.clone(),
            },
        ] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                match location {
                    0 => state.history[0].commands = vec![command.clone()],
                    1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                    _ => {
                        state.history.clear();
                        state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                    }
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} location {location}"
                );
            }
        }
        for definition in [program, nested] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                let program = Some(program::ProgramState {
                    definition: definition.clone(),
                    base: PolyMesh::default(),
                });
                match location {
                    0 => state.content.program = program,
                    1 => state.history[0].before.program = program,
                    _ => state.history[0].after.program = program,
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} program location {location}"
                );
            }
        }
    }
}

#[test]
fn dimensional_junction_capability_guards_all_api_shapes_and_ledgers() {
    let capability = "dimensional_junction_modeling_v1";
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before(capability);
    assert!(
        Document::from_json(&with_valid_checksum(clean))
            .unwrap()
            .capabilities()
            .contains(&capability.into())
    );
    for kind in ["boundary_blending_rows", "dimensional_profile_junction"] {
        let params = if kind == "boundary_blending_rows" {
            crate::program_dimensional_junction::tests::params()
        } else {
            crate::program_dimensional_junction::tests::junction_params()
        };
        let direct_parameters = if kind == "boundary_blending_rows" {
            serde_json::json!({"faces":[],"pins":[],"params":params})
        } else {
            serde_json::json!({"faces":[],"params":params})
        };
        let selected = serde_json::json!({"kind":kind,"params":params});
        let direct = Command::Operation {
            operation: serde_json::from_value(
                serde_json::json!({"kind":kind,"parameters":direct_parameters}),
            )
            .unwrap(),
            output_prefix: None,
        };
        let selection = Command::ApplyToSelection {
            name: "first".into(),
            operation: serde_json::from_value(selected).unwrap(),
            output_prefix: None,
        };
        let program = if kind == "boundary_blending_rows" {
            crate::program_dimensional_junction::tests::variant_program()
        } else {
            crate::program_dimensional_junction::tests::junction_variant_program()
        };
        let mut nested = program.clone();
        nested.steps = vec![program::Step {
            name: "body".into(),
            action: program::Action::Body {
                steps: program.steps.clone(),
                outputs: Default::default(),
            },
        }];
        for command in [
            direct,
            selection,
            Command::DefineProgram {
                program: program.clone(),
            },
            Command::DefineProgram {
                program: nested.clone(),
            },
        ] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                match location {
                    0 => state.history[0].commands = vec![command.clone()],
                    1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                    _ => {
                        state.history.clear();
                        state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                    }
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} location {location}"
                );
            }
        }
        for definition in [program, nested] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                let program = Some(program::ProgramState {
                    definition: definition.clone(),
                    base: PolyMesh::default(),
                });
                match location {
                    0 => state.content.program = program,
                    1 => state.history[0].before.program = program,
                    _ => state.history[0].after.program = program,
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} program location {location}"
                );
            }
        }
    }
}

#[test]
fn curved_dimensional_sections_capability_guards_all_api_shapes_and_ledgers() {
    let capability = "curved_dimensional_sections_v1";
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before(capability);
    assert!(
        Document::from_json(&with_valid_checksum(clean))
            .unwrap()
            .capabilities()
            .contains(&capability.into())
    );
    for mode in ["background", "bands", "both", "normal_only"] {
        let kind = "dimensional_profile_junction";
        let mut params = crate::program_dimensional_junction::tests::junction_params();
        if mode != "bands" && mode != "normal_only" {
            params["background"] =
                serde_json::json!({"mesh":PolyMesh::default(),"faces":[],"max_distance":1.});
        }
        if mode != "background" && mode != "normal_only" {
            params["incoming"][0]["bands"] = serde_json::json!({"spans":[[0,1],[1,2],[2,4],[4,5],[5,9],[9,10],[10,12],[12,13],[13,14]]});
        }
        if mode == "normal_only" {
            params["background_normal"] = serde_json::json!("area_weighted_geometric");
        }
        let direct_parameters = serde_json::json!({"faces":[],"params":params});
        let selected = serde_json::json!({"kind":kind,"params":params});
        let direct = Command::Operation {
            operation: serde_json::from_value(
                serde_json::json!({"kind":kind,"parameters":direct_parameters}),
            )
            .unwrap(),
            output_prefix: None,
        };
        let selection = Command::ApplyToSelection {
            name: "first".into(),
            operation: serde_json::from_value(selected).unwrap(),
            output_prefix: None,
        };
        let program = crate::program_dimensional_junction::tests::junction_variant_program();
        let mut program_value = serde_json::to_value(program).unwrap();
        program_value["steps"][1]["action"]["operation"]["params"] = params.clone();
        let program: program::Program = serde_json::from_value(program_value).unwrap();
        let mut nested = program.clone();
        nested.steps = vec![program::Step {
            name: "body".into(),
            action: program::Action::Body {
                steps: program.steps.clone(),
                outputs: Default::default(),
            },
        }];
        for command in [
            direct,
            selection,
            Command::DefineProgram {
                program: program.clone(),
            },
            Command::DefineProgram {
                program: nested.clone(),
            },
        ] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                match location {
                    0 => state.history[0].commands = vec![command.clone()],
                    1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                    _ => {
                        state.history.clear();
                        state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                    }
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} location {location}"
                );
            }
        }
        for definition in [program, nested] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                let program = Some(program::ProgramState {
                    definition: definition.clone(),
                    base: PolyMesh::default(),
                });
                match location {
                    0 => state.content.program = program,
                    1 => state.history[0].before.program = program,
                    _ => state.history[0].after.program = program,
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} program location {location}"
                );
            }
        }
    }
}

#[test]
fn legacy_dimensional_sections_do_not_require_curved_capability() {
    let mut state = checkpoint();
    state.capabilities = capabilities_before("curved_dimensional_sections_v1");
    let params = crate::program_dimensional_junction::tests::junction_params();
    let command = Command::Operation {
        operation: serde_json::from_value(serde_json::json!({"kind":"dimensional_profile_junction","parameters":{"faces":[],"params":params}})).unwrap(),
        output_prefix: None,
    };
    assert!(!uses_curved_dimensional_sections(&command));
    let serialized = serde_json::to_value(&command).unwrap();
    assert!(
        serialized["operation"]["parameters"]["params"]
            .get("background")
            .is_none()
    );
    assert!(
        serialized["operation"]["parameters"]["params"]
            .get("background_normal")
            .is_none()
    );
    assert!(
        serialized["operation"]["parameters"]["params"]["incoming"][0]
            .get("bands")
            .is_none()
    );
    // Keep the retained history entry and its deduplication request identical.
    state.history[0].commands = vec![command.clone()];
    state.requests.get_mut("box").unwrap().commands = vec![command];
    Document::from_json(&with_valid_checksum(state)).unwrap();
}

#[test]
fn dimensional_normal_charts_capability_guards_all_api_shapes_and_ledgers() {
    let capability = "dimensional_normal_charts_v1";
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before(capability);
    assert!(
        Document::from_json(&with_valid_checksum(clean))
            .unwrap()
            .capabilities()
            .contains(&capability.into())
    );
    for mode in ["both", "mapping_only"] {
        let kind = "dimensional_profile_junction";
        let mut params = crate::program_dimensional_junction::tests::junction_params();
        params["background_mapping"] = serde_json::json!("normal_offset");
        if mode == "both" {
            params["background"] =
                serde_json::json!({"mesh":PolyMesh::default(),"faces":[],"max_distance":1.});
            params["background_normal"] = serde_json::json!("area_weighted_geometric");
            for incoming in params["incoming"].as_array_mut().unwrap() {
                incoming["bands"] = serde_json::json!({"spans":[[0,1],[1,2],[2,4],[4,5],[5,9],[9,10],[10,12],[12,13],[13,14]]});
            }
        }
        let direct_parameters = serde_json::json!({"faces":[],"params":params});
        let selected = serde_json::json!({"kind":kind,"params":params});
        let direct = Command::Operation {
            operation: serde_json::from_value(
                serde_json::json!({"kind":kind,"parameters":direct_parameters}),
            )
            .unwrap(),
            output_prefix: None,
        };
        let selection = Command::ApplyToSelection {
            name: "first".into(),
            operation: serde_json::from_value(selected).unwrap(),
            output_prefix: None,
        };
        let program = crate::program_dimensional_junction::tests::junction_variant_program();
        let mut program_value = serde_json::to_value(program).unwrap();
        program_value["steps"][1]["action"]["operation"]["params"] = params.clone();
        let program: program::Program = serde_json::from_value(program_value).unwrap();
        let mut nested = program.clone();
        nested.steps = vec![program::Step {
            name: "body".into(),
            action: program::Action::Body {
                steps: program.steps.clone(),
                outputs: Default::default(),
            },
        }];
        for command in [
            direct,
            selection,
            Command::DefineProgram {
                program: program.clone(),
            },
            Command::DefineProgram {
                program: nested.clone(),
            },
        ] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                match location {
                    0 => state.history[0].commands = vec![command.clone()],
                    1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                    _ => {
                        state.history.clear();
                        state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                    }
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} location {location}"
                );
            }
        }
        for definition in [program, nested] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                let program = Some(program::ProgramState {
                    definition: definition.clone(),
                    base: PolyMesh::default(),
                });
                match location {
                    0 => state.content.program = program,
                    1 => state.history[0].before.program = program,
                    _ => state.history[0].after.program = program,
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} program location {location}"
                );
            }
        }
    }
}

#[test]
fn nearest_dimensional_mapping_omits_field_and_upgrades_without_chart_capability() {
    let mut state = checkpoint();
    state.capabilities = capabilities_before("dimensional_normal_charts_v1");
    let params = crate::program_dimensional_junction::tests::junction_params();
    let command = Command::Operation {
        operation: serde_json::from_value(serde_json::json!({"kind":"dimensional_profile_junction","parameters":{"faces":[],"params":params}})).unwrap(),
        output_prefix: None,
    };
    assert!(!uses_dimensional_normal_charts(&command));
    assert!(
        serde_json::to_value(&command).unwrap()["operation"]["parameters"]["params"]
            .get("background_mapping")
            .is_none()
    );
    state.history[0].commands = vec![command.clone()];
    state.requests.get_mut("box").unwrap().commands = vec![command];
    Document::from_json(&with_valid_checksum(state)).unwrap();
}

#[test]
fn planar_offset_capability_covers_current_history_and_abandoned_receipts() {
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before("planar_profile_offsets_v1");
    assert!(
        Document::from_json(&with_valid_checksum(clean))
            .unwrap()
            .capabilities()
            .contains(&"planar_profile_offsets_v1".into())
    );
    for operation in ["profile_offset_joined", "profile_offset_band"] {
        let params = if operation == "profile_offset_joined" {
            serde_json::json!({"distance":0.125,"join":{"kind":"miter","limit":4.0}})
        } else {
            serde_json::json!({"inner_distance":-0.125,"outer_distance":0.0,"join":{"kind":"miter","limit":4.0}})
        };
        let program = serde_json::from_value(serde_json::json!({
            "version":1,"parameters":{},"steps":[
                {"name":"outline","action":{"kind":"profile","outer":{"kind":"polygon","points":[[0,0],[6,0],[6,2],[2,2],[2,6],[0,6]]},"holes":[]}},
                {"name":"offset","action":{"kind":"edit","target":{"source":{"kind":"output","step":"outline","role":"faces"},"entity_kind":"face","min_count":1,"max_count":1},"operation":{"kind":operation,"params":params}}}
            ]
        })).unwrap();
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands(
            "offset",
            vec![Command::DefineProgram { program }],
            &mut Reference,
        )
        .unwrap();
        let reopened = Document::from_json(&d.to_json().unwrap()).unwrap();
        assert_eq!(reopened.mesh(), d.mesh());
        for stage in 0..3 {
            if stage == 1 {
                d.undo().unwrap();
            }
            if stage == 2 {
                d.apply(
                    "branch",
                    vec![Operation::Primitive(mesh_model::Primitive::Box {
                        size: [1.; 3],
                    })],
                    &mut Reference,
                )
                .unwrap();
            }
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
            state.capabilities = capabilities_before("planar_profile_offsets_v1");
            let error = Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap();
            assert!(
                error.to_string().contains("planar_profile_offsets_v1"),
                "{operation} stage {stage}: {error}"
            );
        }
    }
}

#[test]
fn profile_solid_capability_covers_current_history_and_abandoned_receipts() {
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before("profile_solid_construction_v1");
    assert!(
        Document::from_json(&with_valid_checksum(clean))
            .unwrap()
            .capabilities()
            .contains(&"profile_solid_construction_v1".into())
    );
    for operation in [
        "profile_extrude_draft",
        "profile_extrude_stepped",
        "profile_hollow",
    ] {
        let params = match operation {
            "profile_extrude_draft" => serde_json::json!({"height":2.0,"top_offset":0.125}),
            "profile_extrude_stepped" => {
                serde_json::json!({"stations":[{"height":0.0,"offset":0.0},{"height":2.0,"offset":0.125}]})
            }
            _ => {
                serde_json::json!({"wall":0.125,"floor":0.25,"stations":[{"height":0.0,"offset":0.0},{"height":2.0,"offset":0.125}]})
            }
        };
        let program = serde_json::from_value(serde_json::json!({
            "version":1,"parameters":{},"steps":[
                {"name":"outline","action":{"kind":"profile","outer":{"kind":"polygon","points":[[0,0],[6,0],[6,2],[2,2],[2,6],[0,6]]},"holes":[]}},
                {"name":"offset","action":{"kind":"edit","target":{"source":{"kind":"output","step":"outline","role":"faces"},"entity_kind":"face","min_count":1,"max_count":1},"operation":{"kind":operation,"params":params}}}
            ]
        })).unwrap();
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands(
            "offset",
            vec![Command::DefineProgram { program }],
            &mut Reference,
        )
        .unwrap();
        let reopened = Document::from_json(&d.to_json().unwrap()).unwrap();
        assert_eq!(reopened.mesh(), d.mesh());
        for stage in 0..3 {
            if stage == 1 {
                d.undo().unwrap();
            }
            if stage == 2 {
                d.apply(
                    "branch",
                    vec![Operation::Primitive(mesh_model::Primitive::Box {
                        size: [1.; 3],
                    })],
                    &mut Reference,
                )
                .unwrap();
            }
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
            state.capabilities = capabilities_before("profile_solid_construction_v1");
            let error = Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap();
            assert!(
                error.to_string().contains("profile_solid_construction_v1"),
                "{operation} stage {stage}: {error}"
            );
        }
    }
}

#[test]
fn terrain_modeling_capability_guards_all_shapes_current_history_and_replay() {
    let capability = "terrain_modeling_v1";
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before(capability);
    assert!(
        Document::from_json(&with_valid_checksum(clean))
            .unwrap()
            .capabilities()
            .contains(&capability.into())
    );
    let program = crate::program_detail::terrain_tests::program();
    let mut heightfield_only = program.clone();
    heightfield_only.steps.truncate(1);
    let mut strip_only = program.clone();
    let program::Action::GameSurface { surface, .. } = &mut strip_only.steps[0].action else {
        unreachable!()
    };
    *surface = crate::program_game::Surface::Grid {
        size: [program::Scalar::Literal(4.), program::Scalar::Literal(4.)],
        divisions: [1, 1],
    };
    let program::Action::Edit { target, .. } = &mut strip_only.steps[1].action else {
        unreachable!()
    };
    target.source = program::Source::Output {
        step: "terrain".into(),
        role: "faces".into(),
    };
    target.min_count = 1;
    target.max_count = 1;
    let mut nested = program.clone();
    nested.steps = vec![program::Step {
        name: "body".into(),
        action: program::Action::Body {
            steps: program.steps.clone(),
            outputs: Default::default(),
        },
    }];
    let direct_heightfield = Command::Operation {
        operation: Operation::Game(mesh_model::game::GameOperation::Create {
            surface: mesh_model::game::Surface::Heightfield {
                size: [2.; 2],
                divisions: [1; 2],
                heights: vec![0.; 4],
                diagonal: mesh_model::game::HeightfieldDiagonal::SouthwestNortheast,
                base: None,
            },
            origin: [0.; 3],
            material: 0,
        }),
        output_prefix: None,
    };
    let params = mesh_model::terrain_strip::TerrainStripParams {
        path: vec![[-0.5, 0.], [0.5, 0.]],
        width: 0.25,
        thickness: None,
        vertical_offset: 0.1,
        miter_limit: 4.,
    };
    for command in [
        direct_heightfield,
        Command::Operation {
            operation: Operation::TerrainStrip {
                faces: vec![],
                params: params.clone(),
            },
            output_prefix: None,
        },
        Command::ApplyToSelection {
            name: "first".into(),
            operation: SelectionOperation::TerrainStrip { params },
            output_prefix: None,
        },
        Command::DefineProgram {
            program: program.clone(),
        },
        Command::DefineProgram {
            program: nested.clone(),
        },
        Command::DefineProgram {
            program: heightfield_only.clone(),
        },
        Command::DefineProgram {
            program: strip_only.clone(),
        },
    ] {
        for location in 0..3 {
            let mut state = checkpoint();
            state.capabilities = capabilities_before(capability);
            match location {
                0 => state.history[0].commands = vec![command.clone()],
                1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                _ => {
                    state.history.clear();
                    state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                }
            }
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains(capability),
                "command location {location}"
            );
        }
    }
    for definition in [program, nested, heightfield_only, strip_only] {
        for location in 0..3 {
            let mut state = checkpoint();
            state.capabilities = capabilities_before(capability);
            let program = Some(program::ProgramState {
                definition: definition.clone(),
                base: PolyMesh::default(),
            });
            match location {
                0 => state.content.program = program,
                1 => state.history[0].before.program = program,
                _ => state.history[0].after.program = program,
            }
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains(capability),
                "program location {location}"
            );
        }
    }
}
#[test]
fn terrain_modeling_capability_guard_retains_undone_branched_requests() {
    let mut doc = Document::new(PolyMesh::default()).unwrap();
    doc.apply_commands(
        "terrain",
        vec![Command::DefineProgram {
            program: crate::program_detail::terrain_tests::program(),
        }],
        &mut Reference,
    )
    .unwrap();
    doc.undo().unwrap();
    doc.apply(
        "branch",
        vec![Operation::Primitive(mesh_model::Primitive::Box {
            size: [2.; 3],
        })],
        &mut Reference,
    )
    .unwrap();
    assert!(doc.state.content.program.is_none());
    assert!(doc.state.history.iter().all(|e| !uses_terrain_modeling(e)));
    assert!(uses_terrain_modeling(
        doc.state.requests.get("terrain").unwrap()
    ));
    let mut state = doc.state;
    state.capabilities = capabilities_before("terrain_modeling_v1");
    assert!(
        Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string()
            .contains("terrain_modeling_v1")
    );
}

#[test]
fn current_checkpoint_keeps_exact_content_identity_and_allocator_without_live_mutation() {
    let mut doc = Document::new(PolyMesh::default()).unwrap();
    let program = crate::program_detail::terrain_tests::program();
    let command = Command::DefineProgram { program };
    doc.apply_commands("site", vec![command.clone()], &mut Reference)
        .unwrap();
    doc.apply_commands(
        "width",
        vec![Command::SetParameters {
            values: [("width".into(), 0.6)].into(),
        }],
        &mut Reference,
    )
    .unwrap();
    doc.undo().unwrap();
    let before = doc.to_json().unwrap();
    let content = doc.content().clone();
    let text = doc.to_current_json().unwrap();
    assert_eq!(doc.to_json().unwrap(), before);
    assert!(doc.can_redo());
    assert!(
        doc.lookup_receipt("site", std::slice::from_ref(&command))
            .unwrap()
            .unwrap()
            .replayed
    );
    let mut reopened = Document::from_json(&text).unwrap();
    assert_eq!(reopened.id(), doc.id());
    assert_eq!(reopened.revision(), doc.revision());
    assert_eq!(reopened.content(), &content);
    assert_eq!(reopened.state.next_id, doc.state.next_id);
    assert_eq!(reopened.capabilities(), doc.capabilities());
    assert_eq!(reopened.history_base_revision(), Some(doc.revision()));
    assert_eq!(reopened.retired_request_count(), 2);
    assert!(!reopened.can_undo() && !reopened.can_redo());
    for id in ["site", "width"] {
        assert!(matches!(
            reopened.apply_commands(id, vec![command.clone()], &mut Reference),
            Err(DocumentError::RequestRetired)
        ));
    }
    reopened
        .apply_commands(
            "new-width",
            vec![Command::SetParameters {
                values: [("width".into(), 0.6)].into(),
            }],
            &mut Reference,
        )
        .unwrap();
    assert_ne!(reopened.content(), &content);
    let mut full = Document::from_json(&reopened.to_json().unwrap()).unwrap();
    assert_eq!(full.history_base_revision(), Some(doc.revision()));
    assert_eq!(full.retired_request_count(), 2);
    assert!(full.can_undo());
    assert!(matches!(
        full.apply_commands("width", vec![command], &mut Reference),
        Err(DocumentError::RequestRetired)
    ));
    full.undo().unwrap();
    assert_eq!(full.content(), &content);
    let again = Document::from_json(&full.to_current_json().unwrap()).unwrap();
    assert_eq!(again.retired_request_count(), 3);
    assert!(!again.can_redo());
}

#[test]
fn current_checkpoint_guards_metadata_and_request_barriers() {
    let mut doc = Document::new(PolyMesh::default()).unwrap();
    doc.apply(
        "used",
        vec![Operation::Primitive(mesh_model::Primitive::Box {
            size: [2.; 3],
        })],
        &mut Reference,
    )
    .unwrap();
    let current = doc.to_current_json().unwrap();
    let parse = || {
        serde_json::from_str::<FileEnvelope>(&current)
            .unwrap()
            .payload
    };
    let mut state = parse();
    state.capabilities = capabilities_before("current_state_checkpoint_v1");
    assert!(
        Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string()
            .contains("current_state_checkpoint_v1")
    );
    let mut state = parse();
    state.history_base_revision = Some(state.revision + 1);
    assert!(Document::from_json(&with_valid_checksum(state)).is_err());
    let mut state = parse();
    state.history_base_revision = None;
    assert!(Document::from_json(&with_valid_checksum(state)).is_err());
    let mut state = parse();
    state.retired_requests.insert(String::new());
    assert!(Document::from_json(&with_valid_checksum(state)).is_err());
    let mut state = parse();
    state.requests = doc.state.requests.clone();
    assert!(Document::from_json(&with_valid_checksum(state)).is_err());
}

#[test]
fn save_current_is_atomic_and_reports_discarded_history_without_changing_live_state() {
    let mut doc = Document::new(PolyMesh::default()).unwrap();
    doc.apply(
        "box",
        vec![Operation::Primitive(mesh_model::Primitive::Box {
            size: [2.; 3],
        })],
        &mut Reference,
    )
    .unwrap();
    doc.undo().unwrap();
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/local")
        .join(format!(
            "save-current-test-{}-{}",
            std::process::id(),
            NEXT_DOCUMENT.fetch_add(1, Ordering::Relaxed)
        ));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("current.native.json");
    std::fs::write(&path, "old file").unwrap();
    let before = doc.to_json().unwrap();
    let report = doc.save_current(&path).unwrap();
    assert_eq!(doc.to_json().unwrap(), before);
    assert_eq!(report.discarded_undo_entries, 0);
    assert_eq!(report.discarded_redo_entries, 1);
    assert_eq!(report.retired_requests, 1);
    assert_eq!(report.bytes, std::fs::metadata(&path).unwrap().len());
    assert_eq!(report.history_policy, "current_state");
    assert!(!report.historical_replay_retained);
    let saved = std::fs::read(&path).unwrap();
    assert!(doc.save_current(path.join("invalid-child")).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), saved);
    assert_eq!(doc.to_json().unwrap(), before);
    assert_eq!(Document::load(&path).unwrap().content(), doc.content());
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn site_modeling_capability_guards_all_typed_shapes_and_retained_ledgers() {
    let capability = "site_modeling_v1";
    for kind in ["terrain_grade", "terrain_footprint", "terrain_network"] {
        let params = crate::program_site_modeling::tests::params(kind);
        let direct = Command::Operation {
            operation: serde_json::from_value(
                serde_json::json!({"kind":kind,"parameters":{"faces":[],"params":params}}),
            )
            .unwrap(),
            output_prefix: None,
        };
        let selected = Command::ApplyToSelection {
            name: "first".into(),
            operation: serde_json::from_value(serde_json::json!({"kind":kind,"params":params}))
                .unwrap(),
            output_prefix: None,
        };
        let program = crate::program_site_modeling::tests::program(kind);
        let mut nested = program.clone();
        nested.steps = vec![program::Step {
            name: "body".into(),
            action: program::Action::Body {
                steps: program.steps.clone(),
                outputs: Default::default(),
            },
        }];
        for command in [
            direct,
            selected,
            Command::DefineProgram {
                program: program.clone(),
            },
            Command::DefineProgram {
                program: nested.clone(),
            },
        ] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                match location {
                    0 => state.history[0].commands = vec![command.clone()],
                    1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                    _ => {
                        state.history.clear();
                        state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                    }
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} request location{location}"
                );
            }
        }
        for definition in [program, nested] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                let program = Some(program::ProgramState {
                    definition: definition.clone(),
                    base: PolyMesh::default(),
                });
                match location {
                    0 => state.content.program = program,
                    1 => state.history[0].before.program = program,
                    _ => state.history[0].after.program = program,
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} program location{location}"
                );
            }
        }
    }
}

#[test]
fn site_modeling_capability_guard_retains_undone_branched_program_requests() {
    for kind in ["terrain_grade", "terrain_footprint", "terrain_network"] {
        let mut doc = Document::new(PolyMesh::default()).unwrap();
        doc.apply_commands(
            "site",
            vec![Command::DefineProgram {
                program: crate::program_site_modeling::tests::program(kind),
            }],
            &mut Reference,
        )
        .unwrap();
        doc.undo().unwrap();
        doc.apply(
            "branch",
            vec![Operation::Primitive(mesh_model::Primitive::Box {
                size: [2.; 3],
            })],
            &mut Reference,
        )
        .unwrap();
        assert!(doc.state.history.iter().all(|e| !uses_site_modeling(e)));
        assert!(uses_site_modeling(doc.state.requests.get("site").unwrap()));
        let archived = Document::from_json(&doc.to_current_json().unwrap()).unwrap();
        assert!(matches!(
            archived.lookup_receipt("site", &[]),
            Err(DocumentError::RequestRetired)
        ));
        assert_eq!(archived.retired_request_count(), 2);
        let mut state = doc.state;
        state.capabilities = capabilities_before("site_modeling_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("site_modeling_v1")
        );
    }
}

#[test]
fn site_access_capability_guards_all_typed_shapes_and_retained_ledgers() {
    let capability = "site_access_v1";
    for kind in [
        "terrain_corridor",
        "terrain_earthwork",
        "retaining_wall",
        "stairs",
    ] {
        let params = crate::program_site_modeling::tests::params(kind);
        let parameters = if kind == "stairs" {
            serde_json::json!({"params":params})
        } else {
            serde_json::json!({"faces":[],"params":params})
        };
        let direct = Command::Operation {
            operation: serde_json::from_value(
                serde_json::json!({"kind":kind,"parameters":parameters}),
            )
            .unwrap(),
            output_prefix: None,
        };
        let selected = if kind == "stairs" {
            direct.clone()
        } else {
            Command::ApplyToSelection {
                name: "first".into(),
                operation: serde_json::from_value(serde_json::json!({"kind":kind,"params":params}))
                    .unwrap(),
                output_prefix: None,
            }
        };
        let program = crate::program_site_modeling::tests::program(kind);
        let mut nested = program.clone();
        nested.steps = vec![program::Step {
            name: "body".into(),
            action: program::Action::Body {
                steps: program.steps.clone(),
                outputs: Default::default(),
            },
        }];
        for command in [
            direct,
            selected,
            Command::DefineProgram {
                program: program.clone(),
            },
            Command::DefineProgram {
                program: nested.clone(),
            },
        ] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                match location {
                    0 => state.history[0].commands = vec![command.clone()],
                    1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                    _ => {
                        state.history.clear();
                        state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                    }
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} request location{location}"
                );
            }
        }
        for definition in [program, nested] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                let program = Some(program::ProgramState {
                    definition: definition.clone(),
                    base: PolyMesh::default(),
                });
                match location {
                    0 => state.content.program = program,
                    1 => state.history[0].before.program = program,
                    _ => state.history[0].after.program = program,
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} program location{location}"
                );
            }
        }
    }
}

#[test]
fn site_access_capability_guard_retains_undone_branched_program_requests() {
    for kind in [
        "terrain_corridor",
        "terrain_earthwork",
        "retaining_wall",
        "stairs",
    ] {
        let mut doc = Document::new(PolyMesh::default()).unwrap();
        doc.apply_commands(
            "site",
            vec![Command::DefineProgram {
                program: crate::program_site_modeling::tests::program(kind),
            }],
            &mut Reference,
        )
        .unwrap();
        doc.undo().unwrap();
        doc.apply(
            "branch",
            vec![Operation::Primitive(mesh_model::Primitive::Box {
                size: [2.; 3],
            })],
            &mut Reference,
        )
        .unwrap();
        assert!(doc.state.history.iter().all(|e| !uses_site_access(e)));
        assert!(uses_site_access(doc.state.requests.get("site").unwrap()));
        let archived = Document::from_json(&doc.to_current_json().unwrap()).unwrap();
        assert!(matches!(
            archived.lookup_receipt("site", &[]),
            Err(DocumentError::RequestRetired)
        ));
        assert_eq!(archived.retired_request_count(), 2);
        let mut state = doc.state;
        state.capabilities = capabilities_before("site_access_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("site_access_v1")
        );
    }
}

fn building_program(kind: &str) -> program::Program {
    serde_json::from_value(serde_json::json!({"version":1,"parameters":{},"steps":[{
        "name":"building", "action":{"kind":kind,"params":crate::schema::contracts()[kind]["example"]["parameters"]["params"]}
    }]})).unwrap()
}
#[test]
fn building_shell_capability_guards_all_typed_shapes_and_retained_ledgers() {
    let capability = "building_shell_v1";
    for kind in ["wall_path", "building_roof", "stair_flights"] {
        let params = crate::schema::contracts()[kind]["example"]["parameters"]["params"].clone();
        let direct = Command::Operation {
            operation: serde_json::from_value(
                serde_json::json!({"kind":kind,"parameters":{"params":params}}),
            )
            .unwrap(),
            output_prefix: None,
        };
        let program = building_program(kind);
        let mut nested = program.clone();
        nested.steps = vec![program::Step {
            name: "body".into(),
            action: program::Action::Body {
                steps: program.steps.clone(),
                outputs: Default::default(),
            },
        }];
        for command in [
            direct,
            Command::DefineProgram {
                program: program.clone(),
            },
            Command::DefineProgram {
                program: nested.clone(),
            },
        ] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                match location {
                    0 => state.history[0].commands = vec![command.clone()],
                    1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                    _ => {
                        state.history.clear();
                        state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                    }
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} request location{location}"
                );
            }
        }
        for definition in [program, nested] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                let program = Some(program::ProgramState {
                    definition: definition.clone(),
                    base: PolyMesh::default(),
                });
                match location {
                    0 => state.content.program = program,
                    1 => state.history[0].before.program = program,
                    _ => state.history[0].after.program = program,
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} program location{location}"
                );
            }
        }
    }
}

#[test]
fn building_shell_capability_guard_retains_undone_branched_program_requests() {
    for kind in ["wall_path", "building_roof", "stair_flights"] {
        let mut doc = Document::new(PolyMesh::default()).unwrap();
        doc.apply_commands(
            "site",
            vec![Command::DefineProgram {
                program: building_program(kind),
            }],
            &mut Reference,
        )
        .unwrap();
        doc.undo().unwrap();
        doc.apply(
            "branch",
            vec![Operation::Primitive(mesh_model::Primitive::Box {
                size: [2.; 3],
            })],
            &mut Reference,
        )
        .unwrap();
        assert!(doc.state.history.iter().all(|e| !uses_building_shell(e)));
        assert!(uses_building_shell(doc.state.requests.get("site").unwrap()));
        let archived = Document::from_json(&doc.to_current_json().unwrap()).unwrap();
        assert!(matches!(
            archived.lookup_receipt("site", &[]),
            Err(DocumentError::RequestRetired)
        ));
        assert_eq!(archived.retired_request_count(), 2);
        let mut state = doc.state;
        state.capabilities = capabilities_before("building_shell_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("building_shell_v1")
        );
    }
}

fn vegetation_program(kind: &str) -> program::Program {
    serde_json::from_value(serde_json::json!({"version":1,"parameters":{},"steps":[{
        "name":"building", "action":{"kind":kind,"params":crate::schema::contracts()[kind]["example"]["parameters"]["params"]}
    }]})).unwrap()
}
#[test]
fn vegetation_capability_guards_all_typed_shapes_and_retained_ledgers() {
    let capability = "vegetation_v1";
    for kind in ["branch_network", "leaf_blade", "frond", "root_flare"] {
        let params = crate::schema::contracts()[kind]["example"]["parameters"]["params"].clone();
        let direct = Command::Operation {
            operation: serde_json::from_value(
                serde_json::json!({"kind":kind,"parameters":{"params":params}}),
            )
            .unwrap(),
            output_prefix: None,
        };
        let program = vegetation_program(kind);
        let mut nested = program.clone();
        nested.steps = vec![program::Step {
            name: "body".into(),
            action: program::Action::Body {
                steps: program.steps.clone(),
                outputs: Default::default(),
            },
        }];
        for command in [
            direct,
            Command::DefineProgram {
                program: program.clone(),
            },
            Command::DefineProgram {
                program: nested.clone(),
            },
        ] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                match location {
                    0 => state.history[0].commands = vec![command.clone()],
                    1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                    _ => {
                        state.history.clear();
                        state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                    }
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} request location{location}"
                );
            }
        }
        for definition in [program, nested] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                let program = Some(program::ProgramState {
                    definition: definition.clone(),
                    base: PolyMesh::default(),
                });
                match location {
                    0 => state.content.program = program,
                    1 => state.history[0].before.program = program,
                    _ => state.history[0].after.program = program,
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} program location{location}"
                );
            }
        }
    }
}

#[test]
fn vegetation_capability_guard_retains_undone_branched_program_requests() {
    for kind in ["branch_network", "leaf_blade", "frond", "root_flare"] {
        let mut doc = Document::new(PolyMesh::default()).unwrap();
        doc.apply_commands(
            "site",
            vec![Command::DefineProgram {
                program: vegetation_program(kind),
            }],
            &mut Reference,
        )
        .unwrap();
        doc.undo().unwrap();
        doc.apply(
            "branch",
            vec![Operation::Primitive(mesh_model::Primitive::Box {
                size: [2.; 3],
            })],
            &mut Reference,
        )
        .unwrap();
        assert!(doc.state.history.iter().all(|e| !uses_vegetation(e)));
        assert!(uses_vegetation(doc.state.requests.get("site").unwrap()));
        let archived = Document::from_json(&doc.to_current_json().unwrap()).unwrap();
        assert!(matches!(
            archived.lookup_receipt("site", &[]),
            Err(DocumentError::RequestRetired)
        ));
        assert_eq!(archived.retired_request_count(), 2);
        let mut state = doc.state;
        state.capabilities = capabilities_before("vegetation_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("vegetation_v1")
        );
    }
}

#[test]
fn composable_plants_capability_guards_all_typed_shapes_and_retained_ledgers() {
    let capability = "composable_plants_v1";
    for kind in ["branch_graph", "shaped_leaf", "plant_rosette"] {
        let params = crate::schema::contracts()[kind]["example"]["parameters"]["params"].clone();
        let direct = Command::Operation {
            operation: serde_json::from_value(
                serde_json::json!({"kind":kind,"parameters":{"params":params}}),
            )
            .unwrap(),
            output_prefix: None,
        };
        let program = vegetation_program(kind);
        let mut nested = program.clone();
        nested.steps = vec![program::Step {
            name: "body".into(),
            action: program::Action::Body {
                steps: program.steps.clone(),
                outputs: Default::default(),
            },
        }];
        for command in [
            direct,
            Command::DefineProgram {
                program: program.clone(),
            },
            Command::DefineProgram {
                program: nested.clone(),
            },
        ] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                match location {
                    0 => state.history[0].commands = vec![command.clone()],
                    1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                    _ => {
                        state.history.clear();
                        state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                    }
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} request location{location}"
                );
            }
        }
        for definition in [program, nested] {
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                let program = Some(program::ProgramState {
                    definition: definition.clone(),
                    base: PolyMesh::default(),
                });
                match location {
                    0 => state.content.program = program,
                    1 => state.history[0].before.program = program,
                    _ => state.history[0].after.program = program,
                }
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains(capability),
                    "{kind} program location{location}"
                );
            }
        }
    }
}

#[test]
fn composable_plants_capability_guard_retains_undone_branched_program_requests() {
    for kind in ["branch_graph", "shaped_leaf", "plant_rosette"] {
        let mut doc = Document::new(PolyMesh::default()).unwrap();
        doc.apply_commands(
            "site",
            vec![Command::DefineProgram {
                program: vegetation_program(kind),
            }],
            &mut Reference,
        )
        .unwrap();
        doc.undo().unwrap();
        doc.apply(
            "branch",
            vec![Operation::Primitive(mesh_model::Primitive::Box {
                size: [2.; 3],
            })],
            &mut Reference,
        )
        .unwrap();
        assert!(doc.state.history.iter().all(|e| !uses_composable_plants(e)));
        assert!(uses_composable_plants(
            doc.state.requests.get("site").unwrap()
        ));
        let archived = Document::from_json(&doc.to_current_json().unwrap()).unwrap();
        assert!(matches!(
            archived.lookup_receipt("site", &[]),
            Err(DocumentError::RequestRetired)
        ));
        assert_eq!(archived.retired_request_count(), 2);
        let mut state = doc.state;
        state.capabilities = capabilities_before("composable_plants_v1");
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("composable_plants_v1")
        );
    }
}

fn reusable_resource_program() -> program::Program {
    serde_json::from_value(serde_json::json!({
        "version": 1, "parameters": {}, "steps": [
            {"name":"path", "action": crate::schema::program_resource_contracts()["define_curve"]["example"]},
            {"name":"section", "action": crate::schema::program_resource_contracts()["define_profile"]["example"]},
            {"name":"tube", "action": crate::schema::program_resource_contracts()["sweep_resources"]["example"]}
        ]
    })).unwrap()
}
#[test]
fn reusable_resources_capability_guards_definitions_consumers_and_all_ledgers() {
    let capability = "reusable_resources_v1";
    for kind in [
        "define_curve",
        "define_profile",
        "sweep_resources",
        "append_profile_resource",
    ] {
        let action = serde_json::from_value(
            crate::schema::program_resource_contracts()[kind]["example"].clone(),
        )
        .unwrap();
        let mut p = reusable_resource_program();
        p.steps = vec![program::Step {
            name: "resource".into(),
            action,
        }];
        let mut nested = p.clone();
        nested.steps = vec![program::Step {
            name: "body".into(),
            action: program::Action::Body {
                steps: p.steps.clone(),
                outputs: Default::default(),
            },
        }];
        for definition in [p, nested] {
            for location in 0..6 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                let saved = Some(program::ProgramState {
                    definition: definition.clone(),
                    base: PolyMesh::default(),
                });
                let command = Command::DefineProgram {
                    program: definition.clone(),
                };
                match location {
                    0 => state.content.program = saved,
                    1 => state.history[0].before.program = saved,
                    2 => state.history[0].after.program = saved,
                    3 => state.history[0].commands = vec![command],
                    4 => state.requests.get_mut("box").unwrap().commands = vec![command],
                    _ => {
                        state.history.clear();
                        state.requests.get_mut("box").unwrap().commands = vec![command];
                    }
                }
                let error = Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string();
                assert!(
                    error.contains(capability),
                    "{kind} location{location}: {error}"
                );
            }
        }
    }
}
#[test]
fn reusable_resources_capability_guards_abandoned_requests() {
    let mut doc = Document::new(PolyMesh::default()).unwrap();
    doc.apply_commands(
        "resources",
        vec![Command::DefineProgram {
            program: reusable_resource_program(),
        }],
        &mut Reference,
    )
    .unwrap();
    doc.undo().unwrap();
    doc.apply(
        "branch",
        vec![Operation::Primitive(mesh_model::Primitive::Box {
            size: [2.; 3],
        })],
        &mut Reference,
    )
    .unwrap();
    assert!(
        doc.state
            .history
            .iter()
            .all(|e| !uses_reusable_resources(e))
    );
    assert!(uses_reusable_resources(
        doc.state.requests.get("resources").unwrap()
    ));
    let current = Document::from_json(&doc.to_current_json().unwrap()).unwrap();
    assert!(matches!(
        current.lookup_receipt("resources", &[]),
        Err(DocumentError::RequestRetired)
    ));
    let mut state = doc.state;
    state.capabilities = capabilities_before("reusable_resources_v1");
    assert!(
        Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string()
            .contains("reusable_resources_v1")
    );
}

fn curve_driven_program() -> program::Program {
    let mut p = reusable_resource_program();
    p.steps.insert(
        1,
        program::Step {
            name: "reversed".into(),
            action: program::Action::DeriveCurve {
                curve: "path".into(),
                edit: crate::program_resources::CurveEdit::Reverse {},
            },
        },
    );
    p
}
#[test]
fn curve_driven_capability_guards_all_forms_and_ledgers() {
    let capability = "curve_driven_modeling_v1";
    let mut commands = vec![Command::Operation {
        operation: serde_json::from_value(
            crate::schema::contracts()["closed_curve_sweep"]["example"].clone(),
        )
        .unwrap(),
        output_prefix: None,
    }];
    for kind in [
        "define_closed_curve",
        "derive_curve",
        "closed_sweep_resources",
        "loft_resources",
        "curve_repeat_resource",
    ] {
        let mut p = curve_driven_program();
        let wire = crate::schema::program_resource_contracts()[kind]["example"].clone();
        let action = if kind == "curve_repeat_resource" {
            serde_json::from_value(serde_json::json!({"kind":"edit","target":{
                "source":{"kind":"output","step":"tube","role":"faces"},"entity_kind":"face","min_count":1,"max_count":64
            },"operation":wire})).unwrap()
        } else {
            serde_json::from_value(wire).unwrap()
        };
        p.steps = vec![program::Step {
            name: "new_feature".into(),
            action,
        }];
        let mut nested = p.clone();
        nested.steps = vec![program::Step {
            name: "body".into(),
            action: program::Action::Body {
                steps: p.steps.clone(),
                outputs: Default::default(),
            },
        }];
        for definition in [p, nested] {
            commands.push(Command::DefineProgram {
                program: definition.clone(),
            });
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                let saved = Some(program::ProgramState {
                    definition: definition.clone(),
                    base: PolyMesh::default(),
                });
                match location {
                    0 => state.content.program = saved,
                    1 => state.history[0].before.program = saved,
                    _ => state.history[0].after.program = saved,
                }
                let error = Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string();
                assert!(
                    error.contains(capability),
                    "{kind} content{location}: {error}"
                );
            }
        }
    }
    for command in commands {
        for location in 0..3 {
            let mut state = checkpoint();
            state.capabilities = capabilities_before(capability);
            match location {
                0 => state.history[0].commands = vec![command.clone()],
                1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                _ => {
                    state.history.clear();
                    state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                }
            }
            let error = Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(capability), "ledger{location}: {error}");
        }
    }
}
#[test]
fn curve_driven_capability_retains_abandoned_requests() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "curves",
        vec![Command::DefineProgram {
            program: curve_driven_program(),
        }],
        &mut Reference,
    )
    .unwrap();
    d.undo().unwrap();
    d.apply(
        "branch",
        vec![Operation::Primitive(mesh_model::Primitive::Box {
            size: [1.; 3],
        })],
        &mut Reference,
    )
    .unwrap();
    assert!(d.state.history.iter().all(|h| !uses_curve_driven(h)));
    assert!(uses_curve_driven(d.state.requests.get("curves").unwrap()));
    let saved = Document::from_json(&d.to_current_json().unwrap()).unwrap();
    assert!(matches!(
        saved.lookup_receipt("curves", &[]),
        Err(DocumentError::RequestRetired)
    ));
    let mut state = d.state;
    state.capabilities = capabilities_before("curve_driven_modeling_v1");
    assert!(
        Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string()
            .contains("curve_driven_modeling_v1")
    );
}

#[test]
fn path_shaping_capability_guards_forms_and_all_ledgers() {
    let capability = "path_shaping_v1";
    let mut commands = Vec::new();
    for kind in ["path_deform", "open_path_sweep"] {
        let operation =
            serde_json::from_value(crate::schema::contracts()[kind]["example"].clone()).unwrap();
        commands.push(Command::Operation {
            operation,
            output_prefix: None,
        });
    }
    for kind in [
        "define_path",
        "sample_curve_path",
        "derive_path",
        "join_paths",
        "sweep_path_resources",
        "path_repeat_resource",
        "path_deform_resource",
    ] {
        let wire = crate::schema::program_resource_contracts()[kind]["example"].clone();
        let action = if kind.ends_with("_resource") {
            serde_json::from_value(serde_json::json!({"kind":"edit", "target":{
                "source":{"kind":"output","step":"source","role":"faces"},
                "entity_kind":"face","min_count":1,"max_count":64
            },"operation":wire}))
            .unwrap()
        } else {
            serde_json::from_value(wire).unwrap()
        };
        let mut p = reusable_resource_program();
        p.steps = vec![program::Step {
            name: "feature".into(),
            action,
        }];
        let mut nested = p.clone();
        nested.steps = vec![program::Step {
            name: "body".into(),
            action: program::Action::Body {
                steps: p.steps.clone(),
                outputs: Default::default(),
            },
        }];
        for definition in [p, nested] {
            commands.push(Command::DefineProgram {
                program: definition.clone(),
            });
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                let saved = Some(program::ProgramState {
                    definition: definition.clone(),
                    base: PolyMesh::default(),
                });
                match location {
                    0 => state.content.program = saved,
                    1 => state.history[0].before.program = saved,
                    _ => state.history[0].after.program = saved,
                }
                let error = Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string();
                assert!(
                    error.contains(capability),
                    "{kind} content{location}: {error}"
                );
            }
        }
    }
    for command in commands {
        for location in 0..3 {
            let mut state = checkpoint();
            state.capabilities = capabilities_before(capability);
            match location {
                0 => state.history[0].commands = vec![command.clone()],
                1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                _ => {
                    state.history.clear();
                    state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                }
            }
            let error = Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(capability), "ledger{location}: {error}");
        }
    }
}

#[test]
fn path_shaping_capability_retains_abandoned_requests() {
    let p = serde_json::from_value(serde_json::json!({"version":1,"parameters":{},"steps":[
        {"name":"path","action":crate::schema::program_resource_contracts()["define_path"]["example"]}
    ]})).unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "paths",
        vec![Command::DefineProgram { program: p }],
        &mut Reference,
    )
    .unwrap();
    d.undo().unwrap();
    d.apply(
        "branch",
        vec![Operation::Primitive(mesh_model::Primitive::Box {
            size: [1.; 3],
        })],
        &mut Reference,
    )
    .unwrap();
    assert!(d.state.history.iter().all(|h| !uses_path_shaping(h)));
    assert!(uses_path_shaping(d.state.requests.get("paths").unwrap()));
    let current = Document::from_json(&d.to_current_json().unwrap()).unwrap();
    assert!(matches!(
        current.lookup_receipt("paths", &[]),
        Err(DocumentError::RequestRetired)
    ));
    let mut state = d.state;
    state.capabilities = capabilities_before("path_shaping_v1");
    let error = Document::from_json(&with_valid_checksum(state))
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("path_shaping_v1"), "{error}");
}

#[test]
fn rail_guided_surfaces_capability_guards_forms_and_all_ledgers() {
    let capability = "rail_guided_surfaces_v1";
    let mut commands = Vec::new();
    for kind in [
        "profile_transition",
        "path_loft",
        "two_rail_sweep",
        "open_section_sweep",
    ] {
        let operation =
            serde_json::from_value(crate::schema::contracts()[kind]["example"].clone()).unwrap();
        commands.push(Command::Operation {
            operation,
            output_prefix: None,
        });
    }
    for kind in [
        "resample_profile",
        "define_open_section",
        "profile_transition_resources",
        "path_loft_resources",
        "two_rail_sweep_resources",
        "open_section_sweep_resources",
    ] {
        let wire = crate::schema::program_resource_contracts()[kind]["example"].clone();
        let action = serde_json::from_value(wire).unwrap();
        let mut p = reusable_resource_program();
        p.steps = vec![program::Step {
            name: "feature".into(),
            action,
        }];
        let mut nested = p.clone();
        nested.steps = vec![program::Step {
            name: "body".into(),
            action: program::Action::Body {
                steps: p.steps.clone(),
                outputs: Default::default(),
            },
        }];
        for definition in [p, nested] {
            commands.push(Command::DefineProgram {
                program: definition.clone(),
            });
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                let saved = Some(program::ProgramState {
                    definition: definition.clone(),
                    base: PolyMesh::default(),
                });
                match location {
                    0 => state.content.program = saved,
                    1 => state.history[0].before.program = saved,
                    _ => state.history[0].after.program = saved,
                }
                let error = Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string();
                assert!(
                    error.contains(capability),
                    "{kind} content{location}: {error}"
                );
            }
        }
    }
    for command in commands {
        for location in 0..3 {
            let mut state = checkpoint();
            state.capabilities = capabilities_before(capability);
            match location {
                0 => state.history[0].commands = vec![command.clone()],
                1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                _ => {
                    state.history.clear();
                    state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                }
            }
            let error = Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(capability), "ledger{location}: {error}");
        }
    }
}

#[test]
fn rail_guided_surfaces_capability_retains_abandoned_requests() {
    let p = serde_json::from_value(serde_json::json!({"version":1,"parameters":{},"steps":[
        {"name":"path","action":crate::schema::program_resource_contracts()["define_open_section"]["example"]}
    ]})).unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "paths",
        vec![Command::DefineProgram { program: p }],
        &mut Reference,
    )
    .unwrap();
    d.undo().unwrap();
    d.apply(
        "branch",
        vec![Operation::Primitive(mesh_model::Primitive::Box {
            size: [1.; 3],
        })],
        &mut Reference,
    )
    .unwrap();
    assert!(
        d.state
            .history
            .iter()
            .all(|h| !uses_rail_guided_surfaces(h))
    );
    assert!(uses_rail_guided_surfaces(
        d.state.requests.get("paths").unwrap()
    ));
    let current = Document::from_json(&d.to_current_json().unwrap()).unwrap();
    assert!(matches!(
        current.lookup_receipt("paths", &[]),
        Err(DocumentError::RequestRetired)
    ));
    let mut state = d.state;
    state.capabilities = capabilities_before("rail_guided_surfaces_v1");
    let error = Document::from_json(&with_valid_checksum(state))
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("rail_guided_surfaces_v1"), "{error}");
}

#[test]
fn connected_surface_capability_guards_forms_and_all_ledgers() {
    let capability = "connected_surface_modeling_v1";
    let mut commands = Vec::new();
    for kind in [
        "variable_open_sweep",
        "attached_chain_loft",
        "two_rail_sweep",
        "open_section_sweep",
    ] {
        let mut wire = crate::schema::contracts()[kind]["example"].clone();
        if matches!(kind, "two_rail_sweep" | "open_section_sweep") {
            wire["parameters"]["params"]["topology"] = serde_json::json!("quads");
        }
        commands.push(Command::Operation {
            operation: serde_json::from_value(wire).unwrap(),
            output_prefix: None,
        });
    }
    commands.push(Command::ApplyToSelection {
        name: "first".into(),
        operation: SelectionOperation::AttachedChainLoft {
            second: "second".into(),
            params: mesh_model::AttachedChainLoftParams {
                sections: vec![],
                segments_per_span: 1,
            },
        },
        output_prefix: None,
    });
    let target = serde_json::json!({"source":{"kind":"output","step":"source","role":"edges.end"},"entity_kind":"edge","min_count":1,"max_count":1});
    let mut actions = Vec::new();
    for kind in [
        "variable_open_sweep_resources",
        "two_rail_sweep_resources",
        "open_section_sweep_resources",
    ] {
        let mut wire = crate::schema::program_resource_contracts()[kind]["example"].clone();
        wire["topology"] = serde_json::json!("quads");
        actions.push(serde_json::from_value::<program::Action>(wire).unwrap());
    }
    actions.push(serde_json::from_value(serde_json::json!({"kind":"edit","target":target,"operation":{
        "kind":"attached_chain_loft","second":target,"params":{"sections":[],"segments_per_span":1}
    }})).unwrap());
    for action in actions {
        let mut program = reusable_resource_program();
        program.steps = vec![program::Step {
            name: "feature".into(),
            action,
        }];
        let mut nested = program.clone();
        nested.steps = vec![program::Step {
            name: "body".into(),
            action: program::Action::Body {
                steps: program.steps.clone(),
                outputs: Default::default(),
            },
        }];
        for definition in [program, nested] {
            commands.push(Command::DefineProgram {
                program: definition.clone(),
            });
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                let saved = Some(program::ProgramState {
                    definition: definition.clone(),
                    base: PolyMesh::default(),
                });
                match location {
                    0 => state.content.program = saved,
                    1 => state.history[0].before.program = saved,
                    _ => state.history[0].after.program = saved,
                }
                let error = Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string();
                assert!(error.contains(capability), "content{location}: {error}");
            }
        }
    }
    for command in commands {
        assert!(uses_connected_surfaces(&command));
        for location in 0..3 {
            let mut state = checkpoint();
            state.capabilities = capabilities_before(capability);
            match location {
                0 => state.history[0].commands = vec![command.clone()],
                1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                _ => {
                    state.history.clear();
                    state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                }
            }
            let error = Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(capability), "ledger{location}: {error}");
        }
    }
    for kind in ["two_rail_sweep", "open_section_sweep"] {
        let mut wire = crate::schema::contracts()[kind]["example"].clone();
        wire["parameters"]["params"]
            .as_object_mut()
            .unwrap()
            .remove("topology");
        let operation: Operation = serde_json::from_value(wire.clone()).unwrap();
        let normalized = serde_json::to_value(&operation).unwrap();
        assert!(normalized["parameters"]["params"].get("topology").is_none());
        assert_eq!(
            serde_json::from_value::<Operation>(normalized).unwrap(),
            operation
        );
        assert!(!uses_connected_surfaces(&operation));
    }
}

#[test]
fn connected_surface_capability_retains_abandoned_requests_and_legacy_triangles() {
    let mut wire = crate::schema::contracts()["two_rail_sweep"]["example"].clone();
    wire["parameters"]["params"]
        .as_object_mut()
        .unwrap()
        .remove("topology");
    let legacy: Operation = serde_json::from_value(wire.clone()).unwrap();
    let mut old = Document::new(PolyMesh::default()).unwrap();
    old.apply("legacy", vec![legacy], &mut Reference).unwrap();
    let mut state =
        serde_json::from_value::<Checkpoint>(serde_json::to_value(&old.state).unwrap()).unwrap();
    state.capabilities = capabilities_before("connected_surface_modeling_v1");
    assert_eq!(
        Document::from_json(&with_valid_checksum(state))
            .unwrap()
            .content(),
        old.content()
    );
    wire["parameters"]["params"]["topology"] = serde_json::json!("quads");
    let operation = serde_json::from_value(wire).unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply("quads", vec![operation], &mut Reference).unwrap();
    d.undo().unwrap();
    d.apply(
        "branch",
        vec![Operation::Primitive(mesh_model::Primitive::Box {
            size: [1.; 3],
        })],
        &mut Reference,
    )
    .unwrap();
    assert!(d.state.history.iter().all(|h| !uses_connected_surfaces(h)));
    assert!(uses_connected_surfaces(
        d.state.requests.get("quads").unwrap()
    ));
    let current = Document::from_json(&d.to_current_json().unwrap()).unwrap();
    assert!(matches!(
        current.lookup_receipt("quads", &[]),
        Err(DocumentError::RequestRetired)
    ));
    let mut state = d.state;
    state.capabilities = capabilities_before("connected_surface_modeling_v1");
    let error = Document::from_json(&with_valid_checksum(state))
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("connected_surface_modeling_v1"), "{error}");
}
