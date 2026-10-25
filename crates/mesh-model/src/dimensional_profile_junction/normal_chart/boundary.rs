//! Projected-domain certification, kept separate from inverse iteration.
use super::*;

pub(super) fn audit_boundary(
    outline: &[[f64; 2]],
    minimum: f64,
    residual: f64,
) -> Result<(), ModelError> {
    // Oriented disk + positive triangle Jacobians + simple convex boundary
    // gives a one-to-one projected triangulation (positive winding degree1).
    for i in 0..outline.len() {
        let a = outline[i];
        let b = outline[(i + 1) % outline.len()];
        let edge = [b[0] - a[0], b[1] - a[1]];
        if edge[0].hypot(edge[1]) <= minimum * 1e-10 {
            return Err(unsupported("normal chart boundary projection collapses"));
        }
        for p in outline {
            if cross2(edge, [p[0] - a[0], p[1] - a[1]]) < -residual * edge[0].hypot(edge[1]) {
                return Err(unsupported("normal chart requires a convex projected disk"));
            }
        }
    }
    // Explicitly reject projected boundary self-contact, intersections and
    // backtracking, rather than inferring simplicity from the 3D disk.
    for i in 0..outline.len() {
        let a = outline[i];
        let b = outline[(i + 1) % outline.len()];
        let previous = outline[(i + outline.len() - 1) % outline.len()];
        let entering = [a[0] - previous[0], a[1] - previous[1]];
        let leaving = [b[0] - a[0], b[1] - a[1]];
        if cross2(entering, leaving).abs()
            <= residual * (entering[0].hypot(entering[1]) + leaving[0].hypot(leaving[1]))
            && entering[0] * leaving[0] + entering[1] * leaving[1] <= 0.
        {
            return Err(unsupported("normal chart boundary projection backtracks"));
        }
        for j in i + 1..outline.len() {
            if j == i + 1 || (i == 0 && j == outline.len() - 1) {
                continue;
            }
            let c = outline[j];
            let d = outline[(j + 1) % outline.len()];
            if (0..2).any(|k| {
                a[k].max(b[k]) + residual < c[k].min(d[k])
                    || c[k].max(d[k]) + residual < a[k].min(b[k])
            }) {
                continue;
            }
            let ab = [b[0] - a[0], b[1] - a[1]];
            let cd = [d[0] - c[0], d[1] - c[1]];
            let orient = |edge: [f64; 2], origin: [f64; 2], p: [f64; 2]| {
                cross2(edge, [p[0] - origin[0], p[1] - origin[1]])
            };
            let eps = residual * (ab[0].hypot(ab[1]) + cd[0].hypot(cd[1]));
            let values = [
                orient(ab, a, c),
                orient(ab, a, d),
                orient(cd, c, a),
                orient(cd, c, b),
            ];
            let straddles = |x: f64, y: f64| (x <= eps && y >= -eps) || (y <= eps && x >= -eps);
            if straddles(values[0], values[1]) && straddles(values[2], values[3]) {
                return Err(unsupported(
                    "normal chart projected boundary intersects or self-contacts",
                ));
            }
        }
    }
    Ok(())
}
