//! Native checkpoint serialization and append-only capability migrations.
//!
//! Add a capability at the end of CAPABILITY_UPGRADES with its historical guard
//! and diagnostic. Names and order are part of the native file format. Guards
//! must cover current content, history, and retained requests (including branches).
use super::{
    Checkpoint, Command, Content, DimensionTarget, Document, DocumentError, FileEnvelope,
    MAX_FILE_BYTES, NEXT_DOCUMENT, Result, SCHEMA, SelectionOperation, checksum, program,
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
    in_use: CapabilityUse,
}

// Only exact recursive object.kind predicates use the shared ledger scan.
// Context-sensitive JSON and typed predicates keep their original implementations.
enum CapabilityUse {
    Check(fn(&Checkpoint) -> bool),
    LedgerValue {
        predicate: fn(&serde_json::Value) -> bool,
        #[cfg(test)]
        oracle: fn(&serde_json::Value) -> bool,
    },
    LedgerKinds {
        kinds: &'static [&'static str],
        // Independent historical predicates remain available to native tests.
        #[cfg(test)]
        oracle: fn(&serde_json::Value) -> bool,
    },
}

const CAPABILITY_UPGRADES: &[CapabilityUpgrade] = &[
    CapabilityUpgrade {
        name: "construction_program_v1",
        diagnostic: "program data requires construction_program_v1 capability",
        in_use: CapabilityUse::Check(uses_program_data),
    },
    CapabilityUpgrade {
        name: "profiles_with_holes_v1",
        diagnostic: "profile data requires profiles_with_holes_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(state, content_uses_profiles, command_uses_profiles)
        }),
    },
    CapabilityUpgrade {
        name: "revolve_v1",
        diagnostic: "revolve data requires revolve_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(state, content_uses_revolve, command_uses_revolve)
        }),
    },
    CapabilityUpgrade {
        name: "rotational_primitives_v1",
        diagnostic: "constructor data requires rotational_primitives_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(state, content_uses_constructors, command_uses_constructors)
        }),
    },
    CapabilityUpgrade {
        name: "sweep_v1",
        diagnostic: "sweep data requires sweep_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(state, content_uses_sweep, command_uses_sweep)
        }),
    },
    CapabilityUpgrade {
        name: "quad_modeling_v1",
        diagnostic: "quad modeling data requires quad_modeling_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(state, content_uses_quads, command_uses_quads)
        }),
    },
    CapabilityUpgrade {
        name: "solid_tools_v1",
        diagnostic: "solid tool data requires solid_tools_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(state, content_uses_solid_tools, command_uses_solid_tools)
        }),
    },
    CapabilityUpgrade {
        name: "composable_solids_v1",
        diagnostic: "composable solid data requires composable_solids_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(state, content_uses_composable, command_uses_composable)
        }),
    },
    CapabilityUpgrade {
        name: "modeling_primitives_v1",
        diagnostic: "new modeling data requires modeling_primitives_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(state, content_uses_modeling, uses_modeling)
        }),
    },
    CapabilityUpgrade {
        name: "mechanical_modeling_v1",
        diagnostic: "mechanical data requires mechanical_modeling_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(state, content_uses_mechanical, uses_mechanical)
        }),
    },
    CapabilityUpgrade {
        name: "angled_modeling_v1",
        diagnostic: "angled modeling data requires angled_modeling_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["plane_cut", "face_feature", "fillet_edges"],
            #[cfg(test)]
            oracle: uses_angled::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "game_assets_v1",
        diagnostic: "game asset data requires game_assets_v1 capability",
        in_use: CapabilityUse::LedgerValue {
            predicate: uses_game_value,
            #[cfg(test)]
            oracle: uses_game::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "modular_game_assets_v1",
        diagnostic: "modular data requires modular_game_assets_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &[
                "game_connect",
                "quad_bridge",
                "grid_fill",
                "bezier_sweep",
                "connected_unwrap",
                "unwrap_charts",
                "texel_density",
            ],
            #[cfg(test)]
            oracle: uses_modular::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "articulated_game_assets_v1",
        diagnostic: "articulated data requires articulated_game_assets_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &[
                "duplicate_region",
                "separate_region",
                "cut_region",
                "connect_corners",
                "prismatic_fillet",
                "unwrap_disk",
            ],
            #[cfg(test)]
            oracle: uses_articulated::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "curved_hard_surface_v1",
        diagnostic: "curved modeling data requires curved_hard_surface_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &[
                "subdivide_semi_sharp",
                "local_bevel",
                "conform",
                "lattice",
                "conformal_uv",
                "stitch_uv",
                "pack_uv_density",
                "straighten_planar_uv",
                "unfold_uv_strip",
            ],
            #[cfg(test)]
            oracle: uses_curved::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "surface_detailing_v1",
        diagnostic: "surface detailing data requires surface_detailing_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &[
                "surface_region",
                "surface_cut",
                "conform_surface",
                "multi_sweep",
            ],
            #[cfg(test)]
            oracle: uses_detailing::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "shell_finishing_v1",
        diagnostic: "shell finishing data requires shell_finishing_v1 capability",
        in_use: CapabilityUse::LedgerValue {
            predicate: uses_shell_finishing_value,
            #[cfg(test)]
            oracle: uses_shell_finishing::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "surface_attachments_v1",
        diagnostic: "surface attachment data requires surface_attachments_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["surface_attach"],
            #[cfg(test)]
            oracle: uses_attachments::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "prismatic_bevel_v1",
        diagnostic: "prismatic bevel data requires prismatic_bevel_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["prismatic_bevel"],
            #[cfg(test)]
            oracle: uses_prismatic_bevel::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "curved_quad_editing_v1",
        diagnostic: "curved quad editing data requires curved_quad_editing_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["curved_loop_cut_reprofile", "curved_edge_slide"],
            #[cfg(test)]
            oracle: uses_curved_quad_editing::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "opening_rims_v1",
        diagnostic: "opening rim data requires opening_rims_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["opening_rim"],
            #[cfg(test)]
            oracle: uses_opening_rim::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "finishing_attributes_v1",
        diagnostic: "generated bevel charts require finishing_attributes_v1 capability",
        in_use: CapabilityUse::LedgerValue {
            predicate: uses_finishing_attributes_value,
            #[cfg(test)]
            oracle: uses_finishing_attributes::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "fitted_panels_v1",
        diagnostic: "fitted panel data requires fitted_panels_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["fitted_panel"],
            #[cfg(test)]
            oracle: uses_fitted_panels::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "concave_profile_offsets_v1",
        diagnostic: "miter profile offset data requires concave_profile_offsets_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["profile_offset_miter"],
            #[cfg(test)]
            oracle: uses_concave_offsets::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "shaped_opening_rims_v1",
        diagnostic: "shaped opening rim data requires shaped_opening_rims_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["shaped_opening_rim"],
            #[cfg(test)]
            oracle: uses_shaped_opening_rim::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "panel_seats_v1",
        diagnostic: "panel seat data requires panel_seats_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["panel_seat"],
            #[cfg(test)]
            oracle: uses_panel_seats::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "profile_append_v1",
        diagnostic: "profile append data requires profile_append_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["append_profile"],
            #[cfg(test)]
            oracle: uses_profile_append::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "edited_opening_rims_v1",
        diagnostic: "edited opening rim data requires edited_opening_rims_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["edited_opening_rim"],
            #[cfg(test)]
            oracle: uses_edited_opening_rim::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "connected_bevel_v1",
        diagnostic: "connected bevel data requires connected_bevel_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["connected_bevel"],
            #[cfg(test)]
            oracle: uses_connected_bevel::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "rounded_bevel_v1",
        diagnostic: "rounded bevel data requires rounded_bevel_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["rounded_bevel"],
            #[cfg(test)]
            oracle: uses_rounded_bevel::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "integrated_pockets_v1",
        diagnostic: "attributed regions, profile pockets and integrated panel seats require integrated_pockets_v1 capability",
        in_use: CapabilityUse::LedgerValue {
            predicate: uses_integrated_pockets_value,
            #[cfg(test)]
            oracle: uses_integrated_pockets::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "feature_finishing_v1",
        diagnostic: "pocket finishing, raised profiles and path features require feature_finishing_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["pocket_finish", "raised_profile", "path_feature"],
            #[cfg(test)]
            oracle: uses_feature_finishing::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "closed_features_v1",
        diagnostic: "closed path features, edge flanges, feature patterns and live component selections require closed_features_v1 capability",
        in_use: CapabilityUse::LedgerValue {
            predicate: uses_closed_features_value,
            #[cfg(test)]
            oracle: uses_closed_features::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "mesh_edit_primitives_v1",
        diagnostic: "mesh editing primitives and vertex bounds queries require mesh_edit_primitives_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &[
                "split_edges",
                "merge_vertices",
                "bevel_vertices",
                "extrude_edges",
                "extrude_region_transform",
                "vertex_bounds",
            ],
            #[cfg(test)]
            oracle: uses_mesh_edit_primitives::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "local_mesh_modeling_v1",
        diagnostic: "selective face subdivision, individual faces, broader dissolve and knife paths require local_mesh_modeling_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &[
                "subdivide_faces",
                "inset_faces_individual",
                "extrude_faces_individual",
                "dissolve_vertices",
                "dissolve_edges_region",
                "dissolve_faces",
                "knife_path",
            ],
            #[cfg(test)]
            oracle: uses_local_mesh_modeling::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "topology_editing_v1",
        diagnostic: "face triangulation, triangle-to-quad conversion, vertex slide and ripping require topology_editing_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &[
                "triangulate_faces",
                "triangles_to_quads",
                "vertex_slide",
                "rip_edges",
                "rip_vertices",
            ],
            #[cfg(test)]
            oracle: uses_topology_editing::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "mesh_shaping_v1",
        diagnostic: "shrink/fatten, circularize, loop spacing and spin extrusion require mesh_shaping_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &[
                "shrink_fatten",
                "circularize_loop",
                "space_loop",
                "spin_extrude",
            ],
            #[cfg(test)]
            oracle: uses_mesh_shaping::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "edge_frame_primitives_v1",
        diagnostic: "edge loop offsets, wireframes, rounded vertex bevels and spherize require edge_frame_primitives_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &[
                "offset_edge_loop",
                "wireframe",
                "rounded_bevel_vertices",
                "spherize",
            ],
            #[cfg(test)]
            oracle: uses_edge_frame_primitives::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "loop_connections_v1",
        diagnostic: "internal loop offsets, boundary resampling, curved bridges and surface wireframes require loop_connections_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &[
                "offset_internal_edge_loop",
                "resample_boundary",
                "curved_bridge",
                "surface_wireframe",
            ],
            #[cfg(test)]
            oracle: uses_loop_connections::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "boundary_shape_primitives_v1",
        diagnostic: "attached curve extrusion, open offsets, custom-profile bevels and guided fills require boundary_shape_primitives_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &[
                "extrude_along_curve",
                "offset_edge_chain",
                "custom_profile_bevel",
                "guided_quad_fill",
            ],
            #[cfg(test)]
            oracle: uses_boundary_shapes::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "elbow_modeling_primitives_v1",
        diagnostic: "attached lofts, nonplanar patches, variable shells and angled profiles require elbow_modeling_primitives_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &[
                "attached_loft",
                "nonplanar_quad_fill",
                "variable_shell",
                "angled_profile_bevel",
            ],
            #[cfg(test)]
            oracle: uses_elbow_modeling::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "shoulder_modeling_primitives_v1",
        diagnostic: "variable bevels, surface blends, quad shells and branch surfaces require shoulder_modeling_primitives_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &[
                "variable_profile_bevel",
                "surface_matched_bridge",
                "surface_matched_fill",
                "quad_shell",
                "branch_surface",
            ],
            #[cfg(test)]
            oracle: uses_shoulder_modeling::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "wrist_topology_primitives_v1",
        diagnostic: "tapered bevel tips, quad transitions, quad resampling and surface support loops require wrist_topology_primitives_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &[
                "tapered_profile_bevel",
                "quad_transition_bridge",
                "quad_resample_boundary",
                "offset_surface_edge_loop",
            ],
            #[cfg(test)]
            oracle: uses_wrist_topology::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "character_modeling_v1",
        diagnostic: "character shaping, quad flow and retopology require character_modeling_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &[
                "character_shape",
                "quad_rotate_edge",
                "retopo_draw_quad",
                "retopo_extrude_quad",
                "retopo_relax",
            ],
            #[cfg(test)]
            oracle: uses_character_modeling::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "organic_character_tools_v1",
        diagnostic: "projected retopology and triangle remeshing require organic_character_tools_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &[
                "retopo_strip",
                "retopo_bridge",
                "retopo_patch",
                "remesh_triangles",
            ],
            #[cfg(test)]
            oracle: uses_organic_character_tools::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "anatomy_modeling_tools_v1",
        diagnostic: "surface tracing, curve sculpting, ARAP deformation and quad junctions require anatomy_modeling_tools_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &[
                "surface_trace",
                "curve_sculpt",
                "arap_deform",
                "quad_junction",
            ],
            #[cfg(test)]
            oracle: uses_anatomy_modeling_tools::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "facial_modeling_tools_v1",
        diagnostic: "surface bands, irregular quad fills, density remeshing and volume ARAP require facial_modeling_tools_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &[
                "surface_offset_band",
                "irregular_quad_fill",
                "remesh_density",
                "volume_arap",
            ],
            #[cfg(test)]
            oracle: uses_facial_modeling_tools::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "subdivision_topology_tools_v1",
        diagnostic: "quad patch replacement, inset bands and strip removal require subdivision_topology_tools_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["quad_patch_replace", "quad_inset_band", "quad_strip_remove"],
            #[cfg(test)]
            oracle: uses_subdivision_topology_tools::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "quad_region_inset_v1",
        diagnostic: "quad region inset requires quad_region_inset_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["quad_region_inset"],
            #[cfg(test)]
            oracle: uses_quad_region_inset::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "curved_region_extrusion_v1",
        diagnostic: "curved region extrusion requires curved_region_extrusion_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["extrude_curved_region"],
            #[cfg(test)]
            oracle: uses_curved_region_extrusion::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "fit_loop_curve_v1",
        diagnostic: "authored loop curve fitting requires fit_loop_curve_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["fit_loop_curve"],
            #[cfg(test)]
            oracle: uses_fit_loop_curve::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "extrude_normal_region_v1",
        diagnostic: "surface normal region extrusion requires extrude_normal_region_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["extrude_normal_region"],
            #[cfg(test)]
            oracle: uses_extrude_normal_region::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "inset_curved_region_v1",
        diagnostic: "width-driven curved region inset requires inset_curved_region_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["inset_curved_region"],
            #[cfg(test)]
            oracle: uses_inset_curved_region::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "fit_patch_boundary_v1",
        diagnostic: "boundary-driven patch fitting requires fit_patch_boundary_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["fit_patch_boundary"],
            #[cfg(test)]
            oracle: uses_fit_patch_boundary::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "solved_quad_junction_v1",
        diagnostic: "solved quad junctions require solved_quad_junction_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["solved_quad_junction"],
            #[cfg(test)]
            oracle: uses_solved_quad_junction::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "fit_edge_chain_v1",
        diagnostic: "authored edge chain fitting requires fit_edge_chain_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["fit_edge_chain"],
            #[cfg(test)]
            oracle: uses_fit_edge_chain::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "partial_quad_strip_remove_v1",
        diagnostic: "partial quad strip removal requires partial_quad_strip_remove_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["partial_quad_strip_remove"],
            #[cfg(test)]
            oracle: uses_partial_quad_strip_remove::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "solved_partial_quad_strip_remove_v1",
        diagnostic: "solved partial strip removal requires solved_partial_quad_strip_remove_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["solved_partial_quad_strip_remove"],
            #[cfg(test)]
            oracle: uses_solved_partial_quad_strip_remove::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "quad_pole_relocate_v1",
        diagnostic: "quad pole relocation requires quad_pole_relocate_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["quad_pole_relocate"],
            #[cfg(test)]
            oracle: uses_quad_pole_relocate::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "partial_quad_strip_insert_v1",
        diagnostic: "partial quad strip insertion requires partial_quad_strip_insert_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &[
                "partial_quad_strip_insert",
                "solved_partial_quad_strip_insert",
            ],
            #[cfg(test)]
            oracle: uses_partial_quad_strip_insert::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "quad_pole_route_v1",
        diagnostic: "quad pole routes require quad_pole_route_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["quad_pole_route"],
            #[cfg(test)]
            oracle: uses_quad_pole_route::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "quad_support_rows_v1",
        diagnostic: "generated support rows and profiled spacing require quad_support_rows_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["solved_quad_strip_insert", "profile_quad_row"],
            #[cfg(test)]
            oracle: uses_quad_support_rows::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "subdivision_patch_fair_v1",
        diagnostic: "subdivision patch fairing requires subdivision_patch_fair_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["subdivision_patch_fair"],
            #[cfg(test)]
            oracle: uses_subdivision_patch_fair::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "subdivision_surface_control_v1",
        diagnostic: "subdivision surface controls require subdivision_surface_control_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &[
                "subdivision_surface_handles",
                "subdivision_contour_fit",
                "subdivision_patch_fit",
            ],
            #[cfg(test)]
            oracle: uses_subdivision_surface_control::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "subdivision_form_controls_v1",
        diagnostic: "subdivision form controls require subdivision_form_controls_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &[
                "subdivision_directional_handles",
                "subdivision_frame_fit",
                "subdivision_view_contour_fit",
            ],
            #[cfg(test)]
            oracle: uses_subdivision_form_controls::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "subdivision_constrained_form_v1",
        diagnostic: "constrained subdivision controls require subdivision_constrained_form_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &[
                "subdivision_joint_fit",
                "subdivision_constrained_fair",
                "subdivision_curve_brush",
                "subdivision_contour_spacing",
            ],
            #[cfg(test)]
            oracle: uses_subdivision_constrained_form::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "semantic_targets_v1",
        diagnostic: "composable semantic targets require semantic_targets_v1 capability",
        in_use: CapabilityUse::LedgerValue {
            predicate: uses_semantic_targets_value,
            #[cfg(test)]
            oracle: uses_semantic_targets::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "guarded_transactions_v1",
        diagnostic: "transaction goals require guarded_transactions_v1 capability",
        in_use: CapabilityUse::LedgerValue {
            predicate: uses_goals_value,
            #[cfg(test)]
            oracle: uses_goals::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "flexible_quad_connections_v1",
        diagnostic: "flexible quad connections require flexible_quad_connections_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["adaptive_quad_bridge", "guided_irregular_quad_fill"],
            #[cfg(test)]
            oracle: uses_flexible_quad_connections::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "curved_modeling_tools_v1",
        diagnostic: "curved modeling tools require curved_modeling_tools_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["inset_surface_region", "bevel_quad_chain"],
            #[cfg(test)]
            oracle: uses_curved_modeling_tools::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "controlled_curved_bevels_v1",
        diagnostic: "controlled curved bevels require controlled_curved_bevels_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["bevel_quad_chain_controlled", "bevel_quad_corner"],
            #[cfg(test)]
            oracle: uses_controlled_curved_bevels::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "connected_curved_bevels_v1",
        diagnostic: "connected curved bevels require connected_curved_bevels_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &[
                "insert_quad_chain_stations",
                "bevel_quad_chains_connected",
                "bevel_quad_chain_terminated",
            ],
            #[cfg(test)]
            oracle: uses_connected_curved_bevels::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "quad_bevel_routes_v1",
        diagnostic: "quad bevel routes require quad_bevel_routes_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["bevel_quad_route"],
            #[cfg(test)]
            oracle: uses_quad_bevel_routes::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "quad_detail_junctions_v1",
        diagnostic: "quad detail graphs require quad_detail_junctions_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["quad_detail_graph"],
            #[cfg(test)]
            oracle: uses_quad_detail_graphs::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "quad_profile_graphs_v1",
        diagnostic: "quad profile graphs require quad_profile_graphs_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["quad_profile_graph"],
            #[cfg(test)]
            oracle: uses_quad_profile_graphs::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "quad_profile_networks_v1",
        diagnostic: "quad profile networks require quad_profile_networks_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["quad_profile_network"],
            #[cfg(test)]
            oracle: uses_quad_profile_networks::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "profile_transition_controls_v1",
        diagnostic: "profile transition controls require profile_transition_controls_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["quad_profile_network_refined", "subdivision_crease_fair"],
            #[cfg(test)]
            oracle: uses_profile_transition_controls::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "curved_profile_sections_v1",
        diagnostic: "curved profile sections require curved_profile_sections_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["quad_profile_network_curved"],
            #[cfg(test)]
            oracle: uses_curved_profile_sections::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "modeling_composition_v1",
        diagnostic: "blended profile networks and directional shells require modeling_composition_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["quad_profile_network_blended", "directional_quad_shell"],
            #[cfg(test)]
            oracle: uses_modeling_composition::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "flexible_profile_networks_v1",
        diagnostic: "extended profile networks require flexible_profile_networks_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["quad_profile_network_extended"],
            #[cfg(test)]
            oracle: uses_extended_profiles::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "surface_profile_networks_v1",
        diagnostic: "surface profile networks require surface_profile_networks_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["surface_profile_network"],
            #[cfg(test)]
            oracle: uses_surface_profiles::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "surface_profile_paths_v1",
        diagnostic: "authored surface profile paths require surface_profile_paths_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["surface_profile_paths"],
            #[cfg(test)]
            oracle: uses_surface_profile_paths::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "authored_path_finishing_v1",
        diagnostic: "authored path finishing requires authored_path_finishing_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["surface_profile_paths_finished"],
            #[cfg(test)]
            oracle: uses_authored_path_finishing::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "surface_topology_transitions_v1",
        diagnostic: "surface topology transitions require surface_topology_transitions_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &[
                "generated_pole_patch",
                "controlled_shoulder_transition",
                "tangent_junction_patch",
            ],
            #[cfg(test)]
            oracle: uses_surface_topology_transitions::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "full_profile_junctions_v1",
        diagnostic: "full profile junctions and boundary row controls require full_profile_junctions_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["boundary_row_control", "profile_junction_patch"],
            #[cfg(test)]
            oracle: uses_full_profile_junctions::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "dimensional_junction_modeling_v1",
        diagnostic: "dimensional profile junctions and blending rows require dimensional_junction_modeling_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["dimensional_profile_junction", "boundary_blending_rows"],
            #[cfg(test)]
            oracle: uses_dimensional_junction_modeling::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "curved_dimensional_sections_v1",
        diagnostic: "dimensional background references and physical bands require curved_dimensional_sections_v1 capability",
        in_use: CapabilityUse::LedgerValue {
            predicate: uses_curved_dimensional_sections_value,
            #[cfg(test)]
            oracle: uses_curved_dimensional_sections::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "dimensional_normal_charts_v1",
        diagnostic: "normal-offset dimensional background mapping requires dimensional_normal_charts_v1 capability",
        in_use: CapabilityUse::LedgerValue {
            predicate: uses_dimensional_normal_charts_value,
            #[cfg(test)]
            oracle: uses_dimensional_normal_charts::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "planar_profile_offsets_v1",
        diagnostic: "joined profile offsets and bands require planar_profile_offsets_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["profile_offset_joined", "profile_offset_band"],
            #[cfg(test)]
            oracle: uses_planar_offsets::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "profile_solid_construction_v1",
        diagnostic: "profile solid construction requires profile_solid_construction_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &[
                "profile_extrude_draft",
                "profile_extrude_stepped",
                "profile_hollow",
            ],
            #[cfg(test)]
            oracle: uses_profile_solids::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "terrain_modeling_v1",
        diagnostic: "heightfields and terrain strips require terrain_modeling_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["heightfield", "terrain_strip"],
            #[cfg(test)]
            oracle: uses_terrain_modeling::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "site_modeling_v1",
        diagnostic: "site geometry requires site_modeling_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["terrain_grade", "terrain_footprint", "terrain_network"],
            #[cfg(test)]
            oracle: uses_site_modeling::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "current_state_checkpoint_v1",
        diagnostic: "current-state checkpoint barriers require current_state_checkpoint_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            state.history_base_revision.is_some() || !state.retired_requests.is_empty()
        }),
    },
    CapabilityUpgrade {
        name: "site_access_v1",
        diagnostic: "site access operations require site_access_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &[
                "terrain_corridor",
                "terrain_earthwork",
                "retaining_wall",
                "stairs",
            ],
            #[cfg(test)]
            oracle: uses_site_access::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "building_shell_v1",
        diagnostic: "building shell operations require building_shell_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["wall_path", "building_roof", "stair_flights"],
            #[cfg(test)]
            oracle: uses_building_shell::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "vegetation_v1",
        diagnostic: "vegetation constructors require vegetation_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["branch_network", "leaf_blade", "frond", "root_flare"],
            #[cfg(test)]
            oracle: uses_vegetation::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "composable_plants_v1",
        diagnostic: "composable plant constructors require composable_plants_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["branch_graph", "shaped_leaf", "plant_rosette"],
            #[cfg(test)]
            oracle: uses_composable_plants::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "reusable_resources_v1",
        diagnostic: "named curve and profile resources require reusable_resources_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &[
                "define_curve",
                "define_profile",
                "sweep_resources",
                "append_profile_resource",
            ],
            #[cfg(test)]
            oracle: uses_reusable_resources::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "curve_driven_modeling_v1",
        diagnostic: "curve derivations and named construction consumers require curve_driven_modeling_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &[
                "define_closed_curve",
                "derive_curve",
                "closed_sweep_resources",
                "loft_resources",
                "curve_repeat_resource",
                "closed_curve_sweep",
            ],
            #[cfg(test)]
            oracle: uses_curve_driven::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "path_shaping_v1",
        diagnostic: "sampled path shaping and mesh path deformation require path_shaping_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &[
                "define_path",
                "sample_curve_path",
                "derive_path",
                "join_paths",
                "sweep_path_resources",
                "path_repeat_resource",
                "path_deform_resource",
                "path_deform",
                "open_path_sweep",
            ],
            #[cfg(test)]
            oracle: uses_path_shaping::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "rail_guided_surfaces_v1",
        diagnostic: "profile correspondence and rail-guided surfaces require rail_guided_surfaces_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &[
                "resample_profile",
                "define_open_section",
                "profile_transition_resources",
                "path_loft_resources",
                "two_rail_sweep_resources",
                "open_section_sweep_resources",
                "profile_transition",
                "path_loft",
                "two_rail_sweep",
                "open_section_sweep",
            ],
            #[cfg(test)]
            oracle: uses_rail_guided_surfaces::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "connected_surface_modeling_v1",
        diagnostic: "quad rail surfaces, variable open sweeps and attached open-chain lofts require connected_surface_modeling_v1 capability",
        in_use: CapabilityUse::LedgerValue {
            predicate: uses_connected_surfaces_value,
            #[cfg(test)]
            oracle: uses_connected_surfaces::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "remesh_quality_v1",
        diagnostic: "quality remeshing requires remesh_quality_v1 capability",
        in_use: CapabilityUse::LedgerValue {
            predicate: uses_remesh_quality_value,
            #[cfg(test)]
            oracle: uses_remesh_quality::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "vertex_path_modeling_v1",
        diagnostic: "existing-vertex knife paths and connect_vertex_path require vertex_path_modeling_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["knife_vertex_path", "connect_vertex_path"],
            #[cfg(test)]
            oracle: uses_vertex_paths::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "physical_triangle_refinement_v1",
        diagnostic: "explicit-quad physical triangle subdivision requires physical_triangle_refinement_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["subdivide_surface_faces"],
            #[cfg(test)]
            oracle: uses_physical_refinement::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "surface_triangle_cutting_v1",
        diagnostic: "physical-triangle edge splits and authored surface cuts require surface_triangle_cutting_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &[
                "split_surface_edges",
                "knife_surface_path",
                "cut_surface_loop",
            ],
            #[cfg(test)]
            oracle: uses_surface_triangle_cutting::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "local_topology_cleanup_v1",
        diagnostic: "targeted edge collapse and bounded triangle rotation require local_topology_cleanup_v1 capability",
        in_use: CapabilityUse::LedgerKinds {
            kinds: &["collapse_edge_to", "rotate_triangle_edge"],
            #[cfg(test)]
            oracle: uses_local_topology_cleanup::<serde_json::Value>,
        },
    },
    CapabilityUpgrade {
        name: "set_vertex_positions_v1",
        diagnostic: "authored vertex position batches require set_vertex_positions_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(state, |_| false, command_uses_vertex_positions)
        }),
    },
    CapabilityUpgrade {
        name: "sampled_surface_expressions_v1",
        diagnostic: "finite sampled surface expressions require sampled_surface_expressions_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(
                state,
                content_uses_sampled_surfaces,
                command_uses_sampled_surfaces,
            )
        }),
    },
    CapabilityUpgrade {
        name: "indexed_surface_v1",
        diagnostic: "authored indexed polygon surfaces require indexed_surface_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(
                state,
                content_uses_indexed_surfaces,
                command_uses_indexed_surfaces,
            )
        }),
    },
    CapabilityUpgrade {
        name: "separable_height_grid_v1",
        diagnostic: "retained separable height grids require separable_height_grid_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(
                state,
                content_uses_separable_height_grids,
                command_uses_separable_height_grids,
            )
        }),
    },
    CapabilityUpgrade {
        name: "plane_capped_profile_v1",
        diagnostic: "retained plane-capped profiles require plane_capped_profile_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(
                state,
                content_uses_plane_capped_profiles,
                command_uses_plane_capped_profiles,
            )
        }),
    },
    CapabilityUpgrade {
        name: "plane_capped_profile_quality_ears_v1",
        diagnostic: "quality-ear plane-capped profiles require plane_capped_profile_quality_ears_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(
                state,
                content_uses_quality_plane_capped_profiles,
                command_uses_quality_plane_capped_profiles,
            )
        }),
    },
    CapabilityUpgrade {
        name: "rounded_box_v1",
        diagnostic: "rounded box surfaces require rounded_box_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(
                state,
                |content| {
                    content
                        .program
                        .as_ref()
                        .is_some_and(|p| program_uses_rounded_box(&p.definition))
                },
                command_uses_rounded_box,
            )
        }),
    },
    CapabilityUpgrade {
        name: "quad_sphere_v1",
        diagnostic: "quad sphere surfaces require quad_sphere_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(
                state,
                |content| {
                    content
                        .program
                        .as_ref()
                        .is_some_and(|p| program_uses_quad_sphere(&p.definition))
                },
                command_uses_quad_sphere,
            )
        }),
    },
    CapabilityUpgrade {
        name: "spherical_cap_v1",
        diagnostic: "spherical cap surfaces require spherical_cap_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(
                state,
                |content| {
                    content
                        .program
                        .as_ref()
                        .is_some_and(|p| program_uses_spherical_cap(&p.definition))
                },
                command_uses_spherical_cap,
            )
        }),
    },
    CapabilityUpgrade {
        name: "superellipse_profiles_v1",
        diagnostic: "superellipse profiles require superellipse_profiles_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(
                state,
                |content| {
                    content
                        .program
                        .as_ref()
                        .is_some_and(|p| program_uses_superellipse(&p.definition))
                },
                command_uses_superellipse,
            )
        }),
    },
    CapabilityUpgrade {
        name: "helix_paths_v1",
        diagnostic: "declarative helix paths require helix_paths_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(
                state,
                |content| {
                    content
                        .program
                        .as_ref()
                        .is_some_and(|p| program_uses_helix(&p.definition))
                },
                command_uses_helix,
            )
        }),
    },
    CapabilityUpgrade {
        name: "circular_arc_paths_v1",
        diagnostic: "declarative circular arc paths require circular_arc_paths_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(
                state,
                |content| {
                    content
                        .program
                        .as_ref()
                        .is_some_and(|p| program_uses_arc(&p.definition))
                },
                command_uses_arc,
            )
        }),
    },
    CapabilityUpgrade {
        name: "preserve_face_boundary_v1",
        diagnostic: "semantic face boundary goals require preserve_face_boundary_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(state, |_| false, command_uses_face_boundary_goal)
        }),
    },
    CapabilityUpgrade {
        name: "preserve_face_attributes_v1",
        diagnostic: "semantic face attribute goals require preserve_face_attributes_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(state, |_| false, command_uses_face_attributes_goal)
        }),
    },
    CapabilityUpgrade {
        name: "sampled_open_sweep_tangents_v1",
        diagnostic: "sampled open sweep endpoint controls require sampled_open_sweep_tangents_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(
                state,
                |content| {
                    content
                        .program
                        .as_ref()
                        .is_some_and(|p| program_uses_sweep_tangents(&p.definition))
                },
                command_uses_sweep_tangents,
            )
        }),
    },
    CapabilityUpgrade {
        name: "analytic_arc_sweep_frames_v1",
        diagnostic: "analytic arc sweep endpoint policies require analytic_arc_sweep_frames_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(
                state,
                |content| {
                    content
                        .program
                        .as_ref()
                        .is_some_and(|p| program_uses_analytic_arc_frames(&p.definition))
                },
                command_uses_analytic_arc_frames,
            )
        }),
    },
    CapabilityUpgrade {
        name: "catenary_paths_v1",
        diagnostic: "named catenary paths require catenary_paths_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(
                state,
                |content| {
                    content
                        .program
                        .as_ref()
                        .is_some_and(|p| program_uses_catenary(&p.definition))
                },
                command_uses_catenary,
            )
        }),
    },
    CapabilityUpgrade {
        name: "logical_face_normals_v1",
        diagnostic: "logical polygon normal policy requires logical_face_normals_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(
                state,
                content_uses_logical_face_normals,
                command_uses_logical_face_normals,
            )
        }),
    },
    CapabilityUpgrade {
        name: "station_index_sweep_uv_v1",
        diagnostic: "station-index cubic sweep UVs require station_index_sweep_uv_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(
                state,
                content_uses_station_index_sweep_uv,
                command_uses_station_index_sweep_uv,
            )
        }),
    },
    CapabilityUpgrade {
        name: "path_simplification_v1",
        diagnostic: "simplified named paths require path_simplification_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(
                state,
                content_uses_path_simplification,
                command_uses_path_simplification,
            )
        }),
    },
    CapabilityUpgrade {
        name: "clothoid_paths_v1",
        diagnostic: "named clothoid paths require clothoid_paths_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(
                state,
                content_uses_clothoid_paths,
                command_uses_clothoid_paths,
            )
        }),
    },
    CapabilityUpgrade {
        name: "sweep_station_tangents_v1",
        diagnostic: "all-station sweep directions require sweep_station_tangents_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(
                state,
                content_uses_station_tangents,
                command_uses_station_tangents,
            )
        }),
    },
    CapabilityUpgrade {
        name: "analytic_arc_station_frames_v1",
        diagnostic: "analytic arc station frames require analytic_arc_station_frames_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(
                state,
                content_uses_arc_station_frames,
                command_uses_arc_station_frames,
            )
        }),
    },
    CapabilityUpgrade {
        name: "cyclic_profile_quad_row_v1",
        diagnostic: "cyclic profile quad rows require cyclic_profile_quad_row_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(
                state,
                content_uses_cyclic_profile_row,
                command_uses_cyclic_profile_row,
            )
        }),
    },
    CapabilityUpgrade {
        name: "edge_path_sweep_v1",
        diagnostic: "source-edge path sweeps require edge_path_sweep_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(
                state,
                content_uses_edge_path_sweep,
                command_uses_edge_path_sweep,
            )
        }),
    },
    CapabilityUpgrade {
        name: "mirror_weld_v1",
        diagnostic: "axis-aligned mirror welds require mirror_weld_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(state, content_uses_mirror_weld, command_uses_mirror_weld)
        }),
    },
    CapabilityUpgrade {
        name: "cap_boundary_region_v1",
        diagnostic: "named planar boundary caps require cap_boundary_region_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(
                state,
                content_uses_cap_boundary_region,
                command_uses_cap_boundary_region,
            )
        }),
    },
    CapabilityUpgrade {
        name: "stitch_boundary_loops_v1",
        diagnostic: "anchored boundary stitches require stitch_boundary_loops_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(
                state,
                content_uses_stitch_boundary_loops,
                command_uses_stitch_boundary_loops,
            )
        }),
    },
    CapabilityUpgrade {
        name: "plane_trim_v1",
        diagnostic: "selected binary64 plane trims require plane_trim_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(state, content_uses_plane_trim, command_uses_plane_trim)
        }),
    },
    CapabilityUpgrade {
        name: "extrude_section_v1",
        diagnostic: "associative world-space section extrusions require extrude_section_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(
                state,
                content_uses_extrude_section,
                command_uses_extrude_section,
            )
        }),
    },
    CapabilityUpgrade {
        name: "shell_holed_sheet_v1",
        diagnostic: "logical-holed sheet shells require shell_holed_sheet_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(
                state,
                content_uses_shell_holed_sheet,
                command_uses_shell_holed_sheet,
            )
        }),
    },
    CapabilityUpgrade {
        name: "parting_cut_v1",
        diagnostic: "finite-width ordinary parting cuts require parting_cut_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(state, content_uses_parting_cut, command_uses_parting_cut)
        }),
    },
    CapabilityUpgrade {
        name: "extrude_perforated_region_v1",
        diagnostic: "curved perforated-region extrusions require extrude_perforated_region_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(
                state,
                content_uses_extrude_perforated_region,
                command_uses_extrude_perforated_region,
            )
        }),
    },
    CapabilityUpgrade {
        name: "inset_perforated_surface_region_v1",
        diagnostic: "source-traced perforated-region insets require inset_perforated_surface_region_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(
                state,
                content_uses_inset_perforated_surface_region,
                command_uses_inset_perforated_surface_region,
            )
        }),
    },
    CapabilityUpgrade {
        name: "attributed_boolean_solid_v1",
        diagnostic: "attributed solid booleans require attributed_boolean_solid_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(
                state,
                content_uses_attributed_boolean_solid,
                command_uses_attributed_boolean_solid,
            )
        }),
    },
    CapabilityUpgrade {
        name: "copy_face_region_v1",
        diagnostic: "detached face-region copies require copy_face_region_v1 capability",
        in_use: CapabilityUse::Check(|state| {
            uses_content_or_commands(
                state,
                content_uses_copy_face_region,
                command_uses_copy_face_region,
            )
        }),
    },
];

