#![forbid(unsafe_code)]
//! Explicit GPU-by-default, bounded JSON-lines modeling session and artifact demo.
use mesh_document::{
    Command as DocumentCommand, Document, Executor, PreparedTransaction, SelectionOperation,
};
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{Operation, OperationPlan, PolyMesh, Primitive};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{self, Write},
    path::{Path, PathBuf},
};
mod agent_api;
mod capabilities;
mod character;
mod compact_command_catalog;
mod compact_response;
pub mod compile_zone_cmd;
mod export_checks;
mod export_textures;
mod face_inspection;
mod inspect;
mod local_parts_session;
pub mod lookdev_cmd;
mod mcp;
mod operation_search;
mod precise_session;
pub mod preview_cmd;
mod protocol;
mod quality_export;
mod quality_verify;
pub mod refine_cmd;
pub mod remix_cmd;
mod section_inspection;
mod stream_json;
mod view_textures;
pub mod watch_cmd;
pub use mcp::live_server::LiveViewportServer;
pub use preview_cmd::{
    PreviewAssetSummary, PreviewPayload, PreviewSceneSummary, build_preview_payload_from_file,
    build_preview_payload_from_moldpack,
};
use protocol::{Request, diagnostic, read_request_into};
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const MAX_LINE: usize = 1024 * 1024;
const MAX_PENDING: usize = 32;
struct GpuBackend {
    context: GpuContext,
    executor: GpuModelExecutor,
}
enum Backend {
    Gpu(Box<GpuBackend>),
    Reference,
}
impl Backend {
    fn adapter_info(&self) -> Value {
        match self {
            Self::Gpu(g) => {
                let info = g.context.adapter_info();
                json!({"name":info.name,"backend":format!("{:?}",info.backend),"device_type":format!("{:?}",info.device_type),"driver":info.driver,"driver_info":info.driver_info})
            }
            Self::Reference => Value::Null,
        }
    }
    fn new(reference: bool) -> Result<Self> {
        if reference {
            return Ok(Self::Reference);
        }
        let context = GpuContext::new()?;
        let executor = GpuModelExecutor::new(&context)?;
        Ok(Self::Gpu(Box::new(GpuBackend { context, executor })))
    }
}
impl Executor for Backend {
    fn backend_name(&self) -> &str {
        match self {
            Self::Gpu(g) => g.executor.backend_name(),
            Self::Reference => "explicit-reference",
        }
    }
    fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        self.execute_detailed(plan).map_err(|e| e.to_string())
    }
    fn execute_detailed(
        &mut self,
        plan: &OperationPlan,
    ) -> std::result::Result<PolyMesh, mesh_document::ExecutionFailure> {
        use mesh_document::ExecutionFailure;
        match self {
            Self::Gpu(g) => g.executor.execute(&g.context, plan).map_err(|e| match e {
                mesh_gpu::GpuError::Model(source) => ExecutionFailure::Model(source),
                other => ExecutionFailure::Backend(other.to_string()),
            }),
            Self::Reference => {
                mesh_model::evaluate_reference(plan).map_err(ExecutionFailure::Model)
            }
        }
    }
    fn accepts_reference_output(&self) -> bool {
        matches!(self, Self::Reference)
    }
    fn execute_planned(
        &mut self,
        plan: &OperationPlan,
        reference_output: Option<PolyMesh>,
    ) -> std::result::Result<PolyMesh, mesh_document::ExecutionFailure> {
        match self {
            Self::Reference => {
                if let Some(mesh) = reference_output {
                    Ok(mesh)
                } else {
                    self.execute_detailed(plan)
                }
            }
            Self::Gpu(_) => self.execute_detailed(plan),
        }
    }
}
pub(crate) enum PendingEntry {
    Owned(PreparedTransaction),
    Variant {
        document: Box<Document>,
        prepared: PreparedTransaction,
    },
}

impl PendingEntry {
    fn prepared(&self) -> &PreparedTransaction {
        match self {
            Self::Owned(p) => p,
            Self::Variant { prepared, .. } => prepared,
        }
    }
    pub(crate) fn base_revision(&self) -> u64 {
        self.prepared().base_revision()
    }
    pub(crate) fn preview(&self) -> &mesh_document::Content {
        self.prepared().preview()
    }
    pub(crate) fn replayed(&self) -> bool {
        self.prepared().replayed()
    }
    pub(crate) fn goals(&self) -> Option<&mesh_document::guards::GuardReport> {
        self.prepared().goals()
    }
}

pub(crate) type SessionLod = mesh_document::DocumentLod;
pub(crate) type SessionCollider = mesh_document::DocumentCollider;

struct Session {
    asset: Option<mesh_document::local_parts::AssetDocument>,
    asset_pending: Option<(String, mesh_document::local_parts::PreparedAsset)>,
    asset_committed: BTreeMap<String, (String, Value)>,
    fit_job: Option<precise_session::FitJob>,
    next_fit_job: u64,
    #[cfg(test)]
    fit_checkpoint_hook: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
    precise: Option<mesh_document::precise::PreciseDocumentV1>,
    precise_pending: BTreeMap<String, mesh_document::precise::PrecisePreparedV1>,
    document: Document,
    backend: Backend,
    pending: BTreeMap<String, PendingEntry>,
    next_token: u64,
    asset_token_namespace: String,
    mcp_request_counter: u64,
    pub(crate) cached_scene: Option<mcp::tools::CachedScene>,
    pub(crate) cached_assembly: Option<mcp::tools::CachedAssembly>,
}

impl std::ops::Deref for Session {
    type Target = mesh_document::GameAssetState;

    fn deref(&self) -> &Self::Target {
        self.document.game_assets()
    }
}

