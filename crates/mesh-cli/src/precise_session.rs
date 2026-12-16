//! Explicit precise protocol. Legacy meshes are never returned while this is active.
use super::*;
use mesh_document::precise::{PreciseDocumentV1, PreciseExecutor};
#[derive(serde::Serialize, schemars::JsonSchema)]
pub(crate) struct FeatureSourceSummary {
    vertices: usize,
    edges: usize,
    faces: usize,
    next_id: u64,
    bounds: Option<[[f64; 3]; 2]>,
    selections: std::collections::BTreeMap<String, mesh_document::Selection>,
    outputs: std::collections::BTreeMap<String, mesh_document::Selection>,
}
#[derive(serde::Serialize, schemars::JsonSchema)]
pub(crate) struct FeatureStackReport {
    active: bool,
    source: Option<FeatureSourceSummary>,
    features: Vec<mesh_document::precise_features::Feature>,
    frozen_weight_domains: std::collections::BTreeMap<String, Vec<mesh_model::VertexId>>,
    mesh_downloaded: bool,
}
fn feature_stack_report(d: &PreciseDocumentV1) -> FeatureStackReport {
    let Some(stack) = &d.content().feature_stack else {
        return FeatureStackReport {
            active: false,
            source: None,
            features: vec![],
            frozen_weight_domains: Default::default(),
            mesh_downloaded: false,
        };
    };
    let mesh = &stack.source.mesh;
    let bounds = mesh.vertices.values().next().map(|&first| {
        mesh.vertices
            .values()
            .fold([first, first], |mut bounds, p| {
                for k in 0..3 {
                    bounds[0][k] = bounds[0][k].min(p[k]);
                    bounds[1][k] = bounds[1][k].max(p[k]);
                }
                bounds
            })
    });
    FeatureStackReport {
        active: true,
        source: Some(FeatureSourceSummary {
            vertices: mesh.vertices.len(),
            edges: mesh.edges.len(),
            faces: mesh.faces.len(),
            next_id: mesh.next_id,
            bounds,
            selections: stack.source.selections.clone(),
            outputs: stack.source.outputs.clone(),
        }),
        features: stack.features.clone(),
        frozen_weight_domains: stack.frozen_weight_domains.clone(),
        mesh_downloaded: false,
    }
}
pub(super) struct FitJob {
    id: u64,
    document_id: String,
    revision: u64,
    target: mesh_document::program::Target,
    operation: Box<mesh_document::SelectionOperation>,
    max_work: u64,
    cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
    state: std::sync::Arc<std::sync::Mutex<Value>>,
    worker: Option<std::thread::JoinHandle<()>>,
}
impl Drop for FitJob {
    fn drop(&mut self) {
        self.cancelled
            .store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
fn record_fit_progress(
    state: &mut Value,
    observation: mesh_model::precise::reconstruction::BuildObservation,
) {
    state["work"] = json!(observation.work);
    if observation.rejection.is_some() {
        state["last_rejection"] = json!(observation);
    }
    state["progress"] = json!(observation);
}
fn fit_job_status(s: &Session, id: u64) -> Result<Value> {
    let j = s
        .fit_job
        .as_ref()
        .filter(|j| j.id == id)
        .ok_or("unknown surface fit job")?;
    let stale = s
        .precise
        .as_ref()
        .is_none_or(|d| d.id() != j.document_id || d.revision() != j.revision);
    let mut state = j
        .state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if j.worker.as_ref().is_some_and(|worker| worker.is_finished()) && state["status"] == "running"
    {
        state["status"] = json!("failed");
        state["guard_reason"] = json!("diagnostic worker exited without terminal state");
    }
    Ok(
        json!({"job_id":j.id,"document_id":j.document_id,"revision":j.revision,"stale":stale,"executor":"cpu_planning_reference","published":false,"diagnostics_only":true,"reusable_for_prepare":false,"target":j.target,"operation":j.operation,"max_work":j.max_work,"cancel_requested":j.cancelled.load(std::sync::atomic::Ordering::Relaxed),"state":state.clone()}),
    )
}
impl PreciseExecutor for Backend {
    fn backend_name(&self) -> &str {
        Executor::backend_name(self)
    }
    fn execute_precise(
        &mut self,
        p: &mesh_model::precise::PreciseOperationPlanV1,
    ) -> std::result::Result<mesh_model::precise::PreciseMeshV1, String> {
        match self {
            Backend::Reference => {
                mesh_model::precise::execute_reference(p).map_err(|e| e.to_string())
            }
            Backend::Gpu(g) => g
                .executor
                .execute_precise(&g.context, p)
                .map_err(|e| e.to_string()),
        }
    }
}
pub(super) fn is_precise(r: &Request) -> bool {
    matches!(
        r,
        Request::PreciseBegin { .. }
            | Request::PreciseInspect {}
            | Request::PreciseInspectSection { .. }
            | Request::PreciseInspectFeatures { .. }
            | Request::PreciseInspectFairing { .. }
            | Request::PreciseInspectSurfaceFit { .. }
            | Request::PreciseInspectSurfaceFitConflicts { .. }
            | Request::PreciseStartSurfaceFit { .. }
            | Request::PrecisePollSurfaceFit { .. }
            | Request::PreciseCancelSurfaceFit { .. }
            | Request::PreciseInspectInfluence { .. }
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
            | Request::PreciseLoad { .. }
    )
}
fn doc(s: &Session) -> Result<&PreciseDocumentV1> {
    s.precise
        .as_ref()
        .ok_or_else(|| "no precise document; use precise_begin or precise_load".into())
}
fn guard(s: &Session, r: u64) -> Result<()> {
    if doc(s)?.revision() != r {
        return Err(mesh_document::DocumentError::Stale.into());
    }
    Ok(())
}
fn inspect(s: &Session) -> Result<Value> {
    let d = doc(s)?;
    let m = &d.content().mesh;
    Ok(
        json!({"geometry":"precise_polygon_mesh_v1","document_id":d.id(),"revision":d.revision(),"vertices":m.vertices.len(),"edges":m.edges.len(),"faces":m.faces.len(),"selections":d.content().selections,"outputs":d.content().outputs,"can_undo":d.can_undo(),"can_redo":d.can_redo(),"backend":Executor::backend_name(&s.backend)}),
    )
}
pub(super) fn execute(s: &mut Session, r: Request) -> Result<Value> {
    let prepare = matches!(&r, Request::PrecisePrepare { .. });
    Ok(match r {
        Request::PreciseBegin { expected_revision } => {
            if s.precise.is_some() {
                return Err("precise document already active".into());
            }
            s.guard(expected_revision)?;
            let d = PreciseDocumentV1::from_legacy(s.document.content())?;
            s.precise = Some(d);
            s.pending.clear();
            inspect(s)?
        }
        Request::PreciseInspect {} => inspect(s)?,
        Request::PreciseInspectSection {
            expected_revision,
            target,
            plane,
        } => {
            guard(s, expected_revision)?;
            json!({"geometry":"precise_polygon_mesh_v1","document_id":doc(s)?.id(),"revision":expected_revision,"executor":"cpu_inspection","published":false,"report":doc(s)?.inspect_section(&target, &plane)?})
        }
        Request::PreciseInspectFeatures { expected_revision } => {
            guard(s, expected_revision)?;
            json!({"geometry":"precise_polygon_mesh_v1","document_id":doc(s)?.id(),"revision":expected_revision,"executor":"cpu_inspection","published":false,"report":feature_stack_report(doc(s)?)})
        }
        Request::PreciseExportGlb {
            expected_revision,
            path,
            target,
            placement,
            max_world_error,
            options,
        } => {
            guard(s, expected_revision)?;
            let faces = doc(s)?
                .resolve(&target)?
                .entities
                .into_iter()
                .map(|e| match e {
                    mesh_document::EntityRef::Face(f) => Ok(f),
                    _ => Err("precise export requires faces"),
                })
                .collect::<std::result::Result<Vec<_>, _>>()?;
            let export = mesh_model::precise::export::glb_selected(
                &doc(s)?.content().mesh,
                &faces,
                placement,
                &options,
                max_world_error,
            )?;
            std::fs::write(&path, &export.bytes)?;
            json!({"path":path,"revision":expected_revision,"executor":"cpu_export","report":export.report})
        }
        Request::PreciseInspectSurfaceFit {
            expected_revision,
            target,
            operation,
        } => {
            guard(s, expected_revision)?;
            json!({"geometry":"precise_polygon_mesh_v1","revision":expected_revision,"executor":"cpu_planning_reference","published":false,"report":doc(s)?.inspect_surface_fit(&target, &operation)?})
        }
        Request::PreciseInspectSurfaceFitConflicts {
            expected_revision,
            target,
            operation,
        } => {
            guard(s, expected_revision)?;
            json!({"geometry":"precise_polygon_mesh_v1","document_id":doc(s)?.id(),"revision":expected_revision,"executor":"cpu_planning_reference","published":false,"report":doc(s)?.inspect_surface_fit_conflicts(&target, &operation)?})
        }
        Request::PreciseStartSurfaceFit {
            expected_revision,
            target,
            operation,
            max_work,
        } => {
            guard(s, expected_revision)?;
            if max_work == 0 || max_work > 1_000_000 {
                return Err("max_work must be 1..=1000000".into());
            }
            if s.fit_job.as_ref().is_some_and(|j| {
                j.worker
                    .as_ref()
                    .is_some_and(|worker| !worker.is_finished())
            }) {
                return Err("surface fitting diagnostic worker capacity is one; cancel and poll the active job".into());
            }
            let next_job = s.next_fit_job.checked_add(1).ok_or("job ID exhausted")?;
            let d = doc(s)?;
            let resolved = d.resolve_surface_fit(&target, &operation)?;
            let source = d.content().mesh.clone();
            let document_id = d.id().to_string();
            let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let state =
                std::sync::Arc::new(std::sync::Mutex::new(json!({"status":"running","work":0})));
            let state_worker = state.clone();
            let progress_state = state.clone();
            #[cfg(test)]
            let checkpoint_hook = s.fit_checkpoint_hook.clone();
            let control = mesh_model::precise::reconstruction::BuildControl {
                cancelled: cancelled.clone(),
                max_work,
                progress: Some(std::sync::Arc::new(move |observation| {
                    #[cfg(test)]
                    if let Some(hook) = &checkpoint_hook {
                        hook();
                    }
                    if let Ok(mut state) = progress_state.lock() {
                        record_fit_progress(&mut state, observation);
                    }
                })),
            };
            let worker = std::thread::Builder::new()
                .name("precise-fit-diagnostic".into())
                .spawn(move || {
                    let result =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match resolved {
                            mesh_model::Operation::SubdivisionSurfaceFit {
                                faces,
                                pins,
                                params,
                            } => mesh_model::precise::reconstruction::controlled_build(
                                &source, &faces, &pins, &params, &control,
                            )
                            .map(|(_, report)| report),
                            _ => unreachable!(),
                        }));
                    if let Ok(mut state) = state_worker.lock() {
                        match result {
                            Ok(Ok(report)) => {
                                state["report"] = json!(report);
                                state["status"] = json!("completed");
                            }
                            Ok(Err(error)) => {
                                state["status"] = json!(match &error {
                                    mesh_model::ModelError::Unsupported(message) if message == mesh_model::precise::reconstruction::WORK_BUDGET_EXHAUSTED => "budget_exhausted",
                                    mesh_model::ModelError::Unsupported(message) if message == mesh_model::precise::reconstruction::BUILD_CANCELLED => "cancelled",
                                    _ => "rejected",
                                });
                                state["guard_reason"] = json!(error.to_string());
                            }
                            Err(_) => {
                                state["status"] = json!("failed");
                                state["guard_reason"] = json!("diagnostic worker panicked");
                            }
                        }
                    }
                })?;
            s.next_fit_job = next_job;
            s.fit_job = Some(FitJob {
                id: s.next_fit_job,
                document_id,
                revision: expected_revision,
                target,
                operation,
                max_work,
                cancelled,
                state,
                worker: Some(worker),
            });
            fit_job_status(s, s.next_fit_job)?
        }
        Request::PrecisePollSurfaceFit { job_id } => fit_job_status(s, job_id)?,
        Request::PreciseCancelSurfaceFit { job_id } => {
            let job = s
                .fit_job
                .as_ref()
                .filter(|j| j.id == job_id)
                .ok_or("unknown surface fit job")?;
            job.cancelled
                .store(true, std::sync::atomic::Ordering::Relaxed);
            fit_job_status(s, job_id)?
        }
        Request::PreciseInspectInfluence {
            expected_revision,
            target,
            pins,
            samples,
        } => {
            guard(s, expected_revision)?;
            json!({"geometry":"precise_polygon_mesh_v1","revision":expected_revision,"executor":"cpu_planning_reference","published":false,"report":doc(s)?.inspect_influence(&target, &pins, &samples)?})
        }
        Request::PreciseInspectFairing {
            expected_revision,
            target,
            operation,
        } => {
            guard(s, expected_revision)?;
            json!({"geometry":"precise_polygon_mesh_v1","revision":expected_revision,"executor":"cpu_planning_reference","published":false,"report":doc(s)?.inspect_fairing(&target, &operation)?})
        }
        Request::PreciseGetMesh {} => {
            json!({"geometry":"precise_polygon_mesh_v1","mesh":doc(s)?.content().mesh,"revision":doc(s)?.revision()})
        }
        Request::PreciseResolve { target } => {
            json!({"selection":doc(s)?.resolve(&target)?,"revision":doc(s)?.revision()})
        }
        Request::PreciseApply {
            request_id,
            expected_revision,
            commands,
        }
        | Request::PrecisePrepare {
            request_id,
            expected_revision,
            commands,
        } => {
            let d = s.precise.as_mut().ok_or("no precise document")?;
            if expected_revision != d.revision()
                && d.lookup_receipt(&request_id, &commands)?.is_none()
            {
                return Err(mesh_document::DocumentError::Stale.into());
            }
            if prepare && s.precise_pending.len() >= MAX_PENDING {
                return Err("precise pending preview capacity reached".into());
            }
            let p = d.prepare(request_id, commands, &mut s.backend)?;
            if prepare {
                let token = format!("precise:{}:{}:{}", d.id(), d.revision(), s.next_token);
                s.next_token = s
                    .next_token
                    .checked_add(1)
                    .ok_or("preview token counter exhausted")?;
                let v = json!({"token":token,"geometry":"precise_polygon_mesh_v1","base_revision":p.base_revision(),"replayed":p.replayed(),"preview":p.preview()});
                s.precise_pending.insert(token, p);
                v
            } else {
                let receipt = d.commit(p)?;
                json!({"receipt":receipt,"current_revision":d.revision()})
            }
        }
        Request::PreciseCommit { token } => {
            let p = s
                .precise_pending
                .remove(&token)
                .ok_or("unknown precise preview token")?;
            let d = s.precise.as_mut().ok_or("no precise document")?;
            json!({"receipt":d.commit(p)?,"current_revision":d.revision()})
        }
        Request::PreciseDiscard { token } => {
            s.precise_pending
                .remove(&token)
                .ok_or("unknown precise preview token")?;
            json!({"discarded":token,"revision":doc(s)?.revision()})
        }
        Request::PreciseUndo { expected_revision } => {
            guard(s, expected_revision)?;
            s.precise.as_mut().unwrap().undo()?;
            inspect(s)?
        }
        Request::PreciseRedo { expected_revision } => {
            guard(s, expected_revision)?;
            s.precise.as_mut().unwrap().redo()?;
            inspect(s)?
        }
        Request::PreciseSave { path } => {
            doc(s)?.save(&path)?;
            json!({"saved":path,"revision":doc(s)?.revision(),"geometry":"precise_polygon_mesh_v1"})
        }
        Request::PreciseLoad {
            path,
            expected_revision,
        } => {
            if s.precise.is_some() {
                guard(s, expected_revision)?;
            } else {
                s.guard(expected_revision)?;
            }
            let d = PreciseDocumentV1::load(path)?;
            s.precise = Some(d);
            s.pending.clear();
            s.precise_pending.clear();
            inspect(s)?
        }
        _ => return Err("expected explicit precise request".into()),
    })
}