fn content_uses_edge_path_sweep(content: &Content) -> bool {
    content
        .program
        .as_ref()
        .is_some_and(|p| program_uses_edge_path_sweep(&p.definition))
}
pub(crate) fn document_uses_edge_path_sweep(document: &Document) -> bool {
    uses_content_or_commands(
        &document.state,
        content_uses_edge_path_sweep,
        command_uses_edge_path_sweep,
    )
}
fn action_uses_edge_path_sweep(action: &program::Action) -> bool {
    match action {
        program::Action::Edit {
            operation: program::Edit::EdgePathSweep { .. },
            ..
        } => true,
        program::Action::Body { steps, .. } => {
            steps.iter().any(|s| action_uses_edge_path_sweep(&s.action))
        }
        program::Action::Boolean { operand, .. } => action_uses_edge_path_sweep(operand),
        _ => false,
    }
}
pub(crate) fn program_uses_edge_path_sweep(program: &program::Program) -> bool {
    program
        .steps
        .iter()
        .any(|s| action_uses_edge_path_sweep(&s.action))
}
pub(crate) fn command_uses_edge_path_sweep(command: &Command) -> bool {
    match command {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_edge_path_sweep(program)
        }
        Command::Operation {
            operation: Operation::EdgePathSweep { .. },
            ..
        } => true,
        Command::ApplyToSelection { operation, .. } | Command::ApplyToTarget { operation, .. } => {
            matches!(operation, SelectionOperation::EdgePathSweep { .. })
        }
        _ => false,
    }
}