impl Session {
    fn new(reference: bool) -> Result<Self> {
        let document = Document::new(PolyMesh::default())?;
        let asset_token_namespace = document.id().to_owned();
        Ok(Self {
            asset_token_namespace,
            asset: None,
            asset_pending: None,
            asset_committed: BTreeMap::new(),
            document,
            precise: None,
            fit_job: None,
            next_fit_job: 0,
            #[cfg(test)]
            fit_checkpoint_hook: None,
            precise_pending: BTreeMap::new(),
            backend: Backend::new(reference)?,
            pending: BTreeMap::new(),
            next_token: 0,
            mcp_request_counter: 0,
            cached_scene: None,
            cached_assembly: None,
        })
    }
    pub(crate) fn scene_graph(&self) -> &mesh_document::SceneGraph {
        self.document.scene_graph()
    }
    pub(crate) fn active_content_revision(&self) -> u64 {
        self.document.content_revision()
    }
    /// Atomically commit a `GameAssetState` update onto the ordinary document as a new revision,
    /// carrying forward fresh `source_revision` stamps for unchanged derived caches.
    pub(crate) fn commit_game_assets_update<F>(&mut self, update: F) -> Result<u64>
    where
        F: FnOnce(&mut mesh_document::GameAssetState, u64) -> Result<()>,
    {
        let prev_content_rev = self.document.content_revision();
        let next_rev = self.document.revision() + 1;
        let mut next = self.document.game_assets().clone();
        for lod in &mut next.lods {
            if lod.source_revision == prev_content_rev {
                lod.source_revision = next_rev;
            }
        }
        for col in &mut next.colliders {
            if col.source_revision == prev_content_rev {
                col.source_revision = next_rev;
            }
        }
        if let Some(skin) = next.character_skin.as_mut()
            && skin.binding.source_revision == prev_content_rev
        {
            skin.binding.source_revision = next_rev;
        }
        update(&mut next, next_rev)?;
        let req_id = self.next_mcp_request_id("game_assets");
        let receipt = self
            .document
            .apply_game_assets(req_id, next, &mut self.backend)?;
        Ok(receipt.revision)
    }
    /// Execute an ordinary `Apply` or `Prepare` command batch together with an atomic
    /// `GameAssetState` update inside the same revision (or staged private preview candidate).
    pub(crate) fn apply_or_prepare_commands_with_assets<F>(
        &mut self,
        request_id: String,
        expected_revision: u64,
        commands: Vec<DocumentCommand>,
        prepare_only: bool,
        detail: protocol::ResponseDetail,
        update_assets: F,
    ) -> Result<Value>
    where
        F: FnOnce(&mesh_model::PolyMesh, u64, &mut mesh_document::GameAssetState) -> Result<()>,
    {
        if self.asset.is_some() {
            return Err("asset document active; use explicit asset_* commands".into());
        }
        if self.precise.is_some() {
            return Err("precise document active; use explicit precise_* commands".into());
        }
        self.request_guard(expected_revision, &request_id, &commands)?;
        if prepare_only && self.pending.len() >= MAX_PENDING {
            return Err("pending preview capacity reached; commit or discard a preview".into());
        }
        let mut prepared =
            self.document
                .prepare_commands(request_id, commands, &mut self.backend)?;
        if !prepared.replayed() {
            let target_rev = self.document.revision() + 1;
            let mut next_assets = prepared.game_assets().clone();
            update_assets(&prepared.preview().mesh, target_rev, &mut next_assets)?;
            prepared.set_game_assets(next_assets);
        }
        if prepare_only {
            let token = self.allocate_pending_token(prepared.base_revision())?;
            if detail == protocol::ResponseDetail::Compact {
                let result = compact_response::prepare(&token, self.document.content(), &prepared);
                self.pending.insert(token, PendingEntry::Owned(prepared));
                return Ok(result);
            }
            let preview = inspect::mesh(&prepared.preview().mesh)?;
            let mut result = json!({
                "token": token,
                "base_revision": prepared.base_revision(),
                "replayed": prepared.replayed(),
                "outputs": prepared.preview().outputs,
                "program": prepared.preview().program.as_ref().map(|p| &p.definition),
                "provenance": prepared.provenance(),
                "goals": prepared.goals(),
                "difference": mesh_document::guards::difference(self.document.content(), prepared.preview(), 64),
            });
            result["preview"] = preview;
            self.pending.insert(token, PendingEntry::Owned(prepared));
            return Ok(result);
        }
        let receipt = self.document.commit(prepared)?;
        if detail == protocol::ResponseDetail::Compact {
            Ok(compact_response::commit(
                &receipt,
                self.document.revision(),
                Value::Null,
            ))
        } else {
            Ok(json!({
                "receipt": receipt,
                "current_revision": self.document.revision(),
            }))
        }
    }
    /// Preserves an active `character_skin` binding inside `assets` across pure attribute/UV/normal/material
    /// edits when vertex IDs, 3D positions (within `1e-12`), and face topology are completely unchanged.
    pub(crate) fn preserve_character_skin_in_assets(
        prev_mesh: &mesh_model::PolyMesh,
        new_mesh: &mesh_model::PolyMesh,
        new_rev: u64,
        assets: &mut mesh_document::GameAssetState,
    ) -> bool {
        let Some(skin) = assets.character_skin.as_ref() else {
            return false;
        };
        if prev_mesh.vertices.len() != new_mesh.vertices.len()
            || prev_mesh.faces.len() != new_mesh.faces.len()
        {
            return false;
        }
        let verts_identical = prev_mesh.vertices.iter().zip(new_mesh.vertices.iter()).all(
            |((old_id, old_p), (new_id, new_p))| {
                old_id == new_id
                    && (0..3).all(|k| (f64::from(old_p[k]) - f64::from(new_p[k])).abs() <= 1e-12)
            },
        );
        if !verts_identical {
            return false;
        }
        let faces_identical = prev_mesh.faces.iter().zip(new_mesh.faces.iter()).all(
            |((old_id, old_f), (new_id, new_f))| {
                old_id == new_id
                    && old_f.vertices == new_f.vertices
                    && old_f.hole_starts == new_f.hole_starts
            },
        );
        if !faces_identical {
            return false;
        }
        let rebound = mesh_model::spatial::with_intersection_audit_reuse(|| {
            mesh_model::spatial::remember_validated_mesh(prev_mesh);
            mesh_model::spatial::remember_validated_mesh(new_mesh);
            if skin.binding.source_revision == new_rev && prev_mesh == new_mesh {
                return mesh_model::character_skin::validate(new_mesh, new_rev, skin)
                    .ok()
                    .map(|()| None);
            }
            if mesh_model::character_skin::validate(prev_mesh, skin.binding.source_revision, skin)
                .is_err()
            {
                return None;
            }
            mesh_model::character_skin::rebind(new_mesh, new_rev, skin)
                .ok()
                .map(Some)
        });
        match rebound {
            Some(Some(updated)) => {
                assets.character_skin = Some(updated);
                true
            }
            Some(None) => true,
            None => false,
        }
    }
    /// Preserves an active `character_skin` binding across pure attribute/UV/normal/material
    /// metadata edits when vertex IDs, 3D positions (within `1e-12`), and face topology are
    /// completely unchanged. Returns `true` if a valid rig was preserved on the current revision.
    pub(crate) fn preserve_character_skin_if_geometry_unchanged(
        &mut self,
        prev_mesh: &mesh_model::PolyMesh,
    ) -> bool {
        if self.character_skin.is_none() {
            return false;
        }
        let new_mesh = self.document.mesh().clone();
        let mut next = self.document.game_assets().clone();
        let next_rev = self.document.revision() + 1;
        if !Self::preserve_character_skin_in_assets(prev_mesh, &new_mesh, next_rev, &mut next) {
            return false;
        }
        self.commit_game_assets_update(|assets, _| {
            assets.character_skin = next.character_skin;
            Ok(())
        })
        .is_ok()
    }
    fn session_mode(&self) -> &'static str {
        if self.asset.is_some() {
            "asset"
        } else if self.precise.is_some() {
            "precise"
        } else {
            "ordinary"
        }
    }
    pub(crate) fn active_document_id(&self) -> String {
        if let Some(asset) = &self.asset {
            asset.id().to_owned()
        } else if let Some(precise) = &self.precise {
            precise.id().to_owned()
        } else {
            self.document.id().to_owned()
        }
    }
    pub(crate) fn active_revision(&self) -> u64 {
        if let Some(asset) = &self.asset {
            asset.revision()
        } else if let Some(precise) = &self.precise {
            precise.revision()
        } else {
            self.document.revision()
        }
    }
    pub(crate) fn pending_tokens(&self) -> Vec<String> {
        let mut tokens: Vec<String> = self.pending.keys().cloned().collect();
        if let Some((token, _)) = &self.asset_pending {
            tokens.push(token.clone());
        }
        tokens.extend(self.precise_pending.keys().cloned());
        tokens
    }
    pub(crate) fn next_mcp_request_id(&mut self, prefix: &str) -> String {
        self.mcp_request_counter = self.mcp_request_counter.wrapping_add(1);
        format!("mcp-{prefix}-{}", self.mcp_request_counter)
    }
    pub(crate) fn allocate_pending_token(&mut self, base_revision: u64) -> Result<String> {
        let token = format!(
            "{}:{}:{}:{}",
            self.asset_token_namespace,
            self.document.id(),
            base_revision,
            self.next_token
        );
        self.next_token = self
            .next_token
            .checked_add(1)
            .ok_or("preview token counter exhausted")?;
        Ok(token)
    }
    fn guard(&self, expected: u64) -> Result<()> {
        if expected != self.document.revision() {
            return Err(mesh_document::DocumentError::Stale.into());
        }
        Ok(())
    }
    fn with_validated_mesh_reuse<T>(&self, f: impl FnOnce() -> Result<T>) -> Result<T> {
        mesh_model::spatial::with_intersection_audit_reuse(|| {
            mesh_model::spatial::remember_validated_mesh(self.document.mesh());
            f()
        })
    }
    fn request_guard(&self, expected: u64, id: &str, commands: &[DocumentCommand]) -> Result<()> {
        if expected == self.document.revision() {
            return Ok(());
        }
        if self.document.lookup_receipt(id, commands)?.is_some() {
            return Ok(());
        }
        self.guard(expected)
    }
    fn execute(&mut self, request: Request) -> Result<Value> {
        if let Request::VerifyExport { request } = request {
            return export_checks::execute(request);
        }
        let discovery = matches!(
            &request,
            Request::Capabilities { .. }
                | Request::Schema {}
                | Request::DescribeOperation { .. }
                | Request::DescribeTask { .. }
                | Request::SearchOperations { .. }
                | Request::DescribeCommand { .. }
        );
        if self.asset.is_some() && !local_parts_session::is_asset(&request) && !discovery {
            return Err("asset document active; use explicit asset_* commands".into());
        }
        if self.precise.is_some() && !precise_session::is_precise(&request) && !discovery {
            return Err("precise document active; use explicit precise_* commands".into());
        }
        if local_parts_session::is_asset(&request) {
            return local_parts_session::execute(self, request);
        }
        if precise_session::is_precise(&request) {
            return precise_session::execute(self, request);
        }
        Ok(match request {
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
            | Request::AssetRedo { .. } => unreachable!("handled above"),
            Request::PreciseBegin { .. }
            | Request::PreciseInspectFairing { .. }
            | Request::PreciseInspectSurfaceFit { .. }
            | Request::PreciseInspectSurfaceFitConflicts { .. }
            | Request::PreciseStartSurfaceFit { .. }
            | Request::PrecisePollSurfaceFit { .. }
            | Request::PreciseCancelSurfaceFit { .. }
            | Request::PreciseInspectInfluence { .. }
            | Request::PreciseInspect {}
            | Request::PreciseInspectSection { .. }
            | Request::PreciseInspectFeatures { .. }
            | Request::PreciseGetMesh {}
            | Request::PreciseExportGlb { .. }
            | Request::PreciseResolve { .. }
            | Request::PreciseApply { .. }
            | Request::PrecisePrepare { .. }
            | Request::PreciseCommit { .. }
            | Request::PreciseDiscard { .. }
            | Request::PreciseUndo { .. }
            | Request::PreciseRedo { .. }
            | Request::PreciseSave { .. }
            | Request::PreciseLoad { .. } => unreachable!("handled above"),
            Request::ResolveTarget {
                expected_revision,
                target,
            } => {
                self.guard(expected_revision)?;
                serde_json::to_value(self.document.resolve_target(&target)?)?
            }
            Request::Preflight {
                expected_revision,
                request,
            } => {
                self.guard(expected_revision)?;
                agent_api::preflight(&self.document, *request)?
            }
            Request::InspectFace {
                expected_document_id,
                expected_revision,
                token,
                target,
                max_corners,
            } => {
                if expected_document_id != self.document.id() {
                    return Err(mesh_document::DocumentError::Invalid(
                        "face inspection belongs to another document".into(),
                    )
                    .into());
                }
                self.guard(expected_revision)?;
                let content = match token.as_ref() {
                    Some(token) => {
                        let pending = self.pending.get(token).ok_or("unknown preview token")?;
                        self.guard(pending.base_revision())?;
                        pending.preview()
                    }
                    None => self.document.content(),
                };
                serde_json::to_value(face_inspection::inspect(
                    content,
                    &target,
                    max_corners,
                    self.document.id(),
                    self.document.revision(),
                    token.as_deref(),
                )?)?
            }
            Request::InspectSection {
                expected_revision,
                target,
                plane,
                token,
            } => {
                self.guard(expected_revision)?;
                let content = match token.as_ref() {
                    Some(token) => {
                        let pending = self.pending.get(token).ok_or("unknown preview token")?;
                        self.guard(pending.base_revision())?;
                        pending.preview()
                    }
                    None => self.document.content(),
                };
                serde_json::to_value(section_inspection::inspect(
                    content,
                    &target,
                    &plane,
                    self.document.id(),
                    self.document.revision(),
                    token.as_deref(),
                )?)?
            }
            Request::InspectRegion {
                expected_revision,
                target,
                detail_limit,
            } => {
                self.guard(expected_revision)?;
                agent_api::region(
                    self.document.content(),
                    &target,
                    detail_limit,
                    self.document.id(),
                    self.document.revision(),
                    "published",
                )?
            }
            Request::InspectPreview {
                token,
                target,
                detail_limit,
            } => {
                let p = self.pending.get(&token).ok_or("unknown preview token")?;
                self.guard(p.base_revision())?;
                let difference = match target.as_ref() {
                    Some(target) => mesh_document::guards::region_difference(
                        self.document.content(),
                        p.preview(),
                        target,
                        detail_limit,
                    )?,
                    None => mesh_document::guards::difference(
                        self.document.content(),
                        p.preview(),
                        detail_limit,
                    ),
                };
                let region = target
                    .as_ref()
                    .map(|t| {
                        agent_api::region(
                            p.preview(),
                            t,
                            detail_limit,
                            self.document.id(),
                            self.document.revision(),
                            "unpublished_candidate",
                        )
                    })
                    .transpose()?;
                json!({"base_revision":p.base_revision(),"entity_scope":"unpublished_candidate","replayed":p.replayed(),"difference":difference,"region":region,"goals":p.goals()})
            }
            Request::ViewPreview {
                compact_normals,
                token,
                path,
                overlays,
                materials,
            } => {
                let p = self.pending.get(&token).ok_or("unknown preview token")?;
                self.guard(p.base_revision())?;
                let overlay = agent_api::overlays(p.preview(), &overlays)?;
                inspect::write_mesh_view(
                    &p.preview().mesh,
                    self.document.id(),
                    p.base_revision(),
                    self.backend.backend_name(),
                    &path,
                    Some(overlay),
                    inspect::ViewOptions {
                        materials: &materials,
                        compact_normals,
                    },
                )?;
                json!({"path":path,"base_revision":p.base_revision(),"entity_scope":"unpublished_candidate"})
            }
            Request::SearchOperations { query, limit } => {
                let mut result = operation_search::search(&query, limit)?;
                result["session_mode"] = json!(self.session_mode());
                result["applicable"] = json!(self.asset.is_none() && self.precise.is_none());
                result
            }
            Request::DescribeTask { task } => {
                let mut description = agent_api::describe_task(&task)?;
                description["session_mode"] = json!(self.session_mode());
                description["applicable"] = json!(self.asset.is_none() && self.precise.is_none());
                description
            }
            Request::DescribeCommand {
                command_name,
                scope,
                detail,
            } => {
                let mut description = if detail == protocol::ResponseDetail::Compact {
                    agent_api::describe_command_compact(&command_name, scope)?
                } else {
                    match scope {
                        None => agent_api::describe_command(&command_name)?,
                        Some(scope) => {
                            agent_api::describe_command_scoped(&command_name, Some(scope))?
                        }
                    }
                };
                if description["scope"] == "transaction" {
                    description["applicable"] =
                        json!(self.precise.is_none() && self.asset.is_none());
                }
                if self.asset.is_some() {
                    let permitted = command_name.starts_with("asset_")
                        || matches!(
                            command_name.as_str(),
                            "capabilities"
                                | "schema"
                                | "describe_command"
                                | "describe_operation"
                                | "describe_task"
                                | "search_operations"
                                | "verify_export"
                        );
                    description["asset_scope"] = json!({"active":true,"permitted":permitted,"routing":"active assets accept explicit asset_* commands and discovery; use asset_preview for private validated candidates"});
                    if command_name.starts_with("asset_") {
                        description["execution"]["active"] = json!(true);
                    }
                }
                description
            }
            Request::Character {
                expected_revision,
                request,
            } => {
                self.guard(expected_revision)?;
                character::execute(self.document.mesh(), self.document.revision(), *request)?
            }
            Request::CharacterSurface {
                expected_revision,
                request,
            } => {
                self.guard(expected_revision)?;
                character::surface(&self.document, *request)?
            }
            Request::Query { query } => {
                let result = mesh_model::queries::evaluate(self.document.mesh(), &query)?;
                json!({"document_id":self.document.id(),"revision":self.document.revision(),"selection":result})
            }
            Request::VerifyExport { .. } => unreachable!("handled above"),
            Request::MeasureGeometry {
                expected_document_id,
                expected_revision,
                specification,
                metres_per_model_unit,
                sample_order,
            } => {
                if expected_document_id != self.document.id()
                    || expected_revision != self.document.revision()
                {
                    return Err("Measurement: snapshot belongs to another document/revision".into());
                }
                let snapshot = inspect::measurement_snapshot(&self.document)?;
                mesh_model::export_checks::measure(
                    &snapshot,
                    &specification,
                    metres_per_model_unit,
                    sample_order.as_ref(),
                    |query| {
                        let request = serde_json::from_value::<Request>(query)
                            .map_err(|error| error.to_string())?;
                        if !matches!(request, Request::RayCast { .. } | Request::Nearest { .. }) {
                            return Err("measurement query must be ray_cast or nearest".into());
                        }
                        self.execute(request).map_err(|error| error.to_string())
                    },
                )?
            }
            Request::RayCast { origin, direction } => {
                let index = self.document.spatial_index()?;
                json!({"document_id":self.document.id(),"revision":self.document.revision(),"hit":index.ray_cast(origin,direction)?})
            }
            Request::Nearest { point } => {
                let index = self.document.spatial_index()?;
                json!({"document_id":self.document.id(),"revision":self.document.revision(),"hit":index.nearest(point)?})
            }
            Request::Intersections {} => {
                let intersections = {
                    // Include a cold index build, as before; encode after timing.
                    let _timing = mesh_model::stage_timing::Stage::new("exact_intersections");
                    self.document.spatial_index()?.intersections()?
                };
                json!({"document_id":self.document.id(),"revision":self.document.revision(),"intersections":intersections})
            }
            Request::ImportObj {
                path,
                expected_revision,
                options,
            } => {
                self.guard(expected_revision)?;
                use std::io::Read;
                let mut text = String::new();
                std::fs::File::open(path)?
                    .take(16 * 1024 * 1024 + 1)
                    .read_to_string(&mut text)?;
                if text.len() > 16 * 1024 * 1024 {
                    return Err("OBJ exceeds 16 MiB input bound".into());
                }
                let imported = mesh_model::obj::import_obj(&text, &options, 1)?;
                let result = serde_json::to_value(&imported)?;
                let document = Document::new(imported.mesh)?;
                self.document = document;
                self.pending.clear();
                json!({"document_id":self.document.id(),"revision":self.document.revision(),"import":result})
            }
            Request::Schema {} => {
                let mut bundle = mesh_document::schema::bundle();
                bundle["schemas"]["quality_lod_export_options"] = serde_json::to_value(
                    schemars::schema_for!(mesh_model::game::derived::QualityLodExportOptions),
                )?;
                bundle["schemas"]["quality_lod_export_result"] = serde_json::to_value(
                    schemars::schema_for!(agent_api::QualityLodExportResponse),
                )?;
                bundle["schemas"]["quality_lod_export_verification"] = serde_json::to_value(
                    schemars::schema_for!(agent_api::QualityLodExportVerificationResponse),
                )?;
                bundle["schemas"]["quality_lod_pipeline_options"] = serde_json::to_value(
                    schemars::schema_for!(mesh_model::game::derived::QualityLodPipelineOptions),
                )?;
                bundle["schemas"]["quality_lod_pipeline_result"] = serde_json::to_value(
                    schemars::schema_for!(agent_api::QualityLodPipelineResponse),
                )?;
                bundle["schemas"]["triangle_quality_repair_options"] = serde_json::to_value(
                    schemars::schema_for!(mesh_model::game::derived::TriangleQualityRepairOptions),
                )?;
                bundle["schemas"]["triangle_quality_repair_result"] = serde_json::to_value(
                    schemars::schema_for!(agent_api::TriangleQualityRepairResponse),
                )?;
                bundle["schemas"]["quality_repair_options"] = serde_json::to_value(
                    schemars::schema_for!(mesh_model::game::derived::QualityRepairOptions),
                )?;
                bundle["schemas"]["quality_repair_result"] =
                    serde_json::to_value(schemars::schema_for!(agent_api::QualityRepairResponse))?;
                bundle["schemas"]["uv_quality_options"] = serde_json::to_value(
                    schemars::schema_for!(mesh_model::game::uv_quality::Options),
                )?;
                bundle["schemas"]["uv_quality_assessment"] = serde_json::to_value(
                    schemars::schema_for!(mesh_model::game::uv_quality::Assessment),
                )?;
                bundle["schemas"]["uv_quality_result"] =
                    serde_json::to_value(schemars::schema_for!(agent_api::UvQualityResponse))?;
                bundle["schemas"]["mesh_quality_options"] =
                    serde_json::to_value(schemars::schema_for!(mesh_model::quality::Options))?;
                bundle["schemas"]["mesh_quality_report"] =
                    serde_json::to_value(schemars::schema_for!(mesh_model::quality::Report))?;
                bundle["schemas"]["precise_mesh_v1"] = serde_json::to_value(
                    schemars::schema_for!(mesh_model::precise::PreciseMeshV1),
                )?;
                bundle["schemas"]["precise_content_v1"] = serde_json::to_value(
                    schemars::schema_for!(mesh_document::precise::PreciseContentV1),
                )?;
                bundle["schemas"]["precise_section_report"] = serde_json::to_value(
                    schemars::schema_for!(mesh_document::precise::SectionReport),
                )?;
                bundle["schemas"]["precise_feature_stack_report"] = serde_json::to_value(
                    schemars::schema_for!(precise_session::FeatureStackReport),
                )?;
                bundle["precise_contracts"]["feature_stack"] =
                    precise_session::feature_stack_metadata();
                bundle["schemas"]["request"] =
                    serde_json::to_value(schemars::schema_for!(Request))?;
                bundle
            }
            Request::Capabilities {
                detail: protocol::CapabilitiesDetail::Compact,
            } => capabilities::compact(self),
            Request::Capabilities {
                detail: protocol::CapabilitiesDetail::CoreV2,
            } => capabilities::core_v2(self),
            Request::Capabilities {
                detail: protocol::CapabilitiesDetail::Full,
            } => {
                if self.asset.is_some() {
                    local_parts_session::capabilities(self)
                } else {
                    let mut metadata = precise_session::capabilities(self);
                    metadata["local_parts"] = local_parts_session::metadata(false);
                    metadata
                }
            }
            Request::DescribeOperation { operation, detail } => {
                if self.asset.is_some() {
                    let mut description = if matches!(detail, protocol::ResponseDetail::Compact) {
                        agent_api::describe_operation_compact(&operation)?
                    } else {
                        mesh_document::schema::describe_operation(&operation)?
                    };
                    description["asset_scope"] = json!({"geometry":"ordinary_part_local","commands":"asset_apply define_part/edit_part","target_resolution":"asset_resolve_target requires explicit part; IDs belong to that part document"});
                    description
                } else {
                    if matches!(detail, protocol::ResponseDetail::Compact) {
                        if self.precise.is_some()
                            || operation.starts_with("precise_")
                            || operation == "subdivision_surface_fit"
                        {
                            agent_api::compact_description(precise_session::describe_operation(
                                self, &operation,
                            )?)
                        } else {
                            agent_api::describe_operation_compact(&operation)?
                        }
                    } else {
                        precise_session::describe_operation(self, &operation)?
                    }
                }
            }
            Request::InspectProgramProfile { program, name } => {
                json!({"published":false,"executor":"cpu_diagnostic","profile":name,
                    "report":program.inspect_profile(&name)?})
            }
            Request::InspectProgramOpenSection { program, name } => {
                json!({"published":false,"executor":"cpu_diagnostic","section":name,
                    "report":program.inspect_open_section(&name)?})
            }
            Request::InspectProgram {
                expected_document_id,
                expected_revision,
                detail,
            } => json!(compact_response::inspect_program(
                &self.document,
                &expected_document_id,
                expected_revision,
                detail,
            )?),
            Request::InspectDocumentPath {
                expected_document_id,
                expected_revision,
                name,
                distances,
                parameterization,
            } => {
                let report = self.document.inspect_document_path_with_parameterization(
                    &expected_document_id,
                    expected_revision,
                    &name,
                    &distances,
                    parameterization,
                )?;
                json!({"published":false,"executor":"cpu_diagnostic",
                    "document_id":self.document.id(),"revision":self.document.revision(),
                    "path":name,"report":report})
            }
            Request::InspectProgramPath {
                program,
                name,
                distances,
                parameterization,
            } => {
                json!({"published": false, "executor": "cpu_diagnostic", "path": name,
                    "report": program.inspect_path_with_parameterization(&name, &distances, parameterization)?})
            }
            Request::InspectProgramCurve { program, name } => {
                json!({"published": false, "executor": "cpu_diagnostic", "curve": name,
                    "report": program.inspect_curve(&name)?})
            }
            Request::Inspect { detail } => {
                if detail == protocol::ResponseDetail::Compact {
                    compact_response::status(&self.document)
                } else {
                    inspect::document(&self.document)?
                }
            }
            Request::InspectMeshQuality {
                expected_revision,
                reference,
                options,
            } => {
                self.guard(expected_revision)?;
                let report = self.with_validated_mesh_reuse(|| {
                    Ok(mesh_model::quality::inspect(
                        self.document.mesh(),
                        reference.as_ref(),
                        &options,
                    )?)
                })?;
                json!({"report":report,"document_id":self.document.id(),"revision":self.document.revision(),"executor":"cpu_diagnostic","read_only":true,"published":false})
            }
            Request::InspectAttributePreservation {
                expected_revision,
                reference,
                candidate,
                options,
                token,
            } => {
                self.guard(expected_revision)?;
                if candidate.is_some() && token.is_some() {
                    return Err("candidate and token are mutually exclusive".into());
                }
                let (candidate_mesh, candidate_scope, prevalidated) = if let Some(token) = &token {
                    let pending = self.pending.get(token).ok_or("unknown preview token")?;
                    self.guard(pending.base_revision())?;
                    (&pending.preview().mesh, "prepared", true)
                } else if let Some(candidate) = &candidate {
                    (candidate, "provided", false)
                } else {
                    (self.document.mesh(), "current_document", true)
                };
                let report = mesh_model::spatial::with_intersection_audit_reuse(|| {
                    if prevalidated {
                        mesh_model::spatial::remember_validated_mesh(candidate_mesh);
                    }
                    mesh_model::attribute_preservation::inspect(
                        &reference,
                        candidate_mesh,
                        &options,
                    )
                })?;
                json!({"report":report,"document_id":self.document.id(),"revision":self.document.revision(),"candidate_scope":candidate_scope,"token":token,"executor":"cpu_diagnostic","read_only":true,"published":false})
            }
            Request::History {} => {
                json!({"revision":self.document.revision(),"cursor":self.document.history_cursor(),"entries":self.document.history(),"can_undo":self.document.can_undo(),"can_redo":self.document.can_redo()})
            }
            Request::Apply {
                detail,
                request_id,
                expected_revision,
                commands,
            } => {
                self.request_guard(expected_revision, &request_id, &commands)?;
                let receipt =
                    self.document
                        .apply_commands(request_id, commands, &mut self.backend)?;
                if detail == protocol::ResponseDetail::Compact {
                    compact_response::commit(&receipt, self.document.revision(), Value::Null)
                } else {
                    json!({"receipt":receipt,"current_revision":self.document.revision()})
                }
            }
            Request::Prepare {
                detail,
                request_id,
                expected_revision,
                commands,
            } => {
                self.request_guard(expected_revision, &request_id, &commands)?;
                if self.pending.len() >= MAX_PENDING {
                    return Err(
                        "pending preview capacity reached; commit or discard a preview".into(),
                    );
                }
                let p = self
                    .document
                    .prepare_commands(request_id, commands, &mut self.backend)?;
                let token = self.allocate_pending_token(p.base_revision())?;
                if detail == protocol::ResponseDetail::Compact {
                    let result = compact_response::prepare(&token, self.document.content(), &p);
                    self.pending.insert(token, PendingEntry::Owned(p));
                    return Ok(result);
                }
                let preview = inspect::mesh(&p.preview().mesh)?;
                let mut result = json!({"token":token,"base_revision":p.base_revision(),"replayed":p.replayed(),"outputs":p.preview().outputs,"program":p.preview().program.as_ref().map(|p| &p.definition),"provenance":p.provenance(),"goals":p.goals(),"difference":mesh_document::guards::difference(self.document.content(),p.preview(),64)});
                result["preview"] = preview;
                self.pending.insert(token, PendingEntry::Owned(p));
                result
            }
            Request::Commit { token, detail } => {
                let entry = self.pending.remove(&token).ok_or("unknown preview token")?;
                let difference = (detail == protocol::ResponseDetail::Compact)
                    .then(|| compact_response::change(self.document.content(), entry.preview()));
                let receipt = match entry {
                    PendingEntry::Owned(p) => self.document.commit(p)?,
                    PendingEntry::Variant {
                        mut document,
                        prepared,
                    } => {
                        if document.id() != self.document.id()
                            || prepared.base_revision() != self.document.revision()
                        {
                            return Err(mesh_document::DocumentError::Stale.into());
                        }
                        let receipt = document.commit(prepared)?;
                        self.document = *document;
                        receipt
                    }
                };
                if let Some(difference) = difference {
                    compact_response::commit(&receipt, self.document.revision(), difference)
                } else {
                    json!({"receipt":receipt,"current_revision":self.document.revision()})
                }
            }
            Request::Discard { token } => {
                if self.pending.remove(&token).is_none() {
                    return Err("unknown preview token".into());
                }
                json!({"discarded":token,"revision":self.document.revision()})
            }
            Request::SelectNormal {
                request_id,
                expected_revision,
                name,
                normal,
                min_dot,
            } => {
                let commands = vec![DocumentCommand::SelectNormal {
                    name,
                    normal,
                    min_dot,
                }];
                self.request_guard(expected_revision, &request_id, &commands)?;
                let receipt =
                    self.document
                        .apply_commands(request_id, commands, &mut self.backend)?;
                json!({"receipt":receipt,"revision":self.document.revision()})
            }
            Request::Resolve { name } => {
                json!({"references":self.document.resolve_selection(&name)?,"revision":self.document.revision()})
            }
            Request::CheckRef { reference } => {
                json!({"entity":self.document.check_ref(&reference)?,"revision":self.document.revision()})
            }
            Request::Undo { expected_revision } => {
                self.guard(expected_revision)?;
                self.document.undo()?;
                inspect::document(&self.document)?
            }
            Request::Redo { expected_revision } => {
                self.guard(expected_revision)?;
                self.document.redo()?;
                inspect::document(&self.document)?
            }
            Request::Save { path } => {
                self.with_validated_mesh_reuse(|| {
                    self.document.save(&path)?;
                    Ok(())
                })?;
                json!({"saved":path,"document_id":self.document.id(),"revision":self.document.revision()})
            }
            Request::SaveCompact { path } => {
                self.with_validated_mesh_reuse(|| {
                    self.document.save_compact(&path)?;
                    Ok(())
                })?;
                json!({"saved":path,"document_id":self.document.id(),"revision":self.document.revision(),"encoding":"compact_json","history_policy":"full","historical_replay_retained":true})
            }
            Request::SaveWithDimensionTarget {
                path,
                expected_revision,
                target,
            } => {
                self.guard(expected_revision)?;
                self.with_validated_mesh_reuse(|| {
                    self.document
                        .save_with_dimension_target(&path, expected_revision, target)?;
                    Ok(())
                })?;
                json!({"saved":path,"document_id":self.document.id(),"revision":self.document.revision(),"encoding":"compact_json","history_policy":"full","historical_replay_retained":true})
            }
            Request::ReadDimensionTarget {} => {
                let attachment = self.document.dimension_target();
                json!({"document_id":self.document.id(),"revision":self.document.revision(),"target_revision":attachment.map(|v|v.revision),"target":attachment.map(|v|&v.target)})
            }
            Request::SaveCurrent { path } => {
                let report =
                    self.with_validated_mesh_reuse(|| Ok(self.document.save_current(&path)?))?;
                json!({"saved":path,"document_id":self.document.id(),"revision":self.document.revision(),"report":report})
            }
            Request::SaveBinary { path } => {
                let report =
                    self.with_validated_mesh_reuse(|| Ok(self.document.save_binary(&path)?))?;
                json!({"saved":path,"document_id":report.document_id,"revision":report.revision,"encoding":"binary_v3","format_version":3,"bytes":report.bytes,"unique_meshes":report.unique_meshes,"report":report})
            }
            Request::Load {
                path,
                expected_revision,
                detail,
            } => {
                self.guard(expected_revision)?;
                let loaded = Document::load(path)?;
                self.document = loaded;
                self.pending.clear();
                if detail == protocol::ResponseDetail::Compact {
                    compact_response::load(&self.document)
                } else {
                    inspect::document(&self.document)?
                }
            }
            Request::LoadBinary {
                path,
                expected_revision,
                detail,
            } => {
                self.guard(expected_revision)?;
                let loaded = Document::load_binary(&path)?;
                self.document = loaded;
                self.pending.clear();
                if detail == protocol::ResponseDetail::Compact {
                    compact_response::load(&self.document)
                } else {
                    inspect::document(&self.document)?
                }
            }
            Request::ExtractRegion { selection, cap } => {
                let faces = self.document.resolve_faces(&selection)?;
                json!({"mesh":mesh_model::game::extract(self.document.mesh(),&faces,cap)?,"document_id":self.document.id(),"revision":self.document.revision()})
            }
            Request::ProjectSurfacePath {
                selection,
                path,
                closed,
                direction,
                max_distance,
            } => {
                let faces = self.document.resolve_faces(&selection)?;
                json!({"path":mesh_model::surface_path::project_path(self.document.mesh(), &faces, &path, closed, direction, max_distance)?,"document_id":self.document.id(),"revision":self.document.revision()})
            }
            Request::InspectSurfaceAttachments { selection, params } => {
                let faces = self.document.resolve_faces(&selection)?;
                let contacts = mesh_model::surface_attach::inspect_contacts(
                    self.document.mesh(),
                    &faces,
                    &params,
                )?;
                let anchors = contacts
                    .samples
                    .iter()
                    .flatten()
                    .map(|h| {
                        std::array::from_fn::<_, 3, _>(|i| {
                            h.point[i] + f64::from(params.normal_offset) * h.normal[i]
                        })
                    })
                    .collect::<Vec<_>>();
                json!({"contacts":contacts,"anchors":anchors,"normal_offset":params.normal_offset,"coordinate_space":"document_model_units","document_id":self.document.id(),"revision":self.document.revision()})
            }
            Request::InspectFittedPanel {
                selection,
                target_selection,
                params,
            } => {
                let faces = self.document.resolve_faces(&selection)?;
                let target_faces = self.document.resolve_faces(&target_selection)?;
                json!({"fitted_panel":mesh_model::fitted_panel::inspect(self.document.mesh(),&faces,&target_faces,&params)?,"document_id":self.document.id(),"revision":self.document.revision()})
            }
            Request::InspectProjection {
                selection,
                points,
                projection,
                max_distance,
                normal_policy,
                ambiguity,
            } => {
                let faces = self.document.resolve_faces(&selection)?;
                let target = mesh_model::game::extract(
                    self.document.mesh(),
                    &faces,
                    mesh_model::game::RegionCap::Open,
                )?;
                json!({"projection":mesh_model::conform::inspect_projection(&target,&points,&projection,max_distance,normal_policy,ambiguity)?,"document_id":self.document.id(),"revision":self.document.revision()})
            }
            Request::InspectSurfaceSupport {
                target_selection,
                params,
            } => {
                let faces = self.document.resolve_faces(&target_selection)?;
                let report =
                    mesh_model::surface_support::inspect(self.document.mesh(), &faces, &params)?;
                json!({"report":report,"document_id":self.document.id(),"revision":self.document.revision()})
            }
            Request::AssessUvQuality {
                expected_revision,
                token,
                selection,
                options,
            } => {
                self.guard(expected_revision)?;
                let content = if let Some(token) = &token {
                    let pending = self.pending.get(token).ok_or("unknown preview token")?;
                    self.guard(pending.base_revision())?;
                    pending.preview()
                } else {
                    self.document.content()
                };
                let faces = content.resolve_faces(&selection)?;
                let report = mesh_model::spatial::with_intersection_audit_reuse(|| {
                    mesh_model::spatial::remember_validated_mesh(&content.mesh);
                    mesh_model::game::uv_quality::assess(&content.mesh, &faces, &options)
                })?;
                serde_json::to_value(agent_api::UvQualityResponse {
                    backend: "cpu-uv-quality".into(),
                    document_id: self.document.id().into(),
                    revision: self.document.revision(),
                    read_only: true,
                    document_changed: false,
                    candidate_scope: token.as_ref().map(|_| "prepared".into()),
                    token,
                    selection,
                    report,
                })?
            }
            Request::UvDiagnostics {
                selection,
                channel,
                texture_size,
            } => {
                let faces = self.document.resolve_faces(&selection)?;
                json!({"diagnostics":mesh_model::game::uv_diagnostics::inspect(self.document.mesh(),&faces,channel,texture_size)?,"document_id":self.document.id(),"revision":self.document.revision()})
            }
            Request::PoseAssembly {
                assembly,
                rig,
                values,
            } => {
                let base = assembly.resolve(&self.document)?;
                json!({"pose":mesh_model::articulated::pose(&base,&rig,&values)?,"document_id":self.document.id(),"revision":self.document.revision()})
            }
            Request::SampleAssemblyClip {
                assembly,
                rig,
                clip,
                time,
            } => {
                let base = assembly.resolve(&self.document)?;
                json!({"pose":mesh_model::articulated::sample_clip(&base,&rig,&clip,time)?,"document_id":self.document.id(),"revision":self.document.revision()})
            }
            Request::ExportArticulatedGlb {
                path,
                assembly,
                rig,
                values,
                options,
            } => {
                let base = assembly.resolve(&self.document)?;
                let bytes = mesh_model::game::assembly_export::glb_articulated(
                    &base, &rig, &values, &options,
                )?;
                std::fs::write(&path, bytes)?;
                json!({"path":path,"format":"glb","parts":base.parts.len(),"instances":base.instances.len(),"clips":rig.clips.len()})
            }
            Request::InspectAssemblyClearance { assembly, params } => {
                let output = assembly.resolve(&self.document)?;
                let report = mesh_model::assembly_clearance::inspect(&output, &params)?;
                json!({"report":report,"document_id":self.document.id(),"revision":self.document.revision()})
            }
            Request::Assemble { assembly } => {
                json!({"assembly":assembly.resolve(&self.document)?,"document_id":self.document.id(),"revision":self.document.revision()})
            }
            Request::ExportAssemblyGlb {
                path,
                assembly,
                options,
            } => {
                let output = assembly.resolve(&self.document)?;
                std::fs::write(
                    &path,
                    mesh_model::game::assembly_export::glb(&output, &options)?,
                )?;
                json!({"path":path,"format":"glb","parts":output.parts.len(),"instances":output.instances.len()})
            }
            Request::BuildCollision { spec } => {
                json!({"backend":"cpu-asset-derivation","collision":mesh_model::collision::build(&spec)?})
            }
            Request::CollisionRayCast {
                spec,
                origin,
                direction,
            } => {
                let output = mesh_model::collision::build(&spec)?;
                json!({"hit":mesh_model::collision::ray_cast(&output,origin,direction)?})
            }
            Request::ExportGlb { path, options } => {
                let bytes = self.with_validated_mesh_reuse(|| {
                    Ok(mesh_model::game::export::glb(
                        self.document.mesh(),
                        &options,
                    )?)
                })?;
                std::fs::write(&path, bytes)?;
                json!({"path":path,"format":"glb"})
            }
            Request::GetMesh {} => json!({"mesh":self.document.mesh()}),
            Request::ShadingFrames {} => {
                json!({"normals":mesh_model::shading::corner_normals(self.document.mesh())?, "tangents":mesh_model::game::export::tangents(self.document.mesh())?, "triangle_faces":mesh_model::triangulate(self.document.mesh())?.triangle_faces})
            }
            Request::ExportQualityLod {
                texture_files,
                expected_revision,
                path,
                options,
            } => {
                self.guard(expected_revision)?;
                let textures = export_textures::load(&texture_files)?;
                let result = mesh_model::game::derived::export_quality_lod_with_textures(
                    self.document.mesh(),
                    &options,
                    &textures,
                )?;
                let bytes_written = if result.ready {
                    let bytes = result.bytes.as_deref().ok_or("ready export has no bytes")?;
                    quality_export::write_new(Path::new(&path), bytes)?;
                    bytes.len()
                } else {
                    0
                };
                serde_json::to_value(agent_api::QualityLodExportResponse {
                    backend: "cpu-asset-derivation".into(),
                    document_id: self.document.id().into(),
                    revision: self.document.revision(),
                    document_changed: false,
                    exported: result.ready,
                    path: result.ready.then_some(path),
                    bytes_written,
                    result,
                })?
            }
            Request::VerifyQualityLodExport {
                texture_files,
                expected_revision,
                path,
                options,
            } => {
                self.guard(expected_revision)?;
                let bytes = quality_verify::load(Path::new(&path))?;
                let textures = export_textures::load(&texture_files)?;
                let result = mesh_model::game::derived::verify_quality_lod_export(
                    self.document.mesh(),
                    &options,
                    &bytes,
                    &textures,
                )?;
                serde_json::to_value(agent_api::QualityLodExportVerificationResponse {
                    backend: "cpu-asset-derivation".into(),
                    document_id: self.document.id().into(),
                    revision: self.document.revision(),
                    document_changed: false,
                    read_only: true,
                    verified: result.verified,
                    path,
                    bytes_read: bytes.len(),
                    result,
                })?
            }
            Request::DeriveQualityLod {
                expected_revision,
                options,
            } => {
                self.guard(expected_revision)?;
                let result =
                    mesh_model::game::derived::derive_quality_lod(self.document.mesh(), &options)?;
                serde_json::to_value(agent_api::QualityLodPipelineResponse {
                    backend: "cpu-asset-derivation".into(),
                    document_id: self.document.id().into(),
                    revision: self.document.revision(),
                    read_only: true,
                    published: false,
                    result,
                })?
            }
            Request::RepairTriangleQuality {
                expected_revision,
                options,
            } => {
                self.guard(expected_revision)?;
                let result = mesh_model::game::derived::repair_triangle_quality(
                    self.document.mesh(),
                    &options,
                )?;
                serde_json::to_value(agent_api::TriangleQualityRepairResponse {
                    backend: "cpu-asset-derivation".into(),
                    document_id: self.document.id().into(),
                    revision: self.document.revision(),
                    read_only: true,
                    published: false,
                    result,
                })?
            }
            Request::RepairMeshQuality {
                expected_revision,
                options,
            } => {
                self.guard(expected_revision)?;
                let derived =
                    mesh_model::game::derived::repair_mesh_quality(self.document.mesh(), &options)?;
                serde_json::to_value(agent_api::quality_repair_response(&self.document, derived))?
            }
            Request::InspectLodFeasibility {
                targets,
                method,
                max_error,
            } => {
                let report = self.with_validated_mesh_reuse(|| {
                    Ok(
                        mesh_model::game::derived::inspect_lod_feasibility_with_max_error(
                            self.document.mesh(),
                            &targets,
                            method,
                            max_error,
                        )?,
                    )
                })?;
                json!({"backend":"cpu-asset-derivation", "document_id":self.document.id(), "revision":self.document.revision(), "report":report})
            }
            Request::GenerateLods {
                targets,
                max_error,
                options,
                assessment,
            } => {
                if let Some(assessment) = assessment {
                    let options = options.unwrap_or_default();
                    // Inspect the immutable source before any reduction work. A
                    // conservative feasibility warning does not skip derivation.
                    let feasibility = mesh_model::game::derived::inspect_lod_feasibility(
                        self.document.mesh(),
                        &targets,
                        options.method,
                    )?;
                    let lods = mesh_model::game::derived::lod_chain_with_options(
                        self.document.mesh(),
                        &targets,
                        max_error,
                        &options,
                    )?;
                    let assessments = mesh_model::game::derived::assess_lods(
                        self.document.mesh(),
                        &lods,
                        &assessment,
                    )?;
                    json!({"backend":"cpu-asset-derivation", "document_id":self.document.id(), "revision":self.document.revision(), "error_semantics":"maximum_original_cluster_vertex_displacement_not_surface_distance", "lods":lods, "feasibility":feasibility, "assessments":assessments})
                } else if let Some(options) = options {
                    json!({"backend":"cpu-asset-derivation", "error_semantics":"maximum_original_cluster_vertex_displacement_not_surface_distance", "lods":mesh_model::game::derived::lod_chain_with_options(self.document.mesh(), &targets, max_error, &options)?})
                } else {
                    json!({"backend":"cpu-asset-derivation", "lods":mesh_model::game::derived::lod_chain(self.document.mesh(), &targets, max_error)?})
                }
            }
            Request::CollisionProxies { min_thickness } => {
                json!({"backend":"cpu-asset-derivation", "kind":"component_aabb", "meshes":mesh_model::game::derived::collision_boxes(self.document.mesh(), min_thickness)?})
            }
            Request::ExportObj {
                path,
                triangulated,
                units,
                metres_per_model_unit,
            } => {
                self.with_validated_mesh_reuse(|| {
                    inspect::write_obj_with_options(
                        self.document.mesh(),
                        &path,
                        triangulated,
                        units,
                        metres_per_model_unit,
                    )
                })?;
                if !triangulated && matches!(units, protocol::ObjUnits::Model) {
                    json!({"exported":path,"revision":self.document.revision()})
                } else {
                    json!({"exported":path,"revision":self.document.revision(),"triangulated":triangulated,"units":units,"metres_per_model_unit":metres_per_model_unit})
                }
            }
            Request::View {
                path,
                materials,
                compact_normals,
            } => {
                inspect::write_mesh_view(
                    self.document.mesh(),
                    self.document.id(),
                    self.document.revision(),
                    self.backend.backend_name(),
                    &path,
                    None,
                    inspect::ViewOptions {
                        materials: &materials,
                        compact_normals,
                    },
                )?;
                json!({"viewer":path,"revision":self.document.revision()})
            }
        })
    }
    fn execute_to_writer(&mut self, request: Request, out: &mut impl Write) -> Result<()> {
        match request {
            Request::GetMesh {} if self.asset.is_none() && self.precise.is_none() => {
                stream_json::write_get_mesh_response(out, self.document.mesh())
            }
            Request::AssetGetMesh { part } if self.asset.is_some() => {
                let asset = self.asset.as_ref().expect("checked active asset");
                let document = asset.part(&part)?;
                let triangles = mesh_model::triangulate(document.mesh())?;
                stream_json::write_asset_get_mesh_response(
                    out,
                    asset.id(),
                    asset.revision(),
                    &part,
                    document.id(),
                    document.revision(),
                    document.mesh(),
                    &triangles,
                )
            }
            Request::PreciseGetMesh {} if self.precise.is_some() => {
                let doc = self.precise.as_ref().expect("checked active precise");
                stream_json::write_precise_get_mesh_response(
                    out,
                    &doc.content().mesh,
                    doc.revision(),
                )
            }
            other => {
                let value = self.execute(other)?;
                let response = protocol::success_response(value);
                serde_json::to_writer(&mut *out, &response)?;
                out.write_all(b"\n")?;
                Ok(())
            }
        }
    }
}
#[derive(serde::Deserialize)]
struct CommandTag<'a> {
    #[serde(borrow)]
    command: std::borrow::Cow<'a, str>,
}

