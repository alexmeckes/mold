//! Variable-width sampled circular turns and one shared, profiled T/Y junction.
//! Footprint triangles are disjoint, exactly covered by immutable terrain, and
//! clipped with the same rational construction used by terrain strips.
use super::*;
use num_traits::ToPrimitive;
use terrain_strip as ts;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerrainNetworkParams {
    pub nodes: Vec<TerrainNetworkNode>,
    pub edges: Vec<[usize; 2]>,
    pub profile: Vec<TerrainSectionKnot>,
    pub vertical_offset: f64,
    pub thickness: Option<f64>,
    pub junction: Option<TerrainNetworkJunction>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerrainNetworkNode {
    pub point: [f64; 2],
    pub width: f64,
    pub turn: Option<TerrainRoundedTurn>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerrainRoundedTurn {
    pub radius: f64,
    pub segments: u32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerrainSectionKnot {
    pub fraction: f64,
    pub height: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerrainNetworkJunction {
    pub radius: f64,
}
#[derive(Clone)]
struct Station {
    point: [f64; 2],
    normal: [f64; 2],
    width: f64,
    elevation: f64,
}
#[derive(Clone)]
struct Piece {
    triangle: [[f64; 3]; 3],
    junction: bool,
}
fn sub2(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}
fn add2(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] + b[0], a[1] + b[1]]
}
fn scale2(a: [f64; 2], s: f64) -> [f64; 2] {
    a.map(|v| v * s)
}
fn left(a: [f64; 2]) -> [f64; 2] {
    [-a[1], a[0]]
}
fn direction(a: [f64; 2], b: [f64; 2]) -> Result<([f64; 2], f64), ModelError> {
    let d = sub2(b, a);
    let l = d[0].hypot(d[1]);
    if !l.is_finite() || l <= 1e-8 {
        return Err(invalid(
            "terrain network edges must have finite length greater than 1e-8",
        ));
    }
    Ok((d.map(|v| v / l), l))
}
fn section(s: &Station, profile: &[TerrainSectionKnot]) -> Vec<[f64; 3]> {
    profile
        .iter()
        .map(|k| {
            let p = add2(s.point, scale2(s.normal, s.width * 0.5 * k.fraction));
            [p[0], p[1], s.elevation + k.height]
        })
        .collect()
}
fn piece(out: &mut Vec<Piece>, triangle: [[f64; 3]; 3], junction: bool) -> Result<(), ModelError> {
    let xy = triangle.map(|v| [v[0], v[1]]);
    if triangle.iter().flatten().any(|v| !v.is_finite())
        || ts::orient(xy[0], xy[1], xy[2]) <= 0
        || ts::area(&xy) <= 1e-12
    {
        return Err(unsupported(
            "terrain network section folds or creates a degenerate footprint triangle",
        ));
    }
    if out.len() >= 1024 {
        return Err(unsupported(
            "terrain network exceeds 1024 footprint triangles",
        ));
    }
    out.push(Piece { triangle, junction });
    Ok(())
}
fn layout(p: &TerrainNetworkParams, elevations: Option<&[f64]>) -> Result<Vec<Piece>, ModelError> {
    if !(2..=16).contains(&p.nodes.len())
        || p.edges.len() != p.nodes.len() - 1
        || p.nodes.iter().any(|n| {
            n.point.iter().any(|v| !v.is_finite()) || !n.width.is_finite() || n.width <= 0.
        })
        || !p.vertical_offset.is_finite()
        || p.thickness.is_some_and(|v| !v.is_finite() || v <= 0.)
    {
        return Err(invalid(
            "terrain network requires 2..16 finite positive-width nodes, a tree, and positive optional thickness",
        ));
    }
    if !(3..=9).contains(&p.profile.len())
        || p.profile
            .iter()
            .any(|k| !k.fraction.is_finite() || !k.height.is_finite())
        || p.profile[0].fraction != -1.
        || p.profile.last().unwrap().fraction != 1.
        || !p.profile.iter().any(|k| k.fraction == 0.)
        || p.profile.windows(2).any(|w| w[0].fraction >= w[1].fraction)
    {
        return Err(invalid(
            "terrain network profile requires 3..9 strictly increasing finite fractions spanning [-1,1] with a zero knot",
        ));
    }
    let mut graph = vec![Vec::new(); p.nodes.len()];
    let mut edges = BTreeSet::new();
    for &[a, b] in &p.edges {
        if a >= p.nodes.len()
            || b >= p.nodes.len()
            || a == b
            || !edges.insert(if a < b { [a, b] } else { [b, a] })
        {
            return Err(invalid(
                "terrain network edges must be unique distinct valid node pairs",
            ));
        }
        direction(p.nodes[a].point, p.nodes[b].point)?;
        graph[a].push(b);
        graph[b].push(a);
    }
    if graph.iter().any(|g| g.is_empty() || g.len() > 3) {
        return Err(unsupported("terrain network nodes require degree 1..3"));
    }
    let mut seen = BTreeSet::new();
    let mut stack = vec![0];
    while let Some(v) = stack.pop() {
        if seen.insert(v) {
            stack.extend(graph[v].iter().copied());
        }
    }
    if seen.len() != p.nodes.len() {
        return Err(invalid("terrain network must be one connected tree"));
    }
    let branches = graph
        .iter()
        .enumerate()
        .filter(|(_, g)| g.len() == 3)
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    if branches.len() > 1 {
        return Err(unsupported(
            "terrain network supports at most one T/Y junction",
        ));
    }
    let branch = branches.first().copied();
    if branch.is_some() != p.junction.is_some() {
        return Err(invalid(
            "terrain network requires junction controls exactly when one degree-three node exists",
        ));
    }
    if let Some(j) = &p.junction {
        if !j.radius.is_finite() || j.radius <= p.nodes[branch.unwrap()].width * 0.5 {
            return Err(invalid(
                "terrain junction radius must exceed half its node width",
            ));
        }
        for (a, b) in p.profile.iter().zip(p.profile.iter().rev()) {
            if a.fraction != -b.fraction || a.height != b.height {
                return Err(unsupported(
                    "branched terrain networks require an exactly symmetric transverse profile",
                ));
            }
        }
    }
    let mut trims = vec![BTreeMap::<usize, f64>::new(); p.nodes.len()];
    for (i, n) in p.nodes.iter().enumerate() {
        if let Some(t) = &n.turn {
            if graph[i].len() != 2
                || !t.radius.is_finite()
                || t.radius <= n.width * 0.5
                || !(1..=16).contains(&t.segments)
            {
                return Err(invalid(
                    "rounded turns require degree two, radius greater than half width, and 1..16 segments",
                ));
            }
            let a = graph[i][0];
            let b = graph[i][1];
            let (u, _) = direction(p.nodes[a].point, n.point)?;
            let (v, _) = direction(n.point, p.nodes[b].point)?;
            let phi = ts::cross2(u, v).atan2(u[0] * v[0] + u[1] * v[1]);
            if phi.abs() <= 1e-6 || phi.abs() > std::f64::consts::PI * 5. / 6. {
                return Err(unsupported(
                    "rounded turn angle must be in (1e-6,150 degrees]",
                ));
            }
            let cut = t.radius * (phi.abs() * 0.5).tan();
            trims[i].insert(a, cut);
            trims[i].insert(b, cut);
        } else if graph[i].len() == 2 {
            let a = graph[i][0];
            let b = graph[i][1];
            let (u, _) = direction(p.nodes[a].point, n.point)?;
            let (v, _) = direction(n.point, p.nodes[b].point)?;
            if ts::orient(p.nodes[a].point, n.point, p.nodes[b].point) != 0
                || u[0] * v[0] + u[1] * v[1] <= 0.
            {
                return Err(unsupported(
                    "nonstraight degree-two nodes require explicit rounded turn controls",
                ));
            }
        }
        if branch == Some(i) {
            let r = p.junction.as_ref().unwrap().radius;
            for &j in &graph[i] {
                trims[i].insert(j, r);
            }
        }
    }
    for &[a, b] in &p.edges {
        let (_, length) = direction(p.nodes[a].point, p.nodes[b].point)?;
        if trims[a].get(&b).copied().unwrap_or(0.) + trims[b].get(&a).copied().unwrap_or(0.)
            >= length
        {
            return Err(unsupported(
                "terrain network turn/junction trims overlap along an edge",
            ));
        }
    }
    let start = branch.unwrap_or_else(|| graph.iter().position(|g| g.len() == 1).unwrap());
    let mut routes = Vec::new();
    for &next in &graph[start] {
        let mut route = vec![start, next];
        while graph[*route.last().unwrap()].len() == 2 {
            let here = *route.last().unwrap();
            let previous = route[route.len() - 2];
            let next = *graph[here].iter().find(|&&v| v != previous).unwrap();
            route.push(next);
        }
        routes.push(route);
    }
    let mut pieces = Vec::new();
    let mut ports = Vec::new();
    let mut total_stations = 0;
    for route in routes {
        let mut stations = Vec::new();
        for (k, &i) in route.iter().enumerate() {
            let n = &p.nodes[i];
            if k == 0 || k == route.len() - 1 {
                let other = if k == 0 { route[1] } else { route[k - 1] };
                let (outward, _) = direction(n.point, p.nodes[other].point)?;
                let point = add2(
                    n.point,
                    scale2(outward, trims[i].get(&other).copied().unwrap_or(0.)),
                );
                let tangent = if k == 0 {
                    outward
                } else {
                    scale2(outward, -1.)
                };
                stations.push(Station {
                    point,
                    normal: left(tangent),
                    width: n.width,
                    elevation: elevations.map_or(0., |e| e[i]),
                });
            } else if let Some(t) = &n.turn {
                let a = route[k - 1];
                let b = route[k + 1];
                let (u, _) = direction(p.nodes[a].point, n.point)?;
                let (v, _) = direction(n.point, p.nodes[b].point)?;
                let phi = ts::cross2(u, v).atan2(u[0] * v[0] + u[1] * v[1]);
                let cut = trims[i][&a];
                let first = add2(n.point, scale2(u, -cut));
                let last = add2(n.point, scale2(v, cut));
                let center = add2(first, scale2(left(u), phi.signum() * t.radius));
                let radial = sub2(first, center);
                for j in 0..=t.segments {
                    let angle = phi * f64::from(j) / f64::from(t.segments);
                    let (s, c) = angle.sin_cos();
                    let rotate = |v: [f64; 2]| [c * v[0] - s * v[1], s * v[0] + c * v[1]];
                    let point = if j == 0 {
                        first
                    } else if j == t.segments {
                        last
                    } else {
                        add2(center, rotate(radial))
                    };
                    let tangent = if j == 0 {
                        u
                    } else if j == t.segments {
                        v
                    } else {
                        rotate(u)
                    };
                    let elevation = elevations.map_or(0., |e| {
                        let (_, incoming) = direction(p.nodes[a].point, n.point).unwrap();
                        let (_, outgoing) = direction(n.point, p.nodes[b].point).unwrap();
                        let first = e[i] + (e[a] - e[i]) * cut / incoming;
                        let last = e[i] + (e[b] - e[i]) * cut / outgoing;
                        first + (last - first) * f64::from(j) / f64::from(t.segments)
                    });
                    stations.push(Station {
                        point,
                        normal: left(tangent),
                        width: n.width,
                        elevation,
                    });
                }
            } else {
                let (d, _) = direction(p.nodes[route[k - 1]].point, p.nodes[route[k + 1]].point)?;
                stations.push(Station {
                    point: n.point,
                    normal: left(d),
                    width: n.width,
                    elevation: elevations.map_or(0., |e| e[i]),
                });
            }
        }
        total_stations += stations.len();
        if total_stations > 96 {
            return Err(unsupported("terrain network exceeds 96 sampled stations"));
        }
        if branch.is_some() {
            ports.push(section(&stations[0], &p.profile));
        }
        for w in stations.windows(2) {
            let a = section(&w[0], &p.profile);
            let b = section(&w[1], &p.profile);
            for k in 0..p.profile.len() - 1 {
                piece(&mut pieces, [a[k], b[k], b[k + 1]], false)?;
                piece(&mut pieces, [a[k], b[k + 1], a[k + 1]], false)?;
            }
        }
    }
    if let Some(i) = branch {
        let origin = p.nodes[i].point;
        ports.sort_by(|a, b| {
            let midpoint = |p: &Vec<[f64; 3]>| {
                [
                    (p[0][0] + p.last().unwrap()[0]) * 0.5 - origin[0],
                    (p[0][1] + p.last().unwrap()[1]) * 0.5 - origin[1],
                ]
            };
            let a = midpoint(a);
            let b = midpoint(b);
            a[1].atan2(a[0]).total_cmp(&b[1].atan2(b[0]))
        });
        let ring = ports.into_iter().flatten().collect::<Vec<_>>();
        let height = p.profile.iter().find(|k| k.fraction == 0.).unwrap().height;
        let center = [origin[0], origin[1], height];
        for k in 0..ring.len() {
            piece(
                &mut pieces,
                [center, ring[k], ring[(k + 1) % ring.len()]],
                true,
            )?;
        }
    }
    for (i, a) in pieces.iter().enumerate() {
        let a = a.triangle.map(|p| [p[0], p[1]]);
        for b in &pieces[..i] {
            let b = b.triangle.map(|p| [p[0], p[1]]);
            if ts::interiors_overlap(&a, &b) {
                return Err(unsupported(
                    "terrain network footprints overlap; increase arm separation or turn radius",
                ));
            }
        }
    }
    Ok(pieces)
}

pub(crate) fn plan(
    source: &PolyMesh,
    faces: &[FaceId],
    p: &TerrainNetworkParams,
) -> Result<OperationPlan, ModelError> {
    plan_with_elevations(source, faces, p, None)
}
pub(crate) fn plan_with_elevations(
    source: &PolyMesh,
    faces: &[FaceId],
    p: &TerrainNetworkParams,
    elevations: Option<&[f64]>,
) -> Result<OperationPlan, ModelError> {
    if let Some(e) = elevations
        && (e.len() != p.nodes.len() || e.iter().any(|v| !v.is_finite()) || p.junction.is_some())
    {
        return Err(invalid(
            "corridor requires finite elevations matching chain nodes and no junction",
        ));
    }
    let pieces = layout(p, elevations)?;
    let terrain = ts::terrain(source, faces)?;
    let mut mesh = source.clone();
    let mut vertices = Vec::<([f64; 3], VertexId)>::new();
    let mut exact_vertices = BTreeMap::<ts::RationalPoint, (ts::Rational, VertexId)>::new();
    let mut represented_xy = BTreeMap::<[u32; 2], ts::RationalPoint>::new();
    let mut top = Vec::new();
    let mut arms = Vec::new();
    let mut junction = Vec::new();
    for piece in pieces {
        let q = piece.triangle.map(|v| [v[0], v[1]]);
        let polygons = ts::exact_polygons(&q, &terrain).ok_or_else(|| {
            unsupported("terrain network footprint is not completely covered by terrain")
        })?;
        for (index, polygon) in polygons {
            if polygon.len() < 3
                || ts::rational_area(&polygon)
                    .to_f64()
                    .is_none_or(|v| v <= 1e-12)
            {
                return Err(unsupported(
                    "terrain network crossing creates an unrepresentable sliver",
                ));
            }
            let mut ids = Vec::new();
            for xy in polygon {
                let exact_height = if elevations.is_some() {
                    ts::rational_height(&xy, piece.triangle)
                } else {
                    ts::rational_height(&xy, terrain[index])
                        + ts::rational_height(&xy, piece.triangle)
                };
                let z = exact_height
                    .to_f64()
                    .ok_or_else(|| unsupported("terrain network height is not representable"))?
                    + p.vertical_offset;
                let xyz = [
                    xy[0]
                        .to_f64()
                        .ok_or_else(|| unsupported("terrain network X is not representable"))?,
                    xy[1]
                        .to_f64()
                        .ok_or_else(|| unsupported("terrain network Y is not representable"))?,
                    z,
                ];
                let represented = xyz.map(|v| v as f32);
                if represented.iter().any(|v| !v.is_finite()) {
                    return Err(unsupported(
                        "terrain network exceeds ordinary represented coordinates",
                    ));
                }
                let xy_bits =
                    [represented[0], represented[1]].map(|v| if v == 0. { 0 } else { v.to_bits() });
                if represented_xy
                    .get(&xy_bits)
                    .is_some_and(|previous| previous != &xy)
                {
                    return Err(unsupported(
                        "terrain network distinct authored XY coordinates collapse at ordinary representation",
                    ));
                }
                let id = if let Some((previous, id)) = exact_vertices.get(&xy) {
                    if previous != &exact_height {
                        return Err(unsupported(
                            "terrain network profile has inconsistent heights at a shared exact XY point",
                        ));
                    }
                    *id
                } else {
                    let id = add_vertex(&mut mesh, represented)?;
                    represented_xy.insert(xy_bits, xy.clone());
                    exact_vertices.insert(xy, (exact_height, id));
                    vertices.push((xyz, id));
                    id
                };
                ids.push(id);
            }
            ids.dedup();
            if ids.len() > 1 && ids[0] == ids[ids.len() - 1] {
                ids.pop();
            }
            if ids.len() < 3 {
                return Err(unsupported(
                    "terrain network crossing collapses at ordinary representation",
                ));
            }
            for i in 1..ids.len() - 1 {
                let v = vec![ids[0], ids[i], ids[i + 1]];
                let uv = v
                    .iter()
                    .map(|v| {
                        let p = mesh.vertices[v];
                        [p[0], p[1]]
                    })
                    .collect();
                let f = add_face(&mut mesh, v, uv, 0)?;
                top.push(f);
                if piece.junction {
                    junction.push(f)
                } else {
                    arms.push(f)
                }
                if top.len() > 16384 {
                    return Err(unsupported("terrain network exceeds 16384 top triangles"));
                }
            }
        }
    }
    ts::audit_top_disk(&mesh, &top)?;
    let mut bottom = Vec::new();
    let mut sides = Vec::new();
    if let Some(thickness) = p.thickness {
        let mut lower = BTreeMap::new();
        for &(v, id) in &vertices {
            let p = [v[0] as f32, v[1] as f32, (v[2] - thickness) as f32];
            if p.iter().any(|v| !v.is_finite()) {
                return Err(unsupported(
                    "terrain network bottom exceeds ordinary representation",
                ));
            }
            lower.insert(id, add_vertex(&mut mesh, p)?);
        }
        let mut boundary = BTreeMap::<[VertexId; 2], Vec<[VertexId; 2]>>::new();
        for &f in &top {
            let face = mesh.faces[&f].clone();
            bottom.push(add_face(
                &mut mesh,
                face.vertices.iter().rev().map(|v| lower[v]).collect(),
                face.corner_uvs.iter().rev().copied().collect(),
                0,
            )?);
            for i in 0..3 {
                let e = [face.vertices[i], face.vertices[(i + 1) % 3]];
                boundary.entry(key(e)).or_default().push(e);
            }
        }
        for edges in boundary.values() {
            if let [edge] = edges.as_slice() {
                let [a, b] = *edge;
                sides.push(add_face(
                    &mut mesh,
                    vec![b, a, lower[&a], lower[&b]],
                    vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
                    0,
                )?);
            }
        }
    }
    let all_faces = top
        .iter()
        .chain(&bottom)
        .chain(&sides)
        .copied()
        .collect::<Vec<_>>();
    rebuild_edges(&mut mesh)?;
    detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([
            ("faces".into(), all_faces),
            ("top".into(), top),
            ("arms".into(), arms),
            ("junction".into(), junction),
            ("bottom".into(), bottom),
            ("sides".into(), sides),
        ]),
        BTreeMap::new(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn flat() -> PolyMesh {
        let mut m = PolyMesh::default();
        let v = [[-6., -6., 0.], [6., -6., 0.], [6., 6., 0.], [-6., 6., 0.]]
            .map(|p| add_vertex(&mut m, p).unwrap());
        for ids in [vec![v[0], v[1], v[2]], vec![v[0], v[2], v[3]]] {
            let f = add_face(&mut m, ids, vec![[0., 0.], [1., 0.], [1., 1.]], 7).unwrap();
            m.game_attributes.uv1.insert(f, vec![[0.25, 0.5]; 3]);
            m.game_attributes
                .colors
                .insert(f, vec![[0.2, 0.4, 0.6, 1.]; 3]);
        }
        rebuild_edges(&mut m).unwrap();
        m
    }
    fn node(point: [f64; 2], width: f64) -> TerrainNetworkNode {
        TerrainNetworkNode {
            point,
            width,
            turn: None,
        }
    }
    fn profile() -> Vec<TerrainSectionKnot> {
        vec![
            TerrainSectionKnot {
                fraction: -1.,
                height: 0.1,
            },
            TerrainSectionKnot {
                fraction: 0.,
                height: 0.,
            },
            TerrainSectionKnot {
                fraction: 1.,
                height: 0.1,
            },
        ]
    }
    fn straight() -> TerrainNetworkParams {
        TerrainNetworkParams {
            nodes: vec![node([-2., 0.], 1.), node([2., 0.], 2.)],
            edges: vec![[0, 1]],
            profile: profile(),
            vertical_offset: 0.5,
            thickness: Some(0.25),
            junction: None,
        }
    }
    fn curved() -> TerrainNetworkParams {
        let mut p = straight();
        p.nodes = vec![
            node([-3., -2.], 1.),
            node([0., -2.], 1.2),
            node([0., 2.], 1.6),
        ];
        p.nodes[1].turn = Some(TerrainRoundedTurn {
            radius: 1.25,
            segments: 4,
        });
        p.edges = vec![[0, 1], [1, 2]];
        p
    }
    fn branched() -> TerrainNetworkParams {
        let mut p = straight();
        p.nodes = vec![
            node([0., 0.], 0.7),
            node([-3., -3.], 0.7),
            node([3., -3.], 1.),
            node([0., 4.], 0.8),
        ];
        p.edges = vec![[0, 1], [0, 2], [0, 3]];
        p.profile = vec![
            TerrainSectionKnot {
                fraction: -1.,
                height: 0.15,
            },
            TerrainSectionKnot {
                fraction: -0.6,
                height: 0.,
            },
            TerrainSectionKnot {
                fraction: 0.,
                height: 0.,
            },
            TerrainSectionKnot {
                fraction: 0.6,
                height: 0.,
            },
            TerrainSectionKnot {
                fraction: 1.,
                height: 0.15,
            },
        ];
        p.junction = Some(TerrainNetworkJunction { radius: 1. });
        p
    }
    fn generated_volume(p: &OperationPlan) -> f64 {
        let faces = p.output_roles["top"]
            .iter()
            .chain(&p.output_roles["bottom"])
            .chain(&p.output_roles["sides"])
            .copied()
            .collect::<BTreeSet<_>>();
        let t = triangulate(&p.topology).unwrap();
        t.mesh
            .triangles
            .iter()
            .enumerate()
            .filter(|(i, _)| faces.contains(&t.triangle_faces[*i]))
            .map(|(_, tri)| {
                let [a, b, c] = tri.map(|v| t.mesh.positions[v as usize].map(f64::from));
                (a[0] * (b[1] * c[2] - b[2] * c[1])
                    + a[1] * (b[2] * c[0] - b[0] * c[2])
                    + a[2] * (b[0] * c[1] - b[1] * c[0]))
                    / 6.
            })
            .sum()
    }
    #[test]
    fn variable_width_profile_and_closed_volume_preserve_source_attributes() {
        let source = flat();
        let faces = source.faces.keys().copied().collect::<Vec<_>>();
        let p = plan(&source, &faces, &straight()).unwrap();
        assert!((generated_volume(&p) - 1.5).abs() < 1e-5);
        ts::audit_top_disk(&p.topology, &p.output_roles["top"]).unwrap();
        for (id, face) in &source.faces {
            assert_eq!(&p.topology.faces[id], face);
        }
        assert_eq!(p.topology.game_attributes, source.game_attributes);
        for (id, v) in &source.vertices {
            assert_eq!(&p.topology.vertices[id], v);
        }
        let xyz = p.output_roles["top"]
            .iter()
            .flat_map(|f| p.topology.faces[f].vertices.iter())
            .map(|v| p.topology.vertices[v])
            .collect::<Vec<_>>();
        for expected in [
            [-2., -0.5, 0.6],
            [-2., 0.5, 0.6],
            [2., -1., 0.6],
            [2., 1., 0.6],
            [-2., 0., 0.5],
            [2., 0., 0.5],
        ] {
            assert!(
                xyz.iter()
                    .any(|v| v.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-6))
            );
        }
    }
    #[test]
    fn rounded_turn_has_authored_centerline_and_inner_outer_radius_witnesses() {
        let p = curved();
        let pieces = layout(&p, None).unwrap();
        let points = pieces.iter().flat_map(|p| p.triangle).collect::<Vec<_>>();
        let center = [-1.25, -0.75];
        let s = std::f64::consts::FRAC_1_SQRT_2;
        for radius in [0.65, 1.25, 1.85] {
            let expected = [center[0] + radius * s, center[1] - radius * s];
            assert!(
                points
                    .iter()
                    .any(|p| (p[0] - expected[0]).hypot(p[1] - expected[1]) < 1e-12)
            );
        }
        let source = flat();
        let faces = source.faces.keys().copied().collect::<Vec<_>>();
        let result = plan(&source, &faces, &p).unwrap();
        assert!(generated_volume(&result) > 0.);
        assert!(result.output_roles["junction"].is_empty());
    }
    #[test]
    fn y_junction_is_one_disk_and_shared_profiled_closed_body() {
        let params = branched();
        let layout = layout(&params, None).unwrap();
        let junction = layout.iter().filter(|p| p.junction).collect::<Vec<_>>();
        assert!(!junction.is_empty());
        assert!(junction.iter().all(|p| p.triangle[0] == [0., 0., 0.]));
        assert!(
            junction
                .iter()
                .any(|p| p.triangle.iter().all(|v| v[2] == 0.))
        );
        let source = flat();
        let faces = source.faces.keys().copied().collect::<Vec<_>>();
        let result = plan(&source, &faces, &params).unwrap();
        ts::audit_top_disk(&result.topology, &result.output_roles["top"]).unwrap();
        assert!(!result.output_roles["junction"].is_empty());
        assert!(generated_volume(&result) > 0.);
        let generated = result.output_roles["top"]
            .iter()
            .chain(&result.output_roles["bottom"])
            .chain(&result.output_roles["sides"]);
        let mut edges = BTreeMap::<[VertexId; 2], usize>::new();
        for f in generated {
            let face = &result.topology.faces[f];
            for (a, b) in face.boundary_corner_pairs().unwrap() {
                *edges
                    .entry(key([face.vertices[a], face.vertices[b]]))
                    .or_default() += 1;
            }
        }
        assert!(edges.values().all(|&count| count == 2));
    }
    #[test]
    fn distinct_exact_xy_may_not_weld_after_f32_rounding() {
        let mut p = straight();
        p.nodes = vec![node([-2., 1.], 1e-8), node([2., 1.], 1e-8)];
        let source = flat();
        let faces = source.faces.keys().copied().collect::<Vec<_>>();
        let error = plan(&source, &faces, &p).unwrap_err().to_string();
        assert!(error.contains("distinct authored XY"), "{error}");
    }
    #[test]
    fn invalid_turn_folds_misses_and_junctions_reject() {
        let mut p = curved();
        p.nodes[1].turn.as_mut().unwrap().radius = 10.;
        assert!(layout(&p, None).is_err());
        let mut p = branched();
        p.profile[0].height = 0.2;
        assert!(layout(&p, None).is_err());
        let mut p = branched();
        p.nodes[2].point = [-2., -3.];
        assert!(layout(&p, None).is_err());
        let source = flat();
        let faces = source.faces.keys().copied().collect::<Vec<_>>();
        let mut p = straight();
        p.nodes[1].point = [6. + f64::EPSILON * 4., 0.];
        assert!(plan(&source, &faces, &p).is_err());
    }
}
