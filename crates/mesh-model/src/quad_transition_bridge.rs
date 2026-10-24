//! Bounded, explicit 2:1 annular quad transition, shared with collar resampling.
use super::*;

pub(crate) struct Boundary {
    pub vertices: Vec<VertexId>,
    pub owners: BTreeMap<[VertexId; 2], FaceId>,
    pub policies: BTreeMap<[VertexId; 2], (bool, f32)>,
}

pub(crate) fn boundary(
    source: &PolyMesh,
    edges: &[EdgeId],
    seed: VertexId,
) -> Result<Boundary, ModelError> {
    let mut next = BTreeMap::new();
    let mut previous = BTreeSet::new();
    let mut owners = BTreeMap::new();
    let mut policies = BTreeMap::new();
    for id in edges {
        let edge = source
            .edges
            .get(id)
            .ok_or_else(|| invalid("missing quad transition boundary edge"))?;
        let pair = key(edge.vertices);
        if policies.insert(pair, (edge.seam, edge.crease)).is_some() {
            return Err(invalid("quad transition requires distinct edges"));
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
            return Err(unsupported("quad transition requires open boundary edges"));
        }
        let (owner, a, b) = incident[0];
        if next.insert(a, b).is_some() || !previous.insert(b) {
            return Err(invalid(
                "quad transition boundary branches or has mixed winding",
            ));
        }
        owners.insert(pair, owner);
    }
    let mut vertices = vec![];
    let mut cursor = seed;
    for _ in 0..edges.len() {
        vertices.push(cursor);
        cursor = next.remove(&cursor).ok_or_else(|| {
            invalid("quad transition requires one closed oriented loop containing seed")
        })?;
    }
    if cursor != seed
        || !next.is_empty()
        || vertices.iter().collect::<BTreeSet<_>>().len() != vertices.len()
    {
        return Err(invalid("quad transition requires one simple closed loop"));
    }
    Ok(Boundary {
        vertices,
        owners,
        policies,
    })
}

pub(crate) fn anchor(
    source: &PolyMesh,
    edges: &[EdgeId],
    p: [f32; 3],
    tolerance: f32,
) -> Result<VertexId, ModelError> {
    let mut ranked = edges
        .iter()
        .map(|id| {
            source
                .edges
                .get(id)
                .ok_or_else(|| invalid("missing quad transition edge"))
        })
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .flat_map(|e| e.vertices)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|v| {
            let d = sub(source.vertices[&v], p);
            (dot(d, d), v)
        })
        .collect::<Vec<_>>();
    ranked.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    if ranked.is_empty()
        || ranked[0].0 > f64::from(tolerance).powi(2)
        || (ranked.len() > 1
            && (ranked[1].0 - ranked[0].0).abs() <= ranked[1].0.max(f64::MIN_POSITIVE) * 1e-12)
    {
        return Err(invalid(
            "quad transition anchor must uniquely identify a boundary vertex within tolerance",
        ));
    }
    Ok(ranked[0].1)
}

pub(crate) fn supported(a: usize, b: usize) -> bool {
    (4..=64).contains(&a)
        && (4..=64).contains(&b)
        && (a == b || (a.min(b).is_multiple_of(2) && a.max(b) == 2 * a.min(b)))
}

/// First boundary is traversed backwards, second forwards. Both arrays have
/// aligned seed and parameter direction. Each 8-edge sector is exactly three
/// quads; the coarse odd vertices and fine 4k+2 vertices carry the poles.
pub(crate) fn template(
    first: &[VertexId],
    second: &[VertexId],
) -> Result<Vec<[VertexId; 4]>, ModelError> {
    let a = first.len();
    let b = second.len();
    if !supported(a, b) {
        return Err(unsupported(
            "quad transition supports equal counts or an even coarse 2:1 count in 4..64",
        ));
    }
    if a == b {
        return Ok((0..a)
            .map(|i| [first[(i + 1) % a], first[i], second[i], second[(i + 1) % b]])
            .collect());
    }
    let (coarse, fine, reverse) = if a < b {
        (first, second, true)
    } else {
        (second, first, false)
    };
    let n = coarse.len();
    let m = fine.len();
    let mut faces = vec![];
    for k in (0..n).step_by(2) {
        let c0 = coarse[k];
        let c1 = coarse[k + 1];
        let c2 = coarse[(k + 2) % n];
        let f0 = fine[2 * k];
        let f1 = fine[2 * k + 1];
        let f2 = fine[2 * k + 2];
        let f3 = fine[2 * k + 3];
        let f4 = fine[(2 * k + 4) % m];
        for mut face in [[c0, c1, f1, f0], [c1, f3, f2, f1], [c1, c2, f4, f3]] {
            if reverse {
                face.reverse();
            }
            faces.push(face);
        }
    }
    Ok(faces)
}

