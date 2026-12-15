//! Session discovery metadata; operation membership comes from the typed schema.
use crate::{Backend, MAX_LINE, MAX_PENDING};
use mesh_document::{Document, Executor};
use serde_json::{Value, json};

fn full_history_checkpoint() -> Value {
    json!({
        "default_command": "save", "compact_command": "save_compact",
        "history_policy": "full", "historical_replay_retained": true,
        "compact_encoding": "JSON without indentation; identical schema, payload and checksum",
        "live_document_unchanged": true, "checkpoint_bytes": 67108864,
        "load_command": "load", "new_native_capability_required": false
    })
}

pub(super) fn compact(session: &crate::Session) -> Value {
    let mode = session.session_mode();
    let mut facts = json!({
        "session_mode": mode,
        "backend": session.backend.backend_name(),
        "adapter": session.backend.adapter_info()
    });
    if mode == "ordinary" {
        facts["full_history_checkpoint"] = full_history_checkpoint();
    }
    facts
}

pub(super) fn detail_contract() -> Value {
    json!({
        "default":"full",
        "full":"Complete capability catalog for the active session.",
        "compact":"Returns session_mode (ordinary, asset or precise), backend and adapter. Only ordinary sessions include full_history_checkpoint."
    })
}

pub(super) fn dimension_target() -> Value {
    json!({
        "save_command":"save_with_dimension_target", "read_command":"read_dimension_target",
        "session":"ordinary", "target_type":"object",
        "kinds":mesh_document::DIMENSION_TARGET_KINDS,
        "maximum_serialized_bytes":mesh_document::MAX_DIMENSION_TARGET_BYTES,
        "maximum_depth":mesh_document::MAX_DIMENSION_TARGET_DEPTH,
        "maximum_nodes":mesh_document::MAX_DIMENSION_TARGET_NODES,
        "revision_policy":"saved copy stamps current revision; edits and undo/redo retain old stamp as stale data",
        "history_policy":"full", "live_document_unchanged":true,
        "execution":"data only; never interpreted or executed; SDK validates full dimension policy",
        "checksum_covered":true, "new_native_capability_required":false,
        "depth_convention":"root object is depth zero; every nested value adds one",
        "legacy_loaders":"older loaders reject checkpoints containing the new attachment field; checkpoints without attachments retain their old bytes and checksum"
    })
}

// Preserve established catalog presentation while new typed variants appear automatically.
const LEGACY_OPERATION_ORDER: &[&str] = &[
    "append_profile",
    "panel_seat",
    "profile_offset_miter",
    "profile_offset_joined",
    "profile_offset_band",
    "edited_opening_rim",
    "connected_bevel",
    "shaped_opening_rim",
    "opening_rim",
    "fitted_panel",
    "surface_attach",
    "shell_finish",
    "curve_repeat",
    "multi_sweep",
    "surface_region",
    "surface_cut",
    "conform_surface",
    "subdivide_semi_sharp",
    "local_bevel",
    "prismatic_bevel",
    "conform",
    "game",
    "plane_cut",
    "face_feature",
    "fillet_edges",
    "inset_region",
    "extrude_region",
    "fillet_network",
    "mechanical_feature",
    "profile_offset",
    "hollow_extrude",
    "profile_extrude_draft",
    "profile_extrude_stepped",
    "profile_hollow",
    "closed_sweep",
    "chamfer_network",
    "deform",
    "boolean_solid",
    "attributed_boolean_solid",
    "loft",
    "mirror",
    "linear_array",
    "copy_face_region",
    "radial_array",
    "boolean",
    "subdivide",
    "loop_cut",
    "edge_slide",
    "curved_loop_cut_reprofile",
    "curved_edge_slide",
    "dissolve_edges",
    "bevel_profile",
    "set_quad_diagonal",
    "set_face_shading",
    "primitive",
    "transform",
    "extrude_profile",
    "revolve",
    "sweep",
    "extrude",
    "inset",
    "bridge",
    "delete_faces",
    "edge_flip",
    "face_split",
    "edge_collapse",
    "bevel",
    "bevel_edges",
    "set_material",
    "set_edge_attributes",
    "set_corner_uvs",
];

fn operation_names() -> Vec<String> {
    let mut names = mesh_document::schema::operation_names();
    names.sort_by_key(|name| {
        LEGACY_OPERATION_ORDER
            .iter()
            .position(|old| old == name)
            .unwrap_or(usize::MAX)
    });
    names
}

