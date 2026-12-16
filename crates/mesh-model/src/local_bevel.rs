//! Local circular-profile bevels of closed convex polyhedral components.
//! Shared spatial corners are intersections of the incident bevel halfspaces:
//! watertight convex miters, not rolling-ball or spherical corner patches.
use super::*;
use crate::repetition::RepeatOutput;
#[derive(Clone)]
struct Face {
    id: FaceId,
    vertices: Vec<VertexId>,
    uv: Vec<[f32; 2]>,
    uv1: Option<Vec<[f32; 2]>>,
    colors: Option<Vec<[f32; 4]>>,
    material: u32,
    shading: FaceShading,
    parents: Vec<FaceId>,
    owner: Option<EdgeId>,
}
struct Plane {
    origin: [f64; 3],
    normal: [f64; 3],
    offset: f64,
    axis: [f64; 3],
    parents: [FaceId; 2],
    owner: EdgeId,
}
fn diff(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}
fn unit(v: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let n = dot(v, v).sqrt();
    if !n.is_finite() || n <= 0. {
        return Err(unsupported("degenerate local bevel direction"));
    }
    Ok(v.map(|x| x / n))
}
fn normal(m: &PolyMesh, f: &PolyFace) -> Result<[f64; 3], ModelError> {
    face_projection(m, f)?;
    let o = m.vertices[&f.vertices[0]];
    let mut n = [0.; 3];
    for w in f.vertices[1..].windows(2) {
        let c = cross(sub(m.vertices[&w[0]], o), sub(m.vertices[&w[1]], o));
        for k in 0..3 {
            n[k] += c[k];
        }
    }
    unit(n)
}
fn lerp<const N: usize>(a: [f32; N], b: [f32; N], t: f64) -> [f32; N] {
    if a == b {
        return a;
    }
    std::array::from_fn(|k| (a[k] as f64 + (b[k] as f64 - a[k] as f64) * t) as f32)
}
fn constant<const N: usize>(
    input: &BTreeMap<FaceId, Vec<[f32; N]>>,
    parents: [FaceId; 2],
) -> Result<Option<[f32; N]>, ModelError> {
    match (input.get(&parents[0]), input.get(&parents[1])) {
        (None, None) => Ok(None),
        (Some(a), Some(b)) if a.iter().chain(b).all(|x| *x == a[0]) => Ok(Some(a[0])),
        _ => Err(unsupported(
            "new local bevel patches require the same constant optional channel on both incident source charts",
        )),
    }
}
fn signed(p: [f64; 3], plane: &Plane) -> f64 {
    dot(diff(p, plane.origin), plane.normal) - plane.offset
}
fn push_corner(
    face: &mut Face,
    v: VertexId,
    uv: [f32; 2],
    uv1: Option<[f32; 2]>,
    color: Option<[f32; 4]>,
) {
    if face.vertices.last() == Some(&v) {
        return;
    }
    face.vertices.push(v);
    face.uv.push(uv);
    if let Some(values) = face.uv1.as_mut() {
        values.push(uv1.unwrap());
    }
    if let Some(values) = face.colors.as_mut() {
        values.push(color.unwrap());
    }
}
#[allow(clippy::too_many_arguments)]
fn intersection(
    out: &mut PolyMesh,
    positions: &mut BTreeMap<VertexId, [f64; 3]>,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    cache: &mut BTreeMap<[VertexId; 2], VertexId>,
    a: VertexId,
    b: VertexId,
    da: f64,
    db: f64,
    width: f64,
) -> Result<(VertexId, f64), ModelError> {
    let eps = width * 1e-8;
    if da.abs() <= eps {
        return Ok((a, 0.));
    }
    if db.abs() <= eps {
        return Ok((b, 1.));
    }
    let t = da / (da - db);
    if !t.is_finite() || !(0. ..=1.).contains(&t) {
        return Err(unsupported(
            "local bevel intersection is not a bounded edge stencil",
        ));
    }
    let pair = key([a, b]);
    if let Some(v) = cache.get(&pair) {
        return Ok((*v, t));
    }
    let pa = positions[&a];
    let pb = positions[&b];
    let expected = std::array::from_fn(|k| pa[k] + (pb[k] - pa[k]) * t);
    let p = expected.map(|x| x as f32);
    if p.iter().any(|x| !x.is_finite())
        || (0..3).any(|k| (p[k] as f64 - expected[k]).abs() > width * 1e-5)
    {
        return Err(unsupported(
            "local bevel exceeds width-relative f32 rounding audit 1e-5",
        ));
    }
    let v = add_vertex(out, p)?;
    positions.insert(v, expected);
    recipes.insert(
        v,
        PositionRecipe {
            vertex: v,
            terms: vec![],
            matrix: IDENTITY,
            offset: p,
        },
    );
    cache.insert(pair, v);
    Ok((v, t))
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply(
    source: &PolyMesh,
    out: &mut PolyMesh,
    ids: &[EdgeId],
    width: f32,
    segments: u32,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<RepeatOutput, ModelError> {
    if !width.is_finite()
        || width <= 0.
        || !(1..=16).contains(&segments)
        || ids.is_empty()
        || ids.len() > 64
        || ids.len() * segments as usize > 512
        || ids.iter().collect::<BTreeSet<_>>().len() != ids.len()
    {
        return Err(invalid(
            "local bevel requires positive width, 1..64 unique edges, 1..16 segments and <=512 profile planes",
        ));
    }
    let selected = ids.iter().copied().collect::<BTreeSet<_>>();
    let mut reached = BTreeSet::new();
    let first = source
        .edges
        .get(selected.first().unwrap())
        .ok_or_else(|| invalid("unknown local bevel edge"))?;
    reached.insert(first.vertices[0]);
    loop {
        let old = reached.len();
        for id in &selected {
            let e = source
                .edges
                .get(id)
                .ok_or_else(|| invalid("unknown local bevel edge"))?;
            if e.vertices.iter().any(|v| reached.contains(v)) {
                reached.extend(e.vertices);
            }
        }
        if old == reached.len() {
            break;
        }
    }
    if selected.iter().any(|id| {
        source.edges[id]
            .vertices
            .iter()
            .any(|v| !reached.contains(v))
    }) {
        return Err(unsupported("local bevel edge network must be connected"));
    }
    let affected = reached;
    for edge in source.edges.values() {
        if edge.vertices.iter().any(|v| affected.contains(v)) && (edge.seam || edge.crease != 0.) {
            return Err(unsupported(
                "local bevel vertex neighborhood contains protected seam/crease edges",
            ));
        }
    }
    let mut component_vertices = BTreeSet::from([first.vertices[0]]);
    let mut component_faces = BTreeSet::new();
    loop {
        let old = component_vertices.len();
        for (&id, f) in &source.faces {
            if f.vertices.iter().any(|v| component_vertices.contains(v)) {
                component_faces.insert(id);
                component_vertices.extend(&f.vertices);
            }
        }
        if component_vertices.len() == old {
            break;
        }
    }
    if component_vertices.len() > 256 || component_faces.len() > 512 {
        return Err(unsupported(
            "local bevel component budget is 256 vertices and 512 faces",
        ));
    }
    let mut incidence = BTreeMap::<[VertexId; 2], Vec<FaceId>>::new();
    let mut normals = BTreeMap::new();
    for &id in &component_faces {
        let f = &source.faces[&id];
        if !f.hole_starts.is_empty() {
            return Err(unsupported(
                "local bevel requires simple planar convex component faces",
            ));
        }
        let n = normal(source, f)?;
        let o = source.vertices[&f.vertices[0]];
        let scale = component_vertices
            .iter()
            .map(|v| {
                let d = sub(source.vertices[v], o);
                dot(d, d).sqrt()
            })
            .fold(0., f64::max);
        if component_vertices
            .iter()
            .any(|v| dot(sub(source.vertices[v], o), n) > scale * 1e-7)
        {
            return Err(unsupported(
                "local bevel requires a closed outward convex polyhedral component",
            ));
        }
        normals.insert(id, n);
        for (i, j) in f.boundary_corner_pairs()? {
            incidence
                .entry(key([f.vertices[i], f.vertices[j]]))
                .or_default()
                .push(id);
        }
    }
    if incidence.values().any(|fs| fs.len() != 2) {
        return Err(unsupported("local bevel component must be closed"));
    }
    let mut planes = vec![];
    for &id in &selected {
        let edge = &source.edges[&id];
        let pair = key(edge.vertices);
        let adjacent = incidence
            .get(&pair)
            .ok_or_else(|| invalid("local bevel edge outside component"))?;
        let parents = [adjacent[0], adjacent[1]];
        let a = normals[&parents[0]];
        let b = normals[&parents[1]];
        let cosine = dot(a, b).clamp(-1., 1.);
        if !(-0.98..0.9999).contains(&cosine) {
            return Err(unsupported(
                "local bevel dihedral is coplanar or outside supported angular range",
            ));
        }
        constant(&source.game_attributes.uv1, parents)?;
        constant(&source.game_attributes.colors, parents)?;
        let theta = cosine.acos();
        let half = theta * 0.5;
        let bisector = unit(std::array::from_fn(|k| a[k] + b[k]))?;
        let height = width as f64 / half.sin();
        let radius = width as f64 / half.tan();
        let origin = source.vertices[&edge.vertices[0]].map(f64::from);
        let axis = unit(sub(
            source.vertices[&edge.vertices[1]],
            source.vertices[&edge.vertices[0]],
        ))?;
        for i in 0..segments {
            let phi = (i as f64 + 0.5) * theta / segments as f64;
            let n = std::array::from_fn(|k| {
                ((theta - phi).sin() * a[k] + phi.sin() * b[k]) / theta.sin()
            });
            let offset =
                -height * dot(n, bisector) + radius * (theta / (2. * segments as f64)).cos();
            let plane = Plane {
                origin,
                normal: unit(n)?,
                offset,
                axis,
                parents,
                owner: id,
            };
            if component_vertices
                .iter()
                .filter(|v| !edge.vertices.contains(v))
                .any(|v| signed(source.vertices[v].map(f64::from), &plane) > width as f64 * 1e-7)
            {
                return Err(unsupported(
                    "local bevel width reaches a non-endpoint source vertex",
                ));
            }
            planes.push(plane);
        }
    }
    let mut positions = component_vertices
        .iter()
        .map(|v| (*v, source.vertices[v].map(f64::from)))
        .collect::<BTreeMap<_, _>>();
    let mut faces = component_faces
        .iter()
        .map(|&id| {
            let f = &source.faces[&id];
            Face {
                id,
                vertices: f.vertices.clone(),
                uv: f.corner_uvs.clone(),
                uv1: source.game_attributes.uv1.get(&id).cloned(),
                colors: source.game_attributes.colors.get(&id).cloned(),
                material: f.material,
                shading: f.shading,
                parents: vec![id],
                owner: None,
            }
        })
        .collect::<Vec<_>>();
    for plane in planes {
        let eps = width as f64 * 1e-8;
        let mut cache = BTreeMap::new();
        let mut kept = vec![];
        let mut cap_next = BTreeMap::new();
        for face in faces {
            let ds = face
                .vertices
                .iter()
                .map(|v| signed(positions[v], &plane))
                .collect::<Vec<_>>();
            if ds.iter().all(|d| *d <= eps) {
                kept.push(face);
                continue;
            }
            if ds.iter().all(|d| *d > eps) {
                if face.owner.is_none() {
                    return Err(unsupported("local bevel consumes an original face"));
                }
                continue;
            }
            let mut clipped = Face {
                vertices: vec![],
                uv: vec![],
                uv1: face.uv1.as_ref().map(|_| vec![]),
                colors: face.colors.as_ref().map(|_| vec![]),
                ..face.clone()
            };
            for i in 0..face.vertices.len() {
                let j = (i + 1) % face.vertices.len();
                let ai = ds[i] <= eps;
                let bi = ds[j] <= eps;
                if ai != bi {
                    let (v, t) = intersection(
                        out,
                        &mut positions,
                        recipes,
                        &mut cache,
                        face.vertices[i],
                        face.vertices[j],
                        ds[i],
                        ds[j],
                        width as f64,
                    )?;
                    push_corner(
                        &mut clipped,
                        v,
                        lerp(face.uv[i], face.uv[j], t),
                        face.uv1.as_ref().map(|uv| lerp(uv[i], uv[j], t)),
                        face.colors.as_ref().map(|c| lerp(c[i], c[j], t)),
                    );
                }
                if bi {
                    push_corner(
                        &mut clipped,
                        face.vertices[j],
                        face.uv[j],
                        face.uv1.as_ref().map(|uv| uv[j]),
                        face.colors.as_ref().map(|c| c[j]),
                    );
                }
            }
            if clipped.vertices.first() == clipped.vertices.last() {
                clipped.vertices.pop();
                clipped.uv.pop();
                if let Some(v) = clipped.uv1.as_mut() {
                    v.pop();
                }
                if let Some(v) = clipped.colors.as_mut() {
                    v.pop();
                }
            }
            if clipped.vertices.len() < 3 {
                return Err(unsupported("local bevel creates a collapsed face"));
            }
            for i in 0..clipped.vertices.len() {
                let a = clipped.vertices[i];
                let b = clipped.vertices[(i + 1) % clipped.vertices.len()];
                if signed(positions[&a], &plane).abs() <= eps * 4.
                    && signed(positions[&b], &plane).abs() <= eps * 4.
                    && cap_next.insert(b, a).is_some()
                {
                    return Err(unsupported("local bevel cap boundary branches"));
                }
            }
            kept.push(clipped);
        }
        if cap_next.is_empty() {
            faces = kept;
            continue;
        }
        let start = *cap_next.first_key_value().unwrap().0;
        let mut ring = vec![];
        let mut cur = start;
        loop {
            ring.push(cur);
            cur = cap_next
                .remove(&cur)
                .ok_or_else(|| unsupported("local bevel cap boundary is open"))?;
            if cur == start {
                break;
            }
            if ring.len() > 64 {
                return Err(unsupported("local bevel cap budget 64 corners"));
            }
        }
        if !cap_next.is_empty() || ring.len() < 3 {
            return Err(unsupported("local bevel cap must be one convex loop"));
        }
        let id = FaceId(alloc(out)?);
        let v_axis = cross(plane.normal, plane.axis);
        let uv = ring
            .iter()
            .map(|v| {
                let p = diff(positions[v], plane.origin);
                [dot(p, plane.axis) as f32, dot(p, v_axis) as f32]
            })
            .collect::<Vec<_>>();
        let c1 = constant(&source.game_attributes.uv1, plane.parents)?;
        let c2 = constant(&source.game_attributes.colors, plane.parents)?;
        let n = ring.len();
        kept.push(Face {
            id,
            vertices: ring,
            uv,
            uv1: c1.map(|v| vec![v; n]),
            colors: c2.map(|v| vec![v; n]),
            material: source.faces[&plane.parents[0]].material,
            shading: FaceShading::Smooth,
            parents: plane.parents.to_vec(),
            owner: Some(plane.owner),
        });
        if kept.len() > 4096 || positions.len() > 8192 {
            return Err(unsupported(
                "local bevel output budget 4096 faces/8192 intermediate vertices",
            ));
        }
        faces = kept;
    }
    if selected
        .iter()
        .any(|id| !faces.iter().any(|f| f.owner == Some(*id)))
    {
        return Err(unsupported(
            "local bevel width consumes an entire requested edge profile",
        ));
    }
    for id in &component_faces {
        out.faces.remove(id);
        out.game_attributes.uv1.remove(id);
        out.game_attributes.colors.remove(id);
    }
    let mut modified = vec![];
    let mut bevel = vec![];
    for f in faces {
        if f.owner.is_some() {
            bevel.push(f.id);
        } else if f.vertices != source.faces[&f.id].vertices {
            modified.push(f.id);
        }
        provenance.insert(f.id, f.parents);
        if let Some(v) = f.uv1 {
            out.game_attributes.uv1.insert(f.id, v);
        }
        if let Some(v) = f.colors {
            out.game_attributes.colors.insert(f.id, v);
        }
        let diagonal = source
            .faces
            .get(&f.id)
            .filter(|old| old.vertices == f.vertices && old.corner_uvs == f.uv)
            .and_then(|old| old.quad_diagonal);
        out.faces.insert(
            f.id,
            PolyFace {
                vertices: f.vertices,
                corner_uvs: f.uv,
                material: f.material,
                shading: f.shading,
                quad_diagonal: diagonal,
                hole_starts: vec![],
                hole_names: vec![],
            },
        );
    }
    prune(out);
    rebuild_edges(out)?;
    validate_topology(out)?;
    let touched = modified
        .iter()
        .chain(&bevel)
        .copied()
        .collect::<BTreeSet<_>>();
    let policies = out
        .edges
        .values()
        .map(|e| (key(e.vertices), (e.seam, e.crease)))
        .collect::<BTreeMap<_, _>>();
    let mut edge_attributes = BTreeMap::new();
    let mut charts = BTreeMap::new();
    for (&id, f) in &out.faces {
        for (i, j) in f.boundary_corner_pairs()? {
            let pair = key([f.vertices[i], f.vertices[j]]);
            let uv = if f.vertices[i] == pair[0] {
                [f.corner_uvs[i], f.corner_uvs[j]]
            } else {
                [f.corner_uvs[j], f.corner_uvs[i]]
            };
            let uv1 = out.game_attributes.uv1.get(&id).map(|v| {
                if f.vertices[i] == pair[0] {
                    [v[i], v[j]]
                } else {
                    [v[j], v[i]]
                }
            });
            if charts.insert(pair, (uv, uv1, id)).is_some_and(|old| {
                (old.0, old.1) != (uv, uv1) && (touched.contains(&old.2) || touched.contains(&id))
            }) {
                edge_attributes.insert(pair, (true, policies[&pair].1));
            }
        }
    }
    let mut all = modified.clone();
    all.extend(&bevel);
    Ok(RepeatOutput {
        roles: BTreeMap::from([
            ("faces".into(), all),
            ("modified_faces".into(), modified),
            ("bevel_faces".into(), bevel),
        ]),
        edge_attributes,
    })
}
