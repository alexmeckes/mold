//! Explicit sampled cubic bridges attached to two existing boundary loops.
use super::*;

struct Boundary {
    vertices: Vec<VertexId>,
    owners: BTreeMap<[VertexId; 2], FaceId>,
    policies: BTreeMap<[VertexId; 2], (bool, f32)>,
}

fn boundary(
    source: &PolyMesh,
    edges: &[EdgeId],
    anchor: [f32; 3],
    tolerance: f32,
) -> Result<Boundary, ModelError> {
    let mut next = BTreeMap::new();
    let mut previous = BTreeSet::new();
    let mut owners = BTreeMap::new();
    let mut policies = BTreeMap::new();
    for id in edges {
        let edge = source
            .edges
            .get(id)
            .ok_or_else(|| invalid("missing surface matched bridge boundary edge"))?;
        let pair = key(edge.vertices);
        if policies.insert(pair, (edge.seam, edge.crease)).is_some() {
            return Err(invalid(
                "surface matched bridge requires distinct selected edges",
            ));
        }
        let mut incident = vec![];
        for (&id, face) in &source.faces {
            for (i, j) in face.boundary_corner_pairs()? {
                let [a, b] = [face.vertices[i], face.vertices[j]];
                if key([a, b]) == pair {
                    incident.push((id, a, b));
                }
            }
        }
        if incident.len() != 1 {
            return Err(unsupported(
                "surface matched bridge selected edges must be open boundaries",
            ));
        }
        let (owner, a, b) = incident[0];
        if next.insert(a, b).is_some() || !previous.insert(b) {
            return Err(invalid(
                "surface matched bridge boundary branches or has mixed winding",
            ));
        }
        owners.insert(pair, owner);
    }
    let mut ranked = next
        .keys()
        .map(|&v| {
            let d = sub(source.vertices[&v], anchor);
            (dot(d, d), v)
        })
        .collect::<Vec<_>>();
    ranked.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    if ranked[0].0 > f64::from(tolerance).powi(2) {
        return Err(invalid(
            "surface matched bridge anchor has no boundary vertex within tolerance",
        ));
    }
    if ranked.len() > 1
        && (ranked[1].0 - ranked[0].0).abs() <= ranked[1].0.max(f64::MIN_POSITIVE) * 1e-12
    {
        return Err(invalid(
            "surface matched bridge anchor must uniquely identify its nearest boundary vertex",
        ));
    }
    let start = ranked[0].1;
    let mut cursor = start;
    let mut vertices = vec![];
    for _ in 0..edges.len() {
        vertices.push(cursor);
        cursor = next.remove(&cursor).ok_or_else(|| {
            invalid("surface matched bridge requires a connected oriented closed loop")
        })?;
    }
    if cursor != start
        || !next.is_empty()
        || vertices.iter().copied().collect::<BTreeSet<_>>().len() != vertices.len()
    {
        return Err(invalid(
            "surface matched bridge requires one simple closed loop per selection",
        ));
    }
    Ok(Boundary {
        vertices,
        owners,
        policies,
    })
}

/// Boundary-rail Hermite controls derived from adjacent surface triangles.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SurfaceMatchedBridgeParameters {
    pub first_anchor: [f32; 3],
    pub second_anchor: [f32; 3],
    pub anchor_tolerance: f32,
    /// 0 retains a chord derivative, 1 projects it into the adjacent tangent plane.
    pub strength: [f32; 2],
    pub segments: u32,
    /// Maximum actual sampled boundary triangle normal disagreement, in radians.
    pub max_boundary_angle_radians: f32,
}

pub(crate) fn edge_normal(
    mesh: &PolyMesh,
    face: FaceId,
    pair: [VertexId; 2],
) -> Result<[f64; 3], ModelError> {
    let face = &mesh.faces[&face];
    let triangle = face_triangles(mesh, face)?
        .into_iter()
        .find(|t| {
            pair.iter()
                .all(|v| t.iter().any(|i| face.vertices[*i] == *v))
        })
        .ok_or_else(|| unsupported("surface matching cannot resolve boundary owner triangle"))?;
    let [a, b, c] = triangle.map(|i| mesh.vertices[&face.vertices[i]]);
    let n = cross(sub(b, a), sub(c, a));
    let length = dot(n, n).sqrt();
    if length <= 0. || !length.is_finite() {
        return Err(unsupported(
            "surface matching has unresolved owner triangle normal",
        ));
    }
    Ok(n.map(|v| v / length))
}

