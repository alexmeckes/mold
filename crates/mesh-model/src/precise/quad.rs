//! Explicit bounded piecewise-planar quad surfaces. Undeclared polygons retain
//! the original planar contract; the selected diagonal is persistent topology.
use super::*;
use num_bigint::BigInt;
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
    // A common positive power of two scales both sides of the exact fold
    // inequality equally. Convert each corner once at the smallest exponent
    // present on this face, retaining every bit in each authored coordinate.
    let shift = spatial::common_dyadic_shift64(p.iter().flatten());
    let integer = p
        .iter()
        .map(|point| point.map(|v| spatial::scaled_dyadic64(v, shift)))
        .collect::<Vec<_>>();
    let exact_normals = ts
        .iter()
        .map(|t| {
            let a = std::array::from_fn::<_, 3, _>(|i| &integer[t[1]][i] - &integer[t[0]][i]);
            let b = std::array::from_fn::<_, 3, _>(|i| &integer[t[2]][i] - &integer[t[0]][i]);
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
    let q: [[f64; 2]; 4] = std::array::from_fn(|i| [p[i][axes[0]], p[i][axes[1]]]);
    // Projected triangle orientation is precisely the dropped component of its
    // unnormalized exact normal. Cyclic permutations of a triangle keep its sign.
    let selected = [sign(&exact_normals[0][drop]), sign(&exact_normals[1][drop])];
    let turn = |i: usize| {
        let [a, b, c] = [i, (i + 1) % 4, (i + 2) % 4].map(|v| &integer[v]);
        let [x, y] = axes;
        sign(&((&b[x] - &a[x]) * (&c[y] - &a[y]) - (&b[y] - &a[y]) * (&c[x] - &a[x])))
    };
    let turns = match d {
        QuadDiagonal::ZeroTwo => [selected[0], turn(1), selected[1], turn(3)],
        QuadDiagonal::OneThree => [turn(0), selected[1], turn(2), selected[0]],
    };
    if selected[0] == 0 || selected[0] != selected[1] || boundary_crosses(q, turns) {
        return Err(invalid(
            "quad boundary crosses, touches, or selected diagonal lies outside",
        ));
    }
    Ok(ts)
}

pub(super) fn orient(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> i8 {
    let points = [a, b, c];
    let shift = spatial::common_dyadic_shift64(points.iter().flatten());
    let [a, b, c] = points.map(|p| p.map(|v| spatial::scaled_dyadic64(v, shift)));
    let d = (&b[0] - &a[0]) * (&c[1] - &a[1]) - (&b[1] - &a[1]) * (&c[0] - &a[0]);
    sign(&d)
}
fn sign(value: &BigInt) -> i8 {
    match value.sign() {
        num_bigint::Sign::Minus => -1,
        num_bigint::Sign::NoSign => 0,
        num_bigint::Sign::Plus => 1,
    }
}
fn in_segment_bounds(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> bool {
    (0..2).all(|k| p[k] >= a[k].min(b[k]) && p[k] <= a[k].max(b[k]))
}
/// For a directed edge AB tested against CD, the four orientation signs
/// ABC, ABD, CDA and CDB equal the cyclic turns ABC, DAB, CDA and BCD.
fn boundary_crosses(corners: [[f64; 2]; 4], turns: [i8; 4]) -> bool {
    (0..2).any(|i| {
        let [a, b, c, d] = std::array::from_fn(|j| corners[(i + j) % 4]);
        let [abc, bcd, cda, dab] = std::array::from_fn(|j| turns[(i + j) % 4]);
        (abc * dab < 0 && cda * bcd < 0)
            || (abc == 0 && in_segment_bounds(a, b, c))
            || (dab == 0 && in_segment_bounds(a, b, d))
            || (cda == 0 && in_segment_bounds(c, d, a))
            || (bcd == 0 && in_segment_bounds(c, d, b))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn intersect(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
        let (x, y, z, w) = (
            original_orient(a, b, c),
            original_orient(a, b, d),
            original_orient(c, d, a),
            original_orient(c, d, b),
        );
        (x * y < 0 && z * w < 0)
            || (x == 0 && in_segment_bounds(a, b, c))
            || (y == 0 && in_segment_bounds(a, b, d))
            || (z == 0 && in_segment_bounds(c, d, a))
            || (w == 0 && in_segment_bounds(c, d, b))
    }

    fn original_orient(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> i8 {
        let [a, b, c] = [a, b, c].map(|p| p.map(spatial::dyadic64));
        let d = (&b[0] - &a[0]) * (&c[1] - &a[1]) - (&b[1] - &a[1]) * (&c[0] - &a[0]);
        match d.cmp(&BigInt::from(0)) {
            std::cmp::Ordering::Less => -1,
            std::cmp::Ordering::Equal => 0,
            std::cmp::Ordering::Greater => 1,
        }
    }

    #[test]
    fn declared_precise_quads_match_independent_boundary_oracle_on_all_axes() {
        let sets = [
            [[0., 0.], [3., 0.], [3., 2.], [0., 2.]],
            [[0., 0.], [3., 0.], [0.5, 0.25], [0., 2.]],
            [[0., 0.], [1., 1.], [1., 0.], [0., 1.]],
            [[0., 0.], [1., 0.], [2., 0.], [0., 2.]],
            [[0., 0.], [1., 0.], [0., 0.], [0., 1.]],
            [[1., 0.], [2., 0.], [2.0_f64.next_up(), 1.], [1., 1.]],
        ];
        let face = PolyFace {
            quad_diagonal: None,
            shading: Default::default(),
            vertices: (1..=4).map(VertexId).collect(),
            corner_uvs: vec![[0.; 2]; 4],
            material: 0,
            hole_starts: vec![],
            hole_names: vec![],
        };
        for q in sets {
            for start in 0..4 {
                for order in [1, 3] {
                    let q: [[f64; 2]; 4] = std::array::from_fn(|i| q[(start + order * i) % 4]);
                    for drop in 0..3 {
                        let mut mesh = PreciseMeshV1::default();
                        for (i, corner) in q.iter().enumerate() {
                            let mut p = [17.; 3];
                            p[(drop + 1) % 3] = corner[0];
                            p[(drop + 2) % 3] = corner[1];
                            mesh.vertices.insert(face.vertices[i], p);
                        }
                        for (diag, ids) in [
                            (QuadDiagonal::ZeroTwo, [[0, 1, 2], [0, 2, 3]]),
                            (QuadDiagonal::OneThree, [[0, 1, 3], [1, 2, 3]]),
                        ] {
                            let signs = ids.map(|t| original_orient(q[t[0]], q[t[1]], q[t[2]]));
                            let valid = signs[0] != 0
                                && signs[0] == signs[1]
                                && !intersect(q[0], q[1], q[2], q[3])
                                && !intersect(q[1], q[2], q[3], q[0]);
                            assert_eq!(
                                triangles(&mesh, &face, diag).ok(),
                                valid.then(|| ids.to_vec()),
                                "corners={q:?} drop={drop} diag={diag:?}"
                            );
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn cyclic_turns_preserve_opposite_edge_crossing_and_touch() {
        let samples = [
            [-1., -1.],
            [0., -1.],
            [1., -1.],
            [-1., 0.],
            [0., 0.],
            [1., 0.],
            [-1., 1.],
            [0., 1.],
            [1., 1.],
        ];
        for a in samples {
            for b in samples {
                for c in samples {
                    for d in samples {
                        let q = [a, b, c, d];
                        let turns = std::array::from_fn(|i| {
                            original_orient(q[i], q[(i + 1) % 4], q[(i + 2) % 4])
                        });
                        assert_eq!(
                            boundary_crosses(q, turns),
                            intersect(a, b, c, d) || intersect(b, c, d, a)
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn precise_quad_scaled_predicates_preserve_exact_turns_and_endpoint_contacts() {
        let tiny = f64::from_bits(1);
        let large = f64::from(f32::MAX);
        let next = f64::from_bits(1.0_f64.to_bits() + 1);
        let points = [
            [-0., 0.],
            [tiny, -tiny],
            [0., tiny],
            [large, large],
            [-large, large],
            [1., 1.],
            [next, 1.],
            [1., next],
            [2., 2.],
            [-2., -2.],
        ];
        for a in points {
            for b in points {
                for c in points {
                    assert_eq!(orient(a, b, c), original_orient(a, b, c));
                }
            }
        }
        let segment = ([0., 0.], [1., 0.]);
        for (c, d, hit) in [
            ([0., 0.], [0., 1.], true),
            ([0.5, -1.], [0.5, 1.], true),
            ([0.25, 0.], [0.75, 0.], true),
            ([1., 0.], [2., 0.], true),
            ([next, 0.], [2., 0.], false),
            ([0., tiny], [1., tiny], false),
        ] {
            assert_eq!(intersect(segment.0, segment.1, c, d), hit);
            assert_eq!(intersect(d, c, segment.1, segment.0), hit);
        }
    }
}
