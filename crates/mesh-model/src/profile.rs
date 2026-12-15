//! Owned bounded planar profiles and deterministic hole-aware ear triangulation.
use super::*;
use num_bigint::BigInt;
use std::ops::Range;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub outer: ProfileShape,
    #[serde(default)]
    pub holes: Vec<ProfileHole>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProfileHole {
    pub name: String,
    pub shape: ProfileShape,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProfileShape {
    Superellipse {
        center: [f64; 2],
        width: f64,
        height: f64,
        exponent: f64,
        segments: u32,
    },
    RoundedRectangle {
        center: [f32; 2],
        size: [f32; 2],
        radius: f32,
        segments: u32,
    },
    Slot {
        center: [f32; 2],
        length: f32,
        width: f32,
        segments: u32,
    },
    RegularPolygon {
        center: [f32; 2],
        radius: f32,
        sides: u32,
        rotation_degrees: f32,
    },
    Rectangle {
        center: [f32; 2],
        size: [f32; 2],
    },
    Circle {
        center: [f32; 2],
        radius: f32,
        segments: u32,
    },
    Polygon {
        points: Vec<[f32; 2]>,
    },
}
pub(crate) fn sin_cos_degrees(degrees: f64) -> (f64, f64) {
    match degrees.rem_euclid(360.) {
        0. => (0., 1.),
        90. => (1., 0.),
        180. => (0., -1.),
        270. => (-1., 0.),
        _ => degrees.to_radians().sin_cos(),
    }
}
/// Sample a bounded axis-aligned superellipse in authored f64 coordinates.
/// Quarter reflection retains exact axis extrema and matching opposite stations.
pub fn sample_superellipse(
    center: [f64; 2],
    width: f64,
    height: f64,
    exponent: f64,
    segments: u32,
) -> Result<Vec<[f64; 2]>, ModelError> {
    if center
        .iter()
        .chain([&width, &height, &exponent])
        .any(|v| !v.is_finite())
        || width <= 0.
        || height <= 0.
        || !(2. ..=8.).contains(&exponent)
        || !(4..=64).contains(&segments)
        || !segments.is_multiple_of(4)
    {
        return Err(invalid(
            "superellipse requires finite positive width and height, exponent 2..8 and 4..64 segments divisible by four",
        ));
    }
    let quarters = segments / 4;
    let half = [width / 2., height / 2.];
    let quarter = (0..=quarters)
        .map(|i| {
            if i == 0 {
                [1., 0.]
            } else if i == quarters {
                [0., 1.]
            } else {
                let (sin, cos) =
                    (std::f64::consts::FRAC_PI_2 * f64::from(i) / f64::from(quarters)).sin_cos();
                [cos.powf(2. / exponent), sin.powf(2. / exponent)]
            }
        })
        .collect::<Vec<_>>();
    let mut out = Vec::with_capacity(segments as usize);
    for quadrant in 0..4 {
        for i in 0..quarters {
            let unit = if quadrant % 2 == 0 {
                quarter[i as usize]
            } else {
                quarter[(quarters - i) as usize]
            };
            let sign = [[1., 1.], [-1., 1.], [-1., -1.], [1., -1.]][quadrant];
            let offset: [f64; 2] = std::array::from_fn(|k| sign[k] * half[k] * unit[k]);
            let point = std::array::from_fn(|k| center[k] + offset[k]);
            if point.iter().any(|v| !v.is_finite()) {
                return Err(invalid(
                    "superellipse sampling produced nonfinite coordinates",
                ));
            }
            if (0..2).any(|k| ((point[k] - center[k]) - offset[k]).abs() > 2e-6 * half[k]) {
                return Err(unsupported(
                    "superellipse translation exceeds sampling precision",
                ));
            }
            out.push(point);
        }
    }
    // Translation or underflow may erase a requested physical dimension even in f64.
    if half.iter().any(|v| *v == 0.)
        || (0..2).any(|k| !(center[k] - half[k] < center[k] && center[k] < center[k] + half[k]))
        || (0..out.len()).any(|i| out[i] == out[(i + 1) % out.len()])
    {
        return Err(unsupported(
            "superellipse dimensions or stations are unresolved in f64",
        ));
    }
    Ok(out)
}
fn sampled(p: [f64; 2], radius: f64) -> Result<[f32; 2], ModelError> {
    let q = p.map(|v| v as f32);
    if p.iter().zip(q).any(|(a, b)| {
        a.abs() > radius * 1e8 || !b.is_finite() || (*a - f64::from(b)).abs() > radius * 2e-6
    }) {
        return Err(unsupported(
            "sampled profile exceeds radius-relative f32 error or coordinate audit bound",
        ));
    }
    Ok(q)
}
fn points(shape: &ProfileShape) -> Result<Vec<[f32; 2]>, ModelError> {
    let p = match shape {
        ProfileShape::Superellipse {
            center,
            width,
            height,
            exponent,
            segments,
        } => sample_superellipse(*center, *width, *height, *exponent, *segments)?
            .into_iter()
            .map(|point| sampled(point, width.min(*height) / 2.))
            .collect::<Result<Vec<_>, _>>()?,

        ProfileShape::RoundedRectangle {
            center,
            size,
            radius,
            segments,
        } => {
            if center
                .iter()
                .chain(size)
                .chain([radius])
                .any(|v| !v.is_finite())
                || *radius <= 0.
                || size.iter().any(|v| *v <= 2. * radius)
                || !(1..=15).contains(segments)
            {
                return Err(invalid(
                    "rounded rectangle requires finite size > 2*radius > 0 and 1..15 segments per corner",
                ));
            }
            let mut result = vec![];
            for (k, sign) in [[1., 1.], [-1., 1.], [-1., -1.], [1., -1.]]
                .into_iter()
                .enumerate()
            {
                for j in 0..=*segments {
                    let a = (k as f64 + f64::from(j) / f64::from(*segments))
                        * std::f64::consts::FRAC_PI_2;
                    result.push(sampled(
                        std::array::from_fn(|i| {
                            f64::from(center[i])
                                + sign[i] * (f64::from(size[i]) / 2. - f64::from(*radius))
                                + f64::from(*radius) * [a.cos(), a.sin()][i]
                        }),
                        f64::from(*radius),
                    )?);
                }
            }
            result
        }
        ProfileShape::Slot {
            center,
            length,
            width,
            segments,
        } => {
            if center.iter().chain([length, width]).any(|v| !v.is_finite())
                || *width <= 0.
                || *length <= *width
                || !(2..=31).contains(segments)
            {
                return Err(invalid(
                    "slot requires finite length > width > 0 and 2..31 segments per semicircle",
                ));
            }
            let r = f64::from(*width) / 2.;
            let half = (f64::from(*length) - f64::from(*width)) / 2.;
            (0..2)
                .flat_map(|k| {
                    (0..=*segments).map(move |j| {
                        let (sin, cos) = sin_cos_degrees(
                            -90. + 180. * (k as f64 + f64::from(j) / f64::from(*segments)),
                        );
                        sampled(
                            [
                                f64::from(center[0]) + if k == 0 { half } else { -half } + r * cos,
                                f64::from(center[1]) + r * sin,
                            ],
                            r,
                        )
                    })
                })
                .collect::<Result<Vec<_>, _>>()?
        }
        ProfileShape::RegularPolygon {
            center,
            radius,
            sides,
            rotation_degrees,
        } => {
            if center
                .iter()
                .chain([radius, rotation_degrees])
                .any(|v| !v.is_finite())
                || *radius <= 0.
                || !(3..=64).contains(sides)
                || rotation_degrees.abs() > 3600.
            {
                return Err(invalid(
                    "regular polygon requires finite positive radius, 3..64 sides and rotation within +/-3600 degrees",
                ));
            }
            (0..*sides)
                .map(|i| {
                    let (sin, cos) = sin_cos_degrees(
                        f64::from(*rotation_degrees) + 360. * f64::from(i) / f64::from(*sides),
                    );
                    sampled(
                        [
                            f64::from(center[0]) + f64::from(*radius) * cos,
                            f64::from(center[1]) + f64::from(*radius) * sin,
                        ],
                        f64::from(*radius),
                    )
                })
                .collect::<Result<Vec<_>, _>>()?
        }
        ProfileShape::Rectangle { center, size } => {
            if center.iter().chain(size).any(|v| !v.is_finite()) || size.iter().any(|&v| v <= 0.) {
                return Err(invalid(
                    "profile rectangle requires finite center and positive size",
                ));
            }
            vec![
                [center[0] - size[0] / 2., center[1] - size[1] / 2.],
                [center[0] + size[0] / 2., center[1] - size[1] / 2.],
                [center[0] + size[0] / 2., center[1] + size[1] / 2.],
                [center[0] - size[0] / 2., center[1] + size[1] / 2.],
            ]
        }
        ProfileShape::Circle {
            center,
            radius,
            segments,
        } => {
            if center.iter().any(|v| !v.is_finite())
                || !radius.is_finite()
                || *radius <= 0.
                || !(3..=64).contains(segments)
            {
                return Err(unsupported(
                    "profile circles require finite positive radius and 3..64 segments",
                ));
            }
            (0..*segments)
                .map(|i| {
                    let a = i as f32 * std::f32::consts::TAU / *segments as f32;
                    [center[0] + radius * a.cos(), center[1] + radius * a.sin()]
                })
                .collect()
        }
        ProfileShape::Polygon { points } => points.clone(),
    };
    if !(3..=64).contains(&p.len()) || p.iter().flatten().any(|v| !v.is_finite()) {
        return Err(unsupported("profile loops require 3..64 finite points"));
    }
    Ok(p)
}
fn direction(p: &[[f32; 2]], r: &Range<usize>) -> Result<i8, ModelError> {
    let i = r
        .clone()
        .min_by(|&a, &b| {
            // Signed zeros share the same geometric coordinate. A tie on X
            // must use Y to avoid choosing the middle of a collinear side.
            if p[a][0] == p[b][0] {
                p[a][1].total_cmp(&p[b][1])
            } else {
                p[a][0].total_cmp(&p[b][0])
            }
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
fn pairs(r: &Range<usize>) -> impl Iterator<Item = (usize, usize)> + '_ {
    r.clone()
        .map(|i| (i, if i + 1 == r.end { r.start } else { i + 1 }))
}
fn point_in(p: &[[f32; 2]], r: &Range<usize>, point: [f32; 2]) -> bool {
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
pub(crate) fn check(p: &[[f32; 2]], ranges: &[Range<usize>]) -> Result<(), ModelError> {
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
pub(crate) fn append(mesh: &mut PolyMesh, profile: &Profile) -> Result<(), ModelError> {
    if profile.holes.len() > 16 {
        return Err(unsupported("profiles support at most 16 holes"));
    }
    let mut loops = vec![points(&profile.outer)?];
    for h in &profile.holes {
        loops.push(points(&h.shape)?);
    }
    for (i, ring) in loops.iter_mut().enumerate() {
        let sign = direction(ring, &(0..ring.len()))?;
        if (i == 0 && sign < 0) || (i > 0 && sign > 0) {
            ring.reverse();
        }
    }
    let mut p = vec![];
    let mut ranges = vec![];
    for ring in &loops {
        let start = p.len();
        p.extend(ring);
        ranges.push(start..p.len());
    }
    check(&p, &ranges)?;
    let mut vertices = vec![];
    for &[x, y] in &p {
        vertices.push(add_vertex(mesh, [x, y, 0.])?);
    }
    let face = add_face(mesh, vertices, p, 0)?;
    let f = mesh.faces.get_mut(&face).unwrap();
    f.hole_starts = ranges.iter().skip(1).map(|r| r.start as u32).collect();
    f.hole_names = profile.holes.iter().map(|h| h.name.clone()).collect();
    f.ring_ranges()?;
    Ok(())
}
fn exact(v: f32) -> BigInt {
    let bits = v.to_bits();
    let exponent = (bits >> 23) & 255;
    let mantissa = bits & 0x7fffff;
    let value = if exponent == 0 {
        BigInt::from(mantissa)
    } else {
        BigInt::from(mantissa | 0x800000) << ((exponent - 1) as usize)
    };
    if bits >> 31 != 0 { -value } else { value }
}
// The point is stored at denominator two in exact 2^-149 coordinates. This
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
    p: &[[f32; 2]],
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
fn in_sector(p: &[[f32; 2]], polygon: &[usize], k: usize, target: usize) -> bool {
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
    p: &[[f32; 2]],
    ranges: &[Range<usize>],
    sign: f64,
) -> Result<Vec<[usize; 3]>, ModelError> {
    triangulate_boundaries_checked(p, ranges, sign, |_| true)
}

// An authored-coordinate consumer can require ears to preserve a second exact
// geometry domain without changing represented visibility or polygon guards.
pub(crate) fn triangulate_boundaries_checked(
    p: &[[f32; 2]],
    ranges: &[Range<usize>],
    sign: f64,
    accepts: impl Fn([usize; 3]) -> bool,
) -> Result<Vec<[usize; 3]>, ModelError> {
    triangulate_boundaries_ranked(p, ranges, sign, accepts, |_| None)
}

// Ranking changes only the order of admissible ears. None retains the historical
// first-ear traversal; equal scores retain the first traversal occurrence too.
pub(crate) fn triangulate_boundaries_ranked(
    p: &[[f32; 2]],
    ranges: &[Range<usize>],
    sign: f64,
    accepts: impl Fn([usize; 3]) -> bool,
    rank: impl Fn([usize; 3]) -> Option<f64>,
) -> Result<Vec<[usize; 3]>, ModelError> {
    check(p, ranges)?;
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
    // Exact midpoints are used only to test visibility of a bridge to a hole.
    let exact_points = if holes.is_empty() {
        Vec::new()
    } else {
        p.iter().map(|point| point.map(exact)).collect()
    };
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
                    (f64::from(a[0]) - f64::from(b[0])).powi(2)
                        + (f64::from(a[1]) - f64::from(b[1])).powi(2)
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
        let mut best_score = f64::NEG_INFINITY;
        for k in 0..polygon.len() {
            let a = polygon[(k + polygon.len() - 1) % polygon.len()];
            let b = polygon[k];
            let c = polygon[(k + 1) % polygon.len()];
            if orient(p[a], p[b], p[c]) <= 0 || !accepts([a, b, c]) {
                continue;
            }
            let contains = polygon
                .iter()
                .copied()
                .filter(|&i| p[i] != p[a] && p[i] != p[b] && p[i] != p[c])
                .any(|i| {
                    [
                        orient(p[a], p[b], p[i]),
                        orient(p[b], p[c], p[i]),
                        orient(p[c], p[a], p[i]),
                    ]
                    .into_iter()
                    .all(|s| s >= 0)
                });
            if !contains {
                let t = [a, b, c];
                if let Some(score) = rank(t) {
                    if score > best_score {
                        ear = Some((k, t));
                        best_score = score;
                    }
                } else {
                    ear = Some((k, t));
                    break;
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
    if polygon.len() != 3
        || orient(p[polygon[0]], p[polygon[1]], p[polygon[2]]) <= 0
        || !accepts([polygon[0], polygon[1], polygon[2]])
    {
        return Err(invalid("degenerate final profile triangle"));
    }
    let mut t = [polygon[0], polygon[1], polygon[2]];
    if sign < 0. {
        t.swap(1, 2);
    }
    triangles.push(t);
    Ok(triangles)
}
