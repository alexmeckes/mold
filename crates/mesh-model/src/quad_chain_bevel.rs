//! A bounded two-sided bevel collar on an unbranched quad-cage chain.
use super::*;

/// Physical rail setback and an authored cross section with convex weights. Each profile
/// sample contains the left/right setback weights; the remaining weight belongs
/// to the source chain point. Open endpoints taper to the unchanged source tip.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub width: f64,
    pub profile: Vec<[f64; 2]>,
}

#[derive(Clone)]
struct Side {
    owner: FaceId,
    // Chain-forward order, independent of the face's orientation.
    rails: [VertexId; 2],
}
type BandCell = (Vec<usize>, Vec<(usize, usize)>);

fn delta(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}
fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}
pub(super) fn source_normal(mesh: &PolyMesh, id: FaceId) -> Result<[f64; 3], ModelError> {
    let face = &mesh.faces[&id];
    let mut result = [0.; 3];
    for t in face_triangles(mesh, face)? {
        let p = t.map(|i| mesh.vertices[&face.vertices[i]]);
        let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
        for k in 0..3 {
            result[k] += n[k];
        }
    }
    let length = norm(result);
    if length <= 0. || !length.is_finite() {
        return Err(unsupported(
            "quad chain bevel source has no positive face frame",
        ));
    }
    Ok(result.map(|x| x / length))
}
pub(super) fn ordered(
    source: &PolyMesh,
    edges: &[EdgeId],
) -> Result<(Vec<VertexId>, bool), ModelError> {
    if !(2..=64).contains(&edges.len())
        || edges.iter().collect::<BTreeSet<_>>().len() != edges.len()
    {
        return Err(invalid("quad chain bevel requires 2..64 distinct edges"));
    }
    let mut graph: BTreeMap<VertexId, BTreeSet<VertexId>> = BTreeMap::new();
    for edge in edges {
        let e = source
            .edges
            .get(edge)
            .ok_or_else(|| invalid("missing quad chain bevel edge"))?;
        graph
            .entry(e.vertices[0])
            .or_default()
            .insert(e.vertices[1]);
        graph
            .entry(e.vertices[1])
            .or_default()
            .insert(e.vertices[0]);
    }
    let endpoints = graph
        .iter()
        .filter_map(|(&v, g)| (g.len() == 1).then_some(v))
        .collect::<Vec<_>>();
    let closed = endpoints.is_empty();
    if graph.values().any(|g| g.len() > 2) || (!closed && endpoints.len() != 2) {
        return Err(unsupported(
            "quad chain bevel requires one unbranched chain or loop",
        ));
    }
    let first = if closed {
        *graph.first_key_value().unwrap().0
    } else {
        endpoints[0]
    };
    let mut row = vec![first];
    let mut previous = None;
    loop {
        let current = *row.last().unwrap();
        let next = graph[&current]
            .iter()
            .copied()
            .find(|v| Some(*v) != previous);
        let Some(next) = next else { break };
        if next == first && closed {
            break;
        }
        if row.contains(&next) {
            return Err(unsupported("quad chain bevel path repeats a vertex"));
        }
        row.push(next);
        previous = Some(current);
    }
    if row.len() != edges.len() + usize::from(!closed) || (closed && row.len() < 3) {
        return Err(unsupported("quad chain bevel selection must be connected"));
    }
    Ok((row, closed))
}

