#![forbid(unsafe_code)]
//! Validated polygon documents with private preparation and revision-guarded publication.
//! Execution is supplied by the caller; this crate never selects a fallback backend.
use mesh_model::{
    BooleanKind, EdgeId, FaceId, FaceShading, Operation, OperationPlan, PolyMesh, QuadDiagonal,
    VertexId,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};
pub mod assembly;
pub mod program;
pub mod program_detail;
pub mod program_game;
pub mod schema;
const SCHEMA: u32 = 1;
const OPERATION_VERSION: u32 = 1;
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
static NEXT_DOCUMENT: AtomicU64 = AtomicU64::new(1);
#[derive(Debug, thiserror::Error)]
pub enum DocumentError {
    #[error("construction program {step:?}: {condition}")]
    Program {
        step: Option<String>,
        condition: String,
        candidates: Vec<EntityRef>,
        candidate_count: usize,
        #[source]
        source: Option<Box<DocumentError>>,
    },
    #[error("model: {0}")]
    Model(#[source] mesh_model::ModelError),
    #[error("operation {index}: {source}")]
    Operation {
        index: usize,
        operation: Box<Operation>,
        #[source]
        source: mesh_model::ModelError,
    },
    #[error("executor {backend}: {reason}")]
    Execution { backend: String, reason: String },
    #[error("stale transaction or transaction belongs to another document")]
    Stale,
    #[error("request ID was already used with different commands")]
    RequestConflict,
    #[error("invalid document: {0}")]
    Invalid(String),
    #[error("nothing to undo/redo")]
    NoHistory,
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}
pub type Result<T> = std::result::Result<T, DocumentError>;
/// The production adapter must identify its actual backend. Reference executors
/// are appropriate for tests/oracles, never silently substituted by the document.
pub trait Executor {
    fn backend_name(&self) -> &str;
    fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String>;
    /// Production adapters retain structured geometric failures from actual
    /// output validation. Existing adapters can keep their string error API.
    fn execute_detailed(
        &mut self,
        plan: &OperationPlan,
    ) -> std::result::Result<PolyMesh, ExecutionFailure> {
        self.execute(plan).map_err(ExecutionFailure::Backend)
    }
}
#[derive(Debug, thiserror::Error)]
pub enum ExecutionFailure {
    #[error("{0}")]
    Backend(String),
    #[error(transparent)]
    Model(#[from] mesh_model::ModelError),
}
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(
    tag = "kind",
    content = "id",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum EntityRef {
    Vertex(VertexId),
    Edge(EdgeId),
    Face(FaceId),
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub entities: Vec<EntityRef>,
}
impl Selection {
    pub fn faces(ids: impl IntoIterator<Item = FaceId>) -> Self {
        Self {
            entities: ids.into_iter().map(EntityRef::Face).collect(),
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    DefineProgram {
        program: program::Program,
    },
    SetParameters {
        values: BTreeMap<String, f64>,
    },
    ReplaceProgram {
        program: program::Program,
    },
    BakeProgram {},
    SelectQuery {
        name: String,
        query: mesh_model::queries::Query,
    },
    SelectNormal {
        name: String,
        normal: [f64; 3],
        min_dot: f64,
    },
    ApplyToSelection {
        name: String,
        operation: SelectionOperation,
        #[serde(default)]
        output_prefix: Option<String>,
    },
    Operation {
        operation: Operation,
        #[serde(default)]
        output_prefix: Option<String>,
    },
    SetSelection {
        name: String,
        selection: Selection,
    },
    SelectOutput {
        name: String,
        role: String,
    },
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EntityKind {
    Vertex,
    Edge,
    Face,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SelectionOperation {
    Game {
        edit: mesh_model::game::Edit,
    },
    FaceFeature {
        feature: mesh_model::mechanical::MechanicalFeature,
        anchor: [f32; 3],
        tangent: [f32; 3],
        offset: [f32; 3],
        material: u32,
    },
    PrismaticFillet {
        width: f32,
        segments: u32,
    },
    FilletEdges {
        radius: f32,
        segments: u32,
    },
    InsetRegion {
        distance: f32,
    },
    ExtrudeRegion {
        distance: f32,
    },
    FilletNetwork {
        radius: f32,
        segments: u32,
    },
    ProfileOffsetMiter {
        distance: f32,
    },
    ProfileOffset {
        distance: f32,
    },
    HollowExtrude {
        height: f32,
        wall: f32,
        floor: f32,
    },
    ClosedSweep {
        path: Vec<[f32; 3]>,
        initial_up: [f32; 3],
        twist_degrees: f32,
    },
    ChamferNetwork {
        width: f32,
    },
    Deform {
        deformation: mesh_model::deform::Deformation,
    },
    Mirror {
        origin: [f32; 3],
        normal: [f32; 3],
        keep_original: bool,
    },
    LinearArray {
        offset: [f32; 3],
        count: u32,
    },
    RadialArray {
        axis_origin: [f32; 3],
        axis_direction: [f32; 3],
        step_degrees: f32,
        count: u32,
    },
    PanelSeat {
        params: mesh_model::panel_seat::Params,
    },
    FittedPanel {
        target_selection: String,
        params: mesh_model::fitted_panel::Params,
    },
    ShellFinish {
        params: mesh_model::shell_finish::ShellParams,
    },
    SurfaceAttach {
        target_selection: String,
        params: mesh_model::surface_attach::SurfaceAttachParams,
    },
    CurveRepeat {
        params: mesh_model::curve_repeat::CurveRepeatParams,
    },
    Subdivide {},
    SubdivideSemiSharp {
        decay: f32,
    },
    OpeningRim {
        hole: String,
        width: f32,
        segments: u32,
        profile: mesh_model::opening_rim::Profile,
    },
    ShapedOpeningRim {
        hole: String,
        width: f32,
        segments: u32,
        profile: mesh_model::opening_rim::Profile,
        corners: mesh_model::opening_rim::Corners,
    },
    EditedOpeningRim {
        hole: String,
        width: f32,
        segments: u32,
        profile: mesh_model::opening_rim::Profile,
        corners: mesh_model::opening_rim::Corners,
    },
    PrismaticBevel {
        width: f32,
        segments: u32,
        #[serde(
            default,
            skip_serializing_if = "mesh_model::BevelAttributePolicy::is_legacy"
        )]
        attribute_policy: mesh_model::BevelAttributePolicy,
    },
    ConnectedBevel {
        width: f32,
    },
    LocalBevel {
        width: f32,
        segments: u32,
    },
    SurfaceRegion {
        inset: f32,
        depth: f32,
    },
    SurfaceCut {
        path: Vec<[f32; 3]>,
        direction: [f32; 3],
        max_distance: f32,
    },
    ConformSurface {
        target_selection: String,
        projection: mesh_model::conform::Projection,
        max_distance: f32,
        offset: f32,
        miss: mesh_model::conform::MissPolicy,
        normal_policy: mesh_model::conform::NormalPolicy,
        ambiguity: mesh_model::conform::AmbiguityPolicy,
    },
    Conform {
        target_selection: String,
        projection: mesh_model::conform::Projection,
        max_distance: f32,
        offset: f32,
        miss: mesh_model::conform::MissPolicy,
    },
    LoopCut {
        factor: f32,
    },
    EdgeSlide {
        direction: [f32; 3],
        min_dot: f32,
        factor: f32,
    },
    CurvedLoopCutReprofile {
        factor: f32,
    },
    CurvedEdgeSlide {
        direction: [f32; 3],
        min_dot: f32,
        factor: f32,
    },
    DissolveEdges {},
    BevelProfile {
        width: f32,
        segments: u32,
        #[serde(
            default,
            skip_serializing_if = "mesh_model::BevelAttributePolicy::is_legacy"
        )]
        attribute_policy: mesh_model::BevelAttributePolicy,
    },
    SetQuadDiagonal {
        diagonal: Option<QuadDiagonal>,
    },
    SetFaceShading {
        shading: FaceShading,
    },
    Sweep {
        path: Vec<[f32; 3]>,
        initial_up: [f32; 3],
        twist_degrees: f32,
    },
    Revolve {
        axis_origin: [f32; 3],
        axis_direction: [f32; 3],
        angle_degrees: f32,
        segments: u32,
    },
    ExtrudeProfile {
        height: f32,
    },
    BevelEdges {
        width: f32,
    },
    Bevel {
        width: f32,
    },
    SetMaterial {
        material: u32,
    },
    SetEdgeAttributes {
        seam: bool,
        crease: f32,
    },
    SetCornerUvs {
        uvs: Vec<[f32; 2]>,
    },
    Extrude {
        offset: [f32; 3],
    },
    Inset {
        distance: f32,
    },
    DeleteFaces {},
    Transform {
        matrix: [[f32; 3]; 3],
        offset: [f32; 3],
    },
    EdgeFlip {},
    EdgeCollapse {},
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RevisionRef {
    pub document_id: String,
    pub revision: u64,
    pub entity: EntityRef,
}
impl From<Operation> for Command {
    fn from(operation: Operation) -> Self {
        Self::Operation {
            operation,
            output_prefix: None,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Content {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<program::ProgramState>,
    pub mesh: PolyMesh,
    pub selections: BTreeMap<String, Selection>,
    pub outputs: BTreeMap<String, Selection>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Provenance {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program_step: Option<String>,
    pub operation_index: usize,
    pub operation_version: u32,
    pub backend: String,
    pub created: Vec<EntityRef>,
    pub removed: Vec<EntityRef>,
    pub output_roles: BTreeMap<String, Selection>,
    pub face_ancestry: BTreeMap<FaceId, Vec<FaceId>>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CommitReceipt {
    pub request_id: String,
    pub revision: u64,
    pub backend: String,
    pub replayed: bool,
    pub outputs: BTreeMap<String, Selection>,
    pub provenance: Vec<Provenance>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct Entry {
    before: Content,
    after: Content,
    commands: Vec<Command>,
    receipt: CommitReceipt,
    operation_version: u32,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct Request {
    commands: Vec<Command>,
    receipt: CommitReceipt,
}
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct Checkpoint {
    document_id: String,
    schema: u32,
    capabilities: Vec<String>,
    revision: u64,
    next_id: u64,
    content: Content,
    history: Vec<Entry>,
    cursor: usize,
    requests: BTreeMap<String, Request>,
}
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct FileEnvelope {
    schema: u32,
    checksum: String,
    payload: Checkpoint,
}
fn checksum(state: &Checkpoint) -> Result<String> {
    let bytes = serde_json::to_vec(state)?;
    let value = bytes.iter().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
    });
    Ok(format!("fnv1a64:{value:016x}"))
}
pub struct Document {
    identity: u64,
    state: Checkpoint,
}
/// Unforgeable private candidate, tied to one live document identity and revision.
/// Moving or cloning a mesh out of preview does not authorize publication.
pub struct PreparedTransaction {
    owner: u64,
    base_revision: u64,
    request_id: String,
    commands: Vec<Command>,
    candidate: Content,
    backend: String,
    provenance: Vec<Provenance>,
    replay: Option<CommitReceipt>,
}
impl PreparedTransaction {
    pub fn preview(&self) -> &Content {
        &self.candidate
    }
    pub fn base_revision(&self) -> u64 {
        self.base_revision
    }
    pub fn provenance(&self) -> &[Provenance] {
        &self.provenance
    }
}
fn new_document_id() -> Result<String> {
    let mut entropy = [0u8; 16];
    getrandom::fill(&mut entropy).map_err(|e| {
        DocumentError::Invalid(format!("OS document identity entropy unavailable: {e}"))
    })?;
    Ok(entropy.iter().map(|v| format!("{v:02x}")).collect())
}
fn legacy_capabilities() -> Vec<String> {
    [
        "polygon_mesh_v1",
        "stable_ids_v1",
        "transactions_v1",
        "named_selections_v1",
        "linear_history_v1",
    ]
    .map(str::to_owned)
    .to_vec()
}
fn pre_profile_capabilities() -> Vec<String> {
    let mut caps = legacy_capabilities();
    caps.push("construction_program_v1".into());
    caps
}
fn pre_revolve_capabilities() -> Vec<String> {
    let mut caps = pre_profile_capabilities();
    caps.push("profiles_with_holes_v1".into());
    caps
}
fn pre_constructor_capabilities() -> Vec<String> {
    let mut caps = pre_revolve_capabilities();
    caps.push("revolve_v1".into());
    caps
}
fn pre_sweep_capabilities() -> Vec<String> {
    let mut caps = pre_constructor_capabilities();
    caps.push("rotational_primitives_v1".into());
    caps
}
fn pre_quad_capabilities() -> Vec<String> {
    let mut caps = pre_sweep_capabilities();
    caps.push("sweep_v1".into());
    caps
}
fn pre_solid_capabilities() -> Vec<String> {
    let mut caps = pre_quad_capabilities();
    caps.push("quad_modeling_v1".into());
    caps
}
fn pre_composable_capabilities() -> Vec<String> {
    let mut caps = pre_solid_capabilities();
    caps.push("solid_tools_v1".into());
    caps
}
fn pre_modeling_capabilities() -> Vec<String> {
    let mut c = pre_composable_capabilities();
    c.push("composable_solids_v1".into());
    c
}
fn pre_mechanical_capabilities() -> Vec<String> {
    let mut c = pre_modeling_capabilities();
    c.push("modeling_primitives_v1".into());
    c
}
fn pre_angled_capabilities() -> Vec<String> {
    let mut c = pre_mechanical_capabilities();
    c.push("mechanical_modeling_v1".into());
    c
}
fn pre_game_capabilities() -> Vec<String> {
    let mut c = pre_angled_capabilities();
    c.push("angled_modeling_v1".into());
    c
}
fn pre_modular_capabilities() -> Vec<String> {
    let mut c = pre_game_capabilities();
    c.push("game_assets_v1".into());
    c
}
fn pre_articulated_capabilities() -> Vec<String> {
    let mut c = pre_modular_capabilities();
    c.push("modular_game_assets_v1".into());
    c
}
fn pre_curved_capabilities() -> Vec<String> {
    let mut c = pre_articulated_capabilities();
    c.push("articulated_game_assets_v1".into());
    c
}
fn pre_detailing_capabilities() -> Vec<String> {
    let mut c = pre_curved_capabilities();
    c.push("curved_hard_surface_v1".into());
    c
}
fn pre_shell_capabilities() -> Vec<String> {
    let mut c = pre_detailing_capabilities();
    c.push("surface_detailing_v1".into());
    c
}
fn pre_attachment_capabilities() -> Vec<String> {
    let mut c = pre_shell_capabilities();
    c.push("shell_finishing_v1".into());
    c
}
fn pre_prismatic_capabilities() -> Vec<String> {
    let mut c = pre_attachment_capabilities();
    c.push("surface_attachments_v1".into());
    c
}
fn pre_curved_quad_capabilities() -> Vec<String> {
    let mut c = pre_prismatic_capabilities();
    c.push("prismatic_bevel_v1".into());
    c
}
fn pre_opening_rim_capabilities() -> Vec<String> {
    let mut c = pre_curved_quad_capabilities();
    c.push("curved_quad_editing_v1".into());
    c
}
fn pre_finishing_attributes_capabilities() -> Vec<String> {
    let mut c = pre_opening_rim_capabilities();
    c.push("opening_rims_v1".into());
    c
}
fn pre_fitted_panel_capabilities() -> Vec<String> {
    let mut c = pre_finishing_attributes_capabilities();
    c.push("finishing_attributes_v1".into());
    c
}
fn uses_opening_rim<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("opening_rim")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed capability data serializes"))
}
fn uses_finishing_attributes<T: Serialize>(data: &T) -> bool {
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
    visit(&serde_json::to_value(data).expect("typed capability data serializes"))
}
fn pre_concave_offset_capabilities() -> Vec<String> {
    let mut c = pre_fitted_panel_capabilities();
    c.push("fitted_panels_v1".into());
    c
}
fn pre_shaped_opening_rim_capabilities() -> Vec<String> {
    let mut c = pre_concave_offset_capabilities();
    c.push("concave_profile_offsets_v1".into());
    c
}
fn pre_panel_seat_capabilities() -> Vec<String> {
    let mut c = pre_shaped_opening_rim_capabilities();
    c.push("shaped_opening_rims_v1".into());
    c
}
fn uses_concave_offsets<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("profile_offset_miter")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed offset data serializes"))
}
fn uses_shaped_opening_rim<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("shaped_opening_rim")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed capability data serializes"))
}
fn pre_profile_append_capabilities() -> Vec<String> {
    let mut c = pre_panel_seat_capabilities();
    c.push("panel_seats_v1".into());
    c
}
fn uses_panel_seats<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("panel_seat")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed panel seat data serializes"))
}
fn pre_edited_opening_rim_capabilities() -> Vec<String> {
    let mut c = pre_profile_append_capabilities();
    c.push("profile_append_v1".into());
    c
}
fn pre_connected_bevel_capabilities() -> Vec<String> {
    let mut c = pre_edited_opening_rim_capabilities();
    c.push("edited_opening_rims_v1".into());
    c
}
fn capabilities() -> Vec<String> {
    let mut c = pre_connected_bevel_capabilities();
    c.push("connected_bevel_v1".into());
    c
}
fn uses_edited_opening_rim<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("edited_opening_rim")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed capability data serializes"))
}
fn uses_connected_bevel<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("connected_bevel")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed connected bevel data serializes"))
}
fn uses_profile_append<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("append_profile")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed profile append serializes"))
}
fn uses_fitted_panels<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("fitted_panel")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed fitted panel data serializes"))
}
fn uses_curved_quad_editing<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind")
                    .and_then(|v| v.as_str())
                    .is_some_and(|k| matches!(k, "curved_loop_cut_reprofile" | "curved_edge_slide"))
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed curved quad data serializes"))
}
fn uses_prismatic_bevel<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("prismatic_bevel")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed prismatic bevel data serializes"))
}
fn uses_attachments<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("surface_attach")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed attachment serializes"))
}
fn uses_shell_finishing<T: Serialize>(data: &T) -> bool {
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
    visit(&serde_json::to_value(data).expect("typed shell finishing data serializes"))
}
fn uses_detailing<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()).is_some_and(|k| {
                    matches!(
                        k,
                        "surface_region" | "surface_cut" | "conform_surface" | "multi_sweep"
                    )
                }) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed detailing data serializes"))
}
fn uses_curved<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()).is_some_and(|k| {
                    matches!(
                        k,
                        "subdivide_semi_sharp"
                            | "local_bevel"
                            | "conform"
                            | "lattice"
                            | "conformal_uv"
                            | "stitch_uv"
                            | "pack_uv_density"
                    )
                }) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed curved modeling data serializes"))
}
fn uses_articulated<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()).is_some_and(|k| {
                    matches!(
                        k,
                        "duplicate_region"
                            | "separate_region"
                            | "cut_region"
                            | "connect_corners"
                            | "prismatic_fillet"
                            | "unwrap_disk"
                    )
                }) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed articulated data serializes"))
}
fn uses_modular<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()).is_some_and(|k| {
                    matches!(
                        k,
                        "game_connect"
                            | "quad_bridge"
                            | "grid_fill"
                            | "bezier_sweep"
                            | "connected_unwrap"
                            | "unwrap_charts"
                            | "texel_density"
                    )
                }) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed modular data serializes"))
}
fn uses_game<T: Serialize>(data: &T) -> bool {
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
    visit(&serde_json::to_value(data).expect("typed game data serializes"))
}
fn uses_angled<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(m) => {
                m.get("kind")
                    .and_then(|v| v.as_str())
                    .is_some_and(|k| matches!(k, "plane_cut" | "face_feature" | "fillet_edges"))
                    || m.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed angled data serializes"))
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
fn model<T>(r: std::result::Result<T, mesh_model::ModelError>) -> Result<T> {
    r.map_err(DocumentError::Model)
}
fn valid_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control)
}
fn refs(mesh: &PolyMesh) -> BTreeSet<EntityRef> {
    mesh.vertices
        .keys()
        .copied()
        .map(EntityRef::Vertex)
        .chain(mesh.edges.keys().copied().map(EntityRef::Edge))
        .chain(mesh.faces.keys().copied().map(EntityRef::Face))
        .collect()
}
fn check_selection(mesh: &PolyMesh, s: &Selection) -> Result<()> {
    let all = refs(mesh);
    let unique = s.entities.iter().copied().collect::<BTreeSet<_>>();
    if unique.len() != s.entities.len() || !unique.is_subset(&all) {
        return Err(DocumentError::Invalid(
            "selection contains duplicate, missing, or wrong-kind IDs".into(),
        ));
    }
    Ok(())
}
fn check_content(c: &Content) -> Result<()> {
    if let Some(p) = &c.program {
        p.definition.validate()?;
        model(mesh_model::validate(&p.base))?;
        if p.base.next_id > c.mesh.next_id {
            return Err(DocumentError::Invalid(
                "program base allocator exceeds evaluated content".into(),
            ));
        }
    }
    model(mesh_model::validate(&c.mesh))?;
    for (name, s) in c.selections.iter().chain(c.outputs.iter()) {
        if !valid_name(name) {
            return Err(DocumentError::Invalid(
                "invalid selection/output name".into(),
            ));
        }
        check_selection(&c.mesh, s)?;
    }
    Ok(())
}
fn prune(c: &mut Content) {
    let all = refs(&c.mesh);
    for s in c.selections.values_mut().chain(c.outputs.values_mut()) {
        s.entities.retain(|r| all.contains(r));
    }
}
impl Document {
    pub fn new(mesh: PolyMesh) -> Result<Self> {
        model(mesh_model::validate(&mesh))?;
        let next_id = mesh.next_id;
        Ok(Self {
            identity: NEXT_DOCUMENT.fetch_add(1, Ordering::Relaxed),
            state: Checkpoint {
                document_id: new_document_id()?,
                schema: SCHEMA,
                capabilities: capabilities(),
                revision: 0,
                next_id,
                content: Content {
                    program: None,
                    mesh,
                    selections: BTreeMap::new(),
                    outputs: BTreeMap::new(),
                },
                history: vec![],
                cursor: 0,
                requests: BTreeMap::new(),
            },
        })
    }
    pub fn capabilities(&self) -> Vec<String> {
        self.state.capabilities.clone()
    }
    pub fn revision(&self) -> u64 {
        self.state.revision
    }
    pub fn next_id(&self) -> u64 {
        self.state.next_id
    }
    pub fn content(&self) -> &Content {
        &self.state.content
    }
    pub fn mesh(&self) -> &PolyMesh {
        &self.state.content.mesh
    }
    pub fn selection(&self, name: &str) -> Option<&Selection> {
        self.state.content.selections.get(name)
    }
    pub fn output(&self, name: &str) -> Option<&Selection> {
        self.state.content.outputs.get(name)
    }
    pub fn can_undo(&self) -> bool {
        self.state.cursor > 0
    }
    pub fn can_redo(&self) -> bool {
        self.state.cursor < self.state.history.len()
    }
    pub fn prepare(
        &mut self,
        request_id: impl Into<String>,
        operations: Vec<Operation>,
        executor: &mut impl Executor,
    ) -> Result<PreparedTransaction> {
        self.prepare_commands(
            request_id,
            operations.into_iter().map(Command::from).collect(),
            executor,
        )
    }
    pub fn prepare_commands(
        &mut self,
        request_id: impl Into<String>,
        commands: Vec<Command>,
        executor: &mut impl Executor,
    ) -> Result<PreparedTransaction> {
        let request_id = request_id.into();
        if !valid_name(&request_id) || commands.is_empty() {
            return Err(DocumentError::Invalid(
                "request ID and nonempty commands required".into(),
            ));
        }
        let backend = executor.backend_name().to_owned();
        if !valid_name(&backend) {
            return Err(DocumentError::Invalid(
                "executor must identify actual backend".into(),
            ));
        }
        if let Some(receipt) = self.lookup_receipt(&request_id, &commands)? {
            return Ok(PreparedTransaction {
                owner: self.identity,
                base_revision: self.state.revision,
                request_id,
                commands,
                candidate: self.state.content.clone(),
                backend,
                provenance: vec![],
                replay: Some(receipt),
            });
        }
        let mut candidate = self.state.content.clone();
        let mut provenance = vec![];
        for (operation_index, command) in commands.iter().enumerate() {
            self.execute_command(
                &mut candidate,
                command,
                operation_index,
                &backend,
                executor,
                &mut provenance,
            )?;
        }
        check_content(&candidate)?;
        Ok(PreparedTransaction {
            owner: self.identity,
            base_revision: self.state.revision,
            request_id,
            commands,
            candidate,
            backend,
            provenance,
            replay: None,
        })
    }
    fn execute_command(
        &mut self,
        candidate: &mut Content,
        command: &Command,
        operation_index: usize,
        backend: &str,
        executor: &mut impl Executor,
        provenance: &mut Vec<Provenance>,
    ) -> Result<()> {
        match command {
            Command::DefineProgram {
                program: definition,
            } => {
                if candidate.program.is_some() {
                    return Err(program::failure(
                        None,
                        "program already active; replace its definition or bake first",
                    ));
                }
                let state = program::ProgramState {
                    definition: definition.clone(),
                    base: candidate.mesh.clone(),
                };
                return self.regenerate(
                    candidate,
                    state,
                    operation_index,
                    backend,
                    executor,
                    provenance,
                );
            }
            Command::SetParameters { values } => {
                let mut state = candidate
                    .program
                    .clone()
                    .ok_or_else(|| program::failure(None, "no active program"))?;
                state.definition.set_parameters(values)?;
                return self.regenerate(
                    candidate,
                    state,
                    operation_index,
                    backend,
                    executor,
                    provenance,
                );
            }
            Command::ReplaceProgram {
                program: definition,
            } => {
                let mut state = candidate
                    .program
                    .clone()
                    .ok_or_else(|| program::failure(None, "no active program"))?;
                state.definition = definition.clone();
                return self.regenerate(
                    candidate,
                    state,
                    operation_index,
                    backend,
                    executor,
                    provenance,
                );
            }
            Command::BakeProgram {} => {
                if candidate.program.take().is_none() {
                    return Err(program::failure(None, "no active program"));
                }
                return Ok(());
            }
            _ if candidate.program.is_some() => {
                return Err(program::failure(
                    None,
                    "direct edit blocked: revise the program or explicitly bake it first",
                ));
            }
            _ => {}
        }
        let resolved;
        let command = if let Command::ApplyToSelection {
            name,
            operation,
            output_prefix,
        } = command
        {
            resolved = Command::Operation {
                operation: resolve_operation(candidate, name, operation)?,
                output_prefix: output_prefix.clone(),
            };
            &resolved
        } else {
            command
        };
        match command {
            Command::Operation {
                operation,
                output_prefix,
            } => {
                if output_prefix.as_ref().is_some_and(|s| !valid_name(s)) {
                    return Err(DocumentError::Invalid("invalid output prefix".into()));
                }
                candidate.mesh.next_id = self.state.next_id;
                let plan = match mesh_model::plan(&candidate.mesh, operation) {
                    Ok(plan) => plan,
                    Err(source) => {
                        // Intersection reports expose provisional IDs. Reserve their
                        // entire allocation range so a retry cannot alias those IDs.
                        if let mesh_model::ModelError::Intersection {
                            candidate_next_id, ..
                        } = &source
                        {
                            self.state.next_id = self.state.next_id.max(*candidate_next_id);
                        }
                        return Err(DocumentError::Operation {
                            index: operation_index,
                            operation: Box::new(operation.clone()),
                            source,
                        });
                    }
                };
                // Planned IDs are reserved even if execution/validation later rejects. No
                // published state changes, and a stale/abandoned preview cannot reuse IDs.
                self.state.next_id = self.state.next_id.max(plan.topology.next_id);
                let output = match executor.execute_detailed(&plan) {
                    Ok(output) => output,
                    Err(ExecutionFailure::Backend(reason)) => {
                        return Err(DocumentError::Execution {
                            backend: backend.to_owned(),
                            reason,
                        });
                    }
                    Err(ExecutionFailure::Model(source)) => {
                        return Err(DocumentError::Operation {
                            index: operation_index,
                            operation: Box::new(operation.clone()),
                            source,
                        });
                    }
                };
                mesh_model::validate(&output).map_err(|source| DocumentError::Operation {
                    index: operation_index,
                    operation: Box::new(operation.clone()),
                    source,
                })?;
                if output.game_attributes != plan.topology.game_attributes
                    || output.faces != plan.topology.faces
                    || output.edges != plan.topology.edges
                    || output.next_id != plan.topology.next_id
                    || output.vertices.keys().ne(plan.topology.vertices.keys())
                {
                    return Err(DocumentError::Invalid(
                        "executor returned topology/IDs outside the prepared plan".into(),
                    ));
                }
                let old = refs(&candidate.mesh);
                let new = refs(&output);
                let mut roles = BTreeMap::new();
                if matches!(
                    operation,
                    Operation::BooleanSolid { .. }
                        | Operation::MechanicalFeature { .. }
                        | Operation::FaceFeature { .. }
                        | Operation::PlaneCut { .. }
                        | Operation::InsetRegion { .. }
                ) {
                    let edges = candidate
                        .outputs
                        .values()
                        .chain(candidate.selections.values())
                        .flat_map(|s| s.entities.iter())
                        .filter_map(|r| {
                            if let EntityRef::Edge(id) = r {
                                Some(*id)
                            } else {
                                None
                            }
                        })
                        .collect();
                    let edge_map = model(mesh_model::boolean::edge_descendants(
                        &candidate.mesh,
                        &output,
                        &edges,
                    ))?;
                    let mut face_map = BTreeMap::<FaceId, Vec<FaceId>>::new();
                    for (child, parents) in &plan.provenance {
                        for parent in parents {
                            face_map.entry(*parent).or_default().push(*child);
                        }
                    }
                    for selection in candidate
                        .outputs
                        .values_mut()
                        .chain(candidate.selections.values_mut())
                    {
                        selection.entities = selection
                            .entities
                            .iter()
                            .flat_map(|r| match r {
                                EntityRef::Face(id) => face_map
                                    .get(id)
                                    .into_iter()
                                    .flatten()
                                    .copied()
                                    .map(EntityRef::Face)
                                    .collect::<Vec<_>>(),
                                EntityRef::Edge(id) => edge_map
                                    .get(id)
                                    .into_iter()
                                    .flatten()
                                    .copied()
                                    .map(EntityRef::Edge)
                                    .collect(),
                                EntityRef::Vertex(id) => {
                                    if output.vertices.contains_key(id) {
                                        vec![EntityRef::Vertex(*id)]
                                    } else {
                                        vec![]
                                    }
                                }
                            })
                            .collect();
                    }
                }
                candidate.mesh = output;
                prune(candidate);
                for (role, faces) in &plan.output_roles {
                    let role = output_prefix
                        .as_ref()
                        .map_or_else(|| role.clone(), |p| format!("{p}.{role}"));
                    if !valid_name(&role) {
                        return Err(DocumentError::Invalid("invalid output role".into()));
                    }
                    let selection = Selection::faces(faces.iter().copied());
                    check_selection(&candidate.mesh, &selection)?;
                    candidate.outputs.insert(role.clone(), selection.clone());
                    roles.insert(role, selection);
                }
                for (role, ids) in &plan.vertex_roles {
                    let name = output_prefix.as_ref().map_or_else(
                        || format!("vertices.{role}"),
                        |p| format!("{p}.vertices.{role}"),
                    );
                    let selection = Selection {
                        entities: ids.iter().copied().map(EntityRef::Vertex).collect(),
                    };
                    check_selection(&candidate.mesh, &selection)?;
                    candidate.outputs.insert(name.clone(), selection.clone());
                    roles.insert(name, selection);
                }
                for (role, ids) in &plan.edge_roles {
                    let name = output_prefix
                        .as_ref()
                        .map_or_else(|| format!("edges.{role}"), |p| format!("{p}.edges.{role}"));
                    let selection = Selection {
                        entities: ids.iter().copied().map(EntityRef::Edge).collect(),
                    };
                    check_selection(&candidate.mesh, &selection)?;
                    candidate.outputs.insert(name.clone(), selection.clone());
                    roles.insert(name, selection);
                }
                provenance.push(Provenance {
                    program_step: None,
                    operation_index,
                    operation_version: OPERATION_VERSION,
                    backend: backend.to_owned(),
                    created: new.difference(&old).copied().collect(),
                    removed: old.difference(&new).copied().collect(),
                    output_roles: roles,
                    face_ancestry: plan.provenance.clone(),
                });
            }
            Command::DefineProgram { .. }
            | Command::SetParameters { .. }
            | Command::ReplaceProgram { .. }
            | Command::BakeProgram {} => unreachable!("handled before ordinary commands"),
            Command::ApplyToSelection { .. } => {
                return Err(DocumentError::Invalid("unresolved named operation".into()));
            }
            Command::SelectNormal {
                name,
                normal,
                min_dot,
            } => {
                if !valid_name(name) {
                    return Err(DocumentError::Invalid("invalid selection name".into()));
                }
                let faces = model(mesh_model::select_normal(
                    &candidate.mesh,
                    *normal,
                    *min_dot,
                ))?;
                candidate
                    .selections
                    .insert(name.clone(), Selection::faces(faces));
            }
            Command::SelectQuery { name, query } => {
                if !valid_name(name) {
                    return Err(DocumentError::Invalid("invalid selection name".into()));
                }
                let result = model(mesh_model::queries::evaluate(&candidate.mesh, query))?;
                use mesh_model::queries::SelectionKind;
                let entities = match result.kind {
                    SelectionKind::Faces => result.faces.into_iter().map(EntityRef::Face).collect(),
                    SelectionKind::Edges => result.edges.into_iter().map(EntityRef::Edge).collect(),
                    SelectionKind::Vertices => {
                        result.vertices.into_iter().map(EntityRef::Vertex).collect()
                    }
                };
                let selection = Selection { entities };
                check_selection(&candidate.mesh, &selection)?;
                candidate.selections.insert(name.clone(), selection);
            }
            Command::SetSelection { name, selection } => {
                if !valid_name(name) {
                    return Err(DocumentError::Invalid("invalid selection name".into()));
                }
                check_selection(&candidate.mesh, selection)?;
                candidate.selections.insert(name.clone(), selection.clone());
            }
            Command::SelectOutput { name, role } => {
                if !valid_name(name) {
                    return Err(DocumentError::Invalid("invalid selection name".into()));
                }
                let s = candidate
                    .outputs
                    .get(role)
                    .ok_or_else(|| DocumentError::Invalid("unknown output role".into()))?
                    .clone();
                candidate.selections.insert(name.clone(), s);
            }
        }
        Ok(())
    }
    fn regenerate(
        &mut self,
        candidate: &mut Content,
        state: program::ProgramState,
        operation_index: usize,
        backend: &str,
        executor: &mut impl Executor,
        provenance: &mut Vec<Provenance>,
    ) -> Result<()> {
        state.definition.validate()?;
        let previous = refs(&candidate.mesh);
        let base_refs = refs(&state.base);
        *candidate = Content {
            program: None,
            mesh: state.base.clone(),
            selections: BTreeMap::new(),
            outputs: BTreeMap::new(),
        };
        candidate.mesh.next_id = self.state.next_id;
        // Reset retires the previous generated entities; immutable base identities survive.
        provenance.push(Provenance {
            program_step: Some("$base".into()),
            operation_index,
            operation_version: OPERATION_VERSION,
            backend: backend.to_owned(),
            created: base_refs.difference(&previous).copied().collect(),
            removed: previous.difference(&base_refs).copied().collect(),
            output_roles: BTreeMap::new(),
            face_ancestry: BTreeMap::new(),
        });
        let mut bodies = BTreeMap::new();
        for step in &state.definition.steps {
            if let program::Action::Body { steps, outputs } = &step.action {
                let mut body = Document::new(PolyMesh::default())?;
                body.apply_commands(
                    "body",
                    vec![Command::DefineProgram {
                        program: program::Program {
                            version: state.definition.version,
                            parameters: state.definition.parameters.clone(),
                            steps: steps.clone(),
                        },
                    }],
                    executor,
                )
                .map_err(|source| DocumentError::Program {
                    step: Some(step.name.clone()),
                    condition: "body_step_failed".into(),
                    candidates: vec![],
                    candidate_count: 0,
                    source: Some(Box::new(source)),
                })?;
                if body.mesh().vertices.len() > 2048 || body.mesh().faces.len() > 2048 {
                    return Err(program::failure(
                        Some(&step.name),
                        "named body exceeds solid operand capacity2048",
                    ));
                }
                let mut body_content = body.content().clone();
                for (name, target) in outputs {
                    let selection = target.resolve(&body_content, &step.name)?;
                    body_content.outputs.insert(name.clone(), selection);
                }
                bodies.insert(step.name.clone(), body_content);
                continue;
            }
            let start = provenance.len();
            let command = step
                .compile(&state.definition, candidate, &bodies)
                .map_err(|e| program::step_failure(&step.name, e))?;
            self.execute_command(
                candidate,
                &command,
                operation_index,
                backend,
                executor,
                provenance,
            )
            .map_err(|e| program::step_failure(&step.name, e))?;
            for p in &mut provenance[start..] {
                p.program_step = Some(step.name.clone());
            }
        }
        candidate.program = Some(state);
        check_content(candidate)
    }
    pub fn commit(&mut self, prepared: PreparedTransaction) -> Result<CommitReceipt> {
        if prepared.owner != self.identity || prepared.base_revision != self.state.revision {
            return Err(DocumentError::Stale);
        }
        if let Some(mut receipt) = prepared.replay {
            receipt.replayed = true;
            return Ok(receipt);
        }
        if self.state.requests.contains_key(&prepared.request_id) {
            return Err(DocumentError::RequestConflict);
        }
        check_content(&prepared.candidate)?;
        let revision = self
            .state
            .revision
            .checked_add(1)
            .ok_or_else(|| DocumentError::Invalid("revision exhausted".into()))?;
        let receipt = CommitReceipt {
            request_id: prepared.request_id.clone(),
            revision,
            backend: prepared.backend,
            replayed: false,
            outputs: prepared.candidate.outputs.clone(),
            provenance: prepared.provenance,
        };
        let entry = Entry {
            before: self.state.content.clone(),
            after: prepared.candidate.clone(),
            commands: prepared.commands.clone(),
            receipt: receipt.clone(),
            operation_version: OPERATION_VERSION,
        };
        self.state.history.truncate(self.state.cursor);
        self.state.history.push(entry);
        self.state.cursor += 1;
        self.state.content = prepared.candidate;
        self.state.revision = revision;
        self.state.requests.insert(
            prepared.request_id,
            Request {
                commands: prepared.commands,
                receipt: receipt.clone(),
            },
        );
        Ok(receipt)
    }
    pub fn apply(
        &mut self,
        request_id: impl Into<String>,
        operations: Vec<Operation>,
        executor: &mut impl Executor,
    ) -> Result<CommitReceipt> {
        let p = self.prepare(request_id, operations, executor)?;
        self.commit(p)
    }
    pub fn apply_commands(
        &mut self,
        request_id: impl Into<String>,
        commands: Vec<Command>,
        executor: &mut impl Executor,
    ) -> Result<CommitReceipt> {
        let p = self.prepare_commands(request_id, commands, executor)?;
        self.commit(p)
    }
    pub fn undo(&mut self) -> Result<()> {
        if !self.can_undo() {
            return Err(DocumentError::NoHistory);
        }
        let revision = self
            .state
            .revision
            .checked_add(1)
            .ok_or_else(|| DocumentError::Invalid("revision exhausted".into()))?;
        self.state.cursor -= 1;
        self.state.content = self.state.history[self.state.cursor].before.clone();
        self.state.revision = revision;
        Ok(())
    }
    pub fn redo(&mut self) -> Result<()> {
        if !self.can_redo() {
            return Err(DocumentError::NoHistory);
        }
        let revision = self
            .state
            .revision
            .checked_add(1)
            .ok_or_else(|| DocumentError::Invalid("revision exhausted".into()))?;
        self.state.content = self.state.history[self.state.cursor].after.clone();
        self.state.cursor += 1;
        self.state.revision = revision;
        Ok(())
    }
    pub fn to_json(&self) -> Result<String> {
        self.check()?;
        let text = serde_json::to_string_pretty(
            &serde_json::json!({"schema":SCHEMA,"checksum":checksum(&self.state)?,"payload":&self.state}),
        )?;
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
        if envelope.schema != SCHEMA || envelope.checksum != checksum(&envelope.payload)? {
            return Err(DocumentError::Invalid(
                "checkpoint integrity/schema mismatch".into(),
            ));
        }
        let mut state = envelope.payload;
        if state.capabilities == legacy_capabilities() {
            let program_command = |c: &Command| {
                matches!(
                    c,
                    Command::DefineProgram { .. }
                        | Command::SetParameters { .. }
                        | Command::ReplaceProgram { .. }
                        | Command::BakeProgram {}
                )
            };
            let uses_program = state.content.program.is_some()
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
                });
            if uses_program {
                return Err(DocumentError::Invalid(
                    "program data requires construction_program_v1 capability".into(),
                ));
            }
            state.capabilities = pre_profile_capabilities();
        }
        if state.capabilities == pre_profile_capabilities() {
            let uses_profiles = content_uses_profiles(&state.content)
                || state.history.iter().any(|e| {
                    content_uses_profiles(&e.before)
                        || content_uses_profiles(&e.after)
                        || e.commands.iter().any(command_uses_profiles)
                })
                || state
                    .requests
                    .values()
                    .any(|r| r.commands.iter().any(command_uses_profiles));
            if uses_profiles {
                return Err(DocumentError::Invalid(
                    "profile data requires profiles_with_holes_v1 capability".into(),
                ));
            }
            state.capabilities = pre_revolve_capabilities();
        }
        if state.capabilities == pre_revolve_capabilities() {
            let uses_revolve = content_uses_revolve(&state.content)
                || state.history.iter().any(|e| {
                    content_uses_revolve(&e.before)
                        || content_uses_revolve(&e.after)
                        || e.commands.iter().any(command_uses_revolve)
                })
                || state
                    .requests
                    .values()
                    .any(|r| r.commands.iter().any(command_uses_revolve));
            if uses_revolve {
                return Err(DocumentError::Invalid(
                    "revolve data requires revolve_v1 capability".into(),
                ));
            }
            state.capabilities = pre_constructor_capabilities();
        }
        if state.capabilities == pre_constructor_capabilities() {
            let uses_constructors = content_uses_constructors(&state.content)
                || state.history.iter().any(|e| {
                    content_uses_constructors(&e.before)
                        || content_uses_constructors(&e.after)
                        || e.commands.iter().any(command_uses_constructors)
                })
                || state
                    .requests
                    .values()
                    .any(|r| r.commands.iter().any(command_uses_constructors));
            if uses_constructors {
                return Err(DocumentError::Invalid(
                    "constructor data requires rotational_primitives_v1 capability".into(),
                ));
            }
            state.capabilities = pre_sweep_capabilities();
        }
        if state.capabilities == pre_sweep_capabilities() {
            let uses_sweep = content_uses_sweep(&state.content)
                || state.history.iter().any(|e| {
                    content_uses_sweep(&e.before)
                        || content_uses_sweep(&e.after)
                        || e.commands.iter().any(command_uses_sweep)
                })
                || state
                    .requests
                    .values()
                    .any(|r| r.commands.iter().any(command_uses_sweep));
            if uses_sweep {
                return Err(DocumentError::Invalid(
                    "sweep data requires sweep_v1 capability".into(),
                ));
            }
            state.capabilities = pre_quad_capabilities();
        }
        if state.capabilities == pre_quad_capabilities() {
            let uses_quads = content_uses_quads(&state.content)
                || state.history.iter().any(|e| {
                    content_uses_quads(&e.before)
                        || content_uses_quads(&e.after)
                        || e.commands.iter().any(command_uses_quads)
                })
                || state
                    .requests
                    .values()
                    .any(|r| r.commands.iter().any(command_uses_quads));
            if uses_quads {
                return Err(DocumentError::Invalid(
                    "quad modeling data requires quad_modeling_v1 capability".into(),
                ));
            }
            state.capabilities = pre_solid_capabilities();
        }
        if state.capabilities == pre_solid_capabilities() {
            let used = content_uses_solid_tools(&state.content)
                || state.history.iter().any(|e| {
                    content_uses_solid_tools(&e.before)
                        || content_uses_solid_tools(&e.after)
                        || e.commands.iter().any(command_uses_solid_tools)
                })
                || state
                    .requests
                    .values()
                    .any(|r| r.commands.iter().any(command_uses_solid_tools));
            if used {
                return Err(DocumentError::Invalid(
                    "solid tool data requires solid_tools_v1 capability".into(),
                ));
            }
            state.capabilities = pre_composable_capabilities();
        }
        if state.capabilities == pre_composable_capabilities() {
            let used = content_uses_composable(&state.content)
                || state.history.iter().any(|e| {
                    content_uses_composable(&e.before)
                        || content_uses_composable(&e.after)
                        || e.commands.iter().any(command_uses_composable)
                })
                || state
                    .requests
                    .values()
                    .any(|r| r.commands.iter().any(command_uses_composable));
            if used {
                return Err(DocumentError::Invalid(
                    "composable solid data requires composable_solids_v1 capability".into(),
                ));
            }
            state.capabilities = pre_modeling_capabilities();
        }
        if state.capabilities == pre_modeling_capabilities() {
            if content_uses_modeling(&state.content)
                || state.history.iter().any(|e| {
                    content_uses_modeling(&e.before)
                        || content_uses_modeling(&e.after)
                        || e.commands.iter().any(uses_modeling)
                })
                || state
                    .requests
                    .values()
                    .any(|r| r.commands.iter().any(uses_modeling))
            {
                return Err(DocumentError::Invalid(
                    "new modeling data requires modeling_primitives_v1 capability".into(),
                ));
            }
            state.capabilities = pre_mechanical_capabilities();
        }
        if state.capabilities == pre_mechanical_capabilities() {
            if content_uses_mechanical(&state.content)
                || state.history.iter().any(|e| {
                    content_uses_mechanical(&e.before)
                        || content_uses_mechanical(&e.after)
                        || e.commands.iter().any(uses_mechanical)
                })
                || state
                    .requests
                    .values()
                    .any(|r| r.commands.iter().any(uses_mechanical))
            {
                return Err(DocumentError::Invalid(
                    "mechanical data requires mechanical_modeling_v1 capability".into(),
                ));
            }
            state.capabilities = pre_angled_capabilities();
        }
        if state.capabilities == pre_angled_capabilities() {
            if uses_angled(&state.content)
                || state.history.iter().any(uses_angled)
                || state.requests.values().any(uses_angled)
            {
                return Err(DocumentError::Invalid(
                    "angled modeling data requires angled_modeling_v1 capability".into(),
                ));
            }
            state.capabilities = pre_game_capabilities();
        }
        if state.capabilities == pre_game_capabilities() {
            if uses_game(&state.content)
                || state.history.iter().any(uses_game)
                || state.requests.values().any(uses_game)
            {
                return Err(DocumentError::Invalid(
                    "game asset data requires game_assets_v1 capability".into(),
                ));
            }
            state.capabilities = pre_modular_capabilities();
        }
        if state.capabilities == pre_modular_capabilities() {
            if uses_modular(&state.content)
                || state.history.iter().any(uses_modular)
                || state.requests.values().any(uses_modular)
            {
                return Err(DocumentError::Invalid(
                    "modular data requires modular_game_assets_v1 capability".into(),
                ));
            }
            state.capabilities = pre_articulated_capabilities();
        }
        if state.capabilities == pre_articulated_capabilities() {
            if uses_articulated(&state.content)
                || state.history.iter().any(uses_articulated)
                || state.requests.values().any(uses_articulated)
            {
                return Err(DocumentError::Invalid(
                    "articulated data requires articulated_game_assets_v1 capability".into(),
                ));
            }
            state.capabilities = pre_curved_capabilities();
        }
        if state.capabilities == pre_curved_capabilities() {
            if uses_curved(&state.content)
                || state.history.iter().any(uses_curved)
                || state.requests.values().any(uses_curved)
            {
                return Err(DocumentError::Invalid(
                    "curved modeling data requires curved_hard_surface_v1 capability".into(),
                ));
            }
            state.capabilities = pre_detailing_capabilities();
        }
        if state.capabilities == pre_detailing_capabilities() {
            if uses_detailing(&state.content)
                || state.history.iter().any(uses_detailing)
                || state.requests.values().any(uses_detailing)
            {
                return Err(DocumentError::Invalid(
                    "surface detailing data requires surface_detailing_v1 capability".into(),
                ));
            }
            state.capabilities = pre_shell_capabilities();
        }
        if state.capabilities == pre_shell_capabilities() {
            if uses_shell_finishing(&state.content)
                || state.history.iter().any(uses_shell_finishing)
                || state.requests.values().any(uses_shell_finishing)
            {
                return Err(DocumentError::Invalid(
                    "shell finishing data requires shell_finishing_v1 capability".into(),
                ));
            }
            state.capabilities = pre_attachment_capabilities();
        }
        if state.capabilities == pre_attachment_capabilities() {
            if uses_attachments(&state.content)
                || state.history.iter().any(uses_attachments)
                || state.requests.values().any(uses_attachments)
            {
                return Err(DocumentError::Invalid(
                    "surface attachment data requires surface_attachments_v1 capability".into(),
                ));
            }
            state.capabilities = pre_prismatic_capabilities();
        }
        if state.capabilities == pre_prismatic_capabilities() {
            if uses_prismatic_bevel(&state.content)
                || state.history.iter().any(uses_prismatic_bevel)
                || state.requests.values().any(uses_prismatic_bevel)
            {
                return Err(DocumentError::Invalid(
                    "prismatic bevel data requires prismatic_bevel_v1 capability".into(),
                ));
            }
            state.capabilities = pre_curved_quad_capabilities();
        }
        if state.capabilities == pre_curved_quad_capabilities() {
            if uses_curved_quad_editing(&state.content)
                || state.history.iter().any(uses_curved_quad_editing)
                || state.requests.values().any(uses_curved_quad_editing)
            {
                return Err(DocumentError::Invalid(
                    "curved quad editing data requires curved_quad_editing_v1 capability".into(),
                ));
            }
            state.capabilities = pre_opening_rim_capabilities();
        }
        if state.capabilities == pre_opening_rim_capabilities() {
            if uses_opening_rim(&state.content)
                || state.history.iter().any(uses_opening_rim)
                || state.requests.values().any(uses_opening_rim)
            {
                return Err(DocumentError::Invalid(
                    "opening rim data requires opening_rims_v1 capability".into(),
                ));
            }
            state.capabilities = pre_finishing_attributes_capabilities();
        }
        if state.capabilities == pre_finishing_attributes_capabilities() {
            if uses_finishing_attributes(&state.content)
                || state.history.iter().any(uses_finishing_attributes)
                || state.requests.values().any(uses_finishing_attributes)
            {
                return Err(DocumentError::Invalid(
                    "generated bevel charts require finishing_attributes_v1 capability".into(),
                ));
            }
            state.capabilities = pre_fitted_panel_capabilities();
        }
        if state.capabilities == pre_fitted_panel_capabilities() {
            if uses_fitted_panels(&state.content)
                || state.history.iter().any(uses_fitted_panels)
                || state.requests.values().any(uses_fitted_panels)
            {
                return Err(DocumentError::Invalid(
                    "fitted panel data requires fitted_panels_v1 capability".into(),
                ));
            }
            state.capabilities = pre_concave_offset_capabilities();
        }
        if state.capabilities == pre_concave_offset_capabilities() {
            if uses_concave_offsets(&state.content)
                || state.history.iter().any(uses_concave_offsets)
                || state.requests.values().any(uses_concave_offsets)
            {
                return Err(DocumentError::Invalid(
                    "miter profile offset data requires concave_profile_offsets_v1 capability"
                        .into(),
                ));
            }
            state.capabilities = pre_shaped_opening_rim_capabilities();
        }
        if state.capabilities == pre_shaped_opening_rim_capabilities() {
            if uses_shaped_opening_rim(&state.content)
                || state.history.iter().any(uses_shaped_opening_rim)
                || state.requests.values().any(uses_shaped_opening_rim)
            {
                return Err(DocumentError::Invalid(
                    "shaped opening rim data requires shaped_opening_rims_v1 capability".into(),
                ));
            }
            state.capabilities = pre_panel_seat_capabilities();
        }
        if state.capabilities == pre_panel_seat_capabilities() {
            if uses_panel_seats(&state.content)
                || state.history.iter().any(uses_panel_seats)
                || state.requests.values().any(uses_panel_seats)
            {
                return Err(DocumentError::Invalid(
                    "panel seat data requires panel_seats_v1 capability".into(),
                ));
            }
            state.capabilities = pre_profile_append_capabilities();
        }
        if state.capabilities == pre_profile_append_capabilities() {
            if uses_profile_append(&state.content)
                || state.history.iter().any(uses_profile_append)
                || state.requests.values().any(uses_profile_append)
            {
                return Err(DocumentError::Invalid(
                    "profile append data requires profile_append_v1 capability".into(),
                ));
            }
            state.capabilities = pre_edited_opening_rim_capabilities();
        }
        if state.capabilities == pre_edited_opening_rim_capabilities() {
            if uses_edited_opening_rim(&state.content)
                || state.history.iter().any(uses_edited_opening_rim)
                || state.requests.values().any(uses_edited_opening_rim)
            {
                return Err(DocumentError::Invalid(
                    "edited opening rim data requires edited_opening_rims_v1 capability".into(),
                ));
            }
            state.capabilities = pre_connected_bevel_capabilities();
        }
        if state.capabilities == pre_connected_bevel_capabilities() {
            if uses_connected_bevel(&state.content)
                || state.history.iter().any(uses_connected_bevel)
                || state.requests.values().any(uses_connected_bevel)
            {
                return Err(DocumentError::Invalid(
                    "connected bevel data requires connected_bevel_v1 capability".into(),
                ));
            }
            state.capabilities = capabilities();
        }
        let doc = Self {
            identity: NEXT_DOCUMENT.fetch_add(1, Ordering::Relaxed),
            state,
        };
        doc.check()?;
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
        use std::io::Write;
        let text = self.to_json()?;
        let path = path.as_ref();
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
            std::fs::rename(&temp, path)?;
            std::fs::File::open(parent)?.sync_all()?;
            Ok(())
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(temp);
        }
        result
    }
    fn check(&self) -> Result<()> {
        if self.state.next_id == 0 || !valid_name(&self.state.document_id) {
            return Err(DocumentError::Invalid("invalid document ID".into()));
        }
        if self.state.schema != SCHEMA || self.state.capabilities != capabilities() {
            return Err(DocumentError::Invalid(
                "unsupported checkpoint schema/capabilities".into(),
            ));
        }
        if self.state.cursor > self.state.history.len() {
            return Err(DocumentError::Invalid(
                "history cursor out of bounds".into(),
            ));
        }
        check_content(&self.state.content)?;
        let mut previous = None;
        let mut previous_revision = 0;
        for entry in &self.state.history {
            if entry.receipt.revision <= previous_revision
                || entry.operation_version != OPERATION_VERSION
                || entry.commands.is_empty()
                || entry.receipt.replayed
                || entry.receipt.revision > self.state.revision
                || !valid_name(&entry.receipt.backend)
            {
                return Err(DocumentError::Invalid(
                    "invalid history operation metadata".into(),
                ));
            }
            previous_revision = entry.receipt.revision;
            check_content(&entry.before)?;
            check_content(&entry.after)?;
            if previous.is_some_and(|p| p != &entry.before) {
                return Err(DocumentError::Invalid("broken history chain".into()));
            }
            previous = Some(&entry.after);
            let request = self
                .state
                .requests
                .get(&entry.receipt.request_id)
                .ok_or_else(|| DocumentError::Invalid("history request missing".into()))?;
            if request.commands != entry.commands || request.receipt != entry.receipt {
                return Err(DocumentError::Invalid("history request mismatch".into()));
            }
            if entry.receipt.outputs != entry.after.outputs {
                return Err(DocumentError::Invalid(
                    "history output receipt mismatch".into(),
                ));
            }
        }
        if let Some(first) = self.state.history.first() {
            let expected = if self.state.cursor == 0 {
                &first.before
            } else {
                &self.state.history[self.state.cursor - 1].after
            };
            if expected != &self.state.content {
                return Err(DocumentError::Invalid(
                    "current content differs from history cursor".into(),
                ));
            }
        }
        for (id, request) in &self.state.requests {
            if !valid_name(id)
                || id != &request.receipt.request_id
                || request.commands.is_empty()
                || request.receipt.revision > self.state.revision
                || request.receipt.replayed
                || !valid_name(&request.receipt.backend)
            {
                return Err(DocumentError::Invalid("invalid request ledger".into()));
            }
            for p in &request.receipt.provenance {
                if p.operation_version != OPERATION_VERSION
                    || p.operation_index >= request.commands.len()
                    || p.backend != request.receipt.backend
                {
                    return Err(DocumentError::Invalid("invalid provenance".into()));
                }
                for face in p
                    .face_ancestry
                    .iter()
                    .flat_map(|(face, ancestors)| std::iter::once(face).chain(ancestors.iter()))
                {
                    if face.0 == 0 || face.0 >= self.state.next_id {
                        return Err(DocumentError::Invalid(
                            "ancestry ID exceeds allocator".into(),
                        ));
                    }
                }
                for r in p.created.iter().chain(&p.removed) {
                    let id = match r {
                        EntityRef::Vertex(v) => v.0,
                        EntityRef::Edge(e) => e.0,
                        EntityRef::Face(f) => f.0,
                    };
                    if id == 0 || id >= self.state.next_id {
                        return Err(DocumentError::Invalid(
                            "provenance ID exceeds allocator".into(),
                        ));
                    }
                }
            }
        }
        for c in std::iter::once(&self.state.content).chain(
            self.state
                .history
                .iter()
                .flat_map(|e| [&e.before, &e.after]),
        ) {
            if c.mesh.next_id > self.state.next_id {
                return Err(DocumentError::Invalid(
                    "allocator high-water mark moved backward".into(),
                ));
            }
        }
        Ok(())
    }
}

