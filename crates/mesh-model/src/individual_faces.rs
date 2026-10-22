//! Atomic independent face inset and normal extrusion.
use super::*;

pub(crate) fn inset(
    source: &PolyMesh,
    faces: &[FaceId],
    distance: f32,
) -> Result<OperationPlan, ModelError> {
    build(source, faces, distance, None)
}
pub(crate) fn extrude(
    source: &PolyMesh,
    faces: &[FaceId],
    distance: f32,
    scale: f32,
) -> Result<OperationPlan, ModelError> {
    build(source, faces, distance, Some(scale))
}

struct FaceConstruction {
    owner: FaceId,
    targets: Vec<[f32; 3]>,
}

fn closed(mesh: &PolyMesh) -> Result<bool, ModelError> {
    let mut incidence = BTreeMap::new();
    for face in mesh.faces.values() {
        for (i, j) in face.boundary_corner_pairs()? {
            *incidence
                .entry(key([face.vertices[i], face.vertices[j]]))
                .or_insert(0usize) += 1;
        }
    }
    Ok(incidence.values().all(|&count| count == 2))
}

fn construction(
    source: &PolyMesh,
    owner: FaceId,
    distance: f32,
    scale: Option<f32>,
) -> Result<FaceConstruction, ModelError> {
    let face = &source.faces[&owner];
    if !face.hole_starts.is_empty()
        || face.quad_diagonal.is_some()
        || !(3..=64).contains(&face.vertices.len())
    {
        return Err(unsupported(
            "individual faces require ordinary planar simple polygons with 3..64 corners and no holes",
        ));
    }
    let triangles = face_triangles(source, face)?;
    let anchor = source.vertices[&face.vertices[0]];
    let triangle = triangles[0].map(|i| source.vertices[&face.vertices[i]]);
    let normal = cross(sub(triangle[1], triangle[0]), sub(triangle[2], triangle[0]));
    let normal = normal.map(|x| x / dot(normal, normal).sqrt());
    // Triangulation weights produce the surface-area centroid, including for
    // concave polygons. Compute relative to an anchor to avoid cancellation.
    let mut moment = [0.; 3];
    let mut total_area = 0.;
    for triangle in triangles {
        let p = triangle.map(|i| source.vertices[&face.vertices[i]]);
        let a = dot(cross(sub(p[1], p[0]), sub(p[2], p[0])), normal) / 2.;
        total_area += a;
        for k in 0..3 {
            moment[k] += a * p
                .iter()
                .map(|p| f64::from(p[k]) - f64::from(anchor[k]))
                .sum::<f64>()
                / 3.;
        }
    }
    let centroid: [f64; 3] = std::array::from_fn(|k| f64::from(anchor[k]) + moment[k] / total_area);
    let ring = &face.vertices;
    let min_edge = (0..ring.len())
        .map(|i| {
            sub(
                source.vertices[&ring[i]],
                source.vertices[&ring[(i + 1) % ring.len()]],
            )
        })
        .map(|d| dot(d, d).sqrt())
        .fold(f64::INFINITY, f64::min);
    let feature = min_edge
        .min(f64::from(distance.abs()))
        .min(min_edge * f64::from(scale.unwrap_or(1.)).min(1.));
    let mut precise_targets = vec![];
    for i in 0..ring.len() {
        let b = source.vertices[&ring[i]];
        let target = if let Some(scale) = scale {
            std::array::from_fn(|k| {
                centroid[k]
                    + (f64::from(b[k]) - centroid[k]) * f64::from(scale)
                    + normal[k] * f64::from(distance)
            })
        } else {
            let a = source.vertices[&ring[(i + ring.len() - 1) % ring.len()]];
            let c = source.vertices[&ring[(i + 1) % ring.len()]];
            let inward = |a, b| {
                let d = sub(b, a);
                cross(normal, d.map(|v| v / dot(d, d).sqrt()))
            };
            let na = inward(a, b);
            let nb = inward(b, c);
            let denominator = 1. + dot(na, nb);
            if denominator < 1e-8 {
                return Err(unsupported("individual inset has an ambiguous miter"));
            }
            std::array::from_fn(|k| {
                f64::from(b[k]) + f64::from(distance) * (na[k] + nb[k]) / denominator
            })
        };
        precise_targets.push(target);
    }
    let cap_min_edge = (0..ring.len())
        .map(|i| {
            let d: [f64; 3] = std::array::from_fn(|k| {
                precise_targets[(i + 1) % ring.len()][k] - precise_targets[i][k]
            });
            dot(d, d).sqrt()
        })
        .fold(f64::INFINITY, f64::min);
    if cap_min_edge <= 0. || !cap_min_edge.is_finite() {
        return Err(unsupported("individual face collapses a cap edge"));
    }
    let feature = feature.min(cap_min_edge);
    let targets = precise_targets
        .into_iter()
        .enumerate()
        .map(|(i, target)| {
            let represented = boundary_extrude::represented(target, feature)?;
            let expected = scale.map_or(0., |_| f64::from(distance));
            if (dot(sub(represented, source.vertices[&ring[i]]), normal) - expected).abs()
                > feature * 4e-6
            {
                return Err(unsupported(
                    "individual face leaves its prescribed represented plane",
                ));
            }
            Ok(represented)
        })
        .collect::<Result<Vec<_>, _>>()?;
    if scale.is_none() {
        // A one-to-one miter offset cannot pass a medial-axis event or reverse
        // its boundary. Other crossings are rejected on the complete candidate.
        for i in 0..ring.len() {
            let j = (i + 1) % ring.len();
            if dot(
                sub(source.vertices[&ring[j]], source.vertices[&ring[i]]),
                sub(targets[j], targets[i]),
            ) <= 0.
            {
                return Err(unsupported(
                    "individual inset collapses or reverses a boundary edge",
                ));
            }
        }
    }
    Ok(FaceConstruction { owner, targets })
}