fn content_uses_mirror_weld(content: &Content) -> bool {
    content
        .program
        .as_ref()
        .is_some_and(|p| program_uses_mirror_weld(&p.definition))
}
pub(crate) fn document_uses_mirror_weld(document: &Document) -> bool {
    uses_content_or_commands(
        &document.state,
        content_uses_mirror_weld,
        command_uses_mirror_weld,
    )
}
fn action_uses_mirror_weld(action: &program::Action) -> bool {
    match action {
        program::Action::Edit {
            operation: program::Edit::MirrorWeld { .. },
            ..
        } => true,
        program::Action::Body { steps, .. } => {
            steps.iter().any(|s| action_uses_mirror_weld(&s.action))
        }
        program::Action::Boolean { operand, .. } => action_uses_mirror_weld(operand),
        _ => false,
    }
}
pub(crate) fn program_uses_mirror_weld(program: &program::Program) -> bool {
    program
        .steps
        .iter()
        .any(|s| action_uses_mirror_weld(&s.action))
}
pub(crate) fn command_uses_mirror_weld(command: &Command) -> bool {
    match command {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_mirror_weld(program)
        }
        Command::Operation {
            operation: Operation::MirrorWeld { .. },
            ..
        } => true,
        Command::ApplyToSelection { operation, .. } | Command::ApplyToTarget { operation, .. } => {
            matches!(operation, SelectionOperation::MirrorWeld { .. })
        }
        _ => false,
    }
}

