//! Bounded sampled catenaries with authored analytic length and explicit chord deficit.
//!
//! Samples are uniform in horizontal span, not analytic or polyline arc length.
//! Endpoints are retained exactly. This is a static curve constructor, not a
//! tension simulation, obstacle router, or continuous swept-surface certificate.
use crate::{ModelError, authored_path::Path, invalid, unsupported};

type Point = [f64; 3];
pub const MIN_RELATIVE_SLACK: f64 = 1e-8;
pub const MAX_LENGTH_RATIO: f64 = 2.;
pub const MIN_HORIZONTAL_FRACTION: f64 = 0.1;
const MAX_BISECTIONS: usize = 128;

fn norm(value: Point) -> f64 {
    value[0].hypot(value[1]).hypot(value[2])
}
fn subtract(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}
fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn unit(value: Point) -> Result<Point, ModelError> {
    if value.iter().any(|value| !value.is_finite()) {
        return Err(invalid(
            "catenary gravity direction must be finite and nonzero",
        ));
    }
    let scale = value.iter().map(|value| value.abs()).fold(0., f64::max);
    if scale == 0. {
        return Err(invalid(
            "catenary gravity direction must be finite and nonzero",
        ));
    }
    let scaled = value.map(|value| value / scale);
    let length = norm(scaled);
    Ok(scaled.map(|value| value / length))
}
struct Frame {
    delta: Point,
    up: Point,
    chord: f64,
    span: f64,
    horizontal_fraction: f64,
    height_fraction: f64,
    length_ratio: f64,
    slack: f64,
}
fn frame(
    start: Point,
    end: Point,
    gravity: Point,
    length: f64,
    deficit: f64,
) -> Result<Frame, ModelError> {
    if start.iter().chain(&end).any(|value| !value.is_finite())
        || !length.is_finite()
        || length <= 0.
        || !deficit.is_finite()
        || deficit <= 0.
    {
        return Err(invalid(
            "catenary requires finite anchors and finite positive length/max_chord_deficit",
        ));
    }
    let delta = subtract(end, start);
    let chord = norm(delta);
    if delta.iter().any(|value| !value.is_finite()) || !chord.is_finite() || chord == 0. {
        return Err(invalid(
            "catenary anchor separation must be finite and nonzero",
        ));
    }
    if length <= chord {
        return Err(invalid(
            "catenary length must be strictly greater than anchor separation",
        ));
    }
    let slack = (length - chord) / chord;
    let length_ratio = length / chord;
    if slack < MIN_RELATIVE_SLACK || length_ratio > MAX_LENGTH_RATIO {
        return Err(unsupported(
            "catenary requires relative slack >= 1e-8 and length/anchor separation <= 2",
        ));
    }
    let up = unit(gravity)?.map(|value| -value);
    // Work on a unit-scale displacement to avoid overflowing projection products.
    let direction = delta.map(|value| value / chord);
    let height_fraction = dot(direction, up);
    let horizontal = std::array::from_fn(|i| direction[i] - height_fraction * up[i]);
    let horizontal_fraction = norm(horizontal);
    if !horizontal_fraction.is_finite() || horizontal_fraction < MIN_HORIZONTAL_FRACTION {
        return Err(unsupported(
            "catenary horizontal separation must be at least 0.1 of anchor separation; vertical anchors are unsupported",
        ));
    }
    let span = chord * horizontal_fraction;
    if !span.is_finite() || span == 0. {
        return Err(invalid("catenary horizontal span is unresolved"));
    }
    Ok(Frame {
        delta,
        up,
        chord,
        span,
        horizontal_fraction,
        height_fraction,
        length_ratio,
        slack,
    })
}

