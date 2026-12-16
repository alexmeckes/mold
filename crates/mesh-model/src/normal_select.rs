//! Deterministic face-selection queries by logical face normal.
use crate::{FaceId, ModelError, PolyMesh, cross, dot, invalid, sub, validate};

// Preserve the established division arithmetic for well-scaled directions.
// Only squared norms which overflow, underflow or become subnormal need scaling.
fn normal_query_direction(direction: [f64; 3]) -> Option<[f64; 3]> {
    if direction.iter().any(|value| !value.is_finite()) {
        return None;
    }
    let squared = dot(direction, direction);
    if squared.is_normal() {
        let length = squared.sqrt();
        return Some(direction.map(|value| value / length));
    }
    let scale = direction.iter().map(|value| value.abs()).fold(0., f64::max);
    if scale == 0. {
        return None;
    }
    // A power-of-two divisor rescales finite binary inputs exactly. Using the
    // largest component itself would introduce an extra rounding step and can
    // move an inclusive angular threshold by one ULP under dyadic rescaling.
    let exponent = scale.to_bits() & 0x7ff0_0000_0000_0000;
    let scale = if exponent == 0 {
        f64::MIN_POSITIVE
    } else {
        f64::from_bits(exponent)
    };
    let scaled = direction.map(|value| value / scale);
    let length = dot(scaled, scaled).sqrt();
    Some(scaled.map(|value| value / length))
}

/// Deterministic metadata query over validated logical face normals. This does
/// not execute geometry; documents can persist the query instead of resolved IDs.
pub fn select_normal(
    m: &PolyMesh,
    direction: [f64; 3],
    min_dot: f64,
) -> Result<Vec<FaceId>, ModelError> {
    let direction = normal_query_direction(direction);
    if direction.is_none() || !min_dot.is_finite() || !(-1.0..=1.0).contains(&min_dot) {
        return Err(invalid(
            "normal query requires finite nonzero direction and min_dot in [-1,1]",
        ));
    }
    validate(m)?;
    let direction = direction.expect("validated finite nonzero query direction");
    let mut selected = vec![];
    for (&id, f) in &m.faces {
        let origin = m.vertices[&f.vertices[0]];
        let mut normal = [0.; 3];
        let outer = f.ring_ranges()?[0].clone();
        for pair in f.vertices[outer.start + 1..outer.end].windows(2) {
            let contribution = cross(
                sub(m.vertices[&pair[0]], origin),
                sub(m.vertices[&pair[1]], origin),
            );
            for k in 0..3 {
                normal[k] += contribution[k];
            }
        }
        let length = dot(normal, normal).sqrt();
        if dot(normal.map(|x| x / length), direction) >= min_dot {
            selected.push(id);
        }
    }
    Ok(selected)
}

/// Descriptive alias for callers outside the document command protocol.
pub fn select_faces_by_normal(
    m: &PolyMesh,
    direction: [f64; 3],
    min_dot: f64,
) -> Result<Vec<FaceId>, ModelError> {
    select_normal(m, direction, min_dot)
}

#[cfg(test)]
mod normal_query_scaling_tests {
    use super::*;
    #[test]
    fn normal_query_well_scaled_direction_bits_match_established_arithmetic() {
        for direction in [
            [0., 0., 1.],
            [3., -4., 12.],
            [0.1, -7., 2.],
            [1e-100, -1e-100, 0.],
            [1e100, 1e100, 1e100],
            [f64::MIN_POSITIVE.sqrt(), 0., 0.],
        ] {
            let squared = dot(direction, direction);
            assert!(squared.is_normal());
            let expected = direction.map(|value| value / squared.sqrt());
            assert_eq!(
                normal_query_direction(direction).unwrap().map(f64::to_bits),
                expected.map(f64::to_bits)
            );
        }
    }
    #[test]
    fn normal_query_scaled_direction_does_not_use_inaccurate_subnormal_squared_norm() {
        let expected = [1., 1., 0.].map(|value| value / 2_f64.sqrt());
        let subnormal_squared = dot([1e-160, 1e-160, 0.], [1e-160, 1e-160, 0.]);
        assert!(subnormal_squared.is_subnormal());
        for value in [f64::from_bits(1), 1e-300, 1e-160, 1e300, f64::MAX] {
            let actual = normal_query_direction([value, value, 0.]).unwrap();
            // Non-dyadic magnitudes can round the scaled squared norm by one
            // ULP; exact threshold invariance is covered for dyadic rescaling.
            for (actual, expected) in actual.into_iter().zip(expected) {
                assert!(actual.to_bits().abs_diff(expected.to_bits()) <= 1);
            }
        }
        for direction in [
            [0.; 3],
            [-0.; 3],
            [f64::NAN, 0., 1.],
            [0., f64::INFINITY, 1.],
        ] {
            assert!(normal_query_direction(direction).is_none());
        }
    }
}
