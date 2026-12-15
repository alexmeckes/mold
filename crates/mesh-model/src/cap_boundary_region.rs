//! One exact planar cap with named holes on existing directed boundary rims.
//! Every cap corner/edge reuses source identity; no coordinate is constructed.
use super::*;
use num_bigint::BigInt;
use num_traits::Signed;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NamedHole {
    pub name: String,
    pub edges: Vec<EdgeId>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub material: u32,
}
struct Rim {
    vertices: Vec<VertexId>,
    edges: Vec<EdgeId>,
}
type Incidence = BTreeMap<[VertexId; 2], Vec<(FaceId, VertexId, VertexId)>>;
fn triangle_bound(mesh: &PolyMesh) -> usize {
    mesh.faces.values().fold(0usize, |sum, face| {
        sum.saturating_add(
            face.vertices
                .len()
                .saturating_add(face.hole_starts.len().saturating_mul(2))
                .saturating_sub(2),
        )
    })
}
fn rim(
    source: &PolyMesh,
    selected: &[EdgeId],
    owners: &Incidence,
    by_pair: &BTreeMap<[VertexId; 2], EdgeId>,
) -> Result<Rim, ModelError> {
    if !(3..=64).contains(&selected.len())
        || selected.iter().collect::<BTreeSet<_>>().len() != selected.len()
    {
        return Err(invalid(
            "cap boundary region requires 3..64 distinct edges per rim",
        ));
    }
    let mut next = BTreeMap::new();
    for edge in selected {
        let edge = source
            .edges
            .get(edge)
            .ok_or_else(|| invalid("missing cap rim edge"))?;
        let incident = owners
            .get(&key(edge.vertices))
            .ok_or_else(|| invalid("unowned cap rim edge"))?;
        let &[(_, a, b)] = incident.as_slice() else {
            return Err(invalid(
                "cap rim edges require exactly one incident source face",
            ));
        };
        // The generated cap must traverse every shared edge opposite its owner.
        if next.insert(b, a).is_some() {
            return Err(invalid("cap rim has branched directed incidence"));
        }
    }
    if next.values().collect::<BTreeSet<_>>().len() != next.len() {
        return Err(invalid("cap rim has branched incoming incidence"));
    }
    let start = *next.first_key_value().unwrap().0;
    let mut current = start;
    let mut vertices = vec![];
    let mut edges = vec![];
    loop {
        vertices.push(current);
        let successor = next
            .remove(&current)
            .ok_or_else(|| invalid("cap rim is not a closed cycle"))?;
        edges.push(by_pair[&key([current, successor])]);
        current = successor;
        if current == start {
            break;
        }
    }
    if !next.is_empty() || vertices.len() != selected.len() {
        return Err(invalid("cap rim must be one connected simple cycle"));
    }
    Ok(Rim { vertices, edges })
}

fn exact_projection(source: &PolyMesh, rings: &[Rim]) -> Result<Vec<[f32; 2]>, ModelError> {
    let points: Vec<[BigInt; 3]> = rings
        .iter()
        .flat_map(|r| &r.vertices)
        .map(|v| source.vertices[v].map(boolean::integer))
        .collect();
    let difference =
        |point: &[BigInt; 3]| std::array::from_fn::<_, 3, _>(|k| &point[k] - &points[0][k]);
    let zero = BigInt::from(0);
    let normal = (1..rings[0].vertices.len() - 1)
        .find_map(|i| {
            let a = difference(&points[i]);
            let b = difference(&points[i + 1]);
            let n = [
                &a[1] * &b[2] - &a[2] * &b[1],
                &a[2] * &b[0] - &a[0] * &b[2],
                &a[0] * &b[1] - &a[1] * &b[0],
            ];
            n.iter().any(|v| *v != zero).then_some(n)
        })
        .ok_or_else(|| invalid("cap outer rim is collinear"))?;
    if points.iter().any(|p| {
        let d = difference(p);
        (0..3).map(|k| &d[k] * &normal[k]).sum::<BigInt>() != zero
    }) {
        return Err(unsupported(
            "cap boundary region requires exact represented coplanarity",
        ));
    }
    let drop = (0..3)
        .max_by(|&a, &b| normal[a].abs().cmp(&normal[b].abs()))
        .unwrap();
    let axes = match drop {
        0 => [1, 2],
        1 => [2, 0],
        _ => [0, 1],
    };
    Ok(rings
        .iter()
        .flat_map(|r| &r.vertices)
        .map(|v| [source.vertices[v][axes[0]], source.vertices[v][axes[1]]])
        .collect())
}

