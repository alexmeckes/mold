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

mod boundary;
use boundary::audit_boundary;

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
        // Uniform bounds for F(q)=p_xy-(p_z-b_z(q))*s(q), with s=m_xy/m_z.
        let mut max_height_gradient: f64 = 0.;
        let mut max_normal_slope: f64 = 0.;
        let mut max_slope_gradient: f64 = 0.;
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
            max_height_gradient =
                max_height_gradient.max(gradient_height[0].hypot(gradient_height[1]));
            max_normal_slope = max_normal_slope.max(max_xy / min_z);
            max_slope_gradient = max_slope_gradient
                .max(xy_gradient / min_z + max_xy * dm[2][0].hypot(dm[2][1]) / min_z.powi(2));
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
        let contraction = max_height_gradient * max_normal_slope
            + (distance + height[1] - height[0]) * max_slope_gradient;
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
mod tests;
