//! Read-only feasibility proofs and finite sampled LOD quality assessments.
use super::*;
mod displacement;
pub use displacement::{DisplacementPackingCertificate, DisplacementPackingMetric};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct LodAssessmentOptions {
    pub quality: crate::quality::Options,
    /// Explicit finite, nonnegative bound in represented source coordinate units.
    pub maximum_sampled_distance: Option<f64>,
    /// Explicit finite bound in [0, 180], for oriented geometric normals.
    pub maximum_sampled_normal_deviation_degrees: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SampledQualityStatus {
    Pass,
    Fail,
    NotEvaluated,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct LodAssessment {
    pub method: LodMethod,
    pub requested_triangles: usize,
    /// Recounted from the assessed mesh, rather than trusted from the LOD metadata.
    pub actual_triangles: usize,
    pub target_reached: bool,
    /// Full geometry validation succeeded, including represented surface contacts.
    pub geometry_valid: bool,
    /// Pass means all explicitly supplied thresholds passed. No thresholds means
    /// not_evaluated. This does not certify appearance or Hausdorff distance.
    pub sampled_quality: SampledQualityStatus,
    pub distance_status: SampledQualityStatus,
    pub normal_deviation_status: SampledQualityStatus,
    pub quality: crate::quality::Report,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LodFeasibilityStatus {
    Impossible,
    NotProvenImpossible,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LodImpossibilityProof {
    BelowPersistentProtectedVertexFloor,
    BelowDisplacementPackingFloor,
    NoInitiallyEligibleEdges,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct LodTargetFeasibility {
    pub requested_triangles: usize,
    pub status: LodFeasibilityStatus,
    pub proof: Option<LodImpossibilityProof>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct LodTopologyAssumptions {
    pub nonempty: bool,
    pub closed: bool,
    pub connected: bool,
    pub oriented: bool,
    pub one_cycle_vertex_links: bool,
    pub no_isolated_vertices: bool,
    pub distinct_triangles: bool,
    pub euler_characteristic_two: bool,
}
impl LodTopologyAssumptions {
    fn verified(&self) -> bool {
        self.nonempty
            && self.closed
            && self.connected
            && self.oriented
            && self.one_cycle_vertex_links
            && self.no_isolated_vertices
            && self.distinct_triangles
            && self.euler_characteristic_two
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct LodFeasibility {
    pub method: LodMethod,
    pub source_triangles: usize,
    /// Exact initial reducer pins, including potentially transient attribute pins.
    pub protected_vertices: usize,
    /// Seam/crease endpoints that cannot lose their protected edge under the
    /// supported QEM contractions. Attribute-only pins are excluded from the floor.
    pub persistent_protected_vertices: usize,
    pub excluded_uncertain_protected_vertices: usize,
    /// Strongest verified triangle lower bound from persistent pins and any
    /// requested displacement certificate. Each bound uses F = 2V - 4.
    pub necessary_triangle_floor: Option<usize>,
    pub no_initially_eligible_edges: bool,
    pub topology: LodTopologyAssumptions,
    /// Reasons the protected-vertex floor is unavailable; never a reachability claim.
    pub floor_unavailable_reasons: Vec<String>,
    pub targets: Vec<LodTargetFeasibility>,
    /// Opt-in necessary bound from all-original-vertex displacement coverage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub displacement_packing: Option<DisplacementPackingCertificate>,
}

fn check_targets(targets: &[usize]) -> Result<(), ModelError> {
    if targets.is_empty()
        || targets.len() > 8
        || targets.contains(&0)
        || targets.windows(2).any(|w| w[1] >= w[0])
    {
        return Err(invalid(
            "LOD assessment targets must be 1..8 strictly decreasing positive counts",
        ));
    }
    Ok(())
}

// Bound allocations before full validation; do not relax any reducer or quality
// guard. Triangulated outputs may have more logical faces than the source.
fn check_mesh_bounds(mesh: &PolyMesh) -> Result<(), ModelError> {
    if mesh.vertices.len() > 2048 || mesh.faces.len() > crate::quality::MAX_TRIANGLES {
        return Err(invalid("LOD assessment mesh entity budget exceeded"));
    }
    if mesh.edges.len() > crate::quality::MAX_EDGES {
        return Err(invalid("LOD assessment mesh edge budget exceeded"));
    }
    let mut triangles = 0usize;
    for face in mesh.faces.values() {
        triangles = triangles
            .checked_add(face.vertices.len().saturating_sub(2))
            .and_then(|n| n.checked_add(face.hole_starts.len().checked_mul(2)?))
            .ok_or_else(|| invalid("LOD assessment triangle budget exceeded"))?;
        if triangles > crate::quality::MAX_TRIANGLES {
            return Err(invalid("LOD assessment triangle budget exceeded"));
        }
    }
    Ok(())
}

fn connected(graph: &BTreeMap<VertexId, BTreeSet<VertexId>>) -> bool {
    let Some(&start) = graph.keys().next() else {
        return false;
    };
    let mut visited = BTreeSet::from([start]);
    let mut pending = vec![start];
    while let Some(v) = pending.pop() {
        for &n in &graph[&v] {
            if visited.insert(n) {
                pending.push(n);
            }
        }
    }
    visited.len() == graph.len()
}

fn topology_assumptions(mesh: &PolyMesh) -> Result<(usize, LodTopologyAssumptions), ModelError> {
    let triangulation = triangulate(mesh)?;
    let mut edges = BTreeMap::<[VertexId; 2], Vec<[VertexId; 2]>>::new();
    let mut graph = BTreeMap::<VertexId, BTreeSet<VertexId>>::new();
    let mut links = BTreeMap::<VertexId, BTreeMap<VertexId, Vec<VertexId>>>::new();
    let mut facets = BTreeSet::new();
    let mut distinct_triangles = true;
    for triangle in &triangulation.mesh.triangles {
        let vertices = triangle.map(|i| triangulation.vertex_ids[i as usize]);
        let mut sorted = vertices;
        sorted.sort();
        distinct_triangles &= facets.insert(sorted);
        for i in 0..3 {
            let [a, b, c] = [vertices[i], vertices[(i + 1) % 3], vertices[(i + 2) % 3]];
            edges.entry(key([a, b])).or_default().push([a, b]);
            graph.entry(a).or_default().insert(b);
            graph.entry(b).or_default().insert(a);
            let link = links.entry(a).or_default();
            link.entry(b).or_default().push(c);
            link.entry(c).or_default().push(b);
        }
    }
    let one_cycle_vertex_links = links.values().all(|link| {
        link.len() >= 3
            && link
                .values()
                .all(|neighbors| neighbors.len() == 2 && neighbors[0] != neighbors[1])
            && connected(
                &link
                    .iter()
                    .map(|(&v, ns)| (v, ns.iter().copied().collect()))
                    .collect(),
            )
    });
    let triangles = triangulation.mesh.triangles.len();
    Ok((
        triangles,
        LodTopologyAssumptions {
            nonempty: triangles > 0,
            closed: !edges.is_empty() && edges.values().all(|uses| uses.len() == 2),
            connected: connected(&graph),
            oriented: edges
                .values()
                .all(|uses| uses.len() == 2 && uses[0] == [uses[1][1], uses[1][0]]),
            one_cycle_vertex_links,
            no_isolated_vertices: graph.len() == mesh.vertices.len(),
            distinct_triangles,
            euler_characteristic_two: mesh.vertices.len() as i64 - edges.len() as i64
                + triangles as i64
                == 2,
        },
    ))
}

/// Read-only necessary-condition checks. A result above the floor is always
/// not_proven_impossible: geometry, attributes, displacement and work budgets can
/// still prevent reduction. No reducer policy or geometry is changed.
pub fn inspect_lod_feasibility(
    source: &PolyMesh,
    targets: &[usize],
    method: LodMethod,
) -> Result<LodFeasibility, ModelError> {
    check_targets(targets)?;
    check_mesh_bounds(source)?;
    validate(source)?;
    check_simplify_parameters(source, 1, 0.)?;
    let triangulated = triangulated_copy(source)?;
    validate(&triangulated)?;
    let mesh = if method == LodMethod::QuadAware {
        if source
            .faces
            .values()
            .any(|f| !f.hole_starts.is_empty() || !(3..=4).contains(&f.vertices.len()))
        {
            return Err(unsupported(
                "quad-aware LOD accepts unholed triangles and logical quads only",
            ));
        }
        source
    } else {
        &triangulated
    };
    let pins = quality::protected_vertices(mesh)?;
    let persistent = mesh
        .edges
        .values()
        .filter(|e| e.seam || e.crease > 0.)
        .flat_map(|e| e.vertices)
        .collect::<BTreeSet<_>>();
    let no_initially_eligible_edges = mesh
        .edges
        .values()
        .all(|e| e.vertices.iter().any(|v| pins.contains(v)));
    let (source_triangles, topology) = topology_assumptions(mesh)?;
    let mut floor_unavailable_reasons = vec![];
    if !topology.verified() {
        floor_unavailable_reasons.push(
            "represented surface is not verified closed, connected, oriented genus-zero manifold without isolated vertices".into(),
        );
    }
    if method == LodMethod::Midpoint {
        floor_unavailable_reasons.push(
            "legacy midpoint does not use the QEM topology/cluster preservation contract".into(),
        );
    }
    let necessary_triangle_floor = floor_unavailable_reasons
        .is_empty()
        .then(|| (2 * persistent.len()).saturating_sub(4));
    let targets = targets
        .iter()
        .map(|&requested_triangles| {
            let proof = if necessary_triangle_floor.is_some_and(|floor| requested_triangles < floor)
            {
                Some(LodImpossibilityProof::BelowPersistentProtectedVertexFloor)
            } else if no_initially_eligible_edges && requested_triangles < source_triangles {
                Some(LodImpossibilityProof::NoInitiallyEligibleEdges)
            } else {
                None
            };
            LodTargetFeasibility {
                requested_triangles,
                status: if proof.is_some() {
                    LodFeasibilityStatus::Impossible
                } else {
                    LodFeasibilityStatus::NotProvenImpossible
                },
                proof,
            }
        })
        .collect();
    Ok(LodFeasibility {
        method,
        source_triangles,
        protected_vertices: pins.len(),
        persistent_protected_vertices: persistent.len(),
        excluded_uncertain_protected_vertices: pins.difference(&persistent).count(),
        necessary_triangle_floor,
        no_initially_eligible_edges,
        topology,
        floor_unavailable_reasons,
        targets,
        displacement_packing: None,
    })
}

/// Optional source-displacement necessary bound for audited QEM/quad-aware
/// contractions. Omission is exactly the legacy inspector/report. The witness
/// is not optimal and a target above its floor is not proved reachable.
pub fn inspect_lod_feasibility_with_max_error(
    source: &PolyMesh,
    targets: &[usize],
    method: LodMethod,
    max_error: Option<f32>,
) -> Result<LodFeasibility, ModelError> {
    if max_error.is_some_and(|radius| !radius.is_finite() || radius < 0.) {
        return Err(invalid(
            "LOD displacement certificate requires finite nonnegative max_error",
        ));
    }
    let mut report = inspect_lod_feasibility(source, targets, method)?;
    if let Some(max_error) = max_error {
        let certificate = displacement::inspect(source, method, max_error, &report.topology);
        if let Some(floor) = certificate.necessary_triangle_floor {
            report.necessary_triangle_floor =
                Some(report.necessary_triangle_floor.unwrap_or(0).max(floor));
            for target in &mut report.targets {
                if target.proof.is_none() && target.requested_triangles < floor {
                    target.status = LodFeasibilityStatus::Impossible;
                    target.proof = Some(LodImpossibilityProof::BelowDisplacementPackingFloor);
                }
            }
        }
        report.displacement_packing = Some(certificate);
    }
    Ok(report)
}

fn threshold_status(value: f64, threshold: Option<f64>) -> SampledQualityStatus {
    match threshold {
        None => SampledQualityStatus::NotEvaluated,
        Some(limit) if value <= limit => SampledQualityStatus::Pass,
        Some(_) => SampledQualityStatus::Fail,
    }
}

/// Fully validate every candidate, then compare each independently with the
/// immutable original. Invalid geometry and exhausted sampling budgets reject;
/// target attainment remains separate from finite sampled quality acceptance.
pub fn assess_lods(
    source: &PolyMesh,
    lods: &[QualityLod],
    options: &LodAssessmentOptions,
) -> Result<Vec<LodAssessment>, ModelError> {
    check_targets(
        &lods
            .iter()
            .map(|l| l.lod.requested_triangles)
            .collect::<Vec<_>>(),
    )?;
    if options
        .maximum_sampled_distance
        .is_some_and(|v| !v.is_finite() || v < 0.)
        || options
            .maximum_sampled_normal_deviation_degrees
            .is_some_and(|v| !v.is_finite() || !(0. ..=180.).contains(&v))
    {
        return Err(invalid(
            "LOD assessment thresholds require finite nonnegative distance and normal deviation in 0..180 degrees",
        ));
    }
    if !(1..=crate::quality::MAX_SAMPLES).contains(&options.quality.max_samples_per_direction)
        || !(1..=crate::quality::MAX_TRIANGLE_TESTS).contains(&options.quality.max_triangle_tests)
        || !(1..=crate::quality::MAX_HOTSPOTS).contains(&options.quality.hotspot_limit)
    {
        return Err(invalid("mesh quality options exceed finite budgets"));
    }
    check_mesh_bounds(source)?;
    crate::spatial::with_intersection_audit_reuse(|| {
        validate(source)?;
        lods.iter()
            .map(|lod| {
                check_mesh_bounds(&lod.lod.mesh)?;
                validate(&lod.lod.mesh)?;
                let quality =
                    crate::quality::inspect(&lod.lod.mesh, Some(source), &options.quality)?;
                if lod.lod.actual_triangles != quality.represented_triangles
                    || lod.lod.target_reached
                        != (quality.represented_triangles <= lod.lod.requested_triangles)
                {
                    return Err(invalid(
                        "LOD assessment triangle/target metadata disagrees with mesh",
                    ));
                }
                let reference = quality.reference.as_ref().ok_or_else(|| {
                    invalid("LOD assessment requires a sampled immutable reference comparison")
                })?;
                let distance_status = threshold_status(
                    reference.maximum_sampled_distance,
                    options.maximum_sampled_distance,
                );
                let normal_deviation_status = threshold_status(
                    reference.maximum_sampled_normal_deviation_degrees,
                    options.maximum_sampled_normal_deviation_degrees,
                );
                let statuses = [distance_status, normal_deviation_status];
                let sampled_quality = if statuses.contains(&SampledQualityStatus::Fail) {
                    SampledQualityStatus::Fail
                } else if statuses.contains(&SampledQualityStatus::Pass) {
                    SampledQualityStatus::Pass
                } else {
                    SampledQualityStatus::NotEvaluated
                };
                Ok(LodAssessment {
                    method: lod.method,
                    requested_triangles: lod.lod.requested_triangles,
                    actual_triangles: quality.represented_triangles,
                    target_reached: quality.represented_triangles <= lod.lod.requested_triangles,
                    geometry_valid: true,
                    sampled_quality,
                    distance_status,
                    normal_deviation_status,
                    quality,
                })
            })
            .collect()
    })
}
