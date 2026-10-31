//! Cut-only triangulation in the canonical rational ring domain. No rounded
//! projection participates in loop, bridge, ear or coverage predicates.
use super::*;
use std::ops::Range;
type P = [R; 2];
fn turn(a: &P, b: &P, c: &P, budget: &mut Budget) -> Result<R, ModelError> {
    budget.tick()?;
    Ok((&b[0] - &a[0]) * (&c[1] - &a[1]) - (&b[1] - &a[1]) * (&c[0] - &a[0]))
}
fn pairs(range: &Range<usize>) -> impl Iterator<Item = (usize, usize)> + '_ {
    range.clone().map(|i| {
        (
            i,
            if i + 1 == range.end {
                range.start
            } else {
                i + 1
            },
        )
    })
}
fn on(a: &P, b: &P, q: &P, budget: &mut Budget) -> Result<bool, ModelError> {
    Ok(turn(a, b, q, budget)?.is_zero()
        && (0..2).all(|k| {
            q[k] >= a[k].clone().min(b[k].clone()) && q[k] <= a[k].clone().max(b[k].clone())
        }))
}
fn intersects(a: &P, b: &P, c: &P, d: &P, budget: &mut Budget) -> Result<bool, ModelError> {
    let x = turn(a, b, c, budget)?;
    let y = turn(a, b, d, budget)?;
    let z = turn(c, d, a, budget)?;
    let w = turn(c, d, b, budget)?;
    Ok((x.is_positive() != y.is_positive()
        && !x.is_zero()
        && !y.is_zero()
        && z.is_positive() != w.is_positive()
        && !z.is_zero()
        && !w.is_zero())
        || on(a, b, c, budget)?
        || on(a, b, d, budget)?
        || on(c, d, a, budget)?
        || on(c, d, b, budget)?)
}
fn inside(p: &[P], range: &Range<usize>, q: &P, budget: &mut Budget) -> Result<bool, ModelError> {
    let mut winding = 0i32;
    for (i, j) in pairs(range) {
        let (a, b) = (&p[i], &p[j]);
        if on(a, b, q, budget)? {
            return Ok(false);
        }
        if a[1] <= q[1] && b[1] > q[1] && turn(a, b, q, budget)?.is_positive() {
            winding += 1;
        }
        if a[1] > q[1] && b[1] <= q[1] && turn(a, b, q, budget)?.is_negative() {
            winding -= 1;
        }
    }
    Ok(winding != 0)
}
fn domain(
    p: &[P],
    ranges: &[Range<usize>],
    q: &P,
    budget: &mut Budget,
) -> Result<bool, ModelError> {
    if !inside(p, &ranges[0], q, budget)? {
        return Ok(false);
    }
    for r in &ranges[1..] {
        for (i, j) in pairs(r) {
            if on(&p[i], &p[j], q, budget)? {
                return Ok(false);
            }
        }
        if inside(p, r, q, budget)? {
            return Ok(false);
        }
    }
    Ok(true)
}
fn area(p: &[P], range: &Range<usize>, budget: &mut Budget) -> Result<R, ModelError> {
    let mut sum = R::zero();
    for (i, j) in pairs(range) {
        budget.tick()?;
        sum += &p[i][0] * &p[j][1] - &p[i][1] * &p[j][0];
    }
    Ok(sum)
}
fn check(p: &[P], ranges: &[Range<usize>], budget: &mut Budget) -> Result<(), ModelError> {
    if ranges.is_empty() || ranges.len() > 17 || p.len() > MAX_CORNERS {
        return Err(unsupported(
            "precise cut rational profile exceeds ring/corner budget",
        ));
    }
    if ranges[0].start != 0
        || ranges.last().unwrap().end != p.len()
        || ranges.iter().any(|r| r.start >= r.end || r.end > p.len())
        || ranges.windows(2).any(|w| w[0].end != w[1].start)
    {
        return Err(invalid(
            "precise cut rational ranges do not cover the original corners",
        ));
    }
    for (i, r) in ranges.iter().enumerate() {
        if !(3..=128).contains(&r.len()) {
            return Err(unsupported(
                "precise cut rational rings require 3..128 corners",
            ));
        }
        let a = area(p, r, budget)?;
        if a.is_zero() || (i == 0) != a.is_positive() {
            return Err(unsupported(
                "precise cut rational ring has invalid winding or zero area",
            ));
        }
        for (a, b) in pairs(r) {
            if p[a] == p[b] {
                return Err(unsupported(
                    "precise cut rational ring has a zero-length boundary segment",
                ));
            }
            for (c, d) in pairs(r) {
                budget.tick()?;
                if c <= a || c == b || d == a {
                    continue;
                }
                if intersects(&p[a], &p[b], &p[c], &p[d], budget)? {
                    return Err(unsupported(
                        "precise cut rational ring crosses or touches itself",
                    ));
                }
            }
        }
        if i == 0 {
            continue;
        }
        if !inside(p, &ranges[0], &p[r.start], budget)? {
            return Err(unsupported(
                "precise cut rational hole is not strictly inside its outer ring",
            ));
        }
        for (j, other) in ranges[..i].iter().enumerate() {
            for (a, b) in pairs(r) {
                for (c, d) in pairs(other) {
                    budget.tick()?;
                    if intersects(&p[a], &p[b], &p[c], &p[d], budget)? {
                        return Err(unsupported("precise cut rational rings cross or touch"));
                    }
                }
            }
            if j > 0
                && (inside(p, other, &p[r.start], budget)?
                    || inside(p, r, &p[other.start], budget)?)
            {
                return Err(unsupported("precise cut rational holes overlap or nest"));
            }
        }
    }
    Ok(())
}
fn sector(
    p: &[P],
    polygon: &[usize],
    k: usize,
    target: usize,
    budget: &mut Budget,
) -> Result<bool, ModelError> {
    let (a, b, c, q) = (
        &p[polygon[(k + polygon.len() - 1) % polygon.len()]],
        &p[polygon[k]],
        &p[polygon[(k + 1) % polygon.len()]],
        &p[target],
    );
    let incoming = turn(a, b, q, budget)?.is_positive();
    let outgoing = turn(b, c, q, budget)?.is_positive();
    Ok(if turn(a, b, c, budget)?.is_positive() {
        incoming && outgoing
    } else {
        incoming || outgoing
    })
}
fn visible(
    p: &[P],
    ranges: &[Range<usize>],
    polygon: &[usize],
    a: usize,
    b: usize,
    budget: &mut Budget,
) -> Result<bool, ModelError> {
    if p[a] == p[b] {
        return Ok(false);
    }
    for r in ranges {
        for (i, j) in pairs(r) {
            budget.tick()?;
            if [i, j].contains(&a) || [i, j].contains(&b) {
                continue;
            }
            if intersects(&p[a], &p[b], &p[i], &p[j], budget)? {
                return Ok(false);
            }
        }
    }
    for k in 0..polygon.len() {
        budget.tick()?;
        let (i, j) = (polygon[k], polygon[(k + 1) % polygon.len()]);
        if [i, j].contains(&a) || [i, j].contains(&b) {
            continue;
        }
        if intersects(&p[a], &p[b], &p[i], &p[j], budget)? {
            return Ok(false);
        }
    }
    let q = std::array::from_fn(|k| (&p[a][k] + &p[b][k]) / r(2.));
    domain(p, ranges, &q, budget)
}
fn quality(corners: &[Corner], t: [usize; 3], budget: &mut Budget) -> Result<R, ModelError> {
    budget.tick()?;
    let p = t.map(|i| &corners[i].p);
    let edges = (0..3)
        .map(|i| {
            let e = esub(p[(i + 1) % 3], p[i]);
            edot(&e, &e)
        })
        .collect::<Vec<_>>();
    let longest = edges.iter().max().unwrap();
    if longest.is_zero() {
        return Ok(R::zero());
    }
    let n = ecross(&esub(p[1], p[0]), &esub(p[2], p[0]));
    Ok(edges
        .iter()
        .min()
        .unwrap()
        .clone()
        .min(edot(&n, &n) / longest))
}
pub(super) fn triangulate(
    corners: &[Corner],
    ranges: &[Range<usize>],
    normal: &Point,
    budget: &mut Budget,
) -> Result<Vec<[usize; 3]>, ModelError> {
    let ax = axes(normal);
    let p = corners
        .iter()
        .map(|c| [c.p[ax[0]].clone(), c.p[ax[1]].clone()])
        .collect::<Vec<_>>();
    check(&p, ranges, budget)?;
    let mut polygon = ranges[0].clone().collect::<Vec<_>>();
    let mut holes = ranges[1..]
        .iter()
        .map(|range| {
            let left = range.clone().min_by(|&a, &b| p[a].cmp(&p[b])).unwrap();
            (range.clone(), left)
        })
        .collect::<Vec<_>>();
    holes.sort_by(|a, b| p[a.1].cmp(&p[b.1]));
    for (range, left) in holes {
        let mut candidate = None;
        let mut best = None;
        for k in 0..polygon.len() {
            budget.tick()?;
            if !sector(&p, &polygon, k, left, budget)?
                || !visible(&p, ranges, &polygon, left, polygon[k], budget)?
            {
                continue;
            }
            let dist = (0..2)
                .map(|i| {
                    let d = &p[left][i] - &p[polygon[k]][i];
                    &d * &d
                })
                .sum::<R>();
            if best.as_ref().is_none_or(|old| dist < *old) {
                best = Some(dist);
                candidate = Some(k);
            }
        }
        let k = candidate.ok_or_else(|| {
            unsupported("precise cut rational hole has no visible bridge occurrence")
        })?;
        let outer = polygon[k];
        if polygon.len() + range.len() + 2 > MAX_CORNERS {
            return Err(unsupported(
                "precise cut rational bridge exceeds working-corner budget",
            ));
        }
        let mut joined = polygon[..=k].to_vec();
        for offset in 0..range.len() {
            joined.push(range.start + (left - range.start + offset) % range.len());
        }
        joined.push(left);
        joined.push(outer);
        joined.extend_from_slice(&polygon[k + 1..]);
        polygon = joined;
    }
    let mut result = vec![];
    while polygon.len() > 3 {
        budget.tick()?;
        let mut ear = None;
        let mut best = None;
        for k in 0..polygon.len() {
            budget.tick()?;
            let t = [
                polygon[(k + polygon.len() - 1) % polygon.len()],
                polygon[k],
                polygon[(k + 1) % polygon.len()],
            ];
            if !turn(&p[t[0]], &p[t[1]], &p[t[2]], budget)?.is_positive() {
                continue;
            }
            let mut blocked = false;
            for &i in &polygon {
                budget.tick()?;
                if t.iter().any(|&j| p[i] == p[j]) {
                    continue;
                }
                if turn(&p[t[0]], &p[t[1]], &p[i], budget)? >= R::zero()
                    && turn(&p[t[1]], &p[t[2]], &p[i], budget)? >= R::zero()
                    && turn(&p[t[2]], &p[t[0]], &p[i], budget)? >= R::zero()
                {
                    blocked = true;
                    break;
                }
            }
            if blocked {
                continue;
            }
            let mut score = quality(corners, t, budget)?;
            if polygon.len() == 4 {
                let last = polygon
                    .iter()
                    .enumerate()
                    .filter_map(|(i, &v)| (i != k).then_some(v))
                    .collect::<Vec<_>>();
                let q = [last[0], last[1], last[2]];
                if !turn(&p[q[0]], &p[q[1]], &p[q[2]], budget)?.is_positive() {
                    continue;
                }
                score = score.min(quality(corners, q, budget)?);
            }
            if best.as_ref().is_none_or(|old| score > *old) {
                best = Some(score);
                ear = Some((k, t));
            }
        }
        let (k, t) = ear.ok_or_else(|| {
            unsupported("precise cut rational triangulation has no positive unobstructed ear")
        })?;
        if result.len() >= MAX_POLYGONS {
            return Err(unsupported(
                "precise cut rational triangulation exceeds fragment budget",
            ));
        }
        result.push(t);
        polygon.remove(k);
    }
    if polygon.len() != 3 {
        return Err(invalid(
            "precise cut rational triangulation lost its final triangle",
        ));
    }
    if result.len() >= MAX_POLYGONS {
        return Err(unsupported(
            "precise cut rational triangulation exceeds fragment budget",
        ));
    }
    result.push([polygon[0], polygon[1], polygon[2]]);
    certify(&p, ranges, &result, budget)?;
    Ok(result)
}
fn certify(
    p: &[P],
    ranges: &[Range<usize>],
    triangles: &[[usize; 3]],
    budget: &mut Budget,
) -> Result<(), ModelError> {
    let mut expected = BTreeMap::new();
    let mut signed = R::zero();
    for r in ranges {
        signed += area(p, r, budget)?;
        for (a, b) in pairs(r) {
            expected.insert([a, b], 1usize);
        }
    }
    let mut directed = BTreeMap::<[usize; 2], usize>::new();
    let mut used = BTreeSet::new();
    let mut actual = R::zero();
    for &t in triangles {
        budget.tick()?;
        let a = turn(&p[t[0]], &p[t[1]], &p[t[2]], budget)?;
        if !a.is_positive() {
            return Err(unsupported(
                "precise cut rational triangle has nonpositive original-domain orientation",
            ));
        }
        actual += a;
        for i in 0..3 {
            *directed.entry([t[i], t[(i + 1) % 3]]).or_default() += 1;
            used.insert(t[i]);
        }
    }
    if actual != signed || used.len() != p.len() {
        return Err(unsupported(
            "precise cut rational triangulation differs from original area or omits a station",
        ));
    }
    for (&edge, &count) in &directed {
        budget.tick()?;
        if let Some(wanted) = expected.get(&edge) {
            if count != *wanted || directed.contains_key(&[edge[1], edge[0]]) {
                return Err(unsupported(
                    "precise cut rational boundary incidence differs from original rings",
                ));
            }
        } else if count != 1 || directed.get(&[edge[1], edge[0]]) != Some(&1) {
            return Err(unsupported(
                "precise cut rational interior edge lacks exactly two opposite owners",
            ));
        }
    }
    if expected.keys().any(|edge| directed.get(edge) != Some(&1)) {
        return Err(unsupported(
            "precise cut rational triangulation lost an original boundary segment",
        ));
    }
    Ok(())
}
