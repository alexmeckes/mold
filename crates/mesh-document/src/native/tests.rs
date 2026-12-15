use super::*;
use crate::*;
use serde_json::json;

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
            "remesh_quality_v1",
            "vertex_path_modeling_v1",
            "physical_triangle_refinement_v1",
            "surface_triangle_cutting_v1",
            "local_topology_cleanup_v1",
            "set_vertex_positions_v1",
            "sampled_surface_expressions_v1",
            "indexed_surface_v1",
            "separable_height_grid_v1",
            "plane_capped_profile_v1",
            "plane_capped_profile_quality_ears_v1",
            "rounded_box_v1",
            "quad_sphere_v1",
            "spherical_cap_v1",
            "superellipse_profiles_v1",
            "helix_paths_v1",
            "circular_arc_paths_v1",
            "preserve_face_boundary_v1",
            "preserve_face_attributes_v1",
            "sampled_open_sweep_tangents_v1",
            "analytic_arc_sweep_frames_v1",
            "catenary_paths_v1",
            "logical_face_normals_v1",
            "station_index_sweep_uv_v1",
            "path_simplification_v1",
            "clothoid_paths_v1",
            "sweep_station_tangents_v1",
            "analytic_arc_station_frames_v1",
            "cyclic_profile_quad_row_v1",
            "edge_path_sweep_v1",
            "mirror_weld_v1",
            "cap_boundary_region_v1",
            "stitch_boundary_loops_v1",
            "plane_trim_v1",
            "extrude_section_v1",
            "shell_holed_sheet_v1",
            "parting_cut_v1",
            "extrude_perforated_region_v1",
            "inset_perforated_surface_region_v1",
            "attributed_boolean_solid_v1",
            "copy_face_region_v1",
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
fn native_audit_reuse_preserves_diagnostics_for_history_with_matching_geometry() {
    let mut state = checkpoint();
    // The current mesh has already passed the contact audit when recovery checks
    // this history row. Its geometry is identical, but a corner attribute is corrupt.
    let old = &mut state.history[0].after.mesh;
    old.faces
        .values_mut()
        .next()
        .unwrap()
        .corner_uvs
        .pop()
        .unwrap();
    let uncached = Document {
        query_index: Default::default(),
        identity: NEXT_DOCUMENT.fetch_add(1, Ordering::Relaxed),
        state: state.clone(),
    };
    let expected = uncached.check().unwrap_err().to_string();
    let invalid_attribute = model(mesh_model::validate(&state.history[0].after.mesh))
        .unwrap_err()
        .to_string();
    assert_eq!(expected, invalid_attribute);
    let reopened = Document::from_json(&with_valid_checksum(state));
    assert_eq!(reopened.err().unwrap().to_string(), expected);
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
        "straighten_planar_uv",
        "unfold_uv_strip",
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
fn compact_full_checkpoint_preserves_history_cursor_receipts_and_native_envelope() {
    let mut doc = Document::new(PolyMesh::default()).unwrap();
    let box_command = Command::Operation {
        operation: Operation::Primitive(mesh_model::Primitive::Box { size: [2.; 3] }),
        output_prefix: None,
    };
    doc.apply_commands("box", vec![box_command.clone()], &mut Reference)
        .unwrap();
    let mark = Command::SetSelection {
        name: "marked faces".into(),
        selection: Selection::faces(doc.mesh().faces.keys().copied()),
    };
    doc.apply_commands("mark", vec![mark.clone()], &mut Reference)
        .unwrap();
    doc.undo().unwrap();
    let pretty = doc.to_json().unwrap();
    let compact = doc.to_compact_json().unwrap();
    assert!(compact.len() < pretty.len());
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&compact).unwrap(),
        serde_json::from_str::<serde_json::Value>(&pretty).unwrap()
    );
    assert_eq!(doc.to_json().unwrap(), pretty);
    let mut reopened = Document::from_json(&compact).unwrap();
    assert_eq!(reopened.to_json().unwrap(), pretty);
    assert!(reopened.can_undo() && reopened.can_redo());
    assert_eq!(reopened.history_cursor(), 1);
    assert_eq!(reopened.history_base_revision(), None);
    assert_eq!(reopened.retired_request_count(), 0);
    for (id, command) in [("box", &box_command), ("mark", &mark)] {
        assert!(
            reopened
                .lookup_receipt(id, std::slice::from_ref(command))
                .unwrap()
                .unwrap()
                .replayed
        );
    }
    assert!(matches!(
        reopened.lookup_receipt("box", std::slice::from_ref(&mark)),
        Err(DocumentError::RequestConflict)
    ));
    reopened.redo().unwrap();
    assert!(reopened.content().selections.contains_key("marked faces"));
    reopened.undo().unwrap();
    assert_eq!(reopened.content(), doc.content());
    reopened.undo().unwrap();
    assert!(reopened.mesh().vertices.is_empty());
    reopened.redo().unwrap();
    assert_eq!(reopened.content(), doc.content());
}

#[test]
fn compact_full_checkpoint_keeps_migrations_structural_checks_and_atomic_size_bound() {
    let mut state = checkpoint();
    let expected = serde_json::to_value(&state).unwrap();
    state.capabilities.truncate(BASE_CAPABILITIES.len());
    // Historical compact envelopes already use the released JSON format.
    let mut doc = Document::from_json(&with_valid_checksum(state)).unwrap();
    assert_eq!(serde_json::to_value(&doc.state).unwrap(), expected);
    let compact = doc.to_compact_json().unwrap();
    assert_eq!(
        Document::from_json(&compact).unwrap().to_json().unwrap(),
        doc.to_json().unwrap()
    );
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/local")
        .join(format!(
            "save-compact-test-{}-{}",
            std::process::id(),
            NEXT_DOCUMENT.fetch_add(1, Ordering::Relaxed)
        ));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("full.native.json");
    std::fs::write(&path, "old file").unwrap();
    doc.save_compact(&path).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), compact);
    assert_eq!(Document::load(&path).unwrap().id(), doc.id());
    assert!(doc.save_compact(path.join("invalid-child")).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), compact);
    // Invalid live state must fail before touching an existing destination.
    doc.state.cursor = usize::MAX;
    assert!(doc.save_compact(&path).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), compact);
    assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 1);
    // Sparse oversize input checks the actual 64 MiB guard without allocating
    // a giant parsed document or relaxing any structural/work bounds.
    let oversize = directory.join("oversize.native.json");
    std::fs::File::create(&oversize)
        .unwrap()
        .set_len(MAX_FILE_BYTES + 1)
        .unwrap();
    assert!(
        Document::load(&oversize)
            .err()
            .unwrap()
            .to_string()
            .contains("checkpoint exceeds 64 MiB bound")
    );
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

#[test]
fn quality_remesh_capability_detects_direct_selection_and_program_envelopes() {
    for kind in ["remesh_triangles", "remesh_density"] {
        let operation = serde_json::json!({"kind":kind,"params":{"quality":{"edge_flips":true}}});
        for value in [
            serde_json::json!({"kind":kind,"parameters":{"params":{"quality":{"edge_flips":true}}}}),
            operation.clone(),
            serde_json::json!({"commands":[{"operation":operation.clone()}]}),
            serde_json::json!({"steps":[{"action":{"operation":operation}}]}),
        ] {
            assert!(uses_remesh_quality(&value));
        }
        assert!(!uses_remesh_quality(
            &serde_json::json!({"kind":kind,"params":{}})
        ));
        assert!(!uses_remesh_quality(
            &serde_json::json!({"kind":kind,"params":{"quality":null}})
        ));
    }
}

#[test]
fn explicit_surface_primitive_capabilities_distinguish_historical_operations() {
    use serde_json::json;
    assert!(!uses_vertex_paths(
        &json!({"kind":"knife_path","points":[[0,0,0],[1,1,0]]})
    ));
    assert!(!uses_physical_refinement(
        &json!({"kind":"subdivide_faces","segments":2})
    ));
    for kind in ["knife_vertex_path", "connect_vertex_path"] {
        let body = json!({"steps":[{"action":{"kind":"body","steps":[{"action":{"kind":"edit","operation":{"kind":kind}}}]}}]});
        assert!(uses_vertex_paths(&body));
        assert!(!uses_physical_refinement(&body));
    }
    assert!(uses_physical_refinement(
        &json!({"commands":[{"operation":{"kind":"subdivide_surface_faces","parameters":{"segments":2}}}]})
    ));

    // A later branch can retire the history entry while retaining replay data.
    let mut document = Document::new(PolyMesh::default()).unwrap();
    document
        .apply(
            "plane",
            vec![Operation::Primitive(mesh_model::Primitive::Plane {
                size: [2.; 2],
            })],
            &mut Reference,
        )
        .unwrap();
    let face = *document.mesh().faces.keys().next().unwrap();
    let vertices = document.mesh().faces[&face].vertices.clone();
    document
        .apply(
            "path",
            vec![Operation::ConnectVertexPath {
                faces: vec![face],
                vertices: vec![vertices[0], vertices[2]],
            }],
            &mut Reference,
        )
        .unwrap();
    document.undo().unwrap();
    document
        .apply(
            "branch",
            vec![Operation::SetMaterial {
                faces: vec![face],
                material: 3,
            }],
            &mut Reference,
        )
        .unwrap();
    assert!(
        document
            .state
            .history
            .iter()
            .all(|entry| !uses_vertex_paths(entry))
    );
    assert!(uses_vertex_paths(
        document.state.requests.get("path").unwrap()
    ));
    let mut state = document.state;
    state.capabilities = capabilities_before("vertex_path_modeling_v1");
    let error = Document::from_json(&with_valid_checksum(state))
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("vertex_path_modeling_v1"), "{error}");
}

#[test]
fn surface_triangle_cutting_capability_guards_api_shapes_and_all_ledgers() {
    let capability = "surface_triangle_cutting_v1";
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before(capability);
    assert!(Document::from_json(&with_valid_checksum(clean)).is_ok());
    for kind in [
        "split_surface_edges",
        "knife_surface_path",
        "cut_surface_loop",
    ] {
        let (entity_kind, data, direct_data) = if kind == "split_surface_edges" {
            (
                "edge",
                json!({"fractions":[0.5]}),
                json!({"edges":[],"fractions":[0.5]}),
            )
        } else {
            (
                "face",
                json!({"points":[[0,0,0],[1,0,0]]}),
                json!({"faces":[],"points":[[0,0,0],[1,0,0]]}),
            )
        };
        let target = json!({"source":{"kind":"output","step":"source","role":"faces"},"entity_kind":entity_kind,"min_count":1,"max_count":1});
        let mut edit = data.clone();
        edit["kind"] = json!(kind);
        let definition: program::Program = serde_json::from_value(json!({
            "version":1,"parameters":{},"steps":[{"name":"cut","action":{"kind":"edit","target":target,"operation":edit}}]
        })).unwrap();
        let commands: Vec<Command> = vec![
            serde_json::from_value(
                json!({"command":"operation","operation":{"kind":kind,"parameters":direct_data}}),
            )
            .unwrap(),
            serde_json::from_value(
                json!({"command":"apply_to_selection","name":"surface","operation":edit}),
            )
            .unwrap(),
            serde_json::from_value(
                json!({"command":"apply_to_target","target":target,"operation":edit}),
            )
            .unwrap(),
            Command::DefineProgram {
                program: definition.clone(),
            },
            Command::ReplaceProgram {
                program: definition.clone(),
            },
        ];
        // Capability checks precede semantic replay: deliberately invalid geometry
        // isolates the capability guard from each operation's modeling validation.
        for command in commands {
            for location in 0..5 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                let program = Some(program::ProgramState {
                    definition: definition.clone(),
                    base: PolyMesh::default(),
                });
                match location {
                    0 => state.content.program = program,
                    1 => state.history[0].before.program = program,
                    2 => state.history[0].after.program = program,
                    3 => state.history[0].commands = vec![command.clone()],
                    4 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                    _ => unreachable!(),
                }
                let error = Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap();
                assert!(
                    error.to_string().contains(capability),
                    "{kind} location {location}: {error}"
                );
            }
        }
    }
}

#[test]
fn local_topology_cleanup_capability_guards_all_forms_and_retained_ledgers() {
    let capability = "local_topology_cleanup_v1";
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before(capability);
    assert!(Document::from_json(&with_valid_checksum(clean)).is_ok());
    for kind in ["collapse_edge_to", "rotate_triangle_edge"] {
        let data = if kind == "collapse_edge_to" {
            json!({"target":{"kind":"position","position":[0,0,0]},"max_displacement":1})
        } else {
            json!({"max_deviation":0.1,"max_normal_angle_degrees":30})
        };
        let target = json!({"source":{"kind":"output","step":"source","role":"edges"},"entity_kind":"edge","min_count":1,"max_count":1});
        let mut edit = data.clone();
        edit["kind"] = json!(kind);
        let mut direct_data = data;
        direct_data["edge"] = json!(1);
        let definition: program::Program = serde_json::from_value(json!({"version":1,"parameters":{},"steps":[{"name":"cleanup","action":{"kind":"edit","target":target,"operation":edit}}]})).unwrap();
        let commands: Vec<Command> = vec![
            serde_json::from_value(
                json!({"command":"operation","operation":{"kind":kind,"parameters":direct_data}}),
            )
            .unwrap(),
            serde_json::from_value(
                json!({"command":"apply_to_selection","name":"edge","operation":edit}),
            )
            .unwrap(),
            serde_json::from_value(
                json!({"command":"apply_to_target","target":target,"operation":edit}),
            )
            .unwrap(),
            Command::DefineProgram {
                program: definition.clone(),
            },
            Command::ReplaceProgram {
                program: definition.clone(),
            },
        ];
        // These deliberately invalid requests establish that missing capability
        // rejects before geometry replay, across current/history/request branches.
        for command in commands {
            assert!(uses_local_topology_cleanup(&command));
            for location in 0..6 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                let program = Some(program::ProgramState {
                    definition: definition.clone(),
                    base: PolyMesh::default(),
                });
                match location {
                    0 => state.content.program = program,
                    1 => state.history[0].before.program = program,
                    2 => state.history[0].after.program = program,
                    3 => state.history[0].commands = vec![command.clone()],
                    4 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                    5 => {
                        state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                        state.history.clear();
                        state.cursor = 0;
                    }
                    _ => unreachable!(),
                }
                let error = Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string();
                assert!(
                    error.contains(capability),
                    "{kind}, location {location}: {error}"
                );
            }
        }
    }
    for operation in [
        Operation::EdgeCollapse {
            edge: mesh_model::EdgeId(1),
        },
        Operation::EdgeFlip {
            edge: mesh_model::EdgeId(1),
        },
        Operation::MergeVertices {
            vertices: vec![],
            target: mesh_model::merge_vertices::Target::Position { position: [0.; 3] },
        },
    ] {
        assert!(!uses_local_topology_cleanup(&operation));
    }
}

#[test]
fn vertex_position_capability_guards_history_and_retained_request_branches() {
    let capability = "set_vertex_positions_v1";
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before(capability);
    assert!(Document::from_json(&with_valid_checksum(clean)).is_ok());
    let command = Command::from(Operation::SetVertexPositions {
        updates: vec![mesh_model::VertexPositionUpdate {
            vertex: mesh_model::VertexId(1),
            position: [0.; 3],
        }],
        coordinate_bound: 10.,
        max_rounding_error: 1e-7,
    });
    assert!(command_uses_vertex_positions(&command));
    for location in 0..3 {
        let mut state = checkpoint();
        state.capabilities = capabilities_before(capability);
        match location {
            0 => state.history[0].commands = vec![command.clone()],
            1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
            2 => {
                state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                state.history.clear();
                state.cursor = 0;
            }
            _ => unreachable!(),
        }
        let error = Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains(capability), "location {location}: {error}");
    }
}

#[test]
fn sampled_surface_capability_guards_program_content_and_retained_commands() {
    let capability = "sampled_surface_expressions_v1";
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before(capability);
    assert!(Document::from_json(&with_valid_checksum(clean)).is_ok());
    let operation: Operation =
        serde_json::from_value(crate::schema::contracts()["sampled_surface"]["example"].clone())
            .unwrap();
    let command = Command::from(operation);
    assert!(command_uses_sampled_surfaces(&command));
    for location in 0..3 {
        let mut state = checkpoint();
        state.capabilities = capabilities_before(capability);
        match location {
            0 => state.history[0].commands = vec![command.clone()],
            1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
            2 => {
                state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                state.history.clear();
                state.cursor = 0;
            }
            _ => unreachable!(),
        }
        let error = Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains(capability), "location {location}: {error}");
    }
    let definition:program::Program=serde_json::from_value(serde_json::json!({"version":1,"parameters":{},"steps":[{"name":"surface","action":{"kind":"sampled_surface","params":serde_json::to_value(&command).unwrap()["operation"]["parameters"]["params"].clone()}}]})).unwrap();
    assert!(program_uses_sampled_surfaces(&definition));
    let nested = program::Action::Body {
        steps: definition.steps.clone(),
        outputs: BTreeMap::new(),
    };
    assert!(action_uses_sampled_surfaces(&nested));
    let mut state = checkpoint();
    state.capabilities = capabilities_before(capability);
    state.content.program = Some(program::ProgramState {
        definition,
        base: PolyMesh::default(),
    });
    let error = Document::from_json(&with_valid_checksum(state))
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains(capability), "{error}");
}

#[test]
fn indexed_surface_capability_guards_program_content_and_retained_commands() {
    let capability = "indexed_surface_v1";
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before(capability);
    assert!(Document::from_json(&with_valid_checksum(clean)).is_ok());
    let operation: Operation =
        serde_json::from_value(crate::schema::contracts()["indexed_surface"]["example"].clone())
            .unwrap();
    let command = Command::from(operation);
    assert!(command_uses_indexed_surfaces(&command));
    for location in 0..3 {
        let mut state = checkpoint();
        state.capabilities = capabilities_before(capability);
        match location {
            0 => state.history[0].commands = vec![command.clone()],
            1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
            2 => {
                state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                state.history.clear();
                state.cursor = 0;
            }
            _ => unreachable!(),
        }
        let error = Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains(capability), "location {location}: {error}");
    }
    let definition:program::Program=serde_json::from_value(serde_json::json!({"version":1,"parameters":{},"steps":[{"name":"surface","action":{"kind":"indexed_surface","params":serde_json::to_value(&command).unwrap()["operation"]["parameters"]["params"].clone()}}]})).unwrap();
    assert!(program_uses_indexed_surfaces(&definition));
    let nested = program::Action::Body {
        steps: definition.steps.clone(),
        outputs: BTreeMap::new(),
    };
    assert!(action_uses_indexed_surfaces(&nested));
    for location in 0..3 {
        let mut state = checkpoint();
        state.capabilities = capabilities_before(capability);
        let retained = Some(program::ProgramState {
            definition: definition.clone(),
            base: PolyMesh::default(),
        });
        match location {
            0 => state.content.program = retained,
            1 => state.history[0].before.program = retained,
            2 => state.history[0].after.program = retained,
            _ => unreachable!(),
        }
        let error = Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string();
        assert!(
            error.contains(capability),
            "content location {location}: {error}"
        );
    }
}

