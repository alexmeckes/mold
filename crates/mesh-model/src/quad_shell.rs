//! Quad-preserving weighted shells. Triangle construction is an internal audit;
//! published skins and boundary walls retain logical four-corner faces.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QuadShellParams {
    pub thickness: f32,
    pub placement: variable_shell::ShellPlacement,
    #[serde(default)]
    pub weights: Vec<variable_shell::VertexThicknessWeight>,
}

pub(crate) fn plan(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &QuadShellParams,
) -> Result<OperationPlan, ModelError> {
    plan_with_construction(source, faces, || {
        variable_shell::plan(
            source,
            faces,
            &variable_shell::VariableShellParams {
                thickness: params.thickness,
                placement: params.placement,
                weights: params.weights.clone(),
            },
        )
    })
}

pub(crate) fn plan_directional(
    source: &PolyMesh,
    faces: &[FaceId],
    thickness: f64,
    placement: variable_shell::ShellPlacement,
    direction: [f64; 3],
) -> Result<OperationPlan, ModelError> {
    plan_with_construction(source, faces, || {
        variable_shell::plan_directional(source, faces, thickness, placement, direction)
    })
}

fn plan_with_construction(
    source: &PolyMesh,
    faces: &[FaceId],
    construct: impl FnOnce() -> Result<OperationPlan, ModelError>,
) -> Result<OperationPlan, ModelError> {
    if faces.is_empty() || faces.len() > 1024 {
        return Err(invalid("quad shell requires 1..1024 faces"));
    }
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    if selected.len() != faces.len() {
        return Err(invalid("quad shell requires distinct faces"));
    }
    let mut edge_faces = BTreeMap::<[VertexId; 2], Vec<FaceId>>::new();
    for &id in faces {
        let face = source
            .faces
            .get(&id)
            .ok_or_else(|| invalid("missing quad shell face"))?;
        if face.vertices.len() != 4 || !face.hole_starts.is_empty() {
            return Err(unsupported(
                "quad shell requires four-corner faces without holes",
            ));
        }
        for (i, j) in face.boundary_corner_pairs()? {
            edge_faces
                .entry(key([face.vertices[i], face.vertices[j]]))
                .or_default()
                .push(id);
        }
    }
    let mut seen = BTreeSet::new();
    let mut stack = vec![faces[0]];
    while let Some(id) = stack.pop() {
        if !seen.insert(id) {
            continue;
        }
        let f = &source.faces[&id];
        for (i, j) in f.boundary_corner_pairs()? {
            stack.extend(
                edge_faces[&key([f.vertices[i], f.vertices[j]])]
                    .iter()
                    .copied(),
            );
        }
    }
    if seen != selected {
        return Err(unsupported("quad shell requires one connected sheet"));
    }
    // Reuse the fully audited thickness construction, including normal conditioning,
    // represented triangle altitudes, closed incidence, attributes and contacts.
    let audited = construct()?;
    let mut mesh = audited.topology.clone();
    let mut replacements = BTreeMap::new();
    let mut provenance = BTreeMap::new();
    for (index, _) in selected.iter().enumerate() {
        for role in ["front", "back", "rim"] {
            let ids = &audited.output_roles[&format!("source.{index}.{role}")];
            if !ids.len().is_multiple_of(2) {
                return Err(invalid(
                    "quad shell internal paired-triangle construction failed",
                ));
            }
            for pair in ids.as_chunks::<2>().0 {
                let id = merge_pair(&mut mesh, pair[0], pair[1])?;
                replacements.insert(pair[0], id);
                replacements.insert(pair[1], id);
                provenance.insert(id, audited.provenance[&pair[0]].clone());
            }
        }
    }
    let roles = audited
        .output_roles
        .iter()
        .map(|(name, ids)| {
            let mut unique = BTreeSet::new();
            let ids = ids
                .iter()
                .map(|id| replacements[id])
                .filter(|id| unique.insert(*id))
                .collect();
            (name.clone(), ids)
        })
        .collect();
    rebuild_edges(&mut mesh)?;
    let mut result = detail_plan::finish(source, mesh, roles, provenance)?;
    result.vertex_roles.extend(audited.vertex_roles);
    Ok(result)
}

fn merge_pair(mesh: &mut PolyMesh, a: FaceId, b: FaceId) -> Result<FaceId, ModelError> {
    let parents = [mesh.faces[&a].clone(), mesh.faces[&b].clone()];
    let common = parents[0]
        .vertices
        .iter()
        .copied()
        .filter(|v| parents[1].vertices.contains(v))
        .collect::<BTreeSet<_>>();
    if common.len() != 2 {
        return Err(invalid(
            "quad shell paired triangles lack a shared diagonal",
        ));
    }
    let mut next = BTreeMap::new();
    let mut corners = BTreeMap::new();
    for (side, f) in parents.iter().enumerate() {
        for i in 0..3 {
            let j = (i + 1) % 3;
            corners.entry(f.vertices[i]).or_insert((side, i));
            if !(common.contains(&f.vertices[i]) && common.contains(&f.vertices[j])) {
                next.insert(f.vertices[i], f.vertices[j]);
            }
        }
    }
    let mut cursor = parents[0].vertices[0];
    let mut vertices = Vec::new();
    for _ in 0..4 {
        vertices.push(cursor);
        cursor = *next
            .get(&cursor)
            .ok_or_else(|| invalid("quad shell paired boundary is incomplete"))?;
    }
    if cursor != vertices[0] || vertices.iter().copied().collect::<BTreeSet<_>>().len() != 4 {
        return Err(invalid("quad shell paired boundary does not form a quad"));
    }
    let uvs = vertices
        .iter()
        .map(|v| {
            let (side, i) = corners[v];
            parents[side].corner_uvs[i]
        })
        .collect();
    let id = add_face(mesh, vertices.clone(), uvs, parents[0].material)?;
    let diagonal = if common.contains(&vertices[0]) && common.contains(&vertices[2]) {
        QuadDiagonal::ZeroTwo
    } else {
        QuadDiagonal::OneThree
    };
    let f = mesh.faces.get_mut(&id).unwrap();
    f.quad_diagonal = Some(diagonal);
    f.shading = parents[0].shading;
    // A quad may be invalid even though its two triangles individually survived.
    // Preserve their exact construction diagonal and reject; never choose another.
    face_triangles(mesh, &mesh.faces[&id])?;
    for channel in 0..2 {
        if channel == 0 {
            if mesh.game_attributes.uv1.contains_key(&a) {
                let values = vertices
                    .iter()
                    .map(|v| {
                        let (side, i) = corners[v];
                        mesh.game_attributes.uv1[&[a, b][side]][i]
                    })
                    .collect();
                mesh.game_attributes.uv1.insert(id, values);
            }
        } else if mesh.game_attributes.colors.contains_key(&a) {
            let values = vertices
                .iter()
                .map(|v| {
                    let (side, i) = corners[v];
                    mesh.game_attributes.colors[&[a, b][side]][i]
                })
                .collect();
            mesh.game_attributes.colors.insert(id, values);
        }
    }
    for old in [a, b] {
        mesh.faces.remove(&old);
        mesh.game_attributes.uv1.remove(&old);
        mesh.game_attributes.colors.remove(&old);
    }
    Ok(id)
}
