//! Authored all-quad replacement disks with fixed source boundaries and explicit poles.
use super::*;

/// Indices below the oriented source boundary count address its retained vertices;
/// subsequent indices address `interior_points` in authored order. This is a
/// bounded patch constructor, not an automatic quad remesher.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QuadJunctionPatch {
    pub boundary_anchor: [f32; 3],
    pub anchor_tolerance: f32,
    pub interior_points: Vec<[f32; 3]>,
    pub topology: QuadJunctionTopology,
    #[serde(default)]
    pub reference: Option<character_topology::ReferenceSurface>,
}

/// Two fixed 4-by-4 disk layouts, or explicitly authored bounded connectivity.
/// Presets require sixteen boundary samples and nine interior guides in row-major
/// order, viewed in the boundary's positive orientation. A regular grid's center
/// edge is redirected to create two valence-three and two valence-five poles.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum QuadJunctionTopology {
    HorizontalPoleQuartet {},
    VerticalPoleQuartet {},
    Authored { quads: Vec<[u32; 4]> },
}
impl QuadJunctionTopology {
    /// Boundary indices run along the bottom, right, top and left sides, four
    /// samples each; corners are 0, 4, 8, 12. Interior indices 16..25 run left to
    /// right, bottom to top. Guides must form valid convex quads for this layout.
    pub fn quads(&self, boundary_count: usize) -> Result<Vec<[u32; 4]>, ModelError> {
        if let Self::Authored { quads } = self {
            if quads.is_empty() || quads.len() > 64 {
                return Err(invalid(
                    "quad junction authored topology requires 1..64 quads",
                ));
            }
            return Ok(quads.clone());
        }
        if boundary_count != 16 {
            return Err(invalid(
                "quad junction quartet presets require sixteen boundary vertices and nine interior guides",
            ));
        }
        let index = |x: usize, y: usize| -> u32 {
            if y == 0 {
                x as u32
            } else if x == 4 {
                (4 + y) as u32
            } else if y == 4 {
                (12 - x) as u32
            } else if x == 0 {
                (16 - y) as u32
            } else {
                (16 + (y - 1) * 3 + x - 1) as u32
            }
        };
        let mut quads = vec![];
        for y in 0..4 {
            for x in 0..4 {
                quads.push([
                    index(x, y),
                    index(x + 1, y),
                    index(x + 1, y + 1),
                    index(x, y + 1),
                ]);
            }
        }
        // Oriented hexagon of the two central quads. The new diagonal joins
        // opposite vertices one step away from the original central edge.
        let ring = [19, 16, 17, 20, 23, 22];
        quads[5] = [ring[1], ring[2], ring[3], ring[4]];
        quads[9] = [ring[4], ring[5], ring[0], ring[1]];
        if matches!(self, Self::VerticalPoleQuartet { .. }) {
            let rotated = (0..5)
                .flat_map(|y| (0..5).map(move |x| ((x, y), index(x, y))))
                .collect::<BTreeMap<_, _>>();
            let lookup = rotated
                .iter()
                .map(|(&(x, y), &i)| (i, index(4 - y, x)))
                .collect::<BTreeMap<_, _>>();
            for q in &mut quads {
                *q = q.map(|i| lookup[&i]);
            }
        }
        Ok(quads)
    }
}

type Pair = [VertexId; 2];

