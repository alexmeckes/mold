use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "AuthoredSurfaceProfileFinishedParams")]
pub struct FinishedParams<S = f64> {
    pub base: Params<S>,
    pub interior: Option<InteriorFill<S>>,
    pub junction: Option<JunctionBlend<S>>,
    pub endings: Vec<Ending<S>>,
    pub outlets: Vec<Outlet<S>>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "AuthoredSurfaceProfileInteriorFill")]
pub struct InteriorFill<S = f64> {
    pub rows: u32,
    pub pole: [S; 3],
    pub guides: Vec<InteriorGuide<S>>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "AuthoredSurfaceProfileInteriorGuide")]
pub struct InteriorGuide<S = f64> {
    pub boundary_station: u32,
    pub control: [S; 3],
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "AuthoredSurfaceProfileJunctionBlend")]
pub struct JunctionBlend<S = f64> {
    pub radius: S,
    pub support_spacing: S,
    pub pole_offset: [S; 2],
    pub segments: u32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EndingStyle {
    Rounded,
    Tapered,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "AuthoredSurfaceProfileEnding")]
pub struct Ending<S = f64> {
    pub node: u32,
    pub style: EndingStyle,
    pub length: S,
    pub tip_width: S,
    pub depth_fraction: S,
    pub segments: u32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "AuthoredSurfaceProfileOutlet")]
pub struct Outlet<S = f64> {
    pub node: u32,
    pub tolerance: S,
}

pub(super) fn validate(p: &FinishedParams) -> Result<(), ModelError> {
    if let Some(fill) = &p.interior
        && (!(1..=8).contains(&fill.rows)
            || fill.guides.len() > 64
            || fill
                .pole
                .iter()
                .chain(fill.guides.iter().flat_map(|g| &g.control))
                .any(|v| !v.is_finite())
            || fill
                .guides
                .iter()
                .map(|g| g.boundary_station)
                .collect::<BTreeSet<_>>()
                .len()
                != fill.guides.len()
            || !p.base.paths.iter().any(|path| path.closed))
    {
        return Err(invalid(
            "finished interior requires a cycle, 1..8 rows, finite pole and at most 64 distinct guides",
        ));
    }
    if let Some(j) = &p.junction
        && (!j.radius.is_finite()
            || j.radius <= 0.
            || !j.support_spacing.is_finite()
            || j.support_spacing <= 0.
            || j.support_spacing > j.radius
            || !(2..=8).contains(&j.segments)
            || j.pole_offset.iter().any(|x| !x.is_finite())
            || j.pole_offset[0].hypot(j.pole_offset[1]) > j.radius * 0.25
            || p.base.paths.len() != 2)
    {
        return Err(invalid(
            "junction blend requires a branch, positive radius, support spacing in (0,radius], 2..8 segments and pole offset within radius/4",
        ));
    }
    if p.endings.len() > 2 || p.outlets.len() > 1 {
        return Err(invalid(
            "finished paths allow at most 2 endings and 1 outlet",
        ));
    }
    let mut seen = BTreeSet::new();
    for e in &p.endings {
        if e.node as usize >= p.base.nodes.len()
            || !seen.insert(e.node)
            || !e.length.is_finite()
            || e.length <= 0.
            || !e.tip_width.is_finite()
            || e.tip_width <= 0.
            || !e.depth_fraction.is_finite()
            || e.depth_fraction <= 0.
            || e.depth_fraction > 1.
            || !(2..=8).contains(&e.segments)
        {
            return Err(invalid(
                "endings require distinct node indices, positive length/tip width, depth fraction (0,1] and 2..8 segments",
            ));
        }
    }
    for o in &p.outlets {
        if o.node as usize >= p.base.nodes.len()
            || !seen.insert(o.node)
            || !o.tolerance.is_finite()
            || o.tolerance <= 0.
        {
            return Err(invalid(
                "outlet requires a distinct endpoint and positive finite tolerance",
            ));
        }
    }
    Ok(())
}