/// An interior fine ring moves the transition poles away from a straight
/// sampled boundary. Alternating rail fractions keep its middle quad a real
/// four-corner face even when three consecutive fine endpoint samples align.
pub(crate) fn transition(
    mesh: &mut PolyMesh,
    first: &[VertexId],
    second: &[VertexId],
    precise: &mut boundary_resample::PreciseTargets,
) -> Result<(Vec<[VertexId; 4]>, Vec<VertexId>), ModelError> {
    if first.len() == second.len() {
        return Ok((template(first, second)?, vec![]));
    }
    if !supported(first.len(), second.len()) {
        return Err(unsupported("unsupported quad transition count"));
    }
    let (coarse, fine) = if first.len() < second.len() {
        (first, second)
    } else {
        (second, first)
    };
    let position = |v: VertexId| {
        precise
            .get(&v)
            .copied()
            .unwrap_or(mesh.vertices[&v].map(f64::from))
    };
    let targets = (0..fine.len())
        .map(|j| {
            let a = position(coarse[j / 2]);
            let b = position(coarse[(j / 2 + 1) % coarse.len()]);
            let c = position(fine[j]);
            let t = if j % 4 == 2 { 0.625 } else { 0.5 };
            let base = std::array::from_fn::<_, 3, _>(|k| {
                a[k] + (b[k] - a[k]) * if j % 2 == 0 { 0. } else { 0.5 }
            });
            std::array::from_fn(|k| base[k] + (c[k] - base[k]) * t)
        })
        .collect::<Vec<[f64; 3]>>();
    let mut ring = vec![];
    for p in targets {
        // The complete final-feature audit below tightens this initial bound.
        let id = add_vertex(mesh, boundary_extrude::represented(p, 1e30)?)?;
        precise.insert(id, p);
        ring.push(id);
    }
    let mut quads = if first.len() < second.len() {
        template(first, &ring)?
    } else {
        template(&ring, second)?
    };
    quads.extend(if first.len() < second.len() {
        template(&ring, second)?
    } else {
        template(first, &ring)?
    });
    Ok((quads, ring))
}

pub(crate) fn audit(
    mesh: &PolyMesh,
    precise: &boundary_resample::PreciseTargets,
    faces: &[FaceId],
) -> Result<(), ModelError> {
    boundary_resample::audit(mesh, precise, faces)?;
    for id in faces {
        let f = &mesh.faces[id];
        for i in 0..4 {
            let p = mesh.vertices[&f.vertices[i]];
            let a = sub(mesh.vertices[&f.vertices[(i + 3) % 4]], p);
            let b = sub(mesh.vertices[&f.vertices[(i + 1) % 4]], p);
            let n = cross(a, b);
            if dot(n, n) <= dot(a, a) * dot(b, b) * 1e-16 {
                return Err(unsupported(
                    "quad transition rejects collapsed or straight quad corners",
                ));
            }
        }
    }
    Ok(())
}

/// Generated charts are explicit; source charts are retained without edits.
/// Requiring coherent metadata avoids silently choosing between source fields.
pub(crate) struct Fields {
    material: u32,
    shading: FaceShading,
    uv1: bool,
    pub colors: BTreeMap<VertexId, [f32; 4]>,
    has_colors: bool,
}

pub(crate) fn fields(source: &PolyMesh, parents: &BTreeSet<FaceId>) -> Result<Fields, ModelError> {
    let first = *parents
        .first()
        .ok_or_else(|| invalid("quad transition has no source owners"))?;
    let parent = &source.faces[&first];
    let uv1 = source.game_attributes.uv1.contains_key(&first);
    let has_colors = source.game_attributes.colors.contains_key(&first);
    let mut colors = BTreeMap::new();
    for id in parents {
        let face = &source.faces[id];
        if face.material != parent.material
            || face.shading != parent.shading
            || source.game_attributes.uv1.contains_key(id) != uv1
            || source.game_attributes.colors.contains_key(id) != has_colors
        {
            return Err(unsupported(
                "quad transition requires uniform material/shading and all-or-none UV1/colors on source owners",
            ));
        }
        if let Some(values) = source.game_attributes.colors.get(id) {
            for (&v, &color) in face.vertices.iter().zip(values) {
                if colors.insert(v, color).is_some_and(|old| old != color) {
                    return Err(unsupported(
                        "quad transition requires coherent corner colors at shared source vertices",
                    ));
                }
            }
        }
    }
    Ok(Fields {
        material: parent.material,
        shading: parent.shading,
        uv1,
        colors,
        has_colors,
    })
}

pub(crate) fn interpolate_colors(
    first: &[VertexId],
    second: &[VertexId],
    ring: &[VertexId],
    fields: &mut Fields,
) -> Result<(), ModelError> {
    if !fields.has_colors || ring.is_empty() {
        return Ok(());
    }
    let (coarse, fine) = if first.len() < second.len() {
        (first, second)
    } else {
        (second, first)
    };
    for (j, &v) in ring.iter().enumerate() {
        let t = if j % 4 == 2 { 0.625 } else { 0.5 };
        let values = [
            fields.colors[&coarse[j / 2]],
            fields.colors[&coarse[(j / 2 + 1) % coarse.len()]],
            fields.colors[&fine[j]],
        ];
        let u = if j % 2 == 0 { 0. } else { 0.5 };
        let color = boundary_resample::interpolate(
            &values,
            &[(0, (1. - u) * (1. - t)), (1, u * (1. - t)), (2, t)],
        )?;
        fields.colors.insert(v, color);
    }
    Ok(())
}

