//! Connected coplanar region editing, including multiply connected boundaries.
use super::*;
/// Transfer policy for bounded connected planar region edits.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum RegionAttributePolicy {
    /// Keep the historical region channel and protected-edge restrictions.
    #[default]
    Legacy,
    /// Retain cap corner samples and author separate unit charts for each wall.
    GeneratedCharts,
}
impl RegionAttributePolicy {
    pub fn is_legacy(&self) -> bool {
        *self == Self::Legacy
    }
}
pub(crate) struct Region {
    pub(crate) faces: BTreeSet<FaceId>,
    pub(crate) rings: Vec<Vec<VertexId>>,
    pub(crate) owners: BTreeMap<[VertexId; 2], FaceId>,
    pub(crate) uv: BTreeMap<VertexId, [f32; 2]>,
    pub(crate) normal: [f64; 3],
    pub(crate) hole_names: Vec<String>,
}
fn outer_ring_normal(m: &PolyMesh, f: &PolyFace) -> Result<[f64; 3], ModelError> {
    let outer_end = f
        .hole_starts
        .first()
        .map_or(f.vertices.len(), |&s| s as usize);
    if outer_end < 3 || outer_end > f.vertices.len() {
        return Err(invalid("degenerate polygon"));
    }
    let origin = *m
        .vertices
        .get(&f.vertices[0])
        .ok_or_else(|| invalid("missing face vertex"))?;
    let mut n = [0.0f64; 3];
    for i in 1..outer_end - 1 {
        let a = *m
            .vertices
            .get(&f.vertices[i])
            .ok_or_else(|| invalid("missing face vertex"))?;
        let b = *m
            .vertices
            .get(&f.vertices[i + 1])
            .ok_or_else(|| invalid("missing face vertex"))?;
        let c = cross(sub(a, origin), sub(b, origin));
        for k in 0..3 {
            n[k] += c[k];
        }
    }
    let length = dot(n, n).sqrt();
    if length == 0. || !length.is_finite() {
        return Err(invalid("degenerate polygon"));
    }
    Ok(n)
}
pub(crate) fn region(
    m: &PolyMesh,
    ids: &[FaceId],
    retain_internal_charts: bool,
) -> Result<Region, ModelError> {
    let faces = select_faces(m, ids)?;
    if faces.len() > 1024 {
        return Err(unsupported("region exceeds 1024 selected faces"));
    }
    let first = &m.faces[faces.first().unwrap()];
    let p0 = *m
        .vertices
        .get(&first.vertices[0])
        .ok_or_else(|| invalid("missing face vertex"))?;
    let n = outer_ring_normal(m, first)?;
    let normal = n.map(|x| x / dot(n, n).sqrt());
    let mut incidence = BTreeMap::<[VertexId; 2], Vec<(FaceId, VertexId, VertexId)>>::new();
    let mut uv = BTreeMap::new();
    let extent = faces
        .iter()
        .flat_map(|id| m.faces[id].vertices.iter())
        .map(|v| {
            let d = sub(m.vertices[v], p0);
            dot(d, d).sqrt()
        })
        .fold(0f64, f64::max);
    for &id in &faces {
        let f = &m.faces[&id];
        if f.quad_diagonal.is_some() || f.material != first.material || f.shading != first.shading {
            return Err(unsupported(
                "region requires ordinary faces with one material and shading policy",
            ));
        }
        for (i, v) in f.vertices.iter().enumerate() {
            if dot(sub(m.vertices[v], p0), normal).abs() > extent.max(1e-20) * 1e-7 {
                return Err(unsupported("region must be coplanar"));
            }
            if uv
                .insert(*v, f.corner_uvs[i])
                .is_some_and(|old| old != f.corner_uvs[i])
                && !retain_internal_charts
            {
                return Err(unsupported("region cannot cross a corner UV discontinuity"));
            }
        }
        if dot(outer_ring_normal(m, f)?, normal) <= 0. {
            return Err(unsupported("region faces must have consistent normals"));
        }
        for (i, j) in f.boundary_corner_pairs()? {
            let (a, b) = (f.vertices[i], f.vertices[j]);
            incidence.entry(key([a, b])).or_default().push((id, a, b));
        }
    }
    let mut reached = BTreeSet::from([*faces.first().unwrap()]);
    loop {
        let old = reached.len();
        for v in incidence.values() {
            if v.iter().any(|(f, _, _)| reached.contains(f)) {
                reached.extend(v.iter().map(|(f, _, _)| *f));
            }
        }
        if old == reached.len() {
            break;
        }
    }
    if reached != faces {
        return Err(unsupported("region must be connected through edges"));
    }
    if !retain_internal_charts {
        let protected: std::collections::HashSet<[VertexId; 2]> = m
            .edges
            .values()
            .filter(|e| e.seam || e.crease > 0.)
            .map(|e| key(e.vertices))
            .collect();
        for (pair, v) in &incidence {
            if v.len() == 2 && protected.contains(pair) {
                return Err(unsupported("region cannot remove protected internal edges"));
            }
        }
    }
    let mut next = BTreeMap::new();
    let mut owners = BTreeMap::new();
    for v in incidence.values().filter(|v| v.len() == 1) {
        let (id, a, b) = v[0];
        if next.insert(a, b).is_some() {
            return Err(unsupported("region boundary branches"));
        }
        owners.insert(key([a, b]), id);
    }
    if next.is_empty() {
        return Err(unsupported("region has no boundary"));
    }
    let mut rings = vec![];
    while let Some((&start, _)) = next.first_key_value() {
        let mut ring = vec![];
        let mut cursor = start;
        loop {
            ring.push(cursor);
            cursor = next
                .remove(&cursor)
                .ok_or_else(|| unsupported("region boundary is open or pinched"))?;
            if cursor == start {
                break;
            }
        }
        if !(3..=64).contains(&ring.len()) {
            return Err(unsupported("region boundary requires 3..64 vertices"));
        }
        rings.push(ring);
    }
    if rings.len() > 17 {
        return Err(unsupported("region supports at most 16 holes"));
    }
    let signed = |r: &Vec<VertexId>| {
        r.iter()
            .enumerate()
            .map(|(i, a)| {
                dot(
                    cross(
                        sub(m.vertices[a], p0),
                        sub(m.vertices[&r[(i + 1) % r.len()]], p0),
                    ),
                    normal,
                )
            })
            .sum::<f64>()
    };
    let outer = rings
        .iter()
        .enumerate()
        .filter(|(_, r)| signed(r) > 0.)
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    if outer.len() != 1 {
        return Err(unsupported("region requires one outer boundary"));
    }
    rings.swap(0, outer[0]);
    let hole_names = rings
        .iter()
        .skip(1)
        .enumerate()
        .map(|(i, r)| {
            let vertices = r.iter().copied().collect::<BTreeSet<_>>();
            let mut name = None;
            for id in &faces {
                let f = &m.faces[id];
                for (h, range) in f.ring_ranges().unwrap().iter().skip(1).enumerate() {
                    if f.vertices[range.clone()]
                        .iter()
                        .copied()
                        .collect::<BTreeSet<_>>()
                        == vertices
                    {
                        name = Some(f.hole_names[h].clone());
                    }
                }
            }
            name.unwrap_or_else(|| format!("region_hole_{i}"))
        })
        .collect::<Vec<_>>();
    if hole_names.iter().collect::<BTreeSet<_>>().len() != hole_names.len() {
        return Err(unsupported("region has ambiguous duplicate hole names"));
    }
    Ok(Region {
        faces,
        rings,
        owners,
        uv,
        normal,
        hole_names,
    })
}

