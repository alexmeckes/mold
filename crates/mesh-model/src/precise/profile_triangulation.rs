//! Exact binary64 profile boundary predicates and deterministic hole triangulation.
use super::quad::orient;
use super::*;
use num_bigint::BigInt;
use std::ops::Range;
fn inside_segment_bounds(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> bool {
    (0..2).all(|k| p[k] >= a[k].min(b[k]) && p[k] <= a[k].max(b[k]))
}
fn on_segment(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> bool {
    inside_segment_bounds(a, b, p) && orient(a, b, p) == 0
}
pub(super) fn intersect(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
    // Strict separation of the represented bounds also separates the exact segments.
    // Equality must reach the orientation tests so endpoint and collinear contacts count.
    if (0..2).any(|k| a[k].max(b[k]) < c[k].min(d[k]) || c[k].max(d[k]) < a[k].min(b[k])) {
        return false;
    }
    let x = orient(a, b, c);
    let y = orient(a, b, d);
    if x * y > 0 {
        return false;
    }
    let z = orient(c, d, a);
    let w = orient(c, d, b);
    (x * y < 0 && z * w < 0)
        || (x == 0 && inside_segment_bounds(a, b, c))
        || (y == 0 && inside_segment_bounds(a, b, d))
        || (z == 0 && inside_segment_bounds(c, d, a))
        || (w == 0 && inside_segment_bounds(c, d, b))
}
fn direction(p: &[[f64; 2]], r: &Range<usize>) -> Result<i8, ModelError> {
    let i = r
        .clone()
        .min_by(|&a, &b| {
            p[a][0]
                .total_cmp(&p[b][0])
                .then_with(|| p[a][1].total_cmp(&p[b][1]))
        })
        .unwrap();
    let prev = if i == r.start { r.end - 1 } else { i - 1 };
    let next = if i + 1 == r.end { r.start } else { i + 1 };
    let sign = orient(p[prev], p[i], p[next]);
    if sign == 0 {
        return Err(invalid("profile loop has a degenerate extreme corner"));
    }
    Ok(sign)
}
pub(super) fn winding(p: &[[f64; 2]], r: &Range<usize>) -> Result<i8, ModelError> {
    direction(p, r)
}
fn pairs(r: &Range<usize>) -> impl Iterator<Item = (usize, usize)> + '_ {
    r.clone()
        .map(|i| (i, if i + 1 == r.end { r.start } else { i + 1 }))
}
fn point_in(p: &[[f64; 2]], r: &Range<usize>, point: [f64; 2]) -> bool {
    let mut winding = 0i32;
    for (i, j) in pairs(r) {
        let a = p[i];
        let b = p[j];
        if on_segment(a, b, point) {
            return false;
        }
        if a[1] <= point[1] && b[1] > point[1] && orient(a, b, point) > 0 {
            winding += 1;
        }
        if a[1] > point[1] && b[1] <= point[1] && orient(a, b, point) < 0 {
            winding -= 1;
        }
    }
    winding != 0
}
pub(crate) fn check(p: &[[f64; 2]], ranges: &[Range<usize>]) -> Result<(), ModelError> {
    if ranges.is_empty() {
        return Err(invalid("profile needs an outer boundary"));
    }
    for r in ranges {
        for (i, j) in pairs(r) {
            if p[i] == p[j] {
                return Err(invalid("zero-length profile edge"));
            }
            for (a, b) in pairs(r) {
                if a <= i || a == j || b == i {
                    continue;
                }
                if intersect(p[i], p[j], p[a], p[b]) {
                    return Err(invalid("self-crossing or touching profile loop"));
                }
            }
        }
    }
    let outer = direction(p, &ranges[0])?;
    for i in 1..ranges.len() {
        if direction(p, &ranges[i])? == outer {
            return Err(invalid("holes must wind opposite to the outer boundary"));
        }
        if !point_in(p, &ranges[0], p[ranges[i].start]) {
            return Err(invalid(
                "profile hole is not strictly inside outer boundary",
            ));
        }
        for j in 0..i {
            for (a, b) in pairs(&ranges[i]) {
                for (c, d) in pairs(&ranges[j]) {
                    if intersect(p[a], p[b], p[c], p[d]) {
                        return Err(invalid("profile loops cross or touch"));
                    }
                }
            }
            if j > 0
                && (point_in(p, &ranges[j], p[ranges[i].start])
                    || point_in(p, &ranges[i], p[ranges[j].start]))
            {
                return Err(unsupported("nested or overlapping profile holes"));
            }
        }
    }
    Ok(())
}
// The point is stored at denominator two in the exact shared coordinate unit. This
// avoids rounding a visibility midpoint onto/outside a narrow represented loop.
fn midpoint_in(p: &[[BigInt; 2]], r: &Range<usize>, mid: &[BigInt; 2]) -> bool {
    let mut winding = 0i32;
    for (i, j) in pairs(r) {
        let a = &p[i];
        let b = &p[j];
        let ax = &a[0] * 2u32;
        let ay = &a[1] * 2u32;
        let bx = &b[0] * 2u32;
        let by = &b[1] * 2u32;
        let determinant = (&b[0] - &a[0]) * (&mid[1] - &ay) - (&b[1] - &a[1]) * (&mid[0] - &ax);
        if determinant == BigInt::from(0)
            && mid[0] >= ax.clone().min(bx.clone())
            && mid[0] <= ax.max(bx)
            && mid[1] >= ay.clone().min(by.clone())
            && mid[1] <= ay.clone().max(by.clone())
        {
            return false;
        }
        if ay <= mid[1] && by > mid[1] && determinant > BigInt::from(0) {
            winding += 1;
        }
        if ay > mid[1] && by <= mid[1] && determinant < BigInt::from(0) {
            winding -= 1;
        }
    }
    winding != 0
}
fn visible(
    p: &[[f64; 2]],
    ranges: &[Range<usize>],
    exact_points: &[[BigInt; 2]],
    polygon: &[usize],
    a: usize,
    b: usize,
) -> bool {
    if p[a] == p[b] {
        return false;
    }
    for r in ranges {
        for (i, j) in pairs(r) {
            if [i, j].contains(&a) || [i, j].contains(&b) {
                continue;
            }
            if intersect(p[a], p[b], p[i], p[j]) {
                return false;
            }
        }
    }
    for k in 0..polygon.len() {
        let i = polygon[k];
        let j = polygon[(k + 1) % polygon.len()];
        if [i, j].contains(&a) || [i, j].contains(&b) {
            continue;
        }
        if intersect(p[a], p[b], p[i], p[j]) {
            return false;
        }
    }
    let midpoint = [
        &exact_points[a][0] + &exact_points[b][0],
        &exact_points[a][1] + &exact_points[b][1],
    ];
    midpoint_in(exact_points, &ranges[0], &midpoint)
        && ranges
            .iter()
            .skip(1)
            .all(|r| !midpoint_in(exact_points, r, &midpoint))
}
// A bridge endpoint may occur several times in the joined weakly-simple ring.
// Geometric visibility alone cannot distinguish those occurrences: a new bridge
// must enter the interior sector of this particular traversal occurrence.
fn in_sector(p: &[[f64; 2]], polygon: &[usize], k: usize, target: usize) -> bool {
    let a = p[polygon[(k + polygon.len() - 1) % polygon.len()]];
    let b = p[polygon[k]];
    let c = p[polygon[(k + 1) % polygon.len()]];
    let q = p[target];
    let after_incoming = orient(a, b, q) > 0;
    let before_outgoing = orient(b, c, q) > 0;
    if orient(a, b, c) > 0 {
        after_incoming && before_outgoing
    } else {
        after_incoming || before_outgoing
    }
}
pub(crate) fn triangulate_boundaries(
    p: &[[f64; 2]],
    ranges: &[Range<usize>],
    sign: f64,
) -> Result<Vec<[usize; 3]>, ModelError> {
    triangulate_with_policy(p, ranges, sign, false)
}
/// Connection caps keep the existing exact boundary but protect the final pair
/// of ears from a greedy removal that leaves a collapsed represented triangle.
pub(crate) fn triangulate_connection_boundaries(
    p: &[[f64; 2]],
    ranges: &[Range<usize>],
    sign: f64,
) -> Result<Vec<[usize; 3]>, ModelError> {
    triangulate_with_policy(p, ranges, sign, true)
}
fn triangulate_with_policy(
    p: &[[f64; 2]],
    ranges: &[Range<usize>],
    sign: f64,
    final_pair_lookahead: bool,
) -> Result<Vec<[usize; 3]>, ModelError> {
    check(p, ranges)?;
    let unit_shift = spatial::common_dyadic_shift64(p.iter().flatten());
    let exact_points = p
        .iter()
        .map(|point| point.map(|v| spatial::scaled_dyadic64(v, unit_shift)))
        .collect::<Vec<_>>();
    let ring = |r: &Range<usize>| {
        let mut indices = r.clone().collect::<Vec<_>>();
        if sign < 0. {
            indices.reverse();
        }
        indices
    };
    let mut polygon = ring(&ranges[0]);
    let mut holes = ranges
        .iter()
        .skip(1)
        .map(|r| {
            let indices = ring(r);
            let left = (0..indices.len())
                .min_by(|&a, &b| {
                    p[indices[a]][0]
                        .total_cmp(&p[indices[b]][0])
                        .then_with(|| p[indices[a]][1].total_cmp(&p[indices[b]][1]))
                })
                .unwrap();
            (indices, left)
        })
        .collect::<Vec<_>>();
    holes.sort_by(|(a, i), (b, j)| {
        p[a[*i]][0]
            .total_cmp(&p[b[*j]][0])
            .then_with(|| p[a[*i]][1].total_cmp(&p[b[*j]][1]))
    });
    for (hole, left) in holes {
        let h = hole[left];
        let candidate = (0..polygon.len())
            .filter(|&k| {
                in_sector(p, &polygon, k, h)
                    && visible(p, ranges, &exact_points, &polygon, h, polygon[k])
            })
            .min_by(|&i, &j| {
                let dist = |k: usize| {
                    let a = p[polygon[k]];
                    let b = p[h];
                    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)
                };
                dist(i)
                    .total_cmp(&dist(j))
                    .then_with(|| polygon[i].cmp(&polygon[j]))
                    .then(i.cmp(&j))
            })
            .ok_or_else(|| unsupported("no visible deterministic bridge for profile hole"))?;
        let outer = polygon[candidate];
        let mut joined = polygon[..=candidate].to_vec();
        for k in 0..hole.len() {
            joined.push(hole[(left + k) % hole.len()]);
        }
        joined.push(h);
        joined.push(outer);
        joined.extend_from_slice(&polygon[candidate + 1..]);
        polygon = joined;
    }
    let mut triangles = vec![];
    while polygon.len() > 3 {
        let mut ear = None;
        let mut best_altitude = -1.;
        for k in 0..polygon.len() {
            let a = polygon[(k + polygon.len() - 1) % polygon.len()];
            let b = polygon[k];
            let c = polygon[(k + 1) % polygon.len()];
            if orient(p[a], p[b], p[c]) <= 0 {
                continue;
            }
            // Ear membership includes boundary points. Comparing the exact
            // represented coordinates with inclusive bounds preserves that policy.
            let [a_point, b_point, c_point] = [a, b, c].map(|i| p[i]);
            let low: [f64; 2] = std::array::from_fn(|k| a_point[k].min(b_point[k]).min(c_point[k]));
            let high: [f64; 2] =
                std::array::from_fn(|k| a_point[k].max(b_point[k]).max(c_point[k]));
            let contains = polygon.iter().any(|&i| {
                let point = p[i];
                (0..2).all(|k| low[k] <= point[k] && point[k] <= high[k])
                    && point != a_point
                    && point != b_point
                    && point != c_point
                    && orient(a_point, b_point, point) >= 0
                    && orient(b_point, c_point, point) >= 0
                    && orient(c_point, a_point, point) >= 0
            });
            if !contains {
                // Exact predicates can expose an almost-collinear positive ear
                // created by a bridge or an earlier clip. Prefer a well-shaped
                // available ear instead of introducing a needless tiny feature.
                // This only orders valid ears; all publication guards still apply.
                let twice_area = ((b_point[0] - a_point[0]) * (c_point[1] - a_point[1])
                    - (b_point[1] - a_point[1]) * (c_point[0] - a_point[0]))
                    .abs();
                let longest_edge = [(a_point, b_point), (b_point, c_point), (c_point, a_point)]
                    .into_iter()
                    .map(|(x, y)| (x[0] - y[0]).hypot(x[1] - y[1]))
                    .fold(0., f64::max);
                let mut altitude = twice_area / longest_edge;
                if final_pair_lookahead && polygon.len() == 4 {
                    let remaining = polygon
                        .iter()
                        .enumerate()
                        .filter_map(|(i, &v)| (i != k).then_some(v))
                        .collect::<Vec<_>>();
                    let [a, b, c] = [remaining[0], remaining[1], remaining[2]].map(|i| p[i]);
                    if orient(a, b, c) <= 0 {
                        continue;
                    }
                    let area =
                        ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs();
                    let longest = [(a, b), (b, c), (c, a)]
                        .into_iter()
                        .map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]))
                        .fold(0., f64::max);
                    altitude = altitude.min(area / longest);
                    if !altitude.is_finite() || altitude <= 0. {
                        continue;
                    }
                }
                if altitude > best_altitude {
                    best_altitude = altitude;
                    ear = Some((k, [a, b, c]));
                }
            }
        }
        let Some((k, mut t)) = ear else {
            return Err(unsupported(
                "hole triangulation could not find a nondegenerate ear",
            ));
        };
        if sign < 0. {
            t.swap(1, 2);
        }
        triangles.push(t);
        polygon.remove(k);
    }
    if polygon.len() != 3 || orient(p[polygon[0]], p[polygon[1]], p[polygon[2]]) <= 0 {
        return Err(invalid("degenerate final profile triangle"));
    }
    let mut t = [polygon[0], polygon[1], polygon[2]];
    if sign < 0. {
        t.swap(1, 2);
    }
    triangles.push(t);
    Ok(triangles)
}

