//! Local correspondence to the immutable represented source triangles.
use super::*;

#[derive(Clone)]
pub(super) struct Reference {
    faces: BTreeMap<FaceId, Vec<Triangle>>,
}

#[derive(Clone)]
struct Triangle {
    vertices: [VertexId; 3],
    geometry: Geometry,
    uv0: Chart,
    uv1: Option<Chart>,
}

#[derive(Clone, Copy)]
struct Geometry {
    edges: [[f64; 3]; 2],
    normal: [f64; 3],
    area2: f64,
}

impl Geometry {
    fn new(p: [[f32; 3]; 3]) -> Self {
        let edges = [sub(p[1], p[0]), sub(p[2], p[0])];
        let normal = cross(edges[0], edges[1]);
        let area2 = length(normal);
        Self {
            edges,
            normal: normal.map(|x| x / area2),
            area2,
        }
    }
}

fn length(v: [f64; 3]) -> f64 {
    v[0].hypot(v[1]).hypot(v[2])
}

#[derive(Clone, Copy)]
struct Chart {
    edges: [[f64; 2]; 2],
    det: f64,
}

impl Chart {
    fn new(uv: [[f32; 2]; 3]) -> Self {
        let edges =
            [1, 2].map(|i| std::array::from_fn(|k| f64::from(uv[i][k]) - f64::from(uv[0][k])));
        Self {
            det: determinant(edges[0], edges[1]),
            edges,
        }
    }
}

fn determinant(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

/// Largest stretch or reciprocal shrink over directions in the source tangent
/// plane, comparing world distances at fixed chart coordinates.
fn chart_stretch(source: Geometry, source_uv: Chart, next: Geometry, next_uv: Chart) -> f64 {
    if next.area2 == 0. || next_uv.det == 0. || source_uv.det.signum() != next_uv.det.signum() {
        return f64::INFINITY;
    }

    if next.edges == source.edges && next_uv.edges == source_uv.edges {
        return 1.;
    }

    // Columns of P_next * UV_next^-1 * UV_source, where P is the 3D edge matrix.
    let mapped = source_uv.edges.map(|uv| {
        let u = determinant(uv, next_uv.edges[1]) / next_uv.det;
        let v = determinant(next_uv.edges[0], uv) / next_uv.det;
        std::array::from_fn(|k| u * next.edges[0][k] + v * next.edges[1][k])
    });
    // Express the source domain in an orthonormal tangent basis.
    let x = length(source.edges[0]);
    let shear = dot(source.edges[0], source.edges[1]) / x;
    let y = source.area2 / x;
    let a = mapped[0].map(|e| e / x);
    let b = std::array::from_fn(|k| (mapped[1][k] - a[k] * shear) / y);

    // Use the product of the singular values to recover the smaller one
    // without subtracting near-equal eigenvalues.
    let aa = dot(a, a);
    let bb = dot(b, b);
    let ab = dot(a, b);
    let largest = ((aa + bb + (aa - bb).hypot(2. * ab)) * 0.5).sqrt();
    let product = (source_uv.det / next_uv.det).abs() * (next.area2 / source.area2);
    if !largest.is_finite() || !product.is_finite() || largest <= 0. || product <= 0. {
        return f64::INFINITY;
    }
    largest.max(largest / product).max(1.)
}

#[derive(Clone, Copy)]
pub(super) struct Metrics {
    pub(super) normal_degrees: f64,
    pub(super) uv_stretch: f64,
}

impl Default for Metrics {
    fn default() -> Self {
        Self {
            normal_degrees: 0.,
            uv_stretch: 1.,
        }
    }
}

impl Metrics {
    pub(super) fn cost(self, options: &LodOptions) -> f64 {
        options.normal_weight * (self.normal_degrees / 180.).powi(2)
            + options.uv_weight * self.uv_stretch.min(1e12).ln().powi(2)
    }

    pub(super) fn limit(self, options: &LodOptions) -> Result<(), Rejection> {
        if options
            .max_normal_deviation_degrees
            .is_some_and(|limit| self.normal_degrees > limit)
        {
            return Err(Rejection::NormalLimit);
        }
        if (options.uv_weight > 0. && !self.uv_stretch.is_finite())
            || options
                .max_uv_stretch
                .is_some_and(|limit| self.uv_stretch > limit)
        {
            return Err(Rejection::UvLimit);
        }
        Ok(())
    }
}

pub(super) type IncidentFaces = BTreeMap<VertexId, Vec<FaceId>>;

pub(super) fn incident_faces(mesh: &PolyMesh) -> IncidentFaces {
    let mut incident = IncidentFaces::new();
    for (&id, face) in &mesh.faces {
        for &vertex in &face.vertices {
            incident.entry(vertex).or_default().push(id);
        }
    }
    incident
}

fn affected(incident: &IncidentFaces, [a, b]: [VertexId; 2]) -> impl Iterator<Item = FaceId> + '_ {
    let a = &incident[&a];
    a.iter()
        .chain(
            incident[&b]
                .iter()
                .filter(|id| a.binary_search(id).is_err()),
        )
        .copied()
}

