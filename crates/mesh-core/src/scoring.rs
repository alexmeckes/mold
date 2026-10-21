//! Explicit, deterministic candidate objectives shared by CPU and GPU contracts.
use crate::Mesh;
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum ScorePolicy {
    #[default]
    LatestVertexDistance,
    /// Fit a radial brush field centered at the latest appended vertex to the
    /// same radial field centered at the requested target over the whole surface.
    BrushField { inverse_radius_squared: f32 },
}
impl ScorePolicy {
    pub fn is_valid(self) -> bool {
        match self {
            Self::LatestVertexDistance => true,
            Self::BrushField {
                inverse_radius_squared: r,
            } => r.is_finite() && r > 0.,
        }
    }
}
pub fn score_centroid(p: [[f32; 3]; 3]) -> [f32; 3] {
    std::array::from_fn(|k| ((p[0][k] + p[1][k]) + p[2][k]) * (1.0f32 / 3.0))
}
pub fn score_squared_distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    (dx * dx + dy * dy) + dz * dz
}
pub fn brush_weight(c: [f32; 3], center: [f32; 3], inverse_radius_squared: f32) -> f32 {
    let distance = score_squared_distance(c, center);
    let denominator = 1.0 + inverse_radius_squared * distance;
    if !distance.is_finite() || !denominator.is_finite() {
        return f32::NAN;
    }
    1.0 / denominator
}
/// Nonfinite radial intermediates are represented as NaN and are ineligible.
/// 64 leaves, zero padding, lower+upper tree at strides 32..1; tile totals are
/// added in ascending order, then divided by the number of faces. Returns None
/// for an empty surface or any nonfinite term/accumulation.
pub fn reduce_score_terms(terms: impl IntoIterator<Item = f32>) -> Option<f32> {
    let mut leaves = [0.; 64];
    let mut used = 0;
    let mut count = 0usize;
    let mut total = 0.;
    for term in terms {
        if !term.is_finite() {
            return None;
        }
        leaves[used] = term;
        used += 1;
        count += 1;
        if used == 64 {
            total += tree(&mut leaves);
            leaves = [0.; 64];
            used = 0;
        }
    }
    if used > 0 {
        total += tree(&mut leaves);
    }
    if count == 0 {
        return None;
    }
    let score = total / count as f32;
    score.is_finite().then_some(score)
}
fn tree(leaves: &mut [f32; 64]) -> f32 {
    let mut stride = 32;
    while stride > 0 {
        for k in 0..stride {
            leaves[k] += leaves[k + stride];
        }
        stride /= 2;
    }
    leaves[0]
}
/// Independent materialized objective oracle. Callers must exclude programs that
/// appended no vertex; this helper cannot infer a mesh's source vertex count.
pub fn materialized_score(mesh: &Mesh, target: [f32; 3], policy: ScorePolicy) -> Option<f32> {
    if !policy.is_valid() || target.iter().any(|v| !v.is_finite()) {
        return None;
    }
    let anchor = *mesh.positions.last()?;
    match policy {
        ScorePolicy::LatestVertexDistance => {
            let s = score_squared_distance(anchor, target);
            s.is_finite().then_some(s)
        }
        ScorePolicy::BrushField {
            inverse_radius_squared: r,
        } => reduce_score_terms(mesh.triangles.iter().map(|t| {
            if t.iter().any(|&v| v as usize >= mesh.positions.len()) {
                return f32::NAN;
            }
            let c = score_centroid(t.map(|v| mesh.positions[v as usize]));
            if c.iter().any(|v| !v.is_finite()) {
                return f32::NAN;
            }
            let delta = brush_weight(c, anchor, r) - brush_weight(c, target, r);
            delta * delta
        })),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn radial_objective_has_analytical_audit_and_target_zero() {
        let m = Mesh {
            positions: vec![[0., 0., 0.], [2., 0., 0.], [0., 2., 0.], [0.5, 0.5, 0.]],
            triangles: vec![[0, 1, 2]],
            corner_uvs: vec![[[0.; 2]; 3]],
        };
        let policy = ScorePolicy::BrushField {
            inverse_radius_squared: 0.75,
        };
        assert_eq!(materialized_score(&m, [0.5, 0.5, 0.], policy), Some(0.));
        let score = materialized_score(&m, [2., 1., 0.], policy).unwrap();
        let c = [2f64 / 3., 2f64 / 3.];
        let weight =
            |p: [f64; 2]| 1. / (1. + 0.75 * ((c[0] - p[0]).powi(2) + (c[1] - p[1]).powi(2)));
        let exact = (weight([0.5, 0.5]) - weight([2., 1.])).powi(2);
        assert!((score as f64 - exact).abs() < 1e-7);
        assert_eq!(reduce_score_terms([]), None);
        assert_eq!(reduce_score_terms([f32::NAN]), None);
    }
    #[test]
    fn reduction_order_and_padding_are_explicit() {
        for n in [1, 3, 63, 64, 65, 128, 129] {
            assert_eq!(reduce_score_terms(vec![1.; n]), Some(1.));
        }
    }
}