pub(crate) fn describe(document: &Document, backend: &Backend) -> Value {
    let precise_only_operations = json!({
        "precise_solid_union":{"requires_precise_session":true,"preflight_supported":false,"native_capability":"precise_solid_union_v1"},
        "precise_plane_trim":{"requires_precise_session":true,"preflight_supported":false,"native_capability":"precise_cutting_v1"},
        "precise_plane_bisect":{"requires_precise_session":true,"preflight_supported":false,"native_capability":"precise_cutting_v1"},
        "precise_profile_cut":{"requires_precise_session":true,"preflight_supported":false,"native_capability":"precise_cutting_v1"},

        "precise_open_boundary":{"requires_precise_session":true,"preflight_supported":false,"native_capability":"precise_connections_v1"},
        "precise_cap_boundary":{"requires_precise_session":true,"preflight_supported":false,"native_capability":"precise_connections_v1"},
        "precise_resample_boundary":{"requires_precise_session":true,"preflight_supported":false,"native_capability":"precise_connections_v1"},
        "precise_bridge_loops":{"requires_precise_session":true,"preflight_supported":false,"native_capability":"precise_connections_v1"},
        "precise_stitch_loops":{"requires_precise_session":true,"preflight_supported":false,"native_capability":"precise_connections_v1"},
        "precise_revolve": {"requires_precise_session":true,"preflight_supported":false,"native_capability":"precise_constructors_v1"},
        "precise_profile_sweep": {"requires_precise_session":true,"preflight_supported":false,"native_capability":"precise_constructors_v1"},
        "precise_loft": {"requires_precise_session":true,"preflight_supported":false,"native_capability":"precise_constructors_v1"},
        "precise_open_sweep": {"requires_precise_session":true,"preflight_supported":false,"native_capability":"precise_constructors_v1"},

        "precise_rim_fillet": {"requires_precise_session":true,"preflight_supported":false,"native_capability":"precise_rounded_solid_detailing_v1"},
        "precise_rounded_solid_detail": {"requires_precise_session":true,"preflight_supported":false,"native_capability":"precise_rounded_solid_detailing_v1"},
        "precise_rim_chamfer": {"requires_precise_session":true,"preflight_supported":false,"native_capability":"precise_solid_detailing_v1"},
        "precise_solid_detail": {"requires_precise_session":true,"preflight_supported":false,"native_capability":"precise_solid_detailing_v1"},
        "precise_profile_solid": {"requires_precise_session":true,"preflight_supported":false,"native_capability":"precise_profile_solids_v1"},
        "precise_place": {"requires_precise_session":true,"preflight_supported":false,"native_capability":"precise_rigid_placement_v1"},
        "precise_quad_shell": {"requires_precise_session":true,"preflight_supported":false,"native_capability":"precise_quad_shell_v1"},
        "subdivision_surface_fit": {
            "requires_precise_session": true,
            "geometry": "precise_polygon_mesh_v1",
            "preflight_supported": false,
            "inspections": ["precise_inspect_surface_fit", "precise_inspect_surface_fit_conflicts", "precise_inspect_influence"],
            "diagnostic_jobs": ["precise_start_surface_fit", "precise_poll_surface_fit", "precise_cancel_surface_fit"],
            "maximum_active_workers": 1, "maximum_retained_jobs": 1, "diagnostics_only": true
        }
    });
    let modeling_primitives = json!({
        "profiles": [
            "rounded_rectangle",
            "superellipse",
            "slot",
            "regular_polygon"
        ],
        "reusable_resources": {
            "program_actions": ["define_curve", "define_profile", "sweep_resources", "append_profile_resource", "define_closed_curve", "derive_curve", "closed_sweep_resources", "loft_resources"],
            "program_edits": ["curve_repeat_resource"],
            "curve_driven_capability": "curve_driven_modeling_v1",
            "inspection": "inspect_program_curve",
            "native_capability": "reusable_resources_v1",
            "scope": "Earlier named definitions in the same program/body; no mesh IDs or output roles for definitions; consumers reuse existing ordinary geometry planners"
        },
        "rail_guided_surfaces": {
            "program_actions": ["resample_profile","define_open_section","profile_transition_resources","path_loft_resources","two_rail_sweep_resources","open_section_sweep_resources"],
            "inspections": ["inspect_program_profile","inspect_program_open_section"],
            "native_capability": "rail_guided_surfaces_v1",
            "scope": "Explicit corner counts and seams, sampled-distance profile placement, independently paired rail stations and open sheets with boundary roles; bounded f64 planning and checked ordinary mesh publication"
        },
        "connected_surface_modeling": {
            "operations": ["variable_open_sweep", "attached_chain_loft"],
            "program_actions": ["variable_open_sweep_resources"],
            "quad_output": ["two_rail_sweep", "open_section_sweep", "variable_open_sweep"],
            "native_capability": "connected_surface_modeling_v1",
            "scope": "Explicit quad cells, changing open sections at physical path stations, and welded equal-count open-chain connections; legacy omitted topology remains triangles"
        },
        "plane_capped_profile": {
            "program_actions":["plane_capped_profile"], "native_capability":"plane_capped_profile_v1",
            "cap_triangulation": {"default":"legacy_first_ear", "options":["legacy_first_ear","quality_ears_v1"], "quality_native_capability":"plane_capped_profile_quality_ears_v1"},
            "scope":"Retained arbitrary simple CCW XY outer and up to eight named CW polygon holes, affine lower/upper planes in f64; exact authored validity and ordinary native precision/topology guards"
        },
        "separable_height_grid": {
            "program_actions": ["separable_height_grid"],
            "native_capability": "separable_height_grid_v1",
            "scope": "Retained Scalar separable upper heights (base+f[i])+g[j], 2..33 increasing stations per axis; closed planar indexed quads with ordinary precision and topology guards"
        },
        "sampled_surface_expressions": {

            "operations": ["sampled_surface"],
            "program_actions": ["sampled_surface"],
            "native_capability": "sampled_surface_expressions_v1",
            "scope": "Bounded finite f64 expressions over rectangular u/v grids; native Scalar parameters; checked f32 triangles with explicit orientation, precision and periodic seam audits"
        },
        "catenary_paths": {
            "program_actions":["define_catenary"],"inspection":"inspect_program_path",
            "native_capability":"catenary_paths_v1","segments":[2,512],
            "scope":"Finite f64 anchors, gravity direction and ideal length; bounded sag solve with uniform horizontal samples and exact authored endpoints; explicit absolute chord-deficit budget and ordinary represented sag/chord checks. Reports retain actual sampled chord length; consumers keep their existing station budgets."
        },
        "circular_arc_paths": {
            "program_actions": ["define_arc"],
            "inspection": "inspect_program_path",
            "native_capability": "circular_arc_paths_v1",
            "inspection_parameterization": "ideal_arc_arclength (opt-in); omitted inspection retains sampled chord distances",
            "sweep_station_frames": "analytic_arc (opt-in); direct define_arc uses analytic axes at every original angular station, including fractional endpoint; requires analytic_arc_station_frames_v1",
            "scope": "Scalar-authored open circular arcs in an explicit plane; f64 samples with checked ordinary coordinates and unchanged path consumer budgets"
        },
        "helix_paths": {
            "program_actions": ["define_helix"],
            "inspection": "inspect_program_path",
            "native_capability": "helix_paths_v1",
            "scope": "Scalar-authored open sampled helix around local +Z with f64 origin; existing path consumers retain their station budgets"
        },
        "path_shaping": {
            "program_actions": ["define_path", "sample_curve_path", "derive_path", "join_paths", "sweep_path_resources"],
            "program_edits": ["path_deform_resource", "path_repeat_resource"],
            "inspection": "inspect_program_path",
            "native_capability": "path_shaping_v1",
            "distance_metric": "sampled_polyline_arclength",
            "scope": "Bounded open sampled paths; immutable f64 authoring with checked ordinary mesh consumers; CPU diagnostic inspection"
        },
        "vegetation": ["branch_network","leaf_blade","frond","root_flare","branch_graph","shaped_leaf","plant_rosette"],
        "building_shell": ["wall_path", "building_roof", "stair_flights"],
        "inset_surface_region": "local tangent-miter source-triangle traces and interpolated-normal depth on 2..32-quad disks; no global chart; bounded widths and folds",
        "bevel_quad_chain_controlled": "two-sided valence-four quad collars; f64 constant/station widths with linear/smooth_step source-arclength interpolation; explicit taper/capped/quad_transition endings and semantic vertex anchors",
        "bevel_quad_corner": "exactly two adjacent radial edges in a complete four-quad star; f64 authored physical setback/profile and bounded miter/patch junction",
        "bevel_quad_chain": "two-sided valence-four quad collars on 2..64-edge chains/loops; f64 authored setback/profile; open tip triangle fans",
        "adaptive_quad_bridge": "same-parity 4..64-edge loops, larger <= twice smaller; authored transition sectors; preserves endpoints",
        "guided_irregular_quad_fill": "generated 3..5-spoke quad disks, fixed boundary, optional hard center and reference-projected harmonic placement",
        "profile_offset": "isolated strictly convex CCW XY polygon; positive outward; no topology changes",
        "profile_offset_miter": "isolated simple concave CCW XY outline with named CW holes; positive expands material; straight miter; preserve topology throughout offset",
        "profile_offset_joined": "isolated simple CCW XY profile with holes; explicit miter/bevel/sampled-round joins; bounded orthogonal miter topology changes and empty disappearance; generated planar UV0",
        "profile_offset_band": "difference of nested signed planar offsets; outer_distance > inner_distance; named components and generated planar UV0; bounded join/topology contracts",
        "hollow_extrude": "convex XY profile; height > floor >= 0, wall > 0; faceted miter offset",
        "closed_sweep": "3..64 distinct cyclic path points without repeated endpoint; shared seam, distributed holonomy correction, integral full-turn twist",
        "chamfer_network": "connected convex trivalent corners; width is incident-edge setback, bounded non-orthogonal angles; explicit-diagonal strips; no rounded multi-edge junctions",
        "deform": "bend/taper/twist around centered local Z interval; complete components; existing IDs/UVs and explicit surface definitions retained; no resampling",
        "execution": "CPU profile/frame/deformation setup and validation; GPU literal or affine construction"
    });
    let composable = json!({
        "copy_face_region": {"guide":"docs/copy-face-region.md","native_capability":"copy_face_region_v1"},
        "attributed_boolean_solid": {"guide":"docs/attributed-boolean-solid.md","program_action":"attributed_boolean_body","native_capability":"attributed_boolean_solid_v1"},
        "boolean_solid": "closed concave source and operand with exact shell nesting; union/difference/intersection",
        "rounding": "identical f32 coordinate groups only; local connectivity/Euler, closed-edge, shell topology and full geometry checks; no epsilon weld",
        "named_bodies": "program body definitions with isolated configured-executor steps and named face outputs; boolean_body references earlier bodies",
        "selection_transfer": "source face descendants and exact source-edge subsegments; generated intersection edges",
        "limits": {
            "source_triangles": mesh_model::boolean::MAX_SOURCE_TRIANGLES,
            "operand_triangles": mesh_model::boolean::MAX_SOURCE_TRIANGLES,
            "operand_vertices_faces": 2048,
            "source_vertices_faces": 2048,
            "bodies": 16,
            "body_face_groups": 32,
            "total_program_steps": 128,
            "shells": 32,
            "bsp_depth": 192,
            "clipping_work": mesh_model::boolean::MAX_SOLID_WORK
        },
        "execution": "CPU exact clipping and placement preflight; configured executor evaluates body steps and final result"
    });
    let limits = json!({
        "loft_sections": 32,
        "array_instances": 16,
        "boolean_input_vertices": 256,
        "boolean_input_faces": 256,
        "boolean_input_triangles": mesh_model::boolean::MAX_INPUT_TRIANGLES,
        "boolean_output_polygons": mesh_model::boolean::MAX_OUTPUT_POLYGONS,
        "boolean_work": mesh_model::boolean::MAX_WORK,
        "subdivision_passes_per_operation": 1,
        "vertices": 100000,
        "faces": 100000,
        "corners_per_face": 1024,
        "corners_per_boundary": 64,
        "holes_per_face": 16,
        "cylinder_segments": 64,
        "revolve_segments": 64,
        "sweep_path_points": 64,
        "sweep_twist_degrees": 3600,
        "sweep_twist_degrees_per_interval": 90,
        "sphere_rings": 63,
        "torus_minor_segments": 64,
        "capsule_hemisphere_rings": 31,
        "checkpoint_bytes": 67108864,
        "primitive_requires_empty_mesh": true,
        "global_surface_self_intersection_checks": true,
        "spatial_triangles": mesh_model::spatial::MAX_TRIANGLES,
        "spatial_overlap_pairs": mesh_model::spatial::MAX_PAIRS,
        "intersection_diagnostics": mesh_model::spatial::MAX_DIAGNOSTICS
    });
    let agent_workflow = json!({
        "version": 1,
        "command_discovery": {"command":"describe_command","scopes":["top_level","transaction"],"default":"top-level match first, otherwise ordinary apply/prepare.commands","transaction_example":{"command":"describe_command","command_name":"set_parameters","scope":"transaction"}},
        "commands": ["describe_command", "search_operations", "resolve_target", "preflight", "inspect_face", "inspect_section", "inspect_region", "inspect_preview", "view_preview"],
        "document_commands": ["select_target", "apply_to_target", "check_goals"],
        "preflight": "actual CPU planner and reference candidate validation for direct operations; no configured-executor proof or publication",
        "detailed_patch_support": ["subdivision_joint_fit", "subdivision_constrained_fair", "subdivision_curve_brush", "subdivision_contour_spacing"],
        "operation_search":{"request":{"command":"search_operations","query":"circle","limit":6},"scope":"canonical ordinary direct/resource contracts and typed profile shapes","read_only":true,"query_bytes":64,"maximum_results":8,"maximum_response_bytes":8192,"nested_forms":"circle is a nested profile kind, not a global operation"},
        "ordinary_apply_detail":{"default":"full","compact":"bounded receipt/counts/goals summary, same as compact commit; difference:null","replay":"unchanged command/request identity; current_revision is current, receipt.revision may be historical"},
        "ordinary_status":{"request":{"command":"inspect","detail":"compact"},"default":"omitted/full inspect unchanged","shape":"same as compact load","identity":"document_id and revision; pass both explicitly to identity-guarded reads","work":"stored counts/controls, no triangulation or file I/O"},
        "goal_timing": "original transaction base compared to final private candidate; all goals pass before publication",
        "preserve_face_boundary":{"kind":"preserve_face_boundary","target":"one semantic face, min_count=max_count=1; resolve independently on base and final candidate","comparison":"exact represented oriented positions modulo cyclic start; named holes paired bijectively by name; no ID preservation","limits":{"holes":16,"corners_per_ring":64,"total_corners":1024},"native_capability":"preserve_face_boundary_v1"},
        "preserve_face_attributes":{"kind":"preserve_face_attributes","target":"one semantic face, min_count=max_count=1; independently resolve base/final candidate","comparison":"numeric exact oriented positions; bit-exact UV0/optional UV1/RGBA under the same cyclic corner alignment; named holes bijective; exact material/shading labels and optional channel presence","limits":{"holes":16,"corners_per_ring":64,"total_corners":1024},"excludes":["IDs","derived normals","textures","interpolation","quad diagonal parity"],"native_capability":"preserve_face_attributes_v1"},
        "target_limits": {"depth":16,"nodes":256,"set_operands":32,"adjacency_hops":16},
        "inspect_face":{"command":"inspect_face","source":"published ordinary document or optional live private token","target":"exactly one count-checked semantic face","max_corners":256,"complete":true,"truncation":"reject oversized whole faces","channels":["position","UV0","optional UV1","optional RGBA","material","shading"],"read_only":true,"native_capability_required":false},
        "inspect_section":{"command":"inspect_section","source":"published ordinary content or optional live session-scoped token","target":"count-checked complete closed face components","controls":"authored f64 plane origin/normal","result":"f64 world rings, plane frame, local profile and scoped source_faces","read_only":true,"document_changed":false,"native_capability_required":false,"guide":"docs/inspect-section.md"},
        "detail_limit":256,
        "preview_overlays": "up to 16 named groups and 4096 entities; candidate-scoped, no automatic inferred offending region",
        "automatic_retry": false,
        "automatic_tolerance_relaxation": false
    });
    json!({
        "uv_quality": uv_quality(),
        "attribute_preservation": {
            "command":"inspect_attribute_preservation",
            "read_only":true,
            "published":false,
            "executor":"cpu_diagnostic",
            "requires_ordinary_session":true,
            "candidate_scope":["prepared","provided","current_document"],
            "prepared_candidate":"token selects exact retained preview mesh; mutually exclusive with candidate; revision guarded",
            "scope":"exact authored attributes with numeric-ID correspondence; not geometric fidelity",
            "guide":"docs/attribute-preservation.md",
            "hotspot_limit":[1,64]
        },
        "quality_lod_export_verification": {
            "command":"verify_quality_lod_export",
            "read_only":true,
            "document_changed":false,
            "writes_file":false,
            "executor":"cpu_asset_derivation",
            "requires_ordinary_session":true,
            "revision_guard":"expected_revision checked before any file I/O",
            "input":"existing regular GLB bounded to 64 MiB; explicit texture_files only; no implicit URI fetch",
            "uv_quality":"optional options.uv_quality checks all faces of the final LOD before saved-byte fidelity checks","acceptance":"pipeline accepted, requested UV limits passed and saved GLB geometry/count and owned attribute/material/texture/layout fidelity checks passed",
            "request_ledger":"unchanged",
            "quality_scope":"sampled_not_certified",
            "guide":"docs/quality-lod-export.md"
        },
        "quality_lod_export": {
            "command":"export_quality_lod",
            "document_changed":false,
            "writes_file":true,
            "executor":"cpu_asset_derivation",
            "requires_ordinary_session":true,
            "revision_guard":"expected_revision must equal current ordinary revision",
            "publication":"atomic no-clobber single GLB; no sidecars",
            "uv_quality":"optional options.uv_quality checks all faces of the final LOD before encoding","acceptance":"pipeline accepted, requested UV limits passed, GLB geometry/count check and owned attribute/material/layout fidelity check passed",
            "export_fidelity":"typed report compares POSITION, NORMAL, TANGENT, TEXCOORD_0, TEXCOORD_1, COLOR_0 f32 bits, per-material tangent compatibility markers, authored PBR factors/alpha semantics and exact texture URI references/UV sets (rejects added sampler/transform/render properties), material assignment and owned single-scene layout; tangent expectations share the encoder MikkTSpace reference algorithm; explicit texture_files embeds validated static PNGs and checks exact image bytes and packaging; external URI mode excludes texture contents",
            "texture_files":"optional exact authored URI to local PNG path map; no automatic URI fetch; 16 inputs, 8 MiB each, 32 MiB total; 4096 pixels per side and 33554432 decoded pixels total; exact used URI set",
            "quality_scope":"sampled_not_certified",
            "triangle_repair":"options.pipeline.triangle_repair opts into bounded flips before source repair; exact pipeline limits and original-source final checks",
            "guide":"docs/quality-lod-export.md"
        },
        "quality_lod_pipeline": {
            "command":"derive_quality_lod",
            "read_only":true,
            "published":false,
            "executor":"cpu_asset_derivation",
            "requires_ordinary_session":true,
            "revision_guard":"expected_revision must equal current ordinary revision",
            "quality_scope":"sampled_not_certified",
            "evaluation_budget":"limits.max_evaluations per stage, default 128, range 1..4096; excludes preflights and final original-source inspection",
            "triangle_repair":{"option":"options.triangle_repair","default":"omitted preserves legacy","max_flips":{"default":32,"range":[0,256]},"max_attempts":{"default":256,"range":[0,4096]},"limits":"exact pipeline limits inherited; no nested limits","continuation":"best-effort mesh feeds source repair regardless of triangle-stage success","final_reference":"original source"},
            "guide":"docs/quality-lod-pipeline.md"
        },
        "triangle_quality_repair": {
            "command":"repair_triangle_quality",
            "read_only":true,
            "published":false,
            "executor":"cpu_asset_derivation",
            "requires_ordinary_session":true,
            "revision_guard":"expected_revision must equal current ordinary revision",
            "scope":"count-preserving exact planar two-triangle charts; exact affine UV/color gates",
            "quality_scope":"sampled_not_certified",
            "guide":"docs/triangle-quality-repair.md"
        },
        "quality_repair": {
            "command":"repair_mesh_quality",
            "read_only":true,
            "published":false,
            "executor":"cpu_asset_derivation",
            "requires_ordinary_session":true,
            "revision_guard":"expected_revision must equal current ordinary revision",
            "quality_scope":"sampled_not_certified",
            "guide":"docs/quality-repair.md"
        },
        "mesh_quality": {
            "command":"inspect_mesh_quality",
            "read_only":true,
            "executor":"cpu_diagnostic",
            "requires_ordinary_session":true,
            "reference_scope":"sampled_not_certified",
            "guide":"docs/mesh-quality.md",
            "limits":{
                "triangles_per_mesh":mesh_model::quality::MAX_TRIANGLES,
                "vertices_per_mesh":mesh_model::quality::MAX_VERTICES,
                "edges_per_mesh":mesh_model::quality::MAX_EDGES,
                "samples_per_direction":mesh_model::quality::MAX_SAMPLES,
                "triangle_tests":mesh_model::quality::MAX_TRIANGLE_TESTS,
                "hotspots":mesh_model::quality::MAX_HOTSPOTS
            }
        },
        "surface_topology_primitives": {
            "operations": ["knife_vertex_path", "connect_vertex_path", "subdivide_surface_faces", "split_surface_edges", "knife_surface_path", "cut_surface_loop"],
            "requires_ordinary_session": true,
            "vertex_path_native_capability": "vertex_path_modeling_v1",
            "surface_refinement_native_capability": "physical_triangle_refinement_v1",
            "surface_cutting_native_capability": "surface_triangle_cutting_v1",
            "legacy_operations": ["knife_path", "subdivide_faces"],
            "scope": "Explicit vertex-aware planar cuts, physical-triangle refinement, edge splits and authored cuts on represented surfaces; ordinary direct, selection and Scalar-program forms only"
        },
        "local_topology_cleanup": {
            "operations": ["collapse_edge_to", "rotate_triangle_edge"],
            "requires_ordinary_session": true,
            "native_capability": "local_topology_cleanup_v1",
            "guide": "docs/local-topology-cleanup.md",
            "scope": "Explicit shape-changing endpoint collapse with endpoint displacement bound; bounded rotation of two represented triangles with conservative common-chart height and normal-angle bounds",
            "legacy_operations": ["edge_collapse", "edge_flip", "merge_vertices"]
        },
        "vertex_position_batches": {
            "operation": "set_vertex_positions",
            "requires_ordinary_session": true,
            "native_capability": "set_vertex_positions_v1",
            "max_updates": 100000,
            "scope": "Direct atomic absolute f64 targets for unique existing live-revision vertices, checked f32 conversion with authored coordinate/error bounds, unchanged topology and attribute validation"
        },
        "extrude_section": {"operation":"extrude_section","native_capability":"extrude_section_v1","source":"complete closed simple triangle/quad Face Target; one region with optional holes","placement":"world f64 plane plus signed start_offset and positive thickness; strict axis-or-normal detachment certificate on intended and published positions","fields":"Flat/material, uniform cap UV0 and per-rim cumulative wall strips/seams; no new UV1/RGBA; every source record retained","roles":["faces","bottom","top","walls","outer_walls","hole_0...","section_sources","untouched"],"guide":"docs/extrude-section.md"},
        "extrude_perforated_region": {"operation":"extrude_perforated_region","native_capability":"extrude_perforated_region_v1","source":"one connected curved triangle/quad patch; explicit exact-count named inner rims","params":"existing represented-f32 curved-region frame/offset/scale/twist controls","selection_holes":"name, selection and required expected_count; program holes use exact min/max Edge Targets","guide":"docs/extrude-perforated-region.md"},
        "inset_perforated_surface_region": {"operation":"inset_perforated_surface_region","native_capability":"inset_perforated_surface_region_v1","source":"2..32 physical triangle/quad patch faces with separately exact-count named inner rims","params":"represented-f32 explicit direction and local tangent traced width/depth rings","guide":"docs/inset-perforated-surface-region.md"},
        "parting_cut": {"operation":"parting_cut","native_capability":"parting_cut_v1","source":"complete closed simple triangle/quad Face Target; unrelated ordinary ngons/holes retained","plane":"authored f64 normal retained; physical positive kerf_width; bounded dominant-axis plane construction","conversion":"joint source/both-results/protected/kerf feature checks plus authored L-infinity bound and strict published separation","roles":["faces","negative","positive","negative_caps","positive_caps","caps","untouched"],"guide":"docs/parting-cut.md"},
        "plane_trim": {"operation":"plane_trim","native_capability":"plane_trim_v1","source":"count-checked complete closed triangle/quad components; unrelated validated ordinary ngons/holes retained exactly","plane":"authored f64 origin and normal; positive/negative keep only","conversion":"exact rational clipping with explicit L-infinity max_rounding_error plus unchanged geometry/precision/contact guards","guide":"docs/plane-trim.md"},
        "stitch_boundary_loops": {"operation":"stitch_boundary_loops","native_capability":"stitch_boundary_loops_v1","source":"two distinct oriented manifold components with equal complete free boundary cycles","limits":{"rim_edges":[3,64],"max_displacement":[0,1000000]},"anchors":"one separately count-checked source vertex on each rim; primary owner-forward and moving owner-reverse","placement":"fixed primary IDs/coordinates; exact authored f64 squared displacement bound, no inferred match or bridge","guide":"docs/stitch-boundary-loops.md"},
        "mirror_weld": {"operation":"mirror_weld","native_capability":"mirror_weld_v1","source":"one complete half component and exact boundary seam cycle","plane":"axis x/y/z and authored f64 offset; no seam projection/tolerance","guide":"docs/mirror-weld.md"},
        "edge_path_sweep": {"operation":"edge_path_sweep","native_capability":"edge_path_sweep_v1","source":"ordered source boundary edges; explicit singleton vertex anchors; no guide resampling","limits":{"open_edges":[1,63],"closed_edges":[3,64],"section_points":[3,32]},"guide":"docs/edge-path-sweep.md"},
        "character_modeling": {
            "cyclic_quad_row": {"operation":"profile_quad_row","opt_in":"cyclic seam_anchor, direction_anchor and ordering_tolerance; omit start_anchor","native_capability":"cyclic_profile_quad_row_v1","scope":"periodic frozen-circumference physical rail profile, explicit pins and wrapped taper; at most32 movable vertices; all topology/attributes preserved"},
            "mutation_operations": ["bevel_quad_chain_controlled", "bevel_quad_corner", "inset_surface_region", "inset_perforated_surface_region", "bevel_quad_chain", "subdivision_curve_brush", "subdivision_contour_spacing", "subdivision_joint_fit", "subdivision_constrained_fair", "extrude_normal_region", "extrude_curved_region", "quad_region_inset", "inset_curved_region", "fit_loop_curve", "fit_edge_chain", "fit_patch_boundary", "quad_patch_replace", "quad_inset_band", "quad_strip_remove", "partial_quad_strip_remove", "solved_partial_quad_strip_remove", "partial_quad_strip_insert", "solved_partial_quad_strip_insert", "solved_quad_strip_insert", "profile_quad_row", "subdivision_directional_handles", "subdivision_frame_fit", "subdivision_view_contour_fit", "subdivision_surface_handles", "subdivision_contour_fit", "subdivision_patch_fit", "subdivision_patch_fair", "surface_offset_band", "irregular_quad_fill", "guided_irregular_quad_fill", "adaptive_quad_bridge", "remesh_density", "volume_arap", "character_shape", "quad_rotate_edge", "quad_pole_relocate", "quad_pole_route", "retopo_draw_quad", "retopo_extrude_quad", "retopo_relax", "surface_trace", "curve_sculpt", "arap_deform", "quad_junction", "solved_quad_junction", "retopo_strip", "retopo_bridge", "retopo_patch", "remesh_triangles"],
            "derived_commands": ["character", "character_surface"],
            "subdivision_surface_read_only": ["inspect_subdivision_curve_brush", "inspect_subdivision_contour_spacing", "inspect_subdivision_joint_fit", "inspect_subdivision_constrained_fair", "sample_subdivision_frames", "inspect_subdivision_directional_handles", "inspect_subdivision_frame_fit", "inspect_subdivision_view_contour_fit", "sample_subdivision_surface", "inspect_subdivision_surface_handles", "inspect_subdivision_contour_fit", "inspect_subdivision_patch_fit"],
            "state": "native cage/program plus explicit revision-scoped character definition and multires hierarchy JSON",
            "execution": "configured recipe executor for mesh edits; explicitly CPU derived subdivision, detail, skinning and export"
        },
        "protocol_schema": 1,
        "backend": backend.backend_name(),
        "adapter": backend.adapter_info(),
        "document_capabilities": document.capabilities(),
        "composable_solids": composable,
        "modeling_primitives": modeling_primitives,
        "schema_command": "schema",
        "describe_operation_command": "describe_operation",
        "mechanical_modeling": mesh_document::schema::contracts(),
        "game_assets": {
            "contracts": mesh_document::schema::game_contracts(),
            "lod_diagnostics": {
                "preflight":"inspect_lod_feasibility",
                "assessment":"generate_lods.assessment",
                "read_only":true,
                "executor":"cpu_asset_derivation",
                "quality_scope":"sampled_not_certified",
                "missing_thresholds":"omitted checks; empty policy rejects",
                "independent_outcomes":["target_reached","geometry_valid","sampled_quality"],
                "guide":"docs/lod-diagnostics.md"
            },
            "read_commands": [
                "verify_quality_lod_export",
                "derive_quality_lod",
                "repair_mesh_quality",
                "repair_triangle_quality",
                "inspect_mesh_quality",
                "inspect_attribute_preservation",
                "get_mesh",
                "shading_frames",
                "inspect_lod_feasibility",
                "generate_lods",
                "collision_proxies",
                "assemble",
                "inspect_assembly_clearance",
                "build_collision",
                "collision_ray_cast",
                "extract_region",
                "project_surface_path",
                "inspect_projection",
                "inspect_surface_support",
                "inspect_surface_attachments",
                "inspect_fitted_panel",
                "uv_diagnostics",
                "assess_uv_quality",
                "pose_assembly",
                "sample_assembly_clip"
            ],
            "exports": [
                "obj",
                "glb",
                "assembly_glb",
                "articulated_glb"
            ],
            "surface_requires_empty_mesh": false,
            "execution": "CPU topology/sampling/attributes; GPU position and UV0 recipe materialization; CPU LOD/collision/export"
        },
        "full_history_checkpoint": full_history_checkpoint(),
        "current_state_checkpoint": {
            "command": "save_current", "history_policy": "current_state",
            "live_document_unchanged": true, "preserves_current_ids_and_revision": true,
            "historical_replay_retained": false, "retired_ids_reject": true,
            "checkpoint_bytes": 67108864, "native_capability": "current_state_checkpoint_v1"
        },
        "dimension_target": dimension_target(),
        "site_access": {
            "operations": ["terrain_corridor", "terrain_earthwork", "retaining_wall", "stairs"],
            "native_capability": "site_access_v1",
            "authored_controls": "f64; represented positions f32",
            "execution": "CPU planning; configured recipe executor; CPU publication validation"
        },
        "site_modeling": {
            "operations": ["terrain_grade", "terrain_footprint", "terrain_network"],
            "native_capability": "site_modeling_v1",
            "target_triangles_max": 2048,
            "authored_controls": "f64; ordinary represented mesh positions remain f32",
            "execution": "CPU exact clipping and topology planning; configured position/UV recipe executor; CPU publication validation",
            "network_scope": "one open chain or one T/Y junction; sampled circular turns and piecewise linear transverse profile"
        },
        "spherical_cap": {
            "surface": "spherical_cap",
            "native_capability": "spherical_cap_v1",
            "rim_diameter": "finite positive; rim centered at origin",
            "rise": "finite positive and at most rim_diameter / 2; apex along +Z",
            "segments": [3,64],
            "rings": [1,32],
            "face_roles": ["faces", "dome", "base"],
            "edge_roles": ["rim"],
            "vertex_roles": ["rim", "apex"],
            "authored_controls": "Scalar inputs; ordinary represented mesh positions f32",
            "execution": "CPU planning; configured recipe executor; CPU publication validation"
        },
        "quad_sphere": {
            "surface": "quad_sphere",
            "native_capability": "quad_sphere_v1",
            "divisions_per_cube_edge": [1,16],
            "face_roles": ["faces", "front", "back", "left", "right", "top", "bottom"],
            "direction_roles": {"front": "-Y", "back": "+Y", "left": "-X", "right": "+X", "top": "+Z", "bottom": "-Z"},
            "authored_controls": "Scalar f64 inputs; ordinary represented mesh positions f32",
            "execution": "CPU planning; configured recipe executor; CPU publication validation"
        },
        "rounded_box": {
            "surface": "rounded_box",
            "native_capability": "rounded_box_v1",
            "segments_per_quarter_arc": [1,16],
            "face_roles": ["faces", "top", "bottom", "side_faces", "edge_bands", "corner_patches"],
            "execution": "CPU planning; configured recipe executor; CPU publication validation"
        },
        "terrain_modeling": {
            "heightfield_divisions_per_axis": [1,32],
            "heightfield": "explicit row-major samples and diagonal; optional horizontal base; configured geometry executor",
            "terrain_strip": "bounded miter footprint clipped to selected upward single-valued terrain; vertical thickness; configured geometry executor",
            "surface_support": {"command":"inspect_surface_support","executor":"cpu_diagnostic","read_only":true,"support_points":[3,256],"target_triangles_max":2048,"sampled_scope":true}
        },
        "assembly_clearance": {
            "command": "inspect_assembly_clearance",
            "executor": "cpu_diagnostic",
            "read_only": true,
            "max_pairs": mesh_model::assembly_clearance::MAX_PAIRS,
            "max_triangles_per_part": mesh_model::assembly_clearance::MAX_TRIANGLES_PER_PART,
            "max_triangle_pairs": mesh_model::assembly_clearance::MAX_TRIANGLE_PAIRS,
            "max_containment_work": mesh_model::assembly_clearance::MAX_CONTAINMENT_WORK,
            "distance_approximate": true,
            "native_capability_required": false
        },
        "closed_features": {
            "closed_path_feature": "cyclic constant-width miter grooves/ribs with independently editable retained islands; 3..32 samples",
            "edge_flange": "shared-topology rectangular ears on one straight support edge and orthogonal incident side",
            "feature_pattern": "atomic local pocket/pad/open-path repetitions; linear/radial/explicit placements; 1..32 requested instances subject to16hole support limit",
            "native_capability": "closed_features_v1"
        },
        "component_selections": {
            "commands": ["define_component", "remove_component"],
            "program_action": "define_component",
            "program_source": "component",
            "maximum_definitions": 128,
            "semantics": "Live edge-connected face component from an output/query seed; resolve and enforce seed/component counts against current topology after edits; no recursive component seeds"
        },
        "operations": operation_names(),
        "task_discovery": crate::agent_api::task_catalog(),
        "precise_only_operations": precise_only_operations,
        "queries": [
            "vertex_bounds",
            "edge_loop",
            "edge_ring",
            "edge_bounds",
            "normal",
            "material",
            "connected_faces",
            "boundary_loops",
            "sharp_edges",
            "face_bounds",
            "verify_export",
            "measure_geometry",
            "ray_cast",
            "nearest",
            "intersections"
        ],
        "imports": [
            "obj"
        ],
        "shell_finishing": {
            "shell_holed_sheet": {"operation":"shell_holed_sheet","native_capability":"shell_holed_sheet_v1","source":"complete open sheets retaining logical named holes","controls":"existing f32 shell thickness/rim profile","roles":["front","back","rim","faces","hole_rims","hole_rims.NAME","other_rims","untouched"],"guide":"docs/shell-holed-sheet.md"},
            "shell_finish": "complete open sheets; inward thickness, straight/chamfer/round rims including apertures; attribute preservation; bounded and fully validated",
            "solidify": "legacy geometry and UV0 charts retained; optional UV1/colors transferred",
            "multi_sweep_holes": "0..16 named profile holes; shared transported rings, annular caps and inward bore walls; sampled cross-section thickness only",
            "curve_repeat": "2..257 polyline samples, 1..16 NEW copies by count or spacing; anchor, margins, fixed or transported orientation; no implicit weld"
        },
        "fitted_panels": {
            "fitted_panel": "atomic complete open sheet fitting; explicit projection and normals; same-normal thickness; sampled clearance plus independently certified minimum represented-triangle separation; full document intersections",
            "inspect_fitted_panel": "read-only candidate validation; source to hit contacts, near/far positions, achieved offsets, bounds and whole-panel separation bounds"
        },
        "logical_face_normals": {
            "normal_policy":"logical_face","native_capability":"logical_face_normals_v1",
            "operations":["conform_surface","surface_attach","fitted_panel"],
            "read_only_inspection":"inspect_projection","asset_sources":["surface patterns","surface sockets","embedded ordinary parts"],
            "semantics":"normalized oriented area of the entire represented polygon boundary including holes, independent of shading; existing accepted warped polygons retain aggregate orientation and are not reinterpreted as planar",
            "ambiguity":"existing selected-policy feature disagreement and Reject/Canonical attribution remain unchanged",
            "witnesses":"face/triangle hit and normal attribution stay revision-scoped; the logical normal uses more than the normal triangle's three vertices"
        },
        "surface_detailing": {
            "surface_region": "connected curved disk cap and border; bounded tangent-travel inset and area-weighted normal depth",
            "surface_cut": "directional convex closed-loop cut on single-valued curved patch",
            "conform_surface": "explicit hit-triangle or interpolated split normal; reject or canonical ambiguity policy; inspect_projection diagnostics",
            "multi_sweep": "1..16 cubic spans with aligned endpoint tangents sharing rings; arbitrary simple closed outer profile with optional named holes, cubic scale/twist, explicit sampling"
        },
        "curved_hard_surface": {
            "subdivision": "Explicit semi-sharp pass, normalized sharpness and decay; legacy binary subdivision unchanged",
            "lattice": "Bounded Bernstein cage, absolute control points, conservative injectivity check",
            "conform": "Independent target mesh or named target face selection, nearest/directional projection with explicit distance/offset/miss policy",
            "prismatic_bevel": "1..32 endpoint-disjoint convex or concave edges on nonconvex prismatic neighborhoods; perpendicular planar end caps including holes; no selected-edge junctions",
            "local_bevel": "Connected edge network on a closed convex component; circular strips and convex miter junctions",
            "uv": "Pinned conformal charts, seam stitching and explicit-density atlas packing; bounded and reject invalid charts"
        },
        "solid_tools": {
            "loft": "2..32 explicit positioned matching profiles; named holes; fixed-diagonal quad strips",
            "repetition": "complete components; counts include original; no implicit welding; 1..16 instances",
            "boolean": "union/difference/intersection; two closed outward convex polyhedra; exact rational clipping then f32 reconstruction",
            "subdivision": "one Catmull-Clark pass on complete components; boundary masks; crease exactly 0 or 1; repeated steps for further refinement",
            "execution": "CPU planning/clipping and Boolean program scratch-operand construction; GPU recipes construct published mesh; full readback validation"
        },
        "quad_modeling": {
            "curved_loop_cut_reprofile": "explicit shape change: actual source-edge interpolation, explicit zero_two child quads; bounded fold/orientation checks; UV0/UV1/colors and crease/seam descendants",
            "curved_edge_slide": "explicit rail deformation on declared quad surfaces; fixed corner attributes and diagonals; bounded fold/orientation checks",
            "quads": "planar by default; explicit zero_two/one_three diagonal enables bounded nonplanar quads",
            "loop_cut": "single seed edge through planar quad strip; factor in (0,1)",
            "edge_slide": "explicit model rails; selection/program direction must resolve exactly one neighbor per vertex",
            "dissolve": "unprotected disjoint coplanar face pairs with compatible UV/material/shading",
            "shading": "flat/smooth with derived split corner normals; crease > 0 splits smoothing",
            "bevel_profile": "one convex prismatic edge; arbitrary supported convex angle; circular profile; 1..16 segments"
        },
        "primitive_constructors": {
            "axis": "centered_z",
            "shapes": [
                "sphere",
                "cone",
                "frustum",
                "torus",
                "capsule"
            ],
            "execution": "host sampled profile/revolve constants; GPU literal construction",
            "capsule_height": "cylinder_height + 2*radius",
            "torus": "major_radius > minor_radius > 0"
        },
        "sweep": {
            "profile": "isolated_xy_z0_face_with_named_holes",
            "path": "2_to_64_explicit_open_polyline_points",
            "frames": "angle_bisector_tangents_parallel_transport",
            "initial_up": "projected_to_initial_tangent_plane",
            "twist": "arc_length_distributed_degrees_max_90_per_interval",
            "caps": "closed_with_profile_holes",
            "sides": "triangulated_panels",
            "sampling": "explicit_no_resampling_or_miter",
            "wall_thickness": "defined_at_sampled_cross_sections; varies_between_bent_or_twisted_sections"
        },
        "profiles": {
            "plane": "xy",
            "shapes": [
                "rectangle",
                "circle",
                "polygon",
                "rounded_rectangle",
                "superellipse",
                "slot",
                "regular_polygon"
            ],
            "superellipse": {"segments":"4_to_64_divisible_by_four","exponent":"2_to_8","dimensions":"positive_full_width_and_height","native_capability":"superellipse_profiles_v1"},
            "circle_representation": "regular_inscribed_polygon",
            "holes": "named_nonintersecting_strictly_interior_boundaries",
            "extrusion": "isolated_face_positive_height_along_normal",
            "obj_hole_caps": "triangulated_with_corner_uvs_and_materials"
        },
        "revolve": {
            "source": "isolated_planar_single_boundary_face",
            "axis": "explicit_origin_and_direction_in_profile_plane",
            "angle_degrees": "positive_up_to_360",
            "full_turn": "welded_seam",
            "partial_turn": "closed_start_and_end_caps",
            "axis_contact": "shared_exact_axis_vertices_without_degenerate_faces",
            "crossing_axis": "rejected",
            "representation": "sampled_polygonal_surface",
            "surface_roles": "surfaces.edge_i_in_source_face_corner_order"
        },
        "program": {
            "version": 1,
            "commands": [
                "define_program",
                "set_parameters",
                "replace_program",
                "bake_program"
            ],
            "max_steps": mesh_document::program::MAX_STEPS,
            "max_parameters": mesh_document::program::MAX_PARAMETERS,
            "generated_ids": "fresh_per_regeneration",
            "references": "ordered_named_outputs_count_checked_queries_or_live_components",
            "evaluation": "full_replay_from_immutable_base"
        },
        "query_arithmetic": "approximate_f64_with_explicit_fallback_flag",
        "intersection_arithmetic": "exact_for_represented_f32_input",
        "import_repair": [
            "reject",
            "weld_exact"
        ],
        "max_input_bytes": MAX_LINE,
        "max_pending_previews": MAX_PENDING,
        "local_parts": crate::local_parts_session::metadata(false),
        "agent_workflow": agent_workflow,
        "execution": "CPU logical planning and triangulation; GPU construction; readback and CPU validation. Reference execution only when explicitly requested.",
        "limits": limits
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn curved_operations_are_discoverable_in_the_typed_catalog() {
        let names = super::operation_names();
        for kind in ["inset_surface_region", "bevel_quad_chain"] {
            assert_eq!(names.iter().filter(|name| name.as_str() == kind).count(), 1);
        }
    }
}

/// Ordinary, immutable, explicitly policy-gated UV assessment.
pub(crate) fn uv_quality() -> Value {
    json!({"command":"assess_uv_quality","read_only":true,"document_changed":false,"executor":"cpu-uv-quality","requires_ordinary_session":true,"revision_guard":"expected_revision checked before token lookup and named face selection resolution; prepared token base revision must match current revision","selection":"named faces resolved in selected current or prepared content","prepared_candidate":"optional token selects exact retained ordinary prepared content; response echoes token and candidate_scope:prepared; omitted token preserves current-document response","options":"explicit channel, texture_size and nonempty limits; hotspot_limit defaults to 16","missing_thresholds":"omitted checks; empty policy rejects","policy":"all supplied limits must pass","source_attributes":"unchanged; missing requested UV channels reject","history":"unchanged","request_ledger":"unchanged","guide":"docs/uv-quality.md"})
}
