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

/// Owned profile constructor using the unchanged bounded closed-polyline sweep planner.
pub(crate) fn append_open(
    source: &PolyMesh,
    profile: &Profile,
    path: &[[f32; 3]],
    up: [f32; 3],
    twist: f32,
    material: u32,
) -> Result<OperationPlan, ModelError> {
    let mut section = PolyMesh::default();
    profile::append(&mut section, profile)?;
    rebuild_edges(&mut section)?;
    validate(&section)?;
    let face = *section.faces.keys().next().unwrap();
    section.faces.get_mut(&face).unwrap().material = material;
    let planned = plan(
        &section,
        &Operation::Sweep {
            face,
            path: path.to_vec(),
            initial_up: up,
            twist_degrees: twist,
        },
    )?;
    let mesh = evaluate_reference(&planned)?;
    detail_plan::append_sweep_output(
        source,
        multi_sweep::Output {
            mesh,
            roles: planned.output_roles,
        },
    )
}

pub(crate) fn append_closed(
    source: &PolyMesh,
    profile: &Profile,
    path: &[[f32; 3]],
    up: [f32; 3],
    twist: f32,
    material: u32,
) -> Result<OperationPlan, ModelError> {
    // Build independently so an unswept profile at the origin cannot intersect
    // existing geometry before it reaches its authored destination.
    let mut section = PolyMesh::default();
    profile::append(&mut section, profile)?;
    rebuild_edges(&mut section)?;
    validate(&section)?;
    let face = *section.faces.keys().next().unwrap();
    section.faces.get_mut(&face).unwrap().material = material;
    let plan = plan(
        &section,
        &Operation::ClosedSweep {
            face,
            path: path.to_vec(),
            initial_up: up,
            twist_degrees: twist,
        },
    )?;
    let mesh = evaluate_reference(&plan)?;
    // Reuse the append adapter's remapping and full composed mesh validation.
    let out = multi_sweep::Output {
        mesh,
        roles: plan.output_roles,
    };
    detail_plan::append_sweep_output(source, out)
}

