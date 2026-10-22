//! Bounded rectangular flanges attached to an orthogonal planar body edge.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    /// Distances from the first endpoint in the support face's boundary winding.
    pub span: [f32; 2],
    pub reach: f32,
    /// Thickness inward from the support plane.
    pub thickness: f32,
}

fn normal(m: &PolyMesh, f: FaceId) -> Result<[f64; 3], ModelError> {
    let face = &m.faces[&f];
    if face.quad_diagonal.is_some() {
        return Err(unsupported(
            "edge flange requires ordinary planar incident faces",
        ));
    }
    let t = face_triangles(m, face)?[0];
    let [a, b, c] = t.map(|i| m.vertices[&face.vertices[i]]);
    let n = cross(sub(b, a), sub(c, a));
    Ok(n.map(|v| v / dot(n, n).sqrt()))
}

// Closed rectangle intersection; any other side boundary contact is unsupported.
fn touches_rectangle(a: [f64; 2], b: [f64; 2], lo: [f64; 2], hi: [f64; 2]) -> bool {
    let mut enter = 0f64;
    let mut exit = 1f64;
    for k in 0..2 {
        let d = b[k] - a[k];
        if d == 0. {
            if a[k] < lo[k] || a[k] > hi[k] {
                return false;
            }
        } else {
            let u = (lo[k] - a[k]) / d;
            let v = (hi[k] - a[k]) / d;
            enter = enter.max(u.min(v));
            exit = exit.min(u.max(v));
        }
    }
    enter <= exit
}

/// Replace one boundary segment while retaining every original corner exactly.
fn insert_corners(
    source: &PolyMesh,
    mesh: &mut PolyMesh,
    face: FaceId,
    after: usize,
    vertices: &[VertexId],
    weights: &[Vec<(usize, f32)>],
) {
    let original = &source.faces[&face];
    let mut stencil = (0..original.vertices.len())
        .map(|i| vec![(i, 1.)])
        .collect::<Vec<_>>();
    stencil.splice(after + 1..after + 1, weights.iter().cloned());
    let f = mesh.faces.get_mut(&face).unwrap();
    f.vertices
        .splice(after + 1..after + 1, vertices.iter().copied());
    f.corner_uvs = stencil
        .iter()
        .map(|w| attribute_transfer::weighted(&original.corner_uvs, w))
        .collect();
    for start in &mut f.hole_starts {
        *start += vertices.len() as u32;
    }
    attribute_transfer::corners(source, mesh, face, face, &stencil);
}

