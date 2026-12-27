//! Consolidated integration test harness for `mesh-gpu`.
//!
//! Compiling all integration test modules into a single test binary avoids linking
//! hundreds of duplicate executables and keeps `target/debug` small and fast.
#![forbid(unsafe_code)]

#[path = "angled_modeling.rs"]
mod angled_modeling;
#[path = "append_profile.rs"]
mod append_profile;
#[path = "authored_path_finishing.rs"]
mod authored_path_finishing;
#[path = "authored_surface_profiles.rs"]
mod authored_surface_profiles;
#[path = "bevel_network.rs"]
mod bevel_network;
#[path = "bevel_profile.rs"]
mod bevel_profile;
#[path = "blended_profile_networks.rs"]
mod blended_profile_networks;
#[path = "boolean.rs"]
mod boolean;
#[path = "branch_review.rs"]
mod branch_review;
#[path = "branches.rs"]
mod branches;
#[path = "building_shell.rs"]
mod building_shell;
#[path = "closed_path_features.rs"]
mod closed_path_features;
#[path = "composable_plants.rs"]
mod composable_plants;
#[path = "compute_kernels.rs"]
mod compute_kernels;
#[path = "compute_kernels_v2.rs"]
mod compute_kernels_v2;
#[path = "concave_offsets.rs"]
mod concave_offsets;
#[path = "connected_bevel.rs"]
mod connected_bevel;
#[path = "connected_curved_bevels.rs"]
mod connected_curved_bevels;
#[path = "connected_surfaces.rs"]
mod connected_surfaces;
#[path = "constructors.rs"]
mod constructors;
#[path = "controlled_curved_bevel.rs"]
mod controlled_curved_bevel;
#[path = "core_primitive_composition.rs"]
mod core_primitive_composition;
#[path = "curve_driven.rs"]
mod curve_driven;
#[path = "curved_hard_surface.rs"]
mod curved_hard_surface;
#[path = "curved_modeling.rs"]
mod curved_modeling;
#[path = "curved_profile_sections.rs"]
mod curved_profile_sections;
#[path = "directional_quad_shell.rs"]
mod directional_quad_shell;
#[path = "dissolve.rs"]
mod dissolve;
#[path = "edge_flange.rs"]
mod edge_flange;
#[path = "edge_path_sweep.rs"]
mod edge_path_sweep;
#[path = "edited_opening_rim.rs"]
mod edited_opening_rim;
#[path = "enclosure.rs"]
mod enclosure;
#[path = "extended_profile_networks.rs"]
mod extended_profile_networks;
#[path = "extrusion_primitives.rs"]
mod extrusion_primitives;
#[path = "face_conversion.rs"]
mod face_conversion;
#[path = "face_subdivide.rs"]
mod face_subdivide;
#[path = "feature_patterns.rs"]
mod feature_patterns;
#[path = "finishing_attributes.rs"]
mod finishing_attributes;
#[path = "flexible_quad_connections.rs"]
mod flexible_quad_connections;
#[path = "full_profile_junctions.rs"]
mod full_profile_junctions;
#[path = "game_assets.rs"]
mod game_assets;
#[path = "gpu_split.rs"]
mod gpu_split;
#[path = "individual_faces.rs"]
mod individual_faces;
#[path = "knife_path.rs"]
mod knife_path;
#[path = "layouts.rs"]
mod layouts;
#[path = "local_quad_detail.rs"]
mod local_quad_detail;
#[path = "loft.rs"]
mod loft;
#[path = "mechanical_modeling.rs"]
mod mechanical_modeling;
#[path = "mesh_edge_vertex.rs"]
mod mesh_edge_vertex;
#[path = "modeling.rs"]
mod modeling;
#[path = "modeling_primitives.rs"]
mod modeling_primitives;
#[path = "modular_game_assets.rs"]
mod modular_game_assets;
#[path = "opening_rim.rs"]
mod opening_rim;
#[path = "path_features.rs"]
mod path_features;
#[path = "path_shaping.rs"]
mod path_shaping;
#[path = "pbr_renderer.rs"]
mod pbr_renderer;
#[path = "planar_offsets.rs"]
mod planar_offsets;
#[path = "pocket_finishing.rs"]
mod pocket_finishing;
#[path = "precise_connections.rs"]
mod precise_connections;
#[path = "precise_constructors.rs"]
mod precise_constructors;
#[path = "precise_coordinates.rs"]
mod precise_coordinates;
#[path = "precise_cutting.rs"]
mod precise_cutting;
#[path = "precise_finishing.rs"]
mod precise_finishing;
#[path = "precise_orientation.rs"]
mod precise_orientation;
#[path = "precise_profile_solids.rs"]
mod precise_profile_solids;
#[path = "precise_reconstruction.rs"]
mod precise_reconstruction;
#[path = "precise_rounded_detailing.rs"]
mod precise_rounded_detailing;
#[path = "precise_shell.rs"]
mod precise_shell;
#[path = "precise_solid_detailing.rs"]
mod precise_solid_detailing;
#[path = "precise_subdivision.rs"]
mod precise_subdivision;
#[path = "prismatic_bevel.rs"]
mod prismatic_bevel;
#[path = "profile_extrude.rs"]
mod profile_extrude;
#[path = "profile_solids.rs"]
mod profile_solids;
#[path = "profile_transition_controls.rs"]
mod profile_transition_controls;
#[path = "quad_bevel_routes.rs"]
mod quad_bevel_routes;
#[path = "quad_detail_junctions.rs"]
mod quad_detail_junctions;
#[path = "quad_edit.rs"]
mod quad_edit;
#[path = "quad_profile_graph.rs"]
mod quad_profile_graph;
#[path = "quad_profile_network.rs"]
mod quad_profile_network;
#[path = "quad_shading.rs"]
mod quad_shading;
#[path = "quad_shape_control.rs"]
mod quad_shape_control;
#[path = "rail_guided_surfaces.rs"]
mod rail_guided_surfaces;
#[path = "raised_profile.rs"]
mod raised_profile;
#[path = "recipe_rounding.rs"]
mod recipe_rounding;
#[path = "repetition_subdivision.rs"]
mod repetition_subdivision;
#[path = "reusable_resources.rs"]
mod reusable_resources;
#[path = "reuse.rs"]
mod reuse;
#[path = "revolve.rs"]
mod revolve;
#[path = "rip.rs"]
mod rip;
#[path = "rounded_edge_modeling.rs"]
mod rounded_edge_modeling;
#[path = "sampled_surface.rs"]
mod sampled_surface;
#[path = "set_vertex_positions.rs"]
mod set_vertex_positions;
#[path = "shaped_opening_rim.rs"]
mod shaped_opening_rim;
#[path = "site_access.rs"]
mod site_access;
#[path = "site_modeling.rs"]
mod site_modeling;
#[path = "subdivision_constrained_form.rs"]
mod subdivision_constrained_form;
#[path = "subdivision_form_controls.rs"]
mod subdivision_form_controls;
#[path = "subdivision_surface_control.rs"]
mod subdivision_surface_control;
#[path = "surface_attach.rs"]
mod surface_attach;
#[path = "surface_profile_networks.rs"]
mod surface_profile_networks;
#[path = "surface_score.rs"]
mod surface_score;
#[path = "surface_topology_transitions.rs"]
mod surface_topology_transitions;
#[path = "sweep.rs"]
mod sweep;
#[path = "terrain_modeling.rs"]
mod terrain_modeling;
#[path = "vegetation.rs"]
mod vegetation;
#[path = "vertex_bevel.rs"]
mod vertex_bevel;
#[path = "vertex_slide.rs"]
mod vertex_slide;
#[path = "winner.rs"]
mod winner;
