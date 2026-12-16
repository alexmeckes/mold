//! Discoverable input shapes and explicit semantic contracts for API clients.
//! Schemas describe syntax; planning still checks geometry, bounds and topology.
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::OnceLock,
};

/// The wire names of all direct operations, derived from the serde-backed schema.
pub fn operation_names() -> Vec<String> {
    let schema = serde_json::to_value(schemars::schema_for!(mesh_model::Operation))
        .expect("operation schema serializes");
    variants(&schema)
        .map(|variant| variant_name(variant).to_owned())
        .collect()
}

#[derive(Debug, thiserror::Error)]
#[error("unknown operation {operation:?}")]
pub struct UnknownOperation {
    pub operation: String,
}

// Full discovery shares a fixed set of immutable source trees. Compact discovery
// does not call these helpers; focused responses still clone only reachable defs.
fn full_operation_source() -> &'static Value {
    static SOURCE: OnceLock<Value> = OnceLock::new();
    SOURCE.get_or_init(|| {
        serde_json::to_value(schemars::schema_for!(mesh_model::Operation))
            .expect("operation schema serializes")
    })
}
fn full_selection_source() -> &'static Value {
    static SOURCE: OnceLock<Value> = OnceLock::new();
    SOURCE.get_or_init(|| {
        serde_json::to_value(schemars::schema_for!(crate::SelectionOperation))
            .expect("selection operation schema serializes")
    })
}
fn full_action_source() -> &'static Value {
    static SOURCE: OnceLock<Value> = OnceLock::new();
    SOURCE.get_or_init(|| {
        serde_json::to_value(schemars::schema_for!(crate::program::Action)).expect("action schema")
    })
}
fn full_edit_source() -> &'static Value {
    static SOURCE: OnceLock<Value> = OnceLock::new();
    SOURCE.get_or_init(|| {
        serde_json::to_value(schemars::schema_for!(crate::program::Edit)).expect("edit schema")
    })
}

/// A focused semantic contract and independently usable input schemas.
/// A null selection schema means the direct operation has no same-named selection form.
pub fn describe_operation(operation: &str) -> Result<Value, UnknownOperation> {
    if let Some(contract) = program_resource_contract(operation) {
        let action_schema = focused_variant(full_action_source(), operation);
        let edit_schema = focused_variant(full_edit_source(), operation);
        let examples = if action_schema.is_some() {
            json!({"program_action": contract["example"]})
        } else {
            json!({"program_edit": contract["example"]})
        };
        return Ok(json!({
            "schema_version": 1, "operation": operation,
            "contract": contract,
            "schemas": {"operation": null, "selection_operation": null, "program_edit": edit_schema,
                "program_action": action_schema},
            "examples": examples,
            "program_usage": if matches!(operation, "separable_height_grid" | "plane_capped_profile") { "Ordinary Program constructor action only, with controls inside params; lowers to IndexedSurface and retains its named output conventions. Not a direct operation, selection edit or precise feature." } else { "Program-only form. An edit belongs inside an edit action with a count-checked target. Definitions use their step name; consumers resolve earlier definitions in the same lexical program/body scope." }
        }));
    }
    let direct =
        focused_variant(full_operation_source(), operation).ok_or_else(|| UnknownOperation {
            operation: operation.to_owned(),
        })?;
    let selection = full_selection_source();
    let contracts = contracts_source();
    let edit = full_edit_source();
    let action = full_action_source();
    Ok(json!({
        "schema_version": 1,
        "operation": operation,
        "contract": contracts[operation],
        "schemas": {
            "operation": direct,
            "selection_operation": focused_variant(selection, operation),
            "program_edit": focused_variant(edit, operation),
            "program_action": focused_variant(action, operation)
        },
        "examples": {"direct_operation": contracts[operation]["example"]},
        "program_usage": "A program_edit belongs inside an edit action with a count-checked target; program_action is a complete action. Null means no same-named form."
    }))
}

fn variants(schema: &Value) -> impl Iterator<Item = &Value> {
    schema["oneOf"]
        .as_array()
        .expect("tagged operation schema has variants")
        .iter()
}

fn variant_name(variant: &Value) -> &str {
    variant["properties"]["kind"]["const"]
        .as_str()
        .expect("tagged operation variant has a wire name")
}

fn focused_variant(schema: &Value, operation: &str) -> Option<Value> {
    focused_schema(schema, "kind", operation)
}

/// Focus a tagged request/operation while preserving reachable local definitions.
pub fn focused_schema(schema: &Value, tag: &str, name: &str) -> Option<Value> {
    let mut focused = schema["oneOf"]
        .as_array()?
        .iter()
        .find(|variant| variant["properties"][tag]["const"].as_str() == Some(name))?
        .clone();
    // A generated recursive reference to `#` denotes the complete original
    // enum, not the variant replacing it at the focused document root.
    let source = schema.as_object()?;
    if let Some(definitions) = source.get("$defs") {
        definitions.as_object()?;
    }
    let mut root_name = "__focused_root".to_owned();
    while schema["$defs"].get(&root_name).is_some() {
        root_name.push('_');
    }
    let root_reference = format!("#/$defs/{root_name}");
    rebase_root_refs(&mut focused, &root_reference);
    let mut pending = BTreeSet::new();
    collect_definition_refs(&focused, &mut pending);
    let mut definitions = BTreeMap::new();
    while let Some(reference) = pending.pop_first() {
        if definitions.contains_key(&reference) {
            continue;
        }
        // Most requests reach only a small part of the generated bundle. Clone
        // those definitions on demand; materialize the full enum only for `#`.
        let mut definition = if reference == root_reference {
            Value::Object(
                source
                    .iter()
                    .filter(|(name, _)| !matches!(name.as_str(), "$defs" | "$schema"))
                    .map(|(name, value)| (name.clone(), value.clone()))
                    .collect(),
            )
        } else {
            let pointer = if let Some(pointer) = reference.strip_prefix(&root_reference)
                && pointer.starts_with('/')
            {
                // A pointer into the synthetic enum resolves against its root
                // copy, which excludes the bundle's definitions and dialect.
                assert!(
                    !matches!(pointer.split('/').nth(1), Some("$defs" | "$schema")),
                    "generated schema reference resolves"
                );
                pointer
            } else {
                reference
                    .strip_prefix('#')
                    .expect("local definition reference")
            };
            let mut value = schema
                .pointer(pointer)
                .expect("generated schema reference resolves")
                .clone();
            // Pointer targets can themselves be the scalar `$ref` field.
            if pointer.ends_with("/$ref") && value.as_str() == Some("#") {
                value = Value::String(root_reference.clone());
            }
            value
        };
        rebase_root_refs(&mut definition, &root_reference);
        collect_definition_refs(&definition, &mut pending);
        definitions.insert(reference, definition);
    }
    focused["$schema"] = schema["$schema"].clone();
    if !definitions.is_empty() {
        let mut defs = serde_json::Map::new();
        for (reference, definition) in definitions {
            // Resolve JSON Pointer escaping so the original definition keys survive.
            let name = reference
                .trim_start_matches("#/$defs/")
                .replace("~1", "/")
                .replace("~0", "~");
            defs.insert(name, definition);
        }
        focused["$defs"] = Value::Object(defs);
    }
    Some(focused)
}

fn rebase_root_refs(value: &mut Value, root_reference: &str) {
    match value {
        Value::Object(object) => {
            if object.get("$ref").and_then(Value::as_str) == Some("#") {
                object.insert("$ref".into(), Value::String(root_reference.to_owned()));
            }
            for child in object.values_mut() {
                rebase_root_refs(child, root_reference);
            }
        }
        Value::Array(array) => {
            for child in array {
                rebase_root_refs(child, root_reference);
            }
        }
        _ => {}
    }
}

fn collect_definition_refs(value: &Value, refs: &mut BTreeSet<String>) {
    match value {
        Value::Object(object) => {
            if let Some(reference) = object.get("$ref").and_then(Value::as_str) {
                assert!(
                    reference.starts_with("#/$defs/"),
                    "expected generated local reference"
                );
                refs.insert(reference.to_owned());
            }
            for child in object.values() {
                collect_definition_refs(child, refs);
            }
        }
        Value::Array(array) => {
            for child in array {
                collect_definition_refs(child, refs);
            }
        }
        _ => {}
    }
}

fn insert_schema<T: schemars::JsonSchema>(map: &mut serde_json::Map<String, Value>, name: &str) {
    map.insert(
        name.to_owned(),
        serde_json::to_value(schemars::schema_for!(T)).expect("schema serializes"),
    );
}

