//! Native checkpoint serialization and append-only capability migrations.
//!
//! Add a capability at the end of CAPABILITY_UPGRADES with its historical guard
//! and diagnostic. Names and order are part of the native file format. Guards
//! must cover current content, history, and retained requests (including branches).
use super::{
    Checkpoint, Command, Content, Document, DocumentError, Entry, FileEnvelope, MAX_FILE_BYTES,
    NEXT_DOCUMENT, Request, Result, SCHEMA, SelectionOperation, checksum, program,
};
use mesh_model::{FaceShading, Operation, PolyMesh};
use serde::Serialize;
use std::{path::Path, sync::atomic::Ordering};

const BASE_CAPABILITIES: &[&str] = &[
    "polygon_mesh_v1",
    "stable_ids_v1",
    "transactions_v1",
    "named_selections_v1",
    "linear_history_v1",
];

struct CapabilityUpgrade {
    name: &'static str,
    diagnostic: &'static str,
    in_use: fn(&Checkpoint) -> bool,
}

const CAPABILITY_UPGRADES: &[CapabilityUpgrade] = &[
    CapabilityUpgrade {
        name: "construction_program_v1",
        diagnostic: "program data requires construction_program_v1 capability",
        in_use: uses_program_data,
    },
    CapabilityUpgrade {
        name: "profiles_with_holes_v1",
        diagnostic: "profile data requires profiles_with_holes_v1 capability",
        in_use: |state| {
            uses_content_or_commands(state, content_uses_profiles, command_uses_profiles)
        },
    },
    CapabilityUpgrade {
        name: "revolve_v1",
        diagnostic: "revolve data requires revolve_v1 capability",
        in_use: |state| uses_content_or_commands(state, content_uses_revolve, command_uses_revolve),
    },
    CapabilityUpgrade {
        name: "rotational_primitives_v1",
        diagnostic: "constructor data requires rotational_primitives_v1 capability",
        in_use: |state| {
            uses_content_or_commands(state, content_uses_constructors, command_uses_constructors)
        },
    },
    CapabilityUpgrade {
        name: "sweep_v1",
        diagnostic: "sweep data requires sweep_v1 capability",
        in_use: |state| uses_content_or_commands(state, content_uses_sweep, command_uses_sweep),
    },
    CapabilityUpgrade {
        name: "quad_modeling_v1",
        diagnostic: "quad modeling data requires quad_modeling_v1 capability",
        in_use: |state| uses_content_or_commands(state, content_uses_quads, command_uses_quads),
    },
    CapabilityUpgrade {
        name: "solid_tools_v1",
        diagnostic: "solid tool data requires solid_tools_v1 capability",
        in_use: |state| {
            uses_content_or_commands(state, content_uses_solid_tools, command_uses_solid_tools)
        },
    },
    CapabilityUpgrade {
        name: "composable_solids_v1",
        diagnostic: "composable solid data requires composable_solids_v1 capability",
        in_use: |state| {
            uses_content_or_commands(state, content_uses_composable, command_uses_composable)
        },
    },
    CapabilityUpgrade {
        name: "modeling_primitives_v1",
        diagnostic: "new modeling data requires modeling_primitives_v1 capability",
        in_use: |state| uses_content_or_commands(state, content_uses_modeling, uses_modeling),
    },
    CapabilityUpgrade {
        name: "mechanical_modeling_v1",
        diagnostic: "mechanical data requires mechanical_modeling_v1 capability",
        in_use: |state| uses_content_or_commands(state, content_uses_mechanical, uses_mechanical),
    },
    CapabilityUpgrade {
        name: "angled_modeling_v1",
        diagnostic: "angled modeling data requires angled_modeling_v1 capability",
        in_use: |state| uses_ledgers(state, uses_angled, uses_angled, uses_angled),
    },
    CapabilityUpgrade {
        name: "game_assets_v1",
        diagnostic: "game asset data requires game_assets_v1 capability",
        in_use: |state| uses_ledgers(state, uses_game, uses_game, uses_game),
    },
    CapabilityUpgrade {
        name: "modular_game_assets_v1",
        diagnostic: "modular data requires modular_game_assets_v1 capability",
        in_use: |state| uses_ledgers(state, uses_modular, uses_modular, uses_modular),
    },
    CapabilityUpgrade {
        name: "articulated_game_assets_v1",
        diagnostic: "articulated data requires articulated_game_assets_v1 capability",
        in_use: |state| uses_ledgers(state, uses_articulated, uses_articulated, uses_articulated),
    },
    CapabilityUpgrade {
        name: "curved_hard_surface_v1",
        diagnostic: "curved modeling data requires curved_hard_surface_v1 capability",
        in_use: |state| uses_ledgers(state, uses_curved, uses_curved, uses_curved),
    },
    CapabilityUpgrade {
        name: "surface_detailing_v1",
        diagnostic: "surface detailing data requires surface_detailing_v1 capability",
        in_use: |state| uses_ledgers(state, uses_detailing, uses_detailing, uses_detailing),
    },
    CapabilityUpgrade {
        name: "shell_finishing_v1",
        diagnostic: "shell finishing data requires shell_finishing_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_shell_finishing,
                uses_shell_finishing,
                uses_shell_finishing,
            )
        },
    },
    CapabilityUpgrade {
        name: "surface_attachments_v1",
        diagnostic: "surface attachment data requires surface_attachments_v1 capability",
        in_use: |state| uses_ledgers(state, uses_attachments, uses_attachments, uses_attachments),
    },
    CapabilityUpgrade {
        name: "prismatic_bevel_v1",
        diagnostic: "prismatic bevel data requires prismatic_bevel_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_prismatic_bevel,
                uses_prismatic_bevel,
                uses_prismatic_bevel,
            )
        },
    },
    CapabilityUpgrade {
        name: "curved_quad_editing_v1",
        diagnostic: "curved quad editing data requires curved_quad_editing_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_curved_quad_editing,
                uses_curved_quad_editing,
                uses_curved_quad_editing,
            )
        },
    },
    CapabilityUpgrade {
        name: "opening_rims_v1",
        diagnostic: "opening rim data requires opening_rims_v1 capability",
        in_use: |state| uses_ledgers(state, uses_opening_rim, uses_opening_rim, uses_opening_rim),
    },
    CapabilityUpgrade {
        name: "finishing_attributes_v1",
        diagnostic: "generated bevel charts require finishing_attributes_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_finishing_attributes,
                uses_finishing_attributes,
                uses_finishing_attributes,
            )
        },
    },
    CapabilityUpgrade {
        name: "fitted_panels_v1",
        diagnostic: "fitted panel data requires fitted_panels_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_fitted_panels,
                uses_fitted_panels,
                uses_fitted_panels,
            )
        },
    },
    CapabilityUpgrade {
        name: "concave_profile_offsets_v1",
        diagnostic: "miter profile offset data requires concave_profile_offsets_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_concave_offsets,
                uses_concave_offsets,
                uses_concave_offsets,
            )
        },
    },
    CapabilityUpgrade {
        name: "shaped_opening_rims_v1",
        diagnostic: "shaped opening rim data requires shaped_opening_rims_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_shaped_opening_rim,
                uses_shaped_opening_rim,
                uses_shaped_opening_rim,
            )
        },
    },
    CapabilityUpgrade {
        name: "panel_seats_v1",
        diagnostic: "panel seat data requires panel_seats_v1 capability",
        in_use: |state| uses_ledgers(state, uses_panel_seats, uses_panel_seats, uses_panel_seats),
    },
    CapabilityUpgrade {
        name: "profile_append_v1",
        diagnostic: "profile append data requires profile_append_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_profile_append,
                uses_profile_append,
                uses_profile_append,
            )
        },
    },
    CapabilityUpgrade {
        name: "edited_opening_rims_v1",
        diagnostic: "edited opening rim data requires edited_opening_rims_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_edited_opening_rim,
                uses_edited_opening_rim,
                uses_edited_opening_rim,
            )
        },
    },
    CapabilityUpgrade {
        name: "connected_bevel_v1",
        diagnostic: "connected bevel data requires connected_bevel_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_connected_bevel,
                uses_connected_bevel,
                uses_connected_bevel,
            )
        },
    },
    CapabilityUpgrade {
        name: "rounded_bevel_v1",
        diagnostic: "rounded bevel data requires rounded_bevel_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_rounded_bevel,
                uses_rounded_bevel,
                uses_rounded_bevel,
            )
        },
    },
    CapabilityUpgrade {
        name: "integrated_pockets_v1",
        diagnostic: "attributed regions, profile pockets and integrated panel seats require integrated_pockets_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_integrated_pockets,
                uses_integrated_pockets,
                uses_integrated_pockets,
            )
        },
    },
    CapabilityUpgrade {
        name: "feature_finishing_v1",
        diagnostic: "pocket finishing, raised profiles and path features require feature_finishing_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_feature_finishing,
                uses_feature_finishing,
                uses_feature_finishing,
            )
        },
    },
    CapabilityUpgrade {
        name: "closed_features_v1",
        diagnostic: "closed path features, edge flanges, feature patterns and live component selections require closed_features_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_closed_features,
                uses_closed_features,
                uses_closed_features,
            )
        },
    },
    CapabilityUpgrade {
        name: "mesh_edit_primitives_v1",
        diagnostic: "mesh editing primitives and vertex bounds queries require mesh_edit_primitives_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_mesh_edit_primitives,
                uses_mesh_edit_primitives,
                uses_mesh_edit_primitives,
            )
        },
    },
    CapabilityUpgrade {
        name: "local_mesh_modeling_v1",
        diagnostic: "selective face subdivision, individual faces, broader dissolve and knife paths require local_mesh_modeling_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_local_mesh_modeling,
                uses_local_mesh_modeling,
                uses_local_mesh_modeling,
            )
        },
    },
    CapabilityUpgrade {
        name: "topology_editing_v1",
        diagnostic: "face triangulation, triangle-to-quad conversion, vertex slide and ripping require topology_editing_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_topology_editing,
                uses_topology_editing,
                uses_topology_editing,
            )
        },
    },
    CapabilityUpgrade {
        name: "mesh_shaping_v1",
        diagnostic: "shrink/fatten, circularize, loop spacing and spin extrusion require mesh_shaping_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_mesh_shaping,
                uses_mesh_shaping,
                uses_mesh_shaping,
            )
        },
    },
    CapabilityUpgrade {
        name: "edge_frame_primitives_v1",
        diagnostic: "edge loop offsets, wireframes, rounded vertex bevels and spherize require edge_frame_primitives_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_edge_frame_primitives,
                uses_edge_frame_primitives,
                uses_edge_frame_primitives,
            )
        },
    },
    CapabilityUpgrade {
        name: "loop_connections_v1",
        diagnostic: "internal loop offsets, boundary resampling, curved bridges and surface wireframes require loop_connections_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_loop_connections,
                uses_loop_connections,
                uses_loop_connections,
            )
        },
    },
    CapabilityUpgrade {
        name: "boundary_shape_primitives_v1",
        diagnostic: "attached curve extrusion, open offsets, custom-profile bevels and guided fills require boundary_shape_primitives_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_boundary_shapes,
                uses_boundary_shapes,
                uses_boundary_shapes,
            )
        },
    },
    CapabilityUpgrade {
        name: "elbow_modeling_primitives_v1",
        diagnostic: "attached lofts, nonplanar patches, variable shells and angled profiles require elbow_modeling_primitives_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_elbow_modeling,
                uses_elbow_modeling,
                uses_elbow_modeling,
            )
        },
    },
    CapabilityUpgrade {
        name: "shoulder_modeling_primitives_v1",
        diagnostic: "variable bevels, surface blends, quad shells and branch surfaces require shoulder_modeling_primitives_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_shoulder_modeling,
                uses_shoulder_modeling,
                uses_shoulder_modeling,
            )
        },
    },
    CapabilityUpgrade {
        name: "wrist_topology_primitives_v1",
        diagnostic: "tapered bevel tips, quad transitions, quad resampling and surface support loops require wrist_topology_primitives_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_wrist_topology,
                uses_wrist_topology,
                uses_wrist_topology,
            )
        },
    },
    CapabilityUpgrade {
        name: "character_modeling_v1",
        diagnostic: "character shaping, quad flow and retopology require character_modeling_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_character_modeling,
                uses_character_modeling,
                uses_character_modeling,
            )
        },
    },
    CapabilityUpgrade {
        name: "organic_character_tools_v1",
        diagnostic: "projected retopology and triangle remeshing require organic_character_tools_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_organic_character_tools,
                uses_organic_character_tools,
                uses_organic_character_tools,
            )
        },
    },
    CapabilityUpgrade {
        name: "anatomy_modeling_tools_v1",
        diagnostic: "surface tracing, curve sculpting, ARAP deformation and quad junctions require anatomy_modeling_tools_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_anatomy_modeling_tools,
                uses_anatomy_modeling_tools,
                uses_anatomy_modeling_tools,
            )
        },
    },
    CapabilityUpgrade {
        name: "facial_modeling_tools_v1",
        diagnostic: "surface bands, irregular quad fills, density remeshing and volume ARAP require facial_modeling_tools_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_facial_modeling_tools,
                uses_facial_modeling_tools,
                uses_facial_modeling_tools,
            )
        },
    },
    CapabilityUpgrade {
        name: "subdivision_topology_tools_v1",
        diagnostic: "quad patch replacement, inset bands and strip removal require subdivision_topology_tools_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_subdivision_topology_tools,
                uses_subdivision_topology_tools,
                uses_subdivision_topology_tools,
            )
        },
    },
    CapabilityUpgrade {
        name: "quad_region_inset_v1",
        diagnostic: "quad region inset requires quad_region_inset_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_quad_region_inset,
                uses_quad_region_inset,
                uses_quad_region_inset,
            )
        },
    },
    CapabilityUpgrade {
        name: "curved_region_extrusion_v1",
        diagnostic: "curved region extrusion requires curved_region_extrusion_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_curved_region_extrusion,
                uses_curved_region_extrusion,
                uses_curved_region_extrusion,
            )
        },
    },
    CapabilityUpgrade {
        name: "fit_loop_curve_v1",
        diagnostic: "authored loop curve fitting requires fit_loop_curve_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_fit_loop_curve,
                uses_fit_loop_curve,
                uses_fit_loop_curve,
            )
        },
    },
    CapabilityUpgrade {
        name: "extrude_normal_region_v1",
        diagnostic: "surface normal region extrusion requires extrude_normal_region_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_extrude_normal_region,
                uses_extrude_normal_region,
                uses_extrude_normal_region,
            )
        },
    },
    CapabilityUpgrade {
        name: "inset_curved_region_v1",
        diagnostic: "width-driven curved region inset requires inset_curved_region_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_inset_curved_region,
                uses_inset_curved_region,
                uses_inset_curved_region,
            )
        },
    },
    CapabilityUpgrade {
        name: "fit_patch_boundary_v1",
        diagnostic: "boundary-driven patch fitting requires fit_patch_boundary_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_fit_patch_boundary,
                uses_fit_patch_boundary,
                uses_fit_patch_boundary,
            )
        },
    },
    CapabilityUpgrade {
        name: "solved_quad_junction_v1",
        diagnostic: "solved quad junctions require solved_quad_junction_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_solved_quad_junction,
                uses_solved_quad_junction,
                uses_solved_quad_junction,
            )
        },
    },
    CapabilityUpgrade {
        name: "fit_edge_chain_v1",
        diagnostic: "authored edge chain fitting requires fit_edge_chain_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_fit_edge_chain,
                uses_fit_edge_chain,
                uses_fit_edge_chain,
            )
        },
    },
    CapabilityUpgrade {
        name: "partial_quad_strip_remove_v1",
        diagnostic: "partial quad strip removal requires partial_quad_strip_remove_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_partial_quad_strip_remove,
                uses_partial_quad_strip_remove,
                uses_partial_quad_strip_remove,
            )
        },
    },
    CapabilityUpgrade {
        name: "solved_partial_quad_strip_remove_v1",
        diagnostic: "solved partial strip removal requires solved_partial_quad_strip_remove_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_solved_partial_quad_strip_remove,
                uses_solved_partial_quad_strip_remove,
                uses_solved_partial_quad_strip_remove,
            )
        },
    },
    CapabilityUpgrade {
        name: "quad_pole_relocate_v1",
        diagnostic: "quad pole relocation requires quad_pole_relocate_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_quad_pole_relocate,
                uses_quad_pole_relocate,
                uses_quad_pole_relocate,
            )
        },
    },
    CapabilityUpgrade {
        name: "partial_quad_strip_insert_v1",
        diagnostic: "partial quad strip insertion requires partial_quad_strip_insert_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_partial_quad_strip_insert,
                uses_partial_quad_strip_insert,
                uses_partial_quad_strip_insert,
            )
        },
    },
    CapabilityUpgrade {
        name: "quad_pole_route_v1",
        diagnostic: "quad pole routes require quad_pole_route_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_quad_pole_route,
                uses_quad_pole_route,
                uses_quad_pole_route,
            )
        },
    },
    CapabilityUpgrade {
        name: "quad_support_rows_v1",
        diagnostic: "generated support rows and profiled spacing require quad_support_rows_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_quad_support_rows,
                uses_quad_support_rows,
                uses_quad_support_rows,
            )
        },
    },
    CapabilityUpgrade {
        name: "subdivision_patch_fair_v1",
        diagnostic: "subdivision patch fairing requires subdivision_patch_fair_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_subdivision_patch_fair,
                uses_subdivision_patch_fair,
                uses_subdivision_patch_fair,
            )
        },
    },
    CapabilityUpgrade {
        name: "subdivision_surface_control_v1",
        diagnostic: "subdivision surface controls require subdivision_surface_control_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_subdivision_surface_control,
                uses_subdivision_surface_control,
                uses_subdivision_surface_control,
            )
        },
    },
    CapabilityUpgrade {
        name: "subdivision_form_controls_v1",
        diagnostic: "subdivision form controls require subdivision_form_controls_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_subdivision_form_controls,
                uses_subdivision_form_controls,
                uses_subdivision_form_controls,
            )
        },
    },
    CapabilityUpgrade {
        name: "subdivision_constrained_form_v1",
        diagnostic: "constrained subdivision controls require subdivision_constrained_form_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_subdivision_constrained_form,
                uses_subdivision_constrained_form,
                uses_subdivision_constrained_form,
            )
        },
    },
    CapabilityUpgrade {
        name: "semantic_targets_v1",
        diagnostic: "composable semantic targets require semantic_targets_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_semantic_targets,
                uses_semantic_targets,
                uses_semantic_targets,
            )
        },
    },
    CapabilityUpgrade {
        name: "guarded_transactions_v1",
        diagnostic: "transaction goals require guarded_transactions_v1 capability",
        in_use: |state| uses_ledgers(state, uses_goals, uses_goals, uses_goals),
    },
    CapabilityUpgrade {
        name: "flexible_quad_connections_v1",
        diagnostic: "flexible quad connections require flexible_quad_connections_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_flexible_quad_connections,
                uses_flexible_quad_connections,
                uses_flexible_quad_connections,
            )
        },
    },
    CapabilityUpgrade {
        name: "curved_modeling_tools_v1",
        diagnostic: "curved modeling tools require curved_modeling_tools_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_curved_modeling_tools,
                uses_curved_modeling_tools,
                uses_curved_modeling_tools,
            )
        },
    },
    CapabilityUpgrade {
        name: "controlled_curved_bevels_v1",
        diagnostic: "controlled curved bevels require controlled_curved_bevels_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_controlled_curved_bevels,
                uses_controlled_curved_bevels,
                uses_controlled_curved_bevels,
            )
        },
    },
    CapabilityUpgrade {
        name: "connected_curved_bevels_v1",
        diagnostic: "connected curved bevels require connected_curved_bevels_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_connected_curved_bevels,
                uses_connected_curved_bevels,
                uses_connected_curved_bevels,
            )
        },
    },
    CapabilityUpgrade {
        name: "quad_bevel_routes_v1",
        diagnostic: "quad bevel routes require quad_bevel_routes_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_quad_bevel_routes,
                uses_quad_bevel_routes,
                uses_quad_bevel_routes,
            )
        },
    },
    CapabilityUpgrade {
        name: "quad_detail_junctions_v1",
        diagnostic: "quad detail graphs require quad_detail_junctions_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_quad_detail_graphs,
                uses_quad_detail_graphs,
                uses_quad_detail_graphs,
            )
        },
    },
    CapabilityUpgrade {
        name: "quad_profile_graphs_v1",
        diagnostic: "quad profile graphs require quad_profile_graphs_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_quad_profile_graphs,
                uses_quad_profile_graphs,
                uses_quad_profile_graphs,
            )
        },
    },
    CapabilityUpgrade {
        name: "quad_profile_networks_v1",
        diagnostic: "quad profile networks require quad_profile_networks_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_quad_profile_networks,
                uses_quad_profile_networks,
                uses_quad_profile_networks,
            )
        },
    },
    CapabilityUpgrade {
        name: "profile_transition_controls_v1",
        diagnostic: "profile transition controls require profile_transition_controls_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_profile_transition_controls,
                uses_profile_transition_controls,
                uses_profile_transition_controls,
            )
        },
    },
    CapabilityUpgrade {
        name: "curved_profile_sections_v1",
        diagnostic: "curved profile sections require curved_profile_sections_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_curved_profile_sections,
                uses_curved_profile_sections,
                uses_curved_profile_sections,
            )
        },
    },
    CapabilityUpgrade {
        name: "modeling_composition_v1",
        diagnostic: "blended profile networks and directional shells require modeling_composition_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_modeling_composition,
                uses_modeling_composition,
                uses_modeling_composition,
            )
        },
    },
    CapabilityUpgrade {
        name: "flexible_profile_networks_v1",
        diagnostic: "extended profile networks require flexible_profile_networks_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_extended_profiles,
                uses_extended_profiles,
                uses_extended_profiles,
            )
        },
    },
    CapabilityUpgrade {
        name: "surface_profile_networks_v1",
        diagnostic: "surface profile networks require surface_profile_networks_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_surface_profiles,
                uses_surface_profiles,
                uses_surface_profiles,
            )
        },
    },
    CapabilityUpgrade {
        name: "surface_profile_paths_v1",
        diagnostic: "authored surface profile paths require surface_profile_paths_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_surface_profile_paths,
                uses_surface_profile_paths,
                uses_surface_profile_paths,
            )
        },
    },
    CapabilityUpgrade {
        name: "authored_path_finishing_v1",
        diagnostic: "authored path finishing requires authored_path_finishing_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_authored_path_finishing,
                uses_authored_path_finishing,
                uses_authored_path_finishing,
            )
        },
    },
    CapabilityUpgrade {
        name: "surface_topology_transitions_v1",
        diagnostic: "surface topology transitions require surface_topology_transitions_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_surface_topology_transitions,
                uses_surface_topology_transitions,
                uses_surface_topology_transitions,
            )
        },
    },
    CapabilityUpgrade {
        name: "full_profile_junctions_v1",
        diagnostic: "full profile junctions and boundary row controls require full_profile_junctions_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_full_profile_junctions,
                uses_full_profile_junctions,
                uses_full_profile_junctions,
            )
        },
    },
    CapabilityUpgrade {
        name: "dimensional_junction_modeling_v1",
        diagnostic: "dimensional profile junctions and blending rows require dimensional_junction_modeling_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_dimensional_junction_modeling,
                uses_dimensional_junction_modeling,
                uses_dimensional_junction_modeling,
            )
        },
    },
    CapabilityUpgrade {
        name: "curved_dimensional_sections_v1",
        diagnostic: "dimensional background references and physical bands require curved_dimensional_sections_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_curved_dimensional_sections,
                uses_curved_dimensional_sections,
                uses_curved_dimensional_sections,
            )
        },
    },
    CapabilityUpgrade {
        name: "dimensional_normal_charts_v1",
        diagnostic: "normal-offset dimensional background mapping requires dimensional_normal_charts_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_dimensional_normal_charts,
                uses_dimensional_normal_charts,
                uses_dimensional_normal_charts,
            )
        },
    },
    CapabilityUpgrade {
        name: "planar_profile_offsets_v1",
        diagnostic: "joined profile offsets and bands require planar_profile_offsets_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_planar_offsets,
                uses_planar_offsets,
                uses_planar_offsets,
            )
        },
    },
    CapabilityUpgrade {
        name: "profile_solid_construction_v1",
        diagnostic: "profile solid construction requires profile_solid_construction_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_profile_solids,
                uses_profile_solids,
                uses_profile_solids,
            )
        },
    },
    CapabilityUpgrade {
        name: "terrain_modeling_v1",
        diagnostic: "heightfields and terrain strips require terrain_modeling_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_terrain_modeling,
                uses_terrain_modeling,
                uses_terrain_modeling,
            )
        },
    },
    CapabilityUpgrade {
        name: "site_modeling_v1",
        diagnostic: "site geometry requires site_modeling_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_site_modeling,
                uses_site_modeling,
                uses_site_modeling,
            )
        },
    },
    CapabilityUpgrade {
        name: "current_state_checkpoint_v1",
        diagnostic: "current-state checkpoint barriers require current_state_checkpoint_v1 capability",
        in_use: |state| state.history_base_revision.is_some() || !state.retired_requests.is_empty(),
    },
    CapabilityUpgrade {
        name: "site_access_v1",
        diagnostic: "site access operations require site_access_v1 capability",
        in_use: |state| uses_ledgers(state, uses_site_access, uses_site_access, uses_site_access),
    },
    CapabilityUpgrade {
        name: "building_shell_v1",
        diagnostic: "building shell operations require building_shell_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_building_shell,
                uses_building_shell,
                uses_building_shell,
            )
        },
    },
    CapabilityUpgrade {
        name: "vegetation_v1",
        diagnostic: "vegetation constructors require vegetation_v1 capability",
        in_use: |state| uses_ledgers(state, uses_vegetation, uses_vegetation, uses_vegetation),
    },
    CapabilityUpgrade {
        name: "composable_plants_v1",
        diagnostic: "composable plant constructors require composable_plants_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_composable_plants,
                uses_composable_plants,
                uses_composable_plants,
            )
        },
    },
    CapabilityUpgrade {
        name: "reusable_resources_v1",
        diagnostic: "named curve and profile resources require reusable_resources_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_reusable_resources,
                uses_reusable_resources,
                uses_reusable_resources,
            )
        },
    },
    CapabilityUpgrade {
        name: "curve_driven_modeling_v1",
        diagnostic: "curve derivations and named construction consumers require curve_driven_modeling_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_curve_driven,
                uses_curve_driven,
                uses_curve_driven,
            )
        },
    },
    CapabilityUpgrade {
        name: "path_shaping_v1",
        diagnostic: "sampled path shaping and mesh path deformation require path_shaping_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_path_shaping,
                uses_path_shaping,
                uses_path_shaping,
            )
        },
    },
    CapabilityUpgrade {
        name: "rail_guided_surfaces_v1",
        diagnostic: "profile correspondence and rail-guided surfaces require rail_guided_surfaces_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_rail_guided_surfaces,
                uses_rail_guided_surfaces,
                uses_rail_guided_surfaces,
            )
        },
    },
    CapabilityUpgrade {
        name: "connected_surface_modeling_v1",
        diagnostic: "quad rail surfaces, variable open sweeps and attached open-chain lofts require connected_surface_modeling_v1 capability",
        in_use: |state| {
            uses_ledgers(
                state,
                uses_connected_surfaces,
                uses_connected_surfaces,
                uses_connected_surfaces,
            )
        },
    },
];