type GraphNodes = BTreeMap<VertexId, ([f64; 2], [f64; 3])>;
#[allow(clippy::too_many_arguments)]
pub(super) fn prepare_graph(
    p: &Params,
    finish: &FinishedParams,
    project: &impl Fn([f64; 3]) -> [f64; 2],
    nodes: &mut GraphNodes,
    adj: &mut BTreeMap<VertexId, Vec<VertexId>>,
    round: &mut BTreeMap<VertexId, (u32, f64)>,
    outlets: &mut BTreeSet<VertexId>,
) -> Result<(), ModelError> {
    prepare_endings(p, finish, project, nodes, adj, round)?;
    if let Some(blend) = &finish.junction {
        prepare_junction(p, blend, project, nodes, adj)?;
    }
    for o in &finish.outlets {
        outlets.insert(endpoint(p, project, o.node, nodes, adj)?);
    }
    if nodes.len() > 128 {
        return Err(unsupported("finished sampled graph exceeds 128 nodes"));
    }
    Ok(())
}

fn endpoint(
    p: &Params,
    project: &impl Fn([f64; 3]) -> [f64; 2],
    index: u32,
    nodes: &GraphNodes,
    adj: &BTreeMap<VertexId, Vec<VertexId>>,
) -> Result<VertexId, ModelError> {
    let q = project(p.nodes[index as usize].position);
    nodes
        .iter()
        .find(|(id, (point, _))| *point == q && adj[id].len() == 1)
        .map(|(id, _)| *id)
        .ok_or_else(|| {
            invalid("finishing node must be a degree-one authored endpoint without turn radius")
        })
}

fn prepare_endings(
    p: &Params,
    finish: &FinishedParams,
    project: &impl Fn([f64; 3]) -> [f64; 2],
    nodes: &mut GraphNodes,
    adj: &mut BTreeMap<VertexId, Vec<VertexId>>,
    round: &mut BTreeMap<VertexId, (u32, f64)>,
) -> Result<(), ModelError> {
    let original_nodes = nodes.clone();
    let original_adj = adj.clone();
    for e in &finish.endings {
        let id = endpoint(p, project, e.node, &original_nodes, &original_adj)?;
        let neighbor = original_adj[&id][0];
        let d = sub(original_nodes[&neighbor].0, original_nodes[&id].0);
        let length = d[0].hypot(d[1]);
        if e.length >= length * 0.8 {
            return Err(unsupported(
                "ending length must leave 20 percent of incoming run",
            ));
        }
        for other in &finish.endings {
            if other.node != e.node
                && endpoint(p, project, other.node, &original_nodes, &original_adj)? == neighbor
                && e.length + other.length >= length
            {
                return Err(unsupported(
                    "opposite ending lengths overlap on the original authored run",
                ));
            }
        }
    }
    let mut endings = finish.endings.iter().collect::<Vec<_>>();
    endings.sort_by_key(|e| e.node);
    for e in endings {
        let id = endpoint(p, project, e.node, nodes, adj)?;
        let neighbor = adj[&id][0];
        let (q, c) = nodes[&id];
        let d = sub(nodes[&neighbor].0, q);
        let length = d[0].hypot(d[1]);
        if e.length >= length
            || e.tip_width > c[0]
            || e.tip_width * c[1] / c[0] <= p.section.floor_collar
        {
            return Err(unsupported(
                "ending length must leave 20 percent of incoming run; tip section must preserve floor collar",
            ));
        }
        let tip = [
            e.tip_width,
            e.tip_width * c[1] / c[0],
            c[2] * e.depth_fraction,
        ];
        if e.length <= tip[0] - tip[1] + p.section.floor_collar {
            return Err(unsupported(
                "ending length must keep the innermost cap longitudinal extent positive",
            ));
        }
        nodes.get_mut(&id).unwrap().1 = tip;
        adj.get_mut(&neighbor).unwrap().retain(|v| *v != id);
        adj.get_mut(&id).unwrap().clear();
        let mut previous = id;
        let intervals = if matches!(e.style, EndingStyle::Rounded) && e.segments == 2 {
            4
        } else {
            e.segments
        };
        for j in 1..=intervals {
            let t = f64::from(j) / f64::from(intervals);
            let smooth = if matches!(e.style, EndingStyle::Rounded) {
                t * t * (3. - 2. * t)
            } else {
                t
            };
            let v = VertexId(nodes.keys().map(|v| v.0).max().unwrap() + 1);
            nodes.insert(
                v,
                (
                    mix(q, nodes[&neighbor].0, t * e.length / length),
                    std::array::from_fn(|k| {
                        let baseline =
                            c[k] + (nodes[&neighbor].1[k] - c[k]) * t * e.length / length;
                        baseline + (tip[k] - c[k]) * (1. - smooth)
                    }),
                ),
            );
            adj.entry(previous).or_default().push(v);
            adj.entry(v).or_default().push(previous);
            previous = v;
        }
        adj.entry(previous).or_default().push(neighbor);
        adj.entry(neighbor).or_default().push(previous);
        // A finite rounded tip keeps all profile layers distinct. Its physical
        // longitudinal extent is length at the outer wall station; each collar
        // maintains its own width offset instead of shrinking all layers to a
        // tightly packed concentric half-circle.
        round.insert(id, (e.segments, e.length - tip[0]));
    }
    Ok(())
}

