//! Linear open-section lofts welded to two existing oriented boundary chains.
use super::*;

fn represented(p: [f64; 3], scale: f64) -> Result<[f32; 3], ModelError> {
    if p.iter().any(|&v| v != 0. && (v as f32) == 0.) {
        return Err(unsupported(
            "attached chain loft nonzero target underflows f32",
        ));
    }
    boundary_extrude::represented(p, scale)
}

struct Boundary {
    vertices: Vec<VertexId>,
    owners: BTreeMap<[VertexId; 2], FaceId>,
    policies: BTreeMap<[VertexId; 2], (bool, f32)>,
}

fn boundary(source: &PolyMesh, edges: &[EdgeId]) -> Result<Boundary, ModelError> {
    let mut next = BTreeMap::new();
    let mut previous = BTreeSet::new();
    let mut owners = BTreeMap::new();
    let mut policies = BTreeMap::new();
    for id in edges {
        let edge = source
            .edges
            .get(id)
            .ok_or_else(|| invalid("missing attached chain loft boundary edge"))?;
        let pair = key(edge.vertices);
        if policies.insert(pair, (edge.seam, edge.crease)).is_some() {
            return Err(invalid(
                "attached chain loft requires distinct selected edges",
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
                "attached chain loft selected edges must be open boundaries",
            ));
        }
        let (owner, a, b) = incident[0];
        if next.insert(a, b).is_some() || !previous.insert(b) {
            return Err(invalid(
                "attached chain loft boundary branches or has mixed winding",
            ));
        }
        owners.insert(pair, owner);
    }
    let starts = next
        .keys()
        .filter(|v| !previous.contains(v))
        .copied()
        .collect::<Vec<_>>();
    if starts.len() != 1 {
        return Err(invalid(
            "attached chain loft requires one open oriented chain",
        ));
    }
    let mut cursor = starts[0];
    let mut vertices = vec![cursor];
    while let Some(v) = next.remove(&cursor) {
        vertices.push(v);
        cursor = v;
    }
    if !next.is_empty()
        || vertices.len() != edges.len() + 1
        || vertices.iter().collect::<BTreeSet<_>>().len() != vertices.len()
    {
        return Err(invalid(
            "attached chain loft requires one simple open chain",
        ));
    }
    Ok(Boundary {
        vertices,
        owners,
        policies,
    })
}

/// Authored positions in deterministic first-chain correspondence order. These are controls,
/// not references to mesh vertices or incident mesh rings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenChainLoftSection {
    pub points: Vec<[f64; 3]>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AttachedChainLoftParams {
    pub sections: Vec<OpenChainLoftSection>,
    pub segments_per_span: u32,
}

