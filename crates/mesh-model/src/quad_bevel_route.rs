//! Local all-quad patches on bounded, nonbranching quad-cage routes.
pub use super::quad_bevel_route_controls::{Ending, Params};
use super::*;
use quad_chain_bevel::{add_checked_face, sampled, source_normal};
use quad_corner_bevel::{Sample, blend, sample};

struct Corner {
    owners: Vec<FaceId>,
    radial: Vec<VertexId>,
    samples: Vec<Sample>,
    inner: usize,
}
fn norm(p: [f64; 3]) -> f64 {
    dot(p, p).sqrt()
}
fn point(
    mesh: &mut PolyMesh,
    targets: &mut BTreeMap<VertexId, [f64; 3]>,
    p: [f64; 3],
    scale: f64,
) -> Result<VertexId, ModelError> {
    let id = add_vertex(mesh, boundary_extrude::represented(p, scale)?)?;
    targets.insert(id, p);
    Ok(id)
}
fn cells(a: &[usize], b: &[usize], s: usize) -> Vec<Vec<(usize, usize)>> {
    if a == b {
        return a
            .windows(2)
            .map(|p| vec![(0, p[0]), (0, p[1]), (1, p[1]), (1, p[0])])
            .collect();
    }
    let (small, large, x, y, rev) = if a.len() < b.len() {
        (a, b, 0, 1, false)
    } else {
        (b, a, 1, 0, true)
    };
    let mut out = vec![];
    if small.len() == 1 {
        out.push(vec![
            (x, s / 2),
            (y, large[2]),
            (y, large[1]),
            (y, large[0]),
        ]);
    } else {
        let pivot = small.iter().position(|j| *j == s / 2).unwrap();
        let upper = large.iter().position(|j| *j == s / 2).unwrap();
        for t in 0..small.len() - 1 {
            let u = if t < pivot { t } else { t + 2 };
            out.push(vec![
                (x, small[t]),
                (x, small[t + 1]),
                (y, large[u + 1]),
                (y, large[u]),
            ]);
        }
        out.push(vec![
            (x, s / 2),
            (y, large[upper + 1]),
            (y, s / 2),
            (y, large[upper - 1]),
        ]);
    }
    if rev {
        for q in &mut out {
            q.reverse();
        }
    }
    out
}

