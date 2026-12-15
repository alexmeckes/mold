use std::collections::{BTreeMap, BTreeSet};

use num_traits::{Signed, ToPrimitive, Zero};
use serde_json::{Map, Value, json};

use super::{ObjMesh, Rat, check_obj, fsum, hypot, rat};

pub(super) const MAX_ABS_COORDINATE: f64 = 1e30;
pub(super) const MAX_VERTICES: usize = 256;
pub(super) const MAX_FACES: usize = 256;
pub(super) const MAX_CORNERS: usize = 1024;
pub(super) const MAX_TRIANGLES: usize = 2048;

pub(super) type Point2 = [Rat; 2];

pub(super) fn options<'a>(
    value: &'a Value,
    required: &[&str],
    optional: &[&str],
) -> Result<&'a Map<String, Value>, String> {
    let fields = value
        .as_object()
        .ok_or("checker options must be an object")?;
    for key in required {
        if !fields.contains_key(*key) {
            return Err(format!("missing checker option {key}"));
        }
    }
    for key in fields.keys() {
        if !required.contains(&key.as_str()) && !optional.contains(&key.as_str()) {
            return Err(format!("unknown checker option {key}"));
        }
    }
    Ok(fields)
}

pub(super) fn bounded_number(value: &Value) -> Option<f64> {
    super::bounded_number(value).filter(|v| v.abs() <= MAX_ABS_COORDINATE)
}

pub(super) fn coordinates<const N: usize>(value: &Value) -> Option<[f64; N]> {
    let points = value.as_array()?;
    if points.len() != N {
        return None;
    }
    let mut result = [0.0; N];
    for (out, value) in result.iter_mut().zip(points) {
        *out = bounded_number(value)?;
    }
    Some(result)
}

pub(super) fn edges<T>(points: &[T]) -> impl Iterator<Item = (&T, &T)> {
    points.iter().zip(points.iter().cycle().skip(1))
}

pub(super) fn orient(a: &Point2, b: &Point2, c: &Point2) -> Rat {
    (&b[0] - &a[0]) * (&c[1] - &a[1]) - (&b[1] - &a[1]) * (&c[0] - &a[0])
}

pub(super) fn sign(value: &Rat) -> i8 {
    if value.is_positive() {
        1
    } else if value.is_negative() {
        -1
    } else {
        0
    }
}

pub(super) fn on(a: &Point2, b: &Point2, p: &Point2) -> bool {
    orient(a, b, p).is_zero()
        && (0..2).all(|i| {
            let (lo, hi) = (&a[i], &b[i]);
            lo.min(hi) <= &p[i] && &p[i] <= lo.max(hi)
        })
}

pub(super) fn intersect(a: &Point2, b: &Point2, c: &Point2, d: &Point2) -> bool {
    (sign(&orient(a, b, c)) * sign(&orient(a, b, d)) < 0
        && sign(&orient(c, d, a)) * sign(&orient(c, d, b)) < 0)
        || on(a, b, c)
        || on(a, b, d)
        || on(c, d, a)
        || on(c, d, b)
}

pub(super) fn transverse(drop: usize) -> [usize; 2] {
    [[1, 2], [0, 2], [0, 1]][drop]
}

pub(super) fn project(point: [f64; 3], drop: usize) -> Point2 {
    transverse(drop).map(|axis| rat(point[axis]))
}

pub(super) fn simple(points: &[Point2]) -> bool {
    let n = points.len();
    for i in 0..n {
        let next = (i + 1) % n;
        if points[i] == points[next]
            || orient(&points[(i + n - 1) % n], &points[i], &points[next]).is_zero()
        {
            return false;
        }
        for j in i + 2..n {
            if (i != 0 || j != n - 1)
                && intersect(&points[i], &points[next], &points[j], &points[(j + 1) % n])
            {
                return false;
            }
        }
    }
    true
}

pub(super) fn area2(points: &[Point2]) -> Rat {
    edges(points)
        .map(|(a, b)| &a[0] * &b[1] - &a[1] * &b[0])
        .sum()
}

pub(super) fn dominant(values: [f64; 3]) -> usize {
    let mut axis = 0;
    for i in 1..3 {
        if values[i].abs() > values[axis].abs() {
            axis = i;
        }
    }
    axis
}