// Sample represented inset corners in the source's deterministic triangulation.
// Source charts may be piecewise affine: this preserves corner samples, not an
// unrepresented promise about the complete interior field after retriangulation.
fn samples(
    source: &PolyMesh,
    owner: FaceId,
    targets: &[[f32; 3]],
) -> Result<Vec<Vec<(usize, f64)>>, ModelError> {
    let face = &source.faces[&owner];
    let triangles = face_triangles(source, face)?;
    let first = triangles[0].map(|i| source.vertices[&face.vertices[i]]);
    let normal = cross(sub(first[1], first[0]), sub(first[2], first[0]));
    let axis = (0..3)
        .max_by(|&a, &b| normal[a].abs().total_cmp(&normal[b].abs()))
        .unwrap();
    let project = |p: [f32; 3]| [f64::from(p[(axis + 1) % 3]), f64::from(p[(axis + 2) % 3])];
    let cross2 = |a: [f64; 2], b: [f64; 2]| a[0] * b[1] - a[1] * b[0];
    let sub2 = |a: [f64; 2], b: [f64; 2]| [a[0] - b[0], a[1] - b[1]];
    targets
        .iter()
        .map(|&point| {
            let point = project(point);
            for triangle in &triangles {
                let [a, b, c] = triangle.map(|i| project(source.vertices[&face.vertices[i]]));
                let denominator = cross2(sub2(b, a), sub2(c, a));
                let w1 = cross2(sub2(point, a), sub2(c, a)) / denominator;
                let w2 = cross2(sub2(b, a), sub2(point, a)) / denominator;
                let weights = [1. - w1 - w2, w1, w2];
                if weights
                    .iter()
                    .all(|&w| w.is_finite() && (-1e-7..=1. + 1e-7).contains(&w))
                {
                    let clamped = weights.map(|w| w.clamp(0., 1.));
                    let sum = clamped.iter().sum::<f64>();
                    return Ok(triangle
                        .iter()
                        .zip(clamped)
                        .map(|(&i, w)| (i, w / sum))
                        .collect());
                }
            }
            Err(unsupported(
                "individual inset target leaves the source polygon",
            ))
        })
        .collect()
}
fn interpolate<const N: usize>(
    values: &[[f32; N]],
    weights: &[Vec<(usize, f64)>],
) -> Result<Vec<[f32; N]>, ModelError> {
    weights
        .iter()
        .map(|weights| {
            let precise: [f64; N] = std::array::from_fn(|k| {
                weights
                    .iter()
                    .map(|&(i, w)| f64::from(values[i][k]) * w)
                    .sum()
            });
            let represented = precise.map(|v| v as f32);
            let scale = values
                .iter()
                .flatten()
                .map(|v| f64::from(v.abs()))
                .fold(1., f64::max);
            if precise
                .iter()
                .zip(represented)
                .any(|(p, q)| !q.is_finite() || (p - f64::from(q)).abs() > scale * 2e-6)
            {
                return Err(unsupported(
                    "individual inset attribute interpolation exceeds channel-relative precision",
                ));
            }
            Ok(represented)
        })
        .collect()
}

fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    distance: f32,
    scale: Option<f32>,
) -> Result<OperationPlan, ModelError> {
    if !distance.is_finite()
        || distance == 0.
        || (scale.is_none() && distance < 0.)
        || scale.is_some_and(|scale| !scale.is_finite() || scale <= 0.)
    {
        return Err(invalid(
            "individual faces require finite nonzero distance, positive inset distance and positive finite extrusion scale",
        ));
    }
    if faces.is_empty() || faces.len() > 1024 {
        return Err(invalid(
            "individual faces require 1..1024 distinct selected faces",
        ));
    }
    // Source and generated budgets precede any geometry work or allocation.
    // The source helper checks the triangle budget before source validation.
    if source.faces.len() > 4096 || source.vertices.len() > 16384 {
        return Err(unsupported(
            "individual face source exceeds 4096 faces or 16384 vertices",
        ));
    }
    let selected = select_faces(source, faces)?;
    let corners = selected
        .iter()
        .map(|id| source.faces[id].vertices.len())
        .sum::<usize>();
    let generated_faces = corners + if scale.is_none() { selected.len() } else { 0 };
    if generated_faces > 16384 || corners > 65536 {
        return Err(unsupported(
            "individual faces exceed 16384 generated faces or 65536 generated vertices",
        ));
    }
    boundary_extrude::source_budget(source)?;
    let solid = closed(source)?;
    if solid {
        solid_orientation::certify(source)?;
    }
    let constructions = selected
        .iter()
        .map(|&owner| construction(source, owner, distance, scale))
        .collect::<Result<Vec<_>, _>>()?;
    let mut mesh = source.clone();
    let mut roles = BTreeMap::new();
    let mut provenance = BTreeMap::new();
    let mut caps = vec![];
    let mut sides = vec![];
    let mut mapped_policy = BTreeMap::new();
    let mut top_pairs = BTreeSet::new();
    let mut root_pairs = BTreeSet::new();
    let mut top_vertices = vec![];
    for (index, construction) in constructions.into_iter().enumerate() {
        let owner = construction.owner;
        let parent = &source.faces[&owner];
        let inset_weights = if scale.is_none() {
            Some(samples(source, owner, &construction.targets)?)
        } else {
            None
        };
        let top = construction
            .targets
            .into_iter()
            .map(|p| add_vertex(&mut mesh, p))
            .collect::<Result<Vec<_>, _>>()?;
        top_vertices.extend(&top);
        let cap = if scale.is_some() {
            mesh.faces.get_mut(&owner).unwrap().vertices = top.clone();
            owner
        } else {
            mesh.faces.remove(&owner);
            mesh.game_attributes.uv1.remove(&owner);
            mesh.game_attributes.colors.remove(&owner);
            let uv = interpolate(&parent.corner_uvs, inset_weights.as_ref().unwrap())?;
            let id = add_face(&mut mesh, top.clone(), uv, parent.material)?;
            mesh.faces.get_mut(&id).unwrap().shading = parent.shading;
            if let Some(uv) = source.game_attributes.uv1.get(&owner) {
                mesh.game_attributes
                    .uv1
                    .insert(id, interpolate(uv, inset_weights.as_ref().unwrap())?);
            }
            if let Some(colors) = source.game_attributes.colors.get(&owner) {
                mesh.game_attributes
                    .colors
                    .insert(id, interpolate(colors, inset_weights.as_ref().unwrap())?);
            }
            id
        };
        provenance.insert(cap, vec![owner]);
        caps.push(cap);
        let mut local_sides = vec![];
        for i in 0..top.len() {
            let j = (i + 1) % top.len();
            let a = parent.vertices[i];
            let b = parent.vertices[j];
            let side =
                boundary_extrude::side(source, &mut mesh, owner, [a, b], [a, b, top[j], top[i]])?;
            // Inset rims are ordinary planar polygons, permitting immediate
            // subsequent face-local editing without an artificial curved flag.
            if scale.is_none() {
                mesh.faces.get_mut(&side).unwrap().quad_diagonal = None;
                if let Some(colors) = mesh.game_attributes.colors.get(&cap) {
                    let (a, b) = (colors[i], colors[j]);
                    let side_colors = mesh.game_attributes.colors.get_mut(&side).unwrap();
                    side_colors[2] = b;
                    side_colors[3] = a;
                }
            }
            provenance.insert(side, vec![owner]);
            local_sides.push(side);
            sides.push(side);
            top_pairs.insert(key([top[i], top[j]]));
            let pair = key([a, b]);
            root_pairs.insert(pair);
            if let Some(edge) = source.edges.values().find(|e| key(e.vertices) == pair) {
                mapped_policy.insert(key([top[i], top[j]]), (edge.seam, edge.crease));
            }
        }
        roles.insert(format!("source_{index}.cap"), vec![cap]);
        roles.insert(format!("source_{index}.sides"), local_sides);
    }
    prune(&mut mesh);
    boundary_extrude::mark_side_seams(&mut mesh, &sides)?;
    for edge in mesh.edges.values_mut() {
        if let Some(&(seam, crease)) = mapped_policy.get(&key(edge.vertices)) {
            edge.seam |= seam;
            edge.crease = crease;
        }
    }
    roles.insert("cap".into(), caps.clone());
    roles.insert(if scale.is_some() { "top" } else { "inset" }.into(), caps);
    roles.insert(
        if scale.is_some() { "side_faces" } else { "rim" }.into(),
        sides.clone(),
    );
    roles.insert("sides".into(), sides);
    validate(&mesh)?;
    if solid {
        solid_orientation::certify(&mesh)?;
    }
    let mut result = detail_plan::finish(source, mesh, roles, provenance)?;
    boundary_extrude::install_edge_role(&mut result, "top", &top_pairs);
    boundary_extrude::install_edge_role(&mut result, "root", &root_pairs);
    result.vertex_roles.insert("top".into(), top_vertices);
    Ok(result)
}
