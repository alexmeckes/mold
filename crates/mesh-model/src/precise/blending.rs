//! Binary64 finite physical joining strips, with decoded publication guards.
use super::*;

pub(super) fn build(
    source: &PreciseMeshV1,
    faces: &[FaceId],
    pins: &[VertexId],
    params: &boundary_blending_rows::Params,
) -> Result<PreciseOperationPlanV1, ModelError> {
    if params.rows.is_empty()
        || params.rows.len() > 16
        || params.rows.iter().any(|r| {
            !(2..=32).contains(&r.directions.len())
                || r.spacing.is_empty()
                || r.spacing.len() > 8
                || r.spacing.iter().any(|level| {
                    level.len() != r.directions.len()
                        || level.iter().any(|x| !x.is_finite() || *x <= 0. || *x > 1e6)
                })
                || !r.slope_falloff.is_finite()
                || !(0. ..=1.).contains(&r.slope_falloff)
        })
    {
        return Err(invalid(
            "blending rows require 1..16 strips, 2..32 stations, depth 1..8, complete positive bounded spacing and falloff in 0..=1",
        ));
    }
    let p = boundary_row_control::Params {
        boundary_anchor: params.boundary_anchor,
        anchor_tolerance: params.anchor_tolerance,
        rows: params
            .rows
            .iter()
            .map(|r| boundary_row_control::Row {
                start_station: r.start_station,
                directions: r.directions.clone(),
                spacing: r.spacing[0].clone(),
            })
            .collect(),
        max_displacement: params.max_displacement,
        max_distance: params.max_distance,
        max_boundary_angle_radians: params.max_boundary_angle_radians,
        allow_sheet_boundary: params.allow_sheet_boundary,
    };
    let depths = params
        .rows
        .iter()
        .map(|r| (r.spacing.clone(), r.slope_falloff))
        .collect::<Vec<_>>();
    if faces.is_empty()
        || faces.len() > 64
        || p.rows.is_empty()
        || p.rows.len() > 16
        || !p.anchor_tolerance.is_finite()
        || p.anchor_tolerance <= 0.
        || p.boundary_anchor.iter().any(|x| !x.is_finite())
        || [p.max_displacement, p.max_distance]
            .iter()
            .any(|x| !x.is_finite() || *x <= 0. || *x > 1e6)
        || !p.max_boundary_angle_radians.is_finite()
        || p.max_boundary_angle_radians <= 0.
        || p.max_boundary_angle_radians > std::f64::consts::FRAC_PI_2
    {
        return Err(invalid(
            "boundary row requires 1..64 distinct quads, 1..16 rows, finite anchor and positive bounded distances/angle",
        ));
    }
    validate(source)?;
    if source.faces.len() > 4096
        || source.vertices.len() > 16384
        || triangles(source)?.len() > 16384
    {
        return Err(unsupported("blending source topology budget"));
    }
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    if selected.len() != faces.len() {
        return Err(invalid("boundary row faces must be distinct"));
    }
    let polygons = faces
        .iter()
        .map(|id| {
            let f = source
                .faces
                .get(id)
                .ok_or_else(|| invalid("missing boundary row face"))?;
            if f.vertices.len() != 4 || !f.hole_starts.is_empty() {
                return Err(unsupported("blending requires simple quads"));
            }
            face_indices(source, f)?;
            Ok(f.vertices.clone())
        })
        .collect::<Result<Vec<_>, ModelError>>()?;
    let (mut boundary, _) = quad_junction::disk(&polygons, None)?;
    let candidates = boundary
        .iter()
        .enumerate()
        .filter(|(_, v)| {
            let d = std::array::from_fn(|k| source.vertices[v][k] - p.boundary_anchor[k]);
            dot(d, d).sqrt() <= p.anchor_tolerance
        })
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    if candidates.len() != 1 {
        return Err(invalid(
            "boundary row anchor must uniquely match one boundary vertex",
        ));
    }
    boundary.rotate_left(candidates[0]);
    let rim = boundary.iter().copied().collect::<BTreeSet<_>>();
    let vertices = polygons.iter().flatten().copied().collect::<BTreeSet<_>>();
    if vertices.len() > 81 {
        return Err(unsupported(
            "boundary row supports at most 81 patch vertices",
        ));
    }
    if source.faces.iter().any(|(id, f)| {
        !selected.contains(id)
            && f.vertices
                .iter()
                .any(|v| vertices.contains(v) && !rim.contains(v))
    }) {
        return Err(unsupported(
            "boundary row requires complete interior vertex fans",
        ));
    }
    let pinned = pins.iter().copied().collect::<BTreeSet<_>>();
    if pinned.len() != pins.len() || !pinned.is_subset(&vertices) {
        return Err(invalid("boundary row pins must be distinct patch vertices"));
    }
    let mut owners = BTreeMap::new();
    let mut matched = BTreeSet::new();
    let mut sheet = BTreeSet::new();
    for i in 0..boundary.len() {
        let pair = key([boundary[i], boundary[(i + 1) % boundary.len()]]);
        let adjacent = source
            .faces
            .iter()
            .filter(|(_, f)| {
                f.boundary_corner_pairs().is_ok_and(|pairs| {
                    pairs
                        .into_iter()
                        .any(|(a, b)| key([f.vertices[a], f.vertices[b]]) == pair)
                })
            })
            .map(|(&id, _)| id)
            .collect::<Vec<_>>();
        let outside = adjacent
            .iter()
            .copied()
            .filter(|id| !selected.contains(id))
            .collect::<Vec<_>>();
        match outside.as_slice() {
            [owner] if adjacent.len() == 2 => {
                owners.insert(pair, *owner);
                matched.insert(pair);
            }
            [] if p.allow_sheet_boundary && adjacent.len() == 1 => {
                owners.insert(pair, adjacent[0]);
                sheet.insert(pair);
            }
            _ => {
                return Err(unsupported(
                    "boundary row requires exterior owners or explicitly enabled sheet boundary",
                ));
            }
        }
    }
    let mut targets = BTreeMap::new();
    let mut stations = BTreeSet::new();
    let mut rows = vec![];
    for (row_index, row) in p.rows.iter().enumerate() {
        if row.directions.len() < 2
            || row.directions.len() > 32
            || row.spacing.len() != row.directions.len()
            || row.start_station >= boundary.len()
            || row.directions.len() > boundary.len()
        {
            return Err(invalid(
                "boundary rows require 2..32 contiguous station directions with matching spacing",
            ));
        }
        let mut controls = vec![];
        for (offset, (&direction, &spacing)) in row.directions.iter().zip(&row.spacing).enumerate()
        {
            let station = (row.start_station + offset) % boundary.len();
            let v = boundary[station];
            let length = dot(direction, direction).sqrt();
            if direction.iter().any(|x| !x.is_finite())
                || !length.is_finite()
                || length <= 1e-12
                || !spacing.is_finite()
                || spacing <= 0.
                || spacing > 1e6
                || !stations.insert(station)
            {
                return Err(invalid(
                    "boundary row stations must be distinct with finite nonzero directions and positive physical spacing",
                ));
            }
            let next = source
                .edges
                .values()
                .filter(|e| e.vertices.contains(&v))
                .flat_map(|e| e.vertices)
                .filter(|u| vertices.contains(u) && !rim.contains(u))
                .collect::<BTreeSet<_>>();
            if next.len() != 1 {
                return Err(unsupported(
                    "boundary row station requires exactly one interior continuation",
                ));
            }
            let control = *next.first().unwrap();
            if pinned.contains(&control) || targets.contains_key(&control) {
                return Err(invalid(
                    "boundary row controls must be distinct and unpinned",
                ));
            }
            let inward = sub(source.vertices[&control], source.vertices[&v]);
            if dot(inward, direction) <= 0. {
                return Err(unsupported(
                    "boundary row direction must point into the patch",
                ));
            }
            let target =
                std::array::from_fn(|k| source.vertices[&v][k] + spacing * direction[k] / length);
            targets.insert(control, target);
            controls.push(control);
        }
        for pair in controls.windows(2) {
            if !source
                .edges
                .values()
                .any(|e| key(e.vertices) == key([pair[0], pair[1]]))
            {
                return Err(unsupported(
                    "boundary row interior controls must form a complete connected row",
                ));
            }
        }
        let (spacing_levels, falloff) = &depths[row_index];
        let depth = spacing_levels.len();
        let mut previous = (0..row.directions.len())
            .map(|i| boundary[(row.start_station + i) % boundary.len()])
            .collect::<Vec<_>>();
        if depth > 1 {
            for i in 0..controls.len() - 1 {
                let expected = [previous[i], previous[i + 1], controls[i + 1], controls[i]];
                let count = polygons
                    .iter()
                    .filter(|quad| {
                        (0..4).any(|start| {
                            (0..4).all(|j| quad[(start + j) % 4] == expected[j])
                                || (0..4).all(|j| quad[(start + 4 - j) % 4] == expected[j])
                        })
                    })
                    .count();
                if count != 1 {
                    return Err(unsupported(
                        "blending rows require complete boundary-to-first-row quad strips",
                    ));
                }
            }
        }
        rows.push((row_index, 0, controls.clone()));
        for (level, spacing_level) in spacing_levels.iter().enumerate().skip(1) {
            let mut following = vec![None; controls.len()];
            for i in 0..controls.len() - 1 {
                let a = controls[i];
                let b = controls[i + 1];
                let candidates = polygons
                    .iter()
                    .filter_map(|quad| {
                        let j = quad.iter().position(|v| *v == a)?;
                        let (na, nb) = if quad[(j + 1) % 4] == b {
                            (quad[(j + 3) % 4], quad[(j + 2) % 4])
                        } else if quad[(j + 3) % 4] == b {
                            (quad[(j + 1) % 4], quad[(j + 2) % 4])
                        } else {
                            return None;
                        };
                        if na == previous[i] || nb == previous[i + 1] {
                            None
                        } else {
                            Some((na, nb))
                        }
                    })
                    .collect::<Vec<_>>();
                if candidates.len() != 1 {
                    return Err(unsupported(
                        "blending rows require a unique complete quad strip at every depth",
                    ));
                }
                for (index, vertex) in [(i, candidates[0].0), (i + 1, candidates[0].1)] {
                    if following[index].is_some_and(|v| v != vertex) {
                        return Err(unsupported("blending row strip continuations disagree"));
                    }
                    following[index] = Some(vertex);
                }
            }
            let following = following
                .into_iter()
                .map(Option::unwrap)
                .collect::<Vec<_>>();
            for (i, &control) in following.iter().enumerate() {
                if rim.contains(&control)
                    || pinned.contains(&control)
                    || targets.contains_key(&control)
                {
                    return Err(invalid(
                        "blending rows must be interior, distinct and unpinned",
                    ));
                }
                let original = sub(source.vertices[&control], source.vertices[&controls[i]]);
                let original_length = dot(original, original).sqrt();
                let authored_length = dot(row.directions[i], row.directions[i]).sqrt();
                let weight = falloff.powi(level as i32);
                let direction = std::array::from_fn(|k| {
                    weight * row.directions[i][k] / authored_length
                        + (1. - weight) * original[k] / original_length
                });
                let length = dot(direction, direction).sqrt();
                if !length.is_finite() || length <= 1e-12 || dot(original, direction) <= 0. {
                    return Err(unsupported(
                        "blending row direction must continue into the strip",
                    ));
                }
                let base = targets[&controls[i]];
                let target =
                    std::array::from_fn(|k| base[k] + spacing_level[i] * direction[k] / length);
                targets.insert(control, target);
            }
            previous = controls;
            controls = following;
            rows.push((row_index, level, controls.clone()));
        }
    }
    let mut ideal = source.clone();
    for (&v, &target) in &targets {
        ideal.vertices.insert(v, target);
    }
    let mut boundary_normals = vec![];
    for (&pair, &owner) in &owners {
        let output = faces
            .iter()
            .copied()
            .filter(|id| {
                source.faces[id].boundary_corner_pairs().is_ok_and(|pairs| {
                    pairs.into_iter().any(|(a, b)| {
                        key([source.faces[id].vertices[a], source.faces[id].vertices[b]]) == pair
                    })
                })
            })
            .collect::<Vec<_>>();
        if output.len() != 1 {
            return Err(unsupported(
                "blending boundary must have one selected owner",
            ));
        }
        boundary_normals.push((pair, output[0], edge_normal(source, owner, pair)?));
    }
    let mut triangle_normals = vec![];
    for id in faces {
        let f = &source.faces[id];
        for t in face_indices(source, f)? {
            let ids = t.map(|i| f.vertices[i]);
            let [a, b, c] = ids.map(|v| source.vertices[&v]);
            let n = cross(sub(b, a), sub(c, a));
            triangle_normals.push((ids, n.map(|x| x / norm(n))));
        }
    }
    let check = BoundaryCheck {
        faces: faces.to_vec(),
        boundary_normals,
        triangle_normals,
        max_boundary_angle_radians: p.max_boundary_angle_radians,
    };
    self::check(&ideal, &check)?;
    let scale = dimensional::feature(source, faces)?;
    let mut plan = deformation::build_plan(
        source,
        faces,
        pins,
        &targets,
        p.max_displacement,
        p.max_distance,
        scale,
    )?;
    plan.output_roles.insert("patch".into(), faces.to_vec());
    plan.geometry_checks
        .push(PreciseGeometryCheckV1::BoundaryBlending { check });
    plan.vertex_roles.insert("boundary".into(), boundary);
    plan.vertex_roles
        .insert("controls".into(), targets.keys().copied().collect());
    plan.vertex_roles.insert("pinned".into(), pins.to_vec());
    for (i, level, row) in rows {
        if level == 0 {
            plan.vertex_roles.insert(format!("row_{i}"), row.clone());
        }
        plan.vertex_roles
            .insert(format!("row_{i}_depth_{level}"), row);
    }
    for (name, pairs) in [("matched_boundary", matched), ("sheet_boundary", sheet)] {
        plan.edge_roles.insert(
            name.into(),
            source
                .edges
                .iter()
                .filter_map(|(&id, e)| pairs.contains(&key(e.vertices)).then_some(id))
                .collect(),
        );
    }
    execute_reference(&plan)?;
    Ok(plan)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BoundaryCheck {
    pub faces: Vec<FaceId>,
    pub boundary_normals: Vec<([VertexId; 2], FaceId, [f64; 3])>,
    pub triangle_normals: Vec<([VertexId; 3], [f64; 3])>,
    pub max_boundary_angle_radians: f64,
}
fn edge_normal(
    mesh: &PreciseMeshV1,
    id: FaceId,
    pair: [VertexId; 2],
) -> Result<[f64; 3], ModelError> {
    let f = mesh
        .faces
        .get(&id)
        .ok_or_else(|| invalid("missing blending boundary owner"))?;
    let t = face_indices(mesh, f)?
        .into_iter()
        .find(|t| pair.iter().all(|v| t.iter().any(|i| f.vertices[*i] == *v)))
        .ok_or_else(|| invalid("missing blending boundary triangle"))?;
    let [a, b, c] = t.map(|i| mesh.vertices[&f.vertices[i]]);
    let n = cross(sub(b, a), sub(c, a));
    let l = norm(n);
    if !l.is_finite() || l <= 0. {
        return Err(unsupported("degenerate blending boundary normal"));
    }
    Ok(n.map(|x| x / l))
}
pub(super) fn check(mesh: &PreciseMeshV1, c: &BoundaryCheck) -> Result<(), ModelError> {
    let unit = |n: &[f64; 3]| n.iter().all(|x| x.is_finite()) && (norm(*n) - 1.).abs() <= 1e-12;
    if c.faces.is_empty()
        || c.faces.len() > 64
        || c.faces.iter().copied().collect::<BTreeSet<_>>().len() != c.faces.len()
        || c.boundary_normals.is_empty()
        || c.boundary_normals.len() > 256
        || c.triangle_normals.is_empty()
        || c.triangle_normals.len() > 128
        || !c.max_boundary_angle_radians.is_finite()
        || c.max_boundary_angle_radians <= 0.
        || c.max_boundary_angle_radians > std::f64::consts::FRAC_PI_2
    {
        return Err(invalid("invalid blending publication check"));
    }
    for id in &c.faces {
        let f = mesh
            .faces
            .get(id)
            .ok_or_else(|| invalid("missing blending face"))?;
        if f.vertices.len() != 4 || !f.hole_starts.is_empty() {
            return Err(invalid("blending check requires quads"));
        }
        face_indices(mesh, f)?;
    }
    for (pair, id, n) in &c.boundary_normals {
        if !c.faces.contains(id) || pair[0] == pair[1] || !unit(n) {
            return Err(invalid("invalid blending boundary check"));
        }
        if dot(*n, edge_normal(mesh, *id, *pair)?) < c.max_boundary_angle_radians.cos() {
            return Err(unsupported(
                "blending sampled boundary angle exceeds max_boundary_angle_radians",
            ));
        }
    }
    for (ids, n) in &c.triangle_normals {
        if !unit(n)
            || ids.iter().any(|v| !mesh.vertices.contains_key(v))
            || !c.faces.iter().any(|id| {
                face_indices(mesh, &mesh.faces[id]).is_ok_and(|ts| {
                    ts.iter()
                        .any(|t| t.map(|i| mesh.faces[id].vertices[i]) == *ids)
                })
            })
        {
            return Err(invalid("invalid blending triangle check"));
        }
        let [a, b, c] = ids.map(|v| mesh.vertices[&v]);
        if dot(*n, cross(sub(b, a), sub(c, a))) <= 0. {
            return Err(unsupported("blending reverses source triangle"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (PreciseMeshV1, Vec<FaceId>, boundary_blending_rows::Params) {
        let mut text = String::new();
        for y in 0..5 {
            for x in 0..5 {
                text.push_str(&format!("v {x} {y} {}\n", 0.01 * (y * y) as f64));
            }
        }
        for y in 0..4 {
            for x in 0..4 {
                let a = y * 5 + x + 1;
                text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 6, a + 5));
            }
        }
        let mut source = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
            .unwrap()
            .mesh;
        for (&id, f) in &mut source.faces {
            f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
            f.material = 9;
            f.shading = FaceShading::Smooth;
            f.corner_uvs = f
                .vertices
                .iter()
                .map(|v| {
                    let p = source.vertices[v];
                    [p[0] / 4., p[1] / 4.]
                })
                .collect();
            source.game_attributes.uv1.insert(id, f.corner_uvs.clone());
            source
                .game_attributes
                .colors
                .insert(id, f.vertices.iter().map(|_| [0.2, 0.3, 0.7, 1.]).collect());
        }
        let mut source = PreciseMeshV1::from(&source);
        for p in source.vertices.values_mut() {
            p[0] += 10_000_000.00000003;
            p[2] += 0.00000000000003;
        }
        let faces = source.faces.keys().copied().collect::<Vec<_>>();
        let polygons = faces
            .iter()
            .map(|id| source.faces[id].vertices.clone())
            .collect::<Vec<_>>();
        let (boundary, _) = quad_junction::disk(&polygons, None).unwrap();
        // Choose a consecutive two-station row away from the disk corners.
        let interior = source
            .vertices
            .keys()
            .filter(|v| !boundary.contains(v))
            .copied()
            .collect::<BTreeSet<_>>();
        let start = (0..boundary.len())
            .find(|&i| {
                (0..2).all(|j| {
                    source
                        .edges
                        .values()
                        .filter(|e| e.vertices.contains(&boundary[(i + j) % boundary.len()]))
                        .flat_map(|e| e.vertices)
                        .filter(|v| interior.contains(v))
                        .collect::<BTreeSet<_>>()
                        .len()
                        == 1
                })
            })
            .unwrap();
        let mut directions = vec![];
        let mut spacing = vec![];
        for j in 0..2 {
            let v = boundary[(start + j) % boundary.len()];
            let w = source
                .edges
                .values()
                .filter(|e| e.vertices.contains(&v))
                .flat_map(|e| e.vertices)
                .find(|v| interior.contains(v))
                .unwrap();
            let d = sub(source.vertices[&w], source.vertices[&v]);
            directions.push(d);
            spacing.push(dot(d, d).sqrt() * 0.95);
        }
        let p = boundary_blending_rows::Params {
            boundary_anchor: source.vertices[&boundary[0]],
            anchor_tolerance: 1e-5,
            rows: vec![boundary_blending_rows::Row {
                start_station: start,
                directions,
                spacing: vec![spacing.clone(), spacing],
                slope_falloff: 0.5,
            }],
            max_displacement: 0.4,
            max_distance: 0.5,
            max_boundary_angle_radians: 0.3,
            allow_sheet_boundary: true,
        };
        (source, faces, p)
    }

    #[test]
    fn precise_rows_preserve_fields_pins_and_authored_spacing() {
        let (source, faces, p) = fixture();
        let plan = build(&source, &faces, &[], &p).unwrap();
        let pin = *source
            .vertices
            .keys()
            .find(|v| {
                !plan.vertex_roles["controls"].contains(v)
                    && !plan.vertex_roles["boundary"].contains(v)
            })
            .unwrap();
        let plan = build(&source, &faces, &[pin], &p).unwrap();
        let out = execute_reference(&plan).unwrap();
        assert_eq!(out.faces, source.faces);
        assert_eq!(out.edges, source.edges);
        assert_eq!(out.game_attributes, source.game_attributes);
        for (&v, &point) in &source.vertices {
            if !plan.vertex_roles["controls"].contains(&v) {
                assert_eq!(out.vertices[&v], point);
            }
        }
        for i in 0..2 {
            let a = plan.vertex_roles["boundary"]
                [(p.rows[0].start_station + i) % plan.vertex_roles["boundary"].len()];
            let b = plan.vertex_roles["row_0"][i];
            assert!(
                (norm(sub(plan.topology.vertices[&b], source.vertices[&a]))
                    - p.rows[0].spacing[0][i])
                    .abs()
                    < 2e-9
            );
            assert_ne!(
                source.vertices[&b][0],
                f64::from(source.vertices[&b][0] as f32)
            );
        }
        assert!(build(&source, &faces, &[plan.vertex_roles["controls"][0]], &p).is_err());
    }
    #[test]
    fn authored_depth_spacing_and_falloff_change_f64_targets() {
        let (source, faces, mut p) = fixture();
        for d in &mut p.rows[0].directions {
            d[2] += 0.03;
        }
        p.rows[0].spacing[1][0] += 0.00000000000003;
        p.rows[0].slope_falloff = 0.;
        let flat = build(&source, &faces, &[], &p).unwrap();
        p.rows[0].slope_falloff = 1.;
        let retained = build(&source, &faces, &[], &p).unwrap();
        let v = flat.vertex_roles["row_0_depth_1"][0];
        assert_ne!(flat.topology.vertices[&v], retained.topology.vertices[&v]);
        let a = retained.vertex_roles["row_0"][0];
        assert!(
            (norm(sub(
                retained.topology.vertices[&v],
                retained.topology.vertices[&a]
            )) - p.rows[0].spacing[1][0])
                .abs()
                < 2e-9
        );
    }
    #[test]
    fn exact_noop_rows_keep_empty_recipes_and_source_bits() {
        let (mut source, faces, mut p) = fixture();
        for point in source.vertices.values_mut() {
            point[2] = 0.;
        }
        source.vertices.values_mut().next().unwrap()[2] = -0.;
        p.boundary_anchor[2] = 0.;
        for direction in &mut p.rows[0].directions {
            direction[2] = 0.;
        }
        p.rows[0].spacing = vec![vec![1.; 2]; 2];
        let plan = build(&source, &faces, &[], &p).unwrap();
        assert!(plan.positions.is_empty());
        let actual = execute_reference(&plan).unwrap();
        for (id, point) in &source.vertices {
            assert_eq!(
                point.map(f64::to_bits),
                actual.vertices[id].map(f64::to_bits)
            );
        }
        assert_eq!(
            serde_json::to_vec(&source).unwrap(),
            serde_json::to_vec(&actual).unwrap()
        );
    }
    #[test]
    fn rejects_overlaps_bad_rows_and_displacement() {
        let (source, faces, p) = fixture();
        let mut bad = p.clone();
        bad.rows.push(bad.rows[0].clone());
        assert!(build(&source, &faces, &[], &bad).is_err());
        let mut bad = p.clone();
        bad.rows[0].spacing[1].pop();
        assert!(build(&source, &faces, &[], &bad).is_err());
        let mut bad = p.clone();
        bad.max_displacement = 1e-10;
        assert!(build(&source, &faces, &[], &bad).is_err());
        let mut bad = p.clone();
        bad.rows[0].spacing = vec![vec![1.; 2]; 8];
        assert!(build(&source, &faces, &[], &bad).is_err());
        let mut bad = p.clone();
        bad.boundary_anchor[0] += 0.01;
        assert!(build(&source, &faces, &[], &bad).is_err());
        let mut bad = p;
        bad.rows[0].directions[0] = [f64::NAN, 0., 0.];
        assert!(build(&source, &faces, &[], &bad).is_err());
    }
    #[test]
    fn boundary_metadata_survives_and_checks_actual_decoded_geometry() {
        let (source, faces, mut p) = fixture();
        for d in &mut p.rows[0].directions {
            d[2] += 0.1;
        }
        let plan = build(&source, &faces, &[], &p).unwrap();
        let plan: PreciseOperationPlanV1 =
            serde_json::from_value(serde_json::to_value(plan).unwrap()).unwrap();
        let actual = execute_reference(&plan).unwrap();
        let PreciseGeometryCheckV1::BoundaryBlending { check: original } =
            plan.geometry_checks.last().unwrap()
        else {
            panic!("missing blending guard")
        };
        let mut check = original.clone();
        check.max_boundary_angle_radians = 1e-10;
        assert!(super::check(&actual, &check).is_err());
        let mut invalid = original.clone();
        invalid.triangle_normals[0].1 = invalid.triangle_normals[0].1.map(|x| -x);
        assert!(super::check(&actual, &invalid).is_err());
    }
}