pub(super) fn frame(points: &[[f64; 3]], tolerance: f64) -> Result<(usize, i8), String> {
    let origin = points[0].map(rat);
    let relative: Vec<[Rat; 3]> = points
        .iter()
        .map(|p| std::array::from_fn(|i| rat(p[i]) - &origin[i]))
        .collect();
    let normal: [Rat; 3] = std::array::from_fn(|i| {
        let j = (i + 1) % 3;
        let k = (i + 2) % 3;
        edges(&relative)
            .map(|(a, b)| &a[j] * &b[k] - &a[k] * &b[j])
            .sum()
    });
    let mut drop = 0;
    for i in 1..3 {
        if normal[i].abs() > normal[drop].abs() {
            drop = i;
        }
    }
    let scale = normal[drop].abs();
    if scale.is_zero() {
        return Err("degenerate polygon".into());
    }
    let scaled = normal.map(|x| (x / &scale).to_f64().unwrap());
    let length = hypot(scaled);
    let unit = scaled.map(|x| x / length);
    if relative
        .iter()
        .any(|p| fsum((0..3).map(|i| p[i].to_f64().unwrap() * unit[i])).abs() > tolerance)
    {
        return Err("nonplanar polygon beyond tolerance".into());
    }
    let projected: Vec<_> = points.iter().map(|&p| project(p, drop)).collect();
    if !simple(&projected) {
        return Err("non-simple or degenerate polygon".into());
    }
    Ok((drop, sign(&area2(&projected))))
}

pub(super) fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    hypot(std::array::from_fn::<_, 3, _>(|i| a[i] - b[i]))
}

pub(super) fn mapping(
    actual: &[[f64; 3]],
    expected: &[[f64; 3]],
    tolerance: f64,
    coordinate_bound: Option<f64>,
) -> Result<(Vec<usize>, Vec<[f64; 3]>), &'static str> {
    let mut mapping = Vec::with_capacity(actual.len());
    let mut represented = vec![[0.0; 3]; expected.len()];
    let mut matched = BTreeSet::new();
    for &point in actual {
        if coordinate_bound.is_some_and(|bound| point.iter().any(|x| x.abs() > bound)) {
            return Err("represented_coordinate_bound_exceeded");
        }
        let mut matches = expected
            .iter()
            .enumerate()
            .filter(|(_, target)| distance(point, **target) <= tolerance);
        let Some((index, _)) = matches.next() else {
            return Err("ambiguous_or_missing_vertex_match");
        };
        if matches.next().is_some() {
            return Err("ambiguous_or_missing_vertex_match");
        }
        mapping.push(index);
        represented[index] = point;
        matched.insert(index);
    }
    if matched.len() != expected.len() {
        return Err("vertex_correspondence_not_bijective");
    }
    Ok((mapping, represented))
}

pub(super) fn coverage(
    triangles: &[[usize; 3]],
    boundary: impl IntoIterator<Item = (usize, usize)>,
) -> bool {
    let mut boundary_set = BTreeSet::new();
    if boundary.into_iter().any(|edge| !boundary_set.insert(edge)) {
        return false;
    }
    let mut uses = BTreeMap::new();
    for triangle in triangles {
        for (&a, &b) in edges(triangle) {
            *uses.entry((a, b)).or_insert(0) += 1;
        }
    }
    let count = |a, b| uses.get(&(a, b)).copied().unwrap_or(0);
    boundary_set
        .iter()
        .all(|&(a, b)| count(a, b) == 1 && count(b, a) == 0)
        && uses.keys().all(|&(a, b)| {
            boundary_set.contains(&(a, b))
                || boundary_set.contains(&(b, a))
                || (count(a, b) == 1 && count(b, a) == 1)
        })
}

