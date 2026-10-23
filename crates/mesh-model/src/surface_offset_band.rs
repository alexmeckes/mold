//! Physical mitered parallels on an explicitly authored, isometrically developable
//! triangle patch. This is a bounded faceted construction, not a geodesic search.
use super::*;
type P2 = [f64; 2];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    /// Closed curve in explicit triangle corridors. Its mark_seam field is ignored;
    /// mark_seam below controls the generated parallels.
    pub curve: surface_trace::Params,
    /// Strictly increasing signed physical distances, 2..=8 entries. Positive is
    /// left of the directed curve in the oriented developed surface.
    pub distances: Vec<f32>,
    pub miter_limit: f32,
    pub mark_seam: bool,
}

fn sub2(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}
fn det(a: P2, b: P2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn norm(a: P2) -> f64 {
    a[0].hypot(a[1])
}
fn dist3(a: [f64; 3], b: [f64; 3]) -> f64 {
    let d = std::array::from_fn(|k| a[k] - b[k]);
    dot(d, d).sqrt()
}
fn point_distance(p: P2, a: P2, b: P2) -> f64 {
    let e = sub2(b, a);
    let q = sub2(p, a);
    let t = ((q[0] * e[0] + q[1] * e[1]) / (e[0] * e[0] + e[1] * e[1])).clamp(0., 1.);
    norm([q[0] - t * e[0], q[1] - t * e[1]])
}
fn area(ring: &[P2]) -> f64 {
    // Local coordinates avoid cancellation from remote chart origins.
    (1..ring.len() - 1)
        .map(|i| det(sub2(ring[i], ring[0]), sub2(ring[i + 1], ring[0])))
        .sum::<f64>()
        * 0.5
}
fn inside(p: P2, ring: &[P2]) -> bool {
    let mut result = false;
    for i in 0..ring.len() {
        let a = ring[i];
        let b = ring[(i + 1) % ring.len()];
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            result = !result;
        }
    }
    result
}
fn contact(a: P2, b: P2, c: P2, d: P2, eps: f64) -> bool {
    let u = sub2(b, a);
    let v = sub2(d, c);
    let den = det(u, v);
    if den.abs() > norm(u) * norm(v) * 1e-12 {
        let q = sub2(c, a);
        let s = det(q, v) / den;
        let t = det(q, u) / den;
        if (0. ..=1.).contains(&s) && (0. ..=1.).contains(&t) {
            return true;
        }
    }
    point_distance(a, c, d)
        .min(point_distance(b, c, d))
        .min(point_distance(c, a, b))
        .min(point_distance(d, a, b))
        <= eps
}
fn simple(ring: &[P2], feature: f64) -> Result<(), ModelError> {
    for i in 0..ring.len() {
        let a = ring[i];
        let b = ring[(i + 1) % ring.len()];
        if norm(sub2(b, a)) <= feature * 1e-6 {
            return Err(unsupported("surface_offset_band collapsed curve segment"));
        }
        for j in i + 1..ring.len() {
            if j == i + 1 || (i == 0 && j == ring.len() - 1) {
                continue;
            }
            if contact(a, b, ring[j], ring[(j + 1) % ring.len()], feature * 1e-7) {
                return Err(unsupported(
                    "surface_offset_band curves must be simple and separated",
                ));
            }
        }
    }
    if area(ring).abs() <= feature * feature * 1e-8 {
        return Err(unsupported("surface_offset_band collapsed enclosed region"));
    }
    Ok(())
}

