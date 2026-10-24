//! Emit shoulders, route bands and corner patches, then audit the replacement.
use super::*;

pub(super) fn build_faces(
    source: &PolyMesh,
    params: &Params,
    route: &RouteTopology,
    sections: RouteSections,
) -> Result<RouteFaces, ModelError> {
    let row = &route.row;
    let closed = route.closed;
    let controls = &route.controls;
    let station_count = row.len();
    let segment_count = route.sides.len();
    let profile_samples = params.profile.len();
    let corners = &route.corners;
    let corner_indices = &route.corner_indices;
    let collar = &route.collar;
    let sides = &route.sides;
    let rails = &route.rails;
    let has_uv1 = route.has_uv1;
    let has_color = route.has_color;
    let shared_colors = &route.shared_colors;
    let base = &source.faces[collar.first().unwrap()];
    let RouteSections {
        mut mesh,
        mut target_positions,
        mut colors,
        incoming,
        outgoing,
        fractions,
    } = sections;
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
    .map(|name| (name.into(), vec![]))
    .collect();
    let mut provenance = BTreeMap::new();
    let mut band_edges = BTreeSet::new();
    let mut policies = BTreeMap::new();
    for &o in collar {
        let parent = &source.faces[&o];
        let mut vertices = parent.vertices.clone();
        let mut uv = parent.corner_uvs.clone();
        let mut uv1 = source.game_attributes.uv1.get(&o).cloned();
        let mut color = source.game_attributes.colors.get(&o).cloned();
        for (k, &v) in parent.vertices.iter().enumerate() {
            let Some(i) = row.iter().position(|w| *w == v) else {
                continue;
            };
            if !closed && (i == 0 || i + 1 == station_count) {
                continue;
            }
            if let Some(corner) = corners.get(&i) {
                let q = corner
                    .owners
                    .iter()
                    .position(|w| *w == o)
                    .ok_or_else(|| unsupported("quad route corner ownership"))?;
                let j = if q == 0 {
                    corner.inner_profile_index
                } else {
                    profile_samples - 1 - corner.inner_profile_index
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
                let seg = if sides[(i + segment_count - 1) % segment_count].contains(&o) {
                    (i + segment_count - 1) % segment_count
                } else {
                    i % segment_count
                };
                let side = sides[seg]
                    .iter()
                    .position(|w| *w == o)
                    .ok_or_else(|| unsupported("quad route shoulder owner"))?;
                let j = if side == 0 { 0 } else { profile_samples - 1 };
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
            &target_positions,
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
                    target_positions: &BTreeMap<VertexId, [f64; 3]>,
                    colors: &BTreeMap<VertexId, [f32; 4]>|
     -> Result<FaceId, ModelError> {
        let (id, _) = add_checked_face(
            mesh,
            vertices.clone(),
            vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
            base,
            target_positions,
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
                    .map(|v| colors.get(v).copied().unwrap_or_else(|| shared_colors[v]))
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
    for i in 0..segment_count {
        let k = (i + 1) % station_count;
        let a = source_normal(source, sides[i][0])?;
        let b = source_normal(source, sides[i][1])?;
        let normal = std::array::from_fn(|k| a[k] + b[k]);
        for corners in transition_cells(
            &controls.active_samples[i],
            &controls.active_samples[k],
            profile_samples,
        ) {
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
                &target_positions,
                &colors,
            )?;
            let lo = corners.iter().map(|c| c.1).min().unwrap();
            let hi = corners.iter().map(|c| c.1).max().unwrap();
            band_profiles.push((id, lo, hi));
            if !closed && (i == 0 || i + 1 == segment_count) {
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
    for (&i, corner) in corners {
        let mut boundary = incoming[i].clone();
        boundary.extend(outgoing[i][1..profile_samples - 1].iter().rev());
        let count = boundary.len();
        let points = boundary
            .iter()
            .map(|v| target_positions[v])
            .collect::<Vec<_>>();
        let mid_in = target_positions[&incoming[i][profile_samples / 2]];
        let mid_out = target_positions[&outgoing[i][profile_samples / 2]];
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
                outgoing[i][profile_samples / 2]
            } else {
                incoming[i][profile_samples / 2]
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
        let normal = std::array::from_fn(|k| normals.iter().map(|normal| normal[k]).sum());
        let mut rings = vec![];
        for (index, &r) in params.corner_support.iter().enumerate() {
            let mut ring = vec![];
            for (j, p) in points.iter().enumerate() {
                let id = add_sampled_vertex(
                    &mut mesh,
                    &mut target_positions,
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
                orient_to_normal(&mut v, &target_positions, normal);
                let id = emit(
                    &mut mesh,
                    v,
                    normal,
                    corner.owners.clone(),
                    "corner_support",
                    &target_positions,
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
            orient_to_normal(&mut v, &target_positions, normal);
            let id = emit(
                &mut mesh,
                v,
                normal,
                corner.owners.clone(),
                "junction",
                &target_positions,
                &colors,
            )?;
            corner_faces.push((i, id));
        } else {
            let id =
                add_sampled_vertex(&mut mesh, &mut target_positions, center, controls.widths[i])?;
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
                orient_to_normal(&mut v, &target_positions, normal);
                let f = emit(
                    &mut mesh,
                    v,
                    normal,
                    corner.owners.clone(),
                    "junction",
                    &target_positions,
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
                key([
                    incoming[i][profile_samples - 1 - corner.inner_profile_index],
                    v,
                ]),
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
    boundary_resample::audit(&mesh, &target_positions, &roles["faces"])?;
    spatial::reject_intersections_with_positions(&mesh, &target_positions)?;
    Ok(RouteFaces {
        mesh,
        roles,
        provenance,
        incoming,
        outgoing,
        support_vertices,
        center_vertices,
        corner_vertices,
        support_pairs,
        support_vertex_roles,
        support_edge_roles,
    })
}
