//! Constant-width cyclic grooves/ribs with an integrated, independently editable island.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CornerStyle {
    Miter,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub anchor: [f32; 3],
    pub tangent: [f32; 3],
    /// Simple cyclic centerline, 3..32 samples; do not repeat the first point.
    pub path: Vec<[f32; 2]>,
    pub width: f32,
    pub corner: CornerStyle,
    pub feature: path_feature::Feature,
    pub name: String,
}

fn delta(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}
fn dot2(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn rounded<const N: usize>(p: [f64; N], scale: f64) -> Result<[f32; N], ModelError> {
    let q = p.map(|v| v as f32);
    if p.iter().zip(q).any(|(a, b)| {
        !b.is_finite() || a.abs() > scale * 1e8 || (a - f64::from(b)).abs() > scale * 2e-6
    }) {
        return Err(unsupported(
            "closed path feature dimension-relative f32 precision bound",
        ));
    }
    Ok(q)
}

/// Return matched CCW outer/inner rings. Check both the exact represented loops
/// and progression of each offset segment; simple final loops alone would permit
/// an over-wide offset to turn inside out.
fn footprint(p: &Params) -> Result<[Vec<[f32; 2]>; 2], ModelError> {
    if !(3..=32).contains(&p.path.len()) {
        return Err(invalid("closed path feature requires 3..32 cyclic samples"));
    }
    if !p.width.is_finite() || p.width <= 0. {
        return Err(invalid(
            "closed path feature width must be finite and positive",
        ));
    }
    let points = profile_pocket::outline(&ProfileShape::Polygon {
        points: p.path.clone(),
    })?;
    let n = points.len();
    let mut scale = f64::from(p.width);
    let mut directions = Vec::with_capacity(n);
    for i in 0..n {
        let d = delta(points[(i + 1) % n].map(f64::from), points[i].map(f64::from));
        let length = dot2(d, d).sqrt();
        scale = scale.min(length);
        directions.push(d.map(|v| v / length));
    }
    let normals = directions.iter().map(|d| [-d[1], d[0]]).collect::<Vec<_>>();
    let half = f64::from(p.width) * 0.5;
    let mut sides = [Vec::with_capacity(n), Vec::with_capacity(n)];
    for i in 0..n {
        let prev = (i + n - 1) % n;
        let denominator = 1. + dot2(directions[prev], directions[i]);
        if denominator <= 0. {
            return Err(invalid("closed path feature reverses at a corner"));
        }
        let offset: [f64; 2] =
            std::array::from_fn(|k| half * (normals[prev][k] + normals[i][k]) / denominator);
        if dot2(offset, offset).sqrt() > 4. * half {
            return Err(unsupported(
                "closed path feature miter exceeds four half-widths",
            ));
        }
        let point = points[i].map(f64::from);
        sides[0].push(std::array::from_fn(|k| point[k] - offset[k]));
        sides[1].push(std::array::from_fn(|k| point[k] + offset[k]));
    }
    for side in &sides {
        for i in 0..n {
            let d = delta(side[(i + 1) % n], side[i]);
            if dot2(d, directions[i]) <= 0. {
                return Err(invalid(
                    "closed path offset collapses or reverses a segment",
                ));
            }
            scale = scale.min(dot2(d, d).sqrt());
        }
    }
    let sides = sides.map(|side| {
        side.into_iter()
            .map(|v| rounded(v, scale))
            .collect::<Result<Vec<_>, _>>()
    });
    let [outer, inner] = sides;
    let [outer, inner] = [outer?, inner?];
    for side in [&outer, &inner] {
        for i in 0..n {
            if dot2(
                delta(side[(i + 1) % n].map(f64::from), side[i].map(f64::from)),
                directions[i],
            ) <= 0.
            {
                return Err(invalid("represented closed path offset reverses a segment"));
            }
        }
    }
    let annulus = outer
        .iter()
        .copied()
        .chain(inner.iter().rev().copied())
        .collect::<Vec<_>>();
    profile::check(&annulus, &[0..n, n..2 * n])?;
    Ok([outer, inner])
}

/// Install a subset/reordering of a source face's original corners, preserving
/// their exact field values. Newly generated corners use the audited affine chart.
fn copy_corners(
    source: &PolyMesh,
    mesh: &mut PolyMesh,
    from: FaceId,
    to: FaceId,
    indices: &[usize],
) {
    let sf = &source.faces[&from];
    mesh.faces.get_mut(&to).unwrap().corner_uvs =
        indices.iter().map(|&i| sf.corner_uvs[i]).collect();
    if let Some(values) = source.game_attributes.uv1.get(&from) {
        mesh.game_attributes
            .uv1
            .insert(to, indices.iter().map(|&i| values[i]).collect());
    }
    if let Some(values) = source.game_attributes.colors.get(&from) {
        mesh.game_attributes
            .colors
            .insert(to, indices.iter().map(|&i| values[i]).collect());
    }
}

pub(crate) fn build(
    source: &PolyMesh,
    face: FaceId,
    p: &Params,
) -> Result<OperationPlan, ModelError> {
    if p.name.is_empty()
        || p.name.len() > 64
        || !p
            .name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
    {
        return Err(invalid(
            "closed path feature name requires 1..64 ASCII alphanumeric/_.- bytes",
        ));
    }
    let displacement = match p.feature {
        path_feature::Feature::Groove { depth } => -f64::from(depth),
        path_feature::Feature::Rib { height } => f64::from(height),
    };
    if !displacement.is_finite()
        || displacement == 0.
        || match p.feature {
            path_feature::Feature::Groove { depth } => depth <= 0.,
            path_feature::Feature::Rib { height } => height <= 0.,
        }
    {
        return Err(invalid(
            "closed path feature depth/height must be finite and positive",
        ));
    }
    validate(source)?;
    if source.faces.len() > 4096 || triangulate(source)?.mesh.triangles.len() > 16384 {
        return Err(unsupported(
            "closed path feature source exceeds 4096 faces or 16384 triangles",
        ));
    }
    solid_orientation::certify(source)?;
    let frame = profile_pocket::frame(source, face, p.anchor, p.tangent)?;
    let [outer, inner] = footprint(p)?;
    let n = outer.len();
    let sf = &source.faces[&face];
    if sf.hole_names.iter().any(|name| name == &p.name) {
        return Err(invalid(
            "closed path feature name already exists on source face",
        ));
    }
    let mut scale = displacement.abs().min(f64::from(p.width));
    for ring in [&outer, &inner] {
        for i in 0..n {
            let d = delta(ring[i].map(f64::from), ring[(i + 1) % n].map(f64::from));
            scale = scale.min(dot2(d, d).sqrt());
        }
    }
    let weights =
        [&outer, &inner].map(|ring| profile_pocket::sample_weights(source, face, &frame, ring));
    let [outer_weights, inner_weights] = weights;
    let [outer_weights, inner_weights] = [outer_weights?, inner_weights?];
    let ranges = sf.ring_ranges()?;
    let mut island_holes = vec![];
    let mut rim_holes = vec![];
    for (i, range) in ranges.iter().enumerate().skip(1) {
        let hole = range
            .clone()
            .map(|j| rounded(frame.project(source.vertices[&sf.vertices[j]]), scale))
            .collect::<Result<Vec<_>, _>>()?;
        let points = inner
            .iter()
            .copied()
            .chain(hole.iter().copied())
            .collect::<Vec<_>>();
        // A wholly inner-contained existing hole moves to the island. Everything
        // else must pass the final rim's exact boundary/nesting audit; crossings,
        // contact, holes in the strip and enclosing holes are rejected there.
        if profile::check(&points, &[0..n, n..points.len()]).is_ok() {
            island_holes.push(i);
        } else {
            rim_holes.push(i);
        }
    }
    if rim_holes.len() >= 16 {
        return Err(unsupported(
            "closed path feature rim supports at most 16 holes",
        ));
    }
    let mut mesh = source.clone();
    let mut ring = |points: &[[f32; 2]], depth| -> Result<Vec<VertexId>, ModelError> {
        points
            .iter()
            .map(|&v| add_vertex(&mut mesh, rounded(frame.map(v, depth), scale)?))
            .collect()
    };
    let outer_rim = ring(&outer, 0.)?;
    let inner_rim = ring(&inner, 0.)?;
    let outer_cap = ring(&outer, -displacement)?;
    let inner_cap = ring(&inner, -displacement)?;

    let rim_indices = ranges[0]
        .clone()
        .chain(rim_holes.iter().flat_map(|&i| ranges[i].clone()))
        .collect::<Vec<_>>();
    let mut kept = sf.clone();
    kept.vertices = rim_indices.iter().map(|&i| sf.vertices[i]).collect();
    kept.hole_names.clear();
    kept.hole_starts.clear();
    let mut start = ranges[0].len();
    for &i in &rim_holes {
        kept.hole_starts.push(start as u32);
        kept.hole_names.push(sf.hole_names[i - 1].clone());
        start += ranges[i].len();
    }
    mesh.faces.insert(face, kept);
    copy_corners(source, &mut mesh, face, face, &rim_indices);
    {
        let f = mesh.faces.get_mut(&face).unwrap();
        f.hole_starts.push(f.vertices.len() as u32);
        f.hole_names.push(p.name.clone());
        f.vertices.extend(outer_rim.iter().rev());
        f.corner_uvs.extend(
            outer_weights
                .iter()
                .rev()
                .map(|w| attribute_transfer::weighted(&sf.corner_uvs, w)),
        );
    }
    if let Some(values) = source.game_attributes.uv1.get(&face) {
        mesh.game_attributes.uv1.get_mut(&face).unwrap().extend(
            outer_weights
                .iter()
                .rev()
                .map(|w| attribute_transfer::weighted(values, w)),
        );
    }
    if let Some(values) = source.game_attributes.colors.get(&face) {
        mesh.game_attributes.colors.get_mut(&face).unwrap().extend(
            outer_weights
                .iter()
                .rev()
                .map(|w| attribute_transfer::weighted(values, w)),
        );
    }
    face_triangles(&mesh, &mesh.faces[&face])?;

    let island = add_face(&mut mesh, inner_rim.clone(), vec![[0.; 2]; n], sf.material)?;
    mesh.faces.get_mut(&island).unwrap().shading = sf.shading;
    attribute_transfer::corners(source, &mut mesh, face, island, &inner_weights);
    mesh.faces.get_mut(&island).unwrap().corner_uvs = inner_weights
        .iter()
        .map(|w| attribute_transfer::weighted(&sf.corner_uvs, w))
        .collect();
    for &i in &island_holes {
        let f = mesh.faces.get_mut(&island).unwrap();
        f.hole_starts.push(f.vertices.len() as u32);
        f.hole_names.push(sf.hole_names[i - 1].clone());
        f.vertices.extend(ranges[i].clone().map(|j| sf.vertices[j]));
        f.corner_uvs
            .extend(ranges[i].clone().map(|j| sf.corner_uvs[j]));
        if let Some(values) = source.game_attributes.uv1.get(&face) {
            mesh.game_attributes
                .uv1
                .get_mut(&island)
                .unwrap()
                .extend(ranges[i].clone().map(|j| values[j]));
        }
        if let Some(values) = source.game_attributes.colors.get(&face) {
            mesh.game_attributes
                .colors
                .get_mut(&island)
                .unwrap()
                .extend(ranges[i].clone().map(|j| values[j]));
        }
    }
    face_triangles(&mesh, &mesh.faces[&island])?;

    let cap_weights = outer_weights
        .iter()
        .cloned()
        .chain(inner_weights.iter().rev().cloned())
        .collect::<Vec<_>>();
    let cap = add_face(
        &mut mesh,
        outer_cap
            .iter()
            .copied()
            .chain(inner_cap.iter().rev().copied())
            .collect(),
        cap_weights
            .iter()
            .map(|w| attribute_transfer::weighted(&sf.corner_uvs, w))
            .collect(),
        sf.material,
    )?;
    {
        let f = mesh.faces.get_mut(&cap).unwrap();
        f.hole_starts = vec![n as u32];
        f.hole_names = vec![p.name.clone()];
        f.shading = sf.shading;
    }
    attribute_transfer::corners(source, &mut mesh, face, cap, &cap_weights);
    let mut roles = BTreeMap::from([
        ("rim".into(), vec![face]),
        ("island".into(), vec![island]),
        (
            "floor".into(),
            if displacement < 0. { vec![cap] } else { vec![] },
        ),
        (
            "cap".into(),
            if displacement > 0. { vec![cap] } else { vec![] },
        ),
    ]);
    let mut provenance =
        BTreeMap::from([(face, vec![face]), (island, vec![face]), (cap, vec![face])]);
    let mut walls = vec![];
    for (role, base, end, w, reverse) in [
        ("outer_walls", &outer_rim, &outer_cap, &outer_weights, false),
        ("inner_walls", &inner_rim, &inner_cap, &inner_weights, true),
    ] {
        let mut band = vec![];
        let mut u = 0.;
        for k in 0..n {
            let (i, j) = if reverse {
                ((n - k) % n, (n - k - 1) % n)
            } else {
                (k, (k + 1) % n)
            };
            let d = sub(mesh.vertices[&base[j]], mesh.vertices[&base[i]]);
            let length = dot(d, d).sqrt();
            let id = add_face(
                &mut mesh,
                vec![base[i], base[j], end[j], end[i]],
                vec![
                    [u as f32, 0.],
                    [(u + length) as f32, 0.],
                    [(u + length) as f32, displacement.abs() as f32],
                    [u as f32, displacement.abs() as f32],
                ],
                sf.material,
            )?;
            attribute_transfer::corners(
                source,
                &mut mesh,
                face,
                id,
                &[w[i].clone(), w[j].clone(), w[j].clone(), w[i].clone()],
            );
            if source.game_attributes.uv1.contains_key(&face) {
                mesh.game_attributes
                    .uv1
                    .insert(id, mesh.faces[&id].corner_uvs.clone());
            }
            band.push(id);
            provenance.insert(id, vec![face]);
            u += length;
        }
        walls.extend(&band);
        roles.insert(role.into(), band);
    }
    roles.insert("walls".into(), walls);
    roles.insert("faces".into(), provenance.keys().copied().collect());
    rebuild_edges(&mut mesh)?;
    let generated = outer_rim
        .iter()
        .chain(&inner_rim)
        .chain(&outer_cap)
        .chain(&inner_cap)
        .copied()
        .collect::<BTreeSet<_>>();
    for edge in mesh.edges.values_mut() {
        if edge.vertices.iter().all(|v| generated.contains(v)) {
            edge.seam = true;
            edge.crease = 1.;
        }
    }
    validate(&mesh)?;
    solid_orientation::certify(&mesh)?;
    let mut plan = detail_plan::finish(source, mesh, roles, provenance)?;
    let cap_role = if displacement < 0. { "floor" } else { "cap" };
    for (name, ring) in [
        ("outer_rim".into(), outer_rim),
        ("inner_rim".into(), inner_rim),
        (format!("outer_{cap_role}"), outer_cap),
        (format!("inner_{cap_role}"), inner_cap),
    ] {
        let pairs = (0..n)
            .map(|i| key([ring[i], ring[(i + 1) % n]]))
            .collect::<BTreeSet<_>>();
        plan.edge_roles.insert(
            name.clone(),
            plan.topology
                .edges
                .iter()
                .filter(|(_, e)| pairs.contains(&key(e.vertices)))
                .map(|(&id, _)| id)
                .collect(),
        );
        plan.vertex_roles.insert(name, ring);
    }
    Ok(plan)
}
