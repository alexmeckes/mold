//! Conservative CPU asset derivation; no performance claim or silent target miss.
use super::*;
mod assessment;
mod quality;
pub use assessment::*;
pub use quality::{
    LodDiagnostics, LodFidelity, LodMethod, LodOptions, LodQualityGuardReport, LodQualityLimits,
    QualityLod, QualityLodExportFailure, QualityLodExportOptions, QualityLodExportResult,
    QualityLodExportVerification, QualityLodPipelineOptions, QualityLodPipelineResult,
    QualityLodPipelineStatus, QualityRepairOptions, QualityRepairResult, QualityRepairViolation,
    RejectionCounts, TriangleQualityRepairBudget, TriangleQualityRepairOptions,
    TriangleQualityRepairRejections, TriangleQualityRepairResult, TriangleQualityRepairTermination,
    derive_quality_lod, export_quality_lod, export_quality_lod_with_textures,
    lod_chain_with_options, repair_mesh_quality, repair_triangle_quality, simplify_skinned_mesh,
    simplify_with_options, verify_quality_lod_export,
};
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Lod {
    pub mesh: PolyMesh,
    pub requested_triangles: usize,
    pub actual_triangles: usize,
    pub target_reached: bool,
    pub collapsed_edges: usize,
    pub termination: String,
}
/// Greedy midpoint collapse. Protected vertices never move. Error limits each
/// cluster's displacement from every original vertex, not surface Hausdorff error.
pub fn simplify(source: &PolyMesh, target: usize, max_error: f32) -> Result<Lod, ModelError> {
    simplify_legacy(source, target, max_error).map(|(lod, _, _)| lod)
}
// Source validation precedes these legacy limits for every reduction method.
fn check_simplify_parameters(
    source: &PolyMesh,
    target: usize,
    max_error: f32,
) -> Result<(), ModelError> {
    if source.vertices.len() > 2048
        || source.faces.len() > 4096
        || target == 0
        || !max_error.is_finite()
        || max_error < 0.
    {
        return Err(invalid(
            "simplify needs target >0, finite nonnegative error, <=2048 vertices/4096 faces",
        ));
    }
    Ok(())
}

// Keep the exact allocation and edge-rebuild order even when a caller retains
// the original polygons: exhaustion and copy-validation failures are observable.
fn triangulated_copy(source: &PolyMesh) -> Result<PolyMesh, ModelError> {
    let mut m = source.clone();
    // Triangulate copies using the declared diagonals, preserving boundary metadata.
    m.faces.clear();
    m.game_attributes = Attributes::default();
    for (&id, f) in &source.faces {
        if f.vertices.len() == 3 && f.hole_starts.is_empty() {
            m.faces.insert(id, f.clone());
            if let Some(c) = source.game_attributes.colors.get(&id) {
                m.game_attributes.colors.insert(id, c.clone());
            }
            if let Some(u) = source.game_attributes.uv1.get(&id) {
                m.game_attributes.uv1.insert(id, u.clone());
            }
            continue;
        }
        for (i, t) in face_triangles(source, f)?.into_iter().enumerate() {
            let face = if i == 0 { id } else { FaceId(alloc(&mut m)?) };
            if let Some(c) = source.game_attributes.colors.get(&id) {
                m.game_attributes
                    .colors
                    .insert(face, t.map(|k| c[k]).to_vec());
            }
            if let Some(uv) = source.game_attributes.uv1.get(&id) {
                m.game_attributes
                    .uv1
                    .insert(face, t.map(|k| uv[k]).to_vec());
            }
            m.faces.insert(
                face,
                PolyFace {
                    vertices: t.map(|k| f.vertices[k]).to_vec(),
                    corner_uvs: t.map(|k| f.corner_uvs[k]).to_vec(),
                    material: f.material,
                    shading: f.shading,
                    quad_diagonal: None,
                    hole_starts: vec![],
                    hole_names: vec![],
                },
            );
        }
    }
    rebuild_edges(&mut m)?;
    Ok(m)
}

