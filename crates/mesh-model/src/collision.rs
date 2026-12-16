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

fn mesh_is_closed_manifold(m: &PolyMesh) -> Result<bool, ModelError> {
    let mut edges = BTreeMap::<[VertexId; 2], usize>::new();
    for f in m.faces.values() {
        for (i, j) in f.boundary_corner_pairs()? {
            *edges
                .entry(key([f.vertices[i], f.vertices[j]]))
                .or_insert(0) += 1;
        }
    }
    Ok(!edges.is_empty() && edges.values().all(|&c| c == 2))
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

struct TriCluster {
    tris: Vec<usize>,
    hull: PolyMesh,
    volume: f64,
}

fn fit_compound_convex(
    mesh: &PolyMesh,
    max_parts: usize,
    max_hull_vertices: usize,
    min_thickness: f32,
) -> Result<Vec<PolyMesh>, ModelError> {
    let limit_parts = max_parts.clamp(1, 32);

    struct MeshTri {
        vids: [VertexId; 3],
        pts: [[f64; 3]; 3],
        centroid: [f64; 3],
    }

    let mut tris = Vec::<MeshTri>::new();
    for f in mesh.faces.values() {
        for t in face_triangles(mesh, f)? {
            let vids = t.map(|i| f.vertices[i]);
            let pts = vids.map(|v| mesh.vertices[&v].map(f64::from));
            let centroid = std::array::from_fn(|k| (pts[0][k] + pts[1][k] + pts[2][k]) / 3.0);
            tris.push(MeshTri {
                vids,
                pts,
                centroid,
            });
        }
    }
    if tris.is_empty() {
        return Err(invalid("collision fitting requires nonempty triangles"));
    }

    let mesh_vol = if mesh_is_closed_manifold(mesh)? {
        mesh_signed_volume(mesh)?.max(0.0)
    } else {
        0.0
    };

    // Connected components by shared vertices.
    let mut vert_to_tris = BTreeMap::<VertexId, Vec<usize>>::new();
    for (ti, t) in tris.iter().enumerate() {
        for &v in &t.vids {
            vert_to_tris.entry(v).or_default().push(ti);
        }
    }
    let mut visited = vec![false; tris.len()];
    let mut comp_tris: Vec<Vec<usize>> = Vec::new();
    for start in 0..tris.len() {
        if visited[start] {
            continue;
        }
        visited[start] = true;
        let mut stack = vec![start];
        let mut comp = Vec::new();
        while let Some(cur) = stack.pop() {
            comp.push(cur);
            for &v in &tris[cur].vids {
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
        comp_tris.push(comp);
    }

    // If there are more connected components than max_parts, merge smallest into nearest.
    while comp_tris.len() > limit_parts {
        let centroid_of = |indices: &[usize]| -> [f64; 3] {
            let mut c = [0.0; 3];
            for &i in indices {
                for (ck, &tk) in c.iter_mut().zip(tris[i].centroid.iter()) {
                    *ck += tk;
                }
            }
            let inv = 1.0 / indices.len() as f64;
            [c[0] * inv, c[1] * inv, c[2] * inv]
        };
        let smallest_idx = (0..comp_tris.len())
            .min_by_key(|&i| (comp_tris[i].len(), i))
            .unwrap();
        let sc = centroid_of(&comp_tris[smallest_idx]);
        let nearest_idx = (0..comp_tris.len())
            .filter(|&i| i != smallest_idx)
            .min_by(|&a, &b| {
                let da = vsub(centroid_of(&comp_tris[a]), sc);
                let db = vsub(centroid_of(&comp_tris[b]), sc);
                dot(da, da).total_cmp(&dot(db, db)).then(a.cmp(&b))
            })
            .unwrap();
        let moved = comp_tris.remove(smallest_idx);
        let dst = if nearest_idx > smallest_idx {
            nearest_idx - 1
        } else {
            nearest_idx
        };
        comp_tris[dst].extend(moved);
    }

    let collect_pts = |tri_indices: &[usize]| -> Vec<[f64; 3]> {
        let mut uniq = BTreeMap::<VertexId, [f64; 3]>::new();
        for &ti in tri_indices {
            for k in 0..3 {
                uniq.entry(tris[ti].vids[k]).or_insert(tris[ti].pts[k]);
            }
        }
        uniq.into_values().collect()
    };

    let mut clusters: Vec<TriCluster> = Vec::with_capacity(comp_tris.len());
    for c_tris in comp_tris {
        let pts = collect_pts(&c_tris);
        let hull = fit_convex_hull_mesh(&pts, max_hull_vertices, min_thickness)?;
        let volume = mesh_signed_volume(&hull)?;
        clusters.push(TriCluster {
            tris: c_tris,
            hull,
            volume,
        });
    }

    while clusters.len() < limit_parts {
        let total_hull_vol: f64 = clusters.iter().map(|c| c.volume).sum();
        if mesh_vol > 0.0 {
            let threshold = if clusters.len() == 1 { 1.15 } else { 1.10 };
            if total_hull_vol <= mesh_vol * threshold {
                break;
            }
        }

        // Order candidate clusters by descending hull volume.
        let mut order: Vec<usize> = (0..clusters.len()).collect();
        order.sort_by(|&a, &b| {
            clusters[b]
                .volume
                .total_cmp(&clusters[a].volume)
                .then(a.cmp(&b))
        });

        let mut best_split: Option<(f64, usize, TriCluster, TriCluster)> = None;
        for &ci in &order {
            let cluster = &clusters[ci];
            if cluster.tris.len() < 4 {
                continue;
            }
            let c_pts = collect_pts(&cluster.tris);
            let pca = jacobi_pca(&c_pts);
            let candidate_axes = [
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 1.0],
                pca[0],
                pca[1],
                pca[2],
            ];
            for axis in candidate_axes {
                let mut projs: Vec<f64> = cluster
                    .tris
                    .iter()
                    .map(|&ti| dot(tris[ti].centroid, axis))
                    .collect();
                projs.sort_by(f64::total_cmp);
                let span = projs.last().copied().unwrap_or(0.0) - projs[0];
                if span <= 1e-9 {
                    continue;
                }
                let mut thresholds = Vec::new();
                for frac in [0.25_f64, 0.50, 0.75] {
                    let idx = ((projs.len() as f64 - 1.0) * frac).round() as usize;
                    let t = projs[idx.min(projs.len() - 1)];
                    if !thresholds
                        .iter()
                        .any(|&prev: &f64| (prev - t).abs() <= span * 1e-4)
                    {
                        thresholds.push(t);
                    }
                }
                // Also test midpoint of bounding projection along axis.
                let mid_val = 0.5 * (projs[0] + projs[projs.len() - 1]);
                if !thresholds
                    .iter()
                    .any(|&prev: &f64| (prev - mid_val).abs() <= span * 1e-4)
                {
                    thresholds.push(mid_val);
                }

                for thresh in thresholds {
                    let mut left = Vec::new();
                    let mut right = Vec::new();
                    for &ti in &cluster.tris {
                        if dot(tris[ti].centroid, axis) <= thresh {
                            left.push(ti);
                        } else {
                            right.push(ti);
                        }
                    }
                    if left.is_empty() || right.is_empty() {
                        continue;
                    }
                    let l_pts = collect_pts(&left);
                    let r_pts = collect_pts(&right);
                    let Ok(l_hull) = fit_convex_hull_mesh(&l_pts, max_hull_vertices, min_thickness)
                    else {
                        continue;
                    };
                    let Ok(r_hull) = fit_convex_hull_mesh(&r_pts, max_hull_vertices, min_thickness)
                    else {
                        continue;
                    };
                    let Ok(l_vol) = mesh_signed_volume(&l_hull) else {
                        continue;
                    };
                    let Ok(r_vol) = mesh_signed_volume(&r_hull) else {
                        continue;
                    };
                    let combined = l_vol + r_vol;
                    if combined < cluster.volume * 0.98 {
                        let gain = cluster.volume - combined;
                        let better = match &best_split {
                            None => true,
                            Some((bg, _, _, _)) => gain > *bg,
                        };
                        if better {
                            best_split = Some((
                                gain,
                                ci,
                                TriCluster {
                                    tris: left,
                                    hull: l_hull,
                                    volume: l_vol,
                                },
                                TriCluster {
                                    tris: right,
                                    hull: r_hull,
                                    volume: r_vol,
                                },
                            ));
                        }
                    }
                }
            }
            if best_split.is_some() {
                break;
            }
        }

        if let Some((_, ci, left_c, right_c)) = best_split {
            clusters.swap_remove(ci);
            clusters.push(left_c);
            clusters.push(right_c);
        } else {
            break;
        }
    }

    clusters.sort_by(|a, b| {
        let ba = bounds(&a.hull);
        let bb = bounds(&b.hull);
        ba.min[0]
            .total_cmp(&bb.min[0])
            .then(ba.min[1].total_cmp(&bb.min[1]))
            .then(ba.min[2].total_cmp(&bb.min[2]))
    });
    Ok(clusters.into_iter().map(|c| c.hull).collect())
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