fn resolve(c: &Content, name: &str) -> Result<Selection> {
    let name = name.strip_prefix('$').unwrap_or(name);
    let selection = match (c.selections.get(name), c.outputs.get(name)) {
        (Some(a), Some(b)) if a != b => {
            return Err(DocumentError::Invalid(
                "ambiguous selection/output name".into(),
            ));
        }
        (Some(a), _) | (_, Some(a)) => a.clone(),
        _ => return Err(DocumentError::Invalid("unknown selection/output".into())),
    };
    check_selection(&c.mesh, &selection)?;
    if selection.entities.is_empty() {
        return Err(DocumentError::Invalid(
            "selection is empty after topology changes".into(),
        ));
    }
    Ok(selection)
}
fn resolve_operation(c: &Content, name: &str, op: &SelectionOperation) -> Result<Operation> {
    let s = resolve(c, name)?;
    let faces = || {
        s.entities
            .iter()
            .map(|r| {
                if let EntityRef::Face(id) = r {
                    Ok(*id)
                } else {
                    Err(DocumentError::Invalid("operation requires faces".into()))
                }
            })
            .collect::<Result<Vec<_>>>()
    };
    let edges = || {
        s.entities
            .iter()
            .map(|r| {
                if let EntityRef::Edge(id) = r {
                    Ok(*id)
                } else {
                    Err(DocumentError::Invalid("operation requires edges".into()))
                }
            })
            .collect::<Result<Vec<_>>>()
    };
    Ok(match op {
        SelectionOperation::Mirror {
            origin,
            normal,
            keep_original,
        } => Operation::Mirror {
            faces: faces()?,
            origin: *origin,
            normal: *normal,
            keep_original: *keep_original,
        },
        SelectionOperation::LinearArray { offset, count } => Operation::LinearArray {
            faces: faces()?,
            offset: *offset,
            count: *count,
        },
        SelectionOperation::RadialArray {
            axis_origin,
            axis_direction,
            step_degrees,
            count,
        } => Operation::RadialArray {
            faces: faces()?,
            axis_origin: *axis_origin,
            axis_direction: *axis_direction,
            step_degrees: *step_degrees,
            count: *count,
        },
        SelectionOperation::ShellFinish { params } => Operation::ShellFinish {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::SurfaceAttach {
            target_selection,
            params,
        } => Operation::SurfaceAttach {
            faces: faces()?,
            target_faces: resolve(c, target_selection)?
                .entities
                .iter()
                .map(|r| match r {
                    EntityRef::Face(f) => Ok(*f),
                    _ => Err(DocumentError::Invalid(
                        "surface attachment target requires face selection".into(),
                    )),
                })
                .collect::<Result<Vec<_>>>()?,
            params: params.clone(),
        },
        SelectionOperation::CurveRepeat { params } => Operation::CurveRepeat {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::Subdivide {} => Operation::Subdivide { faces: faces()? },
        SelectionOperation::SubdivideSemiSharp { decay } => Operation::SubdivideSemiSharp {
            faces: faces()?,
            decay: *decay,
        },
        SelectionOperation::OpeningRim {
            hole,
            width,
            segments,
            profile,
        } => {
            let fs = faces()?;
            if fs.len() != 1 {
                return Err(DocumentError::Invalid(
                    "opening rim requires exactly one cap face".into(),
                ));
            }
            Operation::OpeningRim {
                face: fs[0],
                hole: hole.clone(),
                width: *width,
                segments: *segments,
                profile: *profile,
            }
        }
        SelectionOperation::ShapedOpeningRim {
            hole,
            width,
            segments,
            profile,
            corners,
        } => {
            let fs = faces()?;
            if fs.len() != 1 {
                return Err(DocumentError::Invalid(
                    "opening rim requires exactly one cap face".into(),
                ));
            }
            Operation::ShapedOpeningRim {
                face: fs[0],
                hole: hole.clone(),
                width: *width,
                segments: *segments,
                profile: *profile,
                corners: *corners,
            }
        }
        SelectionOperation::EditedOpeningRim {
            hole,
            width,
            segments,
            profile,
            corners,
        } => {
            let fs = faces()?;
            if fs.len() != 1 {
                return Err(DocumentError::Invalid(
                    "opening rim requires exactly one cap face".into(),
                ));
            }
            Operation::EditedOpeningRim {
                face: fs[0],
                hole: hole.clone(),
                width: *width,
                segments: *segments,
                profile: *profile,
                corners: *corners,
            }
        }
        SelectionOperation::PrismaticBevel {
            width,
            segments,
            attribute_policy,
        } => Operation::PrismaticBevel {
            edges: edges()?,
            width: *width,
            segments: *segments,
            attribute_policy: *attribute_policy,
        },

        SelectionOperation::ConnectedBevel { width } => Operation::ConnectedBevel {
            edges: edges()?,
            width: *width,
        },
        SelectionOperation::LocalBevel { width, segments } => Operation::LocalBevel {
            edges: edges()?,
            width: *width,
            segments: *segments,
        },
        SelectionOperation::PanelSeat { params } => {
            let fs = faces()?;
            if fs.len() != 1 {
                return Err(DocumentError::Invalid(
                    "panel_seat requires exactly one face".into(),
                ));
            }
            Operation::PanelSeat {
                face: fs[0],
                params: params.clone(),
            }
        }
        SelectionOperation::FittedPanel {
            target_selection,
            params,
        } => {
            let target_faces = resolve(c, target_selection)?
                .entities
                .iter()
                .map(|r| match r {
                    EntityRef::Face(f) => Ok(*f),
                    _ => Err(DocumentError::Invalid(
                        "fitted_panel target requires face selection".into(),
                    )),
                })
                .collect::<Result<Vec<_>>>()?;
            Operation::FittedPanel {
                faces: faces()?,
                target_faces,
                params: params.clone(),
            }
        }
        SelectionOperation::SurfaceRegion { inset, depth } => Operation::SurfaceRegion {
            faces: faces()?,
            spec: mesh_model::surface_region::Spec {
                inset: *inset,
                depth: *depth,
            },
        },
        SelectionOperation::SurfaceCut {
            path,
            direction,
            max_distance,
        } => Operation::SurfaceCut {
            faces: faces()?,
            path: path.clone(),
            direction: *direction,
            max_distance: *max_distance,
        },
        SelectionOperation::ConformSurface {
            target_selection,
            projection,
            max_distance,
            offset,
            miss,
            normal_policy,
            ambiguity,
        } => {
            let vertices = s
                .entities
                .iter()
                .map(|r| match r {
                    EntityRef::Vertex(v) => Ok(*v),
                    _ => Err(DocumentError::Invalid(
                        "conform requires vertex selection".into(),
                    )),
                })
                .collect::<Result<Vec<_>>>()?;
            let target_faces = resolve(c, target_selection)?
                .entities
                .iter()
                .map(|r| match r {
                    EntityRef::Face(f) => Ok(*f),
                    _ => Err(DocumentError::Invalid(
                        "conform target requires face selection".into(),
                    )),
                })
                .collect::<Result<Vec<_>>>()?;
            if target_faces.iter().any(|f| {
                c.mesh.faces[f]
                    .vertices
                    .iter()
                    .any(|v| vertices.contains(v))
            }) {
                return Err(DocumentError::Invalid(
                    "conform source and target must be disjoint".into(),
                ));
            }
            let target = mesh_model::game::extract(
                &c.mesh,
                &target_faces,
                mesh_model::game::RegionCap::Open,
            )
            .map_err(|e| DocumentError::Invalid(e.to_string()))?;
            Operation::ConformSurface {
                vertices,
                target: Box::new(target),
                projection: projection.clone(),
                max_distance: *max_distance,
                offset: *offset,
                miss: *miss,
                normal_policy: *normal_policy,
                ambiguity: *ambiguity,
            }
        }
        SelectionOperation::Conform {
            target_selection,
            projection,
            max_distance,
            offset,
            miss,
        } => {
            let vertices = s
                .entities
                .iter()
                .map(|r| match r {
                    EntityRef::Vertex(v) => Ok(*v),
                    _ => Err(DocumentError::Invalid(
                        "conform requires vertex selection".into(),
                    )),
                })
                .collect::<Result<Vec<_>>>()?;
            let target_faces = resolve(c, target_selection)?
                .entities
                .iter()
                .map(|r| match r {
                    EntityRef::Face(f) => Ok(*f),
                    _ => Err(DocumentError::Invalid(
                        "conform target requires face selection".into(),
                    )),
                })
                .collect::<Result<Vec<_>>>()?;
            if target_faces.iter().any(|f| {
                c.mesh.faces[f]
                    .vertices
                    .iter()
                    .any(|v| vertices.contains(v))
            }) {
                return Err(DocumentError::Invalid(
                    "conform source and target must be disjoint".into(),
                ));
            }
            let target = mesh_model::game::extract(
                &c.mesh,
                &target_faces,
                mesh_model::game::RegionCap::Open,
            )
            .map_err(|e| DocumentError::Invalid(e.to_string()))?;
            Operation::Conform {
                vertices,
                target: Box::new(target),
                projection: projection.clone(),
                max_distance: *max_distance,
                offset: *offset,
                miss: *miss,
            }
        }
        SelectionOperation::LoopCut { factor } => {
            let e = edges()?;
            if e.len() != 1 {
                return Err(DocumentError::Invalid(
                    "loop_cut requires exactly one seed edge".into(),
                ));
            }
            Operation::LoopCut {
                edge: e[0],
                factor: *factor,
            }
        }
        SelectionOperation::EdgeSlide {
            direction,
            min_dot,
            factor,
        } => {
            let selected = edges()?;
            let length = direction
                .iter()
                .map(|&v| f64::from(v).powi(2))
                .sum::<f64>()
                .sqrt();
            if !length.is_finite()
                || length <= 0.
                || !min_dot.is_finite()
                || !(0.0..=1.0).contains(min_dot)
            {
                return Err(DocumentError::Invalid(
                    "slide direction must be finite nonzero and min_dot in [0,1]".into(),
                ));
            }
            let moving = selected
                .iter()
                .flat_map(|id| c.mesh.edges[id].vertices)
                .collect::<BTreeSet<_>>();
            let mut rails = Vec::new();
            for &v in &moving {
                let targets = c
                    .mesh
                    .edges
                    .values()
                    .filter_map(|e| {
                        let target = if e.vertices[0] == v {
                            e.vertices[1]
                        } else if e.vertices[1] == v {
                            e.vertices[0]
                        } else {
                            return None;
                        };
                        if moving.contains(&target) {
                            return None;
                        }
                        let delta = std::array::from_fn::<_, 3, _>(|k| {
                            f64::from(c.mesh.vertices[&target][k])
                                - f64::from(c.mesh.vertices[&v][k])
                        });
                        let distance = delta.iter().map(|d| d * d).sum::<f64>().sqrt();
                        let alignment = (0..3)
                            .map(|k| delta[k] * f64::from(direction[k]))
                            .sum::<f64>()
                            / (distance * length);
                        (alignment >= f64::from(*min_dot)).then_some(target)
                    })
                    .collect::<Vec<_>>();
                if targets.len() != 1 {
                    return Err(DocumentError::Invalid(format!(
                        "slide rail direction must resolve exactly one neighbor at vertex {}; found {}",
                        v.0,
                        targets.len()
                    )));
                }
                rails.push([v, targets[0]]);
            }
            Operation::EdgeSlide {
                edges: selected,
                rails,
                factor: *factor,
            }
        }
        SelectionOperation::CurvedLoopCutReprofile { factor } => {
            let e = edges()?;
            if e.len() != 1 {
                return Err(DocumentError::Invalid(
                    "loop_cut requires exactly one seed edge".into(),
                ));
            }
            Operation::CurvedLoopCutReprofile {
                edge: e[0],
                factor: *factor,
            }
        }
        SelectionOperation::CurvedEdgeSlide {
            direction,
            min_dot,
            factor,
        } => {
            let selected = edges()?;
            let length = direction
                .iter()
                .map(|&v| f64::from(v).powi(2))
                .sum::<f64>()
                .sqrt();
            if !length.is_finite()
                || length <= 0.
                || !min_dot.is_finite()
                || !(0.0..=1.0).contains(min_dot)
            {
                return Err(DocumentError::Invalid(
                    "slide direction must be finite nonzero and min_dot in [0,1]".into(),
                ));
            }
            let moving = selected
                .iter()
                .flat_map(|id| c.mesh.edges[id].vertices)
                .collect::<BTreeSet<_>>();
            let mut rails = Vec::new();
            for &v in &moving {
                let targets = c
                    .mesh
                    .edges
                    .values()
                    .filter_map(|e| {
                        let target = if e.vertices[0] == v {
                            e.vertices[1]
                        } else if e.vertices[1] == v {
                            e.vertices[0]
                        } else {
                            return None;
                        };
                        if moving.contains(&target) {
                            return None;
                        }
                        let delta = std::array::from_fn::<_, 3, _>(|k| {
                            f64::from(c.mesh.vertices[&target][k])
                                - f64::from(c.mesh.vertices[&v][k])
                        });
                        let distance = delta.iter().map(|d| d * d).sum::<f64>().sqrt();
                        let alignment = (0..3)
                            .map(|k| delta[k] * f64::from(direction[k]))
                            .sum::<f64>()
                            / (distance * length);
                        (alignment >= f64::from(*min_dot)).then_some(target)
                    })
                    .collect::<Vec<_>>();
                if targets.len() != 1 {
                    return Err(DocumentError::Invalid(format!(
                        "slide rail direction must resolve exactly one neighbor at vertex {}; found {}",
                        v.0,
                        targets.len()
                    )));
                }
                rails.push([v, targets[0]]);
            }
            Operation::CurvedEdgeSlide {
                edges: selected,
                rails,
                factor: *factor,
            }
        }
        SelectionOperation::ProfileOffsetMiter { distance } => {
            let f = faces()?;
            if f.len() != 1 {
                return Err(DocumentError::Invalid(
                    "miter profile offset requires one face".into(),
                ));
            }
            Operation::ProfileOffsetMiter {
                face: f[0],
                distance: *distance,
            }
        }
        SelectionOperation::ProfileOffset { distance } => {
            let f = faces()?;
            if f.len() != 1 {
                return Err(DocumentError::Invalid(
                    "profile offset requires one face".into(),
                ));
            }
            Operation::ProfileOffset {
                face: f[0],
                distance: *distance,
            }
        }
        SelectionOperation::HollowExtrude {
            height,
            wall,
            floor,
        } => {
            let f = faces()?;
            if f.len() != 1 {
                return Err(DocumentError::Invalid(
                    "hollow extrusion requires one face".into(),
                ));
            }
            Operation::HollowExtrude {
                face: f[0],
                height: *height,
                wall: *wall,
                floor: *floor,
            }
        }
        SelectionOperation::ClosedSweep {
            path,
            initial_up,
            twist_degrees,
        } => {
            let f = faces()?;
            if f.len() != 1 {
                return Err(DocumentError::Invalid(
                    "closed sweep requires one face".into(),
                ));
            }
            Operation::ClosedSweep {
                face: f[0],
                path: path.clone(),
                initial_up: *initial_up,
                twist_degrees: *twist_degrees,
            }
        }
        SelectionOperation::InsetRegion { distance } => Operation::InsetRegion {
            faces: faces()?,
            distance: *distance,
        },
        SelectionOperation::ExtrudeRegion { distance } => Operation::ExtrudeRegion {
            faces: faces()?,
            distance: *distance,
        },
        SelectionOperation::Game { edit } => {
            Operation::Game(mesh_model::game::GameOperation::Edit {
                faces: faces()?,
                edit: edit.clone(),
            })
        }
        SelectionOperation::FaceFeature {
            feature,
            anchor,
            tangent,
            offset,
            material,
        } => {
            let f = faces()?;
            let face = model(mesh_model::mechanical::coplanar_frame_face(&c.mesh, &f))?;
            Operation::FaceFeature {
                face,
                feature: feature.clone(),
                anchor: *anchor,
                tangent: *tangent,
                offset: *offset,
                material: *material,
            }
        }
        SelectionOperation::PrismaticFillet { width, segments } => {
            Operation::Game(mesh_model::game::GameOperation::PrismaticFillet {
                edges: edges()?,
                width: *width,
                segments: *segments,
            })
        }
        SelectionOperation::FilletEdges { radius, segments } => Operation::FilletEdges {
            edges: edges()?,
            radius: *radius,
            segments: *segments,
        },
        SelectionOperation::FilletNetwork { radius, segments } => Operation::FilletNetwork {
            edges: edges()?,
            radius: *radius,
            segments: *segments,
        },
        SelectionOperation::ChamferNetwork { width } => Operation::ChamferNetwork {
            edges: edges()?,
            width: *width,
        },
        SelectionOperation::Deform { deformation } => {
            let vertices = s
                .entities
                .iter()
                .map(|r| {
                    if let EntityRef::Vertex(v) = r {
                        Ok(*v)
                    } else {
                        Err(DocumentError::Invalid(
                            "deformation requires vertex selection".into(),
                        ))
                    }
                })
                .collect::<Result<Vec<_>>>()?;
            Operation::Deform {
                vertices,
                deformation: deformation.clone(),
            }
        }
        SelectionOperation::DissolveEdges {} => Operation::DissolveEdges { edges: edges()? },
        SelectionOperation::BevelProfile {
            width,
            segments,
            attribute_policy,
        } => Operation::BevelProfile {
            edges: edges()?,
            width: *width,
            segments: *segments,
            attribute_policy: *attribute_policy,
        },
        SelectionOperation::SetQuadDiagonal { diagonal } => Operation::SetQuadDiagonal {
            faces: faces()?,
            diagonal: *diagonal,
        },
        SelectionOperation::SetFaceShading { shading } => Operation::SetFaceShading {
            faces: faces()?,
            shading: *shading,
        },
        SelectionOperation::Sweep {
            path,
            initial_up,
            twist_degrees,
        } => {
            let f = faces()?;
            if f.len() != 1 {
                return Err(DocumentError::Invalid(
                    "sweep requires exactly one face".into(),
                ));
            }
            Operation::Sweep {
                face: f[0],
                path: path.clone(),
                initial_up: *initial_up,
                twist_degrees: *twist_degrees,
            }
        }
        SelectionOperation::Revolve {
            axis_origin,
            axis_direction,
            angle_degrees,
            segments,
        } => {
            let f = faces()?;
            if f.len() != 1 {
                return Err(DocumentError::Invalid(
                    "revolve requires exactly one face".into(),
                ));
            }
            Operation::Revolve {
                face: f[0],
                axis_origin: *axis_origin,
                axis_direction: *axis_direction,
                angle_degrees: *angle_degrees,
                segments: *segments,
            }
        }
        SelectionOperation::ExtrudeProfile { height } => {
            let f = faces()?;
            if f.len() != 1 {
                return Err(DocumentError::Invalid(
                    "profile extrusion requires exactly one face".into(),
                ));
            }
            Operation::ExtrudeProfile {
                face: f[0],
                height: *height,
            }
        }
        SelectionOperation::BevelEdges { width } => Operation::BevelEdges {
            edges: edges()?,
            width: *width,
        },
        SelectionOperation::Bevel { width } => {
            let e = edges()?;
            if e.len() != 1 {
                return Err(DocumentError::Invalid(
                    "bevel requires exactly one edge".into(),
                ));
            }
            Operation::Bevel {
                edge: e[0],
                width: *width,
            }
        }
        SelectionOperation::SetMaterial { material } => Operation::SetMaterial {
            faces: faces()?,
            material: *material,
        },
        SelectionOperation::SetEdgeAttributes { seam, crease } => Operation::SetEdgeAttributes {
            edges: edges()?,
            seam: *seam,
            crease: *crease,
        },
        SelectionOperation::SetCornerUvs { uvs } => {
            let f = faces()?;
            if f.len() != 1 {
                return Err(DocumentError::Invalid(
                    "corner UV assignment requires exactly one face".into(),
                ));
            }
            Operation::SetCornerUvs {
                face: f[0],
                uvs: uvs.clone(),
            }
        }
        SelectionOperation::Extrude { offset } => Operation::Extrude {
            faces: faces()?,
            offset: *offset,
        },
        SelectionOperation::Inset { distance } => {
            let f = faces()?;
            if f.len() != 1 {
                return Err(DocumentError::Invalid(
                    "inset requires exactly one face".into(),
                ));
            }
            Operation::Inset {
                face: f[0],
                distance: *distance,
            }
        }
        SelectionOperation::DeleteFaces {} => Operation::DeleteFaces { faces: faces()? },
        SelectionOperation::Transform { matrix, offset } => {
            let vertices = s
                .entities
                .iter()
                .map(|r| {
                    if let EntityRef::Vertex(v) = r {
                        Ok(*v)
                    } else {
                        Err(DocumentError::Invalid(
                            "transform requires vertex selection".into(),
                        ))
                    }
                })
                .collect::<Result<Vec<_>>>()?;
            Operation::Transform {
                vertices,
                matrix: *matrix,
                offset: *offset,
            }
        }
        SelectionOperation::EdgeFlip {} => {
            let e = edges()?;
            if e.len() != 1 {
                return Err(DocumentError::Invalid(
                    "flip requires exactly one edge".into(),
                ));
            }
            Operation::EdgeFlip { edge: e[0] }
        }
        SelectionOperation::EdgeCollapse {} => {
            let e = edges()?;
            if e.len() != 1 {
                return Err(DocumentError::Invalid(
                    "collapse requires exactly one edge".into(),
                ));
            }
            Operation::EdgeCollapse { edge: e[0] }
        }
    })
}
struct MetadataExecutor;
impl Executor for MetadataExecutor {
    fn backend_name(&self) -> &str {
        "document-metadata"
    }
    fn execute(&mut self, _: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        Err("metadata executor cannot execute geometry".into())
    }
}
impl Document {
    pub fn lookup_receipt(
        &self,
        request_id: &str,
        commands: &[Command],
    ) -> Result<Option<CommitReceipt>> {
        match self.state.requests.get(request_id) {
            None => Ok(None),
            Some(old) => {
                if old.commands != commands {
                    return Err(DocumentError::RequestConflict);
                }
                let mut receipt = old.receipt.clone();
                receipt.replayed = true;
                Ok(Some(receipt))
            }
        }
    }
    pub fn id(&self) -> &str {
        &self.state.document_id
    }
    pub fn history(&self) -> Vec<CommitReceipt> {
        self.state
            .history
            .iter()
            .map(|e| e.receipt.clone())
            .collect()
    }
    pub fn history_cursor(&self) -> usize {
        self.state.cursor
    }
    pub fn set_selection(
        &mut self,
        name: impl Into<String>,
        kind: EntityKind,
        ids: Vec<u64>,
    ) -> Result<CommitReceipt> {
        let name = name.into();
        let entities = ids
            .into_iter()
            .map(|id| match kind {
                EntityKind::Vertex => EntityRef::Vertex(VertexId(id)),
                EntityKind::Edge => EntityRef::Edge(EdgeId(id)),
                EntityKind::Face => EntityRef::Face(FaceId(id)),
            })
            .collect();
        self.apply_commands(
            format!(
                "selection:{}:{}",
                self.revision(),
                NEXT_DOCUMENT.fetch_add(1, Ordering::Relaxed)
            ),
            vec![Command::SetSelection {
                name,
                selection: Selection { entities },
            }],
            &mut MetadataExecutor,
        )
    }
    pub fn resolve_selection(&self, name: &str) -> Result<Vec<RevisionRef>> {
        Ok(resolve(&self.state.content, name)?
            .entities
            .into_iter()
            .map(|entity| RevisionRef {
                document_id: self.id().to_owned(),
                revision: self.revision(),
                entity,
            })
            .collect())
    }
    pub fn check_ref(&self, reference: &RevisionRef) -> Result<EntityRef> {
        if reference.document_id != self.id() || reference.revision != self.revision() {
            return Err(DocumentError::Stale);
        }
        check_selection(
            self.mesh(),
            &Selection {
                entities: vec![reference.entity],
            },
        )?;
        Ok(reference.entity)
    }
    pub fn resolve_faces(&self, name: &str) -> Result<Vec<FaceId>> {
        resolve(&self.state.content, name)?
            .entities
            .into_iter()
            .map(|r| match r {
                EntityRef::Face(f) => Ok(f),
                _ => Err(DocumentError::Invalid(
                    "selection is not exclusively faces".into(),
                )),
            })
            .collect()
    }
}

#[cfg(test)]
mod persistence_tests {
    use super::*;
    struct Reference;
    impl Executor for Reference {
        fn backend_name(&self) -> &str {
            "test-only-reference"
        }
        fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
            mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
        }
    }
    fn checkpoint() -> Checkpoint {
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply(
            "box",
            vec![Operation::Primitive(mesh_model::Primitive::Box {
                size: [2.; 3],
            })],
            &mut Reference,
        )
        .unwrap();
        let id = d.mesh().faces.keys().next().unwrap().0;
        d.set_selection("face", EntityKind::Face, vec![id]).unwrap();
        d.state
    }
    fn with_valid_checksum(state: Checkpoint) -> String {
        serde_json::to_string(&FileEnvelope {
            schema: SCHEMA,
            checksum: checksum(&state).unwrap(),
            payload: state,
        })
        .unwrap()
    }
    #[test]
    fn semantic_history_and_allocator_corruption_rejected_even_with_recomputed_checksum() {
        let mut state = checkpoint();
        state.next_id = 1;
        assert!(Document::from_json(&with_valid_checksum(state)).is_err());
        let mut state = checkpoint();
        let id = *state.content.mesh.faces.keys().next().unwrap();
        state.history[1]
            .before
            .selections
            .insert("tamper".into(), Selection::faces([id]));
        assert!(Document::from_json(&with_valid_checksum(state)).is_err());
        let mut state = checkpoint();
        state.history[0].operation_version = 999;
        assert!(Document::from_json(&with_valid_checksum(state)).is_err());
        let mut state = checkpoint();
        state.capabilities.push("unknown".into());
        assert!(Document::from_json(&with_valid_checksum(state)).is_err());
    }
    #[test]
    fn mechanical_capability_guards_active_and_abandoned_requests() {
        let mut old = checkpoint();
        old.capabilities = pre_mechanical_capabilities();
        assert!(Document::from_json(&with_valid_checksum(old)).is_ok());
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply(
            "box",
            vec![Operation::Primitive(mesh_model::Primitive::Box {
                size: [2.; 3],
            })],
            &mut Reference,
        )
        .unwrap();
        d.apply(
            "fillet",
            vec![Operation::FilletNetwork {
                edges: d.mesh().edges.keys().copied().collect(),
                radius: 0.25,
                segments: 2,
            }],
            &mut Reference,
        )
        .unwrap();
        let mut state: Checkpoint =
            serde_json::from_slice(&serde_json::to_vec(&d.state).unwrap()).unwrap();
        state.capabilities = pre_mechanical_capabilities();
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("mechanical_modeling_v1")
        );
        d.undo().unwrap();
        d.apply(
            "branch",
            vec![Operation::SetMaterial {
                faces: d.mesh().faces.keys().copied().collect(),
                material: 9,
            }],
            &mut Reference,
        )
        .unwrap();
        let mut state: Checkpoint =
            serde_json::from_slice(&serde_json::to_vec(&d.state).unwrap()).unwrap();
        state.capabilities = pre_mechanical_capabilities();
        assert!(
            !state
                .history
                .iter()
                .flat_map(|e| &e.commands)
                .any(uses_mechanical)
        );
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("mechanical_modeling_v1")
        );
    }
    #[test]
    fn angled_capability_guards_active_history_and_abandoned_requests() {
        let mut old = checkpoint();
        old.capabilities = pre_angled_capabilities();
        assert!(Document::from_json(&with_valid_checksum(old)).is_ok());
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply(
            "box",
            vec![Operation::Primitive(mesh_model::Primitive::Box {
                size: [2.; 3],
            })],
            &mut Reference,
        )
        .unwrap();
        d.apply(
            "cut",
            vec![Operation::PlaneCut {
                origin: [0.; 3],
                normal: [0., 0., 1.],
                keep: mesh_model::boolean::CutSide::Negative,
                cap: true,
                cap_material: 0,
                separation: 0.,
            }],
            &mut Reference,
        )
        .unwrap();
        for abandoned in [false, true] {
            if abandoned {
                d.undo().unwrap();
                d.apply(
                    "branch",
                    vec![Operation::SetMaterial {
                        faces: d.mesh().faces.keys().copied().collect(),
                        material: 3,
                    }],
                    &mut Reference,
                )
                .unwrap();
                assert!(!d.state.history.iter().any(uses_angled));
            }
            let mut state: Checkpoint =
                serde_json::from_slice(&serde_json::to_vec(&d.state).unwrap()).unwrap();
            state.capabilities = pre_angled_capabilities();
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("angled_modeling_v1")
            );
        }
    }
    #[test]
    fn game_capability_required_for_history_and_old_checkpoints_upgrade() {
        let mut state = checkpoint();
        state.capabilities = pre_game_capabilities();
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .unwrap()
                .capabilities()
                .contains(&"game_assets_v1".into())
        );
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply(
            "grid",
            vec![Operation::Game(mesh_model::game::GameOperation::Create {
                surface: mesh_model::game::Surface::Grid {
                    size: [2.; 2],
                    divisions: [2; 2],
                },
                origin: [0.; 3],
                material: 0,
            })],
            &mut Reference,
        )
        .unwrap();
        d.undo().unwrap();
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        state.capabilities = pre_game_capabilities();
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("game_assets_v1")
        );
    }
    #[test]
    fn modular_capability_checks_abandoned_history_and_upgrades_old_game_documents() {
        let mut state = checkpoint();
        state.capabilities = pre_modular_capabilities();
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .unwrap()
                .capabilities()
                .contains(&"modular_game_assets_v1".into())
        );
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply(
            "grid",
            vec![Operation::Game(mesh_model::game::GameOperation::Create {
                surface: mesh_model::game::Surface::Grid {
                    size: [2.; 2],
                    divisions: [2; 2],
                },
                origin: [0.; 3],
                material: 0,
            })],
            &mut Reference,
        )
        .unwrap();
        d.apply(
            "charts",
            vec![Operation::Game(mesh_model::game::GameOperation::Edit {
                faces: d.mesh().faces.keys().copied().collect(),
                edit: mesh_model::game::Edit::UnwrapCharts {
                    padding: 0.01,
                    channel: 0,
                },
            })],
            &mut Reference,
        )
        .unwrap();
        d.undo().unwrap();
        let mut state: Checkpoint =
            serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
        state.capabilities = pre_modular_capabilities();
        assert!(
            Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap()
                .to_string()
                .contains("modular_game_assets_v1")
        );
    }
    #[test]
    fn articulated_capability_checks_current_history_and_abandoned_receipts() {
        let mut old = checkpoint();
        old.capabilities = pre_articulated_capabilities();
        assert!(
            Document::from_json(&with_valid_checksum(old))
                .unwrap()
                .capabilities()
                .contains(&"articulated_game_assets_v1".into())
        );
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply(
            "box",
            vec![Operation::Primitive(mesh_model::Primitive::Box {
                size: [2.; 3],
            })],
            &mut Reference,
        )
        .unwrap();
        d.apply(
            "copy",
            vec![Operation::Game(mesh_model::game::GameOperation::Edit {
                faces: d.mesh().faces.keys().copied().collect(),
                edit: mesh_model::game::Edit::DuplicateRegion {
                    offset: [4., 0., 0.],
                    cap: mesh_model::game::RegionCap::Open,
                },
            })],
            &mut Reference,
        )
        .unwrap();
        for stage in 0..3 {
            if stage == 1 {
                d.undo().unwrap();
            }
            if stage == 2 {
                d.apply(
                    "new-branch",
                    vec![Operation::SetMaterial {
                        faces: d.mesh().faces.keys().copied().collect(),
                        material: 2,
                    }],
                    &mut Reference,
                )
                .unwrap();
            }
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
            state.capabilities = pre_articulated_capabilities();
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("articulated_game_assets_v1")
            );
        }
    }
    #[test]
    fn articulated_classifier_covers_program_and_selection_payloads() {
        for kind in [
            "duplicate_region",
            "separate_region",
            "cut_region",
            "connect_corners",
            "prismatic_fillet",
            "unwrap_disk",
        ] {
            assert!(uses_articulated(
                &serde_json::json!({"nested":[{"kind":kind}]})
            ));
        }
        assert!(!uses_articulated(&serde_json::json!({"kind":"grid"})));
    }
    #[test]
    fn attachment_capability_covers_current_history_and_abandoned_receipts() {
        use mesh_model::{conform, surface_attach::SurfaceAttachParams};
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply(
            "box",
            vec![Operation::Primitive(mesh_model::Primitive::Box {
                size: [0.2; 3],
            })],
            &mut Reference,
        )
        .unwrap();
        let faces = d.mesh().faces.keys().copied().collect::<Vec<_>>();
        d.apply(
            "target",
            vec![Operation::LinearArray {
                faces: faces.clone(),
                offset: [0., 0., -3.],
                count: 2,
            }],
            &mut Reference,
        )
        .unwrap();
        let target_faces = d
            .mesh()
            .faces
            .iter()
            .filter(|(id, f)| {
                !faces.contains(id)
                    && f.vertices
                        .iter()
                        .all(|v| (d.mesh().vertices[v][2] + 2.9).abs() < 1e-5)
            })
            .map(|(id, _)| *id)
            .collect();
        d.apply(
            "attach",
            vec![Operation::SurfaceAttach {
                faces,
                target_faces,
                params: SurfaceAttachParams {
                    samples: vec![[0., 0., -2.]],
                    projection: conform::Projection::Nearest,
                    max_distance: 2.,
                    normal_offset: 0.01,
                    anchor: [0., 0., -0.1],
                    source_forward: [1., 0., 0.],
                    source_up: [0., 0., 1.],
                    target_forward: [1., 0., 0.],
                    normal_policy: conform::NormalPolicy::HitTriangle,
                    ambiguity: conform::AmbiguityPolicy::Canonical,
                    keep_original: false,
                },
            }],
            &mut Reference,
        )
        .unwrap();
        for stage in 0..3 {
            if stage == 1 {
                d.undo().unwrap();
            }
            if stage == 2 {
                d.apply(
                    "branch",
                    vec![Operation::SetMaterial {
                        faces: d.mesh().faces.keys().copied().collect(),
                        material: 2,
                    }],
                    &mut Reference,
                )
                .unwrap();
            }
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
            state.capabilities = pre_attachment_capabilities();
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("surface_attachments_v1")
            );
        }
        let mut legacy = checkpoint();
        legacy.capabilities = pre_attachment_capabilities();
        assert!(
            Document::from_json(&with_valid_checksum(legacy))
                .unwrap()
                .capabilities()
                .contains(&"surface_attachments_v1".into())
        );
    }
    #[test]
    fn shell_capability_checks_current_history_and_abandoned_receipts() {
        let mut old = checkpoint();
        old.capabilities = pre_shell_capabilities();
        assert!(
            Document::from_json(&with_valid_checksum(old))
                .unwrap()
                .capabilities()
                .contains(&"shell_finishing_v1".into())
        );
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply(
            "plane",
            vec![Operation::Primitive(mesh_model::Primitive::Plane {
                size: [2.; 2],
            })],
            &mut Reference,
        )
        .unwrap();
        d.apply(
            "shell",
            vec![Operation::ShellFinish {
                faces: d.mesh().faces.keys().copied().collect(),
                params: mesh_model::shell_finish::ShellParams {
                    thickness: 0.2,
                    material: 0,
                    rim: mesh_model::shell_finish::RimProfile::Chamfer { width: 0.05 },
                },
            }],
            &mut Reference,
        )
        .unwrap();
        for stage in 0..3 {
            if stage == 1 {
                d.undo().unwrap();
            }
            if stage == 2 {
                d.apply(
                    "new-branch",
                    vec![Operation::SetMaterial {
                        faces: d.mesh().faces.keys().copied().collect(),
                        material: 2,
                    }],
                    &mut Reference,
                )
                .unwrap();
            }
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
            state.capabilities = pre_shell_capabilities();
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("shell_finishing_v1")
            );
        }
    }
    #[test]
    fn shell_classifier_distinguishes_legacy_multi_sweep() {
        use serde_json::json;
        for kind in ["shell_finish", "curve_repeat"] {
            assert!(uses_shell_finishing(&json!({"nested":[{"kind":kind}]})));
        }
        for payload in [
            json!({"kind":"multi_sweep","parameters":{"params":{"holes":[{"name":"bore"}]}}}),
            json!({"kind":"multi_sweep","params":{"holes":[{"name":"bore"}]}}),
        ] {
            assert!(uses_shell_finishing(&payload));
        }
        for payload in [
            json!({"kind":"multi_sweep","params":{}}),
            json!({"kind":"multi_sweep","params":{"holes":[]}}),
            json!({"kind":"solidify"}),
            json!({"kind":"profile","holes":[{"name":"bore"}]}),
        ] {
            assert!(!uses_shell_finishing(&payload));
        }
    }
    #[test]
    fn detailing_capability_checks_current_history_and_abandoned_receipts() {
        let mut old = checkpoint();
        old.capabilities = pre_detailing_capabilities();
        assert!(
            Document::from_json(&with_valid_checksum(old))
                .unwrap()
                .capabilities()
                .contains(&"surface_detailing_v1".into())
        );
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply(
            "plane",
            vec![Operation::Primitive(mesh_model::Primitive::Plane {
                size: [2.; 2],
            })],
            &mut Reference,
        )
        .unwrap();
        d.apply(
            "refine",
            vec![Operation::SurfaceRegion {
                faces: d.mesh().faces.keys().copied().collect(),
                spec: mesh_model::surface_region::Spec {
                    inset: 0.05,
                    depth: 0.05,
                },
            }],
            &mut Reference,
        )
        .unwrap();
        for stage in 0..3 {
            if stage == 1 {
                d.undo().unwrap();
            }
            if stage == 2 {
                d.apply(
                    "new-branch",
                    vec![Operation::SetMaterial {
                        faces: d.mesh().faces.keys().copied().collect(),
                        material: 2,
                    }],
                    &mut Reference,
                )
                .unwrap();
            }
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
            state.capabilities = pre_detailing_capabilities();
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("surface_detailing_v1")
            );
        }
    }
    #[test]
    fn detailing_classifier_covers_all_new_payloads() {
        for kind in [
            "surface_region",
            "surface_cut",
            "conform_surface",
            "multi_sweep",
        ] {
            assert!(uses_detailing(
                &serde_json::json!({"nested":[{"kind":kind}]})
            ));
        }
        assert!(!uses_detailing(&serde_json::json!({"kind":"conform"})));
    }
    #[test]
    fn curved_capability_checks_current_history_and_abandoned_receipts() {
        let mut old = checkpoint();
        old.capabilities = pre_curved_capabilities();
        assert!(
            Document::from_json(&with_valid_checksum(old))
                .unwrap()
                .capabilities()
                .contains(&"curved_hard_surface_v1".into())
        );
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply(
            "box",
            vec![Operation::Primitive(mesh_model::Primitive::Box {
                size: [2.; 3],
            })],
            &mut Reference,
        )
        .unwrap();
        d.apply(
            "refine",
            vec![Operation::SubdivideSemiSharp {
                faces: d.mesh().faces.keys().copied().collect(),
                decay: 0.25,
            }],
            &mut Reference,
        )
        .unwrap();
        for stage in 0..3 {
            if stage == 1 {
                d.undo().unwrap();
            }
            if stage == 2 {
                d.apply(
                    "new-branch",
                    vec![Operation::SetMaterial {
                        faces: d.mesh().faces.keys().copied().collect(),
                        material: 2,
                    }],
                    &mut Reference,
                )
                .unwrap();
            }
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
            state.capabilities = pre_curved_capabilities();
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("curved_hard_surface_v1")
            );
        }
    }
    #[test]
    fn prismatic_program_parameter_replay_and_native_roundtrip() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../../docs/examples/prismatic-bevel.jsonl"))
                .unwrap();
        let commands: Vec<Command> = serde_json::from_value(fixture["commands"].clone()).unwrap();
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands("opening", commands, &mut Reference)
            .unwrap();
        assert_eq!(
            d.state.content.outputs["opening_bevel.bevel_faces"]
                .entities
                .len(),
            16
        );
        let saved = d.to_json().unwrap();
        let mut loaded = Document::from_json(&saved).unwrap();
        assert_eq!(loaded.mesh(), d.mesh());
        let command: Command = serde_json::from_value(
            serde_json::json!({"command":"set_parameters","values":{"width":0.035}}),
        )
        .unwrap();
        loaded
            .apply_commands("resize", vec![command], &mut Reference)
            .unwrap();
        mesh_model::validate(loaded.mesh()).unwrap();
        assert_ne!(loaded.mesh(), d.mesh());
        assert_eq!(
            loaded.state.content.outputs["opening_bevel.bevel_faces"]
                .entities
                .len(),
            16
        );
    }
    #[test]
    fn shaped_opening_rim_capability_guards_program_history_and_abandoned_receipts() {
        let mut old = checkpoint();
        old.capabilities = pre_shaped_opening_rim_capabilities();
        assert!(
            Document::from_json(&with_valid_checksum(old))
                .unwrap()
                .capabilities()
                .contains(&"shaped_opening_rims_v1".into())
        );
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../docs/examples/shaped-opening-rim.jsonl"
        ))
        .unwrap();
        let commands: Vec<Command> = serde_json::from_value(fixture["commands"].clone()).unwrap();
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands("shaped", commands, &mut Reference)
            .unwrap();
        for stage in 0..3 {
            if stage == 1 {
                d.undo().unwrap();
            }
            if stage == 2 {
                d.apply(
                    "branch",
                    vec![Operation::Primitive(mesh_model::Primitive::Box {
                        size: [2.; 3],
                    })],
                    &mut Reference,
                )
                .unwrap();
            }
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
            state.capabilities = pre_shaped_opening_rim_capabilities();
            let error = Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap();
            assert!(
                error.to_string().contains("shaped_opening_rims_v1"),
                "{error}"
            );
        }
        assert!(uses_shaped_opening_rim(
            &serde_json::json!({"nested":[{"kind":"shaped_opening_rim"}]})
        ));
    }
    #[test]
    fn edited_opening_rim_capability_guards_program_history_and_abandoned_receipts() {
        let mut old = checkpoint();
        old.capabilities = pre_edited_opening_rim_capabilities();
        assert!(
            Document::from_json(&with_valid_checksum(old))
                .unwrap()
                .capabilities()
                .contains(&"edited_opening_rims_v1".into())
        );
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../docs/examples/edited-opening-rim.jsonl"
        ))
        .unwrap();
        let commands: Vec<Command> = serde_json::from_value(fixture["commands"].clone()).unwrap();
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands("shaped", commands, &mut Reference)
            .unwrap();
        for stage in 0..3 {
            if stage == 1 {
                d.undo().unwrap();
            }
            if stage == 2 {
                d.apply(
                    "branch",
                    vec![Operation::Primitive(mesh_model::Primitive::Box {
                        size: [2.; 3],
                    })],
                    &mut Reference,
                )
                .unwrap();
            }
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
            state.capabilities = pre_edited_opening_rim_capabilities();
            let error = Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap();
            assert!(
                error.to_string().contains("edited_opening_rims_v1"),
                "{error}"
            );
        }
        assert!(uses_edited_opening_rim(
            &serde_json::json!({"nested":[{"kind":"edited_opening_rim"}]})
        ));
    }
    #[test]
    fn opening_rim_capability_migrates_only_clean_states_and_checks_all_ledgers() {
        let mut old = checkpoint();
        old.capabilities = pre_opening_rim_capabilities();
        assert!(
            Document::from_json(&with_valid_checksum(old))
                .unwrap()
                .capabilities()
                .contains(&"opening_rims_v1".into())
        );
        let mut d = Document::new(PolyMesh::default()).unwrap();
        let profile = mesh_model::Profile {
            outer: mesh_model::ProfileShape::Rectangle {
                center: [0.; 2],
                size: [8., 6.],
            },
            holes: vec![mesh_model::ProfileHole {
                name: "opening".into(),
                shape: mesh_model::ProfileShape::Rectangle {
                    center: [0.; 2],
                    size: [4., 2.],
                },
            }],
        };
        d.apply(
            "profile",
            vec![Operation::Primitive(mesh_model::Primitive::Profile {
                profile,
            })],
            &mut Reference,
        )
        .unwrap();
        let face = *d.mesh().faces.keys().next().unwrap();
        d.apply(
            "prism",
            vec![Operation::ExtrudeProfile { face, height: 3. }],
            &mut Reference,
        )
        .unwrap();
        let face = *d
            .mesh()
            .faces
            .iter()
            .find(|(_, f)| {
                !f.hole_names.is_empty() && f.vertices.iter().all(|v| d.mesh().vertices[v][2] == 3.)
            })
            .unwrap()
            .0;
        d.apply(
            "rim",
            vec![Operation::OpeningRim {
                face,
                hole: "opening".into(),
                width: 0.2,
                segments: 4,
                profile: mesh_model::opening_rim::Profile::Round,
            }],
            &mut Reference,
        )
        .unwrap();
        for stage in 0..3 {
            if stage == 1 {
                d.undo().unwrap();
            }
            if stage == 2 {
                d.apply(
                    "branch",
                    vec![Operation::SetMaterial {
                        faces: d.mesh().faces.keys().copied().collect(),
                        material: 2,
                    }],
                    &mut Reference,
                )
                .unwrap();
            }
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
            state.capabilities = pre_opening_rim_capabilities();
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("opening_rims_v1")
            );
        }
        assert!(uses_opening_rim(
            &serde_json::json!({"nested":[{"kind":"opening_rim"}]})
        ));
    }
    #[test]
    fn prismatic_capability_checks_current_history_and_abandoned_receipts() {
        let mut old = checkpoint();
        old.capabilities = pre_prismatic_capabilities();
        assert!(
            Document::from_json(&with_valid_checksum(old))
                .unwrap()
                .capabilities()
                .contains(&"prismatic_bevel_v1".into())
        );
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply(
            "box",
            vec![Operation::Primitive(mesh_model::Primitive::Box {
                size: [2.; 3],
            })],
            &mut Reference,
        )
        .unwrap();
        let edge = *d.mesh().edges.keys().next().unwrap();
        d.apply(
            "bevel",
            vec![Operation::PrismaticBevel {
                edges: vec![edge],
                width: 0.1,
                segments: 3,
                attribute_policy: Default::default(),
            }],
            &mut Reference,
        )
        .unwrap();
        for stage in 0..3 {
            if stage == 1 {
                d.undo().unwrap();
            }
            if stage == 2 {
                d.apply(
                    "new-branch",
                    vec![Operation::SetMaterial {
                        faces: d.mesh().faces.keys().copied().collect(),
                        material: 2,
                    }],
                    &mut Reference,
                )
                .unwrap();
            }
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
            state.capabilities = pre_prismatic_capabilities();
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("prismatic_bevel_v1")
            );
        }
        assert!(uses_prismatic_bevel(
            &serde_json::json!({"nested":[{"kind":"prismatic_bevel"}]})
        ));
        assert!(!uses_curved(&serde_json::json!({"kind":"prismatic_bevel"})));
    }
    #[test]
    fn finishing_attribute_capability_checks_current_history_and_abandoned_receipts() {
        let mut old = checkpoint();
        old.capabilities = pre_finishing_attributes_capabilities();
        assert!(
            Document::from_json(&with_valid_checksum(old))
                .unwrap()
                .capabilities()
                .contains(&"finishing_attributes_v1".into())
        );
        for profile in [false, true] {
            let mut d = Document::new(PolyMesh::default()).unwrap();
            d.apply(
                "box",
                vec![Operation::Primitive(mesh_model::Primitive::Box {
                    size: [2.; 3],
                })],
                &mut Reference,
            )
            .unwrap();
            let edge = *d.mesh().edges.keys().next().unwrap();
            let op = if profile {
                Operation::BevelProfile {
                    edges: vec![edge],
                    width: 0.1,
                    segments: 3,
                    attribute_policy: mesh_model::BevelAttributePolicy::GeneratedCharts,
                }
            } else {
                Operation::PrismaticBevel {
                    edges: vec![edge],
                    width: 0.1,
                    segments: 3,
                    attribute_policy: mesh_model::BevelAttributePolicy::GeneratedCharts,
                }
            };
            d.apply("finish", vec![op], &mut Reference).unwrap();
            for stage in 0..3 {
                if stage == 1 {
                    d.undo().unwrap();
                }
                if stage == 2 {
                    d.apply(
                        "branch",
                        vec![Operation::SetMaterial {
                            faces: d.mesh().faces.keys().copied().collect(),
                            material: 2,
                        }],
                        &mut Reference,
                    )
                    .unwrap();
                }
                let mut state: Checkpoint =
                    serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
                state.capabilities = pre_finishing_attributes_capabilities();
                assert!(
                    Document::from_json(&with_valid_checksum(state))
                        .err()
                        .unwrap()
                        .to_string()
                        .contains("finishing_attributes_v1")
                );
            }
        }
        assert!(uses_finishing_attributes(
            &serde_json::json!({"nested":[{"kind":"prismatic_bevel","attribute_policy":"generated_charts"}]})
        ));
        assert!(!uses_finishing_attributes(
            &serde_json::json!({"kind":"prismatic_bevel"})
        ));
    }
    #[test]
    fn curved_classifier_covers_nested_program_and_selection_payloads() {
        for kind in [
            "subdivide_semi_sharp",
            "local_bevel",
            "lattice",
            "conform",
            "conformal_uv",
            "stitch_uv",
            "pack_uv_density",
        ] {
            assert!(uses_curved(&serde_json::json!({"nested":[{"kind":kind}]})));
        }
        assert!(!uses_curved(&serde_json::json!({"kind":"subdivide"})));
    }
    #[test]
    fn equal_revision_foreign_prepared_owner_is_rejected() {
        let mut a = Document::new(PolyMesh::default()).unwrap();
        let mut b = Document::new(PolyMesh::default()).unwrap();
        let p = a
            .prepare(
                "box",
                vec![Operation::Primitive(mesh_model::Primitive::Box {
                    size: [2.; 3],
                })],
                &mut Reference,
            )
            .unwrap();
        assert_eq!(a.revision(), b.revision());
        assert!(matches!(b.commit(p), Err(DocumentError::Stale)));
    }
    #[test]
    fn fitted_capability_covers_current_history_and_abandoned_receipts() {
        let mut old = checkpoint();
        old.capabilities = pre_fitted_panel_capabilities();
        assert!(
            Document::from_json(&with_valid_checksum(old))
                .unwrap()
                .capabilities()
                .contains(&"fitted_panels_v1".into())
        );
        let program = serde_json::from_str(include_str!(
            "../../../artifacts/fitted-panels/panel-program.json"
        ))
        .unwrap();
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands(
            "fitted",
            vec![Command::DefineProgram { program }],
            &mut Reference,
        )
        .unwrap();
        for stage in 0..3 {
            if stage == 1 {
                d.undo().unwrap();
            }
            if stage == 2 {
                d.apply(
                    "new_branch",
                    vec![Operation::Primitive(mesh_model::Primitive::Box {
                        size: [1.; 3],
                    })],
                    &mut Reference,
                )
                .unwrap();
            }
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
            state.capabilities = pre_fitted_panel_capabilities();
            let error = Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap();
            assert!(error.to_string().contains("fitted_panels_v1"), "{error}");
        }
        assert!(uses_fitted_panels(
            &serde_json::json!({"nested":[{"kind":"fitted_panel"}]})
        ));
        assert!(!uses_fitted_panels(
            &serde_json::json!({"kind":"shell_finish"})
        ));
    }
    #[test]
    fn concave_offset_capability_covers_current_history_and_abandoned_receipts() {
        let mut clean = checkpoint();
        clean.capabilities = pre_concave_offset_capabilities();
        assert!(
            Document::from_json(&with_valid_checksum(clean))
                .unwrap()
                .capabilities()
                .contains(&"concave_profile_offsets_v1".into())
        );
        let program = serde_json::from_str(include_str!(
            "../../../artifacts/concave-offsets/offset-program.json"
        ))
        .unwrap();
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands(
            "offset",
            vec![Command::DefineProgram { program }],
            &mut Reference,
        )
        .unwrap();
        for stage in 0..3 {
            if stage == 1 {
                d.undo().unwrap();
            }
            if stage == 2 {
                d.apply(
                    "branch",
                    vec![Operation::Primitive(mesh_model::Primitive::Box {
                        size: [1.; 3],
                    })],
                    &mut Reference,
                )
                .unwrap();
            }
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
            state.capabilities = pre_concave_offset_capabilities();
            let error = Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap();
            assert!(
                error.to_string().contains("concave_profile_offsets_v1"),
                "{error}"
            );
        }
    }
    #[test]
    fn panel_seat_capability_covers_current_history_and_receipts() {
        let mut old = checkpoint();
        old.capabilities = pre_panel_seat_capabilities();
        assert!(
            Document::from_json(&with_valid_checksum(old))
                .unwrap()
                .capabilities()
                .contains(&"panel_seats_v1".into())
        );
        let program = serde_json::from_str(include_str!(
            "../../../artifacts/panel-seats/panel-program.json"
        ))
        .unwrap();
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands(
            "panel",
            vec![Command::DefineProgram { program }],
            &mut Reference,
        )
        .unwrap();
        for stage in 0..3 {
            if stage == 1 {
                d.undo().unwrap();
            }
            if stage == 2 {
                d.apply(
                    "branch",
                    vec![Operation::Primitive(mesh_model::Primitive::Box {
                        size: [1.; 3],
                    })],
                    &mut Reference,
                )
                .unwrap();
            }
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
            state.capabilities = pre_panel_seat_capabilities();
            assert!(
                Document::from_json(&with_valid_checksum(state))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("panel_seats_v1")
            );
        }
    }
    #[test]
    fn profile_append_capability_guards_current_history_and_abandoned_receipts() {
        let mut clean = checkpoint();
        clean.capabilities = pre_profile_append_capabilities();
        assert!(
            Document::from_json(&with_valid_checksum(clean))
                .unwrap()
                .capabilities()
                .contains(&"profile_append_v1".into())
        );
        let program = serde_json::from_str(include_str!(
            "../../../artifacts/append-profile/program.json"
        ))
        .unwrap();
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands(
            "append",
            vec![Command::DefineProgram { program }],
            &mut Reference,
        )
        .unwrap();
        for stage in 0..3 {
            if stage == 1 {
                d.undo().unwrap();
            }
            if stage == 2 {
                d.apply(
                    "branch",
                    vec![Operation::Primitive(mesh_model::Primitive::Box {
                        size: [1.; 3],
                    })],
                    &mut Reference,
                )
                .unwrap();
            }
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
            state.capabilities = pre_profile_append_capabilities();
            let error = Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap();
            assert!(error.to_string().contains("profile_append_v1"), "{error}");
        }
    }
    #[test]
    fn connected_bevel_capability_guards_current_history_and_abandoned_receipts() {
        let mut clean = checkpoint();
        clean.capabilities = pre_connected_bevel_capabilities();
        assert!(
            Document::from_json(&with_valid_checksum(clean))
                .unwrap()
                .capabilities()
                .contains(&"connected_bevel_v1".into())
        );
        let example: serde_json::Value =
            serde_json::from_str(include_str!("../../../docs/examples/connected-bevel.jsonl"))
                .unwrap();
        let program = serde_json::from_value(example["commands"][0]["program"].clone()).unwrap();
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands(
            "connected",
            vec![Command::DefineProgram { program }],
            &mut Reference,
        )
        .unwrap();
        for stage in 0..3 {
            if stage == 1 {
                d.undo().unwrap();
            }
            if stage == 2 {
                d.apply(
                    "branch",
                    vec![Operation::Primitive(mesh_model::Primitive::Box {
                        size: [1.; 3],
                    })],
                    &mut Reference,
                )
                .unwrap();
            }
            let mut state: Checkpoint =
                serde_json::from_value(serde_json::to_value(&d.state).unwrap()).unwrap();
            state.capabilities = pre_connected_bevel_capabilities();
            let error = Document::from_json(&with_valid_checksum(state))
                .err()
                .unwrap();
            assert!(error.to_string().contains("connected_bevel_v1"), "{error}");
        }
        assert!(uses_connected_bevel(
            &serde_json::json!({"nested":[{"kind":"connected_bevel"}]})
        ));
    }
}