fn dimension_target_fixture() -> DimensionTarget {
    DimensionTarget {
        revision: 0,
        target: json!({"kind":"simple_prism","expected":{"width":2.25},"notes":"data only"})
            .as_object()
            .unwrap()
            .clone(),
    }
}

#[test]
fn embedded_checkpoint_value_preserves_ordinary_pretty_encoding() {
    let mut doc = Document::new(PolyMesh::default()).unwrap();
    let mut target = dimension_target_fixture();
    target.target.insert(
        "numbers".into(),
        json!([
            -0.0,
            0.0,
            f64::MIN_POSITIVE,
            f64::from_bits(1),
            f64::MAX,
            1.0000000000000002,
            u64::MAX,
            i64::MIN
        ]),
    );
    target.target.insert("escaped".into(), json!("é\n\t\"\\"));
    doc.state.dimension_target = Some(target);
    let pretty = doc.to_json().unwrap();
    let embedded = doc.embedded_checkpoint_value().unwrap();
    assert_eq!(serde_json::to_string_pretty(&embedded).unwrap(), pretty);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&pretty).unwrap(),
        embedded
    );
    assert_eq!(
        embedded["payload"]["dimension_target"]["target"]["numbers"][0]
            .as_f64()
            .unwrap()
            .to_bits(),
        (-0.0f64).to_bits()
    );
    doc.state.next_id = 0;
    assert_eq!(
        doc.embedded_checkpoint_value().unwrap_err().to_string(),
        doc.to_json().unwrap_err().to_string()
    );
}

#[test]
fn embedded_checkpoint_pretty_size_guard_counts_exact_encoded_bytes() {
    for value in [
        json!({}),
        json!({"x":["é\n\t\"\\", -0.0, u64::MAX]}),
        json!([[[0]]]),
    ] {
        let size = serde_json::to_string_pretty(&value).unwrap().len() as u64;
        check_pretty_size(&value, size).unwrap();
        check_pretty_size(&value, size + 1).unwrap();
        assert!(matches!(
            check_pretty_size(&value, size - 1),
            Err(DocumentError::Invalid(message)) if message == "checkpoint exceeds 64 MiB bound"
        ));
    }
}

#[test]
fn dimension_target_saved_copy_retains_history_replay_and_stale_stamp() {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/local")
        .join(format!(
            "dimension-target-native-{}-{}",
            std::process::id(),
            NEXT_DOCUMENT.fetch_add(1, Ordering::Relaxed)
        ));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("target.native.json");
    let mut doc = Document::from_json(&with_valid_checksum(checkpoint())).unwrap();
    doc.undo().unwrap();
    let original = doc.to_json().unwrap();
    let target = dimension_target_fixture().target;
    assert!(!original.contains("dimension_target"));
    assert!(
        doc.save_with_dimension_target(&path, doc.revision() + 1, target.clone())
            .is_err()
    );
    assert!(!path.exists());
    doc.save_with_dimension_target(&path, doc.revision(), target.clone())
        .unwrap();
    assert_eq!(doc.to_json().unwrap(), original);
    assert!(doc.dimension_target().is_none());
    let mut saved = Document::load(&path).unwrap();
    let mut expected = doc.state.clone();
    expected.dimension_target = Some(DimensionTarget {
        revision: doc.revision(),
        target: target.clone(),
    });
    assert_eq!(
        saved.to_json().unwrap(),
        Document::from_json(&with_valid_checksum(expected))
            .unwrap()
            .to_json()
            .unwrap()
    );
    assert_eq!(saved.history_cursor(), doc.history_cursor());
    assert_eq!(saved.state.requests.len(), doc.state.requests.len());
    assert!(saved.can_redo() && saved.can_undo());
    let stamp = saved.dimension_target().unwrap().revision;
    saved.redo().unwrap();
    saved.undo().unwrap();
    assert!(saved.revision() > stamp);
    for text in [
        saved.to_json().unwrap(),
        saved.to_compact_json().unwrap(),
        saved.to_current_json().unwrap(),
    ] {
        let reopened = Document::from_json(&text).unwrap();
        assert_eq!(reopened.dimension_target().unwrap().revision, stamp);
        assert_eq!(reopened.dimension_target().unwrap().target, target);
    }
    let before_replace = saved.to_json().unwrap();
    let replacement = json!({"kind":"rectangular_profile","expected":{"wall":0.125}})
        .as_object()
        .unwrap()
        .clone();
    saved
        .save_with_dimension_target(&path, saved.revision(), replacement.clone())
        .unwrap();
    assert_eq!(saved.to_json().unwrap(), before_replace);
    let replaced = Document::load(&path).unwrap();
    assert_eq!(
        replaced.dimension_target().unwrap().revision,
        saved.revision()
    );
    assert_eq!(replaced.dimension_target().unwrap().target, replacement);
    let mut expected = saved.state.clone();
    expected.dimension_target = replaced.state.dimension_target.clone();
    assert_eq!(
        replaced.to_json().unwrap(),
        Document::from_json(&with_valid_checksum(expected))
            .unwrap()
            .to_json()
            .unwrap()
    );
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn dimension_target_bounds_and_future_stamp_rejected_on_load_and_all_saves() {
    let valid = dimension_target_fixture();
    validate_dimension_target(&valid, 0).unwrap();
    let mut invalids = Vec::new();
    for kind in [json!(null), json!(3), json!("unknown")] {
        let mut target = valid.clone();
        target.target.insert("kind".into(), kind);
        invalids.push(target);
    }
    let mut future = valid.clone();
    future.revision = u64::MAX;
    invalids.push(future);
    let mut wide = valid.clone();
    wide.target
        .insert("many".into(), json!(vec![0; MAX_DIMENSION_TARGET_NODES]));
    invalids.push(wide);
    let mut deep = valid.clone();
    let mut nested = json!(0);
    for _ in 0..MAX_DIMENSION_TARGET_DEPTH {
        nested = json!([nested]);
    }
    deep.target.insert("deep".into(), nested);
    invalids.push(deep);
    let mut large = valid.clone();
    large.target.insert(
        "large".into(),
        json!("x".repeat(MAX_DIMENSION_TARGET_BYTES)),
    );
    invalids.push(large);
    for target in invalids {
        assert!(validate_dimension_target(&target, 0).is_err());
        let mut doc = Document::new(PolyMesh::default()).unwrap();
        doc.state.dimension_target = Some(target);
        assert!(Document::from_json(&with_valid_checksum(doc.state.clone())).is_err());
        assert!(doc.to_json().is_err());
        assert!(doc.to_compact_json().is_err());
        assert!(doc.to_current_json().is_err());
        assert!(
            doc.save_with_dimension_target("unused-invalid-target-path", 0, valid.target.clone())
                .is_err()
        );
    }
    let mut doc = Document::new(PolyMesh::default()).unwrap();
    doc.state.dimension_target = Some(valid);
    let mut tampered: serde_json::Value = serde_json::from_str(&doc.to_json().unwrap()).unwrap();
    tampered["payload"]["dimension_target"]["target"]["expected"]["width"] = json!(99);
    assert!(Document::from_json(&tampered.to_string()).is_err());
    tampered["payload"]["dimension_target"]["target"] = json!(null);
    assert!(Document::from_json(&tampered.to_string()).is_err());
}

#[test]
fn dimension_target_boundary_limits_and_legacy_absence_are_stable() {
    let doc = Document::new(PolyMesh::default()).unwrap();
    let original = doc.to_json().unwrap();
    let envelope: serde_json::Value = serde_json::from_str(&original).unwrap();
    assert!(envelope["payload"].get("dimension_target").is_none());
    let reopened = Document::from_json(&original).unwrap();
    assert!(reopened.dimension_target().is_none());
    assert_eq!(reopened.to_json().unwrap(), original);
    assert_eq!(checksum(&reopened.state).unwrap(), envelope["checksum"]);

    let mut target = dimension_target_fixture();
    target.target = json!({"kind":"box_union", "padding":""})
        .as_object()
        .unwrap()
        .clone();
    let overhead = serde_json::to_vec(&target.target).unwrap().len();
    target.target.insert(
        "padding".into(),
        json!("x".repeat(MAX_DIMENSION_TARGET_BYTES - overhead)),
    );
    assert_eq!(
        serde_json::to_vec(&target.target).unwrap().len(),
        MAX_DIMENSION_TARGET_BYTES
    );
    validate_dimension_target(&target, 0).unwrap();
    target.target.insert(
        "padding".into(),
        json!("x".repeat(MAX_DIMENSION_TARGET_BYTES - overhead + 1)),
    );
    assert!(validate_dimension_target(&target, 0).is_err());

    target.target =
        json!({"kind":"faceted_sections", "nodes":vec![0; MAX_DIMENSION_TARGET_NODES - 3]})
            .as_object()
            .unwrap()
            .clone();
    validate_dimension_target(&target, 0).unwrap();
    target
        .target
        .get_mut("nodes")
        .unwrap()
        .as_array_mut()
        .unwrap()
        .push(json!(0));
    assert!(validate_dimension_target(&target, 0).is_err());

    let mut nested = json!(0);
    for _ in 1..MAX_DIMENSION_TARGET_DEPTH {
        nested = json!([nested]);
    }
    target.target = json!({"kind":"rectangular_profile", "nested":nested})
        .as_object()
        .unwrap()
        .clone();
    validate_dimension_target(&target, 0).unwrap();
    let nested = target.target.remove("nested").unwrap();
    target.target.insert("nested".into(), json!([nested]));
    assert!(validate_dimension_target(&target, 0).is_err());
}

#[test]
fn separable_height_grid_capability_guards_program_content_and_retained_commands() {
    let capability = "separable_height_grid_v1";
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before(capability);
    assert!(Document::from_json(&with_valid_checksum(clean)).is_ok());
    let definition: program::Program = serde_json::from_value(serde_json::json!({"version":1,"parameters":{},"steps":[{"name":"surface","action":crate::schema::program_resource_contracts()["separable_height_grid"]["example"].clone()}]})).unwrap();
    let command = Command::DefineProgram {
        program: definition.clone(),
    };
    assert!(command_uses_separable_height_grids(&command));
    for location in 0..3 {
        let mut state = checkpoint();
        state.capabilities = capabilities_before(capability);
        match location {
            0 => state.history[0].commands = vec![command.clone()],
            1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
            2 => {
                state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                state.history.clear();
                state.cursor = 0;
            }
            _ => unreachable!(),
        }
        let error = Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains(capability), "location {location}: {error}");
    }
    assert!(program_uses_separable_height_grids(&definition));
    let nested = program::Action::Body {
        steps: definition.steps.clone(),
        outputs: BTreeMap::new(),
    };
    assert!(action_uses_separable_height_grids(&nested));
    let boolean: program::Action = serde_json::from_value(json!({"kind":"boolean","mode":"union","operand":definition.steps[0].action,"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0],"material":0})).unwrap();
    assert!(action_uses_separable_height_grids(&boolean));

    for location in 0..3 {
        let mut state = checkpoint();
        state.capabilities = capabilities_before(capability);
        let retained = Some(program::ProgramState {
            definition: definition.clone(),
            base: PolyMesh::default(),
        });
        match location {
            0 => state.content.program = retained,
            1 => state.history[0].before.program = retained,
            2 => state.history[0].after.program = retained,
            _ => unreachable!(),
        }
        let error = Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string();
        assert!(
            error.contains(capability),
            "content location {location}: {error}"
        );
    }
}

#[test]
fn separable_height_grid_dimension_descriptor_is_independent_data() {
    let target = DimensionTarget {
        revision: 0,
        target: json!({"kind":"separable_height_grid", "uninterpreted":{"f":[1,2],"g":[3,4]}})
            .as_object()
            .unwrap()
            .clone(),
    };
    validate_dimension_target(&target, 0).unwrap();
    let mut state = checkpoint();
    state.dimension_target = Some(target);
    let reopened = Document::from_json(&with_valid_checksum(state)).unwrap();
    assert_eq!(
        reopened.dimension_target().unwrap().target["kind"],
        "separable_height_grid"
    );
}

#[test]
fn plane_capped_profile_capability_guards_program_content_and_retained_commands() {
    let capability = "plane_capped_profile_v1";
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before(capability);
    assert!(Document::from_json(&with_valid_checksum(clean)).is_ok());
    let definition: program::Program = serde_json::from_value(serde_json::json!({"version":1,"parameters":{},"steps":[{"name":"surface","action":crate::schema::program_resource_contracts()["plane_capped_profile"]["example"].clone()}]})).unwrap();
    let command = Command::DefineProgram {
        program: definition.clone(),
    };
    assert!(command_uses_plane_capped_profiles(&command));
    for location in 0..3 {
        let mut state = checkpoint();
        state.capabilities = capabilities_before(capability);
        match location {
            0 => state.history[0].commands = vec![command.clone()],
            1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
            2 => {
                state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                state.history.clear();
                state.cursor = 0;
            }
            _ => unreachable!(),
        }
        let error = Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains(capability), "location {location}: {error}");
    }
    assert!(program_uses_plane_capped_profiles(&definition));
    let nested = program::Action::Body {
        steps: definition.steps.clone(),
        outputs: BTreeMap::new(),
    };
    assert!(action_uses_plane_capped_profiles(&nested));
    let boolean: program::Action = serde_json::from_value(json!({"kind":"boolean","mode":"union","operand":definition.steps[0].action,"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0],"material":0})).unwrap();
    assert!(action_uses_plane_capped_profiles(&boolean));

    for location in 0..3 {
        let mut state = checkpoint();
        state.capabilities = capabilities_before(capability);
        let retained = Some(program::ProgramState {
            definition: definition.clone(),
            base: PolyMesh::default(),
        });
        match location {
            0 => state.content.program = retained,
            1 => state.history[0].before.program = retained,
            2 => state.history[0].after.program = retained,
            _ => unreachable!(),
        }
        let error = Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string();
        assert!(
            error.contains(capability),
            "content location {location}: {error}"
        );
    }
}

#[test]
fn legacy_plane_capped_profile_replays_with_pre_quality_capabilities() {
    let example =
        crate::schema::program_resource_contracts()["plane_capped_profile"]["example"].clone();
    let definition: program::Program = serde_json::from_value(
        json!({"version":1,"parameters":{},"steps":[{"name":"solid","action":example}]}),
    )
    .unwrap();
    assert!(!program_uses_quality_plane_capped_profiles(&definition));
    let mut document = Document::new(PolyMesh::default()).unwrap();
    document
        .apply_commands(
            "legacy",
            vec![Command::DefineProgram {
                program: definition,
            }],
            &mut Reference,
        )
        .unwrap();
    let json = document.to_json().unwrap();
    assert!(!json.contains("cap_triangulation"));
    let mut state = document.state.clone();
    state.capabilities = capabilities_before("plane_capped_profile_quality_ears_v1");
    let reopened = Document::from_json(&with_valid_checksum(state)).unwrap();
    assert_eq!(reopened.content(), document.content());
}

#[test]
fn quality_plane_capped_profile_capability_guards_program_content_and_retained_commands() {
    let capability = "plane_capped_profile_quality_ears_v1";
    let mut clean = checkpoint();
    clean.capabilities = capabilities_before(capability);
    assert!(Document::from_json(&with_valid_checksum(clean)).is_ok());
    let mut example =
        crate::schema::program_resource_contracts()["plane_capped_profile"]["example"].clone();
    example["params"]["cap_triangulation"] = json!("quality_ears_v1");
    let definition: program::Program = serde_json::from_value(serde_json::json!({"version":1,"parameters":{},"steps":[{"name":"surface","action":example}]})).unwrap();
    let command = Command::DefineProgram {
        program: definition.clone(),
    };
    assert!(command_uses_quality_plane_capped_profiles(&command));
    assert!(command_uses_quality_plane_capped_profiles(
        &Command::ReplaceProgram {
            program: definition.clone()
        }
    ));
    for location in 0..3 {
        let mut state = checkpoint();
        state.capabilities = capabilities_before(capability);
        match location {
            0 => state.history[0].commands = vec![command.clone()],
            1 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
            2 => {
                state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                state.history.clear();
                state.cursor = 0;
            }
            _ => unreachable!(),
        }
        let error = Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains(capability), "location {location}: {error}");
    }
    assert!(program_uses_quality_plane_capped_profiles(&definition));
    let nested = program::Action::Body {
        steps: definition.steps.clone(),
        outputs: BTreeMap::new(),
    };
    assert!(action_uses_quality_plane_capped_profiles(&nested));
    let boolean: program::Action = serde_json::from_value(json!({"kind":"boolean","mode":"union","operand":definition.steps[0].action,"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0],"material":0})).unwrap();
    assert!(action_uses_quality_plane_capped_profiles(&boolean));

    for location in 0..3 {
        let mut state = checkpoint();
        state.capabilities = capabilities_before(capability);
        let retained = Some(program::ProgramState {
            definition: definition.clone(),
            base: PolyMesh::default(),
        });
        match location {
            0 => state.content.program = retained,
            1 => state.history[0].before.program = retained,
            2 => state.history[0].after.program = retained,
            _ => unreachable!(),
        }
        let error = Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string();
        assert!(
            error.contains(capability),
            "content location {location}: {error}"
        );
    }
}

#[test]
fn plane_capped_profile_dimension_descriptor_is_independent_data() {
    let target = DimensionTarget {
        revision: 0,
        target: json!({"kind":"plane_capped_profile", "uninterpreted":{"f":[1,2],"g":[3,4]}})
            .as_object()
            .unwrap()
            .clone(),
    };
    validate_dimension_target(&target, 0).unwrap();
    let mut state = checkpoint();
    state.dimension_target = Some(target);
    let reopened = Document::from_json(&with_valid_checksum(state)).unwrap();
    assert_eq!(
        reopened.dimension_target().unwrap().target["kind"],
        "plane_capped_profile"
    );
}

#[test]
fn rounded_box_capability_guards_programs_commands_history_and_replay() {
    let capability = "rounded_box_v1";
    let definition: program::Program = serde_json::from_value(serde_json::json!({
        "version": 1, "parameters": {}, "steps": [{
            "name": "body", "action": {"kind": "body", "steps": [{
                "name": "rounded", "action": {"kind": "game_surface", "surface": {
                    "kind": "rounded_box", "size": [2,3,4], "radius": 0.25, "segments": 2
                }, "origin": [0,0,0], "material": 0}
            }], "outputs": {}}
        }]
    }))
    .unwrap();
    let direct = Command::Operation {
        operation: Operation::Game(mesh_model::game::GameOperation::Create {
            surface: mesh_model::game::Surface::RoundedBox {
                size: [2., 3., 4.],
                radius: 0.25,
                segments: 2,
            },
            origin: [0.; 3],
            material: 0,
        }),
        output_prefix: None,
    };
    for command in [
        direct,
        Command::DefineProgram {
            program: definition.clone(),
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
                    .contains(capability)
            );
        }
    }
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
                .contains(capability)
        );
    }
}

#[test]
fn quad_sphere_capability_guards_programs_commands_history_and_replay() {
    let capability = "quad_sphere_v1";
    let definition: program::Program = serde_json::from_value(serde_json::json!({
        "version": 1, "parameters": {}, "steps": [{
            "name": "body", "action": {"kind": "body", "steps": [{
                "name": "sphere", "action": {"kind": "game_surface", "surface": {
                    "kind": "quad_sphere", "radii": [2,3,4], "divisions": 2
                }, "origin": [0,0,0], "material": 0}
            }], "outputs": {}}
        }]
    }))
    .unwrap();
    let direct = Command::Operation {
        operation: Operation::Game(mesh_model::game::GameOperation::Create {
            surface: mesh_model::game::Surface::QuadSphere {
                radii: [2., 3., 4.],
                divisions: 2,
            },
            origin: [0.; 3],
            material: 0,
        }),
        output_prefix: None,
    };
    for command in [
        direct,
        Command::DefineProgram {
            program: definition.clone(),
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
                    .contains(capability)
            );
        }
    }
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
                .contains(capability)
        );
    }
}

#[test]
fn spherical_cap_capability_guards_programs_commands_history_and_replay() {
    let capability = "spherical_cap_v1";
    let definition: program::Program = serde_json::from_value(serde_json::json!({
        "version": 1, "parameters": {}, "steps": [{
            "name": "body", "action": {"kind": "body", "steps": [{
                "name": "sphere", "action": {"kind": "game_surface", "surface": {
                    "kind": "spherical_cap", "rim_diameter": 4, "rise": 1, "segments": 8, "rings": 2, "capped": true
                }, "origin": [0,0,0], "material": 0}
            }], "outputs": {}}
        }]
    }))
    .unwrap();
    let direct = Command::Operation {
        operation: Operation::Game(mesh_model::game::GameOperation::Create {
            surface: mesh_model::game::Surface::SphericalCap {
                rim_diameter: 4.,
                rise: 1.,
                segments: 8,
                rings: 2,
                capped: true,
            },
            origin: [0.; 3],
            material: 0,
        }),
        output_prefix: None,
    };
    for command in [
        direct,
        Command::DefineProgram {
            program: definition.clone(),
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
                    .contains(capability)
            );
        }
    }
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
                .contains(capability)
        );
    }
}

