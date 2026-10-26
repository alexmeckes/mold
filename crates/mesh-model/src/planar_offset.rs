//! Owned bounded XY outline offsets. Orthogonal miter regions use a cell
//! arrangement; other joins require simple nonintersecting resulting contours.
use super::*;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProfileOffsetJoin {
    Miter { limit: f64 },
    Bevel,
    Round { segments: u32 },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProfileOffsetJoinedParams {
    pub distance: f64,
    pub join: ProfileOffsetJoin,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProfileOffsetBandParams {
    pub inner_distance: f64,
    pub outer_distance: f64,
    pub join: ProfileOffsetJoin,
}
type Point = [f64; 2];
type Ring = Vec<Point>;
fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1]]
}
fn cross(a: Point, b: Point) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn area(r: &[Point]) -> f64 {
    (0..r.len())
        .map(|i| cross(sub(r[i], r[0]), sub(r[(i + 1) % r.len()], r[0])))
        .sum()
}
fn inside(p: Point, r: &[Point]) -> bool {
    let mut b = false;
    for i in 0..r.len() {
        let a = r[i];
        let c = r[(i + 1) % r.len()];
        if (a[1] > p[1]) != (c[1] > p[1])
            && p[0] < (c[0] - a[0]) * (p[1] - a[1]) / (c[1] - a[1]) + a[0]
        {
            b = !b;
        }
    }
    b
}
fn validate_join(j: &ProfileOffsetJoin) -> Result<(), ModelError> {
    match j {
        ProfileOffsetJoin::Miter { limit }
            if !limit.is_finite() || *limit < 1. || *limit > 1000. =>
        {
            Err(invalid("miter limit must be finite in 1..1000"))
        }
        ProfileOffsetJoin::Round { segments } if !(1..=15).contains(segments) => {
            Err(invalid("round join requires 1..15 segments per corner"))
        }
        _ => Ok(()),
    }
}
fn source_rings(source: &PolyMesh, face: FaceId) -> Result<Vec<Ring>, ModelError> {
    let f = source
        .faces
        .get(&face)
        .ok_or_else(|| invalid("missing offset profile"))?;
    if f.quad_diagonal.is_some()
        || f.vertices.len() > 64
        || f.vertices.iter().any(|v| source.vertices[v][2] != 0.)
        || source
            .faces
            .iter()
            .any(|(id, g)| *id != face && g.vertices.iter().any(|v| f.vertices.contains(v)))
    {
        return Err(unsupported(
            "joined offsets require isolated ordinary XY face at z=0 with at most 64 total corners",
        ));
    }
    if source
        .game_attributes
        .colors
        .get(&face)
        .is_some_and(|c| c.iter().any(|v| *v != c[0]))
        || source
            .edges
            .values()
            .any(|e| (e.crease != 0.) && e.vertices.iter().any(|v| f.vertices.contains(v)))
    {
        return Err(unsupported(
            "offset regenerates planar UV0; nonuniform colors and creases are unsupported",
        ));
    }
    let rings: Vec<Ring> = f
        .ring_ranges()?
        .iter()
        .map(|r| {
            r.clone()
                .map(|i| {
                    let p = source.vertices[&f.vertices[i]];
                    [f64::from(p[0]), f64::from(p[1])]
                })
                .collect()
        })
        .collect();
    if rings
        .iter()
        .enumerate()
        .any(|(i, r)| if i == 0 { area(r) <= 0. } else { area(r) >= 0. })
    {
        return Err(unsupported("offset requires CCW outer and CW holes"));
    }
    Ok(rings)
}
fn joined_rings(rings: &[Ring], d: f64, j: &ProfileOffsetJoin) -> Result<Vec<Ring>, ModelError> {
    if d == 0. {
        return Ok(rings.to_vec());
    }
    let mut result = vec![];
    for r in rings {
        let n = r.len();
        let normals = (0..n)
            .map(|i| {
                let e = sub(r[(i + 1) % n], r[i]);
                let l = e[0].hypot(e[1]);
                [e[1] / l, -e[0] / l]
            })
            .collect::<Vec<_>>();
        let mut q = vec![];
        let mut miters = vec![];
        for i in 0..n {
            let a = normals[(i + n - 1) % n];
            let b = normals[i];
            let det = cross(a, b);
            if det.abs() < 1e-8 {
                return Err(unsupported("offset corner is collinear or near parallel"));
            }
            let v = [d * (b[1] - a[1]) / det, d * (a[0] - b[0]) / det];
            let m = [r[i][0] + v[0], r[i][1] + v[1]];
            miters.push(m);
            if let ProfileOffsetJoin::Miter { limit } = j {
                if v[0].hypot(v[1]) > d.abs() * limit {
                    return Err(unsupported("offset exceeds explicit miter limit"));
                }
                q.push(m);
            } else if det * d <= 0. {
                q.push(m);
            } else {
                let start = [r[i][0] + d * a[0], r[i][1] + d * a[1]];
                let end = [r[i][0] + d * b[0], r[i][1] + d * b[1]];
                q.push(start);
                if let ProfileOffsetJoin::Round { segments } = j {
                    let angle = cross(a, b).atan2(a[0] * b[0] + a[1] * b[1]);
                    let theta = (d * a[1]).atan2(d * a[0]);
                    for k in 1..*segments {
                        let t = theta + angle * f64::from(k) / f64::from(*segments);
                        q.push([r[i][0] + d.abs() * t.cos(), r[i][1] + d.abs() * t.sin()]);
                    }
                }
                q.push(end);
            }
        }
        for i in 0..n {
            let a = sub(r[(i + 1) % n], r[i]);
            let b = sub(miters[(i + 1) % n], miters[i]);
            if a[0] * b[0] + a[1] * b[1] <= 0. {
                return Err(unsupported(
                    "nonorthogonal offset edge collapses or reverses",
                ));
            }
        }
        if q.len() > 64 {
            return Err(unsupported("offset ring exceeds 64 corners"));
        }
        if area(&q) * area(r) <= 0. {
            return Err(unsupported("offset contour reverses orientation"));
        }
        result.push(q);
    }
    Ok(result)
}
fn orthogonal(rings: &[Ring]) -> bool {
    rings.iter().all(|r| {
        (0..r.len()).all(|i| {
            let e = sub(r[(i + 1) % r.len()], r[i]);
            (e[0] == 0.) != (e[1] == 0.)
        })
    })
}
mod grid;
use grid::grid_regions;
// Generated feature size controls conversion independently of source edge size.
fn output_scale(rings: &[Ring], mut scale: f64) -> Result<f64, ModelError> {
    let mut edges = vec![];
    for (ring, r) in rings.iter().enumerate() {
        for i in 0..r.len() {
            let a = r[i];
            let b = r[(i + 1) % r.len()];
            let e = sub(b, a);
            scale = scale.min(e[0].hypot(e[1]));
            edges.push((ring, i, a, b));
        }
    }
    let distance = |p: Point, a: Point, b: Point| {
        let e = sub(b, a);
        let q = sub(p, a);
        let t = ((q[0] * e[0] + q[1] * e[1]) / (e[0] * e[0] + e[1] * e[1])).clamp(0., 1.);
        (q[0] - t * e[0]).hypot(q[1] - t * e[1])
    };
    for (index, &(r, i, a, b)) in edges.iter().enumerate() {
        for &(s, j, c, d) in &edges[index + 1..] {
            if r == s && (i == j || (i + 1) % rings[r].len() == j || (j + 1) % rings[r].len() == i)
            {
                continue;
            }
            for value in [
                distance(a, c, d),
                distance(b, c, d),
                distance(c, a, b),
                distance(d, a, b),
            ] {
                scale = scale.min(value);
            }
        }
    }
    if scale <= 0. || !scale.is_finite() {
        return Err(unsupported(
            "offset has zero or unrepresentable generated feature size",
        ));
    }
    Ok(scale)
}
fn publish(
    source: &PolyMesh,
    out: &mut PolyMesh,
    face: FaceId,
    rings: Vec<Ring>,
    scale: f64,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<BTreeMap<String, Vec<FaceId>>, ModelError> {
    let scale = if rings.is_empty() {
        scale
    } else {
        output_scale(&rings, scale)?
    };
    let sf = &source.faces[&face];
    if rings.iter().any(|r| {
        r.iter().flatten().any(|x| !x.is_finite()) || !area(r).is_finite() || area(r) == 0.
    }) {
        return Err(unsupported("offset component area is unrepresentable"));
    }
    let mut groups = rings
        .iter()
        .filter(|r| area(r) > 0.)
        .cloned()
        .map(|r| vec![r])
        .collect::<Vec<_>>();
    for hole in rings.iter().filter(|r| area(r) < 0.) {
        let owners = groups
            .iter()
            .enumerate()
            .filter(|(_, g)| inside(hole[0], &g[0]))
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        let owner = owners
            .into_iter()
            .min_by(|&a, &b| area(&groups[a][0]).total_cmp(&area(&groups[b][0])))
            .ok_or_else(|| unsupported("offset hole ownership is ambiguous"))?;
        groups[owner].push(hole.clone());
    }
    if groups.len() > 64 {
        return Err(unsupported("offset exceeds 64 components"));
    }
    let uniform = source.game_attributes.colors.get(&face).map(|c| c[0]);
    out.faces.remove(&face);
    out.game_attributes.colors.remove(&face);
    out.game_attributes.uv1.remove(&face);
    for v in &sf.vertices {
        out.vertices.remove(v);
        recipes.remove(v);
    }
    let mut roles = BTreeMap::from([("faces".into(), vec![]), ("components".into(), vec![])]);
    for (component, g) in groups.iter().enumerate() {
        if g.len() > 17 {
            return Err(unsupported("offset exceeds 16 holes per component"));
        }
        let mut points = vec![];
        let mut ranges = vec![];
        for r in g {
            let start = points.len();
            for p in r {
                let q = p.map(|v| v as f32);
                if p.iter()
                    .zip(q)
                    .any(|(a, b)| !b.is_finite() || (*a - f64::from(b)).abs() > scale * 2e-6)
                {
                    return Err(unsupported(
                        "offset exceeds f32 distance/edge-relative precision bound",
                    ));
                }
                points.push(q);
            }
            ranges.push(start..points.len());
        }
        profile::check(&points, &ranges)?;
        let mut vs = vec![];
        for p in &points {
            let id = add_vertex(out, [0.; 3])?;
            recipes.insert(
                id,
                PositionRecipe {
                    vertex: id,
                    terms: vec![],
                    matrix: IDENTITY,
                    offset: [p[0], p[1], 0.],
                },
            );
            vs.push(id);
        }
        let id = add_face(out, vs, points.clone(), sf.material)?;
        let f = out.faces.get_mut(&id).unwrap();
        f.shading = sf.shading;
        f.hole_starts = ranges.iter().skip(1).map(|r| r.start as u32).collect();
        f.hole_names = (0..g.len() - 1)
            .map(|i| format!("offset_hole_{i}"))
            .collect();
        if source.game_attributes.uv1.contains_key(&face) {
            out.game_attributes.uv1.insert(id, points.clone());
        }
        if let Some(c) = uniform {
            out.game_attributes.colors.insert(id, vec![c; points.len()]);
        }
        provenance.insert(id, vec![face]);
        roles.get_mut("faces").unwrap().push(id);
        roles.get_mut("components").unwrap().push(id);
        roles.insert(format!("component_{component}"), vec![id]);
    }
    Ok(roles)
}
fn scale(rings: &[Ring], distances: &[f64]) -> Result<f64, ModelError> {
    if distances.iter().any(|d| !d.is_finite() || d.abs() > 1e6) {
        return Err(invalid(
            "offset distances must be finite and at most 1e6 in magnitude",
        ));
    }
    let mut s = rings
        .iter()
        .flat_map(|r| {
            (0..r.len()).map(|i| {
                let e = sub(r[(i + 1) % r.len()], r[i]);
                e[0].hypot(e[1])
            })
        })
        .fold(f64::INFINITY, f64::min);
    for d in distances {
        if *d != 0. {
            s = s.min(d.abs());
            if rings
                .iter()
                .flatten()
                .flatten()
                .any(|p| p.abs() > d.abs() * 1e8)
            {
                return Err(unsupported(
                    "offset exceeds distance-relative coordinate range 1e8",
                ));
            }
        }
    }
    Ok(s)
}
pub(crate) fn joined(
    source: &PolyMesh,
    out: &mut PolyMesh,
    face: FaceId,
    params: &ProfileOffsetJoinedParams,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<BTreeMap<String, Vec<FaceId>>, ModelError> {
    validate_join(&params.join)?;
    let rings = source_rings(source, face)?;
    let s = scale(&rings, &[params.distance])?;
    let output = if orthogonal(&rings) && matches!(params.join, ProfileOffsetJoin::Miter { .. }) {
        if let ProfileOffsetJoin::Miter { limit } = params.join
            && limit < std::f64::consts::SQRT_2
            && params.distance != 0.
        {
            return Err(unsupported("offset exceeds explicit miter limit"));
        }
        grid_regions(&rings, None, params.distance)?
    } else {
        joined_rings(&rings, params.distance, &params.join)?
    };
    publish(source, out, face, output, s, recipes, provenance)
}
pub(crate) fn band(
    source: &PolyMesh,
    out: &mut PolyMesh,
    face: FaceId,
    params: &ProfileOffsetBandParams,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<BTreeMap<String, Vec<FaceId>>, ModelError> {
    validate_join(&params.join)?;
    if params.inner_distance >= params.outer_distance {
        return Err(invalid("band requires inner_distance < outer_distance"));
    }
    let rings = source_rings(source, face)?;
    let s = scale(
        &rings,
        &[
            params.inner_distance,
            params.outer_distance,
            params.outer_distance - params.inner_distance,
        ],
    )?;
    let output = if orthogonal(&rings) && matches!(params.join, ProfileOffsetJoin::Miter { .. }) {
        if let ProfileOffsetJoin::Miter { limit } = params.join
            && limit < std::f64::consts::SQRT_2
        {
            return Err(unsupported("offset exceeds explicit miter limit"));
        }
        grid_regions(&rings, Some(params.inner_distance), params.outer_distance)?
    } else {
        let mut outer = joined_rings(&rings, params.outer_distance, &params.join)?;
        let inner = joined_rings(&rings, params.inner_distance, &params.join)?;
        outer.extend(inner.into_iter().map(|mut r| {
            r.reverse();
            r
        }));
        outer
    };
    let mut roles = publish(source, out, face, output, s, recipes, provenance)?;
    roles.insert("bands".into(), roles["faces"].clone());
    Ok(roles)
}
