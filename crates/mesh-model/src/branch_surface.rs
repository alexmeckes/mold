//! Authored three-port pair-of-pants surfaces with shared central seam topology.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BranchSurfaceParams {
    pub anchors: [[f32; 3]; 3],
    pub anchor_tolerance: f32,
    /// Three U-to-V paths, each with N/2 + 1 points. Endpoints agree exactly.
    pub junction_paths: [Vec<[f32; 3]>; 3],
    pub segments: u32,
}

struct Port {
    vertices: Vec<VertexId>,
    owners: Vec<FaceId>,
    pairs: BTreeSet<[VertexId; 2]>,
}
fn port(
    source: &PolyMesh,
    edges: &[EdgeId],
    anchor: [f32; 3],
    tolerance: f32,
) -> Result<Port, ModelError> {
    let mut next = BTreeMap::new();
    let mut previous = BTreeSet::new();
    let mut owners = BTreeMap::new();
    let mut pairs = BTreeSet::new();
    for id in edges {
        let edge = source
            .edges
            .get(id)
            .ok_or_else(|| invalid("missing branch port edge"))?;
        let pair = key(edge.vertices);
        if !pairs.insert(pair) {
            return Err(invalid("branch port edges must be distinct"));
        }
        let mut incident = Vec::new();
        for (&owner, f) in &source.faces {
            for (i, j) in f.boundary_corner_pairs()? {
                if key([f.vertices[i], f.vertices[j]]) == pair {
                    incident.push((owner, f.vertices[i], f.vertices[j]));
                }
            }
        }
        if incident.len() != 1 {
            return Err(unsupported("branch ports require open boundary edges"));
        }
        let (owner, a, b) = incident[0];
        if next.insert(a, b).is_some() || !previous.insert(b) {
            return Err(invalid("branch port branches or has mixed winding"));
        }
        owners.insert(a, owner);
    }
    let mut ranked = next
        .keys()
        .map(|&v| {
            let d = sub(source.vertices[&v], anchor);
            (dot(d, d), v)
        })
        .collect::<Vec<_>>();
    ranked.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    if ranked[0].0 > f64::from(tolerance).powi(2)
        || (ranked.len() > 1
            && (ranked[1].0 - ranked[0].0).abs() <= ranked[1].0.max(f64::MIN_POSITIVE) * 1e-12)
    {
        return Err(invalid(
            "branch anchor must uniquely identify one port vertex within tolerance",
        ));
    }
    let start = ranked[0].1;
    let mut cursor = start;
    let mut vertices = Vec::new();
    let mut ordered_owners = Vec::new();
    for _ in 0..edges.len() {
        vertices.push(cursor);
        ordered_owners.push(
            *owners
                .get(&cursor)
                .ok_or_else(|| invalid("branch port is incomplete"))?,
        );
        cursor = next
            .remove(&cursor)
            .ok_or_else(|| invalid("branch port must be one oriented closed loop"))?;
    }
    if cursor != start || !next.is_empty() {
        return Err(invalid("branch port must be one connected closed loop"));
    }
    Ok(Port {
        vertices,
        owners: ordered_owners,
        pairs,
    })
}

