//! Immutable bounded f64 sampled polylines. Distances measure represented chords.
use super::{ModelError, invalid, unsupported};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Path {
    pub points: Vec<[f64; 3]>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Station {
    pub position: [f64; 3],
    pub tangent: [f64; 3],
    pub distance: f64,
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Join {
    Miter { limit: f64 },
    Bevel,
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum End {
    Butt,
    Extend { start: f64, end: f64 },
}
type V = [f64; 3];
fn sub(a: V, b: V) -> V {
    std::array::from_fn(|i| a[i] - b[i])
}
fn add(a: V, b: V) -> V {
    std::array::from_fn(|i| a[i] + b[i])
}
fn mul(a: V, s: f64) -> V {
    a.map(|x| x * s)
}
fn dot(a: V, b: V) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn length(v: V) -> f64 {
    v[0].hypot(v[1]).hypot(v[2])
}
fn unit(v: V) -> Result<V, ModelError> {
    let l = length(v);
    if !l.is_finite() || l <= 1e-12 {
        return Err(invalid("sampled path has collapsed direction"));
    }
    Ok(mul(v, 1. / l))
}
/// Validates station budget, finite chords and nonadjacent segment intersections.
pub fn validate(path: &Path) -> Result<f64, ModelError> {
    let p = &path.points;
    if !(2..=513).contains(&p.len()) {
        return Err(unsupported("sampled path requires 2..513 stations"));
    }
    if p.iter().flatten().any(|x| !x.is_finite()) {
        return Err(invalid("sampled path coordinates must be finite"));
    }
    let mut total = 0.;
    for e in p.windows(2) {
        let l = length(sub(e[1], e[0]));
        unit(sub(e[1], e[0]))?;
        total += l;
    }
    if !total.is_finite() {
        return Err(invalid("sampled path length must be finite"));
    }
    for i in 0..p.len() - 1 {
        for j in i + 2..p.len() - 1 {
            if segment_distance(p[i], p[i + 1], p[j], p[j + 1]) <= 1e-12 {
                return Err(invalid("sampled path self-intersects or touches"));
            }
        }
    }
    for e in p.windows(3) {
        if dot(unit(sub(e[1], e[0]))?, unit(sub(e[2], e[1]))?) <= -1. + 1e-12 {
            return Err(invalid("sampled path doubles back"));
        }
    }
    Ok(total)
}
fn segment_distance(a: V, b: V, c: V, d: V) -> f64 {
    let u = sub(b, a);
    let v = sub(d, c);
    let lu = length(u);
    let lv = length(v);
    let un = mul(u, 1. / lu);
    let vn = mul(v, 1. / lv);
    let endpoint = |p: V, q: V, direction: V, span: f64| {
        let t = dot(sub(p, q), direction).clamp(0., span);
        length(sub(p, add(q, mul(direction, t))))
    };
    let mut best = endpoint(a, c, vn, lv)
        .min(endpoint(b, c, vn, lv))
        .min(endpoint(c, a, un, lu))
        .min(endpoint(d, a, un, lu));
    // Cross products avoid cancellation in 1-dot(u,v)^2 near parallelism.
    let normal = cross(un, vn);
    let denom = dot(normal, normal);
    if !denom.is_finite() || (denom == 0. && normal.iter().any(|x| *x != 0.)) {
        return 0.;
    }
    if denom > 0. {
        let w = sub(c, a);
        let s = dot(cross(w, vn), normal) / denom;
        let t = dot(cross(w, un), normal) / denom;
        if !s.is_finite() || !t.is_finite() {
            return 0.;
        }
        if (0. ..=lu).contains(&s) && (0. ..=lv).contains(&t) {
            best = best.min(length(sub(add(a, mul(un, s)), add(c, mul(vn, t)))));
        }
    }
    if best.is_finite() { best } else { 0. }
}

pub fn sample(path: &Path, distance: f64) -> Result<Station, ModelError> {
    let total = validate(path)?;
    if !distance.is_finite() || distance < 0. || distance > total {
        return Err(invalid("sampled distance outside [0,length]"));
    }
    let mut at = 0.;
    for (i, e) in path.points.windows(2).enumerate() {
        let delta = sub(e[1], e[0]);
        let l = length(delta);
        if distance <= at + l || i + 2 == path.points.len() {
            let position = if distance == at {
                e[0]
            } else if distance == at + l || distance == total {
                e[1]
            } else {
                add(e[0], mul(delta, (distance - at) / l))
            };
            return Ok(Station {
                position,
                tangent: unit(delta)?,
                distance,
            });
        }
        at += l;
    }
    unreachable!()
}
pub fn trim(path: &Path, start: f64, end: f64) -> Result<Path, ModelError> {
    if start >= end {
        return Err(invalid("trim requires start < end"));
    }
    let a = sample(path, start)?.position;
    let b = sample(path, end)?.position;
    let mut points = vec![a];
    let mut at = 0.;
    for e in path.points.windows(2) {
        at += length(sub(e[1], e[0]));
        if at > start && at < end {
            points.push(e[1]);
        }
    }
    points.push(b);
    let result = Path { points };
    validate(&result)?;
    Ok(result)
}
pub fn split(path: &Path, distance: f64) -> Result<(Path, Path), ModelError> {
    let total = validate(path)?;
    Ok((trim(path, 0., distance)?, trim(path, distance, total)?))
}
pub fn join(a: &Path, b: &Path) -> Result<Path, ModelError> {
    validate(a)?;
    validate(b)?;
    if a.points.last() != b.points.first() {
        return Err(invalid("join requires exactly equal oriented endpoints"));
    }
    let mut points = a.points.clone();
    points.extend_from_slice(&b.points[1..]);
    let p = Path { points };
    validate(&p)?;
    Ok(p)
}
fn planar(path: &Path, normal: V) -> Result<V, ModelError> {
    validate(path)?;
    let n = unit(normal)?;
    for p in &path.points {
        if dot(sub(*p, path.points[0]), n).abs() > 1e-9 {
            return Err(invalid("path is not in authored plane"));
        }
    }
    Ok(n)
}
pub fn offset(
    path: &Path,
    normal: V,
    distance: f64,
    join: Join,
    end: End,
) -> Result<Path, ModelError> {
    let n = planar(path, normal)?;
    if !distance.is_finite() {
        return Err(invalid("offset must be finite"));
    }
    if let Join::Miter { limit } = join
        && (!limit.is_finite() || limit < 1.)
    {
        return Err(invalid("miter limit must be finite and >=1"));
    }
    let dirs: Vec<V> = path
        .points
        .windows(2)
        .map(|e| unit(sub(e[1], e[0])))
        .collect::<Result<_, _>>()?;
    let sides: Vec<V> = dirs.iter().map(|d| cross(n, *d)).collect();
    let mut points = vec![add(path.points[0], mul(sides[0], distance))];
    let mut outgoing = points[0];
    for i in 1..path.points.len() - 1 {
        let a = add(path.points[i], mul(sides[i - 1], distance));
        let b = add(path.points[i], mul(sides[i], distance));
        let turn = dot(cross(dirs[i - 1], dirs[i]), n);
        if turn.abs() < 1e-12 || distance == 0. {
            if dot(sub(a, outgoing), dirs[i - 1]) <= 1e-12 {
                return Err(invalid("offset collapses or reverses a segment"));
            }
            outgoing = a;
            points.push(a);
            continue;
        }
        match join {
            Join::Bevel if distance * turn < 0. => {
                if dot(sub(a, outgoing), dirs[i - 1]) <= 1e-12 {
                    return Err(invalid("offset collapses or reverses a segment"));
                }
                outgoing = b;
                points.push(a);
                points.push(b);
            }
            join_style => {
                let t = dot(cross(sub(b, a), dirs[i]), n) / turn;
                let m = add(a, mul(dirs[i - 1], t));
                if let Join::Miter { limit } = join_style
                    && length(sub(m, path.points[i])) > distance.abs() * limit
                {
                    return Err(invalid("offset exceeds miter limit"));
                }
                if dot(sub(m, outgoing), dirs[i - 1]) <= 1e-12 {
                    return Err(invalid("offset collapses or reverses a segment"));
                }
                outgoing = m;
                points.push(m);
            }
        }
    }
    points.push(add(
        *path.points.last().unwrap(),
        mul(*sides.last().unwrap(), distance),
    ));
    if dot(
        sub(*points.last().unwrap(), outgoing),
        *dirs.last().unwrap(),
    ) <= 1e-12
    {
        return Err(invalid("offset collapses or reverses a segment"));
    }
    if let End::Extend { start, end } = end {
        if !start.is_finite() || !end.is_finite() || start < 0. || end < 0. {
            return Err(invalid("extensions must be finite nonnegative distances"));
        }
        points[0] = sub(points[0], mul(dirs[0], start));
        let i = points.len() - 1;
        points[i] = add(points[i], mul(*dirs.last().unwrap(), end));
    }
    let result = Path { points };
    validate(&result)?;
    Ok(result)
}
/// Circular corner samples; radius is analytic circle radius, resulting distance is chord length.
pub fn fillet(path: &Path, normal: V, radius: f64, intervals: u32) -> Result<Path, ModelError> {
    let n = planar(path, normal)?;
    if !radius.is_finite() || radius <= 0. || !(2..=128).contains(&intervals) {
        return Err(invalid(
            "fillet needs positive finite radius and 2..128 intervals",
        ));
    }
    if 2 + (path.points.len() - 2) * (intervals as usize + 1) > 513 {
        return Err(unsupported("fillet exceeds 513 stations"));
    }
    let dirs: Vec<V> = path
        .points
        .windows(2)
        .map(|e| unit(sub(e[1], e[0])))
        .collect::<Result<_, _>>()?;
    let mut cuts = vec![0.; path.points.len()];
    let mut angles = cuts.clone();
    for i in 1..path.points.len() - 1 {
        let angle = dot(cross(dirs[i - 1], dirs[i]), n).atan2(dot(dirs[i - 1], dirs[i]));
        if angle.abs() < 1e-12 {
            continue;
        }
        cuts[i] = radius * (angle.abs() / 2.).tan();
        angles[i] = angle;
    }
    for (i, e) in path.points.windows(2).enumerate() {
        if cuts[i] + cuts[i + 1] >= length(sub(e[1], e[0])) {
            return Err(invalid("fillet radius does not fit incident segments"));
        }
    }
    let mut points = vec![path.points[0]];
    for i in 1..path.points.len() - 1 {
        let angle = angles[i];
        if angle == 0. {
            points.push(path.points[i]);
            continue;
        }
        let a = sub(path.points[i], mul(dirs[i - 1], cuts[i]));
        let b = add(path.points[i], mul(dirs[i], cuts[i]));
        let center = add(a, mul(cross(n, dirs[i - 1]), radius * angle.signum()));
        let radial = sub(a, center);
        for j in 0..=intervals {
            let p = if j == 0 {
                a
            } else if j == intervals {
                b
            } else {
                let t = angle * f64::from(j) / f64::from(intervals);
                add(
                    center,
                    add(mul(radial, t.cos()), mul(cross(n, radial), t.sin())),
                )
            };
            points.push(p);
        }
    }
    points.push(*path.points.last().unwrap());
    let result = Path { points };
    validate(&result)?;
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn corner() -> Path {
        Path {
            points: vec![[0., 0., 0.], [2., 0., 0.], [2., 2., 0.]],
        }
    }
    #[test]
    fn chord_distance_split_preserves_corner_and_exact_endpoints() {
        let p = corner();
        let (a, b) = split(&p, 2.5).unwrap();
        assert_eq!(a.points, vec![[0., 0., 0.], [2., 0., 0.], [2., 0.5, 0.]]);
        assert_eq!(
            join(&a, &b).unwrap().points,
            vec![[0., 0., 0.], [2., 0., 0.], [2., 0.5, 0.], [2., 2., 0.]]
        );
        assert!(split(&p, 0.).is_err());
    }
    #[test]
    fn offset_and_circle_have_independent_coordinates() {
        let p = corner();
        let q = offset(&p, [0., 0., 1.], 0.5, Join::Miter { limit: 2. }, End::Butt).unwrap();
        assert_eq!(q.points, vec![[0., 0.5, 0.], [1.5, 0.5, 0.], [1.5, 2., 0.]]);
        let f = fillet(&p, [0., 0., 1.], 1., 2).unwrap();
        assert!((f.points[2][0] - (1. + 0.5_f64.sqrt())).abs() < 1e-12);
        assert!((f.points[2][1] - (1. - 0.5_f64.sqrt())).abs() < 1e-12);
        assert!(fillet(&p, [0., 0., 1.], 2., 2).is_err());
    }
    #[test]
    fn bevel_plane_and_shared_radius_guards() {
        let p = corner();
        let inner = offset(&p, [0., 0., 1.], 0.5, Join::Bevel, End::Butt).unwrap();
        assert_eq!(inner.points[1], [1.5, 0.5, 0.]);
        let outer = offset(&p, [0., 0., 1.], -0.5, Join::Bevel, End::Butt).unwrap();
        assert_eq!(
            outer.points,
            vec![[0., -0.5, 0.], [2., -0.5, 0.], [2.5, 0., 0.], [2.5, 2., 0.]]
        );
        let tight = Path {
            points: vec![[0., 0., 0.], [2., 0., 0.], [2., 1., 0.], [4., 1., 0.]],
        };
        assert!(fillet(&tight, [0., 0., 1.], 0.6, 4).is_err());
        let warped = Path {
            points: vec![[0., 0., 0.], [2., 0., 0.], [2., 2., 0.1]],
        };
        assert!(offset(&warped, [0., 0., 1.], 0.1, Join::Bevel, End::Butt).is_err());
        assert!(fillet(&warped, [0., 0., 1.], 0.1, 4).is_err());
    }
    #[test]
    fn nearparallel_interior_crossing_is_rejected() {
        let p = Path {
            points: vec![[0., 0., 0.], [10., 1e-8, 0.], [0., 1e-8, 0.], [10., 0., 0.]],
        };
        assert!(validate(&p).is_err());
    }
    #[test]
    fn rejects_crossings_and_nonexact_join() {
        assert!(
            validate(&Path {
                points: vec![[0., 0., 0.], [1., 1., 0.], [0., 1., 0.], [1., 0., 0.]]
            })
            .is_err()
        );
        let mut p = corner();
        p.points[0][0] = 1e-15;
        assert!(join(&corner(), &p).is_err());
    }
}
