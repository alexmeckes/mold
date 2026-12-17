use super::*;
/// Homogeneous symmetric plane energy, accumulated in f64 from immutable input.
#[derive(Clone, Copy, Default)]
pub(super) struct Quadric([[f64; 4]; 4]);
impl Quadric {
    fn plane(p: [f32; 3], normal: [f64; 3], weight: f64) -> Self {
        let h = [
            normal[0],
            normal[1],
            normal[2],
            -dot(normal, p.map(f64::from)),
        ];
        Self(std::array::from_fn(|i| {
            std::array::from_fn(|j| weight * h[i] * h[j])
        }))
    }
    pub(super) fn plus(self, other: Self) -> Self {
        Self(std::array::from_fn(|i| {
            std::array::from_fn(|j| self.0[i][j] + other.0[i][j])
        }))
    }
    pub(super) fn energy(self, p: [f32; 3]) -> f64 {
        let h = [f64::from(p[0]), f64::from(p[1]), f64::from(p[2]), 1.];
        // Roundoff can make an analytically nonnegative plane sum slightly negative.
        (0..4)
            .map(|i| (0..4).map(|j| h[i] * self.0[i][j] * h[j]).sum::<f64>())
            .sum::<f64>()
            .max(0.)
    }
    pub(super) fn placements_inline(self, a: [f32; 3], b: [f32; 3]) -> Placements {
        let mut out = Placements::default();
        let mid = std::array::from_fn(|i| a[i] * 0.5 + b[i] * 0.5);
        out.push(mid);
        out.push(a);
        out.push(b);
        let direction = sub(b, a);
        let aa = a.map(f64::from);
        let denominator = (0..3)
            .map(|i| {
                (0..3)
                    .map(|j| direction[i] * self.0[i][j] * direction[j])
                    .sum::<f64>()
            })
            .sum::<f64>();
        if denominator > 0. {
            let numerator = (0..3)
                .map(|i| {
                    direction[i]
                        * ((0..3).map(|j| self.0[i][j] * aa[j]).sum::<f64>() + self.0[i][3])
                })
                .sum::<f64>();
            let t = (-numerator / denominator).clamp(0., 1.);
            out.push(std::array::from_fn(|i| (aa[i] + direction[i] * t) as f32));
        }
        // Scaled partial-pivot solve; singular/ill-conditioned systems retain the
        // endpoint, midpoint and one-dimensional segment optimum fallbacks.
        let mut matrix: [[f64; 4]; 3] =
            std::array::from_fn(|i| [self.0[i][0], self.0[i][1], self.0[i][2], -self.0[i][3]]);
        let scale = self.0[..3]
            .iter()
            .flat_map(|r| r[..3].iter())
            .map(|x| x.abs())
            .fold(0.0_f64, f64::max);
        let mut nonsingular = scale > 0.;
        for col in 0..3 {
            let row = (col..3)
                .max_by(|&a, &b| matrix[a][col].abs().total_cmp(&matrix[b][col].abs()))
                .unwrap();
            if matrix[row][col].abs() <= scale * 1e-12 {
                nonsingular = false;
                break;
            }
            matrix.swap(col, row);
            let pivot = matrix[col][col];
            for entry in &mut matrix[col][col..] {
                *entry /= pivot;
            }
            for row in 0..3 {
                if row == col {
                    continue;
                }
                let factor = matrix[row][col];
                let pivot_row = matrix[col];
                for (dst, &src) in matrix[row][col..].iter_mut().zip(&pivot_row[col..]) {
                    *dst -= factor * src;
                }
            }
        }
        if nonsingular {
            out.push(std::array::from_fn(|i| matrix[i][3] as f32));
        }
        out
    }
    #[cfg(test)]
    pub(super) fn placements(self, a: [f32; 3], b: [f32; 3]) -> Vec<[f32; 3]> {
        self.placements_inline(a, b).as_slice().to_vec()
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Placements {
    points: [[f32; 3]; 5],
    len: usize,
}
impl Placements {
    #[inline]
    fn push(&mut self, p: [f32; 3]) {
        if !p.iter().all(|x| x.is_finite()) {
            return;
        }
        if self.len > 0 && self.points[self.len - 1] == p {
            return;
        }
        self.points[self.len] = p;
        self.len += 1;
    }
    #[inline]
    pub(super) fn as_slice(&self) -> &[[f32; 3]] {
        &self.points[..self.len]
    }
}
pub(super) fn source_quadrics(
    m: &PolyMesh,
    options: &LodOptions,
) -> Result<BTreeMap<VertexId, Quadric>, ModelError> {
    let mut quadrics = m
        .vertices
        .keys()
        .map(|&v| (v, Quadric::default()))
        .collect::<BTreeMap<_, _>>();
    let mut normals = BTreeMap::new();
    for (&id, f) in &m.faces {
        let mut sum = [0.; 3];
        for t in face_triangles(m, f)? {
            let p = t.map(|i| m.vertices[&f.vertices[i]]);
            let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            let length = dot(n, n).sqrt();
            let q = Quadric::plane(p[0], n.map(|x| x / length), length * 0.5);
            for i in t {
                let v = f.vertices[i];
                quadrics.insert(v, quadrics[&v].plus(q));
            }
            for k in 0..3 {
                sum[k] += n[k];
            }
        }
        let length = dot(sum, sum).sqrt();
        normals.insert(id, sum.map(|x| x / length));
    }
    if options.method == LodMethod::QuadAware {
        let mut edge_faces = BTreeMap::<[VertexId; 2], Vec<FaceId>>::new();
        for (&id, f) in &m.faces {
            for (i, j) in f.boundary_corner_pairs()? {
                edge_faces
                    .entry(key([f.vertices[i], f.vertices[j]]))
                    .or_default()
                    .push(id);
            }
        }
        for e in m.edges.values() {
            let [a, b] = e.vertices;
            let direction = sub(m.vertices[&b], m.vertices[&a]);
            let length = dot(direction, direction).sqrt();
            let adjacent: Vec<[f64; 3]> = edge_faces
                .get(&key(e.vertices))
                .into_iter()
                .flatten()
                .map(|id| normals[id])
                .collect();
            let angle = if adjacent.len() == 2 {
                dot(adjacent[0], adjacent[1]).clamp(-1., 1.).acos() / std::f64::consts::PI
            } else {
                1.
            };
            for normal in adjacent {
                let n = cross(direction.map(|x| x / length), normal);
                let norm = dot(n, n).sqrt();
                if norm <= 1e-12 {
                    continue;
                }
                let q = Quadric::plane(
                    m.vertices[&a],
                    n.map(|x| x / norm),
                    options.feature_weight * length * angle.max(0.01),
                );
                for v in [a, b] {
                    quadrics.insert(v, quadrics[&v].plus(q));
                }
            }
        }
    }
    Ok(quadrics)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn singular_plane_falls_back_and_full_rank_finds_intersection() {
        let plane = Quadric::plane([0., 0., 2.], [0., 0., 1.], 1.);
        let candidates = plane.placements([0., 0., 2.], [2., 0., 2.]);
        assert!(candidates.iter().all(|p| p.iter().all(|x| x.is_finite())));
        assert!(candidates.contains(&[1., 0., 2.]));
        let q = plane
            .plus(Quadric::plane([1., 0., 0.], [1., 0., 0.], 1.))
            .plus(Quadric::plane([0., 3., 0.], [0., 1., 0.], 1.));
        assert!(q.placements([0.; 3], [4.; 3]).contains(&[1., 3., 2.]));
        assert_eq!(q.energy([1., 3., 2.]), 0.);
    }
}
