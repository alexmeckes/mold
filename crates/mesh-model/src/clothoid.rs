//! Bounded planar linear-curvature paths, sampled uniformly in physical arc length.
//!
//! The composite-Simpson bound concerns analytic quadrature truncation, not a
//! certificate for floating roundoff. Authored placement and ordinary lowering
//! have separate strict resolution checks against unchanged source targets.
use crate::{authored_path::Path, invalid, unsupported, ModelError};

type V = [f64; 3];
const MAX_STEPS: usize = 4096;
const RELATIVE_TRUNCATION: f64 = 1e-12;
const AUTHORED_POINT_ERROR: f64 = 1e-9;
const AUTHORED_CHORD_ERROR: f64 = 1e-8;
const ORDINARY_POINT_ERROR: f64 = 2e-6;
const ORDINARY_CHORD_ERROR: f64 = 2e-5;
fn dot(a: V, b: V) -> f64 {
    a.into_iter().zip(b).map(|(a, b)| a * b).sum()
}
fn sub(a: V, b: V) -> V {
    std::array::from_fn(|k| a[k] - b[k])
}
fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn norm(a: V) -> f64 {
    a[0].hypot(a[1]).hypot(a[2])
}
fn unit(a: V) -> Result<V, ModelError> {
    if a.iter().any(|x| !x.is_finite()) {
        return Err(invalid("clothoid directions must be finite and nonzero"));
    }
    let scale = a.into_iter().map(f64::abs).fold(0., f64::max);
    if scale == 0. {
        return Err(invalid("clothoid directions must be finite and nonzero"));
    }
    let v = a.map(|x| x / scale);
    let length = norm(v);
    Ok(v.map(|x| x / length))
}
struct Frame {
    u: V,
    v: V,
    n: V,
}
fn frame(start: V, direction: V, normal: V) -> Result<Frame, ModelError> {
    if start.iter().any(|x| !x.is_finite()) {
        return Err(invalid("clothoid start must be finite"));
    }
    let n = unit(normal)?;
    let authored = unit(direction)?;
    let residual = dot(n, authored);
    if residual.abs() > 1e-12 {
        return Err(invalid(
            "clothoid start direction must lie in its plane (normalized absolute dot <=1e-12)",
        ));
    }
    let u = unit(std::array::from_fn(|k| authored[k] - residual * n[k]))?;
    let v = unit(cross(n, u))?;
    Ok(Frame { u, v, n })
}
struct Domain {
    a: f64,
    b: f64,
    subdivisions: usize,
}
fn domain(length: f64, k0: f64, k1: f64, segments: u32) -> Result<Domain, ModelError> {
    if !length.is_finite() || length <= 0. || !k0.is_finite() || !k1.is_finite() {
        return Err(invalid(
            "clothoid requires positive finite length and finite signed curvatures",
        ));
    }
    if !(2..=512).contains(&segments) {
        return Err(unsupported("clothoid requires 2..512 arc-length intervals"));
    }
    let a = k0 * length;
    let b = k1 * length;
    if !a.is_finite() || !b.is_finite() || a.abs().max(b.abs()) > std::f64::consts::TAU {
        return Err(unsupported(
            "clothoid requires absolute endpoint curvature times length <=2*pi",
        ));
    }
    if k0 == k1 && a.abs() == std::f64::consts::TAU {
        return Err(invalid(
            "clothoid constant full-turn circle is closed; an open path is required",
        ));
    }
    if (k0 != 0. && a == 0.) || (k1 != 0. && b == 0.) {
        return Err(invalid(
            "clothoid curvature loses angular variation at f64 precision",
        ));
    }
    let q = a.abs().max(b.abs());
    if q / f64::from(segments) > std::f64::consts::PI / 16. {
        return Err(unsupported(
            "clothoid maximum turn per interval exceeds pi/16; increase segments",
        ));
    }
    if k0 == k1 {
        return Ok(Domain {
            a,
            b,
            subdivisions: 0,
        });
    }
    // In normalized arc length t, f=exp(i*(a*t+(b-a)*t²/2)).
    // |f''''| <=q⁴+6q²|b-a|+3|b-a|². Composite Simpson error <=M4/(180*n⁴).
    // A factor2 gives conservative resolution headroom; this is not a general
    // floating arithmetic certificate. The bounded domain makes M4 finite.
    let delta = (b - a).abs();
    let q2 = q * q;
    let derivative4 = q2 * q2 + 6. * q2 * delta + 3. * delta * delta;
    let mut subdivisions = 2usize;
    loop {
        let total = segments as usize * subdivisions;
        if total > MAX_STEPS {
            return Err(unsupported(
                "clothoid quadrature work exceeds 4096 subintervals",
            ));
        }
        let error = 2. * derivative4 / (180. * (total as f64).powi(4));
        if error <= RELATIVE_TRUNCATION {
            break;
        }
        subdivisions += 2;
    }
    Ok(Domain { a, b, subdivisions })
}
fn sinc(x: f64) -> f64 {
    if x == 0. {
        1.
    } else {
        x.sin() / x
    }
}
fn compensated_add(sum: &mut f64, correction: &mut f64, value: f64) {
    let next = value - *correction;
    let total = *sum + next;
    *correction = (total - *sum) - next;
    *sum = total;
}
#[derive(Default)]
struct Prefix {
    integrals: Vec<[f64; 2]>,
    directions: Vec<[f64; 2]>,
}
fn station_parameter(i: u32, segments: u32) -> f64 {
    f64::from(i) / f64::from(segments)
}
fn station_distance(length: f64, i: u32, segments: u32) -> f64 {
    if i == segments {
        length
    } else {
        length * station_parameter(i, segments)
    }
}
fn direction(d: &Domain, t: f64) -> [f64; 2] {
    let angle = t * (d.a + 0.5 * (d.b - d.a) * t);
    let (s, c) = angle.sin_cos();
    [c, s]
}
fn analytic_axis(frame: &Frame, d: &Domain, t: f64) -> Result<V, ModelError> {
    let [c, s] = direction(d, t);
    unit(std::array::from_fn(|k| c * frame.u[k] + s * frame.v[k]))
}
fn local(
    length: f64,
    k0: f64,
    k1: f64,
    segments: u32,
    d: &Domain,
    mut prefix: Option<&mut Prefix>,
) -> Vec<[f64; 2]> {
    let mut result = Vec::with_capacity(segments as usize + 1);
    result.push([0., 0.]);
    if k0 == k1 {
        for i in 1..=segments {
            let s = station_distance(length, i, segments);
            if k0 == 0. {
                result.push([s, 0.]);
            } else {
                let angle = d.a * station_parameter(i, segments);
                let half = angle * 0.5;
                // Stable straight limit; 1-cos(angle) would erase tiny curvature.
                result.push([s * sinc(angle), s * half * sinc(half).powi(2)]);
            }
        }
        return result;
    }
    let total = segments as usize * d.subdivisions;
    let mut sum = [0.; 2];
    let mut corrections = [0.; 2];
    let evaluate = |i: usize| direction(d, i as f64 / total as f64);
    let mut previous = evaluate(0);
    if let Some(cache) = prefix.as_mut() {
        cache.integrals.push([0.; 2]);
        cache.directions.push(previous);
    }
    for pair in 0..total / 2 {
        let middle = evaluate(2 * pair + 1);
        let last = evaluate(2 * pair + 2);
        for k in 0..2 {
            let value = (previous[k] + 4. * middle[k] + last[k]) / (3. * total as f64);
            compensated_add(&mut sum[k], &mut corrections[k], value);
        }
        previous = last;
        if let Some(cache) = prefix.as_mut() {
            cache.integrals.push(sum);
            cache.directions.push(last);
        }
        if (2 * pair + 2) % d.subdivisions == 0 {
            result.push([length * sum[0], length * sum[1]]);
        }
    }
    result
}
fn transverse_scale(local: &[[f64; 2]], curved: bool) -> Result<f64, ModelError> {
    if !curved {
        return Ok(0.);
    }
    let scale = local.iter().map(|p| p[1].abs()).fold(0., f64::max);
    if curved && scale == 0. {
        return Err(invalid(
            "clothoid transverse variation collapses at f64 precision",
        ));
    }
    Ok(scale)
}