pub(crate) fn append(
    mesh: &mut PolyMesh,
    quads: Vec<[VertexId; 4]>,
    fields: &Fields,
) -> Result<Vec<FaceId>, ModelError> {
    let chart = vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
    let mut faces = vec![];
    for vertices in quads {
        let id = add_face(mesh, vertices.to_vec(), chart.clone(), fields.material)?;
        let face = mesh.faces.get_mut(&id).unwrap();
        face.shading = fields.shading;
        face.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        if face_triangles(mesh, &mesh.faces[&id]).is_err() {
            mesh.faces.get_mut(&id).unwrap().quad_diagonal = Some(QuadDiagonal::OneThree);
            face_triangles(mesh, &mesh.faces[&id])?;
        }
        if fields.uv1 {
            mesh.game_attributes.uv1.insert(id, chart.clone());
        }
        if fields.has_colors {
            mesh.game_attributes
                .colors
                .insert(id, vertices.iter().map(|v| fields.colors[v]).collect());
        }
        faces.push(id);
    }
    Ok(faces)
}

pub(crate) fn generated_seams(source: &PolyMesh, mesh: &mut PolyMesh) -> Result<(), ModelError> {
    rebuild_edges(mesh)?;
    let old = source
        .edges
        .values()
        .map(|e| key(e.vertices))
        .collect::<BTreeSet<_>>();
    for edge in mesh.edges.values_mut() {
        if !old.contains(&key(edge.vertices)) {
            edge.seam = true;
            edge.crease = 0.;
        }
    }
    Ok(())
}

pub(crate) fn build(
    source: &PolyMesh,
    first: &[EdgeId],
    second: &[EdgeId],
    first_anchor: [f32; 3],
    second_anchor: [f32; 3],
    anchor_tolerance: f32,
) -> Result<OperationPlan, ModelError> {
    if !supported(first.len(), second.len()) || first.len() == second.len() {
        return Err(unsupported(
            "quad transition bridge requires exact 2:1 loops with an even coarse count 4..32",
        ));
    }
    if !anchor_tolerance.is_finite()
        || anchor_tolerance <= 0.
        || first_anchor
            .iter()
            .chain(&second_anchor)
            .any(|v| !v.is_finite())
    {
        return Err(invalid(
            "quad transition requires finite anchors and positive finite tolerance",
        ));
    }
    if source.edges.len() > 32768
        || source.faces.len() + 7 * first.len().min(second.len()) / 2 > 16384
        || source.vertices.len() + first.len().max(second.len()) > 65536
    {
        return Err(unsupported("quad transition exceeds topology budgets"));
    }
    boundary_extrude::source_budget(source)?;
    let a = boundary(
        source,
        first,
        anchor(source, first, first_anchor, anchor_tolerance)?,
    )?;
    let mut b = boundary(
        source,
        second,
        anchor(source, second, second_anchor, anchor_tolerance)?,
    )?;
    b.vertices[1..].reverse();
    if a.vertices.iter().any(|v| b.vertices.contains(v)) {
        return Err(invalid("quad transition bridge loops must be disjoint"));
    }
    let parents = a
        .owners
        .values()
        .chain(b.owners.values())
        .copied()
        .collect::<BTreeSet<_>>();
    let mut metadata = fields(source, &parents)?;
    let mut mesh = source.clone();
    let mut precise = BTreeMap::new();
    let (quads, inserted) = transition(&mut mesh, &a.vertices, &b.vertices, &mut precise)?;
    interpolate_colors(&a.vertices, &b.vertices, &inserted, &mut metadata)?;
    let faces = append(&mut mesh, quads, &metadata)?;
    audit(&mesh, &precise, &faces)?;
    generated_seams(source, &mut mesh)?;
    let provenance = faces
        .iter()
        .map(|&f| (f, parents.iter().copied().collect()))
        .collect();
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("faces".into(), faces.clone()), ("bridge".into(), faces)]),
        provenance,
    )?;
    plan.vertex_roles.insert("first".into(), a.vertices.clone());
    plan.vertex_roles
        .insert("second".into(), b.vertices.clone());
    plan.vertex_roles
        .insert("inserted".into(), inserted.clone());
    plan.vertex_roles.insert("transition".into(), inserted);
    let coarse = if a.vertices.len() < b.vertices.len() {
        &a.vertices
    } else {
        &b.vertices
    };
    plan.vertex_roles.insert(
        "coarse_poles".into(),
        coarse.iter().skip(1).step_by(2).copied().collect(),
    );
    plan.vertex_roles.insert(
        "fine_poles".into(),
        plan.vertex_roles["transition"]
            .iter()
            .skip(2)
            .step_by(4)
            .copied()
            .collect(),
    );
    boundary_extrude::install_edge_role(&mut plan, "first", &a.policies.keys().copied().collect());
    boundary_extrude::install_edge_role(&mut plan, "second", &b.policies.keys().copied().collect());
    Ok(plan)
}