fn is_lossless_command(command: &str) -> bool {
    matches!(
        command,
        "verify_export"
            | "measure_geometry"
            | "repair_mesh_quality"
            | "repair_triangle_quality"
            | "export_quality_lod"
            | "verify_quality_lod_export"
            | "derive_quality_lod"
    )
}

pub(crate) fn parse_session_request(line: &[u8]) -> Result<Request> {
    if let Ok(tag) = serde_json::from_slice::<CommandTag<'_>>(line)
        && is_lossless_command(tag.command.as_ref())
    {
        let checked =
            mesh_model::export_checks::json_input::parse_lossless(std::str::from_utf8(line)?)?;
        return Ok(serde_json::from_value(checked)?);
    }
    Ok(serde_json::from_slice(line)?)
}
#[inline(never)]
fn execute_line_to_writer(session: &mut Session, line: &[u8], out: &mut impl Write) -> Result<()> {
    let request = parse_session_request(line)?;
    session.execute_to_writer(request, out)
}

fn run(reference: bool) -> Result<()> {
    let mut session = Box::new(Session::new(reference)?);
    let stdin = io::stdin();
    let mut input = stdin.lock();
    let stdout = io::stdout();
    let mut output = io::BufWriter::with_capacity(64 * 1024, stdout.lock());
    let mut line = Vec::with_capacity(4096);
    while let Some(oversized) = read_request_into(&mut input, &mut line)? {
        if !oversized && line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let result: Result<()> = if oversized {
            Err("request exceeds 1 MiB; line drained".into())
        } else {
            execute_line_to_writer(&mut session, &line, &mut output)
        };
        if let Err(e) = result {
            let value = json!({"ok":false,"error":e.to_string(),"diagnostic":diagnostic(e.as_ref()),"revision":session.active_revision()});
            serde_json::to_writer(&mut output, &value)?;
            output.write_all(b"\n")?;
        }
        output.flush()?;
    }
    Ok(())
}
fn demo(out: &Path, reference: bool) -> Result<Value> {
    std::fs::create_dir_all(out)?;
    let mut session = Session::new(reference)?;
    let backend = session.backend.backend_name().to_owned();
    session.document.apply(
        "demo-box",
        vec![Operation::Primitive(Primitive::Box { size: [2.; 3] })],
        &mut session.backend,
    )?;
    let top = inspect::normal_faces(session.document.mesh(), [0., 0., 1.], 0.999)?;
    if top.len() != 1 {
        return Err("demo expected one upward-facing box polygon".into());
    }
    session.document.apply_commands(
        "demo-select-top",
        vec![DocumentCommand::SetSelection {
            name: "top".into(),
            selection: mesh_document::Selection::faces(top),
        }],
        &mut session.backend,
    )?;
    let before = session.document.content().clone();
    let stale = session.document.resolve_selection("top")?[0].clone();
    let receipt = session.document.apply_commands(
        "demo-extrude-inset",
        vec![
            DocumentCommand::ApplyToSelection {
                name: "$top".into(),
                operation: SelectionOperation::Extrude {
                    offset: [0., 0., 1.],
                },
                output_prefix: Some("extrusion".into()),
            },
            DocumentCommand::ApplyToSelection {
                name: "$extrusion.cap".into(),
                operation: SelectionOperation::Inset { distance: 0.25 },
                output_prefix: Some("detail".into()),
            },
            DocumentCommand::SelectOutput {
                name: "cap".into(),
                role: "detail.cap".into(),
            },
        ],
        &mut session.backend,
    )?;
    let final_content = session.document.content().clone();
    let final_revision = session.document.revision();
    let face = session.document.resolve_faces("cap")?[0];
    let rejection = session
        .document
        .apply(
            "demo-reject",
            vec![Operation::Inset {
                face,
                distance: 10.,
            }],
            &mut session.backend,
        )
        .err()
        .ok_or("invalid inset unexpectedly accepted")?;
    if session.document.content() != &final_content || session.document.revision() != final_revision
    {
        return Err("rejected operation changed published document".into());
    }
    session.document.undo()?;
    if session.document.content() != &before {
        return Err("undo failed to restore box".into());
    }
    session.document.redo()?;
    if session.document.content() != &final_content {
        return Err("redo failed to restore final mesh".into());
    }
    let stale_rejected = session.document.check_ref(&stale).is_err();
    if !stale_rejected {
        return Err("stale revision reference accepted".into());
    }
    let checkpoint = out.join("document.json");
    session.document.save(&checkpoint)?;
    let reopened = Document::load(&checkpoint)?;
    if reopened.content() != session.document.content()
        || reopened.history() != session.document.history()
        || reopened.history_cursor() != session.document.history_cursor()
        || reopened.next_id() != session.document.next_id()
    {
        return Err("save/reopen changed document/history/allocator".into());
    }
    let mesh_report = inspect::mesh(reopened.mesh())?;
    let volume = mesh_report
        .get("signed_volume")
        .and_then(Value::as_f64)
        .ok_or("inspection did not report signed_volume")?;
    if (volume - 12.).abs() > 1e-5 {
        return Err(format!("demo analytic volume mismatch: {volume}, expected 12").into());
    }
    inspect::write_obj(reopened.mesh(), &out.join("model.obj"))?;
    inspect::write_view(&reopened, &backend, &out.join("viewer.html"))?;
    let report = json!({"ok":true,"backend":backend,"reference_explicit":reference,"document":inspect::document(&reopened)?,"operation_receipt":receipt,"rejected_operation":rejection.to_string(),"rejection_atomic":true,"undo_redo_verified":true,"stale_reference_rejected":stale_rejected,"save_reopen_verified":true,"analytic_volume_expected":12.,"signed_volume":volume,"artifacts":{"document":checkpoint,"obj":out.join("model.obj"),"viewer":out.join("viewer.html")}});
    std::fs::write(
        out.join("report.json"),
        serde_json::to_string_pretty(&report)?,
    )?;
    Ok(report)
}
fn usage() -> &'static str {
    "usage: mesh-cli run [--reference]\n       mesh-cli mcp [--reference] [--live-preview PATH] [--live-port PORT]\n       mesh-cli preview <PATH> [--port PORT] [--bind ADDR] [--no-open] [--dump-summary]\n       mesh-cli compile-zone <MANIFEST.json> --out <ZONE.moldpack> [--report <REPORT.json>]\n       mesh-cli watch <ZONE_JSON> --out <OUT.moldpack> [--interval-ms 250] [--notify-port <PORT>] [--once]\n       mesh-cli remix <INPUT.glb|obj|stl|3mf> --out <OUT.moldpack|glb> [OPTIONS]\n       mesh-cli lookdev <RENDER_OR_GLB> --reference <REF.png> [--palette-k 5] [--out-report <JSON>]\n       mesh-cli refine <INPUT_GLB> --reference <REF.png> --out <OUT_GLB> [--max-iters N] [--target-score F] [--gpu]\n       mesh-cli demo --out DIRECTORY [--reference]"
}
const HELP: &str = "\
Mold — exact 3D modeling kernel (mold / mesh-cli)

