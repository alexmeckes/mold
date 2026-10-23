//! Bounded surface-space polyline cuts, with shared intersections and face-local fields.
use super::*;
type P2 = [f64; 2];
type Cycle = (Vec<VertexId>, f64, P2);
fn minus(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}
fn cross2(a: P2, b: P2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn length(a: P2) -> f64 {
    a[0].hypot(a[1])
}
fn inside(p: P2, ring: &[P2]) -> bool {
    let mut yes = false;
    for i in 0..ring.len() {
        let a = ring[i];
        let b = ring[(i + 1) % ring.len()];
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            yes = !yes;
        }
    }
    yes
}
fn in_face(p: P2, rings: &[Vec<P2>]) -> bool {
    inside(p, &rings[0]) && !rings.iter().skip(1).any(|r| inside(p, r))
}
fn distance(p: P2, a: P2, b: P2) -> f64 {
    let d = minus(b, a);
    let q = minus(p, a);
    let t = ((q[0] * d[0] + q[1] * d[1]) / (d[0] * d[0] + d[1] * d[1])).clamp(0., 1.);
    length([q[0] - t * d[0], q[1] - t * d[1]])
}
#[derive(Clone)]
struct Event {
    t: f64,
    edge: Option<([VertexId; 2], f64)>,
}
#[derive(Clone)]
struct Piece {
    face: FaceId,
    segment: usize,
    start: Event,
    end: Event,
}
struct FaceSpace {
    frame: profile_pocket::Frame,
    rings: Vec<Vec<P2>>,
    scale: f64,
}
impl FaceSpace {
    fn new(source: &PolyMesh, id: FaceId) -> Result<Self, ModelError> {
        let f = &source.faces[&id];
        if f.quad_diagonal.is_some() {
            return Err(unsupported(
                "knife_path requires ordinary planar selected polygons",
            ));
        }
        let t = face_triangles(source, f)?[0];
        let [a, b, _] = t.map(|i| source.vertices[&f.vertices[i]]);
        let tangent = std::array::from_fn(|k| b[k] - a[k]);
        let frame = profile_pocket::frame(source, id, a, tangent)?;
        let rings = f
            .ring_ranges()?
            .iter()
            .map(|r| {
                f.vertices[r.clone()]
                    .iter()
                    .map(|v| frame.project(source.vertices[v]))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        let scale = rings
            .iter()
            .flat_map(|r| (0..r.len()).map(|i| length(minus(r[i], r[(i + 1) % r.len()]))))
            .fold(0., f64::max);
        Ok(Self {
            frame,
            rings,
            scale,
        })
    }
}
fn trace(
    source: &PolyMesh,
    faces: &BTreeMap<FaceId, FaceSpace>,
    points: &[[f64; 3]],
    owners: Option<&[FaceId]>,
) -> Result<Vec<Piece>, ModelError> {
    let mut result = vec![];
    for (segment, ends) in points.windows(2).enumerate() {
        let mut coverage = vec![];
        for (&id, space) in faces {
            if owners.is_some_and(|values| values[segment] != id) {
                continue;
            }
            let f = &source.faces[&id];
            if ends.iter().any(|p| {
                dot(
                    std::array::from_fn(|k| p[k] - space.frame.origin[k]),
                    space.frame.normal,
                )
                .abs()
                    > space.scale * 1e-8
            }) {
                continue;
            }
            let project = |p: [f64; 3]| {
                let d = std::array::from_fn(|k| p[k] - space.frame.origin[k]);
                [dot(d, space.frame.x), dot(d, space.frame.y)]
            };
            let a = project(ends[0]);
            let b = project(ends[1]);
            let d = minus(b, a);
            let mut events = vec![Event { t: 0., edge: None }, Event { t: 1., edge: None }];
            for (i, j) in f.boundary_corner_pairs()? {
                let mut pair = [f.vertices[i], f.vertices[j]];
                pair.sort();
                let c = space.frame.project(source.vertices[&pair[0]]);
                let e = space.frame.project(source.vertices[&pair[1]]);
                let edge = minus(e, c);
                let den = cross2(d, edge);
                let q = minus(c, a);
                if den.abs() <= length(d) * length(edge) * 1e-12 {
                    if cross2(q, d).abs() <= length(d) * space.scale * 1e-10 {
                        let dd = d[0] * d[0] + d[1] * d[1];
                        let t0 = (q[0] * d[0] + q[1] * d[1]) / dd;
                        let q1 = minus(e, a);
                        let t1 = (q1[0] * d[0] + q1[1] * d[1]) / dd;
                        if t0.min(t1).max(0.) < t0.max(t1).min(1.) - 1e-10 {
                            return Err(unsupported(
                                "knife_path cannot overlap an existing polygon boundary",
                            ));
                        }
                    }
                    continue;
                }
                let t = cross2(q, edge) / den;
                let u = cross2(q, d) / den;
                if (-1e-10..=1. + 1e-10).contains(&t) && (-1e-10..=1. + 1e-10).contains(&u) {
                    if u <= 1e-8 || u >= 1. - 1e-8 {
                        return Err(unsupported(
                            "knife_path boundary contacts must avoid existing vertices",
                        ));
                    }
                    events.push(Event {
                        t: t.clamp(0., 1.),
                        edge: Some((pair, u)),
                    });
                }
            }
            events.sort_by(|a, b| a.t.total_cmp(&b.t));
            let mut merged: Vec<Event> = vec![];
            for event in events {
                if let Some(last) = merged.last_mut()
                    && (event.t - last.t).abs() <= 1e-10
                {
                    if last.edge.is_some() && event.edge.is_some() && last.edge != event.edge {
                        return Err(unsupported("knife_path boundary contact is ambiguous"));
                    }
                    if event.edge.is_some() {
                        last.edge = event.edge;
                    }
                } else {
                    merged.push(event);
                }
            }
            for pair in merged.windows(2) {
                let t = (pair[0].t + pair[1].t) * 0.5;
                if pair[1].t - pair[0].t > 1e-10
                    && in_face([a[0] + t * d[0], a[1] + t * d[1]], &space.rings)
                {
                    coverage.push((pair[0].t, pair[1].t));
                    result.push(Piece {
                        face: id,
                        segment,
                        start: pair[0].clone(),
                        end: pair[1].clone(),
                    });
                    if result.len() > 1024 {
                        return Err(unsupported("knife_path exceeds 1024 face pieces"));
                    }
                }
            }
        }
        coverage.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut end = 0.;
        for (a, b) in coverage {
            if (a - end).abs() > 1e-8 {
                return Err(unsupported(
                    "knife_path segments must lie continuously on exactly one selected surface",
                ));
            }
            end = b;
        }
        if (end - 1.).abs() > 1e-8 {
            return Err(unsupported(
                "knife_path segment leaves the selected surface",
            ));
        }
    }
    if result.len() > 1024 {
        return Err(unsupported("knife_path exceeds 1024 face pieces"));
    }
    Ok(result)
}

// Reject contacts between non-neighboring path segments, including tangency.
fn simple(points: &[[f32; 3]], closed: bool, scale: f64) -> Result<(), ModelError> {
    for (i, a) in points.windows(2).enumerate() {
        let u = sub(a[1], a[0]);
        let aa = dot(u, u);
        if aa <= scale * scale * 1e-14 {
            return Err(unsupported(
                "knife_path segment is too short relative to its selected patch",
            ));
        }
        for (j, b) in points.windows(2).enumerate().skip(i + 1) {
            let v = sub(b[1], b[0]);
            if j == i + 1 || (closed && i == 0 && j == points.len() - 2) {
                let n = cross(u, v);
                if dot(n, n) <= aa * dot(v, v) * 1e-16 && dot(u, v) < 0. {
                    return Err(unsupported("knife_path cannot reverse or overlap itself"));
                }
                continue;
            }
            // Minimize squared distance on the two closed finite segments.
            let w = sub(a[0], b[0]);
            let bb = dot(u, v);
            let cc = dot(v, v);
            let dd = dot(u, w);
            let ee = dot(v, w);
            let den = aa * cc - bb * bb;
            let mut candidates = vec![
                (0., (ee / cc).clamp(0., 1.)),
                (1., ((ee + bb) / cc).clamp(0., 1.)),
                ((-dd / aa).clamp(0., 1.), 0.),
                (((bb - dd) / aa).clamp(0., 1.), 1.),
            ];
            if den > aa * cc * 1e-16 {
                let s = (bb * ee - cc * dd) / den;
                let t = (aa * ee - bb * dd) / den;
                if (0. ..=1.).contains(&s) && (0. ..=1.).contains(&t) {
                    candidates.push((s, t));
                }
            }
            if candidates.into_iter().any(|(s, t)| {
                let d = std::array::from_fn(|k| w[k] + s * u[k] - t * v[k]);
                dot(d, d) <= scale * scale * 1e-16
            }) {
                return Err(unsupported(
                    "knife_path must be simple without self-intersections or tangencies",
                ));
            }
        }
    }
    Ok(())
}
struct Nodes {
    cuts: BTreeMap<[VertexId; 2], Vec<(f64, VertexId)>>,
    bends: BTreeMap<usize, VertexId>,
    inserted: Vec<VertexId>,
    closed: bool,
}
impl Nodes {
    fn node(
        &mut self,
        source: &PolyMesh,
        mesh: &mut PolyMesh,
        points: &[[f32; 3]],
        segment: usize,
        event: &Event,
    ) -> Result<VertexId, ModelError> {
        if let Some((edge, t)) = event.edge {
            let entries = self.cuts.entry(edge).or_default();
            if let Some((_, v)) = entries.iter().find(|(old, _)| (t - old).abs() <= 1e-9) {
                return Ok(*v);
            }
            let a = source.vertices[&edge[0]];
            let b = source.vertices[&edge[1]];
            let d = sub(b, a);
            let p = std::array::from_fn(|k| f64::from(a[k]) + t * d[k]);
            let v = add_vertex(mesh, p.map(|x| x as f32))?;
            entries.push((t, v));
            self.inserted.push(v);
            Ok(v)
        } else {
            let index = if event.t <= 1e-10 {
                segment
            } else if event.t >= 1. - 1e-10 {
                segment + 1
            } else {
                return Err(invalid("knife_path missing boundary intersection"));
            };
            let index = if self.closed && index == points.len() - 1 {
                0
            } else {
                index
            };
            if let Some(&v) = self.bends.get(&index) {
                return Ok(v);
            }
            let v = add_vertex(mesh, points[index])?;
            self.bends.insert(index, v);
            self.inserted.push(v);
            Ok(v)
        }
    }
}
fn cycles(
    mesh: &PolyMesh,
    space: &FaceSpace,
    pairs: &BTreeSet<[VertexId; 2]>,
) -> Result<Vec<Cycle>, ModelError> {
    let mut neighbors = BTreeMap::<VertexId, Vec<VertexId>>::new();
    let xy = pairs
        .iter()
        .flatten()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|v| (v, space.frame.project(mesh.vertices[&v])))
        .collect::<BTreeMap<_, _>>();
    for &[a, b] in pairs {
        neighbors.entry(a).or_default().push(b);
        neighbors.entry(b).or_default().push(a);
    }
    for (&v, values) in &mut neighbors {
        values.sort_by(|a, b| {
            let a = minus(xy[a], xy[&v]);
            let b = minus(xy[b], xy[&v]);
            a[1].atan2(a[0]).total_cmp(&b[1].atan2(b[0]))
        });
    }
    let mut visited = BTreeSet::new();
    let mut output = vec![];
    for &[a, b] in pairs {
        for start in [(a, b), (b, a)] {
            if visited.contains(&start) {
                continue;
            }
            let mut edge = start;
            let mut ring = vec![];
            loop {
                if !visited.insert(edge) {
                    return Err(unsupported(
                        "knife_path planar graph has an ambiguous repeated edge",
                    ));
                }
                ring.push(edge.0);
                let n = &neighbors[&edge.1];
                let index = n.iter().position(|&v| v == edge.0).unwrap();
                edge = (edge.1, n[(index + n.len() - 1) % n.len()]);
                if edge == start {
                    break;
                }
                if ring.len() > 1024 {
                    return Err(unsupported("knife_path graph cycle budget"));
                }
            }
            if ring.len() < 3 || ring.iter().copied().collect::<BTreeSet<_>>().len() != ring.len() {
                return Err(unsupported("knife_path produces a dangling or pinched cut"));
            }
            let area = ring
                .iter()
                .enumerate()
                .map(|(i, v)| cross2(xy[v], xy[&ring[(i + 1) % ring.len()]]))
                .sum::<f64>()
                * 0.5;
            if area.abs() <= space.scale * space.scale * 1e-12 {
                return Err(unsupported("knife_path produces a degenerate cell"));
            }
            // A left-side probe is bounded by the nearest other graph segment.
            let a = xy[&ring[0]];
            let b = xy[&ring[1]];
            let d = minus(b, a);
            let len = length(d);
            let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
            let clearance = pairs
                .iter()
                .filter(|p| **p != key([ring[0], ring[1]]))
                .map(|p| distance(mid, xy[&p[0]], xy[&p[1]]))
                .fold(len, f64::min);
            if clearance <= space.scale * 1e-12 {
                return Err(unsupported(
                    "knife_path cell has insufficient numerical clearance",
                ));
            }
            let step = clearance.min(len) * 1e-4;
            let probe = [mid[0] - d[1] / len * step, mid[1] + d[0] / len * step];
            if in_face(probe, &space.rings) {
                output.push((ring, area, probe));
            }
        }
    }
    Ok(output)
}

pub(crate) fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    points: &[[f32; 3]],
) -> Result<OperationPlan, ModelError> {
    build_internal(source, faces, points, None)
}

