//! Local tangent miters retracted by bounded straight traces on source triangles.
//! Width is measured before retraction in each boundary vertex's area-normal
//! tangent plane. It is exact supporting-line width on planar concave disks;
//! curved widths are local controls, not global constant-geodesic offsets.
use super::*;

type D3 = [f64; 3];
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Ring {
    pub width: f32,
    /// Signed displacement along interpolated area-weighted source normals.
    pub depth: f32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub rings: Vec<Ring>,
}
fn diff(a: D3, b: D3) -> D3 {
    std::array::from_fn(|k| a[k] - b[k])
}
fn unit(p: D3) -> Result<D3, ModelError> {
    let l = dot(p, p).sqrt();
    if !l.is_finite() || l <= 1e-15 {
        return Err(unsupported(
            "surface inset has an ambiguous local direction",
        ));
    }
    Ok(p.map(|v| v / l))
}
fn tangent(p: D3, n: D3) -> Result<D3, ModelError> {
    unit(std::array::from_fn(|k| p[k] - dot(p, n) * n[k]))
}
struct Triangle {
    ids: [VertexId; 3],
    xyz: [D3; 3],
    normal: D3,
}
impl Triangle {
    fn weights(&self, p: D3) -> [f64; 3] {
        let a = diff(self.xyz[1], self.xyz[0]);
        let b = diff(self.xyz[2], self.xyz[0]);
        let d = diff(p, self.xyz[0]);
        let (aa, ab, bb) = (dot(a, a), dot(a, b), dot(b, b));
        let det = aa * bb - ab * ab;
        let v = (bb * dot(d, a) - ab * dot(d, b)) / det;
        let w = (aa * dot(d, b) - ab * dot(d, a)) / det;
        [1. - v - w, v, w]
    }
}
#[derive(Clone)]
struct Sample {
    point: D3,
    ids: [VertexId; 3],
    weights: [f64; 3],
}
fn walk(
    triangles: &[Triangle],
    incidence: &BTreeMap<[VertexId; 2], Vec<usize>>,
    start: usize,
    p: D3,
    direction: D3,
    distance: f64,
    scale: f64,
) -> Result<Sample, ModelError> {
    let mut index = start;
    let mut p = p;
    let mut d = direction;
    let mut remaining = distance;
    for _ in 0..128 {
        let t = &triangles[index];
        let w = t.weights(p);
        let derivative = diff(t.weights(std::array::from_fn(|k| p[k] + d[k])), w);
        let mut exits = (0..3)
            .filter(|&k| derivative[k] < -1e-10 / scale)
            .map(|k| ((-w[k] / derivative[k]).max(0.), k))
            .collect::<Vec<_>>();
        exits.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (travel, corner) = exits.first().copied().unwrap_or((f64::INFINITY, 0));
        if remaining <= travel + scale * 1e-9 {
            let point = std::array::from_fn(|k| p[k] + d[k] * remaining);
            let weights = t.weights(point);
            if weights
                .iter()
                .any(|w| !w.is_finite() || *w < -1e-7 || *w > 1. + 1e-7)
            {
                return Err(unsupported(
                    "surface inset trace endpoint left its source triangle",
                ));
            }
            let weights = weights.map(|w| w.clamp(0., 1.));
            let sum: f64 = weights.iter().sum();
            return Ok(Sample {
                point,
                ids: t.ids,
                weights: weights.map(|w| w / sum),
            });
        }
        if travel < scale * 1e-10
            || exits
                .get(1)
                .is_some_and(|e| (e.0 - travel).abs() <= scale * 1e-9)
        {
            return Err(unsupported(
                "surface inset trace has an ambiguous edge or vertex crossing",
            ));
        }
        let edge = key([t.ids[(corner + 1) % 3], t.ids[(corner + 2) % 3]]);
        let next = incidence[&edge]
            .iter()
            .find(|&&j| j != index)
            .copied()
            .ok_or_else(|| unsupported("surface inset trace leaves the selected disk"))?;
        let axis = unit(diff(t.xyz[(corner + 2) % 3], t.xyz[(corner + 1) % 3]))?;
        let along = dot(d, axis);
        let across = dot(d, cross(t.normal, axis));
        let next_across = cross(triangles[next].normal, axis);
        p = std::array::from_fn(|k| p[k] + d[k] * travel);
        d = unit(std::array::from_fn(|k| {
            along * axis[k] + across * next_across[k]
        }))?;
        remaining -= travel;
        index = next;
    }
    Err(unsupported(
        "surface inset trace exceeds 128 triangle crossings",
    ))
}
fn sample(
    triangles: &[Triangle],
    incidence: &BTreeMap<[VertexId; 2], Vec<usize>>,
    vertex: VertexId,
    p: D3,
    shift: D3,
    scale: f64,
) -> Result<Sample, ModelError> {
    let distance = dot(shift, shift).sqrt();
    let mut found: Option<Sample> = None;
    for (i, t) in triangles
        .iter()
        .enumerate()
        .filter(|(_, t)| t.ids.contains(&vertex))
    {
        let direction = tangent(shift, t.normal)?;
        let w = t.weights(p);
        let ahead = t.weights(std::array::from_fn(|k| p[k] + direction[k] * scale));
        if (0..3).any(|k| t.ids[k] != vertex && ahead[k] - w[k] < -1e-9) {
            continue;
        }
        let hit = walk(triangles, incidence, i, p, direction, distance, scale)?;
        if let Some(old) = &found {
            let delta = diff(old.point, hit.point);
            if dot(delta, delta).sqrt() > scale * 1e-7 {
                return Err(unsupported(
                    "surface inset tangent direction has multiple distinct source traces",
                ));
            }
        } else {
            found = Some(hit);
        }
    }
    found.ok_or_else(|| unsupported("surface inset tangent miter has no inward source trace"))
}
fn interpolate<const N: usize>(
    values: &BTreeMap<VertexId, [f32; N]>,
    sample: &Sample,
) -> Result<[f32; N], ModelError> {
    boundary_resample::interpolate(
        &sample.ids.map(|v| values[&v]),
        &sample.weights.into_iter().enumerate().collect::<Vec<_>>(),
    )
}

