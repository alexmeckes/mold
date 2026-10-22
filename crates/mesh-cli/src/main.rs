#![forbid(unsafe_code)]
//! Explicit GPU-by-default, bounded JSON-lines modeling session and artifact demo.
use mesh_document::{
    Command as DocumentCommand, Document, Executor, PreparedTransaction, RevisionRef,
    SelectionOperation,
};
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{Operation, OperationPlan, PolyMesh, Primitive};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
};
mod inspect;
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
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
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
struct Session {
    document: Document,
    backend: Backend,
    pending: BTreeMap<String, PreparedTransaction>,
    next_token: u64,
}
impl Session {
    fn new(reference: bool) -> Result<Self> {
        Ok(Self {
            document: Document::new(PolyMesh::default())?,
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
        Ok(match request {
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
                bundle["schemas"]["request"] =
                    serde_json::to_value(schemars::schema_for!(Request))?;
                bundle
            }
            Request::Capabilities {} => {
                let modeling_primitives = json!({"profiles":["rounded_rectangle","slot","regular_polygon"],"profile_offset":"isolated strictly convex CCW XY polygon; positive outward; no topology changes","profile_offset_miter":"isolated simple concave CCW XY outline with named CW holes; positive expands material; straight miter; preserve topology throughout offset","hollow_extrude":"convex XY profile; height > floor >= 0, wall > 0; faceted miter offset","closed_sweep":"3..64 distinct cyclic path points without repeated endpoint; shared seam, distributed holonomy correction, integral full-turn twist","chamfer_network":"connected convex trivalent corners; width is incident-edge setback, bounded non-orthogonal angles; explicit-diagonal strips; no rounded multi-edge junctions","deform":"bend/taper/twist around centered local Z interval; complete components; existing IDs/UVs and explicit surface definitions retained; no resampling","execution":"CPU profile/frame/deformation setup and validation; GPU literal or affine construction"});
                let composable = json!({"boolean_solid":"closed concave source and operand with exact shell nesting; union/difference/intersection","rounding":"identical f32 coordinate groups only; local connectivity/Euler, closed-edge, shell topology and full geometry checks; no epsilon weld","named_bodies":"program body definitions with isolated configured-executor steps and named face outputs; boolean_body references earlier bodies","selection_transfer":"source face descendants and exact source-edge subsegments; generated intersection edges","limits":{"source_triangles":mesh_model::boolean::MAX_SOURCE_TRIANGLES,"operand_triangles":mesh_model::boolean::MAX_SOURCE_TRIANGLES,"operand_vertices_faces":2048,"source_vertices_faces":2048,"bodies":16,"body_face_groups":32,"total_program_steps":128,"shells":32,"bsp_depth":192,"clipping_work":mesh_model::boolean::MAX_SOLID_WORK},"execution":"CPU exact clipping and placement preflight; configured executor evaluates body steps and final result"});
                let limits = json!({"loft_sections":32,"array_instances":16,"boolean_input_vertices":256,"boolean_input_faces":256,"boolean_input_triangles":mesh_model::boolean::MAX_INPUT_TRIANGLES,"boolean_output_polygons":mesh_model::boolean::MAX_OUTPUT_POLYGONS,"boolean_work":mesh_model::boolean::MAX_WORK,"subdivision_passes_per_operation":1,"vertices":100000,"faces":100000,"corners_per_face":1024,"corners_per_boundary":64,"holes_per_face":16,"cylinder_segments":64,"revolve_segments":64,"sweep_path_points":64,"sweep_twist_degrees":3600,"sweep_twist_degrees_per_interval":90,"sphere_rings":63,"torus_minor_segments":64,"capsule_hemisphere_rings":31,"checkpoint_bytes":67108864,"primitive_requires_empty_mesh":true,"global_surface_self_intersection_checks":true,"spatial_triangles":mesh_model::spatial::MAX_TRIANGLES,"spatial_overlap_pairs":mesh_model::spatial::MAX_PAIRS,"intersection_diagnostics":mesh_model::spatial::MAX_DIAGNOSTICS});
                json!({"protocol_schema":1,"backend":self.backend.backend_name(),"adapter":self.backend.adapter_info(),"document_capabilities":self.document.capabilities(),"composable_solids":composable,"modeling_primitives":modeling_primitives,"schema_command":"schema","mechanical_modeling":mesh_document::schema::contracts(),"game_assets":{"contracts":mesh_document::schema::game_contracts(),"read_commands":["get_mesh","shading_frames","generate_lods","collision_proxies","assemble","build_collision","collision_ray_cast","extract_region","project_surface_path","inspect_projection","inspect_surface_attachments","inspect_fitted_panel","uv_diagnostics","pose_assembly","sample_assembly_clip"],"exports":["obj","glb","assembly_glb","articulated_glb"],"surface_requires_empty_mesh":false,"execution":"CPU topology/sampling/attributes; GPU position and UV0 recipe materialization; CPU LOD/collision/export"},"operations":["connected_bevel","append_profile","panel_seat","profile_offset_miter","shaped_opening_rim","opening_rim","fitted_panel","surface_attach","shell_finish","curve_repeat","multi_sweep","surface_region","surface_cut","conform_surface","subdivide_semi_sharp","local_bevel","prismatic_bevel","conform","game","plane_cut","face_feature","fillet_edges","inset_region","extrude_region","fillet_network","mechanical_feature","profile_offset","hollow_extrude","closed_sweep","chamfer_network","deform","boolean_solid","loft","mirror","linear_array","radial_array","boolean","subdivide","loop_cut","edge_slide","curved_loop_cut_reprofile","curved_edge_slide","dissolve_edges","bevel_profile","set_quad_diagonal","set_face_shading","primitive","transform","extrude_profile","revolve","sweep","extrude","inset","bridge","delete_faces","edge_flip","face_split","edge_collapse","bevel","bevel_edges","set_material","set_edge_attributes","set_corner_uvs"],"queries":["edge_loop","edge_ring","edge_bounds","normal","material","connected_faces","boundary_loops","sharp_edges","face_bounds","ray_cast","nearest","intersections"],"imports":["obj"],"shell_finishing":{"shell_finish":"complete open sheets; inward thickness, straight/chamfer/round rims including apertures; attribute preservation; bounded and fully validated","solidify":"legacy geometry and UV0 charts retained; optional UV1/colors transferred","multi_sweep_holes":"0..16 named profile holes; shared transported rings, annular caps and inward bore walls; sampled cross-section thickness only","curve_repeat":"2..257 polyline samples, 1..16 NEW copies by count or spacing; anchor, margins, fixed or transported orientation; no implicit weld"},"fitted_panels":{"fitted_panel":"atomic complete open sheet fitting; explicit projection and normals; same-normal thickness; sampled clearance plus independently certified minimum represented-triangle separation; full document intersections","inspect_fitted_panel":"read-only candidate validation; source to hit contacts, near/far positions, achieved offsets, bounds and whole-panel separation bounds"},"surface_detailing":{"surface_region":"connected curved disk cap and border; bounded tangent-travel inset and area-weighted normal depth","surface_cut":"directional convex closed-loop cut on single-valued curved patch","conform_surface":"explicit hit-triangle or interpolated split normal; reject or canonical ambiguity policy; inspect_projection diagnostics","multi_sweep":"1..16 cubic spans with aligned endpoint tangents sharing rings; arbitrary simple closed outer profile with optional named holes, cubic scale/twist, explicit sampling"},"curved_hard_surface":{"connected_bevel":"Connected uniform chamfers on closed trivalent planar endpoint neighborhoods, including convex/reentrant edges; explicit 2/3-edge junction panels and open-chain cap terminations; simple touched faces only","subdivision":"Explicit semi-sharp pass, normalized sharpness and decay; legacy binary subdivision unchanged","lattice":"Bounded Bernstein cage, absolute control points, conservative injectivity check","conform":"Independent target mesh or named target face selection, nearest/directional projection with explicit distance/offset/miss policy","prismatic_bevel":"1..32 endpoint-disjoint convex or concave edges on nonconvex prismatic neighborhoods; perpendicular planar end caps including holes; no selected-edge junctions","local_bevel":"Connected edge network on a closed convex component; circular strips and convex miter junctions","uv":"Pinned conformal charts, seam stitching and explicit-density atlas packing; bounded and reject invalid charts"},"solid_tools":{"loft":"2..32 explicit positioned matching profiles; named holes; fixed-diagonal quad strips","repetition":"complete components; counts include original; no implicit welding; 1..16 instances","boolean":"union/difference/intersection; two closed outward convex polyhedra; exact rational clipping then f32 reconstruction","subdivision":"one Catmull-Clark pass on complete components; boundary masks; crease exactly 0 or 1; repeated steps for further refinement","execution":"CPU planning/clipping and Boolean program scratch-operand construction; GPU recipes construct published mesh; full readback validation"},"quad_modeling":{"curved_loop_cut_reprofile":"explicit shape change: actual source-edge interpolation, explicit zero_two child quads; bounded fold/orientation checks; UV0/UV1/colors and crease/seam descendants","curved_edge_slide":"explicit rail deformation on declared quad surfaces; fixed corner attributes and diagonals; bounded fold/orientation checks","quads":"planar by default; explicit zero_two/one_three diagonal enables bounded nonplanar quads","loop_cut":"single seed edge through planar quad strip; factor in (0,1)","edge_slide":"explicit model rails; selection/program direction must resolve exactly one neighbor per vertex","dissolve":"unprotected disjoint coplanar face pairs with compatible UV/material/shading","shading":"flat/smooth with derived split corner normals; crease > 0 splits smoothing","bevel_profile":"one convex prismatic edge; arbitrary supported convex angle; circular profile; 1..16 segments"},"primitive_constructors":{"axis":"centered_z","shapes":["sphere","cone","frustum","torus","capsule"],"execution":"host sampled profile/revolve constants; GPU literal construction","capsule_height":"cylinder_height + 2*radius","torus":"major_radius > minor_radius > 0"},"sweep":{"profile":"isolated_xy_z0_face_with_named_holes","path":"2_to_64_explicit_open_polyline_points","frames":"angle_bisector_tangents_parallel_transport","initial_up":"projected_to_initial_tangent_plane","twist":"arc_length_distributed_degrees_max_90_per_interval","caps":"closed_with_profile_holes","sides":"triangulated_panels","sampling":"explicit_no_resampling_or_miter","wall_thickness":"defined_at_sampled_cross_sections; varies_between_bent_or_twisted_sections"},"profiles":{"plane":"xy","shapes":["rectangle","circle","polygon","rounded_rectangle","slot","regular_polygon"],"circle_representation":"regular_inscribed_polygon","holes":"named_nonintersecting_strictly_interior_boundaries","extrusion":"isolated_face_positive_height_along_normal","obj_hole_caps":"triangulated_with_corner_uvs_and_materials"},"revolve":{"source":"isolated_planar_single_boundary_face","axis":"explicit_origin_and_direction_in_profile_plane","angle_degrees":"positive_up_to_360","full_turn":"welded_seam","partial_turn":"closed_start_and_end_caps","axis_contact":"shared_exact_axis_vertices_without_degenerate_faces","crossing_axis":"rejected","representation":"sampled_polygonal_surface","surface_roles":"surfaces.edge_i_in_source_face_corner_order"},"program":{"version":1,"commands":["define_program","set_parameters","replace_program","bake_program"],"max_steps":mesh_document::program::MAX_STEPS,"max_parameters":mesh_document::program::MAX_PARAMETERS,"generated_ids":"fresh_per_regeneration","references":"ordered_named_outputs_or_count_checked_queries","evaluation":"full_replay_from_immutable_base"},"query_arithmetic":"approximate_f64_with_explicit_fallback_flag","intersection_arithmetic":"exact_for_represented_f32_input","import_repair":["reject","weld_exact"],"max_input_bytes":MAX_LINE,"max_pending_previews":MAX_PENDING,"execution":"CPU logical planning and triangulation; GPU construction; readback and CPU validation. Reference execution only when explicitly requested.","limits":limits})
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
                let result = json!({"token":token,"base_revision":p.base_revision(),"preview":inspect::mesh(&p.preview().mesh)?,"outputs":p.preview().outputs,"program":p.preview().program.as_ref().map(|p| &p.definition),"provenance":p.provenance()});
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
/// Drain a complete line while retaining at most MAX_LINE bytes, including EOF
/// without a newline. An oversized line cannot desynchronize the next request.
fn read_request(reader: &mut impl BufRead) -> io::Result<Option<(Vec<u8>, bool)>> {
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
fn diagnostic(error: &(dyn std::error::Error + 'static)) -> Value {
    use mesh_document::DocumentError;
    use mesh_model::ModelError;
    if let Some(error) = error.downcast_ref::<ModelError>() {
        return match error {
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
                json!({"ok":false,"error":e.to_string(),"diagnostic":diagnostic(e.as_ref()),"revision":session.document.revision()})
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
