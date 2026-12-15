//! Deterministic, bounded triangle-patch remeshing on an explicit sampled surface.
use super::*;
use character_topology::{ReferenceProjection, ReferenceSurface};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RemeshParams {
    pub target_length: f32,
    pub iterations: u32,
    pub max_edits: u32,
    pub relaxation: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<RemeshQuality>,
}
/// Explicit opt-in: absent policies retain the original remeshing algorithm.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RemeshQuality {
    pub edge_flips: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curvature: Option<CurvatureSizing>,
}
/// Sampled-reference normal variation is a sizing heuristic, not a surface error bound.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CurvatureSizing {
    pub min_target_length: f32,
    pub max_target_length: f32,
    /// Radians, in [1e-4, pi/2].
    pub max_normal_angle: f32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RemeshQualityReport {
    pub flips: u32,
    /// Minimum interior angle of all selected triangles, in radians.
    pub minimum_angle_before: f64,
    pub minimum_angle_after: f64,
    /// Final effective material targets; curvature can only refine authored values.
    pub target_lengths: Vec<VertexTargetLength>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RemeshReport {
    pub splits: u32,
    pub collapses: u32,
    pub moved_vertices: usize,
    pub iterations: u32,
    pub remaining_long_edges: usize,
    pub remaining_short_edges: usize,
    pub protected_edges: usize,
    pub converged: bool,
    pub budget_exhausted: bool,
    pub changed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<RemeshQualityReport>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct RemeshResult {
    pub plan: OperationPlan,
    pub report: RemeshReport,
}

/// Authored material scalar; splits and collapses interpolate endpoint values.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VertexTargetLength {
    pub vertex: VertexId,
    pub target_length: f32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DensityRemeshParams {
    pub target_lengths: Vec<VertexTargetLength>,
    pub iterations: u32,
    pub max_edits: u32,
    pub relaxation: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<RemeshQuality>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DensityViolation {
    pub vertices: [VertexId; 2],
    pub length: f64,
    pub target_length: f64,
    pub protected: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DensityRemeshReport {
    pub remesh: RemeshReport,
    pub target_lengths: Vec<VertexTargetLength>,
    pub violations: Vec<DensityViolation>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct DensityRemeshResult {
    pub plan: OperationPlan,
    pub report: DensityRemeshReport,
}
fn local_target(field: &BTreeMap<VertexId, f64>, pair: [VertexId; 2], uniform: f64) -> f64 {
    if field.is_empty() {
        uniform
    } else {
        (field[&pair[0]] + field[&pair[1]]) * 0.5
    }
}
struct CurvatureField {
    triangle_targets: Vec<f64>,
}
impl CurvatureField {
    fn new(reference: &ReferenceSurface, params: &CurvatureSizing) -> Result<Self, ModelError> {
        if !params.min_target_length.is_finite()
            || !params.max_target_length.is_finite()
            || params.min_target_length <= 0.
            || params.max_target_length < params.min_target_length
            || params.max_target_length > 1e6
            || !params.max_normal_angle.is_finite()
            || !(1e-4..=std::f32::consts::FRAC_PI_2).contains(&params.max_normal_angle)
        {
            return Err(invalid(
                "curvature sizing requires 0 < min_target_length <= max_target_length <= 1e6 and max_normal_angle in [1e-4,pi/2] radians",
            ));
        }
        // The topology, normals and spacing all come from this frozen selected domain.
        let frozen = triangulate(&character_topology::filtered_reference(reference)?)?;
        let triangles = &frozen.mesh.triangles;
        let mut owners = BTreeMap::<[u32; 2], Vec<usize>>::new();
        let mut normals = Vec::new();
        let mut centers = Vec::new();
        for (i, tri) in triangles.iter().enumerate() {
            let p = tri.map(|v| frozen.mesh.positions[v as usize]);
            let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            let magnitude = dot(n, n).sqrt();
            if !magnitude.is_finite() || magnitude <= 0. {
                return Err(unsupported(
                    "curvature reference contains a degenerate triangle",
                ));
            }
            normals.push(n.map(|v| v / magnitude));
            centers.push(std::array::from_fn::<_, 3, _>(|k| {
                let origin = f64::from(p[0][k]);
                origin + ((f64::from(p[1][k]) - origin) + (f64::from(p[2][k]) - origin)) / 3.
            }));
            for j in 0..3 {
                let mut edge = [tri[j], tri[(j + 1) % 3]];
                edge.sort();
                owners.entry(edge).or_default().push(i);
            }
        }
        let maximum = f64::from(params.max_target_length);
        let minimum = f64::from(params.min_target_length);
        let mut vertex_targets = vec![maximum; frozen.mesh.positions.len()];
        for incident in owners.values().filter(|incident| incident.len() == 2) {
            let [a, b] = [incident[0], incident[1]];
            let angle = dot(normals[a], normals[b]).clamp(-1., 1.).acos();
            if angle <= 1e-12 {
                continue;
            }
            let delta = std::array::from_fn(|k| centers[a][k] - centers[b][k]);
            let spacing = dot(delta, delta).sqrt();
            let desired =
                (spacing * f64::from(params.max_normal_angle) / angle).clamp(minimum, maximum);
            // One-ring conservative support avoids a discontinuity at the sampled edge.
            for &v in triangles[a].iter().chain(triangles[b].iter()) {
                vertex_targets[v as usize] = vertex_targets[v as usize].min(desired);
            }
        }
        Ok(Self {
            triangle_targets: triangles
                .iter()
                .map(|tri| {
                    tri.iter()
                        .map(|&v| vertex_targets[v as usize])
                        .fold(maximum, f64::min)
                })
                .collect(),
        })
    }
    fn at(
        &self,
        reference: &mut ReferenceProjection<'_>,
        point: [f32; 3],
    ) -> Result<f64, ModelError> {
        let report = reference.inspect(&[point])?;
        Ok(self.triangle_targets[report.samples[0].as_ref().unwrap().triangle])
    }
}
pub fn build_density(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    reference: &ReferenceSurface,
    params: &DensityRemeshParams,
) -> Result<OperationPlan, ModelError> {
    Ok(build_density_with_report(source, faces, pins, reference, params)?.plan)
}
pub fn inspect_density_remesh(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    reference: &ReferenceSurface,
    params: &DensityRemeshParams,
) -> Result<DensityRemeshReport, ModelError> {
    Ok(build_density_with_report(source, faces, pins, reference, params)?.report)
}
pub fn build_density_with_report(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    reference: &ReferenceSurface,
    params: &DensityRemeshParams,
) -> Result<DensityRemeshResult, ModelError> {
    if faces.is_empty() || faces.len() > 512 || params.target_lengths.len() > 1536 {
        return Err(invalid(
            "density remesh requires 1..512 patch faces and at most 1536 field samples",
        ));
    }
    let mut vertices = BTreeSet::new();
    for id in faces {
        let f = source
            .faces
            .get(id)
            .ok_or_else(|| invalid("missing density remesh face"))?;
        vertices.extend(f.vertices.iter().copied());
    }
    let mut field = BTreeMap::new();
    for sample in &params.target_lengths {
        if !sample.target_length.is_finite()
            || sample.target_length <= 0.
            || sample.target_length > 1e6
            || !vertices.contains(&sample.vertex)
            || field
                .insert(sample.vertex, f64::from(sample.target_length))
                .is_some()
        {
            return Err(invalid(
                "density remesh field requires distinct patch vertices and finite lengths in (0,1e6]",
            ));
        }
    }
    if field.len() != vertices.len() {
        return Err(invalid(
            "density remesh field must cover every patch vertex exactly once",
        ));
    }
    let uniform = RemeshParams {
        target_length: 1.,
        iterations: params.iterations,
        max_edits: params.max_edits,
        relaxation: params.relaxation,
        quality: params.quality.clone(),
    };
    let result = build_internal(source, faces, pins, reference, &uniform, &mut field)?;
    let patch: BTreeSet<_> = result.plan.output_roles["faces"].iter().copied().collect();
    let mesh = &result.plan.topology;
    let (_, protected) = protection(mesh, &patch, pins)?;
    let pairs: BTreeSet<_> = incidence(mesh)?
        .into_iter()
        .filter(|(_, fs)| fs.iter().any(|f| patch.contains(f)))
        .map(|(p, _)| p)
        .collect();
    let violations = pairs
        .into_iter()
        .filter_map(|pair| {
            let target = local_target(&field, pair, 1.);
            let actual = length(mesh, pair);
            (actual < target * 0.8 || actual > target * (4. / 3.)).then_some(DensityViolation {
                vertices: pair,
                length: actual,
                target_length: target,
                protected: protected.contains(&pair),
            })
        })
        .collect();
    let target_lengths = field
        .into_iter()
        .filter(|(v, _)| mesh.vertices.contains_key(v))
        .map(|(vertex, target_length)| VertexTargetLength {
            vertex,
            target_length: target_length as f32,
        })
        .collect();
    Ok(DensityRemeshResult {
        plan: result.plan,
        report: DensityRemeshReport {
            remesh: result.report,
            target_lengths,
            violations,
        },
    })
}

type Incidence = BTreeMap<[VertexId; 2], Vec<FaceId>>;
fn incidence(mesh: &PolyMesh) -> Result<Incidence, ModelError> {
    let mut out = BTreeMap::<_, Vec<_>>::new();
    for (&id, f) in &mesh.faces {
        for (i, j) in f.boundary_corner_pairs()? {
            out.entry(key([f.vertices[i], f.vertices[j]]))
                .or_default()
                .push(id);
        }
    }
    Ok(out)
}
fn length(mesh: &PolyMesh, pair: [VertexId; 2]) -> f64 {
    let d = sub(mesh.vertices[&pair[0]], mesh.vertices[&pair[1]]);
    dot(d, d).sqrt()
}
fn normal(mesh: &PolyMesh, face: &PolyFace) -> [f64; 3] {
    let p = face
        .vertices
        .iter()
        .map(|v| mesh.vertices[v])
        .collect::<Vec<_>>();
    cross(sub(p[1], p[0]), sub(p[2], p[0]))
}
fn same_fields(mesh: &PolyMesh, a: FaceId, b: FaceId, pair: [VertexId; 2]) -> bool {
    let x = &mesh.faces[&a];
    let y = &mesh.faces[&b];
    if x.material != y.material || x.shading != y.shading {
        return false;
    }
    for v in pair {
        let i = x.vertices.iter().position(|&w| w == v).unwrap();
        let j = y.vertices.iter().position(|&w| w == v).unwrap();
        if x.corner_uvs[i] != y.corner_uvs[j] {
            return false;
        }
        {
            match (
                mesh.game_attributes.uv1.get(&a),
                mesh.game_attributes.uv1.get(&b),
            ) {
                (Some(p), Some(q)) if p[i] == q[j] => (),
                (None, None) => (),
                _ => return false,
            }
        }
        match (
            mesh.game_attributes.colors.get(&a),
            mesh.game_attributes.colors.get(&b),
        ) {
            (Some(p), Some(q)) if p[i] == q[j] => (),
            (None, None) => (),
            _ => return false,
        }
    }
    true
}
fn protection(
    mesh: &PolyMesh,
    patch: &BTreeSet<FaceId>,
    pins: &[VertexId],
) -> Result<(BTreeSet<VertexId>, BTreeSet<[VertexId; 2]>), ModelError> {
    let owners = incidence(mesh)?;
    let mut fixed: BTreeSet<_> = pins.iter().copied().collect();
    let patch_vertices: BTreeSet<_> = patch
        .iter()
        .flat_map(|f| mesh.faces[f].vertices.iter().copied())
        .collect();
    // Preserve unselected faces even when they meet the patch at only a vertex.
    fixed.extend(
        mesh.faces
            .iter()
            .filter(|(id, _)| !patch.contains(id))
            .flat_map(|(_, f)| f.vertices.iter().copied())
            .filter(|v| patch_vertices.contains(v)),
    );
    let mut edges = BTreeSet::new();
    for e in mesh.edges.values() {
        let pair = key(e.vertices);
        let faces = &owners[&pair];
        if !faces.iter().any(|f| patch.contains(f)) {
            continue;
        }
        if faces.len() != 2
            || faces.iter().any(|f| !patch.contains(f))
            || e.seam
            || e.crease != 0.
            || !same_fields(mesh, faces[0], faces[1], pair)
        {
            fixed.extend(pair);
            edges.insert(pair);
        }
    }
    Ok((fixed, edges))
}
fn feature_scale(mesh: &PolyMesh, vertex: VertexId) -> f64 {
    mesh.faces
        .values()
        .filter(|f| f.vertices.contains(&vertex))
        .flat_map(|f| {
            face_triangles(mesh, f)
                .unwrap_or_default()
                .into_iter()
                .map(|tri| {
                    let p = tri.map(|i| mesh.vertices[&f.vertices[i]]);
                    let lengths = [(0, 1), (1, 2), (2, 0)].map(|(i, j)| {
                        let d = sub(p[i], p[j]);
                        dot(d, d).sqrt()
                    });
                    let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
                    let altitude = dot(n, n).sqrt() / lengths.iter().copied().fold(0., f64::max);
                    lengths.into_iter().fold(altitude, f64::min)
                })
        })
        .fold(f64::INFINITY, f64::min)
}
struct Placement {
    point: [f32; 3],
    request: [f64; 3],
    hit: [f64; 3],
}
impl Placement {
    fn audit(&self, mesh: &PolyMesh, vertex: VertexId) -> Result<(), ModelError> {
        let scale = feature_scale(mesh, vertex);
        boundary_extrude::represented(self.request, scale)?;
        boundary_extrude::represented(self.hit, scale)?;
        Ok(())
    }
}
fn projected(
    reference: &mut ReferenceProjection<'_>,
    point: [f64; 3],
    scale: f64,
) -> Result<Placement, ModelError> {
    let represented = boundary_extrude::represented(point, scale)?;
    // This shared projector audits the selected hit triangle's minimum altitude.
    let (output, report) = reference.project(&[represented])?;
    let output = output[0];
    let hit = report.samples[0].as_ref().unwrap().point;
    boundary_extrude::represented(hit, scale)?;
    Ok(Placement {
        point: output,
        request: point,
        hit,
    })
}
fn edge_midpoint(mesh: &PolyMesh, pair: [VertexId; 2]) -> [f64; 3] {
    std::array::from_fn(|k| {
        (f64::from(mesh.vertices[&pair[0]][k]) + f64::from(mesh.vertices[&pair[1]][k])) * 0.5
    })
}
fn midpoint<const N: usize>(a: [f32; N], b: [f32; N]) -> [f32; N] {
    std::array::from_fn(|k| ((f64::from(a[k]) + f64::from(b[k])) * 0.5) as f32)
}
type SplitResult = (PolyMesh, VertexId, Vec<(FaceId, FaceId)>);
fn split(
    mesh: &PolyMesh,
    owners: &[FaceId],
    pair: [VertexId; 2],
    p: [f32; 3],
) -> Result<SplitResult, ModelError> {
    let mut out = mesh.clone();
    let v = add_vertex(&mut out, p)?;
    let mut descendants = vec![];
    for &id in owners {
        let f = &mesh.faces[&id];
        let i = (0..3)
            .find(|&i| key([f.vertices[i], f.vertices[(i + 1) % 3]]) == pair)
            .unwrap();
        let j = (i + 1) % 3;
        let k = (i + 2) % 3;
        let old = [i, j, k];
        let rings = [
            vec![f.vertices[i], v, f.vertices[k]],
            vec![v, f.vertices[j], f.vertices[k]],
        ];
        let uv = midpoint(f.corner_uvs[i], f.corner_uvs[j]);
        for (part, vertices) in rings.into_iter().enumerate() {
            let new = if part == 0 {
                id
            } else {
                FaceId(alloc(&mut out)?)
            };
            let mut face = f.clone();
            face.vertices = vertices;
            face.corner_uvs = if part == 0 {
                vec![f.corner_uvs[i], uv, f.corner_uvs[k]]
            } else {
                vec![uv, f.corner_uvs[j], f.corner_uvs[k]]
            };
            out.faces.insert(new, face);
            if let Some(field) = mesh.game_attributes.uv1.get(&id) {
                let m = midpoint(field[i], field[j]);
                out.game_attributes.uv1.insert(
                    new,
                    if part == 0 {
                        vec![field[old[0]], m, field[k]]
                    } else {
                        vec![m, field[j], field[k]]
                    },
                );
            }
            if let Some(field) = mesh.game_attributes.colors.get(&id) {
                let m = midpoint(field[i], field[j]);
                out.game_attributes.colors.insert(
                    new,
                    if part == 0 {
                        vec![field[i], m, field[k]]
                    } else {
                        vec![m, field[j], field[k]]
                    },
                );
            }
            if dot(normal(mesh, f), normal(&out, &out.faces[&new])) <= 0. {
                return Err(unsupported("remesh split would invert a triangle"));
            }
            descendants.push((new, id));
        }
    }
    rebuild_edges(&mut out)?;
    validate(&out)?;
    Ok((out, v, descendants))
}
fn neighbors(mesh: &PolyMesh, v: VertexId) -> BTreeSet<VertexId> {
    mesh.edges
        .values()
        .filter(|e| e.vertices.contains(&v))
        .flat_map(|e| e.vertices)
        .filter(|&w| w != v)
        .collect()
}
fn collapse(
    mesh: &PolyMesh,
    pair: [VertexId; 2],
    owners: &[FaceId],
    p: [f32; 3],
) -> Result<PolyMesh, ModelError> {
    let [a, b] = pair;
    let common: BTreeSet<_> = neighbors(mesh, a)
        .intersection(&neighbors(mesh, b))
        .copied()
        .collect();
    let opposite: BTreeSet<_> = owners
        .iter()
        .flat_map(|id| mesh.faces[id].vertices.iter().copied())
        .filter(|v| !pair.contains(v))
        .collect();
    if owners.len() != 2 || common != opposite || common.len() != 2 {
        return Err(unsupported(
            "remesh collapse violates the triangle link condition",
        ));
    }
    let sample = |v: VertexId| {
        let (&id, f) = mesh
            .faces
            .iter()
            .find(|(_, f)| f.vertices.contains(&v))
            .unwrap();
        (id, f.vertices.iter().position(|&w| w == v).unwrap())
    };
    let (fa, ia) = sample(a);
    let (fb, ib) = sample(b);
    let uv = midpoint(
        mesh.faces[&fa].corner_uvs[ia],
        mesh.faces[&fb].corner_uvs[ib],
    );
    let uv1 = mesh
        .game_attributes
        .uv1
        .get(&fa)
        .zip(mesh.game_attributes.uv1.get(&fb))
        .map(|(x, y)| midpoint(x[ia], y[ib]));
    let color = mesh
        .game_attributes
        .colors
        .get(&fa)
        .zip(mesh.game_attributes.colors.get(&fb))
        .map(|(x, y)| midpoint(x[ia], y[ib]));
    let mut out = mesh.clone();
    out.vertices.insert(a, p);
    out.vertices.remove(&b);
    for &id in owners {
        out.faces.remove(&id);
        out.game_attributes.uv1.remove(&id);
        out.game_attributes.colors.remove(&id);
    }
    for (&id, f) in &mut out.faces {
        for (i, v) in f.vertices.iter_mut().enumerate() {
            if pair.contains(v) {
                *v = a;
                f.corner_uvs[i] = uv;
                if let Some(value) = uv1 {
                    out.game_attributes.uv1.get_mut(&id).unwrap()[i] = value;
                }
                if let Some(value) = color {
                    out.game_attributes.colors.get_mut(&id).unwrap()[i] = value;
                }
            }
        }
    }
    for (&id, old) in &mesh.faces {
        if let Some(new) = out.faces.get(&id)
            && old.vertices.iter().any(|v| pair.contains(v))
            && dot(normal(mesh, old), normal(&out, new)) <= 0.
        {
            return Err(unsupported(
                "remesh collapse would invert an incident triangle",
            ));
        }
    }
    rebuild_edges(&mut out)?;
    validate(&out)?;
    Ok(out)
}

fn minimum_angle(mesh: &PolyMesh, face: &PolyFace) -> f64 {
    (0..3)
        .map(|i| {
            let origin = mesh.vertices[&face.vertices[i]];
            let a = sub(mesh.vertices[&face.vertices[(i + 1) % 3]], origin);
            let b = sub(mesh.vertices[&face.vertices[(i + 2) % 3]], origin);
            let n = cross(a, b);
            dot(n, n).sqrt().atan2(dot(a, b))
        })
        .fold(f64::INFINITY, f64::min)
}
fn patch_minimum_angle(mesh: &PolyMesh, patch: &BTreeSet<FaceId>) -> f64 {
    patch
        .iter()
        .map(|id| minimum_angle(mesh, &mesh.faces[id]))
        .fold(f64::INFINITY, f64::min)
}

/// Replace only the diagonal of an oriented two-triangle disk. No vertex moves.
fn flip(
    mesh: &PolyMesh,
    pair: [VertexId; 2],
    owners: &[FaceId],
    field: &BTreeMap<VertexId, f64>,
    target: f64,
) -> Result<PolyMesh, ModelError> {
    if owners.len() != 2 || !same_fields(mesh, owners[0], owners[1], pair) {
        return Err(unsupported("remesh flip requires continuous corner fields"));
    }
    let a = &mesh.faces[&owners[0]];
    let b = &mesh.faces[&owners[1]];
    let i = (0..3)
        .find(|&i| key([a.vertices[i], a.vertices[(i + 1) % 3]]) == pair)
        .ok_or_else(|| unsupported("remesh flip requires a triangle disk"))?;
    let [u, v, c] = [
        a.vertices[i],
        a.vertices[(i + 1) % 3],
        a.vertices[(i + 2) % 3],
    ];
    let j = (0..3)
        .find(|&j| b.vertices[j] == v && b.vertices[(j + 1) % 3] == u)
        .ok_or_else(|| unsupported("remesh flip requires consistent winding"))?;
    let d = b.vertices[(j + 2) % 3];
    let diagonal = key([c, d]);
    if c == d || mesh.edges.values().any(|e| key(e.vertices) == diagonal) {
        return Err(unsupported("remesh flip diagonal already exists"));
    }
    let new_length = length(mesh, diagonal);
    let local = local_target(field, diagonal, target);
    if new_length < local * 0.8 || new_length > local * (4. / 3.) {
        return Err(unsupported(
            "remesh flip would introduce a length violation",
        ));
    }
    let mut uv = BTreeMap::new();
    let mut uv1 = BTreeMap::new();
    let mut colors = BTreeMap::new();
    for &id in owners {
        let face = &mesh.faces[&id];
        for (k, &vertex) in face.vertices.iter().enumerate() {
            uv.insert(vertex, face.corner_uvs[k]);
            if let Some(values) = mesh.game_attributes.uv1.get(&id) {
                uv1.insert(vertex, values[k]);
            }
            if let Some(values) = mesh.game_attributes.colors.get(&id) {
                colors.insert(vertex, values[k]);
            }
        }
    }
    let mut out = mesh.clone();
    for (&id, ring) in owners.iter().zip([vec![c, u, d], vec![c, d, v]]) {
        let face = out.faces.get_mut(&id).unwrap();
        face.corner_uvs = ring.iter().map(|v| uv[v]).collect();
        if !uv1.is_empty() {
            out.game_attributes
                .uv1
                .insert(id, ring.iter().map(|v| uv1[v]).collect());
        }
        if !colors.is_empty() {
            out.game_attributes
                .colors
                .insert(id, ring.iter().map(|v| colors[v]).collect());
        }
        face.vertices = ring;
    }
    // Each new triangle must agree with both original oriented frames. Together
    // with full validation this rejects concave, folded or intersecting candidates.
    for &old in owners {
        for &new in owners {
            if dot(
                normal(mesh, &mesh.faces[&old]),
                normal(&out, &out.faces[&new]),
            ) <= 0.
            {
                return Err(unsupported("remesh flip would invert a triangle"));
            }
        }
    }
    let before = owners
        .iter()
        .map(|id| minimum_angle(mesh, &mesh.faces[id]))
        .fold(f64::INFINITY, f64::min);
    let after = owners
        .iter()
        .map(|id| minimum_angle(&out, &out.faces[id]))
        .fold(f64::INFINITY, f64::min);
    if after <= before + 1e-8 {
        return Err(unsupported(
            "remesh flip must improve the local minimum angle",
        ));
    }
    rebuild_edges(&mut out)?;
    validate(&out)?;
    Ok(out)
}

pub fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    reference: &ReferenceSurface,
    params: &RemeshParams,
) -> Result<OperationPlan, ModelError> {
    Ok(build_with_report(source, faces, pins, reference, params)?.plan)
}
/// Planning inspection, including the actual remaining length violations.
pub fn inspect_remesh(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    reference: &ReferenceSurface,
    params: &RemeshParams,
) -> Result<RemeshReport, ModelError> {
    Ok(build_with_report(source, faces, pins, reference, params)?.report)
}
pub fn build_with_report(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    reference: &ReferenceSurface,
    params: &RemeshParams,
) -> Result<RemeshResult, ModelError> {
    build_internal(source, faces, pins, reference, params, &mut BTreeMap::new())
}
fn build_internal(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    reference: &ReferenceSurface,
    params: &RemeshParams,
    field: &mut BTreeMap<VertexId, f64>,
) -> Result<RemeshResult, ModelError> {
    boundary_extrude::source_budget(source)?;
    if !params.target_length.is_finite()
        || params.target_length <= 0.
        || params.target_length > 1e6
        || !(1..=16).contains(&params.iterations)
        || !(1..=256).contains(&params.max_edits)
        || !params.relaxation.is_finite()
        || !(0. ..=1.).contains(&params.relaxation)
    {
        return Err(invalid(
            "remesh requires target_length in (0,1e6], iterations 1..16, max_edits 1..256, relaxation in [0,1]",
        ));
    }
    let mut patch: BTreeSet<_> = faces.iter().copied().collect();
    if faces.is_empty() || faces.len() > 512 || patch.len() != faces.len() {
        return Err(invalid(
            "remesh requires 1..512 distinct explicit patch faces",
        ));
    }
    let mut vertices = BTreeSet::new();
    for id in &patch {
        let f = source
            .faces
            .get(id)
            .ok_or_else(|| invalid("missing remesh patch face"))?;
        if f.vertices.len() != 3 || !f.hole_starts.is_empty() || f.quad_diagonal.is_some() {
            return Err(unsupported(
                "remesh patch supports ordinary triangle faces only",
            ));
        }
        vertices.extend(f.vertices.iter().copied());
    }
    if pins.len() > 1024
        || pins.iter().copied().collect::<BTreeSet<_>>().len() != pins.len()
        || pins.iter().any(|v| !vertices.contains(v))
    {
        return Err(invalid(
            "remesh pins must be distinct patch vertices (at most 1024)",
        ));
    }
    let owners = incidence(source)?;
    let mut reached = BTreeSet::from([faces[0]]);
    loop {
        let before = reached.len();
        for incident in owners.values() {
            if incident.iter().any(|f| reached.contains(f)) {
                reached.extend(incident.iter().filter(|f| patch.contains(f)));
            }
        }
        if before == reached.len() {
            break;
        }
    }
    if reached != patch {
        return Err(unsupported("remesh patch must be edge-connected"));
    }
    let curvature = params
        .quality
        .as_ref()
        .and_then(|quality| quality.curvature.as_ref())
        .map(|settings| CurvatureField::new(reference, settings))
        .transpose()?;
    let mut projection = ReferenceProjection::new(reference);
    let target = f64::from(params.target_length);
    if let Some(curvature) = &curvature {
        for &vertex in &vertices {
            let authored = field.get(&vertex).copied().unwrap_or(target);
            field.insert(
                vertex,
                authored.min(curvature.at(&mut projection, source.vertices[&vertex])?),
            );
        }
    }
    let minimum_angle_before = params
        .quality
        .as_ref()
        .map(|_| patch_minimum_angle(source, &patch));
    // Validate every initial vertex against the selected reference, including fixed boundaries.
    for chunk in vertices.iter().copied().collect::<Vec<_>>().chunks(512) {
        let points: Vec<_> = chunk.iter().map(|v| source.vertices[v]).collect();
        let report = projection.inspect(&points)?;
        for ((p, hit), vertex) in points.into_iter().zip(report.samples).zip(chunk) {
            let delta: [f64; 3] =
                std::array::from_fn(|k| f64::from(p[k]) - hit.as_ref().unwrap().point[k]);
            if dot(delta, delta).sqrt()
                > field
                    .get(vertex)
                    .copied()
                    .unwrap_or(target)
                    .min(feature_scale(source, *vertex))
                    * 2e-6
            {
                return Err(unsupported(
                    "remesh source vertices must already lie on the selected reference within min(target_length, local edge/altitude scale) * 2e-6",
                ));
            }
        }
    }
    let (fixed, protected) = protection(source, &patch, pins)?;
    let mut mesh = source.clone();
    let mut provenance: BTreeMap<_, _> = patch.iter().map(|&f| (f, vec![f])).collect();
    let mut splits = 0;
    let mut collapses = 0;
    let mut flips = 0;
    let mut inserted = BTreeSet::new();
    let mut moved = BTreeSet::new();
    let mut placements = BTreeMap::new();
    let mut iterations = 0;
    for _ in 0..params.iterations {
        iterations += 1;
        let previous = mesh.clone();
        // Stable endpoint ordering is independent of edge allocation order.
        let candidates: Vec<_> = incidence(&mesh)?
            .into_iter()
            .filter(|(pair, fs)| {
                fs.len() == 2
                    && fs.iter().all(|f| patch.contains(f))
                    && !protected.contains(pair)
                    && length(&mesh, *pair) > local_target(field, *pair, target) * (4. / 3.)
            })
            .map(|(pair, _)| pair)
            .collect();
        for pair in candidates {
            if splits + collapses + flips >= params.max_edits {
                break;
            }
            let all = incidence(&mesh)?;
            let Some(owners) = all.get(&pair) else {
                continue;
            };
            if owners.len() != 2 || owners.iter().any(|f| !patch.contains(f)) {
                continue;
            }
            let p = projected(
                &mut projection,
                edge_midpoint(&mesh, pair),
                length(&mesh, pair) * 0.5,
            )?;
            if let Ok((out, v, descendants)) = split(&mesh, owners, pair, p.point) {
                if p.audit(&out, v).is_err() {
                    continue;
                }
                for (new, old) in descendants {
                    patch.insert(new);
                    let ancestors = provenance[&old].clone();
                    provenance.insert(new, ancestors);
                }
                if !field.is_empty() {
                    let inherited = local_target(field, pair, target);
                    let refined = curvature
                        .as_ref()
                        .map(|c| c.at(&mut projection, p.point))
                        .transpose()?;
                    field.insert(v, refined.map_or(inherited, |value| inherited.min(value)));
                }
                mesh = out;
                inserted.insert(v);
                placements.insert(v, p);
                splits += 1;
            }
        }
        let candidates: Vec<_> = incidence(&mesh)?
            .into_iter()
            .filter(|(pair, fs)| {
                fs.len() == 2
                    && fs.iter().all(|f| patch.contains(f))
                    && pair.iter().all(|v| !fixed.contains(v))
                    && length(&mesh, *pair) < local_target(field, *pair, target) * 0.8
            })
            .map(|(pair, _)| pair)
            .collect();
        for pair in candidates {
            if splits + collapses + flips >= params.max_edits {
                break;
            }
            if pair.iter().any(|v| !mesh.vertices.contains_key(v))
                || length(&mesh, pair) >= local_target(field, pair, target) * 0.8
            {
                continue;
            }
            let all = incidence(&mesh)?;
            let Some(owners) = all.get(&pair) else {
                continue;
            };
            if owners.len() != 2 || owners.iter().any(|f| !patch.contains(f)) {
                continue;
            }
            let p = projected(
                &mut projection,
                edge_midpoint(&mesh, pair),
                length(&mesh, pair),
            )?;
            let inherited = local_target(field, pair, target);
            let refined = curvature
                .as_ref()
                .map(|c| c.at(&mut projection, p.point))
                .transpose()?;
            let merged = refined.map_or(inherited, |value| inherited.min(value));
            if let Ok(out) = collapse(&mesh, pair, owners, p.point) {
                if p.audit(&out, pair[0]).is_err()
                    || out.edges.values().any(|e| {
                        e.vertices.contains(&pair[0])
                            && length(&out, e.vertices)
                                > if field.is_empty() {
                                    target * (4. / 3.)
                                } else {
                                    let other = e.vertices.iter().find(|&&v| v != pair[0]).unwrap();
                                    (merged + field[other]) * 0.5 * (4. / 3.)
                                }
                    })
                {
                    continue;
                }
                let ancestors: BTreeSet<_> = mesh
                    .faces
                    .iter()
                    .filter(|(_, f)| f.vertices.iter().any(|v| pair.contains(v)))
                    .flat_map(|(id, _)| provenance[id].iter().copied())
                    .collect();
                for (&id, f) in &out.faces {
                    if f.vertices.contains(&pair[0]) {
                        provenance.insert(id, ancestors.iter().copied().collect());
                    }
                }
                for id in owners {
                    patch.remove(id);
                    provenance.remove(id);
                }
                moved.insert(pair[0]);
                placements.remove(&pair[1]);
                placements.insert(pair[0], p);
                if !field.is_empty() {
                    field.insert(pair[0], merged);
                    field.remove(&pair[1]);
                }
                mesh = out;
                collapses += 1;
            }
        }
        if params
            .quality
            .as_ref()
            .is_some_and(|quality| quality.edge_flips)
        {
            let candidates: Vec<_> = incidence(&mesh)?
                .into_iter()
                .filter(|(pair, owners)| {
                    owners.len() == 2
                        && owners.iter().all(|id| patch.contains(id))
                        && !protected.contains(pair)
                })
                .map(|(pair, _)| pair)
                .collect();
            for pair in candidates {
                if splits + collapses + flips >= params.max_edits {
                    break;
                }
                let current = incidence(&mesh)?;
                let Some(owners) = current.get(&pair) else {
                    continue;
                };
                if owners.len() != 2 || owners.iter().any(|id| !patch.contains(id)) {
                    continue;
                }
                if let Ok(out) = flip(&mesh, pair, owners, field, target) {
                    let ancestors: BTreeSet<_> = owners
                        .iter()
                        .flat_map(|id| provenance[id].iter().copied())
                        .collect();
                    for &id in owners {
                        provenance.insert(id, ancestors.iter().copied().collect());
                    }
                    mesh = out;
                    flips += 1;
                }
            }
        }
        if params.relaxation > 0. {
            let moving: BTreeSet<_> = patch
                .iter()
                .flat_map(|id| mesh.faces[id].vertices.iter().copied())
                .filter(|v| !fixed.contains(v))
                .collect();
            // Synchronous tangential one-ring averages, then individual safe acceptance.
            let before = mesh.clone();
            for v in moving {
                let p = before.vertices[&v].map(f64::from);
                let ring = neighbors(&before, v);
                let scale = ring
                    .iter()
                    .map(|&w| length(&before, [v, w]))
                    .fold(f64::INFINITY, f64::min);
                let hit = projection.inspect(&[before.vertices[&v]])?;
                let n = hit.samples[0].as_ref().unwrap().normal;
                let delta: [f64; 3] = std::array::from_fn(|k| {
                    ring.iter()
                        .map(|w| f64::from(before.vertices[w][k]) - p[k])
                        .sum::<f64>()
                        / ring.len() as f64
                });
                let along = dot(delta, n);
                let candidate = projected(
                    &mut projection,
                    std::array::from_fn(|k| {
                        p[k] + f64::from(params.relaxation) * (delta[k] - along * n[k])
                    }),
                    scale,
                )?;
                if candidate.point == mesh.vertices[&v] {
                    continue;
                }
                let mut out = mesh.clone();
                out.vertices.insert(v, candidate.point);
                let oriented = mesh
                    .faces
                    .iter()
                    .filter(|(_, f)| f.vertices.contains(&v))
                    .all(|(id, f)| dot(normal(&mesh, f), normal(&out, &out.faces[id])) > 0.);
                if oriented && candidate.audit(&out, v).is_ok() && validate(&out).is_ok() {
                    if let Some(curvature) = &curvature {
                        let refined = curvature.at(&mut projection, candidate.point)?;
                        let inherited = field[&v];
                        field.insert(v, inherited.min(refined));
                    }
                    mesh = out;
                    moved.insert(v);
                    placements.insert(v, candidate);
                }
            }
        }
        if mesh == previous {
            break;
        }
    }
    boundary_extrude::source_budget(&mesh)?;
    // A later neighboring edit may shrink an earlier placement's local features.
    for (&vertex, placement) in &placements {
        if mesh.vertices.contains_key(&vertex) {
            placement.audit(&mesh, vertex)?;
        }
    }
    let final_owners = incidence(&mesh)?;
    let patch_pairs: BTreeSet<_> = final_owners
        .iter()
        .filter(|(_, fs)| fs.iter().any(|f| patch.contains(f)))
        .map(|(&pair, _)| pair)
        .collect();
    let long = patch_pairs
        .iter()
        .filter(|&&pair| length(&mesh, pair) > local_target(field, pair, target) * (4. / 3.))
        .count();
    let short = patch_pairs
        .iter()
        .filter(|&&pair| length(&mesh, pair) < local_target(field, pair, target) * 0.8)
        .count();
    let changed = &mesh != source;
    let quality_report = minimum_angle_before.map(|minimum_angle_before| RemeshQualityReport {
        flips,
        minimum_angle_before,
        minimum_angle_after: patch_minimum_angle(&mesh, &patch),
        target_lengths: patch
            .iter()
            .flat_map(|id| mesh.faces[id].vertices.iter().copied())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|vertex| VertexTargetLength {
                vertex,
                target_length: field.get(&vertex).copied().unwrap_or(target) as f32,
            })
            .collect(),
    });
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("faces".into(), patch.iter().copied().collect())]),
        provenance,
    )?;
    inserted.retain(|v| plan.topology.vertices.contains_key(v));
    moved.retain(|v| {
        plan.topology.vertices.contains_key(v)
            && source.vertices.get(v) != plan.topology.vertices.get(v)
    });
    plan.vertex_roles
        .insert("inserted".into(), inserted.iter().copied().collect());
    plan.vertex_roles
        .insert("moved".into(), moved.iter().copied().collect());
    plan.vertex_roles
        .insert("pinned".into(), fixed.iter().copied().collect());
    boundary_extrude::install_edge_role(&mut plan, "patch", &patch_pairs);
    boundary_extrude::install_edge_role(&mut plan, "protected", &protected);
    Ok(RemeshResult {
        plan,
        report: RemeshReport {
            splits,
            collapses,
            moved_vertices: moved.len(),
            iterations,
            remaining_long_edges: long,
            remaining_short_edges: short,
            protected_edges: protected.len(),
            converged: long == 0 && short == 0,
            budget_exhausted: splits + collapses + flips >= params.max_edits,
            changed,
            quality: quality_report,
        },
    })
}
