//! Supporting-line offsets in an explicit projection chart, lifted onto source triangles.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Ring {
    /// Absolute inward distance from original projected boundary supporting lines.
    pub chart_width: f32,
    /// Signed displacement along normalized projection_normal after surface lifting.
    pub depth: f32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub projection_normal: [f32; 3],
    pub rings: Vec<Ring>,
}
fn cross2(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn minus(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

pub fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    if !(2..=32).contains(&faces.len()) || !(1..=4).contains(&params.rings.len()) {
        return Err(invalid("curved inset requires 2..32 quads and 1..4 rings"));
    }
    if source.edges.len() > 32768 {
        return Err(unsupported("curved inset exceeds 32768 source edges"));
    }
    boundary_extrude::source_budget(source)?;
    let selected = select_faces(source, faces)?;
    if selected.len() != faces.len() {
        return Err(invalid("curved inset faces must be distinct"));
    }
    let quads = selected
        .iter()
        .map(|id| {
            let f = &source.faces[id];
            if f.vertices.len() != 4 || !f.hole_starts.is_empty() {
                return Err(unsupported("curved inset requires quads without holes"));
            }
            Ok(f.vertices.clone())
        })
        .collect::<Result<Vec<_>, ModelError>>()?;
    let (boundary, _) = quad_junction::disk(&quads, None)?;
    let vertices = quads.iter().flatten().copied().collect::<BTreeSet<_>>();
    let boundary_set = boundary.iter().copied().collect::<BTreeSet<_>>();
    let interior = vertices
        .difference(&boundary_set)
        .copied()
        .collect::<Vec<_>>();
    let n = boundary.len();
    if !(4..=64).contains(&n)
        || params.rings.len() * n + interior.len() > 64
        || params.rings.len() * n + faces.len() > 64
    {
        return Err(unsupported("curved inset exceeds 64 guides/output quads"));
    }
    let mut normal = params.projection_normal.map(f64::from);
    let length = dot(normal, normal).sqrt();
    if !length.is_finite() || length < 1e-12 {
        return Err(invalid(
            "curved inset requires a finite nonzero projection normal",
        ));
    }
    normal = normal.map(|x| x / length);
    let axis = if normal[0].abs() < 0.8 {
        [1., 0., 0.]
    } else {
        [0., 1., 0.]
    };
    let mut u = cross(axis, normal);
    let ul = dot(u, u).sqrt();
    u = u.map(|x| x / ul);
    let v = cross(normal, u);
    let origin = source.vertices[&boundary[0]];
    let projected = vertices
        .iter()
        .map(|&id| {
            let d = sub(source.vertices[&id], origin);
            (id, [dot(d, u), dot(d, v)])
        })
        .collect::<BTreeMap<_, _>>();
    let points = boundary.iter().map(|id| projected[id]).collect::<Vec<_>>();
    let scale = points
        .iter()
        .map(|p| p[0].abs().max(p[1].abs()))
        .fold(0., f64::max);
    let eps = scale * 1e-7;
    if scale <= 1e-10 {
        return Err(unsupported("curved inset chart collapses"));
    }
    let mut triangles = vec![];
    for id in &selected {
        let face = &source.faces[id];
        for tri in face_triangles(source, face)? {
            let ids = tri.map(|i| face.vertices[i]);
            let xy = ids.map(|id| projected[&id]);
            if cross2(minus(xy[1], xy[0]), minus(xy[2], xy[0])) <= scale * scale * 1e-8 {
                return Err(unsupported(
                    "curved inset requires positive well-conditioned source chart triangles",
                ));
            }
            triangles.push((ids, xy));
        }
    }
    let mut inward = vec![];
    for i in 0..n {
        let d = minus(points[(i + 1) % n], points[i]);
        let l = d[0].hypot(d[1]);
        if l <= eps {
            return Err(unsupported("curved inset boundary edge collapses in chart"));
        }
        inward.push([-d[1] / l, d[0] / l]);
    }
    // Convex supporting halfplanes admit straight boundary samples, but no reflex corners.
    for i in 0..n {
        for p in &points {
            let d = minus(*p, points[i]);
            if d[0] * inward[i][0] + d[1] * inward[i][1] < -eps {
                return Err(unsupported(
                    "curved inset requires a convex projected boundary",
                ));
            }
        }
    }
    let mut precision_scale = f64::INFINITY;
    for q in &quads {
        for i in 0..4 {
            let a = source.vertices[&q[i]];
            let b = source.vertices[&q[(i + 1) % 4]];
            precision_scale = precision_scale.min(dot(sub(a, b), sub(a, b)).sqrt());
        }
    }
    let source_scale = precision_scale;
    let mut prior_width = 0.;
    let mut prior_depth = 0.;
    for ring in &params.rings {
        let width = f64::from(ring.chart_width);
        let depth = f64::from(ring.depth);
        if !width.is_finite()
            || width <= prior_width
            || !depth.is_finite()
            || depth.abs() > source_scale * 1e8
        {
            return Err(invalid(
                "curved inset requires increasing positive finite widths and bounded finite depths",
            ));
        }
        precision_scale = precision_scale.min(width - prior_width);
        if depth != 0. {
            precision_scale = precision_scale.min(depth.abs());
        }
        if depth != prior_depth {
            precision_scale = precision_scale.min((depth - prior_depth).abs());
        }
        prior_depth = depth;
        prior_width = width;
    }
    let lift = |p: [f64; 2], depth: f32| -> Result<[f32; 3], ModelError> {
        let mut height: Option<f64> = None;
        for (ids, xy) in &triangles {
            let a = minus(xy[1], xy[0]);
            let b = minus(xy[2], xy[0]);
            let d = minus(p, xy[0]);
            let det = cross2(a, b);
            let w1 = cross2(d, b) / det;
            let w2 = cross2(a, d) / det;
            let weights = [1. - w1 - w2, w1, w2];
            if weights.iter().all(|w| *w >= -1e-7 && *w <= 1. + 1e-7) {
                let h: f64 = ids
                    .iter()
                    .zip(weights)
                    .map(|(id, w)| dot(sub(source.vertices[id], origin), normal) * w)
                    .sum();
                if height.is_some_and(|old| (old - h).abs() > eps * 4.) {
                    return Err(unsupported(
                        "curved inset source chart has ambiguous surface lift",
                    ));
                }
                height = Some(h);
            }
        }
        let h = height
            .ok_or_else(|| unsupported("curved inset guide leaves projected source surface"))?
            + f64::from(depth);
        let exact: [f64; 3] = std::array::from_fn(|k| {
            f64::from(origin[k]) + p[0] * u[k] + p[1] * v[k] + h * normal[k]
        });
        let rounded = exact.map(|x| x as f32);
        if exact.iter().zip(rounded).any(|(a, b)| {
            !b.is_finite()
                || a.abs() > precision_scale * 1e8
                || (a - f64::from(b)).abs() > precision_scale * 8e-6
        }) {
            return Err(unsupported(
                "curved inset exceeds dimension-relative f32 placement bound",
            ));
        }
        Ok(rounded)
    };
    let mut rings = vec![];
    let mut last_xy = vec![];
    let mut previous = 0.;
    for ring in &params.rings {
        let width = f64::from(ring.chart_width);
        if !width.is_finite() || width <= previous || !ring.depth.is_finite() {
            return Err(invalid(
                "curved inset widths must be finite, positive, strictly increasing; depths finite",
            ));
        }
        previous = width;
        let mut xy = vec![];
        for i in 0..n {
            let a = inward[(i + n - 1) % n];
            let b = inward[i];
            let denom = 1. + a[0] * b[0] + a[1] * b[1];
            if denom <= 1. / 32. {
                return Err(unsupported("curved inset miter exceeds eight widths"));
            }
            let shift = [(a[0] + b[0]) * width / denom, (a[1] + b[1]) * width / denom];
            xy.push([points[i][0] + shift[0], points[i][1] + shift[1]]);
        }
        // Every offset vertex must satisfy every original inset halfplane. This
        // catches collapsed edges/corners before the shared full-mesh audit.
        for i in 0..n {
            for p in &xy {
                let d = minus(*p, points[i]);
                if d[0] * inward[i][0] + d[1] * inward[i][1] < width - eps {
                    return Err(unsupported("curved inset width collapses projected cap"));
                }
            }
        }
        rings.push(
            xy.iter()
                .map(|&p| lift(p, ring.depth))
                .collect::<Result<Vec<_>, _>>()?,
        );
        last_xy = xy;
    }
    // Solve the positive mean-value graph Laplacian for interior chart displacement. Retain
    // source interior structure while distributing final boundary shrink coherently.
    let mut neighbors: BTreeMap<VertexId, BTreeSet<VertexId>> = BTreeMap::new();
    for q in &quads {
        for i in 0..4 {
            neighbors.entry(q[i]).or_default().insert(q[(i + 1) % 4]);
            neighbors.entry(q[(i + 1) % 4]).or_default().insert(q[i]);
        }
    }
    let m = interior.len();
    let index = interior
        .iter()
        .enumerate()
        .map(|(i, &id)| (id, i))
        .collect::<BTreeMap<_, _>>();
    let shifts = boundary
        .iter()
        .enumerate()
        .map(|(i, &id)| (id, minus(last_xy[i], points[i])))
        .collect::<BTreeMap<_, _>>();
    let mut matrix = vec![vec![0.; m + 2]; m];
    for (i, id) in interior.iter().enumerate() {
        let mut around = neighbors[id]
            .iter()
            .map(|&other| {
                let d = minus(projected[&other], projected[id]);
                (d[1].atan2(d[0]), other, d)
            })
            .collect::<Vec<_>>();
        around.sort_by(|a, b| a.0.total_cmp(&b.0));
        let count = around.len();
        let mut half = vec![];
        for j in 0..count {
            let a = around[j].2;
            let b = around[(j + 1) % count].2;
            let angle = cross2(a, b).atan2(a[0] * b[0] + a[1] * b[1]);
            if angle <= 1e-8 || angle >= std::f64::consts::PI - 1e-8 {
                return Err(unsupported(
                    "curved inset interior chart fan is ill-conditioned",
                ));
            }
            half.push((angle * 0.5).tan());
        }
        for (j, &(_, other, d)) in around.iter().enumerate() {
            let weight = (half[(j + count - 1) % count] + half[j]) / d[0].hypot(d[1]);
            matrix[i][i] += weight;
            if let Some(&j) = index.get(&other) {
                matrix[i][j] -= weight;
            } else {
                for k in 0..2 {
                    matrix[i][m + k] += weight * shifts[&other][k];
                }
            }
        }
    }
    for (i, row) in matrix.iter_mut().enumerate() {
        let diagonal = row[i];
        if !diagonal.is_finite() || diagonal <= 0. {
            return Err(unsupported("curved inset invalid interior weights"));
        }
        for entry in row {
            *entry /= diagonal;
        }
    }
    let original_matrix = matrix.clone();
    for i in 0..m {
        let pivot = matrix[i][i];
        if pivot <= 1e-10 {
            return Err(unsupported("curved inset interior solve is singular"));
        }
        for value in &mut matrix[i][i..] {
            *value /= pivot;
        }
        let pivot_row = matrix[i].clone();
        for (j, row) in matrix.iter_mut().enumerate() {
            if j != i {
                let factor = row[i];
                for (value, pivot_value) in row[i..].iter_mut().zip(&pivot_row[i..]) {
                    *value -= factor * pivot_value;
                }
            }
        }
    }
    for row in &original_matrix {
        for k in 0..2 {
            let residual = (0..m).map(|j| row[j] * matrix[j][m + k]).sum::<f64>() - row[m + k];
            if !residual.is_finite() || residual.abs() > precision_scale * 1e-8 {
                return Err(unsupported(
                    "curved inset interior solve residual exceeds local precision bound",
                ));
            }
        }
    }
    let mut cap = BTreeMap::new();
    for (i, &id) in interior.iter().enumerate() {
        let p = projected[&id];
        cap.insert(
            id,
            lift(
                [p[0] + matrix[i][m], p[1] + matrix[i][m + 1]],
                params.rings.last().unwrap().depth,
            )?,
        );
    }
    quad_region_inset::build_with_cap(
        source,
        faces,
        &quad_region_inset::Params {
            boundary_anchor: origin,
            anchor_tolerance: (eps * 0.1) as f32,
            rings,
        },
        Some(&cap),
    )
}
