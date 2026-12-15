use super::{ObjMesh, Rat, rat};
use num_bigint::BigInt;
use num_traits::{Signed, Zero};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const MAX_TRIANGLES: usize = 1_000;
const MAX_PAIRS: usize = 499_500;
const MAX_EXACT_CANDIDATES: usize = 100_000;
const SAMPLE_LIMIT: usize = 8;
const EDGES: [(usize, usize); 3] = [(0, 1), (1, 2), (2, 0)];

type Point = [BigInt; 3];
type Projected = [Rat; 2];

fn sub(a: &Point, b: &Point) -> Point {
    std::array::from_fn(|i| &a[i] - &b[i])
}

fn cross(a: &Point, b: &Point) -> Point {
    [
        &a[1] * &b[2] - &a[2] * &b[1],
        &a[2] * &b[0] - &a[0] * &b[2],
        &a[0] * &b[1] - &a[1] * &b[0],
    ]
}

fn dot(a: &Point, b: &Point) -> BigInt {
    (0..3).map(|i| &a[i] * &b[i]).sum()
}

fn orient(a: &Projected, b: &Projected, p: &Projected) -> Rat {
    (&b[0] - &a[0]) * (&p[1] - &a[1]) - (&b[1] - &a[1]) * (&p[0] - &a[0])
}

fn integer_positions(mesh: &ObjMesh) -> BTreeMap<usize, Point> {
    // All binary64 coordinates are dyadic, so the largest denominator is a
    // common denominator even when a vertex has subnormal coordinates.
    let used: BTreeSet<_> = mesh.triangles.iter().flatten().copied().collect();
    let ratios: Vec<_> = used
        .into_iter()
        .map(|i| (i, mesh.positions[i].map(rat)))
        .collect();
    let denominator = ratios
        .iter()
        .flat_map(|(_, xyz)| xyz.iter().map(Rat::denom))
        .max()
        .expect("at least one triangle");
    ratios
        .iter()
        .map(|(i, xyz)| {
            (
                *i,
                std::array::from_fn(|axis| xyz[axis].numer() * (denominator / xyz[axis].denom())),
            )
        })
        .collect()
}

fn section_interval(points: [&Point; 3], distances: &Point, axis: usize) -> Option<(Rat, Rat)> {
    let mut values = Vec::new();
    for i in 0..3 {
        if distances[i].is_zero() {
            values.push(Rat::from_integer(points[i][axis].clone()));
        }
    }
    for (i, j) in EDGES {
        let (di, dj) = (&distances[i], &distances[j]);
        if (di.is_negative() && dj.is_positive()) || (dj.is_negative() && di.is_positive()) {
            values.push(Rat::new(
                &points[i][axis] * dj - &points[j][axis] * di,
                dj - di,
            ));
        }
    }
    Some((values.iter().min()?.clone(), values.into_iter().max()?))
}

fn coplanar_intersection(a: [Projected; 3], b: [Projected; 3]) -> Vec<Projected> {
    let positive_winding = orient(&b[0], &b[1], &b[2]).is_positive();
    let mut polygon = Vec::from(a);
    for (i, j) in EDGES {
        let Some(mut previous) = polygon.last() else {
            break;
        };
        let side = |point: &Projected| {
            let value = orient(&b[i], &b[j], point);
            if positive_winding { value } else { -value }
        };
        let mut previous_side = side(previous);
        let mut clipped = Vec::new();
        for current in &polygon {
            let current_side = side(current);
            if previous_side.is_negative() != current_side.is_negative() {
                let t = &previous_side / (&previous_side - &current_side);
                clipped.push(std::array::from_fn(|axis| {
                    &previous[axis] + &t * (&current[axis] - &previous[axis])
                }));
            }
            if !current_side.is_negative() {
                clipped.push(current.clone());
            }
            previous = current;
            previous_side = current_side;
        }
        clipped.dedup();
        if clipped.len() > 1 && clipped.first() == clipped.last() {
            clipped.pop();
        }
        polygon = clipped;
    }
    polygon
}

fn on_segment(point: &Projected, a: &Projected, b: &Projected) -> bool {
    orient(a, b, point).is_zero()
        && (0..2).all(|axis| {
            let (p, x, y) = (&point[axis], &a[axis], &b[axis]);
            x.min(y) <= p && p <= x.max(y)
        })
}

fn largest_axis(point: &Point) -> usize {
    let mut largest = 0;
    for axis in 1..3 {
        if point[axis].magnitude() > point[largest].magnitude() {
            largest = axis;
        }
    }
    largest
}

fn coplanar_contact(
    a: [&Point; 3],
    b: [&Point; 3],
    normal: &Point,
    common: &[&Point],
) -> Option<&'static str> {
    let drop = largest_axis(normal);
    let axes: Vec<_> = (0..3).filter(|&i| i != drop).collect();
    let project =
        |point: &Point| std::array::from_fn(|i| Rat::from_integer(point[axes[i]].clone()));
    let polygon = coplanar_intersection(a.map(project), b.map(project));
    let first = polygon.first()?;
    if polygon.len() > 2
        && polygon[2..]
            .iter()
            .any(|p| !orient(first, &polygon[1], p).is_zero())
    {
        return Some("coplanar_area_overlap");
    }
    match common {
        [a] if polygon.iter().all(|point| point == &project(a)) => return None,
        [a, b] => {
            let (a, b) = (project(a), project(b));
            if polygon.iter().all(|point| on_segment(point, &a, &b)) {
                return None;
            }
        }
        _ => {}
    }
    if polygon[1..].iter().any(|p| p != first) {
        Some("improper_segment_contact")
    } else {
        Some("improper_point_contact")
    }
}

