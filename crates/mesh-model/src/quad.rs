//! Explicit bounded piecewise-planar quad surfaces. Undeclared polygons retain
//! the original planar contract; the selected diagonal is persistent topology.
use super::*;
use num_bigint::BigInt;
fn exact(v: f32) -> BigInt {
    let b = v.to_bits();
    let e = (b >> 23) & 255;
    let mantissa = b & 0x7fffff;
    let n = if e == 0 {
        BigInt::from(mantissa)
    } else {
        BigInt::from(mantissa | 0x800000) << ((e - 1) as usize)
    };
    if b >> 31 != 0 { -n } else { n }
}
fn exact_fold_accepts(p: &[[f32; 3]], ts: &[[usize; 3]]) -> bool {
    let exact_normals = ts
        .iter()
        .map(|t| {
            let a = std::array::from_fn::<_, 3, _>(|i| exact(p[t[1]][i]) - exact(p[t[0]][i]));
            let b = std::array::from_fn::<_, 3, _>(|i| exact(p[t[2]][i]) - exact(p[t[0]][i]));
            [
                &a[1] * &b[2] - &a[2] * &b[1],
                &a[2] * &b[0] - &a[0] * &b[2],
                &a[0] * &b[1] - &a[1] * &b[0],
            ]
        })
        .collect::<Vec<_>>();
    let dot_exact = (0..3)
        .map(|i| &exact_normals[0][i] * &exact_normals[1][i])
        .sum::<BigInt>();
    let length0 = exact_normals[0].iter().map(|n| n * n).sum::<BigInt>();
    let length1 = exact_normals[1].iter().map(|n| n * n).sum::<BigInt>();
    dot_exact > BigInt::from(0)
        && &dot_exact * &dot_exact * BigInt::from(1_000_000_000_000u64) > length0 * length1
}

// A finite f32 is a signed integer significand times 2^(shift-149).
fn dyadic_parts(v: f32) -> Option<(u32, u32)> {
    let bits = v.to_bits();
    let exponent = (bits >> 23) & 255;
    if exponent == 255 {
        return None;
    }
    Some(if exponent == 0 {
        (bits & 0x7fffff, 0)
    } else {
        ((bits & 0x7fffff) | 0x800000, exponent - 1)
    })
}

fn scaled_coordinate(v: f32, common_shift: u32) -> Option<i128> {
    let (mantissa, shift) = dyadic_parts(v)?;
    if mantissa == 0 {
        return Some(0);
    }
    let magnitude = u128::from(mantissa);
    let magnitude = if shift >= common_shift {
        let left = shift - common_shift;
        // checked_shl checks only the shift width. This bound also excludes
        // discarded high bits and keeps sign conversion/negation representable.
        if left >= 127 || magnitude > (i128::MAX as u128 >> left) {
            return None;
        }
        magnitude << left
    } else {
        let right = common_shift - shift;
        let reduced = magnitude.checked_shr(right)?;
        if reduced.checked_shl(right)? != magnitude {
            return None;
        }
        reduced
    };
    let signed = i128::try_from(magnitude).ok()?;
    if v.is_sign_negative() {
        signed.checked_neg()
    } else {
        Some(signed)
    }
}

fn reduced_normal(mut n: [i128; 3]) -> [i128; 3] {
    let shift = n
        .iter()
        .filter(|&&v| v != 0)
        .map(|v| v.unsigned_abs().trailing_zeros())
        .min()
        .unwrap_or(0);
    for component in &mut n {
        *component >>= shift;
    }
    n
}

fn checked_dot(a: [i128; 3], b: [i128; 3]) -> Option<i128> {
    a.into_iter()
        .zip(b)
        .try_fold(0i128, |sum, (a, b)| sum.checked_add(a.checked_mul(b)?))
}