fn content_uses_cap_boundary_region(content: &Content) -> bool {
    content
        .program
        .as_ref()
        .is_some_and(|p| program_uses_cap_boundary_region(&p.definition))
}
pub(crate) fn document_uses_cap_boundary_region(document: &Document) -> bool {
    uses_content_or_commands(
        &document.state,
        content_uses_cap_boundary_region,
        command_uses_cap_boundary_region,
    )
}
fn action_uses_cap_boundary_region(action: &program::Action) -> bool {
    match action {
        program::Action::Edit {
            operation: program::Edit::CapBoundaryRegion { .. },
            ..
        } => true,
        program::Action::Body { steps, .. } => steps
            .iter()
            .any(|s| action_uses_cap_boundary_region(&s.action)),
        program::Action::Boolean { operand, .. } => action_uses_cap_boundary_region(operand),
        _ => false,
    }
}
pub(crate) fn program_uses_cap_boundary_region(program: &program::Program) -> bool {
    program
        .steps
        .iter()
        .any(|s| action_uses_cap_boundary_region(&s.action))
}
pub(crate) fn command_uses_cap_boundary_region(command: &Command) -> bool {
    match command {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_cap_boundary_region(program)
        }
        Command::Operation {
            operation: Operation::CapBoundaryRegion { .. },
            ..
        } => true,
        Command::ApplyToSelection { operation, .. } | Command::ApplyToTarget { operation, .. } => {
            matches!(operation, SelectionOperation::CapBoundaryRegion { .. })
        }
        _ => false,
    }
}

fn content_uses_stitch_boundary_loops(content: &Content) -> bool {
    content
        .program
        .as_ref()
        .is_some_and(|p| program_uses_stitch_boundary_loops(&p.definition))
}
pub(crate) fn document_uses_stitch_boundary_loops(document: &Document) -> bool {
    uses_content_or_commands(
        &document.state,
        content_uses_stitch_boundary_loops,
        command_uses_stitch_boundary_loops,
    )
}
fn action_uses_stitch_boundary_loops(action: &program::Action) -> bool {
    match action {
        program::Action::Edit {
            operation: program::Edit::StitchBoundaryLoops { .. },
            ..
        } => true,
        program::Action::Body { steps, .. } => steps
            .iter()
            .any(|s| action_uses_stitch_boundary_loops(&s.action)),
        program::Action::Boolean { operand, .. } => action_uses_stitch_boundary_loops(operand),
        _ => false,
    }
}
pub(crate) fn program_uses_stitch_boundary_loops(program: &program::Program) -> bool {
    program
        .steps
        .iter()
        .any(|s| action_uses_stitch_boundary_loops(&s.action))
}
pub(crate) fn command_uses_stitch_boundary_loops(command: &Command) -> bool {
    match command {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_stitch_boundary_loops(program)
        }
        Command::Operation {
            operation: Operation::StitchBoundaryLoops { .. },
            ..
        } => true,
        Command::ApplyToSelection { operation, .. } | Command::ApplyToTarget { operation, .. } => {
            matches!(operation, SelectionOperation::StitchBoundaryLoops { .. })
        }
        _ => false,
    }
}

fn content_uses_plane_trim(content: &Content) -> bool {
    content
        .program
        .as_ref()
        .is_some_and(|p| program_uses_plane_trim(&p.definition))
}
pub(crate) fn document_uses_plane_trim(document: &Document) -> bool {
    uses_content_or_commands(
        &document.state,
        content_uses_plane_trim,
        command_uses_plane_trim,
    )
}
fn action_uses_plane_trim(action: &program::Action) -> bool {
    match action {
        program::Action::Edit {
            operation: program::Edit::PlaneTrim { .. },
            ..
        } => true,
        program::Action::Body { steps, .. } => {
            steps.iter().any(|s| action_uses_plane_trim(&s.action))
        }
        program::Action::Boolean { operand, .. } => action_uses_plane_trim(operand),
        _ => false,
    }
}
pub(crate) fn program_uses_plane_trim(program: &program::Program) -> bool {
    program
        .steps
        .iter()
        .any(|s| action_uses_plane_trim(&s.action))
}
pub(crate) fn command_uses_plane_trim(command: &Command) -> bool {
    match command {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_plane_trim(program)
        }
        Command::Operation {
            operation: Operation::PlaneTrim { .. },
            ..
        } => true,
        Command::ApplyToSelection { operation, .. } | Command::ApplyToTarget { operation, .. } => {
            matches!(operation, SelectionOperation::PlaneTrim { .. })
        }
        _ => false,
    }
}

fn content_uses_extrude_section(content: &Content) -> bool {
    content
        .program
        .as_ref()
        .is_some_and(|p| program_uses_extrude_section(&p.definition))
}
pub(crate) fn document_uses_extrude_section(document: &Document) -> bool {
    uses_content_or_commands(
        &document.state,
        content_uses_extrude_section,
        command_uses_extrude_section,
    )
}
fn action_uses_extrude_section(action: &program::Action) -> bool {
    match action {
        program::Action::Edit {
            operation: program::Edit::ExtrudeSection { .. },
            ..
        } => true,
        program::Action::Body { steps, .. } => {
            steps.iter().any(|s| action_uses_extrude_section(&s.action))
        }
        program::Action::Boolean { operand, .. } => action_uses_extrude_section(operand),
        _ => false,
    }
}
pub(crate) fn program_uses_extrude_section(program: &program::Program) -> bool {
    program
        .steps
        .iter()
        .any(|s| action_uses_extrude_section(&s.action))
}
pub(crate) fn command_uses_extrude_section(command: &Command) -> bool {
    match command {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_extrude_section(program)
        }
        Command::Operation {
            operation: Operation::ExtrudeSection { .. },
            ..
        } => true,
        Command::ApplyToSelection { operation, .. } | Command::ApplyToTarget { operation, .. } => {
            matches!(operation, SelectionOperation::ExtrudeSection { .. })
        }
        _ => false,
    }
}