/// Inset merges selected faces. Its cap has one corner per boundary vertex,
/// so every selected source corner at a shared vertex must agree exactly.
/// Extrusion retains every selected corner and only requires channel presence.
fn optional_samples<const N: usize>(
    source: &PolyMesh,
    faces: &BTreeSet<FaceId>,
    channel: &BTreeMap<FaceId, Vec<[f32; N]>>,
    inset: bool,
) -> Result<Option<BTreeMap<VertexId, [f32; N]>>, ModelError> {
    let present = faces.iter().filter(|id| channel.contains_key(id)).count();
    if present == 0 {
        return Ok(None);
    }
    if present != faces.len() {
        return Err(unsupported(
            "generated region charts require all-or-none UV1/colors on selected faces",
        ));
    }
    let mut samples = BTreeMap::new();
    for id in faces {
        for (&v, &value) in source.faces[id].vertices.iter().zip(&channel[id]) {
            if samples.insert(v, value).is_some_and(|old| old != value) && inset {
                return Err(unsupported(
                    "region inset cannot merge ambiguous UV1/color source corners",
                ));
            }
        }
    }
    Ok(Some(samples))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn apply(
    source: &PolyMesh,
    out: &mut PolyMesh,
    ids: &[FaceId],
    distance: f32,
    inset: bool,
    attribute_policy: RegionAttributePolicy,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<BTreeMap<String, Vec<FaceId>>, ModelError> {
    if !distance.is_finite() || distance == 0. || (inset && distance < 0.) {
        return Err(invalid(
            "region requires nonzero finite distance; inset distance must be positive",
        ));
    }
    let generated = !attribute_policy.is_legacy();
    let r = region(source, ids, generated && !inset)?;
    let (uv1, colors) = if generated {
        (
            optional_samples(source, &r.faces, &source.game_attributes.uv1, inset)?,
            optional_samples(source, &r.faces, &source.game_attributes.colors, inset)?,
        )
    } else {
        (None, None)
    };
    let sf = &source.faces[r.faces.first().unwrap()];
    let selected_vertices = r
        .faces
        .iter()
        .flat_map(|f| source.faces[f].vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    let moving = if inset {
        r.rings.iter().flatten().copied().collect::<BTreeSet<_>>()
    } else {
        selected_vertices
    };
    let mut target = BTreeMap::new();
    if inset {
        for ring in &r.rings {
            for i in 0..ring.len() {
                let a = source.vertices[&ring[(i + ring.len() - 1) % ring.len()]];
                let b = source.vertices[&ring[i]];
                let c = source.vertices[&ring[(i + 1) % ring.len()]];
                let inward = |a, b| {
                    let d = sub(b, a);
                    let u = d.map(|v| v / dot(d, d).sqrt());
                    cross(r.normal, u)
                };
                let na = inward(a, b);
                let nb = inward(b, c);
                let denominator = 1. + dot(na, nb);
                if denominator < 1e-8 {
                    return Err(unsupported("region inset has an ambiguous miter"));
                }
                target.insert(
                    ring[i],
                    std::array::from_fn(|k| {
                        f64::from(b[k]) + f64::from(distance) * (na[k] + nb[k]) / denominator
                    }),
                );
            }
            // Reject medial-axis transitions before rebuilding the cap.
            for i in 0..ring.len() {
                let a = ring[i];
                let b = ring[(i + 1) % ring.len()];
                let d = sub(source.vertices[&b], source.vertices[&a]);
                let q = std::array::from_fn(|k| target[&b][k] - target[&a][k]);
                if dot(d, q) <= 0. {
                    return Err(unsupported(
                        "region inset collapses or reverses a boundary edge",
                    ));
                }
            }
        }
    } else {
        for &v in &moving {
            target.insert(
                v,
                std::array::from_fn(|k| {
                    f64::from(source.vertices[&v][k]) + r.normal[k] * f64::from(distance)
                }),
            );
        }
    }
    let mut mapped = BTreeMap::new();
    for &v in &moving {
        let p = target[&v];
        let q = p.map(|x| x as f32);
        if p.iter().zip(q).any(|(a, b)| {
            !b.is_finite()
                || a.abs() > f64::from(distance.abs()) * 1e8
                || (a - f64::from(b)).abs() > f64::from(distance.abs()) * 2e-6
        }) {
            return Err(unsupported(
                "region construction exceeds distance-relative f32 precision bound",
            ));
        }
        let id = add_vertex(out, q)?;
        mapped.insert(v, id);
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
    let mut roles = BTreeMap::new();
    if inset {
        for f in &r.faces {
            out.faces.remove(f);
            if generated {
                out.game_attributes.uv1.remove(f);
                out.game_attributes.colors.remove(f);
            }
        }
        let vs = r
            .rings
            .iter()
            .flatten()
            .map(|v| mapped[v])
            .collect::<Vec<_>>();
        let uv = r.rings.iter().flatten().map(|v| r.uv[v]).collect();
        let cap = add_face(out, vs, uv, sf.material)?;
        let f = out.faces.get_mut(&cap).unwrap();
        f.shading = sf.shading;
        f.hole_names = r.hole_names.clone();
        let mut n = r.rings[0].len();
        for ring in r.rings.iter().skip(1) {
            f.hole_starts.push(n as u32);
            n += ring.len();
        }
        if let Some(samples) = &uv1 {
            out.game_attributes
                .uv1
                .insert(cap, r.rings.iter().flatten().map(|v| samples[v]).collect());
        }
        if let Some(samples) = &colors {
            out.game_attributes
                .colors
                .insert(cap, r.rings.iter().flatten().map(|v| samples[v]).collect());
        }
        provenance.insert(cap, r.faces.iter().copied().collect());
        roles.insert("cap".into(), vec![cap]);
        roles.insert("inset".into(), vec![cap]);
    } else {
        for &id in &r.faces {
            let f = out.faces.get_mut(&id).unwrap();
            f.vertices.iter_mut().for_each(|v| *v = mapped[v]);
            provenance.insert(id, vec![id]);
        }
        roles.insert("cap".into(), r.faces.iter().copied().collect());
        roles.insert("top".into(), r.faces.iter().copied().collect());
    }
    let mut sides = vec![];
    for (ring_index, ring) in r.rings.iter().enumerate() {
        let mut wall = vec![];
        for i in 0..ring.len() {
            let a = ring[i];
            let b = ring[(i + 1) % ring.len()];
            let owner = r.owners[&key([a, b])];
            let id = add_face(
                out,
                vec![a, b, mapped[&b], mapped[&a]],
                vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
                sf.material,
            )?;
            out.faces.get_mut(&id).unwrap().shading = sf.shading;
            if uv1.is_some() {
                out.game_attributes
                    .uv1
                    .insert(id, out.faces[&id].corner_uvs.clone());
            }
            if colors.is_some() {
                let parent = &source.faces[&owner];
                let values = &source.game_attributes.colors[&owner];
                let sample = |v| values[parent.vertices.iter().position(|&p| p == v).unwrap()];
                out.game_attributes
                    .colors
                    .insert(id, vec![sample(a), sample(b), sample(b), sample(a)]);
            }
            provenance.insert(id, vec![owner]);
            wall.push(id);
            sides.push(id);
        }
        if ring_index == 0 {
            roles.insert("outer_walls".into(), wall);
        } else {
            roles.insert(format!("hole_walls.{}", r.hole_names[ring_index - 1]), wall);
        }
    }
    roles.insert(
        if inset { "rim" } else { "side_faces" }.into(),
        sides.clone(),
    );
    if generated {
        generated_edges(source, out, &r, &mapped, &sides)?;
    }
    roles.insert("sides".into(), sides);
    prune(out);
    Ok(roles)
}

pub(crate) fn generated_edges(
    source: &PolyMesh,
    out: &mut PolyMesh,
    r: &Region,
    mapped: &BTreeMap<VertexId, VertexId>,
    sides: &[FaceId],
) -> Result<(), ModelError> {
    // Rebuilding here installs policies before the common planner's rebuild;
    // surviving edges, including all remote IDs and attributes, are retained.
    rebuild_edges(out)?;
    let inherited = source
        .edges
        .values()
        .filter_map(|edge| {
            Some((
                key([
                    *mapped.get(&edge.vertices[0])?,
                    *mapped.get(&edge.vertices[1])?,
                ]),
                (edge.seam, edge.crease),
            ))
        })
        .collect::<BTreeMap<_, _>>();
    let mut seams = BTreeSet::new();
    // Each generated quad owns a chart even when two numeric endpoints happen
    // to agree. Its complete perimeter is therefore an explicit seam.
    for id in sides {
        let face = &out.faces[id];
        for (i, j) in face.boundary_corner_pairs()? {
            seams.insert(key([face.vertices[i], face.vertices[j]]));
        }
    }
    let mut charts = BTreeMap::new();
    for (&id, face) in &out.faces {
        for (i, j) in face.boundary_corner_pairs()? {
            let pair = key([face.vertices[i], face.vertices[j]]);
            let (i, j) = if pair[0] == face.vertices[i] {
                (i, j)
            } else {
                (j, i)
            };
            let uv0 = [face.corner_uvs[i], face.corner_uvs[j]];
            let uv1 = out.game_attributes.uv1.get(&id).map(|v| [v[i], v[j]]);
            if charts
                .insert(pair, (uv0, uv1, id))
                .is_some_and(|(a, b, other)| {
                    (a, b) != (uv0, uv1) && (r.faces.contains(&id) || r.faces.contains(&other))
                })
            {
                seams.insert(pair);
            }
        }
    }
    for edge in out.edges.values_mut() {
        let pair = key(edge.vertices);
        if let Some(&(seam, crease)) = inherited.get(&pair) {
            edge.seam = seam;
            edge.crease = crease;
        }
        if seams.contains(&pair) {
            edge.seam = true;
        }
    }
    Ok(())
}