pub(crate) fn build(
    source: &PolyMesh,
    first: &[EdgeId],
    second: &[EdgeId],
    parameters: &AttachedChainLoftParams,
) -> Result<OperationPlan, ModelError> {
    let AttachedChainLoftParams {
        sections,
        segments_per_span,
    } = parameters;
    if first.len() != second.len()
        || !(1..=64).contains(&first.len())
        || sections.len() > 16
        || !(1..=32).contains(segments_per_span)
        || sections.iter().any(|s| {
            s.points.len() != first.len() + 1 || s.points.iter().flatten().any(|v| !v.is_finite())
        })
    {
        return Err(invalid(
            "attached chain loft requires equal 1..64 edge chains, 0..16 finite matched guides and 1..32 segments per span",
        ));
    }
    let segments = (sections.len() as u32 + 1) * segments_per_span;

    if source.edges.len() > 32768
        || source.faces.len() + first.len() * segments as usize > 16384
        || source.vertices.len() + (first.len() + 1) * (segments as usize - 1) > 65536
    {
        return Err(unsupported(
            "attached chain loft exceeds bounded source or generated topology budgets",
        ));
    }
    // Generated and source budgets must precede full source validation.
    boundary_extrude::source_budget(source)?;
    let a = boundary(source, first)?;
    let mut b = boundary(source, second)?;
    // The second chain opposes its owner winding, preserving both welded orientations.
    b.vertices.reverse();
    let n = a.vertices.len();
    if a.vertices.iter().any(|v| b.vertices.contains(v)) {
        return Err(invalid(
            "attached chain loft boundary chains must be disjoint",
        ));
    }
    let mut profiles = vec![
        a.vertices
            .iter()
            .map(|v| source.vertices[v].map(f64::from))
            .collect::<Vec<_>>(),
    ];
    profiles.extend(sections.iter().map(|s| s.points.clone()));
    profiles.push(
        b.vertices
            .iter()
            .map(|v| source.vertices[v].map(f64::from))
            .collect(),
    );
    let operand_max = profiles
        .iter()
        .flatten()
        .flatten()
        .map(|v| v.abs())
        .fold(0., f64::max);
    let min_edge = (0..n - 1)
        .flat_map(|i| [(&a.vertices, i), (&b.vertices, i)])
        .map(|(ring, i)| {
            let d = sub(source.vertices[&ring[i]], source.vertices[&ring[i + 1]]);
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
        let span = (sample / segments_per_span) as usize;
        let t = f64::from(sample % segments_per_span) / f64::from(*segments_per_span);
        let mut ring = vec![];
        let mut precise_ring = vec![];
        for (i, _) in profiles[span].iter().enumerate() {
            // Retain authored controls and perform only explicit linear interpolation.
            let p = if sample % segments_per_span == 0 {
                profiles[span][i]
            } else {
                std::array::from_fn(|k| {
                    profiles[span][i][k] + t * (profiles[span + 1][i][k] - profiles[span][i][k])
                })
            };
            let v = add_vertex(&mut mesh, represented(p, min_edge)?)?;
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
    // loops are large. Carry the actual smallest profile edge and rail
    // interval (including the final interval) into every original f64 target's
    // representation audit, rather than checking an already rounded target.
    let distance =
        |p: [f64; 3], q: [f64; 3]| (0..3).map(|k| (p[k] - q[k]).powi(2)).sum::<f64>().sqrt();
    let mut actual_feature = min_edge;
    for ring in &precise_rings {
        for i in 0..n - 1 {
            actual_feature = actual_feature.min(distance(ring[i], ring[i + 1]));
        }
    }
    for pair in precise_rings.windows(2) {
        for (&a, &b) in pair[0].iter().zip(&pair[1]) {
            actual_feature = actual_feature.min(distance(a, b));
        }
    }
    if actual_feature <= 0. || !actual_feature.is_finite() {
        return Err(unsupported(
            "attached chain loft collapses an actual sampled edge or rail",
        ));
    }
    if operand_max > actual_feature * 1e8 {
        return Err(unsupported(
            "attached chain loft guide operands exceed final conditioning bound",
        ));
    }
    for (&id, &p) in &precise_targets {
        mesh.vertices.insert(id, represented(p, actual_feature)?);
    }
    let mut faces = vec![];
    let mut provenance = BTreeMap::new();
    let mut circumferential = BTreeMap::new();
    for segment in 0..segments as usize {
        for i in 0..n - 1 {
            let j = i + 1;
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
                    "attached chain loft corresponding source charts require all-or-none UV1/colors",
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
            face_triangles(&mesh, &mesh.faces[&face])?;
            // Both explicit triangles must agree strictly; never switch diagonals.
            let p = [
                precise_rings[segment][j],
                precise_rings[segment][i],
                precise_rings[segment + 1][i],
                precise_rings[segment + 1][j],
            ];
            let delta = |a: [f64; 3], b: [f64; 3]| std::array::from_fn(|k| a[k] - b[k]);
            let na = cross(delta(p[1], p[0]), delta(p[2], p[0]));
            let nb = cross(delta(p[2], p[0]), delta(p[3], p[0]));
            if dot(na, nb) <= 0. {
                return Err(unsupported("attached chain loft folds or collapses a cell"));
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
            provenance.insert(face, vec![pa]);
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
            "attached chain loft has unresolved triangle altitudes",
        ));
    }
    if operand_max > actual_feature * 1e8 {
        return Err(unsupported(
            "attached chain loft operands exceed final triangle conditioning bound",
        ));
    }
    for v in a.vertices.iter().chain(&b.vertices) {
        boundary_extrude::represented(source.vertices[v].map(f64::from), actual_feature)?;
    }
    for guide in sections {
        for &p in &guide.points {
            represented(p, actual_feature)?;
        }
    }
    for (&v, &p) in &precise_targets {
        represented(p, actual_feature)?;
        debug_assert_eq!(mesh.vertices[&v], p.map(|v| v as f32));
    }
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
        BTreeMap::from([
            ("faces".into(), faces.clone()),
            ("side_faces".into(), faces),
        ]),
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
    for (name, index) in [("start", 0), ("end", n - 1)] {
        plan.vertex_roles
            .insert(name.into(), rings.iter().map(|r| r[index]).collect());
        let pairs = rings
            .windows(2)
            .map(|r| key([r[0][index], r[1][index]]))
            .collect();
        boundary_extrude::install_edge_role(&mut plan, name, &pairs);
    }
    for (i, _) in sections.iter().enumerate() {
        plan.vertex_roles.insert(
            format!("guide_{i}"),
            rings[(i + 1) * *segments_per_span as usize].clone(),
        );
    }
    Ok(plan)
}
