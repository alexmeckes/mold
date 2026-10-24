use super::*;

pub(super) struct Shape {
    pub(super) points: Vec<Point>,
    pub(super) cells: Vec<(Vec<usize>, String)>,
    pub(super) boundary: Vec<usize>,
    pub(super) owners: Vec<VertexId>,
}
pub(super) fn shape(
    nodes: &BTreeMap<VertexId, ([f64; 2], [f64; 3])>,
    adj: &BTreeMap<VertexId, Vec<VertexId>>,
    p: &Params,
    t: f64,
    mouth: Option<VertexId>,
) -> Result<Shape, ModelError> {
    let mut points = vec![];
    let mut centers = BTreeMap::new();
    let mut corners = BTreeMap::new();
    let mut caps = BTreeMap::new();
    let mut owners = vec![];
    for (&v, (q, s)) in nodes {
        centers.insert(v, points.len());
        points.push(Point {
            q: *q,
            z: s[2] * (1. - t),
        });
        owners.push(v);
    }
    let mut push = |q, z, v| {
        let i = points.len();
        points.push(Point { q, z });
        owners.push(v);
        i
    };
    for (&v, ns) in adj {
        let (q, s) = nodes[&v];
        let w = s[1] + t * (s[0] - s[1]);
        let z = s[2] * (1. - t);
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
            let samples: Vec<([f64; 2], f64)> = if mouth == Some(v) {
                vec![([0., w], z), ([0., -w], z)]
            } else {
                match p.cap {
                    Cap::Square => vec![([-w, w], z), ([-w, -w], z)],
                    Cap::Chamfer => vec![
                        ([0., w], z),
                        ([-w, w * 0.5], z),
                        ([-w, -w * 0.5], z),
                        ([0., -w], z),
                    ],
                    Cap::Rounded { segments } => (0..=segments)
                        .map(|i| {
                            let a = std::f64::consts::FRAC_PI_2
                                + std::f64::consts::PI * i as f64 / segments as f64;
                            let sample = if i == 0 {
                                [0., 1.]
                            } else if i == segments {
                                [0., -1.]
                            } else {
                                [
                                    (a.cos() * 1024.).round() / 1024.,
                                    (a.sin() * 1024.).round() / 1024.,
                                ]
                            };
                            (sample.map(|c| w * c), z)
                        })
                        .collect(),
                    Cap::Taper { length } => vec![
                        ([0., w], z),
                        ([-length - t * w, w], 0.),
                        ([-length - t * w, -w], 0.),
                        ([0., -w], z),
                    ],
                }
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
                        v,
                    )
                })
                .collect::<Vec<_>>();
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
                let c = push([q[0] + r[0], q[1] + r[1]], z, v);
                corners.insert((v, ns[i], true), c);
                corners.insert((v, ns[(i + 1) % ns.len()], false), c);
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
    for (&v, ids) in &caps {
        if mouth == Some(v) {
            continue;
        }
        let mut cell = vec![centers[&v]];
        cell.extend(ids);
        cells.push((
            cell,
            if matches!(p.cap, Cap::Taper { .. }) {
                "tapers"
            } else {
                "caps"
            }
            .into(),
        ));
    }
    // Trace the unique exterior from oriented local cells, independently of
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
    let start = *exterior.keys().next().unwrap();
    let mut boundary = vec![start];
    let mut next = exterior[&start];
    while next != start {
        if boundary.contains(&next) || boundary.len() > exterior.len() {
            return Err(unsupported("network exterior is not one disk"));
        }
        boundary.push(next);
        next = *exterior
            .get(&next)
            .ok_or_else(|| unsupported("network exterior branches"))?;
    }
    if boundary.len() != exterior.len() {
        return Err(unsupported("network exterior disconnected"));
    }
    if let Some(v) = mouth {
        let c = centers[&v];
        let i = boundary
            .iter()
            .position(|a| *a == c)
            .ok_or_else(|| unsupported("missing mouth center"))?;
        let len = boundary.len();
        boundary.rotate_left((i + len - 1) % len);
    }
    Ok(Shape {
        points,
        cells,
        boundary,
        owners,
    })
}
