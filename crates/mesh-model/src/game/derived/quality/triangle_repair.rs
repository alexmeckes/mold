//! Count-preserving repair of exactly planar, affine-attributed triangle patches.
use super::*;
use num_rational::BigRational as R;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct TriangleQualityRepairOptions {
    pub limits: LodQualityLimits,
    /// Accepted flips, in 0..=256. Zero requests preflight only.
    pub max_flips: usize,
    /// Examined edges, including rejected topology, in 0..=4096.
    pub max_attempts: usize,
}
impl Default for TriangleQualityRepairOptions {
    fn default() -> Self {
        Self {
            limits: LodQualityLimits::default(),
            max_flips: 32,
            max_attempts: 256,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TriangleQualityRepairTermination {
    QualityReached,
    FlipBudget,
    AttemptBudget,
    QualityEvaluationBudget,
    Stalled,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct TriangleQualityRepairRejections {
    pub unsupported_topology: usize,
    pub non_planar: usize,
    pub non_affine_attributes: usize,
    pub operation_guard: usize,
    pub local_quality: usize,
    pub global_quality: usize,
    pub hard_surface: usize,
    pub protected_attributes: usize,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct TriangleQualityRepairResult {
    pub mesh: PolyMesh,
    pub success: bool,
    pub changed: bool,
    pub initial_quality: crate::quality::Report,
    pub final_quality: crate::quality::Report,
    pub protected_attributes: crate::attribute_preservation::Report,
    pub flips: usize,
    pub attempts: usize,
    /// Candidate quality reports only; preflight and final verification excluded.
    pub quality_evaluations: usize,
    pub termination: TriangleQualityRepairTermination,
    pub rejections: TriangleQualityRepairRejections,
}

pub fn repair_triangle_quality(
    source: &PolyMesh,
    options: &TriangleQualityRepairOptions,
) -> Result<TriangleQualityRepairResult, ModelError> {
    options.limits.validate()?;
    if options.max_flips > 256 || options.max_attempts > 4096 {
        return Err(invalid(
            "triangle repair requires max_flips <=256 and max_attempts <=4096",
        ));
    }
    check_simplify_parameters(source, usize::MAX, 0.)?;
    crate::spatial::ValidatedContactSurface::default().validate_candidate(source)?;
    let inspect =
        |mesh: &PolyMesh| crate::quality::inspect(mesh, Some(source), &options.limits.quality);
    let initial_quality = inspect(source)?;
    let mut hard = options.limits.clone();
    hard.minimum_triangle_shape = None;
    hard.minimum_triangle_angle_degrees = None;
    hard.maximum_triangle_edge_ratio = None;
    if hard.check(&initial_quality).is_err() {
        return Err(invalid(
            "triangle repair source exceeds hard surface limits",
        ));
    }
    let mut mesh = source.clone();
    let mut report = initial_quality.clone();
    let mut flips = 0;
    let mut attempts = 0;
    let mut quality_evaluations = 0;
    let mut rejections = TriangleQualityRepairRejections::default();
    let termination = 'passes: loop {
        if options.limits.check(&report).is_ok() {
            break TriangleQualityRepairTermination::QualityReached;
        }
        if flips >= options.max_flips {
            break TriangleQualityRepairTermination::FlipBudget;
        }
        if attempts >= options.max_attempts {
            break TriangleQualityRepairTermination::AttemptBudget;
        }
        if quality_evaluations >= options.limits.max_evaluations {
            break TriangleQualityRepairTermination::QualityEvaluationBudget;
        }
        // The source face/vertex caps also bound each complete deterministic scan.
        let mut owners: BTreeMap<[VertexId; 2], Vec<FaceId>> = BTreeMap::new();
        for (&id, f) in &mesh.faces {
            for (i, j) in f.boundary_corner_pairs()? {
                owners
                    .entry(key([f.vertices[i], f.vertices[j]]))
                    .or_default()
                    .push(id);
            }
        }
        for (&edge, e) in &mesh.edges {
            if attempts >= options.max_attempts {
                break 'passes TriangleQualityRepairTermination::AttemptBudget;
            }
            if quality_evaluations >= options.limits.max_evaluations {
                break 'passes TriangleQualityRepairTermination::QualityEvaluationBudget;
            }
            attempts += 1;
            let Some(ids) = owners.get(&key(e.vertices)) else {
                rejections.unsupported_topology += 1;
                continue;
            };
            if ids.len() != 2
                || ids.iter().any(|id| {
                    let f = &mesh.faces[id];
                    f.vertices.len() != 3 || !f.hole_starts.is_empty() || f.quad_diagonal.is_some()
                })
            {
                rejections.unsupported_topology += 1;
                continue;
            }
            let vertices = ids
                .iter()
                .flat_map(|id| mesh.faces[id].vertices.iter().copied())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>();
            if vertices.len() != 4 {
                rejections.unsupported_topology += 1;
                continue;
            }
            let Some(weights) = planar_weights(&mesh, &vertices) else {
                rejections.non_planar += 1;
                continue;
            };
            if !affine_attributes(&mesh, ids, &vertices, &weights) {
                rejections.non_affine_attributes += 1;
                continue;
            }
            let candidate = crate::plan(
                &mesh,
                &Operation::RotateTriangleEdge {
                    edge,
                    max_deviation: 0.,
                    max_normal_angle_degrees: 0.,
                },
            )
            .and_then(|p| crate::evaluate_reference(&p));
            let Ok(next) = candidate else {
                rejections.operation_guard += 1;
                continue;
            };
            if next.vertices != mesh.vertices
                || next.faces.len() != mesh.faces.len()
                || next.edges.len() != mesh.edges.len()
            {
                rejections.operation_guard += 1;
                continue;
            }
            if patch_angle(&next, ids) <= patch_angle(&mesh, ids) {
                rejections.local_quality += 1;
                continue;
            }
            quality_evaluations += 1;
            let next_report = inspect(&next)?;
            if !nondecreasing(&report, &next_report) {
                rejections.global_quality += 1;
                continue;
            }
            if hard.check(&next_report).is_err() {
                rejections.hard_surface += 1;
                continue;
            }
            let attrs = crate::attribute_preservation::inspect(source, &next, &Default::default())?;
            if !attrs.passed {
                rejections.protected_attributes += 1;
                continue;
            }
            mesh = next;
            report = next_report;
            flips += 1;
            continue 'passes;
        }
        break TriangleQualityRepairTermination::Stalled;
    };
    let final_quality = if mesh == *source {
        initial_quality.clone()
    } else {
        inspect(&mesh)?
    };
    let protected_attributes =
        crate::attribute_preservation::inspect(source, &mesh, &Default::default())?;
    Ok(TriangleQualityRepairResult {
        success: options.limits.check(&final_quality).is_ok() && protected_attributes.passed,
        changed: mesh != *source,
        mesh,
        initial_quality,
        final_quality,
        protected_attributes,
        flips,
        attempts,
        quality_evaluations,
        termination,
        rejections,
    })
}
fn nondecreasing(a: &crate::quality::Report, b: &crate::quality::Report) -> bool {
    b.triangle_shape
        .as_ref()
        .zip(a.triangle_shape.as_ref())
        .is_some_and(|(b, a)| b.min >= a.min)
        && b.triangle_minimum_angle_degrees
            .as_ref()
            .zip(a.triangle_minimum_angle_degrees.as_ref())
            .is_some_and(|(b, a)| b.min >= a.min)
        && b.triangle_edge_ratio
            .as_ref()
            .zip(a.triangle_edge_ratio.as_ref())
            .is_some_and(|(b, a)| b.max <= a.max)
}
fn patch_angle(m: &PolyMesh, ids: &[FaceId]) -> f64 {
    ids.iter()
        .flat_map(|id| {
            let f = &m.faces[id];
            (0..3).map(move |i| {
                let p = m.vertices[&f.vertices[i]];
                let a = sub(m.vertices[&f.vertices[(i + 1) % 3]], p);
                let b = sub(m.vertices[&f.vertices[(i + 2) % 3]], p);
                let n = cross(a, b);
                dot(n, n).sqrt().atan2(dot(a, b))
            })
        })
        .fold(f64::INFINITY, f64::min)
}
fn rational(v: f32) -> R {
    R::from_float(v).expect("validated finite samples")
}
// Return exact barycentric numerators and denominator for point 3 in 0,1,2.
fn planar_weights(m: &PolyMesh, v: &[VertexId]) -> Option<[R; 3]> {
    let p: Vec<[R; 3]> = v.iter().map(|id| m.vertices[id].map(rational)).collect();
    let a: [R; 3] = std::array::from_fn(|i| &p[1][i] - &p[0][i]);
    let b: [R; 3] = std::array::from_fn(|i| &p[2][i] - &p[0][i]);
    let c: [R; 3] = std::array::from_fn(|i| &p[3][i] - &p[0][i]);
    for (i, j) in [(0, 1), (0, 2), (1, 2)] {
        let det = &a[i] * &b[j] - &a[j] * &b[i];
        if det == R::from_integer(0.into()) {
            continue;
        }
        let u = &c[i] * &b[j] - &c[j] * &b[i];
        let w = &a[i] * &c[j] - &a[j] * &c[i];
        if (0..3).all(|k| &c[k] * &det == &a[k] * &u + &b[k] * &w) {
            return Some([u, w, det]);
        }
        return None;
    }
    None
}
fn affine_attributes(m: &PolyMesh, ids: &[FaceId], v: &[VertexId], w: &[R; 3]) -> bool {
    let mut samples: BTreeMap<VertexId, Vec<f64>> = BTreeMap::new();
    let mut presence = None;
    for id in ids {
        let f = &m.faces[id];
        let present = (
            m.game_attributes.uv1.contains_key(id),
            m.game_attributes.colors.contains_key(id),
        );
        if presence.replace(present).is_some_and(|old| old != present) {
            return false;
        }
        for (i, &vertex) in f.vertices.iter().enumerate() {
            let values = channels((
                f.corner_uvs[i],
                m.game_attributes.uv1.get(id).map(|x| x[i]),
                m.game_attributes.colors.get(id).map(|x| x[i]),
                f.material,
                f.shading,
            ));
            if samples.insert(vertex, values.clone()).is_some_and(|old| {
                old.iter()
                    .zip(&values)
                    .any(|(a, b)| a.to_bits() != b.to_bits())
            }) {
                return false;
            }
        }
    }
    (0..samples[&v[0]].len()).all(|i| {
        let q: Vec<R> = v
            .iter()
            .map(|id| R::from_float(samples[id][i]).unwrap())
            .collect();
        (&q[3] - &q[0]) * &w[2] == (&q[1] - &q[0]) * &w[0] + (&q[2] - &q[0]) * &w[1]
    })
}