fn place(
    start: V,
    f: &Frame,
    target: [f64; 2],
    length: f64,
    sag: f64,
    first: bool,
) -> Result<V, ModelError> {
    let point = if first {
        start
    } else {
        std::array::from_fn(|k| start[k] + target[0] * f.u[k] + target[1] * f.v[k])
    };
    let recovered = sub(point, start);
    let desired = std::array::from_fn(|k| target[0] * f.u[k] + target[1] * f.v[k]);
    if point.iter().any(|x| !x.is_finite())
        || norm(sub(recovered, desired)) / length > AUTHORED_POINT_ERROR
        || (sag > 0. && (dot(recovered, f.v) / sag - target[1] / sag).abs() > AUTHORED_POINT_ERROR)
    {
        return Err(invalid(
            "clothoid start/basis loses authored local or transverse offsets at f64 precision",
        ));
    }
    Ok(point)
}
fn chord_resolved(f: &Frame, a: [f64; 2], b: [f64; 2], pa: V, pb: V, distinct: bool) -> bool {
    let delta = [b[0] - a[0], b[1] - a[1]];
    let desired = std::array::from_fn(|k| delta[0] * f.u[k] + delta[1] * f.v[k]);
    let placed = sub(pb, pa);
    let exceeds = norm(sub(placed, desired)) / norm(desired) > AUTHORED_CHORD_ERROR;
    (!distinct || (norm(desired) != 0. && norm(placed) != 0.)) && !exceeds
}
struct PreparedPath {
    source: Path,
    frame: Frame,
    domain: Domain,
    targets: Vec<[f64; 2]>,
    sag: f64,
}
#[allow(clippy::too_many_arguments)]
fn prepare(
    start: V,
    start_direction: V,
    normal: V,
    length: f64,
    k0: f64,
    k1: f64,
    segments: u32,
    prefix: Option<&mut Prefix>,
) -> Result<PreparedPath, ModelError> {
    let frame = frame(start, start_direction, normal)?;
    let domain = domain(length, k0, k1, segments)?;
    let targets = local(length, k0, k1, segments, &domain, prefix);
    let sag = transverse_scale(&targets, k0 != 0. || k1 != 0.)?;
    let mut points = Vec::with_capacity(targets.len());
    for (i, &target) in targets.iter().enumerate() {
        points.push(place(start, &frame, target, length, sag, i == 0)?);
    }
    for (a, b) in targets.windows(2).zip(points.windows(2)) {
        if !chord_resolved(&frame, a[0], a[1], b[0], b[1], false) {
            return Err(invalid(
                "clothoid placement loses authored chords at f64 precision",
            ));
        }
    }
    let source = Path { points };
    crate::authored_path::validate(&source)?;
    Ok(PreparedPath {
        source,
        frame,
        domain,
        targets,
        sag,
    })
}