fn uses_dimensional_normal_charts<T: Serialize>(data: &T) -> bool {
    fn mapped(value: &serde_json::Value) -> bool {
        value
            .get("background_mapping")
            .is_some_and(|v| !v.is_null() && v.as_str() != Some("nearest"))
    }
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                (object.get("kind").and_then(|v| v.as_str())
                    == Some("dimensional_profile_junction")
                    && (object.get("params").is_some_and(mapped)
                        || object
                            .get("parameters")
                            .and_then(|v| v.get("params"))
                            .is_some_and(mapped)))
                    || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed dimensional normal chart data serializes"))
}

fn uses_curved_dimensional_sections<T: Serialize>(data: &T) -> bool {
    fn curved_params(value: &serde_json::Value) -> bool {
        value.get("background").is_some_and(|v| !v.is_null())
            || value
                .get("background_normal")
                .is_some_and(|v| !v.is_null() && v.as_str() != Some("hit_triangle"))
            || value
                .get("incoming")
                .and_then(|v| v.as_array())
                .is_some_and(|sections| {
                    sections
                        .iter()
                        .any(|section| section.get("bands").is_some_and(|v| !v.is_null()))
                })
    }
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                (object.get("kind").and_then(|v| v.as_str())
                    == Some("dimensional_profile_junction")
                    && (object.get("params").is_some_and(curved_params)
                        || object
                            .get("parameters")
                            .and_then(|v| v.get("params"))
                            .is_some_and(curved_params)))
                    || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed curved dimensional section data serializes"))
}

