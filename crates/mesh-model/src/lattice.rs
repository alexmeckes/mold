//! Bounded displacement-form Bernstein FFD. Absolute controls are measured
//! against the canonical f32 rest grid, so an undeformed grid is exactly identity.
use super::*;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Outside {
    Reject,
    Keep,
}
fn binomial(n: usize, k: usize) -> f64 {
    let mut v = 1.;
    for j in 0..k {
        v *= (n - j) as f64 / (j + 1) as f64;
    }
    v
}
fn basis(n: usize, t: f64) -> Vec<f64> {
    (0..n)
        .map(|i| binomial(n - 1, i) * t.powi(i as i32) * (1. - t).powi((n - 1 - i) as i32))
        .collect()
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply(
    source: &PolyMesh,
    selected: &BTreeSet<VertexId>,
    min: [f32; 3],
    max: [f32; 3],
    resolution: [u32; 3],
    controls: &[[f32; 3]],
    outside: Outside,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
) -> Result<(), ModelError> {
    if selected.len() > 4096 || source.faces.len() > 8192 {
        return Err(unsupported(
            "lattice budget:4096 selected vertices and8192 source faces",
        ));
    }
    if resolution.iter().any(|n| !(2..=5).contains(n))
        || min
            .iter()
            .chain(&max)
            .any(|x| !x.is_finite() || x.abs() > 1e6)
    {
        return Err(invalid(
            "lattice requires2..5 controls per axis and finite bounds within1e6",
        ));
    }
    let dims = resolution.map(|n| n as usize);
    let extent = std::array::from_fn::<_, 3, _>(|k| f64::from(max[k]) - f64::from(min[k]));
    if extent.iter().any(|x| *x < 1e-6 || *x > 1e6)
        || controls.len() != dims.iter().product::<usize>()
        || controls
            .iter()
            .flatten()
            .any(|x| !x.is_finite() || x.abs() > 1e6)
    {
        return Err(invalid(
            "invalid lattice extent, control count or finite control positions",
        ));
    }
    let index = |p: [usize; 3]| p[0] + dims[0] * (p[1] + dims[1] * p[2]);
    let coordinate = |i: usize| {
        [
            i % dims[0],
            (i / dims[0]) % dims[1],
            i / (dims[0] * dims[1]),
        ]
    };
    let displacements = controls
        .iter()
        .enumerate()
        .map(|(i, control)| {
            let p = coordinate(i);
            let rest = std::array::from_fn::<_, 3, _>(|k| {
                (f64::from(min[k]) + extent[k] * p[k] as f64 / (dims[k] - 1) as f64) as f32
            });
            std::array::from_fn::<_, 3, _>(|k| f64::from(control[k]) - f64::from(rest[k]))
        })
        .collect::<Vec<_>>();
    if outside == Outside::Keep
        && displacements.iter().enumerate().any(|(i, d)| {
            let p = coordinate(i);
            (0..3).any(|k| p[k] == 0 || p[k] + 1 == dims[k]) && d.iter().any(|v| *v != 0.)
        })
    {
        return Err(unsupported(
            "outside keep requires every boundary control fixed to its canonical rest position",
        ));
    }
    // Each derivative is a convex combination of neighboring control differences.
    // ||dD||_infinity<0.95 certifies an injective orientation-preserving map,
    // rather than estimating fold prevention at a finite set of samples.
    let mut row_bounds = [0.; 3];
    for axis in 0..3 {
        let mut maxima = [0f64; 3];
        for (i, d) in displacements.iter().enumerate() {
            let mut p = coordinate(i);
            if p[axis] + 1 == dims[axis] {
                continue;
            }
            p[axis] += 1;
            let next = displacements[index(p)];
            for k in 0..3 {
                maxima[k] =
                    maxima[k].max((next[k] - d[k]).abs() * (dims[axis] - 1) as f64 / extent[axis]);
            }
        }
        for k in 0..3 {
            row_bounds[k] += maxima[k];
        }
    }
    if row_bounds.iter().any(|r| *r >= 0.95) {
        return Err(unsupported(
            "lattice displacement derivative row bound must be below0.95 to certify no folds",
        ));
    }
    let tolerance = extent.iter().copied().fold(f64::INFINITY, f64::min) * 2e-6;
    let mut candidate = source.clone();
    let mut staged = BTreeMap::new();
    for &v in selected {
        let p = source.vertices[&v];
        let uvw =
            std::array::from_fn::<_, 3, _>(|k| (f64::from(p[k]) - f64::from(min[k])) / extent[k]);
        if uvw.iter().any(|t| !(0.0..=1.0).contains(t)) {
            if outside == Outside::Reject {
                return Err(unsupported("selected vertex outside lattice bounds"));
            }
            continue;
        }
        let weights = std::array::from_fn::<_, 3, _>(|k| basis(dims[k], uvw[k]));
        let mut expected = p.map(f64::from);
        for (i, d) in displacements.iter().enumerate() {
            let p = coordinate(i);
            let weight = (0..3).map(|k| weights[k][p[k]]).product::<f64>();
            for k in 0..3 {
                expected[k] += weight * d[k];
            }
        }
        let position = expected.map(|x| x as f32);
        if expected
            .iter()
            .zip(position)
            .any(|(a, b)| !b.is_finite() || (*a - f64::from(b)).abs() > tolerance)
        {
            return Err(unsupported(
                "lattice exceeds extent-relative f32 error bound2e-6",
            ));
        }
        candidate.vertices.insert(v, position);
        staged.insert(
            v,
            PositionRecipe {
                vertex: v,
                terms: vec![],
                matrix: IDENTITY,
                offset: position,
            },
        );
    }
    declare_quads(&mut candidate, selected);
    validate(&candidate)?;
    spatial::reject_intersections(&candidate)?;
    recipes.extend(staged);
    Ok(())
}
pub(crate) fn declare_quads(mesh: &mut PolyMesh, selected: &BTreeSet<VertexId>) {
    for f in mesh.faces.values_mut() {
        if f.vertices.len() == 4
            && f.quad_diagonal.is_none()
            && f.vertices.iter().any(|v| selected.contains(v))
        {
            f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        }
    }
}
