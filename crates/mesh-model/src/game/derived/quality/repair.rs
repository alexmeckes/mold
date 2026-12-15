//! Explicit bounded source repair. Preservation-mode preflight stays unchanged.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QualityRepairOptions {
    /// Hard floor, not a requested final count. Repair stops at the first pass.
    pub minimum_triangles: usize,
    pub max_error: f32,
    pub lod: LodOptions,
    pub limits: LodQualityLimits,
}

/// Worst normalized deficits, not per-triangle improvement guarantees.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct QualityRepairViolation {
    pub triangle_shape: f64,
    pub triangle_angle: f64,
    pub triangle_edge_ratio: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct QualityRepairResult {
    /// Exact passing-source no-ops preserve authored polygons and report no
    /// reduction_cost because no QEM objective was executed.
    pub lod: QualityLod,
    pub success: bool,
    pub changed: bool,
    pub initial_quality: crate::quality::Report,
    pub final_quality: crate::quality::Report,
    /// Normalized worst deficits: shape, minimum angle, maximum edge ratio.
    /// Each component is non-increasing over committed collapses or atomic batches.
    pub initial_violation: QualityRepairViolation,
    pub final_violation: QualityRepairViolation,
}

pub fn repair_mesh_quality(
    source: &PolyMesh,
    options: &QualityRepairOptions,
) -> Result<QualityRepairResult, ModelError> {
    let triangles = validate_repair_options(source, options)?;
    let initial_quality = crate::quality::inspect(source, Some(source), &options.limits.quality)?;
    if options.limits.check(&initial_quality).is_ok() {
        let zero = QualityRepairViolation {
            triangle_shape: 0.,
            triangle_angle: 0.,
            triangle_edge_ratio: 0.,
        };
        return Ok(QualityRepairResult {
            lod: QualityLod {
                lod: Lod {
                    mesh: source.clone(),
                    requested_triangles: options.minimum_triangles,
                    actual_triangles: triangles,
                    target_reached: triangles <= options.minimum_triangles,
                    collapsed_edges: 0,
                    termination: "quality_reached".into(),
                },
                method: options.lod.method,
                // No reduction objective is executed for an exact source no-op.
                reduction_cost: None,
                max_cluster_error: 0.,
                logical_quads: source
                    .faces
                    .values()
                    .filter(|f| f.vertices.len() == 4)
                    .count(),
                candidate_attempts: 0,
                diagnostics: Some(LodDiagnostics::default()),
                fidelity: options
                    .lod
                    .uses_fidelity()
                    .then(|| fidelity::Reference::new(source).map(|r| r.report(source)))
                    .transpose()?,
                quality_guard: None,
            },
            success: true,
            changed: false,
            initial_quality: initial_quality.clone(),
            final_quality: initial_quality,
            initial_violation: zero,
            final_violation: zero,
        });
    }
    let prepared = prepare_reduction(
        source,
        options.minimum_triangles,
        options.max_error,
        &options.lod,
    )?;
    let reference = Reference::new(
        source,
        &prepared.mesh,
        &options.limits,
        initial_quality.clone(),
    )?;
    let initial_violation = reference.violation(&initial_quality);
    let (lod, reference) = reduce_prepared_core(
        prepared,
        options.minimum_triangles,
        options.max_error,
        &options.lod,
        Some(reference),
    )?;
    let reference = reference.unwrap();
    Ok(QualityRepairResult {
        success: reference.success(),
        changed: lod.lod.mesh != *source,
        initial_violation,
        final_violation: reference.violation(&reference.report),
        initial_quality,
        final_quality: reference.report,
        lod,
    })
}

