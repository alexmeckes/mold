use super::*;
use crate::dimensional_profile_junction::Params;
fn build_core(
    source: &PreciseMeshV1,
    original_source: &PreciseMeshV1,
    faces: &[FaceId],
    params: &Params,
) -> Result<PreciseOperationPlanV1, ModelError> {
    source_budget(source)?;
    let selected = select_faces(source, faces)?;
    if selected.len() != faces.len() {
        return Err(invalid("profile junction source faces must be distinct"));
    }
    let original = selected
        .iter()
        .map(|id| {
            let f = &source.faces[id];
            if f.vertices.len() != 4 || !f.hole_starts.is_empty() {
                return Err(unsupported(
                    "profile junction requires source quads without holes",
                ));
            }
            Ok(f.vertices.clone())
        })
        .collect::<Result<Vec<_>, ModelError>>()?;
    let (mut boundary, _) = quad_junction::disk(&original, None)?;
    let unique_anchor = |ids: &[VertexId], anchor: [f64; 3]| -> Result<VertexId, ModelError> {
        let mut ranked = ids
            .iter()
            .map(|&v| {
                let d = std::array::from_fn(|k| source.vertices[&v][k] - anchor[k]);
                (dot(d, d), v)
            })
            .collect::<Vec<_>>();
        ranked.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        if ranked
            .iter()
            .filter(|(d, _)| *d <= params.anchor_tolerance.powi(2))
            .count()
            != 1
        {
            return Err(invalid(
                "profile junction anchors must match exactly one source vertex within tolerance",
            ));
        }
        Ok(ranked[0].1)
    };
    let anchor = unique_anchor(&boundary, params.boundary_anchor)?;
    let start = boundary.iter().position(|v| *v == anchor).unwrap();
    boundary.rotate_left(start);
    let bset = boundary.iter().copied().collect::<BTreeSet<_>>();
    let all = original.iter().flatten().copied().collect::<BTreeSet<_>>();
    let interior = all.difference(&bset).copied().collect::<Vec<_>>();
    let interior_set = interior.iter().copied().collect::<BTreeSet<_>>();
    if source.faces.iter().any(|(id, face)| {
        !selected.contains(id) && face.vertices.iter().any(|v| interior_set.contains(v))
    }) {
        return Err(unsupported(
            "dimensional junction selected interior vertices require complete source face fans",
        ));
    }
    let center = unique_anchor(&interior, params.center_anchor)?;
    let mut star = original
        .iter()
        .filter(|q| q.contains(&center))
        .map(|q| {
            let mut q = q.clone();
            let i = q.iter().position(|v| *v == center).unwrap();
            q.rotate_left(i);
            q
        })
        .collect::<Vec<_>>();
    let spokes = star.len();
    if !(6..=16).contains(&spokes) || spokes % 2 != 0 {
        return Err(unsupported(
            "profile junction requires a complete even six-to-sixteen-quad interior star",
        ));
    }
    // Anchor ordering in topology, independent of face input ordering.
    let radial = unique_anchor(
        &star.iter().map(|q| q[1]).collect::<Vec<_>>(),
        params.radial_anchor,
    )?;
    let initial = star.iter().position(|q| q[1] == radial).unwrap();
    let mut ordered = vec![star.remove(initial)];
    while !star.is_empty() {
        let next = star
            .iter()
            .position(|q| q[1] == ordered.last().unwrap()[3])
            .ok_or_else(|| unsupported("profile junction star must form one oriented fan"))?;
        ordered.push(star.remove(next));
    }
    if ordered.last().unwrap()[3] != ordered[0][1] {
        return Err(unsupported("profile junction star must close"));
    }
    // One complete edge-adjacent collar around the central star. This small
    // core alone is replaced; the selected full-profile disk has its own cap.
    let star_pairs = ordered
        .iter()
        .flat_map(|q| (0..4).map(move |i| key([q[i], q[(i + 1) % 4]])))
        .collect::<BTreeSet<_>>();
    let core_faces = interior_core_faces(source, &selected, center, &star_pairs, &bset);
    if core_faces.len() > 64 {
        return Err(unsupported(
            "profile junction generated core exceeds 64 faces",
        ));
    }
    let core_original = core_faces
        .iter()
        .map(|id| source.faces[id].vertices.clone())
        .collect::<Vec<_>>();
    let (mut core_boundary, _) = quad_junction::disk(&core_original, None)?;
    if spokes > 10 {
        let origin = source.vertices[&center];
        let direction = std::array::from_fn(|k| source.vertices[&radial][k] - origin[k]);
        let alignment = |v: VertexId| {
            let d = std::array::from_fn(|k| source.vertices[&v][k] - origin[k]);
            dot(d, direction) / dot(d, d).sqrt()
        };
        let start = core_boundary
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| alignment(**a).total_cmp(&alignment(**b)).then(b.cmp(a)))
            .unwrap()
            .0;
        let start = (start + params.phase as usize) % core_boundary.len();
        core_boundary.rotate_left(start);
    }
    let core_boundary_set = core_boundary.iter().copied().collect::<BTreeSet<_>>();
    let core_all = core_original
        .iter()
        .flatten()
        .copied()
        .collect::<BTreeSet<_>>();
    let core_interior = core_all
        .difference(&core_boundary_set)
        .copied()
        .collect::<Vec<_>>();
    if !core_interior.contains(&center) || !core_boundary_set.is_disjoint(&bset) {
        return Err(unsupported(
            "profile junction requires a complete interior core and surrounding full-profile collar",
        ));
    }
    let mut quads = core_original
        .iter()
        .filter(|q| !q.contains(&center))
        .cloned()
        .collect::<Vec<_>>();
    for i in (params.phase as usize..spokes + params.phase as usize).step_by(2) {
        let a = &ordered[i % spokes];
        let b = &ordered[(i + 1) % spokes];
        // Remove center--a[3], replacing it by a[1]--b[2].
        quads.push(vec![a[1], a[2], a[3], b[2]]);
        quads.push(vec![a[1], b[2], b[3], center]);
    }
    let ids = core_boundary
        .iter()
        .chain(&core_interior)
        .copied()
        .collect::<Vec<_>>();
    let indices = ids
        .iter()
        .enumerate()
        .map(|(i, &v)| (v, i as u32))
        .collect::<BTreeMap<_, _>>();
    let topology = quad_junction::QuadJunctionTopology::Authored {
        quads: quads
            .iter()
            .map(|q| std::array::from_fn(|k| indices[&q[k]]))
            .collect(),
    };
    let mut claimed = BTreeSet::new();
    let mut sections = vec![];
    for incoming in &params.incoming {
        let start = incoming.boundary_start as usize;
        let count = incoming.boundary_count as usize;
        if start >= boundary.len() || count < 5 || count > boundary.len() {
            return Err(invalid(
                "profile junction incoming sections require at least five consecutive boundary vertices",
            ));
        }
        let section = (0..count)
            .map(|i| boundary[(start + i) % boundary.len()])
            .collect::<Vec<_>>();
        if section.iter().any(|v| !claimed.insert(*v)) {
            return Err(invalid(
                "profile junction incoming sections must be disjoint",
            ));
        }
        sections.push(section);
    }
    let mut points = ids.iter().map(|v| source.vertices[v]).collect::<Vec<_>>();
    let n = core_boundary.len();
    let scale = (0..n)
        .map(|i| {
            let d = std::array::from_fn(|k| points[i][k] - points[(i + 1) % n][k]);
            dot(d, d).sqrt()
        })
        .fold(f64::INFINITY, f64::min);
    if !scale.is_finite() || scale <= 0. {
        return Err(invalid("profile junction core has invalid scale"));
    }
    // Source area frame: rigid transforms and source winding determine the
    // chart, never a fixed world axis. Corrections remain tangent to this frame.
    let mut normal = [0.; 3];
    for q in &core_original {
        for i in 0..4 {
            let origin = source.vertices[&center];
            let a = std::array::from_fn(|k| source.vertices[&q[i]][k] - origin[k]);
            let b = std::array::from_fn(|k| source.vertices[&q[(i + 1) % 4]][k] - origin[k]);
            let cross = cross(a, b);
            for k in 0..3 {
                normal[k] += cross[k];
            }
        }
    }
    let length = dot(normal, normal).sqrt();
    if !length.is_finite() || length <= 0. {
        return Err(unsupported(
            "profile junction core requires a resolvable area frame",
        ));
    }
    let normal = normal.map(|v| v / length);
    let local_quads = quads
        .iter()
        .map(|q| std::array::from_fn::<_, 4, _>(|k| indices[&q[k]] as usize))
        .collect::<Vec<_>>();
    // A scale-only area target can leave an oblique thin core unresolved at
    // its world-coordinate f32 spacing. Increase (never relax) that target so
    // the existing precision audit has room to represent distinct corners.
    let magnitude = points.iter().flatten().map(|x| x.abs()).fold(0., f64::max);
    let longest = local_quads
        .iter()
        .flat_map(|q| (0..4).map(move |i| [q[i], q[(i + 1) % 4]]))
        .map(|[a, b]| {
            let d = std::array::from_fn(|k| points[a][k] - points[b][k]);
            dot(d, d).sqrt()
        })
        .fold(0., f64::max);
    let margin = (0.01 * scale * scale).max(magnitude * f64::from(f32::EPSILON) * longest * 64.);
    let deficit = |p: &[[f64; 3]]| {
        local_quads
            .iter()
            .flat_map(|q| (0..4).map(move |i| [q[(i + 3) % 4], q[i], q[(i + 1) % 4]]))
            .map(|[a, b, c]| {
                let ab = std::array::from_fn(|k| p[b][k] - p[a][k]);
                let bc = std::array::from_fn(|k| p[c][k] - p[b][k]);
                (margin - dot(cross(ab, bc), normal)).max(0.) / (scale * scale)
            })
            .fold(0., f64::max)
    };
    let mut converged = spokes > 10;
    for _ in 0..if spokes <= 10 { params.iterations } else { 0 } {
        for q in &local_quads {
            for i in 0..4 {
                let abc = [q[(i + 3) % 4], q[i], q[(i + 1) % 4]];
                let [a, b, c] = abc.map(|j| points[j]);
                let ab = std::array::from_fn(|k| b[k] - a[k]);
                let bc = std::array::from_fn(|k| c[k] - b[k]);
                let area = dot(cross(ab, bc), normal);
                if area >= margin {
                    continue;
                }
                let gradients = [
                    cross(std::array::from_fn(|k| b[k] - c[k]), normal),
                    cross(std::array::from_fn(|k| c[k] - a[k]), normal),
                    cross(std::array::from_fn(|k| a[k] - b[k]), normal),
                ];
                let denom = abc
                    .iter()
                    .zip(&gradients)
                    .filter(|(j, _)| **j >= n)
                    .map(|(_, g)| dot(*g, *g))
                    .sum::<f64>();
                if !denom.is_finite() || denom <= 0. {
                    continue;
                }
                for (&j, g) in abc.iter().zip(gradients) {
                    if j >= n {
                        for (k, value) in g.iter().enumerate() {
                            points[j][k] += 0.8 * (margin - area) / denom * value;
                        }
                    }
                }
            }
        }
        if deficit(&points) <= params.tolerance * 0.25 {
            converged = true;
            break;
        }
    }
    if !converged {
        return Err(unsupported(
            "profile junction convex corner solve did not converge",
        ));
    }
    for (i, point) in points[n..].iter().enumerate() {
        let old = original_source.vertices[&core_interior[i]];
        let d = std::array::from_fn(|k| point[k] - old[k]);
        if !dot(d, d).is_finite() || dot(d, d).sqrt() > params.max_motion {
            return Err(unsupported(
                "profile junction ideal core exceeds max_motion",
            ));
        }
    }
    let precise = points[n..].to_vec();
    let guides = precise
        .iter()
        .map(|&p| represented(p, scale))
        .collect::<Result<Vec<_>, _>>()?;
    for (i, p) in guides.iter().enumerate() {
        points[n + i] = *p;
        let old = original_source.vertices[&core_interior[i]];
        let d = std::array::from_fn(|k| points[n + i][k] - old[k]);
        if dot(d, d).sqrt() > params.max_motion {
            return Err(unsupported("profile junction core exceeds max_motion"));
        }
    }
    if spokes <= 10 && deficit(&points) > params.tolerance {
        return Err(unsupported(
            "profile junction represented core fails residual tolerance",
        ));
    }
    let mut plan = replace_core(
        source,
        params,
        Recipe {
            faces: core_faces.clone(),
            boundary: core_boundary.clone(),
            spokes,
            guides,
            precise,
            topology,
        },
    )
    .map_err(|e| context(e, "core generation"))?;
    if spokes <= 10 {
        let all = core_boundary
            .iter()
            .chain(plan.vertex_roles["interior"].iter())
            .copied()
            .collect::<Vec<_>>();
        plan.geometry_checks
            .push(PreciseGeometryCheckV1::CornerDeficit {
                quads: local_quads.iter().map(|q| q.map(|i| all[i])).collect(),
                normal,
                margin,
                scale,
                tolerance: params.tolerance,
            });
    }
    let core = plan.output_roles["patch"].clone();
    let core_set = core_faces.iter().copied().collect::<BTreeSet<_>>();
    let mut full = selected
        .iter()
        .filter(|id| !core_set.contains(id))
        .copied()
        .collect::<Vec<_>>();
    full.extend(&core);
    plan.output_roles.insert("core".into(), core);
    plan.output_roles.insert("faces".into(), full.clone());
    plan.output_roles.insert("patch".into(), full);
    if let Some(edges) = plan.edge_roles.remove("boundary") {
        plan.edge_roles.insert("core_boundary".into(), edges);
    }
    let pairs = (0..boundary.len())
        .map(|i| key([boundary[i], boundary[(i + 1) % boundary.len()]]))
        .collect::<BTreeSet<_>>();
    install_edge_role(&mut plan, "boundary", &pairs);
    plan.vertex_roles.insert(
        "core_boundary".into(),
        plan.vertex_roles["boundary"].clone(),
    );
    plan.vertex_roles.insert("boundary".into(), boundary);
    for (i, section) in sections.into_iter().enumerate() {
        plan.vertex_roles
            .insert(format!("incoming_section_{i}"), section);
    }
    let new_center = *plan.vertex_roles["interior"]
        .iter()
        .min_by(|a, b| {
            let distance = |v: &&VertexId| {
                let p = plan.topology.vertices[*v];
                let d = std::array::from_fn(|k| p[k] - params.center_anchor[k]);
                dot(d, d)
            };
            distance(a).total_cmp(&distance(b)).then(a.cmp(b))
        })
        .ok_or_else(|| unsupported("dimensional junction generated core has no interior"))?;
    plan.vertex_roles
        .insert("junction_center".into(), vec![new_center]);
    Ok(plan)
}