fn content_uses_shell_holed_sheet(content: &Content) -> bool {
    content
        .program
        .as_ref()
        .is_some_and(|p| program_uses_shell_holed_sheet(&p.definition))
}
pub(crate) fn document_uses_shell_holed_sheet(document: &Document) -> bool {
    uses_content_or_commands(
        &document.state,
        content_uses_shell_holed_sheet,
        command_uses_shell_holed_sheet,
    )
}
fn action_uses_shell_holed_sheet(action: &program::Action) -> bool {
    match action {
        program::Action::Edit {
            operation: program::Edit::ShellHoledSheet { .. },
            ..
        } => true,
        program::Action::Body { steps, .. } => steps
            .iter()
            .any(|s| action_uses_shell_holed_sheet(&s.action)),
        program::Action::Boolean { operand, .. } => action_uses_shell_holed_sheet(operand),
        _ => false,
    }
}
pub(crate) fn program_uses_shell_holed_sheet(program: &program::Program) -> bool {
    program
        .steps
        .iter()
        .any(|s| action_uses_shell_holed_sheet(&s.action))
}
pub(crate) fn command_uses_shell_holed_sheet(command: &Command) -> bool {
    match command {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_shell_holed_sheet(program)
        }
        Command::Operation {
            operation: Operation::ShellHoledSheet { .. },
            ..
        } => true,
        Command::ApplyToSelection { operation, .. } | Command::ApplyToTarget { operation, .. } => {
            matches!(operation, SelectionOperation::ShellHoledSheet { .. })
        }
        _ => false,
    }
}

fn content_uses_parting_cut(content: &Content) -> bool {
    content
        .program
        .as_ref()
        .is_some_and(|p| program_uses_parting_cut(&p.definition))
}
pub(crate) fn document_uses_parting_cut(document: &Document) -> bool {
    uses_content_or_commands(
        &document.state,
        content_uses_parting_cut,
        command_uses_parting_cut,
    )
}
fn action_uses_parting_cut(action: &program::Action) -> bool {
    match action {
        program::Action::Edit {
            operation: program::Edit::PartingCut { .. },
            ..
        } => true,
        program::Action::Body { steps, .. } => {
            steps.iter().any(|s| action_uses_parting_cut(&s.action))
        }
        program::Action::Boolean { operand, .. } => action_uses_parting_cut(operand),
        _ => false,
    }
}
pub(crate) fn program_uses_parting_cut(program: &program::Program) -> bool {
    program
        .steps
        .iter()
        .any(|s| action_uses_parting_cut(&s.action))
}
pub(crate) fn command_uses_parting_cut(command: &Command) -> bool {
    match command {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_parting_cut(program)
        }
        Command::Operation {
            operation: Operation::PartingCut { .. },
            ..
        } => true,
        Command::ApplyToSelection { operation, .. } | Command::ApplyToTarget { operation, .. } => {
            matches!(operation, SelectionOperation::PartingCut { .. })
        }
        _ => false,
    }
}

fn content_uses_extrude_perforated_region(content: &Content) -> bool {
    content
        .program
        .as_ref()
        .is_some_and(|p| program_uses_extrude_perforated_region(&p.definition))
}
pub(crate) fn document_uses_extrude_perforated_region(document: &Document) -> bool {
    uses_content_or_commands(
        &document.state,
        content_uses_extrude_perforated_region,
        command_uses_extrude_perforated_region,
    )
}
fn action_uses_extrude_perforated_region(action: &program::Action) -> bool {
    match action {
        program::Action::Edit {
            operation: program::Edit::ExtrudePerforatedRegion { .. },
            ..
        } => true,
        program::Action::Body { steps, .. } => steps
            .iter()
            .any(|s| action_uses_extrude_perforated_region(&s.action)),
        program::Action::Boolean { operand, .. } => action_uses_extrude_perforated_region(operand),
        _ => false,
    }
}
pub(crate) fn program_uses_extrude_perforated_region(program: &program::Program) -> bool {
    program
        .steps
        .iter()
        .any(|s| action_uses_extrude_perforated_region(&s.action))
}
pub(crate) fn command_uses_extrude_perforated_region(command: &Command) -> bool {
    match command {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_extrude_perforated_region(program)
        }
        Command::Operation {
            operation: Operation::ExtrudePerforatedRegion { .. },
            ..
        } => true,
        Command::ApplyToSelection { operation, .. } | Command::ApplyToTarget { operation, .. } => {
            matches!(
                operation,
                SelectionOperation::ExtrudePerforatedRegion { .. }
            )
        }
        _ => false,
    }
}
fn content_uses_inset_perforated_surface_region(content: &Content) -> bool {
    content
        .program
        .as_ref()
        .is_some_and(|p| program_uses_inset_perforated_surface_region(&p.definition))
}
pub(crate) fn document_uses_inset_perforated_surface_region(document: &Document) -> bool {
    uses_content_or_commands(
        &document.state,
        content_uses_inset_perforated_surface_region,
        command_uses_inset_perforated_surface_region,
    )
}
fn action_uses_inset_perforated_surface_region(action: &program::Action) -> bool {
    match action {
        program::Action::Edit {
            operation: program::Edit::InsetPerforatedSurfaceRegion { .. },
            ..
        } => true,
        program::Action::Body { steps, .. } => steps
            .iter()
            .any(|s| action_uses_inset_perforated_surface_region(&s.action)),
        program::Action::Boolean { operand, .. } => {
            action_uses_inset_perforated_surface_region(operand)
        }
        _ => false,
    }
}
pub(crate) fn program_uses_inset_perforated_surface_region(program: &program::Program) -> bool {
    program
        .steps
        .iter()
        .any(|s| action_uses_inset_perforated_surface_region(&s.action))
}
pub(crate) fn command_uses_inset_perforated_surface_region(command: &Command) -> bool {
    match command {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_inset_perforated_surface_region(program)
        }
        Command::Operation {
            operation: Operation::InsetPerforatedSurfaceRegion { .. },
            ..
        } => true,
        Command::ApplyToSelection { operation, .. } | Command::ApplyToTarget { operation, .. } => {
            matches!(
                operation,
                SelectionOperation::InsetPerforatedSurfaceRegion { .. }
            )
        }
        _ => false,
    }
}

fn content_uses_cyclic_profile_row(content: &Content) -> bool {
    content
        .program
        .as_ref()
        .is_some_and(|p| program_uses_cyclic_profile_row(&p.definition))
}
pub(crate) fn document_uses_cyclic_profile_row(document: &Document) -> bool {
    uses_content_or_commands(
        &document.state,
        content_uses_cyclic_profile_row,
        command_uses_cyclic_profile_row,
    )
}
fn action_uses_cyclic_profile_row(action: &program::Action) -> bool {
    match action {
        program::Action::Edit {
            operation: program::Edit::ProfileQuadRow { params },
            ..
        } => params.cyclic.is_some(),
        program::Action::Body { steps, .. } => steps
            .iter()
            .any(|step| action_uses_cyclic_profile_row(&step.action)),
        program::Action::Boolean { operand, .. } => action_uses_cyclic_profile_row(operand),
        _ => false,
    }
}
pub(crate) fn program_uses_cyclic_profile_row(program: &program::Program) -> bool {
    program
        .steps
        .iter()
        .any(|step| action_uses_cyclic_profile_row(&step.action))
}
pub(crate) fn command_uses_cyclic_profile_row(command: &Command) -> bool {
    match command {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_cyclic_profile_row(program)
        }
        Command::Operation {
            operation: Operation::ProfileQuadRow { params, .. },
            ..
        } => params.cyclic.is_some(),
        Command::ApplyToSelection { operation, .. } | Command::ApplyToTarget { operation, .. } => {
            matches!(operation, SelectionOperation::ProfileQuadRow { params } if params.cyclic.is_some())
        }
        _ => false,
    }
}

fn content_uses_clothoid_paths(content: &Content) -> bool {
    content
        .program
        .as_ref()
        .is_some_and(|p| program_uses_clothoid_paths(&p.definition))
}
pub(crate) fn document_uses_clothoid_paths(document: &Document) -> bool {
    uses_content_or_commands(
        &document.state,
        content_uses_clothoid_paths,
        command_uses_clothoid_paths,
    )
}
fn action_uses_clothoid_paths(action: &program::Action) -> bool {
    match action {
        program::Action::DefineClothoid { .. } => true,
        program::Action::Body { steps, .. } => {
            steps.iter().any(|s| action_uses_clothoid_paths(&s.action))
        }
        program::Action::Boolean { operand, .. } => action_uses_clothoid_paths(operand),
        _ => false,
    }
}
pub(crate) fn program_uses_clothoid_paths(program: &program::Program) -> bool {
    program
        .steps
        .iter()
        .any(|s| action_uses_clothoid_paths(&s.action))
}
pub(crate) fn command_uses_clothoid_paths(command: &Command) -> bool {
    match command {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_clothoid_paths(program)
        }
        _ => false,
    }
}

fn content_uses_path_simplification(content: &Content) -> bool {
    content
        .program
        .as_ref()
        .is_some_and(|p| program_uses_path_simplification(&p.definition))
}
pub(crate) fn document_uses_path_simplification(document: &Document) -> bool {
    uses_content_or_commands(
        &document.state,
        content_uses_path_simplification,
        command_uses_path_simplification,
    )
}
fn action_uses_path_simplification(action: &program::Action) -> bool {
    match action {
        program::Action::DerivePath {
            edit: crate::program_paths::PathEdit::Simplify { .. },
            ..
        } => true,
        program::Action::Body { steps, .. } => steps
            .iter()
            .any(|s| action_uses_path_simplification(&s.action)),
        program::Action::Boolean { operand, .. } => action_uses_path_simplification(operand),
        _ => false,
    }
}
pub(crate) fn program_uses_path_simplification(program: &program::Program) -> bool {
    program
        .steps
        .iter()
        .any(|s| action_uses_path_simplification(&s.action))
}
pub(crate) fn command_uses_path_simplification(command: &Command) -> bool {
    match command {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_path_simplification(program)
        }
        _ => false,
    }
}

fn content_uses_station_index_sweep_uv(content: &Content) -> bool {
    content
        .program
        .as_ref()
        .is_some_and(|p| program_uses_station_index_sweep_uv(&p.definition))
}
pub(crate) fn document_uses_station_index_sweep_uv(document: &Document) -> bool {
    uses_content_or_commands(
        &document.state,
        content_uses_station_index_sweep_uv,
        command_uses_station_index_sweep_uv,
    )
}
fn action_uses_station_index_sweep_uv(action: &program::Action) -> bool {
    use mesh_model::multi_sweep::SideVPolicy::StationIndex;
    match action {
        program::Action::MultiSweep { params } => params.side_v_policy == StationIndex,
        program::Action::SweepResources { side_v_policy, .. } => *side_v_policy == StationIndex,
        program::Action::Body { steps, .. } => steps
            .iter()
            .any(|step| action_uses_station_index_sweep_uv(&step.action)),
        program::Action::Boolean { operand, .. } => action_uses_station_index_sweep_uv(operand),
        _ => false,
    }
}
pub(crate) fn program_uses_station_index_sweep_uv(program: &program::Program) -> bool {
    program
        .steps
        .iter()
        .any(|step| action_uses_station_index_sweep_uv(&step.action))
}
pub(crate) fn command_uses_station_index_sweep_uv(command: &Command) -> bool {
    match command {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_station_index_sweep_uv(program)
        }
        Command::Operation {
            operation: Operation::MultiSweep { params },
            ..
        } => params.side_v_policy == mesh_model::multi_sweep::SideVPolicy::StationIndex,
        _ => false,
    }
}

