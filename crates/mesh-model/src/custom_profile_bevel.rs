//! Authored monotone cross sections swept around a convex planar face rim.
//! Corners share a sharp miter; there is no implicit circular interpolation.
use super::*;
type Stencil = BTreeMap<VertexId, f64>;

fn sum(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k] + b[k])
}
fn difference(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}
fn normal(mesh: &PolyMesh, face: &PolyFace) -> Result<[f64; 3], ModelError> {
    if !face.hole_starts.is_empty() {
        return Err(unsupported(
            "custom profile bevel touched faces cannot contain holes",
        ));
    }
    face_projection(mesh, face)?;
    let origin = mesh.vertices[&face.vertices[0]];
    let n = face.vertices[1..].windows(2).fold([0.; 3], |n, pair| {
        sum(
            n,
            cross(
                sub(mesh.vertices[&pair[0]], origin),
                sub(mesh.vertices[&pair[1]], origin),
            ),
        )
    });
    let length = dot(n, n).sqrt();
    if !length.is_finite() || length <= 0. {
        return Err(unsupported(
            "custom profile bevel face has no stable normal",
        ));
    }
    Ok(n.map(|x| x / length))
}
fn point(mesh: &mut PolyMesh, p: [f64; 3], feature: f64) -> Result<VertexId, ModelError> {
    let stored = p.map(|x| x as f32);
    if (0..3).any(|k| !stored[k].is_finite() || (stored[k] as f64 - p[k]).abs() > feature * 1e-5) {
        return Err(unsupported(
            "custom profile bevel exceeds smallest-feature-relative f32 error 1e-5",
        ));
    }
    add_vertex(mesh, stored)
}
fn stencil(
    source: &PolyMesh,
    f: &PolyFace,
    index: usize,
    p: [f64; 3],
) -> Result<Stencil, ModelError> {
    let n = f.vertices.len();
    let [a, v, b] = [
        f.vertices[(index + n - 1) % n],
        f.vertices[index],
        f.vertices[(index + 1) % n],
    ];
    let da = sub(source.vertices[&a], source.vertices[&v]);
    let db = sub(source.vertices[&b], source.vertices[&v]);
    let dp = difference(p, source.vertices[&v].map(f64::from));
    let aa = dot(da, da);
    let ab = dot(da, db);
    let bb = dot(db, db);
    let det = aa * bb - ab * ab;
    if det <= aa * bb * 1e-10 {
        return Err(unsupported(
            "custom profile bevel retained corner chart is ill conditioned",
        ));
    }
    let alpha = (dot(dp, da) * bb - dot(dp, db) * ab) / det;
    let beta = (dot(dp, db) * aa - dot(dp, da) * ab) / det;
    if alpha < -1e-6 || beta < -1e-6 || alpha >= 0.4 || beta >= 0.4 {
        return Err(unsupported(
            "custom profile bevel consumes or leaves a retained corner",
        ));
    }
    let reconstructed = sum(
        source.vertices[&v].map(f64::from),
        sum(da.map(|x| alpha * x), db.map(|x| beta * x)),
    );
    if dot(difference(p, reconstructed), difference(p, reconstructed)) > (aa + bb) * 1e-12 {
        return Err(unsupported(
            "custom profile bevel point leaves its retained face plane",
        ));
    }
    Ok(BTreeMap::from([
        (a, alpha),
        (v, 1. - alpha - beta),
        (b, beta),
    ]))
}
fn sample<const N: usize>(
    face: &PolyFace,
    values: &[[f32; N]],
    s: &Stencil,
) -> Result<[f32; N], ModelError> {
    let mut out = [0.; N];
    for (id, weight) in s {
        let index = face
            .vertices
            .iter()
            .position(|v| v == id)
            .ok_or_else(|| unsupported("custom profile bevel stencil leaves its chart"))?;
        for k in 0..N {
            out[k] += values[index][k] as f64 * weight;
        }
    }
    let out = out.map(|x| x as f32);
    if out.iter().any(|x| !x.is_finite()) {
        return Err(unsupported(
            "custom profile bevel interpolated attributes are nonfinite",
        ));
    }
    Ok(out)
}

