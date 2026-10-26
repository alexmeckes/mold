//! Rational arrangement for square-kernel offsets of orthogonal profiles.
use super::*;
use num_rational::BigRational as R;
use num_traits::{Signed, ToPrimitive, Zero};
type Q = [R; 2];
fn exact(v: f64) -> R {
    R::from_float(v).unwrap()
}
fn contains(p: &Q, ring: &[Q]) -> bool {
    let mut result = false;
    for i in 0..ring.len() {
        let a = &ring[i];
        let b = &ring[(i + 1) % ring.len()];
        // Only vertical edges cross a horizontal ray in an orthogonal ring.
        if (a[1] > p[1]) != (b[1] > p[1]) && a[0] > p[0] {
            result = !result;
        }
    }
    result
}
fn membership(p: &Q, d: &R, rings: &[Vec<Q>]) -> bool {
    let filled = contains(p, &rings[0]) && !rings[1..].iter().any(|r| contains(p, r));
    let mut distance: Option<R> = None;
    for ring in rings {
        for i in 0..ring.len() {
            let a = &ring[i];
            let b = &ring[(i + 1) % ring.len()];
            let delta = std::array::from_fn::<_, 2, _>(|axis| {
                let lo = a[axis].clone().min(b[axis].clone());
                let hi = a[axis].clone().max(b[axis].clone());
                (lo - &p[axis]).max(&p[axis] - hi).max(R::zero())
            });
            let candidate = delta[0].clone().max(delta[1].clone());
            distance = Some(distance.map_or(candidate.clone(), |v| v.min(candidate)));
        }
    }
    if d >= &R::zero() {
        filled || distance.unwrap() < *d
    } else {
        filled && distance.unwrap() > -d
    }
}
pub(super) fn grid_regions(
    rings: &[Ring],
    inner: Option<f64>,
    outer: f64,
) -> Result<Vec<Ring>, ModelError> {
    let rings = rings
        .iter()
        .map(|r| r.iter().map(|p| p.map(exact)).collect::<Vec<_>>())
        .collect::<Vec<_>>();
    let inner = inner.map(exact);
    let outer = exact(outer);
    let mut axes: [Vec<R>; 2] = [vec![], vec![]];
    for ring in &rings {
        for p in ring {
            for axis in 0..2 {
                for d in inner.iter().chain([&outer]) {
                    axes[axis].extend([&p[axis] - d.abs(), p[axis].clone(), &p[axis] + d.abs()]);
                }
            }
        }
    }
    for axis in &mut axes {
        axis.sort();
        axis.dedup();
    }
    let nx = axes[0].len();
    let ny = axes[1].len();
    if nx * ny > 16384 {
        return Err(unsupported("offset grid exceeds 16384 cells"));
    }
    let two = R::from_integer(2.into());
    let mut cells = BTreeSet::new();
    for x in 0..nx - 1 {
        for y in 0..ny - 1 {
            let p = [
                (&axes[0][x] + &axes[0][x + 1]) / &two,
                (&axes[1][y] + &axes[1][y + 1]) / &two,
            ];
            if membership(&p, &outer, &rings)
                && inner.as_ref().is_none_or(|d| !membership(&p, d, &rings))
            {
                cells.insert((x, y));
            }
        }
    }
    let mut edges = BTreeMap::<(usize, usize), Vec<(usize, usize)>>::new();
    for &(x, y) in &cells {
        for (neighbor, a, b) in [
            ((x as isize, y as isize - 1), (x, y), (x + 1, y)),
            ((x as isize + 1, y as isize), (x + 1, y), (x + 1, y + 1)),
            ((x as isize, y as isize + 1), (x + 1, y + 1), (x, y + 1)),
            ((x as isize - 1, y as isize), (x, y + 1), (x, y)),
        ] {
            if neighbor.0 < 0
                || neighbor.1 < 0
                || !cells.contains(&(neighbor.0 as usize, neighbor.1 as usize))
            {
                edges.entry(a).or_default().push(b);
            }
        }
    }
    if edges.values().any(|v| v.len() != 1) {
        return Err(unsupported(
            "offset has point contact or ambiguous component junction",
        ));
    }
    let mut result = vec![];
    while let Some((&start, _)) = edges.first_key_value() {
        let mut indices = vec![];
        let mut at = start;
        loop {
            indices.push(at);
            at = edges
                .remove(&at)
                .ok_or_else(|| unsupported("offset boundary is open"))?[0];
            if at == start {
                break;
            }
        }
        loop {
            let n = indices.len();
            let remove = (0..n).find(|&i| {
                let a = indices[(i + n - 1) % n];
                let b = indices[i];
                let c = indices[(i + 1) % n];
                (a.0 == b.0 && b.0 == c.0) || (a.1 == b.1 && b.1 == c.1)
            });
            if let Some(i) = remove {
                indices.remove(i);
            } else {
                break;
            }
        }
        if !(3..=64).contains(&indices.len()) {
            return Err(unsupported("offset component exceeds ring corner budget"));
        }
        let mut ring = vec![];
        for &(x, y) in &indices {
            let p = [
                axes[0][x]
                    .to_f64()
                    .ok_or_else(|| unsupported("offset coordinate exceeds f64"))?,
                axes[1][y]
                    .to_f64()
                    .ok_or_else(|| unsupported("offset coordinate exceeds f64"))?,
            ];
            ring.push(p);
        }
        // A surviving exact edge must survive f64 reconstruction distinctly.
        for i in 0..indices.len() {
            if ring[i] == ring[(i + 1) % ring.len()] {
                return Err(unsupported("surviving offset edge is unrepresentable"));
            }
        }
        result.push(ring);
    }
    Ok(result)
}