Run an ordinary JSONL session, MCP server, Studio 3.0 previewer, or Zone Compiler:
  mold verify-export                  Read one bounded artifact-check JSON request (CPU)
  mold run [--reference]              Read one request per line on stdin
  mold mcp [--reference] [--live-preview PATH] [--live-port PORT]
                                      Run MCP stdio JSON-RPC 2.0 server (optional live HTML / HTTP+SSE viewport)
  mold preview <PATH> [--port PORT] [--bind ADDR] [--no-open] [--dump-summary]
                                      Inspect a .moldpack or .glb file in Mold • Studio 3.0
  mold compile-zone <MANIFEST.json> --out <ZONE.moldpack> [--report <REPORT.json>]
                                      Compile a declarative ZoneManifest JSON into a validated MOLDPAK1
  mold watch <ZONE_JSON> --out <OUT.moldpack> [--interval-ms 250] [--notify-port <PORT>] [--once]
                                      Watch a ZoneManifest JSON and hot-reload .moldpack + .reload.json (+ optional HTTP/SSE)
  mold remix <INPUT.glb|obj|stl|3mf> --out <OUT.moldpack|glb> [OPTIONS]
                                      One-command ingest & game-ready remix pipeline (repair/UV/bake/rig/LOD/VHACD/BC7)
  mold lookdev <RENDER_OR_GLB> --reference <REF.png> [--palette-k 5] [--out-report <JSON>]
                                      Score a render or 3D asset against 2D concept art & extract ColorRamp palettes
  mold refine <INPUT_GLB> --reference <REF.png> --out <OUT_GLB> [--max-iters N] [--target-score F] [--gpu]
                                      Closed-loop lookdev & readability refinement against a reference PNG
  mold demo --out DIR [--reference]
  GPU is the default. --reference selects the CPU reference executor.
  (mesh-cli is also installed as a backwards-compatible binary alias.)

