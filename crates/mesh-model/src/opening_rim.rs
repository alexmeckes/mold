//! Complete rectangular aperture rims, with shared mitered corners.
use super::*;
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Profile {
    Chamfer,
    Round,
}
fn sub(a: [f32; 3], b: [f32; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k] as f64 - b[k] as f64)
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|k| a[k] * b[k]).sum()
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn unit(a: [f64; 3]) -> [f64; 3] {
    let l = dot(a, a).sqrt();
    a.map(|v| v / l)
}
fn near(a: [f64; 3], b: [f64; 3], eps: f64) -> bool {
    dot(
        std::array::from_fn(|k| a[k] - b[k]),
        std::array::from_fn(|k| a[k] - b[k]),
    ) < eps * eps
}
// Interpolate the represented source triangles, never infer a global UV chart.
fn weights(
    source: &PolyMesh,
    f: &PolyFace,
    p: [f32; 3],
    eps: f64,
) -> Result<Vec<(usize, f32)>, ModelError> {
    for t in face_triangles(source, f)? {
        let a = source.vertices[&f.vertices[t[0]]];
        let u = sub(source.vertices[&f.vertices[t[1]]], a);
        let v = sub(source.vertices[&f.vertices[t[2]]], a);
        let q = sub(p, a);
        let (aa, ab, bb, aq, bq) = (dot(u, u), dot(u, v), dot(v, v), dot(u, q), dot(v, q));
        let d = aa * bb - ab * ab;
        let x = (bb * aq - ab * bq) / d;
        let y = (aa * bq - ab * aq) / d;
        if [1. - x - y, x, y].iter().all(|w| *w >= -eps) {
            return Ok(vec![
                (t[0], (1. - x - y) as f32),
                (t[1], x as f32),
                (t[2], y as f32),
            ]);
        }
    }
    Err(unsupported(
        "opening rim moved corner lies outside its represented source chart",
    ))
}
pub(crate) fn build(
    source: &PolyMesh,
    face: FaceId,
    hole: &str,
    width: f32,
    segments: u32,
    profile: Profile,
) -> Result<OperationPlan, ModelError> {
    if !width.is_finite()
        || width <= 0.
        || !(1..=16).contains(&segments)
        || (profile == Profile::Chamfer && segments != 1)
    {
        return Err(invalid(
            "opening rim needs positive width, 1..16 segments; chamfer needs one segment",
        ));
    }
    if source.vertices.len() > 8192 || source.faces.len() > 8192 {
        return Err(unsupported("opening rim source budget 8192 vertices/faces"));
    }
    let cap = source
        .faces
        .get(&face)
        .ok_or_else(|| invalid("unknown opening rim cap"))?;
    if cap.hole_names != [hole]
        || cap.hole_starts != [4]
        || cap.vertices.len() != 8
        || cap.quad_diagonal.is_some()
    {
        return Err(unsupported(
            "opening rim requires rectangular cap with exactly one named rectangular hole",
        ));
    }
    let ids = &cap.vertices[4..];
    let p: Vec<_> = ids.iter().map(|v| source.vertices[v]).collect();
    let a = sub(p[1], p[0]);
    let b = sub(p[3], p[0]);
    let lengths = [dot(a, a).sqrt(), dot(b, b).sqrt()];
    if lengths
        .iter()
        .any(|l| !l.is_finite() || *l <= lengths[0].max(lengths[1]) * 1e-7)
    {
        return Err(unsupported(
            "opening rim rectangle must have two resolved nondegenerate axes",
        ));
    }
    let u = unit(a);
    let v = unit(b);
    let n = cross(v, u);
    let scale = lengths[0].max(lengths[1]).max(width as f64);
    let eps = scale * 1e-6;
    if dot(u, v).abs() > 1e-6 || !near(sub(p[2], p[1]), b, eps) {
        return Err(unsupported("opening rim hole must be rectangular"));
    }
    let outer: Vec<_> = cap.vertices[..4]
        .iter()
        .map(|id| sub(source.vertices[id], p[0]))
        .collect();
    let xy: Vec<_> = outer.iter().map(|q| [dot(*q, u), dot(*q, v)]).collect();
    let lo = [
        xy.iter().map(|q| q[0]).fold(f64::INFINITY, f64::min),
        xy.iter().map(|q| q[1]).fold(f64::INFINITY, f64::min),
    ];
    let hi = [
        xy.iter().map(|q| q[0]).fold(f64::NEG_INFINITY, f64::max),
        xy.iter().map(|q| q[1]).fold(f64::NEG_INFINITY, f64::max),
    ];
    if outer.iter().any(|q| dot(*q, n).abs() > eps)
        || xy.iter().any(|q| {
            (q[0] - lo[0]).abs().min((q[0] - hi[0]).abs()) > eps
                || (q[1] - lo[1]).abs().min((q[1] - hi[1]).abs()) > eps
        })
        || lo[0] + width as f64 >= -eps
        || lo[1] + width as f64 >= -eps
        || hi[0] - width as f64 <= lengths[0] + eps
        || hi[1] - width as f64 <= lengths[1] + eps
    {
        return Err(unsupported(
            "opening rim outer rectangle must align and leave strict width clearance",
        ));
    }
    let mut walls = vec![];
    let mut bottoms = BTreeMap::new();
    let mut depth = None;
    for i in 0..4 {
        let j = (i + 1) % 4;
        let adjacent = source
            .faces
            .iter()
            .filter(|(id, f)| {
                **id != face
                    && f.boundary_corner_pairs().is_ok_and(|pairs| {
                        pairs.iter().any(|&(a, b)| {
                            key([f.vertices[a], f.vertices[b]]) == key([ids[i], ids[j]])
                        })
                    })
            })
            .collect::<Vec<_>>();
        if adjacent.len() != 1 {
            return Err(unsupported(
                "opening rim requires closed cap/bore adjacency",
            ));
        }
        let (&id, f) = adjacent[0];
        if f.vertices.len() != 4 || !f.hole_starts.is_empty() || f.quad_diagonal.is_some() {
            return Err(unsupported(
                "opening rim bore walls must be full planar rectangles",
            ));
        }
        let mut found = vec![];
        for k in [i, j] {
            let candidate = f
                .vertices
                .iter()
                .filter(|q| !ids.contains(q))
                .filter_map(|q| {
                    let d = sub(source.vertices[q], p[k]);
                    let z = -dot(d, n);
                    (z > width as f64 + eps && near(d, n.map(|x| -x * z), eps)).then_some((*q, z))
                })
                .collect::<Vec<_>>();
            if candidate.len() != 1 {
                return Err(unsupported(
                    "opening rim needs perpendicular bore walls deeper than width",
                ));
            }
            let (q, z) = candidate[0];
            if depth.is_some_and(|d: f64| (d - z).abs() > eps) {
                return Err(unsupported("opening rim bore depth must be uniform"));
            }
            depth = Some(z);
            bottoms.insert(ids[k], q);
            found.push(q);
        }
        if found[0] == found[1] {
            return Err(unsupported("collapsed opening rim wall"));
        }
        walls.push(id);
    }
    if walls.iter().collect::<BTreeSet<_>>().len() != 4
        || bottoms.len() != 4
        || ids.iter().any(|v| {
            source
                .faces
                .values()
                .filter(|f| f.vertices.contains(v))
                .count()
                != 3
        })
    {
        return Err(unsupported(
            "opening rim requires an isolated four-wall aperture neighborhood",
        ));
    }
    // The far mouth must remain a genuine cap boundary, not an uncapped sheet.
    let opposite = source
        .faces
        .iter()
        .filter(|(id, f)| {
            **id != face
                && f.hole_names == [hole]
                && f.rings().is_ok_and(|rs| {
                    rs.iter()
                        .skip(1)
                        .any(|r| r.len() == 4 && r.iter().all(|v| bottoms.values().any(|q| q == v)))
                })
        })
        .count();
    if opposite != 1 {
        return Err(unsupported(
            "opening rim needs an opposite cap with the same named rectangular bore",
        ));
    }
    // Other disconnected assets may be open, but the housing component is closed.
    let mut incidence = BTreeMap::<[VertexId; 2], Vec<FaceId>>::new();
    for (&id, f) in &source.faces {
        for (a, b) in f.boundary_corner_pairs()? {
            incidence
                .entry(key([f.vertices[a], f.vertices[b]]))
                .or_default()
                .push(id);
        }
    }
    let mut component = BTreeSet::new();
    let mut pending = vec![face];
    while let Some(id) = pending.pop() {
        if !component.insert(id) {
            continue;
        }
        let f = &source.faces[&id];
        for (a, b) in f.boundary_corner_pairs()? {
            let adjacent = &incidence[&key([f.vertices[a], f.vertices[b]])];
            if adjacent.len() != 2 {
                return Err(unsupported("opening rim housing component must be closed"));
            }
            pending.extend(
                adjacent
                    .iter()
                    .copied()
                    .filter(|other| !component.contains(other)),
            );
        }
    }
    let touched = std::iter::once(face)
        .chain(walls.iter().copied())
        .collect::<BTreeSet<_>>();
    for present in [
        touched
            .iter()
            .filter(|id| source.game_attributes.uv1.contains_key(id))
            .count(),
        touched
            .iter()
            .filter(|id| source.game_attributes.colors.contains_key(id))
            .count(),
    ] {
        if present != 0 && present != 5 {
            return Err(unsupported(
                "opening rim optional channels must cover all five source charts or none",
            ));
        }
    }
    if source
        .edges
        .values()
        .any(|e| e.crease > 0. && e.vertices.iter().any(|v| ids.contains(v)))
    {
        return Err(unsupported(
            "opening rim cannot trim protected crease edges",
        ));
    }
    let mut mesh = source.clone();
    let mut rings = vec![];
    for s in 0..=segments {
        let t = s as f64 / segments as f64;
        let theta = t * std::f64::consts::FRAC_PI_2;
        let (offset, z) = if profile == Profile::Round {
            (
                width as f64 * (1. - theta.sin()),
                width as f64 * (1. - theta.cos()),
            )
        } else {
            (width as f64 * (1. - t), width as f64 * t)
        };
        let mut ring = vec![];
        for i in 0..4 {
            let signs = match i {
                0 => (-1., -1.),
                1 => (1., -1.),
                2 => (1., 1.),
                _ => (-1., 1.),
            };
            let exact: [f64; 3] = std::array::from_fn(|k| {
                p[i][k] as f64 + offset * (signs.0 * u[k] + signs.1 * v[k]) - z * n[k]
            });
            let q = exact.map(|x| x as f32);
            if (0..3)
                .any(|k| !q[k].is_finite() || (q[k] as f64 - exact[k]).abs() > width as f64 * 1e-5)
            {
                return Err(unsupported(
                    "opening rim f32 rounding exceeds 1e-5 of width; use local coordinates or a larger width",
                ));
            }
            ring.push(add_vertex(&mut mesh, q)?);
        }
        rings.push(ring);
    }
    let mut provenance = source
        .faces
        .keys()
        .map(|&f| (f, vec![f]))
        .collect::<BTreeMap<_, _>>();
    for &id in &touched {
        let sf = &source.faces[&id];
        let mut f = sf.clone();
        let mut ws = vec![];
        for (k, v) in f.vertices.iter_mut().enumerate() {
            if let Some(i) = ids.iter().position(|q| q == v) {
                *v = if id == face {
                    rings[0][i]
                } else {
                    rings[segments as usize][i]
                };
                ws.push(weights(source, sf, mesh.vertices[v], 1e-6)?);
            } else {
                ws.push(vec![(k, 1.)]);
            }
        }
        f.corner_uvs = ws
            .iter()
            .map(|w| attribute_transfer::weighted(&sf.corner_uvs, w))
            .collect();
        mesh.faces.insert(id, f);
        attribute_transfer::corners(source, &mut mesh, id, id, &ws);
    }
    let mut rim = vec![];
    let mut distance = 0.;
    for i in 0..4 {
        let j = (i + 1) % 4;
        let length = dot(sub(p[j], p[i]), sub(p[j], p[i])).sqrt() as f32;
        for s in 0..segments as usize {
            let arc = if profile == Profile::Round {
                width * std::f32::consts::FRAC_PI_2
            } else {
                width * 2f32.sqrt()
            };
            let uv = vec![
                [distance + length, arc * s as f32 / segments as f32],
                [distance, arc * s as f32 / segments as f32],
                [distance, arc * (s + 1) as f32 / segments as f32],
                [distance + length, arc * (s + 1) as f32 / segments as f32],
            ];
            let id = add_face(
                &mut mesh,
                vec![rings[s][j], rings[s][i], rings[s + 1][i], rings[s + 1][j]],
                uv.clone(),
                cap.material,
            )?;
            mesh.faces.get_mut(&id).unwrap().shading = cap.shading;
            if source.game_attributes.uv1.contains_key(&face) {
                mesh.game_attributes.uv1.insert(id, uv);
            }
            if let Some(c) = source.game_attributes.colors.get(&face) {
                mesh.game_attributes
                    .colors
                    .insert(id, vec![c[4 + j], c[4 + i], c[4 + i], c[4 + j]]);
            }
            provenance.insert(id, vec![face, walls[i]]);
            rim.push(id);
        }
        distance += length;
    }
    prune(&mut mesh);
    rebuild_edges(&mut mesh)?;
    // Existing bore-edge seam policy follows the shortened descendant.
    for old in source.edges.values() {
        let mut pair = old.vertices;
        let mut changed = false;
        for v in &mut pair {
            if let Some(i) = ids.iter().position(|q| q == v) {
                *v = rings[segments as usize][i];
                changed = true;
            }
        }
        if changed
            && old
                .vertices
                .iter()
                .any(|v| bottoms.values().any(|q| q == v))
        {
            if let Some(edge) = mesh
                .edges
                .values_mut()
                .find(|e| key(e.vertices) == key(pair))
            {
                edge.seam = old.seam;
                edge.crease = old.crease;
            }
        }
    }
    let rim_vertices = rings.iter().flatten().copied().collect::<BTreeSet<_>>();
    for e in mesh.edges.values_mut() {
        if e.vertices.iter().all(|v| rim_vertices.contains(v)) {
            e.seam = true;
        }
    }
    let modified = touched.into_iter().collect::<Vec<_>>();
    let mut all = modified.clone();
    all.extend(&rim);
    detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([
            ("faces".into(), all),
            ("modified_faces".into(), modified),
            ("rim_faces".into(), rim),
        ]),
        provenance,
    )
}
