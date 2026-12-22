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
const O3D_ERRBOUND_A: f64 = (7.0 + 56.0 * UNIT_ROUNDOFF) * UNIT_ROUNDOFF;
const ICC_ERRBOUND_A: f64 = (10.0 + 96.0 * UNIT_ROUNDOFF) * UNIT_ROUNDOFF;

// An f32 significand has at most 24 bits. With a per-axis shift span <= 38,
// each scaled coordinate has magnitude < 2^62, differences have magnitude < 2^63,
// products have magnitude < 2^126, and left - right has magnitude < 2^127.
const MAX_I128_SHIFT_SPAN: u32 = 38;
// For 3D orientation (degree 3), shift span <= 16 keeps scaled coords < 2^40,
// differences < 2^41, 2x2 minors < 2^83, and 3x3 determinant < 2^126 < 2^127.
const MAX_I128_SHIFT_SPAN_3D: u32 = 16;
// For 2D incircle (degree 4), shift span <= 5 keeps scaled coords < 2^29,
// differences < 2^30, lifted norms < 2^61, minors < 2^61, and det < 2^124 < 2^127.
const MAX_I128_SHIFT_SPAN_INCIRCLE: u32 = 5;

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

/// Scale four finite binary32 coordinates on one axis by a shared positive
/// power of two into exact `i128` integers when their shift span fits within `max_span`.
fn scale_axis4_i128(values: [f32; 4], max_span: u32) -> Option<[i128; 4]> {
    let parts = values.map(decompose_nonzero_f32);
    let mut min_shift = u32::MAX;
    let mut max_shift = 0u32;
    for (_, _, shift) in parts.into_iter().flatten() {
        min_shift = min_shift.min(shift);
        max_shift = max_shift.max(shift);
    }
    if min_shift == u32::MAX {
        return Some([0, 0, 0, 0]);
    }
    if max_shift - min_shift > max_span {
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

fn certified_orient3d_sign(a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3]) -> Option<i8> {
    let adx = f64::from(a[0]) - f64::from(d[0]);
    let bdx = f64::from(b[0]) - f64::from(d[0]);
    let cdx = f64::from(c[0]) - f64::from(d[0]);
    let ady = f64::from(a[1]) - f64::from(d[1]);
    let bdy = f64::from(b[1]) - f64::from(d[1]);
    let cdy = f64::from(c[1]) - f64::from(d[1]);
    let adz = f64::from(a[2]) - f64::from(d[2]);
    let bdz = f64::from(b[2]) - f64::from(d[2]);
    let cdz = f64::from(c[2]) - f64::from(d[2]);

    let bdxcdy = bdx * cdy;
    let cdxbdy = cdx * bdy;
    let cdxady = cdx * ady;
    let adxcdy = adx * cdy;
    let adxbdy = adx * bdy;
    let bdxady = bdx * ady;

    let det = adz * (bdxcdy - cdxbdy) + bdz * (cdxady - adxcdy) + cdz * (adxbdy - bdxady);
    let permanent = (bdxcdy.abs() + cdxbdy.abs()) * adz.abs()
        + (cdxady.abs() + adxcdy.abs()) * bdz.abs()
        + (adxbdy.abs() + bdxady.abs()) * cdz.abs();
    let bound = O3D_ERRBOUND_A * permanent;
    if det.is_finite() && bound.is_finite() && det.abs() > bound {
        Some(if det > 0.0 { 1 } else { -1 })
    } else {
        None
    }
}

fn orient3d_i128(a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3]) -> Option<i8> {
    let [ax, bx, cx, dx] = scale_axis4_i128([a[0], b[0], c[0], d[0]], MAX_I128_SHIFT_SPAN_3D)?;
    let [ay, by, cy, dy] = scale_axis4_i128([a[1], b[1], c[1], d[1]], MAX_I128_SHIFT_SPAN_3D)?;
    let [az, bz, cz, dz] = scale_axis4_i128([a[2], b[2], c[2], d[2]], MAX_I128_SHIFT_SPAN_3D)?;

    let adx = ax.checked_sub(dx)?;
    let bdx = bx.checked_sub(dx)?;
    let cdx = cx.checked_sub(dx)?;
    let ady = ay.checked_sub(dy)?;
    let bdy = by.checked_sub(dy)?;
    let cdy = cy.checked_sub(dy)?;
    let adz = az.checked_sub(dz)?;
    let bdz = bz.checked_sub(dz)?;
    let cdz = cz.checked_sub(dz)?;

    let m0 = bdx.checked_mul(cdy)?.checked_sub(cdx.checked_mul(bdy)?)?;
    let m1 = cdx.checked_mul(ady)?.checked_sub(adx.checked_mul(cdy)?)?;
    let m2 = adx.checked_mul(bdy)?.checked_sub(bdx.checked_mul(ady)?)?;
    let det = adz
        .checked_mul(m0)?
        .checked_add(bdz.checked_mul(m1)?)?
        .checked_add(cdz.checked_mul(m2)?)?;
    Some(match det.cmp(&0) {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    })
}

