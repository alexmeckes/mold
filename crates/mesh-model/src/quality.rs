//! Bounded read-only quality diagnostics on represented polygon triangulations.
//!
//! Shape and edge statistics cover the whole input. Reference comparisons use
//! deterministic finite interior samples and approximate point/triangle queries;
//! they do not certify Hausdorff distance, analytic continuity or appearance.
use crate::fast_hash::VertexLookup;
use crate::{EdgeId, FaceId, ModelError, PolyMesh, Triangulation, VertexId};
use serde::{Deserialize, Serialize};

pub const MAX_TRIANGLES: usize = 8192;
pub const MAX_VERTICES: usize = 16384;
pub const MAX_EDGES: usize = 24576;
pub const MAX_SAMPLES: usize = 4096;
pub const MAX_TRIANGLE_TESTS: usize = 2_000_000;
pub const MAX_HOTSPOTS: usize = 64;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    /// Maximum deterministic interior samples in each comparison direction.
    #[schemars(range(min = 1, max = 4096))]
    pub max_samples_per_direction: usize,
    /// Combined point/triangle tests in both directions. Exhaustion rejects;
    /// sampling is never silently reduced to fit this budget.
    #[schemars(range(min = 1, max = 2000000))]
    pub max_triangle_tests: usize,
    #[schemars(range(min = 1, max = 64))]
    pub hotspot_limit: usize,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            max_samples_per_direction: 256,
            max_triangle_tests: MAX_TRIANGLE_TESTS,
            hotspot_limit: 16,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Distribution {
    pub count: usize,
    pub min: f64,
    pub max: f64,
    pub mean: f64,
    pub rms: f64,
    /// Nearest-rank quantiles, with no interpolation.
    pub p05: f64,
    pub median: f64,
    pub p95: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct TriangleRef {
    /// Index in this mesh's represented triangulation; revision-scoped.
    pub triangle: usize,
    pub face: FaceId,
    pub vertices: [VertexId; 3],
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct TriangleQuality {
    pub source: TriangleRef,
    /// 4 sqrt(3) area / sum(edge length squared); 1 is equilateral.
    pub shape: f64,
    pub minimum_angle_degrees: f64,
    /// Longest / shortest triangle edge; 1 is equilateral.
    pub edge_ratio: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct EdgeQuality {
    pub edge: EdgeId,
    pub vertices: [VertexId; 2],
    pub length: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ReferenceSample {
    pub sample: usize,
    pub source: TriangleRef,
    pub target: TriangleRef,
    pub source_point: [f64; 3],
    pub target_point: [f64; 3],
    pub distance: f64,
    /// Oriented geometric triangle normals, in [0,180]; no shading normals.
    pub normal_deviation_degrees: f64,
    pub nearest_boundary_fallback: bool,
    /// More than one target has exactly equal nearest computed f64 distance.
    pub equal_distance_tie: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct DirectionReport {
    pub source_triangles: usize,
    pub target_triangles: usize,
    pub sampled_source_triangles: usize,
    pub samples: usize,
    pub triangle_tests: usize,
    /// All fallback tests, including target triangles that were not nearest.
    pub boundary_fallback_tests: usize,
    pub nearest_boundary_fallback_samples: usize,
    pub equal_distance_tie_samples: usize,
    pub distance: Distribution,
    pub normal_deviation_degrees: Distribution,
    pub distance_hotspots: Vec<ReferenceSample>,
    pub normal_hotspots: Vec<ReferenceSample>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReferenceScope {
    SampledNotCertified,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ReferenceReport {
    pub scope: ReferenceScope,
    /// Combined maximum of the two sampled directions, not Hausdorff distance.
    pub maximum_sampled_distance: f64,
    pub maximum_sampled_normal_deviation_degrees: f64,
    pub triangle_tests: usize,
    pub candidate_to_reference: DirectionReport,
    pub reference_to_candidate: DirectionReport,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Report {
    pub vertices: usize,
    pub polygon_faces: usize,
    pub polygon_edges: usize,
    pub represented_triangles: usize,
    pub options: Options,
    /// None only when the represented triangulation is empty.
    pub triangle_shape: Option<Distribution>,
    pub triangle_minimum_angle_degrees: Option<Distribution>,
    pub triangle_edge_ratio: Option<Distribution>,
    /// Logical polygon edges only; excludes triangulation diagonals.
    pub polygon_edge_length: Option<Distribution>,
    pub shape_hotspots: Vec<TriangleQuality>,
    pub angle_hotspots: Vec<TriangleQuality>,
    pub shortest_edges: Vec<EdgeQuality>,
    pub longest_edges: Vec<EdgeQuality>,
    /// Absent unless the caller explicitly supplies an immutable reference.
    pub reference: Option<ReferenceReport>,
}

fn invalid(message: &str) -> ModelError {
    ModelError::Invalid(message.into())
}
fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| a[i] * b[i]).sum()
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn length(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}
fn distribution(mut values: Vec<f64>) -> Option<Distribution> {
    if values.is_empty() {
        return None;
    }
    values.sort_unstable_by(f64::total_cmp);
    let n = values.len();
    let quantile = |percent: usize| values[(n * percent).div_ceil(100).saturating_sub(1)];
    Some(Distribution {
        count: n,
        min: values[0],
        max: values[n - 1],
        mean: values.iter().sum::<f64>() / n as f64,
        rms: (values.iter().map(|v| v * v).sum::<f64>() / n as f64).sqrt(),
        p05: quantile(5),
        median: quantile(50),
        p95: quantile(95),
    })
}

fn push_top_k<T>(
    buf: &mut Vec<T>,
    limit: usize,
    item: T,
    cmp: impl Fn(&T, &T) -> std::cmp::Ordering,
) {
    if limit == 0 {
        return;
    }
    if buf.len() == limit && cmp(&item, &buf[limit - 1]).is_ge() {
        return;
    }
    let pos = buf.partition_point(|existing| cmp(existing, &item).is_le());
    if buf.len() == limit {
        buf.pop();
    }
    buf.insert(pos, item);
}

fn push_top_k_cloned<T: Clone>(
    buf: &mut Vec<T>,
    limit: usize,
    item: &T,
    cmp: impl Fn(&T, &T) -> std::cmp::Ordering,
) {
    if limit == 0 {
        return;
    }
    if buf.len() == limit && cmp(item, &buf[limit - 1]).is_ge() {
        return;
    }
    let pos = buf.partition_point(|existing| cmp(existing, item).is_le());
    if buf.len() == limit {
        buf.pop();
    }
    buf.insert(pos, item.clone());
}
struct Triangle {
    source: TriangleRef,
    points: [[f64; 3]; 3],
    normal: [f64; 3],
    quality: TriangleQuality,
}
fn bounded_triangulation_with_lookup(
    mesh: &PolyMesh,
) -> Result<(Triangulation, VertexLookup), ModelError> {
    if mesh.vertices.len() > MAX_VERTICES
        || mesh.edges.len() > MAX_EDGES
        || mesh.faces.len() > MAX_TRIANGLES
    {
        return Err(invalid("mesh quality entity budget exceeded"));
    }
    let lookup = VertexLookup::from_vertices(&mesh.vertices);
    let mut estimate = 0usize;
    for face in mesh.faces.values() {
        // Check before triangulation/validation allocation. Existing polygon and
        // hole limits remain authoritative inside validate_topology.
        estimate = estimate
            .checked_add(face.vertices.len().saturating_sub(2))
            .and_then(|n| n.checked_add(face.hole_starts.len().checked_mul(2)?))
            .ok_or_else(|| invalid("mesh quality triangle count overflow"))?;
        if estimate > MAX_TRIANGLES {
            return Err(invalid("mesh quality triangle budget exceeded"));
        }
        if face.vertices.iter().any(|&id| lookup.get(id).is_none()) {
            return Err(invalid("mesh quality face references missing vertex"));
        }
    }
    if mesh
        .edges
        .values()
        .any(|edge| edge.vertices.iter().any(|&id| lookup.get(id).is_none()))
    {
        return Err(invalid("mesh quality edge references missing vertex"));
    }
    // Structural, attribute and represented triangle checks, without the
    // unrelated potentially large all-surface intersection-pair traversal.
    let triangulation = crate::validated_topology_triangulation(mesh)?;
    Ok((triangulation, lookup))
}

pub(crate) fn bounded_triangulation(mesh: &PolyMesh) -> Result<Triangulation, ModelError> {
    bounded_triangulation_with_lookup(mesh).map(|(triangulation, _)| triangulation)
}

fn compute_triangle(triangulation: &Triangulation, i: usize) -> Result<Triangle, ModelError> {
    let indices = triangulation.mesh.triangles[i];
    let points = indices.map(|v| triangulation.mesh.positions[v as usize].map(f64::from));
    let source = TriangleRef {
        triangle: i,
        face: triangulation.triangle_faces[i],
        vertices: indices.map(|v| triangulation.vertex_ids[v as usize]),
    };
    let area_vector = cross(sub(points[1], points[0]), sub(points[2], points[0]));
    let area2 = length(area_vector);
    let edges = std::array::from_fn::<_, 3, _>(|k| length(sub(points[(k + 1) % 3], points[k])));
    if area2 <= 0. || !area2.is_finite() || edges.iter().any(|v| !v.is_finite() || *v <= 0.) {
        return Err(invalid(
            "mesh quality requires finite nondegenerate represented triangles",
        ));
    }
    let normal = area_vector.map(|v| v / area2);
    let shape = (2. * 3f64.sqrt() * area2 / edges.iter().map(|v| v * v).sum::<f64>()).clamp(0., 1.);
    let (min_idx, min_e, second_e) = if edges[0] <= edges[1] {
        if edges[0] <= edges[2] {
            (0, edges[0], edges[1].min(edges[2]))
        } else {
            (2, edges[2], edges[0])
        }
    } else if edges[1] <= edges[2] {
        (1, edges[1], edges[0].min(edges[2]))
    } else {
        (2, edges[2], edges[1])
    };
    let corner_angle = |k: usize| {
        area2
            .atan2(dot(
                sub(points[(k + 1) % 3], points[k]),
                sub(points[(k + 2) % 3], points[k]),
            ))
            .to_degrees()
    };
    let minimum_angle_degrees = if second_e > min_e * (1.0 + 1e-12) {
        corner_angle((min_idx + 2) % 3).min(180.)
    } else {
        (0..3).map(corner_angle).fold(180., f64::min)
    };
    let max_e = edges[0].max(edges[1]).max(edges[2]);
    let edge_ratio = max_e / min_e;
    Ok(Triangle {
        source: source.clone(),
        points,
        normal,
        quality: TriangleQuality {
            source,
            shape,
            minimum_angle_degrees,
            edge_ratio,
        },
    })
}
fn triangles_serial(triangulation: &Triangulation) -> Result<Vec<Triangle>, ModelError> {
    (0..triangulation.mesh.triangles.len())
        .map(|i| compute_triangle(triangulation, i))
        .collect()
}
#[cfg(test)]
fn triangles_parallel(
    triangulation: &Triangulation,
    threads: usize,
) -> Result<Vec<Triangle>, ModelError> {
    let n = triangulation.mesh.triangles.len();
    let worker_count = threads.min(n.div_ceil(128)).max(1);
    if worker_count <= 1 {
        return triangles_serial(triangulation);
    }
    let chunk_size = n.div_ceil(worker_count);
    let chunk_results: Vec<Result<Vec<Triangle>, ModelError>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..worker_count)
            .map(|w| {
                let start = w * chunk_size;
                let end = (start + chunk_size).min(n);
                scope.spawn(move || {
                    (start..end)
                        .map(|i| compute_triangle(triangulation, i))
                        .collect::<Result<Vec<_>, _>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("quality triangle worker panicked"))
            .collect()
    });
    let mut out = Vec::with_capacity(n);
    for chunk in chunk_results {
        out.extend(chunk?);
    }
    Ok(out)
}
fn triangles(mesh: &PolyMesh) -> Result<Vec<Triangle>, ModelError> {
    let triangulation = bounded_triangulation(mesh)?;
    triangles_serial(&triangulation)
}
fn sample_count(triangles: usize, options: &Options) -> usize {
    options.max_samples_per_direction.min(4 * triangles)
}
fn evaluate_sample(
    source: &[Triangle],
    target: &[Triangle],
    count: usize,
    i: usize,
) -> Result<(ReferenceSample, usize), ModelError> {
    // Stratify by represented triangle index, then use up to four interior
    // barycentric points per triangle. No boundary-normal correspondence is
    // inferred at shared corners. This is not area-weighted sampling.
    let triangle_index = if count < source.len() {
        i * source.len() / count
    } else {
        i % source.len()
    };
    let triangle = &source[triangle_index];
    let barycentric = match i / source.len() {
        0 => [1. / 3.; 3],
        1 => [0.6, 0.2, 0.2],
        2 => [0.2, 0.6, 0.2],
        _ => [0.2, 0.2, 0.6],
    };
    let point =
        std::array::from_fn(|k| (0..3).map(|j| barycentric[j] * triangle.points[j][k]).sum());
    let mut best = None;
    let mut tied = false;
    let mut boundary_fallback_tests = 0usize;
    for (j, other) in target.iter().enumerate() {
        let (closest, fallback) = crate::spatial::nearest_triangle(other.points, point);
        boundary_fallback_tests += usize::from(fallback);
        let distance2 = dot(sub(point, closest), sub(point, closest));
        if !distance2.is_finite() || closest.iter().any(|v| !v.is_finite()) {
            return Err(invalid(
                "mesh quality nearest query produced nonfinite result",
            ));
        }
        match best {
            Some((_, _, best_distance2, _)) if distance2 > best_distance2 => {}
            Some((_, _, best_distance2, _)) if distance2 == best_distance2 => tied = true,
            _ => {
                best = Some((j, closest, distance2, fallback));
                tied = false;
            }
        }
    }
    let (j, closest, distance2, fallback) =
        best.ok_or_else(|| invalid("mesh quality reference comparison requires nonempty meshes"))?;
    let other = &target[j];
    // atan2 preserves small deviations and normal orientation.
    let angle = length(cross(triangle.normal, other.normal))
        .atan2(dot(triangle.normal, other.normal))
        .to_degrees();
    Ok((
        ReferenceSample {
            sample: i,
            source: triangle.source.clone(),
            target: other.source.clone(),
            source_point: point,
            target_point: closest,
            distance: distance2.sqrt(),
            normal_deviation_degrees: angle,
            nearest_boundary_fallback: fallback,
            equal_distance_tie: tied,
        },
        boundary_fallback_tests,
    ))
}
fn direction_samples_serial(
    source: &[Triangle],
    target: &[Triangle],
    count: usize,
) -> Result<(Vec<ReferenceSample>, usize), ModelError> {
    let mut samples = Vec::with_capacity(count);
    let mut boundary_fallback_tests = 0usize;
    for i in 0..count {
        let (sample, fallbacks) = evaluate_sample(source, target, count, i)?;
        boundary_fallback_tests += fallbacks;
        samples.push(sample);
    }
    Ok((samples, boundary_fallback_tests))
}
fn direction_samples_parallel(
    source: &[Triangle],
    target: &[Triangle],
    count: usize,
    threads: usize,
) -> Result<(Vec<ReferenceSample>, usize), ModelError> {
    let worker_count = threads.min(count).max(1);
    if worker_count <= 1 {
        return direction_samples_serial(source, target, count);
    }
    let chunk_size = count.div_ceil(worker_count);
    let chunk_results: Vec<Result<(Vec<ReferenceSample>, usize), ModelError>> =
        std::thread::scope(|scope| {
            let handles: Vec<_> = (0..worker_count)
                .map(|w| {
                    let start = w * chunk_size;
                    let end = (start + chunk_size).min(count);
                    scope.spawn(move || {
                        let mut local = Vec::with_capacity(end.saturating_sub(start));
                        let mut local_fallbacks = 0usize;
                        for i in start..end {
                            let (sample, fallbacks) = evaluate_sample(source, target, count, i)?;
                            local_fallbacks += fallbacks;
                            local.push(sample);
                        }
                        Ok((local, local_fallbacks))
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().expect("quality sampling worker panicked"))
                .collect()
        });
    let mut samples = Vec::with_capacity(count);
    let mut boundary_fallback_tests = 0usize;
    for chunk in chunk_results {
        let (local, local_fallbacks) = chunk?;
        boundary_fallback_tests += local_fallbacks;
        samples.extend(local);
    }
    Ok((samples, boundary_fallback_tests))
}
fn direction(
    source: &[Triangle],
    target: &[Triangle],
    options: &Options,
) -> Result<DirectionReport, ModelError> {
    let count = sample_count(source.len(), options);
    let threads = crate::spatial::cached_parallelism();
    let (samples, boundary_fallback_tests) =
        if count.saturating_mul(target.len()) >= 100_000 && count >= 2 && threads >= 2 {
            direction_samples_parallel(source, target, count, threads.min(8))?
        } else {
            direction_samples_serial(source, target, count)?
        };
    let mut distances = Vec::with_capacity(samples.len());
    let mut normals = Vec::with_capacity(samples.len());
    let mut distance_hotspots = Vec::with_capacity(options.hotspot_limit);
    let mut normal_hotspots = Vec::with_capacity(options.hotspot_limit);
    let mut nearest_boundary_fallback_samples = 0usize;
    let mut equal_distance_tie_samples = 0usize;
    for s in &samples {
        distances.push(s.distance);
        normals.push(s.normal_deviation_degrees);
        nearest_boundary_fallback_samples += usize::from(s.nearest_boundary_fallback);
        equal_distance_tie_samples += usize::from(s.equal_distance_tie);
        push_top_k_cloned(&mut distance_hotspots, options.hotspot_limit, s, |a, b| {
            b.distance
                .total_cmp(&a.distance)
                .then(a.sample.cmp(&b.sample))
        });
        push_top_k_cloned(&mut normal_hotspots, options.hotspot_limit, s, |a, b| {
            b.normal_deviation_degrees
                .total_cmp(&a.normal_deviation_degrees)
                .then(a.sample.cmp(&b.sample))
        });
    }
    let distance = distribution(distances)
        .ok_or_else(|| invalid("mesh quality comparison requires samples"))?;
    let normal_deviation_degrees =
        distribution(normals).ok_or_else(|| invalid("mesh quality comparison requires samples"))?;
    Ok(DirectionReport {
        source_triangles: source.len(),
        target_triangles: target.len(),
        sampled_source_triangles: count.min(source.len()),
        samples: count,
        triangle_tests: count * target.len(),
        boundary_fallback_tests,
        nearest_boundary_fallback_samples,
        equal_distance_tie_samples,
        distance,
        normal_deviation_degrees,
        distance_hotspots,
        normal_hotspots,
    })
}

/// Inspect without modifying either input. Reference coordinates are used
/// exactly as represented: no fitting, recentering, rounding or registration.
/// Topology/attributes/triangles validate, but this is not an intersection audit.
pub fn inspect(
    mesh: &PolyMesh,
    reference: Option<&PolyMesh>,
    options: &Options,
) -> Result<Report, ModelError> {
    if !(1..=MAX_SAMPLES).contains(&options.max_samples_per_direction)
        || !(1..=MAX_TRIANGLE_TESTS).contains(&options.max_triangle_tests)
        || !(1..=MAX_HOTSPOTS).contains(&options.hotspot_limit)
    {
        return Err(invalid("mesh quality options exceed finite budgets"));
    }
    let (source_tri, vertex_lookup) = bounded_triangulation_with_lookup(mesh)?;
    let source = triangles_serial(&source_tri)?;
    let reference_report = if let Some(reference) = reference {
        let target = triangles(reference)?;
        if source.is_empty() || target.is_empty() {
            return Err(invalid(
                "mesh quality reference comparison requires nonempty meshes",
            ));
        }
        let work = sample_count(source.len(), options) * target.len()
            + sample_count(target.len(), options) * source.len();
        if work > options.max_triangle_tests {
            return Err(invalid(
                "mesh quality point/triangle work budget exceeded; explicitly reduce sampling or supply smaller meshes",
            ));
        }
        let forward = direction(&source, &target, options)?;
        let reverse = direction(&target, &source, options)?;
        Some(ReferenceReport {
            scope: ReferenceScope::SampledNotCertified,
            maximum_sampled_distance: forward.distance.max.max(reverse.distance.max),
            maximum_sampled_normal_deviation_degrees: forward
                .normal_deviation_degrees
                .max
                .max(reverse.normal_deviation_degrees.max),
            triangle_tests: work,
            candidate_to_reference: forward,
            reference_to_candidate: reverse,
        })
    } else {
        None
    };
    let positions = &source_tri.mesh.positions;
    let mut edge_lengths = Vec::with_capacity(mesh.edges.len());
    let mut shortest_edges = Vec::with_capacity(options.hotspot_limit);
    let mut longest_edges = Vec::with_capacity(options.hotspot_limit);
    for (&edge, e) in &mesh.edges {
        let p0 = positions[vertex_lookup.get(e.vertices[0]).unwrap() as usize].map(f64::from);
        let p1 = positions[vertex_lookup.get(e.vertices[1]).unwrap() as usize].map(f64::from);
        let edge_length = length(sub(p0, p1));
        if !edge_length.is_finite() || edge_length <= 0. {
            return Err(invalid(
                "mesh quality requires finite nonzero polygon edges",
            ));
        }
        edge_lengths.push(edge_length);
        let quality = EdgeQuality {
            edge,
            vertices: e.vertices,
            length: edge_length,
        };
        push_top_k(
            &mut shortest_edges,
            options.hotspot_limit,
            quality.clone(),
            |a, b| a.length.total_cmp(&b.length).then(a.edge.cmp(&b.edge)),
        );
        push_top_k(
            &mut longest_edges,
            options.hotspot_limit,
            quality,
            |a, b| b.length.total_cmp(&a.length).then(a.edge.cmp(&b.edge)),
        );
    }
    let polygon_edge_length = distribution(edge_lengths);
    let mut shapes = Vec::with_capacity(source.len());
    let mut angles = Vec::with_capacity(source.len());
    let mut ratios = Vec::with_capacity(source.len());
    let mut shape_hotspots = Vec::with_capacity(options.hotspot_limit);
    let mut angle_hotspots = Vec::with_capacity(options.hotspot_limit);
    for t in &source {
        shapes.push(t.quality.shape);
        angles.push(t.quality.minimum_angle_degrees);
        ratios.push(t.quality.edge_ratio);
        push_top_k_cloned(
            &mut shape_hotspots,
            options.hotspot_limit,
            &t.quality,
            |a, b| {
                a.shape
                    .total_cmp(&b.shape)
                    .then(a.source.triangle.cmp(&b.source.triangle))
            },
        );
        push_top_k_cloned(
            &mut angle_hotspots,
            options.hotspot_limit,
            &t.quality,
            |a, b| {
                a.minimum_angle_degrees
                    .total_cmp(&b.minimum_angle_degrees)
                    .then(a.source.triangle.cmp(&b.source.triangle))
            },
        );
    }
    Ok(Report {
        vertices: mesh.vertices.len(),
        polygon_faces: mesh.faces.len(),
        polygon_edges: mesh.edges.len(),
        represented_triangles: source.len(),
        options: options.clone(),
        triangle_shape: distribution(shapes),
        triangle_minimum_angle_degrees: distribution(angles),
        triangle_edge_ratio: distribution(ratios),
        polygon_edge_length,
        shape_hotspots,
        angle_hotspots,
        shortest_edges,
        longest_edges,
        reference: reference_report,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wavy_triangle_grid(nx: usize, ny: usize, z_offset: f32, wave: f32) -> PolyMesh {
        let mut mesh = PolyMesh::default();
        let mut grid = vec![vec![VertexId(0); nx + 1]; ny + 1];
        for (y, row) in grid.iter_mut().enumerate() {
            for (x, cell) in row.iter_mut().enumerate() {
                let z = z_offset + wave * ((x as f32 * 0.35).sin() * (y as f32 * 0.25).cos());
                *cell = crate::add_vertex(&mut mesh, [x as f32, y as f32, z]).unwrap();
            }
        }
        for y in 0..ny {
            for x in 0..nx {
                let v00 = grid[y][x];
                let v10 = grid[y][x + 1];
                let v11 = grid[y + 1][x + 1];
                let v01 = grid[y + 1][x];
                crate::add_face(
                    &mut mesh,
                    vec![v00, v10, v11],
                    vec![[0., 0.], [1., 0.], [1., 1.]],
                    0,
                )
                .unwrap();
                crate::add_face(
                    &mut mesh,
                    vec![v00, v11, v01],
                    vec![[0., 0.], [1., 1.], [0., 1.]],
                    0,
                )
                .unwrap();
            }
        }
        crate::rebuild_edges(&mut mesh).unwrap();
        mesh
    }

    #[test]
    fn parallel_triangle_metrics_and_surface_sampling_match_serial_bit_exactly() {
        // 18x18 grid = 648 triangles (>= 512 threshold).
        let reference = wavy_triangle_grid(18, 18, 0.0, 0.15);
        let candidate = wavy_triangle_grid(18, 18, 0.05, 0.25);

        let ref_tri = bounded_triangulation(&reference).unwrap();
        let cand_tri = bounded_triangulation(&candidate).unwrap();
        assert!(ref_tri.mesh.triangles.len() >= 512);
        assert!(cand_tri.mesh.triangles.len() >= 512);

        let serial_ref = triangles_serial(&ref_tri).unwrap();
        let serial_cand = triangles_serial(&cand_tri).unwrap();
        for threads in [2, 4, 8] {
            let par_cand = triangles_parallel(&cand_tri, threads).unwrap();
            assert_eq!(par_cand.len(), serial_cand.len());
            for (p, s) in par_cand.iter().zip(&serial_cand) {
                assert_eq!(p.source, s.source);
                assert_eq!(p.points, s.points);
                assert_eq!(p.normal, s.normal);
                assert_eq!(p.quality, s.quality);
            }
        }

        let options = Options {
            max_samples_per_direction: 128,
            ..Options::default()
        };
        let count = sample_count(serial_cand.len(), &options);
        let (serial_samples, serial_fallbacks) =
            direction_samples_serial(&serial_cand, &serial_ref, count).unwrap();
        for threads in [2, 4, 8] {
            let (par_samples, par_fallbacks) =
                direction_samples_parallel(&serial_cand, &serial_ref, count, threads).unwrap();
            assert_eq!(par_fallbacks, serial_fallbacks);
            assert_eq!(par_samples, serial_samples);
        }

        // Full inspect report must be bit-identical across repeated runs.
        let report_a = inspect(&candidate, Some(&reference), &options).unwrap();
        let report_b = inspect(&candidate, Some(&reference), &options).unwrap();
        assert_eq!(report_a, report_b);
        assert_eq!(report_a.represented_triangles, 648);
        assert!(report_a.reference.is_some());
    }
}