pub(crate) fn vertex_normal(
    source: &PolyMesh,
    v: VertexId,
    owners: &BTreeMap<[VertexId; 2], FaceId>,
) -> Result<[f64; 3], ModelError> {
    let mut sum = [0.; 3];
    for (&pair, &owner) in owners.iter().filter(|(pair, _)| pair.contains(&v)) {
        let normal = edge_normal(source, owner, pair)?;
        for k in 0..3 {
            sum[k] += normal[k];
        }
    }
    let length = dot(sum, sum).sqrt();
    if length < 1e-6 || !length.is_finite() {
        return Err(unsupported("surface matching boundary normals cancel"));
    }
    Ok(sum.map(|v| v / length))
}

pub(crate) fn angle_parameter(angle: f32) -> Result<(), ModelError> {
    if !angle.is_finite() || angle <= 0. || angle > std::f32::consts::FRAC_PI_2 {
        return Err(invalid(
            "surface matching requires 0<max_boundary_angle_radians<=pi/2",
        ));
    }
    Ok(())
}

pub(crate) fn audit_boundary(
    source: &PolyMesh,
    mesh: &PolyMesh,
    faces: &[FaceId],
    owners: &BTreeMap<[VertexId; 2], FaceId>,
    angle: f32,
) -> Result<(), ModelError> {
    let threshold = f64::from(angle).cos();
    for (&pair, &owner) in owners {
        let candidates = faces
            .iter()
            .filter(|id| {
                let face = &mesh.faces[id];
                face.boundary_corner_pairs().is_ok_and(|pairs| {
                    pairs
                        .into_iter()
                        .any(|(i, j)| key([face.vertices[i], face.vertices[j]]) == pair)
                })
            })
            .copied()
            .collect::<Vec<_>>();
        if candidates.len() != 1 {
            return Err(unsupported(
                "surface matching boundary must have one generated incident face",
            ));
        }
        let a = edge_normal(source, owner, pair)?;
        let b = edge_normal(mesh, candidates[0], pair)?;
        if dot(a, b) + 1e-12 < threshold {
            return Err(unsupported(format!(
                "surface matching sampled boundary angle {:.9} exceeds max_boundary_angle_radians {:.9}",
                dot(a, b).clamp(-1., 1.).acos(),
                angle,
            )));
        }
    }
    Ok(())
}

