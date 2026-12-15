//! Immutable bounded f64 sampled polylines. Distances measure represented chords.
use super::{ModelError, invalid, unsupported};
use serde::{Deserialize, Serialize};
mod simplification;
pub use simplification::{simplify, validate_simplified_representation};
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Path {
    pub points: Vec<[f64; 3]>,
}
/// Samples a Z-axis helix from `[radius, 0, 0]`, with positive rising pitch.
///
/// `radius` measures the centerline, and `pitch` is the rise per full turn.
/// Right-handed sampling rotates toward +Y as Z increases; left-handed sampling
/// rotates toward -Y. Stations retain the requested segments-per-turn spacing,
/// followed by an exact final station for a fractional turn. Distances on the
/// resulting path measure represented chords, not analytic helix arc length.
pub fn helix(
    radius: f64,
    pitch: f64,
    turns: f64,
    segments_per_turn: u32,
    left_handed: bool,
) -> Result<Path, ModelError> {
    if [radius, pitch, turns]
        .iter()
        .any(|value| !value.is_finite() || *value <= 0.)
    {
        return Err(invalid(
            "helix radius, pitch and turns must be finite and positive",
        ));
    }
    if !(4..=512).contains(&segments_per_turn) {
        return Err(unsupported("helix requires 4..512 segments per turn"));
    }
    let resolution = f64::from(segments_per_turn);
    if turns > 512. / resolution {
        return Err(unsupported("helix requires 2..513 stations"));
    }
    // Compare against the represented grid station. Multiplication alone can
    // round 0.14 * 100 above 14 and introduce a duplicate terminal station.
    let whole = (turns * resolution).floor() as u32;
    let intervals = whole + u32::from(f64::from(whole) / resolution < turns);
    let mut points: Vec<[f64; 3]> = Vec::with_capacity(intervals as usize + 1);
    for i in 0..=intervals {
        let revolution = if i == intervals {
            turns
        } else {
            f64::from(i) / f64::from(segments_per_turn)
        };
        // Recognize authored cardinal stations before trigonometry. In particular,
        // integral turns have an exactly shared XY endpoint without rounding any
        // authored noncardinal target.
        let phase = if i < intervals || revolution == f64::from(i) / resolution {
            f64::from(i % segments_per_turn) / resolution
        } else {
            revolution.fract()
        };
        let quarters = phase * 4.;
        let cardinal = if quarters.fract() == 0. {
            Some((quarters % 4.) as u32)
        } else {
            None
        };
        let (x, mut y) = match cardinal {
            Some(0) => (radius, 0.),
            Some(1) => (0., radius),
            Some(2) => (-radius, 0.),
            Some(3) => (0., -radius),
            _ => {
                let (sin, cos) = (std::f64::consts::TAU * phase).sin_cos();
                (radius * cos, radius * sin)
            }
        };
        if left_handed && y != 0. {
            y = -y;
        }
        let z = pitch * revolution;
        if i > 0 && z <= points.last().unwrap()[2] {
            return Err(invalid("helix rise collapses at f64 precision"));
        }
        points.push([x, y, z]);
    }
    let path = Path { points };
    validate(&path)?;
    Ok(path)
}
/// A validated sampled arc and analytic unit traversal axes at its endpoints.
/// Tangents follow the authored sweep sign and do not approximate endpoint chords.
#[derive(Debug, Clone, PartialEq)]
pub struct CircularArc {
    pub path: Path,
    pub start_tangent: [f64; 3],
    pub end_tangent: [f64; 3],
}

/// Samples an open circular arc in an authored plane, measuring represented chords.
///
/// Positive sweeps follow the right-hand rule about `normal`; negative sweeps
/// reverse it. Both directions must be finite and nonzero. After scale-safe
/// normalization, their absolute dot product must be at most 1e-12. Only that
/// accepted roundoff residual is projected out of `start_direction` to form an
/// orthonormal frame. Radius is finite and positive; 0 < |sweep_degrees| < 360.
/// Stations keep the fixed 90 / segments_per_quarter degree grid, with an exact
/// authored fractional endpoint. Cardinal stations use exact frame coefficients.
/// Placement must preserve local offsets and chords to relative error 1e-9.
pub fn circular_arc(
    center: [f64; 3],
    normal: [f64; 3],
    start_direction: [f64; 3],
    radius: f64,
    sweep_degrees: f64,
    segments_per_quarter: u32,
) -> Result<Path, ModelError> {
    Ok(circular_arc_with_tangents(
        center,
        normal,
        start_direction,
        radius,
        sweep_degrees,
        segments_per_quarter,
    )?
    .path)
}