pub(crate) fn feature_stack_metadata() -> Value {
    json!({
        "native_capability":"precise_feature_stack_v1",
        "document_command":"precise_feature_stack",
        "inspection":"precise_inspect_features",
        "actions":["edit_solid_union","edit_plane_trim","edit_plane_bisect","edit_profile_cut","edit_open_boundary","edit_cap_boundary","edit_resample_boundary","edit_bridge_loops","edit_stitch_loops","edit_revolve","edit_profile_sweep","edit_loft","edit_open_sweep","define","edit_shell","edit_place","edit_profile_solid","edit_solid_detail","edit_rim_chamfer","edit_rounded_solid_detail","edit_rim_fillet","edit_batch"],
        "operations":["solid_union","plane_trim","plane_bisect","profile_cut","open_boundary","cap_boundary","resample_boundary","bridge_loops","stitch_loops","revolve","profile_sweep","loft","open_sweep","quad_shell","place","profile_solid","solid_detail","rim_chamfer","rounded_solid_detail","rim_fillet"],
        "maximum_features":32,
        "batch_edits":{"action":"edit_batch","maximum_edits":32,"minimum_edits":1,"distinct_feature_names":true,"native_capability":"precise_feature_batch_edits_v1","semantics":"nonrecursive typed parameter edits use existing single-edit kind/profile/domain guards; all controls update on one private stack before one complete regeneration; invalid updates or geometry publish nothing; individual action envelopes and semantics remain supported"},
        "maximum_expanded_operations_per_transaction":256,
        "names":"unique names without dots or a leading $; feature namespaces must not collide with immutable source selections or outputs",
        "source":"define captures the current precise f64 mesh, named selections and outputs as an immutable source; every edit regenerates all ordered features from that source",
        "profile_constructor":"profile_solid requires no target; authored f64 profile outer and named holes are immutable; complete draft height/top_offset, stepped stations, or hollow stations/wall/floor regenerate atomically without ordinary f32 widening",
        "solid_union":"two immutable count-checked complete outward convex solid face targets in the same precise mesh; required finite proper rigid tool_placement privately moves the tool into strict transverse overlap; edit_solid_union replaces complete tool_placement; upstream constructor/place parameter edits regenerate targets; no coplanar support facets; ordinary Scalar programs are unsupported",
        "cutting":"plane_trim/plane_bisect/profile_cut require a bounded count-checked complete closed oriented face component; f64 plane controls, separation, same-corner profile coordinates, direction and depth edit atomically. Keep side, cap policy, material, profile corner domain, operation kind and targets remain immutable. Section extraction is a read-only precise_inspect_section command returning source revision, ordered world-space loops, reusable local f64 ProfileSource and source face ancestry; it is not an ordinary Scalar program action.",
        "connections":"open_boundary uses a count-checked face target; cap_boundary/resample_boundary use count-checked edge targets; bridge_loops/stitch_loops additionally retain an immutable second edge target. Exact authored anchors order all disjoint loops; second correspondence is reversed and shifted by declared seam offsets. Anchor-array domains, targets, operation kind and stitch placement policy remain immutable; complete parameters (including conforming resample count) edit atomically with upstream constructor controls.",
        "constructors":"revolve/profile_sweep/loft/open_sweep require no target; immutable authored f64 source points, rings and ordered sections; complete same-kind parameters regenerate atomically; path station and loft section counts remain fixed during edits; no ordinary Scalar program conversion",
        "targets":"solid_union/plane_trim/plane_bisect/profile_cut/shell/place/solid_detail/rim_chamfer/rounded_solid_detail/rim_fillet require count-checked named/output face targets and bounded union/intersection/difference operands; spatial face queries are unsupported; later features may depend on earlier named feature output roles; every regeneration resolves and count-checks targets again",
        "weights":"positive finite f64 values on a vertex target resolved once against the immutable source; values follow ascending source vertex IDs; edits replace values on exactly that frozen domain",
        "placement":"finite authored f64 proper rigid rotation and translation; matrix orthonormal and determinant +1 within 1e-12; edits replace placement relative to the immutable regenerated input",
        "ids":"regeneration allocates fresh generated IDs above the document highwater; output roles and named selections are revision-scoped; clients must preserve lossless u64 values",
        "restrictions":"only complete union tool_placement, complete same-kind cutting parameters under immutable side/cap/material/profile-domain guards, complete same-kind connection parameters, shell thickness/weight values, complete placement parameters, complete same-kind constructor parameters, complete same-kind solid detail parameters, rim chamfer width, rounded detail dimensions/radii/sampling and rim fillet radius/sampling may be edited; all constructor source profiles, ordered sections and sweep station counts are immutable; detail profiles explicitly replaceable with the same corner count; names, order, all primary/secondary targets, number of paired connection loops and anchor-array domains, stitch placement policy, shell placement and weight domains remain fixed; active stacks reject all non-stack document commands, including selection mutations, direct geometry edits and replacement definitions",
        "solid_detail":"authored f64 world-space profile points; pocket depth, pad height and physical rim/top chamfer edit as complete same-kind parameters; optional complete detail profile replacement preserves corner count; through requires a separate immutable count-checked exit face target; both face targets contain 1..=64 planar tri/quad faces",
        "rounded_solid_detail":"authored f64 four-corner rectangular profile with corner_radius and corner_segments; equality at half the short edge creates a slot; complete same-kind pocket/pad/through parameters edit dimensions, rim/base radii and segments; optional complete profile replacement preserves authored corner count; targets and exit remain immutable, while sample counts regenerate topology under downstream target guards",
        "rim_fillet":"planar cap/rim with straight side walls; boundary outer/inner stays fixed; complete radius and segment controls regenerate bounded physical circular bands with connected miter corner patches",
        "rim_chamfer":"count-checked planar cap/rim target; outer or inner perimeter is immutable, width edits regenerate a bounded physical 45-degree chamfer along supported straight quad walls",
        "validation":"existing shell, placement, topology, attribute, precision, contact and resource guards remain enforced; invalid regeneration publishes nothing",
        "provenance":"each regeneration records a $base bookkeeping reset from the current result to the immutable source, followed by ordered entries named for each feature; the reset is not an executor dispatch",
        "recovery":["prepare","discard","commit","request replay","undo","redo","precise native save/load"]
    })
}
fn capability_metadata(active: bool) -> Value {
    let mut metadata = json!({"schema_version":1,"capability":"precise_polygon_mesh_v1","active":active,"operations":["dimensional_profile_junction","subdivide","boundary_blending_rows","subdivision_constrained_fair","subdivision_surface_fit","precise_quad_shell","precise_place","precise_solid_union","precise_plane_trim","precise_plane_bisect","precise_profile_cut","precise_open_boundary","precise_cap_boundary","precise_resample_boundary","precise_bridge_loops","precise_stitch_loops","precise_revolve","precise_profile_sweep","precise_loft","precise_open_sweep","precise_profile_solid","precise_solid_detail","precise_rim_chamfer","precise_rounded_solid_detail","precise_rim_fillet"],"target_sources":["named","output","query:face_bounds","query:edge_bounds","query:vertex_bounds","union","intersection","difference"],"source_requirement":"operation-specific; dimensional_profile_junction requires unchanged original coordinates exactly representable as f32, background_mapping normal_offset, background_normal area_weighted_geometric, immutable background and physical bands on every incoming section; subdivide accepts validated canonical f64 complete components; precise_profile_solid takes immutable authored binary64 XY loops directly without f32 source widening","representation":"f64 logical positions; configured executor returns compensated f32 local-addition sum and roundoff; host decodes immutable f64 anchor + (f64(sum) + f64(roundoff))","supported_commands":["precise_inspect_section","precise_inspect","precise_inspect_features","precise_inspect_fairing","precise_inspect_surface_fit","precise_inspect_surface_fit_conflicts","precise_start_surface_fit","precise_poll_surface_fit","precise_cancel_surface_fit","precise_inspect_influence","precise_get_mesh","precise_export_glb","precise_resolve","precise_apply","precise_prepare","precise_commit","precise_discard","precise_undo","precise_redo","precise_save","precise_load","capabilities","schema","describe_operation","describe_command","describe_task"],"supported_document_commands":["operation:dimensional_profile_junction","operation:subdivide","operation:boundary_blending_rows","operation:subdivision_constrained_fair","operation:subdivision_surface_fit","set_selection","select_output","select_target:named/output/spatial_bounds","apply_to_target:dimensional_profile_junction","apply_to_target:subdivide","apply_to_target:boundary_blending_rows","apply_to_target:subdivision_constrained_fair","apply_to_target:subdivision_surface_fit","apply_to_target:precise_quad_shell","apply_to_target:precise_place","apply_to_target:precise_solid_union","apply_to_target:precise_plane_trim","apply_to_target:precise_plane_bisect","apply_to_target:precise_profile_cut","apply_to_target:precise_open_boundary","apply_to_target:precise_cap_boundary","apply_to_target:precise_resample_boundary","apply_to_target:precise_bridge_loops","apply_to_target:precise_stitch_loops","apply_to_target:precise_solid_detail","apply_to_target:precise_rim_chamfer","apply_to_target:precise_rounded_solid_detail","apply_to_target:precise_rim_fillet","precise_revolve","precise_profile_sweep","precise_loft","precise_open_sweep","precise_profile_solid","precise_feature_stack"],"subdivision":true,"shell":true,"export":true,"programs":false,"maximum_retained_transactions":4096,"maximum_commands_per_transaction":256,"maximum_named_selections":4096,"maximum_named_outputs":4096,"maximum_checkpoint_bytes":67108864,"unsupported_commands":"rejected; no conversion to legacy mesh","entry_commands":["precise_begin","precise_load"]});
    metadata["solid_union"] = json!({"native_capability":"precise_solid_union_v1","maximum_operand_faces":mesh_model::precise::cutting::MAX_UNION_OPERAND_FACES,"maximum_operand_triangles":mesh_model::precise::cutting::MAX_UNION_OPERAND_TRIANGLES,"tool_placement":"required finite proper rigid f64 matrix and offset, applied privately; input mesh remains valid and overlap is never published","operands":"two distinct count-checked complete closed outward convex solid face targets in the same precise mesh","overlap":"strict transverse overlap; coplanar support facets and ambiguous contacts reject","programs":false});
    metadata["cutting"] = json!({"native_capability":"precise_cutting_v1","inspection":"precise_inspect_section","read_only_inspection":true,"maximum_source_faces":mesh_model::precise::cutting::MAX_SOURCE_FACES,"maximum_source_triangles":mesh_model::precise::cutting::MAX_SOURCE_TRIANGLES,"maximum_working_corners":32768,"maximum_reusable_profile_total_corners":64,"target":"count-checked complete closed oriented face component","programs":false});
    metadata["feature_stack"] = feature_stack_metadata();
    metadata
}
pub(super) fn capabilities(s: &Session) -> Value {
    let metadata = capability_metadata(s.precise.is_some());
    if let Some(d) = &s.precise {
        json!({"schema_version":1,"document_id":d.id(),"revision":d.revision(),"geometry":"precise_polygon_mesh_v1","backend":Executor::backend_name(&s.backend),"adapter":s.backend.adapter_info(),"operations":["dimensional_profile_junction","subdivide","boundary_blending_rows","subdivision_constrained_fair","subdivision_surface_fit","precise_quad_shell","precise_place","precise_solid_union","precise_plane_trim","precise_plane_bisect","precise_profile_cut","precise_open_boundary","precise_cap_boundary","precise_resample_boundary","precise_bridge_loops","precise_stitch_loops","precise_revolve","precise_profile_sweep","precise_loft","precise_open_sweep","precise_profile_solid","precise_solid_detail","precise_rim_chamfer","precise_rounded_solid_detail","precise_rim_fillet"],"queries":["face_bounds","edge_bounds","vertex_bounds"],"precise_geometry":metadata})
    } else {
        let mut v = crate::capabilities::describe(&s.document, &s.backend);
        v["precise_geometry"] = metadata;
        v
    }
}
pub(super) fn describe_operation(s: &Session, operation: &str) -> Result<Value> {
    if operation == "precise_solid_union" {
        let selection_schema = mesh_document::schema::focused_schema(
            &serde_json::to_value(schemars::schema_for!(mesh_document::SelectionOperation))?,
            "kind",
            operation,
        )
        .ok_or("missing precise solid union selection schema")?;
        return Ok(json!({
            "schema_version":1,"operation":operation,"geometry":"precise_polygon_mesh_v1",
            "requires_precise_session":true,"preflight_supported":false,
            "contract":{
                "selection":"target and explicit tool are independently count-checked complete distinct closed outward convex solid face components in the same valid precise mesh; tool_placement moves tool privately into overlap",
                "parameters":"tool is a separate count-checked face target; required tool_placement is a finite authored f64 proper rigid matrix and offset applied privately before union",
                "native_capability":"precise_solid_union_v1",
                "constraints":["strict transverse overlapping solids; disjoint, containment-only, touching, coplanar support facets and ambiguous contacts reject", "both operands retain their own face and corner fields; unrelated mesh remains unchanged", "feature targets remain immutable; edit_solid_union replaces complete tool_placement and upstream constructor/place parameter edits regenerate targets and union atomically"],
                "limits":{"operand_faces":mesh_model::precise::cutting::MAX_UNION_OPERAND_FACES,"operand_triangles":mesh_model::precise::cutting::MAX_UNION_OPERAND_TRIANGLES},
                "numerical_contract":{"predicates":"exact binary64 rational clipping and correspondence; distinct exact vertices must remain distinct after rounding","construction":"retained source-bound UnionPlacement reconstructs the complete candidate from immutable source, both operand targets and tool_placement; exact decoded mesh equality required"},
                "face_roles":["faces","source","tool","untouched"],
                "attribute_policy":"split retained facets interpolate their own represented source corner charts; source and tool fields are independently retained; unrelated fields are preserved",
                "feature_stack":feature_stack_metadata()
            },
            "schemas":{"selection_operation":selection_schema,"operation":Value::Null,"program_edit":Value::Null,"program_action":Value::Null},
            "examples":{"selection_operation":{"kind":"precise_solid_union","tool":{"source":{"kind":"output","step":"tool","role":"faces"},"entity_kind":"face","min_count":6,"max_count":6},"tool_placement":{"matrix":[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]],"offset":[-10.,0.25,0.125]}}}
        }));
    }
    if matches!(
        operation,
        "precise_plane_trim" | "precise_plane_bisect" | "precise_profile_cut"
    ) {
        let selection_schema = mesh_document::schema::focused_schema(
            &serde_json::to_value(schemars::schema_for!(mesh_document::SelectionOperation))?,
            "kind",
            operation,
        )
        .ok_or("missing precise cutting selection schema")?;
        return Ok(json!({
            "schema_version":1,"operation":operation,"geometry":"precise_polygon_mesh_v1",
            "requires_precise_session":true,"preflight_supported":false,
            "contract":{
                "selection":"bounded count-checked complete closed oriented face component; subsets and partial components reject",
                "parameters":"authored f64 plane origin and nonzero normal; trim keep positive or negative and explicit cap boolean; bisect positive finite total separation shared equally along normalized plane normal; profile cut strictly convex exactly planar 3..32 world-space corners, positive parallel direction and positive finite physical depth",
                "native_capability":"precise_cutting_v1",
                "constraints":["source coordinates, represented source facets, precision, attribute, contact and resource guards remain enforced", "plane trim keeps exactly one side; bisect retains distinct positive and negative named halves with explicit separation", "capped hollow sections preserve holes; generated caps triangulate ordered regions rather than filling bores", "profile cut requires a convex planar profile and a bounded prism intersecting source facets in the final prism; interior-only cavities and whole-solid removal reject; multi-facet cut is validated atomically", "feature edits preserve targets, operation kind, keep side, cap policy, material and profile corner domain; invalid updates publish nothing"],
                "limits":{"source_faces":mesh_model::precise::cutting::MAX_SOURCE_FACES,"source_triangles":mesh_model::precise::cutting::MAX_SOURCE_TRIANGLES,"profile_corners":[3,32],"section_loops":64,"section_loop_corners":[3,128],"holes_per_cap":16,"fragments":8192,"working_corners":32768,"reusable_profile_total_outer_and_hole_corners":64,"generated_positions":8192,"output_faces":8192,"exact_work_steps":4000000,"rational_numerator_or_denominator_bits":4096},
                "numerical_contract":{"predicates":"exact binary64 rational clipping and correspondence; coordinates round once to binary64 and distinct exact vertices must remain distinct; rational-to-binary64 coordinate error is at most 1e-12 times the minimum source/final triangle feature scale","construction":"immutable authored f64 anchors and zero-offset executor recipes; retained source-bound CutPlacement binds complete source, recipes, roles and provenance, reconstructs the complete expected candidate and requires bitwise exact decoded mesh equality","maximum_rational_to_f64_coordinate_error_to_min_source_final_feature_ratio":1e-12,"maximum_recipe_coordinate_error_to_scale_ratio":1e-12,"section_profile_frame_roundtrip_error_to_source_feature_ratio":1e-12,"contacts":"coplanar cutter/source facets, branching or touching sections, unsupported source topology, collapsed shifts and output collisions reject"},
                "face_roles":["faces","positive","negative","caps","walls","untouched"],
                "attribute_policy":"retained facets preserve source fields; split corners interpolate represented source charts; generated cap and cut walls use declared material, flat shading and independent triangle UV0/UV1 charts with sampled colors; inconsistent optional channels or ambiguous incoming/outgoing cap-boundary colors reject; new cap chart edges force seam=true while preserving inherited crease weights",
                "vertex_policy":"prune selected-source vertices newly unused by any face; retain preexisting and unrelated isolated vertices",
                "inspection":{"command":"precise_inspect_section","read_only":true,"source_revision":true,"result":"ordered world-space outer/hole loops, frame, constructor-usable local f64 ProfileSource and source face ancestry","reuse_domain":"exact-collinear construction stations removed; each region has at most 64 total outer and hole physical corners, at most 16 holes"},
                "feature_stack":feature_stack_metadata()
            },
            "schemas":{"selection_operation":selection_schema,"operation":Value::Null,"program_edit":Value::Null,"program_action":Value::Null}
        }));
    }
    if matches!(
        operation,
        "precise_open_boundary"
            | "precise_cap_boundary"
            | "precise_resample_boundary"
            | "precise_bridge_loops"
            | "precise_stitch_loops"
    ) {
        let selection_schema = mesh_document::schema::focused_schema(
            &serde_json::to_value(schemars::schema_for!(mesh_document::SelectionOperation))?,
            "kind",
            operation,
        )
        .ok_or("missing precise connection selection schema")?;
        return Ok(json!({
            "schema_version":1,"operation":operation,"geometry":"precise_polygon_mesh_v1",
            "requires_precise_session":true,"preflight_supported":false,
            "contract":{
                "selection":if operation=="precise_open_boundary" {"1..=256 count-checked faces to remove, exposing oriented boundary loops; all source vertices and coordinate bits remain, including isolated former cap-interior vertices"} else {"1..=256 count-checked edges covering complete disjoint boundary loops; bridge/stitch require a separately count-checked immutable second edge target"},
                "parameters":"full typed connection parameters; exact authored source-coordinate anchors order each loop; no nearest selection, fuzzy snap, implicit tolerance or ordinary Scalar conversion",
                "constraints":["authored f64 coordinates, source topology, correspondence and resource/precision/attribute guards remain enforced", "loop anchors and seam offsets explicitly establish correspondence; second traversal is reversed for joining", "resampling preserves every original corner and splits adjacent represented faces conformingly along their retained physical diagonals; count must be a positive integer multiple of each incoming loop count; multiplier one still expresses affected quads as their existing represented triangles", "bridge fills declared gaps with quads; stitch welds only declared paired vertices under an explicit placement policy and maximum displacement bound", "feature edits retain operation kind, all targets, anchor-array domains and stitch placement policy; coupled resample counts and upstream constructor controls update in one bounded batch; invalid regeneration publishes nothing"],
                "native_capability":"precise_connections_v1",
                "numerical_contract":{"audit_scale":"minimum of final global triangle edge/altitude feature and exact-dyadic conservative source-loop segment lengths and 3D segment clearances, including adjacent hairpins","maximum_anchor_or_target_coordinate_to_scale_ratio":1e8,"maximum_recipe_coordinate_error_to_scale_ratio":1e-12,"stitch_motion":"a retained source-bound StitchMotion certificate checks the final decoded kept coordinate against BOTH original paired vertex coordinates using exact dyadic squared distances <= declared max_displacement squared; no motion tolerance is added; saturated bounds may reject; exact placement requires existing equality and all source-contact guards still apply"},
                "limits":{"target_faces_or_edges":256,"loops":16,"loop_corners":128,"resample_multiplier":8,"resample_generated_vertices":2048,"resample_generated_faces":4096,"bridge_generated_quads":256,"stitch_max_displacement":1e6,"features":32,"batch_edits":32},
                "face_roles":match operation {"precise_cap_boundary"=>json!(["faces","cap","loop_I"]),"precise_resample_boundary"=>json!(["faces","replaced","loop_I"]),"precise_bridge_loops"=>json!(["faces","loop_I"]),_=>json!(["faces"])},
                "vertex_roles":match operation {"precise_open_boundary"=>json!(["boundary","boundary_I"]),"precise_resample_boundary"=>json!(["loop_I","originals","new"]),"precise_bridge_loops"=>json!(["loop_I.first","loop_I.second"]),"precise_stitch_loops"=>json!(["loop_I","kept"]),_=>json!(["loop_I"])},
                "edge_roles":match operation {"precise_open_boundary"=>json!(["boundary","boundary_I"]),"precise_bridge_loops"=>json!(["loop_I.first","loop_I.second"]),_=>json!(["loop_I"])},
                "loop_role_order":"open output boundary_I loops use minimum persistent vertex ID order; all other loop_I roles follow declared exact anchor-array order; semantic hole names are not inferred or transferred",
                "attribute_policy":"retained source fields remain exact; split faces interpolate their represented source charts; generated cap/bridge charts use declared material/shading; stitch preserves per-face corner fields, combines seam markers and rejects conflicting crease weights before publication",
                "feature_stack":feature_stack_metadata()
            },
            "schemas":{"selection_operation":selection_schema,"operation":Value::Null,"program_edit":Value::Null,"program_action":Value::Null}
        }));
    }
    if matches!(
        operation,
        "precise_revolve" | "precise_profile_sweep" | "precise_loft" | "precise_open_sweep"
    ) {
        let command_schema = mesh_document::schema::focused_schema(
            &serde_json::to_value(schemars::schema_for!(mesh_document::Command))?,
            "command",
            operation,
        )
        .ok_or("missing precise constructor command schema")?;
        return Ok(json!({
            "schema_version":1,"operation":operation,"geometry":"precise_polygon_mesh_v1",
            "requires_precise_session":true,"preflight_supported":false,
            "contract":{
                "selection":"independent constructor; no mesh target; append to current precise content",
                "parameters":"authored f64 source points, profile rings or ordered sections; complete typed revolve/path sweep/loft parameters; see document_command schema",
                "constraints":["immutable authored source coordinates and section correspondence; finite binary64 arithmetic; audit scale is the minimum of final mesh triangle edge/altitude feature and conservative exact-dyadic authored section edge/clearance bounds; anchors and generated targets remain within 1e8 times that scale and each recipe coordinate error is at most 2e-6 times that scale", "bounded sampled construction with topology, precision, attribute, intersection and resource validation before publication", "configured executor compensated f32 recipes anchored in authored f64 coordinates; no ordinary Scalar program conversion", "feature edits preserve source, constructor kind, path station domain and loft section domain; downstream count-checked targets resolve again"],
                "native_capability":"precise_constructors_v1",
                "numerical_contract":{
                    "audit_scale":"minimum of final mesh triangle edge lengths/altitudes (including retained source) and conservative power-of-two lower bounds on authored section edge lengths and endpoint-to-segment clearances",
                    "authored_clearance":"exact dyadic binary64 distances include nonadjacent boundary segments and nonshared endpoints of adjacent segments, guarding reversing hairpins; every immutable loft section is audited, including uncapped constructions",
                    "maximum_anchor_or_target_coordinate_to_scale_ratio":1e8,
                    "maximum_recipe_coordinate_error_to_scale_ratio":2e-6,
                    "unrepresentable_clearance":"a nonpositive or nonfinite conservative bound rejects; authored coordinates, correspondence and targets are preserved"
                },
                "limits":{"profile_corners":64,"holes":16,"path_stations":64,"loft_sections":32,"revolve_segments":64,"generated_faces":8192},
                "face_roles": match operation {
                    "precise_revolve" => json!(["faces","sides","start_cap","end_cap","surfaces.edge_I"]),
                    "precise_open_sweep" => json!(["faces","sides","row_K","ring_K.segment_I"]),
                    _ => json!(["faces","sides","start_cap","end_cap","outer_walls","hole_walls.NAME","row_K","ring_K.segment_I"])
                },
                "vertex_roles": if operation == "precise_open_sweep" {json!(["row_K","start","end","left","right"])} else {json!(["row_K","start","end"])},
                "edge_roles": if operation == "precise_open_sweep" {json!(["start","end","left","right"])} else {json!(["start","end"])},
                "role_scope":"row and segment indices address normalized authored correspondence; cap roles are empty without caps; start/end name existing section perimeter edges even for capped constructors; full-turn revolve aliases end to start and omits the collapsed axial section edge; left/right are open-section endpoints only",
                "source_semantics":match operation {
                    "precise_revolve" => "closed radial-height section about local +Z; nonnegative radii; zero or exactly two adjacent exact zero-radius source corners, shared as axis poles; angle is positive at most 360 degrees; segments 3..64 with angular step below 180 degrees",
                    "precise_profile_sweep" => "closed XY profile with optional holes; 2..64 explicit path stations; projected up is local Y and frames use averaged chord tangents with shortest transport; detail_roles must be false",
                    "precise_loft" => "2..32 immutable XY sections with matching ordered hole names/corner counts and consistent material/shading/optional channels; strictly increasing editable Z heights; detail_roles must be false",
                    _ => "open physical XY section; 2..64 explicit path stations; projected up is local Y and frames use averaged chord tangents with shortest transport; no implicit closing segment or caps"
                },
                "attribute_policy":"authored source material, shading, optional colors and UV1 retained through generated local charts; generated seams and creases follow the constructor contract; unrelated components unchanged",
                "feature_stack":feature_stack_metadata()
            },
            "schemas":{"document_command":command_schema,"operation":Value::Null,"selection_operation":Value::Null,"program_edit":Value::Null,"program_action":Value::Null}
        }));
    }
    if matches!(
        operation,
        "precise_rounded_solid_detail" | "precise_rim_fillet"
    ) {
        let selection_schema = mesh_document::schema::focused_schema(
            &serde_json::to_value(schemars::schema_for!(mesh_document::SelectionOperation))?,
            "kind",
            operation,
        )
        .ok_or("missing precise rounded selection schema")?;
        let rim = operation == "precise_rim_fillet";
        return Ok(json!({
            "schema_version":1,"operation":operation,"geometry":"precise_polygon_mesh_v1",
            "requires_precise_session":true,"preflight_supported":false,
            "contract":{
                "selection":if rim { "1..=64 count-checked coplanar cap or annular rim faces bordering straight normal-extruded quad walls; boundary selects outer or inner perimeter" } else { "1..=64 count-checked coplanar consistently oriented triangle/quad faces forming a disk; through requires a separate count-checked parallel opposite-facing exit disk" },
                "parameters":if rim { "complete authored f64 radius, u32 segments and outer/inner boundary" } else { "complete authored f64 rectangular world-space profile points, corner_radius and corner_segments; pocket depth/pad height and rim/base radii, through rim radius; complete u32 segments" },
                "constraints":["closed oriented source and result; exact binary64 shell orientation/nesting certification, topology, precision, attributes, contacts and resource guards before atomic publication", "bounded segmented circular bands and connected corner patches; sharp rim corners use miter transitions; this is not a general rolling-ball or arbitrary-edge fillet", "finite physical dimensions and radii must fit the footprint, selected planar region, straight walls and remaining material; unsupported overlap or degenerate bands reject", "configured executor uses compensated f32 recipes anchored in immutable authored f64 coordinates; reference execution must be selected explicitly", "feature edits preserve construction kind, authored corner count, target/exit and rim boundary; segment counts are editable and all downstream count-checked targets resolve again"],
                "attribute_policy":if rim { "retained cap and side face material/shading/UV0/UV1/colors remain exact; selected region requires uniform material/shading and consistent optional UV1/color presence; generated bands use unit per-face UV0/UV1 charts and sampled source colors; unrelated topology and attributes remain exact" } else { "selected disk requires uniform material/shading and continuous common affine UV0/UV1/colors under existing 2e-6 field-relative residual; remeshed planar regions interpolate those fields, while generated wall/fillet bands inherit material/shading, unit per-face UV0/UV1 charts and sampled source colors; unrelated topology and attributes remain exact" },
                "native_capability":"precise_rounded_solid_detailing_v1",
                "limits":{"selected_faces":64,"exit_faces":64,"region_boundary_corners":64,"authored_profile_corners":4,"minimum_segments":2,"maximum_segments":16,"features":32,"closed_shells":32,"nesting_triangle_ray_tests":1000000,"nesting_ray_directions":64,"depth_or_height_or_radius":1e6,"recipe_coordinate_feature_scale_ratio":1e8,"affine_field_relative_residual":2e-6},
                "face_roles":if rim { json!(["faces","surface","walls","fillet","rim_fillet","corner_patch"]) } else { json!(["faces","surface","exit_surface","walls","floor","top","fillet","rim_fillet","base_fillet","corner_patch"]) },
                "vertex_roles":if rim { json!(["lower","upper"]) } else { json!(["opening","terminal"]) },
                "edge_roles":if rim { json!(["lower","upper"]) } else { json!(["opening","terminal"]) },
                "feature_stack":feature_stack_metadata()
            },
            "schemas":{"selection_operation":selection_schema,"operation":Value::Null,"program_edit":Value::Null,"program_action":Value::Null}
        }));
    }
    if operation == "precise_rim_chamfer" {
        let selection_schema = mesh_document::schema::focused_schema(
            &serde_json::to_value(schemars::schema_for!(mesh_document::SelectionOperation))?,
            "kind",
            operation,
        )
        .ok_or("missing precise rim chamfer selection schema")?;
        return Ok(json!({
            "schema_version":1,"operation":operation,"geometry":"precise_polygon_mesh_v1",
            "requires_precise_session":true,"preflight_supported":false,
            "contract":{
                "selection":"1..=64 count-checked coplanar triangle/quad cap or annular rim faces; boundary chooses outer perimeter or one inner opening",
                "parameters":"positive finite f64 width; outer/inner boundary fixed in feature stacks",
                "constraints":["source and result require closed two-face edge incidence and exact binary64 shell orientation/nesting certification; outer shells point outward and nested shells alternate orientation", "selected perimeter borders straight normal-extruded quad walls with supported manifold corner incidence", "physical 45-degree planar chamfer; positive finite width <=1e6, smaller than all sidewall heights, must preserve valid inset region", "configured executor compensated f32 recipes; source topology, precision, attributes and contacts validate before atomic publication; recipe anchor/target coordinate magnitudes <=1e8 times the complete result feature scale"],
                "native_capability":"precise_solid_detailing_v1",
                "limits":{"selected_faces":64,"region_boundary_corners":64,"closed_shells":32,"nesting_triangle_ray_tests":1000000,"nesting_ray_directions":64,"width":1e6,"recipe_coordinate_feature_scale_ratio":1e8},
                "face_roles":["faces","surface","walls","chamfer"],
                "vertex_roles":["lower","upper"],"edge_roles":["lower","upper"],
                "attribute_policy":"retained surface/side face IDs and material/shading/corner fields; selected faces require uniform material/shading and consistent optional UV1/color presence; selected region edges forbid nonzero creases; surface boundary references replace with inset vertices; original perimeter moves down along walls; new bevel quads use unit UV charts and source-sampled colors",
                "feature_stack":feature_stack_metadata()
            },
            "schemas":{"selection_operation":selection_schema,"operation":Value::Null,"program_edit":Value::Null,"program_action":Value::Null}
        }));
    }
    if operation == "precise_solid_detail" {
        let selection_schema = mesh_document::schema::focused_schema(
            &serde_json::to_value(schemars::schema_for!(mesh_document::SelectionOperation))?,
            "kind",
            operation,
        )
        .ok_or("missing precise solid detail selection schema")?;
        return Ok(json!({
            "schema_version":1,"operation":operation,"geometry":"precise_polygon_mesh_v1",
            "requires_precise_session":true,"preflight_supported":false,
            "contract":{
                "selection":"1..=64 count-checked coplanar consistently oriented triangle/quad faces forming one disk; through requires a separate count-checked parallel opposite-facing exit disk",
                "parameters":"authored f64 world-space profile points; pocket depth, pad height and physical chamfer; through depth follows explicit exit plane; complete schemas describe typed parameters",
                "constraints":["source and result require closed two-face edge incidence and exact binary64 shell orientation/nesting certification; outer shells point outward and nested shells alternate orientation", "selected regions have uniform material/shading, continuous shared corner fields and consistent optional UV1/color presence; each entry/exit region requires common affine UV0, optional UV1 and color charts with residual <=2e-6 times max(1, maximum absolute field component); erased internal edges forbid nonzero creases; profile strictly inside entry and (for through) projected exit region", "positive finite depth/height <=1e6, including derived through depth, and 0 <= physical chamfer < depth/height; no general Boolean, curved-surface cut or arbitrary edge bevel", "configured executor compensated f32 recipes anchored in immutable f64 source positions; topology, contact, precision and attributes validate before atomic publication; recipe anchor/target coordinate magnitudes <=1e8 times the complete result feature scale", "live precise stacks keep kind and targets immutable; edits replace complete parameters and optionally the complete f64 detail profile with unchanged corner count"],
                "attribute_policy":"source face fields transferred through planar remeshing only after the common affine UV0/UV1/color chart check within 2e-6 field-relative residual; walls/chamfers inherit source material/shading and bounded UV/color fields; unaffected topology and attributes retained",
                "native_capability":"precise_solid_detailing_v1",
                "limits":{"selected_faces":64,"exit_faces":64,"region_boundary_corners":64,"profile_corners":32,"features":32,"closed_shells":32,"nesting_triangle_ray_tests":1000000,"nesting_ray_directions":64,"depth_or_height":1e6,"recipe_coordinate_feature_scale_ratio":1e8,"affine_field_relative_residual":2e-6},
                "face_roles":["faces","surface","exit_surface","walls","floor","top","chamfer"],
                "vertex_roles":["opening","terminal"],"edge_roles":["opening","terminal"],
                "feature_stack":feature_stack_metadata()
            },
            "schemas":{"selection_operation":selection_schema,"operation":Value::Null,"program_edit":Value::Null,"program_action":Value::Null}
        }));
    }
    if operation == "precise_profile_solid" {
        let command_schema = mesh_document::schema::focused_schema(
            &serde_json::to_value(schemars::schema_for!(mesh_document::Command))?,
            "command",
            "precise_profile_solid",
        )
        .ok_or("missing precise profile solid command schema")?;
        return Ok(json!({
            "schema_version":1,"operation":operation,"geometry":"precise_polygon_mesh_v1",
            "requires_precise_session":true,"preflight_supported":false,
            "contract":{
                "selection":"independent constructor; no mesh target; append to current precise content",
                "parameters":"immutable authored f64 XY outer and named hole loops; draft height/top_offset, complete stepped stations, or hollow stations/wall/floor; full schemas describe typed fields",
                "constraints":["finite authored f64 source coordinates and construction parameters", "bounded valid simple disjoint oriented profile rings; station elevations and offset feasibility remain checked", "configured executor compensated f32 recipes anchored in immutable authored f64 profile; host independently validates publication", "precise feature stacks edit full parameters only and keep construction kind, profile, order, names and targets immutable"],
                "attribute_policy":"source material/shading/colors preserved on generated profile regions; local XY cap UVs relative to the first normalized outer corner and unit sidewall charts; generated edges seam=true/crease=0; unrelated mesh attributes remain unchanged",
                "native_capability":"precise_profile_solids_v1",
                "limits":{"total_corners":64,"holes":16,"stations":16,"features":32},
                "face_roles":["faces","top","bottom","outer_walls","hole_walls","hole_walls.NAME","inner_walls","rim","floor","station_I"],
                "detail_roles":"opt-in profile.detail_roles=true adds stable station/segment wall names and sparse cap-triangle names from normalized source-corner identities, using colex rank a+C(b,2)+C(c,3) for sorted corner indices a<b<c; a missing triangle after topology changes rejects a downstream target instead of retargeting it; requires precise_solid_detailing_v1; default omitted preserves earlier native roles and replay",
                "vertex_roles":[],"edge_roles":[],
                "feature_stack":feature_stack_metadata()
            },
            "schemas":{"document_command":command_schema,"selection_operation":Value::Null,"operation":Value::Null,"program_edit":Value::Null,"program_action":Value::Null}
        }));
    }
    if matches!(operation, "precise_place" | "precise_quad_shell") {
        let selection_schema = mesh_document::schema::focused_schema(
            &serde_json::to_value(schemars::schema_for!(mesh_document::SelectionOperation))?,
            "kind",
            operation,
        )
        .ok_or("missing precise selection schema")?;
        let placement = operation == "precise_place";
        return Ok(json!({
            "schema_version":1,"operation":operation,"geometry":"precise_polygon_mesh_v1","requires_precise_session":true,"preflight_supported":false,
            "contract":{
                "selection":if placement {"1..=100000 unique faces covering complete vertex-connected components; no partial shared vertices"} else {"1..=1024 unique faces in one edge-connected oriented sheet; all selected faces must be quads"},
                "constraints":["authored f64 parameters and immutable source anchors","configured executor compensated f32 recipes; unchanged dimension-relative 2e-6 placement guard","whole candidate topology, contacts and attributes validate before publication"],
                "parameters":if placement {json!({"matrix":"finite f64 3x3 proper rotation; orthonormal and determinant +1 within 1e-12","offset":"finite f64 translation; source and offset <= source feature * 1e8; targets <= min(source selected, final global) feature * 1e8"})} else {json!({"thickness":"positive finite f64","placement":"outward, inward or centered along source area-weighted normals","weights":"0..=16384 unique selected vertex IDs with positive finite f64 weights; omitted vertices weight 1; thickness multiplies weight"})},
                "limits":if placement {json!({"faces":100000,"vertices":100000,"derived_triangles":1000000})} else {json!({"source_faces":4096,"source_vertices":16384,"source_edges":32768,"source_triangles":16384,"selected_faces":1024,"result_faces":32768,"result_vertices":32768,"result_edge_incidences":98304})},
                "attribute_policy":if placement {"all IDs, topology, UV0/UV1, colors, materials, shading, edge seams and creases unchanged"} else {"front/back inherit source material, shading and corner fields; rims inherit owner material/shading, physical UV charts and endpoint fields; retained edge attributes preserved"},
                "face_roles":if placement {json!(["faces"])} else {json!(["faces","front","back","rim"])},
                "vertex_roles":if placement {json!(["vertices"])} else {json!(["front","back"])},
                "edge_roles":if placement {json!([])} else {json!(["hole.NAME.front","hole.NAME.back"])},
                "native_capability":if placement {"precise_rigid_placement_v1"} else {"precise_quad_shell_v1"}
                ,"feature_stack":feature_stack_metadata()
            },"schemas":{"selection_operation":selection_schema,"operation":Value::Null,"program_edit":Value::Null}
        }));
    }

    if s.precise.is_some()
        && !matches!(
            operation,
            "dimensional_profile_junction"
                | "subdivide"
                | "boundary_blending_rows"
                | "subdivision_constrained_fair"
                | "subdivision_surface_fit"
        )
    {
        return Err("operation unsupported in precise_polygon_mesh_v1".into());
    }
    let mut v = agent_api::describe_operation(operation)?;
    if s.precise.is_none() {
        return Ok(v);
    }
    if operation == "subdivision_surface_fit" {
        v["contract"]["precise_geometry"] = capability_metadata(true);
        return Ok(v);
    }
    v["geometry"] = json!("precise_polygon_mesh_v1");
    v["preflight_supported"] = json!(false);
    v["detailed_patch_support"] = json!(false);
    v["inspection_envelope"] = Value::Null;
    v["schemas"]["inspection_request"] = Value::Null;
    if matches!(
        operation,
        "boundary_blending_rows" | "subdivision_constrained_fair"
    ) {
        v["contract"]["native_capability"] = json!("precise_polygon_mesh_v1");
        v["contract"]["precise_geometry"] = capability_metadata(true);
        v["contract"]["precise_constraints"] = json!([
            "Canonical source positions and authored physical targets remain f64. Configured executor performs compensated f32 local addition; decoded geometry must meet target-feature-relative placement error 2e-6 and coordinate/feature conditioning 1e8.",
            "Topology, attributes, selection boundaries, explicit pins and exterior vertices remain unchanged. Source-relative displacement, conservative surface-distance and persisted operation-specific checks run before publication.",
            "Constrained fairing accepts position constraints only; nonempty frame/view constraints reject. Solver controls and barycentric weights retain their existing typed f32 schema. Patches remain bounded to 64 faces and 81 vertices."
        ]);
        if operation == "subdivision_constrained_fair" {
            let schema = serde_json::to_value(schemars::schema_for!(Request))?;
            v["schemas"]["inspection_request"] = mesh_document::schema::focused_schema(
                &schema,
                "command",
                "precise_inspect_fairing",
            )
            .ok_or("missing precise inspection schema")?;
            v["inspection_envelope"] = json!({"command":"precise_inspect_fairing","expected_revision":"current precise revision","executor":"cpu_planning_reference","published":false});
            v["contract"]["constraints"][2] = json!(
                "Use precise_inspect_fairing with expected_revision for read-only CPU planning diagnostics. Published operations use the configured executor and independently validate decoded geometry."
            );
            v["contract"]["constraints"][5] = json!(
                "Canonical targets remain f64; compensated local recipes must meet the shared feature-relative 2e-6 placement cap. max_quantization_error measures actual decoded-to-canonical reconstruction error. Decoded projected residual, target error, objective, motion, conservative distance and orientation checks are mandatory."
            );
            v["contract"]["constraints"][6] = json!(
                "Adds finite vertex/edge bending to position constraints. Frame and view constraints are unsupported and reject. Bending must strictly decrease by at least min_bending_reduction."
            );
        }
        v["schemas"]["program_edit"] = Value::Null;
        v["schemas"]["program_action"] = Value::Null;
        v["program_usage"] = json!("programs unavailable in precise_polygon_mesh_v1");
        v["usage"] = json!(
            "precise_apply/prepare using count-checked named/output face targets; sample faces and pins resolve from precise named selections/output roles"
        );
        return Ok(v);
    }
    if operation == "subdivide" {
        v["contract"]["native_capability"] = json!("precise_polygon_mesh_v1");
        v["contract"]["constraints"][3] = json!(
            "CPU evaluates at most 64-term anchored f64 stencils on validated canonical f64 complete components. Binary crease values remain exactly 0 or 1; boundary masks remain unchanged. Publication must meet both unchanged source-edge-relative error 1e-5 and the additional shared target-feature-relative error 2e-6, with unchanged coordinate/edge conditioning 1e8. Configured compensated f32 local additions return sum/roundoff; host decoding uses immutable f64 anchor + (f64(sum)+f64(roundoff))."
        );
        v["contract"]["attribute_policy"] = json!(
            "Retain parent material/shading, child UV0 corner interpolation and UV1/color transfer; preserve seams and binary creases on child boundary edges. Unsupported partial components or fractional creases reject atomically."
        );
        v["contract"]["precise_geometry"] = capability_metadata(true);
        v["schemas"]["program_edit"] = Value::Null;
        v["schemas"]["program_action"] = Value::Null;
        v["program_usage"] = json!("programs unavailable in precise_polygon_mesh_v1");
        v["usage"] = json!(
            "precise_apply/prepare with count-checked named/output apply_to_target selecting complete components"
        );
        return Ok(v);
    }
    // Keep the dimensional operation's topology, authored controls, numbered
    // limits, output roles and attribute policy; only storage-specific claims differ.
    v["contract"]["native_capability"] = json!("precise_polygon_mesh_v1");
    if let Some(constraints) = v["contract"]["constraints"].as_array_mut() {
        for constraint in constraints.iter_mut() {
            if let Some(text) = constraint.as_str() {
                *constraint = json!(
                    text.replace("curved_dimensional_sections_v1", "precise_polygon_mesh_v1")
                        .replace("dimensional_normal_charts_v1", "precise_polygon_mesh_v1")
                );
            }
        }
        constraints[4] = json!(
            "Dimensional guides shape the unchanged original source using authored f64 arithmetic. Logical positions remain f64; immutable source f64 anchors and executor-computed compensated f32 local-addition sum/roundoff replace world-f32 placement; host decoding is anchor + (f64(sum) + f64(roundoff)). Original topology, attribute, contact, operand-conditioning, source-distance and dimension-relative placement guards remain enforced on decoded publication. Core construction preserves surrounding bands and uses its own geometry audits. max_motion bounds original-coarse shaping and combined alternating-core displacement; new quartet vertices have no original-vertex correspondence and use original-to-final conservative max_distance. Both bounds remain positive finite physical values at most 1e6. Primary targets independently count-check 1..256 faces. Exact f64 controls and source identity survive precise native recovery; construction programs are unavailable."
        );
        constraints[5] = json!(
            "Successful construction does not promise analytic continuity or a quality gain. Precise boundary_blending_rows and position-constrained subdivision_constrained_fair can compose after construction; successful finishing does not promise passage of an independent surface-quality gate. Shelling and exports remain unsupported."
        );
    }
    v["contract"]["example"] = Value::Null;
    v["contract"]["example_note"] = json!(
        "The legacy example omits required precise normal-offset background and physical bands. Use docs/precise-modeling.md and scripts/verify_precise_dimensional_panel.py with the unchanged retained source."
    );
    v["examples"]["direct_operation"] = Value::Null;
    v["contract"]["precise_geometry"] = capability_metadata(true);
    v["schemas"]["program_edit"] = Value::Null;
    v["schemas"]["program_action"] = Value::Null;
    v["program_usage"] = json!("programs unavailable in precise_polygon_mesh_v1");
    v["usage"] = json!(
        "precise_apply/prepare with count-checked named/output apply_to_target; ordinary apply and programs unavailable"
    );
    Ok(v)
}