/// Only surface_trace supplies these exact face-owned points. Plane clipping
/// stays in f64; the ordinary knife public path still starts from f32 points.
pub(crate) fn build_traced(
    source: &PolyMesh,
    faces: &[FaceId],
    points: &[[f64; 3]],
    owners: &[FaceId],
) -> Result<OperationPlan, ModelError> {
    if owners.len() + 1 != points.len() || owners.iter().any(|id| !faces.contains(id)) {
        return Err(invalid("surface trace ownership mismatch"));
    }
    let rounded = points
        .iter()
        .map(|p| p.map(|x| x as f32))
        .collect::<Vec<_>>();
    build_internal(source, faces, &rounded, Some((points, owners)))
}

type ExactTrace<'a> = (&'a [[f64; 3]], &'a [FaceId]);
fn build_internal(
    source: &PolyMesh,
    faces: &[FaceId],
    points: &[[f32; 3]],
    exact: Option<ExactTrace<'_>>,
) -> Result<OperationPlan, ModelError> {
    if faces.is_empty()
        || faces.len() > 128
        || points.len() < 2
        || points.len() > 65
        || points.iter().flatten().any(|x| !x.is_finite())
    {
        return Err(invalid(
            "knife_path requires 1..128 faces and 2..65 finite points",
        ));
    }
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    if selected.len() != faces.len() || selected.iter().any(|id| !source.faces.contains_key(id)) {
        return Err(invalid("knife_path requires unique live faces"));
    }
    dissolve::preflight(source)?;
    let spaces = selected
        .iter()
        .map(|&id| Ok((id, FaceSpace::new(source, id)?)))
        .collect::<Result<BTreeMap<_, _>, ModelError>>()?;
    let scale = spaces.values().map(|f| f.scale).fold(0., f64::max);
    let closed = points.first() == points.last();
    if closed && points.len() < 4 {
        return Err(invalid("closed knife_path needs at least three segments"));
    }
    simple(points, closed, scale)?;
    let lifted = points.iter().map(|p| p.map(f64::from)).collect::<Vec<_>>();
    let (trace_points, owners) = exact.map_or((lifted.as_slice(), None), |(p, o)| (p, Some(o)));
    let pieces = trace(source, &spaces, trace_points, owners)?;
    if let Some((exact_points, _)) = exact {
        for (p, q) in exact_points.iter().zip(points) {
            boundary_extrude::represented(*p, scale)?;
            if p.iter()
                .zip(q)
                .any(|(a, b)| (*a - f64::from(*b)).abs() > scale * 2e-6)
            {
                return Err(unsupported(
                    "surface_trace f32 endpoint error exceeds local bound",
                ));
            }
        }
    }
    let mut mesh = source.clone();
    let mut nodes = Nodes {
        cuts: BTreeMap::new(),
        bends: BTreeMap::new(),
        inserted: vec![],
        closed,
    };
    let mut paths = BTreeMap::<FaceId, BTreeSet<[VertexId; 2]>>::new();
    let mut cut_pairs = BTreeSet::new();
    for p in &pieces {
        let a = nodes.node(source, &mut mesh, points, p.segment, &p.start)?;
        let b = nodes.node(source, &mut mesh, points, p.segment, &p.end)?;
        if a == b || !paths.entry(p.face).or_default().insert(key([a, b])) {
            return Err(unsupported(
                "knife_path contains overlapping or collapsed face pieces",
            ));
        }
        cut_pairs.insert(key([a, b]));
    }
    if nodes.inserted.len() > 1024 {
        return Err(unsupported("knife_path exceeds 1024 inserted vertices"));
    }
    if !closed {
        let mut selected_incidence = BTreeMap::<[VertexId; 2], usize>::new();
        for id in &selected {
            let f = &source.faces[id];
            for (i, j) in f.boundary_corner_pairs()? {
                *selected_incidence
                    .entry(key([f.vertices[i], f.vertices[j]]))
                    .or_default() += 1;
            }
        }
        for index in [0, points.len() - 1] {
            let endpoint = points[index];
            let found = nodes.cuts.iter().any(|(edge, cuts)| {
                selected_incidence[edge] == 1
                    && cuts.iter().any(|&(_, v)| {
                        let d = sub(mesh.vertices[&v], endpoint);
                        dot(d, d) <= scale * scale * 1e-14
                    })
            });
            if !found {
                return Err(unsupported(
                    "open knife_path endpoints must lie on selected patch boundaries",
                ));
            }
        }
    }
    for values in nodes.cuts.values_mut() {
        values.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    let mut policies = BTreeMap::new();
    for e in source.edges.values() {
        if let Some(cuts) = nodes.cuts.get(&key(e.vertices)) {
            let pair = key(e.vertices);
            let chain = std::iter::once(pair[0])
                .chain(cuts.iter().map(|x| x.1))
                .chain([pair[1]])
                .collect::<Vec<_>>();
            for w in chain.windows(2) {
                policies.insert(key([w[0], w[1]]), (e.seam, e.crease));
            }
        }
    }
    let mut changed = vec![];
    let mut children = vec![];
    let mut provenance = BTreeMap::new();
    for (&id, f) in &source.faces {
        let has_cuts = f.boundary_corner_pairs()?.iter().any(|&(i, j)| {
            nodes
                .cuts
                .contains_key(&key([f.vertices[i], f.vertices[j]]))
        });
        if !has_cuts && !paths.contains_key(&id) {
            continue;
        }
        if f.quad_diagonal.is_some() {
            return Err(unsupported(
                "knife_path cannot conform an incident explicit warped quad",
            ));
        }
        dissolve::affine_face(source, id).map_err(|e| {
            unsupported(format!(
                "knife_path incident face requires affine corner fields: {e}"
            ))
        })?;
        let mut vertices = vec![];
        let mut weights = vec![];
        let mut starts = vec![];
        for (ri, range) in f.ring_ranges()?.into_iter().enumerate() {
            if ri > 0 {
                starts.push(vertices.len() as u32);
            }
            let begin = vertices.len();
            for i in range.clone() {
                let j = if i + 1 == range.end {
                    range.start
                } else {
                    i + 1
                };
                vertices.push(f.vertices[i]);
                weights.push(vec![(i, 1.)]);
                let pair = key([f.vertices[i], f.vertices[j]]);
                if let Some(cuts) = nodes.cuts.get(&pair) {
                    let mut samples = cuts.clone();
                    if f.vertices[i] != pair[0] {
                        samples.reverse();
                    }
                    for (t, v) in samples {
                        let t = if f.vertices[i] == pair[0] { t } else { 1. - t };
                        vertices.push(v);
                        weights.push(vec![(i, (1. - t) as f32), (j, t as f32)]);
                    }
                }
            }
            if vertices.len() - begin > 64 {
                return Err(unsupported(
                    "knife_path conformed boundary exceeds 64 corners",
                ));
            }
        }
        if let Some(path) = paths.get(&id) {
            let space = &spaces[&id];
            let mut graph = path.clone();
            let mut ends = starts.iter().map(|&n| n as usize).collect::<Vec<_>>();
            ends.push(vertices.len());
            let mut begin = 0;
            for end in ends {
                for i in begin..end {
                    graph.insert(key([
                        vertices[i],
                        vertices[if i + 1 == end { begin } else { i + 1 }],
                    ]));
                }
                begin = end;
            }
            let loops = cycles(&mesh, space, &graph)?;
            let mut outer = loops
                .iter()
                .filter(|(_, area, _)| *area > 0.)
                .map(|(ring, area, _)| (ring.clone(), *area, Vec::<Vec<VertexId>>::new()))
                .collect::<Vec<_>>();
            for (ring, area, probe) in loops.iter().filter(|(_, area, _)| *area < 0.) {
                let parent = outer
                    .iter()
                    .enumerate()
                    .filter(|(_, out)| {
                        inside(
                            *probe,
                            &out.0
                                .iter()
                                .map(|v| space.frame.project(mesh.vertices[v]))
                                .collect::<Vec<_>>(),
                        )
                    })
                    .min_by(|a, b| a.1.1.total_cmp(&b.1.1))
                    .map(|(i, _)| i)
                    .ok_or_else(|| unsupported("knife_path hole has no containing output cell"))?;
                let _ = area;
                outer[parent].2.push(ring.clone());
            }
            if outer.is_empty() {
                return Err(unsupported("knife_path produced no cells"));
            }
            mesh.faces.remove(&id);
            mesh.game_attributes.uv1.remove(&id);
            mesh.game_attributes.colors.remove(&id);
            for (ring, _, holes) in outer {
                if ring.len() > 64 || holes.len() > 16 || holes.iter().any(|r| r.len() > 64) {
                    return Err(unsupported(
                        "knife_path output cell exceeds 64 corners per ring or 16 holes",
                    ));
                }
                let mut out = f.clone();
                out.vertices = ring;
                out.hole_starts = vec![];
                out.hole_names = vec![];
                for (hi, hole) in holes.into_iter().enumerate() {
                    out.hole_starts.push(out.vertices.len() as u32);
                    let old = f
                        .ring_ranges()?
                        .into_iter()
                        .skip(1)
                        .enumerate()
                        .find(|(_, range)| {
                            f.vertices[range.clone()].iter().all(|v| hole.contains(v))
                        })
                        .map(|(i, _)| f.hole_names[i].clone());
                    let mut name = old.unwrap_or_else(|| format!("knife_hole_{hi}"));
                    while out.hole_names.contains(&name) {
                        name.push('_');
                    }
                    out.hole_names.push(name);
                    out.vertices.extend(hole);
                }
                let samples = out
                    .vertices
                    .iter()
                    .map(|v| space.frame.project(mesh.vertices[v]).map(|x| x as f32))
                    .collect::<Vec<_>>();
                let mut stencils =
                    profile_pocket::sample_weights(source, id, &space.frame, &samples)?;
                // Retained corners keep their authored bit patterns exactly.
                for (v, w) in out.vertices.iter().zip(&mut stencils) {
                    if let Some(i) = f.vertices.iter().position(|p| p == v) {
                        *w = vec![(i, 1.)];
                    }
                }
                out.corner_uvs = stencils
                    .iter()
                    .map(|w| attribute_transfer::weighted(&f.corner_uvs, w))
                    .collect();
                let child = FaceId(alloc(&mut mesh)?);
                mesh.faces.insert(child, out);
                attribute_transfer::corners(source, &mut mesh, id, child, &stencils);
                provenance.insert(child, vec![id]);
                children.push(child);
                changed.push(child);
            }
        } else {
            let out = mesh.faces.get_mut(&id).unwrap();
            out.vertices = vertices;
            out.hole_starts = starts;
            out.corner_uvs = weights
                .iter()
                .map(|w| attribute_transfer::weighted(&f.corner_uvs, w))
                .collect();
            attribute_transfer::corners(source, &mut mesh, id, id, &weights);
            provenance.insert(id, vec![id]);
            changed.push(id);
        }
    }
    if mesh.faces.len() > 8192 || mesh.vertices.len() > 32768 {
        return Err(unsupported(
            "knife_path candidate exceeds 8192 faces or 32768 vertices",
        ));
    }
    rebuild_edges(&mut mesh)?;
    for e in mesh.edges.values_mut() {
        if let Some(&(seam, crease)) = policies.get(&key(e.vertices)) {
            e.seam = seam;
            e.crease = crease;
        }
    }
    // Bound represented placement by every segment that actually uses a fresh vertex.
    let inserted = nodes.inserted.iter().copied().collect::<BTreeSet<_>>();
    for e in mesh.edges.values() {
        if !e.vertices.iter().any(|v| inserted.contains(v)) {
            continue;
        }
        let d = sub(mesh.vertices[&e.vertices[1]], mesh.vertices[&e.vertices[0]]);
        let length = dot(d, d).sqrt();
        if length <= scale * 1e-7
            || e.vertices.iter().filter(|v| inserted.contains(v)).any(|v| {
                mesh.vertices[v]
                    .iter()
                    .any(|&x| f64::from(x).abs() * f64::from(f32::EPSILON) > length * 2e-6)
            })
        {
            return Err(unsupported(
                "knife_path dimension-relative f32 placement audit failed",
            ));
        }
    }
    let triangles = mesh.faces.values().fold(0usize, |sum, f| {
        sum.saturating_add(
            f.vertices
                .len()
                .saturating_add(2 * f.hole_starts.len())
                .saturating_sub(2),
        )
    });
    if triangles > 32768 {
        return Err(unsupported("knife_path candidate exceeds 32768 triangles"));
    }
    let cut = mesh
        .edges
        .iter()
        .filter_map(|(&id, e)| cut_pairs.contains(&key(e.vertices)).then_some(id))
        .collect();
    let mut p = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("faces".into(), changed), ("cut_faces".into(), children)]),
        provenance,
    )?;
    p.edge_roles.insert("cut".into(), cut);
    p.vertex_roles.insert("inserted".into(), nodes.inserted);
    Ok(p)
}
