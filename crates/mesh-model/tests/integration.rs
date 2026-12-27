//! Consolidated integration test harness for `mesh-model`.
//!
//! Compiling all integration test modules into a single test binary avoids linking
//! hundreds of duplicate executables and keeps `target/debug` small and fast.
#![forbid(unsafe_code)]

#[path = "support/surface_fixture.rs"]
mod support;

#[path = "adaptive_quad_bridge.rs"]
mod adaptive_quad_bridge;
#[path = "angled_modeling.rs"]
mod angled_modeling;
#[path = "angled_profile_bevel.rs"]
mod angled_profile_bevel;
#[path = "append_profile.rs"]
mod append_profile;
#[path = "arap_deform.rs"]
mod arap_deform;
#[path = "arrangement_booleans.rs"]
mod arrangement_booleans;
#[path = "articulated.rs"]
mod articulated;
#[path = "assembly.rs"]
mod assembly;
#[path = "assembly_clearance.rs"]
mod assembly_clearance;
#[path = "assembly_export.rs"]
mod assembly_export;
#[path = "asset_patterns.rs"]
mod asset_patterns;
#[path = "attached_chain_loft.rs"]
mod attached_chain_loft;
#[path = "attached_curve_extrude.rs"]
mod attached_curve_extrude;
#[path = "attached_loft.rs"]
mod attached_loft;
#[path = "attribute_preservation.rs"]
mod attribute_preservation;
#[path = "attribute_transfer.rs"]
mod attribute_transfer;
#[path = "attributed_boolean.rs"]
mod attributed_boolean;
#[path = "attributed_delete.rs"]
mod attributed_delete;
#[path = "attributed_inset.rs"]
mod attributed_inset;
#[path = "attributed_planar_regions.rs"]
mod attributed_planar_regions;
#[path = "attributed_profile_extrude.rs"]
mod attributed_profile_extrude;
#[path = "authored_path_finishing_review.rs"]
mod authored_path_finishing_review;
#[path = "authored_path_simplification.rs"]
mod authored_path_simplification;
#[path = "authored_surface_path_finishing.rs"]
mod authored_surface_path_finishing;
#[path = "authored_surface_paths_contract.rs"]
mod authored_surface_paths_contract;
#[path = "authored_surface_profiles.rs"]
mod authored_surface_profiles;
#[path = "bc7_ktx2.rs"]
mod bc7_ktx2;
#[path = "bevel.rs"]
mod bevel;
#[path = "bevel_profile.rs"]
mod bevel_profile;
#[path = "blended_end_review.rs"]
mod blended_end_review;
#[path = "boolean.rs"]
mod boolean;
#[path = "branch_surface.rs"]
mod branch_surface;
#[path = "cap_boundary_region.rs"]
mod cap_boundary_region;
#[path = "catenary.rs"]
mod catenary;
#[path = "character_detail.rs"]
mod character_detail;
#[path = "character_remesh.rs"]
mod character_remesh;
#[path = "character_retopology.rs"]
mod character_retopology;
#[path = "character_shape.rs"]
mod character_shape;
#[path = "character_skin.rs"]
mod character_skin;
#[path = "character_topology.rs"]
mod character_topology;
#[path = "character_weights.rs"]
mod character_weights;
#[path = "circular_arc.rs"]
mod circular_arc;
#[path = "closed_asset_patterns.rs"]
mod closed_asset_patterns;
#[path = "closed_path_features.rs"]
mod closed_path_features;
#[path = "clothoid_inspection.rs"]
mod clothoid_inspection;
#[path = "clothoid_paths.rs"]
mod clothoid_paths;
#[path = "clothoid_sampler.rs"]
mod clothoid_sampler;
#[path = "collision.rs"]
mod collision;
#[path = "composable.rs"]
mod composable;
#[path = "concave_offsets.rs"]
mod concave_offsets;
#[path = "connected_bevel.rs"]
mod connected_bevel;
#[path = "connected_bevel_junctions.rs"]
mod connected_bevel_junctions;
#[path = "connected_quad_bevel.rs"]
mod connected_quad_bevel;
#[path = "constructors.rs"]
mod constructors;
#[path = "controlled_quad_bevel.rs"]
mod controlled_quad_bevel;
#[path = "copy_face_region.rs"]
mod copy_face_region;
#[path = "curve_asset_patterns.rs"]
mod curve_asset_patterns;
#[path = "curve_repeat.rs"]
mod curve_repeat;
#[path = "curve_sculpt.rs"]
mod curve_sculpt;
#[path = "curved_deform.rs"]
mod curved_deform;
#[path = "curved_profile_review.rs"]
mod curved_profile_review;
#[path = "curved_region_extrude.rs"]
mod curved_region_extrude;
#[path = "curved_triangle_rotate.rs"]
mod curved_triangle_rotate;
#[path = "curved_uv.rs"]
mod curved_uv;
#[path = "custom_profile_bevel.rs"]
mod custom_profile_bevel;
#[path = "cyclic_quad_row.rs"]
mod cyclic_quad_row;
#[path = "directional_quad_shell.rs"]
mod directional_quad_shell;
#[path = "dissolve.rs"]
mod dissolve;
#[path = "edge_flange.rs"]
mod edge_flange;
#[path = "edge_offset.rs"]
mod edge_offset;
#[path = "edge_path_sweep.rs"]
mod edge_path_sweep;
#[path = "edited_opening_rim.rs"]
mod edited_opening_rim;
#[path = "embedded_texture_fidelity.rs"]
mod embedded_texture_fidelity;
#[path = "embedded_textures.rs"]
mod embedded_textures;
#[path = "etc2_ktx2.rs"]
mod etc2_ktx2;
#[path = "export_check_assembly.rs"]
mod export_check_assembly;
#[path = "export_check_core.rs"]
mod export_check_core;
#[path = "export_check_glb.rs"]
mod export_check_glb;
#[path = "export_check_probes.rs"]
mod export_check_probes;
#[path = "export_check_surfaces.rs"]
mod export_check_surfaces;
#[path = "extended_end_review.rs"]
mod extended_end_review;
#[path = "extrude_normal_region.rs"]
mod extrude_normal_region;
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
#[path = "fit_edge_chain.rs"]
mod fit_edge_chain;
#[path = "fit_loop_curve.rs"]
mod fit_loop_curve;
#[path = "fit_patch_boundary.rs"]
mod fit_patch_boundary;
#[path = "fitted_panel.rs"]
mod fitted_panel;
#[path = "foliage_engine.rs"]
mod foliage_engine;
#[path = "game_assets.rs"]
mod game_assets;
#[path = "game_curves_quad.rs"]
mod game_curves_quad;
#[path = "generated_pole_patch.rs"]
mod generated_pole_patch;
#[path = "glb_fidelity.rs"]
mod glb_fidelity;
#[path = "gltf_extensions.rs"]
mod gltf_extensions;
#[path = "guided_irregular_quad_fill.rs"]
mod guided_irregular_quad_fill;
#[path = "guided_quad_fill.rs"]
mod guided_quad_fill;
#[path = "heightfield.rs"]
mod heightfield;
#[path = "helix_path.rs"]
mod helix_path;
#[path = "hole_bridge.rs"]
mod hole_bridge;
#[path = "ideal_arc_inspection.rs"]
mod ideal_arc_inspection;
#[path = "individual_faces.rs"]
mod individual_faces;
#[path = "inset_curved_region.rs"]
mod inset_curved_region;
#[path = "inset_surface_region.rs"]
mod inset_surface_region;
#[path = "inspect_section.rs"]
mod inspect_section;
#[path = "integrated_panel.rs"]
mod integrated_panel;
#[path = "internal_edge_offset.rs"]
mod internal_edge_offset;
#[path = "irregular_quad_fill.rs"]
mod irregular_quad_fill;
#[path = "knife_path.rs"]
mod knife_path;
#[path = "knife_vertex_paths.rs"]
mod knife_vertex_paths;
#[path = "ktx2_moldpack.rs"]
mod ktx2_moldpack;
#[path = "local_bevel.rs"]
mod local_bevel;
#[path = "lod_assessment.rs"]
mod lod_assessment;
#[path = "lod_diagnostics.rs"]
mod lod_diagnostics;
#[path = "lod_displacement_packing.rs"]
mod lod_displacement_packing;
#[path = "lod_fidelity.rs"]
mod lod_fidelity;
#[path = "lod_quality.rs"]
mod lod_quality;
#[path = "lod_surface_guards.rs"]
mod lod_surface_guards;
#[path = "loft.rs"]
mod loft;
#[path = "logical_face_normals.rs"]
mod logical_face_normals;
#[path = "loop_connection_primitives.rs"]
mod loop_connection_primitives;
#[path = "loop_shaping.rs"]
mod loop_shaping;
#[path = "material_fidelity.rs"]
mod material_fidelity;
#[path = "material_graph_and_baker.rs"]
mod material_graph_and_baker;
#[path = "mechanical_modeling.rs"]
mod mechanical_modeling;
#[path = "mesh_edge_vertex.rs"]
mod mesh_edge_vertex;
#[path = "mirror_weld.rs"]
mod mirror_weld;
#[path = "mixed_region_extrude.rs"]
mod mixed_region_extrude;
#[path = "mixed_surface_inset.rs"]
mod mixed_surface_inset;
#[path = "model.rs"]
mod model;
#[path = "modeling_primitives.rs"]
mod modeling_primitives;
#[path = "multi_sweep.rs"]
mod multi_sweep;
#[path = "nonplanar_quad_fill.rs"]
mod nonplanar_quad_fill;
#[path = "normal_selection.rs"]
mod normal_selection;
#[path = "nurbs_and_bishop.rs"]
mod nurbs_and_bishop;
#[path = "obj.rs"]
mod obj;
#[path = "offset_translation.rs"]
mod offset_translation;
#[path = "open_edge_offset.rs"]
mod open_edge_offset;
#[path = "opening_rim.rs"]
mod opening_rim;
#[path = "panel_seat.rs"]
mod panel_seat;
#[path = "partial_quad_strip_insert.rs"]
mod partial_quad_strip_insert;
#[path = "partial_quad_strip_remove.rs"]
mod partial_quad_strip_remove;
#[path = "parting_cut.rs"]
mod parting_cut;
#[path = "path_deform.rs"]
mod path_deform;
#[path = "path_features.rs"]
mod path_features;
#[path = "perforated_region_extrude.rs"]
mod perforated_region_extrude;
#[path = "perforated_surface_inset.rs"]
mod perforated_surface_inset;
#[path = "planar_diagonal_composition.rs"]
mod planar_diagonal_composition;
#[path = "planar_offset.rs"]
mod planar_offset;
#[path = "plane_capped_profile.rs"]
mod plane_capped_profile;
#[path = "plane_trim.rs"]
mod plane_trim;
#[path = "plane_trim_cap_conditioning.rs"]
mod plane_trim_cap_conditioning;
#[path = "plane_trim_contact.rs"]
mod plane_trim_contact;
#[path = "plane_trim_mixed.rs"]
mod plane_trim_mixed;
#[path = "plant_collar.rs"]
mod plant_collar;
#[path = "pocket_finishing.rs"]
mod pocket_finishing;
#[path = "prepared_bindings.rs"]
mod prepared_bindings;
#[path = "prepared_subassemblies.rs"]
mod prepared_subassemblies;
#[path = "prismatic_bevel.rs"]
mod prismatic_bevel;
#[path = "prismatic_fillet.rs"]
mod prismatic_fillet;
#[path = "production_anim_v2.rs"]
mod production_anim_v2;
#[path = "production_character.rs"]
mod production_character;
#[path = "profile_circuit.rs"]
mod profile_circuit;
#[path = "profile_pocket.rs"]
mod profile_pocket;
#[path = "profile_review.rs"]
mod profile_review;
#[path = "profile_solid.rs"]
mod profile_solid;
#[path = "profile_transition.rs"]
mod profile_transition;
#[path = "profile_transition_review.rs"]
mod profile_transition_review;
#[path = "profiles.rs"]
mod profiles;
#[path = "quad_bevel_route.rs"]
mod quad_bevel_route;
#[path = "quad_bevel_route_endings.rs"]
mod quad_bevel_route_endings;
#[path = "quad_chain_bevel.rs"]
mod quad_chain_bevel;
#[path = "quad_chain_stations.rs"]
mod quad_chain_stations;
#[path = "quad_corner_bevel.rs"]
mod quad_corner_bevel;
#[path = "quad_detail_graph.rs"]
mod quad_detail_graph;
#[path = "quad_edit.rs"]
mod quad_edit;
#[path = "quad_inset_band.rs"]
mod quad_inset_band;
#[path = "quad_junction.rs"]
mod quad_junction;
#[path = "quad_loop_transitions.rs"]
mod quad_loop_transitions;
#[path = "quad_patch_replace.rs"]
mod quad_patch_replace;
#[path = "quad_pole_route.rs"]
mod quad_pole_route;
#[path = "quad_profile_graph.rs"]
mod quad_profile_graph;
#[path = "quad_profile_graph_review.rs"]
mod quad_profile_graph_review;
#[path = "quad_profile_network.rs"]
mod quad_profile_network;
#[path = "quad_profile_network_blended.rs"]
mod quad_profile_network_blended;
#[path = "quad_profile_network_curved.rs"]
mod quad_profile_network_curved;
#[path = "quad_profile_network_extended.rs"]
mod quad_profile_network_extended;
#[path = "quad_profile_network_refined.rs"]
mod quad_profile_network_refined;
#[path = "quad_profile_network_review.rs"]
mod quad_profile_network_review;
#[path = "quad_region_inset.rs"]
mod quad_region_inset;
#[path = "quad_review.rs"]
mod quad_review;
#[path = "quad_shading.rs"]
mod quad_shading;
#[path = "quad_shell.rs"]
mod quad_shell;
#[path = "quad_sphere.rs"]
mod quad_sphere;
#[path = "quad_strip_remove.rs"]
mod quad_strip_remove;
#[path = "quad_support_rows.rs"]
mod quad_support_rows;
#[path = "quality.rs"]
mod quality;
#[path = "quality_export.rs"]
mod quality_export;
#[path = "quality_export_verify.rs"]
mod quality_export_verify;
#[path = "quality_pipeline.rs"]
mod quality_pipeline;
#[path = "quality_repair.rs"]
mod quality_repair;
#[path = "queries.rs"]
mod queries;
#[path = "raised_profile.rs"]
mod raised_profile;
#[path = "region_modeling.rs"]
mod region_modeling;
#[path = "remix_pipeline.rs"]
mod remix_pipeline;
#[path = "repetition_subdivision.rs"]
mod repetition_subdivision;
#[path = "revolve.rs"]
mod revolve;
#[path = "revolve_review.rs"]
mod revolve_review;
#[path = "rip.rs"]
mod rip;
#[path = "rounded_bevel.rs"]
mod rounded_bevel;
#[path = "rounded_bevel_review.rs"]
mod rounded_bevel_review;
#[path = "rounded_box.rs"]
mod rounded_box;
#[path = "rounded_crease.rs"]
mod rounded_crease;
#[path = "rounded_vertex_bevel.rs"]
mod rounded_vertex_bevel;
#[path = "seam_bevel.rs"]
mod seam_bevel;
#[path = "seam_fillet.rs"]
mod seam_fillet;
#[path = "seam_fillet_and_multires.rs"]
mod seam_fillet_and_multires;
#[path = "section_extrude.rs"]
mod section_extrude;
#[path = "semi_sharp.rs"]
mod semi_sharp;
#[path = "set_vertex_positions.rs"]
mod set_vertex_positions;
#[path = "shaped_opening_rim.rs"]
mod shaped_opening_rim;
#[path = "shell_finish.rs"]
mod shell_finish;
#[path = "shell_holed_sheet.rs"]
mod shell_holed_sheet;
#[path = "shrink_fatten.rs"]
mod shrink_fatten;
#[path = "solved_partial_quad_strip_remove.rs"]
mod solved_partial_quad_strip_remove;
#[path = "sparse_lscm_uv.rs"]
mod sparse_lscm_uv;
#[path = "spatial.rs"]
mod spatial;
#[path = "spherical_cap.rs"]
mod spherical_cap;
#[path = "spherize.rs"]
mod spherize;
#[path = "spin_extrude.rs"]
mod spin_extrude;
#[path = "station_tangents.rs"]
mod station_tangents;
#[path = "stitch_boundary_loops.rs"]
mod stitch_boundary_loops;
#[path = "straighten_planar_uv.rs"]
mod straighten_planar_uv;
#[path = "subassemblies.rs"]
mod subassemblies;
#[path = "subdivision_constraint.rs"]
mod subdivision_constraint;
#[path = "subdivision_crease_fair.rs"]
mod subdivision_crease_fair;
#[path = "subdivision_curve_spacing.rs"]
mod subdivision_curve_spacing;
#[path = "subdivision_directional.rs"]
mod subdivision_directional;
#[path = "subdivision_fit.rs"]
mod subdivision_fit;
#[path = "subdivision_form.rs"]
mod subdivision_form;
#[path = "subdivision_patch_fair.rs"]
mod subdivision_patch_fair;
#[path = "subdivision_precision.rs"]
mod subdivision_precision;
#[path = "subdivision_surface.rs"]
mod subdivision_surface;
#[path = "superellipse.rs"]
mod superellipse;
#[path = "surface_asset_attachments.rs"]
mod surface_asset_attachments;
#[path = "surface_attach.rs"]
mod surface_attach;
#[path = "surface_detail.rs"]
mod surface_detail;
#[path = "surface_edge_split.rs"]
mod surface_edge_split;
#[path = "surface_finishing.rs"]
mod surface_finishing;
#[path = "surface_knife.rs"]
mod surface_knife;
#[path = "surface_matched_blends.rs"]
mod surface_matched_blends;
#[path = "surface_offset_band.rs"]
mod surface_offset_band;
#[path = "surface_profile_network.rs"]
mod surface_profile_network;
#[path = "surface_region.rs"]
mod surface_region;
#[path = "surface_support_loop.rs"]
mod surface_support_loop;
#[path = "surface_trace.rs"]
mod surface_trace;
#[path = "surface_wireframe.rs"]
mod surface_wireframe;
#[path = "sweep.rs"]
mod sweep;
#[path = "sweep_endpoint_tangents.rs"]
mod sweep_endpoint_tangents;
#[path = "sweep_review.rs"]
mod sweep_review;
#[path = "tangent_export.rs"]
mod tangent_export;
#[path = "tangent_fidelity.rs"]
mod tangent_fidelity;
#[path = "tapered_profile_bevel.rs"]
mod tapered_profile_bevel;
#[path = "targeted_collapse.rs"]
mod targeted_collapse;
#[path = "terminated_quad_bevel.rs"]
mod terminated_quad_bevel;
#[path = "triangle_quality_repair.rs"]
mod triangle_quality_repair;
#[path = "unfold_uv_band.rs"]
mod unfold_uv_band;
#[path = "unfold_uv_strip.rs"]
mod unfold_uv_strip;
#[path = "uv_authoring.rs"]
mod uv_authoring;
#[path = "uv_quality.rs"]
mod uv_quality;
#[path = "variable_open_sweep.rs"]
mod variable_open_sweep;
#[path = "variable_profile_bevel.rs"]
mod variable_profile_bevel;
#[path = "variable_shell.rs"]
mod variable_shell;
#[path = "vertex_bevel.rs"]
mod vertex_bevel;
#[path = "vertex_slide.rs"]
mod vertex_slide;
#[path = "vhacd_and_general_bevel.rs"]
mod vhacd_and_general_bevel;
#[path = "voxel_remesh.rs"]
mod voxel_remesh;
#[path = "wardrobe_clipping.rs"]
mod wardrobe_clipping;
#[path = "warped_face_subdivision.rs"]
mod warped_face_subdivision;
#[path = "wireframe.rs"]
mod wireframe;
#[path = "world_compiler.rs"]
mod world_compiler;