// Re-evaluate the smallest actual affected triangle altitude, including thin
// cells in retained termination polygons. Compare original f64 targets with
// final stored coordinates; a width-only audit misses these features.
fn audit_final(
    source: &PolyMesh,
    mesh: &PolyMesh,
    precise: &BTreeMap<VertexId, [f64; 3]>,
    faces: &[FaceId],
    mut feature: f64,
    width: f64,
    magnitude: f64,
) -> Result<(), ModelError> {
    for id in faces {
        let face = &mesh.faces[id];
        for triangle in face_triangles(mesh, face)? {
            let ids = triangle.map(|index| face.vertices[index]);
            let ideal = ids.map(|v| {
                precise
                    .get(&v)
                    .copied()
                    .unwrap_or_else(|| source.vertices[&v].map(f64::from))
            });
            let stored = ids.map(|v| mesh.vertices[&v].map(f64::from));
            let altitude = |p: [[f64; 3]; 3]| {
                let a = difference(p[1], p[0]);
                let b = difference(p[2], p[0]);
                let c = difference(p[2], p[1]);
                let n = cross(a, b);
                (dot(n, n) / dot(a, a).max(dot(b, b)).max(dot(c, c))).sqrt()
            };
            let h = altitude(ideal);
            let hs = altitude(stored);
            if !h.is_finite() || h <= width * 1e-8 || !hs.is_finite() || hs < h * 0.999 {
                return Err(unsupported(
                    "custom profile bevel final triangle cell is collapsed or ill conditioned",
                ));
            }
            let ni = cross(
                difference(ideal[1], ideal[0]),
                difference(ideal[2], ideal[0]),
            );
            let ns = cross(
                difference(stored[1], stored[0]),
                difference(stored[2], stored[0]),
            );
            if dot(ni, ns) <= 0. {
                return Err(unsupported(
                    "custom profile bevel final triangle reverses its f64 target",
                ));
            }
            feature = feature.min(h);
        }
    }
    if !magnitude.is_finite() || magnitude > feature * 1e8 {
        return Err(unsupported(
            "custom profile bevel source/operand/world conditioning exceeds 1e8 times the smallest final cell feature",
        ));
    }
    for (&id, ideal) in precise {
        let stored = mesh.vertices[&id];
        if (0..3).any(|k| (stored[k] as f64 - ideal[k]).abs() > feature * 1e-5) {
            return Err(unsupported(
                "custom profile bevel final f32 error exceeds smallest affected cell feature",
            ));
        }
    }
    Ok(())
}

