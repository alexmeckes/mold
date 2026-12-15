//! Certified floating filter; the independent BigInt predicate remains the oracle.
use crate::{KernelError, invalid};

// Shewchuk, Adaptive Precision Floating-Point Arithmetic and Fast Robust
// Geometric Predicates, public predicates.c (exactinit and orient2d):
// https://www.cs.cmu.edu/afs/cs/project/quake/public/code/predicates.c
// ccwerrboundA = (3 + 16*u)*u, where u = 2^-53 for binary64 round-to-nearest.
// We use abs(left)+abs(right), which is >= the source's sign-dependent detsum,
// and STRICT >; uncertainty (including zero) always falls back to exact BigInt.
const UNIT_ROUNDOFF: f64 = f64::EPSILON * 0.5;
const CCW_ERRBOUND_A: f64 = (3.0 + 16.0 * UNIT_ROUNDOFF) * UNIT_ROUNDOFF;

/// Returns a sign only when the binary64 error bound certifies it.
/// Caller guarantees finite binary32 inputs. Conversion to binary64 is exact.
/// Nonzero rounded coordinate differences are >=2^-149 and <2^129, so their
/// nonzero products lie in [2^-298,2^258); sums and the error-bound product
/// are also safely normal binary64. Thus no overflow/underflow invalidates the
/// bound, even for binary32 subnormals or widely separated coordinate exponents.
/// Ordinary separate operations only: no fast-math or explicit fused mul_add.
fn certified_sign(a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> Option<i8> {
    let acx = f64::from(a[0]) - f64::from(c[0]);
    let bcy = f64::from(b[1]) - f64::from(c[1]);
    let acy = f64::from(a[1]) - f64::from(c[1]);
    let bcx = f64::from(b[0]) - f64::from(c[0]);
    let left = acx * bcy;
    let right = acy * bcx;
    let det = left - right;
    let bound = CCW_ERRBOUND_A * (left.abs() + right.abs());
    if det.abs() > bound {
        Some(if det > 0.0 { 1 } else { -1 })
    } else {
        None
    }
}
/// Exact orientation of three represented f32 points, using a certified binary64
/// sign when available and the independent integer predicate for all uncertain signs.
pub fn orient2d_filtered(a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> Result<i8, KernelError> {
    if a.into_iter().chain(b).chain(c).any(|v| !v.is_finite()) {
        return Err(invalid("nonfinite predicate input"));
    }
    match certified_sign(a, b, c) {
        Some(sign) => Ok(sign),
        None => crate::orient2d(a, b, c),
    }
}
/// Same semantics as triangle_degenerate, including false on nonfinite input.
pub(crate) fn triangle_degenerate_filtered(p: [[f32; 3]; 3]) -> bool {
    [(0, 1), (0, 2), (1, 2)].into_iter().all(|(x, y)| {
        orient2d_filtered([p[0][x], p[0][y]], [p[1][x], p[1][y]], [p[2][x], p[2][y]])
            .is_ok_and(|sign| sign == 0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn compare(a: [f32; 2], b: [f32; 2], c: [f32; 2]) {
        assert_eq!(
            orient2d_filtered(a, b, c).unwrap(),
            crate::orient2d(a, b, c).unwrap(),
            "{a:?} {b:?} {c:?}"
        );
    }
    #[test]
    fn certifies_clear_sign_and_falls_back_for_nonzero_cancellation_and_zero() {
        assert_eq!(certified_sign([0., 0.], [1., 0.], [0., 1.]), Some(1));
        let a = [1., 1.];
        let b = [f32::MAX, f32::MAX];
        let c = [0., f32::from_bits(1)];
        assert_eq!(certified_sign(a, b, c), None);
        assert_ne!(crate::orient2d(a, b, c).unwrap(), 0);
        compare(a, b, c);
        compare(b, a, c);
        assert_eq!(certified_sign([0., 0.], [1., 1.], [2., 2.]), None);
        compare([0., 0.], [1., 1.], [2., 2.]);
    }
    #[test]
    fn adversarial_subnormal_translated_and_near_collinear_inputs() {
        let tiny = f32::from_bits(1);
        let next = f32::from_bits(1f32.to_bits() + 1);
        let large = 2f32.powi(100);
        let large_next = f32::from_bits(large.to_bits() + 1);
        for (a, b, c) in [
            ([0., 0.], [tiny, 0.], [0., tiny]),
            ([-tiny, tiny], [tiny, -tiny], [tiny, tiny]),
            ([1., 1.], [next, 1.], [1., next]),
            ([large, large], [large_next, large], [large, large_next]),
            (
                [1., 1.],
                [next, next],
                [2., f32::from_bits(2f32.to_bits() + 1)],
            ),
            ([f32::MAX, -f32::MAX], [-f32::MAX, f32::MAX], [tiny, -tiny]),
            ([-0., 0.], [0., -0.], [tiny, tiny]),
        ] {
            compare(a, b, c);
            compare(a, c, b);
        }
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(orient2d_filtered([bad, 0.], [0., 1.], [1., 0.]).is_err());
            let p = [[bad, 0., 0.], [0., 1., 0.], [1., 0., 0.]];
            assert_eq!(
                triangle_degenerate_filtered(p),
                crate::triangle_degenerate(p)
            );
        }
    }
    #[test]
    fn random_finite_bit_patterns_match_independent_bigint_oracle() {
        let mut seed = 0x8f23_61b4_75c9_02adu64;
        let mut next = || loop {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let v = f32::from_bits(seed as u32);
            if v.is_finite() {
                break v;
            }
        };
        for i in 0..20_000 {
            let a = [next(), next()];
            let b = [next(), next()];
            let c = if i % 7 == 0 { a } else { [next(), next()] };
            compare(a, b, c);
            let p = [
                [a[0], a[1], next()],
                [b[0], b[1], next()],
                [c[0], c[1], next()],
            ];
            assert_eq!(
                triangle_degenerate_filtered(p),
                crate::triangle_degenerate(p)
            );
        }
    }
}
