//! Bounded uniform-weight, vertex-spokes local/global ARAP deformation.
use super::*;

type Point = [f64; 3];
type Matrix = [[f64; 3]; 3];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Handle {
    pub vertices: Vec<VertexId>,
    pub center: [f32; 3],
    pub matrix: [[f32; 3]; 3],
    pub offset: [f32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub iterations: u32,
    /// Maximum local/global displacement divided by the active cage extent.
    pub tolerance: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub iterations: u32,
    pub converged: bool,
    /// Directed vertex-spokes energy in squared world units (uniform weight 1).
    pub initial_energy: f64,
    pub energy: f64,
    /// Last maximum free-vertex displacement divided by the active extent.
    pub max_step: f64,
    /// Global equation residual divided by extent and degree; volume operations
    /// use the frozen-rotation constrained KKT residual.
    pub linear_residual: f64,
    /// Final ARAP gradient divided by four times the vertex degree and extent.
    pub stationarity_residual: f64,
    /// Energy recomputed from the final f32 positions and their best rotations.
    pub represented_energy: f64,
    pub represented_stationarity_residual: f64,
}

/// Explicit complete closed connected components whose initial signed volumes are preserved.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VolumeParams {
    pub iterations: u32,
    pub tolerance: f32,
    pub volume_tolerance: f32,
    pub components: Vec<Vec<VertexId>>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ComponentVolumeReport {
    pub vertices: Vec<VertexId>,
    pub initial_volume: f64,
    pub volume: f64,
    pub represented_volume: f64,
    pub relative_error: f64,
    pub represented_relative_error: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VolumeReport {
    /// Stationarity fields measure the constrained KKT residual for this operation.
    pub arap: Report,
    pub components: Vec<ComponentVolumeReport>,
}
pub fn build_volume(
    source: &PolyMesh,
    vertices: &[VertexId],
    pins: &[VertexId],
    handles: &[Handle],
    params: &VolumeParams,
) -> Result<OperationPlan, ModelError> {
    Ok(build_volume_with_report(source, vertices, pins, handles, params)?.0)
}
pub fn inspect_volume_arap(
    source: &PolyMesh,
    vertices: &[VertexId],
    pins: &[VertexId],
    handles: &[Handle],
    params: &VolumeParams,
) -> Result<VolumeReport, ModelError> {
    Ok(build_volume_with_report(source, vertices, pins, handles, params)?.1)
}
pub fn build_volume_with_report(
    source: &PolyMesh,
    vertices: &[VertexId],
    pins: &[VertexId],
    handles: &[Handle],
    params: &VolumeParams,
) -> Result<(OperationPlan, VolumeReport), ModelError> {
    if !params.volume_tolerance.is_finite()
        || !(1e-7..=1e-3).contains(&params.volume_tolerance)
        || params.components.is_empty()
        || params.components.len() > 32
    {
        return Err(invalid(
            "volume ARAP requires 1..32 explicit components and relative volume tolerance in 1e-7..1e-3",
        ));
    }
    let (plan, arap, components) = build_internal(
        source,
        vertices,
        pins,
        handles,
        &Params {
            iterations: params.iterations,
            tolerance: params.tolerance,
        },
        Some(params),
        None,
    )?;
    Ok((plan, VolumeReport { arap, components }))
}
struct VolumeConstraint {
    vertices: Vec<usize>,
    triangles: Vec<[usize; 3]>,
    origin: Point,
    target: f64,
}
impl VolumeConstraint {
    fn value(&self, q: &[Point]) -> f64 {
        self.triangles
            .iter()
            .map(|&[a, b, c]| {
                dot(
                    sub(q[a], self.origin),
                    cross(sub(q[b], self.origin), sub(q[c], self.origin)),
                ) / 6.
            })
            .sum()
    }
    fn gradient(&self, q: &[Point], free: &[usize]) -> Vec<Point> {
        let mut all = vec![[0.; 3]; q.len()];
        for &[a, b, c] in &self.triangles {
            let [p, r, s] = [a, b, c].map(|i| sub(q[i], self.origin));
            for (i, g) in [(a, cross(r, s)), (b, cross(s, p)), (c, cross(p, r))] {
                all[i] = add(all[i], mul(g, 1. / 6.));
            }
        }
        free.iter().map(|&i| all[i]).collect()
    }
}
fn factored_solve(lower: &[Vec<f64>], rhs: &[Point]) -> Vec<Point> {
    let n = rhs.len();
    let mut solution = rhs.to_vec();
    for i in 0..n {
        let correction = (0..i).fold([0.; 3], |acc, j| add(acc, mul(solution[j], lower[i][j])));
        solution[i] = mul(sub(solution[i], correction), 1. / lower[i][i]);
    }
    for i in (0..n).rev() {
        let correction = (i + 1..n).fold([0.; 3], |acc, j| add(acc, mul(solution[j], lower[j][i])));
        solution[i] = mul(sub(solution[i], correction), 1. / lower[i][i]);
    }
    solution
}
fn constrained_stationarity(
    rest: &[Point],
    q: &[Point],
    graph: &[Vec<usize>],
    r: &[Matrix],
    free: &[usize],
    constraints: &[VolumeConstraint],
) -> f64 {
    let mut residual: Vec<Point> = free
        .iter()
        .map(|&i| equation_residual(rest, q, graph, r, i))
        .collect();
    for c in constraints {
        let g = c.gradient(q, free);
        let denominator: f64 = g.iter().map(|v| dot(*v, *v)).sum();
        if denominator > 1e-28 {
            let lambda = residual
                .iter()
                .zip(&g)
                .map(|(&a, &b)| dot(a, b))
                .sum::<f64>()
                / denominator;
            for (v, &gradient) in residual.iter_mut().zip(&g) {
                *v = sub(*v, mul(gradient, lambda));
            }
        }
    }
    residual
        .iter()
        .zip(free)
        .map(|(&v, &i)| norm(v) / graph[i].len() as f64)
        .fold(0., f64::max)
}
// Sequential linearized equality solves use the same Laplacian metric as the
// ARAP global step. Every correction acts only on free vertices; it is not scaling.
fn constrained_global(
    q: &[Point],
    unconstrained: &[Point],
    free: &[usize],
    lower: &[Vec<f64>],
    constraints: &[VolumeConstraint],
) -> Result<Vec<Point>, ModelError> {
    let mut x = q.to_vec();
    for _ in 0..64 {
        let mut candidate = unconstrained.to_vec();
        for c in constraints {
            let error = c.value(&x) - c.target;
            let g = c.gradient(&x, free);
            let z = factored_solve(lower, &g);
            let denominator: f64 = g.iter().zip(&z).map(|(&a, &b)| dot(a, b)).sum();
            if !denominator.is_finite() || denominator <= 1e-28 {
                if error.abs() <= c.target.abs() * 1e-10 {
                    continue;
                }
                return Err(unsupported(
                    "volume ARAP hard constraints are infeasible or volume gradient is singular",
                ));
            }
            let linear_error = error
                + free
                    .iter()
                    .enumerate()
                    .map(|(k, &i)| dot(g[k], sub(unconstrained[i], x[i])))
                    .sum::<f64>();
            let lambda = linear_error / denominator;
            for (k, &i) in free.iter().enumerate() {
                candidate[i] = sub(candidate[i], mul(z[k], lambda));
            }
        }
        let step = free
            .iter()
            .map(|&i| norm(sub(candidate[i], x[i])))
            .fold(0., f64::max);
        if !step.is_finite() || step > 1e6 {
            return Err(unsupported(
                "volume ARAP nonlinear global solve exceeded conditioning bound",
            ));
        }
        x = candidate;
        if step <= 1e-10
            && constraints
                .iter()
                .all(|c| (c.value(&x) - c.target).abs() <= c.target.abs() * 1e-10)
        {
            return Ok(x);
        }
    }
    Err(unsupported(
        "volume ARAP nonlinear global solve exhausted 64 iterations; constraints may be infeasible",
    ))
}

fn add(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] + b[i])
}
fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}
fn mul(a: Point, s: f64) -> Point {
    a.map(|v| v * s)
}
fn dot(a: Point, b: Point) -> f64 {
    a.into_iter().zip(b).map(|(x, y)| x * y).sum()
}
fn norm(a: Point) -> f64 {
    dot(a, a).sqrt()
}
fn triangle_feature(points: [Point; 3]) -> f64 {
    let area = norm(cross(sub(points[1], points[0]), sub(points[2], points[0])));
    let mut local = f64::INFINITY;
    for k in 0..3 {
        let edge = norm(sub(points[k], points[(k + 1) % 3]));
        local = local.min(edge).min(area / edge);
    }
    local
}
fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn transform(m: Matrix, p: Point) -> Point {
    m.map(|row| dot(row, p))
}
fn determinant(m: Matrix) -> f64 {
    dot(m[0], cross(m[1], m[2]))
}