struct Chart {
    xy: BTreeMap<VertexId, P2>,
    triangles: BTreeMap<FaceId, [P2; 3]>,
    feature: f64,
}
impl Chart {
    fn project(&self, source: &PolyMesh, face: FaceId, p: [f64; 3]) -> P2 {
        let f = &source.faces[&face];
        let xyz = f
            .vertices
            .iter()
            .map(|v| source.vertices[v].map(f64::from))
            .collect::<Vec<_>>();
        let e = std::array::from_fn(|k| xyz[1][k] - xyz[0][k]);
        let g = std::array::from_fn(|k| xyz[2][k] - xyz[0][k]);
        let q = std::array::from_fn(|k| p[k] - xyz[0][k]);
        let ee = dot(e, e);
        let eg = dot(e, g);
        let gg = dot(g, g);
        let den = ee * gg - eg * eg;
        let b = (dot(q, e) * gg - dot(q, g) * eg) / den;
        let c = (dot(q, g) * ee - dot(q, e) * eg) / den;
        let xy = self.triangles[&face];
        std::array::from_fn(|k| xy[0][k] + b * (xy[1][k] - xy[0][k]) + c * (xy[2][k] - xy[0][k]))
    }
    fn lift(&self, source: &PolyMesh, face: FaceId, p: P2) -> [f64; 3] {
        let xy = self.triangles[&face];
        let den = det(sub2(xy[1], xy[0]), sub2(xy[2], xy[0]));
        let b = det(sub2(p, xy[0]), sub2(xy[2], xy[0])) / den;
        let c = det(sub2(xy[1], xy[0]), sub2(p, xy[0])) / den;
        let f = &source.faces[&face];
        std::array::from_fn(|k| {
            f64::from(source.vertices[&f.vertices[0]][k]) * (1. - b - c)
                + f64::from(source.vertices[&f.vertices[1]][k]) * b
                + f64::from(source.vertices[&f.vertices[2]][k]) * c
        })
    }
}
fn chart(source: &PolyMesh, faces: &[FaceId]) -> Result<Chart, ModelError> {
    let mut feature = f64::INFINITY;
    let mut incidence = BTreeMap::<[VertexId; 2], Vec<FaceId>>::new();
    for &id in faces {
        let f = &source.faces[&id];
        let p = std::array::from_fn::<_, 3, _>(|i| source.vertices[&f.vertices[i]].map(f64::from));
        let e = std::array::from_fn(|k| p[1][k] - p[0][k]);
        let g = std::array::from_fn(|k| p[2][k] - p[0][k]);
        let n = cross(e, g);
        let twice_area = dot(n, n).sqrt();
        for i in 0..3 {
            let len = dist3(p[i], p[(i + 1) % 3]);
            feature = feature.min(len).min(twice_area / len);
            incidence
                .entry(key([f.vertices[i], f.vertices[(i + 1) % 3]]))
                .or_default()
                .push(id);
        }
    }
    if !feature.is_finite() || feature <= 0. {
        return Err(unsupported(
            "surface_offset_band degenerate source triangle",
        ));
    }
    let root = &source.faces[&faces[0]];
    let p = std::array::from_fn::<_, 3, _>(|i| source.vertices[&root.vertices[i]].map(f64::from));
    let ab = dist3(p[0], p[1]);
    let ac = dist3(p[0], p[2]);
    let bc = dist3(p[1], p[2]);
    let x = (ab * ab + ac * ac - bc * bc) / (2. * ab);
    let h2 = ac * ac - x * x;
    if h2 <= feature * feature * 1e-10 {
        return Err(unsupported(
            "surface_offset_band ill-conditioned source triangle",
        ));
    }
    let mut xy = BTreeMap::from([
        (root.vertices[0], [0., 0.]),
        (root.vertices[1], [ab, 0.]),
        (root.vertices[2], [x, h2.sqrt()]),
    ]);
    let mut developed = BTreeSet::from([faces[0]]);
    let mut queue = vec![faces[0]];
    while let Some(id) = queue.pop() {
        let f = &source.faces[&id];
        for i in 0..3 {
            let [u, v, w] = [
                f.vertices[i],
                f.vertices[(i + 1) % 3],
                f.vertices[(i + 2) % 3],
            ];
            for &next in &incidence[&key([u, v])] {
                if next == id {
                    continue;
                }
                let nf = &source.faces[&next];
                let z = *nf.vertices.iter().find(|&&z| z != u && z != v).unwrap();
                let a = xy[&u];
                let b = xy[&v];
                let edge = sub2(b, a);
                let len = norm(edge);
                let da = dist3(
                    source.vertices[&u].map(f64::from),
                    source.vertices[&z].map(f64::from),
                );
                let db = dist3(
                    source.vertices[&v].map(f64::from),
                    source.vertices[&z].map(f64::from),
                );
                let t = (da * da + len * len - db * db) / (2. * len);
                let height = da * da - t * t;
                if height <= feature * feature * 1e-10 {
                    return Err(unsupported(
                        "surface_offset_band ill-conditioned development",
                    ));
                }
                let sign = det(edge, sub2(xy[&w], a)).signum();
                let candidate = [
                    a[0] + t * edge[0] / len + sign * height.sqrt() * edge[1] / len,
                    a[1] + t * edge[1] / len - sign * height.sqrt() * edge[0] / len,
                ];
                if let Some(old) = xy.get(&z) {
                    if norm(sub2(*old, candidate)) > feature * 2e-7 {
                        return Err(unsupported(
                            "surface_offset_band patch has intrinsic curvature or inconsistent unfolding",
                        ));
                    }
                } else {
                    xy.insert(z, candidate);
                }
                if developed.insert(next) {
                    queue.push(next);
                }
            }
        }
    }
    if developed.len() != faces.len() {
        return Err(unsupported(
            "surface_offset_band selected patch must be edge connected",
        ));
    }
    let triangles = faces
        .iter()
        .map(|&id| {
            (
                id,
                std::array::from_fn(|i| xy[&source.faces[&id].vertices[i]]),
            )
        })
        .collect::<BTreeMap<_, _>>();
    // Strict interior overlap in the developed chart would make routing ambiguous.
    for (i, &id) in faces.iter().enumerate() {
        let a = triangles[&id];
        if area(&a) <= 0. {
            return Err(unsupported(
                "surface_offset_band inconsistent source winding",
            ));
        }
        for &other in faces.iter().skip(i + 1) {
            let b = triangles[&other];
            let separated = [a, b].iter().any(|tri| {
                (0..3).any(|j| {
                    let d = sub2(tri[(j + 1) % 3], tri[j]);
                    let projection = |p: P2| det(d, sub2(p, tri[j])) / norm(d);
                    let bounds = |t: [P2; 3]| {
                        t.into_iter()
                            .map(projection)
                            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                                (lo.min(v), hi.max(v))
                            })
                    };
                    let (al, ah) = bounds(a);
                    let (bl, bh) = bounds(b);
                    ah.min(bh) - al.max(bl) <= feature * 1e-8
                })
            });
            if !separated {
                return Err(unsupported(
                    "surface_offset_band developed triangles overlap",
                ));
            }
        }
    }
    if xy.values().flatten().any(|v| v.abs() > feature * 1e8)
        || faces
            .iter()
            .flat_map(|f| &source.faces[f].vertices)
            .flat_map(|v| source.vertices[v])
            .any(|v| f64::from(v).abs() > feature * 1e8)
    {
        return Err(unsupported(
            "surface_offset_band source exceeds local-feature conditioning bound",
        ));
    }
    Ok(Chart {
        xy,
        triangles,
        feature,
    })
}