fn collapsed_vertices(vertices: [VertexId; 3], [a, b]: [VertexId; 2]) -> Option<[VertexId; 3]> {
    if vertices.contains(&a) && vertices.contains(&b) {
        None
    } else {
        Some(vertices.map(|v| if v == b { a } else { v }))
    }
}

impl Reference {
    pub(super) fn new(mesh: &PolyMesh) -> Result<Self, ModelError> {
        let mut faces = BTreeMap::new();
        for (&id, face) in &mesh.faces {
            let triangles = face_triangles(mesh, face)?
                .into_iter()
                .map(|corners| Triangle {
                    vertices: corners.map(|i| face.vertices[i]),
                    geometry: Geometry::new(corners.map(|i| mesh.vertices[&face.vertices[i]])),
                    uv0: Chart::new(corners.map(|i| face.corner_uvs[i])),
                    uv1: mesh
                        .game_attributes
                        .uv1
                        .get(&id)
                        .map(|values| Chart::new(corners.map(|i| values[i]))),
                })
                .collect();
            faces.insert(id, triangles);
        }
        Ok(Self { faces })
    }

    pub(super) fn measure(
        &self,
        mesh: &PolyMesh,
        incident: &IncidentFaces,
        candidate: &Candidate,
        value: Corner,
    ) -> Metrics {
        let mut metrics = Metrics::default();
        for id in affected(incident, candidate.ends) {
            for reference in &self.faces[&id] {
                if let Some((angle, charts)) = reference.measure(mesh, id, Some((candidate, value)))
                {
                    metrics.normal_degrees = metrics.normal_degrees.max(angle);
                    for stretch in charts.into_iter().flatten() {
                        metrics.uv_stretch = metrics.uv_stretch.max(stretch);
                    }
                }
            }
        }
        metrics
    }

    pub(super) fn report(&self, mesh: &PolyMesh) -> LodFidelity {
        let mut report = LodFidelity::default();
        let mut normal_squared = 0.;
        let mut uv_log_squared = 0.;
        for (&id, triangles) in &self.faces {
            for reference in triangles {
                let (angle, charts) = reference.measure(mesh, id, None).unwrap();
                report.surviving_triangles += 1;
                report.max_normal_deviation_degrees =
                    report.max_normal_deviation_degrees.max(angle);
                normal_squared += angle * angle;
                for chart in charts {
                    match chart {
                        None => report.rank_deficient_source_uv_charts += 1,
                        Some(stretch) if !stretch.is_finite() => report.unbounded_uv_charts += 1,
                        Some(stretch) => {
                            report.finite_uv_charts += 1;
                            let maximum = report.max_uv_stretch.get_or_insert(1.);
                            *maximum = maximum.max(stretch);
                            uv_log_squared += stretch.ln().powi(2);
                        }
                    }
                }
            }
        }
        if report.surviving_triangles > 0 {
            report.rms_normal_deviation_degrees =
                (normal_squared / report.surviving_triangles as f64).sqrt();
        }
        if report.finite_uv_charts > 0 {
            report.rms_log_uv_stretch =
                Some((uv_log_squared / report.finite_uv_charts as f64).sqrt());
        }
        report
    }