#[cfg(test)]
const FULL_CAPABILITIES: Request = Request::Capabilities {
    detail: crate::protocol::CapabilitiesDetail::Full,
};

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn precise_rounded_discovery_and_f64_edit_protocol_recovery() {
        let mut s = Session::new(true).unwrap();
        for operation in ["precise_rounded_solid_detail", "precise_rim_fillet"] {
            let description = s
                .execute(Request::DescribeOperation {
                    operation: operation.into(),
                    detail: Default::default(),
                })
                .unwrap();
            assert_eq!(description["requires_precise_session"], true);
            assert_eq!(
                description["contract"]["native_capability"],
                "precise_rounded_solid_detailing_v1"
            );
            assert_eq!(
                description["schemas"]["selection_operation"]["properties"]["kind"]["const"],
                operation
            );
            assert!(description["schemas"]["program_action"].is_null());
            assert!(
                s.execute(FULL_CAPABILITIES).unwrap()["precise_only_operations"][operation]
                    .is_object()
            );
        }
        for command in ["precise_apply", "precise_prepare"] {
            let schema = s
                .execute(Request::DescribeCommand {
                    detail: crate::protocol::ResponseDetail::Full,
                    scope: None,
                    command_name: command.into(),
                })
                .unwrap()
                .to_string();
            for action in [
                "edit_rounded_solid_detail",
                "edit_rim_fillet",
                "corner_radius",
                "base_radius",
            ] {
                assert!(schema.contains(action), "{action}");
            }
        }
        s.execute(Request::PreciseBegin {
            expected_revision: 0,
        })
        .unwrap();
        let commands: Vec<DocumentCommand> = serde_json::from_value(json!([{
            "command":"precise_feature_stack","action":{"action":"define","features":[
                {"name":"body","operation":{"operation":"profile_solid","profile":{"outer":[[0,0],[6,0],[6,6],[0,6]],"material":3,"uv1":true},"params":{"kind":"draft","height":3,"top_offset":0}}},
                {"name":"pocket","target":{"source":{"kind":"named","name":"body.top"},"entity_kind":"face","min_count":2,"max_count":2},"operation":{"operation":"rounded_solid_detail","profile":{"points":[[1.123456789012345,1,3],[3.123456789012345,1,3],[3.123456789012345,2,3],[1.123456789012345,2,3]],"corner_radius":0.25,"corner_segments":3},"params":{"kind":"pocket","depth":0.6,"rim_radius":0.1,"base_radius":0.1,"segments":3}}}
            ]}
        }])).unwrap();
        let before = s.execute(Request::PreciseGetMesh {}).unwrap();
        let prepared = s
            .execute(Request::PrecisePrepare {
                request_id: "rounded".into(),
                expected_revision: 0,
                commands: commands.clone(),
            })
            .unwrap();
        assert_eq!(s.execute(Request::PreciseGetMesh {}).unwrap(), before);
        s.execute(Request::PreciseDiscard {
            token: prepared["token"].as_str().unwrap().into(),
        })
        .unwrap();
        s.execute(Request::PreciseApply {
            request_id: "rounded".into(),
            expected_revision: 0,
            commands: commands.clone(),
        })
        .unwrap();
        assert_eq!(
            s.execute(Request::PreciseApply {
                request_id: "rounded".into(),
                expected_revision: 0,
                commands
            })
            .unwrap()["receipt"]["replayed"],
            true
        );
        let inspected = s
            .execute(Request::PreciseInspectFeatures {
                expected_revision: 1,
            })
            .unwrap();
        assert_eq!(
            inspected["report"]["features"][1]["operation"]["profile"]["points"][0][0],
            1.123456789012345
        );
        let edit: Vec<DocumentCommand> = serde_json::from_value(json!([{"command":"precise_feature_stack","action":{"action":"edit_batch","edits":[{"action":"edit_rounded_solid_detail","name":"pocket","params":{"kind":"pocket","depth":0.8,"rim_radius":0.15,"base_radius":0.1,"segments":4}}]}}])).unwrap();
        s.execute(Request::PreciseApply {
            request_id: "edit".into(),
            expected_revision: 1,
            commands: edit,
        })
        .unwrap();
        assert_eq!(
            s.execute(Request::PreciseInspectFeatures {
                expected_revision: 2
            })
            .unwrap()["report"]["features"][1]["operation"]["params"]["segments"],
            4
        );
        let native = s.precise.as_ref().unwrap().to_json().unwrap();
        assert_eq!(
            PreciseDocumentV1::from_json(&native)
                .unwrap()
                .to_json()
                .unwrap(),
            native
        );
        s.execute(Request::PreciseUndo {
            expected_revision: 2,
        })
        .unwrap();
        assert_eq!(
            s.execute(Request::PreciseInspectFeatures {
                expected_revision: 3
            })
            .unwrap()["report"]["features"][1]["operation"]["params"]["segments"],
            3
        );
        s.execute(Request::PreciseRedo {
            expected_revision: 3,
        })
        .unwrap();
        assert_eq!(
            s.execute(Request::PreciseInspectFeatures {
                expected_revision: 4
            })
            .unwrap()["report"]["features"][1]["operation"]["params"]["segments"],
            4
        );
    }
    #[test]
    fn precise_feature_batch_discovery_and_protocol_round_trip() {
        let mut s = Session::new(true).unwrap();
        let caps = s.execute(FULL_CAPABILITIES).unwrap();
        let metadata = &caps["precise_geometry"]["feature_stack"]["batch_edits"];
        assert_eq!(metadata["minimum_edits"], 1);
        assert_eq!(metadata["maximum_edits"], 32);
        assert_eq!(metadata["distinct_feature_names"], true);
        assert_eq!(
            metadata["native_capability"],
            "precise_feature_batch_edits_v1"
        );
        assert!(
            s.execute(Request::Schema {})
                .unwrap()
                .to_string()
                .contains("edit_batch")
        );
        assert!(
            s.execute(Request::DescribeCommand {
                detail: crate::protocol::ResponseDetail::Full,
                scope: None,
                command_name: "precise_apply".into()
            })
            .unwrap()
            .to_string()
            .contains("edit_batch")
        );
        s.execute(Request::PreciseBegin {
            expected_revision: 0,
        })
        .unwrap();
        let commands: Vec<DocumentCommand> = serde_json::from_value(json!([{
            "command":"precise_feature_stack","action":{"action":"define","features":[
                {"name":"body","operation":{"operation":"profile_solid","profile":{"outer":[[0,0],[6,0],[6,6],[0,6]]},"params":{"kind":"draft","height":3,"top_offset":0}}},
                {"name":"pocket","target":{"source":{"kind":"named","name":"body.top"},"entity_kind":"face","min_count":2,"max_count":2},"operation":{"operation":"solid_detail","profile":{"points":[[1,1,3],[2,1,3],[2,2,3],[1,2,3]]},"params":{"kind":"pocket","depth":0.5,"chamfer":0.05}}}
            ]}
        }])).unwrap();
        s.execute(Request::PreciseApply {
            request_id: "define".into(),
            expected_revision: 0,
            commands,
        })
        .unwrap();
        let edits = json!([{
            "command":"precise_feature_stack","action":{"action":"edit_batch","edits":[
                {"action":"edit_profile_solid","name":"body","params":{"kind":"draft","height":4.123456789012345,"top_offset":0.0}},
                {"action":"edit_solid_detail","name":"pocket","params":{"kind":"pocket","depth":0.75,"chamfer":0.1},"profile":{"points":[[1.0,1.0,4.123456789012345],[2.0,1.0,4.123456789012345],[2.0,2.0,4.123456789012345],[1.0,2.0,4.123456789012345]]}}
            ]}
        }]);
        let commands: Vec<DocumentCommand> = serde_json::from_value(edits.clone()).unwrap();
        assert_eq!(serde_json::to_value(&commands).unwrap(), edits);
        let prepared = s
            .execute(Request::PrecisePrepare {
                request_id: "batch".into(),
                expected_revision: 1,
                commands: commands.clone(),
            })
            .unwrap();
        let before = s
            .execute(Request::PreciseInspectFeatures {
                expected_revision: 1,
            })
            .unwrap();
        assert_eq!(
            before["report"]["features"][0]["operation"]["params"]["height"],
            3.0
        );
        let committed = s
            .execute(Request::PreciseCommit {
                token: prepared["token"].as_str().unwrap().into(),
            })
            .unwrap();
        assert_eq!(
            committed["receipt"]["provenance"].as_array().unwrap().len(),
            3
        );
        let after = s
            .execute(Request::PreciseInspectFeatures {
                expected_revision: 2,
            })
            .unwrap();
        assert_eq!(
            after["report"]["features"][0]["operation"]["params"]["height"],
            4.123456789012345
        );
        assert_eq!(
            after["report"]["features"][1]["operation"]["profile"]["points"][0][2],
            4.123456789012345
        );
        assert_eq!(
            s.execute(Request::PreciseApply {
                request_id: "batch".into(),
                expected_revision: 1,
                commands
            })
            .unwrap()["receipt"]["replayed"],
            true
        );
        let native = s.precise.as_ref().unwrap().to_json().unwrap();
        assert!(native.contains("precise_feature_batch_edits_v1"));
        assert_eq!(
            PreciseDocumentV1::from_json(&native)
                .unwrap()
                .to_json()
                .unwrap(),
            native
        );
    }
    #[test]
    fn precise_solid_detail_discovery_schema_inspection_and_recovery() {
        let mut s = Session::new(true).unwrap();
        let description = describe_operation(&s, "precise_solid_detail").unwrap();
        assert_eq!(
            description["contract"]["native_capability"],
            "precise_solid_detailing_v1"
        );
        assert_eq!(
            description["schemas"]["selection_operation"]["properties"]["kind"]["const"],
            "precise_solid_detail"
        );
        assert_eq!(description["contract"]["limits"]["closed_shells"], 32);
        assert_eq!(
            description["contract"]["limits"]["nesting_triangle_ray_tests"],
            1000000
        );
        assert_eq!(
            description["contract"]["limits"]["nesting_ray_directions"],
            64
        );
        assert_eq!(description["contract"]["limits"]["depth_or_height"], 1e6);
        assert_eq!(
            description["contract"]["limits"]["recipe_coordinate_feature_scale_ratio"],
            1e8
        );
        assert_eq!(
            description["contract"]["limits"]["affine_field_relative_residual"],
            2e-6
        );
        assert!(
            description["contract"]["constraints"]
                .as_array()
                .unwrap()
                .iter()
                .any(|constraint| constraint.as_str().unwrap().contains("common affine UV0"))
        );
        assert!(
            description["contract"]["constraints"]
                .as_array()
                .unwrap()
                .iter()
                .any(|constraint| constraint
                    .as_str()
                    .unwrap()
                    .contains("exact binary64 shell orientation/nesting"))
        );
        assert!(description["schemas"]["program_action"].is_null());
        assert!(s.execute(FULL_CAPABILITIES).unwrap()["precise_only_operations"]["precise_solid_detail"].is_object());
        let schema = s.execute(Request::Schema {}).unwrap().to_string();
        assert!(schema.contains("edit_solid_detail"));
        assert!(schema.contains("precise_solid_detail"));
        let command = s
            .execute(Request::DescribeCommand {
                detail: crate::protocol::ResponseDetail::Full,
                scope: None,
                command_name: "precise_apply".into(),
            })
            .unwrap()
            .to_string();
        assert!(command.contains("edit_solid_detail"));
        s.execute(Request::PreciseBegin {
            expected_revision: 0,
        })
        .unwrap();
        let target = json!({"source":{"kind":"named","name":"body.top"},"entity_kind":"face","min_count":2,"max_count":2});
        let commands: Vec<DocumentCommand> = serde_json::from_value(json!([{
            "command":"precise_feature_stack","action":{"action":"define","features":[
                {"name":"body","operation":{"operation":"profile_solid","profile":{"outer":[[0,0],[6,0],[6,6],[0,6]],"material":3,"uv1":true},"params":{"kind":"draft","height":3,"top_offset":0}}},
                {"name":"pocket","target":target,"operation":{"operation":"solid_detail","profile":{"points":[[1.123456789012345,1,3],[2.123456789012345,1,3],[2.123456789012345,2,3],[1.123456789012345,2,3]]},"params":{"kind":"pocket","depth":0.5,"chamfer":0.05}}}
            ]}
        }])).unwrap();
        let before = s.execute(Request::PreciseGetMesh {}).unwrap();
        let prepared = s
            .execute(Request::PrecisePrepare {
                request_id: "detail".into(),
                expected_revision: 0,
                commands: commands.clone(),
            })
            .unwrap();
        assert_eq!(s.execute(Request::PreciseGetMesh {}).unwrap(), before);
        s.execute(Request::PreciseDiscard {
            token: prepared["token"].as_str().unwrap().into(),
        })
        .unwrap();
        assert!(
            s.execute(Request::PreciseCommit {
                token: prepared["token"].as_str().unwrap().into()
            })
            .is_err()
        );
        s.execute(Request::PreciseApply {
            request_id: "detail".into(),
            expected_revision: 0,
            commands: commands.clone(),
        })
        .unwrap();
        assert_eq!(
            s.execute(Request::PreciseApply {
                request_id: "detail".into(),
                expected_revision: 0,
                commands
            })
            .unwrap()["receipt"]["replayed"],
            true
        );
        let inspected = s
            .execute(Request::PreciseInspectFeatures {
                expected_revision: 1,
            })
            .unwrap();
        assert_eq!(
            inspected["report"]["features"][1]["operation"]["profile"]["points"][0][0],
            1.123456789012345
        );
        let edit: Vec<DocumentCommand> = serde_json::from_value(json!([{"command":"precise_feature_stack","action":{"action":"edit_solid_detail","name":"pocket","params":{"kind":"pocket","depth":0.75,"chamfer":0.1},"profile":{"points":[[1.248456789012345,1.125,3],[2.248456789012345,1.125,3],[2.248456789012345,2.125,3],[1.248456789012345,2.125,3]]}}}])).unwrap();
        s.execute(Request::PreciseApply {
            request_id: "edit".into(),
            expected_revision: 1,
            commands: edit,
        })
        .unwrap();
        assert_eq!(
            s.execute(Request::PreciseInspectFeatures {
                expected_revision: 2
            })
            .unwrap()["report"]["features"][1]["operation"]["params"]["depth"],
            0.75
        );
        assert_eq!(
            s.execute(Request::PreciseInspectFeatures {
                expected_revision: 2
            })
            .unwrap()["report"]["features"][1]["operation"]["profile"]["points"][0][0],
            1.248456789012345
        );
        s.execute(Request::PreciseUndo {
            expected_revision: 2,
        })
        .unwrap();
        assert_eq!(
            s.execute(Request::PreciseInspectFeatures {
                expected_revision: 3
            })
            .unwrap()["report"]["features"][1]["operation"]["params"]["depth"],
            0.5
        );
        assert_eq!(
            s.execute(Request::PreciseInspectFeatures {
                expected_revision: 3
            })
            .unwrap()["report"]["features"][1]["operation"]["profile"]["points"][0][0],
            1.123456789012345
        );
        s.execute(Request::PreciseRedo {
            expected_revision: 3,
        })
        .unwrap();
        assert_eq!(
            s.execute(Request::PreciseInspectFeatures {
                expected_revision: 4
            })
            .unwrap()["report"]["features"][1]["operation"]["params"]["depth"],
            0.75
        );
    }
    #[test]
    fn precise_rim_chamfer_discovery_schema_and_session_capabilities() {
        let mut s = Session::new(true).unwrap();
        let description = describe_operation(&s, "precise_rim_chamfer").unwrap();
        assert_eq!(description["requires_precise_session"], true);
        assert_eq!(
            description["contract"]["native_capability"],
            "precise_solid_detailing_v1"
        );
        assert_eq!(
            description["schemas"]["selection_operation"]["properties"]["kind"]["const"],
            "precise_rim_chamfer"
        );
        assert_eq!(description["contract"]["limits"]["closed_shells"], 32);
        assert_eq!(
            description["contract"]["limits"]["nesting_triangle_ray_tests"],
            1000000
        );
        assert_eq!(
            description["contract"]["limits"]["nesting_ray_directions"],
            64
        );
        assert_eq!(description["contract"]["limits"]["width"], 1e6);
        assert_eq!(
            description["contract"]["limits"]["recipe_coordinate_feature_scale_ratio"],
            1e8
        );
        assert!(
            description["contract"]["constraints"]
                .as_array()
                .unwrap()
                .iter()
                .any(|constraint| constraint
                    .as_str()
                    .unwrap()
                    .contains("exact binary64 shell orientation/nesting"))
        );
        assert!(description["schemas"]["operation"].is_null());
        let caps = s.execute(FULL_CAPABILITIES).unwrap();
        assert!(caps["precise_only_operations"]["precise_rim_chamfer"].is_object());
        s.execute(Request::PreciseBegin {
            expected_revision: 0,
        })
        .unwrap();
        let caps = s.execute(FULL_CAPABILITIES).unwrap();
        assert!(
            caps["operations"]
                .as_array()
                .unwrap()
                .iter()
                .any(|name| name == "precise_rim_chamfer")
        );
        assert!(
            caps["precise_geometry"]["feature_stack"]["actions"]
                .as_array()
                .unwrap()
                .iter()
                .any(|name| name == "edit_rim_chamfer")
        );
    }
    #[test]
    fn precise_connection_discovery_envelopes_in_both_session_modes() {
        let mut s = Session::new(true).unwrap();
        let operations = [
            "precise_open_boundary",
            "precise_cap_boundary",
            "precise_resample_boundary",
            "precise_bridge_loops",
            "precise_stitch_loops",
        ];
        for active in [false, true] {
            if active {
                s.execute(Request::PreciseBegin {
                    expected_revision: 0,
                })
                .unwrap();
            }
            let caps = s.execute(FULL_CAPABILITIES).unwrap();
            let schema = s.execute(Request::Schema {}).unwrap();
            for op in operations {
                let description = s
                    .execute(Request::DescribeOperation {
                        operation: op.into(),
                        detail: Default::default(),
                    })
                    .unwrap();
                assert_eq!(
                    description["contract"]["native_capability"],
                    "precise_connections_v1"
                );
                assert_eq!(description["requires_precise_session"], true);
                assert!(description["schemas"]["selection_operation"].is_object());
                for form in ["operation", "program_edit", "program_action"] {
                    assert!(description["schemas"][form].is_null());
                }
                assert!(schema.to_string().contains(op));
                if active {
                    assert!(
                        caps["operations"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|name| name == op)
                    );
                } else {
                    assert!(caps["precise_only_operations"][op].is_object());
                }
                let edit = format!("edit_{}", op.strip_prefix("precise_").unwrap());
                assert!(
                    caps["precise_geometry"]["feature_stack"]["actions"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|name| name.as_str() == Some(&edit))
                );
                assert!(schema.to_string().contains(&edit));
            }
        }
    }
    #[test]
    fn precise_solid_union_discovery_has_two_targets_and_no_scalar_form() {
        let mut s = Session::new(true).unwrap();
        for active in [false, true] {
            if active {
                s.execute(Request::PreciseBegin {
                    expected_revision: 0,
                })
                .unwrap();
            }
            let caps = s.execute(FULL_CAPABILITIES).unwrap();
            let description = s
                .execute(Request::DescribeOperation {
                    operation: "precise_solid_union".into(),
                    detail: Default::default(),
                })
                .unwrap();
            assert_eq!(
                description["contract"]["native_capability"],
                "precise_solid_union_v1"
            );
            assert_eq!(
                description["contract"]["face_roles"],
                json!(["faces", "source", "tool", "untouched"])
            );
            assert!(
                description["schemas"]["selection_operation"]
                    .to_string()
                    .contains("tool")
            );
            for form in ["operation", "program_edit", "program_action"] {
                assert!(description["schemas"][form].is_null());
            }
            assert!(
                caps["precise_geometry"]["feature_stack"]["operations"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("solid_union"))
            );
            assert!(
                caps["precise_geometry"]["feature_stack"]["actions"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("edit_solid_union"))
            );
            let example: mesh_document::SelectionOperation =
                serde_json::from_value(description["examples"]["selection_operation"].clone())
                    .unwrap();
            assert!(matches!(
                example,
                mesh_document::SelectionOperation::PreciseSolidUnion { .. }
            ));
            let mut missing = description["examples"]["selection_operation"].clone();
            missing.as_object_mut().unwrap().remove("tool_placement");
            assert!(serde_json::from_value::<mesh_document::SelectionOperation>(missing).is_err());
            if !active {
                assert!(caps["precise_only_operations"]["precise_solid_union"].is_object());
            }
        }
    }
    #[test]
    fn precise_constructor_discovery_in_both_session_modes() {
        let mut s = Session::new(true).unwrap();
        for active in [false, true] {
            if active {
                s.execute(Request::PreciseBegin {
                    expected_revision: 0,
                })
                .unwrap();
            }
            let caps = s.execute(FULL_CAPABILITIES).unwrap();
            let schema = s.execute(Request::Schema {}).unwrap();
            for operation in [
                "precise_revolve",
                "precise_profile_sweep",
                "precise_loft",
                "precise_open_sweep",
            ] {
                let description = s
                    .execute(Request::DescribeOperation {
                        operation: operation.into(),
                        detail: Default::default(),
                    })
                    .unwrap();
                assert_eq!(
                    description["contract"]["native_capability"],
                    "precise_constructors_v1"
                );
                assert_eq!(description["requires_precise_session"], true);
                assert_eq!(description["preflight_supported"], false);
                assert!(description["schemas"]["document_command"].is_object());
                for key in [
                    "operation",
                    "selection_operation",
                    "program_action",
                    "program_edit",
                ] {
                    assert!(description["schemas"][key].is_null());
                }
                assert!(schema.to_string().contains(operation));
                if active {
                    assert!(
                        caps["operations"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|name| name == operation)
                    );
                } else {
                    assert!(caps["precise_only_operations"][operation].is_object());
                }
            }
            for action in [
                "edit_revolve",
                "edit_profile_sweep",
                "edit_loft",
                "edit_open_sweep",
            ] {
                assert!(
                    caps["precise_geometry"]["feature_stack"]["actions"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|name| name == action)
                );
                assert!(schema.to_string().contains(action));
            }
        }
    }
    #[test]
    fn precise_profile_constructor_discovery_inspection_and_recovery() {
        let mut s = Session::new(true).unwrap();
        let describe = s
            .execute(Request::DescribeOperation {
                operation: "precise_profile_solid".into(),
                detail: Default::default(),
            })
            .unwrap();
        assert_eq!(describe["requires_precise_session"], true);
        assert_eq!(
            describe["contract"]["native_capability"],
            "precise_profile_solids_v1"
        );
        assert!(describe["schemas"]["document_command"].is_object());
        let caps = s.execute(FULL_CAPABILITIES).unwrap();
        assert!(caps["precise_only_operations"]["precise_profile_solid"].is_object());
        let schema = s.execute(Request::Schema {}).unwrap();
        assert!(schema.to_string().contains("edit_profile_solid"));
        assert!(schema.to_string().contains("ProfileSource"));
        s.execute(Request::PreciseBegin {
            expected_revision: 0,
        })
        .unwrap();
        let profile = json!({"outer":[[0.123456789012345,0.234567890123456],[4.123456789012345,0.234567890123456],[4.123456789012345,4.234567890123456],[0.123456789012345,4.234567890123456]],"material":3,"uv1":true});
        let commands: Vec<DocumentCommand> = serde_json::from_value(json!([{
            "command":"precise_feature_stack","action":{"action":"define","features":[{
                "name":"body","operation":{"operation":"profile_solid","profile":profile,"params":{"kind":"draft","height":3,"top_offset":0.1}}
            }]}
        }])).unwrap();
        let before = s.execute(Request::PreciseGetMesh {}).unwrap();
        let preview = s
            .execute(Request::PrecisePrepare {
                request_id: "profile".into(),
                expected_revision: 0,
                commands: commands.clone(),
            })
            .unwrap();
        assert_eq!(s.execute(Request::PreciseGetMesh {}).unwrap(), before);
        s.execute(Request::PreciseCommit {
            token: preview["token"].as_str().unwrap().to_owned(),
        })
        .unwrap();
        assert_eq!(
            s.execute(Request::PreciseApply {
                request_id: "profile".into(),
                expected_revision: 0,
                commands
            })
            .unwrap()["receipt"]["replayed"],
            true
        );
        let inspected = s
            .execute(Request::PreciseInspectFeatures {
                expected_revision: 1,
            })
            .unwrap();
        assert_eq!(inspected["executor"], "cpu_inspection");
        assert_eq!(
            inspected["report"]["features"][0]["operation"]["profile"],
            json!({"outer":[[0.123456789012345,0.234567890123456],[4.123456789012345,0.234567890123456],[4.123456789012345,4.234567890123456],[0.123456789012345,4.234567890123456]],"holes":[],"material":3,"shading":"flat","colors":null,"uv1":true})
        );
        assert!(inspected["report"]["features"][0].get("target").is_none());
        assert!(
            s.execute(Request::PreciseInspectFeatures {
                expected_revision: 0
            })
            .is_err()
        );
        let original = s.execute(Request::PreciseGetMesh {}).unwrap();
        let invalid: Vec<DocumentCommand> = serde_json::from_value(json!([{"command":"precise_feature_stack","action":{"action":"edit_profile_solid","name":"body","params":{"kind":"draft","height":-1,"top_offset":0.1}}}])).unwrap();
        assert!(
            s.execute(Request::PreciseApply {
                request_id: "invalid".into(),
                expected_revision: 1,
                commands: invalid
            })
            .is_err()
        );
        assert_eq!(s.execute(Request::PreciseGetMesh {}).unwrap(), original);
        let changed: Vec<DocumentCommand> = serde_json::from_value(json!([{"command":"precise_feature_stack","action":{"action":"edit_profile_solid","name":"body","params":{"kind":"draft","height":4,"top_offset":0.25}}}])).unwrap();
        s.execute(Request::PreciseApply {
            request_id: "edit".into(),
            expected_revision: 1,
            commands: changed,
        })
        .unwrap();
        let edited = s
            .execute(Request::PreciseInspectFeatures {
                expected_revision: 2,
            })
            .unwrap();
        assert_eq!(
            edited["report"]["features"][0]["operation"]["params"]["height"],
            4.
        );
        s.execute(Request::PreciseUndo {
            expected_revision: 2,
        })
        .unwrap();
        assert_eq!(
            s.execute(Request::PreciseInspectFeatures {
                expected_revision: 3
            })
            .unwrap()["report"]["features"][0]["operation"]["params"]["height"],
            3.
        );
    }
    #[test]
    fn diagnostic_progress_preserves_only_latest_rejection_across_checkpoints() {
        use mesh_model::precise::reconstruction::{BuildObservation, BuildPhase};
        let mut state = json!({"status":"running"});
        let mut observation = BuildObservation {
            phase: BuildPhase::LineSearch,
            iteration: 1,
            block: 0,
            attempt: 0,
            projected_residual: None,
            objective: None,
            rejection: Some("fold guard".into()),
            work: 1,
        };
        record_fit_progress(&mut state, observation.clone());
        let rejection = state["last_rejection"].clone();
        for work in 2..100 {
            observation.work = work;
            observation.rejection = None;
            record_fit_progress(&mut state, observation.clone());
            assert_eq!(state["last_rejection"], rejection);
            assert!(state["progress"]["rejection"].is_null());
            assert_eq!(state["work"], work);
            assert_eq!(state.as_object().unwrap().len(), 4);
        }
        observation.rejection = Some("distance guard".into());
        record_fit_progress(&mut state, observation);
        assert_eq!(state["last_rejection"]["rejection"], "distance guard");
        assert_eq!(state.as_object().unwrap().len(), 4);
    }
    #[test]
    fn diagnostic_job_cancel_survives_missing_document_and_preserves_history() {
        let mut s = Session::new(true).unwrap();
        let before = s.document.revision();
        let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = cancelled.clone();
        let state = std::sync::Arc::new(std::sync::Mutex::new(json!({"status":"running"})));
        let shared = state.clone();
        let worker = std::thread::spawn(move || {
            while !flag.load(std::sync::atomic::Ordering::Relaxed) {
                std::thread::yield_now();
            }
            shared.lock().unwrap()["status"] = json!("cancelled");
        });
        let operation = serde_json::from_value(json!({"kind":"subdivision_surface_fit","pins":null,"params":{"constraints":{"positions":[],"frames":[],"views":[],"max_angle_radians":0.1,"solver":{"regularization":0.01,"iterations":8,"tolerance":0.0001,"max_displacement":0.1,"max_error":0.01}},"bending_weight":0.0}})).unwrap();
        s.fit_job = Some(FitJob {
            id: 1,
            document_id: "previous".into(),
            revision: 7,
            target: mesh_document::program::Target {
                source: mesh_document::program::Source::Named {
                    name: "patch".into(),
                },
                entity_kind: mesh_document::EntityKind::Face,
                min_count: 4,
                max_count: 4,
            },
            operation,
            max_work: 10,
            cancelled,
            state,
            worker: Some(worker),
        });
        assert!(
            s.execute(Request::PreciseCancelSurfaceFit { job_id: 2 })
                .is_err()
        );
        let status = s
            .execute(Request::PreciseCancelSurfaceFit { job_id: 1 })
            .unwrap();
        assert_eq!(status["stale"], true);
        assert_eq!(status["cancel_requested"], true);
        assert_eq!(status["published"], false);
        s.fit_job
            .as_mut()
            .unwrap()
            .worker
            .take()
            .unwrap()
            .join()
            .unwrap();
        assert_eq!(
            s.execute(Request::PrecisePollSurfaceFit { job_id: 1 })
                .unwrap()["state"]["status"],
            "cancelled"
        );
        assert_eq!(s.document.revision(), before);
    }
    #[test]
    fn precise_reconstruction_inspectors_guard_revision_and_leave_native_state_unchanged() {
        let mut s = Session::new(true).unwrap();
        let text = "v 0 0 0\nv 1 0 0\nv 2 0 0\nv 0 1 0\nv 1 1 0\nv 2 1 0\nv 0 2 0\nv 1 2 0\nv 2 2 0\nf 1 2 5 4\nf 2 3 6 5\nf 4 5 8 7\nf 5 6 9 8\n";
        let mut mesh =
            mesh_model::obj::import_obj(text, &mesh_model::obj::ImportOptions::default(), 1)
                .unwrap()
                .mesh;
        for f in mesh.faces.values_mut() {
            f.quad_diagonal = Some(mesh_model::QuadDiagonal::ZeroTwo);
        }
        let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
        s.document = mesh_document::Document::new(mesh).unwrap();
        s.document
            .apply_commands(
                "names",
                vec![
                    DocumentCommand::SetSelection {
                        name: "patch".into(),
                        selection: mesh_document::Selection::faces(faces.clone()),
                    },
                    DocumentCommand::SetSelection {
                        name: "sample".into(),
                        selection: mesh_document::Selection::faces([faces[0]]),
                    },
                ],
                &mut s.backend,
            )
            .unwrap();
        s.execute(Request::PreciseBegin {
            expected_revision: 1,
        })
        .unwrap();
        let target = mesh_document::program::Target {
            source: mesh_document::program::Source::Named {
                name: "patch".into(),
            },
            entity_kind: mesh_document::EntityKind::Face,
            min_count: 4,
            max_count: 4,
        };
        let sample = mesh_document::program_constrained_form::Position {
            sample: mesh_document::program_surface_control::Sample {
                face: "sample".to_string(),
                corner: 0,
                triangle: 0,
                barycentric: [0., 0., 1.],
            },
            target: [0.5, 0.5, 0.],
        };
        let operation: SelectionOperation = serde_json::from_value(json!({"kind":"subdivision_surface_fit","pins":null,"params":{"constraints":{"positions":[sample.clone()],"frames":[],"views":[],"max_angle_radians":0.1,"solver":{"regularization":0.01,"iterations":256,"tolerance":0.0001,"max_displacement":0.1,"max_error":0.01}},"bending_weight":0.}})).unwrap();
        let before = s.precise.as_ref().unwrap().to_json().unwrap();
        for revision in [1, 0] {
            let influence = s.execute(Request::PreciseInspectInfluence {
                expected_revision: revision,
                target: target.clone(),
                pins: None,
                samples: vec![sample.clone()],
            });
            let fit = s.execute(Request::PreciseInspectSurfaceFit {
                expected_revision: revision,
                target: target.clone(),
                operation: Box::new(operation.clone()),
            });
            if revision == 1 {
                assert!(influence.is_err());
                assert!(fit.is_err());
            } else {
                let influence = influence.unwrap();
                let fit = fit.unwrap();
                assert_eq!(influence["published"], false);
                assert_eq!(
                    influence["report"]["samples"][0]["actual_position"],
                    json!([0.5, 0.5, 0.])
                );
                assert_eq!(fit["published"], false);
                assert_eq!(fit["executor"], "cpu_planning_reference");
            }
            assert_eq!(s.precise.as_ref().unwrap().to_json().unwrap(), before);
        }
        let start = |max_work| Request::PreciseStartSurfaceFit {
            expected_revision: 0,
            target: target.clone(),
            operation: Box::new(operation.clone()),
            max_work,
        };
        assert!(s.execute(start(0)).is_err());
        let started = s.execute(start(1)).unwrap();
        let id = started["job_id"].as_u64().unwrap();
        s.fit_job
            .as_mut()
            .unwrap()
            .worker
            .take()
            .unwrap()
            .join()
            .unwrap();
        let terminal = s
            .execute(Request::PrecisePollSurfaceFit { job_id: id })
            .unwrap();
        assert_eq!(terminal["state"]["status"], "budget_exhausted");
        assert_eq!(s.precise.as_ref().unwrap().to_json().unwrap(), before);

        let completed = s.execute(start(1000)).unwrap();
        let completed_id = completed["job_id"].as_u64().unwrap();
        assert!(completed_id > id);
        assert!(
            s.execute(Request::PrecisePollSurfaceFit { job_id: id })
                .is_err()
        );
        s.fit_job
            .as_mut()
            .unwrap()
            .worker
            .take()
            .unwrap()
            .join()
            .unwrap();
        let completed = s
            .execute(Request::PrecisePollSurfaceFit {
                job_id: completed_id,
            })
            .unwrap();
        assert_eq!(completed["state"]["status"], "completed");
        assert!(completed["state"]["report"].is_object());
        assert_eq!(completed["published"], false);
        assert_eq!(completed["reusable_for_prepare"], false);
        assert_eq!(s.precise.as_ref().unwrap().to_json().unwrap(), before);

        // Pause a real planner at its first cooperative checkpoint so capacity,
        // revision changes and cancellation are deterministic under every scheduler.
        let (arrived_tx, arrived_rx) = std::sync::mpsc::channel();
        let (resume_tx, resume_rx) = std::sync::mpsc::channel();
        let resume_rx = std::sync::Mutex::new(resume_rx);
        s.fit_checkpoint_hook = Some(std::sync::Arc::new(move || {
            arrived_tx.send(()).unwrap();
            resume_rx
                .lock()
                .unwrap()
                .recv_timeout(std::time::Duration::from_secs(10))
                .unwrap();
        }));
        let started = s.execute(start(1000)).unwrap();
        let id = started["job_id"].as_u64().unwrap();
        arrived_rx
            .recv_timeout(std::time::Duration::from_secs(10))
            .unwrap();
        assert!(s.execute(start(1000)).is_err());
        s.execute(Request::PreciseApply {
            request_id: "change-names-during-fit".into(),
            expected_revision: 0,
            commands: vec![DocumentCommand::SetSelection {
                name: "new-patch".into(),
                selection: s.precise.as_ref().unwrap().resolve(&target).unwrap(),
            }],
        })
        .unwrap();
        let after_edit = s.precise.as_ref().unwrap().to_json().unwrap();
        assert_eq!(
            s.execute(Request::PrecisePollSurfaceFit { job_id: id })
                .unwrap()["stale"],
            true
        );
        s.execute(Request::PreciseCancelSurfaceFit { job_id: id })
            .unwrap();
        resume_tx.send(()).unwrap();
        s.fit_job
            .as_mut()
            .unwrap()
            .worker
            .take()
            .unwrap()
            .join()
            .unwrap();
        let terminal = s
            .execute(Request::PrecisePollSurfaceFit { job_id: id })
            .unwrap();
        assert_eq!(terminal["state"]["status"], "cancelled");
        assert_eq!(terminal["published"], false);
        assert_eq!(s.precise.as_ref().unwrap().to_json().unwrap(), after_edit);
    }
    #[test]
    fn precise_reconstruction_discovery_in_both_session_modes() {
        let mut s = Session::new(true).unwrap();
        let inactive = capabilities(&s);
        assert_eq!(
            inactive["precise_only_operations"]["subdivision_surface_fit"]["preflight_supported"],
            false
        );
        for source in ["union", "intersection", "difference"] {
            assert!(
                inactive["precise_geometry"]["target_sources"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|v| v == source)
            );
        }
        let description = describe_operation(&s, "subdivision_surface_fit").unwrap();
        assert_eq!(description["requires_precise_session"], true);
        assert_eq!(description["preflight_supported"], false);
        s.execute(Request::PreciseBegin {
            expected_revision: 0,
        })
        .unwrap();
        let active = capabilities(&s);
        assert!(
            active["operations"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v == "subdivision_surface_fit")
        );
        for command in ["precise_inspect_surface_fit", "precise_inspect_influence"] {
            assert!(
                active["precise_geometry"]["supported_commands"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|v| v == command)
            );
        }
        let description = describe_operation(&s, "subdivision_surface_fit").unwrap();
        assert_eq!(
            description["inspection_envelope"]["command"],
            "precise_inspect_surface_fit"
        );
        assert!(description["schemas"]["influence_report"].is_object());
        assert!(description["schemas"]["program_edit"].is_null());
    }
    #[test]
    fn precise_finishing_discovery_and_query_counts_are_revision_safe() {
        let mut s = Session::new(true).unwrap();
        s.document
            .apply(
                "cube",
                vec![Operation::Primitive(Primitive::Box { size: [2.; 3] })],
                &mut s.backend,
            )
            .unwrap();
        s.execute(Request::PreciseBegin {
            expected_revision: 1,
        })
        .unwrap();
        for operation in ["boundary_blending_rows", "subdivision_constrained_fair"] {
            let description = s
                .execute(Request::DescribeOperation {
                    operation: operation.into(),
                    detail: Default::default(),
                })
                .unwrap();
            assert_eq!(description["geometry"], "precise_polygon_mesh_v1");
            assert!(description["contract"]["precise_constraints"].is_array());
            assert!(description["schemas"]["program_edit"].is_null());
        }
        let target = mesh_document::program::Target {
            source: mesh_document::program::Source::Query {
                query: mesh_model::queries::Query::FaceBounds {
                    min: [-1.; 3],
                    max: [1.; 3],
                    mode: mesh_model::queries::BoundsMode::Contained,
                },
            },
            entity_kind: mesh_document::EntityKind::Face,
            min_count: 6,
            max_count: 6,
        };
        let before = s.execute(Request::PreciseGetMesh {}).unwrap();
        s.execute(Request::PreciseResolve {
            target: target.clone(),
        })
        .unwrap();
        let mut wrong = target.clone();
        wrong.min_count = 7;
        wrong.max_count = 7;
        assert!(
            s.execute(Request::PreciseResolve { target: wrong })
                .is_err()
        );
        assert!(
            s.execute(Request::PreciseInspectFairing {
                expected_revision: 1,
                target,
                operation: Box::new(SelectionOperation::Subdivide {})
            })
            .is_err()
        );
        assert_eq!(s.execute(Request::PreciseGetMesh {}).unwrap(), before);
    }
    #[test]
    fn precise_rigid_placement_and_selected_export_are_revision_guarded() {
        let mut s = Session::new(true).unwrap();
        s.document
            .apply(
                "cube",
                vec![Operation::Primitive(Primitive::Box { size: [2.; 3] })],
                &mut s.backend,
            )
            .unwrap();
        s.execute(Request::PreciseBegin {
            expected_revision: 1,
        })
        .unwrap();
        let target = mesh_document::program::Target {
            source: mesh_document::program::Source::Query {
                query: mesh_model::queries::Query::FaceBounds {
                    min: [-1.; 3],
                    max: [1.; 3],
                    mode: mesh_model::queries::BoundsMode::Contained,
                },
            },
            entity_kind: mesh_document::EntityKind::Face,
            min_count: 6,
            max_count: 6,
        };
        for operation in ["precise_place", "precise_quad_shell"] {
            let description = describe_operation(&s, operation).unwrap();
            assert_eq!(
                description["schemas"]["selection_operation"]["properties"]["kind"]["const"],
                operation
            );
        }
        let commands = vec![DocumentCommand::ApplyToTarget {
            target: target.clone(),
            operation: SelectionOperation::PrecisePlace {
                params: mesh_model::precise::placement::Params {
                    matrix: [[0.8, -0.6, 0.], [0.6, 0.8, 0.], [0., 0., 1.]],
                    offset: [16.123456789, 0., 0.],
                },
            },
            output_prefix: Some("placed".into()),
        }];
        let before = s.execute(Request::PreciseGetMesh {}).unwrap();
        let preview = s
            .execute(Request::PrecisePrepare {
                request_id: "placement".into(),
                expected_revision: 0,
                commands: commands.clone(),
            })
            .unwrap();
        assert_eq!(s.execute(Request::PreciseGetMesh {}).unwrap(), before);
        s.execute(Request::PreciseCommit {
            token: preview["token"].as_str().unwrap().into(),
        })
        .unwrap();
        assert_eq!(
            s.execute(Request::PreciseApply {
                request_id: "placement".into(),
                expected_revision: 0,
                commands
            })
            .unwrap()["receipt"]["replayed"],
            true
        );
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../artifacts/local");
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join(format!(
            "precise-export-test-{}-{}.glb",
            std::process::id(),
            s.precise.as_ref().unwrap().id()
        ));
        let output = mesh_document::program::Target {
            source: mesh_document::program::Source::Output {
                step: "placed".into(),
                role: "faces".into(),
            },
            ..target
        };
        let request = |revision| Request::PreciseExportGlb {
            expected_revision: revision,
            path: path.clone(),
            target: output.clone(),
            placement: [-16., 0., 0.],
            max_world_error: 1e-6,
            options: Default::default(),
        };
        assert!(s.execute(request(0)).is_err());
        assert!(!path.exists());
        std::fs::write(&path, b"retained export sentinel").unwrap();
        let mut strict = request(1);
        if let Request::PreciseExportGlb {
            max_world_error, ..
        } = &mut strict
        {
            *max_world_error = 1e-30;
        }
        assert!(s.execute(strict).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"retained export sentinel");
        let report = s.execute(request(1)).unwrap();
        assert_eq!(report["report"]["face_count"], 6);
        assert_eq!(&std::fs::read(&path).unwrap()[..4], b"glTF");
        std::fs::remove_file(&path).unwrap();
        assert_eq!(
            s.execute(Request::DescribeOperation {
                operation: "precise_place".into(),
                detail: Default::default(),
            })
            .unwrap()["requires_precise_session"],
            true
        );
        assert!(
            s.execute(Request::DescribeCommand {
                detail: crate::protocol::ResponseDetail::Full,
                scope: None,
                command_name: "precise_export_glb".into()
            })
            .unwrap()["result_payload_schema"]
                .is_object()
        );
    }
    #[test]
    fn precise_cube_subdivision_is_discoverable_and_publishes_named_quads() {
        let mut s = Session::new(true).unwrap();
        s.document
            .apply(
                "cube",
                vec![Operation::Primitive(Primitive::Box { size: [2.; 3] })],
                &mut s.backend,
            )
            .unwrap();
        let selection = mesh_document::Selection::faces(s.document.mesh().faces.keys().copied());
        s.document
            .apply_commands(
                "whole",
                vec![DocumentCommand::SetSelection {
                    name: "whole".into(),
                    selection,
                }],
                &mut s.backend,
            )
            .unwrap();
        s.execute(Request::PreciseBegin {
            expected_revision: s.document.revision(),
        })
        .unwrap();
        let before = s.execute(Request::PreciseGetMesh {}).unwrap();
        let target = mesh_document::program::Target {
            source: mesh_document::program::Source::Named {
                name: "whole".into(),
            },
            entity_kind: mesh_document::EntityKind::Face,
            min_count: 6,
            max_count: 6,
        };
        let commands = vec![DocumentCommand::ApplyToTarget {
            target,
            operation: SelectionOperation::Subdivide {},
            output_prefix: Some("level1".into()),
        }];
        let preview = s
            .execute(Request::PrecisePrepare {
                request_id: "subdivision".into(),
                expected_revision: 0,
                commands: commands.clone(),
            })
            .unwrap();
        assert_eq!(s.execute(Request::PreciseGetMesh {}).unwrap(), before);
        let commit = s
            .execute(Request::PreciseCommit {
                token: preview["token"].as_str().unwrap().into(),
            })
            .unwrap();
        assert_eq!(
            commit["receipt"]["outputs"]["level1.quads"]["entities"]
                .as_array()
                .unwrap()
                .len(),
            24
        );
        let replay = s
            .execute(Request::PreciseApply {
                request_id: "subdivision".into(),
                expected_revision: 0,
                commands,
            })
            .unwrap();
        assert_eq!(replay["receipt"]["replayed"], true);
        let cap = s.execute(FULL_CAPABILITIES).unwrap();
        assert_eq!(cap["precise_geometry"]["subdivision"], true);
        let description = s
            .execute(Request::DescribeOperation {
                operation: "subdivide".into(),
                detail: Default::default(),
            })
            .unwrap();
        assert_eq!(
            description["contract"]["face_roles"],
            json!(["faces", "quads"])
        );
        assert!(
            description["contract"]["constraints"][3]
                .as_str()
                .unwrap()
                .contains("source-edge-relative error 1e-5")
        );
    }
    #[test]
    fn precise_mode_never_returns_legacy_mesh_and_rejects_unsupported_edits() {
        let mut s = Session::new(true).unwrap();
        s.execute(Request::PreciseBegin {
            expected_revision: 0,
        })
        .unwrap();
        assert!(s.execute(Request::GetMesh {}).is_err());
        assert!(
            s.execute(Request::Inspect {
                detail: crate::protocol::ResponseDetail::Full
            })
            .is_err()
        );
        let cap = s.execute(FULL_CAPABILITIES).unwrap();
        assert_eq!(
            cap["operations"],
            json!([
                "dimensional_profile_junction",
                "subdivide",
                "boundary_blending_rows",
                "subdivision_constrained_fair",
                "subdivision_surface_fit",
                "precise_quad_shell",
                "precise_place",
                "precise_solid_union",
                "precise_plane_trim",
                "precise_plane_bisect",
                "precise_profile_cut",
                "precise_open_boundary",
                "precise_cap_boundary",
                "precise_resample_boundary",
                "precise_bridge_loops",
                "precise_stitch_loops",
                "precise_revolve",
                "precise_profile_sweep",
                "precise_loft",
                "precise_open_sweep",
                "precise_profile_solid",
                "precise_solid_detail",
                "precise_rim_chamfer",
                "precise_rounded_solid_detail",
                "precise_rim_fillet"
            ])
        );
        assert_eq!(
            cap["queries"],
            json!(["face_bounds", "edge_bounds", "vertex_bounds"])
        );
        assert!(
            s.execute(Request::DescribeOperation {
                operation: "extrude".into(),
                detail: Default::default(),
            })
            .is_err()
        );
        let m = s.execute(Request::PreciseGetMesh {}).unwrap();
        assert_eq!(m["geometry"], "precise_polygon_mesh_v1");
        let command = DocumentCommand::BakeProgram {};
        assert!(
            s.execute(Request::PreciseApply {
                request_id: "unsupported".into(),
                expected_revision: 0,
                commands: vec![command]
            })
            .is_err()
        );
        assert_eq!(
            s.execute(Request::PreciseInspect {}).unwrap()["revision"],
            0
        );
        let v = s
            .execute(Request::DescribeCommand {
                detail: crate::protocol::ResponseDetail::Full,
                scope: None,
                command_name: "precise_prepare".into(),
            })
            .unwrap();
        assert!(v["request_schema"].is_object());
    }
    #[test]
    fn precise_preview_commit_revision_and_stale_token() {
        let mut s = Session::new(true).unwrap();
        s.execute(Request::PreciseBegin {
            expected_revision: 0,
        })
        .unwrap();
        let commands = vec![DocumentCommand::SetSelection {
            name: "empty".into(),
            selection: mesh_document::Selection::default(),
        }];
        let a = s
            .execute(Request::PrecisePrepare {
                request_id: "a".into(),
                expected_revision: 0,
                commands: commands.clone(),
            })
            .unwrap();
        let b = s
            .execute(Request::PrecisePrepare {
                request_id: "b".into(),
                expected_revision: 0,
                commands: commands.clone(),
            })
            .unwrap();
        assert_eq!(
            s.execute(Request::PreciseInspect {}).unwrap()["revision"],
            0
        );
        s.execute(Request::PreciseCommit {
            token: a["token"].as_str().unwrap().into(),
        })
        .unwrap();
        assert!(
            s.execute(Request::PreciseCommit {
                token: b["token"].as_str().unwrap().into()
            })
            .is_err()
        );
        let replay = s
            .execute(Request::PreciseApply {
                request_id: "a".into(),
                expected_revision: 0,
                commands,
            })
            .unwrap();
        assert_eq!(replay["receipt"]["replayed"], true);
        assert_eq!(replay["current_revision"], 1);
        let cap = s.execute(FULL_CAPABILITIES).unwrap();
        assert_eq!(cap["revision"], 1);
        assert_eq!(cap["document_id"], s.precise.as_ref().unwrap().id());
        assert_ne!(cap["document_id"], s.document.id());
        assert!(cap.get("modeling_primitives").is_none());
        assert_eq!(cap["precise_geometry"]["programs"], false);
        assert!(
            cap["precise_geometry"]["supported_document_commands"]
                .as_array()
                .unwrap()
                .contains(&json!("apply_to_target:dimensional_profile_junction"))
        );
        let description = s
            .execute(Request::DescribeOperation {
                operation: "dimensional_profile_junction".into(),
                detail: Default::default(),
            })
            .unwrap();
        assert_eq!(description["geometry"], "precise_polygon_mesh_v1");
        let legacy = agent_api::describe_operation("dimensional_profile_junction").unwrap();
        for retained in [
            "selection",
            "attribute_policy",
            "face_roles",
            "edge_roles",
            "vertex_roles",
        ] {
            assert_eq!(
                description["contract"][retained],
                legacy["contract"][retained]
            );
        }
        assert_eq!(
            description["contract"]["constraints"][0],
            legacy["contract"]["constraints"][0]
        );
        assert_eq!(
            description["contract"]["constraints"][1],
            legacy["contract"]["constraints"][1]
        );

        assert!(description["contract"]["example"].is_null());
        assert!(description["examples"]["direct_operation"].is_null());
        assert!(
            description["contract"]["precise_geometry"]["source_requirement"]
                .as_str()
                .unwrap()
                .contains("normal_offset")
        );
        assert!(description["schemas"]["program_edit"].is_null());
        assert!(
            description["contract"]["precise_geometry"]["source_requirement"]
                .as_str()
                .unwrap()
                .contains("exactly representable as f32")
        );
    }
}