/// Check the original f64 triangles against their source frame as well as their
/// represented triangles. The chosen persistent diagonal must satisfy both.
pub(super) fn audit_face(
    mesh: &PolyMesh,
    id: FaceId,
    targets: &BTreeMap<VertexId, [f64; 3]>,
    normal: [f64; 3],
) -> Result<(), ModelError> {
    let face = &mesh.faces[&id];
    let mut normals = vec![];
    for t in face_triangles(mesh, face)? {
        let p = t.map(|i| {
            let v = face.vertices[i];
            targets
                .get(&v)
                .copied()
                .unwrap_or(mesh.vertices[&v].map(f64::from))
        });
        let n = cross(delta(p[1], p[0]), delta(p[2], p[0]));
        let length = norm(n);
        if !length.is_finite() || length <= 0. || dot(n, normal) <= length * norm(normal) * 1e-8 {
            return Err(unsupported(
                "quad chain bevel reverses or collapses an original f64 triangle",
            ));
        }
        let represented = t.map(|i| mesh.vertices[&face.vertices[i]]);
        let rn = cross(
            sub(represented[1], represented[0]),
            sub(represented[2], represented[0]),
        );
        if dot(rn, normal) <= norm(rn) * norm(normal) * 1e-8
            || dot(rn, n) <= norm(rn) * length * 1e-6
        {
            return Err(unsupported(
                "quad chain bevel represented winding disagrees with its source or original target",
            ));
        }
        normals.push(n);
    }
    if normals.len() == 2
        && dot(normals[0], normals[1]) <= norm(normals[0]) * norm(normals[1]) * 1e-6
    {
        return Err(unsupported(
            "quad chain bevel original f64 quad folds beyond its bound",
        ));
    }
    Ok(())
}
pub(super) fn add_checked_face(
    mesh: &mut PolyMesh,
    mut vertices: Vec<VertexId>,
    mut uv: Vec<[f32; 2]>,
    parent: &PolyFace,
    targets: &BTreeMap<VertexId, [f64; 3]>,
    normal: [f64; 3],
) -> Result<(FaceId, Vec<usize>), ModelError> {
    // The two coincident profile corners at an open tip share one identity.
    let mut keep = vec![];
    for i in 0..vertices.len() {
        if vertices[i] != vertices[(i + vertices.len() - 1) % vertices.len()] {
            keep.push(i);
        }
    }
    vertices = keep.iter().map(|&i| vertices[i]).collect();
    uv = keep.iter().map(|&i| uv[i]).collect();
    if !(3..=4).contains(&vertices.len()) {
        return Err(unsupported(
            "quad chain bevel has a collapsed endpoint transition",
        ));
    }
    let id = add_face(mesh, vertices, uv, parent.material)?;
    mesh.faces.get_mut(&id).unwrap().shading = parent.shading;
    if mesh.faces[&id].vertices.len() == 4 {
        let diagonal = parent.quad_diagonal.unwrap_or(QuadDiagonal::ZeroTwo);
        mesh.faces.get_mut(&id).unwrap().quad_diagonal = Some(diagonal);
        if audit_face(mesh, id, targets, normal).is_err() {
            mesh.faces.get_mut(&id).unwrap().quad_diagonal = Some(match diagonal {
                QuadDiagonal::ZeroTwo => QuadDiagonal::OneThree,
                QuadDiagonal::OneThree => QuadDiagonal::ZeroTwo,
            });
        }
    }
    audit_face(mesh, id, targets, normal)?;
    Ok((id, keep))
}
pub(super) fn sampled<const N: usize>(
    source: &PolyMesh,
    owner: FaceId,
    values: &[[f32; N]],
    a: VertexId,
    b: VertexId,
    t: f64,
) -> Result<[f32; N], ModelError> {
    let face = &source.faces[&owner];
    let ia = face.vertices.iter().position(|&v| v == a).unwrap();
    let ib = face.vertices.iter().position(|&v| v == b).unwrap();
    if t == 0. {
        return Ok(values[ia]);
    }
    if t == 1. {
        return Ok(values[ib]);
    }
    boundary_resample::interpolate(values, &[(ia, 1. - t), (ib, t)])
}

