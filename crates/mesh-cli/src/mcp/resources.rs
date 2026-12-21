//! Read-only MCP resources exposing session state, capabilities, and workflow guidance.
use crate::{
    Result, Session,
    protocol::{CapabilitiesDetail, Request, ResponseDetail},
};
use serde_json::{Value, json};

pub(crate) struct ResourceContent {
    pub uri: String,
    pub mime_type: &'static str,
    pub text: String,
}

const WORKFLOW_DOCS: &str = "\
# Geometry Kernel MCP Workflow Guide

## High-Level Flat Modeling Verbs (Start Here!)
Use these zero-friction, LLM-native verbs for everyday CAD & polygon modeling (all support `prepare_only: true`, `output_prefix`, and atomic rollback):
1. **`select_geometry`**: Select faces by `normal` + `min_dot` into a named selection and immediately see `matched_count` and `entity_kind`.
2. **`extrude_faces`**: Extrude a named selection (`target`, auto-prefixed with `$`) or explicit `faces` by `offset: [dx,dy,dz]` OR signed `distance` along the average unit normal.
3. **`inset_faces`**: Inset a face or planar region by `distance`, with optional `depth` (+boss / -pocket) chained atomically in one transaction.
4. **`bevel_edges`**: Chamfer (`segments: 1` via `connected_bevel` or automatic `planar_cap_chamfer` on rounded-rectangle, circular, and tessellated-arc perimeters) or round-bevel (`segments: 2..=16` via `rounded_bevel`) named edge/face selections or `'all'` sharp edges.
5. **`boolean_op`**: Exact solid `union`, `difference`, or `intersection` with a single primitive `tool` OR a batched `tools` array (1..=32 primitives). Automatically converts declared quad surfaces from `loft_sections`/`revolve_profile`/`sweep_profile` to planar triangles in the same atomic transaction; disjoint tools merge automatically into one single-pass (or bounded chunked) `BooleanSolid`, while overlapping tools fall back to sequential atomic passes.
6. **`sketch_extrude`**: Extrude a 2D `outer` profile (`rectangle`, `circle`, `rounded_rectangle`, `polygon`) with optional named `holes` along any `(plane_origin, plane_normal)` into a watertight solid.
7. **`transform_or_pattern`**: `translate`, `rotate`, `scale`, `mirror`, `linear_array`, or `radial_array` across the entire mesh or a named `target`.
8. **`subdivide_or_smooth`**: Run `1..=4` chained Catmull-Clark subdivision passes in one atomic transaction.
9. **`revolve_profile`**: Revolve an ordered 2D `(radius, z)` contour around the +Z axis through `axis_origin` by `angle_deg` (default 360) with `segments` (3..=64).
10. **`loft_sections`**: Loft across 2..=32 ordered 2D cross-sections positioned by `(origin, normal, rotation_deg)` with optional `capped` (default true) and automatic vertex-count resampling. Also supports `mode: 'nurbs_surface'` (rational tensor-product NURBS surface + optional `thickness`), `mode: 'coons_patch'` (bilinear transfinite patch from 4 boundary curves), and `mode: 'bridge_unmatched'` (arc-length minimum-twist bridging across mismatched vertex counts).
11. **`sweep_profile`**: Sweep a 2D `profile` along an open or `closed` 3D polyline `path` with twist-free frame transport and optional `capped` ends. Set `mode: 'bishop_3d'` for exact Rotation-Minimizing Bishop 3D frame sweeps up to `1024` stations with `scale_curve`, `twist_curve_rad`, and `miter_clamp`.
12. **`shell_solid`**: Hollow out a solid or thicken an open sheet to wall `thickness` (`inward`, `outward`, or `centered`), optionally removing `open_faces` (e.g. `'$top'`) first in one atomic transaction.
13. **`plane_cut`**: Slice the active solid with a plane `(origin, normal)`, keeping `'negative'` or `'positive'` and optionally capping (`cap: true`, `cap_material`).
14. **`assign_material`**: Register a named PBR material (`base_color`, `metallic`, `roughness`, `emissive`, `alpha_mode`, textures) on the session and atomically assign its slot to `'all'`, a `'$role'`/selection, or explicit `faces`.
15. **`unwrap_and_pack_uvs`**: Generate and pack clean UV0 layouts via `'smart'` (angle-based unwrap + pack with `angle_limit_deg`, `margin`, `texel_density`, `texture_size`), `'box'`, `'planar'`, `'cylindrical'`, `'conformal'`, or `'pack_only'`, returning a `uv_report` on commit.
16. **`generate_lods`**: Derive a decreasing chain of simplified LOD meshes (`ratios` or `targets`, via `'qem'`, `'quad_aware'`, or `'midpoint'`), automatically preserving normalized 4-bone skin weights via `simplify_skinned_mesh` when rigged (`preserve_skin`, default `true`), assess distance and normal error against the source, and cache them on the session.
17. **`build_collision_hull`**: Fit physics collision proxies (`'convex_hull'`, `'box'`, `'obb'`, `'capsule'`, `'compound_convex'`, or clipped-mesh volumetric `'vhacd'`) to the active mesh and cache them on the session (with optional `append: true`).
18. **`deform_mesh`**: Apply atomic 3D deformations (`'bend'`, `'twist'`, `'taper'` along `'x'`|`'y'`|`'z'`, `'spherize'`, `'shrink_fatten'`, or `'lattice'`) with automatic bounding-box defaults and optional `auto_triangulate: true`.
19. **`set_auto_smooth`**: Set smooth shading on target faces and automatically mark hard edges above `angle_deg` (default `35.0`) sharp while keeping softer edges smooth, preserving existing UV seams.
20. **`bake_pbr_maps`**: Bake procedural or high-to-low tangent-space normal, ambient occlusion (`baked_ao.png`), and curvature (`baked_curvature.png`) PNG maps up to `4096px` with optional `ssaa_2x2: true` into the session's embedded texture cache, optionally auto-attaching AO and normal maps to session materials and writing PNGs to `output_dir`. Supports `action='capture_high_poly'` (persisted across `undo_redo`) + `use_high_poly=true` (or `high_poly_checkpoint` pointing to a `.gbin` file, with optional `cage_distance` and `max_ray_distance`), and `action='clear_high_poly'`.
21. **`build_architecture`**: Construct architectural solids (`'wall'` with optional door/window `openings`, `'stairs'`, two-flight `'stair_flights'`, or `'roof'` in `'gable'`|`'shed'`|`'hip'` styles with optional `joined_wings`).
22. **`build_foliage`**: Construct procedural botanical geometry (`'tree_fork'` planar Y-branch network, `'leaf'` blade, `'frond'` with paired/alternating leaflets, `'rosette'` cluster, or `'root_flare'` buttress).
23. **`build_terrain`**: Create a `'heightfield'` (`'flat'`|`'rolling_hills'`|`'ridge'`|`'valley'` or explicit `heights`) or edit upward-facing terrain with `'strip'`, `'grade'`, `'corridor'`, or `'footprint'`.
24. **`sculpt_stroke`**: Apply organic sculpting brush strokes (`'inflate'`, `'deflate'`, `'grab'`, `'crease'`, `'pinch'`, `'flatten'`, `'smooth'`) along a 1..=64-point 3D `stroke` with `radius`, `strength`, `falloff`, and optional `'x'`|`'y'`|`'z'` `symmetry`, automatically triangulating affected n-gons/holed faces in the same transaction.
25. **`sculpt_noise`**: Apply procedural 3D surface relief (`'fbm'`, `'ridged'`, `'voronoi'`, or `'rock_facet'`) along vertex normals with `amplitude`, `frequency`, `octaves`, `lacunarity`, `gain`, `seed`, optional `symmetry`, and optional spherical mask (`center` + `radius`).
26. **`reshape_arap`**: Smoothly reshape organic or stylized forms via As-Rigid-As-Possible deformation using declarative `pin_region` and `handle_region` (`'half_space'`, `'sphere'`, or `'selection'`), `offset`, `rotation_deg`, optional `center` (defaults to handle centroid), and optional `preserve_volume: true`.
27. **`assemble_parts`**: Assemble 1..=32 named parts (`source: 'current'|'checkpoint'|'primitive'`) into 1..=64 placed instances with `translation`, `rotation_deg`, or `mate_above`/`mate_below` stacking, exact pairwise clearance checks, and GLB/3MF/MOLDPAK1/atlas export (`action='assemble'`), OR edit the document's transactional multi-object `SceneGraph` (`action: 'upsert_node'|'remove_node'|'apply_mate'|'list_nodes'` supporting `face_to_face`, `coaxial`, and `snap_to_surface` mates with atomic `Undo`/`Redo` and `GEOMBIN1` persistence).
28. **`import_mesh`**: Import an external `.obj`, `.stl` (binary or ASCII), `.3mf`, or `.glb` mesh from `path` (up to 32 MiB) or inline UTF-8 `text` (`format: 'auto'|'obj'|'stl'|'3mf'|'glb'`), with optional `replace`, `auto_repair`, `weld_epsilon`, `remove_degenerates`, `fix_winding`, `fill_holes`, `max_hole_edges`, `scale`, `center_origin`, and `include_auxiliary_nodes`, losslessly roundtripping glTF PBR materials, embedded PNG textures, skeletal skins (bones + weights), animation clips, and morph targets into the session and committing atomically with undo/redo.
29. **`repair_mesh`**: Deterministically repair the active mesh (`weld_epsilon`, `remove_degenerates`, `fix_winding`, `fill_holes`, `max_hole_edges`), supporting non-mutating diagnostics via `dry_run: true` or atomic transaction commits with full undo/redo.
30. **`character_sculpt`**: Organic character & asset sculpting: parametric humanoid/quadruped base meshes (`'build_character_base'`), watertight smooth-blended SDF sculpting (`'sdf_sculpt'`), quad-dominant retopology with weight retransfer (`'quad_retopo'`), zero-poke-through garment shells (`'extract_garment_shell'`), surface-snapped hair/beard/fur (`'add_hair'`), and multi-part skinned character composition + PBR atlasing (`'compose_character'`).
31. **`rig_and_skin`**: Skeleton rigging & skinning: preset or custom-bone `'auto_rig'` (`'biped'`, `'hero_biped'`, `'spine_chain'`, `'hinge'` with `binding: 'euclidean'|'voxel_heat'` geodesic diffusion), `'smooth_weights'`, `'transfer_weights'`, rigid armor/helmet `'attach_rigid'`, `'mirror_weights'`, attachment `'add_socket'`, per-bone `'fit_ragdoll'`, `'inspect_rig'` (or `'inspect'`), `'export_skinned_glb'`, `'export_skinned_moldpack'`, and `'clear'`.
32. **`animate_character`**: Skeletal animation, posing & physics: `'test_pose'` deformation diagnostics, custom STEP `'add_clip'`, procedural `'add_procedural_clip'`, SLERP `'blend_clips'`, cross-skeleton `'retarget_clip'`, `'extract_root_motion'`, analytic `'solve_two_bone_ik'`, multi-bone joint-limited `'solve_fabrik_ik'`, and secondary-motion `'bake_spring_chain'`.
33. **`morph_character`**: Facial & deformation blendshapes: procedural (including 7 facial presets) or sparse `'add_morph_target'`, X-symmetry `'mirror_morph'`, and `'test_morph'` evaluation.
34. **`build_scene`**: Compose instanced multi-asset scenes from 1..=64 reusable prototypes (`source: 'current'|'checkpoint'|'primitive'|'heightfield'` with optional inline PBR `material`), explicit `placements`, `exclusion_zones`, 0..=16 procedural Poisson-disk `scatters`, optional world-compiler baking (`bake_navmesh`, `bake_trimesh_bvh`, `bake_chunk_hlod`, emitting `MOLDPAK_FLAG_WORLD_PHYSICS_NAV` in `.moldpack`), and verified instanced GLB or indexed `MOLDPAK1` export.
35. **`synthesize_material`**: Synthesize full procedural PBR texture sets (albedo, metallic-roughness, tangent-space normal, ambient occlusion, and optional emissive PNGs) onto UV0 from presets (`'painted_metal'`, `'brushed_metal'`, `'weathered_stone'`, `'wood_grain'`, `'concrete'`, `'scifi_panel'`), multi-zone `character_preset` painting, OR a custom composable `material_graph` DAG up to `4096px` with `auto_unwrap`, rig preservation, and transactional session texture embedding.
36. **`remesh_mesh`**: Deterministically re-triangulate the active mesh via isotropic Botsch-Kobbelt remeshing or `mode: 'voxel_shrinkwrap'` (watertight voxel SDF shrinkwrap with optional `offset` and `shell_thickness`), with full undo/redo support.