#[cfg(test)]
mod closed_resource_tests {
    use super::*;
    #[test]
    fn holed_full_turn_constructor_has_shared_oriented_seam_and_preserves_attributes() {
        let mut source = evaluate_reference(
            &plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Box { size: [0.5; 3] }),
            )
            .unwrap(),
        )
        .unwrap();
        for p in source.vertices.values_mut() {
            p[2] += 5.;
        }
        for (&id, f) in &source.faces {
            source.game_attributes.uv1.insert(id, f.corner_uvs.clone());
            source
                .game_attributes
                .colors
                .insert(id, vec![[0.25, 0.5, 0.75, 1.]; f.vertices.len()]);
        }
        for e in source.edges.values_mut() {
            e.seam = true;
            e.crease = 0.5;
        }
        validate(&source).unwrap();
        let profile = Profile {
            outer: profile::ProfileShape::Rectangle {
                center: [0.; 2],
                size: [0.2, 0.3],
            },
            holes: vec![profile::ProfileHole {
                name: "bore".into(),
                shape: profile::ProfileShape::Rectangle {
                    center: [0.; 2],
                    size: [0.08, 0.1],
                },
            }],
        };
        let path = (0..16)
            .map(|i| {
                let angle = f64::from(i) * std::f64::consts::TAU / 16.;
                [(3. * angle.cos()) as f32, (3. * angle.sin()) as f32, 0.]
            })
            .collect();
        let planned = plan(
            &source,
            &Operation::ClosedCurveSweep {
                profile,
                path,
                initial_up: [0., 0., 1.],
                twist_degrees: 360.,
                material: 9,
            },
        )
        .unwrap();
        let mesh = evaluate_reference(&planned).unwrap();
        assert_eq!(mesh.vertices.len() - source.vertices.len(), 16 * 8);
        assert_eq!(planned.output_roles["hole_walls.bore"].len(), 16 * 4 * 2);
        assert!(!planned.output_roles.contains_key("start_cap"));
        assert!(!planned.output_roles.contains_key("end_cap"));
        let generated: BTreeSet<_> = planned.output_roles["faces"].iter().copied().collect();
        type EdgeUse = ([VertexId; 2], [[f32; 2]; 2]);
        let mut incidence: BTreeMap<[VertexId; 2], Vec<EdgeUse>> = BTreeMap::new();
        let mut seam_vertices = BTreeSet::new();
        for id in &generated {
            let f = &mesh.faces[id];
            assert_eq!(f.material, 9);
            for (i, j) in f.boundary_corner_pairs().unwrap() {
                let pair = [f.vertices[i], f.vertices[j]];
                let uv = if pair[0] < pair[1] {
                    [f.corner_uvs[i], f.corner_uvs[j]]
                } else {
                    [f.corner_uvs[j], f.corner_uvs[i]]
                };
                incidence.entry(key(pair)).or_default().push((pair, uv));
            }
            for (id, uv) in f.vertices.iter().zip(&f.corner_uvs) {
                if uv[1] == 0. || uv[1] == 1. {
                    seam_vertices.insert(*id);
                }
            }
        }
        // Eight actual IDs serve both the first and last interval, with corner
        // UV arclength values 0 and 1 on those same seam vertices.
        assert_eq!(seam_vertices.len(), 8);
        for id in &seam_vertices {
            let values: BTreeSet<_> = generated
                .iter()
                .flat_map(|face| {
                    let f = &mesh.faces[face];
                    f.vertices
                        .iter()
                        .zip(&f.corner_uvs)
                        .filter(|(v, _)| *v == id)
                        .map(|(_, uv)| uv[1].to_bits())
                })
                .collect();
            assert!(values.contains(&0f32.to_bits()) && values.contains(&1f32.to_bits()));
        }
        let mut discontinuities = 0;
        for (pair, uses) in incidence {
            assert_eq!(uses.len(), 2);
            assert_eq!(uses[0].0, [uses[1].0[1], uses[1].0[0]]);
            if uses[0].1 != uses[1].1 {
                discontinuities += 1;
                assert!(
                    mesh.edges
                        .values()
                        .find(|e| key(e.vertices) == pair)
                        .unwrap()
                        .seam
                );
            }
        }
        assert!(discontinuities >= 8);
        for (id, p) in &source.vertices {
            assert_eq!(mesh.vertices[id], *p);
        }
        for (id, f) in &source.faces {
            assert_eq!(mesh.faces[id], *f);
        }
        for (id, e) in &source.edges {
            assert_eq!(mesh.edges[id], *e);
        }
        assert_eq!(mesh.game_attributes, source.game_attributes);
        validate(&mesh).unwrap();
    }
    #[test]
    fn owned_closed_sweep_shares_seam_and_preserves_existing_geometry() {
        let profile = Profile {
            outer: profile::ProfileShape::Rectangle {
                center: [0., 0.],
                size: [0.2, 0.2],
            },
            holes: vec![],
        };
        let op = Operation::ClosedCurveSweep {
            profile,
            path: vec![[0., 0., 0.], [3., 0., 0.], [3., 3., 0.], [0., 3., 0.]],
            initial_up: [0., 0., 1.],
            twist_degrees: 0.,
            material: 7,
        };
        let source = PolyMesh::default();
        let planned = plan(&source, &op).unwrap();
        let mesh = evaluate_reference(&planned).unwrap();
        assert_eq!(mesh.vertices.len(), 16);
        assert_eq!(
            mesh.vertices.len() as isize - mesh.edges.len() as isize + mesh.faces.len() as isize,
            0
        );
        assert!(mesh.faces.values().all(|f| f.material == 7));
        validate(&mesh).unwrap();
        let mut next = op.clone();
        if let Operation::ClosedCurveSweep { path, .. } = &mut next {
            for p in path {
                p[2] += 5.;
            }
        }
        let combined = evaluate_reference(&plan(&mesh, &next).unwrap()).unwrap();
        assert_eq!(combined.vertices.len(), 32);
        for (id, p) in &mesh.vertices {
            assert_eq!(combined.vertices[id], *p);
        }
        for (id, f) in &mesh.faces {
            assert_eq!(combined.faces[id], *f);
        }
        for (id, e) in &mesh.edges {
            assert_eq!(combined.edges[id], *e);
        }
        let mut bad = op.clone();
        if let Operation::ClosedCurveSweep { twist_degrees, .. } = &mut bad {
            *twist_degrees = 45.;
        }
        assert!(plan(&source, &bad).is_err());
    }
}
