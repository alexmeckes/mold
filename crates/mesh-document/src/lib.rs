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
    sync::atomic::{AtomicU64, Ordering},
};
pub mod assembly;
mod binary;
pub mod components;
pub mod game_assets;
pub mod guards;
pub mod local_parts;
pub mod mesh_edit;
mod native;
mod parting_cut_ancestry;
mod plane_trim_ancestry;
pub mod precise;
pub mod precise_features;
pub mod program;
pub mod program_anatomy;
pub mod program_attached_chain_loft;
pub mod program_attached_curve;
pub mod program_attached_loft;
pub mod program_boundary;
pub mod program_boundary_row_control;
pub mod program_building;
pub mod program_cap_boundary_region;
pub mod program_character;
pub mod program_connected_bevel;
pub mod program_constrained_form;
pub mod program_controlled_bevel;
pub mod program_curved_modeling;
pub mod program_detail;
pub mod program_dimensional_junction;
pub mod program_directional_shell;
pub mod program_edge_path_sweep;
pub mod program_facial;
pub mod program_features;
pub mod program_form_control;
pub mod program_game;
pub mod program_mesh_edit;
pub mod program_mirror_weld;
pub mod program_organic;
pub mod program_parting_cut;
pub mod program_paths;
pub mod program_perforated_region_extrude;
pub mod program_perforated_surface_inset;
pub mod program_planar_offset;
pub mod program_plane_trim;
pub mod program_plants;
pub mod program_pockets;
pub mod program_profile_junction;
pub mod program_profile_solid;
pub mod program_quad_bevel_route;
pub mod program_quad_connections;
pub mod program_quad_detail_graph;
pub mod program_quad_profile_graph;
pub mod program_quad_profile_network;
pub mod program_quad_profile_network_blended;
pub mod program_quad_profile_network_curved;
pub mod program_quad_profile_network_extended;
pub mod program_quad_profile_network_refined;
pub mod program_resources;
pub mod program_sampled_surface;
pub mod program_section_extrude;
pub mod program_shell_holed_sheet;
pub mod program_shoulders;
pub mod program_site_modeling;
pub mod program_stitch_boundary_loops;
pub mod program_subdivision;
pub mod program_support_rows;
pub mod program_surface_control;
pub mod program_surface_profile_network;
pub mod program_surface_profile_paths;
pub mod program_surface_profile_paths_finished;
pub mod program_surface_resources;
pub mod program_surface_topology;
pub mod program_variable_shell;
pub mod program_vegetation;
pub mod scene_graph;
pub mod schema;
mod selection_ops;
pub mod targets;
mod types;
pub use binary::BinaryCheckpointReport;
pub use game_assets::{DocumentCollider, DocumentLod, GameAssetState};
use native::capabilities;
pub use native::{
    CurrentCheckpointReport, DIMENSION_TARGET_KINDS, MAX_DIMENSION_TARGET_BYTES,
    MAX_DIMENSION_TARGET_DEPTH, MAX_DIMENSION_TARGET_NODES,
};
pub use scene_graph::{MateConstraint, SceneGraph, SceneNode};
const SCHEMA: u32 = 1;
const OPERATION_VERSION: u32 = 1;
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
static NEXT_DOCUMENT: AtomicU64 = AtomicU64::new(1);
pub use selection_ops::SelectionOperation;
pub use types::{
    ChainDeformationSelection, Command, CommitReceipt, Content, DimensionTarget, DocumentError,
    EntityKind, EntityRef, ExecutionFailure, Executor, Provenance, Result, RevisionRef, Selection,
};
pub(crate) use types::{Checkpoint, Entry, FileEnvelope, Fnv1a64, HistoryEntry, Request, checksum};
#[derive(Default)]
struct DocumentQueryCache {
    spatial: std::sync::OnceLock<Box<mesh_model::spatial::SpatialIndex>>,
    mesh_intersection_audited: std::sync::atomic::AtomicBool,
}
impl DocumentQueryCache {
    fn new_audited(audited: bool) -> Self {
        Self {
            spatial: std::sync::OnceLock::new(),
            mesh_intersection_audited: std::sync::atomic::AtomicBool::new(audited),
        }
    }
    fn get_spatial(&self) -> Option<&mesh_model::spatial::SpatialIndex> {
        self.spatial.get().map(|index| &**index)
    }
    fn get_or_init_spatial(
        &self,
        f: impl FnOnce() -> Box<mesh_model::spatial::SpatialIndex>,
    ) -> &mesh_model::spatial::SpatialIndex {
        self.spatial.get_or_init(f)
    }
    fn is_audited(&self) -> bool {
        self.mesh_intersection_audited.load(Ordering::Acquire)
    }
    fn set_audited(&self, audited: bool) {
        self.mesh_intersection_audited
            .store(audited, Ordering::Release);
    }
    fn reset(&mut self, audited: bool) {
        self.spatial.take();
        *self.mesh_intersection_audited.get_mut() = audited;
    }
}

pub struct Document {
    identity: u64,
    state: Checkpoint,
    // Derived from published geometry only. Clones of persisted state and
    // private local-part forks never carry this potentially large index.
    query_index: DocumentQueryCache,
}
/// Unforgeable private candidate, tied to one live document identity and revision.
/// Moving or cloning a mesh out of preview does not authorize publication.
pub struct PreparedTransaction {
    goals: Option<guards::GuardReport>,
    owner: u64,
    base_revision: u64,
    request_id: String,
    commands: Vec<Command>,
    candidate: Content,
    backend: String,
    provenance: Vec<Provenance>,
    replay: Option<CommitReceipt>,
    mesh_intersection_audited: bool,
}
impl PreparedTransaction {
    pub fn replayed(&self) -> bool {
        self.replay.is_some()
    }
    pub fn goals(&self) -> Option<&guards::GuardReport> {
        self.goals.as_ref()
    }
    pub fn preview(&self) -> &Content {
        &self.candidate
    }
    pub fn base_revision(&self) -> u64 {
        self.base_revision
    }
    pub fn provenance(&self) -> &[Provenance] {
        &self.provenance
    }
    pub fn game_assets(&self) -> &GameAssetState {
        &self.candidate.game_assets
    }
    /// Attach an updated transactional [`GameAssetState`] to this staged candidate without
    /// mutating the published document. Updates the staged command list so replay stays faithful.
    pub fn set_game_assets(&mut self, state: GameAssetState) {
        self.candidate.game_assets = state.clone();
        if let Some(Command::SetGameAssets { state: existing }) = self.commands.last_mut() {
            **existing = state;
        } else {
            self.commands.push(Command::SetGameAssets {
                state: Box::new(state),
            });
        }
    }
    pub fn scene_graph(&self) -> &SceneGraph {
        &self.candidate.scene_graph
    }
    /// Attach an updated transactional [`SceneGraph`] to this staged candidate without
    /// mutating the published document.
    pub fn set_scene_graph(&mut self, graph: SceneGraph) {
        self.candidate.scene_graph = graph.clone();
        if let Some(Command::SetSceneGraph { graph: existing }) = self.commands.last_mut() {
            **existing = graph;
        } else {
            self.commands.push(Command::SetSceneGraph {
                graph: Box::new(graph),
            });
        }
    }
}
#[cfg(not(target_arch = "wasm32"))]
fn new_document_id() -> Result<String> {
    let mut entropy = [0u8; 16];
    getrandom::fill(&mut entropy).map_err(|e| {
        DocumentError::Invalid(format!("OS document identity entropy unavailable: {e}"))
    })?;
    Ok(entropy.iter().map(|v| format!("{v:02x}")).collect())
}

#[cfg(target_arch = "wasm32")]
fn new_document_id() -> Result<String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    fn mix64(mut x: u64) -> u64 {
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        x ^ (x >> 31)
    }
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let hi = mix64(seq.wrapping_add(0x9e37_79b9_7f4a_7c15));
    let lo = mix64(hi.wrapping_add(0x9e37_79b9_7f4a_7c15));
    Ok(format!("{hi:016x}{lo:016x}"))
}
fn model<T>(r: std::result::Result<T, mesh_model::ModelError>) -> Result<T> {
    r.map_err(DocumentError::Model)
}
fn valid_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control)
}
#[cfg(test)]
fn refs(mesh: &PolyMesh) -> BTreeSet<EntityRef> {
    mesh.vertices
        .keys()
        .copied()
        .map(EntityRef::Vertex)
        .chain(mesh.edges.keys().copied().map(EntityRef::Edge))
        .chain(mesh.faces.keys().copied().map(EntityRef::Face))
        .collect()
}
fn diff_sorted_keys<K: Copy + Ord>(
    old: impl Iterator<Item = K>,
    new: impl Iterator<Item = K>,
    wrap: fn(K) -> EntityRef,
    created: &mut Vec<EntityRef>,
    removed: &mut Vec<EntityRef>,
) {
    let mut old = old.peekable();
    let mut new = new.peekable();
    loop {
        match (old.peek().copied(), new.peek().copied()) {
            (Some(o), Some(n)) => match o.cmp(&n) {
                std::cmp::Ordering::Less => {
                    removed.push(wrap(o));
                    old.next();
                }
                std::cmp::Ordering::Greater => {
                    created.push(wrap(n));
                    new.next();
                }
                std::cmp::Ordering::Equal => {
                    old.next();
                    new.next();
                }
            },
            (Some(o), None) => {
                removed.push(wrap(o));
                old.next();
            }
            (None, Some(n)) => {
                created.push(wrap(n));
                new.next();
            }
            (None, None) => break,
        }
    }
}
fn diff_mesh_entities(old: &PolyMesh, new: &PolyMesh) -> (Vec<EntityRef>, Vec<EntityRef>) {
    let mut created = Vec::new();
    let mut removed = Vec::new();
    diff_sorted_keys(
        old.vertices.keys().copied(),
        new.vertices.keys().copied(),
        EntityRef::Vertex,
        &mut created,
        &mut removed,
    );
    diff_sorted_keys(
        old.edges.keys().copied(),
        new.edges.keys().copied(),
        EntityRef::Edge,
        &mut created,
        &mut removed,
    );
    diff_sorted_keys(
        old.faces.keys().copied(),
        new.faces.keys().copied(),
        EntityRef::Face,
        &mut created,
        &mut removed,
    );
    (created, removed)
}
fn mesh_has_entity(mesh: &PolyMesh, entity: EntityRef) -> bool {
    match entity {
        EntityRef::Vertex(id) => mesh.vertices.contains_key(&id),
        EntityRef::Edge(id) => mesh.edges.contains_key(&id),
        EntityRef::Face(id) => mesh.faces.contains_key(&id),
    }
}
fn check_selection(mesh: &PolyMesh, s: &Selection) -> Result<()> {
    // Program outputs normally arrive in ascending order. Unordered selections
    // are also valid; check their uniqueness without changing the authored order.
    let unique = s.entities.is_sorted_by(|a, b| a < b)
        || s.entities.iter().collect::<BTreeSet<_>>().len() == s.entities.len();
    if !unique
        || !s
            .entities
            .iter()
            .all(|&entity| mesh_has_entity(mesh, entity))
    {
        return Err(DocumentError::Invalid(
            "selection contains duplicate, missing, or wrong-kind IDs".into(),
        ));
    }
    Ok(())
}
#[derive(Clone, Copy)]
struct ContentCheck {
    program_definition: bool,
    program_base: bool,
    mesh: bool,
    selections_and_outputs: bool,
}

#[derive(Clone, Copy)]
struct CandidateValidation {
    mesh_validated: bool,
    mesh_intersection_audited: bool,
    selections_outputs_validated: bool,
}

fn content_eq_ignoring_high_poly(a: &Content, b: &Content) -> bool {
    a.components == b.components
        && a.program == b.program
        && a.mesh == b.mesh
        && a.selections == b.selections
        && a.outputs == b.outputs
        && a.game_assets.materials == b.game_assets.materials
        && a.game_assets.material_names == b.game_assets.material_names
        && a.game_assets.lods == b.game_assets.lods
        && a.game_assets.colliders == b.game_assets.colliders
        && a.game_assets.embedded_textures == b.game_assets.embedded_textures
        && a.game_assets.character_skin == b.game_assets.character_skin
        && a.game_assets.character_ragdoll == b.game_assets.character_ragdoll
        && a.game_assets.character_sockets == b.game_assets.character_sockets
        && a.scene_graph == b.scene_graph
}