fn schemas_map() -> serde_json::Map<String, Value> {
    let mut map = serde_json::Map::new();
    insert_schema::<mesh_model::authored_curve::Report>(&mut map, "curve_resource_report");
    insert_schema::<crate::program::Target>(&mut map, "target");
    insert_schema::<crate::targets::TargetResolution>(&mut map, "target_resolution");
    insert_schema::<crate::guards::Goal>(&mut map, "goal");
    insert_schema::<crate::guards::GuardReport>(&mut map, "goal_report");
    insert_schema::<crate::guards::DifferenceReport>(&mut map, "difference_report");
    insert_schema::<crate::CommitReceipt>(&mut map, "commit_receipt");
    insert_schema::<mesh_model::diagnostics::PreflightReport>(&mut map, "preflight_report");
    insert_schema::<mesh_model::diagnostics::Diagnostic>(&mut map, "model_diagnostic");
    insert_schema::<crate::CurrentCheckpointReport>(&mut map, "current_checkpoint_report");
    insert_schema::<crate::DimensionTarget>(&mut map, "dimension_target");
    insert_schema::<mesh_model::surface_support::SurfaceSupportParams>(
        &mut map,
        "surface_support_params",
    );
    insert_schema::<mesh_model::surface_support::SurfaceSupportReport>(
        &mut map,
        "surface_support_report",
    );
    insert_schema::<mesh_model::surface_trace::Report>(&mut map, "surface_trace_report");
    insert_schema::<mesh_model::character_remesh::DensityRemeshReport>(
        &mut map,
        "density_remesh_report",
    );
    insert_schema::<mesh_model::arap_deform::VolumeReport>(&mut map, "volume_arap_report");
    insert_schema::<mesh_model::arap_deform::Report>(&mut map, "arap_report");
    insert_schema::<mesh_model::character_remesh::RemeshReport>(&mut map, "remesh_report");
    insert_schema::<mesh_model::character_detail::DetailReprojection>(
        &mut map,
        "detail_reprojection",
    );
    insert_schema::<mesh_model::character_weights::CorrectiveResult>(&mut map, "corrective_result");
    insert_schema::<mesh_model::character_skin::Definition>(&mut map, "character_definition");
    insert_schema::<mesh_model::character_skin::Pose>(&mut map, "character_pose");
    insert_schema::<mesh_model::character_skin::Deformed>(&mut map, "character_deformed");
    insert_schema::<mesh_model::character_topology::MultiresHierarchy>(
        &mut map,
        "multires_hierarchy",
    );
    insert_schema::<mesh_model::character_topology::SubdivisionEvaluation>(
        &mut map,
        "subdivision_evaluation",
    );
    insert_schema::<mesh_model::character_topology::ReferenceSurface>(
        &mut map,
        "retopology_reference",
    );
    insert_schema::<crate::Command>(&mut map, "command");
    insert_schema::<mesh_model::Operation>(&mut map, "operation");
    insert_schema::<crate::SelectionOperation>(&mut map, "selection_operation");
    insert_schema::<crate::components::ComponentSelection>(&mut map, "component_selection");
    insert_schema::<crate::program::Program>(&mut map, "program");
    insert_schema::<mesh_model::queries::Query>(&mut map, "query");
    insert_schema::<mesh_model::PolyMesh>(&mut map, "mesh");
    insert_schema::<crate::RevisionRef>(&mut map, "revision_ref");
    insert_schema::<crate::assembly::Spec>(&mut map, "assembly");
    insert_schema::<mesh_model::assembly_clearance::Params>(&mut map, "assembly_clearance_params");
    insert_schema::<mesh_model::assembly_clearance::Report>(&mut map, "assembly_clearance_report");
    insert_schema::<mesh_model::assembly::Output>(&mut map, "assembly_output");
    insert_schema::<mesh_model::collision::Spec>(&mut map, "collision");
    insert_schema::<mesh_model::collision::Output>(&mut map, "collision_output");
    insert_schema::<mesh_model::articulated::Rig>(&mut map, "rig");
    insert_schema::<mesh_model::articulated::Posed>(&mut map, "posed_assembly");
    insert_schema::<mesh_model::surface_path::PathReport>(&mut map, "surface_path_report");
    insert_schema::<mesh_model::fitted_panel::Report>(&mut map, "fitted_panel_report");
    insert_schema::<mesh_model::conform::ProjectionReport>(&mut map, "projection_report");
    insert_schema::<mesh_model::attribute_preservation::Options>(
        &mut map,
        "attribute_preservation_options",
    );
    insert_schema::<mesh_model::attribute_preservation::Report>(
        &mut map,
        "attribute_preservation_report",
    );
    insert_schema::<mesh_model::game::uv_diagnostics::Report>(&mut map, "uv_diagnostics");
    insert_schema::<mesh_model::game::derived::LodOptions>(&mut map, "lod_options");
    insert_schema::<mesh_model::game::derived::QualityLod>(&mut map, "quality_lod");
    insert_schema::<mesh_model::game::derived::LodDiagnostics>(&mut map, "lod_diagnostics");
    insert_schema::<mesh_model::game::derived::LodFeasibility>(&mut map, "lod_feasibility");
    insert_schema::<mesh_model::game::derived::LodAssessmentOptions>(
        &mut map,
        "lod_assessment_options",
    );
    insert_schema::<mesh_model::game::derived::LodAssessment>(&mut map, "lod_assessment");
    insert_schema::<mesh_model::game::export::Options>(&mut map, "glb_options");
    map
}