/// Check one consistently oriented manifold disk, including vertex links.
pub(crate) fn disk<F: AsRef<[VertexId]>>(
    quads: &[F],
    expected: Option<&[VertexId]>,
) -> Result<(Vec<VertexId>, BTreeSet<Pair>), ModelError> {
    let mut edges: BTreeMap<Pair, Vec<(usize, VertexId, VertexId)>> = BTreeMap::new();
    let mut vertices = BTreeSet::new();
    for (i, q) in quads.iter().enumerate() {
        let q = q.as_ref();
        if q.len() < 3 || q.iter().copied().collect::<BTreeSet<_>>().len() != q.len() {
            return Err(invalid(
                "patch disk faces require at least three indices and no repeated indices",
            ));
        }
        vertices.extend(q.iter().copied());
        for j in 0..q.len() {
            let (a, b) = (q[j], q[(j + 1) % q.len()]);
            edges.entry(key([a, b])).or_default().push((i, a, b));
        }
    }
    let mut next = BTreeMap::new();
    let mut internal = BTreeSet::new();
    let mut adjacency = vec![BTreeSet::new(); quads.len()];
    for (&pair, owners) in &edges {
        match *owners.as_slice() {
            [(_, a, b)] => {
                if next.insert(a, b).is_some() {
                    return Err(unsupported("quad junction boundary branches"));
                }
            }
            [(i, a, b), (j, c, d)] if a == d && b == c => {
                internal.insert(pair);
                adjacency[i].insert(j);
                adjacency[j].insert(i);
            }
            _ => {
                return Err(unsupported(
                    "quad junction requires oriented manifold edges",
                ));
            }
        }
    }
    let start = expected
        .and_then(|v| v.first())
        .copied()
        .or_else(|| next.keys().next().copied())
        .ok_or_else(|| unsupported("quad junction requires a disk boundary"))?;
    let mut boundary = vec![start];
    let mut cursor = start;
    let count = next.len();
    for _ in 0..count {
        cursor = next
            .remove(&cursor)
            .ok_or_else(|| unsupported("quad junction boundary is not one simple loop"))?;
        if cursor == start {
            break;
        }
        boundary.push(cursor);
    }
    if cursor != start
        || !next.is_empty()
        || boundary.len() != count
        || expected.is_some_and(|v| v != boundary)
        || vertices.len() as isize - edges.len() as isize + quads.len() as isize != 1
    {
        return Err(unsupported(
            "quad junction must retain exactly one oriented disk boundary",
        ));
    }
    let mut visited = BTreeSet::new();
    let mut queue = vec![0];
    while let Some(i) = queue.pop() {
        if visited.insert(i) {
            queue.extend(&adjacency[i]);
        }
    }
    if visited.len() != quads.len() {
        return Err(unsupported("quad junction faces must be edge connected"));
    }
    // Each vertex's incident faces must form one connected fan. Combined with
    // manifold edges and the disk Euler characteristic this excludes pinches.
    for v in vertices {
        let incident = quads
            .iter()
            .enumerate()
            .filter_map(|(i, q)| q.as_ref().contains(&v).then_some(i))
            .collect::<BTreeSet<_>>();
        let mut seen = BTreeSet::new();
        let mut queue = vec![*incident.first().unwrap()];
        while let Some(i) = queue.pop() {
            if seen.insert(i) {
                for (&pair, owners) in &edges {
                    if pair.contains(&v) && owners.iter().any(|&(j, _, _)| j == i) {
                        queue.extend(owners.iter().map(|&(j, _, _)| j));
                    }
                }
            }
        }
        if seen != incident {
            return Err(unsupported(
                "quad junction rejects disconnected vertex fans",
            ));
        }
    }
    Ok((boundary, internal))
}

/// Replace a selected connected quad disk. Source interior entities retire;
/// source boundary positions, identities, edge policies and corner samples stay.
pub fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    patch: &QuadJunctionPatch,
) -> Result<OperationPlan, ModelError> {
    build_disk(source, faces, patch, false)
}