/// Exact 3D orientation of four finite `f32` points using a certified Shewchuk binary64 filter,
/// zero-allocation `i128` dyadic tier, and independent `BigInt` oracle fallback.
///
/// Sign matches [`crate::orient3d`]: positive when `d` is strictly below the CCW plane `(a, b, c)`,
/// negative when above, and `0` when coplanar.
pub fn orient3d_filtered(
    a: [f32; 3],
    b: [f32; 3],
    c: [f32; 3],
    d: [f32; 3],
) -> Result<i8, KernelError> {
    if a.into_iter()
        .chain(b)
        .chain(c)
        .chain(d)
        .any(|v| !v.is_finite())
    {
        return Err(invalid("nonfinite predicate input"));
    }
    if let Some(sign) = certified_orient3d_sign(a, b, c, d) {
        return Ok(sign);
    }
    if a == b || a == c || a == d || b == c || b == d || c == d {
        return Ok(0);
    }
    if (a[0] == b[0] && b[0] == c[0] && c[0] == d[0])
        || (a[1] == b[1] && b[1] == c[1] && c[1] == d[1])
        || (a[2] == b[2] && b[2] == c[2] && c[2] == d[2])
    {
        return Ok(0);
    }
    if let Some(sign) = orient3d_i128(a, b, c, d) {
        return Ok(sign);
    }
    crate::orient3d(a, b, c, d)
}

fn certified_incircle_sign(a: [f32; 2], b: [f32; 2], c: [f32; 2], d: [f32; 2]) -> Option<i8> {
    let adx = f64::from(a[0]) - f64::from(d[0]);
    let bdx = f64::from(b[0]) - f64::from(d[0]);
    let cdx = f64::from(c[0]) - f64::from(d[0]);
    let ady = f64::from(a[1]) - f64::from(d[1]);
    let bdy = f64::from(b[1]) - f64::from(d[1]);
    let cdy = f64::from(c[1]) - f64::from(d[1]);

    let bdxcdy = bdx * cdy;
    let cdxbdy = cdx * bdy;
    let alift = adx * adx + ady * ady;

    let cdxady = cdx * ady;
    let adxcdy = adx * cdy;
    let blift = bdx * bdx + bdy * bdy;

    let adxbdy = adx * bdy;
    let bdxady = bdx * ady;
    let clift = cdx * cdx + cdy * cdy;

    let det = alift * (bdxcdy - cdxbdy) + blift * (cdxady - adxcdy) + clift * (adxbdy - bdxady);
    let permanent = (bdxcdy.abs() + cdxbdy.abs()) * alift
        + (cdxady.abs() + adxcdy.abs()) * blift
        + (adxbdy.abs() + bdxady.abs()) * clift;
    let bound = ICC_ERRBOUND_A * permanent;
    if det.is_finite() && bound.is_finite() && permanent > 1e-280 && det.abs() > bound {
        Some(if det > 0.0 { 1 } else { -1 })
    } else {
        None
    }
}