// All inputs here are exact integers. Strict bit bounds decide well-separated
// cases without forming the large products; equality remains an exact test.
fn checked_cosine(dot: i128, length0: i128, length1: i128) -> Option<bool> {
    if dot <= 0 {
        return Some(false);
    }
    if length0 <= 0 || length1 <= 0 {
        return None;
    }
    let bd = dot.ilog2() + 1;
    let ba = length0.ilog2() + 1;
    let bb = length1.ilog2() + 1;
    // 2^39 <= 10^12 < 2^40, and 2^(bits-1) <= integer < 2^bits.
    if 2 * (bd - 1) + 39 >= ba + bb {
        return Some(true);
    }
    if 2 * bd + 40 <= ba + bb - 2 {
        return Some(false);
    }
    Some(dot.checked_mul(dot)?.checked_mul(1_000_000_000_000)? > length0.checked_mul(length1)?)
}

fn checked_fold_accepts(p: &[[f32; 3]], ts: &[[usize; 3]]) -> Option<bool> {
    // Translate by p0 before taking edge differences. Constant coordinates need
    // no integer representation, even if their exponent is enormous.
    let mut common_shift = u32::MAX;
    for point in &p[1..] {
        for axis in 0..3 {
            if point[axis] != p[0][axis] {
                for value in [point[axis], p[0][axis]] {
                    let (mantissa, shift) = dyadic_parts(value)?;
                    if mantissa != 0 {
                        common_shift = common_shift.min(shift + mantissa.trailing_zeros());
                    }
                }
            }
        }
    }
    if common_shift == u32::MAX {
        return Some(false);
    }
    let mut translated = [[0i128; 3]; 4];
    for i in 1..4 {
        for axis in 0..3 {
            if p[i][axis] != p[0][axis] {
                translated[i][axis] = scaled_coordinate(p[i][axis], common_shift)?
                    .checked_sub(scaled_coordinate(p[0][axis], common_shift)?)?;
            }
        }
    }
    let mut normals = [[0i128; 3]; 2];
    for (normal, triangle) in normals.iter_mut().zip(ts) {
        let mut a = [0i128; 3];
        let mut b = [0i128; 3];
        for axis in 0..3 {
            a[axis] = translated[triangle[1]][axis].checked_sub(translated[triangle[0]][axis])?;
            b[axis] = translated[triangle[2]][axis].checked_sub(translated[triangle[0]][axis])?;
        }
        for (axis, component) in normal.iter_mut().enumerate() {
            let j = (axis + 1) % 3;
            let k = (axis + 2) % 3;
            *component = a[j]
                .checked_mul(b[k])?
                .checked_sub(a[k].checked_mul(b[j])?)?;
        }
        // Independent positive powers of two on the normals multiply both
        // sides of the cosine inequality by the same positive factor.
        *normal = reduced_normal(*normal);
    }
    checked_cosine(
        checked_dot(normals[0], normals[1])?,
        checked_dot(normals[0], normals[0])?,
        checked_dot(normals[1], normals[1])?,
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum QuadDiagonal {
    ZeroTwo,
    OneThree,
}
pub(crate) fn triangles(
    m: &PolyMesh,
    f: &PolyFace,
    d: QuadDiagonal,
) -> Result<Vec<[usize; 3]>, ModelError> {
    f.ring_ranges()?;
    if f.vertices.len() != 4 || !f.hole_starts.is_empty() {
        return Err(invalid(
            "declared quad requires exactly four corners and no holes",
        ));
    }
    let mut p = [[0f32; 3]; 4];
    for (slot, v) in p.iter_mut().zip(&f.vertices) {
        *slot = m
            .vertices
            .get(v)
            .copied()
            .ok_or_else(|| invalid("missing quad vertex"))?;
    }
    triangles_from_positions(p, d)
}

#[inline]
fn cross_with_mag(a: [f64; 3], b: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let pos = [a[1] * b[2], a[2] * b[0], a[0] * b[1]];
    let neg = [a[2] * b[1], a[0] * b[2], a[1] * b[0]];
    (
        [pos[0] - neg[0], pos[1] - neg[1], pos[2] - neg[2]],
        [
            pos[0].abs() + neg[0].abs(),
            pos[1].abs() + neg[1].abs(),
            pos[2].abs() + neg[2].abs(),
        ],
    )
}

/// Certified f64 interval filter for `exact_fold_accepts`.
/// Returns `Some(true)` only when exact `dot > 1e-6 * |n0| * |n1|` and both
/// exact normals are strictly nonzero; `Some(false)` only when exact
/// `dot <= 1e-6 * |n0| * |n1|`; and `None` in the narrow indeterminate band.
#[inline]
fn certified_fold_f64(
    m0: [f64; 3],
    len0: f64,
    m1: [f64; 3],
    len1: f64,
    dot01: f64,
) -> Option<bool> {
    if !len0.is_finite() || !len1.is_finite() || !dot01.is_finite() {
        return None;
    }
    let e0 = 16.0 * f64::EPSILON * (m0[0] + m0[1] + m0[2]);
    let e1 = 16.0 * f64::EPSILON * (m1[0] + m1[1] + m1[2]);
    let e_dot = 32.0 * f64::EPSILON * (m0[0] * m1[0] + m0[1] * m1[1] + m0[2] * m1[2]);
    if !e0.is_finite() || !e1.is_finite() || !e_dot.is_finite() {
        return None;
    }
    let len0_lo = (len0 - e0).max(0.0);
    let len1_lo = (len1 - e1).max(0.0);
    let len0_hi = len0 + e0;
    let len1_hi = len1 + e1;
    let dot_lo = dot01 - e_dot;
    let dot_hi = dot01 + e_dot;
    const THRESHOLD_HI: f64 = 1e-6 * (1.0 + 16.0 * f64::EPSILON);
    const THRESHOLD_LO: f64 = 1e-6 * (1.0 - 16.0 * f64::EPSILON);
    if len0_lo > 0.0 && len1_lo > 0.0 && dot_lo > THRESHOLD_HI * len0_hi * len1_hi {
        return Some(true);
    }
    if dot_hi <= 0.0 || dot_hi <= THRESHOLD_LO * len0_lo * len1_lo {
        return Some(false);
    }
    None
}

pub(crate) fn triangles_from_positions_array(
    p: [[f32; 3]; 4],
    d: QuadDiagonal,
) -> Result<[[usize; 3]; 2], ModelError> {
    if p.iter().flatten().any(|x| !x.is_finite()) {
        return Err(invalid("nonfinite quad position"));
    }
    let ts = match d {
        QuadDiagonal::ZeroTwo => [[0, 1, 2], [0, 2, 3]],
        QuadDiagonal::OneThree => [[0, 1, 3], [1, 2, 3]],
    };
    let (n0, m0) = cross_with_mag(sub(p[ts[0][1]], p[ts[0][0]]), sub(p[ts[0][2]], p[ts[0][0]]));
    let (n1, m1) = cross_with_mag(sub(p[ts[1][1]], p[ts[1][0]]), sub(p[ts[1][2]], p[ts[1][0]]));
    let lengths = [dot(n0, n0).sqrt(), dot(n1, n1).sqrt()];
    let dot01 = dot(n0, n1);
    // Exact dyadic dot/cosine test for represented f32 input. Requiring
    // cos(theta)>1e-6 rejects ambiguous right-angle and reversed folds without
    // relying on rounded cancellation-prone cross products.
    let exact_ok = certified_fold_f64(m0, lengths[0], m1, lengths[1], dot01).unwrap_or_else(|| {
        checked_fold_accepts(&p, &ts).unwrap_or_else(|| exact_fold_accepts(&p, &ts))
    });
    if !exact_ok {
        return Err(unsupported(
            "quad is degenerate, folded, or has an ambiguous near-right-angle fold",
        ));
    }
    if lengths[0] == 0.
        || !lengths[0].is_finite()
        || lengths[1] == 0.
        || !lengths[1].is_finite()
        || dot01 <= 1e-6 * lengths[0] * lengths[1]
    {
        return Err(unsupported(
            "quad is degenerate, folded, or has an ambiguous near-right-angle fold",
        ));
    }
    let sum = [n0[0] + n1[0], n0[1] + n1[1], n0[2] + n1[2]];
    let drop = (0..3)
        .max_by(|&i, &j| sum[i].abs().total_cmp(&sum[j].abs()))
        .unwrap();
    let axes = match drop {
        0 => [1, 2],
        1 => [2, 0],
        _ => [0, 1],
    };
    let q = p.map(|p| [p[axes[0]], p[axes[1]]]);
    let signs = [
        orient(q[ts[0][0]], q[ts[0][1]], q[ts[0][2]]),
        orient(q[ts[1][0]], q[ts[1][1]], q[ts[1][2]]),
    ];
    if signs[0] == 0
        || signs[0] != signs[1]
        || intersect(q[0], q[1], q[2], q[3])
        || intersect(q[1], q[2], q[3], q[0])
    {
        return Err(invalid(
            "quad boundary crosses, touches, or selected diagonal lies outside",
        ));
    }
    Ok(ts)
}

pub(crate) fn triangles_from_positions(
    p: [[f32; 3]; 4],
    d: QuadDiagonal,
) -> Result<Vec<[usize; 3]>, ModelError> {
    triangles_from_positions_array(p, d).map(|ts| ts.to_vec())
}

#[cfg(test)]
mod exact_fast_tests {
    use super::*;
    fn original_triangles(
        m: &PolyMesh,
        f: &PolyFace,
        d: QuadDiagonal,
    ) -> Result<Vec<[usize; 3]>, ModelError> {
        f.ring_ranges()?;
        if f.vertices.len() != 4 || !f.hole_starts.is_empty() {
            return Err(invalid(
                "declared quad requires exactly four corners and no holes",
            ));
        }
        let p = f
            .vertices
            .iter()
            .map(|v| {
                m.vertices
                    .get(v)
                    .copied()
                    .ok_or_else(|| invalid("missing quad vertex"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        if p.iter().flatten().any(|x| !x.is_finite()) {
            return Err(invalid("nonfinite quad position"));
        }
        let ts = match d {
            QuadDiagonal::ZeroTwo => vec![[0, 1, 2], [0, 2, 3]],
            QuadDiagonal::OneThree => vec![[0, 1, 3], [1, 2, 3]],
        };
        // Exact dyadic dot/cosine test for represented f32 input. Requiring
        // cos(theta)>1e-6 rejects ambiguous right-angle and reversed folds without
        // relying on rounded cancellation-prone cross products.
        let exact_normals = ts
            .iter()
            .map(|t| {
                let a = std::array::from_fn::<_, 3, _>(|i| exact(p[t[1]][i]) - exact(p[t[0]][i]));
                let b = std::array::from_fn::<_, 3, _>(|i| exact(p[t[2]][i]) - exact(p[t[0]][i]));
                [
                    &a[1] * &b[2] - &a[2] * &b[1],
                    &a[2] * &b[0] - &a[0] * &b[2],
                    &a[0] * &b[1] - &a[1] * &b[0],
                ]
            })
            .collect::<Vec<_>>();
        let dot_exact = (0..3)
            .map(|i| &exact_normals[0][i] * &exact_normals[1][i])
            .sum::<BigInt>();
        let length0 = exact_normals[0].iter().map(|n| n * n).sum::<BigInt>();
        let length1 = exact_normals[1].iter().map(|n| n * n).sum::<BigInt>();
        if dot_exact <= BigInt::from(0)
            || &dot_exact * &dot_exact * BigInt::from(1_000_000_000_000u64) <= length0 * length1
        {
            return Err(unsupported(
                "quad is degenerate, folded, or has an ambiguous near-right-angle fold",
            ));
        }
        let normals = ts
            .iter()
            .map(|t| cross(sub(p[t[1]], p[t[0]]), sub(p[t[2]], p[t[0]])))
            .collect::<Vec<_>>();
        let lengths = normals
            .iter()
            .map(|n| dot(*n, *n).sqrt())
            .collect::<Vec<_>>();
        if lengths.iter().any(|x| !x.is_finite() || *x == 0.)
            || dot(normals[0], normals[1]) <= 1e-6 * lengths[0] * lengths[1]
        {
            return Err(unsupported(
                "quad is degenerate, folded, or has an ambiguous near-right-angle fold",
            ));
        }
        let sum: [f64; 3] = std::array::from_fn(|i| normals[0][i] + normals[1][i]);
        let drop = (0..3)
            .max_by(|&i, &j| sum[i].abs().total_cmp(&sum[j].abs()))
            .unwrap();
        let axes = match drop {
            0 => [1, 2],
            1 => [2, 0],
            _ => [0, 1],
        };
        let q = p
            .iter()
            .map(|p| [p[axes[0]], p[axes[1]]])
            .collect::<Vec<_>>();
        let signs = ts
            .iter()
            .map(|t| orient(q[t[0]], q[t[1]], q[t[2]]))
            .collect::<Vec<_>>();
        if signs[0] == 0
            || signs[0] != signs[1]
            || intersect(q[0], q[1], q[2], q[3])
            || intersect(q[1], q[2], q[3], q[0])
        {
            return Err(invalid(
                "quad boundary crosses, touches, or selected diagonal lies outside",
            ));
        }
        Ok(ts)
    }

    fn compare_positions(p: [[f32; 3]; 4]) -> (usize, usize) {
        let m = PolyMesh {
            vertices: p
                .into_iter()
                .enumerate()
                .map(|(i, p)| (VertexId(i as u64), p))
                .collect(),
            ..PolyMesh::default()
        };
        let f = PolyFace {
            vertices: (0..4).map(VertexId).collect(),
            corner_uvs: vec![[0.; 2]; 4],
            material: 0,
            shading: FaceShading::Flat,
            hole_starts: vec![],
            hole_names: vec![],
            quad_diagonal: None,
        };
        let mut counts = (0, 0);
        for diagonal in [QuadDiagonal::ZeroTwo, QuadDiagonal::OneThree] {
            let ts = match diagonal {
                QuadDiagonal::ZeroTwo => [[0, 1, 2], [0, 2, 3]],
                QuadDiagonal::OneThree => [[0, 1, 3], [1, 2, 3]],
            };
            if p.iter().flatten().all(|v| v.is_finite()) {
                match checked_fold_accepts(&p, &ts) {
                    Some(answer) => {
                        assert_eq!(answer, exact_fold_accepts(&p, &ts), "{p:?} {diagonal:?}");
                        counts.0 += 1;
                    }
                    None => counts.1 += 1,
                }
            }
            assert_eq!(
                format!("{:?}", triangles(&m, &f, diagonal)),
                format!("{:?}", original_triangles(&m, &f, diagonal)),
                "{p:?} {diagonal:?}"
            );
        }
        counts
    }

    #[test]
    fn exact_integer_bounds_shifts_and_denominators() {
        assert_eq!(scaled_coordinate(-0., 0), Some(0));
        assert_eq!(scaled_coordinate(1., 149), Some(1));
        assert_eq!(scaled_coordinate(-1., 149), Some(-1));
        assert_eq!(scaled_coordinate(f32::from_bits(8), 3), Some(1));
        assert_eq!(scaled_coordinate(f32::from_bits(1), 1), None);
        assert_eq!(scaled_coordinate(f32::MAX, 0), None);
        assert_eq!(scaled_coordinate(f32::INFINITY, 0), None);
        assert_eq!(reduced_normal([i128::MIN, 0, i128::MIN]), [-1, 0, -1]);
        assert_eq!(checked_dot([i128::MIN, 0, 0], [-1, 0, 0]), None);
        assert_eq!(checked_dot([i128::MAX, 1, 0], [1, 1, 0]), None);
        assert_eq!(checked_cosine(i128::MIN, 1, 1), Some(false));
        assert_eq!(checked_cosine(1, 0, 1), None);
        assert_eq!(checked_cosine(1, 1, 1_000_000_000_000), Some(false));
        assert_eq!(checked_cosine(1, 1, 999_999_999_999), Some(true));
        assert_eq!(checked_cosine(1, 1, 1_000_000_000_001), Some(false));
        assert_eq!(checked_cosine(1 << 90, 1 << 110, 1 << 110), None);
        for (d, a, b) in [
            (1, 1, 1),
            (0, 1, 1),
            (-1, 1, 1),
            (1 << 50, 1 << 70, 1 << 70),
            (1 << 50, (1 << 70) - 1, (1 << 70) + 1),
            (i128::MAX, i128::MAX, i128::MAX),
            (1, i128::MAX, i128::MAX),
        ] {
            if let Some(answer) = checked_cosine(d, a, b) {
                let d = BigInt::from(d);
                assert_eq!(
                    answer,
                    d > BigInt::from(0)
                        && &d * &d * BigInt::from(1_000_000_000_000u64)
                            > BigInt::from(a) * BigInt::from(b)
                );
            }
        }
    }

    #[test]
    fn full_oracle_threshold_extremes_signs_and_metadata() {
        let threshold = 2f32.sqrt() * 1e-6;
        for c in [
            0.,
            -0.,
            f32::from_bits(1),
            -f32::from_bits(1),
            threshold.next_down(),
            threshold,
            threshold.next_up(),
            -threshold,
        ] {
            compare_positions([[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., c, 1.]]);
        }
        for scale in [f32::from_bits(1), f32::MIN_POSITIVE, 1e-30, 1., 1e30] {
            for sign in [-1., 1.] {
                compare_positions([
                    [0., -0., 0.],
                    [scale, scale, 0.],
                    [scale, 2. * scale, scale],
                    [-scale, scale, sign * scale],
                ]);
            }
        }
        // Constant enormous translations must not force a wide integer axis.
        compare_positions([
            [0., 0., f32::MAX],
            [1., 0., f32::MAX],
            [1., 1., f32::MAX],
            [-0., 1., f32::MAX],
        ]);
        // Varying enormous/subnormal coordinates must take the independent oracle.
        assert!(
            compare_positions([
                [0.; 3],
                [f32::MAX, 0., 0.],
                [1., f32::from_bits(1), 0.],
                [0., 1., 1.]
            ])
            .1 > 0
        );
        compare_positions([[0.; 3]; 4]);
        for invalid in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
            compare_positions([[invalid, 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.]]);
        }
        let mut m = PolyMesh::default();
        let mut f = PolyFace {
            vertices: vec![],
            corner_uvs: vec![],
            material: 0,
            shading: FaceShading::Flat,
            hole_starts: vec![],
            hole_names: vec![],
            quad_diagonal: None,
        };
        for _ in 0..6 {
            for d in [QuadDiagonal::ZeroTwo, QuadDiagonal::OneThree] {
                assert_eq!(
                    format!("{:?}", triangles(&m, &f, d)),
                    format!("{:?}", original_triangles(&m, &f, d))
                );
            }
            let id = VertexId(f.vertices.len() as u64);
            f.vertices.push(id);
            m.vertices.insert(id, [f32::INFINITY, 0., 0.]);
        }
    }

    #[test]
    fn seeded_full_oracle_general_bits_and_warped_quads() {
        let mut state = 0x8c6d_317a_29be_f405u64;
        let mut next = || {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (state >> 32) as u32
        };
        let mut counts = (0, 0);
        for _ in 0..2048 {
            let p = std::array::from_fn(|_| {
                std::array::from_fn(|_| {
                    let bits = next();
                    f32::from_bits(if bits & 0x7f800000 == 0x7f800000 {
                        bits ^ 0x00800000
                    } else {
                        bits
                    })
                })
            });
            let n = compare_positions(p);
            counts.0 += n.0;
            counts.1 += n.1;
        }
        for _ in 0..2048 {
            let origin: [f32; 3] = std::array::from_fn(|_| (next() % 129) as f32 / 8. - 8.);
            let u: [f32; 3] = std::array::from_fn(|_| (next() % 33) as f32 / 16. - 1.);
            let v: [f32; 3] = std::array::from_fn(|_| (next() % 33) as f32 / 16. - 1.);
            let warp = (next() % 65) as f32 / 256. - 0.125;
            let p = [
                origin,
                std::array::from_fn(|i| origin[i] + u[i]),
                std::array::from_fn(|i| origin[i] + u[i] + v[i] + if i == 2 { warp } else { 0. }),
                std::array::from_fn(|i| origin[i] + v[i]),
            ];
            let n = compare_positions(p);
            counts.0 += n.0;
            counts.1 += n.1;
        }
        assert!(
            counts.0 > 2048 && counts.1 > 2048,
            "exercise both exact routes: {counts:?}"
        );
        // Independent arbitrary positive denominator triples probe the bit bounds,
        // including cases not realizable by a pair of geometric normals.
        for _ in 0..2048 {
            let d = i128::from(next()) << (next() % 90);
            let a = (i128::from(next()) << (next() % 90)) + 1;
            let b = (i128::from(next()) << (next() % 90)) + 1;
            if let Some(answer) = checked_cosine(d, a, b) {
                let d = BigInt::from(d);
                assert_eq!(
                    answer,
                    d > BigInt::from(0)
                        && &d * &d * BigInt::from(1_000_000_000_000u64)
                            > BigInt::from(a) * BigInt::from(b)
                );
            }
        }
    }

    #[test]
    fn retained_explicit_quads_match_full_original_oracle() {
        let fixtures = [
            (
                include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../artifacts/agent-workflow/baseline/reference/forearm_housing/grader-final.mesh.json"
                )),
                0xa7c5dc7c0a9dd3d6u64,
                52usize,
            ),
            (
                include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../artifacts/agent-workflow/baseline/reference/head/grader-final.mesh.json"
                )),
                0x7a1c9ac353670e54u64,
                86usize,
            ),
            (
                include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../artifacts/agent-workflow/baseline/reference/scifi_doorway/grader-final.mesh.json"
                )),
                0xaa035b4959ef5cb3u64,
                128usize,
            ),
            (
                include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../artifacts/subdivision-topology-tools/head-final/reference/head-smooth-level-2-mesh.json"
                )),
                0xf425c574a366241fu64,
                1376usize,
            ),
        ];
        for (encoded, frozen_hash, expected_quads) in fixtures {
            assert_eq!(
                encoded
                    .bytes()
                    .fold(0xcbf29ce484222325u64, |hash, byte| (hash ^ u64::from(byte))
                        .wrapping_mul(0x100000001b3)),
                frozen_hash
            );
            let mesh: PolyMesh = serde_json::from_str(encoded).unwrap();
            let mut count = 0;
            let mut fast = 0;
            for face in mesh.faces.values() {
                if let Some(diagonal) = face.quad_diagonal {
                    count += 1;
                    assert_eq!(
                        format!("{:?}", triangles(&mesh, face, diagonal)),
                        format!("{:?}", original_triangles(&mesh, face, diagonal))
                    );
                    let p: Vec<_> = face.vertices.iter().map(|id| mesh.vertices[id]).collect();
                    for ts in [[[0, 1, 2], [0, 2, 3]], [[0, 1, 3], [1, 2, 3]]] {
                        if let Some(answer) = checked_fold_accepts(&p, &ts) {
                            assert_eq!(answer, exact_fold_accepts(&p, &ts));
                            fast += 1;
                        }
                    }
                }
            }
            assert_eq!(count, expected_quads);
            assert!(fast > 0);
            if expected_quads <= 128 {
                assert_eq!(fast, 2 * count);
            }
        }
    }
}