fn simplify_legacy(
    source: &PolyMesh,
    target: usize,
    max_error: f32,
) -> Result<(Lod, f64, usize), ModelError> {
    validate(source)?;
    check_simplify_parameters(source, target, max_error)?;
    let mut m = triangulated_copy(source)?;
    validate(&m)?;
    let mut clusters = m
        .vertices
        .iter()
        .map(|(&v, &p)| (v, vec![p]))
        .collect::<BTreeMap<_, _>>();
    let mut collapsed = 0;
    let mut attempts = 0;
    loop {
        let tris = triangulate(&m)?.mesh.triangles.len();
        if tris <= target {
            break;
        }
        let count = counts(&m)?;
        let mut pins = BTreeSet::new();
        type Corner = (
            [f32; 2],
            Option<[f32; 2]>,
            Option<[f32; 4]>,
            u32,
            FaceShading,
        );
        let mut attrs = BTreeMap::<VertexId, Corner>::new();
        for (&id, f) in &m.faces {
            for (i, &v) in f.vertices.iter().enumerate() {
                let value = (
                    f.corner_uvs[i],
                    m.game_attributes.uv1.get(&id).map(|u| u[i]),
                    m.game_attributes.colors.get(&id).map(|c| c[i]),
                    f.material,
                    f.shading,
                );
                if attrs.insert(v, value).is_some_and(|old| old != value) {
                    pins.insert(v);
                }
            }
        }
        for e in m.edges.values() {
            if e.seam || e.crease > 0. || count[&key(e.vertices)] != 2 {
                pins.extend(e.vertices);
            }
        }
        let mut candidates = m
            .edges
            .iter()
            .filter(|(_, e)| e.vertices.iter().all(|v| !pins.contains(v)))
            .map(|(&id, e)| {
                let d = sub(m.vertices[&e.vertices[0]], m.vertices[&e.vertices[1]]);
                (dot(d, d), id, e.vertices)
            })
            .collect::<Vec<_>>();
        candidates.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let mut accepted = false;
        for (_, edge, [a, b]) in candidates {
            if attempts >= 4096 {
                break;
            }
            attempts += 1;
            let midpoint =
                std::array::from_fn(|k| m.vertices[&a][k] * 0.5 + m.vertices[&b][k] * 0.5);
            if clusters[&a].iter().chain(&clusters[&b]).any(|p| {
                let d = sub(*p, midpoint);
                dot(d, d) > f64::from(max_error).powi(2)
            }) {
                continue;
            }
            let mut geometry = m.clone();
            geometry.game_attributes = Attributes::default();
            let Ok(plan) = super::super::plan(&geometry, &Operation::EdgeCollapse { edge }) else {
                continue;
            };
            let Ok(mut next) = evaluate_reference(&plan) else {
                continue;
            };
            let n = triangulate(&next)?.mesh.triangles.len();
            if n >= tris || n < target {
                continue;
            }
            let survivor = if next.vertices.contains_key(&a) { a } else { b };
            if clusters[&a].iter().chain(&clusters[&b]).any(|p| {
                let d = sub(*p, next.vertices[&survivor]);
                dot(d, d) > f64::from(max_error).powi(2)
            }) {
                continue;
            }
            let avg = |x: f32, y: f32| x * 0.5 + y * 0.5;
            let aa = attrs[&a];
            let bb = attrs[&b];
            let uv0 = std::array::from_fn(|k| avg(aa.0[k], bb.0[k]));
            let uv1 =
                aa.1.zip(bb.1)
                    .map(|(x, y)| std::array::from_fn(|k| avg(x[k], y[k])));
            let color =
                aa.2.zip(bb.2)
                    .map(|(x, y)| std::array::from_fn(|k| avg(x[k], y[k])));
            next.game_attributes = m.game_attributes.clone();
            next.game_attributes
                .colors
                .retain(|f, _| next.faces.contains_key(f));
            next.game_attributes
                .uv1
                .retain(|f, _| next.faces.contains_key(f));
            for (&id, f) in &mut next.faces {
                for (i, &v) in f.vertices.iter().enumerate() {
                    if v == survivor {
                        f.corner_uvs[i] = uv0;
                        if let (Some(values), Some(value)) =
                            (next.game_attributes.uv1.get_mut(&id), uv1)
                        {
                            values[i] = value;
                        }
                        if let (Some(values), Some(value)) =
                            (next.game_attributes.colors.get_mut(&id), color)
                        {
                            values[i] = value;
                        }
                    }
                }
            }
            validate(&next)?;
            let mut points = clusters.remove(&a).unwrap();
            points.extend(clusters.remove(&b).unwrap());
            clusters.insert(survivor, points);
            m = next;
            collapsed += 1;
            accepted = true;
            break;
        }
        if !accepted {
            break;
        }
    }
    let actual = triangulate(&m)?.mesh.triangles.len();
    let cluster_error = clusters
        .iter()
        .flat_map(|(v, points)| {
            let representative = m.vertices[v];
            points.iter().map(move |p| {
                let d = sub(*p, representative);
                dot(d, d).sqrt()
            })
        })
        .fold(0.0_f64, f64::max);
    Ok((
        Lod {
            mesh: m,
            requested_triangles: target,
            actual_triangles: actual,
            target_reached: actual <= target,
            collapsed_edges: collapsed,
            termination: if actual <= target {
                "target_reached"
            } else if attempts >= 4096 {
                "work_budget"
            } else {
                "protected_or_error_limit"
            }
            .into(),
        },
        cluster_error,
        attempts,
    ))
}
pub fn lod_chain(
    source: &PolyMesh,
    targets: &[usize],
    max_error: f32,
) -> Result<Vec<Lod>, ModelError> {
    if targets.is_empty() || targets.len() > 8 || targets.windows(2).any(|w| w[1] >= w[0]) {
        return Err(invalid(
            "LOD targets must be 1..8 strictly decreasing counts",
        ));
    }
    targets
        .iter()
        .map(|&n| simplify(source, n, max_error))
        .collect()
}
/// One enclosing axis-aligned box per connected component. Planar components
/// get explicit minimum thickness; no claim of convex decomposition.
pub fn collision_boxes(source: &PolyMesh, min_thickness: f32) -> Result<Vec<PolyMesh>, ModelError> {
    validate(source)?;
    if !min_thickness.is_finite() || min_thickness <= 0. {
        return Err(invalid("positive collision thickness required"));
    }
    let mut adjacent = BTreeMap::<VertexId, BTreeSet<VertexId>>::new();
    for e in source.edges.values() {
        let [a, b] = e.vertices;
        adjacent.entry(a).or_default().insert(b);
        adjacent.entry(b).or_default().insert(a);
    }
    let mut pending = source.vertices.keys().copied().collect::<BTreeSet<_>>();
    let mut out = vec![];
    while let Some(start) = pending.pop_first() {
        let mut todo = vec![start];
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        while let Some(v) = todo.pop() {
            let p = source.vertices[&v];
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
            if let Some(ns) = adjacent.get(&v) {
                for n in ns {
                    if pending.remove(n) {
                        todo.push(*n);
                    }
                }
            }
        }
        let size = std::array::from_fn(|k| (hi[k] - lo[k]).max(min_thickness));
        let origin = std::array::from_fn(|k| lo[k] * 0.5 + hi[k] * 0.5);
        let op = GameOperation::Create {
            surface: Surface::SegmentedBox {
                size,
                divisions: [1; 3],
            },
            origin,
            material: 0,
        };
        out.push(evaluate_reference(&plan(&PolyMesh::default(), &op)?)?);
        if out.len() > 256 {
            return Err(unsupported("collision component budget 256"));
        }
    }
    Ok(out)
}