fn generated(
    source: &PreciseMeshV1,
    faces: &[FaceId],
    params: &generated_pole_patch::Params,
) -> Result<PreciseOperationPlanV1, ModelError> {
    if !(1..=4096).contains(&params.iterations)
        || !params.tolerance.is_finite()
        || params.tolerance <= 0.
        || params.tolerance > 1.
        || !params.anchor_tolerance.is_finite()
        || params.anchor_tolerance <= 0.
        || params.boundary_anchor.iter().any(|x| !x.is_finite())
        || faces.is_empty()
        || faces.len() > 64
    {
        return Err(invalid(
            "generated pole patch requires 1..64 faces, iterations 1..4096, tolerance (0,1], and finite anchor with positive tolerance",
        ));
    }
    if !params.max_distance.is_finite() || params.max_distance <= 0. || params.max_distance > 1e6 {
        return Err(invalid(
            "generated pole patch max_distance must be in (0,1e6]",
        ));
    }
    let floor_bound = |value: f64| -> Result<f32, ModelError> {
        let represented = value as f32;
        let bounded = if f64::from(represented) > value {
            represented.next_down()
        } else {
            represented
        };
        if bounded <= 0. || !bounded.is_finite() {
            return Err(unsupported(
                "generated pole patch bound is unresolved in represented precision",
            ));
        }
        Ok(bounded)
    };
    let max_distance = f64::from(floor_bound(params.max_distance)?);
    source_budget(source)?;
    let selected = select_faces(source, faces)?;
    if selected.len() != faces.len() {
        return Err(invalid("generated pole patch faces must be distinct"));
    }
    let original = selected
        .iter()
        .map(|id| {
            let f = &source.faces[id];
            if f.vertices.len() != 4 || !f.hole_starts.is_empty() {
                return Err(unsupported(
                    "generated pole patch requires source quads without holes",
                ));
            }
            Ok(f.vertices.clone())
        })
        .collect::<Result<Vec<_>, ModelError>>()?;
    let (mut boundary, _) = quad_junction::disk(&original, None)?;
    if !(16..=64).contains(&boundary.len()) || !boundary.len().is_multiple_of(2) {
        return Err(unsupported(
            "generated pole patch requires an even boundary count in 16..64",
        ));
    }
    let mut ranked = boundary
        .iter()
        .map(|&v| {
            let d: [f64; 3] =
                std::array::from_fn(|k| source.vertices[&v][k] - params.boundary_anchor[k]);
            (dot(d, d), v)
        })
        .collect::<Vec<_>>();
    ranked.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    if !ranked[0].0.is_finite()
        || ranked[0].0 > params.anchor_tolerance.powi(2)
        || (ranked[1].0 - ranked[0].0).abs() <= ranked[1].0.max(f64::MIN_POSITIVE) * 1e-12
    {
        return Err(invalid(
            "generated pole patch anchor must uniquely match the boundary",
        ));
    }
    let start = boundary.iter().position(|v| *v == ranked[0].1).unwrap();
    boundary.rotate_left(start);
    let boundary_count = boundary.len();
    let width = params.short_side as usize;
    let height = (boundary_count / 2).saturating_sub(width);
    let [x, y] = params.pole_cell.map(|v| v as usize);
    if width < 4
        || height < 3
        || width * height > 64
        || x < 1
        || x + 2 >= width
        || y < 1
        || y + 1 >= height
    {
        return Err(unsupported(
            "generated pole patch requires width>=4, height>=3, at most 64 quads and a fully interior two-cell pole rotation",
        ));
    }
    let (quads, count) = layout(width, height, x, y);
    let topology = quad_junction::QuadJunctionTopology::Authored {
        quads: quads.clone(),
    };
    let mut neighbors = vec![BTreeSet::new(); count];
    for q in &quads {
        for k in 0..4 {
            let a = q[k] as usize;
            let b = q[(k + 1) % 4] as usize;
            neighbors[a].insert(b);
            neighbors[b].insert(a);
        }
    }
    let mut points = boundary
        .iter()
        .map(|v| source.vertices[v])
        .collect::<Vec<_>>();
    let scale = (0..boundary_count)
        .map(|i| {
            (0..3)
                .map(|k| (points[i][k] - points[(i + 1) % boundary_count][k]).powi(2))
                .sum::<f64>()
                .sqrt()
        })
        .fold(f64::INFINITY, f64::min);
    if !scale.is_finite() || scale <= 0. {
        return Err(invalid("generated pole patch has invalid boundary scale"));
    }
    for &point in &points {
        represented(point, scale)?;
    }
    let center =
        std::array::from_fn(|k| points.iter().map(|p| p[k]).sum::<f64>() / boundary_count as f64);
    points.extend(std::iter::repeat_n(center, count - boundary_count));
    let fixed_point = |points: &[[f64; 3]]| -> Result<Vec<[f64; 3]>, ModelError> {
        let next = (boundary_count..count)
            .map(|i| {
                std::array::from_fn(|k| {
                    neighbors[i].iter().map(|&j| points[j][k]).sum::<f64>()
                        / neighbors[i].len() as f64
                })
            })
            .collect::<Vec<_>>();
        if params.reference.is_some() {
            return Err(unsupported(
                "precise generated core does not accept an external projection",
            ));
        }
        Ok(next)
    };
    let mut converged = false;
    for _ in 0..params.iterations {
        let next = fixed_point(&points)?;
        let residual = next
            .iter()
            .zip(&points[boundary_count..])
            .map(|(a, b)| (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt())
            .fold(0., f64::max)
            / scale;
        points[boundary_count..].copy_from_slice(&next);
        if residual <= params.tolerance {
            converged = true;
            break;
        }
    }
    if !converged {
        return Err(unsupported(
            "generated pole patch did not converge within iterations",
        ));
    }
    // Certify the represented output itself, including a fresh projected update.
    // Projection onto a nonconvex reference need not be nonexpansive.
    let precise = points[boundary_count..].to_vec();
    let interior = points[boundary_count..]
        .iter()
        .map(|&p| represented(p, scale))
        .collect::<Result<Vec<_>, _>>()?;
    for (point, represented) in points[boundary_count..].iter_mut().zip(&interior) {
        *point = *represented;
    }
    let next = fixed_point(&points)?;
    let residual = next
        .iter()
        .zip(&points[boundary_count..])
        .map(|(a, b)| (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt())
        .fold(0., f64::max)
        / scale;
    if !residual.is_finite() || residual > params.tolerance {
        return Err(unsupported(
            "generated pole patch represented output fails fixed-point tolerance",
        ));
    }
    // The common replacement gate retains fields and boundary, certifies the
    // represented surface distance, and rejects unsupported contacts or folds.
    let _ = floor(params.anchor_tolerance.min(scale))?;
    let mut plan = replace_disk(source, faces, &boundary, &interior, &topology, max_distance)?;
    let all = boundary
        .iter()
        .chain(plan.vertex_roles["interior"].iter())
        .copied()
        .collect::<Vec<_>>();
    plan.geometry_checks
        .push(PreciseGeometryCheckV1::FixedPoint {
            neighbors: (boundary_count..count)
                .map(|i| (all[i], neighbors[i].iter().map(|&j| all[j]).collect()))
                .collect(),
            scale,
            tolerance: params.tolerance,
        });
    let targets = plan.vertex_roles["interior"]
        .iter()
        .copied()
        .zip(precise)
        .collect::<BTreeMap<_, _>>();
    audit(&plan.topology, &targets, &plan.output_roles["patch"])?;
    Ok(plan)
}

/// A width-by-height grid, with one interior edge rotated across its hexagon.
/// This removes two degree-four incidences and adds two, producing a 3/5 quartet.
fn layout(width: usize, height: usize, pole_x: usize, middle: usize) -> (Vec<[u32; 4]>, usize) {
    let boundary = 2 * (width + height);
    let index = |x: usize, y: usize| -> u32 {
        if y == 0 {
            x as u32
        } else if x == width {
            (width + y) as u32
        } else if y == height {
            (2 * width + height - x) as u32
        } else if x == 0 {
            (boundary - y) as u32
        } else {
            (boundary + (y - 1) * (width - 1) + x - 1) as u32
        }
    };
    let mut quads = Vec::new();
    for y in 0..height {
        for x in 0..width {
            if y == middle && (x == pole_x || x == pole_x + 1) {
                continue;
            }
            quads.push([
                index(x, y),
                index(x + 1, y),
                index(x + 1, y + 1),
                index(x, y + 1),
            ]);
        }
    }
    quads.push([
        index(pole_x, middle),
        index(pole_x + 1, middle),
        index(pole_x + 2, middle),
        index(pole_x + 2, middle + 1),
    ]);
    quads.push([
        index(pole_x, middle),
        index(pole_x + 2, middle + 1),
        index(pole_x + 1, middle + 1),
        index(pole_x, middle + 1),
    ]);
    (quads, boundary + (width - 1) * (height - 1))
}

struct Recipe {
    pub faces: Vec<FaceId>,
    pub boundary: Vec<VertexId>,
    pub spokes: usize,
    pub guides: Vec<[f64; 3]>,
    pub precise: Vec<[f64; 3]>,
    pub topology: quad_junction::QuadJunctionTopology,
}
fn replace_core(
    source: &PreciseMeshV1,
    params: &Params,
    recipe: Recipe,
) -> Result<PreciseOperationPlanV1, ModelError> {
    let Recipe {
        faces: core_faces,
        boundary: core_boundary,
        spokes,
        guides,
        precise,
        topology,
    } = recipe;
    if spokes <= 10 {
        let boundary_scale = (0..core_boundary.len())
            .map(|i| {
                norm(sub(
                    source.vertices[&core_boundary[i]],
                    source.vertices[&core_boundary[(i + 1) % core_boundary.len()]],
                ))
            })
            .fold(f64::INFINITY, f64::min);
        let _ = floor(params.anchor_tolerance.min(boundary_scale))?;
        let plan = replace_disk(
            source,
            &core_faces,
            &core_boundary,
            &guides,
            &topology,
            f64::from(floor(params.max_distance)?),
        )?;
        let targets = plan.vertex_roles["interior"]
            .iter()
            .copied()
            .zip(precise)
            .collect::<BTreeMap<_, _>>();
        audit(&plan.topology, &targets, &plan.output_roles["patch"])?;
        Ok(plan)
    } else {
        // A single alternating split would retain an unsupported six/eight-way
        // center. Use the existing bounded generated quartet grid instead of
        // admitting a higher-valence pole or weakening replacement validation.
        let half = core_boundary.len() / 2;
        let mut widths = (4..half)
            .filter(|w| half - w >= 3 && w * (half - w) <= 64)
            .collect::<Vec<_>>();
        widths.sort_by_key(|w| w.abs_diff(half - w));
        widths.truncate(9);
        if widths.is_empty() {
            return Err(unsupported(
                "dimensional junction core boundary has no bounded quartet layout",
            ));
        }
        // An explicit nine-layout work budget bounds this template search.
        // Every attempted layout retains all existing precision/contact guards;
        // aspect-ratio order and ascending-width ties make selection repeatable.
        let candidate_count = widths.len();
        debug_assert!(candidate_count <= 9);
        let mut attempts = Vec::new();
        for width in widths {
            let height = half - width;
            match generated(
                source,
                &core_faces,
                &generated_pole_patch::Params {
                    boundary_anchor: source.vertices[&core_boundary[0]],
                    anchor_tolerance: params.anchor_tolerance,
                    short_side: width as u32,
                    pole_cell: [(width / 2 - 1) as u32, (height / 2 - 1).max(1) as u32],
                    max_distance: params.max_distance,
                    iterations: params.iterations,
                    tolerance: params.tolerance,
                    reference: None,
                },
            ) {
                Ok(plan) => return Ok(plan),
                Err(error) => {
                    attempts.push(format!("{width}x{height}: {error}"));
                }
            }
        }
        Err(unsupported(format!(
            "all {candidate_count} bounded quartet layouts rejected: {}",
            attempts.join("; ")
        )))
    }
}
fn select_faces(m: &PreciseMeshV1, ids: &[FaceId]) -> Result<BTreeSet<FaceId>, ModelError> {
    if ids.iter().any(|id| !m.faces.contains_key(id)) {
        return Err(invalid("missing selected face"));
    }
    Ok(ids.iter().copied().collect())
}
fn context(error: ModelError, stage: &str) -> ModelError {
    unsupported(format!("{stage}: {error}"))
}
fn floor(x: f64) -> Result<f32, ModelError> {
    let q = x as f32;
    let q = if f64::from(q) > x { q.next_down() } else { q };
    if q <= 0. || !q.is_finite() {
        return Err(unsupported("bound unresolved in represented precision"));
    }
    Ok(q)
}
fn represented(p: [f64; 3], scale: f64) -> Result<[f64; 3], ModelError> {
    if !scale.is_finite()
        || scale <= 0.
        || p.iter().any(|x| !x.is_finite() || x.abs() > scale * 1e8)
    {
        return Err(unsupported(
            "precise geometry exceeds unchanged dimension-relative operand bound",
        ));
    }
    Ok(p)
}
fn source_budget(m: &PreciseMeshV1) -> Result<(), ModelError> {
    if m.faces.len() > 4096 || m.vertices.len() > 16384 || triangles(m)?.len() > 16384 {
        return Err(unsupported(
            "precise source exceeds extrusion topology budget",
        ));
    }
    validate(m)
}
pub(super) fn feature(m: &PreciseMeshV1, ids: &[FaceId]) -> Result<f64, ModelError> {
    let mut f = f64::INFINITY;
    for id in ids {
        let face = &m.faces[id];
        for t in face_indices(m, face)? {
            let p = t.map(|i| m.vertices[&face.vertices[i]]);
            let a = norm(cross(sub(p[1], p[0]), sub(p[2], p[0])));
            for i in 0..3 {
                let l = norm(sub(p[i], p[(i + 1) % 3]));
                f = f.min(l).min(a / l);
            }
        }
    }
    if !f.is_finite() || f <= 0. {
        return Err(unsupported("precise geometry has collapsed local feature"));
    }
    Ok(f)
}
fn audit(
    m: &PreciseMeshV1,
    targets: &BTreeMap<VertexId, [f64; 3]>,
    ids: &[FaceId],
) -> Result<(), ModelError> {
    let mut ideal = m.clone();
    for (&v, &p) in targets {
        ideal.vertices.insert(v, p);
    }
    let scale = feature(&ideal, ids)?;
    for id in ids {
        let face = &m.faces[id];
        for v in &face.vertices {
            represented(ideal.vertices[v], scale)?;
            if (0..3).any(|k| (m.vertices[v][k] - ideal.vertices[v][k]).abs() > scale * 2e-6) {
                return Err(unsupported(
                    "precise geometry exceeds dimension-relative placement bound",
                ));
            }
        }
        if face.quad_diagonal.is_none() && face.vertices.len() > 3 {
            let o = m.vertices[&face.vertices[0]];
            let mut n = [0.; 3];
            for pair in face.vertices[1..].windows(2) {
                let q = cross(sub(m.vertices[&pair[0]], o), sub(m.vertices[&pair[1]], o));
                for k in 0..3 {
                    n[k] += q[k];
                }
            }
            let length = norm(n);
            if length <= 0.
                || face
                    .vertices
                    .iter()
                    .any(|v| dot(sub(m.vertices[v], o), n).abs() / length > scale * 2e-6)
            {
                return Err(unsupported(
                    "precise ordinary face exceeds local-feature planarity bound",
                ));
            }
        }
    }
    Ok(())
}
fn distance(
    source: &PreciseMeshV1,
    ids: &[FaceId],
    out: &PreciseMeshV1,
    output: &[FaceId],
    max: f64,
) -> Result<(), ModelError> {
    let collect = |m: &PreciseMeshV1, ids: &[FaceId]| -> Result<Vec<[[f64; 3]; 3]>, ModelError> {
        let set = ids.iter().copied().collect::<BTreeSet<_>>();
        Ok(triangles(m)?
            .into_iter()
            .filter(|(f, _, _)| set.contains(f))
            .map(|(_, _, p)| p)
            .collect())
    };
    quad_patch_replace::audit_precise_triangles(&collect(source, ids)?, &collect(out, output)?, max)
}
fn install_edge_role(
    plan: &mut PreciseOperationPlanV1,
    name: &str,
    pairs: &BTreeSet<[VertexId; 2]>,
) {
    plan.edge_roles.insert(
        name.into(),
        plan.topology
            .edges
            .iter()
            .filter_map(|(&id, e)| pairs.contains(&key(e.vertices)).then_some(id))
            .collect(),
    );
}
fn empty_plan(source: &PreciseMeshV1, topology: PreciseMeshV1) -> PreciseOperationPlanV1 {
    PreciseOperationPlanV1 {
        authored_anchors: BTreeMap::new(),
        geometry_checks: vec![],
        audit: None,
        source: source.clone(),
        topology,
        positions: vec![],
        output_roles: BTreeMap::new(),
        vertex_roles: BTreeMap::new(),
        edge_roles: BTreeMap::new(),
        provenance: BTreeMap::new(),
    }
}
fn rebuild_edges(mesh: &mut PreciseMeshV1) -> Result<(), ModelError> {
    let old = mesh
        .edges
        .iter()
        .map(|(&id, e)| (key(e.vertices), (id, e.clone())))
        .collect::<BTreeMap<_, _>>();
    let mut wanted = BTreeSet::new();
    for face in mesh.faces.values() {
        for (a, b) in face.boundary_corner_pairs()? {
            wanted.insert(key([face.vertices[a], face.vertices[b]]));
        }
    }
    mesh.edges.clear();
    for pair in wanted {
        if let Some((id, e)) = old.get(&pair) {
            mesh.edges.insert(*id, e.clone());
        } else {
            let id = EdgeId(alloc_precise(mesh)?);
            mesh.edges.insert(
                id,
                PolyEdge {
                    vertices: pair,
                    seam: false,
                    crease: 0.,
                },
            );
        }
    }
    Ok(())
}
fn alloc_precise(m: &mut PreciseMeshV1) -> Result<u64, ModelError> {
    let id = m.next_id;
    m.next_id = m
        .next_id
        .checked_add(1)
        .ok_or_else(|| invalid("ID space exhausted"))?;
    Ok(id)
}
fn replace_disk(
    source: &PreciseMeshV1,
    faces: &[FaceId],
    boundary: &[VertexId],
    guides: &[[f64; 3]],
    topology: &quad_junction::QuadJunctionTopology,
    max_distance: f64,
) -> Result<PreciseOperationPlanV1, ModelError> {
    if faces.is_empty()
        || faces.len() > 64
        || guides.len() > 64
        || !(4..=64).contains(&boundary.len())
    {
        return Err(invalid(
            "precise replacement requires bounded disk and guides",
        ));
    }
    let authored = topology.quads(boundary.len())?;
    if source.edges.len() > 32768
        || source.vertices.len() + guides.len() > 16384
        || source.faces.len() + authored.len() > 4096
    {
        return Err(unsupported(
            "quad junction exceeds source/output topology budgets",
        ));
    }
    source_budget(source)?;
    let selected = select_faces(source, faces)?;
    if selected.len() != faces.len() {
        return Err(invalid("duplicate replacement faces"));
    }
    let original = selected
        .iter()
        .map(|id| source.faces[id].vertices.clone())
        .collect::<Vec<_>>();
    let (_, old_internal) = quad_junction::disk(&original, Some(boundary))?;
    let boundary_set = boundary.iter().copied().collect::<BTreeSet<_>>();
    let old_vertices = original.iter().flatten().copied().collect::<BTreeSet<_>>();
    let retiring = old_vertices
        .difference(&boundary_set)
        .copied()
        .collect::<BTreeSet<_>>();
    if source
        .faces
        .iter()
        .any(|(id, f)| !selected.contains(id) && f.vertices.iter().any(|v| retiring.contains(v)))
    {
        return Err(unsupported(
            "quad junction source interior vertices attached outside disk",
        ));
    }
    if source
        .edges
        .values()
        .any(|e| old_internal.contains(&key(e.vertices)) && (e.seam || e.crease != 0.))
    {
        return Err(unsupported(
            "quad junction cannot retire interior seams or creases",
        ));
    }
    let first = *selected.first().unwrap();
    let parent = &source.faces[&first];
    let has_uv1 = source.game_attributes.uv1.contains_key(&first);
    let has_colors = source.game_attributes.colors.contains_key(&first);
    let mut uv = BTreeMap::new();
    let mut uv1 = BTreeMap::new();
    let mut colors = BTreeMap::new();
    for id in &selected {
        let f = &source.faces[id];
        if f.material != parent.material
            || f.shading != parent.shading
            || has_uv1 != source.game_attributes.uv1.contains_key(id)
            || has_colors != source.game_attributes.colors.contains_key(id)
        {
            return Err(unsupported(
                "quad junction requires uniform material/shading and all-or-none UV1/colors",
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
                    "quad junction cannot cross source corner-field discontinuities",
                ));
            }
        }
    }
    let source_triangles = triangles(source)?
        .into_iter()
        .filter(|(f, _, _)| selected.contains(f))
        .collect::<Vec<_>>();
    let mut mesh = source.clone();
    for id in &selected {
        mesh.faces.remove(id);
        mesh.game_attributes.uv1.remove(id);
        mesh.game_attributes.colors.remove(id);
    }
    for v in &retiring {
        mesh.vertices.remove(v);
    }
    let mut all = boundary.to_vec();
    for &p in guides {
        let v = VertexId(alloc_precise(&mut mesh)?);
        mesh.vertices.insert(v, p);
        all.push(v);
    }
    let quads = authored
        .iter()
        .map(|q| {
            let mut vertices = [VertexId(0); 4];
            for k in 0..4 {
                vertices[k] = *all.get(q[k] as usize).ok_or_else(|| {
                    invalid("quad junction index exceeds boundary plus guide count")
                })?;
            }
            Ok(vertices)
        })
        .collect::<Result<Vec<_>, ModelError>>()?;
    let (_, internal) = quad_junction::disk(&quads, Some(boundary))?;
    if quads
        .iter()
        .flatten()
        .copied()
        .collect::<BTreeSet<_>>()
        .len()
        != all.len()
    {
        return Err(invalid("quad junction must use every interior guide"));
    }
    let mut poles3 = vec![];
    let mut poles5 = vec![];
    for &v in &all[boundary.len()..] {
        match internal.iter().filter(|e| e.contains(&v)).count() {
            3 => poles3.push(v),
            4 => (),
            5 => poles5.push(v),
            _ => {
                return Err(unsupported(
                    "quad junction interior valence must be 3,4 or5",
                ));
            }
        }
    }
    for (i, &p) in guides.iter().enumerate() {
        let mut best = None;
        for (_, ids, t) in &source_triangles {
            let (q, fallback) = spatial::nearest_triangle(*t, p);
            if fallback {
                return Err(unsupported("precise field projection is ill conditioned"));
            }
            let d = norm(sub(q, p));
            if best.as_ref().is_none_or(|(old, _, _)| d < *old) {
                best = Some((d, *ids, conform::barycentric(q, *t)?));
            }
        }
        let (d, ids, bary) = best.ok_or_else(|| invalid("empty source field surface"))?;
        if d > 1e6 {
            return Err(unsupported(
                "quad junction guide lies more than 1e6 from its source patch",
            ));
        }
        let weights = bary.into_iter().enumerate().collect::<Vec<_>>();
        let v = all[boundary.len() + i];
        uv.insert(
            v,
            boundary_resample::interpolate(&ids.map(|u| uv[&u]), &weights)?,
        );
        if has_uv1 {
            uv1.insert(
                v,
                boundary_resample::interpolate(&ids.map(|u| uv1[&u]), &weights)?,
            );
        }
        if has_colors {
            colors.insert(
                v,
                boundary_resample::interpolate(&ids.map(|u| colors[&u]), &weights)?,
            );
        }
    }
    let mut normal = [0.; 3];
    for (_, _, p) in &source_triangles {
        let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
        for k in 0..3 {
            normal[k] += n[k];
        }
    }
    let normal_length = norm(normal);
    if normal_length <= 0. {
        return Err(unsupported(
            "quad junction source has no consistent area frame",
        ));
    }
    let mut added = vec![];
    for q in quads {
        let id = FaceId(alloc_precise(&mut mesh)?);
        let mut face = parent.clone();
        face.vertices = q.to_vec();
        face.corner_uvs = q.iter().map(|v| uv[v]).collect();
        face.hole_starts.clear();
        face.hole_names.clear();
        face.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        mesh.faces.insert(id, face);
        if face_indices(&mesh, &mesh.faces[&id]).is_err() {
            mesh.faces.get_mut(&id).unwrap().quad_diagonal = Some(QuadDiagonal::OneThree);
            face_indices(&mesh, &mesh.faces[&id])?;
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
    for (m, ids, convex) in [(source, faces, false), (&mesh, added.as_slice(), true)] {
        for id in ids {
            let f = &m.faces[id];
            for i in 0..if convex { 4 } else { 0 } {
                let a = sub(
                    m.vertices[&f.vertices[i]],
                    m.vertices[&f.vertices[(i + 3) % 4]],
                );
                let b = sub(
                    m.vertices[&f.vertices[(i + 1) % 4]],
                    m.vertices[&f.vertices[i]],
                );
                if dot(cross(a, b), normal) <= normal_length * norm(a) * norm(b) * 1e-8 {
                    return Err(unsupported(
                        "quad junction requires strictly convex corners in one positive area frame",
                    ));
                }
            }
            for t in face_indices(m, f)? {
                let p = t.map(|j| m.vertices[&f.vertices[j]]);
                if dot(cross(sub(p[1], p[0]), sub(p[2], p[0])), normal) <= 0. {
                    return Err(unsupported("quad junction reverses patch triangle winding"));
                }
            }
        }
    }
    audit(&mesh, &BTreeMap::new(), &added)?;
    rebuild_edges(&mut mesh)?;
    let pairs = (0..boundary.len())
        .map(|i| key([boundary[i], boundary[(i + 1) % boundary.len()]]))
        .collect::<BTreeSet<_>>();
    for (id, e) in &source.edges {
        if pairs.contains(&key(e.vertices)) && mesh.edges.get(id) != Some(e) {
            return Err(unsupported(
                "quad junction failed to retain boundary edge identity",
            ));
        }
    }
    validate(&mesh)?;
    distance(source, faces, &mesh, &added, max_distance)?;
    let mut plan = empty_plan(source, mesh);
    plan.output_roles = BTreeMap::from([
        ("faces".into(), added.clone()),
        ("patch".into(), added.clone()),
    ]);
    plan.provenance = added.iter().map(|&id| (id, faces.to_vec())).collect();
    plan.geometry_checks
        .push(PreciseGeometryCheckV1::PositiveAreaFrame {
            faces: added.clone(),
            normal,
        });
    plan.vertex_roles = BTreeMap::from([
        ("boundary".into(), boundary.to_vec()),
        ("interior".into(), all[boundary.len()..].to_vec()),
        ("poles_3".into(), poles3),
        ("poles_5".into(), poles5),
    ]);
    install_edge_role(&mut plan, "boundary", &pairs);
    install_edge_role(&mut plan, "interior", &internal);
    Ok(plan)
}
pub(super) fn build(
    source: &PreciseMeshV1,
    faces: &[FaceId],
    params: &Params,
) -> Result<PreciseOperationPlanV1, ModelError> {
    validate(source)?;
    // The inverse chart currently has an immutable legacy source boundary. A
    // precise result is not silently rounded to regenerate a new source chart.
    let original = PolyMesh {
        game_attributes: source.game_attributes.clone(),
        vertices: source
            .vertices
            .iter()
            .map(|(&v, &p)| (v, p.map(|x| x as f32)))
            .collect(),
        faces: source.faces.clone(),
        edges: source.edges.clone(),
        next_id: source.next_id,
    };
    if original
        .vertices
        .iter()
        .any(|(v, p)| p.map(f64::from) != source.vertices[v])
    {
        return Err(unsupported(
            "precise dimensional v1 regenerates from its unchanged original f32 source only",
        ));
    }
    let (targets, center, radial) =
        dimensional_profile_junction::precise_guides(&original, faces, params)?;
    let coarse_scale = quad_support_rows::feature_scale(&original, faces)?;
    let mut stage = source.clone();
    for (&v, &p) in &targets {
        represented(p, coarse_scale)?;
        if norm(sub(p, source.vertices[&v])) > params.max_motion {
            return Err(unsupported(
                "dimensional full-profile guide exceeds max_motion",
            ));
        }
        stage.vertices.insert(v, p);
    }
    audit(&stage, &targets, faces)?;
    for id in faces {
        let face = &stage.faces[id];
        eligible_quad(&stage, face)?;
        for t in face_indices(source, &source.faces[id])? {
            let old = t.map(|i| source.vertices[&face.vertices[i]]);
            let next = t.map(|i| stage.vertices[&face.vertices[i]]);
            if dot(
                cross(sub(old[1], old[0]), sub(old[2], old[0])),
                cross(sub(next[1], next[0]), sub(next[2], next[0])),
            ) <= 0.
            {
                return Err(unsupported(
                    "dimensional coarse profile shape would invert a triangle",
                ));
            }
        }
    }
    validate(&stage)?;
    distance(
        source,
        faces,
        &stage,
        faces,
        f64::from(floor(params.max_distance)?),
    )?;
    let mut staged = params.clone();
    staged.center_anchor = stage.vertices[&center];
    staged.radial_anchor = stage.vertices[&radial];
    let mut plan = build_core(&stage, source, faces, &staged)?;
    let retired = targets
        .keys()
        .copied()
        .filter(|v| !plan.topology.vertices.contains_key(v))
        .collect::<Vec<_>>();
    let alternating = faces
        .iter()
        .filter(|id| source.faces[id].vertices.contains(&center))
        .count()
        <= 10;
    if alternating {
        let generated = &plan.vertex_roles["interior"];
        if generated.len() != retired.len() {
            return Err(invalid(
                "dimensional alternating core lost source correspondence",
            ));
        }
        for (&v, &old) in generated.iter().zip(&retired) {
            if norm(sub(plan.topology.vertices[&v], source.vertices[&old])) > params.max_motion {
                return Err(unsupported(
                    "dimensional composed core exceeds original-source max_motion",
                ));
            }
        }
    }
    let final_faces = plan.output_roles["patch"].clone();
    distance(
        source,
        faces,
        &plan.topology,
        &final_faces,
        f64::from(floor(params.max_distance)?),
    )?;
    let controls = final_faces
        .iter()
        .flat_map(|id| plan.topology.faces[id].vertices.iter().copied())
        .filter(|v| !plan.vertex_roles["boundary"].contains(v))
        .collect::<BTreeSet<_>>();
    plan.vertex_roles
        .insert("dimension_controls".into(), controls.into_iter().collect());
    plan.source = source.clone();
    let scale = feature(&plan.topology, &final_faces)?;
    let mut positions = vec![];
    for (&v, &target) in &plan.topology.vertices {
        if source.vertices.get(&v) == Some(&target) {
            continue;
        }
        represented(target, scale)?;
        let anchor_vertex = if source.vertices.contains_key(&v) {
            v
        } else {
            *source
                .vertices
                .iter()
                .min_by(|a, b| {
                    norm(sub(*a.1, target))
                        .total_cmp(&norm(sub(*b.1, target)))
                        .then(a.0.cmp(b.0))
                })
                .ok_or_else(|| invalid("precise recipe requires source anchor"))?
                .0
        };
        let anchor = source.vertices[&anchor_vertex];
        let delta = std::array::from_fn::<_, 3, _>(|k| target[k] - anchor[k]);
        let residual = delta.map(|x| x as f32);
        let offset = std::array::from_fn(|k| (delta[k] - f64::from(residual[k])) as f32);
        let recipe = PrecisePositionRecipeV1 {
            vertex: v,
            anchor_vertex,
            anchor,
            residual,
            offset,
            target,
            max_error: scale * 2e-6,
        };
        positions.push(recipe);
    }
    plan.positions = positions;
    plan.audit = Some(PreciseAuditV1 {
        source_faces: faces.to_vec(),
        coarse_targets: targets,
        coarse_scale,
        output_faces: final_faces,
        max_distance: f64::from(floor(params.max_distance)?),
        max_motion: params.max_motion,
        motion_origins: if alternating {
            plan.vertex_roles["interior"]
                .iter()
                .copied()
                .zip(retired)
                .collect()
        } else {
            BTreeMap::new()
        },
    });
    validate_plan(&plan)?;
    Ok(plan)
}

pub(super) fn publication_audit(
    plan: &PreciseOperationPlanV1,
    actual: &PreciseMeshV1,
) -> Result<(), ModelError> {
    let Some(audit_context) = &plan.audit else {
        return Ok(());
    };
    if !audit_context.max_motion.is_finite()
        || audit_context.max_motion <= 0.
        || !audit_context.max_distance.is_finite()
        || audit_context.max_distance <= 0.
    {
        return Err(invalid("invalid precise publication audit bounds"));
    }
    audit(actual, &BTreeMap::new(), &audit_context.output_faces)?;
    for id in &audit_context.source_faces {
        if let Some(face) = actual.faces.get(id) {
            eligible_quad(actual, face)?;
        }
    }
    let feature_actual = feature(actual, &audit_context.output_faces)?;
    for recipe in &plan.positions {
        if (0..3).any(|k| {
            (actual.vertices[&recipe.vertex][k] - recipe.target[k]).abs() > feature_actual * 2e-6
        }) {
            return Err(unsupported(
                "precise publication fails represented-feature placement bound",
            ));
        }
        if let Some(old) = plan.source.vertices.get(&recipe.vertex)
            && norm(sub(actual.vertices[&recipe.vertex], *old)) > audit_context.max_motion
        {
            return Err(unsupported(
                "precise publication exceeds original-source max_motion",
            ));
        }
    }
    for (&v, &origin) in &audit_context.motion_origins {
        if norm(sub(actual.vertices[&v], plan.source.vertices[&origin])) > audit_context.max_motion
        {
            return Err(unsupported(
                "precise represented core exceeds original-source max_motion",
            ));
        }
    }
    distance(
        &plan.source,
        &audit_context.source_faces,
        actual,
        &audit_context.output_faces,
        audit_context.max_distance,
    )
}

fn eligible_quad(mesh: &PreciseMeshV1, face: &PolyFace) -> Result<(), ModelError> {
    if face.vertices.len() != 4 || !face.hole_starts.is_empty() {
        return Err(unsupported("quad edit requires simple four-corner faces"));
    }
    if face.quad_diagonal.is_some() {
        face_indices(mesh, face)?;
        return Ok(());
    }
    let p = face
        .vertices
        .iter()
        .map(|v| mesh.vertices[v])
        .collect::<Vec<_>>();
    let o = p[0];
    let n = p[1..]
        .windows(2)
        .map(|q| cross(sub(q[0], o), sub(q[1], o)))
        .fold([0.; 3], |a, b| std::array::from_fn(|k| a[k] + b[k]));
    let length = norm(n);
    let extent = p.iter().map(|&q| norm(sub(q, o))).fold(0., f64::max);
    if length == 0.
        || p.iter()
            .any(|&q| dot(sub(q, o), n).abs() > extent * length * 1e-6)
    {
        return Err(unsupported(
            "quad edit requires planar faces within relative 1e-6",
        ));
    }
    let drop = (0..3)
        .max_by(|&a, &b| n[a].abs().total_cmp(&n[b].abs()))
        .unwrap();
    let axes = (0..3).filter(|&k| k != drop).collect::<Vec<_>>();
    let q = p
        .iter()
        .map(|p| [p[axes[0]], p[axes[1]]])
        .collect::<Vec<_>>();
    let mut direction = 0;
    for i in 0..4 {
        let sign = super::quad::orient(q[i], q[(i + 1) % 4], q[(i + 2) % 4]);
        if sign == 0 || (direction != 0 && sign != direction) {
            return Err(unsupported(
                "quad cut/slide requires strictly convex planar quads",
            ));
        }
        direction = sign;
    }
    Ok(())
}

/// A complete star plus the portion of its first collar that stays strictly
/// interior to the unchanged full-profile selection. The later disk, complete
/// vertex-fan and boundary-separation gates remain mandatory.
fn interior_core_faces(
    source: &PreciseMeshV1,
    selected: &BTreeSet<FaceId>,
    center: VertexId,
    star_pairs: &BTreeSet<[VertexId; 2]>,
    outer_boundary: &BTreeSet<VertexId>,
) -> Vec<FaceId> {
    selected
        .iter()
        .filter(|id| {
            let q = &source.faces[id].vertices;
            (q.contains(&center) || q.iter().all(|v| !outer_boundary.contains(v)))
                && (0..q.len()).any(|i| star_pairs.contains(&key([q[i], q[(i + 1) % q.len()]])))
        })
        .copied()
        .collect()
}
#[cfg(test)]
mod core_selection_tests {
    use super::*;
    #[test]
    fn collar_never_reaches_frozen_full_profile_boundary() {
        let mut mesh = PreciseMeshV1::default();
        let vertex = |x: usize, y: usize| VertexId((1 + x + 5 * y) as u64);
        let mut selected = BTreeSet::new();
        for y in 0..4 {
            for x in 0..4 {
                let id = FaceId((100 + x + 4 * y) as u64);
                selected.insert(id);
                mesh.faces.insert(
                    id,
                    PolyFace {
                        vertices: vec![
                            vertex(x, y),
                            vertex(x + 1, y),
                            vertex(x + 1, y + 1),
                            vertex(x, y + 1),
                        ],
                        corner_uvs: vec![[0.; 2]; 4],
                        material: 0,
                        shading: Default::default(),
                        quad_diagonal: Some(QuadDiagonal::ZeroTwo),
                        hole_starts: vec![],
                        hole_names: vec![],
                    },
                );
            }
        }
        let full = selected
            .iter()
            .map(|f| mesh.faces[f].vertices.clone())
            .collect::<Vec<_>>();
        let (boundary, _) = quad_junction::disk(&full, None).unwrap();
        let boundary = boundary.into_iter().collect::<BTreeSet<_>>();
        let center = vertex(2, 2);
        let star = selected
            .iter()
            .filter(|f| mesh.faces[f].vertices.contains(&center))
            .copied()
            .collect::<BTreeSet<_>>();
        let pairs = star
            .iter()
            .flat_map(|f| {
                let q = &mesh.faces[f].vertices;
                (0..4).map(move |i| key([q[i], q[(i + 1) % 4]]))
            })
            .collect::<BTreeSet<_>>();
        let core = interior_core_faces(&mesh, &selected, center, &pairs, &boundary);
        assert_eq!(core.iter().copied().collect::<BTreeSet<_>>(), star);
        assert!(
            core.iter()
                .all(|f| mesh.faces[f].vertices.iter().all(|v| !boundary.contains(v)))
        );
        let faces = core
            .iter()
            .map(|f| mesh.faces[f].vertices.clone())
            .collect::<Vec<_>>();
        let (core_boundary, _) = quad_junction::disk(&faces, None).unwrap();
        assert!(!core_boundary.contains(&center));
        assert!(core_boundary.iter().all(|v| !boundary.contains(v)));
        assert_eq!(selected.len(), 16);
    }
}

pub(super) fn geometry_checks(
    checks: &[PreciseGeometryCheckV1],
    mesh: &PreciseMeshV1,
) -> Result<(), ModelError> {
    if checks.len() > 16 {
        return Err(unsupported("precise publication geometry-check budget"));
    }
    let valid_scale =
        |s: f64, t: f64| s.is_finite() && s > 0. && t.is_finite() && t > 0. && t <= 1.;
    let live = |v: &VertexId| mesh.vertices.contains_key(v);
    for check in checks {
        match check {
            PreciseGeometryCheckV1::UnionPlacement { check } => {
                super::cutting::union::check_placement(mesh, check)?;
            }
            PreciseGeometryCheckV1::CutPlacement { check } => {
                super::cutting::check_placement(mesh, check)?;
            }
            PreciseGeometryCheckV1::StitchMotion { check } => {
                super::connections::check_stitch_motion(mesh, check)?;
            }
            PreciseGeometryCheckV1::ConstructedSolid { faces } => {
                super::constructors::check_solid(mesh, faces)?;
            }
            PreciseGeometryCheckV1::SolidOrientation => {
                crate::solid_orientation::certify_precise(mesh)?
            }
            PreciseGeometryCheckV1::QuadShell { check } => shell::check(mesh, check)?,
            PreciseGeometryCheckV1::BoundaryBlending { check } => blending::check(mesh, check)?,
            PreciseGeometryCheckV1::SurfaceFit { check } => {
                reconstruction::validate_check(check, mesh)?
            }
            PreciseGeometryCheckV1::ConstrainedFairing { check } => {
                fairing::validate_check(check, mesh)?
            }
            PreciseGeometryCheckV1::FixedPoint {
                neighbors,
                scale,
                tolerance,
            } => {
                if !valid_scale(*scale, *tolerance)
                    || neighbors.is_empty()
                    || neighbors.len() > 64
                    || neighbors.iter().any(|(v, n)| {
                        !live(v)
                            || n.is_empty()
                            || n.len() > 64
                            || n.iter().any(|v| !live(v))
                            || n.iter().copied().collect::<BTreeSet<_>>().len() != n.len()
                    })
                {
                    return Err(invalid("invalid precise fixed-point audit metadata"));
                }
                let residual = neighbors
                    .iter()
                    .map(|(v, n)| {
                        let next = std::array::from_fn(|k| {
                            n.iter().map(|v| mesh.vertices[v][k]).sum::<f64>() / n.len() as f64
                        });
                        norm(sub(next, mesh.vertices[v]))
                    })
                    .fold(0., f64::max)
                    / scale;
                if !residual.is_finite() || residual > *tolerance {
                    return Err(unsupported(
                        "generated pole patch represented output fails fixed-point tolerance",
                    ));
                }
            }
            PreciseGeometryCheckV1::PositiveAreaFrame { faces, normal } => {
                if faces.is_empty()
                    || faces.len() > 64
                    || faces.iter().any(|f| !mesh.faces.contains_key(f))
                    || normal.iter().any(|x| !x.is_finite())
                    || norm(*normal) <= 0.
                {
                    return Err(invalid("invalid precise positive-area audit metadata"));
                }
                let length = norm(*normal);
                for id in faces {
                    let face = &mesh.faces[id];
                    if face.vertices.len() != 4 {
                        return Err(invalid("positive-area audit requires quads"));
                    }
                    for i in 0..4 {
                        let a = sub(
                            mesh.vertices[&face.vertices[i]],
                            mesh.vertices[&face.vertices[(i + 3) % 4]],
                        );
                        let b = sub(
                            mesh.vertices[&face.vertices[(i + 1) % 4]],
                            mesh.vertices[&face.vertices[i]],
                        );
                        if dot(cross(a, b), *normal) <= length * norm(a) * norm(b) * 1e-8 {
                            return Err(unsupported(
                                "quad junction requires strictly convex corners in one positive area frame",
                            ));
                        }
                    }
                    for t in face_indices(mesh, face)? {
                        let p = t.map(|j| mesh.vertices[&face.vertices[j]]);
                        if dot(cross(sub(p[1], p[0]), sub(p[2], p[0])), *normal) <= 0. {
                            return Err(unsupported(
                                "quad junction reverses patch triangle winding",
                            ));
                        }
                    }
                }
            }
            PreciseGeometryCheckV1::CornerDeficit {
                quads,
                normal,
                margin,
                scale,
                tolerance,
            } => {
                if quads.is_empty()
                    || quads.len() > 64
                    || quads.iter().flatten().any(|v| !live(v))
                    || !valid_scale(*scale, *tolerance)
                    || !margin.is_finite()
                    || *margin <= 0.
                    || normal.iter().any(|x| !x.is_finite())
                    || norm(*normal) <= 0.
                {
                    return Err(invalid("invalid precise corner-deficit audit metadata"));
                }
                let mut deficit: f64 = 0.;
                for q in quads {
                    for i in 0..4 {
                        let a = mesh.vertices[&q[(i + 3) % 4]];
                        let b = mesh.vertices[&q[i]];
                        let c = mesh.vertices[&q[(i + 1) % 4]];
                        deficit = deficit.max(
                            (margin - dot(cross(sub(b, a), sub(c, b)), *normal)).max(0.)
                                / (scale * scale),
                        );
                    }
                }
                if !deficit.is_finite() || deficit > *tolerance {
                    return Err(unsupported(
                        "profile junction represented core fails residual tolerance",
                    ));
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod publication_tests {
    use super::*;
    fn triangle_fan() -> PreciseMeshV1 {
        let mut mesh = PreciseMeshV1 {
            vertices: BTreeMap::from([
                (VertexId(1), [0., 0., 0.]),
                (VertexId(2), [1., 0., 0.]),
                (VertexId(3), [1., 1., 0.]),
                (VertexId(4), [0., 1., 0.]),
                (VertexId(5), [0.5, 0.5, 0.]),
            ]),
            next_id: 10,
            ..Default::default()
        };
        for i in 0..4 {
            mesh.faces.insert(
                FaceId(6 + i),
                PolyFace {
                    vertices: vec![VertexId(1 + i), VertexId(1 + (i + 1) % 4), VertexId(5)],
                    corner_uvs: vec![[0.; 2]; 3],
                    material: 0,
                    shading: Default::default(),
                    quad_diagonal: None,
                    hole_starts: vec![],
                    hole_names: vec![],
                },
            );
        }
        rebuild_edges(&mut mesh).unwrap();
        mesh
    }
    #[test]
    fn decoded_residual_must_retain_authored_fixed_point_tolerance() {
        let source = triangle_fan();
        let mut plan = empty_plan(&source, source.clone());
        plan.positions.push(PrecisePositionRecipeV1 {
            vertex: VertexId(5),
            anchor_vertex: VertexId(5),
            anchor: source.vertices[&VertexId(5)],
            residual: [0.; 3],
            offset: [0.; 3],
            target: source.vertices[&VertexId(5)],
            max_error: 1e-8,
        });
        plan.geometry_checks
            .push(PreciseGeometryCheckV1::FixedPoint {
                neighbors: vec![(
                    VertexId(5),
                    vec![VertexId(1), VertexId(2), VertexId(3), VertexId(4)],
                )],
                scale: 1.,
                tolerance: 1e-11,
            });
        validate_plan(&plan).unwrap();
        execute_reference(&plan).unwrap();
        let error = publish(&plan, &[[[0., 0., 1e-9], [0.; 3]]])
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("represented output fails fixed-point tolerance"),
            "{error}"
        );
    }

    #[test]
    fn compensated_pair_retains_small_tail_and_rejects_lost_tail() {
        let source = triangle_fan();
        let mut target = source.clone();
        let v = VertexId(5);
        let position = [0.6, 0.5, 0.];
        target.vertices.insert(v, position);
        let anchor = source.vertices[&v];
        let delta = std::array::from_fn::<_, 3, _>(|k| position[k] - anchor[k]);
        let residual = delta.map(|x| x as f32);
        let offset = std::array::from_fn(|k| (delta[k] - f64::from(residual[k])) as f32);
        let recipe = PrecisePositionRecipeV1 {
            vertex: v,
            anchor_vertex: v,
            anchor,
            residual,
            offset,
            target: position,
            max_error: 1e-12,
        };
        let pair = evaluate_residual_pair(&recipe);
        assert_ne!(pair[1][0], 0.);
        let single = anchor[0] + f64::from(pair[0][0]);
        assert!((single - position[0]).abs() > recipe.max_error);
        let mut plan = empty_plan(&source, target);
        plan.positions.push(recipe);
        let result = execute_reference(&plan).unwrap();
        assert_eq!(result.vertices[&v], position);
        let error = publish(&plan, &[[pair[0], [0.; 3]]])
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("executor exceeds dimension-relative placement bound"),
            "{error}"
        );
    }
    #[test]
    fn decoded_corners_retain_strict_positive_area_frame() {
        let mut mesh = PreciseMeshV1 {
            vertices: BTreeMap::from([
                (VertexId(1), [0., 0., 0.]),
                (VertexId(2), [1., 0., 0.]),
                (VertexId(3), [0.5, 0.5, 0.]),
                (VertexId(4), [0., 1., 0.]),
            ]),
            ..Default::default()
        };
        mesh.faces.insert(
            FaceId(5),
            PolyFace {
                vertices: vec![VertexId(1), VertexId(2), VertexId(3), VertexId(4)],
                corner_uvs: vec![[0.; 2]; 4],
                material: 0,
                shading: Default::default(),
                quad_diagonal: Some(QuadDiagonal::ZeroTwo),
                hole_starts: vec![],
                hole_names: vec![],
            },
        );
        let check = PreciseGeometryCheckV1::PositiveAreaFrame {
            faces: vec![FaceId(5)],
            normal: [0., 0., 1.],
        };
        assert!(
            geometry_checks(&[check], &mesh)
                .unwrap_err()
                .to_string()
                .contains("strictly convex corners")
        );
    }
}

#[cfg(test)]
mod attribute_transfer_tests {
    use super::*;
    fn source() -> (PreciseMeshV1, Vec<FaceId>, Vec<VertexId>) {
        let mut mesh = PreciseMeshV1::default();
        let vertex = |x: usize, y: usize| VertexId((1 + x + 3 * y) as u64);
        for y in 0..3 {
            for x in 0..3 {
                mesh.vertices
                    .insert(vertex(x, y), [x as f64 * 0.5, y as f64 * 0.5, 0.]);
            }
        }
        let mut faces = vec![];
        for y in 0..2 {
            for x in 0..2 {
                let id = FaceId((10 + x + 2 * y) as u64);
                let vertices = vec![
                    vertex(x, y),
                    vertex(x + 1, y),
                    vertex(x + 1, y + 1),
                    vertex(x, y + 1),
                ];
                let uv = vertices
                    .iter()
                    .map(|v| mesh.vertices[v].map(|x| x as f32))
                    .collect::<Vec<_>>();
                mesh.faces.insert(
                    id,
                    PolyFace {
                        vertices,
                        corner_uvs: uv.iter().map(|p| [p[0], p[1]]).collect(),
                        material: 17,
                        shading: FaceShading::Smooth,
                        quad_diagonal: Some(QuadDiagonal::ZeroTwo),
                        hole_starts: vec![],
                        hole_names: vec![],
                    },
                );
                mesh.game_attributes
                    .uv1
                    .insert(id, uv.iter().map(|p| [p[0] + 2., p[1] + 3.]).collect());
                mesh.game_attributes
                    .colors
                    .insert(id, uv.iter().map(|p| [p[0], p[1], 0.25, 1.]).collect());
                faces.push(id);
            }
        }
        mesh.next_id = 14;
        rebuild_edges(&mut mesh).unwrap();
        let quads = faces
            .iter()
            .map(|f| mesh.faces[f].vertices.clone())
            .collect::<Vec<_>>();
        let (boundary, _) = quad_junction::disk(&quads, None).unwrap();
        let edge = mesh
            .edges
            .values_mut()
            .find(|e| key(e.vertices) == key([VertexId(1), VertexId(2)]))
            .unwrap();
        edge.seam = true;
        edge.crease = 0.5;
        (mesh, faces, boundary)
    }
    fn topology() -> quad_junction::QuadJunctionTopology {
        quad_junction::QuadJunctionTopology::Authored {
            quads: vec![[0, 1, 8, 7], [1, 2, 3, 8], [8, 3, 4, 5], [7, 8, 5, 6]],
        }
    }
    #[test]
    fn precise_patch_preserves_affine_fields_material_shading_and_boundary_masks() {
        let (source, faces, boundary) = source();
        let plan = replace_disk(
            &source,
            &faces,
            &boundary,
            &[[0.4, 0.6, 0.]],
            &topology(),
            1.,
        )
        .unwrap();
        let out = &plan.topology;
        let generated = plan.vertex_roles["interior"][0];
        for f in &plan.output_roles["patch"] {
            let face = &out.faces[f];
            assert_eq!(face.material, 17);
            assert_eq!(face.shading, FaceShading::Smooth);
            for (i, v) in face.vertices.iter().enumerate() {
                let p = out.vertices[v];
                let near = |a: f32, b: f64| assert!((f64::from(a) - b).abs() < 2e-7);
                near(face.corner_uvs[i][0], p[0]);
                near(face.corner_uvs[i][1], p[1]);
                near(out.game_attributes.uv1[f][i][0], p[0] + 2.);
                near(out.game_attributes.uv1[f][i][1], p[1] + 3.);
                near(out.game_attributes.colors[f][i][0], p[0]);
                near(out.game_attributes.colors[f][i][1], p[1]);
                assert_eq!(&out.game_attributes.colors[f][i][2..], &[0.25, 1.]);
            }
        }
        assert_eq!(out.vertices[&generated], [0.4, 0.6, 0.]);
        for (id, edge) in &source.edges {
            if boundary
                .windows(2)
                .any(|p| key([p[0], p[1]]) == key(edge.vertices))
                || key([boundary[0], *boundary.last().unwrap()]) == key(edge.vertices)
            {
                assert_eq!(out.edges.get(id), Some(edge));
            }
        }
        assert!(out.edges.values().any(|e| e.seam && e.crease == 0.5));
    }
    #[test]
    fn precise_patch_rejects_retiring_internal_seams() {
        let (mut source, faces, boundary) = source();
        source
            .edges
            .values_mut()
            .find(|e| e.vertices.contains(&VertexId(5)))
            .unwrap()
            .seam = true;
        let error = replace_disk(
            &source,
            &faces,
            &boundary,
            &[[0.4, 0.6, 0.]],
            &topology(),
            1.,
        )
        .unwrap_err()
        .to_string();
        assert!(
            error.contains("cannot retire interior seams or creases"),
            "{error}"
        );
    }
}