#[test]
fn superellipse_capability_guards_programs_commands_history_and_replay() {
    let capability = "superellipse_profiles_v1";
    let definition: program::Program = serde_json::from_value(json!({
        "version":1,"parameters":{},"steps":[{"name":"body","action":{"kind":"body","steps":[{"name":"section","action":{"kind":"define_profile","outer":{"kind":"rectangle","center":[0,0],"size":[8,6]},"holes":[{"name":"hole","shape":{"kind":"superellipse","center":[0,0],"width":2,"height":1,"exponent":4,"segments":16}}]}}],"outputs":{}}}]
    })).unwrap();
    let direct = Command::Operation {
        operation: Operation::Primitive(mesh_model::Primitive::Profile {
            profile: mesh_model::Profile {
                outer: mesh_model::ProfileShape::Superellipse {
                    center: [0.; 2],
                    width: 4.,
                    height: 2.,
                    exponent: 4.,
                    segments: 16,
                },
                holes: vec![],
            },
        }),
        output_prefix: None,
    };
    for command in [
        direct,
        Command::DefineProgram {
            program: definition.clone(),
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
                    .contains(capability)
            );
        }
    }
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
                .contains(capability)
        );
    }
}

#[test]
fn superellipse_dimension_descriptor_and_unrelated_profiles_do_not_require_capability() {
    let mut state = checkpoint();
    state.capabilities = capabilities_before("superellipse_profiles_v1");
    state.dimension_target = Some(DimensionTarget {
        revision: 0,
        target: json!({"kind":"indexed_cage", "uninterpreted":{"kind":"superellipse"}})
            .as_object()
            .unwrap()
            .clone(),
    });
    let reopened = Document::from_json(&with_valid_checksum(state)).unwrap();
    assert_eq!(
        reopened.dimension_target().unwrap().target["uninterpreted"]["kind"],
        "superellipse"
    );
    let definition: program::Program = serde_json::from_value(json!({"version":1,"parameters":{},"steps":[{"name":"superellipse","action":{"kind":"define_profile","outer":{"kind":"circle","center":[0,0],"radius":2,"segments":16},"holes":[]}}]})).unwrap();
    assert!(!program_uses_superellipse(&definition));
    assert!(!command_uses_superellipse(&Command::DefineProgram {
        program: definition
    }));
}

#[test]
fn superellipse_guards_nested_boolean_lofts_and_edit_shapes() {
    let shape = json!({"kind":"superellipse","center":[0,0],"width":2,"height":1,"exponent":4,"segments":16});
    let profile: program::Action =
        serde_json::from_value(json!({"kind":"profile","outer":shape,"holes":[]})).unwrap();
    let boolean: program::Action = serde_json::from_value(json!({"kind":"boolean","mode":"union","operand":profile,"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0],"material":0})).unwrap();
    assert!(action_uses_superellipse(&boolean));
    let loft: program::Action = serde_json::from_value(json!({"kind":"loft","material":0,"sections":[{"outer":shape,"holes":[],"origin":[0,0,0],"axis_u":[1,0,0],"axis_v":[0,1,0]}]})).unwrap();
    assert!(action_uses_superellipse(&loft));
    for operation in [
        json!({"kind":"raised_profile","params":{"anchor":[0,0,0],"tangent":[1,0,0],"profile":shape,"height":1,"name":"raised"}}),
        json!({"kind":"profile_pocket","params":{"anchor":[0,0,0],"tangent":[1,0,0],"profile":shape,"termination":{"kind":"blind","depth":1},"name":"pocket"}}),
    ] {
        let action: program::Action = serde_json::from_value(json!({"kind":"edit","target":{"source":{"kind":"output","step":"base","role":"faces"},"entity_kind":"face","min_count":1,"max_count":1},"operation":operation})).unwrap();
        assert!(action_uses_superellipse(&action));
    }
}

#[test]
fn helix_capability_guards_typed_programs_and_all_ledgers() {
    let p: program::Program = serde_json::from_value(serde_json::json!({
        "version":1,"parameters":{},"steps":[{"name":"coil","action":{
            "kind":"define_helix","radius":2,"pitch":1,"turns":2,"segments_per_turn":16
        }}]
    }))
    .unwrap();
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
            state.capabilities = capabilities_before("helix_paths_v1");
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
                error.contains("helix_paths_v1"),
                "location{location}: {error}"
            );
        }
    }
}

#[test]
fn circular_arc_capability_guards_typed_programs_and_all_ledgers() {
    let p: program::Program = serde_json::from_value(serde_json::json!({
        "version":1,"parameters":{},"steps":[{"name":"coil","action":{
            "kind":"define_arc","center":[0,0,0],"normal":[0,0,1],"start_direction":[1,0,0],"radius":2,"sweep_degrees":90,"segments_per_quarter":16
        }}]
    }))
    .unwrap();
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
            state.capabilities = capabilities_before("circular_arc_paths_v1");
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
                error.contains("circular_arc_paths_v1"),
                "location{location}: {error}"
            );
        }
    }
}

fn face_goal_capability_migration(capability: &str, command_uses: fn(&Command) -> bool) {
    let mut document = Document::new(mesh_model::PolyMesh::default()).unwrap();
    document
        .apply_commands(
            "old-topology",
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
    let original = serde_json::to_value(&document.state).unwrap();
    let mut old: Checkpoint = serde_json::from_value(original.clone()).unwrap();
    old.capabilities = capabilities_before(capability);
    let loaded = Document::from_json(&with_valid_checksum(old)).unwrap();
    assert_eq!(serde_json::to_value(&loaded.state).unwrap(), original);

    let face = *document.mesh().faces.keys().next().unwrap();
    document
        .apply_commands(
            "select-floor",
            vec![Command::SetSelection {
                name: "floor".into(),
                selection: Selection::faces([face]),
            }],
            &mut Reference,
        )
        .unwrap();
    let target = program::Target {
        source: program::Source::Named {
            name: "floor".into(),
        },
        entity_kind: crate::EntityKind::Face,
        min_count: 1,
        max_count: 1,
    };
    if capability == "preserve_face_attributes_v1" {
        document
            .apply_commands(
                "old-boundary",
                vec![Command::CheckGoals {
                    goals: vec![crate::guards::Goal::PreserveFaceBoundary {
                        target: target.clone(),
                    }],
                }],
                &mut Reference,
            )
            .unwrap();
        let original = serde_json::to_value(&document.state).unwrap();
        let mut old: Checkpoint = serde_json::from_value(original.clone()).unwrap();
        old.capabilities = capabilities_before(capability);
        let loaded = Document::from_json(&with_valid_checksum(old)).unwrap();
        assert_eq!(serde_json::to_value(&loaded.state).unwrap(), original);
    }
    let goal = if capability == "preserve_face_attributes_v1" {
        crate::guards::Goal::PreserveFaceAttributes { target }
    } else {
        crate::guards::Goal::PreserveFaceBoundary { target }
    };
    document
        .apply_commands(
            "new-boundary",
            vec![Command::CheckGoals { goals: vec![goal] }],
            &mut Reference,
        )
        .unwrap();
    for stage in 0..3 {
        if stage == 1 {
            document.undo().unwrap();
        }
        if stage == 2 {
            document
                .apply_commands(
                    "new-branch",
                    vec![Command::SetSelection {
                        name: "branch".into(),
                        selection: Selection::faces([]),
                    }],
                    &mut Reference,
                )
                .unwrap();
        }
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&document.state).unwrap()).unwrap();
        if stage < 2 {
            assert!(
                state
                    .history
                    .iter()
                    .any(|entry| entry.commands.iter().any(command_uses))
            );
            state.requests.clear();
        } else {
            assert!(
                !state
                    .history
                    .iter()
                    .any(|entry| entry.commands.iter().any(command_uses))
            );
            assert!(
                state
                    .requests
                    .values()
                    .any(|request| request.commands.iter().any(command_uses))
            );
        }
        state.capabilities = capabilities_before(capability);
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains(capability)
        );
    }
}

#[test]
fn face_boundary_capability_migrates_older_goals_and_guards_abandoned_commands() {
    face_goal_capability_migration("preserve_face_boundary_v1", command_uses_face_boundary_goal);
}
#[test]
fn face_attributes_capability_migrates_older_goals_and_guards_abandoned_commands() {
    face_goal_capability_migration(
        "preserve_face_attributes_v1",
        command_uses_face_attributes_goal,
    );
}

#[test]
fn sampled_open_sweep_tangents_capability_guards_typed_programs_and_ledgers() {
    let capability = "sampled_open_sweep_tangents_v1";
    let constructor = json!({"kind":"sweep_path_resources","path":"route","profile":"section","up":[0,1,0],"capped":true,"material":0,"start_tangent":[0,0,1]});
    let edit = json!({"kind":"edit","target":{"source":{"kind":"output","step":"section","role":"faces"},"entity_kind":"face","min_count":1,"max_count":1},"operation":{"kind":"sweep","path":[[0,0,0],[0,0,2]],"initial_up":[0,1,0],"twist_degrees":0,"end_tangent":[0,0,1]}});
    let mut definitions = vec![];
    for action in [constructor.clone(), edit.clone()] {
        for nested in [
            action.clone(),
            json!({"kind":"body","steps":[{"name":"inner","action":action.clone()}],"outputs":{}}),
            json!({"kind":"boolean","mode":"union","operand":action,"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0],"material":0}),
        ] {
            let definition: program::Program = serde_json::from_value(json!({"version":1,"parameters":{},"steps":[{"name":"controlled","action":nested}]})).unwrap();
            assert!(program_uses_sweep_tangents(&definition));
            definitions.push(definition);
        }
    }
    let mut commands = vec![];
    for definition in &definitions {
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
            assert!(error.contains(capability), "location {location}: {error}");
        }
        commands.push(Command::DefineProgram {
            program: definition.clone(),
        });
        commands.push(Command::ReplaceProgram {
            program: definition.clone(),
        });
    }
    commands.extend([
        json!({"command":"operation","operation":{"kind":"sweep","parameters":{"face":1,"path":[[0,0,0],[0,0,2]],"initial_up":[0,1,0],"twist_degrees":0,"start_tangent":[0,0,1]}}}),
        json!({"command":"operation","operation":{"kind":"open_path_sweep","parameters":{"profile":{"outer":{"kind":"rectangle","center":[0,0],"size":[1,1]},"holes":[]},"path":[[0,0,0],[0,0,2]],"initial_up":[0,1,0],"twist_degrees":0,"material":0,"end_tangent":[0,0,1]}}}),
        json!({"command":"apply_to_selection","name":"section","operation":{"kind":"sweep","path":[[0,0,0],[0,0,2]],"initial_up":[0,1,0],"twist_degrees":0,"start_tangent":[0,0,1]}}),
        json!({"command":"apply_to_target","target":{"source":{"kind":"output","step":"section","role":"faces"},"entity_kind":"face","min_count":1,"max_count":1},"operation":{"kind":"sweep","path":[[0,0,0],[0,0,2]],"initial_up":[0,1,0],"twist_degrees":0,"end_tangent":[0,0,1]}}),
    ].into_iter().map(|value|serde_json::from_value(value).unwrap()));
    for command in commands {
        assert!(command_uses_sweep_tangents(&command));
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
            assert!(error.contains(capability), "location {location}: {error}");
        }
    }
    // The historical prefix still upgrades without changing a legacy checkpoint.
    let state = checkpoint();
    let expected = serde_json::to_value(&state).unwrap();
    let mut old = state;
    old.capabilities = capabilities_before(capability);
    let loaded = Document::from_json(&with_valid_checksum(old)).unwrap();
    assert_eq!(serde_json::to_value(&loaded.state).unwrap(), expected);
    let mut legacy_constructor = constructor;
    legacy_constructor
        .as_object_mut()
        .unwrap()
        .remove("start_tangent");
    let legacy: program::Action = serde_json::from_value(legacy_constructor).unwrap();
    assert!(!action_uses_sweep_tangents(&legacy));
    assert!(
        !serde_json::to_value(legacy)
            .unwrap()
            .to_string()
            .contains("start_tangent")
    );
}