fn uses_dimensional_junction_modeling<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some("dimensional_profile_junction" | "boundary_blending_rows")
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(array) => array.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed dimensional junction data serializes"))
}

fn uses_full_profile_junctions<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some("boundary_row_control" | "profile_junction_patch")
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed full profile junction data serializes"))
}

fn uses_surface_topology_transitions<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "generated_pole_patch"
                            | "controlled_shoulder_transition"
                            | "tangent_junction_patch"
                    )
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed surface topology data serializes"))
}

fn uses_goals<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("command").and_then(|v| v.as_str()) == Some("check_goals")
                    || o.get("goals").is_some_and(|v| !v.is_null())
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed goal data serializes"))
}

pub(super) fn capabilities() -> Vec<String> {
    BASE_CAPABILITIES
        .iter()
        .copied()
        .chain(CAPABILITY_UPGRADES.iter().map(|upgrade| upgrade.name))
        .map(str::to_owned)
        .collect()
}

fn migrate_capabilities(state: &mut Checkpoint) -> Result<()> {
    let current = capabilities();
    let prefix_len = state.capabilities.len();
    // Only released, ordered prefixes may migrate. Preserve unsupported lists so
    // the normal document validation produces its established diagnostic.
    if prefix_len < BASE_CAPABILITIES.len() || !current.starts_with(&state.capabilities) {
        return Ok(());
    }
    for upgrade in &CAPABILITY_UPGRADES[prefix_len - BASE_CAPABILITIES.len()..] {
        if (upgrade.in_use)(state) {
            return Err(DocumentError::Invalid(upgrade.diagnostic.into()));
        }
        state.capabilities.push(upgrade.name.into());
    }
    Ok(())
}