/// sinh(q)/q - 1, evaluated without near-taut cancellation.
fn sinhc_minus_one(q: f64) -> f64 {
    if q < 0.25 {
        let square = q * q;
        let mut term = square / 6.;
        let mut sum = term;
        for n in 2..=12 {
            term *= square / f64::from((2 * n) * (2 * n + 1));
            sum += term;
        }
        sum
    } else {
        q.sinh() / q - 1.
    }
}
fn solve(frame: &Frame) -> Result<(f64, f64), ModelError> {
    let ratio = frame.length_ratio;
    let height = frame.height_fraction;
    let radial = ((ratio - height) * (ratio + height)).sqrt();
    // This positive difference avoids subtracting sqrt(L²-H²)/D and one.
    let excess = frame.slack * (ratio + 1.)
        / (frame.horizontal_fraction * (radial + frame.horizontal_fraction));
    if !excess.is_finite() || excess <= 0. {
        return Err(unsupported(
            "catenary inverse shape is numerically unresolved",
        ));
    }
    // sinh(q)/q strictly increases for q>0. The supported domain brackets q<8.
    let mut low = 0.;
    let mut high = 1.;
    while sinhc_minus_one(high) < excess && high < 8. {
        high *= 2.;
    }
    if sinhc_minus_one(high) < excess {
        return Err(unsupported(
            "catenary inverse shape exceeds its bounded solver domain",
        ));
    }
    let mut converged = false;
    for _ in 0..MAX_BISECTIONS {
        let middle = low + (high - low) / 2.;
        if middle == low || middle == high {
            converged = true;
            break;
        }
        if sinhc_minus_one(middle) < excess {
            low = middle;
        } else {
            high = middle;
        }
    }
    let q = low + (high - low) / 2.;
    if !converged || q <= 0. || (sinhc_minus_one(q) - excess).abs() > excess * 2e-12 {
        return Err(unsupported(
            "catenary inverse solve did not meet its bounded residual",
        ));
    }
    let m = (height / ratio).atanh();
    if !m.is_finite() {
        return Err(unsupported("catenary inverse height is unresolved"));
    }
    Ok((q, m))
}
/// Positive sag below the anchor chord, scaled by horizontal span.
/// The small-q formulation avoids erasing sag by subtracting almost equal coshes.
fn sag_fraction(q: f64, m: f64, t: f64) -> f64 {
    let r = 2. * t - 1.;
    m.cosh() * ((q * t).sinh() * (q * (1. - t)).sinh() / q)
        + 0.5 * m.sinh() * r * (sinhc_minus_one(q) - sinhc_minus_one((r * q).abs()))
}
fn chord_sum(path: &Path) -> Result<f64, ModelError> {
    let mut sum = 0.;
    let mut correction = 0.;
    for pair in path.points.windows(2) {
        let value = norm(subtract(pair[1], pair[0]));
        if !value.is_finite() || value <= 1e-12 {
            return Err(unsupported(
                "catenary sampled chords must be finite and exceed 1e-12",
            ));
        }
        let next = sum + value;
        correction += if sum.abs() >= value.abs() {
            (sum - next) + value
        } else {
            (value - next) + sum
        };
        sum = next;
    }
    let length = sum + correction;
    if !length.is_finite() {
        return Err(unsupported("catenary sampled chord sum is nonfinite"));
    }
    Ok(length)
}
fn check_deficit(
    path: &Path,
    length: f64,
    max_deficit: f64,
    roundoff: f64,
) -> Result<(), ModelError> {
    let measured = chord_sum(path)?;
    if length - measured > max_deficit {
        return Err(unsupported(
            "catenary sampled chord deficit exceeds max_chord_deficit",
        ));
    }
    if measured - length > roundoff * length {
        return Err(unsupported(
            "catenary represented chord length exceeds analytic length precision bound",
        ));
    }
    Ok(())
}

/// Sample an authored f64 static catenary once, retaining exact supplied anchors.
///
/// The bounded domain requires relative slack >=1e-8, length/separation <=2,
/// horizontal separation >=0.1 of separation, and 2..512 intervals. Vertical,
/// taut and ill-conditioned inputs reject. max_chord_deficit is a finite positive
/// absolute length bound, not permission to alter length, anchors or sampling.
/// Path.length diagnostics elsewhere continue to measure sampled chords.
pub fn path(
    start: Point,
    end: Point,
    gravity_direction: Point,
    length: f64,
    segments: u32,
    max_chord_deficit: f64,
) -> Result<Path, ModelError> {
    if !(2..=512).contains(&segments) {
        return Err(unsupported("catenary requires 2..512 sampled intervals"));
    }
    let frame = frame(start, end, gravity_direction, length, max_chord_deficit)?;
    let (q, m) = solve(&frame)?;
    let mut points = Vec::with_capacity(segments as usize + 1);
    let mut locals = Vec::with_capacity(segments as usize + 1);
    let mut sags = Vec::with_capacity(segments as usize + 1);
    for index in 0..=segments {
        let t = f64::from(index) / f64::from(segments);
        let sag = if index == 0 || index == segments {
            0.
        } else {
            frame.span * sag_fraction(q, m, t)
        };
        if !sag.is_finite() || sag < 0. {
            return Err(unsupported("catenary local sag is nonfinite or inverted"));
        }
        let local = std::array::from_fn(|i| frame.delta[i] * t - frame.up[i] * sag);
        let placed = if index == 0 {
            start
        } else if index == segments {
            end
        } else {
            std::array::from_fn(|i| start[i] + local[i])
        };
        locals.push(local);
        sags.push(sag);
        points.push(placed);
    }
    let sag_scale = sags.iter().copied().fold(0., f64::max);
    if !sag_scale.is_finite() || sag_scale == 0. {
        return Err(unsupported("catenary sag is numerically unresolved"));
    }
    for (index, (point, local)) in points.iter().zip(&locals).enumerate() {
        let recovered = subtract(*point, start);
        let t = index as f64 / f64::from(segments);
        let baseline = std::array::from_fn(|i| start[i] + frame.delta[i] * t);
        let recovered_sag = subtract(*point, baseline);
        let expected_sag = frame.up.map(|value| -value * sags[index]);
        if point.iter().any(|value| !value.is_finite())
            || norm(subtract(recovered, *local)) > 1e-9 * frame.chord
            || norm(subtract(recovered_sag, expected_sag)) > 1e-9 * sag_scale
        {
            return Err(unsupported(
                "catenary placement loses local offsets or materially erodes sag at f64 precision",
            ));
        }
    }
    for (local, placed) in locals.windows(2).zip(points.windows(2)) {
        let expected = subtract(local[1], local[0]);
        if norm(subtract(subtract(placed[1], placed[0]), expected)) > 1e-9 * norm(expected) {
            return Err(unsupported(
                "catenary placement loses local chords at f64 precision",
            ));
        }
    }
    let path = Path { points };
    crate::authored_path::validate(&path)?;
    check_deficit(&path, length, max_chord_deficit, 1e-9)?;
    Ok(path)
}

