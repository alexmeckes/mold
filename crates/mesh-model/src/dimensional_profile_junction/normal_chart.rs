//! Certified bounded inverse of an immutable geometric normal-offset chart.
//!
//! Support is deliberately conservative: an oriented graph over a convex disk,
//! with a conservative f64 contraction certificate and explicit residual bounds,
//! rather than an exact-predicate proof. A projected fixed point is only a
//! solver iterate; it never substitutes for a failed reconstruction audit.
use super::*;

#[derive(Clone, Debug)]
pub(super) struct ChartSample {
    pub point: [f64; 3],
    pub baseline: [f64; 3],
    pub normal: [f64; 3],
    pub signed_depth: f64,
    pub coordinates: [f64; 2],
    pub triangle: usize,
    pub barycentric: [f64; 3],
    pub reconstruction_residual: f64,
}

struct Triangle {
    points: [[f64; 3]; 3],
    normals: [[f64; 3]; 3],
    chart: [[f64; 3]; 3],
    gradients: [[f64; 2]; 3],
}

pub(super) struct NormalChart {
    origin: [f64; 3],
    axes: [[f64; 3]; 3],
    triangles: Vec<Triangle>,
    boundary: Vec<[f64; 2]>,
    distance: f64,
    residual: f64,
    contraction: f64,
    heights: [f64; 2],
}