pub(crate) fn build(
    source: &PolyMesh,
    first: &[EdgeId],
    second: &[EdgeId],
    params: &SurfaceMatchedBridgeParameters,
) -> Result<OperationPlan, ModelError> {
    let SurfaceMatchedBridgeParameters {
        first_anchor,
        second_anchor,
        anchor_tolerance,
        strength,
        segments,
        max_boundary_angle_radians,
    } = *params;
    angle_parameter(max_boundary_angle_radians)?;
    if first.len() != second.len()
        || !(3..=64).contains(&first.len())
        || !(2..=64).contains(&segments)
    {
        return Err(invalid(
            "surface matched bridge requires two equal loops of 3..64 edges and 2..64 segments",
        ));
    }
    if !anchor_tolerance.is_finite()
        || anchor_tolerance <= 0.
        || first_anchor
            .iter()
            .chain(&second_anchor)
            .any(|v| !v.is_finite())
        || strength
            .iter()
            .any(|v| !v.is_finite() || !(0. ..=2.).contains(v))
    {
        return Err(invalid(
            "surface matched bridge requires finite anchors, positive tolerance and strengths in 0..2",
        ));
    }
    if source.edges.len() > 32768
        || source.faces.len() + first.len() * segments as usize > 16384
        || source.vertices.len() + first.len() * (segments as usize - 1) > 65536
    {
        return Err(unsupported(
            "surface matched bridge exceeds bounded source or generated topology budgets",
        ));
    }
    // Generated and source budgets must precede full source validation.
    boundary_extrude::source_budget(source)?;
    let a = boundary(source, first, first_anchor, anchor_tolerance)?;
    let mut b = boundary(source, second, second_anchor, anchor_tolerance)?;
    // Keep the explicit anchor at index zero while reversing source winding.
    b.vertices[1..].reverse();
    let n = a.vertices.len();
    if a.vertices.iter().any(|v| b.vertices.contains(v)) {
        return Err(invalid(
            "surface matched bridge boundary loops must be disjoint",
        ));
    }
    let derivatives = (0..n)
        .map(|i| {
            let chord = sub(
                source.vertices[&b.vertices[i]],
                source.vertices[&a.vertices[i]],
            );
            let na = vertex_normal(source, a.vertices[i], &a.owners)?;
            let nb = vertex_normal(source, b.vertices[i], &b.owners)?;
            Ok([
                std::array::from_fn(|k| chord[k] - f64::from(strength[0]) * dot(chord, na) * na[k]),
                std::array::from_fn(|k| chord[k] - f64::from(strength[1]) * dot(chord, nb) * nb[k]),
            ])
        })
        .collect::<Result<Vec<[[f64; 3]; 2]>, ModelError>>()?;
    let min_edge = (0..n)
        .flat_map(|i| [(&a.vertices, i), (&b.vertices, i)])
        .map(|(ring, i)| {
            let d = sub(
                source.vertices[&ring[i]],
                source.vertices[&ring[(i + 1) % n]],
            );
            dot(d, d).sqrt()
        })
        .fold(f64::INFINITY, f64::min);
    let mut mesh = source.clone();
    let mut rings = vec![a.vertices.clone()];
    let mut precise_rings = vec![
        a.vertices
            .iter()
            .map(|v| source.vertices[v].map(f64::from))
            .collect::<Vec<_>>(),
    ];
    let mut precise_targets = BTreeMap::new();
    let mut generated = vec![];
    for sample in 1..segments {
        let t = f64::from(sample) / f64::from(segments);
        let u = 1. - t;
        let feature = min_edge / f64::from(segments);
        let mut ring = vec![];
        let mut precise_ring = vec![];
        for (i, derivative) in derivatives.iter().enumerate() {
            let pa = source.vertices[&a.vertices[i]].map(f64::from);
            let pb = source.vertices[&b.vertices[i]].map(f64::from);
            let p = std::array::from_fn(|k| {
                pa[k]
                    + (3. * t * t - 2. * t * t * t) * (pb[k] - pa[k])
                    + t * u * u * derivative[0][k]
                    - t * t * u * derivative[1][k]
            });
            let v = add_vertex(&mut mesh, boundary_extrude::represented(p, feature)?)?;
            precise_targets.insert(v, p);
            precise_ring.push(p);
            ring.push(v);
            generated.push(v);
        }
        rings.push(ring);
        precise_rings.push(precise_ring);
    }
    rings.push(b.vertices.clone());
    precise_rings.push(
        b.vertices
            .iter()
            .map(|v| source.vertices[v].map(f64::from))
            .collect(),
    );
    // Interpolated profiles may approach cancellation even when both source
    // loops are large. Carry the actual smallest profile edge, rail and center
    // interval (including the final interval) into every original f64 target's
    // representation audit, rather than checking an already rounded target.
    let distance =
        |p: [f64; 3], q: [f64; 3]| (0..3).map(|k| (p[k] - q[k]).powi(2)).sum::<f64>().sqrt();
    let mut actual_feature = min_edge;
    for ring in &precise_rings {
        for i in 0..n {
            actual_feature = actual_feature.min(distance(ring[i], ring[(i + 1) % n]));
        }
    }
    for pair in precise_rings.windows(2) {
        for (&a, &b) in pair[0].iter().zip(&pair[1]) {
            actual_feature = actual_feature.min(distance(a, b));
        }
    }
    if actual_feature <= 0. || !actual_feature.is_finite() {
        return Err(unsupported(
            "surface matched bridge collapses an actual sampled edge or rail",
        ));
    }
    for (&id, &p) in &precise_targets {
        mesh.vertices
            .insert(id, boundary_extrude::represented(p, actual_feature)?);
    }
    let mut faces = vec![];
    let mut provenance = BTreeMap::new();
    let mut circumferential = BTreeMap::new();
    for segment in 0..segments as usize {
        for i in 0..n {
            let j = (i + 1) % n;
            let ap = key([a.vertices[i], a.vertices[j]]);
            let bp = key([b.vertices[i], b.vertices[j]]);
            let pa = a.owners[&ap];
            let pb = b.owners[&bp];
            let uv1a = source.game_attributes.uv1.contains_key(&pa);
            let uv1b = source.game_attributes.uv1.contains_key(&pb);
            let colorsa = source.game_attributes.colors.get(&pa);
            let colorsb = source.game_attributes.colors.get(&pb);
            if uv1a != uv1b || colorsa.is_some() != colorsb.is_some() {
                return Err(unsupported(
                    "surface matched bridge corresponding source charts require all-or-none UV1/colors",
                ));
            }
            let vertices = [
                rings[segment][j],
                rings[segment][i],
                rings[segment + 1][i],
                rings[segment + 1][j],
            ];
            let chart = vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
            let face = add_face(
                &mut mesh,
                vertices.to_vec(),
                chart.clone(),
                source.faces[&pa].material,
            )?;
            mesh.faces.get_mut(&face).unwrap().shading = source.faces[&pa].shading;
            mesh.faces.get_mut(&face).unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
            if face_triangles(&mesh, &mesh.faces[&face]).is_err() {
                mesh.faces.get_mut(&face).unwrap().quad_diagonal = Some(QuadDiagonal::OneThree);
                face_triangles(&mesh, &mesh.faces[&face])?;
            }
            if uv1a {
                mesh.game_attributes.uv1.insert(face, chart);
            }
            if let (Some(ac), Some(bc)) = (colorsa, colorsb) {
                let sample = |k: usize, t: f64| {
                    let ai = source.faces[&pa]
                        .vertices
                        .iter()
                        .position(|v| *v == a.vertices[k])
                        .unwrap();
                    let bi = source.faces[&pb]
                        .vertices
                        .iter()
                        .position(|v| *v == b.vertices[k])
                        .unwrap();
                    std::array::from_fn(|channel| {
                        (f64::from(ac[ai][channel]) * (1. - t) + f64::from(bc[bi][channel]) * t)
                            as f32
                    })
                };
                let t0 = segment as f64 / f64::from(segments);
                let t1 = (segment + 1) as f64 / f64::from(segments);
                mesh.game_attributes.colors.insert(
                    face,
                    vec![sample(j, t0), sample(i, t0), sample(i, t1), sample(j, t1)],
                );
            }
            faces.push(face);
            provenance.insert(face, vec![pa, pb]);
            if segment > 0 {
                circumferential.insert(
                    key([rings[segment][i], rings[segment][j]]),
                    a.policies[&ap].1.max(b.policies[&bp].1),
                );
            }
        }
    }
    // Stored diagonals also expose thin triangles whose edge lengths alone do
    // not describe the represented feature. Use their f64 altitudes, and audit
    // source profile/rotation operands as well as every original generated
    // target against that final common feature.
    let position = |v: VertexId| {
        precise_targets
            .get(&v)
            .copied()
            .unwrap_or(mesh.vertices[&v].map(f64::from))
    };
    for id in &faces {
        let face = &mesh.faces[id];
        for triangle in face_triangles(&mesh, face)? {
            let p = triangle.map(|i| position(face.vertices[i]));
            let difference = |a: [f64; 3], b: [f64; 3]| std::array::from_fn(|k| a[k] - b[k]);
            let normal = cross(difference(p[1], p[0]), difference(p[2], p[0]));
            let area = dot(normal, normal).sqrt();
            for i in 0..3 {
                actual_feature = actual_feature.min(area / distance(p[i], p[(i + 1) % 3]));
            }
        }
    }
    if actual_feature <= 0. || !actual_feature.is_finite() {
        return Err(unsupported(
            "surface matched bridge has unresolved triangle altitudes",
        ));
    }
    if derivatives
        .iter()
        .flatten()
        .flatten()
        .any(|v| v.abs() > actual_feature * 1e8)
    {
        return Err(unsupported(
            "surface matched bridge derivative exceeds final conditioning bound",
        ));
    }
    for v in a.vertices.iter().chain(&b.vertices) {
        boundary_extrude::represented(source.vertices[v].map(f64::from), actual_feature)?;
    }
    for (&v, &p) in &precise_targets {
        boundary_extrude::represented(p, actual_feature)?;
        debug_assert_eq!(mesh.vertices[&v], p.map(|v| v as f32));
    }
    audit_boundary(source, &mesh, &faces, &a.owners, max_boundary_angle_radians)?;
    audit_boundary(source, &mesh, &faces, &b.owners, max_boundary_angle_radians)?;
    rebuild_edges(&mut mesh)?;
    let existing = source
        .edges
        .values()
        .map(|e| key(e.vertices))
        .collect::<BTreeSet<_>>();
    for edge in mesh.edges.values_mut() {
        if !existing.contains(&key(edge.vertices)) {
            edge.seam = true;
            edge.crease = circumferential
                .get(&key(edge.vertices))
                .copied()
                .unwrap_or(0.);
        }
    }
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("faces".into(), faces.clone()), ("bridge".into(), faces)]),
        provenance,
    )?;
    plan.vertex_roles.insert("first".into(), a.vertices.clone());
    plan.vertex_roles
        .insert("second".into(), b.vertices.clone());
    plan.vertex_roles.insert("inserted".into(), generated);
    for (i, ring) in rings.iter().enumerate().skip(1).take(segments as usize - 1) {
        plan.vertex_roles.insert(format!("ring_{i}"), ring.clone());
    }
    boundary_extrude::install_edge_role(&mut plan, "first", &a.policies.keys().copied().collect());
    boundary_extrude::install_edge_role(&mut plan, "second", &b.policies.keys().copied().collect());
    Ok(plan)
}
