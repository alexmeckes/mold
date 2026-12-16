//! Strict JSON-lines request types, bounded framing, and structured errors.
use crate::MAX_LINE;
use mesh_document::{Command as DocumentCommand, RevisionRef};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{self, BufRead},
    path::PathBuf,
};

/// Controls response construction; omitted detail preserves the complete response.
#[derive(
    Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ResponseDetail {
    #[default]
    Full,
    Compact,
}

fn compact_response_detail() -> ResponseDetail {
    ResponseDetail::Compact
}

/// Controls capabilities response detail; omitted detail preserves the complete response.
#[derive(
    Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CapabilitiesDetail {
    #[default]
    Full,
    Compact,
    CoreV2,
}

// Serde also accepts unit variants as objects like {"compact":null}. The
// capabilities request permits only the strings in its generated schema.
fn capabilities_detail_string<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<CapabilitiesDetail, D::Error> {
    use serde::de::IntoDeserializer;
    CapabilitiesDetail::deserialize(String::deserialize(deserializer)?.into_deserializer())
}

/// OBJ has no standard unit metadata; this declares the exported coordinate convention.
#[derive(Debug, Default, Clone, Copy, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ObjUnits {
    #[default]
    Model,
    Metres,
}

fn identity_obj_scale() -> f64 {
    1.0
}

/// Opaque preview factors, with linear RGB (or RGBA with alpha exactly one).
#[derive(Debug, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ViewMaterial {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_color: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metallic: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub roughness: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_color_texture: Option<ViewTexture>,
}

#[derive(Debug, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ViewTexture {
    pub path: PathBuf,
}
fn view_materials<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<BTreeMap<u32, ViewMaterial>, D::Error> {
    // String keys also work through serde's internally tagged request buffer.
    let values = BTreeMap::<String, ViewMaterial>::deserialize(d)?;
    values
        .into_iter()
        .map(|(key, material)| {
            let id = key.parse::<u32>().map_err(serde::de::Error::custom)?;
            if key != id.to_string() {
                return Err(serde::de::Error::custom(
                    "material keys must be canonical unsigned decimals",
                ));
            }
            let valid_factor = |v: &f64| v.is_finite() && (0.0..=1.0).contains(v);
            if material.base_color.as_ref().is_some_and(|c| {
                !matches!(c.len(), 3 | 4)
                    || !c.iter().all(valid_factor)
                    || (c.len() == 4 && c[3] != 1.0)
            }) || material.metallic.as_ref().is_some_and(|v| !valid_factor(v))
                || material
                    .roughness
                    .as_ref()
                    .is_some_and(|v| !valid_factor(v))
            {
                return Err(serde::de::Error::custom(
                    "view material requires linear RGB or opaque RGBA and factors in 0..1",
                ));
            }
            Ok((id, material))
        })
        .collect()
}

/// Limit command discovery to one typed request envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CommandScope {
    TopLevel,
    Transaction,
    AssetTransaction,
}

