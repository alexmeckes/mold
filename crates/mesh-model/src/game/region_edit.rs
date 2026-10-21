//! Chart-preserving region extraction, displacement and conforming planar cuts.
use super::*;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RegionCap {
    /// Preserve open boundaries; no invented closing surfaces.
    Open,
}
/// Read-only extraction preserves IDs, corner channels and boundary metadata.
/// The cap policy is explicit: only open extraction is currently supported.
pub fn extract(
    source: &PolyMesh,
    faces: &[FaceId],
    _cap: RegionCap,
) -> Result<PolyMesh, ModelError> {
    validate(source)?;
    vertices(source, faces)?;
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    let mut out = source.clone();
    out.faces.retain(|id, _| selected.contains(id));
    out.game_attributes
        .uv1
        .retain(|id, _| selected.contains(id));
    out.game_attributes
        .colors
        .retain(|id, _| selected.contains(id));
    prune(&mut out);
    rebuild_edges(&mut out)?;
    validate(&out)?;
    Ok(out)
}
pub(super) fn relocate(
    m: &mut PolyMesh,
    faces: &[FaceId],
    offset: [f32; 3],
    separate: bool,
    cap: RegionCap,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<BTreeMap<String, Vec<FaceId>>, ModelError> {
    if offset.iter().any(|x| !x.is_finite()) || offset.iter().all(|x| *x == 0.) {
        return Err(invalid("region displacement must be finite and nonzero"));
    }
    let source = m.clone();
    let region = extract(&source, faces, cap)?;
    let mut mapping = BTreeMap::new();
    for (&id, &p) in &region.vertices {
        let moved = std::array::from_fn(|k| p[k] + offset[k]);
        if moved == p {
            return Err(unsupported(
                "region displacement collapses at represented f32 precision",
            ));
        }
        mapping.insert(id, add_vertex(m, moved)?);
    }
    let mut created = vec![];
    for (&parent, f) in &region.faces {
        let id = add_face(
            m,
            f.vertices.iter().map(|v| mapping[v]).collect(),
            f.corner_uvs.clone(),
            f.material,
        )?;
        let mut face = f.clone();
        face.vertices.iter_mut().for_each(|v| *v = mapping[v]);
        m.faces.insert(id, face);
        let weights = (0..f.vertices.len())
            .map(|i| vec![(i, 1.)])
            .collect::<Vec<_>>();
        attribute_transfer::corners(&source, m, parent, id, &weights);
        provenance.insert(id, vec![parent]);
        created.push(id);
    }
    if separate {
        for id in faces {
            m.faces.remove(id);
            m.game_attributes.uv1.remove(id);
            m.game_attributes.colors.remove(id);
        }
    }
    prune(m);
    rebuild_edges(m)?;
    for edge in m.edges.values_mut() {
        for old in region.edges.values() {
            if key(edge.vertices) == key(old.vertices.map(|v| mapping[&v])) {
                edge.seam = old.seam;
                edge.crease = old.crease;
                break;
            }
        }
    }
    validate(m)?;
    spatial::reject_intersections(m)?;
    let mut roles = BTreeMap::from([
        ("faces".into(), created.clone()),
        (
            if separate { "separated" } else { "duplicated" }.into(),
            created,
        ),
    ]);
    if separate {
        roles.insert(
            "remaining".into(),
            m.faces
                .keys()
                .filter(|id| source.faces.contains_key(id))
                .copied()
                .collect(),
        );
    }
    Ok(roles)
}
fn planar_convex(m: &PolyMesh, f: &PolyFace) -> Result<(), ModelError> {
    if !f.hole_starts.is_empty() {
        return Err(unsupported(
            "regional cuts require simple faces without holes",
        ));
    }
    let (projected, sign) = face_projection(m, f)?;
    let extent = (0..2)
        .map(|k| {
            projected
                .iter()
                .map(|p| p[k] as f64)
                .fold(f64::NEG_INFINITY, f64::max)
                - projected
                    .iter()
                    .map(|p| p[k] as f64)
                    .fold(f64::INFINITY, f64::min)
        })
        .fold(0f64, f64::max);
    if (0..projected.len()).any(|i| {
        let a = projected[i].map(f64::from);
        let b = projected[(i + 1) % projected.len()].map(f64::from);
        let c = projected[(i + 2) % projected.len()].map(f64::from);
        ((b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0])) * sign
            < -extent.powi(2) * 1e-10
    }) {
        return Err(unsupported("regional cuts require convex planar faces"));
    }
    Ok(())
}
fn install(
    source: &PolyMesh,
    m: &mut PolyMesh,
    parent: FaceId,
    indices: &[usize],
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<FaceId, ModelError> {
    let f = &source.faces[&parent];
    let id = add_face(
        m,
        indices.iter().map(|&i| f.vertices[i]).collect(),
        indices.iter().map(|&i| f.corner_uvs[i]).collect(),
        f.material,
    )?;
    let out = m.faces.get_mut(&id).unwrap();
    out.shading = f.shading;
    out.quad_diagonal = None;
    attribute_transfer::corners(
        source,
        m,
        parent,
        id,
        &indices.iter().map(|&i| vec![(i, 1.)]).collect::<Vec<_>>(),
    );
    provenance.insert(id, vec![parent]);
    Ok(id)
}
fn remove(m: &mut PolyMesh, id: FaceId) {
    m.faces.remove(&id);
    m.game_attributes.uv1.remove(&id);
    m.game_attributes.colors.remove(&id);
}
pub(super) fn connect(
    m: &mut PolyMesh,
    faces: &[FaceId],
    first: u32,
    second: u32,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<BTreeMap<String, Vec<FaceId>>, ModelError> {
    if faces.len() != 1 {
        return Err(invalid(
            "connect corners requires exactly one selected face",
        ));
    }
    let id = faces[0];
    let f = &m.faces[&id];
    planar_convex(m, f)?;
    let n = f.vertices.len();
    let (a, b) = (first as usize, second as usize);
    if a >= n || b >= n || a == b || (a + 1) % n == b || (b + 1) % n == a {
        return Err(invalid(
            "connect requires two nonadjacent valid corner indices",
        ));
    }
    let source = m.clone();
    let path = |a: usize, b: usize| {
        let mut out = vec![a];
        let mut i = a;
        while i != b {
            i = (i + 1) % n;
            out.push(i);
        }
        out
    };
    let children = vec![
        install(&source, m, id, &path(a, b), provenance)?,
        install(&source, m, id, &path(b, a), provenance)?,
    ];
    remove(m, id);
    rebuild_edges(m)?;
    validate(m)?;
    Ok(BTreeMap::from([
        ("faces".into(), children.clone()),
        ("connected".into(), children),
    ]))
}
/// Split selected convex planar faces and propagate every new boundary point
/// into every incident face, retaining each incident face's own corner chart.
pub(super) fn cut(
    m: &mut PolyMesh,
    faces: &[FaceId],
    origin: [f32; 3],
    normal: [f32; 3],
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<BTreeMap<String, Vec<FaceId>>, ModelError> {
    if origin.iter().any(|x| !x.is_finite()) {
        return Err(invalid("cut origin must be finite"));
    }
    let n = unit(normal.map(f64::from))?;
    let source = m.clone();
    let distance = |p: [f32; 3]| dot(sub(p, origin), n);
    let selected = vertices(&source, faces)?;
    let mut scale = 0f64;
    for id in faces {
        let f = &source.faces[id];
        for (i, j) in f.boundary_corner_pairs()? {
            let d = sub(
                source.vertices[&f.vertices[i]],
                source.vertices[&f.vertices[j]],
            );
            scale = scale.max(dot(d, d).sqrt());
        }
    }
    let eps = scale * 1e-7;
    let mut signed = BTreeMap::new();
    for (&id, &p) in &source.vertices {
        let d = distance(p);
        let delta = sub(p, origin);
        let roundoff = scale * 1e-12
            + delta
                .iter()
                .zip(n)
                .map(|(d, n)| d.abs() * n.abs())
                .sum::<f64>()
                * f64::EPSILON
                * 16.;
        if selected.contains(&id) && d.abs() > roundoff && d.abs() <= eps {
            return Err(unsupported(
                "cut vertex lies within relative numeric tolerance 1e-7 of plane",
            ));
        }
        signed.insert(id, if d.abs() <= roundoff { 0. } else { d });
    }
    let mut split = BTreeSet::new();
    let mut inserted = BTreeMap::new();
    for &id in faces {
        let f = &source.faces[&id];
        planar_convex(&source, f)?;
        if !f.vertices.iter().any(|v| signed[v] > 0.) || !f.vertices.iter().any(|v| signed[v] < 0.)
        {
            continue;
        }
        split.insert(id);
        for (i, j) in f.boundary_corner_pairs()? {
            let edge = key([f.vertices[i], f.vertices[j]]);
            let (a, b) = (signed[&edge[0]], signed[&edge[1]]);
            if a * b < 0. && !inserted.contains_key(&edge) {
                let t = a / (a - b);
                let p = std::array::from_fn(|k| {
                    (f64::from(source.vertices[&edge[0]][k])
                        + (f64::from(source.vertices[&edge[1]][k])
                            - f64::from(source.vertices[&edge[0]][k]))
                            * t) as f32
                });
                if p == source.vertices[&edge[0]] || p == source.vertices[&edge[1]] {
                    return Err(unsupported("cut intersection collapses at f32 precision"));
                }
                let vertex = add_vertex(m, p)?;
                inserted.insert(edge, (vertex, t as f32));
            }
        }
    }
    if split.is_empty() {
        return Err(invalid("cut must cross the interior of a selected face"));
    }
    let mut touched = vec![];
    for (&id, f) in &source.faces {
        if !f
            .boundary_corner_pairs()?
            .iter()
            .any(|&(i, j)| inserted.contains_key(&key([f.vertices[i], f.vertices[j]])))
        {
            continue;
        }
        planar_convex(&source, f)?;
        let mut ring = vec![];
        let mut weights = vec![];
        for (i, j) in f.boundary_corner_pairs()? {
            ring.push(f.vertices[i]);
            weights.push(vec![(i, 1.)]);
            if let Some(&(v, t)) = inserted.get(&key([f.vertices[i], f.vertices[j]])) {
                let t = if f.vertices[i] < f.vertices[j] {
                    t
                } else {
                    1. - t
                };
                ring.push(v);
                weights.push(vec![(i, 1. - t), (j, t)]);
            }
        }
        let target = m.faces.get_mut(&id).unwrap();
        target.vertices = ring;
        target.corner_uvs = weights
            .iter()
            .map(|w| attribute_transfer::weighted(&f.corner_uvs, w))
            .collect();
        target.quad_diagonal = None;
        attribute_transfer::corners(&source, m, id, id, &weights);
        provenance.insert(id, vec![id]);
        touched.push(id);
    }
    // Planes passing through existing vertices need no inserted points but still split.
    let expanded = m.clone();
    let mut negative = vec![];
    let mut positive = vec![];
    for id in split {
        let f = &expanded.faces[&id];
        let side = |positive: bool| {
            f.vertices
                .iter()
                .enumerate()
                .filter_map(|(i, v)| {
                    let d = signed.get(v).copied().unwrap_or(0.);
                    (if positive { d >= 0. } else { d <= 0. }).then_some(i)
                })
                .collect::<Vec<_>>()
        };
        let lo = side(false);
        let hi = side(true);
        if lo.len() < 3 || hi.len() < 3 {
            return Err(unsupported("cut produced a degenerate boundary"));
        }
        negative.push(install(&expanded, m, id, &lo, provenance)?);
        positive.push(install(&expanded, m, id, &hi, provenance)?);
        remove(m, id);
    }
    prune(m);
    rebuild_edges(m)?;
    for e in m.edges.values_mut() {
        for (pair, &(v, _)) in &inserted {
            if [key([pair[0], v]), key([v, pair[1]])].contains(&key(e.vertices)) {
                if let Some(old) = source.edges.values().find(|e| key(e.vertices) == *pair) {
                    e.seam = old.seam;
                    e.crease = old.crease;
                }
                break;
            }
        }
    }
    validate(m)?;
    let mut all = negative.clone();
    all.extend(&positive);
    let neighbors = touched
        .into_iter()
        .filter(|id| m.faces.contains_key(id))
        .collect();
    Ok(BTreeMap::from([
        ("faces".into(), all),
        ("negative".into(), negative),
        ("positive".into(), positive),
        ("conformed".into(), neighbors),
    ]))
}
