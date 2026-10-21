//! Connected coplanar region editing, including multiply connected boundaries.
use super::*;
struct Region {
    faces: BTreeSet<FaceId>,
    rings: Vec<Vec<VertexId>>,
    owners: BTreeMap<[VertexId; 2], FaceId>,
    uv: BTreeMap<VertexId, [f32; 2]>,
    normal: [f64; 3],
    hole_names: Vec<String>,
}
fn region(m: &PolyMesh, ids: &[FaceId]) -> Result<Region, ModelError> {
    let faces = select_faces(m, ids)?;
    if faces.len() > 1024 {
        return Err(unsupported("region exceeds 1024 selected faces"));
    }
    let first = &m.faces[faces.first().unwrap()];
    let tri = face_triangles(m, first)?[0];
    let p = tri.map(|i| m.vertices[&first.vertices[i]]);
    let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
    let normal = n.map(|x| x / dot(n, n).sqrt());
    let mut incidence = BTreeMap::<[VertexId; 2], Vec<(FaceId, VertexId, VertexId)>>::new();
    let mut uv = BTreeMap::new();
    let extent = faces
        .iter()
        .flat_map(|id| m.faces[id].vertices.iter())
        .map(|v| {
            let d = sub(m.vertices[v], p[0]);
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
            if dot(sub(m.vertices[v], p[0]), normal).abs() > extent.max(1e-20) * 1e-7 {
                return Err(unsupported("region must be coplanar"));
            }
            if uv
                .insert(*v, f.corner_uvs[i])
                .is_some_and(|old| old != f.corner_uvs[i])
            {
                return Err(unsupported("region cannot cross a corner UV discontinuity"));
            }
        }
        let t = face_triangles(m, f)?[0];
        let q = t.map(|i| m.vertices[&f.vertices[i]]);
        if dot(cross(sub(q[1], q[0]), sub(q[2], q[0])), normal) <= 0. {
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
    for (pair, v) in &incidence {
        if v.len() == 2
            && m.edges
                .values()
                .any(|e| key(e.vertices) == *pair && (e.seam || e.crease > 0.))
        {
            return Err(unsupported("region cannot remove protected internal edges"));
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
                        sub(m.vertices[a], p[0]),
                        sub(m.vertices[&r[(i + 1) % r.len()]], p[0]),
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
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply(
    source: &PolyMesh,
    out: &mut PolyMesh,
    ids: &[FaceId],
    distance: f32,
    inset: bool,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<BTreeMap<String, Vec<FaceId>>, ModelError> {
    if !distance.is_finite() || distance == 0. || (inset && distance < 0.) {
        return Err(invalid(
            "region requires nonzero finite distance; inset distance must be positive",
        ));
    }
    let r = region(source, ids)?;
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
    roles.insert("sides".into(), sides);
    prune(out);
    Ok(roles)
}
