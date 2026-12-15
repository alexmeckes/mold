//! Exact matched-traversal certificates for immutable f64 station subsequences.
use super::*;
use num_bigint::{BigInt, Sign};

// Every finite f64 is this integer times 2^-1074. Values have at most2098 bits;
// all cross-products below have bounded size (less than8500 bits). No rational
// division, rounded projection, squared-tolerance overflow or new dependency.
fn dyadic(value: f64) -> BigInt {
    let bits = value.to_bits();
    let exponent = (bits >> 52) & 2047;
    let mantissa = bits & 0x000f_ffff_ffff_ffff;
    let integer = if exponent == 0 {
        BigInt::from(mantissa)
    } else {
        BigInt::from(mantissa | (1 << 52)) << ((exponent - 1) as usize)
    };
    if bits >> 63 == 0 { integer } else { -integer }
}
type ExactPoint = [BigInt; 3];
fn exact(point: V) -> ExactPoint {
    point.map(dyadic)
}
fn delta(a: &ExactPoint, b: &ExactPoint) -> ExactPoint {
    std::array::from_fn(|k| &a[k] - &b[k])
}
fn dot(a: &ExactPoint, b: &ExactPoint) -> BigInt {
    (0..3).map(|k| &a[k] * &b[k]).sum()
}
fn same_bits(a: V, b: V) -> bool {
    a.into_iter()
        .zip(b)
        .all(|(a, b)| a.to_bits() == b.to_bits())
}
fn tolerance_squared(tolerance: f64) -> Result<BigInt, ModelError> {
    if !tolerance.is_finite() || tolerance < 0. {
        return Err(invalid(
            "path simplification max_deviation must be finite and nonnegative",
        ));
    }
    let value = dyadic(tolerance);
    Ok(&value * &value)
}

/// Endpoint parameters are exactly0/1, even when represented endpoints moved.
/// Interior parameters are the exact clamped orthogonal projections, in traversal
/// order. Their common denominator is |B-A|². The squared-distance numerator is
/// |P-A|²|B-A|² -2q(P-A)·(B-A)+q², where q is the clamped dot product.
/// Convexity bounds each interpolated residual on every original segment; the
/// monotone parameters traverse the entire shortcut, certifying both directions.
fn shortcut(
    source: &[ExactPoint],
    start: usize,
    end: usize,
    a: &ExactPoint,
    b: &ExactPoint,
    tolerance2: &BigInt,
    checks: &mut usize,
) -> bool {
    let direction = delta(b, a);
    let length2 = dot(&direction, &direction);
    if length2.sign() != Sign::Plus {
        return false;
    }
    *checks += 2;
    let first = delta(&source[start], a);
    let last = delta(&source[end], b);
    if dot(&first, &first) > *tolerance2 || dot(&last, &last) > *tolerance2 {
        return false;
    }
    let bound = tolerance2 * &length2;
    let mut previous = BigInt::from(0);
    for point in &source[start + 1..end] {
        *checks += 1;
        let offset = delta(point, a);
        let projection = dot(&offset, &direction);
        let clamped = if projection.sign() == Sign::Minus {
            BigInt::from(0)
        } else if projection > length2 {
            length2.clone()
        } else {
            projection.clone()
        };
        if clamped < previous {
            return false;
        }
        let distance = dot(&offset, &offset) * &length2 - BigInt::from(2) * &clamped * projection
            + &clamped * &clamped;
        if distance > bound {
            return false;
        }
        previous = clamped;
    }
    true
}