    pub(super) fn accept(&mut self, incident: &IncidentFaces, ends: [VertexId; 2]) {
        for id in affected(incident, ends) {
            self.faces.get_mut(&id).unwrap().retain_mut(|triangle| {
                let Some(vertices) = collapsed_vertices(triangle.vertices, ends) else {
                    return false;
                };
                triangle.vertices = vertices;
                true
            });
        }
    }
}

impl Triangle {
    // Absent charts are omitted; rank-deficient source charts have an explicit
    // None entry so the report counts them separately.
    fn measure(
        &self,
        mesh: &PolyMesh,
        id: FaceId,
        placement: Option<(&Candidate, Corner)>,
    ) -> Option<(f64, impl Iterator<Item = Option<f64>> + use<>)> {
        if let Some((candidate, _)) = placement {
            collapsed_vertices(self.vertices, candidate.ends)?;
        }
        let position = |v| match placement {
            Some((candidate, _)) if candidate.ends.contains(&v) => candidate.position,
            _ => mesh.vertices[&v],
        };
        let next = Geometry::new(self.vertices.map(position));
        let source = self.geometry;
        let angle = if next.area2 == 0. {
            180.
        } else {
            length(cross(source.normal, next.normal))
                .atan2(dot(source.normal, next.normal))
                .to_degrees()
        };

        let face = &mesh.faces[&id];
        let corners = self
            .vertices
            .map(|v| face.vertices.iter().position(|&x| x == v).unwrap());
        let chart = |source_uv: Chart, values: &[[f32; 2]], blended| {
            if source_uv.det == 0. {
                return None;
            }
            let next_uv = Chart::new(corners.map(|i| match placement {
                Some((candidate, _)) if candidate.ends.contains(&face.vertices[i]) => blended,
                _ => values[i],
            }));
            Some(chart_stretch(source, source_uv, next, next_uv))
        };
        let uv0 = chart(
            self.uv0,
            &face.corner_uvs,
            placement.map_or([0.; 2], |(_, v)| v.0),
        );
        let uv1 = self.uv1.map(|source_uv| {
            chart(
                source_uv,
                &mesh.game_attributes.uv1[&id],
                placement.map_or([0.; 2], |(_, v)| v.1.unwrap()),
            )
        });
        Some((angle, std::iter::once(uv0).chain(uv1)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chart_stretch_measures_scale_and_anisotropy() {
        let source = Geometry::new([[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]]);
        let uv = Chart::new([[0., 0.], [1., 0.], [0., 1.]]);
        assert_eq!(chart_stretch(source, uv, source, uv), 1.);

        let anisotropic = Geometry::new([[0., 0., 0.], [2., 0., 0.], [0., 0.25, 0.]]);
        assert_eq!(chart_stretch(source, uv, anisotropic, uv), 4.);
        assert_eq!(chart_stretch(anisotropic, uv, source, uv), 4.);

        let doubled_uv = Chart::new([[0., 0.], [2., 0.], [0., 2.]]);
        assert_eq!(chart_stretch(source, uv, source, doubled_uv), 2.);
        let doubled_geometry = Geometry::new([[0., 0., 0.], [2., 0., 0.], [0., 2., 0.]]);
        assert_eq!(chart_stretch(source, uv, doubled_geometry, doubled_uv), 1.);
    }

    #[test]
    fn chart_stretch_rejects_reversal_and_rank_loss() {
        let geometry = Geometry::new([[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]]);
        let source_uv = Chart::new([[0., 0.], [1., 0.], [0., 1.]]);
        for corners in [
            [[0., 0.], [0., 1.], [1., 0.]],
            [[0., 0.], [0., 1.], [0., 2.]],
        ] {
            assert!(
                chart_stretch(geometry, source_uv, geometry, Chart::new(corners)).is_infinite()
            );
        }
    }
}