fn content_uses_logical_face_normals(content: &Content) -> bool {
    content
        .program
        .as_ref()
        .is_some_and(|p| program_uses_logical_face_normals(&p.definition))
}
pub(crate) fn document_uses_logical_face_normals(document: &Document) -> bool {
    uses_content_or_commands(
        &document.state,
        content_uses_logical_face_normals,
        command_uses_logical_face_normals,
    )
}
fn logical_face(policy: mesh_model::conform::NormalPolicy) -> bool {
    policy == mesh_model::conform::NormalPolicy::LogicalFace
}
fn action_uses_logical_face_normals(action: &program::Action) -> bool {
    match action {
        program::Action::Edit { operation, .. } => match operation {
            program::Edit::ConformSurface { normal_policy, .. } => logical_face(*normal_policy),
            program::Edit::SurfaceAttach { params, .. } => logical_face(params.normal_policy),
            program::Edit::FittedPanel { params, .. } => logical_face(params.normal_policy),
            _ => false,
        },
        program::Action::Body { steps, .. } => steps
            .iter()
            .any(|step| action_uses_logical_face_normals(&step.action)),
        program::Action::Boolean { operand, .. } => action_uses_logical_face_normals(operand),
        _ => false,
    }
}
pub(crate) fn program_uses_logical_face_normals(program: &program::Program) -> bool {
    program
        .steps
        .iter()
        .any(|step| action_uses_logical_face_normals(&step.action))
}
fn selection_uses_logical_face_normals(operation: &SelectionOperation) -> bool {
    match operation {
        SelectionOperation::ConformSurface { normal_policy, .. } => logical_face(*normal_policy),
        SelectionOperation::SurfaceAttach { params, .. } => logical_face(params.normal_policy),
        SelectionOperation::FittedPanel { params, .. } => logical_face(params.normal_policy),
        _ => false,
    }
}
fn operation_uses_logical_face_normals(operation: &Operation) -> bool {
    match operation {
        Operation::ConformSurface { normal_policy, .. } => logical_face(*normal_policy),
        Operation::SurfaceAttach { params, .. } => logical_face(params.normal_policy),
        Operation::FittedPanel { params, .. } => logical_face(params.normal_policy),
        _ => false,
    }
}
pub(crate) fn command_uses_logical_face_normals(command: &Command) -> bool {
    match command {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_logical_face_normals(program)
        }
        Command::Operation { operation, .. } => operation_uses_logical_face_normals(operation),
        Command::ApplyToSelection { operation, .. } | Command::ApplyToTarget { operation, .. } => {
            selection_uses_logical_face_normals(operation)
        }
        _ => false,
    }
}

fn action_uses_catenary(action: &program::Action) -> bool {
    match action {
        program::Action::DefineCatenary { .. } => true,
        program::Action::Body { steps, .. } => {
            steps.iter().any(|step| action_uses_catenary(&step.action))
        }
        program::Action::Boolean { operand, .. } => action_uses_catenary(operand),
        _ => false,
    }
}
fn program_uses_catenary(program: &program::Program) -> bool {
    program
        .steps
        .iter()
        .any(|step| action_uses_catenary(&step.action))
}
fn command_uses_catenary(command: &Command) -> bool {
    match command {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_catenary(program)
        }
        _ => false,
    }
}

fn action_uses_analytic_arc_frames(action: &program::Action) -> bool {
    match action {
        program::Action::SweepPathResources {
            endpoint_frames, ..
        } => endpoint_frames.is_some(),
        program::Action::Body { steps, .. } => steps
            .iter()
            .any(|step| action_uses_analytic_arc_frames(&step.action)),
        program::Action::Boolean { operand, .. } => action_uses_analytic_arc_frames(operand),
        _ => false,
    }
}
fn program_uses_analytic_arc_frames(program: &program::Program) -> bool {
    program
        .steps
        .iter()
        .any(|step| action_uses_analytic_arc_frames(&step.action))
}
fn command_uses_analytic_arc_frames(command: &Command) -> bool {
    match command {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_analytic_arc_frames(program)
        }
        _ => false,
    }
}

fn action_uses_sweep_tangents(action: &program::Action) -> bool {
    match action {
        program::Action::SweepPathResources {
            start_tangent,
            end_tangent,
            ..
        }
        | program::Action::Edit {
            operation:
                program::Edit::Sweep {
                    start_tangent,
                    end_tangent,
                    ..
                },
            ..
        } => start_tangent.is_some() || end_tangent.is_some(),
        program::Action::Body { steps, .. } => steps
            .iter()
            .any(|step| action_uses_sweep_tangents(&step.action)),
        program::Action::Boolean { operand, .. } => action_uses_sweep_tangents(operand),
        _ => false,
    }
}
fn program_uses_sweep_tangents(program: &program::Program) -> bool {
    program
        .steps
        .iter()
        .any(|step| action_uses_sweep_tangents(&step.action))
}
fn command_uses_sweep_tangents(command: &Command) -> bool {
    match command {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_sweep_tangents(program)
        }
        Command::Operation {
            operation:
                Operation::Sweep {
                    start_tangent,
                    end_tangent,
                    ..
                }
                | Operation::OpenPathSweep {
                    start_tangent,
                    end_tangent,
                    ..
                },
            ..
        } => start_tangent.is_some() || end_tangent.is_some(),
        Command::ApplyToSelection { operation, .. } | Command::ApplyToTarget { operation, .. } => {
            match operation {
                SelectionOperation::Sweep {
                    start_tangent,
                    end_tangent,
                    ..
                } => start_tangent.is_some() || end_tangent.is_some(),
                _ => false,
            }
        }
        _ => false,
    }
}

fn program_uses_rounded_box(program: &program::Program) -> bool {
    fn uses(action: &program::Action) -> bool {
        match action {
            program::Action::GameSurface {
                surface: crate::program_game::Surface::RoundedBox { .. },
                ..
            } => true,
            program::Action::Body { steps, .. } => steps.iter().any(|step| uses(&step.action)),
            program::Action::Boolean { operand, .. } => uses(operand),
            _ => false,
        }
    }
    program.steps.iter().any(|step| uses(&step.action))
}

fn command_uses_rounded_box(command: &Command) -> bool {
    match command {
        Command::Operation {
            operation:
                Operation::Game(mesh_model::game::GameOperation::Create {
                    surface: mesh_model::game::Surface::RoundedBox { .. },
                    ..
                }),
            ..
        } => true,
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_rounded_box(program)
        }
        _ => false,
    }
}

fn program_uses_quad_sphere(program: &program::Program) -> bool {
    fn uses(action: &program::Action) -> bool {
        match action {
            program::Action::GameSurface {
                surface: crate::program_game::Surface::QuadSphere { .. },
                ..
            } => true,
            program::Action::Body { steps, .. } => steps.iter().any(|step| uses(&step.action)),
            program::Action::Boolean { operand, .. } => uses(operand),
            _ => false,
        }
    }
    program.steps.iter().any(|step| uses(&step.action))
}

fn command_uses_quad_sphere(command: &Command) -> bool {
    match command {
        Command::Operation {
            operation:
                Operation::Game(mesh_model::game::GameOperation::Create {
                    surface: mesh_model::game::Surface::QuadSphere { .. },
                    ..
                }),
            ..
        } => true,
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_quad_sphere(program)
        }
        _ => false,
    }
}

fn program_uses_spherical_cap(program: &program::Program) -> bool {
    fn uses(action: &program::Action) -> bool {
        match action {
            program::Action::GameSurface {
                surface: crate::program_game::Surface::SphericalCap { .. },
                ..
            } => true,
            program::Action::Body { steps, .. } => steps.iter().any(|step| uses(&step.action)),
            program::Action::Boolean { operand, .. } => uses(operand),
            _ => false,
        }
    }
    program.steps.iter().any(|step| uses(&step.action))
}

fn command_uses_spherical_cap(command: &Command) -> bool {
    match command {
        Command::Operation {
            operation:
                Operation::Game(mesh_model::game::GameOperation::Create {
                    surface: mesh_model::game::Surface::SphericalCap { .. },
                    ..
                }),
            ..
        } => true,
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_spherical_cap(program)
        }
        _ => false,
    }
}

fn action_uses_separable_height_grids(action: &program::Action) -> bool {
    match action {
        program::Action::SeparableHeightGrid { .. } => true,
        program::Action::Body { steps, .. } => steps
            .iter()
            .any(|s| action_uses_separable_height_grids(&s.action)),
        program::Action::Boolean { operand, .. } => action_uses_separable_height_grids(operand),
        _ => false,
    }
}
fn program_uses_separable_height_grids(program: &program::Program) -> bool {
    program
        .steps
        .iter()
        .any(|s| action_uses_separable_height_grids(&s.action))
}
fn content_uses_separable_height_grids(content: &Content) -> bool {
    content
        .program
        .as_ref()
        .is_some_and(|p| program_uses_separable_height_grids(&p.definition))
}
fn command_uses_separable_height_grids(command: &Command) -> bool {
    match command {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_separable_height_grids(program)
        }
        _ => false,
    }
}

fn action_uses_plane_capped_profiles(action: &program::Action) -> bool {
    match action {
        program::Action::PlaneCappedProfile { .. } => true,
        program::Action::Body { steps, .. } => steps
            .iter()
            .any(|s| action_uses_plane_capped_profiles(&s.action)),
        program::Action::Boolean { operand, .. } => action_uses_plane_capped_profiles(operand),
        _ => false,
    }
}
fn program_uses_plane_capped_profiles(program: &program::Program) -> bool {
    program
        .steps
        .iter()
        .any(|s| action_uses_plane_capped_profiles(&s.action))
}
fn content_uses_plane_capped_profiles(content: &Content) -> bool {
    content
        .program
        .as_ref()
        .is_some_and(|p| program_uses_plane_capped_profiles(&p.definition))
}
fn command_uses_plane_capped_profiles(command: &Command) -> bool {
    match command {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_plane_capped_profiles(program)
        }
        _ => false,
    }
}

fn action_uses_quality_plane_capped_profiles(action: &program::Action) -> bool {
    match action {
        program::Action::PlaneCappedProfile { params } => !params.cap_triangulation.is_legacy(),
        program::Action::Body { steps, .. } => steps
            .iter()
            .any(|s| action_uses_quality_plane_capped_profiles(&s.action)),
        program::Action::Boolean { operand, .. } => {
            action_uses_quality_plane_capped_profiles(operand)
        }
        _ => false,
    }
}
fn program_uses_quality_plane_capped_profiles(program: &program::Program) -> bool {
    program
        .steps
        .iter()
        .any(|s| action_uses_quality_plane_capped_profiles(&s.action))
}
fn content_uses_quality_plane_capped_profiles(content: &Content) -> bool {
    content
        .program
        .as_ref()
        .is_some_and(|p| program_uses_quality_plane_capped_profiles(&p.definition))
}
fn command_uses_quality_plane_capped_profiles(command: &Command) -> bool {
    match command {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_quality_plane_capped_profiles(program)
        }
        _ => false,
    }
}

fn action_uses_indexed_surfaces(action: &program::Action) -> bool {
    match action {
        program::Action::IndexedSurface { .. } => true,
        program::Action::Body { steps, .. } => steps
            .iter()
            .any(|s| action_uses_indexed_surfaces(&s.action)),
        program::Action::Boolean { operand, .. } => action_uses_indexed_surfaces(operand),
        _ => false,
    }
}
fn program_uses_indexed_surfaces(program: &program::Program) -> bool {
    program
        .steps
        .iter()
        .any(|s| action_uses_indexed_surfaces(&s.action))
}
fn content_uses_indexed_surfaces(content: &Content) -> bool {
    content
        .program
        .as_ref()
        .is_some_and(|p| program_uses_indexed_surfaces(&p.definition))
}
fn command_uses_indexed_surfaces(command: &Command) -> bool {
    match command {
        Command::Operation {
            operation: Operation::IndexedSurface { .. },
            ..
        } => true,
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_indexed_surfaces(program)
        }
        _ => false,
    }
}

fn action_uses_sampled_surfaces(action: &program::Action) -> bool {
    match action {
        program::Action::SampledSurface { .. } => true,
        program::Action::Body { steps, .. } => steps
            .iter()
            .any(|s| action_uses_sampled_surfaces(&s.action)),
        program::Action::Boolean { operand, .. } => action_uses_sampled_surfaces(operand),
        _ => false,
    }
}
fn program_uses_sampled_surfaces(program: &program::Program) -> bool {
    program
        .steps
        .iter()
        .any(|s| action_uses_sampled_surfaces(&s.action))
}
fn content_uses_sampled_surfaces(content: &Content) -> bool {
    content
        .program
        .as_ref()
        .is_some_and(|p| program_uses_sampled_surfaces(&p.definition))
}
fn command_uses_sampled_surfaces(command: &Command) -> bool {
    match command {
        Command::Operation {
            operation: Operation::SampledSurface { .. },
            ..
        } => true,
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_sampled_surfaces(program)
        }
        _ => false,
    }
}

