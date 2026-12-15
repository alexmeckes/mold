//! Binary64 constrained finite-subdivision reconstruction. All acceptance checks rerun on decoded coordinates.
pub mod diagnostics;
use super::*;
use crate::subdivision_constraint::{FairReport, JointFitParams, JointFitReport};
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    #[serde(default, skip_serializing_if = "FrameMode::is_default")]
    pub frame_mode: FrameMode,
    pub constraints: JointFitParams,
    pub bending_weight: f64,
}
pub type Report = FairReport;
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum FrameMode {
    #[default]
    RigidSourceSpan,
    Orientation,
}
impl FrameMode {
    pub fn is_default(&self) -> bool {
        *self == Self::RigidSourceSpan
    }
}
mod control;
pub use control::{
    BUILD_CANCELLED, BuildControl, BuildObservation, BuildPhase, WORK_BUDGET_EXHAUSTED,
};
mod orientation_fit;
use crate::subdivision_surface as surface;
use orientation_fit::FitSystem;
type Point = [f64; 3];
type Weights = BTreeMap<VertexId, f64>;
const MAX_BLOCK_CONTROLS: usize = 81;
// At most two directions per block: coupled then coordinate fallback. Each
// retains the original 24-attempt halving budget (at most 48 attempts total).
const STEP_ATTEMPTS_PER_DIRECTION: usize = 24;
fn add_weights(out: &mut Weights, input: &Weights, w: f64) {
    for (&v, &a) in input {
        *out.entry(v).or_default() += a * w;
    }
}
use super::fairing::sample_masks;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReconstructionCheck {
    #[serde(default, skip_serializing_if = "FrameMode::is_default")]
    pub frame_mode: FrameMode,
    pub source: PreciseMeshV1,
    pub pins: Vec<VertexId>,
    pub solver: surface::Params,
    pub bending_weight: f64,
    pub faces: Vec<FaceId>,
    pub constraints: Vec<crate::subdivision_constraint::Position>,
    pub authored: JointFitParams,
    pub max_error: f64,
    #[serde(deserialize_with = "deserialize_bending_rows")]
    pub bending_rows: Vec<BTreeMap<VertexId, f64>>,
    pub scale: f64,
    pub initial_bending: f64,
}
fn deserialize_bending_rows<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<BTreeMap<VertexId, f64>>, D::Error> {
    struct Row(BTreeMap<VertexId, f64>);
    impl<'de> Deserialize<'de> for Row {
        fn deserialize<E: serde::Deserializer<'de>>(deserializer: E) -> Result<Self, E::Error> {
            struct Visitor;
            impl<'de> serde::de::Visitor<'de> for Visitor {
                type Value = Row;
                fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                    formatter.write_str("a map of unique lossless vertex IDs to stencil weights")
                }
                fn visit_map<A: serde::de::MapAccess<'de>>(
                    self,
                    mut map: A,
                ) -> Result<Row, A::Error> {
                    let mut row = BTreeMap::new();
                    while let Some((key, weight)) = map.next_entry::<String, f64>()? {
                        let id = key.parse::<u64>().map_err(serde::de::Error::custom)?;
                        if id.to_string() != key {
                            return Err(serde::de::Error::custom("noncanonical stencil vertex ID"));
                        }
                        if row.insert(VertexId(id), weight).is_some() {
                            return Err(serde::de::Error::custom("duplicate stencil vertex ID"));
                        }
                    }
                    Ok(Row(row))
                }
            }
            deserializer.deserialize_map(Visitor)
        }
    }
    Ok(Vec::<Row>::deserialize(deserializer)?
        .into_iter()
        .map(|row| row.0)
        .collect())
}
fn value(row: &Weights, mesh: &PreciseMeshV1) -> Result<Point, ModelError> {
    let anchor = mesh
        .vertices
        .get(
            row.iter()
                .find(|(_, w)| **w != 0.)
                .map(|(v, _)| v)
                .ok_or_else(|| invalid("reconstruction stencil has no nonzero support"))?,
        )
        .ok_or_else(|| invalid("missing reconstruction stencil vertex"))?;
    let mut out = *anchor;
    for (&v, &w) in row {
        if w == 0. {
            continue;
        }
        let p = mesh
            .vertices
            .get(&v)
            .ok_or_else(|| invalid("missing reconstruction stencil vertex"))?;
        for k in 0..3 {
            out[k] += w * (p[k] - anchor[k]);
        }
    }
    Ok(out)
}
pub(super) fn evaluate_samples(
    mesh: &PreciseMeshV1,
    samples: &[surface::Sample],
) -> Result<Vec<Point>, ModelError> {
    source_budget(mesh)?;
    validate(mesh)?;
    if samples.is_empty() || samples.len() > 448 {
        return Err(invalid(
            "requires 1..448 internal precise subdivision samples",
        ));
    }
    samples
        .iter()
        .map(|s| {
            let mut row = Weights::new();
            for (mask, w) in sample_masks(mesh, s)? {
                add_weights(&mut row, &mask, w);
            }
            value(&row, mesh)
        })
        .collect()
}
fn unit(p: Point) -> Result<Point, ModelError> {
    let m = p.iter().map(|x| x.abs()).fold(0., f64::max);
    if !m.is_finite() || m == 0. || p.iter().any(|x| !x.is_finite()) {
        return Err(invalid(
            "reconstruction frame direction must be finite and nonzero",
        ));
    }
    let p = p.map(|x| x / m);
    Ok(p.map(|x| x / norm(p)))
}
fn corners(s: &surface::Sample) -> [surface::Sample; 3] {
    std::array::from_fn(|i| {
        let mut s = s.clone();
        s.barycentric = [0.; 3];
        s.barycentric[i] = 1.;
        s
    })
}
fn frame_target(
    source: &PreciseMeshV1,
    frame: &crate::subdivision_form::Frame,
) -> Result<(Point, Point, Point, [Point; 3]), ModelError> {
    let p = evaluate_samples(source, &corners(&frame.sample))?;
    let p = [p[0], p[1], p[2]];
    let (n, t) = crate::subdivision_form::tri_frame(p)?;
    let center = evaluate_samples(source, std::slice::from_ref(&frame.sample))?[0];
    let c = frame.center.unwrap_or(center);
    if c.iter().any(|x| !x.is_finite()) {
        return Err(invalid("reconstruction frame center must be finite"));
    }
    let desired_n = unit(frame.normal)?;
    let desired_t = if let Some(t) = frame.tangent {
        let t = unit(t)?;
        if dot(t, desired_n).abs() > 1e-10 {
            return Err(invalid(
                "reconstruction frame tangent must be orthogonal within 1e-10",
            ));
        }
        unit(sub(t, desired_n.map(|x| x * dot(t, desired_n))))?
    } else {
        let cosine = dot(n, desired_n).clamp(-1., 1.);
        if cosine <= -1. + 1e-10 {
            return Err(invalid(
                "opposite reconstruction normals require explicit tangent",
            ));
        }
        let axis = cross(n, desired_n);
        let a = cross(axis, t);
        let b = cross(axis, a);
        std::array::from_fn(|k| t[k] + a[k] + b[k] / (1. + cosine))
    };
    let old_b = cross(n, t);
    let new_b = cross(desired_n, desired_t);
    let target = p.map(|p| {
        let d = sub(p, center);
        std::array::from_fn(|k| {
            c[k] + desired_t[k] * dot(d, t) + new_b[k] * dot(d, old_b) + desired_n[k] * dot(d, n)
        })
    });
    Ok((desired_n, desired_t, c, target))
}
fn prepare_constraints(
    source: &PreciseMeshV1,
    faces: &[FaceId],
    joint: &JointFitParams,
    mode: FrameMode,
) -> Result<Vec<crate::subdivision_constraint::Position>, ModelError> {
    if !joint.views.is_empty()
        || joint.positions.len() > 256
        || joint.frames.len() > 64
        || (joint.positions.is_empty() && joint.frames.is_empty())
        || !joint.max_angle_radians.is_finite()
        || joint.max_angle_radians <= 0.
        || joint.max_angle_radians > std::f64::consts::PI
    {
        return Err(invalid(
            "reconstruction requires positions and/or frames with bounded counts and angle; views unsupported",
        ));
    }
    let mut out = joint.positions.clone();
    let mut shared = BTreeMap::<Vec<(VertexId, u64)>, Point>::new();
    for frame in &joint.frames {
        if !faces.contains(&frame.sample.face) {
            return Err(invalid("reconstruction frame must address selected face"));
        }
        // Validate the authored address before corner expansion replaces its
        // barycentric values, including when no center position is requested.
        sample_masks(source, &frame.sample)?;
        if mode == FrameMode::Orientation {
            let normal = unit(frame.normal)?;
            if let Some(tangent) = frame.tangent
                && dot(unit(tangent)?, normal).abs() > 1e-10
            {
                return Err(invalid(
                    "reconstruction frame tangent must be orthogonal within 1e-10",
                ));
            }
            for sample in corners(&frame.sample) {
                sample_masks(source, &sample)?;
            }
            if frame
                .center
                .is_some_and(|p| p.iter().any(|x| !x.is_finite()))
            {
                return Err(invalid("reconstruction frame center must be finite"));
            }
            if let Some(target) = frame.center {
                out.push(crate::subdivision_constraint::Position {
                    sample: frame.sample.clone(),
                    target,
                });
            }
            continue;
        }
        let (_, _, _, target) = frame_target(source, frame)?;
        let triangle = evaluate_samples(source, &corners(&frame.sample))?;
        let scale = norm(sub(triangle[1], triangle[0])).max(norm(sub(triangle[2], triangle[0])));
        for (sample, target) in corners(&frame.sample).into_iter().zip(target) {
            let mut row = Weights::new();
            for (mask, w) in sample_masks(source, &sample)? {
                add_weights(&mut row, &mask, w);
            }
            let identity = row
                .iter()
                .filter(|(_, w)| **w != 0.)
                .map(|(&v, &w)| (v, w.to_bits()))
                .collect::<Vec<_>>();
            if let Some(previous) = shared.get(&identity) {
                if norm(sub(*previous, target)) > scale * 1e-10 {
                    return Err(invalid(
                        "reconstruction frames disagree on a shared refined corner",
                    ));
                }
            } else {
                shared.insert(identity, target);
            }
            out.push(crate::subdivision_constraint::Position { sample, target });
        }
    }
    for c in &out {
        if !faces.contains(&c.sample.face) || c.target.iter().any(|x| !x.is_finite()) {
            return Err(invalid(
                "reconstruction target must be finite on selected face",
            ));
        }
        sample_masks(source, &c.sample)?;
    }
    Ok(out)
}
fn frame_errors(
    check: &ReconstructionCheck,
    mesh: &PreciseMeshV1,
) -> Result<(f64, f64, f64, f64), ModelError> {
    let (mut normal, mut tangent, mut center, mut corner) = (0f64, 0f64, 0f64, 0f64);
    for frame in &check.authored.frames {
        let (n, t, c, targets) = if check.frame_mode == FrameMode::RigidSourceSpan {
            frame_target(&check.source, frame)?
        } else {
            (
                unit(frame.normal)?,
                frame.tangent.map(unit).transpose()?.unwrap_or([0.; 3]),
                frame.center.unwrap_or([0.; 3]),
                [[0.; 3]; 3],
            )
        };
        let p = evaluate_samples(mesh, &corners(&frame.sample))?;
        let (an, at) = crate::subdivision_form::tri_frame([p[0], p[1], p[2]])?;
        normal = normal.max(crate::subdivision_form::angle(an, n));
        if frame.tangent.is_some() {
            tangent = tangent.max(crate::subdivision_form::angle(at, t));
        }
        if check.frame_mode == FrameMode::RigidSourceSpan || frame.center.is_some() {
            center = center.max(norm(sub(
                evaluate_samples(mesh, std::slice::from_ref(&frame.sample))?[0],
                c,
            )));
        }
        if check.frame_mode == FrameMode::RigidSourceSpan {
            for (a, b) in p.into_iter().zip(targets) {
                corner = corner.max(norm(sub(a, b)));
            }
        }
    }
    Ok((normal, tangent, center, corner))
}
fn bending(check: &ReconstructionCheck, mesh: &PreciseMeshV1) -> Result<f64, ModelError> {
    let mut sum = 0.;
    for row in &check.bending_rows {
        // Bending rows sum to zero; evaluate relative to an immutable local anchor.
        let anchor = mesh
            .vertices
            .get(
                row.keys()
                    .next()
                    .ok_or_else(|| invalid("empty bending row"))?,
            )
            .ok_or_else(|| invalid("missing bending vertex"))?;
        let mut p = [0.; 3];
        for (&v, &w) in row {
            let q = mesh
                .vertices
                .get(&v)
                .ok_or_else(|| invalid("missing bending vertex"))?;
            for k in 0..3 {
                p[k] += w * (q[k] - anchor[k]);
            }
        }
        sum += dot(p, p);
    }
    Ok(sum / check.bending_rows.len() as f64 / check.scale.powi(2))
}
fn patch_scale(source: &PreciseMeshV1, polygons: &[Vec<VertexId>]) -> f64 {
    source
        .edges
        .values()
        .filter(|e| {
            polygons
                .iter()
                .any(|q| (0..4).any(|i| key([q[i], q[(i + 1) % 4]]) == key(e.vertices)))
        })
        .map(|e| {
            norm(sub(
                source.vertices[&e.vertices[0]],
                source.vertices[&e.vertices[1]],
            ))
        })
        .fold(f64::INFINITY, f64::min)
}
struct CoordinateSystem<'a> {
    rest: &'a BTreeMap<VertexId, Point>,
    rows: &'a [Weights],
    targets: &'a [Point],
    bending_rows: &'a [Weights],
    reg: f64,
    bw: f64,
    radius: f64,
}
impl CoordinateSystem<'_> {
    fn residual(&self, points: &BTreeMap<VertexId, Point>, free: &[VertexId]) -> f64 {
        free.iter()
            .map(|&v| {
                let r = norm(sub(self.target(v, points), points[&v]));
                if r.is_finite() { r } else { f64::INFINITY }
            })
            .fold(0., f64::max)
    }
    fn objective(&self, p: &BTreeMap<VertexId, Point>, free: &[VertexId]) -> f64 {
        let eval = |row: &Weights| -> Point {
            std::array::from_fn(|k| row.iter().map(|(v, w)| w * p[v][k]).sum())
        };
        let errors = self
            .rows
            .iter()
            .zip(self.targets)
            .map(|(r, t)| {
                let d = sub(eval(r), *t);
                dot(d, d)
            })
            .sum::<f64>()
            / self.rows.len().max(1) as f64;
        let bend = self
            .bending_rows
            .iter()
            .map(|r| {
                let d = eval(r);
                dot(d, d)
            })
            .sum::<f64>()
            * self.bw;
        errors
            + bend
            + free
                .iter()
                .map(|v| {
                    let d = sub(p[v], self.rest[v]);
                    dot(d, d)
                })
                .sum::<f64>()
                * self.reg
    }
    /// Exact unconstrained minimizer of the shared quadratic with all controls
    /// outside this bounded block frozen at their current iterate.
    fn block_target(
        &self,
        block: &[VertexId],
        points: &BTreeMap<VertexId, Point>,
    ) -> Result<BTreeMap<VertexId, Point>, ModelError> {
        if block.is_empty()
            || block.len() > MAX_BLOCK_CONTROLS
            || !self.reg.is_finite()
            || self.reg <= 0.
        {
            return Err(invalid(
                "reconstruction block requires 1..81 controls and positive finite regularization",
            ));
        }
        let n = block.len();
        let lookup = block
            .iter()
            .enumerate()
            .map(|(i, &v)| (v, i))
            .collect::<BTreeMap<_, _>>();
        if lookup.len() != n {
            return Err(invalid("reconstruction block repeats a control"));
        }
        let mut h = vec![0.; n * n];
        let mut rhs = vec![[0.; 3]; n];
        for (i, &v) in block.iter().enumerate() {
            h[i * n + i] = self.reg;
            rhs[i] = self.rest[&v].map(|x| self.reg * x);
        }
        let mut accumulate = |row: &Weights, target: Point, weight: f64| {
            let mut outside = [0.; 3];
            let mut active = Vec::new();
            for (&v, &w) in row {
                if w == 0. {
                    continue;
                }
                if let Some(&i) = lookup.get(&v) {
                    active.push((i, w));
                } else {
                    for k in 0..3 {
                        outside[k] += w * points[&v][k];
                    }
                }
            }
            for &(i, wi) in &active {
                for k in 0..3 {
                    rhs[i][k] += weight * wi * (target[k] - outside[k]);
                }
                for &(j, wj) in &active {
                    if j <= i {
                        h[i * n + j] += weight * wi * wj;
                    }
                }
            }
        };
        for (row, &target) in self.rows.iter().zip(self.targets) {
            accumulate(row, target, 1. / self.rows.len().max(1) as f64);
        }
        for row in self.bending_rows {
            accumulate(row, [0.; 3], self.bw);
        }
        if h.iter().chain(rhs.iter().flatten()).any(|x| !x.is_finite()) {
            return Err(unsupported(
                "reconstruction block normal equations exceed finite binary64 range",
            ));
        }
        // In-place lower Cholesky. No diagonal damping, pivot floor, or relaxed
        // residual is introduced: the authored positive regularization is the
        // only diagonal term beyond the exact objective's stencil products.
        for i in 0..n {
            for j in 0..=i {
                let value = h[i * n + j] - (0..j).map(|k| h[i * n + k] * h[j * n + k]).sum::<f64>();
                if !value.is_finite() || (i == j && value <= 0.) {
                    return Err(unsupported(
                        "reconstruction block is not finite positive definite at binary64 precision",
                    ));
                }
                h[i * n + j] = if i == j {
                    value.sqrt()
                } else {
                    value / h[j * n + j]
                };
                if !h[i * n + j].is_finite() {
                    return Err(unsupported(
                        "reconstruction block Cholesky factor is nonfinite",
                    ));
                }
            }
        }
        for i in 0..n {
            rhs[i] = std::array::from_fn(|k| {
                (rhs[i][k] - (0..i).map(|j| h[i * n + j] * rhs[j][k]).sum::<f64>()) / h[i * n + i]
            });
        }
        for i in (0..n).rev() {
            rhs[i] = std::array::from_fn(|k| {
                (rhs[i][k] - (i + 1..n).map(|j| h[j * n + i] * rhs[j][k]).sum::<f64>())
                    / h[i * n + i]
            });
        }
        let mut proposed = points.clone();
        for (i, &v) in block.iter().enumerate() {
            if rhs[i].iter().any(|x| !x.is_finite()) {
                return Err(unsupported("reconstruction block solution is nonfinite"));
            }
            let delta = sub(rhs[i], self.rest[&v]);
            let length = norm(delta);
            if !length.is_finite() {
                return Err(unsupported(
                    "reconstruction block displacement is nonfinite",
                ));
            }
            let target = if length > self.radius {
                std::array::from_fn(|k| self.rest[&v][k] + delta[k] * self.radius / length)
            } else {
                rhs[i]
            };
            proposed.insert(v, target);
        }
        Ok(proposed)
    }
    fn target(&self, v: VertexId, p: &BTreeMap<VertexId, Point>) -> Point {
        let mut diagonal = self.reg;
        let mut rhs = self.rest[&v].map(|x| self.reg * x);
        for (row, t) in self.rows.iter().zip(self.targets) {
            let w = row.get(&v).copied().unwrap_or(0.);
            diagonal += w * w / self.rows.len().max(1) as f64;
            for k in 0..3 {
                let other = row
                    .iter()
                    .filter(|(u, _)| **u != v)
                    .map(|(u, a)| a * p[u][k])
                    .sum::<f64>();
                rhs[k] += w * (t[k] - other) / self.rows.len().max(1) as f64;
            }
        }
        for row in self.bending_rows {
            let w = row.get(&v).copied().unwrap_or(0.);
            diagonal += self.bw * w * w;
            for k in 0..3 {
                rhs[k] -= self.bw
                    * w
                    * row
                        .iter()
                        .filter(|(u, _)| **u != v)
                        .map(|(u, a)| a * p[u][k])
                        .sum::<f64>();
            }
        }
        let q = rhs.map(|x| x / diagonal);
        let delta = sub(q, self.rest[&v]);
        let length = norm(delta);
        let radius = self.radius;
        if length > radius {
            std::array::from_fn(|k| self.rest[&v][k] + delta[k] * radius / length)
        } else {
            q
        }
    }
}
fn world_positions(
    source: &PreciseMeshV1,
    points: &BTreeMap<VertexId, Point>,
    rest: &BTreeMap<VertexId, Point>,
    free: &[VertexId],
    origin: Point,
    scale: f64,
) -> BTreeMap<VertexId, Point> {
    free.iter()
        .map(|v| {
            (
                *v,
                if points[v].map(f64::to_bits) == rest[v].map(f64::to_bits) {
                    source.vertices[v]
                } else {
                    std::array::from_fn(|k| origin[k] + scale * points[v][k])
                },
            )
        })
        .collect()
}
fn combined_objective(
    error: f64,
    fidelity: f64,
    bending: f64,
    regularization: f64,
    bending_weight: f64,
) -> f64 {
    error + regularization * fidelity + bending_weight * bending
}
fn source_budget(source: &PreciseMeshV1) -> Result<(), ModelError> {
    let count = source.faces.values().fold(0usize, |sum, face| {
        sum.saturating_add(
            face.vertices
                .len()
                .saturating_add(face.hole_starts.len().saturating_mul(2))
                .saturating_sub(2),
        )
    });
    if source.faces.len() > 4096 || source.vertices.len() > 16384 || count > 16384 {
        return Err(unsupported(
            "precise reconstruction source exceeds 4096 faces, 16384 vertices or 16384 triangles",
        ));
    }
    Ok(())
}
fn orientation(
    source: &PreciseMeshV1,
    mesh: &PreciseMeshV1,
    faces: &[FaceId],
) -> Result<(), ModelError> {
    for f in faces {
        let face = &source.faces[f];
        let diagonal = face
            .quad_diagonal
            .ok_or_else(|| invalid("reconstruction quad lacks explicit diagonal"))?;
        for tri in quad::triangles(source, face, diagonal)? {
            let a = tri.map(|i| source.vertices[&face.vertices[i]]);
            let b = tri.map(|i| mesh.vertices[&face.vertices[i]]);
            if dot(
                cross(sub(a[1], a[0]), sub(a[2], a[0])),
                cross(sub(b[1], b[0]), sub(b[2], b[0])),
            ) <= 0.
            {
                return Err(unsupported(
                    "reconstruction reverses frozen source triangle orientation",
                ));
            }
        }
    }
    Ok(())
}
pub(super) fn field_bits_equal(a: &PreciseMeshV1, b: &PreciseMeshV1) -> bool {
    fn corners_equal<const N: usize>(a: &[[f32; N]], b: &[[f32; N]]) -> bool {
        a.len() == b.len()
            && a.iter()
                .zip(b)
                .all(|(a, b)| a.map(f32::to_bits) == b.map(f32::to_bits))
    }
    a.faces == b.faces
        && a.edges == b.edges
        && a.game_attributes == b.game_attributes
        && a.faces
            .iter()
            .all(|(f, q)| corners_equal(&q.corner_uvs, &b.faces[f].corner_uvs))
        && a.edges
            .iter()
            .all(|(e, q)| q.crease.to_bits() == b.edges[e].crease.to_bits())
        && a.game_attributes
            .colors
            .iter()
            .all(|(f, q)| corners_equal(q, &b.game_attributes.colors[f]))
        && a.game_attributes
            .uv1
            .iter()
            .all(|(f, q)| corners_equal(q, &b.game_attributes.uv1[f]))
}
pub(super) fn source_equal(a: &PreciseMeshV1, b: &PreciseMeshV1) -> bool {
    a == b
        && field_bits_equal(a, b)
        && a.vertices
            .iter()
            .all(|(v, p)| p.map(f64::to_bits) == b.vertices[v].map(f64::to_bits))
}
fn decoded_residual(check: &ReconstructionCheck, mesh: &PreciseMeshV1) -> Result<f64, ModelError> {
    source_budget(&check.source)?;
    if !(4..=256).contains(&check.faces.len())
        || check.pins.len() > 324
        || (check.constraints.len() > 448
            || (check.constraints.is_empty() && check.frame_mode == FrameMode::RigidSourceSpan))
        || check.bending_rows.len() > 1024
    {
        return Err(invalid(
            "persisted reconstruction exceeds bounded domain cardinalities",
        ));
    }
    if check.constraints
        != prepare_constraints(
            &check.source,
            &check.faces,
            &check.authored,
            check.frame_mode,
        )?
        || check.authored.solver != check.solver
    {
        return Err(invalid(
            "persisted reconstruction constraints differ from authored frozen targets",
        ));
    }
    let (normal, tangent, center, corner) = frame_errors(check, mesh)?;
    if normal > check.authored.max_angle_radians
        || tangent > check.authored.max_angle_radians
        || center > check.max_error
        || corner > check.max_error
    {
        return Err(unsupported(
            "decoded reconstruction frame error exceeds authored bounds",
        ));
    }
    validate(&check.source)?;
    validate(mesh)?;
    if !field_bits_equal(mesh, &check.source)
        || mesh.game_attributes != check.source.game_attributes
        || mesh.next_id != check.source.next_id
        || mesh.faces != check.source.faces
        || mesh.edges != check.source.edges
        || mesh.vertices.keys().ne(check.source.vertices.keys())
        || !(4..=256).contains(&check.faces.len())
        || check.faces.iter().collect::<BTreeSet<_>>().len() != check.faces.len()
        || (check.constraints.len() > 448
            || (check.constraints.is_empty() && check.frame_mode == FrameMode::RigidSourceSpan))
        || check.faces.iter().any(|f| !mesh.faces.contains_key(f))
        || check.bending_rows.len() > 1024
        || check.bending_rows.iter().any(|r| {
            r.is_empty()
                || r.len() > 81
                || r.iter()
                    .any(|(v, w)| !mesh.vertices.contains_key(v) || !w.is_finite())
        })
    {
        return Err(invalid("invalid persisted reconstruction domain"));
    }
    let polygons = check
        .faces
        .iter()
        .map(|f| mesh.faces[f].vertices.clone())
        .collect::<Vec<_>>();
    if check.faces.iter().any(|f| {
        let q = &mesh.faces[f];
        q.vertices.len() != 4 || !q.hole_starts.is_empty() || q.quad_diagonal.is_none()
    }) {
        return Err(invalid("invalid persisted reconstruction quads"));
    }
    let (boundary, _) = quad_junction::disk(&polygons, None)?;
    let ids = polygons
        .iter()
        .flatten()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    if ids.len() > 324 || check.pins.iter().any(|v| !ids.contains(v)) {
        return Err(invalid("invalid persisted reconstruction pins"));
    }
    let interior = ids
        .iter()
        .copied()
        .filter(|v| !boundary.contains(v))
        .collect::<BTreeSet<_>>();
    if check
        .source
        .edges
        .values()
        .any(|e| e.crease != 0. && e.vertices.iter().any(|v| interior.contains(v)))
    {
        return Err(unsupported(
            "reconstruction bending requires zero crease weights in selected interior fans",
        ));
    }
    let lookup = ids
        .iter()
        .enumerate()
        .map(|(i, &v)| (v, i))
        .collect::<BTreeMap<_, _>>();
    let expected = surface::finite_bending_rows(&polygons, &lookup, &interior)?
        .into_iter()
        .map(|r| r.into_iter().map(|(i, w)| (ids[i], w)).collect())
        .collect::<Vec<Weights>>();
    if check.scale != patch_scale(&check.source, &polygons) {
        return Err(invalid(
            "persisted reconstruction scale or interior domain differs from source",
        ));
    }
    if expected != check.bending_rows {
        return Err(invalid(
            "persisted reconstruction rows do not match frozen topology",
        ));
    }
    orientation(&check.source, mesh, &check.faces)?;
    if !check.max_error.is_finite()
        || check.max_error <= 0.
        || !check.scale.is_finite()
        || check.scale <= 0.
        || check.bending_rows.is_empty()
        || !check.initial_bending.is_finite()
    {
        return Err(invalid("invalid persisted reconstruction check"));
    }
    for c in &check.constraints {
        if !check.faces.contains(&c.sample.face) || c.target.iter().any(|x| !x.is_finite()) {
            return Err(invalid("invalid persisted reconstruction target"));
        }
        let actual = evaluate_samples(mesh, std::slice::from_ref(&c.sample))?[0];
        if norm(sub(actual, c.target)) > check.max_error {
            return Err(unsupported(
                "precise reconstruction authored target error exceeds max_error",
            ));
        }
    }
    let free = interior
        .iter()
        .copied()
        .filter(|v| {
            !check.pins.contains(v)
                && !check
                    .source
                    .faces
                    .iter()
                    .any(|(f, q)| !check.faces.contains(f) && q.vertices.contains(v))
        })
        .collect::<Vec<_>>();
    if free.is_empty()
        || !check.solver.regularization.is_finite()
        || check.solver.regularization <= 0.
        || check.solver.regularization > 1.
        || !(1..=256).contains(&check.solver.iterations)
        || !check.solver.tolerance.is_finite()
        || check.solver.tolerance <= 0.
        || check.solver.tolerance > 1.
        || !check.solver.max_displacement.is_finite()
        || check.solver.max_displacement <= 0.
        || check.solver.max_displacement > 1e6
        || f64::from(check.solver.max_displacement) > 10. * check.scale
        || !check.solver.max_error.is_finite()
        || check.solver.max_error <= 0.
        || check.max_error != f64::from(check.solver.max_error)
        || !check.bending_weight.is_finite()
        || check.bending_weight < 0.
        || check.bending_weight > 1e6
    {
        return Err(invalid("invalid persisted reconstruction solver"));
    }
    if free.iter().any(|v| {
        norm(sub(mesh.vertices[v], check.source.vertices[v]))
            > f64::from(check.solver.max_displacement)
    }) {
        return Err(unsupported(
            "decoded precise reconstruction exceeds authored max_displacement",
        ));
    }
    if check.pins.iter().collect::<BTreeSet<_>>().len() != check.pins.len()
        || mesh.vertices.iter().any(|(v, p)| {
            !free.contains(v) && p.map(f64::to_bits) != check.source.vertices[v].map(f64::to_bits)
        })
        || check.initial_bending != bending(check, &check.source)?
    {
        return Err(invalid(
            "persisted reconstruction fixed domain or initial bending differs from source",
        ));
    }
    let origin = check.source.vertices[&ids[0]];
    let rest = check
        .source
        .vertices
        .iter()
        .map(|(&v, &p)| (v, sub(p, origin).map(|x| x / check.scale)))
        .collect::<BTreeMap<_, _>>();
    let points = mesh
        .vertices
        .iter()
        .map(|(&v, &p)| (v, sub(p, origin).map(|x| x / check.scale)))
        .collect::<BTreeMap<_, _>>();
    let reg = f64::from(check.solver.regularization) / free.len() as f64;
    let bw = check.bending_weight / check.bending_rows.len() as f64;
    let rows = check
        .constraints
        .iter()
        .map(|c| {
            let mut row = Weights::new();
            for (mask, w) in sample_masks(mesh, &c.sample)? {
                add_weights(&mut row, &mask, w);
            }
            Ok(row)
        })
        .collect::<Result<Vec<_>, ModelError>>()?;
    let targets = check
        .constraints
        .iter()
        .map(|c| sub(c.target, origin).map(|x| x / check.scale))
        .collect::<Vec<_>>();
    let radius = f64::from(check.solver.max_displacement) / check.scale;
    let system = CoordinateSystem {
        rest: &rest,
        rows: &rows,
        targets: &targets,
        bending_rows: &check.bending_rows,
        reg,
        bw,
        radius,
    };
    let system = FitSystem::new(system, check, origin)?;
    let residual = system.residual(&points, &free);
    if !residual.is_finite() || residual > f64::from(check.solver.tolerance) {
        return Err(unsupported(
            "decoded precise reconstruction projected residual exceeds tolerance",
        ));
    }
    let error = |m: &PreciseMeshV1| -> Result<f64, ModelError> {
        if check.constraints.is_empty() {
            return Ok(0.);
        }
        Ok(evaluate_samples(
            m,
            &check
                .constraints
                .iter()
                .map(|c| c.sample.clone())
                .collect::<Vec<_>>(),
        )?
        .iter()
        .zip(&check.constraints)
        .map(|(p, c)| dot(sub(*p, c.target), sub(*p, c.target)))
        .sum::<f64>()
            / rows.len() as f64
            / check.scale.powi(2))
    };
    let fidelity = free
        .iter()
        .map(|v| dot(sub(points[v], rest[v]), sub(points[v], rest[v])))
        .sum::<f64>()
        / free.len() as f64;
    let objective = combined_objective(
        error(mesh)?,
        fidelity,
        bending(check, mesh)?,
        f64::from(check.solver.regularization),
        check.bending_weight,
    );
    let initial_objective = combined_objective(
        error(&check.source)?,
        0.,
        bending(check, &check.source)?,
        f64::from(check.solver.regularization),
        check.bending_weight,
    );
    let (objective, initial_objective) = if check.frame_mode == FrameMode::Orientation {
        (
            system.objective(&points, &free),
            system.objective(&rest, &free),
        )
    } else {
        (objective, initial_objective)
    };
    if !objective.is_finite() || !initial_objective.is_finite() || objective > initial_objective {
        return Err(unsupported(
            "decoded precise reconstruction objective did not improve",
        ));
    }
    let final_bending = bending(check, mesh)?;
    if !final_bending.is_finite() {
        return Err(unsupported(
            "precise reconstruction has nonfinite finite bending",
        ));
    }
    Ok(residual)
}
pub(super) fn validate_check(
    check: &ReconstructionCheck,
    mesh: &PreciseMeshV1,
) -> Result<(), ModelError> {
    decoded_residual(check, mesh).map(|_| ())
}
pub fn build_with_report(
    source: &PreciseMeshV1,
    faces: &[FaceId],
    pins: &[VertexId],
    params: &Params,
) -> Result<(PreciseOperationPlanV1, FairReport), ModelError> {
    controlled_build(source, faces, pins, params, &BuildControl::default())
}
pub fn controlled_build(
    source: &PreciseMeshV1,
    faces: &[FaceId],
    pins: &[VertexId],
    params: &Params,
    control: &BuildControl,
) -> Result<(PreciseOperationPlanV1, FairReport), ModelError> {
    let mut tracker = control::Tracker::new(control);
    tracker.observe(BuildPhase::BeforeInitialization, 0, 0, 0, None, None, None)?;
    source_budget(source)?;
    validate(source)?;
    let joint = &params.constraints;
    let solver = &joint.solver;
    if !joint.views.is_empty() {
        return Err(unsupported(
            "precise reconstruction does not support view constraints",
        ));
    }
    if !(4..=256).contains(&faces.len())
        || faces.iter().copied().collect::<BTreeSet<_>>().len() != faces.len()
        || joint.positions.len() > 256
        || joint.frames.len() > 64
        || (joint.positions.is_empty() && joint.frames.is_empty())
        || !(1..=256).contains(&solver.iterations)
        || !solver.regularization.is_finite()
        || solver.regularization <= 0.
        || solver.regularization > 1.
        || !solver.tolerance.is_finite()
        || solver.tolerance <= 0.
        || solver.tolerance > 1.
        || !solver.max_displacement.is_finite()
        || solver.max_displacement <= 0.
        || solver.max_displacement > 1e6
        || !solver.max_error.is_finite()
        || solver.max_error <= 0.
        || !params.bending_weight.is_finite()
        || params.bending_weight < 0.
        || params.bending_weight > 1e6
        || !joint.max_angle_radians.is_finite()
        || joint.max_angle_radians <= 0.
        || joint.max_angle_radians > std::f64::consts::PI
    {
        return Err(invalid("invalid bounded precise reconstruction parameters"));
    }
    let polygons = faces
        .iter()
        .map(|f| {
            let q = source
                .faces
                .get(f)
                .ok_or_else(|| invalid("missing reconstruction face"))?;
            if q.vertices.len() != 4 || !q.hole_starts.is_empty() || q.quad_diagonal.is_none() {
                return Err(unsupported(
                    "precise reconstruction requires explicit-diagonal quads",
                ));
            }
            Ok(q.vertices.clone())
        })
        .collect::<Result<Vec<_>, ModelError>>()?;
    let (boundary, _) = quad_junction::disk(&polygons, None)?;
    let ids = polygons
        .iter()
        .flatten()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    if ids.len() > 324 {
        return Err(unsupported(
            "precise reconstruction supports at most 324 patch vertices",
        ));
    }
    let interior = ids
        .iter()
        .copied()
        .filter(|v| !boundary.contains(v))
        .collect::<BTreeSet<_>>();
    let pinned = pins.iter().copied().collect::<BTreeSet<_>>();
    if pinned.len() != pins.len() || pinned.iter().any(|v| !ids.contains(v)) {
        return Err(invalid(
            "reconstruction pins must be distinct patch vertices",
        ));
    }
    let free = interior
        .difference(&pinned)
        .copied()
        .filter(|v| {
            !source
                .faces
                .iter()
                .any(|(f, q)| !faces.contains(f) && q.vertices.contains(v))
        })
        .collect::<Vec<_>>();
    if free.is_empty() {
        return Err(unsupported(
            "precise reconstruction needs an unpinned interior vertex",
        ));
    }
    if source
        .edges
        .values()
        .any(|e| e.crease != 0. && e.vertices.iter().any(|v| interior.contains(v)))
    {
        return Err(unsupported(
            "reconstruction bending requires zero crease weights in selected interior fans",
        ));
    }
    let lookup = ids
        .iter()
        .enumerate()
        .map(|(i, &v)| (v, i))
        .collect::<BTreeMap<_, _>>();
    let scale = patch_scale(source, &polygons);
    let radius = f64::from(solver.max_displacement);
    if !scale.is_finite() || scale <= 0. || radius > 10. * scale {
        return Err(unsupported(
            "precise reconstruction max_displacement exceeds ten minimum patch edges",
        ));
    }
    let prepared = prepare_constraints(source, faces, joint, params.frame_mode)?;
    let mut rows = Vec::new();
    for c in &prepared {
        if !faces.contains(&c.sample.face) || c.target.iter().any(|x| !x.is_finite()) {
            return Err(invalid(
                "reconstruction targets must be finite on selected faces",
            ));
        }
        let mut row = Weights::new();
        for (mask, w) in sample_masks(source, &c.sample)? {
            add_weights(&mut row, &mask, w);
        }
        rows.push(row);
    }
    if params.frame_mode == FrameMode::RigidSourceSpan
        && !rows
            .iter()
            .any(|r| free.iter().any(|v| r.get(v).is_some_and(|w| *w != 0.)))
    {
        return Err(unsupported(
            "precise reconstruction samples have no free influence",
        ));
    }
    let bending_rows = surface::finite_bending_rows(&polygons, &lookup, &interior)?
        .into_iter()
        .map(|r| r.into_iter().map(|(i, w)| (ids[i], w)).collect())
        .collect::<Vec<Weights>>();
    let mut check = ReconstructionCheck {
        frame_mode: params.frame_mode,
        source: source.clone(),
        pins: pins.to_vec(),
        solver: solver.clone(),
        bending_weight: params.bending_weight,
        faces: faces.to_vec(),
        constraints: prepared.clone(),
        authored: joint.clone(),
        max_error: f64::from(solver.max_error),
        bending_rows,
        scale,
        initial_bending: 0.,
    };
    check.initial_bending = bending(&check, source)?;
    // Work in a local binary64 chart to avoid cancellation at authored world placement.
    let origin = source.vertices[&ids[0]];
    let rest = source
        .vertices
        .iter()
        .map(|(&v, &p)| (v, sub(p, origin).map(|x| x / scale)))
        .collect::<BTreeMap<_, _>>();
    let targets = prepared
        .iter()
        .map(|c| sub(c.target, origin).map(|x| x / scale))
        .collect::<Vec<_>>();
    let mut points = rest.clone();
    let reg = f64::from(solver.regularization) / free.len() as f64;
    let bw = params.bending_weight / check.bending_rows.len() as f64;
    // A mathematical ball projection can round outside the authored physical ball
    // when reconstructing world coordinates and the compensated residual pair.
    // Reserve 16 binary64 roundoff units at source/world scale, plus 16 units of
    // the two-f32 (~48 significant bit) local residual reconstruction. This is an
    // internal feasible iterate only: decoded stationarity still uses the original
    // authored radius, and every physical guard remains unchanged.
    let world_scale = source
        .vertices
        .values()
        .map(|p| norm(*p))
        .fold(norm(origin), f64::max);
    let reserve = 16. * f64::EPSILON * (world_scale + radius + scale) + radius * 2f64.powi(-44);
    if !reserve.is_finite()
        || reserve >= radius
        || reserve / scale > f64::from(solver.tolerance) * 0.25
    {
        return Err(unsupported(
            "precise reconstruction arithmetic feasibility reserve exceeds convergence budget",
        ));
    }
    let system = CoordinateSystem {
        rest: &rest,
        rows: &rows,
        targets: &targets,
        bending_rows: &check.bending_rows,
        reg,
        bw,
        radius: (radius - reserve) / scale,
    };
    let system = FitSystem::new(system, &check, origin)?;
    let mut iterations = 0;
    let mut residual = system.residual(&points, &free);
    tracker.observe(
        BuildPhase::AfterInitialization,
        0,
        0,
        0,
        Some(residual),
        Some(system.objective(&points, &free)),
        None,
    )?;
    for i in 1..=solver.iterations {
        tracker.observe(
            BuildPhase::Iteration,
            i,
            0,
            0,
            Some(residual),
            Some(system.objective(&points, &free)),
            None,
        )?;
        if residual <= f64::from(solver.tolerance) * 0.5 {
            break;
        }
        // Each block holds at most 81 editable controls. Its interface is never
        // pinned: subsequent blocks see and update the same coupled global state.
        for (block_index, block) in free.chunks(MAX_BLOCK_CONTROLS).enumerate() {
            let before = points.clone();
            let block_residual = system.residual(&before, &free);
            let before_objective = system.objective(&before, &free);
            tracker.observe(
                BuildPhase::Block,
                i,
                block_index,
                0,
                Some(block_residual),
                Some(before_objective),
                None,
            )?;
            let block_converged =
                system.residual(&before, block) <= f64::from(solver.tolerance) * 0.5;
            let mut try_step = |proposed: &BTreeMap<VertexId, Point>| -> Result<Option<BTreeMap<VertexId,Point>>,ModelError> {
                let mut step = 1.;
                for attempt in 0..STEP_ATTEMPTS_PER_DIRECTION {
                    tracker.observe(BuildPhase::LineSearch,i,block_index,attempt,Some(block_residual),None,None)?;
                    let mut trial = before.clone();
                    for &v in block {
                        trial.insert(
                            v,
                            std::array::from_fn(|k| {
                                before[&v][k] + step * (proposed[&v][k] - before[&v][k])
                            }),
                        );
                    }
                    let objective = system.objective(&trial, &free);
                    // A clipped block minimizer can become a no-op without
                    // satisfying the original projected stationarity test. Such
                    // a direction must yield to the safe coordinate fallback.
                    let mut rejection = "objective did not decrease".to_string();
                    if objective <= before_objective
                        && (objective < before_objective || block_converged)
                    {
                        let positions =
                            world_positions(source, &trial, &rest, &free, origin, scale);
                        match super::deformation::build_plan(source, faces, pins, &positions, radius, radius, scale) {
                            Ok(plan) => match orientation(source, &plan.topology, faces) {
                                Ok(()) => return Ok(Some(trial)),
                                Err(error) => rejection = error.to_string(),
                            },
                            Err(error) => rejection = error.to_string(),
                        }
                    }
                    tracker.observe(BuildPhase::LineSearch,i,block_index,attempt,Some(block_residual),Some(objective),Some(rejection))?;
                    step *= 0.5;
                }
                Ok(None)
            };
            let proposed = system.block_target(block, &before)?;
            let mut accepted = try_step(&proposed)?;
            if accepted.is_none() {
                let mut coordinate = before.clone();
                for &v in block {
                    coordinate.insert(v, system.target(v, &coordinate));
                }
                accepted = try_step(&coordinate)?;
            }
            points = accepted.ok_or_else(|| {
                unsupported(
                    "precise reconstruction feasible line search stalled before convergence",
                )
            })?;
        }
        residual = system.residual(&points, &free);
        iterations = i;
        if residual <= f64::from(solver.tolerance) * 0.5 {
            break;
        }
    }
    if residual > f64::from(solver.tolerance) * 0.5 {
        return Err(unsupported("precise reconstruction did not converge"));
    }
    tracker.observe(
        BuildPhase::FinalValidation,
        iterations,
        0,
        0,
        Some(residual),
        Some(system.objective(&points, &free)),
        None,
    )?;
    let positions = world_positions(source, &points, &rest, &free, origin, scale);
    if positions
        .iter()
        .any(|(v, p)| norm(sub(*p, source.vertices[v])) > radius)
    {
        return Err(unsupported(
            "precise reconstruction canonical iterate exceeds authored max_displacement",
        ));
    }
    let mut plan =
        super::deformation::build_plan(source, faces, pins, &positions, radius, radius, scale)?;
    plan.output_roles.insert("patch".into(), faces.to_vec());
    plan.vertex_roles
        .insert("interior".into(), interior.iter().copied().collect());
    plan.geometry_checks
        .push(PreciseGeometryCheckV1::SurfaceFit {
            check: Box::new(check.clone()),
        });
    let out = execute_reference(&plan)?;
    let decoded_projected_residual = decoded_residual(&check, &out)?;
    if free
        .iter()
        .any(|v| norm(sub(out.vertices[v], source.vertices[v])) > radius)
    {
        return Err(unsupported(
            "precise reconstruction decoded iterate exceeds authored max_displacement",
        ));
    }
    let errors = if prepared.is_empty() {
        vec![]
    } else {
        evaluate_samples(
            &out,
            &prepared
                .iter()
                .map(|c| c.sample.clone())
                .collect::<Vec<_>>(),
        )?
        .iter()
        .zip(&prepared)
        .map(|(p, c)| norm(sub(*p, c.target)))
        .collect::<Vec<_>>()
    };
    let rms = (errors.iter().map(|x| x * x).sum::<f64>() / errors.len().max(1) as f64).sqrt();
    let max = errors.iter().copied().fold(0., f64::max);
    let initial_errors = if prepared.is_empty() {
        0.
    } else {
        evaluate_samples(
            source,
            &prepared
                .iter()
                .map(|c| c.sample.clone())
                .collect::<Vec<_>>(),
        )?
        .iter()
        .zip(&prepared)
        .map(|(p, c)| dot(sub(*p, c.target), sub(*p, c.target)))
        .sum::<f64>()
            / errors.len().max(1) as f64
            / scale.powi(2)
    };
    let displacement = free
        .iter()
        .map(|v| norm(sub(out.vertices[v], source.vertices[v])))
        .fold(0., f64::max);
    let fidelity = free
        .iter()
        .map(|v| {
            dot(
                sub(out.vertices[v], source.vertices[v]),
                sub(out.vertices[v], source.vertices[v]),
            )
        })
        .sum::<f64>()
        / free.len() as f64
        / scale.powi(2);
    let final_bending = bending(&check, &out)?;
    let objective = combined_objective(
        rms.powi(2) / scale.powi(2),
        fidelity,
        final_bending,
        f64::from(solver.regularization),
        params.bending_weight,
    );
    let initial_objective = combined_objective(
        initial_errors,
        0.,
        check.initial_bending,
        f64::from(solver.regularization),
        params.bending_weight,
    );
    let (objective, initial_objective) = if params.frame_mode == FrameMode::Orientation {
        let decoded_points = out
            .vertices
            .iter()
            .map(|(&v, &p)| (v, sub(p, origin).map(|x| x / scale)))
            .collect();
        (
            system.objective(&decoded_points, &free),
            system.objective(&rest, &free),
        )
    } else {
        (objective, initial_objective)
    };
    if !objective.is_finite() || objective > initial_objective {
        return Err(unsupported(
            "precise reconstruction represented objective did not improve",
        ));
    }
    let quantization = positions
        .iter()
        .map(|(v, p)| norm(sub(out.vertices[v], *p)))
        .fold(0., f64::max);
    let (normal_angle, tangent_angle, center_error, corner_error) = frame_errors(&check, &out)?;
    let position_max = check
        .authored
        .positions
        .iter()
        .map(|c| {
            evaluate_samples(&out, std::slice::from_ref(&c.sample))
                .map(|p| norm(sub(p[0], c.target)))
        })
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .fold(0., f64::max);
    tracker.observe(
        BuildPhase::Complete,
        iterations,
        0,
        0,
        Some(decoded_projected_residual),
        Some(objective),
        None,
    )?;
    Ok((
        plan,
        FairReport {
            fit: JointFitReport {
                solver: surface::Report {
                    subdivision_levels: 1,
                    handles: rows.len(),
                    normalization_edge_length: scale,
                    initial_objective,
                    objective,
                    max_displacement: displacement,
                    // The shared report field measures precise residual reconstruction here.
                    max_quantization_error: quantization,
                    normalized_quantization_error: quantization / scale,
                    iterations,
                    projected_residual: decoded_projected_residual,
                    converged: true,
                    target_rms_error: rms,
                    target_max_error: max,
                },
                position_max_error: position_max,
                normal_max_angle_radians: normal_angle,
                tangent_max_angle_radians: tangent_angle,
                center_max_error: center_error,
                corner_target_max_error: corner_error,
                views: vec![],
            },
            initial_bending: check.initial_bending,
            bending: final_bending,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(levels: usize) -> PreciseMeshV1 {
        let mesh = crate::evaluate_reference(
            &crate::plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Plane { size: [4.; 2] }),
            )
            .unwrap(),
        )
        .unwrap();
        let mut mesh = PreciseMeshV1::from(&mesh);
        for _ in 0..levels {
            let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
            mesh = execute_reference(&super::super::subdivision::build(&mesh, &faces).unwrap())
                .unwrap();
        }
        mesh
    }
    // Independent authored control grids isolate the fit from subdivision
    // construction and its rounded physical boundary.
    pub(super) fn regular_grid(width: usize, height: usize, spacing: f64) -> PreciseMeshV1 {
        let mut mesh = PreciseMeshV1::default();
        for y in 0..=height {
            for x in 0..=width {
                let id = VertexId(mesh.next_id);
                mesh.next_id += 1;
                mesh.vertices.insert(
                    id,
                    [
                        (x as f64 - width as f64 * 0.5) * spacing,
                        (y as f64 - height as f64 * 0.5) * spacing,
                        0.,
                    ],
                );
            }
        }
        let vertex = |x: usize, y: usize| VertexId((y * (width + 1) + x + 1) as u64);
        let mut edges = BTreeSet::new();
        for y in 0..height {
            for x in 0..width {
                let vertices = vec![
                    vertex(x, y),
                    vertex(x + 1, y),
                    vertex(x + 1, y + 1),
                    vertex(x, y + 1),
                ];
                for i in 0..4 {
                    edges.insert(key([vertices[i], vertices[(i + 1) % 4]]));
                }
                let id = FaceId(mesh.next_id);
                mesh.next_id += 1;
                mesh.faces.insert(
                    id,
                    PolyFace {
                        vertices,
                        quad_diagonal: Some(QuadDiagonal::ZeroTwo),
                        shading: FaceShading::Flat,
                        corner_uvs: vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
                        material: 0,
                        hole_starts: vec![],
                        hole_names: vec![],
                    },
                );
            }
        }
        for vertices in edges {
            let id = EdgeId(mesh.next_id);
            mesh.next_id += 1;
            mesh.edges.insert(
                id,
                PolyEdge {
                    vertices,
                    seam: false,
                    crease: 0.,
                },
            );
        }
        mesh
    }
    pub(super) fn params(mesh: &PreciseMeshV1) -> Params {
        let sample = surface::Sample {
            face: *mesh.faces.keys().next().unwrap(),
            corner: 0,
            triangle: 0,
            barycentric: [0.2, 0.3, 0.5],
        };
        let target = evaluate_samples(mesh, std::slice::from_ref(&sample)).unwrap()[0];
        Params {
            frame_mode: FrameMode::default(),
            constraints: JointFitParams {
                positions: vec![crate::subdivision_constraint::Position { sample, target }],
                frames: vec![],
                views: vec![],
                max_angle_radians: 0.01,
                solver: surface::Params {
                    regularization: 0.01,
                    iterations: 256,
                    tolerance: 1e-4,
                    max_displacement: 0.1,
                    max_error: 0.01,
                },
            },
            bending_weight: 0.,
        }
    }
    #[test]
    fn orientation_fits_independently_authored_curved_frame_and_retains_source() {
        let mut mesh = regular_grid(8, 8, 1.);
        for p in mesh.vertices.values_mut() {
            p[2] = 0.01 * (p[0] * p[0] + p[1] * p[1]);
        }
        let original = mesh.clone();
        let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
        let sample = surface::Sample {
            face: faces[3 * 8 + 3],
            corner: 0,
            triangle: 0,
            barycentric: [0., 0., 1.],
        };
        let mut p = params(&mesh);
        p.frame_mode = FrameMode::Orientation;
        p.constraints.positions.clear();
        // For an interior quadratic grid CC1 samples equal k*(x²+y²+1/2).
        // This target changes curvature; its triangle dimensions differ from source.
        p.constraints.frames = vec![crate::subdivision_form::Frame {
            sample: sample.clone(),
            normal: unit([0.021, 0.021, 1.]).unwrap(),
            tangent: Some(unit([1., 0., -0.021]).unwrap()),
            center: Some([-0.5, -0.5, 0.014]),
        }];
        p.constraints.max_angle_radians = 0.002;
        p.constraints.solver.max_error = 0.001;
        p.constraints.solver.tolerance = 1e-5;
        p.constraints.solver.regularization = 0.001;
        let (plan, report) = build_with_report(&mesh, &faces, &[], &p).unwrap();
        let out = execute_reference(&plan).unwrap();
        assert!(source_equal(&mesh, &original));
        assert!(source_equal(&plan.source, &original));
        assert!(report.fit.normal_max_angle_radians <= 0.002);
        assert!(report.fit.tangent_max_angle_radians <= 0.002);
        assert!(report.fit.center_max_error <= 0.001);
        assert_eq!(report.fit.corner_target_max_error, 0.);
        assert!(report.fit.solver.projected_residual <= 1e-5);
        for v in &plan.vertex_roles["boundary"] {
            assert_eq!(
                out.vertices[v].map(f64::to_bits),
                mesh.vertices[v].map(f64::to_bits)
            );
        }
        let check = plan
            .geometry_checks
            .iter()
            .find_map(|c| {
                if let PreciseGeometryCheckV1::SurfaceFit { check } = c {
                    Some(check)
                } else {
                    None
                }
            })
            .unwrap();
        assert_eq!(check.authored, p.constraints);
        // Reconstruct the reporting objective from the persisted source and the
        // independently executed decoded result, never the pre-encoding iterate.
        let origin = mesh.vertices.values().next().copied().unwrap();
        let normalized = |m: &PreciseMeshV1| {
            m.vertices
                .iter()
                .map(|(&v, &p)| (v, sub(p, origin).map(|x| x / check.scale)))
                .collect::<BTreeMap<_, _>>()
        };
        let rest = normalized(&check.source);
        let decoded = normalized(&out);
        let rows = check
            .constraints
            .iter()
            .map(|c| {
                let mut row = Weights::new();
                for (mask, w) in sample_masks(&check.source, &c.sample).unwrap() {
                    add_weights(&mut row, &mask, w);
                }
                row
            })
            .collect::<Vec<_>>();
        let targets = check
            .constraints
            .iter()
            .map(|c| sub(c.target, origin).map(|x| x / check.scale))
            .collect::<Vec<_>>();
        let free = &plan.vertex_roles["interior"];
        let verification = FitSystem::new(
            CoordinateSystem {
                rest: &rest,
                rows: &rows,
                targets: &targets,
                bending_rows: &check.bending_rows,
                reg: f64::from(check.solver.regularization) / free.len() as f64,
                bw: check.bending_weight / check.bending_rows.len() as f64,
                radius: f64::from(check.solver.max_displacement) / check.scale,
            },
            check,
            origin,
        )
        .unwrap();
        assert_eq!(
            report.fit.solver.objective.to_bits(),
            verification.objective(&decoded, free).to_bits()
        );
        assert_eq!(
            report.fit.solver.initial_objective.to_bits(),
            verification.objective(&rest, free).to_bits()
        );
        let mut strict = (**check).clone();
        strict.authored.max_angle_radians = 1e-12;
        assert!(validate_check(&strict, &out).is_err());
        let mut damaged = out.clone();
        for v in &plan.vertex_roles["interior"] {
            damaged.vertices.get_mut(v).unwrap()[2] += 0.01;
        }
        assert!(validate_check(check, &damaged).is_err());
    }
    #[test]
    fn orientation_without_center_has_no_frozen_position_or_span_targets() {
        let mesh = regular_grid(4, 4, 1.);
        let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
        let mut p = params(&mesh);
        p.frame_mode = FrameMode::Orientation;
        p.constraints.positions.clear();
        p.constraints.frames = vec![crate::subdivision_form::Frame {
            sample: surface::Sample {
                face: faces[5],
                corner: 0,
                triangle: 0,
                barycentric: [0.2, 0.3, 0.5],
            },
            normal: [0., 0., 1.],
            tangent: None,
            center: None,
        }];
        let (plan, report) = build_with_report(&mesh, &faces, &[], &p).unwrap();
        assert_eq!(report.fit.solver.iterations, 0);
        assert_eq!(report.fit.center_max_error, 0.);
        let check = plan
            .geometry_checks
            .iter()
            .find_map(|c| {
                if let PreciseGeometryCheckV1::SurfaceFit { check } = c {
                    Some(check)
                } else {
                    None
                }
            })
            .unwrap();
        assert!(check.constraints.is_empty());
        validate_check(check, &execute_reference(&plan).unwrap()).unwrap();
    }
    #[test]
    fn controlled_build_is_canonical_and_cancel_budget_never_return_candidates() {
        use std::sync::{Arc, Mutex, atomic::Ordering};
        let mesh = fixture(2);
        let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
        let p = params(&mesh);
        let observations = Arc::new(Mutex::new(Vec::new()));
        let sink = observations.clone();
        let control = BuildControl {
            progress: Some(Arc::new(move |o| sink.lock().unwrap().push(o))),
            ..BuildControl::default()
        };
        let a = build_with_report(&mesh, &faces, &[], &p).unwrap();
        let b = controlled_build(&mesh, &faces, &[], &p, &control).unwrap();
        assert_eq!(a, b);
        assert!(matches!(
            observations.lock().unwrap().last().unwrap().phase,
            BuildPhase::Complete
        ));
        let budget = BuildControl {
            max_work: 1,
            ..BuildControl::default()
        };
        assert!(controlled_build(&mesh, &faces, &[], &p, &budget).is_err());
        control.cancelled.store(true, Ordering::Relaxed);
        assert!(controlled_build(&mesh, &faces, &[], &p, &control).is_err());
        let value = serde_json::to_value(&p).unwrap();
        assert!(value.get("frame_mode").is_none());
    }
    #[test]
    fn orientation_couples_literal_position_and_curved_normal_with_strict_conflict_rejection() {
        let mut mesh = regular_grid(8, 8, 1.);
        for point in mesh.vertices.values_mut() {
            point[2] = 0.01 * (point[0] * point[0] + point[1] * point[1]);
        }
        let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
        let sample = surface::Sample {
            face: faces[3 * 8 + 3],
            corner: 0,
            triangle: 0,
            barycentric: [0., 0., 1.],
        };
        let mut p = params(&mesh);
        p.frame_mode = FrameMode::Orientation;
        p.constraints.positions = vec![crate::subdivision_constraint::Position {
            sample: sample.clone(),
            target: [-0.5, -0.5, 0.014],
        }];
        p.constraints.frames = vec![crate::subdivision_form::Frame {
            sample,
            normal: unit([0.021, 0.021, 1.]).unwrap(),
            tangent: None,
            center: None,
        }];
        p.constraints.max_angle_radians = 0.002;
        p.constraints.solver.max_error = 0.001;
        p.constraints.solver.tolerance = 1e-5;
        p.constraints.solver.regularization = 0.001;
        let (plan, report) = build_with_report(&mesh, &faces, &[], &p).unwrap();
        assert!(report.fit.position_max_error <= 0.001);
        assert!(report.fit.normal_max_angle_radians <= 0.002);
        let out = execute_reference(&plan).unwrap();
        let actual =
            evaluate_samples(&out, &[p.constraints.positions[0].sample.clone()]).unwrap()[0];
        assert!(norm(sub(actual, [-0.5, -0.5, 0.014])) <= 0.001);
        let mut conflicting = p.constraints.positions[0].clone();
        conflicting.target[2] += 0.01;
        p.constraints.positions.push(conflicting);
        assert!(build_with_report(&mesh, &faces, &[], &p).is_err());
    }
    #[test]
    fn orientation_normal_only_rejects_malformed_original_sample_addresses() {
        let mesh = regular_grid(4, 4, 1.);
        let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
        let sample = surface::Sample {
            face: faces[5],
            corner: 0,
            triangle: 0,
            barycentric: [0.2, 0.3, 0.5],
        };
        let mut p = params(&mesh);
        p.frame_mode = FrameMode::Orientation;
        p.constraints.positions.clear();
        p.constraints.frames = vec![crate::subdivision_form::Frame {
            sample,
            normal: [0., 0., 1.],
            tangent: None,
            center: None,
        }];
        build_with_report(&mesh, &faces, &[], &p).unwrap();
        for barycentric in [
            [0.2, 0.3, 0.2],
            [-0.1, 0.3, 0.8],
            [1.1, 0., -0.1],
            [f32::NAN, 0., 1.],
        ] {
            let mut malformed = p.clone();
            malformed.constraints.frames[0].sample.barycentric = barycentric;
            assert!(build_with_report(&mesh, &faces, &[], &malformed).is_err());
        }
        let mut malformed = p.clone();
        malformed.constraints.frames[0].sample.corner = 4;
        assert!(build_with_report(&mesh, &faces, &[], &malformed).is_err());
        let mut malformed = p;
        malformed.constraints.frames[0].sample.triangle = 2;
        assert!(build_with_report(&mesh, &faces, &[], &malformed).is_err());
    }
    #[test]
    fn legacy_omitted_mode_params_and_persisted_check_roundtrip_canonically() {
        let mesh = fixture(2);
        let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
        let p = params(&mesh);
        let bytes = serde_json::to_vec(&p).unwrap();
        let parsed: Params = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(serde_json::to_vec(&parsed).unwrap(), bytes);
        let (plan, _) = build_with_report(&mesh, &faces, &[], &p).unwrap();
        let (replayed, _) = build_with_report(&mesh, &faces, &[], &parsed).unwrap();
        assert_eq!(
            serde_json::to_vec(&plan).unwrap(),
            serde_json::to_vec(&replayed).unwrap()
        );
        let check = plan
            .geometry_checks
            .iter()
            .find_map(|c| {
                if let PreciseGeometryCheckV1::SurfaceFit { check } = c {
                    Some(check)
                } else {
                    None
                }
            })
            .unwrap();
        let serialized = serde_json::to_value(check).unwrap();
        assert!(serialized.get("frame_mode").is_none());
        let decoded: ReconstructionCheck = serde_json::from_value(serialized.clone()).unwrap();
        assert_eq!(serde_json::to_value(&decoded).unwrap(), serialized);
        validate_check(&decoded, &execute_reference(&plan).unwrap()).unwrap();
    }
    #[test]
    fn broader_disk_preserves_fixed_fields_and_lossless_metadata() {
        let mesh = fixture(4);
        let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
        assert_eq!(faces.len(), 256);
        let params = params(&mesh);
        let (plan, report) = build_with_report(&mesh, &faces, &[], &params).unwrap();
        assert!(report.fit.solver.converged);
        let out = execute_reference(&plan).unwrap();
        assert_eq!(out, mesh);
        let restored: PreciseOperationPlanV1 =
            serde_json::from_str(&serde_json::to_string(&plan).unwrap()).unwrap();
        assert_eq!(execute_reference(&restored).unwrap(), out);
        let check = plan
            .geometry_checks
            .iter()
            .find_map(|c| {
                if let PreciseGeometryCheckV1::SurfaceFit { check } = c {
                    Some(check)
                } else {
                    None
                }
            })
            .unwrap();
        let mut altered = check.as_ref().clone();
        altered.authored.positions[0].target[2] += 1.;
        assert!(validate_check(&altered, &out).is_err());
        let mut altered = out.clone();
        let v = plan.vertex_roles["boundary"][0];
        altered.vertices.get_mut(&v).unwrap()[2] = -0.;
        assert!(validate_check(check, &altered).is_err());
        let mut altered = out.clone();
        altered.faces.get_mut(&faces[0]).unwrap().material = 123;
        assert!(validate_check(check, &altered).is_err());
    }
    #[test]
    fn precise_frame_spans_and_authored_targets_are_audited() {
        let mut mesh = fixture(2);
        for p in mesh.vertices.values_mut() {
            p[0] += 1000.000000000123;
        }
        let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
        let mut params = params(&mesh);
        let sample = params.constraints.positions[0].sample.clone();
        let p = evaluate_samples(&mesh, &corners(&sample)).unwrap();
        let (normal, tangent) = crate::subdivision_form::tri_frame([p[0], p[1], p[2]]).unwrap();
        params.constraints.frames = vec![crate::subdivision_form::Frame {
            sample,
            normal,
            tangent: Some(tangent),
            center: Some(params.constraints.positions[0].target),
        }];
        params.constraints.positions.clear();
        let (plan, report) = build_with_report(&mesh, &faces, &[], &params).unwrap();
        assert!(report.fit.normal_max_angle_radians <= params.constraints.max_angle_radians);
        assert!(report.fit.tangent_max_angle_radians <= params.constraints.max_angle_radians);
        let out = execute_reference(&plan).unwrap();
        let check = plan
            .geometry_checks
            .iter()
            .find_map(|c| {
                if let PreciseGeometryCheckV1::SurfaceFit { check } = c {
                    Some(check)
                } else {
                    None
                }
            })
            .unwrap();
        assert_eq!(check.authored, params.constraints);
        let mut altered = check.as_ref().clone();
        altered.authored.max_angle_radians = f64::NAN;
        assert!(validate_check(&altered, &out).is_err());
        let mut altered = check.as_ref().clone();
        altered.solver.max_displacement = 1e7;
        assert!(validate_check(&altered, &out).is_err());
    }
    #[test]
    fn unreachable_conflicting_and_nonfinite_targets_reject() {
        let mesh = fixture(2);
        let original = mesh.clone();
        let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
        let mut p = params(&mesh);
        p.constraints.positions[0].target[2] = 10.;
        p.constraints.solver.max_error = 1e-6;
        assert!(build_with_report(&mesh, &faces, &[], &p).is_err());
        let mut p = params(&mesh);
        let mut other = p.constraints.positions[0].clone();
        other.target[2] += 1.;
        p.constraints.positions.push(other);
        p.constraints.solver.max_error = 1e-6;
        assert!(build_with_report(&mesh, &faces, &[], &p).is_err());
        let mut p = params(&mesh);
        p.constraints.positions[0].target[0] = f64::NAN;
        assert!(build_with_report(&mesh, &faces, &[], &p).is_err());
        assert_eq!(mesh, original);
    }
    #[test]
    fn decoded_authored_error_and_orientation_are_strict() {
        let mesh = fixture(2);
        let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
        let mut params = params(&mesh);
        params.constraints.positions[0].target[2] += 1e-4;
        params.constraints.solver.tolerance = 1e-8;
        let (plan, _) = build_with_report(&mesh, &faces, &[], &params).unwrap();
        let out = execute_reference(&plan).unwrap();
        let mut check = plan
            .geometry_checks
            .iter()
            .find_map(|c| {
                if let PreciseGeometryCheckV1::SurfaceFit { check } = c {
                    Some(check.as_ref().clone())
                } else {
                    None
                }
            })
            .unwrap();
        let actual = evaluate_samples(&out, &[check.constraints[0].sample.clone()]).unwrap()[0];
        let error = sub(actual, check.constraints[0].target);
        let baseline = norm(error);
        let mut threshold = baseline as f32;
        if f64::from(threshold) <= baseline {
            threshold = threshold.next_up();
        }
        check.solver.max_error = threshold;
        check.authored.solver.max_error = threshold;
        check.max_error = f64::from(threshold);
        validate_check(&check, &out).unwrap();
        let masks = sample_masks(&out, &check.constraints[0].sample).unwrap();
        let recipe = plan
            .positions
            .iter()
            .find(|r| {
                masks
                    .iter()
                    .any(|(m, _)| m.get(&r.vertex).is_some_and(|w| w.abs() > 1e-10))
            })
            .unwrap();
        let mut damaged = out.clone();
        let delta = recipe.max_error * 0.25;
        let direction = if baseline > 0. {
            error.map(|x| x / baseline)
        } else {
            [0., 0., 1.]
        };
        for (k, d) in direction.iter().enumerate() {
            damaged.vertices.get_mut(&recipe.vertex).unwrap()[k] += delta * d;
        }
        assert!(
            norm(sub(
                damaged.vertices[&recipe.vertex],
                out.vertices[&recipe.vertex]
            )) < recipe.max_error
        );
        assert!(
            norm(sub(
                evaluate_samples(&damaged, &[check.constraints[0].sample.clone()]).unwrap()[0],
                check.constraints[0].target
            )) > check.max_error
        );
        assert!(validate_check(&check, &damaged).is_err());
        let mut folded = mesh.clone();
        let q = &mesh.faces[&faces[0]];
        let a = q.vertices[0];
        let b = q.vertices[2];
        let pa = folded.vertices[&a];
        let pb = folded.vertices[&b];
        folded.vertices.insert(a, pb);
        folded.vertices.insert(b, pa);
        assert!(orientation(&mesh, &folded, &faces).is_err());
        assert!(validate_check(&check, &folded).is_err());
    }

    #[test]
    fn contradictory_shared_frame_spans_reject_even_with_loose_error() {
        let mesh = fixture(2);
        let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
        let mut p = params(&mesh);
        let sample = p.constraints.positions[0].sample.clone();
        let center = p.constraints.positions[0].target;
        let tri = evaluate_samples(&mesh, &corners(&sample)).unwrap();
        let (normal, tangent) =
            crate::subdivision_form::tri_frame([tri[0], tri[1], tri[2]]).unwrap();
        let a = crate::subdivision_form::Frame {
            sample,
            normal,
            tangent: Some(tangent),
            center: Some(center),
        };
        let mut b = a.clone();
        b.center.as_mut().unwrap()[2] += 1e-4;
        p.constraints.frames = vec![a, b];
        p.constraints.solver.max_error = 1.;
        assert!(build_with_report(&mesh, &faces, &[], &p).is_err());
    }

    #[test]
    fn signed_zero_source_and_attribute_forgery_reject() {
        let mut mesh = fixture(2);
        let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
        mesh.faces.get_mut(&faces[0]).unwrap().corner_uvs[0][0] = 0.;
        let edge = *mesh.edges.keys().next().unwrap();
        mesh.edges.get_mut(&edge).unwrap().crease = 0.;
        mesh.game_attributes
            .colors
            .insert(faces[0], vec![[0., 0.5, 0.5, 1.]; 4]);
        mesh.game_attributes
            .uv1
            .insert(faces[0], vec![[0., 0.5]; 4]);
        let (plan, _) = build_with_report(&mesh, &faces, &[], &params(&mesh)).unwrap();
        let out = execute_reference(&plan).unwrap();
        let check = plan
            .geometry_checks
            .iter()
            .find_map(|c| {
                if let PreciseGeometryCheckV1::SurfaceFit { check } = c {
                    Some(check)
                } else {
                    None
                }
            })
            .unwrap();
        for mode in 0..4 {
            let mut damaged = out.clone();
            match mode {
                0 => damaged.faces.get_mut(&faces[0]).unwrap().corner_uvs[0][0] = -0.,
                1 => damaged.edges.get_mut(&edge).unwrap().crease = -0.,
                2 => damaged.game_attributes.colors.get_mut(&faces[0]).unwrap()[0][0] = -0.,
                _ => damaged.game_attributes.uv1.get_mut(&faces[0]).unwrap()[0][0] = -0.,
            }
            assert_eq!(damaged, out);
            assert!(validate_check(check, &damaged).is_err());
        }
        let v = plan.vertex_roles["boundary"][0];
        let mut forged = plan.clone();
        forged.topology.vertices.get_mut(&v).unwrap()[2] = -0.;
        for c in &mut forged.geometry_checks {
            if let PreciseGeometryCheckV1::SurfaceFit { check } = c {
                check.source.vertices.get_mut(&v).unwrap()[2] = -0.;
            }
        }
        assert_eq!(forged.source, forged.topology);
        assert!(validate_plan(&forged).is_err());
        let mut forged = plan.clone();
        forged.audit.as_mut().unwrap().max_motion *= 2.;
        assert!(validate_plan(&forged).is_err());
    }

    #[test]
    fn moving_f64_frame_can_increase_bending_while_converging() {
        let mesh = fixture(3);
        let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
        let mut p = params(&mesh);
        let face = *mesh
            .faces
            .iter()
            .min_by(|a, b| {
                let d = |q: &PolyFace| {
                    q.vertices
                        .iter()
                        .map(|v| dot(mesh.vertices[v], mesh.vertices[v]))
                        .sum::<f64>()
                };
                d(a.1).total_cmp(&d(b.1))
            })
            .unwrap()
            .0;
        let sample = surface::Sample {
            face,
            corner: 0,
            triangle: 0,
            barycentric: [0.2, 0.3, 0.5],
        };
        let tri = evaluate_samples(&mesh, &corners(&sample)).unwrap();
        let (n, t) = crate::subdivision_form::tri_frame([tri[0], tri[1], tri[2]]).unwrap();
        let axis = cross(t, n);
        let theta = 0.03f64;
        let normal = std::array::from_fn(|k| n[k] * theta.cos() + axis[k] * theta.sin());
        let center = evaluate_samples(&mesh, std::slice::from_ref(&sample)).unwrap()[0];
        p.constraints.positions.clear();
        p.constraints.frames = vec![crate::subdivision_form::Frame {
            sample,
            normal,
            tangent: Some(t),
            center: Some(center),
        }];
        p.constraints.max_angle_radians = 0.002;
        p.constraints.solver.max_error = 0.001;
        p.constraints.solver.tolerance = 1e-5;
        p.constraints.solver.regularization = 0.001;
        let (plan, report) = build_with_report(&mesh, &faces, &[], &p).unwrap();
        let out = execute_reference(&plan).unwrap();
        assert!(report.fit.solver.converged);
        assert!(report.fit.solver.iterations > 0);
        assert!(report.fit.solver.max_displacement > 0.);
        assert!(report.fit.normal_max_angle_radians <= p.constraints.max_angle_radians);
        assert!(report.fit.tangent_max_angle_radians <= p.constraints.max_angle_radians);
        assert!(report.fit.corner_target_max_error <= f64::from(p.constraints.solver.max_error));
        assert!(report.bending > report.initial_bending);
        for v in &plan.vertex_roles["boundary"] {
            assert_eq!(
                out.vertices[v].map(f64::to_bits),
                mesh.vertices[v].map(f64::to_bits)
            );
        }
    }

    #[test]
    fn independently_authored_frame_matches_literal_rotated_corners() {
        let mesh = regular_grid(8, 8, 0.5);
        let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
        let mut p = params(&mesh);
        // Cell (3,3) has CC1 triangle corners (-.5,-.5),(-.25,-.5),
        // (-.25,-.25). The desired frame rotates this exact triangle about X.
        let face = faces[3 * 8 + 3];
        let sample = surface::Sample {
            face,
            corner: 0,
            triangle: 0,
            barycentric: [0.25, 0.25, 0.5],
        };
        let tri = evaluate_samples(&mesh, &corners(&sample)).unwrap();
        assert_eq!(
            tri,
            vec![[-0.5, -0.5, 0.], [-0.25, -0.5, 0.], [-0.25, -0.25, 0.]]
        );
        let theta = 0.03f64;
        let normal = [0., -theta.sin(), theta.cos()];
        let tangent = [1., 0., 0.];
        let center = [-0.3125, -0.375, 0.];
        let expected = [
            [-0.5, center[1] - 0.125 * theta.cos(), -0.125 * theta.sin()],
            [-0.25, center[1] - 0.125 * theta.cos(), -0.125 * theta.sin()],
            [-0.25, center[1] + 0.125 * theta.cos(), 0.125 * theta.sin()],
        ];
        let audit_sample = sample.clone();
        p.constraints.positions.clear();
        p.constraints.frames = vec![crate::subdivision_form::Frame {
            sample,
            normal,
            tangent: Some(tangent),
            center: Some(center),
        }];
        p.constraints.max_angle_radians = 0.002;
        p.constraints.solver.max_error = 0.001;
        p.constraints.solver.tolerance = 1e-5;
        p.constraints.solver.regularization = 0.001;
        let (plan, report) = build_with_report(&mesh, &faces, &[], &p).unwrap();
        let out = execute_reference(&plan).unwrap();
        let actual = evaluate_samples(&out, &corners(&audit_sample)).unwrap();
        for (actual, expected) in actual.iter().zip(expected) {
            assert!(norm(sub(*actual, expected)) <= f64::from(p.constraints.solver.max_error));
        }
        assert!(report.fit.solver.converged);
        assert!(report.fit.solver.iterations > 0);
        assert!(report.fit.solver.max_displacement > 0.);
        assert!(report.fit.normal_max_angle_radians <= p.constraints.max_angle_radians);
        assert!(report.fit.tangent_max_angle_radians <= p.constraints.max_angle_radians);
        assert!(report.fit.corner_target_max_error <= f64::from(p.constraints.solver.max_error));
        assert!(report.bending > report.initial_bending);
        for v in &plan.vertex_roles["boundary"] {
            assert_eq!(
                out.vertices[v].map(f64::to_bits),
                mesh.vertices[v].map(f64::to_bits)
            );
        }
    }

    #[test]
    fn coupled_motion_crosses_eighty_one_control_block_interface() {
        let mesh = regular_grid(11, 10, 0.25);
        let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
        let polygons = faces
            .iter()
            .map(|f| mesh.faces[f].vertices.clone())
            .collect::<Vec<_>>();
        let (boundary, _) = quad_junction::disk(&polygons, None).unwrap();
        let free = polygons
            .iter()
            .flatten()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .filter(|v| !boundary.contains(v))
            .collect::<Vec<_>>();
        assert_eq!(faces.len(), 110);
        assert_eq!(free.len(), 90);
        let mut found = None;
        'samples: for &face in &faces {
            for corner in 0..4 {
                for triangle in 0..2 {
                    let sample = surface::Sample {
                        face,
                        corner,
                        triangle,
                        barycentric: [0.25, 0.25, 0.5],
                    };
                    let mut row = Weights::new();
                    for (mask, w) in sample_masks(&mesh, &sample).unwrap() {
                        add_weights(&mut row, &mask, w);
                    }
                    let left = free[..81]
                        .iter()
                        .any(|v| row.get(v).is_some_and(|w| *w != 0.));
                    let right = free[81..]
                        .iter()
                        .any(|v| row.get(v).is_some_and(|w| *w != 0.));
                    if left && right {
                        found = Some((sample, row));
                        break 'samples;
                    }
                }
            }
        }
        let (sample, row) =
            found.expect("a finite stencil straddles shared editable control blocks");
        let mut target = evaluate_samples(&mesh, std::slice::from_ref(&sample)).unwrap()[0];
        target[2] += 0.002;
        let mut p = params(&mesh);
        p.constraints.positions = vec![crate::subdivision_constraint::Position { sample, target }];
        p.constraints.solver.regularization = 0.1;
        p.constraints.solver.max_error = 0.0001;
        p.constraints.solver.tolerance = 1e-5;
        let (plan, report) = build_with_report(&mesh, &faces, &[], &p).unwrap();
        let out = execute_reference(&plan).unwrap();
        assert!(report.fit.solver.converged);
        assert!(report.fit.solver.iterations > 0);
        assert!(report.fit.position_max_error <= f64::from(p.constraints.solver.max_error));
        for block in [&free[..81], &free[81..]] {
            assert!(block.iter().any(|v| row.get(v).is_some_and(|w| *w != 0.)
                && norm(sub(out.vertices[v], mesh.vertices[v])) > 1e-12));
        }
        for v in boundary {
            assert_eq!(
                out.vertices[&v].map(f64::to_bits),
                mesh.vertices[&v].map(f64::to_bits)
            );
        }
    }
    #[test]
    fn persisted_cardinality_preflight_rejects_oversized_domains() {
        let mesh = fixture(2);
        let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
        let (plan, _) = build_with_report(&mesh, &faces, &[], &params(&mesh)).unwrap();
        let check = plan
            .geometry_checks
            .iter()
            .find_map(|c| {
                if let PreciseGeometryCheckV1::SurfaceFit { check } = c {
                    Some(check.as_ref().clone())
                } else {
                    None
                }
            })
            .unwrap();
        for mode in 0..4 {
            let mut oversized = check.clone();
            match mode {
                0 => oversized.faces = vec![faces[0]; 257],
                1 => oversized.pins = vec![*mesh.vertices.keys().next().unwrap(); 325],
                2 => oversized.constraints = vec![check.constraints[0].clone(); 449],
                _ => oversized.bending_rows = vec![check.bending_rows[0].clone(); 1025],
            }
            assert!(validate_check(&oversized, &mesh).is_err());
        }
    }

    #[test]
    fn zero_weight_controls_cannot_anchor_or_perturb_sample_value() {
        // An independently authored unit stencil must return its one supported
        // control exactly, regardless of the location of an earlier zero entry.
        let mut mesh = PreciseMeshV1::default();
        let zero = VertexId(1);
        let active = VertexId(2);
        let expected = [0.1, 0.2, 0.3];
        mesh.vertices.insert(zero, [1e12, 2e12, -3e12]);
        mesh.vertices.insert(active, expected);
        let row = Weights::from([(zero, 0.), (active, 1.)]);
        assert_eq!(
            value(&row, &mesh).unwrap().map(f64::to_bits),
            expected.map(f64::to_bits)
        );
        mesh.vertices.insert(zero, [-4e12, 5e12, 6e12]);
        assert_eq!(
            value(&row, &mesh).unwrap().map(f64::to_bits),
            expected.map(f64::to_bits)
        );
        assert!(value(&Weights::from([(zero, 0.)]), &mesh).is_err());
        // Actual CC1 face-point addresses also contain merged zero entries from
        // their unused vertex/edge masks; their support is exactly four corners.
        let mesh = regular_grid(4, 4, 1.);
        let face = *mesh.faces.keys().nth(5).unwrap();
        let sample = surface::Sample {
            face,
            corner: 0,
            triangle: 0,
            barycentric: [0., 0., 1.],
        };
        let mut merged = Weights::new();
        for (mask, w) in sample_masks(&mesh, &sample).unwrap() {
            add_weights(&mut merged, &mask, w);
        }
        assert!(merged.values().any(|w| *w == 0.));
        let q = &mesh.faces[&face];
        let centroid: Point = std::array::from_fn(|k| {
            q.vertices.iter().map(|v| mesh.vertices[v][k]).sum::<f64>() * 0.25
        });
        assert_eq!(
            evaluate_samples(&mesh, &[sample]).unwrap()[0].map(f64::to_bits),
            centroid.map(f64::to_bits)
        );
    }
    #[test]
    fn coupled_spd_step_solves_three_rhs_with_frozen_exterior() {
        let a = VertexId(1);
        let b = VertexId(2);
        let outside = VertexId(3);
        let rest = BTreeMap::from([(a, [0.; 3]), (b, [0.; 3]), (outside, [1., 2., 3.])]);
        let rows = vec![Weights::from([(a, 1.), (b, 1.), (outside, 1.)])];
        let targets = vec![[3., 6., 9.]];
        let system = CoordinateSystem {
            rest: &rest,
            rows: &rows,
            targets: &targets,
            bending_rows: &[],
            reg: 1.,
            bw: 0.,
            radius: 100.,
        };
        let proposed = system.block_target(&[a, b], &rest).unwrap();
        // Minimize |a+b-[2,4,6]|² + |a|²+|b|²: a=b=[2,4,6]/3.
        let expected = [2. / 3., 4. / 3., 2.];
        for v in [a, b] {
            for k in 0..3 {
                assert!((proposed[&v][k] - expected[k]).abs() < 1e-14);
            }
        }
        assert_eq!(proposed[&outside], rest[&outside]);
        assert!(system.residual(&proposed, &[a, b]) < 1e-14);
        let limited = CoordinateSystem {
            radius: 0.1,
            ..system
        };
        let clipped = limited.block_target(&[a, b], &rest).unwrap();
        let length = 56f64.sqrt();
        let expected = [0.2 / length, 0.4 / length, 0.6 / length];
        for v in [a, b] {
            for k in 0..3 {
                assert!((clipped[&v][k] - expected[k]).abs() < 1e-14);
            }
        }
    }
    #[test]
    fn coupled_spd_step_rejects_nonfinite_and_overbudget_inputs() {
        let a = VertexId(1);
        let rest = BTreeMap::from([(a, [0.; 3])]);
        let rows = vec![Weights::from([(a, 1.)])];
        let targets = vec![[f64::INFINITY, 0., 0.]];
        let system = CoordinateSystem {
            rest: &rest,
            rows: &rows,
            targets: &targets,
            bending_rows: &[],
            reg: 1.,
            bw: 0.,
            radius: 1.,
        };
        assert!(system.block_target(&[a], &rest).is_err());
        assert!(system.block_target(&vec![a; 82], &rest).is_err());
        assert!(system.block_target(&[], &rest).is_err());
        let system = CoordinateSystem { reg: 0., ..system };
        assert!(system.block_target(&[a], &rest).is_err());
    }
}