fn derived_asset_contracts_map() -> serde_json::Map<String, Value> {
    let entries: &[(&str, &str)] = &[
        (
            "inspect_lod_feasibility",
            "CPU read-only preflight for 1..8 decreasing positive targets and midpoint/qem/quad_aware (default midpoint). QEM/quad-aware protected-vertex floor uses persistent seam/crease endpoints only, with verified closed connected oriented genus-zero manifold topology; initial attribute pins are not assumed persistent. Optional max_error adds a checkable vertex-displacement packing floor under the same topology and cluster-preservation requirements. No initially eligible edges separately proves an unmet target impossible. Other targets are not_proven_impossible, never guaranteed reachable. See lod-diagnostics.md.",
        ),
        (
            "character",
            "Read-only derived CPU skinning, normalized editable influences, explicit barycentric weight transfer, sparse morph targets, discrete STEP clips and glTF skin/morph export. Source revision, topology and rest-content guards are mandatory. Definition JSON saves separately from native cage; rest changes require explicit rebind or transfer. Pose reports inspect represented triangles, not continuous swept motion.",
        ),
        (
            "character_surface",
            "Read-only CPU subdivision with retained cage, explicit bounded levels and serializable world-space detail residuals. Detail IDs are scoped to the hierarchy and level; topology/field changes reject rebuild. Current-cage equality required before evaluation; explicit rebuild after compatible position edits. Explicit reference mesh/face subset bounds retopology projection.",
        ),
        (
            "generate_lods",
            "CPU read-only reduction; omitted options preserves midpoint behavior, options.method selects midpoint/qem/quad_aware. QEM ranks immutable plane/continuous attribute costs; quad_aware retains surviving logical quads (tri/quad inputs only), not all-quad output. <=2048 vertices/4096 source polygons, <=4096 candidate attempts per level, 1..8 decreasing targets. Pins boundaries, seams, creases, material/shading and UV/color discontinuities. Interpolates continuous corner attributes. Reports actual counts and target_reached. max_error bounds original cluster vertices relative to their representative, not Hausdorff surface distance. Optional assessment computes source feasibility before reduction without short circuit, then full geometry validation and sampled source/LOD comparisons; explicit optional thresholds separate sampled pass/fail from target attainment. No thresholds means not_evaluated. QEM/quad-aware diagnostics distinguish first-placement rejection counters from generation-stage protected-edge skips. Optional fidelity weights and limits compare surviving physical triangles to their immutable source triangles. report_fidelity enables the same comparison without changing reduction. See lod-diagnostics.md and lod-fidelity.md.",
        ),
        (
            "extract_region",
            "Read-only named face extraction preserving IDs and all attributes; explicit cap=open only, no inferred closing surfaces.",
        ),
        (
            "project_surface_path",
            "Read-only directional projection of planar open/closed polylines into actual per-triangle intervals; selected single-valued disk <=128 triangles. Rejects uncovered, layered, grazing and out-of-range intervals; <=4096 trace pieces. Coordinates are f64 diagnostics, not new topology.",
        ),
        (
            "inspect_fitted_panel",
            "Read-only full candidate fitting and validation from complete open source faces and disjoint selected target faces; source-to-hit contacts, achieved near/far normal offsets, thickness, panel bounds, conservative represented-triangle separation bounds. Same validation as atomic fitted_panel. Inspection errors leave revision and allocator unchanged.",
        ),
        (
            "inspect_projection",
            "Read-only selected target projection samples, barycentrics, split-normal interpolation and incident-feature normal disagreement. Canonical reports ambiguity; reject policy aborts. Near-feature threshold is barycentric, not a global distance guarantee.",
        ),
        (
            "uv_diagnostics",
            "Selected triangle/chart UV areas, singular-value stretch, texel density and numerically polygon-clipped positive-area UV overlaps; <=2048 triangles. Summed chart coverage counts multiplicity, not union coverage.",
        ),
        (
            "pose_assembly",
            "Separate rig manifest, one link per instance, acyclic rigid hierarchy, hinge radians and slider distances, proper unit axes and bounded joint values. Attached explicit collision follows posed instance frames. No skinning, physics, contact or swept collision certification.",
        ),
        (
            "sample_assembly_clip",
            "Scalar linear or step tracks with strictly increasing nonnegative times; endpoint clamped sampling, untracked joints reset to defaults. Read-only current-revision assembly resolution.",
        ),
        (
            "export_articulated_glb",
            "Reusable meshes, preserved rigid hierarchy, pivot helper nodes and TRS keyframe animation. LINEAR adjacent hinge angles >=pi rejected to preserve scalar interpolation. Collision available through pose API, not embedded physics. Same textures and root axis conversion as assembly GLB.",
        ),
        (
            "inspect_surface_support",
            "Read-only CPU placement diagnostic on count-checked selected single-valued upward terrain triangles. Explicit 3..256 local support points; authored XY/yaw, upright or geometric-normal aligned rigid frame, nonnegative embedding/max_gap and finite max_distance. Reports every transformed sample, terrain contact and gap; sampled_scope=true. A pass certifies these finite support points only, not continuous footprint, volume clearance or collision safety. Source mesh/history/revision remain unchanged.",
        ),
        (
            "inspect_assembly_clearance",
            "Read-only CPU diagnostic of explicit named instance pairs at the current document revision. Resolves the portable assembly, measures represented triangles and bounded closed-solid containment, and preserves source geometry, history and native capabilities. Authored minimum clearance remains f64; numeric ambiguity is reported conservatively. See assembly-clearance.md for limits and interpretation.",
        ),
        (
            "assemble",
            "Separate portable manifest resolves named document face selections at current revision. Rigid proper frames, local pivots and local sockets, ordered socket snapping, reusable instances. Assembly instances may overlap; no implicit union or document mutation.",
        ),
        (
            "export_assembly_glb",
            "Reusable named meshes, instance and socket nodes, one Z-up to Y-up root conversion. Local part pivots; global options pivot must be zero. External textures remain URI references.",
        ),
        (
            "build_collision",
            "Explicit named compound boxes, tessellated spheres/capsules and owned convex hulls (4..64 input points), <=64 parts, proper rigid frames. No automatic decomposition or fitting; curved tessellation is inscribed, not guaranteed conservative.",
        ),
        (
            "collision_ray_cast",
            "Validates compound convex output and ray; returns nearest triangle surface hit with part name. Read-only CPU query.",
        ),
        (
            "collision_proxies",
            "CPU per-component axis-aligned enclosing boxes, <=256 components, explicit positive minimum thickness; no convex decomposition.",
        ),
        (
            "export_glb",
            "Owned glTF 2.0 binary export, split triangle corners, material groups, UV0/UV1, linear RGBA, area-weighted split normals and triangle tangents. Z-up to Y-up root rotation; pivot rebases positions. External URI textures and explicit alpha modes; Audited MikkTSpace tangents for compatible UV0 and geometry; normal mapping rejects undefined or invalid tangent frames. Other materials may use explicitly marked ORTHOGONAL_FALLBACK frames, which are not normal-map compatible. No texture embedding or skinning.",
        ),
    ];
    let mut map = serde_json::Map::new();
    for &(k, v) in entries {
        map.insert(k.to_owned(), Value::String(v.to_owned()));
    }
    map
}