pub fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    build_internal(source, faces, &params.rings, None)
}

pub(crate) fn build_perforated(
    source: &PolyMesh,
    faces: &[FaceId],
    holes: &[perforated_region_extrude::NamedHole],
    params: &perforated_surface_inset::Params,
) -> Result<OperationPlan, ModelError> {
    build_internal(
        source,
        faces,
        &params.rings,
        Some((holes, params.direction)),
    )
}

fn build_internal(
    source: &PolyMesh,
    faces: &[FaceId],
    ring_specs: &[Ring],
    perforated: Option<(&[perforated_region_extrude::NamedHole], [f32; 3])>,
) -> Result<OperationPlan, ModelError> {
    if !(2..=32).contains(&faces.len()) || !(1..=4).contains(&ring_specs.len()) {
        return Err(invalid(
            "surface inset requires 2..32 source triangle/quad faces and 1..4 rings",
        ));
    }
    if source.vertices.len() > 16384 || source.edges.len() > 32768 || source.faces.len() > 4096 {
        return Err(unsupported("surface inset exceeds bounded source topology"));
    }
    boundary_extrude::source_budget(source)?;
    let represent = |p, scale, vertex: VertexId, scope: &str| {
        if perforated.is_none() {
            return boundary_extrude::represented(p, scale);
        }
        boundary_extrude::represented_or_else(p, scale, |axis, intended, rounded| {
            let error = (intended - f64::from(rounded)).abs();
            unsupported(format!(
                "perforated inset exceeds dimension-relative f32 placement bound: {scope}_vertex={} axis={axis} target={intended:e} rounded={:e} error={error:e} max_error={:e} coordinate_limit={:e} local_feature={scale:e}",
                vertex.0,
                f64::from(rounded),
                scale * 2e-6,
                scale * 1e8
            ))
        })
    };
    let selected = select_faces(source, faces)?;
    if selected.len() != faces.len() {
        return Err(invalid("surface inset faces must be distinct"));
    }
    let polygons = selected
        .iter()
        .map(|id| {
            let f = &source.faces[id];
            if !matches!(f.vertices.len(), 3 | 4) || !f.hole_starts.is_empty() {
                return Err(unsupported(
                    "surface inset requires triangle/quad faces without holes",
                ));
            }
            Ok(f.vertices.clone())
        })
        .collect::<Result<Vec<_>, ModelError>>()?;
    let (boundaries, internal) = if let Some((holes, direction)) = perforated {
        let checked =
            perforated_region_extrude::region(source, faces, holes, direction, "perforated inset")?;
        let boundary_pairs = checked.owners.keys().copied().collect::<BTreeSet<_>>();
        let internal = polygons
            .iter()
            .flat_map(|q| (0..q.len()).map(|i| key([q[i], q[(i + 1) % q.len()]])))
            .filter(|pair| !boundary_pairs.contains(pair))
            .collect();
        (checked.rings, internal)
    } else {
        let (boundary, internal) = quad_junction::disk(&polygons, None)?;
        (vec![boundary], internal)
    };
    let boundary = boundaries.iter().flatten().copied().collect::<Vec<_>>();
    let vertices = polygons.iter().flatten().copied().collect::<BTreeSet<_>>();
    let boundary_set = boundary.iter().copied().collect::<BTreeSet<_>>();
    let interior = vertices
        .difference(&boundary_set)
        .copied()
        .collect::<Vec<_>>();
    let n = boundary.len();
    let guides = n * ring_specs.len() + interior.len();
    let count = n * ring_specs.len() + selected.len();
    if !(4..=64).contains(&n)
        || guides > 64
        || count > 64
        || source.vertices.len() + guides > 16384
        || source.faces.len() + count > 4096
    {
        return Err(unsupported(
            "surface inset exceeds 64 guides/output faces or topology budgets",
        ));
    }
    if source
        .faces
        .iter()
        .any(|(id, f)| !selected.contains(id) && f.vertices.iter().any(|v| interior.contains(v)))
    {
        return Err(unsupported(
            "surface inset interior vertex is attached outside its disk",
        ));
    }
    if source
        .edges
        .values()
        .any(|e| internal.contains(&key(e.vertices)) && (e.seam || e.crease != 0.))
    {
        return Err(unsupported(
            "surface inset cannot retire an interior seam or crease",
        ));
    }
    let first = *selected.first().unwrap();
    let parent = &source.faces[&first];
    let has_uv1 = source.game_attributes.uv1.contains_key(&first);
    let has_colors = source.game_attributes.colors.contains_key(&first);
    let mut uv = BTreeMap::new();
    let mut uv1 = BTreeMap::new();
    let mut colors = BTreeMap::new();
    let mut normals = vertices
        .iter()
        .map(|&v| (v, [0.; 3]))
        .collect::<BTreeMap<_, _>>();
    let mut triangles = vec![];
    let mut incidence = BTreeMap::<[VertexId; 2], Vec<usize>>::new();
    let mut min_edge = f64::INFINITY;
    for id in &selected {
        let f = &source.faces[id];
        if f.material != parent.material
            || f.shading != parent.shading
            || has_uv1 != source.game_attributes.uv1.contains_key(id)
            || has_colors != source.game_attributes.colors.contains_key(id)
        {
            return Err(unsupported(
                "surface inset requires uniform material/shading and all-or-none UV1/colors",
            ));
        }
        for (i, &v) in f.vertices.iter().enumerate() {
            if uv
                .insert(v, f.corner_uvs[i])
                .is_some_and(|old| old != f.corner_uvs[i])
                || (has_uv1
                    && uv1
                        .insert(v, source.game_attributes.uv1[id][i])
                        .is_some_and(|old| old != source.game_attributes.uv1[id][i]))
                || (has_colors
                    && colors
                        .insert(v, source.game_attributes.colors[id][i])
                        .is_some_and(|old| old != source.game_attributes.colors[id][i]))
            {
                return Err(unsupported(
                    "surface inset cannot cross a corner-field discontinuity",
                ));
            }
            let d = sub(
                source.vertices[&v],
                source.vertices[&f.vertices[(i + 1) % f.vertices.len()]],
            );
            min_edge = min_edge.min(dot(d, d).sqrt());
        }
        let mut face_normal = [0.; 3];
        for corners in face_triangles(source, f)? {
            let ids = corners.map(|i| f.vertices[i]);
            let xyz = ids.map(|v| source.vertices[&v].map(f64::from));
            let area = cross(diff(xyz[1], xyz[0]), diff(xyz[2], xyz[0]));
            for k in 0..3 {
                face_normal[k] += area[k];
            }
            for j in 0..3 {
                incidence
                    .entry(key([ids[j], ids[(j + 1) % 3]]))
                    .or_default()
                    .push(triangles.len());
            }
            triangles.push(Triangle {
                ids,
                xyz,
                normal: unit(area)?,
            });
        }
        // Equal contribution of the whole face at each corner avoids diagonal bias.
        for v in &f.vertices {
            for (k, value) in face_normal.iter().enumerate() {
                normals.get_mut(v).unwrap()[k] += value;
            }
        }
    }
    for incident in incidence.values() {
        if let [a, b] = incident.as_slice()
            && dot(triangles[*a].normal, triangles[*b].normal) < 0.25
        {
            return Err(unsupported(
                "surface inset local triangle fold exceeds acos(0.25)",
            ));
        }
    }
    for normal in normals.values_mut() {
        *normal = unit(*normal)?;
    }
    let mut feature = min_edge;
    let mut previous_width = 0.;
    let mut previous_depth = 0.;
    for ring in ring_specs {
        let width = f64::from(ring.width);
        let depth = f64::from(ring.depth);
        if !width.is_finite() || width <= previous_width || !depth.is_finite() {
            return Err(invalid(
                "surface inset widths must be positive finite and strictly increasing; depths finite",
            ));
        }
        if width > min_edge * 0.2 || depth.abs() > min_edge * 0.2 {
            return Err(unsupported(
                "surface inset width/depth exceeds 20 percent of shortest source edge",
            ));
        }
        feature = feature.min(width - previous_width);
        if depth != previous_depth {
            feature = feature.min((depth - previous_depth).abs());
        }
        previous_width = width;
        previous_depth = depth;
    }
    let mut mesh = source.clone();
    for id in &selected {
        mesh.faces.remove(id);
        mesh.game_attributes.uv1.remove(id);
        mesh.game_attributes.colors.remove(id);
    }
    for v in &interior {
        mesh.vertices.remove(v);
    }
    let mut precise = BTreeMap::new();
    let mut rings = vec![boundary.clone()];
    for ring in ring_specs {
        let mut ids = vec![];
        for boundary in &boundaries {
            let n = boundary.len();
            for (i, &v) in boundary.iter().enumerate() {
                let p = source.vertices[&v].map(f64::from);
                let normal = normals[&v];
                let incoming = tangent(
                    diff(
                        p,
                        source.vertices[&boundary[(i + n - 1) % n]].map(f64::from),
                    ),
                    normal,
                )?;
                let outgoing = tangent(
                    diff(source.vertices[&boundary[(i + 1) % n]].map(f64::from), p),
                    normal,
                )?;
                let a = cross(normal, incoming);
                let b = cross(normal, outgoing);
                let denominator = 1. + dot(a, b);
                if denominator <= 1. / 32. {
                    return Err(unsupported(
                        "surface inset tangent miter exceeds eight widths",
                    ));
                }
                let shift =
                    std::array::from_fn(|k| (a[k] + b[k]) * f64::from(ring.width) / denominator);
                let hit = sample(&triangles, &incidence, v, p, shift, min_edge)?;
                let hit_normal = unit(std::array::from_fn(|k| {
                    (0..3)
                        .map(|j| normals[&hit.ids[j]][k] * hit.weights[j])
                        .sum()
                }))?;
                let exact =
                    std::array::from_fn(|k| hit.point[k] + hit_normal[k] * f64::from(ring.depth));
                let id = add_vertex(&mut mesh, represent(exact, feature, v, "source")?)?;
                precise.insert(id, exact);
                uv.insert(id, interpolate(&uv, &hit)?);
                if has_uv1 {
                    uv1.insert(id, interpolate(&uv1, &hit)?);
                }
                if has_colors {
                    colors.insert(id, interpolate(&colors, &hit)?);
                }
                ids.push(id);
            }
        }
        rings.push(ids);
    }
    let mut cap_map = boundary
        .iter()
        .copied()
        .zip(rings.last().unwrap().iter().copied())
        .collect::<BTreeMap<_, _>>();
    for &v in &interior {
        let p = source.vertices[&v];
        let exact = std::array::from_fn(|k| {
            f64::from(p[k]) + normals[&v][k] * f64::from(ring_specs.last().unwrap().depth)
        });
        let id = add_vertex(&mut mesh, represent(exact, feature, v, "source")?)?;
        precise.insert(id, exact);
        cap_map.insert(v, id);
        uv.insert(id, uv[&v]);
        if has_uv1 {
            uv1.insert(id, uv1[&v]);
        }
        if has_colors {
            colors.insert(id, colors[&v]);
        }
    }
    let mut new_faces = vec![];
    let mut cap_diagonals = vec![];
    let mut expected = vec![];
    for pair in rings.windows(2) {
        let mut offset = 0;
        for boundary_ring in &boundaries {
            for i in 0..boundary_ring.len() {
                let a = offset + i;
                let b = offset + (i + 1) % boundary_ring.len();
                new_faces.push(vec![pair[0][a], pair[0][b], pair[1][b], pair[1][a]]);
                cap_diagonals.push(None);
                expected.push(unit(std::array::from_fn(|k| {
                    normals[&boundary[a]][k] + normals[&boundary[b]][k]
                }))?);
            }
            offset += boundary_ring.len();
        }
    }
    for id in &selected {
        let f = &source.faces[id];
        new_faces.push(f.vertices.iter().map(|v| cap_map[v]).collect());
        cap_diagonals.push(f.quad_diagonal);
        let mut normal = [0.; 3];
        for t in face_triangles(source, f)? {
            let p = t.map(|i| source.vertices[&f.vertices[i]].map(f64::from));
            let a = cross(diff(p[1], p[0]), diff(p[2], p[0]));
            for k in 0..3 {
                normal[k] += a[k];
            }
        }
        expected.push(unit(normal)?);
    }
    if perforated.is_none() {
        quad_junction::disk(&new_faces, Some(&boundary))?;
    }
    let mut added = vec![];
    for ((q, normal), cap_diagonal) in new_faces.into_iter().zip(expected).zip(cap_diagonals) {
        let id = add_face(
            &mut mesh,
            q.clone(),
            q.iter().map(|v| uv[v]).collect(),
            parent.material,
        )?;
        mesh.faces.get_mut(&id).unwrap().shading = parent.shading;
        let mut accepted = false;
        // Authored cap diagonals define the source surface. Only new bands and
        // ordinary unmarked quad caps retain the historical diagonal search.
        let diagonals = if q.len() == 3 {
            vec![None]
        } else if let Some(diagonal) = cap_diagonal {
            vec![Some(diagonal)]
        } else {
            vec![Some(QuadDiagonal::ZeroTwo), Some(QuadDiagonal::OneThree)]
        };
        for diagonal in diagonals {
            mesh.faces.get_mut(&id).unwrap().quad_diagonal = diagonal;
            let Ok(indices) = face_triangles(&mesh, &mesh.faces[&id]) else {
                continue;
            };
            let mut valid = true;
            let mut candidate_feature = feature;
            let mut ideal_normals = Vec::with_capacity(2);
            for t in indices {
                let ids = t.map(|i| q[i]);
                let ideal = ids.map(|v| {
                    precise
                        .get(&v)
                        .copied()
                        .unwrap_or_else(|| source.vertices[&v].map(f64::from))
                });
                let represented = ids.map(|v| mesh.vertices[&v].map(f64::from));
                let ni = cross(diff(ideal[1], ideal[0]), diff(ideal[2], ideal[0]));
                ideal_normals.push(ni);
                let nr = cross(
                    diff(represented[1], represented[0]),
                    diff(represented[2], represented[0]),
                );
                if dot(ni, normal) <= dot(ni, ni).sqrt() * 1e-6 || dot(ni, nr) <= 0. {
                    valid = false;
                    break;
                }
                for k in 0..3 {
                    let d = diff(ideal[(k + 1) % 3], ideal[k]);
                    candidate_feature =
                        candidate_feature.min(dot(ni, ni).sqrt() / dot(d, d).sqrt());
                }
            }
            if valid {
                match ideal_normals.as_slice() {
                    [_] if q.len() == 3 => {}
                    [a, b] if q.len() == 4 => {
                        valid = dot(*a, *b) > 1e-6 * (dot(*a, *a) * dot(*b, *b)).sqrt();
                    }
                    _ => return Err(unsupported("surface inset face triangle count mismatch")),
                }
            }
            if valid {
                feature = candidate_feature;
                accepted = true;
                break;
            }
        }
        if !accepted {
            return Err(unsupported(
                "surface inset reverses or collapses a local cap/band triangle",
            ));
        }
        if has_uv1 {
            mesh.game_attributes
                .uv1
                .insert(id, q.iter().map(|v| uv1[v]).collect());
        }
        if has_colors {
            mesh.game_attributes
                .colors
                .insert(id, q.iter().map(|v| colors[v]).collect());
        }
        added.push(id);
    }
    if let Some((holes, direction)) = perforated {
        perforated_region_extrude::region(&mesh, &added, holes, direction, "perforated inset")?;
        perforated_surface_inset::audit_projection(&mesh, &precise, &added, direction)?;
    }
    for (&v, &p) in &precise {
        let represented = represent(p, feature, v, "candidate")?;
        if represented != mesh.vertices[&v] {
            return Err(unsupported("surface inset inconsistent represented target"));
        }
    }
    boundary_resample::audit(&mesh, &precise, &added)?;
    rebuild_edges(&mut mesh)?;
    // Check both original f64 targets and the actual represented publication.
    spatial::reject_intersections_with_positions(&mesh, &precise)?;
    let band_count = n * ring_specs.len();
    let mut roles = BTreeMap::from([
        ("faces".into(), added.clone()),
        ("cap".into(), added[band_count..].to_vec()),
        ("band".into(), added[..band_count].to_vec()),
    ]);
    for (i, ids) in added[..band_count].chunks(n).enumerate() {
        roles.insert(format!("band_{}", i + 1), ids.to_vec());
    }
    if let Some((holes, _)) = perforated {
        let mut offset = 0;
        for (cycle, boundary_ring) in boundaries.iter().enumerate() {
            let band = (0..ring_specs.len())
                .flat_map(|level| {
                    added[level * n + offset..level * n + offset + boundary_ring.len()]
                        .iter()
                        .copied()
                })
                .collect();
            let name = if cycle == 0 {
                "outer_bands".into()
            } else {
                format!("hole_bands.{}", holes[cycle - 1].name)
            };
            roles.insert(name, band);
            offset += boundary_ring.len();
        }
        roles.insert(
            "untouched".into(),
            source
                .faces
                .keys()
                .filter(|id| !selected.contains(id))
                .copied()
                .collect(),
        );
    }
    let parents = selected.iter().copied().collect::<Vec<_>>();
    let provenance = added.iter().map(|&id| (id, parents.clone())).collect();
    let mut plan = detail_plan::finish(source, mesh, roles, provenance)?;
    let mut all_pairs = BTreeSet::new();
    for (i, ring) in rings.iter().enumerate() {
        let mut pairs = BTreeSet::new();
        let mut offset = 0;
        for (cycle, boundary_ring) in boundaries.iter().enumerate() {
            let points = &ring[offset..offset + boundary_ring.len()];
            let cycle_pairs = (0..points.len())
                .map(|j| key([points[j], points[(j + 1) % points.len()]]))
                .collect::<BTreeSet<_>>();
            pairs.extend(&cycle_pairs);
            if let Some((holes, _)) = perforated {
                let name = if cycle == 0 {
                    "outer".into()
                } else {
                    format!("holes.{}", holes[cycle - 1].name)
                };
                boundary_extrude::install_edge_role(
                    &mut plan,
                    &format!("loop_{i}.{name}"),
                    &cycle_pairs,
                );
                plan.vertex_roles
                    .insert(format!("loop_{i}.{name}"), points.to_vec());
            }
            offset += boundary_ring.len();
        }
        all_pairs.extend(&pairs);
        boundary_extrude::install_edge_role(&mut plan, &format!("loop_{i}"), &pairs);
        plan.vertex_roles.insert(format!("loop_{i}"), ring.clone());
        if i == 0 || i == ring_specs.len() {
            let name = if i == 0 { "outer" } else { "inner" };
            boundary_extrude::install_edge_role(&mut plan, name, &pairs);
            plan.vertex_roles.insert(name.into(), ring.clone());
        }
    }
    boundary_extrude::install_edge_role(&mut plan, "loops", &all_pairs);
    if perforated.is_some() {
        plan.literal_positions = true;
    }
    Ok(plan)
}
