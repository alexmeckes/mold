//! Authored, boundary-attached quad disks without a four-sided count constraint.
use super::*;

/// Boundary indices begin at `boundary_anchor` and follow fill winding (opposite
/// the existing incident faces). Subsequent indices address `interior_points`.
/// Connectivity and guide placement are explicit; no quad remeshing is inferred.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IrregularQuadFillPatch {
    pub boundary_anchor: [f32; 3],
    pub anchor_tolerance: f32,
    pub projection_normal: [f32; 3],
    pub interior_points: Vec<[f32; 3]>,
    pub topology: quad_junction::QuadJunctionTopology,
    pub material: u32,
    #[serde(default)]
    pub reference: Option<character_topology::ReferenceSurface>,
}

/// Fill a single even boundary with an explicitly authored oriented quad disk.
pub fn build(
    source: &PolyMesh,
    edges: &[EdgeId],
    patch: &IrregularQuadFillPatch,
) -> Result<OperationPlan, ModelError> {
    if !(4..=64).contains(&edges.len())
        || !edges.len().is_multiple_of(2)
        || edges.iter().collect::<BTreeSet<_>>().len() != edges.len()
        || !(1..=64).contains(&patch.interior_points.len())
        || !patch.anchor_tolerance.is_finite()
        || patch.anchor_tolerance <= 0.
        || patch
            .boundary_anchor
            .iter()
            .chain(&patch.projection_normal)
            .chain(patch.interior_points.iter().flatten())
            .any(|x| !x.is_finite())
    {
        return Err(invalid(
            "irregular quad fill requires 4..64 distinct even boundary edges, 1..64 finite guides and finite anchor/normal with positive tolerance",
        ));
    }
    let authored = patch.topology.quads(edges.len())?;
    if !matches!(
        patch.topology,
        quad_junction::QuadJunctionTopology::Authored { .. }
    ) && patch.interior_points.len() != 9
    {
        return Err(invalid(
            "irregular quad fill quartet presets require nine interior guides",
        ));
    }
    if source.edges.len() > 32768
        || source
            .vertices
            .len()
            .saturating_add(patch.interior_points.len())
            > 16384
        || source.faces.len().saturating_add(authored.len()) > 4096
    {
        return Err(unsupported(
            "irregular quad fill exceeds source/output topology budgets",
        ));
    }
    let normal = patch.projection_normal.map(f64::from);
    let length = dot(normal, normal).sqrt();
    if (length - 1.).abs() > 1e-4 {
        return Err(invalid(
            "irregular quad fill requires an explicit unit projection normal",
        ));
    }
    boundary_extrude::source_budget(source)?;
    let selected = edges
        .iter()
        .map(|id| {
            source
                .edges
                .get(id)
                .map(|e| key(e.vertices))
                .ok_or_else(|| invalid("irregular quad fill requires live boundary edges"))
        })
        .collect::<Result<BTreeSet<_>, _>>()?;
    let mut incidence = BTreeMap::<[VertexId; 2], Vec<(FaceId, VertexId, VertexId)>>::new();
    for (&id, face) in &source.faces {
        for (i, j) in face.boundary_corner_pairs()? {
            let (a, b) = (face.vertices[i], face.vertices[j]);
            if selected.contains(&key([a, b])) {
                incidence.entry(key([a, b])).or_default().push((id, a, b));
            }
        }
    }
    let mut next = BTreeMap::new();
    let mut previous = BTreeMap::new();
    let mut owners = BTreeSet::new();
    for pair in &selected {
        let incident = incidence
            .get(pair)
            .ok_or_else(|| invalid("irregular quad fill boundary edge has no owner"))?;
        let [(owner, a, b)] = incident.as_slice() else {
            return Err(unsupported(
                "irregular quad fill requires exactly one owner per boundary edge",
            ));
        };
        if next.insert(*b, *a).is_some() || previous.insert(*a, *b).is_some() {
            return Err(unsupported(
                "irregular quad fill rejects branching or mixed boundary winding",
            ));
        }
        owners.insert(*owner);
    }
    if next.keys().any(|v| !previous.contains_key(v)) {
        return Err(unsupported(
            "irregular quad fill requires a closed boundary",
        ));
    }
    let matches = next
        .keys()
        .filter(|v| {
            let d = sub(source.vertices[v], patch.boundary_anchor);
            dot(d, d) <= f64::from(patch.anchor_tolerance).powi(2)
        })
        .copied()
        .collect::<Vec<_>>();
    let [start] = matches.as_slice() else {
        return Err(invalid(
            "irregular quad fill anchor must identify exactly one boundary vertex within tolerance",
        ));
    };
    let mut boundary = vec![];
    let mut cursor = *start;
    while let Some(b) = next.remove(&cursor) {
        boundary.push(cursor);
        cursor = b;
    }
    if !next.is_empty() || cursor != *start || boundary.len() != edges.len() {
        return Err(unsupported(
            "irregular quad fill requires one simple connected boundary loop",
        ));
    }
    let has_uv1 = owners
        .iter()
        .filter(|f| source.game_attributes.uv1.contains_key(f))
        .count();
    let has_colors = owners
        .iter()
        .filter(|f| source.game_attributes.colors.contains_key(f))
        .count();
    if (has_uv1 != 0 && has_uv1 != owners.len()) || (has_colors != 0 && has_colors != owners.len())
    {
        return Err(unsupported(
            "irregular quad fill requires uniform UV1/color channel presence across boundary owners",
        ));
    }
    let guides = if let Some(reference) = &patch.reference {
        character_topology::project(reference, &patch.interior_points)?
    } else {
        patch.interior_points.clone()
    };
    let mut mesh = source.clone();
    let mut all = boundary.clone();
    for p in guides {
        all.push(add_vertex(&mut mesh, p)?);
    }
    let quads = authored
        .iter()
        .map(|q| {
            let mut vertices = [VertexId(0); 4];
            for k in 0..4 {
                vertices[k] = *all.get(q[k] as usize).ok_or_else(|| {
                    invalid("irregular quad fill index exceeds boundary plus guide count")
                })?;
            }
            Ok(vertices)
        })
        .collect::<Result<Vec<_>, ModelError>>()?;
    let (_, internal) = quad_junction::disk(&quads, Some(&boundary))?;
    if quads
        .iter()
        .flatten()
        .copied()
        .collect::<BTreeSet<_>>()
        .len()
        != all.len()
    {
        return Err(invalid("irregular quad fill must use every interior guide"));
    }
    let mut poles_3 = vec![];
    let mut poles_5 = vec![];
    for &v in &all[boundary.len()..] {
        match internal.iter().filter(|e| e.contains(&v)).count() {
            3 => poles_3.push(v),
            4 => (),
            5 => poles_5.push(v),
            _ => {
                return Err(unsupported(
                    "irregular quad fill interior valence must be 3, 4 or 5",
                ));
            }
        }
    }
    // A common positive frame forbids folds and nonconvex cells, while retaining
    // spatial boundaries and supported nonplanar quads with stored diagonals.
    for q in &quads {
        for i in 0..4 {
            let a = sub(mesh.vertices[&q[i]], mesh.vertices[&q[(i + 3) % 4]]);
            let b = sub(mesh.vertices[&q[(i + 1) % 4]], mesh.vertices[&q[i]]);
            if dot(cross(a, b), normal) <= dot(a, a).sqrt() * dot(b, b).sqrt() * 1e-8 {
                return Err(unsupported(
                    "irregular quad fill requires strictly convex corners in its positive projection frame",
                ));
            }
        }
    }
    // One deterministic planar chart, translated before projection for stable
    // arithmetic. Its axes depend only on the explicitly supplied normal.
    let axis = (0..3)
        .min_by(|&a, &b| normal[a].abs().total_cmp(&normal[b].abs()))
        .unwrap();
    let mut seed = [0.; 3];
    seed[axis] = 1.;
    let u = cross(seed, normal);
    let u = u.map(|x| x / dot(u, u).sqrt());
    let v = cross(normal, u);
    let origin = mesh.vertices[&boundary[0]];
    let projected = all
        .iter()
        .map(|id| {
            let d = sub(mesh.vertices[id], origin);
            [dot(d, u), dot(d, v)]
        })
        .collect::<Vec<_>>();
    let min: [f64; 2] =
        std::array::from_fn(|k| projected.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min));
    let max: [f64; 2] = std::array::from_fn(|k| {
        projected
            .iter()
            .map(|p| p[k])
            .fold(f64::NEG_INFINITY, f64::max)
    });
    if (0..2).any(|k| max[k] <= min[k]) {
        return Err(unsupported("irregular quad fill projected chart collapses"));
    }
    let uv = all
        .iter()
        .zip(projected)
        .map(|(&id, p)| {
            (
                id,
                std::array::from_fn(|k| ((p[k] - min[k]) / (max[k] - min[k])) as f32),
            )
        })
        .collect::<BTreeMap<VertexId, [f32; 2]>>();
    let mut added = vec![];
    for q in quads {
        let id = add_face(
            &mut mesh,
            q.to_vec(),
            q.iter().map(|v| uv[v]).collect(),
            patch.material,
        )?;
        mesh.faces.get_mut(&id).unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        if face_triangles(&mesh, &mesh.faces[&id]).is_err() {
            mesh.faces.get_mut(&id).unwrap().quad_diagonal = Some(QuadDiagonal::OneThree);
        }
        for triangle in face_triangles(&mesh, &mesh.faces[&id])? {
            let p = triangle.map(|i| mesh.vertices[&q[i]]);
            if dot(cross(sub(p[1], p[0]), sub(p[2], p[0])), normal) <= 0. {
                return Err(unsupported(
                    "irregular quad fill triangle reverses projection winding",
                ));
            }
        }
        if has_uv1 != 0 {
            mesh.game_attributes
                .uv1
                .insert(id, mesh.faces[&id].corner_uvs.clone());
        }
        if has_colors != 0 {
            mesh.game_attributes.colors.insert(id, vec![[1.; 4]; 4]);
        }
        added.push(id);
    }
    boundary_resample::audit(&mesh, &BTreeMap::new(), &added)?;
    rebuild_edges(&mut mesh)?;
    for (id, edge) in &source.edges {
        if mesh.edges.get(id) != Some(edge) {
            return Err(unsupported(
                "irregular quad fill failed to preserve source edge identity and policies",
            ));
        }
    }
    let parents = owners.into_iter().collect::<Vec<_>>();
    let provenance = added.iter().map(|&id| (id, parents.clone())).collect();
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("fill".into(), added.clone()), ("patch".into(), added)]),
        provenance,
    )?;
    plan.vertex_roles
        .insert("boundary".into(), boundary.clone());
    plan.vertex_roles
        .insert("interior".into(), all[boundary.len()..].to_vec());
    plan.vertex_roles.insert("poles_3".into(), poles_3);
    plan.vertex_roles.insert("poles_5".into(), poles_5);
    boundary_extrude::install_edge_role(&mut plan, "boundary", &selected);
    boundary_extrude::install_edge_role(&mut plan, "interior", &internal);
    Ok(plan)
}