In a session, use capabilities for available operations, describe_operation
for geometry and describe_command for request envelopes.

Use the optional Python SDK to build from contours, sections or dimensions.
List drawing constructors and their edits from either SDK layout:
  PYTHONPATH=sdk/python python3 -m mesh describe-drawing   # repository
  PYTHONPATH=sdk python3 -m mesh describe-drawing          # standalone bundle
With the same PYTHONPATH, add a drawing kind for its fields and example.
Use python3 -m mesh compare-revisions --help to inspect a saved edit.";

fn run_with_stack(f: impl FnOnce() -> Result<()> + Send + 'static) -> Result<()> {
    let handle = std::thread::Builder::new()
        .name("mesh-cli-session".into())
        .stack_size(8 * 1024 * 1024)
        .spawn(move || f().map_err(|e| e.to_string()))?;
    match handle.join() {
        Ok(Ok(())) => Ok(()),
        Ok(Err(msg)) => Err(msg.into()),
        Err(payload) => std::panic::resume_unwind(payload),
    }
}

fn entry() -> Result<()> {
    let mut args = std::env::args().skip(1).peekable();
    let command = args.next().ok_or(usage())?;
    if matches!(command.as_str(), "--help" | "-h" | "help") && args.len() == 0 {
        println!("{HELP}");
        return Ok(());
    }
    if matches!(command.as_str(), "run" | "mcp" | "demo" | "preview")
        && args.len() == 1
        && matches!(args.peek().map(String::as_str), Some("--help" | "-h"))
    {
        println!("{HELP}");
        return Ok(());
    }
    if command == "preview" {
        return preview_cmd::run_cli(args);
    }
    if command == "compile-zone" {
        return compile_zone_cmd::run_cli(args);
    }
    if command == "watch" {
        return watch_cmd::run_cli(args);
    }
    if command == "remix" {
        return remix_cmd::run_cli(args);
    }
    if command == "lookdev" {
        return lookdev_cmd::run_cli(args);
    }
    if command == "refine" {
        return refine_cmd::run_cli(args);
    }
    if command == "verify-export" && args.len() == 0 {
        return export_checks::standalone();
    }
    let mut reference = false;
    let mut out = None;
    let mut live_preview = None;
    let mut live_port = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--reference" if !reference => reference = true,
            "--out" if out.is_none() => out = Some(PathBuf::from(args.next().ok_or(usage())?)),
            "--live-preview" if live_preview.is_none() => {
                live_preview = Some(PathBuf::from(args.next().ok_or(usage())?))
            }
            "--live-port" if live_port.is_none() => {
                let raw = args.next().ok_or(usage())?;
                live_port = Some(raw.parse::<u16>().map_err(|_| usage())?);
            }
            _ => return Err(usage().into()),
        }
    }
    match command.as_str() {
        "run" if out.is_none() && live_preview.is_none() && live_port.is_none() => {
            run_with_stack(move || run(reference))
        }
        "mcp" if out.is_none() => {
            run_with_stack(move || mcp::run(reference, live_preview, live_port))
        }
        "demo" if live_preview.is_none() && live_port.is_none() => {
            let out = out.ok_or(usage())?;
            println!("{}", serde_json::to_string_pretty(&demo(&out, reference)?)?);
            Ok(())
        }
        _ => Err(usage().into()),
    }
}
pub fn main() {
    if let Err(error) = entry() {
        eprintln!("{error}");
        let code = if error.to_string().starts_with("usage:") {
            2
        } else {
            1
        };
        std::process::exit(code)
    }
}