/// Construct an open planar clothoid. Curvature varies linearly from k0 to k1
/// over positive physical arc length. Positive curvature turns toward normal×u.
/// Accepts 2 through 512 intervals. The maximum absolute curvature times
/// length is bounded by 2π overall and by π/16 per interval. Varying curvature
/// uses at most 4096 Simpson subintervals with a truncation bound of 1e-12 times
/// the path length. Straight and constant-curvature paths use closed forms.
#[allow(clippy::too_many_arguments)]
pub fn path(
    start: V,
    start_direction: V,
    normal: V,
    length: f64,
    start_curvature: f64,
    end_curvature: f64,
    segments: u32,
) -> Result<Path, ModelError> {
    Ok(prepare(
        start,
        start_direction,
        normal,
        length,
        start_curvature,
        end_curvature,
        segments,
        None,
    )?
    .source)
}

/// Check ordinary represented stations against original authored f64 targets,
/// not rounded originals. Point displacement <=2e-6*length, local chord-vector
/// error <=2e-5*authored chord, transverse error <=2e-6*authored sag. Tiny nonzero
/// curvature may therefore reject at large translations instead of flattening.
#[allow(clippy::too_many_arguments)]
pub fn validate_ordinary(
    authored: &Path,
    represented: &Path,
    start: V,
    start_direction: V,
    normal: V,
    length: f64,
    start_curvature: f64,
    end_curvature: f64,
) -> Result<(), ModelError> {
    crate::authored_path::validate(authored)?;
    crate::authored_path::validate(represented)?;
    if authored.points.len() != represented.points.len() {
        return Err(invalid("clothoid ordinary station count changed"));
    }
    let segments = (authored.points.len() - 1) as u32;
    let f = frame(start, start_direction, normal)?;
    domain(length, start_curvature, end_curvature, segments)?;
    let local = authored
        .points
        .iter()
        .map(|&p| {
            let offset = sub(p, start);
            [dot(offset, f.u), dot(offset, f.v)]
        })
        .collect::<Vec<_>>();
    let sag = transverse_scale(&local, start_curvature != 0. || end_curvature != 0.)?;
    for (&target, &placed) in authored.points.iter().zip(&represented.points) {
        if placed
            .iter()
            .any(|&x| !x.is_finite() || x != f64::from(x as f32))
        {
            return Err(invalid(
                "clothoid ordinary points must be widened represented f32 values",
            ));
        }
        let error = sub(placed, target);
        if norm(error) / length > ORDINARY_POINT_ERROR
            || (sag > 0. && (dot(error, f.v) / sag).abs() > ORDINARY_POINT_ERROR)
        {
            return Err(invalid(
                "clothoid ordinary placement loses original f64 stations or transverse variation",
            ));
        }
        // The normal residual remains bounded by the same original-vector norm;
        // reading it explicitly keeps the authored plane part of this contract.
        if dot(error, f.n).abs() / length > ORDINARY_POINT_ERROR {
            return Err(invalid(
                "clothoid ordinary placement leaves its authored plane",
            ));
        }
    }
    for (source, placed) in authored
        .points
        .windows(2)
        .zip(represented.points.windows(2))
    {
        let chord = sub(source[1], source[0]);
        let lowered = sub(placed[1], placed[0]);
        if norm(sub(lowered, chord)) / norm(chord) > ORDINARY_CHORD_ERROR {
            return Err(invalid(
                "clothoid ordinary placement loses original f64 chord resolution",
            ));
        }
    }
    Ok(())
}