fn parallel(curve: &[P2], distance: f64, limit: f64, feature: f64) -> Result<Vec<P2>, ModelError> {
    let mut out = vec![];
    for i in 0..curve.len() {
        let p = curve[i];
        let prev = sub2(p, curve[(i + curve.len() - 1) % curve.len()]);
        let next = sub2(curve[(i + 1) % curve.len()], p);
        let u = prev.map(|x| x / norm(prev));
        let v = next.map(|x| x / norm(next));
        let cosine = u[0] * v[0] + u[1] * v[1];
        if 1. + cosine <= 1e-8 {
            return Err(unsupported("surface_offset_band curve reverses direction"));
        }
        // Intersection of the adjacent unit-normal offset lines.
        let m = [
            (-u[1] - v[1]) / (1. + cosine),
            (u[0] + v[0]) / (1. + cosine),
        ];
        if norm(m) > limit * (1. + 1e-12) {
            return Err(unsupported("surface_offset_band exceeds miter_limit"));
        }
        out.push([p[0] + distance * m[0], p[1] + distance * m[1]]);
    }
    simple(&out, feature)?;
    for i in 0..curve.len() {
        let d = sub2(curve[(i + 1) % curve.len()], curve[i]);
        for p in [out[i], out[(i + 1) % curve.len()]] {
            if (det(d, sub2(p, curve[i])) / norm(d) - distance).abs() > feature * 1e-8 {
                return Err(unsupported(
                    "surface_offset_band intrinsic distance audit failed",
                ));
            }
        }
        if area(curve).signum() != area(&out).signum()
            || (sub2(out[(i + 1) % curve.len()], out[i])[0] * d[0]
                + sub2(out[(i + 1) % curve.len()], out[i])[1] * d[1])
                <= 0.
        {
            return Err(unsupported(
                "surface_offset_band parallel collapses or reverses",
            ));
        }
    }
    Ok(out)
}