## Standard Agent Modeling Loop
1. **Build, Sketch, Sweep, Import, or World-Build** (`build_primitive`, `sketch_extrude`, `revolve_profile`, `loft_sections`, `sweep_profile`, `build_architecture`, `build_foliage`, `build_terrain`, `character_sculpt`, `import_mesh`): Create a starting solid, revolved lathe part, lofted duct, swept rail, architectural element/modular kit, foliage/alpha cards, terrain/tiled heightfield, organic character base/SDF sculpt, or import an external OBJ/STL/3MF/GLB asset (including skinned/morphed/animated/textured GLBs).
2. **Edit & Remesh with Flat Verbs** (`select_geometry`, `extrude_faces`, `inset_faces`, `bevel_edges`, `boolean_op`, `shell_solid`, `plane_cut`, `transform_or_pattern`, `subdivide_or_smooth`, `remesh_mesh`, `repair_mesh`, `deform_mesh`, `sculpt_stroke`, `sculpt_noise`, `reshape_arap`, `assign_material`, `synthesize_material`, `set_auto_smooth`, `unwrap_and_pack_uvs`, `bake_pbr_maps`): Pass `prepare_only: true` on compiled verbs to stage into a preview token before publishing.
3. **Rig, Animate & Morph** (`rig_and_skin`, `animate_character`, `morph_character`): Auto-rig, transfer weights, attach rigid armor, add sockets/ragdoll, author/blend/spring-bake animation clips, and add/mirror/test facial & body morph targets—all tracked transactionally with undo/redo and `GEOMBIN1` v3 checkpoints.
4. **Visual Verify** (`render_preview`): Render a PNG (`three_quarter`, `front`, `back`, `left`, `right`, `top`, `bottom`, 2x2 `quad_sheet`, 4-panel `character_turnaround`, 2x2 `expression_sheet`, or 2x2 `pose_sheet`, with `aa`, `ao`, `perspective`, `section_plane`, `wireframe`, `annotate`, `labels`, `shading: clay|normals|material|vcolor`) of either the published scene, a prepared `token`, or cached `scene`/`assembly`.
5. **Explore Variants in Parallel** (`explore_variants`): Evaluate 2..=8 variants using flat `steps` (including `build_primitive`, `mirror_weld`, `remesh_mesh`, `assign_material`, `generate_lods`, `build_collision_hull`), `set_parameters`, or raw `commands` in one call, get a labeled PASS/FAIL comparison grid PNG, inspect with `render_preview(token=..., shading='material')`, and commit the winning `token` atomically.
6. **Commit, Discard, or Undo** (`commit_edit`, `discard_edit`, `undo_redo`): Publish verified candidates, discard rejected trials, or step history (atomically reverting/restoring geometry, materials, embedded textures, LODs, colliders, rigs, clips, morphs, ragdolls, and sockets).
7. **Inspect & Discover Advanced Ops** (`inspect_scene`, `discover_operations`, `describe_tool_contract`, `apply_operations`, `prepare_edit`, `define_or_edit_program`): Drop down to full parametric programs or specialized domain operations whenever needed.
8. **Measure & Quality Check** (`measure_geometry`, `check_quality`): Run exact intersections, ray casts, nearest queries, lossless measurement specs, preflight, mesh/UV quality, LOD feasibility, export verification, or `character_audit`.
9. **Export / Checkpoint** (`export_mesh`, `assemble_parts`): Save/load native JSON or deduplicated `GEOMBIN1` v3 binary checkpoints (`save_binary`/`load_binary`, preserving full geometry + materials + embedded PNGs + LODs + colliders + rigs + ragdolls + sockets), or export OBJ, STL, 3MF, bundled GLB, or `MOLDPAK1` (`export_moldpack`).
10. **Precision Bridge** (`manage_asset_or_precise`): Enter `precise` f64 mode (with optional `auto_bake: true`) and return to ordinary f32 mode via `action: 'quantize_to_standard'`.

