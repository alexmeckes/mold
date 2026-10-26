//! Binary64 constrained finite-subdivision fairing. All acceptance checks rerun on decoded coordinates.
use super::*;
use crate::subdivision_constraint::{FairParams, FairReport, JointFitReport};
use crate::subdivision_surface as surface;
type Point = [f64; 3];
pub(super) type Weights = BTreeMap<VertexId, f64>;
fn add_weights(out: &mut Weights, input: &Weights, w: f64) {
    for (&v, &a) in input {
        *out.entry(v).or_default() += a * w;
    }
}
fn face_weights(source: &PreciseMeshV1, f: FaceId) -> Result<Weights, ModelError> {
    let q = &source.faces[&f];
    if !q.hole_starts.is_empty() {
        return Err(unsupported("sample neighborhood cannot contain holes"));
    }
    Ok(q.vertices
        .iter()
        .map(|&v| (v, 1. / q.vertices.len() as f64))
        .collect())
}
fn edge_weights(source: &PreciseMeshV1, pair: [VertexId; 2]) -> Result<Weights, ModelError> {
    let pair = key(pair);
    let edge = source
        .edges
        .values()
        .find(|e| key(e.vertices) == pair)
        .ok_or_else(|| invalid("missing sample edge"))?;
    if edge.crease != 0. {
        return Err(unsupported("sample fans require zero crease weights"));
    }
    let adjacent = source
        .faces
        .iter()
        .filter(|(_, f)| {
            f.boundary_corner_pairs().is_ok_and(|p| {
                p.iter()
                    .any(|&(a, b)| key([f.vertices[a], f.vertices[b]]) == pair)
            })
        })
        .map(|(&id, _)| id)
        .collect::<Vec<_>>();
    if adjacent.len() == 1 {
        return Ok(pair.into_iter().map(|v| (v, 0.5)).collect());
    }
    if adjacent.len() != 2 {
        return Err(unsupported("sample edges must be manifold"));
    }
    let mut w = pair.into_iter().map(|v| (v, 0.25)).collect();
    for f in adjacent {
        add_weights(&mut w, &face_weights(source, f)?, 0.25);
    }
    Ok(w)
}
fn vertex_weights(source: &PreciseMeshV1, v: VertexId) -> Result<Weights, ModelError> {
    let edges = source
        .edges
        .values()
        .filter(|e| e.vertices.contains(&v))
        .collect::<Vec<_>>();
    let incident = source
        .faces
        .iter()
        .filter(|(_, f)| f.vertices.contains(&v))
        .map(|(&id, _)| id)
        .collect::<Vec<_>>();
    let mut boundary = vec![];
    for e in &edges {
        edge_weights(source, e.vertices)?;
        let n = incident
            .iter()
            .filter(|&&id| {
                source.faces[&id].boundary_corner_pairs().is_ok_and(|p| {
                    p.iter().any(|&(a, b)| {
                        key([source.faces[&id].vertices[a], source.faces[&id].vertices[b]])
                            == key(e.vertices)
                    })
                })
            })
            .count();
        if n == 1 {
            boundary.push(if e.vertices[0] == v {
                e.vertices[1]
            } else {
                e.vertices[0]
            });
        }
    }
    if boundary.len() == 2 {
        return Ok(Weights::from([
            (v, 0.75),
            (boundary[0], 0.125),
            (boundary[1], 0.125),
        ]));
    }
    if !boundary.is_empty() || edges.len() != incident.len() || !(3..=16).contains(&edges.len()) {
        return Err(unsupported(
            "sample requires complete manifold valence 3..16 fan",
        ));
    }
    let n = edges.len() as f64;
    let mut w = Weights::from([(v, (n - 3.) / n)]);
    for f in incident {
        add_weights(&mut w, &face_weights(source, f)?, 1. / (n * n));
    }
    for e in edges {
        for &u in &e.vertices {
            *w.entry(u).or_default() += 1. / (n * n);
        }
    }
    Ok(w)
}
pub(super) fn sample_masks(
    source: &PreciseMeshV1,
    s: &crate::subdivision_surface::Sample,
) -> Result<Vec<(Weights, f64)>, ModelError> {
    let f = source
        .faces
        .get(&s.face)
        .ok_or_else(|| invalid("missing sample face"))?;
    if f.vertices.len() != 4
        || !f.hole_starts.is_empty()
        || f.quad_diagonal.is_none()
        || s.corner >= 4
        || s.triangle >= 2
        || s.barycentric
            .iter()
            .any(|&x| !x.is_finite() || !(0. ..=1.).contains(&x))
        || (s.barycentric.iter().map(|&x| f64::from(x)).sum::<f64>() - 1.).abs() > 1e-6
    {
        return Err(invalid(
            "invalid subdivision sample quad address or barycentric weights",
        ));
    }
    let c = s.corner as usize;
    let v = f.vertices[c];
    let masks = [
        vertex_weights(source, v)?,
        edge_weights(source, [v, f.vertices[(c + 1) % 4]])?,
        face_weights(source, s.face)?,
        edge_weights(source, [f.vertices[(c + 3) % 4], v])?,
    ];
    let tri = if s.triangle == 0 {
        [0, 1, 2]
    } else {
        [0, 2, 3]
    };
    Ok(tri
        .into_iter()
        .zip(s.barycentric)
        .map(|(i, w)| {
            (
                masks[i].clone(),
                f64::from(w) / s.barycentric.iter().map(|&x| f64::from(x)).sum::<f64>(),
            )
        })
        .collect())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FairingCheck {
    pub source: PreciseMeshV1,
    pub pins: Vec<VertexId>,
    pub solver: surface::Params,
    pub bending_weight: f64,
    pub faces: Vec<FaceId>,
    pub constraints: Vec<crate::subdivision_constraint::Position>,
    pub max_error: f64,
    #[serde(deserialize_with = "deserialize_bending_rows")]
    pub bending_rows: Vec<BTreeMap<VertexId, f64>>,
    pub scale: f64,
    pub initial_bending: f64,
    pub min_bending_reduction: f64,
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
            row.keys()
                .next()
                .ok_or_else(|| invalid("empty fairing stencil"))?,
        )
        .ok_or_else(|| invalid("missing fairing stencil vertex"))?;
    let mut out = *anchor;
    for (&v, &w) in row {
        let p = mesh
            .vertices
            .get(&v)
            .ok_or_else(|| invalid("missing fairing stencil vertex"))?;
        for k in 0..3 {
            out[k] += w * (p[k] - anchor[k]);
        }
    }
    Ok(out)
}
pub fn evaluate_samples(
    mesh: &PreciseMeshV1,
    samples: &[surface::Sample],
) -> Result<Vec<Point>, ModelError> {
    source_budget(mesh)?;
    validate(mesh)?;
    if samples.is_empty() || samples.len() > 256 {
        return Err(invalid("requires 1..256 precise subdivision samples"));
    }
    samples
        .iter()
        .map(|s| {
            let mut p = [0.; 3];
            for (row, w) in sample_masks(mesh, s)? {
                let q = value(&row, mesh)?;
                for k in 0..3 {
                    p[k] += w * q[k];
                }
            }
            Ok(p)
        })
        .collect()
}
fn bending(check: &FairingCheck, mesh: &PreciseMeshV1) -> Result<f64, ModelError> {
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
    fn target(&self, v: VertexId, p: &BTreeMap<VertexId, Point>) -> Point {
        let mut diagonal = self.reg;
        let mut rhs = self.rest[&v].map(|x| self.reg * x);
        for (row, t) in self.rows.iter().zip(self.targets) {
            let w = row.get(&v).copied().unwrap_or(0.);
            diagonal += w * w / self.rows.len() as f64;
            for k in 0..3 {
                let other = row
                    .iter()
                    .filter(|(u, _)| **u != v)
                    .map(|(u, a)| a * p[u][k])
                    .sum::<f64>();
                rhs[k] += w * (t[k] - other) / self.rows.len() as f64;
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
            "precise fairing source exceeds 4096 faces, 16384 vertices or 16384 triangles",
        ));
    }
    Ok(())
}
fn decoded_residual(check: &FairingCheck, mesh: &PreciseMeshV1) -> Result<f64, ModelError> {
    source_budget(&check.source)?;
    validate(&check.source)?;
    validate(mesh)?;
    if mesh.game_attributes != check.source.game_attributes
        || mesh.next_id != check.source.next_id
        || mesh.faces != check.source.faces
        || mesh.edges != check.source.edges
        || mesh.vertices.keys().ne(check.source.vertices.keys())
        || !(4..=64).contains(&check.faces.len())
        || check.faces.iter().collect::<BTreeSet<_>>().len() != check.faces.len()
        || !(1..=256).contains(&check.constraints.len())
        || check.faces.iter().any(|f| !mesh.faces.contains_key(f))
        || check.bending_rows.len() > 256
        || check.bending_rows.iter().any(|r| {
            r.is_empty()
                || r.len() > 81
                || r.iter()
                    .any(|(v, w)| !mesh.vertices.contains_key(v) || !w.is_finite())
        })
    {
        return Err(invalid("invalid persisted fairing domain"));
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
        return Err(invalid("invalid persisted fairing quads"));
    }
    let (boundary, _) = quad_junction::disk(&polygons, None)?;
    let ids = polygons
        .iter()
        .flatten()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    if ids.len() > 81 || check.pins.iter().any(|v| !ids.contains(v)) {
        return Err(invalid("invalid persisted fairing pins"));
    }
    let interior = ids
        .iter()
        .copied()
        .filter(|v| !boundary.contains(v))
        .collect::<BTreeSet<_>>();
    let lookup = ids
        .iter()
        .enumerate()
        .map(|(i, &v)| (v, i))
        .collect::<BTreeMap<_, _>>();
    let expected = surface::finite_bending_rows(&polygons, &lookup, &interior)?
        .into_iter()
        .map(|r| r.into_iter().map(|(i, w)| (ids[i], w)).collect())
        .collect::<Vec<Weights>>();
    if check.scale != patch_scale(&check.source, &polygons)
        || check.source.faces.iter().any(|(id, f)| {
            !check.faces.contains(id) && f.vertices.iter().any(|v| interior.contains(v))
        })
    {
        return Err(invalid(
            "persisted fairing scale or interior domain differs from source",
        ));
    }
    if expected != check.bending_rows {
        return Err(invalid(
            "persisted fairing rows do not match frozen topology",
        ));
    }
    for f in &check.faces {
        let face = &mesh.faces[f];
        let diagonal = face
            .quad_diagonal
            .ok_or_else(|| invalid("fairing quad lacks diagonal"))?;
        for tri in quad::triangles(mesh, face, diagonal)? {
            let points = |m: &PreciseMeshV1| tri.map(|i| m.vertices[&face.vertices[i]]);
            let a = points(&check.source);
            let b = points(mesh);
            if dot(
                cross(sub(a[1], a[0]), sub(a[2], a[0])),
                cross(sub(b[1], b[0]), sub(b[2], b[0])),
            ) <= 0.
            {
                return Err(unsupported(
                    "precise fairing reverses source triangle orientation",
                ));
            }
        }
    }
    if !check.max_error.is_finite()
        || check.max_error <= 0.
        || !check.scale.is_finite()
        || check.scale <= 0.
        || check.bending_rows.is_empty()
        || !check.initial_bending.is_finite()
        || !check.min_bending_reduction.is_finite()
        || check.min_bending_reduction < 0.
    {
        return Err(invalid("invalid persisted fairing check"));
    }
    for c in &check.constraints {
        if !check.faces.contains(&c.sample.face) || c.target.iter().any(|x| !x.is_finite()) {
            return Err(invalid("invalid persisted fairing target"));
        }
        let actual = evaluate_samples(mesh, std::slice::from_ref(&c.sample))?[0];
        if norm(sub(actual, c.target)) > check.max_error {
            return Err(unsupported(
                "precise fairing authored target error exceeds max_error",
            ));
        }
    }
    let free = interior
        .iter()
        .copied()
        .filter(|v| !check.pins.contains(v))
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
        || check.bending_weight <= 0.
        || check.bending_weight > 1e6
    {
        return Err(invalid("invalid persisted fairing solver"));
    }
    if free.iter().any(|v| {
        norm(sub(mesh.vertices[v], check.source.vertices[v]))
            > f64::from(check.solver.max_displacement)
    }) {
        return Err(unsupported(
            "decoded precise fairing exceeds authored max_displacement",
        ));
    }
    if check.pins.iter().collect::<BTreeSet<_>>().len() != check.pins.len()
        || mesh.vertices.iter().any(|(v, p)| {
            !free.contains(v) && p.map(f64::to_bits) != check.source.vertices[v].map(f64::to_bits)
        })
        || check.initial_bending != bending(check, &check.source)?
    {
        return Err(invalid(
            "persisted fairing fixed domain or initial bending differs from source",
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
    let residual = free
        .iter()
        .map(|&v| norm(sub(system.target(v, &points), points[&v])))
        .fold(0., f64::max);
    if !residual.is_finite() || residual > f64::from(check.solver.tolerance) {
        return Err(unsupported(
            "decoded precise fairing projected residual exceeds tolerance",
        ));
    }
    let error = |m: &PreciseMeshV1| -> Result<f64, ModelError> {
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
    if combined_objective(
        error(mesh)?,
        fidelity,
        bending(check, mesh)?,
        f64::from(check.solver.regularization),
        check.bending_weight,
    ) > combined_objective(
        error(&check.source)?,
        0.,
        bending(check, &check.source)?,
        f64::from(check.solver.regularization),
        check.bending_weight,
    ) {
        return Err(unsupported(
            "decoded precise fairing objective did not improve",
        ));
    }
    let final_bending = bending(check, mesh)?;
    if !final_bending.is_finite()
        || final_bending >= check.initial_bending
        || check.initial_bending - final_bending < check.min_bending_reduction
    {
        return Err(unsupported(
            "precise fairing did not achieve requested finite bending reduction",
        ));
    }
    Ok(residual)
}
pub(super) fn validate_check(check: &FairingCheck, mesh: &PreciseMeshV1) -> Result<(), ModelError> {
    decoded_residual(check, mesh).map(|_| ())
}
pub fn build_with_report(
    source: &PreciseMeshV1,
    faces: &[FaceId],
    pins: &[VertexId],
    params: &FairParams,
) -> Result<(PreciseOperationPlanV1, FairReport), ModelError> {
    source_budget(source)?;
    validate(source)?;
    let joint = &params.constraints;
    let solver = &joint.solver;
    if !joint.frames.is_empty() || !joint.views.is_empty() {
        return Err(unsupported(
            "precise fairing currently supports position constraints only",
        ));
    }
    if !(4..=64).contains(&faces.len())
        || faces.iter().copied().collect::<BTreeSet<_>>().len() != faces.len()
        || !(1..=256).contains(&joint.positions.len())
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
        || params.bending_weight <= 0.
        || params.bending_weight > 1e6
        || !params.min_bending_reduction.is_finite()
        || params.min_bending_reduction < 0.
        || !joint.max_angle_radians.is_finite()
        || joint.max_angle_radians <= 0.
        || joint.max_angle_radians > std::f64::consts::PI
    {
        return Err(invalid("invalid bounded precise fairing parameters"));
    }
    let polygons = faces
        .iter()
        .map(|f| {
            let q = source
                .faces
                .get(f)
                .ok_or_else(|| invalid("missing fairing face"))?;
            if q.vertices.len() != 4 || !q.hole_starts.is_empty() || q.quad_diagonal.is_none() {
                return Err(unsupported(
                    "precise fairing requires explicit-diagonal quads",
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
    if ids.len() > 81 {
        return Err(unsupported(
            "precise fairing supports at most 81 patch vertices",
        ));
    }
    let interior = ids
        .iter()
        .copied()
        .filter(|v| !boundary.contains(v))
        .collect::<BTreeSet<_>>();
    if source
        .faces
        .iter()
        .any(|(id, f)| !faces.contains(id) && f.vertices.iter().any(|v| interior.contains(v)))
    {
        return Err(unsupported(
            "precise fairing requires complete interior vertex fans",
        ));
    }
    let pinned = pins.iter().copied().collect::<BTreeSet<_>>();
    if pinned.len() != pins.len() || pinned.iter().any(|v| !ids.contains(v)) {
        return Err(invalid("fairing pins must be distinct patch vertices"));
    }
    let free = interior.difference(&pinned).copied().collect::<Vec<_>>();
    if free.is_empty() {
        return Err(unsupported(
            "precise fairing needs an unpinned interior vertex",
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
            "precise fairing max_displacement exceeds ten minimum patch edges",
        ));
    }
    let mut rows = Vec::new();
    for c in &joint.positions {
        if !faces.contains(&c.sample.face) || c.target.iter().any(|x| !x.is_finite()) {
            return Err(invalid("fairing targets must be finite on selected faces"));
        }
        let mut row = Weights::new();
        for (mask, w) in sample_masks(source, &c.sample)? {
            add_weights(&mut row, &mask, w);
        }
        rows.push(row);
    }
    if !rows.iter().any(|r| {
        free.iter()
            .any(|v| r.get(v).is_some_and(|w| w.abs() > 1e-15))
    }) {
        return Err(unsupported(
            "precise fairing samples have no free influence",
        ));
    }
    let bending_rows = surface::finite_bending_rows(&polygons, &lookup, &interior)?
        .into_iter()
        .map(|r| r.into_iter().map(|(i, w)| (ids[i], w)).collect())
        .collect::<Vec<Weights>>();
    let mut check = FairingCheck {
        source: source.clone(),
        pins: pins.to_vec(),
        solver: solver.clone(),
        bending_weight: params.bending_weight,
        faces: faces.to_vec(),
        constraints: joint.positions.clone(),
        max_error: f64::from(solver.max_error),
        bending_rows,
        scale,
        initial_bending: 0.,
        min_bending_reduction: params.min_bending_reduction,
    };
    check.initial_bending = bending(&check, source)?;
    // Work in a local binary64 chart to avoid cancellation at authored world placement.
    let origin = source.vertices[&ids[0]];
    let rest = source
        .vertices
        .iter()
        .map(|(&v, &p)| (v, sub(p, origin).map(|x| x / scale)))
        .collect::<BTreeMap<_, _>>();
    let targets = joint
        .positions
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
            "precise fairing arithmetic feasibility reserve exceeds convergence budget",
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
    let mut iterations = 0;
    let mut residual = f64::INFINITY;
    for i in 1..=solver.iterations {
        for &v in &free {
            points.insert(v, system.target(v, &points));
        }
        residual = free
            .iter()
            .map(|&v| norm(sub(system.target(v, &points), points[&v])))
            .fold(0., f64::max);
        iterations = i;
        if residual <= f64::from(solver.tolerance) * 0.5 {
            break;
        }
    }
    if residual > f64::from(solver.tolerance) * 0.5 {
        return Err(unsupported("precise fairing did not converge"));
    }
    let positions = free
        .iter()
        .map(|v| {
            (
                *v,
                std::array::from_fn(|k| origin[k] + scale * points[v][k]),
            )
        })
        .collect::<BTreeMap<_, _>>();
    if positions
        .iter()
        .any(|(v, p)| norm(sub(*p, source.vertices[v])) > radius)
    {
        return Err(unsupported(
            "precise fairing canonical iterate exceeds authored max_displacement",
        ));
    }
    let mut plan =
        super::deformation::build_plan(source, faces, pins, &positions, radius, radius, scale)?;
    plan.output_roles.insert("patch".into(), faces.to_vec());
    plan.vertex_roles
        .insert("interior".into(), interior.iter().copied().collect());
    plan.geometry_checks
        .push(PreciseGeometryCheckV1::ConstrainedFairing {
            check: Box::new(check.clone()),
        });
    let out = execute_reference(&plan)?;
    let decoded_projected_residual = decoded_residual(&check, &out)?;
    if free
        .iter()
        .any(|v| norm(sub(out.vertices[v], source.vertices[v])) > radius)
    {
        return Err(unsupported(
            "precise fairing decoded iterate exceeds authored max_displacement",
        ));
    }
    let errors = evaluate_samples(
        &out,
        &joint
            .positions
            .iter()
            .map(|c| c.sample.clone())
            .collect::<Vec<_>>(),
    )?
    .iter()
    .zip(&joint.positions)
    .map(|(p, c)| norm(sub(*p, c.target)))
    .collect::<Vec<_>>();
    let rms = (errors.iter().map(|x| x * x).sum::<f64>() / errors.len() as f64).sqrt();
    let max = errors.iter().copied().fold(0., f64::max);
    let initial_errors = evaluate_samples(
        source,
        &joint
            .positions
            .iter()
            .map(|c| c.sample.clone())
            .collect::<Vec<_>>(),
    )?
    .iter()
    .zip(&joint.positions)
    .map(|(p, c)| dot(sub(*p, c.target), sub(*p, c.target)))
    .sum::<f64>()
        / errors.len() as f64
        / scale.powi(2);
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
    if !objective.is_finite() || objective > initial_objective {
        return Err(unsupported(
            "precise fairing represented objective did not improve",
        ));
    }
    let quantization = positions
        .iter()
        .map(|(v, p)| norm(sub(out.vertices[v], *p)))
        .fold(0., f64::max);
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
                position_max_error: max,
                normal_max_angle_radians: 0.,
                tangent_max_angle_radians: 0.,
                center_max_error: 0.,
                corner_target_max_error: 0.,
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
    fn fixture() -> PreciseMeshV1 {
        let legacy = crate::evaluate_reference(
            &crate::plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Plane { size: [4.; 2] }),
            )
            .unwrap(),
        )
        .unwrap();
        let mut mesh = PreciseMeshV1::from(&legacy);
        for _ in 0..2 {
            let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
            mesh = execute_reference(&super::super::subdivision::build(&mesh, &faces).unwrap())
                .unwrap();
        }
        let center = *mesh
            .vertices
            .iter()
            .min_by(|a, b| {
                let d = |p: &[f64; 3]| p[0] * p[0] + p[1] * p[1];
                d(a.1).total_cmp(&d(b.1))
            })
            .unwrap()
            .0;
        mesh.vertices.get_mut(&center).unwrap()[2] = 0.2;
        for p in mesh.vertices.values_mut() {
            p[0] += 1000.000000000123;
        }
        mesh
    }
    fn parameters(mesh: &PreciseMeshV1) -> FairParams {
        let sample = surface::Sample {
            face: *mesh.faces.keys().next().unwrap(),
            corner: 0,
            triangle: 0,
            barycentric: [0.2, 0.3, 0.5],
        };
        let mut target = evaluate_samples(mesh, std::slice::from_ref(&sample)).unwrap()[0];
        target[0] += 1e-10;
        FairParams {
            constraints: crate::subdivision_constraint::JointFitParams {
                positions: vec![crate::subdivision_constraint::Position { sample, target }],
                frames: vec![],
                views: vec![],
                max_angle_radians: 0.1,
                solver: surface::Params {
                    regularization: 0.01,
                    iterations: 256,
                    tolerance: 1e-5,
                    max_displacement: 0.5,
                    max_error: 0.2,
                },
            },
            bending_weight: 1.,
            min_bending_reduction: 0.,
        }
    }
    #[test]
    fn binary64_targets_and_fixed_fields_survive_decoded_fairing() {
        let mesh = fixture();
        let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
        let params = parameters(&mesh);
        assert_ne!(
            params.constraints.positions[0].target[0],
            f64::from(params.constraints.positions[0].target[0] as f32)
        );
        let (plan, report) = build_with_report(&mesh, &faces, &[], &params).unwrap();
        let out = execute_reference(&plan).unwrap();
        assert!(report.bending < report.initial_bending);
        assert_eq!(out.faces, mesh.faces);
        assert_eq!(out.edges, mesh.edges);
        assert_eq!(out.game_attributes, mesh.game_attributes);
        let check = plan
            .geometry_checks
            .iter()
            .find_map(|c| {
                if let PreciseGeometryCheckV1::ConstrainedFairing { check } = c {
                    Some(check)
                } else {
                    None
                }
            })
            .unwrap();
        assert_eq!(check.constraints, params.constraints.positions);
        let restored: PreciseOperationPlanV1 =
            serde_json::from_str(&serde_json::to_string(&plan).unwrap()).unwrap();
        assert_eq!(execute_reference(&restored).unwrap(), out);
        let mut damaged = out.clone();
        let v = *check.bending_rows[0].keys().next().unwrap();
        damaged.vertices.get_mut(&v).unwrap()[2] += 100.;
        assert!(validate_check(check, &damaged).is_err());
    }
    #[test]
    fn decoded_constraint_guard_rejects_sub_recipe_budget_error() {
        let mesh = fixture();
        let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
        let (plan, _) = build_with_report(&mesh, &faces, &[], &parameters(&mesh)).unwrap();
        let out = execute_reference(&plan).unwrap();
        let mut check = plan
            .geometry_checks
            .iter()
            .find_map(|c| {
                if let PreciseGeometryCheckV1::ConstrainedFairing { check } = c {
                    Some(check.clone())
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
        check.max_error = f64::from(threshold);
        validate_check(&check, &out).unwrap();
        let row = sample_masks(&out, &check.constraints[0].sample).unwrap();
        let recipe = plan
            .positions
            .iter()
            .find(|r| {
                row.iter()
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
        for (k, component) in direction.iter().enumerate() {
            damaged.vertices.get_mut(&recipe.vertex).unwrap()[k] += delta * component;
        }
        assert!(
            norm(sub(
                damaged.vertices[&recipe.vertex],
                out.vertices[&recipe.vertex]
            )) < recipe.max_error
        );
        let actual = evaluate_samples(&damaged, &[check.constraints[0].sample.clone()]).unwrap()[0];
        assert!(norm(sub(actual, check.constraints[0].target)) > check.max_error);
        assert!(validate_check(&check, &damaged).is_err());
    }
    #[test]
    fn persisted_metadata_fields_and_fixed_signed_zero_are_guarded() {
        let mesh = fixture();
        let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
        let (plan, _) = build_with_report(&mesh, &faces, &[], &parameters(&mesh)).unwrap();
        let out = execute_reference(&plan).unwrap();
        let check = plan
            .geometry_checks
            .iter()
            .find_map(|c| {
                if let PreciseGeometryCheckV1::ConstrainedFairing { check } = c {
                    Some(check)
                } else {
                    None
                }
            })
            .unwrap();
        for index in 0..5 {
            let mut altered = check.clone();
            match index {
                0 => altered.solver.regularization = 2.,
                1 => altered.solver.tolerance = 2.,
                2 => altered.solver.iterations = 257,
                3 => altered.solver.max_displacement = 1e7,
                _ => altered.bending_weight = 1e7,
            }
            assert!(validate_check(&altered, &out).is_err());
        }
        let mut altered = out.clone();
        altered
            .game_attributes
            .uv1
            .insert(faces[0], altered.faces[&faces[0]].corner_uvs.clone());
        assert!(validate_check(check, &altered).is_err());
        let mut altered = out.clone();
        let boundary = plan.vertex_roles["boundary"]
            .iter()
            .find(|v| mesh.vertices[*v][2].to_bits() == 0)
            .unwrap();
        altered.vertices.get_mut(boundary).unwrap()[2] = -0.;
        assert!(validate_check(check, &altered).is_err());
    }
    #[test]
    fn inconsistent_error_metadata_and_forged_motion_audit_reject() {
        let mesh = fixture();
        let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
        let (plan, _) = build_with_report(&mesh, &faces, &[], &parameters(&mesh)).unwrap();
        let out = execute_reference(&plan).unwrap();
        let check = plan
            .geometry_checks
            .iter()
            .find_map(|c| {
                if let PreciseGeometryCheckV1::ConstrainedFairing { check } = c {
                    Some(check)
                } else {
                    None
                }
            })
            .unwrap();
        let mut altered = check.clone();
        altered.max_error *= 2.;
        assert!(validate_check(&altered, &out).is_err());
        let mut forged = plan.clone();
        forged.audit.as_mut().unwrap().max_motion = 100.;
        for geometry in &mut forged.geometry_checks {
            if let PreciseGeometryCheckV1::ConstrainedFairing { check } = geometry {
                check.solver.max_displacement = 1e-6;
            }
        }
        assert!(validate_plan(&forged).is_err());
    }
    #[test]
    fn active_displacement_ball_has_decodable_feasible_translated_iterate() {
        let mesh = fixture();
        let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
        let center = *mesh
            .vertices
            .iter()
            .max_by(|a, b| a.1[2].total_cmp(&b.1[2]))
            .unwrap()
            .0;
        let (&face, q) = mesh
            .faces
            .iter()
            .find(|(_, q)| q.vertices.contains(&center))
            .unwrap();
        let mut params = parameters(&mesh);
        let sample = surface::Sample {
            face,
            corner: q.vertices.iter().position(|v| *v == center).unwrap() as u32,
            triangle: 0,
            barycentric: [1., 0., 0.],
        };
        let mut target = evaluate_samples(&mesh, std::slice::from_ref(&sample)).unwrap()[0];
        target[2] = 0.;
        params.constraints.positions =
            vec![crate::subdivision_constraint::Position { sample, target }];
        // Make finite bending dominate the positional penalty: the target asks to
        // flatten the hump, while the active displacement ball limits that descent.
        params.bending_weight = 1000.;
        params.constraints.solver.max_displacement = 0.01;
        let radius = f64::from(params.constraints.solver.max_displacement);
        let (plan, report) = build_with_report(&mesh, &faces, &[], &params).unwrap();
        let out = execute_reference(&plan).unwrap();
        assert!(report.fit.solver.max_displacement > radius * 0.99);
        assert!(
            report.fit.solver.projected_residual <= f64::from(params.constraints.solver.tolerance)
        );
        for recipe in &plan.positions {
            assert!(norm(sub(recipe.target, mesh.vertices[&recipe.vertex])) <= radius);
            assert!(
                norm(sub(
                    out.vertices[&recipe.vertex],
                    mesh.vertices[&recipe.vertex]
                )) <= radius
            );
        }
    }
    #[test]
    fn persisted_bending_rows_decode_lossless_ids_and_reject_duplicate_keys() {
        let text = r#"[{"9007199254740993":1.0}]"#;
        let rows = deserialize_bending_rows(&mut serde_json::Deserializer::from_str(text)).unwrap();
        assert_eq!(rows[0].keys().next(), Some(&VertexId(9007199254740993)));
        let duplicate = r#"[{"10":1.0,"10":2.0}]"#;
        assert!(
            deserialize_bending_rows(&mut serde_json::Deserializer::from_str(duplicate)).is_err()
        );
    }
    #[test]
    fn impossible_authored_target_rejects_without_source_mutation() {
        let mesh = fixture();
        let original = mesh.clone();
        let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
        let mut params = parameters(&mesh);
        params.constraints.positions[0].target[2] += 10.;
        params.constraints.solver.max_error = 1e-6;
        assert!(build_with_report(&mesh, &faces, &[], &params).is_err());
        assert_eq!(mesh, original);
    }
}
