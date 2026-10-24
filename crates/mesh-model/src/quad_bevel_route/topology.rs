//! Validate the source route, corner neighborhoods, collar and shared fields.
use super::*;

pub(super) fn prepare(
    source: &PolyMesh,
    edges: &[EdgeId],
    params: &Params,
) -> Result<RouteTopology, ModelError> {
    if source.edges.len() > 32768 {
        return Err(unsupported("quad route source edge budget exceeded"));
    }
    boundary_extrude::source_budget(source)?;
    let (row, closed) = quad_chain_bevel::ordered(source, edges)?;
    let controls = quad_bevel_route_controls::resolve(source, &row, closed, params)?;
    let station_count = row.len();
    let segment_count = edges.len();
    let profile_samples = params.profile.len();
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
        || params.profile[1..profile_samples - 1]
            .iter()
            .any(|p| p[0] + p[1] >= 1.)
    {
        return Err(invalid(
            "quad route needs strictly progressing convex profile weights and strictly interior intermediate samples",
        ));
    }
    let mut corners = BTreeMap::new();
    for i in 0..station_count {
        if !closed && (i == 0 || i + 1 == station_count) {
            continue;
        }
        let center = row[i];
        let prev = row[(i + station_count - 1) % station_count];
        let next = row[(i + 1) % station_count];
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
        let inner_profile_index = if prev == radial[0] {
            profile_samples - 1
        } else {
            0
        };
        if controls.active_samples[i].len() != profile_samples
            || (!closed && (i < 2 || i + 2 >= station_count))
        {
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
                inner_profile_index,
            },
        );
    }
    if corners.len() > 16 {
        return Err(unsupported("quad route supports at most sixteen corners"));
    }
    if !corners.is_empty()
        && (params.pole_offset > 1 || profile_samples == 3 && params.pole_offset != 0)
    {
        return Err(invalid(
            "quad route pole_offset must be zero or one; three-sample patches require zero",
        ));
    }
    if !corners.is_empty()
        && profile_samples == 3
        && params.corner_support.is_empty()
        && params.corner_bias != 0.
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
            || controls
                .end_poles
                .iter()
                .any(|p| i == station_count - 2 - p)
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
                || closed && station_count - d < 3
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
    let extra = corners.len() * (2 * (profile_samples - 1) * (params.corner_support.len() + 1) + 1);
    if source.edges.len() > 32768
        || source
            .vertices
            .len()
            .saturating_add(station_count * profile_samples + extra)
            > 16384
        || source
            .faces
            .len()
            .saturating_add(segment_count * (profile_samples + 2) + extra)
            > 4096
    {
        return Err(unsupported(
            "quad route source/output resource bounds exceeded",
        ));
    }
    let row_set = row.iter().copied().collect::<BTreeSet<_>>();
    let mut collar = BTreeSet::new();
    let mut sides = vec![];
    let mut rails = vec![[[row[0]; 2]; 2]; segment_count];
    for i in 0..segment_count {
        let a = row[i];
        let b = row[(i + 1) % station_count];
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
    for i in 0..station_count {
        if corners.contains_key(&i) || !closed && (i == 0 || i + 1 == station_count) {
            continue;
        }
        let before = (i + segment_count - 1) % segment_count;
        let after = i % segment_count;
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
        if !closed && (v == row[0] || v == row[station_count - 1]) {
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
    let mut shared_colors = BTreeMap::new();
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
                if shared_colors.insert(v, c).is_some_and(|old| old != c) {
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
    Ok(RouteTopology {
        row,
        closed,
        controls,
        corners,
        corner_indices,
        collar,
        sides,
        rails,
        has_uv1,
        has_color,
        shared_colors,
    })
}