fn uses_content_or_commands(
    state: &Checkpoint,
    content_uses: fn(&Content) -> bool,
    command_uses: fn(&Command) -> bool,
) -> bool {
    content_uses(&state.content)
        || state.history.iter().any(|entry| {
            content_uses(&entry.before)
                || content_uses(&entry.after)
                || entry.commands.iter().any(command_uses)
        })
        || state
            .requests
            .values()
            .any(|request| request.commands.iter().any(command_uses))
}

fn uses_ledgers(
    state: &Checkpoint,
    content_uses: fn(&Content) -> bool,
    entry_uses: fn(&Entry) -> bool,
    request_uses: fn(&Request) -> bool,
) -> bool {
    content_uses(&state.content)
        || state.history.iter().any(entry_uses)
        || state.requests.values().any(request_uses)
}

fn uses_program_data(state: &Checkpoint) -> bool {
    let program_command = |c: &Command| {
        matches!(
            c,
            Command::DefineProgram { .. }
                | Command::SetParameters { .. }
                | Command::ReplaceProgram { .. }
                | Command::BakeProgram {}
        )
    };
    state.content.program.is_some()
        || state.history.iter().any(|e| {
            e.before.program.is_some()
                || e.after.program.is_some()
                || e.commands.iter().any(program_command)
                || e.receipt
                    .provenance
                    .iter()
                    .any(|p| p.program_step.is_some())
        })
        || state.requests.values().any(|r| {
            r.commands.iter().any(program_command)
                || r.receipt
                    .provenance
                    .iter()
                    .any(|p| p.program_step.is_some())
        })
}

