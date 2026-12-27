//! Consolidated integration test harness for `mesh-cli`.
#![forbid(unsafe_code)]

mod common;

#[path = "agent_workflow.rs"]
mod agent_workflow;
#[path = "anatomy_modeling.rs"]
mod anatomy_modeling;
#[path = "angled_workflow.rs"]
mod angled_workflow;
#[path = "append_profile.rs"]
mod append_profile;
#[path = "armor_panel.rs"]
mod armor_panel;
#[path = "armor_plate.rs"]
mod armor_plate;
#[path = "asset_patterns.rs"]
mod asset_patterns;
#[path = "asset_trial_diagnostics.rs"]
mod asset_trial_diagnostics;
#[path = "boolean_workflow.rs"]
mod boolean_workflow;
#[path = "boundary_shape_primitives.rs"]
mod boundary_shape_primitives;
#[path = "character_modeling.rs"]
mod character_modeling;
#[path = "closed_asset_patterns.rs"]
mod closed_asset_patterns;
#[path = "compact_checkpoint.rs"]
mod compact_checkpoint;
#[path = "composable_workflow.rs"]
mod composable_workflow;
#[path = "concave_offsets.rs"]
mod concave_offsets;
#[path = "curve_asset_patterns.rs"]
mod curve_asset_patterns;
#[path = "dimension_target.rs"]
mod dimension_target;
#[path = "edge_frame_primitives.rs"]
mod edge_frame_primitives;
#[path = "edited_opening_rim.rs"]
mod edited_opening_rim;
#[path = "elbow_modeling_primitives.rs"]
mod elbow_modeling_primitives;
#[path = "facial_modeling.rs"]
mod facial_modeling;
#[path = "fitted_panel_gpu.rs"]
mod fitted_panel_gpu;
#[path = "forearm_cleanup.rs"]
mod forearm_cleanup;
#[path = "game_assets.rs"]
mod game_assets;
#[path = "integrated_pockets.rs"]
mod integrated_pockets;
#[path = "local_modeling.rs"]
mod local_modeling;
#[path = "local_modeling_workflow.rs"]
mod local_modeling_workflow;
#[path = "loft_workflow.rs"]
mod loft_workflow;
#[path = "loop_connections.rs"]
mod loop_connections;
#[path = "mcp.rs"]
mod mcp;
#[path = "mechanical_workflow.rs"]
mod mechanical_workflow;
#[path = "mesh_edit_primitives.rs"]
mod mesh_edit_primitives;
#[path = "mesh_edit_workflow.rs"]
mod mesh_edit_workflow;
#[path = "mesh_shaping.rs"]
mod mesh_shaping;
#[path = "modeling_primitives_workflow.rs"]
mod modeling_primitives_workflow;
#[path = "organic_character.rs"]
mod organic_character;
#[path = "panel_seat_gpu.rs"]
mod panel_seat_gpu;
#[path = "precise_features.rs"]
mod precise_features;
#[path = "profile_consumers.rs"]
mod profile_consumers;
#[path = "profile_workflow.rs"]
mod profile_workflow;
#[path = "program.rs"]
mod program;
#[path = "program_gpu.rs"]
mod program_gpu;
#[path = "quad_workflow.rs"]
mod quad_workflow;
#[path = "quality_export_verify.rs"]
mod quality_export_verify;
#[path = "repetition_subdivision_workflow.rs"]
mod repetition_subdivision_workflow;
#[path = "revolve_workflow.rs"]
mod revolve_workflow;
#[path = "shoulder_modeling_primitives.rs"]
mod shoulder_modeling_primitives;
#[path = "shoulder_surface.rs"]
mod shoulder_surface;
#[path = "subassemblies.rs"]
mod subassemblies;
#[path = "subdivision_constrained_form.rs"]
mod subdivision_constrained_form;
#[path = "subdivision_form_controls.rs"]
mod subdivision_form_controls;
#[path = "subdivision_patch_fair.rs"]
mod subdivision_patch_fair;
#[path = "subdivision_surface_control.rs"]
mod subdivision_surface_control;
#[path = "subdivision_topology.rs"]
mod subdivision_topology;
#[path = "surface_asset_attachments.rs"]
mod surface_asset_attachments;
#[path = "surface_detailing_api.rs"]
mod surface_detailing_api;
#[path = "sweep_workflow.rs"]
mod sweep_workflow;
#[path = "textured_quality_export.rs"]
mod textured_quality_export;
#[path = "topology_editing.rs"]
mod topology_editing;
#[path = "uv_authoring_api.rs"]
mod uv_authoring_api;
#[path = "uv_quality.rs"]
mod uv_quality;
#[path = "watch_cmd.rs"]
mod watch_cmd;
#[path = "wrist_topology_primitives.rs"]
mod wrist_topology_primitives;
