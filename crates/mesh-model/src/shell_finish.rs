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
    finish_internal(source, faces, params, None, false)
}
/// Preserve logical holed front faces and classify every wholly exposed named
/// hole independently. Repeated names group complete loops across source faces.
/// `other_rims` is the complement; no planar outside/inside inference is used.
pub fn finish_holed_sheet(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &ShellParams,
) -> Result<ShellResult, ModelError> {
    finish_internal(source, faces, params, None, true)
}
fn holed_position(
    p: [f32; 3],
    n: [f64; 3],
    inward: [f64; 3],
    depth: f64,
    inset: f64,
) -> Result<([f32; 3], [f64; 3]), ModelError> {
    let mut represented = position(p, n, inward, depth, inset)?;
    let intended = std::array::from_fn(|k| p[k] as f64 - n[k] * depth + inward[k] * inset);
    for k in 0..3 {
        if intended[k] == f64::from(p[k]) && represented[k] == p[k] {
            represented[k] = p[k];
        }
    }
    Ok((represented, intended))
}
fn difference(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}
/// Same straight-rim topology with explicitly supplied per-vertex inward frames.
/// Used by fitted panels so both skins follow target contact normals.
pub(crate) fn finish_with_normals(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &ShellParams,
    normals: &BTreeMap<VertexId, [f64; 3]>,
) -> Result<ShellResult, ModelError> {
    finish_internal(source, faces, params, Some(normals), false)
}
fn finish_internal(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &ShellParams,
    supplied_normals: Option<&BTreeMap<VertexId, [f64; 3]>>,
    preserve_holes: bool,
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
    let mut face_normals = BTreeMap::new();
    for &id in faces {
        let f = &source.faces[&id];
        if !preserve_holes && !f.hole_starts.is_empty() {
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
        if preserve_holes {
            face_normals.insert(id, n);
        }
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
    let mut named_edges = BTreeMap::<[VertexId; 2], &str>::new();
    if preserve_holes {
        for &id in faces {
            let f = &source.faces[&id];
            for (ring, range) in f.ring_ranges()?.iter().enumerate().skip(1) {
                let name = f.hole_names[ring - 1].as_str();
                for i in range.clone() {
                    let j = if i + 1 == range.end {
                        range.start
                    } else {
                        i + 1
                    };
                    let (a, b) = (f.vertices[i], f.vertices[j]);
                    let pair = key([a, b]);
                    if incidence[&pair].as_slice() != [(id, i, j)]
                        || next.get(&a) != Some(&b)
                        || previous.get(&b) != Some(&a)
                    {
                        return Err(unsupported(
                            "shell_holed_sheet requires every declared named-hole edge to remain wholly exposed",
                        ));
                    }
                    if named_edges
                        .insert(pair, name)
                        .is_some_and(|old| old != name)
                    {
                        return Err(unsupported(
                            "shell_holed_sheet named-hole edge labels are ambiguous",
                        ));
                    }
                }
            }
        }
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
    let mut intended_positions = BTreeMap::new();
    for &v in &vs {
        let dir = inward.get(&v).copied().unwrap_or([0.; 3]);
        let front = if preserve_holes {
            let (q, intended) = holed_position(source.vertices[&v], normals[&v], dir, 0., w)?;
            intended_positions.insert(v, intended);
            q
        } else {
            position(source.vertices[&v], normals[&v], dir, 0., w)?
        };
        mesh.vertices.insert(v, front);
        let (q, intended) = if preserve_holes {
            let (q, intended) = holed_position(source.vertices[&v], normals[&v], dir, t, w)?;
            (q, Some(intended))
        } else {
            (position(source.vertices[&v], normals[&v], dir, t, w)?, None)
        };
        let b = add_vertex(&mut mesh, q)?;
        if let Some(intended) = intended {
            intended_positions.insert(b, intended);
        }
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
        let order = if preserve_holes {
            f.ring_ranges()?
                .iter()
                .flat_map(|r| r.clone().rev())
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        if preserve_holes {
            f.vertices = order
                .iter()
                .map(|&i| backmap[&source.faces[&id].vertices[i]])
                .collect();
            f.corner_uvs = order
                .iter()
                .map(|&i| source.faces[&id].corner_uvs[i])
                .collect();
        } else {
            f.vertices = f.vertices.iter().rev().map(|v| backmap[v]).collect();
            f.corner_uvs.reverse();
        }
        f.quad_diagonal = f.quad_diagonal.map(|d| match d {
            QuadDiagonal::ZeroTwo => QuadDiagonal::OneThree,
            QuadDiagonal::OneThree => QuadDiagonal::ZeroTwo,
        });
        let child = FaceId(alloc(&mut mesh)?);
        mesh.faces.insert(child, f);
        if preserve_holes {
            if let Some(values) = source.game_attributes.uv1.get(&id) {
                mesh.game_attributes
                    .uv1
                    .insert(child, order.iter().map(|&i| values[i]).collect());
            }
            if let Some(values) = source.game_attributes.colors.get(&id) {
                mesh.game_attributes
                    .colors
                    .insert(child, order.iter().map(|&i| values[i]).collect());
            }
        } else {
            let n = source.faces[&id].vertices.len();
            crate::attribute_transfer::corners(
                source,
                &mut mesh,
                id,
                child,
                &(0..n).rev().map(|i| vec![(i, 1.)]).collect::<Vec<_>>(),
            );
        }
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
            let (q, intended) = if preserve_holes {
                let (q, intended) =
                    holed_position(source.vertices[&v], normals[&v], inward[&v], depth, inset)?;
                (q, Some(intended))
            } else {
                (
                    position(source.vertices[&v], normals[&v], inward[&v], depth, inset)?,
                    None,
                )
            };
            let id = add_vertex(&mut mesh, q)?;
            if let Some(intended) = intended {
                intended_positions.insert(id, intended);
            }
            ring.insert(v, id);
        }
        rings.push(ring);
    }
    rings.push(next.keys().map(|&v| (v, backmap[&v])).collect());
    let mut rim = vec![];
    let mut hole_rims = Vec::new();
    let mut other_rims = Vec::new();
    let mut by_name = BTreeMap::<&str, Vec<FaceId>>::new();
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
            if preserve_holes {
                if let Some(values) = source.game_attributes.colors.get(&parent) {
                    mesh.game_attributes
                        .colors
                        .insert(child, vec![values[j], values[i], values[i], values[j]]);
                }
            } else {
                crate::attribute_transfer::corners(
                    source,
                    &mut mesh,
                    parent,
                    child,
                    &[vec![(j, 1.)], vec![(i, 1.)], vec![(i, 1.)], vec![(j, 1.)]],
                );
            }
            if source.game_attributes.uv1.contains_key(&parent) {
                mesh.game_attributes
                    .uv1
                    .insert(child, mesh.faces[&child].corner_uvs.clone());
            }
            provenance.insert(child, vec![parent]);
            rim.push(child);
            if preserve_holes {
                if let Some(&name) = named_edges.get(&key([a, b])) {
                    hole_rims.push(child);
                    by_name.entry(name).or_default().push(child);
                } else {
                    other_rims.push(child);
                }
            }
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
                if preserve_holes {
                    let intended =
                        ids.map(|v| intended_positions[&if map { backmap[&v] } else { v }]);
                    let n = cross(
                        difference(intended[1], intended[0]),
                        difference(intended[2], intended[0]),
                    );
                    if dot(old, n) <= dot(old, old) * 1e-8 {
                        return Err(unsupported(
                            "shell intended thickness or rim width collapses or reverses a source triangle",
                        ));
                    }
                }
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
    if preserve_holes {
        for (slot, &id) in faces.iter().enumerate() {
            let expected = face_triangles(source, &source.faces[&id])?.len();
            for (target, sign) in [(id, 1.), (back[slot], -1.)] {
                let f = &mesh.faces[&target];
                let actual = face_triangles(&mesh, f)?;
                if actual.len() != expected {
                    return Err(unsupported(
                        "shell_holed_sheet physical front/back triangle count changed",
                    ));
                }
                for t in actual {
                    let q = t.map(|i| mesh.vertices[&f.vertices[i]]);
                    let n = cross(sub(q[1], q[0]), sub(q[2], q[0]));
                    if sign * dot(face_normals[&id], n) <= 0. {
                        return Err(unsupported(
                            "shell_holed_sheet physical front/back winding is unresolved",
                        ));
                    }
                }
            }
        }
        for id in &rim {
            let f = &mesh.faces[id];
            for t in face_triangles(&mesh, f)? {
                let ids = t.map(|i| f.vertices[i]);
                let intended = ids.map(|v| intended_positions[&v]);
                let actual = ids.map(|v| mesh.vertices[&v]);
                let a = cross(
                    difference(intended[1], intended[0]),
                    difference(intended[2], intended[0]),
                );
                let b = cross(sub(actual[1], actual[0]), sub(actual[2], actual[0]));
                if dot(a, b) <= dot(a, a) * 1e-8 {
                    return Err(unsupported(
                        "shell_holed_sheet intended rim facet collapses or reverses under rounding",
                    ));
                }
            }
        }
    }
    validate(&mesh)?;
    if preserve_holes {
        // A rounded skin can clear an obstacle that intersects the intended
        // offset. Bound the contact check using the same published topology
        // and the unrounded positions on both skins and every rim layer.
        spatial::reject_intersections_with_positions(&mesh, &intended_positions)?;
    }
    let mut roles = BTreeMap::from([
        ("front".into(), faces.to_vec()),
        ("back".into(), back),
        ("rim".into(), rim),
        ("faces".into(), shellfaces),
    ]);
    if preserve_holes {
        roles.insert("hole_rims".into(), hole_rims);
        roles.insert("other_rims".into(), other_rims);
        roles.insert(
            "untouched".into(),
            source
                .faces
                .keys()
                .filter(|id| !selected.contains(id))
                .copied()
                .collect(),
        );
        for (name, ids) in by_name {
            roles.insert(format!("hole_rims.{name}"), ids);
        }
    }
    Ok(ShellResult {
        mesh,
        roles,
        provenance,
    })
}