/// Sample once and return endpoint traversal tangents from the same validated
/// scale-safe basis, signed cardinal coefficients and placement checks as circular_arc.
pub fn circular_arc_with_tangents(
    center: [f64; 3],
    normal: [f64; 3],
    start_direction: [f64; 3],
    radius: f64,
    sweep_degrees: f64,
    segments_per_quarter: u32,
) -> Result<CircularArc, ModelError> {
    Ok(circular_arc_data(
        center,
        normal,
        start_direction,
        radius,
        sweep_degrees,
        segments_per_quarter,
    )?
    .0)
}

// Both sampled construction and ideal queries use precisely the same basis and guards.
fn circular_arc_data(
    center: [f64; 3],
    normal: [f64; 3],
    start_direction: [f64; 3],
    radius: f64,
    sweep_degrees: f64,
    segments_per_quarter: u32,
) -> Result<(CircularArc, V, V), ModelError> {
    if center.iter().any(|x| !x.is_finite())
        || !radius.is_finite()
        || radius <= 0.
        || !sweep_degrees.is_finite()
        || sweep_degrees == 0.
        || sweep_degrees.abs() >= 360.
    {
        return Err(invalid(
            "arc requires finite center, positive radius and 0 < absolute sweep < 360 degrees",
        ));
    }
    if !(1..=128).contains(&segments_per_quarter) {
        return Err(unsupported("arc requires 1..128 segments per quarter"));
    }
    // Scaling first accepts every finite nonzero direction, including subnormal
    // components and directions whose unscaled norm would overflow.
    let normalize = |v: V| -> Result<V, ModelError> {
        if v.iter().any(|x| !x.is_finite()) {
            return Err(invalid("arc directions must be finite and nonzero"));
        }
        let scale = v.iter().fold(0_f64, |m, x| m.max(x.abs()));
        if scale == 0. {
            return Err(invalid("arc directions must be finite and nonzero"));
        }
        let scaled = v.map(|x| x / scale);
        Ok(mul(scaled, 1. / length(scaled)))
    };
    let n = normalize(normal)?;
    let authored_start = normalize(start_direction)?;
    let residual = dot(n, authored_start);
    if residual.abs() > 1e-12 {
        return Err(invalid(
            "arc start direction must lie in the authored plane (normalized absolute dot <= 1e-12)",
        ));
    }
    let u = normalize(sub(authored_start, mul(n, residual)))?;
    let v = normalize(cross(n, u))?;
    let sweep = sweep_degrees.abs();
    let resolution = f64::from(segments_per_quarter);
    let grid = |i: u32| f64::from(i) * 90. / resolution;
    let mut whole = (sweep * resolution / 90.).floor() as u32;
    // Compare represented grid coordinates, not a rounded product, so a target
    // lying exactly on the grid never receives a duplicate terminal station.
    if grid(whole) > sweep {
        whole -= 1;
    }
    if grid(whole + 1) <= sweep {
        whole += 1;
    }
    let intervals = whole + u32::from(grid(whole) < sweep);
    let mut local = Vec::with_capacity(intervals as usize + 1);
    let mut end_coefficients = (0.0, 1.0);
    for i in 0..=intervals {
        let angle = if i == intervals { sweep } else { grid(i) };
        let (sin, cos) = crate::profile::sin_cos_degrees(angle);
        let sin = sin * sweep_degrees.signum();
        if i == intervals {
            end_coefficients = (sin, cos);
        }
        local.push(mul(add(mul(u, cos), mul(v, sin)), radius));
    }
    let path = Path {
        points: local.iter().map(|p| add(center, *p)).collect(),
    };
    for (source, placed) in local.iter().zip(&path.points) {
        validate_arc_offset(center, *source, *placed, radius)?;
    }
    for (source, placed) in local.windows(2).zip(path.points.windows(2)) {
        let chord = sub(source[1], source[0]);
        let placed_chord = sub(placed[1], placed[0]);
        if length(sub(placed_chord, chord)) / length(chord) > 1e-9 {
            return Err(invalid("arc center loses authored chords at f64 precision"));
        }
    }
    validate(&path)?;
    let sign = sweep_degrees.signum();
    let (sin, cos) = end_coefficients;
    Ok((
        CircularArc {
            path,
            start_tangent: mul(v, sign),
            end_tangent: normalize(mul(add(mul(u, -sin), mul(v, cos)), sign))?,
        },
        u,
        v,
    ))
}