#[cfg(test)]
mod resource_discovery_tests {
    use super::*;
    #[test]
    fn connected_surface_discovery_examples_and_quad_policy() {
        let mut session = Session::new(true).unwrap();
        for kind in ["variable_open_sweep", "attached_chain_loft"] {
            let report = session
                .execute(Request::DescribeOperation {
                    operation: kind.into(),
                    detail: Default::default(),
                })
                .unwrap();
            let operation: mesh_model::Operation =
                serde_json::from_value(report["contract"]["example"].clone()).unwrap();
            if kind == "variable_open_sweep" {
                let plan = mesh_model::plan(&mesh_model::PolyMesh::default(), &operation).unwrap();
                let mesh = mesh_model::evaluate_reference(&plan).unwrap();
                assert!(!mesh.faces.is_empty());
                assert!(mesh.faces.values().all(|f| f.vertices.len() == 4));
                for role in ["left", "right", "start", "end"] {
                    assert!(!plan.edge_roles[role].is_empty());
                }
            }
        }
        let report = session
            .execute(Request::DescribeOperation {
                operation: "variable_open_sweep_resources".into(),
                detail: Default::default(),
            })
            .unwrap();
        assert!(report["schemas"]["operation"].is_null());
        assert_eq!(
            report["schemas"]["program_action"]["properties"]["kind"]["const"],
            "variable_open_sweep_resources"
        );
        serde_json::from_value::<mesh_document::program::Action>(
            report["examples"]["program_action"].clone(),
        )
        .unwrap();
        for kind in ["two_rail_sweep", "open_section_sweep"] {
            let report = session
                .execute(Request::DescribeOperation {
                    operation: kind.into(),
                    detail: Default::default(),
                })
                .unwrap();
            let mut wire = report["contract"]["example"].clone();
            wire["parameters"]["params"]["topology"] = json!("quads");
            let operation = serde_json::from_value(wire).unwrap();
            let plan = mesh_model::plan(&mesh_model::PolyMesh::default(), &operation).unwrap();
            let mesh = mesh_model::evaluate_reference(&plan).unwrap();
            assert!(mesh.faces.values().all(|f| f.vertices.len() == 4
                && f.quad_diagonal == Some(mesh_model::QuadDiagonal::ZeroTwo)));
        }
    }