fn prepare_junction(
    p: &Params,
    blend: &JunctionBlend,
    project: &impl Fn([f64; 3]) -> [f64; 2],
    nodes: &mut GraphNodes,
    adj: &mut BTreeMap<VertexId, Vec<VertexId>>,
) -> Result<(), ModelError> {
    let junctions = adj
        .iter()
        .filter(|(_, ns)| ns.len() == 3)
        .map(|(id, _)| *id)
        .collect::<Vec<_>>();
    if junctions.len() != 1 {
        return Err(unsupported(
            "junction blend requires exactly one degree-three node",
        ));
    }
    let junction = junctions[0];
    let (q, c) = nodes[&junction];
    let neighbors = adj[&junction].clone();
    let directions = neighbors
        .iter()
        .map(|v| {
            let d = sub(nodes[v].0, q);
            let l = d[0].hypot(d[1]);
            d.map(|x| x / l)
        })
        .collect::<Vec<_>>();
    let mut extent = 0_f64;
    for i in 0..3 {
        let a = directions[i];
        let b = directions[(i + 1) % 3];
        let angle = cross2(a, b)
            .atan2(a[0] * b[0] + a[1] * b[1])
            .rem_euclid(std::f64::consts::TAU);
        if angle < std::f64::consts::PI - 1e-7 {
            extent =
                extent.max((c[0] + p.section.shoulder_collar + blend.radius) / (angle * 0.5).tan());
        }
    }
    let branch = branch_neighbor(p, project, nodes, adj, junction)?;
    for neighbor in &neighbors {
        if *neighbor != branch && nodes[neighbor].1 != c {
            return Err(unsupported(
                "junction blend requires adjacent closed-border sections equal to the junction section",
            ));
        }
    }
    for neighbor in [branch] {
        let (other, section) = nodes[&neighbor];
        let d = sub(other, q);
        let length = d[0].hypot(d[1]);
        if extent + 2. * blend.support_spacing >= length * 0.9 {
            return Err(unsupported(
                "junction blend/support rows consume incoming authored run",
            ));
        }
        adj.get_mut(&neighbor).unwrap().retain(|v| *v != junction);
        adj.get_mut(&junction).unwrap().retain(|v| *v != neighbor);
        let mut previous = junction;
        for (row, distance) in [
            extent + blend.support_spacing,
            extent + 2. * blend.support_spacing,
        ]
        .into_iter()
        .enumerate()
        {
            let t = distance / length;
            let id = VertexId(nodes.keys().map(|v| v.0).max().unwrap() + 1);
            nodes.insert(
                id,
                (
                    mix(q, other, t),
                    std::array::from_fn(|k| {
                        if row == 0 {
                            c[k]
                        } else {
                            c[k] + (section[k] - c[k]) * t
                        }
                    }),
                ),
            );
            adj.entry(previous).or_default().push(id);
            adj.entry(id).or_default().push(previous);
            previous = id;
        }
        adj.entry(previous).or_default().push(neighbor);
        adj.entry(neighbor).or_default().push(previous);
    }
    // Sector order is geometric and independent of generated IDs.
    let mut ns = adj[&junction].clone();
    ns.sort_by(|a, b| {
        let a = sub(nodes[a].0, q);
        let b = sub(nodes[b].0, q);
        a[1].atan2(a[0]).total_cmp(&b[1].atan2(b[0]))
    });
    adj.insert(junction, ns);
    Ok(())
}

