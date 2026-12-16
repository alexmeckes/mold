//! Explicit local-part asset namespace. Each part retains its own ordinary document.
use super::*;
use mesh_document::local_parts::{
    AssetDocument, CompactInspection, Inspection, PartTargetResolution, Preview, Receipt,
};
use serde::Serialize;

#[derive(Serialize, schemars::JsonSchema)]
pub(crate) struct PrepareResult {
    token: String,
    preview: Preview,
}
#[derive(Serialize, schemars::JsonSchema)]
pub(crate) struct DiscardResult {
    discarded: bool,
}
#[derive(Serialize, schemars::JsonSchema)]
pub(crate) struct InspectionResult {
    #[serde(flatten)]
    inspection: Inspection,
    geometry: String,
    backend: String,
}
#[derive(Serialize, schemars::JsonSchema)]
pub(crate) struct CompactInspectionResult {
    #[serde(flatten)]
    inspection: CompactInspection,
    geometry: String,
    backend: String,
}
#[derive(Serialize, schemars::JsonSchema)]
#[serde(untagged)]
pub(crate) enum InspectionResponse {
    Full(Box<InspectionResult>),
    Compact(CompactInspectionResult),
}
#[derive(Serialize, schemars::JsonSchema)]
pub(crate) struct PartTriangulation {
    positions: Vec<[f32; 3]>,
    triangles: Vec<[u32; 3]>,
    triangle_faces: Vec<mesh_model::FaceId>,
}
#[derive(Serialize, schemars::JsonSchema)]
pub(crate) struct PartProgramResult<'a> {
    asset_id: &'a str,
    revision: u64,
    part: &'a str,
    source: compact_response::ProgramInspection<'a>,
}
#[derive(Serialize, schemars::JsonSchema)]
pub(crate) struct PartPathResult<'a> {
    asset_id: &'a str,
    revision: u64,
    part: &'a str,
    document_id: &'a str,
    part_revision: u64,
    path: &'a str,
    coordinate_space: &'static str,
    entity_scope: &'static str,
    executor: &'static str,
    published: bool,
    report: mesh_document::program_paths::PathReport,
}
#[derive(Serialize, schemars::JsonSchema)]
pub(crate) struct MeshResult<'a> {
    asset_id: String,
    revision: u64,
    part: String,
    document_id: String,
    part_revision: u64,
    mesh: &'a PolyMesh,
    triangulation: PartTriangulation,
}
#[derive(Serialize, schemars::JsonSchema)]
pub(crate) struct ApplyResult {
    asset_id: String,
    revision: u64,
    receipt: Receipt,
}
#[derive(Serialize, schemars::JsonSchema)]
pub(crate) struct AssemblyResult<'a> {
    asset_id: String,
    revision: u64,
    executor: String,
    assembly: &'a mesh_model::assembly::Output,
    hierarchy: &'a mesh_model::subassemblies::Output,
}
#[derive(Serialize, schemars::JsonSchema)]
pub(crate) struct ClearanceSource {
    part: String,
    document_id: String,
    part_revision: u64,
}
#[derive(Serialize, schemars::JsonSchema)]
pub(crate) struct ClearanceResult {
    asset_id: String,
    revision: u64,
    instance_sources: std::collections::BTreeMap<String, ClearanceSource>,
    report: mesh_model::assembly_clearance::Report,
}
#[derive(Serialize, schemars::JsonSchema)]
pub(crate) struct SaveResult {
    asset_id: String,
    revision: u64,
    path: PathBuf,
    format: String,
}
#[derive(Serialize, schemars::JsonSchema)]
pub(crate) struct ExportResult {
    asset_id: String,
    revision: u64,
    path: PathBuf,
    format: String,
    executor: String,
    parts: usize,
    instances: usize,
}