// Horn's quaternion form of the proper-rotation Procrustes problem. A bounded
// cyclic Jacobi eigensolver avoids power iteration's failure at 180 degrees.
fn rotation(pairs: impl IntoIterator<Item = (Point, Point)>) -> Result<Matrix, ModelError> {
    let mut s = [[0.; 3]; 3];
    for (p, q) in pairs {
        for i in 0..3 {
            for (j, &qj) in q.iter().enumerate() {
                s[i][j] += p[i] * qj;
            }
        }
    }
    let magnitude = s.iter().flatten().map(|x| x.abs()).fold(0., f64::max);
    if !magnitude.is_finite() || magnitude <= 1e-24 {
        return Err(unsupported("ARAP local rotation has singular covariance"));
    }
    for row in &mut s {
        for x in row {
            *x /= magnitude;
        }
    }
    let trace = s[0][0] + s[1][1] + s[2][2];
    let mut a = [
        [
            trace,
            s[1][2] - s[2][1],
            s[2][0] - s[0][2],
            s[0][1] - s[1][0],
        ],
        [
            s[1][2] - s[2][1],
            s[0][0] - s[1][1] - s[2][2],
            s[0][1] + s[1][0],
            s[0][2] + s[2][0],
        ],
        [
            s[2][0] - s[0][2],
            s[0][1] + s[1][0],
            -s[0][0] + s[1][1] - s[2][2],
            s[1][2] + s[2][1],
        ],
        [
            s[0][1] - s[1][0],
            s[0][2] + s[2][0],
            s[1][2] + s[2][1],
            -s[0][0] - s[1][1] + s[2][2],
        ],
    ];
    let mut v = [[0.; 4]; 4];
    for (i, row) in v.iter_mut().enumerate() {
        row[i] = 1.;
    }
    for _ in 0..32 {
        let mut off = 0f64;
        for i in 0..4 {
            for j in i + 1..4 {
                off = off.max(a[i][j].abs());
                if a[i][j].abs() < 1e-15 {
                    continue;
                }
                let tau = (a[j][j] - a[i][i]) / (2. * a[i][j]);
                let t = if tau >= 0. { 1. } else { -1. } / (tau.abs() + (1. + tau * tau).sqrt());
                let c = 1. / (1. + t * t).sqrt();
                let sn = t * c;
                let old = a[i][j];
                a[i][i] -= t * old;
                a[j][j] += t * old;
                a[i][j] = 0.;
                a[j][i] = 0.;
                for k in 0..4 {
                    if k != i && k != j {
                        let ai = a[k][i];
                        let aj = a[k][j];
                        a[k][i] = c * ai - sn * aj;
                        a[i][k] = a[k][i];
                        a[k][j] = sn * ai + c * aj;
                        a[j][k] = a[k][j];
                    }
                    let vi = v[k][i];
                    let vj = v[k][j];
                    v[k][i] = c * vi - sn * vj;
                    v[k][j] = sn * vi + c * vj;
                }
            }
        }
        if off < 1e-14 {
            break;
        }
    }
    if (0..4).any(|i| (i + 1..4).any(|j| a[i][j].abs() > 1e-12)) {
        return Err(unsupported(
            "ARAP local eigensolve exhausted its bounded sweeps",
        ));
    }
    let mut order = [0, 1, 2, 3];
    order.sort_by(|&i, &j| a[j][j].total_cmp(&a[i][i]).then(i.cmp(&j)));
    if a[order[0]][order[0]] - a[order[1]][order[1]] <= 1e-12 {
        return Err(unsupported("ARAP local rotation is rotationally ambiguous"));
    }
    let [w, x, y, z] = std::array::from_fn(|i| v[i][order[0]]);
    let r = [
        [
            1. - 2. * (y * y + z * z),
            2. * (x * y - z * w),
            2. * (x * z + y * w),
        ],
        [
            2. * (x * y + z * w),
            1. - 2. * (x * x + z * z),
            2. * (y * z - x * w),
        ],
        [
            2. * (x * z - y * w),
            2. * (y * z + x * w),
            1. - 2. * (x * x + y * y),
        ],
    ];
    if (determinant(r) - 1.).abs() > 1e-10 {
        return Err(unsupported("ARAP proper-rotation solve failed"));
    }
    Ok(r)
}

