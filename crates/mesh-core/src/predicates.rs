//! Certified floating filter; the independent BigInt predicate remains the oracle.
use crate::{KernelError, invalid};

use std::cmp::Ordering;

// Shewchuk, Adaptive Precision Floating-Point Arithmetic and Fast Robust
// Geometric Predicates, public predicates.c (exactinit and orient2d):
// https://www.cs.cmu.edu/afs/cs/project/quake/public/code/predicates.c
// ccwerrboundA = (3 + 16*u)*u, where u = 2^-53 for binary64 round-to-nearest.
// We use abs(left)+abs(right), which is >= the source's sign-dependent detsum,
// and STRICT >; uncertainty (including zero) always falls back to exact tiers.
const UNIT_ROUNDOFF: f64 = f64::EPSILON * 0.5;
const CCW_ERRBOUND_A: f64 = (3.0 + 16.0 * UNIT_ROUNDOFF) * UNIT_ROUNDOFF;

// An f32 significand has at most 24 bits. With a per-axis shift span <= 38,
// each scaled coordinate has magnitude < 2^62, differences have magnitude < 2^63,
// products have magnitude < 2^126, and left - right has magnitude < 2^127.
const MAX_I128_SHIFT_SPAN: u32 = 38;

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

/// Decompose a finite binary32 value into `(is_neg, sig, shift)` such that
/// `v = (-1)^is_neg * sig * 2^(shift - 149)` exactly. Returns `None` for +/-0.0.
fn decompose_nonzero_f32(v: f32) -> Option<(bool, u32, u32)> {
    let bits = v.to_bits();
    let mag = bits & 0x7fff_ffff;
    if mag == 0 {
        return None;
    }
    let neg = (bits >> 31) != 0;
    let exp = mag >> 23;
    let frac = mag & 0x007f_ffff;
    if exp == 0 {
        Some((neg, frac, 0))
    } else {
        Some((neg, frac | 0x0080_0000, exp - 1))
    }
}

/// Scale three finite binary32 coordinates on one axis by a shared positive
/// power of two into exact `i128` integers when their shift span fits within
/// `MAX_I128_SHIFT_SPAN`.
fn scale_axis_i128(values: [f32; 3]) -> Option<[i128; 3]> {
    let parts = values.map(decompose_nonzero_f32);
    let mut min_shift = u32::MAX;
    let mut max_shift = 0u32;
    for (_, _, shift) in parts.into_iter().flatten() {
        min_shift = min_shift.min(shift);
        max_shift = max_shift.max(shift);
    }
    if min_shift == u32::MAX {
        return Some([0, 0, 0]);
    }
    if max_shift - min_shift > MAX_I128_SHIFT_SPAN {
        return None;
    }
    Some(parts.map(|part| match part {
        None => 0,
        Some((neg, sig, shift)) => {
            let scaled = i128::from(sig) << (shift - min_shift);
            if neg { -scaled } else { scaled }
        }
    }))
}