/// Deterministic bounded simplification of an already sampled open path.
///
/// Returns only original stations, including exact endpoint bits. Midpoint
/// subdivision accepts each shortcut only with an exact continuous bidirectional
/// matched-traversal deviation certificate. No station-count optimum or bound
/// against an unsampled analytic source is promised. Endpoint-chord preservation
/// additionally retains source stations1 and n-2. Output must pass all unchanged
/// sampled-path guards. The strict ordinary f32 publication boundary is separate;
/// use validate_simplified_representation against the ORIGINAL f64 path there.
pub fn simplify(
    path: &Path,
    max_deviation: f64,
    max_stations: u32,
    preserve_endpoint_chords: bool,
) -> Result<Path, ModelError> {
    let tolerance2 = tolerance_squared(max_deviation)?;
    if !(2..=513).contains(&max_stations) {
        return Err(unsupported(
            "path simplification max_stations must be 2..513",
        ));
    }
    validate(path)?;
    let n = path.points.len();
    let source = path.points.iter().copied().map(exact).collect::<Vec<_>>();
    let mut retained = vec![false; n];
    retained[0] = true;
    retained[n - 1] = true;
    if preserve_endpoint_chords {
        retained[1] = true;
        retained[n - 2] = true;
    }
    let anchors = retained
        .iter()
        .enumerate()
        .filter_map(|(i, &keep)| keep.then_some(i))
        .collect::<Vec<_>>();
    let mut pending = anchors
        .windows(2)
        .rev()
        .map(|w| (w[0], w[1]))
        .collect::<Vec<_>>();
    let mut checks = 0;
    // With <=512 source edges, balanced splitting has <=9 checked levels.
    // At level l, at most512 interior-edge units plus2^l endpoint overhead
    // are visited: <=512*9+511=5119 source-point checks, including endpoints.
    // The fixed conservative cap is513*ceil(log2(513))=5130. Existing input/
    // output path validation retains its own unchanged bounded work.
    let check_limit = 513 * 10;
    while let Some((start, end)) = pending.pop() {
        if end == start + 1 {
            continue;
        }
        if shortcut(
            &source,
            start,
            end,
            &source[start],
            &source[end],
            &tolerance2,
            &mut checks,
        ) {
            continue;
        }
        let middle = start + (end - start) / 2;
        retained[middle] = true;
        pending.push((middle, end));
        pending.push((start, middle));
    }
    if checks > check_limit {
        return Err(unsupported(
            "path simplification exact comparison budget exceeded",
        ));
    }
    let points = path
        .points
        .iter()
        .zip(retained)
        .filter_map(|(&p, keep)| keep.then_some(p))
        .collect::<Vec<_>>();
    if points.len() > max_stations as usize {
        return Err(unsupported(format!(
            "path simplification deterministic subdivision retained {} stations, exceeding max_stations {}; no smaller-subsequence optimality is claimed",
            points.len(),
            max_stations
        )));
    }
    let result = Path { points };
    validate(&result).map_err(|error| {
        invalid(format!(
            "simplified path violates inherited path validity: {error}"
        ))
    })?;
    Ok(result)
}

/// Certify the represented reduced path against the ORIGINAL authored f64 source.
///
/// `simplified` must be a bit-identical ordered source subsequence with original
/// endpoints; `represented` has one station per simplified station. A single
/// linear subsequence lookup identifies the matched intervals. Exact projection
/// checks force endpoint correspondence parameters0/1 and endpoint distances,
/// so rounding cannot consume an unreported extra error allowance. This may
/// conservatively reject an otherwise approximable path; it never rounds targets.
pub fn validate_simplified_representation(
    source: &Path,
    simplified: &Path,
    represented: &Path,
    max_deviation: f64,
) -> Result<(), ModelError> {
    let tolerance2 = tolerance_squared(max_deviation)?;
    validate(source)?;
    validate(simplified)?;
    validate(represented)?;
    if simplified.points.len() != represented.points.len()
        || !same_bits(source.points[0], simplified.points[0])
        || !same_bits(
            *source.points.last().unwrap(),
            *simplified.points.last().unwrap(),
        )
    {
        return Err(invalid(
            "simplified representation requires matching station counts and exact source endpoints",
        ));
    }
    let mut indices = Vec::with_capacity(simplified.points.len());
    let mut cursor = 0;
    for &point in &simplified.points {
        while cursor < source.points.len() && !same_bits(point, source.points[cursor]) {
            cursor += 1;
        }
        if cursor == source.points.len() {
            return Err(invalid(
                "simplified path must be a bit-identical ordered source subsequence",
            ));
        }
        indices.push(cursor);
        cursor += 1;
    }
    let original = source.points.iter().copied().map(exact).collect::<Vec<_>>();
    let lowered = represented
        .points
        .iter()
        .copied()
        .map(exact)
        .collect::<Vec<_>>();
    let mut checks = 0;
    for (edge, interval) in indices.windows(2).enumerate() {
        if !shortcut(
            &original,
            interval[0],
            interval[1],
            &lowered[edge],
            &lowered[edge + 1],
            &tolerance2,
            &mut checks,
        ) {
            return Err(invalid(format!(
                "represented simplified chord {edge} exceeds max_deviation or loses monotone matched traversal against original f64 source"
            )));
        }
    }
    Ok(())
}
