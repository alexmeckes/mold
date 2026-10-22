//! Connected curved-patch panel construction with attached cap charts.
//!
//! `inset` is boundary-vertex travel in the selected patch's local tangent
//! plane, towards its incident face centroids. It is not a geodesic or a
//! constant-width offset curve. `depth` follows area-weighted selected normals.
//! Cap corners retain their charts exactly; each new border owns a separate
//! world-unit length/slant chart and copies its boundary owner's endpoint colors.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    pub inset: f32,
    pub depth: f32,
}
#[derive(Clone, Debug)]
pub struct Output {
    pub mesh: PolyMesh,
    pub recipes: BTreeMap<VertexId, PositionRecipe>,
    pub provenance: BTreeMap<FaceId, Vec<FaceId>>,
    pub roles: BTreeMap<String, Vec<FaceId>>,
    pub edge_attributes: BTreeMap<[VertexId; 2], (bool, f32)>,
}
type Incidence = BTreeMap<[VertexId; 2], Vec<(FaceId, VertexId, VertexId)>>;
fn unit(a: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let l = dot(a, a).sqrt();
    if !l.is_finite() || l == 0. {
        return Err(unsupported(
            "surface region has an ambiguous normal or inward direction",
        ));
    }
    Ok(a.map(|x| x / l))
}
fn area_vector(m: &PolyMesh, f: &PolyFace) -> Result<[f64; 3], ModelError> {
    let mut n = [0.; 3];
    for t in face_triangles(m, f)? {
        let p = t.map(|i| m.vertices[&f.vertices[i]]);
        let c = cross(sub(p[1], p[0]), sub(p[2], p[0]));
        for k in 0..3 {
            n[k] += c[k];
        }
    }
    unit(n)?;
    Ok(n)
}
/// Build atomically. The source and caller-owned planner maps remain untouched
/// on every failure. Supports one edge-connected orientable disk, 1..256
/// triangle/quad faces, <=512 vertices and <=128 boundary edges; source <=2048
/// faces and <=4096 triangles. Selected normals must lie within 75 degrees of their area mean.
/// Inset and absolute depth are bounded by 20% of the shortest selected edge.
/// Full output contact/intersection and per-triangle orientation checks apply.
pub fn build(source: &PolyMesh, faces: &[FaceId], spec: &Spec) -> Result<Output, ModelError> {
    if !spec.inset.is_finite()
        || !spec.depth.is_finite()
        || spec.inset < 0.
        || (spec.inset == 0. && spec.depth == 0.)
    {
        return Err(invalid(
            "surface region needs finite nonnegative inset and signed depth, at least one nonzero",
        ));
    }
    if faces.is_empty() || faces.len() > 256 || source.faces.len() > 2048 {
        return Err(unsupported(
            "surface region requires 1..256 selected faces and source <=2048 faces/4096 triangles",
        ));
    }
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    if selected.len() != faces.len() || selected.iter().any(|id| !source.faces.contains_key(id)) {
        return Err(invalid("surface region needs unique existing faces"));
    }
    if triangulate(source)?.mesh.triangles.len() > 4096 {
        return Err(unsupported("surface region source exceeds4096 triangles"));
    }
    validate(source)?;
    let mut incidence: Incidence = BTreeMap::new();
    let mut normals = BTreeMap::new();
    let mut centers = BTreeMap::new();
    let mut incident = BTreeMap::<VertexId, Vec<FaceId>>::new();
    let mut mean = [0.; 3];
    let mut min_edge = f64::INFINITY;
    for &id in &selected {
        let f = &source.faces[&id];
        if !f.hole_starts.is_empty() || !(3..=4).contains(&f.vertices.len()) {
            return Err(unsupported(
                "surface region supports ordinary triangles and declared quads",
            ));
        }
        let n = area_vector(source, f)?;
        for k in 0..3 {
            mean[k] += n[k];
        }
        normals.insert(id, n);
        let center = std::array::from_fn::<_, 3, _>(|k| {
            f.vertices
                .iter()
                .map(|v| source.vertices[v][k] as f64)
                .sum::<f64>()
                / f.vertices.len() as f64
        });
        centers.insert(id, center);
        for &v in &f.vertices {
            incident.entry(v).or_default().push(id);
        }
        for (i, j) in f.boundary_corner_pairs()? {
            let (a, b) = (f.vertices[i], f.vertices[j]);
            let d = sub(source.vertices[&b], source.vertices[&a]);
            min_edge = min_edge.min(dot(d, d).sqrt());
            incidence.entry(key([a, b])).or_default().push((id, a, b));
        }
    }
    if incident.len() > 512 {
        return Err(unsupported("surface region exceeds512 vertices"));
    }
    let mean = unit(mean)?;
    for n in normals.values() {
        if dot(unit(*n)?, mean) < 0.25881904510252074 {
            return Err(unsupported(
                "surface region face normal exceeds75 degrees from area mean",
            ));
        }
    }
    for &id in &selected {
        let f = &source.faces[&id];
        for t in face_triangles(source, f)? {
            let p = t.map(|i| source.vertices[&f.vertices[i]]);
            if dot(unit(cross(sub(p[1], p[0]), sub(p[2], p[0])))?, mean) < 0.25881904510252074 {
                return Err(unsupported(
                    "surface region triangle normal exceeds75 degrees from area mean",
                ));
            }
        }
    }
    let travel = (spec.inset as f64).max((spec.depth as f64).abs());
    if travel > min_edge * 0.2 {
        return Err(unsupported(
            "surface region travel exceeds20 percent of shortest selected edge",
        ));
    }
    let mut reached = BTreeSet::from([*selected.first().unwrap()]);
    loop {
        let old = reached.len();
        for es in incidence.values() {
            if es.iter().any(|(id, _, _)| reached.contains(id)) {
                reached.extend(es.iter().map(|(id, _, _)| *id));
            }
        }
        if reached.len() == old {
            break;
        }
    }
    if reached != selected {
        return Err(unsupported("surface region must be edge-connected"));
    }
    let mut next = BTreeMap::new();
    let mut owners = BTreeMap::new();
    for (edge, es) in &incidence {
        match es.as_slice() {
            [(id, a, b)] => {
                if next.insert(*a, *b).is_some() {
                    return Err(unsupported("surface region boundary branches"));
                }
                owners.insert(*edge, *id);
            }
            [(_, a, b), (_, c, d)] if a == d && b == c => {}
            _ => {
                return Err(unsupported(
                    "surface region must be an oriented manifold disk",
                ));
            }
        }
    }
    if next.len() < 3 || next.len() > 128 {
        return Err(unsupported("surface region needs3..128 boundary edges"));
    }
    let start = *next.first_key_value().unwrap().0;
    let mut ring = vec![];
    let mut v = start;
    loop {
        if ring.contains(&v) {
            return Err(unsupported("surface region boundary pinches"));
        }
        ring.push(v);
        v = *next
            .get(&v)
            .ok_or_else(|| unsupported("surface region boundary is open"))?;
        if v == start {
            break;
        }
    }
    if ring.len() != next.len() || incident.len() + selected.len() != incidence.len() + 1 {
        return Err(unsupported(
            "surface region requires a single disk boundary without holes",
        ));
    }
    let boundary = ring.iter().copied().collect::<BTreeSet<_>>();
    // A disk also needs one connected selected face fan at every vertex.
    for (&vertex, fs) in &incident {
        let mut fan = BTreeSet::from([fs[0]]);
        loop {
            let old = fan.len();
            for (edge, es) in &incidence {
                if edge.contains(&vertex) && es.iter().any(|(f, _, _)| fan.contains(f)) {
                    fan.extend(es.iter().map(|(f, _, _)| *f));
                }
            }
            if fan.len() == old {
                break;
            }
        }
        if fan.len() != fs.len() {
            return Err(unsupported("surface region has a pinched vertex fan"));
        }
        if !boundary.contains(&vertex)
            && source
                .faces
                .iter()
                .any(|(id, f)| !selected.contains(id) && f.vertices.contains(&vertex))
        {
            return Err(unsupported(
                "surface region interior vertex touches an unselected face",
            ));
        }
    }
    let mut positions = BTreeMap::new();
    for (&vertex, fs) in &incident {
        let p = source.vertices[&vertex].map(f64::from);
        let n = unit(std::array::from_fn(|k| {
            fs.iter().map(|f| normals[f][k]).sum()
        }))?;
        let mut inward = [0.; 3];
        if boundary.contains(&vertex) && spec.inset > 0. {
            let d = std::array::from_fn(|k| {
                fs.iter().map(|f| centers[f][k] - p[k]).sum::<f64>() / fs.len() as f64
            });
            let projection = dot(d, n);
            inward = unit(std::array::from_fn(|k| d[k] - projection * n[k]))?;
        }
        let q = std::array::from_fn(|k| {
            p[k] + inward[k] * spec.inset as f64 + n[k] * spec.depth as f64
        });
        positions.insert(vertex, q);
    }
    // Explicitly reject tangential moves outside either incident boundary halfspace.
    if spec.inset > 0. {
        for (&a, &b) in &next {
            let n = normals[&owners[&key([a, b])]];
            let e = sub(source.vertices[&b], source.vertices[&a]);
            for v in [a, b] {
                let p = source.vertices[&v];
                // Remove the depth term, which can lean across a curved edge.
                let fs = &incident[&v];
                let vn = unit(std::array::from_fn(|k| {
                    fs.iter().map(|f| normals[f][k]).sum()
                }))?;
                let d = std::array::from_fn(|k| {
                    positions[&v][k] - p[k] as f64 - vn[k] * spec.depth as f64
                });
                if dot(cross(e, d), n) <= 0. {
                    return Err(unsupported(
                        "surface inset has no unambiguous inward boundary direction",
                    ));
                }
            }
        }
    }
    let mut mesh = source.clone();
    let mut recipes = BTreeMap::new();
    let mut mapped = BTreeMap::new();
    for (&old, &p) in &positions {
        if !boundary.contains(&old) && spec.depth == 0. {
            mapped.insert(old, old);
            continue;
        }
        let q = p.map(|x| x as f32);
        if p.iter()
            .zip(q)
            .any(|(a, b)| !b.is_finite() || (*a - b as f64).abs() > travel * 2e-6)
            || q == source.vertices[&old]
        {
            return Err(unsupported(
                "surface region travel cannot be represented within2e-6 relative f32 error",
            ));
        }
        let id = add_vertex(&mut mesh, q)?;
        mapped.insert(old, id);
        recipes.insert(
            id,
            PositionRecipe {
                vertex: id,
                terms: vec![],
                matrix: IDENTITY,
                offset: q,
            },
        );
    }
    let mut provenance = BTreeMap::new();
    for &id in &selected {
        let old = &source.faces[&id];
        let f = mesh.faces.get_mut(&id).unwrap();
        f.vertices = old.vertices.iter().map(|v| mapped[v]).collect();
        if f.vertices.len() == 4 {
            f.quad_diagonal = Some(match old.quad_diagonal {
                Some(diagonal) => diagonal,
                None => {
                    let triangles = face_triangles(source, old)?;
                    if triangles.iter().all(|t| t.contains(&0) && t.contains(&2)) {
                        QuadDiagonal::ZeroTwo
                    } else {
                        QuadDiagonal::OneThree
                    }
                }
            });
        }
        provenance.insert(id, vec![id]);
        // Every old triangle must keep its orientation, including declared diagonals.
        for t in face_triangles(source, old)? {
            let a = t.map(|i| source.vertices[&old.vertices[i]]);
            let b = t.map(|i| mesh.vertices[&mesh.faces[&id].vertices[i]]);
            if dot(
                cross(sub(a[1], a[0]), sub(a[2], a[0])),
                cross(sub(b[1], b[0]), sub(b[2], b[0])),
            ) <= 0.
            {
                return Err(unsupported(
                    "surface region reverses or collapses a cap triangle",
                ));
            }
        }
    }
    let mut border = vec![];
    for (&a, &b) in &next {
        let owner = owners[&key([a, b])];
        let old = &source.faces[&owner];
        let ai = old.vertices.iter().position(|v| *v == a).unwrap();
        let bi = old.vertices.iter().position(|v| *v == b).unwrap();
        let edge = sub(source.vertices[&b], source.vertices[&a]);
        let width = dot(edge, edge).sqrt() as f32;
        let da = sub(mesh.vertices[&mapped[&a]], source.vertices[&a]);
        let db = sub(mesh.vertices[&mapped[&b]], source.vertices[&b]);
        let height = ((dot(da, da).sqrt() + dot(db, db).sqrt()) * 0.5) as f32;
        let uv = vec![[0., 0.], [width, 0.], [width, height], [0., height]];
        let id = add_face(
            &mut mesh,
            vec![a, b, mapped[&b], mapped[&a]],
            uv.clone(),
            old.material,
        )?;
        let f = mesh.faces.get_mut(&id).unwrap();
        f.shading = old.shading;
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        if source.game_attributes.uv1.contains_key(&owner) {
            mesh.game_attributes.uv1.insert(id, uv);
        }
        if let Some(colors) = source.game_attributes.colors.get(&owner) {
            mesh.game_attributes
                .colors
                .insert(id, vec![colors[ai], colors[bi], colors[bi], colors[ai]]);
        }
        provenance.insert(id, vec![owner]);
        border.push(id);
    }
    prune(&mut mesh);
    rebuild_edges(&mut mesh)?;
    let mut edge_attributes = BTreeMap::new();
    for e in source.edges.values() {
        if incidence.contains_key(&key(e.vertices))
            && mapped.contains_key(&e.vertices[0])
            && mapped.contains_key(&e.vertices[1])
        {
            edge_attributes.insert(key(e.vertices.map(|v| mapped[&v])), (e.seam, e.crease));
        }
    }
    // Border charts are separate even when optional channels are absent.
    for (&a, &b) in &next {
        let cap = key([mapped[&a], mapped[&b]]);
        let crease = edge_attributes.get(&cap).map_or(0., |v| v.1);
        edge_attributes.insert(cap, (true, crease));
        edge_attributes.insert(key([a, mapped[&a]]), (true, 0.));
        let old = source
            .edges
            .values()
            .find(|e| key(e.vertices) == key([a, b]))
            .unwrap();
        edge_attributes.insert(key([a, b]), (true, old.crease));
    }
    for e in mesh.edges.values_mut() {
        if let Some(&(seam, crease)) = edge_attributes.get(&key(e.vertices)) {
            e.seam = seam;
            e.crease = crease;
        }
    }
    validate(&mesh)?;
    let mut all = selected.iter().copied().collect::<Vec<_>>();
    all.extend(&border);
    Ok(Output {
        mesh,
        recipes,
        provenance,
        roles: BTreeMap::from([
            ("faces".into(), all),
            ("cap".into(), selected.into_iter().collect()),
            ("border".into(), border),
        ]),
        edge_attributes,
    })
}