/// Replace a simple two-sided quad collar. Every nonterminal chain vertex must
/// have exactly four incident edges/faces and one consistent transverse rail on
/// each side. Rails, outside faces and endpoint identities remain fixed.
pub fn build(
    source: &PolyMesh,
    edges: &[EdgeId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    build_with_controls(source, edges, params, None)
}

/// Shared collar planner. Controlled callers resolve physical widths before entry;
/// the legacy caller retains its exact endpoint and profile behavior.
pub(super) fn build_with_controls(
    source: &PolyMesh,
    edges: &[EdgeId],
    params: &Params,
    controls: Option<&super::controlled_quad_bevel::Resolved>,
) -> Result<OperationPlan, ModelError> {
    if !params.width.is_finite() || params.width <= 0. || !(2..=17).contains(&params.profile.len())
    {
        return Err(invalid(
            "quad chain bevel requires positive finite width and 2..17 profile samples",
        ));
    }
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
    {
        return Err(invalid(
            "quad chain bevel profile must progress strictly from [1,0] to [0,1] inside the convex cross-section triangle",
        ));
    }
    let (row, closed) = ordered(source, edges)?;
    let n = row.len();
    let m = edges.len();
    let samples = params.profile.len();
    let active_samples = controls.and_then(|c| c.active_samples.as_ref());
    let capped = controls.is_some_and(|c| c.capped);
    let quad_ends = controls.is_some_and(|c| c.quad_ends);
    let widths = controls.map_or_else(|| vec![params.width; n], |c| c.widths.clone());
    if source.edges.len() > 32768
        || source.vertices.len().saturating_add(n * samples) > 16384
        || source
            .faces
            .len()
            .saturating_add(m * (samples + 1) + if capped { 2 } else { 0 })
            > 4096
    {
        return Err(unsupported(
            "quad chain bevel exceeds 16384 vertices, 32768 source edges or 4096 output faces",
        ));
    }
    boundary_extrude::source_budget(source)?;
    let row_set = row.iter().copied().collect::<BTreeSet<_>>();
    let mut collar = BTreeSet::new();
    let mut sides = vec![];
    let mut rails: [Vec<Option<VertexId>>; 2] = [vec![None; n], vec![None; n]];
    for i in 0..m {
        let a = row[i];
        let b = row[(i + 1) % n];
        let mut incident: [Option<Side>; 2] = [None, None];
        for (&owner, face) in &source.faces {
            for (j, k) in face.boundary_corner_pairs()? {
                if key([face.vertices[j], face.vertices[k]]) != key([a, b]) {
                    continue;
                }
                if face.vertices.len() != 4 || !face.hole_starts.is_empty() || !collar.insert(owner)
                {
                    return Err(unsupported(
                        "quad chain bevel requires distinct source quads, one per side and selected edge",
                    ));
                }
                let side = usize::from(face.vertices[j] != a);
                let r = if side == 0 {
                    [face.vertices[(j + 3) % 4], face.vertices[(j + 2) % 4]]
                } else {
                    [face.vertices[(j + 2) % 4], face.vertices[(j + 3) % 4]]
                };
                if incident[side].replace(Side { owner, rails: r }).is_some() {
                    return Err(unsupported(
                        "quad chain bevel requires exactly two oppositely oriented faces per selected edge",
                    ));
                }
                for (index, v) in [(i, r[0]), ((i + 1) % n, r[1])] {
                    if row_set.contains(&v) || rails[side][index].is_some_and(|old| old != v) {
                        return Err(unsupported(
                            "quad chain bevel collar has inconsistent or intersecting transverse rails",
                        ));
                    }
                    rails[side][index] = Some(v);
                }
            }
        }
        let [Some(left), Some(right)] = incident else {
            return Err(unsupported(
                "quad chain bevel requires two incident quad faces per edge",
            ));
        };
        let lf = &source.faces[&left.owner];
        let rf = &source.faces[&right.owner];
        if lf.material != rf.material
            || lf.shading != rf.shading
            || source.game_attributes.uv1.contains_key(&left.owner)
                != source.game_attributes.uv1.contains_key(&right.owner)
            || source.game_attributes.colors.contains_key(&left.owner)
                != source.game_attributes.colors.contains_key(&right.owner)
        {
            return Err(unsupported(
                "quad chain bevel sides require matching material/shading and UV1/color channel presence",
            ));
        }
        if let (Some(lc), Some(rc)) = (
            source.game_attributes.colors.get(&left.owner),
            source.game_attributes.colors.get(&right.owner),
        ) {
            for v in [a, b] {
                let l = lc[lf.vertices.iter().position(|&p| p == v).unwrap()];
                let r = rc[rf.vertices.iter().position(|&p| p == v).unwrap()];
                if l != r {
                    return Err(unsupported(
                        "quad chain bevel cannot merge conflicting source-chain colors",
                    ));
                }
            }
        }
        sides.push([left, right]);
    }
    let rails = rails.map(|r| r.into_iter().map(Option::unwrap).collect::<Vec<_>>());
    if rails
        .iter()
        .flatten()
        .copied()
        .collect::<BTreeSet<_>>()
        .len()
        != 2 * n
    {
        return Err(unsupported(
            "quad chain bevel requires two simple disjoint outer rails",
        ));
    }
    for (i, &v) in row.iter().enumerate() {
        if !closed && (i == 0 || i + 1 == n) {
            continue;
        }
        let incident_faces = source
            .faces
            .iter()
            .filter_map(|(&id, f)| f.vertices.contains(&v).then_some(id))
            .collect::<BTreeSet<_>>();
        if source
            .edges
            .values()
            .filter(|e| e.vertices.contains(&v))
            .count()
            != 4
            || incident_faces.len() != 4
            || !incident_faces.is_subset(&collar)
        {
            return Err(unsupported(
                "quad chain bevel nonterminal source vertices must have valence four and a complete quad collar",
            ));
        }
    }
    if capped && !closed {
        for tip in [row[0], row[n - 1]] {
            if source
                .faces
                .iter()
                .any(|(id, f)| f.vertices.contains(&tip) && !collar.contains(id))
            {
                return Err(unsupported(
                    "controlled capped ends require source-boundary endpoints without outside face attachments",
                ));
            }
        }
    }
    let mut mesh = source.clone();
    for id in &collar {
        mesh.faces.remove(id);
        mesh.game_attributes.uv1.remove(id);
        mesh.game_attributes.colors.remove(id);
    }
    let mut targets = BTreeMap::new();
    let mut profile_rows = vec![vec![]; samples];
    let mut fractions = vec![[0.; 2]; n];
    for (i, &v) in row.iter().enumerate() {
        if !closed && !capped && (i == 0 || i + 1 == n) {
            for r in &mut profile_rows {
                r.push(v);
            }
            continue;
        }
        let center = source.vertices[&v].map(f64::from);
        let directions: [[f64; 3]; 2] = std::array::from_fn(|side| {
            delta(source.vertices[&rails[side][i]].map(f64::from), center)
        });
        for side in 0..2 {
            let length = norm(directions[side]);
            if !length.is_finite() || widths[i] >= length * 0.5 {
                return Err(unsupported(
                    "quad chain bevel width must be less than half every active transverse rail edge",
                ));
            }
            fractions[i][side] = widths[i] / length;
        }
        let mut generated = BTreeMap::new();
        for (j, p) in params.profile.iter().enumerate() {
            if active_samples.is_some_and(|active| !active[i].contains(&j)) {
                continue;
            }
            let target = std::array::from_fn(|k| {
                center[k]
                    + p[0] * fractions[i][0] * directions[0][k]
                    + p[1] * fractions[i][1] * directions[1][k]
            });
            let id = add_vertex(&mut mesh, boundary_extrude::represented(target, widths[i])?)?;
            targets.insert(id, target);
            generated.insert(j, id);
        }
        for (j, profile_row) in profile_rows.iter_mut().enumerate() {
            profile_row.push(
                generated
                    .get(&j)
                    .copied()
                    .unwrap_or_else(|| generated[&(samples / 2)]),
            );
        }
        if closed || (i != 0 && i + 1 != n) || !capped {
            mesh.vertices.remove(&v);
        }
    }
    let mut roles: BTreeMap<String, Vec<FaceId>> = BTreeMap::from([
        ("faces".into(), vec![]),
        ("bevel".into(), vec![]),
        ("shoulders".into(), vec![]),
        ("tips".into(), vec![]),
        ("end_caps".into(), vec![]),
        ("transitions".into(), vec![]),
    ]);
    let mut provenance = BTreeMap::new();
    let mut band_edges = BTreeSet::new();
    let mut policies = BTreeMap::new();
    for i in 0..m {
        let k = (i + 1) % n;
        let a = row[i];
        let b = row[k];
        let is_tip = !closed && !capped && (i == 0 || i + 1 == m);
        for side in 0..2 {
            let s = &sides[i][side];
            let parent = &source.faces[&s.owner];
            let inner = &profile_rows[if side == 0 { 0 } else { samples - 1 }];
            let mut vertices = vec![a, b, s.rails[1], s.rails[0]];
            let mut weights = [
                (a, a, 0.),
                (b, b, 0.),
                (s.rails[1], s.rails[1], 0.),
                (s.rails[0], s.rails[0], 0.),
            ];
            vertices[0] = inner[i];
            vertices[1] = inner[k];
            weights[0] = (a, s.rails[0], fractions[i][side]);
            weights[1] = (b, s.rails[1], fractions[k][side]);
            if side == 1 {
                vertices.reverse();
                weights.reverse();
            }
            let uv = weights
                .iter()
                .map(|&(a, b, t)| sampled(source, s.owner, &parent.corner_uvs, a, b, t))
                .collect::<Result<Vec<_>, _>>()?;
            let (id, keep) = add_checked_face(
                &mut mesh,
                vertices,
                uv,
                parent,
                &targets,
                source_normal(source, s.owner)?,
            )?;
            if let Some(values) = source.game_attributes.uv1.get(&s.owner) {
                mesh.game_attributes.uv1.insert(
                    id,
                    keep.iter()
                        .map(|&j| {
                            let (a, b, t) = weights[j];
                            sampled(source, s.owner, values, a, b, t)
                        })
                        .collect::<Result<Vec<_>, _>>()?,
                );
            }
            if let Some(values) = source.game_attributes.colors.get(&s.owner) {
                mesh.game_attributes.colors.insert(
                    id,
                    keep.iter()
                        .map(|&j| {
                            let (a, b, t) = weights[j];
                            sampled(source, s.owner, values, a, b, t)
                        })
                        .collect::<Result<Vec<_>, _>>()?,
                );
            }
            roles.get_mut("faces").unwrap().push(id);
            roles.get_mut("shoulders").unwrap().push(id);
            provenance.insert(id, vec![s.owner]);
            for (index, rail) in [(i, s.rails[0]), (k, s.rails[1])] {
                let old = source
                    .edges
                    .values()
                    .find(|e| key(e.vertices) == key([row[index], rail]))
                    .unwrap();
                policies.insert(key([inner[index], rail]), (old.seam, old.crease));
            }
        }
        let parent = &source.faces[&sides[i][0].owner];
        let left_normal = source_normal(source, sides[i][0].owner)?;
        let right_normal = source_normal(source, sides[i][1].owner)?;
        let normal = std::array::from_fn(|k| left_normal[k] + right_normal[k]);
        if norm(normal) < 1e-6 {
            return Err(unsupported(
                "quad chain bevel source sides have opposing frames",
            ));
        }
        let cells: Vec<BandCell> = if let Some(active) = active_samples {
            let left = &active[i];
            let right = &active[k];
            let (small, large, small_station, large_station, reverse) = if left.len() < right.len()
            {
                (left, right, i, k, false)
            } else {
                (right, left, k, i, true)
            };
            if left == right {
                left.windows(2)
                    .map(|pair| {
                        (
                            (pair[0]..pair[1]).collect(),
                            vec![(i, pair[0]), (i, pair[1]), (k, pair[1]), (k, pair[0])],
                        )
                    })
                    .collect()
            } else if small.len() == 1 && large.len() == 3 {
                let mut corners = vec![
                    (small_station, samples / 2),
                    (large_station, large[2]),
                    (large_station, large[1]),
                    (large_station, large[0]),
                ];
                if reverse {
                    corners.reverse();
                }
                vec![((0..samples - 1).collect(), corners)]
            } else {
                let center = samples / 2;
                let pivot = small.iter().position(|j| *j == center).unwrap();
                let upper = large.iter().position(|j| *j == center).unwrap();
                let mut cells = Vec::new();
                for t in 0..small.len() - 1 {
                    let u = if t < pivot { t } else { t + 2 };
                    let mut corners = vec![
                        (small_station, small[t]),
                        (small_station, small[t + 1]),
                        (large_station, large[u + 1]),
                        (large_station, large[u]),
                    ];
                    if reverse {
                        corners.reverse();
                    }
                    let lo = corners.iter().map(|c| c.1).min().unwrap();
                    let hi = corners.iter().map(|c| c.1).max().unwrap();
                    cells.push(((lo..hi).collect(), corners));
                }
                let mut corners = vec![
                    (small_station, center),
                    (large_station, large[upper + 1]),
                    (large_station, center),
                    (large_station, large[upper - 1]),
                ];
                if reverse {
                    corners.reverse();
                }
                cells.push(((large[upper - 1]..large[upper + 1]).collect(), corners));
                cells
            }
        } else {
            (0..samples - 1)
                .filter_map(|j| {
                    if quad_ends && is_tip && j != 0 {
                        return None;
                    }
                    let corners = if quad_ends && is_tip {
                        if i == 0 {
                            vec![(i, 0), (k, 2), (k, 1), (k, 0)]
                        } else {
                            vec![(i, 0), (i, 1), (i, 2), (k, 0)]
                        }
                    } else {
                        vec![(i, j), (i, j + 1), (k, j + 1), (k, j)]
                    };
                    Some((
                        if quad_ends && is_tip {
                            vec![0, 1]
                        } else {
                            vec![j]
                        },
                        corners,
                    ))
                })
                .collect()
        };
        for (bands, corners) in cells {
            let vertices = corners
                .iter()
                .map(|&(station, sample)| profile_rows[sample][station])
                .collect::<Vec<_>>();
            let uv = vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
            let (id, keep) =
                add_checked_face(&mut mesh, vertices.clone(), uv, parent, &targets, normal)?;
            if source.game_attributes.uv1.contains_key(&sides[i][0].owner) {
                mesh.game_attributes
                    .uv1
                    .insert(id, mesh.faces[&id].corner_uvs.clone());
            }
            if source
                .game_attributes
                .colors
                .contains_key(&sides[i][0].owner)
            {
                let mut values = vec![];
                for &(station, sample) in &corners {
                    let v = row[station];
                    let p = params.profile[sample];
                    let mut samples = vec![];
                    for side in 0..2 {
                        let owner = sides[i][side].owner;
                        let field = &source.game_attributes.colors[&owner];
                        let rail = rails[side][station];
                        samples.push(sampled(
                            source,
                            owner,
                            field,
                            v,
                            rail,
                            fractions[station][side],
                        )?);
                    }
                    let owner = sides[i][0].owner;
                    let center = sampled(
                        source,
                        owner,
                        &source.game_attributes.colors[&owner],
                        v,
                        v,
                        0.,
                    )?;
                    values.push(boundary_resample::interpolate(
                        &[center, samples[0], samples[1]],
                        &[(0, 1. - p[0] - p[1]), (1, p[0]), (2, p[1])],
                    )?);
                }
                mesh.game_attributes
                    .colors
                    .insert(id, keep.iter().map(|&index| values[index]).collect());
            }
            for z in 0..4 {
                if vertices[z] != vertices[(z + 1) % 4] {
                    band_edges.insert(key([vertices[z], vertices[(z + 1) % 4]]));
                }
            }
            for band in bands {
                roles.entry(format!("profile_{band}")).or_default().push(id);
            }
            if (quad_ends || active_samples.is_some()) && is_tip {
                roles.get_mut("transitions").unwrap().push(id);
            }
            roles.get_mut("faces").unwrap().push(id);
            roles.get_mut("bevel").unwrap().push(id);
            if is_tip {
                roles.get_mut("tips").unwrap().push(id);
            }
            provenance.insert(id, vec![sides[i][0].owner, sides[i][1].owner]);
        }
    }
    if capped && !closed {
        for (station, segment, start) in [(0, 0, true), (n - 1, m - 1, false)] {
            let parent = &source.faces[&sides[segment][0].owner];
            let mut vertices = vec![row[station]];
            vertices.extend(profile_rows.iter().map(|profile| profile[station]));
            // At the start the longitudinal strip consumes the opposite edge
            // winding from its end. The cap closes this transverse section.
            if start {
                vertices.reverse();
            }
            let p = vertices
                .iter()
                .map(|v| {
                    targets
                        .get(v)
                        .copied()
                        .unwrap_or_else(|| source.vertices[v].map(f64::from))
                })
                .collect::<Vec<_>>();
            let normal = cross(delta(p[1], p[0]), delta(p[3], p[0]));
            let (id, _) = add_checked_face(
                &mut mesh,
                vertices.clone(),
                vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
                parent,
                &targets,
                normal,
            )?;
            if source
                .game_attributes
                .uv1
                .contains_key(&sides[segment][0].owner)
            {
                mesh.game_attributes
                    .uv1
                    .insert(id, mesh.faces[&id].corner_uvs.clone());
            }
            if source
                .game_attributes
                .colors
                .contains_key(&sides[segment][0].owner)
            {
                let owner = sides[segment][0].owner;
                let center = sampled(
                    source,
                    owner,
                    &source.game_attributes.colors[&owner],
                    row[station],
                    row[station],
                    0.,
                )?;
                let mut colors = vec![center];
                for sample in 0..3 {
                    let mut values = vec![center];
                    for side in 0..2 {
                        let owner = sides[segment][side].owner;
                        values.push(sampled(
                            source,
                            owner,
                            &source.game_attributes.colors[&owner],
                            row[station],
                            rails[side][station],
                            fractions[station][side],
                        )?);
                    }
                    let p = params.profile[sample];
                    colors.push(boundary_resample::interpolate(
                        &values,
                        &[(0, 1. - p[0] - p[1]), (1, p[0]), (2, p[1])],
                    )?);
                }
                if start {
                    colors.reverse();
                }
                mesh.game_attributes.colors.insert(id, colors);
            }
            for side in 0..2 {
                let old = source
                    .edges
                    .values()
                    .find(|e| key(e.vertices) == key([row[station], rails[side][station]]))
                    .unwrap();
                policies.insert(
                    key([
                        row[station],
                        profile_rows[if side == 0 { 0 } else { 2 }][station],
                    ]),
                    (old.seam, old.crease),
                );
            }
            roles.get_mut("faces").unwrap().push(id);
            roles.get_mut("end_caps").unwrap().push(id);
            provenance.insert(id, vec![sides[segment][0].owner, sides[segment][1].owner]);
        }
    }
    rebuild_edges(&mut mesh)?;
    for edge in mesh.edges.values_mut() {
        if let Some(&(seam, crease)) = policies.get(&key(edge.vertices)) {
            edge.seam = seam;
            edge.crease = crease;
        }
        if band_edges.contains(&key(edge.vertices)) {
            edge.seam = true;
        }
    }
    for (&id, e) in &source.edges {
        if let Some(retained) = mesh.edges.get(&id) {
            if retained != e {
                return Err(unsupported("quad chain bevel changed retained edge policy"));
            }
        } else if e.crease != 0. || e.seam {
            // Source transverse policies have an unambiguous shortened descendant;
            // selected-edge policies cannot be assigned to a curved profile.
            if edges.contains(&id) {
                return Err(unsupported(
                    "quad chain bevel rejects seam/crease policies on retired selected edges",
                ));
            }
        }
    }
    if controls.is_none() {
        roles.remove("end_caps");
        roles.remove("transitions");
    }
    let added = roles["faces"].clone();
    boundary_resample::audit(&mesh, &targets, &added)?;
    spatial::reject_intersections_with_positions(&mesh, &targets)?;
    let mut result = detail_plan::finish(source, mesh, roles, provenance)?;
    for (j, vertices) in profile_rows.iter().enumerate() {
        let pairs = (0..m)
            .filter(|&i| {
                active_samples.is_none_or(|a| {
                    (a[i].contains(&j) || i == 0) && (a[(i + 1) % n].contains(&j) || i + 2 == n)
                })
            })
            .map(|i| key([vertices[i], vertices[(i + 1) % n]]))
            .collect();
        boundary_extrude::install_edge_role(&mut result, &format!("profile_{j}"), &pairs);
        result.vertex_roles.insert(
            format!("profile_{j}"),
            vertices
                .iter()
                .enumerate()
                .filter_map(|(i, v)| {
                    active_samples
                        .is_none_or(|a| a[i].contains(&j))
                        .then_some(*v)
                })
                .collect(),
        );
        if j == 0 || j + 1 == samples {
            let name = if j == 0 { "rail_left" } else { "rail_right" };
            boundary_extrude::install_edge_role(&mut result, name, &pairs);
            result.vertex_roles.insert(name.into(), vertices.clone());
        }
    }
    let tips = if closed {
        vec![]
    } else {
        vec![row[0], row[n - 1]]
    };
    result.vertex_roles.insert("tips".into(), tips.clone());
    let tip_pairs = result
        .topology
        .edges
        .values()
        .filter(|e| {
            e.vertices.iter().any(|v| tips.contains(v)) && band_edges.contains(&key(e.vertices))
        })
        .map(|e| key(e.vertices))
        .collect();
    boundary_extrude::install_edge_role(&mut result, "tips", &tip_pairs);
    Ok(result)
}
