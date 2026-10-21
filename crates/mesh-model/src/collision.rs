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