## Revision Safety & Error Recovery
- Mutating commands are guarded by `expected_revision` and atomic: rejected edits never modify published state.
- On tool error (`isError: true`), inspect the structured JSON payload containing `diagnostic`, `recovery_hint`, `session_mode`, `document_id`, `revision`, and `pending_tokens`.
- For multi-part assemblies or f64 precise geometry, switch namespaces via `manage_asset_or_precise`.
- For any specialized JSONL request not directly exposed, use `kernel_raw`.
";

pub(crate) fn definitions() -> Value {
    json!([
        {
            "uri": "geometry://session/status",
            "name": "Session Status",
            "description": "Compact active session state (ordinary, asset, or precise), document_id, revision, mesh counts, pending preview tokens, and active live viewport URL when enabled.",
            "mimeType": "application/json"
        },
        {
            "uri": "geometry://session/capabilities",
            "name": "Core v2 Capabilities",
            "description": "Compact Agent Kernel v2 catalog of canonical core_v2 operations, domain packs, and discovery entry points.",
            "mimeType": "application/json"
        },
        {
            "uri": "geometry://session/program",
            "name": "Active Program",
            "description": "Compact summary of the active parametric program, parameters, and step list.",
            "mimeType": "application/json"
        },
        {
            "uri": "geometry://session/history",
            "name": "Session History",
            "description": "Document revision history, undo/redo cursor, and availability flags.",
            "mimeType": "application/json"
        },
        {
            "uri": "geometry://docs/workflow",
            "name": "Modeling Workflow Guide",
            "description": "Concise reference for discover -> prepare -> render_preview -> commit -> verify workflows.",
            "mimeType": "text/markdown"
        }
    ])
}