pub(super) fn on_mouth(q: [f64; 2], origin: [f64; 2], inward: [f64; 2], scale: f64) -> bool {
    let d = sub(q, origin);
    (d[0] * inward[0] + d[1] * inward[1]).abs() <= scale * 1e-10
}
type OutletShoulder = (Vec<[VertexId; 4]>, BTreeMap<VertexId, VertexId>);
#[allow(clippy::too_many_arguments)]
pub(super) fn outlet_shoulder(
    mesh: &mut PolyMesh,
    source: &PolyMesh,
    boundary: &[VertexId],
    outer: &mut [VertexId],
    positions: &BTreeMap<VertexId, [f64; 3]>,
    origin: [f64; 2],
    inward: [f64; 2],
    tolerance: f64,
    curved_caps: bool,
    guides: &[[f64; 2]],
    role_quads: &mut [([VertexId; 4], String, Option<String>)],
    add: &mut impl FnMut(&mut PolyMesh, &Point) -> Result<VertexId, ModelError>,
) -> Result<OutletShoulder, ModelError> {
    let chart = |v: VertexId| [positions[&v][0], positions[&v][1]];
    let scale = boundary
        .iter()
        .map(|v| {
            let d = sub(chart(*v), origin);
            d[0].hypot(d[1])
        })
        .fold(0., f64::max);
    if tolerance > scale * 1e-5 {
        return Err(invalid("outlet tolerance exceeds relative 1e-5"));
    }
    let mouth = outer
        .iter()
        .enumerate()
        .filter(|(_, v)| on_mouth(chart(**v), origin, inward, scale))
        .map(|(i, _)| i)
        .collect::<BTreeSet<_>>();
    let starts = (0..outer.len())
        .filter(|i| mouth.contains(i) && !mouth.contains(&((i + outer.len() - 1) % outer.len())))
        .collect::<Vec<_>>();
    if starts.len() != 1 || mouth.len() != 5 {
        return Err(unsupported(
            "outlet requires one straight five-station cross section",
        ));
    }
    let a = starts[0];
    let b = (a + 4) % outer.len();
    if !a.is_multiple_of(2) || !b.is_multiple_of(2) {
        return Err(unsupported("outlet mouth lost midpoint parity"));
    }
    let match_boundary = |v: VertexId| -> Result<usize, ModelError> {
        let q = chart(v);
        let matches = (0..boundary.len())
            .step_by(2)
            .filter(|i| {
                let d = sub(chart(boundary[*i]), q);
                d[0].hypot(d[1]) <= tolerance
            })
            .collect::<Vec<_>>();
        if matches.len() != 1 {
            return Err(unsupported(
                "outlet outer collar joins must match two existing coarse source-boundary stations",
            ));
        }
        let i = matches[0];
        let exact = chart(boundary[i]);
        if sub(q, exact)[0].hypot(sub(q, exact)[1]) > scale * 1e-10 {
            return Err(unsupported(
                "outlet tolerance cannot move or permissively weld source joins",
            ));
        }
        Ok(i)
    };
    let ia = match_boundary(outer[a])?;
    let ib = match_boundary(outer[b])?;
    // The positive profile contour traverses the short boundary mouth a..b.
    // Its source counterpart must be a straight genuine boundary, with no
    // exterior owner that would be changed by cutting this mouth.
    let mut i = ia;
    let mut removed = BTreeSet::new();
    while i != ib {
        let j = (i + 1) % boundary.len();
        if !on_mouth(chart(boundary[i]), origin, inward, scale)
            || !on_mouth(chart(boundary[j]), origin, inward, scale)
        {
            return Err(unsupported(
                "outlet endpoint is not on a straight selected source boundary",
            ));
        }
        let edge = key([boundary[i], boundary[j]]);
        let owners = source
            .faces
            .values()
            .filter(|f| {
                f.boundary_corner_pairs().is_ok_and(|pairs| {
                    pairs
                        .iter()
                        .any(|(a, b)| key([f.vertices[*a], f.vertices[*b]]) == edge)
                })
            })
            .count();
        if owners != 1 {
            return Err(unsupported(
                "outlet must reach an actual source boundary without an unselected exterior owner",
            ));
        }
        if i != ia {
            removed.insert(boundary[i]);
        }
        i = j;
        if removed.len() >= boundary.len() - 2 {
            return Err(unsupported("outlet mouth consumes source perimeter"));
        }
    }
    let replace = BTreeMap::from([(outer[a], boundary[ia]), (outer[b], boundary[ib])]);
    for (quad, _, _) in role_quads {
        for v in quad {
            if let Some(to) = replace.get(v) {
                *v = *to;
            }
        }
    }
    for v in outer.iter_mut() {
        if let Some(to) = replace.get(v) {
            *v = *to;
        }
    }
    let mut mids = BTreeMap::new();
    let mut coarse = Vec::new();
    let mut i = ib;
    while i != ia {
        let next = (i + 2) % boundary.len();
        coarse.push(boundary[i]);
        mids.insert(
            key([boundary[i], boundary[next]]),
            boundary[(i + 1) % boundary.len()],
        );
        i = next;
    }
    coarse.push(boundary[ia]);
    // Walk backwards around the long profile rail, from a to b.
    let mut i = a;
    loop {
        let j = (i + outer.len() - 2) % outer.len();
        mids.insert(
            key([outer[i], outer[j]]),
            outer[(i + outer.len() - 1) % outer.len()],
        );
        i = j;
        if i == b {
            break;
        }
        coarse.push(outer[i]);
    }
    let quads = shoulder::polygon_quads(mesh, &coarse, mids, &chart, curved_caps, guides, add)?;
    for v in removed {
        mesh.vertices.remove(&v);
    }
    for from in replace.keys() {
        mesh.vertices.remove(from);
    }
    Ok((quads, replace))
}

pub(super) fn branch_neighbor(
    p: &Params,
    project: &impl Fn([f64; 3]) -> [f64; 2],
    nodes: &GraphNodes,
    adj: &BTreeMap<VertexId, Vec<VertexId>>,
    junction: VertexId,
) -> Result<VertexId, ModelError> {
    let path = &p.paths[1].nodes;
    let q = nodes[&junction].0;
    let first = project(p.nodes[path[0] as usize].position);
    let index = if first == q {
        path[1]
    } else {
        path[path.len() - 2]
    };
    let direction = sub(project(p.nodes[index as usize].position), q);
    let length = direction[0].hypot(direction[1]);
    adj[&junction]
        .iter()
        .copied()
        .find(|id| {
            let d = sub(nodes[id].0, q);
            let l = d[0].hypot(d[1]);
            (d[0] * direction[0] + d[1] * direction[1]) / (l * length) > 1. - 1e-10
        })
        .ok_or_else(|| unsupported("junction branch direction is ambiguous"))
}