fn uses_opening_rim<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("opening_rim")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed capability data serializes"))
}
fn uses_finishing_attributes<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("attribute_policy").and_then(|v| v.as_str()) == Some("generated_charts")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed capability data serializes"))
}
fn uses_concave_offsets<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("profile_offset_miter")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed offset data serializes"))
}
fn uses_shaped_opening_rim<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("shaped_opening_rim")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed capability data serializes"))
}
fn uses_panel_seats<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("panel_seat")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed panel seat data serializes"))
}
fn uses_edited_opening_rim<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("edited_opening_rim")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed capability data serializes"))
}
fn uses_connected_bevel<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("connected_bevel")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed connected bevel data serializes"))
}
fn uses_rounded_bevel<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("rounded_bevel")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed rounded bevel data serializes"))
}
fn uses_profile_append<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("append_profile")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed profile append serializes"))
}
fn uses_fitted_panels<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("fitted_panel")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed fitted panel data serializes"))
}
fn uses_curved_quad_editing<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind")
                    .and_then(|v| v.as_str())
                    .is_some_and(|k| matches!(k, "curved_loop_cut_reprofile" | "curved_edge_slide"))
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed curved quad data serializes"))
}
fn uses_prismatic_bevel<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("prismatic_bevel")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed prismatic bevel data serializes"))
}
fn uses_attachments<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("surface_attach")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed attachment serializes"))
}
fn uses_shell_finishing<T: Serialize>(data: &T) -> bool {
    fn nonempty_holes(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("holes")
                    .and_then(|v| v.as_array())
                    .is_some_and(|a| !a.is_empty())
                    || o.values().any(nonempty_holes)
            }
            serde_json::Value::Array(a) => a.iter().any(nonempty_holes),
            _ => false,
        }
    }
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()).is_some_and(|k| {
                    matches!(k, "shell_finish" | "curve_repeat")
                        || (k == "multi_sweep" && nonempty_holes(v))
                }) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed shell finishing data serializes"))
}
fn uses_detailing<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()).is_some_and(|k| {
                    matches!(
                        k,
                        "surface_region" | "surface_cut" | "conform_surface" | "multi_sweep"
                    )
                }) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed detailing data serializes"))
}
fn uses_curved<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()).is_some_and(|k| {
                    matches!(
                        k,
                        "subdivide_semi_sharp"
                            | "local_bevel"
                            | "conform"
                            | "lattice"
                            | "conformal_uv"
                            | "stitch_uv"
                            | "pack_uv_density"
                    )
                }) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed curved modeling data serializes"))
}
fn uses_articulated<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()).is_some_and(|k| {
                    matches!(
                        k,
                        "duplicate_region"
                            | "separate_region"
                            | "cut_region"
                            | "connect_corners"
                            | "prismatic_fillet"
                            | "unwrap_disk"
                    )
                }) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed articulated data serializes"))
}
fn uses_modular<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()).is_some_and(|k| {
                    matches!(
                        k,
                        "game_connect"
                            | "quad_bridge"
                            | "grid_fill"
                            | "bezier_sweep"
                            | "connected_unwrap"
                            | "unwrap_charts"
                            | "texel_density"
                    )
                }) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed modular data serializes"))
}
fn uses_game<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.contains_key("game_attributes")
                    || o.get("kind")
                        .and_then(|v| v.as_str())
                        .is_some_and(|s| matches!(s, "game" | "game_surface" | "game_connect"))
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed game data serializes"))
}
fn uses_angled<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(m) => {
                m.get("kind")
                    .and_then(|v| v.as_str())
                    .is_some_and(|k| matches!(k, "plane_cut" | "face_feature" | "fillet_edges"))
                    || m.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed angled data serializes"))
}
fn uses_mechanical<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(m) => {
                m.get("kind").and_then(|v| v.as_str()).is_some_and(|k| {
                    matches!(
                        k,
                        "inset_region" | "extrude_region" | "fillet_network" | "mechanical_feature"
                    )
                }) || m.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed mechanical data serializes"))
}
fn content_uses_mechanical(c: &Content) -> bool {
    c.program
        .as_ref()
        .is_some_and(|p| uses_mechanical(&p.definition))
}
fn uses_modeling<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(m) => {
                m.get("kind").and_then(|v| v.as_str()).is_some_and(|k| {
                    matches!(
                        k,
                        "rounded_rectangle"
                            | "slot"
                            | "regular_polygon"
                            | "profile_offset"
                            | "hollow_extrude"
                            | "closed_sweep"
                            | "chamfer_network"
                            | "deform"
                    )
                }) || m.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("validated typed modeling data serializes"))
}
fn content_uses_modeling(c: &Content) -> bool {
    c.program
        .as_ref()
        .is_some_and(|p| uses_modeling(&p.definition))
}
fn program_uses_composable(p: &program::Program) -> bool {
    p.steps.iter().any(|s| {
        matches!(
            s.action,
            program::Action::Body { .. } | program::Action::BooleanBody { .. }
        )
    })
}
fn content_uses_composable(c: &Content) -> bool {
    c.program
        .as_ref()
        .is_some_and(|p| program_uses_composable(&p.definition))
}
fn command_uses_composable(c: &Command) -> bool {
    match c {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_composable(program)
        }
        Command::Operation { operation, .. } => matches!(operation, Operation::BooleanSolid { .. }),
        _ => false,
    }
}
fn program_uses_solid_tools(p: &program::Program) -> bool {
    p.steps.iter().any(|s| {
        matches!(
            &s.action,
            program::Action::Loft { .. }
                | program::Action::Boolean { .. }
                | program::Action::Edit {
                    operation: program::Edit::Mirror { .. }
                        | program::Edit::LinearArray { .. }
                        | program::Edit::RadialArray { .. }
                        | program::Edit::Subdivide {},
                    ..
                }
        )
    })
}
fn command_uses_solid_tools(c: &Command) -> bool {
    match c {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_solid_tools(program)
        }
        Command::Operation { operation, .. } => matches!(
            operation,
            Operation::Loft { .. }
                | Operation::Boolean { .. }
                | Operation::Mirror { .. }
                | Operation::LinearArray { .. }
                | Operation::RadialArray { .. }
                | Operation::Subdivide { .. }
        ),
        Command::ApplyToSelection { operation, .. } => matches!(
            operation,
            SelectionOperation::Mirror { .. }
                | SelectionOperation::LinearArray { .. }
                | SelectionOperation::RadialArray { .. }
                | SelectionOperation::Subdivide {}
        ),
        _ => false,
    }
}
fn content_uses_solid_tools(c: &Content) -> bool {
    c.program
        .as_ref()
        .is_some_and(|p| program_uses_solid_tools(&p.definition))
}
fn query_uses_quads(q: &mesh_model::queries::Query) -> bool {
    matches!(
        q,
        mesh_model::queries::Query::EdgeLoop { .. }
            | mesh_model::queries::Query::EdgeRing { .. }
            | mesh_model::queries::Query::EdgeBounds { .. }
    )
}
fn program_uses_quads(p: &program::Program) -> bool {
    p.steps.iter().any(|s| match &s.action {
        program::Action::Edit { target, operation } => {
            matches!(
                operation,
                program::Edit::LoopCut { .. }
                    | program::Edit::CurvedLoopCutReprofile { .. }
                    | program::Edit::CurvedEdgeSlide { .. }
                    | program::Edit::EdgeSlide { .. }
                    | program::Edit::DissolveEdges { .. }
                    | program::Edit::BevelProfile { .. }
                    | program::Edit::SetQuadDiagonal { .. }
                    | program::Edit::SetFaceShading { .. }
            ) || match &target.source {
                program::Source::Query { query }
                | program::Source::FaceEdges { query }
                | program::Source::FaceVertices { query } => query_uses_quads(query),
                _ => false,
            }
        }
        _ => false,
    })
}
fn command_uses_quads(c: &Command) -> bool {
    match c {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_quads(program)
        }
        Command::Operation { operation, .. } => matches!(
            operation,
            Operation::LoopCut { .. }
                | Operation::CurvedLoopCutReprofile { .. }
                | Operation::CurvedEdgeSlide { .. }
                | Operation::EdgeSlide { .. }
                | Operation::DissolveEdges { .. }
                | Operation::BevelProfile { .. }
                | Operation::SetQuadDiagonal { .. }
                | Operation::SetFaceShading { .. }
        ),
        Command::ApplyToSelection { operation, .. } => matches!(
            operation,
            SelectionOperation::LoopCut { .. }
                | SelectionOperation::CurvedLoopCutReprofile { .. }
                | SelectionOperation::CurvedEdgeSlide { .. }
                | SelectionOperation::EdgeSlide { .. }
                | SelectionOperation::DissolveEdges { .. }
                | SelectionOperation::BevelProfile { .. }
                | SelectionOperation::SetQuadDiagonal { .. }
                | SelectionOperation::SetFaceShading { .. }
        ),
        Command::SelectQuery { query, .. } => query_uses_quads(query),
        _ => false,
    }
}
fn mesh_uses_quads(m: &PolyMesh) -> bool {
    m.faces
        .values()
        .any(|f| f.quad_diagonal.is_some() || f.shading != FaceShading::Flat)
}
fn content_uses_quads(c: &Content) -> bool {
    mesh_uses_quads(&c.mesh)
        || c.program
            .as_ref()
            .is_some_and(|p| mesh_uses_quads(&p.base) || program_uses_quads(&p.definition))
}
fn program_uses_sweep(p: &program::Program) -> bool {
    p.steps.iter().any(|s| {
        matches!(
            &s.action,
            program::Action::Edit {
                operation: program::Edit::Sweep { .. },
                ..
            }
        )
    })
}
fn command_uses_sweep(c: &Command) -> bool {
    match c {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_sweep(program)
        }
        Command::Operation { operation, .. } => matches!(operation, Operation::Sweep { .. }),
        Command::ApplyToSelection { operation, .. } => {
            matches!(operation, SelectionOperation::Sweep { .. })
        }
        _ => false,
    }
}
fn content_uses_sweep(c: &Content) -> bool {
    c.program
        .as_ref()
        .is_some_and(|p| program_uses_sweep(&p.definition))
}
fn program_uses_constructors(p: &program::Program) -> bool {
    p.steps.iter().any(|s| {
        matches!(
            &s.action,
            program::Action::Sphere { .. }
                | program::Action::Cone { .. }
                | program::Action::Frustum { .. }
                | program::Action::Torus { .. }
                | program::Action::Capsule { .. }
        )
    })
}
fn command_uses_constructors(c: &Command) -> bool {
    match c {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_constructors(program)
        }
        Command::Operation {
            operation: Operation::Primitive(p),
            ..
        } => matches!(
            p,
            mesh_model::Primitive::Sphere { .. }
                | mesh_model::Primitive::Cone { .. }
                | mesh_model::Primitive::Frustum { .. }
                | mesh_model::Primitive::Torus { .. }
                | mesh_model::Primitive::Capsule { .. }
        ),
        _ => false,
    }
}
fn content_uses_constructors(c: &Content) -> bool {
    c.program
        .as_ref()
        .is_some_and(|p| program_uses_constructors(&p.definition))
}
fn program_uses_revolve(p: &program::Program) -> bool {
    p.steps.iter().any(|s| {
        matches!(
            &s.action,
            program::Action::Edit {
                operation: program::Edit::Revolve { .. },
                ..
            }
        )
    })
}
fn command_uses_revolve(c: &Command) -> bool {
    match c {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_revolve(program)
        }
        Command::Operation { operation, .. } => matches!(operation, Operation::Revolve { .. }),
        Command::ApplyToSelection { operation, .. } => {
            matches!(operation, SelectionOperation::Revolve { .. })
        }
        _ => false,
    }
}
fn content_uses_revolve(c: &Content) -> bool {
    c.program
        .as_ref()
        .is_some_and(|p| program_uses_revolve(&p.definition))
}
fn program_uses_profiles(p: &program::Program) -> bool {
    p.steps.iter().any(|s| {
        matches!(
            &s.action,
            program::Action::Profile { .. }
                | program::Action::Edit {
                    operation: program::Edit::ExtrudeProfile { .. },
                    ..
                }
        )
    })
}
fn command_uses_profiles(c: &Command) -> bool {
    match c {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_profiles(program)
        }
        Command::Operation { operation, .. } => matches!(
            operation,
            Operation::Primitive(mesh_model::Primitive::Profile { .. })
                | Operation::ExtrudeProfile { .. }
        ),
        Command::ApplyToSelection { operation, .. } => {
            matches!(operation, SelectionOperation::ExtrudeProfile { .. })
        }
        _ => false,
    }
}
fn mesh_uses_profiles(m: &PolyMesh) -> bool {
    m.faces
        .values()
        .any(|f| !f.hole_starts.is_empty() || !f.hole_names.is_empty())
}
fn content_uses_profiles(c: &Content) -> bool {
    mesh_uses_profiles(&c.mesh)
        || c.program
            .as_ref()
            .is_some_and(|p| mesh_uses_profiles(&p.base) || program_uses_profiles(&p.definition))
}