fn check_content_with(c: &Content, check: ContentCheck) -> Result<()> {
    if let Some(p) = &c.program {
        if check.program_definition {
            p.definition.validate()?;
        }
        if check.program_base {
            model(mesh_model::validate(&p.base))?;
        }
        if p.base.next_id > c.mesh.next_id {
            return Err(DocumentError::Invalid(
                "program base allocator exceeds evaluated content".into(),
            ));
        }
    }
    if check.mesh {
        model(mesh_model::validate(&c.mesh))?;
    }
    if check.selections_and_outputs {
        for (name, s) in c.selections.iter().chain(c.outputs.iter()) {
            if !valid_name(name) {
                return Err(DocumentError::Invalid(
                    "invalid selection/output name".into(),
                ));
            }
            check_selection(&c.mesh, s)?;
        }
    }
    if !c.scene_graph.is_empty() {
        c.scene_graph.validate_with(check.mesh)?;
    }
    components::check(c)?;
    Ok(())
}
fn prune(c: &mut Content) {
    for s in c.selections.values_mut().chain(c.outputs.values_mut()) {
        s.entities.retain(|&r| mesh_has_entity(&c.mesh, r));
    }
}
impl Document {
    pub fn new(mesh: PolyMesh) -> Result<Self> {
        model(mesh_model::validate(&mesh))?;
        let next_id = mesh.next_id;
        Ok(Self {
            identity: NEXT_DOCUMENT.fetch_add(1, Ordering::Relaxed),
            query_index: DocumentQueryCache::new_audited(true),
            state: Checkpoint {
                document_id: new_document_id()?,
                schema: SCHEMA,
                capabilities: capabilities(),
                revision: 0,
                next_id,
                content: Content {
                    components: BTreeMap::new(),
                    program: None,
                    mesh,
                    selections: BTreeMap::new(),
                    outputs: BTreeMap::new(),
                    game_assets: GameAssetState::default(),
                    scene_graph: SceneGraph::default(),
                },
                history: vec![],
                cursor: 0,
                requests: BTreeMap::new(),
                retired_requests: BTreeSet::new(),
                history_base_revision: None,
                dimension_target: None,
            },
        })
    }
    pub fn capabilities(&self) -> Vec<String> {
        self.state.capabilities.clone()
    }
    pub fn revision(&self) -> u64 {
        self.state.revision
    }
    /// Revision at which the currently active `Content` snapshot was originally committed.
    /// Matches `revision()` on forward commits and points to the restored revision after `undo`/`redo`.
    pub fn content_revision(&self) -> u64 {
        if self.state.cursor > 0 {
            self.state.history[self.state.cursor - 1].receipt.revision
        } else if !self.state.history.is_empty() {
            self.state.history_base_revision.unwrap_or(0)
        } else {
            self.state.revision
        }
    }
    pub fn game_assets(&self) -> &GameAssetState {
        &self.state.content.game_assets
    }
    /// Update the high-poly baking reference mesh on this document without consuming a history slot.
    /// Preserved across `undo`/`redo` (for high-to-low baking workflows) and serialized in checkpoints.
    pub fn set_high_poly_source(&mut self, mesh: Option<PolyMesh>) {
        self.state.content.game_assets.high_poly_source = mesh;
    }
    pub fn prepare_game_assets(
        &mut self,
        request_id: impl Into<String>,
        state: GameAssetState,
        executor: &mut impl Executor,
    ) -> Result<PreparedTransaction> {
        self.prepare_commands(
            request_id,
            vec![Command::SetGameAssets {
                state: Box::new(state),
            }],
            executor,
        )
    }
    pub fn apply_game_assets(
        &mut self,
        request_id: impl Into<String>,
        state: GameAssetState,
        executor: &mut impl Executor,
    ) -> Result<CommitReceipt> {
        let prepared = self.prepare_game_assets(request_id, state, executor)?;
        self.commit(prepared)
    }
    pub fn scene_graph(&self) -> &SceneGraph {
        &self.state.content.scene_graph
    }
    pub fn prepare_scene_graph(
        &mut self,
        request_id: impl Into<String>,
        graph: SceneGraph,
        executor: &mut impl Executor,
    ) -> Result<PreparedTransaction> {
        self.prepare_commands(
            request_id,
            vec![Command::SetSceneGraph {
                graph: Box::new(graph),
            }],
            executor,
        )
    }
    pub fn apply_scene_graph(
        &mut self,
        request_id: impl Into<String>,
        graph: SceneGraph,
        executor: &mut impl Executor,
    ) -> Result<CommitReceipt> {
        let prepared = self.prepare_scene_graph(request_id, graph, executor)?;
        self.commit(prepared)
    }
    /// Transactionally inserts or replaces a named [`SceneNode`] inside the document's scene graph.
    pub fn upsert_scene_node(
        &mut self,
        request_id: impl Into<String>,
        node: SceneNode,
        executor: &mut impl Executor,
    ) -> Result<CommitReceipt> {
        let mut graph = self.state.content.scene_graph.clone();
        graph.nodes.insert(node.name.clone(), node);
        self.apply_scene_graph(request_id, graph, executor)
    }
    /// Transactionally removes a named [`SceneNode`] (rejecting unknown names or parents with children).
    pub fn remove_scene_node(
        &mut self,
        request_id: impl Into<String>,
        name: &str,
        executor: &mut impl Executor,
    ) -> Result<CommitReceipt> {
        let mut graph = self.state.content.scene_graph.clone();
        if !graph.nodes.contains_key(name) {
            return Err(DocumentError::Invalid(format!(
                "unknown scene node '{name}'"
            )));
        }
        if graph
            .nodes
            .values()
            .any(|n| n.parent.as_deref() == Some(name))
        {
            return Err(DocumentError::Invalid(format!(
                "cannot remove scene node '{name}' while child nodes reference it"
            )));
        }
        graph.nodes.remove(name);
        self.apply_scene_graph(request_id, graph, executor)
    }
    /// Transactionally updates one scene node's local rigid transform.
    pub fn set_scene_node_transform(
        &mut self,
        request_id: impl Into<String>,
        name: &str,
        local_transform: mesh_model::assembly::Frame,
        executor: &mut impl Executor,
    ) -> Result<CommitReceipt> {
        let mut graph = self.state.content.scene_graph.clone();
        let node = graph
            .nodes
            .get_mut(name)
            .ok_or_else(|| DocumentError::Invalid(format!("unknown scene node '{name}'")))?;
        node.local_transform = local_transform;
        self.apply_scene_graph(request_id, graph, executor)
    }
    /// Solves a geometric [`MateConstraint`] for `node_name`, updates its `local_transform` and
    /// `mate`, and commits the updated scene graph atomically.
    pub fn apply_mate_constraint(
        &mut self,
        request_id: impl Into<String>,
        node_name: &str,
        mate: MateConstraint,
        executor: &mut impl Executor,
    ) -> Result<CommitReceipt> {
        let mut graph = self.state.content.scene_graph.clone();
        let solved_local = graph.solve_mate_constraint(node_name, &mate)?;
        let node = graph
            .nodes
            .get_mut(node_name)
            .ok_or_else(|| DocumentError::Invalid(format!("unknown scene node '{node_name}'")))?;
        node.local_transform = solved_local;
        node.mate = Some(mate);
        self.apply_scene_graph(request_id, graph, executor)
    }
    /// Resolves world-space transforms for every node in the published [`SceneGraph`].
    pub fn resolve_world_transforms(
        &self,
    ) -> Result<BTreeMap<String, mesh_model::assembly::Frame>> {
        self.state.content.scene_graph.resolve_world_transforms()
    }
    /// Appends a parametric step directly to an active [`program::Program`] without baking it,
    /// regenerating and committing the updated document atomically.
    pub fn append_program_step_live(
        &mut self,
        request_id: impl Into<String>,
        step: program::Step,
        executor: &mut impl Executor,
    ) -> Result<CommitReceipt> {
        let mut definition = self
            .state
            .content
            .program
            .as_ref()
            .ok_or_else(|| program::failure(None, "no active program"))?
            .definition
            .clone();
        definition.append_step_live(step)?;
        let prepared = self.prepare_commands(
            request_id,
            vec![Command::ReplaceProgram {
                program: definition,
            }],
            executor,
        )?;
        self.commit(prepared)
    }
    /// Read-only delivery metadata. A stamp older than revision() is stale data.
    pub fn dimension_target(&self) -> Option<&DimensionTarget> {
        self.state.dimension_target.as_ref()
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
    /// Spatial queries share the index of this live document's published mesh.
    pub fn spatial_index(
        &self,
    ) -> std::result::Result<&mesh_model::spatial::SpatialIndex, mesh_model::ModelError> {
        if let Some(index) = self.query_index.get_spatial() {
            return Ok(index);
        }
        let index = mesh_model::spatial::SpatialIndex::new(self.mesh())?;
        Ok(self.query_index.get_or_init_spatial(|| Box::new(index)))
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
    fn remember_published_meshes(&self) {
        if self.query_index.is_audited() {
            mesh_model::spatial::remember_validated_mesh(&self.state.content.mesh);
        }
        if let Some(program) = &self.state.content.program {
            mesh_model::spatial::remember_validated_mesh(&program.base);
        }
        for node in self.state.content.scene_graph.nodes.values() {
            mesh_model::spatial::remember_validated_mesh(&node.mesh);
        }
    }
    fn with_published_mesh_reuse<T>(&self, f: impl FnOnce() -> T) -> T {
        mesh_model::spatial::with_intersection_audit_reuse(|| {
            self.remember_published_meshes();
            f()
        })
    }
    pub fn prepare_commands(
        &mut self,
        request_id: impl Into<String>,
        commands: Vec<Command>,
        executor: &mut impl Executor,
    ) -> Result<PreparedTransaction> {
        let request_id = request_id.into();
        mesh_model::spatial::with_intersection_audit_reuse(|| {
            self.prepare_commands_scoped(request_id, commands, executor)
        })
    }

    fn prepare_commands_scoped(
        &mut self,
        request_id: String,
        commands: Vec<Command>,
        executor: &mut impl Executor,
    ) -> Result<PreparedTransaction> {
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
                goals: receipt.goals.clone(),
                owner: self.identity,
                base_revision: self.state.revision,
                request_id,
                commands,
                candidate: self.state.content.clone(),
                backend,
                provenance: vec![],
                replay: Some(receipt),
                mesh_intersection_audited: self.query_index.is_audited(),
            });
        }
        let goals = commands
            .iter()
            .filter_map(|c| match c {
                Command::CheckGoals { goals } => Some(goals.as_slice()),
                _ => None,
            })
            .flatten()
            .cloned()
            .collect::<Vec<_>>();
        if goals.len() > 128 {
            return Err(DocumentError::Invalid(
                "at most 128 transaction goals".into(),
            ));
        }
        guards::validate(&goals)?;
        // Published document meshes are already validated by construction
        // (Document::new, from_json, from_binary, commit); pre-seeding avoids
        // cold re-validation of unchanged source meshes on every edit or query.
        self.remember_published_meshes();
        let mut candidate = self.state.content.clone();
        let mut provenance = vec![];
        let mut sampled_surface_work = 0usize;
        let mut checked_by_regenerate = false;
        let mut validation = CandidateValidation {
            mesh_validated: true,
            mesh_intersection_audited: self.query_index.is_audited(),
            selections_outputs_validated: true,
        };
        for (operation_index, command) in commands.iter().enumerate() {
            if matches!(command, Command::CheckGoals { .. }) {
                continue;
            }
            sampled_surface_work = sampled_surface_work
                .saturating_add(program_sampled_surface::command_work(command, &candidate)?);
            if sampled_surface_work > mesh_model::sampled_surface::MAX_EVALUATIONS {
                return Err(program::failure(
                    None,
                    "transaction sampled surfaces exceed 2000000 node evaluations",
                ));
            }
            self.execute_command(
                &mut candidate,
                command,
                operation_index,
                &backend,
                executor,
                &mut provenance,
                &mut validation,
            )?;
            checked_by_regenerate = matches!(
                command,
                Command::DefineProgram { .. }
                    | Command::SetParameters { .. }
                    | Command::ReplaceProgram { .. }
            );
        }
        if !checked_by_regenerate {
            check_content_with(
                &candidate,
                ContentCheck {
                    program_definition: true,
                    program_base: true,
                    mesh: !validation.mesh_validated,
                    selections_and_outputs: !validation.selections_outputs_validated,
                },
            )?;
        }
        let goals = if goals.is_empty() {
            None
        } else {
            let report = guards::evaluate(&self.state.content, &candidate, &goals)?;
            if !report.passed {
                return Err(DocumentError::Goals(Box::new(report)));
            }
            Some(report)
        };
        Ok(PreparedTransaction {
            goals,
            owner: self.identity,
            base_revision: self.state.revision,
            request_id,
            commands,
            candidate,
            backend,
            provenance,
            replay: None,
            mesh_intersection_audited: validation.mesh_intersection_audited,
        })
    }
    #[allow(clippy::too_many_arguments)]
    fn execute_command(
        &mut self,
        candidate: &mut Content,
        command: &Command,
        operation_index: usize,
        backend: &str,
        executor: &mut impl Executor,
        provenance: &mut Vec<Provenance>,
        validation: &mut CandidateValidation,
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
                    validation,
                    validation.mesh_intersection_audited,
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
                    validation,
                    true,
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
                    validation,
                    true,
                );
            }
            Command::BakeProgram {} => {
                if candidate.program.take().is_none() {
                    return Err(program::failure(None, "no active program"));
                }
                return Ok(());
            }
            Command::SetGameAssets { state } => {
                candidate.game_assets = (**state).clone();
                return Ok(());
            }
            Command::SetSceneGraph { graph } => {
                graph.validate()?;
                candidate.scene_graph = (**graph).clone();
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
        let target_command;
        let command = match command {
            Command::SelectTarget { name, target } => {
                target_command = Command::SetSelection {
                    name: name.clone(),
                    selection: target.resolve(candidate, "select_target")?,
                };
                &target_command
            }
            Command::ApplyToTarget {
                target,
                operation,
                output_prefix,
            } => {
                target_command = Command::Operation {
                    operation: resolve_target_operation(candidate, target, operation)?,
                    output_prefix: output_prefix.clone(),
                };
                &target_command
            }
            _ => command,
        };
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
            Command::DefineComponent { name, selection } => {
                if !valid_name(name)
                    || candidate.components.contains_key(name)
                    || candidate.selections.contains_key(name)
                    || candidate.outputs.contains_key(name)
                {
                    return Err(DocumentError::Invalid(
                        "invalid or already used component selection name".into(),
                    ));
                }
                selection.resolve(candidate, name)?;
                candidate.components.insert(name.clone(), selection.clone());
            }
            Command::RemoveComponent { name } => {
                if candidate.components.remove(name).is_none() {
                    return Err(DocumentError::Invalid("unknown component selection".into()));
                }
            }
            Command::Operation {
                operation,
                output_prefix,
            } => {
                if output_prefix.as_ref().is_some_and(|s| !valid_name(s)) {
                    return Err(DocumentError::Invalid("invalid output prefix".into()));
                }
                if candidate.mesh.next_id != self.state.next_id {
                    let increased = self.state.next_id > candidate.mesh.next_id;
                    candidate.mesh.next_id = self.state.next_id;
                    if increased && validation.mesh_intersection_audited {
                        mesh_model::spatial::remember_validated_mesh(&candidate.mesh);
                    }
                }
                let planned = if executor.accepts_reference_output() {
                    mesh_model::plan_and_evaluate(&candidate.mesh, operation)
                        .map(|(plan, output)| (plan, Some(output)))
                } else {
                    mesh_model::plan(&candidate.mesh, operation).map(|plan| (plan, None))
                };
                let (plan, reference_output) = match planned {
                    Ok(result) => result,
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
                let exec_result = if reference_output.is_some() {
                    executor.execute_planned(&plan, reference_output)
                } else {
                    executor.execute_detailed(&plan)
                };
                let output = match exec_result {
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
                let allows_self_intersections = matches!(
                    operation,
                    Operation::Game(mesh_model::game::GameOperation::LoadMesh {
                        allow_self_intersections: true,
                        ..
                    })
                );
                let geometry_unchanged = !allows_self_intersections
                    && validation.mesh_intersection_audited
                    && mesh_model::spatial::same_represented_geometry(&candidate.mesh, &output);
                let post_validate = if allows_self_intersections {
                    mesh_model::validate_topology(&output)
                } else if geometry_unchanged {
                    if mesh_model::spatial::contains_validated_mesh(&output) {
                        Ok(())
                    } else {
                        let r = mesh_model::validate_topology(&output);
                        if r.is_ok() {
                            mesh_model::spatial::remember_validated_mesh(&output);
                        }
                        r
                    }
                } else {
                    mesh_model::validate(&output)
                };
                post_validate.map_err(|source| DocumentError::Operation {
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
                let (created, removed) = diff_mesh_entities(&candidate.mesh, &output);
                let mut roles = BTreeMap::new();
                let had_named_entities =
                    !candidate.selections.is_empty() || !candidate.outputs.is_empty();
                let mut remapped_named_entities = false;
                if let Operation::PartingCut { faces, params } = operation {
                    parting_cut_ancestry::remap(candidate, &output, &plan, faces, params)?;
                    remapped_named_entities = had_named_entities;
                } else if let Operation::PlaneTrim { faces, params } = operation {
                    plane_trim_ancestry::remap(candidate, &output, &plan, faces, params)?;
                    remapped_named_entities = had_named_entities;
                } else if matches!(
                    operation,
                    Operation::BooleanSolid { .. }
                        | Operation::AttributedBooleanSolid { .. }
                        | Operation::MechanicalFeature { .. }
                        | Operation::FaceFeature { .. }
                        | Operation::PlaneCut { .. }
                        | Operation::InsetRegion { .. }
                ) {
                    remapped_named_entities = had_named_entities;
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
                validation.mesh_validated = true;
                validation.mesh_intersection_audited = !allows_self_intersections;
                if remapped_named_entities {
                    validation.selections_outputs_validated = false;
                }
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
                    if !valid_name(&name) {
                        validation.selections_outputs_validated = false;
                    }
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
                    if !valid_name(&name) {
                        validation.selections_outputs_validated = false;
                    }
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
                    created,
                    removed,
                    output_roles: roles,
                    face_ancestry: plan.provenance.clone(),
                });
            }
            Command::PreciseFeatureStack { .. }
            | Command::PreciseProfileSolid { .. }
            | Command::PreciseRevolve { .. }
            | Command::PreciseProfileSweep { .. }
            | Command::PreciseLoft { .. }
            | Command::PreciseOpenSweep { .. } => {
                return Err(DocumentError::Invalid(
                    "precise constructors and feature stacks require a precise document".into(),
                ));
            }
            Command::DefineProgram { .. }
            | Command::SetParameters { .. }
            | Command::ReplaceProgram { .. }
            | Command::BakeProgram {}
            | Command::SetGameAssets { .. }
            | Command::SetSceneGraph { .. }
            | Command::CheckGoals { .. } => unreachable!("handled before ordinary commands"),
            Command::ApplyToTarget { .. }
            | Command::SelectTarget { .. }
            | Command::ApplyToSelection { .. } => {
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
                let selection = Selection::faces(faces);
                check_selection(&candidate.mesh, &selection)?;
                candidate.selections.insert(name.clone(), selection);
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
    #[allow(clippy::too_many_arguments)]
    fn regenerate(
        &mut self,
        candidate: &mut Content,
        state: program::ProgramState,
        operation_index: usize,
        backend: &str,
        executor: &mut impl Executor,
        provenance: &mut Vec<Provenance>,
        validation: &mut CandidateValidation,
        base_intersection_audited: bool,
    ) -> Result<()> {
        state.definition.validate()?;
        let (created, removed) = diff_mesh_entities(&candidate.mesh, &state.base);
        let preserved_game_assets = candidate.game_assets.clone();
        let preserved_scene_graph = candidate.scene_graph.clone();
        *candidate = Content {
            components: BTreeMap::new(),
            program: None,
            mesh: state.base.clone(),
            selections: BTreeMap::new(),
            outputs: BTreeMap::new(),
            game_assets: preserved_game_assets,
            scene_graph: preserved_scene_graph,
        };
        let mut regen_validation = CandidateValidation {
            mesh_validated: true,
            mesh_intersection_audited: base_intersection_audited,
            selections_outputs_validated: true,
        };
        if candidate.mesh.next_id != self.state.next_id {
            let increased = self.state.next_id > candidate.mesh.next_id;
            candidate.mesh.next_id = self.state.next_id;
            if increased && regen_validation.mesh_intersection_audited {
                mesh_model::spatial::remember_validated_mesh(&candidate.mesh);
            } else if !increased {
                regen_validation.mesh_validated = false;
            }
        }
        // Reset retires the previous generated entities; immutable base identities survive.
        provenance.push(Provenance {
            program_step: Some("$base".into()),
            operation_index,
            operation_version: OPERATION_VERSION,
            backend: backend.to_owned(),
            created,
            removed,
            output_roles: BTreeMap::new(),
            face_ancestry: BTreeMap::new(),
        });
        let mut bodies = BTreeMap::new();
        for step in &state.definition.steps {
            if program_resources::is_definition(&step.action) {
                continue;
            }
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
                &mut regen_validation,
            )
            .map_err(|e| program::step_failure(&step.name, e))?;
            for p in &mut provenance[start..] {
                p.program_step = Some(step.name.clone());
            }
        }
        candidate.program = Some(state);
        check_content_with(
            candidate,
            ContentCheck {
                program_definition: false,
                program_base: true,
                mesh: !regen_validation.mesh_validated,
                selections_and_outputs: !regen_validation.selections_outputs_validated,
            },
        )?;
        let post_audited = regen_validation.mesh_intersection_audited
            || !regen_validation.mesh_validated
            || candidate.program.as_ref().is_some_and(|p| {
                mesh_model::spatial::same_represented_geometry(&p.base, &candidate.mesh)
            });
        *validation = CandidateValidation {
            mesh_validated: true,
            mesh_intersection_audited: post_audited,
            selections_outputs_validated: true,
        };
        Ok(())
    }
    pub fn commit(&mut self, prepared: PreparedTransaction) -> Result<CommitReceipt> {
        if prepared.owner != self.identity || prepared.base_revision != self.state.revision {
            return Err(DocumentError::Stale);
        }
        if let Some(mut receipt) = prepared.replay {
            receipt.replayed = true;
            return Ok(receipt);
        }
        if self.state.retired_requests.contains(&prepared.request_id) {
            return Err(DocumentError::RequestRetired);
        }
        if self.state.requests.contains_key(&prepared.request_id) {
            return Err(DocumentError::RequestConflict);
        }
        // Preparation checked this entire owned candidate. The token only exposes
        // shared borrows and is consumed here after verifying its owner and revision.
        let revision = self
            .state
            .revision
            .checked_add(1)
            .ok_or_else(|| DocumentError::Invalid("revision exhausted".into()))?;
        let receipt = CommitReceipt {
            goals: prepared.goals,
            request_id: prepared.request_id.clone(),
            revision,
            backend: prepared.backend,
            replayed: false,
            outputs: prepared.candidate.outputs.clone(),
            provenance: prepared.provenance,
        };
        let after = prepared.candidate.clone();
        let before = std::mem::replace(&mut self.state.content, prepared.candidate);
        let entry = Entry {
            before,
            after,
            commands: prepared.commands.clone(),
            receipt: receipt.clone(),
            operation_version: OPERATION_VERSION,
        };
        self.state.history.truncate(self.state.cursor);
        self.state
            .history
            .push(HistoryEntry(std::sync::Arc::new(entry)));
        self.state.cursor += 1;
        self.query_index.reset(prepared.mesh_intersection_audited);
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
        let preserved_high_poly = self.state.content.game_assets.high_poly_source.clone();
        self.state.cursor -= 1;
        self.query_index.reset(false);
        self.state.content = self.state.history[self.state.cursor].before.clone();
        if self.state.content.game_assets.high_poly_source.is_none() {
            self.state.content.game_assets.high_poly_source = preserved_high_poly;
        }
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
        let preserved_high_poly = self.state.content.game_assets.high_poly_source.clone();
        self.query_index.reset(false);
        self.state.content = self.state.history[self.state.cursor].after.clone();
        if self.state.content.game_assets.high_poly_source.is_none() {
            self.state.content.game_assets.high_poly_source = preserved_high_poly;
        }
        self.state.cursor += 1;
        self.state.revision = revision;
        Ok(())
    }
    fn check(&self) -> Result<()> {
        self.check_inner(true)?;
        self.query_index.set_audited(true);
        Ok(())
    }
    pub(crate) fn check_with_validated_meshes(&self) -> Result<()> {
        self.check_inner(false)?;
        self.query_index.set_audited(true);
        Ok(())
    }
    fn check_inner(&self, validate_meshes: bool) -> Result<()> {
        let content_check = ContentCheck {
            program_definition: true,
            program_base: validate_meshes,
            mesh: validate_meshes,
            selections_and_outputs: true,
        };
        if let Some(target) = &self.state.dimension_target {
            native::validate_dimension_target(target, self.state.revision)?;
        }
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
        if self
            .state
            .history_base_revision
            .is_some_and(|r| r > self.state.revision)
            || (self.state.history_base_revision.is_none()
                && !self.state.retired_requests.is_empty())
            || self
                .state
                .retired_requests
                .iter()
                .any(|id| !valid_name(id) || self.state.requests.contains_key(id))
        {
            return Err(DocumentError::Invalid(
                "invalid current-state checkpoint request barriers/history base".into(),
            ));
        }
        check_content_with(&self.state.content, content_check)?;
        let mut previous: Option<&Content> = None;
        let mut previous_revision = 0;
        let mut cursor_matches_content = false;
        for (index, entry) in self.state.history.iter().enumerate() {
            if self
                .state
                .history_base_revision
                .is_some_and(|r| entry.receipt.revision <= r)
                || entry.receipt.revision <= previous_revision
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
            let before_matches_previous =
                previous.is_some_and(|p| content_eq_ignoring_high_poly(p, &entry.before));
            let before_matches_current = index == 0
                && self.state.cursor == 0
                && content_eq_ignoring_high_poly(&entry.before, &self.state.content);
            if before_matches_current {
                cursor_matches_content = true;
            }
            if !before_matches_previous && !before_matches_current {
                check_content_with(&entry.before, content_check)?;
            }
            let after_matches_current = index + 1 == self.state.cursor
                && content_eq_ignoring_high_poly(&entry.after, &self.state.content);
            if after_matches_current {
                cursor_matches_content = true;
            } else {
                check_content_with(&entry.after, content_check)?;
            }
            if previous.is_some() && !before_matches_previous {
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
        if !self.state.history.is_empty() && !cursor_matches_content {
            return Err(DocumentError::Invalid(
                "current content differs from history cursor".into(),
            ));
        }
        for (id, request) in &self.state.requests {
            if self
                .state
                .history_base_revision
                .is_some_and(|r| request.receipt.revision <= r)
                || !valid_name(id)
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
    if let Some(component) = c.components.get(name) {
        if c.selections.contains_key(name) || c.outputs.contains_key(name) {
            return Err(DocumentError::Invalid(
                "ambiguous component selection name".into(),
            ));
        }
        return component.resolve(c, name);
    }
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
fn resolve_target_operation(
    c: &Content,
    target: &program::Target,
    operation: &SelectionOperation,
) -> Result<Operation> {
    let selection = target.resolve(c, "apply_to_target")?;
    check_selection(&c.mesh, &selection)?;
    if selection.entities.is_empty() {
        return Err(DocumentError::Invalid(
            "selection is empty after topology changes".into(),
        ));
    }
    resolve_operation_for_selection(c, selection, operation)
}
fn resolve_operation(c: &Content, name: &str, op: &SelectionOperation) -> Result<Operation> {
    let s = resolve(c, name)?;
    resolve_operation_for_selection(c, s, op)
}
fn resolve_operation_for_selection(
    c: &Content,
    s: Selection,
    op: &SelectionOperation,
) -> Result<Operation> {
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
    let vertices = || {
        s.entities
            .iter()
            .map(|r| match r {
                EntityRef::Vertex(id) => Ok(*id),
                _ => Err(DocumentError::Invalid("operation requires vertices".into())),
            })
            .collect::<Result<Vec<_>>>()
    };
    Ok(match op {
        SelectionOperation::QuadPatchReplace { params } => Operation::QuadPatchReplace {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::InsertQuadChainStations { params } => {
            Operation::InsertQuadChainStations {
                edges: edges()?,
                params: params.clone(),
            }
        }
        SelectionOperation::QuadDetailGraph { params } => Operation::QuadDetailGraph {
            edges: edges()?,
            params: program_quad_detail_graph::resolve(params, c)?,
        },
        SelectionOperation::QuadProfileGraph { graph, params } => Operation::QuadProfileGraph {
            faces: faces()?,
            edges: program_quad_profile_graph::resolve_graph(graph, c)?,
            params: params.clone(),
        },
        SelectionOperation::QuadProfileNetworkBlended { graph, params } => {
            Operation::QuadProfileNetworkBlended {
                faces: faces()?,
                edges: program_quad_profile_network::resolve_graph(graph, c)?,
                params: params.resolve(c)?,
            }
        }
        SelectionOperation::QuadProfileNetworkExtended { graph, params } => {
            Operation::QuadProfileNetworkExtended {
                faces: faces()?,
                edges: program_quad_profile_network::resolve_graph(graph, c)?,
                params: params.resolve(c)?,
            }
        }
        SelectionOperation::TerrainCorridor { params } => Operation::TerrainCorridor {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::TerrainEarthwork { params } => Operation::TerrainEarthwork {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::RetainingWall { params } => Operation::RetainingWall {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::TerrainGrade { params } => Operation::TerrainGrade {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::TerrainFootprint { params } => Operation::TerrainFootprint {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::TerrainNetwork { params } => Operation::TerrainNetwork {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::TerrainStrip { params } => Operation::TerrainStrip {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::SurfaceProfilePaths { params } => Operation::SurfaceProfilePaths {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::SurfaceProfilePathsFinished { params } => {
            Operation::SurfaceProfilePathsFinished {
                faces: faces()?,
                params: params.clone(),
            }
        }
        SelectionOperation::SurfaceProfileNetwork { graph, params } => {
            Operation::SurfaceProfileNetwork {
                faces: faces()?,
                edges: program_quad_profile_network::resolve_graph(graph, c)?,
                params: Box::new(params.resolve(c)?),
            }
        }
        SelectionOperation::QuadProfileNetworkCurved { graph, params } => {
            Operation::QuadProfileNetworkCurved {
                faces: faces()?,
                edges: program_quad_profile_network::resolve_graph(graph, c)?,
                params: params.resolve(c)?,
            }
        }
        SelectionOperation::QuadProfileNetworkRefined { graph, params } => {
            Operation::QuadProfileNetworkRefined {
                faces: faces()?,
                edges: program_quad_profile_network::resolve_graph(graph, c)?,
                params: params.resolve(c)?,
            }
        }
        SelectionOperation::QuadProfileNetwork { graph, params } => Operation::QuadProfileNetwork {
            faces: faces()?,
            edges: program_quad_profile_network::resolve_graph(graph, c)?,
            params: params.resolve(c)?,
        },
        SelectionOperation::BevelQuadRoute { params } => Operation::BevelQuadRoute {
            edges: edges()?,
            params: params.resolve(c)?,
        },
        SelectionOperation::BevelQuadChainsConnected { params } => {
            Operation::BevelQuadChainsConnected {
                edges: edges()?,
                params: params.clone(),
            }
        }
        SelectionOperation::BevelQuadChainTerminated { params } => {
            Operation::BevelQuadChainTerminated {
                edges: edges()?,
                params: params.resolve(c)?,
            }
        }
        SelectionOperation::BevelQuadChainControlled { params } => {
            Operation::BevelQuadChainControlled {
                edges: edges()?,
                params: params.resolve(c)?,
            }
        }
        SelectionOperation::BevelQuadCorner { params } => Operation::BevelQuadCorner {
            edges: edges()?,
            params: params.clone(),
        },
        SelectionOperation::BevelQuadChain { params } => Operation::BevelQuadChain {
            edges: edges()?,
            params: params.clone(),
        },
        SelectionOperation::InsetPerforatedSurfaceRegion { holes, params } => {
            Operation::InsetPerforatedSurfaceRegion {
                faces: faces()?,
                holes: program_perforated_region_extrude::resolve_inset_holes(c, holes)?,
                params: params.clone(),
            }
        }
        SelectionOperation::InsetSurfaceRegion { params } => Operation::InsetSurfaceRegion {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::InsetCurvedRegion { params } => Operation::InsetCurvedRegion {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::QuadRegionInset { params } => Operation::QuadRegionInset {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::QuadInsetBand { params } => Operation::QuadInsetBand {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::SolvedPartialQuadStripRemove { params } => {
            Operation::SolvedPartialQuadStripRemove {
                faces: faces()?,
                params: params.clone(),
            }
        }
        SelectionOperation::SolvedQuadStripInsert { params } => Operation::SolvedQuadStripInsert {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::ProfileQuadRow { params } => Operation::ProfileQuadRow {
            edges: edges()?,
            params: params.clone(),
        },
        SelectionOperation::EdgePathSweep { params } => Operation::EdgePathSweep {
            edges: edges()?,
            params: Box::new(params.resolve(c)?),
        },
        SelectionOperation::SolvedPartialQuadStripInsert { params } => {
            Operation::SolvedPartialQuadStripInsert {
                faces: faces()?,
                params: params.clone(),
            }
        }
        SelectionOperation::PartialQuadStripInsert { params } => {
            Operation::PartialQuadStripInsert {
                faces: faces()?,
                params: params.clone(),
            }
        }
        SelectionOperation::PartialQuadStripRemove { params } => {
            Operation::PartialQuadStripRemove {
                faces: faces()?,
                params: params.clone(),
            }
        }
        SelectionOperation::QuadStripRemove { params } => Operation::QuadStripRemove {
            edges: edges()?,
            params: params.clone(),
        },
        SelectionOperation::SurfaceOffsetBand { params } => Operation::SurfaceOffsetBand {
            faces: faces()?,
            params: params.resolve(c)?,
        },
        SelectionOperation::IrregularQuadFill { params } => Operation::IrregularQuadFill {
            edges: edges()?,
            params: params.clone(),
        },
        SelectionOperation::AdaptiveQuadBridge { second, params } => {
            Operation::AdaptiveQuadBridge {
                first: edges()?,
                second: mesh_edit::selected_edges(c, second)?,
                params: params.clone(),
            }
        }
        SelectionOperation::ProfileJunctionPatch { params } => Operation::ProfileJunctionPatch {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::DimensionalProfileJunction { params } => {
            Operation::DimensionalProfileJunction {
                faces: faces()?,
                params: params.clone(),
            }
        }
        SelectionOperation::BoundaryBlendingRows { pins, params } => {
            Operation::BoundaryBlendingRows {
                faces: faces()?,
                pins: program_character::resolve_vertices(c, pins.as_deref())?,
                params: params.clone(),
            }
        }
        SelectionOperation::BoundaryRowControl { pins, params } => Operation::BoundaryRowControl {
            faces: faces()?,
            pins: program_character::resolve_vertices(c, pins.as_deref())?,
            params: params.clone(),
        },
        SelectionOperation::TangentJunctionPatch { params } => Operation::TangentJunctionPatch {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::GeneratedPolePatch { params } => Operation::GeneratedPolePatch {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::ControlledShoulderTransition {
            second,
            replace_faces,
            params,
        } => Operation::ControlledShoulderTransition {
            first: edges()?,
            second: mesh_edit::selected_edges(c, second)?,
            replace_faces: program_surface_topology::resolve_faces(c, replace_faces.as_deref())?,
            params: params.clone(),
        },
        SelectionOperation::GuidedIrregularQuadFill { params } => {
            Operation::GuidedIrregularQuadFill {
                edges: edges()?,
                params: params.clone(),
            }
        }
        SelectionOperation::RemeshDensity {
            pins,
            params,
            reference,
        } => Operation::RemeshDensity {
            faces: faces()?,
            pins: program_character::resolve_vertices(c, pins.as_deref())?,
            params: params.resolve(c)?,
            reference: reference.clone(),
        },
        SelectionOperation::VolumeArap {
            pins,
            handles,
            params,
        } => Operation::VolumeArap {
            vertices: vertices()?,
            pins: program_character::resolve_vertices(c, pins.as_deref())?,
            handles: program_anatomy::resolve_handles(c, handles)?,
            params: params.resolve(c)?,
        },
        SelectionOperation::SurfaceTrace { params } => Operation::SurfaceTrace {
            faces: faces()?,
            params: params.resolve(c)?,
        },
        SelectionOperation::CurveSculpt {
            pins,
            masks,
            params,
        } => Operation::CurveSculpt {
            faces: faces()?,
            pins: program_character::resolve_vertices(c, pins.as_deref())?,
            masks: program_character::resolve_masks(c, masks)?,
            params: Box::new(params.resolve(c)?),
        },
        SelectionOperation::ArapDeform {
            pins,
            handles,
            params,
        } => Operation::ArapDeform {
            vertices: vertices()?,
            pins: program_character::resolve_vertices(c, pins.as_deref())?,
            handles: program_anatomy::resolve_handles(c, handles)?,
            params: *params,
        },
        SelectionOperation::SubdivisionDirectionalHandles { pins, params } => params
            .resolve_operation(
                c,
                faces()?,
                program_character::resolve_vertices(c, pins.as_deref())?,
            )?,
        SelectionOperation::SubdivisionJointFit { pins, params } => params.resolve_operation(
            c,
            faces()?,
            program_character::resolve_vertices(c, pins.as_deref())?,
        )?,
        SelectionOperation::SubdivisionConstrainedFair { pins, params } => params
            .resolve_operation(
                c,
                faces()?,
                program_character::resolve_vertices(c, pins.as_deref())?,
            )?,
        SelectionOperation::SubdivisionSurfaceFit { .. } => {
            return Err(DocumentError::Invalid(
                "subdivision_surface_fit requires precise_polygon_mesh_v1".into(),
            ));
        }
        SelectionOperation::SubdivisionCurveBrush { pins, params } => params.resolve_operation(
            c,
            faces()?,
            program_character::resolve_vertices(c, pins.as_deref())?,
        )?,
        SelectionOperation::SubdivisionContourSpacing { pins, params } => params
            .resolve_operation(
                c,
                faces()?,
                program_character::resolve_vertices(c, pins.as_deref())?,
            )?,
        SelectionOperation::SubdivisionFrameFit { pins, params } => params.resolve_operation(
            c,
            faces()?,
            program_character::resolve_vertices(c, pins.as_deref())?,
        )?,
        SelectionOperation::SubdivisionViewContourFit { pins, params } => params
            .resolve_operation(
                c,
                faces()?,
                program_character::resolve_vertices(c, pins.as_deref())?,
            )?,
        SelectionOperation::SubdivisionSurfaceHandles { pins, params } => params
            .resolve_operation(
                c,
                faces()?,
                program_character::resolve_vertices(c, pins.as_deref())?,
            )?,
        SelectionOperation::SubdivisionContourFit { pins, params } => params.resolve_operation(
            c,
            faces()?,
            program_character::resolve_vertices(c, pins.as_deref())?,
        )?,
        SelectionOperation::SubdivisionPatchFit { pins, params } => params.resolve_operation(
            c,
            faces()?,
            program_character::resolve_vertices(c, pins.as_deref())?,
        )?,
        SelectionOperation::SubdivisionPatchFair { pins, params } => {
            Operation::SubdivisionPatchFair {
                faces: faces()?,
                pins: program_character::resolve_vertices(c, pins.as_deref())?,
                params: params.clone(),
            }
        }
        SelectionOperation::SubdivisionCreaseFair { pins, params } => {
            Operation::SubdivisionCreaseFair {
                faces: faces()?,
                pins: program_character::resolve_vertices(c, pins.as_deref())?,
                params: params.clone(),
            }
        }
        SelectionOperation::SolvedQuadJunction { params } => Operation::SolvedQuadJunction {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::QuadJunction { params } => Operation::QuadJunction {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::RetopoStrip { params, reference } => Operation::RetopoStrip {
            edges: edges()?,
            params: params.clone(),
            reference: reference.clone(),
        },
        SelectionOperation::RetopoBridge {
            second,
            params,
            reference,
        } => Operation::RetopoBridge {
            first: edges()?,
            second: mesh_edit::selected_edges(c, second)?,
            params: params.clone(),
            reference: reference.clone(),
        },
        SelectionOperation::RetopoPatch { params, reference } => Operation::RetopoPatch {
            edges: edges()?,
            params: params.clone(),
            reference: reference.clone(),
        },
        SelectionOperation::RemeshTriangles {
            pins,
            params,
            reference,
        } => Operation::RemeshTriangles {
            faces: faces()?,
            pins: program_character::resolve_vertices(c, pins.as_deref())?,
            params: params.clone(),
            reference: reference.clone(),
        },
        SelectionOperation::CharacterShape {
            seeds,
            pins,
            masks,
            params,
        } => Operation::CharacterShape {
            vertices: vertices()?,
            seeds: program_character::resolve_vertices(c, seeds.as_deref())?,
            pins: program_character::resolve_vertices(c, pins.as_deref())?,
            masks: program_character::resolve_masks(c, masks)?,
            params: params.clone(),
        },
        SelectionOperation::QuadPoleRoute { params } => Operation::QuadPoleRoute {
            edge: program_character::one_edge(edges()?)?,
            params: params.clone(),
        },
        SelectionOperation::QuadPoleRelocate {
            rotation,
            max_distance,
        } => Operation::QuadPoleRelocate {
            edge: program_character::one_edge(edges()?)?,
            rotation: *rotation,
            max_distance: *max_distance,
        },
        SelectionOperation::QuadRotateEdge { rotation } => Operation::QuadRotateEdge {
            edge: program_character::one_edge(edges()?)?,
            rotation: *rotation,
        },
        SelectionOperation::RetopoExtrudeQuad { points, reference } => {
            Operation::RetopoExtrudeQuad {
                edge: program_character::one_edge(edges()?)?,
                points: *points,
                reference: reference.clone(),
            }
        }
        SelectionOperation::RetopoRelax {
            reference,
            factor,
            iterations,
        } => Operation::RetopoRelax {
            vertices: vertices()?,
            reference: reference.clone(),
            factor: *factor,
            iterations: *iterations,
        },
        SelectionOperation::TaperedProfileBevel {
            reference_face,
            widths,
            profile,
        } => Operation::TaperedProfileBevel {
            edges: edges()?,
            reference_face: mesh_edit::single_face(c, reference_face)?,
            params: mesh_model::variable_profile_bevel::VariableProfileBevelParams {
                widths: program_shoulders::resolve_tapered_widths(c, widths)?,
                profile: profile.clone(),
            },
        },
        SelectionOperation::VariableProfileBevel {
            reference_face,
            widths,
            profile,
        } => Operation::VariableProfileBevel {
            edges: edges()?,
            reference_face: mesh_edit::single_face(c, reference_face)?,
            params: mesh_model::variable_profile_bevel::VariableProfileBevelParams {
                widths: program_shoulders::resolve_widths(c, widths)?,
                profile: profile.clone(),
            },
        },
        SelectionOperation::QuadTransitionBridge {
            second,
            first_anchor,
            second_anchor,
            anchor_tolerance,
        } => Operation::QuadTransitionBridge {
            first: edges()?,
            second: mesh_edit::selected_edges(c, second)?,
            first_anchor: *first_anchor,
            second_anchor: *second_anchor,
            anchor_tolerance: *anchor_tolerance,
        },
        SelectionOperation::QuadResampleBoundary { seed, pins, count } => {
            Operation::QuadResampleBoundary {
                edges: edges()?,
                seed: mesh_edit::single_vertex(c, seed)?,
                pins: mesh_edit::pin_vertices(c, pins)?,
                count: *count,
            }
        }
        SelectionOperation::OffsetSurfaceEdgeLoop {
            side_faces,
            distance,
            miter_limit,
        } => Operation::OffsetSurfaceEdgeLoop {
            edges: edges()?,
            side_faces: mesh_edit::side_faces(c, side_faces)?,
            distance: *distance,
            miter_limit: *miter_limit,
        },
        SelectionOperation::DirectionalQuadShell { params } => Operation::DirectionalQuadShell {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::QuadShell {
            thickness,
            placement,
            weights,
        } => Operation::QuadShell {
            faces: faces()?,
            params: mesh_model::quad_shell::QuadShellParams {
                thickness: *thickness,
                placement: *placement,
                weights: program_variable_shell::resolve_weights(c, weights)?,
            },
        },
        SelectionOperation::SurfaceMatchedBridge { second, params } => {
            Operation::SurfaceMatchedBridge {
                first: edges()?,
                second: mesh_edit::selected_edges(c, second)?,
                params: params.clone(),
            }
        }
        SelectionOperation::SurfaceMatchedFill { params } => Operation::SurfaceMatchedFill {
            edges: edges()?,
            params: params.clone(),
        },
        SelectionOperation::BranchSurface {
            second,
            third,
            params,
        } => Operation::BranchSurface {
            first: edges()?,
            second: mesh_edit::selected_edges(c, second)?,
            third: mesh_edit::selected_edges(c, third)?,
            params: params.clone(),
        },
        SelectionOperation::AttachedChainLoft { second, params } => Operation::AttachedChainLoft {
            first: edges()?,
            second: mesh_edit::selected_edges(c, second)?,
            params: params.clone(),
        },
        SelectionOperation::AttachedLoft { second, params } => Operation::AttachedLoft {
            first: edges()?,
            second: mesh_edit::selected_edges(c, second)?,
            params: params.clone(),
        },
        SelectionOperation::NonplanarQuadFill { params } => Operation::NonplanarQuadFill {
            edges: edges()?,
            params: params.clone(),
        },
        SelectionOperation::VariableShell {
            thickness,
            placement,
            weights,
        } => Operation::VariableShell {
            faces: faces()?,
            params: mesh_model::variable_shell::VariableShellParams {
                thickness: *thickness,
                placement: *placement,
                weights: program_variable_shell::resolve_weights(c, weights)?,
            },
        },
        SelectionOperation::AngledProfileBevel {
            reference_face,
            width,
            profile,
        } => Operation::AngledProfileBevel {
            edges: edges()?,
            reference_face: mesh_edit::single_face(c, reference_face)?,
            width: *width,
            profile: profile.clone(),
        },
        SelectionOperation::CustomProfileBevel {
            reference_face,
            width,
            profile,
        } => Operation::CustomProfileBevel {
            edges: edges()?,
            reference_face: mesh_edit::single_face(c, reference_face)?,
            width: *width,
            profile: profile.clone(),
        },
        SelectionOperation::GuidedQuadFill {
            corners,
            anchor_tolerance,
            bulge,
            tangents,
            material,
        } => Operation::GuidedQuadFill {
            edges: edges()?,
            corners: *corners,
            anchor_tolerance: *anchor_tolerance,
            bulge: *bulge,
            tangents: *tangents,
            material: *material,
        },
        SelectionOperation::ExtrudeAlongCurve { params } => Operation::ExtrudeAlongCurve {
            edges: edges()?,
            params: params.clone(),
        },
        SelectionOperation::OffsetEdgeChain {
            distance,
            miter_limit,
            endpoints,
        } => Operation::OffsetEdgeChain {
            edges: edges()?,
            distance: *distance,
            miter_limit: *miter_limit,
            endpoints: endpoints.clone(),
        },
        SelectionOperation::OffsetInternalEdgeLoop {
            side_faces,
            distance,
            miter_limit,
        } => Operation::OffsetInternalEdgeLoop {
            edges: edges()?,
            side_faces: mesh_edit::side_faces(c, side_faces)?,
            distance: *distance,
            miter_limit: *miter_limit,
        },
        SelectionOperation::ResampleBoundary { seed, pins, count } => Operation::ResampleBoundary {
            edges: edges()?,
            seed: mesh_edit::single_vertex(c, seed)?,
            pins: mesh_edit::pin_vertices(c, pins)?,
            count: *count,
        },
        SelectionOperation::CurvedBridge {
            second,
            first_anchor,
            second_anchor,
            anchor_tolerance,
            controls,
            segments,
            bulge_scale,
            twist_radians,
        } => Operation::CurvedBridge {
            first: edges()?,
            second: mesh_edit::selected_edges(c, second)?,
            first_anchor: *first_anchor,
            second_anchor: *second_anchor,
            anchor_tolerance: *anchor_tolerance,
            controls: *controls,
            segments: *segments,
            bulge_scale: *bulge_scale,
            twist_radians: *twist_radians,
        },
        SelectionOperation::SurfaceWireframe { width, thickness } => Operation::SurfaceWireframe {
            faces: faces()?,
            width: *width,
            thickness: *thickness,
        },
        SelectionOperation::OffsetEdgeLoop {
            distance,
            miter_limit,
        } => Operation::OffsetEdgeLoop {
            edges: edges()?,
            distance: *distance,
            miter_limit: *miter_limit,
        },
        SelectionOperation::Wireframe { width, thickness } => Operation::Wireframe {
            faces: faces()?,
            width: *width,
            thickness: *thickness,
        },
        SelectionOperation::RoundedBevelVertices { width, segments } => {
            Operation::RoundedBevelVertices {
                vertices: vertices()?,
                width: *width,
                segments: *segments,
            }
        }
        SelectionOperation::Spherize {
            center,
            radii,
            strength,
        } => Operation::Spherize {
            vertices: vertices()?,
            center: *center,
            radii: *radii,
            strength: *strength,
        },
        SelectionOperation::ShrinkFatten {
            distance,
            normal_mode,
        } => Operation::ShrinkFatten {
            vertices: vertices()?,
            distance: *distance,
            normal_mode: *normal_mode,
        },
        SelectionOperation::CircularizeLoop {
            center,
            normal,
            axis,
            radii,
            strength,
        } => Operation::CircularizeLoop {
            edges: edges()?,
            center: *center,
            normal: *normal,
            axis: *axis,
            radii: *radii,
            strength: *strength,
        },
        SelectionOperation::FitPatchBoundary {
            points,
            landmarks,
            pins,
            strength,
            params,
        } => Operation::FitPatchBoundary {
            faces: faces()?,
            points: points.clone(),
            landmarks: landmarks.clone(),
            pins: pins
                .as_deref()
                .map(|name| mesh_edit::pin_vertices(c, name))
                .transpose()?
                .unwrap_or_default(),
            strength: *strength,
            params: *params,
        },
        SelectionOperation::FitLoopCurve {
            points,
            landmarks,
            strength,
        } => Operation::FitLoopCurve {
            edges: edges()?,
            points: points.clone(),
            landmarks: landmarks.clone(),
            strength: *strength,
        },
        SelectionOperation::FitEdgeChain {
            points,
            landmarks,
            strength,
            deformation,
        } => Operation::FitEdgeChain {
            edges: edges()?,
            points: points.clone(),
            landmarks: landmarks.clone(),
            strength: *strength,
            deformation: deformation
                .as_ref()
                .map(|d| {
                    Ok::<_, DocumentError>(mesh_model::loop_shaping::ChainDeformation {
                        vertices: mesh_edit::pin_vertices(c, &d.vertices)?,
                        params: d.params,
                    })
                })
                .transpose()?,
        },
        SelectionOperation::SpaceLoop { pins, strength } => Operation::SpaceLoop {
            edges: edges()?,
            pins: pins
                .as_deref()
                .map(|name| mesh_edit::pin_vertices(c, name))
                .transpose()?
                .unwrap_or_default(),
            strength: *strength,
        },
        SelectionOperation::SpinExtrude {
            center,
            axis,
            angle_degrees,
            axial_distance,
            segments,
        } => Operation::SpinExtrude {
            edges: edges()?,
            center: *center,
            axis: *axis,
            angle_degrees: *angle_degrees,
            axial_distance: *axial_distance,
            segments: *segments,
        },
        SelectionOperation::TriangulateFaces {} => Operation::TriangulateFaces { faces: faces()? },
        SelectionOperation::TrianglesToQuads {} => Operation::TrianglesToQuads { edges: edges()? },
        SelectionOperation::VertexSlide {
            direction,
            min_dot,
            factor,
        } => {
            let selected = vertices()?;
            let moving = selected.iter().copied().collect();
            let rails = mesh_edit::slide_rails(&c.mesh, &moving, direction, *min_dot)?;
            Operation::VertexSlide {
                vertices: selected,
                rails,
                factor: *factor,
            }
        }
        SelectionOperation::RipEdges { side_faces, offset } => Operation::RipEdges {
            edges: edges()?,
            side_faces: mesh_edit::side_faces(c, side_faces)?,
            offset: *offset,
        },
        SelectionOperation::RipVertices { side_faces, offset } => Operation::RipVertices {
            vertices: vertices()?,
            side_faces: mesh_edit::side_faces(c, side_faces)?,
            offset: *offset,
        },
        SelectionOperation::DissolveVertices {} => Operation::DissolveVertices {
            vertices: vertices()?,
        },
        SelectionOperation::DissolveEdgesRegion {} => {
            Operation::DissolveEdgesRegion { edges: edges()? }
        }
        SelectionOperation::DissolveFaces {} => Operation::DissolveFaces { faces: faces()? },
        SelectionOperation::KnifeSurfacePath { points } => Operation::KnifeSurfacePath {
            faces: faces()?,
            points: points.clone(),
        },
        SelectionOperation::CutSurfaceLoop { points } => Operation::CutSurfaceLoop {
            faces: faces()?,
            points: points.clone(),
        },
        SelectionOperation::KnifePath { points } => Operation::KnifePath {
            faces: faces()?,
            points: points.clone(),
        },
        SelectionOperation::KnifeVertexPath { points } => Operation::KnifeVertexPath {
            faces: faces()?,
            points: points.clone(),
        },
        SelectionOperation::ConnectVertexPath { vertices } => {
            if !(2..=65).contains(&vertices.len()) {
                return Err(DocumentError::Invalid(
                    "connect_vertex_path requires 2..65 ordered vertex selections".into(),
                ));
            }
            Operation::ConnectVertexPath {
                faces: faces()?,
                vertices: vertices
                    .iter()
                    .map(|name| {
                        let selected = resolve(c, name)?;
                        match selected.entities.as_slice() {
                            [EntityRef::Vertex(id)] => Ok(*id),
                            _ => Err(DocumentError::Invalid(
                                "connect_vertex_path requires one vertex in each ordered selection"
                                    .into(),
                            )),
                        }
                    })
                    .collect::<Result<Vec<_>>>()?,
            }
        }
        SelectionOperation::SubdivideFaces { segments } => Operation::SubdivideFaces {
            faces: faces()?,
            segments: *segments,
        },
        SelectionOperation::SubdivideSurfaceFaces { segments } => {
            Operation::SubdivideSurfaceFaces {
                faces: faces()?,
                segments: *segments,
            }
        }
        SelectionOperation::InsetFacesIndividual { distance } => Operation::InsetFacesIndividual {
            faces: faces()?,
            distance: *distance,
        },
        SelectionOperation::ExtrudeFacesIndividual { distance, scale } => {
            Operation::ExtrudeFacesIndividual {
                faces: faces()?,
                distance: *distance,
                scale: *scale,
            }
        }
        SelectionOperation::SplitSurfaceEdges { fractions } => Operation::SplitSurfaceEdges {
            edges: edges()?,
            fractions: fractions.clone(),
        },
        SelectionOperation::SplitEdges { fractions } => Operation::SplitEdges {
            edges: edges()?,
            fractions: fractions.clone(),
        },
        SelectionOperation::BevelVertices { width, segments } => Operation::BevelVertices {
            vertices: vertices()?,
            width: *width,
            segments: *segments,
        },
        SelectionOperation::ExtrudeEdges { offset, segments } => Operation::ExtrudeEdges {
            edges: edges()?,
            offset: *offset,
            segments: *segments,
        },
        SelectionOperation::ExtrudeNormalRegion { params } => Operation::ExtrudeNormalRegion {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::ExtrudePerforatedRegion { holes, params } => {
            Operation::ExtrudePerforatedRegion {
                faces: faces()?,
                holes: program_perforated_region_extrude::resolve_holes(c, holes)?,
                params: params.clone(),
            }
        }
        SelectionOperation::ExtrudeCurvedRegion { params } => Operation::ExtrudeCurvedRegion {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::ExtrudeRegionTransform { params } => {
            Operation::ExtrudeRegionTransform {
                faces: faces()?,
                params: params.clone(),
            }
        }
        SelectionOperation::CollapseEdgeTo {
            target,
            max_displacement,
        } => {
            let selected = edges()?;
            if selected.len() != 1 {
                return Err(DocumentError::Invalid(
                    "collapse_edge_to requires exactly one edge".into(),
                ));
            }
            let target = match target {
                mesh_edit::MergeTarget::Position { position } => {
                    mesh_model::merge_vertices::Target::Position {
                        position: *position,
                    }
                }
                mesh_edit::MergeTarget::Vertex { selection } => {
                    let selected = resolve(c, selection)?;
                    let refs = selected.entities.iter().collect::<Vec<_>>();
                    let [EntityRef::Vertex(vertex)] = refs.as_slice() else {
                        return Err(DocumentError::Invalid(
                            "collapse target requires exactly one vertex".into(),
                        ));
                    };
                    mesh_model::merge_vertices::Target::Vertex { vertex: *vertex }
                }
            };
            Operation::CollapseEdgeTo {
                edge: selected[0],
                target,
                max_displacement: *max_displacement,
            }
        }
        SelectionOperation::RotateTriangleEdge {
            max_deviation,
            max_normal_angle_degrees,
        } => {
            let selected = edges()?;
            if selected.len() != 1 {
                return Err(DocumentError::Invalid(
                    "rotate_triangle_edge requires exactly one edge".into(),
                ));
            }
            Operation::RotateTriangleEdge {
                edge: selected[0],
                max_deviation: *max_deviation,
                max_normal_angle_degrees: *max_normal_angle_degrees,
            }
        }
        SelectionOperation::MergeVertices { target } => Operation::MergeVertices {
            vertices: vertices()?,
            target: match target {
                mesh_edit::MergeTarget::Position { position } => {
                    mesh_model::merge_vertices::Target::Position {
                        position: *position,
                    }
                }
                mesh_edit::MergeTarget::Vertex { selection } => {
                    let target = resolve(c, selection)?;
                    let refs = target.entities.iter().collect::<Vec<_>>();
                    let [EntityRef::Vertex(vertex)] = refs.as_slice() else {
                        return Err(DocumentError::Invalid(
                            "merge target requires exactly one vertex".into(),
                        ));
                    };
                    mesh_model::merge_vertices::Target::Vertex { vertex: *vertex }
                }
            },
        },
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
        SelectionOperation::ExtrudeSection { params } => Operation::ExtrudeSection {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::PartingCut { params } => Operation::PartingCut {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::PlaneTrim { params } => Operation::PlaneTrim {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::StitchBoundaryLoops { moving, params } => {
            Operation::StitchBoundaryLoops {
                primary: edges()?,
                moving: program_stitch_boundary_loops::moving(c, moving)?,
                params: Box::new(params.resolve(c)?),
            }
        }
        SelectionOperation::CapBoundaryRegion { holes, params } => Operation::CapBoundaryRegion {
            outer: edges()?,
            holes: program_cap_boundary_region::resolve_holes(c, holes)?,
            params: params.clone(),
        },
        SelectionOperation::MirrorWeld { seam, params } => Operation::MirrorWeld {
            faces: faces()?,
            seam: program_mirror_weld::resolve_seam(c, seam)?,
            params: params.clone(),
        },
        SelectionOperation::CopyFaceRegion { offset } => Operation::CopyFaceRegion {
            faces: faces()?,
            offset: *offset,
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
        SelectionOperation::ShellHoledSheet { params } => Operation::ShellHoledSheet {
            faces: faces()?,
            params: params.clone(),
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
        SelectionOperation::PathDeform { params } => Operation::PathDeform {
            faces: faces()?,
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
        SelectionOperation::RoundedBevel { width, segments } => Operation::RoundedBevel {
            edges: edges()?,
            width: *width,
            segments: *segments,
        },
        SelectionOperation::LocalBevel { width, segments } => Operation::LocalBevel {
            edges: edges()?,
            width: *width,
            segments: *segments,
        },
        SelectionOperation::ClosedPathFeature { params } => {
            let fs = faces()?;
            if fs.len() != 1 {
                return Err(DocumentError::Invalid(
                    "ClosedPathFeature requires exactly one face".into(),
                ));
            }
            Operation::ClosedPathFeature {
                face: fs[0],
                params: params.clone(),
            }
        }
        SelectionOperation::FeaturePattern { params } => {
            let fs = faces()?;
            if fs.len() != 1 {
                return Err(DocumentError::Invalid(
                    "FeaturePattern requires exactly one face".into(),
                ));
            }
            Operation::FeaturePattern {
                face: fs[0],
                params: params.clone(),
            }
        }
        SelectionOperation::EdgeFlange {
            edge_selection,
            params,
        } => {
            let fs = faces()?;
            let selected = resolve(c, edge_selection)?;
            let refs = selected.entities.iter().collect::<Vec<_>>();
            let [EntityRef::Edge(edge)] = refs.as_slice() else {
                return Err(DocumentError::Invalid(
                    "EdgeFlange requires exactly one edge".into(),
                ));
            };
            if fs.len() != 1 {
                return Err(DocumentError::Invalid(
                    "EdgeFlange requires exactly one face".into(),
                ));
            }
            Operation::EdgeFlange {
                face: fs[0],
                edge: *edge,
                params: params.clone(),
            }
        }
        SelectionOperation::RaisedProfile { params } => {
            let fs = faces()?;
            if fs.len() != 1 {
                return Err(DocumentError::Invalid(
                    "RaisedProfile requires exactly one face".into(),
                ));
            }
            Operation::RaisedProfile {
                face: fs[0],
                params: params.clone(),
            }
        }
        SelectionOperation::PocketFinish { params } => {
            let fs = faces()?;
            if fs.len() != 1 {
                return Err(DocumentError::Invalid(
                    "PocketFinish requires exactly one face".into(),
                ));
            }
            Operation::PocketFinish {
                face: fs[0],
                params: params.clone(),
            }
        }
        SelectionOperation::PathFeature { params } => {
            let fs = faces()?;
            if fs.len() != 1 {
                return Err(DocumentError::Invalid(
                    "PathFeature requires exactly one face".into(),
                ));
            }
            Operation::PathFeature {
                face: fs[0],
                params: params.clone(),
            }
        }
        SelectionOperation::ProfilePocket { params } => {
            let fs = faces()?;
            if fs.len() != 1 {
                return Err(DocumentError::Invalid(
                    "ProfilePocket requires exactly one face".into(),
                ));
            }
            Operation::ProfilePocket {
                face: fs[0],
                params: params.clone(),
            }
        }
        SelectionOperation::IntegratedPanelSeat { params } => {
            let fs = faces()?;
            if fs.len() != 1 {
                return Err(DocumentError::Invalid(
                    "IntegratedPanelSeat requires exactly one face".into(),
                ));
            }
            Operation::IntegratedPanelSeat {
                face: fs[0],
                params: params.clone(),
            }
        }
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
        SelectionOperation::ProfileOffsetJoined { params } => {
            let f = faces()?;
            if f.len() != 1 {
                return Err(DocumentError::Invalid(
                    "joined profile offset requires one face".into(),
                ));
            }
            Operation::ProfileOffsetJoined {
                face: f[0],
                params: params.clone(),
            }
        }
        SelectionOperation::ProfileOffsetBand { params } => {
            let f = faces()?;
            if f.len() != 1 {
                return Err(DocumentError::Invalid(
                    "profile offset band requires one face".into(),
                ));
            }
            Operation::ProfileOffsetBand {
                face: f[0],
                params: params.clone(),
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
        SelectionOperation::ProfileExtrudeDraft { params } => {
            let f = faces()?;
            if f.len() != 1 {
                return Err(DocumentError::Invalid(
                    "profile solid construction requires one face".into(),
                ));
            }
            Operation::ProfileExtrudeDraft {
                face: f[0],
                params: params.clone(),
            }
        }
        SelectionOperation::ProfileExtrudeStepped { params } => {
            let f = faces()?;
            if f.len() != 1 {
                return Err(DocumentError::Invalid(
                    "profile solid construction requires one face".into(),
                ));
            }
            Operation::ProfileExtrudeStepped {
                face: f[0],
                params: params.clone(),
            }
        }
        SelectionOperation::ProfileHollow { params } => {
            let f = faces()?;
            if f.len() != 1 {
                return Err(DocumentError::Invalid(
                    "profile solid construction requires one face".into(),
                ));
            }
            Operation::ProfileHollow {
                face: f[0],
                params: params.clone(),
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
        SelectionOperation::InsetRegion {
            distance,
            attribute_policy,
        } => Operation::InsetRegion {
            faces: faces()?,
            distance: *distance,
            attribute_policy: *attribute_policy,
        },
        SelectionOperation::ExtrudeRegion {
            distance,
            attribute_policy,
        } => Operation::ExtrudeRegion {
            faces: faces()?,
            distance: *distance,
            attribute_policy: *attribute_policy,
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
            start_tangent,
            end_tangent,
            twist_degrees,
        } => {
            let f = faces()?;
            if f.len() != 1 {
                return Err(DocumentError::Invalid(
                    "sweep requires exactly one face".into(),
                ));
            }
            Operation::Sweep {
                station_tangents: None,
                face: f[0],
                path: path.clone(),
                initial_up: *initial_up,
                start_tangent: *start_tangent,
                end_tangent: *end_tangent,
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
        SelectionOperation::PreciseSolidUnion { .. }
        | SelectionOperation::PrecisePlaneTrim { .. }
        | SelectionOperation::PrecisePlaneBisect { .. }
        | SelectionOperation::PreciseProfileCut { .. }
        | SelectionOperation::PreciseOpenBoundary { .. }
        | SelectionOperation::PreciseCapBoundary { .. }
        | SelectionOperation::PreciseResampleBoundary { .. }
        | SelectionOperation::PreciseBridgeLoops { .. }
        | SelectionOperation::PreciseStitchLoops { .. }
        | SelectionOperation::PrecisePlace { .. }
        | SelectionOperation::PreciseQuadShell { .. }
        | SelectionOperation::PreciseSolidDetail { .. }
        | SelectionOperation::PreciseRimChamfer { .. }
        | SelectionOperation::PreciseRoundedSolidDetail { .. }
        | SelectionOperation::PreciseRimFillet { .. } => {
            return Err(DocumentError::Invalid(
                "operation requires precise document".into(),
            ));
        }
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
        if self.state.retired_requests.contains(request_id) {
            return Err(DocumentError::RequestRetired);
        }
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
    pub fn history_base_revision(&self) -> Option<u64> {
        self.state.history_base_revision
    }
    pub fn retired_request_count(&self) -> usize {
        self.state.retired_requests.len()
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
    pub fn resolve_target_operation(
        &self,
        target: &program::Target,
        operation: &SelectionOperation,
    ) -> Result<Operation> {
        self.with_published_mesh_reuse(|| {
            resolve_target_operation(&self.state.content, target, operation)
        })
    }
    /// Borrow the published program after checking snapshot identity and revision.
    pub fn inspect_program(
        &self,
        expected_document_id: &str,
        expected_revision: u64,
    ) -> Result<Option<&program::Program>> {
        if expected_document_id != self.id() {
            return Err(DocumentError::Invalid(
                "program inspection belongs to another document".into(),
            ));
        }
        if expected_revision != self.revision() {
            return Err(DocumentError::Stale);
        }
        Ok(self
            .content()
            .program
            .as_ref()
            .map(|state| &state.definition))
    }

    /// Inspect one path in the published ordinary program, never a prepared candidate.
    pub fn inspect_document_path(
        &self,
        expected_document_id: &str,
        expected_revision: u64,
        name: &str,
        distances: &[f64],
    ) -> Result<program_paths::PathReport> {
        self.inspect_document_path_with_parameterization(
            expected_document_id,
            expected_revision,
            name,
            distances,
            None,
        )
    }

    /// Explicit distance parameterization with identical ordinary identity/revision guards.
    pub fn inspect_document_path_with_parameterization(
        &self,
        expected_document_id: &str,
        expected_revision: u64,
        name: &str,
        distances: &[f64],
        parameterization: Option<program_paths::PathParameterization>,
    ) -> Result<program_paths::PathReport> {
        self.inspect_program(expected_document_id, expected_revision)?
            .ok_or_else(|| {
                DocumentError::Invalid("path inspection requires an active ordinary program".into())
            })?
            .inspect_path_with_parameterization(name, distances, parameterization)
    }

    pub fn resolve_target(&self, target: &program::Target) -> Result<targets::TargetResolution> {
        let selection = if matches!(target.source, program::Source::Output { .. }) {
            target.resolve(&self.state.content, "resolve_target")?
        } else {
            self.with_published_mesh_reuse(|| {
                target.resolve(&self.state.content, "resolve_target")
            })?
        };
        let candidates: Vec<_> = selection
            .entities
            .into_iter()
            .map(|entity| RevisionRef {
                document_id: self.id().to_owned(),
                revision: self.revision(),
                entity,
            })
            .collect();
        Ok(targets::TargetResolution {
            source: target.source.clone(),
            candidate_count: candidates.len(),
            candidates,
            entity_kind: target.entity_kind,
            min_count: target.min_count,
            max_count: target.max_count,
            document_id: self.id().to_owned(),
            revision: self.revision(),
        })
    }
    pub fn resolve_selection(&self, name: &str) -> Result<Vec<RevisionRef>> {
        let stripped = name.strip_prefix('$').unwrap_or(name);
        let selection = if self.state.content.components.contains_key(stripped) {
            self.with_published_mesh_reuse(|| resolve(&self.state.content, name))?
        } else {
            resolve(&self.state.content, name)?
        };
        Ok(selection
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
        let stripped = name.strip_prefix('$').unwrap_or(name);
        if self.state.content.components.contains_key(stripped) {
            self.with_published_mesh_reuse(|| self.state.content.resolve_faces(name))
        } else {
            self.state.content.resolve_faces(name)
        }
    }
}

impl Content {
    /// Resolve named faces against this content's selections, outputs and components.
    pub fn resolve_faces(&self, name: &str) -> Result<Vec<FaceId>> {
        resolve(self, name)?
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
mod typed_selection_tests {
    use super::*;

    #[test]
    fn linear_mesh_diff_matches_btreeset_difference() {
        let box_op = mesh_model::Operation::Primitive(mesh_model::Primitive::Box { size: [2.; 3] });
        let plan_a = mesh_model::plan(&PolyMesh::default(), &box_op).unwrap();
        let mesh_a = mesh_model::evaluate_reference(&plan_a).unwrap();
        let mut mesh_b = mesh_a.clone();
        let removed_v = *mesh_b.vertices.keys().next().unwrap();
        mesh_b.vertices.remove(&removed_v);
        mesh_b.vertices.insert(VertexId(999_001), [1., 2., 3.]);
        let removed_e = *mesh_b.edges.keys().last().unwrap();
        let removed_edge_val = mesh_b.edges.remove(&removed_e).unwrap();
        mesh_b.edges.insert(EdgeId(999_002), removed_edge_val);
        let removed_f = *mesh_b.faces.keys().nth(2).unwrap();
        let removed_face_val = mesh_b.faces.remove(&removed_f).unwrap();
        mesh_b.faces.insert(FaceId(999_003), removed_face_val);

        let old = refs(&mesh_a);
        let new = refs(&mesh_b);
        let expected_created: Vec<EntityRef> = new.difference(&old).copied().collect();
        let expected_removed: Vec<EntityRef> = old.difference(&new).copied().collect();
        let (created, removed) = diff_mesh_entities(&mesh_a, &mesh_b);
        assert_eq!(created, expected_created);
        assert_eq!(removed, expected_removed);

        let (empty_created, empty_removed) = diff_mesh_entities(&mesh_a, &mesh_a);
        assert!(empty_created.is_empty());
        assert!(empty_removed.is_empty());
    }

    #[test]
    fn selection_membership_matches_the_full_mesh_reference_set() {
        let operation =
            mesh_model::Operation::Primitive(mesh_model::Primitive::Box { size: [2.; 3] });
        let plan = mesh_model::plan(&PolyMesh::default(), &operation).unwrap();
        let mut mesh = mesh_model::evaluate_reference(&plan).unwrap();
        let wide = VertexId((1u64 << 53) + 17);
        mesh.vertices.insert(wide, [4.; 3]);
        let known = refs(&mesh);
        let v = EntityRef::Vertex(wide);
        let e = EntityRef::Edge(*mesh.edges.keys().next().unwrap());
        let f = EntityRef::Face(*mesh.faces.keys().next().unwrap());
        let wrong_kind = EntityRef::Face(FaceId(wide.0));
        let missing = EntityRef::Vertex(VertexId(u64::MAX));
        let choices = [v, e, f, wrong_kind, missing];
        let check = |entities: Vec<EntityRef>| {
            let distinct = entities.iter().copied().collect::<BTreeSet<_>>();
            let expected = distinct.len() == entities.len() && distinct.is_subset(&known);
            let selection = Selection { entities };
            let actual = check_selection(&mesh, &selection);
            assert_eq!(actual.is_ok(), expected, "{:?}", selection.entities);
            if !expected {
                assert!(
                    matches!(actual, Err(DocumentError::Invalid(s)) if s == "selection contains duplicate, missing, or wrong-kind IDs")
                );
            }
        };
        check(vec![]);
        check(known.iter().copied().collect());
        check(known.iter().rev().copied().collect());
        for a in choices {
            check(vec![a]);
            for b in choices {
                for c in choices {
                    check(vec![a, b, c]);
                }
            }
        }
    }

    #[test]
    fn published_reuse_preserves_target_apply_history_and_retry_semantics() {
        struct ReferenceExecutor;
        impl Executor for ReferenceExecutor {
            fn backend_name(&self) -> &str {
                "test-reference"
            }
            fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String> {
                mesh_model::evaluate_reference(plan).map_err(|e| e.to_string())
            }
            fn execute_detailed(
                &mut self,
                plan: &OperationPlan,
            ) -> std::result::Result<PolyMesh, ExecutionFailure> {
                mesh_model::evaluate_reference(plan).map_err(ExecutionFailure::Model)
            }
        }

        let mut exec = ReferenceExecutor;
        let mut doc = Document::new(PolyMesh::default()).unwrap();
        doc.apply(
            "box",
            vec![Operation::Primitive(mesh_model::Primitive::Box {
                size: [2.; 3],
            })],
            &mut exec,
        )
        .unwrap();
        let before_mesh = doc.mesh().clone();

        // SelectNormal hits the pre-seeded published mesh proof and preserves exact selection.
        doc.apply_commands(
            "select-top",
            vec![Command::SelectNormal {
                name: "top".into(),
                normal: [0., 0., 1.],
                min_dot: 0.9,
            }],
            &mut exec,
        )
        .unwrap();
        assert_eq!(doc.selection("top").unwrap().entities.len(), 1);

        // Abandoned prepare reserves next_id > content.mesh.next_id; subsequent ApplyToTarget
        // must still succeed without cloning Content or losing validation semantics.
        let top_target = program::Target {
            source: program::Source::Query {
                query: mesh_model::queries::Query::Normal {
                    direction: [0., 0., 1.],
                    min_dot: 0.9,
                },
            },
            entity_kind: EntityKind::Face,
            min_count: 1,
            max_count: 1,
        };
        let resolved = doc.resolve_target(&top_target).unwrap();
        assert_eq!(resolved.candidate_count, 1);

        let _abandoned = doc
            .prepare_commands(
                "abandoned",
                vec![Command::ApplyToTarget {
                    target: top_target.clone(),
                    operation: SelectionOperation::Extrude {
                        offset: [0., 0., 0.5],
                    },
                    output_prefix: None,
                }],
                &mut exec,
            )
            .unwrap();
        assert!(doc.next_id() > doc.mesh().next_id);

        doc.apply_commands(
            "extrude-top",
            vec![Command::ApplyToTarget {
                target: top_target,
                operation: SelectionOperation::Extrude {
                    offset: [0., 0., 0.5],
                },
                output_prefix: None,
            }],
            &mut exec,
        )
        .unwrap();
        let after_mesh = doc.mesh().clone();
        assert_ne!(before_mesh, after_mesh);

        // History before/after entries moved via mem::replace must round-trip undo/redo cleanly.
        doc.undo().unwrap();
        assert_eq!(doc.mesh(), &before_mesh);
        doc.redo().unwrap();
        assert_eq!(doc.mesh(), &after_mesh);

        // Invalid normal query is still rejected cleanly.
        let err = doc
            .apply_commands(
                "bad-normal",
                vec![Command::SelectNormal {
                    name: "bad".into(),
                    normal: [0., 0., 0.],
                    min_dot: 0.5,
                }],
                &mut exec,
            )
            .unwrap_err();
        assert!(matches!(err, DocumentError::Model(_)));
    }

    #[test]
    fn reference_output_fast_path_reuses_plan_evaluation_and_keeps_validation() {
        struct FastReferenceExecutor {
            planned_hits: usize,
            detailed_calls: usize,
            tamper_next_id: bool,
        }
        impl Executor for FastReferenceExecutor {
            fn backend_name(&self) -> &str {
                "test-fast-reference"
            }
            fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String> {
                mesh_model::evaluate_reference(plan).map_err(|e| e.to_string())
            }
            fn execute_detailed(
                &mut self,
                plan: &OperationPlan,
            ) -> std::result::Result<PolyMesh, ExecutionFailure> {
                self.detailed_calls += 1;
                mesh_model::evaluate_reference(plan).map_err(ExecutionFailure::Model)
            }
            fn accepts_reference_output(&self) -> bool {
                true
            }
            fn execute_planned(
                &mut self,
                plan: &OperationPlan,
                reference_output: Option<PolyMesh>,
            ) -> std::result::Result<PolyMesh, ExecutionFailure> {
                let mut mesh = match reference_output {
                    Some(out) => {
                        self.planned_hits += 1;
                        out
                    }
                    None => {
                        mesh_model::evaluate_reference(plan).map_err(ExecutionFailure::Model)?
                    }
                };
                if self.tamper_next_id {
                    mesh.next_id += 1;
                }
                Ok(mesh)
            }
        }

        struct StandardExecutor {
            detailed_calls: usize,
        }
        impl Executor for StandardExecutor {
            fn backend_name(&self) -> &str {
                "test-standard"
            }
            fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String> {
                mesh_model::evaluate_reference(plan).map_err(|e| e.to_string())
            }
            fn execute_detailed(
                &mut self,
                plan: &OperationPlan,
            ) -> std::result::Result<PolyMesh, ExecutionFailure> {
                self.detailed_calls += 1;
                mesh_model::evaluate_reference(plan).map_err(ExecutionFailure::Model)
            }
        }

        let mut fast = FastReferenceExecutor {
            planned_hits: 0,
            detailed_calls: 0,
            tamper_next_id: false,
        };
        let mut std_exec = StandardExecutor { detailed_calls: 0 };
        let mut fast_doc = Document::new(PolyMesh::default()).unwrap();
        let mut std_doc = Document::new(PolyMesh::default()).unwrap();

        let ops = vec![
            Command::from(Operation::Primitive(mesh_model::Primitive::Box {
                size: [2.; 3],
            })),
            Command::SelectNormal {
                name: "top".into(),
                normal: [0., 0., 1.],
                min_dot: 0.9,
            },
            Command::ApplyToSelection {
                name: "top".into(),
                operation: SelectionOperation::Extrude {
                    offset: [0., 0., 1.],
                },
                output_prefix: None,
            },
        ];
        fast_doc
            .apply_commands("build", ops.clone(), &mut fast)
            .unwrap();
        std_doc.apply_commands("build", ops, &mut std_exec).unwrap();

        assert_eq!(fast.planned_hits, 2);
        assert_eq!(fast.detailed_calls, 0);
        assert_eq!(std_exec.detailed_calls, 2);
        assert_eq!(fast_doc.mesh(), std_doc.mesh());

        // Tampered output from execute_planned must still be rejected.
        fast.tamper_next_id = true;
        let mut tampered_doc = Document::new(PolyMesh::default()).unwrap();
        let err = tampered_doc
            .apply(
                "tampered",
                vec![Operation::Primitive(mesh_model::Primitive::Box {
                    size: [1.; 3],
                })],
                &mut fast,
            )
            .unwrap_err();
        assert!(matches!(err, DocumentError::Invalid(_)), "got {err:?}");
    }

    #[test]
    fn geometry_unchanged_proof_reuse_enforces_attributes_geometry_changes_and_allow_self_intersections()
     {
        struct TamperExecutor {
            tamper_nan_uv: bool,
            tamper_vertex_ulp: bool,
        }
        impl Executor for TamperExecutor {
            fn backend_name(&self) -> &str {
                "test-tamper"
            }
            fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String> {
                mesh_model::evaluate_reference(plan).map_err(|e| e.to_string())
            }
            fn execute_detailed(
                &mut self,
                plan: &OperationPlan,
            ) -> std::result::Result<PolyMesh, ExecutionFailure> {
                let mut out =
                    mesh_model::evaluate_reference(plan).map_err(ExecutionFailure::Model)?;
                if self.tamper_nan_uv {
                    out.faces.values_mut().next().unwrap().corner_uvs[0][0] = f32::NAN;
                }
                if self.tamper_vertex_ulp {
                    let v = out.vertices.values_mut().next().unwrap();
                    v[0] = f32::from_bits(v[0].to_bits() + 1);
                }
                Ok(out)
            }
        }

        let mut exec = TamperExecutor {
            tamper_nan_uv: false,
            tamper_vertex_ulp: false,
        };
        let mut doc = Document::new(PolyMesh::default()).unwrap();
        doc.apply(
            "box",
            vec![Operation::Primitive(mesh_model::Primitive::Box {
                size: [2.; 3],
            })],
            &mut exec,
        )
        .unwrap();
        let all_faces: Vec<FaceId> = doc.mesh().faces.keys().copied().collect();
        let all_edges: Vec<EdgeId> = doc.mesh().edges.keys().copied().collect();

        // 1. Attribute-only ops succeed and preserve audited state.
        doc.apply(
            "attrs",
            vec![
                Operation::SetMaterial {
                    faces: all_faces.clone(),
                    material: 2,
                },
                Operation::SetFaceShading {
                    faces: all_faces.clone(),
                    shading: FaceShading::Smooth,
                },
                Operation::SetEdgeAttributes {
                    edges: all_edges.clone(),
                    seam: false,
                    crease: 0.5,
                },
                Operation::Game(mesh_model::game::GameOperation::Edit {
                    faces: all_faces.clone(),
                    edit: mesh_model::game::Edit::SmartUnwrapPack {
                        angle_limit_deg: 66.0,
                        margin: 0.02,
                        texel_density: None,
                        texture_size: 512,
                    },
                }),
            ],
            &mut exec,
        )
        .unwrap();
        assert!(doc.query_index.is_audited());

        // 2. Invalid attribute edits are still rejected (crease > 1.0, missing face, NaN UV).
        assert!(
            doc.apply(
                "bad-crease",
                vec![Operation::SetEdgeAttributes {
                    edges: vec![all_edges[0]],
                    seam: false,
                    crease: 1.5,
                }],
                &mut exec,
            )
            .is_err()
        );
        assert!(
            doc.apply(
                "missing-face",
                vec![Operation::SetMaterial {
                    faces: vec![FaceId(999_999)],
                    material: 1,
                }],
                &mut exec,
            )
            .is_err()
        );
        assert!(
            doc.apply(
                "nan-uv-op",
                vec![Operation::SetCornerUvs {
                    face: all_faces[0],
                    uvs: vec![[f32::NAN, 0.0]; doc.mesh().faces[&all_faces[0]].vertices.len()],
                }],
                &mut exec,
            )
            .is_err()
        );
        // Executor returning a NaN UV on unchanged geometry must still be rejected by post_validate.
        exec.tamper_nan_uv = true;
        assert!(
            doc.apply(
                "tampered-nan-uv",
                vec![Operation::SetMaterial {
                    faces: vec![all_faces[0]],
                    material: 3,
                }],
                &mut exec,
            )
            .is_err()
        );
        exec.tamper_nan_uv = false;

        // 3. Quad diagonal flip causing self-intersection must NOT skip full validation.
        let mut quad_mesh = mesh_model::obj::import_obj(
            "v 0 0 0\nv 2 0 0\nv 2 2 0\nv 0 2 0\nv 0.875 0.875 0.125\nv 1.5 0.875 0.125\nv 0.875 1.5 0.125\nf 1 2 3 4\nf 5 6 7\n",
            &mesh_model::obj::ImportOptions::default(),
            1,
        )
        .unwrap()
        .mesh;
        let qf = *quad_mesh.faces.keys().next().unwrap();
        let raised = quad_mesh.faces[&qf].vertices[2];
        quad_mesh.vertices.get_mut(&raised).unwrap()[2] = 1.0;
        quad_mesh.faces.get_mut(&qf).unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        let mut qdoc = Document::new(quad_mesh).unwrap();
        assert!(qdoc.query_index.is_audited());
        let diag_err = qdoc
            .apply(
                "flip-diag",
                vec![Operation::SetQuadDiagonal {
                    faces: vec![qf],
                    diagonal: Some(QuadDiagonal::OneThree),
                }],
                &mut exec,
            )
            .unwrap_err();
        assert!(
            matches!(
                diag_err,
                DocumentError::Operation {
                    source: mesh_model::ModelError::Intersection { .. },
                    ..
                }
            ),
            "expected intersection rejection on quad diagonal flip, got {diag_err:?}"
        );

        // 4. Moving a single vertex by 1 ULP into contact must NOT skip full validation.
        let mut ulp_mesh = mesh_model::obj::import_obj(
            "v 0 0 0\nv 2 0 0\nv 0 2 0\nv 0.5 0.5 1.0\nv 1.0 0.5 1.0\nv 0.5 1.0 1.0\nf 1 2 3\nf 4 5 6\n",
            &mesh_model::obj::ImportOptions::default(),
            1,
        )
        .unwrap()
        .mesh;
        let tip = ulp_mesh.faces.values().nth(1).unwrap().vertices[0];
        let tiny_above = f32::from_bits(1u32);
        ulp_mesh.vertices.get_mut(&tip).unwrap()[2] = tiny_above;
        let mut udoc = Document::new(ulp_mesh).unwrap();
        let ulp_err = udoc
            .apply(
                "ulp-touch",
                vec![Operation::SetVertexPositions {
                    updates: vec![mesh_model::VertexPositionUpdate {
                        vertex: tip,
                        position: [0.5, 0.5, 0.0],
                    }],
                    coordinate_bound: 100.0,
                    max_rounding_error: 1e-6,
                }],
                &mut exec,
            )
            .unwrap_err();
        assert!(
            matches!(
                ulp_err,
                DocumentError::Operation {
                    source: mesh_model::ModelError::Intersection { .. },
                    ..
                }
            ),
            "expected intersection rejection on 1-ULP vertex move, got {ulp_err:?}"
        );

        // 5. After LoadMesh { allow_self_intersections: true }, subsequent ops must NOT
        // falsely inherit audited = true and MUST reject the self-intersecting mesh.
        let mut crossing = PolyMesh {
            next_id: 1,
            ..PolyMesh::default()
        };
        let pts = [
            [0.0f32, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [0.0, 2.0, 0.0],
            [0.25, 0.25, -1.0],
            [0.75, 0.25, 1.0],
            [0.25, 0.75, 1.0],
        ];
        let mut vids = Vec::new();
        for p in pts {
            let v = VertexId(crossing.next_id);
            crossing.next_id += 1;
            crossing.vertices.insert(v, p);
            vids.push(v);
        }
        for tri in [[0, 1, 2], [3, 4, 5]] {
            let f = FaceId(crossing.next_id);
            crossing.next_id += 1;
            crossing.faces.insert(
                f,
                mesh_model::PolyFace {
                    quad_diagonal: None,
                    shading: FaceShading::Flat,
                    vertices: vec![vids[tri[0]], vids[tri[1]], vids[tri[2]]],
                    corner_uvs: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
                    material: 0,
                    hole_starts: vec![],
                    hole_names: vec![],
                },
            );
            for k in 0..3 {
                let a = vids[tri[k]];
                let b = vids[tri[(k + 1) % 3]];
                let e = EdgeId(crossing.next_id);
                crossing.next_id += 1;
                crossing.edges.insert(
                    e,
                    mesh_model::PolyEdge {
                        vertices: if a < b { [a, b] } else { [b, a] },
                        seam: false,
                        crease: 0.0,
                    },
                );
            }
        }
        let mut ldoc = Document::new(PolyMesh::default()).unwrap();
        ldoc.apply(
            "load-crossing",
            vec![Operation::Game(mesh_model::game::GameOperation::LoadMesh {
                mesh: Box::new(crossing),
                replace: true,
                allow_self_intersections: true,
            })],
            &mut exec,
        )
        .unwrap();
        assert!(!ldoc.query_index.is_audited());
        let first_face = *ldoc.mesh().faces.keys().next().unwrap();
        let after_load_err = ldoc
            .apply(
                "mat-after-crossing",
                vec![Operation::SetMaterial {
                    faces: vec![first_face],
                    material: 1,
                }],
                &mut exec,
            )
            .unwrap_err();
        assert!(
            matches!(
                after_load_err,
                DocumentError::Operation {
                    source: mesh_model::ModelError::Intersection { .. },
                    ..
                }
            ),
            "expected intersection rejection after allow_self_intersections LoadMesh, got {after_load_err:?}"
        );
    }
}