// Schemars emits the canonical field only. Match Serde's exactly-one spelling rule.
fn describe_command_schema(schema: &mut schemars::Schema) {
    let object = schema.ensure_object();
    let properties = &mut object["properties"];
    properties["name"] = properties["command_name"].clone();
    if let Some(required) = object["required"].as_array_mut() {
        required.retain(|field| field != "command_name");
    }
    object.insert(
        "oneOf".into(),
        json!([{"required":["command_name"]}, {"required":["name"]}]),
    );
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Request {
    AssetBegin {
        expected_revision: u64,
    },
    AssetInspect {
        #[serde(default)]
        detail: ResponseDetail,
    },
    AssetInspectSubassemblies {
        expected_revision: u64,
    },
    AssetApply {
        request_id: String,
        expected_revision: u64,
        commands: Vec<mesh_document::local_parts::Command>,
    },
    AssetPreview {
        expected_revision: u64,
        commands: Vec<mesh_document::local_parts::Command>,
    },
    AssetPrepare {
        expected_revision: u64,
        commands: Vec<mesh_document::local_parts::Command>,
    },
    AssetCommit {
        token: String,
        request_id: String,
    },
    AssetDiscard {
        token: String,
    },
    /// Read one published part program in the named asset snapshot.
    AssetInspectPartProgram {
        expected_asset_id: String,
        expected_revision: u64,
        part: String,
        #[serde(default = "compact_response_detail")]
        detail: ResponseDetail,
    },
    /// Sample a named path from an actual published ordinary part, in part-local coordinates.
    AssetInspectPartPath {
        expected_asset_id: String,
        expected_revision: u64,
        part: String,
        name: String,
        #[serde(default)]
        distances: Vec<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parameterization: Option<mesh_document::program_paths::PathParameterization>,
    },
    AssetGetMesh {
        part: String,
    },
    AssetResolveTarget {
        expected_revision: u64,
        part: String,
        target: mesh_document::program::Target,
    },
    AssetAssemble {},
    AssetInspectPathPattern {
        expected_revision: u64,
        pattern: String,
    },
    AssetInspectClosedPathPattern {
        expected_revision: u64,
        pattern: String,
    },
    AssetInspectSurfacePattern {
        expected_revision: u64,
        pattern: String,
    },
    AssetInspectSurfaceSockets {
        expected_revision: u64,
    },
    AssetInspectClearance {
        expected_revision: u64,
        params: mesh_model::assembly_clearance::Params,
    },
    AssetExportGlb {
        path: PathBuf,
        #[serde(default)]
        options: mesh_model::game::export::Options,
    },
    AssetSave {
        path: PathBuf,
    },
    /// Same full-history native asset envelope as asset_save, without indentation.
    AssetSaveCompact {
        path: PathBuf,
    },
    AssetLoad {
        expected_revision: u64,
        path: PathBuf,
        #[serde(default)]
        detail: ResponseDetail,
    },
    AssetUndo {
        expected_revision: u64,
    },
    AssetRedo {
        expected_revision: u64,
    },
    PreciseBegin {
        expected_revision: u64,
    },
    PreciseInspect {},
    PreciseInspectSection {
        expected_revision: u64,
        target: mesh_document::program::Target,
        plane: mesh_model::precise::cutting::Plane,
    },
    PreciseInspectFeatures {
        expected_revision: u64,
    },
    PreciseInspectFairing {
        expected_revision: u64,
        target: mesh_document::program::Target,
        operation: Box<mesh_document::SelectionOperation>,
    },
    PreciseGetMesh {},
    PreciseExportGlb {
        expected_revision: u64,
        path: PathBuf,
        target: mesh_document::program::Target,
        placement: [f64; 3],
        max_world_error: f64,
        #[serde(default)]
        options: mesh_model::game::export::Options,
    },
    PreciseInspectSurfaceFit {
        expected_revision: u64,
        target: mesh_document::program::Target,
        operation: Box<mesh_document::SelectionOperation>,
    },
    PreciseInspectSurfaceFitConflicts {
        expected_revision: u64,
        target: mesh_document::program::Target,
        operation: Box<mesh_document::SelectionOperation>,
    },
    PreciseStartSurfaceFit {
        expected_revision: u64,
        target: mesh_document::program::Target,
        operation: Box<mesh_document::SelectionOperation>,
        max_work: u64,
    },
    PrecisePollSurfaceFit {
        job_id: u64,
    },
    PreciseCancelSurfaceFit {
        job_id: u64,
    },
    PreciseInspectInfluence {
        expected_revision: u64,
        target: mesh_document::program::Target,
        #[serde(default)]
        pins: Option<String>,
        samples: Vec<mesh_document::program_constrained_form::Position<String, f64, f32>>,
    },
    PreciseResolve {
        target: mesh_document::program::Target,
    },
    PreciseApply {
        request_id: String,
        expected_revision: u64,
        commands: Vec<DocumentCommand>,
    },
    PrecisePrepare {
        request_id: String,
        expected_revision: u64,
        commands: Vec<DocumentCommand>,
    },
    PreciseCommit {
        token: String,
    },
    PreciseDiscard {
        token: String,
    },
    PreciseUndo {
        expected_revision: u64,
    },
    PreciseRedo {
        expected_revision: u64,
    },
    PreciseSave {
        path: PathBuf,
    },
    PreciseLoad {
        path: PathBuf,
        expected_revision: u64,
    },
    ResolveTarget {
        expected_revision: u64,
        target: mesh_document::program::Target,
    },
    Preflight {
        expected_revision: u64,
        request: Box<crate::agent_api::PreflightRequest>,
    },
    /// Read one complete ordinary face, from published content or a live preview.
    InspectFace {
        expected_document_id: String,
        expected_revision: u64,
        #[serde(default)]
        token: Option<String>,
        target: mesh_document::program::Target,
        /// Whole-face corner budget, including holes; 1..=256, never truncates.
        #[serde(default = "crate::face_inspection::corner_limit")]
        max_corners: usize,
    },
    /// Read an exact ordinary section without baking or publishing the program.
    InspectSection {
        expected_revision: u64,
        target: mesh_document::program::Target,
        plane: mesh_model::plane_trim::Plane,
        #[serde(default)]
        token: Option<String>,
    },
    InspectRegion {
        expected_revision: u64,
        target: mesh_document::program::Target,
        #[serde(default = "crate::agent_api::detail_limit")]
        detail_limit: usize,
    },
    InspectPreview {
        token: String,
        #[serde(default)]
        target: Option<mesh_document::program::Target>,
        #[serde(default = "crate::agent_api::detail_limit")]
        detail_limit: usize,
    },
    ViewPreview {
        /// Opt into a lossless normal dictionary when its JSON is smaller.
        #[serde(default)]
        compact_normals: bool,
        token: String,
        path: PathBuf,
        #[serde(default, deserialize_with = "view_materials")]
        materials: BTreeMap<u32, ViewMaterial>,
        #[serde(default)]
        overlays: Vec<crate::agent_api::Overlay>,
    },
    /// Find canonical ordinary operations and typed profile-shape routes; never executes edits.
    SearchOperations {
        /// 1..64 ASCII bytes: letters, digits, spaces, underscores and hyphens.
        #[schemars(length(min = 1, max = 64))]
        query: String,
        #[serde(default = "crate::operation_search::default_limit")]
        #[schemars(range(min = 1, max = 8))]
        limit: usize,
    },
    DescribeTask {
        /// Ordinary modeling task or a documented alias; see capabilities.task_discovery.
        task: String,
    },
    #[schemars(transform = describe_command_schema)]
    DescribeCommand {
        /// JSONL or nested ordinary/asset transaction command; also accepts the `name` alias.
        #[serde(alias = "name")]
        command_name: String,
        /// Omit to prefer top-level, then ordinary transaction, then asset transaction commands.
        #[serde(default)]
        scope: Option<CommandScope>,
        /// Compact returns field summaries; full returns complete typed schemas.
        #[serde(default)]
        detail: ResponseDetail,
    },
    Character {
        expected_revision: u64,
        request: Box<crate::character::CharacterRequest>,
    },
    CharacterSurface {
        expected_revision: u64,
        request: Box<crate::character::SurfaceRequest>,
    },
    Query {
        query: mesh_model::queries::Query,
    },
    /// Read-only represented-f64 artifact audit, independent of session mode.
    VerifyExport {
        request: crate::export_checks::ExportCheckRequest,
    },
    /// One ordinary-document measurement, guarded by both identity and revision.
    MeasureGeometry {
        expected_document_id: String,
        expected_revision: u64,
        specification: Value,
        #[serde(deserialize_with = "crate::export_checks::lossless_scale")]
        metres_per_model_unit: f64,
        #[serde(default)]
        sample_order: Option<Value>,
    },
    RayCast {
        origin: [f64; 3],
        direction: [f64; 3],
    },
    Nearest {
        point: [f64; 3],
    },
    Intersections {},
    ImportObj {
        path: PathBuf,
        expected_revision: u64,
        #[serde(default)]
        options: mesh_model::obj::ImportOptions,
    },
    /// Return the session catalog, compact session facts, or the Agent Kernel v2 core catalog.
    Capabilities {
        #[serde(default, deserialize_with = "capabilities_detail_string")]
        detail: CapabilitiesDetail,
    },
    Schema {},
    DescribeOperation {
        operation: String,
        #[serde(default)]
        detail: ResponseDetail,
    },
    InspectProgramProfile {
        program: mesh_document::program::Program,
        name: String,
    },
    InspectProgramOpenSection {
        program: mesh_document::program::Program,
        name: String,
    },
    /// Inspect the published ordinary program without inspecting its mesh.
    InspectProgram {
        expected_document_id: String,
        expected_revision: u64,
        #[serde(default = "compact_response_detail")]
        detail: ResponseDetail,
    },
    /// Read one named path from the published ordinary program at this identity/revision.
    InspectDocumentPath {
        expected_document_id: String,
        expected_revision: u64,
        name: String,
        #[serde(default)]
        distances: Vec<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parameterization: Option<mesh_document::program_paths::PathParameterization>,
    },
    InspectProgramPath {
        program: mesh_document::program::Program,
        name: String,
        #[serde(default)]
        distances: Vec<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parameterization: Option<mesh_document::program_paths::PathParameterization>,
    },
    InspectProgramCurve {
        program: mesh_document::program::Program,
        name: String,
    },
    Inspect {
        #[serde(default)]
        detail: ResponseDetail,
    },
    InspectMeshQuality {
        expected_revision: u64,
        /// Explicit immutable ordinary represented reference; no implicit baseline.
        #[serde(default)]
        reference: Option<mesh_model::PolyMesh>,
        #[serde(default)]
        options: mesh_model::quality::Options,
    },
    /// Exact identity-based attribute audit of explicit immutable ordinary meshes.
    InspectAttributePreservation {
        expected_revision: u64,
        reference: mesh_model::PolyMesh,
        #[serde(default)]
        candidate: Option<mesh_model::PolyMesh>,
        #[serde(default)]
        options: mesh_model::attribute_preservation::Options,
        /// Exact retained prepared candidate; mutually exclusive with candidate.
        #[serde(default)]
        token: Option<String>,
    },
    History {},
    Apply {
        #[serde(default)]
        detail: ResponseDetail,
        request_id: String,
        expected_revision: u64,
        commands: Vec<DocumentCommand>,
    },
    Prepare {
        #[serde(default)]
        detail: ResponseDetail,
        request_id: String,
        expected_revision: u64,
        commands: Vec<DocumentCommand>,
    },
    Commit {
        #[serde(default)]
        detail: ResponseDetail,
        token: String,
    },
    Discard {
        token: String,
    },
    SelectNormal {
        request_id: String,
        expected_revision: u64,
        name: String,
        normal: [f64; 3],
        min_dot: f64,
    },
    Resolve {
        name: String,
    },
    CheckRef {
        reference: RevisionRef,
    },
    Undo {
        expected_revision: u64,
    },
    Redo {
        expected_revision: u64,
    },
    Save {
        path: PathBuf,
    },
    SaveCompact {
        path: PathBuf,
    },
    SaveWithDimensionTarget {
        path: PathBuf,
        expected_revision: u64,
        target: serde_json::Map<String, serde_json::Value>,
    },
    ReadDimensionTarget {},
    SaveCurrent {
        path: PathBuf,
    },
    SaveBinary {
        path: String,
    },
    Load {
        path: PathBuf,
        expected_revision: u64,
        #[serde(default)]
        detail: ResponseDetail,
    },
    LoadBinary {
        path: String,
        expected_revision: u64,
        #[serde(default)]
        detail: ResponseDetail,
    },
    ExtractRegion {
        selection: String,
        cap: mesh_model::game::RegionCap,
    },
    ProjectSurfacePath {
        selection: String,
        path: Vec<[f32; 3]>,
        closed: bool,
        direction: [f32; 3],
        max_distance: f32,
    },
    InspectSurfaceAttachments {
        selection: String,
        params: mesh_model::surface_attach::SurfaceAttachParams,
    },
    InspectFittedPanel {
        selection: String,
        target_selection: String,
        params: mesh_model::fitted_panel::Params,
    },
    InspectProjection {
        selection: String,
        points: Vec<[f32; 3]>,
        projection: mesh_model::conform::Projection,
        max_distance: f32,
        normal_policy: mesh_model::conform::NormalPolicy,
        ambiguity: mesh_model::conform::AmbiguityPolicy,
    },
    InspectSurfaceSupport {
        target_selection: String,
        params: mesh_model::surface_support::SurfaceSupportParams,
    },
    AssessUvQuality {
        expected_revision: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        token: Option<String>,
        selection: String,
        options: mesh_model::game::uv_quality::Options,
    },
    UvDiagnostics {
        selection: String,
        channel: u32,
        texture_size: [u32; 2],
    },
    PoseAssembly {
        assembly: mesh_document::assembly::Spec,
        rig: mesh_model::articulated::Rig,
        #[serde(default)]
        values: BTreeMap<String, f32>,
    },
    SampleAssemblyClip {
        assembly: mesh_document::assembly::Spec,
        rig: mesh_model::articulated::Rig,
        clip: String,
        time: f32,
    },
    ExportArticulatedGlb {
        path: PathBuf,
        assembly: mesh_document::assembly::Spec,
        rig: mesh_model::articulated::Rig,
        #[serde(default)]
        values: BTreeMap<String, f32>,
        #[serde(default)]
        options: mesh_model::game::export::Options,
    },
    InspectAssemblyClearance {
        assembly: mesh_document::assembly::Spec,
        params: mesh_model::assembly_clearance::Params,
    },
    Assemble {
        assembly: mesh_document::assembly::Spec,
    },
    ExportAssemblyGlb {
        path: PathBuf,
        assembly: mesh_document::assembly::Spec,
        #[serde(default)]
        options: mesh_model::game::export::Options,
    },
    BuildCollision {
        spec: mesh_model::collision::Spec,
    },
    CollisionRayCast {
        spec: mesh_model::collision::Spec,
        origin: [f64; 3],
        direction: [f64; 3],
    },
    ExportGlb {
        path: PathBuf,
        #[serde(default)]
        options: mesh_model::game::export::Options,
    },
    GetMesh {},
    ShadingFrames {},
    ExportQualityLod {
        #[serde(default)]
        texture_files: BTreeMap<String, PathBuf>,
        expected_revision: u64,
        path: String,
        options: mesh_model::game::derived::QualityLodExportOptions,
    },
    VerifyQualityLodExport {
        #[serde(default)]
        texture_files: BTreeMap<String, PathBuf>,
        expected_revision: u64,
        path: String,
        options: mesh_model::game::derived::QualityLodExportOptions,
    },
    DeriveQualityLod {
        expected_revision: u64,
        options: mesh_model::game::derived::QualityLodPipelineOptions,
    },
    RepairTriangleQuality {
        expected_revision: u64,
        options: mesh_model::game::derived::TriangleQualityRepairOptions,
    },
    RepairMeshQuality {
        expected_revision: u64,
        options: mesh_model::game::derived::QualityRepairOptions,
    },
    InspectLodFeasibility {
        targets: Vec<usize>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_error: Option<f32>,
        #[serde(default)]
        method: mesh_model::game::derived::LodMethod,
    },
    GenerateLods {
        targets: Vec<usize>,
        max_error: f32,
        #[serde(default)]
        options: Option<mesh_model::game::derived::LodOptions>,
        #[serde(default)]
        assessment: Option<mesh_model::game::derived::LodAssessmentOptions>,
    },
    CollisionProxies {
        min_thickness: f32,
    },
    ExportObj {
        path: PathBuf,
        /// Emit the kernel's actual triangles for every logical face.
        #[serde(default)]
        triangulated: bool,
        #[serde(default)]
        units: ObjUnits,
        /// Positive finite conversion to metres; requires units: metres unless identity.
        #[serde(default = "identity_obj_scale")]
        metres_per_model_unit: f64,
    },
    View {
        /// Opt into a lossless normal dictionary when its JSON is smaller.
        #[serde(default)]
        compact_normals: bool,
        path: PathBuf,
        #[serde(default, deserialize_with = "view_materials")]
        materials: BTreeMap<u32, ViewMaterial>,
    },
}
/// Drain a complete line into a reusable buffer while retaining at most MAX_LINE
/// bytes, including EOF without a newline. An oversized line cannot desynchronize
/// the next request. Returns `Ok(Some(oversized))` or `Ok(None)` on clean EOF.
pub(crate) fn read_request_into(
    reader: &mut impl BufRead,
    line: &mut Vec<u8>,
) -> io::Result<Option<bool>> {
    line.clear();
    let mut oversized = false;
    let mut any = false;
    loop {
        let buffer = reader.fill_buf()?;
        if buffer.is_empty() {
            return Ok(any.then_some(oversized));
        }
        any = true;
        let end = buffer.iter().position(|b| *b == b'\n');
        let n = end.map_or(buffer.len(), |i| i + 1);
        let piece = &buffer[..n];
        if line.len().saturating_add(piece.len()) > MAX_LINE {
            oversized = true;
        }
        if !oversized {
            line.extend_from_slice(piece);
        }
        reader.consume(n);
        if end.is_some() {
            return Ok(Some(oversized));
        }
    }
}
/// Drain a complete line while retaining at most MAX_LINE bytes, including EOF
/// without a newline. An oversized line cannot desynchronize the next request.
#[allow(dead_code)]
pub(crate) fn read_request(reader: &mut impl BufRead) -> io::Result<Option<(Vec<u8>, bool)>> {
    let mut line = Vec::new();
    Ok(read_request_into(reader, &mut line)?.map(|oversized| (line, oversized)))
}
/// Move an already normalized payload into its envelope without rebuilding it.
pub(crate) fn success_response(result: Value) -> Value {
    let mut response = json!({"ok":true});
    response["result"] = result;
    response
}
pub(crate) fn diagnostic(error: &(dyn std::error::Error + 'static)) -> Value {
    if let Some(error) = error.downcast_ref::<mesh_model::export_checks::MeasurementError>() {
        return error
            .diagnostic
            .clone()
            .unwrap_or_else(|| json!({"code":"invalid_measurement", "condition":error.message}));
    }
    use mesh_document::DocumentError;
    use mesh_model::ModelError;
    if let Some(error) = error.downcast_ref::<mesh_document::schema::UnknownOperation>() {
        let mut result = json!({"code":"unknown_operation","operation":error.operation,"condition":error.to_string(),"remedy":"search canonical direct/resource names and nested profile forms with search_operations; capabilities.operations lists direct operations; capabilities.task_discovery lists construction routes"});
        crate::agent_api::add_task_lookup_guidance(&mut result, &error.operation);
        crate::operation_search::add_lookup_guidance(&mut result, &error.operation);
        crate::agent_api::add_reduction_lookup_guidance(&mut result, &error.operation);
        return result;
    }
    if let Some(error) = error.downcast_ref::<crate::agent_api::UnknownCommand>() {
        let mut result = json!({"code":"unknown_command","command":error.0,"condition":error.to_string(),"remedy":"discover commands with capabilities.task_discovery or describe_command"});
        crate::agent_api::add_command_lookup_guidance(&mut result, &error.0);
        crate::agent_api::add_reduction_lookup_guidance(&mut result, &error.0);
        return result;
    }
    if let Some(error) = error.downcast_ref::<ModelError>() {
        return match error {
            ModelError::Diagnostic(detail) => {
                serde_json::to_value(detail).expect("diagnostic serializes")
            }
            ModelError::Intersection { diagnostics, .. } => {
                json!({"code":"geometric_intersection","condition":"surface contact outside shared topology","entity_scope":"unpublished_candidate","intersections":diagnostics,"remedy":"For unintended collisions, inspect the reported intersections and revise the intended edit. For intentionally overlapping separate parts, stage nonintersecting source parts, then use assemble/export_assembly_glb with explicit instance placements that preserve the original authored placements. For a connected mesh, use supported integrated or Boolean modeling. Published geometry is unchanged; do not relax tolerances or automatically retry."})
            }
            ModelError::Unsupported(message) => {
                json!({"code":"unsupported_operation","condition":message})
            }
            ModelError::Invalid(message) => json!({"code":"invalid_geometry","condition":message}),
        };
    }
    if let Some(error) = error.downcast_ref::<mesh_document::local_parts::AssetError>() {
        return match error {
            mesh_document::local_parts::AssetError::Part { part, source } => {
                json!({"code":"asset_part_failed","part":part,"entity_scope":"unpublished_asset_candidate","cause":diagnostic(source)})
            }
            mesh_document::local_parts::AssetError::Document(source) => diagnostic(source),
        };
    }
    if let Some(error) = error.downcast_ref::<DocumentError>() {
        return match error {
            DocumentError::Goals(report) => {
                json!({"code":"goal_failed","entity_scope":"unpublished_candidate","report":report,"remedy":"inspect the failed goals and revise the intended edit; published state is unchanged"})
            }
            DocumentError::Program {
                step,
                condition,
                candidates,
                candidate_count,
                source,
            } => {
                json!({"code":"program_failed","step":step,"condition":condition,
                    "candidate_count":candidate_count,"candidates":candidates,
                    "entity_scope":"unpublished_candidate",
                    "cause":source.as_deref().map(|e|diagnostic(e)),
                    "remedy":"revise parameters or the named step; the published document is unchanged"})
            }
            DocumentError::Model(source) => diagnostic(source),
            DocumentError::Operation {
                index,
                operation,
                source,
            } => {
                let mut d = diagnostic(source);
                d["operation_index"] = json!(index);
                d["operation"] = json!(operation);
                d
            }
            DocumentError::Stale => {
                json!({"code":"stale_revision","condition":"document ownership or revision changed","remedy":"inspect the current document and resolve selections again"})
            }
            DocumentError::RequestConflict => {
                json!({"code":"request_conflict","condition":"request ID already belongs to different commands"})
            }
            DocumentError::RequestRetired => {
                json!({"code":"request_retired","condition":"request ID was consumed before the current-state checkpoint; its replay receipt is no longer retained","remedy":"inspect the saved state; use a new request ID only for a genuinely new edit"})
            }
            DocumentError::Execution { backend, reason } => {
                json!({"code":"execution_failure","backend":backend,"condition":reason})
            }
            _ => json!({"code":"document_error","condition":error.to_string()}),
        };
    }
    if let Some(error) = error.downcast_ref::<mesh_model::obj::ImportError>() {
        return json!({"code":"obj_import","entity_scope":"unpublished_import","detail":error});
    }
    if let Some(error) = error.downcast_ref::<serde_json::Error>() {
        return json!({"code":"invalid_json","line":error.line(),"column":error.column(),"condition":error.to_string()});
    }
    json!({"code":"invalid_request","condition":error.to_string()})
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compact_normals_requests_are_explicit_and_typed() {
        for command in ["view", "view_preview"] {
            let mut request = json!({"command":command,"path":"view.html"});
            if command == "view_preview" {
                request["token"] = json!("preview");
            }
            for value in [None, Some(json!(false)), Some(json!(true))] {
                if let Some(value) = &value {
                    request["compact_normals"] = value.clone();
                }
                let parsed: Request = serde_json::from_value(request.clone()).unwrap();
                let compact = match parsed {
                    Request::View {
                        compact_normals, ..
                    }
                    | Request::ViewPreview {
                        compact_normals, ..
                    } => compact_normals,
                    _ => unreachable!(),
                };
                assert_eq!(compact, value == Some(json!(true)));
            }
            for value in [json!("true"), json!(1), Value::Null] {
                request["compact_normals"] = value;
                assert!(serde_json::from_value::<Request>(request.clone()).is_err());
            }
        }
    }
    #[test]
    fn view_material_requests() {
        for command in ["view", "view_preview"] {
            let mut request = json!({"command":command,"path":"view.html"});
            if command == "view_preview" {
                request["token"] = json!("preview");
            }
            assert!(serde_json::from_value::<Request>(request.clone()).is_ok());
            request["materials"] = json!({"7":{"base_color":[0.2,0.3,0.4],"metallic":0.6,"roughness":0.4,"base_color_texture":{"path":"image.png"}}});
            let parsed = serde_json::from_value::<Request>(request.clone()).unwrap();
            let materials = match parsed {
                Request::View { materials, .. } | Request::ViewPreview { materials, .. } => {
                    materials
                }
                _ => unreachable!(),
            };
            assert_eq!(materials[&7].metallic, Some(0.6));
            assert_eq!(
                materials[&7].base_color_texture.as_ref().unwrap().path,
                PathBuf::from("image.png")
            );
            for invalid in [
                json!({"7":{"metallic":1.1}}),
                json!({"7":{"roughness":-0.1}}),
                json!({"7":{"base_color":[0.2,0.3,0.4,0.5]}}),
                json!({"7":{"base_color":[0.2,0.3]}}),
                json!({"7":{"base_color_texture":"image.png"}}),
                json!({"7":{"base_color_texture":{"url":"image.png"}}}),
                json!({"7":{"base_color_texture":{"path":"image.png","extra":true}}}),
                json!({"07":{"metallic":0.5}}),
                json!({"4294967296":{"metallic":0.5}}),
            ] {
                request["materials"] = invalid;
                assert!(serde_json::from_value::<Request>(request.clone()).is_err());
            }
        }
    }
    #[test]
    fn success_envelope_preserves_normalized_wire_bytes() {
        let payload = json!({
            "vertices":{"2":[0.1_f32,-0.0_f32,1.0000000000000002_f64],"10":[]},
            "ids":[9_007_199_254_740_993_u64,u64::MAX],
            "escaped":"quote\" slash\\ newline\n unicode λ",
            "optional":null,
            "nested":[{"valid":false}]
        });
        let expected = serde_json::to_vec(&json!({"ok":true,"result":payload})).unwrap();
        let actual = serde_json::to_vec(&success_response(payload)).unwrap();
        assert_eq!(actual, expected);
        let wire = String::from_utf8(actual).unwrap();
        assert!(wire.contains("18446744073709551615"));
        assert!(wire.contains("9007199254740993"));
        assert!(wire.contains("0.10000000149011612,-0.0,1.0000000000000002"));
        assert!(wire.contains("\"vertices\":{\"10\":[],\"2\":"));
    }
    #[test]
    fn oversized_request_is_drained() {
        let mut bytes = vec![b'x'; MAX_LINE + 7];
        bytes.extend(b"\n{\"command\":\"capabilities\"}\n");
        let mut reader = io::Cursor::new(bytes);
        assert!(read_request(&mut reader).unwrap().unwrap().1);
        let (next, oversized) = read_request(&mut reader).unwrap().unwrap();
        assert!(!oversized);
        assert!(matches!(
            serde_json::from_slice(&next).unwrap(),
            Request::Capabilities {
                detail: CapabilitiesDetail::Full,
            }
        ));
    }
    #[test]
    fn strict_request_schema() {
        assert!(
            serde_json::from_str::<Request>(r#"{"command":"inspect","unexpected":true}"#).is_err()
        );
    }
}