/// Explicit saved-copy policy; no live history or request ledger is mutated.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CurrentCheckpointReport {
    pub document_id: String,
    pub revision: u64,
    pub bytes: u64,
    pub retired_requests: usize,
    pub discarded_undo_entries: usize,
    pub discarded_redo_entries: usize,
    pub history_policy: String,
    pub historical_replay_retained: bool,
}
impl Document {
    /// Serialize a current-state copy, retaining every consumed request ID as a rejection barrier.
    pub fn to_current_json(&self) -> Result<String> {
        self.check()?;
        let mut retired_requests = self.state.retired_requests.clone();
        retired_requests.extend(self.state.requests.keys().cloned());
        let state = Checkpoint {
            document_id: self.state.document_id.clone(),
            schema: self.state.schema,
            capabilities: self.state.capabilities.clone(),
            revision: self.state.revision,
            next_id: self.state.next_id,
            content: self.state.content.clone(),
            history: vec![],
            cursor: 0,
            requests: Default::default(),
            retired_requests,
            history_base_revision: Some(self.state.revision),
        };
        Self {
            identity: self.identity,
            state,
        }
        .to_json()
    }
    /// Atomically save the explicit current-state copy without changing this document.
    pub fn save_current(&self, path: impl AsRef<Path>) -> Result<CurrentCheckpointReport> {
        let text = self.to_current_json()?;
        let report = CurrentCheckpointReport {
            document_id: self.id().into(),
            revision: self.revision(),
            bytes: text.len() as u64,
            retired_requests: self.state.retired_requests.len() + self.state.requests.len(),
            discarded_undo_entries: self.state.cursor,
            discarded_redo_entries: self.state.history.len() - self.state.cursor,
            history_policy: "current_state".into(),
            historical_replay_retained: false,
        };
        write_checkpoint(&text, path.as_ref())?;
        Ok(report)
    }
    pub fn to_json(&self) -> Result<String> {
        self.check()?;
        let text = serde_json::to_string_pretty(
            &serde_json::json!({"schema":SCHEMA,"checksum":checksum(&self.state)?,"payload":&self.state}),
        )?;
        if text.len() as u64 > MAX_FILE_BYTES {
            return Err(DocumentError::Invalid(
                "checkpoint exceeds 64 MiB bound".into(),
            ));
        }
        Ok(text)
    }
    pub fn from_json(text: &str) -> Result<Self> {
        if text.len() as u64 > MAX_FILE_BYTES {
            return Err(DocumentError::Invalid(
                "checkpoint exceeds 64 MiB bound".into(),
            ));
        }
        let envelope: FileEnvelope = serde_json::from_str(text)?;
        if envelope.schema != SCHEMA || envelope.checksum != checksum(&envelope.payload)? {
            return Err(DocumentError::Invalid(
                "checkpoint integrity/schema mismatch".into(),
            ));
        }
        let mut state = envelope.payload;
        migrate_capabilities(&mut state)?;
        let doc = Self {
            identity: NEXT_DOCUMENT.fetch_add(1, Ordering::Relaxed),
            state,
        };
        doc.check()?;
        Ok(doc)
    }
    pub fn load(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        if std::fs::metadata(path)?.len() > MAX_FILE_BYTES {
            return Err(DocumentError::Invalid(
                "checkpoint exceeds 64 MiB bound".into(),
            ));
        }
        Self::from_json(&std::fs::read_to_string(path)?)
    }
    /// Write, flush, sync, then rename a same-directory unique temporary file.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<()> {
        let text = self.to_json()?;
        write_checkpoint(&text, path.as_ref())
    }
}