pub(crate) fn build(
    source: &PolyMesh,
    ids: &[EdgeId],
    reference_face: FaceId,
    width: f32,
    profile: &[[f32; 2]],
) -> Result<OperationPlan, ModelError> {
    // Bound input and derived work before face projection or validation.
    if source.vertices.len() > 8192
        || source.faces.len() > 8192
        || source.edges.len() > 16384
        || source
            .faces
            .values()
            .map(|f| f.vertices.len())
            .sum::<usize>()
            > 32768
    {
        return Err(unsupported(
            "custom profile bevel source budget is 8192 vertices/faces, 16384 edges and 32768 corners",
        ));
    }
    if ids.is_empty()
        || ids.len() > 64
        || ids.iter().collect::<BTreeSet<_>>().len() != ids.len()
        || !width.is_finite()
        || width <= 0.
    {
        return Err(invalid(
            "custom profile bevel requires 1..64 unique connected edges and positive finite width",
        ));
    }
    if !(2..=17).contains(&profile.len())
        || profile.first() != Some(&[0., 1.])
        || profile.last() != Some(&[1., 0.])
        || profile
            .iter()
            .flatten()
            .any(|x| !x.is_finite() || !(0. ..=1.).contains(x))
    {
        return Err(invalid(
            "custom profile bevel requires 2..17 finite normalized samples from [0,1] to [1,0]",
        ));
    }
    let width = width as f64;
    let mut feature = width;
    for pair in profile.windows(2) {
        let dx = pair[1][0] as f64 - pair[0][0] as f64;
        let dy = pair[0][1] as f64 - pair[1][1] as f64;
        if dx < 0. || dy < 0. || dx + dy <= 0. {
            return Err(invalid(
                "custom profile bevel samples must move monotonically right/down without duplicates",
            ));
        }
        // A thin horizontal/vertical component matters even when the whole
        // segment is long: it can bound the narrow cell of an adjacent step.
        for component in [dx, dy] {
            if component > 0. {
                feature = feature.min(width * component);
            }
        }
    }
    if feature < width * 1e-6 {
        return Err(unsupported(
            "custom profile bevel smallest normalized feature must be at least 1e-6",
        ));
    }
    validate(source)?;
    let reference = source
        .faces
        .get(&reference_face)
        .ok_or_else(|| invalid("unknown custom profile bevel reference face"))?;
    if reference.vertices.len() > 128 {
        return Err(unsupported(
            "custom profile bevel reference face budget is 128 corners",
        ));
    }
    let n = normal(source, reference)?;
    let selected = ids
        .iter()
        .map(|id| {
            source
                .edges
                .get(id)
                .map(|e| key(e.vertices))
                .ok_or_else(|| invalid("unknown custom profile bevel edge"))
        })
        .collect::<Result<BTreeSet<_>, _>>()?;
    let boundary = reference
        .boundary_corner_pairs()?
        .into_iter()
        .map(|(i, j)| key([reference.vertices[i], reference.vertices[j]]))
        .collect::<BTreeSet<_>>();
    if !selected.is_subset(&boundary) {
        return Err(unsupported(
            "custom profile bevel edges must lie on the reference face boundary",
        ));
    }
    let mut degree = BTreeMap::<VertexId, usize>::new();
    for pair in &selected {
        for v in pair {
            *degree.entry(*v).or_default() += 1;
        }
    }
    let mut reached = BTreeSet::from([*degree.keys().next().unwrap()]);
    loop {
        let old = reached.len();
        for pair in &selected {
            if pair.iter().any(|v| reached.contains(v)) {
                reached.extend(pair);
            }
        }
        if reached.len() == old {
            break;
        }
    }
    if reached.len() != degree.len() {
        return Err(unsupported("custom profile bevel chain must be connected"));
    }
    let mut incidence = BTreeMap::<[VertexId; 2], Vec<FaceId>>::new();
    for (&fid, f) in &source.faces {
        for (a, b) in f.boundary_corner_pairs()? {
            incidence
                .entry(key([f.vertices[a], f.vertices[b]]))
                .or_default()
                .push(fid);
        }
    }
    let mut touched = BTreeSet::from([reference_face]);
    for &v in degree.keys() {
        let faces = source
            .faces
            .iter()
            .filter_map(|(&id, f)| f.vertices.contains(&v).then_some(id))
            .collect::<Vec<_>>();
        let edges = source
            .edges
            .values()
            .filter(|e| e.vertices.contains(&v))
            .collect::<Vec<_>>();
        if faces.len() != 3
            || edges.len() != 3
            || edges
                .iter()
                .any(|e| incidence[&key(e.vertices)].len() != 2 || e.crease != 0.)
        {
            return Err(unsupported(
                "custom profile bevel requires closed trivalent neighborhoods without incident creases",
            ));
        }
        for e in edges {
            let d = sub(
                source.vertices[&e.vertices[1]],
                source.vertices[&e.vertices[0]],
            );
            if dot(d, d).sqrt() <= 4. * width {
                return Err(unsupported(
                    "custom profile bevel width must be less than one quarter every incident edge length",
                ));
            }
        }
        for fid in faces {
            let side = normal(source, &source.faces[&fid])?;
            if fid != reference_face && dot(n, side).abs() > 1e-6 {
                return Err(unsupported(
                    "custom profile bevel side and termination planes must be perpendicular to the reference face",
                ));
            }
            // Conservative convex support contract, including remote geometry.
            let origin = source.vertices[&source.faces[&fid].vertices[0]].map(f64::from);
            if source
                .vertices
                .values()
                .any(|p| dot(difference(p.map(f64::from), origin), side) > width * 1e-6)
            {
                return Err(unsupported(
                    "custom profile bevel incident planes must globally support a convex source envelope",
                ));
            }
            touched.insert(fid);
        }
    }
    // Convexity of the reference chart, independently of selected corners.
    for i in 0..reference.vertices.len() {
        let p = source.vertices[&reference.vertices[i]];
        let q = source.vertices[&reference.vertices[(i + 1) % reference.vertices.len()]];
        let d = sub(q, p);
        if reference
            .vertices
            .iter()
            .any(|v| dot(cross(d, sub(source.vertices[v], p)), n) < -width * width * 1e-8)
        {
            return Err(unsupported(
                "custom profile bevel reference face must be convex",
            ));
        }
    }
    // Include absolute source coordinates, not merely the displacement after
    // cancellation. A profile acting in y/z can round exactly at a very large
    // x translation while its world-coordinate conditioning is still unsafe.
    let mut magnitude = touched
        .iter()
        .flat_map(|id| &source.faces[id].vertices)
        .flat_map(|id| source.vertices[id])
        .map(|x| (x as f64).abs())
        .fold(width, f64::max);
    let mut mesh = source.clone();
    let mut rings = BTreeMap::<VertexId, Vec<VertexId>>::new();
    let mut precise = BTreeMap::<VertexId, [f64; 3]>::new();
    for &v in degree.keys() {
        let i = reference.vertices.iter().position(|id| *id == v).unwrap();
        let count = reference.vertices.len();
        let prev = reference.vertices[(i + count - 1) % count];
        let next = reference.vertices[(i + 1) % count];
        let corner = connected_bevel_junction::corner(
            source,
            reference,
            i,
            width,
            selected.contains(&key([prev, v])),
            selected.contains(&key([v, next])),
        )?;
        let origin = source.vertices[&v].map(f64::from);
        let inward = difference(corner.position, origin);
        let mut ring = vec![];
        for &[x, y] in profile {
            let inset_operand = inward.map(|d| d * x as f64);
            let depth_operand = n.map(|d| -width * y as f64 * d);
            let ideal = sum(origin, sum(inset_operand, depth_operand));
            for value in inward
                .into_iter()
                .chain(inset_operand)
                .chain(depth_operand)
                .chain(ideal)
            {
                magnitude = magnitude.max(value.abs());
            }
            let id = point(&mut mesh, ideal, feature)?;
            precise.insert(id, ideal);
            ring.push(id);
        }
        rings.insert(v, ring);
    }
    let mut modified = vec![];
    let mut terminations = vec![];
    let mut provenance = BTreeMap::new();
    for &fid in &touched {
        let f = &source.faces[&fid];
        let mut vertices = vec![];
        let mut stencils = vec![];
        let mut is_termination = false;
        for (i, &v) in f.vertices.iter().enumerate() {
            let Some(ring) = rings.get(&v) else {
                vertices.push(v);
                stencils.push(BTreeMap::from([(v, 1.)]));
                continue;
            };
            let selected_side = f
                .boundary_corner_pairs()?
                .iter()
                .any(|&(a, b)| selected.contains(&key([f.vertices[a], f.vertices[b]])));
            let replacements = if fid == reference_face {
                vec![*ring.last().unwrap()]
            } else if selected_side {
                vec![ring[0]]
            } else {
                if degree[&v] != 1 {
                    return Err(unsupported("custom profile bevel ambiguous termination"));
                }
                is_termination = true;
                let prev = f.vertices[(i + f.vertices.len() - 1) % f.vertices.len()];
                let mut ids = ring.clone();
                if reference.vertices.contains(&prev) {
                    ids.reverse();
                }
                ids
            };
            for id in replacements {
                stencils.push(stencil(source, f, i, precise[&id])?);
                vertices.push(id);
            }
        }
        let mut out = f.clone();
        out.vertices = vertices;
        out.quad_diagonal = None;
        out.corner_uvs = stencils
            .iter()
            .map(|s| sample(f, &f.corner_uvs, s))
            .collect::<Result<_, _>>()?;
        mesh.faces.insert(fid, out);
        if let Some(values) = source.game_attributes.uv1.get(&fid) {
            mesh.game_attributes.uv1.insert(
                fid,
                stencils
                    .iter()
                    .map(|s| sample(f, values, s))
                    .collect::<Result<_, _>>()?,
            );
        }
        if let Some(values) = source.game_attributes.colors.get(&fid) {
            mesh.game_attributes.colors.insert(
                fid,
                stencils
                    .iter()
                    .map(|s| sample(f, values, s))
                    .collect::<Result<_, _>>()?,
            );
        }
        modified.push(fid);
        if is_termination {
            terminations.push(fid);
        }
        provenance.insert(fid, vec![fid]);
    }
    let mut bevel = vec![];
    let mut bands = vec![vec![]; profile.len() - 1];
    for (i, j) in reference.boundary_corner_pairs()? {
        let (a, b) = (reference.vertices[i], reference.vertices[j]);
        let pair = key([a, b]);
        if !selected.contains(&pair) {
            continue;
        }
        let parents = &incidence[&pair];
        if parents.len() != 2 {
            return Err(unsupported(
                "custom profile bevel selected edges must be interior",
            ));
        }
        let side = *parents.iter().find(|id| **id != reference_face).unwrap();
        let mut generated_parents = parents.clone();
        generated_parents.sort();
        for (band, out_band) in bands.iter_mut().enumerate() {
            // Boundary direction on the reference face is outward-facing here.
            let vertices = vec![
                rings[&a][band],
                rings[&b][band],
                rings[&b][band + 1],
                rings[&a][band + 1],
            ];
            let axis = difference(precise[&vertices[1]], precise[&vertices[0]]);
            let length = dot(axis, axis).sqrt();
            let source_axis = sub(source.vertices[&b], source.vertices[&a]);
            if dot(axis, source_axis) <= dot(source_axis, source_axis) * 1e-6 {
                return Err(unsupported(
                    "custom profile bevel miter collapses or reverses a strip",
                ));
            }
            let u = axis.map(|x| x / length);
            let travel = difference(precise[&vertices[3]], precise[&vertices[0]]);
            let surface_normal = cross(axis, travel);
            if dot(surface_normal, surface_normal).sqrt() <= length * feature * 1e-6 {
                return Err(unsupported("custom profile bevel profile band collapses"));
            }
            let nl = dot(surface_normal, surface_normal).sqrt();
            let v_axis = cross(surface_normal.map(|x| x / nl), u);
            let uv = vertices
                .iter()
                .map(|v| {
                    let d = difference(precise[v], precise[&vertices[0]]);
                    [dot(d, u) as f32, dot(d, v_axis) as f32]
                })
                .collect::<Vec<_>>();
            // Explicit generated policy: material/shading and mean color from
            // the reference chart; UV0/UV1 are local metric band charts.
            if source.game_attributes.uv1.contains_key(&reference_face)
                != source.game_attributes.uv1.contains_key(&side)
                || source.game_attributes.colors.contains_key(&reference_face)
                    != source.game_attributes.colors.contains_key(&side)
            {
                return Err(unsupported(
                    "custom profile bevel optional channels must be all-or-none across each selected edge",
                ));
            }
            let id = add_face(&mut mesh, vertices.clone(), uv.clone(), reference.material)?;
            mesh.faces.get_mut(&id).unwrap().shading = reference.shading;
            if source.game_attributes.uv1.contains_key(&reference_face) {
                mesh.game_attributes.uv1.insert(id, uv);
            }
            if let Some(values) = source.game_attributes.colors.get(&reference_face) {
                let mean = std::array::from_fn(|k| {
                    (values.iter().map(|c| c[k] as f64).sum::<f64>() / values.len() as f64) as f32
                });
                mesh.game_attributes.colors.insert(id, vec![mean; 4]);
            }
            provenance.insert(id, generated_parents.clone());
            bevel.push(id);
            out_band.push(id);
        }
    }
    prune(&mut mesh);
    rebuild_edges(&mut mesh)?;
    let chart_edges = bevel
        .iter()
        .flat_map(|id| {
            let f = &mesh.faces[id];
            f.vertices
                .iter()
                .copied()
                .zip(f.vertices.iter().copied().cycle().skip(1))
                .take(f.vertices.len())
                .map(|(a, b)| key([a, b]))
                .collect::<Vec<_>>()
        })
        .collect::<BTreeSet<_>>();
    for edge in mesh.edges.values_mut() {
        if chart_edges.contains(&key(edge.vertices)) {
            edge.seam = true;
        }
        // Split retained seam rails inherit their original seam policy.
        if !edge.seam {
            for old in source.edges.values().filter(|e| e.seam) {
                let origin = source.vertices[&old.vertices[0]].map(f64::from);
                let d = sub(
                    source.vertices[&old.vertices[1]],
                    source.vertices[&old.vertices[0]],
                );
                if edge.vertices.iter().all(|v| {
                    let p = difference(mesh.vertices[v].map(f64::from), origin);
                    let t = dot(p, d) / dot(d, d);
                    let residual = difference(p, d.map(|x| x * t));
                    (-1e-7..=1.0000001).contains(&t)
                        && dot(residual, residual) <= feature * feature * 1e-12
                }) {
                    edge.seam = true;
                    break;
                }
            }
        }
    }
    let mut all = modified.clone();
    all.extend(&bevel);
    audit_final(source, &mesh, &precise, &all, feature, width, magnitude)?;
    let mut roles = BTreeMap::from([
        ("faces".into(), all),
        ("modified_faces".into(), modified),
        ("bevel_faces".into(), bevel),
        ("termination_faces".into(), terminations),
    ]);
    for (i, band) in bands.into_iter().enumerate() {
        roles.insert(format!("profile_band_{i}"), band);
    }
    detail_plan::finish(source, mesh, roles, provenance)
}