pub(crate) fn build(
    source: &PolyMesh,
    first: &[EdgeId],
    second: &[EdgeId],
    third: &[EdgeId],
    params: &BranchSurfaceParams,
) -> Result<OperationPlan, ModelError> {
    let n = first.len();
    if !(4..=64).contains(&n)
        || !n.is_multiple_of(2)
        || second.len() != n
        || third.len() != n
        || !(1..=16).contains(&params.segments)
    {
        return Err(invalid(
            "branch surface requires three equal even loops of 4..64 edges and 1..16 segments",
        ));
    }
    let m = n / 2;
    if params
        .junction_paths
        .iter()
        .any(|path| path.len() != m + 1 || path.iter().flatten().any(|x| !x.is_finite()))
        || params.anchors.iter().flatten().any(|x| !x.is_finite())
        || !params.anchor_tolerance.is_finite()
        || params.anchor_tolerance <= 0.
    {
        return Err(invalid(
            "branch surface requires finite anchors, positive tolerance, and three N/2+1 junction paths",
        ));
    }
    let paths = &params.junction_paths;
    if (1..3).any(|i| paths[i][0] != paths[0][0] || paths[i][m] != paths[0][m])
        || paths[0][0] == paths[0][m]
    {
        return Err(invalid(
            "branch junction paths must share distinct exact U and V endpoints",
        ));
    }
    let count = 3 * n * params.segments as usize;
    if source.edges.len() > 32768
        || source.faces.len() + count > 16384
        || source.vertices.len() + count > 32768
    {
        return Err(unsupported(
            "branch surface exceeds bounded source/output topology budgets",
        ));
    }
    boundary_extrude::source_budget(source)?;
    let ports = [
        port(source, first, params.anchors[0], params.anchor_tolerance)?,
        port(source, second, params.anchors[1], params.anchor_tolerance)?,
        port(source, third, params.anchors[2], params.anchor_tolerance)?,
    ];
    let mut unique = BTreeSet::new();
    if ports
        .iter()
        .flat_map(|p| &p.vertices)
        .any(|&v| !unique.insert(v))
    {
        return Err(invalid("branch ports must have disjoint vertices"));
    }
    let mut mesh = source.clone();
    let mut precise = BTreeMap::<VertexId, [f64; 3]>::new();
    let mut generated = Vec::new();
    let (u, v, seams) = {
        let mut add = |mesh: &mut PolyMesh, p: [f32; 3]| -> Result<VertexId, ModelError> {
            let v = add_vertex(mesh, p)?;
            precise.insert(v, p.map(f64::from));
            generated.push(v);
            Ok(v)
        };
        let u = add(&mut mesh, paths[0][0])?;
        let v = add(&mut mesh, paths[0][m])?;
        let mut seams = Vec::new();
        for path in paths {
            let mut seam = vec![u];
            for &p in &path[1..m] {
                seam.push(add(&mut mesh, p)?);
            }
            seam.push(v);
            seams.push(seam);
        }
        (u, v, seams)
    };
    let mut rings = Vec::new();
    let mut collar_rings = Vec::new();
    for i in 0..3 {
        let mut ring = seams[i].clone();
        ring.extend(seams[(i + 1) % 3][1..m].iter().rev().copied());
        let mut collar = vec![ports[i].vertices.clone()];
        for step in 1..params.segments {
            let t = f64::from(step) / f64::from(params.segments);
            let mut sampled = Vec::new();
            for (&a, &b) in ports[i].vertices.iter().zip(&ring) {
                let a = source.vertices[&a].map(f64::from);
                let b = mesh.vertices[&b].map(f64::from);
                let p = std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t);
                let id = add_vertex(&mut mesh, p.map(|x| x as f32))?;
                precise.insert(id, p);
                generated.push(id);
                sampled.push(id);
            }
            collar.push(sampled);
        }
        collar.push(ring.clone());
        rings.push(ring);
        collar_rings.push(collar);
    }
    let mut roles = BTreeMap::<String, Vec<FaceId>>::from([
        ("faces".into(), vec![]),
        ("junction".into(), vec![]),
    ]);
    let mut provenance = BTreeMap::new();
    let mut feature = f64::INFINITY;
    let mut precise_faces = Vec::new();
    for i in 0..3 {
        let mut port_faces = Vec::new();
        for step in 0..params.segments as usize {
            for k in 0..n {
                let j = (k + 1) % n;
                let owner = ports[i].owners[k];
                let corners = [
                    collar_rings[i][step][j],
                    collar_rings[i][step][k],
                    collar_rings[i][step + 1][k],
                    collar_rings[i][step + 1][j],
                ];
                let id = boundary_extrude::side(
                    source,
                    &mut mesh,
                    owner,
                    [ports[i].vertices[j], ports[i].vertices[k]],
                    corners,
                )?;
                for tri in face_triangles(&mesh, &mesh.faces[&id])? {
                    let p = tri.map(|k| {
                        precise
                            .get(&corners[k])
                            .copied()
                            .unwrap_or(mesh.vertices[&corners[k]].map(f64::from))
                    });
                    let d = |a: [f64; 3], b: [f64; 3]| std::array::from_fn(|k| a[k] - b[k]);
                    let normal = cross(d(p[1], p[0]), d(p[2], p[0]));
                    let area = dot(normal, normal).sqrt();
                    for k in 0..3 {
                        let edge = d(p[k], p[(k + 1) % 3]);
                        feature = feature.min(area / dot(edge, edge).sqrt());
                    }
                    precise_faces.push((id, tri, p));
                }
                port_faces.push(id);
                roles.get_mut("faces").unwrap().push(id);
                if step + 1 == params.segments as usize {
                    roles.get_mut("junction").unwrap().push(id);
                }
                provenance.insert(id, vec![owner]);
            }
        }
        roles.insert(format!("port.{i}.faces"), port_faces);
    }
    if !feature.is_finite() || feature <= 0. {
        return Err(unsupported(
            "branch surface has collapsed triangle altitudes",
        ));
    }
    let operand_max = params
        .anchors
        .iter()
        .flatten()
        .chain(paths.iter().flatten().flatten())
        .map(|v| f64::from(*v).abs())
        .chain(
            ports
                .iter()
                .flat_map(|p| p.vertices.iter())
                .flat_map(|v| source.vertices[v])
                .map(|v| f64::from(v).abs()),
        )
        .fold(0., f64::max);
    if operand_max > feature * 1e8 {
        return Err(unsupported(
            "branch surface operands exceed final local conditioning bound",
        ));
    }
    for (&v, &p) in &precise {
        mesh.vertices
            .insert(v, boundary_extrude::represented(p, feature)?);
    }
    for p in ports.iter().flat_map(|p| &p.vertices) {
        boundary_extrude::represented(source.vertices[p].map(f64::from), feature)?;
    }
    for (id, tri, p) in precise_faces {
        let actual = tri.map(|k| mesh.vertices[&mesh.faces[&id].vertices[k]].map(f64::from));
        let d = |a: [f64; 3], b: [f64; 3]| std::array::from_fn(|k| a[k] - b[k]);
        let old = cross(d(p[1], p[0]), d(p[2], p[0]));
        let new = cross(d(actual[1], actual[0]), d(actual[2], actual[0]));
        if dot(old, new) <= dot(old, old).sqrt() * dot(new, new).sqrt() * 1e-8 {
            return Err(unsupported("branch represented triangle reverses"));
        }
    }
    rebuild_edges(&mut mesh)?;
    let old = source
        .edges
        .values()
        .map(|e| key(e.vertices))
        .collect::<BTreeSet<_>>();
    for edge in mesh.edges.values_mut() {
        if !old.contains(&key(edge.vertices)) {
            edge.seam = true;
        }
    }
    // Every selected port edge and shared central seam must now have two opposite
    // incidences. No disconnected collars or coincident-but-unwelded seams publish.
    let mut counts = BTreeMap::<[VertexId; 2], (usize, i32)>::new();
    for f in mesh.faces.values() {
        for (i, j) in f.boundary_corner_pairs()? {
            let pair = [f.vertices[i], f.vertices[j]];
            let e = counts.entry(key(pair)).or_default();
            e.0 += 1;
            e.1 += if pair[0] < pair[1] { 1 } else { -1 };
        }
    }
    for pair in ports.iter().flat_map(|p| p.pairs.iter().copied()).chain(
        seams
            .iter()
            .flat_map(|s| s.windows(2).map(|p| key([p[0], p[1]]))),
    ) {
        if counts[&pair] != (2, 0) {
            return Err(invalid(
                "branch attachment/seam failed shared oriented incidence audit",
            ));
        }
    }
    let mut result = detail_plan::finish(source, mesh, roles, provenance)?;
    result.vertex_roles.insert("inserted".into(), generated);
    result
        .vertex_roles
        .insert("junction_ends".into(), vec![u, v]);
    for i in 0..3 {
        result
            .vertex_roles
            .insert(format!("port.{i}"), ports[i].vertices.clone());
        result
            .vertex_roles
            .insert(format!("junction.{i}"), rings[i].clone());
        boundary_extrude::install_edge_role(&mut result, &format!("port.{i}"), &ports[i].pairs);
        let pairs = seams[i].windows(2).map(|p| key([p[0], p[1]])).collect();
        boundary_extrude::install_edge_role(&mut result, &format!("seam.{i}"), &pairs);
    }
    Ok(result)
}