fn minus(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}
fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let length = norm(a);
    if !length.is_finite() || length <= 0. {
        return Err(unsupported("normal chart has unresolved frame"));
    }
    Ok(a.map(|x| x / length))
}
fn cross2(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn audit_boundary(outline: &[[f64; 2]], minimum: f64, residual: f64) -> Result<(), ModelError> {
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

impl NormalChart {
    pub fn new(
        reference: &character_topology::ReferenceSurface,
        chart_normal: [f64; 3],
    ) -> Result<Self, ModelError> {
        if !reference.max_distance.is_finite()
            || reference.max_distance <= 0.
            || reference.max_distance > 1e6
        {
            return Err(invalid("normal chart requires max_distance in (0,1e6]"));
        }
        let target = character_topology::filtered_reference(reference)?;
        validate(&target)?;
        if target
            .faces
            .values()
            .any(|face| !face.hole_starts.is_empty())
        {
            return Err(unsupported(
                "normal chart reference polygons cannot contain holes",
            ));
        }
        let (boundary, _) = quad_junction::disk(
            &target
                .faces
                .values()
                .map(|f| f.vertices.clone())
                .collect::<Vec<_>>(),
            None,
        )?;
        let represented = triangulate(&target)?;
        if represented.mesh.triangles.is_empty() || represented.mesh.triangles.len() > 2048 {
            return Err(unsupported(
                "normal chart requires 1..2048 represented triangles",
            ));
        }
        let normals = conform::area_weighted_geometric_normals(&target)?;
        // The immutable reference fixes the chart frame. Source-area normals
        // only check orientation; scalar or source-center edits cannot select
        // a different metric plane. Reference area and anchored boundary edge
        // also make this frame equivariant under rigid transforms.
        let mut area = [0.; 3];
        for indices in &represented.mesh.triangles {
            let p = indices.map(|v| represented.mesh.positions[v as usize].map(f64::from));
            let normal = cross(minus(p[1], p[0]), minus(p[2], p[0]));
            for k in 0..3 {
                area[k] += normal[k];
            }
        }
        let z = unit(area)?;
        if dot(z, unit(chart_normal)?) <= 0.5 {
            return Err(unsupported(
                "normal chart source orientation opposes its immutable reference frame",
            ));
        }
        let origin = target.vertices[&boundary[0]].map(f64::from);
        let edge = minus(target.vertices[&boundary[1]].map(f64::from), origin);
        let x = unit(std::array::from_fn(|k| edge[k] - dot(edge, z) * z[k]))?;
        let y = cross(z, x);
        let axes = [x, y, z];
        let local = |p: [f64; 3]| axes.map(|axis| dot(minus(p, origin), axis));
        let outline = boundary
            .iter()
            .map(|id| {
                let p = local(target.vertices[id].map(f64::from));
                [p[0], p[1]]
            })
            .collect::<Vec<_>>();
        let mut minimum = f64::INFINITY;
        let mut height = [f64::INFINITY, f64::NEG_INFINITY];
        let mut g: f64 = 0.;
        let mut s: f64 = 0.;
        let mut ds: f64 = 0.;
        let mut triangles = Vec::new();
        for (i, indices) in represented.mesh.triangles.iter().enumerate() {
            let points = indices.map(|v| represented.mesh.positions[v as usize].map(f64::from));
            let chart = points.map(local);
            for p in chart {
                height[0] = height[0].min(p[2]);
                height[1] = height[1].max(p[2]);
            }
            let a = [chart[1][0] - chart[0][0], chart[1][1] - chart[0][1]];
            let b = [chart[2][0] - chart[0][0], chart[2][1] - chart[0][1]];
            let determinant = cross2(a, b);
            let area = norm(cross(
                minus(points[1], points[0]),
                minus(points[2], points[0]),
            ));
            for j in 0..3 {
                let length = norm(minus(points[j], points[(j + 1) % 3]));
                minimum = minimum.min(length).min(area / length);
            }
            if !determinant.is_finite() || determinant <= area * 1e-8 {
                return Err(unsupported(
                    "normal chart requires consistently oriented nondegenerate graph triangles",
                ));
            }
            let gradients = [
                [(a[1] - b[1]) / determinant, (b[0] - a[0]) / determinant],
                [b[1] / determinant, -b[0] / determinant],
                [-a[1] / determinant, a[0] / determinant],
            ];
            let ns = normals[i];
            let components = ns.map(|n| axes.map(|axis| dot(n, axis)));
            let min_z = components
                .iter()
                .map(|n| n[2])
                .fold(f64::INFINITY, f64::min);
            if min_z <= 0.5 {
                return Err(unsupported(
                    "normal chart geometric normals require a common strict hemisphere",
                ));
            }
            let max_xy = components
                .iter()
                .map(|n| n[0].hypot(n[1]))
                .fold(0., f64::max);
            let gradient_height: [f64; 2] =
                std::array::from_fn(|k| (0..3).map(|j| chart[j][2] * gradients[j][k]).sum());
            let dm: [[f64; 2]; 3] = std::array::from_fn(|k| {
                std::array::from_fn(|axis| {
                    (0..3).map(|j| components[j][k] * gradients[j][axis]).sum()
                })
            });
            let xy_gradient =
                (dm[0][0].powi(2) + dm[0][1].powi(2) + dm[1][0].powi(2) + dm[1][1].powi(2)).sqrt();
            g = g.max(gradient_height[0].hypot(gradient_height[1]));
            s = s.max(max_xy / min_z);
            ds = ds.max(xy_gradient / min_z + max_xy * dm[2][0].hypot(dm[2][1]) / min_z.powi(2));
            triangles.push(Triangle {
                points,
                normals: ns,
                chart,
                gradients,
            });
        }
        if !minimum.is_finite() || minimum <= 0. {
            return Err(unsupported("normal chart has unresolved feature scale"));
        }
        let magnitude = target
            .vertices
            .values()
            .flatten()
            .map(|x| f64::from(x.abs()))
            .fold(1., f64::max);
        let residual = (minimum * 1e-12)
            .max(magnitude * f64::EPSILON * 64.)
            .min(minimum * 1e-8);
        audit_boundary(&outline, minimum, residual)?;
        let distance = f64::from(reference.max_distance);
        let contraction = g * s + (distance + height[1] - height[0]) * ds;
        if !contraction.is_finite() || contraction >= 0.9 {
            return Err(unsupported(
                "normal chart cannot certify unique inverse within its distance bound",
            ));
        }
        Ok(Self {
            origin,
            axes,
            triangles,
            boundary: outline,
            distance,
            residual,
            contraction,
            heights: height,
        })
    }

    pub fn coordinates(&self, baseline: [f64; 3]) -> [f64; 2] {
        let p = minus(baseline, self.origin);
        [dot(p, self.axes[0]), dot(p, self.axes[1])]
    }

    pub fn lookup(
        &self,
        coordinates: [f64; 2],
        signed_depth: f64,
    ) -> Result<ChartSample, ModelError> {
        if coordinates.iter().any(|x| !x.is_finite())
            || !signed_depth.is_finite()
            || signed_depth.abs() > self.distance
        {
            return Err(invalid(
                "normal chart lookup requires finite coordinates and bounded signed depth",
            ));
        }
        let mut result: Option<ChartSample> = None;
        for (i, triangle) in self.triangles.iter().enumerate() {
            let offset = [
                coordinates[0] - triangle.chart[0][0],
                coordinates[1] - triangle.chart[0][1],
            ];
            let mut weights = [0.; 3];
            for (j, weight) in weights.iter_mut().enumerate().skip(1) {
                *weight =
                    triangle.gradients[j][0] * offset[0] + triangle.gradients[j][1] * offset[1];
            }
            weights[0] = 1. - weights[1] - weights[2];
            if weights.iter().any(|x| *x < -1e-10 || *x > 1. + 1e-10) {
                continue;
            }
            let baseline =
                std::array::from_fn(|k| (0..3).map(|j| weights[j] * triangle.points[j][k]).sum());
            let m =
                std::array::from_fn(|k| (0..3).map(|j| weights[j] * triangle.normals[j][k]).sum());
            let normal = unit(m)?;
            let point = std::array::from_fn(|k| baseline[k] + signed_depth * normal[k]);
            self.audit_jacobian(triangle, weights, signed_depth)?;
            let coherent_coordinates = self.coordinates(baseline);
            if (coherent_coordinates[0] - coordinates[0])
                .hypot(coherent_coordinates[1] - coordinates[1])
                > self.residual
            {
                return Err(unsupported(
                    "normal chart barycentric baseline disagrees with chart coordinates",
                ));
            }
            let sample = ChartSample {
                point,
                baseline,
                normal,
                signed_depth,
                coordinates: coherent_coordinates,
                triangle: i,
                barycentric: weights,
                reconstruction_residual: 0.,
            };
            self.audit_provenance(&sample)?;
            if let Some(previous) = &result {
                if norm(minus(previous.baseline, sample.baseline)) > self.residual * 4.
                    || norm(minus(previous.normal, sample.normal)) > 1e-10
                {
                    return Err(unsupported(
                        "normal chart lookup has inequivalent triangle frames",
                    ));
                }
            } else {
                result = Some(sample);
            }
        }
        result.ok_or_else(|| unsupported("normal chart coordinates miss the authorized background"))
    }

    fn audit_provenance(&self, sample: &ChartSample) -> Result<(), ModelError> {
        let triangle = self
            .triangles
            .get(sample.triangle)
            .ok_or_else(|| invalid("normal chart sample references missing triangle"))?;
        if sample
            .barycentric
            .iter()
            .any(|w| !w.is_finite() || *w < -1e-10 || *w > 1. + 1e-10)
            || (sample.barycentric.iter().sum::<f64>() - 1.).abs() > 1e-12
        {
            return Err(unsupported(
                "normal chart sample has invalid barycentric provenance",
            ));
        }
        let baseline = std::array::from_fn(|k| {
            (0..3)
                .map(|j| sample.barycentric[j] * triangle.points[j][k])
                .sum()
        });
        if norm(minus(baseline, sample.baseline)) > self.residual {
            return Err(unsupported(
                "normal chart sample baseline disagrees with triangle provenance",
            ));
        }
        Ok(())
    }

    fn audit_jacobian(
        &self,
        triangle: &Triangle,
        weights: [f64; 3],
        depth: f64,
    ) -> Result<(), ModelError> {
        let m = std::array::from_fn(|k| (0..3).map(|j| weights[j] * triangle.normals[j][k]).sum());
        let n = unit(m)?;
        let length = norm(m);
        let derivatives: [[f64; 3]; 2] = std::array::from_fn(|axis| {
            let dm = std::array::from_fn(|k| {
                (0..3)
                    .map(|j| triangle.normals[j][k] * triangle.gradients[j][axis])
                    .sum()
            });
            std::array::from_fn(|k| {
                (0..3)
                    .map(|j| triangle.points[j][k] * triangle.gradients[j][axis])
                    .sum::<f64>()
                    + depth * (dm[k] - n[k] * dot(n, dm)) / length
            })
        });
        let determinant = dot(cross(derivatives[0], derivatives[1]), n);
        if !determinant.is_finite() || determinant <= 1e-8 {
            return Err(unsupported(
                "normal chart offset Jacobian is singular or reverses orientation",
            ));
        }
        Ok(())
    }

    fn project_domain(&self, q: [f64; 2]) -> [f64; 2] {
        let mut inside = true;
        let mut nearest = (f64::INFINITY, q);
        for i in 0..self.boundary.len() {
            let a = self.boundary[i];
            let b = self.boundary[(i + 1) % self.boundary.len()];
            let e = [b[0] - a[0], b[1] - a[1]];
            let d = [q[0] - a[0], q[1] - a[1]];
            if cross2(e, d) < 0. {
                inside = false;
            }
            let t = ((e[0] * d[0] + e[1] * d[1]) / (e[0] * e[0] + e[1] * e[1])).clamp(0., 1.);
            let hit = [a[0] + t * e[0], a[1] + t * e[1]];
            let distance = (hit[0] - q[0]).hypot(hit[1] - q[1]);
            if distance < nearest.0 {
                nearest = (distance, hit);
            }
        }
        if inside { q } else { nearest.1 }
    }

    pub fn inverse(&self, point: [f64; 3]) -> Result<ChartSample, ModelError> {
        if point.iter().any(|x| !x.is_finite()) {
            return Err(invalid("normal chart inverse requires a finite point"));
        }
        let local = self.axes.map(|axis| dot(minus(point, self.origin), axis));
        if local[2] < self.heights[0] - self.distance || local[2] > self.heights[1] + self.distance
        {
            return Err(unsupported(
                "normal chart point exceeds its distance envelope",
            ));
        }
        let mut q = self.project_domain([local[0], local[1]]);
        for _ in 0..512 {
            let sample = self.lookup(q, 0.)?;
            let nz = dot(sample.normal, self.axes[2]);
            let height = dot(minus(sample.baseline, self.origin), self.axes[2]);
            let h = (local[2] - height) / nz;
            let next = self.project_domain([
                local[0] - h * dot(sample.normal, self.axes[0]),
                local[1] - h * dot(sample.normal, self.axes[1]),
            ]);
            let step = (next[0] - q[0]).hypot(next[1] - q[1]);
            q = next;
            if step / (1. - self.contraction) <= self.residual * 0.125 {
                let base = self.lookup(q, 0.)?;
                let depth = dot(minus(point, base.baseline), base.normal);
                if depth.abs() > self.distance {
                    return Err(unsupported("normal chart inverse exceeds max_distance"));
                }
                let mut result = self.lookup(q, depth)?;
                let error = norm(minus(result.point, point));
                if error > self.residual {
                    return Err(unsupported(
                        "normal chart inverse fails reconstruction residual",
                    ));
                }
                result.reconstruction_residual = error;
                return Ok(result);
            }
        }
        Err(unsupported(
            "normal chart inverse failed bounded convergence",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference(curvature: f32, distance: f32) -> character_topology::ReferenceSurface {
        let mut mesh = PolyMesh::default();
        let mut ids = Vec::new();
        for y in -1..=1 {
            for x in -1..=1 {
                let (x, y) = (x as f32, y as f32);
                ids.push(add_vertex(&mut mesh, [x, y, curvature * (x * x + 0.5 * y * y)]).unwrap());
            }
        }
        for y in 0..2 {
            for x in 0..2 {
                let i = y * 3 + x;
                add_face(
                    &mut mesh,
                    vec![ids[i], ids[i + 1], ids[i + 4], ids[i + 3]],
                    vec![[0.; 2]; 4],
                    0,
                )
                .unwrap();
            }
        }
        rebuild_edges(&mut mesh).unwrap();
        character_topology::ReferenceSurface {
            faces: mesh.faces.keys().copied().collect(),
            mesh,
            max_distance: distance,
        }
    }

    #[test]
    fn curved_normal_offset_inverse_recovers_baseline_and_signed_depth() {
        let chart = NormalChart::new(&reference(0.04, 0.5), [0., 0., 1.]).unwrap();
        for coordinates in [[0.25, 0.4], [0.8, 1.2], [1.4, 1.6], [1., 1.]] {
            for depth in [-0.3, 0., 0.3] {
                let forward = chart.lookup(coordinates, depth).unwrap();
                let inverse = chart.inverse(forward.point).unwrap();
                assert!(norm(minus(inverse.baseline, forward.baseline)) < 1e-10);
                assert!((inverse.signed_depth - depth).abs() < 1e-10);
                assert!(inverse.reconstruction_residual < 1e-10);
                assert!(inverse.barycentric.iter().all(|w| *w >= -1e-10));
                assert!(inverse.triangle < 8);
            }
        }
    }

    #[test]
    fn tilted_source_frame_cannot_change_immutable_reference_chart() {
        let reference = reference(0.04, 0.5);
        let preferred = [0.06, 0., (1_f64 - 0.06_f64.powi(2)).sqrt()];
        let chart = NormalChart::new(&reference, preferred).unwrap();
        let unchanged = NormalChart::new(&reference, [0., 0., 1.]).unwrap();
        assert_eq!(chart.axes, unchanged.axes);
        let sample = chart.lookup([0.5, 0.5], 0.25).unwrap();
        let inverse = chart.inverse(sample.point).unwrap();
        assert!(norm(minus(sample.baseline, inverse.baseline)) < 1e-10);
        assert!((inverse.signed_depth - 0.25).abs() < 1e-10);
    }

    #[test]
    fn reference_chart_lookup_and_inverse_follow_rigid_rotation_and_translation() {
        // Dyadic coordinates keep the transformed reference exactly representable
        // in f32; this test isolates chart covariance from source quantization.
        let reference = reference(0.0625, 0.5);
        let chart = NormalChart::new(&reference, [0., 0., 1.]).unwrap();
        let transform = |p: [f64; 3]| [p[2] + 4., p[1] - 2., 8. - p[0]];
        let rotate = |p: [f64; 3]| [p[2], p[1], -p[0]];
        let mut transformed = reference.clone();
        for p in transformed.mesh.vertices.values_mut() {
            *p = transform(p.map(f64::from)).map(|x| x as f32);
        }
        let rotated = NormalChart::new(&transformed, [1., 0., 0.]).unwrap();
        for coordinates in [[0.25, 0.4], [1., 1.], [1.4, 1.6]] {
            for depth in [-0.25, 0., 0.25] {
                let before = chart.lookup(coordinates, depth).unwrap();
                let after = rotated.lookup(coordinates, depth).unwrap();
                assert!(norm(minus(after.point, transform(before.point))) < 1e-11);
                assert!(norm(minus(after.baseline, transform(before.baseline))) < 1e-11);
                assert!(norm(minus(after.normal, rotate(before.normal))) < 1e-12);
                let inverse = rotated.inverse(transform(before.point)).unwrap();
                assert!(norm(minus(inverse.baseline, transform(before.baseline))) < 1e-11);
                assert!((inverse.signed_depth - depth).abs() < 1e-11);
                assert!(
                    (inverse.coordinates[0] - coordinates[0])
                        .hypot(inverse.coordinates[1] - coordinates[1])
                        < 1e-11
                );
            }
        }
    }

    #[test]
    fn shared_edge_normal_chart_is_consistent_without_ignoring_adjacent_hits() {
        let chart = NormalChart::new(&reference(0.04, 0.5), [0., 0., 1.]).unwrap();
        let forward = chart.lookup([1., 1.], 0.2).unwrap();
        let inverse = chart.inverse(forward.point).unwrap();
        assert!(norm(minus(inverse.normal, forward.normal)) < 1e-10);
        assert!(norm(minus(inverse.point, forward.point)) < 1e-10);
    }

    #[test]
    fn projected_boundary_fixed_point_never_substitutes_for_inverse_root() {
        let chart = NormalChart::new(&reference(0., 0.5), [0., 0., 1.]).unwrap();
        assert!(chart.inverse([1.1, 0., 0.1]).is_err());
        assert!(chart.inverse([0., 0., 0.6]).is_err());
        assert!(chart.inverse([f64::NAN, 0., 0.]).is_err());
        assert!(chart.lookup([-0.1, 0.5], 0.).is_err());
    }

    #[test]
    fn projected_boundary_backtracking_and_repeated_traversal_reject() {
        assert!(
            audit_boundary(
                &[[0., 0.], [2., 0.], [1., 0.], [2., 2.], [0., 2.]],
                0.1,
                1e-12
            )
            .is_err()
        );
        let repeated = [
            [0., 0.],
            [2., 0.],
            [2., 2.],
            [0., 2.],
            [0., 0.],
            [2., 0.],
            [2., 2.],
            [0., 2.],
        ];
        assert!(audit_boundary(&repeated, 0.1, 1e-12).is_err());
        assert!(
            audit_boundary(
                &[[0., 0.], [1., 0.], [2., 0.], [2., 2.], [0., 2.]],
                0.1,
                1e-12
            )
            .is_ok()
        );
    }

    #[test]
    fn reference_polygon_hole_is_not_concatenated_into_disk_chart() {
        let mut mesh = PolyMesh::default();
        let ids = [
            [-2., -2., 0.],
            [2., -2., 0.],
            [2., 2., 0.],
            [-2., 2., 0.],
            [-1., -1., 0.],
            [-1., 1., 0.],
            [1., 1., 0.],
            [1., -1., 0.],
        ]
        .map(|p| add_vertex(&mut mesh, p).unwrap());
        let face = add_face(&mut mesh, ids.to_vec(), vec![[0.; 2]; 8], 0).unwrap();
        mesh.faces.get_mut(&face).unwrap().hole_starts = vec![4];
        mesh.faces.get_mut(&face).unwrap().hole_names = vec!["opening".into()];
        rebuild_edges(&mut mesh).unwrap();
        validate(&mesh)
            .expect("the polygon-with-hole fixture must be valid before chart rejection");
        let reference = character_topology::ReferenceSurface {
            mesh,
            faces: vec![face],
            max_distance: 0.5,
        };
        let error = NormalChart::new(&reference, [0., 0., 1.]).err().unwrap();
        assert!(
            error
                .to_string()
                .contains("normal chart reference polygons cannot contain holes")
        );
    }

    #[test]
    fn uncertifiable_high_curvature_and_reversed_graphs_reject() {
        assert!(NormalChart::new(&reference(0.5, 2.), [0., 0., 1.]).is_err());
        assert!(NormalChart::new(&reference(0.04, 0.5), [0., 0., -1.]).is_err());
        let mut marked = reference(0.04, 0.5);
        marked.mesh.edges.values_mut().next().unwrap().seam = true;
        assert!(NormalChart::new(&marked, [0., 0., 1.]).is_err());
    }
}
