use super::*;

pub(super) struct Shape {
    pub(super) points: Vec<Point>,
    pub(super) cells: Vec<(Vec<usize>, String)>,
    pub(super) boundaries: Vec<Vec<usize>>,
    pub(super) junction_centers: Vec<[f64; 2]>,
    pub(super) curved_midpoints: BTreeMap<(usize, usize), Point>,
}
pub(super) fn shape(
    nodes: &BTreeMap<VertexId, ([f64; 2], [f64; 3])>,
    adj: &BTreeMap<VertexId, Vec<VertexId>>,
    round: &BTreeMap<VertexId, (u32, f64)>,
    outlets: &BTreeSet<VertexId>,
    junction: Option<&JunctionBlend>,
) -> Result<Shape, ModelError> {
    let mut points = vec![];
    let mut centers = BTreeMap::new();
    let mut corners = BTreeMap::new();
    let mut caps = BTreeMap::new();
    let mut junction_centers = Vec::new();
    let mut curved_midpoints = BTreeMap::new();
    let mut sectors = Vec::<(VertexId, Vec<usize>)>::new();
    for (&v, (q, s)) in nodes {
        centers.insert(v, points.len());
        points.push(Point { q: *q, z: s[2] });
    }
    let mut push = |q, z| {
        let i = points.len();
        points.push(Point { q, z });
        i
    };
    for (&v, ns) in adj {
        let (q, s) = nodes[&v];
        let w = s[1];
        let z = s[2];
        let direction = |b| {
            let d = sub(nodes[&b].0, q);
            let l = (d[0] * d[0] + d[1] * d[1]).sqrt();
            d.map(|x| x / l)
        };
        if ns.len() == 1 {
            let u = direction(ns[0]);
            let n = [-u[1], u[0]];
            // Boundary runs counterclockwise around the end, from left of its
            // outgoing direction around the back to its right.
            let samples = if outlets.contains(&v) {
                vec![([0., w], z), ([0., -w], z)]
            } else if let Some((segments, extension)) = round.get(&v) {
                (0..=*segments)
                    .map(|i| {
                        let angle = std::f64::consts::FRAC_PI_2
                            + std::f64::consts::PI * f64::from(i) / f64::from(*segments);
                        ([(w + extension) * angle.cos(), w * angle.sin()], z)
                    })
                    .collect()
            } else {
                vec![([-w, w], z), ([-w, -w], z)]
            };
            let ids = samples
                .into_iter()
                .map(|(r, h)| {
                    push(
                        [
                            q[0] + u[0] * r[0] + n[0] * r[1],
                            q[1] + u[1] * r[0] + n[1] * r[1],
                        ],
                        h,
                    )
                })
                .collect::<Vec<_>>();
            if let Some((segments, extension)) = round.get(&v) {
                for (i, pair) in ids.windows(2).enumerate() {
                    let angle = std::f64::consts::FRAC_PI_2
                        + std::f64::consts::PI * (i as f64 + 0.5) / f64::from(*segments);
                    // Two coarse quarter-arcs use symmetric 3/4-latitude
                    // ellipse samples. This intentional nonuniform layout
                    // preserves useful cap-strip spacing without quantizing
                    // the f64 target. Larger sample counts use half angles.
                    let r = if *segments == 2 {
                        [
                            -(w + extension) * 7_f64.sqrt() / 4.,
                            if i == 0 { w * 0.75 } else { -w * 0.75 },
                        ]
                    } else {
                        [(w + extension) * angle.cos(), w * angle.sin()]
                    };
                    curved_midpoints.insert(
                        (pair[0].min(pair[1]), pair[0].max(pair[1])),
                        Point {
                            q: [
                                q[0] + u[0] * r[0] + n[0] * r[1],
                                q[1] + u[1] * r[0] + n[1] * r[1],
                            ],
                            z,
                        },
                    );
                }
            }
            corners.insert((v, ns[0], true), ids[0]);
            corners.insert((v, ns[0], false), *ids.last().unwrap());
            caps.insert(v, ids);
        } else {
            for i in 0..ns.len() {
                let a = direction(ns[i]);
                let b = direction(ns[(i + 1) % ns.len()]);
                let angle = cross2(a, b)
                    .atan2(a[0] * b[0] + a[1] * b[1])
                    .rem_euclid(std::f64::consts::TAU);
                if angle < 0.35 || (ns.len() > 2 && angle > std::f64::consts::PI + 1e-7) {
                    return Err(unsupported(
                        "network sectors require angles >=0.35 radians and junction sectors <=pi",
                    ));
                }
                let na = [-a[1], a[0]];
                let nb = [b[1], -b[0]];
                let det = cross2(a, b);
                let r = if det.abs() < 1e-8 {
                    if a[0] * b[0] + a[1] * b[1] > 0. {
                        return Err(unsupported("network overlapping arms"));
                    }
                    na.map(|x| x * w)
                } else {
                    let d = sub(nb.map(|x| x * w), na.map(|x| x * w));
                    let k = cross2(d, b) / det;
                    [na[0] * w + a[0] * k, na[1] * w + a[1] * k]
                };
                if r[0].hypot(r[1]) > 8. * w {
                    return Err(unsupported("network miter exceeds eight half-widths"));
                }
                if let Some(blend) =
                    junction.filter(|_| ns.len() == 3 && angle < std::f64::consts::PI - 1e-7)
                {
                    let run = blend.radius / (angle * 0.5).tan();
                    let m = [q[0] + r[0], q[1] + r[1]];
                    let first = [m[0] + a[0] * run, m[1] + a[1] * run];
                    let center = [
                        first[0] - a[1] * blend.radius,
                        first[1] + a[0] * blend.radius,
                    ];
                    junction_centers.push(center);
                    let radial = sub(first, center);
                    let sweep = -(std::f64::consts::PI - angle);
                    let ids = (0..=blend.segments)
                        .map(|j| {
                            let t = sweep * f64::from(j) / f64::from(blend.segments);
                            let (sin, cos) = t.sin_cos();
                            push(
                                [
                                    center[0] + radial[0] * cos - radial[1] * sin,
                                    center[1] + radial[0] * sin + radial[1] * cos,
                                ],
                                z,
                            )
                        })
                        .collect::<Vec<_>>();
                    corners.insert((v, ns[i], true), ids[0]);
                    corners.insert((v, ns[(i + 1) % ns.len()], false), *ids.last().unwrap());
                    sectors.push((v, ids));
                } else {
                    let c = push([q[0] + r[0], q[1] + r[1]], z);
                    corners.insert((v, ns[i], true), c);
                    corners.insert((v, ns[(i + 1) % ns.len()], false), c);
                }
            }
        }
    }
    let mut cells = vec![];
    for (&a, ns) in adj {
        for &b in ns {
            if a > b {
                continue;
            }
            let ca = centers[&a];
            let cb = centers[&b];
            cells.push((
                vec![ca, corners[&(a, b, false)], corners[&(b, a, true)], cb],
                "runs".into(),
            ));
            cells.push((
                vec![ca, cb, corners[&(b, a, false)], corners[&(a, b, true)]],
                "runs".into(),
            ));
        }
    }
    for (v, ids) in &sectors {
        for pair in ids.windows(2) {
            cells.push((vec![centers[v], pair[0], pair[1]], "junction_blend".into()));
        }
    }
    if let Some(blend) = junction {
        for (&v, ns) in adj {
            if ns.len() == 3 {
                let center = centers[&v];
                points[center].q[0] += blend.pole_offset[0];
                points[center].q[1] += blend.pole_offset[1];
            }
        }
    }
    for (&v, ids) in &caps {
        if outlets.contains(&v) {
            continue;
        }
        for pair in ids.windows(2) {
            cells.push((vec![centers[&v], pair[0], pair[1]], "caps".into()));
        }
    }
    // Trace all contour loops from oriented local cells, independently of
    // graph numbering. Interior spokes and centerlines occur twice.
    let mut uses = BTreeMap::<(usize, usize), usize>::new();
    for (c, _) in &cells {
        for i in 0..c.len() {
            let a = c[i];
            let b = c[(i + 1) % c.len()];
            *uses.entry((a, b)).or_default() += 1;
        }
    }
    let exterior = uses
        .keys()
        .filter(|(a, b)| !uses.contains_key(&(*b, *a)))
        .copied()
        .collect::<BTreeMap<_, _>>();
    if exterior.is_empty() {
        return Err(unsupported("network has no simple exterior"));
    }
    let mut exterior = exterior;
    let mut boundaries = Vec::new();
    while let Some((&start, _)) = exterior.first_key_value() {
        let mut boundary = vec![];
        let mut next = start;
        loop {
            boundary.push(next);
            next = exterior
                .remove(&next)
                .ok_or_else(|| unsupported("authored contour branches"))?;
            if next == start {
                break;
            }
            if boundary.contains(&next) {
                return Err(unsupported("authored contour repeats"));
            }
        }
        boundaries.push(boundary);
    }
    Ok(Shape {
        points,
        cells,
        boundaries,
        junction_centers,
        curved_midpoints,
    })
}

/// Include the analytical ellipse cap-edge samples in projected footprint audits.
pub(super) fn cell_points(shape: &Shape, poly: &[usize]) -> Vec<Point> {
    let mut points = Vec::new();
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        points.push(shape.points[a].clone());
        if let Some(point) = shape.curved_midpoints.get(&(a.min(b), a.max(b))) {
            points.push(point.clone());
        }
    }
    points
}
