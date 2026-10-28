//! Named acyclic 3D branch graphs with shared local-planar forks and open collars.
use super::*;
use crate::terrain_strip::Rational;
use num_traits::Zero;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BranchGraphStation {
    pub center: [f64; 3],
    pub radius: f64,
    pub up: [f64; 3],
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BranchGraphEdge {
    pub name: String,
    pub start: String,
    pub end: String,
    pub stations: Vec<BranchGraphStation>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum BranchGraphNodeKind {
    Fork { normal: [f64; 3], radius: f64 },
    Terminal { radius: f64, cap: bool },
}
#[derive(Clone, Debug, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BranchGraphNode {
    pub name: String,
    pub position: [f64; 3],
    #[serde(flatten)]
    pub kind: BranchGraphNodeKind,
}
impl<'de> Deserialize<'de> for BranchGraphNode {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
        enum Wire {
            Fork {
                name: String,
                position: [f64; 3],
                normal: [f64; 3],
                radius: f64,
            },
            Terminal {
                name: String,
                position: [f64; 3],
                radius: f64,
                cap: bool,
            },
        }
        Ok(match Wire::deserialize(deserializer)? {
            Wire::Fork {
                name,
                position,
                normal,
                radius,
            } => Self {
                name,
                position,
                kind: BranchGraphNodeKind::Fork { normal, radius },
            },
            Wire::Terminal {
                name,
                position,
                radius,
                cap,
            } => Self {
                name,
                position,
                kind: BranchGraphNodeKind::Terminal { radius, cap },
            },
        })
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BranchGraphParams {
    pub nodes: Vec<BranchGraphNode>,
    pub edges: Vec<BranchGraphEdge>,
    pub radial_segments: u32,
    pub collar_segments: u32,
    pub material: u32,
}
fn d(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}
fn unit(v: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let l = v[0].hypot(v[1]).hypot(v[2]);
    if !l.is_finite() || l <= 0. {
        return Err(invalid(
            "branch graph frame direction must be finite and nonzero",
        ));
    }
    Ok(v.map(|x| x / l))
}
fn name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 32 && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}
fn exact_delta(a: [f64; 3], b: [f64; 3]) -> [Rational; 3] {
    std::array::from_fn(|i| {
        Rational::from_float(a[i]).unwrap() - Rational::from_float(b[i]).unwrap()
    })
}
fn planar(normal: [f64; 3], center: [f64; 3], mouth: [f64; 3]) -> bool {
    let a = exact_delta(mouth, center);
    (0..3)
        .map(|i| Rational::from_float(normal[i]).unwrap() * &a[i])
        .sum::<Rational>()
        .is_zero()
}
fn radial(center: [f64; 3], mouth: [f64; 3], next: [f64; 3]) -> bool {
    let a = exact_delta(mouth, center);
    let b = exact_delta(next, mouth);
    (0..3).all(|i| {
        &a[(i + 1) % 3] * &b[(i + 2) % 3] - &a[(i + 2) % 3] * &b[(i + 1) % 3] == Rational::zero()
    }) && (0..3).map(|i| &a[i] * &b[i]).sum::<Rational>() > Rational::zero()
}
fn section(
    center: [f64; 3],
    tangent: [f64; 3],
    up: [f64; 3],
    radius: f64,
    n: usize,
) -> Result<Vec<[f64; 3]>, ModelError> {
    let guide = unit(up)?;
    let projection = d(guide, tangent.map(|x| x * dot(guide, tangent)));
    let length = dot(projection, projection).sqrt();
    if !length.is_finite() || length <= 1e-8 {
        return Err(unsupported(
            "branch graph up guide must have perpendicular projection above 1e-8 of its length",
        ));
    }
    let a = unit(projection)?;
    let b = cross(tangent, a);
    Ok((0..n)
        .map(|j| {
            let angle = std::f64::consts::TAU * j as f64 / n as f64;
            let (s, c) = angle.sin_cos();
            std::array::from_fn(|k| center[k] + radius * (a[k] * c + b[k] * s))
        })
        .collect())
}
struct Build {
    mesh: PolyMesh,
    ideal: BTreeMap<VertexId, [f64; 3]>,
    roles: BTreeMap<String, Vec<FaceId>>,
    all: Vec<FaceId>,
    material: u32,
}
impl Build {
    fn vertex(&mut self, q: [f64; 3]) -> Result<VertexId, ModelError> {
        if q.iter()
            .any(|x| !x.is_finite() || x.abs() > f64::from(f32::MAX))
        {
            return Err(invalid(
                "branch graph generated position outside finite model domain",
            ));
        }
        let id = add_vertex(&mut self.mesh, q.map(|x| x as f32))?;
        self.ideal.insert(id, q);
        Ok(id)
    }
    fn ring(&mut self, qs: Vec<[f64; 3]>) -> Result<Vec<VertexId>, ModelError> {
        qs.into_iter().map(|q| self.vertex(q)).collect()
    }
    fn face(
        &mut self,
        vs: Vec<VertexId>,
        uv: Vec<[f32; 2]>,
        role: &str,
        group: &str,
    ) -> Result<(), ModelError> {
        let id = add_face(&mut self.mesh, vs, uv, self.material)?;
        self.roles.entry(role.into()).or_default().push(id);
        self.roles.entry(group.into()).or_default().push(id);
        self.all.push(id);
        Ok(())
    }
    fn bridge(
        &mut self,
        a: &[VertexId],
        b: &[VertexId],
        v0: f32,
        v1: f32,
        role: &str,
        group: &str,
    ) -> Result<(), ModelError> {
        for i in 0..a.len() {
            let j = (i + 1) % a.len();
            let u = i as f32 / a.len() as f32;
            let w = (i + 1) as f32 / a.len() as f32;
            self.face(
                vec![a[i], a[j], b[j]],
                vec![[u, v0], [w, v0], [w, v1]],
                role,
                group,
            )?;
            self.face(
                vec![a[i], b[j], b[i]],
                vec![[u, v0], [w, v1], [u, v1]],
                role,
                group,
            )?;
        }
        Ok(())
    }
}
#[derive(Clone, Copy)]
struct End {
    edge: usize,
    start: bool,
}
fn endpoint(p: &BranchGraphParams, end: End) -> (&BranchGraphStation, &BranchGraphStation) {
    let s = &p.edges[end.edge].stations;
    if end.start {
        (&s[0], &s[1])
    } else {
        (&s[s.len() - 1], &s[s.len() - 2])
    }
}
fn radius(kind: &BranchGraphNodeKind) -> f64 {
    match kind {
        BranchGraphNodeKind::Fork { radius, .. } | BranchGraphNodeKind::Terminal { radius, .. } => {
            *radius
        }
    }
}

pub(crate) fn plan(source: &PolyMesh, p: &BranchGraphParams) -> Result<OperationPlan, ModelError> {
    let n = p.radial_segments as usize;
    let steps = p.collar_segments as usize;
    if !(2..=16).contains(&p.nodes.len())
        || p.edges.len() + 1 != p.nodes.len()
        || !(4..=16).contains(&n)
        || !n.is_multiple_of(2)
        || !(1..=8).contains(&steps)
    {
        return Err(invalid(
            "branch graph needs 2..16 nodes forming a tree, even 4..16 radial segments and 1..8 collar segments",
        ));
    }
    if source.vertices.len() > 8192 || source.faces.len() > 8192 {
        return Err(unsupported(
            "branch graph source budget is 8192 vertices/faces",
        ));
    }
    let mut names = BTreeMap::new();
    let mut incidence = vec![Vec::<End>::new(); p.nodes.len()];
    for (i, node) in p.nodes.iter().enumerate() {
        if !name(&node.name)
            || names.insert(node.name.clone(), i).is_some()
            || node.position.iter().any(|x| !x.is_finite())
            || !radius(&node.kind).is_finite()
            || radius(&node.kind) <= 0.
        {
            return Err(invalid(
                "branch graph node names must be distinct 1..32 ASCII alphanumeric/underscore names; positions/radii finite and radii positive",
            ));
        }
        if let BranchGraphNodeKind::Fork { normal, .. } = node.kind {
            unit(normal)?;
        }
    }
    let mut edge_names = BTreeSet::new();
    let mut ends = Vec::new();
    for (i, e) in p.edges.iter().enumerate() {
        if !name(&e.name)
            || !edge_names.insert(e.name.clone())
            || e.start == e.end
            || !(2..=32).contains(&e.stations.len())
            || e.stations.iter().any(|s| {
                s.center.iter().chain(s.up.iter()).any(|x| !x.is_finite())
                    || !s.radius.is_finite()
                    || s.radius <= 0.
            })
        {
            return Err(invalid(
                "branch graph edges need distinct bounded names and 2..32 finite positive-radius stations",
            ));
        }
        let a = *names
            .get(&e.start)
            .ok_or_else(|| invalid("unknown branch graph start node"))?;
        let b = *names
            .get(&e.end)
            .ok_or_else(|| invalid("unknown branch graph end node"))?;
        incidence[a].push(End {
            edge: i,
            start: true,
        });
        incidence[b].push(End {
            edge: i,
            start: false,
        });
        ends.push((a, b));
        for pair in e.stations.windows(2) {
            unit(d(pair[1].center, pair[0].center))?;
        }
        for triple in e.stations.windows(3) {
            if dot(
                unit(d(triple[1].center, triple[0].center))?,
                unit(d(triple[2].center, triple[1].center))?,
            ) <= 0.
            {
                return Err(unsupported(
                    "branch graph adjacent segment directions require positive dot",
                ));
            }
        }
    }
    let mut seen = BTreeSet::new();
    let mut todo = vec![0];
    while let Some(i) = todo.pop() {
        if seen.insert(i) {
            for end in &incidence[i] {
                let (a, b) = ends[end.edge];
                todo.push(if a == i { b } else { a });
            }
        }
    }
    if seen.len() != p.nodes.len() {
        return Err(invalid("branch graph must be connected and acyclic"));
    }
    for (i, node) in p.nodes.iter().enumerate() {
        let degree = incidence[i].len();
        match node.kind {
            BranchGraphNodeKind::Fork { normal, radius } => {
                if degree != 3 {
                    return Err(invalid("branch graph forks require degree three"));
                }
                for &end in &incidence[i] {
                    let (s, next) = endpoint(p, end);
                    if s.radius != radius
                        || s.up != normal
                        || !planar(normal, node.position, s.center)
                        || !radial(node.position, s.center, next.center)
                        || dot(d(s.center, node.position), d(s.center, node.position)).sqrt()
                            < 2. * radius
                    {
                        return Err(unsupported(
                            "branch graph fork mouths need exact common radius/normal guide, exact planar radial forward span and distance at least twice radius",
                        ));
                    }
                }
            }
            BranchGraphNodeKind::Terminal { radius, .. } => {
                if degree != 1 {
                    return Err(invalid("branch graph terminals require degree one"));
                }
                let (s, _) = endpoint(p, incidence[i][0]);
                if s.center != node.position || s.radius != radius {
                    return Err(invalid(
                        "branch graph terminal station must exactly equal its named node position and radius",
                    ));
                }
            }
        }
    }
    let mut build = Build {
        mesh: source.clone(),
        ideal: BTreeMap::new(),
        roles: BTreeMap::new(),
        all: Vec::new(),
        material: p.material,
    };
    let mut ports = BTreeMap::<(usize, bool), Vec<VertexId>>::new();
    let mut vertex_roles = BTreeMap::new();
    let mut edge_roles = BTreeMap::<String, BTreeSet<[VertexId; 2]>>::new();
    for (i, node) in p.nodes.iter().enumerate() {
        if let BranchGraphNodeKind::Fork { normal, radius } = node.kind {
            let normal = unit(normal)?;
            let basis = unit(d(endpoint(p, incidence[i][0]).0.center, node.position))?;
            let other = cross(basis, normal);
            let mut sorted = incidence[i]
                .iter()
                .copied()
                .map(|end| {
                    let dir = unit(d(endpoint(p, end).0.center, node.position))?;
                    Ok((dot(dir, other).atan2(dot(dir, basis)), end, dir))
                })
                .collect::<Result<Vec<_>, ModelError>>()?;
            sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
            for k in 0..3 {
                let a = sorted[k].2;
                let b = sorted[(k + 1) % 3].2;
                if dot(cross(a, b), normal) >= 0. {
                    return Err(unsupported(
                        "branch graph fork sectors must be distinct and strictly below 180 degrees",
                    ));
                }
            }
            let u = build.vertex(std::array::from_fn(|k| {
                node.position[k] + radius * normal[k]
            }))?;
            let v = build.vertex(std::array::from_fn(|k| {
                node.position[k] - radius * normal[k]
            }))?;
            vertex_roles.insert(format!("node.{}.poles", node.name), vec![u, v]);
            let m = n / 2;
            let mut seams = Vec::new();
            for k in 0..3 {
                let dir = unit(std::array::from_fn(|j| {
                    sorted[k].2[j] + sorted[(k + 1) % 3].2[j]
                }))?;
                let mut seam = vec![u];
                for j in 1..m {
                    let angle = std::f64::consts::PI * j as f64 / m as f64;
                    let (s, c) = angle.sin_cos();
                    seam.push(build.vertex(std::array::from_fn(|h| {
                        node.position[h] + radius * (normal[h] * c + dir[h] * s)
                    }))?);
                }
                seam.push(v);
                edge_roles.insert(
                    format!("node.{}.seam_{k}", node.name),
                    seam.windows(2).map(|w| key([w[0], w[1]])).collect(),
                );
                seams.push(seam);
            }
            for k in 0..3 {
                let end = sorted[k].1;
                let station = endpoint(p, end).0;
                let mut center = seams[k].clone();
                center.extend(seams[(k + 2) % 3][1..m].iter().rev().copied());
                let mouth = section(station.center, sorted[k].2, normal, radius, n)?;
                let mut previous = center.clone();
                let role = format!("node.{}.port.{}", node.name, p.edges[end.edge].name);
                for step in 1..=steps {
                    let t = step as f64 / steps as f64;
                    let positions = if step == steps {
                        mouth.clone()
                    } else {
                        (0..n)
                            .map(|j| {
                                let a = build.ideal[&center[j]];
                                std::array::from_fn(|h| a[h] + t * (mouth[j][h] - a[h]))
                            })
                            .collect()
                    };
                    let ring = build.ring(positions)?;
                    build.bridge(
                        &previous,
                        &ring,
                        (step - 1) as f32 / steps as f32,
                        step as f32 / steps as f32,
                        &role,
                        "junctions",
                    )?;
                    previous = ring;
                }
                vertex_roles.insert(role.clone(), previous.clone());
                edge_roles.insert(
                    role,
                    (0..n)
                        .map(|j| key([previous[j], previous[(j + 1) % n]]))
                        .collect(),
                );
                if !end.start {
                    previous = (0..n).map(|j| previous[(n - j) % n]).collect();
                }
                ports.insert((end.edge, end.start), previous);
            }
        }
    }
    let mut open_pairs = BTreeSet::new();
    for (i, e) in p.edges.iter().enumerate() {
        let (a, b) = ends[i];
        let mut rings = Vec::<Vec<VertexId>>::new();
        let role = format!("edge.{}.sides", e.name);
        let mut distance = 0.;
        for j in 0..e.stations.len() {
            let s = &e.stations[j];
            let end = if j == 0 {
                Some((a, true))
            } else if j + 1 == e.stations.len() {
                Some((b, false))
            } else {
                None
            };
            let tangent = if let Some((node, start)) = end {
                if matches!(p.nodes[node].kind, BranchGraphNodeKind::Fork { .. }) {
                    unit(if start {
                        d(s.center, p.nodes[node].position)
                    } else {
                        d(p.nodes[node].position, s.center)
                    })?
                } else if start {
                    unit(d(e.stations[1].center, s.center))?
                } else {
                    unit(d(s.center, e.stations[j - 1].center))?
                }
            } else {
                unit(d(e.stations[j + 1].center, e.stations[j - 1].center))?
            };
            let ring = if let Some((_, start)) = end {
                if let Some(port) = ports.get(&(i, start)) {
                    port.clone()
                } else {
                    build.ring(section(s.center, tangent, s.up, s.radius, n)?)?
                }
            } else {
                build.ring(section(s.center, tangent, s.up, s.radius, n)?)?
            };
            vertex_roles.insert(format!("edge.{}.station_{j}", e.name), ring.clone());
            if j > 0 {
                let delta = d(s.center, e.stations[j - 1].center);
                let next_distance = distance + delta[0].hypot(delta[1]).hypot(delta[2]);
                let v0 = distance as f32;
                let v1 = next_distance as f32;
                if !v0.is_finite() || !v1.is_finite() || v1 <= v0 {
                    return Err(unsupported(
                        "branch graph stem UV interval collapses or overflows at represented f32 boundary",
                    ));
                }
                build.bridge(&rings[j - 1], &ring, v0, v1, &role, "branches")?;
                distance = next_distance;
            }
            rings.push(ring);
        }
        for (node, start) in [(a, true), (b, false)] {
            if let BranchGraphNodeKind::Terminal { cap, .. } = p.nodes[node].kind {
                let mut ring = if start {
                    rings[0].clone()
                } else {
                    rings.last().unwrap().clone()
                };
                if start {
                    ring = (0..n).map(|j| ring[(n - j) % n]).collect();
                }
                let label = format!("node.{}.collar", p.nodes[node].name);
                vertex_roles.insert(label.clone(), ring.clone());
                let pairs = (0..n)
                    .map(|j| key([ring[j], ring[(j + 1) % n]]))
                    .collect::<BTreeSet<_>>();
                edge_roles.insert(label, pairs.clone());
                let cap_role = format!("node.{}.cap", p.nodes[node].name);
                build.roles.entry(cap_role.clone()).or_default();
                if cap {
                    let center = build.vertex(p.nodes[node].position)?;
                    for j in 0..n {
                        build.face(
                            vec![ring[j], ring[(j + 1) % n], center],
                            vec![[0., 0.], [1., 0.], [0.5, 1.]],
                            &cap_role,
                            "caps",
                        )?;
                    }
                } else {
                    open_pairs.extend(pairs);
                }
            }
        }
    }
    if build.mesh.vertices.len() > 32768 || build.mesh.faces.len() > 32768 {
        return Err(unsupported(
            "branch graph combined output budget is 32768 vertices/faces",
        ));
    }
    let mut unique = BTreeSet::new();
    for (&id, &q) in &build.ideal {
        let actual = q.map(|x| x as f32);
        if actual.iter().any(|x| !x.is_finite())
            || !unique.insert(actual.map(|x| if x == 0. { 0 } else { x.to_bits() }))
        {
            return Err(unsupported(
                "branch graph generated vertices collapse at represented precision",
            ));
        }
        build.mesh.vertices.insert(id, actual);
    }
    rebuild_edges(&mut build.mesh)?;
    spatial::reject_intersections_with_positions(&build.mesh, &build.ideal)?;
    let mut counts = BTreeMap::<[VertexId; 2], (usize, i32)>::new();
    for id in &build.all {
        let vs = &build.mesh.faces[id].vertices;
        let normal = |ideal: bool| {
            let q = vs
                .iter()
                .map(|v| {
                    if ideal {
                        build.ideal[v]
                    } else {
                        build.mesh.vertices[v].map(f64::from)
                    }
                })
                .collect::<Vec<_>>();
            cross(d(q[1], q[0]), d(q[2], q[0]))
        };
        let old = normal(true);
        let new = normal(false);
        if !dot(old, old).is_finite() || dot(old, old) <= 0. || dot(old, new) <= 0. {
            return Err(unsupported(
                "branch graph ideal/represented triangle collapses or reverses",
            ));
        }
        for j in 0..vs.len() {
            let aa = vs[j];
            let bb = vs[(j + 1) % vs.len()];
            let entry = counts.entry(key([aa, bb])).or_default();
            entry.0 += 1;
            entry.1 += if aa < bb { 1 } else { -1 };
        }
    }
    if counts.iter().any(|(pair, &(count, orientation))| {
        if open_pairs.contains(pair) {
            count != 1
        } else {
            count != 2 || orientation != 0
        }
    }) || open_pairs.iter().any(|pair| !counts.contains_key(pair))
    {
        return Err(invalid(
            "branch graph incidence must be shared and oriented with only authored open terminal collars",
        ));
    }
    for group in ["junctions", "branches", "caps"] {
        build.roles.entry(group.into()).or_default();
    }
    build.roles.insert("faces".into(), build.all);
    let mut result = detail_plan::finish(source, build.mesh, build.roles, BTreeMap::new())?;
    result.vertex_roles = vertex_roles;
    for (role, pairs) in edge_roles {
        boundary_extrude::install_edge_role(&mut result, &role, &pairs);
    }
    for recipe in &mut result.positions {
        if source.vertices.contains_key(&recipe.vertex) {
            *recipe = copy_recipe(recipe.vertex);
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) fn fixture() -> BranchGraphParams {
        let terminal = |name: &str, position, radius, cap| BranchGraphNode {
            name: name.into(),
            position,
            kind: BranchGraphNodeKind::Terminal { radius, cap },
        };
        let station = |center, radius, up| BranchGraphStation { center, radius, up };
        let edge = |name: &str, start: &str, end: &str, stations| BranchGraphEdge {
            name: name.into(),
            start: start.into(),
            end: end.into(),
            stations,
        };
        let y = [0., 1., 0.];
        let b = [1., 1., 1.];
        BranchGraphParams {
            nodes: vec![
                terminal("root", [0., 0., 0.5], 0.35, false),
                BranchGraphNode {
                    name: "fork_a".into(),
                    position: [0., 0., 3.],
                    kind: BranchGraphNodeKind::Fork {
                        normal: y,
                        radius: 0.25,
                    },
                },
                BranchGraphNode {
                    name: "fork_b".into(),
                    position: [-4., 0., 7.],
                    kind: BranchGraphNodeKind::Fork {
                        normal: b,
                        radius: 0.25,
                    },
                },
                terminal("tip_a", [3., 0., 5.5], 0.12, true),
                terminal("tip_b", [-7., 3., 7.], 0.1, true),
                terminal("tip_c", [-4., -3., 10.], 0.1, true),
            ],
            edges: vec![
                edge(
                    "trunk",
                    "root",
                    "fork_a",
                    vec![
                        station([0., 0., 0.5], 0.35, y),
                        station([0., 0., 1.], 0.3, y),
                        station([0., 0., 2.], 0.25, y),
                    ],
                ),
                edge(
                    "arm_a",
                    "fork_a",
                    "tip_a",
                    vec![
                        station([1., 0., 4.], 0.25, y),
                        station([2., 0., 5.], 0.2, y),
                        station([3., 0., 5.5], 0.12, y),
                    ],
                ),
                edge(
                    "stem",
                    "fork_a",
                    "fork_b",
                    vec![
                        station([-1., 0., 4.], 0.25, y),
                        station([-2., 0., 5.], 0.22, [0.5, 1., 0.5]),
                        station([-3., 0., 6.], 0.25, b),
                    ],
                ),
                edge(
                    "arm_b",
                    "fork_b",
                    "tip_b",
                    vec![
                        station([-5., 1., 7.], 0.25, b),
                        station([-6., 2., 7.], 0.2, b),
                        station([-7., 3., 7.], 0.1, b),
                    ],
                ),
                edge(
                    "arm_c",
                    "fork_b",
                    "tip_c",
                    vec![
                        station([-4., -1., 8.], 0.25, b),
                        station([-4., -2., 9.], 0.2, b),
                        station([-4., -3., 10.], 0.1, b),
                    ],
                ),
            ],
            radial_segments: 8,
            collar_segments: 3,
            material: 6,
        }
    }
    #[test]
    fn named_graph_wire_roundtrip() {
        let p = fixture();
        let json = serde_json::to_value(&p).unwrap();
        assert_eq!(
            serde_json::from_value::<BranchGraphParams>(json).unwrap(),
            p
        );
    }
    #[test]
    fn two_forks_different_planes_share_stem_and_open_root() {
        let p = fixture();
        let plan = plan(&PolyMesh::default(), &p).unwrap();
        let mut boundary = BTreeSet::new();
        let mut counts = BTreeMap::new();
        for f in plan.topology.faces.values() {
            for i in 0..f.vertices.len() {
                *counts
                    .entry(key([f.vertices[i], f.vertices[(i + 1) % f.vertices.len()]]))
                    .or_insert(0) += 1;
            }
        }
        for (k, n) in counts {
            if n == 1 {
                boundary.insert(k);
            } else {
                assert_eq!(n, 2);
            }
        }
        assert_eq!(boundary.len(), 8);
        assert_eq!(plan.edge_roles["node.root.collar"].len(), 8);
        assert_eq!(plan.vertex_roles["node.fork_a.poles"].len(), 2);
        assert_eq!(plan.vertex_roles["node.fork_b.poles"].len(), 2);
        assert!(plan.output_roles["node.root.cap"].is_empty());
        assert_eq!(plan.output_roles["caps"].len(), 24);
        assert_eq!(
            plan.topology.vertices.len() as isize - plan.topology.edges.len() as isize
                + plan.topology.faces.len() as isize,
            1
        );
    }
    #[test]
    fn fully_capped_graph_is_closed_and_preserves_source_fields() {
        let mut p = fixture();
        if let BranchGraphNodeKind::Terminal { cap, .. } = &mut p.nodes[0].kind {
            *cap = true;
        }
        let mut base = plan(&PolyMesh::default(), &p).unwrap().topology;
        let f = *base.faces.keys().next().unwrap();
        let count = base.faces[&f].vertices.len();
        base.faces.get_mut(&f).unwrap().material = 77;
        base.game_attributes
            .uv1
            .insert(f, vec![[0.25, 0.75]; count]);
        base.game_attributes
            .colors
            .insert(f, vec![[0.1, 0.2, 0.3, 1.]; count]);
        let e = *base.edges.keys().next().unwrap();
        base.edges.get_mut(&e).unwrap().crease = 1.;
        base.edges.get_mut(&e).unwrap().seam = true;
        assert!(plan(&base, &p).is_err());
        let mut next = p.clone();
        for n in &mut next.nodes {
            n.position[0] += 30.;
        }
        for e in &mut next.edges {
            for s in &mut e.stations {
                s.center[0] += 30.;
            }
        }
        let out = plan(&base, &next).unwrap();
        for (id, f) in &base.faces {
            assert_eq!(out.topology.faces[id], *f);
        }
        for (id, q) in &base.vertices {
            assert_eq!(out.topology.vertices[id], *q);
        }
        assert_eq!(base.game_attributes, out.topology.game_attributes);
        for (id, e) in &base.edges {
            assert_eq!(out.topology.edges[id], *e);
        }
        assert!(
            out.positions
                .iter()
                .filter(|r| base.vertices.contains_key(&r.vertex))
                .all(|r| *r == copy_recipe(r.vertex))
        );
        assert_eq!(
            base.vertices.len() as isize - base.edges.len() as isize + base.faces.len() as isize,
            2
        );
    }
    #[test]
    fn straight_named_graph_matches_analytic_polygon_frusta() {
        let p = BranchGraphParams {
            nodes: vec![
                BranchGraphNode {
                    name: "a".into(),
                    position: [0., 0., 0.],
                    kind: BranchGraphNodeKind::Terminal {
                        radius: 0.4,
                        cap: true,
                    },
                },
                BranchGraphNode {
                    name: "b".into(),
                    position: [0., 0., 2.],
                    kind: BranchGraphNodeKind::Terminal {
                        radius: 0.2,
                        cap: true,
                    },
                },
            ],
            edges: vec![BranchGraphEdge {
                name: "stem".into(),
                start: "a".into(),
                end: "b".into(),
                stations: vec![
                    BranchGraphStation {
                        center: [0., 0., 0.],
                        radius: 0.4,
                        up: [0., 1., 0.],
                    },
                    BranchGraphStation {
                        center: [0., 0., 1.],
                        radius: 0.3,
                        up: [0., 1., 0.],
                    },
                    BranchGraphStation {
                        center: [0., 0., 2.],
                        radius: 0.2,
                        up: [0., 1., 0.],
                    },
                ],
            }],
            radial_segments: 8,
            collar_segments: 1,
            material: 2,
        };
        let out = plan(&PolyMesh::default(), &p).unwrap();
        let volume = out
            .topology
            .faces
            .values()
            .map(|f| {
                let q = f
                    .vertices
                    .iter()
                    .map(|v| out.topology.vertices[v].map(f64::from))
                    .collect::<Vec<_>>();
                dot(q[0], cross(q[1], q[2])) / 6.
            })
            .sum::<f64>();
        let expected = 4.
            * (std::f64::consts::PI / 4.).sin()
            * (0.4f64.powi(2)
                + 0.4 * 0.3
                + 0.3f64.powi(2)
                + 0.3f64.powi(2)
                + 0.3 * 0.2
                + 0.2f64.powi(2))
            / 3.;
        assert!((volume - expected).abs() < 1e-6, "{volume} vs {expected}");
        assert!(out.output_roles["junctions"].is_empty());
    }
    #[test]
    fn graph_rejects_bad_topology_frames_and_represented_collapse() {
        let mut p = fixture();
        p.edges[0].end = "missing".into();
        assert!(plan(&PolyMesh::default(), &p).is_err());
        p = fixture();
        p.edges[2].stations[0].center[1] = 0.01;
        assert!(plan(&PolyMesh::default(), &p).is_err());
        p = fixture();
        p.edges[2].stations[1].up = [-1., 0., 1.];
        assert!(plan(&PolyMesh::default(), &p).is_err());
        p = fixture();
        p.edges[2].stations[2].radius = 0.24;
        assert!(plan(&PolyMesh::default(), &p).is_err());
        p = fixture();
        for n in &mut p.nodes {
            n.position[0] += 1e10;
        }
        for e in &mut p.edges {
            for s in &mut e.stations {
                s.center[0] += 1e10;
            }
        }
        assert!(plan(&PolyMesh::default(), &p).is_err());
    }
    #[test]
    fn represented_stem_uv_interval_collapse_rejects_actual_helix_counterexample() {
        // This valid geometric helix previously published 248 triangles, with
        // zero UV area on the eight triangles of its final, shorter interval.
        let radius = 16384.;
        let mut centers = (0..30)
            .map(|i| {
                let angle = i as f64 * std::f64::consts::PI / 4.;
                [1e11 * angle.cos(), 1e11 * angle.sin(), i as f64 * 1e9]
            })
            .collect::<Vec<_>>();
        let last = centers[29];
        let direction = unit(d(last, centers[28])).unwrap();
        centers.push(std::array::from_fn(|k| last[k] + direction[k] * 49152.));
        let distances = centers
            .windows(2)
            .map(|w| {
                let q = d(w[1], w[0]);
                q[0].hypot(q[1]).hypot(q[2])
            })
            .collect::<Vec<_>>();
        let before = distances[..29].iter().sum::<f64>();
        let after = before + distances[29];
        assert!(after > before);
        assert_eq!(before as f32, after as f32);
        let terminal = |name: &str, position| BranchGraphNode {
            name: name.into(),
            position,
            kind: BranchGraphNodeKind::Terminal { radius, cap: true },
        };
        let p = BranchGraphParams {
            nodes: vec![terminal("root", centers[0]), terminal("tip", centers[30])],
            edges: vec![BranchGraphEdge {
                name: "trunk".into(),
                start: "root".into(),
                end: "tip".into(),
                stations: centers
                    .into_iter()
                    .map(|center| BranchGraphStation {
                        center,
                        radius,
                        up: [0., 0., 1.],
                    })
                    .collect(),
            }],
            radial_segments: 4,
            collar_segments: 1,
            material: 1,
        };
        let source = PolyMesh::default();
        let frozen = source.clone();
        let error = plan(&source, &p).unwrap_err();
        assert!(error.to_string().contains("stem UV interval"), "{error}");
        assert_eq!(source, frozen);
    }
}