pub(crate) fn build(
    source: &PolyMesh,
    outer: &[EdgeId],
    holes: &[NamedHole],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    if source.faces.len() > 4096
        || source.vertices.len() > 16384
        || source.edges.len() > 32768
        || triangle_bound(source) > 16384
    {
        return Err(unsupported(
            "cap boundary region source exceeds 4096 faces, 16384 vertices, 32768 edges or 16384 triangles",
        ));
    }
    if holes.len() > 8 {
        return Err(unsupported(
            "cap boundary region supports at most 8 named holes",
        ));
    }
    let mut names = BTreeSet::new();
    for hole in holes {
        if hole.name.is_empty()
            || hole.name.len() > 64
            || !hole
                .name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
            || !names.insert(&hole.name)
        {
            return Err(invalid(
                "cap hole names must be unique ASCII alphanumeric/_.- strings of 1..64 bytes",
            ));
        }
    }
    validate(source)?;
    merge_vertices::manifold(source)
        .map_err(|e| unsupported(format!("cap boundary region source manifold: {e}")))?;
    let mut owners = Incidence::new();
    for (&id, face) in &source.faces {
        for (i, j) in face.boundary_corner_pairs()? {
            let (a, b) = (face.vertices[i], face.vertices[j]);
            owners.entry(key([a, b])).or_default().push((id, a, b));
        }
    }
    let by_pair = source
        .edges
        .iter()
        .map(|(&id, e)| (key(e.vertices), id))
        .collect();
    let mut rings = vec![rim(source, outer, &owners, &by_pair)?];
    for hole in holes {
        rings.push(rim(source, &hole.edges, &owners, &by_pair)?);
    }
    let mut used = BTreeSet::new();
    if rings
        .iter()
        .flat_map(|r| &r.vertices)
        .any(|v| !used.insert(*v))
    {
        return Err(invalid("cap rims must be vertex-disjoint"));
    }
    let projected = exact_projection(source, &rings)?;
    let mut min = [f64::INFINITY; 2];
    let mut max = [f64::NEG_INFINITY; 2];
    for p in &projected[..rings[0].vertices.len()] {
        for k in 0..2 {
            min[k] = min[k].min(f64::from(p[k]));
            max[k] = max[k].max(f64::from(p[k]));
        }
    }
    if (0..2).any(|k| max[k] <= min[k]) {
        return Err(invalid("cap projected outer bounds are degenerate"));
    }
    let uvs: Vec<[f32; 2]> = projected
        .iter()
        .map(|p| std::array::from_fn(|k| ((f64::from(p[k]) - min[k]) / (max[k] - min[k])) as f32))
        .collect();
    let mut face = PolyFace {
        vertices: rings
            .iter()
            .flat_map(|r| r.vertices.iter().copied())
            .collect(),
        corner_uvs: uvs,
        material: params.material,
        shading: FaceShading::Flat,
        quad_diagonal: None,
        hole_starts: vec![],
        hole_names: holes.iter().map(|h| h.name.clone()).collect(),
    };
    let mut offset = rings[0].vertices.len();
    for ring in &rings[1..] {
        face.hole_starts.push(offset as u32);
        offset += ring.vertices.len();
    }
    let added_triangles = face.vertices.len() + 2 * holes.len() - 2;
    if triangle_bound(source).saturating_add(added_triangles) > 16384 {
        return Err(unsupported(
            "cap boundary region result exceeds 16384 derived triangles",
        ));
    }
    // Reuse ordinary exact projected rim, hole containment, winding and existing
    // hole-aware triangulation checks. No bridge is published in the polygon.
    let triangles = face_triangles(source, &face)?;
    for triangle in triangles {
        if orient(
            face.corner_uvs[triangle[0]],
            face.corner_uvs[triangle[1]],
            face.corner_uvs[triangle[2]],
        ) != orient(
            projected[triangle[0]],
            projected[triangle[1]],
            projected[triangle[2]],
        ) {
            return Err(unsupported(
                "cap normalized UV chart collapses or reverses a physical triangle",
            ));
        }
    }
    let provenance = rings
        .iter()
        .flat_map(|r| &r.edges)
        .flat_map(|id| {
            owners[&key(source.edges[id].vertices)]
                .iter()
                .map(|owner| owner.0)
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut mesh = source.clone();
    let cap = FaceId(alloc(&mut mesh)?);
    mesh.faces.insert(cap, face);
    // All polygon boundary pairs already exist as selected source edges. Do not
    // rebuild/relabel edges or alter inherited seam/crease policy at the cap.
    validate(&mesh)?;
    merge_vertices::manifold(&mesh)
        .map_err(|e| unsupported(format!("cap boundary region result manifold: {e}")))?;
    let mut plan = game::explicit_plan(
        source,
        mesh,
        BTreeMap::from([("faces".into(), vec![cap]), ("cap".into(), vec![cap])]),
    )?;
    plan.literal_positions = true;
    plan.provenance.insert(cap, provenance);
    let mut all_vertices = vec![];
    let mut all_edges = vec![];
    for (i, ring) in rings.into_iter().enumerate() {
        all_vertices.extend(&ring.vertices);
        all_edges.extend(&ring.edges);
        let role = if i == 0 {
            "outer".into()
        } else {
            format!("holes.{}", holes[i - 1].name)
        };
        plan.vertex_roles.insert(role.clone(), ring.vertices);
        plan.edge_roles.insert(role, ring.edges);
    }
    plan.vertex_roles.insert("rims".into(), all_vertices);
    plan.edge_roles.insert("rims".into(), all_edges);
    Ok(plan)
}