fn validate_arc_offset(center: V, source: V, placed: V, radius: f64) -> Result<(), ModelError> {
    let recovered = sub(placed, center);
    if recovered.iter().any(|x| !x.is_finite())
        || source
            .iter()
            .zip(recovered)
            .any(|(a, b)| *a != 0. && b == 0.)
        || length(sub(recovered, source)) / radius > 1e-9
    {
        return Err(invalid(
            "arc center loses authored offsets at f64 precision",
        ));
    }
    Ok(())
}

/// Read-only analytic arc-distance sampler over a validated authored circular arc.
/// Its retained points are identical to ordinary sampled construction. Query
/// distances are finite and lie exactly in 0..=length; no clamping is applied.
#[derive(Debug, Clone)]
pub struct CircularArcSampler {
    arc: CircularArc,
    center: V,
    u: V,
    v: V,
    radius: f64,
    sweep_degrees: f64,
    segments_per_quarter: u32,
    length: f64,
}
impl CircularArcSampler {
    pub fn new(
        center: V,
        normal: V,
        start_direction: V,
        radius: f64,
        sweep_degrees: f64,
        segments_per_quarter: u32,
    ) -> Result<Self, ModelError> {
        let (arc, u, v) = circular_arc_data(
            center,
            normal,
            start_direction,
            radius,
            sweep_degrees,
            segments_per_quarter,
        )?;
        let length = radius * sweep_degrees.abs().to_radians();
        if !length.is_finite() || length <= 0. {
            return Err(invalid("ideal arc length must be finite and positive"));
        }
        Ok(Self {
            arc,
            center,
            u,
            v,
            radius,
            sweep_degrees,
            segments_per_quarter,
            length,
        })
    }
    pub fn points(&self) -> &[[f64; 3]] {
        &self.arc.path.points
    }
    pub fn length(&self) -> f64 {
        self.length
    }
    /// Consume the original grid and its analytic traversal axes without distance
    /// inversion or resampling. The exact fractional endpoint keeps its own axis.
    pub fn into_path_and_tangents(self) -> Result<(Path, Vec<V>), ModelError> {
        let count = self.arc.path.points.len();
        let sign = self.sweep_degrees.signum();
        let mut tangents = Vec::with_capacity(count);
        tangents.push(self.arc.start_tangent);
        for i in 1..count - 1 {
            let angle = i as f64 * 90. / f64::from(self.segments_per_quarter);
            let (sin, cos) = crate::profile::sin_cos_degrees(angle);
            tangents.push(unit(mul(
                add(mul(self.u, -sin * sign), mul(self.v, cos)),
                sign,
            ))?);
        }
        tangents.push(self.arc.end_tangent);
        Ok((self.arc.path, tangents))
    }
    pub fn sample(&self, distance: f64) -> Result<Station, ModelError> {
        if !distance.is_finite() || distance < 0. || distance > self.length {
            return Err(invalid(
                "ideal arc distance must be finite and within 0..=length",
            ));
        }
        if distance == 0. || distance == self.length {
            let (position, tangent) = if distance == 0. {
                (self.arc.path.points[0], self.arc.start_tangent)
            } else {
                (*self.arc.path.points.last().unwrap(), self.arc.end_tangent)
            };
            return Ok(Station {
                position,
                tangent,
                distance,
            });
        }
        let angle = (distance / self.radius).to_degrees();
        let (sin, cos) = crate::profile::sin_cos_degrees(angle);
        let sign = self.sweep_degrees.signum();
        let sin = sin * sign;
        let local = mul(add(mul(self.u, cos), mul(self.v, sin)), self.radius);
        let position = add(self.center, local);
        validate_arc_offset(self.center, local, position, self.radius)?;
        let tangent = unit(mul(add(mul(self.u, -sin), mul(self.v, cos)), sign))?;
        Ok(Station {
            position,
            tangent,
            distance,
        })
    }
}
/// Places a sampled helix at an authored origin, rejecting unresolved placement.
pub fn helix_at_origin(
    radius: f64,
    pitch: f64,
    turns: f64,
    segments_per_turn: u32,
    left_handed: bool,
    origin: [f64; 3],
) -> Result<Path, ModelError> {
    if origin.iter().any(|coordinate| !coordinate.is_finite()) {
        return Err(invalid("helix origin must be finite"));
    }
    let local = helix(radius, pitch, turns, segments_per_turn, left_handed)?;
    let path = Path {
        points: local
            .points
            .iter()
            .map(|point| add(*point, origin))
            .collect(),
    };
    // Placement may not erase authored radial offsets or distort small rising
    // chords at a large origin. Check in local coordinates before publication.
    for (source, placed) in local.points.iter().zip(&path.points) {
        let recovered = sub(*placed, origin);
        if source
            .iter()
            .zip(recovered)
            .any(|(a, b)| (*a != 0. && b == 0.) || !b.is_finite())
            || (recovered[0] - source[0]).hypot(recovered[1] - source[1]) > 1e-9 * radius
        {
            return Err(invalid(
                "helix origin loses authored offsets at f64 precision",
            ));
        }
    }
    for (source, placed) in local.points.windows(2).zip(path.points.windows(2)) {
        let chord = sub(source[1], source[0]);
        let placed_chord = sub(placed[1], placed[0]);
        if placed[1][2] <= placed[0][2]
            || (placed_chord[2] - chord[2]).abs() > 1e-9 * chord[2]
            || length(sub(placed_chord, chord)) > 1e-9 * length(chord)
        {
            return Err(invalid(
                "helix origin loses authored chords at f64 precision",
            ));
        }
    }
    validate(&path)?;
    Ok(path)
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
    // Small paths have few or no nonadjacent pairs; avoid a heap allocation there.
    let mut segments = (p.len() >= 8).then(|| Vec::with_capacity(p.len() - 1));
    let mut total = 0.;
    for e in p.windows(2) {
        let delta = sub(e[1], e[0]);
        let l = length(delta);
        if !l.is_finite() || l <= 1e-12 {
            return Err(invalid("sampled path has collapsed direction"));
        }
        if let Some(segments) = &mut segments {
            segments.push(Segment {
                start: e[0],
                end: e[1],
                span: l,
                direction: mul(delta, 1. / l),
            });
        }
        total += l;
    }
    if !total.is_finite() {
        return Err(invalid("sampled path length must be finite"));
    }
    if let Some(segments) = segments {
        // The shortcut replaces norms only when every projected separation is
        // provably finite. Exceptional normalized directions retain the exact path.
        let bounded = p.iter().flatten().all(|x| x.abs() <= 1e100)
            && segments.iter().all(|segment| {
                segment.span <= 1e101 && segment.direction.iter().all(|x| x.abs() <= 2.)
            });
        if bounded {
            check_segment_pairs(segments.len(), |i, j| {
                segment_pair_distance_with_norm(&segments[i], &segments[j], contact_norm)
            })?;
        } else {
            check_segment_pairs(segments.len(), |i, j| {
                segment_pair_distance(&segments[i], &segments[j])
            })?;
        }
        for pair in segments.windows(2) {
            if dot(pair[0].direction, pair[1].direction) <= -1. + 1e-12 {
                return Err(invalid("sampled path doubles back"));
            }
        }
    } else {
        check_segment_pairs(p.len() - 1, |i, j| {
            segment_distance(p[i], p[i + 1], p[j], p[j + 1])
        })?;
        for e in p.windows(3) {
            if dot(unit(sub(e[1], e[0]))?, unit(sub(e[2], e[1]))?) <= -1. + 1e-12 {
                return Err(invalid("sampled path doubles back"));
            }
        }
    }
    Ok(total)
}

