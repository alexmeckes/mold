//! Nested chart-space rings on one retained-boundary quad cage face.
use super::*;

/// Fractions address the source quad's bilinear chart, not physical distances.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QuadInsetBandParams {
    pub rings: Vec<QuadInsetRing>,
}

/// An absolute inset from the source chart's four sides, with an optional
/// signed displacement along its local normalized bilinear normal.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QuadInsetRing {
    pub fraction: f32,
    #[serde(default)]
    pub normal_offset: f32,
}

fn weights(u: f64, v: f64) -> [f64; 4] {
    [(1. - u) * (1. - v), u * (1. - v), u * v, (1. - u) * v]
}
fn field<const N: usize>(values: &[[f32; N]], weights: [f64; 4]) -> Result<[f32; N], ModelError> {
    if let Some(i) = weights.iter().position(|&w| w == 1.)
        && weights.iter().enumerate().all(|(j, &w)| i == j || w == 0.)
    {
        return Ok(values[i]);
    }
    let precise: [f64; N] = std::array::from_fn(|k| {
        let anchor = f64::from(values[0][k]);
        anchor
            + (0..4)
                .map(|i| weights[i] * (f64::from(values[i][k]) - anchor))
                .sum::<f64>()
    });
    let represented = precise.map(|v| v as f32);
    for k in 0..N {
        let scale = values
            .iter()
            .map(|v| f64::from(v[k]).abs())
            .fold(0., f64::max);
        if !represented[k].is_finite()
            || (precise[k] - f64::from(represented[k])).abs() > scale * 2e-6
        {
            return Err(unsupported(
                "quad inset band field exceeds channel-relative f32 precision",
            ));
        }
    }
    Ok(represented)
}
fn positive_frame(mesh: &PolyMesh, ids: &[FaceId], normal: [f64; 3]) -> Result<(), ModelError> {
    let length = dot(normal, normal).sqrt();
    for id in ids {
        let face = &mesh.faces[id];
        for i in 0..4 {
            let a = sub(
                mesh.vertices[&face.vertices[i]],
                mesh.vertices[&face.vertices[(i + 3) % 4]],
            );
            let b = sub(
                mesh.vertices[&face.vertices[(i + 1) % 4]],
                mesh.vertices[&face.vertices[i]],
            );
            if dot(cross(a, b), normal) <= length * dot(a, a).sqrt() * dot(b, b).sqrt() * 1e-8 {
                return Err(unsupported(
                    "quad inset band requires strictly convex corners in one positive area frame",
                ));
            }
        }
        for t in face_triangles(mesh, face)? {
            let p = t.map(|i| mesh.vertices[&face.vertices[i]]);
            if dot(cross(sub(p[1], p[0]), sub(p[2], p[0])), normal) <= 0. {
                return Err(unsupported("quad inset band reverses source winding"));
            }
        }
    }
    Ok(())
}