#[test]
fn analytic_arc_sweep_frames_capability_guards_nested_programs_and_all_ledgers() {
    let capability = "analytic_arc_sweep_frames_v1";
    let action = json!({"kind":"sweep_path_resources","path":"route","profile":"section","up":[0,0,1],"endpoint_frames":"analytic_arc","capped":true,"material":0});
    for nested in [
        action.clone(),
        json!({"kind":"body","steps":[{"name":"tube","action":action.clone()}],"outputs":{}}),
        json!({"kind":"boolean","mode":"union","operand":action.clone(),"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0],"material":0}),
    ] {
        let definition: program::Program = serde_json::from_value(
            json!({"version":1,"parameters":{},"steps":[{"name":"scoped","action":nested}]}),
        )
        .unwrap();
        assert!(program_uses_analytic_arc_frames(&definition));
        for replace in [false, true] {
            let command = if replace {
                Command::ReplaceProgram {
                    program: definition.clone(),
                }
            } else {
                Command::DefineProgram {
                    program: definition.clone(),
                }
            };
            assert!(command_uses_analytic_arc_frames(&command));
            for location in 0..6 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                let stored = Some(program::ProgramState {
                    definition: definition.clone(),
                    base: PolyMesh::default(),
                });
                match location {
                    0 => state.content.program = stored,
                    1 => state.history[0].before.program = stored,
                    2 => state.history[0].after.program = stored,
                    3 => state.history[0].commands = vec![command.clone()],
                    4 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                    _ => {
                        state.history.clear();
                        state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                    }
                }
                let error = Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string();
                assert!(
                    error.contains(capability),
                    "replace={replace} location={location}: {error}"
                );
            }
        }
    }
    let mut legacy = action;
    legacy.as_object_mut().unwrap().remove("endpoint_frames");
    let legacy: program::Action = serde_json::from_value(legacy).unwrap();
    assert!(!action_uses_analytic_arc_frames(&legacy));
    assert!(
        !serde_json::to_value(legacy)
            .unwrap()
            .to_string()
            .contains("endpoint_frames")
    );
    let original = checkpoint();
    let expected = serde_json::to_value(&original).unwrap();
    let mut old = original;
    old.capabilities = capabilities_before(capability);
    let loaded = Document::from_json(&with_valid_checksum(old)).unwrap();
    assert_eq!(serde_json::to_value(&loaded.state).unwrap(), expected);
}

#[test]
fn catenary_capability_guards_nested_programs_history_and_abandoned_requests() {
    let capability = "catenary_paths_v1";
    let action = json!({"kind":"define_catenary","start":[-1,0,0],"end":[1,0,0],"gravity_direction":[0,0,-1],"length":2.2,"segments":32,"max_chord_deficit":0.001});
    for nested in [
        action.clone(),
        json!({"kind":"body","steps":[{"name":"cable","action":action.clone()}],"outputs":{}}),
        json!({"kind":"boolean","mode":"union","operand":action,"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0],"material":0}),
    ] {
        let definition: program::Program = serde_json::from_value(
            json!({"version":1,"parameters":{},"steps":[{"name":"resource","action":nested}]}),
        )
        .unwrap();
        assert!(program_uses_catenary(&definition));
        for replace in [false, true] {
            let command = if replace {
                Command::ReplaceProgram {
                    program: definition.clone(),
                }
            } else {
                Command::DefineProgram {
                    program: definition.clone(),
                }
            };
            for location in 0..6 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                let saved = Some(program::ProgramState {
                    definition: definition.clone(),
                    base: PolyMesh::default(),
                });
                match location {
                    0 => state.content.program = saved,
                    1 => state.history[0].before.program = saved,
                    2 => state.history[0].after.program = saved,
                    3 => state.history[0].commands = vec![command.clone()],
                    4 => state.requests.get_mut("box").unwrap().commands = vec![command.clone()],
                    _ => {
                        state.history.clear();
                        state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
                    }
                }
                let error = Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string();
                assert!(error.contains(capability), "location {location}: {error}");
            }
        }
    }
    let original = checkpoint();
    let expected = serde_json::to_value(&original).unwrap();
    let mut old = original;
    old.capabilities = capabilities_before(capability);
    assert_eq!(
        serde_json::to_value(
            &Document::from_json(&with_valid_checksum(old))
                .unwrap()
                .state
        )
        .unwrap(),
        expected
    );
}

#[test]
fn logical_face_normals_capability_covers_all_ordinary_typed_wrappers_and_ledgers() {
    let capability = "logical_face_normals_v1";
    let mut commands = vec![];
    for name in ["conform_surface", "surface_attach", "fitted_panel"] {
        let mut direct = crate::schema::contracts()[name]["example"].clone();
        if name == "conform_surface" {
            direct["parameters"]["normal_policy"] = json!("logical_face");
        } else {
            direct["parameters"]["params"]["normal_policy"] = json!("logical_face");
        }
        let operation: Operation = serde_json::from_value(direct.clone()).unwrap();
        assert!(operation_uses_logical_face_normals(&operation));
        commands.push(Command::Operation {
            operation,
            output_prefix: None,
        });
        let mut selection = direct["parameters"].clone();
        let map = selection.as_object_mut().unwrap();
        for key in ["vertices", "target", "faces", "target_faces"] {
            map.remove(key);
        }
        map.insert("kind".into(), json!(name));
        map.insert("target_selection".into(), json!("target"));
        let operation: SelectionOperation = serde_json::from_value(selection.clone()).unwrap();
        assert!(selection_uses_logical_face_normals(&operation));
        commands.push(Command::ApplyToSelection {
            name: "source".into(),
            operation: operation.clone(),
            output_prefix: None,
        });
        let target:program::Target=serde_json::from_value(json!({"source":{"kind":"named","name":"source"},"entity_kind":"face","min_count":1,"max_count":1})).unwrap();
        commands.push(Command::ApplyToTarget {
            target: target.clone(),
            operation,
            output_prefix: None,
        });
        for old in ["hit_triangle", "interpolated_smooth"] {
            let mut legacy = selection.clone();
            if name == "conform_surface" {
                legacy["normal_policy"] = json!(old);
            } else {
                legacy["params"]["normal_policy"] = json!(old);
            }
            assert!(!selection_uses_logical_face_normals(
                &serde_json::from_value(legacy).unwrap()
            ));
        }
        let edit = json!({"kind":"edit","target":target,"operation":selection});
        for nested in [
            edit.clone(),
            json!({"kind":"body","steps":[{"name":"inner","action":edit.clone()}],"outputs":{}}),
            json!({"kind":"boolean","mode":"union","operand":edit,"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0],"material":0}),
        ] {
            let definition: program::Program = serde_json::from_value(
                json!({"version":1,"parameters":{},"steps":[{"name":"normal","action":nested}]}),
            )
            .unwrap();
            assert!(program_uses_logical_face_normals(&definition));
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                let stored = Some(program::ProgramState {
                    definition: definition.clone(),
                    base: PolyMesh::default(),
                });
                match location {
                    0 => state.content.program = stored,
                    1 => state.history[0].before.program = stored,
                    _ => state.history[0].after.program = stored,
                }
                let error = Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string();
                assert!(
                    error.contains(capability),
                    "{name} content {location}: {error}"
                );
            }
            commands.push(Command::DefineProgram {
                program: definition.clone(),
            });
            commands.push(Command::ReplaceProgram {
                program: definition,
            });
        }
    }
    for command in commands {
        assert!(command_uses_logical_face_normals(&command));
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
            assert!(error.contains(capability), "ledger {location}: {error}");
        }
    }
    let original = checkpoint();
    let expected = serde_json::to_value(&original).unwrap();
    let mut old = original;
    old.capabilities = capabilities_before(capability);
    assert_eq!(
        serde_json::to_value(
            &Document::from_json(&with_valid_checksum(old))
                .unwrap()
                .state
        )
        .unwrap(),
        expected
    );
}

fn station_index_test_program(policy: Option<&str>, named: bool) -> program::Program {
    let mut params =
        crate::schema::contracts()["multi_sweep"]["example"]["parameters"]["params"].clone();
    if let Some(policy) = policy {
        params["side_v_policy"] = json!(policy);
    }
    let steps = if named {
        let span = params["spans"][0].clone();
        let mut sweep = json!({"kind":"sweep_resources","curve":"curve","profile":"profile","spans":[{"scale":span["scale"],"twist":span["twist"]}],"up":[1,0,0],"capped":true,"material":0});
        if let Some(policy) = policy {
            sweep["side_v_policy"] = json!(policy);
        }
        json!([
            {"name":"curve","action":{"kind":"define_curve","spans":[{"control_points":span["control_points"],"segments":span["segments"]}]}},
            {"name":"profile","action":{"kind":"define_profile","outer":{"kind":"polygon","points":params["profile"]},"holes":[]}},
            {"name":"sweep","action":sweep}
        ])
    } else {
        json!([{"name":"sweep","action":{"kind":"multi_sweep","params":params}}])
    };
    serde_json::from_value(json!({"version":1,"parameters":{},"steps":steps})).unwrap()
}

#[test]
fn station_index_sweep_uv_capability_guards_typed_actions_and_all_retained_ledgers() {
    let capability = "station_index_sweep_uv_v1";
    let mut commands = vec![];
    for named in [false, true] {
        let definition = station_index_test_program(Some("station_index"), named);
        for nested in [
            definition.clone(),
            serde_json::from_value(json!({"version":1,"parameters":{},"steps":[{"name":"body","action":{"kind":"body","steps":definition.steps,"outputs":{}}}]})).unwrap(),
            serde_json::from_value(json!({"version":1,"parameters":{},"steps":[{"name":"boolean","action":{"kind":"boolean","mode":"union","operand":definition.steps.last().unwrap().action,"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0],"material":0}}]})).unwrap(),
        ] {
            assert!(program_uses_station_index_sweep_uv(&nested));
            for location in 0..3 {
                let mut state = checkpoint();
                state.capabilities = capabilities_before(capability);
                let stored = Some(program::ProgramState { definition: nested.clone(), base: PolyMesh::default() });
                match location {
                    0 => state.content.program = stored,
                    1 => state.history[0].before.program = stored,
                    _ => state.history[0].after.program = stored,
                }
                let error = Document::from_json(&with_valid_checksum(state)).err().unwrap().to_string();
                assert!(error.contains(capability), "named={named} content={location}: {error}");
            }
            commands.push(Command::DefineProgram { program: nested.clone() });
            commands.push(Command::ReplaceProgram { program: nested });
        }
    }
    let mut direct = crate::schema::contracts()["multi_sweep"]["example"].clone();
    direct["parameters"]["params"]["side_v_policy"] = json!("station_index");
    commands.push(Command::Operation {
        operation: serde_json::from_value(direct).unwrap(),
        output_prefix: None,
    });
    for command in commands {
        assert!(command_uses_station_index_sweep_uv(&command));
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
            assert!(error.contains(capability), "ledger={location}: {error}");
        }
    }
}

#[test]
fn station_index_sweep_uv_native_defaults_migrate_and_history_redo_replay_stay_guarded() {
    let capability = "station_index_sweep_uv_v1";
    for named in [false, true] {
        for policy in [None, Some("chord_distance"), Some("station_index")] {
            let definition = station_index_test_program(policy, named);
            assert_eq!(
                program_uses_station_index_sweep_uv(&definition),
                policy == Some("station_index")
            );
            if policy != Some("station_index") {
                let action = definition.steps.last().unwrap();
                let value = serde_json::to_value(&action.action).unwrap();
                let object = if named { &value } else { &value["params"] };
                assert!(object.get("side_v_policy").is_none());
            }
            let mut document = Document::new(PolyMesh::default()).unwrap();
            document
                .apply_commands(
                    "sweep",
                    vec![Command::DefineProgram {
                        program: definition,
                    }],
                    &mut Reference,
                )
                .unwrap();
            for stage in 0..4 {
                if stage == 1 {
                    document.undo().unwrap();
                }
                if stage == 2 {
                    document.redo().unwrap();
                }
                if stage == 3 {
                    document.undo().unwrap();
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
                let text = document.to_json().unwrap();
                assert_eq!(Document::from_json(&text).unwrap().to_json().unwrap(), text);
                let mut state: Checkpoint =
                    serde_json::from_value(serde_json::to_value(&document.state).unwrap()).unwrap();
                state.capabilities = capabilities_before(capability);
                let loaded = Document::from_json(&with_valid_checksum(state));
                if policy == Some("station_index") {
                    let error = loaded.err().unwrap().to_string();
                    assert!(
                        error.contains(capability),
                        "named={named} stage={stage}: {error}"
                    );
                } else {
                    assert_eq!(loaded.unwrap().to_json().unwrap(), text);
                }
            }
        }
    }
}

#[test]
fn station_index_sweep_uv_direct_native_default_and_request_replay() {
    let capability = "station_index_sweep_uv_v1";
    for policy in [None, Some("chord_distance"), Some("station_index")] {
        let mut operation = crate::schema::contracts()["multi_sweep"]["example"].clone();
        if let Some(policy) = policy {
            operation["parameters"]["params"]["side_v_policy"] = json!(policy);
        }
        let command = Command::Operation {
            operation: serde_json::from_value(operation).unwrap(),
            output_prefix: None,
        };
        assert_eq!(
            command_uses_station_index_sweep_uv(&command),
            policy == Some("station_index")
        );
        let mut document = Document::new(PolyMesh::default()).unwrap();
        document
            .apply_commands("direct", vec![command.clone()], &mut Reference)
            .unwrap();
        let mut loaded = Document::from_json(&document.to_json().unwrap()).unwrap();
        let before = loaded.to_json().unwrap();
        assert!(
            loaded
                .apply_commands("direct", vec![command], &mut Reference)
                .unwrap()
                .replayed
        );
        assert_eq!(loaded.to_json().unwrap(), before);
        let mut old = loaded.state;
        old.capabilities = capabilities_before(capability);
        let result = Document::from_json(&with_valid_checksum(old));
        if policy == Some("station_index") {
            assert!(result.err().unwrap().to_string().contains(capability));
        } else {
            assert_eq!(result.unwrap().to_json().unwrap(), before);
        }
    }
}

fn path_simplification_test_program(simplify: bool) -> program::Program {
    let mut steps = vec![
        json!({"name":"source","action":{"kind":"define_path","points":[[0,0,0],[0.5,0,0],[1,0,0],[1.5,0,0],[2,0,0]]}}),
    ];
    if simplify {
        steps.push(json!({"name":"simple","action":{"kind":"derive_path","path":"source","edit":{"kind":"simplify","max_deviation":0,"max_stations":4,"preserve_endpoint_chords":true}}}));
    }
    steps.push(json!({"name":"box","action":{"kind":"box","size":[1,1,1]}}));
    serde_json::from_value(json!({"version":1,"parameters":{},"steps":steps})).unwrap()
}
#[test]
fn path_simplification_capability_typed_nested_and_retained_requests() {
    let capability = "path_simplification_v1";
    let definition = path_simplification_test_program(true);
    for nested in [definition.clone(),serde_json::from_value(json!({"version":1,"parameters":{},"steps":[{"name":"body","action":{"kind":"body","steps":definition.steps,"outputs":{}}}]})).unwrap(),serde_json::from_value(json!({"version":1,"parameters":{},"steps":[{"name":"boolean","action":{"kind":"boolean","mode":"union","operand":definition.steps[1].action,"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0],"material":0}}]})).unwrap()] {
        assert!(program_uses_path_simplification(&nested));
        for location in 0..3 {
            let mut state=checkpoint();state.capabilities=capabilities_before(capability);
            let command=Command::ReplaceProgram {program:nested.clone()};
            match location {0=>state.history[0].commands=vec![command],1=>state.requests.get_mut("box").unwrap().commands=vec![command],_=>{state.history.clear();state.requests.get_mut("box").unwrap().commands=vec![command];}}
            let error=Document::from_json(&with_valid_checksum(state)).err().unwrap().to_string();assert!(error.contains(capability),"{error}");
        }
    }
}
#[test]
fn path_simplification_native_old_defaults_undo_redo_and_abandoned_branch() {
    let capability = "path_simplification_v1";
    for simplify in [false, true] {
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands(
            "program",
            vec![Command::DefineProgram {
                program: path_simplification_test_program(simplify),
            }],
            &mut Reference,
        )
        .unwrap();
        for stage in 0..4 {
            if stage == 1 {
                d.undo().unwrap();
            }
            if stage == 2 {
                d.redo().unwrap();
            }
            if stage == 3 {
                d.undo().unwrap();
                d.apply(
                    "branch",
                    vec![Operation::Primitive(mesh_model::Primitive::Box {
                        size: [1.; 3],
                    })],
                    &mut Reference,
                )
                .unwrap();
            }
            let text = d.to_json().unwrap();
            assert_eq!(Document::from_json(&text).unwrap().to_json().unwrap(), text);
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
            state.capabilities = capabilities_before(capability);
            let loaded = Document::from_json(&with_valid_checksum(state));
            if simplify {
                assert!(loaded.err().unwrap().to_string().contains(capability));
            } else {
                assert_eq!(loaded.unwrap().to_json().unwrap(), text);
            }
        }
    }
}

fn clothoid_paths_test_program(simplify: bool) -> program::Program {
    let mut steps = vec![
        json!({"name":"source","action":{"kind":"define_path","points":[[0,0,0],[0.5,0,0],[1,0,0],[1.5,0,0],[2,0,0]]}}),
    ];
    if simplify {
        steps.push(json!({"name":"easement","action":{"kind":"define_clothoid","start":[0,0,0],"start_direction":[1,0,0],"normal":[0,0,1],"length":2,"start_curvature":0,"end_curvature":0,"segments":4}}));
    }
    steps.push(json!({"name":"box","action":{"kind":"box","size":[1,1,1]}}));
    serde_json::from_value(json!({"version":1,"parameters":{},"steps":steps})).unwrap()
}
#[test]
fn clothoid_paths_capability_typed_nested_and_retained_requests() {
    let capability = "clothoid_paths_v1";
    let definition = clothoid_paths_test_program(true);
    for nested in [definition.clone(),serde_json::from_value(json!({"version":1,"parameters":{},"steps":[{"name":"body","action":{"kind":"body","steps":definition.steps,"outputs":{}}}]})).unwrap(),serde_json::from_value(json!({"version":1,"parameters":{},"steps":[{"name":"boolean","action":{"kind":"boolean","mode":"union","operand":definition.steps[1].action,"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0],"material":0}}]})).unwrap()] {
        assert!(program_uses_clothoid_paths(&nested));
        for location in 0..3 {
            let mut state=checkpoint();state.capabilities=capabilities_before(capability);
            let command=Command::ReplaceProgram {program:nested.clone()};
            match location {0=>state.history[0].commands=vec![command],1=>state.requests.get_mut("box").unwrap().commands=vec![command],_=>{state.history.clear();state.requests.get_mut("box").unwrap().commands=vec![command];}}
            let error=Document::from_json(&with_valid_checksum(state)).err().unwrap().to_string();assert!(error.contains(capability),"{error}");
        }
    }
}
#[test]
fn clothoid_paths_native_old_defaults_undo_redo_and_abandoned_branch() {
    let capability = "clothoid_paths_v1";
    for simplify in [false, true] {
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands(
            "program",
            vec![Command::DefineProgram {
                program: clothoid_paths_test_program(simplify),
            }],
            &mut Reference,
        )
        .unwrap();
        for stage in 0..4 {
            if stage == 1 {
                d.undo().unwrap();
            }
            if stage == 2 {
                d.redo().unwrap();
            }
            if stage == 3 {
                d.undo().unwrap();
                d.apply(
                    "branch",
                    vec![Operation::Primitive(mesh_model::Primitive::Box {
                        size: [1.; 3],
                    })],
                    &mut Reference,
                )
                .unwrap();
            }
            let text = d.to_json().unwrap();
            assert_eq!(Document::from_json(&text).unwrap().to_json().unwrap(), text);
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
            state.capabilities = capabilities_before(capability);
            let loaded = Document::from_json(&with_valid_checksum(state));
            if simplify {
                assert!(loaded.err().unwrap().to_string().contains(capability));
            } else {
                assert_eq!(loaded.unwrap().to_json().unwrap(), text);
            }
        }
    }
}

fn station_frames_native_program(enabled: bool) -> program::Program {
    let mut sweep = json!({"kind":"sweep_path_resources","path":"route","profile":"section","up":[0,0,1],"capped":true,"material":0});
    if enabled {
        sweep["station_frames"] = json!("analytic_clothoid");
    }
    serde_json::from_value(json!({"version":1,"parameters":{},"steps":[{"name":"route","action":{"kind":"define_clothoid","start":[0,0,0],"start_direction":[1,0,0],"normal":[0,0,1],"length":2,"start_curvature":0,"end_curvature":0.3,"segments":8}},{"name":"section","action":{"kind":"define_profile","outer":{"kind":"polygon","points":[[-0.1,-0.1],[0.1,-0.1],[0.1,0.1],[-0.1,0.1]]},"holes":[]}},{"name":"sweep","action":sweep}]})).unwrap()
}
#[test]
fn sweep_station_tangents_capability_typed_nested_direct_and_retained_ledgers() {
    let capability = "sweep_station_tangents_v1";
    let definition = station_frames_native_program(true);
    let mut commands = vec![];
    for p in [definition.clone(),serde_json::from_value(json!({"version":1,"parameters":{},"steps":[{"name":"body","action":{"kind":"body","steps":definition.steps,"outputs":{}}}]})).unwrap(),serde_json::from_value(json!({"version":1,"parameters":{},"steps":[{"name":"boolean","action":{"kind":"boolean","mode":"union","operand":definition.steps.last().unwrap().action,"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0],"material":0}}]})).unwrap()]{
  assert!(program_uses_station_tangents(&p));for location in 0..3{let mut state=checkpoint();state.capabilities=capabilities_before(capability);let stored=Some(program::ProgramState{definition:p.clone(),base:PolyMesh::default()});match location{0=>state.content.program=stored,1=>state.history[0].before.program=stored,_=>state.history[0].after.program=stored};let error=Document::from_json(&with_valid_checksum(state)).err().unwrap().to_string();assert!(error.contains(capability),"{error}");}commands.push(Command::DefineProgram{program:p.clone()});commands.push(Command::ReplaceProgram{program:p});
 }
    for name in ["sweep", "open_path_sweep"] {
        let mut direct = crate::schema::contracts()[name]["example"].clone();
        let count = direct["parameters"]["path"].as_array().unwrap().len();
        direct["parameters"]["station_tangents"] = json!(vec![[0., 0., 1.]; count]);
        commands.push(Command::Operation {
            operation: serde_json::from_value(direct).unwrap(),
            output_prefix: None,
        });
    }
    for command in commands {
        assert!(command_uses_station_tangents(&command));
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
            assert!(error.contains(capability), "{error}");
        }
    }
}
#[test]
fn sweep_station_tangents_native_default_undo_redo_branch_and_request_replay() {
    let capability = "sweep_station_tangents_v1";
    for enabled in [false, true] {
        let mut d = Document::new(PolyMesh::default()).unwrap();
        let command = Command::DefineProgram {
            program: station_frames_native_program(enabled),
        };
        d.apply_commands("sweep", vec![command.clone()], &mut Reference)
            .unwrap();
        let mut replay = Document::from_json(&d.to_json().unwrap()).unwrap();
        assert!(
            replay
                .apply_commands("sweep", vec![command], &mut Reference)
                .unwrap()
                .replayed
        );
        for stage in 0..4 {
            if stage == 1 {
                d.undo().unwrap();
            }
            if stage == 2 {
                d.redo().unwrap();
            }
            if stage == 3 {
                d.undo().unwrap();
                d.apply(
                    "branch",
                    vec![Operation::Primitive(mesh_model::Primitive::Box {
                        size: [1.; 3],
                    })],
                    &mut Reference,
                )
                .unwrap();
            }
            let text = d.to_json().unwrap();
            assert_eq!(Document::from_json(&text).unwrap().to_json().unwrap(), text);
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
            state.capabilities = capabilities_before(capability);
            let old = Document::from_json(&with_valid_checksum(state));
            if enabled {
                assert!(old.err().unwrap().to_string().contains(capability));
            } else {
                assert_eq!(old.unwrap().to_json().unwrap(), text);
            }
        }
    }
}

fn arc_station_frames_native_program(enabled: bool) -> program::Program {
    let mut value = json!({"version":1,"parameters":{},"steps":[
        {"name":"route","action":{"kind":"define_arc","center":[0,0,0],"normal":[0,0,1],"start_direction":[1,0,0],"radius":2,"sweep_degrees":60,"segments_per_quarter":8}},
        {"name":"section","action":{"kind":"define_profile","outer":{"kind":"polygon","points":[[-0.1,-0.1],[0.1,-0.1],[0.1,0.1],[-0.1,0.1]]},"holes":[]}},
        {"name":"sweep","action":{"kind":"sweep_path_resources","path":"route","profile":"section","up":[0,0,1],"capped":true,"material":0}}
    ]});
    if enabled {
        value["steps"][2]["action"]["station_frames"] = json!("analytic_arc");
    }
    serde_json::from_value(value).unwrap()
}

#[test]
fn analytic_arc_station_frames_capability_nested_content_and_retained_ledgers() {
    let capability = "analytic_arc_station_frames_v1";
    let definition = arc_station_frames_native_program(true);
    let nested_body = serde_json::from_value(json!({"version":1,"parameters":{},"steps":[
        {"name":"body","action":{"kind":"body","steps":definition.steps,"outputs":{}}}
    ]}))
    .unwrap();
    let nested_boolean = serde_json::from_value(json!({"version":1,"parameters":{},"steps":[
        {"name":"boolean","action":{"kind":"boolean","mode":"union","operand":definition.steps.last().unwrap().action,"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0],"material":0}}
    ]})).unwrap();
    for definition in [definition, nested_body, nested_boolean] {
        assert!(program_uses_arc_station_frames(&definition));
        assert!(program_uses_station_tangents(&definition));
        for location in 0..3 {
            let mut state = checkpoint();
            state.capabilities = capabilities_before(capability);
            let stored = Some(program::ProgramState {
                definition: definition.clone(),
                base: PolyMesh::default(),
            });
            match location {
                0 => state.content.program = stored,
                1 => state.history[0].before.program = stored,
                _ => state.history[0].after.program = stored,
            }
            let error = Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(capability), "{error}");
        }
        for command in [
            Command::DefineProgram {
                program: definition.clone(),
            },
            Command::ReplaceProgram {
                program: definition,
            },
        ] {
            assert!(command_uses_arc_station_frames(&command));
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
                assert!(error.contains(capability), "{error}");
            }
        }
    }
    for definition in [
        arc_station_frames_native_program(false),
        station_frames_native_program(true),
    ] {
        assert!(!program_uses_arc_station_frames(&definition));
    }
}

#[test]
fn analytic_arc_station_frames_native_legacy_parity_replay_and_abandoned_branch() {
    let capability = "analytic_arc_station_frames_v1";
    for (definition, required) in [
        (arc_station_frames_native_program(false), false),
        (station_frames_native_program(true), false),
        (arc_station_frames_native_program(true), true),
    ] {
        let mut document = Document::new(PolyMesh::default()).unwrap();
        let command = Command::DefineProgram {
            program: definition,
        };
        document
            .apply_commands("sweep", vec![command.clone()], &mut Reference)
            .unwrap();
        let mut reopened = Document::from_json(&document.to_json().unwrap()).unwrap();
        assert!(
            reopened
                .apply_commands("sweep", vec![command], &mut Reference)
                .unwrap()
                .replayed
        );
        for stage in 0..4 {
            match stage {
                1 => {
                    document.undo().unwrap();
                }
                2 => {
                    document.redo().unwrap();
                }
                3 => {
                    document.undo().unwrap();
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
                _ => {}
            }
            let text = document.to_json().unwrap();
            assert_eq!(Document::from_json(&text).unwrap().to_json().unwrap(), text);
            let mut state = document.state.clone();
            state.capabilities = capabilities_before(capability);
            let old = Document::from_json(&with_valid_checksum(state));
            if required {
                assert!(old.err().unwrap().to_string().contains(capability));
            } else {
                assert_eq!(old.unwrap().to_json().unwrap(), text);
            }
        }
    }
}

fn cyclic_profile_native_program() -> program::Program {
    serde_json::from_str(include_str!(
        "../../../../docs/examples/cyclic-quad-row/program.json"
    ))
    .unwrap()
}

#[test]
fn cyclic_profile_quad_row_capability_all_typed_envelopes_nested_and_retained() {
    let capability = "cyclic_profile_quad_row_v1";
    let definition = cyclic_profile_native_program();
    let mut direct = crate::schema::contracts()["profile_quad_row"]["example"].clone();
    direct["parameters"]["params"]
        .as_object_mut()
        .unwrap()
        .remove("start_anchor");
    direct["parameters"]["params"]["cyclic"] =
        json!({"seam_anchor":[1,0,0],"direction_anchor":[1,1,0],"ordering_tolerance":1e-8});
    let direct: Operation = serde_json::from_value(direct).unwrap();
    let Operation::ProfileQuadRow { params, .. } = &direct else {
        panic!("unexpected operation");
    };
    let selection = SelectionOperation::ProfileQuadRow {
        params: params.clone(),
    };
    let target: program::Target = serde_json::from_value(json!({"source":{"kind":"named","name":"row"},"entity_kind":"edge","min_count":3,"max_count":33})).unwrap();
    let mut commands = vec![
        Command::Operation {
            operation: direct,
            output_prefix: None,
        },
        Command::ApplyToSelection {
            name: "row".into(),
            operation: selection.clone(),
            output_prefix: None,
        },
        Command::ApplyToTarget {
            target,
            operation: selection,
            output_prefix: None,
        },
    ];
    let body = serde_json::from_value(json!({"version":1,"parameters":definition.parameters,"steps":[{"name":"body","action":{"kind":"body","steps":definition.steps,"outputs":{}}}]})).unwrap();
    let boolean = serde_json::from_value(json!({"version":1,"parameters":definition.parameters,"steps":[{"name":"boolean","action":{"kind":"boolean","mode":"union","operand":definition.steps.last().unwrap().action,"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0],"material":0}}]})).unwrap();
    for definition in [definition, body, boolean] {
        assert!(program_uses_cyclic_profile_row(&definition));
        for location in 0..3 {
            let mut state = checkpoint();
            state.capabilities = capabilities_before(capability);
            let stored = Some(program::ProgramState {
                definition: definition.clone(),
                base: PolyMesh::default(),
            });
            match location {
                0 => state.content.program = stored,
                1 => state.history[0].before.program = stored,
                _ => state.history[0].after.program = stored,
            }
            let error = Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(capability), "{error}");
        }
        commands.push(Command::DefineProgram {
            program: definition.clone(),
        });
        commands.push(Command::ReplaceProgram {
            program: definition,
        });
    }
    for command in commands {
        assert!(command_uses_cyclic_profile_row(&command));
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
            assert!(error.contains(capability), "{error}");
        }
    }
    let legacy = crate::schema::contracts()["profile_quad_row"]["example"].clone();
    assert!(legacy["parameters"]["params"].get("cyclic").is_none());
    assert!(!command_uses_cyclic_profile_row(&Command::Operation {
        operation: serde_json::from_value(legacy).unwrap(),
        output_prefix: None
    }));
}

#[test]
fn cyclic_profile_quad_row_native_replay_regeneration_and_abandoned_branch() {
    let capability = "cyclic_profile_quad_row_v1";
    let mut document = Document::new(PolyMesh::default()).unwrap();
    let command = Command::DefineProgram {
        program: cyclic_profile_native_program(),
    };
    document
        .apply_commands("row", vec![command.clone()], &mut Reference)
        .unwrap();
    let mut reopened = Document::from_json(&document.to_json().unwrap()).unwrap();
    assert!(
        reopened
            .apply_commands("row", vec![command], &mut Reference)
            .unwrap()
            .replayed
    );
    document
        .apply_commands(
            "advance",
            vec![Command::SetParameters {
                values: std::collections::BTreeMap::from([("advance".into(), 0.08)]),
            }],
            &mut Reference,
        )
        .unwrap();
    for stage in 0..5 {
        match stage {
            1 => {
                document.undo().unwrap();
            }
            2 => {
                document.redo().unwrap();
            }
            3 => {
                document.undo().unwrap();
                document.undo().unwrap();
            }
            4 => {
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
            _ => {}
        }
        let text = document.to_json().unwrap();
        assert_eq!(Document::from_json(&text).unwrap().to_json().unwrap(), text);
        let mut state = document.state.clone();
        state.capabilities = capabilities_before(capability);
        let error = Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains(capability), "{error}");
    }
}

#[test]
fn cyclic_profile_quad_row_legacy_open_program_migrates_without_new_usage() {
    let program = serde_json::from_str(include_str!(
        "../../../../docs/examples/quad-support-rows-program.json"
    ))
    .unwrap();
    assert!(!program_uses_cyclic_profile_row(&program));
    let mesh = mesh_model::obj::import_obj(
        include_str!("../../../../docs/examples/quad-support-strip.obj"),
        &mesh_model::obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh;
    let mut document = Document::new(mesh).unwrap();
    document
        .apply_commands(
            "open-row",
            vec![Command::DefineProgram { program }],
            &mut Reference,
        )
        .unwrap();
    let text = document.to_json().unwrap();
    let mut state = document.state.clone();
    state.capabilities = capabilities_before("cyclic_profile_quad_row_v1");
    assert_eq!(
        Document::from_json(&with_valid_checksum(state))
            .unwrap()
            .to_json()
            .unwrap(),
        text
    );
}

fn edge_path_sweep_native_program() -> program::Program {
    serde_json::from_str(include_str!(
        "../../../../docs/examples/edge-path-sweep/program.json"
    ))
    .unwrap()
}

#[test]
fn edge_path_sweep_capability_all_typed_envelopes_nested_and_retained() {
    let capability = "edge_path_sweep_v1";
    let definition = edge_path_sweep_native_program();
    let value = crate::schema::contracts()["edge_path_sweep"]["example"].clone();
    let direct: Operation = serde_json::from_value(value.clone()).unwrap();
    let mut params = value["parameters"]["params"].clone();
    params["ordering"] = json!({"kind":"closed","seam":"seam","next":"next"});
    let selection = SelectionOperation::EdgePathSweep {
        params: Box::new(serde_json::from_value(params).unwrap()),
    };
    let target: program::Target = serde_json::from_value(json!({"source":{"kind":"named","name":"row"},"entity_kind":"edge","min_count":3,"max_count":33})).unwrap();
    let mut commands = vec![
        Command::Operation {
            operation: direct,
            output_prefix: None,
        },
        Command::ApplyToSelection {
            name: "row".into(),
            operation: selection.clone(),
            output_prefix: None,
        },
        Command::ApplyToTarget {
            target,
            operation: selection,
            output_prefix: None,
        },
    ];
    let body = serde_json::from_value(json!({"version":1,"parameters":definition.parameters,"steps":[{"name":"body","action":{"kind":"body","steps":definition.steps,"outputs":{}}}]})).unwrap();
    let boolean = serde_json::from_value(json!({"version":1,"parameters":definition.parameters,"steps":[{"name":"boolean","action":{"kind":"boolean","mode":"union","operand":definition.steps.last().unwrap().action,"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0],"material":0}}]})).unwrap();
    for definition in [definition, body, boolean] {
        assert!(program_uses_edge_path_sweep(&definition));
        for location in 0..3 {
            let mut state = checkpoint();
            state.capabilities = capabilities_before(capability);
            let stored = Some(program::ProgramState {
                definition: definition.clone(),
                base: PolyMesh::default(),
            });
            match location {
                0 => state.content.program = stored,
                1 => state.history[0].before.program = stored,
                _ => state.history[0].after.program = stored,
            }
            let error = Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(capability), "{error}");
        }
        commands.push(Command::DefineProgram {
            program: definition.clone(),
        });
        commands.push(Command::ReplaceProgram {
            program: definition,
        });
    }
    for command in commands {
        assert!(command_uses_edge_path_sweep(&command));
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
            assert!(error.contains(capability), "{error}");
        }
    }
}

#[test]
fn edge_path_sweep_native_replay_regeneration_and_abandoned_branch() {
    let capability = "edge_path_sweep_v1";
    let mut document = Document::new(PolyMesh::default()).unwrap();
    let command = Command::DefineProgram {
        program: edge_path_sweep_native_program(),
    };
    document
        .apply_commands("row", vec![command.clone()], &mut Reference)
        .unwrap();
    let mut reopened = Document::from_json(&document.to_json().unwrap()).unwrap();
    assert!(
        reopened
            .apply_commands("row", vec![command], &mut Reference)
            .unwrap()
            .replayed
    );
    document
        .apply_commands(
            "advance",
            vec![Command::SetParameters {
                values: std::collections::BTreeMap::from([("width".into(), 2.7)]),
            }],
            &mut Reference,
        )
        .unwrap();
    for stage in 0..5 {
        match stage {
            1 => {
                document.undo().unwrap();
            }
            2 => {
                document.redo().unwrap();
            }
            3 => {
                document.undo().unwrap();
                document.undo().unwrap();
            }
            4 => {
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
            _ => {}
        }
        let text = document.to_json().unwrap();
        assert_eq!(Document::from_json(&text).unwrap().to_json().unwrap(), text);
        let mut state = document.state.clone();
        state.capabilities = capabilities_before(capability);
        let error = Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains(capability), "{error}");
    }
}

#[test]
fn edge_path_sweep_legacy_checkpoint_without_usage_accepts_historical_prefix() {
    let mut state = checkpoint();
    state.capabilities = capabilities_before("edge_path_sweep_v1");
    assert!(Document::from_json(&with_valid_checksum(state)).is_ok());
}

fn mirror_weld_native_program() -> program::Program {
    serde_json::from_str(include_str!(
        "../../../../docs/examples/mirror-weld/program.json"
    ))
    .unwrap()
}

#[test]
fn mirror_weld_capability_all_typed_envelopes_nested_and_retained() {
    let capability = "mirror_weld_v1";
    let definition = mirror_weld_native_program();
    let value = crate::schema::contracts()["mirror_weld"]["example"].clone();
    let direct: Operation = serde_json::from_value(value.clone()).unwrap();
    let selection = SelectionOperation::MirrorWeld {
        seam: "seam".into(),
        params: Box::new(serde_json::from_value(value["parameters"]["params"].clone()).unwrap()),
    };
    let target: program::Target = serde_json::from_value(json!({"source":{"kind":"named","name":"row"},"entity_kind":"face","min_count":1,"max_count":4096})).unwrap();
    let mut commands = vec![
        Command::Operation {
            operation: direct,
            output_prefix: None,
        },
        Command::ApplyToSelection {
            name: "row".into(),
            operation: selection.clone(),
            output_prefix: None,
        },
        Command::ApplyToTarget {
            target,
            operation: selection,
            output_prefix: None,
        },
    ];
    let body = serde_json::from_value(json!({"version":1,"parameters":definition.parameters,"steps":[{"name":"body","action":{"kind":"body","steps":definition.steps,"outputs":{}}}]})).unwrap();
    let boolean = serde_json::from_value(json!({"version":1,"parameters":definition.parameters,"steps":[{"name":"boolean","action":{"kind":"boolean","mode":"union","operand":definition.steps.last().unwrap().action,"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0],"material":0}}]})).unwrap();
    for definition in [definition, body, boolean] {
        assert!(program_uses_mirror_weld(&definition));
        for location in 0..3 {
            let mut state = checkpoint();
            state.capabilities = capabilities_before(capability);
            let stored = Some(program::ProgramState {
                definition: definition.clone(),
                base: PolyMesh::default(),
            });
            match location {
                0 => state.content.program = stored,
                1 => state.history[0].before.program = stored,
                _ => state.history[0].after.program = stored,
            }
            let error = Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(capability), "{error}");
        }
        commands.push(Command::DefineProgram {
            program: definition.clone(),
        });
        commands.push(Command::ReplaceProgram {
            program: definition,
        });
    }
    for command in commands {
        assert!(command_uses_mirror_weld(&command));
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
            assert!(error.contains(capability), "{error}");
        }
    }
}

#[test]
fn mirror_weld_native_replay_regeneration_and_abandoned_branch() {
    let capability = "mirror_weld_v1";
    let mut document = Document::new(PolyMesh::default()).unwrap();
    let command = Command::DefineProgram {
        program: mirror_weld_native_program(),
    };
    document
        .apply_commands("row", vec![command.clone()], &mut Reference)
        .unwrap();
    let mut reopened = Document::from_json(&document.to_json().unwrap()).unwrap();
    assert!(
        reopened
            .apply_commands("row", vec![command], &mut Reference)
            .unwrap()
            .replayed
    );
    document
        .apply_commands(
            "advance",
            vec![Command::SetParameters {
                values: std::collections::BTreeMap::from([("reach".into(), 1.25)]),
            }],
            &mut Reference,
        )
        .unwrap();
    for stage in 0..5 {
        match stage {
            1 => {
                document.undo().unwrap();
            }
            2 => {
                document.redo().unwrap();
            }
            3 => {
                document.undo().unwrap();
                document.undo().unwrap();
            }
            4 => {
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
            _ => {}
        }
        let text = document.to_json().unwrap();
        assert_eq!(Document::from_json(&text).unwrap().to_json().unwrap(), text);
        let mut state = document.state.clone();
        state.capabilities = capabilities_before(capability);
        let error = Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains(capability), "{error}");
    }
}

#[test]
fn mirror_weld_legacy_checkpoint_without_usage_accepts_historical_prefix() {
    let mut state = checkpoint();
    state.capabilities = capabilities_before("mirror_weld_v1");
    assert!(Document::from_json(&with_valid_checksum(state)).is_ok());
}

fn cap_boundary_region_native_program() -> program::Program {
    serde_json::from_str(include_str!(
        "../../../../docs/examples/cap-boundary-region/program.json"
    ))
    .unwrap()
}

#[test]
fn cap_boundary_region_capability_all_typed_envelopes_nested_and_retained() {
    let capability = "cap_boundary_region_v1";
    let definition = cap_boundary_region_native_program();
    let value = crate::schema::contracts()["cap_boundary_region"]["example"].clone();
    let direct: Operation = serde_json::from_value(value.clone()).unwrap();
    let selection = SelectionOperation::CapBoundaryRegion {
        holes: vec![crate::program_cap_boundary_region::SelectionHole {
            name: "left_port".into(),
            selection: "seam".into(),
        }],
        params: Box::new(serde_json::from_value(value["parameters"]["params"].clone()).unwrap()),
    };
    let target: program::Target = serde_json::from_value(json!({"source":{"kind":"named","name":"row"},"entity_kind":"edge","min_count":3,"max_count":64})).unwrap();
    let mut commands = vec![
        Command::Operation {
            operation: direct,
            output_prefix: None,
        },
        Command::ApplyToSelection {
            name: "row".into(),
            operation: selection.clone(),
            output_prefix: None,
        },
        Command::ApplyToTarget {
            target,
            operation: selection,
            output_prefix: None,
        },
    ];
    let body = serde_json::from_value(json!({"version":1,"parameters":definition.parameters,"steps":[{"name":"body","action":{"kind":"body","steps":definition.steps,"outputs":{}}}]})).unwrap();
    let boolean = serde_json::from_value(json!({"version":1,"parameters":definition.parameters,"steps":[{"name":"boolean","action":{"kind":"boolean","mode":"union","operand":definition.steps.last().unwrap().action,"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0],"material":0}}]})).unwrap();
    for definition in [definition, body, boolean] {
        assert!(program_uses_cap_boundary_region(&definition));
        for location in 0..3 {
            let mut state = checkpoint();
            state.capabilities = capabilities_before(capability);
            let stored = Some(program::ProgramState {
                definition: definition.clone(),
                base: PolyMesh::default(),
            });
            match location {
                0 => state.content.program = stored,
                1 => state.history[0].before.program = stored,
                _ => state.history[0].after.program = stored,
            }
            let error = Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(capability), "{error}");
        }
        commands.push(Command::DefineProgram {
            program: definition.clone(),
        });
        commands.push(Command::ReplaceProgram {
            program: definition,
        });
    }
    for command in commands {
        assert!(command_uses_cap_boundary_region(&command));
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
            assert!(error.contains(capability), "{error}");
        }
    }
}

#[test]
fn cap_boundary_region_native_replay_regeneration_and_abandoned_branch() {
    let capability = "cap_boundary_region_v1";
    let mut document = Document::new(PolyMesh::default()).unwrap();
    let command = Command::DefineProgram {
        program: cap_boundary_region_native_program(),
    };
    document
        .apply_commands("row", vec![command.clone()], &mut Reference)
        .unwrap();
    let mut reopened = Document::from_json(&document.to_json().unwrap()).unwrap();
    assert!(
        reopened
            .apply_commands("row", vec![command], &mut Reference)
            .unwrap()
            .replayed
    );
    document
        .apply_commands(
            "advance",
            vec![Command::SetParameters {
                values: std::collections::BTreeMap::from([("height".into(), 1.25)]),
            }],
            &mut Reference,
        )
        .unwrap();
    for stage in 0..5 {
        match stage {
            1 => {
                document.undo().unwrap();
            }
            2 => {
                document.redo().unwrap();
            }
            3 => {
                document.undo().unwrap();
                document.undo().unwrap();
            }
            4 => {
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
            _ => {}
        }
        let text = document.to_json().unwrap();
        assert_eq!(Document::from_json(&text).unwrap().to_json().unwrap(), text);
        let mut state = document.state.clone();
        state.capabilities = capabilities_before(capability);
        let error = Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains(capability), "{error}");
    }
}

#[test]
fn cap_boundary_region_legacy_checkpoint_without_usage_accepts_historical_prefix() {
    let mut state = checkpoint();
    state.capabilities = capabilities_before("cap_boundary_region_v1");
    assert!(Document::from_json(&with_valid_checksum(state)).is_ok());
}

fn stitch_boundary_loops_native_program() -> program::Program {
    serde_json::from_str(include_str!(
        "../../../../docs/examples/stitch-boundary-loops/program.json"
    ))
    .unwrap()
}

#[test]
fn stitch_boundary_loops_capability_all_typed_envelopes_nested_and_retained() {
    let capability = "stitch_boundary_loops_v1";
    let definition = stitch_boundary_loops_native_program();
    let value = crate::schema::contracts()["stitch_boundary_loops"]["example"].clone();
    let direct: Operation = serde_json::from_value(value.clone()).unwrap();
    let selection = SelectionOperation::StitchBoundaryLoops {
        moving: "moving".into(),
        params: Box::new(crate::program_stitch_boundary_loops::SelectionParams {
            primary_start: "primary_start".into(),
            moving_start: "moving_start".into(),
            max_displacement: 0.125,
        }),
    };
    let target: program::Target = serde_json::from_value(json!({"source":{"kind":"named","name":"row"},"entity_kind":"edge","min_count":3,"max_count":64})).unwrap();
    let mut commands = vec![
        Command::Operation {
            operation: direct,
            output_prefix: None,
        },
        Command::ApplyToSelection {
            name: "row".into(),
            operation: selection.clone(),
            output_prefix: None,
        },
        Command::ApplyToTarget {
            target,
            operation: selection,
            output_prefix: None,
        },
    ];
    let body = serde_json::from_value(json!({"version":1,"parameters":definition.parameters,"steps":[{"name":"body","action":{"kind":"body","steps":definition.steps,"outputs":{}}}]})).unwrap();
    let boolean = serde_json::from_value(json!({"version":1,"parameters":definition.parameters,"steps":[{"name":"boolean","action":{"kind":"boolean","mode":"union","operand":definition.steps.last().unwrap().action,"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0],"material":0}}]})).unwrap();
    for definition in [definition, body, boolean] {
        assert!(program_uses_stitch_boundary_loops(&definition));
        for location in 0..3 {
            let mut state = checkpoint();
            state.capabilities = capabilities_before(capability);
            let stored = Some(program::ProgramState {
                definition: definition.clone(),
                base: PolyMesh::default(),
            });
            match location {
                0 => state.content.program = stored,
                1 => state.history[0].before.program = stored,
                _ => state.history[0].after.program = stored,
            }
            let error = Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(capability), "{error}");
        }
        commands.push(Command::DefineProgram {
            program: definition.clone(),
        });
        commands.push(Command::ReplaceProgram {
            program: definition,
        });
    }
    for command in commands {
        assert!(command_uses_stitch_boundary_loops(&command));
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
            assert!(error.contains(capability), "{error}");
        }
    }
}

#[test]
fn stitch_boundary_loops_native_replay_regeneration_and_abandoned_branch() {
    let capability = "stitch_boundary_loops_v1";
    let mut document = Document::new(PolyMesh::default()).unwrap();
    let command = Command::DefineProgram {
        program: stitch_boundary_loops_native_program(),
    };
    document
        .apply_commands("row", vec![command.clone()], &mut Reference)
        .unwrap();
    let mut reopened = Document::from_json(&document.to_json().unwrap()).unwrap();
    assert!(
        reopened
            .apply_commands("row", vec![command], &mut Reference)
            .unwrap()
            .replayed
    );
    document
        .apply_commands(
            "advance",
            vec![Command::SetParameters {
                values: std::collections::BTreeMap::from([("collar_length".into(), 0.03125)]),
            }],
            &mut Reference,
        )
        .unwrap();
    for stage in 0..5 {
        match stage {
            1 => {
                document.undo().unwrap();
            }
            2 => {
                document.redo().unwrap();
            }
            3 => {
                document.undo().unwrap();
                document.undo().unwrap();
            }
            4 => {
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
            _ => {}
        }
        let text = document.to_json().unwrap();
        assert_eq!(Document::from_json(&text).unwrap().to_json().unwrap(), text);
        let mut state = document.state.clone();
        state.capabilities = capabilities_before(capability);
        let error = Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains(capability), "{error}");
    }
}

#[test]
fn stitch_boundary_loops_legacy_checkpoint_without_usage_accepts_historical_prefix() {
    let mut state = checkpoint();
    state.capabilities = capabilities_before("stitch_boundary_loops_v1");
    assert!(Document::from_json(&with_valid_checksum(state)).is_ok());
}

fn plane_trim_native_program() -> program::Program {
    serde_json::from_str(include_str!(
        "../../../../docs/examples/plane-trim/program.json"
    ))
    .unwrap()
}

#[test]
fn plane_trim_capability_all_typed_envelopes_nested_and_retained() {
    let capability = "plane_trim_v1";
    let definition = plane_trim_native_program();
    let value = crate::schema::contracts()["plane_trim"]["example"].clone();
    let direct: Operation = serde_json::from_value(value.clone()).unwrap();
    let selection = SelectionOperation::PlaneTrim {
        params: Box::new(serde_json::from_value(value["parameters"]["params"].clone()).unwrap()),
    };
    let target: program::Target = serde_json::from_value(json!({"source":{"kind":"named","name":"row"},"entity_kind":"face","min_count":1,"max_count":2048})).unwrap();
    let mut commands = vec![
        Command::Operation {
            operation: direct,
            output_prefix: None,
        },
        Command::ApplyToSelection {
            name: "row".into(),
            operation: selection.clone(),
            output_prefix: None,
        },
        Command::ApplyToTarget {
            target,
            operation: selection,
            output_prefix: None,
        },
    ];
    let body = serde_json::from_value(json!({"version":1,"parameters":definition.parameters,"steps":[{"name":"body","action":{"kind":"body","steps":definition.steps,"outputs":{}}}]})).unwrap();
    let boolean = serde_json::from_value(json!({"version":1,"parameters":definition.parameters,"steps":[{"name":"boolean","action":{"kind":"boolean","mode":"union","operand":definition.steps.last().unwrap().action,"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0],"material":0}}]})).unwrap();
    for definition in [definition, body, boolean] {
        assert!(program_uses_plane_trim(&definition));
        for location in 0..3 {
            let mut state = checkpoint();
            state.capabilities = capabilities_before(capability);
            let stored = Some(program::ProgramState {
                definition: definition.clone(),
                base: PolyMesh::default(),
            });
            match location {
                0 => state.content.program = stored,
                1 => state.history[0].before.program = stored,
                _ => state.history[0].after.program = stored,
            }
            let error = Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(capability), "{error}");
        }
        commands.push(Command::DefineProgram {
            program: definition.clone(),
        });
        commands.push(Command::ReplaceProgram {
            program: definition,
        });
    }
    for command in commands {
        assert!(command_uses_plane_trim(&command));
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
            assert!(error.contains(capability), "{error}");
        }
    }
}

#[test]
fn plane_trim_native_replay_regeneration_and_abandoned_branch() {
    let capability = "plane_trim_v1";
    let mut document = Document::new(PolyMesh::default()).unwrap();
    let command = Command::DefineProgram {
        program: plane_trim_native_program(),
    };
    document
        .apply_commands("row", vec![command.clone()], &mut Reference)
        .unwrap();
    let mut reopened = Document::from_json(&document.to_json().unwrap()).unwrap();
    assert!(
        reopened
            .apply_commands("row", vec![command], &mut Reference)
            .unwrap()
            .replayed
    );
    document
        .apply_commands(
            "advance",
            vec![Command::SetParameters {
                values: std::collections::BTreeMap::from([("plane_height".into(), 1.25)]),
            }],
            &mut Reference,
        )
        .unwrap();
    for stage in 0..5 {
        match stage {
            1 => {
                document.undo().unwrap();
            }
            2 => {
                document.redo().unwrap();
            }
            3 => {
                document.undo().unwrap();
                document.undo().unwrap();
            }
            4 => {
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
            _ => {}
        }
        let text = document.to_json().unwrap();
        assert_eq!(Document::from_json(&text).unwrap().to_json().unwrap(), text);
        let mut state = document.state.clone();
        state.capabilities = capabilities_before(capability);
        let error = Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains(capability), "{error}");
    }
}

#[test]
fn plane_trim_legacy_checkpoint_without_usage_accepts_historical_prefix() {
    let mut state = checkpoint();
    state.capabilities = capabilities_before("plane_trim_v1");
    assert!(Document::from_json(&with_valid_checksum(state)).is_ok());
}

fn extrude_section_native_program() -> program::Program {
    serde_json::from_str(include_str!(
        "../../../../docs/examples/extrude-section/program.json"
    ))
    .unwrap()
}

#[test]
fn extrude_section_capability_all_typed_envelopes_nested_and_retained() {
    let capability = "extrude_section_v1";
    let definition = extrude_section_native_program();
    let value = crate::schema::contracts()["extrude_section"]["example"].clone();
    let direct: Operation = serde_json::from_value(value.clone()).unwrap();
    let selection = SelectionOperation::ExtrudeSection {
        params: Box::new(serde_json::from_value(value["parameters"]["params"].clone()).unwrap()),
    };
    let target: program::Target = serde_json::from_value(json!({"source":{"kind":"named","name":"row"},"entity_kind":"face","min_count":1,"max_count":2048})).unwrap();
    let mut commands = vec![
        Command::Operation {
            operation: direct,
            output_prefix: None,
        },
        Command::ApplyToSelection {
            name: "row".into(),
            operation: selection.clone(),
            output_prefix: None,
        },
        Command::ApplyToTarget {
            target,
            operation: selection,
            output_prefix: None,
        },
    ];
    let body = serde_json::from_value(json!({"version":1,"parameters":definition.parameters,"steps":[{"name":"body","action":{"kind":"body","steps":definition.steps,"outputs":{}}}]})).unwrap();
    let boolean = serde_json::from_value(json!({"version":1,"parameters":definition.parameters,"steps":[{"name":"boolean","action":{"kind":"boolean","mode":"union","operand":definition.steps.last().unwrap().action,"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0],"material":0}}]})).unwrap();
    for definition in [definition, body, boolean] {
        assert!(program_uses_extrude_section(&definition));
        for location in 0..3 {
            let mut state = checkpoint();
            state.capabilities = capabilities_before(capability);
            let stored = Some(program::ProgramState {
                definition: definition.clone(),
                base: PolyMesh::default(),
            });
            match location {
                0 => state.content.program = stored,
                1 => state.history[0].before.program = stored,
                _ => state.history[0].after.program = stored,
            }
            let error = Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(capability), "{error}");
        }
        commands.push(Command::DefineProgram {
            program: definition.clone(),
        });
        commands.push(Command::ReplaceProgram {
            program: definition,
        });
    }
    for command in commands {
        assert!(command_uses_extrude_section(&command));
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
            assert!(error.contains(capability), "{error}");
        }
    }
}

#[test]
fn extrude_section_native_replay_regeneration_and_abandoned_branch() {
    let capability = "extrude_section_v1";
    let mut document = Document::new(PolyMesh::default()).unwrap();
    let command = Command::DefineProgram {
        program: extrude_section_native_program(),
    };
    document
        .apply_commands("row", vec![command.clone()], &mut Reference)
        .unwrap();
    let mut reopened = Document::from_json(&document.to_json().unwrap()).unwrap();
    assert!(
        reopened
            .apply_commands("row", vec![command], &mut Reference)
            .unwrap()
            .replayed
    );
    document
        .apply_commands(
            "advance",
            vec![Command::SetParameters {
                values: std::collections::BTreeMap::from([("plane_height".into(), 1.5)]),
            }],
            &mut Reference,
        )
        .unwrap();
    for stage in 0..5 {
        match stage {
            1 => {
                document.undo().unwrap();
            }
            2 => {
                document.redo().unwrap();
            }
            3 => {
                document.undo().unwrap();
                document.undo().unwrap();
            }
            4 => {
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
            _ => {}
        }
        let text = document.to_json().unwrap();
        assert_eq!(Document::from_json(&text).unwrap().to_json().unwrap(), text);
        let mut state = document.state.clone();
        state.capabilities = capabilities_before(capability);
        let error = Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains(capability), "{error}");
    }
}

#[test]
fn extrude_section_legacy_checkpoint_without_usage_accepts_historical_prefix() {
    let mut state = checkpoint();
    state.capabilities = capabilities_before("extrude_section_v1");
    assert!(Document::from_json(&with_valid_checksum(state)).is_ok());
}

fn shell_holed_sheet_native_program() -> program::Program {
    serde_json::from_str(include_str!(
        "../../../../docs/examples/shell-holed-sheet/program.json"
    ))
    .unwrap()
}

#[test]
fn shell_holed_sheet_capability_all_typed_envelopes_nested_and_retained() {
    let capability = "shell_holed_sheet_v1";
    let definition = shell_holed_sheet_native_program();
    let value = crate::schema::contracts()["shell_holed_sheet"]["example"].clone();
    let direct: Operation = serde_json::from_value(value.clone()).unwrap();
    let selection: SelectionOperation = serde_json::from_value(json!({
        "kind":"shell_holed_sheet", "params":value["parameters"]["params"]
    }))
    .unwrap();
    let target: program::Target = serde_json::from_value(json!({"source":{"kind":"named","name":"row"},"entity_kind":"face","min_count":1,"max_count":2048})).unwrap();
    let mut commands = vec![
        Command::Operation {
            operation: direct,
            output_prefix: None,
        },
        Command::ApplyToSelection {
            name: "row".into(),
            operation: selection.clone(),
            output_prefix: None,
        },
        Command::ApplyToTarget {
            target,
            operation: selection,
            output_prefix: None,
        },
    ];
    let body = serde_json::from_value(json!({"version":1,"parameters":definition.parameters,"steps":[{"name":"body","action":{"kind":"body","steps":definition.steps,"outputs":{}}}]})).unwrap();
    let boolean = serde_json::from_value(json!({"version":1,"parameters":definition.parameters,"steps":[{"name":"boolean","action":{"kind":"boolean","mode":"union","operand":definition.steps.last().unwrap().action,"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0],"material":0}}]})).unwrap();
    for definition in [definition, body, boolean] {
        assert!(program_uses_shell_holed_sheet(&definition));
        for location in 0..3 {
            let mut state = checkpoint();
            state.capabilities = capabilities_before(capability);
            let stored = Some(program::ProgramState {
                definition: definition.clone(),
                base: PolyMesh::default(),
            });
            match location {
                0 => state.content.program = stored,
                1 => state.history[0].before.program = stored,
                _ => state.history[0].after.program = stored,
            }
            let error = Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(capability), "{error}");
        }
        commands.push(Command::DefineProgram {
            program: definition.clone(),
        });
        commands.push(Command::ReplaceProgram {
            program: definition,
        });
    }
    for command in commands {
        assert!(command_uses_shell_holed_sheet(&command));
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
            assert!(error.contains(capability), "{error}");
        }
    }
}

#[test]
fn shell_holed_sheet_native_replay_regeneration_and_abandoned_branch() {
    let capability = "shell_holed_sheet_v1";
    let mut document = Document::new(PolyMesh::default()).unwrap();
    let command = Command::DefineProgram {
        program: shell_holed_sheet_native_program(),
    };
    document
        .apply_commands("row", vec![command.clone()], &mut Reference)
        .unwrap();
    let mut reopened = Document::from_json(&document.to_json().unwrap()).unwrap();
    assert!(
        reopened
            .apply_commands("row", vec![command], &mut Reference)
            .unwrap()
            .replayed
    );
    document
        .apply_commands(
            "advance",
            vec![Command::SetParameters {
                values: std::collections::BTreeMap::from([("thickness".into(), 0.375)]),
            }],
            &mut Reference,
        )
        .unwrap();
    for stage in 0..5 {
        match stage {
            1 => {
                document.undo().unwrap();
            }
            2 => {
                document.redo().unwrap();
            }
            3 => {
                document.undo().unwrap();
                document.undo().unwrap();
            }
            4 => {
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
            _ => {}
        }
        let text = document.to_json().unwrap();
        assert_eq!(Document::from_json(&text).unwrap().to_json().unwrap(), text);
        let mut state = document.state.clone();
        state.capabilities = capabilities_before(capability);
        let error = Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains(capability), "{error}");
    }
}

#[test]
fn shell_holed_sheet_legacy_checkpoint_without_usage_accepts_historical_prefix() {
    let mut state = checkpoint();
    state.capabilities = capabilities_before("shell_holed_sheet_v1");
    assert!(Document::from_json(&with_valid_checksum(state)).is_ok());
}

fn parting_cut_native_program() -> program::Program {
    serde_json::from_str(include_str!(
        "../../../../docs/examples/parting-cut/program.json"
    ))
    .unwrap()
}

#[test]
fn parting_cut_capability_all_typed_envelopes_nested_and_retained() {
    let capability = "parting_cut_v1";
    let definition = parting_cut_native_program();
    let value = crate::schema::contracts()["parting_cut"]["example"].clone();
    let direct: Operation = serde_json::from_value(value.clone()).unwrap();
    let selection: SelectionOperation = serde_json::from_value(json!({
        "kind":"parting_cut", "params":value["parameters"]["params"]
    }))
    .unwrap();
    let target: program::Target = serde_json::from_value(json!({"source":{"kind":"named","name":"row"},"entity_kind":"face","min_count":1,"max_count":2048})).unwrap();
    let mut commands = vec![
        Command::Operation {
            operation: direct,
            output_prefix: None,
        },
        Command::ApplyToSelection {
            name: "row".into(),
            operation: selection.clone(),
            output_prefix: None,
        },
        Command::ApplyToTarget {
            target,
            operation: selection,
            output_prefix: None,
        },
    ];
    let body = serde_json::from_value(json!({"version":1,"parameters":definition.parameters,"steps":[{"name":"body","action":{"kind":"body","steps":definition.steps,"outputs":{}}}]})).unwrap();
    let boolean = serde_json::from_value(json!({"version":1,"parameters":definition.parameters,"steps":[{"name":"boolean","action":{"kind":"boolean","mode":"union","operand":definition.steps[3].action,"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0],"material":0}}]})).unwrap();
    for definition in [definition, body, boolean] {
        assert!(program_uses_parting_cut(&definition));
        for location in 0..3 {
            let mut state = checkpoint();
            state.capabilities = capabilities_before(capability);
            let stored = Some(program::ProgramState {
                definition: definition.clone(),
                base: PolyMesh::default(),
            });
            match location {
                0 => state.content.program = stored,
                1 => state.history[0].before.program = stored,
                _ => state.history[0].after.program = stored,
            }
            let error = Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(capability), "{error}");
        }
        commands.push(Command::DefineProgram {
            program: definition.clone(),
        });
        commands.push(Command::ReplaceProgram {
            program: definition,
        });
    }
    for command in commands {
        assert!(command_uses_parting_cut(&command));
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
            assert!(error.contains(capability), "{error}");
        }
    }
}

#[test]
fn parting_cut_native_replay_regeneration_and_abandoned_branch() {
    let capability = "parting_cut_v1";
    let mut document = Document::new(PolyMesh::default()).unwrap();
    let command = Command::DefineProgram {
        program: parting_cut_native_program(),
    };
    document
        .apply_commands("row", vec![command.clone()], &mut Reference)
        .unwrap();
    let mut reopened = Document::from_json(&document.to_json().unwrap()).unwrap();
    assert!(
        reopened
            .apply_commands("row", vec![command], &mut Reference)
            .unwrap()
            .replayed
    );
    document
        .apply_commands(
            "advance",
            vec![Command::SetParameters {
                values: std::collections::BTreeMap::from([("center".into(), 1.25)]),
            }],
            &mut Reference,
        )
        .unwrap();
    for stage in 0..5 {
        match stage {
            1 => {
                document.undo().unwrap();
            }
            2 => {
                document.redo().unwrap();
            }
            3 => {
                document.undo().unwrap();
                document.undo().unwrap();
            }
            4 => {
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
            _ => {}
        }
        let text = document.to_json().unwrap();
        assert_eq!(Document::from_json(&text).unwrap().to_json().unwrap(), text);
        let mut state = document.state.clone();
        state.capabilities = capabilities_before(capability);
        let error = Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains(capability), "{error}");
    }
}

#[test]
fn parting_cut_legacy_checkpoint_without_usage_accepts_historical_prefix() {
    let mut state = checkpoint();
    state.capabilities = capabilities_before("parting_cut_v1");
    assert!(Document::from_json(&with_valid_checksum(state)).is_ok());
}

fn extrude_perforated_region_native_program() -> program::Program {
    serde_json::from_str(include_str!(
        "../../../../docs/examples/extrude-perforated-region/program.json"
    ))
    .unwrap()
}

#[test]
fn extrude_perforated_region_capability_all_typed_envelopes_nested_and_retained() {
    let capability = "extrude_perforated_region_v1";
    let definition = extrude_perforated_region_native_program();
    let value = crate::schema::contracts()["extrude_perforated_region"]["example"].clone();
    let direct: Operation = serde_json::from_value(value.clone()).unwrap();
    let selection: SelectionOperation = serde_json::from_value(json!({
        "kind":"extrude_perforated_region", "holes":[{"name":"vent","selection":"vent_edges","expected_count":4}], "params":value["parameters"]["params"]
    }))
    .unwrap();
    let target: program::Target = serde_json::from_value(json!({"source":{"kind":"named","name":"row"},"entity_kind":"face","min_count":1,"max_count":2048})).unwrap();
    let mut commands = vec![
        Command::Operation {
            operation: direct,
            output_prefix: None,
        },
        Command::ApplyToSelection {
            name: "row".into(),
            operation: selection.clone(),
            output_prefix: None,
        },
        Command::ApplyToTarget {
            target,
            operation: selection,
            output_prefix: None,
        },
    ];
    let body = serde_json::from_value(json!({"version":1,"parameters":definition.parameters,"steps":[{"name":"body","action":{"kind":"body","steps":definition.steps,"outputs":{}}}]})).unwrap();
    let boolean = serde_json::from_value(json!({"version":1,"parameters":definition.parameters,"steps":[{"name":"boolean","action":{"kind":"boolean","mode":"union","operand":definition.steps.iter().find(|s| matches!(s.action,program::Action::Edit{operation:program::Edit::ExtrudePerforatedRegion{..},..})).unwrap().action,"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0],"material":0}}]})).unwrap();
    for definition in [definition, body, boolean] {
        assert!(program_uses_extrude_perforated_region(&definition));
        for location in 0..3 {
            let mut state = checkpoint();
            state.capabilities = capabilities_before(capability);
            let stored = Some(program::ProgramState {
                definition: definition.clone(),
                base: PolyMesh::default(),
            });
            match location {
                0 => state.content.program = stored,
                1 => state.history[0].before.program = stored,
                _ => state.history[0].after.program = stored,
            }
            let error = Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(capability), "{error}");
        }
        commands.push(Command::DefineProgram {
            program: definition.clone(),
        });
        commands.push(Command::ReplaceProgram {
            program: definition,
        });
    }
    for command in commands {
        assert!(command_uses_extrude_perforated_region(&command));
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
            assert!(error.contains(capability), "{error}");
        }
    }
}

#[test]
fn extrude_perforated_region_native_replay_regeneration_and_abandoned_branch() {
    let capability = "extrude_perforated_region_v1";
    let mut document = Document::new(PolyMesh::default()).unwrap();
    let command = Command::DefineProgram {
        program: extrude_perforated_region_native_program(),
    };
    document
        .apply_commands("row", vec![command.clone()], &mut Reference)
        .unwrap();
    let mut reopened = Document::from_json(&document.to_json().unwrap()).unwrap();
    assert!(
        reopened
            .apply_commands("row", vec![command], &mut Reference)
            .unwrap()
            .replayed
    );
    document
        .apply_commands(
            "advance",
            vec![Command::SetParameters {
                values: std::collections::BTreeMap::from([("lift".into(), 0.75)]),
            }],
            &mut Reference,
        )
        .unwrap();
    for stage in 0..5 {
        match stage {
            1 => {
                document.undo().unwrap();
            }
            2 => {
                document.redo().unwrap();
            }
            3 => {
                document.undo().unwrap();
                document.undo().unwrap();
            }
            4 => {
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
            _ => {}
        }
        let text = document.to_json().unwrap();
        assert_eq!(Document::from_json(&text).unwrap().to_json().unwrap(), text);
        let mut state = document.state.clone();
        state.capabilities = capabilities_before(capability);
        let error = Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains(capability), "{error}");
    }
}

#[test]
fn extrude_perforated_region_legacy_checkpoint_without_usage_accepts_historical_prefix() {
    let mut state = checkpoint();
    state.capabilities = capabilities_before("extrude_perforated_region_v1");
    assert!(Document::from_json(&with_valid_checksum(state)).is_ok());
}

// Shared ledger scan equivalence is checked against independent historical
// recursive predicates, not a second production marker table.
fn ledger_kind_historical_use(upgrade: &CapabilityUpgrade, state: &Checkpoint) -> bool {
    match &upgrade.in_use {
        CapabilityUse::Check(check) => check(state),
        CapabilityUse::LedgerKinds { oracle, .. } | CapabilityUse::LedgerValue { oracle, .. } => {
            oracle(&serde_json::to_value(&state.content).unwrap())
                || state
                    .history
                    .iter()
                    .any(|row| oracle(&serde_json::to_value(row).unwrap()))
                || state
                    .requests
                    .values()
                    .any(|row| oracle(&serde_json::to_value(row).unwrap()))
        }
    }
}
fn ledger_kind_historical_migration(state: &mut Checkpoint) -> Result<()> {
    let current = capabilities();
    let prefix = state.capabilities.len();
    if prefix < BASE_CAPABILITIES.len() || !current.starts_with(&state.capabilities) {
        return Ok(());
    }
    for upgrade in &CAPABILITY_UPGRADES[prefix - BASE_CAPABILITIES.len()..] {
        if ledger_kind_historical_use(upgrade, state) {
            return Err(DocumentError::Invalid(upgrade.diagnostic.into()));
        }
        state.capabilities.push(upgrade.name.into());
    }
    Ok(())
}
fn ledger_kind_compare_migrations(state: Checkpoint) -> Option<String> {
    let mut indexed = state.clone();
    let mut historical = state;
    let a = migrate_capabilities(&mut indexed)
        .err()
        .map(|e| e.to_string());
    let b = ledger_kind_historical_migration(&mut historical)
        .err()
        .map(|e| e.to_string());
    assert_eq!(a, b);
    assert_eq!(
        serde_json::to_value(indexed).unwrap(),
        serde_json::to_value(historical).unwrap()
    );
    a
}
#[test]
fn native_ledger_contextual_rows_match_historical_field_and_nesting_rules() {
    let values = [
        json!({"kind":"inset_region","parameters":{"attribute_policy":"generated_charts"}}),
        json!({"kind":"inset_region","parameters":{"attribute_policy":"preserve"}}),
        json!({"kind":"multi_sweep","shape":{"holes":[[0,1]]}}),
        json!({"kind":"multi_sweep","shape":{"holes":[]}}),
        json!({"kind":"dimensional_profile_junction","params":{"background_mapping":"normal_offset"}}),
        json!({"kind":"dimensional_profile_junction","params":{"background_mapping":"nearest"}}),
        json!({"kind":"open_section_sweep","parameters":{"params":{"topology":"quads"}}}),
        json!({"kind":"open_section_sweep","parameters":{"params":{"topology":"triangles"}}}),
        json!({"kind":"remesh_density","params":{"quality":null}}),
        json!({"kind":"remesh_triangles","params":{"quality":{}}}),
        json!({"source":{"kind":"intersection"},"entity_kind":"face"}),
        json!({"source":{"kind":"intersection"}}),
        json!({"command":"select_target","components":{"body":[]}}),
        json!({"goals":null,"command":"check_goals"}),
        json!({"game_attributes":null,"components":{}}),
    ];
    for upgrade in CAPABILITY_UPGRADES {
        let CapabilityUse::LedgerValue { oracle, .. } = &upgrade.in_use else {
            continue;
        };
        for value in &values {
            for wrapped in [
                value.clone(),
                json!({"metadata":[value]}),
                json!(value.to_string()),
            ] {
                let mut usage = LedgerUsage::requested(std::slice::from_ref(upgrade));
                usage.row(&wrapped);
                assert_eq!(
                    usage.predicates[0].found,
                    oracle(&wrapped),
                    "{}: {wrapped}",
                    upgrade.name
                );
                usage.row(&serde_json::Value::Null);
                assert_eq!(usage.predicates[0].found, oracle(&wrapped));
            }
        }
    }
}
#[test]
fn native_ledger_kinds_every_literal_nested_arrays_maps_escapes_and_metadata_match_oracles() {
    for upgrade in CAPABILITY_UPGRADES {
        let CapabilityUse::LedgerKinds { kinds, oracle } = &upgrade.in_use else {
            continue;
        };
        for marker in *kinds {
            let escaped: serde_json::Value = serde_json::from_str(&format!(
                r#"{{"ki\u006ed":"\u{:04x}{}"}}"#,
                marker.as_bytes()[0],
                &marker[1..]
            ))
            .unwrap();
            let shapes = [
                json!({"kind":marker}),
                json!({"metadata":{"deep":[null,7,{"kind":marker}]}}),
                json!({"kind":[{"kind":marker}]}),
                escaped,
                json!({"kind":format!("{marker}_suffix")}),
                json!({"Kind":marker}),
                json!({"kind":7}),
                json!({"kind":null}),
                json!({"metadata":serde_json::to_string(&json!({"kind":marker})).unwrap()}),
                json!({"kind":format!(" {marker}")}),
            ];
            for value in shapes {
                let mut indexed = LedgerUsage::requested(std::slice::from_ref(upgrade));
                indexed.visit(&value);
                assert_eq!(
                    indexed.any(kinds),
                    oracle(&value),
                    "{}: {value}",
                    upgrade.name
                );
            }
        }
    }
    let mut all = LedgerUsage::requested(CAPABILITY_UPGRADES);
    let value =
        json!({"metadata":all.kinds.iter().map(|kind|json!({"kind":kind})).collect::<Vec<_>>()});
    all.visit(&value);
    assert!(
        all.found.iter().all(|v| *v),
        "must collect every requested marker, not only first match"
    );
    assert!(CAPABILITY_UPGRADES.iter().all(|u| match &u.in_use {
        CapabilityUse::LedgerKinds { kinds, .. } => all.any(kinds),
        _ => true,
    }));
}
#[test]
fn native_ledger_kinds_complete_current_history_and_abandoned_rows_match_oracles() {
    let original = checkpoint();
    // Backend metadata contains escaped JSON text, not an object.kind marker.
    let mut metadata = original.clone();
    metadata.capabilities = BASE_CAPABILITIES.iter().map(|s| (*s).to_owned()).collect();
    metadata.history[0].receipt.backend = r#"metadata {"kind":"rounded_bevel"}"#.into();
    metadata.requests.get_mut("box").unwrap().receipt.backend =
        r#"\u007b\"kind\":\"rounded_bevel\"\u007d"#.into();
    assert!(ledger_kind_compare_migrations(metadata).is_none());
    let operation: Operation =
        serde_json::from_value(crate::schema::contracts()["rounded_bevel"]["example"].clone())
            .unwrap();
    let command = Command::Operation {
        operation,
        output_prefix: None,
    };
    let target = json!({"source":{"kind":"output","step":"source","role":"edges"},"entity_kind":"edge","min_count":1,"max_count":64});
    let nested:program::Program=serde_json::from_value(json!({"version":1,"parameters":{},"steps":[{"name":"body","action":{"kind":"body","steps":[{"name":"round","action":{"kind":"edit","target":target,"operation":{"kind":"rounded_bevel","width":0.1,"segments":3}}}],"outputs":{}}}]})).unwrap();
    for location in 0..5 {
        let mut state = original.clone();
        state.capabilities = capabilities_before("rounded_bevel_v1");
        match location {
            0 => {
                state.content.program = Some(program::ProgramState {
                    definition: nested.clone(),
                    base: PolyMesh::default(),
                })
            }
            1 => {
                state.history[0].before.program = Some(program::ProgramState {
                    definition: nested.clone(),
                    base: PolyMesh::default(),
                })
            }
            2 => {
                state.history[0].after.program = Some(program::ProgramState {
                    definition: nested.clone(),
                    base: PolyMesh::default(),
                })
            }
            3 => state.history[0].commands = vec![command.clone()],
            _ => {
                state.history.clear();
                state.cursor = 0;
                state.requests.get_mut("box").unwrap().commands = vec![command.clone()];
            }
        }
        let usage = LedgerUsage::collect(&state, CAPABILITY_UPGRADES);
        for upgrade in CAPABILITY_UPGRADES {
            if let CapabilityUse::LedgerKinds { kinds, .. } = &upgrade.in_use {
                assert_eq!(
                    usage.any(kinds),
                    ledger_kind_historical_use(upgrade, &state),
                    "{} location{location}",
                    upgrade.name
                );
            }
        }
        assert!(
            ledger_kind_compare_migrations(state.clone())
                .unwrap()
                .contains("rounded_bevel_v1")
        );
        let error = Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains("rounded_bevel_v1"), "{error}");
    }
}
#[test]
fn native_ledger_kinds_preserve_multi_missing_precedence_current_and_invalid_prefix_paths() {
    let command = |name: &str| Command::Operation {
        operation: serde_json::from_value(crate::schema::contracts()[name]["example"].clone())
            .unwrap(),
        output_prefix: None,
    };
    let mut state = checkpoint();
    state.capabilities = capabilities_before("opening_rims_v1");
    state.history[0].commands = vec![command("rounded_bevel"), command("opening_rim")];
    assert!(
        ledger_kind_compare_migrations(state)
            .unwrap()
            .contains("opening_rims_v1")
    );
    // The earlier context-sensitive attribute-policy guard keeps precedence over
    // any later pure kind, even though the latter marker is also present.
    let mut value = crate::schema::contracts()["bevel_profile"]["example"].clone();
    value["parameters"]["attribute_policy"] = json!("generated_charts");
    let mut state = checkpoint();
    state.capabilities = capabilities_before("finishing_attributes_v1");
    state.history[0].commands = vec![
        command("rounded_bevel"),
        Command::Operation {
            operation: serde_json::from_value(value).unwrap(),
            output_prefix: None,
        },
    ];
    assert!(
        ledger_kind_compare_migrations(state)
            .unwrap()
            .contains("finishing_attributes_v1")
    );
    let state = checkpoint();
    assert!(ledger_kind_compare_migrations(state.clone()).is_none());
    for prefix in [
        vec![],
        vec!["unknown".into()],
        {
            let mut p = capabilities();
            p.swap(0, 1);
            p
        },
        {
            let mut p = capabilities();
            p.push("future_v1".into());
            p
        },
    ] {
        let mut broken = state.clone();
        broken.capabilities = prefix;
        assert!(ledger_kind_compare_migrations(broken).is_none());
    }
    let mut legacy = state;
    legacy.capabilities = capabilities_before("angled_modeling_v1");
    let loaded = Document::from_json(&with_valid_checksum(legacy)).unwrap();
    assert_eq!(loaded.state.capabilities, capabilities());
    let text = loaded.to_json().unwrap();
    assert_eq!(Document::from_json(&text).unwrap().to_json().unwrap(), text);
}

fn inset_perforated_surface_region_native_program() -> program::Program {
    serde_json::from_str(include_str!(
        "../../../../docs/examples/inset-perforated-surface-region/program.json"
    ))
    .unwrap()
}

#[test]
fn inset_perforated_surface_region_capability_all_typed_envelopes_nested_and_retained() {
    let capability = "inset_perforated_surface_region_v1";
    let definition = inset_perforated_surface_region_native_program();
    let value = crate::schema::contracts()["inset_perforated_surface_region"]["example"].clone();
    let direct: Operation = serde_json::from_value(value.clone()).unwrap();
    let selection: SelectionOperation = serde_json::from_value(json!({
        "kind":"inset_perforated_surface_region", "holes":[{"name":"vent","selection":"vent_edges","expected_count":4}], "params":value["parameters"]["params"]
    }))
    .unwrap();
    let target: program::Target = serde_json::from_value(json!({"source":{"kind":"named","name":"row"},"entity_kind":"face","min_count":1,"max_count":2048})).unwrap();
    let mut commands = vec![
        Command::Operation {
            operation: direct,
            output_prefix: None,
        },
        Command::ApplyToSelection {
            name: "row".into(),
            operation: selection.clone(),
            output_prefix: None,
        },
        Command::ApplyToTarget {
            target,
            operation: selection,
            output_prefix: None,
        },
    ];
    let body = serde_json::from_value(json!({"version":1,"parameters":definition.parameters,"steps":[{"name":"body","action":{"kind":"body","steps":definition.steps,"outputs":{}}}]})).unwrap();
    let boolean = serde_json::from_value(json!({"version":1,"parameters":definition.parameters,"steps":[{"name":"boolean","action":{"kind":"boolean","mode":"union","operand":definition.steps.iter().find(|s| matches!(s.action,program::Action::Edit{operation:program::Edit::InsetPerforatedSurfaceRegion{..},..})).unwrap().action,"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0],"material":0}}]})).unwrap();
    for definition in [definition, body, boolean] {
        assert!(program_uses_inset_perforated_surface_region(&definition));
        for location in 0..3 {
            let mut state = checkpoint();
            state.capabilities = capabilities_before(capability);
            let stored = Some(program::ProgramState {
                definition: definition.clone(),
                base: PolyMesh::default(),
            });
            match location {
                0 => state.content.program = stored,
                1 => state.history[0].before.program = stored,
                _ => state.history[0].after.program = stored,
            }
            let error = Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(capability), "{error}");
        }
        commands.push(Command::DefineProgram {
            program: definition.clone(),
        });
        commands.push(Command::ReplaceProgram {
            program: definition,
        });
    }
    for command in commands {
        assert!(command_uses_inset_perforated_surface_region(&command));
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
            assert!(error.contains(capability), "{error}");
        }
    }
}

#[test]
fn inset_perforated_surface_region_native_replay_regeneration_and_abandoned_branch() {
    let capability = "inset_perforated_surface_region_v1";
    let mut document = Document::new(PolyMesh::default()).unwrap();
    let command = Command::DefineProgram {
        program: inset_perforated_surface_region_native_program(),
    };
    document
        .apply_commands("row", vec![command.clone()], &mut Reference)
        .unwrap();
    let mut reopened = Document::from_json(&document.to_json().unwrap()).unwrap();
    assert!(
        reopened
            .apply_commands("row", vec![command], &mut Reference)
            .unwrap()
            .replayed
    );
    document
        .apply_commands(
            "advance",
            vec![Command::SetParameters {
                values: std::collections::BTreeMap::from([("width".into(), 0.125)]),
            }],
            &mut Reference,
        )
        .unwrap();
    for stage in 0..5 {
        match stage {
            1 => {
                document.undo().unwrap();
            }
            2 => {
                document.redo().unwrap();
            }
            3 => {
                document.undo().unwrap();
                document.undo().unwrap();
            }
            4 => {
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
            _ => {}
        }
        let text = document.to_json().unwrap();
        assert_eq!(Document::from_json(&text).unwrap().to_json().unwrap(), text);
        let mut state = document.state.clone();
        state.capabilities = capabilities_before(capability);
        let error = Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains(capability), "{error}");
    }
}

#[test]
fn inset_perforated_surface_region_legacy_checkpoint_without_usage_accepts_historical_prefix() {
    let mut state = checkpoint();
    state.capabilities = capabilities_before("inset_perforated_surface_region_v1");
    assert!(Document::from_json(&with_valid_checksum(state)).is_ok());
}

#[test]
fn perforated_inset_capability_is_independent_from_extrusion_suffix() {
    let definition = inset_perforated_surface_region_native_program();
    assert!(program_uses_inset_perforated_surface_region(&definition));
    assert!(!program_uses_extrude_perforated_region(&definition));
    let mut state = checkpoint();
    state.capabilities = capabilities_before("extrude_perforated_region_v1");
    state.content.program = Some(program::ProgramState {
        definition,
        base: PolyMesh::default(),
    });
    let error = Document::from_json(&with_valid_checksum(state))
        .err()
        .unwrap()
        .to_string();
    assert!(
        error.contains("inset_perforated_surface_region_v1"),
        "{error}"
    );
    assert!(!error.contains("extrusions require"), "{error}");
}

fn attributed_boolean_solid_native_program() -> program::Program {
    serde_json::from_str(include_str!(
        "../../../../docs/examples/attributed-boolean-solid/program.json"
    ))
    .unwrap()
}

#[test]
fn attributed_boolean_solid_capability_all_typed_envelopes_nested_and_retained() {
    let capability = "attributed_boolean_solid_v1";
    let definition = attributed_boolean_solid_native_program();
    let value = crate::schema::contracts()["attributed_boolean_solid"]["example"].clone();
    let direct: Operation = serde_json::from_value(value.clone()).unwrap();
    let mut commands = vec![Command::Operation {
        operation: direct,
        output_prefix: None,
    }];
    let body = serde_json::from_value(json!({"version":1,"parameters":definition.parameters,"steps":[{"name":"body","action":{"kind":"body","steps":definition.steps,"outputs":{}}}]})).unwrap();
    let boolean = serde_json::from_value(json!({"version":1,"parameters":definition.parameters,"steps":[{"name":"boolean","action":{"kind":"boolean","mode":"union","operand":definition.steps.iter().find(|s| matches!(s.action,program::Action::AttributedBooleanBody{..})).unwrap().action,"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0],"material":0}}]})).unwrap();
    for definition in [definition, body, boolean] {
        assert!(program_uses_attributed_boolean_solid(&definition));
        for location in 0..3 {
            let mut state = checkpoint();
            state.capabilities = capabilities_before(capability);
            let stored = Some(program::ProgramState {
                definition: definition.clone(),
                base: PolyMesh::default(),
            });
            match location {
                0 => state.content.program = stored,
                1 => state.history[0].before.program = stored,
                _ => state.history[0].after.program = stored,
            }
            let error = Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(capability), "{error}");
        }
        commands.push(Command::DefineProgram {
            program: definition.clone(),
        });
        commands.push(Command::ReplaceProgram {
            program: definition,
        });
    }
    for command in commands {
        assert!(command_uses_attributed_boolean_solid(&command));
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
            assert!(error.contains(capability), "{error}");
        }
    }
}

#[test]
fn attributed_boolean_solid_native_replay_regeneration_and_abandoned_branch() {
    let capability = "attributed_boolean_solid_v1";
    let mut document = Document::new(PolyMesh::default()).unwrap();
    let command = Command::DefineProgram {
        program: attributed_boolean_solid_native_program(),
    };
    document
        .apply_commands("row", vec![command.clone()], &mut Reference)
        .unwrap();
    let mut reopened = Document::from_json(&document.to_json().unwrap()).unwrap();
    assert!(
        reopened
            .apply_commands("row", vec![command], &mut Reference)
            .unwrap()
            .replayed
    );
    document
        .apply_commands(
            "advance",
            vec![Command::SetParameters {
                values: std::collections::BTreeMap::from([("tool_x".into(), 1.)]),
            }],
            &mut Reference,
        )
        .unwrap();
    for stage in 0..5 {
        match stage {
            1 => {
                document.undo().unwrap();
            }
            2 => {
                document.redo().unwrap();
            }
            3 => {
                document.undo().unwrap();
                document.undo().unwrap();
            }
            4 => {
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
            _ => {}
        }
        let text = document.to_json().unwrap();
        assert_eq!(Document::from_json(&text).unwrap().to_json().unwrap(), text);
        let mut state = document.state.clone();
        state.capabilities = capabilities_before(capability);
        let error = Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains(capability), "{error}");
    }
}

#[test]
fn attributed_boolean_solid_legacy_checkpoint_without_usage_accepts_historical_prefix() {
    let mut state = checkpoint();
    state.capabilities = capabilities_before("attributed_boolean_solid_v1");
    assert!(Document::from_json(&with_valid_checksum(state)).is_ok());
}

#[test]
fn attributed_boolean_suffix_independent_of_perforated_inset() {
    let definition = attributed_boolean_solid_native_program();
    assert!(program_uses_attributed_boolean_solid(&definition));
    assert!(!program_uses_inset_perforated_surface_region(&definition));
    let mut state = checkpoint();
    state.capabilities = capabilities_before("inset_perforated_surface_region_v1");
    state.content.program = Some(program::ProgramState {
        definition,
        base: PolyMesh::default(),
    });
    let error = Document::from_json(&with_valid_checksum(state))
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("attributed_boolean_solid_v1"), "{error}");
}

fn copy_face_region_native_program() -> program::Program {
    serde_json::from_str(include_str!(
        "../../../../docs/examples/copy-face-region/program.json"
    ))
    .unwrap()
}

#[test]
fn copy_face_region_capability_all_typed_envelopes_nested_and_retained() {
    let capability = "copy_face_region_v1";
    let definition = copy_face_region_native_program();
    let value = crate::schema::contracts()["copy_face_region"]["example"].clone();
    let direct: Operation = serde_json::from_value(value.clone()).unwrap();
    let selection: SelectionOperation =
        serde_json::from_value(json!({"kind":"copy_face_region","offset":[0,0,0.5]})).unwrap();
    let target: program::Target = serde_json::from_value(json!({"source":{"kind":"named","name":"row"},"entity_kind":"face","min_count":1,"max_count":2048})).unwrap();
    let mut commands = vec![
        Command::Operation {
            operation: direct,
            output_prefix: None,
        },
        Command::ApplyToSelection {
            name: "row".into(),
            operation: selection.clone(),
            output_prefix: None,
        },
        Command::ApplyToTarget {
            target,
            operation: selection,
            output_prefix: None,
        },
    ];
    let body = serde_json::from_value(json!({"version":1,"parameters":definition.parameters,"steps":[{"name":"body","action":{"kind":"body","steps":definition.steps,"outputs":{}}}]})).unwrap();
    let boolean = serde_json::from_value(json!({"version":1,"parameters":definition.parameters,"steps":[{"name":"boolean","action":{"kind":"boolean","mode":"union","operand":definition.steps.iter().find(|s| matches!(s.action,program::Action::Edit{operation:program::Edit::CopyFaceRegion{..},..})).unwrap().action,"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0],"material":0}}]})).unwrap();
    for definition in [definition, body, boolean] {
        assert!(program_uses_copy_face_region(&definition));
        for location in 0..3 {
            let mut state = checkpoint();
            state.capabilities = capabilities_before(capability);
            let stored = Some(program::ProgramState {
                definition: definition.clone(),
                base: PolyMesh::default(),
            });
            match location {
                0 => state.content.program = stored,
                1 => state.history[0].before.program = stored,
                _ => state.history[0].after.program = stored,
            }
            let error = Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(capability), "{error}");
        }
        commands.push(Command::DefineProgram {
            program: definition.clone(),
        });
        commands.push(Command::ReplaceProgram {
            program: definition,
        });
    }
    for command in commands {
        assert!(command_uses_copy_face_region(&command));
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
            assert!(error.contains(capability), "{error}");
        }
    }
}

#[test]
fn copy_face_region_native_replay_regeneration_and_abandoned_branch() {
    let capability = "copy_face_region_v1";
    let mut document = Document::new(PolyMesh::default()).unwrap();
    let command = Command::DefineProgram {
        program: copy_face_region_native_program(),
    };
    document
        .apply_commands("row", vec![command.clone()], &mut Reference)
        .unwrap();
    let mut reopened = Document::from_json(&document.to_json().unwrap()).unwrap();
    assert!(
        reopened
            .apply_commands("row", vec![command], &mut Reference)
            .unwrap()
            .replayed
    );
    document
        .apply_commands(
            "advance",
            vec![Command::SetParameters {
                values: std::collections::BTreeMap::from([("lift".into(), 0.75)]),
            }],
            &mut Reference,
        )
        .unwrap();
    for stage in 0..5 {
        match stage {
            1 => {
                document.undo().unwrap();
            }
            2 => {
                document.redo().unwrap();
            }
            3 => {
                document.undo().unwrap();
                document.undo().unwrap();
            }
            4 => {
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
            _ => {}
        }
        let text = document.to_json().unwrap();
        assert_eq!(Document::from_json(&text).unwrap().to_json().unwrap(), text);
        let mut state = document.state.clone();
        state.capabilities = capabilities_before(capability);
        let error = Document::from_json(&with_valid_checksum(state))
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains(capability), "{error}");
    }
}

#[test]
fn copy_face_region_legacy_checkpoint_without_usage_accepts_historical_prefix() {
    let mut state = checkpoint();
    state.capabilities = capabilities_before("copy_face_region_v1");
    assert!(Document::from_json(&with_valid_checksum(state)).is_ok());
}

#[test]
fn copy_face_region_suffix_independent_of_attributed_boolean() {
    let definition = copy_face_region_native_program();
    assert!(program_uses_copy_face_region(&definition));
    assert!(!program_uses_attributed_boolean_solid(&definition));
    let mut state = checkpoint();
    state.capabilities = capabilities_before("attributed_boolean_solid_v1");
    state.content.program = Some(program::ProgramState {
        definition,
        base: PolyMesh::default(),
    });
    let error = Document::from_json(&with_valid_checksum(state))
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("copy_face_region_v1"), "{error}");
}