fn check_segment_pairs(
    count: usize,
    distance: impl Fn(usize, usize) -> f64,
) -> Result<(), ModelError> {
    for i in 0..count {
        for j in i + 2..count {
            if distance(i, j) <= 1e-12 {
                return Err(invalid("sampled path self-intersects or touches"));
            }
        }
    }
    Ok(())
}

struct Segment {
    start: V,
    end: V,
    span: f64,
    direction: V,
}

pub(crate) fn segment_distance(a: V, b: V, c: V, d: V) -> f64 {
    let u = sub(b, a);
    let v = sub(d, c);
    let lu = length(u);
    let lv = length(v);
    let un = mul(u, 1. / lu);
    let vn = mul(v, 1. / lv);
    segment_pair_distance(
        &Segment {
            start: a,
            end: b,
            span: lu,
            direction: un,
        },
        &Segment {
            start: c,
            end: d,
            span: lv,
            direction: vn,
        },
    )
}

fn segment_pair_distance(first: &Segment, second: &Segment) -> f64 {
    segment_pair_distance_with_norm(first, second, length)
}

// Validation needs only the comparison to 1e-12, rather than the exact distance.
// Admission bounds |coordinates| <= 1e100, spans <= 1e101 and |direction| <= 2.
// Endpoint dot products are then <= 1.2e101; clamping gives projections <= 2e101
// and residual components < 4e101. Interior projections have the same bounds
// after the unchanged finite s/t and [0,span] guards. Thus all evaluated norms
// are finite. A component > 2e-12 certifies distance > 1e-12 with ample rounding
// margin; the finite sentinel preserves that comparison through every min.
fn contact_norm(separation: V) -> f64 {
    if separation.iter().any(|x| x.abs() > 2e-12) {
        2e-12
    } else {
        length(separation)
    }
}

