//! Connected, bounded two-arm quad collars with one miter or patch junction.
use super::*;
use quad_chain_bevel::{add_checked_face, source_normal};

pub use super::quad_corner_bevel::{Junction, Params};

use super::quad_corner_bevel::{blend, sample};
fn length(v: [f64; 3]) -> f64 {
    dot(v, v).sqrt()
}

/// Replace two connected quad-cage arms in one atomic plan. The selected open
/// path has exactly one adjacent-edge turn, with 2..62 edges per arm and at most
/// 64 total. All other interior vertices use opposite source edges and complete
/// valence-four collars. Endpoints and outside attachments remain fixed.
/// Center geometry uses the corner primitive's bilinear miter/patch rule;
/// ordinary arm sections use physical transverse-rail setback. The two metrics
/// are explicit local samples, not geodesic offsets or analytic fillets.
pub fn build(
    source: &PolyMesh,
    edges: &[EdgeId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    if source.edges.len() > 32768 {
        return Err(unsupported("connected bevel source edge budget exceeded"));
    }
    boundary_extrude::source_budget(source)?;
    let s = params.profile.len();
    if !params.width.is_finite()
        || params.width <= 0.
        || !(2..=17).contains(&s)
        || params.profile.first() != Some(&[1., 0.])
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
            "connected quad bevel requires positive finite width and 2..17 strictly progressing convex profile samples from [1,0] to [0,1]",
        ));
    }
    if params.junction == Junction::Patch
        && (s < 3 || params.profile[1..s - 1].iter().any(|p| p[0] + p[1] >= 1.))
    {
        return Err(invalid(
            "connected quad patch requires at least three samples and strictly interior intermediate profile weights",
        ));
    }
    let (path, closed) = quad_chain_bevel::ordered(source, edges)?;
    if closed {
        return Err(unsupported("connected bevel requires an open path"));
    }
    let corners = (1..path.len() - 1)
        .filter(|&i| {
            source.faces.values().any(|f| {
                f.vertices.contains(&path[i - 1])
                    && f.vertices.contains(&path[i])
                    && f.vertices.contains(&path[i + 1])
            })
        })
        .collect::<Vec<_>>();
    if corners.len() != 1 {
        return Err(unsupported(
            "connected bevel requires exactly one adjacent-edge corner",
        ));
    }
    let corner = corners[0];
    if corner < 2 || path.len() - 1 - corner < 2 {
        return Err(unsupported(
            "connected bevel requires at least two selected edges on each arm",
        ));
    }
    let center = path[corner];
    let corner_edges = [path[corner - 1], path[corner + 1]].map(|v| {
        *source
            .edges
            .iter()
            .find(|(_, e)| key(e.vertices) == key([center, v]))
            .unwrap()
            .0
    });
    let selected = corner_edges
        .iter()
        .map(|id| &source.edges[id])
        .collect::<Vec<_>>();
    let common = selected[0]
        .vertices
        .iter()
        .copied()
        .filter(|v| selected[1].vertices.contains(v))
        .collect::<Vec<_>>();
    if common.len() != 1 {
        return Err(unsupported(
            "connected quad bevel edges must share exactly one center",
        ));
    }
    let center = common[0];
    let tips = selected
        .iter()
        .map(|e| *e.vertices.iter().find(|&&v| v != center).unwrap())
        .collect::<BTreeSet<_>>();
    if source.vertices.len().saturating_add(path.len() * s) > 16384
        || source.faces.len().saturating_add(edges.len() * (s + 2) + s) > 4096
    {
        return Err(unsupported(
            "connected quad bevel exceeds source/output resource bounds",
        ));
    }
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
            "connected quad bevel requires a complete valence-four center star",
        ));
    }
    let mut quadrants = BTreeMap::new();
    for &id in &incident {
        let f = &source.faces[&id];
        if f.vertices.len() != 4 || !f.hole_starts.is_empty() {
            return Err(unsupported(
                "connected quad bevel center star must contain only quads",
            ));
        }
        let k = f.vertices.iter().position(|&v| v == center).unwrap();
        quadrants.insert(
            f.vertices[(k + 1) % 4],
            (id, f.vertices[(k + 2) % 4], f.vertices[(k + 3) % 4]),
        );
    }
    if quadrants.len() != 4 {
        return Err(unsupported(
            "connected quad bevel requires an oriented disk star",
        ));
    }
    let inner = quadrants
        .iter()
        .find(|(a, (_, _, b))| tips.contains(a) && tips.contains(b))
        .map(|(&a, _)| a)
        .ok_or_else(|| {
            unsupported("connected quad bevel selected edges must be adjacent, not opposite")
        })?;
    let mut radial = vec![inner];
    let mut owners = vec![];
    let mut outer = vec![];
    for i in 0..4 {
        let &(owner, opposite, next) = quadrants.get(&radial[i]).ok_or_else(|| {
            unsupported("connected quad bevel star is not connected and oriented")
        })?;
        owners.push(owner);
        outer.push(opposite);
        radial.push(next);
    }
    if radial[4] != radial[0]
        || radial[..4]
            .iter()
            .copied()
            .chain(outer.iter().copied())
            .collect::<BTreeSet<_>>()
            .len()
            != 8
    {
        return Err(unsupported(
            "connected quad bevel requires a simple eight-vertex outer star boundary",
        ));
    }
    radial.pop();
    let mut arms = [
        path[..=corner].iter().rev().copied().collect::<Vec<_>>(),
        path[corner..].to_vec(),
    ];
    if arms[0][1] != radial[0] {
        arms.swap(0, 1);
    }
    let mut collar = owners.iter().copied().collect::<BTreeSet<_>>();
    let mut sides: [Vec<[FaceId; 2]>; 2] = [vec![], vec![]];
    let mut rails: [Vec<[VertexId; 2]>; 2] = [vec![], vec![]];
    let all_chain = path.iter().copied().collect::<BTreeSet<_>>();
    for arm in 0..2 {
        let n = arms[arm].len();
        let mut rail_options = vec![[None; 2]; n];
        for i in 0..n - 1 {
            let a = arms[arm][i];
            let b = arms[arm][i + 1];
            let mut adjacent = [None; 2];
            for (&owner, f) in &source.faces {
                for (j, k) in f.boundary_corner_pairs()? {
                    if key([f.vertices[j], f.vertices[k]]) != key([a, b]) {
                        continue;
                    }
                    if f.vertices.len() != 4 || !f.hole_starts.is_empty() {
                        return Err(unsupported("connected bevel collar requires quads"));
                    }
                    let side = usize::from(f.vertices[j] != a);
                    if adjacent[side].replace(owner).is_some() {
                        return Err(unsupported("connected bevel requires two oriented owners"));
                    }
                    collar.insert(owner);
                    let r = if side == 0 {
                        [f.vertices[(j + 3) % 4], f.vertices[(j + 2) % 4]]
                    } else {
                        [f.vertices[(j + 2) % 4], f.vertices[(j + 3) % 4]]
                    };
                    for (index, v) in [(i, r[0]), (i + 1, r[1])] {
                        if index == 0 {
                            continue;
                        }
                        if all_chain.contains(&v)
                            || rail_options[index][side].is_some_and(|old| old != v)
                        {
                            return Err(unsupported(
                                "connected bevel requires consistent transverse rails away from corner",
                            ));
                        }
                        rail_options[index][side] = Some(v);
                    }
                }
            }
            let [Some(left), Some(right)] = adjacent else {
                return Err(unsupported("connected bevel requires two owners per edge"));
            };
            sides[arm].push([left, right]);
        }
        rails[arm] = rail_options
            .into_iter()
            .enumerate()
            .map(|(i, r)| {
                if i == 0 {
                    Ok([center, center])
                } else {
                    match r {
                        [Some(a), Some(b)] => Ok([a, b]),
                        _ => Err(unsupported("missing connected bevel rails")),
                    }
                }
            })
            .collect::<Result<Vec<_>, _>>()?;
    }
    // Every moved source vertex has its entire incident star inside this collar.
    for &v in &path[1..path.len() - 1] {
        let incident = source
            .faces
            .iter()
            .filter_map(|(&id, f)| f.vertices.contains(&v).then_some(id))
            .collect::<BTreeSet<_>>();
        if incident.len() != 4
            || !incident.is_subset(&collar)
            || source
                .edges
                .values()
                .filter(|e| e.vertices.contains(&v))
                .count()
                != 4
        {
            return Err(unsupported(
                "connected bevel interiors require complete valence-four stars",
            ));
        }
    }
    // Repeated source owners are permitted only in the center star. This prevents
    // arms from touching again or consuming the same remote shoulder.
    let mut counts = BTreeMap::new();
    for side in sides.iter().flatten() {
        for &owner in side {
            *counts.entry(owner).or_insert(0usize) += 1;
        }
    }
    if counts
        .iter()
        .any(|(id, &n)| n > 1 && (!owners.contains(id) || n > 2))
    {
        return Err(unsupported(
            "connected bevel arms overlap outside their junction",
        ));
    }
    let base = &source.faces[&owners[0]];
    let has_uv1 = source.game_attributes.uv1.contains_key(&owners[0]);
    let has_color = source.game_attributes.colors.contains_key(&owners[0]);
    let mut shared_colors = BTreeMap::new();
    for &owner in &collar {
        let f = &source.faces[&owner];
        if f.material != base.material
            || f.shading != base.shading
            || source.game_attributes.uv1.contains_key(&owner) != has_uv1
            || source.game_attributes.colors.contains_key(&owner) != has_color
        {
            return Err(unsupported(
                "connected quad bevel requires uniform material/shading and channel presence across its star",
            ));
        }
        if let Some(colors) = source.game_attributes.colors.get(&owner) {
            for (&v, &color) in f.vertices.iter().zip(colors) {
                if shared_colors
                    .insert(v, color)
                    .is_some_and(|old| old != color)
                {
                    return Err(unsupported(
                        "connected quad bevel cannot merge conflicting shared-vertex colors",
                    ));
                }
            }
        }
    }
    for &e in edges {
        if source.edges[&e].seam || source.edges[&e].crease != 0. {
            return Err(unsupported(
                "connected quad bevel rejects seam/crease on retired selected edges",
            ));
        }
    }
    let samples = owners
        .iter()
        .map(|&owner| sample(source, owner, center, params.width))
        .collect::<Result<Vec<_>, _>>()?;
    let c = source.vertices[&center].map(f64::from);
    let mut mesh = source.clone();
    for &id in &collar {
        mesh.faces.remove(&id);
        mesh.game_attributes.uv1.remove(&id);
        mesh.game_attributes.colors.remove(&id);
    }
    mesh.vertices.remove(&center);
    let mut targets = BTreeMap::new();
    let mut colors = BTreeMap::new();
    let mut rows = [vec![], vec![]];
    let mut new_point = |mesh: &mut PolyMesh,
                         position: [f64; 3],
                         color: Option<[f32; 4]>|
     -> Result<VertexId, ModelError> {
        let id = add_vertex(mesh, boundary_extrude::represented(position, params.width)?)?;
        targets.insert(id, position);
        if let Some(value) = color {
            colors.insert(id, value);
        }
        Ok(id)
    };
    for (j, p) in params.profile.iter().enumerate() {
        let q = 1. - p[0] - p[1];
        for arm in 0..2 {
            if arm == 1 && (params.junction == Junction::Miter || j == 0 || j + 1 == s) {
                rows[1].push(rows[0][j]);
                continue;
            }
            let side = if arm == 0 { 3 } else { 1 };
            let position = std::array::from_fn(|k| {
                c[k] + p[0] * (samples[0].position[k] - c[k])
                    + p[1] * (samples[2].position[k] - c[k])
                    + if params.junction == Junction::Patch {
                        0.5 * q * (samples[side].position[k] - c[k])
                    } else {
                        0.
                    }
            });
            let color = if has_color {
                Some(blend(
                    &[
                        samples[0].color.unwrap(),
                        samples[2].color.unwrap(),
                        if params.junction == Junction::Patch {
                            blend(
                                &[shared_colors[&center], samples[side].color.unwrap()],
                                &[0.5, 0.5],
                            )?
                        } else {
                            shared_colors[&center]
                        },
                    ],
                    &[p[0], p[1], q],
                )?)
            } else {
                None
            };
            rows[arm].push(new_point(&mut mesh, position, color)?);
        }
    }
    let mut sections: [Vec<Vec<VertexId>>; 2] = [vec![rows[0].clone()], vec![rows[1].clone()]];
    let mut fractions: [Vec<[f64; 2]>; 2] =
        [vec![[0., 0.]; arms[0].len()], vec![[0., 0.]; arms[1].len()]];
    for arm in 0..2 {
        for i in 1..arms[arm].len() {
            let v = arms[arm][i];
            if i + 1 == arms[arm].len() {
                sections[arm].push(vec![v; s]);
                continue;
            }
            let c = source.vertices[&v].map(f64::from);
            let directions = rails[arm][i].map(|r| {
                std::array::from_fn::<_, 3, _>(|k| f64::from(source.vertices[&r][k]) - c[k])
            });
            for side in 0..2 {
                let d = length(directions[side]);
                if !d.is_finite() || params.width >= 0.5 * d {
                    return Err(unsupported(
                        "connected bevel width exceeds transverse rail bound",
                    ));
                }
                fractions[arm][i][side] = params.width / d;
            }
            let mut section = vec![];
            for p in &params.profile {
                let position = std::array::from_fn(|k| {
                    c[k] + p[0] * fractions[arm][i][arm] * directions[arm][k]
                        + p[1] * fractions[arm][i][1 - arm] * directions[1 - arm][k]
                });
                let id = add_vertex(
                    &mut mesh,
                    boundary_extrude::represented(position, params.width)?,
                )?;
                targets.insert(id, position);
                if has_color {
                    let center_color = shared_colors[&v];
                    let mut side_colors = vec![];
                    for side in 0..2 {
                        let owner = sides[arm][i - 1][side];
                        side_colors.push(quad_chain_bevel::sampled(
                            source,
                            owner,
                            &source.game_attributes.colors[&owner],
                            v,
                            rails[arm][i][side],
                            fractions[arm][i][side],
                        )?);
                    }
                    colors.insert(
                        id,
                        blend(
                            &[center_color, side_colors[arm], side_colors[1 - arm]],
                            &[1. - p[0] - p[1], p[0], p[1]],
                        )?,
                    );
                }
                section.push(id);
            }
            sections[arm].push(section);
            mesh.vertices.remove(&v);
        }
    }
    let mut roles: BTreeMap<String, Vec<FaceId>> = [
        "faces",
        "bevel",
        "shoulders",
        "tips",
        "junction",
        "arm_a",
        "arm_b",
    ]
    .into_iter()
    .map(|x| (x.into(), vec![]))
    .collect();
    let mut provenance = BTreeMap::new();
    let mut band_edges = BTreeSet::new();
    let mut policies = BTreeMap::new();
    // Replace each source shoulder once, substituting all affected corners in
    // its own chart. The inner corner quad can contain three moved corners.
    for &owner in &collar {
        let parent = &source.faces[&owner];
        let mut vertices = parent.vertices.clone();
        let mut uv = parent.corner_uvs.clone();
        let mut uv1 = source.game_attributes.uv1.get(&owner).cloned();
        let mut color = source.game_attributes.colors.get(&owner).cloned();
        for (j, &v) in parent.vertices.iter().enumerate() {
            if v == center {
                let quadrant = owners.iter().position(|&o| o == owner).unwrap();
                let endpoint = if quadrant == 0 { 0 } else { s - 1 };
                vertices[j] = rows[0][endpoint];
                let sampled = &samples[if quadrant == 0 { 0 } else { 2 }];
                if quadrant == 0 || quadrant == 2 {
                    uv[j] = sampled.uv;
                    if let Some(field) = &mut uv1 {
                        field[j] = sampled.uv1.unwrap();
                    }
                }
                if let Some(field) = &mut color {
                    field[j] = sampled.color.unwrap();
                }
                continue;
            }
            for arm in 0..2 {
                let Some(i) = arms[arm].iter().position(|&w| w == v) else {
                    continue;
                };
                if i == 0 || i + 1 == arms[arm].len() {
                    continue;
                }
                let segment = if sides[arm][i - 1].contains(&owner) {
                    i - 1
                } else {
                    i
                };
                let side = sides[arm][segment]
                    .iter()
                    .position(|&o| o == owner)
                    .ok_or_else(|| unsupported("connected bevel invalid shoulder owner"))?;
                let endpoint = if side == arm { 0 } else { s - 1 };
                vertices[j] = sections[arm][i][endpoint];
                let rail = rails[arm][i][side];
                let t = fractions[arm][i][side];
                uv[j] = quad_chain_bevel::sampled(source, owner, &parent.corner_uvs, v, rail, t)?;
                if let Some(field) = &mut uv1 {
                    field[j] = quad_chain_bevel::sampled(
                        source,
                        owner,
                        &source.game_attributes.uv1[&owner],
                        v,
                        rail,
                        t,
                    )?;
                }
                if let Some(field) = &mut color {
                    field[j] = colors[&vertices[j]];
                }
                let old = source
                    .edges
                    .values()
                    .find(|e| key(e.vertices) == key([v, rail]))
                    .unwrap();
                policies.insert(key([vertices[j], rail]), (old.seam, old.crease));
            }
        }
        let (id, _) = add_checked_face(
            &mut mesh,
            vertices,
            uv,
            parent,
            &targets,
            source_normal(source, owner)?,
        )?;
        if let Some(field) = uv1 {
            mesh.game_attributes.uv1.insert(id, field);
        }
        if let Some(field) = color {
            mesh.game_attributes.colors.insert(id, field);
        }
        roles.get_mut("faces").unwrap().push(id);
        roles.get_mut("shoulders").unwrap().push(id);
        provenance.insert(id, vec![owner]);
    }
    let normals = owners
        .iter()
        .map(|&id| source_normal(source, id))
        .collect::<Result<Vec<_>, _>>()?;
    for arm in 0..2 {
        for i in 0..arms[arm].len() - 1 {
            let adjacent = sides[arm][i];
            let normal_a = source_normal(source, adjacent[0])?;
            let normal_b = source_normal(source, adjacent[1])?;
            let normal = std::array::from_fn(|k| normal_a[k] + normal_b[k]);
            for j in 0..s - 1 {
                let mut vertices = vec![
                    sections[arm][i][j],
                    sections[arm][i + 1][j],
                    sections[arm][i + 1][j + 1],
                    sections[arm][i][j + 1],
                ];
                if arm == 0 {
                    vertices.reverse();
                }
                let (id, keep) = add_checked_face(
                    &mut mesh,
                    vertices.clone(),
                    vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
                    base,
                    &targets,
                    normal,
                )?;
                if has_uv1 {
                    mesh.game_attributes
                        .uv1
                        .insert(id, mesh.faces[&id].corner_uvs.clone());
                }
                if has_color {
                    mesh.game_attributes.colors.insert(
                        id,
                        keep.iter()
                            .map(|&k| {
                                colors
                                    .get(&vertices[k])
                                    .copied()
                                    .unwrap_or_else(|| shared_colors[&vertices[k]])
                            })
                            .collect(),
                    );
                }
                for k in 0..4 {
                    if vertices[k] != vertices[(k + 1) % 4] {
                        band_edges.insert(key([vertices[k], vertices[(k + 1) % 4]]));
                    }
                }
                for role in ["faces", "bevel", if arm == 0 { "arm_a" } else { "arm_b" }] {
                    roles.get_mut(role).unwrap().push(id);
                }
                if i + 2 == arms[arm].len() {
                    roles.get_mut("tips").unwrap().push(id);
                }
                roles.entry(format!("profile_{j}")).or_default().push(id);
                provenance.insert(id, adjacent.to_vec());
            }
        }
    }
    if params.junction == Junction::Patch {
        let normal = std::array::from_fn(|k| normals.iter().map(|n| n[k]).sum());
        for j in 0..s - 1 {
            let vertices = vec![rows[0][j], rows[1][j], rows[1][j + 1], rows[0][j + 1]];
            let (id, keep) = add_checked_face(
                &mut mesh,
                vertices.clone(),
                vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
                base,
                &targets,
                normal,
            )?;
            if has_uv1 {
                mesh.game_attributes
                    .uv1
                    .insert(id, mesh.faces[&id].corner_uvs.clone());
            }
            if has_color {
                mesh.game_attributes
                    .colors
                    .insert(id, keep.iter().map(|&k| colors[&vertices[k]]).collect());
            }
            for k in 0..4 {
                if vertices[k] != vertices[(k + 1) % 4] {
                    band_edges.insert(key([vertices[k], vertices[(k + 1) % 4]]));
                }
            }
            for role in ["faces", "bevel", "junction"] {
                roles.get_mut(role).unwrap().push(id);
            }
            roles.entry(format!("profile_{j}")).or_default().push(id);
            provenance.insert(id, owners.clone());
        }
    }
    for &v in &radial[2..] {
        let old = source
            .edges
            .values()
            .find(|e| key(e.vertices) == key([center, v]))
            .unwrap();
        policies.insert(key([rows[0][s - 1], v]), (old.seam, old.crease));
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
    for (&id, old) in &source.edges {
        if let Some(retained) = mesh.edges.get(&id)
            && old != retained
        {
            return Err(unsupported(
                "connected quad bevel changed retained edge policy",
            ));
        }
    }
    boundary_resample::audit(&mesh, &targets, &roles["faces"])?;
    spatial::reject_intersections_with_positions(&mesh, &targets)?;
    let mut result = detail_plan::finish(source, mesh, roles, provenance)?;
    for j in 0..s {
        let mut vertices = sections
            .iter()
            .flatten()
            .map(|section| section[j])
            .collect::<Vec<_>>();
        vertices.sort();
        vertices.dedup();
        let mut pairs = BTreeSet::new();
        for arm in &sections {
            for stations in arm.windows(2) {
                pairs.insert(key([stations[0][j], stations[1][j]]));
            }
        }
        if rows[0][j] != rows[1][j] {
            pairs.insert(key([rows[0][j], rows[1][j]]));
        }
        result.vertex_roles.insert(format!("profile_{j}"), vertices);
        boundary_extrude::install_edge_role(&mut result, &format!("profile_{j}"), &pairs);
        result.vertex_roles.insert(
            format!("junction_profile_{j}"),
            if rows[0][j] == rows[1][j] {
                vec![rows[0][j]]
            } else {
                vec![rows[0][j], rows[1][j]]
            },
        );
    }
    for (name, j) in [("rail_inner", 0), ("rail_outer", s - 1)] {
        let vertices = result.vertex_roles[&format!("profile_{j}")].clone();
        result.vertex_roles.insert(name.into(), vertices);
        let pairs = (0..2)
            .flat_map(|arm| (0..sections[arm].len() - 1).map(move |i| (arm, i)))
            .map(|(arm, i)| key([sections[arm][i][j], sections[arm][i + 1][j]]))
            .collect();
        boundary_extrude::install_edge_role(&mut result, name, &pairs);
    }
    let tips = arms.iter().map(|a| *a.last().unwrap()).collect::<Vec<_>>();
    result.vertex_roles.insert("tips".into(), tips.clone());
    for (name, &tip) in ["start", "end"].iter().zip(&tips) {
        result.vertex_roles.insert((*name).into(), vec![tip]);
    }
    let pairs = band_edges
        .into_iter()
        .filter(|p| p.iter().any(|v| tips.contains(v)))
        .collect();
    boundary_extrude::install_edge_role(&mut result, "tips", &pairs);
    Ok(result)
}