/// Shared preflight so pipeline stages reject invalid policies before editing.
pub(super) fn validate_repair_options(
    source: &PolyMesh,
    options: &QualityRepairOptions,
) -> Result<usize, ModelError> {
    if options.lod.quality_limits.is_some() {
        return Err(invalid("quality repair rejects nested lod.quality_limits"));
    }
    check_lod_options(&options.lod)?;
    if options.lod.method == LodMethod::Midpoint {
        return Err(invalid("quality repair requires qem or quad_aware"));
    }
    options.limits.validate()?;
    crate::spatial::ValidatedContactSurface::default().validate_candidate(source)?;
    check_simplify_parameters(source, usize::MAX, options.max_error)?;
    let triangles = triangulate(source)?.mesh.triangles.len();
    if options.minimum_triangles == 0 || options.minimum_triangles > triangles {
        return Err(invalid(
            "quality repair minimum_triangles must be in 1..=source triangle count",
        ));
    }
    if options.lod.method == LodMethod::QuadAware
        && source
            .faces
            .values()
            .any(|f| !f.hole_starts.is_empty() || !(3..=4).contains(&f.vertices.len()))
    {
        return Err(unsupported(
            "quad-aware LOD accepts unholed triangles and logical quads only",
        ));
    }
    Ok(triangles)
}

pub(super) struct Reference {
    original: PolyMesh,
    pub(super) limits: LodQualityLimits,
    report: crate::quality::Report,
}
impl Reference {
    fn new(
        original: &PolyMesh,
        prepared: &PolyMesh,
        limits: &LodQualityLimits,
        source_report: crate::quality::Report,
    ) -> Result<Self, ModelError> {
        let mut result = Self {
            original: original.clone(),
            limits: limits.clone(),
            report: source_report,
        };
        result
            .check_hard(&result.report)
            .map_err(|_| invalid("quality repair source exceeds hard surface limits"))?;
        // Preparation may triangulate polygons. It must preserve hard limits and
        // must not increase the source's normalized shape deficits either.
        if original != prepared {
            let report = result.inspect(prepared)?;
            result.check_candidate(&report).map_err(|_| invalid("quality repair preparation worsens source quality or exceeds hard surface limits"))?;
            result.report = report;
        }
        Ok(result)
    }
    /// Bounded evaluator hotspots guide ordering only. They do not enumerate
    /// every violation or replace complete shape checks on accepted candidates.
    pub(super) fn priority_vertices(&self) -> BTreeSet<VertexId> {
        self.report
            .shape_hotspots
            .iter()
            .chain(&self.report.angle_hotspots)
            .filter(|triangle| {
                self.limits
                    .minimum_triangle_shape
                    .is_some_and(|v| triangle.shape < v)
                    || self
                        .limits
                        .minimum_triangle_angle_degrees
                        .is_some_and(|v| triangle.minimum_angle_degrees < v)
                    || self
                        .limits
                        .maximum_triangle_edge_ratio
                        .is_some_and(|v| triangle.edge_ratio > v)
            })
            .flat_map(|triangle| triangle.source.vertices)
            .collect()
    }
    pub(super) fn inspect(&self, mesh: &PolyMesh) -> Result<crate::quality::Report, ModelError> {
        crate::quality::inspect(mesh, Some(&self.original), &self.limits.quality)
    }
    fn violation(&self, report: &crate::quality::Report) -> QualityRepairViolation {
        let values = [
            self.limits.minimum_triangle_shape.map_or(0., |v| {
                report.triangle_shape.as_ref().map_or(f64::MAX, |d| {
                    if v == 0. {
                        0.
                    } else {
                        ((v - d.min) / v).max(0.)
                    }
                })
            }),
            self.limits.minimum_triangle_angle_degrees.map_or(0., |v| {
                report
                    .triangle_minimum_angle_degrees
                    .as_ref()
                    .map_or(f64::MAX, |d| {
                        if v == 0. {
                            0.
                        } else {
                            ((v - d.min) / v).max(0.)
                        }
                    })
            }),
            self.limits.maximum_triangle_edge_ratio.map_or(0., |v| {
                report
                    .triangle_edge_ratio
                    .as_ref()
                    .map_or(f64::MAX, |d| (d.max / v - 1.).max(0.))
            }),
        ];
        QualityRepairViolation {
            triangle_shape: values[0],
            triangle_angle: values[1],
            triangle_edge_ratio: values[2],
        }
    }
    pub(super) fn check_hard(&self, report: &crate::quality::Report) -> Result<(), Rejection> {
        let mut hard = self.limits.clone();
        hard.minimum_triangle_shape = None;
        hard.minimum_triangle_angle_degrees = None;
        hard.maximum_triangle_edge_ratio = None;
        hard.check(report)
    }
    pub(super) fn check_candidate(&self, report: &crate::quality::Report) -> Result<(), Rejection> {
        self.check_hard(report)?;
        let p = self.violation(&self.report);
        let n = self.violation(report);
        let previous = [p.triangle_shape, p.triangle_angle, p.triangle_edge_ratio];
        let next = [n.triangle_shape, n.triangle_angle, n.triangle_edge_ratio];
        for (i, rejection) in [
            Rejection::TriangleShapeLimit,
            Rejection::TriangleAngleLimit,
            Rejection::TriangleEdgeRatioLimit,
        ]
        .into_iter()
        .enumerate()
        {
            if next[i] > previous[i] {
                return Err(rejection);
            }
        }
        Ok(())
    }
    pub(super) fn accept(&mut self, report: crate::quality::Report) {
        self.report = report;
    }
    pub(super) fn success(&self) -> bool {
        self.limits.check(&self.report).is_ok()
    }
}