fn semantics_map() -> serde_json::Map<String, Value> {
    let entries: &[(&str, &str)] = &[
        (
            "dimensional_junction_modeling",
            "Dimensional T/Y/X junctions and explicit multi-depth physical blending strips; topology and represented geometry bounds apply; dimensional_junction_modeling_v1 native recovery.",
        ),
        (
            "boundary_row_controls",
            "Authored complete joining-row directions and physical spacing with represented audits; topology-preserving bounded disk edits and full_profile_junctions_v1 native recovery.",
        ),
        (
            "full_profile_junctions",
            "Bounded center-pole redistribution within a full-profile disk, connected boundary-row controls, existing local constrained finishing and full_profile_junctions_v1 native recovery.",
        ),
        (
            "surface_topology_transitions",
            "Generated pole replacements, ordered shoulder transitions and tangent-controlled junction patches; count-checked targets and surface_topology_transitions_v1 native recovery.",
        ),
        (
            "vegetation",
            "Bounded joined Y branches, leaf blades, joined-sheet fronds and lobed root flares; f64 Scalar constructor programs and vegetation_v1 recovery. Composable plants add bounded 3D fork graphs/open collars, explicit asymmetric leaf outlines, connected rosettes and composable_plants_v1 recovery.",
        ),
        (
            "building_shell",
            "Joined orthogonal walls with segment-relative openings, footprint-driven roof solids and two-flight L/U stairs; f64 Scalar construction, named roles, native building_shell_v1 recovery.",
        ),
        (
            "site_access",
            "Authored absolute-grade corridors, explicit triangulated cut/fill targets, terrain-bottom retaining walls and independent closed stair solids. Bounded f64 Scalar programs; native recovery requires site_access_v1.",
        ),
        (
            "site_modeling",
            "terrain_grade replaces a bounded covered terrain region with an authored plane and explicit transition ring. terrain_footprint appends a terrain-conforming polygon footprint solid with an independently authored top plane. terrain_network supports variable widths, explicit sampled rounded turns, cross profiles and one explicit T/Y junction. Continuous program controls retain f64; native recovery requires site_modeling_v1.",
        ),
        (
            "current_state_checkpoint",
            "save_current atomically writes a current-content copy retaining identity, revision, allocator, named references, program and capabilities. The live document is unchanged. Reopening has no pre-checkpoint undo/redo or historical replay receipts; every consumed request ID is retained as a rejection tombstone. New request IDs remain usable. Ordinary full saves retain these barriers and the new history after the checkpoint. Same 64 MiB limit; requires current_state_checkpoint_v1.",
        ),
        (
            "terrain_modeling",
            "Heightfield game surfaces use explicit row-major heights and fixed cell diagonals, optionally a lower horizontal base. terrain_strip appends a bounded XY miter strip clipped to represented selected terrain triangles, with f64 Scalar program controls. Native recovery requires terrain_modeling_v1.",
        ),
        (
            "authored_path_finishing",
            "surface_profile_paths_finished wraps legacy authored paths with bounded structured interior rows and guides, indexed vertices.interior_station_N controls, junction blending, shaped endings and shared boundary outlets; requires authored_path_finishing_v1 native recovery.",
        ),
        (
            "authored_surface_profile_paths",
            "surface_profile_paths remeshes a bounded single-valued quad disk around authored projected node paths independent of source edges, including sampled radius turns, node section stations, simple concave circuits and one explicit shared-node branch; f64 Scalar controls, count-checked source face targets and surface_profile_paths_v1 native recovery.",
        ),
        (
            "curved_profile_sections",
            "quad_profile_network_curved adds sampled physical wall cross sections and Hermite taper depth with authored quad end-blend rows for a bounded individual straight rib or channel. Requires curved_profile_sections_v1; branches, stations and mouths reject.",
        ),
        (
            "profile_transition_controls",
            "quad_profile_network_refined adds independent physical floor/shoulder collars and optional taper cap pole placement. subdivision_crease_fair fixes crease rails and complete finite-mask supports while fairing smooth samples. Both preserve legacy operation behavior and require profile_transition_controls_v1 for native recovery.",
        ),
        (
            "quad_profile_graphs",
            "quad_profile_graph locally replaces an explicit planar quad face disk using a separately resolved 3..4-edge star, exact floor/wall/shoulder profiles, f64 Scalar controls and quad_profile_graphs_v1 recovery; discover its bounded junction and endpoint contracts.",
        ),
        (
            "quad_profile_networks",
            "quad_profile_network replaces a planar quad disk around a bounded connected tree, with semantic graph and section station targets, f64 Scalar controls, explicit caps and quad_profile_networks_v1 recovery.",
        ),
        (
            "quad_detail_graphs",
            "quad_detail_graph builds bounded branching sampled relief on a planar disk of convex quads with independently resolved semantic nodes, f64 Scalar depth/width controls and quad_detail_junctions_v1 recovery; the entire connected source component is refined, and its exterior boundary geometry remains fixed while topology is refined.",
        ),
        (
            "quad_bevel_routes",
            "bevel_quad_route supports bounded nonbranching open/closed all-quad collars with multiple corner patches, support fractions, pole offset, corner bias, semantic width stations and composed progressive endings; f64 Scalar controls and quad_bevel_routes_v1 recovery.",
        ),
        (
            "connected_curved_bevels",
            "insert_quad_chain_stations inserts genuine interior arclength samples and propagates conforming transverse rows through convex planar quads; bevel_quad_chains_connected joins two multi-edge arms at a single explicit miter/patch junction; bevel_quad_chain_terminated forms all-quad endings using existing-station pole pairs addressed by inward distances or exactly-one-vertex semantic anchors. f64 Scalar controls, semantic outputs and connected_curved_bevels_v1 native capability.",
        ),
        (
            "controlled_curved_bevels",
            "bevel_quad_chain_controlled provides f64 constant/station widths, physical source-arclength interpolation and explicit taper/capped/quad-transition endings; vertex stations use semantic exactly-one-vertex selections or count-checked program Targets. bevel_quad_corner handles exactly two adjacent radial edges in a complete four-quad star with authored miter/patch junctions; controlled_curved_bevels_v1 native capability.",
        ),
        (
            "curved_modeling",
            "inset_surface_region traces local tangent-plane miters onto a bounded source quad disk and applies interpolated-normal depth; bevel_quad_chain uses physical transverse-rail setback and authored f64 profile with convex weights on complete valence-four collars, with explicit open tips. Scalar program controls, count-checked semantic targets, original-target/represented precision and intersection audits; curved_modeling_tools_v1 native capability.",
        ),
        (
            "curved_quad_editing",
            "curved_loop_cut_reprofile samples represented edges, then changes interiors to explicit zero_two child quads; curved_edge_slide deforms along explicit rails preserving authored corner values. Exact declared fold checks and source triangle orientation guards; no bilinear or exact surface preservation. UV0/UV1/colors and crease/seam descendants preserved; 128 cut faces/edges, 256 slide faces.",
        ),
        (
            "panel_seats",
            "panel_seat derives a closed stepped annular receiver with a real recessed support shelf, matching inset cover and optional gasket from one isolated concave XY outline. Separate authoring parts; assembly removes explicit Z spacing for contact. Named seat/lip/cover/gasket roles; bounded offsets and fit/precision/intersection validation; panel_seats_v1 capability.",
        ),
        (
            "rounded_bevel",
            "Circular-profile strips on 1..64 connected convex/reentrant edges in closed trivalent planar endpoint neighborhoods; 2..16 segments, perpendicular tangent setback. Sampled radial junction patches with spherical compatible convex three-edge corners and cap-plane terminations; general varying-radius junction interiors are constrained by globally supporting source planes, with no rolling-ball or tangent-continuity guarantee. Independent signed affine retained charts and fresh generated charts; full candidate intersection validation; rounded_bevel_v1 native capability.",
        ),
        (
            "connected_bevel",
            "Uniform chamfer on 1..64 connected edges in closed trivalent endpoint neighborhoods, including convex/reentrant edges; simple planar touched faces, explicit 2/3-edge miter junction panels, retained degree1 cap terminations. Signed affine retained-chart interpolation; generated UV1=UV0 and lowest-ID parent face corner-mean color; full exact candidate intersection validation; connected_bevel_v1 native capability.",
        ),
        (
            "finishing_attributes",
            "Optional attribute_policy=generated_charts on prismatic_bevel/bevel_profile: retained parent-chart interpolation; fresh generated UV1=strip UV0; colors sample lower-ID side face edge endpoints, repeat across profile, interpolate linear RGBA along length. No cross-chart averaging. All-or-none optional channels on both side faces; explicit generated chart seams, surviving source seam descendants. Legacy field omission unchanged; finishing_attributes_v1 native capability.",
        ),
        (
            "integrated_pockets",
            "Explicit generated_charts planar region edits; profile_pocket blind/paired-face through cuts and integrated_panel_seat existing-body recess/lip, cover and optional gasket. Affine retained rim fields, explicit generated charts, strict topology/precision bounds, complete intersections/orientation/nesting; semantic count-checked exit targets on replay; integrated_pockets_v1 native capability.",
        ),
        (
            "closed_features",
            "Integrated cyclic miter grooves/ribs with retained islands, orthogonal straight-edge flanges and atomic local feature patterns; full attributes, geometry/precision audits and per-instance roles; closed_features_v1 native capability.",
        ),
        (
            "component_selections",
            "DefineComponent/RemoveComponent retain live semantic face-component definitions; output/query face seed must resolve inside one current edge-connected component. Resolve again after edits; min/max component count checked. At most128 names; bounds1..100000. Programs define_component steps and Source::Component use earlier definitions. Recursive or persistent-ID seed queries reject; closed_features_v1 native capability.",
        ),
        (
            "validation",
            "Schema validity is necessary, not sufficient. Planning checks geometry, parameter relationships, precision and work budgets; configured execution and full mesh validation precede atomic publication.",
        ),
        (
            "ids",
            "u64 JSON integers; use lossless parsing above 2^53. Mesh map keys are canonical unsigned decimal strings. Regeneration allocates fresh IDs; use revision-scoped refs or named outputs.",
        ),
        (
            "program",
            "Ordered named outputs and count-checked semantic queries; scalar parameters are bounded affine references. No arbitrary code. 128 steps total, 64 parameters, 16 bodies.",
        ),
        (
            "roles",
            "Listed face roles are operation-specific and may be empty. Actual operation plans expose output_roles, vertex_roles and edge_roles. Document outputs prefix vertex_roles with vertices. and edge_roles with edges. Use face_edges/face_vertices program queries for face-to-element conversion; arbitrary face roles do not imply corresponding vertex/edge groups.",
        ),
        (
            "gpu",
            "CPU topology planning, exact clipping and validation; configured GPU constructs final recipes. No optimization changes in this milestone.",
        ),
    ];
    let mut map = serde_json::Map::new();
    for &(k, v) in entries {
        map.insert(k.to_owned(), Value::String(v.to_owned()));
    }
    map.insert(
        "global_limits".to_owned(),
        json!({"vertices":100000,"faces":100000,"corners_per_face":1024,"corners_per_boundary":64,"holes_per_face":16}),
    );
    map
}

pub fn bundle() -> Value {
    let mut map = serde_json::Map::new();
    map.insert("schema_version".to_owned(), Value::from(1));
    map.insert(
        "dialect".to_owned(),
        Value::String("https://json-schema.org/draft/2020-12/schema".to_owned()),
    );
    map.insert("schemas".to_owned(), Value::Object(schemas_map()));
    map.insert("contracts".to_owned(), contracts());
    map.insert("game_contracts".to_owned(), game_contracts());
    map.insert(
        "program_resource_contracts".to_owned(),
        program_resource_contracts(),
    );
    map.insert(
        "derived_asset_contracts".to_owned(),
        Value::Object(derived_asset_contracts_map()),
    );
    map.insert("semantics".to_owned(), Value::Object(semantics_map()));
    Value::Object(map)
}

pub fn game_contracts() -> Value {
    serde_json::from_str(include_str!("game-contracts.json")).expect("checked-in game contracts")
}

fn contracts_source() -> &'static Value {
    static SOURCE: OnceLock<Value> = OnceLock::new();
    SOURCE.get_or_init(|| {
        serde_json::from_str(include_str!("operation-contracts.json"))
            .expect("checked-in contracts")
    })
}
fn program_resource_contracts_source() -> &'static Value {
    static SOURCE: OnceLock<Value> = OnceLock::new();
    SOURCE.get_or_init(|| {
        serde_json::from_str(include_str!("program-resource-contracts.json"))
            .expect("embedded resource contracts are valid JSON")
    })
}
/// Borrow one immutable direct contract without cloning or reparsing its registry.
pub fn operation_contract(operation: &str) -> Option<&'static Value> {
    contracts_source().get(operation)
}
/// Borrow one immutable program-only contract. This does not initialize the
/// independent direct-operation registry.
pub fn program_resource_contract(operation: &str) -> Option<&'static Value> {
    program_resource_contracts_source().get(operation)
}
/// Return an independently mutable owned registry, preserving the public API.
pub fn contracts() -> Value {
    contracts_source().clone()
}