pub(crate) fn read(
    session: &mut Session,
    uri: &str,
    live_url: Option<&str>,
) -> Result<ResourceContent> {
    match uri {
        "geometry://session/status" => {
            let status = match session.session_mode() {
                "asset" => session.execute(Request::AssetInspect {
                    detail: ResponseDetail::Compact,
                })?,
                "precise" => session.execute(Request::PreciseInspect {})?,
                _ => session.execute(Request::Inspect {
                    detail: ResponseDetail::Compact,
                })?,
            };
            let mut payload = json!({
                "session_mode": session.session_mode(),
                "document_id": session.active_document_id(),
                "revision": session.active_revision(),
                "pending_tokens": session.pending_tokens(),
                "status": status,
            });
            if let Some(url) = live_url {
                payload["live_url"] = json!(url);
            }
            Ok(ResourceContent {
                uri: uri.to_owned(),
                mime_type: "application/json",
                text: serde_json::to_string_pretty(&payload)?,
            })
        }
        "geometry://session/capabilities" => {
            let caps = session.execute(Request::Capabilities {
                detail: CapabilitiesDetail::CoreV2,
            })?;
            Ok(ResourceContent {
                uri: uri.to_owned(),
                mime_type: "application/json",
                text: serde_json::to_string_pretty(&caps)?,
            })
        }
        "geometry://session/program" => {
            let payload = if session.session_mode() == "ordinary" {
                session.execute(Request::InspectProgram {
                    expected_document_id: session.active_document_id(),
                    expected_revision: session.active_revision(),
                    detail: ResponseDetail::Compact,
                })?
            } else {
                json!({
                    "session_mode": session.session_mode(),
                    "document_id": session.active_document_id(),
                    "revision": session.active_revision(),
                    "program": Value::Null,
                    "note": "In asset mode use inspect_scene(view='program', part=...) to inspect a part program; precise mode does not use ordinary programs."
                })
            };
            Ok(ResourceContent {
                uri: uri.to_owned(),
                mime_type: "application/json",
                text: serde_json::to_string_pretty(&payload)?,
            })
        }
        "geometry://session/history" => {
            let payload = if session.session_mode() == "ordinary" {
                session.execute(Request::History {})?
            } else {
                let status = match session.session_mode() {
                    "asset" => session.execute(Request::AssetInspect {
                        detail: ResponseDetail::Compact,
                    })?,
                    _ => session.execute(Request::PreciseInspect {})?,
                };
                json!({
                    "session_mode": session.session_mode(),
                    "document_id": session.active_document_id(),
                    "revision": session.active_revision(),
                    "can_undo": status.get("can_undo").cloned().unwrap_or(Value::Null),
                    "can_redo": status.get("can_redo").cloned().unwrap_or(Value::Null),
                })
            };
            Ok(ResourceContent {
                uri: uri.to_owned(),
                mime_type: "application/json",
                text: serde_json::to_string_pretty(&payload)?,
            })
        }
        "geometry://docs/workflow" => Ok(ResourceContent {
            uri: uri.to_owned(),
            mime_type: "text/markdown",
            text: WORKFLOW_DOCS.to_owned(),
        }),
        _ => Err(format!("unknown resource URI: {uri}").into()),
    }
}