pub(crate) fn build(
    source: &PolyMesh,
    face: FaceId,
    edge: EdgeId,
    p: &Params,
) -> Result<OperationPlan, ModelError> {
    let [start, end] = p.span.map(f64::from);
    let reach = f64::from(p.reach);
    let thickness = f64::from(p.thickness);
    if [start, end, reach, thickness]
        .iter()
        .any(|v| !v.is_finite())
        || start <= 0.
        || end <= start
        || reach <= 0.
        || thickness <= 0.
    {
        return Err(invalid(
            "edge flange needs 0 < span start < end and positive finite reach/thickness",
        ));
    }
    validate(source)?;
    if source.faces.len() > 4096 || triangulate(source)?.mesh.triangles.len() > 16384 {
        return Err(unsupported(
            "edge flange source exceeds 4096 faces or 16384 triangles",
        ));
    }
    solid_orientation::certify(source)?;
    let sf = source
        .faces
        .get(&face)
        .ok_or_else(|| invalid("missing flange support face"))?;
    let se = source
        .edges
        .get(&edge)
        .ok_or_else(|| invalid("missing flange support edge"))?;
    let outer = sf.ring_ranges()?[0].clone();
    if outer.len() + 2 > 64 {
        return Err(unsupported("edge flange support exceeds 64 outer corners"));
    }
    let i = outer
        .clone()
        .find(|&i| key([sf.vertices[i], sf.vertices[(i + 1) % outer.end]]) == key(se.vertices))
        .ok_or_else(|| unsupported("edge flange edge must belong to support outer boundary"))?;
    let j = (i + 1) % outer.end;
    let [a, b] = [sf.vertices[i], sf.vertices[j]];
    let origin = source.vertices[&a];
    let delta = sub(source.vertices[&b], origin);
    let length = dot(delta, delta).sqrt();
    if end >= length {
        return Err(unsupported(
            "edge flange span must lie strictly inside selected edge",
        ));
    }
    let x = delta.map(|v| v / length);
    let n = normal(source, face)?;
    let out = cross(x, n);
    let incident = source
        .faces
        .iter()
        .filter_map(|(&id, f)| {
            f.boundary_corner_pairs()
                .ok()?
                .iter()
                .any(|&(i, j)| key([f.vertices[i], f.vertices[j]]) == key([a, b]))
                .then_some(id)
        })
        .collect::<Vec<_>>();
    if incident.len() != 2 {
        return Err(unsupported("edge flange requires a closed two-face edge"));
    }
    let side = *incident.iter().find(|&&id| id != face).unwrap();
    let side_face = &source.faces[&side];
    if !side_face.hole_starts.is_empty() || side_face.vertices.len() + 4 > 64 {
        return Err(unsupported(
            "edge flange side requires one boundary with room for four corners",
        ));
    }
    let si = side_face
        .boundary_corner_pairs()?
        .iter()
        .find_map(|&(i, j)| (side_face.vertices[i] == b && side_face.vertices[j] == a).then_some(i))
        .ok_or_else(|| unsupported("edge flange requires opposite incident edge winding"))?;
    let side_normal = normal(source, side)?;
    if dot(side_normal, out) < 1. - 1e-6 {
        return Err(unsupported(
            "edge flange requires an outward orthogonal planar side",
        ));
    }
    let scale = (end - start)
        .min(reach)
        .min(thickness)
        .min(start)
        .min(length - end);
    let tolerance = scale * 2e-6;
    // An angular normal threshold alone allows a sliver displaced from the
    // source side plane on a large face. Bound the actual inward rail instead.
    if dot(side_normal, n).abs() * thickness > tolerance {
        return Err(unsupported(
            "edge flange incident-plane orthogonality exceeds dimension-relative tolerance",
        ));
    }
    let project = |v: VertexId| {
        let d = sub(source.vertices[&v], origin);
        [dot(d, x), -dot(d, n)]
    };
    for (u, v) in side_face.boundary_corner_pairs()? {
        let pair = [side_face.vertices[u], side_face.vertices[v]];
        if key(pair) == key([a, b]) {
            continue;
        }
        if touches_rectangle(
            project(pair[0]),
            project(pair[1]),
            [start - tolerance, -tolerance],
            [end + tolerance, thickness + tolerance],
        ) {
            return Err(unsupported(
                "edge flange attachment strip touches another side boundary",
            ));
        }
    }
    // The inward sample must be in the side polygon, independently of candidate validity.
    let sample = [(start + end) * 0.5, thickness * 0.5];
    let mut inside = false;
    for (u, v) in side_face.boundary_corner_pairs()? {
        let a = project(side_face.vertices[u]);
        let b = project(side_face.vertices[v]);
        if (a[1] > sample[1]) != (b[1] > sample[1])
            && sample[0] < (b[0] - a[0]) * (sample[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            inside = !inside;
        }
    }
    if !inside {
        return Err(unsupported(
            "edge flange thickness must fit inside incident side face",
        ));
    }
    let top_frame = profile_pocket::frame(source, face, origin, x.map(|v| v as f32))?;
    let top_weights = profile_pocket::sample_weights(
        source,
        face,
        &top_frame,
        &[[p.span[0], 0.], [p.span[1], 0.]],
    )?;
    let side_frame = profile_pocket::frame(source, side, origin, x.map(|v| v as f32))?;
    let side_points = [
        [p.span[1], 0.],
        [p.span[1], -p.thickness],
        [p.span[0], -p.thickness],
        [p.span[0], 0.],
    ];
    let side_weights = profile_pocket::sample_weights(source, side, &side_frame, &side_points)?;
    let mut mesh = source.clone();
    let local = [
        [start, 0., 0.],
        [end, 0., 0.],
        [start, reach, 0.],
        [end, reach, 0.],
        [start, 0., thickness],
        [end, 0., thickness],
        [start, reach, thickness],
        [end, reach, thickness],
    ];
    let mut vertices = vec![];
    for q in local {
        let precise: [f64; 3] = std::array::from_fn(|k| {
            f64::from(origin[k]) + x[k] * q[0] + out[k] * q[1] - n[k] * q[2]
        });
        let represented = precise.map(|v| v as f32);
        if precise.iter().zip(represented).any(|(a, b)| {
            !b.is_finite() || a.abs() > scale * 1e8 || (a - f64::from(b)).abs() > tolerance
        }) {
            return Err(unsupported(
                "edge flange dimension-relative f32 placement audit failed",
            ));
        }
        let residual = sub(represented, origin);
        if q[1] == 0. && dot(residual, side_normal).abs() > tolerance * 2. {
            return Err(unsupported(
                "edge flange represented root leaves incident side plane",
            ));
        }
        if [
            dot(residual, x) - q[0],
            dot(residual, out) - q[1],
            -dot(residual, n) - q[2],
        ]
        .iter()
        .any(|v| v.abs() > tolerance * 2.)
        {
            return Err(unsupported(
                "edge flange represented span/reach/thickness audit failed",
            ));
        }
        vertices.push(add_vertex(&mut mesh, represented)?);
    }
    let v = &vertices;
    insert_corners(source, &mut mesh, face, i, &[v[0], v[1]], &top_weights);
    insert_corners(
        source,
        &mut mesh,
        side,
        si,
        &[v[1], v[5], v[4], v[0]],
        &side_weights,
    );
    let specs = [
        ("top", vec![0, 2, 3, 1], reach, end - start),
        ("bottom", vec![4, 5, 7, 6], end - start, reach),
        ("outer", vec![2, 6, 7, 3], thickness, end - start),
        ("start", vec![0, 4, 6, 2], thickness, reach),
        ("end", vec![1, 3, 7, 5], reach, thickness),
    ];
    let mut roles = BTreeMap::from([
        ("support".into(), vec![face]),
        ("attachment".into(), vec![side]),
    ]);
    let mut provenance = BTreeMap::from([(face, vec![face]), (side, vec![side])]);
    let mut walls = vec![];
    let mut generated = vec![];
    for (name, indices, width, height) in specs {
        let weights = indices
            .iter()
            .map(|i| top_weights[i % 2].clone())
            .collect::<Vec<_>>();
        let id = add_face(
            &mut mesh,
            indices.iter().map(|&i| v[i]).collect(),
            vec![
                [0., 0.],
                [width as f32, 0.],
                [width as f32, height as f32],
                [0., height as f32],
            ],
            sf.material,
        )?;
        // Each new face owns an explicit metric UV0/UV1 chart; RGBA samples the root edge.
        if source.game_attributes.uv1.contains_key(&face) {
            mesh.game_attributes
                .uv1
                .insert(id, mesh.faces[&id].corner_uvs.clone());
        }
        if let Some(colors) = source.game_attributes.colors.get(&face) {
            mesh.game_attributes.colors.insert(
                id,
                weights
                    .iter()
                    .map(|w| attribute_transfer::weighted(colors, w))
                    .collect(),
            );
        }
        if name == "top" || name == "bottom" {
            roles.insert(name.into(), vec![id]);
        } else {
            walls.push(id);
        }
        generated.push(id);
        provenance.insert(id, vec![face]);
    }
    roles.insert("walls".into(), walls);
    roles.insert("faces".into(), provenance.keys().copied().collect());
    rebuild_edges(&mut mesh)?;
    let generated_pairs = generated
        .iter()
        .flat_map(|f| {
            mesh.faces[f]
                .boundary_corner_pairs()
                .unwrap()
                .into_iter()
                .map(|(a, b)| key([mesh.faces[f].vertices[a], mesh.faces[f].vertices[b]]))
        })
        .collect::<BTreeSet<_>>();
    let remaining = BTreeSet::from([key([a, v[0]]), key([v[1], b])]);
    for e in mesh.edges.values_mut() {
        if generated_pairs.contains(&key(e.vertices)) {
            e.seam = true;
            e.crease = 1.;
        }
        if remaining.contains(&key(e.vertices)) {
            e.seam = se.seam;
            e.crease = se.crease;
        }
    }
    validate(&mesh)?;
    solid_orientation::certify(&mesh)?;
    let mut plan = detail_plan::finish(source, mesh, roles, provenance)?;
    for (name, pairs) in [
        ("root", BTreeSet::from([key([v[0], v[1]])])),
        ("outer", BTreeSet::from([key([v[2], v[3]])])),
        ("remaining", remaining),
    ] {
        plan.edge_roles.insert(
            name.into(),
            plan.topology
                .edges
                .iter()
                .filter_map(|(&id, e)| pairs.contains(&key(e.vertices)).then_some(id))
                .collect(),
        );
    }
    plan.vertex_roles.insert("flange".into(), vertices);
    Ok(plan)
}
