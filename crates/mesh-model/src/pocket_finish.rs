//! Complete, miter-joined pocket and support-lip edge cross-sections.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Boundary {
    Outer,
    Hole { name: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub boundary: Boundary,
    pub width: f32,
    pub segments: u32,
    pub profile: opening_rim::Profile,
}

fn unit(v: [f64; 3]) -> [f64; 3] {
    let length = dot(v, v).sqrt();
    v.map(|x| x / length)
}

/// An affine, face-varying field in a translation-independent source frame.
/// Rejecting non-affine charts avoids changing their old triangulated field.
struct Chart {
    origin: [f32; 3],
    x: [f64; 3],
    y: [f64; 3],
    triangle: [usize; 3],
    points: Vec<[f64; 2]>,
}
impl Chart {
    fn project(&self, p: [f32; 3]) -> [f64; 2] {
        let d = sub(p, self.origin);
        [dot(d, self.x), dot(d, self.y)]
    }
    fn barycentric(&self, p: [f64; 2]) -> Result<[f64; 3], ModelError> {
        let [a, b, c] = self.triangle.map(|i| self.points[i]);
        let cross = |a: [f64; 2], b: [f64; 2]| a[0] * b[1] - a[1] * b[0];
        let sub = |a: [f64; 2], b: [f64; 2]| [a[0] - b[0], a[1] - b[1]];
        let d = cross(sub(b, a), sub(c, a));
        let v = cross(sub(p, a), sub(c, a)) / d;
        let w = cross(sub(b, a), sub(p, a)) / d;
        let result = [1. - v - w, v, w];
        if result.iter().any(|x| !x.is_finite() || x.abs() > 1e6) {
            return Err(unsupported("pocket finish attribute conditioning bound"));
        }
        Ok(result)
    }
    fn audit<const N: usize>(&self, values: &[[f32; N]]) -> Result<(), ModelError> {
        let scale = values
            .iter()
            .flatten()
            .map(|v| f64::from(v.abs()))
            .fold(1., f64::max);
        for (point, value) in self.points.iter().zip(values) {
            let weights = self.barycentric(*point)?;
            for (k, actual) in value.iter().enumerate() {
                let expected: f64 = (0..3)
                    .map(|j| weights[j] * f64::from(values[self.triangle[j]][k]))
                    .sum();
                if (expected - f64::from(*actual)).abs() > scale * 2e-6 {
                    return Err(unsupported(
                        "pocket finish requires affine touched UV/color charts",
                    ));
                }
            }
        }
        Ok(())
    }
    fn new(source: &PolyMesh, id: FaceId) -> Result<Self, ModelError> {
        let f = &source.faces[&id];
        let t = face_triangles(source, f)?[0];
        let origin = source.vertices[&f.vertices[t[0]]];
        let x = unit(sub(source.vertices[&f.vertices[t[1]]], origin));
        let normal = unit(cross(x, sub(source.vertices[&f.vertices[t[2]]], origin)));
        let mut chart = Self {
            origin,
            x,
            y: cross(normal, x),
            triangle: t,
            points: vec![],
        };
        chart.points = f
            .vertices
            .iter()
            .map(|v| chart.project(source.vertices[v]))
            .collect();
        chart.audit(&f.corner_uvs)?;
        if let Some(v) = source.game_attributes.uv1.get(&id) {
            chart.audit(v)?;
        }
        if let Some(v) = source.game_attributes.colors.get(&id) {
            chart.audit(v)?;
        }
        Ok(chart)
    }
    fn weights(
        &self,
        source: &PolyMesh,
        id: FaceId,
        p: [f32; 3],
    ) -> Result<Vec<(usize, f32)>, ModelError> {
        let precise = self.barycentric(self.project(p))?;
        let stencil = self
            .triangle
            .into_iter()
            .zip(precise.map(|v| v as f32))
            .collect::<Vec<_>>();
        fn residual<const N: usize>(
            values: &[[f32; N]],
            triangle: [usize; 3],
            precise: [f64; 3],
            stencil: &[(usize, f32)],
        ) -> Result<(), ModelError> {
            let scale = values
                .iter()
                .flatten()
                .map(|v| f64::from(v.abs()))
                .fold(1., f64::max);
            let represented = attribute_transfer::weighted(values, stencil);
            for (k, actual) in represented.into_iter().enumerate() {
                let expected: f64 = (0..3)
                    .map(|j| precise[j] * f64::from(values[triangle[j]][k]))
                    .sum();
                if !actual.is_finite() || (f64::from(actual) - expected).abs() > scale * 2e-6 {
                    return Err(unsupported(
                        "pocket finish generated attribute transfer residual exceeds 2e-6 of channel scale",
                    ));
                }
            }
            Ok(())
        }
        residual(
            &source.faces[&id].corner_uvs,
            self.triangle,
            precise,
            &stencil,
        )?;
        if let Some(v) = source.game_attributes.uv1.get(&id) {
            residual(v, self.triangle, precise, &stencil)?;
        }
        if let Some(v) = source.game_attributes.colors.get(&id) {
            residual(v, self.triangle, precise, &stencil)?;
        }
        Ok(stencil)
    }
}