fn incircle_i128(a: [f32; 2], b: [f32; 2], c: [f32; 2], d: [f32; 2]) -> Option<i8> {
    // Both axes must share ONE common scale so x^2 + y^2 is commensurate!
    let all = [a[0], b[0], c[0], d[0], a[1], b[1], c[1], d[1]];
    let parts = all.map(decompose_nonzero_f32);
    let mut min_shift = u32::MAX;
    let mut max_shift = 0u32;
    for (_, _, shift) in parts.into_iter().flatten() {
        min_shift = min_shift.min(shift);
        max_shift = max_shift.max(shift);
    }
    if min_shift == u32::MAX {
        return Some(0);
    }
    if max_shift - min_shift > MAX_I128_SHIFT_SPAN_INCIRCLE {
        return None;
    }
    let s = parts.map(|part| match part {
        None => 0i128,
        Some((neg, sig, shift)) => {
            let scaled = i128::from(sig) << (shift - min_shift);
            if neg { -scaled } else { scaled }
        }
    });
    let [ax, bx, cx, dx, ay, by, cy, dy] = s;
    let adx = ax.checked_sub(dx)?;
    let bdx = bx.checked_sub(dx)?;
    let cdx = cx.checked_sub(dx)?;
    let ady = ay.checked_sub(dy)?;
    let bdy = by.checked_sub(dy)?;
    let cdy = cy.checked_sub(dy)?;

    let alift = adx.checked_mul(adx)?.checked_add(ady.checked_mul(ady)?)?;
    let blift = bdx.checked_mul(bdx)?.checked_add(bdy.checked_mul(bdy)?)?;
    let clift = cdx.checked_mul(cdx)?.checked_add(cdy.checked_mul(cdy)?)?;

    let m0 = bdx.checked_mul(cdy)?.checked_sub(cdx.checked_mul(bdy)?)?;
    let m1 = cdx.checked_mul(ady)?.checked_sub(adx.checked_mul(cdy)?)?;
    let m2 = adx.checked_mul(bdy)?.checked_sub(bdx.checked_mul(ady)?)?;
    let det = alift
        .checked_mul(m0)?
        .checked_add(blift.checked_mul(m1)?)?
        .checked_add(clift.checked_mul(m2)?)?;
    Some(match det.cmp(&0) {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    })
}