fn noncollinear(points: &[Point]) -> bool {
    let a = points[0];
    let b = points
        .iter()
        .copied()
        .max_by(|p, q| norm(sub(*p, a)).total_cmp(&norm(sub(*q, a))))
        .unwrap();
    let edge = sub(b, a);
    let d = norm(edge);
    d > 1e-12
        && points
            .iter()
            .any(|&c| norm(cross(edge, sub(c, a))) > d * d * 1e-8)
}

fn rotations(rest: &[Point], q: &[Point], graph: &[Vec<usize>]) -> Result<Vec<Matrix>, ModelError> {
    graph
        .iter()
        .enumerate()
        .map(|(i, neighbors)| {
            rotation(
                neighbors
                    .iter()
                    .map(|&j| (sub(rest[i], rest[j]), sub(q[i], q[j]))),
            )
        })
        .collect()
}
fn energy(rest: &[Point], q: &[Point], graph: &[Vec<usize>], rotations: &[Matrix]) -> f64 {
    graph
        .iter()
        .enumerate()
        .map(|(i, neighbors)| {
            neighbors
                .iter()
                .map(|&j| {
                    let error = sub(
                        sub(q[i], q[j]),
                        transform(rotations[i], sub(rest[i], rest[j])),
                    );
                    dot(error, error)
                })
                .sum::<f64>()
        })
        .sum()
}
fn equation_residual(
    rest: &[Point],
    q: &[Point],
    graph: &[Vec<usize>],
    rotations: &[Matrix],
    i: usize,
) -> Point {
    graph[i].iter().fold([0.; 3], |acc, &j| {
        let edge = sub(rest[i], rest[j]);
        add(
            acc,
            sub(
                sub(q[i], q[j]),
                mul(
                    add(transform(rotations[i], edge), transform(rotations[j], edge)),
                    0.5,
                ),
            ),
        )
    })
}
fn stationarity(
    rest: &[Point],
    q: &[Point],
    graph: &[Vec<usize>],
    rotations: &[Matrix],
    free: &[usize],
) -> f64 {
    free.iter()
        .map(|&i| {
            let residual = equation_residual(rest, q, graph, rotations, i);
            norm(residual) / graph[i].len() as f64
        })
        .fold(0., f64::max)
}