fn command_uses_vertex_positions(command: &Command) -> bool {
    matches!(
        command,
        Command::Operation {
            operation: Operation::SetVertexPositions { .. },
            ..
        }
    )
}

fn uses_remesh_quality_value(value: &serde_json::Value) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                (matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some("remesh_triangles" | "remesh_density")
                ) && object
                    .get("params")
                    .or_else(|| object.get("parameters").and_then(|p| p.get("params")))
                    .and_then(|p| p.get("quality"))
                    .is_some_and(|q| !q.is_null()))
                    || object.values().any(visit)
            }
            serde_json::Value::Array(array) => array.iter().any(visit),
            _ => false,
        }
    }
    visit(value)
}

fn uses_dimensional_normal_charts_value(value: &serde_json::Value) -> bool {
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
    visit(value)
}

fn uses_curved_dimensional_sections_value(value: &serde_json::Value) -> bool {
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
    visit(value)
}

fn command_uses_face_attributes_goal(command: &Command) -> bool {
    matches!(command, Command::CheckGoals { goals }
        if goals.iter().any(|goal| matches!(goal, crate::guards::Goal::PreserveFaceAttributes { .. })))
}

fn command_uses_face_boundary_goal(command: &Command) -> bool {
    matches!(command, Command::CheckGoals { goals }
        if goals.iter().any(|goal| matches!(goal, crate::guards::Goal::PreserveFaceBoundary { .. })))
}

fn uses_goals_value(value: &serde_json::Value) -> bool {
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
    visit(value)
}

pub(super) fn capabilities() -> Vec<String> {
    BASE_CAPABILITIES
        .iter()
        .copied()
        .chain(CAPABILITY_UPGRADES.iter().map(|upgrade| upgrade.name))
        .map(str::to_owned)
        .collect()
}

struct LedgerPredicate {
    capability: &'static str,
    predicate: fn(&serde_json::Value) -> bool,
    found: bool,
}
/// Index only the missing suffix. A single canonical row is shared by the
/// exact-kind and contextual checks; no JSON is retained between rows.
struct LedgerUsage {
    kinds: Vec<&'static str>,
    found: Vec<bool>,
    predicates: Vec<LedgerPredicate>,
}
impl LedgerUsage {
    fn requested(upgrades: &[CapabilityUpgrade]) -> Self {
        let mut kinds = vec![];
        let mut predicates = vec![];
        for upgrade in upgrades {
            match &upgrade.in_use {
                CapabilityUse::LedgerKinds { kinds: markers, .. } => {
                    kinds.extend_from_slice(markers)
                }
                CapabilityUse::LedgerValue { predicate, .. } => predicates.push(LedgerPredicate {
                    capability: upgrade.name,
                    predicate: *predicate,
                    found: false,
                }),
                CapabilityUse::Check(_) => {}
            }
        }
        kinds.sort_unstable();
        kinds.dedup();
        Self {
            found: vec![false; kinds.len()],
            kinds,
            predicates,
        }
    }
    fn visit(&mut self, value: &serde_json::Value) {
        match value {
            serde_json::Value::Object(object) => {
                if let Some(kind) = object.get("kind").and_then(serde_json::Value::as_str)
                    && let Ok(index) = self.kinds.binary_search(&kind)
                {
                    self.found[index] = true;
                }
                for value in object.values() {
                    self.visit(value);
                }
            }
            serde_json::Value::Array(array) => {
                for value in array {
                    self.visit(value);
                }
            }
            _ => {}
        }
    }
    fn row<T: Serialize>(&mut self, data: &T) {
        // All historical checks see the same complete typed row, including its
        // nested parameters, optional fields, receipts and private definitions.
        let value = serde_json::to_value(data).expect("typed capability ledger serializes");
        self.visit(&value);
        for check in &mut self.predicates {
            if !check.found {
                check.found = (check.predicate)(&value);
            }
        }
    }
    fn collect(state: &Checkpoint, upgrades: &[CapabilityUpgrade]) -> Self {
        let mut result = Self::requested(upgrades);
        result.row(&state.content);
        for entry in &state.history {
            result.row(entry);
        }
        for request in state.requests.values() {
            result.row(request);
        }
        result
    }
    fn any(&self, kinds: &[&str]) -> bool {
        kinds
            .iter()
            .any(|kind| self.kinds.binary_search(kind).is_ok_and(|i| self.found[i]))
    }
}

