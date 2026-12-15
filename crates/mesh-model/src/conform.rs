//! Deterministic approximate surface projection onto an immutable external mesh.
//! Target queries use the owned BVH; positive offsets follow oriented triangle
//! normals by default. Explicit smooth projection uses crease-aware corner normals.
use super::*;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Projection {
    Nearest,
    Directional { direction: [f32; 3] },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MissPolicy {
    Reject,
    Keep,
}
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum NormalPolicy {
    HitTriangle,
    #[default]
    InterpolatedSmooth,
    /// Oriented area normal of the complete represented logical face, including holes.
    LogicalFace,
}
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum AmbiguityPolicy {
    #[default]
    Reject,
    Canonical,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ProjectionSample {
    pub face: FaceId,
    pub triangle: usize,
    pub normal_face: FaceId,
    pub normal_triangle: usize,
    pub point: [f64; 3],
    pub barycentric: [f64; 3],
    pub normal: [f64; 3],
    pub feature_vertices: Vec<VertexId>,
    pub feature_candidates: usize,
    pub normal_disagreement: f64,
    pub ambiguous: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ProjectionReport {
    pub samples: Vec<Option<ProjectionSample>>,
}
/// Bounded read-only projection. At barycentric distance <=1e-5 from a feature,
/// diagnostics compare incident normals evaluated ON that feature. Canonical
/// resolution uses the lowest (face, triangle) incident frame; the actual
/// BVH hit point is retained. Vector disagreement >1e-3 is ambiguous.
pub fn inspect_projection(
    target: &PolyMesh,
    points: &[[f32; 3]],
    projection: &Projection,
    max_distance: f32,
    normal_policy: NormalPolicy,
    ambiguity: AmbiguityPolicy,
) -> Result<ProjectionReport, ModelError> {
    inspect_projection_precise(
        target,
        &points.iter().map(|p| p.map(f64::from)).collect::<Vec<_>>(),
        projection,
        max_distance,
        normal_policy,
        ambiguity,
    )
}

/// Internal ideal-coordinate query path; the legacy public f32 API promotes its
/// inputs exactly and retains identical projection and ambiguity policies.
pub(crate) fn inspect_projection_precise(
    target: &PolyMesh,
    points: &[[f64; 3]],
    projection: &Projection,
    max_distance: f32,
    normal_policy: NormalPolicy,
    ambiguity: AmbiguityPolicy,
) -> Result<ProjectionReport, ModelError> {
    inspect_projection_with_geometric_normals(
        target,
        points,
        projection,
        max_distance,
        normal_policy,
        ambiguity,
        false,
    )
}

pub(crate) fn inspect_projection_with_geometric_normals(
    target: &PolyMesh,
    points: &[[f64; 3]],
    projection: &Projection,
    max_distance: f32,
    normal_policy: NormalPolicy,
    ambiguity: AmbiguityPolicy,
    geometric: bool,
) -> Result<ProjectionReport, ModelError> {
    validate(target)?;
    validate_projection_points(points, max_distance)?;
    PreparedProjection::new_validated(target, geometric, normal_policy)?.inspect_validated(
        points,
        projection,
        max_distance,
        normal_policy,
        ambiguity,
    )
}

pub(crate) fn validate_projection_points(
    points: &[[f64; 3]],
    max_distance: f32,
) -> Result<(), ModelError> {
    if points.is_empty()
        || points.len() > 1024
        || points.iter().flatten().any(|x| !x.is_finite())
        || !max_distance.is_finite()
        || max_distance <= 0.
        || max_distance > 1e6
    {
        return Err(invalid(
            "projection requires1..1024 finite points and distance in(0,1e6]",
        ));
    }
    Ok(())
}

/// Operation-local acceleration for an immutable represented target. The query
/// loop is shared with the public inspector so hit ordering and diagnostics match.
pub(crate) struct PreparedProjection {
    pub(crate) triangles: Triangulation,
    normals: Vec<[[f32; 3]; 3]>,
    geometric_normals: Option<Vec<[[f64; 3]; 3]>>,
    logical_normals: Option<BTreeMap<FaceId, [f64; 3]>>,
    index: spatial::SpatialIndex,
}
impl PreparedProjection {
    /// Caller validates the target and first query in the public inspector order.
    pub(crate) fn new_validated(
        target: &PolyMesh,
        geometric: bool,
        normal_policy: NormalPolicy,
    ) -> Result<Self, ModelError> {
        if geometric && normal_policy == NormalPolicy::LogicalFace {
            return Err(unsupported(
                "logical_face cannot be combined with geometric vertex-chart normals",
            ));
        }
        let triangles = triangulate(target)?;
        if triangles.mesh.triangles.is_empty() || triangles.mesh.triangles.len() > 2048 {
            return Err(unsupported("projection target requires1..2048 triangles"));
        }
        let normals = shading::corner_normals(target)?;
        let geometric_normals = if geometric {
            Some(area_weighted_geometric_normals(target)?)
        } else {
            None
        };
        let logical_normals = if normal_policy == NormalPolicy::LogicalFace {
            Some(
                target
                    .faces
                    .iter()
                    .map(|(&id, face)| Ok((id, unit(logical_face_area_vector(target, face)?)?)))
                    .collect::<Result<BTreeMap<_, _>, ModelError>>()?,
            )
        } else {
            None
        };
        let index = spatial::SpatialIndex::new(target)?;
        Ok(Self {
            triangles,
            normals,
            geometric_normals,
            logical_normals,
            index,
        })
    }

    pub(crate) fn inspect(
        &self,
        points: &[[f64; 3]],
        projection: &Projection,
        max_distance: f32,
        normal_policy: NormalPolicy,
        ambiguity: AmbiguityPolicy,
    ) -> Result<ProjectionReport, ModelError> {
        validate_projection_points(points, max_distance)?;
        self.inspect_validated(points, projection, max_distance, normal_policy, ambiguity)
    }

    fn inspect_validated(
        &self,
        points: &[[f64; 3]],
        projection: &Projection,
        max_distance: f32,
        normal_policy: NormalPolicy,
        ambiguity: AmbiguityPolicy,
    ) -> Result<ProjectionReport, ModelError> {
        let t = &self.triangles;
        let normals = &self.normals;
        let logical_normal = |face: FaceId| {
            self.logical_normals
                .as_ref()
                .and_then(|normals| normals.get(&face))
                .copied()
                .ok_or_else(|| unsupported("projection was not prepared for logical_face normals"))
        };
        let geometric_normals = &self.geometric_normals;
        let index = &self.index;
        let mut samples = Vec::new();
        for (point_index, point) in points.iter().enumerate() {
            let hit = match projection {
                Projection::Nearest => index.nearest(*point)?,
                Projection::Directional { direction } => {
                    index.ray_cast(*point, direction.map(f64::from))?
                }
            };
            let Some(hit) = hit.filter(|h| h.distance <= f64::from(max_distance)) else {
                samples.push(None);
                continue;
            };
            let tri = t.mesh.triangles[hit.triangle];
            let xyz = tri.map(|v| t.mesh.positions[v as usize].map(f64::from));
            let weights = barycentric(hit.point, xyz)?;
            let feature = (0..3)
                .filter(|&k| weights[k] > 1e-5)
                .map(|k| tri[k])
                .collect::<Vec<_>>();
            let mut candidates = Vec::new();
            if feature.len() < 3 {
                // Feature weights are normalized, nonnegative, and never extrapolated
                // into an incident triangle which the selected ray did not hit.
                let total: f64 = (0..3)
                    .filter(|k| feature.contains(&tri[*k]))
                    .map(|k| weights[k].max(0.))
                    .sum();
                for (i, other) in t.mesh.triangles.iter().enumerate() {
                    if feature.iter().all(|v| other.contains(v)) {
                        let w = other.map(|v| {
                            tri.iter()
                                .position(|x| *x == v)
                                .filter(|_| feature.contains(&v))
                                .map_or(0., |k| weights[k].max(0.) / total)
                        });
                        let n = if normal_policy == NormalPolicy::LogicalFace {
                            logical_normal(t.triangle_faces[i])?
                        } else if let Some(normals) = geometric_normals {
                            interpolate_precise_normal(normals[i], w)?
                        } else {
                            match normal_policy {
                                NormalPolicy::InterpolatedSmooth => {
                                    interpolate_normal(normals[i], w)?
                                }
                                NormalPolicy::LogicalFace => logical_normal(t.triangle_faces[i])?,
                                NormalPolicy::HitTriangle => {
                                    let p = other.map(|v| t.mesh.positions[v as usize]);
                                    unit(cross(sub(p[1], p[0]), sub(p[2], p[0])))?
                                }
                            }
                        };
                        candidates.push((t.triangle_faces[i], i, n));
                    }
                }
            }
            candidates.sort_by_key(|c| (c.0, c.1));
            let smooth = if normal_policy == NormalPolicy::LogicalFace {
                logical_normal(hit.face)?
            } else if let Some(normals) = geometric_normals {
                interpolate_precise_normal(normals[hit.triangle], weights)?
            } else {
                interpolate_normal(normals[hit.triangle], weights)?
            };
            let disagreement = candidates
                .iter()
                .flat_map(|a| {
                    candidates
                        .iter()
                        .map(move |b| dot(dsub(a.2, b.2), dsub(a.2, b.2)).sqrt())
                })
                .fold(0., f64::max);
            let ambiguous = disagreement > 1e-3;
            if ambiguous && ambiguity == AmbiguityPolicy::Reject {
                return Err(unsupported(format!(
                    "projection normal ambiguity at sample{point_index}, face{}, triangle{}, feature{:?}, disagreement{disagreement}",
                    hit.face.0,
                    hit.triangle,
                    feature
                        .iter()
                        .map(|v| t.vertex_ids[*v as usize].0)
                        .collect::<Vec<_>>()
                )));
            }
            let normal = match normal_policy {
                _ if !candidates.is_empty() => candidates[0].2,
                _ if geometric_normals.is_some() => smooth,
                NormalPolicy::HitTriangle => {
                    unit(cross(dsub(xyz[1], xyz[0]), dsub(xyz[2], xyz[0])))?
                }
                NormalPolicy::InterpolatedSmooth | NormalPolicy::LogicalFace => smooth,
            };
            samples.push(Some(ProjectionSample {
                face: hit.face,
                triangle: hit.triangle,
                normal_face: candidates.first().map_or(hit.face, |x| x.0),
                normal_triangle: candidates.first().map_or(hit.triangle, |x| x.1),
                point: hit.point,
                barycentric: weights,
                normal,
                feature_vertices: if feature.len() < 3 {
                    feature.iter().map(|v| t.vertex_ids[*v as usize]).collect()
                } else {
                    vec![]
                },
                feature_candidates: candidates.len(),
                normal_disagreement: disagreement,
                ambiguous,
            }));
        }
        Ok(ProjectionReport { samples })
    }
}
/// Twice the represented oriented face area, independent of triangulation.
/// A common local origin avoids cancellation between large translated coordinates;
/// clockwise named holes subtract their area through their existing winding.
fn logical_face_area_vector(target: &PolyMesh, face: &PolyFace) -> Result<[f64; 3], ModelError> {
    let points = face
        .vertices
        .iter()
        .map(|vertex| {
            target
                .vertices
                .get(vertex)
                .copied()
                .map(|point| point.map(f64::from))
                .ok_or_else(|| invalid("logical face references missing vertex"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut origin = *points
        .first()
        .ok_or_else(|| invalid("logical face has no corners"))?;
    for &point in &points {
        if point < origin {
            origin = point;
        }
    }
    let mut area = [0.; 3];
    let mut correction = [0.; 3];
    for range in face.ring_ranges()? {
        let ring = &points[range];
        for (a, b) in ring
            .iter()
            .zip(ring.iter().cycle().skip(1))
            .take(ring.len())
        {
            let term = cross(dsub(*a, origin), dsub(*b, origin));
            for axis in 0..3 {
                let adjusted = term[axis] - correction[axis];
                let sum = area[axis] + adjusted;
                correction[axis] = (sum - area[axis]) - adjusted;
                area[axis] = sum;
            }
        }
    }
    Ok(area)
}

fn interpolate_precise_normal(n: [[f64; 3]; 3], w: [f64; 3]) -> Result<[f64; 3], ModelError> {
    unit(std::array::from_fn(|k| {
        (0..3).map(|j| n[j][k] * w[j]).sum()
    }))
}

pub(crate) fn area_weighted_geometric_normals(
    target: &PolyMesh,
) -> Result<Vec<[[f64; 3]; 3]>, ModelError> {
    // This explicit policy requires one continuous unmarked reference chart.
    if target.edges.values().any(|e| e.seam || e.crease != 0.) {
        return Err(unsupported(
            "geometric background normals require an unmarked reference chart",
        ));
    }
    let t = triangulate(target)?;
    let mut sums = vec![[0.; 3]; t.mesh.positions.len()];
    let mut incident = vec![Vec::new(); t.mesh.positions.len()];
    for (i, tri) in t.mesh.triangles.iter().enumerate() {
        let p = tri.map(|v| t.mesh.positions[v as usize].map(f64::from));
        let normal = cross(dsub(p[1], p[0]), dsub(p[2], p[0]));
        for &v in tri {
            for (k, value) in normal.iter().enumerate() {
                sums[v as usize][k] += value;
            }
            incident[v as usize].push(i);
        }
    }
    for (vertex, faces) in incident.iter().enumerate() {
        if faces.is_empty() {
            continue;
        }
        let mut reached = BTreeSet::from([faces[0]]);
        loop {
            let before = reached.len();
            for &face in faces {
                if reached.contains(&face) {
                    continue;
                }
                if reached.iter().any(|&other| {
                    t.mesh.triangles[face]
                        .iter()
                        .filter(|v| **v != vertex as u32 && t.mesh.triangles[other].contains(v))
                        .count()
                        > 0
                }) {
                    reached.insert(face);
                }
            }
            if reached.len() == before {
                break;
            }
        }
        if reached.len() != faces.len() {
            return Err(unsupported(
                "geometric background normals require connected vertex fans",
            ));
        }
        sums[vertex] = unit(sums[vertex])?;
    }
    Ok(t.mesh
        .triangles
        .iter()
        .map(|tri| tri.map(|v| sums[v as usize]))
        .collect())
}

fn unit(n: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let length = dot(n, n).sqrt();
    if !length.is_finite() || length <= 0. {
        return Err(unsupported("projection has degenerate normal frame"));
    }
    Ok(n.map(|x| x / length))
}
fn interpolate_normal(n: [[f32; 3]; 3], w: [f64; 3]) -> Result<[f64; 3], ModelError> {
    unit(std::array::from_fn(|k| {
        (0..3).map(|j| f64::from(n[j][k]) * w[j]).sum()
    }))
}
pub(crate) fn barycentric(p: [f64; 3], t: [[f64; 3]; 3]) -> Result<[f64; 3], ModelError> {
    let a = dsub(t[1], t[0]);
    let b = dsub(t[2], t[0]);
    let v = dsub(p, t[0]);
    let aa = dot(a, a);
    let ab = dot(a, b);
    let bb = dot(b, b);
    let va = dot(v, a);
    let vb = dot(v, b);
    let det = aa * bb - ab * ab;
    if !det.is_finite() || det <= 0. {
        return Err(unsupported("projection degenerate triangle"));
    }
    let y = (va * bb - vb * ab) / det;
    let z = (vb * aa - va * ab) / det;
    let w = [1. - y - z, y, z];
    if w.iter()
        .any(|x| !x.is_finite() || *x < -1e-8 || *x > 1. + 1e-8)
    {
        return Err(unsupported("projection barycentric frame outside triangle"));
    }
    let w = w.map(|x| x.clamp(0., 1.));
    let total: f64 = w.iter().sum();
    Ok(w.map(|x| x / total))
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_with_normals(
    source: &PolyMesh,
    vertices: &[VertexId],
    target: &PolyMesh,
    projection: &Projection,
    max_distance: f32,
    offset: f32,
    miss: MissPolicy,
    normal_policy: NormalPolicy,
    ambiguity: AmbiguityPolicy,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
) -> Result<(), ModelError> {
    apply_internal(
        source,
        vertices,
        target,
        projection,
        max_distance,
        offset,
        miss,
        Some((normal_policy, ambiguity)),
        recipes,
    )
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply(
    source: &PolyMesh,
    vertices: &[VertexId],
    target: &PolyMesh,
    projection: &Projection,
    max_distance: f32,
    offset: f32,
    miss: MissPolicy,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
) -> Result<(), ModelError> {
    apply_internal(
        source,
        vertices,
        target,
        projection,
        max_distance,
        offset,
        miss,
        None,
        recipes,
    )
}
#[allow(clippy::too_many_arguments)]
fn apply_internal(
    source: &PolyMesh,
    vertices: &[VertexId],
    target: &PolyMesh,
    projection: &Projection,
    max_distance: f32,
    offset: f32,
    miss: MissPolicy,
    policies: Option<(NormalPolicy, AmbiguityPolicy)>,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
) -> Result<(), ModelError> {
    validate(source)?;
    validate(target)?;
    let selected = vertices.iter().copied().collect::<BTreeSet<_>>();
    if selected.is_empty()
        || selected.len() != vertices.len()
        || selected.len() > 1024
        || source.faces.len() > 8192
        || selected.iter().any(|v| !source.vertices.contains_key(v))
    {
        return Err(invalid(
            "conform requires1..1024 unique live vertices and<=8192 source faces",
        ));
    }
    if source.faces.values().any(|f| {
        f.vertices.iter().any(|v| selected.contains(v))
            && f.vertices.iter().any(|v| !selected.contains(v))
    }) {
        return Err(unsupported("conform requires complete selected components"));
    }
    if !max_distance.is_finite()
        || max_distance <= 0.
        || max_distance > 1e6
        || !offset.is_finite()
        || offset.abs() > 1e6
    {
        return Err(invalid(
            "conform distance must be in(0,1e6] and offset finite within1e6",
        ));
    }
    if let Projection::Directional { direction } = projection {
        let length = dot(direction.map(f64::from), direction.map(f64::from));
        if !length.is_finite() || length <= 0. {
            return Err(invalid(
                "conform directional projection requires finite nonzero direction",
            ));
        }
    }
    let derived = triangulate(target)?;
    if derived.mesh.triangles.is_empty() || derived.mesh.triangles.len() > 2048 {
        return Err(unsupported("conform target requires1..2048 triangles"));
    }
    let index = spatial::SpatialIndex::new(target)?;
    let mut candidate = source.clone();
    let mut staged = BTreeMap::new();
    let explicit = if let Some((normal, _ambiguity)) = policies {
        let points = selected
            .iter()
            .map(|id| source.vertices[id])
            .collect::<Vec<_>>();
        Some(inspect_projection(
            target,
            &points,
            projection,
            max_distance,
            normal,
            AmbiguityPolicy::Canonical,
        )?)
    } else {
        None
    };
    for (sample_index, &id) in selected.iter().enumerate() {
        if let Some(sample) = explicit
            .as_ref()
            .and_then(|r| r.samples[sample_index].as_ref())
            && sample.ambiguous
            && policies.is_some_and(|(_, a)| a == AmbiguityPolicy::Reject)
        {
            return Err(unsupported(format!(
                "conform normal ambiguity at vertex{}, face{}, triangle{}, feature{:?}, disagreement{}",
                id.0,
                sample.face.0,
                sample.triangle,
                sample.feature_vertices,
                sample.normal_disagreement
            )));
        }
        let p = source.vertices[&id].map(f64::from);
        let hit = match projection {
            Projection::Nearest => index.nearest(p)?,
            Projection::Directional { direction } => index.ray_cast(p, direction.map(f64::from))?,
        };
        let Some(hit) = hit.filter(|h| h.distance <= f64::from(max_distance)) else {
            if miss == MissPolicy::Reject {
                return Err(unsupported(format!(
                    "conform projection missed vertex{} within max_distance",
                    id.0
                )));
            }
            continue;
        };
        let triangle =
            derived.mesh.triangles[hit.triangle].map(|i| derived.mesh.positions[i as usize]);
        let normal = cross(sub(triangle[1], triangle[0]), sub(triangle[2], triangle[0]));
        let length = dot(normal, normal).sqrt();
        if length <= 0. || !length.is_finite() {
            return Err(unsupported("conform hit degenerate target triangle"));
        }
        let normal = explicit
            .as_ref()
            .and_then(|r| r.samples[sample_index].as_ref())
            .map_or(normal.map(|x| x / length), |s| s.normal);
        let expected =
            std::array::from_fn::<_, 3, _>(|k| hit.point[k] + normal[k] * f64::from(offset));
        let position = expected.map(|x| x as f32);
        let tolerance = f64::from(max_distance).max(f64::from(offset.abs())) * 2e-6;
        if expected
            .iter()
            .zip(position)
            .any(|(a, b)| !b.is_finite() || (*a - f64::from(b)).abs() > tolerance)
        {
            return Err(unsupported(
                "conform exceeds projection-distance-relative f32 error bound2e-6",
            ));
        }
        candidate.vertices.insert(id, position);
        staged.insert(
            id,
            PositionRecipe {
                vertex: id,
                terms: vec![],
                matrix: IDENTITY,
                offset: position,
            },
        );
    }
    crate::lattice::declare_quads(&mut candidate, &selected);
    validate(&candidate)?;
    spatial::reject_intersections(&candidate)?;
    recipes.extend(staged);
    Ok(())
}

fn dsub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}

#[cfg(test)]
mod precise_projection_tests {
    use super::*;

    #[test]
    fn finite_background_edge_preserves_actual_closest_hit_point() {
        let mesh = evaluate_reference(
            &plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Plane { size: [4., 4.] }),
            )
            .unwrap(),
        )
        .unwrap();
        let query = [[2.125, 0.25, 0.125]];
        let report = inspect_projection_precise(
            &mesh,
            &query,
            &Projection::Nearest,
            1.,
            NormalPolicy::HitTriangle,
            AmbiguityPolicy::Reject,
        )
        .unwrap();
        let hit = report.samples[0].as_ref().unwrap();
        assert!((hit.point[0] - 2.).abs() < 1e-12);
        let relief = dot(dsub(query[0], hit.point), hit.normal);
        let incorrect = std::array::from_fn::<_, 3, _>(|k| query[0][k] - relief * hit.normal[k]);
        assert!((incorrect[0] - hit.point[0]).abs() > 0.1);
    }

    #[test]
    fn geometric_normals_resolve_smooth_facets_and_reject_marked_charts() {
        let mut mesh = PolyMesh::default();
        let ids = [[-1., 0., 0.], [1., 0., 0.], [0., 1., 1.], [0., -1., 1.]]
            .map(|p| add_vertex(&mut mesh, p).unwrap());
        add_face(&mut mesh, vec![ids[0], ids[1], ids[2]], vec![[0.; 2]; 3], 0).unwrap();
        add_face(&mut mesh, vec![ids[1], ids[0], ids[3]], vec![[0.; 2]; 3], 0).unwrap();
        rebuild_edges(&mut mesh).unwrap();
        let points = [[0., 0., 0.]];
        assert!(
            inspect_projection_precise(
                &mesh,
                &points,
                &Projection::Nearest,
                1.,
                NormalPolicy::HitTriangle,
                AmbiguityPolicy::Reject
            )
            .is_err()
        );
        let report = inspect_projection_with_geometric_normals(
            &mesh,
            &points,
            &Projection::Nearest,
            1.,
            NormalPolicy::HitTriangle,
            AmbiguityPolicy::Reject,
            true,
        )
        .unwrap();
        assert!(!report.samples[0].as_ref().unwrap().ambiguous);
        mesh.edges.values_mut().next().unwrap().seam = true;
        assert!(
            inspect_projection_with_geometric_normals(
                &mesh,
                &points,
                &Projection::Nearest,
                1.,
                NormalPolicy::HitTriangle,
                AmbiguityPolicy::Reject,
                true
            )
            .is_err()
        );
    }

    #[test]
    fn ideal_projection_preserves_sub_f32_queries_and_legacy_promotion() {
        let mesh = evaluate_reference(
            &plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Plane { size: [4., 4.] }),
            )
            .unwrap(),
        )
        .unwrap();
        let legacy_points = [[0.5f32, 0.25, 0.125]];
        let promoted = legacy_points.map(|p| p.map(f64::from));
        let legacy = inspect_projection(
            &mesh,
            &legacy_points,
            &Projection::Nearest,
            1.,
            NormalPolicy::HitTriangle,
            AmbiguityPolicy::Reject,
        )
        .unwrap();
        let precise = inspect_projection_precise(
            &mesh,
            &promoted,
            &Projection::Nearest,
            1.,
            NormalPolicy::HitTriangle,
            AmbiguityPolicy::Reject,
        )
        .unwrap();
        assert_eq!(legacy, precise);
        let shifted = [[0.5 + 1e-9, 0.25, 0.125]];
        assert_eq!(shifted[0][0] as f32, legacy_points[0][0]);
        let actual = inspect_projection_precise(
            &mesh,
            &shifted,
            &Projection::Nearest,
            1.,
            NormalPolicy::HitTriangle,
            AmbiguityPolicy::Reject,
        )
        .unwrap();
        let before = precise.samples[0].as_ref().unwrap().point;
        let after = actual.samples[0].as_ref().unwrap().point;
        assert!((after[0] - before[0] - 1e-9).abs() < 1e-13);
    }
}

#[cfg(test)]
mod logical_face_area_tests {
    use super::*;
    #[test]
    fn oriented_holes_subtract_from_the_complete_logical_face_area() {
        let mesh = evaluate_reference(
            &plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Profile {
                    profile: Profile {
                        outer: ProfileShape::Rectangle {
                            center: [0.; 2],
                            size: [8., 6.],
                        },
                        holes: vec![ProfileHole {
                            name: "hole".into(),
                            shape: ProfileShape::Rectangle {
                                center: [0.; 2],
                                size: [2., 1.],
                            },
                        }],
                    },
                }),
            )
            .unwrap(),
        )
        .unwrap();
        let face = mesh.faces.values().next().unwrap();
        assert_eq!(
            logical_face_area_vector(&mesh, face).unwrap(),
            [0., 0., 92.]
        );
    }
}