/// Check ordinary lowering of an already accepted authored catenary, without
/// solving or resampling it. Both paths must correspond station-for-station.
/// Local offsets, individual chords and sag below the respective anchor chords
/// are checked; large coordinate magnitudes cannot hide materially flattened sag.
#[allow(clippy::too_many_arguments)]
pub fn validate_ordinary(
    authored: &Path,
    lowered: &Path,
    start: Point,
    end: Point,
    gravity_direction: Point,
    length: f64,
    max_chord_deficit: f64,
) -> Result<(), ModelError> {
    let frame = frame(start, end, gravity_direction, length, max_chord_deficit)?;
    if authored.points.len() != lowered.points.len()
        || !(3..=513).contains(&authored.points.len())
        || authored.points.first() != Some(&start)
        || authored.points.last() != Some(&end)
    {
        return Err(invalid(
            "catenary ordinary check requires corresponding complete source stations and exact authored anchors",
        ));
    }
    crate::authored_path::validate(lowered)?;
    let last = authored.points.len() - 1;
    let lower_start = lowered.points[0];
    let lower_delta = subtract(lowered.points[last], lower_start);
    let horizontal = std::array::from_fn(|i| {
        (frame.delta[i] / frame.chord - frame.up[i] * frame.height_fraction)
            / frame.horizontal_fraction
    });
    let normal = [
        horizontal[1] * frame.up[2] - horizontal[2] * frame.up[1],
        horizontal[2] * frame.up[0] - horizontal[0] * frame.up[2],
        horizontal[0] * frame.up[1] - horizontal[1] * frame.up[0],
    ];
    let transverse = |point: Point, origin: Point, delta: Point| {
        let relative = subtract(point, origin);
        // Rounding along the horizontal span changes the represented station's
        // parameter, not its sag. Remove its own anchor line at that parameter.
        let t = dot(relative, horizontal) / dot(delta, horizontal);
        let residual = std::array::from_fn(|i| relative[i] - delta[i] * t);
        [dot(residual, frame.up), dot(residual, normal)]
    };
    if dot(lower_delta, horizontal) <= 0. {
        return Err(unsupported(
            "catenary ordinary horizontal span is unresolved",
        ));
    }
    let deviations: Vec<_> = authored
        .points
        .iter()
        .map(|point| transverse(*point, start, frame.delta))
        .collect();
    let sag_scale = deviations
        .iter()
        .map(|value| value[0].abs())
        .fold(0., f64::max);
    if !sag_scale.is_finite() || sag_scale == 0. {
        return Err(unsupported("catenary authored sag is unresolved"));
    }
    for (index, (source, placed)) in authored.points.iter().zip(&lowered.points).enumerate() {
        let represented = transverse(*placed, lower_start, lower_delta);
        let transverse_error =
            (represented[0] - deviations[index][0]).hypot(represented[1] - deviations[index][1]);
        if norm(subtract(*source, *placed)) > 2e-6 * frame.chord
            || transverse_error > 2e-6 * sag_scale
        {
            return Err(unsupported(
                "catenary ordinary coordinates lose local position or materially erode sag",
            ));
        }
    }
    for (source, placed) in authored.points.windows(2).zip(lowered.points.windows(2)) {
        let chord = subtract(source[1], source[0]);
        if norm(subtract(subtract(placed[1], placed[0]), chord)) > 2e-5 * norm(chord) {
            return Err(unsupported(
                "catenary ordinary coordinates lose individual source chords",
            ));
        }
    }
    check_deficit(lowered, length, max_chord_deficit, 2e-6)
}