pub(super) fn migrate_capabilities(state: &mut Checkpoint) -> Result<()> {
    let current = capabilities();
    let prefix_len = state.capabilities.len();
    // Only released, ordered prefixes may migrate. Preserve unsupported lists so
    // the normal document validation produces its established diagnostic.
    if prefix_len < BASE_CAPABILITIES.len() || !current.starts_with(&state.capabilities) {
        return Ok(());
    }
    let missing = &CAPABILITY_UPGRADES[prefix_len - BASE_CAPABILITIES.len()..];
    let mut ledger = None;
    for upgrade in missing {
        let used = match &upgrade.in_use {
            CapabilityUse::Check(check) => check(state),
            CapabilityUse::LedgerValue { .. } => ledger
                .get_or_insert_with(|| LedgerUsage::collect(state, missing))
                .predicates
                .iter()
                .any(|check| check.capability == upgrade.name && check.found),
            CapabilityUse::LedgerKinds { kinds, .. } => ledger
                .get_or_insert_with(|| LedgerUsage::collect(state, missing))
                .any(kinds),
        };
        if used {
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

fn uses_finishing_attributes_value(value: &serde_json::Value) -> bool {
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
    visit(value)
}

fn uses_shell_finishing_value(value: &serde_json::Value) -> bool {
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
    visit(value)
}

fn uses_game_value(value: &serde_json::Value) -> bool {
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
    visit(value)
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
/// Drawing descriptors that ordinary documents can retain as independent data.
pub const DIMENSION_TARGET_KINDS: &[&str] = &[
    "indexed_cage",
    "simple_prism",
    "rectangular_profile",
    "box_union",
    "faceted_sections",
    "separable_height_grid",
    "plane_capped_profile",
    "rectangular_sections",
    "box_difference",
];
pub const MAX_DIMENSION_TARGET_BYTES: usize = 65_536;
pub const MAX_DIMENSION_TARGET_DEPTH: usize = 32;
pub const MAX_DIMENSION_TARGET_NODES: usize = 4_096;

pub(super) fn validate_dimension_target(target: &DimensionTarget, revision: u64) -> Result<()> {
    let invalid = |message: &str| DocumentError::Invalid(format!("dimension target {message}"));
    if target.revision > revision {
        return Err(invalid("revision exceeds current document revision"));
    }
    let kind = target
        .target
        .get("kind")
        .and_then(serde_json::Value::as_str);
    if !kind.is_some_and(|kind| DIMENSION_TARGET_KINDS.contains(&kind)) {
        return Err(invalid(&format!(
            "kind must be one of {}",
            DIMENSION_TARGET_KINDS.join(", ")
        )));
    }
    // Bound recursive traversal before serialization; no allocation scales with
    // untrusted object/array width. Count the root and all contained JSON values.
    // The root object has depth zero.
    fn visit(value: &serde_json::Value, depth: usize, nodes: &mut usize) -> bool {
        *nodes += 1;
        if *nodes > MAX_DIMENSION_TARGET_NODES || depth > MAX_DIMENSION_TARGET_DEPTH {
            return false;
        }
        match value {
            serde_json::Value::Array(values) => values.iter().all(|v| visit(v, depth + 1, nodes)),
            serde_json::Value::Object(values) => {
                values.values().all(|v| visit(v, depth + 1, nodes))
            }
            _ => true,
        }
    }
    let mut nodes = 1usize;
    if !target.target.values().all(|v| visit(v, 1, &mut nodes)) {
        return Err(invalid("exceeds depth/node bounds"));
    }
    if serde_json::to_vec(&target.target)?.len() > MAX_DIMENSION_TARGET_BYTES {
        return Err(invalid("exceeds 64 KiB serialized payload bound"));
    }
    Ok(())
}

impl Document {
    /// Serialize a current-state copy, retaining every consumed request ID as a rejection barrier.
    pub fn to_current_json(&self) -> Result<String> {
        mesh_model::spatial::with_intersection_audit_reuse(|| {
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
                dimension_target: self.state.dimension_target.clone(),
            };
            Self {
                identity: self.identity,
                query_index: Default::default(),
                state,
            }
            .to_json()
        })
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
        self.checkpoint_json(false)
    }
    /// Serialize the complete checkpoint without JSON indentation. Schema,
    /// checksum, history, receipts and the encoded 64 MiB bound are unchanged.
    pub fn to_compact_json(&self) -> Result<String> {
        self.checkpoint_json(true)
    }
    fn checkpoint_value(&self) -> Result<serde_json::Value> {
        mesh_model::spatial::with_intersection_audit_reuse(|| self.check())?;
        Ok(
            serde_json::json!({"schema":SCHEMA,"checksum":checksum(&self.state)?,"payload":&self.state}),
        )
    }
    /// Embedded checkpoints historically pass through the ordinary pretty encoder.
    /// Keep its validation and exact encoded-size guard without allocating a String.
    pub(crate) fn embedded_checkpoint_value(&self) -> Result<serde_json::Value> {
        let envelope = self.checkpoint_value()?;
        check_encoded_size(&envelope, MAX_FILE_BYTES, true)?;
        Ok(envelope)
    }
    fn checkpoint_json(&self, compact: bool) -> Result<String> {
        let envelope = self.checkpoint_value()?;
        let text = if compact {
            serde_json::to_string(&envelope)?
        } else {
            serde_json::to_string_pretty(&envelope)?
        };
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
        Self::from_envelope(envelope)
    }
    /// Decode an embedded checkpoint `Value` directly without round-tripping
    /// through an intermediate JSON string, while enforcing the compact 64 MiB bound.
    pub(crate) fn from_json_value(value: serde_json::Value) -> Result<Self> {
        check_encoded_size(&value, MAX_FILE_BYTES, false)?;
        let envelope: FileEnvelope = serde_json::from_value(value)?;
        Self::from_envelope(envelope)
    }
    fn from_envelope(envelope: FileEnvelope) -> Result<Self> {
        if envelope.schema != SCHEMA || envelope.checksum != checksum(&envelope.payload)? {
            return Err(DocumentError::Invalid(
                "checkpoint integrity/schema mismatch".into(),
            ));
        }
        let mut state = envelope.payload;
        migrate_capabilities(&mut state)?;
        let doc = Self {
            identity: NEXT_DOCUMENT.fetch_add(1, Ordering::Relaxed),
            query_index: Default::default(),
            state,
        };
        mesh_model::spatial::with_intersection_audit_reuse(|| doc.check())?;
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
    /// Atomically save the complete history/receipt checkpoint as compact JSON.
    /// Uses the same native envelope and validation as `save`.
    pub fn save_compact(&self, path: impl AsRef<Path>) -> Result<()> {
        let text = self.to_compact_json()?;
        write_checkpoint(&text, path.as_ref())
    }
    /// Save complete history with revision-stamped delivery data. This does not
    /// modify live metadata, geometry, history, requests or revision.
    pub fn save_with_dimension_target(
        &self,
        path: impl AsRef<Path>,
        expected_revision: u64,
        target: serde_json::Map<String, serde_json::Value>,
    ) -> Result<()> {
        if expected_revision != self.revision() {
            return Err(DocumentError::Stale);
        }
        mesh_model::spatial::with_intersection_audit_reuse(|| {
            self.check()?;
            let target = DimensionTarget {
                revision: expected_revision,
                target,
            };
            validate_dimension_target(&target, self.revision())?;
            let mut state = self.state.clone();
            state.dimension_target = Some(target);
            Self {
                identity: self.identity,
                query_index: Default::default(),
                state,
            }
            .save_compact(path)
        })
    }
}

#[cfg(test)]
fn check_pretty_size(value: &serde_json::Value, limit: u64) -> Result<()> {
    check_encoded_size(value, limit, true)
}

fn check_encoded_size(value: &serde_json::Value, limit: u64, pretty: bool) -> Result<()> {
    struct Counter {
        remaining: u64,
        exceeded: bool,
    }
    impl std::io::Write for Counter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            if bytes.len() as u64 > self.remaining {
                self.exceeded = true;
                return Err(std::io::Error::other("checkpoint size bound"));
            }
            self.remaining -= bytes.len() as u64;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut counter = Counter {
        remaining: limit,
        exceeded: false,
    };
    let result = if pretty {
        serde_json::to_writer_pretty(&mut counter, value)
    } else {
        serde_json::to_writer(&mut counter, value)
    };
    if counter.exceeded {
        return Err(DocumentError::Invalid(
            "checkpoint exceeds 64 MiB bound".into(),
        ));
    }
    result?;
    Ok(())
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
        drop(f);
        std::fs::rename(&temp, path)?;
        #[cfg(not(windows))]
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

fn uses_integrated_pockets_value(value: &serde_json::Value) -> bool {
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
    visit(value)
}

fn uses_closed_features_value(value: &serde_json::Value) -> bool {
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
    visit(value)
}

fn uses_semantic_targets_value(value: &serde_json::Value) -> bool {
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
    visit(value)
}

fn uses_connected_surfaces_value(value: &serde_json::Value) -> bool {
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
    visit(value)
}

fn model_profile_uses_superellipse(profile: &mesh_model::Profile) -> bool {
    matches!(profile.outer, mesh_model::ProfileShape::Superellipse { .. })
        || profile
            .holes
            .iter()
            .any(|h| matches!(h.shape, mesh_model::ProfileShape::Superellipse { .. }))
}
fn authored_profile_uses_superellipse(
    outer: &program::ProfileShape,
    holes: &[program::ProfileHole],
) -> bool {
    matches!(outer, program::ProfileShape::Superellipse { .. })
        || holes
            .iter()
            .any(|h| matches!(h.shape, program::ProfileShape::Superellipse { .. }))
}
fn action_uses_superellipse(action: &program::Action) -> bool {
    use program::{Action, Edit, ProfileShape};
    match action {
        Action::Profile { outer, holes }
        | Action::AppendProfile { outer, holes }
        | Action::DefineProfile { outer, holes } => {
            authored_profile_uses_superellipse(outer, holes)
        }
        Action::Loft { sections, .. } => sections
            .iter()
            .any(|s| authored_profile_uses_superellipse(&s.outer, &s.holes)),
        Action::Edit { operation, .. } => match operation {
            Edit::RaisedProfile { params } => {
                matches!(params.profile, ProfileShape::Superellipse { .. })
            }
            Edit::ProfilePocket { params } => {
                matches!(params.profile, ProfileShape::Superellipse { .. })
            }
            Edit::IntegratedPanelSeat { params } => {
                matches!(params.profile, ProfileShape::Superellipse { .. })
            }
            _ => false,
        },
        Action::Body { steps, .. } => steps.iter().any(|s| action_uses_superellipse(&s.action)),
        Action::Boolean { operand, .. } => action_uses_superellipse(operand),
        _ => false,
    }
}
fn program_uses_superellipse(p: &program::Program) -> bool {
    p.steps.iter().any(|s| action_uses_superellipse(&s.action))
}
fn command_uses_superellipse(command: &Command) -> bool {
    match command {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_superellipse(program)
        }
        Command::Operation { operation, .. } => match operation {
            Operation::Primitive(mesh_model::Primitive::Profile { profile })
            | Operation::AppendProfile { profile }
            | Operation::OpenPathSweep { profile, .. }
            | Operation::ClosedCurveSweep { profile, .. } => {
                model_profile_uses_superellipse(profile)
            }
            Operation::Loft { sections, .. } => sections
                .iter()
                .any(|s| model_profile_uses_superellipse(&s.profile)),
            Operation::RaisedProfile { params, .. } => matches!(
                params.profile,
                mesh_model::ProfileShape::Superellipse { .. }
            ),
            Operation::ProfilePocket { params, .. } => matches!(
                params.profile,
                mesh_model::ProfileShape::Superellipse { .. }
            ),
            Operation::IntegratedPanelSeat { params, .. } => matches!(
                params.profile,
                mesh_model::ProfileShape::Superellipse { .. }
            ),
            _ => false,
        },
        Command::ApplyToSelection { operation, .. } | Command::ApplyToTarget { operation, .. } => {
            match operation {
                SelectionOperation::RaisedProfile { params } => matches!(
                    params.profile,
                    mesh_model::ProfileShape::Superellipse { .. }
                ),
                SelectionOperation::ProfilePocket { params } => matches!(
                    params.profile,
                    mesh_model::ProfileShape::Superellipse { .. }
                ),
                SelectionOperation::IntegratedPanelSeat { params } => matches!(
                    params.profile,
                    mesh_model::ProfileShape::Superellipse { .. }
                ),
                _ => false,
            }
        }
        _ => false,
    }
}

fn program_uses_helix(p: &program::Program) -> bool {
    fn action_uses(action: &program::Action) -> bool {
        match action {
            program::Action::DefineHelix { .. } => true,
            program::Action::Body { steps, .. } => steps.iter().any(|s| action_uses(&s.action)),
            program::Action::Boolean { operand, .. } => action_uses(operand),
            _ => false,
        }
    }
    p.steps.iter().any(|s| action_uses(&s.action))
}
fn command_uses_helix(command: &Command) -> bool {
    match command {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_helix(program)
        }
        _ => false,
    }
}

fn program_uses_arc(p: &program::Program) -> bool {
    fn action_uses(action: &program::Action) -> bool {
        match action {
            program::Action::DefineArc { .. } => true,
            program::Action::Body { steps, .. } => steps.iter().any(|s| action_uses(&s.action)),
            program::Action::Boolean { operand, .. } => action_uses(operand),
            _ => false,
        }
    }
    p.steps.iter().any(|s| action_uses(&s.action))
}
fn command_uses_arc(command: &Command) -> bool {
    match command {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_arc(program)
        }
        _ => false,
    }
}

fn content_uses_station_tangents(content: &Content) -> bool {
    content
        .program
        .as_ref()
        .is_some_and(|p| program_uses_station_tangents(&p.definition))
}

fn content_uses_arc_station_frames(content: &Content) -> bool {
    content
        .program
        .as_ref()
        .is_some_and(|p| program_uses_arc_station_frames(&p.definition))
}
pub(crate) fn document_uses_arc_station_frames(document: &Document) -> bool {
    uses_content_or_commands(
        &document.state,
        content_uses_arc_station_frames,
        command_uses_arc_station_frames,
    )
}
fn action_uses_arc_station_frames(action: &program::Action) -> bool {
    match action {
        program::Action::SweepPathResources { station_frames, .. } => matches!(
            station_frames,
            Some(crate::program_paths::StationFrames::AnalyticArc)
        ),
        program::Action::Body { steps, .. } => steps
            .iter()
            .any(|s| action_uses_arc_station_frames(&s.action)),
        program::Action::Boolean { operand, .. } => action_uses_arc_station_frames(operand),
        _ => false,
    }
}
pub(crate) fn program_uses_arc_station_frames(program: &program::Program) -> bool {
    program
        .steps
        .iter()
        .any(|s| action_uses_arc_station_frames(&s.action))
}
pub(crate) fn command_uses_arc_station_frames(command: &Command) -> bool {
    match command {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_arc_station_frames(program)
        }
        _ => false,
    }
}
pub(crate) fn document_uses_station_tangents(document: &Document) -> bool {
    uses_content_or_commands(
        &document.state,
        content_uses_station_tangents,
        command_uses_station_tangents,
    )
}
fn action_uses_station_tangents(action: &program::Action) -> bool {
    match action {
        program::Action::SweepPathResources { station_frames, .. } => station_frames.is_some(),
        program::Action::Body { steps, .. } => steps
            .iter()
            .any(|s| action_uses_station_tangents(&s.action)),
        program::Action::Boolean { operand, .. } => action_uses_station_tangents(operand),
        _ => false,
    }
}
pub(crate) fn program_uses_station_tangents(program: &program::Program) -> bool {
    program
        .steps
        .iter()
        .any(|s| action_uses_station_tangents(&s.action))
}
pub(crate) fn command_uses_station_tangents(command: &Command) -> bool {
    match command {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_station_tangents(program)
        }
        Command::Operation {
            operation:
                Operation::Sweep {
                    station_tangents, ..
                }
                | Operation::OpenPathSweep {
                    station_tangents, ..
                },
            ..
        } => station_tangents.is_some(),
        _ => false,
    }
}

fn content_uses_attributed_boolean_solid(content: &Content) -> bool {
    content
        .program
        .as_ref()
        .is_some_and(|p| program_uses_attributed_boolean_solid(&p.definition))
}
pub(crate) fn document_uses_attributed_boolean_solid(document: &Document) -> bool {
    uses_content_or_commands(
        &document.state,
        content_uses_attributed_boolean_solid,
        command_uses_attributed_boolean_solid,
    )
}
fn action_uses_attributed_boolean_solid(action: &program::Action) -> bool {
    match action {
        program::Action::AttributedBooleanBody { .. } => true,
        program::Action::Body { steps, .. } => steps
            .iter()
            .any(|s| action_uses_attributed_boolean_solid(&s.action)),
        program::Action::Boolean { operand, .. } => action_uses_attributed_boolean_solid(operand),
        _ => false,
    }
}
pub(crate) fn program_uses_attributed_boolean_solid(program: &program::Program) -> bool {
    program
        .steps
        .iter()
        .any(|s| action_uses_attributed_boolean_solid(&s.action))
}
pub(crate) fn command_uses_attributed_boolean_solid(command: &Command) -> bool {
    match command {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_attributed_boolean_solid(program)
        }
        Command::Operation {
            operation: Operation::AttributedBooleanSolid { .. },
            ..
        } => true,
        _ => false,
    }
}

fn content_uses_copy_face_region(content: &Content) -> bool {
    content
        .program
        .as_ref()
        .is_some_and(|p| program_uses_copy_face_region(&p.definition))
}
pub(crate) fn document_uses_copy_face_region(document: &Document) -> bool {
    uses_content_or_commands(
        &document.state,
        content_uses_copy_face_region,
        command_uses_copy_face_region,
    )
}
fn action_uses_copy_face_region(action: &program::Action) -> bool {
    match action {
        program::Action::Edit {
            operation: program::Edit::CopyFaceRegion { .. },
            ..
        } => true,
        program::Action::Body { steps, .. } => steps
            .iter()
            .any(|s| action_uses_copy_face_region(&s.action)),
        program::Action::Boolean { operand, .. } => action_uses_copy_face_region(operand),
        _ => false,
    }
}
pub(crate) fn program_uses_copy_face_region(program: &program::Program) -> bool {
    program
        .steps
        .iter()
        .any(|s| action_uses_copy_face_region(&s.action))
}
pub(crate) fn command_uses_copy_face_region(command: &Command) -> bool {
    match command {
        Command::DefineProgram { program } | Command::ReplaceProgram { program } => {
            program_uses_copy_face_region(program)
        }
        Command::Operation {
            operation: Operation::CopyFaceRegion { .. },
            ..
        } => true,
        Command::ApplyToSelection { operation, .. } | Command::ApplyToTarget { operation, .. } => {
            matches!(operation, SelectionOperation::CopyFaceRegion { .. })
        }
        _ => false,
    }
}

// These historical recursive helpers are test oracles, never production scans.
#[cfg(test)]
#[path = "native/kind_oracle.rs"]
mod kind_oracle;
#[cfg(test)]
use kind_oracle::*;