/// Position-only planning; all entity inputs are revision-scoped. Unselected
/// vertices in touched connected components remain hard fixed.
pub fn build(
    source: &PolyMesh,
    vertices: &[VertexId],
    pins: &[VertexId],
    handles: &[Handle],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    build_with_report(source, vertices, pins, handles, params).map(|(p, _)| p)
}

pub fn build_with_report(
    source: &PolyMesh,
    vertices: &[VertexId],
    pins: &[VertexId],
    handles: &[Handle],
    params: &Params,
) -> Result<(OperationPlan, Report), ModelError> {
    build_internal(source, vertices, pins, handles, params, None, None).map(|(p, r, _)| (p, r))
}
/// Internal adapter for already audited authored position constraints. It shares
/// every numerical, represented-feature and final-candidate audit with ARAP.
pub(crate) fn build_targets(
    source: &PolyMesh,
    vertices: &[VertexId],
    pins: &[VertexId],
    targets: &BTreeMap<VertexId, Point>,
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    build_internal(source, vertices, pins, &[], params, None, Some(targets)).map(|(p, _, _)| p)
}
#[allow(clippy::too_many_arguments)]
fn build_internal(
    source: &PolyMesh,
    vertices: &[VertexId],
    pins: &[VertexId],
    handles: &[Handle],
    params: &Params,
    volume_params: Option<&VolumeParams>,
    position_targets: Option<&BTreeMap<VertexId, Point>>,
) -> Result<(OperationPlan, Report, Vec<ComponentVolumeReport>), ModelError> {
    if source.vertices.len() > 4096 || source.edges.len() > 8192 || source.faces.len() > 4096 {
        return Err(unsupported(
            "ARAP source exceeds 4096 vertices, 8192 edges or 4096 faces",
        ));
    }
    if !(1..=256).contains(&params.iterations)
        || !params.tolerance.is_finite()
        || !(1e-7..=1e-2).contains(&params.tolerance)
    {
        return Err(invalid(
            "ARAP requires 1..256 iterations and finite relative tolerance in 1e-7..1e-2",
        ));
    }
    let selected: BTreeSet<_> = vertices.iter().copied().collect();
    if selected.is_empty()
        || vertices.len() > 4096
        || selected.len() != vertices.len()
        || selected.iter().any(|v| !source.vertices.contains_key(v))
    {
        return Err(invalid(
            "ARAP requires 1..4096 distinct live selected vertices",
        ));
    }
    boundary_extrude::source_budget(source)?;
    let ids: Vec<_> = source.vertices.keys().copied().collect();
    let index: BTreeMap<_, _> = ids.iter().enumerate().map(|(i, &id)| (id, i)).collect();
    let mut edges = BTreeSet::new();
    for face in source.faces.values() {
        if face.vertices.iter().any(|v| selected.contains(v))
            && (!face.hole_starts.is_empty()
                || (face.vertices.len() != 3
                    && (face.vertices.len() != 4 || face.quad_diagonal.is_none())))
        {
            return Err(unsupported(
                "ARAP affected faces require triangles or explicit-diagonal quads without holes",
            ));
        }
        for tri in face_triangles(source, face)? {
            let t = tri.map(|k| index[&face.vertices[k]]);
            for k in 0..3 {
                let a = t[k];
                let b = t[(k + 1) % 3];
                edges.insert((a.min(b), a.max(b)));
            }
        }
    }
    if edges.len() > 16384 {
        return Err(unsupported("ARAP triangulated graph exceeds 16384 edges"));
    }
    let mut graph = vec![vec![]; ids.len()];
    for &(a, b) in &edges {
        graph[a].push(b);
        graph[b].push(a);
    }
    if selected.iter().any(|v| graph[index[v]].is_empty()) {
        return Err(unsupported("ARAP cannot select unused vertices"));
    }
    let mut active = BTreeSet::new();
    let mut components = vec![];
    for &v in &selected {
        let seed = index[&v];
        if active.contains(&seed) {
            continue;
        }
        let mut component = vec![];
        let mut todo = vec![seed];
        active.insert(seed);
        while let Some(i) = todo.pop() {
            component.push(i);
            for &j in &graph[i] {
                if active.insert(j) {
                    todo.push(j);
                }
            }
        }
        component.sort_unstable();
        components.push(component);
    }
    // Remove untouched components from the numerical problem without changing
    // their positions or imposing topology restrictions on their faces.
    let support: Vec<_> = active.iter().copied().collect();
    let remap: BTreeMap<_, _> = support.iter().enumerate().map(|(i, &j)| (j, i)).collect();
    let ids: Vec<_> = support.iter().map(|&i| ids[i]).collect();
    let graph: Vec<Vec<usize>> = support
        .iter()
        .map(|&i| graph[i].iter().map(|j| remap[j]).collect())
        .collect();
    let components: Vec<Vec<usize>> = components
        .into_iter()
        .map(|c| c.into_iter().map(|i| remap[&i]).collect())
        .collect();
    let index: BTreeMap<_, _> = ids.iter().enumerate().map(|(i, &v)| (v, i)).collect();
    let mut targets: BTreeMap<usize, Point> = ids
        .iter()
        .enumerate()
        .filter_map(|(i, v)| {
            (!selected.contains(v)).then_some((i, source.vertices[v].map(f64::from)))
        })
        .collect();
    let mut pinned = BTreeSet::new();
    if pins.len() > selected.len() {
        return Err(invalid("ARAP pin budget exceeded"));
    }
    for &v in pins {
        if !selected.contains(&v) || !pinned.insert(v) {
            return Err(invalid("ARAP pins must be distinct selected vertices"));
        }
        targets.insert(index[&v], source.vertices[&v].map(f64::from));
    }
    if (handles.is_empty() && position_targets.is_none()) || handles.len() > 256 {
        return Err(invalid(
            "ARAP requires 1..256 nonempty disjoint handle groups",
        ));
    }
    let mut handled = BTreeSet::new();
    for handle in handles {
        if handle.vertices.is_empty()
            || handle.vertices.len() > selected.len()
            || handle
                .center
                .iter()
                .chain(handle.offset.iter())
                .chain(handle.matrix.iter().flatten())
                .any(|v| !v.is_finite())
        {
            return Err(invalid(
                "ARAP handles require nonempty selected vertices and finite affine controls",
            ));
        }
        let matrix = handle.matrix.map(|r| r.map(f64::from));
        let bound = matrix.iter().flatten().map(|v| v.abs()).fold(0., f64::max);
        if bound > 1e4 || bound == 0. || determinant(matrix) <= bound.powi(3) * 1e-10 {
            return Err(unsupported(
                "ARAP handle matrices require bounded, nonsingular orientation-preserving transforms",
            ));
        }
        for &v in &handle.vertices {
            if !selected.contains(&v) || pinned.contains(&v) || !handled.insert(v) {
                return Err(invalid(
                    "ARAP handles overlap pins or other handles, or contain unselected vertices",
                ));
            }
            let center = handle.center.map(f64::from);
            let point = add(
                add(
                    center,
                    transform(matrix, sub(source.vertices[&v].map(f64::from), center)),
                ),
                handle.offset.map(f64::from),
            );
            targets.insert(index[&v], point);
        }
    }
    if let Some(positions) = position_targets {
        if (positions.is_empty() && pinned.is_empty()) || positions.len() > 256 {
            return Err(invalid(
                "ARAP authored constraints require pins or at most 256 targets",
            ));
        }
        for (&v, &point) in positions {
            if !selected.contains(&v)
                || pinned.contains(&v)
                || !handled.insert(v)
                || point.iter().any(|x| !x.is_finite())
            {
                return Err(invalid(
                    "ARAP authored targets must be finite, selected and disjoint from pins",
                ));
            }
            targets.insert(index[&v], point);
        }
    }
    let free: Vec<_> = (0..ids.len())
        .filter(|i| !targets.contains_key(i))
        .collect();
    if free.len() > 512 {
        return Err(unsupported("ARAP exceeds 512 free vertices"));
    }
    let origin = source.vertices[&ids[0]].map(f64::from);
    let mut rest: Vec<_> = ids
        .iter()
        .map(|v| sub(source.vertices[v].map(f64::from), origin))
        .collect();
    let extent = rest.iter().map(|p| norm(*p)).fold(0., f64::max);
    if !extent.is_finite() || extent <= 0. {
        return Err(unsupported("ARAP requires nonzero finite cage extent"));
    }
    for p in &mut rest {
        *p = mul(*p, 1. / extent);
    }
    let mut volume_constraints = vec![];
    if let Some(vp) = volume_params {
        let mut covered = BTreeSet::new();
        for group in &vp.components {
            let set: BTreeSet<_> = group.iter().copied().collect();
            if group.is_empty()
                || group.len() > 4096
                || set.len() != group.len()
                || group.iter().any(|v| !index.contains_key(v))
            {
                return Err(invalid(
                    "volume ARAP component requires distinct live vertices in touched components",
                ));
            }
            let local: BTreeSet<_> = group.iter().map(|v| index[v]).collect();
            if !components
                .iter()
                .any(|c| c.iter().copied().collect::<BTreeSet<_>>() == local)
                || local.iter().any(|i| !covered.insert(*i))
            {
                return Err(unsupported(
                    "volume ARAP groups must be disjoint complete touched connected components",
                ));
            }
            let mut triangles = vec![];
            let mut incidence = BTreeMap::<(usize, usize), (usize, i32)>::new();
            for f in source
                .faces
                .values()
                .filter(|f| f.vertices.iter().any(|v| set.contains(v)))
            {
                for t in face_triangles(source, f)? {
                    let t = t.map(|k| index[&f.vertices[k]]);
                    for k in 0..3 {
                        let a = t[k];
                        let b = t[(k + 1) % 3];
                        let entry = incidence.entry((a.min(b), a.max(b))).or_default();
                        entry.0 += 1;
                        entry.1 += if a < b { 1 } else { -1 };
                    }
                    triangles.push(t);
                }
            }
            if incidence
                .values()
                .any(|&(count, orientation)| count != 2 || orientation != 0)
            {
                return Err(unsupported(
                    "volume ARAP requires closed consistently oriented components",
                ));
            }
            let origin = mul(
                local.iter().fold([0.; 3], |p, &i| add(p, rest[i])),
                1. / local.len() as f64,
            );
            let mut c = VolumeConstraint {
                vertices: local.into_iter().collect(),
                triangles,
                origin,
                target: 0.,
            };
            c.target = c.value(&rest);
            let size = c
                .vertices
                .iter()
                .map(|&i| norm(sub(rest[i], origin)))
                .fold(0., f64::max);
            if !c.target.is_finite() || c.target.abs() <= size.powi(3) * 1e-10 {
                return Err(unsupported(
                    "volume ARAP requires nonzero well-conditioned signed volume",
                ));
            }
            volume_constraints.push(c);
        }
    }
    let hard_world = targets.clone();
    for target in targets.values_mut() {
        *target = mul(sub(*target, origin), 1. / extent);
        if norm(*target) > 1e8 {
            return Err(unsupported(
                "ARAP target exceeds extent-relative conditioning bound",
            ));
        }
    }
    let mut q = rest.clone();
    for component in &components {
        let fixed: Vec<_> = component
            .iter()
            .copied()
            .filter(|i| targets.contains_key(i))
            .collect();
        let old: Vec<_> = fixed.iter().map(|&i| rest[i]).collect();
        let new: Vec<_> = fixed.iter().map(|i| targets[i]).collect();
        if fixed.len() < 3 || !noncollinear(&old) || !noncollinear(&new) {
            return Err(unsupported(
                "ARAP requires three noncollinear hard constraints per touched component",
            ));
        }
        let a = mul(
            old.iter().copied().fold([0.; 3], add),
            1. / fixed.len() as f64,
        );
        let b = mul(
            new.iter().copied().fold([0.; 3], add),
            1. / fixed.len() as f64,
        );
        let r = rotation(old.iter().zip(&new).map(|(&p, &q)| (sub(p, a), sub(q, b))))?;
        for &i in component {
            q[i] = add(transform(r, sub(rest[i], a)), b);
        }
    }
    for (&i, &target) in &targets {
        q[i] = target;
    }
    let n = free.len();
    let lookup: BTreeMap<_, _> = free.iter().enumerate().map(|(k, &i)| (i, k)).collect();
    let mut lower = vec![vec![0.; n]; n];
    for (k, &i) in free.iter().enumerate() {
        lower[k][k] = graph[i].len() as f64;
        for j in &graph[i] {
            if let Some(&l) = lookup.get(j) {
                lower[k][l] = -1.;
            }
        }
    }
    let mut smallest = f64::INFINITY;
    let mut largest = 0f64;
    for i in 0..n {
        for j in 0..=i {
            let sum = lower[i][j] - (0..j).map(|k| lower[i][k] * lower[j][k]).sum::<f64>();
            if i == j {
                if !sum.is_finite() || sum <= 1e-10 {
                    return Err(unsupported(
                        "ARAP global system is singular or ill-conditioned",
                    ));
                }
                lower[i][j] = sum.sqrt();
                smallest = smallest.min(sum);
                largest = largest.max(sum);
            } else {
                lower[i][j] = sum / lower[j][j];
            }
        }
    }
    if n > 0 && largest / smallest > 1e8 {
        return Err(unsupported("ARAP global factor exceeds conditioning bound"));
    }
    for c in &volume_constraints {
        if !c.vertices.iter().any(|i| lookup.contains_key(i))
            && (c.value(&q) - c.target).abs()
                > c.target.abs() * f64::from(volume_params.unwrap().volume_tolerance)
        {
            return Err(unsupported(
                "volume ARAP all-hard component targets are incompatible with its initial signed volume",
            ));
        }
    }
    let mut r = rotations(&rest, &q, &graph)?;
    let mut report = Report {
        iterations: 0,
        converged: n == 0,
        initial_energy: energy(&rest, &q, &graph, &r) * extent * extent,
        energy: 0.,
        max_step: 0.,
        linear_residual: 0.,
        stationarity_residual: 0.,
        represented_energy: 0.,
        represented_stationarity_residual: 0.,
    };
    for iteration in 0..params.iterations {
        if n == 0 {
            break;
        }
        let rhs: Vec<Point> = free
            .iter()
            .map(|&i| {
                graph[i].iter().fold([0.; 3], |acc, &j| {
                    let edge = sub(rest[i], rest[j]);
                    let rotated = mul(add(transform(r[i], edge), transform(r[j], edge)), 0.5);
                    add(
                        acc,
                        add(rotated, targets.get(&j).copied().unwrap_or([0.; 3])),
                    )
                })
            })
            .collect();
        let mut solution = factored_solve(&lower, &rhs);
        if !volume_constraints.is_empty() {
            let mut unconstrained = q.clone();
            for (k, &i) in free.iter().enumerate() {
                unconstrained[i] = solution[k];
            }
            let constrained =
                constrained_global(&q, &unconstrained, &free, &lower, &volume_constraints)?;
            solution = free.iter().map(|&i| constrained[i]).collect();
        }
        let mut step = 0f64;
        for (k, &i) in free.iter().enumerate() {
            step = step.max(norm(sub(solution[k], q[i])));
            q[i] = solution[k];
        }
        let residual = free
            .iter()
            .enumerate()
            .map(|(k, &i)| {
                let actual = graph[i]
                    .iter()
                    .filter(|j| lookup.contains_key(j))
                    .fold(mul(q[i], graph[i].len() as f64), |v, &j| sub(v, q[j]));
                norm(sub(actual, rhs[k])) / graph[i].len() as f64
            })
            .fold(0., f64::max);
        if !step.is_finite()
            || !residual.is_finite()
            || (volume_constraints.is_empty() && residual > 1e-9)
        {
            return Err(unsupported(
                "ARAP bounded global solve failed residual audit",
            ));
        }
        report.linear_residual = if volume_constraints.is_empty() {
            residual
        } else {
            let kkt = constrained_stationarity(&rest, &q, &graph, &r, &free, &volume_constraints);
            if !kkt.is_finite() || kkt > 1e-8 {
                return Err(unsupported(
                    "volume ARAP nonlinear global solve failed frozen-rotation KKT residual audit",
                ));
            }
            kkt
        };
        r = rotations(&rest, &q, &graph)?;
        report.iterations = iteration + 1;
        report.max_step = step;
        report.stationarity_residual = if volume_constraints.is_empty() {
            stationarity(&rest, &q, &graph, &r, &free)
        } else {
            constrained_stationarity(&rest, &q, &graph, &r, &free, &volume_constraints)
        };
        if step <= f64::from(params.tolerance)
            && report.stationarity_residual <= f64::from(params.tolerance)
        {
            report.converged = true;
            break;
        }
    }
    if !report.converged {
        return Err(unsupported(
            "ARAP local/global iteration budget exhausted before convergence",
        ));
    }
    report.energy = energy(&rest, &q, &graph, &r) * extent * extent;
    if !report.energy.is_finite()
        || (volume_constraints.is_empty()
            && report.energy > report.initial_energy + extent * extent * 1e-9)
    {
        return Err(unsupported("ARAP energy audit failed"));
    }
    let mut mesh = source.clone();
    // Feature-relative f32 audits include triangle altitudes, not merely the
    // component extent. No dot-to-original-normal test: rigid rotations are valid.
    let desired: BTreeMap<_, _> = ids
        .iter()
        .enumerate()
        .map(|(i, &v)| {
            (
                v,
                hard_world
                    .get(&i)
                    .copied()
                    .unwrap_or_else(|| add(origin, mul(q[i], extent))),
            )
        })
        .collect();
    let mut feature: BTreeMap<_, _> = selected.iter().map(|&v| (v, f64::INFINITY)).collect();
    for face in source
        .faces
        .values()
        .filter(|f| f.vertices.iter().any(|v| selected.contains(v)))
    {
        for t in face_triangles(source, face)? {
            let vs = t.map(|k| face.vertices[k]);
            for points in [
                vs.map(|v| source.vertices[&v].map(f64::from)),
                vs.map(|v| desired[&v]),
            ] {
                let local = triangle_feature(points);
                if !local.is_finite() || local <= extent * 1e-10 {
                    return Err(unsupported(
                        "ARAP collapses or ill-conditions a surface feature",
                    ));
                }
                for v in vs {
                    if let Some(f) = feature.get_mut(&v) {
                        *f = f.min(local);
                    }
                }
            }
        }
    }
    for handle in handles {
        let local = handle
            .vertices
            .iter()
            .map(|v| feature[v])
            .fold(f64::INFINITY, f64::min);
        if handle
            .center
            .iter()
            .chain(&handle.offset)
            .any(|&x| f64::from(x).abs() > local * 1e8)
        {
            return Err(unsupported(
                "ARAP affine controls exceed local-feature conditioning bound",
            ));
        }
    }
    let mut moved = vec![];
    for &v in &selected {
        if pinned.contains(&v) {
            continue;
        }
        let position = boundary_extrude::represented(desired[&v], feature[&v])?;
        if position != source.vertices[&v] {
            mesh.vertices.insert(v, position);
            moved.push(v);
        } else if norm(sub(desired[&v], source.vertices[&v].map(f64::from))) > feature[&v] * 1e-10
            && handled.contains(&v)
        {
            return Err(unsupported(
                "ARAP hard handle motion disappears under f32 quantization",
            ));
        }
    }
    for face in source
        .faces
        .values()
        .filter(|f| f.vertices.iter().any(|v| selected.contains(v)))
    {
        for t in face_triangles(source, face)? {
            let vs = t.map(|k| face.vertices[k]);
            let points = vs.map(|v| mesh.vertices[&v].map(f64::from));
            let local = triangle_feature(points);
            if !local.is_finite() || local <= extent * 1e-10 {
                return Err(unsupported(
                    "ARAP represented surface feature collapses or is ill-conditioned",
                ));
            }
            for v in vs {
                if selected.contains(&v)
                    && boundary_extrude::represented(desired[&v], feature[&v].min(local))?
                        != mesh.vertices[&v]
                {
                    return Err(unsupported(
                        "ARAP exceeds final represented-feature precision bound",
                    ));
                }
            }
        }
    }
    let represented: Vec<_> = ids
        .iter()
        .map(|v| mul(sub(mesh.vertices[v].map(f64::from), origin), 1. / extent))
        .collect();
    let represented_rotations = rotations(&rest, &represented, &graph)?;
    report.represented_energy =
        energy(&rest, &represented, &graph, &represented_rotations) * extent * extent;
    report.represented_stationarity_residual = if volume_constraints.is_empty() {
        stationarity(&rest, &represented, &graph, &represented_rotations, &free)
    } else {
        constrained_stationarity(
            &rest,
            &represented,
            &graph,
            &represented_rotations,
            &free,
            &volume_constraints,
        )
    };
    let mut volume_reports = vec![];
    for c in &volume_constraints {
        let actual = c.value(&q);
        let final_value = c.value(&represented);
        let relative_error = (actual - c.target).abs() / c.target.abs();
        let represented_relative_error = (final_value - c.target).abs() / c.target.abs();
        let tolerance = f64::from(volume_params.unwrap().volume_tolerance);
        if !relative_error.is_finite()
            || !represented_relative_error.is_finite()
            || relative_error > tolerance
            || represented_relative_error > tolerance
        {
            return Err(unsupported(
                "volume ARAP represented signed volume exceeds requested relative tolerance",
            ));
        }
        volume_reports.push(ComponentVolumeReport {
            vertices: c.vertices.iter().map(|&i| ids[i]).collect(),
            initial_volume: c.target * extent.powi(3),
            volume: actual * extent.powi(3),
            represented_volume: final_value * extent.powi(3),
            relative_error,
            represented_relative_error,
        });
    }
    if !report.represented_energy.is_finite()
        || !report.represented_stationarity_residual.is_finite()
        || report.represented_stationarity_residual > f64::from(params.tolerance) + 2e-6
    {
        return Err(unsupported(
            "ARAP represented result exceeds stationary residual precision allowance",
        ));
    }
    let affected: Vec<_> = source
        .faces
        .iter()
        .filter_map(|(&id, f)| {
            f.vertices
                .iter()
                .any(|v| selected.contains(v))
                .then_some(id)
        })
        .collect();
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("faces".into(), affected.clone())]),
        affected.iter().map(|&id| (id, vec![id])).collect(),
    )?;
    plan.vertex_roles
        .insert("selected".into(), selected.into_iter().collect());
    plan.vertex_roles.insert("moved".into(), moved);
    plan.vertex_roles
        .insert("pinned".into(), pinned.into_iter().collect());
    plan.vertex_roles
        .insert("handles".into(), handled.into_iter().collect());
    plan.vertex_roles.insert(
        "fixed_surrounding".into(),
        ids.into_iter().filter(|v| !vertices.contains(v)).collect(),
    );
    Ok((plan, report, volume_reports))
}
