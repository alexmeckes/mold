use crate::{SelectionOperation, components, guards, precise_features, program};
use mesh_model::{EdgeId, FaceId, Operation, OperationPlan, PolyMesh, VertexId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, thiserror::Error)]
pub enum DocumentError {
    #[error("candidate does not satisfy transaction goals")]
    Goals(Box<guards::GuardReport>),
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
    #[error(
        "request ID was retired by a current-state checkpoint; historical replay is unavailable; inspect current state before submitting a new mutation"
    )]
    RequestRetired,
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
    /// Whether this executor is the CPU reference evaluator and may directly consume
    /// the already-evaluated reference output produced during planning.
    /// Production GPU executors and independent test executors keep the default `false`.
    fn accepts_reference_output(&self) -> bool {
        false
    }
    /// Execute a validated plan, optionally receiving the reference output already
    /// computed by `mesh_model::plan_and_evaluate` when `accepts_reference_output()` is true.
    fn execute_planned(
        &mut self,
        plan: &OperationPlan,
        _reference_output: Option<PolyMesh>,
    ) -> std::result::Result<PolyMesh, ExecutionFailure> {
        self.execute_detailed(plan)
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
    PreciseRevolve {
        source: mesh_model::precise::constructors::RevolveSource,
        params: mesh_model::precise::constructors::RevolveParams,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output_prefix: Option<String>,
    },
    PreciseProfileSweep {
        source: mesh_model::precise::profile_solid::ProfileSource,
        params: mesh_model::precise::constructors::SweepParams,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output_prefix: Option<String>,
    },
    PreciseLoft {
        source: mesh_model::precise::constructors::LoftSource,
        params: mesh_model::precise::constructors::LoftParams,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output_prefix: Option<String>,
    },
    PreciseOpenSweep {
        source: mesh_model::precise::constructors::OpenSweepSource,
        params: mesh_model::precise::constructors::OpenSweepParams,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output_prefix: Option<String>,
    },
    PreciseProfileSolid {
        profile: mesh_model::precise::profile_solid::ProfileSource,
        params: mesh_model::precise::profile_solid::Params,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output_prefix: Option<String>,
    },
    PreciseFeatureStack {
        action: precise_features::Action,
    },
    /// Compare the original transaction base to its final private candidate.
    CheckGoals {
        goals: Vec<guards::Goal>,
    },
    SelectTarget {
        name: String,
        target: program::Target,
    },
    ApplyToTarget {
        target: program::Target,
        operation: SelectionOperation,
        #[serde(default)]
        output_prefix: Option<String>,
    },
    DefineComponent {
        name: String,
        selection: components::ComponentSelection,
    },
    RemoveComponent {
        name: String,
    },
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
    SetGameAssets {
        state: Box<crate::GameAssetState>,
    },
    SetSceneGraph {
        graph: Box<crate::scene_graph::SceneGraph>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EntityKind {
    Vertex,
    Edge,
    Face,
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
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub components: BTreeMap<String, components::ComponentSelection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<program::ProgramState>,
    pub mesh: PolyMesh,
    pub selections: BTreeMap<String, Selection>,
    pub outputs: BTreeMap<String, Selection>,
    #[serde(default, skip_serializing_if = "crate::GameAssetState::is_empty")]
    pub game_assets: crate::GameAssetState,
    #[serde(
        default,
        skip_serializing_if = "crate::scene_graph::SceneGraph::is_empty"
    )]
    pub scene_graph: crate::scene_graph::SceneGraph,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goals: Option<guards::GuardReport>,
    pub request_id: String,
    pub revision: u64,
    pub backend: String,
    pub replayed: bool,
    pub outputs: BTreeMap<String, Selection>,
    pub provenance: Vec<Provenance>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Entry {
    pub(crate) before: Content,
    pub(crate) after: Content,
    pub(crate) commands: Vec<Command>,
    pub(crate) receipt: CommitReceipt,
    pub(crate) operation_version: u32,
}

// Asset transactions fork a local document before editing it. Previously
// committed history can be shared across those forks, including when an undo
// followed by a new edit truncates one fork's visible history.
#[derive(Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct HistoryEntry(pub(crate) std::sync::Arc<Entry>);

impl PartialEq for HistoryEntry {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0) || *self.0 == *other.0
    }
}

impl std::ops::Deref for HistoryEntry {
    type Target = Entry;

    fn deref(&self) -> &Entry {
        &self.0
    }
}

#[cfg(test)]
impl std::ops::DerefMut for HistoryEntry {
    fn deref_mut(&mut self) -> &mut Entry {
        std::sync::Arc::make_mut(&mut self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    pub(crate) commands: Vec<Command>,
    pub(crate) receipt: CommitReceipt,
}

#[derive(Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Checkpoint {
    pub(crate) document_id: String,
    pub(crate) schema: u32,
    pub(crate) capabilities: Vec<String>,
    pub(crate) revision: u64,
    pub(crate) next_id: u64,
    pub(crate) content: Content,
    #[schemars(with = "Vec<Entry>")]
    pub(crate) history: Vec<HistoryEntry>,
    pub(crate) cursor: usize,
    pub(crate) requests: BTreeMap<String, Request>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) retired_requests: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) history_base_revision: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) dimension_target: Option<DimensionTarget>,
}

/// Bounded delivery expectations, stamped independently of editable content/history.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DimensionTarget {
    pub revision: u64,
    /// Independent drawing data. See DIMENSION_TARGET_KINDS for supported kinds.
    /// The SDK validates the full geometry policy.
    pub target: serde_json::Map<String, serde_json::Value>,
}

#[derive(Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct FileEnvelope {
    pub(crate) schema: u32,
    pub(crate) checksum: String,
    pub(crate) payload: Checkpoint,
}

/// Zero-allocation streaming FNV-1a 64-bit writer producing the exact wire digest.
pub(crate) struct Fnv1a64(u64);

impl Fnv1a64 {
    pub(crate) const fn new() -> Self {
        Self(0xcbf29ce484222325)
    }

    pub(crate) fn finish(self) -> String {
        format!("fnv1a64:{:016x}", self.0)
    }
}

impl std::io::Write for Fnv1a64 {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        for &b in buf {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x100000001b3);
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

pub(crate) fn checksum(state: &Checkpoint) -> Result<String> {
    let mut hasher = Fnv1a64::new();
    serde_json::to_writer(&mut hasher, state)?;
    Ok(hasher.finish())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChainDeformationSelection {
    pub vertices: String,
    pub params: mesh_model::arap_deform::Params,
}