/// Analytic unit forward axes at the same uniform physical arc-length stations
/// as path(). Uses the identical authored frame/domain and heading law. No
/// endpoint/chord inference or ordinary f32 rounding is performed here.
#[allow(clippy::too_many_arguments)]
pub fn station_tangents(
    start: V,
    start_direction: V,
    normal: V,
    length: f64,
    start_curvature: f64,
    end_curvature: f64,
    segments: u32,
) -> Result<Vec<V>, ModelError> {
    let f = frame(start, start_direction, normal)?;
    let d = domain(length, start_curvature, end_curvature, segments)?;
    (0..=segments)
        .map(|i| analytic_axis(&f, &d, station_parameter(i, segments)))
        .collect()
}

/// Validated reusable ideal-arc-length sampler. Original uniform stations and
/// endpoints remain exactly consistent with path(); query distances are not
/// replaced by polyline chord distances. Construction validates the source once.
pub struct Sampler {
    start: V,
    frame: Frame,
    length: f64,
    k0: f64,
    k1: f64,
    domain: Domain,
    source: Path,
    distances: Vec<f64>,
    sag: f64,
    targets: Vec<[f64; 2]>,
    prefix: Prefix,
}
impl Sampler {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        start: V,
        start_direction: V,
        normal: V,
        length: f64,
        start_curvature: f64,
        end_curvature: f64,
        segments: u32,
    ) -> Result<Self, ModelError> {
        let mut prefix = Prefix::default();
        let prepared = prepare(
            start,
            start_direction,
            normal,
            length,
            start_curvature,
            end_curvature,
            segments,
            Some(&mut prefix),
        )?;
        let distances = (0..=segments)
            .map(|i| station_distance(length, i, segments))
            .collect();
        Ok(Self {
            start,
            frame: prepared.frame,
            length,
            k0: start_curvature,
            k1: end_curvature,
            domain: prepared.domain,
            source: prepared.source,
            distances,
            sag: prepared.sag,
            targets: prepared.targets,
            prefix,
        })
    }

    /// Original authored uniform stations; no resampling or publication.
    pub fn points(&self) -> &[[f64; 3]] {
        &self.source.points
    }

    pub fn length(&self) -> f64 {
        self.length
    }
    pub fn plane_normal(&self) -> V {
        self.frame.n
    }
    fn local_at(&self, distance: f64) -> [f64; 2] {
        if self.k0 == self.k1 {
            if self.k0 == 0. {
                return [distance, 0.];
            }
            let angle = self.domain.a * (distance / self.length);
            let half = angle * 0.5;
            return [distance * sinc(angle), distance * half * sinc(half).powi(2)];
        }
        let t = distance / self.length;
        let total = (self.prefix.integrals.len() - 1) * 2;
        let mut pair =
            ((t * total as f64 * 0.5).floor() as usize).min(self.prefix.integrals.len() - 1);
        // Correct a rounded index at a grid boundary; never snap the request.
        while pair > 0 && (2 * pair) as f64 / total as f64 > t {
            pair -= 1;
        }
        while pair + 1 < self.prefix.integrals.len() && (2 * (pair + 1)) as f64 / total as f64 <= t
        {
            pair += 1;
        }
        let t0 = (2 * pair) as f64 / total as f64;
        let width = t - t0;
        if width == 0. {
            return self.prefix.integrals[pair].map(|v| v * self.length);
        }
        let middle = direction(&self.domain, t0 + width * 0.5);
        let last = direction(&self.domain, t);
        std::array::from_fn(|k| {
            self.length
                * (self.prefix.integrals[pair][k]
                    + width * (self.prefix.directions[pair][k] + 4. * middle[k] + last[k]) / 6.)
        })
    }
    /// Evaluate up to 1024 finite, nondecreasing ideal distances in `0..=length`.
    /// The output retains input order and duplicates. An empty query is valid.
    /// Each off-grid distance reuses prefix quadrature and needs at most two
    /// further evaluations of the local direction.
    pub fn evaluate_many(
        &self,
        distances: &[f64],
    ) -> Result<Vec<crate::authored_path::Station>, ModelError> {
        if distances.len() > 1024
            || distances
                .iter()
                .any(|s| !s.is_finite() || *s < 0. || *s > self.length)
            || distances.windows(2).any(|w| w[0] > w[1])
        {
            return Err(invalid(
                "clothoid samples require at most 1024 finite, sorted ideal distances in 0..=length",
            ));
        }
        let mut out = Vec::<crate::authored_path::Station>::with_capacity(distances.len());
        let mut previous_local: Option<[f64; 2]> = None;
        for &distance in distances {
            if let Some(previous) = out.last().filter(|s| s.distance == distance) {
                let mut repeated = previous.clone();
                repeated.distance = distance;
                out.push(repeated);
                continue;
            }
            let uniform = if distance == 0. {
                Some(0)
            } else if distance == self.length {
                Some(self.source.points.len() - 1)
            } else {
                self.distances
                    .binary_search_by(|s| s.total_cmp(&distance))
                    .ok()
            };
            let (local_target, position) = if let Some(index) = uniform {
                (self.targets[index], self.source.points[index])
            } else {
                let target = self.local_at(distance);
                let point = place(
                    self.start,
                    &self.frame,
                    target,
                    self.length,
                    self.sag,
                    false,
                )?;
                (target, point)
            };
            if let (Some(previous), Some(local)) = (out.last(), previous_local) {
                if !chord_resolved(
                    &self.frame,
                    local,
                    local_target,
                    previous.position,
                    position,
                    true,
                ) {
                    return Err(invalid(
                        "clothoid distinct requested stations lose local chord resolution at f64 precision",
                    ));
                }
            }
            previous_local = Some(local_target);
            let t = uniform.map_or(distance / self.length, |i| {
                station_parameter(i as u32, (self.source.points.len() - 1) as u32)
            });
            let tangent = analytic_axis(&self.frame, &self.domain, t)?;
            out.push(crate::authored_path::Station {
                position,
                tangent,
                distance,
            });
        }
        Ok(out)
    }
}