pub(super) struct RepairStep {
    pub candidate: Candidate,
    pub mesh: PolyMesh,
    pub contacts: crate::spatial::ValidatedContactSurface,
    pub triangles: usize,
}
pub(super) struct Batch {
    pub steps: Vec<RepairStep>,
    pub report: crate::quality::Report,
}

/// At most four disjoint opposite-quad edges form one atomic repair strip.
/// Every private step obeys all hard guards; committed shape is compared only
/// with the last published state. Global budgets also bound failed branches.
#[allow(clippy::too_many_arguments)]
pub(super) fn try_batch(
    reference: &Reference,
    original: &PolyMesh,
    first: &Candidate,
    intermediate: &PolyMesh,
    contacts: &crate::spatial::ValidatedContactSurface,
    intermediate_triangles: usize,
    target: usize,
    max_error: f32,
    options: &LodOptions,
    quadrics: &BTreeMap<VertexId, quadrics::Quadric>,
    clusters: &BTreeMap<VertexId, Vec<Sample>>,
    fidelity: Option<&fidelity::Reference>,
    attempts: &mut usize,
    diagnostics: &mut LodDiagnostics,
) -> Result<Option<Batch>, ModelError> {
    let mut local_fidelity = fidelity.cloned();
    if let Some(reference) = &mut local_fidelity {
        reference.accept(&fidelity::incident_faces(original), first.ends);
    }
    extend_batch(
        reference,
        original,
        first,
        intermediate,
        contacts,
        intermediate_triangles,
        target,
        max_error,
        options,
        quadrics,
        clusters,
        local_fidelity.as_ref(),
        &first.ends.into_iter().collect(),
        1,
        attempts,
        diagnostics,
    )
}