    #[test]
    fn rail_surface_discovery_inspection_and_standalone_examples() {
        let mut session = Session::new(true).unwrap();
        let original = session.document.to_json().unwrap();
        let contracts = mesh_document::schema::program_resource_contracts();
        let program: mesh_document::program::Program = serde_json::from_value(json!({
            "version":1,"parameters":{},"steps":[
                {"name":"section","action":contracts["define_profile"]["example"]},
                {"name":"matched","action":contracts["resample_profile"]["example"]},
                {"name":"gutter","action":contracts["define_open_section"]["example"]}
            ]
        }))
        .unwrap();
        for (name, count) in [("section", 4), ("matched", 8)] {
            let r = session
                .execute(Request::InspectProgramProfile {
                    program: program.clone(),
                    name: name.into(),
                })
                .unwrap();
            assert_eq!(r["published"], false);
            assert_eq!(r["executor"], "cpu_diagnostic");
            assert_eq!(
                r["report"]["loops"][0]["points"].as_array().unwrap().len(),
                count
            );
        }
        let r = session
            .execute(Request::InspectProgramOpenSection {
                program: program.clone(),
                name: "gutter".into(),
            })
            .unwrap();
        assert_eq!(r["report"].as_array().unwrap().len(), 4);
        assert!(
            session
                .execute(Request::InspectProgramProfile {
                    program,
                    name: "gutter".into()
                })
                .is_err()
        );
        assert_eq!(session.document.to_json().unwrap(), original);
        for name in ["inspect_program_profile", "inspect_program_open_section"] {
            assert_eq!(
                agent_api::describe_command(name).unwrap()["payload_field"],
                "report"
            );
        }
        for kind in [
            "resample_profile",
            "define_open_section",
            "profile_transition_resources",
            "path_loft_resources",
            "two_rail_sweep_resources",
            "open_section_sweep_resources",
        ] {
            let r = session
                .execute(Request::DescribeOperation {
                    operation: kind.into(),
                    detail: Default::default(),
                })
                .unwrap();
            assert_eq!(r["preflight_supported"], false);
            assert!(r["schemas"]["operation"].is_null());
            assert_eq!(
                r["schemas"]["program_action"]["properties"]["kind"]["const"],
                kind
            );
            serde_json::from_value::<mesh_document::program::Action>(
                r["examples"]["program_action"].clone(),
            )
            .unwrap();
        }
        for kind in [
            "profile_transition",
            "path_loft",
            "two_rail_sweep",
            "open_section_sweep",
        ] {
            let r = session
                .execute(Request::DescribeOperation {
                    operation: kind.into(),
                    detail: Default::default(),
                })
                .unwrap();
            let operation =
                serde_json::from_value::<mesh_model::Operation>(r["contract"]["example"].clone())
                    .unwrap();
            let plan = mesh_model::plan(&mesh_model::PolyMesh::default(), &operation).unwrap();
            let mesh = mesh_model::evaluate_reference(&plan).unwrap();
            assert!(!mesh.faces.is_empty());
            for role in r["contract"]["face_roles"].as_array().unwrap() {
                let role = role.as_str().unwrap();
                if !role.contains('<') {
                    assert!(plan.output_roles.contains_key(role), "{kind}: {role}");
                }
            }
        }
    }
    #[test]
    fn path_shaping_discovery_and_distance_inspection_are_read_only() {
        let mut session = Session::new(true).unwrap();
        let original = session.document.to_json().unwrap();
        let contracts = mesh_document::schema::program_resource_contracts();
        let program:mesh_document::program::Program=serde_json::from_value(json!({
            "version":1,"parameters":{},"steps":[{"name":"path","action":contracts["define_path"]["example"]}]
        })).unwrap();
        let result = session
            .execute(Request::InspectProgramPath {
                program: program.clone(),
                name: "path".into(),
                distances: vec![0., 2., 3., 4.],
                parameterization: None,
            })
            .unwrap();
        assert_eq!(result["published"], false);
        assert_eq!(result["executor"], "cpu_diagnostic");
        assert_eq!(result["report"]["length"], 4.);
        assert_eq!(
            result["report"]["samples"][2]["position"],
            json!([2., 1., 0.])
        );
        assert!(
            session
                .execute(Request::InspectProgramPath {
                    program,
                    name: "path".into(),
                    distances: vec![4.1],
                    parameterization: None,
                })
                .is_err()
        );
        assert_eq!(session.document.to_json().unwrap(), original);
        let command = agent_api::describe_command("inspect_program_path").unwrap();
        assert_eq!(command["payload_field"], "report");
        assert!(command["result_payload_schema"]["properties"]["samples"].is_object());
        for kind in [
            "define_path",
            "define_arc",
            "define_helix",
            "sample_curve_path",
            "derive_path",
            "join_paths",
            "sweep_path_resources",
            "path_repeat_resource",
            "path_deform_resource",
        ] {
            let r = session
                .execute(Request::DescribeOperation {
                    operation: kind.into(),
                    detail: Default::default(),
                })
                .unwrap();
            assert_eq!(r["preflight_supported"], false);
            assert!(r["schemas"]["operation"].is_null());
            if kind.ends_with("_resource") {
                serde_json::from_value::<mesh_document::program::Edit>(
                    r["examples"]["program_edit"].clone(),
                )
                .unwrap();
                assert_eq!(
                    r["schemas"]["program_edit"]["properties"]["kind"]["const"],
                    kind
                );
            } else {
                serde_json::from_value::<mesh_document::program::Action>(
                    r["examples"]["program_action"].clone(),
                )
                .unwrap();
                assert_eq!(
                    r["schemas"]["program_action"]["properties"]["kind"]["const"],
                    kind
                );
            }
        }
        for kind in ["path_deform", "open_path_sweep"] {
            let r = session
                .execute(Request::DescribeOperation {
                    operation: kind.into(),
                    detail: Default::default(),
                })
                .unwrap();
            serde_json::from_value::<mesh_model::Operation>(r["contract"]["example"].clone())
                .unwrap();
            assert_eq!(
                r["schemas"]["operation"]["properties"]["kind"]["const"],
                kind
            );
        }
    }
    #[test]
    fn reusable_resource_inspection_is_read_only_and_discovery_has_no_direct_form() {
        let mut session = Session::new(true).unwrap();
        let original = session.document.to_json().unwrap();
        let program: mesh_document::program::Program = serde_json::from_value(json!({
            "version":1,"parameters":{},"steps":[{"name":"path","action":
                mesh_document::schema::program_resource_contracts()["define_curve"]["example"]}]
        }))
        .unwrap();
        let report = session
            .execute(Request::InspectProgramCurve {
                program: program.clone(),
                name: "path".into(),
            })
            .unwrap();
        assert_eq!(report["published"], false);
        assert_eq!(report["executor"], "cpu_diagnostic");
        assert_eq!(report["report"]["sampled_length"], 3.0);
        assert_eq!(report["report"]["samples"].as_array().unwrap().len(), 5);
        assert!(
            session
                .execute(Request::InspectProgramCurve {
                    program,
                    name: "missing".into()
                })
                .is_err()
        );
        assert_eq!(session.document.to_json().unwrap(), original);
        let command = agent_api::describe_command("inspect_program_curve").unwrap();
        assert_eq!(command["payload_field"], "report");
        assert!(command["result_payload_schema"]["properties"]["samples"].is_object());
        for kind in [
            "define_curve",
            "define_profile",
            "sweep_resources",
            "append_profile_resource",
        ] {
            let description = session
                .execute(Request::DescribeOperation {
                    operation: kind.into(),
                    detail: Default::default(),
                })
                .unwrap();
            assert!(description["schemas"]["operation"].is_null());
            assert_eq!(description["preflight_supported"], false);
            assert_eq!(
                description["schemas"]["program_action"]["properties"]["kind"]["const"],
                kind
            );
            serde_json::from_value::<mesh_document::program::Action>(
                description["examples"]["program_action"].clone(),
            )
            .unwrap();
        }
    }
    #[test]
    fn curve_driven_discovery_and_inspection_keep_program_forms_explicit() {
        let mut session = Session::new(true).unwrap();
        let original = session.document.to_json().unwrap();
        let contracts = mesh_document::schema::program_resource_contracts();
        let p:mesh_document::program::Program=serde_json::from_value(json!({"version":1,"parameters":{},"steps":[
            {"name":"loop","action":contracts["define_closed_curve"]["example"]},
            {"name":"backward","action":{"kind":"derive_curve","curve":"loop","edit":{"kind":"reverse"}}}
        ]})).unwrap();
        for name in ["loop", "backward"] {
            let r = session
                .execute(Request::InspectProgramCurve {
                    program: p.clone(),
                    name: name.into(),
                })
                .unwrap();
            assert_eq!(r["published"], false);
            assert_eq!(r["report"]["closed"], true);
            assert_eq!(r["report"]["samples"].as_array().unwrap().len(), 16);
        }
        for kind in [
            "define_closed_curve",
            "derive_curve",
            "closed_sweep_resources",
            "loft_resources",
            "curve_repeat_resource",
        ] {
            let r = session
                .execute(Request::DescribeOperation {
                    operation: kind.into(),
                    detail: Default::default(),
                })
                .unwrap();
            assert_eq!(r["preflight_supported"], false);
            assert!(r["schemas"]["operation"].is_null());
            if kind == "curve_repeat_resource" {
                assert!(r["schemas"]["program_action"].is_null());
                assert_eq!(
                    r["schemas"]["program_edit"]["properties"]["kind"]["const"],
                    kind
                );
                serde_json::from_value::<mesh_document::program::Edit>(
                    r["examples"]["program_edit"].clone(),
                )
                .unwrap();
            } else {
                assert!(r["schemas"]["program_edit"].is_null());
                serde_json::from_value::<mesh_document::program::Action>(
                    r["examples"]["program_action"].clone(),
                )
                .unwrap();
            }
        }
        let direct = session
            .execute(Request::DescribeOperation {
                operation: "closed_curve_sweep".into(),
                detail: Default::default(),
            })
            .unwrap();
        serde_json::from_value::<mesh_model::Operation>(
            direct["examples"]["direct_operation"].clone(),
        )
        .unwrap();
        assert_eq!(session.document.to_json().unwrap(), original);
    }
}