pub(super) fn is_asset(r: &Request) -> bool {
    matches!(
        r,
        Request::AssetBegin { .. }
            | Request::AssetInspect { .. }
            | Request::AssetInspectSubassemblies { .. }
            | Request::AssetApply { .. }
            | Request::AssetPreview { .. }
            | Request::AssetPrepare { .. }
            | Request::AssetCommit { .. }
            | Request::AssetDiscard { .. }
            | Request::AssetInspectPartProgram { .. }
            | Request::AssetInspectPartPath { .. }
            | Request::AssetGetMesh { .. }
            | Request::AssetResolveTarget { .. }
            | Request::AssetAssemble {}
            | Request::AssetInspectPathPattern { .. }
            | Request::AssetInspectClosedPathPattern { .. }
            | Request::AssetInspectSurfacePattern { .. }
            | Request::AssetInspectSurfaceSockets { .. }
            | Request::AssetInspectClearance { .. }
            | Request::AssetExportGlb { .. }
            | Request::AssetSave { .. }
            | Request::AssetSaveCompact { .. }
            | Request::AssetLoad { .. }
            | Request::AssetUndo { .. }
            | Request::AssetRedo { .. }
    )
}
fn doc(s: &Session) -> Result<&AssetDocument> {
    s.asset
        .as_ref()
        .ok_or_else(|| "no asset document; use asset_begin or asset_load".into())
}
fn guard(s: &Session, expected: u64) -> Result<()> {
    if doc(s)?.revision() != expected {
        return Err(mesh_document::DocumentError::Stale.into());
    }
    Ok(())
}
fn guarded_part<'a>(
    s: &'a Session,
    expected_asset_id: &str,
    expected_revision: u64,
    part: &str,
    inspection: &str,
) -> Result<(&'a AssetDocument, &'a mesh_document::Document)> {
    let asset = doc(s)?;
    if expected_asset_id != asset.id() {
        return Err(format!("part {inspection} inspection belongs to another asset").into());
    }
    guard(s, expected_revision)?;
    Ok((asset, asset.part(part)?))
}
fn empty_ordinary(s: &Session) -> Result<()> {
    let c = s.document.content();
    if s.precise.is_some()
        || s.document.revision() != 0
        || !c.mesh.vertices.is_empty()
        || !c.mesh.edges.is_empty()
        || !c.mesh.faces.is_empty()
        || !c.selections.is_empty()
        || !c.outputs.is_empty()
        || !c.components.is_empty()
        || c.program.is_some()
        || !s.document.history().is_empty()
        || !s.pending.is_empty()
    {
        return Err("asset entry requires an empty ordinary session with no history or pending previews; start a fresh session".into());
    }
    Ok(())
}
fn inspect(s: &Session) -> Result<Value> {
    Ok(serde_json::to_value(InspectionResponse::Full(Box::new(
        InspectionResult {
            inspection: doc(s)?.inspect(),
            geometry: "local_parts_v1".into(),
            backend: Executor::backend_name(&s.backend).into(),
        },
    )))?)
}
fn inspect_with_detail(s: &Session, detail: protocol::ResponseDetail) -> Result<Value> {
    if detail == protocol::ResponseDetail::Full {
        return inspect(s);
    }
    Ok(serde_json::to_value(InspectionResponse::Compact(
        CompactInspectionResult {
            inspection: doc(s)?.inspect_compact(),
            geometry: "local_parts_v1".into(),
            backend: Executor::backend_name(&s.backend).into(),
        },
    ))?)
}
pub(super) fn execute(s: &mut Session, r: Request) -> Result<Value> {
    Ok(match r {
        Request::AssetBegin { expected_revision } => {
            if s.asset.is_some() {
                return Err("asset document already active".into());
            }
            s.guard(expected_revision)?;
            empty_ordinary(s)?;
            s.asset = Some(AssetDocument::new()?);
            inspect(s)?
        }
        Request::AssetInspect { detail } => inspect_with_detail(s, detail)?,
        Request::AssetInspectSubassemblies { expected_revision } => {
            serde_json::to_value(doc(s)?.inspect_subassemblies(expected_revision)?)?
        }
        Request::AssetApply {
            request_id,
            expected_revision,
            commands,
        } => {
            let asset = s.asset.as_mut().ok_or("no asset document")?;
            let receipt = asset.apply(expected_revision, request_id, commands, &mut s.backend)?;
            serde_json::to_value(ApplyResult {
                asset_id: asset.id().into(),
                revision: asset.revision(),
                receipt,
            })?
        }
        Request::AssetPreview {
            expected_revision,
            commands,
        } => {
            let asset = s.asset.as_ref().ok_or("no asset document")?;
            serde_json::to_value(asset.preview(expected_revision, commands, &mut s.backend))?
        }
        Request::AssetPrepare {
            expected_revision,
            commands,
        } => {
            if s.asset_pending.is_some() {
                return Err(
                    "asset pending candidate capacity reached; commit or discard it first".into(),
                );
            }
            let asset = s.asset.as_ref().ok_or("no asset document")?;
            let (prepared, preview) = asset.prepare(expected_revision, commands, &mut s.backend)?;
            let token = format!("asset-{}-{}", s.asset_token_namespace, s.next_token);
            s.next_token = s
                .next_token
                .checked_add(1)
                .ok_or("asset prepare token counter exhausted")?;
            let result = serde_json::to_value(PrepareResult {
                token: token.clone(),
                preview,
            })?;
            s.asset_pending = Some((token, prepared));
            result
        }
        Request::AssetCommit { token, request_id } => {
            if let Some((committed_request, result)) = s.asset_committed.get(&token) {
                if committed_request != &request_id {
                    return Err(
                        "asset commit token already committed with a different request_id".into(),
                    );
                }
                return Ok(result.clone());
            }
            if s.asset_committed.values().any(|(id, _)| id == &request_id) {
                return Err("asset commit request_id already bound to a different token".into());
            }
            if s.asset_committed.len() >= 1024 {
                return Err("asset commit replay ledger limit 1024 reached".into());
            }
            let (pending_token, prepared) = s
                .asset_pending
                .as_ref()
                .ok_or("unknown asset prepare token")?;
            if pending_token != &token {
                return Err("unknown asset prepare token".into());
            }
            let asset = s.asset.as_mut().ok_or("no asset document")?;
            let receipt = asset.commit_prepared(prepared, request_id.clone())?;
            let result = serde_json::to_value(ApplyResult {
                asset_id: asset.id().into(),
                revision: asset.revision(),
                receipt,
            })?;
            s.asset_pending = None;
            s.asset_committed
                .insert(token, (request_id, result.clone()));
            result
        }
        Request::AssetDiscard { token } => {
            if s.asset_pending.as_ref().map(|(t, _)| t) != Some(&token) {
                return Err("unknown asset prepare token".into());
            }
            s.asset_pending = None;
            serde_json::to_value(DiscardResult { discarded: true })?
        }
        Request::AssetInspectPartProgram {
            expected_asset_id,
            expected_revision,
            part,
            detail,
        } => {
            let (asset, document) =
                guarded_part(s, &expected_asset_id, expected_revision, &part, "program")?;
            json!(PartProgramResult {
                asset_id: asset.id(),
                revision: asset.revision(),
                part: &part,
                source: compact_response::inspect_program(
                    document,
                    document.id(),
                    document.revision(),
                    detail,
                )?,
            })
        }
        Request::AssetInspectPartPath {
            expected_asset_id,
            expected_revision,
            part,
            name,
            distances,
            parameterization,
        } => {
            let (asset, document) =
                guarded_part(s, &expected_asset_id, expected_revision, &part, "path")?;
            let report = document.inspect_document_path_with_parameterization(
                document.id(),
                document.revision(),
                &name,
                &distances,
                parameterization,
            )?;
            serde_json::to_value(PartPathResult {
                asset_id: asset.id(),
                revision: asset.revision(),
                part: &part,
                document_id: document.id(),
                part_revision: document.revision(),
                path: &name,
                coordinate_space: "part_local",
                entity_scope: "published",
                executor: "cpu_diagnostic",
                published: false,
                report,
            })?
        }
        Request::AssetGetMesh { part } => {
            let asset = doc(s)?;
            let document = asset.part(&part)?;
            let triangles = mesh_model::triangulate(document.mesh())?;
            serde_json::to_value(MeshResult {
                asset_id: asset.id().into(),
                revision: asset.revision(),
                part,
                document_id: document.id().into(),
                part_revision: document.revision(),
                mesh: document.mesh(),
                triangulation: PartTriangulation {
                    positions: triangles.mesh.positions,
                    triangles: triangles.mesh.triangles,
                    triangle_faces: triangles.triangle_faces,
                },
            })?
        }
        Request::AssetResolveTarget {
            expected_revision,
            part,
            target,
        } => {
            guard(s, expected_revision)?;
            serde_json::to_value(doc(s)?.resolve_target(&part, &target)?)?
        }
        Request::AssetAssemble {} => {
            let asset = doc(s)?;
            let hierarchy = asset.resolve_hierarchy()?;
            serde_json::to_value(AssemblyResult {
                asset_id: asset.id().into(),
                revision: asset.revision(),
                executor: "cpu_assembly".into(),
                assembly: &hierarchy.assembly,
                hierarchy: &hierarchy,
            })?
        }
        Request::AssetInspectPathPattern {
            expected_revision,
            pattern,
        } => serde_json::to_value(doc(s)?.inspect_path_pattern(expected_revision, &pattern)?)?,
        Request::AssetInspectClosedPathPattern {
            expected_revision,
            pattern,
        } => {
            serde_json::to_value(doc(s)?.inspect_closed_path_pattern(expected_revision, &pattern)?)?
        }
        Request::AssetInspectSurfacePattern {
            expected_revision,
            pattern,
        } => serde_json::to_value(doc(s)?.inspect_surface_pattern(expected_revision, &pattern)?)?,
        Request::AssetInspectSurfaceSockets { expected_revision } => {
            serde_json::to_value(doc(s)?.inspect_surface_sockets(expected_revision)?)?
        }
        Request::AssetInspectClearance {
            expected_revision,
            params,
        } => {
            guard(s, expected_revision)?;
            let asset = doc(s)?;
            let output = asset.resolve()?;
            let report = mesh_model::assembly_clearance::inspect(&output, &params)?;
            let instance_sources = output
                .instances
                .iter()
                .map(|instance| {
                    let document = asset.part(&instance.part)?;
                    Ok((
                        instance.name.clone(),
                        ClearanceSource {
                            part: instance.part.clone(),
                            document_id: document.id().into(),
                            part_revision: document.revision(),
                        },
                    ))
                })
                .collect::<Result<_>>()?;
            serde_json::to_value(ClearanceResult {
                asset_id: asset.id().into(),
                revision: asset.revision(),
                instance_sources,
                report,
            })?
        }
        Request::AssetExportGlb { path, options } => {
            let asset = doc(s)?;
            let output = asset.resolve_hierarchy()?;
            let bytes = mesh_model::game::assembly_export::glb_subassemblies(&output, &options)?;
            std::fs::write(&path, bytes)?;
            serde_json::to_value(ExportResult {
                asset_id: asset.id().into(),
                revision: asset.revision(),
                path,
                format: "glb".into(),
                executor: "cpu_export".into(),
                parts: output.assembly.parts.len(),
                instances: output.assembly.instances.len(),
            })?
        }
        request @ (Request::AssetSave { .. } | Request::AssetSaveCompact { .. }) => {
            let asset = doc(s)?;
            let (path, compact) = match request {
                Request::AssetSave { path } => (path, false),
                Request::AssetSaveCompact { path } => (path, true),
                _ => unreachable!(),
            };
            if compact {
                asset.save_compact(&path)?;
            } else {
                asset.save(&path)?;
            }
            serde_json::to_value(SaveResult {
                asset_id: asset.id().into(),
                revision: asset.revision(),
                path,
                format: "local_parts_v1".into(),
            })?
        }
        Request::AssetLoad {
            expected_revision,
            path,
            detail,
        } => {
            if s.asset.is_some() {
                guard(s, expected_revision)?;
            } else {
                s.guard(expected_revision)?;
                empty_ordinary(s)?;
            }
            let asset = AssetDocument::load(path)?;
            s.asset = Some(asset);
            s.asset_pending = None;
            s.asset_committed.clear();
            inspect_with_detail(s, detail)?
        }
        Request::AssetUndo { expected_revision } => {
            s.asset
                .as_mut()
                .ok_or("no asset document")?
                .undo(expected_revision)?;
            inspect(s)?
        }
        Request::AssetRedo { expected_revision } => {
            s.asset
                .as_mut()
                .ok_or("no asset document")?
                .redo(expected_revision)?;
            inspect(s)?
        }
        _ => return Err("expected explicit asset request".into()),
    })
}

