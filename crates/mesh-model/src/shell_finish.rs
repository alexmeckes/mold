//! Bounded thickening of complete open sheet components, with profiled boundary rims.
//!
//! Front IDs and corner channels survive. Backs reverse source charts and diagonals.
//! Generated rim UV0 charts use boundary-edge length by profile arclength; UV1 uses
//! that chart only where its owning source face has UV1. Colors duplicate the
//! owning edge's two corners, preserving discontinuities. Rim edges are seams.
//! Thickness follows averaged source face normals. Profile widths are at most
//! half the thickness; triangle reversal, collapse, and intersections reject the
//! entire result. This is a sheet-shell constructor, not an arbitrary edge bevel.
use super::*;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum RimProfile {
    Straight,
    Chamfer { width: f32 },
    Round { width: f32, segments: u32 },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShellParams {
    pub thickness: f32,
    pub material: u32,
    pub rim: RimProfile,
}
pub struct ShellResult {
    pub mesh: PolyMesh,
    pub roles: BTreeMap<String, Vec<FaceId>>,
    pub provenance: BTreeMap<FaceId, Vec<FaceId>>,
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
fn unit(a: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let l = dot(a, a).sqrt();
    if !l.is_finite() || l < 1e-12 {
        return Err(unsupported("degenerate shell direction"));
    }
    Ok(a.map(|x| x / l))
}
fn position(
    p: [f32; 3],
    n: [f64; 3],
    inward: [f64; 3],
    depth: f64,
    inset: f64,
) -> Result<[f32; 3], ModelError> {
    let q = std::array::from_fn(|k| (p[k] as f64 - n[k] * depth + inward[k] * inset) as f32);
    if q.iter().any(|x| !x.is_finite()) {
        return Err(invalid("shell position exceeds f32 range"));
    }
    Ok(q)
}
pub fn finish(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &ShellParams,
) -> Result<ShellResult, ModelError> {
    finish_internal(source, faces, params, None)
}
/// Same straight-rim topology with explicitly supplied per-vertex inward frames.
/// Used by fitted panels so both skins follow target contact normals.
pub(crate) fn finish_with_normals(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &ShellParams,
    normals: &BTreeMap<VertexId, [f64; 3]>,
) -> Result<ShellResult, ModelError> {
    finish_internal(source, faces, params, Some(normals))
}
fn finish_internal(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &ShellParams,
    supplied_normals: Option<&BTreeMap<VertexId, [f64; 3]>>,
) -> Result<ShellResult, ModelError> {
    validate(source)?;
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    if selected.is_empty()
        || selected.len() != faces.len()
        || faces.len() > 8192
        || faces.iter().any(|f| !source.faces.contains_key(f))
    {
        return Err(unsupported("shell requires 1..8192 unique existing faces"));
    }
    let t = params.thickness as f64;
    if !t.is_finite() || t <= 0. {
        return Err(invalid("positive finite shell thickness required"));
    }
    let (w, segments, round) = match params.rim {
        RimProfile::Straight => (0., 0, false),
        RimProfile::Chamfer { width } => (width as f64, 1, false),
        RimProfile::Round { width, segments } => (width as f64, segments, true),
    };
    if !w.is_finite()
        || w < 0.
        || (!matches!(params.rim, RimProfile::Straight)
            && (w <= 0. || w > t / 2. || !(1..=16).contains(&segments)))
    {
        return Err(unsupported(
            "rim width must be positive and at most half thickness; segments 1..16",
        ));
    }
    let vs = faces
        .iter()
        .flat_map(|f| source.faces[f].vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    if source
        .faces
        .iter()
        .any(|(id, f)| !selected.contains(id) && f.vertices.iter().any(|v| vs.contains(v)))
    {
        return Err(unsupported("shell requires complete selected components"));
    }
    let mut incidence = BTreeMap::<[VertexId; 2], Vec<(FaceId, usize, usize)>>::new();
    let mut normals = BTreeMap::<VertexId, [f64; 3]>::new();
    for &id in faces {
        let f = &source.faces[&id];
        if !f.hole_starts.is_empty() {
            return Err(unsupported(
                "shell requires faces without polygon holes; triangulate holes first",
            ));
        }
        let mut n = [0.; 3];
        for tri in face_triangles(source, f)? {
            let a = source.vertices[&f.vertices[tri[0]]];
            let c = cross(
                sub(source.vertices[&f.vertices[tri[1]]], a),
                sub(source.vertices[&f.vertices[tri[2]]], a),
            );
            for k in 0..3 {
                n[k] += c[k];
            }
        }
        let n = unit(n)?;
        for &v in &f.vertices {
            let sum = normals.entry(v).or_default();
            for k in 0..3 {
                sum[k] += n[k];
            }
        }
        for (i, j) in f.boundary_corner_pairs()? {
            incidence
                .entry(key([f.vertices[i], f.vertices[j]]))
                .or_default()
                .push((id, i, j));
        }
    }
    for (&v, n) in normals.iter_mut() {
        *n = unit(match supplied_normals {
            Some(map) => *map
                .get(&v)
                .ok_or_else(|| invalid("missing supplied shell normal"))?,
            None => *n,
        })?;
    }
    let mut adjacency = faces
        .iter()
        .map(|&f| (f, Vec::new()))
        .collect::<BTreeMap<_, _>>();
    let mut open = BTreeSet::new();
    for entries in incidence.values() {
        match entries.as_slice() {
            [(f, _, _)] => {
                open.insert(*f);
            }
            [(a, _, _), (b, _, _)] => {
                adjacency.get_mut(a).unwrap().push(*b);
                adjacency.get_mut(b).unwrap().push(*a);
            }
            _ => return Err(unsupported("nonmanifold shell sheet")),
        }
    }
    let mut seen = BTreeSet::new();
    for &start in faces {
        if seen.contains(&start) {
            continue;
        }
        let mut stack = vec![start];
        let mut has_boundary = false;
        while let Some(f) = stack.pop() {
            if !seen.insert(f) {
                continue;
            }
            has_boundary |= open.contains(&f);
            stack.extend(adjacency[&f].iter().copied());
        }
        if !has_boundary {
            return Err(unsupported("every selected shell component must be open"));
        }
    }
    let mut next = BTreeMap::new();
    let mut previous = BTreeMap::new();
    let mut boundary = vec![];
    for entries in incidence.values() {
        if entries.len() > 2 {
            return Err(unsupported("nonmanifold shell sheet"));
        }
        if entries.len() == 2 {
            let (f, i, j) = entries[0];
            let (g, k, l) = entries[1];
            if source.faces[&f].vertices[i] != source.faces[&g].vertices[l]
                || source.faces[&f].vertices[j] != source.faces[&g].vertices[k]
            {
                return Err(unsupported("inconsistent shell orientation"));
            }
        } else {
            let (f, i, j) = entries[0];
            let (a, b) = (source.faces[&f].vertices[i], source.faces[&f].vertices[j]);
            if next.insert(a, b).is_some() || previous.insert(b, a).is_some() {
                return Err(unsupported("branched shell boundary"));
            }
            boundary.push((f, i, j));
        }
    }
    if boundary.is_empty() || next.keys().any(|v| !previous.contains_key(v)) {
        return Err(unsupported("shell needs closed boundary loops"));
    }
    let mut inward = BTreeMap::new();
    if w > 0. {
        for (&v, &b) in &next {
            let a = previous[&v];
            let e0 = unit(sub(source.vertices[&v], source.vertices[&a]))?;
            let e1 = unit(sub(source.vertices[&b], source.vertices[&v]))?;
            let l0 = cross(normals[&v], e0);
            let l1 = cross(normals[&v], e1);
            let bis = unit(std::array::from_fn(|k| l0[k] + l1[k]))?;
            let d = dot(bis, l1);
            if d < 0.15 {
                return Err(unsupported("shell rim miter too acute"));
            }
            let dir = bis.map(|x| x / d);
            inward.insert(v, dir);
        }
    }
    let mut mesh = source.clone();
    let mut backmap = BTreeMap::new();
    for &v in &vs {
        let dir = inward.get(&v).copied().unwrap_or([0.; 3]);
        mesh.vertices
            .insert(v, position(source.vertices[&v], normals[&v], dir, 0., w)?);
        let b = add_vertex(
            &mut mesh,
            position(source.vertices[&v], normals[&v], dir, t, w)?,
        )?;
        backmap.insert(v, b);
    }
    let mut back = vec![];
    let mut provenance = BTreeMap::new();
    for &id in faces {
        provenance.insert(id, vec![id]);
        let mut f = source.faces[&id].clone();
        if f.vertices.len() == 4 && f.quad_diagonal.is_none() {
            let tris = face_triangles(source, &f)?;
            let zero_two = tris.iter().all(|t| t.contains(&0) && t.contains(&2));
            f.quad_diagonal = Some(if zero_two {
                QuadDiagonal::ZeroTwo
            } else {
                QuadDiagonal::OneThree
            });
        }
        f.vertices = f.vertices.iter().rev().map(|v| backmap[v]).collect();
        f.corner_uvs.reverse();
        f.quad_diagonal = f.quad_diagonal.map(|d| match d {
            QuadDiagonal::ZeroTwo => QuadDiagonal::OneThree,
            QuadDiagonal::OneThree => QuadDiagonal::ZeroTwo,
        });
        let child = FaceId(alloc(&mut mesh)?);
        mesh.faces.insert(child, f);
        let n = source.faces[&id].vertices.len();
        crate::attribute_transfer::corners(
            source,
            &mut mesh,
            id,
            child,
            &(0..n).rev().map(|i| vec![(i, 1.)]).collect::<Vec<_>>(),
        );
        provenance.insert(child, vec![id]);
        back.push(child);
    }
    let mut profile = vec![(0., w)];
    if w > 0. {
        if round {
            for i in 1..=segments {
                let a = std::f64::consts::FRAC_PI_2 * i as f64 / segments as f64;
                profile.push((w * (1. - a.cos()), w * (1. - a.sin())));
            }
        } else {
            profile.push((w, 0.));
        }
        if t > 2. * w {
            profile.push((t - w, 0.));
        }
        if round {
            for i in 1..segments {
                let a = std::f64::consts::FRAC_PI_2 * i as f64 / segments as f64;
                profile.push((t - w + w * a.sin(), w * (1. - a.cos())));
            }
        }
    }
    profile.push((t, w));
    if mesh.faces.len() + boundary.len() * (profile.len() - 1) > 100_000
        || mesh.vertices.len() + next.len() * (profile.len() - 2) > 100_000
    {
        return Err(unsupported("shell output exceeds 100000 entity budget"));
    }
    let mut rings = vec![next.keys().map(|&v| (v, v)).collect::<BTreeMap<_, _>>()];
    for &(depth, inset) in profile.iter().skip(1).take(profile.len() - 2) {
        let mut ring = BTreeMap::new();
        for &v in next.keys() {
            ring.insert(
                v,
                add_vertex(
                    &mut mesh,
                    position(source.vertices[&v], normals[&v], inward[&v], depth, inset)?,
                )?,
            );
        }
        rings.push(ring);
    }
    rings.push(next.keys().map(|&v| (v, backmap[&v])).collect());
    let mut rim = vec![];
    let mut arc = 0.;
    for (strip, pair) in rings.windows(2).enumerate() {
        let ds = profile[strip + 1].0 - profile[strip].0;
        let di = profile[strip + 1].1 - profile[strip].1;
        let end = arc + (ds * ds + di * di).sqrt();
        for &(parent, i, j) in &boundary {
            let sf = &source.faces[&parent];
            let (a, b) = (sf.vertices[i], sf.vertices[j]);
            let edge = sub(source.vertices[&b], source.vertices[&a]);
            let len = dot(edge, edge).sqrt() as f32;
            let uv = vec![
                [0., arc as f32],
                [len, arc as f32],
                [len, end as f32],
                [0., end as f32],
            ];
            let child = add_face(
                &mut mesh,
                vec![pair[0][&b], pair[0][&a], pair[1][&a], pair[1][&b]],
                uv,
                params.material,
            )?;
            mesh.faces.get_mut(&child).unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
            crate::attribute_transfer::corners(
                source,
                &mut mesh,
                parent,
                child,
                &[vec![(j, 1.)], vec![(i, 1.)], vec![(i, 1.)], vec![(j, 1.)]],
            );
            if source.game_attributes.uv1.contains_key(&parent) {
                mesh.game_attributes
                    .uv1
                    .insert(child, mesh.faces[&child].corner_uvs.clone());
            }
            provenance.insert(child, vec![parent]);
            rim.push(child);
        }
        arc = end;
    }
    rebuild_edges(&mut mesh)?;
    let rimset = rim.iter().copied().collect::<BTreeSet<_>>();
    for e in mesh.edges.values_mut() {
        if mesh.faces.iter().any(|(id, f)| {
            rimset.contains(id)
                && f.vertices.contains(&e.vertices[0])
                && f.vertices.contains(&e.vertices[1])
        }) {
            e.seam = true;
        }
    }
    for e in source.edges.values() {
        if e.vertices.iter().all(|v| vs.contains(v)) {
            let pair = key(e.vertices.map(|v| backmap[&v]));
            if let Some(back) = mesh.edges.values_mut().find(|e| key(e.vertices) == pair) {
                back.seam |= e.seam;
                back.crease = e.crease;
            }
        }
    }
    let shellfaces = faces
        .iter()
        .copied()
        .chain(back.iter().copied())
        .chain(rim.iter().copied())
        .collect::<Vec<_>>();
    let mut counts = BTreeMap::<[VertexId; 2], usize>::new();
    for id in &shellfaces {
        let f = &mesh.faces[id];
        for (i, j) in f.boundary_corner_pairs()? {
            *counts
                .entry(key([f.vertices[i], f.vertices[j]]))
                .or_default() += 1;
        }
    }
    if counts.values().any(|&n| n != 2) {
        return Err(invalid("shell failed closed-edge verification"));
    }
    for &id in faces {
        let f = &source.faces[&id];
        for tri in face_triangles(source, f)? {
            let ids = tri.map(|i| f.vertices[i]);
            let old = cross(
                sub(source.vertices[&ids[1]], source.vertices[&ids[0]]),
                sub(source.vertices[&ids[2]], source.vertices[&ids[0]]),
            );
            for map in [false, true] {
                let q = ids.map(|v| {
                    if map {
                        mesh.vertices[&backmap[&v]]
                    } else {
                        mesh.vertices[&v]
                    }
                });
                let new = cross(sub(q[1], q[0]), sub(q[2], q[0]));
                if dot(old, new) <= dot(old, old) * 1e-8 {
                    return Err(unsupported(
                        "shell thickness or rim width collapses or reverses a source triangle",
                    ));
                }
            }
        }
    }
    if w > 0. {
        for &id in faces {
            let f = mesh.faces.get_mut(&id).unwrap();
            if f.vertices.len() == 4 && f.quad_diagonal.is_none() {
                let tris = face_triangles(source, &source.faces[&id])?;
                f.quad_diagonal = Some(if tris.iter().all(|t| t.contains(&0) && t.contains(&2)) {
                    QuadDiagonal::ZeroTwo
                } else {
                    QuadDiagonal::OneThree
                });
            }
        }
    }
    validate(&mesh)?;
    let roles = BTreeMap::from([
        ("front".into(), faces.to_vec()),
        ("back".into(), back),
        ("rim".into(), rim),
        ("faces".into(), shellfaces),
    ]);
    Ok(ShellResult {
        mesh,
        roles,
        provenance,
    })
}