/// Program-only authoring contracts; these are not direct mesh operations.
/// The returned tree is independently mutable by its caller.
pub fn program_resource_contracts() -> Value {
    program_resource_contracts_source().clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn focused_schema_preserves_escaped_cyclic_definitions_and_collisions() {
        let schema = json!({
            "$schema": "dialect",
            "oneOf": [
                {"properties":{"kind":{"const":"cycle"},"value":{"$ref":"#/$defs/a~1b~0c"}}},
                {"properties":{"kind":{"const":"root"},"child":{"$ref":"#"}}}
            ],
            "$defs": {
                "a/b~c": {"$ref":"#/$defs/Link"},
                "Link": {"$ref":"#/$defs/a~1b~0c"},
                "__focused_root": {"type":"integer"},
                "__focused_root_": {"type":"boolean"},
                "Unused": {"type":"string"}
            }
        });
        let cycle = focused_schema(&schema, "kind", "cycle").unwrap();
        assert_eq!(
            cycle,
            json!({
                "$schema":"dialect",
                "properties":{"kind":{"const":"cycle"},"value":{"$ref":"#/$defs/a~1b~0c"}},
                "$defs": {
                    "a/b~c": {"$ref":"#/$defs/Link"},
                    "Link": {"$ref":"#/$defs/a~1b~0c"}
                }
            })
        );
        let root = focused_schema(&schema, "kind", "root").unwrap();
        assert_eq!(
            root["properties"]["child"]["$ref"],
            "#/$defs/__focused_root__"
        );
        let mut original_root = schema.clone();
        original_root.as_object_mut().unwrap().remove("$defs");
        original_root.as_object_mut().unwrap().remove("$schema");
        original_root["oneOf"][1]["properties"]["child"]["$ref"] =
            json!("#/$defs/__focused_root__");
        assert_eq!(root["$defs"]["__focused_root__"], original_root);
        assert_eq!(root["$defs"].as_object().unwrap().len(), 3);
        assert!(focused_schema(&schema, "kind", "absent").is_none());
    }

    #[test]
    fn focused_schema_preserves_definition_free_shapes_and_invalid_defs() {
        let mut schema = json!({"oneOf":[{"properties":{"kind":{"const":"plain"}}}]});
        assert_eq!(
            focused_schema(&schema, "kind", "plain").unwrap(),
            json!({"properties":{"kind":{"const":"plain"}},"$schema":null})
        );
        schema["$defs"] = Value::Null;
        assert!(focused_schema(&schema, "kind", "plain").is_none());
    }

    #[test]
    fn focused_operation_schemas_have_only_reachable_resolved_definitions() {
        // Recursive children may be any original variant, even though the
        // published top-level schema accepts only the requested branch.
        let recursive = json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "oneOf": [
                {"type":"object","properties":{"kind":{"const":"leaf"},"value":{"$ref":"#/$defs/Value"}},"required":["kind","value"]},
                {"type":"object","properties":{"kind":{"const":"branch"},"children":{"type":"array","items":{"$ref":"#"}}},"required":["kind","children"]}
            ],
            "$defs": {"Value":{"type":"integer"},"__focused_root":{"type":"string"},"Unused":{"type":"boolean"}}
        });
        let focused = focused_schema(&recursive, "kind", "branch").unwrap();
        assert_eq!(focused["properties"]["kind"]["const"], "branch");
        let child_ref = focused["properties"]["children"]["items"]["$ref"]
            .as_str()
            .unwrap();
        assert_eq!(child_ref, "#/$defs/__focused_root_");
        let original_root = focused.pointer(&child_ref[1..]).unwrap();
        assert_eq!(original_root["oneOf"][0], recursive["oneOf"][0]);
        assert_eq!(
            original_root["oneOf"][1]["properties"]["kind"]["const"],
            "branch"
        );
        assert_eq!(
            original_root["oneOf"][1]["properties"]["children"]["items"]["$ref"],
            child_ref
        );
        assert!(original_root.get("$defs").is_none());
        assert!(original_root.get("$schema").is_none());
        assert_eq!(focused["$defs"]["Value"], recursive["$defs"]["Value"]);
        assert_eq!(focused["$defs"].as_object().unwrap().len(), 2);
        let direct = serde_json::to_value(schemars::schema_for!(mesh_model::Operation)).unwrap();
        let selection =
            serde_json::to_value(schemars::schema_for!(crate::SelectionOperation)).unwrap();
        let edit = serde_json::to_value(schemars::schema_for!(crate::program::Edit)).unwrap();
        let action = serde_json::to_value(schemars::schema_for!(crate::program::Action)).unwrap();
        let names = operation_names();
        assert_eq!(names.len(), contracts().as_object().unwrap().len());
        for name in names {
            let description = describe_operation(&name).unwrap();
            assert_eq!(description["contract"], contracts()[&name]);
            for (key, source) in [
                ("operation", &direct),
                ("selection_operation", &selection),
                ("program_edit", &edit),
                ("program_action", &action),
            ] {
                let expected = variants(source).find(|variant| variant_name(variant) == name);
                let schema = &description["schemas"][key];
                let Some(expected) = expected else {
                    assert!(schema.is_null(), "{name} {key}");
                    continue;
                };
                assert_eq!(schema["$schema"], source["$schema"]);
                let mut variant = schema.clone();
                variant.as_object_mut().unwrap().remove("$defs");
                variant.as_object_mut().unwrap().remove("$schema");
                let mut expected = expected.clone();
                let mut root_name = "__focused_root".to_owned();
                while source["$defs"].get(&root_name).is_some() {
                    root_name.push('_');
                }
                // The only permitted variant transformation relocates references
                // to the original complete enum away from the focused root.
                rebase_root_refs(&mut expected, &format!("#/$defs/{root_name}"));
                assert_eq!(variant, expected, "{name} {key}");
                let mut refs = BTreeSet::new();
                collect_definition_refs(schema, &mut refs);
                for reference in &refs {
                    assert!(
                        schema.pointer(&reference[1..]).is_some(),
                        "{name}: {reference}"
                    );
                }
                assert_eq!(
                    schema["$defs"].as_object().map_or(0, |defs| defs.len()),
                    refs.len(),
                    "{name} {key}: unrelated definitions"
                );
            }
        }
    }

    #[test]
    fn unknown_operation_preserves_the_requested_name() {
        let error = describe_operation("not_an_operation").unwrap_err();
        assert_eq!(error.operation, "not_an_operation");
        assert_eq!(error.to_string(), r#"unknown operation "not_an_operation""#);
    }

    #[test]
    fn controlled_curved_bevel_discovery_exposes_semantic_controls_and_roles() {
        for kind in ["bevel_quad_chain_controlled", "bevel_quad_corner"] {
            let description = describe_operation(kind).unwrap();
            assert_eq!(
                description["contract"]["native_capability"],
                "controlled_curved_bevels_v1"
            );
            for api in ["operation", "selection_operation", "program_edit"] {
                assert_eq!(
                    description["schemas"][api]["properties"]["kind"]["const"],
                    kind
                );
            }
            assert!(description["schemas"]["program_edit"]["$defs"]["Scalar"].is_object());
            let params = crate::program_controlled_bevel::tests::direct_params(kind);
            let _: crate::SelectionOperation =
                serde_json::from_value(json!({"kind":kind,"params":params})).unwrap();
            let _: crate::program::Edit =
                serde_json::from_value(json!({"kind":kind,"params":params})).unwrap();
            assert!(
                description["contract"]["face_roles"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("bevel"))
            );
        }
    }
    #[test]
    fn quad_profile_graph_discovery_exposes_local_faces_graph_target_and_scalar_controls() {
        let d = describe_operation("quad_profile_graph").unwrap();
        assert_eq!(d["contract"]["native_capability"], "quad_profile_graphs_v1");
        for api in ["operation", "selection_operation", "program_edit"] {
            assert_eq!(
                d["schemas"][api]["properties"]["kind"]["const"],
                "quad_profile_graph"
            );
        }
        assert!(d["schemas"]["program_edit"]["$defs"]["Scalar"].is_object());
        assert!(d["schemas"]["selection_operation"]["properties"]["graph"].is_object());
        assert!(d["schemas"]["program_edit"]["properties"]["graph"].is_object());
        let params = crate::program_quad_profile_graph::tests::direct_params();
        let _: crate::SelectionOperation = serde_json::from_value(
            json!({"kind":"quad_profile_graph","graph":"semantic_edges","params":params}),
        )
        .unwrap();
    }
    #[test]
    fn extended_profiles_discovery_exposes_all_typed_api_shapes() {
        let d = describe_operation("quad_profile_network_extended").unwrap();
        assert_eq!(
            d["contract"]["native_capability"],
            "flexible_profile_networks_v1"
        );
        for api in ["operation", "selection_operation", "program_edit"] {
            assert_eq!(
                d["schemas"][api]["properties"]["kind"]["const"],
                "quad_profile_network_extended"
            );
        }
        assert!(d["schemas"]["program_edit"]["$defs"]["Scalar"].is_object());
    }
    #[test]
    fn surface_profiles_discovery_exposes_all_typed_api_shapes() {
        let d = describe_operation("surface_profile_network").unwrap();
        assert_eq!(
            d["contract"]["native_capability"],
            "surface_profile_networks_v1"
        );
        for api in ["operation", "selection_operation", "program_edit"] {
            assert_eq!(
                d["schemas"][api]["properties"]["kind"]["const"],
                "surface_profile_network"
            );
        }
        assert!(d["schemas"]["program_edit"]["$defs"]["Scalar"].is_object());
    }
    #[test]
    fn site_access_discovery_exposes_typed_f64_inputs() {
        for name in [
            "terrain_corridor",
            "terrain_earthwork",
            "retaining_wall",
            "stairs",
        ] {
            let d = describe_operation(name).unwrap();
            assert_eq!(d["contract"]["native_capability"], "site_access_v1");
            let api = if name == "stairs" {
                "program_action"
            } else {
                "program_edit"
            };
            assert_eq!(d["schemas"][api]["properties"]["kind"]["const"], name);
            assert!(d["schemas"][api]["$defs"]["Scalar"].is_object());
            assert_eq!(
                d["schemas"]["selection_operation"].is_null(),
                name == "stairs"
            );
        }
    }
    #[test]
    fn site_discovery_exposes_direct_selection_scalar_and_checkpoint_contracts() {
        for name in ["terrain_grade", "terrain_footprint", "terrain_network"] {
            let d = describe_operation(name).unwrap();
            assert_eq!(d["contract"]["native_capability"], "site_modeling_v1");
            for api in ["operation", "selection_operation", "program_edit"] {
                assert_eq!(d["schemas"][api]["properties"]["kind"]["const"], name);
            }
            assert!(d["schemas"]["program_edit"]["$defs"]["Scalar"].is_object());
        }
        assert!(
            bundle()["schemas"]["current_checkpoint_report"]["properties"]["retired_requests"]
                .is_object()
        );
    }
    #[test]
    fn terrain_discovery_exposes_typed_apis_support_and_heightfield_roles() {
        let d = describe_operation("terrain_strip").unwrap();
        assert_eq!(d["contract"]["native_capability"], "terrain_modeling_v1");
        for api in ["operation", "selection_operation", "program_edit"] {
            assert_eq!(
                d["schemas"][api]["properties"]["kind"]["const"],
                "terrain_strip"
            );
        }
        assert!(d["schemas"]["program_edit"]["$defs"]["Scalar"].is_object());
        let b = bundle();
        assert!(b["schemas"]["surface_support_params"]["properties"]["points"].is_object());
        assert!(b["schemas"]["surface_support_report"]["properties"]["sampled_scope"].is_object());
        assert_eq!(
            b["game_contracts"]["heightfield"]["face_roles"],
            json!(["faces", "top", "side", "bottom"])
        );
        let _: mesh_model::Operation =
            serde_json::from_value(d["contract"]["example"].clone()).unwrap();
    }
    #[test]
    fn authored_surface_profile_paths_discovery_exposes_typed_contracts() {
        let d = describe_operation("surface_profile_paths").unwrap();
        assert_eq!(
            d["contract"]["native_capability"],
            "surface_profile_paths_v1"
        );
        for api in ["operation", "selection_operation", "program_edit"] {
            assert_eq!(
                d["schemas"][api]["properties"]["kind"]["const"],
                "surface_profile_paths"
            );
        }
        assert!(d["schemas"]["program_edit"]["$defs"]["Scalar"].is_object());
        let params = crate::program_surface_profile_paths::tests::direct_params();
        let _: crate::SelectionOperation =
            serde_json::from_value(json!({"kind":"surface_profile_paths","params":params}))
                .unwrap();
        for path in ["node", "path", "section", "wall_knot", "params"] {
            let mut value = params.clone();
            match path {
                "node" => value["nodes"][0]["unknown"] = json!(true),
                "path" => value["paths"][0]["unknown"] = json!(true),
                "section" => value["section"]["unknown"] = json!(true),
                "wall_knot" => value["section"]["wall_profile"][0]["unknown"] = json!(true),
                _ => value["unknown"] = json!(true),
            }
            assert!(
                serde_json::from_value::<mesh_model::authored_surface_profiles::Params>(
                    value.clone()
                )
                .is_err()
            );
            assert!(
                serde_json::from_value::<crate::program_surface_profile_paths::ProgramParams>(
                    value
                )
                .is_err()
            );
        }
    }
    #[test]
    fn authored_path_finishing_preserves_legacy_discovery_and_rejects_unknown_fields() {
        let expected: Value = serde_json::from_str(include_str!(
            "../tests/fixtures/surface-profile-paths-legacy-description.json"
        ))
        .unwrap();
        assert_eq!(
            describe_operation("surface_profile_paths").unwrap(),
            expected
        );
        let d = describe_operation("surface_profile_paths_finished").unwrap();
        assert_eq!(
            d["contract"]["native_capability"],
            "authored_path_finishing_v1"
        );
        for api in ["operation", "selection_operation", "program_edit"] {
            assert_eq!(
                d["schemas"][api]["properties"]["kind"]["const"],
                "surface_profile_paths_finished"
            );
        }
        assert!(d["schemas"]["program_edit"]["$defs"]["Scalar"].is_object());
        let mut params = crate::program_surface_profile_paths_finished::tests::direct_params();
        params["interior"] = json!({"rows":3,"pole":[0.,0.,0.],"guides":[{"boundary_station":0,"control":[0.,0.,0.]}]});
        params["junction"] =
            json!({"radius":0.1,"support_spacing":0.05,"pole_offset":[0.,0.],"segments":3});
        params["endings"] = json!([{"node":0,"style":"rounded","length":0.5,"tip_width":0.05,"depth_fraction":0.25,"segments":3}]);
        params["outlets"] = json!([{"node":1,"tolerance":0.001}]);
        for pointer in [
            "",
            "/base",
            "/base/nodes/0",
            "/base/paths/0",
            "/base/section",
            "/base/section/wall_profile/0",
            "/interior",
            "/interior/guides/0",
            "/junction",
            "/endings/0",
            "/outlets/0",
        ] {
            let mut v = params.clone();
            v.pointer_mut(pointer).unwrap()["unknown"] = json!(true);
            assert!(
                serde_json::from_value::<mesh_model::authored_surface_profiles::FinishedParams>(
                    v.clone()
                )
                .is_err(),
                "direct {pointer}"
            );
            assert!(
                serde_json::from_value::<
                    crate::program_surface_profile_paths_finished::ProgramParams,
                >(v)
                .is_err(),
                "program {pointer}"
            );
        }
    }
    #[test]
    fn modeling_composition_discovery_exposes_typed_contracts() {
        for kind in ["quad_profile_network_blended", "directional_quad_shell"] {
            let d = describe_operation(kind).unwrap();
            assert_eq!(
                d["contract"]["native_capability"],
                "modeling_composition_v1"
            );
            for api in ["operation", "selection_operation", "program_edit"] {
                assert_eq!(d["schemas"][api]["properties"]["kind"]["const"], kind);
            }
            assert!(d["schemas"]["program_edit"]["$defs"]["Scalar"].is_object());
        }
    }
    #[test]
    fn curved_profile_sections_discover_all_api_shapes() {
        let d = describe_operation("quad_profile_network_curved").unwrap();
        assert_eq!(
            d["contract"]["native_capability"],
            "curved_profile_sections_v1"
        );
        for api in ["operation", "selection_operation", "program_edit"] {
            assert_eq!(
                d["schemas"][api]["properties"]["kind"]["const"],
                "quad_profile_network_curved"
            );
        }
        assert!(d["schemas"]["program_edit"]["$defs"]["Scalar"].is_object());
        let params = crate::program_quad_profile_network_curved::tests::direct_params();
        let _: crate::SelectionOperation = serde_json::from_value(
            json!({"kind":"quad_profile_network_curved","graph":"semantic_edges","params":params}),
        )
        .unwrap();
    }
    #[test]
    fn transition_controls_discover_direct_named_and_scalar_program_shapes() {
        for operation in ["quad_profile_network_refined", "subdivision_crease_fair"] {
            let d = describe_operation(operation).unwrap();
            assert_eq!(
                d["contract"]["native_capability"],
                "profile_transition_controls_v1"
            );
            for api in ["operation", "selection_operation", "program_edit"] {
                assert_eq!(d["schemas"][api]["properties"]["kind"]["const"], operation);
            }
            assert!(d["schemas"]["program_edit"]["$defs"]["Scalar"].is_object());
        }
        let params = crate::program_quad_profile_network_refined::tests::direct_params();
        let _: crate::SelectionOperation = serde_json::from_value(
            json!({"kind":"quad_profile_network_refined","graph":"semantic_edges","params":params}),
        )
        .unwrap();
    }
    #[test]
    fn quad_profile_network_discovery_exposes_local_faces_graph_target_and_scalar_controls() {
        let d = describe_operation("quad_profile_network").unwrap();
        assert_eq!(
            d["contract"]["native_capability"],
            "quad_profile_networks_v1"
        );
        for api in ["operation", "selection_operation", "program_edit"] {
            assert_eq!(
                d["schemas"][api]["properties"]["kind"]["const"],
                "quad_profile_network"
            );
        }
        assert!(d["schemas"]["program_edit"]["$defs"]["Scalar"].is_object());
        assert!(d["schemas"]["selection_operation"]["properties"]["graph"].is_object());
        assert!(d["schemas"]["program_edit"]["properties"]["graph"].is_object());
        let params = crate::program_quad_profile_network::tests::direct_params();
        let _: crate::SelectionOperation = serde_json::from_value(
            json!({"kind":"quad_profile_network","graph":"semantic_edges","params":params}),
        )
        .unwrap();
    }
    #[test]
    fn quad_profile_network_schema_keeps_semantic_station_and_scalar_cap_definitions() {
        let all = bundle();
        let definitions = all["schemas"]["command"]["$defs"].as_object().unwrap();
        let params: Vec<_> = definitions
            .values()
            .filter(|value| {
                value["properties"]["stations"].is_object()
                    && value["properties"]["floor_width"].is_object()
                    && value["properties"]["support"].is_object()
            })
            .collect();
        assert!(
            params
                .iter()
                .any(|v| v["properties"]["width"]["type"] == "number")
        );
        assert!(
            params
                .iter()
                .any(|v| v["properties"]["width"]["$ref"] == "#/$defs/Scalar")
        );
        let cap_variants: Vec<_> = definitions
            .values()
            .filter_map(|v| v["oneOf"].as_array())
            .flatten()
            .filter(|v| {
                v["properties"]["kind"]["const"] == "taper" && v["properties"]["length"].is_object()
            })
            .collect();
        assert!(
            cap_variants
                .iter()
                .any(|v| v["properties"]["length"]["type"] == "number")
        );
        assert!(
            cap_variants
                .iter()
                .any(|v| v["properties"]["length"]["$ref"] == "#/$defs/Scalar")
        );
        let station_defs: Vec<_> = definitions
            .values()
            .filter(|value| {
                value["properties"]["vertex"].is_object()
                    && value["properties"]["floor_width"].is_object()
            })
            .collect();
        assert!(
            station_defs
                .iter()
                .any(|v| v["properties"]["vertex"]["type"] == "string")
        );
        assert!(
            station_defs
                .iter()
                .any(|v| v["properties"]["vertex"]["$ref"] == "#/$defs/Target")
        );
    }
    #[test]
    fn profile_graph_full_bundle_preserves_distinct_numeric_and_scalar_parameter_definitions() {
        let all = bundle();
        let command = &all["schemas"]["command"];
        let params: Vec<_> = command["$defs"]
            .as_object()
            .unwrap()
            .iter()
            .filter(|(_, value)| {
                value["properties"]["floor_width"].is_object()
                    && value["properties"]["stations"].is_null()
                    && value["properties"]["support"].is_object()
                    && value["properties"]["max_displacement"].is_object()
            })
            .collect();
        assert_eq!(
            params.len(),
            2,
            "numeric and Scalar profile params must coexist"
        );
        let numeric = params
            .iter()
            .find(|(_, value)| value["properties"]["width"]["type"] == "number")
            .unwrap();
        let scalar = params
            .iter()
            .find(|(_, value)| value["properties"]["width"]["$ref"].is_string())
            .unwrap();
        assert_ne!(numeric.0, scalar.0);
        for field in ["width", "floor_width", "depth", "max_displacement"] {
            assert_eq!(numeric.1["properties"][field]["type"], "number");
            assert_eq!(scalar.1["properties"][field]["$ref"], "#/$defs/Scalar");
        }
        assert_eq!(
            numeric.1["properties"]["support"]["items"]["type"],
            "number"
        );
        assert_eq!(
            scalar.1["properties"]["support"]["items"]["$ref"],
            "#/$defs/Scalar"
        );
        assert!(command["$defs"]["Scalar"]["anyOf"].is_array());
        assert!(all["schemas"]["program"]["$defs"]["Scalar"].is_object());
    }
    #[test]
    fn quad_detail_graph_discovery_exposes_semantic_nodes_and_scalar_controls() {
        let d = describe_operation("quad_detail_graph").unwrap();
        assert_eq!(
            d["contract"]["native_capability"],
            "quad_detail_junctions_v1"
        );
        for api in ["operation", "selection_operation", "program_edit"] {
            assert_eq!(
                d["schemas"][api]["properties"]["kind"]["const"],
                "quad_detail_graph"
            );
        }
        assert!(d["schemas"]["program_edit"]["$defs"]["Scalar"].is_object());
        let _: crate::program::Edit = serde_json::from_value(
            serde_json::to_value(
                match &crate::program_quad_detail_graph::tests::variant_program("").steps[1].action
                {
                    crate::program::Action::Edit { operation, .. } => operation,
                    _ => unreachable!(),
                },
            )
            .unwrap(),
        )
        .unwrap();
    }
    #[test]
    fn quad_route_discovery_exposes_all_layers_and_lossless_controls() {
        let d = describe_operation("bevel_quad_route").unwrap();
        assert_eq!(d["contract"]["native_capability"], "quad_bevel_routes_v1");
        for api in ["operation", "selection_operation", "program_edit"] {
            assert_eq!(
                d["schemas"][api]["properties"]["kind"]["const"],
                "bevel_quad_route"
            );
        }
        assert!(d["schemas"]["program_edit"]["$defs"]["Scalar"].is_object());
        let params = crate::program_quad_bevel_route::tests::direct_params("");
        let _: crate::SelectionOperation =
            serde_json::from_value(json!({"kind":"bevel_quad_route","params":params})).unwrap();
        let _: crate::program::Edit =
            serde_json::from_value(json!({"kind":"bevel_quad_route","params":params})).unwrap();
    }
    #[test]
    fn connected_curved_bevel_discovery_exposes_semantic_controls_and_roles() {
        for kind in [
            "insert_quad_chain_stations",
            "bevel_quad_chains_connected",
            "bevel_quad_chain_terminated",
        ] {
            let description = describe_operation(kind).unwrap();
            assert_eq!(
                description["contract"]["native_capability"],
                "connected_curved_bevels_v1"
            );
            for api in ["operation", "selection_operation", "program_edit"] {
                assert_eq!(
                    description["schemas"][api]["properties"]["kind"]["const"],
                    kind
                );
            }
            assert!(description["schemas"]["program_edit"]["$defs"]["Scalar"].is_object());
            let params = crate::program_connected_bevel::tests::direct_params(kind);
            let _: crate::SelectionOperation =
                serde_json::from_value(json!({"kind":kind,"params":params})).unwrap();
            let _: crate::program::Edit =
                serde_json::from_value(json!({"kind":kind,"params":params})).unwrap();
            assert!(
                description["contract"]["face_roles"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("faces"))
            );
        }
    }

    #[test]
    fn curved_modeling_discovery_exposes_all_api_shapes_scalars_and_output_roles() {
        for kind in ["inset_surface_region", "bevel_quad_chain"] {
            assert!(operation_names().iter().any(|name| name == kind));
            let description = describe_operation(kind).unwrap();
            assert_eq!(
                description["contract"]["native_capability"],
                "curved_modeling_tools_v1"
            );
            for api in ["operation", "selection_operation", "program_edit"] {
                assert_eq!(
                    description["schemas"][api]["properties"]["kind"]["const"],
                    kind
                );
            }
            assert!(description["schemas"]["program_action"].is_null());
            assert!(description["schemas"]["program_edit"]["$defs"]["Scalar"].is_object());
            let mut params = description["contract"]["example"]["parameters"]["params"].clone();
            let _: crate::SelectionOperation =
                serde_json::from_value(json!({"kind":kind,"params":params})).unwrap();
            if kind == "inset_surface_region" {
                params["rings"][0]["width"] = json!({"parameter":"width"});
                params["rings"][0]["depth"] = json!({"parameter":"depth"});
                assert_eq!(
                    description["contract"]["limits"]["selected_faces"]["max"],
                    32
                );
            } else {
                params["width"] = json!({"parameter":"width"});
                params["profile"][1] = json!([{"parameter":"left"},{"parameter":"right"}]);
                assert_eq!(
                    description["contract"]["limits"]["selected_edges"]["max"],
                    64
                );
            }
            let edit: crate::program::Edit =
                serde_json::from_value(json!({"kind":kind,"params":params})).unwrap();
            assert_eq!(serde_json::to_value(edit).unwrap()["kind"], kind);
            assert!(
                description["contract"]["edge_roles"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("boundary"))
            );
            for role in ["created", "border"] {
                assert!(
                    description["contract"]["vertex_roles"]
                        .as_array()
                        .unwrap()
                        .contains(&json!(role))
                );
            }
        }
    }

    #[test]
    fn game_surface_and_edit_variants_have_contracts() {
        let contracts = bundle()["game_contracts"].clone();
        for schema in [
            serde_json::to_value(schemars::schema_for!(mesh_model::game::Surface)).unwrap(),
            serde_json::to_value(schemars::schema_for!(mesh_model::game::Edit)).unwrap(),
        ] {
            for variant in schema["oneOf"].as_array().unwrap() {
                let name = variant["properties"]["kind"]["const"].as_str().unwrap();
                assert!(contracts[name]["constraints"].is_string(), "{name}");
            }
        }
        assert!(contracts["stitch_mesh"].is_object());
        assert!(contracts["bridge_loops"].is_object());
    }
    #[test]
    fn every_operation_has_a_semantic_contract_and_deserializable_example() {
        let schema = serde_json::to_value(schemars::schema_for!(mesh_model::Operation)).unwrap();
        let contracts = contracts();
        let variants = schema["oneOf"].as_array().unwrap();
        assert_eq!(variants.len(), contracts.as_object().unwrap().len());
        for v in variants {
            let name = v["properties"]["kind"]["const"].as_str().unwrap();
            let c = &contracts[name];
            assert!(c["selection"].is_string(), "{name}");
            assert!(!c["constraints"].as_array().unwrap().is_empty(), "{name}");
            assert!(c["face_roles"].is_array(), "{name}");
            let op: mesh_model::Operation = serde_json::from_value(c["example"].clone())
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(serde_json::to_value(op).unwrap()["kind"], name);
        }
    }
    #[test]
    fn every_operation_contract_has_valid_tier_metadata() {
        let contracts = contracts();
        let map = contracts.as_object().unwrap();
        let valid_packs = [
            "site_building",
            "vegetation",
            "character_retopo",
            "quad_networks",
            "subdivision_fit",
        ];
        for (name, c) in map {
            let tier = c["tier"]
                .as_str()
                .unwrap_or_else(|| panic!("{name}: missing string tier"));
            assert!(
                matches!(tier, "core_v2" | "domain_pack" | "legacy"),
                "{name}: unexpected tier {tier:?}"
            );
            if tier == "domain_pack" {
                let pack = c["pack"]
                    .as_str()
                    .unwrap_or_else(|| panic!("{name}: domain_pack missing string pack"));
                assert!(
                    valid_packs.contains(&pack),
                    "{name}: unexpected pack {pack:?}"
                );
            }
            if let Some(target) = c.get("superseded_by") {
                let target = target
                    .as_str()
                    .unwrap_or_else(|| panic!("{name}: superseded_by must be a string"));
                assert!(
                    map.contains_key(target),
                    "{name}: superseded_by {target:?} does not exist in operation-contracts.json"
                );
                assert_ne!(target, name, "{name}: cannot supersede itself");
            }
        }
    }
    #[test]
    fn full_operation_source_reuse_preserves_independent_trees_and_errors() {
        let sources = [
            full_operation_source(),
            full_selection_source(),
            full_action_source(),
            full_edit_source(),
        ];
        let fresh = [
            serde_json::to_value(schemars::schema_for!(mesh_model::Operation)).unwrap(),
            serde_json::to_value(schemars::schema_for!(crate::SelectionOperation)).unwrap(),
            serde_json::to_value(schemars::schema_for!(crate::program::Action)).unwrap(),
            serde_json::to_value(schemars::schema_for!(crate::program::Edit)).unwrap(),
        ];
        for (cached, uncached) in sources.iter().zip(&fresh) {
            assert_eq!(*cached, uncached);
        }
        for name in [
            "append_profile",
            "boolean",
            "game_surface",
            "define_arc",
            "curve_repeat_resource",
        ] {
            let original = describe_operation(name).unwrap();
            let mut private = original.clone();
            private["schemas"]["operation"] = json!({"caller":"mutation"});
            private["contract"] = Value::Null;
            assert_ne!(private, original);
            assert_eq!(describe_operation(name).unwrap(), original, "{name}");
        }
        for (cached, uncached) in sources.iter().zip(&fresh) {
            assert_eq!(*cached, uncached);
        }
        assert_eq!(
            describe_operation("not_an_operation")
                .unwrap_err()
                .to_string(),
            r#"unknown operation "not_an_operation""#
        );
    }
}

