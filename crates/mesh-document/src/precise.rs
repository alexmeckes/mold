//! Opt-in, versioned precise dimensional document. Never exposes a rounded mesh.
use super::*;
use mesh_model::precise::{self, PreciseMeshV1, PreciseOperationPlanV1};
use std::{path::Path, sync::Arc};

pub trait PreciseExecutor {
    fn backend_name(&self) -> &str;
    fn execute_precise(
        &mut self,
        plan: &PreciseOperationPlanV1,
    ) -> std::result::Result<PreciseMeshV1, String>;
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PreciseContentV1 {
    pub mesh: PreciseMeshV1,
    #[serde(deserialize_with = "unique_names")]
    pub selections: BTreeMap<String, Selection>,
    #[serde(deserialize_with = "unique_names")]
    pub outputs: BTreeMap<String, Selection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feature_stack: Option<crate::precise_features::Stack>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct PreciseEntryV1 {
    before: PreciseContentV1,
    after: PreciseContentV1,
    commands: Vec<Command>,
    receipt: CommitReceipt,
    plans: Vec<PreciseOperationPlanV1>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct State {
    document_id: String,
    capability: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    required_capabilities: Vec<String>,
    revision: u64,
    next_id: u64,
    source: PolyMesh,
    initial: PreciseContentV1,
    content: PreciseContentV1,
    history: Vec<Arc<PreciseEntryV1>>,
    cursor: usize,
    #[serde(deserialize_with = "unique_names")]
    requests: BTreeMap<String, Arc<PreciseEntryV1>>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    precise_schema: u32,
    checksum: String,
    payload: State,
}
pub struct PreciseDocumentV1 {
    identity: u64,
    state: State,
}
#[derive(Serialize, schemars::JsonSchema)]
pub struct SectionReport {
    pub source_revision: u64,
    #[serde(flatten)]
    pub section: precise::cutting::SectionReport,
}
#[derive(Serialize, schemars::JsonSchema)]
pub struct SurfaceFitSampleBinding {
    pub kind: String,
    pub index: usize,
    pub face_selection: String,
}
#[derive(Serialize, schemars::JsonSchema)]
pub struct SurfaceFitConflictReport {
    #[serde(flatten)]
    pub diagnostics: precise::reconstruction::diagnostics::ConflictDiagnostics,
    pub revision: u64,
    pub sample_bindings: Vec<SurfaceFitSampleBinding>,
}
pub struct PrecisePreparedV1 {
    owner: u64,
    revision: u64,
    entry: Arc<PreciseEntryV1>,
    replay: bool,
}
impl PrecisePreparedV1 {
    pub fn preview(&self) -> &PreciseContentV1 {
        &self.entry.after
    }
    pub fn base_revision(&self) -> u64 {
        self.revision
    }
    pub fn replayed(&self) -> bool {
        self.replay
    }
}
fn invalid(s: &str) -> DocumentError {
    DocumentError::Invalid(s.into())
}
fn entities(m: &PreciseMeshV1) -> BTreeSet<EntityRef> {
    m.vertices
        .keys()
        .copied()
        .map(EntityRef::Vertex)
        .chain(m.faces.keys().copied().map(EntityRef::Face))
        .chain(m.edges.keys().copied().map(EntityRef::Edge))
        .collect()
}
// Empty/sparse names avoid indexing every live entity. At most E typed
// probes cost O(E log E), no more than the old mandatory index setup. Repeated
// dense names retain the original merge-friendly subset route instead of
// multiplying typed lookup work. There is one local index at most, no cache.
fn content_membership_index(mesh: &PreciseMeshV1, members: usize) -> Option<BTreeSet<EntityRef>> {
    let count = mesh
        .vertices
        .len()
        .saturating_add(mesh.faces.len())
        .saturating_add(mesh.edges.len());
    (members > count).then(|| entities(mesh))
}
fn content_membership_contains(
    mesh: &PreciseMeshV1,
    selection: &BTreeSet<EntityRef>,
    index: Option<&BTreeSet<EntityRef>>,
) -> bool {
    if let Some(index) = index {
        return selection.is_subset(index);
    }
    selection.iter().all(|entity| match entity {
        EntityRef::Vertex(id) => mesh.vertices.contains_key(id),
        EntityRef::Face(id) => mesh.faces.contains_key(id),
        EntityRef::Edge(id) => mesh.edges.contains_key(id),
    })
}
pub(crate) fn check_content(c: &PreciseContentV1) -> Result<()> {
    if c.selections.len() > 4096 || c.outputs.len() > 4096 {
        return Err(invalid("precise named selection/output budget exceeds4096"));
    }
    if let Some(stack) = &c.feature_stack {
        stack.check()?;
    }
    model(precise::validate(&c.mesh))?;
    let members = c
        .selections
        .values()
        .chain(c.outputs.values())
        .fold(0usize, |n, s| n.saturating_add(s.entities.len()));
    let index = content_membership_index(&c.mesh, members);
    for (name, s) in c.selections.iter().chain(&c.outputs) {
        let unique: BTreeSet<_> = s.entities.iter().copied().collect();
        if !valid_name(name)
            || unique.len() != s.entities.len()
            || !content_membership_contains(&c.mesh, &unique, index.as_ref())
        {
            return Err(invalid("invalid precise selection/output"));
        }
    }
    Ok(())
}
pub(crate) fn target(c: &PreciseContentV1, t: &program::Target) -> Result<Selection> {
    crate::targets::validate_structure(t)?;
    target_inner(c, t)
}
fn target_inner(c: &PreciseContentV1, t: &program::Target) -> Result<Selection> {
    let queried;
    let s = match &t.source {
        program::Source::Named { name } => c
            .selections
            .get(name.strip_prefix('$').unwrap_or(name))
            .or_else(|| c.outputs.get(name.strip_prefix('$').unwrap_or(name))),
        program::Source::Output { step, role } => c.outputs.get(&format!("{step}.{role}")),
        program::Source::Query { query } => {
            let result = model(precise::queries::query(&c.mesh, query))?;
            queried = Selection { entities: match result.kind {
                mesh_model::queries::SelectionKind::Faces => result.faces.into_iter().map(EntityRef::Face).collect(),
                mesh_model::queries::SelectionKind::Edges => result.edges.into_iter().map(EntityRef::Edge).collect(),
                mesh_model::queries::SelectionKind::Vertices => result.vertices.into_iter().map(EntityRef::Vertex).collect(),
            } };
            Some(&queried)
        }
        program::Source::Union { targets } | program::Source::Intersection { targets } => {
            let mut operands = targets.iter();
            let mut set = target_inner(c, operands.next().expect("validated operands"))?
                .entities.into_iter().collect::<BTreeSet<_>>();
            for operand in operands {
                let next = target_inner(c, operand)?.entities.into_iter().collect::<BTreeSet<_>>();
                set = if matches!(t.source, program::Source::Union { .. }) {
                    set.union(&next).copied().collect()
                } else {
                    set.intersection(&next).copied().collect()
                };
            }
            queried = Selection { entities: set.into_iter().collect() };
            Some(&queried)
        }
        program::Source::Difference { target, exclude } => {
            let selected = target_inner(c, target)?.entities.into_iter().collect::<BTreeSet<_>>();
            let excluded = target_inner(c, exclude)?.entities.into_iter().collect::<BTreeSet<_>>();
            queried = Selection { entities: selected.difference(&excluded).copied().collect() };
            Some(&queried)
        }
        _ => {
            return Err(invalid(
                "precise targets support named selections, output roles, spatial bounds queries and bounded set operations only",
            ));
        }
    }
    .ok_or_else(|| invalid("unknown precise target"))?
    .clone();
    let kind_ok = s.entities.iter().all(|r| {
        matches!(
            (t.entity_kind, r),
            (EntityKind::Face, EntityRef::Face(_))
                | (EntityKind::Edge, EntityRef::Edge(_))
                | (EntityKind::Vertex, EntityRef::Vertex(_))
        )
    });
    if !kind_ok
        || t.min_count > t.max_count
        || s.entities.len() < t.min_count
        || s.entities.len() > t.max_count
    {
        return Err(invalid("precise target kind/cardinality mismatch"));
    }
    Ok(s)
}
fn named(c: &PreciseContentV1, name: &str) -> Result<Selection> {
    let name = name.strip_prefix('$').unwrap_or(name);
    c.selections
        .get(name)
        .or_else(|| c.outputs.get(name))
        .cloned()
        .ok_or_else(|| invalid("unknown precise named selection/output"))
}
fn precise_pins(c: &PreciseContentV1, name: &Option<String>) -> Result<Vec<mesh_model::VertexId>> {
    name.as_ref()
        .map(|name| {
            named(c, name)?
                .entities
                .into_iter()
                .map(|r| match r {
                    EntityRef::Vertex(v) => Ok(v),
                    _ => Err(invalid("precise pins require vertices")),
                })
                .collect()
        })
        .transpose()
        .map(Option::unwrap_or_default)
}
fn sample_face(c: &PreciseContentV1, name: &str) -> Result<mesh_model::FaceId> {
    match named(c, name)?.entities.as_slice() {
        [EntityRef::Face(f)] => Ok(*f),
        _ => Err(invalid("precise sample requires exactly one face")),
    }
}
fn position_constraints(
    c: &PreciseContentV1,
    positions: &[program_constrained_form::Position<String, f64, f32>],
) -> Result<Vec<mesh_model::subdivision_constraint::Position>> {
    positions
        .iter()
        .map(|p| {
            Ok(mesh_model::subdivision_constraint::Position {
                sample: p.sample.resolve_with(|name| sample_face(c, name))?,
                target: p.target,
            })
        })
        .collect()
}
fn surface_constraints(
    c: &PreciseContentV1,
    p: &program_constrained_form::JointFit<String, f64, f32>,
) -> Result<mesh_model::subdivision_constraint::JointFitParams> {
    if !p.views.is_empty() {
        return Err(invalid(
            "precise surface fitting does not support view constraints",
        ));
    }
    Ok(mesh_model::subdivision_constraint::JointFitParams {
        positions: position_constraints(c, &p.positions)?,
        frames: p
            .frames
            .iter()
            .map(|frame| {
                Ok(mesh_model::subdivision_form::Frame {
                    sample: frame.sample.resolve_with(|name| sample_face(c, name))?,
                    normal: frame.normal,
                    tangent: frame.tangent,
                    center: frame.center,
                })
            })
            .collect::<Result<_>>()?,
        views: vec![],
        max_angle_radians: p.max_angle_radians,
        solver: p.solver.resolve(),
    })
}
fn selection_operation(
    c: &PreciseContentV1,
    s: Selection,
    op: &SelectionOperation,
) -> Result<Operation> {
    let faces = s
        .entities
        .into_iter()
        .map(|r| match r {
            EntityRef::Face(f) => Ok(f),
            _ => Err(invalid("precise operation target requires faces")),
        })
        .collect::<Result<Vec<_>>>()?;
    match op {
        SelectionOperation::DimensionalProfileJunction { params } => {
            Ok(Operation::DimensionalProfileJunction {
                faces,
                params: params.clone(),
            })
        }
        SelectionOperation::Subdivide {} => Ok(Operation::Subdivide { faces }),
        SelectionOperation::SubdivisionSurfaceFit { pins, params } => {
            Ok(Operation::SubdivisionSurfaceFit {
                faces,
                pins: precise_pins(c, pins)?,
                params: Box::new(precise::reconstruction::Params {
                    constraints: surface_constraints(c, &params.constraints)?,
                    bending_weight: params.bending_weight,
                    frame_mode: params.frame_mode,
                }),
            })
        }
        SelectionOperation::BoundaryBlendingRows { pins, params } => {
            Ok(Operation::BoundaryBlendingRows {
                faces,
                pins: precise_pins(c, pins)?,
                params: params.clone(),
            })
        }
        SelectionOperation::SubdivisionConstrainedFair { pins, params } => {
            let p = &params.constraints;
            if !p.frames.is_empty() || !p.views.is_empty() {
                return Err(invalid(
                    "precise constrained fairing supports position constraints only",
                ));
            }
            let positions = p
                .positions
                .iter()
                .map(|position| {
                    Ok(mesh_model::subdivision_constraint::Position {
                        sample: position.sample.resolve_with(|name| {
                            match named(c, name)?.entities.as_slice() {
                                [EntityRef::Face(f)] => Ok(*f),
                                _ => Err(invalid("precise sample requires exactly one face")),
                            }
                        })?,
                        target: position.target,
                    })
                })
                .collect::<Result<Vec<_>>>()?;
            Ok(Operation::SubdivisionConstrainedFair {
                faces,
                pins: precise_pins(c, pins)?,
                params: Box::new(mesh_model::subdivision_constraint::FairParams {
                    constraints: mesh_model::subdivision_constraint::JointFitParams {
                        positions,
                        frames: vec![],
                        views: vec![],
                        max_angle_radians: p.max_angle_radians,
                        solver: p.solver.resolve(),
                    },
                    bending_weight: params.bending_weight,
                    min_bending_reduction: params.min_bending_reduction,
                }),
            })
        }
        _ => Err(invalid("unsupported operation in precise_polygon_mesh_v1")),
    }
}
impl PreciseDocumentV1 {
    pub fn from_legacy(content: &Content) -> Result<Self> {
        if content.program.is_some() || !content.components.is_empty() {
            return Err(invalid("bake program/components before precise import"));
        }
        let c = PreciseContentV1 {
            mesh: PreciseMeshV1::from(&content.mesh),
            selections: content.selections.clone(),
            outputs: content.outputs.clone(),
            feature_stack: None,
        };
        check_content(&c)?;
        Ok(Self {
            identity: NEXT_DOCUMENT.fetch_add(1, Ordering::Relaxed),
            state: State {
                document_id: new_document_id()?,
                capability: "precise_polygon_mesh_v1".into(),
                required_capabilities: vec![],
                revision: 0,
                next_id: content.mesh.next_id,
                source: content.mesh.clone(),
                initial: c.clone(),
                content: c,
                history: vec![],
                cursor: 0,
                requests: BTreeMap::new(),
            },
        })
    }
    pub fn id(&self) -> &str {
        &self.state.document_id
    }
    pub fn revision(&self) -> u64 {
        self.state.revision
    }
    pub fn content(&self) -> &PreciseContentV1 {
        &self.state.content
    }
    /// Persistent allocator high-water, including private previews and abandoned branches.
    pub fn next_id(&self) -> u64 {
        self.state.next_id
    }
    pub fn can_undo(&self) -> bool {
        self.state.cursor > 0
    }
    pub fn can_redo(&self) -> bool {
        self.state.cursor < self.state.history.len()
    }
    pub fn resolve(&self, t: &program::Target) -> Result<Selection> {
        target(&self.state.content, t)
    }
    /// Extract reusable f64 sections without executing recipes or changing any state.
    pub fn inspect_section(
        &self,
        t: &program::Target,
        plane: &precise::cutting::Plane,
    ) -> Result<SectionReport> {
        let faces = cutting_target(&self.state.content, t)?;
        Ok(SectionReport {
            source_revision: self.revision(),
            section: model(precise::cutting::inspect_section(
                &self.state.content.mesh,
                &faces,
                plane,
            ))?,
        })
    }
    /// Read-only CPU planning diagnostics; does not execute on the configured GPU.
    pub fn inspect_fairing(
        &self,
        t: &program::Target,
        operation: &SelectionOperation,
    ) -> Result<mesh_model::subdivision_constraint::FairReport> {
        let op = selection_operation(&self.state.content, self.resolve(t)?, operation)?;
        match op {
            Operation::SubdivisionConstrainedFair {
                faces,
                pins,
                params,
            } => model(precise::fairing::build_with_report(
                &self.state.content.mesh,
                &faces,
                &pins,
                &params,
            ))
            .map(|(_, report)| report),
            _ => Err(invalid(
                "precise fairing inspection requires subdivision_constrained_fair",
            )),
        }
    }
    /// Exact finite-sample support; free influence is not a feasibility guarantee.
    pub fn inspect_influence(
        &self,
        t: &program::Target,
        pins: &Option<String>,
        samples: &[program_constrained_form::Position<String, f64, f32>],
    ) -> Result<precise::influence::Report> {
        let faces = self
            .resolve(t)?
            .entities
            .into_iter()
            .map(|e| match e {
                EntityRef::Face(f) => Ok(f),
                _ => Err(invalid("influence domain requires faces")),
            })
            .collect::<Result<Vec<_>>>()?;
        model(precise::influence::inspect(
            &self.state.content.mesh,
            &faces,
            &precise_pins(&self.state.content, pins)?,
            &position_constraints(&self.state.content, samples)?,
        ))
    }
    pub fn inspect_surface_fit_conflicts(
        &self,
        t: &program::Target,
        operation: &SelectionOperation,
    ) -> Result<SurfaceFitConflictReport> {
        match self.resolve_surface_fit(t, operation)? {
            Operation::SubdivisionSurfaceFit {
                faces,
                pins,
                params,
            } => {
                let diagnostics = model(precise::reconstruction::diagnostics::inspect(
                    &self.state.content.mesh,
                    &faces,
                    &pins,
                    &params,
                ))?;
                let SelectionOperation::SubdivisionSurfaceFit { params, .. } = operation else {
                    unreachable!()
                };
                let sample_bindings = params
                    .constraints
                    .positions
                    .iter()
                    .enumerate()
                    .map(|(index, p)| SurfaceFitSampleBinding {
                        kind: "position".into(),
                        index,
                        face_selection: p.sample.face.clone(),
                    })
                    .chain(
                        params
                            .constraints
                            .frames
                            .iter()
                            .enumerate()
                            .map(|(index, f)| SurfaceFitSampleBinding {
                                kind: "frame".into(),
                                index,
                                face_selection: f.sample.face.clone(),
                            }),
                    )
                    .collect();
                Ok(SurfaceFitConflictReport {
                    diagnostics,
                    revision: self.revision(),
                    sample_bindings,
                })
            }
            _ => unreachable!(),
        }
    }
    /// Resolve names against this immutable revision before handing work to a worker.
    pub fn resolve_surface_fit(
        &self,
        t: &program::Target,
        operation: &SelectionOperation,
    ) -> Result<Operation> {
        let op = selection_operation(&self.state.content, self.resolve(t)?, operation)?;
        if !matches!(op, Operation::SubdivisionSurfaceFit { .. }) {
            return Err(invalid("surface fitting requires subdivision_surface_fit"));
        }
        Ok(op)
    }
    /// Read-only CPU planning evidence; configured executor publication is separate.
    pub fn inspect_surface_fit(
        &self,
        t: &program::Target,
        operation: &SelectionOperation,
    ) -> Result<precise::reconstruction::Report> {
        match selection_operation(&self.state.content, self.resolve(t)?, operation)? {
            Operation::SubdivisionSurfaceFit {
                faces,
                pins,
                params,
            } => model(precise::reconstruction::build_with_report(
                &self.state.content.mesh,
                &faces,
                &pins,
                &params,
            ))
            .map(|(_, report)| report),
            _ => Err(invalid(
                "surface fitting inspection requires subdivision_surface_fit",
            )),
        }
    }
    pub fn lookup_receipt(&self, id: &str, commands: &[Command]) -> Result<Option<CommitReceipt>> {
        match self.state.requests.get(id) {
            Some(e) if !exact(&e.commands, &commands) => Err(DocumentError::RequestConflict),
            Some(e) => Ok(Some(e.receipt.clone())),
            None => Ok(None),
        }
    }
    pub fn prepare(
        &mut self,
        id: String,
        commands: Vec<Command>,
        executor: &mut impl PreciseExecutor,
    ) -> Result<PrecisePreparedV1> {
        if !valid_name(&id)
            || commands.is_empty()
            || commands.len() > 256
            || !valid_name(executor.backend_name())
        {
            return Err(invalid(
                "precise request ID, commands and actual backend required",
            ));
        }
        if let Some(e) = self.state.requests.get(&id) {
            self.lookup_receipt(&id, &commands)?;
            return Ok(PrecisePreparedV1 {
                owner: self.identity,
                revision: self.revision(),
                entry: e.clone(),
                replay: true,
            });
        }
        if self.state.requests.len() >= 4096 {
            return Err(invalid("precise retained transaction budget exceeds4096"));
        }
        let mut c = self.state.content.clone();
        c.mesh.next_id = self.state.next_id;
        let before = c.clone();
        let mut plans = vec![];
        let mut provenance = vec![];
        for (index, command) in commands.iter().enumerate() {
            c.mesh.next_id = self.state.next_id;
            if let Command::PreciseFeatureStack { action } = command {
                let stack = crate::precise_features::Stack::apply(&c, action)?;
                if plans.len() + stack.features.len() > 256 {
                    return Err(invalid(
                        "precise expanded transaction operation budget exceeds256",
                    ));
                }
                // Source is immutable; only the live allocator is advanced for a new replay.
                let mut source = stack.source.content();
                source.mesh.next_id = self.state.next_id;
                let previous = entities(&c.mesh);
                let base_refs = entities(&source.mesh);
                provenance.push(Provenance {
                    program_step: Some("$base".into()),
                    operation_index: index,
                    operation_version: 1,
                    backend: executor.backend_name().into(),
                    created: base_refs.difference(&previous).copied().collect(),
                    removed: previous.difference(&base_refs).copied().collect(),
                    output_roles: BTreeMap::new(),
                    face_ancestry: BTreeMap::new(),
                });
                // Stack commands replay from the frozen source. The private
                // transaction begins with empty history and an empty request ledger.
                let mut private = Self {
                    identity: self.identity,
                    state: State {
                        document_id: self.state.document_id.clone(),
                        capability: self.state.capability.clone(),
                        required_capabilities: self.state.required_capabilities.clone(),
                        revision: self.state.revision,
                        next_id: self.state.next_id,
                        source: self.state.source.clone(),
                        initial: self.state.initial.clone(),
                        content: source,
                        history: Vec::new(),
                        cursor: 0,
                        requests: BTreeMap::new(),
                    },
                };
                let result = private.prepare(id.clone(), stack.commands(), executor);
                // Even failed or discarded private work must never reuse allocated IDs.
                self.state.next_id = self.state.next_id.max(private.state.next_id);
                let regenerated = Arc::unwrap_or_clone(result?.entry);
                c = regenerated.after;
                c.feature_stack = Some(stack.clone());
                for (mut p, feature) in regenerated
                    .receipt
                    .provenance
                    .into_iter()
                    .zip(&stack.features)
                {
                    p.operation_index = index;
                    p.program_step = Some(feature.name.clone());
                    provenance.push(p);
                }
                plans.extend(regenerated.plans);
                check_content(&c)?;
                continue;
            }
            if c.feature_stack.is_some() {
                return Err(invalid(
                    "live precise feature stacks accept only feature parameter edits",
                ));
            }
            let special = if let Command::PreciseProfileSolid {
                profile,
                params,
                output_prefix,
            } = command
            {
                Some((
                    precise::profile_solid::build(&c.mesh, profile, params),
                    output_prefix,
                ))
            } else if let Command::PreciseRevolve {
                source,
                params,
                output_prefix,
            } = command
            {
                Some((
                    precise::constructors::revolve(&c.mesh, source, params),
                    output_prefix,
                ))
            } else if let Command::PreciseProfileSweep {
                source,
                params,
                output_prefix,
            } = command
            {
                Some((
                    precise::constructors::profile_sweep(&c.mesh, source, params),
                    output_prefix,
                ))
            } else if let Command::PreciseLoft {
                source,
                params,
                output_prefix,
            } = command
            {
                Some((
                    precise::constructors::loft(&c.mesh, source, params),
                    output_prefix,
                ))
            } else if let Command::PreciseOpenSweep {
                source,
                params,
                output_prefix,
            } = command
            {
                Some((
                    precise::constructors::open_sweep(&c.mesh, source, params),
                    output_prefix,
                ))
            } else if let Command::ApplyToTarget {
                target: t,
                operation,
                output_prefix,
            } = command
            {
                match operation {
                    SelectionOperation::PreciseSolidUnion {
                        tool,
                        tool_placement,
                    } => {
                        let faces = union_target(&c, t)?;
                        let tool_faces = union_target(&c, tool)?;
                        Some((
                            precise::cutting::plan_union(
                                &c.mesh,
                                &faces,
                                &tool_faces,
                                tool_placement,
                            ),
                            output_prefix,
                        ))
                    }
                    SelectionOperation::PrecisePlaneTrim { params } => {
                        let faces = cutting_target(&c, t)?;
                        Some((
                            precise::cutting::plan_trim(&c.mesh, &faces, params),
                            output_prefix,
                        ))
                    }
                    SelectionOperation::PrecisePlaneBisect { params } => {
                        let faces = cutting_target(&c, t)?;
                        Some((
                            precise::cutting::plan_bisect(&c.mesh, &faces, params),
                            output_prefix,
                        ))
                    }
                    SelectionOperation::PreciseProfileCut { params } => {
                        let faces = cutting_target(&c, t)?;
                        Some((
                            precise::cutting::plan_profile_cut(&c.mesh, &faces, params),
                            output_prefix,
                        ))
                    }
                    SelectionOperation::PreciseOpenBoundary { params } => {
                        let faces = connection_target(&c, t, EntityKind::Face)?;
                        let faces = faces.into_iter().map(FaceId).collect::<Vec<_>>();
                        Some((
                            precise::connections::open_boundary(&c.mesh, &faces, params),
                            output_prefix,
                        ))
                    }
                    SelectionOperation::PreciseCapBoundary { params } => {
                        let edges = connection_target(&c, t, EntityKind::Edge)?;
                        let edges = edges.into_iter().map(EdgeId).collect::<Vec<_>>();
                        Some((
                            precise::connections::cap_boundary(&c.mesh, &edges, params),
                            output_prefix,
                        ))
                    }
                    SelectionOperation::PreciseResampleBoundary { params } => {
                        let edges = connection_target(&c, t, EntityKind::Edge)?;
                        let edges = edges.into_iter().map(EdgeId).collect::<Vec<_>>();
                        Some((
                            precise::connections::resample_boundary(&c.mesh, &edges, params),
                            output_prefix,
                        ))
                    }
                    SelectionOperation::PreciseBridgeLoops { params, second } => {
                        let edges = connection_target(&c, t, EntityKind::Edge)?;
                        let second = connection_target(&c, second, EntityKind::Edge)?;
                        let edges = edges.into_iter().map(EdgeId).collect::<Vec<_>>();
                        let second = second.into_iter().map(EdgeId).collect::<Vec<_>>();
                        Some((
                            precise::connections::bridge_loops(&c.mesh, &edges, &second, params),
                            output_prefix,
                        ))
                    }
                    SelectionOperation::PreciseStitchLoops { params, second } => {
                        let edges = connection_target(&c, t, EntityKind::Edge)?;
                        let second = connection_target(&c, second, EntityKind::Edge)?;
                        let edges = edges.into_iter().map(EdgeId).collect::<Vec<_>>();
                        let second = second.into_iter().map(EdgeId).collect::<Vec<_>>();
                        Some((
                            precise::connections::stitch_loops(&c.mesh, &edges, &second, params),
                            output_prefix,
                        ))
                    }
                    SelectionOperation::PreciseRimFillet { params } => {
                        let faces = detail_target_faces(&c, t)?;
                        Some((
                            precise::rounded_detail::plan_rim_fillet(&c.mesh, &faces, params),
                            output_prefix,
                        ))
                    }
                    SelectionOperation::PreciseRoundedSolidDetail {
                        profile,
                        params,
                        exit,
                    } => {
                        let faces = detail_target_faces(&c, t)?;
                        let through =
                            matches!(params, precise::rounded_detail::Params::Through { .. });
                        if through != exit.is_some() {
                            return Err(invalid(
                                "precise rounded through detail requires an explicit exit target; other detail kinds forbid one",
                            ));
                        }
                        let exit_faces = exit
                            .as_ref()
                            .map(|t| detail_target_faces(&c, t))
                            .transpose()?
                            .unwrap_or_default();
                        Some((
                            precise::rounded_detail::plan(
                                &c.mesh,
                                &faces,
                                &exit_faces,
                                profile,
                                params,
                            ),
                            output_prefix,
                        ))
                    }
                    SelectionOperation::PreciseRimChamfer { params } => {
                        let faces = detail_target_faces(&c, t)?;
                        Some((
                            precise::solid_detail::plan_rim_chamfer(&c.mesh, &faces, params),
                            output_prefix,
                        ))
                    }
                    SelectionOperation::PreciseSolidDetail {
                        profile,
                        params,
                        exit,
                    } => {
                        let faces = detail_target_faces(&c, t)?;
                        let through =
                            matches!(params, precise::solid_detail::Params::Through { .. });
                        if through != exit.is_some() {
                            return Err(invalid(
                                "precise through detail requires an explicit exit target; other detail kinds forbid one",
                            ));
                        }
                        let exit_faces = exit
                            .as_ref()
                            .map(|t| detail_target_faces(&c, t))
                            .transpose()?
                            .unwrap_or_default();
                        Some((
                            precise::solid_detail::plan(
                                &c.mesh,
                                &faces,
                                &exit_faces,
                                profile,
                                params,
                            ),
                            output_prefix,
                        ))
                    }
                    SelectionOperation::PrecisePlace { params } => {
                        let faces = target(&c, t)?
                            .entities
                            .into_iter()
                            .map(|e| match e {
                                EntityRef::Face(f) => Ok(f),
                                _ => Err(invalid("placement requires faces")),
                            })
                            .collect::<Result<Vec<_>>>()?;
                        Some((
                            precise::placement::build(&c.mesh, &faces, params),
                            output_prefix,
                        ))
                    }
                    SelectionOperation::PreciseQuadShell { params } => {
                        let faces = target(&c, t)?
                            .entities
                            .into_iter()
                            .map(|e| match e {
                                EntityRef::Face(f) => Ok(f),
                                _ => Err(invalid("shell requires faces")),
                            })
                            .collect::<Result<Vec<_>>>()?;
                        Some((
                            precise::plan_quad_shell(&c.mesh, &faces, params),
                            output_prefix,
                        ))
                    }
                    _ => None,
                }
            } else {
                None
            };
            let (planned, prefix) = if let Some(special) = special {
                special
            } else {
                let (operation, prefix) = match command {
                    Command::SetSelection { name, selection } => {
                        c.selections.insert(name.clone(), selection.clone());
                        check_content(&c)?;
                        continue;
                    }
                    Command::SelectOutput { name, role } => {
                        let s = c
                            .outputs
                            .get(role)
                            .ok_or_else(|| invalid("unknown precise output"))?
                            .clone();
                        c.selections.insert(name.clone(), s);
                        check_content(&c)?;
                        continue;
                    }
                    Command::SelectTarget { name, target: t } => {
                        let s = target(&c, t)?;
                        c.selections.insert(name.clone(), s);
                        check_content(&c)?;
                        continue;
                    }
                    Command::Operation {
                        operation,
                        output_prefix,
                    } => (operation.clone(), output_prefix),
                    Command::ApplyToTarget {
                        target: t,
                        operation,
                        output_prefix,
                    } => (
                        selection_operation(&c, target(&c, t)?, operation)?,
                        output_prefix,
                    ),
                    _ => {
                        return Err(invalid(
                            "unsupported command in precise_polygon_mesh_v1; use count-checked apply_to_target",
                        ));
                    }
                };
                (precise::plan(&c.mesh, &operation), prefix)
            };
            let plan = match planned {
                Ok(p) => p,
                Err(e) => {
                    if let mesh_model::ModelError::Intersection {
                        candidate_next_id, ..
                    } = &e
                    {
                        self.state.next_id = self.state.next_id.max(*candidate_next_id);
                    }
                    return Err(DocumentError::Model(e));
                }
            };
            self.state.next_id = self.state.next_id.max(plan.topology.next_id);
            let old = entities(&c.mesh);
            let output =
                executor
                    .execute_precise(&plan)
                    .map_err(|reason| DocumentError::Execution {
                        backend: executor.backend_name().into(),
                        reason,
                    })?;
            // Independently check publication against the precise plan; a backend cannot substitute an unrelated valid mesh.
            let expected = model(precise::execute_reference(&plan))?;
            if !exact(&output, &expected) {
                return Err(invalid(
                    "precise executor output differs from validated publication",
                ));
            }
            c.mesh = output;
            let new = entities(&c.mesh);
            for s in c.selections.values_mut().chain(c.outputs.values_mut()) {
                s.entities.retain(|r| new.contains(r));
            }
            let mut roles = BTreeMap::new();
            for (role, ids) in &plan.output_roles {
                roles.insert(role.clone(), Selection::faces(ids.iter().copied()));
            }
            for (role, ids) in &plan.vertex_roles {
                roles.insert(
                    format!("vertices.{role}"),
                    Selection {
                        entities: ids.iter().copied().map(EntityRef::Vertex).collect(),
                    },
                );
            }
            for (role, ids) in &plan.edge_roles {
                roles.insert(
                    format!("edges.{role}"),
                    Selection {
                        entities: ids.iter().copied().map(EntityRef::Edge).collect(),
                    },
                );
            }
            let roles: BTreeMap<_, _> = roles
                .into_iter()
                .map(|(r, s)| (prefix.as_ref().map_or(r.clone(), |p| format!("{p}.{r}")), s))
                .collect();
            c.outputs.extend(roles.clone());
            check_content(&c)?;
            provenance.push(Provenance {
                program_step: None,
                operation_index: index,
                operation_version: 1,
                backend: executor.backend_name().into(),
                created: new.difference(&old).copied().collect(),
                removed: old.difference(&new).copied().collect(),
                output_roles: roles,
                face_ancestry: plan.provenance.clone(),
            });
            plans.push(plan);
        }
        let revision = self
            .revision()
            .checked_add(1)
            .ok_or_else(|| invalid("precise revision exhausted"))?;
        let receipt = CommitReceipt {
            goals: None,
            request_id: id,
            revision,
            backend: executor.backend_name().into(),
            replayed: false,
            outputs: c.outputs.clone(),
            provenance,
        };
        Ok(PrecisePreparedV1 {
            owner: self.identity,
            revision: self.revision(),
            entry: Arc::new(PreciseEntryV1 {
                before,
                after: c,
                commands,
                receipt,
                plans,
            }),
            replay: false,
        })
    }
    pub fn commit(&mut self, p: PrecisePreparedV1) -> Result<CommitReceipt> {
        if p.owner != self.identity || p.revision != self.revision() {
            return Err(DocumentError::Stale);
        }
        if p.replay {
            let mut r = p.entry.receipt.clone();
            r.replayed = true;
            return Ok(r);
        }
        // Every accepted command validates its resulting content during prepare.
        // The consumed token owns that content and exposes only a shared preview.
        self.state.history.truncate(self.state.cursor);
        self.state.history.push(p.entry.clone());
        self.state.cursor += 1;
        self.state.content = p.entry.after.clone();
        self.state.next_id = self.state.next_id.max(self.state.content.mesh.next_id);
        self.state.revision = p.entry.receipt.revision;
        let receipt = p.entry.receipt.clone();
        self.state
            .requests
            .insert(receipt.request_id.clone(), p.entry);
        self.state.required_capabilities = required_capabilities(&self.state);
        Ok(receipt)
    }
    pub fn apply(
        &mut self,
        id: String,
        commands: Vec<Command>,
        executor: &mut impl PreciseExecutor,
    ) -> Result<CommitReceipt> {
        let p = self.prepare(id, commands, executor)?;
        self.commit(p)
    }
    pub fn undo(&mut self) -> Result<()> {
        if !self.can_undo() {
            return Err(DocumentError::NoHistory);
        }
        let r = self
            .revision()
            .checked_add(1)
            .ok_or_else(|| invalid("precise revision exhausted"))?;
        self.state.cursor -= 1;
        self.state.content = self.state.history[self.state.cursor].before.clone();
        self.state.content.mesh.next_id = self.state.next_id;
        self.state.revision = r;
        Ok(())
    }
    pub fn redo(&mut self) -> Result<()> {
        if !self.can_redo() {
            return Err(DocumentError::NoHistory);
        }
        let r = self
            .revision()
            .checked_add(1)
            .ok_or_else(|| invalid("precise revision exhausted"))?;
        self.state.content = self.state.history[self.state.cursor].after.clone();
        self.state.content.mesh.next_id = self.state.next_id;
        self.state.cursor += 1;
        self.state.revision = r;
        Ok(())
    }
    fn check(&self) -> Result<()> {
        if self.state.required_capabilities != required_capabilities(&self.state) {
            return Err(invalid(
                "precise required capability mismatch or unsupported capability",
            ));
        }
        if self.state.capability != "precise_polygon_mesh_v1"
            || !valid_name(self.id())
            || self.state.cursor > self.state.history.len()
            || self.state.next_id == 0
            || self.state.history.len() > 4096
            || self.state.requests.len() > 4096
        {
            return Err(invalid("invalid precise checkpoint metadata"));
        }
        model(mesh_model::validate(&self.state.source))?;
        check_content(&self.state.initial)?;
        check_content(&self.state.content)?;
        if self.state.initial.feature_stack.is_some()
            || !exact(
                &self.state.initial.mesh,
                &PreciseMeshV1::from(&self.state.source),
            )
            || self.state.content.mesh.next_id > self.state.next_id
        {
            return Err(invalid("precise source/high-water identity mismatch"));
        }
        let mut previous = &self.state.initial;
        let mut previous_revision = 0;
        let mut verified_requests = BTreeSet::new();
        for e in &self.state.history {
            if !same_content(previous, &e.before)
                || e.before.mesh.next_id < previous.mesh.next_id
                || e.receipt.revision <= previous_revision
            {
                return Err(invalid("broken precise history chain"));
            }
            if self
                .state
                .requests
                .get(&e.receipt.request_id)
                .is_none_or(|saved| !Arc::ptr_eq(saved, e) && !exact(saved, e))
            {
                return Err(invalid("precise history absent from request registry"));
            }
            // same_content already proved every field except the allocation counter
            // matches the validated initial state or the preceding validated result.
            if e.before.mesh.next_id != previous.mesh.next_id {
                check_content(&e.before)?;
            }
            self.check_entry_after_and_replay(e)?;
            // This request record is byte-equal to the entry just replayed.
            // Its earlier parent is the previous verified entry (or the initial state).
            verified_requests.insert(e.receipt.request_id.as_str());
            previous = &e.after;
            previous_revision = e.receipt.revision;
        }
        // Retained branches share one allocation timeline, including branches
        // removed from visible history by undo followed by a fresh edit.
        let mut chronological = self.state.requests.values().collect::<Vec<_>>();
        chronological.sort_by_key(|entry| entry.receipt.revision);
        let mut allocator = self.state.initial.mesh.next_id;
        for entry in chronological {
            if entry.before.mesh.next_id < allocator {
                return Err(invalid(
                    "precise request branch rewinds persistent ID high-water",
                ));
            }
            allocator = allocator.max(entry.after.mesh.next_id);
        }
        let mut receipt_revisions = BTreeSet::new();
        for (id, e) in &self.state.requests {
            if !receipt_revisions.insert(e.receipt.revision) {
                return Err(invalid("duplicate precise receipt revision"));
            }
            if id != &e.receipt.request_id
                || e.before.mesh.next_id > self.state.next_id
                || e.after.mesh.next_id > self.state.next_id
            {
                return Err(invalid("precise request registry/high-water mismatch"));
            }
            if verified_requests.contains(id.as_str()) {
                continue;
            }
            // An abandoned branch has no validated predecessor at this point.
            check_content(&e.before)?;
            self.check_entry_after_and_replay(e)?;
            if !same_content(&e.before, &self.state.initial)
                && !self.state.requests.values().any(|parent| {
                    parent.receipt.revision < e.receipt.revision
                        && same_content(&parent.after, &e.before)
                })
            {
                return Err(invalid("unreachable precise request branch"));
            }
        }
        let expected = if self.state.cursor == 0 {
            &self.state.initial
        } else {
            &self.state.history[self.state.cursor - 1].after
        };
        if !same_content(expected, &self.state.content) {
            return Err(invalid("precise history cursor mismatch"));
        }
        Ok(())
    }
    fn check_entry_after_and_replay(&self, e: &PreciseEntryV1) -> Result<()> {
        check_content(&e.after)?;
        if e.commands.is_empty()
            || e.receipt.revision == 0
            || e.receipt.replayed
            || !valid_name(&e.receipt.request_id)
            || !valid_name(&e.receipt.backend)
            || e.receipt.goals.is_some()
            || e.receipt.revision > self.revision()
            || e.after.mesh.next_id < e.before.mesh.next_id
        {
            return Err(invalid("invalid precise history receipt"));
        }
        struct Reference;
        impl PreciseExecutor for Reference {
            fn backend_name(&self) -> &str {
                "precise-native-validation"
            }
            fn execute_precise(
                &mut self,
                p: &PreciseOperationPlanV1,
            ) -> std::result::Result<PreciseMeshV1, String> {
                precise::execute_reference(p).map_err(|e| e.to_string())
            }
        }
        let mut tmp = Self {
            identity: 0,
            state: State {
                document_id: self.id().into(),
                capability: self.state.capability.clone(),
                required_capabilities: vec![],
                revision: e.receipt.revision - 1,
                next_id: e.before.mesh.next_id,
                source: self.state.source.clone(),
                initial: self.state.initial.clone(),
                content: e.before.clone(),
                history: vec![],
                cursor: 0,
                requests: BTreeMap::new(),
            },
        };
        let rebuilt = tmp.prepare(
            e.receipt.request_id.clone(),
            e.commands.clone(),
            &mut Reference,
        )?;
        let mut rebuilt = Arc::unwrap_or_clone(rebuilt.entry);
        rebuilt.receipt.backend = e.receipt.backend.clone();
        for p in &mut rebuilt.receipt.provenance {
            p.backend = e.receipt.backend.clone();
        }
        if !exact(&rebuilt.after, &e.after)
            || !exact(&rebuilt.plans, &e.plans)
            || rebuilt.receipt != e.receipt
        {
            return Err(invalid("precise checkpoint command/recipe replay mismatch"));
        }
        // Validation remains private and does not publish or invoke a configured backend.
        Ok(())
    }
    pub fn to_json(&self) -> Result<String> {
        self.check()?;
        // The checksum and typed writer can share the same compact serialization.
        // Keep the established Value reader as a fallback for unusual shapes
        // rejected by the text reader (for example, its parser depth limit).
        let bytes = serde_json::to_vec(&self.state)?;
        let checksum = checksum_bytes(&bytes);
        let payload = match serde_json::from_slice(&bytes) {
            Ok(state) => state,
            Err(_) => serde_json::from_value(serde_json::to_value(&self.state)?)?,
        };
        drop(bytes);
        encode_checkpoint(
            &Envelope {
                precise_schema: 1,
                checksum,
                payload,
            },
            MAX_FILE_BYTES,
        )
    }
    pub fn from_json(text: &str) -> Result<Self> {
        if text.len() as u64 > MAX_FILE_BYTES {
            return Err(invalid("precise checkpoint exceeds 64 MiB bound"));
        }
        let e: Envelope = serde_json::from_str(text)?;
        if e.precise_schema != 1 || e.checksum != digest(&e.payload)? {
            return Err(invalid("precise checkpoint integrity/schema mismatch"));
        }
        let mut d = Self {
            identity: NEXT_DOCUMENT.fetch_add(1, Ordering::Relaxed),
            state: e.payload,
        };
        d.check()?;
        // Native files carry both tables. Equality was verified before sharing.
        for entry in &mut d.state.history {
            *entry = Arc::clone(&d.state.requests[&entry.receipt.request_id]);
        }
        Ok(d)
    }
    pub fn load(path: impl AsRef<Path>) -> Result<Self> {
        if std::fs::metadata(path.as_ref())?.len() > MAX_FILE_BYTES {
            return Err(invalid("precise checkpoint exceeds 64 MiB bound"));
        }
        Self::from_json(&std::fs::read_to_string(path)?)
    }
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
            .ok_or_else(|| invalid("missing precise checkpoint filename"))?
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
            drop(f);
            std::fs::rename(&temp, path)?;
            #[cfg(not(windows))]
            std::fs::File::open(parent)?.sync_all()?;
            Ok(())
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(temp);
        }
        result
    }
}
fn detail_target_faces(content: &PreciseContentV1, t: &program::Target) -> Result<Vec<FaceId>> {
    crate::targets::validate_structure(t)?;
    if t.entity_kind != EntityKind::Face || t.min_count == 0 || t.max_count > 64 {
        return Err(invalid(
            "precise solid detail requires 1..=64 count-checked faces",
        ));
    }
    target(content, t)?
        .entities
        .into_iter()
        .map(|e| match e {
            EntityRef::Face(f) => Ok(f),
            _ => Err(invalid("precise solid detail requires faces")),
        })
        .collect()
}

// Connection, cutting and solid-union histories retain every private plan and replay branch. Whitespace
// may be omitted to fit the established byte bound; the schema, canonical
// checksum, complete state and validation are identical. Earlier capabilities
// retain their established pretty encoding, including byte-exact round trips.
fn encode_checkpoint(envelope: &Envelope, limit: u64) -> Result<String> {
    let pretty = serde_json::to_string_pretty(envelope)?;
    if pretty.len() as u64 <= limit {
        return Ok(pretty);
    }
    if envelope.payload.required_capabilities.iter().any(|cap| {
        matches!(
            cap.as_str(),
            "precise_connections_v1" | "precise_cutting_v1" | "precise_solid_union_v1"
        )
    }) {
        let compact = serde_json::to_string(envelope)?;
        if compact.len() as u64 <= limit {
            return Ok(compact);
        }
    }
    Err(invalid("precise checkpoint exceeds 64 MiB bound"))
}

fn union_target(content: &PreciseContentV1, t: &program::Target) -> Result<Vec<FaceId>> {
    crate::targets::validate_structure(t)?;
    if t.entity_kind != EntityKind::Face
        || t.min_count == 0
        || t.max_count > precise::cutting::MAX_UNION_OPERAND_FACES
    {
        return Err(invalid(
            "precise solid union requires a bounded count-checked complete solid face target",
        ));
    }
    target(content, t)?
        .entities
        .into_iter()
        .map(|e| match e {
            EntityRef::Face(face) => Ok(face),
            _ => Err(invalid("precise solid union target requires faces")),
        })
        .collect()
}

fn cutting_target(content: &PreciseContentV1, t: &program::Target) -> Result<Vec<FaceId>> {
    if t.entity_kind != EntityKind::Face
        || t.min_count == 0
        || t.max_count > precise::cutting::MAX_SOURCE_FACES
    {
        return Err(invalid(
            "precise cutting requires a bounded count-checked complete component face target",
        ));
    }
    target(content, t)?
        .entities
        .into_iter()
        .map(|e| match e {
            EntityRef::Face(face) => Ok(face),
            _ => Err(invalid("precise cutting target requires faces")),
        })
        .collect()
}

fn connection_target(
    content: &PreciseContentV1,
    t: &program::Target,
    kind: EntityKind,
) -> Result<Vec<u64>> {
    if t.entity_kind != kind || t.min_count == 0 || t.max_count > 256 {
        return Err(invalid(
            "precise connection requires 1..=256 count-checked faces or edges of the declared target kind",
        ));
    }
    target(content, t)?
        .entities
        .into_iter()
        .map(|e| match (e, kind) {
            (EntityRef::Face(f), EntityKind::Face) => Ok(f.0),
            (EntityRef::Edge(e), EntityKind::Edge) => Ok(e.0),
            _ => Err(invalid("precise connection target entity kind mismatch")),
        })
        .collect()
}

fn required_capabilities(s: &State) -> Vec<String> {
    let mut required = BTreeSet::new();
    for content in std::iter::once(&s.initial)
        .chain(std::iter::once(&s.content))
        .chain(
            s.history
                .iter()
                .chain(s.requests.values())
                .flat_map(|e| [&e.before, &e.after]),
        )
    {
        if let Some(stack) = &content.feature_stack {
            required.insert("precise_feature_stack_v1".to_string());
            for f in &stack.features {
                if let crate::precise_features::FeatureOperation::ProfileSolid { profile, .. } =
                    &f.operation
                    && profile.detail_roles
                {
                    required.insert("precise_solid_detailing_v1".to_string());
                }
                required.insert(
                    match f.operation {
                        crate::precise_features::FeatureOperation::SolidUnion { .. } => {
                            "precise_solid_union_v1"
                        }
                        crate::precise_features::FeatureOperation::PlaneTrim { .. }
                        | crate::precise_features::FeatureOperation::PlaneBisect { .. }
                        | crate::precise_features::FeatureOperation::ProfileCut { .. } => {
                            "precise_cutting_v1"
                        }
                        crate::precise_features::FeatureOperation::RoundedSolidDetail {
                            ..
                        }
                        | crate::precise_features::FeatureOperation::RimFillet { .. } => {
                            "precise_rounded_solid_detailing_v1"
                        }
                        crate::precise_features::FeatureOperation::SolidDetail { .. }
                        | crate::precise_features::FeatureOperation::RimChamfer { .. } => {
                            "precise_solid_detailing_v1"
                        }
                        crate::precise_features::FeatureOperation::OpenBoundary { .. }
                        | crate::precise_features::FeatureOperation::CapBoundary { .. }
                        | crate::precise_features::FeatureOperation::ResampleBoundary { .. }
                        | crate::precise_features::FeatureOperation::BridgeLoops { .. }
                        | crate::precise_features::FeatureOperation::StitchLoops { .. } => {
                            "precise_connections_v1"
                        }
                        crate::precise_features::FeatureOperation::Revolve { .. }
                        | crate::precise_features::FeatureOperation::ProfileSweep { .. }
                        | crate::precise_features::FeatureOperation::Loft { .. }
                        | crate::precise_features::FeatureOperation::OpenSweep { .. } => {
                            "precise_constructors_v1"
                        }
                        crate::precise_features::FeatureOperation::ProfileSolid { .. } => {
                            "precise_profile_solids_v1"
                        }
                        crate::precise_features::FeatureOperation::QuadShell { .. } => {
                            "precise_quad_shell_v1"
                        }
                        crate::precise_features::FeatureOperation::Place { .. } => {
                            "precise_rigid_placement_v1"
                        }
                    }
                    .to_string(),
                );
            }
        }
    }
    for entry in s.history.iter().chain(s.requests.values()) {
        if entry.plans.iter().any(|plan| {
            plan.geometry_checks.iter().any(|check| {
                matches!(
                    check,
                    precise::PreciseGeometryCheckV1::UnionPlacement { .. }
                )
            })
        }) {
            required.insert("precise_solid_union_v1".to_string());
        }
        if entry.plans.iter().any(|plan| {
            plan.geometry_checks
                .iter()
                .any(|check| matches!(check, precise::PreciseGeometryCheckV1::CutPlacement { .. }))
        }) {
            required.insert("precise_cutting_v1".to_string());
        }
        if entry.plans.iter().any(|plan| {
            plan.geometry_checks
                .iter()
                .any(|check| matches!(check, precise::PreciseGeometryCheckV1::StitchMotion { .. }))
        }) {
            required.insert("precise_connections_v1".to_string());
        }
        for command in &entry.commands {
            if let Command::PreciseFeatureStack { action } = command {
                use crate::precise_features::{Action, FeatureOperation, ParameterEdit};
                let uses_union = match action {
                    Action::Define { features } => features
                        .iter()
                        .any(|f| matches!(f.operation, FeatureOperation::SolidUnion { .. })),
                    Action::EditSolidUnion { .. } => true,
                    Action::EditBatch { edits } => edits
                        .iter()
                        .any(|edit| matches!(edit, ParameterEdit::SolidUnion { .. })),
                    _ => false,
                };
                if uses_union {
                    required.insert("precise_solid_union_v1".to_string());
                }
            }
            if matches!(
                command,
                Command::PreciseRevolve { .. }
                    | Command::PreciseProfileSweep { .. }
                    | Command::PreciseLoft { .. }
                    | Command::PreciseOpenSweep { .. }
            ) {
                required.insert("precise_constructors_v1".to_string());
            }
            if let Command::PreciseProfileSolid { profile, .. } = command {
                required.insert("precise_profile_solids_v1".to_string());
                if profile.detail_roles {
                    required.insert("precise_solid_detailing_v1".to_string());
                }
            }
            if matches!(command, Command::PreciseFeatureStack { .. }) {
                required.insert("precise_feature_stack_v1".to_string());
            }
            if matches!(
                command,
                Command::PreciseFeatureStack {
                    action: crate::precise_features::Action::EditBatch { .. }
                }
            ) {
                required.insert("precise_feature_batch_edits_v1".to_string());
            }
            if let Command::ApplyToTarget { operation, .. } = command {
                match operation {
                    SelectionOperation::PreciseSolidUnion { .. } => {
                        required.insert("precise_solid_union_v1".to_string());
                    }
                    SelectionOperation::PrecisePlaneTrim { .. }
                    | SelectionOperation::PrecisePlaneBisect { .. }
                    | SelectionOperation::PreciseProfileCut { .. } => {
                        required.insert("precise_cutting_v1".to_string());
                    }
                    SelectionOperation::PreciseRoundedSolidDetail { .. }
                    | SelectionOperation::PreciseRimFillet { .. } => {
                        required.insert("precise_rounded_solid_detailing_v1".to_string());
                    }
                    SelectionOperation::PreciseSolidDetail { .. }
                    | SelectionOperation::PreciseRimChamfer { .. } => {
                        required.insert("precise_solid_detailing_v1".to_string());
                    }
                    SelectionOperation::PreciseOpenBoundary { .. }
                    | SelectionOperation::PreciseCapBoundary { .. }
                    | SelectionOperation::PreciseResampleBoundary { .. }
                    | SelectionOperation::PreciseBridgeLoops { .. }
                    | SelectionOperation::PreciseStitchLoops { .. } => {
                        required.insert("precise_connections_v1".to_string());
                    }
                    SelectionOperation::PrecisePlace { .. } => {
                        required.insert("precise_rigid_placement_v1".to_string());
                    }
                    SelectionOperation::PreciseQuadShell { .. } => {
                        required.insert("precise_quad_shell_v1".to_string());
                    }
                    _ => (),
                }
            }
        }
    }
    required.into_iter().collect()
}

fn digest(s: &State) -> Result<String> {
    Ok(checksum_bytes(&serde_json::to_vec(s)?))
}

fn checksum_bytes(bytes: &[u8]) -> String {
    let h = bytes.iter().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
    });
    format!("fnv1a64:{h:016x}")
}

