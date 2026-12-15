//! Anchored one-to-one boundary stitching on two already-published components.
//! Primary coordinates/identity survive; only moving-rim vertices/edges retire.
use super::*;
use num_bigint::BigInt;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub primary_start: VertexId,
    pub moving_start: VertexId,
    pub max_displacement: f64,
}
type Owners = BTreeMap<[VertexId; 2], Vec<(FaceId, VertexId, VertexId)>>;
struct Rim {
    vertices: Vec<VertexId>,
    edges: Vec<EdgeId>,
    faces: BTreeSet<FaceId>,
}
fn source_bounds(source: &PolyMesh) -> Result<(), ModelError> {
    let triangles = source.faces.values().fold(0usize, |sum, f| {
        sum.saturating_add(
            f.vertices
                .len()
                .saturating_add(f.hole_starts.len().saturating_mul(2))
                .saturating_sub(2),
        )
    });
    if source.faces.len() > 4096
        || source.vertices.len() > 16384
        || source.edges.len() > 32768
        || triangles > 16384
    {
        return Err(unsupported(
            "boundary stitch source exceeds 4096 faces, 16384 vertices, 32768 edges or 16384 triangles",
        ));
    }
    Ok(())
}
fn rim(
    source: &PolyMesh,
    selected: &[EdgeId],
    start: VertexId,
    reverse: bool,
    owners: &Owners,
    edge_ids: &BTreeMap<[VertexId; 2], EdgeId>,
) -> Result<Rim, ModelError> {
    let mut next = BTreeMap::new();
    let mut faces = BTreeSet::new();
    for id in selected {
        let e = source
            .edges
            .get(id)
            .ok_or_else(|| invalid("missing boundary stitch rim edge"))?;
        let incident = &owners[&key(e.vertices)];
        let &[(face, a, b)] = incident.as_slice() else {
            return Err(invalid(
                "boundary stitch rim edges require exactly one incident source face",
            ));
        };
        faces.insert(face);
        let (a, b) = if reverse { (b, a) } else { (a, b) };
        if next.insert(a, b).is_some() {
            return Err(invalid(
                "boundary stitch rim has branched directed incidence",
            ));
        }
    }
    if next.values().collect::<BTreeSet<_>>().len() != next.len() || !next.contains_key(&start) {
        return Err(invalid(
            "boundary stitch start must belong to its simple boundary cycle",
        ));
    }
    let mut vertices = vec![];
    let mut edges = vec![];
    let mut current = start;
    loop {
        vertices.push(current);
        let successor = next
            .remove(&current)
            .ok_or_else(|| invalid("boundary stitch rim is an open chain"))?;
        edges.push(edge_ids[&key([current, successor])]);
        current = successor;
        if current == start {
            break;
        }
    }
    if !next.is_empty() || vertices.len() != selected.len() {
        return Err(invalid(
            "boundary stitch rim must be one connected simple cycle",
        ));
    }
    let incident_vertices = vertices.iter().copied().collect::<BTreeSet<_>>();
    for (&id, face) in &source.faces {
        if face.vertices.iter().any(|v| incident_vertices.contains(v)) {
            faces.insert(id);
        }
    }
    Ok(Rim {
        vertices,
        edges,
        faces,
    })
}
fn component(owners: &Owners, start: FaceId) -> BTreeSet<FaceId> {
    let mut adjacent = BTreeMap::<FaceId, Vec<FaceId>>::new();
    for faces in owners.values() {
        if let [(a, _, _), (b, _, _)] = faces.as_slice() {
            adjacent.entry(*a).or_default().push(*b);
            adjacent.entry(*b).or_default().push(*a);
        }
    }
    let mut reached = BTreeSet::from([start]);
    let mut pending = vec![start];
    while let Some(face) = pending.pop() {
        for next in adjacent.get(&face).into_iter().flatten() {
            if reached.insert(*next) {
                pending.push(*next);
            }
        }
    }
    reached
}
// Source f32 values embed exactly in f64. In common integer units 2^-1074,
// compare squared displacement with the authored f64 bound without sqrt,
// rounded hypot, f32 conversion of the bound, or epsilon. This is independent
// of every later shape/conditioning audit; equality alone cannot authorize a weld.
fn motion_within(a: [f32; 3], b: [f32; 3], bound: f64) -> bool {
    let bound = spatial::dyadic64(bound);
    let distance = (0..3)
        .map(|k| {
            let d = spatial::dyadic64(f64::from(a[k])) - spatial::dyadic64(f64::from(b[k]));
            &d * &d
        })
        .sum::<BigInt>();
    distance <= &bound * &bound
}
fn exact_normal(mesh: &PolyMesh, face: &PolyFace, triangle: [usize; 3]) -> [BigInt; 3] {
    let [p, q, r] = triangle.map(|i| mesh.vertices[&face.vertices[i]].map(boolean::integer));
    let a = std::array::from_fn::<_, 3, _>(|k| &q[k] - &p[k]);
    let b = std::array::from_fn::<_, 3, _>(|k| &r[k] - &p[k]);
    [
        &a[1] * &b[2] - &a[2] * &b[1],
        &a[2] * &b[0] - &a[0] * &b[2],
        &a[0] * &b[1] - &a[1] * &b[0],
    ]
}
fn triangle_keys(triangles: &[[usize; 3]]) -> Vec<[usize; 3]> {
    let mut keys = triangles
        .iter()
        .map(|t| {
            let first = (0..3).min_by_key(|&i| t[i]).unwrap();
            [t[first], t[(first + 1) % 3], t[(first + 2) % 3]]
        })
        .collect::<Vec<_>>();
    keys.sort();
    keys
}
fn audit_faces(
    source: &PolyMesh,
    result: &PolyMesh,
    faces: &BTreeSet<FaceId>,
    targets: &BTreeSet<VertexId>,
) -> Result<(), ModelError> {
    for id in faces {
        let old = &source.faces[id];
        let new = &result.faces[id];
        let triangles = face_triangles(source, old)?;
        // Triangle emission order/cyclic rotation is not a physical diagonal.
        if triangle_keys(&triangles) != triangle_keys(&face_triangles(result, new)?) {
            return Err(unsupported(
                "boundary stitch must preserve each affected physical triangulation",
            ));
        }
        for triangle in triangles {
            let a = exact_normal(source, old, triangle);
            let b = exact_normal(result, new, triangle);
            let d = (0..3).map(|k| &a[k] * &b[k]).sum::<BigInt>();
            let aa = a.iter().map(|x| x * x).sum::<BigInt>();
            let bb = b.iter().map(|x| x * x).sum::<BigInt>();
            if d <= BigInt::from(0) || &d * &d * BigInt::from(1_000_000_000_000u64) <= aa * bb {
                return Err(unsupported(
                    "boundary stitch inverts, degenerates or ambiguously rotates an incident triangle",
                ));
            }
            // Retain the ordinary f64 counterpart of the exact cosine guard.
            let normal = |mesh: &PolyMesh, face: &PolyFace| {
                let [a, b, c] = triangle.map(|i| mesh.vertices[&face.vertices[i]]);
                cross(sub(b, a), sub(c, a))
            };
            let a = normal(source, old);
            let b = normal(result, new);
            if dot(a, b) <= 1e-6 * dot(a, a).sqrt() * dot(b, b).sqrt() {
                return Err(unsupported(
                    "boundary stitch incident triangle orientation is unresolved",
                ));
            }
        }
        // Same ordinary dimension-relative target resolution bound used by
        // merge_vertices. Coordinates are copied literally, but local shape
        // conditioning still has to pass after the simultaneous correspondence.
        let scale = new
            .boundary_corner_pairs()?
            .into_iter()
            .map(|(i, j)| {
                let d = sub(
                    result.vertices[&new.vertices[i]],
                    result.vertices[&new.vertices[j]],
                );
                dot(d, d).sqrt()
            })
            .fold(f64::INFINITY, f64::min);
        if !scale.is_finite()
            || scale <= 0.
            || new
                .vertices
                .iter()
                .filter(|v| targets.contains(*v))
                .any(|v| {
                    result.vertices[v]
                        .iter()
                        .any(|&x| f64::from(x).abs() * f64::from(f32::EPSILON) > scale * 2e-6)
                })
        {
            return Err(unsupported(
                "boundary stitch dimension-relative f32 target resolution audit failed",
            ));
        }
    }
    Ok(())
}
pub(crate) fn build(
    source: &PolyMesh,
    primary: &[EdgeId],
    moving: &[EdgeId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    source_bounds(source)?;
    if !(3..=64).contains(&primary.len())
        || primary.len() != moving.len()
        || primary.iter().collect::<BTreeSet<_>>().len() != primary.len()
        || moving.iter().collect::<BTreeSet<_>>().len() != moving.len()
        || !params.max_displacement.is_finite()
        || !(0.0..=1e6).contains(&params.max_displacement)
    {
        return Err(invalid(
            "boundary stitch needs equal 3..64 distinct rim edges and finite max_displacement in 0..1e6",
        ));
    }
    validate(source)?;
    merge_vertices::manifold(source)
        .map_err(|e| unsupported(format!("boundary stitch source manifold: {e}")))?;
    let mut owners = Owners::new();
    for (&id, f) in &source.faces {
        for (i, j) in f.boundary_corner_pairs()? {
            let (a, b) = (f.vertices[i], f.vertices[j]);
            owners.entry(key([a, b])).or_default().push((id, a, b));
        }
    }
    let edge_ids = source
        .edges
        .iter()
        .map(|(&id, e)| (key(e.vertices), id))
        .collect();
    let a = rim(
        source,
        primary,
        params.primary_start,
        false,
        &owners,
        &edge_ids,
    )?;
    let b = rim(
        source,
        moving,
        params.moving_start,
        true,
        &owners,
        &edge_ids,
    )?;
    let primary_vertices = a.vertices.iter().copied().collect::<BTreeSet<_>>();
    if b.vertices.iter().any(|v| primary_vertices.contains(v)) {
        return Err(invalid("boundary stitch rims must be vertex-disjoint"));
    }
    let primary_component = component(&owners, *a.faces.first().unwrap());
    let moving_component = component(&owners, *b.faces.first().unwrap());
    if !a.faces.is_subset(&primary_component)
        || !b.faces.is_subset(&moving_component)
        || !primary_component.is_disjoint(&moving_component)
    {
        return Err(unsupported(
            "boundary stitch requires distinct complete source face components",
        ));
    }
    let mapping = b
        .vertices
        .iter()
        .copied()
        .zip(a.vertices.iter().copied())
        .collect::<BTreeMap<_, _>>();
    for (&moving, &fixed) in &mapping {
        if !motion_within(
            source.vertices[&moving],
            source.vertices[&fixed],
            params.max_displacement,
        ) {
            return Err(unsupported(
                "boundary stitch correspondence exceeds authored f64 max_displacement",
            ));
        }
    }
    for (&primary, &moving) in a.edges.iter().zip(&b.edges) {
        let (a, b) = (&source.edges[&primary], &source.edges[&moving]);
        if a.seam != b.seam || a.crease.to_bits() != b.crease.to_bits() {
            return Err(unsupported(
                "boundary stitch paired seam/crease policies must agree bit-for-bit",
            ));
        }
    }
    let mapped = |v: VertexId| *mapping.get(&v).unwrap_or(&v);
    let retired_edges = b.edges.iter().copied().collect::<BTreeSet<_>>();
    let mut mesh = source.clone();
    for f in mesh.faces.values_mut() {
        for v in &mut f.vertices {
            *v = mapped(*v);
        }
        if f.vertices.iter().collect::<BTreeSet<_>>().len() != f.vertices.len() {
            return Err(unsupported(
                "boundary stitch would repeat a polygon corner or join rings",
            ));
        }
    }
    let mut pairs = BTreeSet::new();
    mesh.edges.retain(|id, _| !retired_edges.contains(id));
    for e in mesh.edges.values_mut() {
        e.vertices = e.vertices.map(mapped);
        if e.vertices[0] == e.vertices[1] || !pairs.insert(key(e.vertices)) {
            return Err(unsupported(
                "boundary stitch would collapse or reuse an unrelated edge",
            ));
        }
    }
    for old in mapping.keys() {
        mesh.vertices.remove(old);
    }
    audit_faces(source, &mesh, &b.faces, &primary_vertices)?;
    merge_vertices::manifold(&mesh)
        .map_err(|e| unsupported(format!("boundary stitch result manifold: {e}")))?;
    validate(&mesh)?;
    let faces = a.faces.union(&b.faces).copied().collect();
    let mut plan = game::explicit_plan(
        source,
        mesh,
        BTreeMap::from([
            ("faces".into(), faces),
            ("primary".into(), a.faces.into_iter().collect()),
            ("moving".into(), b.faces.into_iter().collect()),
        ]),
    )?;
    plan.literal_positions = true;
    plan.vertex_roles.insert("seam".into(), a.vertices);
    plan.edge_roles.insert("seam".into(), a.edges);
    Ok(plan)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_motion_is_independent_of_rounded_norm_and_conditioning() {
        // A represented dyadic 3-4-5 displacement, exactly at the authored bound.
        let a = [0., 0., 1.];
        let b = [3. / 32., 0., 1. + 4. / 32.];
        let bound = 5. / 32.;
        assert!(motion_within(a, b, bound));
        assert!(!motion_within(a, b, bound.next_down()));
        assert!(motion_within(a, b, bound.next_up()));
        assert!(motion_within([-0.; 3], [0.; 3], 0.));
        assert!(!motion_within([0.; 3], [f32::from_bits(1), 0., 0.], 0.));
        let subnormal = f64::from(f32::from_bits(1));
        assert!(motion_within(
            [0.; 3],
            [f32::from_bits(1), 0., 0.],
            subnormal
        ));
        assert!(!motion_within(
            [0.; 3],
            [f32::from_bits(1), 0., 0.],
            subnormal.next_down()
        ));
        assert!(motion_within(
            [f32::MAX, 0., 0.],
            [-f32::MAX, 0., 0.],
            f64::from(f32::MAX) * 2.
        ));
    }
}