pub fn build(
    source: &PolyMesh,
    edges: &[EdgeId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    if source.edges.len() > 32768 {
        return Err(unsupported("quad route source edge budget exceeded"));
    }
    boundary_extrude::source_budget(source)?;
    let (row, closed) = quad_chain_bevel::ordered(source, edges)?;
    let controls = quad_bevel_route_controls::resolve(source, &row, closed, params)?;
    let n = row.len();
    let m = edges.len();
    let s = params.profile.len();
    if params.profile.first() != Some(&[1., 0.])
        || params.profile.last() != Some(&[0., 1.])
        || params
            .profile
            .iter()
            .any(|p| p.iter().any(|x| !x.is_finite() || *x < 0.) || p[0] + p[1] > 1.)
        || params
            .profile
            .windows(2)
            .any(|p| p[0][0] <= p[1][0] || p[0][1] >= p[1][1])
        || params.profile[1..s - 1].iter().any(|p| p[0] + p[1] >= 1.)
    {
        return Err(invalid(
            "quad route needs strictly progressing convex profile weights and strictly interior intermediate samples",
        ));
    }
    let row_set = row.iter().copied().collect::<BTreeSet<_>>();
    let mut corners = BTreeMap::new();
    for i in 0..n {
        if !closed && (i == 0 || i + 1 == n) {
            continue;
        }
        let center = row[i];
        let prev = row[(i + n - 1) % n];
        let next = row[(i + 1) % n];
        let incident = source
            .faces
            .iter()
            .filter_map(|(&id, f)| f.vertices.contains(&center).then_some(id))
            .collect::<Vec<_>>();
        if incident.len() != 4
            || source
                .edges
                .values()
                .filter(|e| e.vertices.contains(&center))
                .count()
                != 4
        {
            return Err(unsupported(
                "quad route interiors require complete valence-four quad stars",
            ));
        }
        let mut quadrants = BTreeMap::new();
        for &owner in &incident {
            let f = &source.faces[&owner];
            if f.vertices.len() != 4 || !f.hole_starts.is_empty() {
                return Err(unsupported("quad route requires quad collars"));
            }
            let k = f.vertices.iter().position(|v| *v == center).unwrap();
            quadrants.insert(
                f.vertices[(k + 1) % 4],
                (owner, f.vertices[(k + 2) % 4], f.vertices[(k + 3) % 4]),
            );
        }
        let Some((&first, _)) = quadrants
            .iter()
            .find(|(a, (_, _, b))| [prev, next].contains(a) && [prev, next].contains(b))
        else {
            continue;
        };
        let mut radial = vec![first];
        let mut owners = vec![];
        let mut outer = vec![];
        for k in 0..4 {
            let &(o, v, r) = quadrants
                .get(&radial[k])
                .ok_or_else(|| unsupported("quad route corner star orientation"))?;
            owners.push(o);
            outer.push(v);
            radial.push(r);
        }
        if radial[4] != radial[0]
            || radial[..4]
                .iter()
                .chain(&outer)
                .copied()
                .collect::<BTreeSet<_>>()
                .len()
                != 8
        {
            return Err(unsupported("quad route needs simple corner stars"));
        }
        radial.pop();
        let inner = if prev == radial[0] { s - 1 } else { 0 };
        if controls.active_samples[i].len() != s || (!closed && (i < 2 || i + 2 >= n)) {
            return Err(unsupported(
                "quad route corners require full profiles and two edges before an endpoint",
            ));
        }
        let samples = owners
            .iter()
            .map(|&o| sample(source, o, center, controls.widths[i]))
            .collect::<Result<Vec<_>, _>>()?;
        corners.insert(
            i,
            Corner {
                owners,
                radial,
                samples,
                inner,
            },
        );
    }
    if corners.len() > 16 {
        return Err(unsupported("quad route supports at most sixteen corners"));
    }
    if !corners.is_empty() && (params.pole_offset > 1 || s == 3 && params.pole_offset != 0) {
        return Err(invalid(
            "quad route pole_offset must be zero or one; three-sample patches require zero",
        ));
    }
    if !corners.is_empty() && s == 3 && params.corner_support.is_empty() && params.corner_bias != 0.
    {
        return Err(invalid(
            "quad route three-sample corner_bias requires support rings",
        ));
    }
    if corners.is_empty()
        && (!params.corner_support.is_empty()
            || params.corner_bias != 0.
            || params.pole_offset != 0)
    {
        return Err(invalid(
            "quad route corner controls require at least one corner",
        ));
    }
    for &i in corners.keys() {
        if controls.start_poles.iter().any(|p| i == p + 1)
            || controls.end_poles.iter().any(|p| i == n - 2 - p)
        {
            return Err(unsupported(
                "quad route corners must be separated from progressive pole pairs",
            ));
        }
    }
    let corner_indices = corners.keys().copied().collect::<Vec<_>>();
    for (a, &i) in corner_indices.iter().enumerate() {
        for &j in &corner_indices[a + 1..] {
            let d = i.abs_diff(j);
            if d < 3
                || closed && n - d < 3
                || corners[&i]
                    .owners
                    .iter()
                    .any(|o| corners[&j].owners.contains(o))
            {
                return Err(unsupported(
                    "quad route corner neighborhoods must not overlap and need three selected edges between corners",
                ));
            }
        }
    }
    let extra = corners.len() * (2 * (s - 1) * (params.corner_support.len() + 1) + 1);
    if source.edges.len() > 32768
        || source.vertices.len().saturating_add(n * s + extra) > 16384
        || source.faces.len().saturating_add(m * (s + 2) + extra) > 4096
    {
        return Err(unsupported(
            "quad route source/output resource bounds exceeded",
        ));
    }
    let mut collar = BTreeSet::new();
    let mut sides = vec![];
    let mut rails = vec![[[row[0]; 2]; 2]; m];
    for i in 0..m {
        let a = row[i];
        let b = row[(i + 1) % n];
        let mut owners = [None; 2];
        for (&o, f) in &source.faces {
            for (j, k) in f.boundary_corner_pairs()? {
                if key([f.vertices[j], f.vertices[k]]) != key([a, b]) {
                    continue;
                }
                if f.vertices.len() != 4 || !f.hole_starts.is_empty() {
                    return Err(unsupported("quad route needs two quad owners per edge"));
                }
                let side = usize::from(f.vertices[j] != a);
                if owners[side].replace(o).is_some() {
                    return Err(unsupported("quad route nonmanifold collar"));
                }
                rails[i][side] = if side == 0 {
                    [f.vertices[(j + 3) % 4], f.vertices[(j + 2) % 4]]
                } else {
                    [f.vertices[(j + 2) % 4], f.vertices[(j + 3) % 4]]
                };
                collar.insert(o);
            }
        }
        let [Some(a), Some(b)] = owners else {
            return Err(unsupported("quad route requires interior edges"));
        };
        sides.push([a, b]);
    }
    for c in corners.values() {
        collar.extend(&c.owners);
    }
    for i in 0..n {
        if corners.contains_key(&i) || !closed && (i == 0 || i + 1 == n) {
            continue;
        }
        let before = (i + m - 1) % m;
        let after = i % m;
        for (before, after) in rails[before].iter().zip(&rails[after]) {
            if before[1] != after[0] || row_set.contains(&after[0]) {
                return Err(unsupported("quad route inconsistent transverse rails"));
            }
        }
    }
    let mut counts = BTreeMap::new();
    for owners in &sides {
        for o in owners {
            *counts.entry(*o).or_insert(0usize) += 1;
        }
    }
    if counts
        .iter()
        .any(|(o, k)| *k > 1 && (*k != 2 || !corners.values().any(|c| c.owners[0] == *o)))
    {
        return Err(unsupported("quad route collar overlaps away from a corner"));
    }
    for &v in &row {
        if !closed && (v == row[0] || v == row[n - 1]) {
            continue;
        }
        if source
            .faces
            .iter()
            .any(|(o, f)| f.vertices.contains(&v) && !collar.contains(o))
        {
            return Err(unsupported("quad route would move outside attachments"));
        }
    }
    let base = &source.faces[collar.first().unwrap()];
    let has_uv1 = source
        .game_attributes
        .uv1
        .contains_key(collar.first().unwrap());
    let has_color = source
        .game_attributes
        .colors
        .contains_key(collar.first().unwrap());
    let mut shared = BTreeMap::new();
    for &o in &collar {
        let f = &source.faces[&o];
        if f.material != base.material
            || f.shading != base.shading
            || source.game_attributes.uv1.contains_key(&o) != has_uv1
            || source.game_attributes.colors.contains_key(&o) != has_color
        {
            return Err(unsupported(
                "quad route needs uniform materials shading and attribute channel presence",
            ));
        }
        if let Some(colors) = source.game_attributes.colors.get(&o) {
            for (&v, &c) in f.vertices.iter().zip(colors) {
                if shared.insert(v, c).is_some_and(|old| old != c) {
                    return Err(unsupported("quad route rejects conflicting shared colors"));
                }
            }
        }
    }
    for e in edges {
        if source.edges[e].seam || source.edges[e].crease != 0. {
            return Err(unsupported("quad route rejects selected seams and creases"));
        }
    }
    let mut mesh = source.clone();
    for o in &collar {
        mesh.faces.remove(o);
        mesh.game_attributes.uv1.remove(o);
        mesh.game_attributes.colors.remove(o);
    }
    let mut targets = BTreeMap::new();
    let mut colors = BTreeMap::new();
    // Two sections at a corner; one shared section at every ordinary station.
    let mut incoming = vec![vec![row[0]; s]; n];
    let mut outgoing = incoming.clone();
    let mut fractions = vec![[0.; 2]; n];
    for i in 0..n {
        let v = row[i];
        if !closed && (i == 0 || i + 1 == n) {
            incoming[i] = vec![v; s];
            outgoing[i] = vec![v; s];
            continue;
        }
        let c = source.vertices[&v].map(f64::from);
        if let Some(corner) = corners.get(&i) {
            for j in 0..s {
                let p = params.profile[j];
                let (a, b) = if corner.inner == 0 {
                    (p[0], p[1])
                } else {
                    (p[1], p[0])
                };
                let q = 1. - a - b;
                for arm in 0..2 {
                    if arm == 1 && (j == 0 || j + 1 == s) {
                        outgoing[i][j] = incoming[i][j];
                        continue;
                    }
                    let prev_is_first = corner.radial[0] == row[(i + n - 1) % n];
                    let quadrant = if (arm == 0) == prev_is_first { 3 } else { 1 };
                    let p = std::array::from_fn(|k| {
                        c[k] + a * (corner.samples[0].position[k] - c[k])
                            + b * (corner.samples[2].position[k] - c[k])
                            + 0.5 * q * (corner.samples[quadrant].position[k] - c[k])
                    });
                    let id = point(&mut mesh, &mut targets, p, controls.widths[i])?;
                    if has_color {
                        colors.insert(
                            id,
                            blend(
                                &[
                                    corner.samples[0].color.unwrap(),
                                    corner.samples[2].color.unwrap(),
                                    shared[&v],
                                    corner.samples[quadrant].color.unwrap(),
                                ],
                                &[a, b, 0.5 * q, 0.5 * q],
                            )?,
                        );
                    }
                    if arm == 0 {
                        incoming[i][j] = id;
                    } else {
                        outgoing[i][j] = id;
                    }
                }
            }
        } else {
            let segment = if i < m { i } else { i - 1 };
            let endpoint = usize::from(segment != i);
            let mut dirs = [[0.; 3]; 2];
            for side in 0..2 {
                let rail = rails[segment][side][endpoint];
                dirs[side] = std::array::from_fn(|k| f64::from(source.vertices[&rail][k]) - c[k]);
                let length = norm(dirs[side]);
                if !length.is_finite() || controls.widths[i] >= 0.5 * length {
                    return Err(unsupported(
                        "quad route width exceeds half a transverse rail",
                    ));
                }
                fractions[i][side] = controls.widths[i] / length;
            }
            for &j in &controls.active_samples[i] {
                let p = params.profile[j];
                let position = std::array::from_fn(|k| {
                    c[k] + p[0] * fractions[i][0] * dirs[0][k] + p[1] * fractions[i][1] * dirs[1][k]
                });
                let id = point(&mut mesh, &mut targets, position, controls.widths[i])?;
                incoming[i][j] = id;
                outgoing[i][j] = id;
                if has_color {
                    let a = sampled(
                        source,
                        sides[segment][0],
                        &source.game_attributes.colors[&sides[segment][0]],
                        v,
                        rails[segment][0][endpoint],
                        fractions[i][0],
                    )?;
                    let b = sampled(
                        source,
                        sides[segment][1],
                        &source.game_attributes.colors[&sides[segment][1]],
                        v,
                        rails[segment][1][endpoint],
                        fractions[i][1],
                    )?;
                    colors.insert(
                        id,
                        blend(&[shared[&v], a, b], &[1. - p[0] - p[1], p[0], p[1]])?,
                    );
                }
            }
        }
        mesh.vertices.remove(&v);
    }
    let mut roles: BTreeMap<String, Vec<FaceId>> = [
        "faces",
        "bevel",
        "shoulders",
        "tips",
        "transitions",
        "junction",
        "corner_support",
    ]
    .into_iter()
    .map(|s| (s.into(), vec![]))
    .collect();
    let mut provenance = BTreeMap::new();
    let mut band_edges = BTreeSet::new();
    let mut policies = BTreeMap::new();
    for &o in &collar {
        let parent = &source.faces[&o];
        let mut vertices = parent.vertices.clone();
        let mut uv = parent.corner_uvs.clone();
        let mut uv1 = source.game_attributes.uv1.get(&o).cloned();
        let mut color = source.game_attributes.colors.get(&o).cloned();
        for (k, &v) in parent.vertices.iter().enumerate() {
            let Some(i) = row.iter().position(|w| *w == v) else {
                continue;
            };
            if !closed && (i == 0 || i + 1 == n) {
                continue;
            }
            if let Some(corner) = corners.get(&i) {
                let q = corner
                    .owners
                    .iter()
                    .position(|w| *w == o)
                    .ok_or_else(|| unsupported("quad route corner ownership"))?;
                let j = if q == 0 {
                    corner.inner
                } else {
                    s - 1 - corner.inner
                };
                vertices[k] = incoming[i][j];
                let smp = &corner.samples[if q == 0 { 0 } else { 2 }];
                if q == 0 || q == 2 {
                    uv[k] = smp.uv;
                    if let Some(f) = &mut uv1 {
                        f[k] = smp.uv1.unwrap();
                    }
                }
                if let Some(f) = &mut color {
                    f[k] = smp.color.unwrap();
                }
            } else {
                let seg = if sides[(i + m - 1) % m].contains(&o) {
                    (i + m - 1) % m
                } else {
                    i % m
                };
                let side = sides[seg]
                    .iter()
                    .position(|w| *w == o)
                    .ok_or_else(|| unsupported("quad route shoulder owner"))?;
                let j = if side == 0 { 0 } else { s - 1 };
                let endpoint = usize::from(seg != i);
                let rail = rails[seg][side][endpoint];
                vertices[k] = incoming[i][j];
                uv[k] = sampled(source, o, &parent.corner_uvs, v, rail, fractions[i][side])?;
                if let Some(f) = &mut uv1 {
                    f[k] = sampled(
                        source,
                        o,
                        &source.game_attributes.uv1[&o],
                        v,
                        rail,
                        fractions[i][side],
                    )?;
                }
                if let Some(f) = &mut color {
                    f[k] = colors[&vertices[k]];
                }
                let old = source
                    .edges
                    .values()
                    .find(|e| key(e.vertices) == key([v, rail]))
                    .unwrap();
                policies.insert(key([vertices[k], rail]), (old.seam, old.crease));
            }
        }
        let (id, _) = add_checked_face(
            &mut mesh,
            vertices,
            uv,
            parent,
            &targets,
            source_normal(source, o)?,
        )?;
        if let Some(f) = uv1 {
            mesh.game_attributes.uv1.insert(id, f);
        }
        if let Some(f) = color {
            mesh.game_attributes.colors.insert(id, f);
        }
        roles.get_mut("faces").unwrap().push(id);
        roles.get_mut("shoulders").unwrap().push(id);
        provenance.insert(id, vec![o]);
    }
    // Unit-chart quads in bands and corner patches, with coherent sampled colors.
    let mut emit = |mesh: &mut PolyMesh,
                    vertices: Vec<VertexId>,
                    normal: [f64; 3],
                    owners: Vec<FaceId>,
                    role: &str,
                    targets: &BTreeMap<VertexId, [f64; 3]>,
                    colors: &BTreeMap<VertexId, [f32; 4]>|
     -> Result<FaceId, ModelError> {
        let (id, _) = add_checked_face(
            mesh,
            vertices.clone(),
            vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
            base,
            targets,
            normal,
        )?;
        if mesh.faces[&id].vertices.len() != 4 {
            return Err(unsupported("quad route construction produced a nonquad"));
        }
        if has_uv1 {
            mesh.game_attributes
                .uv1
                .insert(id, mesh.faces[&id].corner_uvs.clone());
        }
        if has_color {
            mesh.game_attributes.colors.insert(
                id,
                vertices
                    .iter()
                    .map(|v| colors.get(v).copied().unwrap_or_else(|| shared[v]))
                    .collect(),
            );
        }
        for k in 0..4 {
            band_edges.insert(key([vertices[k], vertices[(k + 1) % 4]]));
        }
        for name in ["faces", "bevel", role] {
            roles.entry(name.into()).or_default().push(id);
        }
        provenance.insert(id, owners);
        Ok(id)
    };
    let mut band_profiles = vec![];
    let mut tip_faces = vec![];
    for i in 0..m {
        let k = (i + 1) % n;
        let a = source_normal(source, sides[i][0])?;
        let b = source_normal(source, sides[i][1])?;
        let normal = std::array::from_fn(|k| a[k] + b[k]);
        for corners in cells(&controls.active_samples[i], &controls.active_samples[k], s) {
            let vertices = corners
                .iter()
                .map(|&(station, j)| {
                    if station == 0 {
                        outgoing[i][j]
                    } else {
                        incoming[k][j]
                    }
                })
                .collect();
            let id = emit(
                &mut mesh,
                vertices,
                normal,
                sides[i].to_vec(),
                "route",
                &targets,
                &colors,
            )?;
            let lo = corners.iter().map(|c| c.1).min().unwrap();
            let hi = corners.iter().map(|c| c.1).max().unwrap();
            band_profiles.push((id, lo, hi));
            if !closed && (i == 0 || i + 1 == m) {
                tip_faces.push(id);
            }
        }
    }
    let mut support_vertices = vec![];
    let mut center_vertices = vec![];
    let mut corner_vertices = vec![];
    let mut support_pairs = BTreeSet::new();
    let mut support_vertex_roles: BTreeMap<usize, Vec<VertexId>> = BTreeMap::new();
    let mut support_edge_roles: BTreeMap<usize, BTreeSet<[VertexId; 2]>> = BTreeMap::new();
    let mut support_face_roles: BTreeMap<usize, Vec<FaceId>> = BTreeMap::new();
    let mut corner_faces = vec![];
    for (&i, corner) in &corners {
        let mut boundary = incoming[i].clone();
        boundary.extend(outgoing[i][1..s - 1].iter().rev());
        let count = boundary.len();
        let points = boundary.iter().map(|v| targets[v]).collect::<Vec<_>>();
        let mid_in = targets[&incoming[i][s / 2]];
        let mid_out = targets[&outgoing[i][s / 2]];
        let bias = params.corner_bias.abs();
        let chosen = if params.corner_bias >= 0. {
            mid_out
        } else {
            mid_in
        };
        let center = std::array::from_fn(|k| {
            (1. - bias) * points.iter().map(|p| p[k]).sum::<f64>() / count as f64 + bias * chosen[k]
        });
        let center_color = if has_color {
            let mean = blend(
                &boundary.iter().map(|v| colors[v]).collect::<Vec<_>>(),
                &vec![1. / count as f64; count],
            )?;
            let chosen = if params.corner_bias >= 0. {
                outgoing[i][s / 2]
            } else {
                incoming[i][s / 2]
            };
            Some(blend(&[mean, colors[&chosen]], &[1. - bias, bias])?)
        } else {
            None
        };
        let normals = corner
            .owners
            .iter()
            .map(|&o| source_normal(source, o))
            .collect::<Result<Vec<_>, _>>()?;
        let normal = std::array::from_fn(|k| normals.iter().map(|n| n[k]).sum());
        let mut rings = vec![];
        for (index, &r) in params.corner_support.iter().enumerate() {
            let mut ring = vec![];
            for (j, p) in points.iter().enumerate() {
                let id = point(
                    &mut mesh,
                    &mut targets,
                    std::array::from_fn(|k| center[k] + r * (p[k] - center[k])),
                    controls.widths[i],
                )?;
                if has_color {
                    colors.insert(
                        id,
                        blend(&[center_color.unwrap(), colors[&boundary[j]]], &[1. - r, r])?,
                    );
                }
                ring.push(id);
                support_vertices.push(id);
                support_vertex_roles.entry(index).or_default().push(id);
            }
            for j in 0..count {
                let pair = key([ring[j], ring[(j + 1) % count]]);
                support_pairs.insert(pair);
                support_edge_roles.entry(index).or_default().insert(pair);
            }
            rings.push((index, ring));
        }
        rings.push((params.corner_support.len(), boundary.clone()));
        for pair in rings.windows(2) {
            for j in 0..count {
                let mut v = vec![
                    pair[0].1[j],
                    pair[1].1[j],
                    pair[1].1[(j + 1) % count],
                    pair[0].1[(j + 1) % count],
                ];
                orient(&mut v, &targets, normal);
                let id = emit(
                    &mut mesh,
                    v,
                    normal,
                    corner.owners.clone(),
                    "corner_support",
                    &targets,
                    &colors,
                )?;
                corner_faces.push((i, id));
                support_face_roles.entry(pair[0].0).or_default().push(id);
            }
        }
        let ring = &rings[0].1;
        let shift = params.pole_offset;
        if count == 4 {
            let mut v = (0..4)
                .map(|k| ring[(k + shift) % count])
                .collect::<Vec<_>>();
            orient(&mut v, &targets, normal);
            let id = emit(
                &mut mesh,
                v,
                normal,
                corner.owners.clone(),
                "junction",
                &targets,
                &colors,
            )?;
            corner_faces.push((i, id));
        } else {
            let id = point(&mut mesh, &mut targets, center, controls.widths[i])?;
            if let Some(c) = center_color {
                colors.insert(id, c);
            }
            center_vertices.push(id);
            for j in (0..count).step_by(2) {
                let mut v = vec![
                    id,
                    ring[(j + shift) % count],
                    ring[(j + shift + 1) % count],
                    ring[(j + shift + 2) % count],
                ];
                orient(&mut v, &targets, normal);
                let f = emit(
                    &mut mesh,
                    v,
                    normal,
                    corner.owners.clone(),
                    "junction",
                    &targets,
                    &colors,
                )?;
                corner_faces.push((i, f));
            }
        }
        corner_vertices.extend(&boundary);
        for &v in &corner.radial[2..] {
            let old = source
                .edges
                .values()
                .find(|e| key(e.vertices) == key([row[i], v]))
                .unwrap();
            policies.insert(
                key([incoming[i][s - 1 - corner.inner], v]),
                (old.seam, old.crease),
            );
        }
    }
    for (id, lo, hi) in band_profiles {
        for j in lo..hi {
            roles.entry(format!("profile_{j}")).or_default().push(id);
        }
    }
    roles.insert("tips".into(), tip_faces);
    for (index, faces) in support_face_roles {
        roles.insert(format!("support_{index}"), faces);
    }
    for (i, id) in corner_faces {
        let ordinal = corner_indices.iter().position(|index| *index == i).unwrap();
        roles
            .entry(format!("corner_{ordinal}"))
            .or_default()
            .push(id);
    }
    rebuild_edges(&mut mesh)?;
    for e in mesh.edges.values_mut() {
        if band_edges.contains(&key(e.vertices)) {
            e.seam = true;
        }
        if let Some(&(seam, crease)) = policies.get(&key(e.vertices)) {
            e.seam = seam;
            e.crease = crease;
        }
    }
    if mesh.edges.len() > 32768
        || mesh.faces.values().fold(0usize, |sum, f| {
            sum.saturating_add(
                f.vertices
                    .len()
                    .saturating_add(2 * f.hole_starts.len())
                    .saturating_sub(2),
            )
        }) > 16384
    {
        return Err(unsupported(
            "quad route output edge/triangle budget exceeded",
        ));
    }
    for (&id, old) in &source.edges {
        if mesh.edges.get(&id).is_some_and(|e| e != old) {
            return Err(unsupported("quad route changed retained edge policy"));
        }
    }
    boundary_resample::audit(&mesh, &targets, &roles["faces"])?;
    spatial::reject_intersections_with_positions(&mesh, &targets)?;
    let mut result = detail_plan::finish(source, mesh, roles, provenance)?;
    for j in 0..s {
        let vertices = (0..n)
            .filter(|&i| {
                controls.active_samples[i].contains(&j)
                    || !closed && (j == 0 || j + 1 == s) && (i == 0 || i + 1 == n)
            })
            .flat_map(|i| [incoming[i][j], outgoing[i][j]])
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let pairs = (0..m)
            .filter(|&i| {
                (controls.active_samples[i].contains(&j)
                    || !closed && i == 0 && (j == 0 || j + 1 == s))
                    && (controls.active_samples[(i + 1) % n].contains(&j)
                        || !closed && i + 1 == m && (j == 0 || j + 1 == s))
            })
            .map(|i| key([outgoing[i][j], incoming[(i + 1) % n][j]]))
            .collect();
        result.vertex_roles.insert(format!("profile_{j}"), vertices);
        boundary_extrude::install_edge_role(&mut result, &format!("profile_{j}"), &pairs);
        if j == 0 || j + 1 == s {
            let name = if j == 0 { "rail_left" } else { "rail_right" };
            result.vertex_roles.insert(
                name.into(),
                result.vertex_roles[&format!("profile_{j}")].clone(),
            );
            boundary_extrude::install_edge_role(&mut result, name, &pairs);
        }
    }
    let five = controls
        .start_poles
        .iter()
        .map(|&i| incoming[i][s / 2])
        .chain(
            controls
                .end_poles
                .iter()
                .map(|&i| incoming[n - 1 - i][s / 2]),
        )
        .collect::<Vec<_>>();
    let three = controls
        .start_poles
        .iter()
        .map(|&i| incoming[i + 1][s / 2])
        .chain(
            controls
                .end_poles
                .iter()
                .map(|&i| incoming[n - 2 - i][s / 2]),
        )
        .collect::<Vec<_>>();
    let transitions = result.output_roles["bevel"]
        .iter()
        .copied()
        .filter(|id| {
            result.topology.faces[id]
                .vertices
                .iter()
                .any(|v| five.contains(v) || three.contains(v))
                || result.output_roles["tips"].contains(id)
        })
        .collect();
    result
        .output_roles
        .insert("transitions".into(), transitions);
    result.vertex_roles.insert("poles_five".into(), five);
    result.vertex_roles.insert("poles_three".into(), three);
    let corner_set = corner_vertices
        .iter()
        .chain(&support_vertices)
        .chain(&center_vertices)
        .copied()
        .collect::<BTreeSet<_>>();
    for (name, degree) in [("corner_poles_three", 3), ("corner_poles_five", 5)] {
        let vertices = corner_set
            .iter()
            .copied()
            .filter(|v| {
                result
                    .topology
                    .edges
                    .values()
                    .filter(|e| e.vertices.contains(v))
                    .count()
                    == degree
            })
            .collect();
        result.vertex_roles.insert(name.into(), vertices);
    }
    result
        .vertex_roles
        .insert("corner_centers".into(), center_vertices);
    result
        .vertex_roles
        .insert("corner_support".into(), support_vertices);
    result
        .vertex_roles
        .insert("corners".into(), corner_vertices);
    let mut station_vertices = BTreeSet::new();
    for v in &controls.width_stations {
        let i = row.iter().position(|w| w == v).unwrap();
        for &j in &controls.active_samples[i] {
            station_vertices.insert(incoming[i][j]);
            station_vertices.insert(outgoing[i][j]);
        }
    }
    result.vertex_roles.insert(
        "width_stations".into(),
        station_vertices.into_iter().collect(),
    );
    boundary_extrude::install_edge_role(&mut result, "corner_support", &support_pairs);
    for (index, vertices) in support_vertex_roles {
        result
            .vertex_roles
            .insert(format!("support_{index}"), vertices);
        boundary_extrude::install_edge_role(
            &mut result,
            &format!("support_{index}"),
            &support_edge_roles[&index],
        );
    }
    for (name, v) in [("start", row[0]), ("end", row[n - 1])] {
        result
            .vertex_roles
            .insert(name.into(), if closed { vec![] } else { vec![v] });
    }
    Ok(result)
}
fn orient(v: &mut [VertexId], p: &BTreeMap<VertexId, [f64; 3]>, normal: [f64; 3]) {
    let a = p[&v[0]];
    let b = p[&v[1]];
    let c = p[&v[2]];
    if dot(
        cross(
            std::array::from_fn(|k| b[k] - a[k]),
            std::array::from_fn(|k| c[k] - a[k]),
        ),
        normal,
    ) < 0.
    {
        v.reverse();
    }
}