/// Replace exactly one ordinary or explicitly warped quad by four quads per
/// ring and one inner cap. Existing boundary vertices/edges and outside faces
/// remain shared and unchanged. All generated corners sample source bilinear
/// fields; normal displacement changes positions only.
pub fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &QuadInsetBandParams,
) -> Result<OperationPlan, ModelError> {
    if faces.len() != 1 || params.rings.is_empty() || params.rings.len() > 16 {
        return Err(invalid(
            "quad inset band requires exactly one face and 1..16 rings",
        ));
    }
    let mut previous = 0.;
    for ring in &params.rings {
        if !ring.fraction.is_finite()
            || ring.fraction <= previous
            || ring.fraction >= 0.5
            || !ring.normal_offset.is_finite()
        {
            return Err(invalid(
                "quad inset band fractions must strictly increase in (0,0.5), with finite signed normal offsets",
            ));
        }
        previous = ring.fraction;
    }
    let generated = 4 * params.rings.len() + 1;
    if source.edges.len() > 32768
        || source.vertices.len().saturating_add(4 * params.rings.len()) > 16384
        || source.faces.len().saturating_add(generated - 1) > 4096
    {
        return Err(unsupported(
            "quad inset band exceeds 16384 vertices, 32768 source edges or 4096 output faces",
        ));
    }
    boundary_extrude::source_budget(source)?;
    let owner = faces[0];
    let parent = source
        .faces
        .get(&owner)
        .ok_or_else(|| invalid("missing quad inset band face"))?;
    if parent.vertices.len() != 4 || !parent.hole_starts.is_empty() {
        return Err(unsupported("quad inset band requires a quad without holes"));
    }
    let p: [[f32; 3]; 4] = std::array::from_fn(|i| source.vertices[&parent.vertices[i]]);
    let mut normal = [0.; 3];
    for t in face_triangles(source, parent)? {
        let n = cross(sub(p[t[1]], p[t[0]]), sub(p[t[2]], p[t[0]]));
        for k in 0..3 {
            normal[k] += n[k];
        }
    }
    positive_frame(source, faces, normal)?;
    let min_edge = (0..4)
        .map(|i| {
            let d = sub(p[(i + 1) % 4], p[i]);
            dot(d, d).sqrt()
        })
        .fold(f64::INFINITY, f64::min);
    if params
        .rings
        .iter()
        .any(|r| f64::from(r.normal_offset).abs() > min_edge)
    {
        return Err(unsupported(
            "quad inset band absolute normal offsets cannot exceed the shortest source edge",
        ));
    }
    let mut mesh = source.clone();
    mesh.faces.remove(&owner);
    mesh.game_attributes.uv1.remove(&owner);
    mesh.game_attributes.colors.remove(&owner);
    let mut loops = vec![parent.vertices.clone()];
    let mut samples: BTreeMap<VertexId, [f64; 4]> = parent
        .vertices
        .iter()
        .enumerate()
        .map(|(i, &v)| (v, std::array::from_fn(|j| if i == j { 1. } else { 0. })))
        .collect();
    let mut targets = BTreeMap::new();
    for ring in &params.rings {
        let f = f64::from(ring.fraction);
        let mut vertices = vec![];
        for (u, v) in [(f, f), (1. - f, f), (1. - f, 1. - f), (f, 1. - f)] {
            let w = weights(u, v);
            // Anchor positions before interpolation to avoid cancellation at
            // translated origins. Derivatives are affine in their other axis.
            let du: [f64; 3] = std::array::from_fn(|k| {
                (1. - v) * (f64::from(p[1][k]) - f64::from(p[0][k]))
                    + v * (f64::from(p[2][k]) - f64::from(p[3][k]))
            });
            let dv: [f64; 3] = std::array::from_fn(|k| {
                (1. - u) * (f64::from(p[3][k]) - f64::from(p[0][k]))
                    + u * (f64::from(p[2][k]) - f64::from(p[1][k]))
            });
            let n = cross(du, dv);
            let length = dot(n, n).sqrt();
            if !length.is_finite() || length <= min_edge * min_edge * 1e-12 || dot(n, normal) <= 0.
            {
                return Err(unsupported(
                    "quad inset band has a singular or reversed bilinear chart normal",
                ));
            }
            let target: [f64; 3] = std::array::from_fn(|k| {
                f64::from(p[0][k])
                    + (0..4)
                        .map(|i| w[i] * (f64::from(p[i][k]) - f64::from(p[0][k])))
                        .sum::<f64>()
                    + f64::from(ring.normal_offset) * n[k] / length
            });
            let represented = boundary_extrude::represented(target, min_edge)?;
            let id = add_vertex(&mut mesh, represented)?;
            targets.insert(id, target);
            samples.insert(id, w);
            vertices.push(id);
        }
        loops.push(vertices);
    }
    let mut roles = BTreeMap::new();
    let mut bands = vec![];
    let mut added = vec![];
    for i in 0..loops.len() {
        let quads = if i + 1 < loops.len() {
            (0..4)
                .map(|k| {
                    vec![
                        loops[i][k],
                        loops[i][(k + 1) % 4],
                        loops[i + 1][(k + 1) % 4],
                        loops[i + 1][k],
                    ]
                })
                .collect::<Vec<_>>()
        } else {
            vec![loops[i].clone()]
        };
        let mut local = vec![];
        for q in quads {
            let uv = q
                .iter()
                .map(|v| field(&parent.corner_uvs, samples[v]))
                .collect::<Result<Vec<_>, _>>()?;
            let id = add_face(&mut mesh, q.clone(), uv, parent.material)?;
            let face = mesh.faces.get_mut(&id).unwrap();
            face.shading = parent.shading;
            face.quad_diagonal = Some(parent.quad_diagonal.unwrap_or(QuadDiagonal::ZeroTwo));
            if face_triangles(&mesh, &mesh.faces[&id]).is_err() {
                let fallback = match mesh.faces[&id].quad_diagonal.unwrap() {
                    QuadDiagonal::ZeroTwo => QuadDiagonal::OneThree,
                    QuadDiagonal::OneThree => QuadDiagonal::ZeroTwo,
                };
                mesh.faces.get_mut(&id).unwrap().quad_diagonal = Some(fallback);
                face_triangles(&mesh, &mesh.faces[&id])?;
            }
            if let Some(values) = source.game_attributes.uv1.get(&owner) {
                mesh.game_attributes.uv1.insert(
                    id,
                    q.iter()
                        .map(|v| field(values, samples[v]))
                        .collect::<Result<Vec<_>, _>>()?,
                );
            }
            if let Some(values) = source.game_attributes.colors.get(&owner) {
                mesh.game_attributes.colors.insert(
                    id,
                    q.iter()
                        .map(|v| field(values, samples[v]))
                        .collect::<Result<Vec<_>, _>>()?,
                );
            }
            local.push(id);
            added.push(id);
        }
        if i + 1 < loops.len() {
            bands.extend(&local);
            roles.insert(format!("band_{i}"), local);
        } else {
            roles.insert("cap".into(), local);
        }
    }
    roles.insert("band".into(), bands);
    roles.insert("faces".into(), added.clone());
    positive_frame(&mesh, &added, normal)?;
    boundary_resample::audit(&mesh, &targets, &added)?;
    rebuild_edges(&mut mesh)?;
    let boundary_pairs = (0..4)
        .map(|i| key([loops[0][i], loops[0][(i + 1) % 4]]))
        .collect::<BTreeSet<_>>();
    for (&id, e) in &source.edges {
        if boundary_pairs.contains(&key(e.vertices)) && mesh.edges.get(&id) != Some(e) {
            return Err(unsupported(
                "quad inset band failed to preserve boundary edge identity/policy",
            ));
        }
    }
    let provenance = added.iter().map(|&id| (id, vec![owner])).collect();
    let mut result = detail_plan::finish(source, mesh, roles, provenance)?;
    let mut all_pairs = BTreeSet::new();
    for (i, vertices) in loops.iter().enumerate() {
        let pairs = (0..4)
            .map(|k| key([vertices[k], vertices[(k + 1) % 4]]))
            .collect::<BTreeSet<_>>();
        all_pairs.extend(&pairs);
        boundary_extrude::install_edge_role(&mut result, &format!("loop_{i}"), &pairs);
        result
            .vertex_roles
            .insert(format!("loop_{i}"), vertices.clone());
        if i == 0 {
            boundary_extrude::install_edge_role(&mut result, "outer", &pairs);
            result.vertex_roles.insert("outer".into(), vertices.clone());
        }
        if i + 1 == loops.len() {
            boundary_extrude::install_edge_role(&mut result, "inner", &pairs);
            result.vertex_roles.insert("inner".into(), vertices.clone());
        }
    }
    boundary_extrude::install_edge_role(&mut result, "loops", &all_pairs);
    Ok(result)
}