// Split each authored parallel against current face boundaries in its chart.
// Exact face-owned intervals let the existing knife preserve source fields.
fn routed(
    source: &PolyMesh,
    mesh: &PolyMesh,
    parents: &BTreeMap<FaceId, FaceId>,
    chart: &Chart,
    xy: &BTreeMap<VertexId, P2>,
    ring: &[P2],
) -> Result<(Vec<[f64; 3]>, Vec<FaceId>), ModelError> {
    let faces = parents.keys().copied().collect::<Vec<_>>();
    let mut points = vec![];
    let mut owners = vec![];
    for i in 0..ring.len() {
        let a = ring[i];
        let b = ring[(i + 1) % ring.len()];
        let d = sub2(b, a);
        let mut times = vec![0., 1.];
        for &id in &faces {
            let f = &mesh.faces[&id];
            for (j, k) in f.boundary_corner_pairs()? {
                let c = xy[&f.vertices[j]];
                let end = xy[&f.vertices[k]];
                let edge = sub2(end, c);
                let q = sub2(c, a);
                let den = det(d, edge);
                if den.abs() <= norm(d) * norm(edge) * 1e-12 {
                    if point_distance(c, a, b) <= chart.feature * 1e-8
                        || point_distance(end, a, b) <= chart.feature * 1e-8
                    {
                        return Err(unsupported(
                            "surface_offset_band parallel grazes a source boundary",
                        ));
                    }
                    continue;
                }
                let t = det(q, edge) / den;
                let u = det(q, d) / den;
                if (-1e-9..=1. + 1e-9).contains(&t) && (-1e-9..=1. + 1e-9).contains(&u) {
                    if !(1e-7..=1. - 1e-7).contains(&u) {
                        return Err(unsupported(
                            "surface_offset_band parallel contacts an existing vertex",
                        ));
                    }
                    times.push(t.clamp(0., 1.));
                }
            }
        }
        times.sort_by(f64::total_cmp);
        times.dedup_by(|a, b| (*a - *b).abs() <= 1e-9);
        for ts in times.windows(2) {
            let t = (ts[0] + ts[1]) * 0.5;
            let mid = [a[0] + t * d[0], a[1] + t * d[1]];
            let candidates = faces
                .iter()
                .copied()
                .filter(|id| {
                    let f = &mesh.faces[id];
                    let rings = f
                        .ring_ranges()
                        .unwrap()
                        .iter()
                        .map(|r| {
                            f.vertices[r.clone()]
                                .iter()
                                .map(|v| xy[v])
                                .collect::<Vec<_>>()
                        })
                        .collect::<Vec<_>>();
                    inside(mid, &rings[0]) && !rings.iter().skip(1).any(|r| inside(mid, r))
                })
                .collect::<Vec<_>>();
            if candidates.len() != 1 {
                return Err(unsupported(
                    "surface_offset_band parallel leaves or ambiguously overlaps the authored patch",
                ));
            }
            let owner = candidates[0];
            let parent = parents[&owner];
            let start = chart.lift(source, parent, [a[0] + ts[0] * d[0], a[1] + ts[0] * d[1]]);
            let end = chart.lift(source, parent, [a[0] + ts[1] * d[0], a[1] + ts[1] * d[1]]);
            if let Some(&last) = points.last() {
                if dist3(last, start) > chart.feature * 2e-7 {
                    return Err(unsupported(
                        "surface_offset_band disconnected unfolded interval",
                    ));
                }
            } else {
                points.push(start);
            }
            points.push(end);
            owners.push(owner);
        }
    }
    if points.len() > 65 {
        return Err(unsupported(
            "surface_offset_band each parallel exceeds64 face intervals",
        ));
    }
    if dist3(points[0], *points.last().unwrap()) > chart.feature * 2e-7 {
        return Err(unsupported("surface_offset_band parallel does not close"));
    }
    *points.last_mut().unwrap() = points[0];
    Ok((points, owners))
}

