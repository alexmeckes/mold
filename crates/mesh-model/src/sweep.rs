//! Bounded open and closed-path sweeps. Frames/connectivity are planned on the host;
//! affine position recipes are evaluated by the GPU executor.
use super::*;
pub(crate) struct SweepOutput {
    pub roles: BTreeMap<String, Vec<FaceId>>,
    pub edge_attributes: BTreeMap<[VertexId; 2], (bool, f32)>,
}
fn unit(v: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let n = dot(v, v).sqrt();
    if !n.is_finite() || n <= 1e-20 {
        return Err(unsupported(
            "sweep direction is zero or numerically ambiguous",
        ));
    }
    Ok(v.map(|x| x / n))
}
fn rotate(v: [f64; 3], axis: [f64; 3], sin: f64, cos: f64) -> [f64; 3] {
    let c = cross(axis, v);
    std::array::from_fn(|i| v[i] * cos + c[i] * sin + axis[i] * dot(axis, v) * (1. - cos))
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply(
    source: &PolyMesh,
    out: &mut PolyMesh,
    face: FaceId,
    path: &[[f32; 3]],
    up: [f32; 3],
    twist: f32,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<SweepOutput, ModelError> {
    apply_impl(
        source, out, face, path, up, twist, false, recipes, provenance,
    )
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_closed(
    source: &PolyMesh,
    out: &mut PolyMesh,
    face: FaceId,
    path: &[[f32; 3]],
    up: [f32; 3],
    twist: f32,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<SweepOutput, ModelError> {
    if path.len() < 3 || twist % 360. != 0. {
        return Err(unsupported(
            "closed sweep requires at least three distinct path points and integral full-turn twist",
        ));
    }
    apply_impl(
        source, out, face, path, up, twist, true, recipes, provenance,
    )
}
#[allow(clippy::too_many_arguments)]
fn apply_impl(
    source: &PolyMesh,
    out: &mut PolyMesh,
    face: FaceId,
    path: &[[f32; 3]],
    up: [f32; 3],
    twist: f32,
    closed: bool,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<SweepOutput, ModelError> {
    if !(2..=64).contains(&path.len())
        || path.iter().flatten().chain(&up).any(|x| !x.is_finite())
        || !twist.is_finite()
        || twist.abs() > 3600.
    {
        return Err(invalid(
            "sweep requires 2..64 finite path points, finite up, and twist within +/-3600 degrees",
        ));
    }
    if path.first() == path.last() {
        return Err(unsupported(if closed {
            "closed sweep uses an implicit closing edge; do not repeat the first point"
        } else {
            "sweep supports open paths only"
        }));
    }
    if closed && path.iter().enumerate().any(|(i, p)| path[..i].contains(p)) {
        return Err(unsupported("closed sweep path points must be distinct"));
    }
    let sf = source
        .faces
        .get(&face)
        .ok_or_else(|| invalid("missing sweep profile"))?;
    if closed && sf.quad_diagonal.is_some() {
        return Err(unsupported(
            "closed sweep requires an ordinary planar profile",
        ));
    }
    let selected = sf.vertices.iter().copied().collect::<BTreeSet<_>>();
    if source
        .faces
        .iter()
        .any(|(&id, f)| id != face && f.vertices.iter().any(|v| selected.contains(v)))
    {
        return Err(unsupported("sweep requires an isolated profile face"));
    }
    if sf.vertices.iter().any(|v| source.vertices[v][2] != 0.) {
        return Err(unsupported("sweep profile must be in XY at z=0"));
    }
    let ranges = sf.ring_ranges()?;
    let outer = &sf.vertices[ranges[0].clone()];
    let base = source.vertices[&outer[0]];
    let normal = outer[1..]
        .windows(2)
        .map(|p| {
            cross(
                sub(source.vertices[&p[0]], base),
                sub(source.vertices[&p[1]], base),
            )[2]
        })
        .sum::<f64>();
    let positive = normal > 0.;
    let intervals = if closed { path.len() } else { path.len() - 1 };
    let vectors = (0..intervals)
        .map(|i| sub(path[(i + 1) % path.len()], path[i]))
        .collect::<Vec<_>>();
    let lengths = vectors
        .iter()
        .map(|v| dot(*v, *v).sqrt())
        .collect::<Vec<_>>();
    let directions = vectors
        .into_iter()
        .map(unit)
        .collect::<Result<Vec<_>, _>>()?;
    let mut tangents = vec![];
    for i in 0..path.len() {
        if !closed && i == 0 {
            tangents.push(directions[0]);
            continue;
        }
        if !closed && i == path.len() - 1 {
            tangents.push(*directions.last().unwrap());
            continue;
        }
        let a = directions[(i + directions.len() - 1) % directions.len()];
        let b = directions[i];
        if dot(a, b) <= -0.999 {
            return Err(unsupported("sweep path has a sharp reversal"));
        }
        tangents.push(unit(std::array::from_fn(|k| a[k] + b[k]))?);
    }
    let up = up.map(f64::from);
    let projected = std::array::from_fn(|i| up[i] - dot(up, tangents[0]) * tangents[0][i]);
    if dot(projected, projected) <= dot(up, up) * 1e-12 {
        return Err(unsupported(
            "sweep initial_up is parallel or ambiguous to path",
        ));
    }
    let mut y = unit(projected)?;
    let total = lengths.iter().sum::<f64>();
    if lengths
        .iter()
        .any(|length| f64::from(twist.abs()) * length / total > 90.)
    {
        return Err(unsupported(
            "sweep twist exceeds 90 degrees per path interval; supply more path points",
        ));
    }
    let initial_y = y;
    let mut distance = 0.;
    let mut frames = vec![];
    for k in 0..path.len() {
        if k > 0 {
            let axis = cross(tangents[k - 1], tangents[k]);
            let sin = dot(axis, axis).sqrt();
            let cos = dot(tangents[k - 1], tangents[k]).clamp(-1., 1.);
            if sin > 1e-14 {
                y = rotate(y, axis.map(|x| x / sin), sin, cos);
            }
            y = unit(std::array::from_fn(|i| {
                y[i] - dot(y, tangents[k]) * tangents[k][i]
            }))?;
            distance += lengths[k - 1];
        }
        let angle = f64::from(twist).to_radians() * distance / total;
        let twisted = rotate(y, tangents[k], angle.sin(), angle.cos());
        let x = unit(cross(twisted, tangents[k]))?;
        frames.push((x, twisted));
    }
    if closed {
        // Parallel transport the untwisted final frame back to the first tangent,
        // then distribute holonomy correction by arc length. End ring is shared.
        let last = *tangents.last().unwrap();
        let first = tangents[0];
        let axis = cross(last, first);
        let sin = dot(axis, axis).sqrt();
        let cos = dot(last, first).clamp(-1., 1.);
        if cos < -0.999 {
            return Err(unsupported(
                "closed sweep seam has ambiguous frame transport",
            ));
        }
        let returned = if sin > 1e-14 {
            rotate(y, axis.map(|x| x / sin), sin, cos)
        } else {
            y
        };
        let correction = dot(first, cross(returned, initial_y)).atan2(dot(returned, initial_y));
        let mut distance = 0.;
        for k in 0..frames.len() {
            if k > 0 {
                distance += lengths[k - 1];
            }
            let yy = rotate(
                frames[k].1,
                tangents[k],
                (correction * distance / total).sin(),
                (correction * distance / total).cos(),
            );
            frames[k] = (unit(cross(yy, tangents[k]))?, yy);
        }
        if lengths.iter().any(|d| {
            (f64::from(twist).to_radians() + correction).abs() * d / total
                > std::f64::consts::FRAC_PI_2
        }) {
            return Err(unsupported(
                "closed sweep corrected twist exceeds 90 degrees per interval",
            ));
        }
    }
    let corners = sf.vertices.len();
    let new_vertices = corners * (path.len() - 1);
    let side_faces = 2 * corners * intervals;
    if source.vertices.len() + new_vertices > 100_000
        || source.faces.len() - 1 + side_faces + 2 > 100_000
    {
        return Err(unsupported("sweep exceeds vertex/face budget"));
    }
    let existing = source
        .faces
        .iter()
        .filter(|(id, _)| **id != face)
        .try_fold(0usize, |n, (_, f)| {
            Ok::<_, ModelError>(n + face_triangles(source, f)?.len())
        })?;
    if existing + side_faces + 2 * face_triangles(source, sf)?.len() > spatial::MAX_TRIANGLES {
        return Err(unsupported("sweep exceeds derived triangle budget"));
    }
    source
        .next_id
        .checked_add((new_vertices + side_faces + 2 + side_faces * 3 + 2 * corners) as u64)
        .ok_or_else(|| invalid("sweep ID capacity exhausted"))?;
    let extent = sf
        .vertices
        .iter()
        .map(|v| {
            let delta = sub(source.vertices[v], base);
            dot(delta, delta).sqrt()
        })
        .fold(0., f64::max)
        .max(1e-20);
    // Bound the f64 audit's own coordinate cancellation relative to the
    // cross-section, rather than letting a long path relax geometry accuracy.
    if path
        .iter()
        .flatten()
        .chain(sf.vertices.iter().flat_map(|id| &source.vertices[id]))
        .any(|x| f64::from(*x).abs() > extent * 1e8)
    {
        return Err(unsupported(
            "sweep coordinates exceed profile-relative numerical audit range 1e8",
        ));
    }
    // Check the actual f32 affine arithmetic before allocating geometry.
    let mut matrices = vec![];
    for (k, (x, y)) in frames.iter().enumerate() {
        let matrix = std::array::from_fn::<_, 3, _>(|i| [x[i] as f32, y[i] as f32, 0.]);
        for id in &sf.vertices {
            let p = source.vertices[id];
            for i in 0..3 {
                let expected =
                    f64::from(path[k][i]) + x[i] * f64::from(p[0]) + y[i] * f64::from(p[1]);
                let actual = (matrix[i][0] * p[0] + matrix[i][1] * p[1]) + path[k][i];
                if !actual.is_finite() || (f64::from(actual) - expected).abs() > extent * 2e-6 {
                    return Err(unsupported(
                        "sweep f32 affine position exceeds relative extent error bound 2e-6",
                    ));
                }
            }
        }
        matrices.push(matrix);
    }
    let mut mapped = vec![];
    for (k, matrix) in matrices.into_iter().enumerate() {
        let mut ring = vec![];
        for id in &sf.vertices {
            let target = if k == 0 {
                *id
            } else {
                add_vertex(out, [0.; 3])?
            };
            let mut recipe = copy_recipe(*id);
            recipe.vertex = target;
            recipe.matrix = matrix;
            recipe.offset = path[k];
            recipes.insert(target, recipe);
            ring.push(target);
        }
        mapped.push(ring);
    }
    out.faces.remove(&face);
    let mut roles = BTreeMap::new();
    let mut all = vec![];
    for (k, reverse, name) in [
        (0, positive, "start_cap"),
        (path.len() - 1, !positive, "end_cap"),
    ]
    .into_iter()
    .filter(|_| !closed)
    {
        let id = FaceId(alloc(out)?);
        let mut cap = sf.clone();
        cap.vertices = mapped[k].clone();
        if reverse {
            for range in &ranges {
                cap.vertices[range.clone()].reverse();
                cap.corner_uvs[range.clone()].reverse();
            }
        }
        out.faces.insert(id, cap);
        provenance.insert(id, vec![face]);
        roles.insert(name.into(), vec![id]);
        all.push(id);
    }
    let mut outer_walls = vec![];
    let mut holes = vec![];
    let mut attributes = BTreeMap::new();
    for (ring_index, range) in ranges.iter().enumerate() {
        let mut walls = vec![];
        for i in range.clone() {
            let j = if i + 1 == range.end {
                range.start
            } else {
                i + 1
            };
            let source_edge = source
                .edges
                .values()
                .find(|e| key(e.vertices) == key([sf.vertices[i], sf.vertices[j]]))
                .unwrap();
            for ring in &mapped {
                attributes.insert(
                    key([ring[i], ring[j]]),
                    (source_edge.seam, source_edge.crease),
                );
            }
            let mut edge_faces = vec![];
            let mut distance = 0.;
            for k in 0..intervals {
                let u0 = (distance / total) as f32;
                distance += lengths[k];
                let u1 = (distance / total) as f32;
                let ids = [
                    mapped[k][i],
                    mapped[k][j],
                    mapped[(k + 1) % mapped.len()][j],
                    mapped[(k + 1) % mapped.len()][i],
                ];
                let uv = [[0., u0], [1., u0], [1., u1], [0., u1]];
                // Choose the geometric diagonal in canonical +Z profile
                // orientation. Reversing the source ring must only reverse
                // normals, not choose a different nonplanar panel surface.
                let triangles = if positive {
                    [[0, 1, 2], [0, 2, 3]]
                } else {
                    [[0, 1, 3], [1, 2, 3]]
                };
                for tri in triangles {
                    let mut vertices = tri.map(|n| ids[n]).to_vec();
                    let mut uvs = tri.map(|n| uv[n]).to_vec();
                    if !positive {
                        vertices.reverse();
                        uvs.reverse();
                    }
                    let id = add_face(out, vertices, uvs, sf.material)?;
                    provenance.insert(id, vec![face]);
                    edge_faces.push(id);
                    walls.push(id);
                    all.push(id);
                }
            }
            roles.insert(format!("surfaces.edge_{i}"), edge_faces);
        }
        if ring_index == 0 {
            outer_walls = walls;
        } else {
            holes.extend(&walls);
            roles.insert(
                format!("hole_walls.{}", sf.hole_names[ring_index - 1]),
                walls,
            );
        }
    }
    let mut charts = BTreeMap::new();
    for id in &all {
        let f = &out.faces[id];
        for (i, j) in f.boundary_corner_pairs()? {
            let pair = [f.vertices[i], f.vertices[j]];
            let uv = if pair[0] < pair[1] {
                [f.corner_uvs[i], f.corner_uvs[j]]
            } else {
                [f.corner_uvs[j], f.corner_uvs[i]]
            };
            let edge = key(pair);
            if let Some(old) = charts.insert(edge, uv)
                && old != uv
            {
                attributes.entry(edge).or_insert((false, 0.)).0 = true;
            }
        }
    }
    roles.insert("outer_walls".into(), outer_walls);
    roles.insert("hole_walls".into(), holes);
    roles.insert("faces".into(), all);
    Ok(SweepOutput {
        roles,
        edge_attributes: attributes,
    })
}
