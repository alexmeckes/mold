//! Bounded quad-strip tools. Connectivity and UV interpolation are planned on
//! the host; all inserted/slid positions remain affine GPU recipes.
use super::*;
const MAX_STRIP: usize = 128;
pub(crate) struct QuadEditOutput {
    pub roles: BTreeMap<String, Vec<FaceId>>,
    pub edge_attributes: BTreeMap<[VertexId; 2], (bool, f32)>,
    pub edge_roles: BTreeMap<String, Vec<[VertexId; 2]>>,
}
fn output(faces: Vec<FaceId>) -> QuadEditOutput {
    QuadEditOutput {
        roles: BTreeMap::from([
            ("faces".into(), faces.clone()),
            ("modified_faces".into(), faces),
        ]),
        edge_attributes: BTreeMap::new(),
        edge_roles: BTreeMap::new(),
    }
}
fn incidence(m: &PolyMesh) -> Result<BTreeMap<[VertexId; 2], Vec<FaceId>>, ModelError> {
    let mut map = BTreeMap::<_, Vec<_>>::new();
    for (&id, f) in &m.faces {
        for (i, j) in f.boundary_corner_pairs()? {
            map.entry(key([f.vertices[i], f.vertices[j]]))
                .or_default()
                .push(id);
        }
    }
    Ok(map)
}
fn simple_quad(f: &PolyFace) -> bool {
    f.vertices.len() == 4 && f.hole_starts.is_empty()
}
fn planar(m: &PolyMesh, f: &PolyFace) -> Result<(), ModelError> {
    if !f.hole_starts.is_empty() {
        return Err(unsupported("quad edit does not support face holes"));
    }
    let base = m.vertices[&f.vertices[0]];
    let n = f.vertices[1..]
        .windows(2)
        .map(|p| cross(sub(m.vertices[&p[0]], base), sub(m.vertices[&p[1]], base)))
        .fold([0.; 3], |a, b| std::array::from_fn(|i| a[i] + b[i]));
    let length = dot(n, n).sqrt();
    let extent = f
        .vertices
        .iter()
        .map(|v| {
            let d = sub(m.vertices[v], base);
            dot(d, d).sqrt()
        })
        .fold(0., f64::max);
    if length == 0.
        || f.vertices
            .iter()
            .any(|v| dot(sub(m.vertices[v], base), n).abs() > extent * length * 1e-6)
    {
        return Err(unsupported(
            "quad edit requires planar faces within relative 1e-6",
        ));
    }
    Ok(())
}
fn convex_quad(m: &PolyMesh, f: &PolyFace) -> Result<(), ModelError> {
    planar(m, f)?;
    let p = f.vertices.iter().map(|v| m.vertices[v]).collect::<Vec<_>>();
    let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
    let drop = (0..3)
        .max_by(|&a, &b| n[a].abs().total_cmp(&n[b].abs()))
        .unwrap();
    let axes = (0..3).filter(|i| *i != drop).collect::<Vec<_>>();
    let projected = p
        .iter()
        .map(|v| [v[axes[0]], v[axes[1]]])
        .collect::<Vec<_>>();
    let mut direction = 0;
    for i in 0..4 {
        let sign =
            mesh_core::orient2d(projected[i], projected[(i + 1) % 4], projected[(i + 2) % 4])
                .map_err(|e| invalid(e.to_string()))?;
        if sign == 0 || (direction != 0 && direction != sign) {
            return Err(unsupported(
                "quad cut/slide requires strictly convex planar quads",
            ));
        }
        direction = sign;
    }
    Ok(())
}
pub(crate) fn eligible_quad(m: &PolyMesh, f: &PolyFace, curved: bool) -> Result<(), ModelError> {
    if !simple_quad(f) {
        return Err(unsupported("quad edit requires simple four-corner faces"));
    }
    if curved {
        // Undeclared faces still obey their planar contract. Declared faces use
        // exact represented-f32 fold and projected-boundary validation.
        if f.quad_diagonal.is_some() {
            face_triangles(m, f)?;
            Ok(())
        } else {
            convex_quad(m, f)
        }
    } else {
        convex_quad(m, f)
    }
}
fn position_on(f: &PolyFace, e: [VertexId; 2]) -> Option<usize> {
    (0..f.vertices.len())
        .find(|&i| key([f.vertices[i], f.vertices[(i + 1) % f.vertices.len()]]) == e)
}
/// Opposite-edge traversal through quads. A nonquad incident face is an
/// explicit unsupported terminator, preventing a partial cut/T junction.
pub(crate) fn ring_edges(m: &PolyMesh, seed: EdgeId) -> Result<Vec<EdgeId>, ModelError> {
    let edge = m
        .edges
        .get(&seed)
        .ok_or_else(|| invalid("missing edge ring seed"))?;
    let inc = incidence(m)?;
    let lookup = m
        .edges
        .iter()
        .map(|(&id, e)| (key(e.vertices), id))
        .collect::<BTreeMap<_, _>>();
    let mut seen = BTreeSet::from([key(edge.vertices)]);
    let mut queue = vec![key(edge.vertices)];
    while let Some(e) = queue.pop() {
        for face in &inc[&e] {
            let f = &m.faces[face];
            if !simple_quad(f) {
                return Err(unsupported("edge ring encounters a nonquad or holed face"));
            }
            let i = position_on(f, e).unwrap();
            let opposite = key([f.vertices[(i + 2) % 4], f.vertices[(i + 3) % 4]]);
            if seen.insert(opposite) {
                if seen.len() > MAX_STRIP + 1 {
                    return Err(unsupported("edge ring exceeds 129 edges"));
                }
                queue.push(opposite);
            }
        }
    }
    Ok(seen.into_iter().map(|e| lookup[&e]).collect())
}
/// Edge loops continue only at regular interior valence-four quad vertices.
/// Boundary vertices and poles terminate the selection; no arbitrary branch.
pub(crate) fn loop_edges(m: &PolyMesh, seed: EdgeId) -> Result<Vec<EdgeId>, ModelError> {
    let edge = m
        .edges
        .get(&seed)
        .ok_or_else(|| invalid("missing edge loop seed"))?;
    let inc = incidence(m)?;
    let mut selected = BTreeSet::from([seed]);
    let mut queue = vec![(seed, edge.vertices[0]), (seed, edge.vertices[1])];
    while let Some((current, v)) = queue.pop() {
        let incident = m
            .edges
            .iter()
            .filter(|(_, e)| e.vertices.contains(&v))
            .map(|(&id, e)| (id, key(e.vertices)))
            .collect::<Vec<_>>();
        if incident.len() != 4 || incident.iter().any(|(_, e)| inc[e].len() != 2) {
            continue;
        }
        let faces = incident
            .iter()
            .flat_map(|(_, e)| inc[e].iter().copied())
            .collect::<BTreeSet<_>>();
        if faces.iter().any(|id| !simple_quad(&m.faces[id])) {
            continue;
        }
        let current_faces = &inc[&key(m.edges[&current].vertices)];
        let candidates = incident
            .iter()
            .filter(|(id, e)| *id != current && !inc[e].iter().any(|f| current_faces.contains(f)))
            .collect::<Vec<_>>();
        if candidates.len() != 1 {
            return Err(unsupported("ambiguous quad edge loop at pole"));
        }
        let (next, e) = *candidates[0];
        if selected.insert(next) {
            if selected.len() > MAX_STRIP {
                return Err(unsupported("edge loop exceeds 128 edges"));
            }
            let other = if e[0] == v { e[1] } else { e[0] };
            queue.push((next, other));
        }
    }
    Ok(selected.into_iter().collect())
}
fn interpolation(
    source: &PolyMesh,
    a: VertexId,
    b: VertexId,
    t: f32,
) -> Result<[f32; 3], ModelError> {
    let p = source.vertices[&a];
    let q = source.vertices[&b];
    let delta = sub(q, p);
    let extent = dot(delta, delta).sqrt();
    let actual = std::array::from_fn::<_, 3, _>(|i| p[i] * (1. - t) + q[i] * t);
    if extent == 0.
        || actual.iter().enumerate().any(|(i, x)| {
            !x.is_finite()
                || (f64::from(*x)
                    - (f64::from(p[i]) * (1. - f64::from(t)) + f64::from(q[i]) * f64::from(t)))
                .abs()
                    > extent * 2e-6
        })
    {
        return Err(unsupported(
            "quad edit affine interpolation exceeds relative edge error bound 2e-6",
        ));
    }
    Ok(actual)
}
fn mixed(a: VertexId, b: VertexId, factor: f32, target: VertexId) -> PositionRecipe {
    let mut r = copy_recipe(a);
    r.vertex = target;
    r.terms = vec![
        PositionTerm {
            source: a,
            weight: 1. - factor,
        },
        PositionTerm {
            source: b,
            weight: factor,
        },
    ];
    r
}
fn uv_mix(a: [f32; 2], b: [f32; 2], t: f32) -> [f32; 2] {
    std::array::from_fn(|i| a[i] * (1. - t) + b[i] * t)
}
fn face_copy(
    out: &mut PolyMesh,
    source: &PolyFace,
    vertices: Vec<VertexId>,
    corner_uvs: Vec<[f32; 2]>,
) -> Result<FaceId, ModelError> {
    let id = FaceId(alloc(out)?);
    let mut f = source.clone();
    f.vertices = vertices;
    f.corner_uvs = corner_uvs;
    f.quad_diagonal = None;
    out.faces.insert(id, f);
    Ok(id)
}
fn preflight(
    source: &PolyMesh,
    vertices: usize,
    faces: usize,
    allocations: usize,
) -> Result<(), ModelError> {
    if source.vertices.len() + vertices > 100_000 || source.faces.len() + faces > 100_000 {
        return Err(unsupported("quad edit exceeds entity budget"));
    }
    source
        .next_id
        .checked_add(allocations as u64)
        .ok_or_else(|| invalid("quad edit ID capacity exhausted"))?;
    Ok(())
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn loop_cut(
    source: &PolyMesh,
    out: &mut PolyMesh,
    seed: EdgeId,
    factor: f32,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
    curved: bool,
) -> Result<QuadEditOutput, ModelError> {
    if !factor.is_finite() || factor <= 0. || factor >= 1. {
        return Err(invalid("loop cut factor must be finite in (0,1)"));
    }
    let ring = ring_edges(source, seed)?;
    let inc = incidence(source)?;
    let seed_pair = key(source.edges[&seed].vertices);
    let mut parameters = BTreeMap::from([(seed_pair, factor)]);
    let mut queue = vec![seed_pair];
    let mut faces = BTreeSet::new();
    while let Some(e) = queue.pop() {
        for &id in &inc[&e] {
            let f = &source.faces[&id];
            eligible_quad(source, f, curved)?;
            faces.insert(id);
            if faces.len() > MAX_STRIP {
                return Err(unsupported("loop cut exceeds 128 faces"));
            }
            let i = position_on(f, e).unwrap();
            let a = f.vertices[i];
            let c = f.vertices[(i + 2) % 4];
            let d = f.vertices[(i + 3) % 4];
            let t = if a == e[0] {
                parameters[&e]
            } else {
                1. - parameters[&e]
            };
            let opposite = key([d, c]);
            let p = if d == opposite[0] { t } else { 1. - t };
            if let Some(previous) = parameters.get(&opposite) {
                if (previous - p).abs() > 1e-6 {
                    return Err(unsupported("loop cut strip has inconsistent orientation"));
                }
            } else {
                parameters.insert(opposite, p);
                queue.push(opposite);
            }
        }
    }
    for pair in parameters.keys() {
        interpolation(source, pair[0], pair[1], parameters[pair])?;
    }
    preflight(
        source,
        ring.len(),
        faces.len(),
        ring.len() + faces.len() * 12,
    )?;
    let mut inserted = BTreeMap::new();
    let mut attributes = BTreeMap::new();
    let mut split_edges = vec![];
    for &id in &ring {
        let e = &source.edges[&id];
        let pair = key(e.vertices);
        let vertex = add_vertex(out, [0.; 3])?;
        recipes.insert(vertex, mixed(pair[0], pair[1], parameters[&pair], vertex));
        out.vertices.insert(
            vertex,
            interpolation(source, pair[0], pair[1], parameters[&pair])?,
        );
        inserted.insert(pair, vertex);
        for p in [key([pair[0], vertex]), key([vertex, pair[1]])] {
            attributes.insert(p, (e.seam, e.crease));
            split_edges.push(p);
        }
    }
    let mut created = vec![];
    let mut cut_edges = vec![];
    for id in faces {
        let f = &source.faces[&id];
        let i = (0..4)
            .find(|&i| inserted.contains_key(&key([f.vertices[i], f.vertices[(i + 1) % 4]])))
            .unwrap();
        let [a, b, c, d] = std::array::from_fn(|k| f.vertices[(i + k) % 4]);
        let [ua, ub, uc, ud] = std::array::from_fn(|k| f.corner_uvs[(i + k) % 4]);
        let first = key([a, b]);
        let second = key([c, d]);
        let x = inserted[&first];
        let y = inserted[&second];
        let tx = if a == first[0] {
            parameters[&first]
        } else {
            1. - parameters[&first]
        };
        let ty = if c == second[0] {
            parameters[&second]
        } else {
            1. - parameters[&second]
        };
        let ux = uv_mix(ua, ub, tx);
        let uy = uv_mix(uc, ud, ty);
        out.faces.remove(&id);
        for (vertices, uvs) in [
            (vec![a, x, y, d], vec![ua, ux, uy, ud]),
            (vec![x, b, c, y], vec![ux, ub, uc, uy]),
        ] {
            let weights = vertices
                .iter()
                .map(|v| {
                    if let Some(k) = f.vertices.iter().position(|x| x == v) {
                        vec![(k, 1.)]
                    } else {
                        recipes[v]
                            .terms
                            .iter()
                            .map(|t| {
                                (
                                    f.vertices.iter().position(|x| *x == t.source).unwrap(),
                                    t.weight,
                                )
                            })
                            .collect()
                    }
                })
                .collect::<Vec<_>>();
            let new = face_copy(out, f, vertices, uvs)?;
            if curved {
                out.faces.get_mut(&new).unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
                eligible_quad(out, &out.faces[&new], true)?;
                // Every child triangle must retain positive orientation against both
                // actual source triangles, not an imagined bilinear patch.
                for old in face_triangles(source, f)? {
                    let p = old.map(|k| source.vertices[&f.vertices[k]]);
                    let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
                    for tri in face_triangles(out, &out.faces[&new])? {
                        let q = tri.map(|k| out.vertices[&out.faces[&new].vertices[k]]);
                        if dot(n, cross(sub(q[1], q[0]), sub(q[2], q[0]))) <= 0. {
                            return Err(unsupported(
                                "curved cut would reverse a source triangle orientation",
                            ));
                        }
                    }
                }
                attribute_transfer::corners(source, out, id, new, &weights);
            }
            provenance.insert(new, vec![id]);
            created.push(new);
        }
        if curved {
            out.game_attributes.uv1.remove(&id);
            out.game_attributes.colors.remove(&id);
        }
        cut_edges.push(key([x, y]));
    }
    let mut result = output(created);
    result.edge_attributes = attributes;
    result.edge_roles.insert("cut_edges".into(), cut_edges);
    result.edge_roles.insert("split_edges".into(), split_edges);
    Ok(result)
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn edge_slide(
    source: &PolyMesh,
    out: &mut PolyMesh,
    edges: &[EdgeId],
    rails: &[[VertexId; 2]],
    factor: f32,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
    curved: bool,
) -> Result<QuadEditOutput, ModelError> {
    if edges.is_empty()
        || edges.len() > MAX_STRIP
        || !factor.is_finite()
        || factor <= 0.
        || factor >= 1.
    {
        return Err(invalid(
            "edge slide requires 1..128 edges and factor in (0,1)",
        ));
    }
    let unique = edges.iter().copied().collect::<BTreeSet<_>>();
    if unique.len() != edges.len() {
        return Err(invalid("duplicate slide edge"));
    }
    let mut moving = BTreeSet::new();
    let mut edge_pairs = vec![];
    for id in edges {
        let e = source
            .edges
            .get(id)
            .ok_or_else(|| invalid("missing slide edge"))?;
        moving.extend(e.vertices);
        edge_pairs.push(key(e.vertices));
    }
    if rails.len() != moving.len() {
        return Err(invalid(
            "slide rails must cover each moving vertex exactly once",
        ));
    }
    let pairs = source
        .edges
        .values()
        .map(|e| key(e.vertices))
        .collect::<BTreeSet<_>>();
    let mut mapping = BTreeMap::new();
    for &[from, to] in rails {
        if !moving.contains(&from)
            || moving.contains(&to)
            || !pairs.contains(&key([from, to]))
            || mapping.insert(from, to).is_some()
        {
            return Err(invalid(
                "slide rails require unique moving-to-adjacent-unselected vertex pairs",
            ));
        }
    }
    let mut computed = BTreeMap::new();
    for (&a, &b) in &mapping {
        computed.insert(a, interpolation(source, a, b, factor)?);
    }
    let affected = source
        .faces
        .iter()
        .filter(|(_, f)| f.vertices.iter().any(|v| moving.contains(v)))
        .map(|(&id, _)| id)
        .collect::<Vec<_>>();
    if affected.len() > 256 {
        return Err(unsupported("edge slide exceeds 256 affected faces"));
    }
    for id in &affected {
        let f = &source.faces[id];
        if !simple_quad(f) {
            return Err(unsupported("edge slide requires simple affected quads"));
        }
        eligible_quad(source, f, curved)?;
        let mut moved = PolyMesh::default();
        for v in &f.vertices {
            moved
                .vertices
                .insert(*v, computed.get(v).copied().unwrap_or(source.vertices[v]));
        }
        let mut moved_face = f.clone();
        if curved {
            moved_face
                .quad_diagonal
                .get_or_insert(QuadDiagonal::ZeroTwo);
        }
        eligible_quad(&moved, &moved_face, curved)?;
        let original = face_triangles(source, f)?;
        for tri in original {
            let old = tri.map(|i| source.vertices[&f.vertices[i]]);
            let new = tri.map(|i| {
                computed
                    .get(&f.vertices[i])
                    .copied()
                    .unwrap_or(source.vertices[&f.vertices[i]])
            });
            let before = cross(sub(old[1], old[0]), sub(old[2], old[0]));
            if curved {
                for represented in face_triangles(&moved, &moved_face)? {
                    let q = represented.map(|k| moved.vertices[&f.vertices[k]]);
                    if dot(before, cross(sub(q[1], q[0]), sub(q[2], q[0]))) <= 0. {
                        return Err(unsupported(
                            "curved slide would reverse a represented triangle orientation",
                        ));
                    }
                }
            }
            let after = cross(sub(new[1], new[0]), sub(new[2], new[0]));
            if dot(before, after) <= 0. {
                return Err(unsupported(
                    "edge slide would invert or collapse an affected triangle",
                ));
            }
        }
    }
    for (&a, &b) in &mapping {
        recipes.insert(a, mixed(a, b, factor, a));
    }
    for id in &affected {
        provenance.insert(*id, vec![*id]);
    }
    let mut result = output(affected);
    result.edge_roles.insert("slid_edges".into(), edge_pairs);
    if curved {
        for id in &result.roles["faces"] {
            out.faces
                .get_mut(id)
                .unwrap()
                .quad_diagonal
                .get_or_insert(QuadDiagonal::ZeroTwo);
        }
    }
    Ok(result)
}
pub(crate) fn dissolve(
    source: &PolyMesh,
    out: &mut PolyMesh,
    edges: &[EdgeId],
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<QuadEditOutput, ModelError> {
    if edges.is_empty()
        || edges.len() > 32
        || edges.iter().copied().collect::<BTreeSet<_>>().len() != edges.len()
    {
        return Err(invalid("dissolve requires 1..32 unique edges"));
    }
    let inc = incidence(source)?;
    let mut touched = BTreeSet::new();
    let mut plans = vec![];
    for id in edges {
        let edge = source
            .edges
            .get(id)
            .ok_or_else(|| invalid("missing dissolve edge"))?;
        if edge.seam || edge.crease > 0. {
            return Err(unsupported("cannot dissolve protected seam/creased edge"));
        }
        let pair = key(edge.vertices);
        let fs = &inc[&pair];
        if fs.len() != 2 {
            return Err(unsupported("dissolve requires an interior edge"));
        }
        if fs.iter().any(|id| !touched.insert(*id)) {
            return Err(unsupported(
                "simultaneous dissolve pairs cannot share faces",
            ));
        }
        let a = &source.faces[&fs[0]];
        let b = &source.faces[&fs[1]];
        planar(source, a)?;
        planar(source, b)?;
        if a.material != b.material || a.shading != b.shading {
            return Err(unsupported(
                "dissolve requires matching face material and shading",
            ));
        }
        for v in pair {
            let au = a.corner_uvs[a.vertices.iter().position(|x| *x == v).unwrap()];
            let bu = b.corner_uvs[b.vertices.iter().position(|x| *x == v).unwrap()];
            if au != bu {
                return Err(unsupported(
                    "dissolve requires continuous UVs on shared edge",
                ));
            }
        }
        let mut boundary = BTreeMap::new();
        for f in [a, b] {
            for (i, j) in f.boundary_corner_pairs()? {
                if key([f.vertices[i], f.vertices[j]]) != pair
                    && boundary
                        .insert(f.vertices[i], (f.vertices[j], f.corner_uvs[i]))
                        .is_some()
                {
                    return Err(unsupported(
                        "dissolve union does not have a simple boundary",
                    ));
                }
            }
        }
        if boundary.len() > 64 {
            return Err(unsupported("dissolved polygon exceeds 64 corners"));
        }
        let start = *boundary.keys().next().unwrap();
        let mut current = start;
        let mut vertices = vec![];
        let mut uvs = vec![];
        loop {
            if vertices.contains(&current) {
                return Err(unsupported("dissolve boundary repeats vertex"));
            }
            vertices.push(current);
            let &(next, uv) = boundary
                .get(&current)
                .ok_or_else(|| unsupported("dissolve boundary is not closed"))?;
            uvs.push(uv);
            current = next;
            if current == start {
                break;
            }
        }
        if vertices.len() != boundary.len() {
            return Err(unsupported("dissolve union has multiple boundaries"));
        }
        let mut merged = a.clone();
        merged.vertices = vertices;
        merged.corner_uvs = uvs;
        merged.quad_diagonal = None;
        planar(source, &merged)?;
        plans.push((fs.clone(), merged));
    }
    preflight(source, 0, plans.len(), plans.len() * 65)?;
    let mut created = vec![];
    for (parents, f) in plans {
        for id in &parents {
            out.faces.remove(id);
        }
        let id = FaceId(alloc(out)?);
        out.faces.insert(id, f);
        provenance.insert(id, parents);
        created.push(id);
    }
    Ok(output(created))
}