fn same_content(a: &PreciseContentV1, b: &PreciseContentV1) -> bool {
    // Keep the old canonical serializer on nonfinite/unsupported payloads: it
    // can serialize them as null, so bit comparison would change its semantics.
    let PreciseContentV1 {
        mesh: a_mesh,
        selections: a_selections,
        outputs: a_outputs,
        feature_stack: a_stack,
    } = a;
    let PreciseContentV1 {
        mesh: b_mesh,
        selections: b_selections,
        outputs: b_outputs,
        feature_stack: b_stack,
    } = b;
    if let Some(mesh_equal) = precise::finite_bits_equal_ignoring_allocator(a_mesh, b_mesh) {
        return mesh_equal
            && a_selections == b_selections
            && a_outputs == b_outputs
            && match (a_stack, b_stack) {
                (None, None) => true,
                (Some(a), Some(b)) => exact(a, b),
                _ => false,
            };
    }
    same_content_serialized(a, b)
}
fn same_content_serialized(a: &PreciseContentV1, b: &PreciseContentV1) -> bool {
    if a.mesh.next_id == b.mesh.next_id {
        return exact(a, b);
    }
    let mut a = a.clone();
    a.mesh.next_id = b.mesh.next_id;
    exact(&a, b)
}
fn exact<A: Serialize + ?Sized, B: Serialize + ?Sized>(a: &A, b: &B) -> bool {
    match (serde_json::to_vec(a), serde_json::to_vec(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

pub(crate) fn unique_names<'de, D, V>(
    deserializer: D,
) -> std::result::Result<BTreeMap<String, V>, D::Error>
where
    D: serde::Deserializer<'de>,
    V: Deserialize<'de>,
{
    struct Visitor<V>(std::marker::PhantomData<V>);
    impl<'de, V: Deserialize<'de>> serde::de::Visitor<'de> for Visitor<V> {
        type Value = BTreeMap<String, V>;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a bounded map with unique names")
        }
        fn visit_map<M: serde::de::MapAccess<'de>>(
            self,
            mut access: M,
        ) -> std::result::Result<Self::Value, M::Error> {
            let mut out = BTreeMap::new();
            while let Some((k, v)) = access.next_entry::<String, V>()? {
                if out.len() >= 4096 || !valid_name(&k) || out.insert(k, v).is_some() {
                    return Err(serde::de::Error::custom(
                        "duplicate, invalid, or excessive precise map name",
                    ));
                }
            }
            Ok(out)
        }
    }
    deserializer.deserialize_map(Visitor(std::marker::PhantomData))
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Reference;
    impl PreciseExecutor for Reference {
        fn backend_name(&self) -> &str {
            "explicit-reference"
        }
        fn execute_precise(
            &mut self,
            p: &PreciseOperationPlanV1,
        ) -> std::result::Result<PreciseMeshV1, String> {
            precise::execute_reference(p).map_err(|e| e.to_string())
        }
    }
    fn new() -> PreciseDocumentV1 {
        let d = Document::new(PolyMesh::default()).unwrap();
        PreciseDocumentV1::from_legacy(d.content()).unwrap()
    }
    fn select(name: &str) -> Vec<Command> {
        vec![Command::SetSelection {
            name: name.into(),
            selection: Selection::default(),
        }]
    }
    fn rechecksum(value: &mut serde_json::Value) {
        let state: State = serde_json::from_value(value["payload"].clone()).unwrap();
        value["checksum"] = serde_json::Value::String(digest(&state).unwrap());
    }
    #[test]
    fn precise_shell_named_outputs_and_native_recovery() {
        let cube = mesh_model::evaluate_reference(
            &mesh_model::plan(
                &PolyMesh::default(),
                &Operation::Primitive(mesh_model::Primitive::Box { size: [2.; 3] }),
            )
            .unwrap(),
        )
        .unwrap();
        let face = *cube.faces.keys().next().unwrap();
        let source = mesh_model::evaluate_reference(
            &mesh_model::plan(
                &cube,
                &Operation::DeleteFaces {
                    faces: cube.faces.keys().filter(|&&f| f != face).copied().collect(),
                },
            )
            .unwrap(),
        )
        .unwrap();
        let legacy = Document::new(source).unwrap();
        let mut d = PreciseDocumentV1::from_legacy(legacy.content()).unwrap();
        let before = d.content().mesh.clone();
        let commands = vec![
            Command::SetSelection {
                name: "sheet".into(),
                selection: Selection::faces([face]),
            },
            Command::ApplyToTarget {
                target: program::Target {
                    source: program::Source::Named {
                        name: "sheet".into(),
                    },
                    entity_kind: EntityKind::Face,
                    min_count: 1,
                    max_count: 1,
                },
                operation: SelectionOperation::PreciseQuadShell {
                    params: precise::PreciseQuadShellParams {
                        thickness: 0.1,
                        placement: mesh_model::variable_shell::ShellPlacement::Outward,
                        weights: vec![],
                    },
                },
                output_prefix: Some("solid".into()),
            },
        ];
        let prepared = d
            .prepare("shell".into(), commands.clone(), &mut Reference)
            .unwrap();
        assert_eq!(d.content().mesh, before);
        d.commit(prepared).unwrap();
        let after = d.content().mesh.clone();
        assert_eq!(d.content().outputs["solid.faces"].entities.len(), 6);
        assert_eq!(d.content().outputs["solid.front"].entities.len(), 1);
        assert_eq!(d.content().outputs["solid.back"].entities.len(), 1);
        assert_eq!(d.content().outputs["solid.rim"].entities.len(), 4);
        assert!(
            d.apply("shell".into(), commands, &mut Reference)
                .unwrap()
                .replayed
        );
        let native = d.to_json().unwrap();
        assert!(native.contains("precise_quad_shell_v1"));
        let mut restored = PreciseDocumentV1::from_json(&native).unwrap();
        restored.undo().unwrap();
        let mut expected = before;
        expected.next_id = restored.content().mesh.next_id;
        assert_eq!(restored.content().mesh, expected);
        restored.redo().unwrap();
        assert_eq!(restored.content().mesh, after);
        let mut forged: serde_json::Value = serde_json::from_str(&native).unwrap();
        forged["payload"]["required_capabilities"] = serde_json::json!([]);
        rechecksum(&mut forged);
        assert!(PreciseDocumentV1::from_json(&forged.to_string()).is_err());
    }
    #[test]
    fn rigid_placement_recovery_capabilities_and_atomic_rejection() {
        let source = mesh_model::evaluate_reference(
            &mesh_model::plan(
                &PolyMesh::default(),
                &Operation::Primitive(mesh_model::Primitive::Box { size: [2.; 3] }),
            )
            .unwrap(),
        )
        .unwrap();
        let legacy = Document::new(source).unwrap();
        let mut d = PreciseDocumentV1::from_legacy(legacy.content()).unwrap();
        // Pre-feature checkpoints omit capability metadata and retain exact encoding.
        let old = d.to_json().unwrap();
        assert!(!old.contains("required_capabilities"));
        assert_eq!(
            PreciseDocumentV1::from_json(&old)
                .unwrap()
                .to_json()
                .unwrap(),
            old
        );
        let before = d.content().mesh.clone();
        let commands = vec![
            Command::SetSelection {
                name: "whole".into(),
                selection: Selection::faces(before.faces.keys().copied()),
            },
            Command::ApplyToTarget {
                target: program::Target {
                    source: program::Source::Named {
                        name: "whole".into(),
                    },
                    entity_kind: EntityKind::Face,
                    min_count: 6,
                    max_count: 6,
                },
                operation: SelectionOperation::PrecisePlace {
                    params: precise::placement::Params {
                        matrix: [[0., -1., 0.], [1., 0., 0.], [0., 0., 1.]],
                        offset: [16.123456789, 0., 0.],
                    },
                },
                output_prefix: Some("placed".into()),
            },
        ];
        let p = d
            .prepare("place".into(), commands.clone(), &mut Reference)
            .unwrap();
        assert_eq!(d.content().mesh, before);
        d.commit(p).unwrap();
        let after = d.content().mesh.clone();
        assert_eq!(after.faces, before.faces);
        assert_eq!(after.edges, before.edges);
        for (v, p) in &before.vertices {
            assert!((after.vertices[v][0] - (-p[1] + 16.123456789)).abs() < 1e-12);
        }
        assert!(
            d.apply("place".into(), commands, &mut Reference)
                .unwrap()
                .replayed
        );
        let native = d.to_json().unwrap();
        let mut restored = PreciseDocumentV1::from_json(&native).unwrap();
        restored.undo().unwrap();
        assert_eq!(restored.content().mesh, before);
        restored.redo().unwrap();
        assert_eq!(restored.content().mesh, after);
        for change in [0, 1, 2] {
            let mut value: serde_json::Value = serde_json::from_str(&native).unwrap();
            match change {
                0 => value["payload"]["required_capabilities"] = serde_json::json!([]),
                1 => value["payload"]["required_capabilities"] = serde_json::json!(["unknown"]),
                _ => {
                    value["payload"]["requests"]["place"]["plans"][0]["positions"][0]["anchor"][0] =
                        99.into()
                }
            }
            rechecksum(&mut value);
            assert!(PreciseDocumentV1::from_json(&value.to_string()).is_err());
        }
        let unchanged = d.to_json().unwrap();
        let bad = vec![Command::ApplyToTarget {
            target: program::Target {
                source: program::Source::Query {
                    query: mesh_model::queries::Query::FaceBounds {
                        min: [15., -2., -2.],
                        max: [16., 2., 2.],
                        mode: mesh_model::queries::BoundsMode::Contained,
                    },
                },
                entity_kind: EntityKind::Face,
                min_count: 1,
                max_count: 5,
            },
            operation: SelectionOperation::PrecisePlace {
                params: precise::placement::Params {
                    matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                    offset: [1., 0., 0.],
                },
            },
            output_prefix: None,
        }];
        assert!(d.apply("partial".into(), bad, &mut Reference).is_err());
        assert_eq!(d.to_json().unwrap(), unchanged);
    }
    #[test]
    fn actual_subdivision_preserves_private_source_native_replay_and_highwater() {
        let source = mesh_model::evaluate_reference(
            &mesh_model::plan(
                &PolyMesh::default(),
                &Operation::Primitive(mesh_model::Primitive::Box { size: [2.; 3] }),
            )
            .unwrap(),
        )
        .unwrap();
        let legacy = Document::new(source).unwrap();
        let mut d = PreciseDocumentV1::from_legacy(legacy.content()).unwrap();
        let source = d.content().mesh.clone();
        d.apply(
            "whole".into(),
            vec![Command::SetSelection {
                name: "whole".into(),
                selection: Selection::faces(source.faces.keys().copied()),
            }],
            &mut Reference,
        )
        .unwrap();
        let t = program::Target {
            source: program::Source::Named {
                name: "whole".into(),
            },
            entity_kind: EntityKind::Face,
            min_count: 6,
            max_count: 6,
        };
        let commands = vec![Command::ApplyToTarget {
            target: t,
            operation: SelectionOperation::Subdivide {},
            output_prefix: Some("surface".into()),
        }];
        let revision = d.revision();
        let prepared = d
            .prepare("subdivision".into(), commands.clone(), &mut Reference)
            .unwrap();
        assert!(exact(&d.content().mesh, &source));
        assert_eq!(d.revision(), revision);
        assert_eq!(prepared.preview().mesh.faces.len(), 24);
        d.commit(prepared).unwrap();
        let result = d.content().mesh.clone();
        assert_eq!(d.content().outputs["surface.quads"].entities.len(), 24);
        assert!(
            d.apply("subdivision".into(), commands.clone(), &mut Reference)
                .unwrap()
                .replayed
        );
        let native = d.to_json().unwrap();
        let mut restored = PreciseDocumentV1::from_json(&native).unwrap();
        assert!(exact(&restored.content().mesh, &result));
        assert!(exact(&restored.state.initial.mesh, &source));
        restored.undo().unwrap();
        let mut expected = source.clone();
        expected.next_id = restored.content().mesh.next_id;
        assert!(exact(&restored.content().mesh, &expected));
        assert!(expected.next_id >= result.next_id);
        restored.redo().unwrap();
        let mut expected = result.clone();
        expected.next_id = restored.content().mesh.next_id;
        assert!(exact(&restored.content().mesh, &expected));
        restored.undo().unwrap();
        let branch = restored
            .apply("subdivision-branch".into(), commands, &mut Reference)
            .unwrap();
        assert_eq!(branch.outputs["surface.faces"].entities.len(), 24);
        assert!(restored.content().mesh.next_id > result.next_id);
        assert!(PreciseDocumentV1::from_json(&restored.to_json().unwrap()).is_ok());
        let mut partial = PreciseDocumentV1::from_legacy(legacy.content()).unwrap();
        let before = partial.content().clone();
        let t = program::Target {
            source: program::Source::Named {
                name: "partial".into(),
            },
            entity_kind: EntityKind::Face,
            min_count: 1,
            max_count: 1,
        };
        let commands = vec![
            Command::SetSelection {
                name: "partial".into(),
                selection: Selection::faces([*source.faces.keys().next().unwrap()]),
            },
            Command::ApplyToTarget {
                target: t,
                operation: SelectionOperation::Subdivide {},
                output_prefix: None,
            },
        ];
        assert!(
            partial
                .apply("partial".into(), commands, &mut Reference)
                .is_err()
        );
        assert!(exact(partial.content(), &before));
        assert_eq!(partial.revision(), 0);
    }
    #[test]
    fn preview_atomicity_replay_history_and_recovery() {
        let mut d = new();
        let before = d.content().clone();
        let p = d
            .prepare("first".into(), select("empty"), &mut Reference)
            .unwrap();
        assert_eq!(d.revision(), 0);
        assert_eq!(d.content(), &before);
        let stale = d
            .prepare("stale".into(), select("stale"), &mut Reference)
            .unwrap();
        d.commit(p).unwrap();
        assert!(matches!(d.commit(stale), Err(DocumentError::Stale)));
        assert!(
            d.apply("first".into(), select("empty"), &mut Reference)
                .unwrap()
                .replayed
        );
        assert_eq!(d.revision(), 1);
        assert!(matches!(
            d.apply("first".into(), select("changed"), &mut Reference),
            Err(DocumentError::RequestConflict)
        ));
        d.undo().unwrap();
        assert_eq!(d.content(), &before);
        d.redo().unwrap();
        assert!(d.content().selections.contains_key("empty"));
        let text = d.to_json().unwrap();
        let mut restored = PreciseDocumentV1::from_json(&text).unwrap();
        assert_eq!(restored.content(), d.content());
        assert!(
            restored
                .apply("first".into(), select("empty"), &mut Reference)
                .unwrap()
                .replayed
        );
        let p = d
            .prepare("foreign".into(), select("foreign"), &mut Reference)
            .unwrap();
        assert!(matches!(restored.commit(p), Err(DocumentError::Stale)));
        restored.undo().unwrap();
        restored
            .apply("branch".into(), select("branch"), &mut Reference)
            .unwrap();
        assert!(!restored.can_redo());
        assert!(PreciseDocumentV1::from_json(&restored.to_json().unwrap()).is_ok());
    }
    #[test]
    fn unsupported_commands_and_count_checks_publish_nothing() {
        let mut d = new();
        let before = d.to_json().unwrap();
        let commands = vec![
            Command::SetSelection {
                name: "partial".into(),
                selection: Selection::default(),
            },
            Command::BakeProgram {},
        ];
        assert!(d.apply("bad".into(), commands, &mut Reference).is_err());
        assert_eq!(before, d.to_json().unwrap());
        d.apply("select".into(), select("empty"), &mut Reference)
            .unwrap();
        let t = program::Target {
            source: program::Source::Named {
                name: "empty".into(),
            },
            entity_kind: EntityKind::Face,
            min_count: 1,
            max_count: 1,
        };
        assert!(d.resolve(&t).is_err());
    }
    #[test]
    fn rechecksummed_abandoned_branch_cannot_reuse_allocated_ids() {
        let source = mesh_model::evaluate_reference(
            &mesh_model::plan(
                &PolyMesh::default(),
                &Operation::Primitive(mesh_model::Primitive::Box { size: [2.; 3] }),
            )
            .unwrap(),
        )
        .unwrap();
        let legacy = Document::new(source).unwrap();
        let mut d = PreciseDocumentV1::from_legacy(legacy.content()).unwrap();
        d.apply(
            "whole".into(),
            vec![Command::SetSelection {
                name: "whole".into(),
                selection: Selection::faces(d.content().mesh.faces.keys().copied()),
            }],
            &mut Reference,
        )
        .unwrap();
        let commands = vec![Command::ApplyToTarget {
            target: program::Target {
                source: program::Source::Named {
                    name: "whole".into(),
                },
                entity_kind: EntityKind::Face,
                min_count: 6,
                max_count: 6,
            },
            operation: SelectionOperation::Subdivide {},
            output_prefix: Some("surface".into()),
        }];
        d.apply("abandoned".into(), commands.clone(), &mut Reference)
            .unwrap();
        d.undo().unwrap();
        d.apply("branch".into(), commands, &mut Reference).unwrap();
        let mut value: serde_json::Value = serde_json::from_str(&d.to_json().unwrap()).unwrap();
        let branch_revision = value["payload"]["requests"]["branch"]["receipt"]["revision"].clone();
        let mut forged = value["payload"]["requests"]["abandoned"].clone();
        forged["receipt"]["request_id"] = "branch".into();
        forged["receipt"]["revision"] = branch_revision;
        value["payload"]["requests"]["branch"] = forged.clone();
        value["payload"]["history"][1] = forged.clone();
        value["payload"]["content"] = forged["after"].clone();
        rechecksum(&mut value);
        let error = match PreciseDocumentV1::from_json(&value.to_string()) {
            Ok(_) => panic!("forged allocator branch was accepted"),
            Err(e) => e,
        };
        assert!(
            error
                .to_string()
                .contains("rewinds persistent ID high-water"),
            "{error}"
        );
    }
    #[test]
    fn precise_writer_matches_the_value_roundtrip_on_float_and_id_boundaries() {
        let plan = mesh_model::plan(
            &PolyMesh::default(),
            &Operation::Primitive(mesh_model::Primitive::Box { size: [2.; 3] }),
        )
        .unwrap();
        let mut source = mesh_model::evaluate_reference(&plan).unwrap();
        let face = *source.faces.keys().next().unwrap();
        source.faces.get_mut(&face).unwrap().corner_uvs[0] = [-0., f32::from_bits(1)];
        source.next_id = 9_007_199_254_740_993;
        let ordinary = Document::new(source).unwrap();
        let mut doc = PreciseDocumentV1::from_legacy(ordinary.content()).unwrap();
        doc.apply("keep".into(), select("empty"), &mut Reference)
            .unwrap();
        let historical = Envelope {
            precise_schema: 1,
            checksum: digest(&doc.state).unwrap(),
            payload: serde_json::from_value(serde_json::to_value(&doc.state).unwrap()).unwrap(),
        };
        let encoded = doc.to_json().unwrap();
        assert_eq!(
            encoded,
            encode_checkpoint(&historical, MAX_FILE_BYTES).unwrap()
        );
        let restored = PreciseDocumentV1::from_json(&encoded).unwrap();
        assert_eq!(restored.next_id(), 9_007_199_254_740_993);
        assert_eq!(
            restored.content().mesh.faces[&face].corner_uvs[0].map(f32::to_bits),
            [0x8000_0000, 1]
        );
    }

    #[test]
    fn precise_history_rechecks_the_starting_content_of_an_abandoned_branch() {
        let mut doc = new();
        doc.apply("kept".into(), select("first"), &mut Reference)
            .unwrap();
        doc.apply("abandoned".into(), select("second"), &mut Reference)
            .unwrap();
        doc.undo().unwrap();
        doc.apply("fork".into(), select("third"), &mut Reference)
            .unwrap();
        // This detached request is outside the visible verified chain.
        let entry = Arc::make_mut(doc.state.requests.get_mut("abandoned").unwrap());
        entry
            .before
            .selections
            .insert("dangling".into(), Selection::faces([FaceId(u64::MAX)]));
        let error = doc.to_json().unwrap_err();
        assert!(
            error
                .to_string()
                .contains("invalid precise selection/output"),
            "{error}"
        );
    }

    #[test]
    fn allocator_highwater_and_cross_session_previews_are_retained() {
        let mut d = new();
        d.state.next_id = 9_007_199_254_740_993;
        let p = d
            .prepare("reserved".into(), select("empty"), &mut Reference)
            .unwrap();
        assert_eq!(p.preview().mesh.next_id, 9_007_199_254_740_993);
        let native = d.to_json().unwrap();
        let mut loaded = PreciseDocumentV1::from_json(&native).unwrap();
        assert!(matches!(loaded.commit(p), Err(DocumentError::Stale)));
        d.apply("selected".into(), select("empty"), &mut Reference)
            .unwrap();
        d.undo().unwrap();
        assert_eq!(d.content().mesh.next_id, 9_007_199_254_740_993);
        d.apply("branch".into(), select("branch"), &mut Reference)
            .unwrap();
        let loaded = PreciseDocumentV1::from_json(&d.to_json().unwrap()).unwrap();
        assert_eq!(loaded.state.next_id, 9_007_199_254_740_993);
    }
    #[test]
    fn explicit_resource_limits_reject_atomically_and_duplicate_names_reject() {
        let mut d = new();
        let before = d.content().clone();
        assert!(
            d.apply(
                "many".into(),
                vec![
                    Command::SetSelection {
                        name: "x".into(),
                        selection: Selection::default()
                    };
                    257
                ],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), 0);
        for i in 0..4096 {
            d.state
                .content
                .selections
                .insert(format!("name{i}"), Selection::default());
        }
        let before = d.content().clone();
        assert!(
            d.apply("names".into(), select("one_too_many"), &mut Reference)
                .is_err()
        );
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), 0);
        let mesh = serde_json::to_string(&PreciseMeshV1::default()).unwrap();
        let duplicate = format!(
            r#"{{"mesh":{mesh},"selections":{{"same":{{"entities":[]}},"same":{{"entities":[]}}}},"outputs":{{}}}}"#
        );
        assert!(serde_json::from_str::<PreciseContentV1>(&duplicate).is_err());
    }
    #[test]
    fn rechecksummed_native_corruption_is_rejected_without_panics() {
        let mut d = new();
        d.apply("first".into(), select("empty"), &mut Reference)
            .unwrap();
        let original: serde_json::Value = serde_json::from_str(&d.to_json().unwrap()).unwrap();
        for path in [0, 1, 2, 3, 4] {
            let mut v = original.clone();
            match path {
                0 => v["payload"]["history"][0]["receipt"]["revision"] = 0.into(),
                1 => v["payload"]["content"]["selections"] = serde_json::json!({}),
                2 => v["payload"]["requests"]["first"]["receipt"]["backend"] = "".into(),
                3 => {
                    v["payload"]["history"][0]["commands"] =
                        serde_json::json!([{"command":"bake_program"}])
                }
                _ => v["payload"]["initial"]["mesh"]["next_id"] = 9.into(),
            };
            rechecksum(&mut v);
            assert!(
                PreciseDocumentV1::from_json(&serde_json::to_string(&v).unwrap()).is_err(),
                "corruption {path}"
            );
        }
        let mut empty: serde_json::Value = serde_json::from_str(&new().to_json().unwrap()).unwrap();
        empty["payload"]["content"]["selections"] =
            serde_json::json!({"fabricated":{"entities":[]}});
        rechecksum(&mut empty);
        assert!(PreciseDocumentV1::from_json(&empty.to_string()).is_err());
    }
}

#[cfg(test)]
#[path = "precise_features_tests.rs"]
mod feature_tests;

#[cfg(test)]
#[path = "precise_connections_tests.rs"]
mod connection_tests;

#[cfg(test)]
#[path = "precise_membership_tests.rs"]
mod content_membership_tests;

#[cfg(test)]
#[path = "precise_cutting_tests.rs"]
mod cutting_tests;

#[cfg(test)]
#[path = "precise_union_tests.rs"]
mod union_tests;

#[cfg(test)]
#[path = "precise_content_equality_tests.rs"]
mod content_equality_tests;
