//! Analytic Gauss–Newton rows for finite CC1 triangle orientations.
use super::*;
struct FrameRows {
    corners: [Weights; 3],
    normal: Point,
    tangent: Option<Point>,
}
struct Row {
    residual: f64,
    gradient: BTreeMap<VertexId, Point>,
}
pub(super) struct FitSystem<'a> {
    base: CoordinateSystem<'a>,
    frames: Vec<FrameRows>,
    nonlinear: bool,
}
impl<'a> FitSystem<'a> {
    pub(super) fn new(
        base: CoordinateSystem<'a>,
        check: &ReconstructionCheck,
        _origin: Point,
    ) -> Result<Self, ModelError> {
        let nonlinear = check.frame_mode == FrameMode::Orientation;
        let mut frames = Vec::new();
        if nonlinear {
            for f in &check.authored.frames {
                let mut rows = Vec::new();
                for s in corners(&f.sample) {
                    let mut row = Weights::new();
                    for (mask, w) in sample_masks(&check.source, &s)? {
                        add_weights(&mut row, &mask, w);
                    }
                    rows.push(row);
                }
                frames.push(FrameRows {
                    corners: rows.try_into().unwrap(),
                    normal: unit(f.normal)?,
                    tangent: f.tangent.map(unit).transpose()?,
                });
            }
        }
        Ok(Self {
            base,
            frames,
            nonlinear,
        })
    }
    fn rows(
        &self,
        p: &BTreeMap<VertexId, Point>,
        free: &[VertexId],
    ) -> Result<Vec<Row>, ModelError> {
        let mut out = Vec::new();
        let mut append = |weights: &Weights, target: Point, factor: f64| {
            let actual: Point =
                std::array::from_fn(|k| weights.iter().map(|(v, w)| w * p[v][k]).sum());
            for k in 0..3 {
                out.push(Row {
                    residual: (actual[k] - target[k]) * factor,
                    gradient: weights
                        .iter()
                        .map(|(&v, &w)| {
                            (
                                v,
                                std::array::from_fn(|j| if j == k { w * factor } else { 0. }),
                            )
                        })
                        .collect(),
                });
            }
        };
        let count = self.base.rows.len() + self.frames.len();
        let factor = 1. / (count.max(1) as f64).sqrt();
        for (r, &t) in self.base.rows.iter().zip(self.base.targets) {
            append(r, t, factor);
        }
        for r in self.base.bending_rows {
            append(r, [0.; 3], self.base.bw.sqrt());
        }
        for &v in free {
            append(
                &Weights::from([(v, 1.)]),
                self.base.rest[&v],
                self.base.reg.sqrt(),
            );
        }
        for f in &self.frames {
            let q: [Point; 3] = std::array::from_fn(|i| {
                std::array::from_fn(|k| f.corners[i].iter().map(|(v, w)| w * p[v][k]).sum())
            });
            let a = sub(q[1], q[0]);
            let b = sub(q[2], q[0]);
            let nraw = cross(a, b);
            let nlen = norm(nraw);
            let alen = norm(a);
            if !nlen.is_finite() || !alen.is_finite() || nlen <= 0. || alen <= 0. {
                return Err(unsupported(
                    "orientation linearization has degenerate finite triangle",
                ));
            }
            let n = nraw.map(|x| x / nlen);
            let t = a.map(|x| x / alen);
            let ids = f
                .corners
                .iter()
                .flat_map(|r| r.keys().copied())
                .collect::<BTreeSet<_>>();
            for (actual, target, is_normal) in [(n, Some(f.normal), true), (t, f.tangent, false)] {
                let Some(target) = target else { continue };
                let mut gradients = [BTreeMap::new(), BTreeMap::new(), BTreeMap::new()];
                for &v in &ids {
                    let wa = f.corners[1].get(&v).copied().unwrap_or(0.)
                        - f.corners[0].get(&v).copied().unwrap_or(0.);
                    let wb = f.corners[2].get(&v).copied().unwrap_or(0.)
                        - f.corners[0].get(&v).copied().unwrap_or(0.);
                    let mut jac = [[0.; 3]; 3];
                    for (j, basis) in [
                        [true, false, false],
                        [false, true, false],
                        [false, false, true],
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let da = basis.map(|active| if active { wa } else { 0. });
                        let db = basis.map(|active| if active { wb } else { 0. });
                        let raw = if is_normal {
                            let x = cross(da, b);
                            let y = cross(a, db);
                            std::array::from_fn(|k| x[k] + y[k])
                        } else {
                            da
                        };
                        let projection = dot(actual, raw);
                        let len = if is_normal { nlen } else { alen };
                        for k in 0..3 {
                            jac[k][j] = (raw[k] - actual[k] * projection) / len * factor;
                        }
                    }
                    for k in 0..3 {
                        gradients[k].insert(v, jac[k]);
                    }
                }
                for (k, gradient) in gradients.into_iter().enumerate() {
                    out.push(Row {
                        residual: (actual[k] - target[k]) * factor,
                        gradient,
                    });
                }
            }
        }
        if out.iter().any(|r| {
            !r.residual.is_finite() || r.gradient.values().flatten().any(|x| !x.is_finite())
        }) {
            return Err(unsupported(
                "orientation residual or analytic Jacobian is nonfinite",
            ));
        }
        Ok(out)
    }
    pub(super) fn objective(&self, p: &BTreeMap<VertexId, Point>, free: &[VertexId]) -> f64 {
        if !self.nonlinear {
            return self.base.objective(p, free);
        }
        self.rows(p, free)
            .map(|r| r.iter().map(|r| r.residual * r.residual).sum())
            .unwrap_or(f64::INFINITY)
    }
    fn diagonal_target(&self, v: VertexId, p: &BTreeMap<VertexId, Point>, rows: &[Row]) -> Point {
        let mut g = [0.; 3];
        let mut d = [0.; 3];
        for row in rows {
            if let Some(a) = row.gradient.get(&v) {
                for k in 0..3 {
                    g[k] += a[k] * row.residual;
                    d[k] += a[k] * a[k];
                }
            }
        }
        // One positive scalar for xyz preserves Euclidean-ball KKT fixed points.
        let diagonal = d.into_iter().fold(0., f64::max);
        let q = std::array::from_fn(|k| p[&v][k] - g[k] / diagonal);
        self.project(v, q)
    }
    fn project(&self, v: VertexId, q: Point) -> Point {
        let delta = sub(q, self.base.rest[&v]);
        let length = norm(delta);
        if length > self.base.radius {
            std::array::from_fn(|k| self.base.rest[&v][k] + delta[k] * self.base.radius / length)
        } else {
            q
        }
    }
    pub(super) fn residual(&self, p: &BTreeMap<VertexId, Point>, free: &[VertexId]) -> f64 {
        if !self.nonlinear {
            return self.base.residual(p, free);
        }
        // Include regularization for every editable control even when checking a block.
        let all = self
            .base
            .rest
            .keys()
            .copied()
            .filter(|v| free.contains(v))
            .collect::<Vec<_>>();
        let Ok(rows) = self.rows(p, &all) else {
            return f64::INFINITY;
        };
        free.iter()
            .map(|&v| {
                let r = norm(sub(self.diagonal_target(v, p, &rows), p[&v]));
                if r.is_finite() { r } else { f64::INFINITY }
            })
            .fold(0., f64::max)
    }
    pub(super) fn target(&self, v: VertexId, p: &BTreeMap<VertexId, Point>) -> Point {
        if !self.nonlinear {
            return self.base.target(v, p);
        }
        match self.rows(p, &[v]) {
            Ok(rows) => self.diagonal_target(v, p, &rows),
            Err(_) => [f64::NAN; 3],
        }
    }
    pub(super) fn block_target(
        &self,
        block: &[VertexId],
        p: &BTreeMap<VertexId, Point>,
    ) -> Result<BTreeMap<VertexId, Point>, ModelError> {
        if !self.nonlinear {
            return self.base.block_target(block, p);
        }
        if block.is_empty() || block.len() > MAX_BLOCK_CONTROLS {
            return Err(invalid("orientation block exceeds 81 controls"));
        }
        let n = block.len() * 3;
        let lookup = block
            .iter()
            .enumerate()
            .map(|(i, &v)| (v, i))
            .collect::<BTreeMap<_, _>>();
        let rows = self.rows(p, block)?;
        let mut h = vec![0.; n * n];
        let mut rhs = vec![0.; n];
        for row in rows {
            let active = row
                .gradient
                .iter()
                .filter_map(|(v, a)| lookup.get(v).map(|&i| (i, *a)))
                .collect::<Vec<_>>();
            for &(i, a) in &active {
                for (k, &ak) in a.iter().enumerate() {
                    let x = i * 3 + k;
                    rhs[x] -= ak * row.residual;
                    for &(j, b) in &active {
                        for (l, &bl) in b.iter().enumerate() {
                            let y = j * 3 + l;
                            if y <= x {
                                h[x * n + y] += ak * bl;
                            }
                        }
                    }
                }
            }
        }
        for i in 0..n {
            for j in 0..=i {
                let v = h[i * n + j] - (0..j).map(|k| h[i * n + k] * h[j * n + k]).sum::<f64>();
                if !v.is_finite() || (i == j && v <= 0.) {
                    return Err(unsupported(
                        "orientation normal equations are not finite positive definite",
                    ));
                }
                h[i * n + j] = if i == j { v.sqrt() } else { v / h[j * n + j] };
            }
        }
        for i in 0..n {
            rhs[i] = (rhs[i] - (0..i).map(|j| h[i * n + j] * rhs[j]).sum::<f64>()) / h[i * n + i];
        }
        for i in (0..n).rev() {
            rhs[i] =
                (rhs[i] - (i + 1..n).map(|j| h[j * n + i] * rhs[j]).sum::<f64>()) / h[i * n + i];
        }
        let mut out = p.clone();
        for (i, &v) in block.iter().enumerate() {
            let q = std::array::from_fn(|k| p[&v][k] + rhs[i * 3 + k]);
            if q.iter().any(|x| !x.is_finite()) {
                return Err(unsupported("orientation step is nonfinite"));
            }
            out.insert(v, self.project(v, q));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalized_cross_and_edge_jacobians_match_independent_central_differences() {
        let ids = [VertexId(1), VertexId(2), VertexId(3)];
        let rest = BTreeMap::from([
            (ids[0], [0.1, 0.2, 0.3]),
            (ids[1], [1.4, 0.1, 0.5]),
            (ids[2], [0.7, 1.2, 0.9]),
        ]);
        let frames = vec![FrameRows {
            corners: ids.map(|v| Weights::from([(v, 1.)])),
            normal: unit([0.1, 0.2, 1.]).unwrap(),
            tangent: Some(unit([1., -0.5, 0.]).unwrap()),
        }];
        let system = FitSystem {
            base: CoordinateSystem {
                rest: &rest,
                rows: &[],
                targets: &[],
                bending_rows: &[],
                reg: 0.01,
                bw: 0.,
                radius: 10.,
            },
            frames,
            nonlinear: true,
        };
        let rows = system.rows(&rest, &ids).unwrap();
        for &v in &ids {
            for k in 0..3 {
                let mut a = rest.clone();
                let mut b = rest.clone();
                a.get_mut(&v).unwrap()[k] += 1e-6;
                b.get_mut(&v).unwrap()[k] -= 1e-6;
                let ar = system.rows(&a, &ids).unwrap();
                let br = system.rows(&b, &ids).unwrap();
                for (i, row) in rows.iter().enumerate() {
                    let numeric = (ar[i].residual - br[i].residual) / 2e-6;
                    let analytic = row.gradient.get(&v).map_or(0., |g| g[k]);
                    assert!(
                        (numeric - analytic).abs() < 2e-10,
                        "row {i} coordinate {k}: {numeric} != {analytic}"
                    );
                }
            }
        }
    }
}