/// Zero-allocation exact `i128` dyadic orientation predicate for finite inputs.
/// Returns `None` when the exponent span exceeds the `i128` tier or any checked
/// arithmetic operation overflows.
fn orient2d_i128(a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> Option<i8> {
    let [ax, bx, cx] = scale_axis_i128([a[0], b[0], c[0]])?;
    let [ay, by, cy] = scale_axis_i128([a[1], b[1], c[1]])?;
    let acx = ax.checked_sub(cx)?;
    let bcy = by.checked_sub(cy)?;
    let acy = ay.checked_sub(cy)?;
    let bcx = bx.checked_sub(cx)?;
    let left = acx.checked_mul(bcy)?;
    let right = acy.checked_mul(bcx)?;
    let det = left.checked_sub(right)?;
    Some(match det.cmp(&0) {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    })
}

/// Exact fallback for finite points when the binary64 filter is uncertain:
/// trivial zero fast-path -> checked `i128` dyadic tier -> `BigInt` oracle.
fn orient2d_exact_finite(a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> Result<i8, KernelError> {
    if a == b
        || b == c
        || a == c
        || (a[0] == b[0] && b[0] == c[0])
        || (a[1] == b[1] && b[1] == c[1])
    {
        return Ok(0);
    }
    if let Some(sign) = orient2d_i128(a, b, c) {
        return Ok(sign);
    }
    crate::orient2d(a, b, c)
}

/// Exact orientation of three represented f32 points, using a certified binary64
/// sign when available, then zero-allocation exact tiers before falling back to
/// the independent BigInt predicate.
pub fn orient2d_filtered(a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> Result<i8, KernelError> {
    if a.into_iter().chain(b).chain(c).any(|v| !v.is_finite()) {
        return Err(invalid("nonfinite predicate input"));
    }
    match certified_sign(a, b, c) {
        Some(sign) => Ok(sign),
        None => orient2d_exact_finite(a, b, c),
    }
}

/// Same semantics as triangle_degenerate, including false on nonfinite input.
pub(crate) fn triangle_degenerate_filtered(p: [[f32; 3]; 3]) -> bool {
    if p.iter().flatten().any(|v| !v.is_finite()) {
        return false;
    }
    const PROJECTIONS: [(usize, usize); 3] = [(0, 1), (0, 2), (1, 2)];
    for (x, y) in PROJECTIONS {
        if certified_sign([p[0][x], p[0][y]], [p[1][x], p[1][y]], [p[2][x], p[2][y]])
            .is_some_and(|sign| sign != 0)
        {
            return false;
        }
    }
    PROJECTIONS.into_iter().all(|(x, y)| {
        orient2d_exact_finite([p[0][x], p[0][y]], [p[1][x], p[1][y]], [p[2][x], p[2][y]])
            .is_ok_and(|sign| sign == 0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn compare(a: [f32; 2], b: [f32; 2], c: [f32; 2]) {
        let expected = crate::orient2d(a, b, c).unwrap();
        assert_eq!(
            orient2d_filtered(a, b, c).unwrap(),
            expected,
            "{a:?} {b:?} {c:?}"
        );
        if let Some(i128_sign) = orient2d_i128(a, b, c) {
            assert_eq!(i128_sign, expected, "i128 mismatch for {a:?} {b:?} {c:?}");
        }
    }
    fn compare_tri(p: [[f32; 3]; 3]) {
        assert_eq!(
            triangle_degenerate_filtered(p),
            crate::triangle_degenerate(p),
            "triangle mismatch for {p:?}"
        );
    }
    #[test]
    fn certifies_clear_sign_and_falls_back_for_nonzero_cancellation_and_zero() {
        assert_eq!(certified_sign([0., 0.], [1., 0.], [0., 1.]), Some(1));
        let a = [1., 1.];
        let b = [f32::MAX, f32::MAX];
        let c = [0., f32::from_bits(1)];
        assert_eq!(certified_sign(a, b, c), None);
        assert_eq!(orient2d_i128(a, b, c), None);
        assert_ne!(crate::orient2d(a, b, c).unwrap(), 0);
        compare(a, b, c);
        compare(b, a, c);
        assert_eq!(certified_sign([0., 0.], [1., 1.], [2., 2.]), None);
        assert_eq!(orient2d_i128([0., 0.], [1., 1.], [2., 2.]), Some(0));
        compare([0., 0.], [1., 1.], [2., 2.]);
    }
    #[test]
    fn vertical_and_horizontal_walls_match_oracle_without_bigint() {
        for level in [
            -f32::MAX,
            -1e6,
            -1.0,
            -f32::MIN_POSITIVE,
            -0.0,
            0.0,
            f32::from_bits(1),
            1.0,
            1e6,
            f32::MAX,
        ] {
            // Vertical XZ wall (constant y): XY projection is zero, XZ certifies non-degeneracy.
            let xz_wall = [[0.0, level, 0.0], [10.0, level, 0.0], [10.0, level, 5.0]];
            assert_eq!(
                certified_sign(
                    [xz_wall[0][0], xz_wall[0][1]],
                    [xz_wall[1][0], xz_wall[1][1]],
                    [xz_wall[2][0], xz_wall[2][1]],
                ),
                None
            );
            assert!(
                certified_sign(
                    [xz_wall[0][0], xz_wall[0][2]],
                    [xz_wall[1][0], xz_wall[1][2]],
                    [xz_wall[2][0], xz_wall[2][2]],
                )
                .is_some()
            );
            assert!(!triangle_degenerate_filtered(xz_wall));
            compare_tri(xz_wall);

            // Vertical YZ wall (constant x): XY and XZ projections are zero, YZ certifies.
            let yz_wall = [[level, 0.0, 0.0], [level, 10.0, 0.0], [level, 10.0, 5.0]];
            assert_eq!(
                certified_sign(
                    [yz_wall[0][0], yz_wall[0][1]],
                    [yz_wall[1][0], yz_wall[1][1]],
                    [yz_wall[2][0], yz_wall[2][1]],
                ),
                None
            );
            assert_eq!(
                certified_sign(
                    [yz_wall[0][0], yz_wall[0][2]],
                    [yz_wall[1][0], yz_wall[1][2]],
                    [yz_wall[2][0], yz_wall[2][2]],
                ),
                None
            );
            assert!(
                certified_sign(
                    [yz_wall[0][1], yz_wall[0][2]],
                    [yz_wall[1][1], yz_wall[1][2]],
                    [yz_wall[2][1], yz_wall[2][2]],
                )
                .is_some()
            );
            assert!(!triangle_degenerate_filtered(yz_wall));
            compare_tri(yz_wall);

            // Horizontal XY wall (constant z): XY projection certifies directly.
            let xy_wall = [[0.0, 0.0, level], [10.0, 0.0, level], [0.0, 5.0, level]];
            assert!(!triangle_degenerate_filtered(xy_wall));
            compare_tri(xy_wall);

            // Degenerate collinear triangles embedded in XZ, YZ, and XY walls.
            for degen in [
                [[0.0, level, 0.0], [1.0, level, 2.0], [3.0, level, 6.0]],
                [[level, 0.0, 0.0], [level, 1.0, 2.0], [level, 3.0, 6.0]],
                [[0.0, 0.0, level], [1.0, 2.0, level], [3.0, 6.0, level]],
            ] {
                assert!(triangle_degenerate_filtered(degen));
                compare_tri(degen);
            }
        }

        // Angled vertical cylinder/flange wall: XY projection collapses to a segment.
        for k in 0..16 {
            let a0 = (k as f32) * std::f32::consts::TAU / 16.0;
            let a1 = ((k + 1) as f32) * std::f32::consts::TAU / 16.0;
            let tri = [
                [a0.cos(), a0.sin(), 0.0],
                [a1.cos(), a1.sin(), 0.0],
                [a1.cos(), a1.sin(), 2.5],
            ];
            assert!(!triangle_degenerate_filtered(tri));
            compare_tri(tri);
        }
    }
    #[test]
    fn collinear_and_i128_tier_boundaries_match_oracle() {
        // Trivial exact zero cases including signed zero combinations.
        for (a, b, c) in [
            ([0.0, 0.0], [-0.0, -0.0], [3.5, -7.25]),
            ([1.25, -4.5], [1.25, -4.5], [9.0, 2.0]),
            ([9.0, 2.0], [1.25, -4.5], [1.25, -4.5]),
            ([1.25, -4.5], [9.0, 2.0], [1.25, -4.5]),
            ([-0.0, 1.0], [0.0, -2.0], [-0.0, 3.0]),
            ([1.0, -0.0], [-2.0, 0.0], [3.0, -0.0]),
            ([f32::MAX, -f32::MAX], [f32::MAX, 0.0], [f32::MAX, f32::MAX]),
        ] {
            assert_eq!(orient2d_filtered(a, b, c).unwrap(), 0);
            compare(a, b, c);
        }

        // Diagonal collinear and near-collinear points where certified_sign is None
        // and the exact i128 dyadic tier resolves the sign with zero allocations.
        let near_a = [1.0, f32::from_bits(1.0f32.to_bits() + 1)];
        let near_b = [
            f32::from_bits(1.0f32.to_bits() + 1),
            f32::from_bits(1.0f32.to_bits() + 2),
        ];
        let far = 2.0f32.powi(35);
        let far_next = f32::from_bits(far.to_bits() + 1);
        let near_c = [far, far_next];
        assert_eq!(certified_sign(near_a, near_b, near_c), None);
        let expected = crate::orient2d(near_a, near_b, near_c).unwrap();
        assert_ne!(expected, 0);
        assert_eq!(orient2d_i128(near_a, near_b, near_c), Some(expected));
        compare(near_a, near_b, near_c);
        compare(near_a, near_c, near_b);

        // Exact shift-span boundary: 38 fits in i128, 39 falls back to BigInt.
        let span38_a = [1.0, 1.0];
        let span38_b = [2.0f32.powi(38), 2.0f32.powi(38)];
        let span38_c = [0.0, 0.0];
        assert_eq!(orient2d_i128(span38_a, span38_b, span38_c), Some(0));
        compare(span38_a, span38_b, span38_c);

        let span38_max_a = [f32::from_bits(0x3fff_ffff), f32::from_bits(0x3fff_ffff)];
        let span38_max_b = [-f32::from_bits(0x52ff_ffff), f32::from_bits(0x52ff_ffff)];
        let span38_max_c = [f32::from_bits(0x52ff_ffff), -f32::from_bits(0x52ff_ffff)];
        assert!(orient2d_i128(span38_max_a, span38_max_b, span38_max_c).is_some());
        compare(span38_max_a, span38_max_b, span38_max_c);

        let span39_a = [1.0, 1.0];
        let span39_b = [2.0f32.powi(39), 2.0f32.powi(39)];
        let span39_c = [0.0, 0.0];
        assert_eq!(orient2d_i128(span39_a, span39_b, span39_c), None);
        compare(span39_a, span39_b, span39_c);

        // Zero coordinates do not constrain min_shift, so extreme uniform scales fit in i128.
        let hi_a = [0.0, 0.0];
        let hi_b = [f32::MAX, f32::MAX * 0.5];
        let hi_c = [f32::MAX * 0.5, f32::MAX * 0.25];
        assert_eq!(orient2d_i128(hi_a, hi_b, hi_c), Some(0));
        compare(hi_a, hi_b, hi_c);
    }
    #[test]
    fn adversarial_subnormal_translated_and_near_collinear_inputs() {
        let tiny = f32::from_bits(1);
        let tiny2 = f32::from_bits(2);
        let tiny3 = f32::from_bits(3);
        let sub_max = f32::from_bits(0x007f_ffff);
        let next = f32::from_bits(1f32.to_bits() + 1);
        let large = 2f32.powi(100);
        let large_next = f32::from_bits(large.to_bits() + 1);
        for (a, b, c) in [
            ([0., 0.], [tiny, 0.], [0., tiny]),
            ([-tiny, tiny], [tiny, -tiny], [tiny, tiny]),
            ([tiny, tiny], [tiny2, tiny2], [tiny3, tiny3]),
            ([tiny, tiny], [tiny2, tiny2], [tiny3, f32::from_bits(4)]),
            (
                [tiny, sub_max],
                [f32::MIN_POSITIVE, sub_max],
                [tiny2, f32::MIN_POSITIVE],
            ),
            ([1., 1.], [next, 1.], [1., next]),
            ([large, large], [large_next, large], [large, large_next]),
            (
                [1., 1.],
                [next, next],
                [2., f32::from_bits(2f32.to_bits() + 1)],
            ),
            ([f32::MAX, -f32::MAX], [-f32::MAX, f32::MAX], [tiny, -tiny]),
            ([-f32::MAX, -tiny], [f32::MAX, tiny], [0., 0.]),
            ([-0., 0.], [0., -0.], [tiny, tiny]),
        ] {
            compare(a, b, c);
            compare(a, c, b);
            compare_tri([[a[0], a[1], 0.0], [b[0], b[1], 0.0], [c[0], c[1], 0.0]]);
            compare_tri([[a[0], 0.0, a[1]], [b[0], 0.0, b[1]], [c[0], 0.0, c[1]]]);
            compare_tri([[0.0, a[0], a[1]], [0.0, b[0], b[1]], [0.0, c[0], c[1]]]);
        }
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(orient2d_filtered([bad, 0.], [0., 1.], [1., 0.]).is_err());
            assert!(orient2d_filtered([0., 0.], [0., 0.], [bad, 0.]).is_err());
            for v in 0..3 {
                for axis in 0..3 {
                    let mut p = [[0., 0., 0.], [1., 0., 0.], [2., 0., 0.]];
                    p[v][axis] = bad;
                    compare_tri(p);
                    let mut q = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]];
                    q[v][axis] = bad;
                    compare_tri(q);
                }
            }
        }
    }
    #[test]
    fn random_finite_bit_patterns_match_independent_bigint_oracle() {
        fn next_u64(seed: &mut u64) -> u64 {
            *seed ^= *seed << 13;
            *seed ^= *seed >> 7;
            *seed ^= *seed << 17;
            *seed
        }
        fn next_finite(seed: &mut u64) -> f32 {
            loop {
                let v = f32::from_bits(next_u64(seed) as u32);
                if v.is_finite() {
                    break v;
                }
            }
        }
        fn next_small(seed: &mut u64) -> f32 {
            let raw = (next_u64(seed) % 4097) as i32 - 2048;
            raw as f32 * 0.25
        }
        let mut seed = 0x8f23_61b4_75c9_02adu64;
        for i in 0..20_000 {
            let a = [next_finite(&mut seed), next_finite(&mut seed)];
            let b = [next_finite(&mut seed), next_finite(&mut seed)];
            let c = if i % 7 == 0 {
                a
            } else {
                [next_finite(&mut seed), next_finite(&mut seed)]
            };
            compare(a, b, c);
            let p = [
                [a[0], a[1], next_finite(&mut seed)],
                [b[0], b[1], next_finite(&mut seed)],
                [c[0], c[1], next_finite(&mut seed)],
            ];
            compare_tri(p);
        }
        // Structured random vertical walls, collinear lines, and 1-ULP perturbations.
        for i in 0..5_000 {
            let x0 = next_small(&mut seed);
            let y0 = next_small(&mut seed);
            let z0 = next_small(&mut seed);
            let dx = next_small(&mut seed);
            let dy = next_small(&mut seed);
            let dz = next_small(&mut seed);
            let wall = match i % 3 {
                0 => [[x0, y0, z0], [x0 + dx, y0, z0], [x0, y0, z0 + dz]],
                1 => [[x0, y0, z0], [x0, y0 + dy, z0], [x0, y0, z0 + dz]],
                _ => [[x0, y0, z0], [x0 + dx, y0, z0], [x0, y0 + dy, z0]],
            };
            compare_tri(wall);

            let collinear = [
                [x0, y0, z0],
                [x0 + dx, y0 + dy, z0 + dz],
                [x0 + 2.0 * dx, y0 + 2.0 * dy, z0 + 2.0 * dz],
            ];
            compare_tri(collinear);
            compare(
                [collinear[0][0], collinear[0][1]],
                [collinear[1][0], collinear[1][1]],
                [collinear[2][0], collinear[2][1]],
            );

            // 1-ULP perturbation on one coordinate of a collinear triangle.
            let mut perturbed = collinear;
            let axis = i % 3;
            let bits = perturbed[2][axis].to_bits();
            let bumped = f32::from_bits(bits.wrapping_add(1));
            if bumped.is_finite() {
                perturbed[2][axis] = bumped;
                compare_tri(perturbed);
                compare(
                    [perturbed[0][0], perturbed[0][1]],
                    [perturbed[1][0], perturbed[1][1]],
                    [perturbed[2][0], perturbed[2][1]],
                );
            }
        }
    }
}