#[cfg(test)]
mod borrowed_contract_tests {
    use super::*;
    #[test]
    fn borrowed_operation_contracts_match_frozen_registries_and_owned_mutation_is_independent() {
        let direct: Value = serde_json::from_str(include_str!("operation-contracts.json")).unwrap();
        let resources: Value =
            serde_json::from_str(include_str!("program-resource-contracts.json")).unwrap();
        assert_eq!(contracts_source(), &direct);
        assert_eq!(program_resource_contracts_source(), &resources);
        for (name, value) in direct.as_object().unwrap() {
            let borrowed = operation_contract(name).unwrap();
            assert_eq!(borrowed, value);
            assert!(std::ptr::eq(borrowed, operation_contract(name).unwrap()));
        }
        for (name, value) in resources.as_object().unwrap() {
            let borrowed = program_resource_contract(name).unwrap();
            assert_eq!(borrowed, value);
            assert!(std::ptr::eq(
                borrowed,
                program_resource_contract(name).unwrap()
            ));
        }
        let mut owned = contracts();
        owned["copy_face_region"]["example"] = json!({"caller":"private"});
        owned.as_object_mut().unwrap().remove("extrude");
        let mut owned_resources = program_resource_contracts();
        owned_resources["define_arc"]["example"] = Value::Null;
        assert_ne!(owned, direct);
        assert_ne!(owned_resources, resources);
        assert_eq!(contracts(), direct);
        assert_eq!(program_resource_contracts(), resources);
        assert!(operation_contract("not_an_operation").is_none());
        assert!(program_resource_contract("not_an_operation").is_none());
    }
    #[test]
    fn borrowed_operation_contracts_full_direct_resource_and_current_operations_are_identical() {
        for name in [
            "extrude",
            "copy_face_region",
            "attributed_boolean_solid",
            "inset_perforated_surface_region",
            "define_arc",
            "attributed_boolean_body",
        ] {
            let expected = program_resource_contract(name)
                .or_else(|| operation_contract(name))
                .unwrap();
            let result = describe_operation(name).unwrap();
            assert_eq!(&result["contract"], expected);
            if program_resource_contract(name).is_some() {
                assert!(result["schemas"]["operation"].is_null());
            } else {
                assert!(!result["schemas"]["operation"].is_null());
            }
            let mut private = result.clone();
            private["contract"] = Value::Null;
            assert_ne!(private, result);
            assert_eq!(&describe_operation(name).unwrap()["contract"], expected);
        }
        assert_eq!(
            describe_operation("not_an_operation")
                .unwrap_err()
                .to_string(),
            r#"unknown operation "not_an_operation""#
        );
    }
}