fn write_checkpoint(text: &str, path: &Path) -> Result<()> {
    use std::io::Write;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .ok_or_else(|| DocumentError::Invalid("missing checkpoint filename".into()))?
        .to_string_lossy();
    let temp = parent.join(format!(
        ".{name}.{}.{}.tmp",
        std::process::id(),
        NEXT_DOCUMENT.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| -> Result<()> {
        let mut f = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        std::fs::rename(&temp, path)?;
        std::fs::File::open(parent)?.sync_all()?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(temp);
    }
    result
}

#[cfg(test)]
mod tests;

fn uses_integrated_pockets<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                let kind = o.get("kind").and_then(|v| v.as_str());
                matches!(kind, Some("profile_pocket" | "integrated_panel_seat"))
                    || (matches!(kind, Some("inset_region" | "extrude_region"))
                        && (o.get("attribute_policy").or_else(|| {
                            o.get("parameters").and_then(|p| p.get("attribute_policy"))
                        }))
                        .and_then(|v| v.as_str())
                            == Some("generated_charts"))
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed pocket data serializes"))
}

fn uses_feature_finishing<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some("pocket_finish" | "raised_profile" | "path_feature")
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(array) => array.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed feature finishing data serializes"))
}

fn uses_closed_features<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "closed_path_feature"
                            | "edge_flange"
                            | "feature_pattern"
                            | "define_component"
                            | "component"
                    )
                ) || matches!(
                    object.get("command").and_then(|v| v.as_str()),
                    Some("define_component" | "remove_component")
                ) || object
                    .get("components")
                    .and_then(|v| v.as_object())
                    .is_some_and(|v| !v.is_empty())
                    || object.values().any(visit)
            }
            serde_json::Value::Array(array) => array.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed closed feature data serializes"))
}

fn uses_mesh_edit_primitives<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "split_edges"
                            | "merge_vertices"
                            | "bevel_vertices"
                            | "extrude_edges"
                            | "extrude_region_transform"
                            | "vertex_bounds"
                    )
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(array) => array.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed mesh editing data serializes"))
}

fn uses_local_mesh_modeling<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "subdivide_faces"
                            | "inset_faces_individual"
                            | "extrude_faces_individual"
                            | "dissolve_vertices"
                            | "dissolve_edges_region"
                            | "dissolve_faces"
                            | "knife_path"
                    )
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(array) => array.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed local modeling data serializes"))
}

fn uses_topology_editing<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "triangulate_faces"
                            | "triangles_to_quads"
                            | "vertex_slide"
                            | "rip_edges"
                            | "rip_vertices"
                    )
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed topology editing data serializes"))
}

fn uses_mesh_shaping<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some("shrink_fatten" | "circularize_loop" | "space_loop" | "spin_extrude")
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed mesh shaping data serializes"))
}

fn uses_edge_frame_primitives<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some("offset_edge_loop" | "wireframe" | "rounded_bevel_vertices" | "spherize")
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed edge-frame data serializes"))
}

fn uses_loop_connections<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "offset_internal_edge_loop"
                            | "resample_boundary"
                            | "curved_bridge"
                            | "surface_wireframe"
                    )
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed loop-connection data serializes"))
}

fn uses_boundary_shapes<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "extrude_along_curve"
                            | "offset_edge_chain"
                            | "custom_profile_bevel"
                            | "guided_quad_fill"
                    )
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed boundary-shape data serializes"))
}

fn uses_elbow_modeling<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "attached_loft"
                            | "nonplanar_quad_fill"
                            | "variable_shell"
                            | "angled_profile_bevel"
                    )
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed modeling data serializes"))
}

fn uses_shoulder_modeling<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "variable_profile_bevel"
                            | "surface_matched_bridge"
                            | "surface_matched_fill"
                            | "quad_shell"
                            | "branch_surface"
                    )
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed modeling data serializes"))
}

fn uses_wrist_topology<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "tapered_profile_bevel"
                            | "quad_transition_bridge"
                            | "quad_resample_boundary"
                            | "offset_surface_edge_loop"
                    )
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed modeling data serializes"))
}

fn uses_character_modeling<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "character_shape"
                            | "quad_rotate_edge"
                            | "retopo_draw_quad"
                            | "retopo_extrude_quad"
                            | "retopo_relax"
                    )
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed character data serializes"))
}

fn uses_organic_character_tools<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some("retopo_strip" | "retopo_bridge" | "retopo_patch" | "remesh_triangles")
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed organic character data serializes"))
}

fn uses_anatomy_modeling_tools<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some("surface_trace" | "curve_sculpt" | "arap_deform" | "quad_junction")
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed anatomy data serializes"))
}

fn uses_facial_modeling_tools<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "surface_offset_band"
                            | "irregular_quad_fill"
                            | "remesh_density"
                            | "volume_arap"
                    )
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed facial data serializes"))
}

fn uses_subdivision_topology_tools<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some("quad_patch_replace" | "quad_inset_band" | "quad_strip_remove")
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed subdivision topology data serializes"))
}

fn uses_quad_region_inset<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("quad_region_inset")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed region inset data serializes"))
}

fn uses_curved_region_extrusion<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("extrude_curved_region")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed curved extrusion serializes"))
}

fn uses_fit_loop_curve<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("fit_loop_curve")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed fit loop curve data serializes"))
}

fn uses_extrude_normal_region<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("extrude_normal_region")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed normal extrusion serializes"))
}

