//! Explicit fixed-topology frame transport and selected-surface detail reprojection.
use crate::{character_topology::*, *};

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DetailReprojection {
    pub hierarchy: MultiresHierarchy,
    pub projection: conform::ProjectionReport,
    pub max_distance: f64,
    pub rms_distance: f64,
}

fn prefix(h: &MultiresHierarchy, level: u32) -> Result<PolyMesh, ModelError> {
    let mut p = h.clone();
    p.levels = level;
    p.detail.retain(|d| d.level < level);
    Ok(p.evaluate()?.mesh)
}
fn unit(v: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let length = dot(v, v).sqrt();
    if !length.is_finite() || length <= 1e-20 {
        return Err(unsupported("multires local frame is degenerate"));
    }
    Ok(v.map(|x| x / length))
}
// Area-weighted oriented sampled normals, and the first topological neighbor.
// Neither choice depends on a world axis, so rigid rotations commute with transport.
fn frame(mesh: &PolyMesh, vertex: VertexId) -> Result<[[f64; 3]; 3], ModelError> {
    let t = triangulate(mesh)?;
    let ids: Vec<_> = mesh.vertices.keys().copied().collect();
    let index = ids
        .binary_search(&vertex)
        .map_err(|_| invalid("missing frame vertex"))? as u32;
    let mut n = [0.; 3];
    let mut area = 0.;
    for tri in &t.mesh.triangles {
        if tri.contains(&index) {
            let p = tri.map(|i| t.mesh.positions[i as usize]);
            let a = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            area += dot(a, a).sqrt();
            for k in 0..3 {
                n[k] += a[k];
            }
        }
    }
    if dot(n, n).sqrt() <= area * 1e-8 {
        return Err(unsupported("multires local frame normal cancels"));
    }
    let n = unit(n)?;
    let neighbor = mesh
        .edges
        .values()
        .filter_map(|e| {
            if e.vertices[0] == vertex {
                Some(e.vertices[1])
            } else if e.vertices[1] == vertex {
                Some(e.vertices[0])
            } else {
                None
            }
        })
        .min()
        .ok_or_else(|| unsupported("multires frame vertex is isolated"))?;
    let edge = sub(mesh.vertices[&neighbor], mesh.vertices[&vertex]);
    let tangent = std::array::from_fn(|k| edge[k] - n[k] * dot(edge, n));
    if dot(tangent, tangent).sqrt() <= dot(edge, edge).sqrt() * 1e-8 {
        return Err(unsupported("multires local frame tangent is degenerate"));
    }
    let tangent = unit(tangent)?;
    Ok([tangent, unit(cross(n, tangent))?, n])
}

fn local_scale(mesh: &PolyMesh, vertex: VertexId) -> f64 {
    mesh.edges
        .values()
        .filter(|e| e.vertices.contains(&vertex))
        .map(|e| {
            let d = sub(mesh.vertices[&e.vertices[0]], mesh.vertices[&e.vertices[1]]);
            dot(d, d).sqrt()
        })
        .fold(f64::INFINITY, f64::min)
}
fn residual(
    mesh: &PolyMesh,
    vertex: VertexId,
    point: [f64; 3],
    scale: f64,
) -> Result<[f32; 3], ModelError> {
    let represented = boundary_extrude::represented(point, scale)?;
    let p = mesh.vertices[&vertex];
    let delta: [f32; 3] =
        std::array::from_fn(|k| (f64::from(represented[k]) - f64::from(p[k])) as f32);
    let achieved: [f32; 3] =
        std::array::from_fn(|k| (f64::from(p[k]) + f64::from(delta[k])) as f32);
    if achieved
        .iter()
        .zip(point)
        .any(|(&a, b)| !a.is_finite() || (f64::from(a) - b).abs() > scale * 2e-6)
    {
        return Err(unsupported(
            "detail residual reconstruction exceeds local f32 placement bound",
        ));
    }
    Ok(delta)
}

