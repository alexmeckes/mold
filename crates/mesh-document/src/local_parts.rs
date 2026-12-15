//! First-class ordinary parts with independent local documents and rigid instances.
//! No source staging, inter-part welding, or inter-part contact validation occurs.
use crate::{Document, DocumentError, Executor, program, targets};
use mesh_model::assembly as model;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Arc, OnceLock, atomic::Ordering},
};

const MAX_RECORDS: usize = 1024;
const MAX_HISTORY: usize = 128;
const MAX_COMMANDS: usize = 128;

#[derive(Debug, thiserror::Error)]
pub enum AssetError {
    #[error("local part {part:?}: {source}")]
    Part {
        part: String,
        #[source]
        source: DocumentError,
    },
    #[error(transparent)]
    Document(#[from] DocumentError),
}
pub type Result<T> = std::result::Result<T, AssetError>;
fn invalid(message: impl Into<String>) -> AssetError {
    DocumentError::Invalid(message.into()).into()
}
fn scoped<T>(part: &str, result: crate::Result<T>) -> Result<T> {
    result.map_err(|source| AssetError::Part {
        part: part.into(),
        source,
    })
}
fn part_invalid(part: &str, message: impl Into<String>) -> AssetError {
    AssetError::Part {
        part: part.into(),
        source: DocumentError::Invalid(message.into()),
    }
}
fn name(value: &str) -> Result<()> {
    if value.is_empty() || value.len() > 128 || value.chars().any(char::is_control) {
        return Err(invalid(
            "local part, socket, instance and request names require 1..128 non-control characters",
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    DefinePart {
        name: String,
        program: program::Program,
        #[serde(default)]
        sockets: BTreeMap<String, model::Frame>,
    },
    EditPart {
        part: String,
        commands: Vec<crate::Command>,
    },
    RemovePart {
        part: String,
    },
    SetInstances {
        instances: Vec<model::Instance>,
    },
    SetSurfaceSockets {
        sockets: Vec<SurfaceSocket>,
    },
    SetPatterns {
        patterns: Vec<Pattern>,
    },
    SetGroups {
        groups: Vec<Group>,
    },
    SetGroupInstances {
        instances: Vec<GroupInstance>,
    },
    SetGroupPatterns {
        patterns: Vec<GroupPattern>,
    },
    SetParametric {
        definition: ParametricDefinition,
    },
    SetAssetParameters {
        values: BTreeMap<String, f64>,
    },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub asset_id: String,
    pub request_id: String,
    pub revision: u64,
    pub backend: String,
    pub replayed: bool,
    pub parts: BTreeMap<String, crate::CommitReceipt>,
}
/// Stored-state counts only; never evaluates programs, patterns or frames.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct CompactProgramInspection {
    pub step_count: usize,
    pub parameter_count: usize,
}
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct CompactPartInspection {
    pub document_id: String,
    pub revision: u64,
    pub vertices: usize,
    pub edges: usize,
    pub faces: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub program: Option<CompactProgramInspection>,
}
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct CompactInspection {
    pub asset_id: String,
    pub revision: u64,
    pub can_undo: bool,
    pub can_redo: bool,
    pub part_count: usize,
    /// Stored expanded direct/path-pattern instances, as in full inspect.instances.
    pub instance_count: usize,
    pub pattern_count: usize,
    pub group_count: usize,
    pub group_instance_count: usize,
    pub group_pattern_count: usize,
    pub parts: BTreeMap<String, CompactPartInspection>,
}
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct PartInspection {
    pub document_id: String,
    pub revision: u64,
    pub program: Option<program::Program>,
    pub outputs: BTreeMap<String, crate::Selection>,
    pub selections: BTreeMap<String, crate::Selection>,
    pub components: BTreeMap<String, crate::components::ComponentSelection>,
    pub vertices: usize,
    pub edges: usize,
    pub faces: usize,
    pub pivot: [f32; 3],
    pub sockets: BTreeMap<String, model::Frame>,
}
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct Inspection {
    pub asset_id: String,
    pub revision: u64,
    pub parts: BTreeMap<String, PartInspection>,
    pub instances: Vec<model::Instance>,
    pub patterns: Vec<Pattern>,
    pub groups: Vec<Group>,
    pub group_instances: Vec<GroupInstance>,
    pub group_patterns: Vec<GroupPattern>,
    pub path_patterns: BTreeMap<String, PathPatternInspection>,
    pub closed_path_patterns: BTreeMap<String, ClosedPathPatternInspection>,
    pub surface_patterns: BTreeMap<String, SurfacePatternInspection>,
    pub surface_socket_definitions: Vec<SurfaceSocket>,
    pub surface_sockets: Vec<SurfaceSocketInspection>,
    pub pattern_membership: BTreeMap<String, PatternMember>,
    pub authored_instances: Vec<model::Instance>,
    pub parametric: Option<ParametricDefinition>,
    pub evaluated_parameters: BTreeMap<String, f64>,
    pub dependency_graph: BTreeMap<String, Vec<String>>,
    pub can_undo: bool,
    pub can_redo: bool,
}
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct PartTargetResolution {
    pub asset_id: String,
    pub revision: u64,
    pub part: String,
    pub resolution: targets::TargetResolution,
}
#[derive(Clone)]
struct Part {
    document: Arc<Document>,
    sockets: BTreeMap<String, model::Frame>,
}
#[derive(Clone, Default)]
struct Snapshot {
    parts: BTreeMap<String, Part>,
    instances: Vec<model::Instance>,
    parametric: Option<ParametricDefinition>,
    patterns: Vec<Pattern>,
    authored_instances: Option<Vec<model::Instance>>,
    surface_sockets: Vec<SurfaceSocket>,
    groups: Vec<Group>,
    group_instances: Vec<GroupInstance>,
    group_patterns: Vec<GroupPattern>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RetainedRecipe {
    plan: mesh_model::OperationPlan,
    output: mesh_model::PolyMesh,
}
struct Recording<'a, E> {
    executor: &'a mut E,
    recipes: Vec<RetainedRecipe>,
}
impl<E: Executor> Executor for Recording<'_, E> {
    fn backend_name(&self) -> &str {
        self.executor.backend_name()
    }
    fn execute(
        &mut self,
        plan: &mesh_model::OperationPlan,
    ) -> std::result::Result<mesh_model::PolyMesh, String> {
        self.execute_detailed(plan).map_err(|e| e.to_string())
    }
    fn execute_detailed(
        &mut self,
        plan: &mesh_model::OperationPlan,
    ) -> std::result::Result<mesh_model::PolyMesh, crate::ExecutionFailure> {
        let output = self.executor.execute_detailed(plan)?;
        self.recipes.push(RetainedRecipe {
            plan: plan.clone(),
            output: output.clone(),
        });
        Ok(output)
    }
}
struct Record {
    recipes: Arc<Vec<RetainedRecipe>>,
    before: Arc<Snapshot>,
    after: Arc<Snapshot>,
    commands: Vec<Command>,
    receipt: Receipt,
}
/// Opaque validated publication data bound to one runtime asset incarnation and revision.
#[derive(Clone)]
pub struct PreparedAsset {
    identity: u64,
    base_revision: u64,
    commands: Vec<Command>,
    backend: String,
    snapshot: Arc<Snapshot>,
    receipts: BTreeMap<String, crate::CommitReceipt>,
    preparation: Option<Arc<subassemblies::Preparation>>,
    recipes: Arc<Vec<RetainedRecipe>>,
}
/// Independent part documents share immutable snapshots. A private fork always
/// receives a fresh runtime identity; Document has deliberately no public Clone.
pub struct AssetDocument {
    identity: u64,
    id: String,
    revision: u64,
    current: Arc<Snapshot>,
    records: Vec<Record>,
    history: Vec<usize>,
    cursor: usize,
    // Current-only derived state: history snapshots never retain mesh/hierarchy
    // caches. The proof is bound to the immutable `current` snapshot.
    hierarchy: OnceLock<Arc<subassemblies::Preparation>>,
}
fn fork(document: &Document) -> Document {
    Document {
        identity: crate::NEXT_DOCUMENT.fetch_add(1, Ordering::Relaxed),
        query_index: Default::default(),
        state: document.state.clone(),
    }
}
impl AssetDocument {
    pub fn new() -> Result<Self> {
        Ok(Self {
            identity: crate::NEXT_DOCUMENT.fetch_add(1, Ordering::Relaxed),
            id: crate::new_document_id()?,
            revision: 0,
            current: Arc::new(Snapshot::default()),
            records: vec![],
            history: vec![],
            cursor: 0,
            hierarchy: OnceLock::new(),
        })
    }
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn can_undo(&self) -> bool {
        self.cursor > 0
    }
    pub fn can_redo(&self) -> bool {
        self.cursor < self.history.len()
    }
    /// Bounded names/IDs and counts from the validated stored snapshot only.
    pub fn inspect_compact(&self) -> CompactInspection {
        let snapshot = &self.current;
        CompactInspection {
            asset_id: self.id.clone(),
            revision: self.revision,
            can_undo: self.can_undo(),
            can_redo: self.can_redo(),
            part_count: snapshot.parts.len(),
            instance_count: snapshot.instances.len(),
            pattern_count: snapshot.patterns.len(),
            group_count: snapshot.groups.len(),
            group_instance_count: snapshot.group_instances.len(),
            group_pattern_count: snapshot.group_patterns.len(),
            parts: snapshot
                .parts
                .iter()
                .map(|(name, part)| {
                    let document = &part.document;
                    let mesh = document.mesh();
                    (
                        name.clone(),
                        CompactPartInspection {
                            document_id: document.id().into(),
                            revision: document.revision(),
                            vertices: mesh.vertices.len(),
                            edges: mesh.edges.len(),
                            faces: mesh.faces.len(),
                            program: document.content().program.as_ref().map(|state| {
                                CompactProgramInspection {
                                    step_count: state.definition.steps.len(),
                                    parameter_count: state.definition.parameters.len(),
                                }
                            }),
                        },
                    )
                })
                .collect(),
        }
    }
    pub fn part(&self, part: &str) -> Result<&Document> {
        self.current
            .parts
            .get(part)
            .map(|p| p.document.as_ref())
            .ok_or_else(|| part_invalid(part, "unknown local part"))
    }
    pub fn inspect(&self) -> Inspection {
        Inspection {
            asset_id: self.id.clone(),
            revision: self.revision,
            parts: self
                .current
                .parts
                .iter()
                .map(|(name, p)| {
                    (
                        name.clone(),
                        PartInspection {
                            document_id: p.document.id().into(),
                            revision: p.document.revision(),
                            program: p
                                .document
                                .content()
                                .program
                                .as_ref()
                                .map(|p| p.definition.clone()),
                            outputs: p.document.content().outputs.clone(),
                            selections: p.document.content().selections.clone(),
                            components: p.document.content().components.clone(),
                            vertices: p.document.mesh().vertices.len(),
                            edges: p.document.mesh().edges.len(),
                            faces: p.document.mesh().faces.len(),
                            pivot: [0.; 3],
                            sockets: p.sockets.clone(),
                        },
                    )
                })
                .collect(),
            instances: self.current.instances.clone(),
            patterns: self.current.patterns.clone(),
            groups: self.current.groups.clone(),
            group_instances: self.current.group_instances.clone(),
            group_patterns: self.current.group_patterns.clone(),
            closed_path_patterns: closed_patterns::reports(&self.current, &self.id, self.revision)
                .expect("validated closed patterns"),
            surface_socket_definitions: self.current.surface_sockets.clone(),
            surface_patterns: surface_attachments::pattern_reports(
                &self.current,
                &self.id,
                self.revision,
            )
            .expect("validated surface patterns"),
            surface_sockets: surface_attachments::socket_reports(&self.current)
                .expect("validated surface sockets"),
            path_patterns: path_patterns::reports(&self.current, &self.id, self.revision)
                .expect("validated path patterns"),
            pattern_membership: patterns::membership(&self.current)
                .expect("validated pattern state"),
            authored_instances: self
                .current
                .authored_instances
                .clone()
                .unwrap_or_else(|| self.current.instances.clone()),
            parametric: self.current.parametric.clone(),
            evaluated_parameters: self
                .current
                .parametric
                .as_ref()
                .map(|p| p.evaluate().expect("validated parametric state"))
                .unwrap_or_default(),
            dependency_graph: patterns::dependencies(&self.current),
            can_undo: self.can_undo(),
            can_redo: self.can_redo(),
        }
    }
    pub fn resolve_target(
        &self,
        part: &str,
        target: &program::Target,
    ) -> Result<PartTargetResolution> {
        Ok(PartTargetResolution {
            asset_id: self.id.clone(),
            revision: self.revision,
            part: part.into(),
            resolution: scoped(part, self.part(part)?.resolve_target(target))?,
        })
    }
    pub fn resolve(&self) -> Result<model::Output> {
        Ok(self.resolved_hierarchy(true)?.assembly)
    }
    fn resolved_hierarchy(
        &self,
        require_instances: bool,
    ) -> Result<mesh_model::subassemblies::Output> {
        let output = if let Some(prepared) = self.hierarchy.get() {
            prepared.output().clone()
        } else {
            let (output, prepared) = subassemblies::prepare_hierarchy(&self.current)?;
            if let Some(prepared) = prepared {
                let _ = self.hierarchy.set(prepared);
            }
            output
        };
        if require_instances && output.assembly.instances.is_empty() {
            return Err(invalid(
                "assembly requires nonempty local parts and instances",
            ));
        }
        Ok(output)
    }
    fn guard(&self, expected_revision: u64) -> Result<()> {
        if expected_revision != self.revision {
            return Err(DocumentError::Stale.into());
        }
        Ok(())
    }
    pub fn apply(
        &mut self,
        expected_revision: u64,
        request_id: impl Into<String>,
        commands: Vec<Command>,
        executor: &mut impl Executor,
    ) -> Result<Receipt> {
        let _timing = mesh_model::stage_timing::Stage::root("asset_apply");
        let request_id = request_id.into();
        name(&request_id)?;
        if let Some(record) = self
            .records
            .iter()
            .find(|r| r.receipt.request_id == request_id)
        {
            if record.commands != commands {
                return Err(DocumentError::RequestConflict.into());
            }
            let mut receipt = record.receipt.clone();
            receipt.replayed = true;
            return Ok(receipt);
        }
        self.guard(expected_revision)?;
        if self.records.len() >= MAX_RECORDS {
            return Err(invalid("local asset request ledger limit 1024 reached"));
        }
        let revision = self
            .revision
            .checked_add(1)
            .ok_or_else(|| invalid("asset revision exhausted"))?;
        let (prepared, _) = self.prepare_inner(expected_revision, commands, executor, false)?;
        self.publish_prepared(prepared, request_id, revision)
    }
    /// Execute and validate once, retaining the exact private candidate for publication.
    pub fn prepare(
        &self,
        expected_revision: u64,
        commands: Vec<Command>,
        executor: &mut impl Executor,
    ) -> Result<(PreparedAsset, Preview)> {
        let (prepared, preview) =
            self.prepare_inner(expected_revision, commands, executor, true)?;
        match preview {
            Some(preview) => Ok((prepared, preview)),
            None => unreachable!("preview requested"),
        }
    }
    fn prepare_inner(
        &self,
        expected_revision: u64,
        commands: Vec<Command>,
        executor: &mut impl Executor,
        include_preview: bool,
    ) -> Result<(PreparedAsset, Option<Preview>)> {
        self.guard(expected_revision)?;
        if self.records.len() >= MAX_RECORDS {
            return Err(invalid("local asset request ledger limit 1024 reached"));
        }
        let revision = self
            .revision
            .checked_add(1)
            .ok_or_else(|| invalid("asset revision exhausted"))?;
        let backend = executor.backend_name().to_string();
        let mut recording = Recording {
            executor,
            recipes: vec![],
        };
        let executed = execute_prepared(
            &self.current,
            revision,
            &commands,
            &mut recording,
            None,
            self.hierarchy.get().map(Arc::as_ref),
        )?;
        let preview =
            include_preview.then(|| self.preview_result(backend.clone(), Ok(executed.clone())));
        Ok((
            PreparedAsset {
                identity: self.identity,
                base_revision: self.revision,
                commands,
                backend,
                snapshot: Arc::new(executed.snapshot),
                receipts: executed.receipts,
                preparation: executed.preparation,
                recipes: Arc::new(recording.recipes),
            },
            preview,
        ))
    }
    /// Publish a retained candidate without executing recipes or resolving geometry again.
    pub fn commit_prepared(
        &mut self,
        prepared: &PreparedAsset,
        request_id: impl Into<String>,
    ) -> Result<Receipt> {
        let request_id = request_id.into();
        name(&request_id)?;
        if prepared.identity != self.identity {
            return Err(DocumentError::Stale.into());
        }
        if self
            .records
            .iter()
            .any(|r| r.receipt.request_id == request_id)
        {
            return Err(DocumentError::RequestConflict.into());
        }
        self.guard(prepared.base_revision)?;
        if self.records.len() >= MAX_RECORDS {
            return Err(invalid("local asset request ledger limit 1024 reached"));
        }
        let revision = self
            .revision
            .checked_add(1)
            .ok_or_else(|| invalid("asset revision exhausted"))?;
        self.publish_prepared(prepared.clone(), request_id, revision)
    }
    fn publish_prepared(
        &mut self,
        prepared: PreparedAsset,
        request_id: String,
        revision: u64,
    ) -> Result<Receipt> {
        let after = prepared.snapshot;
        let preparation = prepared.preparation;
        let commands = prepared.commands;
        let recipes = prepared.recipes;
        let receipt = Receipt {
            asset_id: self.id.clone(),
            request_id,
            revision,
            backend: prepared.backend,
            replayed: false,
            parts: prepared.receipts,
        };
        self.history.truncate(self.cursor);
        self.history.push(self.records.len());
        if self.history.len() > MAX_HISTORY {
            self.history.remove(0);
        }
        self.cursor = self.history.len();
        self.records.push(Record {
            recipes,
            before: self.current.clone(),
            after,
            commands,
            receipt: receipt.clone(),
        });
        self.current = self
            .records
            .last()
            .expect("just pushed record")
            .after
            .clone();
        self.revision = revision;
        self.hierarchy = OnceLock::new();
        if let Some(preparation) = preparation {
            let _ = self.hierarchy.set(preparation);
        }
        Ok(receipt)
    }
    pub fn undo(&mut self, expected_revision: u64) -> Result<()> {
        self.guard(expected_revision)?;
        if !self.can_undo() {
            return Err(DocumentError::NoHistory.into());
        }
        let revision = self
            .revision
            .checked_add(1)
            .ok_or_else(|| invalid("asset revision exhausted"))?;
        self.cursor -= 1;
        self.current = self.records[self.history[self.cursor]].before.clone();
        self.hierarchy = OnceLock::new();
        self.revision = revision;
        Ok(())
    }
    pub fn redo(&mut self, expected_revision: u64) -> Result<()> {
        self.guard(expected_revision)?;
        if !self.can_redo() {
            return Err(DocumentError::NoHistory.into());
        }
        let revision = self
            .revision
            .checked_add(1)
            .ok_or_else(|| invalid("asset revision exhausted"))?;
        self.current = self.records[self.history[self.cursor]].after.clone();
        self.hierarchy = OnceLock::new();
        self.cursor += 1;
        self.revision = revision;
        Ok(())
    }
}
#[derive(Clone)]
struct Executed {
    snapshot: Snapshot,
    receipts: BTreeMap<String, crate::CommitReceipt>,
    hierarchy: mesh_model::subassemblies::Output,
    preparation: Option<Arc<subassemblies::Preparation>>,
}
fn execute(
    before: &Snapshot,
    transaction_revision: u64,
    commands: &[Command],
    executor: &mut impl Executor,
    expected: Option<&Snapshot>,
) -> Result<Executed> {
    execute_prepared(
        before,
        transaction_revision,
        commands,
        executor,
        expected,
        None,
    )
}
fn execute_prepared(
    before: &Snapshot,
    transaction_revision: u64,
    commands: &[Command],
    executor: &mut impl Executor,
    expected: Option<&Snapshot>,
    prepared: Option<&subassemblies::Preparation>,
) -> Result<Executed> {
    let _timing = mesh_model::stage_timing::Stage::new("asset_execute");
    if commands.is_empty() || commands.len() > MAX_COMMANDS {
        return Err(invalid("local asset batch requires 1..128 commands"));
    }
    if !crate::valid_name(executor.backend_name()) {
        return Err(invalid("executor must identify actual backend"));
    }
    // These commands cannot change any part, binding, generated prototype,
    // surface socket, group definition or group pattern dependency. Preserve
    // those exact evaluated values and regenerate only the root placements.
    if commands
        .iter()
        .all(|c| matches!(c, Command::SetGroupInstances { .. }))
    {
        if let Some(prepared) = prepared {
            let mut candidate = before.clone();
            subassemblies::prepare(&mut candidate, commands)?;
            let preparation = Arc::new(subassemblies::replace_group_instances(
                &candidate, prepared,
            )?);
            return Ok(Executed {
                snapshot: candidate,
                receipts: BTreeMap::new(),
                hierarchy: preparation.output().clone(),
                preparation: Some(preparation),
            });
        }
    }
    if let Some(prepared) = prepared {
        if let Some((mut candidate, reuse)) = parametric::prepare_parameters(before, commands)? {
            let preparation = match reuse {
                parametric::ParameterReuse::GroupPatterns { dirty } => Arc::new(
                    subassemblies::replace_group_patterns(&candidate, prepared, &dirty)?,
                ),
                parametric::ParameterReuse::Bindings => {
                    // Retained expanded prototypes already contain the unchanged
                    // generated members. Apply the original binding semantics and
                    // synchronize authored members without expanding patterns twice.
                    parametric::place(&mut candidate)?;
                    patterns::retain_authored(&mut candidate);
                    subassemblies::replace_bindings(&candidate, prepared)?
                }
                parametric::ParameterReuse::PrototypePatterns { dirty } => {
                    // Preserve ordinary preparation's early non-path count
                    // checks, then regenerate only the changed pattern members.
                    patterns::prepare(&mut candidate, commands)?;
                    patterns::replace_patterns(&mut candidate, before, &dirty)?;
                    // Bindings retain their ordinary post-expansion semantics.
                    parametric::place(&mut candidate)?;
                    patterns::retain_authored(&mut candidate);
                    subassemblies::replace_bindings(&candidate, prepared)?
                }
            };
            return Ok(Executed {
                snapshot: candidate,
                receipts: BTreeMap::new(),
                hierarchy: preparation.output().clone(),
                preparation: Some(preparation),
            });
        }
    }
    let live_parameter_edit = expected.is_none()
        && prepared.is_some()
        && commands
            .iter()
            .all(|command| matches!(command, Command::SetAssetParameters { .. }));
    let (candidate, commands) = {
        let _timing = mesh_model::stage_timing::Stage::new("asset_parameter_prepare");
        parametric::prepare(before, commands)?
    };
    // Reuse successful contact checks across regeneration and hierarchy validation
    // within this candidate. Expanded placement-only batches have no source edit.
    let reuse = live_parameter_edit
        && commands
            .iter()
            .any(|command| matches!(command, Command::EditPart { .. }));
    let execute = || {
        execute_expanded(
            candidate,
            transaction_revision,
            &commands,
            executor,
            expected,
        )
    };
    if reuse {
        mesh_model::spatial::with_intersection_audit_reuse(execute)
    } else {
        execute()
    }
}
fn execute_expanded(
    mut candidate: Snapshot,
    transaction_revision: u64,
    commands: &[Command],
    executor: &mut impl Executor,
    expected: Option<&Snapshot>,
) -> Result<Executed> {
    let mut receipts = BTreeMap::new();
    let mut touched = std::collections::BTreeSet::new();
    for command in commands {
        let part = match command {
            Command::DefinePart { name, .. } => Some(name),
            Command::EditPart { part, .. } | Command::RemovePart { part } => Some(part),
            Command::SetInstances { .. }
            | Command::SetParametric { .. }
            | Command::SetSurfaceSockets { .. }
            | Command::SetGroups { .. }
            | Command::SetGroupInstances { .. }
            | Command::SetGroupPatterns { .. }
            | Command::SetPatterns { .. }
            | Command::SetAssetParameters { .. } => None,
        };
        if let Some(part) = part {
            if !touched.insert(part) {
                return Err(invalid(
                    "each local part accepts at most one defining, editing or removing command per asset batch; combine edits in EditPart.commands",
                ));
            }
        }
    }
    let part_timing = mesh_model::stage_timing::Stage::new("asset_part_rebuild");
    for (index, command) in commands.iter().enumerate() {
        let inner_id = format!("local_part:{transaction_revision}:{index}");
        match command {
            Command::DefinePart {
                name: part,
                program,
                sockets,
            } => {
                name(part)?;
                if candidate.parts.contains_key(part) {
                    return Err(part_invalid(part, "duplicate local part"));
                }
                if candidate.parts.len() >= 128 {
                    return Err(invalid("local asset part budget 128 exceeded"));
                }
                check_sockets(sockets)?;
                let mut document = scoped(part, Document::new(mesh_model::PolyMesh::default()))?;
                if let Some(p) = expected.and_then(|s| s.parts.get(part)) {
                    document.state.document_id = p.document.id().into();
                }
                let receipt = scoped(
                    part,
                    document.apply_commands(
                        inner_id,
                        vec![crate::Command::DefineProgram {
                            program: program.clone(),
                        }],
                        executor,
                    ),
                )?;
                receipts.insert(part.clone(), receipt);
                candidate.parts.insert(
                    part.clone(),
                    Part {
                        document: Arc::new(document),
                        sockets: sockets.clone(),
                    },
                );
            }
            Command::EditPart { part, commands } => {
                let p = candidate
                    .parts
                    .get_mut(part)
                    .ok_or_else(|| part_invalid(part, "unknown local part"))?;
                let mut document = fork(&p.document);
                let receipt = scoped(
                    part,
                    document.apply_commands(inner_id, commands.clone(), executor),
                )?;
                p.document = Arc::new(document);
                receipts.insert(part.clone(), receipt);
            }
            Command::RemovePart { part } => {
                if candidate.parts.remove(part).is_none() {
                    return Err(part_invalid(part, "unknown local part"));
                }
            }
            Command::SetInstances { instances } => {
                candidate.instances = instances.clone();
            }
            Command::SetParametric { .. }
            | Command::SetAssetParameters { .. }
            | Command::SetSurfaceSockets { .. }
            | Command::SetGroups { .. }
            | Command::SetGroupInstances { .. }
            | Command::SetGroupPatterns { .. }
            | Command::SetPatterns { .. } => {}
        }
    }
    drop(part_timing);
    {
        let _timing = mesh_model::stage_timing::Stage::new("asset_prototype_placements");
        surface_attachments::place(&mut candidate)?;
        patterns::place(&mut candidate)?;
        parametric::place(&mut candidate)?;
    }
    patterns::retain_authored(&mut candidate);
    let (hierarchy, preparation) = subassemblies::prepare_hierarchy(&candidate)?;
    Ok(Executed {
        snapshot: candidate,
        receipts,
        hierarchy,
        preparation,
    })
}
fn check_sockets(sockets: &BTreeMap<String, model::Frame>) -> Result<()> {
    if sockets.len() > 128 {
        return Err(invalid("socket budget 128 per local part exceeded"));
    }
    for (socket, frame) in sockets {
        name(socket)?;
        frame.validate().map_err(DocumentError::Model)?;
    }
    Ok(())
}
// Grouped resolution retains its immutable validation proof without cloning the
// meshes; plain and empty staging keep their original owned output.
enum PrototypeOutput {
    Resolved(model::Output),
    Prepared(model::PreparedOutput),
}
impl PrototypeOutput {
    fn output(&self) -> &model::Output {
        match self {
            Self::Resolved(output) => output,
            Self::Prepared(prepared) => prepared.output(),
        }
    }
}
fn resolve_prototypes(snapshot: &Snapshot, require_instances: bool) -> Result<PrototypeOutput> {
    if snapshot.parts.len() > 128 || snapshot.instances.len() > 1024 {
        return Err(invalid("local asset part/instance budget exceeded"));
    }
    if require_instances && (snapshot.parts.is_empty() || snapshot.instances.is_empty()) {
        return Err(invalid(
            "assembly requires nonempty local parts and instances",
        ));
    }
    let mut output = model::Output {
        parts: BTreeMap::new(),
        instances: vec![],
    };
    for (part, p) in &snapshot.parts {
        name(part)?;
        check_sockets(&p.sockets)?;
        scoped(
            part,
            mesh_model::validate(p.document.mesh()).map_err(DocumentError::Model),
        )?;
        if p.document.mesh().faces.is_empty() {
            return Err(part_invalid(part, "local part requires a nonempty surface"));
        }
        output.parts.insert(
            part.clone(),
            model::ResolvedPart {
                mesh: p.document.mesh().clone(),
                pivot: [0.; 3],
                sockets: p.sockets.clone(),
            },
        );
    }
    if !snapshot.instances.is_empty() || require_instances {
        if !snapshot.groups.is_empty()
            || !snapshot.group_instances.is_empty()
            || !snapshot.group_patterns.is_empty()
        {
            return model::PreparedOutput::resolve_parts(output.parts, &snapshot.instances)
                .map(PrototypeOutput::Prepared)
                .map_err(|e| DocumentError::Model(e).into());
        }
        return model::resolve_parts(output.parts, &snapshot.instances)
            .map(PrototypeOutput::Resolved)
            .map_err(|e| DocumentError::Model(e).into());
    }
    Ok(PrototypeOutput::Resolved(output))
}

mod parametric;
pub use parametric::{
    Binding, ChangeSet, Expression, ParametricDefinition, Preview, PreviewDiagnostic, SocketChange,
};
mod native;

mod patterns;
pub use patterns::{Pattern, PatternKind, PatternMember, PatternRotation};

mod clothoid_patterns;
mod path_patterns;
pub use path_patterns::{
    PathDistribution, PathOrientation, PathPatternInspection, PathPatternStation, PatternResource,
    PatternResourceKind,
};

mod surface_attachments;
pub use surface_attachments::{
    SurfacePatternInspection, SurfacePatternSample, SurfaceSocket, SurfaceSocketInspection,
    SurfaceSocketsInspection, SurfaceTarget,
};

mod closed_patterns;
pub use closed_patterns::{
    ClosedPathDistribution, ClosedPathPatternInspection, ClosedPathSeam, ClosedPathSeamReport,
    ClosingGapPolicy,
};

mod subassemblies;
pub use subassemblies::{
    Group, GroupInstance, GroupMember, GroupPattern, GroupPatternKind, GroupPlacement,
    PartSourceIdentity, SubassembliesInspection,
};
