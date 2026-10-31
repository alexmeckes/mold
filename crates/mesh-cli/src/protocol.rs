//! Strict JSON-lines request types, bounded framing, and structured errors.
use crate::MAX_LINE;
use mesh_document::{Command as DocumentCommand, RevisionRef};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{self, BufRead},
    path::PathBuf,
};

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Request {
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
        token: String,
        path: PathBuf,
        #[serde(default)]
        overlays: Vec<crate::agent_api::Overlay>,
    },
    DescribeCommand {
        command_name: String,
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
    Capabilities {},
    Schema {},
    DescribeOperation {
        operation: String,
    },
    InspectProgramProfile {
        program: mesh_document::program::Program,
        name: String,
    },
    InspectProgramOpenSection {
        program: mesh_document::program::Program,
        name: String,
    },
    InspectProgramPath {
        program: mesh_document::program::Program,
        name: String,
        #[serde(default)]
        distances: Vec<f64>,
    },
    InspectProgramCurve {
        program: mesh_document::program::Program,
        name: String,
    },
    Inspect {},
    History {},
    Apply {
        request_id: String,
        expected_revision: u64,
        commands: Vec<DocumentCommand>,
    },
    Prepare {
        request_id: String,
        expected_revision: u64,
        commands: Vec<DocumentCommand>,
    },
    Commit {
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
    SaveCurrent {
        path: PathBuf,
    },
    Load {
        path: PathBuf,
        expected_revision: u64,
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
    GenerateLods {
        targets: Vec<usize>,
        max_error: f32,
    },
    CollisionProxies {
        min_thickness: f32,
    },
    ExportObj {
        path: PathBuf,
    },
    View {
        path: PathBuf,
    },
}
/// Drain a complete line while retaining at most MAX_LINE bytes, including EOF
/// without a newline. An oversized line cannot desynchronize the next request.
pub(crate) fn read_request(reader: &mut impl BufRead) -> io::Result<Option<(Vec<u8>, bool)>> {
    let mut line = Vec::new();
    let mut oversized = false;
    let mut any = false;
    loop {
        let buffer = reader.fill_buf()?;
        if buffer.is_empty() {
            return Ok(any.then_some((line, oversized)));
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
            return Ok(Some((line, oversized)));
        }
    }
}
pub(crate) fn diagnostic(error: &(dyn std::error::Error + 'static)) -> Value {
    use mesh_document::DocumentError;
    use mesh_model::ModelError;
    if let Some(error) = error.downcast_ref::<mesh_document::schema::UnknownOperation>() {
        return json!({"code":"unknown_operation","operation":error.operation,"condition":error.to_string(),"remedy":"discover valid names with capabilities.operations or schema"});
    }
    if let Some(error) = error.downcast_ref::<ModelError>() {
        return match error {
            ModelError::Diagnostic(detail) => {
                serde_json::to_value(detail).expect("diagnostic serializes")
            }
            ModelError::Intersection { diagnostics, .. } => {
                json!({"code":"geometric_intersection","condition":"surface contact outside shared topology","entity_scope":"unpublished_candidate","intersections":diagnostics,"remedy":"reduce the displacement or choose a region that does not cross another surface"})
            }
            ModelError::Unsupported(message) => {
                json!({"code":"unsupported_operation","condition":message})
            }
            ModelError::Invalid(message) => json!({"code":"invalid_geometry","condition":message}),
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
    fn oversized_request_is_drained() {
        let mut bytes = vec![b'x'; MAX_LINE + 7];
        bytes.extend(b"\n{\"command\":\"capabilities\"}\n");
        let mut reader = io::Cursor::new(bytes);
        assert!(read_request(&mut reader).unwrap().unwrap().1);
        let (next, oversized) = read_request(&mut reader).unwrap().unwrap();
        assert!(!oversized);
        assert!(matches!(
            serde_json::from_slice(&next).unwrap(),
            Request::Capabilities {}
        ));
    }
    #[test]
    fn strict_request_schema() {
        assert!(
            serde_json::from_str::<Request>(r#"{"command":"inspect","unexpected":true}"#).is_err()
        );
    }
}
