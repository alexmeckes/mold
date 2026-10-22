//! Extend one existing planar boundary along an explicitly sampled cubic path.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub spans: Vec<multi_sweep::Span>,
    /// Its projection into the initial section plane defines the scale/twist X axis.
    pub up: [f32; 3],
}

fn unit(v: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let length = v[0].hypot(v[1]).hypot(v[2]);
    if !length.is_finite() || length == 0. {
        return Err(invalid(
            "attached curve extrusion has a zero/nonfinite direction",
        ));
    }
    Ok(v.map(|x| x / length))
}
fn cubic<const N: usize>(p: [[f64; N]; 4], t: f64) -> [f64; N] {
    let u = 1. - t;
    std::array::from_fn(|k| {
        u.powi(3) * p[0][k]
            + 3. * u * u * t * p[1][k]
            + 3. * u * t * t * p[2][k]
            + t.powi(3) * p[3][k]
    })
}
fn derivative(s: &multi_sweep::Span, t: f64) -> [f64; 3] {
    let u = 1. - t;
    std::array::from_fn(|k| {
        let p = s.control_points.map(|p| f64::from(p[k]));
        3. * (u * u * (p[1] - p[0]) + 2. * u * t * (p[2] - p[1]) + t * t * (p[3] - p[2]))
    })
}
fn tangent(s: &multi_sweep::Span, t: f64) -> Result<[f64; 3], ModelError> {
    let d = derivative(s, t);
    let control_scale = s
        .control_points
        .windows(2)
        .map(|p| length(delta(p[1].map(f64::from), p[0].map(f64::from))))
        .fold(0., f64::max);
    if length(d) <= control_scale * 1e-8 {
        return Err(unsupported(
            "attached curve extrusion sampled tangent is ill-conditioned relative to its control polygon",
        ));
    }
    unit(d)
}
fn delta(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}
fn length(a: [f64; 3]) -> f64 {
    a[0].hypot(a[1]).hypot(a[2])
}
fn triangle_feature(a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> f64 {
    let ab = delta(b, a);
    let ac = delta(c, a);
    let longest = length(ab).max(length(ac)).max(length(delta(c, b)));
    if longest == 0. {
        0.
    } else {
        length(cross(ab, ac)) / longest
    }
}
struct Station {
    point: [f64; 3],
    tangent: [f64; 3],
    scale: [f64; 2],
    twist: f64,
    span: usize,
}

pub(crate) fn build(
    source: &PolyMesh,
    edges: &[EdgeId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    let Params { spans, up } = params;
    // Check every public work bound before validating or cloning the source.
    if !(1..=16).contains(&spans.len())
        || !(3..=64).contains(&edges.len())
        || edges.iter().collect::<BTreeSet<_>>().len() != edges.len()
    {
        return Err(unsupported(
            "attached curve extrusion requires 1..16 spans and 3..64 distinct boundary edges",
        ));
    }
    let intervals: usize = spans.iter().map(|s| s.segments.min(257) as usize).sum();
    if spans.iter().any(|s| !(2..=128).contains(&s.segments))
        || intervals > 256
        || intervals * edges.len() > 8192
        || source.edges.len() > 32768
    {
        return Err(unsupported(
            "attached curve extrusion sampling/source edge budget exceeded",
        ));
    }
    if up.iter().any(|v| !v.is_finite())
        || spans.iter().any(|s| {
            s.control_points
                .iter()
                .flatten()
                .chain(s.scale.iter().flatten())
                .chain(s.twist.iter())
                .any(|v| !v.is_finite())
                || s.scale.iter().flatten().any(|v| *v <= 0.)
                || s.twist
                    .iter()
                    .any(|v| f64::from(*v).abs() > 32. * std::f64::consts::PI)
        })
    {
        return Err(invalid(
            "attached curve extrusion requires finite controls, positive scales and twist within +/-32*pi",
        ));
    }
    if spans[0].scale[0] != [1.; 2] || spans[0].twist[0] != 0. {
        return Err(invalid(
            "attached curve extrusion initial scale must be [1,1] and twist zero",
        ));
    }
    boundary_extrude::source_budget(source)?;
    let selected = edges
        .iter()
        .map(|id| {
            source
                .edges
                .get(id)
                .map(|e| key(e.vertices))
                .ok_or_else(|| invalid("missing attached curve extrusion edge"))
        })
        .collect::<Result<BTreeSet<_>, _>>()?;
    let creases = edges
        .iter()
        .map(|id| {
            let edge = &source.edges[id];
            (key(edge.vertices), edge.crease)
        })
        .collect::<BTreeMap<_, _>>();
    let mut incidence = BTreeMap::<[VertexId; 2], Vec<(FaceId, VertexId, VertexId)>>::new();
    for (&id, face) in &source.faces {
        for (i, j) in face.boundary_corner_pairs()? {
            let [a, b] = [face.vertices[i], face.vertices[j]];
            if selected.contains(&key([a, b])) {
                incidence.entry(key([a, b])).or_default().push((id, a, b));
            }
        }
    }
    let mut next = BTreeMap::new();
    let mut previous = BTreeMap::new();
    let mut owners = BTreeMap::new();
    for pair in &selected {
        let incident = incidence
            .get(pair)
            .ok_or_else(|| invalid("attached curve extrusion edge has no owner"))?;
        if incident.len() != 1 {
            return Err(unsupported(
                "attached curve extrusion requires boundary edges with one incident face",
            ));
        }
        let (owner, a, b) = incident[0];
        if next.insert(a, b).is_some() || previous.insert(b, a).is_some() {
            return Err(unsupported(
                "attached curve extrusion boundary branches or has mixed winding",
            ));
        }
        owners.insert(key([a, b]), owner);
    }
    if next.keys().any(|v| !previous.contains_key(v)) {
        return Err(unsupported(
            "attached curve extrusion requires a closed boundary",
        ));
    }
    let start = *next.first_key_value().unwrap().0;
    let mut cursor = start;
    let mut ordered = vec![];
    while let Some(b) = next.remove(&cursor) {
        ordered.push((cursor, b, owners[&key([cursor, b])]));
        cursor = b;
    }
    if !next.is_empty() || cursor != start {
        return Err(unsupported(
            "attached curve extrusion requires one connected simple loop",
        ));
    }
    let vertices = ordered.iter().map(|&(a, _, _)| a).collect::<Vec<_>>();
    let root = vertices
        .iter()
        .map(|v| source.vertices[v].map(f64::from))
        .collect::<Vec<_>>();
    // Sum local offsets, rather than repeatedly adding a remote world origin.
    let centroid_origin = root[0];
    let center: [f64; 3] = std::array::from_fn(|k| {
        centroid_origin[k]
            + root.iter().map(|p| p[k] - centroid_origin[k]).sum::<f64>() / root.len() as f64
    });
    let min_edge = root
        .iter()
        .zip(root.iter().cycle().skip(1))
        .map(|(&a, &b)| length(delta(b, a)))
        .fold(f64::INFINITY, f64::min);
    let mut area = [0.; 3];
    for (&a, &b) in root.iter().zip(root.iter().cycle().skip(1)) {
        let c = cross(delta(a, center), delta(b, center));
        for k in 0..3 {
            area[k] += c[k];
        }
    }
    let plane_normal = unit(area)?;
    if root
        .iter()
        .any(|&p| dot(delta(p, center), plane_normal).abs() > min_edge * 1e-6)
    {
        return Err(unsupported(
            "attached curve extrusion requires a planar boundary",
        ));
    }
    for pair in spans.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        if a.control_points[3] != b.control_points[0]
            || a.scale[3] != b.scale[0]
            || a.twist[3] != b.twist[0]
            || dot(tangent(a, 1.)?, tangent(b, 0.)?) < 1. - 1e-6
        {
            return Err(invalid(
                "attached curve extrusion spans require shared position/scale/twist and aligned endpoint tangents",
            ));
        }
    }
    let initial = tangent(&spans[0], 0.)?;
    let origin = spans[0].control_points[0].map(f64::from);
    if length(delta(origin, center)) > min_edge * 1e-6
        || dot(initial, plane_normal).abs() < 1. - 1e-6
    {
        return Err(invalid(
            "attached curve extrusion must start at the boundary vertex mean, normal to its plane",
        ));
    }
    let up = unit(up.map(f64::from))?;
    let projection = std::array::from_fn(|k| up[k] - dot(up, initial) * initial[k]);
    if length(projection) <= 1e-8 {
        return Err(invalid(
            "attached curve extrusion up is parallel to initial tangent",
        ));
    }
    let initial_normal = unit(projection)?;
    let initial_binormal = cross(initial, initial_normal);
    let coordinates = root
        .iter()
        .map(|&p| {
            let d = delta(p, center);
            [
                dot(d, initial_normal),
                dot(d, initial_binormal),
                dot(d, initial),
            ]
        })
        .collect::<Vec<_>>();
    let mut stations: Vec<Station> = vec![];
    for (span, s) in spans.iter().enumerate() {
        for i in 0..=s.segments {
            if span > 0 && i == 0 {
                continue;
            }
            let t = f64::from(i) / f64::from(s.segments);
            let station = Station {
                point: cubic(s.control_points.map(|p| p.map(f64::from)), t),
                tangent: tangent(s, t)?,
                scale: cubic(s.scale.map(|p| p.map(f64::from)), t),
                twist: cubic(s.twist.map(|v| [f64::from(v)]), t)[0],
                span,
            };
            if let Some(prev) = stations.last()
                && (length(delta(station.point, prev.point)) == 0.
                    || dot(prev.tangent, station.tangent) <= 0.
                    || (station.twist - prev.twist).abs() > std::f64::consts::FRAC_PI_2)
            {
                return Err(unsupported(
                    "attached curve extrusion repeated center, turn >=90 degrees or twist step >pi/2",
                ));
            }
            stations.push(station);
        }
    }
    let mut normal = initial_normal;
    let mut old_tangent = initial;
    let mut positions = vec![root.clone()];
    for s in stations.iter().skip(1) {
        let axis = cross(old_tangent, s.tangent);
        let c = dot(old_tangent, s.tangent);
        let ax = cross(axis, normal);
        let axax = cross(axis, ax);
        normal = std::array::from_fn(|k| normal[k] + ax[k] + axax[k] / (1. + c));
        normal = unit(std::array::from_fn(|k| {
            normal[k] - dot(normal, s.tangent) * s.tangent[k]
        }))?;
        let binormal = cross(s.tangent, normal);
        let (sin, cos) = s.twist.sin_cos();
        let ring = coordinates
            .iter()
            .enumerate()
            .map(|(i, &[x, y, z])| {
                let xx = x * s.scale[0] * cos - y * s.scale[1] * sin;
                let yy = x * s.scale[0] * sin + y * s.scale[1] * cos;
                // Displacement from the existing root preserves its exact represented position.
                std::array::from_fn(|k| {
                    root[i][k]
                        + (s.point[k] - origin[k])
                        + (xx * normal[k] + yy * binormal[k] + z * s.tangent[k])
                        - (x * initial_normal[k] + y * initial_binormal[k] + z * initial[k])
                })
            })
            .collect::<Vec<_>>();
        positions.push(ring);
        old_tangent = s.tangent;
    }
    // Audit original f64 targets against the smallest final feature, including
    // the last interval and triangle altitudes rather than just center spacing.
    let mut feature = min_edge;
    for rings in positions.windows(2) {
        for j in 0..vertices.len() {
            let n = (j + 1) % vertices.len();
            let [a, b, c, d] = [rings[0][n], rings[0][j], rings[1][j], rings[1][n]];
            feature = feature
                .min(length(delta(c, b)))
                .min(length(delta(d, c)))
                .min(triangle_feature(a, b, c))
                .min(triangle_feature(a, c, d))
                .min(triangle_feature(a, b, d))
                .min(triangle_feature(b, c, d));
        }
    }
    if !feature.is_finite() || feature <= 0. {
        return Err(unsupported(
            "attached curve extrusion has degenerate final sampling features",
        ));
    }
    // Early root checks use a root-edge bound only to avoid unstable frames.
    // The declared cubic centers and perpendicular section contract must also
    // resolve at the smallest *final* feature after scale/twist sampling.
    if length(delta(origin, center)) > feature * 1e-6
        || root.iter().any(|&p| {
            dot(delta(p, center), plane_normal).abs() > feature * 1e-6
                || dot(delta(p, center), initial).abs() > feature * 1e-6
        })
    {
        return Err(unsupported(
            "attached curve extrusion root plane/start/tangent residual exceeds final-feature tolerance",
        ));
    }
    if spans
        .iter()
        .flat_map(|s| s.control_points.iter().flatten())
        .any(|v| f64::from(*v).abs() > feature * 1e8)
        || root.iter().flatten().any(|v| v.abs() > feature * 1e8)
    {
        return Err(unsupported(
            "attached curve extrusion input exceeds final-feature conditioning bound",
        ));
    }
    let mut mesh = source.clone();
    let mut rings = vec![vertices.clone()];
    for ring in positions.iter().skip(1) {
        rings.push(
            ring.iter()
                .map(|&p| add_vertex(&mut mesh, boundary_extrude::represented(p, feature)?))
                .collect::<Result<Vec<_>, _>>()?,
        );
    }
    let mut sides = vec![];
    let mut roles = BTreeMap::<String, Vec<FaceId>>::new();
    let mut provenance = BTreeMap::new();
    for i in 1..rings.len() {
        for (j, &(a, b, owner)) in ordered.iter().enumerate() {
            let n = (j + 1) % vertices.len();
            let id = boundary_extrude::side(
                source,
                &mut mesh,
                owner,
                [b, a],
                [rings[i - 1][n], rings[i - 1][j], rings[i][j], rings[i][n]],
            )?;
            sides.push(id);
            provenance.insert(id, vec![owner]);
            roles
                .entry(format!("span_{}", stations[i].span + 1))
                .or_default()
                .push(id);
        }
    }
    boundary_extrude::mark_side_seams(&mut mesh, &sides)?;
    for (&id, edge) in &source.edges {
        mesh.edges.insert(id, edge.clone());
    }
    let mut inherited = BTreeMap::new();
    for ring in rings.iter().skip(1) {
        for (j, &(a, b, _)) in ordered.iter().enumerate() {
            let crease = creases[&key([a, b])];
            inherited.insert(key([ring[j], ring[(j + 1) % vertices.len()]]), crease);
        }
    }
    for edge in mesh.edges.values_mut() {
        if let Some(&crease) = inherited.get(&key(edge.vertices)) {
            edge.crease = crease;
        }
    }
    roles.insert("sides".into(), sides.clone());
    roles.insert("side_faces".into(), sides);
    let mut plan = detail_plan::finish(source, mesh, roles, provenance)?;
    let top = rings.last().unwrap();
    let frontier = top
        .iter()
        .zip(top.iter().cycle().skip(1))
        .map(|(&a, &b)| key([a, b]))
        .collect();
    boundary_extrude::install_edge_role(&mut plan, "root", &selected);
    boundary_extrude::install_edge_role(&mut plan, "frontier", &frontier);
    boundary_extrude::install_edge_role(&mut plan, "top", &frontier);
    plan.vertex_roles.insert("frontier".into(), top.clone());
    plan.vertex_roles.insert("top".into(), top.clone());
    for (i, ring) in rings.into_iter().enumerate().skip(1) {
        plan.vertex_roles.insert(format!("ring_{i}"), ring);
    }
    Ok(plan)
}