/// Exact 2D incircle sign of four finite `f32` points using a certified Shewchuk binary64 filter,
/// zero-allocation `i128` dyadic tier, and independent `BigInt` oracle fallback.
///
/// Sign matches [`crate::incircle`]: positive when `d` is strictly inside the circumcircle of
/// CCW triangle `(a, b, c)`, negative when outside, and `0` when cocircular.
pub fn incircle_filtered(
    a: [f32; 2],
    b: [f32; 2],
    c: [f32; 2],
    d: [f32; 2],
) -> Result<i8, KernelError> {
    if a.into_iter()
        .chain(b)
        .chain(c)
        .chain(d)
        .any(|v| !v.is_finite())
    {
        return Err(invalid("nonfinite predicate input"));
    }
    if let Some(sign) = certified_incircle_sign(a, b, c, d) {
        return Ok(sign);
    }
    if a == b || a == c || a == d || b == c || b == d || c == d {
        return Ok(0);
    }
    if let Some(sign) = incircle_i128(a, b, c, d) {
        return Ok(sign);
    }
    crate::incircle(a, b, c, d)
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

    #[test]
    fn orient3d_and_incircle_filtered_match_bigint_oracle() {
        let cmp3 = |a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3]| {
            let expected = crate::orient3d(a, b, c, d).unwrap();
            assert_eq!(
                orient3d_filtered(a, b, c, d).unwrap(),
                expected,
                "orient3d mismatch for {a:?} {b:?} {c:?} {d:?}"
            );
            if let Some(i128_sign) = orient3d_i128(a, b, c, d) {
                assert_eq!(i128_sign, expected, "orient3d i128 mismatch");
            }
        };
        let cmp_icc = |a: [f32; 2], b: [f32; 2], c: [f32; 2], d: [f32; 2]| {
            let expected = crate::incircle(a, b, c, d).unwrap();
            assert_eq!(
                incircle_filtered(a, b, c, d).unwrap(),
                expected,
                "incircle mismatch for {a:?} {b:?} {c:?} {d:?}"
            );
            if let Some(i128_sign) = incircle_i128(a, b, c, d) {
                assert_eq!(i128_sign, expected, "incircle i128 mismatch");
            }
        };

        // Canonical orientation signs: d below CCW XY plane => +1, above => -1, coplanar => 0.
        assert_eq!(
            orient3d_filtered([0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., -1.]).unwrap(),
            1
        );
        assert_eq!(
            orient3d_filtered([0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]).unwrap(),
            -1
        );
        assert_eq!(
            orient3d_filtered([0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0.5, 0.5, 0.]).unwrap(),
            0
        );
        // 1-ULP off coplanar plane.
        let one_ulp = f32::from_bits(1);
        assert_eq!(
            orient3d_filtered(
                [0., 0., 0.],
                [1., 0., 0.],
                [0., 1., 0.],
                [0.5, 0.5, one_ulp]
            )
            .unwrap(),
            -1
        );
        cmp3(
            [0., 0., 0.],
            [1., 0., 0.],
            [0., 1., 0.],
            [0.5, 0.5, one_ulp],
        );

        // Canonical incircle signs on unit square.
        assert_eq!(
            incircle_filtered([0., 0.], [1., 0.], [1., 1.], [0., 1.]).unwrap(),
            0
        );
        assert_eq!(
            incircle_filtered([0., 0.], [1., 0.], [1., 1.], [0.5, 0.5]).unwrap(),
            1
        );
        assert_eq!(
            incircle_filtered([0., 0.], [1., 0.], [1., 1.], [2.0, 2.0]).unwrap(),
            -1
        );
        // 1-ULP inside/outside unit square circumcircle.
        let near_in = f32::from_bits(1.0f32.to_bits() - 1);
        let near_out = f32::from_bits(1.0f32.to_bits() + 1);
        assert_eq!(
            incircle_filtered([0., 0.], [1., 0.], [1., 1.], [0., near_in]).unwrap(),
            1
        );
        assert_eq!(
            incircle_filtered([0., 0.], [1., 0.], [1., 1.], [0., near_out]).unwrap(),
            -1
        );
        cmp_icc([0., 0.], [1., 0.], [1., 1.], [0., near_in]);
        cmp_icc([0., 0.], [1., 0.], [1., 1.], [0., near_out]);

        // Non-finite rejection.
        assert!(
            orient3d_filtered([f32::NAN, 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.])
                .is_err()
        );
        assert!(incircle_filtered([0., 0.], [1., 0.], [0., 1.], [f32::INFINITY, 0.]).is_err());

        // Differential random + near-coplanar + near-cocircular fuzzing (5,000 cases).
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
        fn next_grid(seed: &mut u64) -> f32 {
            ((next_u64(seed) % 257) as i32 - 128) as f32 * 0.125
        }
        let mut seed = 0x51a7_33c9_d402_1b8fu64;
        for i in 0..2_500 {
            let a = [
                next_finite(&mut seed),
                next_finite(&mut seed),
                next_finite(&mut seed),
            ];
            let b = [
                next_finite(&mut seed),
                next_finite(&mut seed),
                next_finite(&mut seed),
            ];
            let c = [
                next_finite(&mut seed),
                next_finite(&mut seed),
                next_finite(&mut seed),
            ];
            let d = if i % 5 == 0 {
                a
            } else {
                [
                    next_finite(&mut seed),
                    next_finite(&mut seed),
                    next_finite(&mut seed),
                ]
            };
            cmp3(a, b, c, d);
            cmp_icc([a[0], a[1]], [b[0], b[1]], [c[0], c[1]], [d[0], d[1]]);

            // Near-coplanar tilted plane with 0 and +-1 ULP perturbation.
            let p0 = [
                next_grid(&mut seed),
                next_grid(&mut seed),
                next_grid(&mut seed),
            ];
            let u = [
                next_grid(&mut seed),
                next_grid(&mut seed),
                next_grid(&mut seed),
            ];
            let v = [
                next_grid(&mut seed),
                next_grid(&mut seed),
                next_grid(&mut seed),
            ];
            let p1 = [p0[0] + u[0], p0[1] + u[1], p0[2] + u[2]];
            let p2 = [p0[0] + v[0], p0[1] + v[1], p0[2] + v[2]];
            let mut p3 = [
                p0[0] + u[0] + v[0],
                p0[1] + u[1] + v[1],
                p0[2] + u[2] + v[2],
            ];
            cmp3(p0, p1, p2, p3);
            let axis = i % 3;
            let bumped = f32::from_bits(p3[axis].to_bits().wrapping_add(1));
            if bumped.is_finite() {
                p3[axis] = bumped;
                cmp3(p0, p1, p2, p3);
            }

            // Cocircular rectangle + 1-ULP perturbation.
            let rx = next_grid(&mut seed);
            let ry = next_grid(&mut seed);
            let rw = (next_grid(&mut seed).abs() + 0.25).min(8.0);
            let rh = (next_grid(&mut seed).abs() + 0.25).min(8.0);
            let ra = [rx, ry];
            let rb = [rx + rw, ry];
            let rc = [rx + rw, ry + rh];
            let mut rd = [rx, ry + rh];
            cmp_icc(ra, rb, rc, rd);
            let bumped2 = f32::from_bits(rd[1].to_bits().wrapping_add(1));
            if bumped2.is_finite() {
                rd[1] = bumped2;
                cmp_icc(ra, rb, rc, rd);
            }
        }
    }
}
