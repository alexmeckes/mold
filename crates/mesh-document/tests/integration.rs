//! Consolidated integration test harness for `mesh-document`.
//!
//! Compiling all integration test modules into a single test binary avoids linking
//! hundreds of duplicate executables and keeps `target/debug` small and fast.
#![forbid(unsafe_code)]

#[path = "analytic_arc_sweep_frames.rs"]
mod analytic_arc_sweep_frames;
#[path = "analytic_clothoid_patterns.rs"]
mod analytic_clothoid_patterns;
#[path = "analytic_offset_translation.rs"]
mod analytic_offset_translation;
#[path = "anatomy_modeling.rs"]
mod anatomy_modeling;
#[path = "anatomy_programs.rs"]
mod anatomy_programs;
#[path = "angled_modeling.rs"]
mod angled_modeling;
#[path = "append_profile.rs"]
mod append_profile;
#[path = "arc_station_frames.rs"]
mod arc_station_frames;
#[path = "asset_patterns.rs"]
mod asset_patterns;
#[path = "asset_trial_discovery.rs"]
mod asset_trial_discovery;
#[path = "attributed_boolean_solid.rs"]
mod attributed_boolean_solid;
#[path = "boundary_shape_primitives.rs"]
mod boundary_shape_primitives;
#[path = "building_shell.rs"]
mod building_shell;
#[path = "cap_boundary_region.rs"]
mod cap_boundary_region;
#[path = "catenary_paths.rs"]
mod catenary_paths;
#[path = "character_modeling.rs"]
mod character_modeling;
#[path = "circular_arc_resources.rs"]
mod circular_arc_resources;
#[path = "closed_asset_patterns.rs"]
mod closed_asset_patterns;
#[path = "closed_path_features.rs"]
mod closed_path_features;
#[path = "clothoid_resources.rs"]
mod clothoid_resources;
#[path = "clothoid_station_frames.rs"]
mod clothoid_station_frames;
#[path = "components_review.rs"]
mod components_review;
#[path = "composable.rs"]
mod composable;
#[path = "composable_plants.rs"]
mod composable_plants;
#[path = "concave_offsets.rs"]
mod concave_offsets;
#[path = "connected_bevel.rs"]
mod connected_bevel;
#[path = "connected_surface_resources.rs"]
mod connected_surface_resources;
#[path = "copy_face_region.rs"]
mod copy_face_region;
#[path = "curve_asset_patterns.rs"]
mod curve_asset_patterns;
#[path = "curve_driven.rs"]
mod curve_driven;
#[path = "curved_region_extrude.rs"]
mod curved_region_extrude;
#[path = "curved_uv.rs"]
mod curved_uv;
#[path = "cyclic_quad_row.rs"]
mod cyclic_quad_row;
#[path = "dissolve.rs"]
mod dissolve;
#[path = "edge_flange.rs"]
mod edge_flange;
#[path = "edge_frame_primitives.rs"]
mod edge_frame_primitives;
#[path = "edge_path_sweep.rs"]
mod edge_path_sweep;
#[path = "edited_opening_rim.rs"]
mod edited_opening_rim;
#[path = "elbow_modeling_primitives.rs"]
mod elbow_modeling_primitives;
#[path = "extrude_normal_region.rs"]
mod extrude_normal_region;
#[path = "extrude_perforated_region.rs"]
mod extrude_perforated_region;
#[path = "extrude_section.rs"]
mod extrude_section;
#[path = "extrusion_primitives.rs"]
mod extrusion_primitives;
#[path = "face_conversion.rs"]
mod face_conversion;
#[path = "face_subdivide.rs"]
mod face_subdivide;
#[path = "facial_bands.rs"]
mod facial_bands;
#[path = "facial_deformation.rs"]
mod facial_deformation;
#[path = "facial_fill.rs"]
mod facial_fill;
#[path = "feature_patterns.rs"]
mod feature_patterns;
#[path = "finishing_attributes.rs"]
mod finishing_attributes;
#[path = "fit_edge_chain.rs"]
mod fit_edge_chain;
#[path = "fit_loop_curve.rs"]
mod fit_loop_curve;
#[path = "fit_patch_boundary.rs"]
mod fit_patch_boundary;
#[path = "fitted_panel.rs"]
mod fitted_panel;
#[path = "game_assets.rs"]
mod game_assets;
#[path = "game_curves.rs"]
mod game_curves;
#[path = "guarded_transactions.rs"]
mod guarded_transactions;
#[path = "helix_resources.rs"]
mod helix_resources;
#[path = "ideal_arc_inspection.rs"]
mod ideal_arc_inspection;
#[path = "ideal_clothoid_inspection.rs"]
mod ideal_clothoid_inspection;
#[path = "incremental_bindings.rs"]
mod incremental_bindings;
#[path = "incremental_parameters.rs"]
mod incremental_parameters;
#[path = "incremental_patterns.rs"]
mod incremental_patterns;
#[path = "incremental_placement.rs"]
mod incremental_placement;
#[path = "indexed_surface.rs"]
mod indexed_surface;
#[path = "individual_faces.rs"]
mod individual_faces;
#[path = "inset_curved_region.rs"]
mod inset_curved_region;
#[path = "inset_perforated_surface_region.rs"]
mod inset_perforated_surface_region;
#[path = "integrated_pockets.rs"]
mod integrated_pockets;
#[path = "knife_path.rs"]
mod knife_path;
#[path = "live_components.rs"]
mod live_components;
#[path = "local_parts.rs"]
mod local_parts;
#[path = "local_topology_cleanup.rs"]
mod local_topology_cleanup;
#[path = "loop_connections.rs"]
mod loop_connections;
#[path = "mechanical_modeling.rs"]
mod mechanical_modeling;
#[path = "mesh_edge_vertex.rs"]
mod mesh_edge_vertex;
#[path = "mesh_shaping.rs"]
mod mesh_shaping;
#[path = "mirror_weld.rs"]
mod mirror_weld;
#[path = "modeling_composition_profiles.rs"]
mod modeling_composition_profiles;
#[path = "modeling_composition_shell.rs"]
mod modeling_composition_shell;
#[path = "modeling_primitives.rs"]
mod modeling_primitives;
#[path = "native_load_reuse.rs"]
mod native_load_reuse;
#[path = "opening_rim.rs"]
mod opening_rim;
#[path = "organic_character.rs"]
mod organic_character;
#[path = "panel_seat.rs"]
mod panel_seat;
#[path = "parametric_local_parts.rs"]
mod parametric_local_parts;
#[path = "parametric_scene_graph.rs"]
mod parametric_scene_graph;
#[path = "partial_quad_strip_remove.rs"]
mod partial_quad_strip_remove;
#[path = "parting_cut.rs"]
mod parting_cut;
#[path = "path_features.rs"]
mod path_features;
#[path = "path_resources.rs"]
mod path_resources;
#[path = "path_simplification.rs"]
mod path_simplification;
#[path = "planar_offsets.rs"]
mod planar_offsets;
#[path = "plane_capped_profile.rs"]
mod plane_capped_profile;
#[path = "plane_trim.rs"]
mod plane_trim;
#[path = "plane_trim_mixed_public.rs"]
mod plane_trim_mixed_public;
#[path = "pocket_finishing.rs"]
mod pocket_finishing;
#[path = "precise_finishing.rs"]
mod precise_finishing;
#[path = "precise_orientation.rs"]
mod precise_orientation;
#[path = "precise_reconstruction.rs"]
mod precise_reconstruction;
#[path = "preserve_face_boundary.rs"]
mod preserve_face_boundary;
#[path = "profile_solids.rs"]
mod profile_solids;
#[path = "program_review.rs"]
mod program_review;
#[path = "quad_modeling.rs"]
mod quad_modeling;
#[path = "quad_pole_relocate.rs"]
mod quad_pole_relocate;
#[path = "quad_pole_route.rs"]
mod quad_pole_route;
#[path = "quad_region_inset.rs"]
mod quad_region_inset;
#[path = "quad_support_rows.rs"]
mod quad_support_rows;
#[path = "raised_profile.rs"]
mod raised_profile;
#[path = "reusable_resources.rs"]
mod reusable_resources;
#[path = "revolve.rs"]
mod revolve;
#[path = "rip.rs"]
mod rip;
#[path = "rounded_bevel.rs"]
mod rounded_bevel;
#[path = "sampled_surface.rs"]
mod sampled_surface;
#[path = "semantic_targets.rs"]
mod semantic_targets;
#[path = "separable_height_grid.rs"]
mod separable_height_grid;
#[path = "set_vertex_positions.rs"]
mod set_vertex_positions;
#[path = "shaped_opening_rim.rs"]
mod shaped_opening_rim;
#[path = "shell_finishing.rs"]
mod shell_finishing;
#[path = "shell_holed_sheet.rs"]
mod shell_holed_sheet;
#[path = "shoulder_modeling_primitives.rs"]
mod shoulder_modeling_primitives;
#[path = "solid_tools.rs"]
mod solid_tools;
#[path = "solved_partial_quad_strip_remove.rs"]
mod solved_partial_quad_strip_remove;
#[path = "stitch_boundary_loops.rs"]
mod stitch_boundary_loops;
#[path = "subassemblies.rs"]
mod subassemblies;
#[path = "subdivision_crease_fair.rs"]
mod subdivision_crease_fair;
#[path = "subdivision_patch_fair.rs"]
mod subdivision_patch_fair;
#[path = "subdivision_topology.rs"]
mod subdivision_topology;
#[path = "superellipse_profiles.rs"]
mod superellipse_profiles;
#[path = "surface_asset_attachments.rs"]
mod surface_asset_attachments;
#[path = "surface_attach.rs"]
mod surface_attach;
#[path = "surface_resources.rs"]
mod surface_resources;
#[path = "surface_topology_primitives.rs"]
mod surface_topology_primitives;
#[path = "surface_triangle_cutting.rs"]
mod surface_triangle_cutting;
#[path = "sweep_constructors.rs"]
mod sweep_constructors;
#[path = "sweep_endpoint_tangents.rs"]
mod sweep_endpoint_tangents;
#[path = "sweep_side_v_policy.rs"]
mod sweep_side_v_policy;
#[path = "transactions.rs"]
mod transactions;
#[path = "variable_shell_targets.rs"]
mod variable_shell_targets;
#[path = "vegetation.rs"]
mod vegetation;
#[path = "vertex_bevel.rs"]
mod vertex_bevel;
#[path = "vertex_slide.rs"]
mod vertex_slide;
#[path = "wrist_topology_primitives.rs"]
mod wrist_topology_primitives;