fn segment_pair_distance_with_norm(
    first: &Segment,
    second: &Segment,
    norm: impl Fn(V) -> f64,
) -> f64 {
    let (a, b, lu, un) = (first.start, first.end, first.span, first.direction);
    let (c, d, lv, vn) = (second.start, second.end, second.span, second.direction);
    let endpoint = |p: V, q: V, direction: V, span: f64| {
        let t = dot(sub(p, q), direction).clamp(0., span);
        norm(sub(p, add(q, mul(direction, t))))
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
            best = best.min(norm(sub(add(a, mul(un, s)), add(c, mul(vn, t)))));
        }
    }
    if best.is_finite() { best } else { 0. }
}

/// Immutable borrowed path whose geometry and total length were checked once.
/// Construction always validates the path; callers cannot supply a trusted length.
pub struct ValidatedPath<'a> {
    path: &'a Path,
    total: f64,
}
impl<'a> ValidatedPath<'a> {
    pub fn new(path: &'a Path) -> Result<Self, ModelError> {
        Ok(Self {
            path,
            total: validate(path)?,
        })
    }
    pub fn length(&self) -> f64 {
        self.total
    }
    pub fn sample(&self, distance: f64) -> Result<Station, ModelError> {
        let path = self.path;
        let total = self.total;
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
}
pub fn sample(path: &Path, distance: f64) -> Result<Station, ModelError> {
    ValidatedPath::new(path)?.sample(distance)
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

#[cfg(test)]
mod validated_sample_tests {
    use super::*;
    // Frozen pre-batch implementation: differential oracle for arithmetic and ties.
    fn original(path: &Path, distance: f64) -> Result<Station, ModelError> {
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
    fn bits(s: Station) -> ([u64; 3], [u64; 3], u64) {
        (
            s.position.map(f64::to_bits),
            s.tangent.map(f64::to_bits),
            s.distance.to_bits(),
        )
    }
    #[test]
    fn validated_sample_preserves_bits_knots_order_and_errors() {
        let path = Path {
            points: vec![[0., -0., 0.], [1., 0., 0.], [1., 2., 0.], [2., 3., 1.]],
        };
        let validated = ValidatedPath::new(&path).unwrap();
        let total = validate(&path).unwrap();
        assert_eq!(validated.length().to_bits(), total.to_bits());
        // Deliberately unsorted and duplicate queries, incoming knot tangent, signed zero.
        for d in [
            total,
            1.,
            1f64.next_up(),
            0.,
            3.,
            1f64.next_down(),
            1.,
            -0.,
            2.75,
            total.next_down(),
        ] {
            assert_eq!(
                bits(validated.sample(d).unwrap()),
                bits(original(&path, d).unwrap())
            );
            assert_eq!(
                bits(sample(&path, d).unwrap()),
                bits(original(&path, d).unwrap())
            );
        }
        assert_eq!(validated.sample(1.).unwrap().tangent, [1., 0., 0.]);
        assert_eq!(
            validated.sample(0.).unwrap().position.map(f64::to_bits),
            path.points[0].map(f64::to_bits)
        );
        assert_eq!(
            validated.sample(total).unwrap().position,
            *path.points.last().unwrap()
        );
        for d in [
            -1.,
            -f64::MIN_POSITIVE,
            total.next_up(),
            f64::INFINITY,
            f64::NAN,
        ] {
            assert_eq!(
                validated.sample(d).unwrap_err().to_string(),
                original(&path, d).unwrap_err().to_string()
            );
        }
        let bad = Path {
            points: vec![[0.; 3], [0.; 3]],
        };
        assert_eq!(
            ValidatedPath::new(&bad).err().unwrap().to_string(),
            original(&bad, f64::NAN).unwrap_err().to_string()
        );
    }
}

#[cfg(test)]
mod cached_segment_validation_tests {
    use super::*;

    fn original_validate(path: &Path) -> Result<f64, ModelError> {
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
                if original_segment_distance(p[i], p[i + 1], p[j], p[j + 1]) <= 1e-12 {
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
    fn original_segment_distance(a: V, b: V, c: V, d: V) -> f64 {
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

    fn cached(a: V, b: V) -> Segment {
        let delta = sub(b, a);
        let span = length(delta);
        Segment {
            start: a,
            end: b,
            span,
            direction: mul(delta, 1. / span),
        }
    }
    #[test]
    fn cached_segment_distances_preserve_original_bits_and_degenerate_guards() {
        let segments = [
            ([0., -0., 0.], [1., 0., 0.]),
            ([0., 1e-12, 0.], [1., 1e-12, 0.]),
            ([0., 1e-12f64.next_up(), 0.], [1., 1e-12f64.next_up(), 0.]),
            (
                [0., 1e-12f64.next_down(), 0.],
                [1., 1e-12f64.next_down(), 0.],
            ),
            ([0., 1e-8, 0.], [1., -1e-8, 0.]),
            ([0., 1e-160, 0.], [1., -1e-160, 0.]),
            ([0., 0., 1.], [1., 1e-8, 1.]),
            ([-2., -3., -4.], [-5., -6., -7.]),
            ([1e16, -1e16, 1e16], [1e16f64.next_up(), -1e16, 1e16]),
            ([1e150, 0., 0.], [1e150, 1e140, 0.]),
            ([0., 0., 0.], [1e308, 1e308, 0.]),
            ([-1e308, 0., 0.], [1e308, 0., 0.]),
            ([0., 0., 0.], [f64::from_bits(1), 0., 0.]),
            ([0.; 3], [0.; 3]),
        ];
        for (a, b) in segments {
            for (c, d) in segments {
                let expected = original_segment_distance(a, b, c, d).to_bits();
                assert_eq!(segment_distance(a, b, c, d).to_bits(), expected);
                assert_eq!(
                    segment_pair_distance(&cached(a, b), &cached(c, d)).to_bits(),
                    expected
                );
            }
        }
        // The public validation rejects these before pair tests. Preserve even
        // the scalar helper's historical non-finite behavior for closed callers.
        for nonfinite in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let a = [nonfinite, 0., 0.];
            let b = [1., 0., 0.];
            let c = [0., 1., 0.];
            let d = [1., 1., 0.];
            let original = std::panic::catch_unwind(|| original_segment_distance(a, b, c, d));
            let actual = std::panic::catch_unwind(|| segment_distance(a, b, c, d));
            match (actual, original) {
                (Ok(actual), Ok(original)) => assert_eq!(actual.to_bits(), original.to_bits()),
                (Err(_), Err(_)) => {}
                _ => panic!("scalar segment non-finite behavior changed"),
            }
        }
    }
    #[test]
    fn cached_path_validation_preserves_original_length_bits_and_first_error() {
        let mut cases = vec![
            vec![],
            vec![[f64::NAN; 3]],
            vec![[f64::NAN; 3]; 514],
            vec![[0.; 3], [f64::from_bits(1), 0., 0.]],
            vec![[0.; 3], [1e-12, 0., 0.]],
            vec![[0.; 3], [1e-12f64.next_up(), 0., 0.]],
            vec![[0.; 3], [1e-12f64.next_down(), 0., 0.]],
            vec![[0.; 3], [1., 0., 0.], [0., 0., 0.]],
            vec![[0., 0., 0.], [10., 1e-8, 0.], [0., 1e-8, 0.], [10., 0., 0.]],
            vec![[0.; 3], [1e308, 0., 0.], [1e308, 1e308, 0.]],
            vec![[-1e308, 0., 0.], [1e308, 0., 0.]],
        ];
        for nonfinite in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            for count in [2, 8] {
                cases.push(vec![[nonfinite, 0., 0.]; count]);
            }
        }
        for count in [2, 3, 4, 7, 8, 9, 129, 257, 513] {
            for translation in [0., -1e6, 1e12, 1e16] {
                let points: Vec<V> = (0..count)
                    .map(|i| {
                        let t = i as f64;
                        [translation + t, -translation + (0.125 * t).sin(), -0.5 * t]
                    })
                    .collect();
                cases.push(points.clone());
                let mut closed = points;
                closed[count - 1] = closed[0];
                cases.push(closed);
            }
        }
        for points in cases {
            let path = Path { points };
            match (validate(&path), original_validate(&path)) {
                (Ok(actual), Ok(original)) => assert_eq!(actual.to_bits(), original.to_bits()),
                (Err(actual), Err(original)) => {
                    assert_eq!(actual.to_string(), original.to_string())
                }
                _ => panic!("path validation changed for {} stations", path.points.len()),
            }
        }
    }

    #[test]
    fn contact_norm_kernel_preserves_exact_threshold_and_scalar_bits() {
        let threshold = 1e-12f64;
        let mut accepted = 0;
        let mut contacts = 0;
        for gap in [
            -0.,
            0.,
            f64::from_bits(1),
            threshold.next_down(),
            threshold,
            threshold.next_up(),
            2. * threshold,
            (2. * threshold).next_up(),
            1.,
            1e100,
        ] {
            for (a, b, c, d) in [
                ([0., 0., 0.], [1., 0., 0.], [0., gap, 0.], [1., gap, 0.]),
                ([0., 0., 0.], [1., 0., 0.], [0.5, -1., gap], [0.5, 1., gap]),
                (
                    [0., 0., 0.],
                    [1., 1e-160, 0.],
                    [0., 1., gap],
                    [1., 1. - 1e-160, gap],
                ),
                (
                    [-1e100, 0., 0.],
                    [1e100, 0., 0.],
                    [0., -1e100, gap],
                    [0., 1e100, gap],
                ),
            ] {
                let original = original_segment_distance(a, b, c, d);
                assert_eq!(segment_distance(a, b, c, d).to_bits(), original.to_bits());
                let actual =
                    segment_pair_distance_with_norm(&cached(a, b), &cached(c, d), contact_norm);
                assert_eq!(actual <= threshold, original <= threshold);
                assert!(actual.is_finite());
                if original <= threshold {
                    contacts += 1;
                } else {
                    accepted += 1;
                }
            }
        }
        assert!(accepted > 0 && contacts > 0);
        // The underflowed nonzero normal remains conservative even when all
        // four endpoint separations easily exceed the contact threshold.
        let a = [0., 0., 0.];
        let b = [1., 1e-170, 0.];
        let c = [0., 1., 0.];
        let d = [1., 1., 0.];
        assert_eq!(original_segment_distance(a, b, c, d), 0.);
        assert_eq!(
            segment_pair_distance_with_norm(&cached(a, b), &cached(c, d), contact_norm),
            0.
        );
        for coordinate in [1e101, 1e150, 1e300, f64::INFINITY, f64::NAN] {
            let original = std::panic::catch_unwind(|| {
                original_segment_distance(
                    [coordinate, 0., 0.],
                    [1., 0., 0.],
                    [0., 1., 0.],
                    [1., 1., 0.],
                )
            });
            let actual = std::panic::catch_unwind(|| {
                segment_distance(
                    [coordinate, 0., 0.],
                    [1., 0., 0.],
                    [0., 1., 0.],
                    [1., 1., 0.],
                )
            });
            match (actual, original) {
                (Ok(actual), Ok(original)) => assert_eq!(actual.to_bits(), original.to_bits()),
                (Err(_), Err(_)) => {}
                _ => panic!("scalar fallback changed"),
            }
        }
    }

    #[test]
    fn contact_norm_full_validation_matches_frozen_corpus_hash() {
        fn hash_bytes(hash: &mut u64, bytes: &[u8]) {
            for byte in bytes {
                *hash = (*hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3);
            }
        }
        fn record(hash: &mut u64, result: &Result<f64, ModelError>) {
            match result {
                Ok(length) => {
                    hash_bytes(hash, &[0]);
                    hash_bytes(hash, &length.to_bits().to_le_bytes());
                }
                Err(error) => {
                    hash_bytes(hash, &[1]);
                    let text = error.to_string();
                    hash_bytes(hash, &(text.len() as u64).to_le_bytes());
                    hash_bytes(hash, text.as_bytes());
                }
            }
        }
        let mut corpus = Vec::new();
        let threshold = 1e-12f64;
        for gap in [
            0.,
            -0.,
            threshold.next_down(),
            threshold,
            threshold.next_up(),
            (2. * threshold).next_up(),
        ] {
            corpus.push(Path {
                points: vec![
                    [0., 0., 0.],
                    [1., 0., 0.],
                    [2., 1., 1.],
                    [-1., 0., gap],
                    [2., 0., gap],
                    [3., -1., 1.],
                    [4., -1., 1.],
                    [5., -1., 1.],
                ],
            });
        }
        for count in [2, 3, 4, 7, 8, 9, 129, 257, 513] {
            for scale in [1., 1e90, 1e100, 1e101, 1e150, 1e300] {
                corpus.push(Path {
                    points: (0..count)
                        .map(|i| {
                            [
                                i as f64 * scale,
                                ((i % 7) as f64 - 3.) * scale * 0.125,
                                ((i % 11) as f64 - 5.) * scale * 0.0625,
                            ]
                        })
                        .collect(),
                });
            }
        }
        let mut state = 0xa11ce5eed1234567u64;
        for case in 0..256 {
            let count = 8 + case % 24;
            let mut points: Vec<V> = (0..count)
                .map(|i| {
                    state = state
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    let y = ((state >> 32) as u32 as f64 / 4294967296. - 0.5) * 0.5;
                    state = state
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    let z = ((state >> 32) as u32 as f64 / 4294967296. - 0.5) * 0.5;
                    [i as f64, y, z]
                })
                .collect();
            if case % 5 == 0 {
                points[count - 1] = points[0];
            }
            if case % 7 == 0 {
                points[3] = points[2];
            }
            if case % 11 == 0 {
                points[1][0] = f64::NAN;
            }
            if case % 13 == 0 {
                for point in &mut points {
                    point[1] -= 1e150;
                }
            }
            corpus.push(Path { points });
        }
        corpus.push(Path {
            points: vec![[f64::NAN; 3]; 514],
        });
        corpus.push(Path {
            points: vec![[f64::INFINITY; 3]; 8],
        });
        corpus.push(Path {
            points: vec![[0.; 3], [f64::from_bits(1), 0., 0.]],
        });
        let mut original_hash = 0xcbf29ce484222325;
        let mut actual_hash = original_hash;
        let mut successes = 0;
        let mut failures = 0;
        for path in &corpus {
            let original = original_validate(path);
            let actual = validate(path);
            match (&actual, &original) {
                (Ok(actual), Ok(original)) => {
                    assert_eq!(actual.to_bits(), original.to_bits());
                    successes += 1;
                }
                (Err(actual), Err(original)) => {
                    assert_eq!(actual.to_string(), original.to_string());
                    failures += 1;
                }
                _ => panic!(
                    "threshold validation changed for {} stations",
                    path.points.len()
                ),
            }
            record(&mut original_hash, &original);
            record(&mut actual_hash, &actual);
        }
        assert!(successes > 0 && failures > 0);
        assert_eq!(
            actual_hash, original_hash,
            "frozen full-validation result hash differs"
        );
        eprintln!(
            "contact_norm_corpus cases={} successes={successes} failures={failures} frozen_fnv1a64={original_hash:016x}",
            corpus.len()
        );
    }
}
