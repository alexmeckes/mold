use super::*;

/// Curved physical sections on a bounded tree. Unlike the legacy single-run
/// policy, wall depths are attached to corresponding contour bands, including
/// shared turn and junction miters. Only explicit leaf domains fade depth.
pub fn build_blended(
    source: &PolyMesh,
    faces: &[FaceId],
    edges: &[EdgeId],
    p: &CurvedParams,
) -> Result<OperationPlan, ModelError> {
    validate_curved(p)?;
    build_internal(
        source,
        faces,
        edges,
        &p.refined.profile,
        Some(&p.refined),
        Some(p),
        true,
        None,
    )
}

struct Leaf {
    root: [f64; 2],
    outward: [f64; 2],
    width: f64,
    depth: f64,
    extent: f64,
}
impl Leaf {
    fn local(&self, q: [f64; 2]) -> [f64; 2] {
        let d = sub(q, self.root);
        [
            d[0] * self.outward[0] + d[1] * self.outward[1],
            cross2(self.outward, d),
        ]
    }
    fn polygon(&self) -> Vec<[f64; 2]> {
        [
            [0., -self.width],
            [self.extent, -self.width],
            [self.extent, self.width],
            [0., self.width],
        ]
        .into_iter()
        .map(|p| {
            [
                self.root[0] + self.outward[0] * p[0] - self.outward[1] * p[1],
                self.root[1] + self.outward[1] * p[0] + self.outward[0] * p[1],
            ]
        })
        .collect()
    }
}

pub(super) struct DepthPolicy {
    leaves: Vec<Leaf>,
    length: f64,
    tip_slope: f64,
    body_slope: f64,
}
impl DepthPolicy {
    pub(super) fn with_mouth(
        nodes: &BTreeMap<VertexId, ([f64; 2], [f64; 3])>,
        adj: &BTreeMap<VertexId, Vec<VertexId>>,
        p: &CurvedParams,
        mouth: Option<VertexId>,
    ) -> Result<Self, ModelError> {
        let Cap::Taper { length } = p.refined.profile.cap else {
            unreachable!()
        };
        let leaves = adj
            .iter()
            .filter(|(v, ns)| ns.len() == 1 && mouth != Some(**v))
            .map(|(v, ns)| {
                let root = nodes[v].0;
                let d = sub(root, nodes[&ns[0]].0);
                let norm = d[0].hypot(d[1]);
                Leaf {
                    root,
                    outward: d.map(|x| x / norm),
                    depth: nodes[v].1[2],
                    width: nodes[v].1[0] + p.refined.shoulder_collar,
                    extent: length + nodes[v].1[0] + p.refined.shoulder_collar,
                }
            })
            .collect::<Vec<_>>();
        for (i, a) in leaves.iter().enumerate() {
            for b in &leaves[i + 1..] {
                if overlaps(&a.polygon(), &b.polygon()) {
                    return Err(unsupported("blended leaf taper domains overlap"));
                }
            }
        }
        Ok(Self {
            leaves,
            length,
            tip_slope: p.end_blend.tip_slope,
            body_slope: p.end_blend.body_slope,
        })
    }
    pub(super) fn validate_runs(&self, shape: &contour::Shape) -> Result<(), ModelError> {
        for (cell, role) in &shape.cells {
            if role != "runs" {
                continue;
            }
            let polygon = cell.iter().map(|i| shape.points[*i].q).collect::<Vec<_>>();
            for leaf in &self.leaves {
                if overlaps(&leaf.polygon(), &polygon) {
                    return Err(unsupported(
                        "blended leaf taper domain crosses a network run",
                    ));
                }
            }
        }
        Ok(())
    }
    pub(super) fn scaled_depth(&self, q: [f64; 2], interpolated: f64, fraction: f64) -> f64 {
        for leaf in &self.leaves {
            let [along, across] = leaf.local(q);
            if along > 0.
                && along <= leaf.extent * (1. + 1e-12)
                && across.abs() <= leaf.width * (1. + 1e-12)
            {
                return self.depth(q, leaf.depth * fraction);
            }
        }
        interpolated
    }
    pub(super) fn depth(&self, q: [f64; 2], section_depth: f64) -> f64 {
        for leaf in &self.leaves {
            let [along, across] = leaf.local(q);
            if along > 0.
                && along <= leaf.extent * (1. + 1e-12)
                && across.abs() <= leaf.width * (1. + 1e-12)
            {
                let fade = (1. - along / self.length).clamp(0., 1.);
                let h = fade * fade * (3. - 2. * fade)
                    - self.tip_slope * fade * (1. - fade).powi(2)
                    - self.body_slope * fade * fade * (fade - 1.);
                return section_depth * h;
            }
        }
        section_depth
    }
}

// Strict convex-domain intersection; touching at a leaf root is permitted.
fn overlaps(a: &[[f64; 2]], b: &[[f64; 2]]) -> bool {
    for polygon in [a, b] {
        for i in 0..polygon.len() {
            let edge = sub(polygon[(i + 1) % polygon.len()], polygon[i]);
            let axis = [-edge[1], edge[0]];
            let range = |ps: &[[f64; 2]]| {
                ps.iter()
                    .map(|p| p[0] * axis[0] + p[1] * axis[1])
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| {
                        (lo.min(x), hi.max(x))
                    })
            };
            let (al, ah) = range(a);
            let (bl, bh) = range(b);
            let tolerance =
                128. * f64::EPSILON * al.abs().max(ah.abs()).max(bl.abs()).max(bh.abs()).max(1.);
            if ah.min(bh) - al.max(bl) <= tolerance {
                return false;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_leaf_domains_reject_overlap_and_allow_root_contact() {
        let a = Leaf {
            root: [0., 0.],
            outward: [1., 0.],
            width: 0.25,
            depth: 0.1875,
            extent: 0.5,
        };
        let b = Leaf {
            root: [0., 0.],
            outward: [-1., 0.],
            width: 0.25,
            depth: 0.1875,
            extent: 0.5,
        };
        assert!(!overlaps(&a.polygon(), &b.polygon()));
        let c = Leaf {
            root: [0.25, 0.],
            outward: [1., 0.],
            width: 0.25,
            depth: 0.1875,
            extent: 0.5,
        };
        assert!(overlaps(&a.polygon(), &c.polygon()));
    }
    #[test]
    fn leaf_local_hermite_has_authored_end_slopes_and_no_influence_behind_root() {
        for sign in [-1., 1.] {
            let p = DepthPolicy {
                leaves: vec![Leaf {
                    root: [0., 0.],
                    outward: [1., 0.],
                    width: 0.375,
                    depth: 0.1875,
                    extent: 0.625,
                }],
                length: 0.25,
                tip_slope: 0.,
                body_slope: 0.,
            };
            assert_eq!(p.depth([-0.1, 0.], sign * 0.1875), sign * 0.1875);
            assert_eq!(p.depth([0.125, 0.25], sign * 0.1875), sign * 0.09375);
            assert_eq!(p.depth([0.25, 0.], sign * 0.1875), 0.);
            assert_eq!(p.depth([0.5, 0.], sign * 0.1875), 0.);
            let epsilon = 1e-7;
            assert!((p.depth([epsilon, 0.], sign * 0.1875) - sign * 0.1875).abs() / epsilon < 1e-5);
            assert!(p.depth([0.25 - epsilon, 0.], sign * 0.1875).abs() / epsilon < 1e-5);
        }
    }
}