/// Rotate each sparse world residual between explicit local orthonormal frames.
/// Existing v1 hierarchy semantics are unchanged; the returned v1 stores rotated
/// world residuals. Lengths do not scale with the cage.
pub fn transport_detail(
    h: &MultiresHierarchy,
    cage: PolyMesh,
) -> Result<MultiresHierarchy, ModelError> {
    h.evaluate()?;
    let mut out = h.clone();
    out.detail.clear();
    // This checks frozen topology/fields without applying old world residuals.
    out = out.rebuild(cage)?;
    for level in 1..=h.levels {
        let old = prefix(h, level)?;
        let new = prefix(&out, level)?;
        for d in h.detail.iter().filter(|d| d.level == level) {
            let a = frame(&old, d.vertex)?;
            let b = frame(&new, d.vertex)?;
            let v = d.displacement.map(f64::from);
            let local = a.map(|axis| dot(axis, v));
            let movement: [f64; 3] =
                std::array::from_fn(|k| (0..3).map(|j| b[j][k] * local[j]).sum::<f64>());
            let base = new.vertices[&d.vertex];
            let point = std::array::from_fn(|k| f64::from(base[k]) + movement[k]);
            let displacement = residual(&new, d.vertex, point, local_scale(&new, d.vertex))?;
            // Two three-term orthonormal basis products use bounded unit entries.
            // 128 epsilon times the input L1 norm conservatively covers their
            // f64 multiplication/summation noise, including a theoretically zero
            // component after a rigid quarter turn. This exemption concerns only
            // frame arithmetic; meaningful authored movement must survive the
            // actual f32 placement, as ordinary v1 evaluate/rebuild require.
            let noise = 128. * f64::EPSILON * v.iter().map(|x| x.abs()).sum::<f64>();
            if (0..3).any(|k| {
                movement[k].abs() > noise
                    && (displacement[k] == 0.
                        || (f64::from(base[k]) + f64::from(displacement[k])) as f32 == base[k])
            }) {
                return Err(unsupported(
                    "transported multires residual component is unresolved in f32",
                ));
            }
            out.detail.push(DetailDisplacement {
                level,
                vertex: d.vertex,
                displacement,
            });
        }
    }
    out.evaluate()?;
    Ok(out)
}

/// Explicitly project every vertex of one replacement level onto selected faces
/// of the evaluated detailed source. This is nearest sampled-surface fitting;
/// tangential authored detail and lower/finer-level decomposition are not preserved.
pub fn reproject_detail(
    h: &MultiresHierarchy,
    cage: PolyMesh,
    levels: u32,
    target_level: u32,
    source_faces: &[FaceId],
    max_distance: f32,
) -> Result<DetailReprojection, ModelError> {
    if target_level == 0 || target_level > levels {
        return Err(invalid("reprojection target level must be in 1..levels"));
    }
    let source = h.evaluate()?.mesh;
    let mut hierarchy = MultiresHierarchy::new(cage, levels)?;
    let base = evaluate_subdivision(&hierarchy.cage, target_level)?.mesh;
    if base.vertices.is_empty() || base.vertices.len() > 1024 {
        return Err(unsupported(
            "detail reprojection requires 1..1024 target level vertices",
        ));
    }
    let points: Vec<_> = base.vertices.values().copied().collect();
    let reference = ReferenceSurface {
        mesh: source,
        faces: source_faces.to_vec(),
        max_distance,
    };
    let projection = inspect_retopo_projection(&reference, &points)?;
    let selected = character_topology::filtered_reference(&reference)?;
    let triangles = triangulate(&selected)?;
    let mut maximum = 0f64;
    let mut sum = 0.;
    for ((&vertex, p), hit) in base.vertices.iter().zip(&projection.samples) {
        let hit = hit
            .as_ref()
            .ok_or_else(|| unsupported("detail reprojection missed selected surface"))?;
        let delta: [f64; 3] = std::array::from_fn(|k| hit.point[k] - f64::from(p[k]));
        let distance = dot(delta, delta).sqrt();
        maximum = maximum.max(distance);
        sum += distance * distance;
        let triangle =
            triangles.mesh.triangles[hit.triangle].map(|v| triangles.mesh.positions[v as usize]);
        let lengths = [(0, 1), (1, 2), (2, 0)].map(|(i, j)| {
            let d = sub(triangle[i], triangle[j]);
            dot(d, d).sqrt()
        });
        let normal = cross(sub(triangle[1], triangle[0]), sub(triangle[2], triangle[0]));
        let altitude = dot(normal, normal).sqrt() / lengths.into_iter().fold(0., f64::max);
        let scale = lengths
            .into_iter()
            .fold(altitude.min(local_scale(&base, vertex)), f64::min);
        let displacement = residual(&base, vertex, hit.point, scale)?;
        if displacement != [0.; 3] {
            hierarchy.detail.push(DetailDisplacement {
                level: target_level,
                vertex,
                displacement,
            });
        }
    }
    hierarchy.evaluate()?;
    Ok(DetailReprojection {
        hierarchy,
        projection,
        max_distance: maximum,
        rms_distance: (sum / points.len() as f64).sqrt(),
    })
}
