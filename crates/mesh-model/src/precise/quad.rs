//! Explicit bounded piecewise-planar quad surfaces. Undeclared polygons retain
//! the original planar contract; the selected diagonal is persistent topology.
use super::*;
use num_bigint::BigInt;
fn exact(value: f64) -> BigInt {
    let bits = value.to_bits();
    let exponent = (bits >> 52) & 2047;
    let mantissa = bits & 0x000f_ffff_ffff_ffff;
    let value = if exponent == 0 {
        BigInt::from(mantissa)
    } else {
        BigInt::from(mantissa | (1u64 << 52)) << ((exponent - 1) as usize)
    };
    if bits >> 63 != 0 { -value } else { value }
}
pub(crate) fn triangles(
    m: &PreciseMeshV1,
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
    // Exact dyadic dot/cosine test for represented f64 input. Requiring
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

pub(super) fn orient(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> i8 {
    let d = (exact(b[0]) - exact(a[0])) * (exact(c[1]) - exact(a[1]))
        - (exact(b[1]) - exact(a[1])) * (exact(c[0]) - exact(a[0]));
    if d > BigInt::from(0) {
        1
    } else if d < BigInt::from(0) {
        -1
    } else {
        0
    }
}
fn on_segment(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> bool {
    orient(a, b, p) == 0 && (0..2).all(|k| p[k] >= a[k].min(b[k]) && p[k] <= a[k].max(b[k]))
}
fn intersect(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
    let (x, y, z, w) = (
        orient(a, b, c),
        orient(a, b, d),
        orient(c, d, a),
        orient(c, d, b),
    );
    (x * y < 0 && z * w < 0)
        || on_segment(a, b, c)
        || on_segment(a, b, d)
        || on_segment(c, d, a)
        || on_segment(c, d, b)
}