pub fn check_panels(mesh: &ObjMesh, input: &Value) -> Result<Value, String> {
    let fields = options(input, &["vertices", "faces", "tolerance"], &[])?;
    let tolerance = bounded_number(&fields["tolerance"])
        .filter(|t| *t >= 0.0)
        .ok_or("tolerance must be finite, nonnegative and <= 1e30")?;
    let vertices = fields["vertices"]
        .as_array()
        .filter(|v| (3..=MAX_VERTICES).contains(&v.len()))
        .ok_or("require 3 to 256 cage vertices")?
        .iter()
        .map(coordinates)
        .collect::<Option<Vec<_>>>()
        .ok_or("require finite XYZ coordinates with abs <= 1e30")?;
    let faces = fields["faces"]
        .as_array()
        .filter(|v| (1..=MAX_FACES).contains(&v.len()))
        .ok_or("require 1 to 256 cage faces")?;
    let faces = faces
        .iter()
        .map(|f| f.as_array().filter(|f| (3..=64).contains(&f.len())))
        .collect::<Option<Vec<_>>>()
        .filter(|fs| fs.iter().map(|f| f.len()).sum::<usize>() <= MAX_CORNERS)
        .ok_or("require 3 to 64 corners per face and <= 1024 total")?;
    let faces: Vec<Vec<usize>> = faces
        .iter()
        .map(|f| {
            let face: Vec<_> = f
                .iter()
                .map(|i| {
                    i.as_u64()
                        .and_then(|i| usize::try_from(i).ok())
                        .filter(|&i| i < vertices.len())
                        .ok_or("face indices must be distinct, in-range integers")
                })
                .collect::<Result<_, _>>()?;
            if face.iter().collect::<BTreeSet<_>>().len() != face.len() {
                return Err("face indices must be distinct, in-range integers");
            }
            Ok(face)
        })
        .collect::<Result<_, _>>()?;
    check_cage(mesh, &vertices, &faces, tolerance)
}

pub(super) fn check_cage(
    mesh: &ObjMesh,
    vertices: &[[f64; 3]],
    faces: &[Vec<usize>],
    tolerance: f64,
) -> Result<Value, String> {
    if faces.iter().flatten().collect::<BTreeSet<_>>().len() != vertices.len() {
        return Err("cage contains unused vertices".into());
    }
    let frames: Vec<_> = faces
        .iter()
        .map(|f| {
            frame(
                &f.iter().map(|&i| vertices[i]).collect::<Vec<_>>(),
                tolerance,
            )
        })
        .collect::<Result<_, _>>()?;
    mesh.validate()?;
    let fail = |code| Ok(json!({"ok":false,"issues":[code],"tolerance":tolerance}));
    if mesh.positions.len() != vertices.len() {
        return fail("vertex_count_mismatch");
    }
    if mesh.triangles.len() > MAX_TRIANGLES {
        return fail("triangle_budget_exceeded");
    }
    let (mapping, represented) = match mapping(&mesh.positions, vertices, tolerance, None) {
        Ok(mapping) => mapping,
        Err(code) => return fail(code),
    };
    let mut groups = vec![Vec::new(); faces.len()];
    for triangle in &mesh.triangles {
        let mapped = triangle.map(|i| mapping[i]);
        let mut candidates = faces
            .iter()
            .enumerate()
            .filter(|(_, f)| mapped.iter().all(|i| f.contains(i)));
        let Some((index, _)) = candidates.next() else {
            return fail("ambiguous_or_unassigned_triangle");
        };
        if candidates.next().is_some() {
            return fail("ambiguous_or_unassigned_triangle");
        }
        groups[index].push(mapped);
    }
    let mut issues = Vec::new();
    for (index, ((face, (drop, expected_sign)), triangles)) in
        faces.iter().zip(frames).zip(groups).enumerate()
    {
        let actual: Vec<_> = face.iter().map(|&i| represented[i]).collect();
        if frame(&actual, tolerance).is_err() {
            issues.push(json!({"face":index,"code":"invalid_represented_polygon"}));
            continue;
        }
        let actual2: Vec<_> = actual.iter().map(|&p| project(p, drop)).collect();
        if !simple(&actual2) {
            issues.push(json!({"face":index,"code":"invalid_represented_projection"}));
            continue;
        }
        let valid = triangles.len() == face.len() - 2
            && triangles.iter().all(|triangle| {
                let [a, b, c] = triangle.map(|i| project(vertices[i], drop));
                let [x, y, z] = triangle.map(|i| project(represented[i], drop));
                sign(&orient(&a, &b, &c)) == expected_sign
                    && sign(&orient(&x, &y, &z)) == expected_sign
            })
            && coverage(&triangles, edges(face).map(|(&a, &b)| (a, b)));
        if !valid {
            issues.push(json!({"face":index,"code":"panel_orientation_or_coverage"}));
        }
    }
    let topology = check_obj(mesh, None)?;
    Ok(json!({"ok":issues.is_empty() && topology["ok"] == true,
        "tolerance":tolerance, "counts":{"vertices":vertices.len(),"faces":faces.len(),"triangles":mesh.triangles.len()},
        "issues":issues,"obj":topology}))
}