fn strict_side(distances: &Point) -> bool {
    distances.iter().all(BigInt::is_positive) || distances.iter().all(BigInt::is_negative)
}

fn contact(
    a: [&Point; 3],
    b: [&Point; 3],
    normal_a: &Point,
    normal_b: &Point,
    common: &[&Point],
) -> Option<&'static str> {
    let distances_b = b.map(|point| dot(normal_a, &sub(point, a[0])));
    if strict_side(&distances_b) {
        return None;
    }
    if distances_b.iter().all(BigInt::is_zero) {
        return coplanar_contact(a, b, normal_a, common);
    }
    let distances_a = a.map(|point| dot(normal_b, &sub(point, b[0])));
    if strict_side(&distances_a) {
        return None;
    }

    // Parallel distinct planes were rejected by the strict-sided tests.
    let axis = largest_axis(&cross(normal_a, normal_b));
    let (a_lo, a_hi) = section_interval(a, &distances_a, axis)?;
    let (b_lo, b_hi) = section_interval(b, &distances_b, axis)?;
    let (low, high) = (a_lo.max(b_lo), a_hi.min(b_hi));
    if low > high {
        return None;
    }
    match common {
        [point] if low == high && low == Rat::from_integer(point[axis].clone()) => return None,
        [p, q] => {
            let p = Rat::from_integer(p[axis].clone());
            let q = Rat::from_integer(q[axis].clone());
            if (&p).min(&q) <= &low && &high <= (&p).max(&q) {
                return None;
            }
        }
        _ => {}
    }
    if low < high {
        Some("improper_segment_contact")
    } else {
        Some("improper_point_contact")
    }
}

fn triangle_bounds(mesh: &ObjMesh, triangle: [usize; 3]) -> ([f64; 3], [f64; 3]) {
    let [a, b, c] = triangle.map(|i| mesh.positions[i]);
    (
        std::array::from_fn(|axis| a[axis].min(b[axis]).min(c[axis])),
        std::array::from_fn(|axis| a[axis].max(b[axis]).max(c[axis])),
    )
}

/// Audit exact triangle contact in a parsed OBJ. A common indexed vertex or
/// edge may be shared, while coincident triangle interiors always fail.
pub fn check_self_intersections(mesh: &ObjMesh) -> Result<Value, String> {
    mesh.validate()?;
    let triangle_count = mesh.triangles.len();
    if !(1..=MAX_TRIANGLES).contains(&triangle_count) {
        return Err(format!(
            "Triangle contact audit requires 1 to {MAX_TRIANGLES} triangles"
        ));
    }
    let pair_count = triangle_count * (triangle_count - 1) / 2;
    if pair_count > MAX_PAIRS {
        return Err(format!(
            "Triangle contact audit exceeds {MAX_PAIRS} pair tests"
        ));
    }

    let exact = integer_positions(mesh);
    let points: Vec<_> = mesh
        .triangles
        .iter()
        .map(|triangle| triangle.map(|i| &exact[&i]))
        .collect();
    let mut normals = Vec::with_capacity(triangle_count);
    for (face, &[a, b, c]) in points.iter().enumerate() {
        let normal = cross(&sub(b, a), &sub(c, a));
        if normal.iter().all(BigInt::is_zero) {
            return Err(format!(
                "Triangle contact audit rejects zero-area face {}",
                face + 1
            ));
        }
        normals.push(normal);
    }

    // Finite floats order exactly as their represented coordinates.
    let bounds: Vec<_> = mesh
        .triangles
        .iter()
        .map(|&t| triangle_bounds(mesh, t))
        .collect();
    let mut candidates = Vec::new();
    for (i, (lower_a, upper_a)) in bounds.iter().enumerate() {
        for (j, (lower_b, upper_b)) in bounds.iter().enumerate().skip(i + 1) {
            if (0..3).all(|axis| lower_a[axis] <= upper_b[axis] && lower_b[axis] <= upper_a[axis]) {
                candidates.push((i, j));
                if candidates.len() > MAX_EXACT_CANDIDATES {
                    return Err(format!(
                        "Triangle contact audit exceeds {MAX_EXACT_CANDIDATES} exact candidates"
                    ));
                }
            }
        }
    }

    let mut issues: BTreeMap<&str, (usize, Vec<[usize; 2]>)> = BTreeMap::new();
    let mut issue_count = 0;
    for &(i, j) in &candidates {
        let common: Vec<_> = mesh.triangles[i]
            .iter()
            .filter(|vertex| mesh.triangles[j].contains(vertex))
            .map(|vertex| &exact[vertex])
            .collect();
        if let Some(code) = contact(points[i], points[j], &normals[i], &normals[j], &common) {
            issue_count += 1;
            let (count, samples) = issues.entry(code).or_default();
            *count += 1;
            if samples.len() < SAMPLE_LIMIT {
                samples.push([i + 1, j + 1]);
            }
        }
    }
    let issues: Vec<_> = issues
        .into_iter()
        .map(|(code, (count, samples))| json!({"code": code, "count": count, "samples": samples}))
        .collect();
    Ok(json!({
        "ok": issue_count == 0,
        "scope": "exported_obj_triangles",
        "triangle_count": triangle_count,
        "tested_pairs": candidates.len(),
        "issue_count": issue_count,
        "issues": issues,
    }))
}
