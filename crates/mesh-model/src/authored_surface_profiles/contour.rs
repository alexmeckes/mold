use super::*;

pub(super) struct Shape {
    pub(super) points: Vec<Point>,
    pub(super) cells: Vec<(Vec<usize>, String)>,
    pub(super) boundaries: Vec<Vec<usize>>,
}
pub(super) fn shape(
    nodes: &BTreeMap<VertexId, ([f64; 2], [f64; 3])>,
    adj: &BTreeMap<VertexId, Vec<VertexId>>,
) -> Result<Shape, ModelError> {
    let mut points = vec![];
    let mut centers = BTreeMap::new();
    let mut corners = BTreeMap::new();
    let mut caps = BTreeMap::new();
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
            let samples = [([-w, w], z), ([-w, -w], z)];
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
                let c = push([q[0] + r[0], q[1] + r[1]], z);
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
        let mut cell = vec![centers[&v]];
        cell.extend(ids);
        cells.push((cell, "caps".into()));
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
    })
}