/// Namespace metadata is available before entry and remains scoped while active.
pub(crate) fn metadata(active: bool) -> Value {
    json!({
        "active":active,"geometry":"local_parts_v1","part_geometry":"ordinary_polygon_mesh",
        "logical_face_normals":{"normal_policy":"logical_face","capability_when_retained":"logical_face_normals_v1","sources":["surface patterns","surface sockets","embedded ordinary part commands/programs/history"],"normal":"whole represented polygon area including holes; shading independent; accepted warped faces use aggregate orientation","witnesses":"existing hit/normal face and triangle attribution remain; normal_vertices is a triangle witness, not the complete normal source","compatibility":"conditional native flag; hit_triangle/interpolated_smooth and untouched assets keep their existing behavior and outer capability vectors"},
        "commands":["asset_begin","asset_inspect","asset_inspect_subassemblies","asset_apply","asset_preview","asset_prepare","asset_commit","asset_discard","asset_inspect_part_program","asset_inspect_part_path","asset_get_mesh","asset_resolve_target","asset_assemble","asset_inspect_path_pattern","asset_inspect_closed_path_pattern","asset_inspect_surface_pattern","asset_inspect_surface_sockets","asset_inspect_clearance","asset_export_glb","asset_save","asset_save_compact","asset_load","asset_undo","asset_redo"],
        "asset_commands":["define_part","edit_part","remove_part","set_instances","set_patterns","set_surface_sockets","set_parametric","set_asset_parameters","set_groups","set_group_instances","set_group_patterns"],
        "entry":"asset_begin or asset_load in an empty ordinary session; no active precise document or pending previews",
        "source_coordinates":"independent part-local Documents; source IDs may overlap across parts",
        "targets":"explicit part name, count-checked semantic target, part document identity and revision",
        "programs":"ordinary Scalar programs only; precise geometry is a separate namespace",
        "placement":"explicit assembly instances; local source meshes are neither staged nor merged; repeated instances share a part",
        "mutation":"atomic bounded command batch through the configured executor; parameter bindings regenerate affected parts only; no cross-part intersection audit",
        "parametric":{"capability":"parametric_local_parts_v1","parameters":"bounded shared f64 values and explicit acyclic derived expressions","expressions":["literal","reference","add","subtract","multiply","divide","negate"],"bindings":["part_parameter","instance_translation","socket_translation","instance_rotation"],"translation_tolerance":"instance_translation and socket_translation require an explicit finite nonnegative absolute f64-to-f32 conversion tolerance per component; finite/range/nonzero-underflow guards also apply","rotation":"instance_rotation evaluates an absolute pivoted axis-angle in radians from an immutable base_frame; requires asset_patterns_v1, finite f64 pivot, unit axis (squared length error at most 1e-10) and explicit conversion tolerance; conflicts with a translation binding on the same instance","inspection":["parametric","evaluated_parameters","dependency_graph"],"updates":"set_asset_parameters validates and publishes affected part programs, translations, rotations and patterns together","limits":{"values":128,"bindings":512,"expression_nodes":4096,"expression_depth":32}},
        "patterns":{"capability":"asset_patterns_v1","command":"set_patterns","kinds":["linear","grid","radial","path","closed_path","surface"],"counts":"expressions must evaluate to exact integers in 0..1024; grid products and all generated plus authored instances remain bounded by 1024","names":"linear/radial/path/closed_path/surface NAME[I]; grid NAME[ROW,COLUMN]; collisions with authored names reject","placement":"each member derives from base_frame; linear/grid vector spacing and radial pivoted axis-angle use authored f64 arithmetic before one checked ordinary Frame conversion; radial axes must be unit length within 1e-10 squared-length error","tolerance":"explicit finite nonnegative per-component f64-to-f32 conversion bound; range/nonzero-underflow and proper rotation guards remain","expression_budget":"4096 nodes and depth 32 shared across derived expressions, bindings and patterns","inspection":["patterns","pattern_membership","instances","authored_instances","path_patterns","closed_path_patterns","surface_patterns"],"member_controls":"optional expression translation and pivoted rotation on the pattern apply to every member before spacing/orbit; direct bindings to generated members reject","path":{"capability":"curve_asset_patterns_v1","resource":"named curve or path in an explicit part's retained ordinary program; resource.frame maps samples to assembly coordinates independently of source part instances","domain":"legacy resource.kind path/curve uses open sampled chord distance and length; explicit clothoid kind uses ideal source arclength","distribution":"count places exact integer count stations across the margin-trimmed interval; spacing places stations by positive physical chord distance with no endpoint fitting","margins":"start_margin and end_margin are nonnegative expression distances bounded by sampled length","orientation":["fixed_up","transported"],"frame":"authored source_forward/source_up, target_up, anchor and roll; base_frame composes as a source-local adjustment after path alignment; degenerate frames reject","inspection":"asset_inspect_path_pattern requires current expected_revision and pattern name; legacy reports expose sampled distance/incoming tangent; clothoid reports parameterization=ideal_clothoid_arclength and analytic forward, with the same identity/revision and frame fields","clothoid":{"source":"direct top-level ordinary define_clothoid","orientation":"fixed_up only; target_up parallel or antiparallel to transformed plane normal within normalized cross magnitude1e-6","source_intervals":"2..512","native_capability":"analytic_clothoid_asset_patterns_v1"},"limits":{"instances":1024,"sampled_points":257}},"limits":{"patterns":128,"instances":1024,"count_per_axis":1024,"expression_nodes":4096,"expression_depth":32}},
        "closed_path_patterns":{"capability":"closed_asset_patterns_v1","command":"set_patterns kind:closed_path","resource":"named CLOSED cubic curve in an explicit ordinary part program; resource.kind must be curve; independent explicit resource.frame, no instance placement lookup","domain":"3..256 distinct cyclic sampled points, including the closing chord; sampled-polyline distances and tangents, not analytic cubic arclength","distribution":"count exact0..1024 uses i*length/count without duplicate endpoint; spacing keep_spacing uses ceil(length/spacing) stations and retains a residual closing gap; require_exact requires an exact integer length/spacing in 1..1024 without rounding","offset":"finite signed physical-distance expression wraps cyclically; authored and wrapped offsets are inspectable; nonfinite, duplicate or out-of-domain wrapped stations reject without seam repair","orientation":["fixed_up","transported"],"seam":["distribute","require_closure with explicit finite nonnegative angular tolerance"],"frame_seam":"transport traverses every chord and closing corner; distribute applies residual correction over physical distance from the original resource seam; fixed_up retains no transported residual or closure correction","coordinates":"report coordinate_space asset; canonical wrapped distances and incoming chord tangents, including closing-chord tangent at distance zero","inspection":"asset_inspect_closed_path_pattern requires current revision and pattern name; returns source/instance identities and revisions, positions, frames, cyclic gaps and seam residual/closure error","preview":"changes.closed_path_patterns contains unpublished_asset_candidate reports; candidate identities/revisions must not be used as current published references","limits":{"sampled_points":256,"instances":1024,"patterns":128,"expression_nodes":4096,"expression_depth":32}},
        "surface_attachments":{"capability":"surface_asset_attachments_v1","commands":["set_patterns kind:surface","set_surface_sockets","asset_inspect_surface_pattern","asset_inspect_surface_sockets"],"executor":"cpu_diagnostic","target":"explicit part and count-checked face target resolved after candidate geometry edits; target.frame maps surface-local hits to assembly coordinates independently of every instance","samples":"1..16 authored f64 surface-local sample origins; nearest or directional projection onto represented triangles with explicit normal/ambiguity policies and f32 max_distance in (0,1e6]; directional axes are f32; misses reject","frames":"source_up aligns normal; target_forward projects in the target-local tangent plane; positive roll rotates forward toward cross(normal,forward); signed normal_offset and roll expressions; common immutable base adjustment composes after alignment before explicit target.frame, with one checked ordinary frame conversion","sockets":"set_surface_sockets replaces all retained geometry-derived local socket definitions; each targets its own part with one sample, forward, normal_offset, roll and explicit tolerance; derived socket frames support existing assembly snaps","inspection":["surface_patterns","surface_sockets","surface_socket_definitions"],"coordinate_spaces":"origin/contact use target_part_local; pattern frame_space is asset; socket frame_space is part_local","witnesses":"face/normal_face/feature vertex IDs retain source part identity/revision; contact_vertices/normal_vertices are explicit source-ID triangle triples; triangle/normal_triangle indices address the selected target triangulation at that revision","revision_guard":"inspector expected_revision must equal current asset revision; reports retain both source and instanced part identities/revisions","preview":"candidate reports are unpublished_asset_candidate diagnostics; face/triangle IDs must not be treated as current published references","limits":{"samples_per_pattern":16,"target_triangles":2048,"surface_socket_definitions":128,"sockets_per_part":128,"instances":1024,"expression_nodes":4096,"expression_depth":32}},
        "subassemblies":{"limits":{"groups":128,"patterns":128,"members_per_group":1024,"sockets_per_group":128,"root_placements":1024,"final_leaves":1024,"nesting_depth":8,"hierarchy_nodes":9216,"expression_nodes":4096,"expression_depth":32},"capability":"asset_subassemblies_v1","commands":["set_groups","set_group_instances","set_group_patterns","asset_inspect_subassemblies"],"definitions":"reusable groups collect named instance and pattern prototypes and explicit nested group instances; consumed prototypes do not also emit at the asset root","origin":"authored f64 origin in prototype coordinates; member frames and sockets are mapped through its inverse before each group placement","placement":"proper rigid authored f64 frames and same-scope earlier-visible-sibling socket snaps with optional authored f64 offset (identity by default); hierarchy composes in f64 before checked ordinary leaf-frame conversion","patterns":["linear","grid","radial"],"shared_sources":"all group copies reference the same part documents and shared asset expression graph; per-copy geometry overrides are not supported","inspection":"asset_inspect_subassemblies requires the current expected_revision; groups/group_instances/group_patterns are authored definitions; resolved contains placed hierarchy and structured paths; entity_scope/coordinate_space/dependency_graph and part_sources scope reports","paths":"typed path segment arrays identify hierarchy locations without string parsing; node.instance maps leaves to flattened instance names; paths and geometry references remain revision scoped","preview":"asset_preview returns candidate changes and explicitly unpublished scoped hierarchy/source diagnostics without publishing, history, request ledger or commit token","native":"asset_save retains definitions, shared programs and history; retained group state or commands require asset_subassemblies_v1","export":"GLB retains group nodes and reuses each source part mesh; clearance uses the same flattened leaf placements","guide":"docs/subassemblies.md"},
        "batch_part_scope":"at most one define_part/edit_part/remove_part per part name per batch; combine ordinary commands in edit_part.commands",
        "limits":{"parts":128,"instances":1024,"commands_per_batch":128,"history":128,"request_records":1024,"sockets_per_part":128},
        "assembly":"CPU placement resolution and GLB export; overlaps between instances are allowed, not welded or certified for clearance",
        "clearance":{"command":"asset_inspect_clearance","executor":"cpu_diagnostic","read_only":true,"revision_guard":"expected_revision must equal current asset revision","scope":"resolved local-part instances; report witnesses require asset identity/revision and instance_sources part document identity/revision","decision":"inspect report classification and nullable clearance_pass; successful request alone does not certify clearance","limits":{"pairs":mesh_model::assembly_clearance::MAX_PAIRS,"triangles_per_part":mesh_model::assembly_clearance::MAX_TRIANGLES_PER_PART,"triangle_pairs":mesh_model::assembly_clearance::MAX_TRIANGLE_PAIRS,"containment_work":mesh_model::assembly_clearance::MAX_CONTAINMENT_WORK,"input_entities":131072}},
        "persistence":"native asset includes all ordinary part documents and retained asset placement/history",
        "prepared_candidate":{"commands":["asset_prepare","asset_commit","asset_discard"],"capacity":1,"prepare":"retains a validated unpublished candidate and returns token plus preview; failed preparation retains nothing","commit":"publishes retained candidate without geometry execution; revision and runtime asset identity guarded; failures retain candidate for retry or discard","retry":"successful token and matching request_id returns its exact cached result, even after another edit; different request_id or reused request_id with a different token rejects; at most 1024 receipts; load clears tokens","lifetime":"session only; asset replacement invalidates all tokens; save does not persist candidates"},
        "recovery":"asset_undo and asset_redo; asset_preview privately executes and validates a candidate without publishing, history, request ledger or a commit token",
        "preview_permitted":true,
        "preview":{"read_only":true,"executor":"configured ordinary part executor","revision_guard":"expected_revision must equal the current asset revision; invalid or stale candidates return valid:false and a diagnostic","changes":["affected_parts","moved_instances","added_instances","removed_instances","changed_sockets","path_patterns","closed_path_patterns","surface_patterns","surface_sockets","subassemblies"],"path_patterns":"candidate-only station diagnostics; candidate part identities/revisions are unpublished and must not be used as current published references","surface_attachments":"candidate-only contact witnesses, frames and part identities/revisions; scopes are unpublished_asset_candidate","diagnostics":"part and nested source retain ordinary geometry failure scope where available","commit":"submit the same commands through asset_apply with a current revision and request_id; previews provide no commit token"},
        "revision_guard":"new request IDs require current asset revision; identical retained request IDs replay before revision check",
        "reference_scope":"IDs require asset identity/revision plus part document identity/revision; preserve lossless u64 IDs"
    })
}
pub(super) fn capabilities(s: &Session) -> Value {
    let mut catalog = crate::capabilities::describe(&s.document, &s.backend);
    catalog.as_object_mut().unwrap().remove("local_parts");
    let asset = s.asset.as_ref().expect("active asset checked by caller");
    json!({
        "protocol_schema":1,"asset_id":asset.id(),"revision":asset.revision(),
        "geometry":"local_parts_v1","backend":Executor::backend_name(&s.backend),
        "adapter":s.backend.adapter_info(),"operations":catalog["operations"],
        "schema_command":"schema","describe_operation_command":"describe_operation",
        "describe_command_command":"describe_command","task_discovery":crate::agent_api::task_catalog(),"local_parts":metadata(true),
        "ordinary_part_capabilities_scope":"ordinary modeling catalog for asset_apply define_part/edit_part; ordinary inspection/export session routes reject while the asset is active",
        "ordinary_part_capabilities":catalog
    })
}
pub(crate) fn inspection_detail_contract() -> Value {
    json!({
        "default":"full",
        "full":"unchanged complete asset inspection, including parameters and authored/evaluated structures",
        "compact":"same typed bounded status on asset_load and asset_inspect: asset_id/revision, undo/redo, geometry/backend, stored counts and per-part identity/revision/mesh/program counts",
        "instance_count":"stored expanded direct/pattern instances, matching full instances length; group counts are separate, not flattened hierarchy leaves",
        "program":"step_count and parameter_count only; omitted when no active program",
        "construction":"stored validated Snapshot only; no full inspection, expression/frame evaluation or mesh arrays",
        "load_validation":"unchanged native validation, scope and expected_revision guard; compact changes only response construction"
    })
}
pub(crate) fn result_schema(name: &str) -> Option<Value> {
    let schema = match name {
        "asset_inspect" | "asset_load" => schemars::schema_for!(InspectionResponse),
        "asset_begin" | "asset_undo" | "asset_redo" => schemars::schema_for!(InspectionResult),
        "asset_apply" | "asset_commit" => schemars::schema_for!(ApplyResult),
        "asset_prepare" => schemars::schema_for!(PrepareResult),
        "asset_discard" => schemars::schema_for!(DiscardResult),
        "asset_preview" => schemars::schema_for!(Preview),
        "asset_inspect_part_program" => schemars::schema_for!(PartProgramResult<'_>),
        "asset_inspect_part_path" => schemars::schema_for!(PartPathResult<'_>),
        "asset_get_mesh" => schemars::schema_for!(MeshResult<'_>),
        "asset_resolve_target" => schemars::schema_for!(PartTargetResolution),
        "asset_assemble" => schemars::schema_for!(AssemblyResult<'_>),
        "asset_inspect_subassemblies" => {
            schemars::schema_for!(mesh_document::local_parts::SubassembliesInspection)
        }
        "asset_inspect_path_pattern" => {
            schemars::schema_for!(mesh_document::local_parts::PathPatternInspection)
        }
        "asset_inspect_closed_path_pattern" => {
            schemars::schema_for!(mesh_document::local_parts::ClosedPathPatternInspection)
        }
        "asset_inspect_surface_pattern" => {
            schemars::schema_for!(mesh_document::local_parts::SurfacePatternInspection)
        }
        "asset_inspect_surface_sockets" => {
            schemars::schema_for!(mesh_document::local_parts::SurfaceSocketsInspection)
        }
        "asset_inspect_clearance" => schemars::schema_for!(ClearanceResult),
        "asset_save" | "asset_save_compact" => schemars::schema_for!(SaveResult),
        "asset_export_glb" => schemars::schema_for!(ExportResult),
        _ => return None,
    };
    Some(serde_json::to_value(schema).expect("asset schema serializes"))
}

#[cfg(test)]
mod transport_tests {
    use super::*;

    #[test]
    fn borrowed_asset_payloads_preserve_normalized_wire_bytes() {
        let mut mesh = PolyMesh {
            next_id: u64::MAX,
            ..PolyMesh::default()
        };
        let positions = vec![[0.1_f32, -0.0, 0.3], [1.2, 2.3, 3.4]];
        mesh.vertices.insert(mesh_model::VertexId(2), positions[0]);
        mesh.vertices.insert(mesh_model::VertexId(10), positions[1]);
        let part = "part\"\\\nλ";
        let triangulation = PartTriangulation {
            positions,
            triangles: vec![],
            triangle_faces: vec![mesh_model::FaceId(9_007_199_254_740_993)],
        };
        let legacy = json!({
            "asset_id":"asset", "revision":u64::MAX, "part":part,
            "document_id":"document", "part_revision":9_007_199_254_740_993_u64,
            "mesh":mesh, "triangulation":triangulation
        });
        let borrowed = serde_json::to_value(MeshResult {
            asset_id: "asset".into(),
            revision: u64::MAX,
            part: part.into(),
            document_id: "document".into(),
            part_revision: 9_007_199_254_740_993,
            mesh: &mesh,
            triangulation,
        })
        .unwrap();
        assert_eq!(
            serde_json::to_vec(&borrowed).unwrap(),
            serde_json::to_vec(&legacy).unwrap()
        );

        let hierarchy = mesh_model::subassemblies::Output {
            assembly: mesh_model::assembly::Output {
                parts: BTreeMap::from([(
                    part.into(),
                    mesh_model::assembly::ResolvedPart {
                        mesh,
                        pivot: [0.1, -0.0, 0.3],
                        sockets: BTreeMap::new(),
                    },
                )]),
                instances: vec![],
            },
            nodes: vec![],
        };
        let legacy = json!({
            "asset_id":"asset", "revision":u64::MAX, "executor":"cpu_assembly",
            "assembly":hierarchy.assembly, "hierarchy":hierarchy
        });
        let borrowed = serde_json::to_value(AssemblyResult {
            asset_id: "asset".into(),
            revision: u64::MAX,
            executor: "cpu_assembly".into(),
            assembly: &hierarchy.assembly,
            hierarchy: &hierarchy,
        })
        .unwrap();
        assert_eq!(
            serde_json::to_vec(&borrowed).unwrap(),
            serde_json::to_vec(&legacy).unwrap()
        );
    }
}
