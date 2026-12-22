//! Explicit convex collision proxies. Compound parts retain apertures; no automatic
//! decomposition or fitting is implied. Curved primitives are tessellated proxies.
use super::*;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Shape {
    Box {
        size: [f32; 3],
    },
    Sphere {
        radius: f32,
        segments: u32,
        rings: u32,
    },
    Capsule {
        radius: f32,
        cylinder_height: f32,
        segments: u32,
        rings: u32,
    },
    ConvexHull {
        points: Vec<[f32; 3]>,
    },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub name: String,
    pub shape: Shape,
    pub frame: assembly::Frame,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    pub parts: Vec<Part>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Bounds {
    pub min: [f32; 3],
    pub max: [f32; 3],
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct BuiltPart {
    pub name: String,
    pub mesh: PolyMesh,
    pub bounds: Bounds,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Output {
    pub parts: Vec<BuiltPart>,
    pub bounds: Bounds,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Hit {
    pub part: String,
    pub surface: spatial::SurfaceHit,
}
fn bounds(m: &PolyMesh) -> Bounds {
    let mut b = Bounds {
        min: [f32::INFINITY; 3],
        max: [f32::NEG_INFINITY; 3],
    };
    for p in m.vertices.values() {
        for (k, &value) in p.iter().enumerate() {
            b.min[k] = b.min[k].min(value);
            b.max[k] = b.max[k].max(value);
        }
    }
    b
}
/// At most 64 named parts. Frames have tolerance 1e-5, finite coordinates
/// bounded to 1e6. No scale or reflection is accepted in a frame.
pub fn build(spec: &Spec) -> Result<Output, ModelError> {
    if spec.parts.is_empty() || spec.parts.len() > 64 {
        return Err(invalid("collision requires 1..64 parts"));
    }
    let mut names = BTreeSet::new();
    let mut parts = vec![];
    for p in &spec.parts {
        if p.name.is_empty()
            || p.name.len() > 128
            || !names.insert(&p.name)
            || p.frame
                .translation
                .iter()
                .any(|x| !x.is_finite() || x.abs() > 1e6)
        {
            return Err(invalid("invalid collision name or translation"));
        }
        p.frame.validate()?;
        if let Shape::Sphere {
            segments, rings, ..
        }
        | Shape::Capsule {
            segments, rings, ..
        } = &p.shape
            && (!(3..=64).contains(segments) || !(2..=32).contains(rings))
        {
            return Err(invalid(
                "collision curved proxies require 3..64 segments and 2..32 rings",
            ));
        }
        if matches!(&p.shape, Shape::Capsule { rings: 32, .. }) {
            return Err(invalid("collision capsule rings must be 2..31"));
        }
        let primitive = match &p.shape {
            Shape::Box { size } => Some(Primitive::Box { size: *size }),
            Shape::Sphere {
                radius,
                segments,
                rings,
            } => Some(Primitive::Sphere {
                radius: *radius,
                segments: *segments,
                rings: *rings,
            }),
            Shape::Capsule {
                radius,
                cylinder_height,
                segments,
                rings,
            } => Some(Primitive::Capsule {
                radius: *radius,
                cylinder_height: *cylinder_height,
                segments: *segments,
                hemisphere_rings: *rings,
            }),
            Shape::ConvexHull { .. } => None,
        };
        let mut m = if let Some(primitive) = primitive {
            evaluate_reference(&plan(
                &PolyMesh::default(),
                &Operation::Primitive(primitive),
            )?)?
        } else if let Shape::ConvexHull { points } = &p.shape {
            hull(points)?
        } else {
            unreachable!()
        };
        if m.vertices.values().flatten().any(|x| x.abs() > 1e6) {
            return Err(invalid("collision dimensions exceed 1e6"));
        }
        for v in m.vertices.values_mut() {
            *v = p.frame.transform_point(*v);
        }
        validate(&m)?;
        parts.push(BuiltPart {
            name: p.name.clone(),
            bounds: bounds(&m),
            mesh: m,
        });
    }
    let all = Bounds {
        min: std::array::from_fn(|k| {
            parts
                .iter()
                .map(|p| p.bounds.min[k])
                .fold(f32::INFINITY, f32::min)
        }),
        max: std::array::from_fn(|k| {
            parts
                .iter()
                .map(|p| p.bounds.max[k])
                .fold(f32::NEG_INFINITY, f32::max)
        }),
    };
    let output = Output { parts, bounds: all };
    validate_output(&output)?;
    Ok(output)
}
/// Owned supporting-plane hull for 4..64 input points. Work is bounded by
/// 64 choose 3 plane candidates and 64 side tests each. Coordinates must be
/// finite and <=1e6. Features within 1e-6 of the cloud extent are rejected
/// rather than claimed exact; output is the convex hull of represented inputs.
pub fn hull(points: &[[f32; 3]]) -> Result<PolyMesh, ModelError> {
    if !(4..=64).contains(&points.len())
        || points
            .iter()
            .flatten()
            .any(|x| !x.is_finite() || x.abs() > 1e6)
    {
        return Err(invalid("convex hull needs 4..64 finite bounded points"));
    }
    let lo: [f32; 3] =
        std::array::from_fn(|k| points.iter().map(|p| p[k]).fold(f32::INFINITY, f32::min));
    let hi: [f32; 3] = std::array::from_fn(|k| {
        points
            .iter()
            .map(|p| p[k])
            .fold(f32::NEG_INFINITY, f32::max)
    });
    let scale = (0..3)
        .map(|k| f64::from(hi[k]) - f64::from(lo[k]))
        .fold(0., f64::max);
    if scale <= 0. {
        return Err(invalid("degenerate hull"));
    }
    let eps = scale * 1e-6;
    let mut unique = vec![];
    for &p in points {
        if unique.contains(&p) {
            continue;
        }
        if unique
            .iter()
            .any(|&q| dot(sub(p, q), sub(p, q)).sqrt() < eps)
        {
            return Err(unsupported(
                "hull has points below relative feature tolerance 1e-6",
            ));
        }
        unique.push(p);
    }
    let points = unique;
    let n = points.len();
    let mut facets = BTreeMap::new();
    for i in 0..n {
        for j in i + 1..n {
            for k in j + 1..n {
                let normal = cross(sub(points[j], points[i]), sub(points[k], points[i]));
                let len = dot(normal, normal).sqrt();
                if len <= eps * scale {
                    continue;
                }
                let normal = normal.map(|x| x / len);
                let distances = points
                    .iter()
                    .map(|&p| dot(normal, sub(p, points[i])))
                    .collect::<Vec<_>>();
                if distances.iter().any(|d| *d > eps) && distances.iter().any(|d| *d < -eps) {
                    continue;
                }
                if distances.iter().all(|d| d.abs() <= eps) {
                    continue;
                }
                // Only exactly coplanar (within f64 arithmetic audit tolerance) points may
                // form a polygon. Near-coplanar points would silently flatten a feature.
                if distances
                    .iter()
                    .any(|d| d.abs() > scale * 1e-12 && d.abs() <= eps)
                {
                    return Err(unsupported(
                        "hull has near-coplanar features below relative tolerance 1e-6",
                    ));
                }
                let ids = distances
                    .iter()
                    .enumerate()
                    .filter_map(|(i, d)| (d.abs() <= eps).then_some(i))
                    .collect::<Vec<_>>();
                let normal = if distances.iter().any(|d| *d > eps) {
                    normal.map(|x| -x)
                } else {
                    normal
                };
                facets.entry(ids).or_insert(normal);
            }
        }
    }
    if facets.len() < 4 {
        return Err(invalid("convex hull requires a full-dimensional cloud"));
    }
    let mut m = PolyMesh::default();
    let mut vertex_ids = BTreeMap::new();
    for (ids, normal) in facets {
        let drop = (0..3)
            .max_by(|&a, &b| normal[a].abs().total_cmp(&normal[b].abs()))
            .unwrap();
        let axes = (0..3).filter(|k| *k != drop).collect::<Vec<_>>();
        let p2 = |i: usize| [f64::from(points[i][axes[0]]), f64::from(points[i][axes[1]])];
        let turn = |a: usize, b: usize, c: usize| {
            let a = p2(a);
            let b = p2(b);
            let c = p2(c);
            (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
        };
        let mut sorted = ids;
        sorted.sort_by(|&a, &b| {
            p2(a)[0]
                .total_cmp(&p2(b)[0])
                .then(p2(a)[1].total_cmp(&p2(b)[1]))
        });
        let mut ring = vec![];
        for &i in &sorted {
            while ring.len() >= 2 && turn(ring[ring.len() - 2], ring[ring.len() - 1], i) <= 0. {
                ring.pop();
            }
            ring.push(i);
        }
        let lower = ring.len();
        for &i in sorted.iter().rev().skip(1) {
            while ring.len() > lower && turn(ring[ring.len() - 2], ring[ring.len() - 1], i) <= 0. {
                ring.pop();
            }
            ring.push(i);
        }
        ring.pop();
        if ring.len() < 3 {
            return Err(invalid("degenerate hull facet"));
        }
        let actual = cross(
            sub(points[ring[1]], points[ring[0]]),
            sub(points[ring[2]], points[ring[0]]),
        );
        if dot(actual, normal) < 0. {
            ring.reverse();
        }
        let mut verts = vec![];
        for i in ring {
            let id = if let Some(id) = vertex_ids.get(&i) {
                *id
            } else {
                let id = add_vertex(&mut m, points[i])?;
                vertex_ids.insert(i, id);
                id
            };
            verts.push(id);
        }
        let uv = vec![[0.; 2]; verts.len()];
        add_face(&mut m, verts, uv, 0)?;
    }
    rebuild_edges(&mut m)?;
    validate(&m)?;
    let mut boundary = BTreeMap::<[VertexId; 2], Vec<[VertexId; 2]>>::new();
    for f in m.faces.values() {
        for (i, j) in f.boundary_corner_pairs()? {
            let e = [f.vertices[i], f.vertices[j]];
            boundary.entry(key(e)).or_default().push(e);
        }
    }
    if boundary
        .values()
        .any(|e| e.len() != 2 || e[0] != [e[1][1], e[1][0]])
    {
        return Err(unsupported("hull closure audit failed"));
    }
    // Certify that every facet supports the entire input cloud. The signed
    // volume uses an input anchor to avoid cancellation from world offsets.
    let anchor = points[0];
    let mut volume = 0.;
    for f in m.faces.values() {
        let a = m.vertices[&f.vertices[0]];
        let b = m.vertices[&f.vertices[1]];
        let c = m.vertices[&f.vertices[2]];
        let normal = cross(sub(b, a), sub(c, a));
        let len = dot(normal, normal).sqrt();
        if points.iter().any(|&p| dot(normal, sub(p, a)) > eps * len) {
            return Err(unsupported("hull support-plane audit failed"));
        }
        for pair in f.vertices[1..].windows(2) {
            volume += dot(
                sub(a, anchor),
                cross(
                    sub(m.vertices[&pair[0]], anchor),
                    sub(m.vertices[&pair[1]], anchor),
                ),
            ) / 6.;
        }
    }
    if volume <= scale.powi(3) * 1e-10 {
        return Err(unsupported(
            "hull volume is below relative numeric audit bound",
        ));
    }
    Ok(m)
}
/// Validates mutable or deserialized outputs before solid queries. Parts must be
/// closed outward convex surfaces, with matching cached bounds. Plane audits use
/// 1e-6 of part extent to accommodate represented f32 rotations and curved proxies.
pub fn validate_output(output: &Output) -> Result<(), ModelError> {
    if output.parts.is_empty() || output.parts.len() > 64 {
        return Err(invalid("collision output requires 1..64 parts"));
    }
    let mut names = BTreeSet::new();
    for part in &output.parts {
        let m = &part.mesh;
        if part.name.is_empty()
            || part.name.len() > 128
            || !names.insert(&part.name)
            || m.faces.len() < 4
            || m.faces.len() > 8192
            || m.vertices.len() < 4
            || m.vertices.len() > 4096
        {
            return Err(invalid(
                "collision output requires unique names and bounded nonempty solids",
            ));
        }
        validate(m)?;
        if m.vertices.values().flatten().any(|v| v.abs() > 1e6) {
            return Err(invalid("collision coordinates exceed 1e6"));
        }
        let actual = bounds(m);
        if actual != part.bounds {
            return Err(invalid("collision part cached bounds mismatch"));
        }
        let scale = (0..3)
            .map(|k| actual.max[k] as f64 - actual.min[k] as f64)
            .fold(0f64, f64::max);
        if scale <= 0. {
            return Err(invalid("collision solid has zero extent"));
        }
        let mut edges = BTreeMap::<[VertexId; 2], Vec<[VertexId; 2]>>::new();
        let center: [f64; 3] = std::array::from_fn(|k| {
            m.vertices.values().map(|p| p[k] as f64).sum::<f64>() / m.vertices.len() as f64
        });
        let mut volume = 0.;
        for f in m.faces.values() {
            if !f.hole_starts.is_empty() {
                return Err(invalid("collision convex faces cannot have holes"));
            }
            for (i, j) in f.boundary_corner_pairs()? {
                let e = [f.vertices[i], f.vertices[j]];
                edges.entry(key(e)).or_default().push(e);
            }
            for t in face_triangles(m, f)? {
                let p = t.map(|i| m.vertices[&f.vertices[i]].map(f64::from));
                let d = |a: [f64; 3], b: [f64; 3]| std::array::from_fn(|k| a[k] - b[k]);
                let n = cross(d(p[1], p[0]), d(p[2], p[0]));
                let len = dot(n, n).sqrt();
                if len == 0.
                    || m.vertices
                        .values()
                        .any(|&v| dot(n, d(v.map(f64::from), p[0])) > len * scale * 1e-6)
                {
                    return Err(invalid("collision part is not outward convex"));
                }
                volume += dot(d(p[0], center), cross(d(p[1], center), d(p[2], center))) / 6.;
            }
        }
        if edges
            .values()
            .any(|e| e.len() != 2 || e[0] != [e[1][1], e[1][0]])
            || volume <= scale.powi(3) * 1e-12
        {
            return Err(invalid(
                "collision part must be closed with positive volume",
            ));
        }
    }
    let actual = Bounds {
        min: std::array::from_fn(|k| {
            output
                .parts
                .iter()
                .map(|p| p.bounds.min[k])
                .fold(f32::INFINITY, f32::min)
        }),
        max: std::array::from_fn(|k| {
            output
                .parts
                .iter()
                .map(|p| p.bounds.max[k])
                .fold(f32::NEG_INFINITY, f32::max)
        }),
    };
    if output.bounds != actual {
        return Err(invalid("collision aggregate cached bounds mismatch"));
    }
    Ok(())
}
/// Membership in the union of the tessellated convex parts, including boundary.
pub fn contains(output: &Output, point: [f64; 3]) -> Result<bool, ModelError> {
    if point.iter().any(|x| !x.is_finite()) {
        return Err(invalid("collision query point must be finite"));
    }
    validate_output(output)?;
    for part in &output.parts {
        let tolerance = (0..3)
            .map(|k| part.bounds.max[k] as f64 - part.bounds.min[k] as f64)
            .fold(0f64, f64::max)
            * 1e-7;
        let mut inside = true;
        'faces: for f in part.mesh.faces.values() {
            for tri in face_triangles(&part.mesh, f)? {
                let p = tri.map(|i| part.mesh.vertices[&f.vertices[i]].map(f64::from));
                let diff = |x: [f64; 3], y: [f64; 3]| std::array::from_fn(|k| x[k] - y[k]);
                let n = cross(diff(p[1], p[0]), diff(p[2], p[0]));
                if dot(n, diff(point, p[0])) > tolerance * dot(n, n).sqrt() {
                    inside = false;
                    break 'faces;
                }
            }
        }
        if inside {
            return Ok(true);
        }
    }
    Ok(false)
}
pub fn ray_cast(
    output: &Output,
    origin: [f64; 3],
    direction: [f64; 3],
) -> Result<Option<Hit>, ModelError> {
    validate_output(output)?;
    if origin
        .iter()
        .chain(direction.iter())
        .any(|v| !v.is_finite())
        || direction.iter().all(|v| *v == 0.)
    {
        return Err(invalid(
            "collision ray requires finite origin and nonzero finite direction",
        ));
    }
    let mut result: Option<Hit> = None;
    for p in &output.parts {
        if let Some(surface) = spatial::SpatialIndex::new(&p.mesh)?.ray_cast(origin, direction)?
            && result
                .as_ref()
                .is_none_or(|h| surface.distance < h.surface.distance)
        {
            result = Some(Hit {
                part: p.name.clone(),
                surface,
            });
        }
    }
    Ok(result)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AutoCollisionMode {
    ConvexHull,
    Box,
    Obb,
    Capsule,
    CompoundConvex,
    Vhacd,
}

/// Configuration for clipped-mesh volumetric convex decomposition ([`decompose_convex_vhacd`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct VhacdOptions {
    /// Maximum number of output convex hulls (`1..=64`, default `16`).
    pub max_hulls: usize,
    /// Target normalized volumetric concavity threshold `(hull_vol - part_vol) / hull_vol`
    /// in `0.0..=1.0` (default `0.03`).
    pub max_concavity: f64,
    /// Maximum vertices per individual convex hull (`4..=256`, default `32`).
    pub max_vertices_per_hull: usize,
    /// Number of uniform split quantiles sampled per candidate axis (`1..=32`, default `8`).
    pub resolution_splits: usize,
}

impl Default for VhacdOptions {
    fn default() -> Self {
        Self {
            max_hulls: 16,
            max_concavity: 0.03,
            max_vertices_per_hull: 32,
            resolution_splits: 8,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FittedCollisionPart {
    pub name: String,
    pub kind: String,
    pub mesh: PolyMesh,
    pub bounds: Bounds,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FittedCollision {
    pub parts: Vec<FittedCollisionPart>,
    pub bounds: Bounds,
    pub containment_ratio: f32,
    pub total_volume: f64,
}

fn vsub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn vnorm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

fn vunit(a: [f64; 3]) -> Option<[f64; 3]> {
    let n = vnorm(a);
    if n.is_finite() && n > 1e-18 {
        Some([a[0] / n, a[1] / n, a[2] / n])
    } else {
        None
    }
}

fn jacobi_pca(points: &[[f64; 3]]) -> [[f64; 3]; 3] {
    let n = points.len() as f64;
    if n <= 0.0 {
        return [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    }
    let mut mean = [0.0_f64; 3];
    for p in points {
        for k in 0..3 {
            mean[k] += p[k];
        }
    }
    for m in &mut mean {
        *m /= n;
    }
    let mut a = [[0.0_f64; 3]; 3];
    for p in points {
        let d = vsub(*p, mean);
        for i in 0..3 {
            for j in i..3 {
                a[i][j] += d[i] * d[j];
            }
        }
    }
    for row in &mut a {
        for cell in row.iter_mut() {
            *cell /= n;
        }
    }
    a[1][0] = a[0][1];
    a[2][0] = a[0][2];
    a[2][1] = a[1][2];
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..32 {
        for (p, q) in [(0usize, 1usize), (0, 2), (1, 2)] {
            let apq = a[p][q];
            if apq.abs() <= 1e-15 * (a[p][p].abs() + a[q][q].abs() + 1.0) {
                continue;
            }
            let tau = (a[q][q] - a[p][p]) / (2.0 * apq);
            let t = if tau >= 0.0 {
                1.0 / (tau + (1.0 + tau * tau).sqrt())
            } else {
                -1.0 / (-tau + (1.0 + tau * tau).sqrt())
            };
            let c = 1.0 / (1.0 + t * t).sqrt();
            let s = t * c;
            let r = 3 - p - q;
            let app = a[p][p];
            let aqq = a[q][q];
            let arp = a[r][p];
            let arq = a[r][q];
            a[p][p] = app - t * apq;
            a[q][q] = aqq + t * apq;
            a[p][q] = 0.0;
            a[q][p] = 0.0;
            a[r][p] = c * arp - s * arq;
            a[p][r] = a[r][p];
            a[r][q] = s * arp + c * arq;
            a[q][r] = a[r][q];
            for row in &mut v {
                let vp = row[p];
                let vq = row[q];
                row[p] = c * vp - s * vq;
                row[q] = s * vp + c * vq;
            }
        }
    }
    let mut order = [0usize, 1, 2];
    order.sort_by(|&i, &j| a[j][j].total_cmp(&a[i][i]).then(i.cmp(&j)));
    let col = |j: usize| [v[0][j], v[1][j], v[2][j]];
    let u0 = vunit(col(order[0])).unwrap_or([1.0, 0.0, 0.0]);
    let raw1 = col(order[1]);
    let d10 = dot(raw1, u0);
    let u1 = vunit([
        raw1[0] - d10 * u0[0],
        raw1[1] - d10 * u0[1],
        raw1[2] - d10 * u0[2],
    ])
    .unwrap_or_else(|| {
        let fb = if u0[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let d = dot(fb, u0);
        vunit([fb[0] - d * u0[0], fb[1] - d * u0[1], fb[2] - d * u0[2]]).unwrap()
    });
    let u2 = vunit(cross(u0, u1)).unwrap_or([0.0, 0.0, 1.0]);
    [u0, u1, u2]
}

fn frame_from_columns(
    cols: [[f64; 3]; 3],
    translation: [f64; 3],
) -> Result<assembly::Frame, ModelError> {
    let u0 = vunit(cols[0]).ok_or_else(|| invalid("degenerate frame basis"))?;
    let d10 = dot(cols[1], u0);
    let u1 = vunit([
        cols[1][0] - d10 * u0[0],
        cols[1][1] - d10 * u0[1],
        cols[1][2] - d10 * u0[2],
    ])
    .ok_or_else(|| invalid("degenerate frame basis"))?;
    let u2 = vunit(cross(u0, u1)).ok_or_else(|| invalid("degenerate frame basis"))?;
    let rot = [
        [u0[0] as f32, u1[0] as f32, u2[0] as f32],
        [u0[1] as f32, u1[1] as f32, u2[1] as f32],
        [u0[2] as f32, u1[2] as f32, u2[2] as f32],
    ];
    let frame = assembly::Frame {
        translation: [
            translation[0] as f32,
            translation[1] as f32,
            translation[2] as f32,
        ],
        rotation: rot,
    };
    frame.validate()?;
    Ok(frame)
}

fn mesh_signed_volume(m: &PolyMesh) -> Result<f64, ModelError> {
    let Some(&anchor) = m.vertices.values().next() else {
        return Ok(0.0);
    };
    let anchor = anchor.map(f64::from);
    let mut vol = 0.0_f64;
    for f in m.faces.values() {
        for tri in face_triangles(m, f)? {
            let p = tri.map(|i| vsub(m.vertices[&f.vertices[i]].map(f64::from), anchor));
            vol += dot(p[0], cross(p[1], p[2])) / 6.0;
        }
    }
    Ok(vol)
}

type PartPlanes = (Vec<([f64; 3], [f64; 3])>, f64);

fn part_planes(m: &PolyMesh) -> Result<PartPlanes, ModelError> {
    let b = bounds(m);
    let scale = (0..3)
        .map(|k| f64::from(b.max[k]) - f64::from(b.min[k]))
        .fold(0.0_f64, f64::max)
        .max(1e-6);
    let mut planes = Vec::new();
    for f in m.faces.values() {
        for tri in face_triangles(m, f)? {
            let p = tri.map(|i| m.vertices[&f.vertices[i]].map(f64::from));
            let n = cross(vsub(p[1], p[0]), vsub(p[2], p[0]));
            if let Some(unit_n) = vunit(n) {
                planes.push((unit_n, p[0]));
            }
        }
    }
    Ok((planes, scale))
}

fn point_in_planes(point: [f64; 3], planes: &[([f64; 3], [f64; 3])], tol: f64) -> bool {
    planes.iter().all(|&(n, p0)| dot(n, vsub(point, p0)) <= tol)
}

fn fit_obb_mesh(points: &[[f64; 3]], min_thickness: f32) -> Result<PolyMesh, ModelError> {
    let axes = jacobi_pca(points);
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for &p in points {
        for k in 0..3 {
            let proj = dot(p, axes[k]);
            lo[k] = lo[k].min(proj);
            hi[k] = hi[k].max(proj);
        }
    }
    let scale = (0..3)
        .map(|k| hi[k] - lo[k])
        .fold(0.0_f64, f64::max)
        .max(f64::from(min_thickness));
    let pad = scale * 1e-4;
    let size: [f32; 3] =
        std::array::from_fn(|k| ((hi[k] - lo[k] + 2.0 * pad) as f32).max(min_thickness));
    let mid: [f64; 3] = std::array::from_fn(|k| 0.5 * (lo[k] + hi[k]));
    let center: [f64; 3] =
        std::array::from_fn(|r| axes[0][r] * mid[0] + axes[1][r] * mid[1] + axes[2][r] * mid[2]);
    let frame = frame_from_columns(axes, center)?;
    let mut m = evaluate_reference(&plan(
        &PolyMesh::default(),
        &Operation::Primitive(Primitive::Box { size }),
    )?)?;
    for v in m.vertices.values_mut() {
        *v = frame.transform_point(*v);
    }
    validate(&m)?;
    Ok(m)
}

fn fit_capsule_mesh(points: &[[f64; 3]], min_thickness: f32) -> Result<PolyMesh, ModelError> {
    let pca = jacobi_pca(points);
    // Align local +Z to major PCA axis pca[0], local +X to pca[1], local +Y to pca[2].
    let z_axis = pca[0];
    let x_axis = pca[1];
    let y_axis = vunit(cross(z_axis, x_axis)).unwrap_or(pca[2]);
    let cols = [x_axis, y_axis, z_axis];

    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for &p in points {
        for k in 0..3 {
            let proj = dot(p, cols[k]);
            lo[k] = lo[k].min(proj);
            hi[k] = hi[k].max(proj);
        }
    }
    let mid: [f64; 3] = std::array::from_fn(|k| 0.5 * (lo[k] + hi[k]));
    let center: [f64; 3] =
        std::array::from_fn(|r| cols[0][r] * mid[0] + cols[1][r] * mid[1] + cols[2][r] * mid[2]);
    let frame = frame_from_columns(cols, center)?;

    let local_pts: Vec<[f64; 3]> = points
        .iter()
        .map(|&p| {
            let d = vsub(p, center);
            [dot(d, cols[0]), dot(d, cols[1]), dot(d, cols[2])]
        })
        .collect();

    let segments = 16u32;
    let rings = 6u32;
    let sag = 1.0
        / ((std::f64::consts::PI / f64::from(segments)).cos()
            * (std::f64::consts::FRAC_PI_2 / f64::from(rings)).cos())
        * (1.0 + 2e-3);
    let r_raw = local_pts
        .iter()
        .map(|p| p[0].hypot(p[1]))
        .fold(0.0_f64, f64::max);
    let min_t = f64::from(min_thickness);
    let mut radius = (r_raw * sag).max(min_t * 0.5);

    for _ in 0..4 {
        let mut half_h = min_t * 0.5;
        for p in &local_pts {
            let rp = p[0].hypot(p[1]);
            let cap_z = (radius * radius - rp * rp).max(0.0).sqrt();
            let req = p[2].abs() - cap_z / sag;
            if req > half_h {
                half_h = req;
            }
        }
        let cylinder_height = (2.0 * half_h).max(min_t) as f32;
        let out = build(&Spec {
            parts: vec![Part {
                name: "capsule".into(),
                shape: Shape::Capsule {
                    radius: radius as f32,
                    cylinder_height,
                    segments,
                    rings,
                },
                frame: frame.clone(),
            }],
        })?;
        let candidate = out.parts.into_iter().next().unwrap().mesh;
        let (planes, scale) = part_planes(&candidate)?;
        let tol = scale * 1e-4;
        if points.iter().all(|&p| point_in_planes(p, &planes, tol)) {
            return Ok(candidate);
        }
        radius *= 1.04;
    }

    // Guaranteed enclosing fallback if an extreme aspect ratio still needed slightly more margin.
    let max_z = local_pts.iter().map(|p| p[2].abs()).fold(0.0_f64, f64::max);
    let out = build(&Spec {
        parts: vec![Part {
            name: "capsule".into(),
            shape: Shape::Capsule {
                radius: (radius * 1.05) as f32,
                cylinder_height: (2.0 * max_z).max(min_t) as f32,
                segments,
                rings,
            },
            frame,
        }],
    })?;
    Ok(out.parts.into_iter().next().unwrap().mesh)
}

#[derive(Clone)]
struct QhFace {
    verts: [usize; 3],
    normal: [f64; 3],
    offset: f64,
    alive: bool,
}

fn make_qh_face(pts: &[[f64; 3]], verts: [usize; 3], inside: [f64; 3]) -> Option<QhFace> {
    let a = pts[verts[0]];
    let b = pts[verts[1]];
    let c = pts[verts[2]];
    let n = cross(vsub(b, a), vsub(c, a));
    let mut unit_n = vunit(n)?;
    let mut verts = verts;
    if dot(unit_n, vsub(inside, a)) > 0.0 {
        verts.swap(1, 2);
        unit_n = [-unit_n[0], -unit_n[1], -unit_n[2]];
    }
    let offset = dot(unit_n, a);
    Some(QhFace {
        verts,
        normal: unit_n,
        offset,
        alive: true,
    })
}

fn quickhull_3d(pts: &[[f64; 3]], scale: f64) -> Option<(Vec<usize>, Vec<[usize; 3]>)> {
    if pts.len() < 4 || scale <= 0.0 {
        return None;
    }
    let i0 = (0..pts.len()).min_by(|&a, &b| {
        pts[a][0]
            .total_cmp(&pts[b][0])
            .then(pts[a][1].total_cmp(&pts[b][1]))
            .then(pts[a][2].total_cmp(&pts[b][2]))
            .then(a.cmp(&b))
    })?;
    let i1 = (0..pts.len()).max_by(|&a, &b| {
        let da = vsub(pts[a], pts[i0]);
        let db = vsub(pts[b], pts[i0]);
        dot(da, da).total_cmp(&dot(db, db)).then(b.cmp(&a))
    })?;
    let e01 = vsub(pts[i1], pts[i0]);
    if vnorm(e01) <= scale * 1e-6 {
        return None;
    }
    let i2 = (0..pts.len()).max_by(|&a, &b| {
        let ca = cross(e01, vsub(pts[a], pts[i0]));
        let cb = cross(e01, vsub(pts[b], pts[i0]));
        dot(ca, ca).total_cmp(&dot(cb, cb)).then(b.cmp(&a))
    })?;
    let n012 = vunit(cross(e01, vsub(pts[i2], pts[i0])))?;
    let i3 = (0..pts.len()).max_by(|&a, &b| {
        let da = dot(n012, vsub(pts[a], pts[i0])).abs();
        let db = dot(n012, vsub(pts[b], pts[i0])).abs();
        da.total_cmp(&db).then(b.cmp(&a))
    })?;
    if dot(n012, vsub(pts[i3], pts[i0])).abs() <= scale * 1e-6 {
        return None;
    }

    let inside = [
        0.25 * (pts[i0][0] + pts[i1][0] + pts[i2][0] + pts[i3][0]),
        0.25 * (pts[i0][1] + pts[i1][1] + pts[i2][1] + pts[i3][1]),
        0.25 * (pts[i0][2] + pts[i1][2] + pts[i2][2] + pts[i3][2]),
    ];

    let mut faces = vec![
        make_qh_face(pts, [i0, i1, i2], inside)?,
        make_qh_face(pts, [i0, i3, i1], inside)?,
        make_qh_face(pts, [i1, i3, i2], inside)?,
        make_qh_face(pts, [i2, i3, i0], inside)?,
    ];

    let eps_hull = scale * 1e-7;
    let eps_vis = scale * 1e-9;
    let eps_area = scale * scale * 1e-12;
    let mut skipped = vec![false; pts.len()];
    skipped[i0] = true;
    skipped[i1] = true;
    skipped[i2] = true;
    skipped[i3] = true;

    let max_iters = pts.len() * 2 + 64;
    for _ in 0..max_iters {
        let mut best_pt: Option<(f64, usize)> = None;
        for f in &faces {
            if !f.alive {
                continue;
            }
            for (pi, &p) in pts.iter().enumerate() {
                if skipped[pi] {
                    continue;
                }
                let d = dot(f.normal, p) - f.offset;
                if d > eps_hull {
                    let better = match best_pt {
                        None => true,
                        Some((bd, bpi)) => d > bd + 1e-12 || ((d - bd).abs() <= 1e-12 && pi < bpi),
                    };
                    if better {
                        best_pt = Some((d, pi));
                    }
                }
            }
        }
        let Some((_, p_far)) = best_pt else {
            break;
        };
        skipped[p_far] = true;

        let mut visible = vec![false; faces.len()];
        for (fi, f) in faces.iter().enumerate() {
            if f.alive && dot(f.normal, pts[p_far]) - f.offset > eps_vis {
                visible[fi] = true;
            }
        }

        // Horizon-merging refinement: expand visible set until every horizon edge produces
        // a valid, non-degenerate outward triangle and forms a single simple cycle.
        let mut valid_horizon = false;
        let mut horizon: Vec<(usize, usize)> = Vec::new();
        for _ in 0..faces.len() {
            let mut vis_half_edges = BTreeSet::<(usize, usize)>::new();
            for (fi, f) in faces.iter().enumerate() {
                if visible[fi] {
                    for k in 0..3 {
                        vis_half_edges.insert((f.verts[k], f.verts[(k + 1) % 3]));
                    }
                }
            }
            horizon.clear();
            for &(a, b) in &vis_half_edges {
                if !vis_half_edges.contains(&(b, a)) {
                    horizon.push((a, b));
                }
            }
            if horizon.len() < 3 {
                valid_horizon = false;
                break;
            }

            let mut expanded = false;
            // Check every horizon edge produces a valid non-degenerate outward face.
            for &(a, b) in &horizon {
                let n = cross(vsub(pts[b], pts[a]), vsub(pts[p_far], pts[a]));
                let area2 = vnorm(n);
                let outward =
                    area2 > eps_area && dot(n, vsub(inside, pts[a])) < -area2 * scale * 1e-7;
                if !outward {
                    // Find alive non-visible face sharing (b, a) and merge it into visible.
                    if let Some((adj_fi, _)) = faces.iter().enumerate().find(|&(fi, f)| {
                        f.alive
                            && !visible[fi]
                            && (0..3).any(|k| f.verts[k] == b && f.verts[(k + 1) % 3] == a)
                    }) {
                        visible[adj_fi] = true;
                        expanded = true;
                    }
                }
            }
            if expanded {
                continue;
            }

            // Check manifold single-loop horizon (every vertex has in-degree 1 and out-degree 1).
            let mut out_deg = BTreeMap::<usize, usize>::new();
            let mut in_deg = BTreeMap::<usize, usize>::new();
            for &(a, b) in &horizon {
                *out_deg.entry(a).or_insert(0) += 1;
                *in_deg.entry(b).or_insert(0) += 1;
            }
            let bad_vert = out_deg
                .iter()
                .find(|&(v, &c)| c != 1 || in_deg.get(v).copied().unwrap_or(0) != 1)
                .map(|(&v, _)| v)
                .or_else(|| {
                    in_deg
                        .iter()
                        .find(|&(v, &c)| c != 1 || out_deg.get(v).copied().unwrap_or(0) != 1)
                        .map(|(&v, _)| v)
                });
            if let Some(bv) = bad_vert {
                if let Some((adj_fi, _)) = faces.iter().enumerate().find(|&(fi, f)| {
                    f.alive
                        && !visible[fi]
                        && f.verts.contains(&bv)
                        && dot(f.normal, pts[p_far]) - f.offset >= -scale * 1e-5
                }) {
                    visible[adj_fi] = true;
                    continue;
                }
                valid_horizon = false;
                break;
            }

            valid_horizon = true;
            break;
        }

        if !valid_horizon {
            continue;
        }

        for (fi, f) in faces.iter_mut().enumerate() {
            if visible[fi] {
                f.alive = false;
            }
        }
        for &(a, b) in &horizon {
            let n = cross(vsub(pts[b], pts[a]), vsub(pts[p_far], pts[a]));
            if let Some(unit_n) = vunit(n) {
                faces.push(QhFace {
                    verts: [a, b, p_far],
                    normal: unit_n,
                    offset: dot(unit_n, pts[a]),
                    alive: true,
                });
            }
        }
    }

    let tris: Vec<[usize; 3]> = faces
        .into_iter()
        .filter(|f| f.alive)
        .map(|f| f.verts)
        .collect();
    if tris.len() < 4 {
        return None;
    }
    let used: Vec<usize> = tris
        .iter()
        .flatten()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    Some((used, tris))
}

fn select_extremal_subset(pts: &[[f64; 3]], used: &[usize], limit: usize) -> Vec<usize> {
    let mut dirs: Vec<[f64; 3]> = vec![
        [1.0, 0.0, 0.0],
        [-1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, -1.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, -1.0],
    ];
    for &sx in &[-1.0, 1.0] {
        for &sy in &[-1.0, 1.0] {
            for &sz in &[-1.0, 1.0] {
                dirs.push(vunit([sx, sy, sz]).unwrap());
            }
        }
    }
    for &s1 in &[-1.0, 1.0] {
        for &s2 in &[-1.0, 1.0] {
            dirs.push(vunit([s1, s2, 0.0]).unwrap());
            dirs.push(vunit([s1, 0.0, s2]).unwrap());
            dirs.push(vunit([0.0, s1, s2]).unwrap());
        }
    }
    let extra = limit.saturating_mul(3).max(64);
    let golden = std::f64::consts::PI * (3.0 - 5.0_f64.sqrt());
    for i in 0..extra {
        let y = 1.0 - 2.0 * (i as f64 + 0.5) / extra as f64;
        let r = (1.0 - y * y).max(0.0).sqrt();
        let theta = golden * i as f64;
        dirs.push([r * theta.cos(), y, r * theta.sin()]);
    }

    let mut chosen = BTreeSet::<usize>::new();
    for d in dirs {
        if chosen.len() >= limit {
            break;
        }
        if let Some(&best) = used
            .iter()
            .max_by(|&&a, &&b| dot(d, pts[a]).total_cmp(&dot(d, pts[b])).then(b.cmp(&a)))
        {
            chosen.insert(best);
        }
    }
    if chosen.len() < limit {
        for &u in used {
            if chosen.len() >= limit {
                break;
            }
            chosen.insert(u);
        }
    }
    chosen.into_iter().collect()
}

fn hull_triangles_to_mesh(pts: &[[f32; 3]], tris: &[[usize; 3]]) -> Result<PolyMesh, ModelError> {
    let mut m = PolyMesh::default();
    let mut map = BTreeMap::<usize, VertexId>::new();
    for &tri in tris {
        let mut verts = Vec::with_capacity(3);
        for idx in tri {
            let vid = if let Some(&v) = map.get(&idx) {
                v
            } else {
                let v = add_vertex(&mut m, pts[idx])?;
                map.insert(idx, v);
                v
            };
            verts.push(vid);
        }
        add_face(&mut m, verts, vec![[0.0, 0.0]; 3], 0)?;
    }
    rebuild_edges(&mut m)?;
    validate(&m)?;
    Ok(m)
}

fn verify_closed_convex_part(m: &PolyMesh) -> bool {
    let b = bounds(m);
    let out = Output {
        parts: vec![BuiltPart {
            name: "check".into(),
            mesh: m.clone(),
            bounds: b.clone(),
        }],
        bounds: b,
    };
    validate_output(&out).is_ok()
}

fn fit_convex_hull_mesh(
    points: &[[f64; 3]],
    max_hull_vertices: usize,
    min_thickness: f32,
) -> Result<PolyMesh, ModelError> {
    let limit = max_hull_vertices.clamp(8, 64);
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for &p in points {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let scale = (0..3).map(|k| hi[k] - lo[k]).fold(0.0_f64, f64::max);
    let min_span = (0..3).map(|k| hi[k] - lo[k]).fold(f64::INFINITY, f64::min);
    if !scale.is_finite() || scale <= 0.0 || min_span < scale * 1e-5 {
        return fit_obb_mesh(points, min_thickness);
    }

    // Deduplicate in quantized f32 space so hull facets are exact in f32 storage.
    let dedup_eps = (scale * 1e-5).max(1e-7);
    let mut grid = BTreeMap::<[i64; 3], [f32; 3]>::new();
    for &p in points {
        let pf = [p[0] as f32, p[1] as f32, p[2] as f32];
        let cell = [
            ((f64::from(pf[0]) - lo[0]) / dedup_eps).round() as i64,
            ((f64::from(pf[1]) - lo[1]) / dedup_eps).round() as i64,
            ((f64::from(pf[2]) - lo[2]) / dedup_eps).round() as i64,
        ];
        grid.entry(cell).or_insert(pf);
    }
    let unique_f32: Vec<[f32; 3]> = grid.into_values().collect();
    let unique_f64: Vec<[f64; 3]> = unique_f32.iter().map(|p| p.map(f64::from)).collect();

    let Some((used, tris)) = quickhull_3d(&unique_f64, scale) else {
        return fit_obb_mesh(points, min_thickness);
    };

    let (mut hull_f32, mut hull_tris) = if used.len() <= limit {
        let remap: BTreeMap<usize, usize> = used
            .iter()
            .enumerate()
            .map(|(new_i, &old_i)| (old_i, new_i))
            .collect();
        let hf32: Vec<[f32; 3]> = used.iter().map(|&i| unique_f32[i]).collect();
        let htris: Vec<[usize; 3]> = tris.iter().map(|t| t.map(|i| remap[&i])).collect();
        (hf32, htris)
    } else {
        let subset = select_extremal_subset(&unique_f64, &used, limit);
        let sub_f32: Vec<[f32; 3]> = subset.iter().map(|&i| unique_f32[i]).collect();
        let sub_f64: Vec<[f64; 3]> = sub_f32.iter().map(|p| p.map(f64::from)).collect();
        let Some((_, sub_tris)) = quickhull_3d(&sub_f64, scale) else {
            return fit_obb_mesh(points, min_thickness);
        };
        (sub_f32, sub_tris)
    };

    // Guarantee 100% containment of every original source vertex via exact radial plane inflation.
    let mut center = [0.0_f64; 3];
    for p in &hull_f32 {
        for k in 0..3 {
            center[k] += f64::from(p[k]);
        }
    }
    let inv_n = 1.0 / hull_f32.len() as f64;
    for c in &mut center {
        *c *= inv_n;
    }

    let mut max_ratio = 1.0_f64;
    for &tri in &hull_tris {
        let p = tri.map(|i| hull_f32[i].map(f64::from));
        let Some(n) = vunit(cross(vsub(p[1], p[0]), vsub(p[2], p[0]))) else {
            continue;
        };
        let d_f = dot(n, vsub(p[0], center));
        if d_f <= 1e-12 * scale {
            continue;
        }
        for &src in points {
            let r = dot(n, vsub(src, center)) / d_f;
            if r > max_ratio {
                max_ratio = r;
            }
        }
    }
    if max_ratio > 1.0 + 1e-6 {
        let inflate = max_ratio * (1.0 + 2e-4);
        let inflated_f32: Vec<[f32; 3]> = hull_f32
            .iter()
            .map(|p| {
                std::array::from_fn(|k| {
                    (center[k] + (f64::from(p[k]) - center[k]) * inflate) as f32
                })
            })
            .collect();
        let inflated_f64: Vec<[f64; 3]> = inflated_f32.iter().map(|p| p.map(f64::from)).collect();
        if let Some((_, new_tris)) = quickhull_3d(&inflated_f64, scale * inflate) {
            hull_f32 = inflated_f32;
            hull_tris = new_tris;
        }
    }

    if let Ok(candidate) = hull_triangles_to_mesh(&hull_f32, &hull_tris)
        && verify_closed_convex_part(&candidate)
        && let Ok((planes, p_scale)) = part_planes(&candidate)
        && points
            .iter()
            .all(|&p| point_in_planes(p, &planes, p_scale * 1e-4))
    {
        return Ok(candidate);
    }

    fit_obb_mesh(points, min_thickness)
}

fn tri_soup_signed_volume(tris: &[[[f64; 3]; 3]]) -> f64 {
    let mut sum = 0.0_f64;
    for [a, b, c] in tris {
        sum += dot(*a, cross(*b, *c));
    }
    sum / 6.0
}

fn tri_soup_points(tris: &[[[f64; 3]; 3]]) -> Vec<[f64; 3]> {
    let mut uniq = BTreeMap::<[i64; 3], [f64; 3]>::new();
    for tri in tris {
        for &p in tri {
            let key = [
                (p[0] * 1e6).round() as i64,
                (p[1] * 1e6).round() as i64,
                (p[2] * 1e6).round() as i64,
            ];
            uniq.entry(key).or_insert(p);
        }
    }
    uniq.into_values().collect()
}

fn tri_soup_bounds(tris: &[[[f64; 3]; 3]]) -> ([f64; 3], [f64; 3]) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for tri in tris {
        for p in tri {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
    }
    (lo, hi)
}

fn orthonormal_basis_from_normal(n: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let helper = if n[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let u = vunit(cross(helper, n)).unwrap_or([1.0, 0.0, 0.0]);
    let v = vunit(cross(n, u)).unwrap_or([0.0, 1.0, 0.0]);
    (u, v)
}

fn polygon_2d_area(pts: &[[f64; 2]]) -> f64 {
    let n = pts.len();
    if n < 3 {
        return 0.0;
    }
    let mut a = 0.0_f64;
    for i in 0..n {
        let p = pts[i];
        let q = pts[(i + 1) % n];
        a += p[0] * q[1] - q[0] * p[1];
    }
    0.5 * a
}

fn point_in_tri_2d(p: [f64; 2], a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> bool {
    let cross2 = |o: [f64; 2], u: [f64; 2], v: [f64; 2]| {
        (u[0] - o[0]) * (v[1] - o[1]) - (u[1] - o[1]) * (v[0] - o[0])
    };
    let d1 = cross2(a, b, p);
    let d2 = cross2(b, c, p);
    let d3 = cross2(c, a, p);
    d1 >= -1e-12 && d2 >= -1e-12 && d3 >= -1e-12
}

fn point_in_poly_2d(p: [f64; 2], poly: &[[f64; 2]]) -> bool {
    let mut inside = false;
    let n = poly.len();
    let mut j = n.saturating_sub(1);
    for i in 0..n {
        let pi = poly[i];
        let pj = poly[j];
        if ((pi[1] > p[1]) != (pj[1] > p[1]))
            && (p[0] < (pj[0] - pi[0]) * (p[1] - pi[1]) / (pj[1] - pi[1] + 1e-30) + pi[0])
        {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn ear_clip_2d(poly: &[([f64; 2], [f64; 3])]) -> Vec<[[f64; 3]; 3]> {
    if poly.len() < 3 {
        return Vec::new();
    }
    let mut idx: Vec<usize> = (0..poly.len()).collect();
    let mut out = Vec::with_capacity(poly.len().saturating_sub(2));
    let mut guard = 0usize;
    let max_guard = poly.len() * poly.len() + 8;
    while idx.len() > 3 && guard < max_guard {
        guard += 1;
        let m = idx.len();
        let mut clipped = false;
        for i in 0..m {
            let ip = idx[(i + m - 1) % m];
            let ic = idx[i];
            let inx = idx[(i + 1) % m];
            let a = poly[ip].0;
            let b = poly[ic].0;
            let c = poly[inx].0;
            let area2 = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            if area2 <= 1e-14 {
                continue;
            }
            let any_inside = idx.iter().any(|&k| {
                if k == ip || k == ic || k == inx {
                    return false;
                }
                let q = poly[k].0;
                if (q[0] - a[0]).hypot(q[1] - a[1]) <= 1e-10
                    || (q[0] - b[0]).hypot(q[1] - b[1]) <= 1e-10
                    || (q[0] - c[0]).hypot(q[1] - c[1]) <= 1e-10
                {
                    return false;
                }
                point_in_tri_2d(q, a, b, c)
            });
            if !any_inside {
                out.push([poly[ip].1, poly[ic].1, poly[inx].1]);
                idx.remove(i);
                clipped = true;
                break;
            }
        }
        if !clipped {
            // Degenerate/collinear vertex: remove smallest-angle corner to make progress.
            if let Some((best_i, _)) = (0..m)
                .map(|i| {
                    let a = poly[idx[(i + m - 1) % m]].0;
                    let b = poly[idx[i]].0;
                    let c = poly[idx[(i + 1) % m]].0;
                    let area2 =
                        ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs();
                    (i, area2)
                })
                .min_by(|x, y| x.1.total_cmp(&y.1))
            {
                let ip = idx[(best_i + m - 1) % m];
                let ic = idx[best_i];
                let inx = idx[(best_i + 1) % m];
                let a = poly[ip].0;
                let b = poly[ic].0;
                let c = poly[inx].0;
                if (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]) > 1e-14 {
                    out.push([poly[ip].1, poly[ic].1, poly[inx].1]);
                }
                idx.remove(best_i);
            } else {
                break;
            }
        }
    }
    if idx.len() == 3 {
        out.push([poly[idx[0]].1, poly[idx[1]].1, poly[idx[2]].1]);
    }
    out
}

/// Triangulate oriented planar cap segments lying on plane `dot(n, x) = d` (outward normal `+n`
/// for the negative/left half-space). Handles multiple disjoint outer loops and nested holes.
fn triangulate_planar_cap(
    segments: &[([f64; 3], [f64; 3])],
    normal: [f64; 3],
    scale: f64,
) -> Vec<[[f64; 3]; 3]> {
    if segments.len() < 3 {
        return Vec::new();
    }
    let (u_axis, v_axis) = orthonormal_basis_from_normal(normal);
    let snap = (scale * 1e-7).max(1e-9);
    let inv_snap = 1.0 / snap;
    let qkey = |p: [f64; 3]| -> [i64; 3] {
        [
            (p[0] * inv_snap).round() as i64,
            (p[1] * inv_snap).round() as i64,
            (p[2] * inv_snap).round() as i64,
        ]
    };

    let mut vert_map = BTreeMap::<[i64; 3], usize>::new();
    let mut verts_3d = Vec::<[f64; 3]>::new();
    let mut verts_2d = Vec::<[f64; 2]>::new();
    let mut next_map = BTreeMap::<usize, Vec<usize>>::new();

    let mut intern = |p: [f64; 3]| -> usize {
        let k = qkey(p);
        if let Some(&id) = vert_map.get(&k) {
            id
        } else {
            let id = verts_3d.len();
            vert_map.insert(k, id);
            verts_3d.push(p);
            verts_2d.push([dot(p, u_axis), dot(p, v_axis)]);
            id
        }
    };

    for &(a, b) in segments {
        let ia = intern(a);
        let ib = intern(b);
        if ia != ib {
            next_map.entry(ia).or_default().push(ib);
        }
    }

    // Chain directed segments into closed loops deterministically.
    let mut loops: Vec<Vec<usize>> = Vec::new();
    let start_keys: Vec<usize> = next_map.keys().copied().collect();
    for start in start_keys {
        loop {
            let next_opt = next_map.get_mut(&start).and_then(Vec::pop);
            let Some(mut cur) = next_opt else {
                break;
            };
            let mut ring = vec![start];
            let mut steps = 0usize;
            while cur != start && steps <= segments.len() + 2 {
                steps += 1;
                ring.push(cur);
                let Some(nxt) = next_map.get_mut(&cur).and_then(Vec::pop) else {
                    break;
                };
                cur = nxt;
            }
            if cur == start && ring.len() >= 3 {
                loops.push(ring);
            }
        }
    }

    let mut outers: Vec<Vec<([f64; 2], [f64; 3])>> = Vec::new();
    let mut holes: Vec<Vec<([f64; 2], [f64; 3])>> = Vec::new();
    for ring in loops {
        let pts2: Vec<[f64; 2]> = ring.iter().map(|&i| verts_2d[i]).collect();
        let area = polygon_2d_area(&pts2);
        let poly: Vec<([f64; 2], [f64; 3])> =
            ring.iter().map(|&i| (verts_2d[i], verts_3d[i])).collect();
        if area > 1e-12 {
            outers.push(poly);
        } else if area < -1e-12 {
            holes.push(poly);
        }
    }

    // Attach each hole to its smallest enclosing outer loop via closest-vertex bridge.
    for hole in holes {
        let probe = hole[0].0;
        let mut best_outer: Option<(usize, f64)> = None;
        for (oi, outer) in outers.iter().enumerate() {
            let pts2: Vec<[f64; 2]> = outer.iter().map(|x| x.0).collect();
            if point_in_poly_2d(probe, &pts2) {
                let area = polygon_2d_area(&pts2);
                if best_outer.is_none_or(|(_, ba)| area < ba) {
                    best_outer = Some((oi, area));
                }
            }
        }
        if let Some((oi, _)) = best_outer {
            let outer = &mut outers[oi];
            // Pick rightmost hole vertex and closest outer vertex for a clean bridge.
            let h_idx = (0..hole.len())
                .max_by(|&a, &b| hole[a].0[0].total_cmp(&hole[b].0[0]))
                .unwrap_or(0);
            let hp = hole[h_idx].0;
            let o_idx = (0..outer.len())
                .min_by(|&a, &b| {
                    let da = (outer[a].0[0] - hp[0]).hypot(outer[a].0[1] - hp[1]);
                    let db = (outer[b].0[0] - hp[0]).hypot(outer[b].0[1] - hp[1]);
                    da.total_cmp(&db)
                })
                .unwrap_or(0);
            let mut merged = Vec::with_capacity(outer.len() + hole.len() + 2);
            merged.extend_from_slice(&outer[..=o_idx]);
            for k in 0..=hole.len() {
                merged.push(hole[(h_idx + k) % hole.len()]);
            }
            merged.extend_from_slice(&outer[o_idx..]);
            *outer = merged;
        }
    }

    let mut cap_tris = Vec::new();
    for outer in outers {
        cap_tris.extend(ear_clip_2d(&outer));
    }
    cap_tris
}

type TriSoup = Vec<[[f64; 3]; 3]>;

/// Clip an oriented triangle soup against plane `dot(axis, p) = d`, emitting closed
/// left (`dot <= d`) and right (`dot >= d`) triangle submeshes with planar caps.
fn clip_tri_soup_by_plane(
    tris: &[[[f64; 3]; 3]],
    axis: [f64; 3],
    d: f64,
    scale: f64,
) -> (TriSoup, TriSoup) {
    let eps = (scale * 1e-8).max(1e-10);
    let mut left = Vec::with_capacity(tris.len());
    let mut right = Vec::with_capacity(tris.len());
    let mut cut_segments: Vec<([f64; 3], [f64; 3])> = Vec::new();

    for &tri in tris {
        let dist = [
            dot(tri[0], axis) - d,
            dot(tri[1], axis) - d,
            dot(tri[2], axis) - d,
        ];
        let side = [
            if dist[0] < -eps {
                -1i8
            } else if dist[0] > eps {
                1i8
            } else {
                0i8
            },
            if dist[1] < -eps {
                -1i8
            } else if dist[1] > eps {
                1i8
            } else {
                0i8
            },
            if dist[2] < -eps {
                -1i8
            } else if dist[2] > eps {
                1i8
            } else {
                0i8
            },
        ];

        let any_neg = side.contains(&-1);
        let any_pos = side.contains(&1);

        if !any_pos && !any_neg {
            // Coplanar triangle: assign by normal alignment with plane axis.
            let n = cross(vsub(tri[1], tri[0]), vsub(tri[2], tri[0]));
            if dot(n, axis) >= 0.0 {
                left.push(tri);
            } else {
                right.push(tri);
            }
            continue;
        }
        if !any_pos {
            left.push(tri);
            // If exactly two vertices lie on the plane, that edge borders the cap for left.
            for k in 0..3 {
                let k2 = (k + 1) % 3;
                if side[k] == 0 && side[k2] == 0 {
                    cut_segments.push((tri[k2], tri[k]));
                }
            }
            continue;
        }
        if !any_neg {
            right.push(tri);
            continue;
        }

        // Straddling triangle: Sutherland-Hodgman clip into left (<= 0) and right (>= 0).
        let mut l_poly = Vec::<[f64; 3]>::with_capacity(4);
        let mut r_poly = Vec::<[f64; 3]>::with_capacity(4);
        let mut enter_pt: Option<[f64; 3]> = None;
        let mut exit_pt: Option<[f64; 3]> = None;

        for k in 0..3 {
            let kn = (k + 1) % 3;
            let a = tri[k];
            let b = tri[kn];
            let da = dist[k];
            let db = dist[kn];
            let sa = side[k];
            let sb = side[kn];

            if sa <= 0 {
                l_poly.push(a);
            }
            if sa >= 0 {
                r_poly.push(a);
            }

            if (sa < 0 && sb > 0) || (sa > 0 && sb < 0) {
                let t = (da / (da - db)).clamp(0.0, 1.0);
                let p = [
                    a[0] + (b[0] - a[0]) * t,
                    a[1] + (b[1] - a[1]) * t,
                    a[2] + (b[2] - a[2]) * t,
                ];
                l_poly.push(p);
                r_poly.push(p);
                if sa < 0 {
                    // Leaving left into right.
                    exit_pt = Some(p);
                } else {
                    // Entering left from right.
                    enter_pt = Some(p);
                }
            } else if sa == 0 && sb > 0 {
                exit_pt = Some(a);
            } else if sa == 0 && sb < 0 {
                enter_pt = Some(a);
            }
        }

        if l_poly.len() >= 3 {
            for i in 1..(l_poly.len() - 1) {
                left.push([l_poly[0], l_poly[i], l_poly[i + 1]]);
            }
        }
        if r_poly.len() >= 3 {
            for i in 1..(r_poly.len() - 1) {
                right.push([r_poly[0], r_poly[i], r_poly[i + 1]]);
            }
        }
        // In left half-space, the clipped triangle runs enter_pt -> ... -> exit_pt along the
        // solid boundary, so the cap polygon closing left runs exit_pt -> enter_pt -> ...
        // wait: verify orientation! For a triangle on Z=0? Let tri be CCW in XZ plane with
        // outward normal -Y, clipped by X=0 (axis = +X): enter (+X -> -X) at (0,0,1), exit
        // (-X -> +X) at (0,0,0). Left half has edge (0,0,0) -> (0,0,1) on X=0?
        // In left_poly, the triangle traverses enter(0,0,1) -> neg_v -> exit(0,0,0), so the
        // closing edge of the left triangle is exit(0,0,0) -> enter(0,0,1). Its opposite edge
        // on the cap must run enter(0,0,1) -> exit(0,0,0). Wait: check normal of cap on X=0:
        // cap normal is +X. With right-hand rule around +X, from +Y to +Z is CCW; on -Y face
        // at Z in [0,1], moving (0,-1,1) -> (0,-1,0) goes -Z, which is CCW on X=0 viewed from +X!
        // YES! So cap boundary segment is (enter_pt -> exit_pt)!
        if let (Some(en), Some(ex)) = (enter_pt, exit_pt)
            && vnorm(vsub(ex, en)) > eps
        {
            cut_segments.push((en, ex));
        }
    }

    if !cut_segments.is_empty() {
        let cap_tris = triangulate_planar_cap(&cut_segments, axis, scale);
        for [a, b, c] in cap_tris {
            left.push([a, b, c]);
            right.push([a, c, b]);
        }
    }

    (left, right)
}

struct VhacdNode {
    tris: Vec<[[f64; 3]; 3]>,
    hull: PolyMesh,
    hull_volume: f64,
    part_volume: f64,
    concavity: f64,
}

impl VhacdNode {
    fn from_tris(
        tris: Vec<[[f64; 3]; 3]>,
        max_hull_vertices: usize,
        min_thickness: f32,
    ) -> Result<Self, ModelError> {
        let pts = tri_soup_points(&tris);
        if pts.len() < 4 {
            return Err(invalid("vhacd part has fewer than 4 points"));
        }
        let hull = fit_convex_hull_mesh(&pts, max_hull_vertices, min_thickness)?;
        let hull_volume = mesh_signed_volume(&hull)?.max(1e-12);
        let raw_part_vol = tri_soup_signed_volume(&tris);
        let part_volume = raw_part_vol.clamp(0.0, hull_volume);
        let concavity = ((hull_volume - part_volume) / hull_volume).clamp(0.0, 1.0);
        Ok(Self {
            tris,
            hull,
            hull_volume,
            part_volume,
            concavity,
        })
    }

    fn excess_volume(&self) -> f64 {
        (self.hull_volume - self.part_volume).max(0.0)
    }
}

fn build_vhacd_candidate_thresholds(
    tris: &[[[f64; 3]; 3]],
    axis: [f64; 3],
    resolution_splits: usize,
) -> Vec<f64> {
    let mut min_p = f64::INFINITY;
    let mut max_p = f64::NEG_INFINITY;
    let mut face_planes = Vec::<f64>::new();
    for tri in tris {
        for p in tri {
            let proj = dot(*p, axis);
            min_p = min_p.min(proj);
            max_p = max_p.max(proj);
        }
        // Record exact interior face-plane offsets for triangles perpendicular to `axis`
        // (e.g. doorway jambs, lintels, U-channel inner walls, L-bracket inner steps).
        let n = cross(vsub(tri[1], tri[0]), vsub(tri[2], tri[0]));
        if let Some(un) = vunit(n)
            && dot(un, axis).abs() > 0.98
        {
            let d = (dot(tri[0], axis) + dot(tri[1], axis) + dot(tri[2], axis)) / 3.0;
            face_planes.push(d);
        }
    }
    let span = max_p - min_p;
    if !span.is_finite() || span <= 1e-7 {
        return Vec::new();
    }
    let margin = span * 0.02;
    let dedup_tol = span * 1e-3;
    let mut candidates = Vec::<f64>::new();
    let mut push_unique = |val: f64| {
        if val > min_p + margin
            && val < max_p - margin
            && !candidates.iter().any(|&p| (p - val).abs() <= dedup_tol)
        {
            candidates.push(val);
        }
    };

    // Prioritize exact interior aligned face planes first (up to 12) so architectural/CAD openings
    // split cleanly along exact jamb/lintel/step planes.
    face_planes.sort_by(f64::total_cmp);
    let mut unique_faces = Vec::new();
    for d in face_planes {
        if d > min_p + margin
            && d < max_p - margin
            && unique_faces
                .last()
                .is_none_or(|&prev: &f64| (d - prev).abs() > dedup_tol)
        {
            unique_faces.push(d);
        }
    }
    if unique_faces.len() <= 12 {
        for d in unique_faces {
            push_unique(d);
        }
    } else {
        for i in 0..12 {
            let idx = i * (unique_faces.len() - 1) / 11;
            push_unique(unique_faces[idx]);
        }
    }

    let splits = resolution_splits.clamp(1, 32);
    for i in 1..=splits {
        let frac = i as f64 / (splits + 1) as f64;
        push_unique(min_p + span * frac);
    }
    candidates.sort_by(f64::total_cmp);
    candidates
}

fn fit_vhacd_hulls(
    mesh: &PolyMesh,
    opts: &VhacdOptions,
    min_thickness: f32,
) -> Result<Vec<PolyMesh>, ModelError> {
    let max_hulls = opts.max_hulls.clamp(1, 64);
    let max_concavity = opts.max_concavity.clamp(0.0, 1.0);
    let max_hull_vertices = opts.max_vertices_per_hull.clamp(4, 256);
    let resolution_splits = opts.resolution_splits.clamp(1, 32);

    // Extract triangulated soup in f64 grouped by connected component.
    let mut all_tris = Vec::<([VertexId; 3], [[f64; 3]; 3])>::new();
    for f in mesh.faces.values() {
        for t in face_triangles(mesh, f)? {
            let vids = t.map(|i| f.vertices[i]);
            let pts = vids.map(|v| mesh.vertices[&v].map(f64::from));
            all_tris.push((vids, pts));
        }
    }
    if all_tris.is_empty() {
        return Err(invalid("collision fitting requires nonempty triangles"));
    }

    // Separate disconnected components cleanly before plane-clipping.
    let mut vert_to_tris = BTreeMap::<VertexId, Vec<usize>>::new();
    for (ti, (vids, _)) in all_tris.iter().enumerate() {
        for &v in vids {
            vert_to_tris.entry(v).or_default().push(ti);
        }
    }
    let mut visited = vec![false; all_tris.len()];
    let mut comp_soups: Vec<Vec<[[f64; 3]; 3]>> = Vec::new();
    for start in 0..all_tris.len() {
        if visited[start] {
            continue;
        }
        visited[start] = true;
        let mut stack = vec![start];
        let mut soup = Vec::new();
        while let Some(cur) = stack.pop() {
            soup.push(all_tris[cur].1);
            for &v in &all_tris[cur].0 {
                if let Some(nbs) = vert_to_tris.get(&v) {
                    for &nb in nbs {
                        if !visited[nb] {
                            visited[nb] = true;
                            stack.push(nb);
                        }
                    }
                }
            }
        }
        comp_soups.push(soup);
    }

    // If more initial components than max_hulls, merge smallest into nearest by centroid.
    while comp_soups.len() > max_hulls {
        let centroid_of = |soup: &[[[f64; 3]; 3]]| -> [f64; 3] {
            let mut c = [0.0; 3];
            for tri in soup {
                for p in tri {
                    for k in 0..3 {
                        c[k] += p[k];
                    }
                }
            }
            let inv = 1.0 / (soup.len() * 3).max(1) as f64;
            [c[0] * inv, c[1] * inv, c[2] * inv]
        };
        let smallest = (0..comp_soups.len())
            .min_by_key(|&i| (comp_soups[i].len(), i))
            .unwrap();
        let sc = centroid_of(&comp_soups[smallest]);
        let nearest = (0..comp_soups.len())
            .filter(|&i| i != smallest)
            .min_by(|&a, &b| {
                let da = vsub(centroid_of(&comp_soups[a]), sc);
                let db = vsub(centroid_of(&comp_soups[b]), sc);
                dot(da, da).total_cmp(&dot(db, db)).then(a.cmp(&b))
            })
            .unwrap();
        let moved = comp_soups.remove(smallest);
        let dst = if nearest > smallest {
            nearest - 1
        } else {
            nearest
        };
        comp_soups[dst].extend(moved);
    }

    let mut nodes: Vec<VhacdNode> = Vec::with_capacity(comp_soups.len());
    for soup in comp_soups {
        nodes.push(VhacdNode::from_tris(
            soup,
            max_hull_vertices,
            min_thickness,
        )?);
    }

    // Recursively split the highest-concavity node using clipped-mesh plane cuts.
    let mut unsplit = vec![false; nodes.len()];
    while nodes.len() < max_hulls {
        let next_idx = (0..nodes.len())
            .filter(|&i| !unsplit[i] && nodes[i].concavity > max_concavity)
            .max_by(|&a, &b| {
                nodes[a]
                    .excess_volume()
                    .total_cmp(&nodes[b].excess_volume())
                    .then(a.cmp(&b))
            });
        let Some(ci) = next_idx else {
            break;
        };

        let node = &nodes[ci];
        let (lo, hi) = tri_soup_bounds(&node.tris);
        let scale = vnorm(vsub(hi, lo)).max(1e-4);
        let pts = tri_soup_points(&node.tris);
        let pca = jacobi_pca(&pts);
        let raw_axes = [
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            pca[0],
            pca[1],
            pca[2],
        ];
        let mut axes: Vec<[f64; 3]> = Vec::with_capacity(6);
        for ax in raw_axes {
            if let Some(u) = vunit(ax)
                && !axes.iter().any(|&prev| dot(prev, u).abs() > 0.995)
            {
                axes.push(u);
            }
        }

        let parent_excess = node.excess_volume();
        let parent_vol = node.part_volume.max(1e-12);
        let mut best: Option<(f64, VhacdNode, VhacdNode)> = None;

        for axis in axes {
            let thresholds = build_vhacd_candidate_thresholds(&node.tris, axis, resolution_splits);
            for d in thresholds {
                let (l_tris, r_tris) = clip_tri_soup_by_plane(&node.tris, axis, d, scale);
                if l_tris.len() < 4 || r_tris.len() < 4 {
                    continue;
                }
                let Ok(l_node) = VhacdNode::from_tris(l_tris, max_hull_vertices, min_thickness)
                else {
                    continue;
                };
                let Ok(r_node) = VhacdNode::from_tris(r_tris, max_hull_vertices, min_thickness)
                else {
                    continue;
                };
                let combined_excess = l_node.excess_volume() + r_node.excess_volume();
                // Require strict improvement in excess void volume (at least 1% of parent excess).
                if combined_excess >= parent_excess * 0.99 {
                    continue;
                }
                let balance_penalty =
                    0.01 * (l_node.part_volume - r_node.part_volume).abs() / parent_vol;
                let score = combined_excess + balance_penalty * parent_excess;
                if best.as_ref().is_none_or(|(bs, _, _)| score < *bs) {
                    best = Some((score, l_node, r_node));
                }
            }
        }

        if let Some((_, left_n, right_n)) = best {
            nodes.swap_remove(ci);
            unsplit.swap_remove(ci);
            nodes.push(left_n);
            unsplit.push(false);
            nodes.push(right_n);
            unsplit.push(false);
        } else {
            unsplit[ci] = true;
        }
    }

    // Post-split merge pass: merge pairs whose combined convex hull stays within max_concavity.
    loop {
        let mut best_merge: Option<(f64, usize, usize, VhacdNode)> = None;
        for i in 0..nodes.len() {
            let bi = bounds(&nodes[i].hull);
            for j in (i + 1)..nodes.len() {
                let bj = bounds(&nodes[j].hull);
                let tol = min_thickness.max(1e-3);
                let touching =
                    (0..3).all(|k| bi.min[k] <= bj.max[k] + tol && bj.min[k] <= bi.max[k] + tol);
                if !touching {
                    continue;
                }
                let mut combined_tris =
                    Vec::with_capacity(nodes[i].tris.len() + nodes[j].tris.len());
                combined_tris.extend_from_slice(&nodes[i].tris);
                combined_tris.extend_from_slice(&nodes[j].tris);
                let pts = tri_soup_points(&combined_tris);
                let Ok(merged_hull) = fit_convex_hull_mesh(&pts, max_hull_vertices, min_thickness)
                else {
                    continue;
                };
                let Ok(merged_hull_vol) = mesh_signed_volume(&merged_hull) else {
                    continue;
                };
                let merged_part_vol =
                    (nodes[i].part_volume + nodes[j].part_volume).min(merged_hull_vol);
                let merged_concavity = ((merged_hull_vol - merged_part_vol)
                    / merged_hull_vol.max(1e-12))
                .clamp(0.0, 1.0);
                if merged_concavity <= max_concavity
                    && best_merge
                        .as_ref()
                        .is_none_or(|(bc, _, _, _)| merged_concavity < *bc)
                {
                    best_merge = Some((
                        merged_concavity,
                        i,
                        j,
                        VhacdNode {
                            tris: combined_tris,
                            hull: merged_hull,
                            hull_volume: merged_hull_vol,
                            part_volume: merged_part_vol,
                            concavity: merged_concavity,
                        },
                    ));
                }
            }
        }
        if let Some((_, i, j, merged)) = best_merge {
            nodes.remove(j);
            nodes.remove(i);
            nodes.push(merged);
        } else {
            break;
        }
    }

    nodes.sort_by(|a, b| {
        let ba = bounds(&a.hull);
        let bb = bounds(&b.hull);
        ba.min[0]
            .total_cmp(&bb.min[0])
            .then(ba.min[1].total_cmp(&bb.min[1]))
            .then(ba.min[2].total_cmp(&bb.min[2]))
    });
    Ok(nodes.into_iter().map(|n| n.hull).collect())
}

/// Convert [`FittedCollisionPart`]s into a collision [`Output`] suitable for [`contains`]
/// and [`ray_cast`] queries.
pub fn fitted_parts_to_output(parts: &[FittedCollisionPart]) -> Output {
    let built: Vec<BuiltPart> = parts
        .iter()
        .map(|p| BuiltPart {
            name: p.name.clone(),
            mesh: p.mesh.clone(),
            bounds: p.bounds.clone(),
        })
        .collect();
    let aggregate = if built.is_empty() {
        Bounds {
            min: [0.0; 3],
            max: [0.0; 3],
        }
    } else {
        Bounds {
            min: std::array::from_fn(|k| {
                built
                    .iter()
                    .map(|p| p.bounds.min[k])
                    .fold(f32::INFINITY, f32::min)
            }),
            max: std::array::from_fn(|k| {
                built
                    .iter()
                    .map(|p| p.bounds.max[k])
                    .fold(f32::NEG_INFINITY, f32::max)
            }),
        }
    };
    Output {
        parts: built,
        bounds: aggregate,
    }
}

/// True clipped-mesh volumetric VHACD convex decomposition.
///
/// Splits straddling triangles against candidate axis-aligned, PCA, and aligned interior face
/// planes with planar caps to evaluate exact volumetric concavity `(hull_vol - part_vol) / hull_vol`,
/// preserving concave openings such as doorways, archways, U-channels, and hollow interiors.
pub fn decompose_convex_vhacd(
    mesh: &PolyMesh,
    opts: &VhacdOptions,
) -> Result<Vec<FittedCollisionPart>, ModelError> {
    validate(mesh)?;
    if mesh.vertices.is_empty() || mesh.vertices.len() > 32768 || mesh.faces.is_empty() {
        return Err(invalid(
            "VHACD decomposition requires nonempty mesh with <=32768 vertices",
        ));
    }
    if !opts.max_concavity.is_finite() || !(0.0..=1.0).contains(&opts.max_concavity) {
        return Err(invalid("VHACD max_concavity must be finite in 0.0..=1.0"));
    }
    let b = bounds(mesh);
    let diag = vnorm(vsub(b.max.map(f64::from), b.min.map(f64::from)));
    let min_thickness = ((diag * 1e-4) as f32).clamp(1e-5, 0.02);
    let meshes = fit_vhacd_hulls(mesh, opts, min_thickness)?;

    let mut parts = Vec::with_capacity(meshes.len());
    for (idx, part_mesh) in meshes.into_iter().enumerate() {
        let part_bounds = bounds(&part_mesh);
        parts.push(FittedCollisionPart {
            name: format!("UCX_vhacd_{idx}"),
            kind: "convex_hull".into(),
            mesh: part_mesh,
            bounds: part_bounds,
        });
    }
    let output = fitted_parts_to_output(&parts);
    validate_output(&output)?;
    Ok(parts)
}

fn fit_compound_convex(
    mesh: &PolyMesh,
    max_parts: usize,
    max_hull_vertices: usize,
    min_thickness: f32,
) -> Result<Vec<PolyMesh>, ModelError> {
    let opts = VhacdOptions {
        max_hulls: max_parts.clamp(1, 32),
        max_concavity: 0.02,
        max_vertices_per_hull: max_hull_vertices,
        resolution_splits: 6,
    };
    fit_vhacd_hulls(mesh, &opts, min_thickness)
}

/// Automatically fit engine-ready watertight convex collision proxy parts to an
/// arbitrary validated `PolyMesh` (up to 32,768 vertices).
pub fn fit_collision(
    mesh: &PolyMesh,
    mode: AutoCollisionMode,
    max_parts: usize,
    max_hull_vertices: usize,
    min_thickness: f32,
    name_prefix: &str,
) -> Result<FittedCollision, ModelError> {
    validate(mesh)?;
    if mesh.vertices.is_empty() || mesh.vertices.len() > 32768 || mesh.faces.is_empty() {
        return Err(invalid(
            "collision fitting requires nonempty mesh with <=32768 vertices",
        ));
    }
    if !min_thickness.is_finite() || min_thickness <= 0.0 {
        return Err(invalid("positive finite min_thickness required"));
    }
    if name_prefix.is_empty()
        || name_prefix.chars().count() > 96
        || name_prefix.chars().any(char::is_control)
    {
        return Err(invalid("nonempty bounded name_prefix required"));
    }

    let all_points: Vec<[f64; 3]> = mesh.vertices.values().map(|p| p.map(f64::from)).collect();
    let max_parts = max_parts.clamp(1, 32);

    let (prefix_tag, kind_label, meshes): (&str, &str, Vec<PolyMesh>) = match mode {
        AutoCollisionMode::ConvexHull => (
            "UCX",
            "convex_hull",
            vec![fit_convex_hull_mesh(
                &all_points,
                max_hull_vertices,
                min_thickness,
            )?],
        ),
        AutoCollisionMode::Box => {
            let boxes = game::derived::collision_boxes(mesh, min_thickness)?;
            let selected = if boxes.len() <= max_parts {
                boxes
            } else {
                let b = bounds(mesh);
                let size = std::array::from_fn(|k| (b.max[k] - b.min[k]).max(min_thickness));
                let origin = std::array::from_fn(|k| 0.5 * (b.min[k] + b.max[k]));
                let op = game::GameOperation::Create {
                    surface: game::Surface::SegmentedBox {
                        size,
                        divisions: [1; 3],
                    },
                    origin,
                    material: 0,
                };
                vec![evaluate_reference(&game::plan(&PolyMesh::default(), &op)?)?]
            };
            ("UBX", "box", selected)
        }
        AutoCollisionMode::Obb => (
            "UBX",
            "obb",
            vec![fit_obb_mesh(&all_points, min_thickness)?],
        ),
        AutoCollisionMode::Capsule => (
            "UCP",
            "capsule",
            vec![fit_capsule_mesh(&all_points, min_thickness)?],
        ),
        AutoCollisionMode::CompoundConvex => (
            "UCX",
            "convex_hull",
            fit_compound_convex(mesh, max_parts, max_hull_vertices, min_thickness)?,
        ),
        AutoCollisionMode::Vhacd => (
            "UCX",
            "convex_hull",
            fit_vhacd_hulls(
                mesh,
                &VhacdOptions {
                    max_hulls: max_parts,
                    max_concavity: 0.03,
                    max_vertices_per_hull: max_hull_vertices,
                    resolution_splits: 8,
                },
                min_thickness,
            )?,
        ),
    };

    let mut parts = Vec::with_capacity(meshes.len());
    let mut built_parts = Vec::with_capacity(meshes.len());
    let mut part_plane_sets = Vec::with_capacity(meshes.len());
    let mut total_volume = 0.0_f64;

    for (idx, part_mesh) in meshes.into_iter().enumerate() {
        let name = format!("{prefix_tag}_{name_prefix}_{idx}");
        let b = bounds(&part_mesh);
        total_volume += mesh_signed_volume(&part_mesh)?;
        part_plane_sets.push(part_planes(&part_mesh)?);
        built_parts.push(BuiltPart {
            name: name.clone(),
            mesh: part_mesh.clone(),
            bounds: b.clone(),
        });
        parts.push(FittedCollisionPart {
            name,
            kind: kind_label.into(),
            mesh: part_mesh,
            bounds: b,
        });
    }

    let aggregate = Bounds {
        min: std::array::from_fn(|k| {
            parts
                .iter()
                .map(|p| p.bounds.min[k])
                .fold(f32::INFINITY, f32::min)
        }),
        max: std::array::from_fn(|k| {
            parts
                .iter()
                .map(|p| p.bounds.max[k])
                .fold(f32::NEG_INFINITY, f32::max)
        }),
    };

    // Certify every fitted part passes the crate's strict convex outward manifold output validator.
    validate_output(&Output {
        parts: built_parts,
        bounds: aggregate.clone(),
    })?;

    let contained = all_points
        .iter()
        .filter(|&&p| {
            part_plane_sets
                .iter()
                .any(|(planes, scale)| point_in_planes(p, planes, scale * 1e-4))
        })
        .count();
    let containment_ratio = contained as f32 / all_points.len() as f32;

    Ok(FittedCollision {
        parts,
        bounds: aggregate,
        containment_ratio,
        total_volume,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn concave_l_bracket_over_100_verts() -> PolyMesh {
        let base = evaluate_reference(
            &game::plan(
                &PolyMesh::default(),
                &game::GameOperation::Create {
                    surface: game::Surface::SegmentedBox {
                        size: [4.0, 2.0, 1.0],
                        divisions: [6, 4, 2],
                    },
                    origin: [0.0, 0.0, 0.0],
                    material: 0,
                },
            )
            .unwrap(),
        )
        .unwrap();

        let top_left: Vec<FaceId> = select_normal(&base, [0.0, 0.0, 1.0], 0.999)
            .unwrap()
            .into_iter()
            .filter(|fid| {
                let f = &base.faces[fid];
                let cx: f32 = f.vertices.iter().map(|v| base.vertices[v][0]).sum::<f32>()
                    / f.vertices.len() as f32;
                cx < -0.6
            })
            .collect();
        assert!(!top_left.is_empty());

        let step1 = evaluate_reference(
            &plan(
                &base,
                &Operation::Extrude {
                    faces: top_left,
                    offset: [0.0, 0.0, 1.5],
                },
            )
            .unwrap(),
        )
        .unwrap();

        let top_upper: Vec<FaceId> = select_normal(&step1, [0.0, 0.0, 1.0], 0.999)
            .unwrap()
            .into_iter()
            .filter(|fid| {
                let f = &step1.faces[fid];
                let cz: f32 = f.vertices.iter().map(|v| step1.vertices[v][2]).sum::<f32>()
                    / f.vertices.len() as f32;
                cz > 1.5
            })
            .collect();
        let l_mesh = evaluate_reference(
            &plan(
                &step1,
                &Operation::Extrude {
                    faces: top_upper,
                    offset: [0.0, 0.0, 1.5],
                },
            )
            .unwrap(),
        )
        .unwrap();
        assert!(
            l_mesh.vertices.len() > 100,
            "expected >100 verts, got {}",
            l_mesh.vertices.len()
        );
        l_mesh
    }

    #[test]
    fn fit_collision_modes_contain_all_vertices_and_compound_tightens_concave_l_bracket() {
        let l_mesh = concave_l_bracket_over_100_verts();

        let single_hull = fit_collision(
            &l_mesh,
            AutoCollisionMode::ConvexHull,
            8,
            32,
            0.05,
            "bracket",
        )
        .unwrap();
        assert_eq!(single_hull.parts.len(), 1);
        assert_eq!(single_hull.parts[0].name, "UCX_bracket_0");
        assert_eq!(single_hull.containment_ratio, 1.0);
        assert!(single_hull.total_volume > 0.0);

        let aabb = fit_collision(&l_mesh, AutoCollisionMode::Box, 8, 32, 0.05, "bracket").unwrap();
        assert_eq!(aabb.parts[0].name, "UBX_bracket_0");
        assert_eq!(aabb.containment_ratio, 1.0);

        let obb = fit_collision(&l_mesh, AutoCollisionMode::Obb, 8, 32, 0.05, "bracket").unwrap();
        assert_eq!(obb.parts[0].name, "UBX_bracket_0");
        assert_eq!(obb.containment_ratio, 1.0);

        let cap =
            fit_collision(&l_mesh, AutoCollisionMode::Capsule, 8, 32, 0.05, "bracket").unwrap();
        assert_eq!(cap.parts[0].name, "UCP_bracket_0");
        assert_eq!(cap.containment_ratio, 1.0);

        let compound = fit_collision(
            &l_mesh,
            AutoCollisionMode::CompoundConvex,
            8,
            32,
            0.05,
            "bracket",
        )
        .unwrap();
        assert!(compound.parts.len() >= 2, "expected >= 2 compound parts");
        assert_eq!(compound.parts[0].name, "UCX_bracket_0");
        assert_eq!(compound.containment_ratio, 1.0);
        assert!(
            compound.total_volume < single_hull.total_volume * 0.9,
            "compound volume {} should be strictly tighter than single hull volume {}",
            compound.total_volume,
            single_hull.total_volume
        );
    }
}