#[cfg(test)]
mod cutting_protocol_tests {
    use super::*;
    fn request(s: &mut Session, value: Value) -> Result<Value> {
        s.execute(serde_json::from_value(value)?)
    }
    fn target(name: &str, min: usize, max: usize) -> Value {
        json!({"source":{"kind":"named","name":name},"entity_kind":"face","min_count":min,"max_count":max})
    }
    #[test]
    fn precise_cutting_discovery_and_section_inspection_are_read_only() {
        let mut s = Session::new(true).unwrap();
        for operation in [
            "precise_plane_trim",
            "precise_plane_bisect",
            "precise_profile_cut",
        ] {
            let description = s
                .execute(Request::DescribeOperation {
                    operation: operation.into(),
                    detail: Default::default(),
                })
                .unwrap();
            assert_eq!(
                description["contract"]["native_capability"],
                "precise_cutting_v1"
            );
            assert_eq!(
                description["schemas"]["selection_operation"]["properties"]["kind"]["const"],
                operation
            );
            assert!(description["schemas"]["program_action"].is_null());
            assert!(description["schemas"]["program_edit"].is_null());
            assert_eq!(description["contract"]["limits"]["working_corners"], 32768);
            assert_eq!(
                description["contract"]["limits"]["reusable_profile_total_outer_and_hole_corners"],
                64
            );
            assert_eq!(
                description["contract"]["numerical_contract"]["maximum_rational_to_f64_coordinate_error_to_min_source_final_feature_ratio"],
                1e-12
            );
            assert!(
                s.execute(FULL_CAPABILITIES).unwrap()["precise_only_operations"][operation]
                    .is_object()
            );
        }
        let description = s
            .execute(Request::DescribeCommand {
                detail: crate::protocol::ResponseDetail::Full,
                scope: None,
                command_name: "precise_inspect_section".into(),
            })
            .unwrap();
        assert!(description["result_payload_schema"].is_object());
        assert_eq!(description["payload_field"], "report");
        s.execute(Request::PreciseBegin {
            expected_revision: 0,
        })
        .unwrap();
        request(&mut s,json!({"command":"precise_apply","request_id":"body","expected_revision":0,"commands":[{"command":"precise_profile_solid","profile":{"outer":[[-2.,-2.],[2.,-2.],[2.,2.],[-2.,2.]],"holes":[{"name":"bore","points":[[-1.,-1.],[-1.,1.],[1.,1.],[1.,-1.]]}],"material":7,"shading":"flat","uv1":true},"params":{"kind":"draft","height":2.,"top_offset":0.},"output_prefix":"body"}]})).unwrap();
        let before = s.precise.as_ref().unwrap().to_json().unwrap();
        let plane = json!({"origin":[0.,0.,0.75],"normal":[0.,0.,1.]});
        let inspected=request(&mut s,json!({"command":"precise_inspect_section","expected_revision":1,"target":target("body.faces",1,128),"plane":plane})).unwrap();
        assert_eq!(inspected["published"], false);
        assert_eq!(inspected["executor"], "cpu_inspection");
        assert_eq!(inspected["report"]["source_revision"], 1);
        assert_eq!(inspected["report"]["regions"].as_array().unwrap().len(), 1);
        assert_eq!(
            inspected["report"]["regions"][0]["profile"]["holes"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(s.precise.as_ref().unwrap().to_json().unwrap(), before);
        assert!(request(&mut s,json!({"command":"precise_inspect_section","expected_revision":0,"target":target("body.faces",1,128),"plane":plane})).is_err());
        assert!(request(&mut s,json!({"command":"precise_inspect_section","expected_revision":1,"target":target("body.outer_walls",1,128),"plane":plane})).is_err());
        assert_eq!(s.precise.as_ref().unwrap().to_json().unwrap(), before);
        let profile = inspected["report"]["regions"][0]["profile"].clone();
        let reused: mesh_model::precise::profile_solid::ProfileSource =
            serde_json::from_value(profile).unwrap();
        assert_eq!(reused.holes.len(), 1);
        let discovery = s.execute(FULL_CAPABILITIES).unwrap();
        assert_eq!(
            discovery["precise_geometry"]["cutting"]["native_capability"],
            "precise_cutting_v1"
        );
        let schema = s.execute(Request::Schema {}).unwrap().to_string();
        assert!(schema.contains("precise_inspect_section"));
        assert!(schema.contains("edit_plane_trim"));
        assert!(schema.contains("edit_profile_cut"));
    }
}