/// Cut all requested parallels atomically, retaining the original faceted surface.
pub fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    if !params.curve.closed
        || params.curve.spans.len() < 3
        || params.curve.spans.len() > 24
        || !(2..=8).contains(&params.distances.len())
        || params.distances.iter().any(|d| !d.is_finite())
        || params.distances.windows(2).any(|d| d[0] >= d[1])
        || !params.miter_limit.is_finite()
        || !(1. ..=64.).contains(&params.miter_limit)
    {
        return Err(invalid(
            "surface_offset_band requires a closed3..24-span curve,2..8 increasing finite signed distances and miter_limit in[1,64]",
        ));
    }
    let trace = surface_trace::inspect(source, faces, &params.curve)?;
    if faces.len() > 64 {
        return Err(unsupported(
            "surface_offset_band selected patch exceeds64 triangles",
        ));
    }
    let mut chart = chart(source, faces)?;
    for &d in &params.distances {
        if d != 0. {
            chart.feature = chart.feature.min(f64::from(d.abs()));
        }
    }
    for ds in params.distances.windows(2) {
        chart.feature = chart.feature.min(f64::from(ds[1]) - f64::from(ds[0]));
    }
    // Re-audit the isometry at the requested width scale. A source-sized
    // unfolding tolerance must not hide curvature relative to a narrow band.
    for &id in faces {
        let f = &source.faces[&id];
        let xy = chart.triangles[&id];
        for i in 0..3 {
            let j = (i + 1) % 3;
            let expected = dist3(
                source.vertices[&f.vertices[i]].map(f64::from),
                source.vertices[&f.vertices[j]].map(f64::from),
            );
            if (norm(sub2(xy[j], xy[i])) - expected).abs() > chart.feature * 2e-7 {
                return Err(unsupported(
                    "surface_offset_band development error exceeds requested-width scale",
                ));
            }
        }
    }
    let curve = (0..params.curve.spans.len())
        .map(|span| {
            let p = trace.pieces.iter().find(|p| p.span == span).unwrap();
            chart.project(source, p.face, p.start)
        })
        .collect::<Vec<_>>();
    simple(&curve, chart.feature)?;
    let loops = params
        .distances
        .iter()
        .map(|&d| {
            parallel(
                &curve,
                f64::from(d),
                f64::from(params.miter_limit),
                chart.feature,
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    for i in 0..loops.len() {
        for j in i + 1..loops.len() {
            for k in 0..curve.len() {
                for l in 0..curve.len() {
                    if contact(
                        loops[i][k],
                        loops[i][(k + 1) % curve.len()],
                        loops[j][l],
                        loops[j][(l + 1) % curve.len()],
                        chart.feature * 1e-7,
                    ) {
                        return Err(unsupported(
                            "surface_offset_band requested parallels touch or intersect",
                        ));
                    }
                }
            }
            let (outer, inner) = if area(&curve) > 0. {
                (&loops[i], &loops[j])
            } else {
                (&loops[j], &loops[i])
            };
            if !inside(inner[0], outer) {
                return Err(unsupported(
                    "surface_offset_band requested parallels are not nested",
                ));
            }
        }
    }
    let mut mesh = source.clone();
    let mut parents = faces.iter().map(|&f| (f, f)).collect::<BTreeMap<_, _>>();
    let mut provenance = source
        .faces
        .keys()
        .map(|&f| (f, vec![f]))
        .collect::<BTreeMap<_, _>>();
    let mut xy = chart.xy.clone();
    let mut loop_pairs = vec![];
    for ring in &loops {
        let (points, owners) = routed(source, &mesh, &parents, &chart, &xy, ring)?;
        let selected = parents.keys().copied().collect::<Vec<_>>();
        if selected.len() > 128 {
            return Err(unsupported(
                "surface_offset_band intermediate selected cells exceed128",
            ));
        }
        let plan = knife_path::build_traced(&mesh, &selected, &points, &owners)?;
        loop_pairs.push(
            plan.edge_roles["cut"]
                .iter()
                .map(|e| key(plan.topology.edges[e].vertices))
                .collect::<BTreeSet<_>>(),
        );
        let mut next_parents = BTreeMap::new();
        let mut next_provenance = BTreeMap::new();
        for (&id, f) in &plan.topology.faces {
            let immediate = plan.provenance[&id]
                .first()
                .copied()
                .ok_or_else(|| unsupported("surface_offset_band missing partition provenance"))?;
            next_provenance.insert(id, provenance[&immediate].clone());
            if let Some(&parent) = parents.get(&immediate) {
                next_parents.insert(id, parent);
                for &v in &f.vertices {
                    xy.entry(v).or_insert_with(|| {
                        chart.project(source, parent, plan.topology.vertices[&v].map(f64::from))
                    });
                }
            }
        }
        mesh = plan.topology;
        parents = next_parents;
        provenance = next_provenance;
    }
    let mut roles = BTreeMap::from([
        ("band".into(), vec![]),
        ("modified".into(), parents.keys().copied().collect()),
    ]);
    for i in 0..loops.len() - 1 {
        roles.insert(format!("band_{i}"), vec![]);
    }
    for &id in parents.keys() {
        let f = &mesh.faces[&id];
        let mut classification = None;
        for triangle in face_triangles(&mesh, f)? {
            let p: P2 = std::array::from_fn(|k| {
                triangle.iter().map(|&j| xy[&f.vertices[j]][k]).sum::<f64>() / 3.
            });
            let band =
                (0..loops.len() - 1).find(|&i| inside(p, &loops[i]) != inside(p, &loops[i + 1]));
            if let Some(old) = classification
                && old != band
            {
                return Err(unsupported(
                    "surface_offset_band output cell straddles a parallel",
                ));
            }
            classification = Some(band);
        }
        if let Some(Some(i)) = classification {
            roles.get_mut("band").unwrap().push(id);
            roles.get_mut(&format!("band_{i}")).unwrap().push(id);
        }
    }
    // Every requested strip must be one connected face band, with no isolated cells.
    for i in 0..loops.len() - 1 {
        let band = &roles[&format!("band_{i}")];
        if band.is_empty() {
            return Err(unsupported("surface_offset_band empty band"));
        }
        let mut remaining = band.iter().copied().collect::<BTreeSet<_>>();
        let mut queue = vec![band[0]];
        remaining.remove(&band[0]);
        while let Some(id) = queue.pop() {
            let f = &mesh.faces[&id];
            let pairs = f
                .boundary_corner_pairs()?
                .into_iter()
                .map(|(a, b)| key([f.vertices[a], f.vertices[b]]))
                .collect::<BTreeSet<_>>();
            let adjacent = remaining
                .iter()
                .copied()
                .filter(|next| {
                    let nf = &mesh.faces[next];
                    nf.boundary_corner_pairs()
                        .unwrap()
                        .into_iter()
                        .any(|(a, b)| pairs.contains(&key([nf.vertices[a], nf.vertices[b]])))
                })
                .collect::<Vec<_>>();
            for next in adjacent {
                remaining.remove(&next);
                queue.push(next);
            }
        }
        if !remaining.is_empty() {
            return Err(unsupported("surface_offset_band disconnected band"));
        }
    }
    // Audit all final local features, including the narrow remainders left by cuts.
    let mut feature = chart.feature;
    for &id in parents.keys() {
        let f = &mesh.faces[&id];
        for t in face_triangles(&mesh, f)? {
            let p = t.map(|i| mesh.vertices[&f.vertices[i]].map(f64::from));
            let e = std::array::from_fn(|k| p[1][k] - p[0][k]);
            let g = std::array::from_fn(|k| p[2][k] - p[0][k]);
            let n = cross(e, g);
            let a = dot(n, n).sqrt();
            for i in 0..3 {
                let len = dist3(p[i], p[(i + 1) % 3]);
                feature = feature.min(len).min(a / len);
            }
        }
    }
    if !feature.is_finite() || feature <= 0. {
        return Err(unsupported(
            "surface_offset_band collapsed final local feature",
        ));
    }
    for (&id, &parent) in &parents {
        for &v in &mesh.faces[&id].vertices {
            let p = chart.lift(source, parent, xy[&v]);
            let q = mesh.vertices[&v].map(f64::from);
            boundary_extrude::represented(p, feature)?;
            if dist3(p, q) > feature * 2e-6 {
                return Err(unsupported(
                    "surface_offset_band final feature-relative surface audit failed",
                ));
            }
        }
    }
    for (i, pairs) in loop_pairs.iter().enumerate() {
        let mut degree = BTreeMap::<VertexId, usize>::new();
        for e in mesh
            .edges
            .values_mut()
            .filter(|e| pairs.contains(&key(e.vertices)))
        {
            if params.mark_seam {
                e.seam = true;
            }
            for v in e.vertices {
                *degree.entry(v).or_default() += 1;
            }
            for v in e.vertices {
                let p = xy[&v];
                let residual = (0..curve.len())
                    .map(|j| point_distance(p, loops[i][j], loops[i][(j + 1) % curve.len()]))
                    .fold(f64::INFINITY, f64::min);
                if residual > feature * 2e-6 {
                    return Err(unsupported(
                        "surface_offset_band represented parallel distance audit failed",
                    ));
                }
            }
        }
        if degree.len() < 3 || degree.values().any(|&d| d != 2) {
            return Err(unsupported(
                "surface_offset_band final parallel is not a closed cut loop",
            ));
        }
    }
    let mut result = detail_plan::finish(source, mesh, roles, provenance)?;
    let all_pairs = loop_pairs
        .iter()
        .flatten()
        .copied()
        .collect::<BTreeSet<_>>();
    boundary_extrude::install_edge_role(&mut result, "loops", &all_pairs);
    for (i, pairs) in loop_pairs.iter().enumerate() {
        boundary_extrude::install_edge_role(&mut result, &format!("loop_{i}"), pairs);
    }
    let vertices = result.edge_roles["loops"]
        .iter()
        .flat_map(|e| result.topology.edges[e].vertices)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    result.vertex_roles.insert("loops".into(), vertices);
    Ok(result)
}