/// Shared replacement engine. The original operation keeps its quad-only source
/// and nonempty-guide contract; mixed patches use the same topology/field audits.
pub(crate) fn build_disk(
    source: &PolyMesh,
    faces: &[FaceId],
    patch: &QuadJunctionPatch,
    mixed: bool,
) -> Result<OperationPlan, ModelError> {
    if faces.is_empty()
        || faces.len() > 64
        || (!mixed && patch.interior_points.is_empty())
        || patch.interior_points.len() > 64
        || !patch.anchor_tolerance.is_finite()
        || patch.anchor_tolerance <= 0.
        || patch
            .boundary_anchor
            .iter()
            .chain(patch.interior_points.iter().flatten())
            .any(|x| !x.is_finite())
    {
        return Err(invalid(if mixed {
            "quad patch replacement requires 1..64 source/output faces, at most 64 interior guides, finite anchor/guides and positive tolerance"
        } else {
            "quad junction requires 1..64 source/output quads and interior guides, finite anchor/guides and positive tolerance"
        }));
    }
    let authored = patch.topology.quads(16)?;
    if authored.is_empty() || authored.len() > 64 {
        return Err(invalid("quad junction requires 1..64 output quads"));
    }
    if source.edges.len() > 32768
        || source.vertices.len() + patch.interior_points.len() > 16384
        || source.faces.len() + authored.len() > 4096
    {
        return Err(unsupported(
            "quad junction exceeds source/output topology budgets",
        ));
    }
    boundary_extrude::source_budget(source)?;
    let selected = select_faces(source, faces)?;
    if selected.len() != faces.len() {
        return Err(invalid("quad junction source faces must be distinct"));
    }
    let mut original = vec![];
    for id in &selected {
        let f = &source.faces[id];
        if (!mixed && f.vertices.len() != 4) || !f.hole_starts.is_empty() {
            return Err(unsupported(if mixed {
                "quad patch replacement source faces must not contain holes"
            } else {
                "quad junction source must contain only quads without holes"
            }));
        }
        original.push(f.vertices.clone());
    }
    let (mut boundary, old_internal) = disk(&original, None)?;
    if !(4..=64).contains(&boundary.len()) {
        return Err(unsupported(
            "quad junction boundary requires 4..64 vertices",
        ));
    }
    let mut ranked = boundary
        .iter()
        .map(|&v| {
            let d = sub(source.vertices[&v], patch.boundary_anchor);
            (dot(d, d), v)
        })
        .collect::<Vec<_>>();
    ranked.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    if ranked[0].0 > f64::from(patch.anchor_tolerance).powi(2)
        || (ranked[1].0 - ranked[0].0).abs() <= ranked[1].0.max(f64::MIN_POSITIVE) * 1e-12
    {
        return Err(invalid(
            "quad junction anchor must uniquely identify one boundary vertex within tolerance",
        ));
    }
    let start = boundary.iter().position(|v| *v == ranked[0].1).unwrap();
    boundary.rotate_left(start);
    let boundary_set = boundary.iter().copied().collect::<BTreeSet<_>>();
    let old_vertices = original.iter().flatten().copied().collect::<BTreeSet<_>>();
    let retiring = old_vertices
        .difference(&boundary_set)
        .copied()
        .collect::<BTreeSet<_>>();
    if source
        .faces
        .iter()
        .any(|(id, f)| !selected.contains(id) && f.vertices.iter().any(|v| retiring.contains(v)))
    {
        return Err(unsupported(
            "quad junction source interior vertices are attached outside the selected disk",
        ));
    }
    if source
        .edges
        .values()
        .any(|e| old_internal.contains(&key(e.vertices)) && (e.seam || e.crease != 0.))
    {
        return Err(unsupported(
            "quad junction cannot retire interior seams or creases",
        ));
    }
    let first = *selected.first().unwrap();
    let parent = &source.faces[&first];
    let has_uv1 = source.game_attributes.uv1.contains_key(&first);
    let has_colors = source.game_attributes.colors.contains_key(&first);
    let mut uv = BTreeMap::new();
    let mut uv1 = BTreeMap::new();
    let mut colors = BTreeMap::new();
    for id in &selected {
        let f = &source.faces[id];
        if f.material != parent.material
            || f.shading != parent.shading
            || has_uv1 != source.game_attributes.uv1.contains_key(id)
            || has_colors != source.game_attributes.colors.contains_key(id)
        {
            return Err(unsupported(
                "quad junction requires uniform material/shading and all-or-none UV1/colors",
            ));
        }
        for (i, &v) in f.vertices.iter().enumerate() {
            if uv
                .insert(v, f.corner_uvs[i])
                .is_some_and(|old| old != f.corner_uvs[i])
                || (has_uv1
                    && uv1
                        .insert(v, source.game_attributes.uv1[id][i])
                        .is_some_and(|old| old != source.game_attributes.uv1[id][i]))
                || (has_colors
                    && colors
                        .insert(v, source.game_attributes.colors[id][i])
                        .is_some_and(|old| old != source.game_attributes.colors[id][i]))
            {
                return Err(unsupported(
                    "quad junction cannot cross source corner-field discontinuities",
                ));
            }
        }
    }
    let guides = if let Some(reference) = &patch.reference {
        if patch.interior_points.is_empty() {
            let _ = character_topology::filtered_reference(reference)?;
            if !reference.max_distance.is_finite()
                || reference.max_distance <= 0.
                || reference.max_distance > 1e6
            {
                return Err(invalid("patch reference max_distance must be in (0,1e6]"));
            }
            vec![]
        } else {
            character_topology::project(reference, &patch.interior_points)?
        }
    } else {
        patch.interior_points.clone()
    };
    let mut mesh = source.clone();
    for id in &selected {
        mesh.faces.remove(id);
        mesh.game_attributes.uv1.remove(id);
        mesh.game_attributes.colors.remove(id);
    }
    for v in &retiring {
        mesh.vertices.remove(v);
    }
    let mut all = boundary.clone();
    for &p in &guides {
        all.push(add_vertex(&mut mesh, p)?);
    }
    let authored = patch.topology.quads(boundary.len())?;
    if !matches!(patch.topology, QuadJunctionTopology::Authored { .. }) && guides.len() != 9 {
        return Err(invalid(
            "quad junction quartet presets require nine interior guides",
        ));
    }
    let quads = authored
        .iter()
        .map(|q| {
            let mut vertices = [VertexId(0); 4];
            for k in 0..4 {
                vertices[k] = *all.get(q[k] as usize).ok_or_else(|| {
                    invalid("quad junction index exceeds boundary plus interior guide count")
                })?;
            }
            Ok(vertices)
        })
        .collect::<Result<Vec<_>, ModelError>>()?;
    let (_, internal) = disk(&quads, Some(&boundary))?;
    let used = quads.iter().flatten().copied().collect::<BTreeSet<_>>();
    if used.len() != all.len() {
        return Err(invalid("quad junction must use every interior guide"));
    }
    let mut poles_3 = vec![];
    let mut poles_5 = vec![];
    for &v in &all[boundary.len()..] {
        let valence = internal.iter().filter(|e| e.contains(&v)).count();
        match valence {
            3 => poles_3.push(v),
            4 => (),
            5 => poles_5.push(v),
            _ => {
                return Err(unsupported(
                    "quad junction interior valence must be 3, 4 or 5",
                ));
            }
        }
    }
    // Sample coherent source fields at each guide's nearest source triangle.
    // Projection onto an optional external reference changes positions only.
    let target = character_topology::filtered_reference(&character_topology::ReferenceSurface {
        mesh: source.clone(),
        faces: faces.to_vec(),
        max_distance: 1e6,
    })?;
    let samples = if guides.is_empty() {
        conform::ProjectionReport { samples: vec![] }
    } else {
        conform::inspect_projection(
            &target,
            &guides,
            &conform::Projection::Nearest,
            1e6,
            conform::NormalPolicy::HitTriangle,
            conform::AmbiguityPolicy::Canonical,
        )?
    };
    let triangles = triangulate(&target)?;
    for (i, sample) in samples.samples.iter().enumerate() {
        let sample = sample.as_ref().ok_or_else(|| {
            unsupported("quad junction guide lies more than 1e6 from its source patch")
        })?;
        let vertices =
            triangles.mesh.triangles[sample.triangle].map(|j| triangles.vertex_ids[j as usize]);
        let weights = sample
            .barycentric
            .into_iter()
            .enumerate()
            .collect::<Vec<_>>();
        let v = all[boundary.len() + i];
        uv.insert(
            v,
            boundary_resample::interpolate(&vertices.map(|u| uv[&u]), &weights)?,
        );
        if has_uv1 {
            uv1.insert(
                v,
                boundary_resample::interpolate(&vertices.map(|u| uv1[&u]), &weights)?,
            );
        }
        if has_colors {
            colors.insert(
                v,
                boundary_resample::interpolate(&vertices.map(|u| colors[&u]), &weights)?,
            );
        }
    }
    let mut normal = [0.; 3];
    for id in &selected {
        for tri in face_triangles(source, &source.faces[id])? {
            let p = tri.map(|j| source.vertices[&source.faces[id].vertices[j]]);
            let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            for k in 0..3 {
                normal[k] += n[k];
            }
        }
    }
    let normal_length = dot(normal, normal).sqrt();
    if normal_length <= 0. {
        return Err(unsupported(
            "quad junction source has no consistent area frame",
        ));
    }
    let mut added = vec![];
    for q in quads {
        let id = add_face(
            &mut mesh,
            q.to_vec(),
            q.iter().map(|v| uv[v]).collect(),
            parent.material,
        )?;
        mesh.faces.get_mut(&id).unwrap().shading = parent.shading;
        mesh.faces.get_mut(&id).unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        if face_triangles(&mesh, &mesh.faces[&id]).is_err() {
            mesh.faces.get_mut(&id).unwrap().quad_diagonal = Some(QuadDiagonal::OneThree);
        }
        if has_uv1 {
            mesh.game_attributes
                .uv1
                .insert(id, q.iter().map(|v| uv1[v]).collect());
        }
        if has_colors {
            mesh.game_attributes
                .colors
                .insert(id, q.iter().map(|v| colors[v]).collect());
        }
        added.push(id);
    }
    // One positive area frame for both disks bounds curvature and forbids
    // projected folds, triangle reversals and straight/concave quad corners.
    for (m, ids, convex) in [(source, faces, !mixed), (&mesh, added.as_slice(), true)] {
        for id in ids {
            let f = &m.faces[id];
            for i in 0..if convex { 4 } else { 0 } {
                let a = sub(
                    m.vertices[&f.vertices[i]],
                    m.vertices[&f.vertices[(i + 3) % 4]],
                );
                let b = sub(
                    m.vertices[&f.vertices[(i + 1) % 4]],
                    m.vertices[&f.vertices[i]],
                );
                if dot(cross(a, b), normal)
                    <= normal_length * dot(a, a).sqrt() * dot(b, b).sqrt() * 1e-8
                {
                    return Err(unsupported(
                        "quad junction requires strictly convex corners in one positive area frame",
                    ));
                }
            }
            for tri in face_triangles(m, f)? {
                let p = tri.map(|j| m.vertices[&f.vertices[j]]);
                if dot(cross(sub(p[1], p[0]), sub(p[2], p[0])), normal) <= 0. {
                    return Err(unsupported("quad junction reverses patch triangle winding"));
                }
            }
        }
    }
    boundary_resample::audit(&mesh, &BTreeMap::new(), &added)?;
    rebuild_edges(&mut mesh)?;
    // Keep boundaries exactly, including their persistent edge IDs and masks.
    let boundary_pairs = (0..boundary.len())
        .map(|i| key([boundary[i], boundary[(i + 1) % boundary.len()]]))
        .collect::<BTreeSet<_>>();
    for (id, e) in &source.edges {
        if boundary_pairs.contains(&key(e.vertices)) && mesh.edges.get(id) != Some(e) {
            return Err(unsupported(
                "quad junction failed to retain source boundary edge identity",
            ));
        }
    }
    let parents = selected.iter().copied().collect::<Vec<_>>();
    let provenance = added.iter().map(|&id| (id, parents.clone())).collect();
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("faces".into(), added.clone()), ("patch".into(), added)]),
        provenance,
    )?;
    plan.vertex_roles
        .insert("boundary".into(), boundary.clone());
    plan.vertex_roles
        .insert("interior".into(), all[boundary.len()..].to_vec());
    plan.vertex_roles.insert("poles_3".into(), poles_3);
    plan.vertex_roles.insert("poles_5".into(), poles_5);
    boundary_extrude::install_edge_role(&mut plan, "boundary", &boundary_pairs);
    boundary_extrude::install_edge_role(&mut plan, "interior", &internal);
    Ok(plan)
}
