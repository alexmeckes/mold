//! Explicit triangle corridors unfolded locally; no global projection or routing search.
use super::*;
type P2 = [f64; 2];
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Span {
    /// Ordered edge-adjacent triangle FaceIds, without repeats within this span.
    pub route: Vec<FaceId>,
    /// Barycentric weights in the first route triangle's stored corner order.
    pub start: [f32; 3],
    /// Barycentric weights in the last route triangle's stored corner order.
    pub end: [f32; 3],
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub spans: Vec<Span>,
    pub closed: bool,
    pub mark_seam: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Piece {
    pub span: usize,
    pub face: FaceId,
    pub start_t: f64,
    pub end_t: f64,
    pub start: [f64; 3],
    pub end: [f64; 3],
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub closed: bool,
    pub pieces: Vec<Piece>,
    pub length: f64,
}
fn minus(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}
fn det(a: P2, b: P2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn norm(a: P2) -> f64 {
    a[0].hypot(a[1])
}
fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    dot(
        std::array::from_fn(|k| a[k] - b[k]),
        std::array::from_fn(|k| a[k] - b[k]),
    )
    .sqrt()
}
fn bary(w: [f32; 3]) -> Result<[f64; 3], ModelError> {
    if w.iter().any(|v| !v.is_finite() || *v < 0. || *v > 1.)
        || (w.iter().map(|x| f64::from(*x)).sum::<f64>() - 1.).abs() > 1e-6
    {
        return Err(invalid(
            "surface_trace endpoint requires nonnegative barycentric weights summing to one within1e-6",
        ));
    }
    let sum = w.iter().map(|x| f64::from(*x)).sum::<f64>();
    Ok(w.map(|x| f64::from(x) / sum))
}
fn mix<const N: usize>(p: [[f64; N]; 3], w: [f64; 3]) -> [f64; N] {
    std::array::from_fn(|k| (0..3).map(|j| p[j][k] * w[j]).sum())
}
fn weights(p: P2, xy: [P2; 3]) -> [f64; 3] {
    let den = det(minus(xy[1], xy[0]), minus(xy[2], xy[0]));
    [
        det(minus(xy[1], p), minus(xy[2], p)) / den,
        det(minus(xy[2], p), minus(xy[0], p)) / den,
        det(minus(xy[0], p), minus(xy[1], p)) / den,
    ]
}
fn triangle_feature(source: &PolyMesh, face: FaceId) -> f64 {
    let f = &source.faces[&face];
    let p = std::array::from_fn::<_, 3, _>(|i| source.vertices[&f.vertices[i]].map(f64::from));
    let a = std::array::from_fn(|k| p[1][k] - p[0][k]);
    let b = std::array::from_fn(|k| p[2][k] - p[0][k]);
    let n = cross(a, b);
    let area = dot(n, n).sqrt();
    (0..3)
        .map(|i| {
            let edge = distance(p[i], p[(i + 1) % 3]);
            edge.min(area / edge)
        })
        .fold(f64::INFINITY, f64::min)
}
// Spatial proximity cannot establish correspondence between distinct layers.
fn join(
    source: &PolyMesh,
    a: FaceId,
    b: FaceId,
    p: [f64; 3],
    q: [f64; 3],
) -> Result<(), ModelError> {
    let tolerance = triangle_feature(source, a).min(triangle_feature(source, b)) * 2e-7;
    if distance(p, q) > tolerance {
        return Err(unsupported(
            "surface_trace spans must meet within local incident feature tolerance",
        ));
    }
    if a == b {
        return Ok(());
    }
    let shared = source.faces[&a]
        .vertices
        .iter()
        .filter(|v| source.faces[&b].vertices.contains(v))
        .copied()
        .collect::<Vec<_>>();
    let on_shared = match shared.as_slice() {
        [v] => {
            let point = source.vertices[v].map(f64::from);
            distance(p, point) <= tolerance && distance(q, point) <= tolerance
        }
        [u, v] => {
            let origin = source.vertices[u].map(f64::from);
            let end = source.vertices[v].map(f64::from);
            let d = std::array::from_fn(|k| end[k] - origin[k]);
            [p, q].into_iter().all(|point| {
                let relative = std::array::from_fn(|k| point[k] - origin[k]);
                let t = (dot(relative, d) / dot(d, d)).clamp(0., 1.);
                let projected = std::array::from_fn(|k| origin[k] + t * d[k]);
                distance(point, projected) <= tolerance
            })
        }
        _ => false,
    };
    if !on_shared {
        return Err(unsupported(
            "surface_trace joins require shared topological edge or vertex containing the endpoint",
        ));
    }
    Ok(())
}
/// Trace a straight line in each authored unfolded corridor. Endpoint-to-endpoint
/// paths that leave that corridor, graze a vertex or backtrack reject.
pub fn inspect(source: &PolyMesh, faces: &[FaceId], params: &Params) -> Result<Report, ModelError> {
    if faces.is_empty() || faces.len() > 128 {
        return Err(invalid("surface_trace requires1..128 selected faces"));
    }
    let selected: BTreeSet<_> = faces.iter().copied().collect();
    if faces.is_empty()
        || faces.len() > 128
        || selected.len() != faces.len()
        || source.faces.len() > 2048
        || source.vertices.len() > 8192
        || source.edges.len() > 8192
        || source.faces.values().fold(0usize, |n, f| {
            n.saturating_add(
                f.vertices
                    .len()
                    .saturating_add(2 * f.hole_starts.len())
                    .saturating_sub(2),
            )
        }) > 4096
    {
        return Err(unsupported(
            "surface_trace requires1..128 distinct triangle faces; source<=2048 faces/8192 vertices",
        ));
    }
    for id in faces {
        let f = source
            .faces
            .get(id)
            .ok_or_else(|| invalid("surface_trace missing selected face"))?;
        if f.vertices.len() != 3 || !f.hole_starts.is_empty() {
            return Err(unsupported(
                "surface_trace selected faces must be triangles",
            ));
        }
    }
    if params.spans.is_empty()
        || params.spans.len() > 32
        || params
            .spans
            .iter()
            .fold(0usize, |n, s| n.saturating_add(s.route.len()))
            > 128
    {
        return Err(invalid(
            "surface_trace requires1..32 spans and at most128 route entries",
        ));
    }
    validate(source)?;
    let mut pieces = vec![];
    let mut length = 0.;
    let scale = source
        .edges
        .values()
        .filter(|e| {
            faces.iter().any(|id| {
                e.vertices
                    .iter()
                    .all(|v| source.faces[id].vertices.contains(v))
            })
        })
        .map(|e| {
            distance(
                source.vertices[&e.vertices[0]].map(f64::from),
                source.vertices[&e.vertices[1]].map(f64::from),
            )
        })
        .fold(0., f64::max);
    for (si, span) in params.spans.iter().enumerate() {
        if span.route.is_empty()
            || span.route.iter().any(|id| !selected.contains(id))
            || span.route.iter().copied().collect::<BTreeSet<_>>().len() != span.route.len()
        {
            return Err(invalid(
                "surface_trace route requires unique selected triangle faces",
            ));
        }
        let wa = bary(span.start)?;
        let wb = bary(span.end)?;
        let xyz = span
            .route
            .iter()
            .map(|id| {
                let f = &source.faces[id];
                std::array::from_fn::<_, 3, _>(|k| source.vertices[&f.vertices[k]].map(f64::from))
            })
            .collect::<Vec<_>>();
        let ab = distance(xyz[0][0], xyz[0][1]);
        let ac = distance(xyz[0][0], xyz[0][2]);
        let bc = distance(xyz[0][1], xyz[0][2]);
        let x = (ab * ab + ac * ac - bc * bc) / (2. * ab);
        let y2 = ac * ac - x * x;
        if y2 <= scale * scale * 1e-12 {
            return Err(unsupported("surface_trace ill-conditioned triangle"));
        }
        let mut unfolded = vec![[[0., 0.], [ab, 0.], [x, y2.sqrt()]]];
        let mut gates = vec![];
        for i in 1..span.route.len() {
            let prev = &source.faces[&span.route[i - 1]].vertices;
            let next = &source.faces[&span.route[i]].vertices;
            let shared = prev
                .iter()
                .filter(|v| next.contains(v))
                .copied()
                .collect::<Vec<_>>();
            if shared.len() != 2 {
                return Err(unsupported(
                    "surface_trace route must cross one shared edge per consecutive triangle",
                ));
            }
            let pa = prev.iter().position(|v| *v == shared[0]).unwrap();
            let pb = prev.iter().position(|v| *v == shared[1]).unwrap();
            let pc = 3 - pa - pb;
            let na = next.iter().position(|v| *v == shared[0]).unwrap();
            let nb = next.iter().position(|v| *v == shared[1]).unwrap();
            let nc = 3 - na - nb;
            let a = unfolded[i - 1][pa];
            let b = unfolded[i - 1][pb];
            let e = minus(b, a);
            let len = norm(e);
            let da = distance(xyz[i][na], xyz[i][nc]);
            let db = distance(xyz[i][nb], xyz[i][nc]);
            let t = (da * da + len * len - db * db) / (2. * len);
            let h2 = da * da - t * t;
            if h2 <= scale * scale * 1e-12 {
                return Err(unsupported(
                    "surface_trace corridor triangle is ill-conditioned",
                ));
            }
            let sign = det(e, minus(unfolded[i - 1][pc], a)).signum();
            let mut xy = [[0.; 2]; 3];
            xy[na] = a;
            xy[nb] = b;
            xy[nc] = [
                a[0] + t * e[0] / len + sign * h2.sqrt() * e[1] / len,
                a[1] + t * e[1] / len - sign * h2.sqrt() * e[0] / len,
            ];
            unfolded.push(xy);
            gates.push((a, b));
        }
        let a = mix(unfolded[0], wa);
        let b = mix(*unfolded.last().unwrap(), wb);
        let d = minus(b, a);
        let len = norm(d);
        if len <= scale * 1e-7 {
            return Err(unsupported("surface_trace span too short"));
        }
        let mut times = vec![0.];
        for (aedge, bedge) in gates {
            let edge = minus(bedge, aedge);
            let q = minus(aedge, a);
            let den = det(d, edge);
            if den.abs() <= len * norm(edge) * 1e-10 {
                return Err(unsupported("surface_trace grazing shared edge"));
            }
            let t = det(q, edge) / den;
            let u = det(q, d) / den;
            if t <= times[times.len() - 1] + 1e-8
                || t >= 1. - 1e-8
                || !(1e-7..=1. - 1e-7).contains(&u)
            {
                return Err(unsupported(
                    "surface_trace unfolded line leaves route or contacts a vertex",
                ));
            }
            times.push(t);
        }
        times.push(1.);
        for i in 0..span.route.len() {
            let ts = times[i];
            let te = times[i + 1];
            let to_world = |t: f64| {
                let p = [a[0] + d[0] * t, a[1] + d[1] * t];
                let w = weights(p, unfolded[i]);
                if w.iter().any(|w| *w < -1e-8) {
                    return Err(unsupported("surface_trace line leaves authored corridor"));
                }
                Ok(mix(xyz[i], w))
            };
            let start = to_world(ts)?;
            let end = to_world(te)?;
            if let Some(last) = pieces.last() {
                let last: &Piece = last;
                join(source, last.face, span.route[i], last.end, start)?;
            }
            pieces.push(Piece {
                span: si,
                face: span.route[i],
                start_t: ts,
                end_t: te,
                start,
                end,
            });
        }
        length += len;
    }
    if params.closed {
        let first = &pieces[0];
        let last = pieces.last().unwrap();
        join(source, last.face, first.face, last.end, first.start)?;
    }
    Ok(Report {
        closed: params.closed,
        pieces,
        length,
    })
}
/// Split actual traced intervals and optionally mark all cut edges as seams.
pub fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    let report = inspect(source, faces, params)?;
    let mut points = vec![report.pieces[0].start];
    points.extend(report.pieces.iter().map(|p| p.end));
    if params.closed {
        *points.last_mut().unwrap() = points[0];
    }
    if points.len() > 65 {
        return Err(unsupported(
            "surface_trace cut exceeds64 crossed face intervals",
        ));
    }
    let mut plan = knife_path::build_traced(
        source,
        faces,
        &points,
        &report.pieces.iter().map(|p| p.face).collect::<Vec<_>>(),
    )?;
    // Bound exact-to-represented error by the smallest incident final edge or
    // triangle altitude, never by a remote selected triangle's dimensions.
    for v in &plan.vertex_roles["inserted"] {
        let q = plan.topology.vertices[v].map(f64::from);
        let mut feature = f64::INFINITY;
        for f in plan
            .topology
            .faces
            .values()
            .filter(|f| f.vertices.contains(v))
        {
            for t in face_triangles(&plan.topology, f)? {
                let ids = t.map(|k| f.vertices[k]);
                if !ids.contains(v) {
                    continue;
                }
                let xyz = ids.map(|id| plan.topology.vertices[&id].map(f64::from));
                let u = std::array::from_fn(|k| xyz[1][k] - xyz[0][k]);
                let w = std::array::from_fn(|k| xyz[2][k] - xyz[0][k]);
                let n = cross(u, w);
                let area = dot(n, n).sqrt();
                for i in 0..3 {
                    let edge = distance(xyz[i], xyz[(i + 1) % 3]);
                    feature = feature.min(edge).min(area / edge);
                }
            }
        }
        let expected = points
            .iter()
            .min_by(|a, b| distance(**a, q).total_cmp(&distance(**b, q)))
            .unwrap();
        boundary_extrude::represented(*expected, feature)?;
        if !feature.is_finite() || feature <= 0. || distance(*expected, q) > feature * 2e-6 {
            return Err(unsupported(
                "surface_trace final local-feature f32 placement audit failed",
            ));
        }
    }
    if params.mark_seam {
        for id in &plan.edge_roles["cut"] {
            plan.topology.edges.get_mut(id).unwrap().seam = true;
        }
    }
    Ok(plan)
}
