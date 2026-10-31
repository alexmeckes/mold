#![forbid(unsafe_code)]
#![recursion_limit = "256"]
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
mod inspect;
mod precise_session;
mod protocol;
use protocol::{Request, diagnostic, read_request};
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
}
struct Session {
    fit_job: Option<precise_session::FitJob>,
    next_fit_job: u64,
    #[cfg(test)]
    fit_checkpoint_hook: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
    precise: Option<mesh_document::precise::PreciseDocumentV1>,
    precise_pending: BTreeMap<String, mesh_document::precise::PrecisePreparedV1>,
    document: Document,
    backend: Backend,
    pending: BTreeMap<String, PreparedTransaction>,
    next_token: u64,
}
impl Session {
    fn new(reference: bool) -> Result<Self> {
        Ok(Self {
            document: Document::new(PolyMesh::default())?,
            precise: None,
            fit_job: None,
            next_fit_job: 0,
            #[cfg(test)]
            fit_checkpoint_hook: None,
            precise_pending: BTreeMap::new(),
            backend: Backend::new(reference)?,
            pending: BTreeMap::new(),
            next_token: 0,
        })
    }
    fn guard(&self, expected: u64) -> Result<()> {
        if expected != self.document.revision() {
            return Err(mesh_document::DocumentError::Stale.into());
        }
        Ok(())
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
        if self.precise.is_some()
            && !precise_session::is_precise(&request)
            && !matches!(
                &request,
                Request::Capabilities {}
                    | Request::Schema {}
                    | Request::DescribeOperation { .. }
                    | Request::DescribeCommand { .. }
            )
        {
            return Err("precise document active; use explicit precise_* commands".into());
        }
        if precise_session::is_precise(&request) {
            return precise_session::execute(self, request);
        }
        Ok(match request {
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
                token,
                path,
                overlays,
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
                )?;
                json!({"path":path,"base_revision":p.base_revision(),"entity_scope":"unpublished_candidate"})
            }
            Request::DescribeCommand { command_name } => {
                agent_api::describe_command(&command_name)?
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
            Request::RayCast { origin, direction } => {
                let index = mesh_model::spatial::SpatialIndex::new(self.document.mesh())?;
                json!({"document_id":self.document.id(),"revision":self.document.revision(),"hit":index.ray_cast(origin,direction)?})
            }
            Request::Nearest { point } => {
                let index = mesh_model::spatial::SpatialIndex::new(self.document.mesh())?;
                json!({"document_id":self.document.id(),"revision":self.document.revision(),"hit":index.nearest(point)?})
            }
            Request::Intersections {} => {
                json!({"document_id":self.document.id(),"revision":self.document.revision(),"intersections":mesh_model::spatial::check_intersections(self.document.mesh())?})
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
            Request::Capabilities {} => precise_session::capabilities(self),
            Request::DescribeOperation { operation } => {
                precise_session::describe_operation(self, &operation)?
            }
            Request::InspectProgramProfile { program, name } => {
                json!({"published":false,"executor":"cpu_diagnostic","profile":name,
                    "report":program.inspect_profile(&name)?})
            }
            Request::InspectProgramOpenSection { program, name } => {
                json!({"published":false,"executor":"cpu_diagnostic","section":name,
                    "report":program.inspect_open_section(&name)?})
            }
            Request::InspectProgramPath {
                program,
                name,
                distances,
            } => {
                json!({"published": false, "executor": "cpu_diagnostic", "path": name,
                    "report": program.inspect_path(&name, &distances)?})
            }
            Request::InspectProgramCurve { program, name } => {
                json!({"published": false, "executor": "cpu_diagnostic", "curve": name,
                    "report": program.inspect_curve(&name)?})
            }
            Request::Inspect {} => inspect::document(&self.document)?,
            Request::History {} => {
                json!({"revision":self.document.revision(),"cursor":self.document.history_cursor(),"entries":self.document.history(),"can_undo":self.document.can_undo(),"can_redo":self.document.can_redo()})
            }
            Request::Apply {
                request_id,
                expected_revision,
                commands,
            } => {
                self.request_guard(expected_revision, &request_id, &commands)?;
                let receipt =
                    self.document
                        .apply_commands(request_id, commands, &mut self.backend)?;
                json!({"receipt":receipt,"current_revision":self.document.revision()})
            }
            Request::Prepare {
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
                let token = format!(
                    "{}:{}:{}",
                    self.document.id(),
                    p.base_revision(),
                    self.next_token
                );
                self.next_token = self
                    .next_token
                    .checked_add(1)
                    .ok_or("preview token counter exhausted")?;
                let result = json!({"token":token,"base_revision":p.base_revision(),"replayed":p.replayed(),"preview":inspect::mesh(&p.preview().mesh)?,"outputs":p.preview().outputs,"program":p.preview().program.as_ref().map(|p| &p.definition),"provenance":p.provenance(),"goals":p.goals(),"difference":mesh_document::guards::difference(self.document.content(),p.preview(),64)});
                self.pending.insert(token, p);
                result
            }
            Request::Commit { token } => {
                let p = self.pending.remove(&token).ok_or("unknown preview token")?;
                json!({"receipt":self.document.commit(p)?,"current_revision":self.document.revision()})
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
                self.document.save(&path)?;
                json!({"saved":path,"document_id":self.document.id(),"revision":self.document.revision()})
            }
            Request::SaveCurrent { path } => {
                let report = self.document.save_current(&path)?;
                json!({"saved":path,"document_id":self.document.id(),"revision":self.document.revision(),"report":report})
            }
            Request::Load {
                path,
                expected_revision,
            } => {
                self.guard(expected_revision)?;
                let loaded = Document::load(path)?;
                self.document = loaded;
                self.pending.clear();
                inspect::document(&self.document)?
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
                std::fs::write(
                    &path,
                    mesh_model::game::export::glb(self.document.mesh(), &options)?,
                )?;
                json!({"path":path,"format":"glb"})
            }
            Request::GetMesh {} => json!({"mesh":self.document.mesh()}),
            Request::ShadingFrames {} => {
                json!({"normals":mesh_model::shading::corner_normals(self.document.mesh())?, "tangents":mesh_model::game::export::tangents(self.document.mesh())?, "triangle_faces":mesh_model::triangulate(self.document.mesh())?.triangle_faces})
            }
            Request::GenerateLods { targets, max_error } => {
                json!({"backend":"cpu-asset-derivation", "lods":mesh_model::game::derived::lod_chain(self.document.mesh(), &targets, max_error)?})
            }
            Request::CollisionProxies { min_thickness } => {
                json!({"backend":"cpu-asset-derivation", "kind":"component_aabb", "meshes":mesh_model::game::derived::collision_boxes(self.document.mesh(), min_thickness)?})
            }
            Request::ExportObj { path } => {
                inspect::write_obj(self.document.mesh(), &path)?;
                json!({"exported":path,"revision":self.document.revision()})
            }
            Request::View { path } => {
                inspect::write_view(&self.document, self.backend.backend_name(), &path)?;
                json!({"viewer":path,"revision":self.document.revision()})
            }
        })
    }
}
fn run(reference: bool) -> Result<()> {
    let mut session = Session::new(reference)?;
    let stdin = io::stdin();
    let mut input = stdin.lock();
    let stdout = io::stdout();
    let mut output = stdout.lock();
    while let Some((line, oversized)) = read_request(&mut input)? {
        if !oversized && line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let result: Result<Value> = if oversized {
            Err("request exceeds 1 MiB; line drained".into())
        } else {
            serde_json::from_slice::<Request>(&line)
                .map_err(Into::into)
                .and_then(|r| session.execute(r))
        };
        let value = match result {
            Ok(value) => json!({"ok":true,"result":value}),
            Err(e) => {
                json!({"ok":false,"error":e.to_string(),"diagnostic":diagnostic(e.as_ref()),"revision":session.precise.as_ref().map_or_else(||session.document.revision(),|d|d.revision())})
            }
        };
        serde_json::to_writer(&mut output, &value)?;
        writeln!(output)?;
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
    "usage: mesh-cli run [--reference]\n       mesh-cli demo --out DIRECTORY [--reference]"
}
fn entry() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let command = args.next().ok_or(usage())?;
    let mut reference = false;
    let mut out = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--reference" if !reference => reference = true,
            "--out" if out.is_none() => out = Some(PathBuf::from(args.next().ok_or(usage())?)),
            _ => return Err(usage().into()),
        }
    }
    match command.as_str() {
        "run" if out.is_none() => run(reference),
        "demo" => {
            let out = out.ok_or(usage())?;
            println!("{}", serde_json::to_string_pretty(&demo(&out, reference)?)?);
            Ok(())
        }
        _ => Err(usage().into()),
    }
}
fn main() {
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
                    distances: vec![4.1]
                })
                .is_err()
        );
        assert_eq!(session.document.to_json().unwrap(), original);
        let command = agent_api::describe_command("inspect_program_path").unwrap();
        assert_eq!(command["payload_field"], "report");
        assert!(command["result_payload_schema"]["properties"]["samples"].is_object());
        for kind in [
            "define_path",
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
            })
            .unwrap();
        serde_json::from_value::<mesh_model::Operation>(
            direct["examples"]["direct_operation"].clone(),
        )
        .unwrap();
        assert_eq!(session.document.to_json().unwrap(), original);
    }
}