pub(crate) fn build(
    source: &PolyMesh,
    face: FaceId,
    p: &Params,
) -> Result<OperationPlan, ModelError> {
    if !p.width.is_finite()
        || p.width <= 0.
        || !(1..=16).contains(&p.segments)
        || (p.profile == opening_rim::Profile::Chamfer && p.segments != 1)
    {
        return Err(invalid(
            "pocket finish needs positive finite width, 1..16 segments; chamfer needs one segment",
        ));
    }
    validate(source)?;
    if source.vertices.len() > 8192
        || source.faces.len() > 4096
        || triangulate(source)?.mesh.triangles.len() > 16384
    {
        return Err(unsupported(
            "pocket finish source budget is 8192 vertices, 4096 faces and 16384 triangles",
        ));
    }
    solid_orientation::certify(source)?;
    let cap = source
        .faces
        .get(&face)
        .ok_or_else(|| invalid("unknown pocket finish face"))?;
    if cap.quad_diagonal.is_some() || cap.vertices.len() > 1024 || cap.hole_names.len() > 16 {
        return Err(unsupported(
            "pocket finish requires ordinary planar face with <=1024 corners and <=16 holes",
        ));
    }
    let rings = cap.rings()?;
    let boundary = match &p.boundary {
        Boundary::Outer => 0,
        Boundary::Hole { name } => {
            cap.hole_names
                .iter()
                .position(|v| v == name)
                .ok_or_else(|| invalid("unknown pocket finish hole"))?
                + 1
        }
    };
    let ids = &rings[boundary];
    let count = ids.len();
    if !(3..=64).contains(&count) {
        return Err(unsupported("pocket finish boundary requires 3..64 corners"));
    }
    let cap_chart = Chart::new(source, face)?;
    let n = cross(cap_chart.x, cap_chart.y);
    let points = ids.iter().map(|v| source.vertices[v]).collect::<Vec<_>>();
    let scale = points
        .iter()
        .map(|q| {
            let d = sub(*q, points[0]);
            dot(d, d).sqrt()
        })
        .fold(f64::from(p.width), f64::max);
    // A large face must not hide obliqueness larger than the finish itself.
    // Bound alignment/clearance by the requested width as well as local extent.
    let eps = (scale * 1e-6).min(f64::from(p.width) * 1e-5);
    let mut miters = vec![];
    for i in 0..count {
        let before = sub(points[i], points[(i + count - 1) % count]);
        let after = sub(points[(i + 1) % count], points[i]);
        let a = unit(before);
        let b = unit(after);
        let cosine = dot(a, b);
        if dot(before, before).sqrt() <= eps
            || dot(after, after).sqrt() <= eps
            || dot(cross(a, b), n).abs() <= 1e-6
        {
            return Err(unsupported(
                "pocket finish miter needs noncollinear resolved boundary edges",
            ));
        }
        let left_a = cross(n, a);
        let left_b = cross(n, b);
        let miter: [f64; 3] = std::array::from_fn(|k| (left_a[k] + left_b[k]) / (1. + cosine));
        if miter.iter().any(|v| !v.is_finite()) || dot(miter, miter).sqrt() > 64. {
            return Err(unsupported(
                "pocket finish miter exceeds 64x width corner reach",
            ));
        }
        miters.push(miter);
    }
    for i in 0..count {
        let j = (i + 1) % count;
        let old = sub(points[j], points[i]);
        let shifted: [f64; 3] =
            std::array::from_fn(|k| old[k] + f64::from(p.width) * (miters[j][k] - miters[i][k]));
        if dot(old, shifted) <= eps * dot(old, old).sqrt() {
            return Err(unsupported(
                "pocket finish offset collapses or reverses a boundary edge",
            ));
        }
    }
    // Exactly one wall per boundary edge, with a shared straight rail per corner.
    let mut walls = vec![];
    let mut far = BTreeMap::new();
    let mut depth: Option<f64> = None;
    for i in 0..count {
        let j = (i + 1) % count;
        let pair = key([ids[i], ids[j]]);
        let adjacent = source
            .faces
            .iter()
            .filter(|(id, f)| {
                **id != face
                    && f.boundary_corner_pairs().is_ok_and(|ps| {
                        ps.iter()
                            .any(|&(a, b)| key([f.vertices[a], f.vertices[b]]) == pair)
                    })
            })
            .collect::<Vec<_>>();
        if adjacent.len() != 1 {
            return Err(unsupported(
                "pocket finish requires closed cap/wall adjacency",
            ));
        }
        let (&id, f) = adjacent[0];
        if f.vertices.len() != 4 || !f.hole_starts.is_empty() || f.quad_diagonal.is_some() {
            return Err(unsupported(
                "pocket finish adjacent walls must be ordinary perpendicular planar quads",
            ));
        }
        for k in [i, j] {
            let candidates = f
                .vertices
                .iter()
                .filter(|v| !ids.contains(v))
                .filter_map(|v| {
                    let d = sub(source.vertices[v], points[k]);
                    let z = dot(d, n);
                    let residual: [f64; 3] = std::array::from_fn(|a| d[a] - z * n[a]);
                    (z.abs() > f64::from(p.width) + eps && dot(residual, residual).sqrt() <= eps)
                        .then_some((*v, z))
                })
                .collect::<Vec<_>>();
            if candidates.len() != 1 {
                return Err(unsupported(
                    "pocket finish needs straight perpendicular wall clearance strictly greater than width",
                ));
            }
            let (other, z) = candidates[0];
            if depth.is_some_and(|d| (d - z).abs() > eps)
                || far.insert(ids[k], other).is_some_and(|v| v != other)
            {
                return Err(unsupported(
                    "pocket finish walls need uniform depth and shared corner rails",
                ));
            }
            depth = Some(z);
        }
        walls.push(id);
    }
    if walls.iter().collect::<BTreeSet<_>>().len() != count
        || ids.iter().any(|v| {
            source
                .faces
                .values()
                .filter(|f| f.vertices.contains(v))
                .count()
                != 3
        })
    {
        return Err(unsupported(
            "pocket finish requires an isolated complete cap/wall ring",
        ));
    }
    let touched = std::iter::once(face)
        .chain(walls.iter().copied())
        .collect::<BTreeSet<_>>();
    for present in [
        touched
            .iter()
            .filter(|id| source.game_attributes.uv1.contains_key(id))
            .count(),
        touched
            .iter()
            .filter(|id| source.game_attributes.colors.contains_key(id))
            .count(),
    ] {
        if present != 0 && present != touched.len() {
            return Err(unsupported(
                "pocket finish optional channels must cover every touched chart or none",
            ));
        }
    }
    let charts = touched
        .iter()
        .map(|&id| Ok((id, Chart::new(source, id)?)))
        .collect::<Result<BTreeMap<_, _>, ModelError>>()?;
    let mut mesh = source.clone();
    let mut generated = vec![];
    let sign = depth.unwrap().signum();
    for s in 0..=p.segments {
        let t = f64::from(s) / f64::from(p.segments);
        let theta = t * std::f64::consts::FRAC_PI_2;
        let (offset, z) = if p.profile == opening_rim::Profile::Round {
            (
                f64::from(p.width) * (1. - theta.sin()),
                f64::from(p.width) * (1. - theta.cos()),
            )
        } else {
            (f64::from(p.width) * (1. - t), f64::from(p.width) * t)
        };
        let mut ring = vec![];
        for i in 0..count {
            let exact: [f64; 3] = std::array::from_fn(|k| {
                f64::from(points[i][k]) + offset * miters[i][k] + sign * z * n[k]
            });
            let rounded = exact.map(|v| v as f32);
            if exact.iter().zip(rounded).any(|(a, b)| {
                !b.is_finite() || (a - f64::from(b)).abs() > f64::from(p.width) * 1e-5
            }) {
                return Err(unsupported(
                    "pocket finish f32 rounding exceeds 1e-5 of width",
                ));
            }
            ring.push(add_vertex(&mut mesh, rounded)?);
        }
        generated.push(ring);
    }
    let last = p.segments as usize;
    let mut provenance = BTreeMap::new();
    for &id in &touched {
        let sf = &source.faces[&id];
        let mut f = sf.clone();
        let mut ws = vec![];
        for (k, v) in f.vertices.iter_mut().enumerate() {
            if let Some(i) = ids.iter().position(|old| old == v) {
                *v = generated[if id == face { 0 } else { last }][i];
                ws.push(charts[&id].weights(source, id, mesh.vertices[v])?);
            } else {
                ws.push(vec![(k, 1.)]);
            }
        }
        f.corner_uvs = ws
            .iter()
            .map(|w| attribute_transfer::weighted(&sf.corner_uvs, w))
            .collect();
        mesh.faces.insert(id, f);
        attribute_transfer::corners(source, &mut mesh, id, id, &ws);
        if let Some(colors) = source.game_attributes.colors.get(&id) {
            // Affine extrapolation from the first ear may use signed weights.
            // Normalize in f64 so legal constant alpha endpoints stay exact;
            // only channel-scale transfer roundoff may be clamped to 0..1.
            let colors = ws
                .iter()
                .enumerate()
                .map(|(corner,w)| {
                    if let [(index,1.)] = w.as_slice() { return Ok(colors[*index]); }
                    let chart=&charts[&id];
                    let exact_weights=chart.barycentric(chart.project(mesh.vertices[&mesh.faces[&id].vertices[corner]]))?;
                    let total = w.iter().map(|(_, v)| f64::from(*v)).sum::<f64>();
                    let mut value = [0.; 4];
                    for (k, channel) in value.iter_mut().enumerate() {
                        let precise = w
                            .iter()
                            .map(|(i, v)| f64::from(*v) * f64::from(colors[*i][k]))
                            .sum::<f64>()
                            / total;
                        if !precise.is_finite() || !(-2e-6..=1. + 2e-6).contains(&precise) {
                            return Err(unsupported(
                                "pocket finish transferred colors exceed legal endpoint roundoff",
                            ));
                        }
                        *channel = (precise as f32).clamp(0., 1.);
                        let expected = (0..3).map(|j|exact_weights[j]*f64::from(colors[chart.triangle[j]][k])).sum::<f64>();
                        if !expected.is_finite() || (expected-f64::from(*channel)).abs()>2e-6 {
                            return Err(unsupported("pocket finish published color transfer residual exceeds 2e-6 of channel scale"));
                        }
                    }
                    Ok(value)
                })
                .collect::<Result<Vec<_>, ModelError>>()?;
            mesh.game_attributes.colors.insert(id, colors);
        }
        provenance.insert(id, vec![id]);
    }
    let mut finish_faces = vec![];
    let start = if boundary == 0 {
        0
    } else {
        cap.hole_starts[boundary - 1] as usize
    };
    let mut distance = 0f32;
    for i in 0..count {
        let j = (i + 1) % count;
        let d = sub(points[j], points[i]);
        let length = dot(d, d).sqrt() as f32;
        let arc = p.width
            * if p.profile == opening_rim::Profile::Round {
                std::f32::consts::FRAC_PI_2
            } else {
                2f32.sqrt()
            };
        for s in 0..last {
            let a = arc * s as f32 / p.segments as f32;
            let b = arc * (s + 1) as f32 / p.segments as f32;
            let uv = vec![
                [distance + length, a],
                [distance, a],
                [distance, b],
                [distance + length, b],
            ];
            let id = add_face(
                &mut mesh,
                vec![
                    generated[s][j],
                    generated[s][i],
                    generated[s + 1][i],
                    generated[s + 1][j],
                ],
                uv.clone(),
                cap.material,
            )?;
            mesh.faces.get_mut(&id).unwrap().shading = cap.shading;
            if source.game_attributes.uv1.contains_key(&face) {
                mesh.game_attributes.uv1.insert(id, uv);
            }
            if let Some(colors) = source.game_attributes.colors.get(&face) {
                mesh.game_attributes.colors.insert(
                    id,
                    vec![
                        colors[start + j],
                        colors[start + i],
                        colors[start + i],
                        colors[start + j],
                    ],
                );
            }
            provenance.insert(id, vec![face, walls[i]]);
            finish_faces.push(id);
        }
        distance += length;
    }
    prune(&mut mesh);
    rebuild_edges(&mut mesh)?;
    // The selected ring is explicitly replaced even when marked crease=1 by
    // profile_pocket/integrated_panel. Only its longitudinal rails are shortened;
    // their old seam/crease flags follow those descendants. Remote flags survive.
    for old in source.edges.values() {
        let mut pair = old.vertices;
        let mut changed = false;
        for v in &mut pair {
            if let Some(i) = ids.iter().position(|q| q == v) {
                *v = generated[last][i];
                changed = true;
            }
        }
        if changed
            && old.vertices.iter().any(|v| far.values().any(|q| q == v))
            && let Some(e) = mesh
                .edges
                .values_mut()
                .find(|e| key(e.vertices) == key(pair))
        {
            e.seam = old.seam;
            e.crease = old.crease;
        }
    }
    let generated_set = generated.iter().flatten().copied().collect::<BTreeSet<_>>();
    for e in mesh.edges.values_mut() {
        if e.vertices.iter().all(|v| generated_set.contains(v)) {
            e.seam = true;
        }
    }
    validate(&mesh)?;
    spatial::reject_intersections(&mesh)?;
    solid_orientation::certify(&mesh)?;
    let modified = touched.into_iter().collect::<Vec<_>>();
    let mut all = modified.clone();
    all.extend(&finish_faces);
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([
            ("faces".into(), all),
            ("modified_faces".into(), modified),
            ("finish_faces".into(), finish_faces),
        ]),
        provenance,
    )?;
    for (role, ring) in [
        ("boundary", &generated[0]),
        ("wall_boundary", &generated[last]),
    ] {
        let pairs = (0..count)
            .map(|i| key([ring[i], ring[(i + 1) % count]]))
            .collect::<BTreeSet<_>>();
        plan.edge_roles.insert(
            role.into(),
            plan.topology
                .edges
                .iter()
                .filter(|(_, e)| pairs.contains(&key(e.vertices)))
                .map(|(&id, _)| id)
                .collect(),
        );
        plan.vertex_roles.insert(role.into(), ring.clone());
    }
    Ok(plan)
}