#[allow(clippy::too_many_arguments)]
fn extend_batch(
    reference: &Reference,
    original: &PolyMesh,
    previous: &Candidate,
    intermediate: &PolyMesh,
    contacts: &crate::spatial::ValidatedContactSurface,
    intermediate_triangles: usize,
    target: usize,
    max_error: f32,
    options: &LodOptions,
    quadrics: &BTreeMap<VertexId, quadrics::Quadric>,
    clusters: &BTreeMap<VertexId, Vec<Sample>>,
    local_fidelity: Option<&fidelity::Reference>,
    used: &BTreeSet<VertexId>,
    depth: usize,
    attempts: &mut usize,
    diagnostics: &mut LodDiagnostics,
) -> Result<Option<Batch>, ModelError> {
    if depth >= 4 {
        return Ok(None);
    }
    let mut opposites = BTreeSet::new();
    for face in original.faces.values().filter(|f| f.vertices.len() == 4) {
        for i in 0..4 {
            if key([face.vertices[i], face.vertices[(i + 1) % 4]]) == key(previous.ends) {
                opposites.insert(key([
                    face.vertices[(i + 2) % 4],
                    face.vertices[(i + 3) % 4],
                ]));
            }
        }
    }
    let (attrs, pins) = pinned(intermediate)?;
    let incident = local_fidelity.map(|_| fidelity::incident_faces(intermediate));
    for (&edge, e) in &intermediate.edges {
        if !opposites.contains(&key(e.vertices)) {
            continue;
        }
        let [a, b] = e.vertices;
        if used.contains(&a)
            || used.contains(&b)
            || pins.contains(&a)
            || pins.contains(&b)
            || attrs[&a].1.is_some() != attrs[&b].1.is_some()
            || attrs[&a].2.is_some() != attrs[&b].2.is_some()
        {
            continue;
        }
        let q = quadrics[&a].plus(quadrics[&b]);
        let pa = intermediate.vertices[&a];
        let pb = intermediate.vertices[&b];
        let direction = sub(pb, pa);
        let length2 = dot(direction, direction);
        let mut candidates = Vec::new();
        for position in q.placements(pa, pb).into_iter().take(5) {
            let t = (dot(sub(position, pa), direction) / length2).clamp(0., 1.);
            let value = blended(attrs[&a], attrs[&b], t);
            let mut c = Candidate {
                edge,
                ends: [a, b],
                position,
                t,
                cost: q.energy(position)
                    + options.attribute_weight
                        * attribute_cost(
                            clusters[&a]
                                .iter()
                                .chain(&clusters[&b])
                                .map(|s| s.attrs.clone()),
                            &channels(value),
                        ),
            };
            if options.scores_fidelity() {
                c.cost += local_fidelity
                    .unwrap()
                    .measure(intermediate, incident.as_ref().unwrap(), &c, value)
                    .cost(options);
            }
            if c.cost.is_finite() {
                candidates.push(c);
            }
        }
        candidates.sort_by(|a, b| a.cost.total_cmp(&b.cost).then(a.t.total_cmp(&b.t)));
        for c in candidates {
            if *attempts >= 4096 {
                return Ok(None);
            }
            if diagnostics.quality_evaluations >= reference.limits.max_evaluations {
                diagnostics.quality_budget_exhausted = true;
                return Ok(None);
            }
            *attempts += 1;
            diagnostics.last_pass_attempts += 1;
            if clusters[&a].iter().chain(&clusters[&b]).any(|s| {
                let d = sub(s.p, c.position);
                dot(d, d) > f64::from(max_error).powi(2)
            }) {
                diagnostics.reject(Rejection::Displacement);
                continue;
            }
            let value = blended(attrs[&a], attrs[&b], c.t);
            let (mesh, next_contacts) = match collapse(intermediate, &c, value, contacts) {
                Ok(next) => next,
                Err(rejection) => {
                    diagnostics.reject(rejection);
                    continue;
                }
            };
            let triangles = triangulate(&mesh)?.mesh.triangles.len();
            if triangles >= intermediate_triangles || triangles < target {
                diagnostics.reject(if triangles >= intermediate_triangles {
                    Rejection::NoProgress
                } else {
                    Rejection::TargetUndershoot
                });
                continue;
            }
            if options.limits_fidelity() {
                if let Err(rejection) = local_fidelity
                    .unwrap()
                    .measure(intermediate, incident.as_ref().unwrap(), &c, value)
                    .limit(options)
                {
                    diagnostics.reject(rejection);
                    continue;
                }
            }
            diagnostics.quality_evaluations += 1;
            let report = reference.inspect(&mesh)?;
            match reference.check_candidate(&report) {
                Ok(()) => {
                    return Ok(Some(Batch {
                        steps: vec![RepairStep {
                            candidate: c,
                            mesh,
                            contacts: next_contacts,
                            triangles,
                        }],
                        report,
                    }));
                }
                Err(rejection) => {
                    if reference.check_hard(&report).is_ok() && depth + 1 < 4 {
                        let mut next_used = used.clone();
                        next_used.extend(c.ends);
                        let mut next_fidelity = local_fidelity.cloned();
                        if let Some(r) = &mut next_fidelity {
                            r.accept(incident.as_ref().unwrap(), c.ends);
                        }
                        if let Some(mut batch) = extend_batch(
                            reference,
                            original,
                            &c,
                            &mesh,
                            &next_contacts,
                            triangles,
                            target,
                            max_error,
                            options,
                            quadrics,
                            clusters,
                            next_fidelity.as_ref(),
                            &next_used,
                            depth + 1,
                            attempts,
                            diagnostics,
                        )? {
                            batch.steps.insert(
                                0,
                                RepairStep {
                                    candidate: c,
                                    mesh,
                                    contacts: next_contacts,
                                    triangles,
                                },
                            );
                            return Ok(Some(batch));
                        }
                    }
                    diagnostics.reject(rejection);
                }
            }
        }
    }
    Ok(None)
}