fn uses_inset_curved_region<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("inset_curved_region")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed region inset data serializes"))
}

fn uses_fit_patch_boundary<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("fit_patch_boundary")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed patch fitting serializes"))
}

fn uses_solved_quad_junction<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("solved_quad_junction")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed solved junction serializes"))
}

fn uses_fit_edge_chain<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("fit_edge_chain")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed fit edge chain data serializes"))
}

fn uses_partial_quad_strip_remove<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("partial_quad_strip_remove")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed partial strip data serializes"))
}

fn uses_solved_partial_quad_strip_remove<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("solved_partial_quad_strip_remove")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed partial strip data serializes"))
}

fn uses_quad_pole_relocate<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("quad_pole_relocate")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed pole relocation data serializes"))
}

fn uses_partial_quad_strip_insert<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()).is_some_and(|kind| {
                    matches!(
                        kind,
                        "partial_quad_strip_insert" | "solved_partial_quad_strip_insert"
                    )
                }) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed partial strip data serializes"))
}

fn uses_quad_pole_route<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("quad_pole_route")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed quad pole route serializes"))
}

fn uses_quad_support_rows<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()).is_some_and(|kind| {
                    matches!(kind, "solved_quad_strip_insert" | "profile_quad_row")
                }) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed support row data serializes"))
}

fn uses_subdivision_patch_fair<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("subdivision_patch_fair")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed partial strip data serializes"))
}

fn uses_subdivision_surface_control<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "subdivision_surface_handles"
                            | "subdivision_contour_fit"
                            | "subdivision_patch_fit"
                    )
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed surface control data serializes"))
}

fn uses_subdivision_form_controls<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "subdivision_directional_handles"
                            | "subdivision_frame_fit"
                            | "subdivision_view_contour_fit"
                    )
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed surface control data serializes"))
}

fn uses_subdivision_constrained_form<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "subdivision_joint_fit"
                            | "subdivision_constrained_fair"
                            | "subdivision_curve_brush"
                            | "subdivision_contour_spacing"
                    )
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed surface control data serializes"))
}

fn uses_semantic_targets<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("command").and_then(|v| v.as_str()),
                    Some("select_target" | "apply_to_target")
                ) || (object.contains_key("source")
                    && object.contains_key("entity_kind")
                    && object.get("source").is_some_and(|source| {
                        matches!(
                            source.get("kind").and_then(|v| v.as_str()),
                            Some(
                                "named"
                                    | "boundary_edges"
                                    | "adjacent_faces"
                                    | "edges"
                                    | "vertices"
                                    | "union"
                                    | "intersection"
                                    | "difference"
                            )
                        )
                    }))
                    || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    serde_json::to_value(data).is_ok_and(|value| visit(&value))
}

fn uses_flexible_quad_connections<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some("adaptive_quad_bridge" | "guided_irregular_quad_fill")
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed flexible quad data serializes"))
}

fn uses_curved_modeling_tools<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some("inset_surface_region" | "bevel_quad_chain")
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed curved modeling data serializes"))
}

fn uses_controlled_curved_bevels<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some("bevel_quad_chain_controlled" | "bevel_quad_corner")
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed controlled curved bevel data serializes"))
}

fn uses_connected_curved_bevels<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "insert_quad_chain_stations"
                            | "bevel_quad_chains_connected"
                            | "bevel_quad_chain_terminated"
                    )
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed connected curved bevel data serializes"))
}

fn uses_quad_bevel_routes<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("bevel_quad_route")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed quad bevel route data serializes"))
}

fn uses_quad_detail_graphs<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("quad_detail_graph")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed quad detail graph data serializes"))
}

fn uses_quad_profile_graphs<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("quad_profile_graph")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed quad profile graph data serializes"))
}

fn uses_quad_profile_networks<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("quad_profile_network")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed quad profile network data serializes"))
}

fn uses_profile_transition_controls<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some("quad_profile_network_refined" | "subdivision_crease_fair")
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed transition control data serializes"))
}

fn uses_curved_profile_sections<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("quad_profile_network_curved")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed curved profile data serializes"))
}

fn uses_modeling_composition<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some("quad_profile_network_blended" | "directional_quad_shell")
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed composition data serializes"))
}

fn uses_extended_profiles<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("quad_profile_network_extended")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed extended profile data serializes"))
}

fn uses_surface_profiles<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("surface_profile_network")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed extended profile data serializes"))
}

fn uses_surface_profile_paths<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("surface_profile_paths")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed authored surface profile data serializes"))
}

fn uses_authored_path_finishing<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("surface_profile_paths_finished")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed authored path finishing data serializes"))
}

fn uses_planar_offsets<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some("profile_offset_joined" | "profile_offset_band")
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed planar offset data serializes"))
}

fn uses_profile_solids<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some("profile_extrude_draft" | "profile_extrude_stepped" | "profile_hollow")
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed profile solid data serializes"))
}

fn uses_terrain_modeling<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some("heightfield" | "terrain_strip")
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed terrain modeling data serializes"))
}

fn uses_site_modeling<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some("terrain_grade" | "terrain_footprint" | "terrain_network")
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed site geometry serializes"))
}

fn uses_site_access<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some("terrain_corridor" | "terrain_earthwork" | "retaining_wall" | "stairs")
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed site access serializes"))
}

fn uses_building_shell<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some("wall_path" | "building_roof" | "stair_flights")
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed building shell serializes"))
}

fn uses_vegetation<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some("branch_network" | "leaf_blade" | "frond" | "root_flare")
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed vegetation serializes"))
}

fn uses_composable_plants<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some("branch_graph" | "shaped_leaf" | "plant_rosette")
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed composable plant serializes"))
}

fn uses_reusable_resources<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "define_curve"
                            | "define_profile"
                            | "sweep_resources"
                            | "append_profile_resource"
                    )
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed resources serialize"))
}

fn uses_curve_driven<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "define_closed_curve"
                            | "derive_curve"
                            | "closed_sweep_resources"
                            | "loft_resources"
                            | "curve_repeat_resource"
                            | "closed_curve_sweep"
                    )
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed curve driven data serializes"))
}

fn uses_path_shaping<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "define_path"
                            | "sample_curve_path"
                            | "derive_path"
                            | "join_paths"
                            | "sweep_path_resources"
                            | "path_repeat_resource"
                            | "path_deform_resource"
                            | "path_deform"
                            | "open_path_sweep"
                    )
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed path shaping data serializes"))
}

fn uses_rail_guided_surfaces<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "resample_profile"
                            | "define_open_section"
                            | "profile_transition_resources"
                            | "path_loft_resources"
                            | "two_rail_sweep_resources"
                            | "open_section_sweep_resources"
                            | "profile_transition"
                            | "path_loft"
                            | "two_rail_sweep"
                            | "open_section_sweep"
                    )
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed rail surface data serializes"))
}

fn uses_connected_surfaces<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                let kind = object.get("kind").and_then(|v| v.as_str());
                let new_operation = matches!(
                    kind,
                    Some(
                        "variable_open_sweep"
                            | "variable_open_sweep_resources"
                            | "attached_chain_loft"
                    )
                );
                let quad_surface = matches!(
                    kind,
                    Some(
                        "two_rail_sweep"
                            | "open_section_sweep"
                            | "two_rail_sweep_resources"
                            | "open_section_sweep_resources"
                    )
                ) && (object.get("topology").and_then(|v| v.as_str())
                    == Some("quads")
                    || object
                        .get("parameters")
                        .and_then(|v| v.get("params"))
                        .and_then(|v| v.get("topology"))
                        .and_then(|v| v.as_str())
                        == Some("quads"));
                new_operation || quad_surface || object.values().any(visit)
            }
            serde_json::Value::Array(array) => array.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed connected surface data serializes"))
}