#[cfg(test)]
mod profile_segment_tests {
    use super::*;

    // This direct criterion always evaluates the four exact binary64 determinants.
    fn oracle(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
        let side = [
            orient(a, b, c),
            orient(a, b, d),
            orient(c, d, a),
            orient(c, d, b),
        ];
        let between = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| {
            (0..2).all(|k| (p[k] <= r[k] && r[k] <= q[k]) || (q[k] <= r[k] && r[k] <= p[k]))
        };
        (side[0] * side[1] < 0 && side[2] * side[3] < 0)
            || (side[0] == 0 && between(a, b, c))
            || (side[1] == 0 && between(a, b, d))
            || (side[2] == 0 && between(c, d, a))
            || (side[3] == 0 && between(c, d, b))
    }

    #[test]
    fn profile_segment_bounds_preserve_exact_contacts_across_scales() {
        let tiny = f64::from_bits(1);
        let huge = 2.0_f64.powi(900);
        let up = f64::from_bits(huge.to_bits() + 1);
        for p in [
            [[-tiny, 0.], [0., -tiny], [0., 0.], [tiny, 0.], [0., tiny]],
            [
                [-0., -0.],
                [1., 1.],
                [2., 2.],
                [1., 1.0_f64.next_up()],
                [1., 1.0_f64.next_down()],
            ],
            [[huge, huge], [up, huge], [up, up], [huge, up], [0., 0.]],
            [
                [-huge, tiny],
                [huge, -tiny],
                [0., 0.],
                [-tiny, -tiny],
                [tiny, tiny],
            ],
        ] {
            for a in p {
                for b in p {
                    for c in p {
                        for d in p {
                            assert_eq!(
                                intersect(a, b, c, d),
                                oracle(a, b, c, d),
                                "{a:?} {b:?} {c:?} {d:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod profile_midpoint_tests {
    use super::*;

    #[test]
    fn profile_visibility_midpoints_keep_the_exact_winding_at_all_scales() {
        for scale in [
            f64::from_bits(1),
            2.0_f64.powi(-900),
            1.0,
            2.0_f64.powi(900),
        ] {
            let points = [
                [0., 0.],
                [6., 0.],
                [6., 6.],
                [3., 2.],
                [0., 6.],
                [1., 1.],
                [1., 2.],
                [2., 1.],
                [0., 3.],
                [-1., 0.],
            ]
            .map(|p| p.map(|v| v * scale));
            let shift = spatial::common_dyadic_shift64(points.iter().flatten());
            let unit = points.map(|p| p.map(|v| spatial::scaled_dyadic64(v, shift)));
            let full = points.map(|p| p.map(spatial::dyadic64));
            for ring in [0..5, 5..8] {
                for a in 0..points.len() {
                    for b in 0..points.len() {
                        let midpoint =
                            |p: &[[BigInt; 2]]| std::array::from_fn(|k| &p[a][k] + &p[b][k]);
                        assert_eq!(
                            midpoint_in(&unit, &ring, &midpoint(&unit)),
                            midpoint_in(&full, &ring, &midpoint(&full))
                        );
                    }
                }
            }
        }
    }
}
